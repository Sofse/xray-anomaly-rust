//! Chantier A — stalker tactical parity scenarios (public API smoke tests).

use xray_engine::AlifeManager;

#[test]
fn tactical_stalker_enemy_assignment_defaults_unset() {
    let mgr = AlifeManager::default();
    assert!(mgr.stalker_enemy_assignment(1).is_none());
}

#[test]
fn tactical_stalker_squad_commander_api_exposed() {
    let mgr = AlifeManager::default();
    assert!(mgr.squad_commander_id(99).is_none());
}
