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
