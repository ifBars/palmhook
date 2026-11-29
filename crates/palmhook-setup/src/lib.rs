//! The Palmhook installer.
//!
//! `palmhook-setup` finds a runtime (ScarlettPort, VIctory-NVIDIA), identifies
//! its exact version by the SHA-256 of its executable in a manifest
//! (`runtimes.json`), and installs the Palmhook-enabled build of that version
//! beside the original together with the `mods` folder, the mods the manifest
//! lists and a launcher. It never changes the original executable, the game
//! files or the runtime's caches, and it never starts the game.
//!
//! The library holds all the logic so tests can drive it with temporary
//! folders and stand-in executables; `main.rs` only wires in the console.

pub mod cli;
pub mod detect;
pub mod error;
pub mod hash;
pub mod install;
pub mod manifest;
pub mod platform;
pub mod record;
pub mod request;
pub mod source;

pub use cli::{Ctx, run};
pub use error::{Error, Result};
