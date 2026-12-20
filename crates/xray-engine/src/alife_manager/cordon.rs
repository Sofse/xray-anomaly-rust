//! Bind Cordon smart zones from the compiled spawn, preserving their server
//! identities when reattaching a save. Capacity is a squad count, not NPCs.
use super::*;
use crate::server_ids::ServerIds;
use xray_core::{LtxDocument, ltx_loader::OwnedLtxDocument};
use xray_formats::spawns::{
    AlifeCreatureAbstractState, AlifeDynamicVisualState, AlifeHumanAbstractState,
    AlifeHumanStalkerState, AlifeMonsterAbstractState, AlifeMonsterBaseState,
    AlifeTraderAbstractState, ServerPhSkeletonState, ServerVisualState,
};
use xray_formats::vfs_bridge::load_ltx_tree_from_vfs;

#[derive(Clone, Debug, PartialEq)]
pub struct CordonSmart {
    pub id: u16,
    pub name: String,
    pub position: [f32; 3],
    pub game_vertex_id: u16,
    pub level_vertex_id: u32,
    /// Relative to $game_config$, as in the spawn's [smart_terrain] section.
    pub cfg: String,
    pub max_population: u32,
    pub squad_id: u16,
}

impl AlifeManager {
    pub fn register_cordon_smarts(
        &mut self,
        vfs: &VirtualFileSystem,
    ) -> Result<Vec<CordonSmart>, String> {
        let restored;
        let archive = match self.new_game_spawns() {
            Some(archive) => archive,
            None => {
                restored = xray_formats::load_all_spawn_from_vfs(vfs, &self.spawn_name)
                    .map_err(|e| format!("load saved spawn: {e:?}"))?;
                if self.spawn_guid != restored.header.guid {
                    return Err("saved spawn GUID does not match installation".into());
                }
                &restored
            }
        };
        let graph = &archive.game_graph;
        let level = graph
            .header
            .levels
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case("l01_escape"))
            .ok_or("Cordon missing from game.graph")?;
        let mut ids = self
            .new_game_server_ids
            .clone()
            .unwrap_or_else(ServerIds::new);
        for id in std::iter::once(0).chain(self.entities.keys().copied()) {
            if !ids.is_reserved(id) {
                ids.reserve(id)
                    .map_err(|e| format!("reserve {id}: {e:?}"))?;
            }
        }
        let mut smarts = Vec::new();
        let mut pending = Vec::new();
        let mut stories = BTreeSet::new();
        for vertex in archive
            .spawns
            .iter()
            .filter(|s| matches!(s.spawn.section.as_str(), "smart_terrain" | "smart_cover"))
        {
            let mut spawn = vertex.spawn.clone();
            spawn.id = INVALID_OBJECT_ID;
            spawn.spawn_id = vertex.spawn_id;
            let record = xray_formats::savegames::SaveObjectRecord {
                spawn,
                update_msg_id: M_UPDATE,
                update_payload: vertex.update_packet.get(2..).unwrap_or_default().into(),
            };
            let mut source = ScopAlifeEntity::from_save_object(&record)
                .map_err(|e| format!("smart {}: {e:?}", vertex.spawn_id))?;
            let game_vertex_id = source.game_vertex_id();
            if !graph
                .vertices
                .get(game_vertex_id as usize)
                .is_some_and(|v| v.level_id == level.id)
            {
                continue;
            }
            let name = source.name().to_owned();
            if matches!(source.payload, ScopAlifePayload::SmartCover(_)) {
                if let Some(old) = self.entities.values().find(|e| e.name == name) {
                    if old.role != EntityRole::SmartCover
                        || old.game_vertex_id != game_vertex_id
                        || old.level_vertex_id != source.level_vertex_id()
                    {
                        return Err(format!("invalid saved smart cover {name}"));
                    }
                } else {
                    source.spawn.id = ids
                        .allocate()
                        .map_err(|e| format!("allocate {name}: {e:?}"))?;
                    pending.push(LiveAlifeEntity::from_scop_entity(&source));
                }
                continue;
            }
            let cfg = LtxDocument::parse(&source.alife().custom_data)
                .read_str("smart_terrain", "cfg")
                .ok_or_else(|| format!("{name}: missing cfg"))?
                .to_owned();
            let path = format!("configs/{}", cfg.replace('\\', "/"));
            let ini =
                load_ltx_tree_from_vfs(vfs, &path, &[]).map_err(|e| format!("{path}: {e:?}"))?;
            // Stock Escape uses constant values. Never silently treat a Lua
            // conditional expression in a modified terrain as unlimited.
            let max_population = ini
                .read_str("smart_terrain", "max_population")
                .unwrap_or("0")
                .parse::<u16>()
                .map_err(|_| format!("{name}: nonconstant capacity"))?;
            let squad_id = ini
                .read_str("smart_terrain", "squad_id")
                .unwrap_or("0")
                .parse::<u16>()
                .map_err(|_| format!("{name}: invalid squad_id"))?;
            let ScopAlifePayload::SmartTerrain(state) = &mut source.payload else {
                return Err(format!("invalid smart zone {name}"));
            };
            state.max_population = max_population;
            state.squad_id = squad_id;
            let level_vertex_id = source.level_vertex_id();
            let position = source.position();
            let id = if let Some(old) = self.entities.values().find(|e| e.name == name) {
                if old.role != EntityRole::SmartTerrain
                    || old.game_vertex_id != game_vertex_id
                    || old.level_vertex_id != level_vertex_id
                    || old.position != position
                {
                    return Err(format!("{name}: inconsistent saved terrain"));
                }
                old.id
            } else {
                let story = source.story_id();
                if story != INVALID_STORY_ID
                    && (self.story_id_index.contains_key(&story) || !stories.insert(story))
                {
                    return Err(format!("{name}: duplicate story {story}"));
                }
                let id = ids
                    .allocate()
                    .map_err(|e| format!("allocate {name}: {e:?}"))?;
                source.spawn.id = id;
                pending.push(LiveAlifeEntity::from_scop_entity(&source));
                id
            };
            smarts.push(CordonSmart {
                id,
                name,
                position,
                game_vertex_id,
                level_vertex_id,
                cfg,
                max_population: max_population.into(),
                squad_id,
            });
        }
        if smarts.is_empty() {
            return Err("no Cordon smart terrains".into());
        }
        let level_id = level.id;
        let paths = archive
            .patrol_paths
            .iter()
            .filter(|path| {
                !path.points.is_empty()
                    && path.points.iter().all(|pt| {
                        pt.has_level_vertex()
                            && graph
                                .vertices
                                .get(pt.game_vertex_id as usize)
                                .is_some_and(|vertex| vertex.level_id == level_id)
                    })
            })
            .map(|path| (path.name.clone(), path.clone()))
            .collect();
        let missing_graph = self.game_graph.is_none().then(|| graph.clone());
        self.patrol_paths = std::sync::Arc::new(paths);
        if let Some(graph) = missing_graph {
            self.attach_game_graph(graph);
        }
        self.new_game_server_ids = Some(ids);
        for entity in pending {
            self.graph_objects
                .entry(level_id)
                .or_default()
                .insert(entity.id);
            self.insert_entity(entity);
        }
        self.graph_objects
            .entry(level_id)
            .or_default()
            .extend(smarts.iter().map(|s| s.id));
        Ok(smarts)
    }

    /// Construct the server-side AI_STL_S profile selected by the simulation
    /// at a registered terrain. Character-specific equipment is resolved separately.
    pub fn register_cordon_stalker(
        &mut self,
        settings: &OwnedLtxDocument,
        section: &str,
        origin: &CordonSmart,
    ) -> Result<u16, String> {
        if settings.read_str(section, "class") != Some("AI_STL_S")
            || classify_alife_section(INVALID_OBJECT_ID, section) != ScopAlifeKind::Stalker
        {
            return Err(format!("unsupported stalker section {section}"));
        }
        self.register_cordon_member(settings, section, origin)
    }

    /// Build the native creature payload for a member selected by the stock squad.
    /// The class and section must agree with the decoder used on native save reload.
    pub fn register_cordon_member(
        &mut self,
        settings: &OwnedLtxDocument,
        section: &str,
        origin: &CordonSmart,
    ) -> Result<u16, String> {
        let kind = classify_alife_section(INVALID_OBJECT_ID, section);
        match (kind, settings.read_str(section, "class")) {
            (ScopAlifeKind::Stalker, Some("AI_STL_S")) => (),
            // class_registrator.script maps these to se_monster.se_monster.
            (
                ScopAlifeKind::Mutant,
                Some(
                    "SM_BLOOD" | "SM_BOARW" | "SM_DOG_S" | "SM_FLESH" | "SM_P_DOG" | "SM_BURER"
                    | "SM_CAT_S" | "SM_CHIMS" | "SM_CONTR" | "SM_IZLOM" | "SM_POLTR" | "SM_GIANT"
                    | "SM_ZOMBI" | "SM_SNORK" | "SM_TUSHK" | "SM_RAT" | "SM_DOG_P" | "SM_DOG_F",
                ),
            ) => (),
            _ => return Err(format!("unsupported squad member {section}")),
        }
        let smart = self
            .entities
            .get(&origin.id)
            .filter(|e| e.role == EntityRole::SmartTerrain && e.name == origin.name)
            .ok_or("unknown spawn terrain")?;
        let visual = settings
            .read_str(section, "visual")
            .ok_or("missing creature visual")?;
        let alife = AlifeObjectState {
            game_vertex_id: smart.game_vertex_id,
            level_vertex_id: smart.level_vertex_id,
            distance: 0.,
            direct_control: true,
            flags: !alife_object_flags::OFFLINE_NO_MOVE,
            custom_data: String::new(),
            story_id: INVALID_STORY_ID,
            spawn_story_id: INVALID_STORY_ID,
            subclass_payload: vec![],
        };
        let creature = AlifeCreatureAbstractState {
            base: AlifeDynamicVisualState {
                alife,
                visual: ServerVisualState {
                    visual_name: visual.trim_end_matches(".ogf").into(),
                    flags: 0,
                },
                trailing: vec![],
            },
            team: 0,
            squad: 0,
            group: 0,
            health: 1.,
            dynamic_out_restrictions: vec![],
            dynamic_in_restrictions: vec![],
            killer_id: INVALID_OBJECT_ID,
            game_death_time: 0,
            trailing: vec![],
        };
        let monster = AlifeMonsterAbstractState {
            creature,
            out_space_restrictors: String::new(),
            in_space_restrictors: String::new(),
            smart_terrain_id: INVALID_OBJECT_ID,
            task_reached: false,
            trailing: vec![],
        };
        let mut chosen = None;
        let payload = if kind == ScopAlifeKind::Mutant {
            // CSE_ALifeMonsterBase::STATE_Write appends the physics skeleton and
            // the special object ID after CSE_ALifeMonsterAbstract.
            ScopAlifePayload::Mutant(AlifeMonsterBaseState {
                monster,
                skeleton: ServerPhSkeletonState::default(),
                spec_object_id: INVALID_OBJECT_ID,
                trailing: vec![],
            })
        } else {
            let profile = settings
                .read_str(section, "character_profile")
                .ok_or("missing stalker profile")?;
            let mut trader = AlifeTraderAbstractState {
                money: settings.read_i32(section, "money", 0).max(0) as u32,
                specific_character: String::new(),
                trader_flags: 0,
                character_profile: profile.into(),
                community_index: -1,
                rank: -i32::MAX,
                reputation: -i32::MAX,
                character_name: String::new(),
                deadbody_can_take: true,
                deadbody_closed: false,
            };
            let mut monster = monster;
            if let Some(catalog) = &self.character_catalog {
                let used = &self.graph_and_quests.registries.specific_characters;
                // xrCore/_random.h CRandom::randI, separate from the Lua board RNG.
                let seed = &mut self.character_seed;
                let mut draw = |max: u32| {
                    *seed = seed.wrapping_mul(214013).wrapping_add(2531011);
                    ((*seed >> 16) & 0x7fff) % max
                };
                let variant = catalog.select(profile, used, &mut draw)?;
                trader.character_name = variant.resolve_name(settings, &mut draw)?;
                trader.specific_character.clone_from(&variant.id);
                trader.community_index = variant.community;
                trader.rank = variant.rank;
                trader.reputation = variant.reputation;
                if variant.money != 0 {
                    trader.money = variant.money;
                }
                monster.creature.team = variant.team;
                if !variant.visual.is_empty() {
                    monster.creature.base.visual.visual_name = variant.visual;
                }
                chosen = Some(variant.id);
            }
            let human = AlifeHumanAbstractState {
                trader,
                monster,
                equipment_prefs: vec![],
                main_weapon_prefs: vec![],
                trailing: vec![],
            };
            ScopAlifePayload::Stalker(AlifeHumanStalkerState {
                human,
                skeleton: ServerPhSkeletonState::default(),
                trailing: vec![],
            })
        };
        let source = ScopAlifeEntity::new(
            INVALID_OBJECT_ID,
            section,
            section,
            smart.position,
            [0.; 3],
            payload,
        );
        let id = self
            .register_constructed_server_entity(LiveAlifeEntity::from_scop_entity(&source))
            .map_err(|e| format!("{section}: {e:?}"))?;
        if let Some(key) = chosen {
            let used = &mut self.graph_and_quests.registries.specific_characters;
            if !used.iter().any(|(id, _)| id == &key) {
                used.push((key, 1));
            }
        }
        let member = self.entities.get_mut(&id).unwrap();
        member.name = format!("{section}{id:04}");
        let record = member.source_scop.as_mut().unwrap();
        record.spawn.id = id;
        record.spawn.name_replace.clone_from(&member.name);
        self.restore_independent_squad_member(id);
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires XRAY_ANOMALY_ROOT with original Anomaly 1.5.2 archives"]
    fn stock_cordon_smart_ids_and_member_survive_native_save() {
        let vfs =
            VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let mut sim = AlifeManager::load_new_game_spawn_context(&vfs, "all").unwrap();
        sim.set_spatial_level("l01_escape", true);
        let smarts = sim.register_cordon_smarts(&vfs).unwrap();
        assert_eq!(smarts.len(), 21);
        let origin = smarts
            .iter()
            .find(|s| s.name == "esc_smart_terrain_2_12")
            .unwrap();
        assert_eq!(
            (
                origin.max_population,
                origin.game_vertex_id,
                origin.level_vertex_id
            ),
            (6, 378, 57415)
        );
        let settings = load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[]).unwrap();
        let section = settings
            .read_str("stalker_sim_squad_novice", "npc_random")
            .unwrap()
            .split(',')
            .next()
            .unwrap()
            .trim();
        let member = sim
            .register_cordon_stalker(&settings, section, origin)
            .unwrap();
        let squad = sim
            .register_scripted_squad(
                "stalker_sim_squad_novice",
                origin.position,
                origin.level_vertex_id,
                origin.game_vertex_id,
            )
            .unwrap();
        sim.register_online_squad_member(squad, member).unwrap();
        let bytes = sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap();
        let mut restored = AlifeManager::from_scop_bytes(&bytes).unwrap();
        assert_eq!(restored.register_cordon_smarts(&vfs).unwrap(), smarts);
        assert!(restored.new_game_server_ids().unwrap().is_reserved(member));
        assert_eq!(restored.entities[&member].role, EntityRole::Stalker);
        assert_eq!(
            AlifeManager::squad_state(&restored.entities[&squad])
                .unwrap()
                .member_ids,
            [member]
        );
    }

    #[test]
    #[ignore = "requires XRAY_ANOMALY_ROOT with original Anomaly 1.5.2 archives"]
    fn stock_cordon_dog_weak_survives_native_save() {
        let vfs =
            VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let mut sim = AlifeManager::load_new_game_spawn_context(&vfs, "all").unwrap();
        sim.set_spatial_level("l01_escape", true);
        let settings = load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[]).unwrap();
        let smarts = sim.register_cordon_smarts(&vfs).unwrap();
        let origin = smarts
            .iter()
            .find(|s| s.name == "esc_smart_terrain_1_11")
            .unwrap();
        let section = "dog_weak";
        assert_eq!(settings.read_str(section, "class"), Some("SM_DOG_S"));
        assert!(
            sim.register_cordon_stalker(&settings, section, origin)
                .is_err()
        );
        let dog = sim
            .register_cordon_member(&settings, section, origin)
            .unwrap();
        let bytes = sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap();
        let restored = AlifeManager::from_scop_bytes(&bytes).unwrap();
        let member = &restored.entities[&dog];
        assert_eq!(member.role, EntityRole::Mutant);
        assert_eq!(member.position, origin.position);
        assert_eq!(member.game_vertex_id, origin.game_vertex_id);
        assert_eq!(member.level_vertex_id, origin.level_vertex_id);
        let ScopAlifePayload::Mutant(state) = &member.source_scop.as_ref().unwrap().payload else {
            panic!("missing mutant payload")
        };
        assert_eq!(state.spec_object_id, INVALID_OBJECT_ID);
        assert_eq!(
            state.monster.creature.base.visual.visual_name,
            settings
                .read_str(section, "visual")
                .unwrap()
                .trim_end_matches(".ogf")
        );
    }
}
