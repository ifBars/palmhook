//! Keeps `examples/lua/native-probe/plan.lua` in step with the catalog.
//!
//! The plan lists every profiled native that changes nothing and takes only
//! entities, numbers, booleans, hashes, models and vectors, in catalog order
//! (the hand-written natives come first). Natives the probe must not call
//! carry a `skip` reason. `PALMHOOK_BLESS=1 cargo test -p palmhook --test
//! native_probe_plan` rewrites the file.

use palmhook::{NATIVES, Native, ValueKind, hazards, scarlett};

/// Read-only natives whose catalog layout puts scalars where the wrapper
/// loads a 16-byte vector (the generator typed x, y and z as three floats).
/// Their results would mean nothing until the layouts are fixed.
const SUSPECT_LAYOUTS: &[&str] = &["HAS_ENTITY_CLEAR_LOS_TO_COORD", "IS_POSITION_OCCUPIED"];

fn code(kind: ValueKind) -> Option<char> {
    Some(match kind {
        ValueKind::Entity => 'e',
        ValueKind::Int => 'i',
        ValueKind::Unsigned => 'u',
        ValueKind::Float => 'f',
        ValueKind::Boolean => 'b',
        ValueKind::Hash => 'h',
        ValueKind::Model => 'm',
        ValueKind::Vector | ValueKind::WorldPosition => 'v',
        _ => return None,
    })
}

fn lua_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn plan() -> String {
    let mut out = String::from(
        "-- Generated from the SDK catalog by crates/palmhook/tests/native_probe_plan.rs.\n\
         -- Do not edit: `PALMHOOK_BLESS=1 cargo test -p palmhook --test native_probe_plan`\n\
         -- rewrites it. Each entry is a native name, its namespace and one letter per\n\
         -- argument: e entity, i integer, u unsigned, f float, b boolean, h hash,\n\
         -- m model, v vector. Entries with `skip` are recorded but never called.\n\
         return {\n",
    );
    for &native in NATIVES {
        let info = native.info();
        if info.mutates || scarlett::spec(native).is_none() {
            continue;
        }
        let Some(codes) = info
            .arguments
            .iter()
            .map(|&kind| code(kind))
            .collect::<Option<String>>()
        else {
            continue;
        };
        let skip = match hazards::hazard(native) {
            Some(hazard) if hazard.kind == hazards::HazardKind::Crash => {
                Some(format!("hazard: {}", hazard.summary))
            }
            _ if SUSPECT_LAYOUTS.contains(&info.name) => {
                Some("catalog layout puts scalars where the wrapper reads a vector".into())
            }
            _ => None,
        };
        out.push_str(&format!(
            "    {{ {}, {}, {}{} }},\n",
            lua_string(info.name),
            lua_string(info.namespace),
            lua_string(&codes),
            skip.map(|reason| format!(", skip = {}", lua_string(&reason)))
                .unwrap_or_default()
        ));
    }
    out.push_str("}\n");
    out
}

#[test]
fn the_probe_plan_matches_the_catalog() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/lua/native-probe/plan.lua"
    );
    let expected = plan();
    if std::env::var_os("PALMHOOK_BLESS").is_some_and(|v| v == "1") {
        std::fs::write(path, &expected).unwrap();
    }
    let file = std::fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        file == expected,
        "examples/lua/native-probe/plan.lua is out of date; rerun with PALMHOOK_BLESS=1"
    );
    // The crash is listed but skipped; nothing that changes the game is in it.
    assert!(file.contains("{ \"GET_CLOSEST_VEHICLE\", \"VEHICLE\", \"vfmi\", skip = "));
    assert!(!file.contains("\"SET_ENTITY_HEALTH\""));
    // The Lua host allows at most 128 KiB per file.
    assert!(file.len() < 128 * 1024, "{} bytes", file.len());
    let _ = Native::PlayerPedId;
}
