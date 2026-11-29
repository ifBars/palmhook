//! Standalone native fixtures shared by the command-line and desktop previews.

use palmhook::{
    EntityRef, ModelHash, Native, NativeBackend, NativeError, OutfitId, PersistentCharacterId,
    ScreenPoint, Value, WorldPosition,
};

use crate::ScriptFrame;

pub const FRAME: ScriptFrame = ScriptFrame {
    entity: Some(EntityRef::from_host_token(1)),
    character: Some(PersistentCharacterId(1)),
};

#[derive(Default)]
pub struct DemoBackend {
    timer: u32,
}

impl DemoBackend {
    /// Advance the simulated timer by one 16 ms step.
    pub fn advance(&mut self) {
        self.timer = self.timer.wrapping_add(16);
    }
}

impl NativeBackend for DemoBackend {
    fn supports(&self, native: Native) -> bool {
        matches!(
            native,
            Native::DoesEntityExist
                | Native::GetEntityModel
                | Native::GetEntityCoords
                | Native::GetEntityHeading
                | Native::GetGameTimer
                | Native::GetPerscharOutfit
                | Native::GetScreenCoordFromWorldCoord
        )
    }

    fn invoke(&mut self, native: Native, arguments: &[Value]) -> Result<Value, NativeError> {
        match (native, arguments) {
            (Native::DoesEntityExist, [Value::Entity(entity)]) => {
                Ok(Value::Boolean(FRAME.entity == Some(*entity)))
            }
            (
                Native::GetEntityModel | Native::GetEntityCoords | Native::GetEntityHeading,
                [Value::Entity(entity)],
            ) if FRAME.entity != Some(*entity) => Err(NativeError::StaleEntity),
            (Native::GetEntityModel, [Value::Entity(_)]) => Ok(Value::Model(ModelHash(0x1234))),
            (Native::GetEntityCoords, [Value::Entity(_)]) => {
                Ok(Value::WorldPosition(WorldPosition {
                    x: 120.0,
                    y: -42.5,
                    z: 8.25,
                }))
            }
            (Native::GetEntityHeading, [Value::Entity(_)]) => Ok(Value::Float(90.0)),
            (Native::GetGameTimer, []) => Ok(Value::Unsigned(self.timer)),
            (Native::GetPerscharOutfit, [Value::Hash(character)])
                if FRAME.character.map(|c| c.0) == Some(*character) =>
            {
                Ok(Value::Outfit(OutfitId(7)))
            }
            (Native::GetScreenCoordFromWorldCoord, [Value::WorldPosition(position)]) => Ok(
                Value::Projection((position.z >= 0.0).then_some(ScreenPoint { x: 0.5, y: 0.5 })),
            ),
            _ => Err(NativeError::Unavailable(native)),
        }
    }
}
