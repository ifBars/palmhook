//! Body shape presets. The menu ships the names only. The values come from
//! `body-shapes.json`, which `tools/gen_body_shapes.py` writes from your own
//! copy of the game's `PedBodyTypes.meta`, and which the menu reads from its
//! folder (`VI_MOD_MENU_DIR`, default `.\palmhook-menu`) at start-up.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The file the menu looks for in its folder.
pub const FILE_NAME: &str = "body-shapes.json";

/// Shown when `body-shapes.json` is missing or unreadable.
pub const NOT_GENERATED: &str = "Preset values not generated. Run tools/gen_body_shapes.py on your own PedBodyTypes.meta and put body-shapes.json in the menu folder.";

/// Blend expressions: menu id, the game's expression name, label.
pub const EXPRESSIONS: [(&str, &str, &str); 27] = [
    ("body_gcbreasts", "GCBreasts", "Breasts"),
    ("body_gccleavage", "GCCleavage", "Cleavage"),
    ("body_gcbutt", "GCButt", "Butt"),
    ("body_gcweightback", "gcweightback", "Back weight"),
    ("body_gcweightbelly", "gcweightbelly", "Belly weight"),
    ("body_gcweightbutt", "gcweightbutt", "Butt weight"),
    ("body_gcweightcalf", "gcweightcalf", "Calf weight"),
    ("body_gcweightchest", "gcweightchest", "Chest weight"),
    ("body_gcweightforearm", "gcweightforearm", "Forearm weight"),
    ("body_gcweighthip", "gcweighthip", "Hip weight"),
    (
        "body_gcweightmuffin",
        "gcweightmuffin",
        "Waist (muffin top) weight",
    ),
    (
        "body_gcweightshoulder",
        "gcweightshoulder",
        "Shoulder weight",
    ),
    ("body_gcweightthigh", "gcweightthigh", "Thigh weight"),
    (
        "body_gcweightupperarm",
        "gcweightupperarm",
        "Upper arm weight",
    ),
    ("body_gcweightneck", "gcweightneck", "Neck weight"),
    ("body_gcmuscleback", "gcmuscleback", "Back muscle"),
    ("body_gcmusclebelly", "gcmusclebelly", "Belly muscle"),
    ("body_gcmusclebutt", "gcmusclebutt", "Butt muscle"),
    ("body_gcmusclecalf", "gcmusclecalf", "Calf muscle"),
    ("body_gcmusclechest", "gcmusclechest", "Chest muscle"),
    ("body_gcmuscleforearm", "gcmuscleforearm", "Forearm muscle"),
    ("body_gcmusclehip", "gcmusclehip", "Hip muscle"),
    (
        "body_gcmusclemuffin",
        "gcmusclemuffin",
        "Waist (muffin top) muscle",
    ),
    (
        "body_gcmuscleshoulder",
        "gcmuscleshoulder",
        "Shoulder muscle",
    ),
    ("body_gcmusclethigh", "gcmusclethigh", "Thigh muscle"),
    (
        "body_gcmuscleupperarm",
        "gcmuscleupperarm",
        "Upper arm muscle",
    ),
    ("body_gcmuscleneck", "gcmuscleneck", "Neck muscle"),
];

/// Presets: the game's key and a label.
pub const PRESETS: [(&str, &str); 16] = [
    ("PED_BODYSHAPE_THIN", "Thin"),
    ("PED_BODYSHAPE_HALFTHIN", "Half thin"),
    ("PED_BODYSHAPE_REGULAR", "Regular"),
    ("PED_BODYSHAPE_HALFHEAVY", "Half heavy"),
    ("PED_BODYSHAPE_HEAVY", "Heavy"),
    ("PED_BODYSHAPE_MUSCLETHIN", "Muscle thin"),
    ("PED_BODYSHAPE_MUSCLE", "Muscle"),
    ("PED_BODYSHAPE_MUSCLEHEAVY", "Muscle heavy"),
    ("PED_BODYSHAPE_BELLYTHIN", "Belly thin"),
    ("PED_BODYSHAPE_BELLY", "Belly"),
    ("PED_BODYSHAPE_BELLYMUSCLE", "Belly muscle"),
    (
        "PED_BODYSHAPE_BEACHBELLYHEAVYMALE",
        "Beach belly heavy male",
    ),
    ("PED_BODYSHAPE_DANCERFEMALE", "Dancer female"),
    ("PED_BODYSHAPE_LINEBACKERMALE", "Linebacker male"),
    ("PED_BODYSHAPE_MIDMUSCLE", "Mid muscle"),
    ("PED_BODYSHAPE_HEAVY_EXTREME", "Heavy extreme"),
];

/// One value per expression, in [`EXPRESSIONS`] order.
pub type Values = [f32; EXPRESSIONS.len()];

/// Preset values read from `body-shapes.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BodyShapes {
    presets: HashMap<String, Values>,
}

impl BodyShapes {
    /// `body-shapes.json` in the menu folder.
    pub fn path(menu_dir: &Path) -> PathBuf {
        menu_dir.join(FILE_NAME)
    }

    pub fn load(path: &Path) -> Result<BodyShapes, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        BodyShapes::parse(&text)
    }

    /// Parse the generator's JSON:
    ///
    /// ```json
    /// { "expressions": ["GCBreasts", ...], "presets": { "PED_BODYSHAPE_THIN": [0.0, ...] } }
    /// ```
    ///
    /// Expressions are matched by name without regard to case; an expression
    /// the file leaves out is 0 (neutral). Values are clamped to -1..1.
    pub fn parse(text: &str) -> Result<BodyShapes, String> {
        let json: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        let names: Vec<String> = json["expressions"]
            .as_array()
            .ok_or("no \"expressions\" list")?
            .iter()
            .map(|n| n.as_str().unwrap_or_default().to_ascii_lowercase())
            .collect();
        let presets = json["presets"].as_object().ok_or("no \"presets\" object")?;
        let mut out = HashMap::new();
        for (key, values) in presets {
            let values = values
                .as_array()
                .ok_or_else(|| format!("{key}: values are not a list"))?;
            if values.len() != names.len() {
                return Err(format!(
                    "{key}: {} values for {} expressions",
                    values.len(),
                    names.len()
                ));
            }
            let mut row = [0.0; EXPRESSIONS.len()];
            for (name, value) in names.iter().zip(values) {
                let value = value
                    .as_f64()
                    .ok_or_else(|| format!("{key}: {name} is not a number"))?;
                if let Some(i) = EXPRESSIONS
                    .iter()
                    .position(|e| e.1.eq_ignore_ascii_case(name))
                {
                    row[i] = (value as f32).clamp(-1.0, 1.0);
                }
            }
            out.insert(key.clone(), row);
        }
        if out.is_empty() {
            return Err("no presets".into());
        }
        Ok(BodyShapes { presets: out })
    }

    /// The values for a preset key, if the file has it.
    pub fn values(&self, key: &str) -> Option<Values> {
        self.presets.get(key).copied()
    }

    pub fn len(&self) -> usize {
        self.presets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.presets.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made-up numbers for the test, not the game's.
    const SAMPLE: &str = r#"{
        "expressions": ["GCBreasts", "gcweightback", "GCWEIGHTBELLY"],
        "presets": { "PED_BODYSHAPE_HEAVY": [0.0, 0.7, 3.0] }
    }"#;

    #[test]
    fn values_load_by_expression_name() {
        let shapes = BodyShapes::parse(SAMPLE).unwrap();
        let heavy = shapes.values("PED_BODYSHAPE_HEAVY").unwrap();
        assert_eq!(heavy[3], 0.7);
        assert_eq!(heavy[4], 1.0, "clamped");
        assert_eq!(heavy[10], 0.0, "left out: neutral");
        assert!(shapes.values("PED_BODYSHAPE_THIN").is_none());
    }

    #[test]
    fn bad_files_are_refused() {
        assert!(BodyShapes::parse("{}").is_err());
        assert!(BodyShapes::parse(r#"{"expressions":["a"],"presets":{"X":[1,2]}}"#).is_err());
        assert!(BodyShapes::parse(r#"{"expressions":[],"presets":{}}"#).is_err());
        assert!(BodyShapes::load(Path::new("no-such-dir/body-shapes.json")).is_err());
    }
}
