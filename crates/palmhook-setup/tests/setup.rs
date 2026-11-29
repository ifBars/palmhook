//! The installer end to end, on temporary folders with stand-in executables.
//!
//! Nothing here starts a runtime or needs the game. The "executables" are
//! small byte strings; the installer only ever hashes and copies them. The
//! download path runs against a local HTTP server in this process, because
//! the GitHub repository is not public yet: what is tested is the client, the
//! 404 handling and the hash check, not GitHub's redirects.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use palmhook_setup::error::code;
use palmhook_setup::hash::{sha256_bytes, sha256_file};
use palmhook_setup::manifest::{Manifest, ModEntry, RuntimeEntry};
use palmhook_setup::record::{Kind, Record};
use palmhook_setup::{Ctx, detect, request, run};

const ORIGINAL: &[u8] = b"MZ original scarlett 0.5.7";
const ENABLED: &[u8] = b"MZ scarlett 0.5.7 with palmhook";
const MENU: &[u8] = b"MZ palmhook menu";
const LAUNCHER: &str = "Play with Palmhook.cmd";

/// A folder under the temp directory, removed when the test ends.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir()
            .join("palmhook-setup-tests")
            .join(format!(
                "{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp folder");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn file(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        std::fs::write(&path, bytes).expect("write");
        path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn runtime_entry(name: &str, exe: &str, original: &[u8], enabled: Option<&[u8]>) -> RuntimeEntry {
    let stem = exe.trim_end_matches(".exe");
    RuntimeEntry {
        runtime: name.to_string(),
        version: "0.5.7".to_string(),
        upstream: format!("https://example.com/{name}"),
        upstream_commit: String::new(),
        executable: exe.to_string(),
        original_sha256: sha256_bytes(original),
        adapter: String::new(),
        asset: enabled.map(|_| format!("{stem}-0.5.7-palmhook.exe")),
        asset_sha256: enabled.map(sha256_bytes),
        install_as: enabled.map(|_| format!("{stem}-palmhook.exe")),
        env_prefix: String::new(),
        status: "verified-in-game".to_string(),
        notes: String::new(),
    }
}

fn mod_entry(file: &str, bytes: &[u8]) -> ModEntry {
    ModEntry {
        name: file.trim_end_matches(".dll").replace('_', "-"),
        version: "0.1.0".to_string(),
        asset: file.to_string(),
        asset_sha256: sha256_bytes(bytes),
        install_as: format!("mods/{file}"),
    }
}

/// The files of a release: `runtimes.json` and every asset it names.
fn release_files(
    palmhook: &str,
    runtimes: &[(RuntimeEntry, Option<&[u8]>)],
    mods: &[(&str, &[u8])],
) -> HashMap<String, Vec<u8>> {
    let mut files = HashMap::new();
    let manifest = Manifest {
        schema: 1,
        palmhook: palmhook.to_string(),
        runtimes: runtimes.iter().map(|(entry, _)| entry.clone()).collect(),
        mods: mods
            .iter()
            .map(|(file, bytes)| mod_entry(file, bytes))
            .collect(),
    };
    for (entry, enabled) in runtimes {
        if let (Some(asset), Some(bytes)) = (&entry.asset, enabled) {
            files.insert(asset.clone(), bytes.to_vec());
        }
    }
    for (file, bytes) in mods {
        files.insert(file.to_string(), bytes.to_vec());
    }
    files.insert(
        "runtimes.json".to_string(),
        serde_json::to_vec_pretty(&manifest).expect("manifest"),
    );
    files
}

fn release_folder(
    palmhook: &str,
    runtimes: &[(RuntimeEntry, Option<&[u8]>)],
    mods: &[(&str, &[u8])],
) -> Temp {
    let folder = Temp::new("release");
    for (name, bytes) in release_files(palmhook, runtimes, mods) {
        folder.file(&name, &bytes);
    }
    folder
}

/// The usual release: ScarlettPort 0.5.7 and the mod menu.
fn scarlett_release() -> Temp {
    release_folder(
        "0.1.0",
        &[(
            runtime_entry("ScarlettPort", "scarlett.exe", ORIGINAL, Some(ENABLED)),
            Some(ENABLED),
        )],
        &[("palmhook_menu.dll", MENU)],
    )
}

/// A runtime folder with an original `scarlett.exe` and something of the
/// runtime's own that must never be touched.
fn scarlett_folder() -> Temp {
    let folder = Temp::new("runtime");
    folder.file("scarlett.exe", ORIGINAL);
    folder.file("D3D12/D3D12Core.dll", b"agility");
    folder
}

struct Run<'a> {
    cwd: &'a Path,
    input: &'a str,
    interactive: bool,
    /// Process names reported as running, for the first `running_for` checks.
    running: &'a [&'a str],
    running_for: usize,
}

impl<'a> Run<'a> {
    fn new(cwd: &'a Path) -> Self {
        Self {
            cwd,
            input: "",
            interactive: false,
            running: &[],
            running_for: usize::MAX,
        }
    }

    /// Runs the installer; returns the exit code, what it printed and the
    /// links it opened.
    fn go(&self, args: &[&str]) -> (i32, String, Vec<String>) {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let mut out = Vec::new();
        let mut input = Cursor::new(self.input.as_bytes().to_vec());
        let checks = Cell::new(0usize);
        let opened = RefCell::new(Vec::new());
        let running = |paths: &[PathBuf]| {
            let names: Vec<String> = paths
                .iter()
                .map(|p| {
                    p.file_name()
                        .expect("a file")
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            checks.set(checks.get() + 1);
            if checks.get() > self.running_for {
                return Vec::new();
            }
            self.running
                .iter()
                .filter(|r| names.iter().any(|n| n.eq_ignore_ascii_case(r)))
                .map(|r| r.to_string())
                .collect()
        };
        let open_url = |url: &str| {
            opened.borrow_mut().push(url.to_string());
            true
        };
        let mut ctx = Ctx {
            out: &mut out,
            input: &mut input,
            interactive: self.interactive,
            cwd: self.cwd.to_path_buf(),
            exe_dir: None,
            // Never the real address: a test that forgets --from or --url fails fast.
            default_url: "http://127.0.0.1:9".to_string(),
            running: &running,
            file_version: &|_| None,
            open_url: &open_url,
        };
        let code = run(&args, &mut ctx);
        (
            code,
            String::from_utf8(out).expect("utf-8 output"),
            opened.into_inner(),
        )
    }
}

fn s(path: &Path) -> &str {
    path.to_str().expect("utf-8 path")
}

/// Every file under a folder, relative, with forward slashes, sorted.
fn tree(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("read_dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path.strip_prefix(root).expect("under root");
                out.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn install(runtime: &Temp, release: &Temp) -> String {
    let (code, out, _) =
        Run::new(runtime.path()).go(&["--from", s(release.path()), "--yes", s(runtime.path())]);
    assert_eq!(code, code::OK, "{out}");
    out
}

const INSTALLED: [&str; 6] = [
    "D3D12/D3D12Core.dll",
    LAUNCHER,
    "mods/palmhook_menu.dll",
    "palmhook-install.json",
    "scarlett-palmhook.exe",
    "scarlett.exe",
];

#[test]
fn detects_by_folder_exe_subfolder_and_enabled_exe() {
    let root = Temp::new("detect");
    let exe = root.file("games/ScarlettPort/Scarlett.exe", ORIGINAL);
    let enabled = root.file("games/ScarlettPort/scarlett-palmhook.exe", ENABLED);
    root.file("games/VIctory/victory.exe", b"v");
    root.file("games/other/tool.exe", b"t");
    let names: Vec<String> = detect::KNOWN_EXECUTABLES
        .iter()
        .map(|n| n.to_string())
        .collect();
    let runtime = root.path().join("games").join("ScarlettPort");

    let by_folder = detect::find(&runtime, &names, false);
    assert_eq!(by_folder.len(), 1);
    assert_eq!(by_folder[0].exe_name, "Scarlett.exe");
    assert_eq!(by_folder[0].dir, runtime);

    assert_eq!(detect::find(&exe, &names, false), by_folder);
    // The enabled build or any other file in the folder leads to the original.
    assert_eq!(detect::find(&enabled, &names, false), by_folder);

    let games = root.path().join("games");
    assert!(detect::find(&games, &names, false).is_empty());
    let deep: Vec<String> = detect::find(&games, &names, true)
        .into_iter()
        .map(|c| c.exe_name)
        .collect();
    assert_eq!(deep, ["Scarlett.exe", "victory.exe"]);
    // Subfolders of subfolders are not searched.
    assert!(detect::find(root.path(), &names, true).is_empty());
}

#[test]
fn installs_from_a_release_folder() {
    let (runtime, release) = (scarlett_folder(), scarlett_release());
    let out = install(&runtime, &release);
    assert!(out.contains("This is ScarlettPort 0.5.7"), "{out}");
    assert!(out.contains("ready for mods"), "{out}");

    assert_eq!(tree(runtime.path()), INSTALLED);
    let read = |name: &str| std::fs::read(runtime.path().join(name)).expect(name);
    assert_eq!(
        read("scarlett.exe"),
        ORIGINAL,
        "the original is never changed"
    );
    assert_eq!(read("scarlett-palmhook.exe"), ENABLED);
    assert_eq!(read("mods/palmhook_menu.dll"), MENU);
    let launcher = String::from_utf8(read(LAUNCHER)).expect("text");
    assert!(
        launcher.contains("\"%~dp0scarlett-palmhook.exe\" %*\r\n"),
        "{launcher}"
    );

    let record = Record::read(runtime.path())
        .expect("readable")
        .expect("written");
    assert_eq!(record.palmhook, "0.1.0");
    assert_eq!(record.runtime.runtime, "ScarlettPort");
    assert_eq!(record.runtime.executable, "scarlett.exe");
    assert_eq!(record.runtime.original_sha256, sha256_bytes(ORIGINAL));
    assert_eq!(record.runtime.starts, "scarlett-palmhook.exe");
    assert!(record.created_mods_dir);
    let kinds: Vec<(&str, Kind)> = record
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("scarlett-palmhook.exe", Kind::Runtime),
            ("mods/palmhook_menu.dll", Kind::Mod),
            (LAUNCHER, Kind::Launcher),
        ]
    );
    for file in &record.files {
        let on_disk = sha256_file(&runtime.path().join(&file.path)).expect("hash");
        assert_eq!(on_disk, file.sha256, "{}", file.path);
    }
}

#[test]
fn second_run_changes_nothing() {
    let (runtime, release) = (scarlett_folder(), scarlett_release());
    install(&runtime, &release);
    let stamp = |name: &str| {
        let meta = std::fs::metadata(runtime.path().join(name)).expect(name);
        (meta.modified().expect("mtime"), meta.len())
    };
    let before: Vec<_> = INSTALLED.iter().map(|name| stamp(name)).collect();
    let record = std::fs::read(runtime.path().join("palmhook-install.json")).expect("record");

    let out = install(&runtime, &release);
    assert!(
        out.contains("already installed and up to date. Nothing to do."),
        "{out}"
    );
    assert!(!out.contains("Getting"), "{out}");
    assert_eq!(tree(runtime.path()), INSTALLED);
    assert_eq!(
        before,
        INSTALLED.iter().map(|name| stamp(name)).collect::<Vec<_>>()
    );
    assert_eq!(
        record,
        std::fs::read(runtime.path().join("palmhook-install.json")).expect("record")
    );
}

#[test]
fn update_replaces_our_files_and_keeps_the_players() {
    let runtime = scarlett_folder();
    let entry = runtime_entry("ScarlettPort", "scarlett.exe", ORIGINAL, Some(ENABLED));
    let first = release_folder(
        "0.1.0",
        &[(entry, Some(ENABLED))],
        &[
            ("palmhook_menu.dll", MENU),
            ("palmhook_old.dll", b"dropped later"),
        ],
    );
    install(&runtime, &first);
    runtime.file("mods/my_mod.dll", b"the player's own mod");

    let new_exe: &[u8] = b"MZ scarlett 0.5.7 with palmhook 0.2.0";
    let second = release_folder(
        "0.2.0",
        &[(
            runtime_entry("ScarlettPort", "scarlett.exe", ORIGINAL, Some(new_exe)),
            Some(new_exe),
        )],
        &[
            ("palmhook_menu.dll", b"MZ menu 0.2.0"),
            ("palmhook_lua.dll", b"MZ lua"),
        ],
    );
    let out = install(&runtime, &second);
    assert!(out.contains("Update or repair Palmhook 0.2.0"), "{out}");
    assert!(out.contains("Updated scarlett-palmhook.exe"), "{out}");
    assert!(out.contains("Removed mods/palmhook_old.dll"), "{out}");

    let read = |name: &str| std::fs::read(runtime.path().join(name)).expect(name);
    assert_eq!(read("scarlett-palmhook.exe"), new_exe);
    assert_eq!(read("mods/palmhook_menu.dll"), b"MZ menu 0.2.0");
    assert_eq!(read("mods/palmhook_lua.dll"), b"MZ lua");
    assert_eq!(read("mods/my_mod.dll"), b"the player's own mod");
    assert_eq!(read("scarlett.exe"), ORIGINAL);
    assert!(!runtime.path().join("mods/palmhook_old.dll").exists());
    assert!(
        !tree(runtime.path()).iter().any(|f| f.ends_with(".bak")),
        "an update keeps no backups"
    );
    let record = Record::read(runtime.path())
        .expect("readable")
        .expect("written");
    assert_eq!(record.palmhook, "0.2.0");
    assert!(record.file("mods/palmhook_old.dll").is_none());
    assert!(record.file("mods/palmhook_lua.dll").is_some());
}

#[test]
fn repair_restores_missing_files_and_backs_up_foreign_ones() {
    let (runtime, release) = (scarlett_folder(), scarlett_release());
    install(&runtime, &release);
    std::fs::remove_file(runtime.path().join("mods/palmhook_menu.dll")).expect("remove");
    runtime.file("scarlett-palmhook.exe", b"something the player built");

    let out = install(&runtime, &release);
    assert!(out.contains("kept as .bak"), "{out}");
    let read = |name: &str| std::fs::read(runtime.path().join(name)).expect(name);
    assert_eq!(read("mods/palmhook_menu.dll"), MENU);
    assert_eq!(read("scarlett-palmhook.exe"), ENABLED);
    assert_eq!(
        read("scarlett-palmhook.exe.bak"),
        b"something the player built"
    );

    // A file that was there before any install is also kept.
    let fresh = scarlett_folder();
    fresh.file("mods/palmhook_menu.dll", b"a menu the player built");
    install(&fresh, &release);
    let kept = std::fs::read(fresh.path().join("mods/palmhook_menu.dll.bak")).expect("backup");
    assert_eq!(kept, b"a menu the player built");
    let record = Record::read(fresh.path())
        .expect("readable")
        .expect("written");
    assert!(!record.created_mods_dir, "the mods folder was the player's");
}

#[test]
fn unknown_version_is_refused_with_a_filled_in_request() {
    let release = scarlett_release();
    let runtime = Temp::new("runtime");
    let unknown: &[u8] = b"MZ scarlett 0.5.8, not in the manifest";
    runtime.file("scarlett.exe", unknown);

    let (code, out, opened) =
        Run::new(runtime.path()).go(&["--from", s(release.path()), "--yes", s(runtime.path())]);
    assert_eq!(code, code::UNKNOWN_RUNTIME, "{out}");
    let sha256 = sha256_bytes(unknown);
    assert!(out.contains("does not know this version of scarlett.exe yet. Nothing was changed."));
    assert!(
        out.contains(&format!("SHA-256:                 {sha256}")),
        "{out}"
    );
    assert!(
        out.contains("Runtime (by file name):  ScarlettPort"),
        "{out}"
    );
    assert!(
        out.contains("File version:            not recorded in the exe"),
        "{out}"
    );
    assert!(
        out.contains("Supported in this release: ScarlettPort 0.5.7"),
        "{out}"
    );
    let link = format!(
        "https://github.com/ifBars/palmhook/issues/new?template=runtime-request.yml\
         &title=%5Bruntime%5D%20ScarlettPort&runtime=ScarlettPort\
         &repo=https%3A%2F%2Fexample.com%2FScarlettPort&sha256={sha256}&exe=scarlett.exe"
    );
    assert!(out.contains(&link), "{out}");
    assert!(opened.is_empty(), "--yes never opens a browser");
    assert_eq!(tree(runtime.path()), ["scarlett.exe"]);

    // At a console, the player is offered the page.
    let mut at_console = Run::new(runtime.path());
    at_console.interactive = true;
    at_console.input = "1\n";
    let (code, _, opened) = at_console.go(&["--from", s(release.path())]);
    assert_eq!(code, code::UNKNOWN_RUNTIME);
    assert_eq!(opened, [link]);
}

#[test]
fn request_prints_the_link_and_matches_the_issue_form() {
    let runtime = scarlett_folder();
    let (code, out, _) = Run::new(runtime.path()).go(&["--request"]);
    assert_eq!(code, code::OK, "{out}");
    assert!(
        out.contains(&format!(
            "&sha256={}&exe=scarlett.exe",
            sha256_bytes(ORIGINAL)
        )),
        "{out}"
    );

    runtime.file("New Fork.exe", b"MZ custom fork");
    let custom = runtime.path().join("New Fork.exe");
    let (code, out, _) = Run::new(runtime.path()).go(&["--request", s(&custom)]);
    assert_eq!(code, code::OK, "{out}");
    assert!(
        out.contains(&format!(
            "&sha256={}&exe=New%20Fork.exe",
            sha256_bytes(b"MZ custom fork")
        )),
        "{out}"
    );
    assert!(!out.contains("&exe=scarlett.exe"), "{out}");

    let empty = Temp::new("empty");
    let (code, out, _) = Run::new(empty.path()).go(&["--request"]);
    assert_eq!(code, code::OK);
    assert!(
        out.contains("issues/new?template=runtime-request.yml\n"),
        "{out}"
    );

    // The link fills fields by id, so the ids must exist in the form.
    let form = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.github/ISSUE_TEMPLATE")
        .join(request::TEMPLATE);
    let form = std::fs::read_to_string(&form).expect("the issue form");
    for id in request::FIELD_IDS {
        assert!(
            form.contains(&format!("    id: {id}\n")),
            "the form has no field with id {id}"
        );
    }
}

#[test]
fn uninstall_removes_only_unchanged_recorded_files() {
    let (runtime, release) = (scarlett_folder(), scarlett_release());
    install(&runtime, &release);
    runtime.file("mods/my_mod.dll", b"the player's own mod");
    runtime.file("mods/my_mod.toml", b"settings");
    runtime.file(LAUNCHER, b"@echo off\r\nrem edited by the player\r\n");

    let (code, out, _) = Run::new(runtime.path()).go(&["--uninstall", "--yes"]);
    assert_eq!(code, code::OK, "{out}");
    assert!(out.contains("Your own mods stay: my_mod.dll"), "{out}");
    assert!(out.contains(&format!(
        "Kept, because they changed since the install: {LAUNCHER}"
    )));
    assert_eq!(
        tree(runtime.path()),
        [
            "D3D12/D3D12Core.dll",
            LAUNCHER,
            "mods/my_mod.dll",
            "mods/my_mod.toml",
            "scarlett.exe"
        ]
    );
    assert_eq!(
        std::fs::read(runtime.path().join("scarlett.exe")).expect("original"),
        ORIGINAL
    );

    // Nothing left to uninstall: said plainly, and still a success.
    let (code, out, _) = Run::new(runtime.path()).go(&["--uninstall", "--yes"]);
    assert_eq!(code, code::OK);
    assert!(
        out.contains("Nothing here was installed by palmhook-setup"),
        "{out}"
    );

    // With nothing of the player's in it, the mods folder goes too.
    let clean = scarlett_folder();
    install(&clean, &release);
    let (code, out, _) = Run::new(clean.path()).go(&["--uninstall", "--dry-run"]);
    assert_eq!(code, code::OK, "{out}");
    assert_eq!(tree(clean.path()), INSTALLED, "a dry run removes nothing");
    let (code, out, _) = Run::new(clean.path()).go(&["--uninstall", "--yes"]);
    assert_eq!(code, code::OK, "{out}");
    assert!(
        out.contains("Removed 3 file(s) and the empty mods folder"),
        "{out}"
    );
    assert_eq!(tree(clean.path()), ["D3D12/D3D12Core.dll", "scarlett.exe"]);
    assert!(!clean.path().join("mods").exists());
}

#[test]
fn asset_with_the_wrong_hash_installs_nothing() {
    let (runtime, release) = (scarlett_folder(), scarlett_release());
    release.file("palmhook_menu.dll", b"MZ tampered or truncated");

    let (code, out, _) =
        Run::new(runtime.path()).go(&["--from", s(release.path()), "--yes", s(runtime.path())]);
    assert_eq!(code, code::FAILED, "{out}");
    assert!(
        out.contains("palmhook_menu.dll does not match its SHA-256"),
        "{out}"
    );
    assert!(
        out.contains(&format!("expected {}", sha256_bytes(MENU))),
        "{out}"
    );
    assert!(out.contains("Nothing was changed."), "{out}");
    // Not even the enabled exe, whose own hash was right, and no leftovers.
    assert_eq!(
        tree(runtime.path()),
        ["D3D12/D3D12Core.dll", "scarlett.exe"]
    );
    assert!(!runtime.path().join("mods").exists());

    // An asset the release lists but lacks fails the same way.
    std::fs::remove_file(release.path().join("palmhook_menu.dll")).expect("remove");
    let (code, out, _) =
        Run::new(runtime.path()).go(&["--from", s(release.path()), "--yes", s(runtime.path())]);
    assert_eq!(code, code::FAILED, "{out}");
    assert!(
        out.contains("lists palmhook_menu.dll but does not have it"),
        "{out}"
    );
    assert_eq!(
        tree(runtime.path()),
        ["D3D12/D3D12Core.dll", "scarlett.exe"]
    );
}

#[test]
fn dry_run_changes_nothing() {
    let (runtime, release) = (scarlett_folder(), scarlett_release());
    let (code, out, _) =
        Run::new(runtime.path()).go(&["--from", s(release.path()), "--dry-run", s(runtime.path())]);
    assert_eq!(code, code::OK, "{out}");
    assert!(out.contains("scarlett-palmhook.exe        add"), "{out}");
    assert!(out.contains("mods/palmhook_menu.dll       add"), "{out}");
    assert!(out.contains("Dry run: nothing was changed."), "{out}");
    assert_eq!(
        tree(runtime.path()),
        ["D3D12/D3D12Core.dll", "scarlett.exe"]
    );
    assert!(!runtime.path().join("mods").exists());
}

#[test]
fn running_runtime_stops_the_install_until_it_is_closed() {
    let (runtime, release) = (scarlett_folder(), scarlett_release());
    let mut busy = Run::new(runtime.path());
    busy.running = &["SCARLETT.EXE"];
    let (code, out, _) = busy.go(&["--from", s(release.path()), "--yes"]);
    assert_eq!(code, code::RUNNING, "{out}");
    assert!(out.contains(
        "SCARLETT.EXE is running from this folder. Close the game and the runtime first."
    ));
    assert_eq!(
        tree(runtime.path()),
        ["D3D12/D3D12Core.dll", "scarlett.exe"]
    );

    // At a console: include the menu, retry after closing the runtime, then install.
    busy.interactive = true;
    busy.running_for = 1;
    busy.input = "1\n1\n1\n";
    let (code, out, _) = busy.go(&["--from", s(release.path())]);
    assert_eq!(code, code::OK, "{out}");
    assert_eq!(tree(runtime.path()), INSTALLED);

    // The same for uninstall, with the enabled build running.
    let mut playing = Run::new(runtime.path());
    playing.running = &["scarlett-palmhook.exe"];
    let (code, out, _) = playing.go(&["--uninstall", "--yes"]);
    assert_eq!(code, code::RUNNING, "{out}");
    assert_eq!(tree(runtime.path()), INSTALLED);
}

#[test]
fn asks_for_the_folder_and_for_the_go_ahead() {
    let (runtime, release) = (scarlett_folder(), scarlett_release());
    let elsewhere = Temp::new("elsewhere");
    let mut at_console = Run::new(elsewhere.path());
    at_console.interactive = true;

    // A wrong folder first, then the dragged (quoted) one, the menu and "Install".
    let input = format!("{}\n\"{}\"\n1\n1\n", s(elsewhere.path()), s(runtime.path()));
    at_console.input = &input;
    let (code, out, _) = at_console.go(&["--from", s(release.path())]);
    assert_eq!(code, code::OK, "{out}");
    assert!(out.contains("Where is your runtime?"), "{out}");
    assert!(out.contains("  1) Install\n  2) Cancel\n"), "{out}");
    assert_eq!(tree(runtime.path()), INSTALLED);

    // "Cancel" changes nothing.
    let other = scarlett_folder();
    let mut cancelling = Run::new(other.path());
    cancelling.interactive = true;
    cancelling.input = "1\nx\n2\n";
    let (code, out, _) = cancelling.go(&["--from", s(release.path())]);
    assert_eq!(code, code::OK, "{out}");
    assert!(out.contains("Please type a number from 1 to 2."), "{out}");
    assert!(out.contains("Cancelled. Nothing was changed."), "{out}");
    assert_eq!(tree(other.path()), ["D3D12/D3D12Core.dll", "scarlett.exe"]);

    // No console and no --yes: refuse instead of guessing.
    let (code, out, _) = Run::new(other.path()).go(&["--from", s(release.path())]);
    assert_eq!(code, code::USAGE, "{out}");
    assert!(out.contains("Add --yes"), "{out}");
    assert_eq!(tree(other.path()), ["D3D12/D3D12Core.dll", "scarlett.exe"]);

    // Nowhere to look and no one to ask.
    let (code, out, _) = Run::new(elsewhere.path()).go(&["--from", s(release.path()), "--yes"]);
    assert_eq!(code, code::USAGE, "{out}");
    assert!(
        out.contains(
            "No runtime (scarlett.exe or scarlettport-runtime.exe or victory.exe) found in:"
        ),
        "{out}"
    );
}

#[test]
fn status_reports_intact_changed_and_missing() {
    let (runtime, release) = (scarlett_folder(), scarlett_release());
    let (code, out, _) = Run::new(runtime.path()).go(&["--status"]);
    assert_eq!(code, code::FAILED, "{out}");
    assert!(out.contains("Palmhook is not installed here"), "{out}");

    install(&runtime, &release);
    runtime.file("mods/my_mod.dll", b"mine");
    let (code, out, _) = Run::new(runtime.path()).go(&["--status"]);
    assert_eq!(code, code::OK, "{out}");
    assert!(
        out.contains("Palmhook 0.1.0 for ScarlettPort 0.5.7"),
        "{out}"
    );
    assert!(out.contains("scarlett-palmhook.exe        ok"), "{out}");
    assert!(out.contains("Original scarlett.exe: unchanged"), "{out}");
    assert!(out.contains("Your own mods: my_mod.dll"), "{out}");
    assert!(out.contains("State: installed and intact."), "{out}");

    std::fs::remove_file(runtime.path().join("mods/palmhook_menu.dll")).expect("remove");
    runtime.file("scarlett-palmhook.exe", b"changed");
    runtime.file("scarlett.exe", b"the runtime updated itself");
    let (code, out, _) = Run::new(runtime.path()).go(&["--status", s(runtime.path())]);
    assert_eq!(code, code::FAILED, "{out}");
    assert!(
        out.contains("scarlett-palmhook.exe        CHANGED since install"),
        "{out}"
    );
    assert!(
        out.contains("mods/palmhook_menu.dll       MISSING"),
        "{out}"
    );
    assert!(out.contains("Original scarlett.exe: different from the installed-for version"));
    assert!(out.contains("State: needs repair."), "{out}");
}

#[test]
fn installs_into_every_runtime_found_with_yes() {
    let root = Temp::new("several");
    root.file("ScarlettPort/scarlett.exe", ORIGINAL);
    root.file("VIctory-NVIDIA/victory.exe", b"MZ victory original");
    root.file("Newer/scarlett.exe", b"MZ unknown scarlett");
    let enabled_victory: &[u8] = b"MZ victory with palmhook";
    let release = release_folder(
        "0.1.0",
        &[
            (
                runtime_entry("ScarlettPort", "scarlett.exe", ORIGINAL, Some(ENABLED)),
                Some(ENABLED),
            ),
            (
                runtime_entry(
                    "VIctory-NVIDIA",
                    "victory.exe",
                    b"MZ victory original",
                    Some(enabled_victory),
                ),
                Some(enabled_victory),
            ),
        ],
        &[("palmhook_menu.dll", MENU)],
    );
    let (code, out, _) =
        Run::new(root.path()).go(&["--from", s(release.path()), "--yes", s(root.path())]);
    // The known ones are installed; the unknown one decides the exit code.
    assert_eq!(code, code::UNKNOWN_RUNTIME, "{out}");
    assert_eq!(
        tree(root.path()),
        [
            "Newer/scarlett.exe",
            "ScarlettPort/Play with Palmhook.cmd",
            "ScarlettPort/mods/palmhook_menu.dll",
            "ScarlettPort/palmhook-install.json",
            "ScarlettPort/scarlett-palmhook.exe",
            "ScarlettPort/scarlett.exe",
            "VIctory-NVIDIA/Play with Palmhook.cmd",
            "VIctory-NVIDIA/mods/palmhook_menu.dll",
            "VIctory-NVIDIA/palmhook-install.json",
            "VIctory-NVIDIA/victory-palmhook.exe",
            "VIctory-NVIDIA/victory.exe",
        ]
    );
    let launcher = std::fs::read_to_string(root.path().join("VIctory-NVIDIA").join(LAUNCHER));
    assert!(
        launcher
            .expect("launcher")
            .contains("\"%~dp0victory-palmhook.exe\" %*")
    );

    // At a console the player picks one of the three, all of them, or cancels.
    let mut at_console = Run::new(root.path());
    at_console.interactive = true;
    at_console.input = "5\n";
    let (code, out, _) = at_console.go(&["--from", s(release.path()), s(root.path())]);
    assert_eq!(code, code::OK, "{out}");
    assert!(
        out.contains("Several runtimes were found. Which one?"),
        "{out}"
    );
    assert!(out.contains("  4) All of them\n  5) Cancel\n"), "{out}");
}

#[test]
fn optional_menu_can_be_skipped_added_and_removed_without_affecting_other_mods() {
    let runtime = scarlett_folder();
    let lua = b"MZ Lua companion";
    let release = release_folder(
        "0.1.0",
        &[(
            runtime_entry("ScarlettPort", "scarlett.exe", ORIGINAL, Some(ENABLED)),
            Some(ENABLED),
        )],
        &[("palmhook_menu.dll", MENU), ("palmhook_lua.dll", lua)],
    );
    runtime.file("mods/custom.dll", b"MZ custom");
    let menu = runtime.path().join("mods/palmhook_menu.dll");
    let mut console = Run::new(runtime.path());
    console.interactive = true;
    console.input = "2\n1\n";
    let (result, out, _) = console.go(&["--from", s(release.path())]);
    assert_eq!(result, code::OK, "{out}");
    assert!(out.contains("Install the optional mod menu?"), "{out}");
    assert!(!out.contains("Mod menu:        F4"), "{out}");
    assert!(!menu.exists());

    let unattended = Run::new(runtime.path());
    for (flag, expected) in [
        (None, false),
        (Some("--with-menu"), true),
        (Some("--no-menu"), false),
    ] {
        let mut args = vec!["--from", s(release.path()), "--yes"];
        args.extend(flag);
        let (result, out, _) = unattended.go(&args);
        assert_eq!(result, code::OK, "{out}");
        assert_eq!(menu.exists(), expected, "{out}");
        assert_eq!(
            std::fs::read(runtime.path().join("mods/palmhook_lua.dll")).unwrap(),
            lua
        );
        assert_eq!(
            std::fs::read(runtime.path().join("mods/custom.dll")).unwrap(),
            b"MZ custom"
        );
    }

    // A menu supplied by the player is outside the installer record.
    runtime.file("mods/palmhook_menu.dll", b"MZ player menu");
    let (result, out, _) = unattended.go(&["--from", s(release.path()), "--yes", "--no-menu"]);
    assert_eq!(result, code::OK, "{out}");
    assert_eq!(std::fs::read(menu).unwrap(), b"MZ player menu");
}

#[test]
fn runtime_with_palmhook_built_in_gets_only_mods_and_the_launcher() {
    let runtime = Temp::new("builtin");
    runtime.file("victory.exe", b"MZ a fork that merged the adapter");
    let release = release_folder(
        "0.1.0",
        &[(
            runtime_entry(
                "SomeFork",
                "victory.exe",
                b"MZ a fork that merged the adapter",
                None,
            ),
            None,
        )],
        &[("palmhook_menu.dll", MENU)],
    );
    let out = install(&runtime, &release);
    assert!(out.contains("already has Palmhook built in"), "{out}");
    assert_eq!(
        tree(runtime.path()),
        [
            LAUNCHER,
            "mods/palmhook_menu.dll",
            "palmhook-install.json",
            "victory.exe"
        ]
    );
    let launcher = std::fs::read_to_string(runtime.path().join(LAUNCHER)).expect("launcher");
    assert!(launcher.contains("\"%~dp0victory.exe\" %*"), "{launcher}");

    let (code, out, _) = Run::new(runtime.path()).go(&["--uninstall", "--yes"]);
    assert_eq!(code, code::OK, "{out}");
    assert_eq!(tree(runtime.path()), ["victory.exe"]);
}

#[test]
fn bad_arguments_and_manifests_are_refused() {
    let runtime = scarlett_folder();
    let run = Run::new(runtime.path());
    let (code, out, _) = run.go(&["--frm", "x"]);
    assert_eq!(code, code::USAGE);
    assert!(out.contains("Unknown option --frm."), "{out}");
    assert_eq!(run.go(&["--status", "--uninstall"]).0, code::USAGE);
    assert_eq!(run.go(&["--from"]).0, code::USAGE);
    assert_eq!(
        run.go(&["--yes", "no-such-folder", "--from", "x"]).0,
        code::FAILED
    );
    let (code, out, _) = run.go(&["--help"]);
    assert_eq!(code, code::OK);
    assert!(out.contains("--uninstall"), "{out}");

    let not_a_release = Temp::new("not-a-release");
    let (code, out, _) = run.go(&["--from", s(not_a_release.path()), "--yes"]);
    assert_eq!(code, code::FAILED);
    assert!(out.contains("is not a Palmhook release folder"), "{out}");

    // A manifest that tries to write outside the folder or over the original.
    for install_as in ["..\\\\evil.exe", "scarlett.exe"] {
        let text = format!(
            r#"{{"schema":1,"palmhook":"9","runtimes":[{{"runtime":"S","version":"1",
            "executable":"scarlett.exe","original_sha256":"{}","asset":"a.exe",
            "asset_sha256":"{}","install_as":"{install_as}"}}]}}"#,
            sha256_bytes(ORIGINAL),
            sha256_bytes(ENABLED)
        );
        let hostile = Temp::new("hostile");
        hostile.file("runtimes.json", text.as_bytes());
        hostile.file("a.exe", ENABLED);
        let (code, out, _) = run.go(&["--from", s(hostile.path()), "--yes"]);
        assert_eq!(code, code::FAILED, "{out}");
        assert_eq!(
            tree(runtime.path()),
            ["D3D12/D3D12Core.dll", "scarlett.exe"]
        );
    }
    assert_eq!(
        std::fs::read(runtime.path().join("scarlett.exe")).expect("original"),
        ORIGINAL
    );
}

/// Serves a release's files on 127.0.0.1 the way `releases/latest/download`
/// does: `GET /<asset>`, 404 for anything else. Returns the base address.
fn serve(files: HashMap<String, Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = format!(
        "http://{}/download",
        listener.local_addr().expect("address")
    );
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            let path = request.split_whitespace().nth(1).unwrap_or("");
            let body = path
                .strip_prefix("/download/")
                .and_then(|name| files.get(name));
            let (status, body) = match body {
                Some(body) => ("200 OK", body.as_slice()),
                None => ("404 Not Found", b"Not Found".as_slice()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        }
    });
    address
}

#[test]
fn installs_over_http_and_checks_every_download() {
    let entry = runtime_entry("ScarlettPort", "scarlett.exe", ORIGINAL, Some(ENABLED));
    let files = release_files(
        "0.1.0",
        &[(entry, Some(ENABLED))],
        &[("palmhook_menu.dll", MENU)],
    );
    let url = serve(files.clone());

    let runtime = scarlett_folder();
    let (code, out, _) = Run::new(runtime.path()).go(&["--url", &url, "--yes"]);
    assert_eq!(code, code::OK, "{out}");
    assert_eq!(tree(runtime.path()), INSTALLED);
    let read = |name: &str| std::fs::read(runtime.path().join(name)).expect(name);
    assert_eq!(read("scarlett-palmhook.exe"), ENABLED);
    assert_eq!(read("mods/palmhook_menu.dll"), MENU);
    assert_eq!(
        Record::read(runtime.path())
            .expect("readable")
            .expect("written")
            .source,
        url
    );

    // A download that does not match the manifest is thrown away.
    let mut damaged = files;
    damaged.insert(
        "scarlett-0.5.7-palmhook.exe".to_string(),
        b"MZ not what was built".to_vec(),
    );
    let url = serve(damaged);
    let fresh = scarlett_folder();
    let (code, out, _) = Run::new(fresh.path()).go(&["--url", &url, "--yes"]);
    assert_eq!(code, code::FAILED, "{out}");
    assert!(
        out.contains("scarlett-0.5.7-palmhook.exe does not match its SHA-256"),
        "{out}"
    );
    assert_eq!(tree(fresh.path()), ["D3D12/D3D12Core.dll", "scarlett.exe"]);
}

#[test]
fn no_release_yet_is_said_plainly() {
    let url = serve(HashMap::new());
    let runtime = scarlett_folder();
    let (code, out, _) = Run::new(runtime.path()).go(&["--url", &url, "--yes"]);
    assert_eq!(code, code::FAILED, "{out}");
    assert!(out.contains("No Palmhook release found yet at"), "{out}");
    assert!(out.contains("--from <folder>"), "{out}");
    assert_eq!(
        tree(runtime.path()),
        ["D3D12/D3D12Core.dll", "scarlett.exe"]
    );

    // Nothing listening at all (the test context's default address).
    let (code, out, _) = Run::new(runtime.path()).go(&["--yes"]);
    assert_eq!(code, code::FAILED, "{out}");
    assert!(
        out.contains("Could not reach http://127.0.0.1:9/runtimes.json"),
        "{out}"
    );
}
