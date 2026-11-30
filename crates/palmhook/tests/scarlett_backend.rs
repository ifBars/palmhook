//! Exercises the ScarlettPort backend against a fake title whose "wrappers"
//! read and write cells the way the disassembled Xbox 1.0.2.1 wrappers do
//! (see docs/natives.md). It checks marshaling only; it proves nothing about
//! the game's behavior.

use std::collections::HashMap;

use palmhook::{
    EntityRef, GroundHit, ModelHash, Native, NativeContext, NativeError, Value, ValueKind, Vector3,
    hazards, joaat,
    scarlett::{
        ARG_CELLS, FieldSource, MutationPolicy, RESULT_CELLS, SCRATCH_CELLS, ScarlettBackend,
        WrapperInvoker, XBOX_1_0_2_1, spec,
    },
};

const JASON_PED: [u64; 2] = [0x0000_7FF0_1234_5000, 0x0000_0002_0000_0007];
const LUCIA_PED: [u64; 2] = [0x0000_7FF0_1234_6000, 0x0000_0002_0000_0009];
const LUCIA_CHARACTER: [u64; 2] = [0x0000_7FF0_2000_0040, 0x0000_0001_0000_0003];

/// Handle, target, speed, timeout and the remaining struct bytes.
type Task = ([u64; 2], [f32; 3], f32, i32, Vec<u8>);

/// What the fake GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD reports.
#[derive(Clone, Copy, Default)]
enum Ground {
    /// Hit: z and the normal's four lanes.
    Hit(f32, [f32; 4]),
    /// Miss: the probe stores 0.0 and a zero normal and returns 0.
    #[default]
    Miss,
    /// Returns 1 without writing, to show the scratch starts zeroed.
    FlagOnly,
}

#[derive(Default)]
struct FakeTitle {
    calls: Vec<(u32, [u64; ARG_CELLS])>,
    positions: HashMap<[u64; 2], [f32; 3]>,
    tasks: Vec<Task>,
    ground: Ground,
    /// Handles DELETE_PED read through its pointer.
    deleted: Vec<[u64; 2]>,
    /// Ids REMOVE_BLIP read through its pointer.
    removed_blips: Vec<i32>,
    /// The script array _GET_ELEMENTS_OF_OUTFIT hands back (a fake header
    /// and elements, 8-byte aligned), or none.
    item_array: Option<Vec<u64>>,
}

fn f32_at(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn i32_at(bytes: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn vector_at(bytes: &[u8], at: usize) -> [f32; 3] {
    [
        f32_at(bytes, at),
        f32_at(bytes, at + 4),
        f32_at(bytes, at + 8),
    ]
}

impl WrapperInvoker for FakeTitle {
    fn call(
        &mut self,
        rva: u32,
        args: &mut [u64; ARG_CELLS],
        results: &mut [u64; RESULT_CELLS],
    ) -> Result<(), NativeError> {
        self.calls.push((rva, *args));
        let bytes: Vec<u8> = args.iter().flat_map(|c| c.to_le_bytes()).collect();
        let handle = [args[0], args[1]];
        let write_vector = |results: &mut [u64; RESULT_CELLS], v: [f32; 3]| {
            // vmovups xmmword [result], xmm0
            results[0] = u64::from(v[0].to_bits()) | (u64::from(v[1].to_bits()) << 32);
            results[1] = u64::from(v[2].to_bits());
        };
        match rva {
            0x04504480 => {
                results[0] = JASON_PED[0];
                results[1] = JASON_PED[1];
            }
            0x03C07510 => results[0] = u64::from(self.positions.contains_key(&handle)),
            0x03C09D00 => {
                assert_eq!(args[2], 0, "GET_ENTITY_COORDS flag cell");
                let v = self.positions.get(&handle).copied().unwrap_or_default();
                write_vector(results, v);
            }
            0x04BD3B00 => {
                // Name hash arrives sign-extended in one cell.
                assert_eq!(args[0], 0xFFFF_FFFF_D058_819F);
                results[0] = LUCIA_CHARACTER[0];
                results[1] = LUCIA_CHARACTER[1];
            }
            0x04BCE040 => {
                if handle == LUCIA_CHARACTER {
                    results[0] = LUCIA_PED[0];
                    results[1] = LUCIA_PED[1];
                }
            }
            0x03C09ED0 => {
                // mov qword [result], 0; vmovss dword [result], xmm0
                results[0] = 0;
                results[0] = u64::from(123.5_f32.to_bits());
            }
            0x0445E0B0 => results[0] = (-5_i32) as i64 as u64, // cdqe
            0x044C5BE0 => {
                self.tasks.push((
                    handle,
                    vector_at(&bytes, 0x10),
                    f32_at(&bytes, 0x20),
                    i32_at(&bytes, 0x24),
                    bytes[0x28..0x60].to_vec(),
                ));
            }
            0x03C136D0 => {
                self.positions.insert(handle, vector_at(&bytes, 0x10));
            }
            // Mod-menu setters: recorded in `calls` and checked by the test.
            0x03C13BE0 | 0x04509330 | 0x03C04930 | 0x044C4990 | 0x04A92E20 => {}
            // Third batch: EXPLODE_VEHICLE, START_ENTITY_FIRE, STOP_ENTITY_FIRE,
            // SET_ENTITY_COMPLETELY_DISABLE_COLLISION, ADD_TO_CLOCK_TIME,
            // SET_VEHICLE_INDIVIDUAL_DOORS_LOCKED.
            0x04A81600 | 0x03C16D70 | 0x03C17470 | 0x03C13540 | 0x03CCD6D0 | 0x04A93910 => {}
            // GET_BEST_PED_WEAPON: a weapon hash, sign-extended.
            0x04A821A0 => results[0] = 0x1B06_D571,
            // IS_WEAPON_A_GUN
            0x04A8AE30 => results[0] = 1,
            0x044BE440 => write_vector(results, [-120.0, 845.5, 30.0]),
            // GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD: `vmovss dword [z], xmm0`,
            // `vmovaps xmmword [normal], xmm0`, then `movzx`ed hit flag.
            0x03E85910 => {
                let (z_at, normal_at) = (args[2] as usize, args[3] as usize);
                assert_eq!(normal_at % 16, 0, "vmovaps needs a 16-byte-aligned normal");
                let z = std::ptr::with_exposed_provenance_mut::<u32>(z_at);
                let normal = std::ptr::with_exposed_provenance_mut::<[u32; 4]>(normal_at);
                let (hit, z_value, normal_value) = match self.ground {
                    Ground::Hit(z, n) => (1, Some(z), Some(n)),
                    Ground::Miss => (0, Some(0.0), Some([0.0; 4])),
                    Ground::FlagOnly => (1, None, None),
                };
                // SAFETY: the backend put the addresses of its live scratch
                // cells in these argument cells for the length of this call.
                unsafe {
                    if let Some(v) = z_value {
                        z.write(v.to_bits());
                    }
                    if let Some(n) = normal_value {
                        normal.write(n.map(f32::to_bits));
                    }
                }
                results[0] = hit;
            }
            // _GET_ELEMENTS_OF_OUTFIT(collection, &out, 1): stores the array
            // pointer at out+0 and bumps a count at out+8.
            0x03E85370 => {
                assert_eq!(args[2], 1, "flags: keep every item");
                let out = std::ptr::with_exposed_provenance_mut::<[u64; 3]>(args[1] as usize);
                let array = self
                    .item_array
                    .as_mut()
                    .map_or(0, |a| a.as_mut_ptr().expose_provenance() as u64);
                // SAFETY: the backend put the address of three live scratch
                // cells here for the length of this call.
                unsafe { out.write([array, 1, 0]) };
                results[0] = u64::from(array != 0);
            }
            // _INSERT_OUTFIT_COLLECTION_ITEM and _FORCE_APPLY_OUTFIT_FROM_
            // COLLECTION_TO_PED: recorded in `calls`.
            0x03E82810 | 0x03E84630 => results[0] = 1,
            // DELETE_PED(&ped): reads the 16-byte handle, then clears it.
            0x04BC9280 => {
                let ped = std::ptr::with_exposed_provenance_mut::<[u64; 2]>(args[0] as usize);
                // SAFETY: the backend put the address of its live scratch
                // copy of the handle here for the length of this call.
                unsafe {
                    self.deleted.push(ped.read());
                    ped.write([0, 0]);
                }
            }
            // REMOVE_BLIP(&blip): reads the 4-byte id, then clears it.
            0x044C2080 => {
                let blip = std::ptr::with_exposed_provenance_mut::<i32>(args[0] as usize);
                // SAFETY: as above, a live scratch cell.
                unsafe {
                    self.removed_blips.push(blip.read());
                    blip.write(0);
                }
            }
            // GET_MODEL_DIMENSIONS(model, &min, &max)
            0x03E867B0 => {
                assert_eq!(args[0] as u32, joaat("adder"));
                let min = std::ptr::with_exposed_provenance_mut::<[u32; 4]>(args[1] as usize);
                let max = std::ptr::with_exposed_provenance_mut::<[u32; 4]>(args[2] as usize);
                // SAFETY: two-cell scratch outputs, 16-byte aligned.
                unsafe {
                    min.write([-1.0_f32, -2.5, -0.5, 0.0].map(f32::to_bits));
                    max.write([1.0_f32, 2.5, 1.25, 0.0].map(f32::to_bits));
                }
            }
            // GET_VEHICLE_TRAILER_VEHICLE(vehicle, &trailer): Lucia's handle
            // stands in for a trailer.
            0x04A87240 => {
                let trailer = std::ptr::with_exposed_provenance_mut::<[u64; 2]>(args[2] as usize);
                // SAFETY: a two-cell scratch output.
                unsafe { trailer.write(LUCIA_PED) };
                results[0] = 1;
            }
            // GET_CURR_WEATHER_STATE(&from, &to, &progress)
            0x03E889D0 => {
                let cell =
                    |i: usize| std::ptr::with_exposed_provenance_mut::<u32>(args[i] as usize);
                // SAFETY: one-cell scratch outputs.
                unsafe {
                    cell(0).write(joaat("sunny"));
                    cell(1).write(joaat("rain"));
                    cell(2).write(0.25_f32.to_bits());
                }
            }
            // GET_CURRENT_PED_WEAPON(ped, &weapon, 0, 0): a 4-byte store, then
            // the found flag.
            0x04A82950 => {
                assert_eq!((args[3], args[4]), (0, 0));
                let weapon = std::ptr::with_exposed_provenance_mut::<u32>(args[2] as usize);
                // SAFETY: a one-cell scratch output.
                unsafe { weapon.write(joaat("WEAPON_PISTOL")) };
                results[0] = 1;
            }
            // GET_MAX_AMMO(ped, &ammo, weapon): nothing found, nothing stored.
            0x04A842E0 => results[0] = 0,
            // GET_ENTITY_PLAYER_IS_FREE_AIMING_AT(player, &entity): the player
            // index is one byte; the handle is written as four dwords.
            0x044FF1E0 => {
                assert_eq!(args[0] as u8, 0);
                let target = std::ptr::with_exposed_provenance_mut::<[u64; 2]>(args[1] as usize);
                // SAFETY: a two-cell scratch output.
                unsafe { target.write(LUCIA_PED) };
                results[0] = 1;
            }
            // GET_CLOSEST_VEHICLE: reached only with hazards allowed.
            0x04A824C0 => {
                results[0] = LUCIA_PED[0];
                results[1] = LUCIA_PED[1];
            }
            // IS_PED_BEING_ARRESTED: the real wrapper always writes 0.
            0x044C0500 => results[0] = 0,
            // TASK_VEHICLE_DRIVE_TO_DESTINATION, _STRAIGHT_TO_POINT: no result.
            0x044C9250 | 0x044C9390 => {}
            other => panic!("unexpected wrapper {other:#x}"),
        }
        Ok(())
    }
}

fn backend(mutation: MutationPolicy) -> ScarlettBackend<FakeTitle> {
    let verified = XBOX_1_0_2_1.iter().map(|spec| spec.native).collect();
    let mut title = FakeTitle::default();
    title.positions.insert(JASON_PED, [10.0, -20.5, 3.25]);
    title.positions.insert(LUCIA_PED, [11.0, -19.0, 3.0]);
    ScarlettBackend::new(title, verified, mutation)
}

#[test]
fn handles_round_trip_as_opaque_tokens() {
    let mut backend = backend(MutationPolicy::Deny);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();
    assert!(!jason.is_none());
    assert_eq!(
        natives.player_ped_id().unwrap(),
        jason,
        "same handle, same token"
    );
    assert!(natives.does_entity_exist(jason).unwrap());
    let p = natives.get_entity_coords(jason).unwrap();
    assert_eq!((p.x, p.y, p.z), (10.0, -20.5, 3.25));

    let lucia_character = natives.get_perschar_from_name_hash(0xD058_819F).unwrap();
    let lucia = natives.get_perschar_ped_index(lucia_character).unwrap();
    assert_ne!(lucia, jason);
    assert_eq!(natives.get_entity_coords(lucia).unwrap().x, 11.0);
    assert_eq!(natives.get_entity_heading(lucia).unwrap(), 123.5);
    assert_eq!(
        natives.get_hash_of_this_script_name().unwrap(),
        (-5_i32) as u32
    );

    // The handles the fake title saw are the full two-cell values.
    let calls = &backend.invoker().calls;
    let coords: Vec<_> = calls.iter().filter(|c| c.0 == 0x03C09D00).collect();
    assert_eq!([coords[0].1[0], coords[0].1[1]], JASON_PED);
    assert_eq!([coords[1].1[0], coords[1].1[1]], LUCIA_PED);
}

#[test]
fn null_and_stale_references_are_explicit() {
    let mut backend = backend(MutationPolicy::Deny);
    let mut natives = NativeContext::new(&mut backend);
    // A character with no ped resolves to the null entity, which exists nowhere.
    let other = natives.get_perschar_from_name_hash(0xD058_819F).unwrap();
    let _ = other;
    assert!(!natives.does_entity_exist(EntityRef::NONE).unwrap());

    let jason = natives.player_ped_id().unwrap();
    backend.world_reset();
    let mut natives = NativeContext::new(&mut backend);
    assert_eq!(
        natives.get_entity_coords(jason),
        Err(NativeError::StaleEntity)
    );
    assert_eq!(
        natives.get_entity_coords(EntityRef::from_host_token(999)),
        Err(NativeError::StaleEntity)
    );
    // A fresh lookup issues a new token that never aliases the stale one.
    assert_ne!(natives.player_ped_id().unwrap(), jason);
}

#[test]
fn mutation_is_refused_until_enabled() {
    let mut backend = backend(MutationPolicy::Deny);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();
    assert!(!natives.supports(Native::TaskGoStraightToCoord));
    assert_eq!(
        natives.task_go_straight_to_coord(jason, Vector3::new(1.0, 2.0, 3.0), 2.0, 500),
        Err(NativeError::Unavailable(Native::TaskGoStraightToCoord))
    );
    assert!(backend.invoker().tasks.is_empty());
}

#[test]
fn puppet_commands_use_the_scripts_layouts() {
    let mut backend = backend(MutationPolicy::Allow);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();
    natives
        .task_go_straight_to_coord(jason, Vector3::new(1.0, 2.0, 3.0), 2.0, 500)
        .unwrap();
    natives
        .set_entity_coords_no_offset(jason, Vector3::new(7.0, 8.0, 9.0))
        .unwrap();
    assert_eq!(natives.get_entity_coords(jason).unwrap().y, 8.0);

    let (handle, target, speed, timeout, tail) = backend.invoker().tasks[0].clone();
    assert_eq!(handle, JASON_PED);
    assert_eq!((target, speed, timeout), ([1.0, 2.0, 3.0], 2.0, 500));
    assert_eq!(i32_at(&tail, 0), 0); // +0x28
    assert_eq!(f32_at(&tail, 4), 0.25); // +0x2C radius
    assert_eq!(f32_at(&tail, 8), 40000.0); // +0x30 no heading
    assert!(tail[12..].iter().all(|&b| b == 0)); // zeros and zero vector

    let set = backend
        .invoker()
        .calls
        .iter()
        .find(|c| c.0 == 0x03C136D0)
        .unwrap()
        .1;
    assert_eq!(&set[4..7], &[0, 0, 1]);
    assert_eq!(set[7] as u32, (-1.0_f32).to_bits());
}

#[test]
fn unverified_wrappers_are_unavailable() {
    let mut title_backend = ScarlettBackend::new(
        FakeTitle::default(),
        vec![Native::PlayerPedId],
        MutationPolicy::Allow,
    );
    let mut natives = NativeContext::new(&mut title_backend);
    assert!(natives.supports(Native::PlayerPedId));
    assert!(!natives.supports(Native::GetEntityCoords));
    let jason = natives.player_ped_id().unwrap();
    assert_eq!(
        natives.get_entity_coords(jason),
        Err(NativeError::Unavailable(Native::GetEntityCoords))
    );
    assert!(
        spec(Native::GetPerscharOutfit).is_some(),
        "outfit layout profiled: name hash in, outfit hash out"
    );
}

#[test]
fn mod_menu_commands_use_the_scripts_layouts() {
    let mut backend = backend(MutationPolicy::Allow);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();
    let lucia_character = natives.get_perschar_from_name_hash(0xD058_819F).unwrap();
    let lucia = natives.get_perschar_ped_index(lucia_character).unwrap();

    natives.set_entity_health(jason, 200).unwrap();
    natives
        .start_player_teleport(0, Vector3::new(1.0, 2.0, 3.0), 90.0)
        .unwrap();
    let waypoint = natives.get_waypoint_coords().unwrap();
    assert_eq!((waypoint.x, waypoint.y, waypoint.z), (-120.0, 845.5, 30.0));
    natives
        .add_explosion(Vector3::new(4.0, 5.0, 6.0), 2, 7.5)
        .unwrap();
    natives.task_combat_ped(lucia, jason).unwrap();
    natives
        .set_vehicle_door_open(jason, 3, false, true)
        .unwrap();

    let calls = &backend.invoker().calls;
    let call = |rva: u32| calls.iter().find(|c| c.0 == rva).unwrap().1;
    let cell_f32 = |cell: u64| f32::from_bits(cell as u32);

    // SET_ENTITY_HEALTH(entity, health, null source, 1, 1)
    let health = call(0x03C13BE0);
    assert_eq!([health[0], health[1]], JASON_PED);
    assert_eq!(&health[2..7], &[200, 0, 0, 1, 1]);

    // START_PLAYER_TELEPORT(player, position at +0x08, heading at +0x18, flags)
    let teleport = call(0x04509330);
    assert_eq!(teleport[0], 0);
    assert_eq!(
        (cell_f32(teleport[1]), cell_f32(teleport[1] >> 32)),
        (1.0, 2.0)
    );
    assert_eq!(cell_f32(teleport[2]), 3.0);
    assert_eq!(cell_f32(teleport[3]), 90.0);
    assert_eq!(&teleport[4..10], &[1, 1, 1, 0, 0, 1]);

    // ADD_EXPLOSION(position, type, radius, 1, 0, 1.0)
    let explosion = call(0x03C04930);
    assert_eq!(cell_f32(explosion[1]), 6.0);
    assert_eq!(explosion[2], 2);
    assert_eq!(cell_f32(explosion[3]), 7.5);
    assert_eq!(&explosion[4..6], &[1, 0]);
    assert_eq!(cell_f32(explosion[6]), 1.0);

    // TASK_COMBAT_PED(ped, target, 0, 0, -1, 0)
    let combat = call(0x044C4990);
    assert_eq!([combat[0], combat[1]], LUCIA_PED);
    assert_eq!([combat[2], combat[3]], JASON_PED);
    assert_eq!(&combat[4..8], &[0, 0, u64::MAX, 0]);

    // SET_VEHICLE_DOOR_OPEN(vehicle, door, loose, instantly)
    assert_eq!(&call(0x04A92E20)[2..5], &[3, 0, 1]);
}

#[test]
fn third_batch_commands_use_the_scripts_layouts() {
    let mut backend = backend(MutationPolicy::Allow);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();

    natives.explode_vehicle(jason).unwrap();
    natives.start_entity_fire(jason, 100.0).unwrap();
    natives.stop_entity_fire(jason).unwrap();
    natives
        .set_entity_completely_disable_collision(jason, true)
        .unwrap();
    natives.add_to_clock_time(1, 15, 0).unwrap();
    natives
        .set_vehicle_individual_doors_locked(jason, 5, 2)
        .unwrap();
    assert_eq!(natives.get_best_ped_weapon(jason).unwrap(), 0x1B06_D571);
    assert!(natives.is_weapon_a_gun(0x1B06_D571).unwrap());

    let calls = &backend.invoker().calls;
    let call = |rva: u32| calls.iter().find(|c| c.0 == rva).unwrap().1;

    // EXPLODE_VEHICLE(vehicle, 1, 0, no culprit)
    let explode = call(0x04A81600);
    assert_eq!([explode[0], explode[1]], JASON_PED);
    assert_eq!(&explode[2..6], &[1, 0, 0, 0]);
    // START_ENTITY_FIRE(entity, size, -1, 0)
    let fire = call(0x03C16D70);
    assert_eq!(f32::from_bits(fire[2] as u32), 100.0);
    assert_eq!(&fire[3..5], &[u64::MAX, 0]);
    // STOP_ENTITY_FIRE(entity, 0, 1)
    assert_eq!(&call(0x03C17470)[2..4], &[0, 1]);
    // SET_ENTITY_COMPLETELY_DISABLE_COLLISION(entity, disabled, 0)
    assert_eq!(&call(0x03C13540)[2..4], &[1, 0]);
    // ADD_TO_CLOCK_TIME(hours, minutes, seconds): one cell each
    assert_eq!(&call(0x03CCD6D0)[0..3], &[1, 15, 0]);
    // SET_VEHICLE_INDIVIDUAL_DOORS_LOCKED(vehicle, door, state)
    assert_eq!(&call(0x04A93910)[2..4], &[5, 2]);
    // GET_BEST_PED_WEAPON(ped, 0, 1)
    assert_eq!(&call(0x04A821A0)[2..4], &[0, 1]);
    // IS_WEAPON_A_GUN(hash): the hash arrives sign-extended in one cell
    assert_eq!(call(0x04A8AE30)[0], 0x1B06_D571);
}

#[test]
fn mod_menu_setters_are_refused_until_mutation_is_enabled() {
    let mut backend = backend(MutationPolicy::Deny);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();
    assert_eq!(
        natives.set_entity_invincible(jason, true),
        Err(NativeError::Unavailable(Native::SetEntityInvincible))
    );
    // Reads stay available.
    assert!(natives.supports(Native::GetWaypointCoords));
    assert!(!natives.supports(Native::AddExplosion));
}

#[test]
fn joaat_matches_known_hashes() {
    assert_eq!(joaat("adder"), 0xB779_A091);
    assert_eq!(joaat("WEAPON_PISTOL"), 0x1B06_D571);
    assert_eq!(joaat(""), 0);
    // The story scripts compare the player character against this hash.
    assert_eq!(joaat("player_lucia"), 0xD058_819F);
}

#[test]
fn ground_probe_writes_through_scratch_pointers() {
    let mut backend = backend(MutationPolicy::Deny);
    backend.invoker().ground = Ground::Hit(31.25, [0.0, 0.6, 0.8, 7.0]);
    let mut natives = NativeContext::new(&mut backend);
    let at = Vector3::new(-120.0, 845.5, 1000.0);
    assert_eq!(
        natives.get_ground_z_and_normal(at).unwrap(),
        Some(GroundHit {
            z: 31.25,
            normal: Vector3::new(0.0, 0.6, 0.8),
        })
    );
    assert_eq!(natives.get_ground_z(at).unwrap(), Some(31.25));

    let calls = &backend.invoker().calls;
    let args = calls.iter().find(|c| c.0 == 0x03E85910).unwrap().1;
    // The query point fills two cells, as for every vector argument.
    assert_eq!(f32::from_bits(args[0] as u32), -120.0);
    assert_eq!(f32::from_bits((args[0] >> 32) as u32), 845.5);
    assert_eq!(f32::from_bits(args[1] as u32), 1000.0);
    // z at scratch cell 0, the normal at cells 2..4: 16 bytes apart.
    assert_ne!(args[2], 0);
    assert_eq!(args[2] % 16, 0);
    assert_eq!(args[3], args[2] + 16);
    assert!(args[4..].iter().all(|&cell| cell == 0));

    // A miss is None, even though the probe stored zeros.
    backend.invoker().ground = Ground::Miss;
    let mut natives = NativeContext::new(&mut backend);
    assert_eq!(natives.get_ground_z(at).unwrap(), None);

    // Every call starts from zeroed scratch: nothing from the hit leaks.
    backend.invoker().ground = Ground::FlagOnly;
    let mut natives = NativeContext::new(&mut backend);
    assert_eq!(
        natives.get_ground_z_and_normal(at).unwrap(),
        Some(GroundHit {
            z: 0.0,
            normal: Vector3::default(),
        })
    );

    // Non-finite points never reach the wrapper.
    let before = backend.invoker().calls.len();
    let mut natives = NativeContext::new(&mut backend);
    assert_eq!(
        natives.get_ground_z(Vector3::new(f32::NAN, 0.0, 0.0)),
        Err(NativeError::InvalidArgument { index: 0 })
    );
    assert_eq!(backend.invoker().calls.len(), before);
}

#[test]
fn pointer_outputs_are_described_and_bounded() {
    let ground = spec(Native::GetGroundZAndNormalFor3dCoord).unwrap();
    assert_eq!((ground.arg_cells, ground.result_cells), (4, 1));
    assert_eq!(ground.outputs().collect::<Vec<_>>(), [(0, 1), (2, 2)]);
    let outputs: Vec<_> = ground
        .fields()
        .into_iter()
        .filter(|f| matches!(f.source, FieldSource::Output { .. }))
        .map(|f| (f.offset, f.size, f.source))
        .collect();
    assert_eq!(
        outputs,
        [
            (0x10, 8, FieldSource::Output { slot: 0, cells: 1 }),
            (0x18, 8, FieldSource::Output { slot: 2, cells: 2 }),
        ]
    );
    for spec in XBOX_1_0_2_1 {
        for (slot, cells) in spec.outputs() {
            assert!(slot + cells <= SCRATCH_CELLS, "{:?}", spec.native);
        }
    }
}

#[test]
fn by_reference_arguments_point_at_a_scratch_copy() {
    let mut backend = backend(MutationPolicy::Allow);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();
    natives.delete_ped(jason).unwrap();
    natives.remove_blip(-42).unwrap();
    let title = backend.invoker();
    assert_eq!(title.deleted, [JASON_PED]);
    assert_eq!(title.removed_blips, [-42]);
    // The cell holds an aligned scratch address, never the handle itself.
    let args = title.calls.iter().find(|c| c.0 == 0x04BC9280).unwrap().1;
    assert_ne!(args[0], JASON_PED[0]);
    assert_eq!(args[0] % 16, 0);
    assert!(args[1..].iter().all(|&cell| cell == 0));

    let delete = spec(Native::DeletePed).unwrap();
    assert_eq!(delete.references().collect::<Vec<_>>(), [(0, 2)]);
    assert_eq!(
        delete.fields()[0].source,
        FieldSource::Reference {
            index: 0,
            kind: ValueKind::Entity,
            slot: 0,
            cells: 2
        }
    );
    // Deleting changes the game, so it needs mutation like any setter.
    let mut backend = self::backend(MutationPolicy::Deny);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();
    assert_eq!(
        natives.delete_ped(jason),
        Err(NativeError::Unavailable(Native::DeletePed))
    );
}

#[test]
fn pointer_outputs_follow_the_catalog() {
    let mut backend = backend(MutationPolicy::Deny);
    let mut natives = NativeContext::new(&mut backend);
    let (min, max) = natives
        .get_model_dimensions(ModelHash(joaat("adder")))
        .unwrap();
    assert_eq!(min, Vector3::new(-1.0, -2.5, -0.5));
    assert_eq!(max, Vector3::new(1.0, 2.5, 1.25));
    // A plain invoke still makes the call and returns the result alone.
    assert_eq!(
        natives
            .invoke(Native::GetModelDimensions, &[Value::Hash(joaat("adder"))])
            .unwrap(),
        Value::Unit
    );

    // Handles written through a pointer become tokens like returned ones.
    let jason = natives.player_ped_id().unwrap();
    let trailer = natives.get_vehicle_trailer_vehicle(jason).unwrap().unwrap();
    assert_ne!(trailer, jason);
    assert!(natives.does_entity_exist(trailer).unwrap());

    assert_eq!(
        natives.get_curr_weather_state().unwrap(),
        (joaat("sunny"), joaat("rain"), 0.25)
    );
    let all = natives
        .invoke_with_outputs(Native::GetCurrWeatherState, &[])
        .unwrap();
    assert_eq!(all.result, Value::Unit);
    assert_eq!(all.outputs().len(), 3);
    assert_eq!(all.output(3), Value::Unit);
}

#[test]
fn hand_reviewed_pointer_outputs_decode() {
    let mut backend = backend(MutationPolicy::Deny);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();
    assert_eq!(
        natives.get_current_ped_weapon(jason).unwrap(),
        Some(joaat("WEAPON_PISTOL"))
    );
    // No answer: the flag is false and the zeroed scratch is ignored.
    assert_eq!(
        natives.get_max_ammo(jason, joaat("WEAPON_PISTOL")).unwrap(),
        None
    );
    let target = natives
        .get_entity_player_is_free_aiming_at(0)
        .unwrap()
        .unwrap();
    assert!(natives.does_entity_exist(target).unwrap());
    assert_ne!(target, jason);
}

#[test]
fn natives_that_crashed_the_game_are_refused_unless_allowed() {
    let centre = Vector3::new(1.0, 2.0, 3.0);
    let mut refusing = backend(MutationPolicy::Deny);
    let mut natives = NativeContext::new(&mut refusing);
    assert!(natives.supports(Native::GetClosestVehicle));
    let refused = natives.get_closest_vehicle(centre, 45.0, ModelHash(0), 70);
    assert_eq!(refused, Err(NativeError::Hazard(Native::GetClosestVehicle)));
    let message = refused.unwrap_err().to_string();
    assert!(
        message.starts_with("GET_CLOSEST_VEHICLE crashed the game"),
        "{message}"
    );
    assert!(message.contains("PALMHOOK_ALLOW_HAZARDS=1"), "{message}");
    // A native that only misbehaves still runs.
    let jason = natives.player_ped_id().unwrap();
    assert_eq!(
        natives.invoke(Native::IsPedBeingArrested, &[Value::Entity(jason)]),
        Ok(Value::Boolean(false))
    );
    assert!(refusing.invoker().calls.iter().all(|c| c.0 != 0x04A824C0));

    let mut allowed = self::backend(MutationPolicy::Deny).with_hazards_allowed(true);
    let mut natives = NativeContext::new(&mut allowed);
    let found = natives
        .get_closest_vehicle(centre, 45.0, ModelHash(0), 70)
        .unwrap();
    assert!(!found.is_none());
    assert_eq!(
        hazards::hazard(Native::GetClosestVehicle).map(|h| h.kind),
        Some(hazards::HazardKind::Crash)
    );
}

#[test]
fn drive_tasks_send_the_destination_as_one_vector() {
    let mut backend = backend(MutationPolicy::Allow);
    let mut natives = NativeContext::new(&mut backend);
    let jason = natives.player_ped_id().unwrap();
    let to = Value::Vector(Vector3::new(100.0, -200.0, 30.0));
    natives
        .invoke(
            Native::TaskVehicleDriveToDestination,
            &[
                Value::Entity(jason),
                Value::Entity(jason),
                to,
                Value::Float(20.0),
                Value::Int(0x0010_0014),
                Value::Int(6),
                Value::Float(5.0),
                Value::Float(2.0),
                Value::Boolean(false),
                Value::Boolean(true),
            ],
        )
        .unwrap();
    natives
        .invoke(
            Native::TaskVehicleDriveStraightToPoint,
            &[
                Value::Entity(jason),
                Value::Entity(jason),
                to,
                Value::Float(15.0),
                Value::Float(4.0),
                Value::Int(3),
                Value::Boolean(true),
            ],
        )
        .unwrap();
    let mut call = |rva| {
        let args = backend
            .invoker()
            .calls
            .iter()
            .find(|c| c.0 == rva)
            .unwrap()
            .1;
        args.iter()
            .flat_map(|c| c.to_le_bytes())
            .collect::<Vec<u8>>()
    };
    // The wrappers load a 16-byte vector at +0x20 and the speed at +0x30.
    let drive = call(0x044C9250);
    assert_eq!(vector_at(&drive, 0x20), [100.0, -200.0, 30.0]);
    assert_eq!(f32_at(&drive, 0x30), 20.0);
    assert_eq!(i32_at(&drive, 0x38), 0x0010_0014);
    assert_eq!(i32_at(&drive, 0x40), 6);
    assert_eq!((f32_at(&drive, 0x48), f32_at(&drive, 0x50)), (5.0, 2.0));
    assert_eq!((i32_at(&drive, 0x58), i32_at(&drive, 0x60)), (0, 1));
    let straight = call(0x044C9390);
    assert_eq!(vector_at(&straight, 0x20), [100.0, -200.0, 30.0]);
    assert_eq!(
        (f32_at(&straight, 0x30), f32_at(&straight, 0x38)),
        (15.0, 4.0)
    );
    assert_eq!((i32_at(&straight, 0x40), i32_at(&straight, 0x48)), (3, 1));
}

/// A fake script array: header (count at +0x08, stride at +0x10, flags at
/// +0x14) and elements from +0x28.
fn script_array(keys: &[u64], stride: u32, plain: bool) -> Vec<u64> {
    let cells = stride as usize / 8;
    let mut array = vec![0_u64; 5 + keys.len() * cells];
    array[1] = keys.len() as u64;
    array[2] = u64::from(stride) | (u64::from(plain) << 32);
    for (i, key) in keys.iter().enumerate() {
        array[5 + i * cells] = *key;
    }
    array
}

#[test]
fn outfit_item_keys_fill_whole_cells_and_come_back_from_the_script_array() {
    use palmhook::ItemKey;
    let mut backend = backend(MutationPolicy::Allow);
    let shirt = ItemKey::new(0x3A52_A2C8, joaat("base"));
    let boots = ItemKey::new(0xC3A0_87DC, 0x7746_59A2);
    backend.invoker().item_array = Some(script_array(&[shirt.0, boots.0], 8, true));
    let mut natives = NativeContext::new(&mut backend);
    let call = natives
        .invoke_with_outputs(Native::GetElementsOfOutfit, &[Value::Int(7)])
        .unwrap();
    assert_eq!(call.result, Value::Boolean(true));
    let Value::ItemKeys(list) = call.output(0) else {
        panic!("{call:?}")
    };
    assert_eq!(list.as_slice(), &[shirt, boots]);
    assert!(!list.truncated());

    // A 16-byte stride (no plain flag) reads the key at the start of each.
    backend.invoker().item_array = Some(script_array(&[boots.0, shirt.0], 16, false));
    let mut natives = NativeContext::new(&mut backend);
    let call = natives
        .invoke_with_outputs(Native::GetElementsOfOutfit, &[Value::Int(7)])
        .unwrap();
    assert_eq!(call.output(0), {
        let mut l = palmhook::ItemKeyList::new();
        l.push(boots);
        l.push(shirt);
        Value::ItemKeys(l)
    });

    // No array: false and an empty list.
    backend.invoker().item_array = None;
    let mut natives = NativeContext::new(&mut backend);
    let call = natives
        .invoke_with_outputs(Native::GetElementsOfOutfit, &[Value::Int(7)])
        .unwrap();
    assert_eq!(call.result, Value::Boolean(false));
    assert_eq!(
        call.output(0),
        Value::ItemKeys(palmhook::ItemKeyList::new())
    );

    // Insert and apply put the key in one full cell; the ped takes 16 bytes.
    let mut natives = NativeContext::new(&mut backend);
    let ped = natives.player_ped_id().unwrap();
    natives
        .invoke(
            Native::InsertOutfitCollectionItem,
            &[Value::Int(7), Value::ItemKey(shirt)],
        )
        .unwrap();
    natives
        .invoke(
            Native::ForceApplyOutfitFromCollectionToPed,
            &[
                Value::Int(7),
                Value::ItemKey(ItemKey(0)),
                Value::Entity(ped),
                Value::Int(0x80),
            ],
        )
        .unwrap();
    let calls = &backend.invoker().calls;
    let insert = calls.iter().find(|c| c.0 == 0x03E82810).unwrap().1;
    assert_eq!((insert[0], insert[1]), (7, shirt.0));
    let apply = calls.iter().find(|c| c.0 == 0x03E84630).unwrap().1;
    assert_eq!(apply[0], 7);
    assert_eq!(apply[1], 0);
    assert_eq!([apply[2], apply[3]], JASON_PED);
    assert_eq!(apply[4], 0x80);
}
