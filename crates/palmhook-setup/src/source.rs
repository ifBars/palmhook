//! Where the manifest and the release assets come from: the latest GitHub
//! release (the default) or a local folder laid out like one (`--from`).
//!
//! Both hand back bytes only. The caller checks every file's SHA-256 against
//! the manifest before it is put in place.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::error::{Error, Result, io};
use crate::hash::hex;
use crate::manifest::{self, Manifest};

/// The latest release's assets. GitHub redirects this to the newest release
/// that is not a draft or a pre-release, so no API call or token is needed.
///
/// The repository is not public yet, so this address answers 404 until the
/// first release is published. The download path is tested against a local
/// HTTP server (`tests/setup.rs`), not against GitHub.
pub const DEFAULT_URL: &str = "https://github.com/ifBars/palmhook/releases/latest/download";

const MAX_MANIFEST_BYTES: u64 = 1 << 20;
/// An enabled runtime is about 17 MB today; this only stops a runaway download.
const MAX_ASSET_BYTES: u64 = 1 << 30;

pub trait Source {
    /// A folder or URL, for messages and the install record.
    fn describe(&self) -> String;
    fn manifest(&self) -> Result<Manifest>;
    /// Writes the asset to `dest` and returns the SHA-256 of what was written.
    fn fetch(&self, asset: &str, dest: &Path) -> Result<String>;
}

fn copy_hashed(mut reader: impl Read, dest: &Path, what: &str) -> Result<String> {
    let mut file = File::create(dest).map_err(|e| io("cannot write", dest, e))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    let mut total = 0u64;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|e| Error::new(format!("{what}: {e}")))?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > MAX_ASSET_BYTES {
            return Err(Error::new(format!(
                "{what}: larger than any Palmhook asset; stopped"
            )));
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|e| io("cannot write", dest, e))?;
    }
    file.flush().map_err(|e| io("cannot write", dest, e))?;
    Ok(hex(&hasher.finalize()))
}

/// A folder holding `runtimes.json` and the assets it names.
/// `tools/make_release_folder.py` builds one.
pub struct FolderSource {
    dir: PathBuf,
}

impl FolderSource {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }
}

impl Source for FolderSource {
    fn describe(&self) -> String {
        self.dir.display().to_string()
    }

    fn manifest(&self) -> Result<Manifest> {
        let path = self.dir.join(manifest::FILE_NAME);
        let text = std::fs::read_to_string(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::new(format!(
                    "{} is not a Palmhook release folder: it has no {}.",
                    self.dir.display(),
                    manifest::FILE_NAME
                ))
            } else {
                io("cannot read", &path, e)
            }
        })?;
        Manifest::parse(&text)
    }

    fn fetch(&self, asset: &str, dest: &Path) -> Result<String> {
        let path = self.dir.join(asset);
        let file = File::open(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::new(format!(
                    "The release folder lists {asset} but does not have it ({}).",
                    path.display()
                ))
            } else {
                io("cannot read", &path, e)
            }
        })?;
        copy_hashed(file, dest, asset)
    }
}

/// Release assets over HTTP(S): `<base>/<asset name>`.
pub struct HttpSource {
    base: String,
    agent: ureq::Agent,
}

impl HttpSource {
    pub fn new(base: &str) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(60))
            .user_agent(concat!("palmhook-setup/", env!("CARGO_PKG_VERSION")))
            .build();
        Self {
            base: base.trim_end_matches('/').to_string(),
            agent,
        }
    }

    /// `Ok(None)` for 404, which here means "not published".
    fn get(&self, name: &str) -> Result<Option<ureq::Response>> {
        let url = format!("{}/{name}", self.base);
        match self.agent.get(&url).call() {
            Ok(response) => Ok(Some(response)),
            Err(ureq::Error::Status(404, _)) => Ok(None),
            Err(ureq::Error::Status(code, _)) => Err(Error::new(format!(
                "{url} answered HTTP {code}. Try again later."
            ))),
            Err(ureq::Error::Transport(transport)) => Err(Error::new(format!(
                "Could not reach {url}: {transport}.\n\
                 Check your internet connection, or install from a downloaded release folder \
                 with --from <folder>."
            ))),
        }
    }
}

impl Source for HttpSource {
    fn describe(&self) -> String {
        self.base.clone()
    }

    fn manifest(&self) -> Result<Manifest> {
        let Some(response) = self.get(manifest::FILE_NAME)? else {
            return Err(Error::new(format!(
                "No Palmhook release found yet at {}.\n\
                 Palmhook-enabled runtime builds are downloaded from the project's GitHub \
                 releases, and the first one may not be published yet. Nothing was changed.\n\
                 If you have a release folder (runtimes.json and its files), install from it \
                 with --from <folder>.",
                self.base
            )));
        };
        let mut text = String::new();
        response
            .into_reader()
            .take(MAX_MANIFEST_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|e| Error::new(format!("{}: {e}", manifest::FILE_NAME)))?;
        if text.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(Error::new(format!(
                "{} is too large to be real",
                manifest::FILE_NAME
            )));
        }
        Manifest::parse(&text)
    }

    fn fetch(&self, asset: &str, dest: &Path) -> Result<String> {
        let Some(response) = self.get(asset)? else {
            return Err(Error::new(format!(
                "The release at {} lists {asset} but does not have it. \
                 It may still be uploading; try again in a few minutes.",
                self.base
            )));
        };
        copy_hashed(response.into_reader(), dest, asset)
    }
}
