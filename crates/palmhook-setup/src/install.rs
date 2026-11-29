//! Planning and applying an install, and removing one.
//!
//! The rules that keep the player's files safe:
//!
//! - The original runtime executable is only ever read.
//! - Everything is fetched and hash-checked into temporary files first. A
//!   failed download or a wrong hash leaves the folder as it was.
//! - A file that is in the way and is neither the wanted one nor one the
//!   install record knows is kept as `<name>.bak` before it is replaced.
//! - Uninstall removes a file only when the record lists it and its hash
//!   still matches. Other files, such as the player's own mods, stay.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::detect::Candidate;
use crate::error::{Error, Result, io};
use crate::hash::{sha256_bytes, sha256_file};
use crate::manifest::{Manifest, Match, RuntimeEntry};
use crate::record::{self, Kind, Record, RecordFile, RecordRuntime};
use crate::source::Source;

pub const MODS_DIR: &str = "mods";
pub const LAUNCHER: &str = "Play with Palmhook.cmd";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Already the wanted file.
    Keep,
    /// Not there yet.
    Add,
    /// An older file of ours, by the install record.
    Update,
    /// Something else is there: it is kept as `.bak`, then replaced.
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A release asset, by name.
    Asset(String),
    /// Text the installer writes itself (the launcher).
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Relative to the runtime folder, with forward slashes.
    pub path: String,
    pub kind: Kind,
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub origin: Origin,
    pub change: Change,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub dir: PathBuf,
    pub entry: RuntimeEntry,
    /// False when the runtime already has Palmhook built in and only mods and
    /// the launcher are installed.
    pub beside: bool,
    /// The executable the launcher starts.
    pub starts: String,
    pub items: Vec<Item>,
    /// Files of an earlier install that this release no longer has, still
    /// unchanged: they are removed.
    pub stale: Vec<RecordFile>,
    pub create_mods_dir: bool,
    /// The record after the install.
    pub record: Record,
    pub record_changed: bool,
    pub had_record: bool,
}

impl Plan {
    /// Nothing to do: every file and the record are as this release wants.
    pub fn is_current(&self) -> bool {
        self.items.iter().all(|item| item.change == Change::Keep)
            && self.stale.is_empty()
            && !self.create_mods_dir
            && !self.record_changed
    }
}

fn local(dir: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(dir.to_path_buf(), |path, part| path.join(part))
}

/// The launcher: starts the enabled build with every argument passed through,
/// so it is used exactly as the runtime's own executable is.
pub fn launcher_text(starts: &str) -> String {
    let lines = [
        "@echo off".to_string(),
        "setlocal DisableDelayedExpansion".to_string(),
        "rem Play with Palmhook: starts the runtime with mods.".to_string(),
        "rem Written by palmhook-setup. It is rewritten on update and removed on uninstall."
            .to_string(),
        "rem".to_string(),
        "rem Every argument is passed on, so use this file the way you use".to_string(),
        "rem the original exe. Mods load from the \"mods\" folder beside it.".to_string(),
        "rem Mods only read the game unless VI_COMPANION_MUTATION=1 is set before the start."
            .to_string(),
        "pushd \"%~dp0\" || exit /b 1".to_string(),
        format!("\"%~dp0{starts}\" %*"),
        "set \"PALMHOOK_EXIT=%ERRORLEVEL%\"".to_string(),
        "popd".to_string(),
        "if not \"%PALMHOOK_EXIT%\"==\"0\" if \"%~1\"==\"\" pause".to_string(),
        "exit /b %PALMHOOK_EXIT%".to_string(),
    ];
    let mut text = lines.join("\r\n");
    text.push_str("\r\n");
    text
}

pub(crate) fn is_menu(path: &str) -> bool {
    path.eq_ignore_ascii_case("mods/palmhook_menu.dll")
}

/// Works out what an install into the candidate's folder would do. Reads only.
pub fn plan(
    candidate: &Candidate,
    original_sha256: &str,
    found: Match<'_>,
    manifest: &Manifest,
    source: &str,
    menu: Option<bool>,
) -> Result<Plan> {
    let dir = &candidate.dir;
    let (entry, beside) = match found {
        Match::Original(entry) => (entry, true),
        Match::Enabled(entry) => (entry, false),
    };
    let old = Record::read(dir)?;
    if let Some(old) = &old
        && !old
            .runtime
            .executable
            .eq_ignore_ascii_case(&candidate.exe_name)
    {
        return Err(Error::new(format!(
            "{} already has a Palmhook install for {}. Remove it first with --uninstall, \
             or point the installer at {} instead.",
            dir.display(),
            old.runtime.executable,
            old.runtime.executable
        )));
    }

    let mut wanted: Vec<(String, Kind, String, String, String, Origin)> = Vec::new();
    let mut starts = candidate.exe_name.clone();
    if beside {
        let enabled = entry
            .enabled()
            .expect("Match::Original has an enabled build");
        starts = enabled.install_as.to_string();
        wanted.push((
            enabled.install_as.to_string(),
            Kind::Runtime,
            enabled.asset.to_string(),
            manifest.palmhook.clone(),
            enabled.sha256.to_string(),
            Origin::Asset(enabled.asset.to_string()),
        ));
    }
    let install_menu =
        menu.unwrap_or_else(|| old.as_ref().is_none_or(|record| record.install_menu));
    for entry in &manifest.mods {
        if !install_menu && is_menu(&entry.install_as) {
            continue;
        }
        wanted.push((
            entry.install_as.clone(),
            Kind::Mod,
            entry.name.clone(),
            entry.version.clone(),
            entry.asset_sha256.clone(),
            Origin::Asset(entry.asset.clone()),
        ));
    }
    let launcher = launcher_text(&starts);
    wanted.push((
        LAUNCHER.to_string(),
        Kind::Launcher,
        String::new(),
        String::new(),
        sha256_bytes(launcher.as_bytes()),
        Origin::Text(launcher),
    ));

    let mut items = Vec::new();
    for (path, kind, name, version, sha256, origin) in wanted {
        // The manifest check already forbids this; the original is never a target.
        if path.eq_ignore_ascii_case(&candidate.exe_name) {
            return Err(Error::new(format!(
                "refusing to write over the original {path}"
            )));
        }
        let target = local(dir, &path);
        let change = if !target.exists() {
            Change::Add
        } else {
            let have = sha256_file(&target)?;
            if have == sha256 {
                Change::Keep
            } else if old
                .as_ref()
                .and_then(|r| r.file(&path))
                .is_some_and(|f| f.sha256 == have)
            {
                Change::Update
            } else {
                Change::Replace
            }
        };
        items.push(Item {
            path,
            kind,
            name,
            version,
            sha256,
            origin,
            change,
        });
    }

    let mut stale = Vec::new();
    if let Some(old) = &old {
        for file in &old.files {
            if items
                .iter()
                .any(|item| item.path.eq_ignore_ascii_case(&file.path))
            {
                continue;
            }
            let target = local(dir, &file.path);
            if target.is_file() && sha256_file(&target)? == file.sha256 {
                stale.push(file.clone());
            }
        }
    }

    let create_mods_dir = !dir.join(MODS_DIR).is_dir();
    let record = Record {
        schema: record::SCHEMA,
        palmhook: manifest.palmhook.clone(),
        installer: concat!("palmhook-setup ", env!("CARGO_PKG_VERSION")).to_string(),
        source: source.to_string(),
        install_menu,
        runtime: RecordRuntime {
            runtime: entry.runtime.clone(),
            version: entry.version.clone(),
            executable: candidate.exe_name.clone(),
            original_sha256: original_sha256.to_string(),
            starts: starts.clone(),
            status: entry.status.clone(),
        },
        created_mods_dir: create_mods_dir || old.as_ref().is_some_and(|r| r.created_mods_dir),
        files: items
            .iter()
            .map(|item| RecordFile {
                path: item.path.clone(),
                kind: item.kind,
                sha256: item.sha256.clone(),
                name: item.name.clone(),
                version: item.version.clone(),
            })
            .collect(),
    };
    Ok(Plan {
        dir: dir.clone(),
        entry: entry.clone(),
        beside,
        starts,
        items,
        stale,
        create_mods_dir,
        record_changed: old.as_ref() != Some(&record),
        had_record: old.is_some(),
        record,
    })
}

/// One line per file of the plan, for the player and for `--dry-run`.
pub fn describe(plan: &Plan, out: &mut dyn Write) {
    for item in &plan.items {
        let what = match item.change {
            Change::Keep => "up to date",
            Change::Add => "add",
            Change::Update => "update",
            Change::Replace => "replace (the file there now is kept as .bak)",
        };
        let _ = writeln!(out, "    {:<28} {what}", item.path);
    }
    for file in &plan.stale {
        let _ = writeln!(
            out,
            "    {:<28} remove (not selected for this install)",
            file.path
        );
    }
}

fn temp_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!(
        ".palmhook-setup-{}-{index}.part",
        std::process::id()
    ))
}

fn backup_path(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    (0..)
        .map(|n| {
            let suffix = if n == 0 {
                ".bak".to_string()
            } else {
                format!(".bak{n}")
            };
            target.with_file_name(format!("{name}{suffix}"))
        })
        .find(|path| !path.exists())
        .expect("some backup name is free")
}

fn replace_hint(target: &Path, error: std::io::Error) -> Error {
    Error::new(format!(
        "cannot write {}: {error}\nIs the game or the runtime still running? Close it and run \
         palmhook-setup again; it continues where it stopped.",
        target.display()
    ))
}

/// Carries out the plan. Fetches and checks everything before touching a
/// file the player can see.
pub fn apply(plan: &Plan, source: &dyn Source, out: &mut dyn Write) -> Result<()> {
    let dir = &plan.dir;
    let mut staged: Vec<(PathBuf, &Item)> = Vec::new();
    let cleanup = |staged: &[(PathBuf, &Item)]| {
        for (temp, _) in staged {
            let _ = std::fs::remove_file(temp);
        }
    };

    for (index, item) in plan.items.iter().enumerate() {
        if item.change == Change::Keep {
            continue;
        }
        let temp = temp_path(dir, index);
        let fetched = match &item.origin {
            Origin::Asset(asset) => {
                let _ = writeln!(out, "  Getting {asset} ...");
                source.fetch(asset, &temp)
            }
            Origin::Text(text) => std::fs::write(&temp, text)
                .map(|()| sha256_bytes(text.as_bytes()))
                .map_err(|e| io("cannot write", &temp, e)),
        };
        staged.push((temp, item));
        let have = match fetched {
            Ok(have) => have,
            Err(error) => {
                cleanup(&staged);
                return Err(Error::new(format!("{error}\nNothing was changed.")));
            }
        };
        if have != item.sha256 {
            cleanup(&staged);
            let name = match &item.origin {
                Origin::Asset(asset) => asset.as_str(),
                Origin::Text(_) => item.path.as_str(),
            };
            return Err(Error::new(format!(
                "{name} does not match its SHA-256 in the manifest, so it was not installed.\n  \
                 expected {}\n  received {have}\n\
                 The download may be damaged or the release incomplete. Try again later. \
                 Nothing was changed.",
                item.sha256
            )));
        }
    }

    let mods = dir.join(MODS_DIR);
    if plan.create_mods_dir
        && let Err(error) = std::fs::create_dir_all(&mods)
    {
        cleanup(&staged);
        return Err(io("cannot create", &mods, error));
    }
    for (index, (temp, item)) in staged.iter().enumerate() {
        let target = local(dir, &item.path);
        let placed = (|| {
            if item.change == Change::Replace {
                let backup = backup_path(&target);
                std::fs::rename(&target, &backup).map_err(|e| replace_hint(&target, e))?;
                let _ = writeln!(
                    out,
                    "  Kept the {} that was there as {}",
                    item.path,
                    backup.file_name().unwrap_or_default().to_string_lossy()
                );
            }
            std::fs::rename(temp, &target).map_err(|e| replace_hint(&target, e))
        })();
        if let Err(error) = placed {
            cleanup(&staged[index..]);
            return Err(error);
        }
        let verb = if item.change == Change::Add {
            "Installed"
        } else {
            "Updated"
        };
        let _ = writeln!(out, "  {verb} {}", item.path);
    }
    for file in &plan.stale {
        let target = local(dir, &file.path);
        if target.is_file() && sha256_file(&target)? == file.sha256 {
            std::fs::remove_file(&target).map_err(|e| io("cannot remove", &target, e))?;
            let _ = writeln!(out, "  Removed {}", file.path);
        }
    }
    write_record(dir, &plan.record)
}

fn write_record(dir: &Path, record: &Record) -> Result<()> {
    let path = dir.join(record::FILE_NAME);
    let temp = dir.join(format!(".{}.part", record::FILE_NAME));
    std::fs::write(&temp, record.to_json()).map_err(|e| io("cannot write", &temp, e))?;
    std::fs::rename(&temp, &path).map_err(|e| io("cannot write", &path, e))
}

/// How a recorded file looks on disk now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Intact,
    Changed,
    Missing,
}

pub fn states(dir: &Path, record: &Record) -> Result<Vec<(RecordFile, State)>> {
    let mut all = Vec::new();
    for file in &record.files {
        let target = local(dir, &file.path);
        let state = if !target.is_file() {
            State::Missing
        } else if sha256_file(&target)? == file.sha256 {
            State::Intact
        } else {
            State::Changed
        };
        all.push((file.clone(), state));
    }
    Ok(all)
}

/// Other `.dll` files in `mods`: the player's own mods.
pub fn other_mods(dir: &Path, record: &Record) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join(MODS_DIR))
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|name| {
                    name.to_ascii_lowercase().ends_with(".dll")
                        && record.file(&format!("{MODS_DIR}/{name}")).is_none()
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Removal {
    pub removed: Vec<String>,
    /// Changed since the install: left for the player.
    pub kept: Vec<String>,
    pub removed_mods_dir: bool,
}

/// Removes what the record lists and nothing else. With `dry_run`, reports
/// what it would remove.
pub fn uninstall(dir: &Path, record: &Record, dry_run: bool) -> Result<Removal> {
    let mut removal = Removal::default();
    for (file, state) in states(dir, record)? {
        match state {
            State::Missing => {}
            State::Changed => removal.kept.push(file.path),
            State::Intact => {
                if !dry_run {
                    let target = local(dir, &file.path);
                    std::fs::remove_file(&target).map_err(|e| replace_hint(&target, e))?;
                }
                removal.removed.push(file.path);
            }
        }
    }
    let mods = dir.join(MODS_DIR);
    if record.created_mods_dir && mods.is_dir() {
        let left = std::fs::read_dir(&mods)
            .map(|entries| entries.count())
            .unwrap_or(1);
        let ours = removal
            .removed
            .iter()
            .filter(|p| p.starts_with("mods/"))
            .count();
        if dry_run {
            removal.removed_mods_dir = left == ours;
        } else if left == 0 {
            removal.removed_mods_dir = std::fs::remove_dir(&mods).is_ok();
        }
    }
    if !dry_run {
        let path = dir.join(record::FILE_NAME);
        std::fs::remove_file(&path).map_err(|e| io("cannot remove", &path, e))?;
    }
    Ok(removal)
}
