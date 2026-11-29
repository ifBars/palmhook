// Find the protagonist the player controls and the other one's ped, the way
// the story scripts do: player index -> character name hash -> partner.
use palmhook::{EntityRef, NativeContext, NativeError};

const PLAYER_JASON: u32 = 0x072B_3FF4; // joaat("player_jason")
const PLAYER_LUCIA: u32 = 0xD058_819F; // joaat("player_lucia")

fn partner(natives: &mut NativeContext) -> Result<Option<EntityRef>, NativeError> {
    let player = natives.get_player_index()?;
    let partner_name = match natives.get_player_character_name_hash(player)? {
        PLAYER_JASON => PLAYER_LUCIA,
        PLAYER_LUCIA => PLAYER_JASON,
        _ => return Ok(None), // someone else is in control
    };
    let character = natives.get_perschar_from_name_hash(partner_name)?;
    let ped = natives.get_perschar_ped_index(character)?;
    Ok((!ped.is_none() && natives.does_entity_exist(ped)?).then_some(ped))
}
