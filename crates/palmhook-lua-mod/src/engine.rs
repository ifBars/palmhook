//! Finds Lua mods, keeps one sandboxed state per mod, runs them each tick
//! and reports what happened. It talks to the runtime through [`HostPort`]
//! and to the game through the tick's [`NativeContext`], so tests can drive
//! it without either.

use std::{
    cell::RefCell,
    collections::BTreeSet,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};

use lua_host::{
    LuaSource, MenuInput, ModBundle, read_folder,
    sandbox::{self, Budget},
};
use mlua::{ChunkMode, Function, Lua, MultiValue, Table, Value};
use palmhook::{
    NATIVES, NativeContext,
    companion::{Host, HostAbout, LogLevel, Picture, Tick, abi, keys},
};
use serde_json::json;

use crate::{
    api::{self, HostInfo, Shared},
    overlay::{self, Item, UiFonts},
    pad::{self, Reading, Tracker},
    receipt::Receipt,
};

/// The overlay layer the Lua host draws on (of this DLL's four).
pub(crate) const LAYER: u32 = 0;
/// Errors logged per mod before the log goes quiet about that mod.
const MAX_LOGGED_ERRORS: u64 = 20;
/// The display size assumed until the runtime reports one.
const DEFAULT_DISPLAY: (u32, u32) = (1920, 1080);

const VK_BACK: u8 = 0x08;
const VK_RETURN: u8 = 0x0D;
const VK_UP: u8 = 0x26;
const VK_DOWN: u8 = 0x28;

/// What the engine needs from the runtime. [`Host`] implements it in game.
pub(crate) trait HostPort {
    fn log(&self, level: LogLevel, message: &str);
    fn about(&self) -> Option<HostAbout>;
    fn has(&self, capability: u64) -> bool;
    fn mutation_allowed(&self) -> bool;
    fn verified_natives(&self) -> usize;
    fn display_size(&self) -> Option<(u32, u32)>;
    fn show(&self, layer: u32, picture: &Picture, x: i32, y: i32) -> bool;
    fn hide(&self, layer: u32);
    /// Keep these keys and XInput buttons from the title until changed.
    fn capture_input(&self, keys: &[u8], pad_buttons: u16);
}

impl HostPort for Host {
    fn log(&self, level: LogLevel, message: &str) {
        Host::log(self, level, message);
    }
    fn about(&self) -> Option<HostAbout> {
        Host::about(self).cloned()
    }
    fn has(&self, capability: u64) -> bool {
        Host::has(self, capability)
    }
    fn mutation_allowed(&self) -> bool {
        Host::mutation_allowed(self)
    }
    fn verified_natives(&self) -> usize {
        Host::verified_natives(self)
    }
    fn display_size(&self) -> Option<(u32, u32)> {
        Host::display_size(self)
    }
    fn show(&self, layer: u32, picture: &Picture, x: i32, y: i32) -> bool {
        Host::show(self, layer, picture, x, y)
    }
    fn hide(&self, layer: u32) {
        Host::hide(self, layer);
    }
    fn capture_input(&self, keys: &[u8], pad_buttons: u16) {
        Host::capture_input(self, keys, pad_buttons);
    }
}

pub(crate) struct Config {
    /// The folder holding the Lua mods.
    pub dir: PathBuf,
    /// What one mod may spend per tick, and when its file is loaded.
    pub tick_budget: Budget,
    pub load_budget: Budget,
    /// Errors in a row before a mod is disabled.
    pub max_errors: u32,
    /// How often the folder is checked for changed files.
    pub rescan: Duration,
    /// How often the per-mod counts go to the receipt.
    pub stats: Duration,
    /// Least time between two overlay uploads.
    pub overlay: Duration,
    /// The key that sends `toggle` to `vi.menu_input`.
    pub menu_key: u8,
    /// The pad buttons that, held together, send `toggle`; 0 for none.
    pub menu_pad: u32,
    pub keys: Rc<dyn Fn(u8) -> bool>,
    /// Reads the pads, once a tick.
    pub pad: Box<dyn FnMut() -> Reading>,
    pub receipt: Option<Box<dyn Write>>,
    /// The folder the TrueType fonts are read from; `None`: the mod menu's
    /// (`VI_MOD_MENU_FONTS`, else the Windows font folder).
    pub fonts: Option<PathBuf>,
}

impl Config {
    /// Defaults for a mods folder, before the environment is read.
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            tick_budget: Budget {
                instructions: 1_000_000,
                time: Some(Duration::from_millis(20)),
            },
            load_budget: Budget {
                instructions: 5_000_000,
                time: Some(Duration::from_millis(200)),
            },
            max_errors: 5,
            rescan: Duration::from_secs(1),
            stats: Duration::from_secs(5),
            overlay: Duration::from_millis(100),
            menu_key: keys::F7,
            menu_pad: pad::DEFAULT_MENU_COMBO,
            keys: Rc::new(keys::is_down),
            pad: {
                let mut reader = pad::Reader::default();
                Box::new(move || reader.read())
            },
            receipt: None,
            fonts: None,
        }
    }

    /// `PALMHOOK_LUA_DIR` or `VI_LUA_DIR` names the mods folder, else it is
    /// `lua` beside this DLL. `PALMHOOK_LUA_LOG` names the receipt file.
    /// `PALMHOOK_LUA_BUDGET_MS` (1 to 1000) changes the per-tick budget,
    /// `PALMHOOK_LUA_MENU_KEY` (a virtual-key code) the menu key and
    /// `PALMHOOK_LUA_MENU_PAD` (button names joined by `+`, a bit mask, or
    /// `off`) the menu's pad combination.
    pub(crate) fn from_env(beside: Option<PathBuf>) -> Self {
        let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        let dir = var("PALMHOOK_LUA_DIR")
            .or_else(|| var("VI_LUA_DIR"))
            .map(PathBuf::from)
            .or_else(|| beside.map(|folder| folder.join("lua")))
            .unwrap_or_else(|| PathBuf::from("mods").join("lua"));
        let mut config = Self::new(dir);
        let number = |name: &str| -> Option<u64> { var(name)?.to_str()?.trim().parse().ok() };
        if let Some(ms) = number("PALMHOOK_LUA_BUDGET_MS").filter(|ms| (1..=1000).contains(ms)) {
            config.tick_budget = Budget {
                instructions: ms * 50_000,
                time: Some(Duration::from_millis(ms)),
            };
        }
        if let Some(key) = number("PALMHOOK_LUA_MENU_KEY").filter(|key| (1..=254).contains(key)) {
            config.menu_key = key as u8;
        }
        if let Some(combo) = var("PALMHOOK_LUA_MENU_PAD") {
            let combo = combo.to_string_lossy();
            if combo.trim().eq_ignore_ascii_case("off") {
                config.menu_pad = 0;
            } else if let Some(bits) = pad::parse(&combo) {
                config.menu_pad = bits;
            }
        }
        if let Some(path) = var("PALMHOOK_LUA_LOG") {
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path);
            config.receipt = file.ok().map(|file| Box::new(file) as Box<dyn Write>);
        }
        config
    }
}

/// A loaded mod's Lua side.
struct Script {
    /// Declared before `lua` so the handles go first.
    vi: Table,
    main: Option<Function>,
    timers: Function,
    lua: Lua,
}

enum State {
    Running(Script),
    /// The file did not load; a changed file is tried again.
    Failed(String),
    /// Too many errors in a row; a changed file is tried again.
    Disabled(String),
}

impl State {
    fn name(&self) -> &'static str {
        match self {
            Self::Running(_) => "running",
            Self::Failed(_) => "failed",
            Self::Disabled(_) => "disabled",
        }
    }
}

struct LoadedMod {
    shared: Rc<Shared>,
    state: State,
    ticks: u64,
    errors: u64,
    consecutive: u32,
    logs: u64,
    had_menu: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Folder,
    Zip,
}

type Stamp = Vec<Option<(SystemTime, u64)>>;

/// A folder or ZIP in the mods folder and the mods that came out of it.
struct Source {
    path: PathBuf,
    kind: Kind,
    /// The files whose change reloads this source.
    watched: Vec<PathBuf>,
    stamp: Stamp,
    mods: Vec<LoadedMod>,
}

fn stamp(files: &[PathBuf]) -> Stamp {
    files
        .iter()
        .map(|file| {
            let meta = std::fs::metadata(file).ok()?;
            Some((meta.modified().ok()?, meta.len()))
        })
        .collect()
}

/// Mod folders (they hold a `mod.json`) and ZIPs directly in `dir`, by name.
fn scan(dir: &Path) -> Vec<(PathBuf, Kind)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                path.join("mod.json")
                    .is_file()
                    .then_some((path, Kind::Folder))
            } else {
                path.extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
                    .then_some((path, Kind::Zip))
            }
        })
        .collect();
    found.sort_by_key(|(path, _)| path.to_string_lossy().to_lowercase());
    found
}

/// An error in one line, with the Lua line a failed native call came from.
fn describe(error: &mlua::Error) -> String {
    let brief = sandbox::brief(error);
    let mlua::Error::CallbackError { traceback, .. } = error else {
        return brief;
    };
    // Script errors already start with `file:line:`.
    if brief.contains(".lua:") {
        return brief;
    }
    let place = traceback.lines().map(str::trim).find_map(|line| {
        let (place, _) = line.split_once(": in ")?;
        (!place.starts_with("[C]")).then_some(place)
    });
    match place {
        Some(place) => format!("{place}: {brief}"),
        None => brief,
    }
}

#[derive(Default)]
struct OverlayState {
    shown: Vec<Item>,
    display: (u32, u32),
    visible: bool,
    last: Option<Instant>,
}

pub(crate) struct Engine {
    config: Config,
    receipt: Receipt,
    host: HostInfo,
    supported: Rc<[bool]>,
    started: bool,
    sources: Vec<Source>,
    last_scan: Instant,
    last_stats: Instant,
    overlay: OverlayState,
    fonts: Rc<RefCell<UiFonts>>,
    captured: (BTreeSet<u8>, u16),
    pad: Tracker,
    /// Menu inputs held on the last tick: toggle, back, select, up, down.
    menu_keys: [bool; 5],
    sequence: u64,
}

impl Engine {
    pub(crate) fn new(mut config: Config) -> Self {
        let receipt = Receipt::new(config.receipt.take());
        let fonts = Rc::new(RefCell::new(UiFonts::new(config.fonts.clone())));
        Self {
            config,
            receipt,
            host: HostInfo::default(),
            supported: Rc::from(Vec::new()),
            started: false,
            sources: Vec::new(),
            last_scan: Instant::now(),
            last_stats: Instant::now(),
            overlay: OverlayState::default(),
            fonts,
            captured: (BTreeSet::new(), 0),
            pad: Tracker::default(),
            menu_keys: [false; 5],
            sequence: 0,
        }
    }

    fn mods(&self) -> impl Iterator<Item = &LoadedMod> {
        self.sources.iter().flat_map(|source| &source.mods)
    }

    /// The first tick: learn what the host and the build offer, then load.
    fn start(&mut self, game: &NativeContext<'_>, host: &dyn HostPort) {
        self.started = true;
        let about = host.about();
        self.host = HostInfo {
            name: about
                .as_ref()
                .map_or_else(|| "unknown".to_owned(), |about| about.name.clone()),
            version: about
                .as_ref()
                .map(|about| about.version.clone())
                .unwrap_or_default(),
            capabilities: about.as_ref().map_or(0, |about| about.capabilities),
            overlay: host.has(abi::CAP_OVERLAY),
            input_capture: host.has(abi::CAP_INPUT_CAPTURE),
            display_size: host.has(abi::CAP_DISPLAY_SIZE),
            mutation: host.mutation_allowed(),
            verified: host.verified_natives(),
        };
        self.supported = NATIVES
            .iter()
            .map(|&native| game.supports(native))
            .collect();
        let callable = self.supported.iter().filter(|&&yes| yes).count();
        self.receipt.event(
            "start",
            json!({
                "version": env!("CARGO_PKG_VERSION"),
                "dir": self.config.dir.display().to_string(),
                "host": {
                    "name": self.host.name,
                    "version": self.host.version,
                    "capabilities": self.host.capabilities,
                },
                "mutation": self.host.mutation,
                "verified_natives": self.host.verified,
                "callable_natives": callable,
                "menu": { "key": self.config.menu_key, "pad": self.config.menu_pad },
                "catalog_natives": NATIVES.len(),
                "budget": {
                    "instructions": self.config.tick_budget.instructions,
                    "ms": self.config.tick_budget.time.map(|time| time.as_millis() as u64),
                    "errors_before_disable": self.config.max_errors,
                },
            }),
        );
        self.rescan(host);
        let ids: Vec<&str> = self.mods().map(|m| m.shared.id.as_str()).collect();
        let dir = self.config.dir.display();
        if ids.is_empty() {
            host.log(
                LogLevel::Info,
                &format!(
                    "no Lua mods in {dir}; put a folder with a mod.json and a .lua file there"
                ),
            );
        } else {
            host.log(
                LogLevel::Info,
                &format!(
                    "{} Lua mod{} from {dir}: {}; {callable} natives callable",
                    ids.len(),
                    if ids.len() == 1 { "" } else { "s" },
                    ids.join(", ")
                ),
            );
        }
    }

    /// Bring the loaded mods in line with the folder: load new sources,
    /// reload changed ones and drop removed ones.
    pub(crate) fn rescan(&mut self, host: &dyn HostPort) {
        self.last_scan = Instant::now();
        let found = scan(&self.config.dir);
        let mut kept = Vec::with_capacity(found.len());
        let mut old = std::mem::take(&mut self.sources);
        for (path, kind) in found {
            let existing = old.iter().position(|source| source.path == path);
            let existing = existing.map(|at| old.remove(at));
            if let Some(source) = existing {
                if source.kind == kind && stamp(&source.watched) == source.stamp {
                    kept.push(source);
                    continue;
                }
                for gone in &source.mods {
                    host.log(
                        LogLevel::Info,
                        &format!("{}: files changed, reloading", gone.shared.id),
                    );
                    self.receipt
                        .event("reloaded", json!({ "mod": gone.shared.id }));
                }
            }
            // The mods kept so far, and those still waiting in `old`, own
            // their names.
            let taken: BTreeSet<String> = kept
                .iter()
                .chain(old.iter())
                .flat_map(|source: &Source| &source.mods)
                .map(|m| m.shared.id.clone())
                .collect();
            kept.push(self.load_source(path, kind, &taken, host));
        }
        for source in old {
            for gone in &source.mods {
                host.log(LogLevel::Info, &format!("{}: removed", gone.shared.id));
                self.receipt
                    .event("removed", json!({ "mod": gone.shared.id }));
            }
        }
        self.sources = kept;
    }

    fn load_source(
        &mut self,
        path: PathBuf,
        kind: Kind,
        taken: &BTreeSet<String>,
        host: &dyn HostPort,
    ) -> Source {
        let mut watched = vec![match kind {
            Kind::Folder => path.join("mod.json"),
            Kind::Zip => path.clone(),
        }];
        let read: Result<Vec<LuaSource>, String> = match kind {
            Kind::Folder => read_folder(&path)
                .map(|found| {
                    found
                        .map(|found| {
                            watched.extend(found.files);
                            found.script
                        })
                        .into_iter()
                        .collect()
                })
                .map_err(|error| error.to_string()),
            Kind::Zip => std::fs::File::open(&path)
                .map_err(|error| format!("Cannot read {}: {error}", path.display()))
                .and_then(|file| ModBundle::read_any(file).map_err(|error| error.to_string()))
                .map(ModBundle::into_scripts),
        };
        // Stamp after reading: a save that lands in between reloads again.
        let stamp = stamp(&watched);
        let label = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let source_kind = match kind {
            Kind::Folder => "folder",
            Kind::Zip => "zip",
        };
        let mut mods = Vec::new();
        match read {
            Err(error) => {
                host.log(LogLevel::Error, &format!("{label}: not loaded: {error}"));
                self.receipt
                    .event("load_error", json!({ "source": label, "error": error }));
            }
            Ok(scripts) => {
                let mut taken = taken.clone();
                for script in scripts {
                    if !taken.insert(script.id.clone()) {
                        let error = format!(
                            "{label}: not loaded: another mod is already called {}",
                            script.id
                        );
                        host.log(LogLevel::Error, &error);
                        self.receipt.event(
                            "load_error",
                            json!({ "source": label, "mod": script.id, "error": error }),
                        );
                        continue;
                    }
                    mods.push(self.load_mod(script, &label, source_kind, host));
                }
            }
        }
        Source {
            path,
            kind,
            watched,
            stamp,
            mods,
        }
    }

    fn load_mod(
        &mut self,
        script: LuaSource,
        label: &str,
        source_kind: &str,
        host: &dyn HostPort,
    ) -> LoadedMod {
        let shared = Rc::new(
            Shared::new(
                script.id.clone(),
                script.version.clone(),
                self.host.clone(),
                Rc::clone(&self.supported),
                Rc::clone(&self.config.keys),
                Rc::clone(&self.fonts),
            )
            .with_data(crate::storage::data_dir(&self.config.dir, &script.id)),
        );
        let loaded = (|| -> mlua::Result<Script> {
            let lua = sandbox::new_lua()?;
            sandbox::install_require(&lua, &script)?;
            let (vi, timers) = api::install(&lua, &shared)?;
            let main = sandbox::run_bounded(&lua, self.config.load_budget, || {
                lua.load(&script.source)
                    .set_name(sandbox::chunk_name(&script.id, &script.entry))
                    .set_mode(ChunkMode::Text)
                    .eval::<Value>()
            })?;
            let main = match main {
                Value::Function(main) => Some(main),
                Value::Nil => None,
                other => {
                    return Err(mlua::Error::runtime(format!(
                        "the mod file must return a function or nothing; got {}",
                        other.type_name()
                    )));
                }
            };
            Ok(Script {
                vi,
                main,
                timers,
                lua,
            })
        })();
        let mut loaded_mod = LoadedMod {
            shared,
            state: State::Failed(String::new()),
            ticks: 0,
            errors: 0,
            consecutive: 0,
            logs: 0,
            had_menu: false,
        };
        // Lines the file logged while loading.
        self.flush_logs(&mut loaded_mod, host);
        match loaded {
            Ok(script_state) => {
                loaded_mod.state = State::Running(script_state);
                host.log(
                    LogLevel::Info,
                    &format!("{}: loaded {} from {label}", script.id, script.version),
                );
                self.receipt.event(
                    "loaded",
                    json!({
                        "mod": script.id,
                        "version": script.version,
                        "source": label,
                        "kind": source_kind,
                    }),
                );
            }
            Err(error) => {
                let error = describe(&error);
                host.log(
                    LogLevel::Error,
                    &format!("{}: not loaded: {error}", script.id),
                );
                self.receipt.event(
                    "load_error",
                    json!({ "source": label, "mod": script.id, "error": error }),
                );
                loaded_mod.errors = 1;
                loaded_mod.state = State::Failed(error);
            }
        }
        loaded_mod
    }

    fn flush_logs(&mut self, loaded: &mut LoadedMod, host: &dyn HostPort) {
        for line in loaded.shared.logs.borrow_mut().drain(..) {
            loaded.logs += 1;
            host.log(LogLevel::Info, &format!("{}: {line}", loaded.shared.id));
            self.receipt.event(
                "log",
                json!({ "mod": loaded.shared.id, "tick": self.sequence, "text": line }),
            );
        }
    }

    /// At most one menu event per tick, from key or pad presses. The
    /// toggle comes first, so a button that completes the pad combination
    /// is not also navigation; an input already held when a menu opens is
    /// not a press.
    fn menu_input(&mut self, menu_open: bool, pad: pad::Frame) -> Option<MenuInput> {
        let inputs = [
            (
                self.config.menu_key,
                self.config.menu_pad,
                MenuInput::Toggle,
                true,
            ),
            (VK_BACK, pad::B, MenuInput::Back, menu_open),
            (VK_RETURN, pad::A, MenuInput::Select, menu_open),
            (VK_UP, pad::UP, MenuInput::Up, menu_open),
            (VK_DOWN, pad::DOWN, MenuInput::Down, menu_open),
        ];
        let mut input = None;
        for (slot, (key, buttons, event, read)) in inputs.into_iter().enumerate() {
            let down = (self.config.keys)(key) || pad.down(buttons);
            if read && down && !self.menu_keys[slot] && input.is_none() {
                input = Some(event);
            }
            self.menu_keys[slot] = down;
        }
        input
    }

    /// One game frame.
    pub(crate) fn tick(&mut self, game: &mut NativeContext<'_>, host: &dyn HostPort, tick: Tick) {
        self.sequence = tick.sequence;
        if !self.started {
            self.start(game, host);
        } else if self.last_scan.elapsed() >= self.config.rescan {
            self.rescan(host);
        }

        let reading = (self.config.pad)();
        let pad = self.pad.update(reading, &*self.config.keys);
        let menu_open = self.mods().any(|loaded| loaded.had_menu);
        let input = self.menu_input(menu_open, pad);
        let display = host.display_size();
        let mut items = Vec::new();
        let mut capture = BTreeSet::new();
        let mut capture_pad = 0_u16;
        if menu_open {
            capture.extend([VK_BACK, VK_RETURN, VK_UP, VK_DOWN]);
            capture_pad = pad::MENU as u16;
        }

        let mut sources = std::mem::take(&mut self.sources);
        for loaded in sources.iter_mut().flat_map(|source| &mut source.mods) {
            let State::Running(script) = &loaded.state else {
                continue;
            };
            let shared = Rc::clone(&loaded.shared);
            shared.begin_tick(tick.game_timer, display, pad);
            shared.deadline.set(
                self.config
                    .tick_budget
                    .time
                    .map(|time| Instant::now() + time),
            );
            let event = input.filter(|&event| event == MenuInput::Toggle || loaded.had_menu);
            let result = run(script, &shared, game, self.config.tick_budget, event);
            shared.deadline.set(None);
            loaded.ticks += 1;
            self.flush_logs(loaded, host);
            match result {
                Ok(()) => {
                    loaded.consecutive = 0;
                    items.append(&mut shared.draws.borrow_mut());
                    capture.append(&mut shared.capture.borrow_mut());
                    capture_pad |= shared.capture_pad.get();
                    loaded.had_menu = shared.menu.borrow_mut().take().is_some();
                }
                Err(error) => {
                    loaded.had_menu = false;
                    self.failed(loaded, &describe(&error), host);
                }
            }
        }
        self.sources = sources;

        self.draw(items, display.unwrap_or(DEFAULT_DISPLAY), host);
        if let Some(error) = self.fonts.borrow_mut().unreported_error() {
            host.log(
                LogLevel::Error,
                &format!("fonts not loaded ({error}); labels use the 8x8 bitmap font"),
            );
            self.receipt.event("fonts", json!({ "error": error }));
        }
        let capture = (capture, capture_pad);
        if capture != self.captured && self.host.input_capture {
            host.capture_input(&capture.0.iter().copied().collect::<Vec<_>>(), capture.1);
            self.captured = capture;
        }
        if self.last_stats.elapsed() >= self.config.stats {
            self.write_stats("stats");
        }
    }

    fn failed(&mut self, loaded: &mut LoadedMod, error: &str, host: &dyn HostPort) {
        let id = &loaded.shared.id;
        loaded.errors += 1;
        loaded.consecutive += 1;
        if loaded.errors <= MAX_LOGGED_ERRORS {
            host.log(LogLevel::Error, &format!("{id}: error: {error}"));
            if loaded.errors == MAX_LOGGED_ERRORS {
                host.log(
                    LogLevel::Error,
                    &format!("{id}: further errors are counted but not logged"),
                );
            }
            self.receipt.event(
                "error",
                json!({
                    "mod": id,
                    "tick": self.sequence,
                    "error": error,
                    "in_a_row": loaded.consecutive,
                }),
            );
        }
        if loaded.consecutive >= self.config.max_errors {
            host.log(
                LogLevel::Error,
                &format!(
                    "{id}: disabled after {} errors in a row (last: {error}); fix the file and save it to load it again",
                    loaded.consecutive
                ),
            );
            self.receipt.event(
                "disabled",
                json!({
                    "mod": id,
                    "tick": self.sequence,
                    "errors_in_a_row": loaded.consecutive,
                    "error": error,
                }),
            );
            loaded.state = State::Disabled(error.to_owned());
        }
    }

    /// Put this frame's drawing on the overlay, if it differs from what is up.
    fn draw(&mut self, items: Vec<Item>, display: (u32, u32), host: &dyn HostPort) {
        if !self.host.overlay {
            return;
        }
        // A menu's place follows the display size.
        let has_menu = items.iter().any(|item| matches!(item, Item::Menu(..)));
        if items == self.overlay.shown && (!has_menu || display == self.overlay.display) {
            return;
        }
        // Each change uploads a picture; changing text waits its turn.
        if self
            .overlay
            .last
            .is_some_and(|last| last.elapsed() < self.config.overlay)
        {
            return;
        }
        let composed = overlay::compose(&items, display, &mut self.fonts.borrow_mut());
        match composed {
            Some((picture, x, y)) => {
                self.overlay.visible = host.show(LAYER, &picture, x, y);
            }
            None => {
                if self.overlay.visible {
                    host.hide(LAYER);
                }
                self.overlay.visible = false;
            }
        }
        self.overlay.last = Some(Instant::now());
        self.overlay.shown = items;
        self.overlay.display = display;
    }

    fn write_stats(&mut self, event: &str) {
        self.last_stats = Instant::now();
        let mods: Vec<_> = self
            .mods()
            .map(|loaded| {
                json!({
                    "mod": loaded.shared.id,
                    "state": loaded.state.name(),
                    "ticks": loaded.ticks,
                    "native_calls": loaded.shared.native_calls.get(),
                    "native_errors": loaded.shared.native_errors.get(),
                    "errors": loaded.errors,
                    "logs": loaded.logs,
                    "reason": match &loaded.state {
                        State::Running(_) => None,
                        State::Failed(reason) | State::Disabled(reason) => Some(reason),
                    },
                })
            })
            .collect();
        self.receipt
            .event(event, json!({ "tick": self.sequence, "mods": mods }));
    }

    /// The runtime is closing: write the last counts.
    pub(crate) fn shutdown(&mut self, host: &dyn HostPort) {
        self.write_stats("shutdown");
        host.log(LogLevel::Info, "stopped");
    }

    /// (id, state, ticks, errors) per mod, for tests.
    #[cfg(test)]
    pub(crate) fn status(&self) -> Vec<(String, &'static str, u64, u64)> {
        self.mods()
            .map(|loaded| {
                (
                    loaded.shared.id.clone(),
                    loaded.state.name(),
                    loaded.ticks,
                    loaded.errors,
                )
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn native_calls(&self, id: &str) -> u64 {
        self.mods()
            .find(|loaded| loaded.shared.id == id)
            .map_or(0, |loaded| loaded.shared.native_calls.get())
    }
}

/// Run one mod's timers and tick function, with the game reachable.
fn run(
    script: &Script,
    shared: &Shared,
    game: &mut NativeContext<'_>,
    budget: Budget,
    input: Option<MenuInput>,
) -> mlua::Result<()> {
    let lua = &script.lua;
    script
        .vi
        .raw_set("menu_input", input.map(MenuInput::name))?;
    sandbox::run_bounded(lua, budget, || {
        lua.scope(|scope| {
            let call = scope.create_function_mut(|lua, (index, values): (usize, MultiValue)| {
                api::call_native(lua, shared, game, index, values)
            })?;
            lua.set_named_registry_value(api::CALL_KEY, call)?;
            let result = script
                .timers
                .call::<()>(shared.game_timer.get())
                .and_then(|()| match &script.main {
                    Some(main) => main.call::<()>(&script.vi),
                    None => Ok(()),
                });
            lua.unset_named_registry_value(api::CALL_KEY)?;
            result
        })
    })
}
