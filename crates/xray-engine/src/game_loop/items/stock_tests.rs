use super::*;
use crate::{MouseButton, ui_inventory::EquipmentSlot};
#[path = "../../../../test_support/stock_overlay.rs"]
mod stock_overlay;

fn action(rt: &mut EngineRuntime, input: &EngineInput, dt: f32) {
    rt.hud_weapon.step(
        dt,
        input,
        &mut rt.camera,
        [0.; 3],
        rt.elapsed_sec,
        None,
        None,
        None,
    );
    rt.release_grenade();
    rt.inventory.commit_magazine(&rt.hud_weapon);
    rt.sync_item_views().unwrap();
    if rt.inventory.hud_sync_dirty {
        rt.inventory.sync_hud_weapon(&mut rt.hud_weapon);
    }
}

#[test]
#[ignore = "uses the installed 1.5.2 archives, Lua registrators and server actor"]
fn stock_weapon_sections_and_boxes() {
    let (_guard, vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let vfs = std::sync::Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut rt = EngineRuntime::new(config, false).unwrap();
    rt.attach_vfs(vfs.clone());
    rt.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    rt.start_game_from_vfs(&vfs, None, None).unwrap();
    let settings = rt.inventory.item_settings.clone().unwrap();
    let mut sections: Vec<_> = settings.sections.keys().collect();
    sections.sort();
    let (mut guns, mut boxes, mut addons, mut special) = (0, 0, 0, 0);
    for section in sections {
        let class = settings.read_str(section, "class").unwrap_or("");
        if section.starts_with("mp_")
            || matches!(
                section.as_str(),
                "ammo_base" | "ammo_binoc" | "wpn_dynamo_hand"
            )
        {
            continue;
        }
        let is_box = matches!(class, "AMMO" | "AMMO_S" | "S_VOG25" | "S_OG7B" | "S_M209");
        let addon = settings.read_str("addons_table", section) == Some("scope")
            || matches!(class, "WP_GLAUN" | "WP_SCOPE" | "WP_SILEN");
        if section == "wpn_upd" || (!is_box && !addon && !class.starts_with("WP_")) {
            continue;
        }
        let count = if is_box {
            settings.read_i32(section, "box_size", 0) as u16
        } else {
            0
        };
        let id = rt
            .give_weapon_item(section, count, 0)
            .unwrap_or_else(|e| panic!("{section}: {e}"));
        assert!(
            rt.scripts.has_client_object(id).unwrap() && rt.scripts.has_server_object(id).unwrap(),
            "{section}"
        );
        let client = rt.client_item(id).unwrap();
        assert_eq!(&client.section, section);
        assert!(client.script_class >= 0, "{section}");
        if is_box {
            assert_eq!(client.rounds, count);
            assert!(rt.give_weapon_item(section, count + 1, 0).is_err());
            boxes += 1;
        } else if addon {
            addons += 1;
        } else if matches!(class, "WP_KNIFE" | "WP_BINOC") {
            let uid = rt
                .inventory
                .items
                .iter()
                .find(|it| it.source_id == Some(i64::from(id)))
                .unwrap()
                .uid;
            let slot = match settings.read_i32(section, "slot", -1) {
                0 => EquipmentSlot::NativeSlot(1),
                1 => EquipmentSlot::Pistol,
                4 => EquipmentSlot::NativeSlot(5),
                _ => panic!("{section}"),
            };
            assert!(
                rt.inventory
                    .equip_item(uid, slot, Some(&mut rt.hud_weapon), None)
            );
            let count = rt.hud_weapon.shots_fired;
            let mut input = EngineInput::new();
            input.on_mouse_down(MouseButton::Right);
            action(&mut rt, &input, 1.);
            assert_eq!(rt.client_item(id).unwrap().rounds, 0);
            if class == "WP_KNIFE" {
                assert_eq!(rt.hud_weapon.shots_fired, count + 1);
                assert!(rt.hud_weapon.muzzle_flash_light().is_none());
            } else {
                assert_eq!(rt.hud_weapon.shots_fired, count);
                assert!(rt.camera.fov_deg < rt.hud_weapon.base_world_fov_deg);
            }
            special += 1;
        } else {
            let uid = rt
                .inventory
                .items
                .iter()
                .find(|it| it.source_id == Some(i64::from(id)))
                .unwrap()
                .uid;
            let slot = if settings.read_i32(section, "slot", 2) == 1 {
                EquipmentSlot::Pistol
            } else {
                EquipmentSlot::PrimaryWeapon
            };
            assert!(
                rt.inventory
                    .equip_item(uid, slot, Some(&mut rt.hud_weapon), None),
                "{section}"
            );
            let ammo = settings.read_str(section, "ammo_class").unwrap();
            for name in ammo.split(',').map(str::trim) {
                assert!(
                    settings.read_i32(name, "box_size", 0) > 0,
                    "{section} {name}"
                );
            }
            let supply = rt
                .give_weapon_item(ammo.split(',').next().unwrap().trim(), 1, 0)
                .unwrap();
            let op = rt.hud_weapon.active_weapon().operation.as_ref().unwrap();
            assert!(op.speed > 0., "{section}");
            if matches!(class, "WP_RG6" | "WP_RPG7") {
                assert!(op.blast.is_some(), "{section}");
                assert!(op.fragments.is_some(), "{section}");
            }
            assert_eq!(rt.hud_weapon.active_weapon().reserve_ammo, 1, "{section}");
            let mut input = EngineInput::new();
            input.on_key_down(EngineInput::VK_KEY_R);
            action(&mut rt, &input, 0.01);
            input.begin_frame();
            input.on_key_up(EngineInput::VK_KEY_R);
            for _ in 0..4 {
                action(&mut rt, &input, 6.);
                if rt.hud_weapon.state == crate::hud_weapon::WeaponState::Idle {
                    break;
                }
            }
            assert_eq!(rt.client_item(id).unwrap().rounds, 1, "{section}");
            assert!(rt.client_item(supply).is_none());
            assert!(rt.alife.as_ref().unwrap().entity(supply).is_none());
            input.begin_frame();
            input.on_mouse_down(MouseButton::Left);
            let before = rt.hud_weapon.shots_fired;
            action(&mut rt, &input, 0.01);
            assert_eq!(rt.hud_weapon.shots_fired, before + 1, "{section}");
            assert_eq!(rt.client_item(id).unwrap().rounds, 0, "{section}");
            assert!(rt.hud_weapon.projectiles_in_flight() > 0);
            guns += 1;
        }
        assert!(rt.alife.as_mut().unwrap().remove_entity(id).is_some());
        rt.sync_item_views().unwrap();
        assert!(
            !rt.scripts.has_server_object(id).unwrap()
                && !rt.scripts.has_client_object(id).unwrap()
        );
    }
    assert_eq!((guns, boxes, addons, special), (532, 142, 35, 10));
    let mut kits = 0;
    for name in settings
        .sections
        .keys()
        .filter(|s| crate::weapon_upgrades::maintenance_kit(&settings, s))
    {
        let (target, slot) = match settings
            .read_str(name, "repair_only")
            .unwrap()
            .split(',')
            .next()
            .unwrap()
            .trim()
        {
            "pistol" => ("wpn_pm", EquipmentSlot::Pistol),
            "rifle_5" => ("wpn_ak74", EquipmentSlot::PrimaryWeapon),
            "rifle_7" => ("wpn_akm", EquipmentSlot::PrimaryWeapon),
            "shotgun" => ("wpn_mp133", EquipmentSlot::PrimaryWeapon),
            "knife" => ("wpn_knife", EquipmentSlot::NativeSlot(1)),
            other => panic!("{name} / {other}"),
        };
        let weapon = rt.give_weapon_item(target, 0, 0).unwrap();
        let supply = rt.give_weapon_item(name, 0, 0).unwrap();
        let (gun, kit) = (source_uid(&rt, weapon), source_uid(&rt, supply));
        assert!(
            rt.inventory
                .equip_item(gun, slot, Some(&mut rt.hud_weapon), None)
        );
        let min = settings.read_f32(name, "repair_min_condition", 0.);
        rt.inventory.item_mut(gun).unwrap().condition = min + 0.01;
        assert!(
            rt.maintain_active_weapon(kit, None).unwrap(),
            "{name}/{target}"
        );
        assert!(rt.client_item(weapon).unwrap().condition > min + 0.01);
        assert_eq!(
            rt.client_item(supply).unwrap().uses,
            Some(settings.read_i32(name, "max_uses", 0) as u8 - 1)
        );
        for id in [weapon, supply] {
            rt.alife.as_mut().unwrap().remove_entity(id).unwrap();
        }
        rt.sync_item_views().unwrap();
        kits += 1;
    }
    assert_eq!(kits, 14);
    let groza = rt.give_weapon_item("wpn_groza", 12, 0).unwrap();
    let uid = rt
        .inventory
        .items
        .iter()
        .find(|it| it.source_id == Some(i64::from(groza)))
        .unwrap()
        .uid;
    assert!(rt.inventory.equip_item(
        uid,
        EquipmentSlot::PrimaryWeapon,
        Some(&mut rt.hud_weapon),
        None
    ));
    assert!(rt.inventory.switch_launcher(&mut rt.hud_weapon));
    let ammo = rt.give_weapon_item("ammo_vog-25", 1, 0).unwrap();
    let mut input = EngineInput::new();
    input.on_key_down(EngineInput::VK_KEY_R);
    action(&mut rt, &input, 0.01);
    action(&mut rt, &EngineInput::new(), 6.);
    assert!(rt.client_item(ammo).is_none());
    assert_eq!(rt.client_item(groza).unwrap().grenade_feed, 1);
    assert_eq!(rt.client_item(groza).unwrap().rounds, 12);
    input = EngineInput::new();
    input.on_mouse_down(MouseButton::Left);
    action(&mut rt, &input, 1.);
    assert_eq!(rt.client_item(groza).unwrap().grenade_feed, 0);
    assert!(rt.inventory.switch_launcher(&mut rt.hud_weapon));
    assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, 12);
    let incompatible = rt.give_weapon_item("wpn_sil_pbs4", 0, 0).unwrap();
    let sil_uid = rt
        .inventory
        .items
        .iter()
        .find(|it| it.source_id == Some(i64::from(incompatible)))
        .unwrap()
        .uid;
    assert!(!rt.attach_active_addon(sil_uid).unwrap());
    assert!(rt.client_item(incompatible).is_some());
    let scope = rt.give_weapon_item("wpn_addon_scope_po4x34", 0, 0).unwrap();
    let scope_uid = rt
        .inventory
        .items
        .iter()
        .find(|it| it.source_id == Some(i64::from(scope)))
        .unwrap()
        .uid;
    assert!(rt.attach_active_addon(scope_uid).unwrap());
    assert!(
        rt.hud_weapon
            .active_weapon()
            .operation
            .as_ref()
            .unwrap()
            .scope_fov
            .is_some()
    );
    assert!(rt.detach_active_addon(1).unwrap());
    let partial = rt.give_weapon_item("ammo_9x39_pab9", 13, 0).unwrap();
    let ap = rt.give_weapon_item("ammo_9x39_ap", 7, 0).unwrap();
    assert!(rt.change_ammo().unwrap());
    assert_eq!(rt.client_item(partial).unwrap().rounds, 15);
    let total = |rt: &EngineRuntime, section: &str| {
        rt.inventory
            .items
            .iter()
            .filter(|it| it.section == section)
            .filter_map(|it| it.ammo_elapsed)
            .sum::<i64>()
    };
    assert_eq!(total(&rt, "ammo_9x39_pab9"), 25);
    assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, 0);
    assert_eq!(rt.hud_weapon.active_weapon().reserve_ammo, 7);
    let mut reload = EngineInput::new();
    reload.on_key_down(EngineInput::VK_KEY_R);
    action(&mut rt, &reload, 0.01);
    action(&mut rt, &EngineInput::new(), 6.);
    assert_eq!(rt.client_item(groza).unwrap().rounds, 7);
    assert_eq!(rt.client_item(groza).unwrap().ammo_type, 3);
    assert!(rt.client_item(ap).is_none());
    assert!(rt.unload_active_weapon().unwrap());
    assert!(!rt.unload_active_weapon().unwrap());
    assert_eq!(total(&rt, "ammo_9x39_ap"), 7);
    assert_eq!(total(&rt, "ammo_9x39_pab9"), 25);
    let ak = rt.give_weapon_item("wpn_ak74", 17, 3).unwrap();
    let ak_uid = rt
        .inventory
        .items
        .iter()
        .find(|it| it.source_id == Some(i64::from(ak)))
        .unwrap()
        .uid;
    assert!(rt.inventory.equip_item(
        ak_uid,
        EquipmentSlot::PrimaryWeapon,
        Some(&mut rt.hud_weapon),
        None
    ));
    let optic = rt.give_weapon_item("1p29", 0, 0).unwrap();
    let optic_uid = rt
        .inventory
        .items
        .iter()
        .find(|it| it.source_id == Some(i64::from(optic)))
        .unwrap()
        .uid;
    assert!(rt.attach_active_addon(optic_uid).unwrap());
    assert_eq!(rt.hud_weapon.active_weapon().section, "wpn_ak74_1p29");
    assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, 17);
    assert!(rt.client_item(ak).is_none() && rt.client_item(optic).is_none());
    let child = rt.inventory.item(ak_uid).unwrap().source_id.unwrap() as u16;
    assert_eq!(rt.client_item(child).unwrap().ammo_type, 3);
    assert!(rt.detach_active_addon(1).unwrap());
    assert!(rt.client_item(child).is_none());
    assert_eq!(rt.hud_weapon.active_weapon().section, "wpn_ak74");
    assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, 17);
    assert_eq!(
        rt.inventory
            .items
            .iter()
            .filter(|i| i.section == "1p29")
            .count(),
        1
    );
    // Resolve the original meshes and motions, and fire into the actual
    // level.cform beneath the Cordon spawn. No synthetic plane is used.
    rt.hud_weapon.ensure_active_ogfs_loaded(&vfs);
    rt.camera.pitch = -1.52;
    // This case measures a stationary shot. Turning down by 87 degrees in
    // the same 10 ms as the trigger produces the actor's turning penalty.
    action(&mut rt, &EngineInput::new(), 0.1);
    action(&mut rt, &EngineInput::new(), 0.1);
    let surface = rt
        .world
        .as_ref()
        .unwrap()
        .raycast_cform(rt.camera.position, rt.camera.forward(), 25., false)
        .expect("walkable surface below the Cordon spawn");
    let mut trigger = EngineInput::new();
    trigger.on_mouse_down(MouseButton::Left);
    let sounds = rt.audio.stats().weapon_sounds_triggered;
    let initial = rt
        .hud_weapon
        .step(
            0.01,
            &trigger,
            &mut rt.camera,
            [0.; 3],
            0.,
            rt.world.as_ref(),
            rt.alife.as_mut(),
            Some(&mut rt.audio),
        )
        .unwrap();
    assert_eq!(
        rt.audio.stats().weapon_sounds_triggered - sounds,
        3,
        "AK74 report, mid and far layers"
    );
    assert!(initial.impacts.is_empty());
    let light = rt.hud_weapon.muzzle_flash_light().expect("AK74 light");
    assert!((4.5..=5.5).contains(&light.range));
    assert_eq!(rt.hud_weapon.muzzle_flash_timer_sec, 0.2);
    assert!(
        rt.hud_weapon.action_duration().is_some(),
        "stock AK74 anm_shots"
    );
    rt.hud_weapon.step(
        0.1,
        &EngineInput::new(),
        &mut rt.camera,
        [0.; 3],
        0.1,
        rt.world.as_ref(),
        rt.alife.as_mut(),
        None,
    );
    assert!((rt.hud_weapon.muzzle_flash_light().unwrap().range - light.range * 0.5).abs() < 0.0001);
    let particles = rt.hud_weapon.particles.batches(&rt.camera);
    let names: Vec<_> = particles.iter().map(|b| b.effect_name.as_str()).collect();
    eprintln!("AK74 groups: {names:?}");
    for name in [
        r"weapons\effects\545x39",
        r"weapons\effects\generic_shoot_00",
        r"weapons\effects\weapon_test_02_flame",
    ] {
        assert!(names.contains(&name), "{name}");
    }
    let impact = rt
        .hud_weapon
        .last_shot_report
        .as_ref()
        .unwrap()
        .impacts
        .first()
        .expect("delayed CFORM impact");
    assert_eq!(impact.material_id, Some(surface.material));
    assert!((impact.distance - surface.range).abs() < 0.5);
    assert!(impact.damage > 0.);
    rt.inventory.commit_magazine(&rt.hud_weapon);
    rt.sync_item_views().unwrap();
    assert_eq!(rt.inventory.item(ak_uid).unwrap().ammo_elapsed, Some(16));
    for section in [
        "grenade_f1",
        "grenade_rgd5",
        "grenade_gd-05",
        "grenade_smoke",
    ] {
        let id = rt.give_weapon_item(section, 0, 0).unwrap();
        let uid = rt
            .inventory
            .items
            .iter()
            .find(|it| it.source_id == Some(i64::from(id)))
            .unwrap()
            .uid;
        assert!(rt.inventory.equip_item(
            uid,
            EquipmentSlot::NativeSlot(4),
            Some(&mut rt.hud_weapon),
            None
        ));
        rt.hud_weapon.ensure_active_ogfs_loaded(&vfs);
        let mut input = EngineInput::new();
        input.on_mouse_down(MouseButton::Right);
        action(&mut rt, &input, 0.01);
        assert!(
            rt.hud_weapon.action_duration().is_some(),
            "{section} throw_begin"
        );
        input.begin_frame();
        action(&mut rt, &input, 2.);
        action(&mut rt, &input, 0.2);
        assert_eq!(
            rt.hud_weapon.state,
            crate::hud_weapon::WeaponState::ThrowReady
        );
        input.on_mouse_up(MouseButton::Right);
        action(&mut rt, &input, 0.01);
        assert!(rt.hud_weapon.action_duration().is_some(), "{section} throw");
        action(&mut rt, &input, 2.);
        let mgr = rt.alife.as_mut().unwrap();
        assert_eq!(mgr.server_item(id).unwrap().parent_id, u16::MAX);
        assert!(mgr.server_item(id).unwrap().thrown.is_some());
        assert!(!mgr.take_item(id));
        assert!(rt.inventory.item(uid).is_none());
        rt.advance_grenades(2.4);
        let item = rt.alife.as_ref().unwrap().server_item(id).unwrap();
        assert_ne!(item.position, rt.camera.position);
        assert!(item.thrown.unwrap().remaining > 0.);
        let count = rt.hud_weapon.projectiles_in_flight();
        let sounds = rt.audio.stats().weapon_sounds_triggered;
        rt.advance_grenades(0.2);
        if section == "grenade_f1" {
            assert_eq!(rt.audio.stats().weapon_sounds_triggered - sounds, 4);
        }
        rt.sync_item_views().unwrap();
        assert!(rt.client_item(id).is_none() && !rt.scripts.has_server_object(id).unwrap());
        assert_eq!(
            rt.hud_weapon.projectiles_in_flight() - count,
            settings.read_i32(section, "frags", 0) as usize
        );
    }
    // Stock solo all.spawn contains no AI_STL_S. Use a controller fixture with
    // an actual LTX section to test ownership, ammunition and the shot boundary.
    let manager = rt.alife.as_mut().unwrap();
    let actor = manager.host_actor().unwrap();
    let section = settings
        .sections
        .keys()
        .find(|s| settings.read_str(s, "class") == Some("AI_STL_S"))
        .unwrap();
    let stalker = crate::alife_manager::LiveAlifeEntity {
        id: u16::MAX,
        parent_id: u16::MAX,
        story_id: u32::MAX,
        name: "test_npc".into(),
        section: section.clone(),
        role: EntityRole::Stalker,
        kind: xray_formats::scop::ScopAlifeKind::Stalker,
        position: actor.position,
        angle: [0.; 3],
        velocity: [0.; 3],
        health: 1.,
        online: true,
        game_vertex_id: actor.game_vertex_id,
        level_vertex_id: actor.level_vertex_id,
        anim_state: 0,
        weapon_state: 0,
        visual_name: None,
        dirty_net_sync: false,
        source_scop: None,
    };
    let npc = manager.register_constructed_server_entity(stalker).unwrap();
    let mut ids = Vec::new();
    for (name, count) in [("wpn_pm", 0), ("ammo_9x18_fmj", 10)] {
        let class = settings.read_str(name, "class").unwrap();
        let item = crate::actor::ServerItem::from_loadout(
            &settings,
            name,
            rt.scripts.script_clsid_index(class).unwrap(),
            manager.entity(npc).unwrap(),
            count,
            0,
        )
        .unwrap();
        ids.push(manager.register_server_item(item).unwrap());
    }
    assert!(!manager.select_npc_weapon(npc, groza));
    assert!(manager.select_npc_weapon(npc, ids[0]));
    assert!(rt.reload_npc_weapon(npc).unwrap());
    assert_eq!(rt.client_item(ids[0]).unwrap().rounds, 8);
    assert_eq!(rt.client_item(ids[1]).unwrap().rounds, 2);
    assert!(rt.fire_npc_weapon(npc, [0., 1., 0.], [0., 0., 1.]).unwrap());
    assert!(!rt.fire_npc_weapon(npc, [0., 1., 0.], [0., 0., 1.]).unwrap());
    assert_eq!(rt.client_item(ids[0]).unwrap().rounds, 7);
    rt.inventory.reconcile_items(rt.alife.as_ref().unwrap());
    for id in ids {
        assert!(
            rt.inventory
                .items
                .iter()
                .all(|i| i.source_id != Some(i64::from(id)))
        );
    }
    rt.destroy_session_entities();
}

fn wait_idle(rt: &mut EngineRuntime) {
    for _ in 0..30 {
        if rt.hud_weapon.state == crate::hud_weapon::WeaponState::Idle {
            return;
        }
        action(rt, &EngineInput::new(), 0.4);
    }
}

fn press_reload(rt: &mut EngineRuntime, want_clip: u32) {
    let mut input = EngineInput::new();
    input.on_key_down(EngineInput::VK_KEY_R);
    action(rt, &input, 0.01);
    for _ in 0..140 {
        action(rt, &EngineInput::new(), 0.5);
        if rt.hud_weapon.state == crate::hud_weapon::WeaponState::Idle
            && rt.hud_weapon.active_weapon().ammo_in_clip == want_clip
        {
            break;
        }
    }
    assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, want_clip);
}

fn fire_shots(rt: &mut EngineRuntime, shots: usize) {
    for _ in 0..shots {
        wait_idle(rt);
        let mut input = EngineInput::new();
        input.on_mouse_down(MouseButton::Left);
        action(rt, &input, 0.02);
    }
    wait_idle(rt);
}

#[test]
#[ignore = "uses the installed 1.5.2 archives, Lua registrators and server actor"]
fn stock_ammo_change_returns_cartridges_to_boxes() {
    // item_weapon.script UIWheelAmmo:SwitchNextAmmo calls unload_magazine(true),
    // set_ammo_type, then reload_weapon. The unload returns cartridges through
    // CWeaponMagazined::UnloadMagazine: one box completed per cartridge section,
    // the overflow spawned as fresh boxes. Quantities are asserted per box,
    // on the server item, the client view and the saved a_elapsed.
    let Some(stage) = std::env::var_os("XRAY_AMMO_STAGE") else {
        let dir = std::env::temp_dir().join(format!(
            "xray_ammo_restart_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        for phase in ["save", "load"] {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "game_loop::items::stock_tests::stock_ammo_change_returns_cartridges_to_boxes",
                    "--nocapture",
                ])
                .env("XRAY_AMMO_STAGE", phase)
                .env("XRAY_AMMO_DIR", &dir)
                .status()
                .unwrap();
            assert!(result.success(), "{phase} process failed {result}");
        }
        std::fs::remove_dir_all(dir).unwrap();
        return;
    };
    let dir = std::path::PathBuf::from(std::env::var_os("XRAY_AMMO_DIR").unwrap());
    let (_guard, mut vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    vfs.mount_app_data_dir(&dir);
    let vfs = std::sync::Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut rt = EngineRuntime::new(config, false).unwrap();
    rt.attach_vfs(vfs.clone());
    rt.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    rt.set_save_directory(dir.join("savedgames"));
    let loading = stage == "load";
    rt.start_game_from_vfs(&vfs, None, loading.then_some("savedgames/ammo_boxes.scop"))
        .unwrap();
    let total = |rt: &EngineRuntime, section: &str| {
        rt.inventory
            .items
            .iter()
            .filter(|it| it.section == section)
            .filter_map(|it| it.ammo_elapsed)
            .sum::<i64>()
    };
    let boxes_of = |rt: &EngineRuntime, section: &str| -> Vec<(u16, i64)> {
        let mut v: Vec<_> = rt
            .inventory
            .items
            .iter()
            .filter(|it| it.section == section)
            .filter_map(|it| {
                it.source_id
                    .and_then(|id| u16::try_from(id).ok())
                    .map(|id| (id, it.ammo_elapsed.unwrap_or_default()))
            })
            .collect();
        v.sort();
        v
    };
    fn check_box(rt: &mut EngineRuntime, id: u16, count: i64, tag: &str) {
        assert_eq!(
            i64::from(
                rt.alife
                    .as_ref()
                    .unwrap()
                    .server_item(id)
                    .unwrap()
                    .ammo_elapsed
            ),
            count,
            "{tag} server"
        );
        assert_eq!(
            i64::from(rt.client_item(id).unwrap().rounds),
            count,
            "{tag} client"
        );
        rt.execute_script(
            format!("assert(alife():object({id}).a_elapsed=={count},'{tag}')").as_bytes(),
            "@ammo_box_check",
        )
        .unwrap();
    }
    let mut expected: Vec<(u16, i64)> = Vec::new();
    if !loading {
        let upd = rt.give_weapon_item("wpn_upd", 0, 0).unwrap();
        let pack = source_uid(&rt, upd);
        rt.inventory.item_mut(pack).unwrap().condition = 0.625;
        assert!(!rt.inventory.equip_item(
            pack,
            EquipmentSlot::NativeSlot(5),
            Some(&mut rt.hud_weapon),
            None
        ));
        assert!(!rt.drop_inventory_item(pack).unwrap());
        let dynamo = rt.give_weapon_item("wpn_dynamo_hand", 0, 0).unwrap();
        assert!(rt.inventory.equip_item(
            source_uid(&rt, dynamo),
            EquipmentSlot::PrimaryWeapon,
            Some(&mut rt.hud_weapon),
            None
        ));
        rt.hud_weapon.ensure_active_ogfs_loaded(&vfs);
        action(&mut rt, &EngineInput::new(), 1.);
        action(&mut rt, &EngineInput::new(), 0.1);
        assert_eq!(rt.client_item(dynamo).unwrap().rounds, 1);
        assert!(!rt.unload_active_weapon().unwrap());
        let mut crank = EngineInput::new();
        crank.on_mouse_down(MouseButton::Left);
        action(&mut rt, &crank, 0.01);
        assert!(
            rt.hud_weapon.action_duration().is_some(),
            "dynamo_hand_shoot"
        );
        assert_eq!(rt.client_item(dynamo).unwrap().rounds, 0);
        assert_eq!(rt.hud_weapon.projectiles_in_flight(), 0);
        assert_eq!(rt.hud_weapon.shots_fired, 0);
        action(&mut rt, &EngineInput::new(), 1.2);
        assert_eq!(rt.client_item(dynamo).unwrap().rounds, 1);
        let wear = rt.client_item(dynamo).unwrap().condition;
        assert!(wear < 1.);
        assert_eq!(rt.client_item(upd).unwrap().condition, 0.625);
        assert_eq!(total(&rt, "ammo_dyno"), 0);
        std::fs::write(dir.join("devices"), format!("{upd} {dynamo} {wear}")).unwrap();
        let eye = rt.camera.position;
        let look = (rt.camera.yaw, rt.camera.pitch);
        let mut mounts = Vec::new();
        for (index, section) in ["stationary_mgun", "yantar_deployable_mgun"]
            .into_iter()
            .enumerate()
        {
            let pos = [
                eye[0],
                eye[1] - 1.5,
                eye[2] + if index == 0 { 1. } else { -1. },
            ];
            let angle = if index == 0 { 0. } else { std::f32::consts::PI };
            let id = rt.spawn_stationary_weapon(section, pos, angle).unwrap();
            mounts.push(id.to_string());
            rt.camera.position = eye;
            rt.camera.yaw = angle;
            rt.camera.pitch = -0.35;
            assert!(rt.interact().unwrap(), "{section} attach");
            assert_eq!(rt.hud_weapon.mounted, Some(id));
            rt.camera.pitch = 1.2;
            let shots = rt.hud_weapon.shots_fired;
            rt.step_mount(&crank, 0.01);
            assert!((rt.camera.pitch.to_degrees() - 35.).abs() < 0.01);
            assert_ne!(rt.camera.position, eye);
            assert_eq!(rt.hud_weapon.shots_fired, shots + 1);
            assert_eq!(rt.hud_weapon.projectiles_in_flight(), 1 + 2 * index);
            rt.step_mount(&crank, 0.1);
            assert_eq!(rt.hud_weapon.shots_fired, shots + 1);
            let mut reload = EngineInput::new();
            reload.on_key_down(EngineInput::VK_KEY_R);
            rt.step_mount(&reload, 0.1);
            rt.step_mount(&crank, 0.01);
            assert_eq!(rt.hud_weapon.shots_fired, shots + 2);
            assert!(rt.interact().unwrap());
            assert!(rt.hud_weapon.mounted.is_none());
            assert!(rt.alife.as_ref().unwrap().server_item(id).is_none());
        }
        rt.camera.position = eye;
        (rt.camera.yaw, rt.camera.pitch) = look;
        std::fs::write(dir.join("mounts"), mounts.join(" ")).unwrap();
        // Magazined weapon: 8 rounds in the magazine, a partial and a full box.
        let fort = rt.give_weapon_item("wpn_fort", 8, 0).unwrap();
        let uid = rt
            .inventory
            .items
            .iter()
            .find(|it| it.source_id == Some(i64::from(fort)))
            .unwrap()
            .uid;
        assert!(rt.inventory.equip_item(
            uid,
            EquipmentSlot::Pistol,
            Some(&mut rt.hud_weapon),
            None
        ));
        let kit = rt.give_weapon_item("cleaning_kit_p", 0, 0).unwrap();
        let oil = rt.give_weapon_item("gun_oil", 0, 0).unwrap();
        let other = rt.give_weapon_item("toolkit_r5", 0, 0).unwrap();
        let k = source_uid(&rt, kit);
        let b = source_uid(&rt, oil);
        let r = source_uid(&rt, other);
        assert!(
            !rt.maintain_active_weapon(k, None).unwrap(),
            "intact weapon"
        );
        rt.inventory.item_mut(uid).unwrap().condition = 0.5;
        assert!(
            !rt.maintain_active_weapon(k, None).unwrap(),
            "below threshold"
        );
        rt.inventory.item_mut(uid).unwrap().condition = 0.8125;
        assert!(!rt.maintain_active_weapon(r, None).unwrap(), "wrong family");
        assert!(
            !rt.maintain_active_weapon(k, Some(r)).unwrap(),
            "wrong bonus"
        );
        assert!(
            !rt.maintain_active_weapon(k, Some(k)).unwrap(),
            "same object twice"
        );
        assert_eq!(rt.client_item(kit).unwrap().uses, Some(3));
        assert!(rt.maintain_active_weapon(k, Some(b)).unwrap());
        assert_eq!(rt.client_item(kit).unwrap().uses, Some(2));
        assert_eq!(rt.client_item(oil).unwrap().uses, Some(1));
        assert_eq!(rt.client_item(other).unwrap().uses, Some(4));
        assert_eq!(rt.client_item(fort).unwrap().condition, 0.95);
        assert_eq!(
            rt.hud_weapon
                .active_weapon()
                .operation
                .as_ref()
                .unwrap()
                .condition,
            0.95
        );
        assert!((rt.inventory.item(k).unwrap().weight_kg - 0.369).abs() < 0.00001);
        std::fs::write(dir.join("maintenance"), format!("{fort} {kit} {oil}")).unwrap();
        let fmj = rt.give_weapon_item("ammo_9x18_fmj", 12, 0).unwrap();
        let pmm = rt.give_weapon_item("ammo_9x18_pmm", 16, 0).unwrap();
        assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, 8);
        assert_eq!(total(&rt, "ammo_9x18_fmj"), 12);
        check_box(&mut rt, fmj, 12, "fmj before");
        // The switch unloads immediately (item_weapon.script) and cycles to the
        // next type holding a non-empty box.
        assert!(rt.change_ammo().unwrap());
        let fmj_boxes = boxes_of(&rt, "ammo_9x18_fmj");
        assert_eq!(
            fmj_boxes.len(),
            2,
            "one completed box plus one spawned overflow box"
        );
        let spawned = fmj_boxes.iter().find(|(id, _)| *id != fmj).unwrap().0;
        check_box(&mut rt, fmj, 16, "fmj refilled to box_size");
        check_box(&mut rt, spawned, 4, "fmj overflow box");
        assert_eq!(
            total(&rt, "ammo_9x18_fmj"),
            20,
            "8 magazine + 12 box cartridges conserved"
        );
        assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, 0);
        assert_eq!(rt.hud_weapon.active_weapon().reserve_ammo, 16);
        action(&mut rt, &EngineInput::new(), 0.01);
        assert_eq!(
            rt.client_item(fort).unwrap().ammo_type,
            3,
            "type reaches the server within one frame"
        );
        // The emptied magazine is refilled to full capacity from the new type
        // box, which is debited exactly once.
        press_reload(&mut rt, 12);
        assert_eq!(rt.hud_weapon.active_weapon().reserve_ammo, 4);
        check_box(&mut rt, pmm, 4, "pmm debited once");
        assert_eq!(boxes_of(&rt, "ammo_9x18_pmm").len(), 1);
        assert_eq!(total(&rt, "ammo_9x18_pmm"), 4);
        rt.execute_script(format!("assert(alife():object({fort}):get_ammo_elapsed()==12 and alife():object({fort}).ammo_type==3)").as_bytes(),"@fort_check").unwrap();
        expected.extend(boxes_of(&rt, "ammo_9x18_fmj"));
        expected.extend(boxes_of(&rt, "ammo_9x18_pmm"));
        // Per-shell weapon: cycling keeps the loaded shells (native AddCartridge
        // path); the explicit unload returns mixed shell types to their own boxes.
        let gun = rt.give_weapon_item("wpn_mp133", 0, 0).unwrap();
        let uid = rt
            .inventory
            .items
            .iter()
            .find(|it| it.source_id == Some(i64::from(gun)))
            .unwrap()
            .uid;
        assert!(rt.inventory.equip_item(
            uid,
            EquipmentSlot::PrimaryWeapon,
            Some(&mut rt.hud_weapon),
            None
        ));
        let buck = rt.give_weapon_item("ammo_12x70_buck", 10, 0).unwrap();
        let zhekan = rt.give_weapon_item("ammo_12x76_zhekan", 10, 0).unwrap();
        press_reload(&mut rt, 6);
        check_box(&mut rt, buck, 4, "buck after reload");
        assert!(rt.change_ammo().unwrap());
        assert_eq!(
            rt.hud_weapon.active_weapon().ammo_in_clip,
            6,
            "per-shell cycle keeps loaded shells"
        );
        action(&mut rt, &EngineInput::new(), 0.01);
        assert_eq!(rt.client_item(gun).unwrap().ammo_type, 3);
        fire_shots(&mut rt, 2);
        assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, 4);
        press_reload(&mut rt, 6);
        check_box(&mut rt, zhekan, 8, "zhekan after inserts");
        assert!(rt.unload_active_weapon().unwrap());
        check_box(&mut rt, buck, 8, "buck mixed return");
        check_box(&mut rt, zhekan, 10, "zhekan mixed return");
        assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, 0);
        assert!(
            !rt.unload_active_weapon().unwrap(),
            "empty magazine unloads nothing"
        );
        assert_eq!(total(&rt, "ammo_12x70_buck"), 8);
        assert_eq!(total(&rt, "ammo_12x76_zhekan"), 10);
        assert!(
            rt.inventory
                .item_in_slot(EquipmentSlot::PrimaryWeapon)
                .unwrap()
                .cartridges
                .is_empty()
        );
        expected.extend(boxes_of(&rt, "ammo_12x70_buck"));
        expected.extend(boxes_of(&rt, "ammo_12x76_zhekan"));
        let mp133 = rt
            .inventory
            .item_in_slot(EquipmentSlot::PrimaryWeapon)
            .unwrap()
            .source_id
            .unwrap() as u16;
        let frag = rt.give_weapon_item("grenade_f1", 0, 0).unwrap();
        let uid = rt
            .inventory
            .items
            .iter()
            .find(|it| it.source_id == Some(i64::from(frag)))
            .unwrap()
            .uid;
        assert!(rt.inventory.equip_item(
            uid,
            EquipmentSlot::NativeSlot(4),
            Some(&mut rt.hud_weapon),
            None
        ));
        let mut input = EngineInput::new();
        input.on_mouse_down(MouseButton::Left);
        action(&mut rt, &input, 0.01);
        action(&mut rt, &EngineInput::new(), 2.);
        action(&mut rt, &EngineInput::new(), 2.);
        rt.advance_grenades(0.2);
        let item = rt.alife.as_ref().unwrap().server_item(frag).unwrap();
        let thrown = item.thrown.unwrap();
        std::fs::write(
            dir.join("flight"),
            format!("{frag} {:?} {thrown:?}", item.position),
        )
        .unwrap();
        rt.weapon_economy = 2;
        rt.save_game("ammo_boxes").unwrap();
        std::fs::write(
            dir.join("state"),
            format!(
                "{fort} {mp133} {}",
                expected
                    .iter()
                    .map(|(id, n)| format!("{id}:{n}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        )
        .unwrap();
    } else {
        assert_eq!(rt.weapon_economy, 2);
        for id in std::fs::read_to_string(dir.join("mounts"))
            .unwrap()
            .split_whitespace()
        {
            let id = id.parse().unwrap();
            assert!(rt.mounts.contains_key(&id));
            let entity = rt.alife.as_ref().unwrap().entity(id).unwrap();
            let record = entity.source_scop.as_ref().unwrap();
            assert_eq!(
                record
                    .spawn
                    .decode_stationary_mgun_state()
                    .unwrap()
                    .ammo_elapsed,
                0
            );
        }
        assert_eq!(rt.inventory.weapon_degradation, 0.75);
        let devices = std::fs::read_to_string(dir.join("devices")).unwrap();
        let mut devices = devices.split_whitespace();
        let upd = devices.next().unwrap().parse().unwrap();
        let dynamo = devices.next().unwrap().parse().unwrap();
        let wear: f32 = devices.next().unwrap().parse().unwrap();
        assert_eq!(rt.client_item(upd).unwrap().condition, 0.625);
        assert_eq!(rt.client_item(dynamo).unwrap().rounds, 1);
        assert_eq!(rt.client_item(dynamo).unwrap().condition, wear);
        let ids = std::fs::read_to_string(dir.join("maintenance")).unwrap();
        let ids: Vec<u16> = ids.split_whitespace().map(|s| s.parse().unwrap()).collect();
        let (fort, kit, oil) = (ids[0], ids[1], ids[2]);
        assert_eq!(rt.client_item(fort).unwrap().condition, 0.95);
        for (id, uses) in [(kit, 2), (oil, 1)] {
            assert_eq!(rt.client_item(id).unwrap().uses, Some(uses));
            assert_eq!(
                rt.inventory
                    .item(source_uid(&rt, id))
                    .unwrap()
                    .remaining_uses,
                Some(uses.into())
            );
        }
        let flight = std::fs::read_to_string(dir.join("flight")).unwrap();
        let frag: u16 = flight.split_whitespace().next().unwrap().parse().unwrap();
        let item = rt.alife.as_ref().unwrap().server_item(frag).unwrap();
        let thrown = item.thrown.unwrap();
        assert_eq!(format!("{frag} {:?} {thrown:?}", item.position), flight);
        assert!(
            rt.inventory
                .items
                .iter()
                .all(|i| i.source_id != Some(i64::from(frag)))
        );
        rt.advance_grenades(thrown.remaining + 0.01);
        rt.sync_item_views().unwrap();
        assert!(rt.alife.as_ref().unwrap().server_item(frag).is_none());
        assert_eq!(rt.hud_weapon.projectiles_in_flight(), 127);
        let state = std::fs::read_to_string(dir.join("state")).unwrap();
        let mut parts = state.split_whitespace();
        let fort: u16 = parts.next().unwrap().parse().unwrap();
        let mp133: u16 = parts.next().unwrap().parse().unwrap();
        for token in parts {
            let (id, count) = token.split_once(':').unwrap();
            check_box(
                &mut rt,
                id.parse().unwrap(),
                count.parse().unwrap(),
                "restored box",
            );
        }
        let saved = rt.alife.as_ref().unwrap().server_item(fort).unwrap();
        assert_eq!(
            (saved.ammo_elapsed, saved.ammo_type),
            (12, 3),
            "magazine and selected type survive the restart"
        );
        assert_eq!(rt.client_item(fort).unwrap().rounds, 12);
        assert_eq!(
            rt.alife
                .as_ref()
                .unwrap()
                .server_item(mp133)
                .unwrap()
                .ammo_elapsed,
            0
        );
        assert_eq!(
            rt.inventory
                .item_in_slot(EquipmentSlot::Pistol)
                .unwrap()
                .source_id,
            Some(i64::from(fort))
        );
        assert_eq!(
            rt.inventory
                .item_in_slot(EquipmentSlot::PrimaryWeapon)
                .unwrap()
                .source_id,
            Some(i64::from(mp133))
        );
        let gun = source_uid(&rt, fort);
        let b = source_uid(&rt, oil);
        assert!(rt.inventory.equip_item(
            gun,
            EquipmentSlot::Pistol,
            Some(&mut rt.hud_weapon),
            None
        ));
        assert!(rt.maintain_active_weapon(b, None).unwrap());
        assert_eq!(rt.client_item(fort).unwrap().condition, 1.);
        assert!(rt.client_item(oil).is_none());
        assert!(rt.alife.as_ref().unwrap().server_item(oil).is_none());
        assert!(rt.inventory.item(b).is_none());
        assert!(!rt.maintain_active_weapon(b, None).unwrap());
    }
    rt.destroy_session_entities();
}

fn source_uid(rt: &EngineRuntime, id: u16) -> u64 {
    rt.inventory
        .items
        .iter()
        .find(|it| it.source_id == Some(i64::from(id)))
        .unwrap()
        .uid
}

fn remove_supply(rt: &mut EngineRuntime, section: &str) {
    let ids = rt
        .inventory
        .items
        .iter()
        .filter(|it| it.section == section)
        .map(|it| it.source_id.unwrap() as u16)
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 1, "expected one returned {section}");
    assert!(rt.alife.as_mut().unwrap().remove_entity(ids[0]).is_some());
    rt.sync_item_views().unwrap();
    assert!(rt.inventory.items.iter().all(|i| i.section != section));
}

fn exercise_feeds(rt: &mut EngineRuntime, id: u16, list: &str, secondary: bool) -> usize {
    let section = rt.hud_weapon.active_weapon().section.clone();
    let mut feeds = 0;
    for (index, ammo) in list.split(',').map(str::trim).enumerate() {
        wait_idle(rt);
        let empty = rt.inventory.total_weight_kg();
        let supply = rt.give_weapon_item(ammo, 1, 0).unwrap();
        let stocked = rt.inventory.total_weight_kg();
        if index > 0 {
            assert_eq!(
                rt.hud_weapon.active_weapon().reserve_ammo,
                0,
                "{section}/{ammo}"
            );
            assert!(rt.change_ammo().unwrap(), "{section}/{ammo}");
        }
        assert_eq!(
            rt.hud_weapon.active_weapon().reserve_ammo,
            1,
            "{section}/{ammo}"
        );
        press_reload(rt, 1);
        assert!(
            (rt.inventory.total_weight_kg() - stocked).abs() < 0.0001,
            "load mass {section}/{ammo}: {stocked} -> {}",
            rt.inventory.total_weight_kg()
        );
        assert!(rt.client_item(supply).is_none());
        let client = rt.client_item(id).unwrap();
        if secondary {
            assert_eq!(
                client.grenade_feed,
                (index as u8) << 6 | 1,
                "{section}/{ammo}"
            );
            assert_eq!(client.rounds, 0);
        } else {
            assert_eq!(
                (client.ammo_type, client.rounds),
                (index as u8, 1),
                "{section}/{ammo}"
            );
        }
        let weapon = rt.hud_weapon.active_weapon();
        let op = weapon.operation.as_ref().unwrap();
        assert!(op.speed > 0. && op.speed.is_finite(), "{section}/{ammo}");
        assert_eq!(
            weapon.bullet_material.as_deref(),
            rt.inventory
                .item_settings
                .as_ref()
                .unwrap()
                .read_str(ammo, "bullet_material"),
            "{section}/{ammo}"
        );
        let mut input = EngineInput::new();
        input.on_mouse_down(MouseButton::Left);
        let before = rt.hud_weapon.shots_fired;
        action(rt, &input, 0.02);
        assert_eq!(rt.hud_weapon.shots_fired, before + 1, "{section}/{ammo}");
        assert!(rt.hud_weapon.projectiles_in_flight() > 0);
        let state = rt.client_item(id).unwrap();
        assert_eq!(
            (state.rounds, state.grenade_feed & 63),
            (0, 0),
            "{section}/{ammo}"
        );
        assert!(rt.inventory.items.iter().all(|i| i.section != ammo));
        assert!(
            (rt.inventory.total_weight_kg() - empty).abs() < 0.0001,
            "shot mass {section}/{ammo}"
        );
        feeds += 1;
    }
    wait_idle(rt);
    feeds
}

#[test]
#[ignore = "exhaustive solo weapon, cartridge and removable attachment matrix on original archives"]
fn stock_all_weapon_combinations() {
    let (_guard, vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let vfs = std::sync::Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut rt = EngineRuntime::new(config, false).unwrap();
    rt.attach_vfs(vfs.clone());
    rt.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    rt.start_game_from_vfs(&vfs, None, None).unwrap();
    let settings = rt.inventory.item_settings.clone().unwrap();
    let mut sections = settings
        .sections
        .keys()
        .filter(|n| {
            !n.starts_with("mp_")
                && settings
                    .read_str(n, "class")
                    .is_some_and(|s| s.starts_with("WP_"))
                && matches!(
                    settings.read_str(n, "kind"),
                    Some(
                        "w_rifle" | "w_pistol" | "w_shotgun" | "w_smg" | "w_sniper" | "w_explosive"
                    )
                )
        })
        .collect::<Vec<_>>();
    sections.sort();
    assert_eq!(sections.len(), 532);
    let (mut pairs, mut charges, mut addons, mut optics) = (0, 0, 0, 0);
    let mut modes_checked = 0;
    for (n, section) in sections.into_iter().enumerate() {
        let id = rt.give_weapon_item(section, 0, 0).unwrap();
        let uid = source_uid(&rt, id);
        let slot = if settings.read_i32(section, "slot", 2) == 1 {
            EquipmentSlot::Pistol
        } else {
            EquipmentSlot::PrimaryWeapon
        };
        assert!(
            rt.inventory
                .equip_item(uid, slot, Some(&mut rt.hud_weapon), None)
        );
        wait_idle(&mut rt);
        let ammo_list = settings.read_str(section, "ammo_class").unwrap();
        let bad = ["ammo_9x18_fmj", "ammo_5.45x39_fmj"]
            .into_iter()
            .find(|bad| !ammo_list.split(',').map(str::trim).any(|s| s == *bad))
            .unwrap();
        let box_id = rt.give_weapon_item(bad, 1, 0).unwrap();
        assert!(!rt.change_ammo().unwrap(), "{section} accepted {bad}");
        let mut input = EngineInput::new();
        input.on_key_down(EngineInput::VK_KEY_R);
        action(&mut rt, &input, 0.01);
        assert_eq!(rt.hud_weapon.state, WeaponState::Idle, "{section}/{bad}");
        assert_eq!(rt.client_item(box_id).unwrap().rounds, 1);
        assert_eq!(rt.client_item(id).unwrap().rounds, 0);
        remove_supply(&mut rt, bad);
        let incompatible = ["wpn_sil_45", "wpn_sil_pbs1"]
            .into_iter()
            .find(|bad| settings.read_str(section, "silencer_name") != Some(*bad))
            .unwrap();
        let part = rt.give_weapon_item(incompatible, 0, 0).unwrap();
        assert!(
            !rt.attach_active_addon(source_uid(&rt, part)).unwrap(),
            "{section}/{incompatible}"
        );
        assert!(rt.client_item(part).is_some());
        assert_eq!(rt.client_item(id).unwrap().addon_flags & 4, 0);
        remove_supply(&mut rt, incompatible);
        let mut empty = EngineInput::new();
        empty.on_mouse_down(MouseButton::Left);
        let shots = rt.hud_weapon.shots_fired;
        action(&mut rt, &empty, 0.01);
        assert_eq!(rt.hud_weapon.shots_fired, shots, "empty {section}");
        let modes = settings
            .read_str(section, "fire_modes")
            .unwrap_or("1")
            .split(',')
            .map(|s| s.trim().parse::<i8>().unwrap())
            .collect::<Vec<_>>();
        let first = ammo_list.split(',').next().unwrap().trim();
        // CWeaponMagazined::Load selects ModesCount - 1.
        for offset in 0..modes.len() {
            let index = (modes.len() - 1 + offset) % modes.len();
            let mode = modes[index];
            let op = rt.hud_weapon.active_weapon().operation.as_ref().unwrap();
            assert_eq!(op.modes, modes, "{section}");
            assert_eq!(op.mode as usize, index, "{section}");
            assert_eq!(rt.client_item(id).unwrap().fire_mode_index as usize, index);
            let capacity = rt.hud_weapon.active_weapon().clip_capacity;
            let load = capacity.min(if mode < 0 { 4 } else { mode as u32 + 1 });
            assert!(load > 0);
            let box_size = settings.read_i32(first, "box_size", 0) as u32;
            assert!(box_size > 0);
            let mut supplies = Vec::new();
            for offset in (0..load).step_by(box_size as usize) {
                let count = box_size.min(load - offset);
                supplies.push(rt.give_weapon_item(first, count as u16, 0).unwrap());
            }
            press_reload(&mut rt, load);
            assert!(supplies.iter().all(|id|rt.client_item(*id).is_none()));
            let mut held = EngineInput::new();
            held.on_mouse_down(MouseButton::Left);
            let before = rt.hud_weapon.shots_fired;
            action(&mut rt, &held, 0.001);
            held.begin_frame();
            let interval = rt.hud_weapon.fire_cooldown_sec;
            assert!(interval > 0.);
            action(&mut rt, &held, interval * 0.49);
            assert_eq!(
                rt.hud_weapon.shots_fired,
                before + 1,
                "{section} early shot"
            );
            for _ in 1..load {
                let dt = rt.hud_weapon.fire_cooldown_sec + 0.002;
                action(&mut rt, &held, dt);
            }
            let consumed = if mode < 0 {
                load
            } else {
                load.min(mode as u32)
            };
            assert_eq!(
                rt.hud_weapon.shots_fired - before,
                u64::from(consumed),
                "{section} mode {mode}"
            );
            assert_eq!(
                u32::from(rt.client_item(id).unwrap().rounds),
                load - consumed
            );
            if consumed < load {
                fire_shots(&mut rt, 1);
            }
            wait_idle(&mut rt);
            assert_eq!(rt.client_item(id).unwrap().rounds, 0);
            let mut next = EngineInput::new();
            next.on_key_down(EngineInput::VK_NEXT_FIRE_MODE);
            action(&mut rt, &next, 0.01);
            modes_checked += 1;
        }
        assert_eq!(rt.client_item(id).unwrap().fire_mode_index as usize, modes.len()-1);
        pairs += exercise_feeds(
            &mut rt,
            id,
            settings.read_str(section, "ammo_class").unwrap(),
            false,
        );
        for (mask, status) in [
            (1, "scope_status"),
            (4, "silencer_status"),
            (2, "grenade_launcher_status"),
        ] {
            let value = settings.read_i32(section, status, 0);
            let name = rt.removable_addon(section, mask).map(str::to_owned);
            if value == 2 {
                let addon = name
                    .as_ref()
                    .unwrap_or_else(|| panic!("{section}/{status}"));
                let item = rt.give_weapon_item(addon, 0, 0).unwrap();
                let before = rt.inventory.total_weight_kg();
                assert!(
                    rt.attach_active_addon(source_uid(&rt, item)).unwrap(),
                    "{section}/{addon}"
                );
                assert!(rt.client_item(item).is_none());
                assert_eq!(rt.client_item(id).unwrap().addon_flags & mask, mask);
                assert!(
                    (rt.inventory.total_weight_kg() - before).abs() < 0.0001,
                    "mount mass {section}/{addon}"
                );
                let op = rt.hud_weapon.active_weapon().operation.as_ref().unwrap();
                if mask == 4 {
                    assert!(op.silenced && !op.hidden_bones.contains(&"wpn_silencer"));
                }
                if mask == 1 {
                    assert!(op.scope_fov.is_some() && op.scope_texture.is_some());
                }
            }
            if mask == 2 && (value == 1 || value == 2) {
                assert!(
                    rt.inventory.switch_launcher(&mut rt.hud_weapon),
                    "{section}"
                );
                charges += exercise_feeds(
                    &mut rt,
                    id,
                    settings.read_str(section, "grenade_class").unwrap(),
                    true,
                );
                assert!(rt.inventory.switch_launcher(&mut rt.hud_weapon));
            }
            if let Some(name) = name {
                let before = rt.inventory.total_weight_kg();
                assert!(rt.detach_active_addon(mask).unwrap());
                assert!(
                    (rt.inventory.total_weight_kg() - before).abs() < 0.0001,
                    "remove mass {section}/{name}"
                );
                assert_eq!(rt.client_item(id).unwrap().addon_flags & mask, 0);
                assert!(!rt.detach_active_addon(mask).unwrap());
                remove_supply(&mut rt, &name);
                addons += 1;
            }
        }
        if settings.read_str(section, "parent_section") == Some(section.as_str()) {
            for name in settings
                .read_str(section, "scopes")
                .unwrap_or("")
                .split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty() && *n != "none")
            {
                let item = rt.give_weapon_item(name, 0, 0).unwrap();
                assert!(
                    rt.attach_active_addon(source_uid(&rt, item)).unwrap(),
                    "{section}/{name}"
                );
                assert_eq!(
                    rt.hud_weapon.active_weapon().section,
                    format!("{section}_{name}")
                );
                assert!(rt.detach_active_addon(1).unwrap());
                assert_eq!(&rt.hud_weapon.active_weapon().section, section);
                remove_supply(&mut rt, name);
                optics += 1;
            }
        }
        let final_id = rt.inventory.item(uid).unwrap().source_id.unwrap() as u16;
        rt.alife.as_mut().unwrap().remove_entity(final_id).unwrap();
        rt.sync_item_views().unwrap();
        if n % 100 == 99 {
            eprintln!("{} sections checked, {pairs} feeds", n + 1);
        }
    }
    eprintln!(
        "checked {pairs} feeds, {charges} secondary charges, {addons} native attachments, {optics} script optics"
    );
    assert_eq!(modes_checked, 1035);
    assert_eq!((pairs, charges, addons, optics), (4245, 213, 395, 281));
    rt.destroy_session_entities();
}

#[test]
#[ignore = "uses the original CBolt callback and economy definitions"]
fn stock_bolts_follow_economy_and_do_not_create_pickups_in_unlimited_mode() {
    let (_guard, vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let vfs = std::sync::Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut rt = EngineRuntime::new(config, false).unwrap();
    rt.attach_vfs(vfs.clone());
    rt.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    for eco in [1, 2, 3, 1] {
        rt.execute_script(
            format!("game_difficulties.setup_eco_factors({eco})").as_bytes(),
            "@economy",
        )
        .unwrap();
        assert_eq!(
            rt.scripts.bolt_is_limited(0, eco).unwrap(),
            eco == 3,
            "eco {eco}"
        );
    }
    rt.start_game_from_vfs(&vfs, None, None).unwrap();
    assert_eq!(rt.inventory.weapon_degradation, 0.5);
    let pistol = rt.give_weapon_item("wpn_fort", 5, 0).unwrap();
    let uid = source_uid(&rt, pistol);
    assert!(
        rt.inventory
            .equip_item(uid, EquipmentSlot::Pistol, Some(&mut rt.hud_weapon), None)
    );
    let wear = rt
        .hud_weapon
        .active_weapon()
        .operation
        .as_ref()
        .unwrap()
        .wear;
    assert!(wear[0] > 0.0);
    for (eco, scale) in [(2, 0.75), (3, 1.0), (1, 0.5)] {
        rt.execute_script(
            format!("game_difficulties.setup_eco_factors({eco})\ngame_difficulties.set_weapon_degradation()").as_bytes(),
            "@wear",
        ).unwrap();
        rt.apply_script_console().unwrap();
        assert_eq!(rt.inventory.weapon_degradation, scale);
        let expected = wear.map(|value| value * 2. * scale);
        assert_eq!(
            rt.hud_weapon
                .active_weapon()
                .operation
                .as_ref()
                .unwrap()
                .wear,
            expected
        );
        let item = rt.alife.as_ref().unwrap().server_item(pistol).unwrap();
        assert_eq!(
            rt.inventory
                .server_weapon_spec(item)
                .operation
                .unwrap()
                .wear,
            expected
        );
    }
    for section in ["bolt", "bolt_bullet"] {
        let id = rt.give_weapon_item(section, 0, 0).unwrap();
        let uid = source_uid(&rt, id);
        assert!(rt.inventory.equip_item(
            uid,
            EquipmentSlot::NativeSlot(6),
            Some(&mut rt.hud_weapon),
            None
        ));
        assert_eq!(rt.hud_weapon.active_slot, 6);
        rt.hud_weapon.ensure_active_ogfs_loaded(&vfs);
        for limited in [false, true] {
            let eco = if limited { 3 } else { 1 };
            rt.execute_script(
                format!("game_difficulties.setup_eco_factors({eco})").as_bytes(),
                "@economy",
            )
            .unwrap();
            let mut input = EngineInput::new();
            input.on_mouse_down(MouseButton::Left);
            action(&mut rt, &input, 0.01);
            assert!(
                rt.hud_weapon.action_duration().is_some(),
                "{section} throw_begin"
            );
            action(&mut rt, &EngineInput::new(), 1.);
            action(&mut rt, &EngineInput::new(), 1.);
            let manager = rt.alife.as_mut().unwrap();
            let missiles = manager
                .server_items()
                .values()
                .filter(|s| s.section == section && s.thrown.is_some())
                .map(|s| s.id)
                .collect::<Vec<_>>();
            assert_eq!(missiles.len(), 1);
            let projectile = missiles[0];
            assert_eq!(projectile == id, limited);
            assert_eq!(manager.server_item(id).unwrap().attached, !limited);
            assert_eq!(rt.inventory.item(uid).is_none(), limited);
            assert!(
                !manager
                    .export_to_scop(None)
                    .entities
                    .iter()
                    .any(|e| e.id() == projectile)
            );
            assert_eq!(rt.client_item(projectile).unwrap().can_take, limited);
            rt.execute_script(format!("assert(not alife():object({projectile}):can_save()); assert(level.object_by_id({projectile}):Useful()=={limited})").as_bytes(),"@check_bolt").unwrap();
            rt.advance_grenades(0.1);
            let manager = rt.alife.as_mut().unwrap();
            assert_ne!(
                manager.server_item(projectile).unwrap().position,
                rt.camera.position
            );
            assert_eq!(manager.take_item(projectile), limited);
            if limited {
                assert!(manager.server_item(id).unwrap().thrown.is_none());
            }
            manager.remove_entity(projectile).unwrap();
            rt.sync_item_views().unwrap();
        }
    }
    rt.destroy_session_entities();
}
