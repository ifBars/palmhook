# In-game notes

The [three checks](natives.md#how-a-native-is-verified) show that Palmhook calls each wrapper correctly. They cannot show what the game does next. This page records what natives did when a mod called them in play, how to call them, and the natives that crash or misbehave.

Unless a line says otherwise, the evidence comes from unattended runs of a police mod on 2026-11-30 (runs smoke1, smoke3 and run5):

- VIctory-NVIDIA v2026.11.29.05 with the Palmhook adapter, Xbox 1.0.2.1 (`b99f876b…9e93`).
- The Lua host with the 1,431-entry catalog, and `VI_COMPANION_MUTATION=1`.
- Results are values the mod read back through natives and wrote to its Lua receipt. Nobody watched the screen for these checks, so an animation or a pose is not confirmed.

## Natives that crash or misbehave

| Native | Problem | Evidence |
| --- | --- | --- |
| `GET_CLOSEST_VEHICLE` | Crashes the game | Called as `(player position, 45.0, 0, 70)` from a Lua tick. The title stopped with an access violation reading `0x8` inside the native (smoke1). The crash site is in the filter the native runs on each candidate vehicle: it looks up data keyed by a field of the vehicle and uses the result without a null check, so the outcome depends on which vehicles are near. No flag value is known to avoid it. |
| `IS_PED_BEING_ARRESTED` | Always returns false | The wrapper resolves the ped and then writes a constant 0 (disassembly). Use `IS_PED_CUFFED`, or `_IS_PED_ARRESTING_ANY_PED` on the officer. |

[`docs/native-hazards.json`](native-hazards.json) lists the same entries for tools, and `palmhook::hazards::HAZARDS` lists them in the SDK.

Palmhook refuses a native that crashed the game. In Rust, the call fails with `NativeError::Hazard`. In Lua, it raises an error that names the native and says how to opt in. To call one anyway, for example to test new arguments, start the runtime with `PALMHOOK_ALLOW_HAZARDS=1`. `vi.signature` adds a note to each listed native:

```lua
vi.signature("GET_CLOSEST_VEHICLE")
-- GET_CLOSEST_VEHICLE(vector, number, model, integer) -> entity or nil -- hazard: crashed the game (access violation inside the native); refused unless PALMHOOK_ALLOW_HAZARDS=1
```

The mod menu's **Into the nearest vehicle** item now finds the vehicle through an item set, as below, instead of `GET_CLOSEST_VEHICLE`. It has not been tried in game since the change.

## Finding nearby peds and vehicles

Use an item set instead of `GET_CLOSEST_VEHICLE`. This worked in every run and found up to 48 vehicles and 9 peds.

```lua
local set = vi.natives.CREATE_ITEMSET(true)                  -- changes the game: needs VI_COMPANION_MUTATION=1
local count = vi.natives._GET_ENTITIES_NEAR_POINT(pos, 50.0, set, 2)  -- class 2: vehicles
for index = 0, count - 1 do
    local item = vi.natives.GET_INDEXED_ITEM_IN_ITEMSET(index, set)    -- index first
    local vehicle = vi.natives._GET_ENTITY_FROM_ITEM(item)
    -- ...
end
vi.natives.DESTROY_ITEMSET(set)
```

- Class 1 returns peds and class 2 returns vehicles; `IS_ENTITY_A_VEHICLE` was true for class 2 results. The scripts also pass class 3, probably objects (not checked).
- Class 1 can include the player. Compare each ped with `vi.player_ped()` and skip it.
- Each item costs several natives: the item, the entity, then whatever you read from it. At about 8 natives per item, a 48-vehicle scan went over the 20 ms Lua tick budget when several scans ran in the same tick. Scan once, keep the few entities you need, and spread the work across ticks.
- Destroy every set you create.

## Relationship group and wanted level

- `SET_PED_RELATIONSHIP_GROUP_HASH(player, 0x7D0B139E)` (`REL_PLAYER_COP`) took effect: `GET_PED_RELATIONSHIP_GROUP_HASH` read it back. The player's group before was `PLAYER` (`0x6F0783F5`), and setting it back also read back.
- `GET_MAX_WANTED_LEVEL` returned 6. `SET_MAX_WANTED_LEVEL(0)` read back as 0, and setting 6 again restored it. Read the old value first and restore it when your mod stops.

## Detaining a ped

| Step | Call | Result (run5) |
| --- | --- | --- |
| Hands up | `TASK_HANDS_UP(ped, -1, player, -1, 1)` | The ped moved 2.0 m in the next 3 s, and the mod counted it as stopped. |
| Cuff | `_CUFF_PED(ped)` | `IS_PED_CUFFED` returned true. |
| Into a car | `TASK_ENTER_VEHICLE(ped, vehicle, 20000, 2, 1.0, 1)` | The cuffed ped was in the vehicle after 7.1 s. |
| Remove | `DELETE_PED(ped)` after `_DOES_THREAD_OWN_THIS_ENTITY(ped)` was true | `DOES_ENTITY_EXIST` returned false. |

- **Hands-up duration** is milliseconds, or -1 for no limit. The command does nothing for 0 or another negative value (disassembly). The fourth argument, the time to face the given ped, is -1 in every script call. End the task with `CLEAR_PED_TASKS`.
- **Seats:** -1 is the driver and 0 the front passenger. Seat 2 was a rear seat in this run. The timeout is in milliseconds, the speed is 1.0 to walk and 2.0 to run.
- **Delete only what your script owns.** Check `_DOES_THREAD_OWN_THIS_ENTITY` first, or take the entity with `SET_ENTITY_AS_MISSION_ENTITY(entity, true, true)`. Deleting story or ambient entities you do not own is untested. Discard the reference after `DELETE_PED`.

## Stopping and emptying a car

`TASK_VEHICLE_TEMP_ACTION(driver, vehicle, action, 8000)` on a moving car, speed in m/s every 2.5 s (run5):

| Action | Speeds | What happened |
| --- | --- | --- |
| 1 | 13.7, 5.2, 0.0, 0.0, 8.6 | Stopped, then drove on after the 8 s ended. |
| 27 | 18.1, 1.9, 7.0, 9.7, 11.9 | A short, hard slow-down, then drove on. |

GTA V's list of action numbers is only a lead in this build. The scripts most often use 33, 24, 34 and 32, which are untested. Time is in milliseconds.

`TASK_LEAVE_ANY_VEHICLE(driver, 0, 0)` got the driver of a stopped car out (smoke3). It did nothing to a driver still under `TASK_VEHICLE_TEMP_ACTION` (run5). Let the temporary action end first; clearing the driver's tasks first may also work, but is untested.

## Fleeing

Distance in metres from the player every 3 s, each on a different driver (run5):

| Call | Distances | What happened |
| --- | --- | --- |
| `TASK_FLEE_PED(driver, player)` | 43, 82, 128, 184, 248 | Drove straight away. |
| `TASK_VEHICLE_MISSION_PED_TARGET(driver, vehicle, player, 8, 40.0, 0x00100014, -1.0, -1.0, true)` | 43, 29, 83, 132, 190 | Came closer, then drove away. |
| The same with mission 1 | 90, 69, 30, 27, 70 | Drove toward the player, then away. |

For a driver who should flee, `TASK_FLEE_PED` is the most direct. Mission numbers other than 1 and 8 are untested.

On foot, `TASK_FLEE_PED(ped, player)` after `SET_PED_FLEE_ATTRIBUTES(ped, 2, false)` left the ped where it was (run5). Palmhook fills the wrapper's two extra flee cells with the scripts' most common values (style 5, flags 0), so a mod cannot choose another style yet.

What works on foot: `TASK_GO_STRAIGHT_TO_COORD(ped, point, 3.0, 15000)` to a point about 60 m away from the player, given again every few seconds while the chase lasts. In run7 and run8b the ped ran off (3 m to 11 m in a few seconds, then out of view) where `TASK_FLEE_PED` alone had left them standing.

## Map markers

`BLIP_ADD_FOR_COORDS(style, position)` returns a handle, and `GET_BLIP_COORDS(handle)` reads the marker's position back while it is up (run7, run8b). `DOES_BLIP_EXIST(handle)` returned false for the same live handles in run8b, so do not use it to check a blip you made. The style hashes that worked: `blip_style_objective` `0x1857A152` and `blip_car` `0x682549AA`.

## Fixed layouts

These natives were generated with RDR2's separate x, y and z floats. Their wrappers load the point as one 16-byte vector, so the old layouts put y in the vector's z and shifted every later argument by a cell. They now take a vector and are written by hand, so the generator cannot bring the old layouts back. The later arguments are typed from how each wrapper reads them: a float load is a number, a test against zero is a boolean, a plain 4-byte load is an integer, and a 16-byte load the engine resolves as a handle is an entity.

The static check and the emulator pass with the new layouts. None of them has been called in game since the fix.

| Native | Arguments |
| --- | --- |
| `TASK_VEHICLE_DRIVE_TO_DESTINATION` | driver, vehicle, destination (vector), speed, driving flags, mode, stop range, a second range, boolean, boolean |
| `TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT` | driver, vehicle, target (vector), speed, number, integer, boolean |
| `ADD_VEG_MODIFIER_SPHERE` | centre (vector), radius, integer, integer, entity (nil for none) -> integer |
| `CREATE_MODEL_HIDE` | centre (vector), radius, model hash, boolean, boolean |
| `HAS_ENTITY_CLEAR_LOS_TO_COORD` | entity, point (vector), boolean, boolean -> boolean |
| `IS_POSITION_OCCUPIED` | point (vector), range, five booleans, entity to ignore (nil for none), boolean -> boolean |
| `SET_CAM_COORD` | camera, position (vector), boolean |
| `SET_CAM_ROT` | camera, rotation (vector), rotation order, boolean |
| `SET_POSITION_FOR_NULL_CONV_PED` | integer, integer, position (vector) |
| `SPAWNPOINTS_START_SEARCH` | centre (vector), number, number, integer, number, integer, number, number |
| `WAYPOINT_PLAYBACK_START_SHOOTING_AT_COORD` | ped, target (vector), boolean, integer, number (the generated layout had seven integers) |
| `_REGISTER_HATED_TARGETS_IN_AREA` | ped, centre (vector), radius, boolean |
| `_SET_ENTITY_COORDS_AND_HEADING_NO_OFFSET` | entity, position (vector), heading, boolean, boolean, number |
| `_SET_PAUSEMAP_COORDS_WITH_RADIUS` | centre (vector), radius, boolean |

No other catalog entry has a scalar argument where its wrapper makes a 16-byte load.

The scripts' most common values for `TASK_VEHICLE_DRIVE_TO_DESTINATION` are speed 15, 10 or 20; driving flags 0 or `0x00100014`; mode 6, 3 or 0; stop range 5; and false for both booleans.

## Probing more natives

[`examples/lua/native-probe`](../examples/lua/native-probe/README.md) calls every read-only native in the catalog once, one per tick, against the player and a nearby ped and vehicle. It records which ones fail or crash and can resume after a crash. Its results are leads for this page; add a native here only once someone has checked what it does.

The first full run (probe1, 2026-11-30, the build above, story mode, offline) called all 569 planned natives with no crash and no error: 566 returned a value and 3 were skipped on purpose (`GET_CLOSEST_VEHICLE`, and the two natives with known wrong layouts, `HAS_ENTITY_CLEAR_LOS_TO_COORD` and `IS_POSITION_OCCUPIED`). Those two layouts are now fixed. The second run (probe2, the same day, `natives/vector-layouts` a782bb7) called all 569 again, these two included with a vector, with no crash and no error ([`probe-runs/2026-11-30-probe2.json`](probe-runs/2026-11-30-probe2.json)). [`probe-runs/2026-11-30-probe1.json`](probe-runs/2026-11-30-probe1.json) lists each native with the arguments it got and the kind of result. The values themselves are left out. "Called without crashing" is all this shows; what each native means still needs its own check.
