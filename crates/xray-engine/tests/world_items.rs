//! Installed resources only. Never write into the game's data or save directory.
#[path = "../../test_support/stock_overlay.rs"]
mod stock_overlay;

use xray_formats::vfs_bridge::load_system_ltx_from_vfs;

#[test]
#[ignore = "requires XRAY_ANOMALY_ROOT"]
fn stock_item_sections() {
    let (_guard, vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let settings = load_system_ltx_from_vfs(&vfs).unwrap();
    for (section, class, size) in [
        ("wpn_pm", "WP_PM", Some("8")),
        ("wpn_fort", "WP_PM", Some("12")),
        ("wpn_ak74u", "WP_AK74", Some("30")),
        ("bandage", "II_FOOD", None),
        ("medkit", "II_FOOD", None),
        ("medkit_army", "II_FOOD", None),
        ("antirad", "II_FOOD", None),
    ] {
        assert_eq!(settings.read_str(section, "class"), Some(class));
        assert_eq!(settings.read_str(section, "ammo_mag_size"), size);
        assert!(settings.read_str(section, "visual").is_some());
    }
    assert_eq!(settings.read_str("medkit", "max_uses"), Some("2"));
}
use std::{path::PathBuf, process::Command, sync::Arc};
use xray_engine::{
    EngineConfig, EngineRuntime, MouseButton,
    ui_inventory::{EquipmentSlot, UseTarget},
    window::WindowEvent,
};
use xray_formats::spawns::INVALID_OBJECT_ID;

fn find(rt: &EngineRuntime, name: &str) -> u16 {
    let manager = rt.alife.as_ref().unwrap();
    let mut found = manager.server_items().values().filter(|s| s.name == name);
    let id = found.next().unwrap_or_else(|| panic!("missing {name}")).id;
    assert!(found.next().is_none(), "duplicate {name}");
    id
}

fn check(rt: &mut EngineRuntime, id: u16, owner: u16) {
    let m = rt.alife.as_ref().unwrap();
    let s = m.server_item(id).unwrap();
    let c = rt.client_item(id).unwrap();
    let live = m.entity(id).unwrap();
    assert_eq!(
        (s.parent_id, c.parent, live.parent_id),
        (owner, owner, owner)
    );
    assert_eq!(live.source_scop.as_ref().unwrap().parent_id(), owner);
    assert_eq!((s.id, c.id, live.id), (id, id, id));
    assert_eq!(s.position, c.position);
    assert_eq!(s.position, live.position);
    assert_eq!(s.condition, c.condition);
    assert!(m.new_game_server_ids().unwrap().is_reserved(id));
    let owned = usize::from(owner == 0);
    assert_eq!(
        m.server_actor()
            .unwrap()
            .children
            .iter()
            .filter(|&&n| n == id)
            .count(),
        owned
    );
    assert_eq!(
        rt.inventory
            .items
            .iter()
            .filter(|e| e.source_id == Some(i64::from(id)))
            .count(),
        owned
    );
    assert!(s.script_clsid >= 0);
    assert_eq!(s.attached, owner != INVALID_OBJECT_ID);
    assert_eq!(s.ammo_type, c.ammo_type);
    assert_eq!(s.addon_flags, c.addon_flags);
    assert_eq!(s.grenade_mode, c.grenade_mode);
    assert_eq!(s.grenade_feed, c.grenade_feed);
    assert_eq!(s.fire_mode_index, c.fire_mode_index);
    assert_eq!(s.upgrades, c.upgrades);
    assert_eq!(s.jammed, c.jammed);
    assert_eq!(
        s.game_vertex_id,
        live.source_scop.as_ref().unwrap().game_vertex_id()
    );
    assert_eq!(s.position, live.source_scop.as_ref().unwrap().position());
    assert_eq!(
        m.graph_objects_on_level(m.level_id.unwrap())
            .is_some_and(|ids| ids.contains(&id)),
        owner == INVALID_OBJECT_ID
    );
    let is_box = s.is_ammo_box();
    let cap = s.ammo_magsize;
    let rounds = s.ammo_elapsed;
    let uses = s.remaining_uses.unwrap_or_default();
    let script = format!(
        r#"
        local s=assert(alife():object({id}))
        local c=assert(debug.getregistry()['xray.engine.client_objects'][{id}])
        assert(s.id=={id} and s.parent_id=={owner} and s.online)
        assert(c.id=={id} and c.parent_id=={owner} and c:section_name()==s:section_name())
        assert(c.condition==s.condition)
        if {owner} ~= 65535 then
            local parent=assert(alife():object(s.parent_id))
            assert(parent.id=={owner} and s.m_game_vertex_id==parent.m_game_vertex_id)
            assert(debug.getregistry()['xray.engine.client_objects'][c.parent_id].id==parent.id)
        end
        if {is_box} then
            assert(s.a_elapsed=={rounds} and s.box_size=={cap})
            assert(c:box_curr()=={rounds} and c:box_size()=={cap})
        elseif {cap}>0 then
            assert(s:get_ammo_elapsed()=={rounds} and s:get_ammo_magsize()=={cap})
            assert(c.ammo_elapsed=={rounds} and c.ammo_mag_size=={cap})
            assert(c.ammo_type==s.ammo_type and c.addon_flags==s.addon_flags)
        else
            assert(c:GetRemainingUses()=={uses})
        end
    "#
    );
    rt.execute_script(script.as_bytes(), "@item_check").unwrap();
}

// Move the player, never the source object. Select an unobstructed approach
// using the real CFORM and normal picking cone, without injecting a hover target.
fn approach(rt: &mut EngineRuntime, id: u16) {
    approach_after_steps(rt, id, 4)
}

fn approach_after_steps(rt: &mut EngineRuntime, id: u16, steps: usize) {
    let [x, y, z] = rt.client_item(id).unwrap().position;
    let mut visible = 0;
    for radius in [1.25, 0.8, 1.8, 0.55, 2.2, 2.7] {
        for step in 0..16 {
            let yaw = step as f32 * std::f32::consts::TAU / 16.;
            let mut feet = [x - radius * yaw.sin(), y, z - radius * yaw.cos()];
            let Some(floor) = rt.world.as_ref().unwrap().ground_height_at(feet, 2.) else {
                continue;
            };
            feet[1] = floor;
            rt.physics.feet_position = feet;
            rt.physics.velocity = [0.; 3];
            // E is handled after physics. Reject approaches that only work
            // before the capsule settles against the level geometry.
            let world = rt.world.as_ref().unwrap();
            let bvh = world.cform.as_ref().map(|model| model.build_bvh());
            for _ in 0..steps {
                rt.physics
                    .step([0.; 2], 0., false, false, rt.config.fixed_dt, bvh.as_ref());
            }
            rt.camera.position = rt.physics.eye_position();
            let dx = x - rt.camera.position[0];
            let dy = y + 0.15 - rt.camera.position[1];
            let dz = z - rt.camera.position[2];
            rt.camera.yaw = dx.atan2(dz);
            rt.camera.pitch = dy.atan2(dx.hypot(dz));
            let d = dy.hypot(dx.hypot(dz));
            if rt
                .world
                .as_ref()
                .unwrap()
                .raycast_cform(rt.camera.position, rt.camera.forward(), d - 0.04, false)
                .is_some()
            {
                continue;
            }
            visible += 1;
            if matches!(rt.inventory.scan_use_target(rt.camera.position,rt.camera.forward(),rt.alife.as_ref()),Some(UseTarget::Pickup{entity_id,..}) if entity_id==id)
            {
                return;
            }
        }
    }
    panic!(
        "cannot approach {id} at {x},{y},{z}, visible={visible} target={:?}",
        rt.inventory.hover_target
    );
}

#[test]
#[ignore = "prepares an isolated save for the visible Fort test"]
fn prepare_visible_fort_fixture() {
    let directory = PathBuf::from(
        std::env::var_os("XRAY_VISIBLE_FORT_PROFILE").expect("isolated test profile"),
    );
    let (_guard, vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let vfs = Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, false).unwrap();
    runtime.attach_vfs(vfs.clone());
    runtime.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    runtime.set_save_directory(directory.join("appdata/savedgames"));
    runtime.start_game_from_vfs(&vfs, None, None).unwrap();
    assert!(runtime.unload_active_weapon().unwrap());
    let fort = find(&runtime, "esc_wpn_fort");
    approach_after_steps(&mut runtime, fort, 90);
    assert!(runtime.physics.grounded);
    assert_eq!(runtime.client_item(fort).unwrap().parent, u16::MAX);
    runtime.save_game("fort_on_ground").unwrap();
}

#[test]
#[ignore = "requires installed Anomaly resources and a DX12 device"]
fn stock_fort_dx12_inventory_and_hud() {
    let (_guard, vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let vfs = Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    config.window.width = 1280;
    config.window.height = 720;
    let mut rt = EngineRuntime::new(config, true).unwrap();
    rt.attach_vfs(vfs.clone());
    rt.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    rt.start_game_from_vfs(&vfs, None, None).unwrap();
    let fort = find(&rt, "esc_wpn_fort");
    approach(&mut rt, fort);
    rt.step_frame().unwrap();
    let before = rt
        .render_bridge
        .as_ref()
        .unwrap()
        .last_stats
        .gbuffer_dynamic_draws;
    key(&mut rt, 0x45);
    check(&mut rt, fort, 0);
    let after = rt
        .render_bridge
        .as_ref()
        .unwrap()
        .last_stats
        .gbuffer_dynamic_draws;
    eprintln!("world dynamic draws {before} -> {after}");
    assert!(after < before);
    rt.inventory.set_open(true, None);
    rt.step_frame().unwrap();
    let layout = rt.inventory.layout(rt.window.width(), rt.window.height());
    let item = rt
        .inventory
        .items
        .iter()
        .find(|it| it.source_id == Some(i64::from(fort)))
        .unwrap();
    let (col, row) = item.grid_pos.unwrap();
    let [x, y] = layout.grid_cell_center(col, row, item.grid_size.0, item.grid_size.1);
    rt.window
        .push_synthetic_event(WindowEvent::MouseMove { x, y });
    click(&mut rt, MouseButton::Right);
    let pistol = rt.inventory.item_in_slot(EquipmentSlot::Pistol).unwrap();
    assert_eq!(pistol.source_id, Some(i64::from(fort)));
    let ui = rt
        .render_bridge
        .as_ref()
        .unwrap()
        .last_stats
        .ui_elements_drawn;
    assert!(ui > 0);
    rt.inventory.set_open(false, None);
    rt.step_frame().unwrap();
    let stats = rt.render_bridge.as_ref().unwrap().last_stats;
    eprintln!(
        "inventory elements={ui}, weapon draws={}, HUD elements={}",
        stats.hud_weapon_draws, stats.ui_elements_drawn
    );
    assert!(stats.hud_weapon_draws > 0 && stats.ui_elements_drawn > 0);
    let weapon = rt.hud_weapon.active_weapon();
    assert_eq!(
        (
            weapon.section.as_str(),
            weapon.ammo_in_clip,
            weapon.clip_capacity
        ),
        ("wpn_fort", 0, 12)
    );
    let rifle = rt.give_weapon_item("wpn_ak74_1p29", 12, 0).unwrap();
    equip(&mut rt, rifle, EquipmentSlot::PrimaryWeapon);
    rt.window.push_synthetic_event(WindowEvent::MouseDown {
        button: MouseButton::Right,
    });
    for _ in 0..90 {
        assert!(rt.step_frame().unwrap());
        if rt.hud_weapon.ads_blend > 0.95 {
            break;
        }
    }
    let stats = rt.render_bridge.as_ref().unwrap().last_stats;
    assert_eq!(stats.scope_layers_drawn, 3);
    assert_eq!(stats.hud_weapon_draws, 0);
    assert!(rt.camera.fov_deg < 16.);
    rt.window.push_synthetic_event(WindowEvent::MouseUp {
        button: MouseButton::Right,
    });
    for _ in 0..30 {
        assert!(rt.step_frame().unwrap());
        if rt.hud_weapon.ads_blend <= 0.95 {
            break;
        }
    }
    let stats = rt.render_bridge.as_ref().unwrap().last_stats;
    assert_eq!(stats.scope_layers_drawn, 0);
    assert!(stats.hud_weapon_draws > 0);
    let initial = rt.hud_weapon.shots_fired;
    rt.window.push_synthetic_event(WindowEvent::MouseDown {
        button: MouseButton::Left,
    });
    assert!(rt.step_frame().unwrap());
    rt.window.push_synthetic_event(WindowEvent::MouseUp {
        button: MouseButton::Left,
    });
    let mut peak = 0;
    for _ in 0..15 {
        assert!(rt.step_frame().unwrap());
        let stats = rt.render_bridge.as_ref().unwrap().last_stats;
        assert!(stats.weapon_particle_instances_drawn <= stats.particle_instances_drawn);
        peak = peak.max(stats.weapon_particle_instances_drawn);
    }
    assert_eq!(rt.hud_weapon.shots_fired, initial + 1);
    assert_eq!(rt.client_item(rifle).unwrap().rounds, 11);
    eprintln!("AK74 textured weapon particles, peak instances = {peak}");
    assert!(
        peak > 0,
        "no textured particles submitted to DX12 after the shot"
    );
    rt.renderer.as_mut().unwrap().wait_for_gpu().unwrap();
    rt.destroy_session_entities();
}

fn key(rt: &mut EngineRuntime, vk: usize) {
    rt.window.push_synthetic_event(WindowEvent::KeyDown { vk });
    assert!(rt.step_frame().unwrap());
    rt.window.push_synthetic_event(WindowEvent::KeyUp { vk });
    assert!(rt.step_frame().unwrap());
}

fn equip(rt: &mut EngineRuntime, id: u16, slot: EquipmentSlot) {
    let uid = rt
        .inventory
        .items
        .iter()
        .find(|it| it.source_id == Some(i64::from(id)))
        .unwrap()
        .uid;
    assert!(
        rt.inventory
            .equip_item(uid, slot, Some(&mut rt.hud_weapon), None)
    );
    assert_eq!(rt.inventory.item_in_slot(slot).unwrap().uid, uid);
}

fn click(rt: &mut EngineRuntime, button: MouseButton) {
    rt.window
        .push_synthetic_event(WindowEvent::MouseDown { button });
    assert!(rt.step_frame().unwrap());
    rt.window
        .push_synthetic_event(WindowEvent::MouseUp { button });
    assert!(rt.step_frame().unwrap());
}

fn cycle(rt: &mut EngineRuntime, id: u16, slot: EquipmentSlot) {
    check(rt, id, INVALID_OBJECT_ID);
    let initial = rt.client_item(id).unwrap().clone();
    eprintln!(
        "cycle={} at {:?} capacity={} rounds={} condition={} uses={:?}",
        initial.name,
        initial.position,
        initial.capacity,
        initial.rounds,
        initial.condition,
        initial.uses
    );
    approach(rt, id);
    key(rt, 0x45);
    check(rt, id, 0);
    equip(rt, id, slot);
    assert!(
        rt.inventory
            .unequip_slot(slot, Some(&mut rt.hud_weapon), None)
    );
    equip(rt, id, slot);
    rt.inventory.set_open(true, None);
    let [x, y] = rt
        .inventory
        .layout(rt.window.width(), rt.window.height())
        .slot_center(slot)
        .unwrap();
    rt.window
        .push_synthetic_event(WindowEvent::MouseMove { x, y });
    click(rt, MouseButton::Left);
    assert_eq!(
        rt.inventory.selected_uid,
        Some(rt.inventory.item_in_slot(slot).unwrap().uid)
    );
    key(rt, 0x2e);
    assert!(
        rt.inventory.selected_uid.is_none(),
        "drop failed for {} at {:?}, level {:?} ai={} yaw={} input={}",
        initial.name,
        rt.physics.feet_position,
        rt.alife.as_ref().unwrap().level_id,
        rt.world.as_ref().unwrap().level_ai.is_some(),
        rt.camera.yaw,
        rt.inventory.open
    );
    rt.inventory.set_open(false, None);
    check(rt, id, INVALID_OBJECT_ID);
    approach(rt, id);
    assert!(rt.interact().unwrap());
    check(rt, id, 0);
    equip(rt, id, slot);
    let now = rt.client_item(id).unwrap();
    assert_eq!(
        (now.class, now.condition, now.rounds, now.capacity, now.uses),
        (
            initial.class,
            initial.condition,
            initial.rounds,
            initial.capacity,
            initial.uses
        )
    );
}
#[test]
#[ignore = "uses the installed Cordon and a second engine process"]
fn stock_world_items_restart() {
    let Some(stage) = std::env::var_os("XRAY_ITEM_STAGE") else {
        let dir = std::env::temp_dir().join(format!(
            "xray_item_restart_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        for phase in ["save", "load"] {
            let result = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "stock_world_items_restart",
                    "--nocapture",
                ])
                .env("XRAY_ITEM_STAGE", phase)
                .env("XRAY_ITEM_DIR", &dir)
                .status()
                .unwrap();
            assert!(result.success(), "{phase} process failed {result}");
        }
        std::fs::remove_dir_all(dir).unwrap();
        return;
    };
    let dir = PathBuf::from(std::env::var_os("XRAY_ITEM_DIR").unwrap());
    let (_guard, mut vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    vfs.mount_app_data_dir(&dir);
    let vfs = Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut rt = EngineRuntime::new(config, false).unwrap();
    rt.attach_vfs(vfs.clone());
    rt.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    rt.set_save_directory(dir.join("savedgames"));
    let loading = stage == "load";
    rt.start_game_from_vfs(&vfs, None, loading.then_some("savedgames/quicksave.scop"))
        .unwrap();
    let manager = rt.alife.as_ref().unwrap();
    assert_eq!(manager.level_name, "l01_escape");
    let actor = manager.host_actor().unwrap();
    assert_eq!(actor.id, 0);
    if loading {
        let bytes = vfs.read_bytes("savedgames/quicksave.scop").unwrap();
        let save = xray_formats::scop::ScopSaveFile::parse(&bytes).unwrap();
        assert_eq!(rt.physics.feet_position, save.header.actor_stats.position);
        assert_eq!(actor.health, save.header.actor_stats.health);
    } else {
        let (_, position, _, _) =
            xray_engine::game_loop::resolve_start_location_from_vfs(&vfs, "rookie_village", None)
                .unwrap();
        assert_eq!(rt.physics.feet_position, position);
    }
    let fort = find(&rt, "esc_wpn_fort");
    let pm = rt
        .alife
        .as_ref()
        .unwrap()
        .server_items()
        .values()
        .find(|it| it.parent_id == 0 && it.section == "wpn_pm")
        .unwrap()
        .id;
    let rifle = find(&rt, "esc_wpn_ak74u");
    let bandage = find(&rt, "esc_bandage");
    let medkit = find(&rt, "esc_medkit");
    let identities = format!("{pm} {fort} {rifle} {bandage} {medkit}");
    eprintln!(
        "phase={stage:?} PID={} IDs={identities}",
        std::process::id()
    );
    check(&mut rt, pm, 0);
    assert_eq!(rt.client_item(pm).unwrap().capacity, 8);
    if !loading {
        equip(&mut rt, pm, EquipmentSlot::Pistol);
        assert_eq!(rt.hud_weapon.active_weapon().ammo_in_clip, 8);
        click(&mut rt, MouseButton::Left);
        assert!(rt.client_item(pm).unwrap().condition < 1.);
        rt.execute_script(
            format!(
                r#"
            local gun=debug.getregistry()["xray.engine.client_objects"][{pm}]
            assert(not gun:install_upgrade("up_firsta_ak74u"))
            assert(gun:install_upgrade("up_firsta_pm"))
            assert(not gun:install_upgrade("up_firsta_pm"))
            assert(gun:has_upgrade("up_firsta_pm"))
            gun:set_condition(0.875)
        "#
            )
            .as_bytes(),
            "@weapon_upgrades",
        )
        .unwrap();
        rt.step_frame().unwrap();
        assert_eq!(rt.hud_weapon.active_weapon().rpm, 343.);
    }
    assert_eq!(rt.client_item(pm).unwrap().condition, 0.875);
    assert_eq!(rt.client_item(pm).unwrap().upgrades, ["up_firsta_pm"]);
    rt.execute_script(
        format!("assert(alife():object({pm}):has_upgrade('up_firsta_pm'))").as_bytes(),
        "@check_upgrade",
    )
    .unwrap();
    assert_eq!(rt.client_item(pm).unwrap().rounds, 7);
    check(&mut rt, pm, 0);
    let item = rt.alife.as_ref().unwrap().server_item(fort).unwrap();
    assert_eq!(item.spawn_id, 15761);
    assert_eq!(item.class(), "WP_PM");
    assert_eq!((item.ammo_elapsed, item.ammo_magsize), (0, 12));
    assert!((item.condition - 37. / 255.).abs() < 1e-5);
    if !loading {
        assert_eq!(item.game_vertex_id, 362);
        assert!((item.position[0] - 343.03403).abs() < 0.001);
        assert!(rt.interact().is_ok_and(|ok| !ok));
        approach(&mut rt, fort);
        let cols = rt.inventory.grid_cols;
        rt.inventory.grid_cols = 1;
        assert!(!rt.interact().unwrap());
        check(&mut rt, fort, INVALID_OBJECT_ID);
        rt.inventory.grid_cols = cols;
        cycle(&mut rt, fort, EquipmentSlot::Pistol);
        cycle(&mut rt, rifle, EquipmentSlot::PrimaryWeapon);
        assert_eq!(rt.hud_weapon.active_weapon().clip_capacity, 30);
        let first = rt.give_weapon_item("ammo_5.45x39_fmj", 5, 0).unwrap();
        let second = rt.give_weapon_item("ammo_5.45x39_fmj", 15, 0).unwrap();
        let last = rt.give_weapon_item("ammo_5.45x39_fmj", 13, 0).unwrap();
        let other = rt.give_weapon_item("ammo_5.45x39_ap", 7, 0).unwrap();
        let sil = rt.give_weapon_item("wpn_sil_pbs4", 0, 0).unwrap();
        let uid = rt
            .inventory
            .items
            .iter()
            .find(|e| e.source_id == Some(i64::from(sil)))
            .unwrap()
            .uid;
        assert!(rt.attach_active_addon(uid).unwrap());
        assert!(rt.client_item(sil).is_none());
        assert_eq!(rt.client_item(rifle).unwrap().addon_flags & 4, 4);
        check(&mut rt, first, 0);
        assert_eq!(rt.hud_weapon.active_weapon().reserve_ammo, 33);
        key(&mut rt, 0x52);
        for _ in 0..60 {
            rt.timer.simulate_elapsed(0.1);
            rt.step_frame().unwrap();
            if rt.hud_weapon.active_weapon().ammo_in_clip == 30 {
                break;
            }
        }
        assert_eq!(rt.client_item(rifle).unwrap().rounds, 30);
        for id in [first, second] {
            assert!(rt.client_item(id).is_none());
            assert!(!rt.scripts.has_server_object(id).unwrap());
        }
        key(&mut rt, 0xDD);
        let mode = rt
            .alife
            .as_ref()
            .unwrap()
            .server_item(rifle)
            .unwrap()
            .fire_mode_index;
        std::fs::write(dir.join("ammo"), format!("{last} {other} {mode}")).unwrap();
        cycle(&mut rt, bandage, EquipmentSlot::QuickSlot(0));
        cycle(&mut rt, medkit, EquipmentSlot::QuickSlot(1));
        assert!(
            rt.inventory
                .use_quick_slot(1, Some(&mut rt.hud_weapon), rt.alife.as_mut(), None)
                .is_some()
        );
        rt.step_frame().unwrap();
        assert_eq!(rt.client_item(medkit).unwrap().uses, Some(1));
        equip(&mut rt, fort, EquipmentSlot::Pistol);
        let shotgun = rt.give_weapon_item("wpn_spas12", 2, 0).unwrap();
        equip(&mut rt, shotgun, EquipmentSlot::SecondaryWeapon);
        let slug = rt.give_weapon_item("ammo_12x76_zhekan", 1, 0).unwrap();
        key(&mut rt, 0x59); // Y selects the available alternate cartridge
        for _ in 0..180 {
            rt.timer.simulate_elapsed(0.1);
            rt.step_frame().unwrap();
            if rt.hud_weapon.state == xray_engine::hud_weapon::WeaponState::Idle {
                break;
            }
        }
        assert!(rt.client_item(slug).is_none());
        assert_eq!(
            rt.alife
                .as_ref()
                .unwrap()
                .server_item(shotgun)
                .unwrap()
                .cartridges,
            [0, 0, 3]
        );
        let groza = rt.give_weapon_item("wpn_groza", 11, 3).unwrap();
        equip(&mut rt, groza, EquipmentSlot::SecondaryWeapon);
        let charge = rt.give_weapon_item("ammo_vog-25_bad", 1, 0).unwrap();
        key(&mut rt, 0x56);
        assert!(rt.client_item(groza).unwrap().grenade_mode);
        key(&mut rt, 0x52);
        for _ in 0..120 {
            rt.timer.simulate_elapsed(0.1);
            rt.step_frame().unwrap();
            if rt.client_item(groza).unwrap().grenade_feed == 65 {
                break;
            }
        }
        assert!(rt.client_item(charge).is_none());
        let optic = rt.give_weapon_item("kobra", 0, 0).unwrap();
        let scoped = rt.give_weapon_item("wpn_ak74_1p29", 19, 6).unwrap();
        let dropped_uid = rt
            .inventory
            .items
            .iter()
            .find(|it| it.source_id == Some(i64::from(scoped)))
            .unwrap()
            .uid;
        assert!(rt.drop_inventory_item(dropped_uid).unwrap());
        std::fs::write(
            dir.join("special"),
            format!("{shotgun} {groza} {optic} {scoped}"),
        )
        .unwrap();
        equip(&mut rt, fort, EquipmentSlot::Pistol);
        // Save the dropped objects, the equipped weapons and the
        // partially used medkit on the actor. Only the test reads this oracle.
        let uid = rt
            .inventory
            .item_in_slot(EquipmentSlot::QuickSlot(0))
            .unwrap()
            .uid;
        assert!(rt.drop_inventory_item(uid).unwrap());
        check(&mut rt, bandage, INVALID_OBJECT_ID);
        let location = rt.client_item(bandage).unwrap().position;
        std::fs::write(dir.join("drop"), location.map(f32::to_le_bytes).concat()).unwrap();
        rt.save_game("world_items").unwrap();
        key(&mut rt, 0x74); // F5 must also export both companions.
        assert!(dir.join("savedgames/quicksave.scop").is_file());
        assert!(dir.join("savedgames/quicksave.scoc").is_file());
        std::fs::write(dir.join("ids"), &identities).unwrap();
    } else {
        assert_eq!(
            std::fs::read_to_string(dir.join("ids")).unwrap(),
            identities
        );
    }
    check(&mut rt, bandage, INVALID_OBJECT_ID);
    assert_eq!(
        std::fs::read(dir.join("drop")).unwrap(),
        rt.client_item(bandage)
            .unwrap()
            .position
            .map(f32::to_le_bytes)
            .concat()
    );
    if loading {
        approach(&mut rt, bandage);
        assert!(rt.interact().unwrap());
        check(&mut rt, bandage, 0);
        equip(&mut rt, bandage, EquipmentSlot::QuickSlot(0));
    }
    let [shotgun, groza, optic, scoped]: [u16; 4] = std::fs::read_to_string(dir.join("special"))
        .unwrap()
        .split_whitespace()
        .map(|s| s.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let check_special = |rt: &mut EngineRuntime| {
        for id in [shotgun, groza, optic] {
            check(rt, id, 0);
        }
        assert_eq!(
            rt.alife
                .as_ref()
                .unwrap()
                .server_item(shotgun)
                .unwrap()
                .cartridges,
            [0, 0, 3]
        );
        assert_eq!(rt.client_item(shotgun).unwrap().rounds, 3);
        assert_eq!(rt.client_item(optic).unwrap().section, "kobra");
        let g = rt.client_item(groza).unwrap();
        assert_eq!(
            (g.rounds, g.ammo_type, g.grenade_mode, g.grenade_feed),
            (11, 3, true, 65)
        );
        let dropped = rt.alife.as_ref().unwrap().server_item(scoped).unwrap();
        assert_eq!(
            (
                dropped.section.as_str(),
                dropped.parent_id,
                dropped.ammo_elapsed,
                dropped.ammo_type
            ),
            ("wpn_ak74_1p29", INVALID_OBJECT_ID, 19, 6)
        );
    };
    check_special(&mut rt);
    check(&mut rt, scoped, INVALID_OBJECT_ID);
    let ammo = std::fs::read_to_string(dir.join("ammo"))
        .unwrap()
        .split_whitespace()
        .map(|s| s.parse::<u16>().unwrap())
        .collect::<Vec<_>>();
    for (id, count) in [(ammo[0], 3), (ammo[1], 7), (rifle, 30)] {
        check(&mut rt, id, 0);
        assert_eq!(rt.client_item(id).unwrap().rounds, count);
    }
    assert_eq!(rt.client_item(rifle).unwrap().addon_flags & 4, 4);
    assert_eq!(
        rt.alife
            .as_ref()
            .unwrap()
            .server_item(rifle)
            .unwrap()
            .fire_mode_index,
        ammo[2] as u8
    );
    for id in [pm, fort, rifle, medkit] {
        check(&mut rt, id, 0);
    }
    let active = rt.hud_weapon.active_weapon();
    assert_eq!(active.section, "wpn_fort");
    assert_eq!(
        (
            active.ammo_in_clip,
            active.clip_capacity,
            active.reserve_ammo
        ),
        (0, 12, 0)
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
        Some(i64::from(rifle))
    );
    assert_eq!(
        rt.inventory
            .item_in_slot(EquipmentSlot::QuickSlot(1))
            .unwrap()
            .remaining_uses,
        Some(1)
    );
    if loading {
        assert!(
            rt.inventory
                .use_quick_slot(1, Some(&mut rt.hud_weapon), rt.alife.as_mut(), None)
                .is_some()
        );
        rt.step_frame().unwrap();
        let mgr = rt.alife.as_ref().unwrap();
        assert!(mgr.entity(medkit).is_none());
        assert!(!mgr.server_actor().unwrap().children.contains(&medkit));
        assert!(!mgr.new_game_server_ids().unwrap().is_reserved(medkit));
        assert!(rt.client_item(medkit).is_none());
        assert!(!rt.scripts.has_server_object(medkit).unwrap());
        assert!(!rt.scripts.has_client_object(medkit).unwrap());

        // Transfer between actual levels without supplying artificial graph IDs.
        let mgr = rt.alife.as_ref().unwrap();
        let left = find(&rt, "esc_medkit_0000");
        let graph = mgr.game_graph().unwrap();
        let dest = graph
            .header
            .levels
            .iter()
            .find(|level| level.name == "l02_garbage")
            .unwrap();
        let pos = graph
            .vertices
            .iter()
            .find(|v| v.level_id == dest.id)
            .unwrap()
            .local_point;
        let dest_id = dest.id;
        let count = mgr.server_items().len();
        let remote = mgr
            .server_items()
            .values()
            .find(|item| {
                mgr.resolve_level_for_game_vertex(item.game_vertex_id)
                    .is_some_and(|(level, _)| level == dest_id)
                    && item.source_packet.as_ref().unwrap().is_online()
            })
            .unwrap()
            .id;
        assert!(rt.client_item(left).is_some());
        assert!(rt.client_item(remote).is_none());
        assert!(rt.initiate_level_transition("l02_garbage", pos, [0.; 3]));
        for _ in 0..20 {
            if !rt.level_transition.is_loading() {
                break;
            }
            assert!(rt.step_frame().unwrap());
        }
        let mgr = rt.alife.as_ref().unwrap();
        assert_eq!(mgr.level_name, "l02_garbage");
        assert_eq!(mgr.level_id, Some(dest_id));
        assert_eq!(mgr.server_items().len(), count);
        assert!(rt.client_item(left).is_none());
        assert!(!rt.scripts.has_client_object(left).unwrap());
        assert!(!rt.scripts.has_server_object(left).unwrap());
        for id in [pm, fort, rifle, bandage] {
            let item = rt.client_item(id).unwrap();
            assert_eq!(
                item.game_vertex,
                rt.alife
                    .as_ref()
                    .unwrap()
                    .server_actor()
                    .unwrap()
                    .game_vertex_id
            );
            assert_eq!(item.position, rt.physics.feet_position);
            check(&mut rt, id, 0);
        }
        check(&mut rt, remote, INVALID_OBJECT_ID);
        check_special(&mut rt);
        assert!(rt.client_item(scoped).is_none());
        for (id, count) in [(ammo[0], 3), (ammo[1], 7), (rifle, 30)] {
            check(&mut rt, id, 0);
            assert_eq!(rt.client_item(id).unwrap().rounds, count);
        }
        equip(&mut rt, rifle, EquipmentSlot::PrimaryWeapon);
        assert!(rt.detach_active_addon(4).unwrap());
        assert!(!rt.detach_active_addon(4).unwrap());
        assert_eq!(
            rt.inventory
                .items
                .iter()
                .filter(|e| e.section == "wpn_sil_pbs4")
                .count(),
            1
        );
        equip(&mut rt, fort, EquipmentSlot::Pistol);
        // Generic despawn must clean the typed registry and UI as well.
        assert!(rt.alife.as_mut().unwrap().remove_entity(bandage).is_some());
        rt.step_frame().unwrap();
        assert!(rt.client_item(bandage).is_none());
        assert!(!rt.scripts.has_server_object(bandage).unwrap());
        assert!(!rt.scripts.has_client_object(bandage).unwrap());
        let manager = rt.alife.as_ref().unwrap();
        assert!(!manager.server_actor().unwrap().children.contains(&bandage));
        assert!(!manager.new_game_server_ids().unwrap().is_reserved(bandage));
        assert!(
            rt.inventory
                .item_in_slot(EquipmentSlot::QuickSlot(0))
                .is_none()
        );
        assert_eq!(rt.hud_weapon.active_weapon().section, "wpn_fort");
        eprintln!("transition to Garbage: {} persistent objects", count);
    }
    rt.destroy_session_entities();
    assert!(rt.inventory.items.is_empty());
    assert!(rt.alife.as_ref().unwrap().server_items().is_empty());
    for id in [pm, fort, rifle, bandage, medkit] {
        assert!(!rt.scripts.has_server_object(id).unwrap());
        assert!(!rt.scripts.has_client_object(id).unwrap());
    }
}

#[test]
#[ignore = "requires installed Anomaly resources; round-trips the full weapon catalog across processes"]
fn stock_all_weapon_states_restart() {
    let Some(stage) = std::env::var_os("XRAY_WEAPON_STATE_STAGE") else {
        let dir = std::env::temp_dir().join(format!(
            "xray_weapon_states_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        for phase in ["save", "load"] {
            let result = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "stock_all_weapon_states_restart",
                    "--nocapture",
                ])
                .env("XRAY_WEAPON_STATE_STAGE", phase)
                .env("XRAY_WEAPON_STATE_DIR", &dir)
                .status()
                .unwrap();
            assert!(result.success(), "{phase} process failed {result}");
        }
        std::fs::remove_dir_all(dir).unwrap();
        return;
    };

    let dir = PathBuf::from(std::env::var_os("XRAY_WEAPON_STATE_DIR").unwrap());
    let (_guard, mut vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    vfs.mount_app_data_dir(&dir);
    let vfs = Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut rt = EngineRuntime::new(config, false).unwrap();
    rt.attach_vfs(vfs.clone());
    rt.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    rt.set_save_directory(dir.join("savedgames"));
    let loading = stage == "load";
    assert!(loading || stage == "save", "unknown test phase {stage:?}");
    rt.start_game_from_vfs(&vfs, None, loading.then_some("savedgames/weapons.scop"))
        .unwrap();

    let settings = load_system_ltx_from_vfs(&vfs).unwrap();
    let mut sections = settings
        .sections
        .keys()
        .filter(|section| {
            !section.starts_with("mp_")
                && settings
                    .read_str(section, "class")
                    .is_some_and(|class| class.starts_with("WP_"))
                && matches!(
                    settings.read_str(section, "kind"),
                    Some(
                        "w_rifle" | "w_pistol" | "w_shotgun" | "w_smg" | "w_sniper" | "w_explosive"
                    )
                )
        })
        .cloned()
        .collect::<Vec<_>>();
    sections.sort();
    assert_eq!(sections.len(), 532);

    if loading {
        let manifest = std::fs::read_to_string(dir.join("weapon_states.tsv")).unwrap();
        let rows = manifest.lines().collect::<Vec<_>>();
        assert_eq!(rows.len(), 532);
        let mut ids = std::collections::BTreeSet::new();
        for row in rows {
            let fields = row.split('\t').collect::<Vec<_>>();
            assert_eq!(fields.len(), 10, "bad saved weapon row: {row}");
            let id = fields[0].parse::<u16>().unwrap();
            let section = fields[1];
            let fire_mode = fields[2].parse::<u8>().unwrap();
            let rounds = fields[3].parse::<u16>().unwrap();
            let ammo_type = fields[4].parse::<u8>().unwrap();
            let addon_flags = fields[5].parse::<u8>().unwrap();
            let grenade_mode = fields[6] == "1";
            let grenade_feed = fields[7].parse::<u8>().unwrap();
            let condition_bits = fields[8].parse::<u32>().unwrap();
            let capacity = fields[9].parse::<u16>().unwrap();
            assert!(ids.insert(id), "duplicate restored weapon id {id}");

            let server = rt.alife.as_ref().unwrap().server_item(id).unwrap();
            let client = rt.client_item(id).unwrap();
            assert_eq!(server.section, section, "weapon id {id}");
            assert_eq!(client.section, section, "client weapon id {id}");
            assert_eq!((server.parent_id, client.parent), (0, 0), "{section}");
            assert_eq!(server.fire_mode_index, fire_mode, "{section}");
            assert_eq!(client.fire_mode_index, fire_mode, "{section}");
            assert_eq!(
                (server.ammo_elapsed, client.rounds),
                (rounds, rounds),
                "{section}"
            );
            assert_eq!(
                (server.ammo_type, client.ammo_type),
                (ammo_type, ammo_type),
                "{section}"
            );
            assert_eq!(
                (server.addon_flags, client.addon_flags),
                (addon_flags, addon_flags),
                "{section}"
            );
            assert_eq!(
                (server.grenade_mode, client.grenade_mode),
                (grenade_mode, grenade_mode),
                "{section}"
            );
            assert_eq!(
                (server.grenade_feed, client.grenade_feed),
                (grenade_feed, grenade_feed),
                "{section}"
            );
            assert_eq!(server.ammo_magsize, capacity, "{section}");
            assert_eq!(client.capacity, capacity, "{section}");
            assert_eq!(server.condition.to_bits(), condition_bits, "{section}");
            assert_eq!(
                client.condition.to_bits(),
                condition_bits,
                "client {section}"
            );
            assert!(
                rt.scripts.has_server_object(id).unwrap(),
                "server registry {section}"
            );
            assert!(
                rt.scripts.has_client_object(id).unwrap(),
                "client registry {section}"
            );
            assert_eq!(
                rt.inventory
                    .items
                    .iter()
                    .filter(|item| item.source_id == Some(i64::from(id)) && item.section == section)
                    .count(),
                1,
                "inventory owner for {section}"
            );
        }
        eprintln!(
            "restored {} original weapon states in a new process",
            ids.len()
        );
    } else {
        let mut ids = std::collections::BTreeSet::new();
        let mut weapons = Vec::with_capacity(sections.len());
        let mut condition_edits =
            String::from("local objects=debug.getregistry()[\"xray.engine.client_objects\"]\n");
        for section in &sections {
            let id = rt.give_weapon_item(section, 1, 0).unwrap();
            assert!(ids.insert(id), "duplicate created weapon id {id}");
            let server = rt.alife.as_ref().unwrap().server_item(id).unwrap();
            let client = rt.client_item(id).unwrap();
            let expected_mode = settings
                .read_str(section, "fire_modes")
                .map_or(0, |modes| modes.split(',').count().saturating_sub(1) as u8);
            assert_eq!(
                server.fire_mode_index, expected_mode,
                "initial C++ mode {section}"
            );
            assert_eq!(
                client.fire_mode_index, expected_mode,
                "initial client mode {section}"
            );
            assert_eq!(server.section, *section);
            assert_eq!(client.section, *section);
            assert_eq!(server.parent_id, 0);
            weapons.push((id, section.clone()));
            condition_edits.push_str(&format!(
                "do local weapon=assert(objects[{id}]); weapon:set_condition(0.625) end\n"
            ));
        }
        rt.execute_script(condition_edits.as_bytes(), "@weapon_state_persistence")
            .unwrap();
        rt.step_frame().unwrap();

        let mut manifest = String::new();
        for (id, section) in &weapons {
            let server = rt.alife.as_ref().unwrap().server_item(*id).unwrap();
            let client = rt.client_item(*id).unwrap();
            assert_eq!(server.condition, 0.625, "server condition {section}");
            assert_eq!(client.condition, 0.625, "client condition {section}");
            assert_eq!(server.ammo_elapsed, 1, "server loaded round {section}");
            assert_eq!(client.rounds, 1, "client loaded round {section}");
            manifest.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                id,
                section,
                server.fire_mode_index,
                server.ammo_elapsed,
                server.ammo_type,
                server.addon_flags,
                u8::from(server.grenade_mode),
                server.grenade_feed,
                server.condition.to_bits(),
                server.ammo_magsize,
            ));
        }
        std::fs::write(dir.join("weapon_states.tsv"), manifest).unwrap();
        rt.save_game("weapons").unwrap();
        assert!(dir.join("savedgames/weapons.scop").is_file());
        assert!(dir.join("savedgames/weapons.scoc").is_file());
        eprintln!(
            "saved {} original weapon states for process restart",
            ids.len()
        );
    }
}
