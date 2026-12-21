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
pub enum CseClientFactorySupport {
    /// Rust recreates Lua server + client objects on online switch when bootstrap registered the CLSID.
    Integrated,
    /// Registry/`sync_level_objects` only; no script factory client today.
    Partial,
    /// Not represented in live ALife or intentionally out of scope.
    Absent,
}

/// Per-operation status for the factory matrix (`CSE_CLIENT_FACTORY.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum FactoryLifecycleOp {
    /// Same as C++ `Process_spawn` + ObjectFactory for this family.
    Integrated,
    /// SCOP/server registry only, or stub `sync_level_objects` row.
    Partial,
    /// Explicit no-op with diagnostic when invoked.
    Unsupported,
}

/// One audit row: CSE family → server CLSID, Lua client, lifecycle ops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub struct CseFactoryMatrixRow {
    pub cse_type: &'static str,
    pub client_game_class: &'static str,
    pub server_clsid: &'static str,
    pub create: FactoryLifecycleOp,
    pub restore: FactoryLifecycleOp,
    pub destroy: FactoryLifecycleOp,
    pub status: CseClientFactorySupport,
}

/// Why `respawn_alife_factory_clients` skipped or cannot run for an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactoryRespawnBlockReason {
    MissingEntity,
    NoLevelClientRow,
    UnsupportedCseFamily,
    MissingLtxClass,
    FactoryClassNotBootstrapped,
    OfflineEntity,
    GroupOrActorPassthrough,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactoryRespawnPlan {
    RecreateViaObjectFactory,
    DestroyLevelObjectsOnly,
    Skip(FactoryRespawnBlockReason),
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

    /// C++ `CALifeSwitchManager::add_online` idempotency: one server id, at most one pending factory pass.
    pub(in crate::alife_manager) fn queue_client_factory_respawn(&mut self, id: u16) {
        self.retired_clients.insert(id);
    }

    /// Host/save audit: duplicate ALife ids, orphan `retired_clients`, story↔id mismatches.
    pub fn client_factory_invariant_violations(&self) -> Vec<String> {
        let mut issues = Vec::new();
        let ids: Vec<u16> = self.entities.keys().copied().collect();
        let mut seen = std::collections::BTreeSet::new();
        for id in &ids {
            if !seen.insert(*id) {
                issues.push(format!("duplicate alife id {id}"));
            }
        }
        for id in &self.retired_clients {
            if !self.entities.contains_key(id) {
                issues.push(format!("retired_clients orphan {id}"));
            }
        }
        for (story, &id) in &self.story_id_index {
            if self.entities.get(&id).is_some_and(|e| e.story_id != *story) {
                issues.push(format!(
                    "story_id_index {story} points at entity {id} with different story"
                ));
            }
        }
        issues
    }
}

/// Static matrix for docs and tests (`parity/alife-saves-continuity/CSE_CLIENT_FACTORY.md`).
#[allow(dead_code)]
pub fn client_factory_matrix() -> &'static [CseFactoryMatrixRow] {
    &[
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeCreatureActor",
            client_game_class: "CActor",
            server_clsid: "S_ACTOR",
            create: FactoryLifecycleOp::Integrated,
            restore: FactoryLifecycleOp::Integrated,
            destroy: FactoryLifecycleOp::Integrated,
            status: CseClientFactorySupport::Integrated,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeHumanStalker",
            client_game_class: "CAI_Stalker",
            server_clsid: "AI_STL_S",
            create: FactoryLifecycleOp::Integrated,
            restore: FactoryLifecycleOp::Integrated,
            destroy: FactoryLifecycleOp::Integrated,
            status: CseClientFactorySupport::Integrated,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeMonsterBase",
            client_game_class: "CAI_*",
            server_clsid: "SM_*",
            create: FactoryLifecycleOp::Integrated,
            restore: FactoryLifecycleOp::Integrated,
            destroy: FactoryLifecycleOp::Integrated,
            status: CseClientFactorySupport::Integrated,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeTrader",
            client_game_class: "CAI_Trader",
            server_clsid: "AI_TRD_S",
            create: FactoryLifecycleOp::Partial,
            restore: FactoryLifecycleOp::Partial,
            destroy: FactoryLifecycleOp::Partial,
            status: CseClientFactorySupport::Partial,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeItemWeapon*",
            client_game_class: "CWeapon*",
            server_clsid: "WP_*",
            create: FactoryLifecycleOp::Integrated,
            restore: FactoryLifecycleOp::Integrated,
            destroy: FactoryLifecycleOp::Integrated,
            status: CseClientFactorySupport::Integrated,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeInventoryItem",
            client_game_class: "CInventoryItem",
            server_clsid: "II_* / AMMO",
            create: FactoryLifecycleOp::Integrated,
            restore: FactoryLifecycleOp::Integrated,
            destroy: FactoryLifecycleOp::Integrated,
            status: CseClientFactorySupport::Integrated,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeOnlineOfflineGroup",
            client_game_class: "(none)",
            server_clsid: "ON_OFF_S",
            create: FactoryLifecycleOp::Unsupported,
            restore: FactoryLifecycleOp::Partial,
            destroy: FactoryLifecycleOp::Unsupported,
            status: CseClientFactorySupport::Partial,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeSmartTerrain",
            client_game_class: "CSmartTerrain",
            server_clsid: "SMRTTRRN",
            create: FactoryLifecycleOp::Unsupported,
            restore: FactoryLifecycleOp::Partial,
            destroy: FactoryLifecycleOp::Unsupported,
            status: CseClientFactorySupport::Absent,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeDynamicObject",
            client_game_class: "varies",
            server_clsid: "O_PHYS_S, …",
            create: FactoryLifecycleOp::Unsupported,
            restore: FactoryLifecycleOp::Partial,
            destroy: FactoryLifecycleOp::Partial,
            status: CseClientFactorySupport::Partial,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeSchedulableObject",
            client_game_class: "(schedule only)",
            server_clsid: "(CSE only)",
            create: FactoryLifecycleOp::Unsupported,
            restore: FactoryLifecycleOp::Partial,
            destroy: FactoryLifecycleOp::Unsupported,
            status: CseClientFactorySupport::Partial,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeHelicopter",
            client_game_class: "CHelicopter",
            server_clsid: "C_HLCP_S",
            create: FactoryLifecycleOp::Unsupported,
            restore: FactoryLifecycleOp::Unsupported,
            destroy: FactoryLifecycleOp::Unsupported,
            status: CseClientFactorySupport::Absent,
        },
        CseFactoryMatrixRow {
            cse_type: "CSE_ALifeCar",
            client_game_class: "CCar",
            server_clsid: "E_CAR",
            create: FactoryLifecycleOp::Unsupported,
            restore: FactoryLifecycleOp::Unsupported,
            destroy: FactoryLifecycleOp::Unsupported,
            status: CseClientFactorySupport::Absent,
        },
    ]
}

pub(in crate::alife_manager) fn plan_factory_respawn(
    manager: &AlifeManager,
    entity: &LiveAlifeEntity,
    settings: Option<&OwnedLtxDocument>,
    spawned_actor: Option<u16>,
    factory_class_registered: impl Fn(&str) -> bool,
) -> FactoryRespawnPlan {
    if matches!(
        entity.role,
        EntityRole::OnlineOfflineGroup | EntityRole::LocalHostActor
    ) {
        return FactoryRespawnPlan::Skip(FactoryRespawnBlockReason::GroupOrActorPassthrough);
    }
    if !entity.online {
        return FactoryRespawnPlan::DestroyLevelObjectsOnly;
    }
    if manager
        .level_client(entity, spawned_actor, settings)
        .is_none()
    {
        return FactoryRespawnPlan::Skip(FactoryRespawnBlockReason::NoLevelClientRow);
    }
    let Some(class) = server_clsid_for_entity(settings, entity) else {
        return FactoryRespawnPlan::Skip(FactoryRespawnBlockReason::UnsupportedCseFamily);
    };
    if settings.is_some_and(|doc| doc.read_str(&entity.section, "class").is_none()) {
        return FactoryRespawnPlan::Skip(FactoryRespawnBlockReason::MissingLtxClass);
    }
    if !factory_class_registered(class) {
        return FactoryRespawnPlan::Skip(FactoryRespawnBlockReason::FactoryClassNotBootstrapped);
    }
    FactoryRespawnPlan::RecreateViaObjectFactory
}

/// Static audit rows for `parity/alife-saves-continuity/CSE_CLIENT_FACTORY.md`.
#[allow(dead_code)]
pub fn cse_client_factory_audit_rows() -> &'static [(&'static str, CseClientFactorySupport)] {
    &[
        (
            "CSE_ALifeCreatureActor",
            CseClientFactorySupport::Integrated,
        ),
        ("CSE_ALifeHumanStalker", CseClientFactorySupport::Integrated),
        ("CSE_ALifeMonsterBase", CseClientFactorySupport::Integrated),
        ("CSE_ALifeTrader", CseClientFactorySupport::Partial),
        ("CSE_ALifeItemWeapon*", CseClientFactorySupport::Integrated),
        (
            "CSE_ALifeInventoryItem",
            CseClientFactorySupport::Integrated,
        ),
        (
            "CSE_ALifeOnlineOfflineGroup",
            CseClientFactorySupport::Partial,
        ),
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
        assert_eq!(server_clsid_for_entity(Some(&blood), &bs), Some("SM_BLOOD"));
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

    #[test]
    fn factory_matrix_covers_documented_cse_families() {
        let rows = client_factory_matrix();
        assert!(rows.iter().any(|r| r.cse_type.contains("Stalker")));
        assert!(rows.iter().any(|r| r.server_clsid == "AI_STL_S"));
        assert!(
            rows.len() >= cse_client_factory_audit_rows().len(),
            "matrix must be at least as wide as legacy audit rows"
        );
    }

    #[test]
    fn plan_factory_respawn_diagnoses_unsupported_phys_object() {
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
            source_scop: None,
        };
        let mut mgr = AlifeManager::default();
        mgr.set_spatial_level("l01_escape", true);
        mgr.set_entity_level_origin(9, "l01_escape");
        assert!(matches!(
            plan_factory_respawn(&mgr, &entity, Some(&settings), None, |_| true),
            FactoryRespawnPlan::Skip(FactoryRespawnBlockReason::UnsupportedCseFamily)
        ));
    }

    #[test]
    fn client_factory_invariants_hold_for_default_manager() {
        assert!(
            AlifeManager::default()
                .client_factory_invariant_violations()
                .is_empty()
        );
    }

    #[test]
    fn queue_client_factory_respawn_is_idempotent_for_online_entity() {
        let mut mgr = AlifeManager::default();
        mgr.insert_entity(live_stalker(2, "sim_default_stalker"));
        mgr.queue_client_factory_respawn(2);
        mgr.queue_client_factory_respawn(2);
        assert_eq!(mgr.pending_client_factory_ids().count(), 1);
    }
}
