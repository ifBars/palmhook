# Reference data

Natives often take hashes. For example, a weapon, weather type, character or loadout is passed as the joaat hash of its name. The SDK ships the names it has found, so a mod can write `hashes::weather::THUNDERSTORM` instead of a bare number. Browse and search them on the site's Game data page, which shows each entry's hash, the Rust code that gives, spawns or sets it, and how loadouts and weapons relate. The [hash reference](hash-reference.md) lists them all on one page.

| Module | What it holds | Named | Use it with |
| --- | --- | --- | --- |
| `hashes::loadouts` | The game's weapon collections, with what each gives | 523 | `give_loadout` |
| `hashes::weapon_loadouts` | One loadout per weapon, to give that weapon alone | 127 | `give_loadout` |
| `hashes::weapon_specs` | What the weapon natives take | 57 | `has_ped_got_weapon`, `set_current_ped_weapon`, `is_weapon_valid` |
| `hashes::weapon_presets` | Weapons with their standard parts | 228 | Reading loadout contents |
| `hashes::weapon_recipes` | Weapon variants with attachments and finishes | 158 | Reading loadout contents |
| `hashes::loadout_items` | Pieces loadouts include by name | 191 | Reading loadout contents |
| `hashes::ammo_types` | Ammunition types | 13 | `SET_PED_AMMO_BY_TYPE`, `GET_PED_AMMO_BY_TYPE` |
| `hashes::weather` | Weather types, base and seasonal | 168 | `set_weather_type` |
| `hashes::relationship_groups` | Relationship groups | 40 | `set_ped_relationship_group_hash`, `set_relationship_between_groups` |
| `hashes::characters` | Story characters by name | 318 | `spawn_character`, `get_perschar_from_name_hash` |

Each module has a constant per name and an `ALL` table of `(name, hash)` pairs, the ones the story scripts use most first. `hashes::name_of(hash)` goes the other way: it returns the category and name of any hash above, which helps when logging what a script passed.

## Giving weapons

This build has no named `GIVE_WEAPON_TO_PED`. The game arms peds with loadouts instead, and so can a mod:

```rust
use palmhook::hashes;

let ped = natives.player_ped_id()?;
// One weapon, equipped with infinite ammo: the game's own mission loadout for it.
natives.give_loadout(ped, hashes::weapon_loadouts::WEAPONPRESET_SHOTGUN_PUMPACTION_STANDARD)?;
// A whole kit, as the police get.
natives.give_loadout(ped, hashes::loadouts::LO_POLICE_OFFICER)?;
```

A loadout can give several weapons, include other loadouts, or pick one item at random. The [hash reference](hash-reference.md#loadouts) shows each loadout's contents: `*` marks a weapon it equips, `∞` infinite ammo. Loadouts named `LO_MISSION_DEFAULT_*_NO_EQUIP` give a weapon without switching to it, so giving all of them arms the player with every standard firearm. The mod menu's **Give all weapons** does exactly that.

To check for or select a weapon, use its weapon spec: `natives.has_ped_got_weapon(ped, hashes::weapon_specs::WEAPONSPEC_PISTOL_POLYMER_DEFAULT)`.

## Spawning story characters

```rust
let player = natives.player_ped_id()?;
let (_, vinny) = natives.spawn_character(hashes::characters::VINNY)?;
if !vinny.is_none() {
    natives.task_combat_ped(vinny, player)?;
}
```

`spawn_character` follows the story scripts: it looks the character up, creates it with `_CREATE_PERSISTENT_CHARACTER` if the game has not yet, then force-spawns it. It returns the character and its ped. The ped can be `EntityRef::NONE` for a few frames while it spawns; poll `get_perschar_ped_index` with the returned character. Whether a character the story has not introduced yet appears is not yet tested in game. The character list also holds named staff (clerks, bouncers, guards), which spawn the same way.

## Where the names come from

The names come from the game's own data, and each one is checked against the game:

1. `tools/extract_rpf_text.py` decodes the text files (XML data) inside the game's archives. `common.rpf` holds the loadout definitions, the weather types and the relationship groups.
2. `tools/build_reference_data.py` collects every hash the decompiled story scripts pass to the matching native argument. For example, it takes the third argument of every `_GIVE_WEAPON_COLLECTION_TO_PED` call.
3. A name goes in only if its joaat hash is one the game uses: a data file defines it, or a script passes its hash to the matching native.

Weapon spec names are mostly absent from the text data. The builder generates candidates from the weapon names the data does hold (`WEAPONSPEC_<type>_<model>_<variant>`). It keeps a candidate only when its hash matches one the scripts pass to a weapon native. Every constant is the joaat hash of its own name, checked by the SDK's tests, except in `weapon_loadouts`, where each constant is a loadout hash.

Re-run both tools after a game update:

```powershell
python -I tools/extract_rpf_text.py <game>\common.rpf <work>\extracted\common
python -I tools/extract_rpf_text.py <game>\data.rpf <work>\extracted\data
python -I tools/build_reference_data.py <work>\extracted <scripts dir> <work>\reference
```

The extracted game text stays in your work folder. Keep it out of Git and public uploads; only the derived names and hashes belong in the SDK.

## Not named yet

| Missing | Why |
| --- | --- |
| Ped, vehicle and object models | The model data is in binary resources and the archives this tool cannot read yet. The scripts pass models through variables, so there are few literal hashes to match against. |
| 7 of the 50 weapon specs the scripts use | Their names follow no pattern found so far. They are listed as *unknown* in the hash reference. |
| 4 of the 17 ammo types the scripts use | As above. |
| 91 of the 409 character hashes the scripts use | Characters defined outside the decoded text data. |
