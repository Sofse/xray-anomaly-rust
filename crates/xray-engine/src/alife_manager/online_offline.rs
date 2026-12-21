//! Per-entity CALife distance switching (`CSE_ALifeDynamicObject::try_switch_*`).
//!
//! Squad members follow [`super::squads::AlifeManager::step_squads`]; this pass handles
//! standalone dynamics with `USE_SWITCHES` in spawn flags.
//!
//! Reference: `src/xrGame/alife_dynamic_object.cpp`, `alife_switch_manager_inline.h`.

use super::*;
use xray_formats::spawns::alife_object_flags;

impl AlifeManager {
    /// Host gameplay hook: CALife distance switches for standalone dynamics (chantier C).
    pub fn step_calife_online_offline(&mut self, _dt: f32) {
        self.update_standalone_online_offline_switches();
    }

    pub fn set_switch_distances(&mut self, switch_distance: f32, switch_factor: f32) {
        if switch_distance.is_finite()
            && switch_distance > 0.
            && switch_factor.is_finite()
            && (0.0..1.0).contains(&switch_factor)
        {
            self.squad_sim.configure(
                Some(&switch_distance.to_string()),
                Some(&switch_factor.to_string()),
            );
        }
    }

    pub fn online_distance(&self) -> f32 {
        self.squad_sim.switch_thresholds().0
    }

    pub fn offline_distance(&self) -> f32 {
        self.squad_sim.switch_thresholds().1
    }

    fn entity_alife_flags(&self, id: u16) -> u32 {
        self.entities
            .get(&id)
            .and_then(|e| e.source_scop.as_ref())
            .map(|s| s.alife().flags)
            .unwrap_or(0)
    }

    fn uses_switches(&self, id: u16) -> bool {
        (self.entity_alife_flags(id) & alife_object_flags::USE_SWITCHES) != 0
    }

    fn can_switch_online(&self, id: u16) -> bool {
        let flags = self.entity_alife_flags(id);
        (flags & alife_object_flags::USE_SWITCHES) != 0
            && (flags & alife_object_flags::SWITCH_ONLINE) != 0
    }

    fn can_switch_offline(&self, id: u16) -> bool {
        let flags = self.entity_alife_flags(id);
        (flags & alife_object_flags::USE_SWITCHES) != 0
            && (flags & alife_object_flags::SWITCH_OFFLINE) != 0
    }

    fn horizontal_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
        (a[0] - b[0]).hypot(a[2] - b[2])
    }

    pub(super) fn update_standalone_online_offline_switches(&mut self) {
        let Some(actor_pos) = self.host_actor().map(|a| a.position) else {
            return;
        };
        let (near, far) = self.squad_sim.switch_thresholds();
        if !near.is_finite() || !far.is_finite() {
            return;
        }
        let host = self.host_actor_id.unwrap_or(INVALID_OBJECT_ID);
        let candidates: Vec<u16> = self
            .entities
            .values()
            .filter(|e| {
                e.id != host
                    && !self.is_squad_member(e.id)
                    && !matches!(e.role, EntityRole::OnlineOfflineGroup)
                    && matches!(
                        e.role,
                        EntityRole::Stalker
                            | EntityRole::Mutant
                            | EntityRole::Trader
                            | EntityRole::DynamicObject
                    )
                    && self.uses_switches(e.id)
                    && (matches!(e.role, EntityRole::Trader | EntityRole::DynamicObject)
                        || self.entity_on_active_level(e))
            })
            .map(|e| e.id)
            .collect();

        for id in candidates {
            let Some(ent) = self.entities.get(&id) else {
                continue;
            };
            let distance = Self::horizontal_distance(actor_pos, ent.position);
            if ent.online {
                if self.can_switch_offline(id) && distance > far {
                    self.switch_standalone_offline(id);
                }
            } else if self.can_switch_online(id) && distance <= near {
                self.switch_standalone_online(id);
            } else if !self.can_switch_offline(id) && self.can_switch_online(id) && distance <= near
            {
                self.switch_standalone_online(id);
            }
        }
    }

    fn switch_standalone_online(&mut self, id: u16) {
        let Some((role, gvid)) = self
            .entities
            .get(&id)
            .map(|e| (e.role.clone(), e.game_vertex_id))
        else {
            return;
        };
        let Some(ent) = self.entities.get_mut(&id) else {
            return;
        };
        if ent.online {
            return;
        }
        ent.online = true;
        ent.dirty_net_sync = true;
        self.apply_dynamic_online_registries(id, gvid, true);
        if matches!(role, EntityRole::Stalker) {
            self.update_item_levels();
        }
    }

    fn switch_standalone_offline(&mut self, id: u16) {
        let Some(ent) = self.entities.get_mut(&id) else {
            return;
        };
        if !ent.online {
            return;
        }
        ent.online = false;
        ent.velocity = [0.0; 3];
        ent.dirty_net_sync = true;
        self.apply_dynamic_offline_registries(id);
    }

    /// After `CALifeSwitchManager::add_online` / client factory spawn (`Process_spawn`).
    ///
    /// Keeps the CSE in `entities` with stable id; marks `retired_clients` until
    /// [`super::level_objects::EngineRuntime::refresh_level_clients`] publishes a fresh client.
    pub(in crate::alife_manager) fn apply_dynamic_online_registries(
        &mut self,
        id: u16,
        game_vertex_id: u16,
        transitioning: bool,
    ) {
        self.scheduled_objects.remove(&id);
        let pending_respawn = self.retired_clients.contains(&id);
        // C++ `add_online(false)`: registry-only when already online with a live client.
        if !transitioning
            && self.entities.get(&id).is_some_and(|e| e.online)
            && !pending_respawn
        {
            if let Some((level_id, _)) = self.resolve_level_for_game_vertex(game_vertex_id) {
                self.graph_objects.entry(level_id).or_default().insert(id);
            }
            return;
        }
        self.queue_client_factory_respawn(id);
        if let Some((level_id, _)) = self.resolve_level_for_game_vertex(game_vertex_id) {
            self.graph_objects.entry(level_id).or_default().insert(id);
        }
    }

    /// Registry side of `CALifeSwitchManager::remove_online` for dynamics still in ALife.
    pub(in crate::alife_manager) fn apply_dynamic_offline_registries(&mut self, id: u16) {
        self.queue_client_factory_respawn(id);
        self.online_routes.retire(id);
        self.archive_combat_before_offline(id);
        for set in self.graph_objects.values_mut() {
            set.remove(&id);
        }
        // Squad members stay on the group schedule; only the controller enters ALife.
        if !self.is_squad_member(id) {
            self.scheduled_objects.insert(id);
        }
    }

    /// Whether a level client factory respawn is pending after an online switch.
    pub fn needs_client_factory_respawn(&self, id: u16) -> bool {
        self.retired_clients.contains(&id)
    }

    pub(in crate::alife_manager) fn finish_client_factory_respawn(&mut self, id: u16) {
        self.retired_clients.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_formats::scop::{ScopAlifeEntity, ScopAlifePayload};
    use xray_formats::spawns::{AlifeObjectState, INVALID_STORY_ID};

    fn switchable_entity(id: u16, pos: [f32; 3], online: bool) -> LiveAlifeEntity {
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

    #[test]
    fn calife_switch_distances_follow_formula() {
        let mut mgr = AlifeManager::default();
        mgr.set_switch_distances(100.0, 0.1);
        assert!((mgr.online_distance() - 90.0).abs() < 1e-4);
        assert!((mgr.offline_distance() - 110.0).abs() < 1e-4);
    }

    #[test]
    fn entity_switches_online_near_actor_and_offline_when_far() {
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
                position: [0.0, 0.0, 0.0],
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
        mgr.set_entity_level_origin(0, "l01_escape");
        mgr.insert_entity(switchable_entity(5, [50.0, 0.0, 0.0], false));
        mgr.set_entity_level_origin(5, "l01_escape");
        assert!(!mgr.entity(5).unwrap().online);
        mgr.update_standalone_online_offline_switches();
        assert!(mgr.entity(5).unwrap().online);
        assert!(
            mgr.needs_client_factory_respawn(5),
            "online switch must queue client factory respawn"
        );
        mgr.entities.get_mut(&5).unwrap().position = [200.0, 0.0, 0.0];
        mgr.update_standalone_online_offline_switches();
        assert!(!mgr.entity(5).unwrap().online);
        assert_eq!(mgr.entity(5).unwrap().velocity, [0.0; 3]);
        assert!(mgr.scheduled_objects().contains(&5));
    }

    #[test]
    fn apply_dynamic_online_registries_idempotent_without_pending_respawn() {
        let mut mgr = AlifeManager::default();
        mgr.set_spatial_level("l01_escape", true);
        mgr.insert_entity(switchable_entity(6, [0.0; 3], true));
        mgr.set_entity_level_origin(6, "l01_escape");
        mgr.finish_client_factory_respawn(6);
        assert!(!mgr.needs_client_factory_respawn(6));
        mgr.apply_dynamic_online_registries(6, 0, false);
        assert!(
            !mgr.needs_client_factory_respawn(6),
            "registry-only add_online must not re-queue factory when client is live"
        );
        mgr.apply_dynamic_online_registries(6, 0, false);
        assert!(!mgr.needs_client_factory_respawn(6));
    }
}
