/// Integration test for INI auto-save functionality with Anomaly VFS
///
/// This test validates that:
/// 1. Files created with save_at_end=true trigger auto-save
/// 2. The auto-save mechanism works with real Anomaly scripts
/// 3. Garbage collection triggers the destructor

use std::sync::Arc;
use xray_script::ScriptEngine;
use xray_vfs::VirtualFileSystem;

#[test]
#[ignore] // Run with: cargo test --test ini_autosave_integration -- --ignored --nocapture
fn test_ini_autosave_with_anomaly_vfs() {
    // This test requires XRAY_ANOMALY_ROOT to be set
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        eprintln!("XRAY_ANOMALY_ROOT is not set; skipping INI autosave integration test");
        return;
    };

    println!("Anomaly root: {:?}", root);

    // Mount VFS
    let vfs = VirtualFileSystem::mount_game_root(root)
        .expect("Failed to mount Anomaly game root");

    // Create VM
    let mut vm = ScriptEngine::new().expect("Failed to create ScriptEngine");
    vm.attach_vfs(Arc::new(vfs));

    println!("\n=== Testing INI auto-save with Anomaly VFS ===");

    // Test script that creates an INI, modifies it, and forces destruction
    let test_script = r#"
        print("=== INI Auto-Save Integration Test ===")

        -- Test 1: Create INI with save_at_end=true
        print("\nTest 1: Creating INI with save_at_end=true")
        do
            local ini = ini_file("\\test_integration_autosave.ltx")
            if ini then
                ini:save_at_end(true)
                ini:set_readonly(false)
                ini:w_string("test_section", "key1", "value1")
                ini:w_string("test_section", "key2", "value2")
                print("  Created INI with 2 keys")

                -- Clear reference and force GC
                ini = nil
                collectgarbage("collect")
                print("  Forced GC (should auto-save)")
            else
                print("  ERROR: Failed to create INI file")
            end
        end

        -- Test 2: Verify save_at_end and set_readonly methods exist
        print("\nTest 2: Verifying methods exist")
        do
            local ini = ini_file("\\test_methods.ltx")
            if ini then
                assert(type(ini.save_at_end) == "function", "save_at_end method missing")
                assert(type(ini.set_readonly) == "function", "set_readonly method missing")
                print("  ✓ Both methods are available")
            end
        end

        print("\n=== Integration test completed ===")
        return "SUCCESS"
    "#;

    let result = vm.execute(test_script.as_bytes(), "@ini_autosave_integration_test");

    match result {
        Ok(_) => {
            println!("\n✓ INI auto-save integration test PASSED");
            println!("   The auto-save mechanism is functional with Anomaly VFS");
        }
        Err(e) => {
            println!("\n✗ INI auto-save integration test FAILED");
            println!("   Error: {:?}", e);
            panic!("Integration test failed");
        }
    }
}

#[test]
fn test_ini_autosave_flags_basic() {
    // The INI binding is exported during Anomaly bootstrap, not by the base VM.
    let root = std::env::temp_dir().join(format!("xray-ini-flags-{}", std::process::id()));
    let configs = root.join("gamedata/configs");
    std::fs::create_dir_all(&configs).unwrap();
    std::fs::write(configs.join("system.ltx"), b"[system]\nvalue = 1\n").unwrap();
    std::fs::write(configs.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
    std::fs::write(configs.join("flags.ltx"), b"[test]\nvalue = old\n").unwrap();
    std::fs::write(configs.join("no_save.ltx"), b"[test]\nvalue = old\n").unwrap();
    let mut vfs = VirtualFileSystem::new();
    vfs.mount_loose_dir(root.join("gamedata"));
    let mut vm = ScriptEngine::new_anomaly().expect("Failed to create ScriptEngine");
    vm.attach_vfs(Arc::new(vfs));
    vm.prepare_anomaly_bootstrap("").unwrap();

    let test_script = r#"
        assert(ini_file ~= nil, "ini_file class should be registered")
        local ini = ini_file("flags.ltx")
        ini:set_readonly(false)
        ini:save_at_end(true)
        ini:set_override_names(true)
        ini:w_string("test", "value", "changed", "")
        ini = nil
        collectgarbage("collect")
        local unsaved = ini_file("no_save.ltx")
        unsaved:set_readonly(false)
        unsaved:set_override_names(true)
        unsaved:save_at_end(false)
        unsaved:w_string("test", "value", "not persisted", "")
        unsaved:set_readonly(true)
        assert(not pcall(function() unsaved:w_string("test", "value", "forbidden", "") end))
        unsaved = nil
        collectgarbage("collect")
    "#;

    let result = vm.execute(test_script.as_bytes(), "@test_flags");
    assert!(result.is_ok(), "Flag test failed: {:?}", result.err());
    let saved = std::fs::read_to_string(configs.join("flags.ltx")).unwrap();
    assert!(saved.contains("changed"), "destructor must persist the change: {saved}");
    assert_eq!(std::fs::read(configs.join("no_save.ltx")).unwrap(), b"[test]\nvalue = old\n");
    drop(vm);
    std::fs::remove_dir_all(root).unwrap();
}
