use std::{
    env,
    error::Error,
    fs::File,
    io::{self, BufRead, Write},
    path::Path,
    process::ExitCode,
};

use palmhook_lua::{
    LuaHost, MenuFrame, MenuInput, ModBundle,
    preview::{DemoBackend, FRAME},
};

fn preview(path: &Path) -> Result<bool, Box<dyn Error>> {
    let bundle = if path == Path::new("-") {
        ModBundle::read(io::stdin().lock())?
    } else {
        ModBundle::read(File::open(path)?)?
    };
    println!("Single-player mod preview · demo backend");
    for skipped in bundle.skipped() {
        println!("Skipped {skipped}. This preview runs Lua packages.");
    }
    if bundle.lua_mod_count() == 0 {
        println!("Enable at least one Lua mod in Mod Manager and try again.");
        return Ok(false);
    }
    let mut host = LuaHost::new(bundle)?;
    let mut success = true;
    for report in host.tick(FRAME, &mut DemoBackend::default()) {
        match report.error {
            Some(error) => {
                println!("{}: {error}", report.id);
                success = false;
            }
            None => {
                println!("{} ran successfully.", report.id);
                for message in report.messages {
                    println!("  {message}");
                }
                if let Some(menu) = report.menu {
                    print_menu(&menu);
                }
            }
        }
    }
    Ok(success)
}

fn print_menu(menu: &MenuFrame) {
    println!("\n[ {} ]", menu.title);
    for (index, row) in menu.rows.iter().enumerate() {
        let cursor = if index == menu.selected { ">" } else { " " };
        println!("  {cursor} {row}");
    }
}

fn menu_preview(path: &Path, id: &str) -> Result<bool, Box<dyn Error>> {
    let bundle = ModBundle::read(File::open(path)?)?;
    let mut host = LuaHost::new(bundle)?;
    let mut backend = DemoBackend::default();
    let mut input = None;
    let mut stdin = io::stdin().lock();
    let mut line = String::new();

    loop {
        let report = host
            .tick_with_menu_input(FRAME, &mut backend, input.map(|input| (id, input)))
            .into_iter()
            .find(|report| report.id == id)
            .ok_or_else(|| format!("Enable the Lua package {id} and export a new bundle."))?;
        if let Some(error) = report.error {
            return Err(error.into());
        }
        match report.menu {
            Some(menu) => print_menu(&menu),
            None => println!("\n[ Menu closed ]"),
        }

        loop {
            print!("W/S move, Enter select, B back, M toggle, Q quit > ");
            io::stdout().flush()?;
            line.clear();
            if stdin.read_line(&mut line)? == 0 {
                return Ok(true);
            }
            input = match line.trim().to_ascii_lowercase().as_str() {
                "w" => Some(MenuInput::Up),
                "s" => Some(MenuInput::Down),
                "" | "enter" => Some(MenuInput::Select),
                "b" => Some(MenuInput::Back),
                "m" => Some(MenuInput::Toggle),
                "q" => return Ok(true),
                _ => continue,
            };
            break;
        }
        backend.advance();
    }
}

fn run() -> Result<bool, Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [command, path] if command == "preview" => preview(Path::new(path)),
        [command, path, id] if command == "menu" => menu_preview(
            Path::new(path),
            id.to_str().ok_or("Expected a UTF-8 package ID before opening the menu.")?,
        ),
        _ => Err("Usage: palmhook-lua preview <mod-bundle.zip|->\n       palmhook-lua menu <mod-bundle.zip> <package-id>".into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
