mod planning;
mod population;
pub(super) use population::CordonPopulation;

use super::{EngineRuntime, NetworkSession, ScriptEngine, ScriptError, canonical_level_name};
use crate::alife_manager::{AlifeManager, LiveAlifeEntity};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::Arc,
};
use xray_core::ltx_loader::OwnedLtxDocument;
use xray_formats::ai_graph::LevelGraph;
use xray_script::{LevelTarget, ScriptSquadLocation, SquadHost};

#[derive(Debug, PartialEq)]
pub(super) struct ScriptSquadSnapshot {
    members: Vec<u16>,
    online: bool,
    position: [f32; 3],
    game_vertex: u16,
    level_vertex: u32,
}

impl ScriptSquadSnapshot {
    fn read(entity: &LiveAlifeEntity) -> Option<Self> {
        Some(Self {
            members: AlifeManager::squad_state(entity)?.member_ids.clone(),
            online: entity.online,
            position: entity.position,
            game_vertex: entity.game_vertex_id,
            level_vertex: entity.level_vertex_id,
        })
    }

    fn matches(&self, entity: &LiveAlifeEntity) -> bool {
        AlifeManager::squad_state(entity).is_some_and(|squad| {
            self.members == squad.member_ids
                && self.online == entity.online
                && self.position == entity.position
                && self.game_vertex == entity.game_vertex_id
                && self.level_vertex == entity.level_vertex_id
        })
    }
}

fn squad_error(message: impl Into<String>) -> ScriptError {
    ScriptError {
        source: "CALifeSimulator::spawn_item".into(),
        message: message.into(),
    }
}

struct RuntimeSquadHost {
    manager: AlifeManager,
    script_squads: BTreeMap<u16, ScriptSquadSnapshot>,
    settings: Arc<OwnedLtxDocument>,
    level: String,
    graph: LevelGraph,
    now_ms: u32,
    pending: BTreeSet<u16>,
}

impl SquadHost for RuntimeSquadHost {
    fn vertex_id(&self, point: [f32; 3]) -> Option<u32> {
        if !point.into_iter().all(f32::is_finite) {
            return None;
        }
        self.graph.find_vertex_by_position(point)
    }

    fn vertex_position(&self, node: u32) -> Option<[f32; 3]> {
        self.graph.vertex_position(node)
    }

    fn accessible(&self, id: u16, target: LevelTarget) -> bool {
        self.manager.script_accessible(id, &self.graph, target)
    }

    fn accessible_nearest(&self, id: u16, point: [f32; 3]) -> Option<(u32, [f32; 3])> {
        self.manager.script_accessible_nearest(id, &self.graph, point)
    }

    fn set_level_destination(&mut self, id: u16, node: u32) {
        let Some(npc) = self.manager.entity(id) else { return };
        let Some(speeds) = self.settings.read_str(&npc.section, "movement_speeds") else {
            return;
        };
        let speed = self.settings.read_f32(speeds, "free_stand_walk_forward", 0.);
        self.manager.set_script_destination(id, &self.graph, node, speed);
    }

    fn create_squad(
        &mut self,
        section: &str,
        position: [f32; 3],
        level_vertex: u32,
        game_vertex: u16,
    ) -> Result<u16, String> {
        if self.settings.read_str(section, "class") != Some("ON_OFF_S") {
            return Err(format!("no scripted squad factory for {section}"));
        }
        if !position.into_iter().all(f32::is_finite)
            || level_vertex as usize >= self.graph.vertices.len()
            || !self
                .manager
                .resolve_level_for_game_vertex(game_vertex)
                .is_some_and(|(_, level)| canonical_level_name(&level) == self.level)
        {
            return Err("invalid host squad spawn location".into());
        }

        let id = self
            .manager
            .register_scripted_squad(section, position, level_vertex, game_vertex)
            .map_err(|error| format!("{error:?}"))?;
        let entity = self.manager.entity(id).expect("squad just registered");
        self.script_squads
            .insert(id, ScriptSquadSnapshot::read(entity).expect("typed squad"));
        self.pending.insert(id);
        Ok(id)
    }

    fn finish_squad(&mut self, id: u16, registered: bool) {
        if self.pending.remove(&id) && !registered {
            self.script_squads.remove(&id);
            let _ = self
                .manager
                .remove_constructed_server_entity(id, self.now_ms);
        }
    }

    fn change_squad_member(
        &mut self,
        group: u16,
        member: u16,
        register: bool,
    ) -> Result<ScriptSquadLocation, String> {
        if !self.script_squads.contains_key(&group) {
            return Err("group is not registered with Lua".into());
        }
        if register {
            self.manager.register_online_squad_member(group, member)
        } else {
            self.manager.unregister_online_squad_member(group, member)
        }
        .map_err(|error| format!("{error:?}"))?;
        let entity = self
            .manager
            .entity(group)
            .expect("membership requires the group");
        let snapshot = ScriptSquadSnapshot::read(entity).expect("membership requires typed squad");
        let location = ScriptSquadLocation {
            position: snapshot.position,
            level_vertex: snapshot.level_vertex,
            game_vertex: snapshot.game_vertex,
            online: u8::from(snapshot.online),
        };
        // Preserve the previous membership until the next registry refresh so
        // detached members can release their pending smart terrain registration.
        Ok(location)
    }
}

impl EngineRuntime {
    pub(super) fn with_world_squads<T>(
        &mut self,
        operation: impl FnOnce(&mut ScriptEngine) -> T,
    ) -> T {
        if self
            .network
            .as_ref()
            .is_some_and(|session| !NetworkSession::is_host(session))
            || !self.scripts.has_factory_class("ON_OFF_S")
        {
            return operation(&mut self.scripts);
        }
        let Some(world) = &mut self.world else {
            return operation(&mut self.scripts);
        };
        let (Some(_), Some(settings)) = (
            world.level_ai.as_ref(),
            self.inventory.item_settings.clone(),
        ) else {
            return operation(&mut self.scripts);
        };
        let Some(manager) = self.alife.take() else {
            return operation(&mut self.scripts);
        };
        let bridge = Rc::new(RefCell::new(RuntimeSquadHost {
            manager,
            script_squads: std::mem::take(&mut self.script_squads),
            settings,
            level: canonical_level_name(&world.level_dir),
            // Move the graph into the synchronous callback alongside ALife.
            // No level data is cloned or borrowed across Lua calls.
            graph: world.level_ai.take().expect("checked above"),
            now_ms: (self.elapsed_sec * 1000.) as u32,
            pending: BTreeSet::new(),
        }));
        let result = self.scripts.with_squad_host(bridge.clone(), operation);
        let mut bridge = Rc::try_unwrap(bridge)
            .ok()
            .expect("squad host removed after script call")
            .into_inner();
        while let Some(&id) = bridge.pending.first() {
            bridge.finish_squad(id, false);
        }
        world.level_ai = Some(bridge.graph);
        self.alife = Some(bridge.manager);
        self.script_squads = bridge.script_squads;
        self.refresh_script_squads();
        match result {
            Ok(value) => value,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    /// Construct a scripted squad through the same host path as Lua's alife():create.
    pub fn spawn_scripted_squad(
        &mut self,
        section: &str,
        position: [f32; 3],
        level_vertex: u32,
        game_vertex: u16,
    ) -> Result<u16, ScriptError> {
        self.with_world_squads(|scripts| {
            scripts.spawn_world_squad(section, position, level_vertex, game_vertex)
        })
    }

    pub fn remove_scripted_squad(&mut self, id: u16) -> Result<(), ScriptError> {
        if !self.script_squads.contains_key(&id) {
            return Err(squad_error(format!(
                "squad {id} is not registered with Lua"
            )));
        }
        self.scripts.execute(format!("local p=debug.getregistry()['xray.alife.planning']; if p then local g=alife():object({id}); p.release(g); for m in g:squad_members() do if m.object then m.object.group_id=65535 end end end").as_bytes(),"@xray/leave.lua")?;
        self.script_squads.remove(&id);
        let unregistered = self.scripts.unregister_server_squad(id);
        let released = self.scripts.destroy_server_object(id);
        let removed = self.alife.as_mut().and_then(|manager| {
            AlifeManager::squad_state(manager.entity(id)?)?;
            Some(manager.remove_constructed_server_entity(id, (self.elapsed_sec * 1000.) as u32))
        });
        unregistered?;
        released?;
        if let Some(Err(error)) = removed {
            return Err(squad_error(format!("{error:?}")));
        }
        Ok(())
    }

    fn publish_script_squad(&mut self, id: u16, script_clsid: i32) -> Result<(), ScriptError> {
        let entity = self
            .alife
            .as_ref()
            .and_then(|manager| manager.entity(id))
            .ok_or_else(|| squad_error(format!("squad {id} is absent from ALife")))?;
        let state =
            AlifeManager::squad_state(entity).ok_or_else(|| squad_error("invalid squad state"))?;
        self.scripts.sync_server_object(
            id,
            entity.id,
            entity.parent_id,
            script_clsid,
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
        if let Some(old) = self.script_squads.get(&id) {
            for member in old.members.iter().filter(|m| !state.member_ids.contains(m)) {
                let last = state.member_ids.is_empty();
                self.scripts.execute(format!("local p=debug.getregistry()['xray.alife.planning']; if p then p.detach({id},{member},{last}) end").as_bytes(),"@xray/detach.lua")?;
                if !self.alife.as_ref().unwrap().entities.contains_key(member) {
                    self.scripts.destroy_server_object(*member)?;
                }
            }
        }
        self.scripts.sync_server_squad(id, state)?;
        self.script_squads.insert(
            id,
            ScriptSquadSnapshot::read(entity).expect("checked above"),
        );
        Ok(())
    }

    pub(super) fn retire_script_squads(&mut self) {
        self.cordon_population = None;
        let ids: Vec<_> = self.script_squads.keys().copied().collect();
        for id in ids {
            if let Err(error) = self.remove_scripted_squad(id) {
                eprintln!("[session] {error}");
            }
        }
        if let Err(error) = self.scripts.execute(
            b"local p=debug.getregistry()['xray.alife.planning']; if p then p.close() end",
            "@xray/close_planning.lua",
        ) {
            eprintln!("[session] {error}");
        }
    }

    pub(super) fn refresh_script_squads(&mut self) {
        self.refresh_level_clients();
        if self.script_squads.is_empty() {
            return;
        }
        let Some(script_clsid) = self.scripts.script_clsid_index("ON_OFF_S") else {
            return;
        };
        let changed: Vec<_> = self
            .script_squads
            .iter()
            .filter_map(|(&id, previous)| {
                let next = self
                    .alife
                    .as_ref()
                    .and_then(|manager| manager.entity(id))
                    .filter(|entity| AlifeManager::squad_state(entity).is_some());
                (!next.is_some_and(|entity| previous.matches(entity)))
                    .then_some((id, next.is_some()))
            })
            .collect();
        for (id, exists) in changed {
            let result = if exists {
                self.publish_script_squad(id, script_clsid)
            } else {
                self.remove_scripted_squad(id)
            };
            if let Err(error) = result {
                eprintln!("[squad] {error}");
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../test_support/stock_overlay.rs"]
mod stock_overlay;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        EngineConfig,
        world_loader::{LevelLoadConfig, WorldLoader},
    };
    use std::sync::Arc;
    use xray_formats::{spawns::INVALID_OBJECT_ID, vfs_bridge::load_ltx_tree_from_vfs};

    #[test]
    #[ignore = "requires XRAY_ANOMALY_ROOT with original Anomaly 1.5.2 archives"]
    fn stock_factory_squad_is_registered_in_alife_and_released_in_lua() {
        let root = std::env::var_os("XRAY_ANOMALY_ROOT").unwrap();
        let (_overlay, vfs) = stock_overlay::StockOverlay::mount(root).unwrap();
        let vfs = Arc::new(vfs);
        let mut config = EngineConfig::default();
        config.window.visible = false;
        let mut runtime = EngineRuntime::new(config, false).unwrap();
        runtime.scripts.attach_vfs(vfs.clone());
        runtime.scripts.bootstrap_anomaly("-fsltx stock").unwrap();
        runtime.scripts.set_alife_active(true);
        runtime.inventory.item_settings = Some(Arc::new(
            load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[]).unwrap(),
        ));
        let level = LevelLoadConfig {
            resolve_visual_meshes: false,
            resolve_textures: false,
            load_weather: false,
            ..LevelLoadConfig::default()
        };
        runtime.world = Some(WorldLoader::load_from_vfs(&vfs, &level).unwrap());
        let mut manager = AlifeManager::load_new_game_spawn_context(&vfs, "all").unwrap();
        manager.set_spatial_level(&level.level_dir, true);
        let game_vertex = 454;
        let vertex = &manager.game_graph().unwrap().vertices[usize::from(game_vertex)];
        let level_vertex = vertex.level_vertex_id;
        let position = runtime
            .world
            .as_ref()
            .unwrap()
            .level_ai
            .as_ref()
            .unwrap()
            .vertex_position(level_vertex)
            .unwrap();
        runtime.alife = Some(manager);

        let section = "monolith_sim_squad_novice";
        assert!(
            runtime
                .spawn_scripted_squad(section, position, u32::MAX, game_vertex)
                .is_err()
        );
        assert!(runtime.alife.as_ref().unwrap().entities.is_empty());
        runtime
            .execute_script(
                br#"
            local class = sim_squad_scripted.sim_squad_scripted
            saved_on_spawn = class.on_spawn
            class.on_spawn = function() error('test squad spawn hook failure') end
        "#,
                "@force_squad_spawn_failure.script",
            )
            .unwrap();
        let error = runtime
            .spawn_scripted_squad(section, position, level_vertex, game_vertex)
            .unwrap_err();
        assert!(error.message.contains("test squad spawn hook failure"));
        assert!(runtime.alife.as_ref().unwrap().entities.is_empty());
        assert!(runtime.script_squads.is_empty());
        assert!(!runtime.scripts.has_server_object(1).unwrap());
        assert!(
            !runtime
                .scripts
                .has_server_object(INVALID_OBJECT_ID)
                .unwrap()
        );
        assert!(
            !runtime
                .alife
                .as_ref()
                .unwrap()
                .new_game_server_ids()
                .unwrap()
                .is_reserved(1)
        );
        runtime
            .execute_script(
                br#"
            assert(sim_board.get_sim_board().squads[1] == nil)
            sim_squad_scripted.sim_squad_scripted.on_spawn = saved_on_spawn
            saved_on_spawn = nil
        "#,
                "@restore_stock_squad_lifecycle.script",
            )
            .unwrap();

        let [x, y, z] = position;
        runtime.execute_script(format!(
            r#"local position = vector():set({x}, {y}, {z})
               assert(alife():create('wpn_pm', position, {level_vertex}, {game_vertex}) == nil)
               assert(alife():create('{section}', position, {level_vertex}, {game_vertex}, 0) == nil)
               local group = assert(alife_create('{section}', position, {level_vertex}, {game_vertex}))
               assert(group == alife():object(group.id))
               assert(sim_board.get_sim_board().squads[group.id])"#
        ).as_bytes(), "@create_stock_squad_from_lua.script").unwrap();
        assert_eq!(runtime.script_squads.len(), 1);
        let id = *runtime.script_squads.keys().next().unwrap();
        let entity = runtime.alife.as_ref().unwrap().entity(id).unwrap();
        assert_eq!(entity.name, format!("{section}{id:04}"));
        let packet = entity.to_scop_entity().unwrap();
        assert_eq!(packet.spawn.id, id);
        assert!(
            AlifeManager::squad_state(entity)
                .unwrap()
                .member_ids
                .is_empty()
        );
        runtime.execute_script(format!(
            "local group = assert(alife_object({id})); assert(group.player_id == 'monolith');              assert(group.m_level_vertex_id == {level_vertex} and group.m_game_vertex_id == {game_vertex});              assert(sim_board.get_sim_board().squads[{id}])"
        ).as_bytes(), "@inspect_registered_stock_squad.script").unwrap();

        // Exercise the state bridge with a controlled live member.
        let manager = runtime.alife.as_mut().unwrap();
        let member = manager
            .register_constructed_server_entity(LiveAlifeEntity {
                id: INVALID_OBJECT_ID,
                parent_id: INVALID_OBJECT_ID,
                story_id: u32::MAX,
                name: "test_stalker".into(),
                section: "stalker".into(),
                role: crate::alife_manager::EntityRole::Stalker,
                kind: xray_formats::scop::ScopAlifeKind::Stalker,
                position,
                angle: [0.; 3],
                velocity: [0.; 3],
                health: 1.,
                online: true,
                game_vertex_id: game_vertex,
                level_vertex_id: level_vertex,
                anim_state: 0,
                weapon_state: 0,
                visual_name: None,
                dirty_net_sync: false,
                source_scop: None,
            })
            .unwrap();
        runtime
            .execute_script(
                format!(
                    r#"local group = assert(alife_object({id}))
               assert(not pcall(function() group:register_member(65535) end))
               group:register_member({member})
               assert(group:npc_count() == 1 and group:commander_id() == {member} and group.online)
               assert(not pcall(function() group:register_member({member}) end))
               group:unregister_member({member})
               assert(group:npc_count() == 0 and not group:used_ai_locations())
               group:register_member({member})"#
                )
                .as_bytes(),
                "@inspect_script_squad_member.script",
            )
            .unwrap();
        let group = runtime.alife.as_ref().unwrap().entity(id).unwrap();
        assert!(group.online);
        assert_eq!(
            AlifeManager::squad_state(group).unwrap().member_ids,
            [member]
        );
        let manager = runtime.alife.as_mut().unwrap();
        manager.entities.get_mut(&member).unwrap().health = 0.;
        manager.notify_combat_death(member);
        runtime.execute_script(format!(
            "local group = assert(alife_object({id})); assert(group:npc_count() == 0);              assert(group:commander_id() == 65535 and not group:used_ai_locations())"
        ).as_bytes(), "@inspect_script_squad_member_after_death.script").unwrap();

        runtime.remove_scripted_squad(id).unwrap();
        let manager = runtime.alife.as_ref().unwrap();
        assert!(manager.entity(id).is_none());
        assert!(!manager.new_game_server_ids().unwrap().is_reserved(id));
        runtime.execute_script(format!(
            "assert(alife_object({id}) == nil and sim_board.get_sim_board().squads[{id}] == nil)"
        ).as_bytes(), "@inspect_removed_stock_squad.script").unwrap();

        let id = runtime
            .spawn_scripted_squad(section, position, level_vertex, game_vertex)
            .unwrap();
        runtime.destroy_session_entities();
        assert!(runtime.script_squads.is_empty());
        assert!(runtime.alife.as_ref().unwrap().entity(id).is_none());
        assert!(!runtime.scripts.has_server_object(id).unwrap());
    }
}
