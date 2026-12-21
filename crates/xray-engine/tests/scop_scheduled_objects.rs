//! Chantier D: `SCH1` scheduled_objects SCOP chunk round-trip.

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
fn scop_scheduled_objects_round_trip_mixed_online_offline() {
    let mut mgr = harness("l01_escape");
    mgr.insert_entity(switchable_stalker(3, [20.0, 0.0, 0.0], true));
    mgr.set_entity_level_origin(3, "l01_escape");
    mgr.entities.get_mut(&3).unwrap().position = [300.0, 0.0, 0.0];
    mgr.step(0.1);
    mgr.step_calife_online_offline(0.1);
    assert!(!mgr.entity(3).unwrap().online);
    assert!(mgr.scheduled_objects().contains(&3));
    let bytes = mgr.export_to_scop(None).to_bytes().unwrap();
    let loaded = AlifeManager::from_scop_bytes(&bytes).unwrap();
    assert!(loaded.scheduled_objects().contains(&3));
}