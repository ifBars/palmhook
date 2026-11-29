# Inspector Menu

A Lua example with a row selector and Entity and Session pages. The Entity page reads model, heading, position and screen projection. The Session page reads the game timer and current outfit.

It runs in the Lua host (`crates/palmhook-lua`) against demo data. The Lua host is not connected to a running game yet; see [docs/lua.md](../../docs/lua.md). The host's tests run this example (`inspector_menu_navigates_and_reads_native_data`).

To run it in the terminal, put it in a bundle: a ZIP holding `profile.json` and the package ZIP under `packages/inspector-menu.zip`.

```json
{ "schema": 1, "enabled": [ { "id": "inspector-menu", "version": "0.1.0", "language": "lua" } ] }
```

```powershell
cargo run --locked -p palmhook-lua -- menu <bundle.zip> inspector-menu
```

Use W or S to move, B to go back, M to toggle and Q to quit, pressing Enter after each letter. Press Enter on an empty line to select.
