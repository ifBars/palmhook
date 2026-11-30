# Changelog

## Unreleased

### Runtimes

- The VIctory-NVIDIA adapter targets v2026.11.28.03 (`f4608f0`), which is v2026.11.28.01 plus an optional mouse-and-keyboard mode. Keys a mod captures are also kept from that mode. Setup now recognizes that release's `victory.exe`. v2026.11.29.01 is not supported: it has many reports of crashes and stalls upstream.
- The VIctory-NVIDIA install guide warns that VIctory-NVIDIA's own `%LOCALAPPDATA%\victory\mods` folder is not Palmhook's.

### SDK (`palmhook`)

- `palmhook::hazards` lists natives that crashed the game or misbehaved in play, with the evidence (also in `docs/native-hazards.json`). The backend refuses a crashing one with the new `NativeError::Hazard` unless the runtime starts with `PALMHOOK_ALLOW_HAZARDS=1`. The first entries: `GET_CLOSEST_VEHICLE` crashed the game, and `IS_PED_BEING_ARRESTED` always returns false.
- `TASK_VEHICLE_DRIVE_TO_DESTINATION` and `TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT` now take the destination as a vector. The generated layouts used RDR2's separate x, y and z, which put y in the vector's z and shifted every later argument. They are now written by hand.
- Twelve more natives the generator typed with separate x, y and z now take a vector where their wrappers load one, with the later arguments retyped from the wrappers' reads: `ADD_VEG_MODIFIER_SPHERE`, `CREATE_MODEL_HIDE`, `HAS_ENTITY_CLEAR_LOS_TO_COORD`, `IS_POSITION_OCCUPIED`, `SET_CAM_COORD`, `SET_CAM_ROT`, `SET_POSITION_FOR_NULL_CONV_PED`, `SPAWNPOINTS_START_SEARCH`, `WAYPOINT_PLAYBACK_START_SHOOTING_AT_COORD` (was seven integers), `_REGISTER_HATED_TARGETS_IN_AREA`, `_SET_ENTITY_COORDS_AND_HEADING_NO_OFFSET` and `_SET_PAUSEMAP_COORDS_WITH_RADIUS`. Callers of the old layouts must pass a `vec3`. They are written by hand now (293 hand-written, 1,137 generated, 1,430 in all), and none has been called in game since. [In-game notes](docs/in-game-notes.md#fixed-layouts) lists the new arguments.
- Outfit collections, the way the story scripts dress a character: `_REQUEST_OUTFIT_COLLECTION`, `_RELEASE_OUTFIT_COLLECTION`, `_COPY_APPEARANCE_OF_PED_TO_OUTFIT_COLLECTION`, `_COPY_PED_BASE_OUTFIT_TO_COLLECTION`, `_COPY_PED_OUTFIT_TO_COLLECTION`, `_INSERT_OUTFIT_COLLECTION_ITEM`, `_REMOVE_OUTFIT_COLLECTION_ITEM`, `_REMOVE_OUTFIT_COLLECTION_ITEMS_WITH_TAG`, `_FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED`, `_GET_ACTIVE_PERSCHAR_OUTFIT_HASH`, `_GET_HANDLE_OF_PERSCHAR_OUTFIT` and `_GET_ELEMENTS_OF_OUTFIT` (names are openrage's labels; layouts from the wrappers and the scripts' call sites). 305 hand-written, 1,137 generated, 1,442 in all.
- New value kinds `ItemKey` (an outfit item: item hash in the low 32 bits, variant hash in the high 32, in one cell) and `ItemKeys`, an output the backend copies out of the script array `_GET_ELEMENTS_OF_OUTFIT` creates, during the call (at most 48 keys).

### Lua

- Mods can draw HUDs in the mod menu's style: `vi.draw_rect` (fills, gradients, rounded corners), `vi.draw_label` (the game's condensed display face or Segoe UI, with size, colour, alignment, shadow and letter spacing), `vi.measure_text` and `vi.draw_keycap` (key prompts). Everything a mod draws in a tick goes into the one overlay picture in call order. The fonts are read from Windows at run time; without them text falls back to the bitmap font.
- `vi.show_menu` is drawn in the mod menu's style in the top right corner (title, rows, white selected row, item counter and key prompts) instead of the bitmap list. Its Lua API is unchanged.
- Mods can be played on a controller. `vi.pad` holds the XInput button bits (plus `LT` and `RT` for the triggers), `vi.pad_down` and `vi.pad_pressed` read any connected pad by bit, name or combination such as `"RB+LEFT"`, `vi.capture_pad` keeps buttons from the game alongside `vi.capture_keys`, and `vi.input_device()` says whether the player last used the pad or the keyboard. Empty pad slots are polled once a second.
- `vi.draw_keycap(x, y, label, { pad = true })` draws controller buttons: white A, B, X and Y discs like the game's prompts (`colors = true` for the controller's colours), bumper, trigger, START and BACK caps, sticks, and a D-pad with one arm lit.
- Lua menus work on a controller: RB + D-pad left toggles them (`PALMHOOK_LUA_MENU_PAD` changes it), the D-pad, A and B navigate and are kept from the game while a menu is open, and the menu's prompts switch to A and B after the pad is used.
- `vi.draw_text` and the bitmap fallback draw Latin-1 letters such as `é` and `·` instead of `?`.
- Mods can keep data between runs: `vi.save(name, text)`, `vi.load(name)` and `vi.remove(name)` work on small files in the mod's own folder, `lua-data/<mod id>` beside the Lua mods folder. Names are plain file names, a file holds at most 1 MiB, and a mod keeps at most 32 files.
- `vi.signature` ends with a `-- hazard:` note for natives on the hazard list.
- Item keys are plain Lua integers (`item | variant << 32`); `_GET_ELEMENTS_OF_OUTFIT` returns a boolean and a table of them.
- Tests keep each mod's `lua-data` inside the test's own folder; the native probe test no longer fails on its second run.
- New example `examples/lua/native-probe`: calls every read-only native once, one per tick, logs each call a tick before making it, and resumes past a crash with `vi.save` and `vi.load` where the host has them.

### Mod menu

- **Into nearest vehicle** finds the vehicle through an item set (`CREATE_ITEMSET`, `_GET_ENTITIES_NEAR_POINT` for vehicles within 50 m, then each item's entity and position, at most 64) and destroys the set on every path, instead of calling `GET_CLOSEST_VEHICLE`, which crashed the game and is now refused. The rest is unchanged: the player is warped into the driver's seat of the closest one. Not yet tried in game.

### Docs

- New [In-game notes](docs/in-game-notes.md): what natives did in a police mod's unattended runs on VIctory-NVIDIA v2026.11.29.05, including item-set discovery, relationship groups, wanted level, hands-up, cuffs, seating, temporary vehicle actions and fleeing.

### Native explorer

- 552 natives the scripts call only by hash now show a probable name (105 before), and 2,325 more show a community label describing them. Names from [openrage](https://github.com/ragetools/openrage) and the [scripthook-vi native database](https://github.com/modpapi/scripthook-vi) are added only when they sort inside the native's wrapper-order window, through the new `tools/merge_native_names.py`. Each shows its source and confidence. Every native with named neighbours also shows the two names its real name sorts between.

## 0.1.1

More natives, typed pointer outputs, names for natives the scripts only call by hash, and a diagnostic for weapon giving in the mod menu. Download the Windows ZIP for your runtime and run `palmhook-setup.exe` as for 0.1.0 ([setup guide](https://github.com/ifBars/palmhook/blob/v0.1.1/installer/README.md)).

### SDK (`palmhook`)

- Added 239 natives for Xbox 1.0.2.1, bringing the profiled total to 1,430. The generator uses GTA V as a second source alongside RDR2, takes string arguments as joaat hashes, and uses how each wrapper reads its arguments to settle layouts the databases leave open.
- The native explorer shows a probable name for 105 natives the scripts call only by hash, and the proven start of the name (such as `GET_PED_`) for 1,874. Both come from the wrapper order, how each wrapper reads its arguments, and the scripts' calls, through `tools/infer_native_names.py`. On known names it recovers 97% of hidden ones.
- Added typed pointer outputs in Rust and Lua, including `GET_MODEL_DIMENSIONS`. Handle arguments passed by reference now support calls such as `DELETE_PED` and `REMOVE_BLIP`.

### Lua

- `vec3`: positions and directions are one value with `x`, `y` and `z`, arithmetic, and methods such as `distance` and `normalized`. Natives take and return `vec3` instead of three numbers. This changes existing scripts: `local x, y, z = GET_ENTITY_COORDS(ped)` becomes `local p = GET_ENTITY_COORDS(ped)`.
- `json` and `msgpack` libraries, with `json.null` and `json.array`.
- `require` loads other Lua files of the same mod, from folders and ZIPs. Editing any of them reloads the mod. Error locations now name the mod and file, such as `my-mod/mod.lua:3:`.
- `templates/lua-mod`: a starter mod with type definitions for the Lua language server, generated from the native catalog, so editors complete and check `vi`, `vec3` and every native.
- The self-test has 23 checks, adding `vec3` and the codecs. It has run against the stand-in game only.

### Mod menu

- Give weapon now records in its receipt whether you own the weapon before and after the give, what is in your hands, and the best weapon, and equips the weapon when you own it. Giving weapons still has no confirmed in-game effect; these lines show where it stops.

## 0.1.0

The first public release of Palmhook, a modding kit for VIctory and compatible runtimes. Download the Windows ZIP for your runtime, extract it, and drag your existing runtime executable onto `palmhook-setup.exe`. See the [setup guide](https://github.com/ifBars/palmhook/blob/v0.1.0/installer/README.md).

### SDK (`palmhook`)

- Typed native calls for supported runtimes, with 1,191 wrapper layouts, 278 written by hand and 913 generated from named natives the scripts call. Each passed the static check, the emulator run and the real-image check.
- `invoke` and `invoke_native` for any catalogued native, with argument checks before anything reaches the game.
- Mutation off by default: state-changing natives are refused unless `VI_COMPANION_MUTATION=1`.
- `palmhook::companion`: `export_mod!`, the `Mod` trait, overlay pictures, input capture and keyboard helpers, so a mod needs no unsafe ABI code.
- Opt-in native trace (`PALMHOOK_TRACE_NATIVES=<file.jsonl>`): one JSON line per call with the cells sent and returned.
- `palmhook::hashes`: named hashes for loadouts, weapons, weather, relationship groups, ammo types and story characters.

### Host

- `palmhook-host` 0.3.0 and `palmhook-overlay-d3d12` 0.3.0: the runtime-neutral mod host (script hook, mod loader, companion ABI versions 1 to 3, overlay and input capture state) and the D3D12 overlay, shared by every runtime.
- Adapter patches for ScarlettPort 0.5.7 (`e47f23f`) and VIctory-NVIDIA (`63b902f`).

### Mods and tools

- `palmhook-menu`: the trainer-style mod menu. Runs in game on ScarlettPort and VIctory-NVIDIA. Body shape preset values now load at run time from a `body-shapes.json` you generate from your own game files.
- `templates/hello-mod`: the smallest useful mod.
- Lua companions can load scripts from `mods/lua`. The terminal preview is available for development.
- Windows setup supports exact-build detection, side-by-side installation, repair, uninstall and runtime support requests. Lua support comes bundled, and setup lets you skip the mod menu.
- Tools: static check, wrapper emulator, native survey, generator, native index, reference data, body shapes, and the publishing check.
- The website and its native explorer, built from the SDK catalog only.

### Known limits

- Natives that write through pointers are available only where the SDK knows the layout.
- Argument meanings of generated natives come from RDR2 and are not verified.
- Setup needs a manifest entry for the exact upstream executable.
