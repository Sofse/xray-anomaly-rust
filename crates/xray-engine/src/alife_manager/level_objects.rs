use super::{AlifeManager, EntityRole, LiveAlifeEntity};
use crate::game_loop::EngineRuntime;
use xray_script::LevelLocation;

impl AlifeManager {
    fn level_client(
        &self,
        entity: &LiveAlifeEntity,
        spawned_actor: Option<u16>,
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
        // A simulation group has a CSE but no CGameObject in Level().Objects.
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
        Some(LevelLocation {
            id: entity.id,
            position: entity.position,
            vertex: entity.level_vertex_id,
            game: entity.game_vertex_id,
            actor: u8::from(actor),
            factory: u8::from(actor || item.is_some()),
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

    pub(crate) fn refresh_level_clients(&mut self) {
        if !self.scripts.has_factory_class("S_ACTOR") {
            return;
        }
        let spawned_actor = self.client_actor().filter(|a| a.spawned).map(|a| a.id);
        let Some(manager) = &mut self.alife else {
            self.clear_level_clients();
            return;
        };
        let rows: Vec<_> = manager
            .entities
            .values()
            .filter_map(|entity| manager.level_client(entity, spawned_actor))
            .collect();
        match self.scripts.sync_level_objects(&rows) {
            Ok(()) => manager.retired_clients.clear(),
            Err(error) => {
                eprintln!("[level] publishing clients: {error}");
                self.clear_level_clients();
            }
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
        assert!(sim.level_client(&sim.entities[&id], None).is_none());
        client
            .net_spawn(sim.server_actor_mut().unwrap(), true, true, 1.6)
            .unwrap();
        scripts.create_client_object("S_ACTOR", client.id).unwrap();
        let row = sim
            .level_client(&sim.entities[&id], Some(client.id))
            .unwrap();
        assert_eq!(row.position, client.feet_position);
        assert_eq!(row.vertex, sim.server_actor().unwrap().level_vertex_id);
        assert_eq!(row.game, sim.server_actor().unwrap().game_vertex_id);
        assert!(scripts.sync_level_objects(&[row, row]).is_err());
        scripts.sync_level_objects(&[row]).unwrap();
        scripts.execute(b"saved=assert(level.object_by_id(0)); assert(saved:level_vertex_id()==315); assert(not level.object_by_id(12345))","@spawn").unwrap();
        sim.move_actor_graph_vertex(row.game, u32::MAX);
        let invalid = sim
            .level_client(&sim.entities[&id], Some(client.id))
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
}
