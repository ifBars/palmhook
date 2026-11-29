# Mod menu

The Palmhook menu (`palmhook_menu.dll`, crate `crates/palmhook-menu`) is a trainer-style menu drawn in the style of the game's own pause and settings screens. It uses no game assets: headings use Bahnschrift and body text Segoe UI, read from the Windows fonts folder at run time.

It runs in game on ScarlettPort 0.5.7 with the Palmhook adapter. Items watched working in play so far: god mode, vehicle doors, sweat and wetness. Others are checked to call their natives correctly but have not been watched in play yet; giving weapons and spawning story characters are the main ones still to confirm. On VIctory-NVIDIA the in-game check is in progress.

## Install

Copy `palmhook_menu.dll` into the runtime's `mods` folder (see the install guide for [ScarlettPort](install/scarlettport.md) or [VIctory-NVIDIA](install/victory-nvidia.md)). Build it with:

```powershell
cargo build --release -p palmhook-menu
```

The menu reads by default. To let it change the game, start the runtime with `VI_COMPANION_MUTATION=1`; without it, changes show "Not available" with that hint.

| Variable | Meaning |
| --- | --- |
| `VI_COMPANION_MUTATION` | `1` lets the menu change the game |
| `VI_MOD_MENU_DIR` | Folder for `teleports.json` and `body-shapes.json` (default `palmhook-menu` in the folder the runtime starts in) |
| `VI_MOD_MENU_FONTS` | Folder with `bahnschrift.ttf`, `segoeui.ttf` and `seguisb.ttf` (default the Windows fonts folder) |
| `VI_MOD_MENU_LOG` | JSON-lines receipt: start-up facts, menu events and their results, overlay submits, and a status read every two seconds |
| `PALMHOOK_TRACE_NATIVES` | Record every native call (see [Reporting native issues](reporting-native-issues.md)) |

## Controls

| Action | Keyboard | Xbox | PlayStation |
| --- | --- | --- | --- |
| Open or close | F4, F5 or F8 | RB + X | R1 + Square |
| Open or close (alternative) | | RB + D-pad right | R1 + D-pad right |
| Up / down | Numpad 8 / 2 | D-pad up / down | D-pad up / down |
| Decrease / increase | Numpad 4 / 6 | D-pad left / right | D-pad left / right |
| Select or toggle | Numpad 5 | A | Cross |
| Back or close | Numpad 0, Backspace | B | Circle |
| Previous / next tab | Numpad 7 / 9 | LB / RB pressed alone | L1 / R1 pressed alone |

Held directions repeat. While the menu is open the runtime keeps these keys and buttons from the game, so navigating does not also move your character. The prompts follow the device you used last.

## Saved places and body shapes

`teleports.json` in the menu folder holds saved places:

```json
{ "places": [ { "name": "Pier", "position": [123.4, -567.8, 9.0], "heading": 90.0 } ] }
```

The Body shape page lists the game's body presets by name. Their values are game data, so the menu does not ship them: generate `body-shapes.json` from your own `PedBodyTypes.meta` with `tools/gen_body_shapes.py` and put it in the menu folder. Without it, the page says "Preset values not generated". No known native applies a body shape to a character yet, so the sliders only hold values.

## Cost

The runtimes run this game at low frame rates, so the menu is built to cost close to nothing. Closed, with nothing toggled on, it calls no natives. Open and idle, its logic takes about a microsecond a frame. Pictures are drawn on a worker thread only when something changed and handed to the runtime once. These figures come from the release build's tests against a fake game; they do not include the natives' own cost in game.

## Natives behind each feature

The rest of this page maps common menu features to the natives that do them, and lists the features this build has no named native for.

Setters change the game, so they need mutation enabled (`VI_COMPANION_MUTATION=1`). Without it they return `Unavailable`. Reads always work.

Every native here passes three checks against the game executable: its wrapper embeds the expected hash, the emulated wrapper reads and writes only the cells its layout fills, and the wrapper is found intact on the real mapped image. Where an item's effect hasn't been watched in play yet, its description follows the native name and the story scripts' use.

## Player

| Feature | Natives |
| --- | --- |
| God mode | `SET_ENTITY_INVINCIBLE`, `SET_ENTITY_PROOFS` |
| Restore health | `GET_ENTITY_MAX_HEALTH`, `SET_ENTITY_HEALTH`, `SET_ENTITY_MAX_HEALTH`, `SET_PED_MAX_HEALTH` |
| Faster health regeneration | `SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER`, `_SET_HEALTH_RECHARGE_MULTIPLIER` |
| Infinite stamina | `_SET_STAMINA_DEPLETION_MULTIPLIER` (0.0), `_SET_STAMINA_RECHARGE_MULTIPLIER`, `_RESTORE_PED_STAMINA`, `_RESET_PED_STAMINA`, `_GET_PED_STAMINA` |
| Never wanted | `_SET_DISABLE_PLAYER_WANTED_LEVEL`, `SET_MAX_WANTED_LEVEL` (0), `SET_EVERYONE_IGNORE_PLAYER` |
| Clear or read wanted level | `CLEAR_PLAYER_WANTED_LEVEL`, `GET_PLAYER_WANTED_LEVEL`, `IS_PLAYER_WANTED_LEVEL_GREATER`, `GET_WANTED_SCORE`, `GET_MAX_WANTED_LEVEL`, `GET_WANTED_LEVEL_THRESHOLD` |
| Invisibility | `SET_ENTITY_VISIBLE`, `SET_ENTITY_ALPHA`, `RESET_ENTITY_ALPHA`, `GET_ENTITY_ALPHA` |
| Disable ragdoll | `SET_PED_CAN_RAGDOLL`, `SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT`, `SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE`, `SET_RAGDOLL_BLOCKING_FLAGS`, `CLEAR_RAGDOLL_BLOCKING_FLAGS` |
| Disable collision, freeze, gravity | `SET_ENTITY_COLLISION`, `FREEZE_ENTITY_POSITION`, `SET_ENTITY_HAS_GRAVITY` |
| No-clip | `SET_ENTITY_COMPLETELY_DISABLE_COLLISION`, `GET_ENTITY_COLLISION_DISABLED`, with `SET_ENTITY_VELOCITY` or `SET_ENTITY_COORDS_NO_OFFSET` to move |
| Clean up the player | `CLEAR_PED_BLOOD_DAMAGE`, `CLEAR_PED_WETNESS`, `CLEAR_PED_ENV_DIRT` |
| Fireproof check, set on fire | `_GET_ENTITY_PROOFS`, `IS_ENTITY_ON_FIRE`, `START_ENTITY_FIRE`, `STOP_ENTITY_FIRE` |
| Suicide | `SET_ENTITY_HEALTH` (0) |
| Revive | `RESURRECT_PED`, `CLEAR_PED_TASKS_IMMEDIATELY` |
| Cash a ped carries | `GET_PED_MONEY`, `SET_PED_MONEY` |
| Movement speed | `SET_PED_MOVE_RATE_OVERRIDE` (1.0 is normal; the scripts go up to about 1.15) |
| Infinite breath | `SET_PED_MAX_TIME_UNDERWATER` (-1.0 for no limit), `SET_PED_MAX_TIME_IN_WATER` |
| Drunk | `_SET_PED_DRUNKNESS`, `_GET_PED_DRUNKNESS` |
| Wet or sweaty | `_SET_PED_WETNESS_AMOUNT`, `SET_PED_SWEAT` |
| Ped gravity | `SET_PED_GRAVITY` |
| Player state | `IS_PLAYER_DEAD`, `IS_PLAYER_PLAYING`, `IS_PED_FATALLY_INJURED`, `IS_PED_A_PLAYER`, `GET_PED_CAUSE_OF_DEATH` |
| Combat tuning | `_SET_ACCURACY_AGAINST_LOCAL_PLAYER_MODIFIER` (per ped; near 0.0 makes it miss), `_SET_PED_HEADSHOT_DAMAGE_MULTIPLIER`, `SET_AI_MELEE_WEAPON_DAMAGE_MODIFIER`, `RESET_AI_MELEE_WEAPON_DAMAGE_MODIFIER` |
| Player defence | `_SET_PLAYER_DEFENSE_TYPE_MODIFIER` (damage types 7, 8 and 10 in the scripts, meaning not yet known), `_SET_AI_PLAYER_DEFENSE_MODIFIER_AGAINST_AI` |

## Teleport

| Feature | Natives |
| --- | --- |
| To coordinates | `SET_ENTITY_COORDS`, `_SET_ENTITY_COORDS_AND_HEADING`, or the game's own streaming teleport `START_PLAYER_TELEPORT` with `IS_PLAYER_TELEPORT_ACTIVE` |
| To the map waypoint | `IS_WAYPOINT_ACTIVE`, `_GET_WAYPOINT_COORDS` |
| Load the destination first | `LOAD_SCENE_START_SPHERE`, `IS_LOAD_SCENE_LOADED`, `LOAD_SCENE_STOP`, `REQUEST_COLLISION_AT_COORD` |
| Ground height at a point | `GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD`, through `get_ground_z` or `get_ground_z_and_normal` |
| Forward | `GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS` with offset `(0, distance, 0)` |
| Into the nearest vehicle | `GET_CLOSEST_VEHICLE`, `TASK_WARP_PED_INTO_VEHICLE` |
| Save and return | `GET_ENTITY_COORDS`, `GET_ENTITY_HEADING`, kept by your mod |

The waypoint has no reliable ground height. Call `natives.get_ground_z(Vector3::new(x, y, 1000.0))` to find it. The game probes straight down from that point to a height of -1000 and returns the first surface it hits, so a high start lands on the highest roof or terrain. It returns `None` when it finds nothing. The game only probes collision it has loaded, so stream the area first, then call it again on later ticks until it returns a height. `get_ground_z_and_normal` also returns the surface normal.

## Vehicles

| Feature | Natives |
| --- | --- |
| Current vehicle | `GET_VEHICLE_PED_IS_USING`, `GET_LAST_DRIVEN_VEHICLE`, `IS_PED_IN_ANY_VEHICLE` |
| Vehicle god mode | `SET_ENTITY_INVINCIBLE`, `SET_ENTITY_PROOFS`, `SET_VEHICLE_STRONG`, `SET_VEHICLE_CAN_BREAK`, `SET_VEHICLE_WHEELS_CAN_BREAK`, `SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED`, `SET_DISABLE_VEHICLE_ENGINE_FIRES`, `SET_DISABLE_VEHICLE_PETROL_TANK_FIRES`, `SET_VEHICLE_EXPLODES_ON_HIGH_EXPLOSION_DAMAGE`, `SET_VEHICLE_HAS_STRONG_AXLES`, `SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE` |
| Repair | `SET_VEHICLE_FIXED`, `SET_VEHICLE_ENGINE_HEALTH`, `SET_VEHICLE_BODY_HEALTH`, `SET_VEHICLE_PETROL_TANK_HEALTH` |
| Read damage and state | `GET_VEHICLE_ENGINE_HEALTH`, `GET_VEHICLE_BODY_HEALTH`, `GET_VEHICLE_PETROL_TANK_HEALTH`, `IS_VEHICLE_DRIVEABLE`, `IS_VEHICLE_STOPPED`, `IS_VEHICLE_ON_ALL_WHEELS`, `GET_DRIVER_OF_VEHICLE` |
| Clean, dirt level | `SET_VEHICLE_DIRT_LEVEL`, `_SET_VEHICLE_MUD_LEVEL`, `_SET_VEHICLE_WET_LEVEL` |
| Not stolen | `SET_VEHICLE_IS_STOLEN`, `SET_VEHICLE_INFLUENCES_WANTED_LEVEL` |
| Handbrake, disable | `SET_VEHICLE_HANDBRAKE`, `SET_VEHICLE_UNDRIVEABLE` |
| Flip upright | `SET_VEHICLE_ON_GROUND_PROPERLY` |
| Bulletproof tyres | `SET_VEHICLE_TYRES_CAN_BURST` |
| Doors | `SET_VEHICLE_DOOR_OPEN`, `SET_VEHICLE_DOOR_SHUT`, `SET_VEHICLE_DOORS_SHUT`, `SET_VEHICLE_DOORS_LOCKED`, `SET_VEHICLE_INDIVIDUAL_DOORS_LOCKED`, `GET_VEHICLE_DOOR_LOCK_STATUS`, `SET_VEHICLE_DOOR_BROKEN` |
| Windows | `REMOVE_VEHICLE_WINDOW` |
| Engine and lights | `SET_VEHICLE_ENGINE_ON`, `SET_VEHICLE_ENGINE_CAN_DEGRADE`, `SET_VEHICLE_LIGHTS`, `_SET_ENTITY_LIGHTS_ENABLED`, `SET_VEHICLE_HAS_UNBREAKABLE_LIGHTS` |
| Horn and siren | `SET_HORN_ENABLED`, `SET_SIREN_WITH_NO_DRIVER` |
| Explode | `EXPLODE_VEHICLE`, `SET_ALLOW_VEHICLE_EXPLODES_ON_CONTACT` |
| Speed | `SET_VEHICLE_FORWARD_SPEED`, `MODIFY_VEHICLE_TOP_SPEED`, `GET_VEHICLE_ESTIMATED_MAX_SPEED`, `GET_ENTITY_SPEED` |
| Change seat | `GET_PED_IN_VEHICLE_SEAT`, `IS_VEHICLE_SEAT_FREE`, `GET_SEAT_PED_IS_USING`, `SET_PED_INTO_VEHICLE`, `TASK_SHUFFLE_TO_NEXT_VEHICLE_SEAT` |
| Vehicle gravity | `SET_ENTITY_HAS_GRAVITY` |
| Model checks | `REQUEST_MODEL`, `HAS_MODEL_LOADED`, `IS_MODEL_VALID`, `IS_MODEL_A_VEHICLE`, `IS_MODEL_A_PED`, `SET_MODEL_AS_NO_LONGER_NEEDED` |

## Weapons

| Feature | Natives |
| --- | --- |
| Give a loadout or one weapon | `_GIVE_WEAPON_COLLECTION_TO_PED` with `hashes::loadouts` or `hashes::weapon_loadouts` (see [Reference data](reference-data.md)) |
| Select or check a weapon | `SET_CURRENT_PED_WEAPON`, `HAS_PED_GOT_WEAPON`, `IS_WEAPON_VALID`, `GET_BEST_PED_WEAPON`, `IS_WEAPON_A_GUN`, `IS_WEAPON_MELEE_WEAPON` |
| Damage a ped deals to the player | `SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER` |
| Infinite ammo and clip | `_SET_PED_INFINITE_AMMO_CLIP`, `_REFILL_AMMO_IN_CURRENT_PED_WEAPON`, `SET_PED_AMMO_BY_TYPE` with `GET_PED_AMMO_TYPE_FROM_WEAPON` |
| Read ammo | `GET_PED_AMMO_BY_TYPE`, `GET_MAX_AMMO_IN_CLIP` |
| Remove ammo | `_REMOVE_ALL_PED_AMMO` |

## World

| Feature | Natives |
| --- | --- |
| Weather | `SET_WEATHER_TYPE`, `_SET_WEATHER_TYPE_FROZEN`, `CLEAR_OVERRIDE_WEATHER`, `CLEAR_WEATHER_TYPE_PERSIST`, `SET_RAIN`, `SET_WIND_SPEED`, `FORCE_LIGHTNING_FLASH`; the current and coming weather from `_GET_PREV_WEATHER_TYPE_HASH_NAME` and `_GET_NEXT_WEATHER_TYPE_HASH_NAME`; rain, snow and wind from `GET_RAIN_LEVEL`, `GET_SNOW_LEVEL`, `GET_WIND_SPEED`; a flash at a point with `_FORCE_LIGHTNING_FLASH_AT_COORDS` |
| Time of day and date | `SET_CLOCK_TIME`, `ADVANCE_CLOCK_TIME_TO`, `ADD_TO_CLOCK_TIME`, `SET_CLOCK_DATE`, `GET_CLOCK_DAY_OF_WEEK`, `GET_CLOCK_HOURS`, `GET_CLOCK_MINUTES`, `GET_CLOCK_SECONDS`, `GET_CLOCK_DAY_OF_MONTH`, `GET_CLOCK_MONTH`, `GET_CLOCK_YEAR` |
| Freeze time | `PAUSE_CLOCK` |
| Time scale | `SET_TIME_SCALE` |
| Partial blackout | `_DISABLE_FAR_ARTIFICIAL_LIGHTS`, `CLEAR_TIMECYCLE_MODIFIER` |
| Traffic and pedestrian density (call every frame) | `SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME`, `SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME`, `SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME`, `_SET_AMBIENT_PED_DENSITY_MULTIPLIER_THIS_FRAME`, `SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME`, `SET_RANDOM_BOATS`, `SET_RANDOM_TRAINS` |
| Fewer police | `SET_CREATE_RANDOM_COPS`, `SET_MAX_WANTED_LEVEL`, `CANCEL_ALL_POLICE_REPORTS` |
| Clear nearby peds and vehicles | `CLEAR_AREA` |
| Explosions and fire | `ADD_EXPLOSION`, `STOP_FIRE_IN_RANGE` |

## NPCs

| Feature | Natives |
| --- | --- |
| Spawn a story character | `_FORCE_SPAWN_PERSCHAR`, `_FORCE_DESPAWN_PERSCHAR`, with `GET_PERSCHAR_FROM_NAME_HASH` and a name from `hashes::characters` |
| Kill, heal or freeze a ped | `SET_ENTITY_HEALTH`, `FREEZE_ENTITY_POSITION` |
| Bodyguard that follows the player | `GET_PED_GROUP_INDEX` on the player, then `SET_PED_AS_GROUP_MEMBER`; `REMOVE_PED_FROM_GROUP` |
| Attack, flee, wander | `TASK_COMBAT_PED`, `TASK_FLEE_PED`, `TASK_WANDER_STANDARD`, `CLEAR_PED_TASKS` |
| Combat skill | `SET_PED_ACCURACY`, `SET_PED_COMBAT_ABILITY`, `SET_PED_COMBAT_ATTRIBUTES` |
| Relationships | `SET_PED_RELATIONSHIP_GROUP_HASH`, `GET_PED_RELATIONSHIP_GROUP_HASH`, `SET_RELATIONSHIP_BETWEEN_GROUPS` |
| Keep a spawned entity | `SET_ENTITY_AS_MISSION_ENTITY` |

Group handles are carried as opaque entity references, so they also go stale after a world reset.

## Display

| Feature | Natives |
| --- | --- |
| Coordinates, heading, speed | `GET_ENTITY_COORDS`, `GET_ENTITY_HEADING`, `GET_ENTITY_SPEED`, `GET_ENTITY_SPEED_VECTOR` |
| FPS | `GET_FRAME_TIME`, `GET_FRAME_COUNT` |
| Model hashes | `GET_ENTITY_MODEL` |
| Camera | `GET_GAMEPLAY_CAM_COORD`, `GET_GAMEPLAY_CAM_ROT`, `GET_GAMEPLAY_CAM_FOV`; whichever camera is rendering from `GET_FINAL_RENDERED_CAM_COORD`, `GET_FINAL_RENDERED_CAM_ROT`, `GET_FINAL_RENDERED_CAM_FOV` |

The SDK has no drawing natives yet, so a menu draws its own overlay for now.

## Every other named native

Beyond the natives above, the SDK carries 913 more of the named natives the scripts call, so 1,191 in all. Their argument types come from the RDR2 native database, matched by name because this build's hashes differ, and fitted to the cells the scripts pass here. A native is included only when exactly one layout fits, it takes no pointer or string, and it passes the same three checks as the rest: wrapper and hash in the executable, emulated reads and writes, and the real mapped image. Natives whose names read state (`GET_`, `IS_`, `HAS_`, `DOES_` and similar) are read-only; the others need mutation enabled.

They have no typed helpers yet. Call them with `invoke`:

```rust
let ped = natives.player_ped_id()?;
let alive = natives.invoke(Native::IsPedInCombat, &[Value::Entity(ped), Value::Entity(EntityRef::NONE)])?;
```

The generator is `tools/gen_named_natives.py`. Natives it left out after a failed check are listed in `tools/generated-excluded.json`. What each argument means comes from RDR2's descriptions, so check a native's effect before relying on it.

## Not available yet

These features have no named native in this build, or only natives that take script-memory pointers, which the SDK does not marshal.

| Feature | Why |
| --- | --- |
| Spawn a vehicle, ped or object | The creation natives are only called by hash, and their layouts cannot be identified from the scripts alone. A passive in-game trace will name them. |
| Delete an entity | `DELETE_PED`, `DELETE_VEHICLE` and `DELETE_ENTITY` take a pointer to the handle. |
| Map blips | `BLIP_ADD_FOR_COORDS` takes plain arguments, but `REMOVE_BLIP` takes a pointer to the handle, so a mod could add blips it cannot remove. |
| Read the current weapon or its max ammo | `GET_CURRENT_PED_WEAPON` and `GET_MAX_AMMO` write through a script-memory pointer. `GET_BEST_PED_WEAPON` is the nearest. |
| Story cash | Stored in a stat. The `STAT_ID_*` natives take script-memory pointers. |
| Armour, super jump and swim speed | No named natives in this build. Run speed is covered by `SET_PED_MOVE_RATE_OVERRIDE`. |
| Vehicle colours, plates, upgrades, power and torque | No named natives in this build. `MODIFY_VEHICLE_TOP_SPEED` is the nearest. |
| Explosive, incendiary ammo and damage multipliers | No named natives for the player. |
| Special ability meter | `_SPECIAL_ABILITY_SET_*` exist, but their argument meaning is unclear. |
| World gravity, HUD and minimap toggles, camera FOV | No named setters for the gameplay camera, HUD or radar. |
| Disable police dispatch | `_ENABLE_DISPATCH_LAW_2` exists, but its first argument is unidentified. |

## Example

From `website/examples/menu.rs`, which the SDK's tests compile.

```rust
// Mod menu actions. Setters need mutation enabled.
use palmhook::{Native, NativeContext, NativeError, Vector3, joaat};

fn teleport_to_waypoint(natives: &mut NativeContext) -> Result<bool, NativeError> {
    if !natives.is_waypoint_active()? {
        return Ok(false);
    }
    let player = natives.player_ped_id()?;
    let target = natives.get_waypoint_coords()?;
    natives.load_scene_start_sphere(target, 20.0, 0)?;
    natives.set_entity_coords(player, target)?;
    Ok(true)
}

fn god_mode(natives: &mut NativeContext, on: bool) -> Result<(), NativeError> {
    let player = natives.player_ped_id()?;
    natives.set_entity_invincible(player, on)?;
    natives.set_ped_can_ragdoll(player, !on)?;
    natives.set_disable_player_wanted_level(player, on)
}

fn repair_vehicle(natives: &mut NativeContext) -> Result<(), NativeError> {
    let player = natives.player_ped_id()?;
    let vehicle = natives.get_vehicle_ped_is_using(player)?;
    if vehicle.is_none() {
        return Ok(());
    }
    natives.set_vehicle_fixed(vehicle)?;
    natives.entity_float(Native::SetVehicleDirtLevel, vehicle, 0.0)?;
    natives.set_vehicle_on_ground_properly(vehicle).map(drop)
}

fn spawn_lucia_bodyguard(natives: &mut NativeContext) -> Result<(), NativeError> {
    let player = natives.player_ped_id()?;
    let lucia = natives.get_perschar_from_name_hash(joaat("player_lucia"))?;
    let ped = natives.force_spawn_perschar(lucia)?;
    let group = natives.get_ped_group_index(player)?;
    natives.set_ped_as_group_member(ped, group)?;
    let beside = natives.get_offset_from_entity_in_world_coords(player, Vector3::new(1.5, 0.0, 0.0))?;
    natives.set_entity_coords(ped, beside)
}
```
