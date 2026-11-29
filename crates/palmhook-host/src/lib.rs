//! Palmhook's mod host, shared by the PC runtimes of the Xbox title.
//!
//! A runtime links this crate and calls it at four points: [`install_from_env`]
//! once the title image is mapped and bound (before title code runs),
//! [`shutdown`] when the title exits, the overlay drawing at present
//! (`palmhook-overlay-d3d12`, which reads [`overlay`] and reports the
//! presented size), and its input layer, which drops what [`capture`] holds.
//! Nothing here depends on a runtime; [`HostInfo`] names the runtime and its
//! settings prefix.
//!
//! Nothing runs unless a launch has mods or asks for the hook. Then, for a
//! build with recorded hook sites ([`sites`]) whose bytes match, a detour on
//! a frequently called native wrapper either records passive counters
//! (`observe`) or runs companion DLLs once per game frame on a title script
//! thread (`tick`). Companions call native wrappers only from inside that
//! tick, through the versioned C ABI in [`abi`].
//!
//! Each setting is read as `PALMHOOK_<NAME>` first, then as the runtime's
//! `<env_prefix><NAME>` (`SCARLETT_SCRIPT_HOOK`, `VICTORY_SCRIPT_HOOK`).
//! An empty value counts as unset.
//!
//! | Name | Meaning |
//! | --- | --- |
//! | `SCRIPT_HOOK` | `observe` or `tick`; unset ticks when there is a mod, `0` never hooks |
//! | `MODS_DIR` | Mods folder; default `mods` beside the executable |
//! | `COMPANION` | More companion DLLs, separated by `;` |
//! | `SCRIPT_HOOK_LOG` | JSON receipt path, rewritten every 2 s and at exit |

use std::ffi::OsString;

pub mod abi;
pub mod capture;
#[cfg(windows)]
pub mod detour;
#[cfg(windows)]
mod hook;
pub mod overlay;
pub mod sites;

#[cfg(windows)]
pub use hook::{
    CompanionSource, Mode, NativeContext, companions_from_env, install, install_from_env, mods_dir,
    mods_in, shutdown,
};

/// The runtime hosting the mods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostInfo {
    /// Shown to version 3 companions (`"ScarlettPort"`, `"VIctory-NVIDIA"`).
    pub name: &'static str,
    /// The runtime's version, shown to version 3 companions.
    pub version: &'static str,
    /// The runtime's own settings prefix, read after `PALMHOOK_`
    /// (`"SCARLETT_"`, `"VICTORY_"`).
    pub env_prefix: &'static str,
    /// [`abi`]'s `CAP_*` bits: what the runtime wires up (overlay drawing,
    /// input capture, display size).
    pub capabilities: u64,
}

impl HostInfo {
    /// The settings prefix every runtime shares.
    pub const SHARED_PREFIX: &'static str = "PALMHOOK_";

    /// Setting `name`: `PALMHOOK_<name>`, else `<env_prefix><name>`, with
    /// the variable it came from. Empty values count as unset.
    pub fn var_os(&self, name: &str) -> Option<(String, OsString)> {
        [Self::SHARED_PREFIX, self.env_prefix]
            .into_iter()
            .find_map(|prefix| {
                let var = format!("{prefix}{name}");
                std::env::var_os(&var)
                    .filter(|v| !v.is_empty())
                    .map(|v| (var, v))
            })
    }

    /// The runtime's own name for setting `name`, for messages.
    pub fn var_name(&self, name: &str) -> String {
        format!("{}{name}", self.env_prefix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_names_come_before_the_runtime_prefix() {
        let info = HostInfo {
            name: "test",
            version: "0",
            env_prefix: "PALMHOOK_TEST_RT_",
            capabilities: abi::CAP_KNOWN,
        };
        // SAFETY: this test alone touches these names.
        unsafe {
            std::env::set_var("PALMHOOK_TEST_RT_ONLY_OWN", "own");
            std::env::set_var("PALMHOOK_BOTH_SHARED_TEST", "shared");
            std::env::set_var("PALMHOOK_TEST_RT_BOTH_SHARED_TEST", "own");
            std::env::set_var("PALMHOOK_EMPTY_SHARED_TEST", "");
            std::env::set_var("PALMHOOK_TEST_RT_EMPTY_SHARED_TEST", "own");
        }
        assert_eq!(
            info.var_os("ONLY_OWN"),
            Some(("PALMHOOK_TEST_RT_ONLY_OWN".into(), "own".into()))
        );
        assert_eq!(
            info.var_os("BOTH_SHARED_TEST"),
            Some(("PALMHOOK_BOTH_SHARED_TEST".into(), "shared".into()))
        );
        assert_eq!(
            info.var_os("EMPTY_SHARED_TEST"),
            Some(("PALMHOOK_TEST_RT_EMPTY_SHARED_TEST".into(), "own".into())),
            "an empty shared value counts as unset"
        );
        assert_eq!(info.var_os("MISSING_SHARED_TEST"), None);
        assert_eq!(info.var_name("SCRIPT_HOOK"), "PALMHOOK_TEST_RT_SCRIPT_HOOK");
    }
}
