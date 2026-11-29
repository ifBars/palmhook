//! Single-player Lua mod host for a fork-supplied native backend.

mod bundle;
mod menu;
pub mod preview;

use std::{cell::RefCell, rc::Rc};

pub use bundle::{BundleError, ModBundle};
pub use menu::{MenuFrame, MenuInput};
use mlua::{
    AnyUserData, ChunkMode, Function, HookTriggers, Lua, LuaOptions, StdLib, UserData, VmState,
};
use palmhook::{
    EntityRef, Native, NativeBackend, NativeContext, PersistentCharacterId, WorldPosition,
};

/// Values the adapter is prepared to share on this callback.
#[derive(Clone, Copy, Default)]
pub struct ScriptFrame {
    pub entity: Option<EntityRef>,
    pub character: Option<PersistentCharacterId>,
}

struct ScriptEntity(EntityRef);
impl UserData for ScriptEntity {}

struct LuaMod {
    id: String,
    lua: Lua,
    update: Function,
    failed: bool,
}

impl LuaMod {
    fn load(id: String, source: &str) -> mlua::Result<Self> {
        let libraries = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
        let lua = Lua::new_with(libraries, LuaOptions::default())?;
        lua.set_memory_limit(4 * 1024 * 1024)?;
        for name in [
            "dofile",
            "loadfile",
            "load",
            "collectgarbage",
            "print",
            "warn",
            "pcall",
            "xpcall",
        ] {
            lua.globals().set(name, mlua::Value::Nil)?;
        }
        let update = run_bounded(&lua, || {
            lua.load(source)
                .set_name(&id)
                .set_mode(ChunkMode::Text)
                .eval()
        })?;
        Ok(Self {
            id,
            lua,
            update,
            failed: false,
        })
    }

    fn tick(
        &self,
        frame: ScriptFrame,
        backend: &mut dyn NativeBackend,
        input: Option<MenuInput>,
    ) -> mlua::Result<(Vec<String>, Option<MenuFrame>)> {
        let mut lines = Vec::new();
        let mut menu = None;
        let context = Rc::new(RefCell::new(NativeContext::new(backend)));
        run_bounded(&self.lua, || {
            self.lua.scope(|scope| {
                let api = self.lua.create_table()?;
                let mut supports_entity = false;
                macro_rules! entity_native {
                    ($native:ident, $method:ident, $output:expr) => {
                        if context.borrow().supports(Native::$native) {
                            supports_entity = true;
                            let ctx = Rc::clone(&context);
                            api.set(
                                stringify!($method),
                                scope.create_function_mut(move |_, entity: AnyUserData| {
                                    let entity = entity.borrow::<ScriptEntity>()?.0;
                                    ctx.borrow_mut()
                                        .$method(entity)
                                        .map($output)
                                        .map_err(mlua::Error::external)
                                })?,
                            )?;
                        }
                    };
                }
                entity_native!(GetEntityModel, get_entity_model, |model| model.0);
                entity_native!(DoesEntityExist, does_entity_exist, |exists| exists);
                entity_native!(GetEntityCoords, get_entity_coords, |p| (p.x, p.y, p.z));
                entity_native!(GetEntityHeading, get_entity_heading, |heading| heading);
                if supports_entity && let Some(entity) = frame.entity {
                    api.set("entity", self.lua.create_userdata(ScriptEntity(entity))?)?;
                }
                if context.borrow().supports(Native::GetPerscharOutfit) {
                    let ctx = Rc::clone(&context);
                    api.set(
                        "get_perschar_outfit",
                        scope.create_function_mut(move |_, character: u32| {
                            Ok(ctx
                                .borrow_mut()
                                .get_perschar_outfit(character)
                                .map_err(mlua::Error::external)?
                                .0)
                        })?,
                    )?;
                    api.set("character", frame.character.map(|id| id.0))?;
                }
                if context.borrow().supports(Native::GetGameTimer) {
                    let ctx = Rc::clone(&context);
                    api.set(
                        "get_game_timer",
                        scope.create_function_mut(move |_, ()| {
                            ctx.borrow_mut()
                                .get_game_timer()
                                .map_err(mlua::Error::external)
                        })?,
                    )?;
                }
                if context
                    .borrow()
                    .supports(Native::GetScreenCoordFromWorldCoord)
                {
                    let ctx = Rc::clone(&context);
                    api.set(
                        "get_screen_coord_from_world_coord",
                        scope.create_function_mut(move |_, (x, y, z): (f32, f32, f32)| {
                            let point = ctx
                                .borrow_mut()
                                .get_screen_coord_from_world_coord(WorldPosition { x, y, z })
                                .map_err(mlua::Error::external)?;
                            Ok((point.map(|p| p.x), point.map(|p| p.y)))
                        })?,
                    )?;
                }
                api.set("menu_input", input.map(MenuInput::name))?;
                api.set(
                    "show_menu",
                    scope.create_function_mut(|_, (title, selected, rows)| {
                        if menu.is_some() {
                            return Err(mlua::Error::runtime("one menu per callback is allowed"));
                        }
                        menu = Some(MenuFrame::from_lua(title, selected, rows)?);
                        Ok(())
                    })?,
                )?;
                api.set(
                    "log",
                    scope.create_function_mut(|_, message: mlua::String| {
                        if lines.len() == 16 || message.as_bytes().len() > 1024 {
                            return Err(mlua::Error::runtime("log budget exceeded"));
                        }
                        lines.push(message.to_string_lossy());
                        Ok(())
                    })?,
                )?;
                self.update.call::<()>(api)
            })
        })?;
        Ok((lines, menu))
    }
}

fn run_bounded<T>(lua: &Lua, run: impl FnOnce() -> mlua::Result<T>) -> mlua::Result<T> {
    lua.set_hook(HookTriggers::new().every_nth_instruction(50_000), |_, _| {
        Err::<VmState, _>(mlua::Error::runtime("Lua instruction budget exceeded"))
    })?;
    let result = run();
    lua.remove_hook();
    result
}

/// Only the adapter decides when it is safe to pass a native backend.
/// Create a new host for each game session so script state cannot cross unload.
pub struct LuaHost {
    mods: Vec<LuaMod>,
}

#[derive(Debug)]
pub struct ScriptReport {
    pub id: String,
    pub messages: Vec<String>,
    pub error: Option<String>,
    pub menu: Option<MenuFrame>,
}

impl LuaHost {
    pub fn new(bundle: ModBundle) -> mlua::Result<Self> {
        let mods = bundle
            .scripts
            .into_iter()
            .map(|script| {
                let id = script.id;
                LuaMod::load(id.clone(), &script.source)
                    .map_err(|error| mlua::Error::runtime(format!("{id}: {error}")))
            })
            .collect::<mlua::Result<_>>()?;
        Ok(Self { mods })
    }

    /// Run an enabled script once. A script that errors is skipped on later
    /// callbacks. Lua functions that borrow the backend expire at callback exit.
    pub fn tick(
        &mut self,
        frame: ScriptFrame,
        backend: &mut dyn NativeBackend,
    ) -> Vec<ScriptReport> {
        self.tick_with_menu_input(frame, backend, None)
    }

    /// Deliver at most one menu event to the named package on this callback.
    pub fn tick_with_menu_input(
        &mut self,
        frame: ScriptFrame,
        backend: &mut dyn NativeBackend,
        input: Option<(&str, MenuInput)>,
    ) -> Vec<ScriptReport> {
        self.mods
            .iter_mut()
            .filter(|script| !script.failed)
            .map(|script| {
                let input = input
                    .filter(|(id, _)| *id == script.id)
                    .map(|(_, input)| input);
                let result = script.tick(frame, backend, input);
                let (messages, menu, error) = match result {
                    Ok((lines, menu)) => (lines, menu, None),
                    Err(error) => (Vec::new(), None, Some(error.to_string())),
                };
                script.failed = error.is_some();
                ScriptReport {
                    id: script.id.clone(),
                    messages,
                    error,
                    menu,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::{DemoBackend, FRAME};

    #[test]
    fn inspector_menu_navigates_and_reads_native_data() {
        let mut host = LuaHost {
            mods: vec![
                LuaMod::load(
                    "inspector-menu".into(),
                    include_str!("../../../examples/inspector-menu/mod.lua"),
                )
                .unwrap(),
            ],
        };
        let mut backend = DemoBackend::default();
        let mut tick = |event: Option<MenuInput>| {
            let reports = host.tick_with_menu_input(
                FRAME,
                &mut backend,
                event.map(|event| ("inspector-menu", event)),
            );
            let report = reports.into_iter().next().unwrap();
            assert_eq!(report.error, None);
            report.menu
        };

        assert_eq!(tick(None).unwrap().title, "Inspector");
        let entity = tick(Some(MenuInput::Select)).unwrap();
        assert_eq!(entity.title, "Entity");
        assert_eq!(
            entity.rows,
            [
                "Model   0x1234",
                "Heading   90.0",
                "Position   120.00 / -42.50 / 8.25",
                "Screen point   0.500 / 0.500",
                "Back",
            ]
        );
        assert_eq!(tick(Some(MenuInput::Up)).unwrap().selected, 4);
        assert_eq!(tick(Some(MenuInput::Select)).unwrap().title, "Inspector");
        assert_eq!(tick(Some(MenuInput::Down)).unwrap().selected, 1);
        let session = tick(Some(MenuInput::Select)).unwrap();
        assert_eq!(session.title, "Session");
        assert_eq!(session.rows, ["Game timer   0", "Outfit   7", "Back"]);
        assert_eq!(tick(Some(MenuInput::Toggle)), None);
        assert_eq!(tick(Some(MenuInput::Toggle)).unwrap().title, "Session");
        assert_eq!(tick(Some(MenuInput::Back)).unwrap().selected, 1);
    }

    #[test]
    fn menu_input_targets_one_package_and_capabilities_are_optional() {
        struct Unavailable;
        impl NativeBackend for Unavailable {
            fn supports(&self, _: Native) -> bool {
                false
            }
            fn invoke(
                &mut self,
                _: Native,
                _: &[palmhook::Value],
            ) -> Result<palmhook::Value, palmhook::NativeError> {
                panic!("unavailable binding should be absent in Lua");
            }
        }

        let script = r#"
            return function(vi)
                assert(not vi.entity and not vi.get_entity_coords and not vi.get_game_timer)
                vi.show_menu("Input", 1, { vi.menu_input or "none" })
            end
        "#;
        let mut host = LuaHost {
            mods: ["first", "second"]
                .map(|id| LuaMod::load(id.into(), script).unwrap())
                .into(),
        };
        let reports =
            host.tick_with_menu_input(FRAME, &mut Unavailable, Some(("second", MenuInput::Back)));
        assert_eq!(reports[0].menu.as_ref().unwrap().rows, ["none"]);
        assert_eq!(reports[1].menu.as_ref().unwrap().rows, ["back"]);
    }

    #[test]
    fn malformed_menu_frames_are_discarded() {
        for call in [
            r#"vi.show_menu("Demo", 0, {"Row"})"#,
            r#"vi.show_menu("Demo", 1, {string.rep("a", 121)})"#,
            r#"vi.show_menu("Demo", 1, {string.char(27) .. "[2J"})"#,
            r#"vi.show_menu("Demo", 1, {"Row"}); vi.show_menu("Again", 1, {"Row"})"#,
        ] {
            let mut host = LuaHost {
                mods: vec![
                    LuaMod::load(
                        "bad-menu".into(),
                        &format!("return function(vi) {call} end"),
                    )
                    .unwrap(),
                ],
            };
            let mut backend = DemoBackend::default();
            let reports = host.tick(FRAME, &mut backend);
            assert!(reports[0].error.is_some());
            assert_eq!(reports[0].menu, None);
            assert!(host.tick(FRAME, &mut backend).is_empty());
        }
    }
}
