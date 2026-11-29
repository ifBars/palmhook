use std::{
    collections::{BTreeMap, HashSet},
    error::Error,
    fmt,
    io::{Cursor, Read, Seek},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use zip::ZipArchive;

const MAX_BUNDLE: usize = 32 * 1024 * 1024;
const MAX_PACKAGE: usize = 24 * 1024 * 1024;
const MAX_SCRIPT: usize = 128 * 1024;
const MAX_MANIFEST: usize = 16 * 1024;
const MAX_ENABLED: usize = 32;
/// Lua files one mod may hold, and their total size.
const MAX_MODULES: usize = 64;
const MAX_MODULE_BYTES: usize = 1024 * 1024;
/// Folder levels searched for Lua files below a loose mod's folder.
const MAX_FOLDER_DEPTH: usize = 4;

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

/// One Lua mod, read into memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaSource {
    pub id: String,
    pub version: String,
    /// The entry file's path inside the mod, such as `mod.lua`.
    pub entry: String,
    /// The entry file's text.
    pub source: String,
    /// Every Lua file in the mod by its `/`-separated path, the entry file
    /// included. `require` loads from here.
    pub modules: BTreeMap<String, String>,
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
            let manifest = manifest(&entry(&mut package, "mod.json", MAX_MANIFEST)?, &path)?;
            if manifest.id != expected.id
                || manifest.version != expected.version
                || manifest.language != expected.language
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
            let modules = zip_modules(&mut package, &manifest.id)?;
            scripts.push(source(manifest, modules)?);
        }

        Ok(Self { scripts, skipped })
    }

    /// Read one package ZIP: `mod.json` and its entry file at the top level.
    /// A package in another language is reported as skipped.
    pub fn read_package(reader: impl Read) -> Result<Self, BundleError> {
        let data = bounded(reader, MAX_PACKAGE, "mod package")?;
        Self::package(&data)
    }

    /// Read either kind of ZIP: a bundle (it has a `profile.json`) or a
    /// single package (it has a `mod.json`).
    pub fn read_any(reader: impl Read) -> Result<Self, BundleError> {
        let data = bounded(reader, MAX_BUNDLE, "mod ZIP")?;
        if archive(&data, "mod ZIP")?.by_name("profile.json").is_ok() {
            Self::read(Cursor::new(data))
        } else if data.len() > MAX_PACKAGE {
            Err(BundleError(format!(
                "mod package exceeds {MAX_PACKAGE} bytes."
            )))
        } else {
            Self::package(&data)
        }
    }

    fn package(data: &[u8]) -> Result<Self, BundleError> {
        let mut package = archive(data, "mod package")?;
        let manifest = manifest(
            &entry(&mut package, "mod.json", MAX_MANIFEST)?,
            "the package",
        )?;
        if !valid_id(&manifest.id) {
            return Err(BundleError(format!("Invalid package ID: {}", manifest.id)));
        }
        if manifest.language != "lua" {
            return Ok(Self {
                scripts: Vec::new(),
                skipped: vec![format!("{} ({})", manifest.id, manifest.language)],
            });
        }
        let modules = zip_modules(&mut package, &manifest.id)?;
        Ok(Self {
            scripts: vec![source(manifest, modules)?],
            skipped: Vec::new(),
        })
    }

    /// The Lua sources, in profile order.
    pub fn into_scripts(self) -> Vec<LuaSource> {
        self.scripts
    }

    pub fn lua_mod_count(&self) -> usize {
        self.scripts.len()
    }

    pub fn skipped(&self) -> &[String] {
        &self.skipped
    }
}

/// A loose mod folder: `mod.json` beside its entry file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderMod {
    pub script: LuaSource,
    /// The entry file that was read.
    pub entry: PathBuf,
    /// Every Lua file that was read, the entry file included, for change
    /// detection.
    pub files: Vec<PathBuf>,
}

/// Read a loose mod folder. `Ok(None)` when its manifest names another
/// language. The same size limits apply as inside a ZIP.
pub fn read_folder(folder: &Path) -> Result<Option<FolderMod>, BundleError> {
    let read = |path: &Path, max: usize| {
        let label = path.display().to_string();
        let file = std::fs::File::open(path)
            .map_err(|error| BundleError(format!("Cannot read {label}: {error}")))?;
        bounded(file, max, &label)
    };
    let manifest_path = folder.join("mod.json");
    let manifest = manifest(
        &read(&manifest_path, MAX_MANIFEST)?,
        &folder.display().to_string(),
    )?;
    if !valid_id(&manifest.id) {
        return Err(BundleError(format!("Invalid package ID: {}", manifest.id)));
    }
    if manifest.language != "lua" {
        return Ok(None);
    }
    let entry = folder.join(entry_path(&manifest)?);
    let mut found = Vec::new();
    lua_files(folder, "", 0, &mut found)?;
    let mut modules = Modules::new(&manifest.id);
    let mut files = Vec::with_capacity(found.len());
    for (path, file) in found {
        modules.add(path, read(&file, MAX_SCRIPT)?)?;
        files.push(file);
    }
    let modules = modules.files;
    Ok(Some(FolderMod {
        script: source(manifest, modules)?,
        entry,
        files,
    }))
}

/// Lua files below `dir`, by path relative to the mod folder. Names that
/// `require` could not reach are left out, as are hidden folders.
fn lua_files(
    dir: &Path,
    prefix: &str,
    depth: usize,
    found: &mut Vec<(String, PathBuf)>,
) -> Result<(), BundleError> {
    let entries = std::fs::read_dir(dir)
        .map_err(|error| BundleError(format!("Cannot read {}: {error}", dir.display())))?;
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !valid_part(name) {
            continue;
        }
        let path = format!("{prefix}{name}");
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() && depth < MAX_FOLDER_DEPTH && !name.starts_with('.') {
            lua_files(&entry.path(), &format!("{path}/"), depth + 1, found)?;
        } else if file_type.is_file() && name.ends_with(".lua") {
            found.push((path, entry.path()));
        }
    }
    Ok(())
}

/// The Lua files of one mod, with the count and size limits applied.
struct Modules<'a> {
    id: &'a str,
    files: BTreeMap<String, Vec<u8>>,
    total: usize,
}

impl<'a> Modules<'a> {
    fn new(id: &'a str) -> Self {
        Self {
            id,
            files: BTreeMap::new(),
            total: 0,
        }
    }

    fn add(&mut self, path: String, bytes: Vec<u8>) -> Result<(), BundleError> {
        self.total += bytes.len();
        if self.files.len() >= MAX_MODULES || self.total > MAX_MODULE_BYTES {
            return Err(BundleError(format!(
                "{} holds more Lua than a mod may: at most {MAX_MODULES} files and {MAX_MODULE_BYTES} bytes in all.",
                self.id
            )));
        }
        self.files.insert(path, bytes);
        Ok(())
    }
}

/// Every Lua file in a package ZIP that `require` could reach.
fn zip_modules(
    package: &mut ZipArchive<impl Read + Seek>,
    id: &str,
) -> Result<BTreeMap<String, Vec<u8>>, BundleError> {
    let names: Vec<String> = package
        .file_names()
        .filter(|name| name.ends_with(".lua") && valid_path(name))
        .map(str::to_owned)
        .collect();
    let mut modules = Modules::new(id);
    for name in names {
        let bytes = entry(package, &name, MAX_SCRIPT)?;
        modules.add(name, bytes)?;
    }
    Ok(modules.files)
}

fn manifest(bytes: &[u8], place: &str) -> Result<Manifest, BundleError> {
    let manifest: Manifest = serde_json::from_slice(bytes)
        .map_err(|err| BundleError(format!("Invalid mod.json in {place}: {err}")))?;
    if manifest.schema != 1 || !matches!(manifest.kind.as_str(), "starter" | "script") {
        return Err(BundleError(format!(
            "mod.json in {place} needs schema 1 and kind \"script\" or \"starter\"."
        )));
    }
    Ok(manifest)
}

/// The manifest's entry, if it is a relative path to a Lua file.
fn entry_path(manifest: &Manifest) -> Result<&str, BundleError> {
    if manifest.entry.ends_with(".lua") && valid_path(&manifest.entry) {
        Ok(&manifest.entry)
    } else {
        Err(BundleError(format!(
            "{} needs a relative Lua entry file.",
            manifest.id
        )))
    }
}

/// One part of a relative path inside a mod.
fn valid_part(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// A relative `/`-separated path inside a mod.
fn valid_path(path: &str) -> bool {
    path.split('/').all(valid_part)
}

fn source(manifest: Manifest, files: BTreeMap<String, Vec<u8>>) -> Result<LuaSource, BundleError> {
    let entry = entry_path(&manifest)?.to_owned();
    let mut modules = BTreeMap::new();
    for (path, bytes) in files {
        let text = String::from_utf8(bytes).map_err(|err| {
            BundleError(format!(
                "{} needs UTF-8 Lua source in {path}: {err}",
                manifest.id
            ))
        })?;
        modules.insert(path, text);
    }
    let source = modules
        .get(&entry)
        .cloned()
        .ok_or_else(|| BundleError(format!("Cannot read {entry}: the file is missing.")))?;
    Ok(LuaSource {
        id: manifest.id,
        version: manifest.version,
        entry,
        source,
        modules,
    })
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
