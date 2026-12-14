//! The API's error surface.
//!
//! [`ApiError`] is the internal enum handlers raise; [`IntoResponse`] maps it
//! onto the contract's wire shape ([`crate::dto::ApiErrorBody`]) with the
//! right status code. Internal details are logged by the caller and never
//! sent on the wire.

use std::fmt;

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::dto::{ApiErrorBody, ErrorCode, ErrorDetail};

/// An error a handler can raise, mapped to the contract's error shape.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ApiError {
    /// `400` — the request was malformed or a parameter was invalid.
    BadRequest(String),
    /// `404` — the referenced cave does not exist.
    NotFound(String),
    /// `422` — the replay was well-formed but failed verification.
    ReplayInvalid(String),
    /// `500` — unexpected server error. The message is for logs only.
    Internal(String),
}

impl ApiError {
    /// The stable machine-readable code (the contract's `ErrorCode`).
    pub fn code(&self) -> ErrorCode {
        match self {
            ApiError::BadRequest(_) => ErrorCode::BadRequest,
            ApiError::NotFound(_) => ErrorCode::NotFound,
            ApiError::ReplayInvalid(_) => ErrorCode::ReplayInvalid,
            ApiError::Internal(_) => ErrorCode::Internal,
        }
    }

    /// The HTTP status for this error.
    pub fn status(&self) -> StatusCode {
        match self {
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::ReplayInvalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// The message sent on the wire. Internal errors get a fixed, non-leaking
    /// message; their real cause is logged by the caller, never sent.
    pub fn wire_message(&self) -> &str {
        match self {
            ApiError::BadRequest(message)
            | ApiError::NotFound(message)
            | ApiError::ReplayInvalid(message) => message,
            ApiError::Internal(_) => "the server could not complete the request",
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::BadRequest(message) => write!(f, "bad request: {message}"),
            ApiError::NotFound(message) => write!(f, "not found: {message}"),
            ApiError::ReplayInvalid(message) => write!(f, "replay invalid: {message}"),
            ApiError::Internal(message) => write!(f, "internal: {message}"),
        }
    }
}

impl std::error::Error for ApiError {}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ApiErrorBody {
            error: ErrorDetail {
                code: self.code(),
                message: self.wire_message().to_string(),
                details: None,
            },
        };
        (self.status(), Json(body)).into_response()
    }
}
