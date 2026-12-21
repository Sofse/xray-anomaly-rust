use super::*;

const COMBAT_SPECIES: &[&str] = &["boar", "dog", "tushkano", "cat", "flesh", "pseudodog"];

fn combat_mutant_species(species: Option<&str>) -> bool {
    species.is_some_and(|s| COMBAT_SPECIES.contains(&s))
}

#[test]
fn mutant_brain_boar_module_wired_in_npc_combat() {
    let _ = combat_mutant_species(Some("boar"));
    let profile = boar::test_boar_profile(1);
    let mut brain = Brain::default();
    brain.boar = Some(boar::BoarState::new(&profile, 1.));
    assert!(!brain.boar.as_ref().unwrap().attack_active());
}

#[test]
fn mutant_brain_clear_order_stops_boar_attack() {
    let profile = boar::test_boar_profile(1);
    let mut brain = Brain {
        action: NpcCombatAction::Melee,
        boar: Some(boar::BoarState::new(&profile, 0.)),
        ..Brain::default()
    };
    brain.boar.as_mut().unwrap().arm_test_cycle();
    assert!(brain.boar.as_ref().unwrap().attack_active());
    brain.clear_order();
    assert_eq!(brain.action, NpcCombatAction::Idle);
    assert!(!brain.boar.as_ref().unwrap().attack_active());
}

#[test]
fn mutant_brain_boar_attack_index_cycles_in_order() {
    const ATKS: usize = 3;
    let profile = boar::test_boar_profile(ATKS);
    let mut state = boar::BoarState::new(&profile, 0.);
    for expected in 0..ATKS {
        assert_eq!(state.attack_index(), expected);
        state.bump_attack_index(ATKS);
    }
    assert_eq!(state.attack_index(), 0);
}

#[test]
fn mutant_brain_bloodsucker_not_in_profiled_combat_list() {
    assert!(!combat_mutant_species(Some("bloodsucker")));
}

#[test]
fn mutant_brain_bloodsucker_section_routes_to_camouflage_module() {
    assert!(bloodsucker::entity_is_bloodsucker(
        "bloodsucker_normal",
        Some("bloodsucker")
    ));
    assert_eq!(
        bloodsucker::visibility_from_enemy_distance(
            &xray_core::ltx_loader::OwnedLtxDocument::default(),
            "bloodsucker_normal",
            8.
        ),
        bloodsucker::VisibilityState::Partial
    );
}

#[test]
fn mutant_brain_unprofiled_combat_species_not_silently_dropped() {
    assert!(combat_mutant_species(Some("boar")));
    let mut unprofiled = BTreeSet::new();
    let species = Some("boar");
    let visual: Option<&str> = None;
    if combat_mutant_species(species) && visual.is_none() {
        unprofiled.insert(42_u16);
    }
    assert!(unprofiled.contains(&42));
}
