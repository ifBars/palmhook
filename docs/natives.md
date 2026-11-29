# Natives

A native is a function the game's scripts call into the engine. Each one has a 64-bit hash. In the Xbox 1.0.2.1 executable every native has a small wrapper: it checks a status word, reads its arguments from 8-byte cells, calls into the engine and writes its result cells. Palmhook calls those wrappers for you.

The SDK catalog has 1,192 entries. On Xbox 1.0.2.1, 1,191 have verified wrapper layouts, including 278 written by hand and 913 generated. `GET_SCREEN_COORD_FROM_WORLD_COORD` has a catalog signature and works in the demo backend. It has no callable wrapper in this Xbox profile. The three checks below cover the 1,191 profiled wrappers.

## Names

Names come from the decompiled story scripts. Most follow the names of earlier RAGE titles (RDR2 and GTA V), so treat a name as a lead, not a promise. The facts are the hash, the wrapper address (RVA) and the cell layout.

In Rust, each native is a variant of `palmhook::Native` in CamelCase: `GET_ENTITY_COORDS` is `Native::GetEntityCoords`, and `_SET_PED_DRUNKNESS` is `Native::SetPedDrunkness`. `Native::info()` gives the original name, namespace, argument kinds, result kind and whether it changes the game.

## Two ways to call

**Typed helpers** exist for the natives written by hand. They take and return SDK types:

```rust
let ped = natives.player_ped_id()?;
let at = natives.get_entity_coords(ped)?;
natives.set_entity_health(ped, 200)?;
```

**`invoke`** calls any native in the catalog, including the 913 generated ones, with `Value` arguments. The context checks the argument count and kinds before anything reaches the game:

```rust
use palmhook::{EntityRef, Native, Value};

let ped = natives.player_ped_id()?;
let busy = natives.invoke(
    Native::IsPedInCombat,
    &[Value::Entity(ped), Value::Entity(EntityRef::NONE)],
)?;
```

`invoke_native(hash, args)` does the same by hash, for tools that work from the hash list.

| Value kind | Cells | Notes |
| --- | --- | --- |
| `Entity`, `PersistentCharacter` | 2 | Opaque references. The backend maps game handles to tokens, so a mod never sees a raw handle. After a load or a character switch, old references fail with `StaleEntity`. |
| `Vector`, `WorldPosition` | 2 | x and y in the first cell, z in the second. |
| `Int`, `Hash`, `Model`, `Outfit`, `Unsigned`, `Boolean` | 1 | Hashes are signed 32-bit values widened to a cell, as the scripts pass them. |
| `Float` | 1 | Low four bytes of the cell. |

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

These checks show that the SDK talks to each wrapper correctly. They do not show what a native does in the game. That is only known for natives someone has watched in play, such as the mod menu's verified items.

The emulator needs Python with `pefile`, `capstone` and `unicorn`. Unicorn lacks 256-bit AVX moves; the script carries those out itself.

## Generated natives

`tools/gen_named_natives.py` adds named natives the scripts call, typed from alloc8or's RDR3 native database (`natives.json` from [rdr3-nativedb-data](https://github.com/alloc8or/rdr3-nativedb-data), which you download yourself). Natives are matched by name, because this build's hashes differ from RDR2's. The generator fits the RDR2 parameter types to the cells the scripts pass in this build. It writes a native only when:

- exactly one layout fits;
- it takes no pointer or string;
- its result size matches.

The output goes between the `// generated: gen_named_natives.py` markers in `crates/palmhook/src/catalog.rs` and `scarlett.rs`. Natives the static check or the emulator rejected are listed in `tools/generated-excluded.json` and left out. Run `cargo fmt` after generating.

The generator also needs an index of the natives the scripts call, with their hash, RVA and cell count. `tools/build_native_index.py` builds it from decompiled scripts. Both inputs come from your own copy of the game and stay on your computer.

## Limits

- **One build.** Every hash, RVA and layout belongs to the executable with SHA-256 `e95020b2…8993` (BLAKE3 `b99f876b…9e93`). Mods decline to start on any other build.
- **Pointer arguments.** Natives that write through a pointer to script memory work only where the SDK knows the layout (for example `GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD`, through `get_ground_z`). The generator skips every native with a pointer or string parameter. Deleting entities, removing blips and reading stats need pointers, so they are not available yet.
- **Argument meaning.** The types of generated natives come from RDR2. What an argument means in GTA VI is not verified. Watch a native's effect before you rely on it, and report what you see.
- **No drawing natives.** Mods draw their own overlay through the host (see [Your first mod](first-mod.md)).
- **Call only from the tick.** Natives run only inside a mod's tick, on the title's script thread. Calls from other threads fail with `WrongPhase`.

## Report a native that misbehaves

See [Reporting native issues](reporting-native-issues.md). Turn on the native trace (`PALMHOOK_TRACE_NATIVES`) to record exactly what was sent and returned.
