//! Integration tests for `world_loader`, `alife_manager`, and `EngineRuntime` VFS/co-op wiring.

#[path = "../../test_support/stock_overlay.rs"]
mod stock_overlay;

#[test]
#[ignore = "requires XRAY_ANOMALY_ROOT with original Anomaly resources"]
fn stock_all_spawn_archive_loads_from_vfs() {
    let root = std::env::var_os("XRAY_ANOMALY_ROOT").expect("set XRAY_ANOMALY_ROOT");
    let (_overlay, mut vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
    let archive = xray_formats::load_all_spawn_from_vfs(&vfs, "all")
        .expect("parse original all.spawn through VFS");
    assert!(!archive.spawns.is_empty());
    assert!(archive.header.level_count > 0);
    let mut manager =
        xray_engine::alife_manager::AlifeManager::load_new_game_spawn_context(&vfs, "all")
            .expect("initialize production new-game spawn context from original all.spawn");
    assert_eq!(manager.spawn_guid, archive.header.guid);
    assert_eq!(
        manager.game_graph().unwrap().vertices.len(),
        archive.game_graph.vertices.len()
    );
    assert!(
        manager.entities.is_empty(),
        "loading the archive must not invent live objects"
    );
    let ids = manager.new_game_server_ids().expect("new-game server IDs");
    assert!(ids.is_reserved(0));
    assert!(!ids.is_reserved(1));
    // Synthetic already-constructed objects exercise the production registry and
    // allocator together. They are not stock CSE instances or a playable actor.
    let mut registry = manager.clone();
    let mut actor = LiveAlifeEntity {
        id: INVALID_OBJECT_ID,
        parent_id: INVALID_OBJECT_ID,
        story_id: 17,
        name: "test actor".into(),
        section: "actor".into(),
        role: EntityRole::LocalHostActor,
        kind: ScopAlifeKind::Actor,
        position: [1.0, 2.0, 3.0],
        angle: [0.0; 3],
        velocity: [0.0; 3],
        health: 0.8,
        online: false,
        game_vertex_id: 0,
        level_vertex_id: 0,
        anim_state: 0,
        weapon_state: 0,
        visual_name: None,
        dirty_net_sync: false,
        source_scop: None,
    };
    let mut source = build_sample_scop_and_scoc().0.entities[0].clone();
    source.spawn.id = INVALID_OBJECT_ID;
    actor.source_scop = Some(source);
    assert_eq!(
        registry.register_constructed_server_entity(actor.clone()),
        Ok(0)
    );
    assert_eq!(registry.host_actor().unwrap().id, 0);
    assert_eq!(
        registry
            .host_actor()
            .unwrap()
            .to_scop_entity()
            .unwrap()
            .health(),
        Some(0.8)
    );
    assert_eq!(
        registry
            .host_actor()
            .unwrap()
            .to_scop_entity()
            .unwrap()
            .id(),
        0
    );
    let mut item = actor.clone();
    item.role = EntityRole::Weapon;
    item.kind = ScopAlifeKind::Weapon;
    item.parent_id = 0;
    item.story_id = 18;
    assert_eq!(
        registry.register_constructed_server_entity(item.clone()),
        Ok(1)
    );
    assert_eq!(registry.find_by_story_id(18).unwrap().id, 1);
    assert!(
        registry
            .register_constructed_server_entity(item.clone())
            .is_err()
    );
    item.story_id = 19;
    assert_eq!(registry.register_constructed_server_entity(item), Ok(2));
    assert!(registry.remove_constructed_server_entity(0, 10).is_err());
    registry.remove_constructed_server_entity(1, 10).unwrap();
    registry.remove_constructed_server_entity(2, 10).unwrap();
    registry.remove_constructed_server_entity(0, 10).unwrap();
    assert!(registry.host_actor().is_none());
    assert!(registry.find_by_story_id(18).is_none());
    assert_eq!(registry.register_constructed_server_entity(actor), Ok(0));
    let roots = xray_engine::alife_manager::AlifeManager::spawn_graph_roots(&archive);
    assert_eq!(manager.new_game_spawn_roots(), roots);
    assert_eq!(
        manager.new_game_spawns().unwrap().spawns.len(),
        archive.spawns.len()
    );
    assert!(!roots.is_empty());
    assert!(
        roots
            .iter()
            .all(|id| archive.spawns.iter().any(|v| v.spawn_id == *id))
    );
    assert!(
        roots
            .iter()
            .all(|id| !archive.edges.iter().any(|edge| edge.to == *id))
    );
    for vertex in archive
        .spawns
        .iter()
        .filter(|v| v.spawn.section == "actor" || v.spawn.section == "wpn_pm")
    {
        eprintln!(
            "stock spawn {} graph_id={} entity_id={} parent={} position={:?}",
            vertex.spawn.section,
            vertex.spawn_id,
            vertex.spawn.id,
            vertex.spawn.parent_id,
            vertex.spawn.position
        );
    }
    let actor = archive
        .spawns
        .iter()
        .find(|vertex| vertex.spawn.section == "actor")
        .unwrap();
    assert_eq!(
        &actor.update_packet[..2],
        &xray_formats::spawns::M_UPDATE.to_le_bytes()
    );
    let update = xray_formats::spawns::AlifeActorUpdate::parse(&actor.update_packet[2..])
        .expect("decode stock actor UPDATE_Read packet");
    eprintln!(
        "stock actor update position={:?} health={} item_count={}",
        update.position, update.health, update.item_count
    );
    let mut record = xray_formats::savegames::SaveObjectRecord {
        spawn: actor.spawn.clone(),
        update_msg_id: xray_formats::spawns::M_UPDATE,
        update_payload: actor.update_packet[2..].to_vec(),
    };
    record.update_payload[9..13].copy_from_slice(&123.0f32.to_le_bytes());
    let source = ScopAlifeEntity::from_save_object(&record).expect("decode actor state");
    let mut hydrated = LiveAlifeEntity::from_scop_entity(&source);
    assert_eq!(
        hydrated.position[0], 123.0,
        "UPDATE_Read overrides spawn position"
    );
    hydrated.position = [9.0, 8.0, 7.0];
    hydrated.health = 0.75;
    let exported = hydrated.to_scop_entity().unwrap();
    let exported_update =
        xray_formats::spawns::AlifeActorUpdate::parse(&exported.update_payload).unwrap();
    assert_eq!(exported_update.position, hydrated.position);
    assert_eq!(exported_update.health, hydrated.health);
    let state = actor.spawn.decode_alife_state().expect("actor ALife state");
    let graph_vertex = &archive.game_graph.vertices[usize::from(state.game_vertex_id)];
    let level = archive
        .game_graph
        .header
        .levels
        .iter()
        .find(|level| level.id == graph_vertex.level_id)
        .expect("actor spawn graph level");
    eprintln!(
        "stock actor spawn game_vertex={} level={} level_vertex={}",
        state.game_vertex_id, level.name, state.level_vertex_id
    );
    let old_guid = manager.spawn_guid;
    assert!(
        manager
            .load_spawn_archive(&vfs, "missing_spawn_for_test")
            .is_err()
    );
    assert_eq!(manager.spawn_guid, old_guid);
    assert_eq!(manager.new_game_spawn_roots(), roots);
    assert!(manager.new_game_spawns().is_some());
    // Modify only a temporary copy of the stock archive's header GUID.
    let mut invalid = vfs.read_bytes("spawns\\all.spawn").unwrap();
    assert_eq!(&invalid[..4], &0u32.to_le_bytes());
    invalid[28] ^= 1;
    let temp = make_temp_gamedata("spawn_graph_guid");
    fs::create_dir_all(temp.0.join("spawns")).unwrap();
    fs::write(temp.0.join("spawns").join("bad.spawn"), invalid).unwrap();
    vfs.mount_loose_dir(&temp.0);
    let error = manager.load_spawn_archive(&vfs, "bad").unwrap_err();
    assert!(error.to_string().contains("GUIDs do not match"), "{error}");
    assert_eq!(manager.spawn_guid, old_guid);
    assert_eq!(manager.new_game_spawn_roots(), roots);
    assert!(manager.new_game_spawns().is_some());
    manager.load_spawn_archive(&vfs, "all").unwrap();
    assert!(manager.new_game_spawns().is_none());
    assert!(manager.new_game_spawn_roots().is_empty());
    assert!(manager.new_game_server_ids().is_none());
    assert!(manager.entities.is_empty());
}

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use xray_engine::alife_manager::{
    AlifeManager, EntityRegistrationError, EntityRole, LiveAlifeEntity,
};
use xray_engine::game_loop::{EngineConfig, EngineRuntime, NetworkSession};
use xray_engine::input::EngineInput;
use xray_engine::window::WindowConfig;
use xray_engine::world_loader::{LevelLoadConfig, WorldLoader};
use xray_formats::cform::{CformModel, CformTriangle};
use xray_formats::chunk::ChunkWriter;
use xray_formats::level::{VertexElement9, d3d_decl_type, d3d_decl_usage, level_chunks};
use xray_formats::ogf::{OgfVisualType, ogf_chunks};
use xray_formats::savegames::{SavedGameTask, SavedTaskScriptHelper};
use xray_formats::scoc::{ScocFile, ScocInventoryItem, ScocPeerState};
use xray_formats::scop::{
    ScopActorStats, ScopAlifeEntity, ScopAlifeKind, ScopAlifePayload, ScopGraphAndQuests,
    ScopHeader, ScopSaveFile, ScopStoryQuest, ScopWeatherState,
};
use xray_formats::spawns::{
    AlifeCreatureAbstractState, AlifeCreatureActorState, AlifeDynamicVisualState,
    AlifeHumanAbstractState, AlifeHumanStalkerState, AlifeMonsterAbstractState, AlifeObjectState,
    AlifeTraderAbstractState, INVALID_OBJECT_ID, INVALID_SPAWN_STORY_ID, ServerPhSkeletonState,
    ServerVisualState, alife_object_flags, ph_skeleton_flags,
};
use xray_net::{ClientSession, EntityDelta, HostSession};
use xray_vfs::VirtualFileSystem;

#[test]
fn live_registry_rejects_duplicate_identity_without_overwriting() {
    let mut registry = AlifeManager::default();
    let entity = LiveAlifeEntity {
        id: 21,
        parent_id: INVALID_OBJECT_ID,
        story_id: 17,
        name: "original".into(),
        section: "wpn_pm".into(),
        role: EntityRole::Weapon,
        kind: ScopAlifeKind::Weapon,
        position: [1.0, 2.0, 3.0],
        angle: [0.0; 3],
        velocity: [0.0; 3],
        health: 1.0,
        online: false,
        game_vertex_id: 0,
        level_vertex_id: 0,
        anim_state: 0,
        weapon_state: 0,
        visual_name: None,
        dirty_net_sync: false,
        source_scop: None,
    };
    registry.register_entity(entity.clone()).unwrap();
    let mut duplicate = entity.clone();
    duplicate.name = "replacement".into();
    assert_eq!(
        registry.register_entity(duplicate.clone()),
        Err(EntityRegistrationError::DuplicateId(21))
    );
    duplicate.id = 22;
    assert_eq!(
        registry.register_entity(duplicate.clone()),
        Err(EntityRegistrationError::DuplicateStoryId(17))
    );
    duplicate.id = INVALID_OBJECT_ID;
    assert_eq!(
        registry.register_entity(duplicate),
        Err(EntityRegistrationError::InvalidId)
    );
    assert_eq!(registry.entity(21).unwrap().name, "original");
    assert_eq!(registry.find_by_story_id(17).unwrap().id, 21);
    assert!(registry.entity(22).is_none());
    assert_eq!(registry.remove_entity(21).unwrap(), entity);
    assert!(registry.find_by_story_id(17).is_none());
    assert!(registry.remove_entity(21).is_none());
    registry.register_entity(entity).unwrap();
    let template = registry.entity(21).unwrap().clone();
    for id in 1..INVALID_OBJECT_ID {
        if id == 21 {
            continue;
        }
        let mut item = template.clone();
        item.id = id;
        item.story_id = u32::MAX;
        registry.register_entity(item).unwrap();
    }
    assert_eq!(registry.try_allocate_entity_id(), None);
    registry.remove_entity(300);
    assert_eq!(registry.try_allocate_entity_id(), Some(300));
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_temp_gamedata(tag: &str) -> TempDirGuard {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("xray_engine_test_{tag}_{nonce}"));
    fs::create_dir_all(&dir).expect("create temp test gamedata dir");
    TempDirGuard(dir)
}

fn write_decl_elem(out: &mut Vec<u8>, elem: VertexElement9) {
    out.extend_from_slice(&elem.stream.to_le_bytes());
    out.extend_from_slice(&elem.offset.to_le_bytes());
    out.push(elem.decl_type);
    out.push(elem.method);
    out.push(elem.usage);
    out.push(elem.usage_index);
}

fn build_synthetic_level_bytes() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    // 1. level.geom: 1 VB (4 vertices), 1 IB (6 indices = quad)
    let mut vb_stream = Vec::new();
    vb_stream.extend_from_slice(&1u32.to_le_bytes());
    write_decl_elem(
        &mut vb_stream,
        VertexElement9 {
            stream: 0,
            offset: 0,
            decl_type: d3d_decl_type::FLOAT3,
            method: 0,
            usage: d3d_decl_usage::POSITION,
            usage_index: 0,
        },
    );
    write_decl_elem(&mut vb_stream, VertexElement9::END);
    vb_stream.extend_from_slice(&4u32.to_le_bytes());
    for p in [
        [-20.0f32, 2.5, -20.0],
        [20.0, 2.5, -20.0],
        [20.0, 2.5, 20.0],
        [-20.0, 2.5, 20.0],
    ] {
        for c in p {
            vb_stream.extend_from_slice(&c.to_le_bytes());
        }
    }

    let mut ib_stream = Vec::new();
    ib_stream.extend_from_slice(&1u32.to_le_bytes());
    ib_stream.extend_from_slice(&6u32.to_le_bytes());
    for i in [0u16, 1, 2, 0, 2, 3] {
        ib_stream.extend_from_slice(&i.to_le_bytes());
    }

    let mut geom_w = ChunkWriter::new();
    geom_w.write_chunk(level_chunks::FSL_VB, &vb_stream);
    geom_w.write_chunk(level_chunks::FSL_IB, &ib_stream);
    let geom_bytes = geom_w.into_bytes();

    // 2. level: 2 shaders, 1 visual referencing VB 0 / IB 0 with shader_id 1
    let mut shd = Vec::new();
    shd.extend_from_slice(&2u32.to_le_bytes());
    shd.extend_from_slice(b"\0");
    shd.extend_from_slice(b"levels\\escape_ground/grnd\\grnd_earth_01\0");

    let mut vis0 = ChunkWriter::new();
    let mut hdr = vec![4u8, OgfVisualType::Normal as u8];
    hdr.extend_from_slice(&1u16.to_le_bytes()); // shader_id = 1
    hdr.extend_from_slice(&[0u8; 40]); // bbox + bsphere
    vis0.write_chunk(ogf_chunks::OGF_HEADER, &hdr);
    let mut gcont = Vec::new();
    for v in [0u32, 0, 4, 0, 0, 6] {
        gcont.extend_from_slice(&v.to_le_bytes());
    }
    vis0.write_chunk(ogf_chunks::OGF_GCONTAINER, &gcont);

    let mut vis_wrap = ChunkWriter::new();
    vis_wrap.write_chunk(0, &vis0.into_bytes());

    let mut lvl_w = ChunkWriter::new();
    lvl_w.write_chunk(level_chunks::FSL_HEADER, &[14u8, 0, 0, 0]);
    lvl_w.write_chunk(level_chunks::FSL_SHADERS, &shd);
    lvl_w.write_chunk(level_chunks::FSL_VISUALS, &vis_wrap.into_bytes());
    let level_bytes = lvl_w.into_bytes();

    // 3. level.cform: walkable horizontal ground quad at Y = 2.5 (counter-clockwise upward normal)
    let cform = CformModel::from_parts(
        vec![
            [-50.0, 2.5, -50.0],
            [-50.0, 2.5, 50.0],
            [50.0, 2.5, 50.0],
            [50.0, 2.5, -50.0],
        ],
        vec![
            CformTriangle {
                verts: [0, 1, 2],
                material: 1,
                suppress_shadows: false,
                suppress_wm: false,
                sector: 0,
            },
            CformTriangle {
                verts: [0, 2, 3],
                material: 1,
                suppress_shadows: false,
                suppress_wm: false,
                sector: 0,
            },
        ],
    )
    .expect("build synthetic cform");

    let mut cform_bytes = Vec::new();
    cform_bytes.extend_from_slice(&cform.header.version.to_le_bytes());
    cform_bytes.extend_from_slice(&cform.header.vert_count.to_le_bytes());
    cform_bytes.extend_from_slice(&cform.header.face_count.to_le_bytes());
    for f in cform.header.aabb.min {
        cform_bytes.extend_from_slice(&f.to_le_bytes());
    }
    for f in cform.header.aabb.max {
        cform_bytes.extend_from_slice(&f.to_le_bytes());
    }
    for v in &cform.vertices {
        for f in *v {
            cform_bytes.extend_from_slice(&f.to_le_bytes());
        }
    }
    for t in &cform.triangles {
        for vi in t.verts {
            cform_bytes.extend_from_slice(&vi.to_le_bytes());
        }
        cform_bytes.extend_from_slice(&t.to_raw_dummy().to_le_bytes());
    }

    (level_bytes, geom_bytes, cform_bytes)
}

fn build_sample_scop_and_scoc() -> (ScopSaveFile, ScocFile) {
    let sample_alife = |gvid, lvid, story_id| AlifeObjectState {
        game_vertex_id: gvid,
        distance: 1.0,
        direct_control: true,
        level_vertex_id: lvid,
        flags: alife_object_flags::SWITCH_ONLINE | alife_object_flags::CAN_SAVE,
        custom_data: String::new(),
        story_id,
        spawn_story_id: INVALID_SPAWN_STORY_ID,
        subclass_payload: Vec::new(),
    };
    let sample_dyn = |gvid, lvid, story_id, vis: &str| AlifeDynamicVisualState {
        alife: sample_alife(gvid, lvid, story_id),
        visual: ServerVisualState {
            visual_name: vis.to_string(),
            flags: 0,
        },
        trailing: Vec::new(),
    };
    let sample_skel = || ServerPhSkeletonState {
        startup_animation: "idle".to_string(),
        flags: ph_skeleton_flags::ACTIVE,
        source_id: INVALID_OBJECT_ID,
        saved_bones: None,
    };

    let actor_state = AlifeCreatureActorState {
        creature: AlifeCreatureAbstractState {
            base: sample_dyn(12, 4200, 0, "actors\\stalker_hero\\stalker_hero_1"),
            team: 0,
            squad: 0,
            group: 0,
            health: 0.95,
            dynamic_out_restrictions: Vec::new(),
            dynamic_in_restrictions: Vec::new(),
            killer_id: INVALID_OBJECT_ID,
            game_death_time: 0,
            trailing: Vec::new(),
        },
        trader: AlifeTraderAbstractState {
            money: 25000,
            specific_character: "actor".to_string(),
            trader_flags: 1,
            character_profile: "actor".to_string(),
            community_index: 0,
            rank: 1200,
            reputation: 150,
            character_name: "Zilla".to_string(),
            deadbody_can_take: true,
            deadbody_closed: false,
        },
        skeleton: sample_skel(),
        holder_id: INVALID_OBJECT_ID,
        trailing: Vec::new(),
    };

    let wolf_state = AlifeHumanStalkerState {
        human: AlifeHumanAbstractState {
            trader: AlifeTraderAbstractState {
                money: 1500,
                specific_character: "esc_2_12_stalker_wolf".to_string(),
                trader_flags: 1,
                character_profile: "esc_2_12_stalker_wolf".to_string(),
                community_index: 1,
                rank: 900,
                reputation: 400,
                character_name: "Wolf".to_string(),
                deadbody_can_take: true,
                deadbody_closed: false,
            },
            monster: AlifeMonsterAbstractState {
                creature: AlifeCreatureAbstractState {
                    base: sample_dyn(14, 5100, 6, "actors\\stalker_neutral\\stalker_neutral_3"),
                    team: 1,
                    squad: 1,
                    group: 1,
                    health: 1.0,
                    dynamic_out_restrictions: Vec::new(),
                    dynamic_in_restrictions: Vec::new(),
                    killer_id: INVALID_OBJECT_ID,
                    game_death_time: 0,
                    trailing: Vec::new(),
                },
                out_space_restrictors: String::new(),
                in_space_restrictors: String::new(),
                smart_terrain_id: INVALID_OBJECT_ID,
                task_reached: false,
                trailing: Vec::new(),
            },
            equipment_prefs: vec![1, 2, 1],
            main_weapon_prefs: vec![2, 1],
            trailing: Vec::new(),
        },
        skeleton: sample_skel(),
        trailing: Vec::new(),
    };

    let mut quests = ScopGraphAndQuests::default();
    quests.add_quest(ScopStoryQuest {
        owner_id: 0,
        task: SavedGameTask {
            task_id: "esc_coop_sync".to_string(),
            task_state: 1,
            task_type: 0,
            receive_time: 1000,
            finish_time: 0,
            time_to_complete: 0,
            timer_finish: 0,
            title: "Meet Falcon at Rookie Village".to_string(),
            description: "Test story quest".to_string(),
            script_helper: SavedTaskScriptHelper::default(),
            icon_texture_name: "ui_iconsTotal_grouping".to_string(),
            map_hint: "Rookie Village".to_string(),
            map_location: "green_location".to_string(),
            map_object_id: 1,
            priority: 1,
        },
    });
    quests.set_active_quest("esc_coop_sync");

    let scop = ScopSaveFile {
        header: ScopHeader {
            level_id: Some(0),
            level_name: "l01_escape".to_string(),
            actor_stats: ScopActorStats {
                position: [12.0, 4.3, -8.0],
                angles: [0.0, 1.25, 0.0],
                money: 25000,
                rank: 1200,
                reputation: 150,
                health: 0.95,
                actor_name: "Zilla".to_string(),
                ..Default::default()
            },
            ..Default::default()
        },
        entities: vec![
            ScopAlifeEntity::new(
                0,
                "actor",
                "single_player",
                [12.0, 4.3, -8.0],
                [0.0, 1.25, 0.0],
                ScopAlifePayload::Actor(actor_state),
            ),
            ScopAlifeEntity::new(
                1,
                "stalker",
                "esc_2_12_stalker_wolf",
                [18.0, 2.5, -2.0],
                [0.0, 0.0, 0.0],
                ScopAlifePayload::Stalker(wolf_state),
            ),
        ],
        graph_and_quests: quests,
        weather: ScopWeatherState {
            current_weather: "w_clear1".to_string(),
            next_weather: "w_clear1".to_string(),
            cycle_time_sec: 32_400.0,
            ..Default::default()
        },
        extra_chunks: Vec::new(),
    };

    let mut peer_state = ScocPeerState::default();
    peer_state.head_tbl.visual = Some("actors\\stalker_merc\\stalker_merc_2.ogf".to_string());
    peer_state.head_tbl.faction = Some("stalker".to_string());
    peer_state
        .inventory
        .push(ScocInventoryItem::new("wpn_ak74m", 0.92));
    peer_state
        .inventory
        .push(ScocInventoryItem::new("medkit_army", 1.0));
    let scoc = ScocFile::from_peer_state(&peer_state);

    (scop, scoc)
}

#[test]
fn test_world_loader_and_weather_cycle_from_vfs() {
    let temp = make_temp_gamedata("world_loader");
    let level_dir = temp.0.join("levels").join("l01_escape");
    let weather_dir = temp.0.join("configs").join("environment").join("weathers");
    fs::create_dir_all(&level_dir).unwrap();
    fs::create_dir_all(&weather_dir).unwrap();

    let (level_bytes, geom_bytes, cform_bytes) = build_synthetic_level_bytes();
    fs::write(level_dir.join("level"), level_bytes).unwrap();
    fs::write(level_dir.join("level.geom"), geom_bytes).unwrap();
    fs::write(level_dir.join("level.cform"), cform_bytes).unwrap();
    fs::write(
        weather_dir.join("w_clear1.ltx"),
        "[09:00:00]\nambient_color = 0.25, 0.25, 0.25\nsky_color = 0.7, 0.8, 1.0\nsun_color = 1.0, 0.95, 0.85\nrain_density = 0.0\nwind_velocity = 3.5\nwind_direction = 45.0\n",
    )
    .unwrap();

    let mut vfs = VirtualFileSystem::new();
    vfs.mount_loose_dir(&temp.0);

    let mut world = WorldLoader::load_from_vfs(
        &vfs,
        &LevelLoadConfig {
            level_dir: "$game_levels$/l01_escape".to_string(),
            resolve_visual_meshes: true,
            resolve_textures: true,
            load_fastpath_geom: false,
            load_optional_aux: false,
            load_weather: true,
        },
    )
    .expect("load world from VFS");

    let summary = world.summary();
    assert_eq!(summary.raw_visual_count, 1);
    assert_eq!(summary.resolved_mesh_count, 1);
    assert_eq!(summary.cform_triangle_count, 2);
    assert_eq!(summary.weather_cycle_count, 1);
    assert_eq!(world.visual_meshes[0].mesh.vertices.len(), 4);
    assert_eq!(
        world.visual_meshes[0].texture_links[0].diffuse_dds,
        "textures\\grnd\\grnd_earth_01.dds"
    );

    let ground_y = world
        .ground_height_at([0.0, 10.0, 0.0], 20.0)
        .expect("ground hit expected");
    assert!((ground_y - 2.5).abs() < 1e-4);

    let env = world
        .step_weather(0.5, [0.0, 4.3, 0.0], [0.0, 0.0, 1.0], 450.0)
        .expect("weather cycle should evaluate");
    assert!((env.sky_color[2] - 1.0).abs() < 0.05);

    // Simulate successful GPU ownership transfer: backing allocations go away,
    // while collision and material metadata remain available to the runtime.
    world.drop_cpu_geometry_after_gpu_upload();
    assert!(world.level_geom.is_none());
    assert!(world.level_geomx.is_none());
    assert_eq!(world.visual_meshes[0].mesh.vertices.capacity(), 0);
    assert_eq!(world.visual_meshes[0].mesh.indices.capacity(), 0);
    assert!(world.level_data.visuals[0].vertices.is_none());
    assert_eq!(world.level_data.visuals[0].indices.capacity(), 0);
    assert!(!world.visual_meshes[0].texture_links.is_empty());
    assert!((world.ground_height_at([0.0, 10.0, 0.0], 20.0).unwrap() - 2.5).abs() < 1e-4);
    world.drop_cpu_geometry_after_gpu_upload(); // idempotent cleanup
}

#[test]
fn test_save_load_presents_loading_stages() {
    let temp = make_temp_gamedata("loading_screen");
    let level_dir = temp.0.join("levels/l01_escape");
    let save_dir = temp.0.join("savedgames");
    fs::create_dir_all(&level_dir).unwrap();
    fs::create_dir_all(&save_dir).unwrap();
    let (level_bytes, geom_bytes, cform_bytes) = build_synthetic_level_bytes();
    fs::write(level_dir.join("level"), level_bytes).unwrap();
    fs::write(level_dir.join("level.geom"), geom_bytes).unwrap();
    fs::write(level_dir.join("level.cform"), cform_bytes).unwrap();
    let (scop, _) = build_sample_scop_and_scoc();
    fs::write(save_dir.join("loading_test.scop"), scop.to_bytes().unwrap()).unwrap();

    let mut vfs = VirtualFileSystem::new();
    vfs.mount_loose_dir(&temp.0);
    let config = EngineConfig {
        window: WindowConfig {
            visible: false,
            width: 320,
            height: 240,
            ..Default::default()
        },
        vsync: false,
        ..Default::default()
    };
    let Ok(mut runtime) = EngineRuntime::new(config, true) else {
        assert!(std::env::var_os("XRAY_REQUIRE_PHASE_D_GPU").is_none());
        return;
    };
    runtime.show_main_menu();
    let first_frame = runtime.renderer.as_ref().unwrap().stats().frame_index;
    let missing = runtime.start_game_from_vfs(&vfs, None, Some("savedgames/missing.scop"));
    assert!(missing.is_err());
    assert!(runtime.world.is_none());
    let after_failure = runtime.renderer.as_ref().unwrap().stats().frame_index;
    assert_eq!(
        after_failure,
        first_frame + 1,
        "show the loading screen before reading the save"
    );

    runtime
        .start_game_from_vfs(&vfs, None, Some("savedgames/loading_test.scop"))
        .unwrap();
    let after_load = runtime.renderer.as_ref().unwrap().stats().frame_index;
    assert_eq!(
        after_load,
        after_failure + 9,
        "present each actual loading stage"
    );
    assert!(runtime.alife.as_ref().unwrap().host_actor().is_some());
}

#[test]
fn test_alife_manager_scop_scoc_and_coop_runtime_loop() {
    let temp = make_temp_gamedata("alife_runtime");
    let level_dir = temp.0.join("levels").join("l01_escape");
    let save_dir = temp.0.join("savedgames");
    fs::create_dir_all(&level_dir).unwrap();
    fs::create_dir_all(&save_dir).unwrap();

    let (level_bytes, geom_bytes, cform_bytes) = build_synthetic_level_bytes();
    fs::write(level_dir.join("level"), level_bytes).unwrap();
    fs::write(level_dir.join("level.geom"), geom_bytes).unwrap();
    fs::write(level_dir.join("level.cform"), cform_bytes).unwrap();

    let (scop, scoc) = build_sample_scop_and_scoc();
    fs::write(save_dir.join("zilla_host.scop"), scop.to_bytes().unwrap()).unwrap();
    let scoc_bytes = scoc.to_bytes().unwrap();

    fs::create_dir_all(temp.0.join("configs")).unwrap();
    fs::write(temp.0.join("configs/system.ltx"), b"[system]\nvalue = 1\n").unwrap();
    fs::write(
        temp.0.join("configs/script.ltx"),
        b"[common]\nscript = _G\n",
    )
    .unwrap();

    let mut vfs = VirtualFileSystem::new();
    vfs.mount_loose_dir(&temp.0);

    // Initialize headless runtime & load world + host .scop from VFS
    let mut runtime = EngineRuntime::new(
        EngineConfig {
            window: WindowConfig {
                title: "TestEngineWorldAlife".to_string(),
                width: 320,
                height: 240,
                visible: false,
            },
            ..Default::default()
        },
        false,
    )
    .expect("create runtime");

    runtime.attach_title_vfs(std::sync::Arc::new(vfs));
    runtime.scripts.prepare_anomaly_bootstrap("").unwrap();
    runtime
        .execute_script(b"assert(not level.present())", "@before_world")
        .unwrap();
    let vfs = runtime.vfs.as_ref().unwrap().clone();

    runtime
        .load_world_and_save_from_vfs(
            &vfs,
            &LevelLoadConfig::minimal("$game_levels$/l01_escape"),
            Some("savedgames/zilla_host.scop"),
        )
        .expect("load world and scop savegame");

    runtime
        .execute_script(b"assert(level.present())", "@after_world")
        .unwrap();

    // Verify camera synchronized to host actor's saved position
    assert!((runtime.camera.position[0] - 12.0).abs() < 1e-4);
    assert!((runtime.camera.position[2] + 8.0).abs() < 1e-4);

    // Attach Falcon's .scoc peer inventory onto the live ALife manager
    let peer_entity_id = runtime
        .alife
        .as_mut()
        .unwrap()
        .attach_peer_scoc_bytes(1, "Falcon", 0xFA1C_0401, &scoc_bytes)
        .expect("attach peer scoc");

    {
        let mgr = runtime.alife.as_ref().unwrap();
        assert_eq!(mgr.online_entity_count(), 3); // Host + Wolf + Falcon peer
        assert_eq!(
            mgr.find_by_story_id(6).map(|e| e.name.as_str()),
            Some("esc_2_12_stalker_wolf")
        );
        let falcon_ent = mgr.entity(peer_entity_id).unwrap();
        assert!(matches!(
            falcon_ent.role,
            EntityRole::RemotePeerActor { slot: 1, .. }
        ));
        assert_eq!(
            falcon_ent.visual_name.as_deref(),
            Some("actors\\stalker_merc\\stalker_merc_2.ogf")
        );
        let falcon_avatar = mgr.peer_by_slot(1).unwrap();
        assert_eq!(falcon_avatar.inventory().len(), 2);
        assert_eq!(falcon_avatar.inventory()[0].section, "wpn_ak74m");
    }

    // Bind live Host/Client UDP loopback sessions so step_frame exercises full co-op delta path
    let host_sess = HostSession::new(0, false).expect("bind host udp");
    let host_addr = host_sess.local_addr().unwrap();
    let connect_addr: std::net::SocketAddr =
        format!("127.0.0.1:{}", host_addr.port()).parse().unwrap();
    let mut client_sess =
        ClientSession::connect(connect_addr, 0xFA1C_0401, "Falcon", false).expect("connect client");
    runtime.attach_network(NetworkSession::Host(host_sess));

    // Complete handshake across a few updates
    for _ in 0..16 {
        runtime.step_frame().expect("runtime step");
        client_sess.update().expect("client poll");
        if client_sess.state() == xray_net::ClientState::Connected {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }

    // Move host forward via EngineInput + verify host transform syncs back into ALifeManager
    runtime.input.begin_frame();
    runtime.input.on_key_down(EngineInput::VK_KEY_W);
    runtime.step_frame().expect("runtime step moving");

    // Client pushes Falcon's updated transform over UDP -> Host applies it into AlifeManager
    let peer_delta = EntityDelta {
        tick: 42,
        entity_id: peer_entity_id,
        pos: [24.0, 2.5, 6.0],
        yaw: 0.75,
        pitch: -0.1,
        vel: [1.5, 0.0, 0.0],
        anim_state: 3,
        weapon_state: 1,
        health: 0.88,
    };
    client_sess.send_entity_delta(&peer_delta).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(15));
    for _ in 0..4 {
        runtime.step_frame().expect("runtime recv delta");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }

    // Check roundtrip export to both host .scop and peer .scoc
    let mgr: &AlifeManager = runtime.alife.as_ref().unwrap();
    assert_eq!(mgr.entities_by_kind(ScopAlifeKind::Stalker).len(), 2);
    let exported_scop = mgr.export_to_scop(runtime.world.as_ref().map(|w| &w.weather));
    let re_parsed_scop = ScopSaveFile::parse(&exported_scop.to_bytes().unwrap()).unwrap();
    assert_eq!(re_parsed_scop.header.level_name, "l01_escape");
    assert_eq!(re_parsed_scop.entities.len(), 2); // Remote peer excluded from host .scop

    let exported_scoc = mgr.export_peer_scoc(peer_entity_id).unwrap();
    let re_parsed_peer = exported_scoc.extract_peer_state();
    assert_eq!(re_parsed_peer.inventory.len(), 2);
    assert_eq!(re_parsed_peer.inventory[0].section, "wpn_ak74m");

    // Verify Falcon avatar transform was applied if UDP packet arrived in time (apply_network_delta directly too)
    let mut direct_check = mgr.clone();
    assert!(direct_check.apply_network_delta(&peer_delta));
    let updated_falcon = direct_check.peer_by_slot(1).unwrap();
    assert_eq!(updated_falcon.position, [24.0, 2.5, 6.0]);
    assert!((updated_falcon.health - 0.88).abs() < 1e-4);
}

#[test]
#[ignore = "requires XRAY_ANOMALY_ROOT pointing at an installed Anomaly 1.5.2 directory"]
fn stock_new_game_creates_real_actor_and_pm_and_enters_cordon() {
    use xray_engine::game_loop::NewGameParams;
    let root = std::env::var_os("XRAY_ANOMALY_ROOT").expect("set XRAY_ANOMALY_ROOT");
    let vfs = std::sync::Arc::new(VirtualFileSystem::mount_game_root(root).expect("mount stock VFS"));

    // Verify stock `all.spawn` actor starts in `fake_start` (gvid 5303, lvid 315)
    let mut mgr = AlifeManager::load_new_game_spawn_context(&vfs, "all").expect("load all.spawn");
    mgr.set_can_register_objects(false);
    let actor_id = mgr
        .instantiate_new_game_actor_from_archive(*b"S_ACTOR ", 0)
        .expect("instantiate real ServerActor from all.spawn");
    assert_eq!(actor_id, 0);
    assert_eq!(mgr.level_name, "fake_start");
    let srv = mgr.server_actor().expect("ServerActor registered");
    assert_eq!(srv.game_vertex_id, 5303);
    assert_eq!(srv.level_vertex_id, 315);
    assert!(mgr.scheduled_objects().contains(&0));
    assert!(mgr.host_actor().is_some());
    assert!(mgr.new_game_server_ids().unwrap().is_reserved(0));

    // Attach initial `wpn_pm` through real server item registration
    let pm = xray_engine::actor::ServerWeaponItem::spawn_new(
        "wpn_pm",
        *b"WP_PM   ",
        0,
        srv.position,
        srv.level_vertex_id,
        srv.game_vertex_id,
        actor_id,
        8,
    );
    let pm_id = mgr.register_server_item(pm).expect("register wpn_pm");
    assert!(pm_id >= 1);
    assert!(mgr.server_actor().unwrap().children.contains(&pm_id));
    // Actor cannot be destroyed while child item is still attached
    assert!(matches!(
        mgr.unregister_server_actor(10),
        Err(xray_engine::alife_manager::ServerRegistrationError::EntityHasChildren(0))
    ));
    mgr.finalize_new_game_registration();
    assert!(mgr.server_actor().unwrap().registered);
    assert!(mgr.server_actor().unwrap().start_position_filled);

    // Resolve destination from stock `configs/plugins/new_game_start_locations.ltx`
    let (dest_level, dest_pos, dest_lvid, dest_gvid) =
        xray_engine::game_loop::resolve_start_location_from_vfs(
            &vfs,
            "rookie_village",
            Some("stalker"),
        )
        .expect("resolve rookie_village from stock LTX");
    assert_eq!(dest_level, "l01_escape");
    assert_eq!(dest_gvid, 454);
    assert_eq!(dest_lvid, 34075);

    // Clean destruction in reverse order
    mgr.unregister_server_item(pm_id, 20).expect("unregister wpn_pm");
    mgr.unregister_server_actor(30).expect("unregister actor");
    assert!(mgr.server_actor().is_none());
    assert!(mgr.host_actor().is_none());

    // Now exercise full headless EngineRuntime new-game flow into Cordon
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut runtime = EngineRuntime::new(config, false).expect("create headless runtime");
    runtime.attach_vfs(vfs.clone());
    runtime.set_pending_new_game_params(NewGameParams {
        character_name: Some("Strelok Test".into()),
        faction: Some("stalker".into()),
        start_location: Some("rookie_village".into()),
        money: Some(2500),
        difficulty: Some(1),
        economy: Some(1),
        story_mode: Some(true),
        loadout: vec!["wpn_pm".into()],
    });
    runtime
        .start_game_from_vfs(&vfs, None, None)
        .expect("start new game into resolved Cordon level");
    let c_actor = runtime.client_actor().expect("ClientActor must exist");
    assert!(c_actor.spawned && c_actor.is_local && c_actor.is_player);
    assert_eq!(c_actor.id, 0);
    assert_eq!(c_actor.money, 2500);
    let alife = runtime.alife.as_ref().expect("AlifeManager active");
    assert_eq!(alife.level_name, "l01_escape");
    assert_eq!(alife.server_actor().unwrap().character_name, "Strelok Test");
    assert_eq!(alife.server_actor().unwrap().game_vertex_id, dest_gvid);
    assert_eq!(alife.server_actor().unwrap().level_vertex_id, dest_lvid);
    assert_eq!(alife.server_items().values().filter(|item| item.parent_id == 0).count(), 1);
    assert!(alife.server_items().values().any(|item| item.name == "esc_wpn_fort" && item.online && !item.attached));
    assert!((runtime.physics.feet_position[0] - dest_pos[0]).abs() < 1.0);
    assert!((runtime.camera.position[1] - (runtime.physics.feet_position[1] + runtime.physics.active_eye_height())).abs() < 0.05);
    assert!(runtime.inventory.items.iter().any(|it| it.section == "wpn_pm"));
    runtime.destroy_session_entities();
    assert!(runtime.client_actor().is_none());
    assert!(runtime.alife.as_ref().unwrap().server_actor().is_none());
}

#[test]
fn squad_lifecycle_travels_offline_and_resumes_after_restart() {
    use xray_formats::ai_graph::{GameEdge, GameGraph, GameGraphHeader, GameLevelInfo, GameVertex};
    let temp = make_temp_gamedata("squad");
    fs::create_dir_all(temp.0.join("configs")).unwrap();
    fs::write(
        temp.0.join("configs/alife.ltx"),
        "[alife]\nswitch_distance = 10\nswitch_factor = 0.2\n",
    )
    .unwrap();
    let mut vfs = VirtualFileSystem::new();
    vfs.mount_loose_dir(&temp.0);
    let graph = GameGraph {
        header: GameGraphHeader {
            version: 8,
            vertex_count: 3,
            edge_count: 2,
            death_point_count: 0,
            guid: [0; 2],
            levels: vec![GameLevelInfo {
                name: "l01_escape".into(),
                offset: [0.; 3],
                id: 0,
                section: "escape".into(),
                guid: [0; 2],
            }],
        },
        vertices: (0..3)
            .map(|i| {
                let point = [[0., 0., 0.], [4., 0., 0.], [4., 0., 6.]][i];
                GameVertex {
                    local_point: point,
                    global_point: point,
                    level_id: 0,
                    level_vertex_id: 100 + i as u32,
                    vertex_types: [0; 4],
                    edge_offset: 126 + 6 * i as u32,
                    point_offset: 0,
                    neighbour_count: u8::from(i < 2),
                    death_point_count: 0,
                }
            })
            .collect(),
        edges: vec![
            GameEdge {
                target_vertex_id: 1,
                distance: 4.,
            },
            GameEdge {
                target_vertex_id: 2,
                distance: 6.,
            },
        ],
        death_points: vec![],
        cross_tables: vec![],
    };
    let (mut save, _) = build_sample_scop_and_scoc();
    let mut second = save.entities[1].clone();
    second.spawn.id = 2;
    if let ScopAlifePayload::Stalker(s) = &mut second.payload {
        s.human.monster.creature.base.alife.story_id = 99;
    }
    second.sync_state_payload();
    save.entities.push(second);
    let mut sim = AlifeManager::from_scop(&save);
    sim.attach_game_graph(graph.clone());
    sim.set_spatial_level("l01_escape", true);
    sim.load_alife_time_config(&vfs);
    for id in 0..=2 {
        let entity = sim.entities.get_mut(&id).unwrap();
        entity.position = [0.; 3];
        entity.game_vertex_id = 0;
        entity.level_vertex_id = 100;
    }
    let squad = sim
        .register_scripted_squad("monolith_sim_squad_novice", [0.; 3], 100, 0)
        .unwrap();
    for id in [2, 1] {
        sim.register_online_squad_member(squad, id).unwrap();
    }
    assert!(sim.register_online_squad_member(squad, 1).is_err());
    sim.entities.get_mut(&2).unwrap().position = [20., 0., 0.];
    sim.entities.get_mut(&0).unwrap().position = [32., 0., 0.];
    sim.step(1.);
    assert!(sim.entities[&squad].online);
    assert_eq!(sim.entities[&squad].position, [0.; 3]);
    assert!(sim.order_squad_travel(squad, 2, 2.));
    assert!(!sim.order_squad_travel(squad, 8, 2.));
    sim.entities.get_mut(&0).unwrap().position = [40., 0., 0.];
    sim.step(3.);
    assert!(sim.scheduled_objects().contains(&squad));
    assert!(sim.graph_objects_on_level(0).unwrap().contains(&squad));
    let snapshot = sim.export_to_scop(None);
    let native = snapshot.to_anomaly_scop_bytes().unwrap();
    let restored = AlifeManager::from_scop_bytes(&native).unwrap();
    assert_eq!(restored.squad_destination(squad), Some(2));
    assert!(!restored.entities[&squad].online);
    assert_eq!(restored.entities[&1].position, [4., 0., 2.]);
    let bytes = snapshot.to_bytes().unwrap();
    let mut sim = AlifeManager::from_scop_bytes(&bytes).unwrap();
    assert_eq!(sim.squad_destination(squad), Some(2));
    for id in [squad, 1, 2] {
        let entity = &sim.entities[&id];
        assert!(!entity.online);
        assert_eq!(entity.position, [4., 0., 2.]);
        assert_eq!((entity.game_vertex_id, entity.level_vertex_id), (1, 101));
    }
    sim.attach_game_graph(graph);
    sim.load_alife_time_config(&vfs);
    sim.set_spatial_level("l01_escape", true);
    sim.entities.get_mut(&0).unwrap().position = [14., 0., 6.];
    sim.step(2.);
    assert!(!sim.entities[&squad].online);
    assert_eq!(sim.squad_destination(squad), None);
    assert_eq!(sim.entities[&2].position, [4., 0., 6.]);
    sim.entities.get_mut(&0).unwrap().position = [12., 0., 6.];
    sim.step(1.);
    assert!(!sim.scheduled_objects().contains(&squad));
    for id in [squad, 1, 2] {
        assert!(sim.entities[&id].online);
    }
    sim.remove_entity(1).unwrap();
    sim.entities.get_mut(&2).unwrap().velocity = [1., 0., 0.];
    sim.step(1.);
    assert_eq!(sim.entities[&squad].position, [5., 0., 6.]);
    sim.remove_entity(squad).unwrap();
    assert!(sim.scheduled_objects().contains(&2));
    assert!(sim.graph_objects_on_level(0).unwrap().contains(&2));
}
