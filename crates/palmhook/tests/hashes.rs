use palmhook::{hashes, joaat};

/// Every generated constant is the joaat hash of its name.
#[test]
fn every_named_hash_is_the_joaat_of_its_name() {
    let tables: &[&[(&str, u32)]] = &[
        hashes::ammo_types::ALL,
        hashes::characters::ALL,
        hashes::loadout_items::ALL,
        hashes::loadouts::ALL,
        hashes::relationship_groups::ALL,
        hashes::weapon_presets::ALL,
        hashes::weapon_recipes::ALL,
        hashes::weapon_specs::ALL,
        hashes::weather::ALL,
    ];
    let mut n = 0;
    for table in tables {
        for &(name, hash) in *table {
            assert_eq!(joaat(name), hash, "{name}");
            n += 1;
        }
    }
    assert!(n > 1500, "{n} names");
}

#[test]
fn known_names_resolve() {
    // The scripts' most used loadout, and the hashes the story scripts compare.
    assert_eq!(hashes::loadouts::LOADOUT_DEFAULT, 0xAFEF_2A99);
    assert_eq!(hashes::characters::PLAYER_LUCIA, 0xD058_819F);
    assert_eq!(hashes::weather::THUNDERSTORM, joaat("THUNDERSTORM"));
    assert_eq!(
        hashes::weapon_specs::WEAPONSPEC_PISTOL_POLYMER_DEFAULT,
        0x5875_B5DC
    );
}

/// The give-one-weapon table points at real loadouts.
#[test]
fn weapon_loadouts_are_loadouts() {
    let loadouts: std::collections::HashSet<u32> =
        hashes::loadouts::ALL.iter().map(|e| e.1).collect();
    assert!(hashes::weapon_loadouts::ALL.len() > 100);
    for &(weapon, loadout) in hashes::weapon_loadouts::ALL {
        assert!(loadouts.contains(&loadout), "{weapon}");
    }
    assert_eq!(
        hashes::weapon_loadouts::WEAPONPRESET_PISTOL_POLYMER_STANDARD,
        hashes::loadouts::LO_MISSION_DEFAULT_PISTOL
    );
}

#[test]
fn name_of_finds_a_hash_and_its_category() {
    assert_eq!(
        hashes::name_of(0xAFEF_2A99),
        Some(("loadouts", "LOADOUT_DEFAULT"))
    );
    assert_eq!(
        hashes::name_of(0xD058_819F),
        Some(("characters", "Player_Lucia"))
    );
    assert_eq!(hashes::name_of(0x1234_5678), None);
}
