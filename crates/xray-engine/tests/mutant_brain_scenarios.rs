//! Integration entry for boar Brain scenarios.
//!
//! Executable cases live in `alife_manager::npc_combat::mutant_brain_scenarios` so they
//! can reach `Brain` and `mod boar` without exporting test-only hooks on the crate root.

#[test]
fn mutant_brain_scenarios_documented_entry_point() {
    assert!(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/alife_manager/npc_combat/mutant_brain_scenarios.rs")
            .exists()
    );
}