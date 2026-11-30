/// Logical SDK types. One value may occupy several game VM cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    Unit,
    Entity,
    Model,
    PersistentCharacter,
    Outfit,
    WorldPosition,
    Vector,
    Projection,
    Boolean,
    Float,
    Unsigned,
    Int,
    Hash,
    /// A ground probe: the ground height and surface normal, if any.
    Ground,
    /// An outfit item key: item hash (low) and variant hash (high) in one cell.
    ItemKey,
    /// Item keys the game writes into a script array (an output only).
    ItemKeys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeInfo {
    pub namespace: &'static str,
    pub name: &'static str,
    pub arguments: &'static [ValueKind],
    pub result: ValueKind,
    /// Values the native writes through pointers, in order, besides its
    /// result. Read them with [`crate::NativeContext::invoke_with_outputs`].
    pub outputs: &'static [ValueKind],
    /// Changes game state. Backends refuse these until mutation is enabled
    /// for a verified build and phase.
    pub mutates: bool,
}

macro_rules! natives {
    ($($variant:ident: $namespace:literal, $name:literal, [$($arg:ident),*] -> $result:ident $(+ [$($out:ident),*])? $(, $mutates:ident)?;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum Native { $($variant,)+ }

        pub const NATIVES: &[Native] = &[$(Native::$variant,)+];

        impl Native {
            pub const fn info(self) -> NativeInfo {
                match self {
                    $(Self::$variant => NativeInfo {
                        namespace: $namespace,
                        name: $name,
                        arguments: &[$(ValueKind::$arg),*],
                        result: ValueKind::$result,
                        outputs: &[$($(ValueKind::$out),*)?],
                        mutates: natives!(@mutates $($mutates)?),
                    },)+
                }
            }
        }
    };
    (@mutates) => { false };
    (@mutates mutates) => { true };
}

// Logical operations. `-> Boolean + [Hash]` reads: returns a Boolean and
// writes a Hash through a pointer. The active backend supplies the build's hash mapping
// and binary layout. Names come from the decompiler and are leads; the hash,
// wrapper and layout in a build profile are the verified facts.
natives! {
    GetEntityModel: "ENTITY", "GET_ENTITY_MODEL", [Entity] -> Model;
    DoesEntityExist: "ENTITY", "DOES_ENTITY_EXIST", [Entity] -> Boolean;
    GetEntityCoords: "ENTITY", "GET_ENTITY_COORDS", [Entity] -> WorldPosition;
    GetEntityHeading: "ENTITY", "GET_ENTITY_HEADING", [Entity] -> Float;
    GetGameTimer: "MISC", "GET_GAME_TIMER", [] -> Unsigned;
    GetPerscharOutfit: "PERSCHAR", "_GET_PERSCHAR_OUTFIT", [Hash] -> Outfit;
    SetPerscharOutfit: "PERSCHAR", "_SET_PERSCHAR_OUTFIT", [Hash, Outfit] -> Unit, mutates;
    GetScreenCoordFromWorldCoord: "GRAPHICS", "GET_SCREEN_COORD_FROM_WORLD_COORD", [WorldPosition] -> Projection;

    // Identity
    PlayerPedId: "PLAYER", "PLAYER_PED_ID", [] -> Entity;
    GetPlayerIndex: "PLAYER", "GET_PLAYER_INDEX", [] -> Int;
    GetPlayerCharacterNameHash: "PLAYER", "_0x6BB683FC651CCE47", [Int] -> Hash;
    GetPerscharIndexFromPedIndex: "PERSCHAR", "_GET_PERSCHAR_INDEX_FROM_PED_INDEX", [Entity] -> PersistentCharacter;
    GetPerscharPedIndex: "PERSCHAR", "_GET_PERSCHAR_PED_INDEX", [PersistentCharacter] -> Entity;
    GetPerscharNameHash: "PERSCHAR", "_0xE14D40F7F7B2B95D", [PersistentCharacter] -> Hash;
    GetPerscharFromNameHash: "PERSCHAR", "_0xCFF4391AEED220A9", [Hash] -> PersistentCharacter;
    IsPersistentCharacterValid: "PERSCHAR", "_IS_PERSISTENT_CHARACTER_VALID", [PersistentCharacter] -> Boolean;
    IsEntityDead: "ENTITY", "IS_ENTITY_DEAD", [Entity] -> Boolean;

    // Actor state
    GetEntityVelocity: "ENTITY", "GET_ENTITY_VELOCITY", [Entity] -> Vector;
    GetEntitySpeed: "ENTITY", "GET_ENTITY_SPEED", [Entity] -> Float;
    GetEntityRotation: "ENTITY", "GET_ENTITY_ROTATION", [Entity] -> Vector;
    GetEntityHealth: "ENTITY", "GET_ENTITY_HEALTH", [Entity] -> Int;
    IsPedInAnyVehicle: "PED", "IS_PED_IN_ANY_VEHICLE", [Entity] -> Boolean;
    IsPedStill: "TASK", "IS_PED_STILL", [Entity] -> Boolean;
    IsPedWalking: "TASK", "IS_PED_WALKING", [Entity] -> Boolean;
    IsPedRunning: "TASK", "IS_PED_RUNNING", [Entity] -> Boolean;
    IsPedSprinting: "TASK", "IS_PED_SPRINTING", [Entity] -> Boolean;
    IsPedJumping: "PED", "IS_PED_JUMPING", [Entity] -> Boolean;
    IsPedClimbing: "PED", "IS_PED_CLIMBING", [Entity] -> Boolean;
    IsPedRagdoll: "PED", "IS_PED_RAGDOLL", [Entity] -> Boolean;
    IsPedDeadOrDying: "PED", "IS_PED_DEAD_OR_DYING", [Entity] -> Boolean;
    GetFrameTime: "MISC", "GET_FRAME_TIME", [] -> Float;

    // Story phase and script context
    IsPlayerSwitchInProgress: "PLAYER", "IS_PLAYER_SWITCH_IN_PROGRESS", [] -> Boolean;
    IsScreenFadedOut: "CAM", "IS_SCREEN_FADED_OUT", [] -> Boolean;
    IsScreenFadedIn: "CAM", "IS_SCREEN_FADED_IN", [] -> Boolean;
    GetIsLoadingScreenActive: "CAM", "GET_IS_LOADING_SCREEN_ACTIVE", [] -> Boolean;
    IsCinematicCamRendering: "CAM", "IS_CINEMATIC_CAM_RENDERING", [] -> Boolean;
    GetHashOfThisScriptName: "SCRIPT", "GET_HASH_OF_THIS_SCRIPT_NAME", [] -> Hash;
    GetIdOfThisThread: "SCRIPT", "GET_ID_OF_THIS_THREAD", [] -> Int;
    // Gameplay camera rotation in degrees (pitch, roll, yaw).
    GetGameplayCamRot: "CAM", "GET_GAMEPLAY_CAM_ROT", [] -> Vector;

    // Remote protagonist (puppet) control
    SetEntityCoordsNoOffset: "ENTITY", "SET_ENTITY_COORDS_NO_OFFSET", [Entity, Vector] -> Unit, mutates;
    SetEntityHeading: "ENTITY", "SET_ENTITY_HEADING", [Entity, Float] -> Unit, mutates;
    ClearPedTasks: "TASK", "CLEAR_PED_TASKS", [Entity] -> Unit, mutates;
    SetPedDesiredMoveBlendRatio: "TASK", "SET_PED_DESIRED_MOVE_BLEND_RATIO", [Entity, Float] -> Unit, mutates;
    SetBlockingOfNonTemporaryEvents: "PED", "SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", [Entity, Boolean] -> Unit, mutates;
    SetPedKeepTask: "PED", "SET_PED_KEEP_TASK", [Entity, Boolean] -> Unit, mutates;
    TaskPersistentCharacter: "TASK", "TASK_PERSISTENT_CHARACTER", [Entity] -> Unit, mutates;
    // Target, move speed and timeout in milliseconds.
    TaskGoStraightToCoord: "TASK", "TASK_GO_STRAIGHT_TO_COORD", [Entity, Vector, Float, Int] -> Unit, mutates;
    TaskJump: "TASK", "TASK_JUMP", [Entity] -> Unit, mutates;
    CreatePersistentCharacter: "PERSCHAR", "_CREATE_PERSISTENT_CHARACTER", [Hash] -> PersistentCharacter, mutates;
    ForceSpawnPerschar: "PERSCHAR", "_FORCE_SPAWN_PERSCHAR", [PersistentCharacter] -> Entity, mutates;
    ForceDespawnPerschar: "PERSCHAR", "_FORCE_DESPAWN_PERSCHAR", [PersistentCharacter] -> Unit, mutates;
    // Give the player control of another ped (the story protagonist swap).
    ChangePlayerPed: "PLAYER", "_0x0AB768C90340657C", [Int, Entity] -> Boolean, mutates;

    // Mod menu: player, wanted level, teleport, vehicles, models, weapons, money, world
    SetEntityInvincible: "ENTITY", "SET_ENTITY_INVINCIBLE", [Entity, Boolean] -> Unit, mutates;
    SetPedCanRagdoll: "PED", "SET_PED_CAN_RAGDOLL", [Entity, Boolean] -> Unit, mutates;
    SetEntityHealth: "ENTITY", "SET_ENTITY_HEALTH", [Entity, Int] -> Unit, mutates;
    GetEntityMaxHealth: "ENTITY", "GET_ENTITY_MAX_HEALTH", [Entity] -> Int;
    GetPedMaxHealth: "PED", "GET_PED_MAX_HEALTH", [Entity] -> Int;
    SetPedMaxHealth: "PED", "SET_PED_MAX_HEALTH", [Entity, Int] -> Unit, mutates;
    RestorePedStamina: "PED", "_RESTORE_PED_STAMINA", [Entity, Float] -> Unit, mutates;
    GetPlayerWantedLevel: "PLAYER", "GET_PLAYER_WANTED_LEVEL", [Entity] -> Int;
    ClearPlayerWantedLevel: "PLAYER", "CLEAR_PLAYER_WANTED_LEVEL", [Entity] -> Unit, mutates;
    SetMaxWantedLevel: "PLAYER", "SET_MAX_WANTED_LEVEL", [Int] -> Unit, mutates;
    SetDisablePlayerWantedLevel: "PLAYER", "_SET_DISABLE_PLAYER_WANTED_LEVEL", [Entity, Boolean] -> Unit, mutates;
    SetEntityCoords: "ENTITY", "SET_ENTITY_COORDS", [Entity, Vector] -> Unit, mutates;
    SetEntityCoordsAndHeading: "ENTITY", "_SET_ENTITY_COORDS_AND_HEADING", [Entity, Vector, Float] -> Unit, mutates;
    StartPlayerTeleport: "PLAYER", "START_PLAYER_TELEPORT", [Int, Vector, Float] -> Unit, mutates;
    StopPlayerTeleport: "PLAYER", "STOP_PLAYER_TELEPORT", [] -> Unit, mutates;
    IsPlayerTeleportActive: "PLAYER", "IS_PLAYER_TELEPORT_ACTIVE", [] -> Boolean;
    GetVehiclePedIsUsing: "PED", "GET_VEHICLE_PED_IS_USING", [Entity] -> Entity;
    SetVehicleFixed: "VEHICLE", "SET_VEHICLE_FIXED", [Entity] -> Unit, mutates;
    SetVehicleEngineOn: "VEHICLE", "SET_VEHICLE_ENGINE_ON", [Entity, Boolean] -> Unit, mutates;
    SetVehicleEngineHealth: "VEHICLE", "SET_VEHICLE_ENGINE_HEALTH", [Entity, Float] -> Unit, mutates;
    SetPedIntoVehicle: "PED", "SET_PED_INTO_VEHICLE", [Entity, Entity, Int] -> Unit, mutates;
    SetVehicleForwardSpeed: "VEHICLE", "SET_VEHICLE_FORWARD_SPEED", [Entity, Float] -> Unit, mutates;
    RequestModel: "STREAMING", "REQUEST_MODEL", [Model] -> Unit;
    HasModelLoaded: "STREAMING", "HAS_MODEL_LOADED", [Model] -> Boolean;
    IsModelValid: "STREAMING", "IS_MODEL_VALID", [Model] -> Boolean;
    IsModelAVehicle: "STREAMING", "IS_MODEL_A_VEHICLE", [Model] -> Boolean;
    IsModelAPed: "STREAMING", "IS_MODEL_A_PED", [Model] -> Boolean;
    SetCurrentPedWeapon: "WEAPON", "SET_CURRENT_PED_WEAPON", [Entity, Hash, Boolean] -> Unit, mutates;
    HasPedGotWeapon: "WEAPON", "HAS_PED_GOT_WEAPON", [Entity, Hash] -> Boolean;
    SetPedAmmoByType: "WEAPON", "SET_PED_AMMO_BY_TYPE", [Entity, Hash, Int] -> Unit, mutates;
    GetPedAmmoTypeFromWeapon: "WEAPON", "GET_PED_AMMO_TYPE_FROM_WEAPON", [Entity, Hash] -> Hash;
    SetPedInfiniteAmmoClip: "WEAPON", "_SET_PED_INFINITE_AMMO_CLIP", [Entity, Boolean] -> Unit, mutates;
    GiveWeaponCollectionToPed: "WEAPON", "_GIVE_WEAPON_COLLECTION_TO_PED", [Entity, Hash] -> Unit, mutates;
    IsWeaponValid: "WEAPON", "IS_WEAPON_VALID", [Hash] -> Boolean;
    GetPedMoney: "PED", "GET_PED_MONEY", [Entity] -> Int;
    SetPedMoney: "PED", "SET_PED_MONEY", [Entity, Int] -> Unit, mutates;
    SetClockTime: "CLOCK", "SET_CLOCK_TIME", [Int, Int, Int] -> Unit, mutates;
    PauseClock: "CLOCK", "PAUSE_CLOCK", [Boolean] -> Unit, mutates;
    GetClockHours: "CLOCK", "GET_CLOCK_HOURS", [] -> Int;
    GetClockMinutes: "CLOCK", "GET_CLOCK_MINUTES", [] -> Int;
    SetWeatherType: "MISC", "SET_WEATHER_TYPE", [Hash] -> Unit, mutates;
    ClearOverrideWeather: "MISC", "CLEAR_OVERRIDE_WEATHER", [] -> Unit, mutates;
    SetWeatherTypeFrozen: "MISC", "_SET_WEATHER_TYPE_FROZEN", [Boolean] -> Unit, mutates;

    // Mod menu, second batch: entity state, vehicles, world, NPCs
    GetWaypointCoords: "HUD", "_GET_WAYPOINT_COORDS", [] -> Vector;
    IsWaypointActive: "HUD", "IS_WAYPOINT_ACTIVE", [] -> Boolean;
    LoadSceneStartSphere: "STREAMING", "LOAD_SCENE_START_SPHERE", [Vector, Float, Int] -> Boolean;
    LoadSceneStop: "STREAMING", "LOAD_SCENE_STOP", [] -> Unit;
    IsLoadSceneLoaded: "STREAMING", "IS_LOAD_SCENE_LOADED", [] -> Boolean;
    IsLoadSceneActive: "STREAMING", "IS_LOAD_SCENE_ACTIVE", [] -> Boolean;
    RequestCollisionAtCoord: "STREAMING", "REQUEST_COLLISION_AT_COORD", [Vector] -> Unit;
    SetModelAsNoLongerNeeded: "STREAMING", "SET_MODEL_AS_NO_LONGER_NEEDED", [Model] -> Unit;
    SetEveryoneIgnorePlayer: "PLAYER", "SET_EVERYONE_IGNORE_PLAYER", [Entity, Boolean] -> Unit, mutates;
    SetEntityVisible: "ENTITY", "SET_ENTITY_VISIBLE", [Entity, Boolean] -> Unit, mutates;
    IsEntityVisible: "ENTITY", "IS_ENTITY_VISIBLE", [Entity] -> Boolean;
    SetEntityCollision: "ENTITY", "SET_ENTITY_COLLISION", [Entity, Boolean] -> Unit, mutates;
    SetEntityHasGravity: "ENTITY", "SET_ENTITY_HAS_GRAVITY", [Entity, Boolean] -> Unit, mutates;
    FreezeEntityPosition: "ENTITY", "FREEZE_ENTITY_POSITION", [Entity, Boolean] -> Unit, mutates;
    SetEntityProofs: "ENTITY", "SET_ENTITY_PROOFS", [Entity, Int, Boolean] -> Unit, mutates;
    SetEntityMaxHealth: "ENTITY", "SET_ENTITY_MAX_HEALTH", [Entity, Int] -> Unit, mutates;
    SetEntityAlpha: "ENTITY", "SET_ENTITY_ALPHA", [Entity, Int] -> Unit, mutates;
    ResetEntityAlpha: "ENTITY", "RESET_ENTITY_ALPHA", [Entity] -> Unit, mutates;
    SetEntityAsMissionEntity: "ENTITY", "SET_ENTITY_AS_MISSION_ENTITY", [Entity, Boolean, Boolean] -> Unit, mutates;
    SetPedCanBeKnockedOffVehicle: "PED", "SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE", [Entity, Int] -> Unit, mutates;
    SetPedCanRagdollFromPlayerImpact: "PED", "SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT", [Entity, Boolean] -> Unit, mutates;
    ClearPedBloodDamage: "PED", "CLEAR_PED_BLOOD_DAMAGE", [Entity] -> Unit, mutates;
    ClearPedWetness: "PED", "CLEAR_PED_WETNESS", [Entity] -> Unit, mutates;
    SetPedConfigFlag: "PED", "SET_PED_CONFIG_FLAG", [Entity, Int, Boolean] -> Unit, mutates;
    GetPedConfigFlag: "PED", "GET_PED_CONFIG_FLAG", [Entity, Int] -> Boolean;
    ResurrectPed: "PED", "RESURRECT_PED", [Entity] -> Unit, mutates;
    ClearPedTasksImmediately: "TASK", "CLEAR_PED_TASKS_IMMEDIATELY", [Entity] -> Unit, mutates;
    SetPlayerHealthRechargeMultiplier: "PLAYER", "SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER", [Int, Float] -> Unit, mutates;
    SetHealthRechargeMultiplier: "PED", "_SET_HEALTH_RECHARGE_MULTIPLIER", [Entity, Float] -> Unit, mutates;
    SetStaminaDepletionMultiplier: "PED", "_SET_STAMINA_DEPLETION_MULTIPLIER", [Entity, Float] -> Unit, mutates;
    GetPedStamina: "PED", "_GET_PED_STAMINA", [Entity] -> Float;
    GetPedMaxStamina: "PED", "_GET_PED_MAX_STAMINA", [Entity] -> Float;
    SetEntityVelocity: "ENTITY", "SET_ENTITY_VELOCITY", [Entity, Vector] -> Unit, mutates;
    GetEntityForwardVector: "ENTITY", "GET_ENTITY_FORWARD_VECTOR", [Entity] -> Vector;
    GetEntitySpeedVector: "ENTITY", "GET_ENTITY_SPEED_VECTOR", [Entity] -> Vector;
    GetOffsetFromEntityInWorldCoords: "ENTITY", "GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS", [Entity, Vector] -> Vector;
    SetEntityRotation: "ENTITY", "SET_ENTITY_ROTATION", [Entity, Vector] -> Unit, mutates;
    GetGameplayCamCoord: "CAM", "GET_GAMEPLAY_CAM_COORD", [] -> Vector;
    GetGameplayCamFov: "CAM", "GET_GAMEPLAY_CAM_FOV", [] -> Float;
    GetLastDrivenVehicle: "VEHICLE", "GET_LAST_DRIVEN_VEHICLE", [] -> Entity;
    GetPedInVehicleSeat: "VEHICLE", "GET_PED_IN_VEHICLE_SEAT", [Entity, Int] -> Entity;
    IsVehicleSeatFree: "VEHICLE", "IS_VEHICLE_SEAT_FREE", [Entity, Int] -> Boolean;
    GetSeatPedIsUsing: "PED", "GET_SEAT_PED_IS_USING", [Entity] -> Int;
    GetClosestVehicle: "VEHICLE", "GET_CLOSEST_VEHICLE", [Vector, Float, Model, Int] -> Entity;
    SetVehicleDirtLevel: "VEHICLE", "SET_VEHICLE_DIRT_LEVEL", [Entity, Float] -> Unit, mutates;
    SetVehicleTyresCanBurst: "VEHICLE", "SET_VEHICLE_TYRES_CAN_BURST", [Entity, Boolean] -> Unit, mutates;
    SetVehicleWheelsCanBreak: "VEHICLE", "SET_VEHICLE_WHEELS_CAN_BREAK", [Entity, Boolean] -> Unit, mutates;
    SetVehicleCanBeVisiblyDamaged: "VEHICLE", "SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED", [Entity, Boolean] -> Unit, mutates;
    SetVehicleCanBreak: "VEHICLE", "SET_VEHICLE_CAN_BREAK", [Entity, Boolean] -> Unit, mutates;
    SetVehicleEngineCanDegrade: "VEHICLE", "SET_VEHICLE_ENGINE_CAN_DEGRADE", [Entity, Boolean] -> Unit, mutates;
    SetVehicleStrong: "VEHICLE", "SET_VEHICLE_STRONG", [Entity, Boolean] -> Unit, mutates;
    SetVehicleExplodesOnHighExplosionDamage: "VEHICLE", "SET_VEHICLE_EXPLODES_ON_HIGH_EXPLOSION_DAMAGE", [Entity, Boolean] -> Unit, mutates;
    SetDisableVehicleEngineFires: "VEHICLE", "SET_DISABLE_VEHICLE_ENGINE_FIRES", [Entity, Boolean] -> Unit, mutates;
    SetDisableVehiclePetrolTankFires: "VEHICLE", "SET_DISABLE_VEHICLE_PETROL_TANK_FIRES", [Entity, Boolean] -> Unit, mutates;
    SetVehicleBodyHealth: "VEHICLE", "SET_VEHICLE_BODY_HEALTH", [Entity, Float] -> Unit, mutates;
    SetVehiclePetrolTankHealth: "VEHICLE", "SET_VEHICLE_PETROL_TANK_HEALTH", [Entity, Float] -> Unit, mutates;
    GetVehicleBodyHealth: "VEHICLE", "GET_VEHICLE_BODY_HEALTH", [Entity] -> Float;
    GetVehicleEngineHealth: "VEHICLE", "GET_VEHICLE_ENGINE_HEALTH", [Entity] -> Float;
    GetVehicleEstimatedMaxSpeed: "VEHICLE", "GET_VEHICLE_ESTIMATED_MAX_SPEED", [Entity] -> Float;
    ModifyVehicleTopSpeed: "VEHICLE", "MODIFY_VEHICLE_TOP_SPEED", [Entity, Float] -> Unit, mutates;
    SetVehicleOnGroundProperly: "VEHICLE", "SET_VEHICLE_ON_GROUND_PROPERLY", [Entity] -> Boolean, mutates;
    SetVehicleDoorsLocked: "VEHICLE", "SET_VEHICLE_DOORS_LOCKED", [Entity, Int] -> Unit, mutates;
    SetVehicleDoorOpen: "VEHICLE", "SET_VEHICLE_DOOR_OPEN", [Entity, Int, Boolean, Boolean] -> Unit, mutates;
    SetVehicleDoorShut: "VEHICLE", "SET_VEHICLE_DOOR_SHUT", [Entity, Int, Boolean] -> Unit, mutates;
    SetVehicleDoorsShut: "VEHICLE", "SET_VEHICLE_DOORS_SHUT", [Entity, Boolean] -> Unit, mutates;
    SetVehicleLights: "VEHICLE", "SET_VEHICLE_LIGHTS", [Entity, Int] -> Unit, mutates;
    TaskWarpPedIntoVehicle: "TASK", "TASK_WARP_PED_INTO_VEHICLE", [Entity, Entity, Int] -> Unit, mutates;
    TaskShuffleToNextVehicleSeat: "TASK", "TASK_SHUFFLE_TO_NEXT_VEHICLE_SEAT", [Entity, Entity, Int] -> Unit, mutates;
    GetPedAmmoByType: "WEAPON", "GET_PED_AMMO_BY_TYPE", [Entity, Hash] -> Int;
    GetMaxAmmoInClip: "WEAPON", "GET_MAX_AMMO_IN_CLIP", [Entity, Hash] -> Int;
    RefillAmmoInCurrentPedWeapon: "WEAPON", "_REFILL_AMMO_IN_CURRENT_PED_WEAPON", [Entity] -> Boolean, mutates;
    RemoveAllPedAmmo: "WEAPON", "_REMOVE_ALL_PED_AMMO", [Entity] -> Unit, mutates;
    SetTimeScale: "MISC", "SET_TIME_SCALE", [Float] -> Unit, mutates;
    AdvanceClockTimeTo: "CLOCK", "ADVANCE_CLOCK_TIME_TO", [Int, Int, Int] -> Unit, mutates;
    SetClockDate: "CLOCK", "SET_CLOCK_DATE", [Int, Int, Int] -> Unit, mutates;
    GetClockSeconds: "CLOCK", "GET_CLOCK_SECONDS", [] -> Int;
    GetClockDayOfMonth: "CLOCK", "GET_CLOCK_DAY_OF_MONTH", [] -> Int;
    GetClockMonth: "CLOCK", "GET_CLOCK_MONTH", [] -> Int;
    GetClockYear: "CLOCK", "GET_CLOCK_YEAR", [] -> Int;
    SetWindSpeed: "MISC", "SET_WIND_SPEED", [Float] -> Unit, mutates;
    SetRain: "MISC", "SET_RAIN", [Float] -> Unit, mutates;
    ClearWeatherTypePersist: "MISC", "CLEAR_WEATHER_TYPE_PERSIST", [] -> Unit, mutates;
    ForceLightningFlash: "MISC", "FORCE_LIGHTNING_FLASH", [] -> Unit, mutates;
    ClearTimecycleModifier: "GRAPHICS", "CLEAR_TIMECYCLE_MODIFIER", [] -> Unit, mutates;
    DisableFarArtificialLights: "GRAPHICS", "_DISABLE_FAR_ARTIFICIAL_LIGHTS", [Boolean] -> Unit, mutates;
    SetVehicleDensityMultiplierThisFrame: "VEHICLE", "SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", [Float] -> Unit, mutates;
    SetRandomVehicleDensityMultiplierThisFrame: "VEHICLE", "SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", [Float] -> Unit, mutates;
    SetParkedVehicleDensityMultiplierThisFrame: "VEHICLE", "SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", [Float] -> Unit, mutates;
    SetAmbientPedDensityMultiplierThisFrame: "PED", "_SET_AMBIENT_PED_DENSITY_MULTIPLIER_THIS_FRAME", [Float] -> Unit, mutates;
    SetScenarioPedDensityMultiplierThisFrame: "PED", "SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME", [Float] -> Unit, mutates;
    SetRandomBoats: "VEHICLE", "SET_RANDOM_BOATS", [Boolean] -> Unit, mutates;
    SetRandomTrains: "VEHICLE", "SET_RANDOM_TRAINS", [Boolean] -> Unit, mutates;
    SetCreateRandomCops: "PED", "SET_CREATE_RANDOM_COPS", [Boolean] -> Unit, mutates;
    CancelAllPoliceReports: "AUDIO", "CANCEL_ALL_POLICE_REPORTS", [] -> Unit, mutates;
    ClearArea: "MISC", "CLEAR_AREA", [Vector, Float, Int] -> Unit, mutates;
    AddExplosion: "FIRE", "ADD_EXPLOSION", [Vector, Int, Float] -> Unit, mutates;
    StopFireInRange: "FIRE", "STOP_FIRE_IN_RANGE", [Vector, Float] -> Unit, mutates;
    SetPedRelationshipGroupHash: "PED", "SET_PED_RELATIONSHIP_GROUP_HASH", [Entity, Hash] -> Unit, mutates;
    GetPedRelationshipGroupHash: "PED", "GET_PED_RELATIONSHIP_GROUP_HASH", [Entity] -> Hash;
    SetRelationshipBetweenGroups: "PED", "SET_RELATIONSHIP_BETWEEN_GROUPS", [Int, Hash, Hash] -> Unit, mutates;
    GetPedGroupIndex: "PED", "GET_PED_GROUP_INDEX", [Entity] -> Entity;
    SetPedAsGroupMember: "PED", "SET_PED_AS_GROUP_MEMBER", [Entity, Entity] -> Unit, mutates;
    RemovePedFromGroup: "PED", "REMOVE_PED_FROM_GROUP", [Entity] -> Unit, mutates;
    TaskCombatPed: "TASK", "TASK_COMBAT_PED", [Entity, Entity] -> Unit, mutates;
    TaskFleePed: "TASK", "TASK_FLEE_PED", [Entity, Entity] -> Unit, mutates;
    TaskWanderStandard: "TASK", "TASK_WANDER_STANDARD", [Entity] -> Unit, mutates;
    SetPedAccuracy: "PED", "SET_PED_ACCURACY", [Entity, Int] -> Unit, mutates;
    SetPedCombatAbility: "PED", "SET_PED_COMBAT_ABILITY", [Entity, Int] -> Unit, mutates;
    SetPedCombatAttributes: "PED", "SET_PED_COMBAT_ATTRIBUTES", [Entity, Int, Boolean] -> Unit, mutates;

    // Mod menu, third batch
    SetStaminaRechargeMultiplier: "PED", "_SET_STAMINA_RECHARGE_MULTIPLIER", [Entity, Float] -> Unit, mutates;
    ResetPedStamina: "PED", "_RESET_PED_STAMINA", [Entity] -> Unit, mutates;
    ClearPedEnvDirt: "PED", "CLEAR_PED_ENV_DIRT", [Entity] -> Unit, mutates;
    SetRagdollBlockingFlags: "PED", "SET_RAGDOLL_BLOCKING_FLAGS", [Entity, Int] -> Unit, mutates;
    ClearRagdollBlockingFlags: "PED", "CLEAR_RAGDOLL_BLOCKING_FLAGS", [Entity, Int] -> Unit, mutates;
    SetPedToPlayerWeaponDamageModifier: "PED", "SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER", [Entity, Float] -> Unit, mutates;
    SetEntityCompletelyDisableCollision: "ENTITY", "SET_ENTITY_COMPLETELY_DISABLE_COLLISION", [Entity, Boolean] -> Unit, mutates;
    GetEntityCollisionDisabled: "ENTITY", "GET_ENTITY_COLLISION_DISABLED", [Entity] -> Boolean;
    GetEntityProofs: "ENTITY", "_GET_ENTITY_PROOFS", [Entity] -> Int;
    GetEntityAlpha: "ENTITY", "GET_ENTITY_ALPHA", [Entity] -> Int;
    SetEntityLightsEnabled: "ENTITY", "_SET_ENTITY_LIGHTS_ENABLED", [Entity, Boolean] -> Unit, mutates;
    IsEntityOnFire: "FIRE", "IS_ENTITY_ON_FIRE", [Entity] -> Boolean;
    StartEntityFire: "FIRE", "START_ENTITY_FIRE", [Entity, Float] -> Unit, mutates;
    StopEntityFire: "FIRE", "STOP_ENTITY_FIRE", [Entity] -> Unit, mutates;
    SetVehicleIndividualDoorsLocked: "VEHICLE", "SET_VEHICLE_INDIVIDUAL_DOORS_LOCKED", [Entity, Int, Int] -> Unit, mutates;
    GetVehicleDoorLockStatus: "VEHICLE", "GET_VEHICLE_DOOR_LOCK_STATUS", [Entity] -> Int;
    SetVehicleDoorBroken: "VEHICLE", "SET_VEHICLE_DOOR_BROKEN", [Entity, Int, Boolean] -> Unit, mutates;
    SetVehicleHasUnbreakableLights: "VEHICLE", "SET_VEHICLE_HAS_UNBREAKABLE_LIGHTS", [Entity, Boolean] -> Unit, mutates;
    SetAllowVehicleExplodesOnContact: "VEHICLE", "SET_ALLOW_VEHICLE_EXPLODES_ON_CONTACT", [Entity, Boolean] -> Unit, mutates;
    RemoveVehicleWindow: "VEHICLE", "REMOVE_VEHICLE_WINDOW", [Entity, Int] -> Unit, mutates;
    GetVehiclePetrolTankHealth: "VEHICLE", "GET_VEHICLE_PETROL_TANK_HEALTH", [Entity] -> Float;
    ExplodeVehicle: "VEHICLE", "EXPLODE_VEHICLE", [Entity] -> Unit, mutates;
    SetHornEnabled: "AUDIO", "SET_HORN_ENABLED", [Entity, Boolean] -> Unit, mutates;
    SetSirenWithNoDriver: "AUDIO", "SET_SIREN_WITH_NO_DRIVER", [Entity, Boolean] -> Unit, mutates;
    GetBestPedWeapon: "WEAPON", "GET_BEST_PED_WEAPON", [Entity] -> Hash;
    // The weapon in the ped's hands, written through a pointer.
    GetCurrentPedWeapon: "WEAPON", "GET_CURRENT_PED_WEAPON", [Entity] -> Boolean + [Hash];
    IsWeaponAGun: "WEAPON", "IS_WEAPON_A_GUN", [Hash] -> Boolean;
    IsWeaponMeleeWeapon: "WEAPON", "IS_WEAPON_MELEE_WEAPON", [Hash] -> Boolean;
    GetWantedScore: "LAW", "GET_WANTED_SCORE", [Entity] -> Int;
    GetMaxWantedLevel: "PLAYER", "GET_MAX_WANTED_LEVEL", [] -> Int;
    IsPlayerWantedLevelGreater: "PLAYER", "IS_PLAYER_WANTED_LEVEL_GREATER", [Entity, Int] -> Boolean;
    AddToClockTime: "CLOCK", "ADD_TO_CLOCK_TIME", [Int, Int, Int] -> Unit, mutates;
    GetClockDayOfWeek: "CLOCK", "GET_CLOCK_DAY_OF_WEEK", [] -> Int;
    GetNextWeatherTypeHashName: "MISC", "_GET_NEXT_WEATHER_TYPE_HASH_NAME", [] -> Hash;
    GetPrevWeatherTypeHashName: "MISC", "_GET_PREV_WEATHER_TYPE_HASH_NAME", [] -> Hash;
    // Mod menu, fourth batch
    SetPedMoveRateOverride: "PED", "SET_PED_MOVE_RATE_OVERRIDE", [Entity, Float] -> Unit, mutates;
    SetPedMaxTimeUnderwater: "PED", "SET_PED_MAX_TIME_UNDERWATER", [Entity, Float] -> Unit, mutates;
    SetPedMaxTimeInWater: "PED", "SET_PED_MAX_TIME_IN_WATER", [Entity, Float] -> Unit, mutates;
    SetPedDrunkness: "PED", "_SET_PED_DRUNKNESS", [Entity, Boolean, Float] -> Unit, mutates;
    GetPedDrunkness: "PED", "_GET_PED_DRUNKNESS", [Entity] -> Float;
    SetPedHeadshotDamageMultiplier: "PED", "_SET_PED_HEADSHOT_DAMAGE_MULTIPLIER", [Entity, Float] -> Unit, mutates;
    SetAccuracyAgainstLocalPlayerModifier: "PED", "_SET_ACCURACY_AGAINST_LOCAL_PLAYER_MODIFIER", [Entity, Float] -> Unit, mutates;
    SetPlayerDefenseTypeModifier: "PLAYER", "_SET_PLAYER_DEFENSE_TYPE_MODIFIER", [Int, Int, Float] -> Unit, mutates;
    SetAiPlayerDefenseModifierAgainstAi: "PLAYER", "_SET_AI_PLAYER_DEFENSE_MODIFIER_AGAINST_AI", [Int, Float] -> Unit, mutates;
    SetAiMeleeWeaponDamageModifier: "PED", "SET_AI_MELEE_WEAPON_DAMAGE_MODIFIER", [Float] -> Unit, mutates;
    ResetAiMeleeWeaponDamageModifier: "PED", "RESET_AI_MELEE_WEAPON_DAMAGE_MODIFIER", [] -> Unit, mutates;
    IsPlayerDead: "PLAYER", "IS_PLAYER_DEAD", [Int] -> Boolean;
    IsPlayerPlaying: "PLAYER", "IS_PLAYER_PLAYING", [Int] -> Boolean;
    SetPedGravity: "PED", "SET_PED_GRAVITY", [Entity, Boolean] -> Unit, mutates;
    IsPedFatallyInjured: "PED", "IS_PED_FATALLY_INJURED", [Entity] -> Boolean;
    IsPedAPlayer: "PED", "IS_PED_A_PLAYER", [Entity] -> Boolean;
    GetPedCauseOfDeath: "PED", "GET_PED_CAUSE_OF_DEATH", [Entity] -> Hash;
    SetPedWetnessAmount: "PED", "_SET_PED_WETNESS_AMOUNT", [Entity, Float] -> Unit, mutates;
    SetPedSweat: "PED", "SET_PED_SWEAT", [Entity, Float] -> Unit, mutates;
    SetVehicleHandbrake: "VEHICLE", "SET_VEHICLE_HANDBRAKE", [Entity, Boolean] -> Unit, mutates;
    SetVehicleUndriveable: "VEHICLE", "SET_VEHICLE_UNDRIVEABLE", [Entity, Boolean] -> Unit, mutates;
    IsVehicleDriveable: "VEHICLE", "IS_VEHICLE_DRIVEABLE", [Entity] -> Boolean;
    SetVehicleHasStrongAxles: "VEHICLE", "SET_VEHICLE_HAS_STRONG_AXLES", [Entity, Boolean] -> Unit, mutates;
    SetDisableVehiclePetrolTankDamage: "VEHICLE", "SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE", [Entity, Boolean] -> Unit, mutates;
    SetVehicleMudLevel: "VEHICLE", "_SET_VEHICLE_MUD_LEVEL", [Entity, Float] -> Unit, mutates;
    SetVehicleWetLevel: "VEHICLE", "_SET_VEHICLE_WET_LEVEL", [Entity, Float] -> Unit, mutates;
    GetDriverOfVehicle: "VEHICLE", "GET_DRIVER_OF_VEHICLE", [Entity] -> Entity;
    SetVehicleInfluencesWantedLevel: "VEHICLE", "SET_VEHICLE_INFLUENCES_WANTED_LEVEL", [Entity, Boolean] -> Unit, mutates;
    SetVehicleIsStolen: "VEHICLE", "SET_VEHICLE_IS_STOLEN", [Entity, Boolean] -> Unit, mutates;
    IsVehicleStopped: "VEHICLE", "IS_VEHICLE_STOPPED", [Entity] -> Boolean;
    IsVehicleOnAllWheels: "VEHICLE", "IS_VEHICLE_ON_ALL_WHEELS", [Entity] -> Boolean;
    GetRainLevel: "MISC", "GET_RAIN_LEVEL", [] -> Float;
    GetWindSpeed: "MISC", "GET_WIND_SPEED", [] -> Float;
    GetSnowLevel: "MISC", "GET_SNOW_LEVEL", [] -> Float;
    ForceLightningFlashAtCoords: "MISC", "_FORCE_LIGHTNING_FLASH_AT_COORDS", [Vector] -> Unit, mutates;
    GetFrameCount: "MISC", "GET_FRAME_COUNT", [] -> Int;
    GetFinalRenderedCamFov: "CAM", "GET_FINAL_RENDERED_CAM_FOV", [] -> Float;
    GetFinalRenderedCamCoord: "CAM", "GET_FINAL_RENDERED_CAM_COORD", [] -> Vector;
    GetFinalRenderedCamRot: "CAM", "GET_FINAL_RENDERED_CAM_ROT", [] -> Vector;
    GetWantedLevelThreshold: "PLAYER", "GET_WANTED_LEVEL_THRESHOLD", [Int] -> Int;
    // Natives that write through pointers to script memory
    // Probe down from a point for the ground height and surface normal.
    GetGroundZAndNormalFor3dCoord: "MISC", "GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD", [Vector] -> Ground;
    // Vehicle tasks the generator typed from RDR2's separate x, y and z. The
    // wrappers load the destination as one 16-byte vector at +0x20.
    TaskVehicleDriveToDestination: "TASK", "TASK_VEHICLE_DRIVE_TO_DESTINATION", [Entity, Entity, Vector, Float, Int, Int, Float, Float, Boolean, Boolean] -> Unit, mutates;
    TaskVehicleDriveStraightToPoint: "TASK", "TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT", [Entity, Entity, Vector, Float, Float, Int, Boolean] -> Unit, mutates;
    // More natives the generator typed from RDR2's separate x, y and z where
    // the wrapper loads one 16-byte vector. Layouts from the wrappers' reads.
    AddVegModifierSphere: "GRAPHICS", "ADD_VEG_MODIFIER_SPHERE", [Vector, Float, Int, Int, Entity] -> Int, mutates;
    CreateModelHide: "ENTITY", "CREATE_MODEL_HIDE", [Vector, Float, Hash, Boolean, Boolean] -> Unit, mutates;
    HasEntityClearLosToCoord: "ENTITY", "HAS_ENTITY_CLEAR_LOS_TO_COORD", [Entity, Vector, Boolean, Boolean] -> Boolean;
    IsPositionOccupied: "MISC", "IS_POSITION_OCCUPIED", [Vector, Float, Boolean, Boolean, Boolean, Boolean, Boolean, Entity, Boolean] -> Boolean;
    SetCamCoord: "CAMERA", "SET_CAM_COORD", [Int, Vector, Boolean] -> Unit, mutates;
    SetCamRot: "CAMERA", "SET_CAM_ROT", [Int, Vector, Int, Boolean] -> Unit, mutates;
    SetPositionForNullConvPed: "AUDIO", "SET_POSITION_FOR_NULL_CONV_PED", [Int, Int, Vector] -> Unit, mutates;
    SpawnpointsStartSearch: "PED", "SPAWNPOINTS_START_SEARCH", [Vector, Float, Float, Int, Float, Int, Float, Float] -> Unit, mutates;
    WaypointPlaybackStartShootingAtCoord: "TASK", "WAYPOINT_PLAYBACK_START_SHOOTING_AT_COORD", [Entity, Vector, Boolean, Int, Float] -> Unit, mutates;
    RegisterHatedTargetsInArea: "PED", "_REGISTER_HATED_TARGETS_IN_AREA", [Entity, Vector, Float, Boolean] -> Unit, mutates;
    SetEntityCoordsAndHeadingNoOffset: "ENTITY", "_SET_ENTITY_COORDS_AND_HEADING_NO_OFFSET", [Entity, Vector, Float, Boolean, Boolean, Float] -> Unit, mutates;
    SetPausemapCoordsWithRadius: "MAP", "_SET_PAUSEMAP_COORDS_WITH_RADIUS", [Vector, Float, Boolean] -> Unit, mutates;

    // Outfit collections: a list of item keys the engine applies to a ped.
    // Names are community labels (openrage); layouts are from the wrappers
    // and the scripts' call sites. A collection is a 16-bit handle, -1 when
    // invalid. Release every collection you request; never release one from
    // _GET_HANDLE_OF_PERSCHAR_OUTFIT (the character owns it).
    RequestOutfitCollection: "MISC", "_REQUEST_OUTFIT_COLLECTION", [] -> Int, mutates;
    ReleaseOutfitCollection: "MISC", "_RELEASE_OUTFIT_COLLECTION", [Int] -> Unit, mutates;
    // The ped's clothes into a collection (scripts' snapshot before a change).
    CopyAppearanceOfPedToOutfitCollection: "MISC", "_COPY_APPEARANCE_OF_PED_TO_OUTFIT_COLLECTION", [Entity, Int] -> Boolean, mutates;
    CopyPedBaseOutfitToCollection: "MISC", "_COPY_PED_BASE_OUTFIT_TO_COLLECTION", [Entity, Int] -> Boolean, mutates;
    CopyPedOutfitToCollection: "MISC", "_COPY_PED_OUTFIT_TO_COLLECTION", [Entity, Int] -> Boolean, mutates;
    InsertOutfitCollectionItem: "MISC", "_INSERT_OUTFIT_COLLECTION_ITEM", [Int, ItemKey] -> Boolean, mutates;
    // Removes every entry with this item hash (low half of the key).
    RemoveOutfitCollectionItem: "MISC", "_REMOVE_OUTFIT_COLLECTION_ITEM", [Int, Hash] -> Boolean, mutates;
    // Removes every entry tagged with this category, such as joaat("hats").
    RemoveOutfitCollectionItemsWithTag: "MISC", "_REMOVE_OUTFIT_COLLECTION_ITEMS_WITH_TAG", [Int, Hash] -> Boolean, mutates;
    // (collection, outfit key or 0, ped, flags): scripts pass 0 for a built
    // collection and 142 to re-apply a character's stored outfit.
    ForceApplyOutfitFromCollectionToPed: "MISC", "_FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED", [Int, ItemKey, Entity, Int] -> Boolean, mutates;
    // (character name hash, false = current outfit / true = wanted outfit).
    GetActivePerscharOutfitHash: "PERSCHAR", "_GET_ACTIVE_PERSCHAR_OUTFIT_HASH", [Hash, Boolean] -> Hash;
    // (character name hash, outfit hash) -> the character's collection, -1 if none.
    GetHandleOfPerscharOutfit: "PERSCHAR", "_GET_HANDLE_OF_PERSCHAR_OUTFIT", [Hash, Hash] -> Int;
    // (collection) -> whether it holds items, and the item keys. The engine
    // writes a new script array; the backend copies it out during the call.
    GetElementsOfOutfit: "MISC", "_GET_ELEMENTS_OF_OUTFIT", [Int] -> Boolean + [ItemKeys];
    // generated: gen_named_natives.py (begin)
    // Typed from GTA V.
    ActivateAudioSlowmoMode: "AUDIO", "ACTIVATE_AUDIO_SLOWMO_MODE", [Hash] -> Unit, mutates;
    ActivatePhysics: "PHYSICS", "ACTIVATE_PHYSICS", [Entity] -> Unit, mutates;
    AddEntityToAudioMixGroup: "AUDIO", "ADD_ENTITY_TO_AUDIO_MIX_GROUP", [Entity, Hash, Float] -> Unit, mutates;
    AddExplosionWithUserVfx: "FIRE", "ADD_EXPLOSION_WITH_USER_VFX", [Vector, Int, Hash, Float, Boolean, Boolean, Float] -> Unit, mutates;
    AddFleeTargetPed: "TASK", "ADD_FLEE_TARGET_PED", [Entity, Entity, Float] -> Unit, mutates;
    AddOwnedExplosion: "FIRE", "ADD_OWNED_EXPLOSION", [Entity, Vector, Int, Float, Boolean, Boolean, Float] -> Unit, mutates;
    AddPedToConversation: "AUDIO", "ADD_PED_TO_CONVERSATION", [Hash, Entity, Hash] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    AddPetrolTrailDecalInfo: "GRAPHICS", "ADD_PETROL_TRAIL_DECAL_INFO", [Vector, Float] -> Unit, mutates;
    AllowMotionBlurDecay: "CAMERA", "ALLOW_MOTION_BLUR_DECAY", [Int, Boolean] -> Unit, mutates;
    AnimpostfxIsPreloadingByStackhash: "GRAPHICS", "ANIMPOSTFX_IS_PRELOADING_BY_STACKHASH", [Hash] -> Boolean, mutates;
    AnimpostfxStopAll: "GRAPHICS", "ANIMPOSTFX_STOP_ALL", [] -> Unit, mutates;
    // Typed from GTA V.
    AreAllNavmeshRegionsLoaded: "PATH", "ARE_ALL_NAVMESH_REGIONS_LOADED", [] -> Boolean;
    AssistedMovementSetRouteProperties: "TASK", "ASSISTED_MOVEMENT_SET_ROUTE_PROPERTIES", [Hash, Int] -> Unit, mutates;
    AttachCamToEntity: "CAMERA", "ATTACH_CAM_TO_ENTITY", [Int, Entity, Vector, Boolean] -> Unit, mutates;
    AttachCamToPedBone: "CAMERA", "ATTACH_CAM_TO_PED_BONE", [Int, Entity, Int, Vector, Boolean] -> Unit, mutates;
    AudioIsMusicPlaying: "AUDIO", "AUDIO_IS_MUSIC_PLAYING", [] -> Boolean, mutates;
    BeginTakeHighQualityPhoto: "GRAPHICS", "BEGIN_TAKE_HIGH_QUALITY_PHOTO", [] -> Boolean, mutates;
    BlipAddForCoords: "MAP", "BLIP_ADD_FOR_COORDS", [Hash, Vector] -> Int, mutates;
    BlipAddModifier: "MAP", "BLIP_ADD_MODIFIER", [Int, Hash] -> Boolean, mutates;
    BlipRemoveModifier: "MAP", "BLIP_REMOVE_MODIFIER", [Int, Hash] -> Boolean, mutates;
    BreakAllObjectFragmentBones: "OBJECT", "BREAK_ALL_OBJECT_FRAGMENT_BONES", [Entity] -> Unit, mutates;
    BusyspinnerIsOn: "HUD", "BUSYSPINNER_IS_ON", [] -> Boolean, mutates;
    BusyspinnerOff: "HUD", "BUSYSPINNER_OFF", [] -> Unit, mutates;
    CanPedInCombatSeeTarget: "PED", "CAN_PED_IN_COMBAT_SEE_TARGET", [Entity, Entity] -> Boolean;
    // Typed from RDR2, last 1 parameter dropped.
    CanPedSeePedCached: "PED", "CAN_PED_SEE_PED_CACHED", [Entity, Entity] -> Int;
    ChalIsGoalActive: "STATS", "CHAL_IS_GOAL_ACTIVE", [Hash, Hash] -> Boolean, mutates;
    ClearConversationHistory: "AUDIO", "CLEAR_CONVERSATION_HISTORY", [] -> Unit, mutates;
    ClearEntityLastDamageEntity: "ENTITY", "CLEAR_ENTITY_LAST_DAMAGE_ENTITY", [Entity] -> Unit, mutates;
    ClearFacialIdleAnimOverride: "PED", "CLEAR_FACIAL_IDLE_ANIM_OVERRIDE", [Entity] -> Unit, mutates;
    ClearFocus: "STREAMING", "CLEAR_FOCUS", [] -> Unit, mutates;
    ClearHdArea: "STREAMING", "CLEAR_HD_AREA", [] -> Unit, mutates;
    ClearPedBloodDamageByZone: "PED", "CLEAR_PED_BLOOD_DAMAGE_BY_ZONE", [Entity, Int] -> Unit, mutates;
    ClearPedDamageDecalByZone: "PED", "CLEAR_PED_DAMAGE_DECAL_BY_ZONE", [Entity, Int, Hash] -> Unit, mutates;
    ClearPedSecondaryTask: "TASK", "CLEAR_PED_SECONDARY_TASK", [Entity] -> Unit, mutates;
    ClearRoomForEntity: "INTERIOR", "CLEAR_ROOM_FOR_ENTITY", [Entity] -> Unit, mutates;
    ClearSequenceTask: "TASK", "CLEAR_SEQUENCE_TASK", [Int] -> Unit, mutates;
    CloseSequenceTask: "TASK", "CLOSE_SEQUENCE_TASK", [Int] -> Unit, mutates;
    CountPedsInCombatWithTarget: "PED", "COUNT_PEDS_IN_COMBAT_WITH_TARGET", [Entity, Int] -> Int, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    CountPedsInCombatWithTargetWithinRadius: "PED", "COUNT_PEDS_IN_COMBAT_WITH_TARGET_WITHIN_RADIUS", [Entity, Vector, Float, Int] -> Int, mutates;
    CreateCamera: "CAMERA", "CREATE_CAMERA", [Hash, Boolean] -> Int, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    CreateCameraWithParams: "CAMERA", "CREATE_CAMERA_WITH_PARAMS", [Hash, Vector, Vector, Float, Boolean, Int] -> Int, mutates;
    CreateItemset: "ITEMSETS", "CREATE_ITEMSET", [Boolean] -> Int, mutates;
    CreateNewScriptedConversation: "AUDIO", "CREATE_NEW_SCRIPTED_CONVERSATION", [Hash] -> Boolean, mutates;
    CreateTrackedPoint: "GRAPHICS", "CREATE_TRACKED_POINT", [] -> Int, mutates;
    CreateVolumeAggregate: "VOLUME", "CREATE_VOLUME_AGGREGATE", [] -> Int, mutates;
    DatabindingReadInt: "DATABINDING", "DATABINDING_READ_INT", [Int] -> Int, mutates;
    // Typed from GTA V.
    DeactivateAudioSlowmoMode: "AUDIO", "DEACTIVATE_AUDIO_SLOWMO_MODE", [Hash] -> Unit, mutates;
    DeactivateInteriorEntitySet: "INTERIOR", "DEACTIVATE_INTERIOR_ENTITY_SET", [Int, Hash, Boolean] -> Unit, mutates;
    DecorExistOn: "DECORATOR", "DECOR_EXIST_ON", [Entity, Hash] -> Boolean, mutates;
    DecorGetBool: "DECORATOR", "DECOR_GET_BOOL", [Entity, Hash] -> Boolean, mutates;
    DecorGetInt: "DECORATOR", "DECOR_GET_INT", [Entity, Hash] -> Int, mutates;
    DecorIsRegisteredAsType: "DECORATOR", "DECOR_IS_REGISTERED_AS_TYPE", [Hash, Int] -> Boolean, mutates;
    DecorRegister: "DECORATOR", "DECOR_REGISTER", [Hash, Int] -> Unit, mutates;
    DecorRemove: "DECORATOR", "DECOR_REMOVE", [Entity, Hash] -> Boolean, mutates;
    DecorSetBool: "DECORATOR", "DECOR_SET_BOOL", [Entity, Hash, Boolean] -> Boolean, mutates;
    DecorSetInt: "DECORATOR", "DECOR_SET_INT", [Entity, Hash, Int] -> Boolean, mutates;
    DecorSetString: "DECORATOR", "DECOR_SET_STRING", [Entity, Hash, Hash] -> Boolean, mutates;
    DeleteAllTrains: "VEHICLE", "DELETE_ALL_TRAINS", [] -> Unit, mutates;
    DeleteEntity: "ENTITY", "DELETE_ENTITY", [Entity] -> Unit, mutates;
    DeleteIncident: "MISC", "DELETE_INCIDENT", [Int] -> Unit, mutates;
    DeleteMissionTrain: "VEHICLE", "DELETE_MISSION_TRAIN", [Entity] -> Unit, mutates;
    DeleteObject: "OBJECT", "DELETE_OBJECT", [Entity] -> Unit, mutates;
    DeletePed: "PED", "DELETE_PED", [Entity] -> Unit, mutates;
    DeleteVehicle: "VEHICLE", "DELETE_VEHICLE", [Entity] -> Unit, mutates;
    DeleteVolume: "VOLUME", "DELETE_VOLUME", [Int] -> Unit, mutates;
    DestroyCam: "CAMERA", "DESTROY_CAM", [Int, Boolean] -> Unit, mutates;
    DestroyItemset: "ITEMSETS", "DESTROY_ITEMSET", [Int] -> Unit, mutates;
    DestroyTrackedPoint: "GRAPHICS", "DESTROY_TRACKED_POINT", [Int] -> Unit, mutates;
    DetachCam: "CAMERA", "DETACH_CAM", [Int] -> Unit, mutates;
    DetachEntity: "ENTITY", "DETACH_ENTITY", [Entity, Boolean, Boolean] -> Unit, mutates;
    DisableControlAction: "PAD", "DISABLE_CONTROL_ACTION", [Int, Hash, Boolean] -> Unit, mutates;
    DisableEntitymask: "GRAPHICS", "DISABLE_ENTITYMASK", [] -> Unit, mutates;
    DisablePedInjuredOnGroundBehaviour: "PED", "DISABLE_PED_INJURED_ON_GROUND_BEHAVIOUR", [Entity] -> Unit, mutates;
    DisablePedPainAudio: "AUDIO", "DISABLE_PED_PAIN_AUDIO", [Entity, Boolean] -> Unit, mutates;
    DoesAnimDictExist: "STREAMING", "DOES_ANIM_DICT_EXIST", [Hash] -> Boolean;
    DoesBlipExist: "MAP", "DOES_BLIP_EXIST", [Int] -> Boolean;
    DoesCamExist: "CAMERA", "DOES_CAM_EXIST", [Int] -> Boolean;
    // Typed from RDR2, last 1 parameter dropped.
    DoesEntityBelongToThisScript: "ENTITY", "DOES_ENTITY_BELONG_TO_THIS_SCRIPT", [Entity] -> Boolean;
    DoesEntityHaveDrawable: "ENTITY", "DOES_ENTITY_HAVE_DRAWABLE", [Entity] -> Boolean;
    DoesEntityHavePhysics: "ENTITY", "DOES_ENTITY_HAVE_PHYSICS", [Entity] -> Boolean;
    // Typed from GTA V.
    DoesNavmeshBlockingObjectExist: "PATH", "DOES_NAVMESH_BLOCKING_OBJECT_EXIST", [Int] -> Boolean;
    DoesParticleFxLoopedExist: "GRAPHICS", "DOES_PARTICLE_FX_LOOPED_EXIST", [Int] -> Boolean;
    DoesPickupExist: "OBJECT", "DOES_PICKUP_EXIST", [Entity] -> Boolean;
    DoesPickupObjectExist: "OBJECT", "DOES_PICKUP_OBJECT_EXIST", [Entity] -> Boolean;
    // Typed from GTA V.
    DoesPlayerVehHaveRadio: "AUDIO", "DOES_PLAYER_VEH_HAVE_RADIO", [] -> Boolean;
    DoesScriptWithNameHashExist: "SCRIPT", "DOES_SCRIPT_WITH_NAME_HASH_EXIST", [Hash] -> Boolean;
    DoesStreamedTxdExist: "TXD", "DOES_STREAMED_TXD_EXIST", [Hash] -> Boolean;
    DoesVolumeExist: "VOLUME", "DOES_VOLUME_EXIST", [Int] -> Boolean;
    // Typed from GTA V.
    DoorSystemGetIsPhysicsLoaded: "OBJECT", "DOOR_SYSTEM_GET_IS_PHYSICS_LOADED", [Int] -> Boolean, mutates;
    DrawLightWithRange: "GRAPHICS", "DRAW_LIGHT_WITH_RANGE", [Vector, Int, Int, Int, Float, Float] -> Unit, mutates;
    EnableAmbientRoadPopulation: "POPULATION", "ENABLE_AMBIENT_ROAD_POPULATION", [] -> Unit, mutates;
    EnableEntitymask: "GRAPHICS", "ENABLE_ENTITYMASK", [] -> Unit, mutates;
    // Typed from GTA V.
    EnableStallWarningSounds: "AUDIO", "ENABLE_STALL_WARNING_SOUNDS", [Entity, Boolean] -> Unit, mutates;
    EndPetrolTrailDecals: "GRAPHICS", "END_PETROL_TRAIL_DECALS", [] -> Unit, mutates;
    EventsUiIsPending: "UIEVENTS", "EVENTS_UI_IS_PENDING", [Hash] -> Boolean, mutates;
    EventsUiPopMessage: "UIEVENTS", "EVENTS_UI_POP_MESSAGE", [Hash] -> Unit, mutates;
    ExplodePedHead: "PED", "EXPLODE_PED_HEAD", [Entity, Hash] -> Unit, mutates;
    FindAllAttachedCarriableEntities: "PED", "FIND_ALL_ATTACHED_CARRIABLE_ENTITIES", [Entity, Int] -> Unit, mutates;
    FixObjectFragment: "OBJECT", "FIX_OBJECT_FRAGMENT", [Entity] -> Unit, mutates;
    ForceEntityAiAndAnimationUpdate: "ENTITY", "FORCE_ENTITY_AI_AND_ANIMATION_UPDATE", [Entity, Boolean] -> Unit, mutates;
    // Typed from GTA V.
    ForceInstantLegIkSetup: "PED", "FORCE_INSTANT_LEG_IK_SETUP", [Entity] -> Unit, mutates;
    ForcePedAiAndAnimationUpdate: "PED", "FORCE_PED_AI_AND_ANIMATION_UPDATE", [Entity, Boolean, Boolean] -> Unit, mutates;
    // Typed from GTA V.
    ForcePedToOpenParachute: "PED", "FORCE_PED_TO_OPEN_PARACHUTE", [Entity] -> Unit, mutates;
    FreeMemoryForHighQualityPhoto: "GRAPHICS", "FREE_MEMORY_FOR_HIGH_QUALITY_PHOTO", [] -> Unit, mutates;
    GetActiveVehicleMissionType: "TASK", "GET_ACTIVE_VEHICLE_MISSION_TYPE", [Entity] -> Int;
    GetAngleBetween2dVectors: "MISC", "GET_ANGLE_BETWEEN_2D_VECTORS", [Float, Float, Float, Float] -> Float;
    GetAnimalTuningBoolParam: "FLOCK", "GET_ANIMAL_TUNING_BOOL_PARAM", [Entity, Int] -> Boolean;
    GetApproxFloorForPoint: "PATH", "GET_APPROX_FLOOR_FOR_POINT", [Float, Float] -> Float;
    // Typed from GTA V.
    GetApproxHeightForPoint: "PATH", "GET_APPROX_HEIGHT_FOR_POINT", [Float, Float] -> Float;
    GetAttributeRank: "ATTRIBUTE", "GET_ATTRIBUTE_RANK", [Entity, Int] -> Int;
    GetBlipCoords: "MAP", "GET_BLIP_COORDS", [Int] -> Vector;
    GetCamCoord: "CAMERA", "GET_CAM_COORD", [Int] -> Vector;
    GetCamFov: "CAMERA", "GET_CAM_FOV", [Int] -> Float;
    GetCamRot: "CAMERA", "GET_CAM_ROT", [Int, Int] -> Vector;
    GetCarriableEntityState: "ENTITY", "GET_CARRIABLE_ENTITY_STATE", [Entity] -> Int;
    // Typed from GTA V.
    GetCgoffset: "PHYSICS", "GET_CGOFFSET", [Entity] -> Vector;
    GetClosestFirePos: "FIRE", "GET_CLOSEST_FIRE_POS", [Vector] -> Boolean + [Vector];
    GetClosestPointOnLine: "MISC", "GET_CLOSEST_POINT_ON_LINE", [Vector, Vector, Vector, Boolean] -> Vector;
    GetCombatFloat: "PED", "GET_COMBAT_FLOAT", [Entity, Int] -> Float;
    GetControlHowLongAgo: "PAD", "GET_CONTROL_HOW_LONG_AGO", [Int] -> Int;
    GetControlNormal: "PAD", "GET_CONTROL_NORMAL", [Int, Hash] -> Float;
    GetControlUnboundNormal: "PAD", "GET_CONTROL_UNBOUND_NORMAL", [Int, Hash] -> Float;
    GetControlValue: "PAD", "GET_CONTROL_VALUE", [Int, Hash] -> Int;
    GetCurrentLanguage: "LOCALIZATION", "GET_CURRENT_LANGUAGE", [] -> Int;
    GetCurrentPedWeaponEntityIndex: "WEAPON", "GET_CURRENT_PED_WEAPON_ENTITY_INDEX", [Entity, Int] -> Entity;
    GetCurrentScriptedConversationLine: "AUDIO", "GET_CURRENT_SCRIPTED_CONVERSATION_LINE", [Hash] -> Int;
    GetCurrentTargetForPed: "PED", "GET_CURRENT_TARGET_FOR_PED", [Entity] -> Entity;
    GetCurrWeatherState: "MISC", "GET_CURR_WEATHER_STATE", [] -> Unit + [Hash, Hash, Float];
    GetDiscoverableNameHashAndTypeForEntity: "PLAYER", "GET_DISCOVERABLE_NAME_HASH_AND_TYPE_FOR_ENTITY", [Entity] -> Hash + [Hash];
    GetEntityAttachedTo: "ENTITY", "GET_ENTITY_ATTACHED_TO", [Entity] -> Entity;
    GetEntityBoneIndexByName: "ENTITY", "GET_ENTITY_BONE_INDEX_BY_NAME", [Entity, Hash] -> Int;
    GetEntityHeight: "ENTITY", "GET_ENTITY_HEIGHT", [Entity, Vector, Boolean, Boolean] -> Float;
    GetEntityLodDist: "ENTITY", "GET_ENTITY_LOD_DIST", [Entity] -> Int;
    GetEntityPlayerIsFreeAimingAt: "PLAYER", "GET_ENTITY_PLAYER_IS_FREE_AIMING_AT", [Int] -> Boolean + [Entity];
    GetEntityPopulationType: "ENTITY", "GET_ENTITY_POPULATION_TYPE", [Entity] -> Int;
    GetEntitySubmergedLevel: "ENTITY", "GET_ENTITY_SUBMERGED_LEVEL", [Entity] -> Float;
    GetEntityType: "ENTITY", "GET_ENTITY_TYPE", [Entity] -> Int;
    GetEntityUprightValue: "ENTITY", "GET_ENTITY_UPRIGHT_VALUE", [Entity] -> Float;
    GetGameplayCamRelativeHeading: "CAMERA", "GET_GAMEPLAY_CAM_RELATIVE_HEADING", [] -> Float;
    GetGameplayCamRelativePitch: "CAMERA", "GET_GAMEPLAY_CAM_RELATIVE_PITCH", [] -> Float;
    GetGpsBlipRouteFound: "PATH", "GET_GPS_BLIP_ROUTE_FOUND", [] -> Boolean;
    GetGpsBlipRouteLength: "PATH", "GET_GPS_BLIP_ROUTE_LENGTH", [] -> Int;
    GetHeadingFromVector2d: "MISC", "GET_HEADING_FROM_VECTOR_2D", [Float, Float] -> Float;
    GetHudScreenPositionFromWorldPosition: "HUD", "GET_HUD_SCREEN_POSITION_FROM_WORLD_POSITION", [Vector] -> Int + [Float, Float];
    GetIndexedItemInItemset: "ITEMSETS", "GET_INDEXED_ITEM_IN_ITEMSET", [Int, Int] -> Int;
    GetInteriorAtCoords: "INTERIOR", "GET_INTERIOR_AT_COORDS", [Vector] -> Int;
    GetInteriorFromCollision: "INTERIOR", "GET_INTERIOR_FROM_COLLISION", [Vector] -> Int;
    GetInteriorFromEntity: "INTERIOR", "GET_INTERIOR_FROM_ENTITY", [Entity] -> Int;
    GetInteriorFromPrimaryView: "INTERIOR", "GET_INTERIOR_FROM_PRIMARY_VIEW", [] -> Int;
    GetInteriorLocationAndNamehash: "INTERIOR", "GET_INTERIOR_LOCATION_AND_NAMEHASH", [Int] -> Unit + [Vector, Hash];
    GetIsAnimal: "ENTITY", "GET_IS_ANIMAL", [Entity] -> Boolean;
    GetIsCarriableEntity: "TASK", "GET_IS_CARRIABLE_ENTITY", [Entity] -> Boolean;
    GetIsTaskActive: "TASK", "GET_IS_TASK_ACTIVE", [Entity, Int] -> Boolean;
    GetIsWaypointRecordingLoaded: "TASK", "GET_IS_WAYPOINT_RECORDING_LOADED", [Hash] -> Boolean;
    GetItemsetSize: "ITEMSETS", "GET_ITEMSET_SIZE", [Int] -> Int;
    GetItemInteractionState: "TASK", "GET_ITEM_INTERACTION_STATE", [Entity] -> Hash;
    GetJackTarget: "PED", "GET_JACK_TARGET", [Entity] -> Entity;
    GetKeyForEntityInRoom: "INTERIOR", "GET_KEY_FOR_ENTITY_IN_ROOM", [Entity] -> Hash;
    GetLastPedInVehicleSeat: "VEHICLE", "GET_LAST_PED_IN_VEHICLE_SEAT", [Entity, Int] -> Entity;
    GetMaxAmmo: "WEAPON", "GET_MAX_AMMO", [Entity, Hash] -> Boolean + [Int];
    GetMeleeTargetForPed: "PED", "GET_MELEE_TARGET_FOR_PED", [Entity] -> Entity;
    GetMillisecondsPerGameMinute: "CLOCK", "GET_MILLISECONDS_PER_GAME_MINUTE", [] -> Int;
    GetModelDimensions: "MISC", "GET_MODEL_DIMENSIONS", [Hash] -> Unit + [Vector, Vector];
    GetMusicPlaytime: "AUDIO", "GET_MUSIC_PLAYTIME", [] -> Int;
    // Typed from GTA V.
    GetNavmeshRouteDistanceRemaining: "TASK", "GET_NAVMESH_ROUTE_DISTANCE_REMAINING", [Entity] -> Int + [Float, Boolean];
    // Typed from GTA V.
    GetNavmeshRouteResult: "TASK", "GET_NAVMESH_ROUTE_RESULT", [Entity] -> Int;
    GetNetworkTime: "NETWORK", "GET_NETWORK_TIME", [] -> Int;
    GetNetworkTimeAccurate: "NETWORK", "GET_NETWORK_TIME_ACCURATE", [] -> Int;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    GetNumberOfFiresInRange: "FIRE", "GET_NUMBER_OF_FIRES_IN_RANGE", [Vector, Float] -> Int;
    GetNumModelsInPopulationSet: "POPULATION", "GET_NUM_MODELS_IN_POPULATION_SET", [Hash] -> Int;
    // Typed from GTA V.
    GetNumUnlockedRadioStations: "AUDIO", "GET_NUM_UNLOCKED_RADIO_STATIONS", [] -> Int;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    GetOffsetFromCoordAndHeadingInWorldCoords: "OBJECT", "GET_OFFSET_FROM_COORD_AND_HEADING_IN_WORLD_COORDS", [Vector, Float, Vector] -> Vector;
    GetOffsetFromEntityGivenWorldCoords: "ENTITY", "GET_OFFSET_FROM_ENTITY_GIVEN_WORLD_COORDS", [Entity, Vector] -> Vector;
    GetPedsJacker: "PED", "GET_PEDS_JACKER", [Entity] -> Entity;
    GetPedAccuracy: "PED", "GET_PED_ACCURACY", [Entity] -> Int;
    GetPedBlackboardScriptBool: "PED", "GET_PED_BLACKBOARD_SCRIPT_BOOL", [Entity, Hash] -> Boolean;
    GetPedBlackboardScriptFloat: "PED", "GET_PED_BLACKBOARD_SCRIPT_FLOAT", [Entity, Hash] -> Float;
    GetPedBlackboardScriptInt: "PED", "GET_PED_BLACKBOARD_SCRIPT_INT", [Entity, Hash] -> Int;
    GetPedBoneCoords: "PED", "GET_PED_BONE_COORDS", [Entity, Int, Vector] -> Vector;
    GetPedBoneIndex: "PED", "GET_PED_BONE_INDEX", [Entity, Int] -> Int;
    GetPedCombatMovement: "PED", "GET_PED_COMBAT_MOVEMENT", [Entity] -> Int;
    // Typed from GTA V.
    GetPedCombatRange: "PED", "GET_PED_COMBAT_RANGE", [Entity] -> Int;
    GetPedDefensiveAreaPosition: "PED", "GET_PED_DEFENSIVE_AREA_POSITION", [Entity, Boolean] -> Vector;
    GetPedDesiredMoveBlendRatio: "TASK", "GET_PED_DESIRED_MOVE_BLEND_RATIO", [Entity] -> Float;
    GetPedGrappleState: "PED", "GET_PED_GRAPPLE_STATE", [Entity] -> Int;
    GetPedIsBeingGrappled: "PED", "GET_PED_IS_BEING_GRAPPLED", [Entity] -> Boolean;
    GetPedIsGrappling: "PED", "GET_PED_IS_GRAPPLING", [Entity] -> Boolean;
    GetPedLastDamageBone: "PED", "GET_PED_LAST_DAMAGE_BONE", [Entity] -> Boolean + [Int];
    GetPedModelNameInPopulationSet: "POPULATION", "GET_PED_MODEL_NAME_IN_POPULATION_SET", [Hash, Int] -> Hash;
    // Typed from GTA V.
    GetPedParachuteState: "PED", "GET_PED_PARACHUTE_STATE", [Entity] -> Int;
    GetPedRelationshipGroupDefaultHash: "PED", "GET_PED_RELATIONSHIP_GROUP_DEFAULT_HASH", [Entity] -> Hash;
    GetPedSourceOfDeath: "PED", "GET_PED_SOURCE_OF_DEATH", [Entity] -> Entity;
    GetPedTimeOfDeath: "PED", "GET_PED_TIME_OF_DEATH", [Entity] -> Int;
    GetPedToPlayerWeaponDamageModifier: "PED", "GET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER", [Entity] -> Float;
    GetPedWaypointProgress: "TASK", "GET_PED_WAYPOINT_PROGRESS", [Entity] -> Int;
    GetPickupObject: "OBJECT", "GET_PICKUP_OBJECT", [Entity] -> Entity;
    GetPlayersLastVehicle: "PLAYER", "GET_PLAYERS_LAST_VEHICLE", [] -> Entity;
    GetPlayerPed: "PLAYER", "GET_PLAYER_PED", [Int] -> Entity;
    // Typed from GTA V.
    GetPlayerRadioStationIndex: "AUDIO", "GET_PLAYER_RADIO_STATION_INDEX", [] -> Int;
    GetRealWorldTime: "MISC", "GET_REAL_WORLD_TIME", [] -> Int;
    GetRelationshipBetweenPeds: "PED", "GET_RELATIONSHIP_BETWEEN_PEDS", [Entity, Entity] -> Int;
    GetRoomKeyFromEntity: "INTERIOR", "GET_ROOM_KEY_FROM_ENTITY", [Entity] -> Hash;
    GetScriptedCoverPointCoords: "TASK", "GET_SCRIPTED_COVER_POINT_COORDS", [Int] -> Vector;
    GetScriptTimeWithinFrameInMicroseconds: "MISC", "GET_SCRIPT_TIME_WITHIN_FRAME_IN_MICROSECONDS", [] -> Int;
    GetSeatPedIsTryingToEnter: "PED", "GET_SEAT_PED_IS_TRYING_TO_ENTER", [Entity] -> Int;
    GetSequenceProgress: "TASK", "GET_SEQUENCE_PROGRESS", [Entity] -> Int;
    GetStatusOfSaveHighQualityPhoto: "GRAPHICS", "GET_STATUS_OF_SAVE_HIGH_QUALITY_PHOTO", [] -> Int;
    GetStatusOfSortedListOperation: "GRAPHICS", "GET_STATUS_OF_SORTED_LIST_OPERATION", [] -> Int;
    GetStatusOfTakeHighQualityPhoto: "GRAPHICS", "GET_STATUS_OF_TAKE_HIGH_QUALITY_PHOTO", [] -> Int;
    GetSystemTime: "MISC", "GET_SYSTEM_TIME", [] -> Int;
    GetSystemTimeStep: "MISC", "GET_SYSTEM_TIME_STEP", [] -> Float;
    GetTimecycleModifierIndex: "GRAPHICS", "GET_TIMECYCLE_MODIFIER_INDEX", [] -> Int;
    GetTimeDifference: "NETWORK", "GET_TIME_DIFFERENCE", [Int, Int] -> Int;
    GetTrainCarriage: "VEHICLE", "GET_TRAIN_CARRIAGE", [Entity, Int] -> Entity;
    // Typed from RDR2, last 1 parameter dropped.
    GetTransportConfigFlag: "AITRANSPORT", "GET_TRANSPORT_CONFIG_FLAG", [Entity, Int] -> Boolean;
    GetVehicleMaxNumberOfPassengers: "VEHICLE", "GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS", [Entity] -> Int;
    GetVehicleModelNumberOfSeats: "VEHICLE", "GET_VEHICLE_MODEL_NUMBER_OF_SEATS", [Hash] -> Int;
    GetVehicleNodePosition: "PATH", "GET_VEHICLE_NODE_POSITION", [Int] -> Unit + [Vector];
    GetVehicleNumberOfPassengers: "VEHICLE", "GET_VEHICLE_NUMBER_OF_PASSENGERS", [Entity] -> Int;
    GetVehicleTrailerVehicle: "VEHICLE", "GET_VEHICLE_TRAILER_VEHICLE", [Entity] -> Boolean + [Entity];
    GetVehicleWaypointProgress: "TASK", "GET_VEHICLE_WAYPOINT_PROGRESS", [Entity] -> Int;
    GetVehicleWaypointTargetPoint: "TASK", "GET_VEHICLE_WAYPOINT_TARGET_POINT", [Entity] -> Int;
    GetVolumeCoords: "VOLUME", "GET_VOLUME_COORDS", [Int] -> Vector;
    GetVolumeLockRequestStatus: "VOLUME", "GET_VOLUME_LOCK_REQUEST_STATUS", [Int] -> Int;
    GetVolumeRotation: "VOLUME", "GET_VOLUME_ROTATION", [Int] -> Vector;
    GetVolumeScale: "VOLUME", "GET_VOLUME_SCALE", [Int] -> Vector;
    GetWaypointDistanceAlongRoute: "TASK", "GET_WAYPOINT_DISTANCE_ALONG_ROUTE", [Hash, Int] -> Float;
    GetWeapontypeGroup: "WEAPON", "GET_WEAPONTYPE_GROUP", [Hash] -> Hash;
    GetWorldPositionOfEntityBone: "ENTITY", "GET_WORLD_POSITION_OF_ENTITY_BONE", [Entity, Int] -> Vector;
    HasAnimDictLoaded: "STREAMING", "HAS_ANIM_DICT_LOADED", [Hash] -> Boolean;
    HasAnimEventFired: "ENTITY", "HAS_ANIM_EVENT_FIRED", [Entity, Hash] -> Boolean;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    HasBulletImpactedInArea: "MISC", "HAS_BULLET_IMPACTED_IN_AREA", [Vector, Float, Boolean, Boolean] -> Boolean;
    HasClipSetLoaded: "STREAMING", "HAS_CLIP_SET_LOADED", [Hash] -> Boolean;
    HasCollisionLoadedAroundEntity: "ENTITY", "HAS_COLLISION_LOADED_AROUND_ENTITY", [Entity] -> Boolean;
    HasCollisionLoadedAroundPosition: "ENTITY", "HAS_COLLISION_LOADED_AROUND_POSITION", [Vector] -> Boolean;
    HasEntityBeenDamagedByAnyObject: "ENTITY", "HAS_ENTITY_BEEN_DAMAGED_BY_ANY_OBJECT", [Entity] -> Boolean;
    HasEntityBeenDamagedByAnyPed: "ENTITY", "HAS_ENTITY_BEEN_DAMAGED_BY_ANY_PED", [Entity] -> Boolean;
    HasEntityBeenDamagedByAnyVehicle: "ENTITY", "HAS_ENTITY_BEEN_DAMAGED_BY_ANY_VEHICLE", [Entity] -> Boolean;
    HasEntityBeenDamagedByEntity: "ENTITY", "HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY", [Entity, Entity, Boolean, Boolean] -> Boolean;
    HasEntityCollidedWithAnything: "ENTITY", "HAS_ENTITY_COLLIDED_WITH_ANYTHING", [Entity] -> Boolean;
    HasInstantFillVehiclePopulationFinished: "VEHICLE", "HAS_INSTANT_FILL_VEHICLE_POPULATION_FINISHED", [] -> Boolean;
    HasMotionTypeAssetLoaded: "PED", "HAS_MOTION_TYPE_ASSET_LOADED", [Hash, Entity] -> Boolean;
    HasNamedPtfxAssetLoaded: "STREAMING", "HAS_NAMED_PTFX_ASSET_LOADED", [Hash] -> Boolean;
    // Typed from GTA V.
    HasObjectBeenBroken: "OBJECT", "HAS_OBJECT_BEEN_BROKEN", [Entity, Int] -> Boolean;
    HasStreamedTxdLoaded: "TXD", "HAS_STREAMED_TXD_LOADED", [Hash] -> Boolean;
    HasVehicleAssetLoaded: "VEHICLE", "HAS_VEHICLE_ASSET_LOADED", [Hash] -> Boolean;
    InstantlyFillPedPopulation: "PED", "INSTANTLY_FILL_PED_POPULATION", [] -> Unit, mutates;
    InstantlyFillVehiclePopulation: "VEHICLE", "INSTANTLY_FILL_VEHICLE_POPULATION", [] -> Unit, mutates;
    IsAimCamActive: "CAMERA", "IS_AIM_CAM_ACTIVE", [] -> Boolean;
    IsAmbientSpeechDisabled: "AUDIO", "IS_AMBIENT_SPEECH_DISABLED", [Entity] -> Boolean;
    IsAmbientSpeechPlaying: "AUDIO", "IS_AMBIENT_SPEECH_PLAYING", [Entity] -> Boolean;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    IsAnyHostilePedNearPoint: "PED", "IS_ANY_HOSTILE_PED_NEAR_POINT", [Entity, Vector, Float] -> Boolean;
    IsAnySpeechPlaying: "AUDIO", "IS_ANY_SPEECH_PLAYING", [Entity] -> Boolean;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    IsBulletInArea: "MISC", "IS_BULLET_IN_AREA", [Vector, Float, Boolean] -> Boolean;
    IsCamActive: "CAMERA", "IS_CAM_ACTIVE", [Int] -> Boolean;
    IsCamInterpolating: "CAMERA", "IS_CAM_INTERPOLATING", [Int] -> Boolean;
    IsCamRendering: "CAMERA", "IS_CAM_RENDERING", [Int] -> Boolean;
    IsCamShaking: "CAMERA", "IS_CAM_SHAKING", [Int] -> Boolean;
    IsCollisionMarkedOutside: "INTERIOR", "IS_COLLISION_MARKED_OUTSIDE", [Vector] -> Boolean;
    IsControlJustPressed: "PAD", "IS_CONTROL_JUST_PRESSED", [Int, Hash] -> Boolean;
    IsControlJustReleased: "PAD", "IS_CONTROL_JUST_RELEASED", [Int, Hash] -> Boolean;
    IsControlPressed: "PAD", "IS_CONTROL_PRESSED", [Int, Hash] -> Boolean;
    IsControlReleased: "PAD", "IS_CONTROL_RELEASED", [Int, Hash] -> Boolean;
    IsDoorClosed: "OBJECT", "IS_DOOR_CLOSED", [Hash] -> Boolean;
    IsEntityAnObject: "ENTITY", "IS_ENTITY_AN_OBJECT", [Entity] -> Boolean;
    IsEntityAttached: "ENTITY", "IS_ENTITY_ATTACHED", [Entity] -> Boolean;
    IsEntityAttachedToAnyObject: "ENTITY", "IS_ENTITY_ATTACHED_TO_ANY_OBJECT", [Entity] -> Boolean;
    IsEntityAttachedToAnyPed: "ENTITY", "IS_ENTITY_ATTACHED_TO_ANY_PED", [Entity] -> Boolean;
    IsEntityAttachedToAnyVehicle: "ENTITY", "IS_ENTITY_ATTACHED_TO_ANY_VEHICLE", [Entity] -> Boolean;
    IsEntityAttachedToEntity: "ENTITY", "IS_ENTITY_ATTACHED_TO_ENTITY", [Entity, Entity] -> Boolean;
    IsEntityAtCoord: "ENTITY", "IS_ENTITY_AT_COORD", [Entity, Vector, Vector, Boolean, Boolean, Int] -> Boolean;
    IsEntityAtEntity: "ENTITY", "IS_ENTITY_AT_ENTITY", [Entity, Entity, Vector, Boolean, Boolean, Int] -> Boolean;
    IsEntityAMissionEntity: "ENTITY", "IS_ENTITY_A_MISSION_ENTITY", [Entity] -> Boolean;
    IsEntityAPed: "ENTITY", "IS_ENTITY_A_PED", [Entity] -> Boolean;
    IsEntityAVehicle: "ENTITY", "IS_ENTITY_A_VEHICLE", [Entity] -> Boolean;
    // Typed from GTA V.
    IsEntityInAir: "ENTITY", "IS_ENTITY_IN_AIR", [Entity] -> Boolean;
    IsEntityInArea: "ENTITY", "IS_ENTITY_IN_AREA", [Entity, Vector, Vector, Boolean, Boolean, Int] -> Boolean;
    IsEntityInWater: "ENTITY", "IS_ENTITY_IN_WATER", [Entity] -> Boolean;
    IsEntityOccluded: "ENTITY", "IS_ENTITY_OCCLUDED", [Entity] -> Boolean;
    IsEntityOnScreen: "ENTITY", "IS_ENTITY_ON_SCREEN", [Entity] -> Boolean;
    IsEntityPlayingAnim: "ENTITY", "IS_ENTITY_PLAYING_ANIM", [Entity, Hash, Hash, Int] -> Boolean;
    IsEntityStatic: "ENTITY", "IS_ENTITY_STATIC", [Entity] -> Boolean;
    IsEntityTouchingEntity: "ENTITY", "IS_ENTITY_TOUCHING_ENTITY", [Entity, Entity] -> Boolean;
    IsEntityTouchingModel: "ENTITY", "IS_ENTITY_TOUCHING_MODEL", [Entity, Hash] -> Boolean;
    IsEntityUpright: "ENTITY", "IS_ENTITY_UPRIGHT", [Entity, Float] -> Boolean;
    IsEntityUpsidedown: "ENTITY", "IS_ENTITY_UPSIDEDOWN", [Entity] -> Boolean;
    IsEntityVisibleToScript: "ENTITY", "IS_ENTITY_VISIBLE_TO_SCRIPT", [Entity] -> Boolean;
    IsEntityWaitingForWorldCollision: "ENTITY", "IS_ENTITY_WAITING_FOR_WORLD_COLLISION", [Entity] -> Boolean;
    IsEntryPointForSeatClear: "VEHICLE", "IS_ENTRY_POINT_FOR_SEAT_CLEAR", [Entity, Entity, Int, Boolean, Boolean] -> Boolean;
    IsExplosionActiveInArea: "FIRE", "IS_EXPLOSION_ACTIVE_IN_AREA", [Int, Vector, Vector] -> Boolean;
    IsExplosionInArea: "FIRE", "IS_EXPLOSION_IN_AREA", [Int, Vector, Vector] -> Boolean;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    IsExplosionInSphere: "FIRE", "IS_EXPLOSION_IN_SPHERE", [Int, Vector, Float] -> Boolean;
    IsFirstPersonAimCamActive: "CAMERA", "IS_FIRST_PERSON_AIM_CAM_ACTIVE", [] -> Boolean;
    IsFirstPersonCameraActive: "CAMERA", "IS_FIRST_PERSON_CAMERA_ACTIVE", [Int, Int, Int] -> Boolean;
    IsGameplayCamLookingBehind: "CAMERA", "IS_GAMEPLAY_CAM_LOOKING_BEHIND", [] -> Boolean;
    IsGameplayCamRendering: "CAMERA", "IS_GAMEPLAY_CAM_RENDERING", [] -> Boolean;
    IsGameplayCamShaking: "CAMERA", "IS_GAMEPLAY_CAM_SHAKING", [] -> Boolean;
    IsInstantlyFillPedPopulationFinished: "PED", "IS_INSTANTLY_FILL_PED_POPULATION_FINISHED", [] -> Boolean;
    IsInteriorEntitySetActive: "INTERIOR", "IS_INTERIOR_ENTITY_SET_ACTIVE", [Int, Hash] -> Boolean;
    IsInteriorReady: "INTERIOR", "IS_INTERIOR_READY", [Int] -> Boolean;
    IsInterpolatingFromScriptCams: "CAMERA", "IS_INTERPOLATING_FROM_SCRIPT_CAMS", [] -> Boolean;
    IsInterpolatingToScriptCams: "CAMERA", "IS_INTERPOLATING_TO_SCRIPT_CAMS", [] -> Boolean;
    IsIplActiveHash: "STREAMING", "IS_IPL_ACTIVE_HASH", [Hash] -> Boolean;
    IsItemsetValid: "ITEMSETS", "IS_ITEMSET_VALID", [Int] -> Boolean;
    IsLookInverted: "PAD", "IS_LOOK_INVERTED", [] -> Boolean;
    IsMapEntityPinned: "ENTITY", "IS_MAP_ENTITY_PINNED", [Int] -> Boolean;
    // Typed from GTA V.
    IsMissionNewsStoryUnlocked: "AUDIO", "IS_MISSION_NEWS_STORY_UNLOCKED", [Int] -> Boolean;
    IsModelInCdimage: "STREAMING", "IS_MODEL_IN_CDIMAGE", [Hash] -> Boolean;
    IsMoveBlendRatioRunning: "TASK", "IS_MOVE_BLEND_RATIO_RUNNING", [Float] -> Boolean;
    IsMoveBlendRatioSprinting: "TASK", "IS_MOVE_BLEND_RATIO_SPRINTING", [Float] -> Boolean;
    IsNavmeshLoadedInArea: "PATH", "IS_NAVMESH_LOADED_IN_AREA", [Vector, Vector] -> Boolean;
    IsPedActiveInScenario: "TASK", "IS_PED_ACTIVE_IN_SCENARIO", [Entity, Int] -> Boolean;
    IsPedArmed: "WEAPON", "IS_PED_ARMED", [Entity, Int] -> Boolean;
    IsPedBeingArrested: "TASK", "IS_PED_BEING_ARRESTED", [Entity] -> Boolean;
    IsPedBeingJacked: "PED", "IS_PED_BEING_JACKED", [Entity] -> Boolean;
    IsPedBeingStealthKilled: "PED", "IS_PED_BEING_STEALTH_KILLED", [Entity] -> Boolean;
    IsPedBeingStunned: "PED", "IS_PED_BEING_STUNNED", [Entity, Hash] -> Boolean;
    IsPedCarryingWeapon: "WEAPON", "IS_PED_CARRYING_WEAPON", [Entity, Hash] -> Boolean;
    IsPedCuffed: "TASK", "IS_PED_CUFFED", [Entity] -> Boolean;
    IsPedDefensiveAreaActive: "PED", "IS_PED_DEFENSIVE_AREA_ACTIVE", [Entity, Boolean] -> Boolean;
    IsPedDiving: "PED", "IS_PED_DIVING", [Entity] -> Boolean;
    // Typed from GTA V.
    IsPedDoingDriveby: "PED", "IS_PED_DOING_DRIVEBY", [Entity] -> Boolean;
    IsPedEnteringAnyTransport: "PED", "IS_PED_ENTERING_ANY_TRANSPORT", [Entity] -> Boolean;
    IsPedEnteringTransport: "AITRANSPORT", "IS_PED_ENTERING_TRANSPORT", [Entity, Entity, Boolean] -> Boolean;
    IsPedEvasiveDiving: "PED", "IS_PED_EVASIVE_DIVING", [Entity] -> Boolean + [Entity];
    IsPedExitingScenario: "TASK", "IS_PED_EXITING_SCENARIO", [Entity, Boolean] -> Boolean;
    IsPedExitingTransport: "AITRANSPORT", "IS_PED_EXITING_TRANSPORT", [Entity, Entity] -> Boolean;
    IsPedFacingPed: "PED", "IS_PED_FACING_PED", [Entity, Entity, Float] -> Boolean;
    IsPedFalling: "PED", "IS_PED_FALLING", [Entity] -> Boolean;
    IsPedFallingOver: "PED", "IS_PED_FALLING_OVER", [Entity] -> Boolean;
    IsPedFleeing: "PED", "IS_PED_FLEEING", [Entity] -> Boolean;
    IsPedGettingIntoAVehicle: "PED", "IS_PED_GETTING_INTO_A_VEHICLE", [Entity] -> Boolean;
    IsPedGettingUp: "TASK", "IS_PED_GETTING_UP", [Entity] -> Boolean;
    IsPedGoingIntoCover: "PED", "IS_PED_GOING_INTO_COVER", [Entity] -> Boolean;
    IsPedHuman: "PED", "IS_PED_HUMAN", [Entity] -> Boolean;
    IsPedInCombat: "PED", "IS_PED_IN_COMBAT", [Entity, Entity] -> Boolean;
    IsPedInCurrentConversation: "AUDIO", "IS_PED_IN_CURRENT_CONVERSATION", [Hash, Entity, Int] -> Boolean;
    IsPedInMeleeCombat: "PED", "IS_PED_IN_MELEE_COMBAT", [Entity] -> Boolean;
    // Typed from GTA V.
    IsPedInParachuteFreeFall: "PED", "IS_PED_IN_PARACHUTE_FREE_FALL", [Entity] -> Boolean;
    IsPedInWrithe: "TASK", "IS_PED_IN_WRITHE", [Entity] -> Boolean;
    IsPedJacking: "PED", "IS_PED_JACKING", [Entity] -> Boolean;
    // Typed from GTA V.
    IsPedJumpingOutOfVehicle: "PED", "IS_PED_JUMPING_OUT_OF_VEHICLE", [Entity] -> Boolean;
    IsPedMale: "PED", "IS_PED_MALE", [Entity] -> Boolean;
    IsPedModel: "PED", "IS_PED_MODEL", [Entity, Hash] -> Boolean;
    IsPedOnFoot: "PED", "IS_PED_ON_FOOT", [Entity] -> Boolean;
    IsPedOnSpecificVehicle: "PED", "IS_PED_ON_SPECIFIC_VEHICLE", [Entity, Entity] -> Boolean;
    IsPedOnVehicle: "PED", "IS_PED_ON_VEHICLE", [Entity, Boolean] -> Boolean;
    IsPedPerformingMeleeAction: "PED", "IS_PED_PERFORMING_MELEE_ACTION", [Entity, Int, Hash] -> Boolean;
    IsPedReadyToRender: "PED", "IS_PED_READY_TO_RENDER", [Entity] -> Boolean;
    IsPedReloading: "PED", "IS_PED_RELOADING", [Entity] -> Boolean;
    IsPedRespondingToEvent: "PED", "IS_PED_RESPONDING_TO_EVENT", [Entity, Hash] -> Boolean;
    IsPedRespondingToThreat: "PED", "IS_PED_RESPONDING_TO_THREAT", [Entity] -> Boolean;
    IsPedShooting: "PED", "IS_PED_SHOOTING", [Entity] -> Boolean;
    IsPedSittingInAnyVehicle: "PED", "IS_PED_SITTING_IN_ANY_VEHICLE", [Entity] -> Boolean;
    IsPedSittingInVehicle: "PED", "IS_PED_SITTING_IN_VEHICLE", [Entity, Entity] -> Boolean;
    IsPedStopped: "PED", "IS_PED_STOPPED", [Entity] -> Boolean;
    // Typed from GTA V.
    IsPedStrafing: "TASK", "IS_PED_STRAFING", [Entity] -> Boolean;
    IsPedSwimming: "PED", "IS_PED_SWIMMING", [Entity] -> Boolean;
    IsPedSwimmingUnderWater: "PED", "IS_PED_SWIMMING_UNDER_WATER", [Entity] -> Boolean;
    // Typed from GTA V.
    IsPedTryingToEnterALockedVehicle: "PED", "IS_PED_TRYING_TO_ENTER_A_LOCKED_VEHICLE", [Entity] -> Boolean;
    IsPedUsingActionMode: "PED", "IS_PED_USING_ACTION_MODE", [Entity] -> Boolean;
    IsPedUsingScenarioHash: "PED", "IS_PED_USING_SCENARIO_HASH", [Entity, Hash] -> Boolean;
    IsPedVaulting: "PED", "IS_PED_VAULTING", [Entity] -> Boolean;
    IsPedWeaponReadyToShoot: "WEAPON", "IS_PED_WEAPON_READY_TO_SHOOT", [Entity] -> Boolean;
    IsPlayerFreeAiming: "PLAYER", "IS_PLAYER_FREE_AIMING", [Int] -> Boolean;
    IsPlayerFreeAimingAtEntity: "PLAYER", "IS_PLAYER_FREE_AIMING_AT_ENTITY", [Int, Entity] -> Boolean;
    IsPlayerTargettingAnything: "PLAYER", "IS_PLAYER_TARGETTING_ANYTHING", [Int] -> Boolean;
    IsPlayerTargettingEntity: "PLAYER", "IS_PLAYER_TARGETTING_ENTITY", [Int, Entity, Boolean] -> Boolean;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    IsPointInAngledArea: "OBJECT", "IS_POINT_IN_ANGLED_AREA", [Vector, Vector, Vector, Float, Boolean, Boolean] -> Boolean;
    IsPointInVolume: "VOLUME", "IS_POINT_IN_VOLUME", [Int, Vector] -> Boolean;
    IsProjectileInArea: "MISC", "IS_PROJECTILE_IN_AREA", [Vector, Vector, Boolean] -> Boolean;
    IsProjectileTypeInArea: "MISC", "IS_PROJECTILE_TYPE_IN_AREA", [Vector, Vector, Hash, Boolean] -> Boolean;
    IsProjectileTypeWithinDistance: "MISC", "IS_PROJECTILE_TYPE_WITHIN_DISTANCE", [Vector, Int, Float, Boolean] -> Boolean;
    // Typed from GTA V.
    IsRadioRetuning: "AUDIO", "IS_RADIO_RETUNING", [] -> Boolean;
    IsScreenFadingIn: "CAMERA", "IS_SCREEN_FADING_IN", [] -> Boolean;
    IsScreenFadingOut: "CAMERA", "IS_SCREEN_FADING_OUT", [] -> Boolean;
    IsScriptedConversationLoaded: "AUDIO", "IS_SCRIPTED_CONVERSATION_LOADED", [Hash] -> Boolean;
    IsScriptedConversationPlaying: "AUDIO", "IS_SCRIPTED_CONVERSATION_PLAYING", [Hash] -> Boolean;
    // Typed from GTA V.
    IsScriptedSpeechPlaying: "AUDIO", "IS_SCRIPTED_SPEECH_PLAYING", [Entity] -> Boolean;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    IsSphereVisible: "CAMERA", "IS_SPHERE_VISIBLE", [Vector, Float] -> Boolean;
    IsThisModelABoat: "VEHICLE", "IS_THIS_MODEL_A_BOAT", [Hash] -> Boolean;
    IsThisModelATrain: "VEHICLE", "IS_THIS_MODEL_A_TRAIN", [Hash] -> Boolean;
    IsThreadActive: "SCRIPT", "IS_THREAD_ACTIVE", [Int, Boolean] -> Boolean;
    IsThreadExitRequested: "SCRIPT", "IS_THREAD_EXIT_REQUESTED", [] -> Boolean;
    IsTrackedPointVisible: "GRAPHICS", "IS_TRACKED_POINT_VISIBLE", [Int] -> Boolean;
    IsValidInterior: "INTERIOR", "IS_VALID_INTERIOR", [Int] -> Boolean;
    IsVehicleDoorFullyOpen: "VEHICLE", "IS_VEHICLE_DOOR_FULLY_OPEN", [Entity, Int] -> Boolean;
    IsVehicleInBurnout: "VEHICLE", "IS_VEHICLE_IN_BURNOUT", [Entity] -> Boolean;
    IsVehicleModel: "VEHICLE", "IS_VEHICLE_MODEL", [Entity, Hash] -> Boolean;
    IsVehicleNodeIdValid: "PATH", "IS_VEHICLE_NODE_ID_VALID", [Int] -> Boolean;
    IsVehicleStuckTimerUp: "VEHICLE", "IS_VEHICLE_STUCK_TIMER_UP", [Entity, Int, Int] -> Boolean;
    IsVehicleWindowIntact: "VEHICLE", "IS_VEHICLE_WINDOW_INTACT", [Entity, Int] -> Boolean;
    IsWaypointPlaybackGoingOnForPed: "TASK", "IS_WAYPOINT_PLAYBACK_GOING_ON_FOR_PED", [Entity, Hash] -> Boolean;
    IsWeaponPistol: "WEAPON", "IS_WEAPON_PISTOL", [Hash] -> Boolean;
    IsWeaponRevolver: "WEAPON", "IS_WEAPON_REVOLVER", [Hash] -> Boolean;
    IsWeaponRifle: "WEAPON", "IS_WEAPON_RIFLE", [Hash] -> Boolean;
    IsWeaponShotgun: "WEAPON", "IS_WEAPON_SHOTGUN", [Hash] -> Boolean;
    KnockPedOffVehicle: "PED", "KNOCK_PED_OFF_VEHICLE", [Entity] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    LoadSceneStart: "STREAMING", "LOAD_SCENE_START", [Vector, Vector, Float, Int] -> Boolean, mutates;
    MakeObjectNotCarriable: "TASK", "MAKE_OBJECT_NOT_CARRIABLE", [Entity] -> Unit, mutates;
    MakePedDropWeapon: "WEAPON", "MAKE_PED_DROP_WEAPON", [Entity, Boolean, Int, Boolean, Boolean] -> Entity, mutates;
    NavmeshRequestPath: "PATH", "NAVMESH_REQUEST_PATH", [Entity, Vector, Vector, Int] -> Int, mutates;
    // Typed from GTA V.
    NetworkCanBail: "NETWORK", "NETWORK_CAN_BAIL", [] -> Boolean, mutates;
    NetworkCheckAccessAndAlertIfFail: "NETWORK", "NETWORK_CHECK_ACCESS_AND_ALERT_IF_FAIL", [] -> Boolean, mutates;
    NetworkGetPlayerIndexFromPed: "NETWORK", "NETWORK_GET_PLAYER_INDEX_FROM_PED", [Entity] -> Int;
    NetworkGetThisScriptIsNetworkScript: "NETWORK", "NETWORK_GET_THIS_SCRIPT_IS_NETWORK_SCRIPT", [] -> Boolean;
    // Typed from GTA V.
    NetworkHasAgeRestrictions: "NETWORK", "NETWORK_HAS_AGE_RESTRICTIONS", [] -> Boolean;
    NetworkIsHostOfThisScript: "NETWORK", "NETWORK_IS_HOST_OF_THIS_SCRIPT", [] -> Boolean;
    NetworkIsPlayerActive: "NETWORK", "NETWORK_IS_PLAYER_ACTIVE", [Int] -> Boolean;
    NetworkIsPlayerAParticipant: "NETWORK", "NETWORK_IS_PLAYER_A_PARTICIPANT", [Int] -> Boolean;
    NetworkIsPlayerIndexValid: "NETWORK", "NETWORK_IS_PLAYER_INDEX_VALID", [Int] -> Boolean;
    NetworkSetScriptIsSafeForNetworkGame: "MISC", "NETWORK_SET_SCRIPT_IS_SAFE_FOR_NETWORK_GAME", [] -> Unit, mutates;
    NetworkSetScriptReadyForEvents: "NETWORK", "NETWORK_SET_SCRIPT_READY_FOR_EVENTS", [Boolean] -> Unit, mutates;
    NetworkSpawnConfigSetFlags: "NETWORK", "NETWORK_SPAWN_CONFIG_SET_FLAGS", [Int] -> Unit, mutates;
    NetworkSpawnConfigSetGroundToRootOffset: "NETWORK", "NETWORK_SPAWN_CONFIG_SET_GROUND_TO_ROOT_OFFSET", [Float] -> Unit, mutates;
    NetworkSpawnConfigSetTuningFloat: "NETWORK", "NETWORK_SPAWN_CONFIG_SET_TUNING_FLOAT", [Hash, Float] -> Unit, mutates;
    NetworkTryAccessTunableBoolHash: "NETWORK", "NETWORK_TRY_ACCESS_TUNABLE_BOOL_HASH", [Hash, Hash, Boolean] -> Boolean, mutates;
    NetworkTryAccessTunableIntHash: "NETWORK", "NETWORK_TRY_ACCESS_TUNABLE_INT_HASH", [Hash, Hash, Int] -> Int, mutates;
    OnlyCleanUpObjectWhenOutOfRange: "OBJECT", "ONLY_CLEAN_UP_OBJECT_WHEN_OUT_OF_RANGE", [Entity] -> Unit, mutates;
    OpenSequenceTask: "TASK", "OPEN_SEQUENCE_TASK", [] -> Unit + [Int], mutates;
    ParseddataIsFileLoaded: "DATAFILE", "PARSEDDATA_IS_FILE_LOADED", [Int] -> Boolean, mutates;
    PauseScriptedConversation: "AUDIO", "PAUSE_SCRIPTED_CONVERSATION", [Hash, Boolean, Boolean, Boolean, Boolean] -> Unit, mutates;
    PedHasUseScenarioTask: "TASK", "PED_HAS_USE_SCENARIO_TASK", [Entity] -> Boolean, mutates;
    PinClosestMapEntity: "ENTITY", "PIN_CLOSEST_MAP_ENTITY", [Hash, Vector, Int] -> Int, mutates;
    PinInteriorInMemory: "INTERIOR", "PIN_INTERIOR_IN_MEMORY", [Int] -> Unit, mutates;
    PlaceEntityOnGroundProperly: "ENTITY", "PLACE_ENTITY_ON_GROUND_PROPERLY", [Entity, Boolean] -> Boolean, mutates;
    // Typed from GTA V.
    PlayFacialAnim: "PED", "PLAY_FACIAL_ANIM", [Entity, Hash, Hash] -> Unit, mutates;
    PointCamAtCoord: "CAMERA", "POINT_CAM_AT_COORD", [Int, Vector] -> Unit, mutates;
    PointCamAtEntity: "CAMERA", "POINT_CAM_AT_ENTITY", [Int, Entity, Vector, Boolean] -> Unit, mutates;
    PreventCollectionOfPortablePickup: "OBJECT", "PREVENT_COLLECTION_OF_PORTABLE_PICKUP", [Entity, Boolean, Boolean] -> Unit, mutates;
    QueueOperationToCreateSortedListOfPhotos: "GRAPHICS", "QUEUE_OPERATION_TO_CREATE_SORTED_LIST_OF_PHOTOS", [] -> Boolean, mutates;
    RegisterTarget: "PED", "REGISTER_TARGET", [Entity, Entity, Boolean] -> Unit, mutates;
    RemoveAllShockingEvents: "EVENT", "REMOVE_ALL_SHOCKING_EVENTS", [Boolean] -> Unit, mutates;
    RemoveAllShockingEventsOfType: "EVENT", "REMOVE_ALL_SHOCKING_EVENTS_OF_TYPE", [Hash, Boolean] -> Unit, mutates;
    RemoveAnimDict: "STREAMING", "REMOVE_ANIM_DICT", [Hash] -> Unit, mutates;
    RemoveBlip: "MAP", "REMOVE_BLIP", [Int] -> Unit, mutates;
    RemoveClipSet: "STREAMING", "REMOVE_CLIP_SET", [Hash] -> Unit, mutates;
    RemoveCoverPoint: "TASK", "REMOVE_COVER_POINT", [Int] -> Unit, mutates;
    RemoveDecal: "GRAPHICS", "REMOVE_DECAL", [Int] -> Unit, mutates;
    RemoveDecalsFromObject: "GRAPHICS", "REMOVE_DECALS_FROM_OBJECT", [Entity] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    RemoveDecalsInRange: "GRAPHICS", "REMOVE_DECALS_IN_RANGE", [Vector, Float] -> Unit, mutates;
    RemoveDispatchSpawnBlockingArea: "MISC", "REMOVE_DISPATCH_SPAWN_BLOCKING_AREA", [Int] -> Unit, mutates;
    RemoveEntityFromAudioMixGroup: "AUDIO", "REMOVE_ENTITY_FROM_AUDIO_MIX_GROUP", [Entity, Float] -> Unit, mutates;
    // Typed from GTA V.
    RemoveFromItemset: "ITEMSETS", "REMOVE_FROM_ITEMSET", [Int, Int] -> Unit, mutates;
    RemoveIplHash: "STREAMING", "REMOVE_IPL_HASH", [Hash] -> Unit, mutates;
    RemoveNamedPtfxAsset: "STREAMING", "REMOVE_NAMED_PTFX_ASSET", [Hash] -> Unit, mutates;
    // Typed from GTA V.
    RemoveNavmeshBlockingObject: "PATH", "REMOVE_NAVMESH_BLOCKING_OBJECT", [Int] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    RemoveParticleFxInRange: "GRAPHICS", "REMOVE_PARTICLE_FX_IN_RANGE", [Vector, Float] -> Unit, mutates;
    RemovePedDefensiveArea: "PED", "REMOVE_PED_DEFENSIVE_AREA", [Entity, Boolean] -> Unit, mutates;
    RemovePickup: "OBJECT", "REMOVE_PICKUP", [Entity] -> Unit, mutates;
    RemoveRelationshipGroup: "PED", "REMOVE_RELATIONSHIP_GROUP", [Hash] -> Unit, mutates;
    RemoveScenarioBlockingAreas: "PED", "REMOVE_SCENARIO_BLOCKING_AREAS", [] -> Unit, mutates;
    RemoveShockingEvent: "EVENT", "REMOVE_SHOCKING_EVENT", [Int] -> Boolean, mutates;
    RemoveShockingEventSpawnBlockingAreas: "EVENT", "REMOVE_SHOCKING_EVENT_SPAWN_BLOCKING_AREAS", [] -> Unit, mutates;
    RemoveVegModifierSphere: "GRAPHICS", "REMOVE_VEG_MODIFIER_SPHERE", [Int, Int] -> Unit, mutates;
    RemoveVehicleAsset: "VEHICLE", "REMOVE_VEHICLE_ASSET", [Hash] -> Unit, mutates;
    RemoveWaypointRecording: "TASK", "REMOVE_WAYPOINT_RECORDING", [Hash] -> Unit, mutates;
    RenderScriptCams: "CAMERA", "RENDER_SCRIPT_CAMS", [Boolean, Boolean, Int, Boolean, Boolean, Int] -> Unit, mutates;
    RequestAdditionalCollisionAtCoord: "STREAMING", "REQUEST_ADDITIONAL_COLLISION_AT_COORD", [Vector] -> Unit, mutates;
    RequestAnimDict: "STREAMING", "REQUEST_ANIM_DICT", [Hash] -> Unit, mutates;
    RequestClipSet: "STREAMING", "REQUEST_CLIP_SET", [Hash] -> Unit, mutates;
    RequestIplHash: "STREAMING", "REQUEST_IPL_HASH", [Hash] -> Unit, mutates;
    RequestNamedPtfxAsset: "STREAMING", "REQUEST_NAMED_PTFX_ASSET", [Hash] -> Unit, mutates;
    RequestVehicleAsset: "VEHICLE", "REQUEST_VEHICLE_ASSET", [Hash, Int] -> Unit, mutates;
    RequestVehicleHighDetailModel: "VEHICLE", "REQUEST_VEHICLE_HIGH_DETAIL_MODEL", [Entity] -> Unit, mutates;
    RequestWaypointRecording: "TASK", "REQUEST_WAYPOINT_RECORDING", [Hash] -> Unit, mutates;
    ResetMinimapFow: "MAP", "RESET_MINIMAP_FOW", [Hash] -> Unit, mutates;
    ResetParticleFxOverride: "GRAPHICS", "RESET_PARTICLE_FX_OVERRIDE", [Hash] -> Unit, mutates;
    ResetPedLastVehicle: "PED", "RESET_PED_LAST_VEHICLE", [Entity] -> Unit, mutates;
    ResetPlayerInputGait: "PLAYER", "RESET_PLAYER_INPUT_GAIT", [Int] -> Unit, mutates;
    ResetVehicleStuckTimer: "VEHICLE", "RESET_VEHICLE_STUCK_TIMER", [Entity, Int] -> Unit, mutates;
    RestartScriptedConversation: "AUDIO", "RESTART_SCRIPTED_CONVERSATION", [Hash] -> Unit, mutates;
    RetainEntityInInterior: "INTERIOR", "RETAIN_ENTITY_IN_INTERIOR", [Entity, Int] -> Unit, mutates;
    ReviveInjuredPed: "PED", "REVIVE_INJURED_PED", [Entity] -> Unit, mutates;
    ScriptOverrideEntityLootTablePermanent: "ENTITY", "SCRIPT_OVERRIDE_ENTITY_LOOT_TABLE_PERMANENT", [Entity, Hash] -> Boolean, mutates;
    ScriptThreadIteratorGetNextThreadId: "SCRIPT", "SCRIPT_THREAD_ITERATOR_GET_NEXT_THREAD_ID", [] -> Int, mutates;
    ScriptThreadIteratorReset: "SCRIPT", "SCRIPT_THREAD_ITERATOR_RESET", [] -> Unit, mutates;
    SetActivateObjectPhysicsAsSoonAsItIsUnfrozen: "OBJECT", "SET_ACTIVATE_OBJECT_PHYSICS_AS_SOON_AS_IT_IS_UNFROZEN", [Entity, Boolean] -> Unit, mutates;
    SetAirDragMultiplierForPlayersVehicle: "PLAYER", "SET_AIR_DRAG_MULTIPLIER_FOR_PLAYERS_VEHICLE", [Int, Float] -> Unit, mutates;
    SetAllowAnyWeaponDrop: "WEAPON", "SET_ALLOW_ANY_WEAPON_DROP", [Entity, Boolean] -> Unit, mutates;
    SetAllVehicleGeneratorsActive: "VEHICLE", "SET_ALL_VEHICLE_GENERATORS_ACTIVE", [] -> Unit, mutates;
    SetAmbientZoneState: "AUDIO", "SET_AMBIENT_ZONE_STATE", [Hash, Boolean, Boolean] -> Unit, mutates;
    SetAmmoInClip: "WEAPON", "SET_AMMO_IN_CLIP", [Entity, Hash, Int] -> Boolean, mutates;
    SetAnimalTuningBoolParam: "FLOCK", "SET_ANIMAL_TUNING_BOOL_PARAM", [Entity, Int, Boolean] -> Unit, mutates;
    SetAnimalTuningFloatParam: "FLOCK", "SET_ANIMAL_TUNING_FLOAT_PARAM", [Entity, Int, Float] -> Unit, mutates;
    SetAttributeBaseRank: "ATTRIBUTE", "SET_ATTRIBUTE_BASE_RANK", [Entity, Int, Int] -> Unit, mutates;
    SetBlipNameToPlayerName: "MAP", "SET_BLIP_NAME_TO_PLAYER_NAME", [Int, Int] -> Unit, mutates;
    SetBlipSprite: "MAP", "SET_BLIP_SPRITE", [Int, Hash, Boolean] -> Unit, mutates;
    SetBlockingOfNonTemporaryEventsForAmbientPedsThisFrame: "PED", "SET_BLOCKING_OF_NON_TEMPORARY_EVENTS_FOR_AMBIENT_PEDS_THIS_FRAME", [Boolean] -> Unit, mutates;
    SetBoatAnchor: "VEHICLE", "SET_BOAT_ANCHOR", [Entity, Boolean] -> Unit, mutates;
    SetBoatLowLodAnchorDistance: "VEHICLE", "SET_BOAT_LOW_LOD_ANCHOR_DISTANCE", [Entity, Float] -> Unit, mutates;
    SetBoatRemainsAnchoredWhilePlayerIsDriver: "VEHICLE", "SET_BOAT_REMAINS_ANCHORED_WHILE_PLAYER_IS_DRIVER", [Entity, Boolean, Boolean] -> Unit, mutates;
    SetBoatSinksWhenWrecked: "VEHICLE", "SET_BOAT_SINKS_WHEN_WRECKED", [Entity, Boolean] -> Unit, mutates;
    SetCamActive: "CAMERA", "SET_CAM_ACTIVE", [Int, Boolean] -> Unit, mutates;
    SetCamActiveWithInterp: "CAMERA", "SET_CAM_ACTIVE_WITH_INTERP", [Int, Int, Int, Int, Int] -> Unit, mutates;
    SetCamControlsMiniMapHeading: "CAMERA", "SET_CAM_CONTROLS_MINI_MAP_HEADING", [Int, Boolean] -> Unit, mutates;
    SetCamFarClip: "CAMERA", "SET_CAM_FAR_CLIP", [Int, Float] -> Unit, mutates;
    SetCamFov: "CAMERA", "SET_CAM_FOV", [Int, Float] -> Unit, mutates;
    SetCamMotionBlurStrength: "CAMERA", "SET_CAM_MOTION_BLUR_STRENGTH", [Int, Float] -> Unit, mutates;
    SetCamNearClip: "CAMERA", "SET_CAM_NEAR_CLIP", [Int, Float] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    SetCamParams: "CAMERA", "SET_CAM_PARAMS", [Int, Vector, Vector, Float, Int, Int, Int, Int, Int, Int] -> Unit, mutates;
    // Typed from GTA V.
    SetCanAdjustGroundClearance: "VEHICLE", "SET_CAN_ADJUST_GROUND_CLEARANCE", [Entity, Boolean] -> Unit, mutates;
    SetCanAutoVaultOnEntity: "ENTITY", "SET_CAN_AUTO_VAULT_ON_ENTITY", [Entity, Boolean] -> Unit, mutates;
    SetCanClimbOnEntity: "ENTITY", "SET_CAN_CLIMB_ON_ENTITY", [Entity, Boolean] -> Unit, mutates;
    SetCombatFloat: "PED", "SET_COMBAT_FLOAT", [Entity, Int, Float] -> Unit, mutates;
    SetControlShake: "PAD", "SET_CONTROL_SHAKE", [Int, Int, Int] -> Unit, mutates;
    SetControlValueNextFrame: "PAD", "SET_CONTROL_VALUE_NEXT_FRAME", [Int, Hash, Float] -> Boolean, mutates;
    // Typed from GTA V.
    SetCorpseRagdollFriction: "PED", "SET_CORPSE_RAGDOLL_FRICTION", [Entity, Float] -> Unit, mutates;
    SetCurrentPedVehicleWeapon: "WEAPON", "SET_CURRENT_PED_VEHICLE_WEAPON", [Entity, Hash] -> Boolean, mutates;
    SetCurrWeatherState: "MISC", "SET_CURR_WEATHER_STATE", [Hash, Hash, Float, Boolean] -> Unit, mutates;
    // Typed from GTA V.
    SetCutscenesWeaponFlashlightOnThisFrame: "OBJECT", "SET_CUTSCENES_WEAPON_FLASHLIGHT_ON_THIS_FRAME", [Entity, Boolean] -> Unit, mutates;
    SetDecisionMaker: "EVENT", "SET_DECISION_MAKER", [Entity, Hash] -> Unit, mutates;
    SetDecisionMakerToDefault: "EVENT", "SET_DECISION_MAKER_TO_DEFAULT", [Entity] -> Unit, mutates;
    SetDisableBreaking: "PHYSICS", "SET_DISABLE_BREAKING", [Entity, Boolean] -> Unit, mutates;
    SetDisableFragDamage: "PHYSICS", "SET_DISABLE_FRAG_DAMAGE", [Entity, Boolean] -> Unit, mutates;
    SetDisableSuperdummy: "VEHICLE", "SET_DISABLE_SUPERDUMMY", [Entity, Boolean] -> Unit, mutates;
    SetDontAllowPlayerToEnterVehicleIfLockedForPlayer: "VEHICLE", "SET_DONT_ALLOW_PLAYER_TO_ENTER_VEHICLE_IF_LOCKED_FOR_PLAYER", [Entity, Boolean] -> Unit, mutates;
    SetDoorAllowedToBeBrokenOff: "VEHICLE", "SET_DOOR_ALLOWED_TO_BE_BROKEN_OFF", [Entity, Int, Boolean] -> Unit, mutates;
    // Typed from GTA V.
    SetDriverAbility: "PED", "SET_DRIVER_ABILITY", [Entity, Float] -> Unit, mutates;
    // Typed from GTA V.
    SetDriverAggressiveness: "PED", "SET_DRIVER_AGGRESSIVENESS", [Entity, Float] -> Unit, mutates;
    // Typed from GTA V.
    SetDriverRacingModifier: "PED", "SET_DRIVER_RACING_MODIFIER", [Entity, Float] -> Unit, mutates;
    SetDriveTaskCruiseSpeed: "TASK", "SET_DRIVE_TASK_CRUISE_SPEED", [Entity, Float] -> Unit, mutates;
    // Typed from GTA V.
    SetDriveTaskDrivingStyle: "TASK", "SET_DRIVE_TASK_DRIVING_STYLE", [Entity, Int] -> Unit, mutates;
    SetEnableBoundAnkles: "PED", "SET_ENABLE_BOUND_ANKLES", [Entity, Boolean] -> Unit, mutates;
    SetEnableHandcuffs: "PED", "SET_ENABLE_HANDCUFFS", [Entity, Boolean, Boolean] -> Unit, mutates;
    SetEnableVehicleSlipstreaming: "VEHICLE", "SET_ENABLE_VEHICLE_SLIPSTREAMING", [Boolean] -> Unit, mutates;
    SetEntityAsNoLongerNeeded: "ENTITY", "SET_ENTITY_AS_NO_LONGER_NEEDED", [Entity] -> Unit, mutates;
    SetEntityCanBeDamaged: "ENTITY", "SET_ENTITY_CAN_BE_DAMAGED", [Entity, Boolean] -> Unit, mutates;
    SetEntityCanBeDamagedByRelationshipGroup: "ENTITY", "SET_ENTITY_CAN_BE_DAMAGED_BY_RELATIONSHIP_GROUP", [Entity, Boolean, Hash] -> Unit, mutates;
    SetEntityCanBeTargetedWithoutLos: "ENTITY", "SET_ENTITY_CAN_BE_TARGETED_WITHOUT_LOS", [Entity, Boolean] -> Unit, mutates;
    SetEntityDynamic: "ENTITY", "SET_ENTITY_DYNAMIC", [Entity, Boolean] -> Unit, mutates;
    // Typed from RDR2, last 1 parameter dropped.
    SetEntityIsTargetPriority: "ENTITY", "SET_ENTITY_IS_TARGET_PRIORITY", [Entity, Boolean] -> Unit, mutates;
    SetEntityLoadCollisionFlag: "ENTITY", "SET_ENTITY_LOAD_COLLISION_FLAG", [Entity, Boolean] -> Unit, mutates;
    SetEntityLodDist: "ENTITY", "SET_ENTITY_LOD_DIST", [Entity, Int] -> Unit, mutates;
    SetEntityNoweapondecals: "ENTITY", "SET_ENTITY_NOWEAPONDECALS", [Entity, Boolean] -> Unit, mutates;
    SetEntityNoCollisionEntity: "ENTITY", "SET_ENTITY_NO_COLLISION_ENTITY", [Entity, Entity, Boolean] -> Unit, mutates;
    SetEntityOnlyDamagedByPlayer: "ENTITY", "SET_ENTITY_ONLY_DAMAGED_BY_PLAYER", [Entity, Boolean] -> Unit, mutates;
    SetEntityOnlyDamagedByRelationshipGroup: "ENTITY", "SET_ENTITY_ONLY_DAMAGED_BY_RELATIONSHIP_GROUP", [Entity, Boolean, Hash] -> Unit, mutates;
    SetEntityShouldFreezeWaitingOnCollision: "ENTITY", "SET_ENTITY_SHOULD_FREEZE_WAITING_ON_COLLISION", [Entity, Boolean] -> Unit, mutates;
    SetFocusEntity: "STREAMING", "SET_FOCUS_ENTITY", [Entity] -> Unit, mutates;
    SetFocusPosAndVel: "STREAMING", "SET_FOCUS_POS_AND_VEL", [Vector, Vector] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    SetForceObjectThisFrame: "OBJECT", "SET_FORCE_OBJECT_THIS_FRAME", [Vector, Float] -> Unit, mutates;
    SetForceVehicleEngineDamageByBullet: "VEHICLE", "SET_FORCE_VEHICLE_ENGINE_DAMAGE_BY_BULLET", [Entity, Boolean] -> Unit, mutates;
    SetGameplayCamShakeAmplitude: "CAMERA", "SET_GAMEPLAY_CAM_SHAKE_AMPLITUDE", [Float] -> Unit, mutates;
    SetGamePaused: "MISC", "SET_GAME_PAUSED", [Boolean] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    SetHdArea: "STREAMING", "SET_HD_AREA", [Vector, Float] -> Unit, mutates;
    SetIkTarget: "PED", "SET_IK_TARGET", [Entity, Int, Entity, Int, Vector, Int, Int, Int] -> Unit, mutates;
    SetInputExclusive: "PAD", "SET_INPUT_EXCLUSIVE", [Int, Hash] -> Unit, mutates;
    SetLootingFlag: "PED", "SET_LOOTING_FLAG", [Entity, Int, Boolean] -> Unit, mutates;
    SetMinimapFowRevealCoordinate: "MAP", "SET_MINIMAP_FOW_REVEAL_COORDINATE", [Vector, Hash] -> Unit, mutates;
    // Typed from GTA V, last 2 parameters dropped.
    SetMountedWeaponTarget: "TASK", "SET_MOUNTED_WEAPON_TARGET", [Entity, Entity, Entity, Vector] -> Unit, mutates;
    SetNoLoadingScreen: "SCRIPT", "SET_NO_LOADING_SCREEN", [Boolean] -> Unit, mutates;
    SetObjectAllowLowLodBuoyancy: "OBJECT", "SET_OBJECT_ALLOW_LOW_LOD_BUOYANCY", [Entity, Boolean] -> Unit, mutates;
    SetObjectAsNoLongerNeeded: "ENTITY", "SET_OBJECT_AS_NO_LONGER_NEEDED", [Entity] -> Unit, mutates;
    // Typed from GTA V.
    SetObjectForceVehiclesToAvoid: "OBJECT", "SET_OBJECT_FORCE_VEHICLES_TO_AVOID", [Entity, Boolean] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    SetObjectPhysicsParams: "OBJECT", "SET_OBJECT_PHYSICS_PARAMS", [Entity, Float, Float, Vector, Vector, Float, Float, Float] -> Unit, mutates;
    SetObjectTakesDamageFromCollidingWithBuildings: "OBJECT", "SET_OBJECT_TAKES_DAMAGE_FROM_COLLIDING_WITH_BUILDINGS", [Entity, Boolean] -> Unit, mutates;
    SetObjectTargettable: "OBJECT", "SET_OBJECT_TARGETTABLE", [Entity, Boolean] -> Unit, mutates;
    SetObjectTintIndex: "OBJECT", "SET_OBJECT_TINT_INDEX", [Entity, Int] -> Unit, mutates;
    SetParticleFxBulletImpactScale: "GRAPHICS", "SET_PARTICLE_FX_BULLET_IMPACT_SCALE", [Float] -> Unit, mutates;
    SetParticleFxLoopedAlpha: "GRAPHICS", "SET_PARTICLE_FX_LOOPED_ALPHA", [Int, Float] -> Unit, mutates;
    SetParticleFxLoopedFarClipDist: "GRAPHICS", "SET_PARTICLE_FX_LOOPED_FAR_CLIP_DIST", [Int, Float] -> Unit, mutates;
    SetParticleFxLoopedOffsets: "GRAPHICS", "SET_PARTICLE_FX_LOOPED_OFFSETS", [Int, Vector, Vector] -> Unit, mutates;
    SetParticleFxLoopedScale: "GRAPHICS", "SET_PARTICLE_FX_LOOPED_SCALE", [Int, Float] -> Unit, mutates;
    SetParticleFxNonLoopedAlpha: "GRAPHICS", "SET_PARTICLE_FX_NON_LOOPED_ALPHA", [Float] -> Unit, mutates;
    SetParticleFxNonLoopedColour: "GRAPHICS", "SET_PARTICLE_FX_NON_LOOPED_COLOUR", [Float, Float, Float] -> Unit, mutates;
    SetParticleFxOverride: "GRAPHICS", "SET_PARTICLE_FX_OVERRIDE", [Hash, Hash] -> Unit, mutates;
    SetPedAsNoLongerNeeded: "ENTITY", "SET_PED_AS_NO_LONGER_NEEDED", [Entity] -> Unit, mutates;
    SetPedCanArmIk: "PED", "SET_PED_CAN_ARM_IK", [Entity, Boolean] -> Unit, mutates;
    // Typed from GTA V.
    SetPedCanBeTargetedWhenInjured: "PED", "SET_PED_CAN_BE_TARGETED_WHEN_INJURED", [Entity, Boolean] -> Unit, mutates;
    SetPedCanHeadIk: "PED", "SET_PED_CAN_HEAD_IK", [Entity, Boolean] -> Unit, mutates;
    SetPedCanPlayAmbientAnims: "PED", "SET_PED_CAN_PLAY_AMBIENT_ANIMS", [Entity, Boolean] -> Unit, mutates;
    SetPedCanPlayAmbientBaseAnims: "PED", "SET_PED_CAN_PLAY_AMBIENT_BASE_ANIMS", [Entity, Boolean] -> Unit, mutates;
    SetPedCanPlayGestureAnims: "PED", "SET_PED_CAN_PLAY_GESTURE_ANIMS", [Entity, Int, Int] -> Unit, mutates;
    SetPedCanUseAutoConversationLookat: "PED", "SET_PED_CAN_USE_AUTO_CONVERSATION_LOOKAT", [Entity, Boolean] -> Unit, mutates;
    SetPedCombatMovement: "PED", "SET_PED_COMBAT_MOVEMENT", [Entity, Int] -> Unit, mutates;
    SetPedCombatRange: "PED", "SET_PED_COMBAT_RANGE", [Entity, Int] -> Unit, mutates;
    // Typed from RDR2, last 1 parameter dropped.
    SetPedCurrentWeaponVisible: "WEAPON", "SET_PED_CURRENT_WEAPON_VISIBLE", [Entity, Boolean, Boolean, Boolean] -> Unit, mutates;
    SetPedDefensiveAreaDirection: "PED", "SET_PED_DEFENSIVE_AREA_DIRECTION", [Entity, Vector, Boolean] -> Unit, mutates;
    SetPedDefensiveAreaVolume: "PED", "SET_PED_DEFENSIVE_AREA_VOLUME", [Entity, Int, Boolean, Boolean, Boolean] -> Unit, mutates;
    SetPedDesiredHeading: "PED", "SET_PED_DESIRED_HEADING", [Entity, Float] -> Unit, mutates;
    SetPedFiringPattern: "PED", "SET_PED_FIRING_PATTERN", [Entity, Hash] -> Unit, mutates;
    SetPedFleeAttributes: "PED", "SET_PED_FLEE_ATTRIBUTES", [Entity, Int, Boolean] -> Unit, mutates;
    SetPedGroupMemberPassengerIndex: "PED", "SET_PED_GROUP_MEMBER_PASSENGER_INDEX", [Entity, Int] -> Unit, mutates;
    // Typed from GTA V.
    SetPedIsIgnoredByAutoOpenDoors: "PED", "SET_PED_IS_IGNORED_BY_AUTO_OPEN_DOORS", [Entity, Boolean] -> Unit, mutates;
    SetPedLassoHogtieFlag: "PED", "SET_PED_LASSO_HOGTIE_FLAG", [Entity, Int, Boolean] -> Unit, mutates;
    SetPedLegIkMode: "PED", "SET_PED_LEG_IK_MODE", [Entity, Int] -> Unit, mutates;
    SetPedOffTransportSeat: "AITRANSPORT", "SET_PED_OFF_TRANSPORT_SEAT", [Entity, Int] -> Unit, mutates;
    SetPedRelationshipGroupDefaultHash: "PED", "SET_PED_RELATIONSHIP_GROUP_DEFAULT_HASH", [Entity, Hash] -> Unit, mutates;
    SetPedShootRate: "PED", "SET_PED_SHOOT_RATE", [Entity, Int] -> Unit, mutates;
    SetPedShouldPlayCombatScenarioExit: "PED", "SET_PED_SHOULD_PLAY_COMBAT_SCENARIO_EXIT", [Entity, Vector, Int] -> Boolean, mutates;
    SetPedShouldPlayDirectedNormalScenarioExit: "PED", "SET_PED_SHOULD_PLAY_DIRECTED_NORMAL_SCENARIO_EXIT", [Entity, Vector] -> Boolean, mutates;
    // Typed from RDR2, last 1 parameter dropped.
    SetPedShouldPlayEmotionalScenarioExit: "PED", "SET_PED_SHOULD_PLAY_EMOTIONAL_SCENARIO_EXIT", [Entity, Vector, Int] -> Boolean, mutates;
    SetPedShouldPlayFleeScenarioExit: "PED", "SET_PED_SHOULD_PLAY_FLEE_SCENARIO_EXIT", [Entity, Vector, Int] -> Boolean, mutates;
    SetPedShouldPlayImmediateScenarioExit: "PED", "SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT", [Entity] -> Unit, mutates;
    SetPedShouldPlayNormalScenarioExit: "PED", "SET_PED_SHOULD_PLAY_NORMAL_SCENARIO_EXIT", [Entity] -> Unit, mutates;
    // Typed from RDR2, last 1 parameter dropped.
    SetPedShouldPlayQuickScenarioExit: "PED", "SET_PED_SHOULD_PLAY_QUICK_SCENARIO_EXIT", [Entity, Vector, Int] -> Boolean, mutates;
    SetPedTargetLossResponse: "PED", "SET_PED_TARGET_LOSS_RESPONSE", [Entity, Int] -> Unit, mutates;
    // Typed from RDR2, last 1 parameter dropped.
    SetPedUsingActionMode: "PED", "SET_PED_USING_ACTION_MODE", [Entity, Boolean, Int] -> Unit, mutates;
    SetPedWetnessEnabledThisFrame: "PED", "SET_PED_WETNESS_ENABLED_THIS_FRAME", [Entity] -> Unit, mutates;
    SetPedWetnessHeight: "PED", "SET_PED_WETNESS_HEIGHT", [Entity, Float] -> Unit, mutates;
    SetPlayerModel: "PLAYER", "SET_PLAYER_MODEL", [Int, Hash, Boolean] -> Unit, mutates;
    SetPlayerSimulateAiming: "PLAYER", "SET_PLAYER_SIMULATE_AIMING", [Int, Boolean] -> Unit, mutates;
    SetScriptGfxDrawOrder: "GRAPHICS", "SET_SCRIPT_GFX_DRAW_ORDER", [Int] -> Unit, mutates;
    SetScriptWithNameHashAsNoLongerNeeded: "SCRIPT", "SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED", [Hash] -> Unit, mutates;
    SetSequenceToRepeat: "TASK", "SET_SEQUENCE_TO_REPEAT", [Int, Int] -> Unit, mutates;
    SetStreamedTxdAsNoLongerNeeded: "TXD", "SET_STREAMED_TXD_AS_NO_LONGER_NEEDED", [Hash] -> Unit, mutates;
    // Typed from GTA V.
    SetTaskVehicleChaseBehaviorFlag: "TASK", "SET_TASK_VEHICLE_CHASE_BEHAVIOR_FLAG", [Entity, Int, Boolean] -> Unit, mutates;
    // Typed from GTA V.
    SetTaskVehicleChaseIdealPursuitDistance: "TASK", "SET_TASK_VEHICLE_CHASE_IDEAL_PURSUIT_DISTANCE", [Entity, Float] -> Unit, mutates;
    SetTextRenderId: "HUD", "SET_TEXT_RENDER_ID", [Int] -> Unit, mutates;
    SetThisScriptCanBePaused: "MISC", "SET_THIS_SCRIPT_CAN_BE_PAUSED", [Boolean] -> Unit, mutates;
    SetThisThreadPriority: "BUILTIN", "SET_THIS_THREAD_PRIORITY", [Int] -> Unit, mutates;
    SetTimecycleModifierStrength: "GRAPHICS", "SET_TIMECYCLE_MODIFIER_STRENGTH", [Float] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    SetTrackedPointInfo: "GRAPHICS", "SET_TRACKED_POINT_INFO", [Int, Vector, Float] -> Unit, mutates;
    SetTrainCruiseSpeed: "VEHICLE", "SET_TRAIN_CRUISE_SPEED", [Entity, Float] -> Unit, mutates;
    SetTrainSpeed: "VEHICLE", "SET_TRAIN_SPEED", [Entity, Float] -> Unit, mutates;
    SetTransitionOutOfTimecycleModifier: "GRAPHICS", "SET_TRANSITION_OUT_OF_TIMECYCLE_MODIFIER", [Float] -> Unit, mutates;
    SetTransitionTimecycleModifier: "GRAPHICS", "SET_TRANSITION_TIMECYCLE_MODIFIER", [Hash, Float] -> Unit, mutates;
    SetTransportConfigFlag: "AITRANSPORT", "SET_TRANSPORT_CONFIG_FLAG", [Entity, Int, Boolean] -> Unit, mutates;
    SetVehicleAiCanUseExclusiveSeats: "VEHICLE", "SET_VEHICLE_AI_CAN_USE_EXCLUSIVE_SEATS", [Entity, Boolean] -> Unit, mutates;
    SetVehicleAllowHomingMissleLockon: "VEHICLE", "SET_VEHICLE_ALLOW_HOMING_MISSLE_LOCKON", [Entity, Boolean] -> Unit, mutates;
    SetVehicleAsNoLongerNeeded: "ENTITY", "SET_VEHICLE_AS_NO_LONGER_NEEDED", [Entity] -> Unit, mutates;
    SetVehicleCanBeTargetted: "VEHICLE", "SET_VEHICLE_CAN_BE_TARGETTED", [Entity, Boolean] -> Unit, mutates;
    SetVehicleDoorControl: "VEHICLE", "SET_VEHICLE_DOOR_CONTROL", [Entity, Int, Int, Float] -> Unit, mutates;
    SetVehicleDoorLatched: "VEHICLE", "SET_VEHICLE_DOOR_LATCHED", [Entity, Int, Boolean, Boolean, Boolean] -> Unit, mutates;
    SetVehicleExclusiveDriver: "VEHICLE", "SET_VEHICLE_EXCLUSIVE_DRIVER", [Entity, Entity, Int] -> Unit, mutates;
    SetVehicleHasBeenOwnedByPlayer: "VEHICLE", "SET_VEHICLE_HAS_BEEN_OWNED_BY_PLAYER", [Entity, Boolean] -> Unit, mutates;
    SetVehicleIsConsideredByPlayer: "VEHICLE", "SET_VEHICLE_IS_CONSIDERED_BY_PLAYER", [Entity, Boolean] -> Unit, mutates;
    SetVehicleKeepEngineOnWhenAbandoned: "VEHICLE", "SET_VEHICLE_KEEP_ENGINE_ON_WHEN_ABANDONED", [Entity, Boolean] -> Unit, mutates;
    SetVehicleLimitSpeedWhenPlayerInactive: "VEHICLE", "SET_VEHICLE_LIMIT_SPEED_WHEN_PLAYER_INACTIVE", [Entity, Boolean] -> Unit, mutates;
    SetVehicleLodMultiplier: "VEHICLE", "SET_VEHICLE_LOD_MULTIPLIER", [Entity, Float] -> Unit, mutates;
    SetVehicleNotStealableAmbiently: "VEHICLE", "SET_VEHICLE_NOT_STEALABLE_AMBIENTLY", [Entity, Boolean] -> Unit, mutates;
    SetVehicleStaysFrozenWhenCleanedUp: "VEHICLE", "SET_VEHICLE_STAYS_FROZEN_WHEN_CLEANED_UP", [Entity, Boolean] -> Unit, mutates;
    SetVehicleSteerBias: "VEHICLE", "SET_VEHICLE_STEER_BIAS", [Entity, Float] -> Unit, mutates;
    SetVehicleStopInstantlyWhenPlayerInactive: "VEHICLE", "SET_VEHICLE_STOP_INSTANTLY_WHEN_PLAYER_INACTIVE", [Entity, Boolean] -> Unit, mutates;
    SetVehicleWheelsCanBreakOffWhenBlowUp: "VEHICLE", "SET_VEHICLE_WHEELS_CAN_BREAK_OFF_WHEN_BLOW_UP", [Entity, Boolean] -> Unit, mutates;
    SetVolumeCoords: "VOLUME", "SET_VOLUME_COORDS", [Int, Vector] -> Boolean, mutates;
    SetVolumeRotation: "VOLUME", "SET_VOLUME_ROTATION", [Int, Vector] -> Boolean, mutates;
    SetVolumeScale: "VOLUME", "SET_VOLUME_SCALE", [Int, Vector] -> Boolean, mutates;
    SetWaypointOff: "MAP", "SET_WAYPOINT_OFF", [] -> Unit, mutates;
    ShakeCam: "CAMERA", "SHAKE_CAM", [Int, Hash, Float] -> Unit, mutates;
    ShakeGameplayCam: "CAMERA", "SHAKE_GAMEPLAY_CAM", [Hash, Float] -> Unit, mutates;
    // Typed from GTA V.
    ShootSingleBulletBetweenCoords: "MISC", "SHOOT_SINGLE_BULLET_BETWEEN_COORDS", [Vector, Vector, Int, Boolean, Hash, Entity, Boolean, Boolean, Float] -> Unit, mutates;
    ShutdownLoadingScreen: "SCRIPT", "SHUTDOWN_LOADING_SCREEN", [] -> Unit, mutates;
    SimulatedRouteIsLoaded: "PATH", "SIMULATED_ROUTE_IS_LOADED", [Int] -> Boolean, mutates;
    SimulatePlayerInputGait: "PLAYER", "SIMULATE_PLAYER_INPUT_GAIT", [Int, Float, Int, Float, Boolean, Boolean] -> Unit, mutates;
    // Typed from GTA V.
    SkipRadioForward: "AUDIO", "SKIP_RADIO_FORWARD", [] -> Unit, mutates;
    SkipToNextScriptedConversationLine: "AUDIO", "SKIP_TO_NEXT_SCRIPTED_CONVERSATION_LINE", [Hash] -> Unit, mutates;
    SpawnpointsCancelSearch: "PED", "SPAWNPOINTS_CANCEL_SEARCH", [] -> Unit, mutates;
    SpawnpointsGetNumSearchResults: "PED", "SPAWNPOINTS_GET_NUM_SEARCH_RESULTS", [] -> Int, mutates;
    // Typed from GTA V.
    SpawnpointsGetSearchResult: "PED", "SPAWNPOINTS_GET_SEARCH_RESULT", [Int] -> Unit + [Float, Float, Float], mutates;
    SpawnpointsIsSearchActive: "PED", "SPAWNPOINTS_IS_SEARCH_ACTIVE", [] -> Boolean, mutates;
    SpawnpointsIsSearchComplete: "PED", "SPAWNPOINTS_IS_SEARCH_COMPLETE", [] -> Boolean, mutates;
    SpawnpointsIsSearchFailed: "PED", "SPAWNPOINTS_IS_SEARCH_FAILED", [] -> Boolean, mutates;
    StartExpensiveSynchronousShapeTestLosProbe: "SHAPETEST", "START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE", [Vector, Vector, Int, Entity, Int] -> Int, mutates;
    StartPetrolTrailDecals: "GRAPHICS", "START_PETROL_TRAIL_DECALS", [Int, Int] -> Unit, mutates;
    StartShapeTestBox: "SHAPETEST", "START_SHAPE_TEST_BOX", [Vector, Vector, Vector, Int, Int, Entity, Int] -> Int, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    StartShapeTestCapsule: "SHAPETEST", "START_SHAPE_TEST_CAPSULE", [Vector, Vector, Float, Int, Entity, Int] -> Int, mutates;
    StartShapeTestLosProbe: "SHAPETEST", "START_SHAPE_TEST_LOS_PROBE", [Vector, Vector, Int, Entity, Int] -> Int, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    StartShapeTestSweptSphere: "SHAPETEST", "START_SHAPE_TEST_SWEPT_SPHERE", [Vector, Vector, Float, Int, Entity, Int] -> Int, mutates;
    StopAnimTask: "TASK", "STOP_ANIM_TASK", [Entity, Hash, Hash, Float] -> Unit, mutates;
    StopBringingVehicleToHalt: "VEHICLE", "STOP_BRINGING_VEHICLE_TO_HALT", [Entity] -> Unit, mutates;
    StopCamPointing: "CAMERA", "STOP_CAM_POINTING", [Int] -> Unit, mutates;
    StopCamShaking: "CAMERA", "STOP_CAM_SHAKING", [Int, Boolean] -> Unit, mutates;
    StopControlShake: "PAD", "STOP_CONTROL_SHAKE", [Int] -> Unit, mutates;
    StopCurrentPlayingAmbientSpeech: "AUDIO", "STOP_CURRENT_PLAYING_AMBIENT_SPEECH", [Entity, Int] -> Unit, mutates;
    StopCurrentPlayingSpeech: "AUDIO", "STOP_CURRENT_PLAYING_SPEECH", [Entity, Int] -> Unit, mutates;
    StopGameplayCamShaking: "CAMERA", "STOP_GAMEPLAY_CAM_SHAKING", [Boolean] -> Unit, mutates;
    StopPedSpeaking: "AUDIO", "STOP_PED_SPEAKING", [Entity, Boolean] -> Unit, mutates;
    // Typed from GTA V.
    StopRenderingScriptCamsUsingCatchUp: "CAMERA", "STOP_RENDERING_SCRIPT_CAMS_USING_CATCH_UP", [Boolean, Float, Int, Int] -> Unit, mutates;
    StopScriptedConversation: "AUDIO", "STOP_SCRIPTED_CONVERSATION", [Hash, Boolean, Boolean] -> Int, mutates;
    SuppressShockingEventsNextFrame: "EVENT", "SUPPRESS_SHOCKING_EVENTS_NEXT_FRAME", [] -> Unit, mutates;
    TaskAchieveHeading: "TASK", "TASK_ACHIEVE_HEADING", [Entity, Float, Int] -> Unit, mutates;
    TaskAnimalUnalerted: "TASK", "TASK_ANIMAL_UNALERTED", [Entity, Int, Int, Int, Int] -> Unit, mutates;
    TaskArrestPed: "TASK", "TASK_ARREST_PED", [Entity, Entity] -> Unit, mutates;
    TaskBark: "TASK", "TASK_BARK", [Entity, Entity, Hash] -> Unit, mutates;
    // Typed from GTA V.
    TaskBoatMission: "TASK", "TASK_BOAT_MISSION", [Entity, Entity, Entity, Entity, Vector, Int, Float, Int, Float, Int] -> Unit, mutates;
    TaskCarriable: "TASK", "TASK_CARRIABLE", [Entity, Hash, Entity, Int, Int] -> Unit, mutates;
    TaskClearDefensiveArea: "TASK", "TASK_CLEAR_DEFENSIVE_AREA", [Entity] -> Unit, mutates;
    TaskClearLookAt: "TASK", "TASK_CLEAR_LOOK_AT", [Entity] -> Unit, mutates;
    TaskCower: "TASK", "TASK_COWER", [Entity, Int, Entity, Hash] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskDriveBy: "TASK", "TASK_DRIVE_BY", [Entity, Entity, Entity, Vector, Float, Int, Boolean, Hash] -> Unit, mutates;
    TaskDuck: "TASK", "TASK_DUCK", [Entity, Int] -> Unit, mutates;
    // Typed from RDR2, last 1 parameter dropped.
    TaskEnterVehicle: "TASK", "TASK_ENTER_VEHICLE", [Entity, Entity, Int, Int, Float, Int] -> Unit, mutates;
    TaskEvasiveAnim: "TASK", "TASK_EVASIVE_ANIM", [Entity, Entity, Int] -> Unit, mutates;
    TaskFlyAway: "TASK", "TASK_FLY_AWAY", [Entity, Entity] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskFlyToCoord: "TASK", "TASK_FLY_TO_COORD", [Entity, Float, Vector, Boolean, Boolean] -> Unit, mutates;
    TaskForceMotionState: "TASK", "TASK_FORCE_MOTION_STATE", [Entity, Hash, Boolean] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskGuardAssignedDefensiveArea: "TASK", "TASK_GUARD_ASSIGNED_DEFENSIVE_AREA", [Entity, Vector, Float, Float, Int] -> Unit, mutates;
    TaskGuardCurrentPosition: "TASK", "TASK_GUARD_CURRENT_POSITION", [Entity, Float, Float, Boolean] -> Unit, mutates;
    TaskHandsUp: "TASK", "TASK_HANDS_UP", [Entity, Int, Entity, Int, Int] -> Unit, mutates;
    // Typed from GTA V.
    TaskHeliChase: "TASK", "TASK_HELI_CHASE", [Entity, Entity, Vector] -> Unit, mutates;
    TaskKnockedOut: "TASK", "TASK_KNOCKED_OUT", [Entity, Float, Boolean] -> Unit, mutates;
    TaskLeaveAnyVehicle: "TASK", "TASK_LEAVE_ANY_VEHICLE", [Entity, Int, Int] -> Unit, mutates;
    // Typed from GTA V.
    TaskOpenVehicleDoor: "TASK", "TASK_OPEN_VEHICLE_DOOR", [Entity, Entity, Int, Int, Float] -> Unit, mutates;
    TaskPause: "TASK", "TASK_PAUSE", [Entity, Int] -> Unit, mutates;
    TaskPerformSequence: "TASK", "TASK_PERFORM_SEQUENCE", [Entity, Int] -> Unit, mutates;
    TaskPerformSequenceFromProgress: "TASK", "TASK_PERFORM_SEQUENCE_FROM_PROGRESS", [Entity, Int, Int, Int] -> Unit, mutates;
    // Typed from GTA V.
    TaskRappelFromHeli: "TASK", "TASK_RAPPEL_FROM_HELI", [Entity, Float] -> Unit, mutates;
    TaskReact: "TASK", "TASK_REACT", [Entity, Entity, Vector, Hash, Float, Float, Int] -> Unit, mutates;
    TaskSetBlockingOfNonTemporaryEvents: "TASK", "TASK_SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", [Entity, Boolean] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskSetSphereDefensiveArea: "TASK", "TASK_SET_SPHERE_DEFENSIVE_AREA", [Entity, Vector, Float] -> Unit, mutates;
    TaskStandStill: "TASK", "TASK_STAND_STILL", [Entity, Int] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskStartScenarioAtPosition: "TASK", "TASK_START_SCENARIO_AT_POSITION", [Entity, Hash, Vector, Float, Int, Boolean, Boolean, Hash, Float, Boolean] -> Unit, mutates;
    TaskStartScenarioInPlaceHash: "TASK", "TASK_START_SCENARIO_IN_PLACE_HASH", [Entity, Hash, Int, Boolean, Hash, Float, Boolean] -> Unit, mutates;
    TaskSwapFishingBait: "TASK", "TASK_SWAP_FISHING_BAIT", [Entity, Hash, Boolean] -> Unit, mutates;
    TaskTurnPedToFaceCoord: "TASK", "TASK_TURN_PED_TO_FACE_COORD", [Entity, Vector, Int] -> Unit, mutates;
    TaskTurnToFaceClosestPed: "TASK", "TASK_TURN_TO_FACE_CLOSEST_PED", [Entity, Float, Float, Int] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskUseNearestScenarioChainToCoord: "TASK", "TASK_USE_NEAREST_SCENARIO_CHAIN_TO_COORD", [Entity, Vector, Float, Boolean, Boolean, Boolean, Boolean] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskUseNearestScenarioToCoordWarp: "TASK", "TASK_USE_NEAREST_SCENARIO_TO_COORD_WARP", [Entity, Vector, Float, Int, Boolean, Boolean, Boolean, Boolean] -> Unit, mutates;
    TaskVehicleAimAtCoord: "TASK", "TASK_VEHICLE_AIM_AT_COORD", [Entity, Vector] -> Unit, mutates;
    TaskVehicleAimAtPed: "TASK", "TASK_VEHICLE_AIM_AT_PED", [Entity, Entity] -> Unit, mutates;
    // Typed from RDR2, last 2 parameters dropped.
    TaskVehicleEscort: "TASK", "TASK_VEHICLE_ESCORT", [Entity, Entity, Entity, Int, Float, Int, Float] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskVehicleGotoNavmesh: "TASK", "TASK_VEHICLE_GOTO_NAVMESH", [Entity, Entity, Vector, Float, Int, Float] -> Unit, mutates;
    TaskVehicleMission: "TASK", "TASK_VEHICLE_MISSION", [Entity, Entity, Entity, Int, Float, Int, Float, Float, Boolean] -> Unit, mutates;
    // Typed from GTA V.
    TaskVehicleMissionCoorsTarget: "TASK", "TASK_VEHICLE_MISSION_COORS_TARGET", [Entity, Entity, Vector, Int, Float, Int, Float, Float, Boolean] -> Unit, mutates;
    TaskVehicleMissionPedTarget: "TASK", "TASK_VEHICLE_MISSION_PED_TARGET", [Entity, Entity, Entity, Int, Float, Int, Float, Float, Boolean] -> Unit, mutates;
    // Typed from GTA V, layout chosen by the wrapper's reads.
    TaskVehiclePark: "TASK", "TASK_VEHICLE_PARK", [Entity, Entity, Vector, Float, Int, Float, Boolean] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskVehicleShootAtCoord: "TASK", "TASK_VEHICLE_SHOOT_AT_COORD", [Entity, Vector, Float] -> Unit, mutates;
    TaskVehicleShootAtPed: "TASK", "TASK_VEHICLE_SHOOT_AT_PED", [Entity, Entity, Float] -> Unit, mutates;
    TaskVehicleTempAction: "TASK", "TASK_VEHICLE_TEMP_ACTION", [Entity, Entity, Int, Int] -> Unit, mutates;
    TaskWalkAway: "TASK", "TASK_WALK_AWAY", [Entity, Entity] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskWanderInArea: "TASK", "TASK_WANDER_IN_AREA", [Entity, Vector, Float, Float, Float, Int] -> Unit, mutates;
    TaskWanderInVolume: "TASK", "TASK_WANDER_IN_VOLUME", [Entity, Int, Float, Float, Int] -> Unit, mutates;
    TaskWanderSwim: "TASK", "TASK_WANDER_SWIM", [Entity, Int] -> Unit, mutates;
    TerminateThread: "SCRIPT", "TERMINATE_THREAD", [Int] -> Unit, mutates;
    TestVerticalProbeAgainstAllWater: "WATER", "TEST_VERTICAL_PROBE_AGAINST_ALL_WATER", [Vector, Int] -> Int + [Float], mutates;
    TimeSincePedLastShot: "PED", "TIME_SINCE_PED_LAST_SHOT", [Entity] -> Float, mutates;
    UncuffPed: "TASK", "UNCUFF_PED", [Entity] -> Unit, mutates;
    UnlockMinimapAngle: "MAP", "UNLOCK_MINIMAP_ANGLE", [] -> Unit, mutates;
    // Typed from GTA V.
    UnlockMissionNewsStory: "AUDIO", "UNLOCK_MISSION_NEWS_STORY", [Int] -> Unit, mutates;
    UnpinInterior: "INTERIOR", "UNPIN_INTERIOR", [Int] -> Unit, mutates;
    // Typed from GTA V, layout chosen by the wrapper's reads.
    UpdateNavmeshBlockingObject: "PATH", "UPDATE_NAVMESH_BLOCKING_OBJECT", [Int, Vector, Vector, Float, Int] -> Unit, mutates;
    UpdateTaskHandsUpDuration: "TASK", "UPDATE_TASK_HANDS_UP_DURATION", [Entity, Int] -> Unit, mutates;
    UseParticleFxAsset: "GRAPHICS", "USE_PARTICLE_FX_ASSET", [Hash] -> Unit, mutates;
    // Typed from GTA V.
    VehicleWaypointPlaybackGetIsPaused: "TASK", "VEHICLE_WAYPOINT_PLAYBACK_GET_IS_PAUSED", [Entity] -> Boolean, mutates;
    VehicleWaypointPlaybackOverrideSpeed: "TASK", "VEHICLE_WAYPOINT_PLAYBACK_OVERRIDE_SPEED", [Entity, Float] -> Unit, mutates;
    VehicleWaypointPlaybackPause: "TASK", "VEHICLE_WAYPOINT_PLAYBACK_PAUSE", [Entity] -> Unit, mutates;
    VehicleWaypointPlaybackResume: "TASK", "VEHICLE_WAYPOINT_PLAYBACK_RESUME", [Entity] -> Unit, mutates;
    VehicleWaypointPlaybackUseDefaultSpeed: "TASK", "VEHICLE_WAYPOINT_PLAYBACK_USE_DEFAULT_SPEED", [Entity] -> Unit, mutates;
    // Typed from GTA V.
    WasPedKilledByStealth: "PED", "WAS_PED_KILLED_BY_STEALTH", [Entity] -> Boolean;
    // Typed from GTA V.
    WasPedKilledByTakedown: "PED", "WAS_PED_KILLED_BY_TAKEDOWN", [Entity] -> Boolean;
    // Typed from GTA V.
    WasPedKnockedOut: "PED", "WAS_PED_KNOCKED_OUT", [Entity] -> Boolean;
    WasPedSkeletonUpdated: "PED", "WAS_PED_SKELETON_UPDATED", [Entity] -> Boolean;
    WaypointPlaybackGetIsPaused: "TASK", "WAYPOINT_PLAYBACK_GET_IS_PAUSED", [Entity] -> Boolean, mutates;
    WaypointPlaybackPause: "TASK", "WAYPOINT_PLAYBACK_PAUSE", [Entity, Int, Int, Int] -> Unit, mutates;
    WaypointPlaybackResume: "TASK", "WAYPOINT_PLAYBACK_RESUME", [Entity, Boolean, Int, Int] -> Unit, mutates;
    // Typed from GTA V.
    WaypointPlaybackStopAimingOrShooting: "TASK", "WAYPOINT_PLAYBACK_STOP_AIMING_OR_SHOOTING", [Entity] -> Unit, mutates;
    WaypointPlaybackUseDefaultSpeed: "TASK", "WAYPOINT_PLAYBACK_USE_DEFAULT_SPEED", [Entity] -> Unit, mutates;
    WaypointRecordingGetNumPoints: "TASK", "WAYPOINT_RECORDING_GET_NUM_POINTS", [Hash] -> Boolean + [Int], mutates;
    WaypointRecordingGetSpeedAtPoint: "TASK", "WAYPOINT_RECORDING_GET_SPEED_AT_POINT", [Hash, Int] -> Float, mutates;
    AddBloodPoolsForPed: "GRAPHICS", "_ADD_BLOOD_POOLS_FOR_PED", [Entity] -> Unit, mutates;
    AddBoundsToAggregateVolume: "VOLUME", "_ADD_BOUNDS_TO_AGGREGATE_VOLUME", [Int, Int] -> Unit, mutates;
    AddDispatchSpawnBlockingArea: "MISC", "_ADD_DISPATCH_SPAWN_BLOCKING_AREA", [Int] -> Int, mutates;
    AddEntityToEntityMask: "GRAPHICS", "_ADD_ENTITY_TO_ENTITY_MASK", [Entity, Int] -> Unit, mutates;
    AddEntityToEntityMaskWithIntensity: "GRAPHICS", "_ADD_ENTITY_TO_ENTITY_MASK_WITH_INTENSITY", [Entity, Int, Float] -> Unit, mutates;
    AddEntityTrackingTrails: "ENTITY", "_ADD_ENTITY_TRACKING_TRAILS", [Entity] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    AddFleeTargetCoords: "TASK", "_ADD_FLEE_TARGET_COORDS", [Entity, Vector, Float] -> Unit, mutates;
    AddModelToEventMonitor: "EVENT", "_ADD_MODEL_TO_EVENT_MONITOR", [Hash, Boolean, Boolean] -> Unit, mutates;
    AddNavmeshBlockingVolume: "PATH", "_ADD_NAVMESH_BLOCKING_VOLUME", [Int, Int] -> Boolean, mutates;
    AddPedStayOutVolume: "PED", "_ADD_PED_STAY_OUT_VOLUME", [Entity, Int] -> Boolean, mutates;
    AddPropSetForVehicle: "PROPSET", "_ADD_PROP_SET_FOR_VEHICLE", [Entity, Hash] -> Unit, mutates;
    AddPropToMinimap: "MAP", "_ADD_PROP_TO_MINIMAP", [Hash, Float, Float, Float, Int] -> Unit, mutates;
    AnimpostfxGetStackhash: "GRAPHICS", "_ANIMPOSTFX_GET_STACKHASH", [Hash] -> Hash, mutates;
    AnimpostfxIsStackhashPlaying: "GRAPHICS", "_ANIMPOSTFX_IS_STACKHASH_PLAYING", [Hash] -> Boolean, mutates;
    AnimpostfxPlayTag: "GRAPHICS", "_ANIMPOSTFX_PLAY_TAG", [Hash] -> Unit, mutates;
    AnimpostfxPreloadPostfxByStackhash: "GRAPHICS", "_ANIMPOSTFX_PRELOAD_POSTFX_BY_STACKHASH", [Hash] -> Unit, mutates;
    AnimpostfxSetPotency: "GRAPHICS", "_ANIMPOSTFX_SET_POTENCY", [Hash, Int, Float] -> Unit, mutates;
    AnimpostfxSetStrength: "GRAPHICS", "_ANIMPOSTFX_SET_STRENGTH", [Hash, Float] -> Unit, mutates;
    AnimpostfxStopStackhashPostfx: "GRAPHICS", "_ANIMPOSTFX_STOP_STACKHASH_POSTFX", [Hash] -> Unit, mutates;
    AnimpostfxStopTag: "GRAPHICS", "_ANIMPOSTFX_STOP_TAG", [Hash] -> Unit, mutates;
    AreAllAmbientPedReservationsReady: "PED", "_ARE_ALL_AMBIENT_PED_RESERVATIONS_READY", [] -> Boolean;
    AttachVolumeToEntity: "PED", "_ATTACH_VOLUME_TO_ENTITY", [Int, Entity, Vector, Vector, Int, Boolean] -> Unit, mutates;
    BlipAddForStyle: "MAP", "_BLIP_ADD_FOR_STYLE", [Hash] -> Int, mutates;
    BlipAddStyle: "MAP", "_BLIP_ADD_STYLE", [Int, Hash] -> Boolean, mutates;
    BlipSetStyle: "MAP", "_BLIP_SET_STYLE", [Int, Hash] -> Boolean, mutates;
    BlockPickupObjectLight: "GRAPHICS", "_BLOCK_PICKUP_OBJECT_LIGHT", [Entity, Boolean] -> Unit, mutates;
    // Typed from RDR2, last 1 parameter dropped.
    CanPedHearTargetPed: "PED", "_CAN_PED_HEAR_TARGET_PED", [Entity, Entity] -> Boolean;
    ChangePedStamina: "PED", "_CHANGE_PED_STAMINA", [Entity, Float] -> Boolean, mutates;
    ClearAllSeatPreferenceSlots: "AITRANSPORT", "_CLEAR_ALL_SEAT_PREFERENCE_SLOTS", [Entity] -> Unit, mutates;
    ClearBlip: "MAP", "_CLEAR_BLIP", [Int] -> Boolean, mutates;
    ClearConversationHistoryForScriptedConversation: "AUDIO", "_CLEAR_CONVERSATION_HISTORY_FOR_SCRIPTED_CONVERSATION", [Hash] -> Unit, mutates;
    ClearItemset: "ITEMSETS", "_CLEAR_ITEMSET", [Int] -> Unit, mutates;
    ClearPausemapCoords: "MAP", "_CLEAR_PAUSEMAP_COORDS", [] -> Unit, mutates;
    ClearPedCombatStyle: "PED", "_CLEAR_PED_COMBAT_STYLE", [Entity, Int] -> Unit, mutates;
    ClearPedCombatStyleMod: "PED", "_CLEAR_PED_COMBAT_STYLE_MOD", [Entity, Hash] -> Unit, mutates;
    ClearPedDesiredLocoMotionType: "PED", "_CLEAR_PED_DESIRED_LOCO_MOTION_TYPE", [Entity] -> Unit, mutates;
    ClearPedLastWeaponDamage: "WEAPON", "_CLEAR_PED_LAST_WEAPON_DAMAGE", [Entity] -> Unit, mutates;
    ClearVehicleTasks: "TASK", "_CLEAR_VEHICLE_TASKS", [Entity] -> Unit, mutates;
    ClearVehicleTasksSecondary: "TASK", "_CLEAR_VEHICLE_TASKS_SECONDARY", [Entity] -> Unit, mutates;
    ClearVolumeArea: "MISC", "_CLEAR_VOLUME_AREA", [Int, Int] -> Unit, mutates;
    CollectableCategoryGetNumCollectables: "COLLECTABLE", "_COLLECTABLE_CATEGORY_GET_NUM_COLLECTABLES", [Hash, Hash] -> Int, mutates;
    CollectableCategoryGetNumFound: "COLLECTABLE", "_COLLECTABLE_CATEGORY_GET_NUM_FOUND", [Hash, Hash] -> Int, mutates;
    CollectableCategoryGetNumTurnedIn: "COLLECTABLE", "_COLLECTABLE_CATEGORY_GET_NUM_TURNED_IN", [Hash, Hash] -> Int, mutates;
    CollectableGetCategory: "COLLECTABLE", "_COLLECTABLE_GET_CATEGORY", [Hash] -> Hash, mutates;
    CollectableGetNumFound: "COLLECTABLE", "_COLLECTABLE_GET_NUM_FOUND", [Hash] -> Int, mutates;
    CollectableGetNumTurnedIn: "COLLECTABLE", "_COLLECTABLE_GET_NUM_TURNED_IN", [Hash] -> Int, mutates;
    CollectableGetSubcategory: "COLLECTABLE", "_COLLECTABLE_GET_SUBCATEGORY", [Hash] -> Hash, mutates;
    CollectableIncrementNumFound: "COLLECTABLE", "_COLLECTABLE_INCREMENT_NUM_FOUND", [Hash, Int] -> Unit, mutates;
    ComputePedMoveBlendRatioForMaxSpeed: "PED", "_COMPUTE_PED_MOVE_BLEND_RATIO_FOR_MAX_SPEED", [Entity, Float] -> Float, mutates;
    CreateVolumeByHash: "VOLUME", "_CREATE_VOLUME_BY_HASH", [Hash, Vector, Vector, Vector] -> Int, mutates;
    CuffPed: "TASK", "_CUFF_PED", [Entity] -> Unit, mutates;
    DamageObjectFragmentByIndex: "OBJECT", "_DAMAGE_OBJECT_FRAGMENT_BY_INDEX", [Entity, Int] -> Unit, mutates;
    DatabindingAddDataBoolByHash: "DATABINDING", "_DATABINDING_ADD_DATA_BOOL_BY_HASH", [Int, Hash, Boolean] -> Int, mutates;
    DatabindingAddDataContainerByHash: "DATABINDING", "_DATABINDING_ADD_DATA_CONTAINER_BY_HASH", [Int, Hash] -> Int, mutates;
    DatabindingAddDataIntByHash: "DATABINDING", "_DATABINDING_ADD_DATA_INT_BY_HASH", [Int, Hash, Int] -> Int, mutates;
    DatabindingReadDataBool: "DATABINDING", "_DATABINDING_READ_DATA_BOOL", [Int] -> Int, mutates;
    DatabindingRemoveDataEntry: "DATABINDING", "_DATABINDING_REMOVE_DATA_ENTRY", [Hash] -> Unit, mutates;
    DatabindingWriteDataBool: "DATABINDING", "_DATABINDING_WRITE_DATA_BOOL", [Int, Boolean] -> Unit, mutates;
    DatabindingWriteDataFloat: "DATABINDING", "_DATABINDING_WRITE_DATA_FLOAT", [Int, Float] -> Unit, mutates;
    DatabindingWriteDataInt: "DATABINDING", "_DATABINDING_WRITE_DATA_INT", [Int, Int] -> Unit, mutates;
    DecorRegisterNetworked: "DECORATOR", "_DECOR_REGISTER_NETWORKED", [Hash, Int, Boolean] -> Unit, mutates;
    DeleteCarriable: "ENTITY", "_DELETE_CARRIABLE", [Entity] -> Unit, mutates;
    DeletePerschar: "PERSCHAR", "_DELETE_PERSCHAR", [Entity] -> Unit, mutates;
    DeleteScenarioPoint: "TASK", "_DELETE_SCENARIO_POINT", [Int] -> Unit, mutates;
    DetachVolumeFromEntity: "PED", "_DETACH_VOLUME_FROM_ENTITY", [Int, Entity] -> Unit, mutates;
    DisablePlayerInteractiveFocusPreset: "PLAYER", "_DISABLE_PLAYER_INTERACTIVE_FOCUS_PRESET", [Int, Hash] -> Unit, mutates;
    DoesItemHaveValidBase: "MISC", "_DOES_ITEM_HAVE_VALID_BASE", [Int] -> Boolean;
    DoesScenarioGroupExistHash: "TASK", "_DOES_SCENARIO_GROUP_EXIST_HASH", [Hash] -> Boolean;
    DoesThreadOwnThisEntity: "ENTITY", "_DOES_THREAD_OWN_THIS_ENTITY", [Entity] -> Boolean;
    DoorSystemCheckActionFlag: "OBJECT", "_DOOR_SYSTEM_CHECK_ACTION_FLAG", [Hash, Int] -> Boolean, mutates;
    DoorSystemClearForcedOpenPlayer: "OBJECT", "_DOOR_SYSTEM_CLEAR_FORCED_OPEN_PLAYER", [Hash] -> Unit, mutates;
    EventFlushAllEventTrackers: "EVENT", "_EVENT_FLUSH_ALL_EVENT_TRACKERS", [Entity] -> Unit, mutates;
    EventGetSourceEntityFromEvent: "EVENT", "_EVENT_GET_SOURCE_ENTITY_FROM_EVENT", [Entity, Hash, Int, Int] -> Entity, mutates;
    EventGetTimeSinceEvent: "EVENT", "_EVENT_GET_TIME_SINCE_EVENT", [Entity, Hash, Int, Int] -> Int, mutates;
    FindEntityLootingPed: "ENTITY", "_FIND_ENTITY_LOOTING_PED", [Entity] -> Entity, mutates;
    ForcePedDeath: "PED", "_FORCE_PED_DEATH", [Entity, Entity, Hash] -> Unit, mutates;
    GetAccuracyAgainstLocalPlayerModifier: "PED", "_GET_ACCURACY_AGAINST_LOCAL_PLAYER_MODIFIER", [Entity] -> Float;
    GetAmmoRecommendedTypeForWeapon: "WEAPON", "_GET_AMMO_RECOMMENDED_TYPE_FOR_WEAPON", [Hash] -> Hash;
    GetBestPedWeaponInGroup: "WEAPON", "_GET_BEST_PED_WEAPON_IN_GROUP", [Entity, Hash, Boolean, Boolean] -> Hash;
    GetBlockingOfNonTemporaryEvents: "PED", "_GET_BLOCKING_OF_NON_TEMPORARY_EVENTS", [Entity] -> Boolean;
    GetCarrierAsHuman: "PED", "_GET_CARRIER_AS_HUMAN", [Entity] -> Entity;
    GetCarrierAsPed: "PED", "_GET_CARRIER_AS_PED", [Entity] -> Entity;
    GetCollisionIntensity: "ENTITY", "_GET_COLLISION_INTENSITY", [Entity] -> Float;
    GetColorFromName: "HUD", "_GET_COLOR_FROM_NAME", [Hash] -> Unit + [Int, Int, Int, Int];
    GetConstructedDiscoveredCharacterName: "PLAYER", "_GET_CONSTRUCTED_DISCOVERED_CHARACTER_NAME", [Hash, Boolean, Boolean] -> Hash;
    GetCurrentNumberOfLocalPhotos: "GRAPHICS", "_GET_CURRENT_NUMBER_OF_LOCAL_PHOTOS", [] -> Int;
    GetCurrentPedWeaponAmmoType: "WEAPON", "_GET_CURRENT_PED_WEAPON_AMMO_TYPE", [Entity, Entity] -> Hash;
    GetDefaultUnarmedWeaponHash: "WEAPON", "_GET_DEFAULT_UNARMED_WEAPON_HASH", [Entity] -> Hash;
    GetEntitiesInVolume: "ENTITY", "_GET_ENTITIES_IN_VOLUME", [Int, Int, Int] -> Int;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    GetEntitiesNearPoint: "ENTITY", "_GET_ENTITIES_NEAR_POINT", [Vector, Float, Int, Int] -> Int;
    GetEntityAnimCurrentTime: "ENTITY", "_GET_ENTITY_ANIM_CURRENT_TIME", [Entity, Hash, Hash] -> Float;
    GetEntityCanBeDamaged: "ENTITY", "_GET_ENTITY_CAN_BE_DAMAGED", [Entity] -> Boolean;
    GetEntityCarryingFlag: "ENTITY", "_GET_ENTITY_CARRYING_FLAG", [Entity, Int] -> Boolean;
    GetEntityForwardVectorYx: "ENTITY", "_GET_ENTITY_FORWARD_VECTOR_YX", [Entity] -> Vector;
    GetEntityFromItem: "MISC", "_GET_ENTITY_FROM_ITEM", [Int] -> Entity;
    GetEntityWorldPositionOfDimensions: "ENTITY", "_GET_ENTITY_WORLD_POSITION_OF_DIMENSIONS", [Entity] -> Unit + [Vector, Vector];
    GetFirstEntityPedIsCarrying: "PED", "_GET_FIRST_ENTITY_PED_IS_CARRYING", [Entity] -> Entity;
    GetForcedWeather: "MISC", "_GET_FORCED_WEATHER", [] -> Unit + [Hash, Hash];
    GetGameTimerNonScaledClipped: "MISC", "_GET_GAME_TIMER_NON_SCALED_CLIPPED", [] -> Int;
    GetHashOfThread: "SCRIPT", "_GET_HASH_OF_THREAD", [Int] -> Hash;
    GetHasPlayerDiscoveredCharacterNameSp: "PLAYER", "_GET_HAS_PLAYER_DISCOVERED_CHARACTER_NAME_SP", [Int, Int, Hash] -> Boolean;
    GetHeadingOfEntityBone: "ENTITY", "_GET_HEADING_OF_ENTITY_BONE", [Entity, Int, Int, Int] -> Vector;
    GetHoldToReelSettingEnabled: "TASK", "_GET_HOLD_TO_REEL_SETTING_ENABLED", [] -> Boolean;
    GetIsBird: "ENTITY", "_GET_IS_BIRD", [Entity] -> Boolean;
    GetIsPedInDisputeWithPed: "PED", "_GET_IS_PED_IN_DISPUTE_WITH_PED", [Entity, Entity] -> Boolean;
    GetItemInteractionEntityFromPed: "TASK", "_GET_ITEM_INTERACTION_ENTITY_FROM_PED", [Entity, Hash] -> Entity;
    GetItemType: "MISC", "_GET_ITEM_TYPE", [Int] -> Int;
    GetLastPlayedSpeechForPed: "AUDIO", "_GET_LAST_PLAYED_SPEECH_FOR_PED", [Entity] -> Hash;
    GetNumberOfBulletsImpactedEntity: "MISC", "_GET_NUMBER_OF_BULLETS_IMPACTED_ENTITY", [Entity, Boolean, Boolean] -> Int;
    GetNumCarsFromTrainConfig: "VEHICLE", "_GET_NUM_CARS_FROM_TRAIN_CONFIG", [Hash] -> Int;
    GetNumFreeSlotsInPedPool: "PED", "_GET_NUM_FREE_SLOTS_IN_PED_POOL", [] -> Int;
    GetNumReservedAmbientPedsDesired: "PED", "_GET_NUM_RESERVED_AMBIENT_PEDS_DESIRED", [] -> Int;
    GetNumReservedAmbientPedsReady: "PED", "_GET_NUM_RESERVED_AMBIENT_PEDS_READY", [] -> Int;
    GetObjectFromIndexedItem: "MISC", "_GET_OBJECT_FROM_INDEXED_ITEM", [Int] -> Entity;
    GetOptimalCarryConfig: "ENTITY", "_GET_OPTIMAL_CARRY_CONFIG", [Entity, Int] -> Hash;
    GetPedBlackboardBool: "PED", "_GET_PED_BLACKBOARD_BOOL", [Entity, Hash] -> Boolean;
    GetPedBlackboardFloat: "PED", "_GET_PED_BLACKBOARD_FLOAT", [Entity, Hash] -> Float;
    GetPedBlackboardHash: "PED", "_GET_PED_BLACKBOARD_HASH", [Entity, Hash] -> Hash;
    GetPedBrawlingStyle: "PED", "_GET_PED_BRAWLING_STYLE", [Entity] -> Hash;
    GetPedCombatAttribute: "PED", "_GET_PED_COMBAT_ATTRIBUTE", [Entity, Int] -> Boolean;
    GetPedCurrentHeldWeapon: "WEAPON", "_GET_PED_CURRENT_HELD_WEAPON", [Entity] -> Hash;
    GetPedDamageCleanliness: "PED", "_GET_PED_DAMAGE_CLEANLINESS", [Entity] -> Int;
    GetPedDefensiveVolume: "PED", "_GET_PED_DEFENSIVE_VOLUME", [Entity, Int] -> Int;
    GetPedFromIndexedItem: "MISC", "_GET_PED_FROM_INDEXED_ITEM", [Int] -> Entity;
    GetPedGrappler: "PED", "_GET_PED_GRAPPLER", [Entity] -> Entity;
    GetPedGrappleStyle: "PED", "_GET_PED_GRAPPLE_STYLE", [Entity] -> Hash;
    GetPedHasInteractedWithPlayer: "PED", "_GET_PED_HAS_INTERACTED_WITH_PLAYER", [Entity, Int, Int, Int] -> Boolean;
    GetPedHasSimplePlayerMemoryChanged: "PED", "_GET_PED_HAS_SIMPLE_PLAYER_MEMORY_CHANGED", [Entity, Int, Int] -> Boolean;
    GetPedHeight: "PED", "_GET_PED_HEIGHT", [Entity] -> Float;
    GetPedInteractionPersonality: "PED", "_GET_PED_INTERACTION_PERSONALITY", [Entity] -> Hash;
    GetPedInTransportSeat: "AITRANSPORT", "_GET_PED_IN_TRANSPORT_SEAT", [Entity, Int] -> Entity;
    GetPedLastDroppedHat: "PED", "_GET_PED_LAST_DROPPED_HAT", [Entity] -> Entity;
    GetPedRegisterProp: "PED", "_GET_PED_REGISTER_PROP", [Entity, Hash, Boolean] -> Entity;
    GetPedSeeingRange: "PED", "_GET_PED_SEEING_RANGE", [Entity] -> Float;
    GetPerscharModelName: "PERSCHAR", "_GET_PERSCHAR_MODEL_NAME", [Hash] -> Hash;
    GetPinnedMapEntity: "ENTITY", "_GET_PINNED_MAP_ENTITY", [Int] -> Entity;
    GetScenarioPointTypePedIsUsing: "TASK", "_GET_SCENARIO_POINT_TYPE_PED_IS_USING", [Entity] -> Int;
    GetScriptTaskActionTime: "TASK", "_GET_SCRIPT_TASK_ACTION_TIME", [Entity, Hash] -> Float;
    GetSecondsSinceBaseYear: "CLOCK", "_GET_SECONDS_SINCE_BASE_YEAR", [] -> Int;
    GetStaminaDepletionMultiplier: "PED", "_GET_STAMINA_DEPLETION_MULTIPLIER", [Entity] -> Float;
    GetStaminaRechargeMultiplier: "PED", "_GET_STAMINA_RECHARGE_MULTIPLIER", [Entity] -> Float;
    GetStatusOfSavegameOperation: "MISC", "_GET_STATUS_OF_SAVEGAME_OPERATION", [Int] -> Int;
    GetTaskCombatReadyToShoot: "TASK", "_GET_TASK_COMBAT_READY_TO_SHOOT", [Entity] -> Boolean;
    GetTotalPedDamageFromAi: "PED", "_GET_TOTAL_PED_DAMAGE_FROM_AI", [Entity] -> Float;
    GetTrainCar: "VEHICLE", "_GET_TRAIN_CAR", [Entity] -> Entity;
    GetTrainCarriageTrailerNumber: "VEHICLE", "_GET_TRAIN_CARRIAGE_TRAILER_NUMBER", [Entity] -> Int;
    GetTrainModelFromTrainConfigByCarIndex: "VEHICLE", "_GET_TRAIN_MODEL_FROM_TRAIN_CONFIG_BY_CAR_INDEX", [Hash, Int] -> Hash;
    GetVehicleFromIndexedItem: "MISC", "_GET_VEHICLE_FROM_INDEXED_ITEM", [Int] -> Entity;
    GetVolumeBounds: "VOLUME", "_GET_VOLUME_BOUNDS", [Int] -> Unit + [Vector, Vector];
    // Typed from RDR2, last 1 parameter dropped.
    GetWeaponObjectFromPed: "WEAPON", "_GET_WEAPON_OBJECT_FROM_PED", [Entity] -> Entity;
    HasPedBeenShovedRecently: "PED", "_HAS_PED_BEEN_SHOVED_RECENTLY", [Entity, Int] -> Boolean;
    HasPedEmotionalPresetLoaded: "PED", "_HAS_PED_EMOTIONAL_PRESET_LOADED", [Entity, Hash] -> Boolean;
    HasPedShotRecently: "PED", "_HAS_PED_SHOT_RECENTLY", [Entity, Float] -> Boolean;
    HasPropSetLoaded2: "PROPSET", "_HAS_PROP_SET_LOADED_2", [Hash] -> Boolean;
    HasTrainLoaded: "VEHICLE", "_HAS_TRAIN_LOADED", [Entity] -> Boolean;
    InventoryGetInventoryIdFromPed: "INVENTORY", "_INVENTORY_GET_INVENTORY_ID_FROM_PED", [Entity] -> Int, mutates;
    InventoryGetInventoryItemCountWithItemid: "INVENTORY", "_INVENTORY_GET_INVENTORY_ITEM_COUNT_WITH_ITEMID", [Int, Hash, Boolean] -> Int, mutates;
    InventoryReleaseItemCollection: "INVENTORY", "_INVENTORY_RELEASE_ITEM_COLLECTION", [Int] -> Boolean, mutates;
    InverseKinematicsIsActive: "IK", "_INVERSE_KINEMATICS_IS_ACTIVE", [Entity, Int] -> Boolean, mutates;
    IsAnimalSkinned: "PED", "_IS_ANIMAL_SKINNED", [Entity] -> Boolean;
    IsAnyConversationPlaying: "AUDIO", "_IS_ANY_CONVERSATION_PLAYING", [Boolean] -> Boolean;
    IsBlipAttachedToAnyEntity: "MAP", "_IS_BLIP_ATTACHED_TO_ANY_ENTITY", [Int] -> Boolean;
    IsCamDataDictLoaded: "CAMERA", "_IS_CAM_DATA_DICT_LOADED", [Hash] -> Boolean;
    IsEntityBeingDamagedByFire: "FIRE", "_IS_ENTITY_BEING_DAMAGED_BY_FIRE", [Entity] -> Boolean;
    IsEntityConsumedByFire: "FIRE", "_IS_ENTITY_CONSUMED_BY_FIRE", [Entity] -> Boolean;
    IsEntityFrozen: "ENTITY", "_IS_ENTITY_FROZEN", [Entity] -> Boolean;
    IsEntityFullyLooted: "ENTITY", "_IS_ENTITY_FULLY_LOOTED", [Entity] -> Boolean;
    IsEntityOnTrainTrack: "ENTITY", "_IS_ENTITY_ON_TRAIN_TRACK", [Entity] -> Boolean;
    IsExplosionInVolume: "FIRE", "_IS_EXPLOSION_IN_VOLUME", [Int, Int] -> Boolean;
    IsInteriorEntitySetValid: "INTERIOR", "_IS_INTERIOR_ENTITY_SET_VALID", [Int, Hash] -> Boolean;
    IsModelAnObject: "STREAMING", "_IS_MODEL_AN_OBJECT", [Hash] -> Boolean;
    IsPedArrestingAnyPed: "TASK", "_IS_PED_ARRESTING_ANY_PED", [Entity] -> Boolean;
    IsPedClimbingLadder: "PED", "_IS_PED_CLIMBING_LADDER", [Entity] -> Boolean;
    IsPedCowering: "PED", "_IS_PED_COWERING", [Entity] -> Boolean;
    IsPedCurrentWeaponHolstered: "WEAPON", "_IS_PED_CURRENT_WEAPON_HOLSTERED", [Entity] -> Boolean;
    IsPedDrunk: "PED", "_IS_PED_DRUNK", [Entity] -> Boolean;
    IsPedIntimidated: "PED", "_IS_PED_INTIMIDATED", [Entity] -> Boolean;
    IsPedInvestigating: "PED", "_IS_PED_INVESTIGATING", [Entity] -> Boolean;
    IsPedInAnyConversation: "AUDIO", "_IS_PED_IN_ANY_CONVERSATION", [Entity, Boolean] -> Boolean;
    IsPedInNavigableWater: "PED", "_IS_PED_IN_NAVIGABLE_WATER", [Entity] -> Boolean;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    IsPedInPoint: "PED", "_IS_PED_IN_POINT", [Entity, Vector, Float, Boolean] -> Boolean;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    IsPedLookingAtCoord: "TASK", "_IS_PED_LOOKING_AT_COORD", [Entity, Vector, Float] -> Boolean;
    IsPedOnTransportEntity: "AITRANSPORT", "_IS_PED_ON_TRANSPORT_ENTITY", [Entity, Entity] -> Boolean;
    IsPedUsingActionMode2: "PED", "_IS_PED_USING_ACTION_MODE_2", [Entity] -> Boolean;
    IsPedVisibilityTracked: "PED", "_IS_PED_VISIBILITY_TRACKED", [Entity] -> Boolean;
    IsPersistentCharacterDead: "PERSCHAR", "_IS_PERSISTENT_CHARACTER_DEAD", [Entity] -> Boolean;
    IsPlayerFreeFocusing: "PLAYER", "_IS_PLAYER_FREE_FOCUSING", [Int] -> Boolean;
    IsScenarioBlockingAreaValid: "PED", "_IS_SCENARIO_BLOCKING_AREA_VALID", [Int] -> Boolean;
    IsScriptedConversationCreated: "AUDIO", "_IS_SCRIPTED_CONVERSATION_CREATED", [Hash] -> Boolean;
    IsScriptedConversionOngoing: "AUDIO", "_IS_SCRIPTED_CONVERSION_ONGOING", [Hash] -> Boolean;
    IsTextureInDict: "GRAPHICS", "_IS_TEXTURE_IN_DICT", [Hash, Hash] -> Boolean;
    IsTrackedEntityVisible: "ENTITY", "_IS_TRACKED_ENTITY_VISIBLE", [Entity] -> Boolean;
    IsTransportSeatOccupied: "AITRANSPORT", "_IS_TRANSPORT_SEAT_OCCUPIED", [Entity, Int] -> Boolean;
    IsVehicleBroughtToHalt: "VEHICLE", "_IS_VEHICLE_BROUGHT_TO_HALT", [Entity] -> Boolean;
    IsVehicleDoorBroken: "VEHICLE", "_IS_VEHICLE_DOOR_BROKEN", [Entity, Int] -> Boolean;
    IsVolumeLockRequestValid2: "VOLUME", "_IS_VOLUME_LOCK_REQUEST_VALID_2", [Int] -> Boolean;
    IsWeaponBinoculars: "WEAPON", "_IS_WEAPON_BINOCULARS", [Hash] -> Boolean;
    IsWeaponKit: "WEAPON", "_IS_WEAPON_KIT", [Hash] -> Boolean;
    IsWeaponKit2: "WEAPON", "_IS_WEAPON_KIT_2", [Hash] -> Boolean;
    IsWeaponKnife: "WEAPON", "_IS_WEAPON_KNIFE", [Hash] -> Boolean;
    IsWeaponOneHanded: "WEAPON", "_IS_WEAPON_ONE_HANDED", [Hash] -> Boolean;
    IsWeaponSilent: "WEAPON", "_IS_WEAPON_SILENT", [Hash] -> Boolean;
    IsWeaponSniper: "WEAPON", "_IS_WEAPON_SNIPER", [Hash] -> Boolean;
    IsWeaponThrowable: "WEAPON", "_IS_WEAPON_THROWABLE", [Hash] -> Boolean;
    IsWeaponTwoHanded: "WEAPON", "_IS_WEAPON_TWO_HANDED", [Hash] -> Boolean;
    ItemdatabaseDoesItemHaveTag: "ITEMDATABASE", "_ITEMDATABASE_DOES_ITEM_HAVE_TAG", [Hash, Hash, Hash] -> Boolean, mutates;
    ItemdatabaseIsBundleValid: "ITEMDATABASE", "_ITEMDATABASE_IS_BUNDLE_VALID", [Hash, Int] -> Boolean, mutates;
    ItemdatabaseIsKeyValid: "ITEMDATABASE", "_ITEMDATABASE_IS_KEY_VALID", [Hash, Int] -> Boolean, mutates;
    ItemdatabaseReleaseItemCollection: "ITEMDATABASE", "_ITEMDATABASE_RELEASE_ITEM_COLLECTION", [Int] -> Boolean, mutates;
    LoadCameraDataDict: "CAMERA", "_LOAD_CAMERA_DATA_DICT", [Hash] -> Unit, mutates;
    MakePedReload: "WEAPON", "_MAKE_PED_RELOAD", [Entity] -> Int, mutates;
    ModifyPlayerUiPrompt: "PLAYER", "_MODIFY_PLAYER_UI_PROMPT", [Int, Int, Int, Boolean] -> Unit, mutates;
    ModifyPlayerUiPromptForPed: "PLAYER", "_MODIFY_PLAYER_UI_PROMPT_FOR_PED", [Int, Entity, Int, Int, Boolean] -> Unit, mutates;
    ModifyVolumeLockLocation: "VOLUME", "_MODIFY_VOLUME_LOCK_LOCATION", [Int, Vector] -> Unit, mutates;
    NavmeshClearRequestedPath: "PATH", "_NAVMESH_CLEAR_REQUESTED_PATH", [Int] -> Boolean, mutates;
    NavmeshRequestedPathNumWaypoints: "PATH", "_NAVMESH_REQUESTED_PATH_NUM_WAYPOINTS", [Int] -> Int, mutates;
    NavmeshRequestedPathQueryStatus: "PATH", "_NAVMESH_REQUESTED_PATH_QUERY_STATUS", [Int] -> Int, mutates;
    NavmeshRequestedPathWaypointsFound: "PATH", "_NAVMESH_REQUESTED_PATH_WAYPOINTS_FOUND", [Int] -> Boolean, mutates;
    NavmeshRequestedPathWaypointsTerrain: "PATH", "_NAVMESH_REQUESTED_PATH_WAYPOINTS_TERRAIN", [Int] -> Int, mutates;
    NavmeshRequestedPathWaypointByIndex: "PATH", "_NAVMESH_REQUESTED_PATH_WAYPOINT_BY_INDEX", [Int, Int] -> Vector, mutates;
    NetworkSpawnConfigSetLevelWaterDepth: "NETWORK", "_NETWORK_SPAWN_CONFIG_SET_LEVEL_WATER_DEPTH", [Int] -> Unit, mutates;
    NumPixelsVisibleAtTrackedPoint: "GRAPHICS", "_NUM_PIXELS_VISIBLE_AT_TRACKED_POINT", [Int] -> Int, mutates;
    ParseddataGetNumChildren: "DATAFILE", "_PARSEDDATA_GET_NUM_CHILDREN", [Int, Int] -> Int, mutates;
    ParseddataLoadFileHash: "DATAFILE", "_PARSEDDATA_LOAD_FILE_HASH", [Hash] -> Int, mutates;
    ParseddataUnloadFile: "DATAFILE", "_PARSEDDATA_UNLOAD_FILE", [Int] -> Unit, mutates;
    PedApplySpeechRelationship: "PED", "_PED_APPLY_SPEECH_RELATIONSHIP", [Entity, Hash] -> Boolean, mutates;
    PedClearLocoMotion: "PED", "_PED_CLEAR_LOCO_MOTION", [Entity] -> Unit, mutates;
    PedIsInScenarioBase: "TASK", "_PED_IS_IN_SCENARIO_BASE", [Entity] -> Boolean, mutates;
    PedRemoveSpeechRelationship: "PED", "_PED_REMOVE_SPEECH_RELATIONSHIP", [Entity, Hash] -> Unit, mutates;
    PedSetSimplePlayerMemory: "PED", "_PED_SET_SIMPLE_PLAYER_MEMORY", [Entity, Int] -> Unit, mutates;
    PedWasKilledByHeadshot: "PED", "_PED_WAS_KILLED_BY_HEADSHOT", [Entity] -> Boolean, mutates;
    PinMapEntity: "ENTITY", "_PIN_MAP_ENTITY", [Entity] -> Int, mutates;
    PlaySoundFromScriptedPedAmbientSpeech: "AUDIO", "_PLAY_SOUND_FROM_SCRIPTED_PED_AMBIENT_SPEECH", [Int] -> Int, mutates;
    QueueSavegameOperation: "MISC", "_QUEUE_SAVEGAME_OPERATION", [Int] -> Boolean, mutates;
    RemoveAmbientAvoidanceRestriction: "POPULATION", "_REMOVE_AMBIENT_AVOIDANCE_RESTRICTION", [Int] -> Unit, mutates;
    RemoveEntityFromEntityMask: "GRAPHICS", "_REMOVE_ENTITY_FROM_ENTITY_MASK", [Entity] -> Unit, mutates;
    RemoveMotionTypeAsset: "PED", "_REMOVE_MOTION_TYPE_ASSET", [Hash, Entity] -> Unit, mutates;
    RemoveNavmeshBlockingVolume: "PATH", "_REMOVE_NAVMESH_BLOCKING_VOLUME", [Int] -> Unit, mutates;
    RemovePedBlackboardBool: "PED", "_REMOVE_PED_BLACKBOARD_BOOL", [Entity, Hash] -> Unit, mutates;
    RemovePedBlackboardFloat: "PED", "_REMOVE_PED_BLACKBOARD_FLOAT", [Entity, Hash] -> Unit, mutates;
    RemovePedBlackboardHash: "PED", "_REMOVE_PED_BLACKBOARD_HASH", [Entity, Hash] -> Unit, mutates;
    RemovePedBlackboardInt: "PED", "_REMOVE_PED_BLACKBOARD_INT", [Entity, Hash] -> Unit, mutates;
    RemovePedEmotionalPreset: "PED", "_REMOVE_PED_EMOTIONAL_PRESET", [Entity, Hash] -> Unit, mutates;
    RemovePedFromMount: "PED", "_REMOVE_PED_FROM_MOUNT", [Entity, Boolean, Boolean] -> Unit, mutates;
    RemovePedStayOutVolume: "PED", "_REMOVE_PED_STAY_OUT_VOLUME", [Entity, Int] -> Boolean, mutates;
    RemovePropFromMinimap: "MAP", "_REMOVE_PROP_FROM_MINIMAP", [Hash] -> Unit, mutates;
    RemoveScenarioAsset: "STREAMING", "_REMOVE_SCENARIO_ASSET", [Hash] -> Int, mutates;
    RemoveTarget: "PED", "_REMOVE_TARGET", [Entity, Entity] -> Unit, mutates;
    RequestEntityVisibilityTracking: "ENTITY", "_REQUEST_ENTITY_VISIBILITY_TRACKING", [Entity] -> Unit, mutates;
    RequestMotionTypeAsset: "PED", "_REQUEST_MOTION_TYPE_ASSET", [Hash, Entity] -> Unit, mutates;
    RequestPedEmotionalPreset: "PED", "_REQUEST_PED_EMOTIONAL_PRESET", [Entity, Hash] -> Unit, mutates;
    RequestPropSet2: "PROPSET", "_REQUEST_PROP_SET_2", [Hash] -> Boolean, mutates;
    RequestThreadExit: "SCRIPT", "_REQUEST_THREAD_EXIT", [Int] -> Unit, mutates;
    ReserveAmbientPeds: "PED", "_RESERVE_AMBIENT_PEDS", [Int] -> Unit, mutates;
    ReserveAmbientPedsTotal: "PED", "_RESERVE_AMBIENT_PEDS_TOTAL", [Int] -> Unit, mutates;
    ResetPerscharSchedule: "PERSCHAR", "_RESET_PERSCHAR_SCHEDULE", [Hash] -> Unit, mutates;
    RetaskPersistentCharacter: "PERSCHAR", "_RETASK_PERSISTENT_CHARACTER", [Entity] -> Unit, mutates;
    RevivePerschar: "PERSCHAR", "_REVIVE_PERSCHAR", [Entity] -> Boolean, mutates;
    SetAmmoTypeForPedWeapon: "WEAPON", "_SET_AMMO_TYPE_FOR_PED_WEAPON", [Entity, Hash, Hash] -> Unit, mutates;
    SetAnimalIsWild: "FLOCK", "_SET_ANIMAL_IS_WILD", [Entity, Boolean] -> Unit, mutates;
    SetCamFocusDistance: "CAMERA", "_SET_CAM_FOCUS_DISTANCE", [Int, Float] -> Unit, mutates;
    SetCarriablePickupLight: "ENTITY", "_SET_CARRIABLE_PICKUP_LIGHT", [Entity, Boolean] -> Unit, mutates;
    SetCurrentDefenseAgainstPlayersModifier: "PED", "_SET_CURRENT_DEFENSE_AGAINST_PLAYERS_MODIFIER", [Entity, Float] -> Unit, mutates;
    SetEntityCarryingFlag: "ENTITY", "_SET_ENTITY_CARRYING_FLAG", [Entity, Int, Boolean] -> Unit, mutates;
    SetEntityDisableFire: "ENTITY", "_SET_ENTITY_DISABLE_FIRE", [Entity, Boolean] -> Unit, mutates;
    SetEntityFadeIn: "ENTITY", "_SET_ENTITY_FADE_IN", [Entity] -> Unit, mutates;
    SetEntityFullyLooted: "ENTITY", "_SET_ENTITY_FULLY_LOOTED", [Entity, Boolean] -> Unit, mutates;
    SetEntityLockonPointOffset: "ENTITY", "_SET_ENTITY_LOCKON_POINT_OFFSET", [Entity, Vector] -> Unit, mutates;
    SetEntityRotationParallelToLine: "ENTITY", "_SET_ENTITY_ROTATION_PARALLEL_TO_LINE", [Entity, Vector, Vector, Int] -> Unit, mutates;
    SetEntityThreatTier: "ENTITY", "_SET_ENTITY_THREAT_TIER", [Entity, Int, Boolean] -> Unit, mutates;
    SetEventTrackerForPed: "EVENT", "_SET_EVENT_TRACKER_FOR_PED", [Entity, Hash, Int] -> Unit, mutates;
    SetItemInteractionState: "TASK", "_SET_ITEM_INTERACTION_STATE", [Entity, Hash, Float] -> Unit, mutates;
    SetLightsColorForEntity: "GRAPHICS", "_SET_LIGHTS_COLOR_FOR_ENTITY", [Entity, Int, Int, Int] -> Unit, mutates;
    SetLightsIntensityForEntity: "GRAPHICS", "_SET_LIGHTS_INTENSITY_FOR_ENTITY", [Entity, Float] -> Unit, mutates;
    SetMaterialFillLevelForEntity: "ENTITY", "_SET_MATERIAL_FILL_LEVEL_FOR_ENTITY", [Entity, Int, Hash, Float] -> Unit, mutates;
    SetMaxWantedLevel2: "PLAYER", "_SET_MAX_WANTED_LEVEL_2", [Int] -> Unit, mutates;
    SetMillisecondsPerGameMinute: "CLOCK", "_SET_MILLISECONDS_PER_GAME_MINUTE", [Int] -> Unit, mutates;
    SetMinimapFowShouldUpdate: "MAP", "_SET_MINIMAP_FOW_SHOULD_UPDATE", [Boolean, Hash] -> Unit, mutates;
    SetMinimapZone: "MAP", "_SET_MINIMAP_ZONE", [Hash] -> Unit, mutates;
    SetObjectBreakScale: "OBJECT", "_SET_OBJECT_BREAK_SCALE", [Entity, Float] -> Unit, mutates;
    SetObjectBurnLevel: "OBJECT", "_SET_OBJECT_BURN_LEVEL", [Entity, Float, Boolean] -> Unit, mutates;
    SetObjectInteractionPreset: "OBJECT", "_SET_OBJECT_INTERACTION_PRESET", [Entity, Int] -> Unit, mutates;
    SetObjectKickable: "OBJECT", "_SET_OBJECT_KICKABLE", [Entity, Boolean] -> Unit, mutates;
    SetObjectTargettableFocus: "OBJECT", "_SET_OBJECT_TARGETTABLE_FOCUS", [Entity, Boolean, Boolean] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    SetPedActivateWoundEffect: "PED", "_SET_PED_ACTIVATE_WOUND_EFFECT", [Entity, Int, Int, Vector, Vector, Float] -> Unit, mutates;
    SetPedActivePlayerType: "PED", "_SET_PED_ACTIVE_PLAYER_TYPE", [Entity, Hash] -> Unit, mutates;
    SetPedBlackboardBool: "PED", "_SET_PED_BLACKBOARD_BOOL", [Entity, Hash, Boolean, Int] -> Unit, mutates;
    SetPedBlackboardFloat: "PED", "_SET_PED_BLACKBOARD_FLOAT", [Entity, Hash, Float, Int] -> Unit, mutates;
    SetPedBlackboardHash: "PED", "_SET_PED_BLACKBOARD_HASH", [Entity, Hash, Hash, Int] -> Unit, mutates;
    SetPedBlackboardInt: "PED", "_SET_PED_BLACKBOARD_INT", [Entity, Hash, Int, Int] -> Unit, mutates;
    SetPedBrawlingStyle: "PED", "_SET_PED_BRAWLING_STYLE", [Entity, Hash] -> Unit, mutates;
    SetPedCanBeLassoed: "PED", "_SET_PED_CAN_BE_LASSOED", [Entity, Boolean] -> Unit, mutates;
    SetPedCombatAttributeHash: "PED", "_SET_PED_COMBAT_ATTRIBUTE_HASH", [Entity, Hash] -> Unit, mutates;
    SetPedCombatBehaviour: "PED", "_SET_PED_COMBAT_BEHAVIOUR", [Entity, Hash] -> Unit, mutates;
    SetPedCombatStyle: "PED", "_SET_PED_COMBAT_STYLE", [Entity, Hash, Int, Float] -> Unit, mutates;
    SetPedCombatStyleMod: "PED", "_SET_PED_COMBAT_STYLE_MOD", [Entity, Hash, Float] -> Unit, mutates;
    SetPedDamageCleanliness: "PED", "_SET_PED_DAMAGE_CLEANLINESS", [Entity, Int] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    SetPedDefensiveSphereAttachedToEntity: "PED", "_SET_PED_DEFENSIVE_SPHERE_ATTACHED_TO_ENTITY", [Entity, Entity, Vector, Float, Int, Boolean] -> Unit, mutates;
    SetPedDesiredLocoMotionType: "PED", "_SET_PED_DESIRED_LOCO_MOTION_TYPE", [Entity, Hash] -> Unit, mutates;
    SetPedDesiresGroup: "PED", "_SET_PED_DESIRES_GROUP", [Entity, Boolean] -> Unit, mutates;
    SetPedHealthConfig: "PED", "_SET_PED_HEALTH_CONFIG", [Entity, Hash] -> Unit, mutates;
    SetPedInteractionPersonality: "PED", "_SET_PED_INTERACTION_PERSONALITY", [Entity, Hash] -> Unit, mutates;
    SetPedLawBehaviour: "LAW", "_SET_PED_LAW_BEHAVIOUR", [Entity, Int] -> Unit, mutates;
    SetPedMeleeAction: "PED", "_SET_PED_MELEE_ACTION", [Entity, Hash] -> Boolean, mutates;
    SetPedPersonality: "PED", "_SET_PED_PERSONALITY", [Entity, Hash] -> Unit, mutates;
    SetPedRagdollBoneScale: "PED", "_SET_PED_RAGDOLL_BONE_SCALE", [Entity, Int, Vector] -> Unit, mutates;
    SetPedShouldIgnoreAvoidanceVolumes: "POPULATION", "_SET_PED_SHOULD_IGNORE_AVOIDANCE_VOLUMES", [Entity, Int] -> Unit, mutates;
    SetPedUseTransportSeatPreference: "AITRANSPORT", "_SET_PED_USE_TRANSPORT_SEAT_PREFERENCE", [Entity, Entity, Int, Int, Int] -> Unit, mutates;
    SetPedVoiceVolume: "PED", "_SET_PED_VOICE_VOLUME", [Entity, Float] -> Unit, mutates;
    SetPedWeaponAttachPointVisibility: "WEAPON", "_SET_PED_WEAPON_ATTACH_POINT_VISIBILITY", [Entity, Int, Boolean] -> Unit, mutates;
    SetPerscharSchedule: "PERSCHAR", "_SET_PERSCHAR_SCHEDULE", [Hash, Hash] -> Unit, mutates;
    SetPlayerCanPickupHat: "PLAYER", "_SET_PLAYER_CAN_PICKUP_HAT", [Int, Boolean] -> Unit, mutates;
    SetPlayerGreetDisabledForPed: "PED", "_SET_PLAYER_GREET_DISABLED_FOR_PED", [Entity, Int, Int] -> Unit, mutates;
    SetPlayerLocalAccuracyFloorModifier: "PLAYER", "_SET_PLAYER_LOCAL_ACCURACY_FLOOR_MODIFIER", [Int, Float] -> Unit, mutates;
    SetRemovePedNetworked: "PED", "_SET_REMOVE_PED_NETWORKED", [Entity, Int] -> Unit, mutates;
    SetScenarioGroupEnabledHash: "TASK", "_SET_SCENARIO_GROUP_ENABLED_HASH", [Hash, Boolean] -> Unit, mutates;
    SetShowInfoCard: "PLAYER", "_SET_SHOW_INFO_CARD", [Int, Boolean] -> Unit, mutates;
    SetStagedPedFlag: "PED", "_SET_STAGED_PED_FLAG", [Entity] -> Unit, mutates;
    SetTotalPedDamageFromAi: "PED", "_SET_TOTAL_PED_DAMAGE_FROM_AI", [Entity, Float] -> Unit, mutates;
    SetTrainDestructionEnabled: "VEHICLE", "_SET_TRAIN_DESTRUCTION_ENABLED", [Entity, Boolean] -> Unit, mutates;
    SetTrainLeaveStation: "VEHICLE", "_SET_TRAIN_LEAVE_STATION", [Entity] -> Unit, mutates;
    SetTrainStopsForStations: "VEHICLE", "_SET_TRAIN_STOPS_FOR_STATIONS", [Entity, Boolean] -> Unit, mutates;
    SetVehicleRoadLinkForced: "VEHICLE", "_SET_VEHICLE_ROAD_LINK_FORCED", [Entity, Vector, Vector] -> Unit, mutates;
    SetWhistleConfigForPed: "AUDIO", "_SET_WHISTLE_CONFIG_FOR_PED", [Entity, Hash, Float] -> Unit, mutates;
    ShouldUse24HourClock: "MISC", "_SHOULD_USE_24_HOUR_CLOCK", [] -> Boolean, mutates;
    ShouldUseMetricMeasurements2: "MISC", "_SHOULD_USE_METRIC_MEASUREMENTS_2", [] -> Boolean, mutates;
    ShouldUseMetricTemperature: "MISC", "_SHOULD_USE_METRIC_TEMPERATURE", [] -> Boolean, mutates;
    ShouldUseMetricWeight: "MISC", "_SHOULD_USE_METRIC_WEIGHT", [] -> Boolean, mutates;
    // Typed from RDR2, last 1 parameter dropped.
    SimulatedRouteCreate: "PATH", "_SIMULATED_ROUTE_CREATE", [Vector, Vector] -> Int, mutates;
    SimulatedRouteDelete: "PATH", "_SIMULATED_ROUTE_DELETE", [Int] -> Unit, mutates;
    SimulatedRouteExists: "PATH", "_SIMULATED_ROUTE_EXISTS", [Int] -> Boolean, mutates;
    StopAllScriptedConversions: "AUDIO", "_STOP_ALL_SCRIPTED_CONVERSIONS", [Boolean, Boolean, Boolean] -> Unit, mutates;
    TaskBoardVehicle: "TASK", "_TASK_BOARD_VEHICLE", [Entity, Entity, Int, Int, Int, Int] -> Unit, mutates;
    TaskForceFireAtEntityWhileAiming: "TASK", "_TASK_FORCE_FIRE_AT_ENTITY_WHILE_AIMING", [Entity, Entity, Int, Int, Boolean] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskGuardDefensiveArea: "TASK", "_TASK_GUARD_DEFENSIVE_AREA", [Entity, Int, Vector, Float, Float, Int] -> Unit, mutates;
    // Typed from RDR2, last 1 parameter dropped.
    TaskIntimidated2: "TASK", "_TASK_INTIMIDATED_2", [Entity, Entity, Int, Boolean, Boolean, Boolean, Boolean, Boolean] -> Boolean, mutates;
    TaskJump2: "TASK", "_TASK_JUMP_2", [Entity, Vector, Entity] -> Unit, mutates;
    TaskKnockedOutSetDuration: "TASK", "_TASK_KNOCKED_OUT_SET_DURATION", [Entity, Float] -> Unit, mutates;
    TaskKnockedOutSetTuning: "TASK", "_TASK_KNOCKED_OUT_SET_TUNING", [Entity, Float] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskUseNearestScenarioToCoord: "TASK", "_TASK_USE_NEAREST_SCENARIO_TO_COORD", [Entity, Vector, Float, Int, Boolean, Boolean, Boolean, Boolean] -> Unit, mutates;
    TaskVehicleAddNextDestination: "TASK", "_TASK_VEHICLE_ADD_NEXT_DESTINATION", [Entity, Vector] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskVehicleDriveToDestination2: "TASK", "_TASK_VEHICLE_DRIVE_TO_DESTINATION_2", [Entity, Vector, Float, Int, Int, Float, Float] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TaskVehicleDriveToPoint2: "TASK", "_TASK_VEHICLE_DRIVE_TO_POINT_2", [Entity, Vector, Float, Float, Int] -> Unit, mutates;
    // Typed from RDR2, layout chosen by the wrapper's reads.
    TogglePlayerPedFlinch: "PED", "_TOGGLE_PLAYER_PED_FLINCH", [Entity, Vector, Float] -> Unit, mutates;
    TriggerMusicEventWithHash: "AUDIO", "_TRIGGER_MUSIC_EVENT_WITH_HASH", [Hash] -> Int, mutates;
    TriggerTrainWhistle: "VEHICLE", "_TRIGGER_TRAIN_WHISTLE", [Entity, Hash, Boolean, Boolean] -> Unit, mutates;
    UilogClearCachedObjective: "UILOG", "_UILOG_CLEAR_CACHED_OBJECTIVE", [] -> Unit, mutates;
    UiPromptClearHorizontalOrientation: "HUD", "_UI_PROMPT_CLEAR_HORIZONTAL_ORIENTATION", [Int] -> Unit, mutates;
    UiPromptContextSetPoint: "HUD", "_UI_PROMPT_CONTEXT_SET_POINT", [Int, Vector] -> Unit, mutates;
    UiPromptContextSetRadius: "HUD", "_UI_PROMPT_CONTEXT_SET_RADIUS", [Int, Float] -> Unit, mutates;
    UiPromptDelete: "HUD", "_UI_PROMPT_DELETE", [Int] -> Unit, mutates;
    UiPromptHasHoldModeCompleted: "HUD", "_UI_PROMPT_HAS_HOLD_MODE_COMPLETED", [Int] -> Boolean, mutates;
    UiPromptIsEnabled: "HUD", "_UI_PROMPT_IS_ENABLED", [Int] -> Boolean, mutates;
    UiPromptIsJustPressed: "HUD", "_UI_PROMPT_IS_JUST_PRESSED", [Int] -> Boolean, mutates;
    UiPromptIsPressed: "HUD", "_UI_PROMPT_IS_PRESSED", [Int] -> Boolean, mutates;
    UiPromptIsValid: "HUD", "_UI_PROMPT_IS_VALID", [Int] -> Boolean, mutates;
    UiPromptRegisterBegin: "HUD", "_UI_PROMPT_REGISTER_BEGIN", [] -> Int, mutates;
    UiPromptRegisterEnd: "HUD", "_UI_PROMPT_REGISTER_END", [Int] -> Unit, mutates;
    UiPromptSetAllowedAction: "HUD", "_UI_PROMPT_SET_ALLOWED_ACTION", [Int, Hash] -> Unit, mutates;
    UiPromptSetAttribute: "HUD", "_UI_PROMPT_SET_ATTRIBUTE", [Int, Int, Boolean] -> Unit, mutates;
    UiPromptSetControlAction: "HUD", "_UI_PROMPT_SET_CONTROL_ACTION", [Int, Hash] -> Int, mutates;
    UiPromptSetEnabled: "HUD", "_UI_PROMPT_SET_ENABLED", [Int, Boolean] -> Unit, mutates;
    UiPromptSetHoldAutoFillMode: "HUD", "_UI_PROMPT_SET_HOLD_AUTO_FILL_MODE", [Int, Int, Int] -> Unit, mutates;
    UiPromptSetHoldIndefinitelyMode: "HUD", "_UI_PROMPT_SET_HOLD_INDEFINITELY_MODE", [Int] -> Unit, mutates;
    UiPromptSetMashAutoFillMode: "HUD", "_UI_PROMPT_SET_MASH_AUTO_FILL_MODE", [Int, Int, Int] -> Unit, mutates;
    UiPromptSetMashIndefinitelyMode: "HUD", "_UI_PROMPT_SET_MASH_INDEFINITELY_MODE", [Int] -> Unit, mutates;
    UiPromptSetMashManualMode: "HUD", "_UI_PROMPT_SET_MASH_MANUAL_MODE", [Int, Float, Float, Float, Int] -> Unit, mutates;
    UiPromptSetMashManualModeDecaySpeed: "HUD", "_UI_PROMPT_SET_MASH_MANUAL_MODE_DECAY_SPEED", [Int, Float] -> Unit, mutates;
    UiPromptSetMashManualModeIncreasePerPress: "HUD", "_UI_PROMPT_SET_MASH_MANUAL_MODE_INCREASE_PER_PRESS", [Int, Float] -> Unit, mutates;
    UiPromptSetMashManualModePressedGrowthSpeed: "HUD", "_UI_PROMPT_SET_MASH_MANUAL_MODE_PRESSED_GROWTH_SPEED", [Int, Float] -> Unit, mutates;
    UiPromptSetMashMode: "HUD", "_UI_PROMPT_SET_MASH_MODE", [Int, Int] -> Unit, mutates;
    UiPromptSetMashWithResistanceMode: "HUD", "_UI_PROMPT_SET_MASH_WITH_RESISTANCE_MODE", [Int, Int, Float, Float] -> Unit, mutates;
    UiPromptSetPressedTimedMode: "HUD", "_UI_PROMPT_SET_PRESSED_TIMED_MODE", [Int, Int] -> Unit, mutates;
    UiPromptSetPriority: "HUD", "_UI_PROMPT_SET_PRIORITY", [Int, Int] -> Unit, mutates;
    UiPromptSetRegisterHorizontalOrientation: "HUD", "_UI_PROMPT_SET_REGISTER_HORIZONTAL_ORIENTATION", [] -> Int, mutates;
    UiPromptSetRotateMode: "HUD", "_UI_PROMPT_SET_ROTATE_MODE", [Int, Float, Boolean] -> Unit, mutates;
    UiPromptSetStandardMode: "HUD", "_UI_PROMPT_SET_STANDARD_MODE", [Int, Boolean] -> Unit, mutates;
    UiPromptSetTransportMode: "HUD", "_UI_PROMPT_SET_TRANSPORT_MODE", [Int, Int] -> Unit, mutates;
    UiPromptSetType: "HUD", "_UI_PROMPT_SET_TYPE", [Int, Int] -> Unit, mutates;
    UiPromptSetUrgentPulsingEnabled: "HUD", "_UI_PROMPT_SET_URGENT_PULSING_ENABLED", [Int, Boolean] -> Unit, mutates;
    UiPromptSetVisible: "HUD", "_UI_PROMPT_SET_VISIBLE", [Int, Boolean] -> Unit, mutates;
    UnloadCameraDataDict: "CAMERA", "_UNLOAD_CAMERA_DATA_DICT", [Hash] -> Unit, mutates;
    UnpinMapEntity: "ENTITY", "_UNPIN_MAP_ENTITY", [Int] -> Unit, mutates;
    UnreserveAmbientPeds: "PED", "_UNRESERVE_AMBIENT_PEDS", [Int] -> Unit, mutates;
    UpdatePedWoundEffect: "PED", "_UPDATE_PED_WOUND_EFFECT", [Entity, Float] -> Unit, mutates;
    WarpPedOutOfVehicle: "PED", "_WARP_PED_OUT_OF_VEHICLE", [Entity] -> Unit, mutates;
    // generated: gen_named_natives.py (end)
}

/// Observed native hashes for the Xbox 1.0.2.1 executable examined in the
/// Americas script investigation. This table describes identities only.
pub mod xbox_1_0_2_1 {
    use super::Native;

    pub const HASHES: &[(u64, Native)] = &[
        (0x6DEF2C9A2589560C, Native::GetEntityModel),
        (0xD1F0E9882BD42914, Native::DoesEntityExist),
        (0x6C660BB25792A0F9, Native::GetEntityCoords),
        (0x91D0AAF83DCF226A, Native::GetEntityHeading),
        (0x582C0998B0981713, Native::GetGameTimer),
        (0x8213FCAC2369AA2B, Native::GetPerscharOutfit),
        (0x12E2F421D207632D, Native::SetPerscharOutfit),
        (0x3374F13934AF2850, Native::GetScreenCoordFromWorldCoord),
        (0x6471F11FF69D8A77, Native::PlayerPedId),
        (0x26A8372BB81C7A4F, Native::GetPlayerIndex),
        (0x6BB683FC651CCE47, Native::GetPlayerCharacterNameHash),
        (0xC2AFEF69CD5E1C47, Native::GetPerscharIndexFromPedIndex),
        (0x9351E011CE38F58E, Native::GetPerscharPedIndex),
        (0xE14D40F7F7B2B95D, Native::GetPerscharNameHash),
        (0xCFF4391AEED220A9, Native::GetPerscharFromNameHash),
        (0x6ECCAA0C7FF20C03, Native::IsPersistentCharacterValid),
        (0x18AFB44582A4E077, Native::IsEntityDead),
        (0x27306B56B7FA2D4E, Native::GetEntityVelocity),
        (0x5ACC207E04945AEF, Native::GetEntitySpeed),
        (0x3CD34B701F635079, Native::GetEntityRotation),
        (0x158C3F087DC97878, Native::GetEntityHealth),
        (0xE2DA35F466854298, Native::IsPedInAnyVehicle),
        (0x1070FE7F53D6DAC1, Native::IsPedStill),
        (0xD464F8E521B3E7B4, Native::IsPedWalking),
        (0xE890D75D3AD79003, Native::IsPedRunning),
        (0xD3F03E97A81BA832, Native::IsPedSprinting),
        (0xFF5F4068312543A6, Native::IsPedJumping),
        (0xB74019DCAC1734B0, Native::IsPedClimbing),
        (0xA7E3A4AAB81B1688, Native::IsPedRagdoll),
        (0x7736AFC7CCE82124, Native::IsPedDeadOrDying),
        (0xEB31C3C7A18DFDD6, Native::GetFrameTime),
        (0xAD6886E212DF34E0, Native::IsPlayerSwitchInProgress),
        (0x20D007B80AB8D37F, Native::IsScreenFadedOut),
        (0x0430B50DC8065BD9, Native::IsScreenFadedIn),
        (0x6F9A64F38E2B40A7, Native::GetIsLoadingScreenActive),
        (0xCE552407408387F8, Native::IsCinematicCamRendering),
        (0xA3D9B69F43D36D80, Native::GetHashOfThisScriptName),
        (0x9410969FAAADA3CB, Native::GetIdOfThisThread),
        (0xA7D6A859FDAD2D4A, Native::GetGameplayCamRot),
        (0x53E25C7ADC65CCAE, Native::SetEntityCoordsNoOffset),
        (0xBA3B9AE430D463F9, Native::SetEntityHeading),
        (0xE9500D321E10C3ED, Native::ClearPedTasks),
        (0x8E96ED3AE167D537, Native::SetPedDesiredMoveBlendRatio),
        (0x9268240B607556B2, Native::SetBlockingOfNonTemporaryEvents),
        (0xF043FD1068E2C789, Native::SetPedKeepTask),
        (0x42763C27BC6E8FF3, Native::TaskPersistentCharacter),
        (0xB0E190742894A84B, Native::TaskGoStraightToCoord),
        (0xFB1F984EF51BF79E, Native::TaskJump),
        (0x9A7C26AEB0891C98, Native::CreatePersistentCharacter),
        (0x88668B8DF3523C56, Native::ForceSpawnPerschar),
        (0x093C2D7884DFB077, Native::ForceDespawnPerschar),
        (0x0AB768C90340657C, Native::ChangePlayerPed),
        (0x3BD903475A3C78C9, Native::SetEntityInvincible),
        (0xA95AB1D54ED7C88F, Native::SetPedCanRagdoll),
        (0x742054EA53D89812, Native::SetEntityHealth),
        (0x92E8F3C3EA28A89F, Native::GetEntityMaxHealth),
        (0x17CDB10CB8FF5BE9, Native::GetPedMaxHealth),
        (0xB0CBE62C0A09C873, Native::SetPedMaxHealth),
        (0x76405DE098A97F2F, Native::RestorePedStamina),
        (0xF6740262543ACD06, Native::GetPlayerWantedLevel),
        (0x6D738559B1B46693, Native::ClearPlayerWantedLevel),
        (0x11DC91E6D75B42D3, Native::SetMaxWantedLevel),
        (0xC6E004E4798B2EC7, Native::SetDisablePlayerWantedLevel),
        (0xF9F5FD94F97BC258, Native::SetEntityCoords),
        (0x41ED1695DFC41002, Native::SetEntityCoordsAndHeading),
        (0xA12259A42077DD3A, Native::StartPlayerTeleport),
        (0xB99FE417F7A7479E, Native::StopPlayerTeleport),
        (0x787C014AF7A11514, Native::IsPlayerTeleportActive),
        (0xE5D157829F6B52FE, Native::GetVehiclePedIsUsing),
        (0x562E51A9867EED7D, Native::SetVehicleFixed),
        (0x3465D18749B305EB, Native::SetVehicleEngineOn),
        (0x74B9AB107423A466, Native::SetVehicleEngineHealth),
        (0x61E3F9C208A4F29D, Native::SetPedIntoVehicle),
        (0x60ED09180606D50B, Native::SetVehicleForwardSpeed),
        (0x9DB903CF05D701C5, Native::RequestModel),
        (0x622A2E49ED7C4747, Native::HasModelLoaded),
        (0xF848F103C6D37271, Native::IsModelValid),
        (0xD21824F5CAB09D98, Native::IsModelAVehicle),
        (0x292E82253C0F6216, Native::IsModelAPed),
        (0xAB6883F352096D4D, Native::SetCurrentPedWeapon),
        (0x770BD74372134FD0, Native::HasPedGotWeapon),
        (0xEE189281A02E1E0F, Native::SetPedAmmoByType),
        (0xCD94608B80152C74, Native::GetPedAmmoTypeFromWeapon),
        (0x494358BE0455E1F9, Native::SetPedInfiniteAmmoClip),
        (0x338DA2FB7665FB50, Native::GiveWeaponCollectionToPed),
        (0xA30CCB4C6C838EE9, Native::IsWeaponValid),
        (0x45784518C096EBA4, Native::GetPedMoney),
        (0x797B3E4A563769F1, Native::SetPedMoney),
        (0x04D21127C5AD3A60, Native::SetClockTime),
        (0x6D40C881B2E5A6F3, Native::PauseClock),
        (0x3D4E6E6637D30DF7, Native::GetClockHours),
        (0x47DC2440B1E9DDCE, Native::GetClockMinutes),
        (0x01F6A4A5A6E8B0E5, Native::SetWeatherType),
        (0x9001C33C7F5C670E, Native::ClearOverrideWeather),
        (0x247EEB5028B53208, Native::SetWeatherTypeFrozen),
        (0x3C0878C4D64CF2F8, Native::GetWaypointCoords),
        (0x3954A11BDFD4E440, Native::IsWaypointActive),
        (0x40D0E830AEC0755A, Native::LoadSceneStartSphere),
        (0x63C1863CA574FEE6, Native::LoadSceneStop),
        (0xA3F8F868F6F608E4, Native::IsLoadSceneLoaded),
        (0x3888A0D530BA20AF, Native::IsLoadSceneActive),
        (0x9D5FCC36F5C8DF0E, Native::RequestCollisionAtCoord),
        (0xD742B065B5269106, Native::SetModelAsNoLongerNeeded),
        (0x76DA47ADCB9CF589, Native::SetEveryoneIgnorePlayer),
        (0x37B27ED0E86B4B03, Native::SetEntityVisible),
        (0x805BFB3500369134, Native::IsEntityVisible),
        (0xF6BAC47309907DF6, Native::SetEntityCollision),
        (0x5EF7C058F31248D7, Native::SetEntityHasGravity),
        (0x294E68AB82610485, Native::FreezeEntityPosition),
        (0x9076F4470511F663, Native::SetEntityProofs),
        (0x7A68274AE9918309, Native::SetEntityMaxHealth),
        (0xE2618458F20896D4, Native::SetEntityAlpha),
        (0xB88626548BB4610B, Native::ResetEntityAlpha),
        (0xF7D1A79123E63D77, Native::SetEntityAsMissionEntity),
        (0xE4B883B7859ACA96, Native::SetPedCanBeKnockedOffVehicle),
        (0x16F545DA2066C11A, Native::SetPedCanRagdollFromPlayerImpact),
        (0x5A5BA7E8701DD98A, Native::ClearPedBloodDamage),
        (0x255BC181638DF889, Native::ClearPedWetness),
        (0x40BE3B9CE6EC01B3, Native::SetPedConfigFlag),
        (0x376D4AEC811ACEE7, Native::GetPedConfigFlag),
        (0x74639FCA8E43717C, Native::ResurrectPed),
        (0x834CDF67555CB075, Native::ClearPedTasksImmediately),
        (
            0x14308F2177663DBB,
            Native::SetPlayerHealthRechargeMultiplier,
        ),
        (0x57C5EAAF21E4E6F8, Native::SetHealthRechargeMultiplier),
        (0x7A276DB410A5C2DD, Native::SetStaminaDepletionMultiplier),
        (0x76C5574A88A5E358, Native::GetPedStamina),
        (0x49EC11AA34BD501D, Native::GetPedMaxStamina),
        (0x91692E90E3664484, Native::SetEntityVelocity),
        (0xA44F6468DBED263F, Native::GetEntityForwardVector),
        (0x95BE623A0D24F67E, Native::GetEntitySpeedVector),
        (0x4F1ED7B7E7660CD7, Native::GetOffsetFromEntityInWorldCoords),
        (0x0121BBE16337CEB2, Native::SetEntityRotation),
        (0xF467A691A6ACDFDF, Native::GetGameplayCamCoord),
        (0x311391AF095691A5, Native::GetGameplayCamFov),
        (0x4696A1E656B0C1F5, Native::GetLastDrivenVehicle),
        (0x8F49AC9944BF22DD, Native::GetPedInVehicleSeat),
        (0x355B131B1FAD3E4E, Native::IsVehicleSeatFree),
        (0xDDD5FF1AB18934A8, Native::GetSeatPedIsUsing),
        (0xC9BAE7E4AD0BA2FC, Native::GetClosestVehicle),
        (0x116EA2F58A73CB9F, Native::SetVehicleDirtLevel),
        (0xCAEF901A142F5B16, Native::SetVehicleTyresCanBurst),
        (0xFD8A04887C6EC83B, Native::SetVehicleWheelsCanBreak),
        (0x17EEABE3B407ECE5, Native::SetVehicleCanBeVisiblyDamaged),
        (0x4B9B99EE3A1262A6, Native::SetVehicleCanBreak),
        (0x58E3D977B71B3EC8, Native::SetVehicleEngineCanDegrade),
        (0x36077FC254CEAAEA, Native::SetVehicleStrong),
        (
            0x989E1E5C5BFD6C63,
            Native::SetVehicleExplodesOnHighExplosionDamage,
        ),
        (0xD4F946A12EB911A0, Native::SetDisableVehicleEngineFires),
        (0xE64FB50048F67954, Native::SetDisableVehiclePetrolTankFires),
        (0x0D73985FAA33551B, Native::SetVehicleBodyHealth),
        (0x1C4136B3954D6E71, Native::SetVehiclePetrolTankHealth),
        (0x81CC3E91BDEEC47A, Native::GetVehicleBodyHealth),
        (0xBC4DDF7E6F240053, Native::GetVehicleEngineHealth),
        (0x6EAD60F401AD0CBB, Native::GetVehicleEstimatedMaxSpeed),
        (0x8B353295CA526C73, Native::ModifyVehicleTopSpeed),
        (0xFE1F80AD8D9CCCDA, Native::SetVehicleOnGroundProperly),
        (0xF8A2AA2669087595, Native::SetVehicleDoorsLocked),
        (0x5B98DBEDAAF31C6D, Native::SetVehicleDoorOpen),
        (0xE02F15F695C3DB46, Native::SetVehicleDoorShut),
        (0xA4EE0DA55B00329B, Native::SetVehicleDoorsShut),
        (0x6AD351829D60F5F1, Native::SetVehicleLights),
        (0xEE3A097B6582F6EB, Native::TaskWarpPedIntoVehicle),
        (0x4259BC148557FDF6, Native::TaskShuffleToNextVehicleSeat),
        (0xAA86B93EC62DDFCE, Native::GetPedAmmoByType),
        (0x15769D055C723003, Native::GetMaxAmmoInClip),
        (0x543FAA0BF5D54848, Native::RefillAmmoInCurrentPedWeapon),
        (0x14344DEBE47C3F21, Native::RemoveAllPedAmmo),
        (0xAF7AB7A9697D509F, Native::SetTimeScale),
        (0x1772F4E2FE7B8AF5, Native::AdvanceClockTimeTo),
        (0xA9D6BE1DFD52CF6D, Native::SetClockDate),
        (0x9D4A0F7F49EFE541, Native::GetClockSeconds),
        (0x3ABB7F5A20D02869, Native::GetClockDayOfMonth),
        (0x86154E53D2BB1703, Native::GetClockMonth),
        (0x73B5B7451EC9235D, Native::GetClockYear),
        (0x23FB56602FF3D27D, Native::SetWindSpeed),
        (0xD97CF029E6C203FA, Native::SetRain),
        (0xECE1B51627A201A3, Native::ClearWeatherTypePersist),
        (0xAEF05F7FC9624A4D, Native::ForceLightningFlash),
        (0x29CB6E04F1C0B50D, Native::ClearTimecycleModifier),
        (0x953D811632D7B1D0, Native::DisableFarArtificialLights),
        (
            0x03D84ECC9F9C8B14,
            Native::SetVehicleDensityMultiplierThisFrame,
        ),
        (
            0x6F1E15F3E06E2BBB,
            Native::SetRandomVehicleDensityMultiplierThisFrame,
        ),
        (
            0xC729E2B501205689,
            Native::SetParkedVehicleDensityMultiplierThisFrame,
        ),
        (
            0x1DF591DA54F2AAC0,
            Native::SetAmbientPedDensityMultiplierThisFrame,
        ),
        (
            0x5E3FC76785AA9EBC,
            Native::SetScenarioPedDensityMultiplierThisFrame,
        ),
        (0xB1C924780BB2BB92, Native::SetRandomBoats),
        (0x817D5675EEA93911, Native::SetRandomTrains),
        (0xFDB2AC92EFD1974D, Native::SetCreateRandomCops),
        (0x898F4E904B06F050, Native::CancelAllPoliceReports),
        (0x15882A4EC477D569, Native::ClearArea),
        (0x6256DACF8290A709, Native::AddExplosion),
        (0x42BDE8F724C70DB8, Native::StopFireInRange),
        (0x7D62226D37F58B53, Native::SetPedRelationshipGroupHash),
        (0x9D26A0FB82422FB7, Native::GetPedRelationshipGroupHash),
        (0xC8A5C85240DA1476, Native::SetRelationshipBetweenGroups),
        (0x4B18598A0E9D1ECC, Native::GetPedGroupIndex),
        (0x9A24CE4A60CB7F01, Native::SetPedAsGroupMember),
        (0x04EB943D128BFF80, Native::RemovePedFromGroup),
        (0xF8453B7B0E991B7B, Native::TaskCombatPed),
        (0x9202831602BAE8A5, Native::TaskFleePed),
        (0xD8B095E444631F88, Native::TaskWanderStandard),
        (0xE2B62149851047A3, Native::SetPedAccuracy),
        (0xC94D0257389DD3F2, Native::SetPedCombatAbility),
        (0xF86A1FE660886B8C, Native::SetPedCombatAttributes),
        (0xC5754B5BCBA36066, Native::SetStaminaRechargeMultiplier),
        (0x38FC39F2C9AEC500, Native::ResetPedStamina),
        (0x597BAD5A9A7A26AA, Native::ClearPedEnvDirt),
        (0x988D727BD996A138, Native::SetRagdollBlockingFlags),
        (0x302FF5B42792EFE0, Native::ClearRagdollBlockingFlags),
        (
            0xEE484EF528851B79,
            Native::SetPedToPlayerWeaponDamageModifier,
        ),
        (
            0xB7EC78A51FA7F137,
            Native::SetEntityCompletelyDisableCollision,
        ),
        (0xF0BA562555D0522C, Native::GetEntityCollisionDisabled),
        (0x05EF7715930F2528, Native::GetEntityProofs),
        (0xB050D415E44AFE9D, Native::GetEntityAlpha),
        (0xE2F865451423ED79, Native::SetEntityLightsEnabled),
        (0x31DA83C1E4283C8E, Native::IsEntityOnFire),
        (0x5BB297DD3B238BE7, Native::StartEntityFire),
        (0x3BF3E1677C6F8AE2, Native::StopEntityFire),
        (0x6A33BF09560E28AE, Native::SetVehicleIndividualDoorsLocked),
        (0xB0DB962C379802EB, Native::GetVehicleDoorLockStatus),
        (0x5E39287F699930DF, Native::SetVehicleDoorBroken),
        (0xFD75FA0D36FC7AA1, Native::SetVehicleHasUnbreakableLights),
        (0x12821C6072CDCF5F, Native::SetAllowVehicleExplodesOnContact),
        (0xEA0D220E8BA0EA5D, Native::RemoveVehicleWindow),
        (0x92AF6741E1A564CA, Native::GetVehiclePetrolTankHealth),
        (0x13A896288A231261, Native::ExplodeVehicle),
        (0xF7A6B2F189297C3E, Native::SetHornEnabled),
        (0x4691430DE010F97C, Native::SetSirenWithNoDriver),
        (0x7477751D7B7C1671, Native::GetBestPedWeapon),
        (0x465FE2ABC5781BB4, Native::GetCurrentPedWeapon),
        (0x114246A28FA41D68, Native::IsWeaponAGun),
        (0x2BDFBF256A6C7C23, Native::IsWeaponMeleeWeapon),
        (0xB7E09B7422A029FE, Native::GetWantedScore),
        (0x1D4867B52FB3052E, Native::GetMaxWantedLevel),
        (0xDBCDB3C91E3F52B3, Native::IsPlayerWantedLevelGreater),
        (0x88FE2CC95483DAE3, Native::AddToClockTime),
        (0x804CFF89B22FD2B3, Native::GetClockDayOfWeek),
        (0x09D5557CAEFDE2C9, Native::GetNextWeatherTypeHashName),
        (0x4358CD16B414BD51, Native::GetPrevWeatherTypeHashName),
        (0x5AF5C62EF7A407F0, Native::SetPedMoveRateOverride),
        (0xD7261ADD945BD73A, Native::SetPedMaxTimeUnderwater),
        (0xF99DEEC2BC37AE96, Native::SetPedMaxTimeInWater),
        (0xA4FB052CBF9330AA, Native::SetPedDrunkness),
        (0xB965429790489BBD, Native::GetPedDrunkness),
        (0xDC4745A9D456E737, Native::SetPedHeadshotDamageMultiplier),
        (
            0xE899752C3DD99559,
            Native::SetAccuracyAgainstLocalPlayerModifier,
        ),
        (0x1AC032FA6C0B6635, Native::SetPlayerDefenseTypeModifier),
        (
            0x6C50D96D6EBF8E00,
            Native::SetAiPlayerDefenseModifierAgainstAi,
        ),
        (0x22BE8DAB99B9F212, Native::SetAiMeleeWeaponDamageModifier),
        (0x2E29C3C0B91A9583, Native::ResetAiMeleeWeaponDamageModifier),
        (0x98670C68D163C034, Native::IsPlayerDead),
        (0x93551A734004CA67, Native::IsPlayerPlaying),
        (0x495269F5600BB849, Native::SetPedGravity),
        (0xA912A57F27C6BAF8, Native::IsPedFatallyInjured),
        (0x73934974EDACB3CB, Native::IsPedAPlayer),
        (0x4D2D23A6E9001BD5, Native::GetPedCauseOfDeath),
        (0x8F175D3406300A44, Native::SetPedWetnessAmount),
        (0xA69C82E0D84FBFA0, Native::SetPedSweat),
        (0x3B1668EF6E41AE51, Native::SetVehicleHandbrake),
        (0x8EC5D56B9177B454, Native::SetVehicleUndriveable),
        (0xF09D8C864792D64E, Native::IsVehicleDriveable),
        (0x5BA55E03DADDAC37, Native::SetVehicleHasStrongAxles),
        (
            0x5DFFE3EBA86A0418,
            Native::SetDisableVehiclePetrolTankDamage,
        ),
        (0x9B34CD75B2EA1B68, Native::SetVehicleMudLevel),
        (0x9042E078A5544F60, Native::SetVehicleWetLevel),
        (0x9C8175D8D69C4A3E, Native::GetDriverOfVehicle),
        (0x02AFE25D3E7BD0BF, Native::SetVehicleInfluencesWantedLevel),
        (0x200DA36593CD037E, Native::SetVehicleIsStolen),
        (0x8CECADBE873CCEE5, Native::IsVehicleStopped),
        (0xD69AB11FF2A2EE6A, Native::IsVehicleOnAllWheels),
        (0x3ECFDDB46CE4A0B3, Native::GetRainLevel),
        (0xFBEEAF5B004818B1, Native::GetWindSpeed),
        (0xBE41E8F6E1A28D8F, Native::GetSnowLevel),
        (0x2E86A683986BCAC8, Native::ForceLightningFlashAtCoords),
        (0x030EFF3E882056A7, Native::GetFrameCount),
        (0xE1AF7095FB508868, Native::GetFinalRenderedCamFov),
        (0x13D4BE90ACAD1FDA, Native::GetFinalRenderedCamCoord),
        (0x7A22D9359FD97A42, Native::GetFinalRenderedCamRot),
        (0x708270F8E4E5C4CA, Native::GetWantedLevelThreshold),
        (0x9CE61954D5D63565, Native::GetGroundZAndNormalFor3dCoord),
        (0xEBCABA7C80DBE5F2, Native::TaskVehicleDriveToDestination),
        (0x69A0F5D6F7600D04, Native::TaskVehicleDriveStraightToPoint),
        (0xA88BA18B05AF086D, Native::AddVegModifierSphere),
        (0x04C3BBD9F967B74C, Native::CreateModelHide),
        (0x394591B3F36240B7, Native::HasEntityClearLosToCoord),
        (0xBC7CEFEA7DA35C12, Native::IsPositionOccupied),
        (0x611B6219061182BE, Native::SetCamCoord),
        (0xF52878E69C20597E, Native::SetCamRot),
        (0x0D0F4AF9CC1C3939, Native::SetPositionForNullConvPed),
        (0x6F52AD9BD206FC73, Native::SpawnpointsStartSearch),
        (
            0x3362498EFA85DA30,
            Native::WaypointPlaybackStartShootingAtCoord,
        ),
        (0x5C7123A3278C9102, Native::RegisterHatedTargetsInArea),
        (
            0xA3DF0FC3F6E71CA9,
            Native::SetEntityCoordsAndHeadingNoOffset,
        ),
        (0xB8D738A41F77B3E7, Native::SetPausemapCoordsWithRadius),
        (0xF3C87E2F9F2FF6B1, Native::RequestOutfitCollection),
        (0x8D7FC24751107432, Native::ReleaseOutfitCollection),
        (
            0xC4A66B60B1AB2291,
            Native::CopyAppearanceOfPedToOutfitCollection,
        ),
        (0x01905CE10F8F2159, Native::CopyPedBaseOutfitToCollection),
        (0xB50C7619AE6B8700, Native::CopyPedOutfitToCollection),
        (0x702229C7017811F7, Native::InsertOutfitCollectionItem),
        (0x015459341C6A1F83, Native::RemoveOutfitCollectionItem),
        (
            0xE046A2B252AF148F,
            Native::RemoveOutfitCollectionItemsWithTag,
        ),
        (
            0x445E49C55E96BD9E,
            Native::ForceApplyOutfitFromCollectionToPed,
        ),
        (0x191BF9A5317725A0, Native::GetActivePerscharOutfitHash),
        (0x0E21C2761D0FB0EB, Native::GetHandleOfPerscharOutfit),
        (0x279EBA5C6B88DD2F, Native::GetElementsOfOutfit),
        // generated: gen_named_natives.py (begin)
        (0x45D148872FEFFA2D, Native::ActivateAudioSlowmoMode),
        (0x0F1DF8CF8EFCEE52, Native::ActivatePhysics),
        (0x6601767FEAC68C54, Native::AddEntityToAudioMixGroup),
        (0xC5985661AC45DA60, Native::AddExplosionWithUserVfx),
        (0x7DB69A82C6DC136A, Native::AddFleeTargetPed),
        (0x9B2B2FE927B56E85, Native::AddOwnedExplosion),
        (0xBBC6A9186A260B43, Native::AddPedToConversation),
        (0x2FC2D1758CCAB049, Native::AddPetrolTrailDecalInfo),
        (0xD1FA2EF6BD12A94F, Native::AllowMotionBlurDecay),
        (
            0x64792738A6157FF8,
            Native::AnimpostfxIsPreloadingByStackhash,
        ),
        (0xB39B02DE99A9F5F2, Native::AnimpostfxStopAll),
        (0xE6B5C5157BEA26A4, Native::AreAllNavmeshRegionsLoaded),
        (
            0x48E9D1E42AFFD287,
            Native::AssistedMovementSetRouteProperties,
        ),
        (0x904F5A6D023F2080, Native::AttachCamToEntity),
        (0xB3FCDB35203E1B5B, Native::AttachCamToPedBone),
        (0xB01105C17BA003C5, Native::AudioIsMusicPlaying),
        (0x5FE4CB1E5EA4003F, Native::BeginTakeHighQualityPhoto),
        (0x09692FFDAAB262AC, Native::BlipAddForCoords),
        (0x40E921D099D2C9B5, Native::BlipAddModifier),
        (0xC2873E904FA62842, Native::BlipRemoveModifier),
        (0xBE5AA4907B9D41DC, Native::BreakAllObjectFragmentBones),
        (0x209EC5DE7DC4084E, Native::BusyspinnerIsOn),
        (0xF157B2F9A70BBE46, Native::BusyspinnerOff),
        (0x9EF2F8DE152BD21C, Native::CanPedInCombatSeeTarget),
        (0x7D27C5CF626B8C34, Native::CanPedSeePedCached),
        (0x68691478FB253C6D, Native::ChalIsGoalActive),
        (0xE34E91B0CC2AE07F, Native::ClearConversationHistory),
        (0xB23102F044E65382, Native::ClearEntityLastDamageEntity),
        (0xE114E7D08D9DA933, Native::ClearFacialIdleAnimOverride),
        (0x1B6C104179335083, Native::ClearFocus),
        (0xB1AD8D7227C4DDBC, Native::ClearHdArea),
        (0xABF7260BA91C4873, Native::ClearPedBloodDamageByZone),
        (0x1033B5D5ADC38651, Native::ClearPedDamageDecalByZone),
        (0x06DF28F8E8931309, Native::ClearPedSecondaryTask),
        (0x4035EC575E89D2A4, Native::ClearRoomForEntity),
        (0x63B77273C7BEBDD1, Native::ClearSequenceTask),
        (0x619C9F34C618D436, Native::CloseSequenceTask),
        (0x72FB8748ABF848D7, Native::CountPedsInCombatWithTarget),
        (
            0xF54FF834CC94C2DF,
            Native::CountPedsInCombatWithTargetWithinRadius,
        ),
        (0x15B993B9A8320786, Native::CreateCamera),
        (0xD81D29F467466460, Native::CreateCameraWithParams),
        (0xCCDFF9A55E50E9F7, Native::CreateItemset),
        (0xA8D551A92D36E5F4, Native::CreateNewScriptedConversation),
        (0xA839634604BFA34C, Native::CreateTrackedPoint),
        (0x2ED60EF9A6090A3E, Native::CreateVolumeAggregate),
        (0x7DA68AEDA8F87B28, Native::DatabindingReadInt),
        (0x4CD9D3A92239CA2A, Native::DeactivateAudioSlowmoMode),
        (0xF85AE000CC47E5D3, Native::DeactivateInteriorEntitySet),
        (0xCB9B2320262E3240, Native::DecorExistOn),
        (0x8E544E68210C0E4F, Native::DecorGetBool),
        (0x889D0264BB249D8D, Native::DecorGetInt),
        (0x3F960D8D8DCAAD87, Native::DecorIsRegisteredAsType),
        (0xB1C3C94CF4DAC29B, Native::DecorRegister),
        (0x85F775E2D4580A78, Native::DecorRemove),
        (0x64E3C88D01D91B9F, Native::DecorSetBool),
        (0xAD59F6F01770B280, Native::DecorSetInt),
        (0x00850203F98E3E5C, Native::DecorSetString),
        (0x7A0E80085CEDF5EC, Native::DeleteAllTrains),
        (0x42E65B68B32C7387, Native::DeleteEntity),
        (0x9551F511A302F0F2, Native::DeleteIncident),
        (0xF8174A8FF2C9CF04, Native::DeleteMissionTrain),
        (0x78DD3D9C6CE6EBD9, Native::DeleteObject),
        (0x066C9A3A33F10EBF, Native::DeletePed),
        (0x73B58F071DF56F62, Native::DeleteVehicle),
        (0xA3B9C5ACBC079810, Native::DeleteVolume),
        (0x2802AEBAB1981F49, Native::DestroyCam),
        (0xEFAB646D8ED43960, Native::DestroyItemset),
        (0xEF6070E3C85A66DD, Native::DestroyTrackedPoint),
        (0x14AA6AA9FA4BE224, Native::DetachCam),
        (0x4071352C9B321629, Native::DetachEntity),
        (0xF863094301664992, Native::DisableControlAction),
        (0x5C23C2F2A366875D, Native::DisableEntitymask),
        (
            0x31DD415D8CC3782B,
            Native::DisablePedInjuredOnGroundBehaviour,
        ),
        (0x6BF04F17565BE3E1, Native::DisablePedPainAudio),
        (0xF280EAF2AC80BB34, Native::DoesAnimDictExist),
        (0xBF7F4C4E327D05E8, Native::DoesBlipExist),
        (0x89B028FBEAC52BA8, Native::DoesCamExist),
        (0x341ECCCD9DD4E67F, Native::DoesEntityBelongToThisScript),
        (0x5650E9B5DFB780F2, Native::DoesEntityHaveDrawable),
        (0x4D5F4AE35AED4C0E, Native::DoesEntityHavePhysics),
        (0xB4ECDC66F1514F24, Native::DoesNavmeshBlockingObjectExist),
        (0x9E1770D5622A500A, Native::DoesParticleFxLoopedExist),
        (0x52BF8B2E503E358A, Native::DoesPickupExist),
        (0x0825515C26104924, Native::DoesPickupObjectExist),
        (0x0045375EEF69681D, Native::DoesPlayerVehHaveRadio),
        (0x609D7D7B5CB1768B, Native::DoesScriptWithNameHashExist),
        (0x883D2D2F45FE9C4D, Native::DoesStreamedTxdExist),
        (0x124CCD5C6D5872F4, Native::DoesVolumeExist),
        (0x03F702CB2068322B, Native::DoorSystemGetIsPhysicsLoaded),
        (0xF206D80B2D261FB3, Native::DrawLightWithRange),
        (0x1ADD715E436F420B, Native::EnableAmbientRoadPopulation),
        (0x85AB03EB0552DC21, Native::EnableEntitymask),
        (0x9808304D3EA6F829, Native::EnableStallWarningSounds),
        (0x6CC0C4A9F1ED9551, Native::EndPetrolTrailDecals),
        (0x9C0D08DD9812A586, Native::EventsUiIsPending),
        (0x0B7137C67175DC96, Native::EventsUiPopMessage),
        (0x5C72F0C5D2FA312C, Native::ExplodePedHead),
        (0xC5BC713F4A53174D, Native::FindAllAttachedCarriableEntities),
        (0xB83742EA063E97EC, Native::FixObjectFragment),
        (0xC2B0E577B36169B8, Native::ForceEntityAiAndAnimationUpdate),
        (0x0592F83B12C38952, Native::ForceInstantLegIkSetup),
        (0xEDB7D5E5DDF7BC7F, Native::ForcePedAiAndAnimationUpdate),
        (0xF4B8DDDEE91BD17F, Native::ForcePedToOpenParachute),
        (0xC690FFD52BAAB827, Native::FreeMemoryForHighQualityPhoto),
        (0x1A12B354ACB51459, Native::GetActiveVehicleMissionType),
        (0x79F684442F201E3B, Native::GetAngleBetween2dVectors),
        (0xB5C699FCE3E66C7D, Native::GetAnimalTuningBoolParam),
        (0xB0D1AE7ACC9AEE5C, Native::GetApproxFloorForPoint),
        (0x12754704D63DB404, Native::GetApproxHeightForPoint),
        (0xD6FBF21F5B371DC1, Native::GetAttributeRank),
        (0x684259FCDFE3CE68, Native::GetBlipCoords),
        (0xD560FCBB94ED0EE3, Native::GetCamCoord),
        (0xF594F09F7EFE2CD5, Native::GetCamFov),
        (0xDAB18776640694A8, Native::GetCamRot),
        (0x3C9102249E6EBDF6, Native::GetCarriableEntityState),
        (0x585CC9ED7DEB5B4A, Native::GetCgoffset),
        (0x80BB7D9E49B9049A, Native::GetClosestFirePos),
        (0x65313A107C5339A2, Native::GetClosestPointOnLine),
        (0xFAF7F6F5AD20075E, Native::GetCombatFloat),
        (0x6D512745282DD0AA, Native::GetControlHowLongAgo),
        (0xACD84A9C13C36472, Native::GetControlNormal),
        (0x13ADF63AA47B2F63, Native::GetControlUnboundNormal),
        (0x9792D3D826A18617, Native::GetControlValue),
        (0x397CA033246E825A, Native::GetCurrentLanguage),
        (0x650F4A03C4C6F56C, Native::GetCurrentPedWeaponEntityIndex),
        (
            0x76F3D6A5B7FCA811,
            Native::GetCurrentScriptedConversationLine,
        ),
        (0x6BFF5F4A3299015D, Native::GetCurrentTargetForPed),
        (0xCBD0EB0DF539864D, Native::GetCurrWeatherState),
        (
            0xC4007492FEC69C85,
            Native::GetDiscoverableNameHashAndTypeForEntity,
        ),
        (0x75A99B7EA928EC77, Native::GetEntityAttachedTo),
        (0x3893EDB145357016, Native::GetEntityBoneIndexByName),
        (0xBB8B4C8AD6921437, Native::GetEntityHeight),
        (0xD56B797C20DBF2F3, Native::GetEntityLodDist),
        (0xF47CF152597E83EE, Native::GetEntityPlayerIsFreeAimingAt),
        (0x492847A4521D779D, Native::GetEntityPopulationType),
        (0xC02617CEB5883C08, Native::GetEntitySubmergedLevel),
        (0x5B994B1F68096953, Native::GetEntityType),
        (0xAE9F3C41A9C67419, Native::GetEntityUprightValue),
        (0xFB7667553B540AC9, Native::GetGameplayCamRelativeHeading),
        (0x57FC07D866552144, Native::GetGameplayCamRelativePitch),
        (0x41605FF979625534, Native::GetGpsBlipRouteFound),
        (0x0A37557A444BA3C3, Native::GetGpsBlipRouteLength),
        (0x06D8E39DC72ADFD0, Native::GetHeadingFromVector2d),
        (
            0x710EF4BD4C637E9D,
            Native::GetHudScreenPositionFromWorldPosition,
        ),
        (0xF05489EDD8A5D1D3, Native::GetIndexedItemInItemset),
        (0xA3B96F8F322C9361, Native::GetInteriorAtCoords),
        (0xDE705969AFAB2E5A, Native::GetInteriorFromCollision),
        (0xA89B909E4BE89767, Native::GetInteriorFromEntity),
        (0x0EDA39AA4375D7E0, Native::GetInteriorFromPrimaryView),
        (0xC3D4FD797BAE1782, Native::GetInteriorLocationAndNamehash),
        (0x0BAB99D665EFF0E3, Native::GetIsAnimal),
        (0xBC363069F33018D4, Native::GetIsCarriableEntity),
        (0x3855BEAA4F89FCCE, Native::GetIsTaskActive),
        (0x5FF9C3A234B17417, Native::GetIsWaypointRecordingLoaded),
        (0x539FE756AA0D1C8A, Native::GetItemsetSize),
        (0x390A1492955C235D, Native::GetItemInteractionState),
        (0x6042CBD2AB795862, Native::GetJackTarget),
        (0x61E0B9FCD8284908, Native::GetKeyForEntityInRoom),
        (0x011502588BA7C4E6, Native::GetLastPedInVehicleSeat),
        (0x85DF36CC23E9EDD3, Native::GetMaxAmmo),
        (0xED6802C6E75C1611, Native::GetMeleeTargetForPed),
        (0x9AFE13AD1B3472ED, Native::GetMillisecondsPerGameMinute),
        (0x2FAB58182347222A, Native::GetModelDimensions),
        (0x3BEBAF84185F2DC2, Native::GetMusicPlaytime),
        (0x238B29D2390A3F43, Native::GetNavmeshRouteDistanceRemaining),
        (0xC7D5F0579CD17CE0, Native::GetNavmeshRouteResult),
        (0x605594B785AB7801, Native::GetNetworkTime),
        (0x06DFF16076FDC044, Native::GetNetworkTimeAccurate),
        (0x0519E1F7069E8439, Native::GetNumberOfFiresInRange),
        (0x2F1B8A9B5E1CE8E1, Native::GetNumModelsInPopulationSet),
        (0xAF1FE2180E9DF134, Native::GetNumUnlockedRadioStations),
        (
            0x1FCA5ECCE9C1DAD2,
            Native::GetOffsetFromCoordAndHeadingInWorldCoords,
        ),
        (
            0xD3651963B68394E5,
            Native::GetOffsetFromEntityGivenWorldCoords,
        ),
        (0x93E1FB3064ED723C, Native::GetPedsJacker),
        (0x1343F329C80B52A9, Native::GetPedAccuracy),
        (0x6D246732B6ED201B, Native::GetPedBlackboardScriptBool),
        (0xBACEE1485D602FF2, Native::GetPedBlackboardScriptFloat),
        (0x67070F9848E46E4C, Native::GetPedBlackboardScriptInt),
        (0xBF1794B1E83F8039, Native::GetPedBoneCoords),
        (0x41A551CEC0BD72F7, Native::GetPedBoneIndex),
        (0x03514C0A2156DBED, Native::GetPedCombatMovement),
        (0x2471D05F0626080D, Native::GetPedCombatRange),
        (0x9226B32EC3F94787, Native::GetPedDefensiveAreaPosition),
        (0x357AEC127AE82B59, Native::GetPedDesiredMoveBlendRatio),
        (0x68E5597FDCEE0EA2, Native::GetPedGrappleState),
        (0x4A74FBEAC42030DA, Native::GetPedIsBeingGrappled),
        (0xEE449C98F1661C40, Native::GetPedIsGrappling),
        (0x42615B6328A69F09, Native::GetPedLastDamageBone),
        (0xCC48EC61C1505E3A, Native::GetPedModelNameInPopulationSet),
        (0x833686498630267D, Native::GetPedParachuteState),
        (
            0xE84E1C71BD022F0F,
            Native::GetPedRelationshipGroupDefaultHash,
        ),
        (0x147B8D736C3749B2, Native::GetPedSourceOfDeath),
        (0xCEE51675E1677E84, Native::GetPedTimeOfDeath),
        (
            0xF51D11EB6C918352,
            Native::GetPedToPlayerWeaponDamageModifier,
        ),
        (0xAFFE1F6BD8DF5558, Native::GetPedWaypointProgress),
        (0x9CF4DA51AF6643AA, Native::GetPickupObject),
        (0xF4F4E615D069188D, Native::GetPlayersLastVehicle),
        (0x2DFE46C8D8A0DAA1, Native::GetPlayerPed),
        (0x3F95236C1750883B, Native::GetPlayerRadioStationIndex),
        (0x7F4740FDD1FC90FB, Native::GetRealWorldTime),
        (0xF1508EDE145A52C5, Native::GetRelationshipBetweenPeds),
        (0x14AD5039F891B91F, Native::GetRoomKeyFromEntity),
        (0x03D5C17AA6B5EFD7, Native::GetScriptedCoverPointCoords),
        (
            0x3A7999839CDE6897,
            Native::GetScriptTimeWithinFrameInMicroseconds,
        ),
        (0x29BE432D90B37A53, Native::GetSeatPedIsTryingToEnter),
        (0x01E1CACCFF56FEF3, Native::GetSequenceProgress),
        (0x8BF6DC7C2999C13C, Native::GetStatusOfSaveHighQualityPhoto),
        (0x8BF742F34D776B32, Native::GetStatusOfSortedListOperation),
        (0xC334E8DAB5C258B3, Native::GetStatusOfTakeHighQualityPhoto),
        (0xE81CA5834180DDAB, Native::GetSystemTime),
        (0x51C501E3C0CE8D01, Native::GetSystemTimeStep),
        (0x6C1D4C2C58FAC6BD, Native::GetTimecycleModifierIndex),
        (0xE2B9000F5D3903FC, Native::GetTimeDifference),
        (0xB3246CD32F04F6C5, Native::GetTrainCarriage),
        (0x33E332430C7D36D3, Native::GetTransportConfigFlag),
        (0xEA19D1F9563AA0E3, Native::GetVehicleMaxNumberOfPassengers),
        (0x00C5E83C65A878C9, Native::GetVehicleModelNumberOfSeats),
        (0xDB211E0471728D00, Native::GetVehicleNodePosition),
        (0x8832864DA60C0E9A, Native::GetVehicleNumberOfPassengers),
        (0x613CF8BE307985DC, Native::GetVehicleTrailerVehicle),
        (0x03991EA667DB3007, Native::GetVehicleWaypointProgress),
        (0x7461A442BE949D53, Native::GetVehicleWaypointTargetPoint),
        (0xC59D079908F0FFFE, Native::GetVolumeCoords),
        (0xBA0A7DFD4CC59FBC, Native::GetVolumeLockRequestStatus),
        (0xEB76EEDDE798A436, Native::GetVolumeRotation),
        (0xBE922981C1D5DA4D, Native::GetVolumeScale),
        (0x789C1B685A4896FA, Native::GetWaypointDistanceAlongRoute),
        (0xAE6600DA1235EB35, Native::GetWeapontypeGroup),
        (0xCB97E35A7D305AF1, Native::GetWorldPositionOfEntityBone),
        (0xFF64BF35D8009017, Native::HasAnimDictLoaded),
        (0xBFA0B5F8A7AE33B7, Native::HasAnimEventFired),
        (0x30BEE7EB3EAC1A43, Native::HasBulletImpactedInArea),
        (0x25E33C4DE0DC2949, Native::HasClipSetLoaded),
        (0xAD4630A3414E9FF6, Native::HasCollisionLoadedAroundEntity),
        (0xEC63BA54940423B9, Native::HasCollisionLoadedAroundPosition),
        (0x7F32DC598C4489C7, Native::HasEntityBeenDamagedByAnyObject),
        (0xD2AD278166CB163B, Native::HasEntityBeenDamagedByAnyPed),
        (0x219A3BDC96A283D9, Native::HasEntityBeenDamagedByAnyVehicle),
        (0xEEBC537984918413, Native::HasEntityBeenDamagedByEntity),
        (0x38B06F0020E78AE1, Native::HasEntityCollidedWithAnything),
        (
            0xA1E703CED8FE2FE2,
            Native::HasInstantFillVehiclePopulationFinished,
        ),
        (0x5E332FCB7AB4364E, Native::HasMotionTypeAssetLoaded),
        (0x6EC70A299A448D0D, Native::HasNamedPtfxAssetLoaded),
        (0xB633BC1D754048F3, Native::HasObjectBeenBroken),
        (0xEAF6001B418DA6E2, Native::HasStreamedTxdLoaded),
        (0xB436EC3746CA0CEA, Native::HasVehicleAssetLoaded),
        (0xF06B837EB8A6338C, Native::InstantlyFillPedPopulation),
        (0xCFD94ED0E00FF24B, Native::InstantlyFillVehiclePopulation),
        (0x46F61F889670BA90, Native::IsAimCamActive),
        (0x95D3C0006CD3D2F6, Native::IsAmbientSpeechDisabled),
        (0x66F840526F8D374B, Native::IsAmbientSpeechPlaying),
        (0x4DAD90609788D24D, Native::IsAnyHostilePedNearPoint),
        (0xA05C61368D6F8DCA, Native::IsAnySpeechPlaying),
        (0x788D286139AD02CF, Native::IsBulletInArea),
        (0xE7EF47199C103381, Native::IsCamActive),
        (0x55E842D4A87070E3, Native::IsCamInterpolating),
        (0x3AC92C60BBEA0759, Native::IsCamRendering),
        (0x28CDFEA6D114BFD4, Native::IsCamShaking),
        (0xAE81DA4D0D6EC694, Native::IsCollisionMarkedOutside),
        (0xE224B6D0A7FBE8EF, Native::IsControlJustPressed),
        (0x62C7BE19AF06BFDA, Native::IsControlJustReleased),
        (0x6A8DA5B50C5DE432, Native::IsControlPressed),
        (0x0C7788229B711C18, Native::IsControlReleased),
        (0xEEBA5EB63ACE1175, Native::IsDoorClosed),
        (0x5C8A0210F5D85AB9, Native::IsEntityAnObject),
        (0x40A63F48119529C5, Native::IsEntityAttached),
        (0x870FE54CCF93E09E, Native::IsEntityAttachedToAnyObject),
        (0x12D3576537BEEAC2, Native::IsEntityAttachedToAnyPed),
        (0xD18C98B6ED2091F2, Native::IsEntityAttachedToAnyVehicle),
        (0x6B68FAC1EAB5C3AD, Native::IsEntityAttachedToEntity),
        (0xFD16B8E7A1A7CBD9, Native::IsEntityAtCoord),
        (0x7C85D8093FA80FD4, Native::IsEntityAtEntity),
        (0xB24B442EEC7E6F09, Native::IsEntityAMissionEntity),
        (0xD225B15A307E896E, Native::IsEntityAPed),
        (0xA03313B33C26950B, Native::IsEntityAVehicle),
        (0xB68DFF497791C813, Native::IsEntityInAir),
        (0xF5E9E6C1F3D9CB3B, Native::IsEntityInArea),
        (0x53BB98DC221A3EDA, Native::IsEntityInWater),
        (0x7B9BA9DBEBFE7717, Native::IsEntityOccluded),
        (0x272487E09EC3EA2A, Native::IsEntityOnScreen),
        (0x593B6EB7211B62A3, Native::IsEntityPlayingAnim),
        (0x5F09479E79B97520, Native::IsEntityStatic),
        (0xB3C37BDC65DCFB59, Native::IsEntityTouchingEntity),
        (0x21468974D51C1437, Native::IsEntityTouchingModel),
        (0x2B04D9A709095027, Native::IsEntityUpright),
        (0xBE5526B5EF621C25, Native::IsEntityUpsidedown),
        (0x1880CDE50DEC38DB, Native::IsEntityVisibleToScript),
        (0x23CEEE22A1E33D17, Native::IsEntityWaitingForWorldCollision),
        (0x0B5C14A87F22334D, Native::IsEntryPointForSeatClear),
        (0x4005500F26917D51, Native::IsExplosionActiveInArea),
        (0xEC5DA52C7C6E45BC, Native::IsExplosionInArea),
        (0x27D3446F29D227B9, Native::IsExplosionInSphere),
        (0xB4913DED09CECB3A, Native::IsFirstPersonAimCamActive),
        (0xE391F2AC5DB3E2CB, Native::IsFirstPersonCameraActive),
        (0x02FB2A5D701F2DB0, Native::IsGameplayCamLookingBehind),
        (0xB7CB1BED799F158E, Native::IsGameplayCamRendering),
        (0x5F5B241015B3A0B5, Native::IsGameplayCamShaking),
        (
            0x01333AB0F11C0F28,
            Native::IsInstantlyFillPedPopulationFinished,
        ),
        (0xEDA0A7BDCD7EF35D, Native::IsInteriorEntitySetActive),
        (0x2BA240376BEA9F2D, Native::IsInteriorReady),
        (0x138F8EF9DAEDBE35, Native::IsInterpolatingFromScriptCams),
        (0x82BEAB87BC5462A5, Native::IsInterpolatingToScriptCams),
        (0xEF42C48328864646, Native::IsIplActiveHash),
        (0xAC10A3892CF89A2E, Native::IsItemsetValid),
        (0xED7FFEF28849EDAC, Native::IsLookInverted),
        (0x6AB078F6E00BBE28, Native::IsMapEntityPinned),
        (0xA4B4E78B991B640A, Native::IsMissionNewsStoryUnlocked),
        (0x8E930071290C4928, Native::IsModelInCdimage),
        (0xFE6656C62B279C93, Native::IsMoveBlendRatioRunning),
        (0x0567EB1DDB5D528B, Native::IsMoveBlendRatioSprinting),
        (0xC06F9D5A07EC3819, Native::IsNavmeshLoadedInArea),
        (0x7D37D33C55ECA06B, Native::IsPedActiveInScenario),
        (0xF5C1568E3496F097, Native::IsPedArmed),
        (0xBA0129776F5F60C5, Native::IsPedBeingArrested),
        (0x20E676EC65B6801D, Native::IsPedBeingJacked),
        (0x2163A20D79C4DC10, Native::IsPedBeingStealthKilled),
        (0x4BEC7117B045331C, Native::IsPedBeingStunned),
        (0x2BD74AAD0D65E791, Native::IsPedCarryingWeapon),
        (0x436EF97A8B1AA64C, Native::IsPedCuffed),
        (0xBABEDDB8459C2601, Native::IsPedDefensiveAreaActive),
        (0x901064EEAAD847DB, Native::IsPedDiving),
        (0xE4070D404D3F7933, Native::IsPedDoingDriveby),
        (0x06D92CB2E2B94BE8, Native::IsPedEnteringAnyTransport),
        (0xF403FF699E619C67, Native::IsPedEnteringTransport),
        (0x91EFA767BEB9BE3D, Native::IsPedEvasiveDiving),
        (0xFF376882F3C34D19, Native::IsPedExitingScenario),
        (0x9FEA8FB799F9C643, Native::IsPedExitingTransport),
        (0xF5ABA55C28E9B624, Native::IsPedFacingPed),
        (0x0E3B205C046D5EFD, Native::IsPedFalling),
        (0x79213F09C1A6D2FB, Native::IsPedFallingOver),
        (0xC7E07B7D44331FF4, Native::IsPedFleeing),
        (0xA8DDB87144F9D4D4, Native::IsPedGettingIntoAVehicle),
        (0x0D0FF113D58B1E2A, Native::IsPedGettingUp),
        (0xC81A652A609A243A, Native::IsPedGoingIntoCover),
        (0x566D8862467FF9E2, Native::IsPedHuman),
        (0x9959D871B7A60E03, Native::IsPedInCombat),
        (0xE70BFDF3FB616C80, Native::IsPedInCurrentConversation),
        (0xE152AEA6B1DF64D3, Native::IsPedInMeleeCombat),
        (0xF0E3EDFF82317425, Native::IsPedInParachuteFreeFall),
        (0xD91829BF21492ADE, Native::IsPedInWrithe),
        (0xE2049E25B51B006E, Native::IsPedJacking),
        (0xDFBB49C9BCC22001, Native::IsPedJumpingOutOfVehicle),
        (0x8B7745B99260A055, Native::IsPedMale),
        (0xCA75A408362AA4E5, Native::IsPedModel),
        (0x4C80A64DFE011982, Native::IsPedOnFoot),
        (0xA650C44D13A0991B, Native::IsPedOnSpecificVehicle),
        (0x8671A054988DD514, Native::IsPedOnVehicle),
        (0x0667F0282335E6E2, Native::IsPedPerformingMeleeAction),
        (0x273014C35F437051, Native::IsPedReadyToRender),
        (0x739BA6AEDB4EFF39, Native::IsPedReloading),
        (0x8A378F979DA488B2, Native::IsPedRespondingToEvent),
        (0xBCC0D32988ADA440, Native::IsPedRespondingToThreat),
        (0x32F80E5ECB9E97D7, Native::IsPedShooting),
        (0x124601077D955A79, Native::IsPedSittingInAnyVehicle),
        (0x86DCF03D57F755E2, Native::IsPedSittingInVehicle),
        (0x0B475DEBACF6BB09, Native::IsPedStopped),
        (0xD21B81F61BA480DD, Native::IsPedStrafing),
        (0xED6A4B3D621CD89C, Native::IsPedSwimming),
        (0xAC66D0CB3FDB7965, Native::IsPedSwimmingUnderWater),
        (0x201A0973BB2D72A2, Native::IsPedTryingToEnterALockedVehicle),
        (0x2F7A08BAFF18CB97, Native::IsPedUsingActionMode),
        (0xA837DD93CB2953EE, Native::IsPedUsingScenarioHash),
        (0x0A8CF4A1EE838F2E, Native::IsPedVaulting),
        (0x0D0D98B647F35D6B, Native::IsPedWeaponReadyToShoot),
        (0xB41E31626C906982, Native::IsPlayerFreeAiming),
        (0x978EC2DA73983EE3, Native::IsPlayerFreeAimingAtEntity),
        (0xF06CA07CB9FA3991, Native::IsPlayerTargettingAnything),
        (0xE9977585D8076023, Native::IsPlayerTargettingEntity),
        (0x77C1B37ED58F4517, Native::IsPointInAngledArea),
        (0xEF3A3F140DA958AD, Native::IsPointInVolume),
        (0x020376BEFA4FF9E1, Native::IsProjectileInArea),
        (0x1EBDCA38FB69A046, Native::IsProjectileTypeInArea),
        (0x26129B3B0AE36455, Native::IsProjectileTypeWithinDistance),
        (0xB5DEB19A5EAE58C6, Native::IsRadioRetuning),
        (0x005D10DBF313339C, Native::IsScreenFadingIn),
        (0x184772FFFD0C6410, Native::IsScreenFadingOut),
        (0x858898C820F2AB41, Native::IsScriptedConversationLoaded),
        (0xD099E30AE1338986, Native::IsScriptedConversationPlaying),
        (0x338F7B0B33655E72, Native::IsScriptedSpeechPlaying),
        (0x05D67639D16BE4A0, Native::IsSphereVisible),
        (0xA48BC4EA86630383, Native::IsThisModelABoat),
        (0x3E120E8B03F73707, Native::IsThisModelATrain),
        (0x27059BE8B91651C9, Native::IsThreadActive),
        (0x1CF8044161B109EA, Native::IsThreadExitRequested),
        (0xEA604B72344FA945, Native::IsTrackedPointVisible),
        (0xA6086093FE83E4CE, Native::IsValidInterior),
        (0xC3856EF8851E6EEB, Native::IsVehicleDoorFullyOpen),
        (0x03F9F3B7C0AFD657, Native::IsVehicleInBurnout),
        (0x385DDBAAFFBA5AB1, Native::IsVehicleModel),
        (0x0B0F4C34A7D65FD5, Native::IsVehicleNodeIdValid),
        (0x6C6AFC3AE54568AC, Native::IsVehicleStuckTimerUp),
        (0xC1FA4ED3F186EF59, Native::IsVehicleWindowIntact),
        (0xC23A649B1FC4C0D2, Native::IsWaypointPlaybackGoingOnForPed),
        (0xCE1125492239B0A1, Native::IsWeaponPistol),
        (0xA57DCD443DED0E2F, Native::IsWeaponRevolver),
        (0x81403BDFF57DCE84, Native::IsWeaponRifle),
        (0xB1316A2A38AC79E8, Native::IsWeaponShotgun),
        (0x83D657BEBA443458, Native::KnockPedOffVehicle),
        (0x1C49648FC78528B6, Native::LoadSceneStart),
        (0xD6F67CB29840312D, Native::MakeObjectNotCarriable),
        (0x1AFD2C98310B39A2, Native::MakePedDropWeapon),
        (0x5DBFBFC6CB70DEE3, Native::NavmeshRequestPath),
        (0x7B86339EA7F31BBC, Native::NetworkCanBail),
        (0x8B21E109D57EED56, Native::NetworkCheckAccessAndAlertIfFail),
        (0xDA9EFD8793F1D1FE, Native::NetworkGetPlayerIndexFromPed),
        (
            0x9616ACA1D6EF9966,
            Native::NetworkGetThisScriptIsNetworkScript,
        ),
        (0x766B9DF8ECAC0781, Native::NetworkHasAgeRestrictions),
        (0x19F9E54A7C32665E, Native::NetworkIsHostOfThisScript),
        (0x968C1ECA47202CF2, Native::NetworkIsPlayerActive),
        (0x4834287BC35A7093, Native::NetworkIsPlayerAParticipant),
        (0xA1256E98DAA5A109, Native::NetworkIsPlayerIndexValid),
        (
            0x7A229EFFC2F1539C,
            Native::NetworkSetScriptIsSafeForNetworkGame,
        ),
        (0xC7A904DF8538ADEF, Native::NetworkSetScriptReadyForEvents),
        (0xDABC8A2006B5F2A4, Native::NetworkSpawnConfigSetFlags),
        (
            0x0951D0CBA6A88866,
            Native::NetworkSpawnConfigSetGroundToRootOffset,
        ),
        (0x84673F72F9F7CD90, Native::NetworkSpawnConfigSetTuningFloat),
        (0x5662B4D94D52A2D6, Native::NetworkTryAccessTunableBoolHash),
        (0xC98E688B5DA1FF94, Native::NetworkTryAccessTunableIntHash),
        (0x0E606D855241B7F6, Native::OnlyCleanUpObjectWhenOutOfRange),
        (0xD9461ED4177AB5BC, Native::OpenSequenceTask),
        (0x2B9FD3899FC53CA0, Native::ParseddataIsFileLoaded),
        (0x9328D4ED7ACF5288, Native::PauseScriptedConversation),
        (0x37863328D6A1C331, Native::PedHasUseScenarioTask),
        (0x75B661AD90CF97DA, Native::PinClosestMapEntity),
        (0x4097FE9742C2CC15, Native::PinInteriorInMemory),
        (0x6188D2D66A786EC4, Native::PlaceEntityOnGroundProperly),
        (0x5363FF121E19A357, Native::PlayFacialAnim),
        (0xE3C5BF3D6B74C6CB, Native::PointCamAtCoord),
        (0xF8B2C59E03D79819, Native::PointCamAtEntity),
        (
            0x91D6BFDC6D5104A0,
            Native::PreventCollectionOfPortablePickup,
        ),
        (
            0x778CB5815BD120E1,
            Native::QueueOperationToCreateSortedListOfPhotos,
        ),
        (0x05CB045DD0DA2651, Native::RegisterTarget),
        (0xD546F23B2B85E973, Native::RemoveAllShockingEvents),
        (0xAC7B6F4BEE778C22, Native::RemoveAllShockingEventsOfType),
        (0xAC5CC2B9B89CEBAF, Native::RemoveAnimDict),
        (0xB8555AB50D3C3625, Native::RemoveBlip),
        (0x1183290F7E805E4E, Native::RemoveClipSet),
        (0xC276E8EA51D7836D, Native::RemoveCoverPoint),
        (0xD14F4477B658DFAA, Native::RemoveDecal),
        (0x1FFECEBF04768D45, Native::RemoveDecalsFromObject),
        (0xFD6FD4BF7921A605, Native::RemoveDecalsInRange),
        (0x797223A4B608AE09, Native::RemoveDispatchSpawnBlockingArea),
        (0x3BE0D15FE714B730, Native::RemoveEntityFromAudioMixGroup),
        (0x4BD623DB3A455BCD, Native::RemoveFromItemset),
        (0x4BFEB469A5C1A308, Native::RemoveIplHash),
        (0x61E37E5D0DF7997D, Native::RemoveNamedPtfxAsset),
        (0x6A6A83F1B9C66587, Native::RemoveNavmeshBlockingObject),
        (0x359DC497784A6FA1, Native::RemoveParticleFxInRange),
        (0xEF8BAF568B2B1FD7, Native::RemovePedDefensiveArea),
        (0x5132D54DCD772753, Native::RemovePickup),
        (0x54C6C25D4945DBBB, Native::RemoveRelationshipGroup),
        (0x756D65B62C8BFE28, Native::RemoveScenarioBlockingAreas),
        (0xAC5CBAA61744C33D, Native::RemoveShockingEvent),
        (
            0x9ADBDF3A24DB6FDE,
            Native::RemoveShockingEventSpawnBlockingAreas,
        ),
        (0xFC04985D630E7C93, Native::RemoveVegModifierSphere),
        (0xA4C70A527775B198, Native::RemoveVehicleAsset),
        (0x5E3DA23700E474B5, Native::RemoveWaypointRecording),
        (0x1B6BD1B0CCD7EE98, Native::RenderScriptCams),
        (
            0xAF2E76B07C5728E9,
            Native::RequestAdditionalCollisionAtCoord,
        ),
        (0xCDE06B4B579D5D52, Native::RequestAnimDict),
        (0x857DFED91089EE4A, Native::RequestClipSet),
        (0x85651925A68983A5, Native::RequestIplHash),
        (0x43F2B1700D4DCAC4, Native::RequestNamedPtfxAsset),
        (0xB9F054C57E5EA7EE, Native::RequestVehicleAsset),
        (0x742DDCA87B47E108, Native::RequestVehicleHighDetailModel),
        (0x4D84A86D611049D1, Native::RequestWaypointRecording),
        (0x9388A28D14C34CC7, Native::ResetMinimapFow),
        (0x0818D210D8B4C254, Native::ResetParticleFxOverride),
        (0x9572274444721730, Native::ResetPedLastVehicle),
        (0x4D8B7D649E5D1135, Native::ResetPlayerInputGait),
        (0x70827749DCD674B9, Native::ResetVehicleStuckTimer),
        (0xE7E736536514D7A2, Native::RestartScriptedConversation),
        (0xA0E940A3A429E98C, Native::RetainEntityInInterior),
        (0x773266317275327C, Native::ReviveInjuredPed),
        (
            0xA1F17A1773FC3294,
            Native::ScriptOverrideEntityLootTablePermanent,
        ),
        (
            0x817C8283C31C04E9,
            Native::ScriptThreadIteratorGetNextThreadId,
        ),
        (0x232797B2C6C7D147, Native::ScriptThreadIteratorReset),
        (
            0x106F150ABF9EC807,
            Native::SetActivateObjectPhysicsAsSoonAsItIsUnfrozen,
        ),
        (
            0x17B625E9A259AFF0,
            Native::SetAirDragMultiplierForPlayersVehicle,
        ),
        (0x9827464987FCF387, Native::SetAllowAnyWeaponDrop),
        (0x775FD3DBC2A69191, Native::SetAllVehicleGeneratorsActive),
        (0xAFF7A1B9425F81A6, Native::SetAmbientZoneState),
        (0x29A34B68232D56CB, Native::SetAmmoInClip),
        (0x05A68E78600E1FBD, Native::SetAnimalTuningBoolParam),
        (0x8688DBB03425DD37, Native::SetAnimalTuningFloatParam),
        (0xA2B82B1AA25ED1FD, Native::SetAttributeBaseRank),
        (0xE43D4BA6F6C22A5C, Native::SetBlipNameToPlayerName),
        (0xF812ADA38B08B2CD, Native::SetBlipSprite),
        (
            0xBB7A09AC66EE0B5D,
            Native::SetBlockingOfNonTemporaryEventsForAmbientPedsThisFrame,
        ),
        (0xFA46D9A65154FBB0, Native::SetBoatAnchor),
        (0xAAF295601CD9EACD, Native::SetBoatLowLodAnchorDistance),
        (
            0xFA65C858D7988E0C,
            Native::SetBoatRemainsAnchoredWhilePlayerIsDriver,
        ),
        (0x5FEE15E29D592CE8, Native::SetBoatSinksWhenWrecked),
        (0x9EC7FF3778D6A435, Native::SetCamActive),
        (0x783E537074EA51D6, Native::SetCamActiveWithInterp),
        (0x59FFED67E470C31A, Native::SetCamControlsMiniMapHeading),
        (0x09CFDEEEA1CD7E84, Native::SetCamFarClip),
        (0x77262BD6D89991A6, Native::SetCamFov),
        (0x9BE7E061BA0276EC, Native::SetCamMotionBlurStrength),
        (0x8D59EC9B56DBFD7D, Native::SetCamNearClip),
        (0x47C2B2F55B844000, Native::SetCamParams),
        (0x12BF570B582320B2, Native::SetCanAdjustGroundClearance),
        (0x057706287F9B98BB, Native::SetCanAutoVaultOnEntity),
        (0xF706C3B3DB512D59, Native::SetCanClimbOnEntity),
        (0xBE1267E300BE4B4E, Native::SetCombatFloat),
        (0xECA72F2AB74C7793, Native::SetControlShake),
        (0x045C4FA1175DA798, Native::SetControlValueNextFrame),
        (0x8794E410D8CADCC5, Native::SetCorpseRagdollFriction),
        (0x3D3C62558A3AA67C, Native::SetCurrentPedVehicleWeapon),
        (0x5E2192A205C1C357, Native::SetCurrWeatherState),
        (
            0xE5A04550431A6AC8,
            Native::SetCutscenesWeaponFlashlightOnThisFrame,
        ),
        (0x3224705B751D067E, Native::SetDecisionMaker),
        (0x7C7049199463A3C7, Native::SetDecisionMakerToDefault),
        (0x9DF182A4A313E57B, Native::SetDisableBreaking),
        (0xDE3E9304FE45C512, Native::SetDisableFragDamage),
        (0x2646BDFDE8E92878, Native::SetDisableSuperdummy),
        (
            0x36FC48F69C23E0DD,
            Native::SetDontAllowPlayerToEnterVehicleIfLockedForPlayer,
        ),
        (0xBDD07FB3F7E04629, Native::SetDoorAllowedToBeBrokenOff),
        (0xFBD03A3C4E6A0057, Native::SetDriverAbility),
        (0x35EFB1C358CE09F7, Native::SetDriverAggressiveness),
        (0xF15B4D68212A50A5, Native::SetDriverRacingModifier),
        (0x82CE26F7A3647B42, Native::SetDriveTaskCruiseSpeed),
        (0x827750982531E41C, Native::SetDriveTaskDrivingStyle),
        (0xA3A703D13AD1F07A, Native::SetEnableBoundAnkles),
        (0x2A9ABD0520E5074A, Native::SetEnableHandcuffs),
        (0x20D901CF8C0E1B09, Native::SetEnableVehicleSlipstreaming),
        (0xE9D4698BB68E2D07, Native::SetEntityAsNoLongerNeeded),
        (0x46F179E0F2F92ADD, Native::SetEntityCanBeDamaged),
        (
            0x79B61FEAF10E504E,
            Native::SetEntityCanBeDamagedByRelationshipGroup,
        ),
        (0xD7B2F04892F60CD1, Native::SetEntityCanBeTargetedWithoutLos),
        (0x09931CBB0403BB8C, Native::SetEntityDynamic),
        (0xBB34DE76F5A2E8F3, Native::SetEntityIsTargetPriority),
        (0x12B7F8D164611CE5, Native::SetEntityLoadCollisionFlag),
        (0x58378840A04BF80F, Native::SetEntityLodDist),
        (0x7C4165E239B1A688, Native::SetEntityNoweapondecals),
        (0x7DDC3C721FC840F9, Native::SetEntityNoCollisionEntity),
        (0xCF6A2BCFB8CA6797, Native::SetEntityOnlyDamagedByPlayer),
        (
            0x0F522EFB93E0955D,
            Native::SetEntityOnlyDamagedByRelationshipGroup,
        ),
        (
            0x09FD360B8BF34B0C,
            Native::SetEntityShouldFreezeWaitingOnCollision,
        ),
        (0x70B42CF66AA5122A, Native::SetFocusEntity),
        (0x99BABF1DDA091077, Native::SetFocusPosAndVel),
        (0x791B61620AC7F7E6, Native::SetForceObjectThisFrame),
        (
            0xE1E235938071D4EC,
            Native::SetForceVehicleEngineDamageByBullet,
        ),
        (0x3B5BB7C7A8F1CA0A, Native::SetGameplayCamShakeAmplitude),
        (0xD74E21B50513F772, Native::SetGamePaused),
        (0x05CA34B247746FA5, Native::SetHdArea),
        (0x903113263CD8863E, Native::SetIkTarget),
        (0x11D6124E121B891A, Native::SetInputExclusive),
        (0xFE4B3F689A960CE5, Native::SetLootingFlag),
        (0xA99134918CCB7BFD, Native::SetMinimapFowRevealCoordinate),
        (0xD392D44633276DE6, Native::SetMountedWeaponTarget),
        (0x55FC706AA347CEA9, Native::SetNoLoadingScreen),
        (0x34C22E2DB27629F8, Native::SetObjectAllowLowLodBuoyancy),
        (0xA45A5C19C51DD214, Native::SetObjectAsNoLongerNeeded),
        (0x309B4C55880CC0D3, Native::SetObjectForceVehiclesToAvoid),
        (0x218206F00920916F, Native::SetObjectPhysicsParams),
        (
            0xAAEF5A2D1490E564,
            Native::SetObjectTakesDamageFromCollidingWithBuildings,
        ),
        (0xF0A5027E758C6E96, Native::SetObjectTargettable),
        (0xACDB2FCC68E25FFA, Native::SetObjectTintIndex),
        (0xF0738B2F5AC37282, Native::SetParticleFxBulletImpactScale),
        (0xDCB08FAB77879189, Native::SetParticleFxLoopedAlpha),
        (0x25F5285564FB2B8E, Native::SetParticleFxLoopedFarClipDist),
        (0x36B017C42C5B56A0, Native::SetParticleFxLoopedOffsets),
        (0x672F6C48E561E3F2, Native::SetParticleFxLoopedScale),
        (0x58FD9315175CA6C7, Native::SetParticleFxNonLoopedAlpha),
        (0x9A885CA49F47A412, Native::SetParticleFxNonLoopedColour),
        (0x6163816A418EE5E9, Native::SetParticleFxOverride),
        (0xC9AB631CDA6A22BD, Native::SetPedAsNoLongerNeeded),
        (0xEC4B37BE93C4B292, Native::SetPedCanArmIk),
        (0x067870A89C73FC4F, Native::SetPedCanBeTargetedWhenInjured),
        (0xD3AACF233EE3E7F6, Native::SetPedCanHeadIk),
        (0x66DA58F19C8C2ECB, Native::SetPedCanPlayAmbientAnims),
        (0xEADAB8BFF14FA7A2, Native::SetPedCanPlayAmbientBaseAnims),
        (0xCDFA7FDB450DF3AB, Native::SetPedCanPlayGestureAnims),
        (
            0xF9BCB98713B97913,
            Native::SetPedCanUseAutoConversationLookat,
        ),
        (0x65042FA8B2635EFF, Native::SetPedCombatMovement),
        (0x4DC1B684C39F98B8, Native::SetPedCombatRange),
        (0x0212658FF8DA5B33, Native::SetPedCurrentWeaponVisible),
        (0xC5B50052BEC39389, Native::SetPedDefensiveAreaDirection),
        (0x7EBB327E03C24663, Native::SetPedDefensiveAreaVolume),
        (0xD557018F55A58131, Native::SetPedDesiredHeading),
        (0x5ED52756653A880A, Native::SetPedFiringPattern),
        (0x837128368F5D2EEC, Native::SetPedFleeAttributes),
        (0x139430C3F4224726, Native::SetPedGroupMemberPassengerIndex),
        (0x2291AF73CC59F274, Native::SetPedIsIgnoredByAutoOpenDoors),
        (0xF3E72068519FFBED, Native::SetPedLassoHogtieFlag),
        (0x900601423C690A47, Native::SetPedLegIkMode),
        (0xBCFAC802777927C5, Native::SetPedOffTransportSeat),
        (
            0xAE786617524C0DF9,
            Native::SetPedRelationshipGroupDefaultHash,
        ),
        (0x66F8AD239EB25FDD, Native::SetPedShootRate),
        (
            0x81C4E1157FDF6D4F,
            Native::SetPedShouldPlayCombatScenarioExit,
        ),
        (
            0x1F7B846F1396CA14,
            Native::SetPedShouldPlayDirectedNormalScenarioExit,
        ),
        (
            0xFE2D22B89D0252A1,
            Native::SetPedShouldPlayEmotionalScenarioExit,
        ),
        (0x13CCE58F11127050, Native::SetPedShouldPlayFleeScenarioExit),
        (
            0xADDBC5CF0E3FC5AC,
            Native::SetPedShouldPlayImmediateScenarioExit,
        ),
        (
            0xB0D524675C56D663,
            Native::SetPedShouldPlayNormalScenarioExit,
        ),
        (
            0x6D68EE83B9C7FCBD,
            Native::SetPedShouldPlayQuickScenarioExit,
        ),
        (0x67DC25B5F8FC46F8, Native::SetPedTargetLossResponse),
        (0x1F04AC9828A5330A, Native::SetPedUsingActionMode),
        (0xF84ACFE64AB7A1B6, Native::SetPedWetnessEnabledThisFrame),
        (0x2DA8E55FBB349BB8, Native::SetPedWetnessHeight),
        (0x895CEAF912BFC7FF, Native::SetPlayerModel),
        (0x7E33202D1FBB8210, Native::SetPlayerSimulateAiming),
        (0xE374C7EB303387C6, Native::SetScriptGfxDrawOrder),
        (
            0x9837C9E1AF8DC5EA,
            Native::SetScriptWithNameHashAsNoLongerNeeded,
        ),
        (0x5BE1B518A738F30C, Native::SetSequenceToRepeat),
        (0x089D534D7DCD0C82, Native::SetStreamedTxdAsNoLongerNeeded),
        (0xC9F2CE183399A553, Native::SetTaskVehicleChaseBehaviorFlag),
        (
            0x5341B1229C649BD0,
            Native::SetTaskVehicleChaseIdealPursuitDistance,
        ),
        (0xD72A98A81AAF321E, Native::SetTextRenderId),
        (0x860915E7CDEAC891, Native::SetThisScriptCanBePaused),
        (0x0D120D5EBD49A211, Native::SetThisThreadPriority),
        (0x3AB3C0C80248B363, Native::SetTimecycleModifierStrength),
        (0xBFB2B0D309025C2B, Native::SetTrackedPointInfo),
        (0x169486C3FEFDE14D, Native::SetTrainCruiseSpeed),
        (0x0833504420459440, Native::SetTrainSpeed),
        (
            0xDF26AA2B44938F80,
            Native::SetTransitionOutOfTimecycleModifier,
        ),
        (0x0B7E27F3006D85F6, Native::SetTransitionTimecycleModifier),
        (0xD9CCAFF54577E7DE, Native::SetTransportConfigFlag),
        (0x0598EEF1F76C2504, Native::SetVehicleAiCanUseExclusiveSeats),
        (
            0x957CF746EDBF17A6,
            Native::SetVehicleAllowHomingMissleLockon,
        ),
        (0xBE729DC69D64058B, Native::SetVehicleAsNoLongerNeeded),
        (0x4BB523E9FADAB45F, Native::SetVehicleCanBeTargetted),
        (0x457EB1302A80EF14, Native::SetVehicleDoorControl),
        (0x14CED5C3F9075DFD, Native::SetVehicleDoorLatched),
        (0xC46B9C49394640ED, Native::SetVehicleExclusiveDriver),
        (0x12C6863A44A5C057, Native::SetVehicleHasBeenOwnedByPlayer),
        (0x93A7DA1AAB7FF2C7, Native::SetVehicleIsConsideredByPlayer),
        (
            0x17C5DC7CEAB64580,
            Native::SetVehicleKeepEngineOnWhenAbandoned,
        ),
        (
            0x79114035708A6BE3,
            Native::SetVehicleLimitSpeedWhenPlayerInactive,
        ),
        (0x615133F0A0A1D4E4, Native::SetVehicleLodMultiplier),
        (0xA654094DF6368F51, Native::SetVehicleNotStealableAmbiently),
        (
            0x1F7F88DEDC5C5479,
            Native::SetVehicleStaysFrozenWhenCleanedUp,
        ),
        (0x1611B03C7B2551EE, Native::SetVehicleSteerBias),
        (
            0xB7AF8A9837B1EC7B,
            Native::SetVehicleStopInstantlyWhenPlayerInactive,
        ),
        (
            0x8654434E3B9D386C,
            Native::SetVehicleWheelsCanBreakOffWhenBlowUp,
        ),
        (0x9EA3CC21ABE47A89, Native::SetVolumeCoords),
        (0xE4A90FBE5F830E4D, Native::SetVolumeRotation),
        (0x3BF81DC25B916742, Native::SetVolumeScale),
        (0xFDF2CBC60573BE17, Native::SetWaypointOff),
        (0x2FAF2B180658430A, Native::ShakeCam),
        (0xAFADFAD6264CE4B9, Native::ShakeGameplayCam),
        (0x389F90D37989AB34, Native::ShootSingleBulletBetweenCoords),
        (0x7779252003E86281, Native::ShutdownLoadingScreen),
        (0xC3486628DBF6EAFB, Native::SimulatedRouteIsLoaded),
        (0xBDD3BCAA05F3F9C3, Native::SimulatePlayerInputGait),
        (0x71D163DA92244226, Native::SkipRadioForward),
        (
            0x859E14FF699C0194,
            Native::SkipToNextScriptedConversationLine,
        ),
        (0x6B8D5607011B5ABA, Native::SpawnpointsCancelSearch),
        (0x73BB503D59CA3EE4, Native::SpawnpointsGetNumSearchResults),
        (0x380A916FD7F381C5, Native::SpawnpointsGetSearchResult),
        (0x69FFE0A1C398AF96, Native::SpawnpointsIsSearchActive),
        (0xCD5AC2445A790414, Native::SpawnpointsIsSearchComplete),
        (0x57F5E86D0BBA2172, Native::SpawnpointsIsSearchFailed),
        (
            0x5CE1AA79C886F927,
            Native::StartExpensiveSynchronousShapeTestLosProbe,
        ),
        (0xAFB0FFCEB90DB929, Native::StartPetrolTrailDecals),
        (0x3BBFE2E701B99E9D, Native::StartShapeTestBox),
        (0x7075537FD7A862E4, Native::StartShapeTestCapsule),
        (0xC22B06F181160A27, Native::StartShapeTestLosProbe),
        (0xF608CDCF55A4837C, Native::StartShapeTestSweptSphere),
        (0x2BF15FF56800C95E, Native::StopAnimTask),
        (0x0225E7D183F9CCF4, Native::StopBringingVehicleToHalt),
        (0xCA838E0E35E4CF5C, Native::StopCamPointing),
        (0x8F99EB4F48733B4B, Native::StopCamShaking),
        (0xA1732372C73E95CF, Native::StopControlShake),
        (0x90F124F047413F35, Native::StopCurrentPlayingAmbientSpeech),
        (0x907E26F2862D0F19, Native::StopCurrentPlayingSpeech),
        (0x6F049A061F21BC2D, Native::StopGameplayCamShaking),
        (0xAADF1C2C629B28BF, Native::StopPedSpeaking),
        (
            0x30F1AEAC73838008,
            Native::StopRenderingScriptCamsUsingCatchUp,
        ),
        (0xACBAA14528621104, Native::StopScriptedConversation),
        (0xB1B1B1967B66B052, Native::SuppressShockingEventsNextFrame),
        (0x6780E0C26C46C5C8, Native::TaskAchieveHeading),
        (0xA301E31ADE02065D, Native::TaskAnimalUnalerted),
        (0xE87A8D4E0C465875, Native::TaskArrestPed),
        (0xC94D0C0D7C403E07, Native::TaskBark),
        (0xED8319C0EA379FEC, Native::TaskBoatMission),
        (0x0CA3380A0F4B08A6, Native::TaskCarriable),
        (0xCE2E6E826A593B95, Native::TaskClearDefensiveArea),
        (0x4E646976F07FB0E2, Native::TaskClearLookAt),
        (0x716F71EAC14E0161, Native::TaskCower),
        (0xD88C5E8ED0750F17, Native::TaskDriveBy),
        (0x679453DC5EB4A040, Native::TaskDuck),
        (0xB92F63573DF1AF55, Native::TaskEnterVehicle),
        (0xE43164F7A0DD6D91, Native::TaskEvasiveAnim),
        (0xA5C3D6831795AC84, Native::TaskFlyAway),
        (0x6258DFBD29303D2A, Native::TaskFlyToCoord),
        (0x0010E854B0FA91E5, Native::TaskForceMotionState),
        (0x420677642D5DF811, Native::TaskGuardAssignedDefensiveArea),
        (0x8D1C034BB5A75B85, Native::TaskGuardCurrentPosition),
        (0x865806EF0D154CE6, Native::TaskHandsUp),
        (0xC72F525F537C4E24, Native::TaskHeliChase),
        (0xF5B6A5D706FBD80F, Native::TaskKnockedOut),
        (0xC090DDB8AFB2AB20, Native::TaskLeaveAnyVehicle),
        (0x5B775F9D69A86E56, Native::TaskOpenVehicleDoor),
        (0x4F356FBD18C5D992, Native::TaskPause),
        (0x26F275C4A545C679, Native::TaskPerformSequence),
        (0x8CFDCB0F76DDE4E9, Native::TaskPerformSequenceFromProgress),
        (0xED06E9B6F696C4FC, Native::TaskRappelFromHeli),
        (0x6DF1E48F3B3CD3CE, Native::TaskReact),
        (
            0x677CE2966F2DEA9E,
            Native::TaskSetBlockingOfNonTemporaryEvents,
        ),
        (0x74AD565B6CC3F9AE, Native::TaskSetSphereDefensiveArea),
        (0x126CE6A66E641EC1, Native::TaskStandStill),
        (0xCB50C32EB2E09E03, Native::TaskStartScenarioAtPosition),
        (0xEDD6EAB0ADB4ABC9, Native::TaskStartScenarioInPlaceHash),
        (0x58D8DD25D3D753CF, Native::TaskSwapFishingBait),
        (0xF53C7A8EE2256CF5, Native::TaskTurnPedToFaceCoord),
        (0x2422C90D7BE86BE6, Native::TaskTurnToFaceClosestPed),
        (
            0x818FD74C6025E4C2,
            Native::TaskUseNearestScenarioChainToCoord,
        ),
        (
            0xC094893CA71D1F0D,
            Native::TaskUseNearestScenarioToCoordWarp,
        ),
        (0x07BB43F0BB83E161, Native::TaskVehicleAimAtCoord),
        (0xD4F74F681BE77AA6, Native::TaskVehicleAimAtPed),
        (0xA0CFDBFFF0591B48, Native::TaskVehicleEscort),
        (0xC3101D11E6A5114E, Native::TaskVehicleGotoNavmesh),
        (0x10C943219A6BD81F, Native::TaskVehicleMission),
        (0x88CE073C0F50DF55, Native::TaskVehicleMissionCoorsTarget),
        (0x0EA29A856BABAD72, Native::TaskVehicleMissionPedTarget),
        (0x9715C8B1F0C1CB16, Native::TaskVehiclePark),
        (0x2C636492AE6F8691, Native::TaskVehicleShootAtCoord),
        (0x778DEB27EF54EF84, Native::TaskVehicleShootAtPed),
        (0x4CC61ED63BD62311, Native::TaskVehicleTempAction),
        (0xE197A706FB530538, Native::TaskWalkAway),
        (0x5C5F0CEA1FABCB93, Native::TaskWanderInArea),
        (0x884D7BDB6025E978, Native::TaskWanderInVolume),
        (0x74380FC4AD815C24, Native::TaskWanderSwim),
        (0xBF15E5AD7812AD51, Native::TerminateThread),
        (0xE1CEBD1DD4CBAE05, Native::TestVerticalProbeAgainstAllWater),
        (0x38D4FA96D7A2C93A, Native::TimeSincePedLastShot),
        (0x707803B098BF90D3, Native::UncuffPed),
        (0xE8643D5FAC8C2171, Native::UnlockMinimapAngle),
        (0xDB74D23E4E9A5483, Native::UnlockMissionNewsStory),
        (0x7EB09FAAF802E5F4, Native::UnpinInterior),
        (0xC0D6F978EF6166C8, Native::UpdateNavmeshBlockingObject),
        (0x876C37CB56703502, Native::UpdateTaskHandsUpDuration),
        (0x3DCB22ED5EF24F80, Native::UseParticleFxAsset),
        (
            0xE74F4F76B292CF54,
            Native::VehicleWaypointPlaybackGetIsPaused,
        ),
        (
            0x1F5BCE28EDE0FA6C,
            Native::VehicleWaypointPlaybackOverrideSpeed,
        ),
        (0x8C99943A75B1953C, Native::VehicleWaypointPlaybackPause),
        (0x87C62B6D23FB0355, Native::VehicleWaypointPlaybackResume),
        (
            0x2D7B769CA314DA58,
            Native::VehicleWaypointPlaybackUseDefaultSpeed,
        ),
        (0x588E4FFF067FF55E, Native::WasPedKilledByStealth),
        (0xC638CB8380F71D9F, Native::WasPedKilledByTakedown),
        (0x153112DE9E89808C, Native::WasPedKnockedOut),
        (0x1F007AA6EE4B663E, Native::WasPedSkeletonUpdated),
        (0x2BC0FE348FEC8A58, Native::WaypointPlaybackGetIsPaused),
        (0x55F9012AF0CBDAB9, Native::WaypointPlaybackPause),
        (0xB3AB82D2DBB08F37, Native::WaypointPlaybackResume),
        (
            0x14471D15B8105FBF,
            Native::WaypointPlaybackStopAimingOrShooting,
        ),
        (0x4ED2F7FF9A6627CB, Native::WaypointPlaybackUseDefaultSpeed),
        (0xFE5F8DCBACBCACD3, Native::WaypointRecordingGetNumPoints),
        (0x43CC5356FFA9DD51, Native::WaypointRecordingGetSpeedAtPoint),
        (0x0C1416C020317316, Native::AddBloodPoolsForPed),
        (0x7D72588C91F2C3C0, Native::AddBoundsToAggregateVolume),
        (0xF7BDEBD95D2A5D9D, Native::AddDispatchSpawnBlockingArea),
        (0xEACAFCDC3907E032, Native::AddEntityToEntityMask),
        (
            0xCAC3F6CA6A721426,
            Native::AddEntityToEntityMaskWithIntensity,
        ),
        (0xAFC7210CE526DD54, Native::AddEntityTrackingTrails),
        (0x312C8DA5170E5A4B, Native::AddFleeTargetCoords),
        (0x9BB568019F752C95, Native::AddModelToEventMonitor),
        (0xD0DD7829E638A982, Native::AddNavmeshBlockingVolume),
        (0x84CC840F164E97AD, Native::AddPedStayOutVolume),
        (0x65D1A91527F0506E, Native::AddPropSetForVehicle),
        (0x57744004EC6DEFA2, Native::AddPropToMinimap),
        (0x6E0032647BD3336B, Native::AnimpostfxGetStackhash),
        (0x651F95D81107C58A, Native::AnimpostfxIsStackhashPlaying),
        (0x4750A74C6472A2B3, Native::AnimpostfxPlayTag),
        (
            0xD4042B270C1FC6CD,
            Native::AnimpostfxPreloadPostfxByStackhash,
        ),
        (0xE923AD9F068D0F54, Native::AnimpostfxSetPotency),
        (0xA4D48DB9354B22D2, Native::AnimpostfxSetStrength),
        (0x0A91EC79125A3413, Native::AnimpostfxStopStackhashPostfx),
        (0xABE54678528B3DD5, Native::AnimpostfxStopTag),
        (
            0x6C11AB8DA1BDF00D,
            Native::AreAllAmbientPedReservationsReady,
        ),
        (0x7587D23F83FF303B, Native::AttachVolumeToEntity),
        (0x3D69D139C1A6C206, Native::BlipAddForStyle),
        (0x665C250F429D2678, Native::BlipAddStyle),
        (0x67B53D6E12269B48, Native::BlipSetStyle),
        (0xEE61E22EAF3EBCD7, Native::BlockPickupObjectLight),
        (0x5C4FE9FEF1561534, Native::CanPedHearTargetPed),
        (0x3F1794613C2B48AB, Native::ChangePedStamina),
        (0x6DD87725A9C60415, Native::ClearAllSeatPreferenceSlots),
        (0xD1E674FEFE46D735, Native::ClearBlip),
        (
            0xCADBD4B810AEDBD1,
            Native::ClearConversationHistoryForScriptedConversation,
        ),
        (0xF6411EB9DF5B40F1, Native::ClearItemset),
        (0xBFD357D58360B320, Native::ClearPausemapCoords),
        (0xD7CD496F877EA03A, Native::ClearPedCombatStyle),
        (0x32834DC6E05ECD34, Native::ClearPedCombatStyleMod),
        (0x2705DD77A70824A4, Native::ClearPedDesiredLocoMotionType),
        (0x39A0971BF78270B4, Native::ClearPedLastWeaponDamage),
        (0x7283AAD6EBE439B3, Native::ClearVehicleTasks),
        (0xF5A0B2E8145DF7E1, Native::ClearVehicleTasksSecondary),
        (0xC681A377D032AD75, Native::ClearVolumeArea),
        (
            0x9D152BCB9D354824,
            Native::CollectableCategoryGetNumCollectables,
        ),
        (0x2FF01EA5AB9E37DE, Native::CollectableCategoryGetNumFound),
        (
            0xB6EC5FB8C59A0B7B,
            Native::CollectableCategoryGetNumTurnedIn,
        ),
        (0xE5A161098DA2AD0D, Native::CollectableGetCategory),
        (0xB2C37E9607C2C225, Native::CollectableGetNumFound),
        (0x2BB9115365FC0DD5, Native::CollectableGetNumTurnedIn),
        (0x99A897B09FAD4B21, Native::CollectableGetSubcategory),
        (0x0C793668C159D1A9, Native::CollectableIncrementNumFound),
        (
            0xF9862919B940D57E,
            Native::ComputePedMoveBlendRatioForMaxSpeed,
        ),
        (0xE5062379AFDFDD05, Native::CreateVolumeByHash),
        (0x69182E8B867EFC85, Native::CuffPed),
        (0x406466F555530CC3, Native::DamageObjectFragmentByIndex),
        (0xD1358F29436A2C51, Native::DatabindingAddDataBoolByHash),
        (
            0xA4497DA86744EBCB,
            Native::DatabindingAddDataContainerByHash,
        ),
        (0x0BCAF521D9806AD8, Native::DatabindingAddDataIntByHash),
        (0x92832914A11042B4, Native::DatabindingReadDataBool),
        (0xFABE0D25F5166C72, Native::DatabindingRemoveDataEntry),
        (0x6EFB988F547774B4, Native::DatabindingWriteDataBool),
        (0x14EA256C20AFB413, Native::DatabindingWriteDataFloat),
        (0xC8994726CCA3C094, Native::DatabindingWriteDataInt),
        (0x7748093DBA78C8B0, Native::DecorRegisterNetworked),
        (0x50E65678F2F24D49, Native::DeleteCarriable),
        (0xB2A0083F03883A4B, Native::DeletePerschar),
        (0xB0A5FD7C7E6B7201, Native::DeleteScenarioPoint),
        (0xE41AC3D7E6368A47, Native::DetachVolumeFromEntity),
        (
            0xBDA0EE0E3985B6EF,
            Native::DisablePlayerInteractiveFocusPreset,
        ),
        (0x36387E8742391C9B, Native::DoesItemHaveValidBase),
        (0xC965D763891674AD, Native::DoesScenarioGroupExistHash),
        (0xF272CA4D7752933E, Native::DoesThreadOwnThisEntity),
        (0x4F3FC8D791D557F4, Native::DoorSystemCheckActionFlag),
        (0x14F139BAADCF40CB, Native::DoorSystemClearForcedOpenPlayer),
        (0x391E1C575270DBDB, Native::EventFlushAllEventTrackers),
        (0x315A427E7DD5FFE4, Native::EventGetSourceEntityFromEvent),
        (0x916B012A395823AB, Native::EventGetTimeSinceEvent),
        (0x3197B0F710D26128, Native::FindEntityLootingPed),
        (0xA2BACC75E3178AAF, Native::ForcePedDeath),
        (
            0xA68945DD236D8C26,
            Native::GetAccuracyAgainstLocalPlayerModifier,
        ),
        (0x70CEED7D1368EFE5, Native::GetAmmoRecommendedTypeForWeapon),
        (0x6718391760986D62, Native::GetBestPedWeaponInGroup),
        (0x0FCD5772D974C514, Native::GetBlockingOfNonTemporaryEvents),
        (0x3720BA1186BBC2A9, Native::GetCarrierAsHuman),
        (0x21FFB32BF647C197, Native::GetCarrierAsPed),
        (0x9DDC7D7B92A7E980, Native::GetCollisionIntensity),
        (0x05064E36467E22D2, Native::GetColorFromName),
        (
            0xDC3E99DC717BEE65,
            Native::GetConstructedDiscoveredCharacterName,
        ),
        (0x84E2FFF3873A9475, Native::GetCurrentNumberOfLocalPhotos),
        (0xCAA011EC8184E65B, Native::GetCurrentPedWeaponAmmoType),
        (0x12D191DEF700EF66, Native::GetDefaultUnarmedWeaponHash),
        (0xD0BFF476779E8E5E, Native::GetEntitiesInVolume),
        (0xF9ACE1E1A64A83B4, Native::GetEntitiesNearPoint),
        (0x61D7758C9D8ADFC7, Native::GetEntityAnimCurrentTime),
        (0x0D0FFA028A20618C, Native::GetEntityCanBeDamaged),
        (0x87A9219D7F7F889B, Native::GetEntityCarryingFlag),
        (0x7704EFEB6CA5CF55, Native::GetEntityForwardVectorYx),
        (0x2B1050F111FB3F50, Native::GetEntityFromItem),
        (
            0xE85EAEBA0C025659,
            Native::GetEntityWorldPositionOfDimensions,
        ),
        (0xB0D3D66927F932D5, Native::GetFirstEntityPedIsCarrying),
        (0x0A2C87B322A9F541, Native::GetForcedWeather),
        (0xDEFC528DB7C473AB, Native::GetGameTimerNonScaledClipped),
        (0xCA4D7C2F8DB34762, Native::GetHashOfThread),
        (
            0x84F88E65F88D0782,
            Native::GetHasPlayerDiscoveredCharacterNameSp,
        ),
        (0x8D09B8C0C54C5889, Native::GetHeadingOfEntityBone),
        (0x705AD601A6AD205C, Native::GetHoldToReelSettingEnabled),
        (0x9ED3B6563CB95AB9, Native::GetIsBird),
        (0xEDFEB46DCCEAAF4D, Native::GetIsPedInDisputeWithPed),
        (0x58EB2497FA5FEFF1, Native::GetItemInteractionEntityFromPed),
        (0x87206AAC2372D00B, Native::GetItemType),
        (0x897996699400483D, Native::GetLastPlayedSpeechForPed),
        (0x5B021AE768FCC610, Native::GetNumberOfBulletsImpactedEntity),
        (0xA357B0379CABDC2A, Native::GetNumCarsFromTrainConfig),
        (0x356EA71DCEC88712, Native::GetNumFreeSlotsInPedPool),
        (0x9E355B979D21B90F, Native::GetNumReservedAmbientPedsDesired),
        (0x887E6440A3E97AAD, Native::GetNumReservedAmbientPedsReady),
        (0xAFE31A23E7FECC6D, Native::GetObjectFromIndexedItem),
        (0x1B73B694CB0FF758, Native::GetOptimalCarryConfig),
        (0x67D296BAB670D188, Native::GetPedBlackboardBool),
        (0xEE704BA1A91A72B2, Native::GetPedBlackboardFloat),
        (0x4406F5C340A186E4, Native::GetPedBlackboardHash),
        (0xBBA013AE1394A641, Native::GetPedBrawlingStyle),
        (0x91D61B1C33D4DFA6, Native::GetPedCombatAttribute),
        (0xA8FED2547BDA3A0F, Native::GetPedCurrentHeldWeapon),
        (0x0174F4B57710012A, Native::GetPedDamageCleanliness),
        (0xF87CC96410D19078, Native::GetPedDefensiveVolume),
        (0xBF98232BC004EAAC, Native::GetPedFromIndexedItem),
        (0x9DD62CE82F48514A, Native::GetPedGrappler),
        (0xF0290C1C8AC4EA52, Native::GetPedGrappleStyle),
        (0xBB4954CB6B81BC0A, Native::GetPedHasInteractedWithPlayer),
        (
            0x90E268493C66A2C6,
            Native::GetPedHasSimplePlayerMemoryChanged,
        ),
        (0x8DEE048BE2B6E330, Native::GetPedHeight),
        (0x4507736D2852C381, Native::GetPedInteractionPersonality),
        (0xE5C12AEA0013B4F5, Native::GetPedInTransportSeat),
        (0x625203BDE08EB185, Native::GetPedLastDroppedHat),
        (0x743FFF14B2F2D1C2, Native::GetPedRegisterProp),
        (0x9D606DF3D4562840, Native::GetPedSeeingRange),
        (0x39FE8C2E5FF208F9, Native::GetPerscharModelName),
        (0x447C2625B8CA1D5B, Native::GetPinnedMapEntity),
        (0xAA78625DD2FA8E44, Native::GetScenarioPointTypePedIsUsing),
        (0xDA0746BD58EF23A2, Native::GetScriptTaskActionTime),
        (0xED1BC94D87027417, Native::GetSecondsSinceBaseYear),
        (0xA65F76A47DA0922A, Native::GetStaminaDepletionMultiplier),
        (0x09CB540F1897814D, Native::GetStaminaRechargeMultiplier),
        (0x086AC7EAE4F9A5D4, Native::GetStatusOfSavegameOperation),
        (0xE26C9985A159AA0F, Native::GetTaskCombatReadyToShoot),
        (0xD60941296D371535, Native::GetTotalPedDamageFromAi),
        (0x5E32AF5A98E5F836, Native::GetTrainCar),
        (0x3CED96829F482E23, Native::GetTrainCarriageTrailerNumber),
        (
            0x60660F2A720A095E,
            Native::GetTrainModelFromTrainConfigByCarIndex,
        ),
        (0xE8C8E64C1A873751, Native::GetVehicleFromIndexedItem),
        (0x0D239F60A8C8E665, Native::GetVolumeBounds),
        (0x4BFA2EE339598764, Native::GetWeaponObjectFromPed),
        (0x9EC01035D60317DA, Native::HasPedBeenShovedRecently),
        (0xD96A260621C6FB4D, Native::HasPedEmotionalPresetLoaded),
        (0x94781DCF48244D67, Native::HasPedShotRecently),
        (0xB29582692F6F5410, Native::HasPropSetLoaded2),
        (0x2AF6DFA142C3B5D1, Native::HasTrainLoaded),
        (0x5C09919CEC2DCB5D, Native::InventoryGetInventoryIdFromPed),
        (
            0x0368842118780FA2,
            Native::InventoryGetInventoryItemCountWithItemid,
        ),
        (0xE6BD179ABD5D0CC5, Native::InventoryReleaseItemCollection),
        (0xAF2338BA9F67EC6E, Native::InverseKinematicsIsActive),
        (0xE63EAC6E775AA9B4, Native::IsAnimalSkinned),
        (0x0FE6A1905D353621, Native::IsAnyConversationPlaying),
        (0x7072A1E116098987, Native::IsBlipAttachedToAnyEntity),
        (0x1A708DE222F483A5, Native::IsCamDataDictLoaded),
        (0x2308366D5BBABA6D, Native::IsEntityBeingDamagedByFire),
        (0x3F29A69C323DACAA, Native::IsEntityConsumedByFire),
        (0xA848BFF0F7C2B682, Native::IsEntityFrozen),
        (0xFD17A8A9721BE166, Native::IsEntityFullyLooted),
        (0x4B42F2AA7A8534F5, Native::IsEntityOnTrainTrack),
        (0x3036EF851DB7DD5B, Native::IsExplosionInVolume),
        (0x8EF037D92A900E8F, Native::IsInteriorEntitySetValid),
        (0xF3059961D8B11E46, Native::IsModelAnObject),
        (0x2AD242DA563387A9, Native::IsPedArrestingAnyPed),
        (0x4972AD4AA69BCBDB, Native::IsPedClimbingLadder),
        (0x0A8FE2EB4F79373F, Native::IsPedCowering),
        (0x272EFAD142263DCA, Native::IsPedCurrentWeaponHolstered),
        (0x10E774DDAF0EDB19, Native::IsPedDrunk),
        (0x47C1D415A88864AA, Native::IsPedIntimidated),
        (0xADB747C08A7C562C, Native::IsPedInvestigating),
        (0xEE263907AB4E780E, Native::IsPedInAnyConversation),
        (0xE6F8F3C623772F98, Native::IsPedInNavigableWater),
        (0xAF04EE80F87F8954, Native::IsPedInPoint),
        (0x1C090F3BAF70AFAC, Native::IsPedLookingAtCoord),
        (0x1231FF17EA610A49, Native::IsPedOnTransportEntity),
        (0x518ED3FC144DF729, Native::IsPedUsingActionMode2),
        (0x17786714AEFDCF83, Native::IsPedVisibilityTracked),
        (0x59F8BD2814674C73, Native::IsPersistentCharacterDead),
        (0xF8F71B7DE5AE4019, Native::IsPlayerFreeFocusing),
        (0x144626C96E5A0634, Native::IsScenarioBlockingAreaValid),
        (0x282AFA82276AFB26, Native::IsScriptedConversationCreated),
        (0xF5F5E1980FE3A8F1, Native::IsScriptedConversionOngoing),
        (0x42128CC45D5AE796, Native::IsTextureInDict),
        (0xD043456D3733248E, Native::IsTrackedEntityVisible),
        (0xC2F89CE1D1D1F9FD, Native::IsTransportSeatOccupied),
        (0xFC25F193BFBAD843, Native::IsVehicleBroughtToHalt),
        (0xFD52CBFD168644A9, Native::IsVehicleDoorBroken),
        (0x594E7932095759AD, Native::IsVolumeLockRequestValid2),
        (0x895EAD2037ACDCF1, Native::IsWeaponBinoculars),
        (0x57AB07049545284F, Native::IsWeaponKit),
        (0x6B750F9DB61BFB7C, Native::IsWeaponKit2),
        (0x936EE6A686D1C108, Native::IsWeaponKnife),
        (0x478505F826AA011B, Native::IsWeaponOneHanded),
        (0xF5C837D4A7F62435, Native::IsWeaponSilent),
        (0x7BFB8D1A95299AB7, Native::IsWeaponSniper),
        (0xED257DEECF183E94, Native::IsWeaponThrowable),
        (0x130C62FEFAA9162D, Native::IsWeaponTwoHanded),
        (0xA52A97A900A04A9F, Native::ItemdatabaseDoesItemHaveTag),
        (0x916359D1BCF77ED5, Native::ItemdatabaseIsBundleValid),
        (0x77CCC02E92A2AE4E, Native::ItemdatabaseIsKeyValid),
        (
            0x056CC52134484912,
            Native::ItemdatabaseReleaseItemCollection,
        ),
        (0x389BC6BE95B2DDB0, Native::LoadCameraDataDict),
        (0x008104EC861E1AEE, Native::MakePedReload),
        (0x0F91BE31F8AE2B9E, Native::ModifyPlayerUiPrompt),
        (0x0658B9CA5C24C812, Native::ModifyPlayerUiPromptForPed),
        (0x48F1C0CF13BC3D00, Native::ModifyVolumeLockLocation),
        (0x00888BD299E44E1E, Native::NavmeshClearRequestedPath),
        (0xF8FC2DD02B8F8DA1, Native::NavmeshRequestedPathNumWaypoints),
        (0x11DD6E37C5F07D09, Native::NavmeshRequestedPathQueryStatus),
        (
            0xBEF1499677FF8891,
            Native::NavmeshRequestedPathWaypointsFound,
        ),
        (
            0x549D840509E30121,
            Native::NavmeshRequestedPathWaypointsTerrain,
        ),
        (
            0x51A93756BCF07CE6,
            Native::NavmeshRequestedPathWaypointByIndex,
        ),
        (
            0x6EEFBF06423398E4,
            Native::NetworkSpawnConfigSetLevelWaterDepth,
        ),
        (0x25901836201CCD5A, Native::NumPixelsVisibleAtTrackedPoint),
        (0xAE6A18549414E972, Native::ParseddataGetNumChildren),
        (0xA0EA9D0D2682726F, Native::ParseddataLoadFileHash),
        (0x3FA07E46ED6A980F, Native::ParseddataUnloadFile),
        (0x87B5595CE1FE8BFB, Native::PedApplySpeechRelationship),
        (0xD45080B26CA3091B, Native::PedClearLocoMotion),
        (0x7648196AFD1444C6, Native::PedIsInScenarioBase),
        (0x21F60CB9D4B31E8F, Native::PedRemoveSpeechRelationship),
        (0xCBD9917D3B6B3895, Native::PedSetSimplePlayerMemory),
        (0xCA87839BF9056B37, Native::PedWasKilledByHeadshot),
        (0xBD3E412C555348BB, Native::PinMapEntity),
        (
            0xC38393964E7013EC,
            Native::PlaySoundFromScriptedPedAmbientSpeech,
        ),
        (0x25B9A814D864F969, Native::QueueSavegameOperation),
        (
            0xF4D6BEFD8B3D4C23,
            Native::RemoveAmbientAvoidanceRestriction,
        ),
        (0x800ACB87A9587917, Native::RemoveEntityFromEntityMask),
        (0xBB6F93202184D4BE, Native::RemoveMotionTypeAsset),
        (0x3846911DD3783C1E, Native::RemoveNavmeshBlockingVolume),
        (0xACC865CD59098413, Native::RemovePedBlackboardBool),
        (0xE47FDF45BEEE761A, Native::RemovePedBlackboardFloat),
        (0xBDEA986FF1E8C879, Native::RemovePedBlackboardHash),
        (0x587EC1987E48ABD7, Native::RemovePedBlackboardInt),
        (0xFE57DAA503C454E7, Native::RemovePedEmotionalPreset),
        (0x3AE77C56ACC848DE, Native::RemovePedFromMount),
        (0x2D24BE0AF354BFB3, Native::RemovePedStayOutVolume),
        (0x5DD14C111FA80156, Native::RemovePropFromMinimap),
        (0x35A5067AB1222616, Native::RemoveScenarioAsset),
        (0xC2735C01B8F8163D, Native::RemoveTarget),
        (0xC5B54E29C0F739E9, Native::RequestEntityVisibilityTracking),
        (0x656E61FC0815DAF4, Native::RequestMotionTypeAsset),
        (0x52E66EA0A3C3AA15, Native::RequestPedEmotionalPreset),
        (0xA70C535418D0A6E6, Native::RequestPropSet2),
        (0xA8529B93821B9BCE, Native::RequestThreadExit),
        (0x2570FD4B126A7D4C, Native::ReserveAmbientPeds),
        (0xE01E29BB0FF71F45, Native::ReserveAmbientPedsTotal),
        (0x6D32BF9374BBD8C5, Native::ResetPerscharSchedule),
        (0x8023FCE99CE32D28, Native::RetaskPersistentCharacter),
        (0x687EADEAB6573D32, Native::RevivePerschar),
        (0xADC7CC1D3363BC6C, Native::SetAmmoTypeForPedWeapon),
        (0x320C3FF45146827B, Native::SetAnimalIsWild),
        (0xE48A98CDEE0CD449, Native::SetCamFocusDistance),
        (0x2142081B5B71B7FE, Native::SetCarriablePickupLight),
        (
            0x02B214F5F961220E,
            Native::SetCurrentDefenseAgainstPlayersModifier,
        ),
        (0x30B8EEA2E700CEEF, Native::SetEntityCarryingFlag),
        (0x9D8C4DD8A91F8CA2, Native::SetEntityDisableFire),
        (0xBBFB173656E19306, Native::SetEntityFadeIn),
        (0x700167729430A0C2, Native::SetEntityFullyLooted),
        (0x46014ACA5080CF66, Native::SetEntityLockonPointOffset),
        (0xAC03F3022BA44764, Native::SetEntityRotationParallelToLine),
        (0x734164F8B4BC9453, Native::SetEntityThreatTier),
        (0xC2C39DAF44E1BE22, Native::SetEventTrackerForPed),
        (0xCAC66A344CAC8F2A, Native::SetItemInteractionState),
        (0x9DD690B6913D5986, Native::SetLightsColorForEntity),
        (0x53A80D1BF83F0785, Native::SetLightsIntensityForEntity),
        (0x4D610E569969AA00, Native::SetMaterialFillLevelForEntity),
        (0xEA51341D15921F32, Native::SetMaxWantedLevel2),
        (0xB7253097FB1124C7, Native::SetMillisecondsPerGameMinute),
        (0x0815AC2C9CD55EF4, Native::SetMinimapFowShouldUpdate),
        (0x439336FF59A81362, Native::SetMinimapZone),
        (0xE809A77600466002, Native::SetObjectBreakScale),
        (0x2324453AD86839CC, Native::SetObjectBurnLevel),
        (0x010C80883550D433, Native::SetObjectInteractionPreset),
        (0x2B67D96048FE825B, Native::SetObjectKickable),
        (0xB8E55F715DD8ED17, Native::SetObjectTargettableFocus),
        (0x18E46995002AB260, Native::SetPedActivateWoundEffect),
        (0x378F4D204D7A52F1, Native::SetPedActivePlayerType),
        (0xE734F08A346BFE06, Native::SetPedBlackboardBool),
        (0xB0141D42BC83F724, Native::SetPedBlackboardFloat),
        (0x30E9A1F2589D3629, Native::SetPedBlackboardHash),
        (0xB3C09450A0ACFEF3, Native::SetPedBlackboardInt),
        (0xD7732A927457C33B, Native::SetPedBrawlingStyle),
        (0x20881BB60296BC49, Native::SetPedCanBeLassoed),
        (0xBE1B8DA3428AAFFE, Native::SetPedCombatAttributeHash),
        (0x8F444F566DC75C26, Native::SetPedCombatBehaviour),
        (0x8BC575A37533FAF9, Native::SetPedCombatStyle),
        (0x5917EB1574E171CA, Native::SetPedCombatStyleMod),
        (0xFE57F85A8AD78DFE, Native::SetPedDamageCleanliness),
        (
            0x9BF4C613E7ABDE83,
            Native::SetPedDefensiveSphereAttachedToEntity,
        ),
        (0x13334B63760A1852, Native::SetPedDesiredLocoMotionType),
        (0x9985AF28452D5CEE, Native::SetPedDesiresGroup),
        (0xFC4BC5C80947D031, Native::SetPedHealthConfig),
        (0xF8EFA055DB37D109, Native::SetPedInteractionPersonality),
        (0x0E8BD0B87E6522A1, Native::SetPedLawBehaviour),
        (0xC8E38BF83B750BDF, Native::SetPedMeleeAction),
        (0x52D2DBC84749BCF1, Native::SetPedPersonality),
        (0x703C39E53E856B33, Native::SetPedRagdollBoneScale),
        (
            0xBFE6D77B08B1ECB0,
            Native::SetPedShouldIgnoreAvoidanceVolumes,
        ),
        (0x8D7698A948F860B3, Native::SetPedUseTransportSeatPreference),
        (0xDBD39D942FA529E0, Native::SetPedVoiceVolume),
        (
            0xA3F368F3981DE533,
            Native::SetPedWeaponAttachPointVisibility,
        ),
        (0x513A2986E7829A0C, Native::SetPerscharSchedule),
        (0x109F8E3B535BA223, Native::SetPlayerCanPickupHat),
        (0xEAC984ABE6E8C3C0, Native::SetPlayerGreetDisabledForPed),
        (
            0x04319582B1596E77,
            Native::SetPlayerLocalAccuracyFloorModifier,
        ),
        (0x0AA5AD4EC65D03A5, Native::SetRemovePedNetworked),
        (0x9154773266DA1224, Native::SetScenarioGroupEnabledHash),
        (0x4C0C8FDC23977D64, Native::SetShowInfoCard),
        (0x45F42D03FD7184C4, Native::SetStagedPedFlag),
        (0x46EC379F8C4906F8, Native::SetTotalPedDamageFromAi),
        (0x866F7F5FF81D1DE1, Native::SetTrainDestructionEnabled),
        (0x88B978908781BCB8, Native::SetTrainLeaveStation),
        (0x55E0FF6EBE7D3FC8, Native::SetTrainStopsForStations),
        (0x29FD7AC33D19D987, Native::SetVehicleRoadLinkForced),
        (0x7439640C669C97E5, Native::SetWhistleConfigForPed),
        (0xCBA0BB22FE8830DF, Native::ShouldUse24HourClock),
        (0x45ADEEF5A743238A, Native::ShouldUseMetricMeasurements2),
        (0x8A4554B000B550CD, Native::ShouldUseMetricTemperature),
        (0x1247A15D70DBEA80, Native::ShouldUseMetricWeight),
        (0x547C02B702A44CA5, Native::SimulatedRouteCreate),
        (0x04D9119AB6F82F1B, Native::SimulatedRouteDelete),
        (0x7280A1F49A57E694, Native::SimulatedRouteExists),
        (0x4877AC4CC9AA6EB7, Native::StopAllScriptedConversions),
        (0x7C8340831AC2E852, Native::TaskBoardVehicle),
        (0xCE08AD99DBE913D0, Native::TaskForceFireAtEntityWhileAiming),
        (0x89453293E0364CC6, Native::TaskGuardDefensiveArea),
        (0xE88E5D776CC533E5, Native::TaskIntimidated2),
        (0xEC828DAB6EF7CEFC, Native::TaskJump2),
        (0x1E908484004ADF5C, Native::TaskKnockedOutSetDuration),
        (0x3CE6C12574E0209C, Native::TaskKnockedOutSetTuning),
        (0x9991D4F1CDD40215, Native::TaskUseNearestScenarioToCoord),
        (0x143AE814E2EDA7EB, Native::TaskVehicleAddNextDestination),
        (0x2C331D45C6EF8C46, Native::TaskVehicleDriveToDestination2),
        (0xE17418369ADB5767, Native::TaskVehicleDriveToPoint2),
        (0xD4EBCC4AF61C873A, Native::TogglePlayerPedFlinch),
        (0x4B2BD70BFA29E6A0, Native::TriggerMusicEventWithHash),
        (0x9CA33D4D301EDD13, Native::TriggerTrainWhistle),
        (0xD884BE07200F2BE8, Native::UilogClearCachedObjective),
        (
            0xBEBD6CD59F6ACA73,
            Native::UiPromptClearHorizontalOrientation,
        ),
        (0xD3C7B04C517B3A11, Native::UiPromptContextSetPoint),
        (0x48835B97F38E7FFE, Native::UiPromptContextSetRadius),
        (0xB2EC30A6FF121772, Native::UiPromptDelete),
        (0xBF10F9E81F09A0F9, Native::UiPromptHasHoldModeCompleted),
        (0x4A7480D7F2FF1220, Native::UiPromptIsEnabled),
        (0xE2C0533AD878339E, Native::UiPromptIsJustPressed),
        (0xFF799680DE19F1DC, Native::UiPromptIsPressed),
        (0x22EA7656CB8B9604, Native::UiPromptIsValid),
        (0xA5AE6BE6FB06821B, Native::UiPromptRegisterBegin),
        (0x5DD527460855D969, Native::UiPromptRegisterEnd),
        (0x7C34F150A9A3E31E, Native::UiPromptSetAllowedAction),
        (0x1D1E7FC0A9F1892A, Native::UiPromptSetAttribute),
        (0x6B5F7DA74ACAD48B, Native::UiPromptSetControlAction),
        (0xC59CF2DE75F04B2F, Native::UiPromptSetEnabled),
        (0xC83EBA29C316CD18, Native::UiPromptSetHoldAutoFillMode),
        (0x14D07D2E15A330B1, Native::UiPromptSetHoldIndefinitelyMode),
        (0x833997FE93C6A782, Native::UiPromptSetMashAutoFillMode),
        (0xED8D8D8B8499176C, Native::UiPromptSetMashIndefinitelyMode),
        (0x742C3E39CD208D62, Native::UiPromptSetMashManualMode),
        (
            0x80464BCE82C6C3DB,
            Native::UiPromptSetMashManualModeDecaySpeed,
        ),
        (
            0x9FC957AA5F2E2863,
            Native::UiPromptSetMashManualModeIncreasePerPress,
        ),
        (
            0x67A7D3D6A9244D90,
            Native::UiPromptSetMashManualModePressedGrowthSpeed,
        ),
        (0xF8E3808E209BDC40, Native::UiPromptSetMashMode),
        (
            0xA105860A32E4200E,
            Native::UiPromptSetMashWithResistanceMode,
        ),
        (0xAE2ABD89EB8C2C50, Native::UiPromptSetPressedTimedMode),
        (0x2F2E9D7635DB0AD7, Native::UiPromptSetPriority),
        (
            0x14DD376A26BA6EA8,
            Native::UiPromptSetRegisterHorizontalOrientation,
        ),
        (0x04C2DA7E85418F6A, Native::UiPromptSetRotateMode),
        (0x66888BE43399A986, Native::UiPromptSetStandardMode),
        (0x38C599AA7891B5CA, Native::UiPromptSetTransportMode),
        (0x6406DC4E0B5A3BAF, Native::UiPromptSetType),
        (0xF70580D33A0BD711, Native::UiPromptSetUrgentPulsingEnabled),
        (0x021F8A118EDEA533, Native::UiPromptSetVisible),
        (0x6C6C9CD486741BC3, Native::UnloadCameraDataDict),
        (0xC812A8A62D46387A, Native::UnpinMapEntity),
        (0x859AE38E82B18F59, Native::UnreserveAmbientPeds),
        (0x726EE0B6994E3488, Native::UpdatePedWoundEffect),
        (0x44C88ED01F49E127, Native::WarpPedOutOfVehicle),
        // generated: gen_named_natives.py (end)
    ];

    pub fn resolve_hash(hash: u64) -> Option<Native> {
        HASHES
            .iter()
            .find_map(|&(observed, native)| (observed == hash).then_some(native))
    }

    pub fn hash_of(native: Native) -> Option<u64> {
        HASHES
            .iter()
            .find_map(|&(hash, known)| (known == native).then_some(hash))
    }
}
