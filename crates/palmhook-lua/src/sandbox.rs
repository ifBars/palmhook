//! The sandbox every Lua mod runs in, shared by the preview host and the
//! in-game companion (`palmhook-lua-mod`).
//!
//! A state gets the `table`, `string`, `math` and `utf8` libraries, `vec3`,
//! `json` and `msgpack`, and a memory limit. Loading code, the garbage
//! collector controls and console output are removed; `require` loads only
//! the mod's own files. `pcall` is replaced with one that cannot swallow a
//! budget failure, so a script cannot outlive its budget by catching the
//! error in a loop.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use mlua::{
    Error, Function, HookTriggers, Lua, LuaOptions, MultiValue, StdLib, Table, Value, VmState,
};

use crate::LuaSource;

/// Memory a single mod's state may use.
pub const MEMORY_LIMIT: usize = 4 * 1024 * 1024;

/// How much one run (a tick, or loading the entry file) may cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Lua VM instructions.
    pub instructions: u64,
    /// Wall-clock time, checked between instructions. `None` for no limit.
    pub time: Option<Duration>,
}

impl Budget {
    pub const fn instructions(instructions: u64) -> Self {
        Self {
            instructions,
            time: None,
        }
    }
}

/// Set while the current run is over budget. Lives in the state's app data.
#[derive(Clone, Default)]
struct Exhausted(Rc<Cell<bool>>);

/// A new sandboxed Lua 5.4 state.
pub fn new_lua() -> mlua::Result<Lua> {
    let libraries = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
    let lua = Lua::new_with(libraries, LuaOptions::default())?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    let globals = lua.globals();
    for name in [
        "dofile",
        "loadfile",
        "load",
        "collectgarbage",
        "print",
        "warn",
        "xpcall",
    ] {
        globals.set(name, Value::Nil)?;
    }
    let exhausted = Exhausted::default();
    lua.set_app_data(exhausted.clone());
    globals.set(
        "pcall",
        lua.create_function(move |lua, (function, arguments): (Function, MultiValue)| {
            match function.call::<MultiValue>(arguments) {
                Ok(mut values) => {
                    values.push_front(Value::Boolean(true));
                    Ok(values)
                }
                // A budget failure is not the script's to handle.
                Err(error) if exhausted.0.get() => Err(error),
                Err(error) => Ok(MultiValue::from_vec(vec![
                    Value::Boolean(false),
                    Value::String(lua.create_string(brief(&error))?),
                ])),
            }
        })?,
    )?;
    crate::vec3::install(&lua)?;
    crate::codec::install(&lua)?;
    Ok(lua)
}

/// The name Lua reports for a file of a mod, as in `my-mod/lib/util.lua:3:`.
pub fn chunk_name(id: &str, path: &str) -> String {
    format!("@{id}/{path}")
}

/// Registry slots for `require`: finished modules, and those still loading.
const LOADED_KEY: &str = "palmhook.loaded";
const LOADING_KEY: &str = "palmhook.loading";

/// Install `require(name)`, which runs another Lua file of the same mod once
/// and returns what it returned. `require("lib.util")` loads `lib/util.lua`
/// or `lib/util/init.lua`. The file runs under the caller's budget.
pub fn install_require(lua: &Lua, script: &LuaSource) -> mlua::Result<()> {
    let id = script.id.clone();
    let modules = Rc::new(script.modules.clone());
    lua.set_named_registry_value(LOADED_KEY, lua.create_table()?)?;
    lua.set_named_registry_value(LOADING_KEY, lua.create_table()?)?;
    let require = lua.create_function(move |lua, name: Value| {
        let Value::String(name) = &name else {
            return Err(Error::runtime(format!(
                "require needs a module name such as \"lib.util\", got {}",
                name.type_name()
            )));
        };
        let name = name.to_string_lossy();
        let valid = name.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        });
        if !valid {
            return Err(Error::runtime(format!(
                "require(\"{name}\"): a module name is folder and file names joined by dots, such as \"lib.util\""
            )));
        }
        let loaded: Table = lua.named_registry_value(LOADED_KEY)?;
        let cached: Value = loaded.raw_get(name.as_str())?;
        if !cached.is_nil() {
            return Ok(cached);
        }
        let loading: Table = lua.named_registry_value(LOADING_KEY)?;
        if loading.raw_get::<bool>(name.as_str())? {
            return Err(Error::runtime(format!(
                "require(\"{name}\") is circular: it is still loading"
            )));
        }
        let base = name.replace('.', "/");
        let (path, source) = [format!("{base}.lua"), format!("{base}/init.lua")]
            .into_iter()
            .find_map(|path| modules.get(&path).map(|source| (path, source)))
            .ok_or_else(|| {
                Error::runtime(format!(
                    "require(\"{name}\"): {id} has no {base}.lua or {base}/init.lua"
                ))
            })?;
        loading.raw_set(name.as_str(), true)?;
        let result = lua
            .load(source.as_str())
            .set_name(chunk_name(&id, &path))
            .set_mode(mlua::ChunkMode::Text)
            .call::<Value>(name.as_str());
        loading.raw_set(name.as_str(), Value::Nil)?;
        let value = match result? {
            Value::Nil => Value::Boolean(true),
            value => value,
        };
        loaded.raw_set(name.as_str(), &value)?;
        Ok(value)
    })?;
    lua.globals().set("require", require)
}

/// The cause of an error in one line, without Lua tracebacks or the wrapper
/// text mlua adds around errors that crossed a Rust callback.
pub fn brief(error: &Error) -> String {
    let mut error = error;
    while let Error::CallbackError { cause, .. } = error {
        error = cause;
    }
    let text = match error {
        Error::RuntimeError(message) => message.clone(),
        other => other.to_string(),
    };
    text.lines().next().unwrap_or_default().trim().to_owned()
}

/// Whether the state's last run ended because it went over budget.
pub fn exhausted(lua: &Lua) -> bool {
    lua.app_data_ref::<Exhausted>()
        .is_some_and(|flag| flag.0.get())
}

/// Run `run` under `budget`. Once the budget is spent every further
/// instruction check fails too, until the run ends.
pub fn run_bounded<T>(
    lua: &Lua,
    budget: Budget,
    run: impl FnOnce() -> mlua::Result<T>,
) -> mlua::Result<T> {
    let flag = lua
        .app_data_ref::<Exhausted>()
        .map(|flag| flag.clone())
        .unwrap_or_default();
    flag.0.set(false);
    let step = budget.instructions.clamp(1, 1_000) as u32;
    let used = Cell::new(0_u64);
    let deadline = budget.time.map(|time| Instant::now() + time);
    let hook_flag = flag.clone();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(step),
        move |_, _| {
            used.set(used.get() + u64::from(step));
            let over_time = deadline.is_some_and(|deadline| Instant::now() >= deadline);
            if used.get() >= budget.instructions || over_time {
                hook_flag.0.set(true);
                return Err::<VmState, _>(Error::runtime(if over_time {
                    "Lua time budget exceeded"
                } else {
                    "Lua instruction budget exceeded"
                }));
            }
            Ok(VmState::Continue)
        },
    )?;
    let result = run();
    lua.remove_hook();
    result
}
