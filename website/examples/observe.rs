// Read-only: sample the player's movement and pause during transitions.
use palmhook::{Native, NativeContext, NativeError};

fn sample(natives: &mut NativeContext) -> Result<(), NativeError> {
    // Cutscenes, fades and loads invalidate handles: skip them.
    for flag in [Native::IsPlayerSwitchInProgress, Native::IsScreenFadedOut, Native::GetIsLoadingScreenActive] {
        if natives.predicate(flag)? {
            return Ok(());
        }
    }
    let ped = natives.player_ped_id()?;
    let position = natives.get_entity_coords(ped)?;
    let velocity = natives.get_entity_velocity(ped)?;
    let running = natives.entity_predicate(Native::IsPedRunning, ped)?;
    let timer = natives.get_game_timer()?;
    println!(
        "[{timer}] at {:.1}, {:.1}, {:.1} moving {:.1} m/s{}",
        position.x,
        position.y,
        position.z,
        velocity.x.hypot(velocity.y),
        if running { ", running" } else { "" }
    );
    Ok(())
}
