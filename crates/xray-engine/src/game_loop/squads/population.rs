//! Session-owned scheduling for Cordon simulation squads.
use super::*;
use crate::alife_manager::cordon::CordonSmart;
use xray_vfs::VirtualFileSystem;

const RETRY_MS: u64 = 10_000;

pub(super) const POPULATION_CHUNK: u32 = u32::from_le_bytes(*b"CP01");

#[derive(Default)]
pub(in crate::game_loop) struct CordonPopulation {
    smarts: BTreeMap<u16, CordonSmart>,
    groups: BTreeSet<u16>,
    pub(super) retry: BTreeMap<u16, u64>,
    next_update: u64,
    next_respawn: u64,
}

impl EngineRuntime {
    pub(in crate::game_loop) fn activate_cordon_population(
        &mut self,
        vfs: &VirtualFileSystem,
        new_game: bool,
    ) {
        if self.cordon_population.is_some()
            || self.network.as_ref().is_some_and(|n| !n.is_host())
            || !self.scripts.has_factory_class("ON_OFF_S")
            || self.inventory.item_settings.is_none()
            || !self.world.as_ref().is_some_and(|w| {
                canonical_level_name(&w.level_dir) == "l01_escape" && w.level_ai.is_some()
            })
            || !self
                .alife
                .as_ref()
                .is_some_and(|s| s.host_actor().is_some() && s.game_graph().is_some())
        {
            return;
        }
        if let Err(e) = self.load_cordon_population(vfs, new_game) {
            eprintln!("[alife] Cordon population: {e}");
        }
    }

    fn load_cordon_population(
        &mut self,
        vfs: &VirtualFileSystem,
        new_game: bool,
    ) -> Result<(), ScriptError> {
        let smarts = self.start_cordon_planning(vfs)?;
        let mut population = CordonPopulation {
            smarts: smarts.into_iter().map(|s| (s.id, s)).collect(),
            groups: self.script_squads.keys().copied().collect(),
            ..Default::default()
        };
        self.scripts.execute(
            b"debug.getregistry()['xray.alife.planning'].prepare_population()",
            "@xray/prepare_population.lua",
        )?;
        let saved = self
            .alife
            .as_ref()
            .unwrap()
            .extra_chunks
            .iter()
            .find(|(tag, _)| *tag == POPULATION_CHUNK)
            .and_then(|(_, bytes)| std::str::from_utf8(bytes).ok());
        if let Some(data) = saved {
            let now = self.alife.as_ref().unwrap().game_time_ms;
            if let Some((update, respawn)) = data
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("N ")?.split_once(' '))
            {
                population.next_update = update
                    .parse::<u64>()
                    .unwrap_or(0)
                    .min(now.saturating_add(1000));
                population.next_respawn = respawn
                    .parse::<u64>()
                    .unwrap_or(0)
                    .min(now.saturating_add(10000));
            }
            // The Lua snapshot ignores R records. Older saves have none.
            for line in data.lines().filter_map(|line| line.strip_prefix("R ")) {
                let Some((id, due)) = line.split_once(' ') else {
                    continue;
                };
                if let (Ok(id), Ok(due)) = (id.parse::<u16>(), due.parse::<u64>())
                    && population.groups.contains(&id)
                    && due > now
                {
                    population
                        .retry
                        .insert(id, due.min(now.saturating_add(RETRY_MS)));
                }
            }
            self.scripts.population_state(
                &population.groups.iter().copied().collect::<Vec<_>>(),
                Some(data),
            )?;
        } else if new_game {
            for (origin, section) in self.scripts.initial_squads(
                self.alife
                    .as_ref()
                    .and_then(|s| s.new_game_spawns())
                    .ok_or_else(|| squad_error("no spawn archive"))?,
            )? {
                if let Err(e) = self.create_population_group(&mut population, origin, &section) {
                    eprintln!("[alife] {section} at {origin}: {e}");
                }
            }
        }
        self.cordon_population = Some(population);
        self.tick_cordon_population();
        Ok(())
    }

    fn create_population_group(
        &mut self,
        population: &mut CordonPopulation,
        origin: u16,
        section: &str,
    ) -> Result<u16, ScriptError> {
        let smart = population
            .smarts
            .get(&origin)
            .ok_or_else(|| squad_error("unknown spawn terrain"))?;
        let (id, members) = self.spawn_cordon_squad(section, smart)?;
        if let Err(e) = self.scripts.execute(
            format!("debug.getregistry()['xray.alife.planning'].created({id},{origin})").as_bytes(),
            "@xray/population.lua",
        ) {
            self.remove_scripted_squad(id)?;
            for m in members {
                self.release_member_inventory(m)?;
                self.scripts.destroy_server_object(m)?;
                self.alife
                    .as_mut()
                    .unwrap()
                    .remove_constructed_server_entity(m, 0)
                    .map_err(|e| squad_error(format!("{e:?}")))?;
            }
            return Err(e);
        }
        population.groups.insert(id);
        Ok(id)
    }

    pub(in crate::game_loop) fn tick_cordon_population(&mut self) {
        let Some(sim) = self.alife.as_ref() else {
            return;
        };
        let now = sim.game_time_ms;
        let Some(pop) = self.cordon_population.as_ref() else {
            return;
        };
        if self
            .world
            .as_ref()
            .is_none_or(|w| canonical_level_name(&w.level_dir) != "l01_escape")
            || self.network.as_ref().is_some_and(|n| !n.is_host())
        {
            return;
        }
        let due = now >= pop.next_update;
        self.refresh_post_looks();
        if !due {
            return;
        }
        let mut pop = self.cordon_population.take().unwrap();
        pop.next_update = now.saturating_add(1000);
        self.refresh_script_squads();
        if now >= pop.next_respawn {
            pop.next_respawn = now.saturating_add(10000);
            if let Err(e) = self.respawn_population(&mut pop) {
                eprintln!("[alife] respawn: {e}");
            }
        }
        for id in pop.groups.clone() {
            let Some(snapshot) = self.script_squads.get(&id) else {
                pop.groups.remove(&id);
                continue;
            };
            let Some(leader) = snapshot.members.iter().min() else {
                if let Err(e) = self.remove_scripted_squad(id) {
                    eprintln!("[alife] remove {id}: {e}");
                }
                pop.groups.remove(&id);
                continue;
            };
            if pop.retry.get(&id).is_some_and(|&retry| now < retry) {
                continue;
            }
            pop.retry.remove(&id);
            let Some(member) = self.alife.as_ref().and_then(|m| m.entity(*leader)) else {
                continue;
            };
            let Some(cfg) = self.inventory.item_settings.as_ref() else {
                continue;
            };
            let speed = cfg.read_f32(
                &member.section,
                "current_level_going_speed",
                cfg.read_f32(&member.section, "going_speed", 0.),
            );
            if let Err(e) = self.update_cordon_order(id, speed) {
                pop.retry.insert(id, now.saturating_add(RETRY_MS));
                if e.source != "sim_board.get_squad_target" {
                    eprintln!("[alife] group {id}: {e}");
                }
            }
        }
        let ids = pop.groups.iter().copied().collect::<Vec<_>>();
        match self.scripts.population_state(&ids, None) {
            Ok(data) => {
                let chunks = &mut self.alife.as_mut().unwrap().extra_chunks;
                chunks.retain(|(tag, _)| *tag != POPULATION_CHUNK && *tag != planning::STAY_CHUNK);
                use std::fmt::Write;
                let mut records = format!("N {} {}\n", pop.next_update, pop.next_respawn);
                pop.retry
                    .retain(|id, due| pop.groups.contains(id) && *due > now);
                for (id, due) in &pop.retry {
                    writeln!(records, "R {id} {due}").unwrap();
                }
                records.push_str(&data);
                chunks.push((POPULATION_CHUNK, records.into_bytes()));
            }
            Err(e) => eprintln!("[alife] population state: {e}"),
        }
        self.cordon_population = Some(pop);
    }

    fn respawn_population(&mut self, pop: &mut CordonPopulation) -> Result<(), ScriptError> {
        let sim = self.alife.as_ref().unwrap();
        planning::sync_clock(&mut self.scripts, sim)?;
        let actor = sim
            .host_actor()
            .ok_or_else(|| squad_error("no actor"))?
            .position;
        let mut created = None;
        while let Some((origin, section)) = self.scripts.next_respawn(actor, created)? {
            let id = self.create_population_group(pop, origin, &section)?;
            created = Some(id);
        }
        Ok(())
    }
}
