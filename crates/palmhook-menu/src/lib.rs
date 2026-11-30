//! Palmhook menu: a trainer-style menu for Palmhook, drawn in the style of
//! the game's own menus.
//!
//! The ScarlettPort engine loads this DLL as a companion (`SCARLETT_COMPANION`
//! may list several, separated by `;`), as does any runtime with the
//! Palmhook host, and calls `vi_companion_init_v3` (`vi_companion_init_v2`
//! on older hosts).
//! Every tick it reads the keyboard and pads, updates the menu, applies the
//! features through the engine's native wrappers, and hands the engine the
//! menu's picture to draw over the title's. See `README.md` for controls.
//!
//! | Variable | Meaning |
//! | --- | --- |
//! | `VI_COMPANION_MUTATION` | `1` lets the menu change the game; otherwise it only reads |
//! | `VI_MOD_MENU_DIR` | Folder for `teleports.json` (default `.\palmhook-menu`) |
//! | `VI_MOD_MENU_FONTS` | Folder with `bahnschrift.ttf`, `segoeui.ttf`, `seguisb.ttf` (default the Windows fonts) |

pub mod abi;
pub mod body;
pub mod features;
pub mod input;
pub mod menu;
pub mod render;
pub mod testkit;
pub use palmhook_ui::text;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use palmhook::{Native, NativeContext};

use features::{Features, build_menu, place_items, places_path};
use input::{Input, Raw};
use menu::{Menu, View};
use render::{Device, Rendered};
use text::Fonts;

/// Overlay layers.
pub const LAYER_MENU: u32 = 0;
pub const LAYER_READOUTS: u32 = 1;

const TOAST_FOR: Duration = Duration::from_secs(3);
const READOUTS_EVERY: Duration = Duration::from_millis(200);

/// What the app needs from the engine.
pub trait Surface {
    /// The presented picture's size, once known.
    fn display_size(&mut self) -> Option<(u32, u32)>;
    /// Show `picture` on `layer`, or hide the layer. The engine's result:
    /// 0 on success.
    fn submit(&mut self, layer: u32, picture: Option<&Rendered>) -> i32;
    /// Keep these inputs from the title.
    fn capture(&mut self, keys: [u64; 4], pad: u16);
}

/// A picture to draw.
pub enum Job {
    Menu {
        view: View,
        device: Device,
        toast: Option<String>,
        rows: usize,
        width: u32,
        height: u32,
    },
    Readouts {
        lines: Vec<(String, String)>,
        width: u32,
        height: u32,
    },
}

fn paint(fonts: &mut Fonts, job: &Job) -> Option<Rendered> {
    match job {
        Job::Menu {
            view,
            device,
            toast,
            rows,
            width,
            height,
        } => render::render(
            view,
            fonts,
            *width,
            *height,
            *device,
            toast.as_deref(),
            *rows,
        ),
        Job::Readouts {
            lines,
            width,
            height,
        } => render::render_readouts(lines, fonts, *width, *height),
    }
}

/// Draws pictures, on a worker thread in the game (a menu takes ~10 ms,
/// a third of a 30 FPS frame) or inline in tests.
pub enum Painter {
    Inline {
        fonts: Box<Fonts>,
        ready: Vec<(u32, Option<Rendered>)>,
    },
    Thread {
        jobs: Sender<(u32, Job)>,
        done: Receiver<(u32, Option<Rendered>)>,
    },
}

impl Painter {
    pub fn inline(fonts: Fonts) -> Painter {
        Painter::Inline {
            fonts: Box::new(fonts),
            ready: Vec::new(),
        }
    }

    pub fn thread(mut fonts: Fonts) -> Painter {
        let (jobs, inbox) = channel::<(u32, Job)>();
        let (outbox, done) = channel();
        let _ = std::thread::Builder::new()
            .name("palmhook-menu-painter".into())
            .spawn(move || {
                while let Ok(first) = inbox.recv() {
                    // Only the newest job per layer matters.
                    let mut latest: Vec<(u32, Job)> = vec![first];
                    while let Ok((layer, job)) = inbox.try_recv() {
                        latest.retain(|(l, _)| *l != layer);
                        latest.push((layer, job));
                    }
                    for (layer, job) in latest {
                        if outbox.send((layer, paint(&mut fonts, &job))).is_err() {
                            return;
                        }
                    }
                }
            });
        Painter::Thread { jobs, done }
    }

    fn request(&mut self, layer: u32, job: Job) {
        match self {
            Painter::Inline { fonts, ready } => {
                let picture = paint(fonts, &job);
                ready.retain(|(l, _)| *l != layer);
                ready.push((layer, picture));
            }
            Painter::Thread { jobs, .. } => {
                let _ = jobs.send((layer, job));
            }
        }
    }

    /// Pictures finished since the last call, the newest per layer.
    fn finished(&mut self) -> Vec<(u32, Option<Rendered>)> {
        match self {
            Painter::Inline { ready, .. } => std::mem::take(ready),
            Painter::Thread { done, .. } => {
                let mut out: Vec<(u32, Option<Rendered>)> = Vec::new();
                while let Ok((layer, picture)) = done.try_recv() {
                    out.retain(|(l, _)| *l != layer);
                    out.push((layer, picture));
                }
                out
            }
        }
    }
}

/// What the menu layer shows: view, prompt glyphs, toast, picture size.
type MenuState = (View, Device, Option<String>, (u32, u32));

/// The menu, its features and what is on screen.
pub struct App {
    pub menu: Menu,
    pub features: Features,
    input: Input,
    painter: Option<Painter>,
    toast: Option<(String, Instant)>,
    /// What the menu layer shows now, to redraw only on change.
    shown: Option<MenuState>,
    readouts_at: Option<Instant>,
    readouts_shown: bool,
    /// The readout text last drawn, to redraw only when it changes.
    readouts_text: Vec<(String, String)>,
    captured: Option<([u64; 4], u16)>,
    pub errors: u64,
    /// The test receipt (`VI_MOD_MENU_LOG`); none in a normal launch.
    pub receipt: Option<testkit::Receipt>,
}

impl App {
    pub fn new(painter: Option<Painter>) -> App {
        let mut menu = build_menu();
        let features = Features::new(places_path());
        menu.set_items("places", place_items(&features.places));
        if features.body_shapes.is_none()
            && let Some(item) = menu.item_mut("body_preset")
        {
            item.description = body::NOT_GENERATED.into();
        }
        App {
            menu,
            features,
            input: Input::default(),
            painter,
            toast: None,
            shown: None,
            readouts_at: None,
            readouts_shown: false,
            readouts_text: Vec::new(),
            captured: None,
            errors: 0,
            receipt: None,
        }
    }

    /// One game frame.
    pub fn tick(
        &mut self,
        raw: Raw,
        now: Instant,
        natives: &mut NativeContext,
        surface: &mut dyn Surface,
    ) {
        self.features.now = now;
        for command in self.input.update(raw, now, self.menu.open) {
            for event in self.menu.command(command) {
                let toast = self.features.handle(&mut self.menu, &event, natives);
                if let Some(r) = self.receipt.as_mut() {
                    r.write(serde_json::json!({"kind": "event", "command": format!("{command:?}"), "event": format!("{event:?}"), "result": toast}));
                }
                if let Some(text) = toast {
                    self.toast = Some((text, now));
                }
            }
        }
        if self.features.tick(natives).is_err() {
            self.errors += 1;
        }
        let capture = input::captured(self.menu.open);
        if self.captured != Some(capture) {
            surface.capture(capture.0, capture.1);
            self.captured = Some(capture);
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, at)| now - *at > TOAST_FOR)
        {
            self.toast = None;
        }
        if let Some(size) = surface.display_size() {
            self.draw_menu(size, surface);
            self.draw_readouts(now, size, natives, surface);
        }
        let finished = self
            .painter
            .as_mut()
            .map(Painter::finished)
            .unwrap_or_default();
        for (layer, picture) in finished {
            // A menu picture that finishes after the menu closed is dropped.
            if layer == LAYER_MENU && !self.menu.open {
                continue;
            }
            if layer == LAYER_READOUTS && !self.readouts_shown {
                continue;
            }
            let code = surface.submit(layer, picture.as_ref());
            if let Some(r) = self.receipt.as_mut() {
                let size = picture
                    .as_ref()
                    .map(|p| [p.pixmap.width(), p.pixmap.height()]);
                r.write(serde_json::json!({"kind": "submit", "layer": layer, "size": size, "at": picture.as_ref().map(|p| [p.x, p.y]), "result": code}));
            }
        }
        if let Some(r) = self.receipt.as_mut() {
            r.status(now, natives);
        }
    }

    fn draw_menu(&mut self, size: (u32, u32), surface: &mut dyn Surface) {
        if !self.menu.open {
            if self.shown.take().is_some() {
                let code = surface.submit(LAYER_MENU, None);
                if let Some(r) = self.receipt.as_mut() {
                    r.write(serde_json::json!({"kind": "submit", "layer": LAYER_MENU, "size": null, "result": code}));
                }
            }
            return;
        }
        let state = (
            self.menu.view(),
            self.input.device,
            self.toast.as_ref().map(|t| t.0.clone()),
            size,
        );
        if self.shown.as_ref() == Some(&state) {
            return;
        }
        let Some(painter) = self.painter.as_mut() else {
            return;
        };
        painter.request(
            LAYER_MENU,
            Job::Menu {
                view: state.0.clone(),
                device: state.1,
                toast: state.2.clone(),
                rows: self.menu.visible_rows,
                width: size.0,
                height: size.1,
            },
        );
        if let Some(r) = self.receipt.as_mut() {
            let v = &state.0;
            let selected = v
                .rows
                .iter()
                .find(|r| r.selected)
                .map(|r| (r.label.clone(), format!("{:?}", r.kind)));
            r.write(serde_json::json!({"kind": "view", "page": v.page_title, "tab": v.active_tab, "counter": [v.counter.0, v.counter.1], "selected": selected, "toast": state.2, "display": [size.0, size.1]}));
        }
        self.shown = Some(state);
    }

    fn draw_readouts(
        &mut self,
        now: Instant,
        size: (u32, u32),
        natives: &mut NativeContext,
        surface: &mut dyn Surface,
    ) {
        let wanted = [
            "show_coords",
            "show_heading",
            "show_fps",
            "show_speed",
            "show_models",
        ]
        .iter()
        .any(|id| self.features.on.contains(id));
        if !wanted {
            if std::mem::take(&mut self.readouts_shown) {
                surface.submit(LAYER_READOUTS, None);
                self.readouts_text.clear();
            }
            return;
        }
        if self.readouts_at.is_some_and(|t| now - t < READOUTS_EVERY) {
            return;
        }
        self.readouts_at = Some(now);
        let lines = readouts(&self.features, natives);
        if self.readouts_shown && lines == self.readouts_text {
            return;
        }
        self.readouts_text = lines.clone();
        let Some(painter) = self.painter.as_mut() else {
            return;
        };
        painter.request(
            LAYER_READOUTS,
            Job::Readouts {
                lines,
                width: size.0,
                height: size.1,
            },
        );
        self.readouts_shown = true;
    }
}

/// The readout lines the toggles ask for; a failed read shows a dash.
pub fn readouts(features: &Features, n: &mut NativeContext) -> Vec<(String, String)> {
    let on = |id: &str| features.on.contains(id);
    let mut lines = Vec::new();
    let ped = n.player_ped_id().ok();
    if on("show_coords") {
        let text = ped
            .and_then(|p| n.get_entity_coords(p).ok())
            .map(|p| format!("{:.1}  {:.1}  {:.1}", p.x, p.y, p.z))
            .unwrap_or_else(|| "-".into());
        lines.push(("Position".into(), text));
    }
    if on("show_heading") {
        let text = ped
            .and_then(|p| n.get_entity_heading(p).ok())
            .map(|h| format!("{h:.0}°"))
            .unwrap_or_else(|| "-".into());
        lines.push(("Heading".into(), text));
    }
    if on("show_fps") {
        let text = n
            .get_frame_time()
            .ok()
            .filter(|t| *t > 0.0)
            .map(|t| format!("{:.0} FPS", 1.0 / t))
            .unwrap_or_else(|| "-".into());
        lines.push(("Frame rate".into(), text));
    }
    if on("show_speed") {
        let speed = ped.and_then(|p| {
            let v = n
                .get_vehicle_ped_is_using(p)
                .ok()
                .filter(|v| !v.is_none())
                .unwrap_or(p);
            n.entity_float_query(Native::GetEntitySpeed, v).ok()
        });
        let text = speed
            .map(|s| format!("{:.0} km/h   {:.0} mph", s * 3.6, s * 2.237))
            .unwrap_or_else(|| "-".into());
        lines.push(("Speed".into(), text));
    }
    if on("show_models") {
        let model = ped
            .and_then(|p| n.get_entity_model(p).ok())
            .map(|m| format!("0x{:08X}", m.0))
            .unwrap_or_else(|| "-".into());
        lines.push(("Player model".into(), model));
        let vehicle = ped
            .and_then(|p| n.get_vehicle_ped_is_using(p).ok())
            .filter(|v| !v.is_none())
            .and_then(|v| n.get_entity_model(v).ok())
            .map(|m| format!("0x{:08X}", m.0))
            .unwrap_or_else(|| "on foot".into());
        lines.push(("Vehicle model".into(), vehicle));
    }
    lines
}

#[cfg(windows)]
/// The runtime hosting the menu, when its host speaks companion ABI 3.
pub use dll::host_about;

#[cfg(windows)]
mod dll {
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;

    use palmhook::scarlett::{
        ARG_CELLS, MutationPolicy, RESULT_CELLS, ScarlettBackend, WrapperInvoker, XBOX_1_0_2_1,
        XBOX_1_0_2_1_BLAKE3, wrapper_matches,
    };
    use palmhook::{Native, NativeContext, NativeError};

    use super::{App, Surface, abi, input};
    use crate::render::Rendered;
    use crate::text::Fonts;

    struct HostInvoker(&'static abi::HostV2);

    impl WrapperInvoker for HostInvoker {
        fn call(
            &mut self,
            rva: u32,
            args: &mut [u64; ARG_CELLS],
            results: &mut [u64; RESULT_CELLS],
        ) -> Result<(), NativeError> {
            // SAFETY: buffers match the ABI's cell counts; the engine checks
            // the RVA and refuses calls outside a tick.
            match unsafe { (self.0.call_wrapper)(rva, args.as_mut_ptr(), results.as_mut_ptr()) } {
                abi::CALL_OK => Ok(()),
                abi::CALL_WRONG_PHASE => Err(NativeError::WrongPhase),
                _ => Err(NativeError::CallFailed),
            }
        }
    }

    struct EngineSurface(&'static abi::HostV2);

    impl Surface for EngineSurface {
        fn display_size(&mut self) -> Option<(u32, u32)> {
            let (mut w, mut h) = (0, 0);
            // SAFETY: the engine's function with room for both answers.
            (unsafe { (self.0.display_size)(&mut w, &mut h) } == 0 && w > 0 && h > 0)
                .then_some((w, h))
        }

        fn submit(&mut self, layer: u32, picture: Option<&Rendered>) -> i32 {
            let host = self.0;
            // SAFETY: the engine copies the pixels before returning.
            unsafe {
                match picture {
                    Some(p) => {
                        let (w, h) = (p.pixmap.width(), p.pixmap.height());
                        (host.overlay_submit)(
                            host.owner,
                            layer,
                            p.pixmap.data().as_ptr(),
                            w,
                            h,
                            w * 4,
                            p.x,
                            p.y,
                        )
                    }
                    None => {
                        (host.overlay_submit)(host.owner, layer, std::ptr::null(), 0, 0, 0, 0, 0)
                    }
                }
            }
        }

        fn capture(&mut self, keys: [u64; 4], pad: u16) {
            // SAFETY: four words, as the ABI asks.
            unsafe { (self.0.input_capture)(self.0.owner, keys.as_ptr(), u32::from(pad)) };
        }
    }

    struct Global {
        host: &'static abi::HostV2,
        state: Mutex<(
            App,
            ScarlettBackend<HostInvoker>,
            input::host::Reader,
            Option<crate::testkit::ScriptedKeys>,
        )>,
    }

    static GLOBAL: OnceLock<Global> = OnceLock::new();

    fn log(host: &abi::HostV2, level: u32, message: &str) {
        // SAFETY: the engine's logger with a valid buffer.
        unsafe { (host.log)(level, message.as_ptr(), message.len()) };
    }

    unsafe extern "C" fn tick(_info: *const abi::TickV1) {
        let Some(global) = GLOBAL.get() else { return };
        let Ok(mut state) = global.state.try_lock() else {
            return;
        };
        let (app, backend, reader, scripted) = &mut *state;
        let mut raw = reader.read();
        if let Some(keys) = scripted.as_mut()
            && let Some(key) = keys.apply(&mut raw, app.receipt.as_mut())
            && let Some(r) = app.receipt.as_mut()
        {
            r.write(serde_json::json!({"kind": "key", "vk": key}));
        }
        let mut surface = EngineSurface(global.host);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut natives = NativeContext::new(backend);
            app.tick(raw, Instant::now(), &mut natives, &mut surface);
        }));
    }

    unsafe extern "C" fn shutdown() {
        if let Some(global) = GLOBAL.get() {
            let mut surface = EngineSurface(global.host);
            surface.capture([0; 4], 0);
            surface.submit(super::LAYER_MENU, None);
            surface.submit(super::LAYER_READOUTS, None);
        }
    }

    static API: abi::CompanionV1 = abi::CompanionV1 {
        size: std::mem::size_of::<abi::CompanionV1>() as u32,
        version: abi::VERSION_2,
        tick,
        shutdown,
    };

    static API_V3: abi::CompanionV1 = abi::CompanionV1 {
        size: std::mem::size_of::<abi::CompanionV1>() as u32,
        version: abi::VERSION_3,
        tick,
        shutdown,
    };

    static HOST_ABOUT: OnceLock<abi::HostAbout> = OnceLock::new();

    /// The runtime hosting the menu, when its host speaks version 3.
    pub fn host_about() -> Option<&'static abi::HostAbout> {
        HOST_ABOUT.get()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Engine entry point. Returns null to decline (old engine, other build).
    ///
    /// # Safety
    /// `host` is the engine's host record, valid for the process lifetime.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn vi_companion_init_v2(
        host: *const abi::HostV2,
    ) -> *const abi::CompanionV1 {
        if host.is_null() {
            return std::ptr::null();
        }
        // SAFETY: per the contract; the engine keeps the record for the process.
        let host: &'static abi::HostV2 = unsafe { &*host };
        if host.version < abi::VERSION_2
            || (host.size as usize) < std::mem::size_of::<abi::HostV2>()
        {
            return std::ptr::null();
        }
        start(host, None, &API)
    }

    /// Engine entry point for version 3 hosts, preferred over version 2:
    /// the same menu, told which runtime hosts it and what it draws.
    ///
    /// # Safety
    /// `host` is the engine's host record, valid for the process lifetime.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn vi_companion_init_v3(
        host: *const abi::HostV3,
    ) -> *const abi::CompanionV1 {
        if host.is_null() {
            return std::ptr::null();
        }
        // SAFETY: per the contract; the engine keeps the record for the process.
        let host: &'static abi::HostV3 = unsafe { &*host };
        if host.version < abi::VERSION_3
            || (host.size as usize) < std::mem::size_of::<abi::HostV3>()
        {
            return std::ptr::null();
        }
        start(host.as_v2(), Some(abi::HostAbout::read(host)), &API_V3)
    }

    fn start(
        host: &'static abi::HostV2,
        about: Option<abi::HostAbout>,
        api: &'static abi::CompanionV1,
    ) -> *const abi::CompanionV1 {
        if let Some(about) = &about {
            log(
                host,
                2,
                &format!(
                    "palmhook-menu: hosted by {} {} (capabilities {:#x})",
                    about.name, about.version, about.capabilities
                ),
            );
            if about.capabilities & abi::CAP_OVERLAY == 0 {
                log(
                    host,
                    1,
                    "palmhook-menu: this runtime does not draw mod pictures; the menu stays hidden",
                );
            }
            if about.capabilities & abi::CAP_INPUT_CAPTURE == 0 {
                log(
                    host,
                    1,
                    "palmhook-menu: this runtime does not withhold captured inputs; the title also sees menu keys",
                );
            }
        }
        if hex(&host.build_blake3) != XBOX_1_0_2_1_BLAKE3 {
            log(host, 0, "palmhook-menu: unsupported build; declining");
            return std::ptr::null();
        }
        let mut verified: Vec<Native> = Vec::new();
        let mut failed = 0;
        for spec in XBOX_1_0_2_1 {
            let start = spec.rva as usize;
            let len = 0x100.min((host.image_size as usize).saturating_sub(start));
            // SAFETY: inside the mapped image the engine describes.
            let code = unsafe {
                std::slice::from_raw_parts((host.image_base as usize + start) as *const u8, len)
            };
            if len > 16 && wrapper_matches(code, spec.hash) {
                verified.push(spec.native);
            } else {
                failed += 1;
            }
        }
        let mutation = if std::env::var_os("VI_COMPANION_MUTATION").is_some_and(|v| v == "1") {
            MutationPolicy::Allow
        } else {
            MutationPolicy::Deny
        };
        let fonts = match Fonts::load() {
            Ok(fonts) => Some(fonts),
            Err(e) => {
                log(
                    host,
                    0,
                    &format!("palmhook-menu: fonts not loaded ({e}); the menu cannot be drawn"),
                );
                None
            }
        };
        log(
            host,
            2,
            &format!(
                "palmhook-menu: {} wrappers verified, {failed} failed; changes {}",
                verified.len(),
                if mutation == MutationPolicy::Allow {
                    "allowed"
                } else {
                    "refused"
                }
            ),
        );
        let verified_count = verified.len();
        let fonts_loaded = fonts.is_some();
        let backend = ScarlettBackend::new(HostInvoker(host), verified, mutation)
            .with_trace(palmhook::scarlett::NativeTrace::from_env());
        let mut app = App::new(fonts.map(super::Painter::thread));
        app.receipt = crate::testkit::Receipt::from_env();
        if let Some(r) = app.receipt.as_mut() {
            r.write(serde_json::json!({
                "kind": "init", "owner": host.owner, "verified_wrappers": verified_count, "failed_wrappers": failed,
                "fonts": fonts_loaded, "mutation": mutation == MutationPolicy::Allow,
                "scripted_keys": std::env::var_os("VI_MOD_MENU_KEYS_FILE").is_some(),
                "host": about.as_ref().map(|h| serde_json::json!({
                    "name": h.name, "version": h.version, "capabilities": h.capabilities,
                })),
            }));
        }
        let global = Global {
            host,
            state: Mutex::new((
                app,
                backend,
                input::host::Reader::default(),
                crate::testkit::ScriptedKeys::from_env(),
            )),
        };
        if GLOBAL.set(global).is_err() {
            return std::ptr::null();
        }
        if let Some(about) = about {
            let _ = HOST_ABOUT.set(about);
        }
        api
    }
}
