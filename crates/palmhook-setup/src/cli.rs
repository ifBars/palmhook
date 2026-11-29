//! The command line: arguments, questions and messages.
//!
//! Everything the program reads or prints goes through [`Ctx`], so tests run
//! the whole flow with their own input, output and process list.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use crate::detect::{self, Candidate, KNOWN_EXECUTABLES};
use crate::error::{Error, Result, code};
use crate::hash::sha256_file;
use crate::install::{self, LAUNCHER, MODS_DIR, State};
use crate::manifest::Manifest;
use crate::record::{self, Record};
use crate::request::Request;
use crate::source::{FolderSource, HttpSource, Source};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const HELP: &str = "\
palmhook-setup: adds Palmhook mod support beside your runtime.

Usage:
  palmhook-setup [options] [runtime folder or exe ...]

  With no folder, it looks in the current folder and beside palmhook-setup.exe,
  then asks. You can also drop the runtime folder or its exe onto
  palmhook-setup.exe. Running it again updates or repairs.

  It adds a Palmhook-enabled copy of the runtime's exe beside the original
  (for example scarlett-palmhook.exe), a mods folder with the bundled Lua
  companion and optional mod menu, and
  \"Play with Palmhook.cmd\". The original exe, the game files and the
  runtime's caches are never changed, and the game is never started.

Options:
  --from <folder>   Install from a release folder (runtimes.json and its files).
                    If runtimes.json is beside setup, it is used by default.
  --yes, -y         Ask nothing; act on every runtime found
  --dry-run         Show what would be done and change nothing
  --no-menu         Skip the bundled mod menu
  --with-menu       Include the bundled mod menu
  --status          Show what is installed and whether it is intact
  --uninstall       Remove what palmhook-setup installed; your own mods stay
  --request         Show the filled-in link to ask for support for a runtime
                    version Palmhook does not know yet
  --url <address>   Download from this address instead of the GitHub release
                    (also: the PALMHOOK_SETUP_URL variable)
  --no-pause        Do not wait for Enter before the window closes
  --help, --version

Exit codes: 0 done or nothing to do, 1 failed, 2 bad arguments or no runtime
found, 3 runtime version not known to Palmhook, 4 the runtime is running.
";

/// What the program talks to. `main.rs` fills it from the real console.
pub struct Ctx<'a> {
    pub out: &'a mut dyn Write,
    pub input: &'a mut dyn BufRead,
    /// A person is at the keyboard, so questions can be asked.
    pub interactive: bool,
    pub cwd: PathBuf,
    /// The folder palmhook-setup.exe is in.
    pub exe_dir: Option<PathBuf>,
    /// Where releases are downloaded from without `--url` or `--from`.
    pub default_url: String,
    /// Which of the given executables are running, by file name.
    pub running: &'a dyn Fn(&[PathBuf]) -> Vec<String>,
    pub file_version: &'a dyn Fn(&Path) -> Option<String>,
    pub open_url: &'a dyn Fn(&str) -> bool,
}

macro_rules! say {
    ($ctx:expr) => {{ let _ = writeln!($ctx.out); }};
    ($ctx:expr, $($arg:tt)*) => {{ let _ = writeln!($ctx.out, $($arg)*); }};
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Install,
    Status,
    Uninstall,
    Request,
    Help,
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub mode: Mode,
    pub yes: bool,
    pub dry_run: bool,
    pub menu: Option<bool>,
    pub no_pause: bool,
    pub from: Option<PathBuf>,
    pub url: Option<String>,
    pub paths: Vec<PathBuf>,
}

pub fn parse(args: &[String]) -> Result<Options> {
    let mut options = Options {
        mode: Mode::Install,
        yes: false,
        dry_run: false,
        menu: None,
        no_pause: false,
        from: None,
        url: None,
        paths: Vec::new(),
    };
    let mut modes: Vec<&str> = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| {
            args.next()
                .cloned()
                .ok_or_else(|| Error::usage(format!("{name} needs a value.")))
        };
        match arg.as_str() {
            "--yes" | "-y" => options.yes = true,
            "--dry-run" => options.dry_run = true,
            "--no-menu" | "--with-menu" => {
                let install_menu = arg == "--with-menu";
                if options
                    .menu
                    .is_some_and(|previous| previous != install_menu)
                {
                    return Err(Error::usage("Use --no-menu or --with-menu, not both."));
                }
                options.menu = Some(install_menu);
            }
            "--no-pause" => options.no_pause = true,
            "--from" => options.from = Some(detect::clean_path(&value("--from <folder>")?)),
            "--url" => options.url = Some(value("--url <address>")?),
            "--status" => {
                options.mode = Mode::Status;
                modes.push("--status");
            }
            "--uninstall" => {
                options.mode = Mode::Uninstall;
                modes.push("--uninstall");
            }
            "--request" => {
                options.mode = Mode::Request;
                modes.push("--request");
            }
            "--help" | "-h" | "/?" => {
                options.mode = Mode::Help;
                modes.push("--help");
            }
            "--version" | "-V" => {
                options.mode = Mode::Version;
                modes.push("--version");
            }
            other if other.starts_with("--") => {
                return Err(Error::usage(format!("Unknown option {other}.")));
            }
            path => {
                let path = detect::clean_path(path);
                if !path.as_os_str().is_empty() {
                    options.paths.push(path);
                }
            }
        }
    }
    modes.dedup();
    if modes.len() > 1 {
        return Err(Error::usage(format!(
            "Use only one of {}.",
            modes.join(", ")
        )));
    }
    if options.from.is_some() && options.url.is_some() {
        return Err(Error::usage("Use --from or --url, not both."));
    }
    if options.menu.is_some() && options.mode != Mode::Install {
        return Err(Error::usage(
            "--no-menu and --with-menu apply only to installation.",
        ));
    }
    Ok(options)
}

/// Runs the installer and returns the exit code.
pub fn run(args: &[String], ctx: &mut Ctx<'_>) -> i32 {
    let options = match parse(args) {
        Ok(options) => options,
        Err(error) => {
            say!(ctx, "{error}");
            say!(ctx, "Run palmhook-setup --help for the options.");
            return error.code;
        }
    };
    let result = match options.mode {
        Mode::Help => {
            say!(ctx, "{HELP}");
            Ok(code::OK)
        }
        Mode::Version => {
            say!(ctx, "palmhook-setup {VERSION}");
            Ok(code::OK)
        }
        Mode::Install => install(ctx, &options),
        Mode::Status => status(ctx, &options),
        Mode::Uninstall => uninstall(ctx, &options),
        Mode::Request => request(ctx, &options),
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            say!(ctx);
            say!(ctx, "{error}");
            error.code
        }
    }
}

fn absolute(ctx: &Ctx<'_>, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        ctx.cwd.join(path)
    }
}

/// Where to look, and whether to look into subfolders: what the player
/// named, or else the current folder and the installer's own.
fn places(ctx: &Ctx<'_>, options: &Options) -> Result<Vec<(PathBuf, bool)>> {
    if options.paths.is_empty() {
        let mut places = vec![(ctx.cwd.clone(), false)];
        places.extend(ctx.exe_dir.iter().map(|dir| (dir.clone(), false)));
        return Ok(places);
    }
    let mut places = Vec::new();
    for path in &options.paths {
        let path = absolute(ctx, path);
        if !path.exists() {
            return Err(Error::usage(format!("{} does not exist.", path.display())));
        }
        places.push((path, true));
    }
    Ok(places)
}

fn read_line(ctx: &mut Ctx<'_>) -> Option<String> {
    let _ = ctx.out.flush();
    let mut line = String::new();
    match ctx.input.read_line(&mut line) {
        Ok(read) if read > 0 => Some(line.trim().to_string()),
        _ => None,
    }
}

/// A numbered question. `None` when the input ends.
fn choose(ctx: &mut Ctx<'_>, question: &str, choices: &[String]) -> Option<usize> {
    loop {
        say!(ctx);
        say!(ctx, "{question}");
        for (index, choice) in choices.iter().enumerate() {
            say!(ctx, "  {}) {choice}", index + 1);
        }
        let _ = write!(ctx.out, "Type a number and press Enter: ");
        let answer = read_line(ctx)?;
        match answer.parse::<usize>() {
            Ok(number) if (1..=choices.len()).contains(&number) => return Some(number - 1),
            _ => say!(ctx, "Please type a number from 1 to {}.", choices.len()),
        }
    }
}

fn yes_no(ctx: &mut Ctx<'_>, question: &str, yes: &str, no: &str) -> bool {
    choose(ctx, question, &[yes.to_string(), no.to_string()]) == Some(0)
}

/// Questions need a person or `--yes`.
fn can_ask(ctx: &Ctx<'_>, options: &Options) -> Result<()> {
    if options.yes || ctx.interactive {
        return Ok(());
    }
    Err(Error::usage(
        "No one can be asked here (the input is not a console). Add --yes to go ahead without \
         questions, or --dry-run to only look.",
    ))
}

fn expected_names(names: &[String]) -> String {
    names.join(" or ")
}

fn find_runtimes(ctx: &mut Ctx<'_>, options: &Options, names: &[String]) -> Result<Vec<Candidate>> {
    let places = places(ctx, options)?;
    let found = detect::find_all(&places, names);
    if !found.is_empty() {
        return Ok(found);
    }
    let looked: Vec<String> = places
        .iter()
        .map(|(p, _)| p.display().to_string())
        .collect();
    say!(ctx);
    say!(ctx, "No runtime ({}) found in:", expected_names(names));
    for place in &looked {
        say!(ctx, "  {place}");
    }
    if options.yes || !ctx.interactive {
        return Err(Error::usage(
            "Give the runtime folder or its original executable: palmhook-setup <path>",
        ));
    }
    loop {
        say!(ctx);
        say!(
            ctx,
            "Where is your runtime? Type the folder that has {},",
            expected_names(names)
        );
        say!(
            ctx,
            "or drag that folder into this window, then press Enter."
        );
        let _ = write!(ctx.out, "Folder (empty to quit): ");
        let Some(answer) = read_line(ctx) else {
            return Err(Error::usage("No runtime folder given."));
        };
        let path = detect::clean_path(&answer);
        if path.as_os_str().is_empty() {
            return Err(Error::usage("No runtime folder given."));
        }
        let path = absolute(ctx, &path);
        let found = detect::find_all(&[(path.clone(), true)], names);
        if !found.is_empty() {
            return Ok(found);
        }
        say!(ctx, "No {} in {}.", expected_names(names), path.display());
    }
}

fn install(ctx: &mut Ctx<'_>, options: &Options) -> Result<i32> {
    say!(ctx, "Palmhook setup {VERSION}");
    let bundled = ctx.exe_dir.as_ref().filter(|folder| {
        options.url.is_none()
            && ctx.default_url == crate::source::DEFAULT_URL
            && folder.join(crate::manifest::FILE_NAME).is_file()
    });
    let source: Box<dyn Source> = match options.from.as_ref().or(bundled) {
        Some(folder) => Box::new(FolderSource::new(absolute(ctx, folder))),
        None => Box::new(HttpSource::new(
            options.url.as_deref().unwrap_or(&ctx.default_url),
        )),
    };
    say!(ctx, "Release source: {}", source.describe());
    let manifest = source.manifest()?;
    say!(
        ctx,
        "Palmhook {}: {} runtime build(s), {} mod(s).",
        manifest.palmhook,
        manifest.runtimes.len(),
        manifest.mods.len()
    );

    let names = manifest.executable_names();
    let mut found = find_runtimes(ctx, options, &names)?;
    for (index, candidate) in found.iter().enumerate() {
        if let Some(other) = found[..index].iter().find(|c| c.dir == candidate.dir) {
            return Err(Error::usage(format!(
                "{} has two runtimes ({} and {}). Give the exe you want, for example:\n  \
                 palmhook-setup \"{}\"",
                candidate.dir.display(),
                other.exe_name,
                candidate.exe_name,
                other.exe.display()
            )));
        }
    }
    if found.len() > 1 && !options.yes && ctx.interactive {
        let mut choices: Vec<String> = found.iter().map(|c| c.exe.display().to_string()).collect();
        choices.push("All of them".to_string());
        choices.push("Cancel".to_string());
        match choose(ctx, "Several runtimes were found. Which one?", &choices) {
            Some(index) if index < found.len() => found = vec![found.swap_remove(index)],
            Some(index) if index == found.len() => {}
            _ => {
                say!(ctx, "Cancelled. Nothing was changed.");
                return Ok(code::OK);
            }
        }
    }

    let mut worst = code::OK;
    for candidate in &found {
        say!(ctx);
        say!(ctx, "{}", candidate.exe.display());
        let result = install_one(ctx, options, &manifest, source.as_ref(), candidate);
        let code = result.unwrap_or_else(|error| {
            say!(ctx, "  {}", error.message.replace('\n', "\n  "));
            error.code
        });
        if worst == code::OK {
            worst = code;
        }
    }
    Ok(worst)
}

fn install_one(
    ctx: &mut Ctx<'_>,
    options: &Options,
    manifest: &Manifest,
    source: &dyn Source,
    candidate: &Candidate,
) -> Result<i32> {
    let sha256 = sha256_file(&candidate.exe)?;
    let Some(found) = manifest.identify(&candidate.exe_name, &sha256) else {
        refuse_unknown(ctx, options, Some(manifest), candidate, &sha256);
        return Ok(code::UNKNOWN_RUNTIME);
    };
    let entry = match found {
        crate::manifest::Match::Original(entry) | crate::manifest::Match::Enabled(entry) => entry,
    };
    let label = entry.label();
    say!(ctx, "  This is {label} (SHA-256 {}).", &sha256[..16]);
    if !entry.status.is_empty() {
        say!(ctx, "  Palmhook on this runtime: {}.", entry.status);
    }
    let mut menu = options.menu;
    if menu.is_none()
        && ctx.interactive
        && !options.yes
        && !options.dry_run
        && manifest
            .mods
            .iter()
            .any(|m| install::is_menu(&m.install_as))
    {
        let choices = [
            "Include the mod menu".to_string(),
            "Skip the mod menu".to_string(),
            "Keep the saved choice (include it on a new install)".to_string(),
            "Cancel".to_string(),
        ];
        menu = match choose(ctx, "Install the optional mod menu?", &choices) {
            Some(0) => Some(true),
            Some(1) => Some(false),
            Some(2) => None,
            _ => {
                say!(ctx, "  Cancelled. Nothing was changed.");
                return Ok(code::OK);
            }
        };
    }
    let plan = install::plan(
        candidate,
        &sha256,
        found,
        manifest,
        &source.describe(),
        menu,
    )?;
    if !plan.beside {
        say!(
            ctx,
            "  This exe already has Palmhook built in: only mods and the launcher are added."
        );
    }
    if plan.is_current() {
        say!(
            ctx,
            "  Palmhook {} is already installed and up to date. Nothing to do.",
            manifest.palmhook
        );
        say!(ctx, "  Start the game with \"{LAUNCHER}\" in that folder.");
        return Ok(code::OK);
    }
    let verb = if plan.had_record {
        "Update or repair"
    } else {
        "Install"
    };
    say!(ctx, "  {verb} Palmhook {}:", manifest.palmhook);
    install::describe(&plan, ctx.out);
    if plan.create_mods_dir {
        say!(ctx, "    {:<28} create", format!("{MODS_DIR}\\"));
    }
    say!(ctx, "  The original {} is not changed.", candidate.exe_name);
    if options.dry_run {
        say!(ctx, "  Dry run: nothing was changed.");
        return Ok(code::OK);
    }

    let names = vec![candidate.exe.clone(), plan.dir.join(&plan.starts)];
    if !wait_until_closed(ctx, options, &names) {
        return Ok(code::RUNNING);
    }
    if !options.yes {
        can_ask(ctx, options)?;
        if !yes_no(ctx, "Go ahead?", verb, "Cancel") {
            say!(ctx, "  Cancelled. Nothing was changed.");
            return Ok(code::OK);
        }
    }
    install::apply(&plan, source, ctx.out)?;

    say!(ctx);
    say!(ctx, "  Done. {label} is ready for mods.");
    say!(
        ctx,
        "    Start the game:  \"{LAUNCHER}\" (starts {}; arguments are passed on)",
        plan.starts
    );
    say!(
        ctx,
        "    Mods folder:     {}",
        plan.dir.join(MODS_DIR).display()
    );
    if plan.items.iter().any(|item| install::is_menu(&item.path)) {
        say!(
            ctx,
            "    Mod menu:        F4 in game, or RB + X on a controller"
        );
    }
    say!(
        ctx,
        "    Mods only read the game unless VI_COMPANION_MUTATION=1 is set at the start."
    );
    if !plan.entry.notes.is_empty() {
        say!(ctx, "  {}", plan.entry.notes);
    }
    if plan.beside {
        say!(
            ctx,
            "  The first start of a new build can show a black world for a while: it is"
        );
        say!(ctx, "  filling its GPU cache. See the Palmhook FAQ.");
    }
    Ok(code::OK)
}

/// False when the runtime is running and the player did not close it.
fn wait_until_closed(ctx: &mut Ctx<'_>, options: &Options, names: &[PathBuf]) -> bool {
    loop {
        let running = (ctx.running)(names);
        if running.is_empty() {
            return true;
        }
        say!(ctx);
        say!(
            ctx,
            "  {} is running from this folder. Close the game and the runtime first.",
            running.join(", ")
        );
        if options.yes || !ctx.interactive {
            say!(ctx, "  Nothing was changed.");
            return false;
        }
        if !yes_no(ctx, "Closed it?", "Yes, try again", "Cancel") {
            say!(ctx, "  Cancelled. Nothing was changed.");
            return false;
        }
    }
}

fn request_for(
    ctx: &Ctx<'_>,
    manifest: Option<&Manifest>,
    candidate: &Candidate,
    sha256: &str,
) -> (Request, Option<String>) {
    let file_version = (ctx.file_version)(&candidate.exe);
    // The repository is only a safe guess when every known build of this exe
    // name comes from the same one.
    let mut repos: Vec<&str> = manifest
        .map(|m| {
            m.runtimes
                .iter()
                .filter(|r| r.executable.eq_ignore_ascii_case(&candidate.exe_name))
                .map(|r| r.upstream.as_str())
                .collect()
        })
        .unwrap_or_default();
    repos.sort_unstable();
    repos.dedup();
    let request = Request {
        runtime: detect::runtime_guess(&candidate.exe_name).to_string(),
        repo: if repos.len() == 1 {
            repos[0].to_string()
        } else {
            String::new()
        },
        version: file_version.clone().unwrap_or_default(),
        sha256: sha256.to_string(),
        exe: candidate.exe_name.clone(),
    };
    (request, file_version)
}

fn print_identity(ctx: &mut Ctx<'_>, request: &Request, file_version: Option<&str>) {
    let runtime = if request.runtime.is_empty() {
        "unknown"
    } else {
        &request.runtime
    };
    say!(ctx, "    Runtime (by file name):  {runtime}");
    say!(ctx, "    File:                    {}", request.exe);
    say!(
        ctx,
        "    File version:            {}",
        file_version.unwrap_or("not recorded in the exe")
    );
    say!(ctx, "    SHA-256:                 {}", request.sha256);
}

fn refuse_unknown(
    ctx: &mut Ctx<'_>,
    options: &Options,
    manifest: Option<&Manifest>,
    candidate: &Candidate,
    sha256: &str,
) {
    let (request, file_version) = request_for(ctx, manifest, candidate, sha256);
    say!(
        ctx,
        "  Palmhook does not know this version of {} yet. Nothing was changed.",
        candidate.exe_name
    );
    print_identity(ctx, &request, file_version.as_deref());
    let known = manifest
        .map(|m| m.known_versions(&candidate.exe_name))
        .unwrap_or_default();
    if !known.is_empty() {
        say!(ctx, "    Supported in this release: {}", known.join(", "));
    }
    say!(
        ctx,
        "  Palmhook needs a build made for the exact runtime version, found by that SHA-256."
    );
    say!(
        ctx,
        "  If you just updated the runtime, a matching build may not be out yet."
    );
    say!(ctx, "  Ask for it here (the form is already filled in):");
    let url = request.url();
    say!(ctx, "    {url}");
    if ctx.interactive
        && !options.yes
        && !options.dry_run
        && yes_no(ctx, "Open that page in your browser?", "Yes", "No")
        && !(ctx.open_url)(&url)
    {
        say!(ctx, "  Could not open the browser. Copy the link above.");
    }
}

fn request(ctx: &mut Ctx<'_>, options: &Options) -> Result<i32> {
    let places = places(ctx, options)?;
    let mut names: Vec<String> = KNOWN_EXECUTABLES.iter().map(|n| n.to_string()).collect();
    for (path, _) in &places {
        if path.is_file()
            && let Some(name) = path.file_name().and_then(|name| name.to_str())
            && crate::manifest::plain_name(name, "exe")
        {
            names.push(name.to_ascii_lowercase());
        }
    }
    let found = detect::find_all(&places, &names);
    say!(
        ctx,
        "Ask for Palmhook support for a runtime, fork or version"
    );
    let mut first = None;
    for candidate in &found {
        let sha256 = sha256_file(&candidate.exe)?;
        let (request, file_version) = request_for(ctx, None, candidate, &sha256);
        say!(ctx);
        say!(ctx, "{}", candidate.exe.display());
        print_identity(ctx, &request, file_version.as_deref());
        say!(ctx, "  Filled-in request form:");
        let url = request.url();
        say!(ctx, "    {url}");
        first.get_or_insert(url);
    }
    if found.is_empty() {
        let url = Request::default().url();
        say!(ctx);
        say!(
            ctx,
            "No runtime exe found here, so the form is not filled in:"
        );
        say!(ctx, "  {url}");
        say!(
            ctx,
            "To fill it in: palmhook-setup --request <runtime folder or exe>"
        );
        first = Some(url);
    }
    say!(ctx);
    say!(
        ctx,
        "Add the runtime's repository and its version, tag or commit before you send it."
    );
    say!(
        ctx,
        "What we need and why: docs/install/request-a-runtime.md in the Palmhook repository."
    );
    if let Some(url) = first
        && ctx.interactive
        && !options.yes
        && !options.dry_run
        && !(ctx.open_url)(&url)
    {
        say!(ctx, "Could not open the browser. Copy the link above.");
    }
    Ok(code::OK)
}

/// Folders to report on or uninstall from: the named folders that hold an
/// install record, or else the folders of the runtimes found.
fn install_dirs(ctx: &mut Ctx<'_>, options: &Options) -> Result<Vec<PathBuf>> {
    let names: Vec<String> = KNOWN_EXECUTABLES.iter().map(|n| n.to_string()).collect();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for (place, deep) in places(ctx, options)? {
        let dir = if place.is_file() {
            place
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| ctx.cwd.clone())
        } else {
            place.clone()
        };
        let found: Vec<PathBuf> = if dir.join(record::FILE_NAME).is_file() {
            vec![dir]
        } else {
            detect::find(&place, &names, deep)
                .into_iter()
                .map(|c| c.dir)
                .collect()
        };
        for dir in found {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    if dirs.is_empty() {
        return Err(Error::usage(
            "No runtime folder found here. Give the folder, for example:\n  \
             palmhook-setup --status <runtime folder>",
        ));
    }
    Ok(dirs)
}

fn status(ctx: &mut Ctx<'_>, options: &Options) -> Result<i32> {
    let mut all_intact = true;
    for dir in install_dirs(ctx, options)? {
        say!(ctx, "{}", dir.display());
        let Some(record) = Record::read(&dir)? else {
            say!(
                ctx,
                "  Palmhook is not installed here (no {}).",
                record::FILE_NAME
            );
            say!(ctx);
            all_intact = false;
            continue;
        };
        say!(
            ctx,
            "  Palmhook {} for {} {}",
            record.palmhook,
            record.runtime.runtime,
            record.runtime.version
        );
        say!(
            ctx,
            "  Installed by {} from {}",
            record.installer,
            record.source
        );
        let mut intact = true;
        for (file, state) in install::states(&dir, &record)? {
            let state = match state {
                State::Intact => "ok",
                State::Changed => "CHANGED since install",
                State::Missing => "MISSING",
            };
            intact &= state == "ok";
            say!(ctx, "    {:<28} {state}", file.path);
        }
        let original = dir.join(&record.runtime.executable);
        let original_state = if !original.is_file() {
            "MISSING".to_string()
        } else {
            let sha256 = sha256_file(&original)?;
            if sha256 == record.runtime.original_sha256 {
                "unchanged".to_string()
            } else {
                format!(
                    "different from the installed-for version (now SHA-256 {})",
                    &sha256[..16]
                )
            }
        };
        say!(
            ctx,
            "  Original {}: {original_state}",
            record.runtime.executable
        );
        if original_state != "unchanged" {
            say!(
                ctx,
                "  The runtime was updated or removed: run palmhook-setup again to match it."
            );
            intact = false;
        }
        let others = install::other_mods(&dir, &record);
        if !others.is_empty() {
            say!(ctx, "  Your own mods: {}", others.join(", "));
        }
        if intact {
            say!(
                ctx,
                "  State: installed and intact. Start with \"{LAUNCHER}\"."
            );
        } else {
            say!(
                ctx,
                "  State: needs repair. Run palmhook-setup again in this folder."
            );
        }
        say!(ctx);
        all_intact &= intact;
    }
    Ok(if all_intact { code::OK } else { code::FAILED })
}

fn uninstall(ctx: &mut Ctx<'_>, options: &Options) -> Result<i32> {
    let mut worst = code::OK;
    for dir in install_dirs(ctx, options)? {
        say!(ctx, "{}", dir.display());
        let Some(record) = Record::read(&dir)? else {
            say!(
                ctx,
                "  Nothing here was installed by palmhook-setup (no {}).",
                record::FILE_NAME
            );
            continue;
        };
        let preview = install::uninstall(&dir, &record, true)?;
        say!(
            ctx,
            "  Remove Palmhook {} ({} {}):",
            record.palmhook,
            record.runtime.runtime,
            record.runtime.version
        );
        for path in &preview.removed {
            say!(ctx, "    {path:<28} remove");
        }
        for path in &preview.kept {
            say!(ctx, "    {path:<28} keep (changed since install)");
        }
        let others = install::other_mods(&dir, &record);
        if !others.is_empty() {
            say!(ctx, "    Your own mods stay: {}", others.join(", "));
        }
        say!(
            ctx,
            "  The original {} is not touched.",
            record.runtime.executable
        );
        if options.dry_run {
            say!(ctx, "  Dry run: nothing was changed.");
            continue;
        }
        let names = vec![
            dir.join(&record.runtime.executable),
            dir.join(&record.runtime.starts),
        ];
        if !wait_until_closed(ctx, options, &names) {
            worst = code::RUNNING;
            continue;
        }
        if !options.yes {
            can_ask(ctx, options)?;
            if !yes_no(ctx, "Go ahead?", "Uninstall", "Cancel") {
                say!(ctx, "  Cancelled. Nothing was changed.");
                continue;
            }
        }
        let done = install::uninstall(&dir, &record, false)?;
        let folder = if done.removed_mods_dir {
            " and the empty mods folder"
        } else {
            ""
        };
        say!(
            ctx,
            "  Removed {} file(s){folder}. Palmhook is uninstalled here.",
            done.removed.len()
        );
        if !done.kept.is_empty() {
            say!(
                ctx,
                "  Kept, because they changed since the install: {}",
                done.kept.join(", ")
            );
        }
    }
    Ok(worst)
}
