use std::{
    collections::HashSet,
    error::Error,
    fmt,
    io::{Cursor, Read, Seek},
};

use serde::Deserialize;
use zip::ZipArchive;

const MAX_BUNDLE: usize = 32 * 1024 * 1024;
const MAX_PACKAGE: usize = 24 * 1024 * 1024;
const MAX_SCRIPT: usize = 128 * 1024;
const MAX_MANIFEST: usize = 16 * 1024;
const MAX_ENABLED: usize = 32;

#[derive(Debug)]
pub struct BundleError(String);

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl Error for BundleError {}

#[derive(Deserialize)]
struct Profile {
    schema: u32,
    enabled: Vec<PackageRef>,
}

#[derive(Deserialize)]
struct PackageRef {
    id: String,
    version: String,
    language: String,
}

#[derive(Deserialize)]
struct Manifest {
    schema: u32,
    id: String,
    version: String,
    language: String,
    kind: String,
    entry: String,
}

pub(crate) struct LuaSource {
    pub id: String,
    pub source: String,
}

pub struct ModBundle {
    pub(crate) scripts: Vec<LuaSource>,
    skipped: Vec<String>,
}

impl ModBundle {
    /// Read a manager export and load the enabled Lua sources into memory.
    /// ZIP entries are read by name, with bounded sizes and no extraction.
    pub fn read(reader: impl Read) -> Result<Self, BundleError> {
        let data = bounded(reader, MAX_BUNDLE, "mod bundle")?;
        let mut bundle = archive(&data, "mod bundle")?;
        let profile: Profile =
            serde_json::from_slice(&entry(&mut bundle, "profile.json", MAX_MANIFEST)?)
                .map_err(|err| BundleError(format!("Invalid profile.json: {err}")))?;
        if profile.schema != 1 || profile.enabled.len() > MAX_ENABLED {
            return Err(BundleError(format!(
                "Expected profile schema 1 with up to {MAX_ENABLED} enabled packages."
            )));
        }

        let mut ids = HashSet::new();
        let mut scripts = Vec::new();
        let mut skipped = Vec::new();
        for expected in profile.enabled {
            if !valid_id(&expected.id) || !ids.insert(expected.id.clone()) {
                return Err(BundleError(format!(
                    "Invalid or duplicate package ID: {}",
                    expected.id
                )));
            }
            let path = format!("packages/{}.zip", expected.id);
            let bytes = entry(&mut bundle, &path, MAX_PACKAGE)?;
            let mut package = archive(&bytes, &path)?;
            let manifest: Manifest =
                serde_json::from_slice(&entry(&mut package, "mod.json", MAX_MANIFEST)?)
                    .map_err(|err| BundleError(format!("Invalid mod.json in {path}: {err}")))?;
            if manifest.schema != 1
                || manifest.id != expected.id
                || manifest.version != expected.version
                || manifest.language != expected.language
                || !matches!(manifest.kind.as_str(), "starter" | "script")
            {
                return Err(BundleError(format!(
                    "The manifest for {} does not match its profile record.",
                    expected.id
                )));
            }
            if manifest.language != "lua" {
                skipped.push(format!("{} ({})", manifest.id, manifest.language));
                continue;
            }
            let executable = manifest.entry.ends_with(".lua")
                && manifest.entry.split('/').all(|part| {
                    !part.is_empty()
                        && part != "."
                        && part != ".."
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                });
            if !executable {
                return Err(BundleError(format!(
                    "{} needs a relative Lua entry file.",
                    manifest.id
                )));
            }
            let source = String::from_utf8(entry(&mut package, &manifest.entry, MAX_SCRIPT)?)
                .map_err(|err| {
                    BundleError(format!("{} needs UTF-8 Lua source: {err}", manifest.id))
                })?;
            scripts.push(LuaSource {
                id: manifest.id,
                source,
            });
        }

        Ok(Self { scripts, skipped })
    }

    pub fn lua_mod_count(&self) -> usize {
        self.scripts.len()
    }

    pub fn skipped(&self) -> &[String] {
        &self.skipped
    }
}

fn valid_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    let alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    id.len() <= 64 && bytes.next().is_some_and(alnum) && bytes.all(|b| alnum(b) || b == b'-')
}

fn archive<'a>(bytes: &'a [u8], label: &str) -> Result<ZipArchive<Cursor<&'a [u8]>>, BundleError> {
    ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| BundleError(format!("Invalid ZIP {label}: {error}")))
}

fn entry(
    archive: &mut ZipArchive<impl Read + Seek>,
    name: &str,
    max: usize,
) -> Result<Vec<u8>, BundleError> {
    let file = archive
        .by_name(name)
        .map_err(|error| BundleError(format!("Cannot read {name}: {error}")))?;
    if !file.is_file() || file.size() > max as u64 {
        return Err(BundleError(format!(
            "{name} must be a file of at most {max} bytes."
        )));
    }
    bounded(file, max, name)
}

fn bounded(reader: impl Read, max: usize, label: &str) -> Result<Vec<u8>, BundleError> {
    let mut bytes = Vec::new();
    reader
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| BundleError(format!("Cannot read {label}: {error}")))?;
    if bytes.len() > max {
        return Err(BundleError(format!("{label} exceeds {max} bytes.")));
    }
    Ok(bytes)
}
