use super::*;
use crate::alife_manager::cordon::CordonSmart;
use xray_vfs::VirtualFileSystem;

// Direct users of the planning API have no population scheduler to
// snapshot Lua clocks. Keep their timer records separate from CP01.
pub(super) const STAY_CHUNK: u32 = u32::from_le_bytes(*b"CST1");

pub(super) fn sync_clock(
    scripts: &mut ScriptEngine,
    manager: &AlifeManager,
) -> Result<(), ScriptError> {
    let d = manager.game_date_time();
    scripts.execute(
        format!(
            "debug.getregistry()['xray.alife.clock']={{{},{},{},{},{},{},{}}}",
            d.year, d.month, d.day, d.hour, d.minute, d.second, d.millisecond
        )
        .as_bytes(),
        "@xray/clock.lua",
    )
}

impl EngineRuntime {
    pub(super) fn bind_planning_object(&mut self, id: u16, class: &str) -> Result<(), ScriptError> {
        let e = self
            .alife
            .as_ref()
            .and_then(|m| m.entity(id))
            .ok_or_else(|| squad_error("missing ALife object"))?;
        let cls = if self.scripts.has_server_object(id)? {
            self.scripts
                .script_clsid_index(class)
                .ok_or_else(|| squad_error(class))?
        } else {
            self.scripts.create_server_object(class, &e.section, id)?
        };
        self.scripts
            .sync_server_object(id, id, e.parent_id, cls, &e.name, e.position, e.angle)?;
        self.scripts.sync_server_location(
            id,
            e.online,
            e.level_vertex_id,
            e.game_vertex_id,
            e.story_id,
        )
    }

    /// Install the Cordon planning registry after loading the world or a save.
    pub fn start_cordon_planning(
        &mut self,
        vfs: &VirtualFileSystem,
    ) -> Result<Vec<CordonSmart>, ScriptError> {
        let manager = self
            .alife
            .as_mut()
            .ok_or_else(|| squad_error("missing ALife world"))?;
        if manager.character_catalog.is_none() {
            let settings = self
                .inventory
                .item_settings
                .as_deref()
                .ok_or_else(|| squad_error("missing system.ltx"))?;
            let catalog = crate::alife_manager::characters::CharacterCatalog::load(vfs, settings)
                .map_err(squad_error)?;
            manager.character_catalog = Some(std::sync::Arc::new(catalog));
        }
        let smarts = manager.register_cordon_smarts(vfs).map_err(squad_error)?;
        let graph = manager
            .game_graph()
            .ok_or_else(|| squad_error("missing game.graph"))?;
        let level = graph.vertices[smarts[0].game_vertex_id as usize].level_id;
        sync_clock(&mut self.scripts, manager)?;
        self.scripts.bind_planning_graph(
            graph,
            level,
            &manager.graph_and_quests.registries.info_portions,
        )?;
        self.scripts.bind_patrols(&manager.patrol_paths)?;
        self.scripts.load_anomaly_namespace("xr_effects")?;
        self.scripts.load_anomaly_namespace("axr_companions")?;
        // Installs the stock exclusive-job conditions for traders and technicians.
        self.scripts.load_anomaly_namespace("axr_trade_manager")?;
        if let Err(error) = self.scripts.load_anomaly_namespace("state_lib") {
            eprintln!("[alife] resident animation states unavailable: {error}");
        }
        if let Err(error) = self
            .scripts
            .load_anomaly_namespace("state_mgr_animstate_list_animpoint")
        {
            eprintln!("[alife] animpoint cycles unavailable: {error}");
        }
        let managed = manager
            .extra_chunks
            .iter()
            .find(|(tag, _)| *tag == population::POPULATION_CHUNK)
            .and_then(|(_, data)| std::str::from_utf8(data).ok())
            .into_iter()
            .flat_map(str::lines)
            .filter_map(|line| {
                line.strip_prefix("G ")?
                    .split_once(' ')?
                    .0
                    .parse::<u16>()
                    .ok()
            })
            .collect::<BTreeSet<_>>();
        let saved = manager
            .entities
            .keys()
            .filter_map(|&id| {
                let Some((target, reached)) = manager.squad_task(id) else {
                    let state = AlifeManager::squad_state(manager.entity(id)?)?;
                    return (managed.contains(&id) && !state.member_ids.is_empty())
                        .then_some((id, None));
                };
                smarts
                    .iter()
                    .any(|s| s.id == target)
                    .then_some((id, Some((target, reached))))
            })
            .collect::<Vec<_>>();
        let covers = manager
            .entities
            .values()
            .filter(|e| {
                e.role == crate::alife_manager::EntityRole::SmartCover
                    && graph
                        .vertices
                        .get(e.game_vertex_id as usize)
                        .is_some_and(|v| v.level_id == level)
            })
            .map(|e| e.id)
            .collect::<Vec<_>>();
        for id in covers {
            self.bind_planning_object(id, "SMRT_C_S")?;
            if let Some(xray_formats::scop::ScopAlifePayload::SmartCover(cover)) =
                self.alife.as_ref().unwrap().entities[&id]
                    .source_scop
                    .as_ref()
                    .map(|s| &s.payload)
            {
                self.scripts.register_cover(id, &cover.description)?;
            }
        }
        for s in &smarts {
            self.bind_planning_object(s.id, "SMRTTRRN")?;
            self.scripts.register_planning_smart(s.id, &s.cfg)?;
        }
        let mut planned = Vec::new();
        for (id, target) in saved {
            self.bind_planning_object(id, "ON_OFF_S")?;
            let cls = self.scripts.script_clsid_index("ON_OFF_S").unwrap();
            self.publish_script_squad(id, cls)?;
            self.scripts.register_server_squad(id)?;
            self.bind_squad_members(id)?;
            let Some((target, reached)) = target else {
                continue;
            };
            planned.push(id);
            let (_, vertex, _, _) = self.scripts.plan_squad(id, Some(target))?;
            let sim = self.alife.as_ref().unwrap();
            if sim.squad_destination(id).is_some_and(|v| v != vertex) {
                self.cancel_cordon_task(id)?;
                return Err(squad_error("saved task and graph route disagree"));
            }
            if reached && sim.squad_destination(id).is_none() {
                self.scripts.execute(
                    format!(
                        "debug.getregistry()['xray.alife.planning'].resume_stay({id},{target})"
                    )
                    .as_bytes(),
                    "@xray/resume_stay.lua",
                )?;
                self.assign_local_jobs(id, target)?;
            }
        }
        let sim = self.alife.as_ref().unwrap();
        if let Some(data) = sim
            .extra_chunks
            .iter()
            .find(|(tag, _)| *tag == STAY_CHUNK)
            .and_then(|(_, data)| std::str::from_utf8(data).ok())
        {
            self.scripts.population_state(&planned, Some(data))?;
        }
        self.alife.as_mut().unwrap().restore_departures(vfs);
        Ok(smarts)
    }

    fn assign_local_jobs(&mut self, group: u16, smart: u16) -> Result<(), ScriptError> {
        let sim = self.alife.as_mut().unwrap();
        for &id in &self.script_squads[&group].members {
            let member = &sim.entities[&id];
            let prior = sim.local_jobs.get(&id).filter(|j| j.smart == smart);
            let section = prior.map_or("", |j| j.section.as_str());
            if let Some((section, path)) = self.scripts.local_job(smart, id, section)? {
                if member.role == crate::alife_manager::EntityRole::Mutant {
                    let saved = prior.filter(|j| j.section == section).and_then(|j| j.home);
                    if saved.is_some_and(|h| h.speed > 0.) {
                        continue;
                    }
                    let Some(cfg) = self.inventory.item_settings.as_ref() else {
                        return Err(squad_error("missing monster movement settings"));
                    };
                    let species = cfg.read_str(&member.section, "species").unwrap_or_default();
                    let velocity = |key: &str| {
                        cfg.read_str(&member.section, key)?
                            .split(',')
                            .next()?
                            .trim()
                            .parse::<f32>()
                            .ok()
                            .filter(|v| v.is_finite() && *v > 0.)
                    };
                    let (Some(radii), Some(speed)) = (
                        self.scripts.monster_home(smart, id)?,
                        velocity("Velocity_WalkFwdNormal"),
                    ) else {
                        sim.release_local_job(id);
                        continue;
                    };
                    let injured =
                        if matches!(species, "dog" | "pseudodog" | "cat" | "boar" | "flesh") {
                            velocity("DamagedThreshold").zip(velocity("Velocity_WalkFwdDamaged"))
                        } else {
                            None
                        };
                    let smelling_speed = if species == "dog" {
                        velocity("Velocity_WalkSmelling")
                    } else {
                        None
                    };
                    let home = crate::alife_manager::MonsterHome {
                        injured,
                        smelling_speed,
                        smelling: smelling_speed.is_some() && saved.is_some_and(|h| h.smelling),
                        smell_remaining: saved.map_or(0, |h| h.smell_remaining),
                        radii,
                        speed,
                        goal: saved.and_then(|h| h.goal),
                        seed: saved.map_or((u32::from(smart) << 16) | u32::from(id), |h| h.seed),
                        pause: saved.map(|h| h.pause).unwrap_or_default(),
                    };
                    sim.local_jobs.insert(
                        id,
                        crate::alife_manager::LocalJob {
                            home: Some(home),
                            smart,
                            section,
                            path,
                            point: 0,
                            animpoint: None,
                            look: None,
                            posture: None,
                            look_remaining: None,
                        },
                    );
                    continue;
                }
                let point = prior
                    .filter(|j| j.section == section && j.path == path)
                    .and_then(|j| {
                        sim.patrol_paths
                            .get(&path)
                            .filter(|p| j.point < p.points.len())
                            .map(|_| j.point)
                    })
                    .unwrap_or(0);
                let prior = prior.filter(|j| j.section == section && j.path == path);
                // Population updates must not reroll a standing action before
                // its timeout. Restored jobs still need their Lua posture.
                if prior.is_some_and(|j| {
                    (j.look.is_some() || j.animpoint.is_some())
                        && j.posture.is_some()
                        && j.point == point
                }) {
                    continue;
                }
                let saved = prior.and_then(|j| j.look.as_ref()).map(|(_, n)| *n);
                let multi = sim
                    .patrol_paths
                    .get(&path)
                    .is_some_and(|p| p.points.len() > 1);
                let pose = if multi && saved.is_none() {
                    None
                } else {
                    self.scripts.post_look_at(smart, id, point, saved)?
                };
                let mut posture = pose.as_ref().and_then(|p| p.posture);
                let look_remaining = if multi && saved.is_none() {
                    prior.and_then(|j| j.look_remaining)
                } else {
                    pose.as_ref().and_then(|p| {
                        let wait = p.wait?;
                        let remaining = prior
                            .filter(|j| {
                                j.look
                                    .as_ref()
                                    .is_some_and(|(name, n)| *name == p.path && *n == p.index)
                            })
                            .and_then(|j| j.look_remaining);
                        Some(remaining.unwrap_or(wait).min(wait))
                    })
                };
                let mut animpoint = None;
                if path.is_empty() {
                    let saved = prior
                        .and_then(|j| j.animpoint.as_ref())
                        .map_or("", |a| a.state.as_str());
                    if let Some(action) = self.scripts.animpoint(smart, id, saved)? {
                        posture = Some(action.weapon);
                        let elapsed = prior
                            .and_then(|j| j.animpoint.as_ref())
                            .filter(|a| {
                                a.cover == action.cover
                                    && a.state == action.state
                                    && a.clip == action.idle
                            })
                            .map(|a| a.elapsed)
                            .unwrap_or_default();
                        animpoint = Some(crate::alife_manager::Animpoint {
                            cover: action.cover,
                            state: action.state,
                            clip: action.idle,
                            entry: action.entry,
                            exit: action.exit.and_then(|clip| {
                                let duration =
                                    sim.camp_exit_duration(self.vfs.as_deref()?, id, &clip)?;
                                Some((clip, duration))
                            }),
                            elapsed,
                        });
                    }
                }
                let look = pose.and_then(|p| p.into_target());
                if sim
                    .local_jobs
                    .get(&id)
                    .is_some_and(|job| job.section != section)
                {
                    sim.release_local_job(id);
                }
                sim.local_jobs.insert(
                    id,
                    crate::alife_manager::LocalJob {
                        home: None,
                        animpoint,
                        smart,
                        section,
                        path,
                        point,
                        look,
                        posture,
                        look_remaining,
                    },
                );
            } else {
                sim.release_local_job(id);
            }
        }
        Ok(())
    }

    // move_mgr:time_callback repeats the terminal waypoint only while the
    // resident remains at its post. Movement and combat suspend this clock.
    pub(super) fn refresh_post_looks(&mut self) {
        let Some(sim) = &mut self.alife else { return };
        for id in sim.take_expired_looks() {
            let Some(job) = sim.local_jobs.get(&id) else {
                continue;
            };
            let expired = job.look_remaining.is_some_and(|d| d.is_zero());
            if !expired
                && (job.look.is_some() || job.look_remaining.is_some() || job.path.is_empty())
            {
                continue;
            }
            let (smart, point) = (job.smart, job.point);
            if expired && sim.advance_patrol(id) {
                continue;
            }
            let job = sim.local_jobs.get_mut(&id).unwrap();
            match self.scripts.post_look_at(smart, id, point, None) {
                Ok(Some(p)) => {
                    job.posture = p.posture;
                    job.look_remaining = p.wait;
                    job.look = p.into_target();
                }
                Ok(None) => {
                    job.look_remaining = None;
                    sim.advance_patrol(id);
                }
                Err(error) => {
                    eprintln!("[alife] guard {id} look selection: {error}");
                    job.look_remaining = Some(std::time::Duration::from_secs(10));
                }
            }
        }
    }

    fn bind_creature(&mut self, member: u16) -> Result<(), ScriptError> {
        let entity = self
            .alife
            .as_ref()
            .and_then(|sim| sim.entity(member))
            .ok_or_else(|| squad_error("missing creature"))?;
        let settings = self
            .inventory
            .item_settings
            .clone()
            .ok_or_else(|| squad_error("missing system.ltx"))?;
        let class = settings
            .read_str(&entity.section, "class")
            .ok_or_else(|| squad_error("missing creature class"))?;
        self.bind_planning_object(member, class)?;
        if class == "AI_STL_S" {
            let world = self.alife.as_ref().unwrap();
            let record = world.entities[&member].source_scop.as_ref().unwrap();
            if let xray_formats::scop::ScopAlifePayload::Stalker(state) = &record.payload {
                let trader = &state.human.trader;
                if let Some(name) = world
                    .character_catalog
                    .as_ref()
                    .and_then(|c| c.community_name(trader.community_index))
                {
                    self.scripts.bind_stalker_profile(member, name, trader)?;
                }
            }
        } else if class.starts_with("SM_") {
            self.scripts.execute(
                format!("debug.getregistry()['xray.alife.planning'].monster({member})").as_bytes(),
                "@xray/monster.lua",
            )?;
        }
        Ok(())
    }

    pub(super) fn bind_squad_members(&mut self, id: u16) -> Result<(), ScriptError> {
        let members = self
            .script_squads
            .get(&id)
            .ok_or_else(|| squad_error("unregistered squad"))?
            .members
            .clone();
        for member in members {
            self.bind_creature(member)?;
            self.scripts.execute(
                format!("debug.getregistry()['xray.alife.planning'].member({member},{id})")
                    .as_bytes(),
                "@xray/member.lua",
            )?;
        }
        Ok(())
    }

    /// Populate a non-Warfare squad from its stock section at the smart.
    pub fn spawn_cordon_squad(
        &mut self,
        section: &str,
        origin: &CordonSmart,
    ) -> Result<(u16, Vec<u16>), ScriptError> {
        let settings = self
            .inventory
            .item_settings
            .clone()
            .ok_or_else(|| squad_error("missing system.ltx"))?;
        let profiles = self.scripts.squad_profiles(section)?;
        let id = self.spawn_scripted_squad(
            section,
            origin.position,
            origin.level_vertex_id,
            origin.game_vertex_id,
        )?;
        let mut members = Vec::new();
        let populate = (|| -> Result<(), ScriptError> {
            for profile in profiles {
                let member = self
                    .alife
                    .as_mut()
                    .unwrap()
                    .register_cordon_member(&settings, &profile, origin)
                    .map_err(squad_error)?;
                members.push(member);
                self.bind_creature(member)?;
                let join = format!(
                    r#"local g,n=alife():object({id}),alife():object({member})
                    g:register_member(n.id)
                    debug.getregistry()['xray.alife.planning'].member(n.id,g.id)
                    SendScriptCallback('squad_on_add_npc',g,n,n:section_name(),n.position,n.m_level_vertex_id,n.m_game_vertex_id)"#
                );
                self.execute_script(join.as_bytes(), "@xray/join.lua")?;
                let sim = self.alife.as_mut().unwrap();
                let owner = &sim.entities[&member];
                if owner.role == crate::alife_manager::EntityRole::Stalker {
                    let visual = owner.visual_name.as_deref().unwrap_or_default();
                    for (section, ammo, flags) in self.scripts.stalker_loadout(member, visual)? {
                        let class = settings
                            .read_str(&section, "class")
                            .ok_or_else(|| squad_error(format!("missing class for {section}")))?;
                        let clsid = self.scripts.script_clsid_index(class).unwrap_or(-1);
                        // CALifeSimulatorBase::spawn_item starts a weapon with a full magazine.
                        let rounds = settings.read_i32(&section, "ammo_mag_size", 0).max(0) as u16;
                        let mut item = crate::actor::ServerItem::from_loadout(
                            &settings,
                            &section,
                            clsid,
                            &sim.entities[&member],
                            rounds,
                            ammo,
                        )
                        .map_err(squad_error)?;
                        item.addon_flags = flags;
                        item.online = sim.entities[&member].online;
                        sim.register_server_item(item)
                            .map_err(|e| squad_error(format!("{section}: {e:?}")))?;
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = populate {
            self.remove_scripted_squad(id)?;
            for member in members {
                self.release_member_inventory(member)?;
                self.scripts.destroy_server_object(member)?;
                self.alife
                    .as_mut()
                    .unwrap()
                    .remove_constructed_server_entity(member, 0)
                    .map_err(|e| squad_error(format!("{e:?}")))?;
            }
            return Err(error);
        }
        Ok((id, members))
    }

    pub(super) fn release_member_inventory(&mut self, member: u16) -> Result<(), ScriptError> {
        let sim = self
            .alife
            .as_mut()
            .ok_or_else(|| squad_error("missing ALife world"))?;
        let children = sim
            .server_items()
            .iter()
            .filter_map(|(&id, item)| (item.parent_id == member).then_some(id))
            .collect::<Vec<_>>();
        for id in children {
            sim.unregister_server_item(id, 0)
                .map_err(|e| squad_error(format!("{e:?}")))?;
        }
        Ok(())
    }

    /// Release the board reservation and the corresponding ALife movement order.
    pub fn cancel_cordon_task(&mut self, id: u16) -> Result<(), ScriptError> {
        if !self.script_squads.contains_key(&id) {
            return Err(squad_error("unknown squad"));
        }
        self.scripts.execute(
            format!("debug.getregistry()['xray.alife.planning'].release(alife():object({id}))")
                .as_bytes(),
            "@xray/release.lua",
        )?;
        self.alife
            .as_mut()
            .ok_or_else(|| squad_error("missing ALife world"))?
            .cancel_smart_task(id);
        Ok(())
    }

    /// Run Anomaly's generic_update and consume the same task as the C++ group brain.
    pub fn plan_cordon_squad(&mut self, id: u16, speed: f32) -> Result<u16, ScriptError> {
        let target = self.update_cordon_order(id, speed)?;
        if self.cordon_population.is_none() {
            let sim = self.alife.as_mut().unwrap();
            let ids = self
                .script_squads
                .keys()
                .copied()
                .filter(|&id| sim.squad_smart(id).is_some())
                .collect::<Vec<_>>();
            let data = self.scripts.population_state(&ids, None)?;
            let records = data
                .lines()
                .filter(|row| row.starts_with("G "))
                .collect::<Vec<_>>()
                .join("\n");
            sim.extra_chunks.retain(|(tag, _)| *tag != STAY_CHUNK);
            sim.extra_chunks.push((STAY_CHUNK, records.into_bytes()));
        }
        Ok(target)
    }

    pub(super) fn update_cordon_order(&mut self, id: u16, speed: f32) -> Result<u16, ScriptError> {
        if !speed.is_finite() || speed <= 0. {
            return Err(squad_error("invalid travel speed"));
        }
        self.refresh_script_squads();
        self.bind_squad_members(id)?;
        sync_clock(&mut self.scripts, self.alife.as_ref().unwrap())?;
        let (target, gvid, lvid, reached) = match self.scripts.plan_squad(id, None) {
            Ok(task) => task,
            Err(error) => {
                self.cancel_cordon_task(id)?;
                return Err(error);
            }
        };
        let manager = self.alife.as_mut().unwrap();
        if !manager
            .entity(target)
            .is_some_and(|e| e.game_vertex_id == gvid && e.level_vertex_id == lvid)
            || (!reached
                && manager.squad_destination(id) != Some(gvid)
                && !manager.order_squad_travel(id, gvid, speed))
        {
            self.cancel_cordon_task(id)?;
            return Err(squad_error("unreachable Lua task"));
        }
        if reached {
            manager.finish_smart_travel(id);
        }
        for &member in &self.script_squads[&id].members {
            manager.set_member_smart(member, target, reached);
        }
        if reached {
            self.assign_local_jobs(id, target)?;
        }
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        EngineConfig,
        world_loader::{LevelLoadConfig, WorldLoader},
    };
    use xray_formats::vfs_bridge::load_ltx_tree_from_vfs;
    #[path = "live_objects.rs"]
    mod live_objects;

    fn runtime(vfs: Arc<VirtualFileSystem>, save: Option<&[u8]>, automatic: bool) -> EngineRuntime {
        let mut config = EngineConfig::default();
        config.window.visible = false;
        let draw_guards =
            !automatic && save.is_some() && std::env::var_os("XRAY_GUARD_DX12").is_some();
        let mut rt = EngineRuntime::new(config, draw_guards).unwrap();
        rt.vfs = Some(vfs.clone());
        rt.scripts.attach_vfs(vfs.clone());
        rt.scripts.bootstrap_anomaly("-fsltx stock").unwrap();
        rt.scripts.set_alife_active(true);
        rt.inventory.item_settings = Some(Arc::new(
            load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[]).unwrap(),
        ));
        let level = LevelLoadConfig {
            resolve_visual_meshes: false,
            resolve_textures: false,
            load_weather: false,
            ..Default::default()
        };

        let mut sim = if let Some(bytes) = save {
            let mut sim = AlifeManager::from_scop_bytes(bytes).unwrap();
            sim.restore_game_graph(&vfs);
            sim
        } else {
            let mut sim = AlifeManager::load_new_game_spawn_context(&vfs, "all").unwrap();
            if automatic {
                rt.establish_session_actor(&mut sim, true, None);
                let (_, position, lv, gv) = crate::game_loop::resolve_start_location_from_vfs(
                    &vfs,
                    "rookie_village",
                    Some("stalker"),
                )
                .unwrap();
                sim.move_actor_graph_vertex(gv, lv);
                sim.set_host_camera_transform(position, 0., 0., [0.; 3]);
            } else {
                sim.instantiate_new_game_actor_from_archive(
                    *b"S_ACTOR ",
                    rt.scripts.script_clsid_index("S_ACTOR").unwrap(),
                )
                .unwrap();
                sim.finalize_new_game_registration();
            }
            sim
        };
        if automatic {
            rt.execute_script(b"math.randomseed(152)", "@seed.script")
                .unwrap();
            rt.load_world_with_alife(&vfs, &level, save.map(|_| "saves/population.scop"), sim)
                .unwrap();
            assert!(rt.cordon_population.is_some());
            return rt;
        }
        if save.is_some() {
            rt.establish_session_actor(&mut sim, false, None);
            sim.build_items(rt.inventory.item_settings.as_deref().unwrap(), &rt.scripts)
                .unwrap();
        }
        rt.world = Some(WorldLoader::load_from_vfs(&vfs, &level).unwrap());
        sim.set_spatial_level(&level.level_dir, true);
        rt.alife = Some(sim);
        rt
    }
    fn spawn(rt: &mut EngineRuntime, origin: &CordonSmart) -> (u16, Vec<u16>) {
        rt.spawn_cordon_squad("stalker_sim_squad_novice", origin)
            .unwrap()
    }
    #[test]
    #[ignore = "requires original Anomaly archives in XRAY_ANOMALY_ROOT"]
    fn stock_cordon_patrol_stops() {
        let (_overlay, vfs) =
            stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let vfs = Arc::new(vfs);
        let mut rt = runtime(vfs.clone(), None, false);
        let smarts = rt.start_cordon_planning(&vfs).unwrap();
        let origin = smarts
            .iter()
            .find(|s| s.name == "esc_smart_terrain_5_12")
            .unwrap();
        let locks = format!(
            "math.randomseed(152); for k,e in pairs(SIMBOARD.smarts) do e.smrt.locked=k~={} end",
            origin.id
        );
        rt.execute_script(locks.as_bytes(), "@test/local_posts")
            .unwrap();
        let (group, members) = spawn(&mut rt, origin);
        let id = members[0];
        for _ in 0..2 {
            assert_eq!(rt.plan_cordon_squad(group, 2.).unwrap(), origin.id);
        }
        let release = format!("SIMBOARD.smarts[{}].smrt:clear_job({id},true)", origin.id);
        rt.execute_script(release.as_bytes(), "@test/release_post")
            .unwrap();
        // Request an existing guard reservation via the normal restoration
        // path. The installed job selector checks availability and priority.
        let prior = "logic@esc_smart_terrain_5_12_guard_1_walk";
        let selected = rt.scripts.local_job(origin.id, id, prior).unwrap().unwrap();
        assert_eq!(selected.0, prior);
        rt.assign_local_jobs(group, origin.id).unwrap();
        let sim = rt.alife.as_ref().unwrap();
        assert_eq!(sim.local_jobs[&id].section, prior);
        let path = sim.patrol_paths[&sim.local_jobs[&id].path].clone();
        let other = members[1];
        let patrol = &sim.local_jobs[&other].path;
        assert!(patrol.contains("_patrol_"));
        let last = sim.patrol_paths[patrol].points.len() - 1;
        assert!(
            rt.scripts
                .post_look_at(origin.id, other, 0, None)
                .unwrap()
                .is_none()
        );
        let stop = rt
            .scripts
            .post_look_at(origin.id, other, last, None)
            .unwrap()
            .unwrap();
        assert_eq!(stop.wait, Some(std::time::Duration::from_secs(10)));
        assert!(stop.into_target().is_none());
        assert_eq!(path.points.len(), 2);
        let tick = |rt: &mut EngineRuntime| {
            let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
            rt.alife.as_mut().unwrap().step_online_squads(0.1, ai);
            rt.refresh_post_looks();
        };
        for _ in 0..1500 {
            tick(&mut rt);
            let job = &rt.alife.as_ref().unwrap().local_jobs[&id];
            if job.look_remaining.is_some_and(|d| d.as_secs_f32() < 8.) {
                break;
            }
        }
        let sim = rt.alife.as_ref().unwrap();
        let job = sim.local_jobs[&id].clone();
        eprintln!("Stopped {job:?} {:?}", sim.entities[&id].position);
        assert_eq!(job.point, 1);
        let (look, index) = job.look.as_ref().unwrap();
        let target = &sim.patrol_paths[look].points[*index];
        assert_eq!(target.flags, path.points[1].flags);
        let pos = sim.entities[&id].position;
        let yaw = (target.pos[0] - pos[0]).atan2(target.pos[2] - pos[2]);
        assert!((sim.entities[&id].angle[1] - yaw).abs() < 0.001);
        let bytes = sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap();
        drop(rt);
        let mut rt = runtime(vfs.clone(), Some(&bytes), false);
        rt.start_cordon_planning(&vfs).unwrap();
        let restored = &rt.alife.as_ref().unwrap().local_jobs[&id];
        assert_eq!(restored.point, job.point);
        assert_eq!(restored.look, job.look);
        assert_eq!(restored.look_remaining, job.look_remaining);
        for _ in 0..77 {
            tick(&mut rt);
            let sim = rt.alife.as_ref().unwrap();
            assert_eq!(sim.entities[&id].position, pos);
            assert_eq!(sim.local_jobs[&id].look, job.look);
        }
        for _ in 0..6 {
            tick(&mut rt);
        }
        let sim = rt.alife.as_ref().unwrap();
        assert_eq!(sim.local_jobs[&id].point, 0);
        assert!(sim.local_jobs[&id].look.is_none());
        assert_ne!(sim.entities[&id].position, pos);
    }

    #[test]
    #[ignore = "requires original Anomaly archives in XRAY_ANOMALY_ROOT"]
    fn stock_lua_cordon_planning() {
        let (_overlay, vfs) =
            stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let vfs = Arc::new(vfs);
        let mut rt = runtime(vfs.clone(), None, false);
        let world = rt.world.as_ref().unwrap();
        assert!(world.level_spawn.is_some() && world.level_ai.is_some());
        let smarts = rt.start_cordon_planning(&vfs).unwrap();
        assert_eq!(smarts.len(), 21);
        rt.scripts
            .execute(
                br#"
            local bridge=debug.getregistry()['xray.alife.planning']
            assert(next(bridge.covers))
            assert(type(xr_conditions.npc_has_tech_items)=="function")
            for _,zone in pairs(bridge.smarts) do
                zone.is_on_actor_level=true
                zone:load_jobs()
                assert(zone.ltx and #zone.stalker_jobs>0,zone:name())
            end
        "#,
                "@test/cordon_jobs",
            )
            .unwrap();
        let origin = smarts
            .iter()
            .find(|s| s.name == "esc_smart_terrain_2_12")
            .unwrap();
        rt.execute_script(b"math.randomseed(152)", "@seed.script")
            .unwrap();
        let (id, members) = spawn(&mut rt, origin);
        let member = members[0];
        rt.scripts.execute(format!("local n=alife():object({member}); assert(n:community()=='stalker' and n:rank()>=500 and n:character_name_str():find('name_stalker_') and n:profile_name():find('sim_default_stalker'))").as_bytes(),"@novice_profile").unwrap();
        assert!(
            rt.alife
                .as_ref()
                .unwrap()
                .server_items()
                .values()
                .any(|item| item.parent_id == member && item.ammo_elapsed > 0)
        );
        eprintln!("Initial squad contains {} members", members.len());
        // The origin is itself eligible. Exercise the stock lock so that the
        // travel test must traverse game graph edges, regardless of RNG.
        rt.execute_script(
            format!("SIMBOARD.smarts[{}].smrt.locked=true", origin.id).as_bytes(),
            "@lock_origin.script",
        )
        .unwrap();
        let target = rt.plan_cordon_squad(id, 2.).unwrap();
        let smart = smarts.iter().find(|s| s.id == target).unwrap();
        assert_ne!(smart.game_vertex_id, origin.game_vertex_id);
        eprintln!("Lua selected {} at {}", smart.name, smart.game_vertex_id);
        assert_eq!(
            rt.alife.as_ref().unwrap().squad_destination(id),
            Some(smart.game_vertex_id)
        );

        let sim = rt.alife.as_mut().unwrap();
        assert_eq!(sim.squad_smart(id), Some(target));
        let far = smarts
            .iter()
            .max_by_key(|s| {
                let d = |other: &CordonSmart| {
                    s.position
                        .iter()
                        .zip(other.position)
                        .map(|(x, y)| (x - y).powi(2))
                        .sum::<f32>() as u32
                };
                d(origin).min(d(smart))
            })
            .unwrap();
        sim.move_actor_graph_vertex(far.game_vertex_id, far.level_vertex_id);
        sim.set_host_camera_transform(far.position, 0., 0., [0.; 3]);
        sim.step(0.5);
        assert!(!sim.entities[&id].online);
        let check_inventory = |world: &AlifeManager| {
            let owner = &world.entities[&member];
            let mut count = 0;
            for item in world
                .server_items()
                .values()
                .filter(|item| item.parent_id == member)
            {
                count += 1;
                assert_eq!(item.online, owner.online);
                assert_eq!(item.position, owner.position);
                assert_eq!(item.game_vertex_id, owner.game_vertex_id);
                assert_eq!(item.level_vertex_id, owner.level_vertex_id);
            }
            assert!(count > 0);
        };
        check_inventory(sim);
        let halfway = sim.entities[&id].position;
        assert_ne!(halfway, origin.position);
        let bytes = sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap();
        drop(rt);
        let mut rt = runtime(vfs.clone(), Some(&bytes), false);
        assert_eq!(rt.start_cordon_planning(&vfs).unwrap(), smarts);
        rt.execute_script(format!("local e=SIMBOARD.smarts[{target}]; assert(e.population==1 and e.squads[{id}]); assert(alife_object({id}).assigned_target_id=={target})").as_bytes(),"@saved_task.script").unwrap();
        let sim = rt.alife.as_mut().unwrap();
        assert_eq!(sim.squad_smart(id), Some(target));
        assert_eq!(sim.squad_destination(id), Some(smart.game_vertex_id));
        assert_eq!(sim.entities[&id].position, halfway);
        check_inventory(sim);
        sim.step(2000.);
        assert_eq!(sim.squad_destination(id), None);
        assert_eq!(sim.entities[&member].game_vertex_id, smart.game_vertex_id);
        assert_eq!(
            sim.entities[&id].position,
            sim.game_graph().unwrap().vertices[smart.game_vertex_id as usize].local_point
        );
        sim.move_actor_graph_vertex(smart.game_vertex_id, smart.level_vertex_id);
        sim.set_host_camera_transform(smart.position, 0., 0., [0.; 3]);
        sim.step(0.1);
        assert!(sim.entities[&member].online && sim.entities[&id].online);
        check_inventory(sim);
        assert_eq!(rt.plan_cordon_squad(id, 2.).unwrap(), target);
        let sim = rt.alife.as_mut().unwrap();
        eprintln!("Assigned jobs {:?}", sim.local_jobs);
        assert!(members.iter().all(|mid| sim.local_jobs.contains_key(mid)));
        let jobs = sim.local_jobs.clone();
        let unique = jobs.values().map(|j| &j.section).collect::<BTreeSet<_>>();
        assert_eq!(unique.len(), members.len());
        let (&guard, job) = jobs.iter().find(|(_, j)| !j.path.is_empty()).unwrap();
        let post = sim.patrol_paths[&job.path].points[job.point].clone();
        use xray_script::WeaponPosture::*;
        assert_eq!(job.posture, Some(InHand));
        let (&second, second_job) = jobs
            .iter()
            .find(|(_, j)| j.posture == Some(Strapped))
            .unwrap();
        let other_post = sim.patrol_paths[&second_job.path].points[second_job.point].clone();
        let start = sim.entities[&guard].position;
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        let mut poses = crate::render_bridge::stalker::PoseCache::default();
        sim.step_online_squads(0.1, ai);
        assert_eq!(sim.stalker_gait(guard), Some((true, InHand)));
        let walk = poses
            .pose(&vfs, sim, guard, &rt.inventory, 0.1)
            .expect("walking pose");
        assert!(walk.surfaces.iter().any(|mesh| !mesh.indices.is_empty()));
        let carried = poses
            .pose(&vfs, sim, second, &rt.inventory, 0.1)
            .unwrap()
            .weapon
            .unwrap();
        assert!(!carried.strapped);
        for _ in 0..1200 {
            sim.step_online_squads(0.1, ai);
            if sim.entities[&guard].level_vertex_id == post.level_vertex_id
                && sim.entities[&guard].position == post.pos
                && sim.entities[&second].position == other_post.pos
            {
                break;
            }
        }
        sim.step_online_squads(0.1, ai);
        assert_eq!(sim.stalker_gait(guard), Some((false, InHand)));
        let idle = poses
            .pose(&vfs, sim, guard, &rt.inventory, 0.1)
            .expect("guard pose");
        let later = poses.pose(&vfs, sim, guard, &rt.inventory, 0.45).unwrap();
        assert!(idle.surfaces != walk.surfaces && idle.surfaces != later.surfaces);
        assert!(
            idle.surfaces
                .iter()
                .flat_map(|mesh| &mesh.vertices)
                .all(|v| v.position.iter().all(|x| x.is_finite()))
        );
        let held = idle.weapon.as_ref().expect("ready guard weapon");
        eprintln!("Guard weapon {held:?}");
        assert_ne!(held.transform, later.weapon.as_ref().unwrap().transform);
        assert!(
            sim.server_items()
                .values()
                .any(|item| item.parent_id == guard
                    && rt.inventory.world_visual_for_section(&item.section) == Some(&held.visual))
        );
        assert!(!held.strapped);
        assert_eq!(sim.entities[&second].position, other_post.pos);
        assert_eq!(sim.stalker_gait(second), Some((false, Strapped)));
        let relaxed = poses.pose(&vfs, sim, second, &rt.inventory, 0.1).unwrap();
        eprintln!("Second guard {:?}", relaxed.weapon);
        let slung = relaxed.weapon.as_ref().unwrap();
        assert!(slung.strapped);
        assert_eq!(slung.visual, carried.visual);
        assert_ne!(slung.transform, carried.transform);
        assert!(
            sim.server_items()
                .values()
                .any(|item| item.parent_id == second
                    && rt.inventory.world_visual_for_section(&item.section) == Some(&slung.visual))
        );
        let resident = &sim.entities[&guard];
        eprintln!(
            "Resident {guard} moved from {start:?} to {:?} for {post:?}",
            resident.position
        );
        assert_ne!(resident.position, start);
        assert_eq!(resident.level_vertex_id, post.level_vertex_id);
        let (path, index) = job.look.as_ref().expect("assigned guard look point");
        let look = &sim.patrol_paths[path].points[*index];
        assert_eq!(look.flags, post.flags);
        let yaw = (look.pos[0] - resident.position[0]).atan2(look.pos[2] - resident.position[2]);
        assert!((resident.angle[1] - yaw).abs() < 0.0001);
        eprintln!("Guard faces {path} point {index} at {yaw} radians");
        check_inventory(sim);
        let jobs = sim.local_jobs.clone();
        assert!(jobs[&guard].look_remaining.unwrap() < std::time::Duration::from_secs(10));
        let bytes = sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap();
        drop(rt);
        let mut rt = runtime(vfs.clone(), Some(&bytes), false);
        rt.start_cordon_planning(&vfs).unwrap();
        assert_eq!(rt.alife.as_ref().unwrap().local_jobs, jobs);
        let restored = poses
            .pose(&vfs, rt.alife.as_ref().unwrap(), guard, &rt.inventory, 0.1)
            .unwrap();
        assert!(restored == idle);
        assert!(
            poses
                .pose(&vfs, rt.alife.as_ref().unwrap(), second, &rt.inventory, 0.1)
                .unwrap()
                == relaxed
        );
        if std::env::var_os("XRAY_GUARD_DX12").is_some() {
            let [x, y, z] = post.pos;
            rt.camera.position = [x, y + 1.1, z - 3.];
            rt.camera.yaw = 0.;
            rt.camera.pitch = 0.;
            rt.elapsed_sec = 0.1;
            rt.render_world_frame(0.016).unwrap();
            let draws = rt
                .render_bridge
                .as_ref()
                .unwrap()
                .last_stats
                .gbuffer_animated_draws;
            eprintln!("Restored guard animated DX12 draws {draws}");
            assert!(draws > 0);
            let held = rt
                .render_bridge
                .as_ref()
                .unwrap()
                .last_stats
                .gbuffer_held_weapon_draws;
            eprintln!("Restored held weapon DX12 draws {held}");
            assert!(held > 0);
            let [x, y, z] = other_post.pos;
            rt.camera.position = [x, y + 1.1, z - 3.];
            rt.render_world_frame(0.016).unwrap();
            let count = rt
                .render_bridge
                .as_ref()
                .unwrap()
                .last_stats
                .gbuffer_strapped_weapon_draws;
            eprintln!("Restored strapped DX12 draws {count}");
            assert!(count > 0);
        }
        rt.execute_script(format!("assert(alife_object({id}).current_action==1); SIMBOARD.smarts[{target}].smrt.locked=true").as_bytes(),"@change_task.script").unwrap();
        rt.cancel_cordon_task(id).unwrap();
        assert!(rt.alife.as_ref().unwrap().local_jobs.is_empty());
        rt.scripts
            .execute(
                format!("assert(next(SIMBOARD.smarts[{target}].smrt.npc_by_job_section)==nil)")
                    .as_bytes(),
                "@test/release_jobs",
            )
            .unwrap();
        assert_eq!(rt.alife.as_ref().unwrap().squad_smart(id), None);
        let next = rt.plan_cordon_squad(id, 2.).unwrap();
        assert_ne!(target, next);
        eprintln!(
            "Lua reassigned to {}",
            smarts.iter().find(|s| s.id == next).unwrap().name
        );
        rt.execute_script(format!("assert(SIMBOARD.smarts[{target}].population==0); assert(SIMBOARD.smarts[{next}].population==1)").as_bytes(),"@change_occupancy.script").unwrap();
        let mut counts = BTreeMap::from([(next, 1)]);
        let mut others = Vec::new();
        // Keep real reservations until one stock terrain is full.
        let full = loop {
            let (other, _) = spawn(&mut rt, origin);
            others.push(other);
            let current = rt.plan_cordon_squad(other, 2.).unwrap();
            let count = counts.entry(current).or_insert(0);
            *count += 1;
            let terrain = smarts.iter().find(|s| s.id == current).unwrap();
            assert!(*count <= terrain.max_population);
            if *count == terrain.max_population {
                break terrain;
            }
        };
        eprintln!("Full {} with {} squads", full.name, full.max_population);
        let (other, _) = spawn(&mut rt, origin);
        rt.execute_script(format!("local s=SIMBOARD.smarts[{}]; assert(s.population==s.smrt.max_population); assert(not s.smrt:target_precondition(alife_object({other})))",full.id).as_bytes(),"@capacity.script").unwrap();
        assert_ne!(rt.plan_cordon_squad(other, 2.).unwrap(), full.id);
        others.push(other);
        for other in others {
            rt.remove_scripted_squad(other).unwrap();
        }
        rt.execute_script(
            format!("assert(SIMBOARD.smarts[{next}].population==1)").as_bytes(),
            "@remaining.script",
        )
        .unwrap();
        // Continue through the new reservation to a real post with several
        // valid directions. The original weighted choice may repeat a point.
        let terrain = smarts.iter().find(|s| s.id == next).unwrap();
        let sim = rt.alife.as_mut().unwrap();
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        assert!(sim.entities[&id].online);
        assert_eq!(sim.squad_destination(id), Some(terrain.game_vertex_id));
        for _ in 0..4000 {
            sim.step_online_squads(0.1, ai);
            if sim.squad_destination(id).is_none() {
                break;
            }
        }
        assert_eq!(sim.squad_destination(id), None);
        assert_eq!(sim.entities[&id].game_vertex_id, terrain.game_vertex_id);
        assert_eq!(rt.plan_cordon_squad(id, 2.).unwrap(), next);
        let sim = rt.alife.as_ref().unwrap();
        eprintln!("Second terrain jobs {:?}", sim.local_jobs);
        let (&watcher, job) = sim
            .local_jobs
            .iter()
            .find(|(_, j)| {
                j.look.as_ref().is_some_and(|(path, i)| {
                    let points = &sim.patrol_paths[path].points;
                    points
                        .iter()
                        .filter(|p| p.flags == points[*i].flags)
                        .count()
                        > 1
                })
            })
            .expect("multiple compatible look points");
        let initial = job.look.clone().unwrap();
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        let sim = rt.alife.as_mut().unwrap();
        let mut entry_save = None;
        for _ in 0..1200 {
            sim.step_online_squads(0.1, ai);
            let activity = sim.local_jobs[&member].animpoint.as_ref().unwrap();
            if entry_save.is_none() && !activity.elapsed.is_zero() {
                let pose = poses.pose(&vfs, sim, member, &rt.inventory, 500.).unwrap();
                assert_eq!(Some(&pose.torso), activity.entry.as_ref());
                eprintln!("Entering seat {} after {:?}", pose.torso, activity.elapsed);
                entry_save = Some((
                    sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap(),
                    pose,
                ));
            }
            if sim.local_jobs[&watcher].look_remaining.unwrap().is_zero() {
                break;
            }
        }
        let mut changed = false;
        for _ in 0..16 {
            assert!(
                rt.alife.as_ref().unwrap().local_jobs[&watcher]
                    .look_remaining
                    .unwrap()
                    .is_zero()
            );
            rt.refresh_post_looks();
            let sim = rt.alife.as_mut().unwrap();
            let job = &sim.local_jobs[&watcher];
            let wait = job.look_remaining.unwrap().as_secs_f32();
            assert!(wait > 0.);
            let new = job.look.clone().unwrap();
            let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
            if new != initial {
                sim.step_online_squads(0.1, ai);
                let resident = &sim.entities[&watcher];
                let look = &sim.patrol_paths[&new.0].points[new.1];
                let yaw =
                    (look.pos[0] - resident.position[0]).atan2(look.pos[2] - resident.position[2]);
                assert!((resident.angle[1] - yaw).abs() < 0.0001);
                eprintln!("Guard {watcher} changed {initial:?} to {new:?} at {yaw}");
                changed = true;
                break;
            }
            sim.step_online_squads(wait, ai);
        }
        assert!(changed);
        let sim = rt.alife.as_mut().unwrap();
        let mut camp = sim.local_jobs[&member]
            .animpoint
            .clone()
            .expect("assigned camp seat");
        let cover = &sim.entities[&camp.cover];
        assert_eq!(cover.name, "esc_smart_terrain_5_7_animpoint_kamp2");
        let (seat, yaw, node) = (cover.position, -cover.angle[1], cover.level_vertex_id);
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        for _ in 0..800 {
            sim.step_online_squads(0.1, ai);
            if sim.entities[&member].position == seat {
                break;
            }
        }
        sim.step_online_squads(0.1, ai);
        let resident = &sim.entities[&member];
        eprintln!(
            "Camp {camp:?} at {:?}, expected {seat:?} node {node}",
            resident.position
        );
        assert_eq!(resident.position, seat);
        assert_eq!(resident.angle[1], yaw);
        assert_eq!(resident.level_vertex_id, node);
        let sitting = poses
            .pose(&vfs, sim, member, &rt.inventory, 0.1)
            .expect("seated pose");
        assert_eq!(sitting.torso, camp.clip);
        assert!(poses.pose(&vfs, sim, member, &rt.inventory, 500.).unwrap() == sitting);
        sim.step_online_squads(0.5, ai);
        camp = sim.local_jobs[&member].animpoint.clone().unwrap();
        let later = poses.pose(&vfs, sim, member, &rt.inventory, 0.6).unwrap();
        assert!(sitting.surfaces != later.surfaces);
        assert!(
            sitting
                .surfaces
                .iter()
                .flat_map(|m| &m.vertices)
                .all(|v| v.position.iter().all(|n| n.is_finite()))
        );
        let bytes = sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap();
        drop(rt);
        let mut rt = runtime(vfs.clone(), Some(&bytes), false);
        rt.start_cordon_planning(&vfs).unwrap();
        let restored = rt.alife.as_ref().unwrap();
        assert_eq!(restored.local_jobs[&member].animpoint.as_ref(), Some(&camp));
        assert_eq!(restored.entities[&member].position, seat);
        assert!(
            poses
                .pose(&vfs, restored, member, &rt.inventory, 0.1)
                .unwrap()
                == later
        );
        if std::env::var_os("XRAY_GUARD_DX12").is_some() {
            rt.camera.position = [seat[0], seat[1] + 0.8, seat[2] - 2.];
            rt.render_world_frame(0.016).unwrap();
            let draws = rt
                .render_bridge
                .as_ref()
                .unwrap()
                .last_stats
                .gbuffer_animpoint_draws;
            eprintln!("Camp DX12 animpoint draws {draws}");
            assert!(draws > 0);
        }
        let (bytes, entry) = entry_save.expect("observed sit-down transition");
        drop(rt);
        let mut rt = runtime(vfs.clone(), Some(&bytes), false);
        rt.start_cordon_planning(&vfs).unwrap();
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        let sim = rt.alife.as_mut().unwrap();
        assert!(poses.pose(&vfs, sim, member, &rt.inventory, 0.).unwrap() == entry);
        sim.step_online_squads(0.15, ai);
        let moving = poses.pose(&vfs, sim, member, &rt.inventory, 0.).unwrap();
        assert_eq!(moving.torso, entry.torso);
        assert!(moving.surfaces != entry.surfaces);
        for _ in 0..80 {
            sim.step_online_squads(0.1, ai);
        }
        let seated = poses.pose(&vfs, sim, member, &rt.inventory, 0.).unwrap();
        assert_eq!(seated.torso, camp.clip);
        eprintln!("Restored {} progressed to {}", entry.torso, seated.torso);
        let locks = format!(
            "SIMBOARD.smarts[{next}].smrt.locked=true; SIMBOARD.smarts[{target}].smrt.locked=false"
        );
        rt.execute_script(locks.as_bytes(), "@leave_camp").unwrap();
        rt.cancel_cordon_task(id).unwrap();
        let destination = rt.plan_cordon_squad(id, 2.).unwrap();
        assert_ne!(destination, next);
        let sim = rt.alife.as_mut().unwrap();
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        let (clip, duration) = camp.exit.as_ref().expect("installed Lua exit motion");
        let exit = poses
            .pose(&vfs, sim, member, &rt.inventory, 0.)
            .expect("departure pose");
        assert_eq!(&exit.torso, clip);
        let half = duration.as_secs_f32() * 0.5;
        sim.step_online_squads(half, ai);
        assert_eq!(sim.entities[&member].position, seat);
        let rising = poses.pose(&vfs, sim, member, &rt.inventory, 0.).unwrap();
        assert_eq!(rising.torso, exit.torso);
        assert!(rising.surfaces != exit.surfaces);
        let bytes = sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap();
        drop(rt);
        let mut rt = runtime(vfs.clone(), Some(&bytes), false);
        rt.start_cordon_planning(&vfs).unwrap();
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        let sim = rt.alife.as_mut().unwrap();
        assert_eq!(sim.squad_smart(id), Some(destination));
        assert_eq!(sim.entities[&member].position, seat);
        assert!(poses.pose(&vfs, sim, member, &rt.inventory, 0.).unwrap() == rising);
        sim.step_online_squads(half + 0.02, ai);
        assert!(sim.camp_departure(member).is_none());
        let delta = sim.entities[&member].position;
        let distance = (0..3)
            .map(|i| (delta[i] - seat[i]).powi(2))
            .sum::<f32>()
            .sqrt();
        assert!(
            distance <= 0.041,
            "only 20 ms of walking at 2 m/s, got {distance} m"
        );
        for _ in 0..15 {
            sim.step_online_squads(0.1, ai);
        }
        assert_ne!(sim.entities[&member].position, seat);
        assert_eq!(sim.stalker_gait(member), Some((true, InHand)));
        eprintln!("Departed via {clip} in {duration:?} to terrain {destination}");
        for (index, mid) in members.iter().enumerate() {
            let sim = rt.alife.as_ref().unwrap();
            assert!(sim.server_items().values().any(|i| i.parent_id == *mid));
            rt.release_member_inventory(*mid).unwrap();
            assert!(
                !rt.alife
                    .as_ref()
                    .unwrap()
                    .entities
                    .values()
                    .any(|e| e.parent_id == *mid)
            );
            rt.alife.as_mut().unwrap().remove_entity(*mid).unwrap();
            if index + 1 < members.len() {
                rt.execute_script(
                    format!("assert(SIMBOARD.smarts[{destination}].population==1)").as_bytes(),
                    "@survivors.script",
                )
                .unwrap();
            }
        }
        rt.execute_script(format!("for _,e in pairs(SIMBOARD.smarts) do assert(e.population==0) end; assert(SIMBOARD.smarts[{destination}].population==0); assert(alife_object({id}):npc_count()==0)").as_bytes(),"@release.script").unwrap();
        rt.remove_scripted_squad(id).unwrap();
        rt.retire_script_squads();
        rt.execute_script(
            b"assert(next(SIMBOARD.smarts)==nil and simulation_objects.object_registry_size==0)",
            "@verify_close.script",
        )
        .unwrap();
    }

    #[test]
    #[ignore = "requires stock Anomaly 1.5.2 archives"]
    fn stock_autonomous_cordon() {
        let (_overlay, vfs) =
            stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let vfs = Arc::new(vfs);
        let mut rt = runtime(vfs.clone(), None, true);
        let ids = rt.script_squads.keys().copied().collect::<Vec<_>>();
        let sim = rt.alife.as_ref().unwrap();
        let identities = |world: &crate::alife_manager::AlifeManager| {
            world
                .entities
                .iter()
                .filter_map(|(&id, entity)| {
                    let xray_formats::scop::ScopAlifePayload::Stalker(stalker) =
                        &entity.source_scop.as_ref()?.payload
                    else {
                        return None;
                    };
                    let human = &stalker.human;
                    let data = &human.trader;
                    assert!(!data.specific_character.is_empty() && !data.character_name.is_empty());
                    assert!(
                        data.community_index >= 0
                            && data.rank != -i32::MAX
                            && data.reputation != -i32::MAX
                    );
                    assert!(
                        world
                            .graph_and_quests
                            .registries
                            .specific_characters
                            .iter()
                            .any(|(key, _)| key == &data.specific_character)
                    );
                    let creature = &human.monster.creature;
                    assert_eq!(
                        entity.visual_name.as_ref(),
                        Some(&creature.base.visual.visual_name)
                    );
                    Some((
                        id,
                        (data.clone(), creature.team, entity.visual_name.clone()),
                    ))
                })
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let initial_characters = identities(sim);
        assert!(!initial_characters.is_empty());
        let inventory = |world: &AlifeManager| {
            let actor = world.server_actor().unwrap();
            world
                .server_items()
                .iter()
                .filter_map(|(&id, item)| {
                    if !initial_characters.contains_key(&item.parent_id) {
                        return None;
                    }
                    assert!(item.attached && !actor.children.contains(&id));
                    assert_eq!(world.entities[&id].parent_id, item.parent_id);
                    Some((
                        id,
                        (
                            item.parent_id,
                            item.section.clone(),
                            item.ammo_type,
                            item.ammo_elapsed,
                            item.addon_flags,
                            item.cartridges.clone(),
                        ),
                    ))
                })
                .collect::<BTreeMap<_, _>>()
        };
        let equipment = inventory(sim);
        eprintln!("Lua equipment {equipment:?}");
        for id in initial_characters.keys() {
            assert!(
                equipment
                    .values()
                    .any(|(parent, _, _, rounds, _, _)| parent == id && *rounds > 0),
                "unarmed stalker {id}"
            );
        }
        eprintln!("Initial autonomous groups {ids:?}");
        assert!(!ids.is_empty());
        for &id in &ids {
            eprintln!("{} -> {:?}", sim.entities[&id].section, sim.squad_smart(id));
            if sim.squad_smart(id).is_none() {
                // A full board can leave a newly spawned group waiting for a slot.
                assert!(sim.squad_destination(id).is_none());
                rt.scripts.execute(format!("local g=alife():object({id}); assert(not g.assigned_target_id and not g.smart_id); for _,s in pairs(SIMBOARD.smarts) do assert(not s.squads[g.id]) end").as_bytes(),"@waiting").unwrap();
            }
        }
        let mutants = ids
            .iter()
            .copied()
            .filter(|id| {
                rt.script_squads[id]
                    .members
                    .iter()
                    .all(|m| sim.entities[m].role == crate::alife_manager::EntityRole::Mutant)
            })
            .collect::<Vec<_>>();
        assert!(!mutants.is_empty() && mutants.len() < ids.len());
        // Find an actual Cordon trip with enough room to cross the installed
        // switch distance. A pack near the centre can see the entire map.
        let mut trips = Vec::new();
        for &id in &mutants {
            let g = &sim.entities[&id];
            if rt.script_squads[&id].members.len() < 2
                || !sim
                    .squad_destination(id)
                    .is_some_and(|goal| goal != g.game_vertex_id)
            {
                continue;
            }
            for far in sim
                .entities
                .values()
                .filter(|e| e.role == crate::alife_manager::EntityRole::SmartTerrain)
            {
                let d = far
                    .position
                    .into_iter()
                    .zip(g.position)
                    .map(|(a, b)| (a - b).powi(2))
                    .sum::<f32>()
                    .sqrt();
                trips.push((d, id, far.id));
            }
        }
        let (distance, id, far_id) = trips
            .into_iter()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        eprintln!(
            "{} at {distance}m from {}",
            sim.entities[&id].section, sim.entities[&far_id].name
        );
        let members = rt.script_squads[&id].members.clone();
        let verify_pack = format!(
            "local g=alife():object({id}); assert(is_squad_monster[g.player_id]); for m in g:squad_members() do local n=m.object; assert(n.group_id==g.id and n:smart_terrain_id()==g.assigned_target_id and n:brain().independent_tasks==false and db.offline_objects[n.id]) end"
        );
        rt.scripts.execute(verify_pack.as_bytes(), "@pack").unwrap();
        let start = sim.entities[&id].position;
        let g = &sim.entities[&id];
        let (gv, lv) = (g.game_vertex_id, g.level_vertex_id);
        let sim = rt.alife.as_mut().unwrap();
        sim.move_actor_graph_vertex(gv, lv);
        sim.set_host_camera_transform(start, 0., 0., [0.; 3]);
        for _ in 0..5 {
            sim.step(0.1);
            sim.step_online_squads(0.1, rt.world.as_ref().unwrap().level_ai.as_ref().unwrap());
        }
        assert!(sim.entities[&id].online);
        assert_ne!(sim.entities[&id].position, start);
        assert_eq!(
            sim.entities[&members[0]].position,
            sim.entities[&id].position
        );
        eprintln!("Traveling mutant group {id} members {members:?}");
        // All squads can find a slot even with the same Lua seed. Make a real
        // target selection fail for a second squad before saving the retry clock.
        let waiting = ids
            .iter()
            .copied()
            .find(|&other| other != id && sim.squad_smart(other).is_some())
            .unwrap();
        rt.cancel_cordon_task(waiting).unwrap();
        rt.scripts
            .execute(
                br#"
            local locks = {}
            for _,entry in pairs(SIMBOARD.smarts) do
                local smart = entry.smrt
                locks[#locks+1] = {smart, smart.locked}
                smart.locked = true
            end
            debug.getregistry()["test.restore_locks"] = function()
                for _,v in ipairs(locks) do v[1].locked = v[2] end
                debug.getregistry()["test.restore_locks"] = nil
            end
        "#,
                "@close_targets",
            )
            .unwrap();
        rt.alife.as_mut().unwrap().game_time_ms += 1_000;
        rt.tick_cordon_population();
        rt.scripts
            .execute(
                br#"debug.getregistry()["test.restore_locks"]()"#,
                "@open_targets",
            )
            .unwrap();
        let sim = rt.alife.as_ref().unwrap();
        let state = |sim: &AlifeManager| {
            sim.extra_chunks
                .iter()
                .find(|(tag, _)| *tag == population::POPULATION_CHUNK)
                .unwrap()
                .1
                .clone()
        };
        let retries = rt.cordon_population.as_ref().unwrap().retry.clone();
        assert_eq!(sim.squad_smart(waiting), None);
        assert_eq!(retries.get(&waiting), Some(&(sim.game_time_ms + 10_000)));
        let before = state(sim);
        let snapshot = String::from_utf8(before).unwrap();
        eprintln!("{snapshot}");
        let victim = id;
        let saved_position = sim.entities[&id].position;
        let destination = sim.squad_destination(id).unwrap();
        let targets = ids
            .iter()
            .map(|&id| sim.squad_smart(id))
            .collect::<Vec<_>>();
        let bytes = sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap();
        drop(rt);
        let mut rt = runtime(vfs.clone(), Some(&bytes), true);
        assert_eq!(rt.script_squads.keys().copied().collect::<Vec<_>>(), ids);
        let sim = rt.alife.as_mut().unwrap();
        assert_eq!(
            targets,
            ids.iter()
                .map(|&id| sim.squad_smart(id))
                .collect::<Vec<_>>()
        );
        assert_eq!(identities(sim), initial_characters);
        assert_eq!(inventory(sim), equipment);
        for (id, (data, _, _)) in &initial_characters {
            let code = format!(
                "local n=alife():object({id}); assert(n:rank()=={} and n:reputation()=={})",
                data.rank, data.reputation
            );
            rt.scripts
                .execute(code.as_bytes(), "@restored_stalker")
                .unwrap();
        }
        assert_eq!(String::from_utf8(state(sim)).unwrap(), snapshot);
        assert_eq!(rt.cordon_population.as_ref().unwrap().retry, retries);
        assert_eq!(
            rt.scripts.population_state(&ids, None).unwrap(),
            snapshot
                .lines()
                .skip(1)
                .filter(|row| !row.starts_with("R "))
                .collect::<Vec<_>>()
                .join("\n")
        );
        rt.scripts.execute(format!("local g=alife():object({victim}); local s=alife():object(g.respawn_point_id); assert(s.already_spawned[g.respawn_point_prop_section].num==1)").as_bytes(),"@restored_counter").unwrap();
        assert_eq!(rt.script_squads[&id].members, members);
        rt.scripts
            .execute(verify_pack.as_bytes(), "@restored_pack")
            .unwrap();
        assert_eq!(sim.entities[&id].position, saved_position);
        assert_eq!(sim.squad_destination(id), Some(destination));
        let far = &sim.entities[&far_id];
        let (gv, lv, pos) = (far.game_vertex_id, far.level_vertex_id, far.position);
        sim.move_actor_graph_vertex(gv, lv);
        sim.set_host_camera_transform(pos, 0., 0., [0.; 3]);
        sim.step(0.25);
        assert!(!sim.entities[&id].online);
        assert_ne!(sim.entities[&id].position, saved_position);
        for &m in &members {
            assert!(!sim.entities[&m].online);
            assert_eq!(sim.entities[&m].position, sim.entities[&id].position);
        }
        let target = sim.squad_smart(id).unwrap();
        sim.remove_entity(members[0]).unwrap();
        rt.tick_cordon_population();
        rt.scripts.execute(format!("local g=alife():object({id}); assert(g:commander_id()=={} and SIMBOARD.smarts[{target}].squads[g.id])", members[1]).as_bytes(),"@new_commander").unwrap();
        let sim = rt.alife.as_mut().unwrap();
        assert_eq!(sim.squad_destination(id), Some(destination));
        for &m in &members[1..] {
            sim.remove_entity(m).unwrap();
        }
        sim.game_time_ms += 1100;
        rt.tick_cordon_population();
        let removed = snapshot
            .lines()
            .find(|line| line.starts_with(&format!("G {victim} ")))
            .unwrap();
        let fields = removed.split_whitespace().collect::<Vec<_>>();
        rt.scripts
            .execute(
                format!(
                    "assert(alife():object({}).already_spawned['{}'].num==0)",
                    fields[2], fields[3]
                )
                .as_bytes(),
                "@released_counter",
            )
            .unwrap();
        for m in members {
            rt.scripts
                .execute(
                    format!("assert(not alife():object({m}) and not db.offline_objects[{m}])")
                        .as_bytes(),
                    "@released_monster",
                )
                .unwrap();
        }
        assert!(!rt.script_squads.contains_key(&victim));
        assert_eq!(rt.script_squads.len(), ids.len() - 1);
        rt.alife.as_mut().unwrap().game_time_ms += 86_401_000;
        rt.tick_cordon_population();
        assert!(rt.script_squads.len() >= ids.len());
        rt.retire_script_squads();
        rt.scripts.execute(b"assert(next(SIMBOARD.smarts)==nil and next(SIMBOARD.squads)==nil and not debug.getregistry()['xray.alife.planning'])","@retire_population").unwrap();
    }

    #[test]
    #[ignore = "requires stock Anomaly 1.5.2 archives"]
    fn stock_cordon_pack_stay() {
        let (_overlay, vfs) =
            stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let vfs = Arc::new(vfs);
        let mut rt = runtime(vfs.clone(), None, false);
        let smarts = rt.start_cordon_planning(&vfs).unwrap();
        let origin = smarts
            .iter()
            .find(|s| s.name == "esc_smart_terrain_1_11")
            .unwrap();
        let lock = format!(
            "math.randomseed(152); SIMBOARD.smarts[{}].smrt.locked=true",
            origin.id
        );
        rt.execute_script(lock.as_bytes(), "@test/leave_origin")
            .unwrap();
        let (group, members) = rt.spawn_cordon_squad("simulation_dog", origin).unwrap();
        let target = rt.plan_cordon_squad(group, 3.).unwrap();
        let smart = smarts.iter().find(|s| s.id == target).unwrap();
        let sim = rt.alife.as_mut().unwrap();
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        let distance = |pos: [f32; 3]| {
            (0..3)
                .map(|i| (pos[i] - smart.position[i]).powi(2))
                .sum::<f32>()
                .sqrt()
        };
        let far = smarts
            .iter()
            .max_by(|a, b| distance(a.position).total_cmp(&distance(b.position)))
            .unwrap();
        sim.move_actor_graph_vertex(far.game_vertex_id, far.level_vertex_id);
        sim.set_host_camera_transform(far.position, 0., 0., [0.; 3]);
        for _ in 0..4000 {
            sim.step(0.25);
            sim.step_online_squads(0.25, ai);
            if distance(sim.entities[&group].position) <= 25. {
                break;
            }
        }
        let g = &sim.entities[&group];
        eprintln!(
            "{} at {}m on {} vs {}",
            smart.name,
            distance(g.position),
            g.game_vertex_id,
            smart.game_vertex_id
        );
        assert!(distance(g.position) <= 25.);
        assert_ne!(g.game_vertex_id, smart.game_vertex_id);
        assert_eq!(sim.squad_task(group), Some((target, false)));
        assert_eq!(rt.plan_cordon_squad(group, 3.).unwrap(), target);
        let sim = rt.alife.as_mut().unwrap();
        assert_eq!(sim.squad_task(group), Some((target, true)));
        assert!(sim.squad_destination(group).is_none());
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        sim.move_actor_graph_vertex(smart.game_vertex_id, smart.level_vertex_id);
        sim.set_host_camera_transform(smart.position, 0., 0., [0.; 3]);
        sim.step(0.1);
        let origin_of = |m: &u16| (*m, sim.entities[m].position);
        let starts = members.iter().map(origin_of).collect::<BTreeMap<_, _>>();
        let centre = ai.vertex_position(smart.level_vertex_id).unwrap();
        let dist =
            |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
        for _ in 0..5 {
            sim.step_online_squads(0.1, ai);
        }
        let mut goals = BTreeSet::new();
        let mut homes = BTreeMap::new();
        for &m in &members {
            let job = &sim.local_jobs[&m];
            let h = job.home.unwrap();
            eprintln!("{} {h:?} {:?}", job.section, sim.entities[&m].position);
            assert_eq!(h.radii, [10., 33., 75.]);
            assert_eq!(h.speed, 1.45);
            assert!(goals.insert(h.goal.unwrap()));
            let moved = dist(sim.entities[&m].position, starts[&m]);
            assert!(moved > 0. && moved <= 0.726);
            assert!(dist(centre, ai.vertex_position(h.goal.unwrap()).unwrap()) <= h.radii[1]);
            homes.insert(m, job.clone());
        }
        for _ in 0..1800 {
            if members
                .iter()
                .all(|m| sim.local_jobs[m].home.unwrap().goal.is_some())
                && members
                    .iter()
                    .any(|m| sim.local_jobs[m].home.unwrap().smelling)
            {
                break;
            }
            sim.step_online_squads(0.1, ai);
        }
        let dog = *members
            .iter()
            .find(|m| sim.local_jobs[m].home.unwrap().smelling)
            .expect("short sniffing leg");
        for &m in &members {
            let job = &sim.local_jobs[&m];
            assert!(job.home.unwrap().goal.is_some());
            homes.insert(m, job.clone());
        }
        let h = homes[&dog].home.unwrap();
        assert_eq!(h.smelling_speed, Some(0.8));
        eprintln!(
            "Dog {dog} resumes sniffing toward {:?}, {} more short legs",
            h.goal, h.smell_remaining
        );
        let snapshot = rt.scripts.population_state(&[group], None).unwrap();
        let arrival = sim.game_time_ms;
        let idle = snapshot
            .lines()
            .find(|line| line.starts_with("G "))
            .unwrap()
            .split_whitespace()
            .nth(4)
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let deadline = arrival + idle * 1000;
        sim.game_time_ms += 60000;
        let bytes = sim.export_to_scop(None).to_anomaly_scop_bytes().unwrap();
        drop(rt);
        let mut rt = runtime(vfs.clone(), Some(&bytes), false);
        rt.start_cordon_planning(&vfs).unwrap();
        assert_eq!(
            rt.scripts.population_state(&[group], None).unwrap(),
            snapshot
        );
        let sim = rt.alife.as_mut().unwrap();
        let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
        for (&m, job) in &homes {
            assert_eq!(&sim.local_jobs[&m], job);
        }
        let before = sim.entities[&dog].position;
        sim.step_online_squads(0.1, ai);
        let step = dist(before, sim.entities[&dog].position);
        assert!(step > 0. && step <= 0.0801, "sniffing step {step}");
        let mut reached = BTreeSet::new();
        for _ in 0..1200 {
            sim.step_online_squads(0.1, ai);
            for (&m, job) in &homes {
                if sim.entities[&m].position
                    == ai.vertex_position(job.home.unwrap().goal.unwrap()).unwrap()
                {
                    reached.insert(m);
                }
            }
            if reached.len() == homes.len() {
                break;
            }
        }
        assert_eq!(reached.len(), homes.len());
        for _ in 0..30 {
            sim.step_online_squads(0.1, ai);
        }
        for (&m, job) in &homes {
            assert_ne!(
                sim.local_jobs[&m].home.unwrap().goal,
                job.home.unwrap().goal
            );
        }
        // A switch removes local motion until the pack is active again.
        let before = sim.local_jobs.clone();
        // The entire Cordon game graph is within the installed 825 m
        // switch-out radius of this home. Exercise level deactivation.
        sim.set_spatial_level("l02_garbage", false);
        sim.step(0.1);
        assert!(!sim.entities[&group].online);
        sim.step_online_squads(2., ai);
        assert_eq!(sim.local_jobs, before);
        sim.set_spatial_level("l01_escape", true);
        sim.move_actor_graph_vertex(smart.game_vertex_id, smart.level_vertex_id);
        sim.set_host_camera_transform(smart.position, 0., 0., [0.; 3]);
        sim.step(0.1);
        assert!(sim.entities[&group].online);
        let anchor = sim.entities[&group].position;
        for _ in 0..30 {
            sim.step_online_squads(0.1, ai);
        }
        assert!(members.iter().any(|m| sim.entities[m].position != anchor));
        let check = format!(
            "local g=alife():object({group}); assert(g.current_action==1 and g.current_target_id=={target} and g.assigned_target_id=={target}); assert(game.get_game_time():diffSec(g.stay_time)>=59); assert(SIMBOARD.smarts[{target}].population==1)"
        );
        rt.execute_script(check.as_bytes(), "@test/restored_stay")
            .unwrap();
        assert_eq!(rt.plan_cordon_squad(group, 3.).unwrap(), target);
        assert_eq!(
            rt.scripts.population_state(&[group], None).unwrap(),
            snapshot
        );
        rt.alife.as_mut().unwrap().game_time_ms = deadline - 1000;
        assert_eq!(rt.plan_cordon_squad(group, 3.).unwrap(), target);
        assert_eq!(
            rt.alife.as_ref().unwrap().squad_task(group),
            Some((target, true))
        );
        rt.alife.as_mut().unwrap().game_time_ms = deadline;
        let next = rt.plan_cordon_squad(group, 3.).unwrap();
        let sim = rt.alife.as_ref().unwrap();
        assert_eq!(sim.squad_task(group), Some((next, false)));
        assert!(members.iter().all(|id| !sim.local_jobs.contains_key(id)));
        assert_eq!(
            sim.squad_destination(group),
            Some(sim.entities[&next].game_vertex_id)
        );
        for job in homes.values() {
            let code = format!(
                "assert(not SIMBOARD.smarts[{target}].smrt.npc_by_job_section['{}'])",
                job.section
            );
            rt.execute_script(code.as_bytes(), "@test/released_home")
                .unwrap();
        }
        eprintln!("Lua completed a {idle}s stay on terrain {target} and selected {next}");
    }

    #[test]
    #[ignore = "requires stock Anomaly 1.5.2 archives"]
    fn stock_dog_encounter_resumes_lua_order() {
        pack_encounter("dog");
    }

    #[test]
    #[ignore = "requires stock Anomaly 1.5.2 archives"]
    fn stock_pseudodog_encounter() {
        pack_encounter("pseudodog");
    }

    #[test]
    #[ignore = "requires stock Anomaly 1.5.2 archives"]
    fn stock_pack_encounters() {
        for species in ["cat", "tushkano"] {
            pack_encounter(species);
        }
    }

    #[test]
    #[ignore = "requires stock Anomaly 1.5.2 archives"]
    fn stock_flesh_retreat_and_counterattack() {
        pack_encounter("flesh");
    }

    fn pack_encounter(species: &str) {
        eprintln!("Testing simulation_{species}");
        use crate::alife_manager::{CombatFrame, CombatOrder, NpcCombatAction};
        let (_overlay, vfs) =
            stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let vfs = Arc::new(vfs);
        let mut rt = runtime(vfs.clone(), None, false);
        let smarts = rt.start_cordon_planning(&vfs).unwrap();
        let origin = smarts
            .iter()
            .find(|s| s.name == "esc_smart_terrain_1_11")
            .unwrap();
        rt.execute_script(
            format!(
                "math.randomseed(152); SIMBOARD.smarts[{}].smrt.locked=true",
                origin.id
            )
            .as_bytes(),
            "@pack_origin",
        )
        .unwrap();
        let mut sim = rt.alife.take().unwrap();
        rt.establish_session_actor(&mut sim, false, None);
        rt.alife = Some(sim);
        let (group, members) = rt
            .spawn_cordon_squad(&format!("simulation_{species}"), origin)
            .unwrap();
        let leader = members[0];
        let target = rt.plan_cordon_squad(group, 3.).unwrap();
        let sim = rt.alife.as_mut().unwrap();
        let goal = sim.squad_destination(group).unwrap();
        let world = rt.world.as_ref().unwrap();
        let graph = world.level_ai.as_ref().unwrap();
        let bvh = world.cform.as_ref().unwrap().build_bvh();
        let mut workspace = Default::default();
        let actor = sim.host_actor_id.unwrap();
        // Find an unobstructed stretch of the installed AI graph.
        let (node, from, to) = graph
            .vertices
            .iter()
            .enumerate()
            .step_by(101)
            .find_map(|(i, v)| {
                let from = graph.vertex_position(i as u32)?;
                let step = graph.vertex_position(v.link(0)?)?;
                let cells = if species == "cat" { 11. } else { 8. };
                let end = [
                    from[0] + (step[0] - from[0]) * cells,
                    from[1],
                    from[2] + (step[2] - from[2]) * cells,
                ];
                let to = graph.vertex_position(graph.find_vertex_by_position(end)?)?;
                let d = [to[0] - from[0], 0., to[2] - from[2]];
                let len = d[0].hypot(d[2]);
                if len < 4.
                    || (from[1] - to[1]).abs() > 0.15
                    || bvh
                        .raycast_nearest(
                            [from[0], from[1] + 0.4, from[2]],
                            d.map(|x| x / len),
                            len,
                            false,
                        )
                        .is_some()
                {
                    return None;
                }
                Some((i as u32, from, to))
            })
            .unwrap();
        let game = sim.game_graph().unwrap();
        let level = game.vertices[origin.game_vertex_id as usize].level_id;
        let gv = game.resolve_game_vertex_from_level(level, node).unwrap().0;
        sim.move_actor_graph_vertex(gv, node);
        for &id in &members {
            let creature = sim.entities.get_mut(&id).unwrap();
            let settings = rt.inventory.item_settings.as_ref().unwrap();
            assert_eq!(
                settings.read_str(&creature.section, "species"),
                Some(species)
            );
            eprintln!("member {id} {}", creature.section);
            creature.position = from;
            creature.angle[1] = (to[0] - from[0]).atan2(to[2] - from[2]);
            creature.level_vertex_id = node;
            creature.game_vertex_id = gv;
        }
        let player = sim.entities.get_mut(&actor).unwrap();
        assert!(
            player.online,
            "session spawn must make the player targetable"
        );
        player.position = to;
        player.health = 1.;
        sim.step(0.01);
        let mut orders = Vec::new();
        let mut chased = BTreeSet::new();
        let mut winding_up = BTreeSet::new();
        let mut hit = false;
        let mut retreated = false;
        let mut saw_retreat = false;
        let mut clock_origin = 0.;
        let mut stages = BTreeSet::new();
        let mut jumped = BTreeSet::new();
        let mut airborne = BTreeSet::new();
        let jumping = matches!(species, "dog" | "cat" | "pseudodog");
        for tick in 1..=600 {
            let dt = 1. / 60.;
            let now = tick as f32 * dt - clock_origin;
            let frame = CombatFrame {
                now,
                dt,
                vfs: Some(&vfs),
                settings: rt.inventory.item_settings.as_ref().unwrap(),
                inventory: &rt.inventory,
                graph: Some(graph),
                cross: world.level_gct.as_ref(),
                bvh: &bvh,
                materials: world.gamemtl.as_ref(),
                relations: rt.scripts.relations().unwrap(),
            };
            sim.step_npc_combat(&frame, &mut workspace, &mut orders);
            let mut active = Vec::new();
            for &member in &members {
                if let Some((name, _)) = sim.monster_jump(member) {
                    if species == "dog" {
                        assert_eq!(member, leader);
                    }
                    let entity = &sim.entities[&member];
                    if stages.insert((member, name.to_owned())) {
                        eprintln!(
                            "{member} stage {name} {now} {:?} {:?}",
                            entity.position, entity.velocity
                        );
                    }
                    if matches!(name, "run_jamp_1" | "jump_ataka_02") && entity.velocity[1] > 0. {
                        airborne.insert(member);
                    }
                }
                let (action, contact) = sim.npc_combat_state(member).unwrap();
                if let Some(target) = contact {
                    assert_eq!(target.id, actor);
                    let pos = sim.entities[&member].position;
                    active.push((member, pos));
                    if species == "flesh" && member == leader && !retreated {
                        if !saw_retreat && !target.visible && action == NpcCombatAction::Search {
                            // A pack report may precede the leader's own observation.
                            continue;
                        }
                        assert_eq!(
                            action,
                            NpcCombatAction::Retreat,
                            "before the first wound {target:?}"
                        );
                        saw_retreat |= target.visible;
                        let range = |p: [f32; 3]| (p[0] - to[0]).hypot(p[2] - to[2]);
                        if range(pos) > range(from) + 0.3 {
                            eprintln!(
                                "Flesh retreated from {} to {} m before the wound",
                                range(from),
                                range(pos)
                            );
                            sim.apply_combat_damage(member, 0.1, Some((actor, to)), now);
                            retreated = true;
                        }
                    }
                    if action == NpcCombatAction::Advance && pos != from {
                        chased.insert(member);
                    }
                    if action == NpcCombatAction::Melee && orders.is_empty() {
                        winding_up.insert(member);
                    }
                }
            }
            sim.step_online_squads(dt, graph);
            for (member, pos) in active {
                assert_eq!(sim.entities[&member].position, pos);
            }
            for order in orders.drain(..) {
                if let CombatOrder::MeleeHit {
                    source,
                    victim,
                    power,
                } = order
                {
                    assert_eq!(victim, actor);
                    assert!(members.contains(&source));
                    if let Some((name, delivered)) = sim.monster_jump(source) {
                        assert!(delivered && jumped.insert(source));
                        let settings = rt.inventory.item_settings.as_ref().unwrap();
                        let section = &sim.entities[&source].section;
                        let params = settings.read_str(section, "attack_params").unwrap();
                        let key = match species {
                            "dog" => "jump_ataka_02",
                            "cat" => "jump_attack_2",
                            "pseudodog" => "run_jamp_1",
                            _ => unreachable!(),
                        };
                        eprintln!(
                            "{section} {name} jump hit {victim} at {now}s with power {power}, params {params}"
                        );
                        let pos = sim.entities[&source].position;
                        let range = (pos[0] - to[0]).hypot(pos[2] - to[2]);
                        assert!(
                            range
                                <= settings.read_f32(section, "jump_hit_trace_range", 0.)
                                    + crate::hud_weapon::ALIFE_TORSO_RADIUS
                        );
                        let line = settings.read_str(params, key).unwrap();
                        assert_eq!(
                            power,
                            line.split(',')
                                .nth(1)
                                .unwrap()
                                .trim()
                                .parse::<f32>()
                                .unwrap()
                        );
                        sim.apply_npc_melee_hit(source, victim, power, now);
                        hit = true;
                        continue;
                    }
                    assert!(chased.contains(&source) && winding_up.contains(&source));
                    // Verify the live motion against the original LTX event.
                    let (name, start, duration) = sim.monster_strike(source).unwrap();
                    let settings = rt.inventory.item_settings.as_ref().unwrap();
                    let section = &sim.entities[&source].section;
                    let params = settings.read_str(section, "attack_params").unwrap();
                    let line = settings.read_str(params, name).unwrap();
                    let values: Vec<f32> =
                        line.split(',').map(|s| s.trim().parse().unwrap()).collect();
                    assert_eq!(power, values[1]);
                    let delay = now - start - duration * values[0];
                    assert!((0. ..=dt + 1e-5).contains(&delay), "{name} delay {delay}");
                    let pos = sim.entities[&source].position;
                    let range = (0..3).map(|i| (pos[i] - to[i]).powi(2)).sum::<f32>().sqrt();
                    assert!(range <= values[10]);
                    eprintln!(
                        "{section} {name} hit {victim} at {now}s with power {power}, range {range}"
                    );
                    sim.apply_npc_melee_hit(source, victim, power, now);
                    hit = true;
                }
            }
            if retreated && clock_origin == 0. {
                // Reload in the middle of retreat. Losing the hit here
                // would leave this flesh fleeing from the player.
                let bytes = sim.export_to_scop(None).to_bytes().unwrap();
                *sim = AlifeManager::from_scop_bytes(&bytes).unwrap();
                sim.restore_game_graph(&vfs);
                sim.set_spatial_level(&world.level_dir, true);
                assert_eq!(sim.squad_destination(group), Some(goal));
                assert!(sim.entities[&leader].health < 1.);
                clock_origin = now;
                eprintln!("Reloaded wounded flesh {leader} before counterattack");
            }
            if species == "pseudodog" && airborne.contains(&leader) && hit {
                sim.entities.get_mut(&actor).unwrap().health = 0.;
            }
            if hit
                && (!jumping
                    || (jumped.contains(&leader)
                        && members.iter().all(|&id| sim.monster_jump(id).is_none())))
            {
                break;
            }
        }
        if jumping {
            assert!(
                jumped.contains(&leader) && !airborne.is_disjoint(&jumped),
                "{stages:?} {jumped:?} {from:?} {to:?}"
            );
            assert!(members.iter().all(|&id| sim.monster_jump(id).is_none()));
            for id in airborne {
                let entity = &sim.entities[&id];
                let ground = graph.vertex_position(entity.level_vertex_id).unwrap();
                assert!((entity.position[1] - ground[1]).abs() < 0.7);
                assert!(
                    stages.contains(&(
                        id,
                        if species == "dog" {
                            "jump_ataka_03"
                        } else {
                            "run_jamp_2"
                        }
                        .to_owned()
                    ))
                );
            }
        }
        assert!(
            hit && chased.contains(&leader),
            "chase={chased:?} windup={winding_up:?} hit={hit} {:?} {:?} {from:?} {to:?}",
            sim.npc_combat_state(leader),
            sim.entities[&leader].position
        );
        assert!(sim.entities[&actor].health < 1.);
        if species == "flesh" {
            assert!(saw_retreat && retreated && sim.entities[&leader].health < 1.);
        }
        assert_eq!(sim.squad_destination(group), Some(goal));
        assert_eq!(sim.squad_smart(group), Some(target));
        sim.entities.get_mut(&actor).unwrap().health = 0.;
        let before = sim.entities[&leader].position;
        sim.step_npc_combat(
            &CombatFrame {
                now: 12.,
                dt: 0.02,
                vfs: Some(&vfs),
                settings: rt.inventory.item_settings.as_ref().unwrap(),
                inventory: &rt.inventory,
                graph: Some(graph),
                cross: world.level_gct.as_ref(),
                bvh: &bvh,
                materials: world.gamemtl.as_ref(),
                relations: rt.scripts.relations().unwrap(),
            },
            &mut workspace,
            &mut orders,
        );
        assert_eq!(
            sim.npc_combat_state(leader).unwrap().0,
            NpcCombatAction::Idle
        );
        sim.step_online_squads(0.1, graph);
        assert_ne!(before, sim.entities[&leader].position);
        assert_eq!(sim.squad_smart(group), Some(target));
    }
}
