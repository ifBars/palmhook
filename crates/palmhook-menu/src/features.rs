//! The menu's pages and what each item does through the SDK.
//!
//! Persistent options (god mode, never wanted, densities, ...) are applied
//! when changed and again every second, because the player's ped changes on
//! a character switch, and every frame for the `*_THIS_FRAME` natives.
//! Features with no native in this build are listed as unavailable with the
//! reason, so the menu shows the whole set without pretending.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use palmhook::{EntityRef, Native, NativeContext, NativeError, Vector3, hashes, joaat};
use serde_json::{Value, json};

use crate::menu::{Event, Item, Kind, Menu, Page};

const REAPPLY: Duration = Duration::from_secs(1);

/// Weather names whose hashes the story scripts compare against; which of
/// them the weather system accepts has not been seen in game.
/// The game's base weather types (the seasonal variants such as
/// `AM_Clear_Su` are left out), from the SDK's reference hashes.
fn weathers() -> Vec<(&'static str, u32)> {
    hashes::weather::ALL
        .iter()
        .copied()
        .filter(|(name, _)| !name.contains('_') && !name.eq_ignore_ascii_case("calibration"))
        .collect()
}

/// Weapons a loadout gives on its own: the standard player weapons, without
/// the character, mission and ambient variants.
fn weapons() -> Vec<(&'static str, u32)> {
    const VARIANTS: [&str; 11] = [
        "CHARACTER",
        "MISSION",
        "AMBIENT",
        "ARCADE",
        "_IE_",
        "SHOP",
        "EXCON",
        "BRAND",
        "HAMMERLADY",
        "SHORT",
        "AUTO_",
    ];
    hashes::weapon_loadouts::ALL
        .iter()
        .copied()
        .filter(|(name, _)| {
            name.starts_with("WEAPONPRESET_") && !VARIANTS.iter().any(|v| name.contains(v))
        })
        .collect()
}

/// "WEAPONPRESET_SHOTGUN_PUMPACTION_STANDARD" -> "WEAPONSPEC_SHOTGUN_PUMPACTION_DEFAULT",
/// the spec the weapon natives take for the preset a loadout gives.
fn weapon_spec_name(preset: &str) -> String {
    let core = preset
        .trim_start_matches("WEAPONPRESET_")
        .trim_end_matches("_STANDARD");
    format!("WEAPONSPEC_{core}_DEFAULT")
}

/// "WEAPONPRESET_SHOTGUN_PUMPACTION_STANDARD" -> "Shotgun pumpaction".
fn weapon_label(name: &str) -> String {
    let core = name
        .trim_start_matches("WEAPONPRESET_")
        .trim_end_matches("_STANDARD");
    title_case(&core.replace('_', " "))
}

/// Story characters with a plain name (Brian, Vinny, ...), not the named
/// shop and club staff or the two protagonists.
fn characters() -> Vec<(&'static str, u32)> {
    let mut list: Vec<(&'static str, u32)> = hashes::characters::ALL
        .iter()
        .copied()
        .filter(|(name, _)| name.chars().all(|c| c.is_ascii_alphabetic()) && name.len() > 2)
        .collect();
    // Characters the scripts never name by literal, from the game's
    // persistent character data (KeyLento/Perschars/Peds/Unique/Mandy).
    for extra in EXTRA_CHARACTERS {
        if !list.iter().any(|c| c.1 == extra.1) {
            list.push(extra);
        }
    }
    list.sort_by_key(|c| c.0.to_ascii_lowercase());
    list
}

const EXTRA_CHARACTERS: [(&str, u32); 1] = [("Mandy", joaat("Mandy"))];

/// The mission loadouts that give one weapon without switching to it: given
/// together they arm the player with every standard firearm.
fn all_weapon_loadouts() -> Vec<u32> {
    hashes::loadouts::ALL
        .iter()
        .filter(|(name, _)| name.starts_with("LO_MISSION_DEFAULT_") && name.ends_with("_NO_EQUIP"))
        .map(|e| e.1)
        .collect()
}

const PLAYER_JASON: u32 = joaat("player_jason");
const PLAYER_LUCIA: u32 = joaat("player_lucia");

fn toggle(id: &'static str, label: &str, description: &str) -> Item {
    Item::new(id, label, Kind::Toggle(false), description)
}
fn action(id: &'static str, label: &str, description: &str) -> Item {
    Item::new(id, label, Kind::Action, description)
}
fn missing(id: &'static str, label: &str, why: &str) -> Item {
    Item::new(id, label, Kind::Unavailable, why)
}
#[allow(clippy::too_many_arguments)]
fn slider(
    id: &'static str,
    label: &str,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    decimals: u8,
    description: &str,
) -> Item {
    Item::new(
        id,
        label,
        Kind::Slider {
            value,
            min,
            max,
            step,
            decimals,
        },
        description,
    )
}
fn page(id: &'static str, title: &str, items: Vec<Item>) -> Page {
    Page {
        id,
        title: title.into(),
        items,
    }
}

/// How long a waypoint teleport keeps looking for ground.
const SETTLE_FOR: Duration = Duration::from_secs(5);

/// Every outfit hash the story scripts set by literal (`_SET_PERSCHAR_OUTFIT`).
const OUTFITS: [u32; 16] = [
    0x169C_F775,
    0x0BD8_350E,
    0x921C_C199,
    0xA85B_EE17,
    0x42DD_CBA6,
    0x8FBC_5210,
    0x99CD_8A1F,
    0x58C0_77C4,
    0xCA04_DA4F,
    0x88E6_CA21,
    0xDC7E_739B,
    0x6F81_4B27,
    0x1258_2396,
    0xEEC8_0DED,
    0x1961_24FF,
    0xCE8D_D7BA,
];

/// How long a spawned character's ped is waited for.
const SPAWN_FOR: Duration = Duration::from_secs(10);

const NO_NATIVE: &str = "This build has no named native for it yet. It can be added once a passive in-game trace identifies one.";

/// The menu as first shown.
pub fn build_menu() -> Menu {
    let root = page(
        "root",
        "Main menu",
        vec![
            Item::new(
                "go_player",
                "Player",
                Kind::Submenu("player"),
                "Health, wanted level, movement and appearance.",
            ),
            Item::new(
                "go_vehicle",
                "Vehicle",
                Kind::Submenu("vehicle"),
                "The vehicle you are in or last used.",
            ),
            Item::new(
                "go_weapons",
                "Weapons",
                Kind::Submenu("weapons"),
                "Ammunition for the weapons you carry.",
            ),
            Item::new(
                "go_world",
                "World",
                Kind::Submenu("world"),
                "Time, weather, traffic and police.",
            ),
            Item::new(
                "go_teleport",
                "Teleport",
                Kind::Submenu("teleport"),
                "Waypoint, saved places and nearby vehicles.",
            ),
            Item::new(
                "go_npcs",
                "NPCs",
                Kind::Submenu("npcs"),
                "Story characters as bodyguards or enemies.",
            ),
            Item::new(
                "go_misc",
                "Misc",
                Kind::Submenu("misc"),
                "Readouts and effects.",
            ),
        ],
    );
    let player = page(
        "player",
        "Player",
        vec![
            Item::header("Health"),
            toggle("god", "God mode", "You take no damage while this is on."),
            action("heal", "Restore health", "Fill your health to its maximum."),
            missing("armor", "Restore armor", NO_NATIVE),
            slider(
                "regen",
                "Health regeneration",
                1.0,
                0.0,
                10.0,
                0.5,
                1,
                "How fast health comes back on its own. 1 is the game's normal rate.",
            ),
            Item::header("Stamina and abilities"),
            toggle(
                "stamina",
                "Infinite stamina",
                "Sprinting and swimming no longer use stamina.",
            ),
            missing(
                "special",
                "Infinite special ability",
                "The special ability natives exist, but what their arguments mean is not yet known.",
            ),
            Item::header("Wanted level"),
            toggle(
                "never_wanted",
                "Never wanted",
                "The police never take an interest in you.",
            ),
            action(
                "clear_wanted",
                "Clear wanted level",
                "Lose your current wanted level at once.",
            ),
            slider(
                "max_wanted",
                "Maximum wanted level",
                5.0,
                0.0,
                5.0,
                1.0,
                0,
                "The highest wanted level you can reach.",
            ),
            missing("set_wanted", "Set wanted level", NO_NATIVE),
            Item::header("Movement"),
            missing("super_jump", "Super jump", NO_NATIVE),
            slider(
                "run_speed",
                "Movement speed",
                1.0,
                1.0,
                1.5,
                0.05,
                2,
                "How fast you walk and run. 1 is the game's normal speed; the story scripts go up to about 1.15.",
            ),
            toggle(
                "breath",
                "Infinite breath",
                "Stay under water as long as you like. Turning it off sets the limit to 60 seconds, a value the story scripts use.",
            ),
            missing("fast_swim", "Fast swimming", NO_NATIVE),
            toggle(
                "no_ragdoll",
                "No ragdoll",
                "You keep your feet when hit or knocked by a vehicle.",
            ),
            toggle(
                "invisible",
                "Invisible",
                "Others cannot see you. You stay visible in your own view only through the camera.",
            ),
            toggle(
                "no_collision",
                "No collision",
                "You pass through the world. Turn it off on open ground.",
            ),
            toggle("freeze", "Freeze in place", "Hold your position."),
            Item::header("Other"),
            action(
                "clean",
                "Clean up",
                "Remove blood, water and dirt from your clothes.",
            ),
            action("extinguish", "Extinguish", "Put out fire on you."),
            toggle("drunk", "Drunk", "Stagger as if drunk, at full strength."),
            Item::header("Appearance"),
            Item::new(
                "go_body",
                "Body shape",
                Kind::Submenu("body"),
                "The game's body presets and the values they blend.",
            ),
            slider(
                "wetness",
                "Wetness",
                0.0,
                0.0,
                1.0,
                0.1,
                1,
                "How wet your clothes and skin look. 0 is dry.",
            ),
            slider(
                "sweat",
                "Sweat",
                0.0,
                0.0,
                1.0,
                0.1,
                1,
                "How sweaty you look. 0 is dry.",
            ),
            action(
                "outfit_none",
                "No outfit",
                "Sets outfit 0 on your character. Not yet tried in game, so what it shows is unknown. Use Restore outfit to undo.",
            ),
            Item::new(
                "outfit",
                "Outfit",
                Kind::Choice {
                    options: OUTFITS
                        .iter()
                        .enumerate()
                        .map(|(i, h)| format!("{} ({h:08X})", i + 1))
                        .collect(),
                    index: 0,
                },
                "Outfits the story scripts set on characters. Not every one fits your character; untried in game.",
            ),
            action(
                "outfit_restore",
                "Restore outfit",
                "Put back the outfit you wore before No outfit.",
            ),
            action("suicide", "Suicide", "Set your health to zero."),
        ],
    );
    let vehicle = page(
        "vehicle",
        "Vehicle",
        vec![
            Item::header("Condition"),
            toggle(
                "veh_god",
                "Vehicle god mode",
                "Your vehicle takes no damage, cannot break and will not catch fire.",
            ),
            action("repair", "Repair", "Fix the engine, body and fuel tank."),
            action("clean_vehicle", "Wash", "Remove all dirt, mud and water."),
            action(
                "veh_legal",
                "Make it yours",
                "Mark the vehicle as not stolen, so driving it does not raise your wanted level.",
            ),
            slider(
                "dirt",
                "Dirt level",
                0.0,
                0.0,
                15.0,
                1.0,
                0,
                "How dirty the vehicle looks.",
            ),
            action(
                "flip",
                "Flip upright",
                "Put the vehicle back on its wheels.",
            ),
            toggle("tyres", "Bulletproof tyres", "Tyres cannot burst."),
            toggle(
                "unbreakable_lights",
                "Unbreakable lights",
                "Headlights and tail lights cannot be shot out or broken.",
            ),
            action(
                "extinguish_vehicle",
                "Extinguish vehicle",
                "Put out a fire on the vehicle.",
            ),
            Item::header("Driving"),
            toggle("engine", "Engine on", "Start or stop the engine."),
            action(
                "boost",
                "Boost",
                "Push the vehicle forward at 40 metres a second.",
            ),
            slider(
                "top_speed",
                "Top speed bonus",
                0.0,
                0.0,
                100.0,
                10.0,
                0,
                "Raise the vehicle's top speed.",
            ),
            toggle(
                "veh_gravity",
                "No gravity",
                "The vehicle floats. Turn it off on the ground.",
            ),
            Item::header("Doors and seats"),
            action(
                "doors_open",
                "Open all doors",
                "Open every door, the bonnet and the boot.",
            ),
            action("doors_close", "Close all doors", "Shut every door."),
            toggle("locked", "Lock doors", "Nobody can open the doors."),
            action(
                "remove_windows",
                "Remove windows",
                "Take out the four side windows.",
            ),
            Item::new(
                "seat",
                "Change seat",
                Kind::Choice {
                    options: vec![
                        "Driver".into(),
                        "Front passenger".into(),
                        "Rear left".into(),
                        "Rear right".into(),
                    ],
                    index: 0,
                },
                "Choose a seat and select it to move there.",
            ),
            Item::header("Not available yet"),
            missing(
                "spawn_vehicle",
                "Spawn vehicle",
                "The vehicle creation native is only called by hash in this build. A passive in-game trace will identify it.",
            ),
            missing(
                "delete_vehicle",
                "Delete current vehicle",
                "The delete natives take a pointer to the handle, which the SDK cannot pass yet.",
            ),
            missing("colours", "Vehicle colours", NO_NATIVE),
            missing("plate", "License plate", NO_NATIVE),
            missing("upgrades", "Maximize upgrades", NO_NATIVE),
            missing("power", "Engine power multiplier", NO_NATIVE),
            missing("torque", "Engine torque multiplier", NO_NATIVE),
            missing(
                "fuel",
                "Infinite fuel",
                "No fuel natives were found in this build.",
            ),
        ],
    );
    let weapons = page(
        "weapons",
        "Weapons",
        vec![
            Item::header("Ammunition"),
            toggle("infinite_clip", "Infinite clip", "Never reload."),
            toggle(
                "infinite_ammo",
                "Infinite ammo",
                "Your current weapon is refilled every second.",
            ),
            action("refill", "Refill ammo", "Fill the weapon in your hands."),
            action(
                "remove_ammo",
                "Remove all ammo",
                "Empty every weapon you carry.",
            ),
            Item::header("Give weapons"),
            Item::new(
                "give_weapon",
                "Give weapon",
                Kind::Choice {
                    options: weapons().iter().map(|w| weapon_label(w.0)).collect(),
                    index: 0,
                },
                "Choose and select to get the weapon, equipped and with ammo. Each comes from the game's own loadout for it.",
            ),
            action(
                "give_all",
                "Give all weapons",
                "Every standard firearm the missions hand out, with infinite ammo.",
            ),
            action(
                "best_weapon",
                "Equip best weapon",
                "Switch to the best weapon you carry, by the game's own ranking.",
            ),
            Item::header("Not available yet"),
            missing(
                "give_one_by_hash",
                "Give weapon by hash",
                "GIVE_WEAPON_TO_PED is only called by hash in this build. Use Give weapon above, which gives each weapon through its loadout.",
            ),
            missing("remove_weapons", "Remove all weapons", NO_NATIVE),
            missing("damage", "Weapon damage multiplier", NO_NATIVE),
            missing("explosive_ammo", "Explosive ammo", NO_NATIVE),
            missing("fire_ammo", "Incendiary ammo", NO_NATIVE),
            missing("explosive_melee", "Explosive melee", NO_NATIVE),
            missing("attachments", "Weapon attachments", NO_NATIVE),
        ],
    );
    let weather_names: Vec<String> = weathers().iter().map(|w| title_case(w.0)).collect();
    let world = page(
        "world",
        "World",
        vec![
            Item::header("Time"),
            slider(
                "hour",
                "Time of day",
                12.0,
                0.0,
                23.0,
                1.0,
                0,
                "Set the clock to this hour.",
            ),
            toggle("freeze_time", "Freeze time", "Stop the clock."),
            action(
                "skip_hour",
                "Skip one hour",
                "Move the clock forward an hour.",
            ),
            slider(
                "time_scale",
                "Time scale",
                1.0,
                0.1,
                1.0,
                0.1,
                1,
                "Slow motion below 1.",
            ),
            Item::header("Weather"),
            Item::new(
                "weather",
                "Weather",
                Kind::Choice {
                    options: weather_names,
                    index: 0,
                },
                "Choose and select to change the weather. These are the game's own weather types.",
            ),
            toggle(
                "freeze_weather",
                "Freeze weather",
                "Keep the current weather.",
            ),
            action(
                "next_weather",
                "Next weather",
                "Change straight to the weather the sky is moving towards.",
            ),
            action(
                "clear_weather",
                "Restore weather",
                "Return to the game's own weather.",
            ),
            action(
                "lightning",
                "Lightning flash",
                "A single flash of lightning.",
            ),
            toggle(
                "blackout",
                "Blackout",
                "Switch off distant artificial lights.",
            ),
            Item::header("Population"),
            slider(
                "ped_density",
                "Pedestrian density",
                1.0,
                0.0,
                1.0,
                0.1,
                1,
                "Fewer people on the streets below 1.",
            ),
            slider(
                "vehicle_density",
                "Traffic density",
                1.0,
                0.0,
                1.0,
                0.1,
                1,
                "Fewer cars below 1.",
            ),
            toggle(
                "no_cops",
                "No random police",
                "Police no longer appear in the street.",
            ),
            toggle(
                "no_police",
                "Disable police",
                "No random police, no wanted level and no police reports.",
            ),
            action(
                "clear_area",
                "Clear the area",
                "Remove vehicles, pedestrians and objects within 60 metres.",
            ),
            Item::header("Not available yet"),
            missing("gravity", "World gravity", NO_NATIVE),
            missing("hud", "Hide HUD", NO_NATIVE),
            missing("minimap", "Hide minimap", NO_NATIVE),
        ],
    );
    let teleport = page(
        "teleport",
        "Teleport",
        vec![
            action(
                "tp_waypoint",
                "To waypoint",
                "Move to the waypoint set on the map and land on the ground once it loads.",
            ),
            action(
                "tp_forward",
                "Forward 5 metres",
                "Step forward through walls.",
            ),
            action(
                "tp_vehicle",
                "Into nearest vehicle",
                "Take the driver's seat of the closest vehicle within 50 metres.",
            ),
            action(
                "tp_save",
                "Save current location",
                "Add where you stand to the saved places.",
            ),
            Item::new(
                "go_places",
                "Saved places",
                Kind::Submenu("places"),
                "Places from teleports.json, including the ones you saved.",
            ),
        ],
    );
    let places = page("places", "Saved places", Vec::new());
    let npcs = page(
        "npcs",
        "NPCs",
        vec![
            Item::header("Story characters"),
            action(
                "spawn_partner",
                "Spawn partner",
                "Bring the other protagonist to you.",
            ),
            action(
                "despawn_partner",
                "Send partner away",
                "Remove the spawned partner.",
            ),
            Item::new(
                "spawn_character",
                "Spawn character",
                Kind::Choice {
                    options: characters().iter().map(|c| title_case(c.0)).collect(),
                    index: 0,
                },
                "Choose a story character and select to bring them to you. They become the spawned character below.",
            ),
            Item::header("Spawned character"),
            action("npc_follow", "Follow me", "Make them your bodyguard."),
            action("npc_attack", "Attack me", "Turn them against you."),
            action("npc_heal", "Restore health", "Heal them fully."),
            action("npc_kill", "Kill", "Set their health to zero."),
            toggle("npc_freeze", "Freeze", "Hold them in place."),
            Item::new(
                "npc_outfit",
                "Outfit",
                Kind::Choice {
                    options: std::iter::once("None (0)".to_string())
                        .chain(
                            OUTFITS
                                .iter()
                                .enumerate()
                                .map(|(i, h)| format!("{} ({h:08X})", i + 1)),
                        )
                        .collect(),
                    index: 0,
                },
                "Choose and select to dress the spawned character: none, or an outfit the story scripts set. Untried in game.",
            ),
            action(
                "npc_outfit_restore",
                "Restore outfit",
                "Put back the spawned character's own outfit.",
            ),
            Item::header("Not available yet"),
            missing(
                "spawn_ped",
                "Spawn pedestrian",
                "The ped creation native is only called by hash in this build.",
            ),
            missing(
                "kill_nearby",
                "Kill nearby pedestrians",
                "Listing nearby peds needs an array pointer, which the SDK cannot pass yet.",
            ),
            missing(
                "npc_weapon",
                "Give pedestrian a weapon",
                "GIVE_WEAPON_TO_PED is only called by hash in this build.",
            ),
        ],
    );
    let misc = page(
        "misc",
        "Misc",
        vec![
            Item::header("Readouts"),
            toggle("show_coords", "Coordinates", "Show your position."),
            toggle("show_heading", "Heading", "Show which way you face."),
            toggle("show_fps", "Frame rate", "Show frames per second."),
            toggle("show_speed", "Speedometer", "Show your speed."),
            toggle(
                "show_models",
                "Model hashes",
                "Show your model and your vehicle's.",
            ),
            Item::header("Effects"),
            action(
                "explosion",
                "Explosion ahead",
                "An explosion 10 metres in front of you.",
            ),
            action(
                "explode_vehicle",
                "Explode vehicle",
                "Blow up the vehicle you are in. Get out first.",
            ),
            Item::header("Not available yet"),
            missing(
                "fov",
                "Camera field of view",
                "The gameplay camera's field of view can be read but not set in this build.",
            ),
            missing(
                "spawn_object",
                "Spawn object",
                "The object creation native is only called by hash in this build.",
            ),
        ],
    );
    Menu::new(
        "Mod menu",
        vec![
            root,
            player,
            vehicle,
            weapons,
            world,
            teleport,
            places,
            npcs,
            misc,
            body_page(),
        ],
    )
}

const BODY_PENDING: &str = "Not applied to your character yet: no known native sets body shape. A passive in-game trace while eating or training should find one.";

/// The game's body shape presets and their 27 blend values (-1 to 1).
fn body_page() -> Page {
    let mut items = vec![
        missing("body_apply", "Apply to character", BODY_PENDING),
        Item::new(
            "body_preset",
            "Preset",
            Kind::Choice {
                options: crate::body::PRESETS
                    .iter()
                    .map(|p| p.1.to_string())
                    .collect(),
                index: 2,
            },
            "Choose and select to load a preset's values into the sliders below. The values come from body-shapes.json, generated from your own game files.",
        ),
    ];
    let mut section = "";
    for (id, _, label) in crate::body::EXPRESSIONS {
        let group = if label.ends_with("weight") {
            "Weight"
        } else if label.ends_with("muscle") {
            "Muscle"
        } else {
            "Shape"
        };
        if group != section {
            items.push(Item::header(group));
            section = group;
        }
        items.push(slider(id, label, 0.0, -1.0, 1.0, 0.1, 1, BODY_PENDING));
    }
    page("body", "Body shape", items)
}

fn title_case(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut chars = lower.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub position: Vector3,
    pub heading: f32,
}

/// Where teleports.json lives: `VI_MOD_MENU_DIR`, else beside the DLL's
/// working directory.
pub fn places_path() -> PathBuf {
    std::env::var_os("VI_MOD_MENU_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("palmhook-menu"))
        .join("teleports.json")
}

pub fn load_places(path: &std::path::Path) -> Vec<Place> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(Value::Array(entries)) = serde_json::from_str::<Value>(&text)
        .map(|v| v.get("places").cloned().unwrap_or(Value::Null))
    else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|e| {
            let p = e.get("position")?.as_array()?;
            let f = |i: usize| p.get(i)?.as_f64().map(|v| v as f32);
            Some(Place {
                name: e.get("name")?.as_str()?.to_string(),
                position: Vector3::new(f(0)?, f(1)?, f(2)?),
                heading: e.get("heading").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            })
        })
        .collect()
}

pub fn save_places(path: &std::path::Path, places: &[Place]) -> std::io::Result<()> {
    let entries: Vec<Value> = places
        .iter()
        .map(|p| json!({"name": p.name, "position": [p.position.x, p.position.y, p.position.z], "heading": p.heading}))
        .collect();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(
        path,
        serde_json::to_string_pretty(&json!({"places": entries}))?,
    )
}

/// Item ids of the saved-place list: `place_0`, `place_1`, ...
const PLACE_IDS: [&str; 32] = [
    "place_0", "place_1", "place_2", "place_3", "place_4", "place_5", "place_6", "place_7",
    "place_8", "place_9", "place_10", "place_11", "place_12", "place_13", "place_14", "place_15",
    "place_16", "place_17", "place_18", "place_19", "place_20", "place_21", "place_22", "place_23",
    "place_24", "place_25", "place_26", "place_27", "place_28", "place_29", "place_30", "place_31",
];

pub fn place_items(places: &[Place]) -> Vec<Item> {
    if places.is_empty() {
        return vec![missing(
            "no_places",
            "No saved places",
            "Use Save current location, or add places to teleports.json.",
        )];
    }
    places
        .iter()
        .zip(PLACE_IDS)
        .map(|(p, id)| {
            action(
                id,
                &p.name,
                &format!(
                    "{:.1}, {:.1}, {:.1}",
                    p.position.x, p.position.y, p.position.z
                ),
            )
        })
        .collect()
}

/// Persistent options and their last application.
pub struct Features {
    pub on: std::collections::BTreeSet<&'static str>,
    pub ped_density: f32,
    pub vehicle_density: f32,
    pub regen: f32,
    pub max_wanted: i32,
    pub top_speed: f32,
    pub run_speed: f32,
    last_applied: Option<Instant>,
    last_ped: Option<EntityRef>,
    pub partner: Option<(EntityRef, palmhook::PersistentCharacterId)>,
    /// Waypoint teleport waiting for ground: target and give-up time.
    pub settle: Option<(Vector3, Instant)>,
    /// The player's character name hash and the outfit worn before the menu changed it.
    pub saved_outfit: Option<(u32, palmhook::OutfitId)>,
    /// A story character spawning: its id, label and give-up time.
    pub pending_spawn: Option<(palmhook::PersistentCharacterId, String, Instant)>,
    /// Name hash of the last spawned character, for its outfit.
    pub partner_name: Option<u32>,
    /// That character's name hash and its outfit before the menu changed it.
    pub saved_npc_outfit: Option<(u32, palmhook::OutfitId)>,
    /// Body shape values the player chose, in `body::EXPRESSIONS` order.
    pub body: crate::body::Values,
    /// Preset values from `body-shapes.json`; none until generated.
    pub body_shapes: Option<crate::body::BodyShapes>,
    pub places: Vec<Place>,
    pub places_path: PathBuf,
    /// The current tick's time, set by the app before anything runs.
    pub now: Instant,
}

/// What a feature reports back, shown under the list.
pub type Toast = Option<String>;

fn describe(error: NativeError) -> String {
    match error {
        NativeError::MutationDisabled(_) | NativeError::Unavailable(_) => {
            "Not available: set VI_COMPANION_MUTATION=1 to let mods change the game".into()
        }
        NativeError::StaleEntity => "That character is gone".into(),
        other => format!("Failed: {other}"),
    }
}

impl Features {
    pub fn new(places_path: PathBuf) -> Features {
        let places = load_places(&places_path);
        let body_shapes = places_path
            .parent()
            .map(crate::body::BodyShapes::path)
            .and_then(|path| crate::body::BodyShapes::load(&path).ok());
        Features {
            on: Default::default(),
            ped_density: 1.0,
            vehicle_density: 1.0,
            regen: 1.0,
            max_wanted: 5,
            top_speed: 0.0,
            run_speed: 1.0,
            last_applied: None,
            last_ped: None,
            partner: None,
            saved_outfit: None,
            pending_spawn: None,
            partner_name: None,
            saved_npc_outfit: None,
            settle: None,
            body: [0.0; crate::body::EXPRESSIONS.len()],
            body_shapes,
            places,
            places_path,
            now: Instant::now(),
        }
    }

    fn is(&self, id: &str) -> bool {
        self.on.contains(id)
    }

    /// Carry out a menu event. Returns a status line.
    pub fn handle(&mut self, menu: &mut Menu, event: &Event, n: &mut NativeContext) -> Toast {
        let result = self.handle_inner(menu, event, n);
        match result {
            Ok(toast) => toast,
            Err(error) => Some(describe(error)),
        }
    }

    fn handle_inner(
        &mut self,
        menu: &mut Menu,
        event: &Event,
        n: &mut NativeContext,
    ) -> Result<Toast, NativeError> {
        match *event {
            Event::Toggled(id, on) => {
                if on {
                    self.on.insert(id);
                } else {
                    self.on.remove(id);
                }
                self.apply_toggle(id, on, n)?;
                Ok(Some(format!(
                    "{} {}",
                    label(menu, id),
                    if on { "on" } else { "off" }
                )))
            }
            Event::Value(id, value) => {
                self.apply_value(id, value, n)?;
                Ok(None)
            }
            Event::Confirmed("weather", index) => {
                let list = weathers();
                let (name, hash) = list[index.min(list.len() - 1)];
                n.set_weather_type(hash)?;
                Ok(Some(format!("Weather: {}", title_case(name))))
            }
            Event::Confirmed("give_weapon", index) => {
                let list = weapons();
                let (name, loadout) = list[index.min(list.len() - 1)];
                let ped = n.player_ped_id()?;
                // The loadout gives a preset; weapon natives take the matching
                // spec: WEAPONPRESET_X_STANDARD -> WEAPONSPEC_X_DEFAULT.
                let spec = joaat(&weapon_spec_name(name));
                // The checks around the give are diagnostics for the receipt:
                // a runtime without one of them still gives the weapon.
                let had = n.has_ped_got_weapon(ped, spec).ok();
                let held_before = n.get_current_ped_weapon(ped).ok().flatten();
                n.give_loadout(ped, loadout)?;
                let has = n.has_ped_got_weapon(ped, spec).ok();
                if has == Some(true) {
                    let _ = n.set_current_ped_weapon(ped, spec, true);
                }
                let held = n.get_current_ped_weapon(ped).ok().flatten();
                let best = n.get_best_ped_weapon(ped).ok();
                let hex = |w: Option<u32>| w.map_or("none".to_string(), |w| format!("{w:08X}"));
                let owned = |o: Option<bool>| o.map_or("?", |o| if o { "yes" } else { "no" });
                Ok(Some(format!(
                    "Given: {} (spec {spec:08X} owned {}->{}, in hands {}->{}, best {})",
                    weapon_label(name),
                    owned(had),
                    owned(has),
                    hex(held_before),
                    hex(held),
                    hex(best),
                )))
            }
            Event::Confirmed("spawn_character", index) => {
                let list = characters();
                let (name, hash) = list[index.min(list.len() - 1)];
                self.spawn(n, hash, title_case(name))
            }
            Event::Confirmed("npc_outfit", index) => {
                let Some(name) = self.partner_name else {
                    return Ok(Some("Spawn a character first".into()));
                };
                let outfit = if index == 0 {
                    0
                } else {
                    OUTFITS[(index - 1).min(OUTFITS.len() - 1)]
                };
                if self.saved_npc_outfit.is_none_or(|(saved, _)| saved != name) {
                    self.saved_npc_outfit = Some((name, n.get_perschar_outfit(name)?));
                }
                n.set_perschar_outfit(name, palmhook::OutfitId(outfit))?;
                Ok(Some(if index == 0 {
                    "Their outfit 0 set".into()
                } else {
                    format!("Their outfit {index} set")
                }))
            }
            Event::Confirmed("outfit", index) => {
                let outfit = OUTFITS[index.min(OUTFITS.len() - 1)];
                self.set_outfit(n, palmhook::OutfitId(outfit))?;
                Ok(Some(format!("Outfit {} set", index + 1)))
            }
            Event::Confirmed("body_preset", index) => {
                let (key, name) = crate::body::PRESETS[index.min(crate::body::PRESETS.len() - 1)];
                let Some(values) = self.body_shapes.as_ref().and_then(|s| s.values(key)) else {
                    return Ok(Some(crate::body::NOT_GENERATED.into()));
                };
                for ((id, _, _), value) in crate::body::EXPRESSIONS.iter().zip(values) {
                    if let Some(Item {
                        kind: Kind::Slider { value: v, .. },
                        ..
                    }) = menu.item_mut(id)
                    {
                        *v = value;
                    }
                }
                self.body = values;
                Ok(Some(format!("{name} loaded (not applied yet)")))
            }
            Event::Confirmed("seat", index) => {
                let ped = n.player_ped_id()?;
                let vehicle = n.get_vehicle_ped_is_using(ped)?;
                if vehicle.is_none() {
                    return Ok(Some("You are not in a vehicle".into()));
                }
                let seat = index as i32 - 1;
                n.set_ped_into_vehicle(ped, vehicle, seat)?;
                Ok(None)
            }
            Event::Activated(id) => self.activate(menu, id, n),
            _ => Ok(None),
        }
    }

    fn vehicle(&self, n: &mut NativeContext) -> Result<Option<EntityRef>, NativeError> {
        let ped = n.player_ped_id()?;
        let vehicle = n.get_vehicle_ped_is_using(ped)?;
        Ok((!vehicle.is_none()).then_some(vehicle))
    }

    fn apply_toggle(
        &mut self,
        id: &str,
        on: bool,
        n: &mut NativeContext,
    ) -> Result<(), NativeError> {
        let ped = n.player_ped_id()?;
        // Just applied: the once-a-second pass need not repeat it at once.
        self.last_applied = Some(self.now);
        self.last_ped = Some(ped);
        match id {
            "god" => n.set_entity_invincible(ped, on)?,
            "no_ragdoll" => n.set_ped_can_ragdoll(ped, !on)?,
            "invisible" => n.set_entity_visible(ped, !on)?,
            "no_collision" => n.set_entity_collision(ped, !on)?,
            "freeze" => n.freeze_entity_position(ped, on)?,
            "breath" => n.set_ped_max_time_underwater(ped, if on { -1.0 } else { 60.0 })?,
            "drunk" => n.set_ped_drunkness(ped, on, if on { 1.0 } else { 0.0 })?,
            "stamina" => n.entity_float(
                Native::SetStaminaDepletionMultiplier,
                ped,
                if on { 0.0 } else { 1.0 },
            )?,
            "never_wanted" => {
                n.set_disable_player_wanted_level(ped, on)?;
                n.set_max_wanted_level(if on { 0 } else { self.max_wanted })?;
                if on {
                    n.clear_player_wanted_level(ped)?;
                }
            }
            "infinite_clip" => n.set_ped_infinite_ammo_clip(ped, on)?,
            "freeze_time" => n.pause_clock(on)?,
            "freeze_weather" => n.set_weather_type_frozen(on)?,
            "blackout" => n.bool_setter(Native::DisableFarArtificialLights, on)?,
            "no_cops" => n.bool_setter(Native::SetCreateRandomCops, !on)?,
            "no_police" => {
                n.bool_setter(Native::SetCreateRandomCops, !on)?;
                n.set_max_wanted_level(if on { 0 } else { self.max_wanted })?;
                if on {
                    n.clear_player_wanted_level(ped)?;
                    n.command(Native::CancelAllPoliceReports)?;
                }
            }
            "veh_god" | "tyres" | "engine" | "veh_gravity" | "locked" | "unbreakable_lights" => {
                if let Some(v) = self.vehicle(n)? {
                    self.apply_vehicle_toggle(id, on, v, n)?;
                }
            }
            "npc_freeze" => {
                if let Some((partner, _)) = self.partner {
                    n.freeze_entity_position(partner, on)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn apply_vehicle_toggle(
        &self,
        id: &str,
        on: bool,
        v: EntityRef,
        n: &mut NativeContext,
    ) -> Result<(), NativeError> {
        match id {
            "veh_god" => {
                n.set_entity_invincible(v, on)?;
                n.entity_flag(Native::SetVehicleStrong, v, on)?;
                n.entity_flag(Native::SetVehicleCanBreak, v, !on)?;
                n.entity_flag(Native::SetVehicleWheelsCanBreak, v, !on)?;
                n.entity_flag(Native::SetVehicleCanBeVisiblyDamaged, v, !on)?;
                n.entity_flag(Native::SetDisableVehicleEngineFires, v, on)?;
                n.entity_flag(Native::SetDisableVehiclePetrolTankFires, v, on)?;
                n.entity_flag(Native::SetVehicleEngineCanDegrade, v, !on)?;
                n.entity_flag(Native::SetVehicleHasStrongAxles, v, on)?;
                n.entity_flag(Native::SetDisableVehiclePetrolTankDamage, v, on)?;
            }
            "tyres" => n.entity_flag(Native::SetVehicleTyresCanBurst, v, !on)?,
            "engine" => n.set_vehicle_engine_on(v, on)?,
            "veh_gravity" => n.entity_flag(Native::SetEntityHasGravity, v, !on)?,
            "locked" => n.entity_int(Native::SetVehicleDoorsLocked, v, if on { 2 } else { 1 })?,
            "unbreakable_lights" => n.entity_flag(Native::SetVehicleHasUnbreakableLights, v, on)?,
            _ => {}
        }
        Ok(())
    }

    fn apply_value(
        &mut self,
        id: &str,
        value: f32,
        n: &mut NativeContext,
    ) -> Result<(), NativeError> {
        match id {
            "regen" => {
                self.regen = value;
                let player = n.get_player_index()?;
                n.invoke(
                    Native::SetPlayerHealthRechargeMultiplier,
                    &[palmhook::Value::Int(player), palmhook::Value::Float(value)],
                )?;
            }
            "max_wanted" => {
                self.max_wanted = value as i32;
                if !self.is("never_wanted") && !self.is("no_police") {
                    n.set_max_wanted_level(self.max_wanted)?;
                }
            }
            "hour" => n.set_clock_time(value as i32, 0, 0)?,
            id if id.starts_with("body_") => {
                if let Some(i) = crate::body::EXPRESSIONS.iter().position(|e| e.0 == id) {
                    self.body[i] = value;
                }
            }
            "wetness" => {
                let ped = n.player_ped_id()?;
                n.entity_float(Native::SetPedWetnessAmount, ped, value)?;
            }
            "sweat" => {
                let ped = n.player_ped_id()?;
                n.entity_float(Native::SetPedSweat, ped, value)?;
            }
            "run_speed" => {
                self.run_speed = value;
                let ped = n.player_ped_id()?;
                n.set_ped_move_rate_override(ped, value)?;
            }
            "time_scale" => n.float_setter(Native::SetTimeScale, value)?,
            "ped_density" => self.ped_density = value,
            "vehicle_density" => self.vehicle_density = value,
            "dirt" => {
                if let Some(v) = self.vehicle(n)? {
                    n.entity_float(Native::SetVehicleDirtLevel, v, value)?;
                }
            }
            "top_speed" => {
                self.top_speed = value;
                if let Some(v) = self.vehicle(n)? {
                    n.entity_float(Native::ModifyVehicleTopSpeed, v, value)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn activate(
        &mut self,
        menu: &mut Menu,
        id: &'static str,
        n: &mut NativeContext,
    ) -> Result<Toast, NativeError> {
        let ped = n.player_ped_id()?;
        let done = |text: &str| Ok(Some(text.to_string()));
        match id {
            "heal" => {
                let max = n.get_entity_max_health(ped)?;
                n.set_entity_health(ped, max)?;
                done("Health restored")
            }
            "clear_wanted" => {
                n.clear_player_wanted_level(ped)?;
                done("Wanted level cleared")
            }
            "clean" => {
                n.entity_command(Native::ClearPedBloodDamage, ped)?;
                n.entity_command(Native::ClearPedWetness, ped)?;
                n.clear_ped_env_dirt(ped)?;
                done("Cleaned up")
            }
            "extinguish" => {
                n.stop_entity_fire(ped)?;
                done("Fire put out")
            }
            "suicide" => {
                n.set_entity_health(ped, 0)?;
                Ok(None)
            }
            "outfit_none" => {
                self.set_outfit(n, palmhook::OutfitId(0))?;
                done("Outfit 0 set")
            }
            "npc_outfit_restore" => match self.saved_npc_outfit.take() {
                Some((name, outfit)) => {
                    n.set_perschar_outfit(name, outfit)?;
                    done("Their outfit restored")
                }
                None => done("No saved outfit"),
            },
            "outfit_restore" => match self.saved_outfit.take() {
                Some((character, outfit)) => {
                    n.set_perschar_outfit(character, outfit)?;
                    done("Outfit restored")
                }
                None => done("No saved outfit"),
            },
            "repair" | "clean_vehicle" | "veh_legal" | "flip" | "boost" | "doors_open"
            | "doors_close" | "extinguish_vehicle" | "remove_windows" | "explode_vehicle" => {
                let Some(v) = self.vehicle(n)? else {
                    return done("You are not in a vehicle");
                };
                match id {
                    "repair" => {
                        n.set_vehicle_fixed(v)?;
                        n.entity_float(Native::SetVehicleBodyHealth, v, 1000.0)?;
                        n.entity_float(Native::SetVehiclePetrolTankHealth, v, 1000.0)?;
                        n.set_vehicle_engine_health(v, 1000.0)?;
                        done("Vehicle repaired")
                    }
                    "clean_vehicle" => {
                        n.entity_float(Native::SetVehicleDirtLevel, v, 0.0)?;
                        n.entity_float(Native::SetVehicleMudLevel, v, 0.0)?;
                        n.entity_float(Native::SetVehicleWetLevel, v, 0.0)?;
                        done("Vehicle washed")
                    }
                    "veh_legal" => {
                        n.entity_flag(Native::SetVehicleIsStolen, v, false)?;
                        n.entity_flag(Native::SetVehicleInfluencesWantedLevel, v, false)?;
                        done("Vehicle is yours")
                    }
                    "flip" => {
                        n.set_vehicle_on_ground_properly(v)?;
                        done("Flipped upright")
                    }
                    "boost" => {
                        n.set_vehicle_forward_speed(v, 40.0)?;
                        Ok(None)
                    }
                    "doors_open" => {
                        for door in 0..6 {
                            n.set_vehicle_door_open(v, door, false, false)?;
                        }
                        done("Doors open")
                    }
                    "extinguish_vehicle" => {
                        n.stop_entity_fire(v)?;
                        done("Vehicle fire put out")
                    }
                    "remove_windows" => {
                        // The scripts remove windows 0 to 3.
                        for window in 0..4 {
                            n.entity_int(Native::RemoveVehicleWindow, v, window)?;
                        }
                        done("Windows removed")
                    }
                    "explode_vehicle" => {
                        n.explode_vehicle(v)?;
                        Ok(None)
                    }
                    _ => {
                        n.entity_flag(Native::SetVehicleDoorsShut, v, false)?;
                        done("Doors closed")
                    }
                }
            }
            "refill" => {
                n.refill_ammo_in_current_ped_weapon(ped)?;
                done("Ammo refilled")
            }
            "give_all" => {
                let before = n.get_best_ped_weapon(ped)?;
                for loadout in all_weapon_loadouts() {
                    n.give_loadout(ped, loadout)?;
                }
                let after = n.get_best_ped_weapon(ped)?;
                done(&format!(
                    "All weapons given (best weapon {before:08X} -> {after:08X})"
                ))
            }
            "best_weapon" => {
                let weapon = n.get_best_ped_weapon(ped)?;
                if weapon == 0 {
                    return done("No weapon to switch to");
                }
                n.set_current_ped_weapon(ped, weapon, true)?;
                done("Best weapon equipped")
            }
            "skip_hour" => {
                n.add_to_clock_time(1, 0, 0)?;
                done("One hour later")
            }
            "next_weather" => {
                let next = n.get_next_weather_type()?;
                if next == 0 {
                    return done("No weather change is coming");
                }
                n.set_weather_type(next)?;
                done("Weather changed")
            }
            "remove_ammo" => {
                n.entity_command(Native::RemoveAllPedAmmo, ped)?;
                done("Ammo removed")
            }
            "clear_weather" => {
                n.clear_override_weather()?;
                n.command(Native::ClearWeatherTypePersist)?;
                done("Weather restored")
            }
            "lightning" => {
                n.command(Native::ForceLightningFlash)?;
                Ok(None)
            }
            "clear_area" => {
                let at: Vector3 = n.get_entity_coords(ped)?.into();
                n.clear_area(at, 60.0, 0)?;
                done("Area cleared")
            }
            "tp_waypoint" => {
                if !n.is_waypoint_active()? {
                    return done("Set a waypoint on the map first");
                }
                let target = n.get_waypoint_coords()?;
                self.teleport(n, ped, target)?;
                // The waypoint has no ground height: find it once collision streams in.
                self.settle = Some((target, self.now + SETTLE_FOR));
                done("Teleported to the waypoint")
            }
            "tp_forward" => {
                let target =
                    n.get_offset_from_entity_in_world_coords(ped, Vector3::new(0.0, 5.0, 0.0))?;
                n.set_entity_coords(ped, target)?;
                Ok(None)
            }
            "tp_vehicle" => {
                let at: Vector3 = n.get_entity_coords(ped)?.into();
                let vehicle = nearest_vehicle(n, at, VEHICLE_SEARCH_RADIUS)?;
                if vehicle.is_none() {
                    return done("No vehicle within 50 metres");
                }
                n.task_warp_ped_into_vehicle(ped, vehicle, -1)?;
                done("In the nearest vehicle")
            }
            "tp_save" => {
                let position: Vector3 = n.get_entity_coords(ped)?.into();
                let heading = n.get_entity_heading(ped)?;
                let name = format!("Saved place {}", self.places.len() + 1);
                self.places.push(Place {
                    name: name.clone(),
                    position,
                    heading,
                });
                menu.set_items("places", place_items(&self.places));
                match save_places(&self.places_path, &self.places) {
                    Ok(()) => done(&format!("{name} saved")),
                    Err(e) => done(&format!(
                        "Saved for this session; could not write teleports.json: {e}"
                    )),
                }
            }
            id if id.starts_with("place_") => {
                let index: usize = id["place_".len()..].parse().unwrap_or(usize::MAX);
                let Some(place) = self.places.get(index).cloned() else {
                    return Ok(None);
                };
                self.teleport(n, ped, place.position)?;
                n.set_entity_heading(ped, place.heading)?;
                done(&format!("Teleported to {}", place.name))
            }
            "spawn_partner" => {
                let player = n.get_player_index()?;
                let me = n.get_player_character_name_hash(player)?;
                let other = if me == PLAYER_LUCIA {
                    PLAYER_JASON
                } else {
                    PLAYER_LUCIA
                };
                self.spawn(n, other, "Partner".into())
            }
            "despawn_partner" => {
                let Some((_, character)) = self.partner.take() else {
                    return done("No partner spawned");
                };
                n.force_despawn_perschar(character)?;
                done("Partner sent away")
            }
            "npc_follow" | "npc_attack" | "npc_heal" | "npc_kill" => {
                let Some((partner, _)) = self.partner else {
                    return done("Spawn the partner first");
                };
                match id {
                    "npc_follow" => {
                        let group = n.get_ped_group_index(ped)?;
                        n.set_ped_as_group_member(partner, group)?;
                        done("Partner follows you")
                    }
                    "npc_attack" => {
                        n.entity_command(Native::RemovePedFromGroup, partner)?;
                        n.task_combat_ped(partner, ped)?;
                        done("Partner attacks you")
                    }
                    "npc_heal" => {
                        let max = n.get_entity_max_health(partner)?;
                        n.set_entity_health(partner, max)?;
                        done("Partner healed")
                    }
                    _ => {
                        n.set_entity_health(partner, 0)?;
                        Ok(None)
                    }
                }
            }
            "explosion" => {
                let at =
                    n.get_offset_from_entity_in_world_coords(ped, Vector3::new(0.0, 10.0, 0.0))?;
                n.add_explosion(at, 2, 5.0)?;
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn teleport(
        &self,
        n: &mut NativeContext,
        ped: EntityRef,
        target: Vector3,
    ) -> Result<(), NativeError> {
        n.load_scene_start_sphere(target, 20.0, 0)?;
        n.request_collision_at_coord(target)?;
        let vehicle = n.get_vehicle_ped_is_using(ped)?;
        let mover = if vehicle.is_none() { ped } else { vehicle };
        n.set_entity_coords(mover, target)
    }

    /// Wear `outfit`, saving the outfit worn before the menu first changed it.
    fn set_outfit(
        &mut self,
        n: &mut NativeContext,
        outfit: palmhook::OutfitId,
    ) -> Result<(), NativeError> {
        let player = n.get_player_index()?;
        let name = n.get_player_character_name_hash(player)?;
        if self.saved_outfit.is_none_or(|(saved, _)| saved != name) {
            self.saved_outfit = Some((name, n.get_perschar_outfit(name)?));
        }
        n.set_perschar_outfit(name, outfit)
    }

    /// Spawn a story character beside the player, as the story scripts do
    /// (look up, create if needed, force-spawn); its ped may take a few frames.
    fn spawn(
        &mut self,
        n: &mut NativeContext,
        hash: u32,
        label: String,
    ) -> Result<Toast, NativeError> {
        let (character, ped) = n.spawn_character(hash)?;
        if character.0 == 0 {
            return Ok(Some(format!("{label} is not available")));
        }
        self.partner_name = Some(hash);
        if ped.is_none() {
            self.pending_spawn = Some((character, label.clone(), self.now + SPAWN_FOR));
            return Ok(Some(format!("{label} is spawning")));
        }
        self.place_spawned(n, character, ped)?;
        Ok(Some(format!("{label} spawned")))
    }

    fn place_spawned(
        &mut self,
        n: &mut NativeContext,
        character: palmhook::PersistentCharacterId,
        ped: EntityRef,
    ) -> Result<(), NativeError> {
        let player = n.player_ped_id()?;
        let beside =
            n.get_offset_from_entity_in_world_coords(player, Vector3::new(1.5, 0.5, 0.0))?;
        n.set_entity_coords(ped, beside)?;
        self.partner = Some((ped, character));
        Ok(())
    }

    /// Poll a spawning character's ped and place it once it exists.
    fn finish_spawn(&mut self, n: &mut NativeContext) -> Result<(), NativeError> {
        let Some((character, _, until)) = self.pending_spawn else {
            return Ok(());
        };
        if self.now >= until {
            self.pending_spawn = None;
            return Ok(());
        }
        let ped = n.get_perschar_ped_index(character)?;
        if !ped.is_none() && n.does_entity_exist(ped)? {
            self.pending_spawn = None;
            self.place_spawned(n, character, ped)?;
        }
        Ok(())
    }

    /// After a waypoint teleport, probe down from high above the target each
    /// tick until the streamed collision reports ground, then stand on it.
    fn settle_on_ground(
        &mut self,
        n: &mut NativeContext,
        target: Vector3,
        until: Instant,
    ) -> Result<(), NativeError> {
        if self.now >= until {
            self.settle = None;
            return Ok(());
        }
        let probe = Vector3::new(target.x, target.y, 1000.0);
        if let Some(z) = n.get_ground_z(probe)? {
            self.settle = None;
            let ped = n.player_ped_id()?;
            let vehicle = n.get_vehicle_ped_is_using(ped)?;
            let mover = if vehicle.is_none() { ped } else { vehicle };
            n.set_entity_coords(mover, Vector3::new(target.x, target.y, z + 0.5))?;
        }
        Ok(())
    }

    /// Every tick: re-apply persistent options. `*_THIS_FRAME` natives run
    /// each frame; the rest once a second or when the player's ped changes.
    pub fn tick(&mut self, n: &mut NativeContext) -> Result<(), NativeError> {
        if let Some((target, until)) = self.settle {
            self.settle_on_ground(n, target, until)?;
        }
        if self.pending_spawn.is_some() {
            self.finish_spawn(n)?;
        }
        // The common case, nothing on: no native call at all.
        if self.on.is_empty()
            && self.ped_density >= 1.0
            && self.vehicle_density >= 1.0
            && self.run_speed == 1.0
        {
            return Ok(());
        }
        if self.ped_density < 1.0 {
            n.float_setter(
                Native::SetAmbientPedDensityMultiplierThisFrame,
                self.ped_density,
            )?;
            n.float_setter(
                Native::SetScenarioPedDensityMultiplierThisFrame,
                self.ped_density,
            )?;
        }
        if self.vehicle_density < 1.0 {
            n.float_setter(
                Native::SetVehicleDensityMultiplierThisFrame,
                self.vehicle_density,
            )?;
            n.float_setter(
                Native::SetRandomVehicleDensityMultiplierThisFrame,
                self.vehicle_density,
            )?;
            n.float_setter(
                Native::SetParkedVehicleDensityMultiplierThisFrame,
                self.vehicle_density,
            )?;
        }
        let ped = n.player_ped_id()?;
        let due = self
            .last_applied
            .is_none_or(|t| self.now.saturating_duration_since(t) >= REAPPLY)
            || self.last_ped != Some(ped);
        if !due {
            return Ok(());
        }
        self.last_applied = Some(self.now);
        self.last_ped = Some(ped);
        if self.run_speed != 1.0 {
            n.set_ped_move_rate_override(ped, self.run_speed)?;
        }
        let on: Vec<&'static str> = self.on.iter().copied().collect();
        for id in on {
            match id {
                "infinite_ammo" => {
                    n.refill_ammo_in_current_ped_weapon(ped)?;
                }
                "stamina" => {
                    n.restore_ped_stamina(ped, 100.0)?;
                    self.apply_toggle(id, true, n)?;
                }
                // Applied once; re-applying would undo a manual change.
                "freeze_time" | "freeze_weather" | "blackout" | "npc_freeze" | "drunk" => {}
                _ => self.apply_toggle(id, true, n)?,
            }
        }
        Ok(())
    }
}

/// How far **Into nearest vehicle** looks, in metres.
const VEHICLE_SEARCH_RADIUS: f32 = 50.0;
/// Most vehicles one search reads; each costs three natives.
const VEHICLE_SEARCH_LIMIT: i32 = 64;
/// `_GET_ENTITIES_NEAR_POINT` class for vehicles (1 is peds).
const ITEMSET_CLASS_VEHICLES: i32 = 2;

/// The vehicle nearest `at` within `radius`, or [`EntityRef::NONE`].
///
/// `GET_CLOSEST_VEHICLE` crashed the game, so this collects the vehicles
/// into an item set and compares their positions instead. The set is
/// destroyed on every path, including errors.
fn nearest_vehicle(
    n: &mut NativeContext,
    at: Vector3,
    radius: f32,
) -> Result<EntityRef, NativeError> {
    use palmhook::Value as V;
    let V::Int(set) = n.invoke(Native::CreateItemset, &[V::Boolean(true)])? else {
        return Ok(EntityRef::NONE);
    };
    let found = nearest_in_itemset(n, set, at, radius);
    let destroyed = n.invoke(Native::DestroyItemset, &[V::Int(set)]);
    let vehicle = found?;
    destroyed?;
    Ok(vehicle)
}

fn nearest_in_itemset(
    n: &mut NativeContext,
    set: i32,
    at: Vector3,
    radius: f32,
) -> Result<EntityRef, NativeError> {
    use palmhook::Value as V;
    let count = match n.invoke(
        Native::GetEntitiesNearPoint,
        &[
            V::Vector(at),
            V::Float(radius),
            V::Int(set),
            V::Int(ITEMSET_CLASS_VEHICLES),
        ],
    )? {
        V::Int(count) => count.clamp(0, VEHICLE_SEARCH_LIMIT),
        _ => 0,
    };
    let mut nearest = (EntityRef::NONE, f32::INFINITY);
    for index in 0..count {
        let V::Int(item) = n.invoke(
            Native::GetIndexedItemInItemset,
            &[V::Int(index), V::Int(set)],
        )?
        else {
            continue;
        };
        let V::Entity(vehicle) = n.invoke(Native::GetEntityFromItem, &[V::Int(item)])? else {
            continue;
        };
        if vehicle.is_none() {
            continue;
        }
        let p: Vector3 = n.get_entity_coords(vehicle)?.into();
        let d = (p.x - at.x).powi(2) + (p.y - at.y).powi(2) + (p.z - at.z).powi(2);
        if d < nearest.1 {
            nearest = (vehicle, d);
        }
    }
    Ok(nearest.0)
}

fn label(menu: &Menu, id: &str) -> String {
    menu.item(id)
        .map(|i| i.label.clone())
        .unwrap_or_else(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_root_tab_has_a_page_and_ids_are_unique() {
        let menu = build_menu();
        let view = menu.view();
        assert_eq!(view.tabs.len(), 7);
        let mut ids = std::collections::HashSet::new();
        for id in [
            "root", "player", "vehicle", "weapons", "world", "teleport", "places", "npcs", "misc",
            "body",
        ] {
            let page = menu.page(id).unwrap_or_else(|| panic!("page {id}"));
            for item in &page.items {
                if !item.id.is_empty() {
                    assert!(ids.insert(item.id), "duplicate id {}", item.id);
                }
            }
        }
    }

    #[test]
    fn places_round_trip_through_json() {
        let dir = std::env::temp_dir().join(format!("palmhook-menu-test-{}", std::process::id()));
        let path = dir.join("teleports.json");
        let places = vec![Place {
            name: "Pier".into(),
            position: Vector3::new(1.5, -2.0, 3.25),
            heading: 90.0,
        }];
        save_places(&path, &places).unwrap();
        assert_eq!(load_places(&path), places);
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!(place_items(&places)[0].id, "place_0");
        assert_eq!(place_items(&[])[0].kind, Kind::Unavailable);
    }

    #[test]
    fn weather_names_hash_like_the_scripts() {
        // Hashes found compared in the story scripts' weather checks.
        assert_eq!(joaat("RAIN"), 0x54A6_9840);
        assert_eq!(joaat("THUNDERSTORM"), 0x7C1C_4A13);
        assert_eq!(joaat("HURRICANE"), 0x320D_0951);
    }

    /// Serves one item set of vehicles at fixed positions and records calls.
    struct ItemsetGame {
        /// Vehicle token and position for each item, in set order.
        vehicles: Vec<(u64, Vector3)>,
        fail_scan: bool,
        calls: Vec<(Native, Vec<palmhook::Value>)>,
    }

    const SET: i32 = 7;

    impl palmhook::NativeBackend for ItemsetGame {
        fn supports(&self, _: Native) -> bool {
            true
        }

        fn invoke(
            &mut self,
            native: Native,
            arguments: &[palmhook::Value],
        ) -> Result<palmhook::Value, NativeError> {
            use palmhook::{Value as V, WorldPosition};
            self.calls.push((native, arguments.to_vec()));
            Ok(match (native, arguments) {
                (Native::CreateItemset, _) => V::Int(SET),
                (Native::GetEntitiesNearPoint, _) if self.fail_scan => {
                    return Err(NativeError::InvalidResult);
                }
                (Native::GetEntitiesNearPoint, [.., V::Int(SET), V::Int(2)]) => {
                    V::Int(self.vehicles.len() as i32)
                }
                (Native::GetIndexedItemInItemset, [V::Int(index), V::Int(SET)]) => {
                    V::Int(100 + index)
                }
                (Native::GetEntityFromItem, [V::Int(item)]) => {
                    let (token, _) = self.vehicles[(item - 100) as usize];
                    V::Entity(EntityRef::from_host_token(token))
                }
                (Native::GetEntityCoords, [V::Entity(entity)]) => {
                    let (_, p) = self
                        .vehicles
                        .iter()
                        .find(|v| v.0 == entity.host_token())
                        .unwrap();
                    V::WorldPosition(WorldPosition {
                        x: p.x,
                        y: p.y,
                        z: p.z,
                    })
                }
                (Native::DestroyItemset, [V::Int(SET)]) => V::Unit,
                other => panic!("unexpected call {other:?}"),
            })
        }
    }

    fn itemset_game(vehicles: Vec<(u64, Vector3)>) -> ItemsetGame {
        ItemsetGame {
            vehicles,
            fail_scan: false,
            calls: Vec::new(),
        }
    }

    fn called(game: &ItemsetGame, native: Native) -> usize {
        game.calls.iter().filter(|c| c.0 == native).count()
    }

    #[test]
    fn nearest_vehicle_uses_an_itemset_and_destroys_it() {
        let mut game = itemset_game(vec![
            (11, Vector3::new(30.0, 0.0, 0.0)),
            (12, Vector3::new(0.0, 4.0, 1.0)),
            (13, Vector3::new(-10.0, 0.0, 0.0)),
        ]);
        let vehicle = {
            let mut n = NativeContext::new(&mut game);
            nearest_vehicle(&mut n, Vector3::new(0.0, 0.0, 0.0), 50.0).unwrap()
        };
        assert_eq!(vehicle, EntityRef::from_host_token(12));
        assert_eq!(called(&game, Native::GetClosestVehicle), 0);
        assert_eq!(called(&game, Native::CreateItemset), 1);
        assert_eq!(called(&game, Native::GetEntityCoords), 3);
        assert_eq!(game.calls.last().unwrap().0, Native::DestroyItemset);
        assert_eq!(called(&game, Native::DestroyItemset), 1);
    }

    #[test]
    fn nearest_vehicle_returns_none_for_an_empty_set_and_still_destroys_it() {
        let mut game = itemset_game(Vec::new());
        let vehicle = {
            let mut n = NativeContext::new(&mut game);
            nearest_vehicle(&mut n, Vector3::new(1.0, 2.0, 3.0), 50.0).unwrap()
        };
        assert!(vehicle.is_none());
        assert_eq!(called(&game, Native::DestroyItemset), 1);
    }

    #[test]
    fn nearest_vehicle_destroys_the_set_when_the_scan_fails() {
        let mut game = itemset_game(vec![(11, Vector3::new(1.0, 0.0, 0.0))]);
        game.fail_scan = true;
        let result = {
            let mut n = NativeContext::new(&mut game);
            nearest_vehicle(&mut n, Vector3::new(0.0, 0.0, 0.0), 50.0)
        };
        assert_eq!(result, Err(NativeError::InvalidResult));
        assert_eq!(game.calls.last().unwrap().0, Native::DestroyItemset);
    }

    #[test]
    fn nearest_vehicle_reads_at_most_the_search_limit() {
        let far = Vector3::new(40.0, 0.0, 0.0);
        let mut game = itemset_game((0..100).map(|i| (1000 + i, far)).collect());
        {
            let mut n = NativeContext::new(&mut game);
            nearest_vehicle(&mut n, Vector3::new(0.0, 0.0, 0.0), 50.0).unwrap();
        }
        assert_eq!(
            called(&game, Native::GetEntityCoords),
            VEHICLE_SEARCH_LIMIT as usize
        );
        assert_eq!(called(&game, Native::DestroyItemset), 1);
    }
}
