//! CALife per-entity online/offline and save continuity (chantier C).

use xray_engine::alife_manager::{AlifeManager, EntityRole, LiveAlifeEntity};
use xray_formats::scop::{ScopAlifeEntity, ScopAlifeKind, ScopAlifePayload};
use xray_formats::spawns::{
    AlifeObjectState, INVALID_OBJECT_ID, INVALID_STORY_ID, alife_object_flags,
};

fn switchable_stalker(id: u16, pos: [f32; 3], online: bool) -> LiveAlifeEntity {
    let flags = alife_object_flags::USE_SWITCHES
        | alife_object_flags::SWITCH_ONLINE
        | alife_object_flags::SWITCH_OFFLINE;
    let source = ScopAlifeEntity::new(
        id,
        "sim_default_stalker",
        format!("npc_{id}"),
        pos,
        [0.0; 3],
        ScopAlifePayload::DynamicObject(AlifeObjectState {
            game_vertex_id: 0,
            level_vertex_id: 0,
            distance: 0.0,
            direct_control: true,
            flags,
            custom_data: String::new(),
            story_id: id as u32,
            spawn_story_id: INVALID_STORY_ID,
            subclass_payload: vec![],
        }),
    );
    LiveAlifeEntity {
        id,
        parent_id: INVALID_OBJECT_ID,
        story_id: id as u32,
        name: format!("npc_{id}"),
        section: "sim_default_stalker".into(),
        role: EntityRole::Stalker,
        kind: ScopAlifeKind::Stalker,
        position: pos,
        angle: [0.0; 3],
        velocity: [0.0; 3],
        health: 1.0,
        online,
        game_vertex_id: 0,
        level_vertex_id: 0,
        anim_state: 0,
        weapon_state: 0,
        visual_name: None,
        dirty_net_sync: false,
        source_scop: Some(source),
    }
}

fn harness(level: &str) -> AlifeManager {
    let mut mgr = AlifeManager::default();
    mgr.set_switch_distances(100.0, 0.1);
    mgr.set_spatial_level(level, true);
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
    mgr.set_entity_level_origin(0, level);
    mgr
}

#[test]
fn alife_online_standalone_switches_via_alife_step() {
    let mut mgr = harness("l01_escape");
    mgr.insert_entity(switchable_stalker(3, [30.0, 0.0, 0.0], false));
    mgr.set_entity_level_origin(3, "l01_escape");
    mgr.step(0.1);
    mgr.step_calife_online_offline(0.1);
    assert!(
        mgr.entity(3).unwrap().online,
        "P0-3: standalone NPC must go online near actor"
    );
}

#[test]
fn alife_online_standalone_offline_after_actor_leaves() {
    let mut mgr = harness("l01_escape");
    mgr.insert_entity(switchable_stalker(4, [20.0, 0.0, 0.0], true));
    mgr.set_entity_level_origin(4, "l01_escape");
    mgr.entities.get_mut(&4).unwrap().position = [300.0, 0.0, 0.0];
    mgr.step(0.1);
    mgr.step_calife_online_offline(0.1);
    assert!(!mgr.entity(4).unwrap().online);
    assert!(mgr.scheduled_objects().contains(&4));
}

#[test]
fn alife_online_insert_entity_preserves_level_pin() {
    let mut mgr = harness("l01_escape");
    mgr.insert_entity(switchable_stalker(7, [10.0, 0.0, 0.0], false));
    mgr.set_entity_level_origin(7, "l01_escape");
    let mut refreshed = mgr.entity(7).unwrap().clone();
    refreshed.position = [11.0, 0.0, 0.0];
    mgr.insert_entity(refreshed);
    mgr.step(0.05);
    mgr.step_calife_online_offline(0.05);
    assert!(mgr.entity(7).unwrap().online);
}

#[test]
fn alife_online_offline_scop_round_trip_then_online_again() {
    let mut mgr = harness("l01_escape");
    mgr.insert_entity(switchable_stalker(8, [25.0, 0.0, 0.0], true));
    mgr.set_entity_level_origin(8, "l01_escape");
    mgr.entities.get_mut(&8).unwrap().position = [400.0, 0.0, 0.0];
    mgr.step_calife_online_offline(0.1);
    assert!(!mgr.entity(8).unwrap().online);
    let story = mgr.entity(8).unwrap().story_id;
    let bytes = mgr.export_to_scop(None).to_bytes().unwrap();
    let mut loaded = AlifeManager::from_scop_bytes(&bytes).unwrap();
    loaded.set_spatial_level("l01_escape", true);
    loaded.set_entity_level_origin(0, "l01_escape");
    loaded.set_entity_level_origin(8, "l01_escape");
    assert_eq!(loaded.entities.len(), mgr.entities.len());
    assert_eq!(loaded.entity(8).unwrap().story_id, story);
    loaded.entities.get_mut(&0).unwrap().position = [399.0, 0.0, 0.0];
    loaded.step_calife_online_offline(0.1);
    assert!(loaded.entity(8).unwrap().online);
    assert!(loaded.needs_client_factory_respawn(8));
    assert!(!loaded.scheduled_objects().contains(&8));
}

#[test]
fn alife_online_offline_scop_has_no_duplicate_alife_ids() {
    let mut mgr = harness("l01_escape");
    for id in [11u16, 12] {
        mgr.insert_entity(switchable_stalker(id, [15.0, 0.0, 0.0], false));
        mgr.set_entity_level_origin(id, "l01_escape");
    }
    mgr.step_calife_online_offline(0.1);
    let bytes = mgr.export_to_scop(None).to_bytes().unwrap();
    let loaded = AlifeManager::from_scop_bytes(&bytes).unwrap();
    let ids: Vec<_> = loaded.entities.keys().copied().collect();
    let unique: std::collections::BTreeSet<_> = ids.iter().copied().collect();
    assert_eq!(ids.len(), unique.len());
}

#[test]
fn alife_online_mixed_standalone_and_squad_member_offline_save() {
    use xray_formats::spawns::AlifeOnlineOfflineGroupState;

    let mut mgr = harness("l01_escape");
    let standalone = 20u16;
    mgr.insert_entity(switchable_stalker(standalone, [40.0, 0.0, 0.0], false));
    mgr.set_entity_level_origin(standalone, "l01_escape");
    mgr.insert_entity(switchable_stalker(21, [45.0, 0.0, 0.0], true));
    mgr.set_entity_level_origin(21, "l01_escape");

    let flags = alife_object_flags::USE_SWITCHES
        | alife_object_flags::SWITCH_ONLINE
        | alife_object_flags::SWITCH_OFFLINE;
    let group_id = 22u16;
    let group_entity = ScopAlifeEntity::new(
        group_id,
        "sim_squad_bandit",
        String::from("mixed_squad"),
        [45.0, 0.0, 0.0],
        [0.0; 3],
        ScopAlifePayload::OnlineOfflineGroup(AlifeOnlineOfflineGroupState {
            alife: AlifeObjectState {
                game_vertex_id: 0,
                level_vertex_id: 0,
                distance: 0.0,
                direct_control: true,
                flags,
                custom_data: String::new(),
                story_id: INVALID_STORY_ID,
                spawn_story_id: INVALID_STORY_ID,
                subclass_payload: vec![],
            },
            member_ids: vec![21],
            trailing: vec![],
        }),
    );
    let mut group_live = LiveAlifeEntity::from_scop_entity(&group_entity);
    group_live.online = true;
    mgr.insert_entity(group_live);

    mgr.step_calife_online_offline(0.1);
    assert!(mgr.entity(standalone).unwrap().online);
    mgr.entities.get_mut(&0).unwrap().position = [800.0, 0.0, 0.0];
    mgr.step(0.1);
    mgr.step_calife_online_offline(0.1);
    assert!(!mgr.entity(standalone).unwrap().online);
    assert!(mgr.scheduled_objects().contains(&standalone));

    let count_before = mgr.entities.len();
    let bytes = mgr.export_to_scop(None).to_bytes().unwrap();
    let mut restored = AlifeManager::from_scop_bytes(&bytes).unwrap();
    assert_eq!(restored.entities.len(), count_before);
    restored.set_switch_distances(100.0, 0.1);
    restored.set_spatial_level("l01_escape", true);
    restored.set_entity_level_origin(0, "l01_escape");
    for id in [standalone, 21, group_id] {
        restored.set_entity_level_origin(id, "l01_escape");
    }
    restored.entities.get_mut(&0).unwrap().position = [40.0, 0.0, 0.0];
    restored.step_calife_online_offline(0.1);
    assert!(restored.entity(standalone).unwrap().online);
    assert!(restored.entity(group_id).is_some());
    assert!(restored.entity(21).is_some());
}

#[test]
fn alife_online_offline_save_load_new_manager_online_factory_queue() {
    let mut mgr = harness("l01_escape");
    mgr.insert_entity(switchable_stalker(40, [22.0, 0.0, 0.0], true));
    mgr.set_entity_level_origin(40, "l01_escape");
    mgr.entities.get_mut(&40).unwrap().position = [500.0, 0.0, 0.0];
    mgr.step_calife_online_offline(0.1);
    assert!(!mgr.entity(40).unwrap().online);
    let bytes = mgr.export_to_scop(None).to_bytes().unwrap();
    let mut loaded = AlifeManager::from_scop_bytes(&bytes).unwrap();
    loaded.set_switch_distances(100.0, 0.1);
    loaded.set_spatial_level("l01_escape", true);
    loaded.host_actor_id = Some(0);
    loaded.set_entity_level_origin(0, "l01_escape");
    loaded.set_entity_level_origin(40, "l01_escape");
    loaded.entities.get_mut(&0).unwrap().position = [22.0, 0.0, 0.0];
    loaded.entities.get_mut(&40).unwrap().position = [25.0, 0.0, 0.0];
    loaded.step_calife_online_offline(0.1);
    assert!(loaded.entity(40).unwrap().online);
    assert!(loaded.needs_client_factory_respawn(40));
    assert!(loaded.client_factory_invariant_violations().is_empty());
}
