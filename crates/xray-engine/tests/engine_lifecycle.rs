//! End-to-end integration tests for X-Ray standalone engine runtime

#[path = "../../test_support/stock_overlay.rs"]
mod stock_overlay;

use std::sync::Arc;
use xray_engine::alife_manager::AlifeManager;
use xray_engine::camera::{FirstPersonCamera, PITCH_LIMIT};
use xray_engine::game_loop::{EngineConfig, EngineRuntime};
use xray_engine::input::{Action, EngineInput, MouseButton};
use xray_engine::timer::EngineTimer;
use xray_engine::window::{EngineWindow, WindowConfig};
use xray_formats::scoc::ScocFile;
use xray_formats::scop::ScopSaveFile;
use xray_vfs::VirtualFileSystem;

#[test]
fn test_engine_timer_stepping_and_fixed_accumulator() {
    let mut timer = EngineTimer::new();
    assert_eq!(timer.frame_count(), 0);

    // Initial tick
    let dt = timer.tick();
    assert!(dt > 0.0);
    assert!(dt <= 0.1);
    assert_eq!(timer.frame_count(), 1);

    // Fixed timestep step test
    let mut fixed_steps = 0;
    timer.step_fixed(1.0 / 60.0, |_f_dt| {
        fixed_steps += 1;
    });
    // Should run at least 0 to 4 steps
    assert!(fixed_steps <= 4);
}

#[test]
fn test_first_person_camera_math_and_clamping() {
    let mut cam = FirstPersonCamera::new(1920, 1080);
    assert_eq!(cam.position, [0.0, 1.8, 0.0]);
    assert_eq!(cam.yaw, 0.0);
    assert_eq!(cam.pitch, 0.0);

    // Forward direction at yaw=0, pitch=0 should be +Z
    let fwd = cam.forward();
    assert!((fwd[0] - 0.0).abs() < 1e-4);
    assert!((fwd[1] - 0.0).abs() < 1e-4);
    assert!((fwd[2] - 1.0).abs() < 1e-4);

    // Test pitch clamping
    cam.rotate(0.0, 1000.0, 0.01); // Try to look way up
    assert!(cam.pitch <= PITCH_LIMIT);
    assert!(cam.pitch >= -PITCH_LIMIT);

    cam.rotate(0.0, -2000.0, 0.01); // Try to look way down
    assert!(cam.pitch <= PITCH_LIMIT);
    assert!(cam.pitch >= -PITCH_LIMIT);

    // Move camera relative
    cam.pitch = 0.0;
    cam.yaw = 0.0;
    cam.move_relative([0.0, 1.0], 10.0, 0.1); // Move forward 1m
    assert!((cam.position[2] - 1.0).abs() < 1e-4);

    // Check DX12 CameraConstants conversion
    let constants = cam.to_render_constants();
    assert_eq!(constants.cam_pos[0], cam.position[0]);
    assert_eq!(constants.cam_pos[1], cam.position[1]);
    assert_eq!(constants.cam_pos[2], cam.position[2]);
    assert_eq!(constants.cam_pos[3], 1.0);
}

#[test]
fn test_engine_input_edge_detection_and_intent() {
    let mut input = EngineInput::new();

    // Frame 1: Press W
    input.begin_frame();
    input.on_key_down(EngineInput::VK_KEY_W);
    assert!(input.is_key_down(EngineInput::VK_KEY_W));
    assert!(input.is_key_just_pressed(EngineInput::VK_KEY_W));
    assert!(!input.is_key_just_released(EngineInput::VK_KEY_W));
    assert!(input.is_action_down(Action::MoveForward));
    assert!(input.is_action_just_pressed(Action::MoveForward));

    let intent = input.movement_intent();
    assert!((intent[0] - 0.0).abs() < 1e-4); // No horizontal
    assert!((intent[1] - 1.0).abs() < 1e-4); // Forward +Z

    // Frame 2: Hold W, Press A
    input.begin_frame();
    assert!(input.is_key_down(EngineInput::VK_KEY_W));
    assert!(!input.is_key_just_pressed(EngineInput::VK_KEY_W)); // Not just pressed anymore

    input.on_key_down(EngineInput::VK_KEY_A);
    assert!(input.is_action_down(Action::MoveLeft));
    assert!(input.is_action_just_pressed(Action::MoveLeft));

    let intent_diagonal = input.movement_intent();
    // Diagonal should be normalized to length 1.0
    let len =
        (intent_diagonal[0] * intent_diagonal[0] + intent_diagonal[1] * intent_diagonal[1]).sqrt();
    assert!((len - 1.0).abs() < 1e-4);

    // Frame 3: Release W
    input.begin_frame();
    input.on_key_up(EngineInput::VK_KEY_W);
    assert!(!input.is_key_down(EngineInput::VK_KEY_W));
    assert!(input.is_key_just_released(EngineInput::VK_KEY_W));
    assert!(!input.is_action_down(Action::MoveForward));

    // Mouse buttons
    input.begin_frame();
    input.on_mouse_down(MouseButton::Left);
    assert!(input.is_mouse_down(MouseButton::Left));
    assert!(input.is_mouse_just_pressed(MouseButton::Left));
    assert!(input.is_action_down(Action::PrimaryFire));
}

#[test]
fn test_engine_window_headless_creation_and_polling() {
    let config = WindowConfig {
        title: "TestHeadlessWindow".to_string(),
        width: 320,
        height: 240,
        visible: false, // Don't show UI on screen
    };

    let mut window = EngineWindow::new(&config).expect("failed to create window");
    assert!(!window.hwnd().0.is_null());
    assert_eq!(window.width(), 320);
    assert_eq!(window.height(), 240);
    assert!(!window.is_closed());

    let mut input = EngineInput::new();
    let still_running = window.poll_events(&mut input);
    assert!(still_running);
    window.push_synthetic_event(xray_engine::window::WindowEvent::KeyDownScan {
        vk: EngineInput::VK_KEY_W,
        scan: 0x11,
    });
    assert!(window.poll_events(&mut input));
    assert!(input.is_key_down(EngineInput::VK_KEY_W));
    window.push_synthetic_event(xray_engine::window::WindowEvent::FocusChanged(false));
    assert!(window.poll_events(&mut input));
    assert!(!input.is_key_down(EngineInput::VK_KEY_W));
    window.push_synthetic_event(xray_engine::window::WindowEvent::FocusChanged(true));
    window.push_synthetic_event(xray_engine::window::WindowEvent::KeyDownScan {
        vk: EngineInput::VK_KEY_W,
        scan: 0x11,
    });
    assert!(window.poll_events(&mut input));
    assert!(input.is_key_just_pressed(EngineInput::VK_KEY_W));
}

#[test]
fn test_engine_runtime_headless_lifecycle() {
    let config = EngineConfig {
        window: WindowConfig {
            title: "TestLifecycleRuntime".to_string(),
            width: 320,
            height: 240,
            visible: false,
        },
        fixed_dt: 1.0 / 60.0,
        vsync: false,
        move_speed: 5.0,
        sprint_speed: 9.0,
        crouch_speed: 2.5,
    };

    let mut runtime = EngineRuntime::new(config, false).expect("runtime init failed");
    assert!(runtime.running);
    assert!(runtime.renderer.is_none());

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("xray_runtime_scripts_{nonce}"));
    let scripts_dir = root.join("gamedata/scripts");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(
        scripts_dir.join("runtime_probe.script"),
        b"loaded_from_vfs = true",
    )
    .unwrap();
    let mut vfs = VirtualFileSystem::new();
    vfs.mount_loose_dir(root.join("gamedata"));
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime
        .execute_script_file("$game_scripts$runtime_probe.script")
        .expect("runtime should load scripts through its attached VFS");
    runtime
        .execute_script(
            b"function check_runtime_script_state() assert(loaded_from_vfs); assert(time_global() > 0) end",
            "@runtime_clock_probe.lua",
        )
        .unwrap();

    // Step 10 frames
    for _ in 0..10 {
        let active = runtime.step_frame().expect("step_frame failed");
        assert!(active);
    }

    assert!(runtime.timer.frame_count() >= 10);
    runtime
        .scripts
        .call_global("check_runtime_script_state")
        .expect("VM state and engine timer should remain connected across frames");
    drop(runtime);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn headless_frame_ticks_alife_without_world() {
    let config = EngineConfig {
        window: WindowConfig {
            title: "TestAlifeTickRuntime".to_string(),
            width: 320,
            height: 240,
            visible: false,
        },
        fixed_dt: 1.0 / 60.0,
        vsync: false,
        move_speed: 5.0,
        sprint_speed: 9.0,
        crouch_speed: 2.5,
    };
    let mut runtime = EngineRuntime::new(config, false).expect("runtime init failed");
    runtime.alife = Some(AlifeManager::default());
    for _ in 0..5 {
        runtime.timer.simulate_elapsed(0.05);
        assert!(runtime.step_frame().expect("step_frame with ALife"));
    }
    let manager = runtime.alife.as_ref().expect("ALife remains attached");
    assert!(manager.tick > 0);
}

#[test]
fn test_runtime_writes_current_world_and_inventory_save_pair() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!("xray_runtime_save_{nonce}"));
    let config = EngineConfig {
        window: WindowConfig {
            title: "TestSaveRuntime".to_owned(),
            width: 320,
            height: 240,
            visible: false,
        },
        ..EngineConfig::default()
    };
    let mut runtime = EngineRuntime::new(config, false).expect("runtime init failed");
    runtime.set_save_directory(directory.join("savedgames"));
    runtime.alife = Some(AlifeManager::default());

    let paths = runtime
        .save_game("test-save")
        .expect("write SCOP/SCOC pair");
    let scop = ScopSaveFile::parse(&std::fs::read(&paths.scop).unwrap()).unwrap();
    let scoc = ScocFile::parse(&std::fs::read(&paths.scoc).unwrap()).unwrap();
    assert_eq!(
        scop.header.actor_stats.position,
        runtime.physics.feet_position
    );
    assert_eq!(
        scoc.extract_peer_state().inventory.len(),
        runtime.inventory.items.len()
    );

    runtime
        .window
        .push_synthetic_event(xray_engine::window::WindowEvent::KeyDown {
            vk: EngineInput::VK_F5,
        });
    assert!(runtime.step_frame().unwrap());
    let path = directory.join("savedgames/quicksave");
    ScopSaveFile::parse(&std::fs::read(path.with_extension("scop")).unwrap()).unwrap();
    let quick = ScocFile::parse(&std::fs::read(path.with_extension("scoc")).unwrap()).unwrap();
    assert_eq!(
        quick.extract_peer_state().inventory.len(),
        runtime.inventory.items.len()
    );

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn stock_level_presence_follows_real_world_attachment() {
    use xray_engine::world_loader::{LevelLoadConfig, WorldLoader};
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        eprintln!("XRAY_ANOMALY_ROOT is not set; skipping stock level probe");
        return;
    };
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    let vfs = Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, false).unwrap();
    runtime.attach_title_vfs(Arc::clone(&vfs));
    runtime.scripts.prepare_anomaly_bootstrap("").unwrap();
    runtime
        .execute_script(b"assert(not level.present())", "@before_stock_level")
        .unwrap();
    let world = WorldLoader::load_from_vfs(&vfs, &LevelLoadConfig::minimal("levels/l01_escape"))
        .expect("load original l01_escape level data");
    runtime.attach_world(world);
    runtime
        .execute_script(b"assert(level.present())", "@after_stock_level")
        .unwrap();
}

#[test]
fn stock_console_controls_original_menu_lifecycle() {
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        return;
    };
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, false).unwrap();
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime.show_original_main_menu("-fsltx stock").unwrap();
    runtime
        .execute_script(b"get_console():execute('main_menu off')", "@menu_off")
        .unwrap();
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            b"assert(not debug.getregistry()['xray.engine.main_menu'] and not level.present())",
            "@menu_closed",
        )
        .unwrap();
    runtime
        .execute_script(b"get_console():execute('main_menu on')", "@menu_on")
        .unwrap();
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            b"assert(debug.getregistry()['xray.engine.main_menu']:IsShown())",
            "@menu_open",
        )
        .unwrap();
    runtime
        .execute_script(b"get_console():execute('main_menu')", "@menu_toggle")
        .unwrap();
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            b"assert(not debug.getregistry()['xray.engine.main_menu'])",
            "@menu_toggled",
        )
        .unwrap();
}

#[test]
fn stock_original_menu_submits_draws_through_engine_renderer() {
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        return;
    };
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let Ok(mut runtime) = EngineRuntime::new(config, true) else {
        assert!(std::env::var_os("XRAY_REQUIRE_PHASE_D_GPU").is_none());
        return;
    };
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime.show_original_main_menu("-fsltx stock").unwrap();
    assert!(runtime.step_frame().unwrap());
    assert!(
        runtime
            .render_bridge
            .as_ref()
            .unwrap()
            .script_ui_draw_count()
            > 0
    );
    runtime.renderer.as_mut().unwrap().wait_for_gpu().unwrap();
    runtime.close_original_main_menu().unwrap();
}

#[test]
fn stock_load_menu_lists_saves_and_options_builds_frame_line() {
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        return;
    };
    {
        let (_overlay, vfs) = stock_overlay::StockOverlay::mount(&root).unwrap();
        let mut config = EngineConfig::default();
        config.window.visible = false;
        let mut runtime = EngineRuntime::new(config, false).unwrap();
        runtime.attach_title_vfs(Arc::new(vfs));
        runtime.show_original_main_menu("-fsltx stock").unwrap();
        runtime
            .execute_script(
                br#"
                local menu = debug.getregistry()['xray.engine.main_menu']
                menu:OnButton_new_game()
                assert(menu.new_game_dlg and menu.new_game_dlg:IsShown(), 'OnButton_new_game must open UINewGame')
                "#,
                "@stock_new_game_open_check",
            )
            .expect("original new game screen must open cleanly");
    }
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(&root).unwrap();
    let fixture = AlifeManager::default()
        .export_to_scop(None)
        .to_bytes()
        .unwrap();
    vfs.write_mounted_file(
        "$app_data_root$/savedgames/release_load_probe.scop",
        &fixture,
    )
    .unwrap();
    let xray_vfs::VfsSource::LooseFile(path) =
        vfs.resolve("savedgames/release_load_probe.scop").unwrap()
    else {
        panic!("expected a loose save fixture");
    };
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let gpu = std::env::var_os("XRAY_REQUIRE_PHASE_D_GPU").is_some();
    let mut runtime = EngineRuntime::new(config, gpu).unwrap();
    runtime.set_save_directory(path.parent().unwrap());
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime.show_original_main_menu("-fsltx stock").unwrap();
    runtime
        .scripts
        .execute(
            br#"
        local menu = debug.getregistry()['xray.engine.main_menu']
        menu:OnButton_load_clicked()
        local dialog = assert(menu.load_dlg)
        assert(dialog:IsShown() and dialog.file_item_main_sz.y == 18)
        for index = 0, dialog.list_box:GetSize() - 1 do
            if dialog.list_box:GetItemByIndex(index).fn:GetText() == "release_load_probe" then
                dialog.list_box:SetSelectedIndex(index)
                break
            end
        end
        assert(dialog.list_box:GetSelectedItem().fn:GetText() == "release_load_probe")
        local rect = dialog.list_box:GetAbsoluteRect(Frect())
        local first = dialog.list_box:GetItemByIndex(dialog.list_box:GetSelectedIndex())
        local item_rect = first:GetAbsoluteRect(Frect())
        local dispatch = debug.getregistry()["xray.ui.dispatch"]
        local y = (item_rect.y1 + item_rect.y2) / 2
        dispatch("OnMouse", false, rect.x1 + 5, y, ui_events.WINDOW_LBUTTON_DOWN)
        assert(dialog.file_caption:GetText() == "release_load_probe")
        assert(dialog.file_data:GetText():find("100%%"))
        dispatch("OnMouse", false, rect.x1 + 5, y, ui_events.WINDOW_LBUTTON_DOWN)
        dialog:OnButton_back_clicked()
        assert(menu:IsShown() and not dialog:IsShown())
    "#,
            "@stock_load_session_menu",
        )
        .unwrap();
    let commands = runtime.scripts.take_engine_commands();
    assert!(commands.windows(2).any(|commands| matches!(commands,
        [xray_script::EngineCommand::Disconnect, xray_script::EngineCommand::StartSession {
            server_args, client_args
        }] if server_args == "release_load_probe/single/alife/load" && client_args == "localhost"
    )));
    runtime.scripts.execute(br#"
        local fs = getFS()
        assert(not pcall(function() fs:file_delete("$game_saves$", "../release_load_probe.scop") end))
        fs:file_delete("$game_saves$", "release_load_probe.scop")
        assert(not valid_saved_game("release_load_probe"))
    "#, "@stock_delete_save_fixture").unwrap();
    assert!(!path.exists());

    runtime
        .scripts
        .execute(
            br#"
        debug.getregistry()['xray.engine.main_menu']:HideDialog()
        frame_probe = CUIScriptWnd()
        local xml = CScriptXmlInit()
        xml:ParseFile("ui_options.xml")
        local line = xml:InitFrameLine("tab_controls:cap_keyboardsetup", frame_probe)
        assert(line:GetWidth() > 0 and line:GetHeight() == 15)
        line:FindChild("auto_static_0"):Show(false)
        frame_probe:ShowDialog(true)
    "#,
            "@options_stock_frame_line",
        )
        .unwrap();
    assert!(
        runtime
            .scripts
            .collect_ui_draws()
            .unwrap()
            .iter()
            .any(|draw| matches!(draw,
                xray_script::UiDraw::FrameLine { name, rect, .. }
                    if name == "ui_inGame2_servers_list_button" && rect[3] == 15.0
            ))
    );
    if gpu {
        assert!(runtime.step_frame().unwrap());
        assert_eq!(
            runtime
                .render_bridge
                .as_ref()
                .unwrap()
                .script_ui_draw_count(),
            1
        );
        runtime.renderer.as_mut().unwrap().wait_for_gpu().unwrap();
    }
    runtime.scripts.execute(
        b"frame_probe:HideDialog(); frame_probe = nil; debug.getregistry()['xray.engine.main_menu']:ShowDialog(true)",
        "@restore_menu_after_frame_probe",
    ).unwrap();
    let preferences = path.parent().unwrap().join("bindings-test.ltx");
    runtime.scripts.set_binding_profile(preferences.clone());
    runtime
        .scripts
        .execute(
            br#"
        local menu = debug.getregistry()['xray.engine.main_menu']
        menu:HideDialog()
        local dialog = CUIScriptWnd()
        local xml = CScriptXmlInit()
        xml:ParseFile("ui_options.xml")
        local editor = xml:InitKeyBinding("tab_controls:key_binding", dialog)
        dialog:ShowDialog(true)
        local manager = COptionsManager()
        manager:SetCurrentValues("key_binding")
        manager:SaveBackupValues("key_binding")
        local dispatch = debug.getregistry()["xray.ui.dispatch"]
        local function assign(name, key)
            local cell = assert(editor:FindChild(name))
            local bounds = cell:GetAbsoluteRect(Frect())
            dispatch("OnMouse", false, bounds.x1 + 4, bounds.y1 + 4, ui_events.WINDOW_LBUTTON_DOWN)
            dispatch("OnKeyboard", false, key, ui_events.WINDOW_KEY_PRESSED)
        end
        local stock_left = bind_to_dik(key_bindings.kLEFT, 0)
        assert(stock_left ~= 0)
        assign("binding_left_1", DIK_keys.DIK_W)
        assert(xray_binding_edit(1,"left",1) == DIK_keys.DIK_W)
        assert(xray_binding_edit(1,"forward",0) == 0)
        assert(bind_to_dik(key_bindings.kFWD, 0) == DIK_keys.DIK_W)
        manager:UndoGroup("key_binding")
        assert(xray_binding_edit(1,"left",1) == 0)
        assign("binding_left_1", DIK_keys.DIK_K)
        assign("binding_left_0", DIK_keys.DIK_DELETE)
        assert(xray_binding_edit(1,"left",0) == 0)
        assert(xray_binding_edit(1,"left",1) == DIK_keys.DIK_K)
        manager:SaveValues("key_binding")
        manager:OptionsPostAccept()
        assert(bind_to_dik(key_bindings.kLEFT,1) == DIK_keys.DIK_K)
        dialog:HideDialog()
        menu:ShowDialog(true)
    "#,
            "@stock_key_binding_widget",
        )
        .unwrap();
    let mut restarted = xray_script::ScriptEngine::new_anomaly().unwrap();
    restarted.set_binding_profile(preferences);
    assert_eq!(restarted.gameplay_key_codes("left"), Some([0, 37]));
    let extras = path.parent().unwrap().join("extras.ltx");
    runtime.load_extras_preferences(extras.clone());
    runtime
        .execute_script(
            br#"
        local menu = debug.getregistry()['xray.engine.main_menu']
        menu:OnButton_options_clicked()
        local options = assert(menu.opt_dlg)
        assert(options:IsShown())
        local field = "video/basic/fov"
        local control = assert(options._Track[field]).ctrl
        control:SetFValue(82)
        assert(control:GetFValue() == 82)
        options:CacheValue("video/basic","fov",82,assert(options:GetOption(field)))
        options:OnButton_Accept()
    "#,
            "@stock_options_apply_fov",
        )
        .unwrap();
    assert!(runtime.step_frame().unwrap());
    assert_eq!(runtime.camera.fov_deg, 82.0);
    let mut restarted = EngineRuntime::new(EngineConfig::default(), false).unwrap();
    restarted.load_extras_preferences(extras);
    assert_eq!(restarted.camera.fov_deg, 82.0);
}

#[test]
fn stock_new_game_keyboard_reaches_edit_box_and_next_binding() {
    use xray_engine::window::WindowEvent;
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        eprintln!("XRAY_ANOMALY_ROOT is not set; skipping stock new game probe");
        return;
    };
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, false).unwrap();
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime.show_original_main_menu("-fsltx stock").unwrap();
    runtime
        .execute_script(
            br#"
        local original = CScriptXmlInit.InitEditBox
        function CScriptXmlInit:InitEditBox(path, parent)
            local w = original(self, path, parent)
            if path == 'main_dialog:input_name' then stock_name_field = w end
            return w
        end
        local original_button = CScriptXmlInit.Init3tButton
        stock_buttons = {}
        function CScriptXmlInit:Init3tButton(path, parent)
            local w = original_button(self, path, parent)
            stock_buttons[path] = w
            if path == 'main_dialog:btn_start' then stock_start_parent = parent end
            return w
        end
    "#,
            "@capture_stock_edit",
        )
        .unwrap();
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyDown { vk: 0x0d });
    runtime
        .step_frame()
        .expect("original New Game UI (UINewGame) must open cleanly");
    let import_logs = runtime.scripts.take_logs();
    assert!(
        !import_logs
            .iter()
            .any(|line| line.contains("utils_item.script:320")),
        "utils_item.script:320 should now be resolved by real weapon factory registrations: {import_logs:?}"
    );
    assert!(
        !import_logs.iter().any(|line| line.contains("utils_ui:")),
        "utils_ui should import cleanly for UINewGame: {import_logs:?}"
    );
    runtime.execute_script(br#"
        local menu = debug.getregistry()['xray.engine.main_menu']
        assert(menu and menu.new_game_dlg and menu.new_game_dlg:IsShown(), 'UINewGame did not open')
        assert(menu.new_game_dlg.selected_faction ~= nil and menu.new_game_dlg.selected_faction ~= '')
        assert(menu.new_game_dlg.selected_map ~= nil and menu.new_game_dlg.selected_map ~= '')
        assert(menu.new_game_dlg.list_map ~= nil)
        assert(menu.new_game_dlg.list_difficulty ~= nil)
        assert(menu.new_game_dlg.list_economy ~= nil)
        assert(menu.new_game_dlg.CC['inventory'] ~= nil)
        assert(menu.new_game_dlg.CC['loadout'] ~= nil)
    "#, "@verify_stock_new_game_open").unwrap();
    runtime.execute_script(br#"
        assert(stock_name_field and stock_name_field:GetText() == 'Stalker')
        local b = stock_buttons['main_dialog:btn_start']
        assert(b and b:cast_3tButton() and b:IsAutoDelete())
        assert(stock_start_parent:FindChild('btn_start') == b)
        local actual_xml = CScriptXmlInit()
        actual_xml:ParseFile('ui_mm_faction_select.xml')
        assert(b:GetWndPos().x == tonumber(actual_xml:ReadAttribute('main_dialog:btn_start', 0, 'x')))
        assert(b:GetWidth() == tonumber(actual_xml:ReadAttribute('main_dialog:btn_start', 0, 'width')))
        assert(b:GetHeight() == tonumber(actual_xml:ReadAttribute('main_dialog:btn_start', 0, 'height')))
        assert(b:WindowName() == 'btn_start')
        probe = CUIScriptWnd()
        local xml = CScriptXmlInit()
        xml:ParseFile('ui_mm_faction_select.xml')
        probe_name = xml:InitEditBox('main_dialog:input_name', probe)
        probe_name:SetText('Stalker')
        probe:ShowDialog(true)
        probe_name:CaptureFocus(true)
    "#, "@stock_edit_probe").unwrap();
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyUp { vk: 0x0d });
    runtime.step_frame().unwrap();
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyDownScan { vk: 0x11, scan: 29 });
    runtime.step_frame().unwrap();
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyDownScan { vk: 0x41, scan: 30 });
    runtime.step_frame().unwrap();
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyUpScan { vk: 0x41, scan: 30 });
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyUpScan { vk: 0x11, scan: 29 });
    runtime.step_frame().unwrap();
    for unit in "Éclair".encode_utf16() {
        runtime
            .window
            .push_synthetic_event(WindowEvent::TextInput(unit));
    }
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            "assert(probe_name:GetText() == 'Éclair', 'got ['..probe_name:GetText()..']')"
                .as_bytes(),
            "@stock_edit_input",
        )
        .unwrap();
    runtime.execute_script(br#"
        probe:HideDialog()
        local menu = debug.getregistry()['xray.engine.main_menu']
        if menu and menu.new_game_dlg then menu.new_game_dlg:HideDialog() end
        stock_owner = CUIScriptWnd()
        stock_dialog = CUIScriptWnd()
        stock_dialog.owner = stock_owner
        stock_dialog.access = true
        local xml = CScriptXmlInit()
        xml:ParseFile('ui_mm_faction_select.xml')
        back = xml:Init3tButton('main_dialog:btn_back', stock_dialog)
        stock_dialog:Register(back, 'btn_back')
        stock_dialog:AddCallback('btn_back', ui_events.BUTTON_CLICKED, ui_mm_faction_select.UINewGame.OnQuit, stock_dialog)
        stock_dialog:ShowDialog(true)
    "#, "@stock_button_probe").unwrap();
    use xray_script::{DialogEvent, UiDraw};
    let has_texture = |runtime: &mut EngineRuntime, expected: &str| {
        runtime
            .scripts
            .collect_ui_draws()
            .unwrap()
            .iter()
            .any(|d| matches!(d, UiDraw::Texture { name, .. } if name == expected))
    };
    assert!(has_texture(&mut runtime, "ui_inGame2_button_e"));
    runtime
        .execute_script(b"back:Enable(false)", "@disable_stock_button")
        .unwrap();
    assert!(has_texture(&mut runtime, "ui_inGame2_button_d"));
    runtime
        .execute_script(b"back:Enable(true)", "@enable_stock_button")
        .unwrap();
    let rect = runtime
        .scripts
        .collect_ui_draws()
        .unwrap()
        .into_iter()
        .rev()
        .find_map(|d| match d {
            UiDraw::Texture { name, rect, .. } if name == "ui_inGame2_button_e" => Some(rect),
            _ => None,
        })
        .unwrap();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    runtime
        .scripts
        .dispatch_dialog(false, DialogEvent::Mouse { x, y, message: 6 })
        .unwrap();
    assert!(has_texture(&mut runtime, "ui_inGame2_button_h"));
    runtime
        .scripts
        .dispatch_dialog(false, DialogEvent::Mouse { x, y, message: 0 })
        .unwrap();
    assert!(has_texture(&mut runtime, "ui_inGame2_button_t"));
    runtime
        .scripts
        .dispatch_dialog(false, DialogEvent::Mouse { x, y, message: 3 })
        .unwrap();
    runtime
        .execute_script(
            br#"
        assert(not stock_dialog:IsShown(), 'original OnQuit did not close the dialog')
        assert(stock_owner:IsShown(), 'original OnQuit did not reopen its owner')
    "#,
            "@stock_button_callback",
        )
        .unwrap();
}

#[test]
#[ignore = "requires XRAY_ANOMALY_ROOT pointing at an installed Anomaly 1.5.2 directory"]
fn stock_original_menu_new_game_starts_cordon_session() {
    use xray_engine::window::WindowEvent;
    let root = std::env::var_os("XRAY_ANOMALY_ROOT").expect("set XRAY_ANOMALY_ROOT");
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    let vfs = Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, false).unwrap();
    runtime.attach_title_vfs(Arc::clone(&vfs));
    runtime.show_original_main_menu("-fsltx stock").unwrap();
    // Press Enter on "New game" in the stock main menu.
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyDown { vk: 0x0d });
    runtime.step_frame().expect("open original UINewGame");
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyUp { vk: 0x0d });
    runtime.step_frame().unwrap();

    // Select Stalker faction, Rookie Village (Cordon), enter character name, and trigger OnStartGame.
    runtime
        .execute_script(
            br#"
        local menu = debug.getregistry()['xray.engine.main_menu']
        local dlg = assert(menu.new_game_dlg, 'missing new_game_dlg')
        dlg.access = true
        dlg.selected_faction = 'stalker'
        dlg:LoadMap(false)
        dlg.selected_map = 'rookie_village'
        dlg.character_name:SetText('Marked Test')
        dlg:OnStartGame()
    "#,
            "@trigger_stock_new_game_start",
        )
        .expect("UINewGame:OnStartGame must execute cleanly");
    runtime
        .step_frame()
        .expect("console start command must load Cordon and spawn the real actor");

    // Verify original menu closed, world loaded, actor created with chosen character params,
    // camera linked to actor eye height, inventory has real `wpn_pm`, and movement works.
    runtime
        .execute_script(
            b"assert(level.present() and alife() ~= nil and alife():object(0) ~= nil)",
            "@verify_live_lua_session",
        )
        .expect("Lua must observe live level and alife object 0");
    assert!(
        runtime.scripts.collect_ui_draws().unwrap().is_empty(),
        "original main menu and UINewGame must both close after StartGame (`main_menu off`)"
    );
    let c_actor = runtime
        .client_actor()
        .expect("ClientActor must be spawned from original New Game menu");
    assert!(c_actor.spawned && c_actor.is_local && c_actor.is_player);
    assert_eq!(c_actor.id, 0);
    let alife = runtime.alife.as_ref().expect("AlifeManager must be active");
    assert_eq!(alife.level_name, "l01_escape");
    let srv = alife
        .server_actor()
        .expect("ServerActor must be registered");
    assert_eq!(srv.id, 0);
    assert_eq!(srv.character_name, "Marked Test");
    assert_eq!(srv.game_vertex_id, 454);
    assert_eq!(srv.level_vertex_id, 34075);
    let (&pm_id, pm_srv) = alife
        .server_items()
        .iter()
        .find(|(_, item)| item.section == "wpn_pm")
        .expect("real ServerWeaponItem wpn_pm must be registered in ALife");
    assert_eq!(pm_srv.parent_id, 0);
    assert_eq!(pm_srv.game_vertex_id, 454);
    assert_eq!(pm_srv.level_vertex_id, 34075);
    assert!(runtime.scripts.has_server_object(pm_id).unwrap());
    assert!(runtime.scripts.has_client_object(pm_id).unwrap());
    let pm_uid = runtime
        .inventory
        .items
        .iter()
        .find(|it| it.section == "wpn_pm")
        .expect("inventory must hydrate wpn_pm from ALife")
        .uid;
    assert!(runtime.inventory.equip_item(
        pm_uid,
        xray_engine::ui_inventory::EquipmentSlot::Pistol,
        Some(&mut runtime.hud_weapon),
        None,
    ));
    assert_eq!(
        runtime
            .inventory
            .item_in_slot(xray_engine::ui_inventory::EquipmentSlot::Pistol)
            .map(|it| it.uid),
        Some(pm_uid)
    );
    assert!(runtime.inventory.unequip_slot(
        xray_engine::ui_inventory::EquipmentSlot::Pistol,
        Some(&mut runtime.hud_weapon),
        None,
    ));
    assert!(
        runtime
            .inventory
            .item_in_slot(xray_engine::ui_inventory::EquipmentSlot::Pistol)
            .is_none()
    );
    let start_pos = runtime.physics.feet_position;
    let expected_eye = start_pos[1] + runtime.physics.active_eye_height();
    assert!((runtime.camera.position[1] - expected_eye).abs() < 0.05);

    // Move forward & turn camera, verify player + server actor + camera synchronize.
    runtime.input.on_key_down(EngineInput::VK_KEY_W);
    for _ in 0..10 {
        runtime.step_frame().unwrap();
    }
    runtime.input.on_key_up(EngineInput::VK_KEY_W);
    let moved_dist = (runtime.physics.feet_position[0] - start_pos[0])
        .hypot(runtime.physics.feet_position[2] - start_pos[2]);
    assert!(
        moved_dist > 0.05,
        "player should move forward in Cordon (moved_dist={moved_dist})"
    );
    let srv_after = runtime.alife.as_ref().unwrap().server_actor().unwrap();
    assert!((srv_after.position[0] - runtime.physics.feet_position[0]).abs() < 1e-3);
    assert!((srv_after.position[2] - runtime.physics.feet_position[2]).abs() < 1e-3);

    runtime.destroy_session_entities();
    assert!(runtime.client_actor().is_none());
    assert!(runtime.alife.as_ref().unwrap().server_actor().is_none());
    assert!(!runtime.scripts.has_server_object(pm_id).unwrap());
    assert!(!runtime.scripts.has_client_object(pm_id).unwrap());
}

#[test]
fn stock_original_menu_mouse_opens_quit_confirmation() {
    use xray_engine::window::WindowEvent;
    use xray_formats::xml_ui::UiViewport;
    use xray_script::UiDraw;
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        return;
    };
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, false).unwrap();
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime.show_original_main_menu("-fsltx stock").unwrap();
    let draws = runtime.scripts.collect_ui_draws().unwrap();
    let rect = draws
        .iter()
        .find_map(|draw| match draw {
            UiDraw::Text { text, rect, .. } if text == "Exit to Windows" => Some(*rect),
            _ => None,
        })
        .expect("stock quit caption");
    let viewport = UiViewport::new(
        runtime.window.width() as f32,
        runtime.window.height() as f32,
    );
    let [x, y] = viewport.virtual_to_screen_xy([rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0]);
    runtime
        .window
        .push_synthetic_event(WindowEvent::MouseMove { x, y });
    runtime.step_frame().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(250));
    runtime.step_frame().unwrap();
    let draws = runtime.scripts.collect_ui_draws().unwrap();
    let rect = draws
        .iter()
        .find_map(|draw| match draw {
            UiDraw::Texture { name, rect, .. } if name == "ui_magnifier2" => Some(*rect),
            _ => None,
        })
        .expect("stock magnifier");
    let [x, y] = viewport.virtual_to_screen_xy([rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0]);
    runtime
        .window
        .push_synthetic_event(WindowEvent::MouseMove { x, y });
    runtime.window.push_synthetic_event(WindowEvent::MouseDown {
        button: MouseButton::Left,
    });
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            br#"
        local menu=debug.getregistry()['xray.engine.main_menu']
        assert(menu.message_box:IsShown(), 'mouse click did not open quit confirmation')
    "#,
            "@mouse_quit_confirmation",
        )
        .unwrap();
    let draws = runtime.scripts.collect_ui_draws().unwrap();
    let no = draws
        .iter()
        .find_map(|draw| match draw {
            UiDraw::Text { text, rect, .. } if text == "No" => Some(*rect),
            _ => None,
        })
        .expect("stock confirmation No button");
    let [x, y] = viewport.virtual_to_screen_xy([no[0] + no[2] / 2.0, no[1] + no[3] / 2.0]);
    runtime
        .window
        .push_synthetic_event(WindowEvent::MouseMove { x, y });
    runtime.window.push_synthetic_event(WindowEvent::MouseUp {
        button: MouseButton::Left,
    });
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            br#"
        local menu=debug.getregistry()['xray.engine.main_menu']
        assert(not menu.message_box:IsShown(), 'No did not close the confirmation')
        menu:OnButton_quit_clicked()
        assert(menu.message_box:IsShown())
    "#,
            "@mouse_cancel_confirmation",
        )
        .unwrap();
    runtime.close_original_main_menu().unwrap();
    assert!(
        runtime.scripts.collect_ui_draws().unwrap().is_empty(),
        "owned modal must close with the menu"
    );
}

#[test]
fn stock_original_menu_keyboard_navigation_opens_quit_confirmation() {
    use xray_engine::window::WindowEvent;
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        return;
    };
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, false).unwrap();
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime.show_original_main_menu("-fsltx stock").unwrap();
    runtime.execute_script(br#"
        received_keys = {}
        RegisterScriptCallback('main_menu_on_keyboard', function(k, event) table.insert(received_keys, {k,event}) end)
    "#, "@capture_keys").unwrap();
    for _ in 0..4 {
        runtime
            .window
            .push_synthetic_event(WindowEvent::KeyDown { vk: 0x28 });
        runtime.step_frame().unwrap();
        runtime
            .window
            .push_synthetic_event(WindowEvent::KeyUp { vk: 0x28 });
        runtime.step_frame().unwrap();
    }
    runtime.execute_script(br#"
        assert(#received_keys == 8, 'expected 8 events, got '..#received_keys)
        for i,event in ipairs(received_keys) do assert(event[1] == 208, 'unexpected scan '..event[1]) end
    "#, "@assert_keys").unwrap();
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyDown { vk: 0x0d });
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            br#"
        local menu=debug.getregistry()['xray.engine.main_menu']
        assert(menu.message_box:IsShown(), 'quit confirmation was not opened')
    "#,
            "@keyboard_quit_confirmation",
        )
        .unwrap();
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyUp { vk: 0x0d });
    assert!(runtime.step_frame().unwrap());
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyDown { vk: 0x0d });
    assert!(
        !runtime.step_frame().unwrap(),
        "confirming quit must stop the runtime"
    );
    runtime.close_original_main_menu().unwrap();
}

#[test]
fn stock_bootstrap_delivers_window_events_to_script_dialogs() {
    use xray_engine::window::WindowEvent;
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        return;
    };
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, false).unwrap();
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    runtime.attach_title_vfs(Arc::new(vfs));
    let report = runtime.show_original_main_menu("-fsltx stock").unwrap();
    runtime
        .execute_script(
            b"assert(main_menu.get_main_menu():GetPlayerName() == 'Stalker')",
            "@real_menu_service",
        )
        .unwrap();
    let draws = runtime.scripts.collect_ui_draws().unwrap();
    assert!(draws.iter().any(
        |draw| matches!(draw, xray_script::UiDraw::Texture { name, .. } if name == "ui_magnifier2")
    ));
    assert!(
        draws.iter().any(
            |draw| matches!(draw, xray_script::UiDraw::Text { text, .. } if text == "New game")
        )
    );
    runtime
        .execute_script(
            br#"
        local menu = debug.getregistry()['xray.engine.main_menu']
        local button = menu.shniaga:FindChild('btn_quit')
        assert(button and menu:SendMessage(button, ui_events.BUTTON_CLICKED))
        assert(menu.message_box:IsShown())
        menu.message_box:HideDialog()
    "#,
            "@stock_quit_confirmation",
        )
        .unwrap();
    assert!(runtime.step_frame().unwrap());
    runtime.close_original_main_menu().unwrap();
    assert!(runtime.scripts.collect_ui_draws().unwrap().is_empty());
    assert!(
        report
            .loaded_namespaces
            .iter()
            .any(|name| name == "ui_main_menu")
    );
    runtime
        .execute_script(
            br#"
        class "FrameDialog" (CUIScriptWnd)
        function FrameDialog:__init() super() end
        function FrameDialog:Update() self.frame=device().frame end
        function FrameDialog:OnKeyboard(k,m) self.key=k self.action=m return true end
        function FrameDialog:OnMouse(x,y,m) self.mouse=m return true end
        test_dialog=FrameDialog()
        test_dialog:ShowDialog(true)
        retained_device=device()
    "#,
            "@frame_dialog",
        )
        .unwrap();
    runtime.window.push_synthetic_event(WindowEvent::KeyDown {
        vk: EngineInput::VK_SPACE,
    });
    runtime.window.push_synthetic_event(WindowEvent::MouseDown {
        button: MouseButton::Left,
    });
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            br#"
        assert(test_dialog.frame==2 and retained_device.frame==2)
        assert(test_dialog.key==57 and test_dialog.action==10 and test_dialog.mouse==0)
        test_dialog:HideDialog()
    "#,
            "@check_frame",
        )
        .unwrap();
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            b"assert(test_dialog.frame==2 and retained_device.frame==3)",
            "@check_hidden",
        )
        .unwrap();
    runtime
        .execute_script(b"test_dialog:ShowDialog(true)", "@reopen_dialog")
        .unwrap();
    runtime
        .window
        .push_synthetic_event(WindowEvent::KeyDownScan {
            vk: 0x0d,
            scan: 0x9c,
        });
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            b"assert(test_dialog.key==156 and test_dialog.action==10)",
            "@numpad_enter_scan",
        )
        .unwrap();
    runtime.window.push_synthetic_event(WindowEvent::KeyUpScan {
        vk: 0x0d,
        scan: 0x9c,
    });
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            b"assert(test_dialog.key==156 and test_dialog.action==11); test_dialog:HideDialog()",
            "@numpad_enter_release",
        )
        .unwrap();
}

#[test]
fn xml_static_dialog_submits_and_removes_real_draws() {
    use std::fs;
    use xray_script::UiDraw;

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("xray_static_fixture_{nonce}"));
    let configs = root.join("configs");
    fs::create_dir_all(configs.join("ui")).unwrap();
    fs::create_dir(root.join("scripts")).unwrap();
    fs::create_dir(root.join("textures")).unwrap();
    fs::write(configs.join("system.ltx"), b"[system]\nvalue = 1\n").unwrap();
    fs::write(configs.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
    fs::write(root.join("scripts/_G.script"), b"fixture_loaded = true").unwrap();
    fs::write(
        configs.join("ui/welcome.xml"),
        br#"
        <ui>
            <panel x="10" y="12" width="160" height="96">
                <window_name>welcome</window_name>
                <auto_static x="8" y="6" width="60" height="36" stretch="1">
                    <texture x="0" y="0" width="4" height="4" r="128">tile</texture>
                    <texture_offset x="2" y="3"/>
                    <text font="test_caption" align="c">A</text>
                </auto_static>
            </panel>
        </ui>"#,
    )
    .unwrap();

    let mut dds = vec![0u8; 136];
    for (offset, value) in [
        (0, 0x2053_4444u32),
        (4, 124),
        (8, 0x1006),
        (12, 4),
        (16, 4),
        (76, 32),
        (80, 4),
        (84, 0x3154_5844),
    ] {
        dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    dds[128..130].copy_from_slice(&0x07e0u16.to_le_bytes());
    fs::write(root.join("textures/tile.dds"), dds).unwrap();
    fs::write(
        configs.join("fonts.ltx"),
        b"[test_caption]\ntexture = tile\n",
    )
    .unwrap();
    fs::write(
        root.join("textures/tile.ini"),
        b"[symbol_coords]\nheight = 4\n065 = 0, 0, 4\n",
    )
    .unwrap();

    let mut config = EngineConfig::default();
    config.window.width = 320;
    config.window.height = 240;
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, true).unwrap();
    let mut vfs = VirtualFileSystem::new();
    vfs.mount_loose_dir(&root);
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime.bootstrap_anomaly_scripts("").unwrap();
    runtime
        .execute_script(
            br#"
        class "Welcome" (CUIScriptWnd)
        function Welcome:__init()
            super()
            self:SetWndPos(vector2():set(30,40))
            local xml=CScriptXmlInit()
            xml:ParseFile("welcome.xml")
            self.panel=xml:InitStatic("panel",self)
            assert(rawequal(self.panel,self:FindChild("welcome")))
            assert(self:FindChild("auto_static_0"):IsAutoDelete())
            assert(xml:NodeExist("panel",0))
        end
        welcome=Welcome()
        welcome:ShowDialog(false)
    "#,
            "@welcome_fixture",
        )
        .unwrap();
    let expected = UiDraw::Texture {
        name: "tile".into(),
        rect: [50.0, 61.0, 60.0, 36.0],
        source: Some([0.0, 0.0, 4.0, 4.0]),
        color: [128.0 / 255.0, 1.0, 1.0, 1.0],
        stretch: true,
    };
    assert_eq!(
        runtime.scripts.collect_ui_draws().unwrap(),
        [
            expected,
            UiDraw::Text {
                text: "A".into(),
                font: "test_caption".into(),
                rect: [48.0, 58.0, 60.0, 36.0],
                align: xray_formats::fonts::FontAlignment::Center,
                color: [1.0; 4],
            },
        ]
    );
    runtime.step_frame().unwrap();
    assert_eq!(
        runtime
            .render_bridge
            .as_ref()
            .unwrap()
            .script_ui_draw_count(),
        2
    );
    runtime.renderer.as_mut().unwrap().wait_for_gpu().unwrap();

    runtime
        .execute_script(b"welcome.panel:Show(false)", "@hide_panel")
        .unwrap();
    runtime.step_frame().unwrap();
    assert_eq!(
        runtime
            .render_bridge
            .as_ref()
            .unwrap()
            .script_ui_draw_count(),
        0
    );
    runtime
        .execute_script(
            b"welcome:HideDialog() welcome=nil collectgarbage('collect')",
            "@close_welcome",
        )
        .unwrap();
    assert!(runtime.scripts.collect_ui_draws().unwrap().is_empty());
    drop(runtime);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn mm_shniaga_submits_textures_text_interactions_and_hides_in_dx12() {
    use std::fs;
    use xray_script::UiDraw;

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("xray_shniaga_fixture_{nonce}"));
    let configs = root.join("configs");
    let ui = configs.join("ui");
    let textures_descr = ui.join("textures_descr");
    let text_eng = configs.join("text/eng");
    fs::create_dir_all(&textures_descr).unwrap();
    fs::create_dir_all(&text_eng).unwrap();
    fs::create_dir(root.join("scripts")).unwrap();
    fs::create_dir_all(root.join("textures/ui")).unwrap();
    fs::write(
        configs.join("system.ltx"),
        b"[string_table]\nlanguage = eng\n",
    )
    .unwrap();
    fs::write(configs.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
    fs::write(root.join("scripts/_G.script"), b"fixture_loaded = true").unwrap();
    fs::write(
        text_eng.join("ui_st_mm.xml"),
        br#"<string_table>
            <string id="ui_mm_newgame"><text>New game</text></string>
            <string id="ui_mm_options_n"><text>Settings</text></string>
            <string id="ui_mm_quit2windows"><text>Exit to Windows</text></string>
        </string_table>"#,
    )
    .unwrap();
    fs::write(
        textures_descr.join("ui_shniaga.xml"),
        br#"<w>
            <file name="ui\ui_actor_main_menu">
                <texture id="ui_inGame2_slider" x="0" y="0" width="4" height="4" />
            </file>
            <file name="ui\ui_magnifier2">
                <texture id="ui_magnifier2" x="0" y="0" width="4" height="4" />
            </file>
        </w>"#,
    )
    .unwrap();
    fs::write(
        ui.join("ui_mm_main.xml"),
        br#"<ui>
            <shniaga_wnd x="400" y="419" width="392" height="280">
                <buttons_region x="8" y="0" width="220" height="380" always_show_scroll="false" vert_interval="4"/>
                <shniaga x="7" y="-20" width="219" height="61" stretch="1">
                    <texture>ui_inGame2_slider</texture>
                    <magnifire x="27" y="18" width="162" height="24" stretch="1">
                        <texture>ui_magnifier2</texture>
                        <y_offset>1</y_offset>
                    </magnifire>
                </shniaga>
            </shniaga_wnd>
            <button h="24"/>
            <menu_main btn_height="34" font="graffiti19" a="255" r="240" g="240" b="240">
                <btn name="btn_newgame" caption="ui_mm_newgame"/>
                <btn name="btn_options" caption="ui_mm_options_n"/>
                <btn name="btn_quit" caption="ui_mm_quit2windows"/>
            </menu_main>
        </ui>"#,
    )
    .unwrap();

    let mut dds = vec![0u8; 136];
    for (offset, value) in [
        (0, 0x2053_4444u32),
        (4, 124),
        (8, 0x1006),
        (12, 4),
        (16, 4),
        (76, 32),
        (80, 4),
        (84, 0x3154_5844),
    ] {
        dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    dds[128..130].copy_from_slice(&0x07e0u16.to_le_bytes());
    fs::write(root.join("textures/ui/ui_actor_main_menu.dds"), &dds).unwrap();
    fs::write(root.join("textures/ui/ui_magnifier2.dds"), &dds).unwrap();
    fs::write(root.join("textures/font_g19.dds"), &dds).unwrap();
    fs::write(
        configs.join("fonts.ltx"),
        b"[ui_font_graffiti19_russian]\ntexture = font_g19\n",
    )
    .unwrap();
    fs::write(
        root.join("textures/font_g19.ini"),
        b"[symbol_coords]\nheight = 4\n032 = 0, 0, 2\n069 = 0, 0, 4\n071 = 0, 0, 4\n078 = 0, 0, 4\n083 = 0, 0, 4\n087 = 0, 0, 4\n097 = 0, 0, 4\n100 = 0, 0, 4\n101 = 0, 0, 4\n103 = 0, 0, 4\n105 = 0, 0, 4\n109 = 0, 0, 4\n110 = 0, 0, 4\n111 = 0, 0, 4\n115 = 0, 0, 4\n116 = 0, 0, 4\n119 = 0, 0, 4\n120 = 0, 0, 4\n",
    )
    .unwrap();

    let mut config = EngineConfig::default();
    config.window.width = 1280;
    config.window.height = 720;
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, true).unwrap();
    let mut vfs = VirtualFileSystem::new();
    vfs.mount_loose_dir(&root);
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime.bootstrap_anomaly_scripts("").unwrap();
    runtime
        .execute_script(
            br#"
        class "ShniagaMenu" (CUIScriptWnd)
        function ShniagaMenu:__init()
            super()
            self:SetWndRect(Frect():set(0, 0, 1024, 768))
            local xml = CScriptXmlInit()
            xml:ParseFile("ui_mm_main.xml")
            self.shniaga = xml:InitMMShniaga("shniaga_wnd", self)
            self.selected_action = nil
            self:AddCallback("btn_options", ui_events.BUTTON_CLICKED, function(o) o.selected_action = "options" end, self)
        end
        shniaga_menu = ShniagaMenu()
        shniaga_menu:ShowDialog(false)
    "#,
            "@shniaga_dx12",
        )
        .unwrap();

    let draws = runtime.scripts.collect_ui_draws().unwrap();
    assert_eq!(draws.len(), 5);
    assert!(matches!(&draws[0], UiDraw::Text { text, .. } if text == "New game"));
    assert!(matches!(&draws[1], UiDraw::Text { text, .. } if text == "Settings"));
    assert!(matches!(&draws[2], UiDraw::Text { text, .. } if text == "Exit to Windows"));
    assert!(matches!(&draws[3], UiDraw::Texture { name, .. } if name == "ui_inGame2_slider"));
    assert!(matches!(&draws[4], UiDraw::Texture { name, .. } if name == "ui_magnifier2"));

    runtime.step_frame().unwrap();
    assert_eq!(
        runtime
            .render_bridge
            .as_ref()
            .unwrap()
            .script_ui_draw_count(),
        5
    );
    runtime.renderer.as_mut().unwrap().wait_for_gpu().unwrap();

    // Move pointer in physical 1280x720 coordinates onto btn_options (virtual x=500, y=462),
    // wait for slider animation, then left-click to trigger the callback.
    let sx = 500.0 * (1280.0 / 1024.0);
    let sy = 462.0 * (720.0 / 768.0);
    runtime
        .window
        .push_synthetic_event(xray_engine::window::WindowEvent::MouseMove { x: sx, y: sy });
    runtime.step_frame().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(120));
    runtime.step_frame().unwrap();
    runtime
        .window
        .push_synthetic_event(xray_engine::window::WindowEvent::MouseDown {
            button: MouseButton::Left,
        });
    runtime.step_frame().unwrap();
    runtime
        .execute_script(
            b"assert(shniaga_menu.selected_action == 'options'); shniaga_menu.shniaga:Show(false)",
            "@verify_click_and_hide",
        )
        .unwrap();
    runtime.step_frame().unwrap();
    assert_eq!(
        runtime
            .render_bridge
            .as_ref()
            .unwrap()
            .script_ui_draw_count(),
        0
    );
    runtime
        .execute_script(
            b"shniaga_menu:HideDialog() shniaga_menu = nil collectgarbage('collect')",
            "@close_shniaga_dx12",
        )
        .unwrap();
    assert!(runtime.scripts.collect_ui_draws().unwrap().is_empty());
    drop(runtime);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stock_anomaly_mm_shniaga_loads_vfs_resources_and_submits_dx12_draws() {
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        eprintln!("XRAY_ANOMALY_ROOT is not set; skipping Anomaly DX12 InitMMShniaga probe");
        return;
    };
    let mut config = EngineConfig::default();
    config.window.width = 1280;
    config.window.height = 720;
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, true).unwrap();
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    runtime.attach_title_vfs(Arc::new(vfs));
    runtime.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    runtime
        .execute_script(
            br#"
        class "StockMenuSlice" (CUIScriptWnd)
        function StockMenuSlice:__init()
            super()
            self:SetWndRect(Frect():set(0, 0, 1024, 768))
            local xml = CScriptXmlInit()
            xml:ParseFile("ui_mm_main.xml")
            xml:InitStatic("background", self)
            self.shniaga = xml:InitMMShniaga("shniaga_wnd", self)
        end
        stock_menu_slice = StockMenuSlice()
        stock_menu_slice:ShowDialog(false)
    "#,
            "@stock_menu_slice_dx12",
        )
        .unwrap();
    let draws = runtime.scripts.collect_ui_draws().unwrap();
    assert_eq!(draws.len(), 10);
    runtime.step_frame().unwrap();
    assert_eq!(
        runtime
            .render_bridge
            .as_ref()
            .unwrap()
            .script_ui_draw_count(),
        10
    );
    runtime.renderer.as_mut().unwrap().wait_for_gpu().unwrap();

    runtime
        .execute_script(
            b"stock_menu_slice.shniaga:Show(false)",
            "@hide_stock_shniaga",
        )
        .unwrap();
    runtime.step_frame().unwrap();
    assert_eq!(
        runtime
            .render_bridge
            .as_ref()
            .unwrap()
            .script_ui_draw_count(),
        3
    );
    runtime
        .execute_script(
            b"stock_menu_slice:HideDialog() stock_menu_slice = nil collectgarbage('collect')",
            "@close_stock_menu_slice",
        )
        .unwrap();
    runtime.step_frame().unwrap();
    assert_eq!(
        runtime
            .render_bridge
            .as_ref()
            .unwrap()
            .script_ui_draw_count(),
        0
    );
}
