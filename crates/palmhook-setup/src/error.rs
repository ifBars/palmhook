//! One error type: a message for the player and the exit code to end with.

use std::fmt;

/// Exit codes. Scripts can tell the refusals apart.
pub mod code {
    pub const OK: i32 = 0;
    /// Something failed: a download, a hash check, a file operation.
    pub const FAILED: i32 = 1;
    /// Bad arguments, or no runtime was found.
    pub const USAGE: i32 = 2;
    /// The runtime's executable is not in the manifest. Nothing was changed.
    pub const UNKNOWN_RUNTIME: i32 = 3;
    /// The runtime is running. Nothing was changed.
    pub const RUNNING: i32 = 4;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub code: i32,
    pub message: String,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            code: code::FAILED,
            message: message.into(),
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            code: code::USAGE,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Adds the path to an I/O error, which on its own names no file.
pub fn io(what: &str, path: &std::path::Path, error: std::io::Error) -> Error {
    Error::new(format!("{what} {}: {error}", path.display()))
}
