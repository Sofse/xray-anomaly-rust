use super::*;
use crate::{MouseButton, alife_manager::LiveAlifeEntity, ui_inventory::InventoryItem};
use xray_core::ltx_loader::LoadedLtxSource;
use xray_formats::scop::ScopAlifeKind;

fn fixture(extra: &str) -> HudWeaponController {
    let settings = OwnedLtxDocument::from_sources(&[LoadedLtxSource {
        depth: 0,
        virtual_path: "config.ltx".into(),
        text: format!(
            "[bullet_manager]\ngravity_const=9.81\n[wpn_test]\nclass=WP_PM\nfire_modes=1,2,-1\nhit_power=0.5\nfire_distance=90\nbullet_speed=100\ncam_dispersion=2\ncam_max_angle=12\ncam_relax_speed=10\ncondition_shot_dec=0.01\ncondition_queue_shot_dec=0.02\n{extra}\n[ammo]\nk_air_resistance=0\nk_hit=0.8\n"
        ),
    }]);
    let mut hud = HudWeaponController::default();
    let w = hud.active_weapon_mut();
    w.section = "wpn_test".into();
    w.ammo_in_clip = 6;
    w.rpm = 600.;
    w.configure_operation(
        &settings,
        &InventoryItem::from_section(1, "wpn_test"),
        "ammo",
    );
    hud
}

fn target(pos: [f32; 3]) -> AlifeManager {
    let mut mgr = AlifeManager::default();
    mgr.register_entity(LiveAlifeEntity {
        id: 75,
        parent_id: u16::MAX,
        story_id: u32::MAX,
        name: "test".into(),
        section: "stalker".into(),
        role: EntityRole::Stalker,
        kind: ScopAlifeKind::Stalker,
        position: pos,
        angle: [0.; 3],
        velocity: [0.; 3],
        health: 1.,
        online: true,
        game_vertex_id: 0,
        level_vertex_id: 0,
        anim_state: 0,
        weapon_state: 0,
        visual_name: None,
        dirty_net_sync: false,
        source_scop: None,
    })
    .unwrap();
    mgr
}

#[test]
fn flight_is_delayed_gravity_and_damage_apply_once() {
    let mut hud = fixture("");
    let mut mgr = target([0., 0.8, 20.]);
    let mut camera = FirstPersonCamera::default();
    let mut input = EngineInput::new();
    input.on_mouse_down(MouseButton::Left);
    let initial = hud
        .step(
            0.01,
            &input,
            &mut camera,
            [0.; 3],
            0.,
            None,
            Some(&mut mgr),
            None,
        )
        .unwrap();
    assert!(initial.impacts.is_empty());
    assert_eq!(hud.projectiles_in_flight(), 1);
    assert!(camera.pitch > 0.);
    input.begin_frame();
    input.on_mouse_up(MouseButton::Left);
    hud.step(
        0.1,
        &input,
        &mut camera,
        [0.; 3],
        0.1,
        None,
        Some(&mut mgr),
        None,
    );
    assert_eq!(mgr.entities[&75].health, 1.);
    hud.step(
        0.11,
        &input,
        &mut camera,
        [0.; 3],
        0.21,
        None,
        Some(&mut mgr),
        None,
    );
    let impact = &hud.last_shot_report.as_ref().unwrap().impacts[0];
    assert_eq!(impact.hit_entity_id, Some(75));
    assert!(impact.point[1] < 1.7);
    assert!(camera.pitch.abs() < 1e-5);
    assert!((mgr.entities[&75].health - 0.6).abs() < 0.001);
    let after = mgr.entities[&75].health;
    hud.step(
        0.1,
        &input,
        &mut camera,
        [0.; 3],
        0.31,
        None,
        Some(&mut mgr),
        None,
    );
    assert_eq!(mgr.entities[&75].health, after);
    assert_eq!(hud.projectiles_in_flight(), 0);
}

#[test]
fn trigger_limits_burst_and_applies_different_wear() {
    let mut hud = fixture("");
    let mut input = EngineInput::new();
    input.on_key_down(EngineInput::VK_NEXT_FIRE_MODE);
    input.on_mouse_down(MouseButton::Left);
    let mut camera = FirstPersonCamera::default();
    for dt in [0.01, 0.02, 0.09, 0.11, 0.11] {
        hud.step(dt, &input, &mut camera, [0.; 3], 0., None, None, None);
        if dt == 0.02 {
            assert_eq!(hud.shots_fired, 1);
        }
        input.begin_frame();
    }
    assert_eq!(hud.shots_fired, 2);
    assert_eq!(hud.active_weapon().ammo_in_clip, 4);
    assert_eq!(hud.active_weapon().fire_mode, WeaponFireMode::Burst(2));
    assert!((hud.active_weapon().operation.as_ref().unwrap().condition - 0.97).abs() < 1e-6);
    input.on_mouse_up(MouseButton::Left);
    input.on_key_up(EngineInput::VK_NEXT_FIRE_MODE);
    input.begin_frame();
    input.on_key_down(EngineInput::VK_NEXT_FIRE_MODE);
    input.on_mouse_down(MouseButton::Left);
    for _ in 0..6 {
        hud.step(0.11, &input, &mut camera, [0.; 3], 0., None, None, None);
        input.begin_frame();
    }
    assert_eq!(hud.shots_fired, 6);
    assert_eq!(hud.active_weapon().ammo_in_clip, 0);
}

#[test]
fn jam_requires_reload_and_does_not_duplicate_rounds() {
    let mut hud = fixture(
        "misfire_start_condition=1\nmisfire_start_prob=1\nmisfire_end_condition=0\nmisfire_end_prob=1",
    );
    let mut input = EngineInput::new();
    let mut camera = FirstPersonCamera::default();
    for _ in 0..2 {
        input.on_mouse_down(MouseButton::Left);
        hud.step(0.2, &input, &mut camera, [0.; 3], 0., None, None, None);
        input.on_mouse_up(MouseButton::Left);
        input.begin_frame();
    }
    assert_eq!(hud.shots_fired, 1);
    assert!(hud.active_weapon().operation.as_ref().unwrap().jammed);
    input.on_key_down(EngineInput::VK_KEY_R);
    hud.step(0.01, &input, &mut camera, [0.; 3], 0., None, None, None);
    input.begin_frame();
    hud.step(6., &input, &mut camera, [0.; 3], 0., None, None, None);
    assert!(!hud.active_weapon().operation.as_ref().unwrap().jammed);
    assert_eq!(hud.active_weapon().ammo_in_clip, 5);
}

#[test]
fn magazine_reload_switch_preserves_only_committed_rounds() {
    use xray_formats::omf::{MotionClip, MotionDef, MotionMark};

    for (elapsed, switch, expected) in [(0.25, true, 2), (0.75, true, 5), (0.75, false, 5)] {
        let mut hud = fixture("");
        let slot = hud.active_slot;
        hud.active_weapon_mut().ammo_in_clip = 2;
        hud.active_weapon_mut().reserve_ammo = 3;
        hud.sound_config = Some(OwnedLtxDocument::from_sources(&[LoadedLtxSource {
            depth: 0,
            virtual_path: "hud.ltx".into(),
            text: "[wpn_test]\nhud=test_hud\n[test_hud]\nanm_reload=fixture_reload\n".into(),
        }]));
        let hands = normalize_virtual_path(&hud.active_hands_ogfs()[0]).unwrap();
        hud.movement_motions.entry(hands).or_default().insert(
            "fixture_reload".into(),
            Some(HudMovementMotion {
                library: Arc::new(OmfMotions {
                    sm_params_version: 4,
                    partitions: vec![],
                    defs: vec![MotionDef {
                        name: "fixture_reload".into(),
                        bone_or_part: 0,
                        motion: 0,
                        speed: 1.,
                        power: 1.,
                        accrue: 0.,
                        falloff: 0.,
                        flags: 0,
                        marks: vec![MotionMark {
                            name: "reload".into(),
                            intervals: vec![(0.5, 0.6)],
                        }],
                    }],
                    clips: vec![MotionClip {
                        name: "fixture_reload".into(),
                        frame_count: 30,
                        tracks: vec![],
                    }],
                }),
                index: 0,
            }),
        );
        hud.start_reload(None, [0.; 3], [0.; 3]);
        assert!(hud.reload_transfer_at.is_some());
        let mut input = EngineInput::new();
        let mut camera = FirstPersonCamera::default();
        hud.step(elapsed, &input, &mut camera, [0.; 3], 0., None, None, None);
        assert_eq!(hud.active_weapon().ammo_in_clip, expected);
        if switch {
            assert_ne!(slot, 2);
            input.on_key_down(EngineInput::VK_KEY_2);
            hud.step(0.01, &input, &mut camera, [0.; 3], 0., None, None, None);
            assert_eq!(hud.state, WeaponState::Holstering);
            input.begin_frame();
        }
        hud.step(2., &input, &mut camera, [0.; 3], 0., None, None, None);
        let original = &hud.slots[usize::from(slot - 1)];
        assert_eq!(original.ammo_in_clip, expected);
        assert_eq!(original.reserve_ammo, 5 - expected);
    }
}

#[test]
#[ignore = "requires installed Anomaly OGF and OMF resources"]
fn stock_mp5_reload_clips_without_mark_commit_at_end() {
    let vfs =
        VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let settings = xray_formats::vfs_bridge::load_system_ltx_from_vfs(&vfs).unwrap();
    let section = "wpn_mp5";
    let ammo = settings
        .read_str(section, "ammo_class")
        .unwrap()
        .split(',')
        .next()
        .unwrap();
    let mut hud = HudWeaponController::default();
    for (initial, alias, expected_clip) in [
        (2, "anm_reload", "mp5_reload"),
        (0, "anm_reload_empty", "mp5_reload_empty"),
    ] {
        let weapon = hud.active_weapon_mut();
        weapon.section = section.into();
        weapon.clip_capacity = settings.read_i32(section, "ammo_mag_size", 0) as u32;
        weapon.ammo_in_clip = initial;
        weapon.reserve_ammo = 1;
        weapon.configure_operation(
            &settings,
            &InventoryItem::from_section(1, section),
            ammo.trim(),
        );
        hud.ensure_active_ogfs_loaded(&vfs);
        hud.start_reload(None, [0.; 3], [0.; 3]);
        assert_eq!(hud.action_alias(), Some(alias));
        let (clip, _) = hud.movement_clip(alias, false).unwrap();
        assert_eq!(clip, expected_clip);
        assert!(
            hud.cached_motion(&hud.active_hands_ogfs()[0], clip)
                .is_some()
        );
        assert_eq!(hud.reload_transfer_at, None);
        let half = hud.action_duration().unwrap() * 0.5;
        let mut camera = FirstPersonCamera::default();
        let input = EngineInput::new();
        hud.step(half, &input, &mut camera, [0.; 3], 0., None, None, None);
        assert_eq!(hud.active_weapon().ammo_in_clip, initial);
        assert_eq!(hud.active_weapon().reserve_ammo, 1);
        hud.step(
            half + 0.001,
            &input,
            &mut camera,
            [0.; 3],
            0.,
            None,
            None,
            None,
        );
        assert_eq!(hud.active_weapon().ammo_in_clip, initial + 1);
        assert_eq!(hud.active_weapon().reserve_ammo, 0);
    }
}

#[test]
#[ignore = "requires installed Anomaly OGF and OMF resources"]
fn stock_hud_selects_and_plays_resolved_last_round_and_empty_aim_clips() {
    let vfs =
        VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let settings = xray_formats::vfs_bridge::load_system_ltx_from_vfs(&vfs).unwrap();
    let mut hud = HudWeaponController::default();
    let mut shot_checked = false;
    let mut aim_checked = false;
    let mut sections: Vec<_> = settings.sections.keys().collect();
    sections.sort_unstable();
    for section in sections {
        let Some(hud_section) = settings.read_str(section, "hud") else {
            continue;
        };
        let last = settings.read_str(hud_section, "anm_shot_l").is_some();
        let empty_aim = settings
            .read_str(hud_section, "anm_idle_aim_empty")
            .is_some();
        if !section.starts_with("wpn_") || (shot_checked || !last) && (aim_checked || !empty_aim) {
            continue;
        }
        let Some(ammo) = settings
            .read_str(section, "ammo_class")
            .and_then(|list| list.split(',').next())
        else {
            continue;
        };
        let weapon = hud.active_weapon_mut();
        weapon.section.clone_from(section);
        weapon.clip_capacity = settings.read_i32(section, "ammo_mag_size", 0).max(0) as u32;
        if weapon.clip_capacity == 0 {
            continue;
        }
        weapon.ammo_in_clip = 1;
        weapon.configure_operation(
            &settings,
            &InventoryItem::from_section(1, section),
            ammo.trim(),
        );
        hud.ensure_active_ogfs_loaded(&vfs);
        let hands = hud.active_hands_ogfs();
        hud.aim_requested = true;
        if last
            && !shot_checked
            && matches!(hud.select_shot_alias(), "anm_shot_l" | "anm_shots_aim_l")
        {
            let alias = hud.select_shot_alias();
            let clip = hud.movement_clip(alias, false).unwrap().0.to_owned();
            let mut camera = FirstPersonCamera::default();
            hud.fire_active_round(&mut camera, [0.; 3], 0., None, None, None);
            assert_eq!(hud.active_weapon().ammo_in_clip, 0);
            assert_eq!(hud.action_alias(), Some(alias));
            assert_hud_clip_advances(&mut hud, &hands[0], &clip);
            eprintln!("{section}: {alias} -> {clip}");
            shot_checked = true;
        }
        hud.state = WeaponState::Aiming;
        hud.active_weapon_mut().ammo_in_clip = 0;
        if empty_aim
            && !aim_checked
            && let Some((clip, _)) = hud.movement_clip("anm_idle_aim_empty", false)
            && hud.cached_motion(&hands[0], clip).is_some()
        {
            let clip = clip.to_owned();
            assert_hud_clip_advances(&mut hud, &hands[0], &clip);
            eprintln!("{section}: anm_idle_aim_empty -> {clip}");
            aim_checked = true;
        }
        if shot_checked && aim_checked {
            return;
        }
    }
    panic!("installed clip coverage: last round={shot_checked}, empty aim={aim_checked}");
}

fn assert_hud_clip_advances(hud: &mut HudWeaponController, hands: &str, clip: &str) {
    hud.step_locomotion(0.03, false, false, false, [1.; 2]);
    let player = &hud.locomotion_players[0];
    let cycle = player.cycles.last().unwrap();
    assert_eq!(cycle.motion.library.clips[cycle.motion.index].name, clip);
    assert!(cycle.blend.time_current > 0.);
    let (pose_clip, _) = player
        .pose(hud.cached_ogf(hands).unwrap(), hands, false)
        .unwrap();
    assert_eq!(pose_clip, clip);
}

#[test]
fn aim_transition_selects_loaded_launcher_clip_and_expires() {
    use xray_formats::omf::MotionClip;
    let mut hud = fixture("");
    hud.sound_config = Some(OwnedLtxDocument::from_sources(&[LoadedLtxSource {
        depth: 0,
        virtual_path: "hud.ltx".into(),
        text: "[wpn_test]\nhud=test_hud\n[test_hud]\nanm_idle_aim_start_w_gl=start_primary\nanm_idle_aim_end_w_gl=end_primary\nanm_idle_aim_start_g_empty=start_secondary_empty\nanm_idle_aim_end_g=end_secondary\n".into(),
    }]));
    let hands = normalize_virtual_path(&hud.active_hands_ogfs()[0]).unwrap();
    let library = Arc::new(OmfMotions {
        sm_params_version: 4,
        partitions: vec![],
        defs: vec![],
        clips: [
            "start_primary",
            "end_primary",
            "start_secondary_empty",
            "end_secondary",
        ]
        .into_iter()
        .map(|name| MotionClip {
            name: name.into(),
            frame_count: 30,
            tracks: vec![],
        })
        .collect(),
    });
    for (index, clip) in library.clips.iter().enumerate() {
        hud.movement_motions
            .entry(hands.clone())
            .or_default()
            .insert(
                clip.name.clone(),
                Some(HudMovementMotion {
                    library: Arc::clone(&library),
                    index,
                }),
            );
    }
    let mut camera = FirstPersonCamera::default();
    for (grenade, rounds, start, end) in [
        (false, 1, "anm_idle_aim_start_w_gl", "anm_idle_aim_end_w_gl"),
        (true, 0, "anm_idle_aim_start_g_empty", "anm_idle_aim_end_g"),
    ] {
        let weapon = hud.active_weapon_mut();
        weapon.ammo_in_clip = rounds;
        let op = weapon.operation.as_mut().unwrap();
        op.launcher_attached = true;
        op.grenade_mode = grenade;
        for (entering, key) in [(true, start), (false, end)] {
            hud.update_fov_and_ads(0.01, entering, &mut camera);
            assert_eq!(hud.aim_transition.map(|(alias, _)| alias), Some(key));
            let (motion, _, moving) = hud.desired_cycle(&hands, false).unwrap();
            assert!(moving);
            assert_eq!(
                hud.movement_clip(key, false).unwrap().0,
                motion.library.clips[motion.index].name
            );
            hud.update_fov_and_ads(1.1, entering, &mut camera);
            assert!(hud.aim_transition.is_none());
        }
    }
}

#[test]
#[ignore = "requires installed Anomaly OGF and OMF resources"]
fn stock_hud_aim_transition_without_configured_clip_uses_steady_aim() {
    let vfs =
        VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let settings = xray_formats::vfs_bridge::load_system_ltx_from_vfs(&vfs).unwrap();
    let section = "wpn_groza";
    let mut hud = HudWeaponController::default();
    let mut camera = FirstPersonCamera::default();
    for grenade in [false, true] {
        let feed = if grenade {
            "grenade_class"
        } else {
            "ammo_class"
        };
        let ammo = settings
            .read_str(section, feed)
            .unwrap()
            .split(',')
            .next()
            .unwrap();
        let mut item = InventoryItem::from_section(1, section);
        item.grenade_mode = grenade;
        let weapon = hud.active_weapon_mut();
        weapon.section = section.into();
        weapon.ammo_in_clip = 1;
        weapon.configure_operation(&settings, &item, ammo.trim());
        assert!(
            hud.active_weapon()
                .operation
                .as_ref()
                .unwrap()
                .launcher_attached
        );
        hud.ensure_active_ogfs_loaded(&vfs);
        hud.update_fov_and_ads(0.01, true, &mut camera);
        assert!(hud.aim_transition.is_none());
        let hands = hud.active_hands_ogfs();
        let (clip, _) = hud.movement_clip("anm_idle_aim", false).unwrap();
        let (motion, _, _) = hud.desired_cycle(&hands[0], false).unwrap();
        assert_eq!(motion.library.clips[motion.index].name, clip);
        hud.update_fov_and_ads(0.01, false, &mut camera);
        assert!(hud.aim_transition.is_none());
    }
}

#[test]
fn shells_interrupt_after_one_insert() {
    let mut hud = fixture("tri_state_reload=on");
    hud.active_weapon_mut().ammo_in_clip = 0;
    hud.active_weapon_mut().reserve_ammo = 4;
    let mut input = EngineInput::new();
    let mut camera = FirstPersonCamera::default();
    input.on_key_down(EngineInput::VK_KEY_R);
    for _ in 0..3 {
        hud.step(6., &input, &mut camera, [0.; 3], 0., None, None, None);
        input.begin_frame();
    }
    input.on_mouse_down(MouseButton::Left);
    hud.step(0.01, &input, &mut camera, [0.; 3], 0., None, None, None);
    input.begin_frame();
    hud.step(6., &input, &mut camera, [0.; 3], 0., None, None, None);
    assert_eq!(hud.state, WeaponState::Idle);
    assert_eq!(
        (
            hud.active_weapon().ammo_in_clip,
            hud.active_weapon().reserve_ammo
        ),
        (1, 3)
    );
}

#[test]
fn actor_dispersion_adds_to_the_weapon_in_radians() {
    let hud = fixture(
        "fire_dispersion_base=1\nPDM_disp_base=2\nPDM_disp_vel_factor=2\nbase_dispersioned_bullets_count=1\n[actor]\ndisp_base=1\ndisp_vel_factor=2\ndisp_accel_factor=0.5\ndisp_crouch_factor=-0.25\ndisp_crouch_no_acc_factor=-0.5\ndisp_aim=0.1",
    );
    let op = hud.active_weapon().operation.as_ref().unwrap();
    let spread = |shot, aim, speed, crouch, accel| {
        op.player_spread(shot, aim, speed, 0., crouch, accel)
            .to_degrees()
    };
    assert!(
        (op.player_spread(2, false, 5., 2.5, false, false)
            .to_degrees()
            - 19.)
            .abs()
            < 1e-5
    );
    assert!((spread(1, false, 5., false, false) - 1.).abs() < 1e-5);
    assert!((spread(2, false, 5., false, false) - 10.).abs() < 1e-5);
    assert!((spread(2, false, 0., true, false) - 1.75).abs() < 1e-5);
    assert!((spread(2, true, 5., false, true) - 1.1).abs() < 1e-5);
}

#[test]
fn explosion_emits_independent_fragments_once_and_damages_the_owner() {
    let mut hud = fixture(
        "rocket_class=test_rocket\nlaunch_speed=100\n[test_rocket]\nblast=0.1\nblast_r=10\nfrags=7\nfrags_r=5\nfragment_speed=30\nfrag_hit=0.05",
    );
    let mut mgr = target([0., 0.8, 4.]);
    let mut actor = mgr.entities[&75].clone();
    actor.id = 0;
    actor.role = EntityRole::LocalHostActor;
    actor.position = [0., 0., 0.];
    mgr.register_entity(actor).unwrap();
    let mut camera = FirstPersonCamera::default();
    let mut input = EngineInput::new();
    input.on_mouse_down(MouseButton::Left);
    hud.step(
        0.01,
        &input,
        &mut camera,
        [0.; 3],
        0.,
        None,
        Some(&mut mgr),
        None,
    );
    assert_eq!(hud.projectiles_in_flight(), 1);
    hud.step(
        0.1,
        &EngineInput::new(),
        &mut camera,
        [0.; 3],
        0.1,
        None,
        Some(&mut mgr),
        None,
    );
    assert_eq!(hud.projectiles_in_flight(), 7);
    assert!(mgr.entities[&75].health < 1. && mgr.entities[&0].health < 1.);
    assert!(
        hud.projectiles
            .iter()
            .all(|p| p.spec.operation.as_ref().unwrap().blast.is_none())
    );
    hud.step(
        1.,
        &EngineInput::new(),
        &mut camera,
        [0.; 3],
        1.,
        None,
        Some(&mut mgr),
        None,
    );
    assert_eq!(hud.projectiles_in_flight(), 0);
}

#[test]
fn coupled_recoil_returns_both_axes_without_erasing_player_input() {
    let mut hud = fixture(
        "cam_step_angle_horz=4\ncam_max_angle_horz=1\ncam_dispersion_frac=1\nzoom_cam_dispersion=0.5\nzoom_cam_relax_speed=1\ncam_dispersion_inc=1",
    );
    let mut cam = FirstPersonCamera::default();
    let spec = hud.active_weapon().clone();
    let yaw = cam.yaw;
    let pitch = cam.pitch;
    hud.motion.step(&mut cam, 0.1);
    hud.kick_camera(&spec, &mut cam, 1);
    assert!(((cam.pitch - pitch).to_degrees() - 2.).abs() < 0.0001);
    let offset = cam.yaw - yaw;
    assert!(offset != 0. && offset.abs() <= 1f32.to_radians());
    cam.yaw += 0.1;
    hud.motion.step(&mut cam, 0.1);
    assert!(hud.motion.angular_speed > 0.);
    assert!((cam.yaw - yaw - 0.1 - offset / 2.).abs() < 1e-5);
    hud.motion.step(&mut cam, 0.2);
    assert!((cam.pitch - pitch).abs() < 1e-5 && (cam.yaw - yaw - 0.1).abs() < 1e-5);
    hud.aim_requested = true;
    hud.ads_blend = 1.;
    hud.kick_camera(&spec, &mut cam, 1);
    assert!(((cam.pitch - pitch).to_degrees() - 0.5).abs() < 1e-5);
    hud.motion.step(&mut cam, 0.25);
    assert!(((cam.pitch - pitch).to_degrees() - 0.25).abs() < 1e-5);
}

#[test]
fn automatic_cycle_down_retains_initial_direction_for_configured_rounds() {
    let mut hud = fixture(
        "rpm_mode_2=1800\ncycle_down=true\nbase_dispersioned_bullets_count=2\nbase_dispersioned_bullets_speed=120\nfire_dispersion_base=0",
    );
    hud.active_weapon_mut().select_mode(-1);
    let mut cam = FirstPersonCamera::default();
    let mut input = EngineInput::new();
    input.on_mouse_down(MouseButton::Left);
    let start = cam.position;
    let axis = cam.forward();
    hud.step(0.01, &input, &mut cam, [0.; 3], 0., None, None, None)
        .unwrap();
    assert!((hud.fire_cooldown_sec - 1. / 30.).abs() < 1e-6);
    input.begin_frame();
    cam.position[0] += 0.12;
    cam.yaw += 0.1;
    hud.step(0.034, &input, &mut cam, [0.; 3], 0.034, None, None, None)
        .unwrap();
    assert!((hud.fire_cooldown_sec - 0.1).abs() < 1e-6);
    let second = hud.projectiles.last().unwrap();
    assert_eq!(second.origin, start);
    for (a, b) in second.velocity.into_iter().zip(axis) {
        assert!((a - 120. * b).abs() < 0.0001);
    }
    assert!(
        hud.step(0.04, &input, &mut cam, [0.; 3], 0.074, None, None, None)
            .is_none()
    );
    hud.step(0.061, &input, &mut cam, [0.; 3], 0.135, None, None, None)
        .unwrap();
    assert_eq!(hud.projectiles.last().unwrap().origin, cam.position);
    assert_eq!(hud.shots_fired, 3);
}
