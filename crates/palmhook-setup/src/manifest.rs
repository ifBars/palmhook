//! `runtimes.json`: which runtime executables Palmhook supports, and which
//! release assets to install for each. Published with every release and read
//! from there, or from a local release folder (`--from`).
//!
//! The format is documented in `installer/README.md`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::hash::is_sha256;

/// The manifest schema this installer reads.
pub const SCHEMA: u32 = 1;
pub const FILE_NAME: &str = "runtimes.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    /// The Palmhook release these assets belong to.
    pub palmhook: String,
    #[serde(default)]
    pub runtimes: Vec<RuntimeEntry>,
    #[serde(default)]
    pub mods: Vec<ModEntry>,
}

/// One supported runtime executable, matched by `executable` + `original_sha256`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeEntry {
    /// Name the player sees, such as `ScarlettPort`.
    pub runtime: String,
    /// Version label the player sees, such as `0.5.7`.
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub upstream: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub upstream_commit: String,
    /// File name of the runtime's executable, such as `scarlett.exe`.
    pub executable: String,
    /// SHA-256 of the unmodified executable this entry matches.
    pub original_sha256: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub adapter: String,
    /// Release asset holding the Palmhook-enabled executable. Absent when the
    /// runtime has the Palmhook host built in: then only mods are installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_sha256: Option<String>,
    /// File name the enabled executable gets beside the original.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_as: Option<String>,
    /// Prefix of the runtime's settings, such as `SCARLETT_`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub env_prefix: String,
    /// `verified-in-game`, `in-progress` or `experimental`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// Shown after install: how this runtime is started with the enabled build.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

/// One mod DLL installed into `mods`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModEntry {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    pub asset: String,
    pub asset_sha256: String,
    /// Always `mods/<file>.dll`.
    pub install_as: String,
}

/// The enabled build of a runtime entry, when it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnabledBuild<'a> {
    pub asset: &'a str,
    pub sha256: &'a str,
    pub install_as: &'a str,
}

impl RuntimeEntry {
    pub fn enabled(&self) -> Option<EnabledBuild<'_>> {
        Some(EnabledBuild {
            asset: self.asset.as_deref()?,
            sha256: self.asset_sha256.as_deref()?,
            install_as: self.install_as.as_deref()?,
        })
    }

    pub fn label(&self) -> String {
        format!("{} {}", self.runtime, self.version)
    }
}

/// How an executable on disk relates to the manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match<'a> {
    /// The unmodified runtime: install the enabled build beside it.
    Original(&'a RuntimeEntry),
    /// Already a Palmhook-enabled build (the host is built in, or the file is
    /// the enabled build itself): only mods and the launcher are installed.
    Enabled(&'a RuntimeEntry),
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self> {
        // Check the schema before the shape, so a newer manifest gives the
        // "update the installer" message and not a field error.
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|e| Error::new(format!("{FILE_NAME} is not valid JSON: {e}")))?;
        let schema = value.get("schema").and_then(serde_json::Value::as_u64);
        if schema != Some(u64::from(SCHEMA)) {
            return Err(Error::new(format!(
                "{FILE_NAME} has schema {} but this installer reads schema {SCHEMA}. \
                 Download the newest palmhook-setup.",
                schema.map_or_else(|| "none".to_string(), |s| s.to_string())
            )));
        }
        let mut manifest: Manifest = serde_json::from_value(value)
            .map_err(|e| Error::new(format!("{FILE_NAME} is not a Palmhook manifest: {e}")))?;
        manifest.normalise();
        manifest.validate()?;
        Ok(manifest)
    }

    fn normalise(&mut self) {
        for runtime in &mut self.runtimes {
            runtime.original_sha256.make_ascii_lowercase();
            if let Some(sha) = &mut runtime.asset_sha256 {
                sha.make_ascii_lowercase();
            }
        }
        for entry in &mut self.mods {
            entry.asset_sha256.make_ascii_lowercase();
            entry.install_as = entry.install_as.replace('\\', "/");
        }
    }

    /// The manifest is downloaded, so nothing in it may name a path outside
    /// the runtime folder or replace the original executable.
    pub fn validate(&self) -> Result<()> {
        let bad = |what: String| Err(Error::new(format!("{FILE_NAME}: {what}")));
        for runtime in &self.runtimes {
            let label = runtime.label();
            if !plain_name(&runtime.executable, "exe") {
                return bad(format!(
                    "{label}: bad executable name {:?}",
                    runtime.executable
                ));
            }
            if !is_sha256(&runtime.original_sha256) {
                return bad(format!("{label}: original_sha256 is not a SHA-256"));
            }
            let parts = [
                runtime.asset.is_some(),
                runtime.asset_sha256.is_some(),
                runtime.install_as.is_some(),
            ];
            if parts.iter().any(|&p| p) != parts.iter().all(|&p| p) {
                return bad(format!(
                    "{label}: asset, asset_sha256 and install_as must be given together"
                ));
            }
            if let Some(enabled) = runtime.enabled() {
                if !plain_name(enabled.asset, "") {
                    return bad(format!("{label}: bad asset name {:?}", enabled.asset));
                }
                if !is_sha256(enabled.sha256) {
                    return bad(format!("{label}: asset_sha256 is not a SHA-256"));
                }
                if !plain_name(enabled.install_as, "exe") {
                    return bad(format!("{label}: bad install_as {:?}", enabled.install_as));
                }
                if enabled.install_as.eq_ignore_ascii_case(&runtime.executable) {
                    return bad(format!("{label}: install_as would replace the original"));
                }
            }
        }
        for (index, entry) in self.mods.iter().enumerate() {
            if !plain_name(&entry.asset, "") {
                return bad(format!(
                    "mod {}: bad asset name {:?}",
                    entry.name, entry.asset
                ));
            }
            if !is_sha256(&entry.asset_sha256) {
                return bad(format!("mod {}: asset_sha256 is not a SHA-256", entry.name));
            }
            let file = entry.install_as.strip_prefix("mods/").unwrap_or("");
            if !plain_name(file, "dll") {
                return bad(format!(
                    "mod {}: install_as must be mods/<file>.dll, not {:?}",
                    entry.name, entry.install_as
                ));
            }
            if self.mods[..index]
                .iter()
                .any(|other| other.install_as.eq_ignore_ascii_case(&entry.install_as))
            {
                return bad(format!("two mods install as {}", entry.install_as));
            }
        }
        Ok(())
    }

    /// Finds the entry for an executable by file name and SHA-256.
    pub fn identify(&self, exe_name: &str, sha256: &str) -> Option<Match<'_>> {
        let named = || {
            self.runtimes
                .iter()
                .filter(|r| r.executable.eq_ignore_ascii_case(exe_name))
        };
        if let Some(entry) = named().find(|r| r.original_sha256 == sha256) {
            return Some(if entry.asset.is_some() {
                Match::Original(entry)
            } else {
                Match::Enabled(entry)
            });
        }
        named()
            .find(|r| r.asset_sha256.as_deref() == Some(sha256))
            .map(Match::Enabled)
    }

    /// True when some enabled build installs under this file name, for a
    /// player who points at `scarlett-palmhook.exe` instead of the original.
    pub fn is_enabled_name(&self, file_name: &str) -> bool {
        self.runtimes.iter().any(|r| {
            r.install_as
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(file_name))
        })
    }

    /// Executable names to look for, lowercase: the built-in ones and any the
    /// manifest adds.
    pub fn executable_names(&self) -> Vec<String> {
        let mut names: Vec<String> = crate::detect::KNOWN_EXECUTABLES
            .iter()
            .map(|n| n.to_string())
            .collect();
        for runtime in &self.runtimes {
            let name = runtime.executable.to_ascii_lowercase();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// Versions the manifest knows for an executable name, for the refusal text.
    pub fn known_versions(&self, exe_name: &str) -> Vec<String> {
        let mut versions = Vec::new();
        for runtime in &self.runtimes {
            if runtime.executable.eq_ignore_ascii_case(exe_name) {
                let label = runtime.label();
                if !versions.contains(&label) {
                    versions.push(label);
                }
            }
        }
        versions
    }
}

/// A file name with no folder part, no drive, no reserved characters and,
/// when `extension` is given, that extension.
pub fn plain_name(name: &str, extension: &str) -> bool {
    let ok = !name.is_empty()
        && name.len() <= 120
        && name != "."
        && name != ".."
        && !name.ends_with(['.', ' '])
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-+ ()".contains(c));
    let path = Path::new(name);
    ok && (extension.is_empty()
        || path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn sample(install_as: &str, mod_as: &str) -> String {
        format!(
            r#"{{"schema":1,"palmhook":"0.1.0","runtimes":[{{"runtime":"ScarlettPort",
            "version":"0.5.7","executable":"scarlett.exe","original_sha256":"{}",
            "asset":"scarlettport-0.5.7-palmhook-0.1.0.exe","asset_sha256":"{B}",
            "install_as":"{install_as}","env_prefix":"SCARLETT_"}}],
            "mods":[{{"name":"palmhook-menu","asset":"palmhook_menu.dll",
            "asset_sha256":"{B}","install_as":"{mod_as}"}}]}}"#,
            A.to_uppercase()
        )
    }

    #[test]
    fn parses_and_identifies() {
        let manifest = Manifest::parse(&sample("scarlett-palmhook.exe", "mods/palmhook_menu.dll"))
            .expect("valid");
        assert!(matches!(
            manifest.identify("Scarlett.EXE", A),
            Some(Match::Original(_))
        ));
        assert!(matches!(
            manifest.identify("scarlett.exe", B),
            Some(Match::Enabled(_))
        ));
        assert_eq!(manifest.identify("victory.exe", A), None);
        assert_eq!(manifest.identify("scarlett.exe", &"c".repeat(64)), None);
        assert!(manifest.is_enabled_name("SCARLETT-palmhook.exe"));
        assert_eq!(
            manifest.known_versions("scarlett.exe"),
            ["ScarlettPort 0.5.7"]
        );
    }

    #[test]
    fn rejects_paths_and_overwrites() {
        for (install_as, mod_as) in [
            ("../scarlett-palmhook.exe", "mods/palmhook_menu.dll"),
            ("scarlett.exe", "mods/palmhook_menu.dll"),
            ("SCARLETT.EXE", "mods/palmhook_menu.dll"),
            ("scarlett-palmhook.cmd", "mods/palmhook_menu.dll"),
            ("scarlett-palmhook.exe", "palmhook_menu.dll"),
            ("scarlett-palmhook.exe", "mods/../palmhook_menu.dll"),
            ("scarlett-palmhook.exe", "mods/sub/palmhook_menu.dll"),
            ("scarlett-palmhook.exe", "C:/mods/palmhook_menu.dll"),
            ("scarlett-palmhook.exe", "mods/palmhook_menu.exe"),
        ] {
            let result = Manifest::parse(&sample(install_as, mod_as));
            assert!(result.is_err(), "{install_as} {mod_as} must be refused");
        }
    }

    #[test]
    fn newer_schema_asks_for_a_newer_installer() {
        let error = Manifest::parse(r#"{"schema":2,"whatever":true}"#).unwrap_err();
        assert!(error.message.contains("newest palmhook-setup"), "{error}");
    }

    #[test]
    fn builtin_runtime_has_no_asset() {
        let text = format!(
            r#"{{"schema":1,"palmhook":"0.1.0","runtimes":[{{"runtime":"X","version":"1",
            "executable":"victory.exe","original_sha256":"{A}"}}]}}"#
        );
        let manifest = Manifest::parse(&text).expect("valid");
        assert!(matches!(
            manifest.identify("victory.exe", A),
            Some(Match::Enabled(_))
        ));
        let half = text.replace(
            r#""original_sha256""#,
            r#""asset":"x.exe","original_sha256""#,
        );
        assert!(Manifest::parse(&half).is_err());
    }
}
