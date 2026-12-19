use xray_engine::alife_manager::{AlifeManager, EntityRole, LiveAlifeEntity};
use xray_engine::game_loop::{EngineConfig, EngineRuntime};
use xray_formats::scop::ScopAlifeKind;

#[test]
fn actor_at_world_origin_overrides_stale_saved_stats() {
    let mut runtime = EngineRuntime::new(EngineConfig::default(), false).unwrap();
    let mut alife = AlifeManager::default();
    alife.actor_stats.position = [30.0, 40.0, 50.0];
    alife.insert_entity(LiveAlifeEntity {
        id: 0, parent_id: u16::MAX, story_id: u32::MAX,
        name: "actor".into(), section: "actor".into(), role: EntityRole::LocalHostActor,
        kind: ScopAlifeKind::Actor, position: [0.0; 3], angle: [0.1, 0.2, 0.0],
        velocity: [0.0; 3], health: 0.75, online: true, game_vertex_id: 0,
        level_vertex_id: 0, anim_state: 0, weapon_state: 0, visual_name: None,
        dirty_net_sync: false, source_scop: None,
    });
    runtime.attach_alife(alife);
    assert_eq!(runtime.physics.feet_position, [0.0; 3]);
    assert_eq!(runtime.camera.position, runtime.physics.eye_position());
    assert_eq!(runtime.camera.pitch, 0.1);
    assert_eq!(runtime.camera.yaw, 0.2);
    runtime.physics.feet_position = [2.0, 3.0, 4.0];
    runtime.step_frame().unwrap();
    let manager = runtime.alife.as_ref().unwrap();
    assert_eq!(manager.host_actor().unwrap().position, runtime.physics.feet_position);
    assert_eq!(manager.actor_stats.position, runtime.physics.feet_position);
}
