//! The cave catalog: every cave the server can serve, loaded from source files
//! at startup.
//!
//! A `*.bdcff` file is parsed with [`hogwash_core::parse_bdcff`] (one or more
//! caves per file); a `*.c64` file holds the original cave bytes and is decoded
//! with [`hogwash_core::decode_cave`] at each of the five difficulty levels.
//! Each entry keeps its original source payload so `GET /api/v1/caves/{id}` can
//! serve it verbatim (BDCFF as UTF-8 text, C64 as base64).

use std::{collections::HashMap, fmt, fs, path::Path};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use hogwash_core::{decode_cave, parse_bdcff, CaveDefinition, CoreError};

use crate::dto::{CaveSourceFormat, SourceEncoding};

/// One servable cave: the runnable definition plus its original source payload.
#[derive(Clone, Debug)]
pub struct CaveEntry {
    /// The decoded, runnable cave.
    pub definition: CaveDefinition,
    /// How the cave was authored (wire format).
    pub format: CaveSourceFormat,
    /// How the payload is encoded on the wire.
    pub encoding: SourceEncoding,
    /// The original source: BDCFF text (utf8) or C64 bytes (base64).
    pub payload: String,
}

/// A cave pack: a grouping of caves the catalog serves.
#[derive(Clone, Debug)]
pub struct PackInfo {
    /// Stable pack slug.
    pub pack_id: String,
    /// Human-readable pack name.
    pub name: String,
    /// Optional pack blurb.
    pub description: Option<String>,
    /// Number of caves in the pack.
    pub cave_count: u32,
}

/// Everything the server can serve, loaded once at startup.
#[derive(Clone, Debug)]
pub struct CaveCatalog {
    entries: Vec<CaveEntry>,
    by_id: HashMap<String, usize>,
    packs: Vec<PackInfo>,
}

/// Why a catalog could not be loaded.
#[derive(Debug)]
pub enum CatalogError {
    /// The catalog directory could not be read.
    ReadDir(std::io::Error),
    /// A cave source file could not be read.
    ReadFile {
        /// The offending file.
        path: String,
        /// The underlying I/O error.
        source: std::io::Error,
    },
    /// A cave source file could not be parsed or decoded.
    Decode {
        /// The offending file.
        path: String,
        /// The core's complaint.
        source: CoreError,
    },
    /// Two cave sources produced the same cave id.
    DuplicateCaveId(String),
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CatalogError::ReadDir(source) => write!(f, "cannot read the cave directory: {source}"),
            CatalogError::ReadFile { path, source } => {
                write!(f, "cannot read cave file {path}: {source}")
            }
            CatalogError::Decode { path, source } => {
                write!(f, "cannot decode cave file {path}: {source}")
            }
            CatalogError::DuplicateCaveId(id) => write!(f, "duplicate cave id: {id}"),
        }
    }
}

impl std::error::Error for CatalogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CatalogError::ReadDir(source) => Some(source),
            CatalogError::ReadFile { source, .. } => Some(source),
            CatalogError::Decode { .. } => None,
            CatalogError::DuplicateCaveId(_) => None,
        }
    }
}

/// Pack blurbs for the packs the catalog knows about; unknown packs get none.
const PACK_DESCRIPTIONS: &[(&str, &str)] = &[
    (
        "c64-classic",
        "The original 1984 C64 caves, decoded from their procedural byte definitions.",
    ),
    (
        "bdcff",
        "Caves authored in the Boulder Dash Common File Format (BDCFF).",
    ),
];

impl CaveCatalog {
    /// Loads every `*.bdcff` and `*.c64` file in `dir`, in filename order.
    ///
    /// # Errors
    ///
    /// Returns [`CatalogError`] when the directory or a file cannot be read, a
    /// cave source cannot be parsed or decoded, or two sources produce the same
    /// cave id.
    pub fn load(dir: &Path) -> Result<Self, CatalogError> {
        let mut paths = Vec::new();
        for entry in fs::read_dir(dir).map_err(CatalogError::ReadDir)? {
            paths.push(entry.map_err(CatalogError::ReadDir)?.path());
        }
        paths.sort();

        let mut entries: Vec<CaveEntry> = Vec::new();
        let mut by_id: HashMap<String, usize> = HashMap::new();
        for path in paths {
            let path_str = path.display().to_string();
            let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            match extension {
                "bdcff" => {
                    let text =
                        fs::read_to_string(&path).map_err(|source| CatalogError::ReadFile {
                            path: path_str.clone(),
                            source,
                        })?;
                    let caves = parse_bdcff(&text).map_err(|source| CatalogError::Decode {
                        path: path_str.clone(),
                        source,
                    })?;
                    for definition in caves {
                        push_entry(
                            &mut entries,
                            &mut by_id,
                            CaveEntry {
                                definition,
                                format: CaveSourceFormat::Bdcff,
                                encoding: SourceEncoding::Utf8,
                                payload: text.clone(),
                            },
                        )?;
                    }
                }
                "c64" => {
                    let bytes = fs::read(&path).map_err(|source| CatalogError::ReadFile {
                        path: path_str.clone(),
                        source,
                    })?;
                    let payload = STANDARD.encode(&bytes);
                    // The 32-byte header carries one seed per difficulty level;
                    // each level is a different layout of the same cave.
                    for level in 0..=4u8 {
                        let definition =
                            decode_cave(&bytes, level).map_err(|source| CatalogError::Decode {
                                path: path_str.clone(),
                                source,
                            })?;
                        push_entry(
                            &mut entries,
                            &mut by_id,
                            CaveEntry {
                                definition,
                                format: CaveSourceFormat::C64,
                                encoding: SourceEncoding::Base64,
                                payload: payload.clone(),
                            },
                        )?;
                    }
                }
                // Anything else in the directory is not a cave source; skip it.
                _ => {}
            }
        }

        let packs = group_packs(&entries);
        Ok(Self {
            entries,
            by_id,
            packs,
        })
    }

    /// The cave with this id, if the catalog serves one.
    pub fn get(&self, cave_id: &str) -> Option<&CaveEntry> {
        self.by_id.get(cave_id).map(|&index| &self.entries[index])
    }

    /// Whether the catalog serves this pack.
    pub fn has_pack(&self, pack_id: &str) -> bool {
        self.packs.iter().any(|pack| pack.pack_id == pack_id)
    }

    /// The packs, in stable (sorted) order.
    pub fn packs(&self) -> &[PackInfo] {
        &self.packs
    }

    /// The caves — optionally filtered to one pack — in catalog order.
    pub fn entries(&self, pack: Option<&str>) -> Vec<&CaveEntry> {
        self.entries
            .iter()
            .filter(|entry| match pack {
                Some(pack_id) => entry.definition.meta.pack_id == pack_id,
                None => true,
            })
            .collect()
    }
}

/// Registers an entry, rejecting a duplicate cave id.
fn push_entry(
    entries: &mut Vec<CaveEntry>,
    by_id: &mut HashMap<String, usize>,
    entry: CaveEntry,
) -> Result<(), CatalogError> {
    let id = entry.definition.meta.id.clone();
    if by_id.contains_key(&id) {
        return Err(CatalogError::DuplicateCaveId(id));
    }
    by_id.insert(id, entries.len());
    entries.push(entry);
    Ok(())
}

/// Groups the entries into packs, sorted by pack id.
fn group_packs(entries: &[CaveEntry]) -> Vec<PackInfo> {
    let mut packs: Vec<PackInfo> = Vec::new();
    for entry in entries {
        let meta = &entry.definition.meta;
        match packs.iter_mut().find(|pack| pack.pack_id == meta.pack_id) {
            Some(pack) => pack.cave_count += 1,
            None => packs.push(PackInfo {
                pack_id: meta.pack_id.clone(),
                name: meta.pack_name.clone(),
                description: PACK_DESCRIPTIONS
                    .iter()
                    .find(|(id, _)| *id == meta.pack_id)
                    .map(|(_, blurb)| (*blurb).to_string()),
                cave_count: 1,
            }),
        }
    }
    packs.sort_by(|a, b| a.pack_id.cmp(&b.pack_id));
    packs
}
