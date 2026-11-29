use palmhook::{
    EntityRef, ModelHash, Native, NativeBackend, NativeContext, NativeError, OutfitId, Value,
    WorldPosition, xbox_1_0_2_1,
};

struct DemoBackend {
    outfit: OutfitId,
}

impl NativeBackend for DemoBackend {
    fn resolve_hash(&self, hash: u64) -> Option<Native> {
        xbox_1_0_2_1::resolve_hash(hash)
    }

    fn supports(&self, native: Native) -> bool {
        matches!(
            native,
            Native::GetEntityModel
                | Native::DoesEntityExist
                | Native::GetEntityCoords
                | Native::GetEntityHeading
                | Native::GetGameTimer
                | Native::GetPerscharOutfit
                | Native::SetPerscharOutfit
        )
    }

    fn invoke(&mut self, native: Native, arguments: &[Value]) -> Result<Value, NativeError> {
        match (native, arguments) {
            (Native::DoesEntityExist, [Value::Entity(entity)]) => {
                Ok(Value::Boolean(entity.host_token() == 1))
            }
            (Native::GetEntityCoords, [Value::Entity(entity)]) if entity.host_token() == 1 => {
                Ok(Value::WorldPosition(WorldPosition {
                    x: 120.0,
                    y: -42.5,
                    z: 8.25,
                }))
            }
            (Native::GetEntityHeading, [Value::Entity(entity)]) if entity.host_token() == 1 => {
                Ok(Value::Float(90.0))
            }
            (Native::GetGameTimer, []) => Ok(Value::Unsigned(160)),
            (Native::GetEntityModel, [Value::Entity(entity)]) if entity.host_token() == 1 => {
                Ok(Value::Model(ModelHash(0x1234)))
            }
            (
                Native::GetEntityModel | Native::GetEntityCoords | Native::GetEntityHeading,
                [Value::Entity(_)],
            ) => Err(NativeError::StaleEntity),
            (Native::GetPerscharOutfit, [Value::Hash(1)]) => Ok(Value::Outfit(self.outfit)),
            (Native::SetPerscharOutfit, [Value::Hash(1), Value::Outfit(outfit)]) => {
                self.outfit = *outfit;
                Ok(Value::Unit)
            }
            _ => Err(NativeError::Unavailable(native)),
        }
    }
}

/// JSON string escaping for the catalog export (names and kinds only).
fn json(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Everything the website needs about the SDK's natives, as one JSON array.
fn catalog_json() -> String {
    use palmhook::scarlett::{FieldSource, spec};
    let entries: Vec<String> = xbox_1_0_2_1::HASHES
        .iter()
        .map(|&(hash, native)| {
            let info = native.info();
            let arguments: Vec<String> = info.arguments.iter().map(|k| json(&format!("{k:?}"))).collect();
            let outputs: Vec<String> = info.outputs.iter().map(|k| json(&format!("{k:?}"))).collect();
            let profile = spec(native).map_or("null".to_string(), |s| {
                let fields: Vec<String> = s
                    .fields()
                    .iter()
                    .map(|f| {
                        let source = match &f.source {
                            FieldSource::Argument { index, kind } => {
                                format!("\"argument\":{index},\"kind\":{}", json(&format!("{kind:?}")))
                            }
                            FieldSource::Constant(value) => format!("\"constant\":{}", json(value)),
                            FieldSource::Output { slot, cells } => format!("\"scratch\":[{slot},{cells}]"),
                            // An argument the wrapper reads through a pointer.
                            FieldSource::Reference { index, kind, .. } => format!(
                                "\"argument\":{index},\"kind\":{},\"reference\":true",
                                json(&format!("{kind:?}"))
                            ),
                        };
                        format!("{{\"offset\":{},\"size\":{},{source}}}", f.offset, f.size)
                    })
                    .collect();
                format!(
                    "{{\"rva\":\"{:#010X}\",\"argCells\":{},\"resultCells\":{},\"fields\":[{}]}}",
                    s.rva,
                    s.arg_cells,
                    s.result_cells,
                    fields.join(",")
                )
            });
            format!(
                "{{\"namespace\":{},\"name\":{},\"operation\":{},\"hash\":\"{hash:#018X}\",\"arguments\":[{}],\"result\":{},\"outputs\":[{}],\"mutates\":{},\"scarlett\":{profile}}}",
                json(info.namespace),
                json(info.name),
                json(&format!("{native:?}")),
                arguments.join(","),
                json(&format!("{:?}", info.result)),
                outputs.join(","),
                info.mutates
            )
        })
        .collect();
    format!("[{}]", entries.join(",\n"))
}

fn main() -> Result<(), NativeError> {
    if std::env::args().nth(1).as_deref() == Some("--catalog-json") {
        println!("{}", catalog_json());
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--catalog") {
        for &(hash, native) in xbox_1_0_2_1::HASHES {
            let info = native.info();
            let arguments = info
                .arguments
                .iter()
                .map(|kind| format!("{kind:?}"))
                .collect::<Vec<_>>();
            println!(
                "{}\t{}\t{hash:#018X}\t{}\t{:?}",
                info.namespace,
                info.name,
                arguments.join(", "),
                info.result
            );
        }
        return Ok(());
    }

    println!("GTA VI native catalog | Xbox 1.0.2.1 static evidence");
    for &(hash, native) in xbox_1_0_2_1::HASHES {
        let info = native.info();
        println!(
            "{}::{} {:#018X} {:?} -> {:?}",
            info.namespace, info.name, hash, info.arguments, info.result
        );
    }

    let mut backend = DemoBackend {
        outfit: OutfitId(7),
    };
    let mut natives = NativeContext::new(&mut backend);
    let character = 1; // the character's name hash
    let before = natives.get_perschar_outfit(character)?;
    natives.set_perschar_outfit(character, OutfitId(12))?;
    let after = natives.invoke_native(0x8213FCAC2369AA2B, &[Value::Hash(character)])?;
    let entity = EntityRef::from_host_token(1);
    let model = natives.get_entity_model(entity)?;
    println!(
        "Example backend | model {:#X} | {before:?} -> {after:?}",
        model.0
    );
    if natives.does_entity_exist(entity)? {
        let position = natives.get_entity_coords(entity)?;
        let heading = natives.get_entity_heading(entity)?;
        let timer = natives.get_game_timer()?;
        println!("Entity inspector | {position:?} | heading {heading:.1} | timer {timer}");
    }
    Ok(())
}
