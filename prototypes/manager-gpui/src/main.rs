use std::{env, fs::File, path::Path, process::ExitCode};

use gpui::{
    App, Application, Bounds, Context, FocusHandle, IntoElement, KeyDownEvent, PathPromptOptions,
    Render, TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use palmhook_lua::{
    LuaHost, MenuFrame, MenuInput, ModBundle,
    preview::{DemoBackend, FRAME},
};

fn read_bundle(path: &Path) -> Result<ModBundle, String> {
    let file = File::open(path).map_err(|error| format!("Could not open the bundle: {error}"))?;
    ModBundle::read(file).map_err(|error| error.to_string())
}

struct PreviewSession {
    host: LuaHost,
    backend: DemoBackend,
    menu_owner: Option<String>,
    skipped: Vec<String>,
}

struct PreviewReport {
    output: String,
    menu: Option<MenuFrame>,
    failed: bool,
}

impl PreviewSession {
    fn new(bundle: ModBundle) -> Result<Self, String> {
        if bundle.lua_mod_count() == 0 {
            return Err("Enable a Lua package and export a new mod bundle.".into());
        }
        let skipped = bundle.skipped().to_vec();
        Ok(Self {
            host: LuaHost::new(bundle).map_err(|error| error.to_string())?,
            backend: DemoBackend::default(),
            menu_owner: None,
            skipped,
        })
    }

    fn tick(&mut self, event: Option<MenuInput>) -> PreviewReport {
        let mut lines = vec!["Standalone Lua preview".to_owned()];
        for skipped in &self.skipped {
            lines.push(format!(
                "Skipped {skipped}. This preview runs Lua packages."
            ));
        }
        let input = event.and_then(|event| self.menu_owner.as_deref().map(|id| (id, event)));
        let mut failed = false;
        let mut menu = None;
        for report in self
            .host
            .tick_with_menu_input(FRAME, &mut self.backend, input)
        {
            if let Some(error) = report.error {
                lines.push(format!("{}: {error}", report.id));
                failed = true;
                if self.menu_owner.as_deref() == Some(&report.id) {
                    self.menu_owner = None;
                }
                continue;
            }
            lines.push(format!("{} ran successfully.", report.id));
            lines.extend(report.messages);
            if let Some(frame) = report.menu {
                let owner = self.menu_owner.get_or_insert_with(|| report.id.clone());
                if *owner == report.id {
                    menu = Some(frame);
                }
            }
        }
        PreviewReport {
            output: lines.join("\n"),
            menu,
            failed,
        }
    }
}

fn preview(path: &Path) -> Result<String, String> {
    let PreviewReport {
        mut output,
        menu,
        failed,
    } = PreviewSession::new(read_bundle(path)?)?.tick(None);
    if let Some(menu) = menu {
        output.push_str(&format!("\n[ {} ]", menu.title));
        for (index, row) in menu.rows.iter().enumerate() {
            let cursor = if index == menu.selected { ">" } else { " " };
            output.push_str(&format!("\n  {cursor} {row}"));
        }
    }
    if failed { Err(output) } else { Ok(output) }
}

struct Manager {
    busy: bool,
    output: String,
    session: Option<PreviewSession>,
    menu: Option<MenuFrame>,
    focus: FocusHandle,
}

impl Manager {
    fn open_bundle(&mut self, _: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        window.focus(&self.focus);
        self.busy = true;
        cx.notify();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose an exported mod bundle".into()),
        });
        let background = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let bundle = match picker.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => Some(background.spawn(async move { read_bundle(&path) }).await),
                    None => None,
                },
                Ok(Ok(None)) => None,
                Ok(Err(error)) => Some(Err(error.to_string())),
                Err(error) => Some(Err(error.to_string())),
            };
            let _ = view.update(cx, |manager, cx| {
                manager.busy = false;
                if let Some(bundle) = bundle {
                    match bundle.and_then(PreviewSession::new) {
                        Ok(mut session) => {
                            let report = session.tick(None);
                            manager.output = report.output;
                            manager.menu = report.menu;
                            manager.session = Some(session);
                        }
                        Err(error) => {
                            manager.output = error;
                            manager.menu = None;
                            manager.session = None;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn send_input(&mut self, input: MenuInput, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(session) = self
            .session
            .as_mut()
            .filter(|session| session.menu_owner.is_some())
        {
            session.backend.advance();
            let report = session.tick(Some(input));
            self.output = report.output;
            self.menu = report.menu;
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let input = match event.keystroke.key.as_str() {
            "up" => MenuInput::Up,
            "down" => MenuInput::Down,
            "enter" => MenuInput::Select,
            "escape" => MenuInput::Back,
            "m" => MenuInput::Toggle,
            _ => return,
        };
        self.send_input(input, cx);
    }

    fn menu_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div().flex().flex_col().gap_2().min_w(px(230.));
        if let Some(menu) = &self.menu {
            panel = panel
                .child(
                    div()
                        .bg(rgb(0x6b3b73))
                        .px_3()
                        .py_2()
                        .text_lg()
                        .child(menu.title.clone()),
                )
                .child(
                    div()
                        .id("menu-rows")
                        .max_h(px(270.))
                        .overflow_y_scroll()
                        .children(menu.rows.iter().enumerate().map(|(index, row)| {
                            let selected = index == menu.selected;
                            div()
                                .px_3()
                                .py_1()
                                .bg(rgb(if selected { 0xff946f } else { 0x251927 }))
                                .text_color(rgb(if selected { 0x170f19 } else { 0xfff0e2 }))
                                .child(row.clone())
                        })),
                );
        }
        if self
            .session
            .as_ref()
            .is_some_and(|session| session.menu_owner.is_some())
        {
            let mut controls = div().flex().flex_wrap().gap_2();
            for (label, input) in [
                ("Up", MenuInput::Up),
                ("Down", MenuInput::Down),
                ("Select", MenuInput::Select),
                ("Back", MenuInput::Back),
                ("Toggle", MenuInput::Toggle),
            ] {
                controls = controls.child(
                    div()
                        .id(label)
                        .bg(rgb(0x432c47))
                        .px_2()
                        .py_1()
                        .cursor_pointer()
                        .on_click(cx.listener(move |manager, _, window, cx| {
                            window.focus(&manager.focus);
                            manager.send_input(input, cx);
                        }))
                        .child(label),
                );
            }
            panel = panel.child(controls);
        }
        panel
    }
}

impl Render for Manager {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("manager")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .bg(rgb(0x170f19))
            .text_color(rgb(0xfff0e2))
            .p_8()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_lg().child("VI Mod Manager"))
            .child(
                div()
                    .text_color(rgb(0xc6b2c2))
                    .child("Open a mod bundle exported by Palmhook to run its Lua preview."),
            )
            .child(
                div().flex().child(
                    div()
                        .id("open-bundle")
                        .px_4()
                        .py_2()
                        .bg(rgb(0xff946f))
                        .text_color(rgb(0x170f19))
                        .cursor_pointer()
                        .on_click(cx.listener(Self::open_bundle))
                        .child(if self.busy {
                            "Opening bundle…"
                        } else {
                            "Open mod bundle"
                        }),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .gap_4()
                    .when(
                        self.session
                            .as_ref()
                            .is_some_and(|session| session.menu_owner.is_some()),
                        |layout| layout.child(self.menu_panel(cx)),
                    )
                    .child(
                        div()
                            .id("preview-output")
                            .flex_1()
                            .overflow_y_scroll()
                            .bg(rgb(0x251927))
                            .p_4()
                            .children(self.output.lines().map(|line| div().child(line.to_owned()))),
                    ),
            )
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [command, path] if command == "--preview" => match preview(Path::new(path)) {
            Ok(result) => {
                println!("{result}");
                return ExitCode::SUCCESS;
            }
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
        },
        [] => (),
        _ => {
            eprintln!("Usage: palmhook-manager-gpui-prototype [--preview <bundle.zip>]");
            return ExitCode::FAILURE;
        }
    }

    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(680.), px(440.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(400.), px(300.))),
            titlebar: Some(TitlebarOptions {
                title: Some("VI Mod Manager".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.on_window_closed(|cx| cx.quit()).detach();
        if let Err(error) = cx.open_window(options, |_, cx| {
            cx.new(|cx| Manager {
                busy: false,
                output: "Preview output will appear here.".into(),
                session: None,
                menu: None,
                focus: cx.focus_handle(),
            })
        }) {
            eprintln!("Could not create the Mod Manager window: {error}");
            cx.quit();
        }
        cx.activate(true);
    });
    ExitCode::SUCCESS
}
