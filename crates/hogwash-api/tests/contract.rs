//! Contract-drift test: the utoipa-generated OpenAPI document must still agree
//! with `contracts/openapi.yaml` — the source of truth.
//!
//! The comparison is structural, ignoring prose (descriptions, examples,
//! summaries) which legitimately differs between the two documents:
//!
//! - the same set of paths, each with the same operations;
//! - the same `operationId` and response status codes per operation;
//! - the same request-body schema reference;
//! - every contract schema present in the generated components with the same
//!   property names, `required` list and enum values. (The generated document
//!   may carry extra internal projection schemas — e.g. the inline cave-source
//!   object — which the contract leaves anonymous; those are tolerated.)

use std::collections::BTreeSet;

use hogwash_api::openapi::ApiDoc;
use serde_json::Value;
use utoipa::OpenApi as _;

/// Loads `contracts/openapi.yaml` and converts it to a JSON value.
fn contract() -> Value {
    let path =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/openapi.yaml");
    let text = std::fs::read_to_string(&path).expect("the contract must be readable");
    let yaml: serde_yaml::Value =
        serde_yaml::from_str(&text).expect("the contract must be valid YAML");
    yaml_to_json(&yaml)
}

/// The generated OpenAPI document as a JSON value.
fn generated() -> Value {
    serde_json::to_value(ApiDoc::openapi()).expect("the generated document must serialise")
}

/// Recursively converts a `serde_yaml` value into a `serde_json` value.
fn yaml_to_json(yaml: &serde_yaml::Value) -> Value {
    match yaml {
        serde_yaml::Value::Null => Value::Null,
        serde_yaml::Value::Bool(value) => Value::Bool(*value),
        serde_yaml::Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                Value::from(int)
            } else if let Some(uint) = number.as_u64() {
                Value::from(uint)
            } else {
                Value::from(number.as_f64().expect("a finite number"))
            }
        }
        serde_yaml::Value::String(text) => Value::String(text.clone()),
        serde_yaml::Value::Sequence(items) => {
            Value::Array(items.iter().map(yaml_to_json).collect())
        }
        serde_yaml::Value::Mapping(map) => {
            let mut object = serde_json::Map::new();
            for (key, value) in map {
                let key = match key {
                    serde_yaml::Value::String(text) => text.clone(),
                    other => yaml_to_json(other).to_string(),
                };
                object.insert(key, yaml_to_json(value));
            }
            Value::Object(object)
        }
        // Tags (`!!foo`) never appear in the contract; treat them as their
        // inner value so the conversion stays total.
        serde_yaml::Value::Tagged(tagged) => yaml_to_json(&tagged.value),
    }
}

/// The sorted keys of a JSON object (or an empty set if it is not one).
fn keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .map(|object| object.keys().cloned().collect())
        .unwrap_or_default()
}

/// The sorted string values of a JSON array (or an empty vector).
fn sorted_strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|array| {
            let mut strings: Vec<String> = array
                .iter()
                .map(|item| item.as_str().expect("a string").to_string())
                .collect();
            strings.sort();
            strings
        })
        .unwrap_or_default()
}

#[test]
fn paths_operations_and_schemas_match_the_contract() {
    let contract = contract();
    let generated = generated();

    // ---- paths: the same set, each with the same operations ----
    let contract_paths = contract["paths"].as_object().expect("contract paths");
    let generated_paths = generated["paths"].as_object().expect("generated paths");
    assert_eq!(
        keys(&contract["paths"]),
        keys(&generated["paths"]),
        "the generated document must serve exactly the contract's paths"
    );

    for (path, contract_item) in contract_paths {
        let generated_item = generated_paths
            .get(path)
            .unwrap_or_else(|| panic!("the generated document is missing {path}"));
        let contract_operations = contract_item.as_object().expect("a path item");
        let generated_operations = generated_item.as_object().expect("a path item");
        assert_eq!(
            keys(contract_item),
            keys(generated_item),
            "{path}: the same HTTP methods"
        );

        for (method, contract_operation) in contract_operations {
            let generated_operation = generated_operations.get(method).unwrap_or_else(|| {
                panic!("{method} {path} is missing from the generated document")
            });
            let contract_operation = contract_operation.as_object().expect("an operation");
            let generated_operation = generated_operation.as_object().expect("an operation");

            // ---- operationId ----
            assert_eq!(
                contract_operation["operationId"], generated_operation["operationId"],
                "{method} {path}: operationId"
            );

            // ---- response status codes ----
            assert_eq!(
                keys(&contract_operation["responses"]),
                keys(&generated_operation["responses"]),
                "{method} {path}: response codes"
            );

            // ---- request body schema reference ----
            if let Some(contract_body) = contract_operation.get("requestBody") {
                let generated_body = generated_operation
                    .get("requestBody")
                    .unwrap_or_else(|| panic!("{method} {path}: request body"));
                let contract_ref = contract_body["content"]["application/json"]["schema"]["$ref"]
                    .as_str()
                    .expect("a request-body $ref");
                let generated_ref = generated_body["content"]["application/json"]["schema"]["$ref"]
                    .as_str()
                    .expect("a request-body $ref");
                assert_eq!(contract_ref, generated_ref, "{method} {path}: request body");
            }
        }
    }

    // ---- schemas: every contract schema, with matching structure ----
    let contract_schemas = contract["components"]["schemas"]
        .as_object()
        .expect("contract schemas");
    let generated_schemas = generated["components"]["schemas"]
        .as_object()
        .expect("generated schemas");

    for (name, contract_schema) in contract_schemas {
        let generated_schema = generated_schemas
            .get(name)
            .unwrap_or_else(|| panic!("the generated document is missing schema {name}"));

        if contract_schema.get("properties").is_some() {
            // An object schema: same property names and same required list.
            assert_eq!(
                keys(&contract_schema["properties"]),
                keys(&generated_schema["properties"]),
                "{name}: property names"
            );
            assert_eq!(
                sorted_strings(contract_schema.get("required")),
                sorted_strings(generated_schema.get("required")),
                "{name}: required fields"
            );
        }
        if contract_schema.get("enum").is_some() {
            // An enum schema: same values.
            assert_eq!(
                sorted_strings(contract_schema.get("enum")),
                sorted_strings(generated_schema.get("enum")),
                "{name}: enum values"
            );
        }
    }
}
