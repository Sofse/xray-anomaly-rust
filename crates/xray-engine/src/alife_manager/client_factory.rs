//! `CALifeSwitchManager::add_online` client pairing for supported `CSE_ALife*` dynamics.
//!
//! C++ destroys the prior client/server entity then calls `xrServer::Process_spawn` with the
//! existing `CSE_Abstract` (`src/xrGame/alife_switch_manager.cpp`). Rust keeps the SCOP entity
//! and recreates Lua factory objects through [`super::level_objects::EngineRuntime::respawn_alife_factory_clients`].

use super::{AlifeManager, EntityRole, LiveAlifeEntity};
use xray_core::ltx_loader::OwnedLtxDocument;
use xray_formats::scop::{ScopAlifeKind, classify_alife_section};

/// Parity coverage label for `CSE_ALife*` → client constructor mapping (audit table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum CseClientFactorySupport {
    /// Rust recreates Lua server + client objects on online switch when bootstrap registered the CLSID.
    Integrated,
    /// Registry/`sync_level_objects` only; no script factory client today.
    Partial,
    /// Not represented in live ALife or intentionally out of scope.
    Absent,
}

const MUTANT_SERVER_CLASSES: &[&str] = &[
    "SM_BLOOD", "SM_BOARW", "SM_DOG_S", "SM_FLESH", "SM_P_DOG", "SM_BURER", "SM_CAT_S", "SM_CHIMS",
    "SM_CONTR", "SM_IZLOM", "SM_POLTR", "SM_GIANT", "SM_ZOMBI", "SM_SNORK", "SM_TUSHK", "SM_RAT",
    "SM_DOG_P", "SM_DOG_F",
];

/// Stock `configs/*.ltx` `class` field for entities that share a script `se_*` server creator.
pub(in crate::alife_manager) fn server_clsid_for_entity(
    settings: Option<&OwnedLtxDocument>,
    entity: &LiveAlifeEntity,
) -> Option<&'static str> {
    let settings = settings?;
    let section = entity.section.as_str();
    let kind = classify_alife_section(entity.id, section);
    let class = settings.read_str(section, "class")?;
    match (&entity.role, kind, class) {
        (EntityRole::Stalker, ScopAlifeKind::Stalker, "AI_STL_S") => Some("AI_STL_S"),
        (EntityRole::Mutant, ScopAlifeKind::Mutant, c) => MUTANT_SERVER_CLASSES
            .iter()
            .copied()
            .find(|supported| *supported == c),
        (EntityRole::Trader, ScopAlifeKind::Trader, "AI_TRD_S") => Some("AI_TRD_S"),
        _ => None,
    }
}

impl AlifeManager {
    pub(in crate::alife_manager) fn entity_expects_factory_client(
        &self,
        settings: Option<&OwnedLtxDocument>,
        entity: &LiveAlifeEntity,
    ) -> bool {
        server_clsid_for_entity(settings, entity).is_some()
    }

    /// IDs queued for `Process_spawn`-style Lua factory refresh after an online/offline switch.
    pub fn pending_client_factory_ids(&self) -> impl Iterator<Item = u16> + '_ {
        self.retired_clients.iter().copied()
    }
}

/// Static audit rows for `parity/alife-saves-continuity/CSE_CLIENT_FACTORY.md`.
#[allow(dead_code)]
pub fn cse_client_factory_audit_rows() -> &'static [(&'static str, CseClientFactorySupport)] {
    &[
        ("CSE_ALifeCreatureActor", CseClientFactorySupport::Integrated),
        ("CSE_ALifeHumanStalker", CseClientFactorySupport::Integrated),
        ("CSE_ALifeMonsterBase", CseClientFactorySupport::Integrated),
        ("CSE_ALifeTrader", CseClientFactorySupport::Partial),
        ("CSE_ALifeItemWeapon*", CseClientFactorySupport::Integrated),
        ("CSE_ALifeInventoryItem", CseClientFactorySupport::Integrated),
        ("CSE_ALifeOnlineOfflineGroup", CseClientFactorySupport::Partial),
        ("CSE_ALifeSmartTerrain", CseClientFactorySupport::Absent),
        ("CSE_ALifeDynamicObject", CseClientFactorySupport::Partial),
        ("CSE_ALifeHelicopter", CseClientFactorySupport::Absent),
        ("CSE_ALifeCar", CseClientFactorySupport::Absent),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_core::ltx_loader::{LoadedLtxSource, OwnedLtxDocument};
    use xray_formats::scop::{ScopAlifeEntity, ScopAlifePayload};
    use xray_formats::spawns::{AlifeObjectState, INVALID_OBJECT_ID, INVALID_STORY_ID};

    fn settings_with_class(section: &str, class: &str) -> OwnedLtxDocument {
        let text = format!("[{section}]\nclass = {class}\n");
        OwnedLtxDocument::from_sources(&[LoadedLtxSource {
            depth: 0,
            text,
            virtual_path: String::new(),
        }])
    }

    fn live_stalker(id: u16, section: &str) -> LiveAlifeEntity {
        LiveAlifeEntity {
            id,
            parent_id: INVALID_OBJECT_ID,
            story_id: id as u32,
            name: format!("npc_{id}"),
            section: section.into(),
            role: EntityRole::Stalker,
            kind: ScopAlifeKind::Stalker,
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
        }
    }

    fn live_mutant(id: u16, section: &str) -> LiveAlifeEntity {
        let mut e = live_stalker(id, section);
        e.role = EntityRole::Mutant;
        e.kind = ScopAlifeKind::Mutant;
        e
    }

    #[test]
    fn server_clsid_resolves_stalker_and_mutant_sections() {
        let settings = settings_with_class("sim_default_stalker", "AI_STL_S");
        let stalker = live_stalker(3, "sim_default_stalker");
        assert_eq!(
            server_clsid_for_entity(Some(&settings), &stalker),
            Some("AI_STL_S")
        );
        let settings = settings_with_class("boar_normal", "SM_BOARW");
        let boar = live_mutant(4, "boar_normal");
        assert_eq!(
            server_clsid_for_entity(Some(&settings), &boar),
            Some("SM_BOARW")
        );
        let blood = settings_with_class("bloodsucker_normal", "SM_BLOOD");
        let bs = live_mutant(5, "bloodsucker_normal");
        assert_eq!(
            server_clsid_for_entity(Some(&blood), &bs),
            Some("SM_BLOOD")
        );
    }

    #[test]
    fn unsupported_dynamic_object_has_no_factory_clsid() {
        let settings = settings_with_class("physic_stalker", "O_PHYS_S");
        let entity = LiveAlifeEntity {
            role: EntityRole::DynamicObject,
            kind: ScopAlifeKind::DynamicObject,
            section: "physic_stalker".into(),
            id: 9,
            parent_id: INVALID_OBJECT_ID,
            story_id: INVALID_STORY_ID,
            name: "box".into(),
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
            source_scop: Some(ScopAlifeEntity::new(
                9,
                "physic_stalker",
                "box",
                [0.0; 3],
                [0.0; 3],
                ScopAlifePayload::DynamicObject(AlifeObjectState {
                    game_vertex_id: 0,
                    level_vertex_id: 0,
                    distance: 0.0,
                    direct_control: true,
                    flags: 0,
                    custom_data: String::new(),
                    story_id: INVALID_STORY_ID,
                    spawn_story_id: INVALID_STORY_ID,
                    subclass_payload: vec![],
                }),
            )),
        };
        assert!(server_clsid_for_entity(Some(&settings), &entity).is_none());
    }
}