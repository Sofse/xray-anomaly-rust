//! CMonsterEnemyManager::update, dwfChooseAction and the panic run states.
use super::weapon_effectiveness::{Fighter, Victory, WeaponEffectiveness, can_win};
use super::*;
use xray_formats::ai_graph::AiSearchParams;

impl AlifeManager {
    fn fighter(&self, id: u16, position: [f32; 3], frame: &CombatFrame<'_, '_>) -> Option<Fighter> {
        let entity = self.entity(id)?;
        let creature = frame
            .settings
            .read_str(&entity.section, "ef_creature_type")?
            .trim()
            .parse()
            .ok()?;
        Some(Fighter {
            creature,
            weapon: self.observed_weapon_type(id, frame),
            health: entity.health,
            position,
        })
    }

    pub(super) fn monster_panics(
        &self,
        own: &Candidate<'_>,
        brain: &Brain,
        frame: &CombatFrame<'_, '_>,
        threshold: f32,
        has_hit: bool,
        models: Option<(&WeaponEffectiveness, &Victory)>,
    ) -> bool {
        let Some(target) = brain.target else {
            return false;
        };
        if threshold.abs() < 1e-5 || (own.species == "flesh" && has_hit) {
            return false;
        }
        let Some((guns, victory)) = models else {
            return false;
        };
        self.group_panics(own, brain, frame, threshold, guns, victory, 30., None)
            .unwrap_or_else(|| {
                brain.action == NpcCombatAction::Retreat
                    && (frame.now - target.observed_at < 15.
                        || length(delta(own.position, target.position)) < 15.)
            })
    }

    pub(super) fn stalker_panics(
        &self,
        own: &Candidate<'_>,
        brain: &Brain,
        frame: &CombatFrame<'_, '_>,
        models: Option<(&WeaponEffectiveness, &Victory)>,
        decisions: &mut BTreeMap<u16, (f32, bool)>,
        candidates: &BTreeMap<u16, Candidate<'_>>,
    ) -> bool {
        let Some((guns, victory)) = models else {
            return false;
        };
        let entity = &self.entities[&own.id];
        let specific = match entity.source_scop.as_ref().map(|s| &s.payload) {
            Some(ScopAlifePayload::Stalker(s)) => self
                .character_catalog
                .as_ref()
                .and_then(|c| c.panic_thresholds.get(&s.human.trader.specific_character))
                .copied(),
            _ => None,
        };
        let threshold = specific.unwrap_or_else(|| {
            frame
                .settings
                .read_f32(&entity.section, "panic_threshold", 0.)
        });
        if threshold.abs() < 1e-5 {
            return false;
        }
        // CStalkerPropertyEvaluatorPanic uses a group-wide two-second refresh.
        let key = own.squad.unwrap_or(own.id);
        if let Some((_, panic)) = decisions.get(&key) {
            return *panic;
        }
        let Some(panic) = self.group_panics(
            own,
            brain,
            frame,
            threshold,
            guns,
            victory,
            300.,
            Some(candidates),
        ) else {
            return false;
        };
        decisions.insert(key, (frame.now, panic));
        panic
    }

    fn group_panics(
        &self,
        own: &Candidate<'_>,
        brain: &Brain,
        frame: &CombatFrame<'_, '_>,
        threshold: f32,
        guns: &WeaponEffectiveness,
        victory: &Victory,
        radius: f32,
        engaged: Option<&BTreeMap<u16, Candidate<'_>>>,
    ) -> Option<bool> {
        // Only sample enemy equipment and health on a direct observation.
        let enemies: Vec<_> = brain
            .contacts(frame.now, monster::MEMORY)
            .filter(|c| c.visible && c.observed_at == frame.now)
            .filter_map(|c| self.fighter(c.id, c.position, frame))
            .collect();
        if enemies.is_empty() {
            return None;
        }
        let squad = own
            .squad
            .and_then(|id| Self::squad_state(self.entity(id)?))
            .map_or(&[][..], |group| group.member_ids.as_slice());
        let mut alive = 0;
        let mut members = Vec::new();
        for &id in squad
            .iter()
            .chain((!squad.contains(&own.id)).then_some(&own.id))
        {
            let Some(member) = self.entity(id).filter(|e| e.health > 0.) else {
                continue;
            };
            alive += 1;
            if member.online
                && self.entity_on_active_level(member)
                && length(delta(own.position, member.position)) < radius
                && (id == own.id
                    || member.role != EntityRole::Stalker
                    || engaged.is_none_or(|snapshot| snapshot.get(&id).is_some_and(|c| c.engaged)))
                && let Some(fighter) = self.fighter(id, member.position, frame)
            {
                members.push(fighter);
            }
        }
        if members.is_empty() || (own.species == "dog" && alive > 2) {
            return Some(false);
        }
        Some(!can_win(
            members.len(),
            enemies.len(),
            threshold,
            |member, enemy| victory.probability(guns, members[member], enemies[enemy]),
        ))
    }

    pub(super) fn panic_run(
        &self,
        id: u16,
        brain: &mut Brain,
        target: NpcContact,
        frame: &CombatFrame<'_, '_>,
        workspace: &mut AiSearchWorkspace,
    ) {
        let entity = &self.entities[&id];
        let own = entity.position;
        let keep = brain.action == NpcCombatAction::Retreat
            && brain.path.get(brain.waypoint).is_some()
            && brain
                .goal
                .and_then(|g| frame.graph?.vertex_position(g))
                .is_some_and(|p| {
                    length(delta(target.position, p)) > length(delta(target.position, own))
                });
        brain.action = NpcCombatAction::Retreat;
        if let Some(state) = &mut brain.monster {
            state.stop_attack();
        }
        if let Some(state) = &mut brain.boar {
            state.stop_attack();
        }
        if keep {
            return;
        }
        brain.path.clear();
        brain.goal = None;
        let Some(graph) = frame.graph else { return };
        let Some(here) = graph.find_vertex_by_position(own) else {
            return;
        };
        let home = self.local_jobs.get(&id).and_then(|job| {
            let center = graph.vertex_position(self.entity(job.smart)?.level_vertex_id)?;
            Some((center, job.home?.radii))
        });
        let (origin, range) = match home {
            Some((center, [_, _, outer])) if length(delta(own, center)) >= outer => (center, 0.),
            Some((center, [_, middle, outer]))
                if frame.settings.read_str(&entity.section, "species") == Some("dog") =>
            {
                (center, middle + (outer - middle) * 0.4)
            }
            _ => (own, 30.),
        };
        let away = delta(target.position, origin);
        let scale = range / length(away).max(f32::EPSILON);
        let desired = std::array::from_fn(|i| origin[i] + away[i] * scale);
        // Level vertices are ordered by XZ. Avoid a full scan for points
        // outside the navigable mesh. Use the existing restricted A*.
        if let Some(xz) = graph.quantize_xz(desired) {
            let index = graph.vertices.partition_point(|v| v.xz < xz);
            if graph.vertices.get(index).is_some_and(|v| v.xz == xz)
                && let Some(goal) = graph.find_vertex_by_position(desired)
            {
                self.set_combat_path(id, brain, graph, here, goal, workspace);
                if brain.path.len() > 1 {
                    return;
                }
            }
        }
        // Prefer a reachable cell near the projected point when the ray
        // ends off mesh. The restricted search still checks every link.
        let zones = self.movement_zones(entity);
        let params = AiSearchParams {
            max_range: 30.,
            max_iteration_count: 6000,
            ..Default::default()
        };
        let mut best = length(delta(own, desired));
        let mut goal = None;
        for (node, _) in graph.flood_level(here, &params, None, workspace) {
            let Some(pos) = graph.vertex_position(node) else {
                continue;
            };
            let d = length(delta(pos, desired));
            if d < best && spatial::cell_allowed(graph, &zones, node, pos) {
                best = d;
                goal = Some(node);
            }
        }
        if let Some(goal) = goal {
            self.set_combat_path(id, brain, graph, here, goal, workspace);
        }
    }
}

// CStateManagerDog and CMonsterSquad keep the whole pack alert for 8 s.
// An unassigned home accepts all positions, as in CMonsterHome::at_home.
pub(super) fn dog_defends(
    alerts: &mut BTreeMap<u16, f32>,
    pack: u16,
    own: [f32; 3],
    threat: [f32; 3],
    home: Option<([f32; 3], [f32; 3])>,
    hit: bool,
    now: f32,
) -> bool {
    let Some((center, [inner, middle, _])) = home else {
        return true;
    };
    let distance = length(delta(center, threat));
    if hit || distance < inner || length(delta(own, threat)) < 6. {
        alerts.insert(pack, now + 8.);
    }
    distance < middle || alerts.get(&pack).is_some_and(|end| now < *end)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dog_pack_defends_home_and_shares_an_eight_second_alert() {
        let home = Some(([0.; 3], [10., 33., 75.]));
        let mut alerts = BTreeMap::new();
        let mut reacts = |pack, x, enemy, hit, now| {
            dog_defends(
                &mut alerts,
                pack,
                [x, 0., 0.],
                [enemy, 0., 0.],
                home,
                hit,
                now,
            )
        };
        assert!(reacts(1, 0., 32., false, 0.));
        assert!(!reacts(1, 27., 33., false, 0.));
        assert!(reacts(1, 29., 34., false, 1.));
        assert!(!reacts(2, 0., 40., false, 2.));
        assert!(reacts(1, 0., 40., false, 8.999));
        assert!(!reacts(1, 0., 40., false, 9.));
        assert!(reacts(1, 0., 40., true, 10.));
        assert!(reacts(1, 0., 40., false, 17.));
        assert!(reacts(1, 0., 9., false, 18.));
        assert!(reacts(1, 0., 40., false, 25.));
    }
}
