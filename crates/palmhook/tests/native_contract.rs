use palmhook::{
    EntityRef, ModelHash, Native, NativeBackend, NativeContext, NativeError, OutfitId, ScreenPoint,
    Value, ValueKind, WorldPosition, xbox_1_0_2_1,
};

struct Backend {
    enabled: bool,
    reply: Result<Value, NativeError>,
    calls: Vec<(Native, Vec<Value>)>,
    resolve: fn(u64) -> Option<Native>,
}

impl Backend {
    fn returning(value: Value) -> Self {
        Self {
            enabled: true,
            reply: Ok(value),
            calls: Vec::new(),
            resolve: xbox_1_0_2_1::resolve_hash,
        }
    }
}

impl NativeBackend for Backend {
    fn resolve_hash(&self, hash: u64) -> Option<Native> {
        (self.resolve)(hash)
    }

    fn supports(&self, _: Native) -> bool {
        self.enabled
    }

    fn invoke(&mut self, native: Native, arguments: &[Value]) -> Result<Value, NativeError> {
        self.calls.push((native, arguments.to_vec()));
        self.reply.clone()
    }
}

#[test]
fn named_and_hash_calls_use_the_same_full_width_identity() {
    let mut backend = Backend::returning(Value::Model(ModelHash(42)));
    let entity = EntityRef::from_host_token(17);
    let mut context = NativeContext::new(&mut backend);
    assert_eq!(context.get_entity_model(entity), Ok(ModelHash(42)));
    assert_eq!(
        context.invoke_native(0x6DEF2C9A2589560C, &[Value::Entity(entity)]),
        Ok(Value::Model(ModelHash(42))),
    );
    assert_eq!(
        backend.calls,
        vec![(Native::GetEntityModel, vec![Value::Entity(entity)]); 2]
    );
}

#[test]
fn a_different_profile_can_remap_a_native_without_changing_the_named_call() {
    const XBOX_HASH: u64 = 0x6DEF2C9A2589560C;
    const SYNTHETIC_HASH: u64 = 0xEA01_0000_0000_0001;
    let mut backend = Backend::returning(Value::Model(ModelHash(42)));
    backend.resolve = |hash| (hash == SYNTHETIC_HASH).then_some(Native::GetEntityModel);
    let entity = EntityRef::from_host_token(17);
    let mut context = NativeContext::new(&mut backend);

    assert_eq!(context.get_entity_model(entity), Ok(ModelHash(42)));
    assert_eq!(
        context.invoke_native(XBOX_HASH, &[Value::Entity(entity)]),
        Err(NativeError::UnknownHash(XBOX_HASH)),
    );
    assert_eq!(
        context.invoke_native(SYNTHETIC_HASH, &[Value::Entity(entity)]),
        Ok(Value::Model(ModelHash(42))),
    );
    assert_eq!(backend.calls.len(), 2);
}

#[test]
fn rejected_invocations_do_not_reach_the_backend() {
    let mut backend = Backend::returning(Value::Unit);
    let mut context = NativeContext::new(&mut backend);
    let outfit_hash = 0x12E2F421D207632D_u64;
    assert_eq!(
        context.invoke_native(u64::from(outfit_hash as u32), &[]),
        Err(NativeError::UnknownHash(u64::from(outfit_hash as u32)))
    );
    assert_eq!(
        context.invoke_native(outfit_hash, &[]),
        Err(NativeError::ArgumentCount {
            expected: 2,
            actual: 0
        })
    );
    assert_eq!(
        context.invoke_native(
            outfit_hash,
            &[Value::Outfit(OutfitId(2)), Value::Outfit(OutfitId(3))]
        ),
        Err(NativeError::ArgumentType {
            index: 0,
            expected: ValueKind::Hash,
            actual: ValueKind::Outfit
        }),
    );
    assert_eq!(
        context.get_screen_coord_from_world_coord(WorldPosition {
            x: f32::NAN,
            y: 0.0,
            z: 0.0
        }),
        Err(NativeError::InvalidArgument { index: 0 }),
    );

    backend.enabled = false;
    let mut context = NativeContext::new(&mut backend);
    assert_eq!(
        context.set_perschar_outfit(2, OutfitId(3)),
        Err(NativeError::Unavailable(Native::SetPerscharOutfit)),
    );
    assert!(backend.calls.is_empty());
}

#[test]
fn backend_failures_and_invalid_results_are_reported() {
    let position = WorldPosition {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let mut backend = Backend::returning(Value::Unit);
    assert_eq!(
        NativeContext::new(&mut backend).get_screen_coord_from_world_coord(position),
        Err(NativeError::ReturnType {
            expected: ValueKind::Projection,
            actual: ValueKind::Unit
        }),
    );
    backend.reply = Ok(Value::Projection(Some(ScreenPoint {
        x: 0.0,
        y: f32::INFINITY,
    })));
    assert_eq!(
        NativeContext::new(&mut backend).get_screen_coord_from_world_coord(position),
        Err(NativeError::InvalidResult)
    );
    backend.reply = Ok(Value::Projection(None));
    assert_eq!(
        NativeContext::new(&mut backend).get_screen_coord_from_world_coord(position),
        Ok(None)
    );
    backend.reply = Err(NativeError::WrongPhase);
    assert_eq!(
        NativeContext::new(&mut backend).get_screen_coord_from_world_coord(position),
        Err(NativeError::WrongPhase)
    );
}

#[test]
fn inspection_natives_preserve_typed_results_and_xbox_identities() {
    let entity = EntityRef::from_host_token(17);
    let position = WorldPosition {
        x: 4.0,
        y: -2.0,
        z: 8.0,
    };
    let mut backend = Backend::returning(Value::Boolean(false));
    assert_eq!(
        NativeContext::new(&mut backend).does_entity_exist(entity),
        Ok(false)
    );
    backend.reply = Ok(Value::WorldPosition(position));
    assert_eq!(
        NativeContext::new(&mut backend).get_entity_coords(entity),
        Ok(position)
    );
    backend.reply = Ok(Value::Float(90.0));
    assert_eq!(
        NativeContext::new(&mut backend).get_entity_heading(entity),
        Ok(90.0)
    );
    backend.reply = Ok(Value::Unsigned(u32::MAX));
    assert_eq!(
        NativeContext::new(&mut backend).get_game_timer(),
        Ok(u32::MAX)
    );
    assert_eq!(
        backend.calls,
        vec![
            (Native::DoesEntityExist, vec![Value::Entity(entity)]),
            (Native::GetEntityCoords, vec![Value::Entity(entity)]),
            (Native::GetEntityHeading, vec![Value::Entity(entity)]),
            (Native::GetGameTimer, vec![]),
        ]
    );
    for (hash, native) in [
        (0xD1F0E9882BD42914, Native::DoesEntityExist),
        (0x6C660BB25792A0F9, Native::GetEntityCoords),
        (0x91D0AAF83DCF226A, Native::GetEntityHeading),
        (0x582C0998B0981713, Native::GetGameTimer),
    ] {
        assert_eq!(xbox_1_0_2_1::resolve_hash(hash), Some(native));
    }
}

#[test]
fn heading_rejects_non_finite_results() {
    let mut backend = Backend::returning(Value::Float(f32::NAN));
    assert_eq!(
        NativeContext::new(&mut backend).get_entity_heading(EntityRef::from_host_token(17)),
        Err(NativeError::InvalidResult)
    );
}
