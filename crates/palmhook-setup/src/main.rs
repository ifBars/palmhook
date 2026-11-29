//! `palmhook-setup.exe`: the console front end of the installer.

use std::io::{IsTerminal, Write};

use palmhook_setup::{Ctx, platform, source};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stdin = std::io::stdin();
    let interactive = stdin.is_terminal();
    let mut input = stdin.lock();
    let mut out = std::io::stdout();
    let default_url = std::env::var("PALMHOOK_SETUP_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| source::DEFAULT_URL.to_string());
    let mut ctx = Ctx {
        out: &mut out,
        input: &mut input,
        interactive,
        cwd: std::env::current_dir().unwrap_or_default(),
        exe_dir: std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf())),
        default_url,
        running: &platform::running,
        file_version: &platform::file_version,
        open_url: &platform::open_url,
    };
    let code = palmhook_setup::run(&args, &mut ctx);

    // Started by a double click or a drop, the window would close before the
    // result can be read.
    let quiet = args
        .iter()
        .any(|a| a == "--no-pause" || a == "--yes" || a == "-y");
    if interactive && !quiet && platform::owns_console() {
        let _ = write!(out, "\nPress Enter to close this window.");
        let _ = out.flush();
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    std::process::exit(code);
}
