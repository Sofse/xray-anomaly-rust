use super::client_factory;
use super::{AlifeManager, EntityRole, LiveAlifeEntity};
use crate::game_loop::EngineRuntime;
use xray_core::ltx_loader::OwnedLtxDocument;
use xray_script::{LevelLocation, ScriptError};

impl AlifeManager {
    pub(in crate::alife_manager) fn level_client(
        &self,
        entity: &LiveAlifeEntity,
        spawned_actor: Option<u16>,
        settings: Option<&OwnedLtxDocument>,
    ) -> Option<LevelLocation> {
        let actor = self.host_actor_id == Some(entity.id);
        let spawned = if actor {
            spawned_actor == Some(entity.id)
        } else {
            entity.online
        };
        if entity.id == u16::MAX || !spawned || self.active_level.is_none() {
            return None;
        }
        if entity.role == EntityRole::OnlineOfflineGroup {
            return None;
        }
        let item = self.server_items.get(&entity.id);
        let local = if let Some(item) = item.filter(|item| item.attached) {
            self.host_actor_id == Some(item.parent_id)
                || self
                    .entities
                    .get(&item.parent_id)
                    .is_some_and(|parent| parent.online && self.entity_on_active_level(parent))
        } else {
            self.entity_on_active_level(entity)
        };
        if !local {
            return None;
        }
        let factory =
            actor || item.is_some() || self.entity_expects_factory_client(settings, entity);
        Some(LevelLocation {
            id: entity.id,
            position: entity.position,
            vertex: entity.level_vertex_id,
            game: entity.game_vertex_id,
            actor: u8::from(actor),
            factory: u8::from(factory),
            replaced: u8::from(self.retired_clients.contains(&entity.id)),
        })
    }
}

impl EngineRuntime {
    pub(crate) fn clear_level_clients(&mut self) {
        if let Err(error) = self.scripts.sync_level_objects(&[]) {
            eprintln!("[level] clearing clients: {error}");
        }
    }

    /// Mirrors `CALifeSwitchManager::add_online` / `remove_online` Lua factory lifecycle.
    pub(crate) fn respawn_alife_factory_clients(&mut self) -> Result<(), ScriptError> {
        if !self.scripts.has_factory_class("ON_OFF_S") {
            return Ok(());
        }
        let settings = self.inventory.item_settings.as_deref();
        let spawned_actor = self.client_actor().filter(|a| a.spawned).map(|a| a.id);
        let Some(manager) = &mut self.alife else {
            return Ok(());
        };
        if manager.retired_clients.is_empty() {
            return Ok(());
        }
        let pending: Vec<u16> = manager.retired_clients.iter().copied().collect();
        let mut finished = Vec::new();
        for id in pending {
            let Some(entity) = manager.entity(id).cloned() else {
                finished.push(id);
                continue;
            };
            let plan = client_factory::plan_factory_respawn(
                manager,
                &entity,
                settings,
                spawned_actor,
                |class| self.scripts.has_factory_class(class),
            );
            match plan {
                client_factory::FactoryRespawnPlan::Skip(reason) => {
                    if matches!(
                        reason,
                        client_factory::FactoryRespawnBlockReason::GroupOrActorPassthrough
                            | client_factory::FactoryRespawnBlockReason::NoLevelClientRow
                    ) {
                        finished.push(id);
                        continue;
                    }
                    if matches!(
                        reason,
                        client_factory::FactoryRespawnBlockReason::UnsupportedCseFamily
                            | client_factory::FactoryRespawnBlockReason::FactoryClassNotBootstrapped
                    ) {
                        eprintln!("[level] client factory id {id}: skipped ({reason:?})");
                    }
                    continue;
                }
                client_factory::FactoryRespawnPlan::DestroyLevelObjectsOnly => {
                    let _ = self.scripts.destroy_client_object(id);
                    let _ = self.scripts.destroy_server_object(id);
                    finished.push(id);
                }
                client_factory::FactoryRespawnPlan::RecreateViaObjectFactory => {
                    let class = client_factory::server_clsid_for_entity(settings, &entity)
                        .expect("plan guarantees CLSID");
                    if self.scripts.has_client_object(id).unwrap_or(false) {
                        let _ = self.scripts.destroy_client_object(id);
                        let _ = self.scripts.destroy_server_object(id);
                    }
                    let cls = self
                        .scripts
                        .create_server_object(class, &entity.section, id)?;
                    self.scripts.sync_server_object(
                        id,
                        id,
                        entity.parent_id,
                        cls,
                        &entity.name,
                        entity.position,
                        entity.angle,
                    )?;
                    self.scripts.sync_server_location(
                        id,
                        entity.online,
                        entity.level_vertex_id,
                        entity.game_vertex_id,
                        entity.story_id,
                    )?;
                    self.scripts.create_client_object(class, id)?;
                    finished.push(id);
                }
            }
        }
        if let Some(manager) = &mut self.alife {
            for id in finished {
                manager.finish_client_factory_respawn(id);
            }
        }
        Ok(())
    }

    pub(crate) fn refresh_level_clients(&mut self) {
        if !self.scripts.has_factory_class("S_ACTOR") {
            return;
        }
        if let Err(error) = self.respawn_alife_factory_clients() {
            eprintln!("[level] client factory respawn: {error}");
        }
        let settings = self.inventory.item_settings.as_deref();
        let spawned_actor = self.client_actor().filter(|a| a.spawned).map(|a| a.id);
        let Some(manager) = &mut self.alife else {
            self.clear_level_clients();
            return;
        };
        let rows: Vec<_> = manager
            .entities
            .values()
            .filter_map(|entity| manager.level_client(entity, spawned_actor, settings))
            .collect();
        if let Err(error) = self.scripts.sync_level_objects(&rows) {
            eprintln!("[level] publishing clients: {error}");
            self.clear_level_clients();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_vfs::VirtualFileSystem;

    #[test]
    #[ignore = "installed Anomaly 1.5.2 all.spawn"]
    fn stock_actor_level_location() {
        let vfs =
            VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let mut sim = AlifeManager::load_new_game_spawn_context(&vfs, "all").unwrap();
        let mut scripts = xray_script::ScriptEngine::new_anomaly().unwrap();
        scripts.attach_vfs(std::sync::Arc::new(vfs));
        scripts.bootstrap_anomaly("-fsltx level").unwrap();
        let clsid = scripts.script_clsid_index("S_ACTOR").unwrap();
        let id = sim
            .instantiate_new_game_actor_from_archive(*b"S_ACTOR ", clsid)
            .unwrap();
        sim.finalize_new_game_registration();
        sim.set_spatial_level("fake_start", true);
        let mut client = crate::actor::ClientActor::construct(*b"S_ACTOR ", clsid);
        assert!(sim.level_client(&sim.entities[&id], None, None).is_none());
        client
            .net_spawn(sim.server_actor_mut().unwrap(), true, true, 1.6)
            .unwrap();
        scripts.create_client_object("S_ACTOR", client.id).unwrap();
        let row = sim
            .level_client(&sim.entities[&id], Some(client.id), None)
            .unwrap();
        assert_eq!(row.position, client.feet_position);
        assert_eq!(row.vertex, sim.server_actor().unwrap().level_vertex_id);
        assert_eq!(row.game, sim.server_actor().unwrap().game_vertex_id);
        assert!(scripts.sync_level_objects(&[row, row]).is_err());
        scripts.sync_level_objects(&[row]).unwrap();
        scripts.execute(b"saved=assert(level.object_by_id(0)); assert(saved:level_vertex_id()==315); assert(not level.object_by_id(12345))","@spawn").unwrap();
        sim.move_actor_graph_vertex(row.game, u32::MAX);
        let invalid = sim
            .level_client(&sim.entities[&id], Some(client.id), None)
            .unwrap();
        scripts.sync_level_objects(&[invalid]).unwrap();
        scripts.execute(b"assert(rawequal(saved,level.object_by_id(0))); assert(saved:level_vertex_id()==4294967295)","@no_node").unwrap();
        scripts.destroy_client_object(id).unwrap();
        scripts.create_client_object("S_ACTOR", client.id).unwrap();
        scripts.sync_level_objects(&[invalid]).unwrap();
        scripts.execute(b"assert(not rawequal(saved,level.object_by_id(0))); assert(not pcall(function() saved:level_vertex_id() end))", "@reused").unwrap();
        scripts.destroy_client_object(id).unwrap();
        scripts.execute(b"collectgarbage('collect'); assert(not level.object_by_id(0) and not pcall(function() saved:position() end))","@removed").unwrap();
    }

    #[test]
    #[ignore = "installed Anomaly 1.5.2 + system.ltx"]
    fn stock_stalker_online_switch_factory_respawn() {
        use xray_formats::vfs_bridge::load_ltx_tree_from_vfs;
        let root = std::env::var_os("XRAY_ANOMALY_ROOT").unwrap();
        let vfs = VirtualFileSystem::mount_game_root(root).unwrap();
        let settings = load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[]).unwrap();
        let mut scripts = xray_script::ScriptEngine::new_anomaly().unwrap();
        scripts.attach_vfs(std::sync::Arc::new(vfs));
        scripts.bootstrap_anomaly("-fsltx level").unwrap();

        let mut sim = AlifeManager::default();
        sim.set_spatial_level("l01_escape", true);
        sim.host_actor_id = Some(0);
        let section = "sim_default_stalker";
        assert_eq!(settings.read_str(section, "class"), Some("AI_STL_S"));
        sim.insert_entity(LiveAlifeEntity {
            id: 0,
            parent_id: u16::MAX,
            story_id: 0,
            name: "actor".into(),
            section: "actor".into(),
            role: EntityRole::LocalHostActor,
            kind: xray_formats::scop::ScopAlifeKind::Actor,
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
        });
        sim.set_entity_level_origin(0, "l01_escape");
        sim.insert_entity(LiveAlifeEntity {
            id: 42,
            parent_id: u16::MAX,
            story_id: 42,
            name: "npc_42".into(),
            section: section.into(),
            role: EntityRole::Stalker,
            kind: xray_formats::scop::ScopAlifeKind::Stalker,
            position: [10.0, 0.0, 0.0],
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
        sim.set_entity_level_origin(42, "l01_escape");
        sim.apply_dynamic_online_registries(42, 0, true);
        assert!(sim.needs_client_factory_respawn(42));

        let class = "AI_STL_S";
        assert!(scripts.has_factory_class(class));
        let _ = scripts.destroy_client_object(42);
        let _ = scripts.destroy_server_object(42);
        let cls = scripts
            .create_server_object(class, section, 42)
            .expect("se_stalker server");
        scripts
            .sync_server_object(42, 42, u16::MAX, cls, "npc_42", [10.0, 0.0, 0.0], [0.0; 3])
            .unwrap();
        scripts.sync_server_location(42, true, 0, 0, 42).unwrap();
        scripts.create_client_object(class, 42).unwrap();
        sim.finish_client_factory_respawn(42);
        assert!(!sim.needs_client_factory_respawn(42));
        assert!(scripts.has_client_object(42).unwrap());
        let row = sim
            .level_client(&sim.entities[&42], None, Some(&settings))
            .unwrap();
        assert_eq!(row.factory, 1);
        scripts.sync_level_objects(&[row]).unwrap();
    }
}
