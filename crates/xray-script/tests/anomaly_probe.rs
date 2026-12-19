use std::sync::Arc;

use xray_script::ScriptEngine;
use xray_vfs::VirtualFileSystem;

/// With XRAY_ANOMALY_ROOT set, verify that a real 1.5.2 script is read and reaches its first
/// known missing engine binding. This is a blocker probe, not a compatibility-success test.
#[test]
fn anomaly_xr_effects_probe_reports_first_missing_binding() {
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        eprintln!("XRAY_ANOMALY_ROOT is not set; skipping installed-game probe");
        return;
    };

    let vfs = VirtualFileSystem::mount_game_root(root).expect("mount Anomaly game root");
    let mut scripts = ScriptEngine::new().expect("initialize bundled LuaJIT");
    scripts.attach_vfs(Arc::new(vfs));

    let error = scripts
        .execute_vfs_file("$game_scripts$xr_effects.script")
        .expect_err("xr_effects requires engine bindings that are not ported yet");
    assert!(
        error.message.contains("particles_object"),
        "expected the first known missing binding, got: {error}"
    );
}
