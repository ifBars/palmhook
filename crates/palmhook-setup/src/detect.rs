//! Finding runtime executables in the places a player points at.

use std::path::{Path, PathBuf};

/// Runtime executables looked for without a manifest, lowercase.
pub const KNOWN_EXECUTABLES: [&str; 3] =
    ["scarlett.exe", "scarlettport-runtime.exe", "victory.exe"];

/// At most this many subfolders are looked into, so pointing at a huge folder
/// stays quick.
const MAX_SUBFOLDERS: usize = 256;

/// A runtime executable that was found. Its hash is computed by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The runtime folder: everything is installed here.
    pub dir: PathBuf,
    /// The runtime's own executable.
    pub exe: PathBuf,
    /// Its file name as it is on disk.
    pub exe_name: String,
}

/// The name shown for an executable the manifest does not know.
pub fn runtime_guess(exe_name: &str) -> &'static str {
    match exe_name.to_ascii_lowercase().as_str() {
        "scarlett.exe" | "scarlettport-runtime.exe" => "ScarlettPort",
        "victory.exe" => "VIctory (say which fork)",
        _ => "",
    }
}

/// Removes the quotes Windows adds around a dragged path, and blanks.
pub fn clean_path(text: &str) -> PathBuf {
    let text = text.trim();
    let text = text.strip_prefix('"').unwrap_or(text);
    let text = text.strip_suffix('"').unwrap_or(text);
    PathBuf::from(text.trim())
}

fn in_folder(dir: &Path, names: &[String]) -> Vec<Candidate> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if names.contains(&name.to_ascii_lowercase()) && entry.path().is_file() {
            found.push(Candidate {
                dir: dir.to_path_buf(),
                exe: entry.path(),
                exe_name: name,
            });
        }
    }
    found.sort_by(|a, b| a.exe_name.cmp(&b.exe_name));
    found
}

/// Runtime executables at `path`.
///
/// - A runtime executable: that one.
/// - Any other file (the enabled build, the launcher, a mod): the runtimes in
///   its folder.
/// - A folder: the runtimes in it, or with `deep`, in its direct subfolders
///   when it has none itself.
pub fn find(path: &Path, names: &[String], deep: bool) -> Vec<Candidate> {
    if path.is_file() {
        let dir = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if names.contains(&name.to_ascii_lowercase()) {
            return vec![Candidate {
                dir,
                exe: path.to_path_buf(),
                exe_name: name,
            }];
        }
        return in_folder(&dir, names);
    }
    if !path.is_dir() {
        return Vec::new();
    }
    let here = in_folder(path, names);
    if !here.is_empty() || !deep {
        return here;
    }
    let mut subfolders: Vec<PathBuf> = std::fs::read_dir(path)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .take(MAX_SUBFOLDERS)
                .collect()
        })
        .unwrap_or_default();
    subfolders.sort();
    subfolders
        .iter()
        .flat_map(|sub| in_folder(sub, names))
        .collect()
}

/// `find` over several places, without duplicates.
pub fn find_all(places: &[(PathBuf, bool)], names: &[String]) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for (place, deep) in places {
        for candidate in find(place, names, *deep) {
            let key =
                std::fs::canonicalize(&candidate.exe).unwrap_or_else(|_| candidate.exe.clone());
            if !seen.contains(&key) {
                seen.push(key);
                found.push(candidate);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_dragged_paths() {
        assert_eq!(
            clean_path("  \"C:\\Games\\My Runtime\"\r\n"),
            PathBuf::from("C:\\Games\\My Runtime")
        );
        assert_eq!(clean_path("D:\\rt"), PathBuf::from("D:\\rt"));
        assert_eq!(clean_path("  "), PathBuf::new());
    }

    #[test]
    fn guesses_by_name() {
        assert_eq!(runtime_guess("Scarlett.exe"), "ScarlettPort");
        assert!(runtime_guess("victory.exe").starts_with("VIctory"));
        assert_eq!(runtime_guess("other.exe"), "");
    }
}
