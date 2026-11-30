//! Native backend for the Xbox 1.0.2.1 title running under ScarlettPort.
//!
//! The title's native wrappers take one argument: a context whose first two
//! fields point at the argument and result cells (8 bytes each) and whose
//! third is a 32-bit status (`[ctx+0x10]`; negative makes the wrapper report
//! its own hash). Handles and vectors span two cells. Some natives take a
//! parameter struct copied inline. Every layout below was read from the
//! wrapper disassembly and the decompiled scripts' own call sites, and is
//! tied to the executable with SHA-256
//! `e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993`.
//!
//! This module encodes and decodes those cells and maps game handles to the
//! SDK's opaque references. It never calls game code itself: an adapter in
//! the title process supplies a [`WrapperInvoker`] that makes the call on a
//! title script thread.
//!
//! Some natives take pointers to script memory and write their outputs
//! there. For those, the backend reserves [`SCRATCH_CELLS`] zeroed,
//! 16-byte-aligned cells on its own stack for the duration of one call and
//! puts the address of the cells a spec names (`Put::Out`) in the argument
//! cell. The wrapper runs synchronously on the calling thread, so the
//! scratch outlives every write. After the call the outputs are decoded from
//! the scratch in layout order: by the result kind for a ground probe, and
//! otherwise as the native's declared [`NativeInfo::outputs`](crate::NativeInfo).
//!
//! Natives that take a handle by reference (`DELETE_PED(&ped)`,
//! `REMOVE_BLIP(&blip)`) get the logical argument copied into the scratch
//! and its address in the cell (`Put::Ref`). Whatever the wrapper writes
//! back there, such as a cleared handle, is discarded.

use std::collections::HashMap;
use std::io::Write as _;

use crate::{
    EntityRef, GroundHit, ItemKey, ItemKeyList, ModelHash, Native, NativeBackend, NativeError,
    OutfitId, PersistentCharacterId, Value, ValueKind, Vector3, WorldPosition,
};

/// SHA-256 of the executable these layouts belong to.
pub const XBOX_1_0_2_1_SHA256: &str =
    "e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993";
/// BLAKE3 of the same executable, as ScarlettPort reports it at startup.
pub const XBOX_1_0_2_1_BLAKE3: &str =
    "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// Largest argument buffer any profiled wrapper reads (12 cells), with room.
pub const ARG_CELLS: usize = 16;
/// Largest result any profiled wrapper writes (2 cells), with room.
pub const RESULT_CELLS: usize = 4;
/// Output cells a wrapper may write through pointer arguments in one call.
pub const SCRATCH_CELLS: usize = 8;
/// Live handle limit per table; a world reset clears both tables.
pub const MAX_HANDLES: usize = 4096;

/// Output cells for one call. 16-byte alignment lets wrappers store vectors
/// with aligned moves (`vmovaps`) at even slots.
#[repr(C, align(16))]
struct Scratch([u64; SCRATCH_CELLS]);

/// Makes one wrapper call in the title process.
pub trait WrapperInvoker {
    /// Call the wrapper at image RVA `rva` with these cells and a zero
    /// status. Fail without calling when there is no valid title context.
    fn call(
        &mut self,
        rva: u32,
        args: &mut [u64; ARG_CELLS],
        results: &mut [u64; RESULT_CELLS],
    ) -> Result<(), NativeError>;
}

/// Where a logical argument or constant goes in the argument buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Put {
    /// Next logical argument (Entity, PersistentCharacter, Vector: 16 bytes;
    /// Boolean, Int, Hash: one sign-extended cell; Float: low 4 bytes).
    Arg,
    /// Next logical argument, 4 bytes only, inside a parameter struct.
    Packed,
    /// A whole cell holding a constant integer, sign-extended.
    Int(i64),
    /// 4 bytes holding a constant float.
    F32(f32),
    /// 4 bytes holding a constant integer.
    I32(i32),
    /// A whole cell holding the address of output scratch cells
    /// `slot..slot + cells`, which the wrapper writes through. Two-cell
    /// outputs start on an even slot so the address is 16-byte aligned.
    Out(u8, u8),
    /// Next logical argument, encoded into the scratch at `slot` (two cells
    /// for a handle or vector, on an even slot), and a whole cell holding
    /// its address. The wrapper reads it and may write it back.
    Ref(u8),
}

#[derive(Clone, Copy, Debug)]
struct At(u16, Put);

/// One native's binary contract in this build.
#[derive(Clone, Copy, Debug)]
pub struct WrapperSpec {
    pub native: Native,
    pub hash: u64,
    pub rva: u32,
    /// Argument cells the wrapper reads, from the decompiled call sites.
    pub arg_cells: u8,
    /// Result cells the wrapper writes.
    pub result_cells: u8,
    layout: &'static [At],
}

macro_rules! spec {
    ($native:ident, $hash:literal, $rva:literal, $args:literal -> $ret:literal, [$($off:literal: $put:expr),* $(,)?]) => {
        WrapperSpec {
            native: Native::$native,
            hash: $hash,
            rva: $rva,
            arg_cells: $args,
            result_cells: $ret,
            layout: &[$(At($off, $put)),*],
        }
    };
}

use Put::{Arg, F32, I32, Int, Out, Packed, Ref};

/// Profiled wrappers for Xbox 1.0.2.1. Constant arguments copy the values the
/// title's own scripts pass for the same job, found by surveying their call
/// sites (`tools/survey_natives.py`).
pub const XBOX_1_0_2_1: &[WrapperSpec] = &[
    spec!(DoesEntityExist, 0xD1F0E9882BD42914, 0x03C07510, 2 -> 1, [0x00: Arg]),
    // GET_ENTITY_COORDS(ped, 0): the trailing flag is 0 in the partner code.
    spec!(GetEntityCoords, 0x6C660BB25792A0F9, 0x03C09D00, 3 -> 2, [0x00: Arg, 0x10: Int(0)]),
    spec!(GetEntityHeading, 0x91D0AAF83DCF226A, 0x03C09ED0, 2 -> 1, [0x00: Arg]),
    spec!(GetEntityModel, 0x6DEF2C9A2589560C, 0x03C0A460, 2 -> 1, [0x00: Arg]),
    spec!(GetGameTimer, 0x582C0998B0981713, 0x03E85810, 0 -> 1, []),
    spec!(PlayerPedId, 0x6471F11FF69D8A77, 0x04504480, 0 -> 2, []),
    spec!(GetPlayerIndex, 0x26A8372BB81C7A4F, 0x04501320, 0 -> 1, []),
    spec!(GetPlayerCharacterNameHash, 0x6BB683FC651CCE47, 0x04500A90, 1 -> 1, [0x00: Arg]),
    spec!(GetPerscharIndexFromPedIndex, 0xC2AFEF69CD5E1C47, 0x04BCDD80, 2 -> 2, [0x00: Arg]),
    spec!(GetPerscharPedIndex, 0x9351E011CE38F58E, 0x04BCE040, 2 -> 2, [0x00: Arg]),
    spec!(GetPerscharNameHash, 0xE14D40F7F7B2B95D, 0x04BCDE10, 2 -> 1, [0x00: Arg]),
    spec!(GetPerscharFromNameHash, 0xCFF4391AEED220A9, 0x04BD3B00, 1 -> 2, [0x00: Arg]),
    spec!(IsPersistentCharacterValid, 0x6ECCAA0C7FF20C03, 0x04BD1F90, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityDead, 0x18AFB44582A4E077, 0x03C0DDB0, 2 -> 1, [0x00: Arg]),
    // GET_ENTITY_VELOCITY(ped, -1)
    spec!(GetEntityVelocity, 0x27306B56B7FA2D4E, 0x03C0AAB0, 3 -> 2, [0x00: Arg, 0x10: Int(-1)]),
    spec!(GetEntitySpeed, 0x5ACC207E04945AEF, 0x03C0A900, 2 -> 1, [0x00: Arg]),
    // GET_ENTITY_ROTATION(ped, 2): rotation order 2 in every sampled call.
    spec!(GetEntityRotation, 0x3CD34B701F635079, 0x03C0A7B0, 3 -> 2, [0x00: Arg, 0x10: Int(2)]),
    spec!(GetEntityHealth, 0x158C3F087DC97878, 0x03C09F50, 2 -> 1, [0x00: Arg]),
    // IS_PED_IN_ANY_VEHICLE(ped, 0, 0, 1)
    spec!(IsPedInAnyVehicle, 0xE2DA35F466854298, 0x04BF5E90, 5 -> 1,
        [0x00: Arg, 0x10: Int(0), 0x18: Int(0), 0x20: Int(1)]),
    spec!(IsPedStill, 0x1070FE7F53D6DAC1, 0x044C0940, 2 -> 1, [0x00: Arg]),
    spec!(IsPedWalking, 0xD464F8E521B3E7B4, 0x044C09C0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedRunning, 0xE890D75D3AD79003, 0x044C1430, 2 -> 1, [0x00: Arg]),
    spec!(IsPedSprinting, 0xD3F03E97A81BA832, 0x044C14B0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedJumping, 0xFF5F4068312543A6, 0x04BD0EA0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedClimbing, 0xB74019DCAC1734B0, 0x04BCFF40, 2 -> 1, [0x00: Arg]),
    spec!(IsPedRagdoll, 0xA7E3A4AAB81B1688, 0x04BD1410, 2 -> 1, [0x00: Arg]),
    // IS_PED_DEAD_OR_DYING(ped, 1)
    spec!(IsPedDeadOrDying, 0x7736AFC7CCE82124, 0x04BD0030, 3 -> 1, [0x00: Arg, 0x10: Int(1)]),
    spec!(GetFrameTime, 0xEB31C3C7A18DFDD6, 0x03E85740, 0 -> 1, []),
    spec!(IsPlayerSwitchInProgress, 0xAD6886E212DF34E0, 0x0445FE00, 0 -> 1, []),
    spec!(IsScreenFadedOut, 0x20D007B80AB8D37F, 0x03CD4910, 0 -> 1, []),
    spec!(IsScreenFadedIn, 0x0430B50DC8065BD9, 0x03CD48C0, 0 -> 1, []),
    spec!(GetIsLoadingScreenActive, 0x6F9A64F38E2B40A7, 0x03CCE040, 0 -> 1, []),
    spec!(IsCinematicCamRendering, 0xCE552407408387F8, 0x03CD3D20, 0 -> 1, []),
    spec!(GetHashOfThisScriptName, 0xA3D9B69F43D36D80, 0x0445E0B0, 0 -> 1, []),
    spec!(GetIdOfThisThread, 0x9410969FAAADA3CB, 0x04468FF0, 0 -> 1, []),
    // GET_GAMEPLAY_CAM_ROT(2): rotation order 2 in every sampled call.
    spec!(GetGameplayCamRot, 0xA7D6A859FDAD2D4A, 0x03CD1FC0, 1 -> 2, [0x00: Int(2)]),
    // SET_ENTITY_COORDS_NO_OFFSET(ped, pos, 0, 0, 1, -1.0): handle +0x00,
    // vector +0x10, bools +0x20/+0x28/+0x30, float +0x38.
    spec!(SetEntityCoordsNoOffset, 0x53E25C7ADC65CCAE, 0x03C136D0, 8 -> 0,
        [0x00: Arg, 0x10: Arg, 0x20: Int(0), 0x28: Int(0), 0x30: Int(1), 0x38: F32(-1.0)]),
    spec!(SetEntityHeading, 0xBA3B9AE430D463F9, 0x03C13B80, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // CLEAR_PED_TASKS(ped, 1, 0)
    spec!(ClearPedTasks, 0xE9500D321E10C3ED, 0x044BD630, 4 -> 0,
        [0x00: Arg, 0x10: Int(1), 0x18: Int(0)]),
    spec!(SetPedDesiredMoveBlendRatio, 0x8E96ED3AE167D537, 0x044C3900, 3 -> 0,
        [0x00: Arg, 0x10: Arg]),
    spec!(SetBlockingOfNonTemporaryEvents, 0x9268240B607556B2, 0x04BD5CB0, 3 -> 0,
        [0x00: Arg, 0x10: Arg]),
    spec!(SetPedKeepTask, 0xF043FD1068E2C789, 0x04BD95E0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskPersistentCharacter, 0x42763C27BC6E8FF3, 0x044C7850, 2 -> 0, [0x00: Arg]),
    // TASK_GO_STRAIGHT_TO_COORD(ped, params): the story partner fills target,
    // speed, timeout, 0, radius 0.25, heading 40000.0 (none), zeros and a zero
    // vector (0xD2601E252151E04B.ysc.cs:80470-80485).
    spec!(TaskGoStraightToCoord, 0xB0E190742894A84B, 0x044C5BE0, 12 -> 0, [
        0x00: Arg, 0x10: Arg, 0x20: Packed, 0x24: Packed,
        0x28: I32(0), 0x2C: F32(0.25), 0x30: F32(40000.0),
    ]),
    // TASK_JUMP(ped, 0): 0 and 1 both appear; the flag's meaning is unverified.
    spec!(TaskJump, 0xFB1F984EF51BF79E, 0x044C6EF0, 3 -> 0, [0x00: Arg, 0x10: Int(0)]),
    spec!(CreatePersistentCharacter, 0x9A7C26AEB0891C98, 0x04BC9120, 1 -> 2, [0x00: Arg]),
    spec!(ForceSpawnPerschar, 0x88668B8DF3523C56, 0x04BCA310, 2 -> 2, [0x00: Arg]),
    spec!(ForceDespawnPerschar, 0x093C2D7884DFB077, 0x04BC9DC0, 2 -> 0, [0x00: Arg]),
    // _0x0AB768C90340657C(player, ped, 1, 0, 0), as the story swaps to a
    // stored character (0x0C597BFD19CBE05E.ysc.cs:146727).
    spec!(ChangePlayerPed, 0x0AB768C90340657C, 0x044FCEA0, 6 -> 1,
        [0x00: Arg, 0x08: Arg, 0x18: Int(1), 0x20: Int(0), 0x28: Int(0)]),
    spec!(SetEntityInvincible, 0x3BD903475A3C78C9, 0x03C14370, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCanRagdoll, 0xA95AB1D54ED7C88F, 0x04BD83B0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_ENTITY_HEALTH(entity, health, no source entity, 1, 1): the scripts zero the
    // 16-byte source before the call.
    spec!(SetEntityHealth, 0x742054EA53D89812, 0x03C13BE0, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Int(0), 0x20: Int(0), 0x28: Int(1), 0x30: Int(1)]),
    // GET_ENTITY_MAX_HEALTH(entity, 0)
    spec!(GetEntityMaxHealth, 0x92E8F3C3EA28A89F, 0x03C0A3E0, 3 -> 1, [0x00: Arg, 0x10: Int(0)]),
    spec!(GetPedMaxHealth, 0x17CDB10CB8FF5BE9, 0x04BCD2C0, 2 -> 1, [0x00: Arg]),
    spec!(SetPedMaxHealth, 0xB0CBE62C0A09C873, 0x04BD9830, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RestorePedStamina, 0x76405DE098A97F2F, 0x04BD54C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // GET_PLAYER_WANTED_LEVEL(PLAYER_PED_ID())
    spec!(GetPlayerWantedLevel, 0xF6740262543ACD06, 0x03E885A0, 2 -> 1, [0x00: Arg]),
    spec!(ClearPlayerWantedLevel, 0x6D738559B1B46693, 0x03E83400, 2 -> 0, [0x00: Arg]),
    spec!(SetMaxWantedLevel, 0x11DC91E6D75B42D3, 0x03E90B70, 1 -> 0, [0x00: Arg]),
    spec!(SetDisablePlayerWantedLevel, 0xC6E004E4798B2EC7, 0x03E91860, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_ENTITY_COORDS(entity, position, 0, 1, 1, 0, -1.0): the most common call (147 sites).
    spec!(SetEntityCoords, 0xF9F5FD94F97BC258, 0x03C13760, 9 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Int(0), 0x28: Int(1), 0x30: Int(1), 0x38: Int(0), 0x40: F32(-1.0)]),
    // _SET_ENTITY_COORDS_AND_HEADING(entity, position, heading, 0, 1, -1.0)
    spec!(SetEntityCoordsAndHeading, 0x41ED1695DFC41002, 0x03C13640, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Int(0), 0x30: Int(1), 0x38: F32(-1.0)]),
    // START_PLAYER_TELEPORT(player, position, heading, 1, 1, 1, 0, 0, 1); the wrapper
    // reads the player index as one byte.
    spec!(StartPlayerTeleport, 0xA12259A42077DD3A, 0x04509330, 10 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x20: Int(1), 0x28: Int(1), 0x30: Int(1), 0x38: Int(0), 0x40: Int(0), 0x48: Int(1)]),
    spec!(StopPlayerTeleport, 0xB99FE417F7A7479E, 0x045093D0, 0 -> 0, []),
    spec!(IsPlayerTeleportActive, 0x787C014AF7A11514, 0x04503460, 0 -> 1, []),
    // GET_VEHICLE_PED_IS_USING(ped, 0)
    spec!(GetVehiclePedIsUsing, 0xE5D157829F6B52FE, 0x04BF5050, 3 -> 2, [0x00: Arg, 0x10: Int(0)]),
    spec!(SetVehicleFixed, 0x562E51A9867EED7D, 0x04A93300, 2 -> 0, [0x00: Arg]),
    // SET_VEHICLE_ENGINE_ON(vehicle, on, 1, 0)
    spec!(SetVehicleEngineOn, 0x3465D18749B305EB, 0x04A93160, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Int(1), 0x20: Int(0)]),
    spec!(SetVehicleEngineHealth, 0x74B9AB107423A466, 0x04A93100, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_PED_INTO_VEHICLE(ped, vehicle, seat): -1 is the driver.
    spec!(SetPedIntoVehicle, 0x61E3F9C208A4F29D, 0x04BF8EA0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    // SET_VEHICLE_FORWARD_SPEED(vehicle, metres_per_second, 0)
    spec!(SetVehicleForwardSpeed, 0x60ED09180606D50B, 0x04A933C0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Int(0)]),
    // REQUEST_MODEL(model, 0)
    spec!(RequestModel, 0x9DB903CF05D701C5, 0x04461060, 2 -> 0, [0x00: Arg, 0x08: Int(0)]),
    spec!(HasModelLoaded, 0x622A2E49ED7C4747, 0x044695E0, 1 -> 1, [0x00: Arg]),
    spec!(IsModelValid, 0xF848F103C6D37271, 0x0445F9B0, 1 -> 1, [0x00: Arg]),
    spec!(IsModelAVehicle, 0xD21824F5CAB09D98, 0x04460540, 1 -> 1, [0x00: Arg]),
    spec!(IsModelAPed, 0x292E82253C0F6216, 0x044604E0, 1 -> 1, [0x00: Arg]),
    // SET_CURRENT_PED_WEAPON(ped, weapon, equip_now, 0, 0, 0, 4)
    spec!(SetCurrentPedWeapon, 0xAB6883F352096D4D, 0x04A8ECA0, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Int(0), 0x28: Int(0), 0x30: Int(0), 0x38: Int(4)]),
    // HAS_PED_GOT_WEAPON(ped, weapon, -1, 0)
    spec!(HasPedGotWeapon, 0x770BD74372134FD0, 0x04A881D0, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Int(-1), 0x20: Int(0)]),
    // SET_PED_AMMO_BY_TYPE(ped, ammo_type, amount, 0x4EB1D11A): the trailing hash is
    // the same in every sampled call.
    spec!(SetPedAmmoByType, 0xEE189281A02E1E0F, 0x04A90910, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Int(0x4EB1D11A)]),
    spec!(GetPedAmmoTypeFromWeapon, 0xCD94608B80152C74, 0x04A84FB0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedInfiniteAmmoClip, 0x494358BE0455E1F9, 0x04A90C30, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // _GIVE_WEAPON_COLLECTION_TO_PED(ped, collection, 0x066532DD): the trailing hash is
    // the same in every sampled call.
    spec!(GiveWeaponCollectionToPed, 0x338DA2FB7665FB50, 0x04A87EA0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Int(0x066532DD)]),
    spec!(IsWeaponValid, 0xA30CCB4C6C838EE9, 0x04A8BA90, 1 -> 1, [0x00: Arg]),
    spec!(GetPedMoney, 0x45784518C096EBA4, 0x04BCD440, 2 -> 1, [0x00: Arg]),
    spec!(SetPedMoney, 0x797B3E4A563769F1, 0x04BDA140, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_CLOCK_TIME(hours, minutes, seconds, 0)
    spec!(SetClockTime, 0x04D21127C5AD3A60, 0x03CD69A0, 4 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Int(0)]),
    // PAUSE_CLOCK(paused, 0)
    spec!(PauseClock, 0x6D40C881B2E5A6F3, 0x03CD53C0, 2 -> 0, [0x00: Arg, 0x08: Int(0)]),
    spec!(GetClockHours, 0x3D4E6E6637D30DF7, 0x03CD0E10, 0 -> 1, []),
    spec!(GetClockMinutes, 0x47DC2440B1E9DDCE, 0x03CD0E60, 0 -> 1, []),
    // SET_WEATHER_TYPE(weather, 1, 1, 0, 0, 0, 1): the most common call.
    spec!(SetWeatherType, 0x01F6A4A5A6E8B0E5, 0x03E920D0, 7 -> 0, [0x00: Arg, 0x08: Int(1), 0x10: Int(1), 0x18: Int(0), 0x20: Int(0), 0x28: Int(0), 0x30: Int(1)]),
    spec!(ClearOverrideWeather, 0x9001C33C7F5C670E, 0x03E830B0, 0 -> 0, []),
    spec!(SetWeatherTypeFrozen, 0x247EEB5028B53208, 0x03E91FC0, 1 -> 0, [0x00: Arg]),
    spec!(GetWaypointCoords, 0x3C0878C4D64CF2F8, 0x044BE440, 0 -> 2, []),
    spec!(IsWaypointActive, 0x3954A11BDFD4E440, 0x044C0DE0, 0 -> 1, []),
    // LOAD_SCENE_START_SPHERE(centre, radius, flags): the scripts use radius 20.0, flags 0.
    spec!(LoadSceneStartSphere, 0x40D0E830AEC0755A, 0x04460840, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(LoadSceneStop, 0x63C1863CA574FEE6, 0x044608B0, 0 -> 0, []),
    spec!(IsLoadSceneLoaded, 0xA3F8F868F6F608E4, 0x0445FA60, 0 -> 1, []),
    spec!(IsLoadSceneActive, 0x3888A0D530BA20AF, 0x0445FA10, 0 -> 1, []),
    spec!(RequestCollisionAtCoord, 0x9D5FCC36F5C8DF0E, 0x04469E80, 2 -> 0, [0x00: Arg]),
    spec!(SetModelAsNoLongerNeeded, 0xD742B065B5269106, 0x04460770, 1 -> 0, [0x00: Arg]),
    spec!(SetEveryoneIgnorePlayer, 0x76DA47ADCB9CF589, 0x03E90490, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityVisible, 0x37B27ED0E86B4B03, 0x03C14F80, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(IsEntityVisible, 0x805BFB3500369134, 0x03C0E7D0, 2 -> 1, [0x00: Arg]),
    // SET_ENTITY_COLLISION(entity, enabled, 0, 0)
    spec!(SetEntityCollision, 0xF6BAC47309907DF6, 0x03C134D0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Int(0), 0x20: Int(0)]),
    spec!(SetEntityHasGravity, 0x5EF7C058F31248D7, 0x03C13B20, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(FreezeEntityPosition, 0x294E68AB82610485, 0x03C08A00, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_ENTITY_PROOFS(entity, proof_bits, flag)
    spec!(SetEntityProofs, 0x9076F4470511F663, 0x03C14AC0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetEntityMaxHealth, 0x7A68274AE9918309, 0x03C14790, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_ENTITY_ALPHA(entity, 0..255, 0)
    spec!(SetEntityAlpha, 0xE2618458F20896D4, 0x03C12E30, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Int(0)]),
    spec!(ResetEntityAlpha, 0xB88626548BB4610B, 0x03C11D20, 2 -> 0, [0x00: Arg]),
    spec!(SetEntityAsMissionEntity, 0xF7D1A79123E63D77, 0x03C12F00, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    // SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE(ped, state): the scripts pass 0..3.
    spec!(SetPedCanBeKnockedOffVehicle, 0xE4B883B7859ACA96, 0x04BF8DA0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCanRagdollFromPlayerImpact, 0x16F545DA2066C11A, 0x04BD8330, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(ClearPedBloodDamage, 0x5A5BA7E8701DD98A, 0x04BC7CA0, 2 -> 0, [0x00: Arg]),
    spec!(ClearPedWetness, 0x255BC181638DF889, 0x04BC8650, 2 -> 0, [0x00: Arg]),
    spec!(SetPedConfigFlag, 0x40BE3B9CE6EC01B3, 0x04BD8670, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetPedConfigFlag, 0x376D4AEC811ACEE7, 0x04BCC150, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(ResurrectPed, 0x74639FCA8E43717C, 0x04BD5550, 2 -> 0, [0x00: Arg]),
    // CLEAR_PED_TASKS_IMMEDIATELY(ped, 0, 1)
    spec!(ClearPedTasksImmediately, 0x834CDF67555CB075, 0x044BD5C0, 4 -> 0, [0x00: Arg, 0x10: Int(0), 0x18: Int(1)]),
    spec!(SetPlayerHealthRechargeMultiplier, 0x14308F2177663DBB, 0x04507FD0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetHealthRechargeMultiplier, 0x57C5EAAF21E4E6F8, 0x04BD71C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetStaminaDepletionMultiplier, 0x7A276DB410A5C2DD, 0x04BDB850, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedStamina, 0x76C5574A88A5E358, 0x04BCD8D0, 2 -> 1, [0x00: Arg]),
    spec!(GetPedMaxStamina, 0x49EC11AA34BD501D, 0x04BCD340, 2 -> 1, [0x00: Arg]),
    spec!(SetEntityVelocity, 0x91692E90E3664484, 0x03C14F10, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(GetEntityForwardVector, 0xA44F6468DBED263F, 0x03C09E60, 2 -> 2, [0x00: Arg]),
    // GET_ENTITY_SPEED_VECTOR(entity, 0): world space.
    spec!(GetEntitySpeedVector, 0x95BE623A0D24F67E, 0x03C0A880, 3 -> 2, [0x00: Arg, 0x10: Int(0)]),
    spec!(GetOffsetFromEntityInWorldCoords, 0x4F1ED7B7E7660CD7, 0x03C0BD10, 4 -> 2, [0x00: Arg, 0x10: Arg]),
    // SET_ENTITY_ROTATION(entity, rotation, 2, 0): rotation order 2, as GET_ENTITY_ROTATION.
    spec!(SetEntityRotation, 0x0121BBE16337CEB2, 0x03C14D00, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Int(2), 0x28: Int(0)]),
    spec!(GetGameplayCamCoord, 0xF467A691A6ACDFDF, 0x03CD1E40, 0 -> 2, []),
    spec!(GetGameplayCamFov, 0x311391AF095691A5, 0x03CD1EA0, 0 -> 1, []),
    spec!(GetLastDrivenVehicle, 0x4696A1E656B0C1F5, 0x04A83E40, 0 -> 2, []),
    spec!(GetPedInVehicleSeat, 0x8F49AC9944BF22DD, 0x04A85110, 3 -> 2, [0x00: Arg, 0x10: Arg]),
    spec!(IsVehicleSeatFree, 0x355B131B1FAD3E4E, 0x04A8A720, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetSeatPedIsUsing, 0xDDD5FF1AB18934A8, 0x04BF4CF0, 2 -> 1, [0x00: Arg]),
    // GET_CLOSEST_VEHICLE(centre, radius, model, flags): one script call, so the
    // flag values are not confirmed.
    spec!(GetClosestVehicle, 0xC9BAE7E4AD0BA2FC, 0x04A824C0, 5 -> 2, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetVehicleDirtLevel, 0x116EA2F58A73CB9F, 0x04A92AA0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleTyresCanBurst, 0xCAEF901A142F5B16, 0x04A94D40, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleWheelsCanBreak, 0xFD8A04887C6EC83B, 0x04A94F50, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleCanBeVisiblyDamaged, 0x17EEABE3B407ECE5, 0x04A92270, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleCanBreak, 0x4B9B99EE3A1262A6, 0x04A922D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleEngineCanDegrade, 0x58E3D977B71B3EC8, 0x04A930A0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleStrong, 0x36077FC254CEAAEA, 0x04A949C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleExplodesOnHighExplosionDamage, 0x989E1E5C5BFD6C63, 0x04A93240, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDisableVehicleEngineFires, 0xD4F946A12EB911A0, 0x04A80870, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDisableVehiclePetrolTankFires, 0xE64FB50048F67954, 0x04A80930, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleBodyHealth, 0x0D73985FAA33551B, 0x04A91FD0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehiclePetrolTankHealth, 0x1C4136B3954D6E71, 0x04A94170, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(GetVehicleBodyHealth, 0x81CC3E91BDEEC47A, 0x04A86150, 2 -> 1, [0x00: Arg]),
    spec!(GetVehicleEngineHealth, 0xBC4DDF7E6F240053, 0x04A865D0, 2 -> 1, [0x00: Arg]),
    spec!(GetVehicleEstimatedMaxSpeed, 0x6EAD60F401AD0CBB, 0x04A866B0, 2 -> 1, [0x00: Arg]),
    spec!(ModifyVehicleTopSpeed, 0x8B353295CA526C73, 0x04A8BE20, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_VEHICLE_ON_GROUND_PROPERLY(vehicle, 0, 0, 0)
    spec!(SetVehicleOnGroundProperly, 0xFE1F80AD8D9CCCDA, 0x04A94020, 5 -> 1, [0x00: Arg, 0x10: Int(0), 0x18: Int(0), 0x20: Int(0)]),
    spec!(SetVehicleDoorsLocked, 0xF8A2AA2669087595, 0x04A92FE0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_VEHICLE_DOOR_OPEN(vehicle, door, loose, instantly)
    spec!(SetVehicleDoorOpen, 0x5B98DBEDAAF31C6D, 0x04A92E20, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    // SET_VEHICLE_DOOR_SHUT(vehicle, door, instantly)
    spec!(SetVehicleDoorShut, 0xE02F15F695C3DB46, 0x04A92E90, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetVehicleDoorsShut, 0xA4EE0DA55B00329B, 0x04A93040, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleLights, 0x6AD351829D60F5F1, 0x04A93C10, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // TASK_WARP_PED_INTO_VEHICLE(ped, vehicle, seat): -1 is the driver.
    spec!(TaskWarpPedIntoVehicle, 0xEE3A097B6582F6EB, 0x04BFA240, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    // TASK_SHUFFLE_TO_NEXT_VEHICLE_SEAT(ped, vehicle, seat)
    spec!(TaskShuffleToNextVehicleSeat, 0x4259BC148557FDF6, 0x044C8410, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(GetPedAmmoByType, 0xAA86B93EC62DDFCE, 0x04A84F50, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetMaxAmmoInClip, 0x15769D055C723003, 0x04A84280, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(RefillAmmoInCurrentPedWeapon, 0x543FAA0BF5D54848, 0x04A8CA20, 2 -> 1, [0x00: Arg]),
    spec!(RemoveAllPedAmmo, 0x14344DEBE47C3F21, 0x04A8CD80, 2 -> 0, [0x00: Arg]),
    spec!(SetTimeScale, 0xAF7AB7A9697D509F, 0x03E91720, 1 -> 0, [0x00: Arg]),
    spec!(AdvanceClockTimeTo, 0x1772F4E2FE7B8AF5, 0x03CCD7E0, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(SetClockDate, 0xA9D6BE1DFD52CF6D, 0x03CD68F0, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(GetClockSeconds, 0x9D4A0F7F49EFE541, 0x03CD0F00, 0 -> 1, []),
    spec!(GetClockDayOfMonth, 0x3ABB7F5A20D02869, 0x03CD0D70, 0 -> 1, []),
    spec!(GetClockMonth, 0x86154E53D2BB1703, 0x03CD0EB0, 0 -> 1, []),
    spec!(GetClockYear, 0x73B5B7451EC9235D, 0x03CD0F50, 0 -> 1, []),
    spec!(SetWindSpeed, 0x23FB56602FF3D27D, 0x03E921A0, 1 -> 0, [0x00: Arg]),
    spec!(SetRain, 0xD97CF029E6C203FA, 0x03E913F0, 1 -> 0, [0x00: Arg]),
    spec!(ClearWeatherTypePersist, 0xECE1B51627A201A3, 0x03E83470, 0 -> 0, []),
    spec!(ForceLightningFlash, 0xAEF05F7FC9624A4D, 0x03E84720, 0 -> 0, []),
    spec!(ClearTimecycleModifier, 0x29CB6E04F1C0B50D, 0x03C066F0, 0 -> 0, []),
    spec!(DisableFarArtificialLights, 0x953D811632D7B1D0, 0x03C07380, 1 -> 0, [0x00: Arg]),
    spec!(SetVehicleDensityMultiplierThisFrame, 0x03D84ECC9F9C8B14, 0x04A92990, 1 -> 0, [0x00: Arg]),
    spec!(SetRandomVehicleDensityMultiplierThisFrame, 0x6F1E15F3E06E2BBB, 0x04A90FD0, 1 -> 0, [0x00: Arg]),
    spec!(SetParkedVehicleDensityMultiplierThisFrame, 0xC729E2B501205689, 0x04A908C0, 1 -> 0, [0x00: Arg]),
    spec!(SetAmbientPedDensityMultiplierThisFrame, 0x1DF591DA54F2AAC0, 0x04BDBD40, 1 -> 0, [0x00: Arg]),
    spec!(SetScenarioPedDensityMultiplierThisFrame, 0x5E3FC76785AA9EBC, 0x04BDB5E0, 1 -> 0, [0x00: Arg]),
    spec!(SetRandomBoats, 0xB1C924780BB2BB92, 0x04A90F30, 1 -> 0, [0x00: Arg]),
    spec!(SetRandomTrains, 0x817D5675EEA93911, 0x04A90F80, 1 -> 0, [0x00: Arg]),
    spec!(SetCreateRandomCops, 0xFDB2AC92EFD1974D, 0x04BD5F60, 1 -> 0, [0x00: Arg]),
    spec!(CancelAllPoliceReports, 0x898F4E904B06F050, 0x04BF26C0, 0 -> 0, []),
    // CLEAR_AREA(centre, radius, flags): flags is a bit set; the wrapper reads 8 bytes.
    spec!(ClearArea, 0x15882A4EC477D569, 0x03E82F40, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    // ADD_EXPLOSION(position, type, radius, audible 1, invisible 0, camera shake 1.0)
    spec!(AddExplosion, 0x6256DACF8290A709, 0x03C04930, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Int(1), 0x28: Int(0), 0x30: F32(1.0)]),
    spec!(StopFireInRange, 0x42BDE8F724C70DB8, 0x03C174E0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedRelationshipGroupHash, 0x7D62226D37F58B53, 0x04BDA5D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedRelationshipGroupHash, 0x9D26A0FB82422FB7, 0x04BCD6A0, 2 -> 1, [0x00: Arg]),
    spec!(SetRelationshipBetweenGroups, 0xC8A5C85240DA1476, 0x04BDB410, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    // Group handles are two cells like entity handles, so the SDK carries them as
    // opaque entity references.
    spec!(GetPedGroupIndex, 0x4B18598A0E9D1ECC, 0x04BCC890, 2 -> 2, [0x00: Arg]),
    spec!(SetPedAsGroupMember, 0x9A24CE4A60CB7F01, 0x04BD7B80, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemovePedFromGroup, 0x04EB943D128BFF80, 0x04BD43F0, 2 -> 0, [0x00: Arg]),
    // TASK_COMBAT_PED(ped, target, 0, 0, -1, 0): the most common call.
    spec!(TaskCombatPed, 0xF8453B7B0E991B7B, 0x044C4990, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Int(0), 0x28: Int(0), 0x30: Int(-1), 0x38: Int(0)]),
    // TASK_FLEE_PED(ped, threat, 5, 0): the most common call.
    spec!(TaskFleePed, 0x9202831602BAE8A5, 0x044C5260, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Int(5), 0x28: Int(0)]),
    // TASK_WANDER_STANDARD(ped, 40000.0, 0)
    spec!(TaskWanderStandard, 0xD8B095E444631F88, 0x044CA780, 4 -> 0, [0x00: Arg, 0x10: F32(40000.0), 0x18: Int(0)]),
    spec!(SetPedAccuracy, 0xE2B62149851047A3, 0x04BD78E0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCombatAbility, 0xC94D0257389DD3F2, 0x03CD79C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCombatAttributes, 0xF86A1FE660886B8C, 0x03CD7A40, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    // Mod menu, third batch (survey_natives.py, 2026-11-27)
    // _SET_STAMINA_RECHARGE_MULTIPLIER(ped, multiplier): 1.0 in 23 of 54 calls.
    spec!(SetStaminaRechargeMultiplier, 0xC5754B5BCBA36066, 0x04BDB8B0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(ResetPedStamina, 0x38FC39F2C9AEC500, 0x04BD51B0, 2 -> 0, [0x00: Arg]),
    spec!(ClearPedEnvDirt, 0x597BAD5A9A7A26AA, 0x04BC7E70, 2 -> 0, [0x00: Arg]),
    // SET_RAGDOLL_BLOCKING_FLAGS(ped, flags): bit masks such as 1 << 4 and 1 << 13.
    spec!(SetRagdollBlockingFlags, 0x988D727BD996A138, 0x04BDB3B0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(ClearRagdollBlockingFlags, 0x302FF5B42792EFE0, 0x04BC8860, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER(ped, multiplier): 0.5 to 1.5 in the scripts.
    spec!(SetPedToPlayerWeaponDamageModifier, 0xEE484EF528851B79, 0x04BDD460, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // SET_ENTITY_COMPLETELY_DISABLE_COLLISION(entity, disabled, 0): 889 of 890 calls pass 0 last.
    spec!(SetEntityCompletelyDisableCollision, 0xB7EC78A51FA7F137, 0x03C13540, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Int(0)]),
    spec!(GetEntityCollisionDisabled, 0xF0BA562555D0522C, 0x03C09CA0, 2 -> 1, [0x00: Arg]),
    spec!(GetEntityProofs, 0x05EF7715930F2528, 0x03C0A600, 2 -> 1, [0x00: Arg]),
    spec!(GetEntityAlpha, 0xB050D415E44AFE9D, 0x03C097E0, 2 -> 1, [0x00: Arg]),
    spec!(SetEntityLightsEnabled, 0xE2F865451423ED79, 0x03C14580, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(IsEntityOnFire, 0x31DA83C1E4283C8E, 0x03C0E2C0, 2 -> 1, [0x00: Arg]),
    // START_ENTITY_FIRE(entity, size, -1, 0): size 0.5 to 1000.0 in the scripts.
    spec!(StartEntityFire, 0x5BB297DD3B238BE7, 0x03C16D70, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Int(-1), 0x20: Int(0)]),
    // STOP_ENTITY_FIRE(entity, 0, 1): 29 of 35 calls.
    spec!(StopEntityFire, 0x3BF3E1677C6F8AE2, 0x03C17470, 4 -> 0, [0x00: Arg, 0x10: Int(0), 0x18: Int(1)]),
    // SET_VEHICLE_INDIVIDUAL_DOORS_LOCKED(vehicle, door, lock state): doors 0 to 5, states 0 to 2.
    spec!(SetVehicleIndividualDoorsLocked, 0x6A33BF09560E28AE, 0x04A93910, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetVehicleDoorLockStatus, 0xB0DB962C379802EB, 0x04A86480, 2 -> 1, [0x00: Arg]),
    // SET_VEHICLE_DOOR_BROKEN(vehicle, door, delete): every call passes 1 last.
    spec!(SetVehicleDoorBroken, 0x5E39287F699930DF, 0x04A92BC0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetVehicleHasUnbreakableLights, 0xFD75FA0D36FC7AA1, 0x04A93720, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetAllowVehicleExplodesOnContact, 0x12821C6072CDCF5F, 0x04A8DFF0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemoveVehicleWindow, 0xEA0D220E8BA0EA5D, 0x04A8D2D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(GetVehiclePetrolTankHealth, 0x92AF6741E1A564CA, 0x04A87020, 2 -> 1, [0x00: Arg]),
    // EXPLODE_VEHICLE(vehicle, 1, 0, no culprit): 71 of 93 calls; the culprit handle (+0x20, 16 bytes) is zeroed.
    spec!(ExplodeVehicle, 0x13A896288A231261, 0x04A81600, 6 -> 0, [0x00: Arg, 0x10: Int(1), 0x18: Int(0), 0x20: Int(0), 0x28: Int(0)]),
    spec!(SetHornEnabled, 0xF7A6B2F189297C3E, 0x04BF8AE0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetSirenWithNoDriver, 0x4691430DE010F97C, 0x04BF9430, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    // GET_BEST_PED_WEAPON(ped, 0, 1): 825 of 873 calls.
    spec!(GetBestPedWeapon, 0x7477751D7B7C1671, 0x04A821A0, 4 -> 1, [0x00: Arg, 0x10: Int(0), 0x18: Int(1)]),
    // GET_CURRENT_PED_WEAPON(ped, &weapon, 0, 0): the form in every sampled call.
    spec!(GetCurrentPedWeapon, 0x465FE2ABC5781BB4, 0x04A82950, 5 -> 1, [0x00: Arg, 0x10: Out(0, 1), 0x18: Int(0), 0x20: Int(0)]),
    spec!(IsWeaponAGun, 0x114246A28FA41D68, 0x04A8AE30, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponMeleeWeapon, 0x2BDFBF256A6C7C23, 0x04A8B250, 1 -> 1, [0x00: Arg]),
    // GET_WANTED_SCORE(player): the same two-cell player argument as GET_PLAYER_WANTED_LEVEL.
    spec!(GetWantedScore, 0xB7E09B7422A029FE, 0x03E88620, 2 -> 1, [0x00: Arg]),
    spec!(GetMaxWantedLevel, 0x1D4867B52FB3052E, 0x03E86760, 0 -> 1, []),
    spec!(IsPlayerWantedLevelGreater, 0xDBCDB3C91E3F52B3, 0x03E8C860, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    // ADD_TO_CLOCK_TIME(hours, minutes, seconds), such as (0, 15, 0).
    spec!(AddToClockTime, 0x88FE2CC95483DAE3, 0x03CCD6D0, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(GetClockDayOfWeek, 0x804CFF89B22FD2B3, 0x03CD0DC0, 0 -> 1, []),
    spec!(GetNextWeatherTypeHashName, 0x09D5557CAEFDE2C9, 0x03E86810, 0 -> 1, []),
    spec!(GetPrevWeatherTypeHashName, 0x4358CD16B414BD51, 0x03E86EC0, 0 -> 1, []),
    // Outfits: the character's name hash and the outfit hash, 4 bytes each
    // (the scripts pass literals such as CaL 0xF7550E55).
    spec!(GetPerscharOutfit, 0x8213FCAC2369AA2B, 0x04BCDFE0, 1 -> 1, [0x00: Arg]),
    spec!(SetPerscharOutfit, 0x12E2F421D207632D, 0x04BDAE40, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    // Mod menu, fourth batch
    spec!(SetPedMoveRateOverride, 0x5AF5C62EF7A407F0, 0x04BD6370, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedMaxTimeUnderwater, 0xD7261ADD945BD73A, 0x04BD9A50, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedMaxTimeInWater, 0xF99DEEC2BC37AE96, 0x04BD99C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedDrunkness, 0xA4FB052CBF9330AA, 0x04BD8C40, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetPedDrunkness, 0xB965429790489BBD, 0x04BCF050, 2 -> 1, [0x00: Arg]),
    spec!(SetPedHeadshotDamageMultiplier, 0xDC4745A9D456E737, 0x04BD90D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetAccuracyAgainstLocalPlayerModifier, 0xE899752C3DD99559, 0x04BD5870, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPlayerDefenseTypeModifier, 0x1AC032FA6C0B6635, 0x04507DB0, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(SetAiPlayerDefenseModifierAgainstAi, 0x6C50D96D6EBF8E00, 0x04505F10, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetAiMeleeWeaponDamageModifier, 0x22BE8DAB99B9F212, 0x04BDD200, 1 -> 0, [0x00: Arg]),
    spec!(ResetAiMeleeWeaponDamageModifier, 0x2E29C3C0B91A9583, 0x04BDD150, 0 -> 0, []),
    spec!(IsPlayerDead, 0x98670C68D163C034, 0x04503060, 1 -> 1, [0x00: Arg]),
    spec!(IsPlayerPlaying, 0x93551A734004CA67, 0x04503310, 1 -> 1, [0x00: Arg]),
    spec!(SetPedGravity, 0x495269F5600BB849, 0x04BD8F40, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedFatallyInjured, 0xA912A57F27C6BAF8, 0x04BD0580, 2 -> 1, [0x00: Arg]),
    spec!(IsPedAPlayer, 0x73934974EDACB3CB, 0x04BCFB50, 2 -> 1, [0x00: Arg]),
    spec!(GetPedCauseOfDeath, 0x4D2D23A6E9001BD5, 0x04BCC0F0, 2 -> 1, [0x00: Arg]),
    spec!(SetPedWetnessAmount, 0x8F175D3406300A44, 0x04BDAAC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedSweat, 0xA69C82E0D84FBFA0, 0x04BDA790, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleHandbrake, 0x3B1668EF6E41AE51, 0x04A93540, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleUndriveable, 0x8EC5D56B9177B454, 0x04A94DA0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(IsVehicleDriveable, 0xF09D8C864792D64E, 0x04A89B90, 4 -> 1, [0x00: Arg, 0x10: Int(0), 0x18: Int(0)]),
    spec!(SetVehicleHasStrongAxles, 0x5BA55E03DADDAC37, 0x04A936C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDisableVehiclePetrolTankDamage, 0x5DFFE3EBA86A0418, 0x04A808D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleMudLevel, 0x9B34CD75B2EA1B68, 0x04A906D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleWetLevel, 0x9042E078A5544F60, 0x04A94E90, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(GetDriverOfVehicle, 0x9C8175D8D69C4A3E, 0x04A82E70, 2 -> 2, [0x00: Arg]),
    spec!(SetVehicleInfluencesWantedLevel, 0x02AFE25D3E7BD0BF, 0x04A93970, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleIsStolen, 0x200DA36593CD037E, 0x04A93AF0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(IsVehicleStopped, 0x8CECADBE873CCEE5, 0x04A8A960, 2 -> 1, [0x00: Arg]),
    spec!(IsVehicleOnAllWheels, 0xD69AB11FF2A2EE6A, 0x04A8A420, 2 -> 1, [0x00: Arg]),
    spec!(GetRainLevel, 0x3ECFDDB46CE4A0B3, 0x03E87050, 0 -> 1, []),
    spec!(GetWindSpeed, 0xFBEEAF5B004818B1, 0x03E88B10, 0 -> 1, []),
    spec!(GetSnowLevel, 0xBE41E8F6E1A28D8F, 0x03E87BD0, 0 -> 1, []),
    spec!(ForceLightningFlashAtCoords, 0x2E86A683986BCAC8, 0x03E84760, 2 -> 0, [0x00: Arg]),
    spec!(GetFrameCount, 0x030EFF3E882056A7, 0x03E85700, 0 -> 1, []),
    spec!(GetFinalRenderedCamFov, 0xE1AF7095FB508868, 0x03CD2FD0, 0 -> 1, []),
    spec!(GetFinalRenderedCamCoord, 0x13D4BE90ACAD1FDA, 0x03CD2F10, 0 -> 2, []),
    spec!(GetFinalRenderedCamRot, 0x7A22D9359FD97A42, 0x03CD3090, 1 -> 2, [0x00: Int(2)]),
    spec!(GetWantedLevelThreshold, 0x708270F8E4E5C4CA, 0x03E88540, 1 -> 1, [0x00: Arg]),
    // Pointer outputs
    // GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD(position, &z, &normal): the
    // wrapper hands both pointers to a probe from the position down to
    // z = -1000.0. That stores z as 4 bytes (`vmovss`, 0.0 on a miss) and the
    // normal as 16 bytes with an aligned `vmovaps` (zero on a miss); all 370
    // script calls pass the normal at an even local. The result cell is the
    // hit flag (`movzx`). A non-finite position returns 0 and writes nothing.
    spec!(GetGroundZAndNormalFor3dCoord, 0x9CE61954D5D63565, 0x03E85910, 4 -> 1, [0x00: Arg, 0x10: Out(0, 1), 0x18: Out(2, 2)]),
    // Vehicle tasks, first generated with RDR2's separate x, y and z, which put
    // y in the vector's z lane and shifted every later argument by a cell.
    // TASK_VEHICLE_DRIVE_TO_DESTINATION(driver, vehicle, destination, speed,
    // driving flags, mode, stop range, second range, bool, bool): the wrapper
    // loads a 16-byte vector at +0x20, floats at +0x30/+0x48/+0x50, ints at
    // +0x38/+0x40, and tests +0x58 and +0x60 for zero.
    spec!(TaskVehicleDriveToDestination, 0xEBCABA7C80DBE5F2, 0x044C9250, 13 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg, 0x50: Arg, 0x58: Arg, 0x60: Arg]),
    // TASK_VEHICLE_DRIVE_STRAIGHT_TO_POINT(driver, vehicle, target, speed,
    // float, int, bool): vector at +0x20, floats at +0x30/+0x38, an int at
    // +0x40, and +0x48 tested for zero.
    spec!(TaskVehicleDriveStraightToPoint, 0x69A0F5D6F7600D04, 0x044C9390, 10 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg]),
    // More natives first generated with separate x, y and z floats where the
    // wrapper loads one 16-byte vector; the later cells shifted with them.
    // ADD_VEG_MODIFIER_SPHERE(centre, radius, int, int, entity): vector at +0x00, a
    // float at +0x10, ints at +0x18/+0x20, and a 16-byte handle at +0x28 that
    // the engine resolves when it is not zero. Returns an int.
    spec!(AddVegModifierSphere, 0xA88BA18B05AF086D, 0x03C05190, 7 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    // CREATE_MODEL_HIDE(centre, radius, model, bool, bool): vector at +0x00, a
    // float at +0x10, the model at +0x18, and +0x20 and +0x28 tested for zero.
    spec!(CreateModelHide, 0x04C3BBD9F967B74C, 0x03C06BC0, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    // HAS_ENTITY_CLEAR_LOS_TO_COORD(entity, point, bool, bool): handle at +0x00,
    // vector at +0x10, and +0x20 and +0x28 tested for zero.
    spec!(HasEntityClearLosToCoord, 0x394591B3F36240B7, 0x03C0D220, 6 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg]),
    // IS_POSITION_OCCUPIED(point, range, five bools, entity to ignore, bool):
    // vector at +0x00, a float at +0x10, +0x18 to +0x38 tested for zero, a
    // 16-byte handle at +0x40, and +0x50 tested for zero.
    spec!(IsPositionOccupied, 0xBC7CEFEA7DA35C12, 0x03E8C290, 11 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x50: Arg]),
    // SET_CAM_COORD(cam, position, bool): an int at +0x00, vector at +0x08, and
    // +0x18 tested for zero.
    spec!(SetCamCoord, 0x611B6219061182BE, 0x03CD6540, 4 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    // SET_CAM_ROT(cam, rotation, rotation order, bool): an int at +0x00, vector
    // at +0x08, an int at +0x18, and +0x20 tested for zero.
    spec!(SetCamRot, 0xF52878E69C20597E, 0x03CD67E0, 5 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x20: Arg]),
    // SET_POSITION_FOR_NULL_CONV_PED(int, int, position): ints at +0x00/+0x08
    // and a vector at +0x10.
    spec!(SetPositionForNullConvPed, 0x0D0F4AF9CC1C3939, 0x04BF9220, 4 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    // SPAWNPOINTS_START_SEARCH(centre, float, float, int, float, int, float,
    // float): vector at +0x00, floats at +0x10/+0x18/+0x28/+0x38/+0x40 and
    // ints at +0x20/+0x30.
    spec!(SpawnpointsStartSearch, 0x6F52AD9BD206FC73, 0x04BDC280, 9 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    // WAYPOINT_PLAYBACK_START_SHOOTING_AT_COORD(ped, target, bool, int, float):
    // the ped handle at +0x00, vector at +0x10, +0x20 tested for zero, an int
    // at +0x28 and a float at +0x30. The generator had seven ints.
    spec!(WaypointPlaybackStartShootingAtCoord, 0x3362498EFA85DA30, 0x04A975E0, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg]),
    // _REGISTER_HATED_TARGETS_IN_AREA(ped, centre, radius, bool): handle at
    // +0x00, vector at +0x10, a float at +0x20, and +0x28 tested for zero.
    spec!(RegisterHatedTargetsInArea, 0x5C7123A3278C9102, 0x03CD5830, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg]),
    // _SET_ENTITY_COORDS_AND_HEADING_NO_OFFSET(entity, position, heading, bool,
    // bool, float): handle at +0x00, vector at +0x10, a float at +0x20, +0x28
    // and +0x30 tested for zero, and a float at +0x38.
    spec!(SetEntityCoordsAndHeadingNoOffset, 0xA3DF0FC3F6E71CA9, 0x03C135B0, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg]),
    // _SET_PAUSEMAP_COORDS_WITH_RADIUS(centre, radius, bool): vector at +0x00, a
    // float at +0x10, and +0x18 tested for zero.
    spec!(SetPausemapCoordsWithRadius, 0xB8D738A41F77B3E7, 0x044C3850, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    // Outfit collections. A collection handle is read as 4 bytes; an item
    // key as all 8 (item hash low, variant high); a ped as 16.
    spec!(RequestOutfitCollection, 0xF3C87E2F9F2FF6B1, 0x03E8F4A0, 0 -> 1, []),
    spec!(ReleaseOutfitCollection, 0x8D7FC24751107432, 0x03E8EE50, 1 -> 0, [0x00: Arg]),
    spec!(CopyAppearanceOfPedToOutfitCollection, 0xC4A66B60B1AB2291, 0x03E835F0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(CopyPedBaseOutfitToCollection, 0x01905CE10F8F2159, 0x03E836B0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(CopyPedOutfitToCollection, 0xB50C7619AE6B8700, 0x03E83710, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(InsertOutfitCollectionItem, 0x702229C7017811F7, 0x03E82810, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(RemoveOutfitCollectionItem, 0x015459341C6A1F83, 0x03E8F0B0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(RemoveOutfitCollectionItemsWithTag, 0xE046A2B252AF148F, 0x03E8F170, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    // (collection +0x00, outfit key +0x08 (8 bytes), ped +0x10, flags +0x20).
    spec!(ForceApplyOutfitFromCollectionToPed, 0x445E49C55E96BD9E, 0x03E84630, 5 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(GetActivePerscharOutfitHash, 0x191BF9A5317725A0, 0x03E848E0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetHandleOfPerscharOutfit, 0x0E21C2761D0FB0EB, 0x03E85A00, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    // (collection, &out, flags): the engine (0x3EB2840) stores a new script
    // array of item keys at out+0x00 and counts by kind at out+0x08..0x18.
    // Flags bit 0 keeps every item (otherwise some are filtered); scripts
    // pass 1.
    spec!(GetElementsOfOutfit, 0x279EBA5C6B88DD2F, 0x03E85370, 3 -> 1, [0x00: Arg, 0x08: Out(0, 3), 0x10: Int(1)]),
    // generated: gen_named_natives.py (begin)
    spec!(ActivateAudioSlowmoMode, 0x45D148872FEFFA2D, 0x04BF0730, 1 -> 0, [0x00: Arg]),
    spec!(ActivatePhysics, 0x0F1DF8CF8EFCEE52, 0x044FBB70, 2 -> 0, [0x00: Arg]),
    spec!(AddEntityToAudioMixGroup, 0x6601767FEAC68C54, 0x04BF0A10, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(AddExplosionWithUserVfx, 0xC5985661AC45DA60, 0x03C048A0, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg]),
    spec!(AddFleeTargetPed, 0x7DB69A82C6DC136A, 0x044BCA00, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(AddOwnedExplosion, 0x9B2B2FE927B56E85, 0x03C04BB0, 9 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(AddPedToConversation, 0xBBC6A9186A260B43, 0x04BF0B50, 4 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    spec!(AddPetrolTrailDecalInfo, 0x2FC2D1758CCAB049, 0x03C049B0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(AllowMotionBlurDecay, 0xD1FA2EF6BD12A94F, 0x03CCD830, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(AnimpostfxIsPreloadingByStackhash, 0x64792738A6157FF8, 0x03C0EDD0, 1 -> 1, [0x00: Arg]),
    spec!(AnimpostfxStopAll, 0xB39B02DE99A9F5F2, 0x03C17330, 0 -> 0, []),
    spec!(AreAllNavmeshRegionsLoaded, 0xE6B5C5157BEA26A4, 0x04BC6A80, 0 -> 1, []),
    spec!(AssistedMovementSetRouteProperties, 0x48E9D1E42AFFD287, 0x04A7ED80, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(AttachCamToEntity, 0x904F5A6D023F2080, 0x03CCD8E0, 6 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x28: Arg]),
    spec!(AttachCamToPedBone, 0xB3FCDB35203E1B5B, 0x03CCD950, 7 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x20: Arg, 0x30: Arg]),
    spec!(AudioIsMusicPlaying, 0xB01105C17BA003C5, 0x04BF5880, 0 -> 1, []),
    spec!(BeginTakeHighQualityPhoto, 0x5FE4CB1E5EA4003F, 0x03C05CC0, 0 -> 1, []),
    spec!(BlipAddForCoords, 0x09692FFDAAB262AC, 0x044BBFE0, 3 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(BlipAddModifier, 0x40E921D099D2C9B5, 0x044BC2F0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(BlipRemoveModifier, 0xC2873E904FA62842, 0x044BC550, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(BreakAllObjectFragmentBones, 0xBE5AA4907B9D41DC, 0x04C15F00, 2 -> 0, [0x00: Arg]),
    spec!(BusyspinnerIsOn, 0x209EC5DE7DC4084E, 0x044C0070, 0 -> 1, []),
    spec!(BusyspinnerOff, 0xF157B2F9A70BBE46, 0x044BCCC0, 0 -> 0, []),
    spec!(CanPedInCombatSeeTarget, 0x9EF2F8DE152BD21C, 0x04BC71C0, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(CanPedSeePedCached, 0x7D27C5CF626B8C34, 0x04BC73B0, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(ChalIsGoalActive, 0x68691478FB253C6D, 0x03CCDF30, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(ClearConversationHistory, 0xE34E91B0CC2AE07F, 0x04BF2900, 0 -> 0, []),
    spec!(ClearEntityLastDamageEntity, 0xB23102F044E65382, 0x03C063A0, 2 -> 0, [0x00: Arg]),
    spec!(ClearFacialIdleAnimOverride, 0xE114E7D08D9DA933, 0x04BC79F0, 2 -> 0, [0x00: Arg]),
    spec!(ClearFocus, 0x1B6C104179335083, 0x0445C750, 0 -> 0, []),
    spec!(ClearHdArea, 0xB1AD8D7227C4DDBC, 0x0445CE50, 0 -> 0, []),
    spec!(ClearPedBloodDamageByZone, 0xABF7260BA91C4873, 0x04BC7C20, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(ClearPedDamageDecalByZone, 0x1033B5D5ADC38651, 0x04BC7D10, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(ClearPedSecondaryTask, 0x06DF28F8E8931309, 0x044BD4D0, 2 -> 0, [0x00: Arg]),
    spec!(ClearRoomForEntity, 0x4035EC575E89D2A4, 0x03E83270, 2 -> 0, [0x00: Arg]),
    spec!(ClearSequenceTask, 0x63B77273C7BEBDD1, 0x044BD710, 1 -> 0, [0x00: Ref(0)]),
    spec!(CloseSequenceTask, 0x619C9F34C618D436, 0x044BD930, 1 -> 0, [0x00: Arg]),
    spec!(CountPedsInCombatWithTarget, 0x72FB8748ABF848D7, 0x03CCFA70, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(CountPedsInCombatWithTargetWithinRadius, 0xF54FF834CC94C2DF, 0x03CCF9C0, 6 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(CreateCamera, 0x15B993B9A8320786, 0x03CCFE80, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(CreateCameraWithParams, 0xD81D29F467466460, 0x03CCFEE0, 8 -> 1, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg]),
    spec!(CreateItemset, 0xCCDFF9A55E50E9F7, 0x03E83890, 1 -> 1, [0x00: Arg]),
    spec!(CreateNewScriptedConversation, 0xA8D551A92D36E5F4, 0x04BF3360, 1 -> 1, [0x00: Arg]),
    spec!(CreateTrackedPoint, 0xA839634604BFA34C, 0x03C06E50, 0 -> 1, []),
    spec!(CreateVolumeAggregate, 0x2ED60EF9A6090A3E, 0x04A802E0, 0 -> 1, []),
    spec!(DatabindingReadInt, 0x7DA68AEDA8F87B28, 0x044CCE30, 1 -> 1, [0x00: Arg]),
    spec!(DeactivateAudioSlowmoMode, 0x4CD9D3A92239CA2A, 0x04BF3490, 1 -> 0, [0x00: Arg]),
    spec!(DeactivateInteriorEntitySet, 0xF85AE000CC47E5D3, 0x03E93140, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(DecorExistOn, 0xCB9B2320262E3240, 0x03CDA370, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(DecorGetBool, 0x8E544E68210C0E4F, 0x03CDA3D0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(DecorGetInt, 0x889D0264BB249D8D, 0x03CDA430, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(DecorIsRegisteredAsType, 0x3F960D8D8DCAAD87, 0x03CDA590, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(DecorRegister, 0xB1C3C94CF4DAC29B, 0x03CDA690, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(DecorRemove, 0x85F775E2D4580A78, 0x03CDA720, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(DecorSetBool, 0x64E3C88D01D91B9F, 0x03CDA1B0, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(DecorSetInt, 0xAD59F6F01770B280, 0x03CDA220, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(DecorSetString, 0x00850203F98E3E5C, 0x03CDA300, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(DeleteAllTrains, 0x7A0E80085CEDF5EC, 0x04A804A0, 0 -> 0, []),
    spec!(DeleteEntity, 0x42E65B68B32C7387, 0x03C06FF0, 1 -> 0, [0x00: Ref(0)]),
    spec!(DeleteIncident, 0x9551F511A302F0F2, 0x03E83AB0, 1 -> 0, [0x00: Arg]),
    spec!(DeleteMissionTrain, 0xF8174A8FF2C9CF04, 0x04A804E0, 1 -> 0, [0x00: Ref(0)]),
    spec!(DeleteObject, 0x78DD3D9C6CE6EBD9, 0x04C12DE0, 1 -> 0, [0x00: Ref(0)]),
    spec!(DeletePed, 0x066C9A3A33F10EBF, 0x04BC9280, 1 -> 0, [0x00: Ref(0)]),
    spec!(DeleteVehicle, 0x73B58F071DF56F62, 0x04A80530, 1 -> 0, [0x00: Ref(0)]),
    spec!(DeleteVolume, 0xA3B9C5ACBC079810, 0x04A80580, 1 -> 0, [0x00: Arg]),
    spec!(DestroyCam, 0x2802AEBAB1981F49, 0x03CD00E0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(DestroyItemset, 0xEFAB646D8ED43960, 0x03E83B00, 1 -> 0, [0x00: Arg]),
    spec!(DestroyTrackedPoint, 0xEF6070E3C85A66DD, 0x03C07190, 1 -> 0, [0x00: Arg]),
    spec!(DetachCam, 0x14AA6AA9FA4BE224, 0x03CD0130, 1 -> 0, [0x00: Arg]),
    spec!(DetachEntity, 0x4071352C9B321629, 0x03C071E0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(DisableControlAction, 0xF863094301664992, 0x04BC94F0, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(DisableEntitymask, 0x5C23C2F2A366875D, 0x03C072F0, 0 -> 0, []),
    spec!(DisablePedInjuredOnGroundBehaviour, 0x31DD415D8CC3782B, 0x04BC9660, 2 -> 0, [0x00: Arg]),
    spec!(DisablePedPainAudio, 0x6BF04F17565BE3E1, 0x04BF8BC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(DoesAnimDictExist, 0xF280EAF2AC80BB34, 0x04468BB0, 1 -> 1, [0x00: Arg]),
    spec!(DoesBlipExist, 0xBF7F4C4E327D05E8, 0x044BDB20, 1 -> 1, [0x00: Arg]),
    spec!(DoesCamExist, 0x89B028FBEAC52BA8, 0x03CD0250, 1 -> 1, [0x00: Arg]),
    spec!(DoesEntityBelongToThisScript, 0x341ECCCD9DD4E67F, 0x03C074B0, 2 -> 1, [0x00: Arg]),
    spec!(DoesEntityHaveDrawable, 0x5650E9B5DFB780F2, 0x03C07570, 2 -> 1, [0x00: Arg]),
    spec!(DoesEntityHavePhysics, 0x4D5F4AE35AED4C0E, 0x03C075F0, 2 -> 1, [0x00: Arg]),
    spec!(DoesNavmeshBlockingObjectExist, 0xB4ECDC66F1514F24, 0x04BC9840, 1 -> 1, [0x00: Arg]),
    spec!(DoesParticleFxLoopedExist, 0x9E1770D5622A500A, 0x03C07810, 1 -> 1, [0x00: Arg]),
    spec!(DoesPickupExist, 0x52BF8B2E503E358A, 0x04C12F20, 2 -> 1, [0x00: Arg]),
    spec!(DoesPickupObjectExist, 0x0825515C26104924, 0x04C12F80, 2 -> 1, [0x00: Arg]),
    spec!(DoesPlayerVehHaveRadio, 0x0045375EEF69681D, 0x04BF3610, 0 -> 1, []),
    spec!(DoesScriptWithNameHashExist, 0x609D7D7B5CB1768B, 0x04468C70, 1 -> 1, [0x00: Arg]),
    spec!(DoesStreamedTxdExist, 0x883D2D2F45FE9C4D, 0x044BDB80, 1 -> 1, [0x00: Arg]),
    spec!(DoesVolumeExist, 0x124CCD5C6D5872F4, 0x04A811A0, 1 -> 1, [0x00: Arg]),
    spec!(DoorSystemGetIsPhysicsLoaded, 0x03F702CB2068322B, 0x03CD02B0, 1 -> 1, [0x00: Arg]),
    spec!(DrawLightWithRange, 0xF206D80B2D261FB3, 0x03C07A90, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(EnableAmbientRoadPopulation, 0x1ADD715E436F420B, 0x044FE670, 0 -> 0, []),
    spec!(EnableEntitymask, 0x85AB03EB0552DC21, 0x03C07E50, 0 -> 0, []),
    spec!(EnableStallWarningSounds, 0x9808304D3EA6F829, 0x04BF38D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(EndPetrolTrailDecals, 0x6CC0C4A9F1ED9551, 0x03C07F80, 0 -> 0, []),
    spec!(EventsUiIsPending, 0x9C0D08DD9812A586, 0x044CC5C0, 1 -> 1, [0x00: Arg]),
    spec!(EventsUiPopMessage, 0x0B7137C67175DC96, 0x044CCC00, 1 -> 0, [0x00: Arg]),
    spec!(ExplodePedHead, 0x5C72F0C5D2FA312C, 0x04BCF150, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(FindAllAttachedCarriableEntities, 0xC5BC713F4A53174D, 0x04BC9CC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(FixObjectFragment, 0xB83742EA063E97EC, 0x04C15F60, 2 -> 0, [0x00: Arg]),
    spec!(ForceEntityAiAndAnimationUpdate, 0xC2B0E577B36169B8, 0x03C08850, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(ForceInstantLegIkSetup, 0x0592F83B12C38952, 0x04BC9F90, 2 -> 0, [0x00: Arg]),
    spec!(ForcePedAiAndAnimationUpdate, 0xEDB7D5E5DDF7BC7F, 0x04BC9FF0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(ForcePedToOpenParachute, 0xF4B8DDDEE91BD17F, 0x04BCA190, 2 -> 0, [0x00: Arg]),
    spec!(FreeMemoryForHighQualityPhoto, 0xC690FFD52BAAB827, 0x03C08970, 0 -> 0, []),
    spec!(GetActiveVehicleMissionType, 0x1A12B354ACB51459, 0x044BE3E0, 2 -> 1, [0x00: Arg]),
    spec!(GetAngleBetween2dVectors, 0x79F684442F201E3B, 0x03E84B50, 4 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetAnimalTuningBoolParam, 0xB5C699FCE3E66C7D, 0x03C05520, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetApproxFloorForPoint, 0xB0D1AE7ACC9AEE5C, 0x04BCA5B0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetApproxHeightForPoint, 0x12754704D63DB404, 0x04BCA620, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetAttributeRank, 0xD6FBF21F5B371DC1, 0x04BF3BE0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetBlipCoords, 0x684259FCDFE3CE68, 0x044BE560, 1 -> 2, [0x00: Arg]),
    spec!(GetCamCoord, 0xD560FCBB94ED0EE3, 0x03CD0B80, 1 -> 2, [0x00: Arg]),
    spec!(GetCamFov, 0xF594F09F7EFE2CD5, 0x03CD0C40, 1 -> 1, [0x00: Arg]),
    spec!(GetCamRot, 0xDAB18776640694A8, 0x03CD0CA0, 2 -> 2, [0x00: Arg, 0x08: Arg]),
    spec!(GetCarriableEntityState, 0x3C9102249E6EBDF6, 0x03C08EC0, 2 -> 1, [0x00: Arg]),
    spec!(GetCgoffset, 0x585CC9ED7DEB5B4A, 0x044FED00, 2 -> 2, [0x00: Arg]),
    spec!(GetClosestFirePos, 0x80BB7D9E49B9049A, 0x03C08F80, 3 -> 1, [0x00: Out(0, 2), 0x08: Arg]),
    spec!(GetClosestPointOnLine, 0x65313A107C5339A2, 0x03E834F0, 7 -> 2, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg]),
    spec!(GetCombatFloat, 0xFAF7F6F5AD20075E, 0x03CD0FA0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetControlHowLongAgo, 0x6D512745282DD0AA, 0x04BC8AE0, 1 -> 1, [0x00: Arg]),
    spec!(GetControlNormal, 0xACD84A9C13C36472, 0x04BCA980, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetControlUnboundNormal, 0x13ADF63AA47B2F63, 0x04BCA9E0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetControlValue, 0x9792D3D826A18617, 0x04BCAA40, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetCurrentLanguage, 0x397CA033246E825A, 0x03E93220, 0 -> 1, []),
    spec!(GetCurrentPedWeaponEntityIndex, 0x650F4A03C4C6F56C, 0x04A82850, 3 -> 2, [0x00: Arg, 0x10: Arg]),
    spec!(GetCurrentScriptedConversationLine, 0x76F3D6A5B7FCA811, 0x04BF4AB0, 1 -> 1, [0x00: Arg]),
    spec!(GetCurrentTargetForPed, 0x6BFF5F4A3299015D, 0x03CD1250, 2 -> 2, [0x00: Arg]),
    spec!(GetCurrWeatherState, 0xCBD0EB0DF539864D, 0x03E889D0, 3 -> 0, [0x00: Out(0, 1), 0x08: Out(1, 1), 0x10: Out(2, 1)]),
    spec!(GetDiscoverableNameHashAndTypeForEntity, 0xC4007492FEC69C85, 0x03C09590, 3 -> 1, [0x00: Arg, 0x10: Out(0, 1)]),
    spec!(GetEntityAttachedTo, 0x75A99B7EA928EC77, 0x03C09A90, 2 -> 2, [0x00: Arg]),
    spec!(GetEntityBoneIndexByName, 0x3893EDB145357016, 0x03C09B00, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetEntityHeight, 0xBB8B4C8AD6921437, 0x03C0A020, 6 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(GetEntityLodDist, 0xD56B797C20DBF2F3, 0x03C0A310, 2 -> 1, [0x00: Arg]),
    spec!(GetEntityPlayerIsFreeAimingAt, 0xF47CF152597E83EE, 0x044FF1E0, 2 -> 1, [0x00: Arg, 0x08: Out(0, 2)]),
    spec!(GetEntityPopulationType, 0x492847A4521D779D, 0x03C0A5A0, 2 -> 1, [0x00: Arg]),
    spec!(GetEntitySubmergedLevel, 0xC02617CEB5883C08, 0x03C0A970, 2 -> 1, [0x00: Arg]),
    spec!(GetEntityType, 0x5B994B1F68096953, 0x03C0A9E0, 2 -> 1, [0x00: Arg]),
    spec!(GetEntityUprightValue, 0xAE9F3C41A9C67419, 0x03C0AA40, 2 -> 1, [0x00: Arg]),
    spec!(GetGameplayCamRelativeHeading, 0xFB7667553B540AC9, 0x03CD1F00, 0 -> 1, []),
    spec!(GetGameplayCamRelativePitch, 0x57FC07D866552144, 0x03CD1F60, 0 -> 1, []),
    spec!(GetGpsBlipRouteFound, 0x41605FF979625534, 0x0445E010, 0 -> 1, []),
    spec!(GetGpsBlipRouteLength, 0x0A37557A444BA3C3, 0x0445E060, 0 -> 1, []),
    spec!(GetHeadingFromVector2d, 0x06D8E39DC72ADFD0, 0x03E85AB0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetHudScreenPositionFromWorldPosition, 0x710EF4BD4C637E9D, 0x044BE7A0, 4 -> 1, [0x00: Arg, 0x10: Out(0, 1), 0x18: Out(1, 1)]),
    spec!(GetIndexedItemInItemset, 0xF05489EDD8A5D1D3, 0x03E85C20, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetInteriorAtCoords, 0xA3B96F8F322C9361, 0x03E85D40, 2 -> 1, [0x00: Arg]),
    spec!(GetInteriorFromCollision, 0xDE705969AFAB2E5A, 0x03E93280, 2 -> 1, [0x00: Arg]),
    spec!(GetInteriorFromEntity, 0xA89B909E4BE89767, 0x03E85E00, 2 -> 1, [0x00: Arg]),
    spec!(GetInteriorFromPrimaryView, 0x0EDA39AA4375D7E0, 0x03E85E60, 0 -> 1, []),
    spec!(GetInteriorLocationAndNamehash, 0xC3D4FD797BAE1782, 0x03E85EB0, 3 -> 0, [0x00: Arg, 0x08: Out(0, 2), 0x10: Out(2, 1)]),
    spec!(GetIsAnimal, 0x0BAB99D665EFF0E3, 0x03C0B060, 2 -> 1, [0x00: Arg]),
    spec!(GetIsCarriableEntity, 0xBC363069F33018D4, 0x044BE8F0, 2 -> 1, [0x00: Arg]),
    spec!(GetIsTaskActive, 0x3855BEAA4F89FCCE, 0x044BEC30, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetIsWaypointRecordingLoaded, 0x5FF9C3A234B17417, 0x04A83BF0, 1 -> 1, [0x00: Arg]),
    spec!(GetItemsetSize, 0x539FE756AA0D1C8A, 0x03E85FE0, 1 -> 1, [0x00: Arg]),
    spec!(GetItemInteractionState, 0x390A1492955C235D, 0x044BEF20, 2 -> 1, [0x00: Arg]),
    spec!(GetJackTarget, 0x6042CBD2AB795862, 0x04BCB490, 2 -> 2, [0x00: Arg]),
    spec!(GetKeyForEntityInRoom, 0x61E0B9FCD8284908, 0x03E86270, 2 -> 1, [0x00: Arg]),
    spec!(GetLastPedInVehicleSeat, 0x011502588BA7C4E6, 0x04A83EA0, 3 -> 2, [0x00: Arg, 0x10: Arg]),
    spec!(GetMaxAmmo, 0x85DF36CC23E9EDD3, 0x04A842E0, 4 -> 1, [0x00: Arg, 0x10: Out(0, 1), 0x18: Arg]),
    spec!(GetMeleeTargetForPed, 0xED6802C6E75C1611, 0x04BCB5B0, 2 -> 2, [0x00: Arg]),
    spec!(GetMillisecondsPerGameMinute, 0x9AFE13AD1B3472ED, 0x03CD24F0, 0 -> 1, []),
    spec!(GetModelDimensions, 0x2FAB58182347222A, 0x03E867B0, 3 -> 0, [0x00: Arg, 0x08: Out(0, 2), 0x10: Out(2, 2)]),
    spec!(GetMusicPlaytime, 0x3BEBAF84185F2DC2, 0x04BF45E0, 0 -> 1, []),
    spec!(GetNavmeshRouteDistanceRemaining, 0x238B29D2390A3F43, 0x044BF0B0, 4 -> 1, [0x00: Arg, 0x10: Out(0, 1), 0x18: Out(1, 1)]),
    spec!(GetNavmeshRouteResult, 0xC7D5F0579CD17CE0, 0x044BF140, 2 -> 1, [0x00: Arg]),
    spec!(GetNetworkTime, 0x605594B785AB7801, 0x04C13730, 0 -> 1, []),
    spec!(GetNetworkTimeAccurate, 0x06DFF16076FDC044, 0x04C136E0, 0 -> 1, []),
    spec!(GetNumberOfFiresInRange, 0x0519E1F7069E8439, 0x03C0BC20, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetNumModelsInPopulationSet, 0x2F1B8A9B5E1CE8E1, 0x045008C0, 1 -> 1, [0x00: Arg]),
    spec!(GetNumUnlockedRadioStations, 0xAF1FE2180E9DF134, 0x04BF4630, 0 -> 1, []),
    spec!(GetOffsetFromCoordAndHeadingInWorldCoords, 0x1FCA5ECCE9C1DAD2, 0x04C139B0, 5 -> 2, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetOffsetFromEntityGivenWorldCoords, 0xD3651963B68394E5, 0x03C0BC90, 4 -> 2, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedsJacker, 0x93E1FB3064ED723C, 0x04BCDCA0, 2 -> 2, [0x00: Arg]),
    spec!(GetPedAccuracy, 0x1343F329C80B52A9, 0x04BCB8E0, 2 -> 1, [0x00: Arg]),
    spec!(GetPedBlackboardScriptBool, 0x6D246732B6ED201B, 0x04BCBD60, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedBlackboardScriptFloat, 0xBACEE1485D602FF2, 0x04BCBDC0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedBlackboardScriptInt, 0x67070F9848E46E4C, 0x04BCBEB0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedBoneCoords, 0xBF1794B1E83F8039, 0x04BCBF70, 5 -> 2, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetPedBoneIndex, 0x41A551CEC0BD72F7, 0x04BCBFF0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedCombatMovement, 0x03514C0A2156DBED, 0x03CD2B20, 2 -> 1, [0x00: Arg]),
    spec!(GetPedCombatRange, 0x2471D05F0626080D, 0x03CD2BA0, 2 -> 1, [0x00: Arg]),
    spec!(GetPedDefensiveAreaPosition, 0x9226B32EC3F94787, 0x03CDA120, 3 -> 2, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedDesiredMoveBlendRatio, 0x357AEC127AE82B59, 0x044BF300, 2 -> 1, [0x00: Arg]),
    spec!(GetPedGrappleState, 0x68E5597FDCEE0EA2, 0x04BCC780, 2 -> 1, [0x00: Arg]),
    spec!(GetPedIsBeingGrappled, 0x4A74FBEAC42030DA, 0x04BCCDB0, 2 -> 1, [0x00: Arg]),
    spec!(GetPedIsGrappling, 0xEE449C98F1661C40, 0x04BCCF40, 2 -> 1, [0x00: Arg]),
    spec!(GetPedLastDamageBone, 0x42615B6328A69F09, 0x04BDCFE0, 3 -> 1, [0x00: Arg, 0x10: Out(0, 1)]),
    spec!(GetPedModelNameInPopulationSet, 0xCC48EC61C1505E3A, 0x04500A30, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetPedParachuteState, 0x833686498630267D, 0x04BCD4C0, 2 -> 1, [0x00: Arg]),
    spec!(GetPedRelationshipGroupDefaultHash, 0xE84E1C71BD022F0F, 0x04BCD640, 2 -> 1, [0x00: Arg]),
    spec!(GetPedSourceOfDeath, 0x147B8D736C3749B2, 0x04BCD860, 2 -> 2, [0x00: Arg]),
    spec!(GetPedTimeOfDeath, 0xCEE51675E1677E84, 0x04BCD9C0, 2 -> 1, [0x00: Arg]),
    spec!(GetPedToPlayerWeaponDamageModifier, 0xF51D11EB6C918352, 0x04BDD050, 2 -> 1, [0x00: Arg]),
    spec!(GetPedWaypointProgress, 0xAFFE1F6BD8DF5558, 0x04A85360, 2 -> 1, [0x00: Arg]),
    spec!(GetPickupObject, 0x9CF4DA51AF6643AA, 0x04C13B20, 2 -> 2, [0x00: Arg]),
    spec!(GetPlayersLastVehicle, 0xF4F4E615D069188D, 0x04501530, 0 -> 2, []),
    spec!(GetPlayerPed, 0x2DFE46C8D8A0DAA1, 0x045013E0, 1 -> 2, [0x00: Arg]),
    spec!(GetPlayerRadioStationIndex, 0x3F95236C1750883B, 0x04BF4920, 0 -> 1, []),
    spec!(GetRealWorldTime, 0x7F4740FDD1FC90FB, 0x03E87170, 0 -> 1, []),
    spec!(GetRelationshipBetweenPeds, 0xF1508EDE145A52C5, 0x04BCE450, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetRoomKeyFromEntity, 0x14AD5039F891B91F, 0x03E876E0, 2 -> 1, [0x00: Arg]),
    spec!(GetScriptedCoverPointCoords, 0x03D5C17AA6B5EFD7, 0x044BF4D0, 1 -> 2, [0x00: Arg]),
    spec!(GetScriptTimeWithinFrameInMicroseconds, 0x3A7999839CDE6897, 0x03E87A70, 0 -> 1, []),
    spec!(GetSeatPedIsTryingToEnter, 0x29BE432D90B37A53, 0x04BCE880, 2 -> 1, [0x00: Arg]),
    spec!(GetSequenceProgress, 0x01E1CACCFF56FEF3, 0x044BF590, 2 -> 1, [0x00: Arg]),
    spec!(GetStatusOfSaveHighQualityPhoto, 0x8BF6DC7C2999C13C, 0x03C0C7C0, 0 -> 1, []),
    spec!(GetStatusOfSortedListOperation, 0x8BF742F34D776B32, 0x03C0C810, 0 -> 1, []),
    spec!(GetStatusOfTakeHighQualityPhoto, 0xC334E8DAB5C258B3, 0x03C0C860, 0 -> 1, []),
    spec!(GetSystemTime, 0xE81CA5834180DDAB, 0x03E87E10, 0 -> 1, []),
    spec!(GetSystemTimeStep, 0x51C501E3C0CE8D01, 0x03E87DD0, 0 -> 1, []),
    spec!(GetTimecycleModifierIndex, 0x6C1D4C2C58FAC6BD, 0x03C0C9D0, 0 -> 1, []),
    spec!(GetTimeDifference, 0xE2B9000F5D3903FC, 0x04C13D70, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetTrainCarriage, 0xB3246CD32F04F6C5, 0x04A85F50, 3 -> 2, [0x00: Arg, 0x10: Arg]),
    spec!(GetTransportConfigFlag, 0x33E332430C7D36D3, 0x04BF4F60, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetVehicleMaxNumberOfPassengers, 0xEA19D1F9563AA0E3, 0x04A84370, 2 -> 1, [0x00: Arg]),
    spec!(GetVehicleModelNumberOfSeats, 0x00C5E83C65A878C9, 0x04A86CF0, 1 -> 1, [0x00: Arg]),
    spec!(GetVehicleNodePosition, 0xDB211E0471728D00, 0x0445F5C0, 2 -> 0, [0x00: Arg, 0x08: Out(0, 2)]),
    spec!(GetVehicleNumberOfPassengers, 0x8832864DA60C0E9A, 0x04A83090, 2 -> 1, [0x00: Arg]),
    spec!(GetVehicleTrailerVehicle, 0x613CF8BE307985DC, 0x04A87240, 3 -> 1, [0x00: Arg, 0x10: Out(0, 2)]),
    spec!(GetVehicleWaypointProgress, 0x03991EA667DB3007, 0x04A87380, 2 -> 1, [0x00: Arg]),
    spec!(GetVehicleWaypointTargetPoint, 0x7461A442BE949D53, 0x04A873E0, 2 -> 1, [0x00: Arg]),
    spec!(GetVolumeCoords, 0xC59D079908F0FFFE, 0x04A87610, 1 -> 2, [0x00: Arg]),
    spec!(GetVolumeLockRequestStatus, 0xBA0A7DFD4CC59FBC, 0x04A87750, 1 -> 1, [0x00: Arg]),
    spec!(GetVolumeRotation, 0xEB76EEDDE798A436, 0x04A87810, 1 -> 2, [0x00: Arg]),
    spec!(GetVolumeScale, 0xBE922981C1D5DA4D, 0x04A87870, 1 -> 2, [0x00: Arg]),
    spec!(GetWaypointDistanceAlongRoute, 0x789C1B685A4896FA, 0x04A87A10, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetWeapontypeGroup, 0xAE6600DA1235EB35, 0x04A87C60, 1 -> 1, [0x00: Arg]),
    spec!(GetWorldPositionOfEntityBone, 0xCB97E35A7D305AF1, 0x03C0CCF0, 3 -> 2, [0x00: Arg, 0x10: Arg]),
    spec!(HasAnimDictLoaded, 0xFF64BF35D8009017, 0x04469400, 1 -> 1, [0x00: Arg]),
    spec!(HasAnimEventFired, 0xBFA0B5F8A7AE33B7, 0x03C0CDE0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(HasBulletImpactedInArea, 0x30BEE7EB3EAC1A43, 0x03E88DD0, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(HasClipSetLoaded, 0x25E33C4DE0DC2949, 0x044694C0, 1 -> 1, [0x00: Arg]),
    spec!(HasCollisionLoadedAroundEntity, 0xAD4630A3414E9FF6, 0x03C0CE60, 2 -> 1, [0x00: Arg]),
    spec!(HasCollisionLoadedAroundPosition, 0xEC63BA54940423B9, 0x03C0CEC0, 2 -> 1, [0x00: Arg]),
    spec!(HasEntityBeenDamagedByAnyObject, 0x7F32DC598C4489C7, 0x03C0CF80, 2 -> 1, [0x00: Arg]),
    spec!(HasEntityBeenDamagedByAnyPed, 0xD2AD278166CB163B, 0x03C0D050, 2 -> 1, [0x00: Arg]),
    spec!(HasEntityBeenDamagedByAnyVehicle, 0x219A3BDC96A283D9, 0x03C0D0B0, 2 -> 1, [0x00: Arg]),
    spec!(HasEntityBeenDamagedByEntity, 0xEEBC537984918413, 0x03C0D1A0, 6 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(HasEntityCollidedWithAnything, 0x38B06F0020E78AE1, 0x03C0D360, 2 -> 1, [0x00: Arg]),
    spec!(HasInstantFillVehiclePopulationFinished, 0xA1E703CED8FE2FE2, 0x04A88060, 0 -> 1, []),
    spec!(HasMotionTypeAssetLoaded, 0x5E332FCB7AB4364E, 0x04BCEE00, 3 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(HasNamedPtfxAssetLoaded, 0x6EC70A299A448D0D, 0x04469640, 1 -> 1, [0x00: Arg]),
    spec!(HasObjectBeenBroken, 0xB633BC1D754048F3, 0x04C13EE0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(HasStreamedTxdLoaded, 0xEAF6001B418DA6E2, 0x044BFB00, 1 -> 1, [0x00: Arg]),
    spec!(HasVehicleAssetLoaded, 0xB436EC3746CA0CEA, 0x04A883D0, 1 -> 1, [0x00: Arg]),
    spec!(InstantlyFillPedPopulation, 0xF06B837EB8A6338C, 0x04BCF1D0, 0 -> 0, []),
    spec!(InstantlyFillVehiclePopulation, 0xCFD94ED0E00FF24B, 0x04A88660, 0 -> 0, []),
    spec!(IsAimCamActive, 0x46F61F889670BA90, 0x03CD4100, 0 -> 1, []),
    spec!(IsAmbientSpeechDisabled, 0x95D3C0006CD3D2F6, 0x04BF42C0, 2 -> 1, [0x00: Arg]),
    spec!(IsAmbientSpeechPlaying, 0x66F840526F8D374B, 0x04BF5270, 2 -> 1, [0x00: Arg]),
    spec!(IsAnyHostilePedNearPoint, 0x4DAD90609788D24D, 0x04BCF450, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(IsAnySpeechPlaying, 0xA05C61368D6F8DCA, 0x04BF5580, 2 -> 1, [0x00: Arg]),
    spec!(IsBulletInArea, 0x788D286139AD02CF, 0x03E8BB80, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(IsCamActive, 0xE7EF47199C103381, 0x03CD3AE0, 1 -> 1, [0x00: Arg]),
    spec!(IsCamInterpolating, 0x55E842D4A87070E3, 0x03CD3B40, 1 -> 1, [0x00: Arg]),
    spec!(IsCamRendering, 0x3AC92C60BBEA0759, 0x03CD3BA0, 1 -> 1, [0x00: Arg]),
    spec!(IsCamShaking, 0x28CDFEA6D114BFD4, 0x03CD3C00, 1 -> 1, [0x00: Arg]),
    spec!(IsCollisionMarkedOutside, 0xAE81DA4D0D6EC694, 0x03E934B0, 2 -> 1, [0x00: Arg]),
    spec!(IsControlJustPressed, 0xE224B6D0A7FBE8EF, 0x04BCF540, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsControlJustReleased, 0x62C7BE19AF06BFDA, 0x04BCF5A0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsControlPressed, 0x6A8DA5B50C5DE432, 0x04BCF600, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsControlReleased, 0x0C7788229B711C18, 0x04BCF660, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsDoorClosed, 0xEEBA5EB63ACE1175, 0x03CD3FE0, 1 -> 1, [0x00: Arg]),
    spec!(IsEntityAnObject, 0x5C8A0210F5D85AB9, 0x03C0D940, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityAttached, 0x40A63F48119529C5, 0x03C0DC90, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityAttachedToAnyObject, 0x870FE54CCF93E09E, 0x03C0DB00, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityAttachedToAnyPed, 0x12D3576537BEEAC2, 0x03C0DB60, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityAttachedToAnyVehicle, 0xD18C98B6ED2091F2, 0x03C0DBC0, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityAttachedToEntity, 0x6B68FAC1EAB5C3AD, 0x03C0DC20, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsEntityAtCoord, 0xFD16B8E7A1A7CBD9, 0x03C0D9A0, 9 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(IsEntityAtEntity, 0x7C85D8093FA80FD4, 0x03C0DA40, 9 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(IsEntityAMissionEntity, 0xB24B442EEC7E6F09, 0x03C0D820, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityAPed, 0xD225B15A307E896E, 0x03C0D880, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityAVehicle, 0xA03313B33C26950B, 0x03C0D8E0, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityInAir, 0xB68DFF497791C813, 0x03C0DED0, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityInArea, 0xF5E9E6C1F3D9CB3B, 0x03C0DF30, 9 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(IsEntityInWater, 0x53BB98DC221A3EDA, 0x03C0E0A0, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityOccluded, 0x7B9BA9DBEBFE7717, 0x03C0E260, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityOnScreen, 0x272487E09EC3EA2A, 0x03C0E320, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityPlayingAnim, 0x593B6EB7211B62A3, 0x03C0E3E0, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(IsEntityStatic, 0x5F09479E79B97520, 0x03C0E4C0, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityTouchingEntity, 0xB3C37BDC65DCFB59, 0x03C0E5A0, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsEntityTouchingModel, 0x21468974D51C1437, 0x03C0E610, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsEntityUpright, 0x2B04D9A709095027, 0x03C0E680, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsEntityUpsidedown, 0xBE5526B5EF621C25, 0x03C0E6F0, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityVisibleToScript, 0x1880CDE50DEC38DB, 0x03C0E750, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityWaitingForWorldCollision, 0x23CEEE22A1E33D17, 0x03C0E830, 2 -> 1, [0x00: Arg]),
    spec!(IsEntryPointForSeatClear, 0x0B5C14A87F22334D, 0x04A88D10, 7 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(IsExplosionActiveInArea, 0x4005500F26917D51, 0x03C0E890, 5 -> 1, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    spec!(IsExplosionInArea, 0xEC5DA52C7C6E45BC, 0x03C0E900, 5 -> 1, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    spec!(IsExplosionInSphere, 0x27D3446F29D227B9, 0x03C0E9D0, 4 -> 1, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    spec!(IsFirstPersonAimCamActive, 0xB4913DED09CECB3A, 0x03CD4150, 0 -> 1, []),
    spec!(IsFirstPersonCameraActive, 0xE391F2AC5DB3E2CB, 0x03CD41A0, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(IsGameplayCamLookingBehind, 0x02FB2A5D701F2DB0, 0x03CD4210, 0 -> 1, []),
    spec!(IsGameplayCamRendering, 0xB7CB1BED799F158E, 0x03CD4260, 0 -> 1, []),
    spec!(IsGameplayCamShaking, 0x5F5B241015B3A0B5, 0x03CD42B0, 0 -> 1, []),
    spec!(IsInstantlyFillPedPopulationFinished, 0x01333AB0F11C0F28, 0x04BCF900, 0 -> 1, []),
    spec!(IsInteriorEntitySetActive, 0xEDA0A7BDCD7EF35D, 0x03E93510, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsInteriorReady, 0x2BA240376BEA9F2D, 0x03E8BDF0, 1 -> 1, [0x00: Arg]),
    spec!(IsInterpolatingFromScriptCams, 0x138F8EF9DAEDBE35, 0x03CD4400, 0 -> 1, []),
    spec!(IsInterpolatingToScriptCams, 0x82BEAB87BC5462A5, 0x03CD4450, 0 -> 1, []),
    spec!(IsIplActiveHash, 0xEF42C48328864646, 0x044698F0, 1 -> 1, [0x00: Arg]),
    spec!(IsItemsetValid, 0xAC10A3892CF89A2E, 0x03E8BEB0, 1 -> 1, [0x00: Arg]),
    spec!(IsLookInverted, 0xED7FFEF28849EDAC, 0x04BCF9C0, 0 -> 1, []),
    spec!(IsMapEntityPinned, 0x6AB078F6E00BBE28, 0x03C0ED20, 1 -> 1, [0x00: Arg]),
    spec!(IsMissionNewsStoryUnlocked, 0xA4B4E78B991B640A, 0x04BF5920, 1 -> 1, [0x00: Arg]),
    spec!(IsModelInCdimage, 0x8E930071290C4928, 0x044699E0, 1 -> 1, [0x00: Arg]),
    spec!(IsMoveBlendRatioRunning, 0xFE6656C62B279C93, 0x044C03C0, 1 -> 1, [0x00: Arg]),
    spec!(IsMoveBlendRatioSprinting, 0x0567EB1DDB5D528B, 0x044C0420, 1 -> 1, [0x00: Arg]),
    spec!(IsNavmeshLoadedInArea, 0xC06F9D5A07EC3819, 0x04BCFAE0, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedActiveInScenario, 0x7D37D33C55ECA06B, 0x0445FAB0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedArmed, 0xF5C1568E3496F097, 0x04A89230, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedBeingArrested, 0xBA0129776F5F60C5, 0x044C0500, 2 -> 1, [0x00: Arg]),
    spec!(IsPedBeingJacked, 0x20E676EC65B6801D, 0x04BCFCC0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedBeingStealthKilled, 0x2163A20D79C4DC10, 0x04BCFD40, 2 -> 1, [0x00: Arg]),
    spec!(IsPedBeingStunned, 0x4BEC7117B045331C, 0x04BCFDC0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedCarryingWeapon, 0x2BD74AAD0D65E791, 0x04A892B0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedCuffed, 0x436EF97A8B1AA64C, 0x044C05E0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedDefensiveAreaActive, 0xBABEDDB8459C2601, 0x03CD4620, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedDiving, 0x901064EEAAD847DB, 0x04BD0090, 2 -> 1, [0x00: Arg]),
    spec!(IsPedDoingDriveby, 0xE4070D404D3F7933, 0x04BD0110, 2 -> 1, [0x00: Arg]),
    spec!(IsPedEnteringAnyTransport, 0x06D92CB2E2B94BE8, 0x04BF5A00, 2 -> 1, [0x00: Arg]),
    spec!(IsPedEnteringTransport, 0xF403FF699E619C67, 0x04BF5A80, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(IsPedEvasiveDiving, 0x91EFA767BEB9BE3D, 0x04BD0360, 3 -> 1, [0x00: Arg, 0x10: Out(0, 2)]),
    spec!(IsPedExitingScenario, 0xFF376882F3C34D19, 0x0445FB30, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedExitingTransport, 0x9FEA8FB799F9C643, 0x04BF5B00, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedFacingPed, 0xF5ABA55C28E9B624, 0x04BD03E0, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(IsPedFalling, 0x0E3B205C046D5EFD, 0x04BD0500, 2 -> 1, [0x00: Arg]),
    spec!(IsPedFallingOver, 0x79213F09C1A6D2FB, 0x04BD0480, 2 -> 1, [0x00: Arg]),
    spec!(IsPedFleeing, 0xC7E07B7D44331FF4, 0x04BD05E0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedGettingIntoAVehicle, 0xA8DDB87144F9D4D4, 0x04BF5B70, 2 -> 1, [0x00: Arg]),
    spec!(IsPedGettingUp, 0x0D0FF113D58B1E2A, 0x044C0660, 2 -> 1, [0x00: Arg]),
    spec!(IsPedGoingIntoCover, 0xC81A652A609A243A, 0x04BD06E0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedHuman, 0x566D8862467FF9E2, 0x04BD0A10, 2 -> 1, [0x00: Arg]),
    spec!(IsPedInCombat, 0x9959D871B7A60E03, 0x03CD46A0, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedInCurrentConversation, 0xE70BFDF3FB616C80, 0x04BF5F10, 4 -> 1, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    spec!(IsPedInMeleeCombat, 0xE152AEA6B1DF64D3, 0x04BD0AF0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedInParachuteFreeFall, 0xF0E3EDFF82317425, 0x04BD0BF0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedInWrithe, 0xD91829BF21492ADE, 0x044C06E0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedJacking, 0xE2049E25B51B006E, 0x04BD0E20, 2 -> 1, [0x00: Arg]),
    spec!(IsPedJumpingOutOfVehicle, 0xDFBB49C9BCC22001, 0x04BF60D0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedMale, 0x8B7745B99260A055, 0x04BD10A0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedModel, 0xCA75A408362AA4E5, 0x04BD11A0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedOnFoot, 0x4C80A64DFE011982, 0x04BD1280, 2 -> 1, [0x00: Arg]),
    spec!(IsPedOnSpecificVehicle, 0xA650C44D13A0991B, 0x04BF5BF0, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedOnVehicle, 0x8671A054988DD514, 0x04BF5C80, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedPerformingMeleeAction, 0x0667F0282335E6E2, 0x04BD1300, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(IsPedReadyToRender, 0x273014C35F437051, 0x04BD14F0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedReloading, 0x739BA6AEDB4EFF39, 0x04BD1550, 2 -> 1, [0x00: Arg]),
    spec!(IsPedRespondingToEvent, 0x8A378F979DA488B2, 0x04BD1630, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedRespondingToThreat, 0xBCC0D32988ADA440, 0x04BD16B0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedShooting, 0x32F80E5ECB9E97D7, 0x04BD1930, 2 -> 1, [0x00: Arg]),
    spec!(IsPedSittingInAnyVehicle, 0x124601077D955A79, 0x04BF6260, 2 -> 1, [0x00: Arg]),
    spec!(IsPedSittingInVehicle, 0x86DCF03D57F755E2, 0x04BF62C0, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedStopped, 0x0B475DEBACF6BB09, 0x04BD19B0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedStrafing, 0xD21B81F61BA480DD, 0x044C1530, 2 -> 1, [0x00: Arg]),
    spec!(IsPedSwimming, 0xED6A4B3D621CD89C, 0x04BD1AB0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedSwimmingUnderWater, 0xAC66D0CB3FDB7965, 0x04BD1A30, 2 -> 1, [0x00: Arg]),
    spec!(IsPedTryingToEnterALockedVehicle, 0x201A0973BB2D72A2, 0x04BF6470, 2 -> 1, [0x00: Arg]),
    spec!(IsPedUsingActionMode, 0x2F7A08BAFF18CB97, 0x04BD1C70, 2 -> 1, [0x00: Arg]),
    spec!(IsPedUsingScenarioHash, 0xA837DD93CB2953EE, 0x0445FCB0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedVaulting, 0x0A8CF4A1EE838F2E, 0x04BD1CD0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedWeaponReadyToShoot, 0x0D0D98B647F35D6B, 0x04A89470, 2 -> 1, [0x00: Arg]),
    spec!(IsPlayerFreeAiming, 0xB41E31626C906982, 0x04503140, 1 -> 1, [0x00: Arg]),
    spec!(IsPlayerFreeAimingAtEntity, 0x978EC2DA73983EE3, 0x045030C0, 3 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsPlayerTargettingAnything, 0xF06CA07CB9FA3991, 0x04503370, 1 -> 1, [0x00: Arg]),
    spec!(IsPlayerTargettingEntity, 0xE9977585D8076023, 0x045033D0, 4 -> 1, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    spec!(IsPointInAngledArea, 0x77C1B37ED58F4517, 0x04C14290, 9 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(IsPointInVolume, 0xEF3A3F140DA958AD, 0x04A89530, 3 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsProjectileInArea, 0x020376BEFA4FF9E1, 0x03E8C350, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(IsProjectileTypeInArea, 0x1EBDCA38FB69A046, 0x03E8C430, 6 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(IsProjectileTypeWithinDistance, 0x26129B3B0AE36455, 0x03E8C510, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(IsRadioRetuning, 0xB5DEB19A5EAE58C6, 0x04BF66A0, 0 -> 1, []),
    spec!(IsScreenFadingIn, 0x005D10DBF313339C, 0x03CD4960, 0 -> 1, []),
    spec!(IsScreenFadingOut, 0x184772FFFD0C6410, 0x03CD49B0, 0 -> 1, []),
    spec!(IsScriptedConversationLoaded, 0x858898C820F2AB41, 0x04BF6910, 1 -> 1, [0x00: Arg]),
    spec!(IsScriptedConversationPlaying, 0xD099E30AE1338986, 0x04BF69D0, 1 -> 1, [0x00: Arg]),
    spec!(IsScriptedSpeechPlaying, 0x338F7B0B33655E72, 0x04BF6A30, 2 -> 1, [0x00: Arg]),
    spec!(IsSphereVisible, 0x05D67639D16BE4A0, 0x03CD4A50, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsThisModelABoat, 0xA48BC4EA86630383, 0x04A897E0, 1 -> 1, [0x00: Arg]),
    spec!(IsThisModelATrain, 0x3E120E8B03F73707, 0x04A89A20, 1 -> 1, [0x00: Arg]),
    spec!(IsThreadActive, 0x27059BE8B91651C9, 0x04469A40, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsThreadExitRequested, 0x1CF8044161B109EA, 0x04460600, 0 -> 1, []),
    spec!(IsTrackedPointVisible, 0xEA604B72344FA945, 0x03C0F3F0, 1 -> 1, [0x00: Arg]),
    spec!(IsValidInterior, 0xA6086093FE83E4CE, 0x03E8C660, 1 -> 1, [0x00: Arg]),
    spec!(IsVehicleDoorFullyOpen, 0xC3856EF8851E6EEB, 0x04A89FE0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsVehicleInBurnout, 0x03F9F3B7C0AFD657, 0x04A8A220, 2 -> 1, [0x00: Arg]),
    spec!(IsVehicleModel, 0x385DDBAAFFBA5AB1, 0x04A8A2F0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsVehicleNodeIdValid, 0x0B0F4C34A7D65FD5, 0x04460650, 1 -> 1, [0x00: Arg]),
    spec!(IsVehicleStuckTimerUp, 0x6C6AFC3AE54568AC, 0x04A8AA20, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(IsVehicleWindowIntact, 0xC1FA4ED3F186EF59, 0x04A8ABD0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsWaypointPlaybackGoingOnForPed, 0xC23A649B1FC4C0D2, 0x04A8ACF0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsWeaponPistol, 0xCE1125492239B0A1, 0x04A8B550, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponRevolver, 0xA57DCD443DED0E2F, 0x04A8B610, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponRifle, 0x81403BDFF57DCE84, 0x04A8B670, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponShotgun, 0xB1316A2A38AC79E8, 0x04A8B790, 1 -> 1, [0x00: Arg]),
    spec!(KnockPedOffVehicle, 0x83D657BEBA443458, 0x04BF6CB0, 2 -> 0, [0x00: Arg]),
    spec!(LoadSceneStart, 0x1C49648FC78528B6, 0x044607C0, 6 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(MakeObjectNotCarriable, 0xD6F67CB29840312D, 0x044C11C0, 2 -> 0, [0x00: Arg]),
    spec!(MakePedDropWeapon, 0x1AFD2C98310B39A2, 0x04A8BCE0, 6 -> 2, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(NavmeshRequestPath, 0x5DBFBFC6CB70DEE3, 0x04BD2740, 7 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg]),
    spec!(NetworkCanBail, 0x7B86339EA7F31BBC, 0x04C148A0, 0 -> 1, []),
    spec!(NetworkCheckAccessAndAlertIfFail, 0x8B21E109D57EED56, 0x04C14960, 0 -> 1, []),
    spec!(NetworkGetPlayerIndexFromPed, 0xDA9EFD8793F1D1FE, 0x04C14C00, 2 -> 1, [0x00: Arg]),
    spec!(NetworkGetThisScriptIsNetworkScript, 0x9616ACA1D6EF9966, 0x04C14CB0, 0 -> 1, []),
    spec!(NetworkHasAgeRestrictions, 0x766B9DF8ECAC0781, 0x04C13E40, 0 -> 1, []),
    spec!(NetworkIsHostOfThisScript, 0x19F9E54A7C32665E, 0x04C15040, 0 -> 1, []),
    spec!(NetworkIsPlayerActive, 0x968C1ECA47202CF2, 0x04C15140, 1 -> 1, [0x00: Arg]),
    spec!(NetworkIsPlayerAParticipant, 0x4834287BC35A7093, 0x04C150E0, 1 -> 1, [0x00: Arg]),
    spec!(NetworkIsPlayerIndexValid, 0xA1256E98DAA5A109, 0x04C151A0, 1 -> 1, [0x00: Arg]),
    spec!(NetworkSetScriptIsSafeForNetworkGame, 0x7A229EFFC2F1539C, 0x03E92930, 0 -> 0, []),
    spec!(NetworkSetScriptReadyForEvents, 0xC7A904DF8538ADEF, 0x04C15470, 1 -> 0, [0x00: Arg]),
    spec!(NetworkSpawnConfigSetFlags, 0xDABC8A2006B5F2A4, 0x04C15800, 1 -> 0, [0x00: Arg]),
    spec!(NetworkSpawnConfigSetGroundToRootOffset, 0x0951D0CBA6A88866, 0x04C15850, 1 -> 0, [0x00: Arg]),
    spec!(NetworkSpawnConfigSetTuningFloat, 0x84673F72F9F7CD90, 0x04C15B50, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(NetworkTryAccessTunableBoolHash, 0x5662B4D94D52A2D6, 0x04C17F00, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(NetworkTryAccessTunableIntHash, 0xC98E688B5DA1FF94, 0x04C18020, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(OnlyCleanUpObjectWhenOutOfRange, 0x0E606D855241B7F6, 0x04C16020, 2 -> 0, [0x00: Arg]),
    spec!(OpenSequenceTask, 0xD9461ED4177AB5BC, 0x044C1380, 1 -> 0, [0x00: Out(0, 1)]),
    spec!(ParseddataIsFileLoaded, 0x2B9FD3899FC53CA0, 0x03CD4F50, 1 -> 1, [0x00: Arg]),
    spec!(PauseScriptedConversation, 0x9328D4ED7ACF5288, 0x04BF70D0, 5 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(PedHasUseScenarioTask, 0x37863328D6A1C331, 0x04460AF0, 2 -> 1, [0x00: Arg]),
    spec!(PinClosestMapEntity, 0x75B661AD90CF97DA, 0x03C0FA70, 4 -> 1, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    spec!(PinInteriorInMemory, 0x4097FE9742C2CC15, 0x03E8E980, 1 -> 0, [0x00: Arg]),
    spec!(PlaceEntityOnGroundProperly, 0x6188D2D66A786EC4, 0x03C0FBB0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(PlayFacialAnim, 0x5363FF121E19A357, 0x04BD34E0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(PointCamAtCoord, 0xE3C5BF3D6B74C6CB, 0x03CD5500, 3 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(PointCamAtEntity, 0xF8B2C59E03D79819, 0x03CD5560, 6 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x28: Arg]),
    spec!(PreventCollectionOfPortablePickup, 0x91D6BFDC6D5104A0, 0x04C160F0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(QueueOperationToCreateSortedListOfPhotos, 0x778CB5815BD120E1, 0x03C10110, 0 -> 1, []),
    spec!(RegisterTarget, 0x05CB045DD0DA2651, 0x03CD5B20, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(RemoveAllShockingEvents, 0xD546F23B2B85E973, 0x03C10A40, 1 -> 0, [0x00: Arg]),
    spec!(RemoveAllShockingEventsOfType, 0xAC7B6F4BEE778C22, 0x03C109F0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(RemoveAnimDict, 0xAC5CC2B9B89CEBAF, 0x04469C50, 1 -> 0, [0x00: Arg]),
    spec!(RemoveBlip, 0xB8555AB50D3C3625, 0x044C2080, 1 -> 0, [0x00: Ref(0)]),
    spec!(RemoveClipSet, 0x1183290F7E805E4E, 0x04469CA0, 1 -> 0, [0x00: Arg]),
    spec!(RemoveCoverPoint, 0xC276E8EA51D7836D, 0x044C20D0, 1 -> 0, [0x00: Arg]),
    spec!(RemoveDecal, 0xD14F4477B658DFAA, 0x03C10C00, 1 -> 0, [0x00: Arg]),
    spec!(RemoveDecalsFromObject, 0x1FFECEBF04768D45, 0x03C10C50, 2 -> 0, [0x00: Arg]),
    spec!(RemoveDecalsInRange, 0xFD6FD4BF7921A605, 0x03C10D10, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemoveDispatchSpawnBlockingArea, 0x797223A4B608AE09, 0x03E8EFB0, 1 -> 0, [0x00: Arg]),
    spec!(RemoveEntityFromAudioMixGroup, 0x3BE0D15FE714B730, 0x04BF7D50, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemoveFromItemset, 0x4BD623DB3A455BCD, 0x03E8F000, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(RemoveIplHash, 0x4BFEB469A5C1A308, 0x04469D40, 1 -> 0, [0x00: Arg]),
    spec!(RemoveNamedPtfxAsset, 0x61E37E5D0DF7997D, 0x04469D90, 1 -> 0, [0x00: Arg]),
    spec!(RemoveNavmeshBlockingObject, 0x6A6A83F1B9C66587, 0x04BD40F0, 1 -> 0, [0x00: Arg]),
    spec!(RemoveParticleFxInRange, 0x359DC497784A6FA1, 0x03C11470, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemovePedDefensiveArea, 0xEF8BAF568B2B1FD7, 0x03CD5DF0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemovePickup, 0x5132D54DCD772753, 0x04C16310, 2 -> 0, [0x00: Arg]),
    spec!(RemoveRelationshipGroup, 0x54C6C25D4945DBBB, 0x04BD4700, 1 -> 0, [0x00: Arg]),
    spec!(RemoveScenarioBlockingAreas, 0x756D65B62C8BFE28, 0x04460F20, 0 -> 0, []),
    spec!(RemoveShockingEvent, 0xAC5CBAA61744C33D, 0x03C11630, 1 -> 1, [0x00: Arg]),
    spec!(RemoveShockingEventSpawnBlockingAreas, 0x9ADBDF3A24DB6FDE, 0x03C115F0, 0 -> 0, []),
    spec!(RemoveVegModifierSphere, 0xFC04985D630E7C93, 0x03C11690, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(RemoveVehicleAsset, 0xA4C70A527775B198, 0x04A8D110, 1 -> 0, [0x00: Arg]),
    spec!(RemoveWaypointRecording, 0x5E3DA23700E474B5, 0x04A8D380, 1 -> 0, [0x00: Arg]),
    spec!(RenderScriptCams, 0x1B6BD1B0CCD7EE98, 0x03CD5EE0, 6 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(RequestAdditionalCollisionAtCoord, 0xAF2E76B07C5728E9, 0x0445C680, 2 -> 0, [0x00: Arg]),
    spec!(RequestAnimDict, 0xCDE06B4B579D5D52, 0x04469DE0, 1 -> 0, [0x00: Arg]),
    spec!(RequestClipSet, 0x857DFED91089EE4A, 0x04469E30, 1 -> 0, [0x00: Arg]),
    spec!(RequestIplHash, 0x85651925A68983A5, 0x04469F30, 1 -> 0, [0x00: Arg]),
    spec!(RequestNamedPtfxAsset, 0x43F2B1700D4DCAC4, 0x04469F80, 1 -> 0, [0x00: Arg]),
    spec!(RequestVehicleAsset, 0xB9F054C57E5EA7EE, 0x04A8D640, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(RequestVehicleHighDetailModel, 0x742DDCA87B47E108, 0x04A8D690, 2 -> 0, [0x00: Arg]),
    spec!(RequestWaypointRecording, 0x4D84A86D611049D1, 0x04A8D750, 1 -> 0, [0x00: Arg]),
    spec!(ResetMinimapFow, 0x9388A28D14C34CC7, 0x044C25C0, 1 -> 0, [0x00: Arg]),
    spec!(ResetParticleFxOverride, 0x0818D210D8B4C254, 0x03C11E80, 1 -> 0, [0x00: Arg]),
    spec!(ResetPedLastVehicle, 0x9572274444721730, 0x04BF8190, 2 -> 0, [0x00: Arg]),
    spec!(ResetPlayerInputGait, 0x4D8B7D649E5D1135, 0x04505C00, 1 -> 0, [0x00: Arg]),
    spec!(ResetVehicleStuckTimer, 0x70827749DCD674B9, 0x04A8D900, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RestartScriptedConversation, 0xE7E736536514D7A2, 0x04BFA870, 1 -> 0, [0x00: Arg]),
    spec!(RetainEntityInInterior, 0xA0E940A3A429E98C, 0x03E8FD40, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(ReviveInjuredPed, 0x773266317275327C, 0x04BD5680, 2 -> 0, [0x00: Arg]),
    spec!(ScriptOverrideEntityLootTablePermanent, 0xA1F17A1773FC3294, 0x03C12190, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(ScriptThreadIteratorGetNextThreadId, 0x817C8283C31C04E9, 0x04461F50, 0 -> 1, []),
    spec!(ScriptThreadIteratorReset, 0x232797B2C6C7D147, 0x04461FA0, 0 -> 0, []),
    spec!(SetActivateObjectPhysicsAsSoonAsItIsUnfrozen, 0x106F150ABF9EC807, 0x04C16A20, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetAirDragMultiplierForPlayersVehicle, 0x17B625E9A259AFF0, 0x044FEC10, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetAllowAnyWeaponDrop, 0x9827464987FCF387, 0x04A8DF90, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetAllVehicleGeneratorsActive, 0x775FD3DBC2A69191, 0x04A8DF50, 0 -> 0, []),
    spec!(SetAmbientZoneState, 0xAFF7A1B9425F81A6, 0x04BF83D0, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(SetAmmoInClip, 0x29A34B68232D56CB, 0x04A8E1C0, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetAnimalTuningBoolParam, 0x05A68E78600E1FBD, 0x03C055A0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetAnimalTuningFloatParam, 0x8688DBB03425DD37, 0x03C05620, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetAttributeBaseRank, 0xA2B82B1AA25ED1FD, 0x04BF8600, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetBlipNameToPlayerName, 0xE43D4BA6F6C22A5C, 0x044C2970, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetBlipSprite, 0xF812ADA38B08B2CD, 0x044C29C0, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(SetBlockingOfNonTemporaryEventsForAmbientPedsThisFrame, 0xBB7A09AC66EE0B5D, 0x04BD5C60, 1 -> 0, [0x00: Arg]),
    spec!(SetBoatAnchor, 0xFA46D9A65154FBB0, 0x04A8E620, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetBoatLowLodAnchorDistance, 0xAAF295601CD9EACD, 0x04A8E740, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetBoatRemainsAnchoredWhilePlayerIsDriver, 0xFA65C858D7988E0C, 0x04A8E7A0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetBoatSinksWhenWrecked, 0x5FEE15E29D592CE8, 0x04A8E810, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetCamActive, 0x9EC7FF3778D6A435, 0x03CD64A0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetCamActiveWithInterp, 0x783E537074EA51D6, 0x03CD6440, 5 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetCamControlsMiniMapHeading, 0x59FFED67E470C31A, 0x03CD64F0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetCamFarClip, 0x09CFDEEEA1CD7E84, 0x03CD65A0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetCamFov, 0x77262BD6D89991A6, 0x03CD6640, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetCamMotionBlurStrength, 0x9BE7E061BA0276EC, 0x03CD6690, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetCamNearClip, 0x8D59EC9B56DBFD7D, 0x03CD66E0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetCamParams, 0x47C2B2F55B844000, 0x03CD6730, 12 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg, 0x50: Arg, 0x58: Arg]),
    spec!(SetCanAdjustGroundClearance, 0x12BF570B582320B2, 0x04A8E8C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetCanAutoVaultOnEntity, 0x057706287F9B98BB, 0x03C12930, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetCanClimbOnEntity, 0xF706C3B3DB512D59, 0x03C129F0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetCombatFloat, 0xBE1267E300BE4B4E, 0x03CD6A00, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetControlShake, 0xECA72F2AB74C7793, 0x04BDBE10, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(SetControlValueNextFrame, 0x045C4FA1175DA798, 0x04BD5E70, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(SetCorpseRagdollFriction, 0x8794E410D8CADCC5, 0x04BD5ED0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetCurrentPedVehicleWeapon, 0x3D3C62558A3AA67C, 0x04A8EB60, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(SetCurrWeatherState, 0x5E2192A205C1C357, 0x03E92010, 4 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetCutscenesWeaponFlashlightOnThisFrame, 0xE5A04550431A6AC8, 0x04C16DA0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDecisionMaker, 0x3224705B751D067E, 0x03C12DB0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDecisionMakerToDefault, 0x7C7049199463A3C7, 0x03C12D40, 2 -> 0, [0x00: Arg]),
    spec!(SetDisableBreaking, 0x9DF182A4A313E57B, 0x0450B820, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDisableFragDamage, 0xDE3E9304FE45C512, 0x0450B880, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDisableSuperdummy, 0x2646BDFDE8E92878, 0x04A8EFF0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDontAllowPlayerToEnterVehicleIfLockedForPlayer, 0x36FC48F69C23E0DD, 0x04A8F050, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDoorAllowedToBeBrokenOff, 0xBDD07FB3F7E04629, 0x04A8F100, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetDriverAbility, 0xFBD03A3C4E6A0057, 0x04BD6770, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDriverAggressiveness, 0x35EFB1C358CE09F7, 0x04BD6800, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDriverRacingModifier, 0xF15B4D68212A50A5, 0x04BD6890, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDriveTaskCruiseSpeed, 0x82CE26F7A3647B42, 0x044C2D50, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetDriveTaskDrivingStyle, 0x827750982531E41C, 0x044C2DB0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEnableBoundAnkles, 0xA3A703D13AD1F07A, 0x04BD69B0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEnableHandcuffs, 0x2A9ABD0520E5074A, 0x04BD6B10, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetEnableVehicleSlipstreaming, 0x20D901CF8C0E1B09, 0x04A8F420, 1 -> 0, [0x00: Arg]),
    spec!(SetEntityAsNoLongerNeeded, 0xE9D4698BB68E2D07, 0x03C13010, 1 -> 0, [0x00: Ref(0)]),
    spec!(SetEntityCanBeDamaged, 0x46F179E0F2F92ADD, 0x03C13310, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityCanBeDamagedByRelationshipGroup, 0x79B61FEAF10E504E, 0x03C132B0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetEntityCanBeTargetedWithoutLos, 0xD7B2F04892F60CD1, 0x03C13370, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityDynamic, 0x09931CBB0403BB8C, 0x03C138E0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityIsTargetPriority, 0xBB34DE76F5A2E8F3, 0x03C14430, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityLoadCollisionFlag, 0x12B7F8D164611CE5, 0x03C14600, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityLodDist, 0x58378840A04BF80F, 0x03C14660, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityNoweapondecals, 0x7C4165E239B1A688, 0x03C148C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityNoCollisionEntity, 0x7DDC3C721FC840F9, 0x03C14850, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(SetEntityOnlyDamagedByPlayer, 0xCF6A2BCFB8CA6797, 0x03C14980, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityOnlyDamagedByRelationshipGroup, 0x0F522EFB93E0955D, 0x03C149E0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetEntityShouldFreezeWaitingOnCollision, 0x09FD360B8BF34B0C, 0x03C14D70, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetFocusEntity, 0x70B42CF66AA5122A, 0x0446A1C0, 2 -> 0, [0x00: Arg]),
    spec!(SetFocusPosAndVel, 0x99BABF1DDA091077, 0x0446A220, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetForceObjectThisFrame, 0x791B61620AC7F7E6, 0x04C16CC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetForceVehicleEngineDamageByBullet, 0xE1E235938071D4EC, 0x04A8F7F0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetGameplayCamShakeAmplitude, 0x3B5BB7C7A8F1CA0A, 0x03CD74B0, 1 -> 0, [0x00: Arg]),
    spec!(SetGamePaused, 0xD74E21B50513F772, 0x03E906E0, 1 -> 0, [0x00: Arg]),
    spec!(SetHdArea, 0x05CA34B247746FA5, 0x04462210, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetIkTarget, 0x903113263CD8863E, 0x04BD7220, 11 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x28: Arg, 0x30: Arg, 0x40: Arg, 0x48: Arg, 0x50: Arg]),
    spec!(SetInputExclusive, 0x11D6124E121B891A, 0x04BD72C0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetLootingFlag, 0xFE4B3F689A960CE5, 0x03C146C0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetMinimapFowRevealCoordinate, 0xA99134918CCB7BFD, 0x044C26C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetMountedWeaponTarget, 0xD392D44633276DE6, 0x04BF8D10, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg]),
    spec!(SetNoLoadingScreen, 0x55FC706AA347CEA9, 0x04460930, 1 -> 0, [0x00: Arg]),
    spec!(SetObjectAllowLowLodBuoyancy, 0x34C22E2DB27629F8, 0x04C16F40, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetObjectAsNoLongerNeeded, 0xA45A5C19C51DD214, 0x03C12FC0, 1 -> 0, [0x00: Ref(0)]),
    spec!(SetObjectForceVehiclesToAvoid, 0x309B4C55880CC0D3, 0x04C17250, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetObjectPhysicsParams, 0x218206F00920916F, 0x04C17450, 11 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x30: Arg, 0x40: Arg, 0x48: Arg, 0x50: Arg]),
    spec!(SetObjectTakesDamageFromCollidingWithBuildings, 0xAAEF5A2D1490E564, 0x04C17A70, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetObjectTargettable, 0xF0A5027E758C6E96, 0x04C17690, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetObjectTintIndex, 0xACDB2FCC68E25FFA, 0x04C176F0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetParticleFxBulletImpactScale, 0xF0738B2F5AC37282, 0x03C16B30, 1 -> 0, [0x00: Arg]),
    spec!(SetParticleFxLoopedAlpha, 0xDCB08FAB77879189, 0x03C18020, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetParticleFxLoopedFarClipDist, 0x25F5285564FB2B8E, 0x03C18180, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetParticleFxLoopedOffsets, 0x36B017C42C5B56A0, 0x03C18240, 5 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    spec!(SetParticleFxLoopedScale, 0x672F6C48E561E3F2, 0x03C182B0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetParticleFxNonLoopedAlpha, 0x58FD9315175CA6C7, 0x03C16870, 1 -> 0, [0x00: Arg]),
    spec!(SetParticleFxNonLoopedColour, 0x9A885CA49F47A412, 0x03C168C0, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(SetParticleFxOverride, 0x6163816A418EE5E9, 0x03C15A00, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetPedAsNoLongerNeeded, 0xC9AB631CDA6A22BD, 0x03C12F70, 1 -> 0, [0x00: Ref(0)]),
    spec!(SetPedCanArmIk, 0xEC4B37BE93C4B292, 0x04BD7EF0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCanBeTargetedWhenInjured, 0x067870A89C73FC4F, 0x04BD80F0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCanHeadIk, 0xD3AACF233EE3E7F6, 0x04BD8170, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCanPlayAmbientAnims, 0x66DA58F19C8C2ECB, 0x04BD81F0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCanPlayAmbientBaseAnims, 0xEADAB8BFF14FA7A2, 0x04BD8250, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCanPlayGestureAnims, 0xCDFA7FDB450DF3AB, 0x04BD82B0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetPedCanUseAutoConversationLookat, 0xF9BCB98713B97913, 0x04BD84A0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCombatMovement, 0x65042FA8B2635EFF, 0x03CD7CC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCombatRange, 0x4DC1B684C39F98B8, 0x03CD7D40, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCurrentWeaponVisible, 0x0212658FF8DA5B33, 0x04A90A10, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetPedDefensiveAreaDirection, 0xC5B50052BEC39389, 0x03CD7FC0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(SetPedDefensiveAreaVolume, 0x7EBB327E03C24663, 0x03CD80E0, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(SetPedDesiredHeading, 0xD557018F55A58131, 0x04BD89B0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedFiringPattern, 0x5ED52756653A880A, 0x03CD82C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedFleeAttributes, 0x837128368F5D2EEC, 0x04BD8D60, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetPedGroupMemberPassengerIndex, 0x139430C3F4224726, 0x04BF8E20, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedIsIgnoredByAutoOpenDoors, 0x2291AF73CC59F274, 0x04BD9360, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedLassoHogtieFlag, 0xF3E72068519FFBED, 0x04BD96E0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetPedLegIkMode, 0x900601423C690A47, 0x04BD9740, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedOffTransportSeat, 0xBCFAC802777927C5, 0x04BF8F90, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedRelationshipGroupDefaultHash, 0xAE786617524C0DF9, 0x04BDA570, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedShootRate, 0x66F8AD239EB25FDD, 0x03CD84D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedShouldPlayCombatScenarioExit, 0x81C4E1157FDF6D4F, 0x044622D0, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(SetPedShouldPlayDirectedNormalScenarioExit, 0x1F7B846F1396CA14, 0x04462360, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedShouldPlayEmotionalScenarioExit, 0xFE2D22B89D0252A1, 0x044625F0, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(SetPedShouldPlayFleeScenarioExit, 0x13CCE58F11127050, 0x044623F0, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(SetPedShouldPlayImmediateScenarioExit, 0xADDBC5CF0E3FC5AC, 0x04462480, 2 -> 0, [0x00: Arg]),
    spec!(SetPedShouldPlayNormalScenarioExit, 0xB0D524675C56D663, 0x044624F0, 2 -> 0, [0x00: Arg]),
    spec!(SetPedShouldPlayQuickScenarioExit, 0x6D68EE83B9C7FCBD, 0x04462560, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(SetPedTargetLossResponse, 0x67DC25B5F8FC46F8, 0x03CD8610, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedUsingActionMode, 0x1F04AC9828A5330A, 0x04BDA960, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetPedWetnessEnabledThisFrame, 0xF84ACFE64AB7A1B6, 0x04BDAB50, 2 -> 0, [0x00: Arg]),
    spec!(SetPedWetnessHeight, 0x2DA8E55FBB349BB8, 0x04BDAC40, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPlayerModel, 0x895CEAF912BFC7FF, 0x044FCDC0, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(SetPlayerSimulateAiming, 0x7E33202D1FBB8210, 0x04508250, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetScriptGfxDrawOrder, 0xE374C7EB303387C6, 0x03C15F20, 1 -> 0, [0x00: Arg]),
    spec!(SetScriptWithNameHashAsNoLongerNeeded, 0x9837C9E1AF8DC5EA, 0x04469BB0, 1 -> 0, [0x00: Arg]),
    spec!(SetSequenceToRepeat, 0x5BE1B518A738F30C, 0x044C3CA0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetStreamedTxdAsNoLongerNeeded, 0x089D534D7DCD0C82, 0x044C1220, 1 -> 0, [0x00: Arg]),
    spec!(SetTaskVehicleChaseBehaviorFlag, 0xC9F2CE183399A553, 0x044C3D40, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetTaskVehicleChaseIdealPursuitDistance, 0x5341B1229C649BD0, 0x044C3DC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetTextRenderId, 0xD72A98A81AAF321E, 0x044C3F40, 1 -> 0, [0x00: Arg]),
    spec!(SetThisScriptCanBePaused, 0x860915E7CDEAC891, 0x03E82970, 1 -> 0, [0x00: Arg]),
    spec!(SetThisThreadPriority, 0x0D120D5EBD49A211, 0x03DDF2C0, 1 -> 0, [0x00: Arg]),
    spec!(SetTimecycleModifierStrength, 0x3AB3C0C80248B363, 0x03C16580, 1 -> 0, [0x00: Arg]),
    spec!(SetTrackedPointInfo, 0xBFB2B0D309025C2B, 0x03C16710, 4 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg]),
    spec!(SetTrainCruiseSpeed, 0x169486C3FEFDE14D, 0x04A91610, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetTrainSpeed, 0x0833504420459440, 0x04A916D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetTransitionOutOfTimecycleModifier, 0xDF26AA2B44938F80, 0x03C167D0, 1 -> 0, [0x00: Arg]),
    spec!(SetTransitionTimecycleModifier, 0x0B7E27F3006D85F6, 0x03C16820, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetTransportConfigFlag, 0xD9CCAFF54577E7DE, 0x04BF95F0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetVehicleAiCanUseExclusiveSeats, 0x0598EEF1F76C2504, 0x04A919C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleAllowHomingMissleLockon, 0x957CF746EDBF17A6, 0x04A91C60, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleAsNoLongerNeeded, 0xBE729DC69D64058B, 0x03C13060, 1 -> 0, [0x00: Ref(0)]),
    spec!(SetVehicleCanBeTargetted, 0x4BB523E9FADAB45F, 0x04A921B0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleDoorControl, 0x457EB1302A80EF14, 0x04A92C20, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetVehicleDoorLatched, 0x14CED5C3F9075DFD, 0x04A92D40, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(SetVehicleExclusiveDriver, 0xC46B9C49394640ED, 0x04A931D0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(SetVehicleHasBeenOwnedByPlayer, 0x12C6863A44A5C057, 0x04A935A0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleIsConsideredByPlayer, 0x93A7DA1AAB7FF2C7, 0x04A93A30, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleKeepEngineOnWhenAbandoned, 0x17C5DC7CEAB64580, 0x04A93B50, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleLimitSpeedWhenPlayerInactive, 0x79114035708A6BE3, 0x04A93C70, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleLodMultiplier, 0x615133F0A0A1D4E4, 0x04A93CD0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleNotStealableAmbiently, 0xA654094DF6368F51, 0x04A93FC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleStaysFrozenWhenCleanedUp, 0x1F7F88DEDC5C5479, 0x04A948A0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleSteerBias, 0x1611B03C7B2551EE, 0x04A94900, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleStopInstantlyWhenPlayerInactive, 0xB7AF8A9837B1EC7B, 0x04A94960, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleWheelsCanBreakOffWhenBlowUp, 0x8654434E3B9D386C, 0x04A94EF0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVolumeCoords, 0x9EA3CC21ABE47A89, 0x04A950D0, 3 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(SetVolumeRotation, 0xE4A90FBE5F830E4D, 0x04A95200, 3 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(SetVolumeScale, 0x3BF81DC25B916742, 0x04A95260, 3 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(SetWaypointOff, 0xFDF2CBC60573BE17, 0x044C4050, 0 -> 0, []),
    spec!(ShakeCam, 0x2FAF2B180658430A, 0x03CD8D50, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(ShakeGameplayCam, 0xAFADFAD6264CE4B9, 0x03CD8DF0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(ShootSingleBulletBetweenCoords, 0x389F90D37989AB34, 0x03E844A0, 12 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x48: Arg, 0x50: Arg, 0x58: Arg]),
    spec!(ShutdownLoadingScreen, 0x7779252003E86281, 0x04462B40, 0 -> 0, []),
    spec!(SimulatedRouteIsLoaded, 0xC3486628DBF6EAFB, 0x04462DA0, 1 -> 1, [0x00: Arg]),
    spec!(SimulatePlayerInputGait, 0xBDD3BCAA05F3F9C3, 0x04509100, 6 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(SkipRadioForward, 0x71D163DA92244226, 0x04BF9810, 0 -> 0, []),
    spec!(SkipToNextScriptedConversationLine, 0x859E14FF699C0194, 0x04BF98B0, 1 -> 0, [0x00: Arg]),
    spec!(SpawnpointsCancelSearch, 0x6B8D5607011B5ABA, 0x04BDC100, 0 -> 0, []),
    spec!(SpawnpointsGetNumSearchResults, 0x73BB503D59CA3EE4, 0x04BDC140, 0 -> 1, []),
    spec!(SpawnpointsGetSearchResult, 0x380A916FD7F381C5, 0x04BDC0A0, 4 -> 0, [0x00: Arg, 0x08: Out(0, 1), 0x10: Out(1, 1), 0x18: Out(2, 1)]),
    spec!(SpawnpointsIsSearchActive, 0x69FFE0A1C398AF96, 0x04BDC190, 0 -> 1, []),
    spec!(SpawnpointsIsSearchComplete, 0xCD5AC2445A790414, 0x04BDC1E0, 0 -> 1, []),
    spec!(SpawnpointsIsSearchFailed, 0x57F5E86D0BBA2172, 0x04BDC230, 0 -> 1, []),
    spec!(StartExpensiveSynchronousShapeTestLosProbe, 0x5CE1AA79C886F927, 0x04462E00, 8 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x38: Arg]),
    spec!(StartPetrolTrailDecals, 0xAFB0FFCEB90DB929, 0x03C16E00, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(StartShapeTestBox, 0x3BBFE2E701B99E9D, 0x044630A0, 11 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x50: Arg]),
    spec!(StartShapeTestCapsule, 0x7075537FD7A862E4, 0x04463150, 9 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x40: Arg]),
    spec!(StartShapeTestLosProbe, 0xC22B06F181160A27, 0x044631E0, 8 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x38: Arg]),
    spec!(StartShapeTestSweptSphere, 0xF608CDCF55A4837C, 0x04463270, 9 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x40: Arg]),
    spec!(StopAnimTask, 0x2BF15FF56800C95E, 0x044C41A0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(StopBringingVehicleToHalt, 0x0225E7D183F9CCF4, 0x04A958C0, 2 -> 0, [0x00: Arg]),
    spec!(StopCamPointing, 0xCA838E0E35E4CF5C, 0x03CD9240, 1 -> 0, [0x00: Arg]),
    spec!(StopCamShaking, 0x8F99EB4F48733B4B, 0x03CD9290, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(StopControlShake, 0xA1732372C73E95CF, 0x04BDC380, 1 -> 0, [0x00: Arg]),
    spec!(StopCurrentPlayingAmbientSpeech, 0x90F124F047413F35, 0x04BF9A90, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(StopCurrentPlayingSpeech, 0x907E26F2862D0F19, 0x04BF9AF0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(StopGameplayCamShaking, 0x6F049A061F21BC2D, 0x03CD9380, 1 -> 0, [0x00: Arg]),
    spec!(StopPedSpeaking, 0xAADF1C2C629B28BF, 0x04BF8B40, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(StopRenderingScriptCamsUsingCatchUp, 0x30F1AEAC73838008, 0x03CD9430, 4 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(StopScriptedConversation, 0xACBAA14528621104, 0x04BF06D0, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(SuppressShockingEventsNextFrame, 0xB1B1B1967B66B052, 0x03C17800, 0 -> 0, []),
    spec!(TaskAchieveHeading, 0x6780E0C26C46C5C8, 0x044C42E0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(TaskAnimalUnalerted, 0xA301E31ADE02065D, 0x044C88D0, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(TaskArrestPed, 0xE87A8D4E0C465875, 0x044C43D0, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskBark, 0xC94D0C0D7C403E07, 0x044C4440, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(TaskBoatMission, 0xED8319C0EA379FEC, 0x044C44D0, 15 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x40: Arg, 0x50: Arg, 0x58: Arg, 0x60: Arg, 0x68: Arg, 0x70: Arg]),
    spec!(TaskCarriable, 0x0CA3380A0F4B08A6, 0x044C45B0, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(TaskClearDefensiveArea, 0xCE2E6E826A593B95, 0x044C4630, 2 -> 0, [0x00: Arg]),
    spec!(TaskClearLookAt, 0x4E646976F07FB0E2, 0x044BD2A0, 2 -> 0, [0x00: Arg]),
    spec!(TaskCower, 0x716F71EAC14E0161, 0x044C4A80, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x28: Arg]),
    spec!(TaskDriveBy, 0xD88C5E8ED0750F17, 0x04BF9E30, 12 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x40: Arg, 0x48: Arg, 0x50: Arg, 0x58: Arg]),
    spec!(TaskDuck, 0x679453DC5EB4A040, 0x044C4C30, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskEnterVehicle, 0xB92F63573DF1AF55, 0x04BFA020, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg]),
    spec!(TaskEvasiveAnim, 0xE43164F7A0DD6D91, 0x044C7B40, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(TaskFlyAway, 0xA5C3D6831795AC84, 0x044C52D0, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskFlyToCoord, 0x6258DFBD29303D2A, 0x044C5350, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(TaskForceMotionState, 0x0010E854B0FA91E5, 0x044C5950, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(TaskGuardAssignedDefensiveArea, 0x420677642D5DF811, 0x044C6850, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(TaskGuardCurrentPosition, 0x8D1C034BB5A75B85, 0x044C68D0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(TaskHandsUp, 0x865806EF0D154CE6, 0x044C6A30, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(TaskHeliChase, 0xC72F525F537C4E24, 0x044C6AB0, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(TaskKnockedOut, 0xF5B6A5D706FBD80F, 0x044C7010, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(TaskLeaveAnyVehicle, 0xC090DDB8AFB2AB20, 0x044C7440, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(TaskOpenVehicleDoor, 0x5B775F9D69A86E56, 0x04BFA0F0, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(TaskPause, 0x4F356FBD18C5D992, 0x044C76D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskPerformSequence, 0x26F275C4A545C679, 0x044C77F0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskPerformSequenceFromProgress, 0x8CFDCB0F76DDE4E9, 0x044C7790, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(TaskRappelFromHeli, 0xED06E9B6F696C4FC, 0x044C7E90, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskReact, 0x6DF1E48F3B3CD3CE, 0x044C7EF0, 10 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg]),
    spec!(TaskSetBlockingOfNonTemporaryEvents, 0x677CE2966F2DEA9E, 0x044C80C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskSetSphereDefensiveArea, 0x74AD565B6CC3F9AE, 0x044C8180, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(TaskStandStill, 0x126CE6A66E641EC1, 0x044C84E0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskStartScenarioAtPosition, 0xCB50C32EB2E09E03, 0x044C8540, 12 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg, 0x50: Arg, 0x58: Arg]),
    spec!(TaskStartScenarioInPlaceHash, 0xEDD6EAB0ADB4ABC9, 0x044C85F0, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg]),
    spec!(TaskSwapFishingBait, 0x58D8DD25D3D753CF, 0x044C8720, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(TaskTurnPedToFaceCoord, 0xF53C7A8EE2256CF5, 0x044C8780, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(TaskTurnToFaceClosestPed, 0x2422C90D7BE86BE6, 0x044C8860, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(TaskUseNearestScenarioChainToCoord, 0x818FD74C6025E4C2, 0x044C89A0, 9 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(TaskUseNearestScenarioToCoordWarp, 0xC094893CA71D1F0D, 0x044C8A30, 10 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg]),
    spec!(TaskVehicleAimAtCoord, 0x07BB43F0BB83E161, 0x044CBF90, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskVehicleAimAtPed, 0xD4F74F681BE77AA6, 0x044CC000, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskVehicleEscort, 0xA0CFDBFFF0591B48, 0x044C9520, 10 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg]),
    spec!(TaskVehicleGotoNavmesh, 0xC3101D11E6A5114E, 0x044C9870, 9 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(TaskVehicleMission, 0x10C943219A6BD81F, 0x044C9B40, 12 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg, 0x50: Arg, 0x58: Arg]),
    spec!(TaskVehicleMissionCoorsTarget, 0x88CE073C0F50DF55, 0x044C99C0, 12 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg, 0x50: Arg, 0x58: Arg]),
    spec!(TaskVehicleMissionPedTarget, 0x0EA29A856BABAD72, 0x044C9A80, 12 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg, 0x50: Arg, 0x58: Arg]),
    spec!(TaskVehiclePark, 0x9715C8B1F0C1CB16, 0x044C9C00, 10 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg]),
    spec!(TaskVehicleShootAtCoord, 0x2C636492AE6F8691, 0x044CC070, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(TaskVehicleShootAtPed, 0x778DEB27EF54EF84, 0x044CC0E0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(TaskVehicleTempAction, 0x4CC61ED63BD62311, 0x044CA420, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(TaskWalkAway, 0xE197A706FB530538, 0x044CA510, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskWanderInArea, 0x5C5F0CEA1FABCB93, 0x044CA610, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg]),
    spec!(TaskWanderInVolume, 0x884D7BDB6025E978, 0x044CA710, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(TaskWanderSwim, 0x74380FC4AD815C24, 0x044CA7E0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TerminateThread, 0xBF15E5AD7812AD51, 0x04468B10, 1 -> 0, [0x00: Arg]),
    spec!(TestVerticalProbeAgainstAllWater, 0xE1CEBD1DD4CBAE05, 0x04A95FC0, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Out(0, 1)]),
    spec!(TimeSincePedLastShot, 0x38D4FA96D7A2C93A, 0x04BDC590, 2 -> 1, [0x00: Arg]),
    spec!(UncuffPed, 0x707803B098BF90D3, 0x044CB630, 2 -> 0, [0x00: Arg]),
    spec!(UnlockMinimapAngle, 0xE8643D5FAC8C2171, 0x044CB990, 0 -> 0, []),
    spec!(UnlockMissionNewsStory, 0xDB74D23E4E9A5483, 0x04BFA780, 1 -> 0, [0x00: Arg]),
    spec!(UnpinInterior, 0x7EB09FAAF802E5F4, 0x03E92FC0, 1 -> 0, [0x00: Arg]),
    spec!(UpdateNavmeshBlockingObject, 0xC0D6F978EF6166C8, 0x04BDCBB0, 7 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(UpdateTaskHandsUpDuration, 0x876C37CB56703502, 0x044CBDF0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(UseParticleFxAsset, 0x3DCB22ED5EF24F80, 0x03C18490, 1 -> 0, [0x00: Arg]),
    spec!(VehicleWaypointPlaybackGetIsPaused, 0xE74F4F76B292CF54, 0x04A96E80, 2 -> 1, [0x00: Arg]),
    spec!(VehicleWaypointPlaybackOverrideSpeed, 0x1F5BCE28EDE0FA6C, 0x04A96F40, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(VehicleWaypointPlaybackPause, 0x8C99943A75B1953C, 0x04A96FA0, 2 -> 0, [0x00: Arg]),
    spec!(VehicleWaypointPlaybackResume, 0x87C62B6D23FB0355, 0x04A97000, 2 -> 0, [0x00: Arg]),
    spec!(VehicleWaypointPlaybackUseDefaultSpeed, 0x2D7B769CA314DA58, 0x04A970C0, 2 -> 0, [0x00: Arg]),
    spec!(WasPedKilledByStealth, 0x588E4FFF067FF55E, 0x04BDCD60, 2 -> 1, [0x00: Arg]),
    spec!(WasPedKilledByTakedown, 0xC638CB8380F71D9F, 0x04BDCDE0, 2 -> 1, [0x00: Arg]),
    spec!(WasPedKnockedOut, 0x153112DE9E89808C, 0x04BDCE60, 2 -> 1, [0x00: Arg]),
    spec!(WasPedSkeletonUpdated, 0x1F007AA6EE4B663E, 0x04BDCEE0, 2 -> 1, [0x00: Arg]),
    spec!(WaypointPlaybackGetIsPaused, 0x2BC0FE348FEC8A58, 0x04A972C0, 2 -> 1, [0x00: Arg]),
    spec!(WaypointPlaybackPause, 0x55F9012AF0CBDAB9, 0x04A973F0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(WaypointPlaybackResume, 0xB3AB82D2DBB08F37, 0x04A97480, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(WaypointPlaybackStopAimingOrShooting, 0x14471D15B8105FBF, 0x04A97810, 2 -> 0, [0x00: Arg]),
    spec!(WaypointPlaybackUseDefaultSpeed, 0x4ED2F7FF9A6627CB, 0x04A97880, 2 -> 0, [0x00: Arg]),
    spec!(WaypointRecordingGetNumPoints, 0xFE5F8DCBACBCACD3, 0x04A979D0, 2 -> 1, [0x00: Arg, 0x08: Out(0, 1)]),
    spec!(WaypointRecordingGetSpeedAtPoint, 0x43CC5356FFA9DD51, 0x04A97A30, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(AddBloodPoolsForPed, 0x0C1416C020317316, 0x03C04430, 2 -> 0, [0x00: Arg]),
    spec!(AddBoundsToAggregateVolume, 0x7D72588C91F2C3C0, 0x04A7E500, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(AddDispatchSpawnBlockingArea, 0xF7BDEBD95D2A5D9D, 0x03E82750, 1 -> 1, [0x00: Arg]),
    spec!(AddEntityToEntityMask, 0xEACAFCDC3907E032, 0x03C047D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(AddEntityToEntityMaskWithIntensity, 0xCAC3F6CA6A721426, 0x03C04770, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(AddEntityTrackingTrails, 0xAFC7210CE526DD54, 0x03C04830, 2 -> 0, [0x00: Arg]),
    spec!(AddFleeTargetCoords, 0x312C8DA5170E5A4B, 0x044BC990, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(AddModelToEventMonitor, 0x9BB568019F752C95, 0x03C04A70, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(AddNavmeshBlockingVolume, 0xD0DD7829E638A982, 0x04BC6350, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(AddPedStayOutVolume, 0x84CC840F164E97AD, 0x04BC6530, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(AddPropSetForVehicle, 0x65D1A91527F0506E, 0x044FC020, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(AddPropToMinimap, 0x57744004EC6DEFA2, 0x044BCA70, 5 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(AnimpostfxGetStackhash, 0x6E0032647BD3336B, 0x03C056B0, 1 -> 1, [0x00: Arg]),
    spec!(AnimpostfxIsStackhashPlaying, 0x651F95D81107C58A, 0x03C0D5F0, 1 -> 1, [0x00: Arg]),
    spec!(AnimpostfxPlayTag, 0x4750A74C6472A2B3, 0x03C0FC80, 1 -> 0, [0x00: Arg]),
    spec!(AnimpostfxPreloadPostfxByStackhash, 0xD4042B270C1FC6CD, 0x03C0FD20, 1 -> 0, [0x00: Arg]),
    spec!(AnimpostfxSetPotency, 0xE923AD9F068D0F54, 0x03C12660, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(AnimpostfxSetStrength, 0xA4D48DB9354B22D2, 0x03C12590, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(AnimpostfxStopStackhashPostfx, 0x0A91EC79125A3413, 0x03C17370, 1 -> 0, [0x00: Arg]),
    spec!(AnimpostfxStopTag, 0xABE54678528B3DD5, 0x03C172E0, 1 -> 0, [0x00: Arg]),
    spec!(AreAllAmbientPedReservationsReady, 0x6C11AB8DA1BDF00D, 0x04BC6AD0, 0 -> 1, []),
    spec!(AttachVolumeToEntity, 0x7587D23F83FF303B, 0x04BC6D30, 9 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x28: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(BlipAddForStyle, 0x3D69D139C1A6C206, 0x044BC230, 1 -> 1, [0x00: Arg]),
    spec!(BlipAddStyle, 0x665C250F429D2678, 0x044BC350, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(BlipSetStyle, 0x67B53D6E12269B48, 0x044BC630, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(BlockPickupObjectLight, 0xEE61E22EAF3EBCD7, 0x03C05E20, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(CanPedHearTargetPed, 0x5C4FE9FEF1561534, 0x04BC7150, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(ChangePedStamina, 0x3F1794613C2B48AB, 0x04BC75B0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(ClearAllSeatPreferenceSlots, 0x6DD87725A9C60415, 0x04BF2890, 2 -> 0, [0x00: Arg]),
    spec!(ClearBlip, 0xD1E674FEFE46D735, 0x044BCF00, 1 -> 1, [0x00: Arg]),
    spec!(ClearConversationHistoryForScriptedConversation, 0xCADBD4B810AEDBD1, 0x04BF2940, 1 -> 0, [0x00: Arg]),
    spec!(ClearItemset, 0xF6411EB9DF5B40F1, 0x03E83020, 1 -> 0, [0x00: Arg]),
    spec!(ClearPausemapCoords, 0xBFD357D58360B320, 0x044BD350, 0 -> 0, []),
    spec!(ClearPedCombatStyle, 0xD7CD496F877EA03A, 0x03CCE460, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(ClearPedCombatStyleMod, 0x32834DC6E05ECD34, 0x03CCE3E0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(ClearPedDesiredLocoMotionType, 0x2705DD77A70824A4, 0x04BC7E00, 2 -> 0, [0x00: Arg]),
    spec!(ClearPedLastWeaponDamage, 0x39A0971BF78270B4, 0x04A7FBD0, 2 -> 0, [0x00: Arg]),
    spec!(ClearVehicleTasks, 0x7283AAD6EBE439B3, 0x044BD7D0, 2 -> 0, [0x00: Arg]),
    spec!(ClearVehicleTasksSecondary, 0xF5A0B2E8145DF7E1, 0x044BD830, 2 -> 0, [0x00: Arg]),
    spec!(ClearVolumeArea, 0xC681A377D032AD75, 0x03E833B0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(CollectableCategoryGetNumCollectables, 0x9D152BCB9D354824, 0x03CCE730, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(CollectableCategoryGetNumFound, 0x2FF01EA5AB9E37DE, 0x03CCEBC0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(CollectableCategoryGetNumTurnedIn, 0xB6EC5FB8C59A0B7B, 0x03CCEC20, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(CollectableGetCategory, 0xE5A161098DA2AD0D, 0x03CCEDA0, 1 -> 1, [0x00: Arg]),
    spec!(CollectableGetNumFound, 0xB2C37E9607C2C225, 0x03CCF1C0, 1 -> 1, [0x00: Arg]),
    spec!(CollectableGetNumTurnedIn, 0x2BB9115365FC0DD5, 0x03CCF440, 1 -> 1, [0x00: Arg]),
    spec!(CollectableGetSubcategory, 0x99A897B09FAD4B21, 0x03CCF390, 1 -> 1, [0x00: Arg]),
    spec!(CollectableIncrementNumFound, 0x0C793668C159D1A9, 0x03CCF500, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(ComputePedMoveBlendRatioForMaxSpeed, 0xF9862919B940D57E, 0x04BD3050, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(CreateVolumeByHash, 0xE5062379AFDFDD05, 0x04A80330, 7 -> 1, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x28: Arg]),
    spec!(CuffPed, 0x69182E8B867EFC85, 0x044BD9E0, 2 -> 0, [0x00: Arg]),
    spec!(DamageObjectFragmentByIndex, 0x406466F555530CC3, 0x04C12D80, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(DatabindingAddDataBoolByHash, 0xD1358F29436A2C51, 0x044BBD50, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(DatabindingAddDataContainerByHash, 0xA4497DA86744EBCB, 0x044BBE10, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(DatabindingAddDataIntByHash, 0x0BCAF521D9806AD8, 0x044BBF30, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(DatabindingReadDataBool, 0x92832914A11042B4, 0x044CCDD0, 1 -> 1, [0x00: Arg]),
    spec!(DatabindingRemoveDataEntry, 0xFABE0D25F5166C72, 0x044CD300, 1 -> 0, [0x00: Arg]),
    spec!(DatabindingWriteDataBool, 0x6EFB988F547774B4, 0x044CE600, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(DatabindingWriteDataFloat, 0x14EA256C20AFB413, 0x044CE650, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(DatabindingWriteDataInt, 0xC8994726CCA3C094, 0x044CE6A0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(DecorRegisterNetworked, 0x7748093DBA78C8B0, 0x03CDA630, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(DeleteCarriable, 0x50E65678F2F24D49, 0x03C06F40, 1 -> 0, [0x00: Ref(0)]),
    spec!(DeletePerschar, 0xB2A0083F03883A4B, 0x04BC92D0, 2 -> 0, [0x00: Arg]),
    spec!(DeleteScenarioPoint, 0xB0A5FD7C7E6B7201, 0x0445D230, 1 -> 0, [0x00: Arg]),
    spec!(DetachVolumeFromEntity, 0xE41AC3D7E6368A47, 0x04BC9390, 3 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(DisablePlayerInteractiveFocusPreset, 0xBDA0EE0E3985B6EF, 0x044FE410, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(DoesItemHaveValidBase, 0x36387E8742391C9B, 0x03E83C90, 1 -> 1, [0x00: Arg]),
    spec!(DoesScenarioGroupExistHash, 0xC965D763891674AD, 0x0445D3A0, 1 -> 1, [0x00: Arg]),
    spec!(DoesThreadOwnThisEntity, 0xF272CA4D7752933E, 0x03C07940, 2 -> 1, [0x00: Arg]),
    spec!(DoorSystemCheckActionFlag, 0x4F3FC8D791D557F4, 0x03CD1970, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(DoorSystemClearForcedOpenPlayer, 0x14F139BAADCF40CB, 0x03CCE4E0, 1 -> 0, [0x00: Arg]),
    spec!(EventFlushAllEventTrackers, 0x391E1C575270DBDB, 0x03C08350, 2 -> 0, [0x00: Arg]),
    spec!(EventGetSourceEntityFromEvent, 0x315A427E7DD5FFE4, 0x03C084B0, 5 -> 2, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(EventGetTimeSinceEvent, 0x916B012A395823AB, 0x03C08560, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(FindEntityLootingPed, 0x3197B0F710D26128, 0x03C087E0, 2 -> 2, [0x00: Arg]),
    spec!(ForcePedDeath, 0xA2BACC75E3178AAF, 0x04BCA070, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(GetAccuracyAgainstLocalPlayerModifier, 0xA68945DD236D8C26, 0x04BCA450, 2 -> 1, [0x00: Arg]),
    spec!(GetAmmoRecommendedTypeForWeapon, 0x70CEED7D1368EFE5, 0x04A82C20, 1 -> 1, [0x00: Arg]),
    spec!(GetBestPedWeaponInGroup, 0x6718391760986D62, 0x04A81FD0, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(GetBlockingOfNonTemporaryEvents, 0x0FCD5772D974C514, 0x04BCA690, 2 -> 1, [0x00: Arg]),
    spec!(GetCarrierAsHuman, 0x3720BA1186BBC2A9, 0x04BCA7E0, 2 -> 2, [0x00: Arg]),
    spec!(GetCarrierAsPed, 0x21FFB32BF647C197, 0x04BCA850, 2 -> 2, [0x00: Arg]),
    spec!(GetCollisionIntensity, 0x9DDC7D7B92A7E980, 0x03C08FF0, 2 -> 1, [0x00: Arg]),
    spec!(GetColorFromName, 0x05064E36467E22D2, 0x044BE620, 5 -> 0, [0x00: Arg, 0x08: Out(0, 1), 0x10: Out(1, 1), 0x18: Out(2, 1), 0x20: Out(3, 1)]),
    spec!(GetConstructedDiscoveredCharacterName, 0xDC3E99DC717BEE65, 0x03C095F0, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(GetCurrentNumberOfLocalPhotos, 0x84E2FFF3873A9475, 0x03C092F0, 0 -> 1, []),
    spec!(GetCurrentPedWeaponAmmoType, 0xCAA011EC8184E65B, 0x04A82650, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetDefaultUnarmedWeaponHash, 0x12D191DEF700EF66, 0x04A82C80, 2 -> 1, [0x00: Arg]),
    spec!(GetEntitiesInVolume, 0xD0BFF476779E8E5E, 0x03C09780, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(GetEntitiesNearPoint, 0xF9ACE1E1A64A83B4, 0x03C096B0, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(GetEntityAnimCurrentTime, 0x61D7758C9D8ADFC7, 0x03C09840, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetEntityCanBeDamaged, 0x0D0FFA028A20618C, 0x03C09B60, 2 -> 1, [0x00: Arg]),
    spec!(GetEntityCarryingFlag, 0x87A9219D7F7F889B, 0x03C09BC0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetEntityForwardVectorYx, 0x7704EFEB6CA5CF55, 0x03C0A6D0, 2 -> 2, [0x00: Arg]),
    spec!(GetEntityFromItem, 0x2B1050F111FB3F50, 0x03E85480, 1 -> 2, [0x00: Arg]),
    spec!(GetEntityWorldPositionOfDimensions, 0xE85EAEBA0C025659, 0x03C0AB20, 4 -> 0, [0x00: Arg, 0x10: Out(0, 2), 0x18: Out(2, 2)]),
    spec!(GetFirstEntityPedIsCarrying, 0xB0D3D66927F932D5, 0x04BCAD20, 2 -> 2, [0x00: Arg]),
    spec!(GetForcedWeather, 0x0A2C87B322A9F541, 0x03E88890, 2 -> 0, [0x00: Out(0, 1), 0x08: Out(1, 1)]),
    spec!(GetGameTimerNonScaledClipped, 0xDEFC528DB7C473AB, 0x03E857D0, 0 -> 1, []),
    spec!(GetHashOfThread, 0xCA4D7C2F8DB34762, 0x0445E410, 1 -> 1, [0x00: Arg]),
    spec!(GetHasPlayerDiscoveredCharacterNameSp, 0x84F88E65F88D0782, 0x044FF7A0, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(GetHeadingOfEntityBone, 0x8D09B8C0C54C5889, 0x03C0CD60, 5 -> 2, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(GetHoldToReelSettingEnabled, 0x705AD601A6AD205C, 0x044BE6E0, 0 -> 1, []),
    spec!(GetIsBird, 0x9ED3B6563CB95AB9, 0x03C0B0C0, 2 -> 1, [0x00: Arg]),
    spec!(GetIsPedInDisputeWithPed, 0xEDFEB46DCCEAAF4D, 0x04BCB2A0, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetItemInteractionEntityFromPed, 0x58EB2497FA5FEFF1, 0x044BEEB0, 3 -> 2, [0x00: Arg, 0x10: Arg]),
    spec!(GetItemType, 0x87206AAC2372D00B, 0x03E85F80, 1 -> 1, [0x00: Arg]),
    spec!(GetLastPlayedSpeechForPed, 0x897996699400483D, 0x04BF44A0, 2 -> 1, [0x00: Arg]),
    spec!(GetNumberOfBulletsImpactedEntity, 0x5B021AE768FCC610, 0x03E86A00, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetNumCarsFromTrainConfig, 0xA357B0379CABDC2A, 0x04A84DC0, 1 -> 1, [0x00: Arg]),
    spec!(GetNumFreeSlotsInPedPool, 0x356EA71DCEC88712, 0x04BCB700, 0 -> 1, []),
    spec!(GetNumReservedAmbientPedsDesired, 0x9E355B979D21B90F, 0x04BCB750, 0 -> 1, []),
    spec!(GetNumReservedAmbientPedsReady, 0x887E6440A3E97AAD, 0x04BCB7A0, 0 -> 1, []),
    spec!(GetObjectFromIndexedItem, 0xAFE31A23E7FECC6D, 0x03E86AD0, 1 -> 2, [0x00: Arg]),
    spec!(GetOptimalCarryConfig, 0x1B73B694CB0FF758, 0x03C09480, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedBlackboardBool, 0x67D296BAB670D188, 0x04BCBBB0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedBlackboardFloat, 0xEE704BA1A91A72B2, 0x04BCBC10, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedBlackboardHash, 0x4406F5C340A186E4, 0x04BCBC80, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedBrawlingStyle, 0xBBA013AE1394A641, 0x04BCC070, 2 -> 1, [0x00: Arg]),
    spec!(GetPedCombatAttribute, 0x91D61B1C33D4DFA6, 0x03CD2A40, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedCurrentHeldWeapon, 0xA8FED2547BDA3A0F, 0x04A85C40, 2 -> 1, [0x00: Arg]),
    spec!(GetPedDamageCleanliness, 0x0174F4B57710012A, 0x04BCC350, 2 -> 1, [0x00: Arg]),
    spec!(GetPedDefensiveVolume, 0xF87CC96410D19078, 0x03CD2CA0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedFromIndexedItem, 0xBF98232BC004EAAC, 0x03E86C30, 1 -> 2, [0x00: Arg]),
    spec!(GetPedGrappler, 0x9DD62CE82F48514A, 0x04BCC800, 2 -> 2, [0x00: Arg]),
    spec!(GetPedGrappleStyle, 0xF0290C1C8AC4EA52, 0x04BCC700, 2 -> 1, [0x00: Arg]),
    spec!(GetPedHasInteractedWithPlayer, 0xBB4954CB6B81BC0A, 0x04BCCA80, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(GetPedHasSimplePlayerMemoryChanged, 0x90E268493C66A2C6, 0x04BCCB10, 4 -> 1, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetPedHeight, 0x8DEE048BE2B6E330, 0x04BCCCB0, 2 -> 1, [0x00: Arg]),
    spec!(GetPedInteractionPersonality, 0x4507736D2852C381, 0x04BCCD30, 2 -> 1, [0x00: Arg]),
    spec!(GetPedInTransportSeat, 0xE5C12AEA0013B4F5, 0x04BF46E0, 3 -> 2, [0x00: Arg, 0x10: Arg]),
    spec!(GetPedLastDroppedHat, 0x625203BDE08EB185, 0x04BCD0D0, 2 -> 2, [0x00: Arg]),
    spec!(GetPedRegisterProp, 0x743FFF14B2F2D1C2, 0x0445E630, 4 -> 2, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(GetPedSeeingRange, 0x9D606DF3D4562840, 0x04BCD7E0, 2 -> 1, [0x00: Arg]),
    spec!(GetPerscharModelName, 0x39FE8C2E5FF208F9, 0x04BCDF30, 1 -> 1, [0x00: Arg]),
    spec!(GetPinnedMapEntity, 0x447C2625B8CA1D5B, 0x03C0C030, 1 -> 2, [0x00: Arg]),
    spec!(GetScenarioPointTypePedIsUsing, 0xAA78625DD2FA8E44, 0x0445F1E0, 2 -> 1, [0x00: Arg]),
    spec!(GetScriptTaskActionTime, 0xDA0746BD58EF23A2, 0x044CC150, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(GetSecondsSinceBaseYear, 0xED1BC94D87027417, 0x03CD3220, 0 -> 1, []),
    spec!(GetStaminaDepletionMultiplier, 0xA65F76A47DA0922A, 0x04BCE950, 2 -> 1, [0x00: Arg]),
    spec!(GetStaminaRechargeMultiplier, 0x09CB540F1897814D, 0x04BCE9C0, 2 -> 1, [0x00: Arg]),
    spec!(GetStatusOfSavegameOperation, 0x086AC7EAE4F9A5D4, 0x03E87D00, 1 -> 1, [0x00: Arg]),
    spec!(GetTaskCombatReadyToShoot, 0xE26C9985A159AA0F, 0x044BF6D0, 2 -> 1, [0x00: Arg]),
    spec!(GetTotalPedDamageFromAi, 0xD60941296D371535, 0x04BDD0D0, 2 -> 1, [0x00: Arg]),
    spec!(GetTrainCar, 0x5E32AF5A98E5F836, 0x04A85EE0, 2 -> 2, [0x00: Arg]),
    spec!(GetTrainCarriageTrailerNumber, 0x3CED96829F482E23, 0x04A80060, 2 -> 1, [0x00: Arg]),
    spec!(GetTrainModelFromTrainConfigByCarIndex, 0x60660F2A720A095E, 0x04A82370, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(GetVehicleFromIndexedItem, 0xE8C8E64C1A873751, 0x03E88100, 1 -> 2, [0x00: Arg]),
    spec!(GetVolumeBounds, 0x0D239F60A8C8E665, 0x04A875C0, 3 -> 0, [0x00: Arg, 0x08: Out(0, 2), 0x10: Out(2, 2)]),
    spec!(GetWeaponObjectFromPed, 0x4BFA2EE339598764, 0x04A87B70, 2 -> 2, [0x00: Arg]),
    spec!(HasPedBeenShovedRecently, 0x9EC01035D60317DA, 0x04BCEEE0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(HasPedEmotionalPresetLoaded, 0xD96A260621C6FB4D, 0x04BCEDA0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(HasPedShotRecently, 0x94781DCF48244D67, 0x04BCEF40, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(HasPropSetLoaded2, 0xB29582692F6F5410, 0x04502790, 1 -> 1, [0x00: Arg]),
    spec!(HasTrainLoaded, 0x2AF6DFA142C3B5D1, 0x04A88370, 2 -> 1, [0x00: Arg]),
    spec!(InventoryGetInventoryIdFromPed, 0x5C09919CEC2DCB5D, 0x03E8A2D0, 2 -> 1, [0x00: Arg]),
    spec!(InventoryGetInventoryItemCountWithItemid, 0x0368842118780FA2, 0x03E8A820, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(InventoryReleaseItemCollection, 0xE6BD179ABD5D0CC5, 0x03E8B060, 1 -> 1, [0x00: Arg]),
    spec!(InverseKinematicsIsActive, 0xAF2338BA9F67EC6E, 0x03E93390, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsAnimalSkinned, 0xE63EAC6E775AA9B4, 0x04BCF4C0, 2 -> 1, [0x00: Arg]),
    spec!(IsAnyConversationPlaying, 0x0FE6A1905D353621, 0x04BF5520, 1 -> 1, [0x00: Arg]),
    spec!(IsBlipAttachedToAnyEntity, 0x7072A1E116098987, 0x044BFDE0, 1 -> 1, [0x00: Arg]),
    spec!(IsCamDataDictLoaded, 0x1A708DE222F483A5, 0x03CD3C60, 1 -> 1, [0x00: Arg]),
    spec!(IsEntityBeingDamagedByFire, 0x2308366D5BBABA6D, 0x03C0DCF0, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityConsumedByFire, 0x3F29A69C323DACAA, 0x03C0DD50, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityFrozen, 0xA848BFF0F7C2B682, 0x03C0DE10, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityFullyLooted, 0xFD17A8A9721BE166, 0x03C0DE70, 2 -> 1, [0x00: Arg]),
    spec!(IsEntityOnTrainTrack, 0x4B42F2AA7A8534F5, 0x03C0E380, 2 -> 1, [0x00: Arg]),
    spec!(IsExplosionInVolume, 0x3036EF851DB7DD5B, 0x03C0EA40, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsInteriorEntitySetValid, 0x8EF037D92A900E8F, 0x03E935D0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsModelAnObject, 0xF3059961D8B11E46, 0x044605A0, 1 -> 1, [0x00: Arg]),
    spec!(IsPedArrestingAnyPed, 0x2AD242DA563387A9, 0x044C0480, 2 -> 1, [0x00: Arg]),
    spec!(IsPedClimbingLadder, 0x4972AD4AA69BCBDB, 0x04BCFEC0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedCowering, 0x0A8FE2EB4F79373F, 0x04BCFFC0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedCurrentWeaponHolstered, 0x272EFAD142263DCA, 0x04A89310, 2 -> 1, [0x00: Arg]),
    spec!(IsPedDrunk, 0x10E774DDAF0EDB19, 0x04BD02E0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedIntimidated, 0x47C1D415A88864AA, 0x04BD0D20, 2 -> 1, [0x00: Arg]),
    spec!(IsPedInvestigating, 0xADB747C08A7C562C, 0x04BD0DA0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedInAnyConversation, 0xEE263907AB4E780E, 0x04BF5E10, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedInNavigableWater, 0xE6F8F3C623772F98, 0x04BD0B70, 2 -> 1, [0x00: Arg]),
    spec!(IsPedInPoint, 0xAF04EE80F87F8954, 0x04BD0C70, 6 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(IsPedLookingAtCoord, 0x1C090F3BAF70AFAC, 0x044C0760, 5 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(IsPedOnTransportEntity, 0x1231FF17EA610A49, 0x04BF6150, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsPedUsingActionMode2, 0x518ED3FC144DF729, 0x04BD1DB0, 2 -> 1, [0x00: Arg]),
    spec!(IsPedVisibilityTracked, 0x17786714AEFDCF83, 0x04BD1D50, 2 -> 1, [0x00: Arg]),
    spec!(IsPersistentCharacterDead, 0x59F8BD2814674C73, 0x04BD1E10, 2 -> 1, [0x00: Arg]),
    spec!(IsPlayerFreeFocusing, 0xF8F71B7DE5AE4019, 0x045032B0, 1 -> 1, [0x00: Arg]),
    spec!(IsScenarioBlockingAreaValid, 0x144626C96E5A0634, 0x04460170, 1 -> 1, [0x00: Arg]),
    spec!(IsScriptedConversationCreated, 0x282AFA82276AFB26, 0x04BF6850, 1 -> 1, [0x00: Arg]),
    spec!(IsScriptedConversionOngoing, 0xF5F5E1980FE3A8F1, 0x04BF6970, 1 -> 1, [0x00: Arg]),
    spec!(IsTextureInDict, 0x42128CC45D5AE796, 0x03C0F1A0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(IsTrackedEntityVisible, 0xD043456D3733248E, 0x03C0F330, 2 -> 1, [0x00: Arg]),
    spec!(IsTransportSeatOccupied, 0xC2F89CE1D1D1F9FD, 0x04BF6BF0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsVehicleBroughtToHalt, 0xFC25F193BFBAD843, 0x04A89E60, 2 -> 1, [0x00: Arg]),
    spec!(IsVehicleDoorBroken, 0xFD52CBFD168644A9, 0x04A89F20, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(IsVolumeLockRequestValid2, 0x594E7932095759AD, 0x04A8AC30, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponBinoculars, 0x895EAD2037ACDCF1, 0x04A8AFB0, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponKit, 0x57AB07049545284F, 0x04A8B370, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponKit2, 0x6B750F9DB61BFB7C, 0x04A8B490, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponKnife, 0x936EE6A686D1C108, 0x04A8B190, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponOneHanded, 0x478505F826AA011B, 0x04A8B4F0, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponSilent, 0xF5C837D4A7F62435, 0x04A8B7F0, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponSniper, 0x7BFB8D1A95299AB7, 0x04A8B850, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponThrowable, 0xED257DEECF183E94, 0x04A8B9D0, 1 -> 1, [0x00: Arg]),
    spec!(IsWeaponTwoHanded, 0x130C62FEFAA9162D, 0x04A8BA30, 1 -> 1, [0x00: Arg]),
    spec!(ItemdatabaseDoesItemHaveTag, 0xA52A97A900A04A9F, 0x03E8CA90, 3 -> 1, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(ItemdatabaseIsBundleValid, 0x916359D1BCF77ED5, 0x03E8DEB0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(ItemdatabaseIsKeyValid, 0x77CCC02E92A2AE4E, 0x03E8E030, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(ItemdatabaseReleaseItemCollection, 0x056CC52134484912, 0x03E8E280, 1 -> 1, [0x00: Arg]),
    spec!(LoadCameraDataDict, 0x389BC6BE95B2DDB0, 0x03CD4C30, 1 -> 0, [0x00: Arg]),
    spec!(MakePedReload, 0x008104EC861E1AEE, 0x04A8BDA0, 2 -> 1, [0x00: Arg]),
    spec!(ModifyPlayerUiPrompt, 0x0F91BE31F8AE2B9E, 0x04504080, 4 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(ModifyPlayerUiPromptForPed, 0x0658B9CA5C24C812, 0x04504010, 6 -> 0, [0x00: Arg, 0x08: Arg, 0x18: Arg, 0x20: Arg, 0x28: Arg]),
    spec!(ModifyVolumeLockLocation, 0x48F1C0CF13BC3D00, 0x04A8BEE0, 3 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(NavmeshClearRequestedPath, 0x00888BD299E44E1E, 0x04BD26E0, 1 -> 1, [0x00: Arg]),
    spec!(NavmeshRequestedPathNumWaypoints, 0xF8FC2DD02B8F8DA1, 0x04BD27C0, 1 -> 1, [0x00: Arg]),
    spec!(NavmeshRequestedPathQueryStatus, 0x11DD6E37C5F07D09, 0x04BD2950, 1 -> 1, [0x00: Arg]),
    spec!(NavmeshRequestedPathWaypointsFound, 0xBEF1499677FF8891, 0x04BD2890, 1 -> 1, [0x00: Arg]),
    spec!(NavmeshRequestedPathWaypointsTerrain, 0x549D840509E30121, 0x04BD28F0, 1 -> 1, [0x00: Arg]),
    spec!(NavmeshRequestedPathWaypointByIndex, 0x51A93756BCF07CE6, 0x04BD2820, 2 -> 2, [0x00: Arg, 0x08: Arg]),
    spec!(NetworkSpawnConfigSetLevelWaterDepth, 0x6EEFBF06423398E4, 0x04C159C0, 1 -> 0, [0x00: Arg]),
    spec!(NumPixelsVisibleAtTrackedPoint, 0x25901836201CCD5A, 0x03C0F860, 1 -> 1, [0x00: Arg]),
    spec!(ParseddataGetNumChildren, 0xAE6A18549414E972, 0x03CD4E90, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(ParseddataLoadFileHash, 0xA0EA9D0D2682726F, 0x03CD4FB0, 1 -> 1, [0x00: Arg]),
    spec!(ParseddataUnloadFile, 0x3FA07E46ED6A980F, 0x03CD5070, 1 -> 0, [0x00: Arg]),
    spec!(PedApplySpeechRelationship, 0x87B5595CE1FE8BFB, 0x04BD2DE0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(PedClearLocoMotion, 0xD45080B26CA3091B, 0x04BD2FE0, 2 -> 0, [0x00: Arg]),
    spec!(PedIsInScenarioBase, 0x7648196AFD1444C6, 0x0445FBB0, 2 -> 1, [0x00: Arg]),
    spec!(PedRemoveSpeechRelationship, 0x21F60CB9D4B31E8F, 0x04BD32E0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(PedSetSimplePlayerMemory, 0xCBD9917D3B6B3895, 0x04BD31F0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(PedWasKilledByHeadshot, 0xCA87839BF9056B37, 0x04BD3360, 2 -> 1, [0x00: Arg]),
    spec!(PinMapEntity, 0xBD3E412C555348BB, 0x03C0FB50, 2 -> 1, [0x00: Arg]),
    spec!(PlaySoundFromScriptedPedAmbientSpeech, 0xC38393964E7013EC, 0x04BF71A0, 1 -> 1, [0x00: Arg]),
    spec!(QueueSavegameOperation, 0x25B9A814D864F969, 0x03E8EB30, 1 -> 1, [0x00: Arg]),
    spec!(RemoveAmbientAvoidanceRestriction, 0xF4D6BEFD8B3D4C23, 0x04505500, 1 -> 0, [0x00: Arg]),
    spec!(RemoveEntityFromEntityMask, 0x800ACB87A9587917, 0x03C10F60, 2 -> 0, [0x00: Arg]),
    spec!(RemoveMotionTypeAsset, 0xBB6F93202184D4BE, 0x04BD4040, 3 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(RemoveNavmeshBlockingVolume, 0x3846911DD3783C1E, 0x04BD4140, 1 -> 0, [0x00: Arg]),
    spec!(RemovePedBlackboardBool, 0xACC865CD59098413, 0x04BD4210, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemovePedBlackboardFloat, 0xE47FDF45BEEE761A, 0x04BD4270, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemovePedBlackboardHash, 0xBDEA986FF1E8C879, 0x04BD42D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemovePedBlackboardInt, 0x587EC1987E48ABD7, 0x04BD4330, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemovePedEmotionalPreset, 0xFE57DAA503C454E7, 0x04BD3D80, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RemovePedFromMount, 0x3AE77C56ACC848DE, 0x04BD4450, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(RemovePedStayOutVolume, 0x2D24BE0AF354BFB3, 0x04BD45B0, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(RemovePropFromMinimap, 0x5DD14C111FA80156, 0x044C2170, 1 -> 0, [0x00: Arg]),
    spec!(RemoveScenarioAsset, 0x35A5067AB1222616, 0x04460E20, 1 -> 1, [0x00: Arg]),
    spec!(RemoveTarget, 0xC2735C01B8F8163D, 0x03CD5E70, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RequestEntityVisibilityTracking, 0xC5B54E29C0F739E9, 0x03C118D0, 2 -> 0, [0x00: Arg]),
    spec!(RequestMotionTypeAsset, 0x656E61FC0815DAF4, 0x04BD4920, 3 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(RequestPedEmotionalPreset, 0x52E66EA0A3C3AA15, 0x04BD47D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(RequestPropSet2, 0xA70C535418D0A6E6, 0x045059B0, 1 -> 1, [0x00: Arg]),
    spec!(RequestThreadExit, 0xA8529B93821B9BCE, 0x04461290, 1 -> 0, [0x00: Arg]),
    spec!(ReserveAmbientPeds, 0x2570FD4B126A7D4C, 0x04BD4A60, 1 -> 0, [0x00: Arg]),
    spec!(ReserveAmbientPedsTotal, 0xE01E29BB0FF71F45, 0x04BD4AB0, 1 -> 0, [0x00: Arg]),
    spec!(ResetPerscharSchedule, 0x6D32BF9374BBD8C5, 0x04BD53C0, 1 -> 0, [0x00: Arg]),
    spec!(RetaskPersistentCharacter, 0x8023FCE99CE32D28, 0x04BD55B0, 2 -> 0, [0x00: Arg]),
    spec!(RevivePerschar, 0x687EADEAB6573D32, 0x04BD56F0, 2 -> 1, [0x00: Arg]),
    spec!(SetAmmoTypeForPedWeapon, 0xADC7CC1D3363BC6C, 0x04A8E2C0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetAnimalIsWild, 0x320C3FF45146827B, 0x03C05330, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetCamFocusDistance, 0xE48A98CDEE0CD449, 0x03CD65F0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetCarriablePickupLight, 0x2142081B5B71B7FE, 0x03C12A50, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetCurrentDefenseAgainstPlayersModifier, 0x02B214F5F961220E, 0x04BDD350, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityCarryingFlag, 0x30B8EEA2E700CEEF, 0x03C13410, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetEntityDisableFire, 0x9D8C4DD8A91F8CA2, 0x03C13800, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityFadeIn, 0xBBFB173656E19306, 0x03C139A0, 2 -> 0, [0x00: Arg]),
    spec!(SetEntityFullyLooted, 0x700167729430A0C2, 0x03C13A60, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityLockonPointOffset, 0x46014ACA5080CF66, 0x03C15740, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetEntityRotationParallelToLine, 0xAC03F3022BA44764, 0x03C14C80, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg]),
    spec!(SetEntityThreatTier, 0x734164F8B4BC9453, 0x03C14E30, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetEventTrackerForPed, 0xC2C39DAF44E1BE22, 0x03C150D0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetItemInteractionState, 0xCAC66A344CAC8F2A, 0x044C3680, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetLightsColorForEntity, 0x9DD690B6913D5986, 0x03C15510, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetLightsIntensityForEntity, 0x53A80D1BF83F0785, 0x03C155C0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetMaterialFillLevelForEntity, 0x4D610E569969AA00, 0x03C158E0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetMaxWantedLevel2, 0xEA51341D15921F32, 0x03E90BC0, 1 -> 0, [0x00: Arg]),
    spec!(SetMillisecondsPerGameMinute, 0xB7253097FB1124C7, 0x03CD7780, 1 -> 0, [0x00: Arg]),
    spec!(SetMinimapFowShouldUpdate, 0x0815AC2C9CD55EF4, 0x044C36E0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetMinimapZone, 0x439336FF59A81362, 0x044C2C00, 1 -> 0, [0x00: Arg]),
    spec!(SetObjectBreakScale, 0xE809A77600466002, 0x04C172B0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetObjectBurnLevel, 0x2324453AD86839CC, 0x04C16A80, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetObjectInteractionPreset, 0x010C80883550D433, 0x04C171F0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetObjectKickable, 0x2B67D96048FE825B, 0x04C17370, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetObjectTargettableFocus, 0xB8E55F715DD8ED17, 0x04C17560, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetPedActivateWoundEffect, 0x18E46995002AB260, 0x04BD5A60, 9 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg, 0x30: Arg, 0x40: Arg]),
    spec!(SetPedActivePlayerType, 0x378F4D204D7A52F1, 0x04BD7860, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedBlackboardBool, 0xE734F08A346BFE06, 0x04BD7BF0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetPedBlackboardFloat, 0xB0141D42BC83F724, 0x04BD7C60, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetPedBlackboardHash, 0x30E9A1F2589D3629, 0x04BD7CC0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetPedBlackboardInt, 0xB3C09450A0ACFEF3, 0x04BD7D20, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetPedBrawlingStyle, 0xD7732A927457C33B, 0x04BD7E70, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCanBeLassoed, 0x20881BB60296BC49, 0x04BD7FF0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCombatAttributeHash, 0xBE1B8DA3428AAFFE, 0x03CD7BC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCombatBehaviour, 0x8F444F566DC75C26, 0x03CD7AC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedCombatStyle, 0x8BC575A37533FAF9, 0x03CD7E50, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(SetPedCombatStyleMod, 0x5917EB1574E171CA, 0x03CD7DC0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetPedDamageCleanliness, 0xFE57F85A8AD78DFE, 0x04BD86D0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedDefensiveSphereAttachedToEntity, 0x9BF4C613E7ABDE83, 0x03CD8180, 9 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(SetPedDesiredLocoMotionType, 0x13334B63760A1852, 0x04BD8A40, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedDesiresGroup, 0x9985AF28452D5CEE, 0x04BD8BC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedHealthConfig, 0xFC4BC5C80947D031, 0x04BD9160, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedInteractionPersonality, 0xF8EFA055DB37D109, 0x04BD94E0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedLawBehaviour, 0x0E8BD0B87E6522A1, 0x03E90CC0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedMeleeAction, 0xC8E38BF83B750BDF, 0x04BD9C20, 3 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedPersonality, 0x52D2DBC84749BCF1, 0x04BDA380, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedRagdollBoneScale, 0x703C39E53E856B33, 0x04BDA4E0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetPedShouldIgnoreAvoidanceVolumes, 0xBFE6D77B08B1ECB0, 0x04507010, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedUseTransportSeatPreference, 0x8D7698A948F860B3, 0x04BF9090, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(SetPedVoiceVolume, 0xDBD39D942FA529E0, 0x04BDBB00, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetPedWeaponAttachPointVisibility, 0xA3F368F3981DE533, 0x04A90C90, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetPerscharSchedule, 0x513A2986E7829A0C, 0x04BDAFB0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetPlayerCanPickupHat, 0x109F8E3B535BA223, 0x04507D10, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetPlayerGreetDisabledForPed, 0xEAC984ABE6E8C3C0, 0x04BDB1A0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(SetPlayerLocalAccuracyFloorModifier, 0x04319582B1596E77, 0x04508200, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetRemovePedNetworked, 0x0AA5AD4EC65D03A5, 0x04BDB460, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetScenarioGroupEnabledHash, 0x9154773266DA1224, 0x044627A0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetShowInfoCard, 0x4C0C8FDC23977D64, 0x04508AF0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(SetStagedPedFlag, 0x45F42D03FD7184C4, 0x04BDBA20, 2 -> 0, [0x00: Arg]),
    spec!(SetTotalPedDamageFromAi, 0x46EC379F8C4906F8, 0x04BDD4F0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetTrainDestructionEnabled, 0x866F7F5FF81D1DE1, 0x04A91670, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetTrainLeaveStation, 0x88B978908781BCB8, 0x04A962D0, 2 -> 0, [0x00: Arg]),
    spec!(SetTrainStopsForStations, 0x55E0FF6EBE7D3FC8, 0x04A91790, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(SetVehicleRoadLinkForced, 0x29FD7AC33D19D987, 0x04A94410, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(SetWhistleConfigForPed, 0x7439640C669C97E5, 0x04BF86D0, 4 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(ShouldUse24HourClock, 0xCBA0BB22FE8830DF, 0x03E92380, 0 -> 1, []),
    spec!(ShouldUseMetricMeasurements2, 0x45ADEEF5A743238A, 0x03E923D0, 0 -> 1, []),
    spec!(ShouldUseMetricTemperature, 0x8A4554B000B550CD, 0x03E92420, 0 -> 1, []),
    spec!(ShouldUseMetricWeight, 0x1247A15D70DBEA80, 0x03E92470, 0 -> 1, []),
    spec!(SimulatedRouteCreate, 0x547C02B702A44CA5, 0x04462BC0, 4 -> 1, [0x00: Arg, 0x10: Arg]),
    spec!(SimulatedRouteDelete, 0x04D9119AB6F82F1B, 0x04462C30, 1 -> 0, [0x00: Arg]),
    spec!(SimulatedRouteExists, 0x7280A1F49A57E694, 0x04462C80, 1 -> 1, [0x00: Arg]),
    spec!(StopAllScriptedConversions, 0x4877AC4CC9AA6EB7, 0x04BF0670, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(TaskBoardVehicle, 0x7C8340831AC2E852, 0x04BF9CB0, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg]),
    spec!(TaskForceFireAtEntityWhileAiming, 0xCE08AD99DBE913D0, 0x044C5A50, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(TaskGuardDefensiveArea, 0x89453293E0364CC6, 0x044C6940, 8 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg]),
    spec!(TaskIntimidated2, 0xE88E5D776CC533E5, 0x044C6CE0, 10 -> 1, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg]),
    spec!(TaskJump2, 0xEC828DAB6EF7CEFC, 0x044C6E60, 6 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(TaskKnockedOutSetDuration, 0x1E908484004ADF5C, 0x044C6FB0, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskKnockedOutSetTuning, 0x3CE6C12574E0209C, 0x044C6F50, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskUseNearestScenarioToCoord, 0x9991D4F1CDD40215, 0x044C8AD0, 10 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg, 0x48: Arg]),
    spec!(TaskVehicleAddNextDestination, 0x143AE814E2EDA7EB, 0x044C8D50, 4 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(TaskVehicleDriveToDestination2, 0x2C331D45C6EF8C46, 0x044C91C0, 9 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg, 0x38: Arg, 0x40: Arg]),
    spec!(TaskVehicleDriveToPoint2, 0xE17418369ADB5767, 0x044C9310, 7 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg, 0x28: Arg, 0x30: Arg]),
    spec!(TogglePlayerPedFlinch, 0xD4EBCC4AF61C873A, 0x04BDC610, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x20: Arg]),
    spec!(TriggerMusicEventWithHash, 0x4B2BD70BFA29E6A0, 0x04BFA2B0, 1 -> 1, [0x00: Arg]),
    spec!(TriggerTrainWhistle, 0x9CA33D4D301EDD13, 0x04A964D0, 5 -> 0, [0x00: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(UilogClearCachedObjective, 0xD884BE07200F2BE8, 0x044BC7A0, 0 -> 0, []),
    spec!(UiPromptClearHorizontalOrientation, 0xBEBD6CD59F6ACA73, 0x044FBB20, 1 -> 0, [0x00: Arg]),
    spec!(UiPromptContextSetPoint, 0xD3C7B04C517B3A11, 0x0450AD80, 3 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptContextSetRadius, 0x48835B97F38E7FFE, 0x0450ADE0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptDelete, 0xB2EC30A6FF121772, 0x0450AE80, 1 -> 0, [0x00: Arg]),
    spec!(UiPromptHasHoldModeCompleted, 0xBF10F9E81F09A0F9, 0x0450AF80, 1 -> 1, [0x00: Arg]),
    spec!(UiPromptIsEnabled, 0x4A7480D7F2FF1220, 0x0450B0A0, 1 -> 1, [0x00: Arg]),
    spec!(UiPromptIsJustPressed, 0xE2C0533AD878339E, 0x0450AFE0, 1 -> 1, [0x00: Arg]),
    spec!(UiPromptIsPressed, 0xFF799680DE19F1DC, 0x0450B040, 1 -> 1, [0x00: Arg]),
    spec!(UiPromptIsValid, 0x22EA7656CB8B9604, 0x0450B100, 1 -> 1, [0x00: Arg]),
    spec!(UiPromptRegisterBegin, 0xA5AE6BE6FB06821B, 0x044FBAD0, 0 -> 1, []),
    spec!(UiPromptRegisterEnd, 0x5DD527460855D969, 0x0450AED0, 1 -> 0, [0x00: Arg]),
    spec!(UiPromptSetAllowedAction, 0x7C34F150A9A3E31E, 0x0450B710, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetAttribute, 0x1D1E7FC0A9F1892A, 0x0450B760, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(UiPromptSetControlAction, 0x6B5F7DA74ACAD48B, 0x0450B7C0, 2 -> 1, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetEnabled, 0xC59CF2DE75F04B2F, 0x0450B8E0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetHoldAutoFillMode, 0xC83EBA29C316CD18, 0x0450B930, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(UiPromptSetHoldIndefinitelyMode, 0x14D07D2E15A330B1, 0x0450B980, 1 -> 0, [0x00: Arg]),
    spec!(UiPromptSetMashAutoFillMode, 0x833997FE93C6A782, 0x0450BA70, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(UiPromptSetMashIndefinitelyMode, 0xED8D8D8B8499176C, 0x0450BAC0, 1 -> 0, [0x00: Arg]),
    spec!(UiPromptSetMashManualMode, 0x742C3E39CD208D62, 0x0450BC00, 5 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg, 0x20: Arg]),
    spec!(UiPromptSetMashManualModeDecaySpeed, 0x80464BCE82C6C3DB, 0x0450BB10, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetMashManualModeIncreasePerPress, 0x9FC957AA5F2E2863, 0x0450BB60, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetMashManualModePressedGrowthSpeed, 0x67A7D3D6A9244D90, 0x0450BBB0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetMashMode, 0xF8E3808E209BDC40, 0x0450BC70, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetMashWithResistanceMode, 0xA105860A32E4200E, 0x0450BCC0, 4 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg, 0x18: Arg]),
    spec!(UiPromptSetPressedTimedMode, 0xAE2ABD89EB8C2C50, 0x0450BD70, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetPriority, 0x2F2E9D7635DB0AD7, 0x0450BDC0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetRegisterHorizontalOrientation, 0x14DD376A26BA6EA8, 0x0450BE10, 0 -> 1, []),
    spec!(UiPromptSetRotateMode, 0x04C2DA7E85418F6A, 0x0450BE60, 3 -> 0, [0x00: Arg, 0x08: Arg, 0x10: Arg]),
    spec!(UiPromptSetStandardMode, 0x66888BE43399A986, 0x0450BEC0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetTransportMode, 0x38C599AA7891B5CA, 0x0450C000, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetType, 0x6406DC4E0B5A3BAF, 0x0450C050, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetUrgentPulsingEnabled, 0xF70580D33A0BD711, 0x0450C0A0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UiPromptSetVisible, 0x021F8A118EDEA533, 0x0450C0F0, 2 -> 0, [0x00: Arg, 0x08: Arg]),
    spec!(UnloadCameraDataDict, 0x6C6C9CD486741BC3, 0x03CD9B40, 1 -> 0, [0x00: Arg]),
    spec!(UnpinMapEntity, 0xC812A8A62D46387A, 0x03C17B00, 1 -> 0, [0x00: Arg]),
    spec!(UnreserveAmbientPeds, 0x859AE38E82B18F59, 0x04BDCA30, 1 -> 0, [0x00: Arg]),
    spec!(UpdatePedWoundEffect, 0x726EE0B6994E3488, 0x04BDCA80, 3 -> 0, [0x00: Arg, 0x10: Arg]),
    spec!(WarpPedOutOfVehicle, 0x44C88ED01F49E127, 0x04BFAA50, 2 -> 0, [0x00: Arg]),
    // generated: gen_named_natives.py (end)
];

/// What fills a byte range of a native's argument cells.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldSource {
    /// The logical argument at this index.
    Argument { index: usize, kind: ValueKind },
    /// A fixed value copied from the title's own call sites.
    Constant(String),
    /// The address of backend scratch cells `slot..slot + cells` that the
    /// wrapper writes an output into.
    Output { slot: usize, cells: usize },
    /// The address of backend scratch cells `slot..slot + cells` holding the
    /// logical argument at this index, which the wrapper reads through.
    Reference {
        index: usize,
        kind: ValueKind,
        slot: usize,
        cells: usize,
    },
}

/// One encoded byte range of a wrapper's argument cells.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldInfo {
    pub offset: usize,
    pub size: usize,
    pub source: FieldSource,
}

impl WrapperSpec {
    /// The byte ranges this backend writes, in order, for documentation and
    /// tools. Cells not listed are zero.
    pub fn fields(&self) -> Vec<FieldInfo> {
        let kinds = self.native.info().arguments;
        let mut next = 0;
        self.layout
            .iter()
            .map(|&At(offset, put)| {
                let (size, source) = match put {
                    Arg | Packed => {
                        let kind = kinds[next];
                        let size = match (put, kind) {
                            (Packed, _) => 4,
                            (
                                _,
                                ValueKind::Entity
                                | ValueKind::PersistentCharacter
                                | ValueKind::Vector
                                | ValueKind::WorldPosition,
                            ) => 16,
                            (_, ValueKind::Float) => 4,
                            _ => 8,
                        };
                        next += 1;
                        (
                            size,
                            FieldSource::Argument {
                                index: next - 1,
                                kind,
                            },
                        )
                    }
                    Int(v) => (8, FieldSource::Constant(v.to_string())),
                    F32(v) => (4, FieldSource::Constant(format!("{v:?}"))),
                    I32(v) => (4, FieldSource::Constant(v.to_string())),
                    Out(slot, cells) => (
                        8,
                        FieldSource::Output {
                            slot: slot.into(),
                            cells: cells.into(),
                        },
                    ),
                    Ref(slot) => {
                        let kind = kinds[next];
                        next += 1;
                        (
                            8,
                            FieldSource::Reference {
                                index: next - 1,
                                kind,
                                slot: slot.into(),
                                cells: kind_cells(kind),
                            },
                        )
                    }
                };
                FieldInfo {
                    offset: offset as usize,
                    size,
                    source,
                }
            })
            .collect()
    }

    /// The scratch ranges (`slot`, `cells`) this wrapper writes, in layout
    /// order. Result kinds decode their outputs in this order.
    pub fn outputs(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.layout.iter().filter_map(|&At(_, put)| match put {
            Out(slot, cells) => Some((usize::from(slot), usize::from(cells))),
            _ => None,
        })
    }

    /// The scratch ranges (`slot`, `cells`) that carry arguments by
    /// reference, in layout order.
    pub fn references(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let kinds = self.native.info().arguments;
        let mut next = 0;
        self.layout.iter().filter_map(move |&At(_, put)| match put {
            Arg | Packed => {
                next += 1;
                None
            }
            Ref(slot) => {
                next += 1;
                Some((usize::from(slot), kind_cells(kinds[next - 1])))
            }
            _ => None,
        })
    }
}

/// Cells one logical value takes: two for handles and vectors.
fn kind_cells(kind: ValueKind) -> usize {
    match kind {
        ValueKind::Entity
        | ValueKind::PersistentCharacter
        | ValueKind::Vector
        | ValueKind::WorldPosition => 2,
        // Array pointer and four 32-bit counts.
        ValueKind::ItemKeys => 3,
        _ => 1,
    }
}

/// Largest script array of item keys the backend reads.
const MAX_ITEM_ARRAY: u32 = 256;

/// Copy the item keys out of a script array the engine just created at
/// `address` (0 when it made none). Layout, from the array helpers
/// 0xAEB590 (create) and 0x53C7F30 (store): element count u32 at +0x08,
/// element stride u32 at +0x10, flags at +0x14 (bit 0: plain 8-byte
/// elements), elements from +0x28. The array is garbage-collected script
/// memory, so it is read here, during the native call on the same thread.
fn read_item_keys(address: u64) -> Result<ItemKeyList, NativeError> {
    let mut list = ItemKeyList::new();
    if address == 0 {
        return Ok(list);
    }
    if !address.is_multiple_of(8) || address >= 0x0000_8000_0000_0000 {
        return Err(NativeError::InvalidResult);
    }
    let read_u32 = |offset: u64| -> u32 {
        // SAFETY: `address` is a script array the wrapper just stored; the
        // header fields lie inside its 0x28-byte header.
        unsafe {
            std::ptr::with_exposed_provenance::<u32>((address + offset) as usize).read_unaligned()
        }
    };
    let count = read_u32(0x08);
    let flags = read_u32(0x14);
    let stride = if flags & 1 != 0 { 8 } else { read_u32(0x10) };
    if count > MAX_ITEM_ARRAY || !(8..=64).contains(&stride) {
        return Err(NativeError::InvalidResult);
    }
    for index in 0..u64::from(count) {
        let at = address + 0x28 + index * u64::from(stride);
        // SAFETY: inside the array's `count` elements of `stride` bytes.
        let key = unsafe { std::ptr::with_exposed_provenance::<u64>(at as usize).read_unaligned() };
        list.push(ItemKey(key));
    }
    Ok(list)
}

pub fn spec(native: Native) -> Option<&'static WrapperSpec> {
    XBOX_1_0_2_1.iter().find(|spec| spec.native == native)
}

/// Check a mapped wrapper's leading bytes before trusting its RVA: it must
/// start with the context-status check and embed its own hash
/// (`movabs rcx, <hash>`) in the hash-report branch.
pub fn wrapper_matches(code: &[u8], hash: u64) -> bool {
    const STATUS_CHECK: [u8; 4] = [0x83, 0x79, 0x10, 0x00]; // cmp dword [rcx+0x10], 0
    let head = &code[..code.len().min(16)];
    let mut movabs = [0x48, 0xB9, 0, 0, 0, 0, 0, 0, 0, 0];
    movabs[2..].copy_from_slice(&hash.to_le_bytes());
    head.windows(4).any(|w| w == STATUS_CHECK) && code.windows(10).any(|w| w == movabs)
}

/// Game handles are two cells; the SDK sees host-issued tokens.
#[derive(Default)]
struct Handles {
    to_token: HashMap<[u64; 2], u64>,
    to_handle: HashMap<u64, [u64; 2]>,
    next: u64,
}

impl Handles {
    fn token(&mut self, handle: [u64; 2]) -> Result<u64, NativeError> {
        if handle == [0, 0] {
            return Ok(0);
        }
        if let Some(&token) = self.to_token.get(&handle) {
            return Ok(token);
        }
        if self.to_token.len() >= MAX_HANDLES {
            return Err(NativeError::HandleTableFull);
        }
        self.next += 1;
        self.to_token.insert(handle, self.next);
        self.to_handle.insert(self.next, handle);
        Ok(self.next)
    }

    fn handle(&self, token: u64) -> Result<[u64; 2], NativeError> {
        if token == 0 {
            return Ok([0, 0]);
        }
        self.to_handle
            .get(&token)
            .copied()
            .ok_or(NativeError::StaleEntity)
    }

    fn clear(&mut self) {
        self.to_token.clear();
        self.to_handle.clear();
        // Tokens keep increasing so an old token never aliases a new handle.
    }
}

/// Whether state-changing natives may run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MutationPolicy {
    /// Read-only: the safe default until a mutation milestone passes.
    #[default]
    Deny,
    Allow,
}

pub struct ScarlettBackend<I> {
    invoker: I,
    /// Natives whose wrappers passed [`wrapper_matches`] in this process.
    verified: Vec<Native>,
    mutation: MutationPolicy,
    /// Call natives listed as crashing in [`crate::hazards::HAZARDS`].
    allow_hazards: bool,
    entities: Handles,
    characters: Handles,
    trace: Option<NativeTrace>,
}

impl<I: WrapperInvoker> ScarlettBackend<I> {
    /// `verified` lists the natives whose mapped wrappers were checked.
    pub fn new(invoker: I, verified: Vec<Native>, mutation: MutationPolicy) -> Self {
        Self {
            invoker,
            verified,
            mutation,
            allow_hazards: false,
            entities: Handles::default(),
            characters: Handles::default(),
            trace: None,
        }
    }

    /// Record every call that reaches this backend (see [`NativeTrace`]).
    /// `None` keeps tracing off, which costs nothing per call.
    pub fn with_trace(mut self, trace: Option<NativeTrace>) -> Self {
        self.trace = trace;
        self
    }

    pub fn set_mutation(&mut self, mutation: MutationPolicy) {
        self.mutation = mutation;
    }

    /// Let natives that crashed the game in testing run anyway
    /// ([`crate::hazards`]). Off by default: they fail with
    /// [`NativeError::Hazard`] before the wrapper is called.
    pub fn with_hazards_allowed(mut self, allow: bool) -> Self {
        self.allow_hazards = allow;
        self
    }

    /// Forget every handle, after a load, a switch or a session reset. Old
    /// references then fail with `StaleEntity`.
    pub fn world_reset(&mut self) {
        self.entities.clear();
        self.characters.clear();
    }

    pub fn invoker(&mut self) -> &mut I {
        &mut self.invoker
    }

    /// `scratch` is the address of this call's [`Scratch`] cells; `staged`
    /// receives what must be in them before the call (`Ref` arguments).
    fn encode(
        &self,
        spec: &WrapperSpec,
        arguments: &[Value],
        cells: &mut [u64; ARG_CELLS],
        scratch: u64,
        staged: &mut [u64; SCRATCH_CELLS],
    ) -> Result<(), NativeError> {
        let mut bytes = [0_u8; ARG_CELLS * 8];
        let mut next = arguments.iter().enumerate();
        for &At(offset, put) in spec.layout {
            let at = offset as usize;
            match put {
                Arg => {
                    let (index, value) = next.next().ok_or(NativeError::ArgumentCount {
                        expected: spec.native.info().arguments.len(),
                        actual: arguments.len(),
                    })?;
                    if !self.write_arg(&mut bytes, at, *value)? {
                        return Err(NativeError::InvalidArgument { index });
                    }
                }
                Packed => {
                    let (index, value) = next.next().ok_or(NativeError::ArgumentCount {
                        expected: spec.native.info().arguments.len(),
                        actual: arguments.len(),
                    })?;
                    let word = match *value {
                        Value::Float(v) => v.to_bits(),
                        Value::Int(v) => v as u32,
                        Value::Hash(v) | Value::Unsigned(v) => v,
                        _ => return Err(NativeError::InvalidArgument { index }),
                    };
                    bytes[at..at + 4].copy_from_slice(&word.to_le_bytes());
                }
                Int(v) => bytes[at..at + 8].copy_from_slice(&v.to_le_bytes()),
                F32(v) => bytes[at..at + 4].copy_from_slice(&v.to_bits().to_le_bytes()),
                I32(v) => bytes[at..at + 4].copy_from_slice(&v.to_le_bytes()),
                Out(slot, width) => {
                    let (slot, width) = (usize::from(slot), usize::from(width));
                    // A layout error the spec tests catch. Never hand the
                    // wrapper an address it could write past.
                    if width == 0 || slot + width > SCRATCH_CELLS || (width > 1 && slot % 2 != 0) {
                        return Err(NativeError::CallFailed);
                    }
                    let address = scratch + (slot * 8) as u64;
                    bytes[at..at + 8].copy_from_slice(&address.to_le_bytes());
                }
                Ref(slot) => {
                    let (index, value) = next.next().ok_or(NativeError::ArgumentCount {
                        expected: spec.native.info().arguments.len(),
                        actual: arguments.len(),
                    })?;
                    let (slot, width) = (usize::from(slot), kind_cells(value.kind()));
                    if slot + width > SCRATCH_CELLS || (width > 1 && slot % 2 != 0) {
                        return Err(NativeError::CallFailed);
                    }
                    let mut value_bytes = [0_u8; 16];
                    if !self.write_arg(&mut value_bytes, 0, *value)? {
                        return Err(NativeError::InvalidArgument { index });
                    }
                    for (i, chunk) in value_bytes.as_chunks::<8>().0[..width].iter().enumerate() {
                        staged[slot + i] = u64::from_le_bytes(*chunk);
                    }
                    let address = scratch + (slot * 8) as u64;
                    bytes[at..at + 8].copy_from_slice(&address.to_le_bytes());
                }
            }
        }
        if next.next().is_some() {
            return Err(NativeError::ArgumentCount {
                expected: spec
                    .layout
                    .iter()
                    .filter(|a| matches!(a.1, Arg | Packed | Ref(_)))
                    .count(),
                actual: arguments.len(),
            });
        }
        for (cell, chunk) in cells.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *cell = u64::from_le_bytes(*chunk);
        }
        Ok(())
    }

    /// Returns `false` for a value kind that has no cell encoding.
    fn write_arg(&self, bytes: &mut [u8], at: usize, value: Value) -> Result<bool, NativeError> {
        let mut put16 = |pair: [u64; 2]| {
            bytes[at..at + 8].copy_from_slice(&pair[0].to_le_bytes());
            bytes[at + 8..at + 16].copy_from_slice(&pair[1].to_le_bytes());
        };
        match value {
            Value::Entity(entity) => put16(self.entities.handle(entity.host_token())?),
            Value::PersistentCharacter(PersistentCharacterId(id)) => {
                put16(self.characters.handle(u64::from(id))?)
            }
            Value::Vector(v) => put16(vector_cells(v)),
            Value::WorldPosition(p) => put16(vector_cells(p.into())),
            Value::Boolean(b) => bytes[at..at + 8].copy_from_slice(&u64::from(b).to_le_bytes()),
            Value::Int(v) => bytes[at..at + 8].copy_from_slice(&i64::from(v).to_le_bytes()),
            // Script hashes are signed 32-bit values widened to a cell.
            Value::Hash(v) | Value::Model(ModelHash(v)) | Value::Outfit(OutfitId(v)) => {
                bytes[at..at + 8].copy_from_slice(&i64::from(v as i32).to_le_bytes())
            }
            Value::Unsigned(v) => bytes[at..at + 8].copy_from_slice(&u64::from(v).to_le_bytes()),
            // Item keys fill the whole cell.
            Value::ItemKey(ItemKey(v)) => bytes[at..at + 8].copy_from_slice(&v.to_le_bytes()),
            Value::Float(v) => bytes[at..at + 4].copy_from_slice(&v.to_bits().to_le_bytes()),
            Value::Unit | Value::Projection(_) | Value::Ground(_) | Value::ItemKeys(_) => {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// One pointer output of kind `kind` from its scratch cells.
    fn decode_output(&mut self, kind: ValueKind, cells: &[u64]) -> Result<Value, NativeError> {
        if cells.len() != kind_cells(kind)
            || matches!(
                kind,
                ValueKind::Unit | ValueKind::Projection | ValueKind::Ground
            )
        {
            return Err(NativeError::InvalidResult);
        }
        let mut padded = [0_u64; RESULT_CELLS];
        padded[..cells.len()].copy_from_slice(cells);
        self.decode(kind, &padded, &[])
    }

    /// `outputs` holds the scratch cells of each `Out`, in layout order.
    fn decode(
        &mut self,
        kind: ValueKind,
        cells: &[u64; RESULT_CELLS],
        outputs: &[&[u64]],
    ) -> Result<Value, NativeError> {
        let low = cells[0] as u32;
        Ok(match kind {
            ValueKind::Unit => Value::Unit,
            ValueKind::Boolean => Value::Boolean(cells[0] != 0),
            ValueKind::Int => Value::Int(low as i32),
            ValueKind::Hash => Value::Hash(low),
            ValueKind::Unsigned => Value::Unsigned(low),
            ValueKind::Model => Value::Model(ModelHash(low)),
            ValueKind::Float => Value::Float(f32::from_bits(low)),
            ValueKind::Vector => Value::Vector(cells_vector(cells)),
            ValueKind::WorldPosition => {
                let v = cells_vector(cells);
                Value::WorldPosition(WorldPosition {
                    x: v.x,
                    y: v.y,
                    z: v.z,
                })
            }
            ValueKind::Entity => Value::Entity(EntityRef::from_host_token(
                self.entities.token([cells[0], cells[1]])?,
            )),
            ValueKind::PersistentCharacter => {
                let token = self.characters.token([cells[0], cells[1]])?;
                Value::PersistentCharacter(PersistentCharacterId(
                    u32::try_from(token).map_err(|_| NativeError::HandleTableFull)?,
                ))
            }
            // Hit flag in the result cell; z (4 bytes) and the normal
            // (16 bytes) in the scratch.
            ValueKind::Ground => match outputs {
                [z, normal] if z.len() == 1 && normal.len() == 2 => {
                    Value::Ground((cells[0] != 0).then(|| GroundHit {
                        z: f32::from_bits(z[0] as u32),
                        normal: cells_vector(normal),
                    }))
                }
                _ => return Err(NativeError::InvalidResult),
            },
            // Outfit hashes are 32-bit, like the scripts' other hashes.
            ValueKind::Outfit => Value::Outfit(OutfitId(cells[0] as u32)),
            ValueKind::ItemKey => Value::ItemKey(ItemKey(cells[0])),
            ValueKind::ItemKeys => Value::ItemKeys(read_item_keys(cells[0])?),
            ValueKind::Projection => return Err(NativeError::InvalidResult),
        })
    }
}

fn vector_cells(v: Vector3) -> [u64; 2] {
    let lo = u64::from(v.x.to_bits()) | (u64::from(v.y.to_bits()) << 32);
    [lo, u64::from(v.z.to_bits())]
}

fn cells_vector(cells: &[u64]) -> Vector3 {
    Vector3::new(
        f32::from_bits(cells[0] as u32),
        f32::from_bits((cells[0] >> 32) as u32),
        f32::from_bits(cells[1] as u32),
    )
}

impl<I: WrapperInvoker> NativeBackend for ScarlettBackend<I> {
    fn supports(&self, native: Native) -> bool {
        spec(native).is_some()
            && self.verified.contains(&native)
            && (!native.info().mutates || self.mutation == MutationPolicy::Allow)
    }

    fn resolve_hash(&self, hash: u64) -> Option<Native> {
        XBOX_1_0_2_1
            .iter()
            .find_map(|spec| (spec.hash == hash).then_some(spec.native))
    }

    fn invoke(&mut self, native: Native, arguments: &[Value]) -> Result<Value, NativeError> {
        let mut outputs = [Value::Unit; crate::MAX_OUTPUTS];
        let len = native.info().outputs.len().min(outputs.len());
        self.invoke_with_outputs(native, arguments, &mut outputs[..len])
    }

    fn invoke_with_outputs(
        &mut self,
        native: Native,
        arguments: &[Value],
        outputs: &mut [Value],
    ) -> Result<Value, NativeError> {
        if self.trace.is_none() {
            return self.invoke_cells(native, arguments, outputs, &mut None);
        }
        let mut cells = None;
        let outcome = self.invoke_cells(native, arguments, outputs, &mut cells);
        if let Some(trace) = self.trace.as_mut() {
            trace.record(native, arguments, cells.as_ref(), &outcome);
        }
        outcome
    }
}

impl<I: WrapperInvoker> ScarlettBackend<I> {
    /// The call itself. `cells` receives the argument and result cells once
    /// the wrapper has been called.
    fn invoke_cells(
        &mut self,
        native: Native,
        arguments: &[Value],
        outputs: &mut [Value],
        cells: &mut Option<CallCells>,
    ) -> Result<Value, NativeError> {
        let spec = spec(native).ok_or(NativeError::Unavailable(native))?;
        let info = native.info();
        let pointer_outputs = info.result != ValueKind::Ground;
        if pointer_outputs && outputs.len() != info.outputs.len() {
            return Err(NativeError::Unavailable(native));
        }
        if !self.verified.contains(&native) {
            return Err(NativeError::Unavailable(native));
        }
        if native.info().mutates && self.mutation != MutationPolicy::Allow {
            return Err(NativeError::MutationDisabled(native));
        }
        if !self.allow_hazards
            && crate::hazards::hazard(native)
                .is_some_and(|hazard| hazard.kind == crate::hazards::HazardKind::Crash)
        {
            return Err(NativeError::Hazard(native));
        }
        // Fresh zeroed scratch for every call. Its address is exposed to the
        // wrapper, which writes through it before `call` returns.
        let mut scratch = Scratch([0; SCRATCH_CELLS]);
        let address = scratch.0.as_mut_ptr().expose_provenance();
        let mut args = [0_u64; ARG_CELLS];
        let mut staged = [0_u64; SCRATCH_CELLS];
        self.encode(spec, arguments, &mut args, address as u64, &mut staged)?;
        if spec.references().next().is_some() {
            // SAFETY: `scratch` is alive, aligned and not otherwise borrowed;
            // writing through its exposed address puts the by-reference
            // arguments where the wrapper reads them.
            unsafe {
                std::ptr::write_volatile(
                    std::ptr::with_exposed_provenance_mut::<[u64; SCRATCH_CELLS]>(address),
                    staged,
                );
            }
        }
        let mut results = [0_u64; RESULT_CELLS];
        let sent = args;
        let called = self.invoker.call(spec.rva, &mut args, &mut results);
        *cells = Some(CallCells {
            spec: *spec,
            args: sent,
            results,
        });
        called?;
        // SAFETY: `scratch` is alive and aligned; reading through its
        // exposed address observes the wrapper's writes.
        let written: [u64; SCRATCH_CELLS] = unsafe {
            std::ptr::read_volatile(std::ptr::with_exposed_provenance::<[u64; SCRATCH_CELLS]>(
                address,
            ))
        };
        let scratch_outputs: Vec<&[u64]> = spec
            .outputs()
            .map(|(slot, cells)| &written[slot..slot + cells])
            .collect();
        if !pointer_outputs {
            return self.decode(info.result, &results, &scratch_outputs);
        }
        if scratch_outputs.len() != outputs.len() {
            return Err(NativeError::InvalidResult);
        }
        let result = self.decode(info.result, &results, &[])?;
        for ((slot, &kind), cells) in outputs.iter_mut().zip(info.outputs).zip(scratch_outputs) {
            *slot = self.decode_output(kind, cells)?;
        }
        Ok(result)
    }
}

/// The cells of one wrapper call, for the trace.
struct CallCells {
    spec: WrapperSpec,
    args: [u64; ARG_CELLS],
    results: [u64; RESULT_CELLS],
}

/// Opt-in record of native calls, for bug reports.
///
/// Each call that reaches the backend becomes one JSON line: a sequence
/// number, the native's name, hash and wrapper RVA, the arguments, the
/// argument cells the wrapper reads, the result cells it writes, and the
/// outcome:
///
/// ```json
/// {"seq":1,"native":"GET_ENTITY_HEALTH","args":["Entity(EntityRef(1))"],"hash":"0x...","rva":"0x...","arg_cells":["0x...","0x..."],"result_cells":["0x..."],"status":"ok","result":"Int(200)"}
/// ```
///
/// Calls refused before the wrapper runs (wrapper not verified, mutation
/// off, a known crash) have no cells. Calls the [`NativeContext`](crate::NativeContext)
/// rejects (wrong argument types, unsupported native) never reach the
/// backend and are not traced. Every line is flushed at once, so the trace
/// survives a crash; that costs a file write per call, so turn it on only to
/// capture a problem.
pub struct NativeTrace {
    out: Box<dyn std::io::Write + Send>,
    seq: u64,
    max: u64,
}

impl NativeTrace {
    /// Lines written before the trace stops, unless
    /// `PALMHOOK_TRACE_NATIVES_MAX` says otherwise.
    pub const DEFAULT_MAX: u64 = 10_000;

    /// `PALMHOOK_TRACE_NATIVES=<file.jsonl>` turns the trace on, appending
    /// to that file. `PALMHOOK_TRACE_NATIVES_MAX` caps the number of lines.
    /// `None` when the variable is unset or the file cannot be opened.
    pub fn from_env() -> Option<NativeTrace> {
        let path = std::env::var_os("PALMHOOK_TRACE_NATIVES").filter(|p| !p.is_empty())?;
        let max = std::env::var("PALMHOOK_TRACE_NATIVES_MAX")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(Self::DEFAULT_MAX);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        Some(NativeTrace::new(Box::new(file), max))
    }

    /// Trace into any writer, at most `max` calls.
    pub fn new(out: Box<dyn std::io::Write + Send>, max: u64) -> NativeTrace {
        NativeTrace { out, seq: 0, max }
    }

    fn record(
        &mut self,
        native: Native,
        arguments: &[Value],
        cells: Option<&CallCells>,
        outcome: &Result<Value, NativeError>,
    ) {
        if self.seq > self.max {
            return;
        }
        self.seq += 1;
        let line = if self.seq > self.max {
            format!("{{\"truncated\":true,\"max\":{}}}", self.max)
        } else {
            trace_line(self.seq, native, arguments, cells, outcome)
        };
        let _ = writeln!(self.out, "{line}");
        let _ = self.out.flush();
    }
}

pub(crate) fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn hex_cells(cells: &[u64]) -> String {
    let items: Vec<String> = cells.iter().map(|c| format!("\"0x{c:016X}\"")).collect();
    format!("[{}]", items.join(","))
}

fn trace_line(
    seq: u64,
    native: Native,
    arguments: &[Value],
    cells: Option<&CallCells>,
    outcome: &Result<Value, NativeError>,
) -> String {
    let args: Vec<String> = arguments
        .iter()
        .map(|a| json_string(&format!("{a:?}")))
        .collect();
    let mut line = format!(
        "{{\"seq\":{seq},\"native\":{},\"args\":[{}]",
        json_string(native.info().name),
        args.join(",")
    );
    if let Some(spec) = spec(native) {
        line.push_str(&format!(
            ",\"hash\":\"0x{:016X}\",\"rva\":\"0x{:08X}\"",
            spec.hash, spec.rva
        ));
    }
    if let Some(cells) = cells {
        let reads = usize::from(cells.spec.arg_cells).min(ARG_CELLS);
        let writes = usize::from(cells.spec.result_cells).min(RESULT_CELLS);
        line.push_str(&format!(
            ",\"arg_cells\":{},\"result_cells\":{}",
            hex_cells(&cells.args[..reads]),
            hex_cells(&cells.results[..writes])
        ));
    }
    match outcome {
        Ok(value) => line.push_str(&format!(
            ",\"status\":\"ok\",\"result\":{}}}",
            json_string(&format!("{value:?}"))
        )),
        Err(error) => line.push_str(&format!(
            ",\"status\":\"error\",\"error\":{}}}",
            json_string(&error.to_string())
        )),
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NATIVES, xbox_1_0_2_1};

    #[test]
    fn every_spec_matches_the_catalog_and_hash_table() {
        for spec in XBOX_1_0_2_1 {
            let info = spec.native.info();
            assert_eq!(
                xbox_1_0_2_1::hash_of(spec.native),
                Some(spec.hash),
                "{}",
                info.name
            );
            let logical = spec
                .layout
                .iter()
                .filter(|at| matches!(at.1, Arg | Packed | Ref(_)))
                .count();
            assert_eq!(logical, info.arguments.len(), "{}", info.name);
            let wide = |kind: &ValueKind| {
                matches!(
                    kind,
                    ValueKind::Entity
                        | ValueKind::PersistentCharacter
                        | ValueKind::Vector
                        | ValueKind::WorldPosition
                )
            };
            // Every write stays inside the cells the wrapper reads.
            let mut kinds = info.arguments.iter();
            for &At(offset, put) in spec.layout {
                let size = match put {
                    Arg => {
                        if wide(kinds.next().unwrap()) {
                            16
                        } else {
                            8
                        }
                    }
                    Packed => {
                        kinds.next();
                        4
                    }
                    Ref(_) => {
                        kinds.next();
                        8
                    }
                    Int(_) | Out(..) => 8,
                    F32(_) | I32(_) => 4,
                };
                assert!(
                    usize::from(offset) + size <= usize::from(spec.arg_cells) * 8,
                    "{} writes past its {} cells",
                    info.name,
                    spec.arg_cells
                );
            }
            // Outputs fit the scratch without overlapping, and two-cell
            // outputs are 16-byte aligned.
            let mut used = [false; SCRATCH_CELLS];
            for (slot, cells) in spec.outputs().chain(spec.references()) {
                assert!(cells > 0 && slot + cells <= SCRATCH_CELLS, "{}", info.name);
                assert!(
                    cells == 1 || slot % 2 == 0,
                    "{} misaligned output",
                    info.name
                );
                for cell in &mut used[slot..slot + cells] {
                    assert!(!*cell, "{} overlapping outputs", info.name);
                    *cell = true;
                }
            }
            let outputs: Vec<_> = spec.outputs().collect();
            match info.result {
                ValueKind::Ground => assert_eq!(outputs.len(), 2, "{}", info.name),
                _ => {
                    assert_eq!(
                        outputs.len(),
                        info.outputs.len(),
                        "{} outputs differ from the catalog",
                        info.name
                    );
                    assert!(info.outputs.len() <= crate::MAX_OUTPUTS, "{}", info.name);
                    for (&(_, cells), &kind) in outputs.iter().zip(info.outputs) {
                        assert_eq!(cells, kind_cells(kind), "{} output width", info.name);
                    }
                }
            }
            let result_cells = match info.result {
                ValueKind::Unit => 0,
                kind if wide(&kind) => 2,
                _ => 1,
            };
            assert_eq!(result_cells, spec.result_cells, "{}", info.name);
        }
        let mut seen = std::collections::HashSet::new();
        assert!(XBOX_1_0_2_1.iter().all(|spec| seen.insert(spec.native)));
        assert!(NATIVES.len() >= XBOX_1_0_2_1.len());
    }

    #[test]
    fn wrapper_check_needs_status_test_and_embedded_hash() {
        // A synthetic wrapper: a frame setup, the status test, padding and
        // the hash-report branch (`movabs rcx, <hash>`).
        let mut code = vec![0x48, 0x83, 0xEC, 0x28, 0x83, 0x79, 0x10, 0x00];
        code.extend([0x90; 50]);
        code.extend([0x48, 0xB9]);
        code.extend(0x6471F11FF69D8A77_u64.to_le_bytes());
        assert!(wrapper_matches(&code, 0x6471F11FF69D8A77));
        assert!(!wrapper_matches(&code, 0x582C0998B0981713));
        code[5] = 0x78;
        assert!(!wrapper_matches(&code, 0x6471F11FF69D8A77));
    }
}
