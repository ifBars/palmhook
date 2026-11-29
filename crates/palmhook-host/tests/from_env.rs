//! How a launch's settings choose the hook, in their own process. None of
//! these cases reaches the image, so no image is mapped.

use palmhook_host::{HostInfo, abi, install_from_env};

const INFO: HostInfo = HostInfo {
    name: "Test runtime",
    version: "0",
    env_prefix: "PALMHOOK_TEST_ENV_",
    capabilities: abi::CAP_KNOWN,
};

fn set(name: &str, value: Option<&str>) {
    // SAFETY: the test is single-threaded and alone in its process.
    unsafe {
        match value {
            Some(v) => std::env::set_var(name, v),
            None => std::env::remove_var(name),
        }
    }
}

#[test]
fn settings_choose_the_hook_by_the_runtime_prefix() {
    let empty = std::env::temp_dir().join(format!("palmhook-empty-mods-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    set("PALMHOOK_TEST_ENV_MODS_DIR", empty.to_str());
    set("PALMHOOK_SCRIPT_HOOK", None);
    set("PALMHOOK_MODS_DIR", None);
    set("PALMHOOK_COMPANION", None);

    // SAFETY (all calls): each returns before touching the image.
    let run = |build: &str| unsafe { install_from_env(&INFO, 0, 0, build) };
    // No mods and no request: the title is left alone.
    assert_eq!(run("00").unwrap(), None);

    set("PALMHOOK_TEST_ENV_SCRIPT_HOOK", Some("0"));
    assert_eq!(run("00").unwrap(), None, "0 never hooks");

    set("PALMHOOK_TEST_ENV_SCRIPT_HOOK", Some("bogus"));
    let error = run("00").unwrap_err().to_string();
    assert!(
        error.contains("PALMHOOK_TEST_ENV_SCRIPT_HOOK=bogus"),
        "{error}"
    );

    set("PALMHOOK_TEST_ENV_SCRIPT_HOOK", Some("observe"));
    let error = run("00").unwrap_err().to_string();
    assert!(error.contains("has no script hook sites"), "{error}");

    // The shared name wins over the runtime's.
    set("PALMHOOK_SCRIPT_HOOK", Some("0"));
    assert_eq!(run("00").unwrap(), None);
    set("PALMHOOK_SCRIPT_HOOK", None);

    let build = palmhook_host::sites::XBOX_1_0_2_1.blake3;
    set("PALMHOOK_TEST_ENV_SCRIPT_HOOK", Some("tick"));
    let error = run(build).unwrap_err().to_string();
    assert!(
        error.contains("found no companion") && error.contains("PALMHOOK_TEST_ENV_COMPANION"),
        "{error}"
    );
    let _ = std::fs::remove_dir_all(empty);
}
