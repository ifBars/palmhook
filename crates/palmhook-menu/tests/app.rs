//! Drives the whole menu with the documented keys against a fake game that
//! records native calls, and a fake engine surface that records overlay
//! layers and input capture. Needs the Windows fonts (Bahnschrift, Segoe UI).

use std::time::{Duration, Instant};

use palmhook::{
    EntityRef, ModelHash, Native, NativeBackend, NativeContext, NativeError, PersistentCharacterId,
    Value, ValueKind, WorldPosition,
};
use palmhook_menu::input::{Raw, pad, vk};
use palmhook_menu::render::Rendered;
use palmhook_menu::text::Fonts;
use palmhook_menu::{App, LAYER_MENU, LAYER_READOUTS, Painter, Surface};

const PLAYER: EntityRef = EntityRef::from_host_token(7);
const CAR: EntityRef = EntityRef::from_host_token(9);

/// Answers every read with a plausible value; refuses writes unless allowed.
struct FakeGame {
    calls: Vec<(Native, Vec<Value>)>,
    allow_writes: bool,
    in_car: bool,
}

impl NativeBackend for FakeGame {
    fn supports(&self, _: Native) -> bool {
        true
    }

    fn invoke(&mut self, native: Native, arguments: &[Value]) -> Result<Value, NativeError> {
        let info = native.info();
        if info.mutates && !self.allow_writes {
            return Err(NativeError::MutationDisabled(native));
        }
        self.calls.push((native, arguments.to_vec()));
        Ok(match native {
            Native::PlayerPedId => Value::Entity(PLAYER),
            Native::GetVehiclePedIsUsing => {
                Value::Entity(if self.in_car { CAR } else { EntityRef::NONE })
            }
            Native::GetEntityMaxHealth => Value::Int(200),
            Native::IsWaypointActive => Value::Boolean(true),
            Native::GetWaypointCoords => Value::Vector(palmhook::Vector3::new(10.0, 20.0, 30.0)),
            Native::GetGroundZAndNormalFor3dCoord => Value::Ground(Some(palmhook::GroundHit {
                z: 12.0,
                normal: palmhook::Vector3::new(0.0, 0.0, 1.0),
            })),
            Native::GetEntityCoords => Value::WorldPosition(WorldPosition {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            }),
            _ => match info.result {
                ValueKind::Unit => Value::Unit,
                ValueKind::Boolean => Value::Boolean(true),
                ValueKind::Int => Value::Int(1),
                ValueKind::Hash => Value::Hash(1),
                ValueKind::Unsigned => Value::Unsigned(1),
                ValueKind::Float => Value::Float(0.033),
                ValueKind::Vector => Value::Vector(palmhook::Vector3::new(0.0, 5.0, 0.0)),
                ValueKind::WorldPosition => Value::WorldPosition(WorldPosition {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                }),
                ValueKind::Entity => Value::Entity(EntityRef::from_host_token(11)),
                ValueKind::Model => Value::Model(ModelHash(0x1234)),
                ValueKind::Outfit => Value::Outfit(palmhook::OutfitId(0x1234_5678)),
                ValueKind::PersistentCharacter => {
                    Value::PersistentCharacter(PersistentCharacterId(3))
                }
                _ => return Err(NativeError::InvalidResult),
            },
        })
    }

    fn invoke_with_outputs(
        &mut self,
        native: Native,
        arguments: &[Value],
        outputs: &mut [Value],
    ) -> Result<Value, NativeError> {
        for (slot, &kind) in outputs.iter_mut().zip(native.info().outputs) {
            *slot = match kind {
                ValueKind::Hash => Value::Hash(1),
                ValueKind::Int => Value::Int(1),
                ValueKind::Float => Value::Float(1.0),
                ValueKind::Boolean => Value::Boolean(true),
                ValueKind::Vector => Value::Vector(palmhook::Vector3::new(0.0, 0.0, 0.0)),
                ValueKind::Entity => Value::Entity(EntityRef::NONE),
                _ => return Err(NativeError::InvalidResult),
            };
        }
        self.invoke(native, arguments)
    }
}

/// A layer and, when shown, the picture's x, y, width and height.
type LayerShown = (u32, Option<(i32, i32, u32, u32)>);

#[derive(Default)]
struct FakeSurface {
    layers: Vec<LayerShown>,
    captures: Vec<([u64; 4], u16)>,
}

impl Surface for FakeSurface {
    fn display_size(&mut self) -> Option<(u32, u32)> {
        Some((1920, 1080))
    }
    fn submit(&mut self, layer: u32, picture: Option<&Rendered>) -> i32 {
        self.layers.push((
            layer,
            picture.map(|p| (p.x, p.y, p.pixmap.width(), p.pixmap.height())),
        ));
        0
    }
    fn capture(&mut self, keys: [u64; 4], pad: u16) {
        self.captures.push((keys, pad));
    }
}

struct Rig {
    app: App,
    game: FakeGame,
    surface: FakeSurface,
    now: Instant,
}

impl Rig {
    /// `None`, with a note, when the Windows fonts the menu draws with are
    /// missing (some CI images); the test then skips.
    fn new(allow_writes: bool) -> Option<Rig> {
        let dir = std::env::temp_dir().join(format!(
            "palmhook-menu-app-{}-{allow_writes}",
            std::process::id()
        ));
        // SAFETY: set before the app reads it, in this test's own process.
        unsafe { std::env::set_var("VI_MOD_MENU_DIR", &dir) };
        let fonts = match Fonts::load() {
            Ok(fonts) => fonts,
            Err(error) => {
                eprintln!("skipping: menu fonts not available ({error})");
                return None;
            }
        };
        Some(Rig {
            app: App::new(Some(Painter::inline(fonts))),
            game: FakeGame {
                calls: Vec::new(),
                allow_writes,
                in_car: false,
            },
            surface: FakeSurface::default(),
            now: Instant::now(),
        })
    }

    fn frame(&mut self, raw: Raw) {
        self.now += Duration::from_millis(33);
        let mut natives = NativeContext::new(&mut self.game);
        self.app
            .tick(raw, self.now, &mut natives, &mut self.surface);
    }

    /// Press and release a key over two frames.
    fn key(&mut self, key: u8) {
        let mut raw = Raw::default();
        raw.press_key(key);
        self.frame(raw);
        self.frame(Raw::default());
    }

    fn buttons(&mut self, held: &[u16]) {
        for &b in held {
            self.frame(Raw {
                pad: b,
                ..Raw::default()
            });
        }
        self.frame(Raw::default());
    }

    fn called(&self, native: Native) -> Vec<Vec<Value>> {
        self.game
            .calls
            .iter()
            .filter(|c| c.0 == native)
            .map(|c| c.1.clone())
            .collect()
    }
}

#[test]
fn keyboard_opens_navigates_and_applies_god_mode() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    rig.frame(Raw::default());
    assert!(rig.surface.layers.is_empty(), "nothing drawn while closed");
    rig.key(vk::F4);
    assert!(rig.app.menu.open);
    let (layer, shown) = rig.surface.layers.last().cloned().unwrap();
    assert_eq!(layer, LAYER_MENU);
    let (x, y, w, h) = shown.expect("a menu picture");
    assert_eq!(y, 112, "below the wanted stars");
    assert_eq!(x + w as i32, 1920 - 64, "anchored to the top right");
    assert!(w > 600 && h > 600, "{w}x{h}");
    let (keys, buttons) = *rig.surface.captures.last().unwrap();
    assert_ne!(
        keys[1] & (1 << (vk::NUMPAD5 - 64)),
        0,
        "numpad 5 kept from the title"
    );
    assert_ne!(buttons & pad::A, 0);

    rig.key(vk::NUMPAD5); // Player
    rig.key(vk::NUMPAD5); // God mode
    assert_eq!(
        rig.called(Native::SetEntityInvincible),
        vec![vec![Value::Entity(PLAYER), Value::Boolean(true)]]
    );

    rig.key(vk::NUMPAD2);
    rig.key(vk::NUMPAD5); // Restore health
    assert_eq!(
        rig.called(Native::SetEntityHealth),
        vec![vec![Value::Entity(PLAYER), Value::Int(200)]]
    );

    // God mode is applied again a second later.
    for _ in 0..35 {
        rig.frame(Raw::default());
    }
    assert!(rig.called(Native::SetEntityInvincible).len() >= 2);

    rig.key(vk::BACK);
    rig.key(vk::NUMPAD0);
    assert!(!rig.app.menu.open);
    assert_eq!(
        rig.surface.layers.last().unwrap(),
        &(LAYER_MENU, None),
        "the layer is hidden on close"
    );
    assert_eq!(
        rig.surface.captures.last().unwrap().1,
        0,
        "pad released on close"
    );
}

#[test]
fn controller_combination_and_teleport_to_waypoint() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    rig.buttons(&[pad::RB, pad::RB | pad::X]);
    assert!(rig.app.menu.open);
    // RB alone switches to the next tab: Player, Vehicle, Weapons, World, Teleport.
    for _ in 0..5 {
        rig.buttons(&[pad::RB]);
    }
    assert_eq!(rig.app.menu.view().page_title, "Teleport");
    rig.buttons(&[pad::A]);
    // Teleport to the waypoint, then, on a later tick, onto the ground found below it.
    let moved = rig.called(Native::SetEntityCoords);
    assert_eq!(moved.len(), 2);
    assert_eq!(
        moved[0][1],
        Value::Vector(palmhook::Vector3::new(10.0, 20.0, 30.0))
    );
    assert_eq!(
        rig.called(Native::LoadSceneStartSphere).len(),
        1,
        "the destination is streamed first"
    );
    assert_eq!(
        moved[1][1],
        Value::Vector(palmhook::Vector3::new(10.0, 20.0, 12.5))
    );
    assert_eq!(
        rig.called(Native::GetGroundZAndNormalFor3dCoord)[0][0],
        Value::Vector(palmhook::Vector3::new(10.0, 20.0, 1000.0))
    );
    rig.buttons(&[pad::RB, pad::RB | pad::RIGHT]);
    assert!(!rig.app.menu.open, "RB + D-pad right closes");
}

#[test]
fn refused_changes_show_a_reason_and_vehicle_items_need_a_vehicle() {
    let Some(mut rig) = Rig::new(false) else {
        return;
    };
    rig.key(vk::F8);
    rig.key(vk::NUMPAD5);
    rig.key(vk::NUMPAD5);
    assert!(rig.called(Native::SetEntityInvincible).is_empty());
    // Vehicle tab, Repair while on foot.
    rig.game.allow_writes = true;
    rig.key(vk::NUMPAD9); // Player -> Vehicle
    assert_eq!(rig.app.menu.view().page_title, "Vehicle");
    rig.key(vk::NUMPAD2); // Repair
    rig.key(vk::NUMPAD5);
    assert!(rig.called(Native::SetVehicleFixed).is_empty());
    rig.game.in_car = true;
    rig.key(vk::NUMPAD5);
    assert_eq!(
        rig.called(Native::SetVehicleFixed),
        vec![vec![Value::Entity(CAR)]]
    );
}

#[test]
fn readouts_draw_their_own_layer() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    rig.app.features.on.insert("show_coords");
    rig.app.features.on.insert("show_fps");
    rig.frame(Raw::default());
    let readout = rig
        .surface
        .layers
        .iter()
        .find(|l| l.0 == LAYER_READOUTS)
        .cloned()
        .unwrap();
    let (x, _, _, _) = readout.1.unwrap();
    assert_eq!(x, 40, "readouts at the top left");
    rig.app.features.on.clear();
    rig.frame(Raw::default());
    assert_eq!(rig.surface.layers.last().unwrap(), &(LAYER_READOUTS, None));
}

#[test]
fn a_closed_menu_with_nothing_on_costs_no_native_calls() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    for _ in 0..300 {
        rig.frame(Raw::default());
    }
    assert!(
        rig.game.calls.is_empty(),
        "idle frames called {:?}",
        rig.game.calls.first()
    );
    assert!(rig.surface.layers.is_empty());
    // One persistent option: about one apply per second, not per frame.
    rig.key(vk::F4);
    rig.key(vk::NUMPAD5);
    rig.key(vk::NUMPAD5); // God mode on
    rig.key(vk::F4);
    let before = rig.called(Native::SetEntityInvincible).len();
    for _ in 0..60 {
        rig.frame(Raw::default()); // about two seconds
    }
    let applied = rig.called(Native::SetEntityInvincible).len() - before;
    assert!(
        (1..=3).contains(&applied),
        "{applied} applies in two seconds"
    );
}

/// Prints the cost of a game frame's tick, closed and open, for the record.
#[test]
fn tick_cost() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    let measure = |rig: &mut Rig, frames: u32| {
        let started = Instant::now();
        for _ in 0..frames {
            let mut natives = NativeContext::new(&mut rig.game);
            rig.app
                .tick(Raw::default(), rig.now, &mut natives, &mut rig.surface);
            rig.now += Duration::from_millis(33);
        }
        started.elapsed().as_secs_f64() * 1e6 / f64::from(frames)
    };
    let closed = measure(&mut rig, 2000);
    rig.key(vk::F4);
    let open = measure(&mut rig, 2000);
    eprintln!("tick: closed {closed:.2} us, open and idle {open:.2} us per frame");
}

/// Prints the cost of reading the real keyboard and pads, for the record.
#[cfg(windows)]
#[test]
fn host_input_read_cost() {
    let mut reader = palmhook_menu::input::host::Reader::default();
    reader.read(); // empty pad slots are then skipped for a second
    let started = Instant::now();
    for _ in 0..2000 {
        std::hint::black_box(reader.read());
    }
    eprintln!(
        "input read: {:.2} us per frame",
        started.elapsed().as_secs_f64() * 1e6 / 2000.0
    );
}

#[test]
fn scripted_keys_drive_the_menu_and_the_receipt_records_it() {
    let dir = std::env::temp_dir().join(format!("palmhook-menu-script-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let keys = dir.join("keys.txt");
    std::fs::write(&keys, "F4 NUMPAD5 NUMPAD5 bogus").unwrap();
    // SAFETY: this test's own variables, set before reading.
    unsafe {
        std::env::set_var("VI_MOD_MENU_KEYS_FILE", &keys);
        std::env::set_var("VI_MOD_MENU_LOG", dir.join("receipt.jsonl"));
    }
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    rig.app.receipt = palmhook_menu::testkit::Receipt::from_env();
    let mut scripted = palmhook_menu::testkit::ScriptedKeys::from_env().unwrap();
    for _ in 0..16 {
        let mut raw = Raw::default();
        scripted.apply(&mut raw, rig.app.receipt.as_mut());
        rig.frame(raw);
    }
    assert!(!keys.exists(), "the key file is consumed");
    assert!(rig.app.menu.open);
    assert_eq!(
        rig.called(Native::SetEntityInvincible).len(),
        1,
        "F4, Player, God mode"
    );
    let receipt = std::fs::read_to_string(dir.join("receipt.jsonl")).unwrap();
    for kind in ["keys_file", "event", "view", "submit", "status"] {
        assert!(
            receipt.contains(&format!("\"kind\":\"{kind}\"")),
            "{kind} missing:
{receipt}"
        );
    }
    assert!(receipt.contains("bogus"), "unknown key names are reported");
    let _ = std::fs::remove_dir_all(dir);
}

impl Rig {
    /// Move down the current page until the row labelled `label` is selected.
    fn select(&mut self, label: &str) {
        for _ in 0..60 {
            let view = self.app.menu.view();
            if view.rows.iter().any(|r| r.selected && r.label == label) {
                return;
            }
            self.key(vk::NUMPAD2);
        }
        panic!("no row {label} on {}", self.app.menu.view().page_title);
    }

    /// Open the tab whose title is `title` (tabs wrap, so this always ends).
    fn tab(&mut self, title: &str) {
        for _ in 0..10 {
            if self.app.menu.view().page_title == title {
                return;
            }
            self.key(vk::NUMPAD9);
        }
        panic!("no tab {title}");
    }
}

#[test]
fn third_batch_items_call_their_natives() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    rig.key(vk::F8);

    rig.tab("Player");
    rig.select("Clean up");
    rig.key(vk::NUMPAD5);
    assert_eq!(
        rig.called(Native::ClearPedEnvDirt),
        vec![vec![Value::Entity(PLAYER)]]
    );
    rig.select("Extinguish");
    rig.key(vk::NUMPAD5);
    assert_eq!(
        rig.called(Native::StopEntityFire),
        vec![vec![Value::Entity(PLAYER)]]
    );

    rig.tab("Weapons");
    rig.select("Equip best weapon");
    rig.key(vk::NUMPAD5);
    // The fake game ranks hash 1 best; it is equipped at once.
    assert_eq!(
        rig.called(Native::SetCurrentPedWeapon),
        vec![vec![
            Value::Entity(PLAYER),
            Value::Hash(1),
            Value::Boolean(true)
        ]]
    );

    rig.tab("World");
    rig.select("Skip one hour");
    rig.key(vk::NUMPAD5);
    assert_eq!(
        rig.called(Native::AddToClockTime),
        vec![vec![Value::Int(1), Value::Int(0), Value::Int(0)]]
    );
    rig.select("Next weather");
    rig.key(vk::NUMPAD5);
    assert_eq!(
        rig.called(Native::SetWeatherType),
        vec![vec![Value::Hash(1)]]
    );

    rig.game.in_car = true;
    rig.tab("Vehicle");
    rig.select("Unbreakable lights");
    rig.key(vk::NUMPAD5);
    assert_eq!(
        rig.called(Native::SetVehicleHasUnbreakableLights),
        vec![vec![Value::Entity(CAR), Value::Boolean(true)]]
    );
    rig.select("Remove windows");
    rig.key(vk::NUMPAD5);
    let windows: Vec<Value> = rig
        .called(Native::RemoveVehicleWindow)
        .into_iter()
        .map(|c| c[1])
        .collect();
    assert_eq!(windows, (0..4).map(Value::Int).collect::<Vec<_>>());

    rig.tab("Misc");
    rig.select("Explode vehicle");
    rig.key(vk::NUMPAD5);
    assert_eq!(
        rig.called(Native::ExplodeVehicle),
        vec![vec![Value::Entity(CAR)]]
    );

    // Into nearest vehicle: an item set of vehicles, never GET_CLOSEST_VEHICLE.
    // The fake game's set holds one item, entity 11.
    rig.tab("Teleport");
    rig.select("Into nearest vehicle");
    rig.key(vk::NUMPAD5);
    assert!(rig.called(Native::GetClosestVehicle).is_empty());
    let scan = rig.called(Native::GetEntitiesNearPoint);
    assert_eq!(scan.len(), 1);
    assert_eq!(scan[0][1], Value::Float(50.0));
    assert_eq!(scan[0][2], Value::Int(1), "the set CREATE_ITEMSET returned");
    assert_eq!(scan[0][3], Value::Int(2), "class 2: vehicles");
    assert_eq!(
        rig.called(Native::DestroyItemset),
        vec![vec![Value::Int(1)]]
    );
    assert_eq!(
        rig.called(Native::TaskWarpPedIntoVehicle),
        vec![vec![
            Value::Entity(PLAYER),
            Value::Entity(EntityRef::from_host_token(11)),
            Value::Int(-1)
        ]]
    );
}

#[test]
fn reference_lists_give_weapons_and_spawn_characters() {
    use palmhook::hashes;
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    rig.key(vk::F8);

    rig.tab("Weapons");
    rig.select("Give weapon");
    rig.key(vk::NUMPAD5);
    let given = rig.called(Native::GiveWeaponCollectionToPed);
    assert_eq!(given.len(), 1);
    // The first weapon in the list is given through its own loadout.
    let Value::Hash(first) = given[0][1] else {
        panic!("{given:?}")
    };
    assert!(hashes::weapon_loadouts::ALL.iter().any(|e| e.1 == first));
    // Around the give, the menu checks the weapon's spec and equips it.
    let spec = palmhook::joaat("WEAPONSPEC_AUTORIFLE_ASSAULT_DEFAULT");
    let checks = rig.called(Native::HasPedGotWeapon);
    assert!(
        checks.iter().any(|c| c[1] == Value::Hash(spec)),
        "{checks:?}"
    );
    assert!(
        rig.called(Native::SetCurrentPedWeapon)
            .iter()
            .any(|c| c[1] == Value::Hash(spec))
    );

    rig.select("Give all weapons");
    rig.key(vk::NUMPAD5);
    let all = rig.called(Native::GiveWeaponCollectionToPed);
    assert!(all.len() > 8, "{} loadouts given", all.len());
    assert!(
        all.iter()
            .any(|c| c[1] == Value::Hash(hashes::loadouts::LO_MISSION_DEFAULT_PISTOL_NO_EQUIP))
    );

    rig.tab("World");
    rig.select("Weather");
    rig.key(vk::NUMPAD5);
    let Value::Hash(weather) = rig.called(Native::SetWeatherType)[0][0] else {
        panic!()
    };
    assert_eq!(hashes::name_of(weather).map(|n| n.0), Some("weather"));

    rig.tab("NPCs");
    rig.select("Spawn character");
    rig.key(vk::NUMPAD5);
    let Value::Hash(who) = rig.called(Native::GetPerscharFromNameHash)[0][0] else {
        panic!()
    };
    assert_eq!(hashes::name_of(who).map(|n| n.0), Some("characters"));
    // The fake game already has the character's ped, so it is placed, not force-spawned.
    assert_eq!(rig.called(Native::GetPerscharPedIndex).len(), 1);
    assert!(rig.called(Native::ForceSpawnPerschar).is_empty());

    rig.select("Outfit");
    rig.key(vk::NUMPAD5);
    assert_eq!(
        rig.called(Native::SetPerscharOutfit),
        vec![vec![Value::Hash(who), Value::Outfit(palmhook::OutfitId(0))]]
    );
}

#[test]
fn appearance_items_call_their_natives_and_body_presets_load_sliders() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    rig.key(vk::F8);

    rig.tab("Player");
    rig.select("Drunk");
    rig.key(vk::NUMPAD5);
    assert_eq!(
        rig.called(Native::SetPedDrunkness),
        vec![vec![
            Value::Entity(PLAYER),
            Value::Boolean(true),
            Value::Float(1.0)
        ]]
    );
    rig.select("Wetness");
    rig.key(vk::NUMPAD6);
    assert_eq!(
        rig.called(Native::SetPedWetnessAmount),
        vec![vec![Value::Entity(PLAYER), Value::Float(0.1)]]
    );
    rig.select("Restore outfit");
    rig.key(vk::NUMPAD5);
    assert!(
        rig.called(Native::SetPerscharOutfit).is_empty(),
        "nothing saved yet"
    );

    rig.select("Body shape");
    rig.key(vk::NUMPAD5);
    assert_eq!(rig.app.menu.view().page_title, "Body shape");
    let before = rig.game.calls.len();
    let slider = |rig: &Rig, id: &str| match rig.app.menu.item(id).map(|i| &i.kind) {
        Some(palmhook_menu::menu::Kind::Slider { value, .. }) => *value,
        other => panic!("{id}: {other:?}"),
    };

    // No body-shapes.json: the preset says how to generate it and loads nothing.
    rig.app.features.body_shapes = None;
    rig.select("Preset");
    rig.key(vk::NUMPAD6);
    rig.key(vk::NUMPAD6);
    rig.key(vk::NUMPAD5);
    assert_eq!(slider(&rig, "body_gcweightback"), 0.0);
    assert_eq!(rig.app.features.body, [0.0; 27]);

    // With generated values (made-up numbers here, not the game's).
    rig.app.features.body_shapes = Some(
        palmhook_menu::body::BodyShapes::parse(
            r#"{"expressions": ["gcweightback", "gcweightbelly"],
                "presets": {"PED_BODYSHAPE_HEAVY": [0.9, 0.3]}}"#,
        )
        .unwrap(),
    );
    rig.key(vk::NUMPAD5);
    // Two steps right from Regular is Heavy.
    assert_eq!(slider(&rig, "body_gcweightback"), 0.9);
    assert_eq!(slider(&rig, "body_gcweightbelly"), 0.3);
    assert_eq!(slider(&rig, "body_gcweightchest"), 0.0);
    let body_calls: Vec<_> = rig.game.calls[before..]
        .iter()
        .filter(|(n, _)| *n != Native::PlayerPedId)
        .collect();
    assert!(
        body_calls.is_empty(),
        "no native applies body shape yet: {body_calls:?}"
    );
}
