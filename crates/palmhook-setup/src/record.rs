//! `palmhook-install.json`: what the installer put into a runtime folder.
//!
//! It is the only thing `--status`, updates, repairs and `--uninstall` trust:
//! a file is the installer's when the record lists it with the hash it still
//! has. Anything else in the folder belongs to the player.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result, io};

pub const FILE_NAME: &str = "palmhook-install.json";
pub const SCHEMA: u32 = 1;

fn default_install_menu() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The Palmhook-enabled runtime executable.
    Runtime,
    /// A mod DLL in `mods`.
    Mod,
    /// `Play with Palmhook.cmd`.
    Launcher,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordFile {
    /// Relative to the runtime folder, with forward slashes.
    pub path: String,
    pub kind: Kind,
    pub sha256: String,
    /// The release asset or mod name it came from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordRuntime {
    pub runtime: String,
    pub version: String,
    /// The original executable, which the installer never changes.
    pub executable: String,
    pub original_sha256: String,
    /// The executable the launcher starts.
    pub starts: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub schema: u32,
    /// The Palmhook release that was installed.
    pub palmhook: String,
    /// The installer that wrote this record.
    pub installer: String,
    /// Where the files came from: a URL or a folder.
    pub source: String,
    /// Menu choice to use on later updates. Older records always included it.
    #[serde(default = "default_install_menu")]
    pub install_menu: bool,
    pub runtime: RecordRuntime,
    /// True when the installer made the `mods` folder, so uninstall may remove
    /// it once it is empty.
    #[serde(default)]
    pub created_mods_dir: bool,
    pub files: Vec<RecordFile>,
}

impl Record {
    /// `None` when the folder has no record.
    pub fn read(dir: &Path) -> Result<Option<Self>> {
        let path = dir.join(FILE_NAME);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io("cannot read", &path, e)),
        };
        let record: Record = serde_json::from_str(&text).map_err(|e| {
            Error::new(format!(
                "{} is damaged ({e}). Fix or delete it, then run palmhook-setup again.",
                path.display()
            ))
        })?;
        if record.schema != SCHEMA {
            return Err(Error::new(format!(
                "{} was written by a newer palmhook-setup (schema {}). Use that version.",
                path.display(),
                record.schema
            )));
        }
        // The record sits in a folder the player owns; never follow a path in
        // it out of that folder.
        for file in &record.files {
            let ok = match file.path.split_once('/') {
                None => crate::manifest::plain_name(&file.path, ""),
                Some((folder, name)) => {
                    folder == crate::install::MODS_DIR && crate::manifest::plain_name(name, "")
                }
            };
            if !ok || file.path.eq_ignore_ascii_case(&record.runtime.executable) {
                return Err(Error::new(format!(
                    "{} lists a path it must not: {:?}",
                    path.display(),
                    file.path
                )));
            }
        }
        Ok(Some(record))
    }

    pub fn file(&self, path: &str) -> Option<&RecordFile> {
        self.files
            .iter()
            .find(|f| f.path.eq_ignore_ascii_case(path))
    }

    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("a record always serialises");
        text.push('\n');
        text
    }
}
