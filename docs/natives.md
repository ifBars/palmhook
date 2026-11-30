# Natives

A native is a function the game's scripts call into the engine. Each one has a 64-bit hash. The supported executable uses small wrappers that check a status word, read arguments from 8-byte cells, call into the engine and write results. Palmhook calls those wrappers for you.

The SDK catalog has 1,443 entries. In the supported title profile, 1,442 have verified wrapper layouts, including 305 written by hand and 1,137 generated. `GET_SCREEN_COORD_FROM_WORLD_COORD` is available in the demo backend only. The three checks below cover the 1,442 profiled wrappers.

## Names

Names come from the decompiled story scripts. Most follow the names of earlier RAGE titles (RDR2 and GTA V), so treat a name as a lead, not a promise. The facts are the hash, the wrapper address (RVA) and the cell layout.

In Rust, each native is a variant of `palmhook::Native` in CamelCase: `GET_ENTITY_COORDS` is `Native::GetEntityCoords`, and `_SET_PED_DRUNKNESS` is `Native::SetPedDrunkness`. `Native::info()` gives the original name, namespace, argument kinds, result kind and whether it changes the game.

### Natives known only by hash

The scripts call 4,989 of the build's 6,798 natives by hash alone. This build's hashes differ from RDR2's and GTA V's, so a hash cannot be looked up or reversed. The executable still gives two clues.

- **Wrapper order.** Within each source file, the wrappers sit alphabetically by their real names. An unnamed wrapper's name sorts between its nearest neighbours with official names (names without a leading underscore; community names with one are guesses). When those neighbours share a prefix, the unnamed name starts with it. That gives 1,874 hash-only natives a known start, such as `GET_PED_` or `SET_VEHICLE_`.
- **Probable names.** `tools/infer_native_names.py` proposes a full name only when exactly one RDR2 native fits all of these tests and no other wrapper gets the same name: it sorts inside the window, belongs to the window's namespace, fits the argument and result cells, matches how the wrapper reads each cell (float loads, bool tests, 8-byte pointer loads, 16-byte handle and vector loads), and matches what the scripts pass (addresses only to pointers, no small integer literals to strings or handles). This names 105 natives.

On natives whose names are known, the tool recovers hidden names 97.0% of the time (480 of 495 proposals over eight runs that each hide a fifth of the RDR2-named natives; `--holdout 0.2`). That test cannot cover natives this build added or dropped, so expect real accuracy to be somewhat lower. Most hash-only natives have no RDR2 counterpart and so get no name from this tool.

Other projects name these natives too. `tools/merge_native_names.py` adds their proposals to the explorer, but checks each against the wrapper order first: an official-style name (no leading underscore) is kept only if it sorts inside the native's window, because a name outside it cannot be right. Of the names checked this way, about 95% of [openrage](https://github.com/ragetools/openrage)'s fit their window and 81% of the [scripthook-vi native database](https://github.com/modpapi/scripthook-vi)'s inferred ones do. Palmhook's own name wins where there is one; otherwise a name two projects agree on goes first, and other names that fit are listed as alternatives. A native with no such name may get a community label (leading underscore) that describes what it seems to do. A label is not the game's name and the order cannot check it.

The explorer now shows, for the 4,989 hash-only natives:

| | Natives |
| --- | --- |
| A probable name: Palmhook's own | 105 |
| A probable name from another project, agreed by two | 76 |
| A probable name from one other project | 371 |
| A community label only | 2,325 |
| Only the order window or nothing | 2,112 |

Every name and label shows its project, the project's confidence and the commit it was read from. Treat names from other projects as leads: they fit the order, but only Palmhook's own carry a measured accuracy. Every native with named neighbours on both sides also shows the two names its real name sorts between. The SDK catalog uses none of these names.

## Two ways to call

**Typed helpers** exist for the natives written by hand. They take and return SDK types:

```rust
let ped = natives.player_ped_id()?;
let at = natives.get_entity_coords(ped)?;
natives.set_entity_health(ped, 200)?;
```

**`invoke`** calls natives with `Value` arguments. The context checks the argument count and kinds before anything reaches the game.

```rust
use palmhook::{EntityRef, Native, Value};

let ped = natives.player_ped_id()?;
let busy = natives.invoke(
    Native::IsPedInCombat,
    &[Value::Entity(ped), Value::Entity(EntityRef::NONE)],
)?;
```

`invoke_native(hash, args)` does the same by hash, for tools that work from the hash list.

Use `invoke_with_outputs` to read values written through pointers. For example, `GET_MODEL_DIMENSIONS` returns two vectors through pointers. `Native::info().outputs` lists their kinds in order.

```rust
let call = natives.invoke_with_outputs(Native::GetModelDimensions, &[Value::Hash(model)])?;
let bounds = call.outputs();
```

Lua returns the direct result first, if present, followed by the pointer outputs. Check the direct result before using the outputs when the native reports success or failure.

```lua
local min, max = vi.natives.GET_MODEL_DIMENSIONS(model)
local found, trailer = vi.natives.GET_VEHICLE_TRAILER_VEHICLE(vehicle)
```

Pass handles such as the entity for `DELETE_PED` or the blip ID for `REMOVE_BLIP` as ordinary arguments. The backend copies each handle into scratch memory. Discard the deleted entity reference or removed blip ID after the call.

| Value kind | Cells | Notes |
| --- | --- | --- |
| `Entity`, `PersistentCharacter` | 2 | Opaque references. The backend maps game handles to tokens, so a mod never sees a raw handle. After a load or a character switch, old references fail with `StaleEntity`. |
| `Vector`, `WorldPosition` | 2 | x and y in the first cell, z in the second. |
| `Int`, `Hash`, `Model`, `Outfit`, `Unsigned`, `Boolean` | 1 | Hashes are signed 32-bit values widened to a cell, as the scripts pass them. |
| `Float` | 1 | Low four bytes of the cell. |
| `ItemKey` | 1 | An outfit item: the item hash in the low 32 bits and its variant hash in the high 32 (the scripts' default variant is `joaat("base")`). A Lua integer. |
| `ItemKeys` (output only) | 3 | `_GET_ELEMENTS_OF_OUTFIT` stores a new script array of item keys and four counts; the backend copies the keys out during the call. A Lua table of integers. |

## Reading and changing

Natives that change the game are marked `mutates` in the catalog. The backend refuses them unless the launch sets `VI_COMPANION_MUTATION=1`: the call fails with `Unavailable` (or `MutationDisabled` when it reaches the backend directly). Reads always work. This keeps a read-only mod from moving anything by accident. Generated natives whose names read state (`GET_`, `IS_`, `HAS_`, `DOES_` and similar) are read-only; the rest are treated as changes.

## How a native is verified

Every native in the SDK passed three checks against the game executable. You can run the first two yourself with your own copy of the executable; it is never committed or uploaded.

| Check | What it shows | How |
| --- | --- | --- |
| Static check | At the recorded RVA there is a wrapper that tests the status word and embeds this native's hash. | `python -I tools/check_scarlett_profile.py <exe> crates/palmhook/src/scarlett.rs` |
| Emulation | The real wrapper, run in a Unicorn x86-64 emulator, reads every argument byte the SDK writes, at the expected width, and writes the result cells the SDK decodes. | `python -I tools/emulate_scarlett_wrappers.py <exe> crates/palmhook/src/scarlett.rs crates/palmhook/src/catalog.rs` |
| Real image | The runtime's loader maps the real executable in a test process, and every wrapper is found intact after the loader's patches. No title code runs. | The runtime adapter's `real_image` test (see [the adapters](../adapters/README.md)). |

At start-up a mod checks each wrapper again in the mapped image (`palmhook::scarlett::wrapper_matches`) and uses only the ones that pass. The mod menu logs how many passed.

These checks show that the SDK talks to each wrapper correctly. They do not show what a native does in the game. That is only known for natives someone has watched in play, such as the mod menu's verified items and the natives in [In-game notes](in-game-notes.md).

## Natives that crash or misbehave

Some natives pass all three checks and still crash the game or do nothing useful. `palmhook::hazards::HAZARDS` lists them, with the evidence and the build it came from; [`native-hazards.json`](native-hazards.json) holds the same list for tools, and [In-game notes](in-game-notes.md#natives-that-crash-or-misbehave) explains each one. The backend refuses a native that crashed the game with `NativeError::Hazard` before the wrapper runs. Start the runtime with `PALMHOOK_ALLOW_HAZARDS=1` to call it anyway. Natives that only misbehave still run.

The emulator needs Python with `pefile`, `capstone` and `unicorn`. Unicorn lacks 256-bit AVX moves; the script carries those out itself.

Some outputs are written only after an engine lookup succeeds, such as finding the ped's weapon, and stubbed engine calls cannot reach that store. `tools/reviewed-pointer-stores.json` lists outputs that were checked by reading the disassembly instead: each entry names the store instruction, its address and the bytes it writes. The emulator accepts such an output only when every listed instruction is still at that address and fits the declared cells. `GET_CURRENT_PED_WEAPON`, `GET_MAX_AMMO` and `GET_ENTITY_PLAYER_IS_FREE_AIMING_AT` pass this way.

## Generated natives

`tools/gen_named_natives.py` fits parameter types to the cells the scripts pass in this build. It matches by name because the hashes differ. It tries RDR2 first, then uses GTA V when it can supply or disambiguate a layout. Download the source databases separately. [RDR2 native data](https://github.com/alloc8or/rdr3-nativedb-data), [GTA V native data](https://github.com/alloc8or/gta5-nativedb-data)

The generator requires a single fitting layout and a matching result size. It supports selected scalar, vector and handle pointers that fit in the SDK's scratch buffer.

**Strings are hashes in this build.** Where RDR2 takes text (`const char*`), this build's scripts pass the lowercase joaat hash of the text, and the wrapper loads it as a 4-byte value. For example, the scripts pass `joaat("base")` as an animation clip name hundreds of times. The SDK types these arguments as `Hash`: in Rust pass `Value::Hash(joaat("amb@world_human_smoking@male@male_a@base"))`, and in Lua pass the text itself, which is hashed for you. Such a native is generated only when its wrapper reads that argument as a 4-byte value. A wrapper that loads it as an 8-byte pointer still expects real text, so its native is left out.

**Wrapper reads settle open layouts.** When the executable is given as the generator's last argument, a native with no single fitting layout gets a second chance. Every cell of the layout must match how the real wrapper loads it: float loads for floats, 4-byte or byte loads for integers, hashes and booleans, 8-byte loads for pointers, and 16-byte loads for handles and vectors. When the full signature fits nothing, the last one or two parameters are dropped, because this build often omits trailing parameters. The fallback is used only when exactly one layout passes. The catalog notes how each such native was typed.

The output goes between the `// generated: gen_named_natives.py` markers in `crates/palmhook/src/catalog.rs` and `scarlett.rs`. Natives the static check or the emulator rejected are listed in `tools/generated-excluded.json` and left out. Run `cargo fmt` after generating.

The generator also needs an index of the natives the scripts call, with their hash, RVA and cell count. `tools/build_native_index.py` builds it from decompiled scripts. Both inputs come from your own copy of the game and stay on your computer.

## Limits

- **One build.** Every hash, RVA and layout belongs to the executable with SHA-256 `e95020b2…8993` (BLAKE3 `b99f876b…9e93`). Mods decline to start on any other build.
- **Pointer arguments.** Struct pointers (`Any*`), and text that a wrapper reads through a real pointer, are outside the supported layouts. Some typed pointers also require game state that the emulator cannot provide.
- **Argument meaning.** Generated signatures use RDR2 and GTA V types. In-game behavior needs its own check.
- **No drawing natives.** Mods draw their own overlay through the host (see [Your first mod](first-mod.md)).
- **Call only from the tick.** Natives run only inside a mod's tick, on the title's script thread. Calls from other threads fail with `WrongPhase`.

## Report a native that misbehaves

See [Reporting native issues](reporting-native-issues.md). Turn on the native trace (`PALMHOOK_TRACE_NATIVES`) to record exactly what was sent and returned.
