// Weapons, weather and characters by name, from the SDK's reference hashes.
use palmhook::{EntityRef, NativeContext, NativeError, hashes};

fn arm_player(natives: &mut NativeContext) -> Result<(), NativeError> {
    let ped = natives.player_ped_id()?;
    // One weapon, equipped with infinite ammo: the game's own mission loadout for it.
    natives.give_loadout(ped, hashes::weapon_loadouts::WEAPONPRESET_SHOTGUN_PUMPACTION_STANDARD)?;
    // A whole kit, as the police get.
    natives.give_loadout(ped, hashes::loadouts::LO_POLICE_OFFICER)
}

fn has_pistol(natives: &mut NativeContext) -> Result<bool, NativeError> {
    let ped = natives.player_ped_id()?;
    natives.has_ped_got_weapon(ped, hashes::weapon_specs::WEAPONSPEC_PISTOL_POLYMER_DEFAULT)
}

fn storm(natives: &mut NativeContext) -> Result<(), NativeError> {
    natives.set_weather_type(hashes::weather::THUNDERSTORM)
}

fn vinny_attacks(natives: &mut NativeContext) -> Result<EntityRef, NativeError> {
    let player = natives.player_ped_id()?;
    let (_, vinny) = natives.spawn_character(hashes::characters::VINNY)?;
    if !vinny.is_none() {
        natives.task_combat_ped(vinny, player)?;
    }
    Ok(vinny)
}

/// What a script passed, for a log line.
fn describe(hash: u32) -> String {
    match hashes::name_of(hash) {
        Some((category, name)) => format!("{name} ({category})"),
        None => format!("{hash:#010x}"),
    }
}
