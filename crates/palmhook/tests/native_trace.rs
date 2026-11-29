//! The opt-in native trace (`PALMHOOK_TRACE_NATIVES`) writes one JSON line
//! per call with the cells the wrapper saw, and stops at its limit.

use std::io::Write;
use std::sync::{Arc, Mutex};

use palmhook::{
    EntityRef, Native, NativeContext, NativeError,
    scarlett::{
        ARG_CELLS, MutationPolicy, NativeTrace, RESULT_CELLS, ScarlettBackend, WrapperInvoker, spec,
    },
};

/// Answers GET_GAME_TIMER with 1234 and anything else with zeros.
struct Fake;

impl WrapperInvoker for Fake {
    fn call(
        &mut self,
        rva: u32,
        _args: &mut [u64; ARG_CELLS],
        results: &mut [u64; RESULT_CELLS],
    ) -> Result<(), NativeError> {
        if rva == spec(Native::GetGameTimer).unwrap().rva {
            results[0] = 1234;
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Shared {
    fn lines(&self) -> Vec<String> {
        String::from_utf8(self.0.lock().unwrap().clone())
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn trace_records_cells_status_and_refusals() {
    let out = Shared::default();
    let verified = vec![Native::GetGameTimer, Native::SetEntityHealth];
    let mut backend = ScarlettBackend::new(Fake, verified, MutationPolicy::Deny)
        .with_trace(Some(NativeTrace::new(Box::new(out.clone()), 100)));
    let mut natives = NativeContext::new(&mut backend);

    assert_eq!(natives.get_game_timer().unwrap(), 1234);
    // Mutation is off: the context refuses it before the backend sees it.
    assert!(natives.set_entity_health(EntityRef::NONE, 100).is_err());

    let lines = out.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    let timer = spec(Native::GetGameTimer).unwrap();
    assert!(lines[0].starts_with("{\"seq\":1,\"native\":\"GET_GAME_TIMER\",\"args\":[]"));
    assert!(lines[0].contains(&format!("\"hash\":\"0x{:016X}\"", timer.hash)));
    assert!(lines[0].contains(&format!("\"rva\":\"0x{:08X}\"", timer.rva)));
    assert!(lines[0].contains("\"arg_cells\":[]"));
    assert!(lines[0].contains("\"result_cells\":[\"0x00000000000004D2\"]"));
    assert!(
        lines[0].contains("\"status\":\"ok\",\"result\":\""),
        "{}",
        lines[0]
    );
    assert!(lines[0].ends_with("(1234)\"}"), "{}", lines[0]);
}

#[test]
fn trace_reports_backend_refusals_without_cells() {
    use palmhook::NativeBackend;
    let out = Shared::default();
    let mut backend = ScarlettBackend::new(Fake, vec![], MutationPolicy::Deny)
        .with_trace(Some(NativeTrace::new(Box::new(out.clone()), 100)));
    // Straight to the backend: the wrapper was never verified.
    assert!(backend.invoke(Native::GetGameTimer, &[]).is_err());
    let lines = out.lines();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("\"status\":\"error\""));
    assert!(!lines[0].contains("arg_cells"));
}

#[test]
fn trace_stops_at_its_limit() {
    let out = Shared::default();
    let mut backend = ScarlettBackend::new(Fake, vec![Native::GetGameTimer], MutationPolicy::Deny)
        .with_trace(Some(NativeTrace::new(Box::new(out.clone()), 2)));
    let mut natives = NativeContext::new(&mut backend);
    for _ in 0..5 {
        natives.get_game_timer().unwrap();
    }
    let lines = out.lines();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[2], "{\"truncated\":true,\"max\":2}");
}

#[test]
fn no_trace_without_the_variable() {
    // The suite never sets PALMHOOK_TRACE_NATIVES.
    if std::env::var_os("PALMHOOK_TRACE_NATIVES").is_none() {
        assert!(NativeTrace::from_env().is_none());
    }
}
