# Native probe

Calls every read-only native in the catalog once in game, one per tick, to find natives that crash the game or fail. A test runner can leave it running unattended and resume it after a crash.

## What it calls

`plan.lua` lists 569 natives: every profiled native that changes nothing and takes only entities, numbers, booleans, hashes, models and vectors, in catalog order (the hand-written natives first). It is generated from the SDK catalog; see the comment at its top.

The probe first finds its targets:

1. The player's position and model.
2. With `VI_COMPANION_MUTATION=1`, two item sets: one vehicle and one ped (not the player) within 50 m. `CREATE_ITEMSET` changes the game, so without the setting the probe has no nearby entities and records vehicle natives as not called.

Arguments: the player for the first entity, the vehicle for the first entity of a `VEHICLE` native or a second entity whose name mentions a vehicle, the nearby ped for other second entities, the player's position for vectors, the player's model for models, 0 for integers (the player index for player natives, the item set or item for item-set natives), 1.0 for floats (20.0 for radius and range-like names), false for booleans and 0 for most hashes.

It never calls:

- natives on Palmhook's [hazard list](../../../docs/in-game-notes.md#natives-that-crash-or-misbehave) that crashed the game (`GET_CLOSEST_VEHICLE`);
- natives whose catalog layout is known to be wrong (`HAS_ENTITY_CLEAR_LOS_TO_COORD`, `IS_POSITION_OCCUPIED`);
- natives the runtime does not offer;
- anything that changes the game, except its own two item sets, which it destroys at the end.

Optional writes on the player only (health, heading, relationship group, maximum wanted level, move rate) read a value, write the same value back and read it again. They run only with `VI_COMPANION_MUTATION=1` and a config file (below).

## Run it

1. Copy this folder to `mods\lua\native-probe` (`mod.json`, `mod.lua`, `plan.lua`, `state.lua`).
2. Start the runtime with `VI_COMPANION_MUTATION=1` and `PALMHOOK_LUA_LOG` set to a fresh receipt file.
3. Load into the story and leave the player standing. The probe waits for the player ped, then 3 s more, and takes about 600 ticks, under a minute at the game's usual frame rates.
4. It is done when the receipt has `probe: done ok=… failed=… skipped=… crashed=…`.

Each call shows in the receipt as two lines:

```text
probe: calling GET_ENTITY_HEADING(player)
probe: GET_ENTITY_HEADING -> 90.5
```

The Lua host writes a tick's log lines after the tick ends, so the probe logs `calling` one tick before it makes the call. If the game crashes, the receipt's last `probe: calling` line names the native.

## Files

With a Lua host that has `vi.save` and `vi.load`, the probe keeps its files in its data folder, `mods\lua-data\native-probe\`:

| File | Written | Contents |
| --- | --- | --- |
| `probe-state.json` | before every call | `plan` (the step count), `next` (the first step whose result is not yet saved), `pending` (the call about to run) and its `args`, and `finished` |
| `probe-results.json` | every 25 steps and at the end | `{ "NAME": { "ok": …, "args": …, "result": …, "error": … } }`. Skipped entries have `skipped: true`; a call that was running when a run ended has `crashed: true`. Discovery, write and cleanup steps use `discover:`, `write:` and `cleanup:` keys. |
| `probe-config.json` | by you, optional | `{ "player_writes": true }` adds the player writes |

Without `vi.save` the results exist only as the receipt's log lines, and every run starts over.

## After a crash

Start the game again with the same folder. The probe reads `probe-state.json`, records the `pending` call as `crashed`, logs `probe: NAME was running when the last run ended; marked crashed, skipping it`, runs discovery again and resumes from `next` (at most 24 steps are repeated). Calls marked `crashed` are never repeated.

A run that ends for another reason, such as a runner's time limit, also leaves a `pending` call, so check the runtime's own log for the crash before you report it. To retry such a call, delete its entry from `probe-results.json`. To start over, delete `probe-state.json` and `probe-results.json`. A finished probe stays idle until you do.

## Reading the results

A result shows that a call returned, not that the value is right: the arguments are guesses. A native that errors may simply need other arguments. Report a crash with the receipt lines and the runtime's crash log as described in [Reporting native issues](../../../docs/reporting-native-issues.md), and add confirmed crashes to `crates/palmhook/src/hazards.rs`.
