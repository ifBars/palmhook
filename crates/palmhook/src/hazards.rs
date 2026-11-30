//! Natives that crashed the game or misbehaved when called in play.
//!
//! The three checks in `docs/natives.md` show that the SDK talks to a
//! wrapper correctly. They cannot show what the engine does next. This list
//! records what in-game runs found. [`HAZARDS`] is the source;
//! `docs/native-hazards.json` holds the same entries for tools (a unit test
//! keeps the two in step).
//!
//! The real backend ([`crate::scarlett::ScarlettBackend`]) refuses a
//! [`HazardKind::Crash`] native with [`crate::NativeError::Hazard`] unless the
//! launch sets `PALMHOOK_ALLOW_HAZARDS=1`. Natives that only misbehave still
//! run; the Lua host notes them in `vi.signature`.

use crate::{Native, scarlett::json_string as json};

/// What happened when the native ran in game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HazardKind {
    /// The title crashed inside the native. Refused by default.
    Crash,
    /// The native runs but does not do what its name says.
    Misbehaves,
}

impl HazardKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::Misbehaves => "misbehaves",
        }
    }
}

/// One entry in [`HAZARDS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hazard {
    pub native: Native,
    pub kind: HazardKind,
    /// One line for error messages and `vi.signature`.
    pub summary: &'static str,
    /// What was observed and where, with the run label.
    pub evidence: &'static str,
    /// The runtime and title build the evidence comes from.
    pub observed_on: &'static str,
}

impl Hazard {
    /// The note the Lua host appends to `vi.signature`.
    pub fn note(&self) -> String {
        match self.kind {
            HazardKind::Crash => format!(
                "hazard: {}; refused unless {ALLOW_HAZARDS_ENV}=1",
                self.summary
            ),
            HazardKind::Misbehaves => format!("hazard: {}", self.summary),
        }
    }
}

/// Set to `1` to call [`HazardKind::Crash`] natives anyway, for example to
/// test a fix or new arguments.
pub const ALLOW_HAZARDS_ENV: &str = "PALMHOOK_ALLOW_HAZARDS";

const VN_2026_11_29_05: &str = "VIctory-NVIDIA v2026.11.29.05, Xbox 1.0.2.1";

/// Known hazards, by native.
pub const HAZARDS: &[Hazard] = &[
    Hazard {
        native: Native::GetClosestVehicle,
        kind: HazardKind::Crash,
        summary: "crashed the game (access violation inside the native)",
        evidence: "Called from a Lua tick as (player position, 45.0, 0, 70); the title stopped \
                   with an access violation reading 0x8 in the filter the native runs on each \
                   candidate vehicle (run smoke1, 2026-11-30). Static reading: the filter looks \
                   up data keyed by a field of the vehicle and dereferences the result without a \
                   null check, so it depends on the vehicles nearby. No flag value is known to \
                   avoid it. Use CREATE_ITEMSET with _GET_ENTITIES_NEAR_POINT (class 2) instead.",
        observed_on: VN_2026_11_29_05,
    },
    Hazard {
        native: Native::IsPedBeingArrested,
        kind: HazardKind::Misbehaves,
        summary: "always returns false",
        evidence: "The wrapper resolves the ped and then writes a constant 0 (disassembly). \
                   Use IS_PED_CUFFED or _IS_PED_ARRESTING_ANY_PED on the officer instead.",
        observed_on: "Xbox 1.0.2.1 (static)",
    },
];

/// The hazard recorded for `native`, if any.
pub fn hazard(native: Native) -> Option<&'static Hazard> {
    HAZARDS.iter().find(|hazard| hazard.native == native)
}

/// True when the launch opted in with `PALMHOOK_ALLOW_HAZARDS=1`.
pub fn allowed_from_env() -> bool {
    std::env::var_os(ALLOW_HAZARDS_ENV).is_some_and(|value| value == "1")
}

/// [`HAZARDS`] as the JSON in `docs/native-hazards.json`.
pub fn to_json() -> String {
    let mut out = String::from("{\n  \"hazards\": [\n");
    for (index, hazard) in HAZARDS.iter().enumerate() {
        let info = hazard.native.info();
        let hash = crate::scarlett::spec(hazard.native)
            .map(|spec| format!("\"0x{:016X}\"", spec.hash))
            .unwrap_or_else(|| "null".into());
        out.push_str(&format!(
            "    {{\n      \"native\": {},\n      \"hash\": {hash},\n      \"kind\": {},\n      \"summary\": {},\n      \"evidence\": {},\n      \"observed_on\": {}\n    }}{}\n",
            json(info.name),
            json(hazard.kind.as_str()),
            json(hazard.summary),
            json(hazard.evidence),
            json(hazard.observed_on),
            if index + 1 < HAZARDS.len() { "," } else { "" },
        ));
    }
    out.push_str("  ]\n}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_native_is_listed_once_and_is_profiled() {
        for (index, entry) in HAZARDS.iter().enumerate() {
            assert!(
                HAZARDS[..index].iter().all(|o| o.native != entry.native),
                "{} listed twice",
                entry.native.info().name
            );
            assert!(crate::scarlett::spec(entry.native).is_some());
            assert!(!entry.summary.is_empty() && !entry.evidence.is_empty());
        }
    }

    #[test]
    fn json_file_matches_the_table() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/native-hazards.json"
        );
        // `PALMHOOK_BLESS=1 cargo test -p palmhook hazards` rewrites the file.
        if std::env::var_os("PALMHOOK_BLESS").is_some_and(|v| v == "1") {
            std::fs::write(path, to_json()).unwrap();
        }
        let file = std::fs::read_to_string(path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert_eq!(
            file,
            to_json(),
            "docs/native-hazards.json is out of date; replace it with the expected text"
        );
    }

    #[test]
    fn notes_name_the_opt_in_for_crashes_only() {
        let crash = hazard(Native::GetClosestVehicle).unwrap();
        assert!(crash.note().contains("PALMHOOK_ALLOW_HAZARDS=1"));
        let odd = hazard(Native::IsPedBeingArrested).unwrap();
        assert_eq!(odd.note(), "hazard: always returns false");
        assert!(hazard(Native::GetEntityCoords).is_none());
    }
}
