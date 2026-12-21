//! P1-7: publish-side ALife switch + unprofiled mutant smoke (no sandbox velocity merge).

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
        "sim_default_bandit_general",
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
        section: "sim_default_bandit_general".into(),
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

#[test]
fn parity_step_offline_npc_switches_online_and_unprofiled_mutant_steps() {
    let mut mgr = AlifeManager::default();
    mgr.set_switch_distances(100.0, 0.1);
    mgr.set_spatial_level("l01_escape", true);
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
    mgr.insert_entity(switchable_stalker(3, [30.0, 0.0, 0.0], false));
    mgr.insert_entity(LiveAlifeEntity {
        id: 9,
        parent_id: INVALID_OBJECT_ID,
        story_id: 9,
        name: "bloodsucker".into(),
        section: "bloodsucker_normal".into(),
        role: EntityRole::Mutant,
        kind: ScopAlifeKind::Mutant,
        position: [12.0, 0.0, 0.0],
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
    });
    mgr.set_entity_level_origin(0, "l01_escape");
    mgr.set_entity_level_origin(3, "l01_escape");
    mgr.set_entity_level_origin(9, "l01_escape");

    mgr.step(0.05);
    mgr.step_calife_online_offline(0.05);
    assert!(
        mgr.entity(3).unwrap().online,
        "standalone CALife switch must bring NPC online near actor"
    );

    mgr.step(0.05);
    let bs = mgr.entity(9).unwrap();
    assert_eq!(bs.section, "bloodsucker_normal");
    assert_eq!(
        bs.weapon_state, 0,
        "no fake cloak PPE on unprofiled bloodsucker (P1-10 behavioural vs visual)"
    );
}