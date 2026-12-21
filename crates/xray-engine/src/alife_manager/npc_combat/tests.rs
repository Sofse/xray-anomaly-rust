use super::{tactics::choose_action, *};
use xray_formats::vfs_bridge::load_ltx_tree_from_vfs;

#[path = "../../../../test_support/anomaly_root.rs"]
mod anomaly_root;

struct CordonPipelineOpts {
    /// `EngineRuntime::step_frame` replay, Lua relation toggles, stock boar DX12 motion tail.
    live_engine_tail: bool,
}

fn contact(id: u16, x: f32, observed_at: f32, visible: bool) -> NpcContact {
    NpcContact {
        id,
        position: [x, 0., 0.],
        observed_at,
        visible,
    }
}

#[test]
fn cover_evaluator_penalizes_members_within_the_native_radius() {
    use tactics::cover_occupancy_penalty;
    assert_eq!(cover_occupancy_penalty([0.; 3], &[[1.5, 0., 0.]]), 0.);
    assert_eq!(
        cover_occupancy_penalty([0.; 3], &[[1., 0., 0.], [0., 0.5, 0.]]),
        2000.
    );
}

#[test]
#[ignore = "requires XRAY_ANOMALY_ROOT (stock bloodsucker_normal LTX radii)"]
fn bloodsucker_camouflage_uses_installed_visibility_radii() {
    let Some(root) = anomaly_root::resolve_anomaly_root() else {
        eprintln!("bloodsucker_camouflage_uses_installed_visibility_radii: no install root");
        return;
    };
    let vfs = xray_vfs::VirtualFileSystem::mount_game_root(&root).expect("mount");
    let settings =
        load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[]).expect("ltx");
    let section = "bloodsucker_normal";
    let full = settings.read_f32(section, "full_visibility_radius", 5.);
    let partial = settings.read_f32(section, "partial_visibility_radius", 10.);
    let mid = (full + partial) * 0.5;
    assert_eq!(
        bloodsucker::visibility_from_enemy_distance(&settings, section, mid),
        bloodsucker::VisibilityState::Partial
    );
}

#[test]
fn vision_accumulates_and_loss_preserves_the_observed_position() {
    let vision = Vision {
        half_fov: 80_f32.to_radians(),
        range: 60.,
        min: 0.3,
        max: 1.1,
        threshold: 100.,
        always: 0.05,
        quant: 0.001,
        decay: 0.01,
        velocity_factor: 0.1,
        transparency_threshold: 0.6,
        still_visible_ms: 0,
    };
    assert_eq!(
        vision.exposure(0_f32.sin_cos(), [0., 0., -5.], 0., 0.06),
        Sight::Lost
    );
    assert_eq!(
        vision.exposure(0_f32.sin_cos(), [0., 0., 70.], 0., 0.06),
        Sight::BeyondReach
    );
    let exposure = vision.exposure(0_f32.sin_cos(), [0., 0., 5.], 0., 0.06);
    let mut track = Track::default();
    track.observe(1, [0., 0., 5.], 0.06, vision, exposure);
    assert!(track.observation.is_none());
    track.observe(1, [0., 0., 5.], 0.12, vision, exposure);
    assert!(track.observation.unwrap().visible);
    track.observe(1, [2., 0., 5.], 0.18, vision, Sight::Lost);
    let last = track.observation.unwrap();
    assert!(!last.visible);
    assert_eq!(last.position, [0., 0., 5.]);
    assert_eq!(last.observed_at, 0.12);
    assert_eq!(track.evidence, 0.);
    track.observe(1, [2., 0., 5.], 0.24, vision, exposure);
    assert!(!track.observation.unwrap().visible);
    let partial = track.evidence;
    track.observe(1, [0., 0., 70.], 0.30, vision, Sight::BeyondReach);
    assert_eq!(track.evidence, partial - vision.decay);
    track.observe(1, [0., 0., 5.], 0.36, vision, exposure);
    assert!(track.observation.unwrap().visible);
    let danger = Vision {
        still_visible_ms: 200,
        ..vision
    };
    track.observe(1, [5.; 3], 0.56, danger, Sight::Lost);
    assert!(track.observation.unwrap().visible);
    assert_eq!(track.observation.unwrap().position, [0., 0., 5.]);
    let mut observer = Brain {
        target: track.observation,
        last_think: Some(0.36),
        ..Brain::default()
    };
    assert!(observer.direct_sighting().is_some());
    observer.last_think = Some(0.56);
    assert!(observer.direct_sighting().is_none());
    track.observe(1, [5.; 3], 0.561, danger, Sight::Lost);
    assert!(!track.observation.unwrap().visible);
    assert_eq!(track.observation.unwrap().observed_at, 0.36);
    assert_eq!(
        vision.exposure(0_f32.sin_cos(), [0., 0., -0.01], 0., 0.01),
        Sight::Lost
    );
    assert!(
        matches!(vision.exposure(0_f32.sin_cos(), [0.,0.,0.01], 0., 0.01), Sight::InRange(v) if v < vision.threshold)
    );
}

#[test]
fn mutant_memory_prioritizes_home_then_relation_and_expires_at_twenty_seconds() {
    let mut brain = Brain::default();
    brain.receive(contact(2, 4., 1., true));
    brain.receive(contact(3, 8., 1., false));
    brain.receive(contact(4, 0., 1., false));
    let choose = |now, home, kind| {
        monster::select_enemy(&brain, [0.; 3], now, home, |id| {
            Some(match id {
                2 => 2,
                3 => kind,
                _ => 1,
            })
        }, |_| true)
        .map(|c| c.id)
    };
    // A worst enemy at 8 m outweighs an ordinary enemy at 4 m.
    assert_eq!(choose(2., None, 3), Some(3));
    assert_eq!(choose(2., None, 2), Some(2));
    // The boundary is outside the home. With both outside, compare danger again.
    assert_eq!(choose(2., Some(([0.; 3], 8.)), 3), Some(2));
    assert_eq!(choose(2., Some(([0.; 3], 4.)), 3), Some(3));
    assert_eq!(choose(21., None, 3), Some(3));
    assert_eq!(choose(21.001, None, 3), None);
}

#[test]
fn target_selection_prefers_visibility_then_distance_and_expires() {
    let mut brain = Brain::default();
    brain.receive(contact(2, 1., 1., false));
    brain.tracks.insert(
        3,
        Track {
            evidence: 1.,
            observation: Some(contact(3, 10., 1., true)),
        },
    );
    brain.tracks.insert(
        4,
        Track {
            evidence: 1.,
            observation: Some(contact(4, 20., 1., true)),
        },
    );
    assert_eq!(select_target(&brain, [0.; 3], 2.).unwrap().id, 3);
    assert!(select_target(&brain, [0.; 3], 12.).is_none());
}

#[test]
fn parity_combat_offline_stashes_mem1_before_runtime_teardown() {
    let mut mgr = AlifeManager::default();
    mgr.host_actor_id = Some(0);
    mgr.entities.insert(
        0,
        LiveAlifeEntity {
            id: 0,
            parent_id: INVALID_OBJECT_ID,
            story_id: 0,
            name: "actor".into(),
            section: "actor".into(),
            role: EntityRole::LocalHostActor,
            kind: ScopAlifeKind::Actor,
            position: [0.0; 3],
            angle: [0.0; 3],
            velocity: [0.0; 3],
            health: 1.0,
            online: true,
            game_vertex_id: 0,
            level_vertex_id: 0,
            anim_state: 0,
            weapon_state: 0,
            visual_name: None,
            dirty_net_sync: false,
            source_scop: None,
        },
    );
    mgr.entities.insert(
        3,
        LiveAlifeEntity {
            id: 3,
            parent_id: INVALID_OBJECT_ID,
            story_id: 3,
            name: "npc".into(),
            section: "stalker".into(),
            role: EntityRole::Stalker,
            kind: ScopAlifeKind::Stalker,
            position: [8.0, 0.0, 0.0],
            angle: [0.0; 3],
            velocity: [0.0; 3],
            health: 1.0,
            online: true,
            game_vertex_id: 0,
            level_vertex_id: 0,
            anim_state: 0,
            weapon_state: 0,
            visual_name: None,
            dirty_net_sync: false,
            source_scop: None,
        },
    );
    mgr.combat.brains.entry(3).or_default().receive(contact(0, 5.0, 0.0, false));
    mgr.archive_combat_before_offline(3);
    assert!(mgr.combat.pending_contact(3), "P1-6: observation must persist offline");
    assert!(mgr.npc_combat_state(3).is_none());
}

#[test]
fn stalker_fire_make_sense_matches_stock_interval_and_automatic_gate() {
    use super::tactics::stalker_fire_make_sense;
    assert!(stalker_fire_make_sense(true, 0., 1., 10., 10., 0., 5));
    assert!(stalker_fire_make_sense(false, 0., 5., 10., 10., 0., 6));
    assert!(!stalker_fire_make_sense(false, 0., 15., 10., 10., 0., 6));
    assert!(!stalker_fire_make_sense(false, 0., 1., 10., 10., 0., 5));
    assert!(!stalker_fire_make_sense(false, 0., 11., 10., 10., 0., 6));
}

#[test]
fn combat_decisions_cover_retreat_search_advance_fire_and_reload() {
    use NpcCombatAction::*;
    assert_eq!(choose_action(true, false, false, 10., 50., true), Fire);
    assert_eq!(choose_action(true, false, false, 10., 50., false), Cover);
    assert_eq!(choose_action(true, true, true, 10., 50., true), Retreat);
    assert_eq!(choose_action(true, false, true, 10., 50., true), Reload);
    assert_eq!(choose_action(false, false, false, 10., 50., false), Search);
    assert_eq!(choose_action(true, false, false, 100., 50., true), Advance);
}

#[test]
fn remove_target_cancels_orders_and_remove_owner_drops_the_brain() {
    let mut state = CombatState::default();
    let target = contact(2, 1., 1., false);
    let mut brain = Brain {
        target: Some(target),
        action: NpcCombatAction::Search,
        path: vec![4, 5],
        ..Default::default()
    };
    brain.receive(target);
    state.brains.insert(1, brain);
    state.remove(2);
    let brain = &state.brains[&1];
    assert!(brain.tracks.is_empty() && brain.target.is_none() && brain.path.is_empty());
    assert_eq!(brain.action, NpcCombatAction::Idle);
    state.remove(1);
    assert!(state.brains.is_empty());
}

#[test]
fn firearm_selection_and_reload_follow_owned_compatible_ammunition() {
    use crate::{actor::ServerItem, server_ids::ServerIds};
    use xray_core::ltx_loader::LoadedLtxSource;

    let settings = std::sync::Arc::new(OwnedLtxDocument::from_sources(&[LoadedLtxSource {
        virtual_path: "npc_firearms.ltx".into(),
        depth: 0,
        text: r#"
[wpn_rifle]
ammo_class = ammo_rifle, ammo_alt
ammo_mag_size = 3
bullet_speed = 900
fire_distance = 100
cost = 1000

[wpn_pistol]
ammo_class = ammo_pistol
ammo_mag_size = 3
bullet_speed = 300
fire_distance = 30
cost = 100

[ammo_alt]
k_dist = 0.6
"#
        .into(),
    }]));
    let mut inventory = InventoryManager::default();
    inventory.item_settings = Some(settings.clone());
    let mut manager = AlifeManager {
        new_game_server_ids: Some(ServerIds::new()),
        ..Default::default()
    };
    let npc = 10;
    manager
        .new_game_server_ids
        .as_mut()
        .unwrap()
        .reserve(npc)
        .unwrap();
    manager
        .register_entity(LiveAlifeEntity {
            id: npc,
            parent_id: INVALID_OBJECT_ID,
            story_id: INVALID_STORY_ID,
            name: "stalker".into(),
            section: "stalker".into(),
            role: EntityRole::Stalker,
            kind: ScopAlifeKind::Stalker,
            position: [0.; 3],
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

    let mut register = |section, class, owner, rounds| {
        let mut item = ServerItem::spawn_new(section, class, -1, [0.; 3], 0, 0, owner, 3);
        item.ammo_elapsed = rounds;
        manager.register_server_item(item).unwrap()
    };
    let rifle = register("wpn_rifle", *b"WP_AK74 ", npc, 0);
    let pistol = register("wpn_pistol", *b"WP_PM   ", npc, 1);
    let alt = register("ammo_alt", *b"AMMO    ", npc, 2);
    let foreign = register("ammo_rifle", *b"AMMO    ", INVALID_OBJECT_ID, 3);

    assert_eq!(
        manager.choose_npc_firearm(npc, 15., &inventory, &settings, None),
        Some(pistol)
    );
    assert_eq!(
        manager.choose_npc_firearm(npc, 70., &inventory, &settings, None),
        Some(pistol)
    );
    assert_eq!(
        manager.choose_npc_firearm(npc, 45., &inventory, &settings, None),
        Some(rifle)
    );
    assert!(manager.npc_reload(npc, &settings));
    assert_eq!(manager.server_items[&rifle].ammo_elapsed, 2);
    assert_eq!(manager.server_items[&rifle].ammo_type, 1);
    assert!(!manager.server_items.contains_key(&alt));
    assert_eq!(manager.server_items[&foreign].ammo_elapsed, 3);
    assert!(!manager.npc_reload(npc, &settings));

    assert!(manager.npc_round(&inventory, npc, 1., 1.).is_some());
    assert!(manager.npc_round(&inventory, npc, 2., 1.).is_some());
    assert_eq!(
        manager.choose_npc_firearm(npc, 45., &inventory, &settings, None),
        Some(pistol)
    );
    assert!(manager.npc_round(&inventory, npc, 3., 1.).is_some());
    assert_eq!(
        manager.choose_npc_firearm(npc, 45., &inventory, &settings, None),
        None
    );
}

fn stock_stalker(
    actor: &LiveAlifeEntity,
    position: [f32; 3],
    facing: [f32; 3],
    faction: i32,
) -> LiveAlifeEntity {
    use xray_formats::spawns::{
        AlifeHumanAbstractState, AlifeHumanStalkerState, AlifeMonsterAbstractState,
    };
    let mut source = actor.source_scop.clone().unwrap();
    let ScopAlifePayload::Actor(actor_state) = source.payload else {
        unreachable!()
    };
    let mut trader = actor_state.trader;
    trader.community_index = faction;
    trader.rank = 0;
    trader.reputation = 0;
    let mut creature = actor_state.creature;
    creature.health = 1.;
    source.payload = ScopAlifePayload::Stalker(AlifeHumanStalkerState {
        human: AlifeHumanAbstractState {
            trader,
            monster: AlifeMonsterAbstractState {
                creature,
                out_space_restrictors: String::new(),
                in_space_restrictors: String::new(),
                smart_terrain_id: INVALID_OBJECT_ID,
                task_reached: false,
                trailing: Vec::new(),
            },
            equipment_prefs: Vec::new(),
            main_weapon_prefs: Vec::new(),
            trailing: Vec::new(),
        },
        skeleton: actor_state.skeleton,
        trailing: Vec::new(),
    });
    let d = delta(position, facing);
    source.spawn.id = INVALID_OBJECT_ID;
    source.spawn.section = "stalker".into();
    source.spawn.position = position;
    source.spawn.angle = [0., d[0].atan2(d[2]), 0.];
    source.update_payload.clear();
    source.sync_state_payload();
    let mut entity = LiveAlifeEntity::from_scop_entity(&source);
    entity.story_id = INVALID_STORY_ID;
    entity.online = true;
    entity
}

fn thread_cpu_time() -> std::time::Duration {
    use windows::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentThread, GetThreadTimes},
    };
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the pseudo-handle refers to this thread and all outputs are live, distinct FILETIMEs.
    unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &mut start,
            &mut end,
            &mut kernel,
            &mut user,
        )
    }
    .unwrap();
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    std::time::Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
}

fn run_stock_cordon_combat_pipeline(root: &std::path::Path, opts: CordonPipelineOpts) {
    use crate::{
        EngineConfig, EngineRuntime,
        input::EngineInput,
        world_loader::{LevelLoadConfig, WorldLoader},
    };

    let vfs = std::sync::Arc::new(VirtualFileSystem::mount_game_root(root).unwrap());
    let relations = xray_script::relations::RelationRegistry::load(&vfs).unwrap();
    assert_eq!(relations.community_relation(5, 18), Some(-2000));
    assert_eq!(relations.community_relation(13, 18), Some(0));
    let bandit = CharacterStanding {
        community: 5,
        rank: 0,
        reputation: 0,
    };
    let player = CharacterStanding {
        community: 18,
        rank: 0,
        reputation: 0,
    };
    assert_eq!(
        relations.character_attitude(bandit, player, 0, 0),
        Some(-1700)
    );
    assert!(relations.characters_hostile(bandit, player, 0, 0));
    // At an exact stock threshold, the next rank or reputation class applies.
    let high_rank = CharacterStanding {
        rank: 26999,
        ..player
    };
    assert_eq!(
        relations.character_attitude(bandit, high_rank, 0, 0),
        Some(-900)
    );
    assert!(!relations.characters_hostile(bandit, high_rank, 0, 0));
    assert_eq!(
        relations.character_attitude(
            bandit,
            CharacterStanding {
                reputation: 499,
                ..player
            },
            0,
            0
        ),
        Some(-1900)
    );
    assert_eq!(
        relations.character_attitude(
            bandit,
            CharacterStanding {
                reputation: 498,
                ..player
            },
            0,
            0
        ),
        Some(-1700)
    );
    assert_eq!(
        relations.character_attitude(bandit, player, 500, 300),
        Some(-900)
    );
    assert!(!relations.characters_hostile(bandit, player, 500, 300));
    assert!(relations.species_hostile("human", "boar"));
    let settings =
        std::sync::Arc::new(load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[]).unwrap());
    assert!(Vision::read(&settings, "stalker", false).is_some());
    let mode = LevelLoadConfig {
        resolve_visual_meshes: false,
        resolve_textures: false,
        load_weather: false,
        ..LevelLoadConfig::default()
    };
    let world = WorldLoader::load_from_vfs(&vfs, &mode).unwrap();
    let graph = world.level_ai.as_ref().unwrap();
    let bvh = world.cform.as_ref().unwrap().build_bvh();
    // Pick a connected stretch in the original graph and verify the corresponding
    // view ray against its static geometry before placing the two test entities.
    let mut cover_workspace = AiSearchWorkspace::default();
    let mut manager = AlifeManager::load_new_game_spawn_context(&vfs, "all").unwrap();
    let pair = graph
        .vertices
        .iter()
        .enumerate()
        .step_by(101)
        .find_map(|(id, v)| {
            let own = graph.vertex_position(id as u32)?;
            let other = graph.vertex_position(v.link(0)?)?;
            let d = delta(own, other);
            let target = [own[0] + d[0] * 8., own[1], own[2] + d[2] * 8.];
            let node = graph.find_vertex_by_position(target)?;
            let target = graph.vertex_position(node)?;
            if length(delta(own, target)) <= 2.
                || !clear_ray(&bvh, torso(own, 1.65), torso(target, 1.))
                || manager
                    .cover_goal(
                        &manager.spatial_zones().collect::<Vec<_>>(),
                        graph,
                        id as u32,
                        own,
                        target,
                        &bvh,
                        false,
                        &[],
                        &mut cover_workspace,
                    )
                    .is_none()
            {
                return None;
            }
            Some((own, target))
        })
        .expect("stock level should contain a clear pair of AI positions");

    manager
        .instantiate_new_game_actor_from_archive(*b"S_ACTOR ", -1)
        .unwrap();
    let srv = manager.server_actor_mut().unwrap();
    srv.apply_character_creation(None, Some(18), None);
    srv.rank = 0;
    srv.reputation = 0;
    let source = srv.to_scop_entity().unwrap();
    let host = source.spawn.id;
    manager.entities.get_mut(&host).unwrap().source_scop = Some(source);
    manager.finalize_new_game_registration();
    manager.set_spatial_level(&mode.level_dir, true);
    manager.actor_stats.community_index = 18;
    manager.actor_stats.rank = 0;
    manager.actor_stats.reputation = 0;
    let actor = manager.host_actor_id.unwrap();
    let actor_entity = manager.entities.get_mut(&actor).unwrap();
    actor_entity.position = pair.1;
    actor_entity.health = 1.;
    actor_entity.online = true;
    let mut stalker = stock_stalker(manager.host_actor().unwrap(), pair.0, pair.1, 5);
    let catalog =
        crate::alife_manager::characters::CharacterCatalog::load(&vfs, &settings).unwrap();
    let profile = settings
        .read_str("sim_default_bandit_0", "character_profile")
        .unwrap();
    stalker.visual_name = Some(catalog.select(profile, &[], &mut |_| 0).unwrap().visual);
    let node = world
        .level_ai
        .as_ref()
        .unwrap()
        .find_vertex_by_position(pair.0)
        .unwrap();
    let game_vertex = world
        .level_gct
        .as_ref()
        .and_then(|cross| cross.game_vertex_for_level_vertex(node))
        .map(|cell| cell.game_vertex_id)
        .or_else(|| manager.resolve_local_game_vertex(node))
        .expect("Cordon vertex should map through the stock game graph");
    stalker.level_vertex_id = node;
    stalker.game_vertex_id = game_vertex;
    let npc = manager.register_constructed_server_entity(stalker).unwrap();
    manager.level_spawn_origins.insert(
        npc,
        crate::level_transition::canonical_level_name(&mode.level_dir),
    );
    let own = Candidate::new(
        &manager.entities[&npc],
        &manager.actor_stats,
        &settings,
        None,
    );
    let others = Candidate::new(
        &manager.entities[&actor],
        &manager.actor_stats,
        &settings,
        None,
    );
    assert!(
        own.hostile_to(&others, &relations),
        "{:?} vs {:?}",
        own.standing,
        others.standing
    );
    let vision = Vision::read(&settings, "stalker", false).unwrap();
    assert_eq!(vision.still_visible_ms, 0);
    assert_eq!(
        Vision::read(&settings, "stalker", true)
            .unwrap()
            .still_visible_ms,
        200
    );
    assert!(
        matches!(vision.exposure(own.yaw.sin_cos(), delta(own.eye(), torso(pair.1, 1.)), 0., 0.25), Sight::InRange(v) if v > 0.)
    );
    let gun = crate::actor::ServerItem::from_loadout(
        &settings,
        "wpn_pm",
        -1,
        &manager.entities[&npc],
        0,
        0,
    )
    .unwrap();
    let gun = manager.register_server_item(gun).unwrap();
    let ammo = crate::actor::ServerItem::from_loadout(
        &settings,
        "ammo_9x18_fmj",
        -1,
        &manager.entities[&npc],
        10,
        0,
    )
    .unwrap();
    let ammo = manager.register_server_item(ammo).unwrap();
    let effectiveness = weapon_effectiveness::WeaponEffectiveness::load(&vfs).unwrap();
    // Reference entries decoded from the stock 12 x 12 x 3 coefficient table.
    assert!((effectiveness.score(9, 2, 3.) - 89.965_576).abs() < 0.0001);
    assert!((effectiveness.score(9, 2, 3.01) - 64.975_136).abs() < 0.0001);
    assert!((effectiveness.score(9, 2, 20.) - 29.988_525).abs() < 0.0001);
    assert!((effectiveness.score(11, 2, 20.) - 99.961_754).abs() < 0.0001);
    let mut selection = manager.clone();
    let mut inventory = InventoryManager::default();
    inventory.item_settings = Some(settings.clone());
    let mut arm = |section| {
        let item = crate::actor::ServerItem::from_loadout(
            &settings,
            section,
            -1,
            &selection.entities[&npc],
            2,
            0,
        )
        .unwrap();
        selection.register_server_item(item).unwrap()
    };
    let shotgun = arm("wpn_toz34");
    let sniper = arm("wpn_svd");
    assert_eq!(
        selection.choose_npc_firearm(npc, 3., &inventory, &settings, Some((&effectiveness, 2))),
        Some(shotgun),
    );
    assert_eq!(
        selection.choose_npc_firearm(npc, 20., &inventory, &settings, Some((&effectiveness, 2))),
        Some(sniper),
    );
    let mut loop_manager = manager.clone();
    let mut saved_quests = loop_manager.graph_and_quests.clone();
    use xray_formats::savegames::RelationData;
    saved_quests.registries.character_relations = vec![
        (
            npc,
            RelationData {
                personal: vec![(actor, 500)],
                communities: Vec::new(),
            },
        ),
        (
            actor,
            RelationData {
                personal: Vec::new(),
                communities: vec![(5, 300)],
            },
        ),
    ];
    let version = loop_manager.alife_version;
    loop_manager.graph_and_quests =
        ScopGraphAndQuests::parse(&saved_quests.to_bytes(version), version).unwrap();
    assert_eq!(
        loop_manager.graph_and_quests.registries.character_relations,
        saved_quests.registries.character_relations
    );

    let mut config = EngineConfig::default();
    config.window.visible = false;
    let dx12 = std::env::var_os("XRAY_NPC_DX12").is_some();
    let mut rt = EngineRuntime::new(config, dx12).unwrap();
    // Execute the unmodified stock callback with local bindings, without
    // changing the globals used by the later Anomaly bootstrap.
    let callback = vfs
        .read_to_string_lossy("scripts/visual_memory_manager.script")
        .unwrap();
    for danger in [false, true] {
        let v = Vision::read(&settings, "stalker", danger).unwrap();
        for (distance, speed) in [(0.01_f32, 0.), (5., 1.), (20., 3.)] {
            let Sight::InRange(value) =
                v.exposure(0_f32.sin_cos(), [0., 0., distance], speed, 0.06)
            else {
                panic!("expected an in-range target");
            };
            // Native object_visible_distance clamps the dot product before acos.
            let fraction = 0.99999_f32.acos() / v.half_fov;
            let reach = (1. - fraction) * (v.range * v.max - v.range * v.min) + v.range * v.min;
            let source = format!(
                r#"
                local level_weathers = {{ bLevelUnderground = false }}
                local get_visible_value
                {callback}
                local expected = get_visible_value(nil,nil,0.06,{},1,{}, {speed},{reach},{distance},{})
                assert(math.abs(expected - {value}) < 0.0001, expected)
            "#,
                v.quant, v.velocity_factor, v.always
            );
            rt.execute_script(source.as_bytes(), "@npc_test/stock_visual_memory")
                .unwrap();
        }
    }
    rt.inventory.item_settings = Some(settings.clone());
    rt.alife = Some(manager);
    let mut poses = crate::render_bridge::stalker::PoseCache::default();
    let mut reload_pose = None;
    let mut saw_reload = false;
    let mut saw_shot = false;
    for tick in 0..30 {
        rt.elapsed_sec = tick as f32 * 0.25;
        let mut orders = Vec::new();
        let mgr = rt.alife.as_mut().unwrap();
        mgr.step_npc_combat(
            &CombatFrame {
                now: rt.elapsed_sec,
                vfs: None,
                dt: 1. / 60.,
                relations: &relations,
                settings: &settings,
                inventory: &rt.inventory,
                graph: Some(graph),
                cross: world.level_gct.as_ref(),
                bvh: &bvh,
                materials: world.gamemtl.as_ref(),
            },
            &mut cover_workspace,
            &mut orders,
        );
        if let Some(StalkerWeaponMotion::Reload(_)) = mgr.stalker_weapon_motion(npc, rt.elapsed_sec)
        {
            let pose = poses
                .pose(&vfs, mgr, npc, &rt.inventory, rt.elapsed_sec)
                .expect("reload");
            assert!(pose.torso.contains("_reload_"), "{}", pose.torso);
            let held = pose.weapon.unwrap();
            assert!(!held.strapped);
            reload_pose.get_or_insert(held.transform);
        }
        for order in orders {
            match order {
                CombatOrder::Reload(id) => {
                    assert_eq!(id, npc);
                    saw_reload = rt.reload_npc_weapon(id).unwrap();
                    assert!(saw_reload);
                    assert_eq!(rt.client_item(gun).unwrap().rounds, 8);
                    assert_eq!(rt.client_item(ammo).unwrap().rounds, 2);
                }
                CombatOrder::Fire(id, origin, aim) => {
                    assert_eq!(id, npc);
                    let aiming = poses
                        .pose(
                            &vfs,
                            rt.alife.as_ref().unwrap(),
                            id,
                            &rt.inventory,
                            rt.elapsed_sec,
                        )
                        .expect("aim");
                    assert!(aiming.torso.contains("_aim_"));
                    saw_shot = rt.fire_npc_weapon(id, origin, aim).unwrap();
                    let manager = rt.alife.as_ref().unwrap();
                    let firing = poses
                        .pose(&vfs, manager, id, &rt.inventory, rt.elapsed_sec)
                        .expect("fire");
                    assert!(firing.torso.contains("_attack_"));
                    let recoil = poses
                        .pose(&vfs, manager, id, &rt.inventory, rt.elapsed_sec + 0.05)
                        .unwrap();
                    assert_ne!(reload_pose.unwrap(), aiming.weapon.unwrap().transform);
                    assert_ne!(
                        firing.weapon.unwrap().transform,
                        recoil.weapon.unwrap().transform
                    );
                    assert!(firing.surfaces != recoil.surfaces);
                    let end = poses
                        .pose(&vfs, manager, id, &rt.inventory, rt.elapsed_sec + 1.)
                        .unwrap();
                    assert_eq!(end.torso, aiming.torso);
                    eprintln!(
                        "Combat poses {} -> {} -> {}",
                        aiming.torso, firing.torso, end.torso
                    );
                    assert!(saw_shot);
                    assert_eq!(rt.client_item(gun).unwrap().rounds, 7);
                }
                CombatOrder::MeleeHit { .. } => unreachable!(),
            }
        }
        if saw_shot {
            break;
        }
    }
    assert!(
        saw_reload && saw_shot,
        "{:?}",
        rt.alife.as_ref().unwrap().npc_combat_state(npc)
    );
    let mgr = rt.alife.as_mut().unwrap();
    let health = mgr.entities[&actor].health;
    rt.hud_weapon.step(
        0.05,
        &EngineInput::new(),
        &mut rt.camera,
        [0.; 3],
        rt.elapsed_sec,
        Some(&world),
        Some(mgr),
        None,
    );
    assert!(
        mgr.entities[&actor].health < health,
        "shared projectiles should hit the actor"
    );
    let known = mgr.npc_combat_state(npc).unwrap().1.unwrap();
    assert_eq!(known.id, actor);

    // Isolate the same armed encounter. The installed XML overrides are
    // zero, so vary only this catalog entry to exercise the native override.
    {
        let mut scene = mgr.clone();
        let mut catalog = catalog;
        let Some(ScopAlifePayload::Stalker(state)) = scene.entities[&npc]
            .source_scop
            .as_ref()
            .map(|s| &s.payload)
        else {
            unreachable!()
        };
        let key = state.human.trader.specific_character.clone();
        catalog.panic_thresholds.insert(key, 1.);
        scene.character_catalog = Some(std::sync::Arc::new(catalog));
        let start = rt.elapsed_sec + 0.25;
        for (elapsed, retreat) in [(0., true), (1.75, true), (2., false)] {
            if elapsed > 0. {
                scene.character_catalog = None;
            }
            let mut orders = Vec::new();
            scene.step_npc_combat(
                &CombatFrame {
                    now: start + elapsed,
                    dt: 1. / 60.,
                    vfs: Some(&vfs),
                    settings: &settings,
                    inventory: &rt.inventory,
                    graph: Some(graph),
                    cross: world.level_gct.as_ref(),
                    bvh: &bvh,
                    materials: world.gamemtl.as_ref(),
                    relations: &relations,
                },
                &mut cover_workspace,
                &mut orders,
            );
            let (action, contact) = scene.npc_combat_state(npc).unwrap();
            assert_eq!(contact.unwrap().id, actor);
            assert_eq!(
                action == NpcCombatAction::Retreat,
                retreat,
                "{elapsed} {action:?}"
            );
            if retreat {
                assert!(orders.is_empty());
            }
        }
    }

    // Lost contact uses the stored observation, then death cancels that order.
    let d = delta(pair.1, pair.0);
    mgr.entities.get_mut(&actor).unwrap().position = std::array::from_fn(|i| pair.0[i] + d[i] * 2.);
    let mut orders = Vec::new();
    let frame = CombatFrame {
        now: rt.elapsed_sec + 0.25,
        vfs: None,
        dt: 1. / 60.,
        relations: &relations,
        settings: &settings,
        inventory: &rt.inventory,
        graph: Some(graph),
        cross: world.level_gct.as_ref(),
        bvh: &bvh,
        materials: world.gamemtl.as_ref(),
    };
    mgr.step_npc_combat(&frame, &mut cover_workspace, &mut orders);
    let (action, last) = mgr.npc_combat_state(npc).unwrap();
    assert_eq!(action, NpcCombatAction::Search);
    assert_eq!(last.unwrap().position, known.position);
    assert!(!last.unwrap().visible && orders.is_empty());
    // A personal order must not compete with Search. In an isolated copy
    // verify that losing the target returns control to the pending route.
    let mut interrupted = mgr.clone();
    let before = interrupted.entities[&npc].position;
    let here = graph.find_vertex_by_position(before).unwrap();
    let goal = graph.vertices[here as usize]
        .links
        .into_iter()
        .find(|&node| {
            interrupted.script_accessible(npc, graph, xray_script::LevelTarget::Vertex(node))
        })
        .unwrap();
    interrupted.set_script_destination(npc, graph, goal, 1.1);
    interrupted.step_online_squads(0.1, graph);
    assert_eq!(interrupted.entities[&npc].position, before);
    // Save after losing sight, while a Lua movement order is suspended.
    // The new engine clock has a different origin and the actor is behind us.
    let save = interrupted.export_to_scop(None);
    let canonical = AlifeManager::from_scop_bytes(&save.to_anomaly_scop_bytes().unwrap()).unwrap();
    assert_eq!(canonical.actor_stats.community_index, 18);
    assert!(canonical.combat.pending_contact(npc));
    // No extension, bad length and duplicate chunks must remain inert.
    let mut legacy = save.clone();
    let tag = u32::from_le_bytes(*b"MEM1");
    let index = legacy
        .extra_chunks
        .iter()
        .position(|(id, _)| *id == tag)
        .unwrap();
    let (_, mut record) = legacy.extra_chunks.remove(index);
    assert!(!AlifeManager::from_scop(&legacy).combat.pending_contact(npc));
    legacy.extra_chunks.push((tag, record.clone()));
    legacy.extra_chunks.push((tag, record.clone()));
    assert!(!AlifeManager::from_scop(&legacy).combat.pending_contact(npc));
    legacy.extra_chunks.pop();
    legacy.extra_chunks.last_mut().unwrap().1.pop();
    assert!(!AlifeManager::from_scop(&legacy).combat.pending_contact(npc));
    let bytes = save.to_bytes().unwrap();
    let mut resumed = AlifeManager::from_scop_bytes(&bytes).unwrap();
    assert_eq!(
        (
            resumed.actor_stats.community_index,
            resumed.actor_stats.rank,
            resumed.actor_stats.reputation
        ),
        (18, 0, 0)
    );
    assert!(resumed.combat.pending_contact(npc));
    assert!(resumed.npc_combat_state(npc).is_none());
    let saved_again = resumed.export_to_scop(None);
    assert_eq!(
        saved_again
            .extra_chunks
            .iter()
            .filter(|(tag, _)| tag.to_le_bytes() == *b"MEM1")
            .count(),
        1
    );
    resumed.restore_game_graph(&vfs);
    let mut server = crate::actor::ServerActor::from_scop_entity(
        resumed.host_actor().unwrap().source_scop.as_ref().unwrap(),
        *b"S_ACTOR ",
        -1,
    )
    .unwrap();
    server.on_before_register().unwrap();
    server.on_register().unwrap();
    resumed.register_entity_if_missing_server_actor(server);
    resumed.build_items(&settings, &rt.scripts).unwrap();
    assert_eq!(resumed.server_items[&gun].parent_id, npc);
    assert_eq!(resumed.server_items[&gun].ammo_elapsed, 7);
    resumed.set_spatial_level(&mode.level_dir, true);
    assert!(resumed.server_items[&gun].online);
    assert!(resumed.entities[&actor].online && resumed.entities[&npc].online);
    assert!(resumed.entity_on_active_level(&resumed.entities[&npc]));
    let reset_frame = CombatFrame { now: 0.05, ..frame };
    let mut wrong_graph = resumed.clone();
    record[0] ^= 1;
    wrong_graph.extra_chunks.push((tag, record));
    wrong_graph.restore_combat_memory();
    wrong_graph.step_npc_combat(&reset_frame, &mut cover_workspace, &mut orders);
    assert!(!wrong_graph.combat.pending_contact(npc));
    assert!(wrong_graph.npc_combat_state(npc).unwrap().1.is_none());
    let mut other_level = resumed.clone();
    other_level.set_spatial_level("l02_garbage", true);
    assert!(!other_level.combat.pending_contact(npc));
    let mut replacement = resumed.clone();
    replacement.insert_entity(resumed.entities[&actor].clone());
    assert!(!replacement.combat.pending_contact(npc));
    let mut neutral = resumed.clone();
    neutral.graph_and_quests = loop_manager.graph_and_quests.clone();
    neutral.step_npc_combat(&reset_frame, &mut cover_workspace, &mut orders);
    assert!(matches!(
        neutral.npc_combat_state(npc),
        Some((NpcCombatAction::Idle, None))
    ));
    assert!(orders.is_empty());
    let saved_position = resumed.entities[&npc].position;
    resumed.step_online_squads(0.1, graph);
    assert_eq!(saved_position, resumed.entities[&npc].position);
    resumed.step_npc_combat(&reset_frame, &mut cover_workspace, &mut orders);
    assert!(!resumed.combat.pending_contact(npc));
    let (action, contact) = resumed.npc_combat_state(npc).unwrap();
    assert_eq!(action, NpcCombatAction::Search, "{contact:?}");
    let contact = contact.unwrap();
    assert_eq!(contact.position, known.position);
    assert_ne!(contact.position, resumed.entities[&actor].position);
    assert!(!contact.visible && orders.is_empty());
    assert!(
        ((reset_frame.now - contact.observed_at) - (frame.now - known.observed_at)).abs() < 0.001
    );
    resumed.step_npc_combat(
        &CombatFrame {
            now: reset_frame.now + MEMORY_SECONDS,
            ..frame
        },
        &mut cover_workspace,
        &mut orders,
    );
    assert!(matches!(
        resumed.npc_combat_state(npc),
        Some((NpcCombatAction::Idle, None))
    ));
    assert!(
        resumed
            .export_to_scop(None)
            .extra_chunks
            .iter()
            .all(|(tag, _)| tag.to_le_bytes() != *b"MEM1")
    );
    for _ in 0..30 {
        resumed.step_online_squads(0.1, graph);
    }
    assert_eq!(
        resumed.entities[&npc].position,
        graph.vertex_position(goal).unwrap()
    );
    eprintln!(
        "Cordon SCOP: search resumed from the saved observation, then expired into the Lua route."
    );
    interrupted.entities.get_mut(&actor).unwrap().health = 0.;
    interrupted.step_npc_combat(&frame, &mut cover_workspace, &mut orders);
    for _ in 0..20 {
        interrupted.step_online_squads(0.1, graph);
    }
    assert_eq!(
        interrupted.entities[&npc].position,
        graph.vertex_position(goal).unwrap()
    );
    mgr.entities.get_mut(&actor).unwrap().health = 0.;
    mgr.step_npc_combat(&frame, &mut cover_workspace, &mut orders);
    assert_eq!(mgr.npc_combat_state(npc).unwrap().0, NpcCombatAction::Idle);
    assert!(mgr.npc_combat_state(npc).unwrap().1.is_none());
    // Two members from a decoded group communicate a threat on the next sweep.
    // The second member starts facing away from the hostile faction NPC.
    let ally_position = std::array::from_fn(|i| pair.0[i] - d[i] * 2.);
    let ally_facing = std::array::from_fn(|i| ally_position[i] - d[i]);
    let viewer = stock_stalker(mgr.host_actor().unwrap(), pair.0, pair.1, 5);
    mgr.entities.get_mut(&npc).unwrap().angle = viewer.angle;
    mgr.entities.get_mut(&npc).unwrap().position = pair.0;
    let ally = stock_stalker(mgr.host_actor().unwrap(), ally_position, ally_facing, 5);
    let enemy = stock_stalker(mgr.host_actor().unwrap(), pair.1, pair.0, 13);
    let ally = mgr.register_constructed_server_entity(ally).unwrap();
    let enemy = mgr.register_constructed_server_entity(enemy).unwrap();
    for id in [ally, enemy] {
        mgr.level_spawn_origins.insert(
            id,
            crate::level_transition::canonical_level_name(&mode.level_dir),
        );
    }
    let mut group = mgr.entities[&npc].source_scop.clone().unwrap();
    let mut alife = group.payload.alife_object().clone();
    alife.story_id = INVALID_STORY_ID;
    alife.flags |= alife_object_flags::SWITCH_ONLINE | alife_object_flags::SWITCH_OFFLINE;
    group.payload =
        ScopAlifePayload::OnlineOfflineGroup(xray_formats::spawns::AlifeOnlineOfflineGroupState {
            alife,
            member_ids: Vec::new(),
            trailing: Vec::new(),
        });
    group.spawn.section = "sim_squad_bandit".into();
    group.sync_state_payload();
    let group = mgr
        .register_constructed_server_entity(LiveAlifeEntity::from_scop_entity(&group))
        .unwrap();

    assert_eq!(
        mgr.register_online_squad_member(group, actor),
        Err(SquadRegistrationError::InvalidMember(actor))
    );
    mgr.register_online_squad_member(group, npc).unwrap();
    mgr.register_online_squad_member(group, ally).unwrap();
    assert_eq!(mgr.entities[&group].position, mgr.entities[&npc].position);
    // Online groups are updated by the level. Only offline groups enter
    // the ALife schedule, and members never run as independent agents there.
    assert!(mgr.entities[&group].online);
    for id in [group, npc, ally] {
        assert!(!mgr.scheduled_objects.contains(&id));
    }
    assert_eq!(
        mgr.register_online_squad_member(group, npc),
        Err(SquadRegistrationError::MemberAlreadyRegistered { member: npc, group })
    );
    let mut fired_at_faction = false;
    let mut ally_heard_report = false;
    for tick in 1..=8 {
        let now = frame.now + tick as f32 * 0.25;
        orders.clear();
        mgr.step_npc_combat(
            &CombatFrame { now, ..frame },
            &mut cover_workspace,
            &mut orders,
        );
        fired_at_faction |= orders
            .iter()
            .any(|o| matches!(o, CombatOrder::Fire(id, _, _) if *id == npc))
            && mgr
                .npc_combat_state(npc)
                .unwrap()
                .1
                .is_some_and(|c| c.id == enemy);
        ally_heard_report |= mgr
            .npc_combat_state(ally)
            .and_then(|(_, c)| c)
            .is_some_and(|c| c.id == enemy && !c.visible);
        if fired_at_faction && ally_heard_report {
            break;
        }
    }
    assert!(fired_at_faction && ally_heard_report);
    assert_eq!(
        mgr.online_squad_positions(npc),
        vec![mgr.entities[&ally].position]
    );
    assert!(mgr.squad_can_detour(npc, &mgr.combat.brains));
    let mut detours = mgr.combat.brains.clone();
    let teammate = detours.get_mut(&ally).unwrap();
    teammate.action = NpcCombatAction::Detour;
    teammate.path = vec![0, 1];
    teammate.waypoint = 1;
    assert!(!mgr.squad_can_detour(npc, &detours));
    let now = frame.now + 3.;
    mgr.remember_npc_hit(npc, enemy, pair.1, now);
    orders.clear();
    mgr.step_npc_combat(
        &CombatFrame { now, ..frame },
        &mut cover_workspace,
        &mut orders,
    );
    assert_eq!(mgr.npc_combat_state(npc).unwrap().0, NpcCombatAction::Cover);
    let brain = &mgr.combat.brains[&npc];
    assert!(brain.path.len() > 1, "cover must have a graph path");
    let before = mgr.entities[&npc].position;
    for tick in 1..=8 {
        mgr.step_npc_combat(
            &CombatFrame {
                now: now + tick as f32 / 60.,
                ..frame
            },
            &mut cover_workspace,
            &mut orders,
        );
    }
    assert_ne!(
        mgr.entities[&npc].position, before,
        "the capsule must follow the graph"
    );
    // An offline switch can happen between the level update and a save.
    // The squad keeps its members, not the online controller or its attacker.
    let mut switched = mgr.clone();
    switched.squad_sim.configure(Some("150"), Some("0.1"));
    switched.entities.get_mut(&actor).unwrap().position[0] += 500.;
    switched.step(0.1);
    assert!(!switched.entities[&group].online);
    assert!(switched.scheduled_objects.contains(&group));
    for id in [npc, ally] {
        assert!(!switched.entities[&id].online);
        assert!(switched.npc_combat_state(id).is_none());
        assert!(!switched.combat.hits.contains_key(&id));
        assert!(!switched.scheduled_objects.contains(&id));
    }
    let bytes = switched.export_to_scop(None).to_bytes().unwrap();
    let mut switched = AlifeManager::from_scop_bytes(&bytes).unwrap();
    assert!(!switched.combat.pending_contact(npc));
    assert!(!switched.combat.pending_contact(ally));
    assert_eq!(switched.squad_member_ids(npc), &[npc, ally]);
    switched.restore_game_graph(&vfs);
    switched.set_spatial_level(&mode.level_dir, true);
    let at = switched.entities[&group].position;
    switched.entities.get_mut(&actor).unwrap().position = at;
    switched.step(0.1);
    for id in [group, npc, ally] {
        assert!(switched.entities[&id].online);
        assert!(!switched.scheduled_objects.contains(&id));
    }
    assert_eq!(switched.squad_member_ids(npc), &[npc, ally]);
    let saved = mgr.entities[&npc].to_scop_entity().unwrap();
    assert_eq!(saved.level_vertex_id(), mgr.entities[&npc].level_vertex_id);

    mgr.entities.get_mut(&ally).unwrap().health = 0.;
    mgr.notify_combat_death(ally);
    let now = now + 1.;
    mgr.step_npc_combat(
        &CombatFrame { now, ..frame },
        &mut cover_workspace,
        &mut orders,
    );
    assert!(mgr.npc_combat_state(ally).is_none());
    let ScopAlifePayload::OnlineOfflineGroup(membership) =
        &mgr.entities[&group].source_scop.as_ref().unwrap().payload
    else {
        unreachable!()
    };
    assert_eq!(membership.member_ids, vec![npc]);
    assert!(mgr.scheduled_objects.contains(&ally));
    assert!(!mgr.scheduled_objects.contains(&npc));
    mgr.remove_constructed_server_entity(ally, 0).unwrap();

    // Hostility to a creature comes from the species matrix, not human factions.
    mgr.remove_constructed_server_entity(enemy, 0).unwrap();
    mgr.entities.get_mut(&npc).unwrap().position = pair.0;
    mgr.entities.get_mut(&npc).unwrap().angle = viewer.angle;
    let mut mutant = stock_stalker(mgr.host_actor().unwrap(), pair.1, pair.0, 13);
    mutant.source_scop = None;
    mutant.section = "boar_normal".into();
    mutant.role = EntityRole::Mutant;
    mutant.kind = ScopAlifeKind::Mutant;
    let mutant = mgr.register_constructed_server_entity(mutant).unwrap();
    mgr.level_spawn_origins.insert(
        mutant,
        crate::level_transition::canonical_level_name(&mode.level_dir),
    );
    let mut fired_at_mutant = false;
    for tick in 1..=8 {
        orders.clear();
        mgr.step_npc_combat(
            &CombatFrame {
                now: now + tick as f32 * 0.25,
                ..frame
            },
            &mut cover_workspace,
            &mut orders,
        );
        fired_at_mutant |= orders
            .iter()
            .any(|o| matches!(o, CombatOrder::Fire(id, _, _) if *id == npc))
            && mgr
                .npc_combat_state(npc)
                .unwrap()
                .1
                .is_some_and(|c| c.id == mutant);
    }
    assert!(fired_at_mutant);
    assert!(mgr.npc_combat_state(mutant).is_none());
    mgr.remove_constructed_server_entity(group, 0).unwrap();
    assert!(mgr.scheduled_objects.contains(&npc));
    assert!(!mgr.scheduled_objects.contains(&group));
    mgr.unregister_server_item(gun, 0).unwrap();
    mgr.unregister_server_item(ammo, 0).unwrap();
    mgr.graph_and_quests.registries.character_relations = vec![
        (
            npc,
            RelationData {
                personal: vec![],
                communities: vec![(13, 50)],
            },
        ),
        (
            actor,
            RelationData {
                personal: vec![(npc, 100)],
                communities: vec![(5, 200)],
            },
        ),
    ];
    mgr.remove_constructed_server_entity(npc, 0).unwrap();
    assert_eq!(
        mgr.graph_and_quests.registries.character_relations,
        vec![(
            actor,
            RelationData {
                personal: vec![],
                communities: vec![(5, 200)]
            }
        )]
    );
    assert!(mgr.npc_combat_state(npc).is_none());
    // Register a small crowded encounter to measure the cost of the same
    // perception and tactical loop, excluding world and archive loading.
    let tables = std::sync::Arc::new(weapon_effectiveness::Victory::load(&vfs).unwrap());
    let weapons = std::sync::Arc::new(effectiveness);
    for count in [8, 16, 32] {
        let mut scene = mgr.clone();
        let mgr = &mut scene;
        let mut cover_workspace = AiSearchWorkspace::default();
        for index in 0..count {
            let own = graph.find_vertex_by_position(pair.0).unwrap();
            let start = graph.vertices[own as usize].link(index % 4).unwrap_or(own);
            let location = graph.vertex_position(start).unwrap();
            let faction = if index % 2 == 0 { 5 } else { 13 };
            let entity = stock_stalker(mgr.host_actor().unwrap(), location, pair.1, faction);
            let id = mgr.register_constructed_server_entity(entity).unwrap();
            mgr.level_spawn_origins.insert(
                id,
                crate::level_transition::canonical_level_name(&mode.level_dir),
            );
        }
        // Preload the same EFD tables as the live frame without timing VFS reads.
        mgr.combat.victory = Some(Some(tables.clone()));
        mgr.combat.weapon_effectiveness = Some(Some(weapons.clone()));
        let started = std::time::Instant::now();
        let cpu = thread_cpu_time();
        for tick in 1..=90 {
            orders.clear();
            mgr.step_npc_combat(
                &CombatFrame {
                    now: now + 4. + tick as f32 / 60.,
                    ..frame
                },
                &mut cover_workspace,
                &mut orders,
            );
        }
        assert_eq!(mgr.combat.brains.len(), count);
        assert!(
            !mgr.combat.stalker_decisions.is_empty(),
            "expected an EFD decision"
        );
        eprintln!(
            "Cordon fixture: 90 updates with {count} unarmed controllers in {:?} (CPU {:?})",
            started.elapsed(),
            thread_cpu_time() - cpu
        );
    }
    eprintln!(
        "Cordon fixture: acquisition, PM reload, projectile hit, search, cover, faction and mutant targets, squad contact sharing and removal"
    );
    if !opts.live_engine_tail {
        return;
    }
    // Repeat the opening engagement through EngineRuntime::step_frame, without
    // issuing orders from the test. This starts from the same controlled scene.
    rt.attach_vfs(vfs);
    rt.scripts
        .prepare_anomaly_bootstrap("-fsltx stock")
        .unwrap();
    rt.execute_script(
        b"assert(relation_registry.community_relation('bandit', 'actor_stalker') == -2000)",
        "@npc_test/neutral",
    )
    .unwrap();
    rt.world = Some(world);
    rt.alife = Some(loop_manager);
    rt.physics = StalkerController::new(pair.1);
    let look = delta(pair.1, pair.0);
    rt.camera.yaw = look[0].atan2(look[2]);
    rt.camera.pitch = -0.1;
    let observe_until = std::time::Instant::now() + std::time::Duration::from_millis(650);
    while std::time::Instant::now() < observe_until {
        assert!(rt.step_frame().unwrap());
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    let manager = rt.alife.as_ref().unwrap();
    assert_eq!(manager.entities[&actor].health, 1.);
    assert_eq!(
        manager.npc_combat_state(npc).unwrap().0,
        NpcCombatAction::Idle
    );
    rt.execute_script(
        b"relation_registry.set_community_relation('bandit', 'actor_stalker', -3000)",
        "@npc_test/hostile",
    )
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    let mut last_action = None;
    let mut rendered_reload = false;
    let mut rendered_shot = false;
    while std::time::Instant::now() < deadline {
        assert!(rt.step_frame().unwrap());
        if let Some(bridge) = &rt.render_bridge {
            let sim = rt.alife.as_ref().unwrap();
            let action = sim.npc_combat_state(npc).map(|s| s.0);
            if action != last_action {
                last_action = action;
                eprintln!(
                    "Bandit {action:?} at {:?}, camera {:?}, animated {} held {}",
                    sim.entities[&npc].position,
                    rt.camera.position,
                    bridge.last_stats.gbuffer_animated_draws,
                    bridge.last_stats.gbuffer_held_weapon_draws
                );
            }
        }
        if let Some(bridge) = &rt.render_bridge
            && bridge.last_stats.gbuffer_animated_draws > 0
            && bridge.last_stats.gbuffer_held_weapon_draws > 0
        {
            match rt
                .alife
                .as_ref()
                .unwrap()
                .stalker_weapon_motion(npc, rt.elapsed_sec)
            {
                Some(StalkerWeaponMotion::Reload(_)) => rendered_reload = true,
                Some(StalkerWeaponMotion::Shot(t)) if t < 0.05 => rendered_shot = true,
                _ => {}
            }
        }
        if rt.alife.as_ref().unwrap().entities[&actor].health < 1. {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    let manager = rt.alife.as_ref().unwrap();
    assert!(
        manager.entities[&actor].health < 1.,
        "{:?}",
        manager.npc_combat_state(npc)
    );
    assert!(rt.client_item(gun).is_some_and(|item| item.rounds < 8));
    if dx12 {
        eprintln!("Bandit and PM DX12 reload={rendered_reload} shot={rendered_shot}");
        assert!(rendered_reload && rendered_shot);
    }
    let rounds = rt.client_item(gun).unwrap().rounds;
    rt.execute_script(
        b"relation_registry.set_community_relation('bandit', 'actor_stalker', -2000)",
        "@npc_test/cease_fire",
    )
    .unwrap();
    assert!(rt.step_frame().unwrap());
    assert_eq!(
        rt.alife.as_ref().unwrap().npc_combat_state(npc).unwrap().0,
        NpcCombatAction::Idle
    );
    assert_eq!(rt.client_item(gun).unwrap().rounds, rounds);

    eprintln!(
        "Cordon fixture: saved goodwill kept the bandit neutral until a Lua faction change caused engagement"
    );
    // A real boar visual drives its attack clock. The encounter still uses
    // controlled spawn positions so it does not depend on ALife population.
    rt.hud_weapon.reset_locomotion();
    rt.inventory.actor_stats.health = 1.;
    rt.inventory.actor_stats.bleeding = 0.;
    let look = delta(pair.1, pair.0);
    rt.camera.yaw = look[0].atan2(look[2]);
    rt.camera.pitch = -0.18;
    let manager = rt.alife.as_mut().unwrap();
    manager.entities.get_mut(&npc).unwrap().health = 0.;
    manager.notify_combat_death(npc);
    manager.entities.get_mut(&actor).unwrap().health = 1.;
    let visual = settings.read_str("boar_normal", "visual").unwrap();
    let mut boar = stock_stalker(manager.host_actor().unwrap(), pair.0, pair.1, 5);
    let source = boar.source_scop.as_mut().unwrap();
    let ScopAlifePayload::Stalker(stalker) = &source.payload else {
        unreachable!()
    };
    source.payload = ScopAlifePayload::Mutant(xray_formats::spawns::AlifeMonsterBaseState {
        monster: stalker.human.monster.clone(),
        skeleton: stalker.skeleton.clone(),
        spec_object_id: INVALID_OBJECT_ID,
        trailing: Vec::new(),
    });
    source.spawn.section = "boar_normal".into();
    source.sync_state_payload();
    boar.section = source.spawn.section.clone();
    boar.role = EntityRole::Mutant;
    boar.kind = ScopAlifeKind::Mutant;
    boar.visual_name = Some(visual.into());
    boar.level_vertex_id = node;
    boar.game_vertex_id = game_vertex;
    let boar = manager.register_constructed_server_entity(boar).unwrap();
    manager.level_spawn_origins.insert(
        boar,
        crate::level_transition::canonical_level_name(&mode.level_dir),
    );
    let before = manager.entities[&boar].position;
    manager.actor_stats.position = rt.physics.feet_position;
    if let Some(actor_id) = manager.host_actor_id {
        manager.entities.get_mut(&actor_id).unwrap().position = rt.physics.feet_position;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    let mut pursued = false;
    let mut wound_up = false;
    let mut first_pose = None;
    let mut animated_motion = false;
    let mut submitted_run = false;
    let mut submitted_attack = false;
    let mut idle_motion = false;
    let mut run_motion = false;
    let mut injured_motion = false;
    while std::time::Instant::now() < deadline {
        assert!(rt.step_frame().unwrap());
        let manager = rt.alife.as_ref().unwrap();
        let health = manager.entities[&actor].health;
        let action = manager.npc_combat_state(boar).map(|(action, _)| action);
        pursued |= action == Some(NpcCombatAction::Advance);
        wound_up |= action == Some(NpcCombatAction::Melee) && health == 1.;
        if !animated_motion
            && action == Some(NpcCombatAction::Melee)
            && let Some(surfaces) = manager.npc_posed_surfaces(boar, rt.elapsed_sec)
        {
            assert!(surfaces.iter().any(|part| !part.indices.is_empty()));
            if let Some(first) = &first_pose {
                animated_motion = first != &surfaces;
            } else {
                first_pose = Some(surfaces);
            }
        }
        let submitted = rt
            .render_bridge
            .as_ref()
            .is_some_and(|bridge| bridge.last_stats.gbuffer_animated_draws > 0);
        submitted_attack |= submitted && action == Some(NpcCombatAction::Melee);
        let mut injure_boar = false;
        if let Some(state) = manager
            .combat
            .brains
            .get(&boar)
            .and_then(|brain| brain.boar.as_ref())
        {
            match state.gait {
                boar::BoarGait::Idle => {
                    idle_motion |= state
                        .gait_clip_name()
                        .is_some_and(|clip| clip.starts_with("stand_idle_"));
                }
                boar::BoarGait::Run => {
                    submitted_run |= submitted;
                    if !run_motion && (!dx12 || submitted_run) {
                        assert!(
                            state
                                .gait_clip_name()
                                .unwrap()
                                .starts_with("stand_run_fwd_")
                        );
                        let pose = manager.npc_posed_surfaces(boar, rt.elapsed_sec).unwrap();
                        let later = manager
                            .npc_posed_surfaces(boar, rt.elapsed_sec + 0.12)
                            .unwrap();
                        assert_ne!(
                            pose, later,
                            "running pose should advance through its source clip"
                        );
                        run_motion = true;
                        injure_boar = true;
                    }
                }
                boar::BoarGait::InjuredRun => {
                    injured_motion |= state
                        .gait_clip_name()
                        .is_some_and(|clip| clip.starts_with("stand_run_dmg_"));
                }
            }
        }
        if injure_boar {
            rt.alife
                .as_mut()
                .unwrap()
                .entities
                .get_mut(&boar)
                .unwrap()
                .health = 0.25;
        }
        if health < 1. {
            assert!(
                (health - 0.35).abs() < 0.001,
                "authored boar wound power, health={health}, action={action:?}"
            );
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    let manager = rt.alife.as_ref().unwrap();
    assert!(pursued && wound_up && animated_motion);
    assert!(
        idle_motion && run_motion && injured_motion,
        "expected idle={idle_motion} run={run_motion} injured_run={injured_motion}"
    );
    assert!(
        !dx12 || (submitted_run && submitted_attack),
        "the running and attack poses must each reach the G-buffer"
    );
    assert_ne!(manager.entities[&boar].position, before);
    assert!(
        manager.entities[&actor].health < 1.,
        "{:?}",
        manager.npc_combat_state(boar)
    );
    eprintln!(
        "Cordon fixture: stock idle, run and injured run led to the animated attack and wound event"
    );
}

#[test]
#[ignore = "requires XRAY_ANOMALY_ROOT with original Anomaly 1.5.2 archives"]
fn stock_npc_combat_uses_cordon_collision_relations_and_weapon_inventory() {
    let root_os = std::env::var_os("XRAY_ANOMALY_ROOT")
        .expect("set XRAY_ANOMALY_ROOT for this ignored test");
    let root = std::path::Path::new(&root_os);
    run_stock_cordon_combat_pipeline(
        root,
        CordonPipelineOpts {
            live_engine_tail: std::env::var_os("XRAY_NPC_DX12").is_some(),
        },
    );
}

#[test]
fn stock_cordon_combat_pipeline() {
    let Some(root) = anomaly_root::resolve_anomaly_root() else {
        eprintln!(
            "stock_cordon_combat_pipeline: skipped — set XRAY_ANOMALY_ROOT or install Anomaly at a known path"
        );
        return;
    };
    eprintln!(
        "stock_cordon_combat_pipeline: using root {}",
        root.display()
    );
    run_stock_cordon_combat_pipeline(
        &root,
        CordonPipelineOpts {
            live_engine_tail: std::env::var_os("XRAY_NPC_DX12").is_some(),
        },
    );
}

#[test]
fn stock_anomaly_vfs_probe_documents_assets() {
    let Some(root) = anomaly_root::resolve_anomaly_root() else {
        eprintln!("stock_anomaly_vfs_probe: skipped — no Anomaly install detected");
        return;
    };
    let report = anomaly_root::probe_stock_assets(&root).expect("VFS mount should succeed");
    eprintln!("{report}");
    assert!(report.fsgame_ltx, "disk fsgame.ltx");
    assert!(report.system_ltx, "configs/system.ltx (db or loose)");
    assert!(report.game_relations, "configs/creatures/game_relations.ltx");
    assert!(report.visual_memory_script, "scripts/visual_memory_manager.script");
    assert!(report.all_spawn, "spawns/all.spawn");
    assert!(report.level_cordon, "Cordon level (l01_escape)");
    assert!(report.stalker_perception, "stalker perception in system.ltx");
}
