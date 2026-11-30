//! The Lua host without a game: a stand-in runtime ([`FakeHost`]), a
//! stand-in title ([`FakeGame`]) and mods written to a temporary folder.
//! The last test goes through the exported companion entry point with a
//! fake host record, the way the runtime loads the DLL.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use lua_host::sandbox::Budget;
use palmhook::{
    EntityRef, GroundHit, ModelHash, NATIVES, Native, NativeBackend, NativeContext, NativeError,
    OutfitId, PersistentCharacterId, ScreenPoint, Value, ValueKind, Vector3, WorldPosition,
    companion::{HostAbout, LogLevel, Picture, Tick, abi},
    joaat,
    scarlett::{self, MutationPolicy, ScarlettBackend, WrapperInvoker},
    xbox_1_0_2_1,
};
use serde_json::Value as Json;

use crate::{
    api,
    engine::{Config, Engine, HostPort, LAYER},
    overlay::{self, TextItem},
};

// --- Stand-ins ---------------------------------------------------------

/// A folder under the temporary directory, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "palmhook-lua-test-{}-{label}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn manifest(id: &str, language: &str) -> String {
    format!(
        r#"{{ "schema": 1, "id": "{id}", "name": "{id}", "version": "1.2.3", "language": "{language}", "kind": "script", "entry": "mod.lua" }}"#
    )
}

/// Write a loose mod folder: `mod.json` and `mod.lua`.
fn write_mod(dir: &Path, id: &str, lua: &str) {
    let folder = dir.join(id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mod.json"), manifest(id, "lua")).unwrap();
    std::fs::write(folder.join("mod.lua"), lua).unwrap();
}

fn zip_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        writer
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// A package ZIP: `mod.json` and `mod.lua` at the top level.
fn package_zip(id: &str, language: &str, lua: &str) -> Vec<u8> {
    zip_bytes(&[
        ("mod.json", manifest(id, language).as_bytes()),
        ("mod.lua", lua.as_bytes()),
    ])
}

#[derive(Default)]
struct FakeHost {
    logs: RefCell<Vec<(LogLevel, String)>>,
    shows: RefCell<Vec<(u32, Picture, i32, i32)>>,
    hides: Cell<u32>,
    captures: RefCell<Vec<Vec<u8>>>,
    capabilities: u64,
    mutation: bool,
}

impl FakeHost {
    fn new() -> Self {
        Self {
            capabilities: abi::CAP_OVERLAY | abi::CAP_INPUT_CAPTURE | abi::CAP_DISPLAY_SIZE,
            ..Self::default()
        }
    }

    fn lines(&self) -> Vec<String> {
        self.logs
            .borrow()
            .iter()
            .map(|(_, line)| line.clone())
            .collect()
    }

    fn logged(&self, part: &str) -> bool {
        self.lines().iter().any(|line| line.contains(part))
    }

    fn count(&self, part: &str) -> usize {
        self.lines()
            .iter()
            .filter(|line| line.contains(part))
            .count()
    }
}

impl HostPort for FakeHost {
    fn log(&self, level: LogLevel, message: &str) {
        self.logs.borrow_mut().push((level, message.to_owned()));
    }
    fn about(&self) -> Option<HostAbout> {
        Some(HostAbout {
            name: "FakeRuntime".into(),
            version: "9.9".into(),
            capabilities: self.capabilities,
        })
    }
    fn has(&self, capability: u64) -> bool {
        self.capabilities & capability != 0
    }
    fn mutation_allowed(&self) -> bool {
        self.mutation
    }
    fn verified_natives(&self) -> usize {
        NATIVES.len()
    }
    fn display_size(&self) -> Option<(u32, u32)> {
        Some((1920, 1080))
    }
    fn show(&self, layer: u32, picture: &Picture, x: i32, y: i32) -> bool {
        self.shows.borrow_mut().push((layer, picture.clone(), x, y));
        true
    }
    fn hide(&self, layer: u32) {
        assert_eq!(layer, LAYER);
        self.hides.set(self.hides.get() + 1);
    }
    fn capture_input(&self, keys: &[u8]) {
        self.captures.borrow_mut().push(keys.to_vec());
    }
}

const PED: EntityRef = EntityRef::from_host_token(7);
const VEHICLE: EntityRef = EntityRef::from_host_token(8);

/// Answers every native with a fixed value of the catalogued result kind
/// and records what it was asked.
struct FakeGame {
    mutation: bool,
    unsupported: HashSet<Native>,
    calls: Vec<(Native, Vec<Value>)>,
    health: i32,
    in_vehicle: bool,
}

impl FakeGame {
    fn new(mutation: bool) -> Self {
        Self {
            mutation,
            unsupported: HashSet::new(),
            calls: Vec::new(),
            health: 150,
            in_vehicle: false,
        }
    }

    fn calls_to(&self, native: Native) -> Vec<&[Value]> {
        self.calls
            .iter()
            .filter(|(called, _)| *called == native)
            .map(|(_, arguments)| arguments.as_slice())
            .collect()
    }
}

fn sample(kind: ValueKind) -> Value {
    match kind {
        ValueKind::Unit => Value::Unit,
        ValueKind::Entity => Value::Entity(PED),
        ValueKind::Model => Value::Model(ModelHash(0x1234_5678)),
        ValueKind::PersistentCharacter => Value::PersistentCharacter(PersistentCharacterId(3)),
        ValueKind::Outfit => Value::Outfit(OutfitId(12)),
        ValueKind::WorldPosition => Value::WorldPosition(WorldPosition {
            x: 1.5,
            y: -2.5,
            z: 3.25,
        }),
        ValueKind::Vector => Value::Vector(Vector3::new(0.5, 0.25, -1.0)),
        ValueKind::Projection => Value::Projection(Some(ScreenPoint { x: 0.5, y: 0.75 })),
        ValueKind::Boolean => Value::Boolean(true),
        ValueKind::Float => Value::Float(90.5),
        ValueKind::Unsigned => Value::Unsigned(4_000_000_000),
        ValueKind::Int => Value::Int(-5),
        ValueKind::Hash => Value::Hash(0xDEAD_BEEF),
        ValueKind::Ground => Value::Ground(Some(GroundHit {
            z: 10.0,
            normal: Vector3::new(0.0, 0.0, 1.0),
        })),
    }
}

impl NativeBackend for FakeGame {
    fn supports(&self, native: Native) -> bool {
        !self.unsupported.contains(&native) && (!native.info().mutates || self.mutation)
    }

    fn invoke(&mut self, native: Native, arguments: &[Value]) -> Result<Value, NativeError> {
        self.calls.push((native, arguments.to_vec()));
        Ok(match (native, arguments) {
            (Native::GetEntityHealth, _) => Value::Int(self.health),
            (Native::GetEntityMaxHealth, _) => Value::Int(200),
            (Native::SetEntityHealth, [_, Value::Int(health)]) => {
                self.health = *health;
                Value::Unit
            }
            (Native::IsPedInAnyVehicle, _) => Value::Boolean(self.in_vehicle),
            (Native::GetVehiclePedIsUsing, _) => Value::Entity(VEHICLE),
            (Native::GetEntitySpeed, _) => Value::Float(10.0),
            (Native::GetGameTimer, _) => Value::Unsigned(1234),
            _ => sample(native.info().result),
        })
    }

    fn invoke_with_outputs(
        &mut self,
        native: Native,
        arguments: &[Value],
        outputs: &mut [Value],
    ) -> Result<Value, NativeError> {
        for (slot, &kind) in outputs.iter_mut().zip(native.info().outputs) {
            *slot = sample(kind);
        }
        self.invoke(native, arguments)
    }
}

/// Bytes shared between a test and the receipt writer.
#[derive(Clone, Default)]
struct Shared(Rc<RefCell<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// An engine over a temporary mods folder, with everything it touches.
struct Rig {
    dir: TempDir,
    engine: Engine,
    host: FakeHost,
    game: FakeGame,
    receipt: Shared,
    keys: Rc<RefCell<HashSet<u8>>>,
    sequence: u64,
    timer: u32,
}

impl Rig {
    fn new(label: &str) -> Self {
        Self::with(label, |_| {})
    }

    /// The folder is rescanned only when a test asks, and overlay uploads
    /// are not spaced out, so every step is deterministic.
    fn with(label: &str, adjust: impl FnOnce(&mut Config)) -> Self {
        let dir = TempDir::new(label);
        let receipt = Shared::default();
        let keys = Rc::new(RefCell::new(HashSet::new()));
        let mut config = Config::new(dir.path().to_owned());
        config.rescan = Duration::from_secs(3600);
        config.stats = Duration::from_secs(3600);
        config.overlay = Duration::ZERO;
        config.tick_budget.time = None;
        config.load_budget.time = None;
        let held = Rc::clone(&keys);
        config.keys = Rc::new(move |key| held.borrow().contains(&key));
        config.receipt = Some(Box::new(receipt.clone()));
        adjust(&mut config);
        Self {
            dir,
            engine: Engine::new(config),
            host: FakeHost::new(),
            game: FakeGame::new(false),
            receipt,
            keys,
            sequence: 0,
            timer: 0,
        }
    }

    fn mutation(mut self) -> Self {
        self.host.mutation = true;
        self.game.mutation = true;
        self
    }

    fn add(&self, id: &str, lua: &str) {
        write_mod(self.dir.path(), id, lua);
    }

    /// One frame, 33 game milliseconds after the last.
    fn tick(&mut self) {
        self.sequence += 1;
        self.timer += 33;
        let mut natives = NativeContext::new(&mut self.game);
        self.engine.tick(
            &mut natives,
            &self.host,
            Tick {
                game_timer: self.timer,
                sequence: self.sequence,
            },
        );
    }

    fn ticks(&mut self, count: usize) {
        for _ in 0..count {
            self.tick();
        }
    }

    fn rescan(&mut self) {
        self.engine.rescan(&self.host);
    }

    fn state(&self, id: &str) -> &'static str {
        self.engine
            .status()
            .into_iter()
            .find(|(name, ..)| name == id)
            .map_or("absent", |(_, state, ..)| state)
    }

    fn events(&self) -> Vec<Json> {
        String::from_utf8(self.receipt.0.borrow().clone())
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn events_named(&self, event: &str) -> Vec<Json> {
        self.events()
            .into_iter()
            .filter(|line| line["event"] == event)
            .collect()
    }

    fn press(&self, key: u8) {
        self.keys.borrow_mut().insert(key);
    }

    fn release(&self, key: u8) {
        self.keys.borrow_mut().remove(&key);
    }
}

// --- Discovery -----------------------------------------------------------

#[test]
fn finds_folders_package_zips_and_bundle_zips() {
    let mut rig = Rig::new("discovery");
    let log = |text: &str| format!("return function(vi) vi.log('{text}') end");
    rig.add("from-folder", &log("folder ran"));
    std::fs::write(
        rig.dir.path().join("packed.zip"),
        package_zip("from-package", "lua", &log("package ran")),
    )
    .unwrap();
    let profile = r#"{ "schema": 1, "enabled": [
        { "id": "from-bundle", "version": "1.2.3", "language": "lua" },
        { "id": "rusty", "version": "1.2.3", "language": "rust" } ] }"#;
    std::fs::write(
        rig.dir.path().join("zz-bundle.zip"),
        zip_bytes(&[
            ("profile.json", profile.as_bytes()),
            (
                "packages/from-bundle.zip",
                &package_zip("from-bundle", "lua", &log("bundle ran")),
            ),
            (
                "packages/rusty.zip",
                &package_zip("rusty", "rust", "not lua"),
            ),
        ]),
    )
    .unwrap();
    // Not mods: a folder without a manifest, a stray file, a broken ZIP,
    // a folder in another language and a second mod with a taken name.
    std::fs::create_dir_all(rig.dir.path().join("notes")).unwrap();
    std::fs::write(rig.dir.path().join("readme.txt"), "hello").unwrap();
    std::fs::write(rig.dir.path().join("broken.zip"), "not a zip").unwrap();
    let other = rig.dir.path().join("other-language");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("mod.json"), manifest("other-language", "rust")).unwrap();
    let twin = rig.dir.path().join("twin");
    std::fs::create_dir_all(&twin).unwrap();
    std::fs::write(twin.join("mod.json"), manifest("from-folder", "lua")).unwrap();
    std::fs::write(twin.join("mod.lua"), log("twin ran")).unwrap();

    rig.tick();
    let ids: Vec<String> = rig.engine.status().into_iter().map(|s| s.0).collect();
    assert_eq!(ids, ["from-folder", "from-package", "from-bundle"]);
    for line in [
        "from-folder: folder ran",
        "from-package: package ran",
        "from-bundle: bundle ran",
        "3 Lua mods from",
        "broken.zip: not loaded",
        "another mod is already called from-folder",
    ] {
        assert!(rig.host.logged(line), "{line}: {:?}", rig.host.lines());
    }
    assert!(!rig.host.logged("twin ran"));

    let loaded = rig.events_named("loaded");
    let kinds: Vec<_> = loaded
        .iter()
        .map(|line| {
            (
                line["mod"].as_str().unwrap(),
                line["kind"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("from-folder", "folder"),
            ("from-package", "zip"),
            ("from-bundle", "zip")
        ]
    );
    assert_eq!(loaded[0]["version"], "1.2.3");
    assert_eq!(rig.events_named("load_error").len(), 2);
}

#[test]
fn an_empty_or_missing_folder_is_reported_and_picked_up_later() {
    let mut rig = Rig::new("empty");
    rig.tick();
    assert!(rig.host.logged("no Lua mods in"));
    rig.add("late", "return function(vi) vi.log('late ran') end");
    rig.rescan();
    rig.tick();
    assert!(rig.host.logged("late: late ran"));
}

// --- Sandbox ---------------------------------------------------------------

#[test]
fn mods_are_sandboxed_and_separate() {
    let mut rig = Rig::new("sandbox");
    rig.add(
        "a",
        r#"
        for _, name in ipairs({ "io", "os", "package", "debug", "load", "loadfile",
            "dofile", "print", "collectgarbage", "coroutine", "xpcall" }) do
            assert(_G[name] == nil, name .. " is reachable")
        end
        assert(type(string.format) == "function" and type(math.floor) == "function")
        assert(type(table.concat) == "function" and type(utf8.char) == "function")
        assert(type(vec3) == "function" and type(json.encode) == "function")
        assert(type(msgpack.decode) == "function" and type(require) == "function")
        assert(vi.mod.id == "a" and vi.mod.version == "1.2.3")
        shared_between_mods = "set by a"
        return function(vi)
            vi.log("a sees " .. tostring(shared_between_mods))
        end
        "#,
    );
    rig.add(
        "b",
        r#"return function(vi) vi.log("b sees " .. tostring(shared_between_mods)) end"#,
    );
    rig.tick();
    assert!(
        rig.host.logged("a: a sees set by a"),
        "{:?}",
        rig.host.lines()
    );
    assert!(rig.host.logged("b: b sees nil"));
}

#[test]
fn a_mod_cannot_use_more_than_its_memory() {
    let mut rig = Rig::new("memory");
    rig.add(
        "hog",
        r#"local keep = {}
        return function(vi)
            for i = 1, 64 do keep[#keep + 1] = string.rep("x", 1024 * 1024) .. i end
        end"#,
    );
    rig.add("fine", "return function(vi) vi.log('fine') end");
    rig.ticks(6);
    assert_eq!(rig.state("hog"), "disabled");
    assert_eq!(rig.state("fine"), "running");
    assert!(rig.host.logged("hog: error:"));
}

// --- Budgets -----------------------------------------------------------------

#[test]
fn an_endless_loop_is_stopped_and_cannot_be_caught() {
    let mut rig = Rig::new("loop");
    rig.add("spinner", "return function(vi) while true do end end");
    // pcall around the loop, in a loop: still stopped.
    rig.add(
        "catcher",
        "return function(vi) while true do pcall(function() while true do end end) end end",
    );
    rig.add("fine", "return function(vi) vi.log('fine') end");
    rig.tick();
    assert!(
        rig.host
            .logged("spinner: error: Lua instruction budget exceeded")
    );
    assert!(
        rig.host
            .lines()
            .iter()
            .any(|line| line.starts_with("catcher: error:")
                && line.ends_with("Lua instruction budget exceeded")),
        "{:?}",
        rig.host.lines()
    );
    rig.ticks(4);
    assert_eq!(rig.state("spinner"), "disabled");
    assert_eq!(rig.state("catcher"), "disabled");
    assert_eq!(rig.state("fine"), "running");
    assert_eq!(rig.host.count("fine: fine"), 5);
}

#[test]
fn an_endless_loop_while_loading_fails_the_load() {
    let mut rig = Rig::new("load-loop");
    rig.add("stuck", "while true do end");
    rig.tick();
    assert_eq!(rig.state("stuck"), "failed");
    assert!(
        rig.host
            .logged("stuck: not loaded: Lua instruction budget exceeded")
    );
}

#[test]
fn the_time_budget_stops_a_slow_tick() {
    let mut rig = Rig::with("time", |config| {
        config.tick_budget = Budget {
            instructions: u64::MAX,
            time: Some(Duration::from_millis(5)),
        };
    });
    rig.add("slow", "return function(vi) while true do end end");
    rig.tick();
    assert!(
        rig.host.logged("slow: error: Lua time budget exceeded"),
        "{:?}",
        rig.host.lines()
    );
}

#[test]
fn native_calls_and_logs_are_budgeted_per_tick() {
    let mut rig = Rig::new("call-budget");
    rig.add(
        "chatty",
        "return function(vi) for i = 1, 20000 do vi.natives.GET_FRAME_TIME() end end",
    );
    rig.add(
        "logger",
        "return function(vi) for i = 1, 100 do vi.log('line') end end",
    );
    rig.tick();
    assert!(rig.host.logged("native call budget exceeded"));
    assert_eq!(
        rig.engine.native_calls("chatty"),
        u64::from(api::MAX_NATIVE_CALLS)
    );
    assert!(rig.host.logged("logger: error:"));
    assert!(rig.host.logged("log budget exceeded"));
    assert_eq!(rig.host.count("logger: line"), api::MAX_LOG_LINES);
}

// --- Errors ------------------------------------------------------------------

#[test]
fn a_mod_is_disabled_after_errors_in_a_row_and_others_keep_running() {
    let mut rig = Rig::new("disable");
    rig.add("bad", "return function(vi) error('boom') end");
    // Fails four ticks in five: never five in a row.
    rig.add(
        "flaky",
        "local n = 0 return function(vi) n = n + 1 if n % 5 ~= 0 then error('flake') end end",
    );
    rig.add(
        "good",
        "local n = 0 return function(vi) n = n + 1 vi.log('tick ' .. n) end",
    );
    rig.ticks(4);
    assert_eq!(rig.state("bad"), "running");
    rig.ticks(8);
    assert_eq!(rig.state("bad"), "disabled");
    assert_eq!(rig.state("flaky"), "running");
    assert_eq!(rig.state("good"), "running");
    assert!(rig.host.logged("good: tick 12"));
    // The error names the file and line, and the last line says what to do.
    assert!(
        rig.host.logged("bad: error: bad/mod.lua:1: boom"),
        "{:?}",
        rig.host.lines()
    );
    assert_eq!(rig.host.count("bad: error:"), 5);
    assert!(
        rig.host.logged(
            "bad: disabled after 5 errors in a row (last: bad/mod.lua:1: boom); fix the file"
        )
    );
    // A disabled mod no longer runs.
    let status = rig.engine.status();
    let bad = status.iter().find(|s| s.0 == "bad").unwrap();
    assert_eq!((bad.2, bad.3), (5, 5));

    let disabled = rig.events_named("disabled");
    assert_eq!(disabled.len(), 1);
    assert_eq!(disabled[0]["mod"], "bad");
    assert_eq!(disabled[0]["errors_in_a_row"], 5);
}

#[test]
fn a_noisy_mod_stops_filling_the_log() {
    let mut rig = Rig::new("noisy");
    rig.add(
        "flaky",
        "local n = 0 return function(vi) n = n + 1 if n % 2 == 0 then error('flake') end end",
    );
    rig.ticks(100);
    assert_eq!(rig.state("flaky"), "running");
    assert_eq!(rig.host.count("flaky: error:"), 20);
    assert!(
        rig.host
            .logged("flaky: further errors are counted but not logged")
    );
    assert_eq!(rig.engine.status()[0].3, 50);
}

#[test]
fn a_failed_native_call_reports_the_line_it_came_from() {
    let mut rig = Rig::new("native-error");
    rig.add(
        "caller",
        "return function(vi)\n  local ped = vi.player_ped()\n  vi.natives.GET_ENTITY_COORDS(ped, 1)\nend",
    );
    rig.tick();
    assert!(
        rig.host.logged(
            "caller: error: caller/mod.lua:3: GET_ENTITY_COORDS takes 1 argument, got 2; usage: GET_ENTITY_COORDS(entity) -> position"
        ),
        "{:?}",
        rig.host.lines()
    );
}

#[test]
fn a_file_that_does_not_load_is_reported() {
    let mut rig = Rig::new("syntax");
    rig.add("typo", "return function(vi) vi.log('x' end");
    rig.add("number", "return 5");
    rig.add("outside", "vi.natives.GET_GAME_TIMER()");
    rig.tick();
    assert_eq!(rig.state("typo"), "failed");
    assert!(
        rig.host
            .logged("typo: not loaded: syntax error: typo/mod.lua:1:"),
        "{:?}",
        rig.host.lines()
    );
    assert!(
        rig.host
            .logged("number: not loaded: the mod file must return a function or nothing")
    );
    assert!(
        rig.host.logged("GET_GAME_TIMER was called outside a tick"),
        "{:?}",
        rig.host.lines()
    );
    assert_eq!(rig.events_named("load_error").len(), 3);
}

// --- Natives -----------------------------------------------------------------

#[test]
fn every_value_kind_goes_in_and_comes_out() {
    let mut rig = Rig::new("marshal").mutation();
    rig.add(
        "m",
        r#"
        local n = vi.natives
        return function(vi)
            -- Entity out and in.
            local ped = n.PLAYER_PED_ID()
            assert(type(ped) == "userdata" and tostring(ped) == "entity#7", tostring(ped))
            assert(ped == vi.player_ped() and ped == vi.entity)
            -- Position (a vec3) out; position in; projection out.
            local position = n.GET_ENTITY_COORDS(ped)
            assert(position == vec3(1.5, -2.5, 3.25), tostring(position))
            local sx, sy = n.GET_SCREEN_COORD_FROM_WORLD_COORD(position)
            assert(sx == 0.5 and sy == 0.75)
            -- Vector out and in; vec3 arithmetic on results.
            local velocity = n.GET_ENTITY_VELOCITY(ped)
            assert(velocity == vec3(0.5, 0.25, -1.0))
            n.SET_ENTITY_COORDS(ped, position + vec3(8.5, 23, -33.25))
            -- Boolean, integer, float, each way.
            assert(n.DOES_ENTITY_EXIST(ped) == true)
            n.SET_ENTITY_INVINCIBLE(ped, true)
            n.SET_PED_CAN_RAGDOLL(ped, 0)
            assert(math.type(n.GET_ENTITY_HEALTH(ped)) == "integer")
            n.SET_ENTITY_HEALTH(ped, 175)
            n.SET_MAX_WANTED_LEVEL(3.0)
            assert(n.GET_ENTITY_HEADING(ped) == 90.5)
            n.SET_ENTITY_HEADING(ped, 45)
            -- Hashes: numbers, negative numbers as scripts print them, names.
            assert(n.GET_ENTITY_MODEL(ped) == 0x12345678)
            assert(n.GET_HASH_OF_THIS_SCRIPT_NAME() == 0xDEADBEEF)
            n.REQUEST_MODEL("adder")
            n.REQUEST_MODEL(-1)
            assert(n.IS_MODEL_VALID(0xB779A091) == true)
            -- Outfit, character, unsigned.
            assert(n._GET_PERSCHAR_OUTFIT(vi.joaat("jason")) == 12)
            n._SET_PERSCHAR_OUTFIT("jason", 9)
            assert(n._GET_PERSCHAR_INDEX_FROM_PED_INDEX(ped) == 3)
            assert(n._GET_PERSCHAR_PED_INDEX(3) == ped)
            assert(n.GET_GAME_TIMER() == 1234)
            -- Ground probe.
            local gz, normal = n.GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD(vec3(1, 2, 3))
            assert(gz == 10 and normal == vec3(0, 0, 1))
            -- Values written through pointers follow the result.
            local found, trailer = n.GET_VEHICLE_TRAILER_VEHICLE(ped)
            assert(found == true and trailer == ped)
            local low, high = n.GET_MODEL_DIMENSIONS("adder")
            assert(low == vec3(0.5, 0.25, -1.0) and high == low)
            -- A handle taken by reference is an ordinary argument.
            n.DELETE_PED(ped)
            -- String arguments are joaat hashes in this build: text is hashed.
            n.REQUEST_ANIM_DICT("Amb@Base")
            -- No entity is nil, both ways.
            n.SET_ENTITY_HEADING(nil, 1)
            vi.log("marshal ok")
        end
        "#,
    );
    rig.tick();
    assert!(rig.host.logged("m: marshal ok"), "{:?}", rig.host.lines());

    let game = &rig.game;
    let entity = Value::Entity(PED);
    assert_eq!(game.calls_to(Native::GetEntityCoords), [[entity]]);
    assert_eq!(
        game.calls_to(Native::GetScreenCoordFromWorldCoord),
        [[Value::WorldPosition(WorldPosition {
            x: 1.5,
            y: -2.5,
            z: 3.25
        })]]
    );
    assert_eq!(
        game.calls_to(Native::RequestAnimDict),
        [[Value::Hash(palmhook::joaat("amb@base"))]]
    );
    assert_eq!(
        game.calls_to(Native::SetEntityCoords),
        [[entity, Value::Vector(Vector3::new(10.0, 20.5, -30.0))]]
    );
    assert_eq!(
        game.calls_to(Native::SetEntityInvincible),
        [[entity, Value::Boolean(true)]]
    );
    assert_eq!(
        game.calls_to(Native::SetPedCanRagdoll),
        [[entity, Value::Boolean(false)]]
    );
    assert_eq!(
        game.calls_to(Native::SetEntityHealth),
        [[entity, Value::Int(175)]]
    );
    assert_eq!(game.calls_to(Native::SetMaxWantedLevel), [[Value::Int(3)]]);
    assert_eq!(
        game.calls_to(Native::SetEntityHeading),
        [
            [entity, Value::Float(45.0)],
            [Value::Entity(EntityRef::NONE), Value::Float(1.0)]
        ]
    );
    assert_eq!(
        game.calls_to(Native::RequestModel),
        [
            [Value::Model(ModelHash(joaat("adder")))],
            [Value::Model(ModelHash(u32::MAX))]
        ]
    );
    assert_eq!(
        game.calls_to(Native::GetPerscharOutfit),
        [[Value::Hash(joaat("jason"))]]
    );
    assert_eq!(
        game.calls_to(Native::SetPerscharOutfit),
        [[Value::Hash(joaat("jason")), Value::Outfit(OutfitId(9))]]
    );
    assert_eq!(
        game.calls_to(Native::GetPerscharPedIndex),
        [[Value::PersistentCharacter(PersistentCharacterId(3))]]
    );
    assert_eq!(
        game.calls_to(Native::GetGroundZAndNormalFor3dCoord),
        [[Value::Vector(Vector3::new(1.0, 2.0, 3.0))]]
    );
}

#[test]
fn nothing_found_comes_back_as_nil() {
    struct Nothing;
    impl NativeBackend for Nothing {
        fn supports(&self, _: Native) -> bool {
            true
        }
        fn invoke(&mut self, native: Native, _: &[Value]) -> Result<Value, NativeError> {
            Ok(match native.info().result {
                ValueKind::Entity => Value::Entity(EntityRef::NONE),
                ValueKind::Projection => Value::Projection(None),
                ValueKind::Ground => Value::Ground(None),
                kind => sample(kind),
            })
        }
    }
    let mut rig = Rig::new("nil");
    rig.add(
        "m",
        r#"return function(vi)
            assert(vi.player_ped() == nil and vi.natives.PLAYER_PED_ID() == nil and vi.entity == nil)
            local x, y = vi.natives.GET_SCREEN_COORD_FROM_WORLD_COORD(vec3(1, 2, 3))
            assert(x == nil and y == nil)
            assert(vi.natives.GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD(vec3(1, 2, 3)) == nil)
            vi.log("nil ok")
        end"#,
    );
    let mut game = Nothing;
    rig.engine.tick(
        &mut NativeContext::new(&mut game),
        &rig.host,
        Tick {
            game_timer: 1,
            sequence: 1,
        },
    );
    assert!(rig.host.logged("m: nil ok"), "{:?}", rig.host.lines());
}

/// A Lua expression for an argument of each kind.
fn lua_argument(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Entity => "ped",
        ValueKind::WorldPosition | ValueKind::Vector => "vec3(1.5, 2.5, 3.5)",
        ValueKind::Boolean => "true",
        ValueKind::Float => "0.5",
        ValueKind::Int => "-2",
        ValueKind::Model
        | ValueKind::Hash
        | ValueKind::Outfit
        | ValueKind::PersistentCharacter
        | ValueKind::Unsigned => "7",
        ValueKind::Unit | ValueKind::Projection | ValueKind::Ground => {
            panic!("{kind:?} is not an argument kind")
        }
    }
}

#[test]
fn every_catalogued_native_is_callable_by_name_and_by_hash() {
    // Names are unique, so vi.natives.<NAME> is unambiguous.
    let names: HashSet<&str> = NATIVES.iter().map(|native| native.info().name).collect();
    assert_eq!(names.len(), NATIVES.len());

    let mut script = String::from("return function(vi)\nlocal ped = vi.player_ped()\n");
    for native in NATIVES {
        let info = native.info();
        let arguments: Vec<&str> = info.arguments.iter().copied().map(lua_argument).collect();
        script.push_str(&format!(
            "vi.natives[\"{}\"]({})\n",
            info.name,
            arguments.join(", ")
        ));
    }
    script.push_str("vi.log('called everything')\nend\n");
    let mut by_hash = String::from("return function(vi)\nlocal ped = vi.player_ped()\n");
    for &(hash, native) in xbox_1_0_2_1::HASHES {
        let mut arguments = vec![format!("0x{hash:016X}")];
        arguments.extend(
            native
                .info()
                .arguments
                .iter()
                .map(|&kind| lua_argument(kind).to_owned()),
        );
        by_hash.push_str(&format!("vi.invoke({})\n", arguments.join(", ")));
    }
    by_hash.push_str("vi.log('invoked everything')\nend\n");

    let mut rig = Rig::with("catalog", |config| {
        config.tick_budget.instructions = 10_000_000;
    })
    .mutation();
    // The generated files are far larger than a mod may be on disk, so they
    // are split to stay under the size limit.
    assert!(script.len() < 128 * 1024 && by_hash.len() < 128 * 1024);
    rig.add("names", &script);
    rig.add("hashes", &by_hash);
    rig.tick();
    assert!(
        rig.host.logged("names: called everything"),
        "{:?}",
        rig.host.lines()
    );
    assert!(
        rig.host.logged("hashes: invoked everything"),
        "{:?}",
        rig.host.lines()
    );
    assert_eq!(rig.engine.native_calls("names"), NATIVES.len() as u64 + 1);
    assert_eq!(
        rig.engine.native_calls("hashes"),
        xbox_1_0_2_1::HASHES.len() as u64 + 1
    );
    // Each native was reached with the argument kinds the catalog lists.
    for native in NATIVES {
        let calls = rig.game.calls_to(*native);
        assert!(!calls.is_empty(), "{}", native.info().name);
        for call in calls {
            let kinds: Vec<ValueKind> = call.iter().map(|value| value.kind()).collect();
            assert_eq!(kinds, native.info().arguments, "{}", native.info().name);
        }
    }
}

#[test]
fn unknown_and_unsupported_natives_are_absent_or_raise() {
    let mut rig = Rig::new("absent");
    rig.game.unsupported.insert(Native::GetEntityHeading);
    rig.add(
        "m",
        r#"return function(vi)
            assert(vi.natives.NOT_A_NATIVE == nil and vi.not_a_native == nil)
            assert(vi.natives.GET_ENTITY_HEADING == nil and vi.get_entity_heading == nil)
            local ok, message = pcall(vi.invoke, "NOT_A_NATIVE")
            assert(not ok and message == "unknown native NOT_A_NATIVE", message)
            ok, message = pcall(vi.invoke, "GET_ENTITY_HEADING", vi.player_ped())
            assert(not ok and message:find("not available on this build", 1, true), message)
            ok, message = pcall(vi.invoke, 0x1234)
            assert(not ok and message:find("unknown native hash", 1, true), message)
            ok, message = pcall(vi.invoke, {})
            assert(not ok and message:find("needs a native name or hash", 1, true), message)

            -- The same native four ways.
            local ped = vi.player_ped()
            local x = vi.natives.GET_ENTITY_COORDS(ped)
            assert(vi.get_entity_coords(ped) == x and vi.invoke("GET_ENTITY_COORDS", ped) == x)
            assert(vi.invoke(0x6C660BB25792A0F9, ped) == x)
            assert(vi.invoke("0x6C660BB25792A0F9", ped) == x)
            -- A name with a leading underscore also answers without it.
            assert(vi.natives.GET_PERSCHAR_OUTFIT == vi.natives._GET_PERSCHAR_OUTFIT)
            assert(vi.get_perschar_outfit(vi.character) == 12)
            assert(vi.signature("SET_ENTITY_COORDS") == "SET_ENTITY_COORDS(entity, vector)")
            assert(vi.signature("GET_ENTITY_COORDS") == "GET_ENTITY_COORDS(entity) -> position")
            assert(vi.signature("GET_MODEL_DIMENSIONS") == "GET_MODEL_DIMENSIONS(hash) -> vector, vector")
            assert(vi.signature("GET_VEHICLE_TRAILER_VEHICLE") == "GET_VEHICLE_TRAILER_VEHICLE(entity) -> boolean, entity or nil")
            assert(vi.signature("DELETE_PED") == "DELETE_PED(entity)")
            assert(vi.signature("NOT_A_NATIVE") == nil)
            assert(vi.signature("IS_PED_BEING_ARRESTED") == "IS_PED_BEING_ARRESTED(entity) -> boolean -- hazard: always returns false")

            -- Wrong arguments name the argument and show the usage.
            ok, message = pcall(vi.natives.GET_ENTITY_COORDS, 42)
            assert(not ok and message:find("argument 1 must be an entity or nil, got integer", 1, true), message)
            ok, message = pcall(vi.natives.GET_SCREEN_COORD_FROM_WORLD_COORD, 1, 2, 3)
            assert(not ok and message:find("takes 1 argument, got 3", 1, true), message)
            ok, message = pcall(vi.natives.GET_SCREEN_COORD_FROM_WORLD_COORD, "here")
            assert(not ok and message:find("argument 1 must be a vec3 (make one with vec3(x, y, z)), got string", 1, true), message)
            ok, message = pcall(vi.natives.IS_MODEL_VALID, 1.5)
            assert(not ok and message:find("must be a model hash or name", 1, true), message)
            ok, message = pcall(vi.natives.GET_PED_IN_VEHICLE_SEAT, ped, 2 ^ 40)
            assert(not ok and message:find("argument 2 must be an integer", 1, true), message)
            ok, message = pcall(vi.natives.GET_ENTITY_COORDS, ped, 0 / 0)
            assert(not ok and message:find("takes 1 argument, got 2", 1, true), message)
            ok, message = pcall(vi.natives.GET_SCREEN_COORD_FROM_WORLD_COORD, vec3(1, 0 / 0, 3))
            assert(not ok and message:find("non-finite", 1, true), message)
            vi.log("absent ok")
        end"#,
    );
    rig.tick();
    assert!(rig.host.logged("m: absent ok"), "{:?}", rig.host.lines());
    // The refused calls never reached the game.
    assert!(rig.game.calls_to(Native::GetEntityHeading).is_empty());
    assert!(rig.game.calls_to(Native::IsModelValid).is_empty());
}

#[test]
fn state_changing_natives_need_the_mutation_setting() {
    let script = r#"return function(vi)
        local ped = vi.player_ped()
        local ok, message = pcall(vi.natives.SET_ENTITY_HEALTH, ped, 200)
        vi.log(string.format("mutation=%s ok=%s message=%s", tostring(vi.mutation), tostring(ok), tostring(message)))
        ok, message = pcall(vi.invoke, "SET_ENTITY_HEALTH", ped, 199)
        vi.log("invoke ok=" .. tostring(ok))
    end"#;

    let mut refused = Rig::new("mutation-off");
    refused.add("m", script);
    refused.tick();
    assert!(
        refused.host.logged(
            "mutation=false ok=false message=SET_ENTITY_HEALTH changes the game and changes are off; start the runtime with VI_COMPANION_MUTATION=1"
        ),
        "{:?}",
        refused.host.lines()
    );
    assert!(refused.host.logged("invoke ok=false"));
    assert!(refused.game.calls_to(Native::SetEntityHealth).is_empty());
    assert_eq!(refused.game.health, 150);

    let mut allowed = Rig::new("mutation-on").mutation();
    allowed.add("m", script);
    allowed.tick();
    assert!(allowed.host.logged("mutation=true ok=true"));
    assert!(allowed.host.logged("invoke ok=true"));
    assert_eq!(allowed.game.health, 199);
}

/// The real backend, over a wrapper caller that answers GET_GAME_TIMER.
struct TimerOnly;

impl WrapperInvoker for TimerOnly {
    fn call(
        &mut self,
        rva: u32,
        _args: &mut [u64; scarlett::ARG_CELLS],
        results: &mut [u64; scarlett::RESULT_CELLS],
    ) -> Result<(), NativeError> {
        if rva == scarlett::spec(Native::GetGameTimer).unwrap().rva {
            results[0] = 4321;
        }
        Ok(())
    }
}

#[test]
fn the_real_backend_refuses_changes_and_hides_unverified_natives() {
    let mut rig = Rig::new("scarlett");
    rig.add(
        "m",
        r#"return function(vi)
            assert(vi.natives.GET_GAME_TIMER() == 4321 and vi.get_game_timer() == 4321)
            -- Not verified in this process: absent.
            assert(vi.natives.GET_ENTITY_COORDS == nil and vi.player_ped() == nil)
            local ok, message = pcall(vi.natives.SET_ENTITY_HEALTH, nil, 100)
            assert(not ok and message:find("VI_COMPANION_MUTATION=1", 1, true), message)
            vi.log("backend ok")
        end"#,
    );
    let verified = vec![Native::GetGameTimer, Native::SetEntityHealth];
    let mut backend = ScarlettBackend::new(TimerOnly, verified, MutationPolicy::Deny);
    rig.engine.tick(
        &mut NativeContext::new(&mut backend),
        &rig.host,
        Tick {
            game_timer: 1,
            sequence: 1,
        },
    );
    assert!(rig.host.logged("m: backend ok"), "{:?}", rig.host.lines());
    assert_eq!(rig.events_named("start")[0]["callable_natives"], 1);
}

// --- Hot reload --------------------------------------------------------------

// --- Several files -----------------------------------------------------------

#[test]
fn require_loads_the_mods_own_files_once() {
    let mut rig = Rig::new("require");
    rig.add(
        "multi",
        r#"
        local util = require("lib.util")
        local again = require("lib.util")
        assert(util == again, "a module runs once")
        local config = require("config")
        assert(require("lib") == "lib/init.lua")
        local ok, message = pcall(require, "missing")
        assert(not ok and message:find("multi has no missing.lua or missing/init.lua", 1, true), message)
        ok, message = pcall(require, "../escape")
        assert(not ok and message:find("folder and file names joined by dots", 1, true), message)
        ok, message = pcall(require, "loop.a")
        assert(not ok and message:find("circular", 1, true), message)
        return function(vi)
            vi.log(util.greet(config.name) .. " " .. util.loads)
            util.explode()
        end
        "#,
    );
    let folder = rig.dir.path().join("multi");
    std::fs::create_dir_all(folder.join("lib")).unwrap();
    std::fs::create_dir_all(folder.join("loop")).unwrap();
    let write = |path: &str, text: &str| std::fs::write(folder.join(path), text).unwrap();
    write(
        "lib/util.lua",
        "local M = { loads = 0 }\nM.loads = M.loads + 1\nfunction M.greet(name) return 'hi ' .. name end\nfunction M.explode()\n  error('boom')\nend\nreturn M\n",
    );
    write("lib/init.lua", "return 'lib/init.lua'");
    write("config.lua", "return { name = 'there' }");
    write("loop/a.lua", "return require('loop.b')");
    write("loop/b.lua", "return require('loop.a')");
    rig.tick();
    assert!(
        rig.host.logged("multi: hi there 1"),
        "{:?}",
        rig.host.lines()
    );
    // An error in a module names that file and line.
    assert!(
        rig.host.logged("multi: error: multi/lib/util.lua:5: boom"),
        "{:?}",
        rig.host.lines()
    );

    // Editing a module reloads the mod.
    write("config.lua", "return { name = 'again, after an edit' }");
    rig.rescan();
    rig.tick();
    assert!(rig.host.logged("multi: files changed, reloading"));
    assert!(rig.host.logged("multi: hi again, after an edit 1"));
}

#[test]
fn require_works_inside_a_package_zip() {
    let mut rig = Rig::new("require-zip");
    let zip = zip_bytes(&[
        ("mod.json", manifest("zipped", "lua").as_bytes()),
        (
            "mod.lua",
            b"local m = require('parts.math') return function(vi) vi.log('sum ' .. m.add(2, 3)) end",
        ),
        (
            "parts/math.lua",
            b"return { add = function(a, b) return a + b end }",
        ),
    ]);
    std::fs::write(rig.dir.path().join("zipped.zip"), zip).unwrap();
    rig.tick();
    assert!(rig.host.logged("zipped: sum 5"), "{:?}", rig.host.lines());
}

#[test]
fn changed_files_are_reloaded() {
    let mut rig = Rig::new("reload");
    rig.add("m", "return function(vi) vi.log('version one') end");
    rig.add(
        "steady",
        "local n = 0 return function(vi) n = n + 1 vi.log('steady ' .. n) end",
    );
    rig.tick();
    assert!(rig.host.logged("m: version one"));

    // Nothing changed: nothing reloads, state is kept.
    rig.rescan();
    rig.tick();
    assert!(rig.host.logged("steady: steady 2"));
    assert!(!rig.host.logged("reloading"));

    // A new file body is picked up; the untouched mod keeps its state.
    rig.add("m", "return function(vi) vi.log('the second version') end");
    rig.rescan();
    rig.tick();
    assert!(rig.host.logged("m: files changed, reloading"));
    assert!(rig.host.logged("m: the second version"));
    assert!(rig.host.logged("steady: steady 3"));
    assert_eq!(rig.events_named("reloaded").len(), 1);

    // A half-saved file fails to load; the fixed file runs again.
    rig.add("m", "return function(vi) vi.log('broken'");
    rig.rescan();
    rig.tick();
    assert_eq!(rig.state("m"), "failed");
    rig.add("m", "return function(vi) vi.log('fixed at last') end");
    rig.rescan();
    rig.tick();
    assert_eq!(rig.state("m"), "running");
    assert!(rig.host.logged("m: fixed at last"));

    // A disabled mod comes back when its file changes.
    rig.add("m", "return function(vi) error('always') end");
    rig.rescan();
    rig.ticks(5);
    assert_eq!(rig.state("m"), "disabled");
    rig.add("m", "return function(vi) vi.log('back from disabled') end");
    rig.rescan();
    rig.tick();
    assert_eq!(rig.state("m"), "running");
    assert!(rig.host.logged("m: back from disabled"));

    // A removed mod stops; a new one starts.
    std::fs::remove_dir_all(rig.dir.path().join("m")).unwrap();
    rig.add("newcomer", "return function(vi) vi.log('newcomer ran') end");
    rig.rescan();
    rig.tick();
    assert_eq!(rig.state("m"), "absent");
    assert!(rig.host.logged("m: removed"));
    assert!(rig.host.logged("newcomer: newcomer ran"));
    assert_eq!(rig.events_named("removed").len(), 1);
}

#[test]
fn the_folder_is_polled_about_once_a_second() {
    let mut rig = Rig::with("poll", |config| config.rescan = Duration::from_millis(200));
    rig.add("m", "return function(vi) vi.log('before the change') end");
    rig.tick();
    rig.add(
        "m",
        "return function(vi) vi.log('after the change, reloaded') end",
    );
    // Inside the interval the folder is not read again.
    rig.tick();
    assert!(!rig.host.logged("after the change"));
    std::thread::sleep(Duration::from_millis(250));
    rig.tick();
    assert!(rig.host.logged("m: after the change, reloaded"));
}

#[test]
fn a_changed_zip_is_reloaded() {
    let mut rig = Rig::new("reload-zip");
    let path = rig.dir.path().join("m.zip");
    std::fs::write(
        &path,
        package_zip("m", "lua", "return function(vi) vi.log('zip one') end"),
    )
    .unwrap();
    rig.tick();
    assert!(rig.host.logged("m: zip one"));
    std::fs::write(
        &path,
        package_zip(
            "m",
            "lua",
            "return function(vi) vi.log('zip number two') end",
        ),
    )
    .unwrap();
    rig.rescan();
    rig.tick();
    assert!(rig.host.logged("m: zip number two"));
}

// --- Overlay -----------------------------------------------------------------

#[test]
fn text_is_composed_into_one_picture() {
    let items = [
        TextItem::new(100, 50, "AB", [255, 0, 0, 255]),
        TextItem::new(120, 90, "C\n", overlay::rgba(0x00FF0080)),
    ];
    let (picture, x, y) = overlay::compose(&items).unwrap();
    // The first line is two characters wide: 2 * 16 + 8 = 40; the second is
    // one (the newline is dropped): 16 + 8 = 24, starting 20 further right.
    assert_eq!((x, y), (100, 50));
    assert_eq!(
        (picture.width(), picture.height()),
        (44, 40 + overlay::LINE_HEIGHT as u32)
    );
    let pixel = |x: u32, y: u32| {
        let at = ((y * picture.width() + x) * 4) as usize;
        &picture.pixels()[at..at + 4]
    };
    // Backing behind the first line; nothing right of it or between lines.
    let backing = pixel(0, 0).to_vec();
    assert_eq!(backing[3], 200);
    assert_eq!(pixel(43, 0), [0, 0, 0, 0]);
    assert_eq!(pixel(0, 30), [0, 0, 0, 0]);
    // Red glyph pixels in the first line, half-transparent green in the second.
    let row = |from: u32, to: u32, colour: [u8; 4]| {
        (from..to).any(|y| (0..picture.width()).any(|x| pixel(x, y) == colour))
    };
    assert!(row(4, 20, [255, 0, 0, 255]));
    assert!(!row(4, 20, [0, 128, 0, 128]));
    assert!(row(44, 60, [0, 128, 0, 128]));
    assert!(overlay::compose(&[]).is_none());
    // Positions and lengths are bounded.
    let far = TextItem::new(-5, 99_999, &"x".repeat(1000), [0; 4]);
    assert_eq!(
        (far.x, far.y, far.text.len()),
        (0, overlay::MAX_POSITION, overlay::MAX_CHARS)
    );
}

#[test]
fn overlay_text_is_uploaded_only_when_it_changes() {
    let mut rig = Rig::new("overlay");
    rig.add(
        "a",
        r#"local n = 0
        return function(vi)
            n = n + 1
            if n <= 3 then assert(vi.draw_text(24, 24, "first") == true) end
            if n == 4 then vi.draw_text(24, 24, "second", 0xFF0000FF) end
        end"#,
    );
    rig.add(
        "b",
        r#"local n = 0
        return function(vi)
            n = n + 1
            if n <= 4 then vi.draw_text(24.6, 100, "from b") end
        end"#,
    );
    rig.ticks(3);
    // Three frames of the same text from two mods: one upload, one layer.
    {
        let shows = rig.host.shows.borrow();
        assert_eq!(shows.len(), 1);
        let (layer, picture, x, y) = &shows[0];
        assert_eq!((*layer, *x, *y), (LAYER, 24, 24));
        // "from b" is six characters: 6 * 16 + 8 = 104 wide; the lines span
        // 24 to 100 + 24.
        assert_eq!((picture.width(), picture.height()), (104, 100));
        let expected = overlay::compose(&[
            TextItem::new(24, 24, "first", [255; 4]),
            TextItem::new(24, 100, "from b", [255; 4]),
        ])
        .unwrap();
        assert_eq!(*picture, expected.0);
    }
    rig.tick();
    assert_eq!(rig.host.shows.borrow().len(), 2);
    assert_eq!(rig.host.hides.get(), 0);
    // Nothing drawn any more: the layer is hidden once.
    rig.ticks(3);
    assert_eq!(rig.host.shows.borrow().len(), 2);
    assert_eq!(rig.host.hides.get(), 1);
}

#[test]
fn overlay_uploads_are_spaced_out() {
    let mut rig = Rig::with("overlay-pace", |config| {
        config.overlay = Duration::from_secs(3600);
    });
    rig.add(
        "counter",
        "local n = 0 return function(vi) n = n + 1 vi.draw_text(0, 0, 'frame ' .. n) end",
    );
    rig.ticks(10);
    assert_eq!(rig.host.shows.borrow().len(), 1);
}

#[test]
fn without_the_overlay_capability_nothing_is_drawn() {
    let mut rig = Rig::new("no-overlay");
    rig.host.capabilities = 0;
    rig.add(
        "m",
        r#"return function(vi)
            local caps = vi.host.capabilities
            assert(not caps.overlay and not caps.input_capture and not caps.display_size)
            assert(vi.draw_text(0, 0, "unseen") == false)
            assert(vi.capture_keys(vi.keys.F6) == false)
            vi.log("no overlay ok")
        end"#,
    );
    rig.tick();
    assert!(
        rig.host.logged("m: no overlay ok"),
        "{:?}",
        rig.host.lines()
    );
    assert!(rig.host.shows.borrow().is_empty());
    assert!(rig.host.captures.borrow().is_empty());
}

#[test]
fn a_tick_that_fails_draws_nothing_and_text_is_budgeted() {
    let mut rig = Rig::new("overlay-error");
    rig.add(
        "m",
        "return function(vi) vi.draw_text(0, 0, 'half done') error('late') end",
    );
    rig.add(
        "many",
        "return function(vi) for i = 1, 65 do vi.draw_text(0, i, 'x') end end",
    );
    rig.tick();
    assert!(rig.host.shows.borrow().is_empty());
    assert!(rig.host.logged("draw_text budget exceeded (64 per tick)"));
}

// --- Keys, timers, host ---------------------------------------------------------

#[test]
fn keys_are_read_as_held_and_as_presses() {
    let mut rig = Rig::new("keys");
    rig.add(
        "m",
        r#"return function(vi)
            assert(vi.keys.F6 == 0x75 and vi.keys.A == 0x41 and vi.keys["1"] == 0x31)
            assert(vi.keys.ENTER == 0x0D and vi.keys.NUMPAD5 == 0x65 and vi.keys.F12 == 0x7B)
            local pressed = vi.key_pressed(vi.keys.F6)
            -- The same answer however often it is asked in a tick.
            assert(pressed == vi.key_pressed(vi.keys.F6))
            vi.log(string.format("down=%s pressed=%s", tostring(vi.key_down(vi.keys.F6)), tostring(pressed)))
            assert(not pcall(vi.key_down, 0) and not pcall(vi.key_down, 255) and not pcall(vi.key_down, "F6"))
        end"#,
    );
    rig.tick();
    rig.press(0x75);
    rig.ticks(2);
    rig.release(0x75);
    rig.tick();
    rig.press(0x75);
    rig.tick();
    let lines: Vec<String> = rig
        .host
        .lines()
        .into_iter()
        .filter(|line| line.contains("down="))
        .collect();
    assert_eq!(
        lines,
        [
            "m: down=false pressed=false",
            "m: down=true pressed=true",
            "m: down=true pressed=false",
            "m: down=false pressed=false",
            "m: down=true pressed=true",
        ]
    );
}

#[test]
fn a_key_held_before_the_mod_first_asks_is_not_a_press() {
    let mut rig = Rig::new("held");
    rig.press(0x75);
    rig.add(
        "m",
        "return function(vi) vi.log('pressed=' .. tostring(vi.key_pressed(0x75))) end",
    );
    rig.ticks(2);
    assert_eq!(rig.host.count("pressed=false"), 2);
}

#[test]
fn captured_keys_follow_what_mods_ask_for_each_tick() {
    let mut rig = Rig::new("capture");
    rig.add(
        "a",
        "local n = 0 return function(vi) n = n + 1 if n <= 2 then assert(vi.capture_keys(0x75, 0x26)) end end",
    );
    rig.add(
        "b",
        "local n = 0 return function(vi) n = n + 1 if n == 2 then vi.capture_keys(0x41) end end",
    );
    rig.ticks(5);
    // Told only when the set changes, and released when nobody asks.
    assert_eq!(
        *rig.host.captures.borrow(),
        [vec![0x26, 0x75], vec![0x26, 0x41, 0x75], vec![]]
    );
}

#[test]
fn timers_run_on_game_time() {
    let mut rig = Rig::new("timers");
    // Registered while loading, with no tick function at all.
    rig.add(
        "top",
        "local n = 0 vi.every(100, function(vi) n = n + 1 vi.log('fired ' .. n .. ' at ' .. vi.game_timer()) end)",
    );
    // Registered in a tick, then cancelled from inside its own callback.
    rig.add(
        "once",
        r#"local timer
        return function(vi)
            if not timer then
                timer = vi.every(0, function(vi) vi.log("once only") vi.cancel(timer) end)
            end
        end"#,
    );
    rig.add(
        "bad",
        "return function(vi) vi.log(tostring(pcall(vi.every, 'soon', print))) end",
    );
    // 33 ms a tick: the first tick starts the clock at 33; 100 ms later is
    // tick 5 (165), then tick 9 (297).
    rig.ticks(9);
    let fired: Vec<String> = rig
        .host
        .lines()
        .into_iter()
        .filter(|line| line.starts_with("top: fired"))
        .collect();
    assert_eq!(fired, ["top: fired 1 at 165", "top: fired 2 at 297"]);
    assert_eq!(rig.host.count("once: once only"), 1);
    assert!(rig.host.logged("bad: false"));
    assert_eq!(rig.state("top"), "running");
}

#[test]
fn the_host_and_display_are_described() {
    let mut rig = Rig::new("host").mutation();
    rig.add(
        "m",
        r#"return function(vi)
            local host = vi.host
            assert(host.name == "FakeRuntime" and host.version == "9.9")
            assert(host.capability_bits == 7 and host.capabilities.overlay and host.capabilities.input_capture)
            assert(host.verified_natives > 1000)
            assert(vi.mutation == true and type(vi.version) == "string")
            local width, height = vi.display_size()
            assert(width == 1920 and height == 1080)
            assert(vi.joaat("adder") == 0xB779A091 and vi.joaat("ADDER") == vi.joaat("adder"))
            assert(vi.game_timer() == 33)
            vi.log("host ok")
        end"#,
    );
    rig.tick();
    assert!(rig.host.logged("m: host ok"), "{:?}", rig.host.lines());
}

// --- Receipt -----------------------------------------------------------------

#[test]
fn the_receipt_records_loads_errors_and_counts() {
    let mut rig = Rig::new("receipt");
    rig.add(
        "good",
        "return function(vi) vi.natives.GET_GAME_TIMER() vi.natives.GET_FRAME_TIME() vi.log('line') end",
    );
    rig.add(
        "bad",
        "return function(vi) vi.player_ped() error('boom') end",
    );
    rig.add("typo", "return function(");
    rig.ticks(7);
    rig.engine.shutdown(&rig.host);
    assert!(rig.host.logged("stopped"));

    let events = rig.events();
    let start = &events[0];
    assert_eq!(start["event"], "start");
    assert_eq!(start["host"]["name"], "FakeRuntime");
    assert_eq!(start["mutation"], false);
    assert_eq!(start["catalog_natives"], NATIVES.len());
    assert_eq!(start["budget"]["errors_before_disable"], 5);
    assert!(
        start["dir"]
            .as_str()
            .unwrap()
            .contains("palmhook-lua-test-")
    );
    assert!(events.iter().all(|line| line["ms"].is_u64()));

    let loaded: Vec<_> = rig
        .events_named("loaded")
        .iter()
        .map(|line| line["mod"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(loaded, ["bad", "good"]);
    let load_errors = rig.events_named("load_error");
    assert_eq!(load_errors.len(), 1);
    assert_eq!(load_errors[0]["mod"], "typo");

    let errors = rig.events_named("error");
    assert_eq!(errors.len(), 5);
    assert_eq!(errors[0]["error"], "bad/mod.lua:1: boom");
    assert_eq!(errors[4]["in_a_row"], 5);
    assert_eq!(errors[4]["tick"], 5);
    assert_eq!(rig.events_named("disabled").len(), 1);

    let logs = rig.events_named("log");
    assert_eq!(logs.len(), 7);
    assert_eq!(
        (&logs[2]["mod"], &logs[2]["text"], &logs[2]["tick"]),
        (&Json::from("good"), &Json::from("line"), &Json::from(3))
    );

    let last = events.last().unwrap();
    assert_eq!(last["event"], "shutdown");
    assert_eq!(last["tick"], 7);
    let stats = |id: &str| {
        last["mods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["mod"] == id)
            .unwrap()
            .clone()
    };
    let good = stats("good");
    assert_eq!(
        (
            &good["state"],
            &good["ticks"],
            &good["native_calls"],
            &good["errors"],
            &good["logs"]
        ),
        (
            &Json::from("running"),
            &Json::from(7),
            &Json::from(14),
            &Json::from(0),
            &Json::from(7)
        )
    );
    let bad = stats("bad");
    assert_eq!(
        (
            &bad["state"],
            &bad["ticks"],
            &bad["native_calls"],
            &bad["errors"]
        ),
        (
            &Json::from("disabled"),
            &Json::from(5),
            &Json::from(5),
            &Json::from(5)
        )
    );
    assert_eq!(bad["reason"], "bad/mod.lua:1: boom");
    assert_eq!(stats("typo")["state"], "failed");
}

#[test]
fn counts_are_written_at_intervals() {
    let mut rig = Rig::with("stats", |config| config.stats = Duration::ZERO);
    rig.add("m", "return function(vi) end");
    rig.ticks(3);
    let stats = rig.events_named("stats");
    assert_eq!(stats.len(), 3);
    assert_eq!(stats[2]["mods"][0]["ticks"], 3);
}

// --- The examples ------------------------------------------------------------

#[test]
fn the_lua_template_saves_a_spot_and_shows_the_distance() {
    let mut rig = Rig::new("template");
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/lua-mod/my-lua-mod");
    let to = rig.dir.path().join("my-lua-mod");
    std::fs::create_dir_all(to.join("lib")).unwrap();
    for name in ["mod.json", "mod.lua", "lib/distance.lua"] {
        std::fs::copy(from.join(name), to.join(name)).unwrap();
    }
    const F5: u8 = 0x74;
    rig.tick();
    assert_eq!(rig.state("my-lua-mod"), "running");
    rig.press(F5);
    rig.tick();
    rig.release(F5);
    rig.tick();
    assert!(
        rig.host
            .logged(r#"my-lua-mod: saved vec3(1.5, -2.5, 3.25) as {"x":1.5,"y":-2.5,"z":3.25}"#),
        "{:?}",
        rig.host.lines()
    );
    // The distance line goes to the overlay.
    assert!(!rig.host.shows.borrow().is_empty());
}

/// Copy an example folder from the repository into the rig.
fn add_example(rig: &Rig, folder: &str, id: &str) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(folder);
    let to = rig.dir.path().join(id);
    std::fs::create_dir_all(&to).unwrap();
    for name in ["mod.json", "mod.lua"] {
        std::fs::copy(from.join(name), to.join(name)).unwrap();
    }
}

#[test]
fn hello_logs_the_position_every_second_and_draws_it() {
    let mut rig = Rig::new("hello");
    add_example(&rig, "lua/hello", "hello");
    // 33 ms a tick: a little over three seconds.
    rig.ticks(100);
    assert_eq!(rig.state("hello"), "running");
    assert_eq!(rig.host.count("hello: X 1.5  Y -2.5  Z 3."), 3);
    let shows = rig.host.shows.borrow();
    assert_eq!(shows.len(), 2);
    assert_eq!((shows[1].2, shows[1].3), (24, 24));
}

#[test]
fn heal_key_heals_on_f6_only_with_mutation() {
    let mut refused = Rig::new("heal-off");
    add_example(&refused, "lua/heal-key", "heal-key");
    refused.tick();
    refused.press(0x75);
    refused.ticks(3);
    assert_eq!(
        refused
            .host
            .count("heal-key: Healing needs VI_COMPANION_MUTATION=1"),
        1
    );
    assert_eq!(refused.game.health, 150);
    assert_eq!(refused.state("heal-key"), "running");

    let mut allowed = Rig::new("heal-on").mutation();
    add_example(&allowed, "lua/heal-key", "heal-key");
    allowed.tick();
    allowed.press(0x75);
    allowed.ticks(3);
    assert_eq!(allowed.host.count("heal-key: Healed to 200"), 1);
    assert_eq!(allowed.game.health, 200);
    assert_eq!(allowed.host.shows.borrow().len(), 1);
}

#[test]
fn speedometer_shows_speed_only_in_a_vehicle() {
    let mut rig = Rig::new("speedometer");
    add_example(&rig, "lua/speedometer", "speedometer");
    rig.ticks(10);
    assert!(rig.host.shows.borrow().is_empty());
    rig.game.in_vehicle = true;
    rig.ticks(10);
    assert_eq!(rig.state("speedometer"), "running");
    {
        let shows = rig.host.shows.borrow();
        assert_eq!(shows.len(), 1);
        // 10 m/s is 36 km/h, drawn near the bottom right of 1920 x 1080.
        let expected = overlay::compose(&[TextItem::new(
            1700,
            1000,
            " 36 km/h",
            overlay::rgba(0xFFE060FF),
        )])
        .unwrap();
        assert_eq!(
            (&shows[0].1, shows[0].2, shows[0].3),
            (&expected.0, 1700, 1000)
        );
    }
    assert_eq!(
        rig.game.calls_to(Native::GetEntitySpeed)[0],
        [Value::Entity(VEHICLE)]
    );
    rig.game.in_vehicle = false;
    rig.ticks(10);
    assert_eq!(rig.host.hides.get(), 1);
}

const PROBE_FILES: [&str; 4] = ["mod.json", "mod.lua", "plan.lua", "state.lua"];

#[test]
fn native_probe_announces_each_call_a_tick_ahead_and_skips_hazards() {
    let mut rig = Rig::new("probe").mutation();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lua/native-probe");
    let to = rig.dir.path().join("native-probe");
    std::fs::create_dir_all(&to).unwrap();
    for name in PROBE_FILES {
        std::fs::copy(from.join(name), to.join(name)).unwrap();
    }
    let announced = |rig: &Rig| rig.host.logged("probe: calling GET_ENTITY_HEADING(player)");
    let (mut most, mut ticks) = (0, 0);
    while !rig.host.logged("probe: done") && ticks < 3000 {
        let calls = rig.game.calls.len();
        let was_announced = announced(&rig);
        rig.tick();
        ticks += 1;
        most = most.max(rig.game.calls.len() - calls);
        if announced(&rig) && !was_announced {
            // Logged this tick, called on the next one.
            assert!(rig.game.calls_to(Native::GetEntityHeading).is_empty());
            rig.tick();
            assert_eq!(rig.game.calls_to(Native::GetEntityHeading).len(), 1);
        }
    }
    assert!(rig.host.logged("probe: done ok="), "{:?}", rig.host.lines());
    assert_eq!(rig.state("native-probe"), "running");
    // The player lookup and one probe call per tick at most.
    assert!(most <= 2, "{most} calls in one tick");
    assert!(rig.host.logged("probe: GET_ENTITY_HEADING -> "));
    // The crash on the hazard list is recorded, never called.
    assert!(rig.game.calls_to(Native::GetClosestVehicle).is_empty());
    // Nothing changes the game but the probe's own item sets.
    for (native, _) in &rig.game.calls {
        assert!(
            !native.info().mutates
                || matches!(native, Native::CreateItemset | Native::DestroyItemset),
            "{native:?}"
        );
    }
    assert_eq!(rig.game.calls_to(Native::DestroyItemset).len(), 2);
}

#[test]
fn native_probe_state_resumes_past_a_crash() {
    let mut rig = Rig::new("probe-state");
    rig.add(
        "probe-state",
        r#"
        local state = require("state")
        -- The last run ended while GET_X was running.
        local saved = state.encode_state(10, 3, "GET_X", "player")
        local next_step, results, crashed, done = state.resume(saved, json.encode({ A = { ok = true } }), 10)
        assert(next_step == 3 and crashed == "GET_X" and not done)
        assert(results.A.ok and state.crashed(results, "GET_X") and results.GET_X.args == "player")
        assert(not state.crashed(results, "A"))
        -- A save from another plan starts over; a clean stop has no crash.
        assert(state.resume(saved, nil, 11) == 1)
        local _, _, none = state.resume(state.encode_state(10, 4), "{}", 10)
        assert(none == nil)
        local _, _, _, finished = state.resume(state.encode_state(10, 11, nil, nil, true), "{}", 10)
        assert(finished)
        assert(state.resume(nil, nil, 10) == 1)
        vi.log("STATE OK")
        return function() end
        "#,
    );
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lua/native-probe");
    std::fs::copy(
        from.join("state.lua"),
        rig.dir.path().join("probe-state/state.lua"),
    )
    .unwrap();
    rig.tick();
    assert!(rig.host.logged("STATE OK"), "{:?}", rig.host.lines());
}

fn selftest_lines(rig: &Rig) -> Vec<String> {
    rig.host
        .lines()
        .into_iter()
        .filter_map(|line| line.strip_prefix("selftest: ").map(str::to_owned))
        .filter(|line| line.starts_with("SELFTEST "))
        .collect()
}

#[test]
fn selftest_passes_every_check_against_the_stand_in() {
    for mutation in [false, true] {
        let mut rig = Rig::new("selftest");
        if mutation {
            rig = rig.mutation();
        }
        add_example(&rig, "lua/selftest", "selftest");
        rig.ticks(3);
        let lines = selftest_lines(&rig);
        assert_eq!(lines.last().unwrap(), "SELFTEST DONE 23/23", "{lines:#?}");
        assert_eq!(lines.len(), 24);
        assert!(lines.iter().all(|line| line.starts_with("SELFTEST ")));
        assert!(lines.iter().any(|line| {
            line.starts_with(&format!(
                "SELFTEST PASS host - FakeRuntime 9.9, {} natives verified, changes",
                NATIVES.len()
            ))
        }));
        let health_writes = rig.game.calls_to(Native::SetEntityHealth).len();
        assert_eq!(health_writes, usize::from(mutation));
        assert_eq!(rig.game.health, 150);
        assert_eq!(rig.state("selftest"), "running");
        // The check's text, then the summary beside it.
        assert_eq!(rig.host.shows.borrow().len(), 2);
    }
}

#[test]
fn selftest_waits_for_the_player_and_reports_missing_natives() {
    // No player yet: it waits and says so every five seconds.
    struct NoPlayer(FakeGame);
    impl NativeBackend for NoPlayer {
        fn supports(&self, native: Native) -> bool {
            self.0.supports(native)
        }
        fn invoke(&mut self, native: Native, arguments: &[Value]) -> Result<Value, NativeError> {
            match native {
                Native::PlayerPedId => Ok(Value::Entity(EntityRef::NONE)),
                _ => self.0.invoke(native, arguments),
            }
        }
    }
    let mut rig = Rig::new("selftest-wait");
    add_example(&rig, "lua/selftest", "selftest");
    let mut game = NoPlayer(FakeGame::new(false));
    for sequence in 1..=200_u64 {
        rig.engine.tick(
            &mut NativeContext::new(&mut game),
            &rig.host,
            Tick {
                game_timer: sequence as u32 * 33,
                sequence,
            },
        );
    }
    let lines = selftest_lines(&rig);
    assert_eq!(lines, ["SELFTEST WAITING for the player ped"; 2]);

    // A build where one wrapper did not verify: that check fails, with the
    // reason, and the rest still run.
    let mut rig = Rig::new("selftest-missing");
    rig.game.unsupported.insert(Native::GetEntityVelocity);
    add_example(&rig, "lua/selftest", "selftest");
    rig.tick();
    let lines = selftest_lines(&rig);
    assert!(lines.contains(
        &"SELFTEST FAIL vector result (GET_ENTITY_VELOCITY) - GET_ENTITY_VELOCITY is not available on this build"
            .to_owned()
    ));
    assert_eq!(lines.last().unwrap(), "SELFTEST DONE 22/23");

    // The Xbox profile lists the projection signature but has no callable layout.
    let mut rig = Rig::new("selftest-projection-unavailable");
    rig.game
        .unsupported
        .insert(Native::GetScreenCoordFromWorldCoord);
    add_example(&rig, "lua/selftest", "selftest");
    rig.tick();
    let lines = selftest_lines(&rig);
    assert!(lines.iter().any(|line| {
        line.starts_with("SELFTEST PASS unavailable projection is refused")
            && line.contains("not available on this build")
    }));
    assert_eq!(lines.last().unwrap(), "SELFTEST DONE 23/23");

    // No natives at all: it does not wait for a player it cannot ask for.
    let mut rig = Rig::new("selftest-none");
    rig.game.unsupported = NATIVES.iter().copied().collect();
    add_example(&rig, "lua/selftest", "selftest");
    rig.tick();
    let lines = selftest_lines(&rig);
    assert!(lines.last().unwrap().starts_with("SELFTEST DONE "));
    assert!(lines.contains(&"SELFTEST PASS joaat - 0xB779A091".to_owned()));
    assert_eq!(rig.state("selftest"), "running");
}

#[test]
fn inspector_menu_runs_in_game_with_keys_and_overlay() {
    const F7: u8 = 0x76;
    const DOWN: u8 = 0x28;
    const ENTER: u8 = 0x0D;
    let mut rig = Rig::new("inspector");
    add_example(&rig, "inspector-menu", "inspector-menu");
    let tap = |rig: &mut Rig, key: u8| {
        rig.press(key);
        rig.tick();
        rig.release(key);
        rig.tick();
    };
    let menu = |rig: &Rig, lines: &[&str], selected: usize| {
        let items: Vec<TextItem> = lines
            .iter()
            .enumerate()
            .map(|(row, line)| {
                let colour = if row == selected + 1 {
                    [255, 220, 96, 255]
                } else {
                    [255; 4]
                };
                TextItem::new(40, 220 + row as i32 * overlay::LINE_HEIGHT, line, colour)
            })
            .collect();
        let expected = overlay::compose(&items).unwrap().0;
        let shows = rig.host.shows.borrow();
        assert!(shows.last().unwrap().1 == expected, "menu is not {lines:?}");
    };

    // It starts open, on the first page.
    rig.tick();
    menu(&rig, &["[ Inspector ]", "> Entity  >", "  Session  >"], 0);
    // While a menu is up its keys are kept from the game.
    rig.tick();
    assert_eq!(
        *rig.host.captures.borrow().last().unwrap(),
        [0x08, ENTER, 0x26, DOWN]
    );

    // Enter opens the Entity page, read from the game.
    tap(&mut rig, ENTER);
    menu(
        &rig,
        &[
            "[ Entity ]",
            "> Model   0x12345678",
            "  Heading   90.5",
            "  Position   1.50 / -2.50 / 3.25",
            "  Screen point   0.500 / 0.750",
            "  Back",
        ],
        0,
    );
    tap(&mut rig, DOWN);
    menu(
        &rig,
        &[
            "[ Entity ]",
            "  Model   0x12345678",
            "> Heading   90.5",
            "  Position   1.50 / -2.50 / 3.25",
            "  Screen point   0.500 / 0.750",
            "  Back",
        ],
        1,
    );

    // The menu key closes it: the layer is hidden and the keys released.
    tap(&mut rig, F7);
    assert_eq!(rig.host.hides.get(), 1);
    assert!(rig.host.captures.borrow().last().unwrap().is_empty());
    // Closed, it ignores the other keys; the menu key opens it again.
    let uploads = rig.host.shows.borrow().len();
    tap(&mut rig, DOWN);
    assert_eq!(rig.host.shows.borrow().len(), uploads);
    tap(&mut rig, F7);
    assert_eq!(rig.host.shows.borrow().len(), uploads + 1);
    assert_eq!(rig.state("inspector-menu"), "running");
}

// --- Through the companion ABI -------------------------------------------------

mod abi_host {
    //! A host record like the runtime's, as in the SDK's own
    //! `companion_export` test. The image is too small for any wrapper, so
    //! no native verifies.

    use std::sync::Mutex;

    use palmhook::companion::abi;

    pub static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
    /// (layer, width, height, x, y) per submit; width 0 for a hide.
    type OverlaySubmission = (u32, u32, u32, i32, i32);
    pub static SUBMITS: Mutex<Vec<OverlaySubmission>> = Mutex::new(Vec::new());

    unsafe extern "C" fn call_wrapper(_rva: u32, _args: *mut u64, _results: *mut u64) -> i32 {
        -1
    }
    unsafe extern "C" fn log(_level: u32, text: *const u8, len: usize) {
        let text = unsafe { std::slice::from_raw_parts(text, len) };
        LOG.lock()
            .unwrap()
            .push(String::from_utf8_lossy(text).into_owned());
    }
    #[allow(clippy::too_many_arguments)]
    unsafe extern "C" fn overlay_submit(
        _owner: u32,
        layer: u32,
        pixels: *const u8,
        width: u32,
        height: u32,
        stride: u32,
        x: i32,
        y: i32,
    ) -> i32 {
        if pixels.is_null() {
            SUBMITS.lock().unwrap().push((layer, 0, 0, 0, 0));
        } else {
            assert_eq!(stride, width * 4);
            SUBMITS.lock().unwrap().push((layer, width, height, x, y));
        }
        0
    }
    unsafe extern "C" fn display_size(width: *mut u32, height: *mut u32) -> i32 {
        unsafe {
            *width = 1280;
            *height = 720;
        }
        0
    }
    unsafe extern "C" fn input_capture(_owner: u32, _keys: *const u64, _pad: u32) -> i32 {
        0
    }

    pub fn record() -> &'static abi::HostV3 {
        const NAME: &str = "FakeRuntime";
        const VERSION: &str = "0.0.1";
        let mut build = [0; 32];
        for (i, byte) in build.iter_mut().enumerate() {
            let hex = &palmhook::scarlett::XBOX_1_0_2_1_BLAKE3[i * 2..i * 2 + 2];
            *byte = u8::from_str_radix(hex, 16).unwrap();
        }
        Box::leak(Box::new(abi::HostV3 {
            v2: abi::HostV2 {
                size: std::mem::size_of::<abi::HostV3>() as u32,
                version: 3,
                image_base: 0x1000,
                image_size: 0x10,
                build_blake3: build,
                call_wrapper,
                log,
                owner: 7,
                reserved: 0,
                overlay_submit,
                display_size,
                input_capture,
            },
            host_name: NAME.as_ptr(),
            host_name_len: NAME.len(),
            host_version: VERSION.as_ptr(),
            host_version_len: VERSION.len(),
            capabilities: abi::CAP_OVERLAY | abi::CAP_DISPLAY_SIZE,
        }))
    }
}

type InitV3 = unsafe extern "C" fn(*const abi::HostV3) -> *const abi::CompanionV1;

fn companion_under_test() -> InitV3 {
    #[cfg(windows)]
    if let Some(path) = std::env::var_os("PALMHOOK_TEST_RELEASE_DLL") {
        use std::os::windows::ffi::OsStrExt;

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn LoadLibraryW(path: *const u16) -> *mut std::ffi::c_void;
            fn GetProcAddress(module: *mut std::ffi::c_void, symbol: *const u8) -> Option<InitV3>;
        }

        let full_path = Path::new(&path).canonicalize().unwrap();
        let wide: Vec<_> = full_path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the UTF-16 path is terminated. The DLL stays loaded for the test process.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        assert!(
            !module.is_null(),
            "{full_path:?}: {}",
            std::io::Error::last_os_error()
        );
        // SAFETY: this symbol has the documented Palmhook companion signature.
        return unsafe { GetProcAddress(module, c"vi_companion_init_v3".as_ptr().cast()) }
            .expect("the release DLL must export vi_companion_init_v3");
    }

    crate::vi_companion_init_v3
}

#[test]
fn the_exported_companion_loads_and_runs_lua_mods() {
    let dir = TempDir::new("abi");
    let mods = dir.path().join("lua mods");
    std::fs::create_dir_all(&mods).unwrap();
    write_mod(
        &mods,
        "probe",
        r#"local ticks = 0
        return function(vi)
            ticks = ticks + 1
            if ticks == 1 then vi.invoke("NOT_A_NATIVE") end
            local ok, detail = pcall(function()
                local invoked, message = pcall(vi.invoke, "NOT_A_NATIVE")
                assert(not invoked and message == "unknown native NOT_A_NATIVE", message)
                error("caught Lua error", 0)
            end)
            assert(not ok and detail == "caught Lua error", detail)
            local width, height = vi.display_size()
            vi.log(string.format("%s %s on %s %s, %dx%d, ped=%s, natives=%s, capture=%s",
                vi.mod.id, tostring(vi.mutation), vi.host.name, vi.host.version, width, height,
                tostring(vi.player_ped()), tostring(vi.natives.PLAYER_PED_ID),
                tostring(vi.host.capabilities.input_capture)))
            vi.draw_text(10, 20, "hi")
        end"#,
    );
    let receipt = dir.path().join("receipt.jsonl");
    // SAFETY: this is the only test that reads or writes the environment;
    // the others build their `Config` directly.
    unsafe {
        std::env::set_var("PALMHOOK_LUA_DIR", &mods);
        std::env::set_var("PALMHOOK_LUA_LOG", &receipt);
        std::env::remove_var("VI_COMPANION_MUTATION");
    }

    // SAFETY: a host record that lives for the process, as the ABI asks.
    let api = unsafe { companion_under_test()(abi_host::record()) };
    assert!(!api.is_null());
    let api = unsafe { &*api };
    assert_eq!(api.version, 3);
    for sequence in 1..=4 {
        let tick = abi::TickV1 {
            size: 24,
            game_timer: sequence as u32 * 33,
            sequence,
            thread_id: 1,
            reserved: 0,
        };
        unsafe { (api.tick)(&tick) };
    }
    unsafe { (api.shutdown)() };

    let log = abi_host::LOG.lock().unwrap().clone();
    let has = |part: &str| log.iter().any(|line| line.contains(part));
    assert!(has("palmhook-lua: hosted by FakeRuntime 0.0.1"), "{log:#?}");
    assert!(has("palmhook-lua: 1 Lua mod from"), "{log:#?}");
    assert!(has("0 natives callable"));
    assert!(has("palmhook-lua: probe: loaded 1.2.3 from probe"));
    // Nothing verified in the empty image: natives are absent, not broken.
    assert_eq!(
        log.iter()
            .filter(|line| line.as_str()
                == "palmhook-lua: probe: probe false on FakeRuntime 0.0.1, 1280x720, ped=nil, natives=nil, capture=false")
            .count(),
        3,
        "{log:#?}"
    );
    assert!(has("unknown native NOT_A_NATIVE"), "{log:#?}");
    assert!(has("palmhook-lua: stopped"));

    // One upload for three identical frames after the failed tick, then the
    // helper hides all four layers at shutdown.
    let submits = abi_host::SUBMITS.lock().unwrap().clone();
    assert_eq!(submits[0], (LAYER, 2 * 16 + 8, 24, 10, 20));
    assert_eq!(submits.len(), 5);
    assert!(submits[1..].iter().all(|submit| submit.1 == 0));

    let text = std::fs::read_to_string(&receipt).unwrap();
    let events: Vec<Json> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events[0]["event"], "start");
    assert_eq!(events[0]["callable_natives"], 0);
    assert_eq!(events[1]["event"], "loaded");
    let last = events.last().unwrap();
    assert_eq!(last["event"], "shutdown");
    assert_eq!(last["mods"][0]["ticks"], 4);
    assert_eq!(last["mods"][0]["errors"], 1);
    assert_eq!(last["mods"][0]["state"], "running");
}
