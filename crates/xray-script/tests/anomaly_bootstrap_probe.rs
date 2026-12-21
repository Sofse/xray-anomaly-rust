#[path = "../../test_support/stock_overlay.rs"]
mod stock_overlay;

use std::sync::Arc;

use xray_script::ScriptEngine;
use xray_vfs::VirtualFileSystem;

#[test]
fn inspect_stock_anomaly_bootstrap_inputs() {
    let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
        eprintln!("XRAY_ANOMALY_ROOT is not set; skipping installed-game bootstrap probe");
        return;
    };
    let stock = VirtualFileSystem::mount_game_root(&root).expect("mount Anomaly game root");
    let path = "configs/axr_options.ltx";
    let original = stock.read_bytes(path).unwrap();
    let original_source = stock.resolve(path).unwrap();
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(&root).unwrap();
    let vfs = Arc::new(vfs);
    let mut scripts = ScriptEngine::new_anomaly().expect("initialize Anomaly LuaJIT");
    scripts.set_viewport(1920, 1080);
    scripts.attach_vfs(Arc::clone(&vfs));
    let report = scripts
        .bootstrap_anomaly("-fsltx stock")
        .expect("run ordered Anomaly script bootstrap");

    for (name, seconds) in [("xray_probe_old.scop", 1000), ("xray_probe_new.scop", 2000)] {
        vfs.write_mounted_file(&format!("$app_data_root$/savedgames/{name}"), b"fixture")
            .unwrap();
        let xray_vfs::VfsSource::LooseFile(path) =
            vfs.resolve(&format!("savedgames/{name}")).unwrap()
        else {
            panic!("expected a loose save fixture");
        };
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(
                std::fs::FileTimes::new()
                    .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds)),
            )
            .unwrap();
    }
    scripts
        .execute(
            br#"
        local flags = bit_or(FS.FS_ListFiles, FS.FS_RootOnly)
        local result = getFS():file_list_open_ex("$game_saves$", flags, "xray_probe_new.scop")
        assert(result:Size() == 1 and result:GetAt(0):NameFull() == "xray_probe_new.scop")
        assert(result:GetAt(1) == nil)
        local saves = getFS():file_list_open_ex("$game_saves$", flags, "*.scop")
        saves:Sort(FS.FS_sort_by_modif_down)
        local newer, older
        for index = 0, saves:Size() - 1 do
            local name = saves:GetAt(index):NameFull()
            if name == "xray_probe_new.scop" then newer = index end
            if name == "xray_probe_old.scop" then older = index end
        end
        assert(newer and older and newer < older)
    "#,
            "@verify_stock_save_list.script",
        )
        .unwrap();

    eprintln!("{:#?}", report.namespace_failures);
    assert_eq!(report.executed_registrators, report.class_registrators);
    assert_eq!(report.common_scripts, ["_G"]);
    assert_eq!(
        report.class_registrators,
        ["class_registrator.register", "game_registrator.register"]
    );
    for namespace in [
        "_G",
        "class_registrator",
        "game_registrator",
        "ui_main_menu",
        "ui_options",
        "utils_xml",
        "axr_main",
    ] {
        assert!(
            report
                .loaded_namespaces
                .iter()
                .any(|loaded| loaded == namespace),
            "expected stock namespace {namespace:?}; got {:?}",
            report.loaded_namespaces
        );
    }
    assert!(report.object_factory_ids_complete);
    // All 18 stock weapon creator pairs (including `wpn_pm_s` and `wpn_auto_shotgun_s`) and
    // `script_actor` (`S_ACTOR`) are now registered through the real client/server factory path.
    assert!(
        report
            .factory_entries
            .iter()
            .any(|(_, name)| name == "script_actor")
    );
    assert!(
        report
            .factory_entries
            .iter()
            .any(|(id, _)| id == "S_ACTOR ")
    );
    assert!(
        report
            .factory_entries
            .iter()
            .any(|(_, name)| name == "wpn_pm_s")
    );
    assert!(
        report
            .factory_entries
            .iter()
            .any(|(_, name)| name == "wpn_auto_shotgun_s")
    );
    assert!(
        report
            .factory_entries
            .iter()
            .any(|(id, _)| id == "WP_ASHTG")
    );
    for namespace in ["game_registrator", "smart_terrain", "se_stalker"] {
        assert!(
            report
                .loaded_namespaces
                .iter()
                .any(|name| name == namespace)
        );
    }
    assert_eq!(
        report.missing_object_factory_classes[0],
        "Cannot register class ce_smart_zone"
    );
    assert!(
        !report
            .namespace_failures
            .iter()
            .any(|diagnostic| { diagnostic.starts_with("sim_squad_scripted:") })
    );
    assert!(
        report
            .loaded_namespaces
            .iter()
            .any(|name| name == "sim_squad_scripted")
    );
    assert!(
        report
            .factory_entries
            .iter()
            .any(|(id, name)| { id == "ON_OFF_S" && name == "online_offline_group_s" })
    );
    assert!(
        report
            .globals_before_scripts
            .iter()
            .any(|export| { export.starts_with("cse_alife_online_offline_group:") })
    );
    for (id, label) in [
        ("SMRTTRRN", "smart_terrain"),
        ("AI_STL_S", "script_stalker"),
    ] {
        assert!(
            report
                .factory_entries
                .iter()
                .any(|(key, name)| key == id && name == label)
        );
    }
    assert!(
        report
            .loaded_namespaces
            .iter()
            .any(|name| name == "se_monster")
    );
    for (class, section) in [
        ("SM_DOG_S", "dog_weak"),
        ("SM_BOARW", "boar_normal"),
        ("SM_FLESH", "flesh_01a_weak"),
    ] {
        assert!(scripts.has_factory_class(class));
        let cls = scripts.create_server_object(class, section, 246).unwrap();
        scripts
            .sync_server_object(246, 246, u16::MAX, cls, section, [0.; 3], [0.; 3])
            .unwrap();
        scripts
            .execute(
                br#"
            local n=debug.getregistry()["xray.engine.server_objects"][246]
            assert(n.id==246 and n.group_id==65535 and n:smart_terrain_id()==65535)
            n:on_before_register()
            n:on_register()
            assert(not n:brain().independent_tasks and db.offline_objects[246])
            n:on_unregister()
            assert(not db.offline_objects[246])
        "#,
                "@stock_monster.script",
            )
            .unwrap();
        assert!(scripts.destroy_server_object(246).unwrap());
    }
    let squad = 248;
    let section = "monolith_sim_squad_novice";
    scripts
        .create_server_object("ON_OFF_S", section, squad)
        .expect("construct stock scripted squad through the registered factory");
    scripts
        .sync_server_object(
            squad,
            squad,
            u16::MAX,
            scripts.script_clsid_index("ON_OFF_S").unwrap(),
            section,
            [0.; 3],
            [0.; 3],
        )
        .unwrap();
    scripts.set_alife_active(true);
    scripts
        .execute(
            br#"
        local group = alife_object(248)
        assert(group == debug.getregistry()['xray.engine.server_objects'][248])
        assert(alife():object(65535) == nil and alife():object(247) == nil)
        assert(group.id == 248 and group:section_name() == 'monolith_sim_squad_novice')
        assert(group.player_id == 'monolith', group.player_id)
        assert(group:npc_count() == 0 and group:commander_id() == 65535)
        assert(not group:used_ai_locations())
        for member in group:squad_members() do error(member.id) end
    "#,
            "@verify_stock_squad_factory.script",
        )
        .unwrap();
    scripts.register_server_squad(squad).unwrap();
    scripts
        .execute(
            b"assert(sim_board.get_sim_board().squads[248])",
            "@test_stock_sim_board.script",
        )
        .unwrap();
    let mut group_state = xray_formats::spawns::AlifeOnlineOfflineGroupState {
        alife: xray_formats::spawns::AlifeObjectState {
            game_vertex_id: 0,
            distance: 0.,
            direct_control: true,
            level_vertex_id: 0,
            flags: 0,
            custom_data: String::new(),
            story_id: u32::MAX,
            spawn_story_id: u32::MAX,
            subclass_payload: Vec::new(),
        },
        member_ids: vec![402, 317],
        trailing: Vec::new(),
    };
    scripts.sync_server_squad(squad, &group_state).unwrap();
    scripts
        .execute(
            br#"
        local group = debug.getregistry()['xray.engine.server_objects'][248]
        assert(group:npc_count() == 2 and group:commander_id() == 317)
        assert(group:used_ai_locations())
        local ids = {}
        for member in group:squad_members() do ids[#ids+1] = member.id end
        assert(ids[1] == 317 and ids[2] == 402 and ids[3] == nil)
    "#,
            "@verify_stock_squad_members.script",
        )
        .unwrap();
    group_state.member_ids.clear();
    scripts.sync_server_squad(squad, &group_state).unwrap();
    scripts.execute(br#"
        local group = debug.getregistry()['xray.engine.server_objects'][248]
        assert(group:npc_count() == 0 and group:commander_id() == 65535 and not group:used_ai_locations())
    "#, "@verify_stock_squad_members_removed.script").unwrap();
    scripts.unregister_server_squad(squad).unwrap();
    assert!(scripts.destroy_server_object(squad).unwrap());
    scripts
        .execute(
            b"assert(alife_object(248) == nil and sim_board.get_sim_board().squads[248] == nil)",
            "@verify_stock_squad_lookup_after_release.script",
        )
        .unwrap();
    scripts.set_alife_active(false);
    let destination = vfs.update_path("$game_config$", "axr_options.ltx").unwrap();
    let written = std::fs::read(&destination).expect("bootstrap persists options in the overlay");
    assert_eq!(vfs.read_bytes(path).unwrap(), written);
    assert!(
        report
            .trace
            .iter()
            .any(|line| line == r"ini saved $game_data$\configs\axr_options.ltx")
    );
    let options = xray_formats::vfs_bridge::load_ltx_tree_from_vfs(&vfs, path, &[]).unwrap();
    assert_eq!(options.read_str("temp", "rspec_default"), Some("true"));
    let stock_after = VirtualFileSystem::mount_game_root(root).unwrap();
    assert_eq!(stock_after.resolve(path).unwrap(), original_source);
    assert_eq!(stock_after.read_bytes(path).unwrap(), original);
    assert_eq!(report.rejected_commands.len(), 48);
    assert!(
        report
            .trace
            .iter()
            .any(|line| line.starts_with("unsupported ")
                && line.ends_with("rspec_default.ltx:1 ai_use_torch_dynamic_lights on"))
    );
    assert!(
        report
            .console_commands
            .iter()
            .any(|command| command == "texture_lod 2")
    );
    assert!(
        !report
            .console_commands
            .iter()
            .any(|command| command.starts_with("ai_use_torch_dynamic_lights"))
    );
    assert_eq!(
        report.rejected_commands.first().unwrap(),
        "ai_use_torch_dynamic_lights on"
    );
    assert!(
        report
            .globals_before_scripts
            .contains(&"getFS:function".to_string())
    );
    assert!(
        !report
            .globals_before_scripts
            .iter()
            .any(|e| e.starts_with("ce_smart_zone:"))
    );
    use xray_script::EngineCommand::*;
    assert_eq!(
        scripts.take_engine_commands(),
        vec![
            Sun(true),
            VolumetricShafts(true),
            GrassDensity(0.55),
            GrassRadius(100),
            GeometryLod(1.0),
            VisibilityScale(1.0),
            TextureLod(2)
        ]
    );
    assert_eq!(
        report.factory_entries.len(),
        xray_script::BUILTIN_SCRIPT_CLSIDS.len() + report.registered_script_classes
    );
    assert_eq!(
        report.loaded_namespaces.iter().any(|n| n == "ui_main_menu"),
        report.factory_entries.iter().any(|(_, n)| n == "main_menu")
    );
    assert!(
        report
            .console_commands
            .iter()
            .any(|command| command == "r__clear_models_on_unload 0")
    );
    assert!(
        report
            .factory_entries
            .iter()
            .any(|(_, name)| name == "script_actor"),
        "S_ACTOR / script_actor should now be registered via CActor and se_actor.se_actor"
    );
    scripts
        .create_client_object("S_ACTOR", 0)
        .expect("create CActor via registered ObjectFactory creator");
    scripts
        .create_server_object("S_ACTOR", "actor", 0)
        .expect("create se_actor.se_actor via registered ObjectFactory creator");
    scripts
        .create_client_object("WP_PM", 1)
        .expect("create CWeaponPM via registered ObjectFactory creator");
    scripts
        .create_server_object("WP_PM", "wpn_pm", 1)
        .expect("create se_weapon_magazined via registered ObjectFactory creator");
    assert!(scripts.has_client_object(0).unwrap());
    assert!(scripts.has_server_object(0).unwrap());
    assert!(scripts.has_client_object(1).unwrap());
    assert!(scripts.has_server_object(1).unwrap());
    scripts
        .execute(
            br#"
                local reg = debug.getregistry()
                local c_actor = reg['xray.engine.client_objects'][0]
                local s_actor = reg['xray.engine.server_objects'][0]
                assert(c_actor:conditions() ~= nil)
                assert(s_actor:section_name() == 'actor')
                assert(s_actor:clsid() == clsid.script_actor)
                local s_wpn = reg['xray.engine.server_objects'][1]
                assert(s_wpn:section_name() == 'wpn_pm')
                assert(s_wpn:clsid() == clsid.wpn_pm_s)
            "#,
            "@stock_factory_actor_and_pm_assertions.script",
        )
        .expect("verify real factory-created CActor, se_actor, CWeaponPM and se_weapon_magazined");
    assert!(scripts.destroy_client_object(1).unwrap());
    assert!(scripts.destroy_server_object(1).unwrap());
    assert!(scripts.destroy_client_object(0).unwrap());
    assert!(scripts.destroy_server_object(0).unwrap());
    assert!(!scripts.has_client_object(0).unwrap());
    assert!(!scripts.has_server_object(0).unwrap());

    scripts
        .execute(
            br#"
                for i=1,3 do
                    local t = {}
                    for j=1,1000 do t[j]=tostring(j) end
                    collectgarbage("collect")
                    for k,v in pairs(clsid_table) do assert(clsid[k]==v,k) end
                end
                assert(GetARGB(255,255,255,255)==-1)
                local c=ClrSetR(ClrSetG(ClrSetB(ClrSetA(0,128),257),2),3)
                assert(ClrGetA(c)==128 and ClrGetB(c)==1 and ClrGetG(c)==2 and ClrGetR(c)==3)
                assert(type(ui_main_menu.main_menu.__init)=="function")
                assert(utils_xml.is_widescreen())
                local xml=CScriptXmlInit()
                xml:ParseFile("ui_mm_main.xml")
                assert(xml:NodeExist("background",0) and xml:NodeExist("shniaga_wnd",0))
                assert(xml:NavigateToNode("background",0))
                xml:NavigateToRoot()
                assert(xml:NodeExist("static_version",0))
                retained_device=device()
                local loc=ini_file_ex("localization.ltx",true)
                assert(loc.ini:section_exist("string_table"))
                assert(type(lfs) == "table")
                assert(type(marshal) == "table")
                assert(type(clsid_table) == "table")
                assert(clsid_table.actor ~= nil)
                assert(clsid_table.level ~= nil)
                assert(VEC_ZERO.x == 0 and VEC_ZERO.y == 0 and VEC_ZERO.z == 0)
                local year, month, day, hour, minute, second, millis = game.CTime():get()
                assert(year == 1 and month == 1 and day == 1)
                assert(hour == 0 and minute == 0 and second == 0 and millis == 0)
            "#,
            "@stock_anomaly_bootstrap_assertions.script",
        )
        .expect("verify stock bootstrap globals and extension tables");

    scripts
        .execute(
            br#"
                message_box_probe = CUIMessageBoxEx()
                assert(not message_box_probe:IsShown())
                message_box_probe:InitMessageBox("message_box_confirm_load_save")
                local message_box_xml = CScriptXmlInit()
                message_box_xml:ParseFile("message_box.xml")
                local message_box_width = tonumber(message_box_xml:ReadAttribute("message_box_confirm_load_save", 0, "width"))
                local message_box_height = tonumber(message_box_xml:ReadAttribute("message_box_confirm_load_save", 0, "height"))
                assert(
                    message_box_probe:GetWidth() == message_box_width
                        and message_box_probe:GetHeight() == message_box_height,
                    "message box size differs from its stock XML template"
                )
                assert(message_box_probe:FindChild("button_yes") ~= nil)
                assert(message_box_probe:FindChild("button_no") ~= nil)
                message_box_probe:SetText("ui_st_load_game_confirm")
                assert(message_box_probe:GetHost() == nil)
                assert(message_box_probe:GetPassword() == nil)
                message_box_probe_target = CUIScriptWnd()
                message_box_probe_target.received = nil
                message_box_probe_target:AddCallback(
                    "message_box_probe",
                    ui_events.MESSAGE_BOX_YES_CLICKED,
                    function(target)
                        target.received = "yes"
                        target.hidden = not message_box_probe:IsShown()
                    end,
                    message_box_probe_target
                )
                message_box_probe_target:AddCallback(
                    "message_box_probe",
                    ui_events.MESSAGE_BOX_NO_CLICKED,
                    function(target)
                        target.received = "no"
                        target.hidden = not message_box_probe:IsShown()
                    end,
                    message_box_probe_target
                )
                message_box_probe_target:AddCallback(
                    "message_box_probe",
                    ui_events.MESSAGE_BOX_QUIT_WIN_CLICKED,
                    function(target)
                        target.received = "quit_win"
                        target.hidden = not message_box_probe:IsShown()
                    end,
                    message_box_probe_target
                )
                message_box_probe_target:AddCallback(
                    "message_box_probe",
                    ui_events.MESSAGE_BOX_QUIT_GAME_CLICKED,
                    function(target)
                        target.received = "quit_game"
                        target.hidden = not message_box_probe:IsShown()
                    end,
                    message_box_probe_target
                )
                message_box_probe_target:Register(message_box_probe, "message_box_probe")
                message_box_probe:ShowDialog(true)
                assert(message_box_probe:IsShown())
            "#,
            "@stock_message_box_probe.script",
        )
        .unwrap();
    let message_box_draws = scripts.collect_ui_draws().unwrap();
    assert!(
        message_box_draws.iter().any(
            |draw| matches!(draw, xray_script::UiDraw::Texture { name, .. } if name == "ui_inGame2_message_box")
        ),
        "message box template should render its background"
    );
    scripts
        .dispatch_dialog(
            false,
            xray_script::DialogEvent::Key {
                scan: 28,
                down: true,
            },
        )
        .unwrap();
    scripts
        .execute(
            br#"
                assert(message_box_probe_target.received == "yes")
                assert(message_box_probe_target.hidden)
                assert(not message_box_probe:IsShown())
                message_box_probe:InitMessageBox("message_box_confirm_load_save")
                message_box_probe_target.received = nil
                message_box_probe:ShowDialog(true)
                assert(message_box_probe:OnMouse(520, 475, ui_events.WINDOW_LBUTTON_UP))
                assert(message_box_probe_target.received == "no")
                assert(message_box_probe_target.hidden)
                assert(not message_box_probe:IsShown())
                message_box_probe:InitMessageBox("message_box_quit_windows")
                message_box_probe_target.received = nil
                message_box_probe:ShowDialog(true)
                local yes = message_box_probe:FindChild("button_yes")
                local yes_pos = yes:GetWndPos()
                local box_pos = message_box_probe:GetWndPos()
                assert(message_box_probe:OnMouse(
                    box_pos.x + yes_pos.x + yes:GetWidth() / 2,
                    box_pos.y + yes_pos.y + yes:GetHeight() / 2,
                    ui_events.WINDOW_LBUTTON_UP
                ))
                assert(message_box_probe_target.received == "quit_win")
                assert(message_box_probe_target.hidden)
                message_box_probe:InitMessageBox("message_box_quit_game")
                message_box_probe_target.received = nil
                message_box_probe:ShowDialog(true)
                yes = message_box_probe:FindChild("button_yes")
                yes_pos = yes:GetWndPos()
                box_pos = message_box_probe:GetWndPos()
                assert(message_box_probe:OnMouse(
                    box_pos.x + yes_pos.x + yes:GetWidth() / 2,
                    box_pos.y + yes_pos.y + yes:GetHeight() / 2,
                    ui_events.WINDOW_LBUTTON_UP
                ))
                assert(message_box_probe_target.received == "quit_game")
                assert(message_box_probe_target.hidden)
                local weak = setmetatable({message_box_probe}, {__mode="v"})
                message_box_probe = nil
                message_box_probe_target = nil
                collectgarbage("collect")
                collectgarbage("collect")
                assert(weak[1] == nil)
            "#,
            "@stock_message_box_cleanup.script",
        )
        .unwrap();
    assert!(scripts.collect_ui_draws().unwrap().is_empty());

    scripts
        .execute(
            b"assert(not level.present() and main_menu.get_main_menu() == nil)",
            "@stock_title_level_state",
        )
        .unwrap();
    let menu_owner = Arc::new(xray_script::MainMenuService::default());
    scripts.attach_main_menu(&menu_owner);
    scripts
        .probe_client_constructor("MAIN_MNU")
        .expect("stock MAIN_MNU _construct must complete");
    scripts
        .execute(
            br#"
                stock_main_menu = ui_main_menu.main_menu()
                assert(stock_main_menu.message_box ~= nil)
                assert(stock_main_menu.shniaga:cast_MMShniaga() ~= nil, "main menu shniaga missing")
                assert(stock_main_menu.msg_wnd_text ~= nil)
                stock_main_menu.message_box:InitMessageBox("message_box_confirm_load_save")
                assert(stock_main_menu.message_box:FindChild("button_yes") ~= nil)
                assert(stock_main_menu.message_box:FindChild("button_no") ~= nil)
                stock_main_menu.message_box:ShowDialog(true)
                assert(stock_main_menu.message_box:IsShown())
                stock_main_menu.message_box:HideDialog()
                stock_main_menu:Show(true)
                stock_main_menu:ShowDialog(true)
                assert(stock_main_menu:IsShown(), "MAIN_MNU was not visible")
                assert(stock_main_menu.shniaga:IsShown(), "MAIN_MNU shniaga was not visible")
            "#,
            "@stock_main_menu_completion.script",
        )
        .unwrap();
    let main_menu_draws = scripts.collect_ui_draws().unwrap();
    assert!(
        main_menu_draws
            .iter()
            .any(|draw| matches!(draw, xray_script::UiDraw::Texture { name, .. } if name == "ui_magnifier2")),
        "constructed stock MAIN_MNU should submit its menu texture draws"
    );
    assert!(
        main_menu_draws.iter().any(
            |draw| matches!(draw, xray_script::UiDraw::Text { text, .. } if text == "New game")
        ),
        "constructed stock MAIN_MNU should draw its localized menu labels"
    );
    scripts
        .execute(
            b"stock_main_menu:HideDialog(); stock_main_menu=nil; collectgarbage('collect'); collectgarbage('collect')",
            "@stock_main_menu_cleanup.script",
        )
        .unwrap();
    scripts
        .execute(
            br#"
                class "StockShniagaProbe" (CUIScriptWnd)
                function StockShniagaProbe:__init()
                    super()
                    self:SetWndRect(Frect():set(0, 0, 1024, 768))
                    local xml = CScriptXmlInit()
                    xml:ParseFile("ui_mm_main.xml")
                    xml:InitStatic("background", self)
                    self.shniaga = xml:InitMMShniaga("shniaga_wnd", self)
                    self.clicked = nil
                    self:AddCallback("btn_options", ui_events.BUTTON_CLICKED, function(o) o.clicked = "btn_options" end, self)
                end
                stock_shniaga = StockShniagaProbe()
                assert(stock_shniaga.shniaga:cast_MMShniaga() ~= nil)
                assert(stock_shniaga.shniaga:GetWidth() == 392 and stock_shniaga.shniaga:GetHeight() == 280)
                assert(stock_shniaga.shniaga:FindChild("btn_newgame") ~= nil)
                assert(stock_shniaga.shniaga:FindChild("btn_load") ~= nil)
                assert(stock_shniaga.shniaga:FindChild("btn_lastsave") ~= nil)
                assert(stock_shniaga.shniaga:FindChild("btn_options") ~= nil)
                assert(stock_shniaga.shniaga:FindChild("btn_quit") ~= nil)
                stock_shniaga:ShowDialog(false)
            "#,
            "@stock_shniaga_probe.script",
        )
        .unwrap();
    let draws = scripts.collect_ui_draws().unwrap();
    assert!(
        draws.iter().any(|d| matches!(d, xray_script::UiDraw::Texture { name, .. } if name == "ui_inGame2_slider")),
        "expected ui_inGame2_slider texture draw from stock ui_mm_main.xml"
    );
    assert!(
        draws.iter().any(
            |d| matches!(d, xray_script::UiDraw::Texture { name, .. } if name == "ui_magnifier2")
        ),
        "expected ui_magnifier2 texture draw from stock ui_mm_main.xml"
    );
    for expected_label in [
        "New game",
        "Load game",
        "Last save",
        "Settings",
        "Exit to Windows",
    ] {
        assert!(
            draws.iter().any(
                |d| matches!(d, xray_script::UiDraw::Text { text, .. } if text == expected_label)
            ),
            "expected localized stock button {expected_label:?} in draws"
        );
    }
    for _ in 0..3 {
        scripts
            .dispatch_dialog(
                false,
                xray_script::DialogEvent::Key {
                    scan: 208,
                    down: true,
                },
            )
            .unwrap();
    }
    scripts
        .dispatch_dialog(
            false,
            xray_script::DialogEvent::Key {
                scan: 28,
                down: true,
            },
        )
        .unwrap();
    scripts
        .execute(
            br#"
                assert(stock_shniaga.clicked == "btn_options")
                stock_shniaga:HideDialog()
                stock_shniaga = nil
            "#,
            "@stock_shniaga_cleanup.script",
        )
        .unwrap();
    assert!(scripts.collect_ui_draws().unwrap().is_empty());
    scripts.set_viewport(1024, 768);
    scripts
        .execute(
            b"assert(retained_device.width==1024 and not utils_xml.is_widescreen())",
            "@resize",
        )
        .unwrap();
    assert!(scripts.bootstrap_anomaly("-fsltx stock").is_err());
    eprintln!(
        "rejected preset commands={}",
        report.rejected_commands.len()
    );
    eprintln!(
        "ordered bootstrap reached common scripts; loaded={:?}, valid script classes={}, missing native classes={}",
        report.loaded_namespaces,
        report.registered_script_classes,
        report.missing_object_factory_classes.len()
    );
}
