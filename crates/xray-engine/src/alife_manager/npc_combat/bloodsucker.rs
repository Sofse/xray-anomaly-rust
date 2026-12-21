//! Bloodsucker behavioural camouflage (`CAI_Bloodsucker::update_invisibility` / `can_be_seen`).
//!
//! Observers treat non-[`VisibilityState::Full`] suckers like C++ `visual_memory_manager`
//! ignoring the object — perception tracks decay without faking render cloak bits.

use xray_core::ltx_loader::OwnedLtxDocument;

use super::Sight;

const DEFAULT_FULL_RADIUS: f32 = 5.;
const DEFAULT_PARTIAL_RADIUS: f32 = 10.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisibilityState {
    No,
    Partial,
    Full,
}

impl VisibilityState {
    /// Mirrors `CAI_Bloodsucker::can_be_seen` (only full counts as optically present).
    pub fn can_be_seen(self) -> bool {
        matches!(self, Self::Full)
    }
}

pub fn section_is_bloodsucker(section: &str) -> bool {
    let s = section.to_ascii_lowercase();
    s.contains("bloodsucker") || s.contains("m_bloodsucker")
}

pub fn entity_is_bloodsucker(section: &str, species: Option<&str>) -> bool {
    species == Some("bloodsucker") || section_is_bloodsucker(section)
}

pub fn visibility_from_enemy_distance(
    settings: &OwnedLtxDocument,
    section: &str,
    horizontal_dist: f32,
) -> VisibilityState {
    let full = settings
        .read_f32(section, "full_visibility_radius", DEFAULT_FULL_RADIUS)
        .max(0.);
    let partial = settings
        .read_f32(section, "partial_visibility_radius", DEFAULT_PARTIAL_RADIUS)
        .max(full);
    if horizontal_dist <= full {
        VisibilityState::Full
    } else if horizontal_dist <= partial {
        VisibilityState::Partial
    } else {
        VisibilityState::No
    }
}

pub fn horizontal_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

pub fn camouflage_sight(sight: Sight, camouflage: VisibilityState) -> Sight {
    if camouflage.can_be_seen() {
        sight
    } else {
        Sight::Lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_core::ltx_loader::OwnedLtxDocument;

    #[test]
    fn bloodsucker_sections_match_stock_names() {
        assert!(section_is_bloodsucker("bloodsucker_normal"));
        assert!(section_is_bloodsucker("m_bloodsucker"));
        assert!(!section_is_bloodsucker("boar_normal"));
    }

    #[test]
    fn visibility_radii_follow_ltx_defaults() {
        let settings = OwnedLtxDocument::default();
        assert_eq!(
            visibility_from_enemy_distance(&settings, "bloodsucker_normal", 4.),
            VisibilityState::Full
        );
        assert_eq!(
            visibility_from_enemy_distance(&settings, "bloodsucker_normal", 8.),
            VisibilityState::Partial
        );
        assert_eq!(
            visibility_from_enemy_distance(&settings, "bloodsucker_normal", 15.),
            VisibilityState::No
        );
        assert!(!VisibilityState::Partial.can_be_seen());
        assert!(!VisibilityState::No.can_be_seen());
        assert!(matches!(
            camouflage_sight(Sight::InRange(2.), VisibilityState::Partial),
            Sight::Lost
        ));
    }
}