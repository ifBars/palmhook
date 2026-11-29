# palmhook-menu

The Palmhook mod menu: a trainer-style menu drawn in the style of the game's own menus, built as a companion DLL (`palmhook_menu.dll`, companion ABI versions 2 and 3).

Install, controls, settings and the natives behind each feature are in [docs/mod-menu.md](../../docs/mod-menu.md).

## Build and test

```powershell
cargo build --release -p palmhook-menu
cargo test -p palmhook-menu
cargo run --release -p palmhook-menu --example preview -- <background.png> <out dir>
```

`tests/app.rs` drives the whole menu with the documented keys and controller buttons against a fake game that records native calls and a fake runtime that records overlay layers and input capture. It also checks that idle frames call no natives, and prints the tick and input costs. The tests need Bahnschrift and Segoe UI in the Windows fonts folder, or `VI_MOD_MENU_FONTS`.

The preview example renders menu states over a background picture of your choice, for design work. Use your own picture, not a screenshot of the game, if you share the output.

## Test helpers

Off unless their variable is set:

- `VI_MOD_MENU_KEYS_FILE`: key names written to this file (`F4`, `NUMPAD5`, `BACK`, ...) are pressed one after another, then the file is removed.
- `VI_MOD_MENU_LOG`: the JSON-lines receipt.
