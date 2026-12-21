//! Local squad motion on the directed level.ai links. Only the order is saved.
//! Paths are rebuilt on demand after load, a switch or an external displacement.
use super::*;
use std::sync::Arc;
use xray_formats::ai_graph::{AiSearchParams, AiSearchWorkspace, LevelGraph};
use xray_formats::spawns::PatrolPath;

#[derive(Debug, Clone, Default)]
pub(super) struct OnlineRoutes {
    workspace: AiSearchWorkspace,
    paths: BTreeMap<u16, Route>,
    // Client movement requests are local to the current level and lifetime.
    pub(super) destinations: BTreeMap<u16, lua_navigation::Destination>,
    patrol_seed: u32,
    expired: BTreeSet<u16>,
}

impl OnlineRoutes {
    pub(super) fn retire(&mut self, id: u16) {
        self.paths.remove(&id);
        self.destinations.remove(&id);
        self.expired.remove(&id);
    }

    pub(super) fn walking(&self, id: u16) -> bool {
        self.paths.get(&id).is_some_and(|route| route.moved)
    }
}

#[derive(Debug, Clone)]
struct Route {
    group: u16,
    goal: u32,
    guid: [u64; 2],
    position: [f32; 3],
    nodes: Arc<[u32]>,
    next: usize,
    delay: f32,
    retry: f32,
    moved: bool,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

// Edges refer to vertex IDs, whereas a job stores a point array index.
fn next_point(path: &PatrolPath, current: usize, seed: &mut u32) -> Option<usize> {
    let from = path.points.get(current)?.vertex_id;
    let edges = || {
        path.outgoing_edges(from).filter_map(|edge| {
            let weight = edge.probability;
            if !weight.is_finite() || weight <= 0. {
                return None;
            }
            let index = path.points.iter().position(|p| p.vertex_id == edge.to)?;
            Some((index, weight as f64))
        })
    };
    let total: f64 = edges().map(|(_, weight)| weight).sum();
    if total == 0. {
        return None;
    }
    // xrCore CRandom, independent of character and script rolls.
    let mut draw = f64::from(super::rand_i(seed)) / 32768. * total;
    for (index, weight) in edges() {
        if draw < weight {
            return Some(index);
        }
        draw -= weight;
    }
    None
}

fn nearby_node(ai: &LevelGraph, position: [f32; 3]) -> Option<u32> {
    ai.find_vertex_by_position(position)
        .or_else(|| ai.nearest_vertex(position))
        .filter(|&v| {
            ai.vertex_position(v)
                .is_some_and(|p| distance(p, position) <= ai.header.cell_size * 2.)
        })
}

// Keep the fast, unrestricted search when no zones apply. Otherwise use
// the same cell predicate as combat and script queries during A* expansion.
fn path(
    ai: &LevelGraph,
    start: u32,
    goal: u32,
    workspace: &mut AiSearchWorkspace,
    zones: &[SpatialZone<'_>],
) -> Option<Arc<[u32]>> {
    let params = AiSearchParams {
        max_visited_node_count: ai.header.vertex_count,
        ..Default::default()
    };
    let route = if zones.is_empty() {
        ai.find_path_astar_with_workspace(start, goal, &params, None, workspace)?
    } else {
        ai.find_path_astar_restricted_nodes(start, goal, &params, workspace, |node, pos| {
            spatial::cell_allowed(ai, zones, node, pos)
        })?
    };
    Some(route.path.into())
}

impl MonsterHome {
    fn draw(&mut self) -> f32 {
        super::rand_i(&mut self.seed) as f32 / 32768.
    }

    // CStateGroupRestIdle::setup_substates rolls once per destination.
    // A normal short walk starts a sequence of four to six sniffing legs.
    fn start_leg(&mut self, length: f32) {
        if self.smelling_speed.is_none() || length > 8. {
            self.smelling = false;
            self.smell_remaining = 0;
        } else if self.smell_remaining > 0 {
            self.smell_remaining -= 1;
            self.smelling = true;
        } else {
            self.smelling = self.draw() < 0.5;
            let count = 4 + (self.draw() * 3.) as u8;
            self.smell_remaining = if self.smelling { 0 } else { count };
        }
    }

    pub(super) fn walk(&self, health: f32) -> (HomeWalk, f32) {
        // CDog replaces only eAnimWalkFwd when damaged.
        if self.smelling
            && let Some(speed) = self.smelling_speed
        {
            return (HomeWalk::Smelling, speed);
        }
        if let Some((threshold, speed)) = self.injured
            && health < threshold
        {
            return (HomeWalk::Injured, speed);
        }
        (HomeWalk::Normal, self.speed)
    }

    // CMonsterHome::get_place_in_mid_home and CStateGroupRestIdle.
    // Probe the sorted AI columns without doing a full scan for missing cells.
    fn choose(
        &mut self,
        ai: &LevelGraph,
        centre: [f32; 3],
        member: &LiveAlifeEntity,
        reserved: &BTreeSet<u32>,
        zones: &[SpatialZone<'_>],
    ) -> Option<u32> {
        let [inner, mid, _] = self.radii;
        let d = distance(member.position, centre);
        let forward = d > inner && d <= mid;
        let stride = 7. + (3. * self.draw()).floor();
        for n in 0..16 {
            let (origin, angle, radius) = if forward && n < 11 {
                let turn = if n < 5 {
                    (self.draw() - 0.5) * std::f32::consts::FRAC_PI_2
                } else {
                    (if self.draw() < 0.5 { -1. } else { 1. })
                        * (45. + 15. * self.draw()).to_radians()
                };
                (member.position, member.angle[1] + turn, stride)
            } else {
                let (lo, hi) = if forward || n >= 5 {
                    (1., inner)
                } else {
                    (inner, mid)
                };
                (
                    centre,
                    self.draw() * std::f32::consts::TAU,
                    lo + (hi - lo) * self.draw(),
                )
            };
            let pos = [
                origin[0] + radius * angle.sin(),
                origin[1],
                origin[2] + radius * angle.cos(),
            ];
            let Some(xz) = ai.quantize_xz(pos) else {
                continue;
            };
            let first = ai.vertices.partition_point(|v| v.xz < xz);
            let Some(node) = ai.vertices[first..]
                .iter()
                .take_while(|v| v.xz == xz)
                .enumerate()
                .map(|(i, _)| (i + first) as u32)
                .min_by(|&a, &b| {
                    let dy = |i| (ai.vertex_position(i).unwrap()[1] - pos[1]).abs();
                    dy(a).total_cmp(&dy(b))
                })
            else {
                continue;
            };
            let at = ai.vertex_position(node)?;
            if distance(at, centre) <= mid
                && node != member.level_vertex_id
                && !reserved.contains(&node)
                && spatial::cell_allowed(ai, zones, node, at)
            {
                return Some(node);
            }
        }
        None
    }
}

impl Route {
    fn prepare(
        old: Option<Self>,
        group: u16,
        goal: u32,
        ai: &LevelGraph,
        position: [f32; 3],
        dt: f32,
        search: impl FnOnce(u32) -> Option<Arc<[u32]>>,
    ) -> Self {
        let mut route = old
            .filter(|r| {
                r.group == group
                    && r.goal == goal
                    && r.guid == ai.header.guid
                    && r.position == position
            })
            .unwrap_or_else(|| Self {
                group,
                goal,
                guid: ai.header.guid,
                position,
                nodes: Arc::from([]),
                next: 0,
                delay: 0.,
                retry: 0.,
                moved: false,
            });
        if route.nodes.is_empty() {
            route.retry -= dt;
            if route.retry <= 0. {
                route.retry = 2.;
                // Offline travel can leave the level vertex far behind the actual position.
                if let Some(nodes) = nearby_node(ai, position).and_then(search) {
                    route.nodes = nodes;
                }
            }
        }
        route
    }

    fn walk(
        &mut self,
        ai: &LevelGraph,
        zones: &[SpatialZone<'_>],
        mut budget: f32,
        rank: usize,
        endpoint: Option<[f32; 3]>,
    ) -> Option<(u32, bool)> {
        let delay = budget.min(self.delay);
        budget -= delay;
        self.delay -= delay;
        // Keep followers in a column behind the commander at the destination.
        let end = self.nodes.len().saturating_sub(rank * 2).max(1);
        // A post can lie off-centre inside the final AI cell.
        while budget > 0. {
            let target = if self.next < end {
                let node = self.nodes[self.next];
                let center = ai.vertex_position(node)?;
                if !spatial::cell_allowed(ai, zones, node, center) {
                    return None;
                }
                center
            } else if let Some(point) = endpoint {
                if !spatial::default_destination_allowed(zones, point) {
                    return None;
                }
                point
            } else {
                break;
            };
            let length = distance(target, self.position);
            let stop = if budget >= length {
                target
            } else {
                std::array::from_fn(|i| {
                    self.position[i] + (target[i] - self.position[i]) * (budget / length)
                })
            };
            if stop != target && !spatial::default_destination_allowed(zones, stop) {
                return None;
            }
            self.position = stop;
            if budget < length || self.next >= end {
                break;
            }
            self.next += 1;
            budget -= length;
        }
        let current = self.nodes[self.next.saturating_sub(1)];
        let node = if self.next < end
            && ai.vertex_contains_xz(self.nodes[self.next], self.position[0], self.position[2])
        {
            self.nodes[self.next]
        } else {
            current
        };
        Some((
            node,
            self.next >= end && endpoint.is_none_or(|p| self.position == p),
        ))
    }
}

impl AlifeManager {
    pub(crate) fn take_expired_looks(&mut self) -> BTreeSet<u16> {
        std::mem::take(&mut self.online_routes.expired)
    }

    // A completed wait on a through route resumes movement. A terminal
    // vertex instead invokes the standing callback again.
    pub(crate) fn advance_patrol(&mut self, id: u16) -> bool {
        let Some(job) = self.local_jobs.get_mut(&id) else {
            return false;
        };
        let Some(path) = self.patrol_paths.get(&job.path) else {
            return false;
        };
        let Some(point) = next_point(path, job.point, &mut self.online_routes.patrol_seed) else {
            return false;
        };
        job.point = point;
        job.look = None;
        job.look_remaining = None;
        job.posture = None;
        true
    }

    /// (walking, weapon posture) for free movement outside combat.
    pub(crate) fn stalker_gait(&self, id: u16) -> Option<(bool, xray_script::WeaponPosture)> {
        let member = self.entity(id)?;
        if member.role != EntityRole::Stalker
            || !member.online
            || member.health <= 0.
            || member.velocity != [0.; 3]
            || self
                .npc_combat_state(id)
                .is_some_and(|(action, target)| action != NpcCombatAction::Idle || target.is_some())
        {
            return None;
        }
        if let Some(d) = self.camp.leaving.get(&id) {
            return Some((false, d.posture));
        }
        if self.online_routes.walking(id) {
            return Some((true, xray_script::WeaponPosture::InHand));
        }
        let job = self.local_jobs.get(&id)?;
        if let Some(a) = &job.animpoint
            && member.position != self.entity(a.cover)?.position
        {
            return None;
        }
        Some((false, job.posture?))
    }

    /// Advance active online orders after ALife has decided online/offline
    /// status. Never integrate velocity here: the ordinary step already did.
    pub fn step_online_squads(&mut self, dt: f32, ai: &LevelGraph) {
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        let remaining = self.step_camp_departures(dt);
        let available = |id: u16| remaining.get(&id).copied().unwrap_or(dt);
        let mut cache = std::mem::take(&mut self.online_routes);
        let mut old = std::mem::take(&mut cache.paths);
        let mut moves = Vec::new();
        let mut groups = Vec::new();
        // Spatial shapes are stable until the buffered moves are committed.
        // Resolve individual lists against one snapshot per navigation tick.
        let all_zones = std::cell::OnceCell::new();
        let defaults = std::cell::OnceCell::new();
        let restrictions = |member: &LiveAlifeEntity| {
            let all = all_zones.get_or_init(|| self.spatial_zones().collect::<Vec<_>>());
            let resolve = || self.resolve_zones(member, all.iter().copied());
            if member.movement_restrictions().is_some() {
                std::borrow::Cow::Owned(resolve())
            } else {
                std::borrow::Cow::Borrowed(defaults.get_or_init(resolve).as_slice())
            }
        };
        let mut unavailable = BTreeSet::new();
        // Combat temporarily owns movement. A Lua order overrides ordinary
        // travel and patrol for this member only, preserving both assignments.
        let mut directed = BTreeSet::new();
        for (id, order) in std::mem::take(&mut cache.destinations) {
            let goal = order.node;
            let Some(m) = self.moving_client(id) else {
                continue;
            };
            if order.guid != ai.header.guid || m.role != EntityRole::Stalker {
                continue;
            }
            let Some(endpoint) = ai.vertex_position(goal) else {
                continue;
            };
            let dt = available(id);
            if dt == 0.
                || m.velocity != [0.; 3]
                || self.combat.pending_contact(id)
                || self.npc_combat_state(id).is_some_and(|(action, target)| {
                    action != NpcCombatAction::Idle || target.is_some()
                })
            {
                cache.destinations.insert(id, order);
                directed.insert(id);
                continue;
            }
            let personal = restrictions(m);
            if !spatial::cell_allowed(ai, &personal, goal, endpoint) {
                continue;
            }
            let mut route = Route::prepare(
                old.remove(&id),
                u16::MAX,
                goal,
                ai,
                m.position,
                dt,
                |start| path(ai, start, goal, &mut cache.workspace, &personal),
            );
            if route.nodes.is_empty() {
                continue;
            }
            directed.insert(id);
            let Some((node, done)) = route.walk(ai, &personal, dt * order.speed, 0, None) else {
                // A new obstruction invalidated this path. Replan next tick.
                cache.destinations.insert(id, order);
                continue;
            };
            route.moved = route.position != m.position;
            let game = self
                .resolve_local_game_vertex(node)
                .unwrap_or(m.game_vertex_id);
            if route.moved || node != m.level_vertex_id || game != m.game_vertex_id {
                moves.push((id, route.position, node, game));
            }
            if !done {
                cache.destinations.insert(id, order);
            }
            cache.paths.insert(id, route);
        }
        unavailable.extend(directed.iter().copied());
        for (&group, order) in &self.squad_sim.groups {
            if !self.local_jobs.is_empty()
                && let Some(g) = self.entity(group)
                && (order.is_some() || !g.online || !self.entity_on_active_level(g))
                && let Some(state) = Self::squad_state(g)
            {
                unavailable.extend(state.member_ids.iter().copied());
            }
            let Some(order) = order else { continue };
            let Some(g) = self
                .entity(group)
                .filter(|g| g.online && self.entity_on_active_level(g))
            else {
                continue;
            };
            let Some(game) = self.game_graph() else {
                continue;
            };
            let Some(destination) = game.vertices.get(order.goal as usize) else {
                continue;
            };
            let level = destination.level_id;
            if game
                .vertices
                .get(g.game_vertex_id as usize)
                .is_none_or(|v| v.level_id != level)
            {
                continue;
            }
            if let Some(table) = game.cross_table_for_level(level)
                && table.header.level_guid != ai.header.guid
            {
                continue;
            }
            let goal = self
                .squad_smart(group)
                .and_then(|id| self.entity(id))
                .filter(|s| s.role == EntityRole::SmartTerrain && s.game_vertex_id == order.goal)
                .map_or(destination.level_vertex_id, |s| s.level_vertex_id);
            let Some(state) = Self::squad_state(g) else {
                continue;
            };
            let mut ids = state.member_ids.clone();
            ids.sort_unstable();
            let Some(&leader) = ids.first() else { continue };
            let mut shared = BTreeMap::new();
            let mut arrived = true;
            for (rank, id) in ids.into_iter().enumerate() {
                let dt = available(id);
                if dt == 0. || directed.contains(&id) {
                    arrived = false;
                    continue;
                }
                let Some(m) = self.entity(id).filter(|m| {
                    m.online
                        && matches!(m.role, EntityRole::Stalker | EntityRole::Mutant)
                        && m.health > 0.
                        && self.entity_on_active_level(m)
                        && m.velocity == [0.; 3]
                        && !self.combat.pending_contact(id)
                        && self
                            .npc_combat_state(id)
                            .is_none_or(|(_, target)| target.is_none())
                }) else {
                    arrived = false;
                    continue;
                };
                let resolved = restrictions(m);
                let zones = resolved.as_ref();
                let mut fresh = false;
                let mut route =
                    Route::prepare(old.remove(&id), group, goal, ai, m.position, dt, |start| {
                        fresh = true;
                        if m.movement_restrictions().is_some() {
                            return path(ai, start, goal, &mut cache.workspace, zones);
                        }
                        shared
                            .entry(start)
                            .or_insert_with(|| path(ai, start, goal, &mut cache.workspace, zones))
                            .clone()
                    });
                if route.nodes.is_empty() {
                    cache.paths.insert(id, route);
                    arrived = false;
                    continue;
                }
                if fresh {
                    route.delay = rank as f32 * ai.header.cell_size * 2.;
                }
                let Some((node, done)) = route.walk(ai, zones, dt * order.speed, rank, None) else {
                    arrived = false;
                    continue;
                };
                route.moved = route.position != m.position;
                arrived &= done;
                let vertex = if node == goal {
                    order.goal
                } else {
                    game.resolve_game_vertex_from_level(level, node)
                        .map(|p| p.0)
                        .or_else(|| {
                            game.nearest_vertex_on_level(level, route.position)
                                .map(|p| p.0)
                        })
                        .unwrap_or(m.game_vertex_id)
                };
                if route.position != m.position
                    || node != m.level_vertex_id
                    || vertex != m.game_vertex_id
                {
                    moves.push((id, route.position, node, vertex));
                }
                cache.paths.insert(id, route);
            }
            groups.push((group, leader, arrived));
        }
        // Jobs belong to individual residents. They must never steer the
        // abstract squad or override a travel order, even a blocked one.

        let mut facing = Vec::new();
        let mut waiting = Vec::new();
        let mut camp_clocks = Vec::new();
        let mut homes = Vec::new();
        let mut reserved = self
            .local_jobs
            .values()
            .filter_map(|j| j.home?.goal)
            .collect::<BTreeSet<_>>();
        cache.expired.clear();
        for (&id, job) in &self.local_jobs {
            let dt = available(id);
            if dt == 0.
                || unavailable.contains(&id)
                || self.combat.pending_contact(id)
                || self.npc_combat_state(id).is_some_and(|(action, target)| {
                    action != NpcCombatAction::Idle || target.is_some()
                })
            {
                continue;
            }
            let Some(m) = self.entity(id).filter(|m| {
                m.online
                    && matches!(m.role, EntityRole::Stalker | EntityRole::Mutant)
                    && m.health > 0.
                    && m.velocity == [0.; 3]
                    && self.entity_on_active_level(m)
            }) else {
                continue;
            };
            let monster = match m.source_scop.as_ref().map(|p| &p.payload) {
                Some(ScopAlifePayload::Stalker(s)) if job.home.is_none() => &s.human.monster,
                Some(ScopAlifePayload::Mutant(s)) if job.home.is_some() => &s.monster,
                _ => continue,
            };
            if monster.smart_terrain_id != job.smart || !monster.task_reached {
                continue;
            }
            if let Some(mut home) = job.home {
                let Some(smart) = self.entity(job.smart) else {
                    continue;
                };
                let Some(centre) = ai.vertex_position(smart.level_vertex_id) else {
                    continue;
                };
                let Some(game) = self.game_graph() else {
                    continue;
                };
                let Some(anchor) = game.vertices.get(smart.game_vertex_id as usize) else {
                    continue;
                };
                let level = anchor.level_id;
                if home.speed <= 0.
                    || game
                        .vertices
                        .get(m.game_vertex_id as usize)
                        .is_none_or(|v| v.level_id != level)
                    || game
                        .cross_table_for_level(level)
                        .is_some_and(|t| t.header.level_guid != ai.header.guid)
                {
                    continue;
                }
                let zones = &*restrictions(m);
                let delta =
                    std::time::Duration::try_from_secs_f32(dt).unwrap_or(std::time::Duration::MAX);
                let budget = delta.saturating_sub(home.pause);
                home.pause = home.pause.saturating_sub(delta);
                if budget.is_zero() {
                    homes.push((id, home));
                    continue;
                }
                if home.goal.is_some_and(|g| {
                    ai.vertex_position(g)
                        .is_none_or(|pos| distance(pos, centre) > home.radii[1])
                }) {
                    home.goal = None;
                }
                if home.goal.is_none() {
                    home.goal = home.choose(ai, centre, m, &reserved, zones);
                    if let Some(pos) = home.goal.and_then(|node| ai.vertex_position(node)) {
                        home.start_leg(distance(m.position, pos));
                    }
                }
                let Some(goal) = home.goal else {
                    home.pause = std::time::Duration::from_secs(1);
                    homes.push((id, home));
                    continue;
                };
                reserved.insert(goal);
                let mut route = Route::prepare(
                    old.remove(&id),
                    job.smart,
                    goal,
                    ai,
                    m.position,
                    dt,
                    |start| path(ai, start, goal, &mut cache.workspace, zones),
                );
                let endpoint = ai.vertex_position(goal);
                if route.nodes.len() == 1 {
                    route.next = 1;
                }
                if !route.nodes.is_empty()
                    && let Some((node, done)) = route.walk(
                        ai,
                        zones,
                        budget.as_secs_f32() * home.walk(m.health).1,
                        0,
                        endpoint,
                    )
                {
                    route.moved = route.position != m.position;
                    let gv = game
                        .resolve_game_vertex_from_level(level, node)
                        .map_or(m.game_vertex_id, |p| p.0);
                    if route.moved || node != m.level_vertex_id || gv != m.game_vertex_id {
                        moves.push((id, route.position, node, gv));
                    }
                    if done {
                        home.goal = None;
                        home.pause = std::time::Duration::from_secs(1);
                    }
                    cache.paths.insert(id, route);
                } else {
                    home.goal = None;
                    home.pause = std::time::Duration::from_secs(2);
                }
                homes.push((id, home));
                continue;
            }
            let patrol = self.patrol_paths.get(&job.path);
            let cover = job
                .animpoint
                .as_ref()
                .and_then(|a| self.entity(a.cover))
                .filter(|e| e.role == EntityRole::SmartCover);
            let (pos, level_id, game_id) = if let Some(c) = cover {
                (c.position, c.level_vertex_id, c.game_vertex_id)
            } else if let Some(point) = patrol.and_then(|p| p.points.get(job.point)) {
                (point.pos, point.level_vertex_id, point.game_vertex_id)
            } else {
                continue;
            };
            let Some(game) = self.game_graph() else {
                continue;
            };
            let Some(member_vertex) = game.vertices.get(m.game_vertex_id as usize) else {
                continue;
            };
            let level = member_vertex.level_id;
            let destination = game.vertices.get(game_id as usize);
            if destination.is_some_and(|v| v.level_id != level)
                || game
                    .cross_table_for_level(level)
                    .is_some_and(|t| t.header.level_guid != ai.header.guid)
                || !pos.iter().all(|n| n.is_finite())
            {
                continue;
            }
            let Some(goal) = Some(level_id)
                .filter(|&v| {
                    ai.vertex_position(v)
                        .is_some_and(|p| distance(p, pos) <= ai.header.cell_size * 2.)
                })
                .or_else(|| nearby_node(ai, pos))
            else {
                continue;
            };
            let endpoint = ai.vertex_contains_xz(goal, pos[0], pos[2]).then_some(pos);
            let zones = &*restrictions(m);
            let mut route = Route::prepare(
                old.remove(&id),
                job.smart,
                goal,
                ai,
                m.position,
                dt,
                |start| path(ai, start, goal, &mut cache.workspace, zones),
            );
            if route.nodes.is_empty() {
                cache.paths.insert(id, route);
                continue;
            }
            if route.nodes.len() == 1 && endpoint.is_some() {
                route.next = 1;
            }
            let Some((node, done)) = route.walk(ai, zones, dt * 1.4, 0, endpoint) else {
                continue;
            };
            route.moved = route.position != m.position;
            let vertex = if node == goal && destination.is_some() {
                game_id
            } else {
                game.resolve_game_vertex_from_level(level, node)
                    .map(|p| p.0)
                    .or_else(|| {
                        game.nearest_vertex_on_level(level, route.position)
                            .map(|p| p.0)
                    })
                    .unwrap_or(m.game_vertex_id)
            };
            if route.moved || node != m.level_vertex_id || vertex != m.game_vertex_id {
                moves.push((id, route.position, node, vertex));
            }
            if done && !route.moved && job.look_remaining.is_some() {
                waiting.push(id);
            }
            if done
                && let Some((name, index)) = &job.look
                && let Some(target) = self
                    .patrol_paths
                    .get(name)
                    .and_then(|p| p.points.get(*index))
            {
                let dx = target.pos[0] - route.position[0];
                let dz = target.pos[2] - route.position[2];
                if dx.hypot(dz) > f32::EPSILON {
                    facing.push((id, dx.atan2(dz)));
                }
            }
            if cover.is_some() {
                camp_clocks.push((id, done && !route.moved && route.position == pos));
            }
            if done && let Some(c) = cover {
                // xr_animpoint angle_to_direction uses Fvector::setHP.
                facing.push((id, -c.angle[1]));
            }
            // Defer the stop roll until actual arrival. Lua gets one
            // callback before a directed edge can be selected.
            if done
                && job.look.is_none()
                && job.look_remaining.is_none()
                && patrol.is_some_and(|p| p.points.len() > 1)
            {
                cache.expired.insert(id);
            }
            cache.paths.insert(id, route);
        }
        let elapsed = |id| {
            std::time::Duration::try_from_secs_f32(available(id))
                .unwrap_or(std::time::Duration::MAX)
        };
        // This clock also runs for off-camera residents. Approaching the
        // point again after a displacement restarts the entry movement.
        for (id, seated) in camp_clocks {
            if let Some(camp) = self
                .local_jobs
                .get_mut(&id)
                .and_then(|job| job.animpoint.as_mut())
            {
                camp.elapsed = if seated {
                    camp.elapsed.saturating_add(elapsed(id))
                } else {
                    std::time::Duration::ZERO
                };
            }
        }
        for id in waiting {
            if let Some(left) = &mut self.local_jobs.get_mut(&id).unwrap().look_remaining {
                *left = left.saturating_sub(elapsed(id));
                if left.is_zero() {
                    cache.expired.insert(id);
                }
            }
        }
        for (id, home) in homes {
            self.local_jobs.get_mut(&id).unwrap().home = Some(home);
        }
        self.online_routes = cache;
        for (id, pos, node, vertex) in moves {
            let member = self.entities.get_mut(&id).unwrap();
            let dx = pos[0] - member.position[0];
            let dz = pos[2] - member.position[2];
            if dx != 0. || dz != 0. {
                member.angle[1] = dx.atan2(dz)
            }
            member.position = pos;
            member.level_vertex_id = node;
            member.game_vertex_id = vertex;
            member.dirty_net_sync = true;
            self.reposition_server_items_for_parent(id, pos);
        }
        // The last step faces the travel direction. A stationary guard then
        // looks along the sight line selected by the installed Lua scheme.
        for (id, yaw) in facing {
            let member = self.entities.get_mut(&id).unwrap();
            member.dirty_net_sync |= member.angle[1] != yaw;
            member.angle[1] = yaw;
        }
        for (id, leader, arrived) in groups {
            let Some(m) = self.entity(leader) else {
                continue;
            };
            let location = (m.position, m.level_vertex_id, m.game_vertex_id);
            let g = self.entities.get_mut(&id).unwrap();
            g.dirty_net_sync |= g.position != location.0;
            (g.position, g.level_vertex_id, g.game_vertex_id) = location;
            if arrived {
                self.squad_sim.groups.insert(id, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_formats::spawns::{PatrolEdge, PatrolPoint};

    #[test]
    fn short_home_walks_use_a_finite_sniffing_sequence() {
        let mut home = MonsterHome {
            radii: [10., 33., 75.],
            speed: 1.45,
            injured: Some((0.3, 1.3)),
            smelling_speed: Some(0.8),
            seed: 10000,
            goal: None,
            pause: Default::default(),
            smelling: false,
            smell_remaining: 0,
        };
        assert_eq!(home.walk(0.3), (HomeWalk::Normal, 1.45));
        assert_eq!(home.walk(0.29), (HomeWalk::Injured, 1.3));
        for _ in 0..32 {
            home.start_leg(8.);
            if home.smell_remaining > 0 {
                break;
            }
        }
        let count = home.smell_remaining;
        assert!((4..=6).contains(&count));
        assert!(!home.smelling);
        let seed = home.seed;
        for remaining in (0..count).rev() {
            home.start_leg(7.);
            assert_eq!(home.walk(0.2), (HomeWalk::Smelling, 0.8));
            assert_eq!(home.smell_remaining, remaining);
            assert_eq!(home.seed, seed);
        }
        home.start_leg(8.01);
        assert_eq!(home.walk(1.), (HomeWalk::Normal, 1.45));
        assert_eq!(home.smell_remaining, 0);
    }

    fn patrol(points: Vec<PatrolPoint>) -> PatrolPath {
        PatrolPath {
            name: "test_walk".into(),
            level_override: None,
            way_type: 0,
            points,
            edges: vec![PatrolEdge {
                from: 50,
                to: 11,
                probability: 1.,
            }],
        }
    }

    #[test]
    fn local_job_follows_directed_vertex_ids_and_stops_at_terminal() {
        let point = |vertex_id| PatrolPoint {
            vertex_id,
            name: String::new(),
            pos: [0.; 3],
            flags: 0,
            level_vertex_id: 0,
            game_vertex_id: 0,
        };
        let mut path = patrol(vec![point(50), point(7), point(11)]);
        path.edges.insert(
            0,
            PatrolEdge {
                from: 50,
                to: 7,
                probability: 0.,
            },
        );
        path.edges.insert(
            0,
            PatrolEdge {
                from: 50,
                to: 88,
                probability: 1.,
            },
        );
        let mut seed = 0;
        assert_eq!(next_point(&path, 0, &mut seed), Some(2));
        assert_eq!(next_point(&path, 2, &mut seed), None);
        assert_eq!(next_point(&path, 3, &mut seed), None);
    }

    #[test]
    fn online_routes_detour_around_forbidden_cells() {
        use xray_formats::ai_graph::{AiGraphHeader, AiVertex};
        use xray_formats::scop::ScopSmartTerrainState;
        use xray_formats::spawns::{AlifeSpaceRestrictorState, ServerShapeDef};
        // Six cells in two rows. The direct 0->2->4 route crosses the sphere.
        let mut ai = LevelGraph {
            header: AiGraphHeader {
                version: 10,
                vertex_count: 6,
                cell_size: 1.,
                factor_y: 1.,
                box_aabb: Default::default(),
                guid: [0; 2],
                row_length: 2,
                column_length: 3,
            },
            vertices: (0..6)
                .map(|xz| AiVertex {
                    xz,
                    y: 0,
                    plane: 0,
                    cover_high: 0,
                    cover_low: 0,
                    links: [xz + 2, xz ^ 1, u32::MAX, u32::MAX]
                        .map(|v| if v < 6 { v } else { u32::MAX }),
                })
                .collect(),
        };
        let mut workspace = AiSearchWorkspace::new();
        assert_eq!(&*path(&ai, 0, 4, &mut workspace, &[]).unwrap(), &[0, 2, 4]);
        let packet = ScopAlifeEntity::new(
            20,
            "smart_terrain",
            "test_zone",
            [1., 0., 0.],
            [0.; 3],
            ScopAlifePayload::SmartTerrain(ScopSmartTerrainState::new(
                "test_zone",
                AlifeSpaceRestrictorState {
                    alife: AlifeObjectState {
                        game_vertex_id: 0,
                        level_vertex_id: 2,
                        distance: 0.,
                        direct_control: true,
                        flags: alife_object_flags::SWITCH_ONLINE,
                        custom_data: String::new(),
                        story_id: INVALID_STORY_ID,
                        spawn_story_id: INVALID_STORY_ID,
                        subclass_payload: vec![],
                    },
                    shapes: vec![ServerShapeDef::Sphere {
                        center: [0.; 3],
                        radius: 0.4,
                    }],
                    restrictor_type: 2,
                    trailing: vec![],
                },
            )),
        );
        let mut sim = AlifeManager::default();
        sim.set_spatial_level("l01_escape", true);
        sim.insert_entity(LiveAlifeEntity::from_scop_entity(&packet));
        sim.level_spawn_origins.insert(20, "l01_escape".into());
        let zones = sim.spatial_zones().collect::<Vec<_>>();
        assert_eq!(
            &*path(&ai, 0, 4, &mut workspace, &zones).unwrap(),
            &[0, 1, 3, 5, 4]
        );
        assert!(path(&ai, 0, 2, &mut workspace, &zones).is_none());

        // Start on a clear route, then introduce the restriction before the
        // next link. The cached route must be discarded without entering it.
        ai.header.box_aabb.max = [2., 1., 1.];
        sim.insert_entity(LiveAlifeEntity {
            id: 21,
            section: "sim_default_stalker".to_owned(),
            kind: ScopAlifeKind::Stalker,
            role: EntityRole::Stalker,
            position: ai.vertex_position(0).unwrap(),
            level_vertex_id: 0,
            health: 1.,
            online: true,
            source_scop: None,
            ..LiveAlifeEntity::from_scop_entity(&packet)
        });
        sim.level_spawn_origins.insert(21, "l01_escape".into());
        // A restriction overlapping only a corner blocks the whole
        // vertex. The position overload still tests the precise point.
        let center = ai.vertex_position(2).unwrap();
        let corner = spatial::cell_samples(&ai, 2, center)[0];
        sim.entities.get_mut(&20).unwrap().position = corner;
        use xray_script::LevelTarget;
        assert!(sim.script_accessible(21, &ai, LevelTarget::Position(center)));
        assert!(!sim.script_accessible(21, &ai, LevelTarget::Vertex(2)));
        assert!(!sim.script_accessible(21, &ai, LevelTarget::Position([10.; 3])));
        sim.entities.get_mut(&20).unwrap().position = center;
        sim.entities.get_mut(&20).unwrap().online = false;
        sim.set_script_destination(21, &ai, 4, 1.1);
        sim.step_online_squads(0.1, &ai);
        assert_eq!(&*sim.online_routes.paths[&21].nodes, &[0, 2, 4]);
        let before = sim.entities[&21].position;
        sim.entities.get_mut(&20).unwrap().online = true;
        sim.set_script_destination(21, &ai, 2, 1.1);
        sim.step_online_squads(0.1, &ai);
        assert_eq!(sim.entities[&21].position, before);
        assert!(!sim.online_routes.paths.contains_key(&21));
        sim.step_online_squads(0.1, &ai);
        assert_eq!(&*sim.online_routes.paths[&21].nodes, &[0, 1, 3, 5, 4]);
        for _ in 0..40 {
            sim.step_online_squads(0.1, &ai);
            assert!(sim.default_navigation_allows(sim.entities[&21].position));
        }
        let end = ai.vertex_position(4).unwrap();
        assert_eq!(sim.entities[&21].position, end);
        assert!(sim.online_routes.destinations.is_empty());

        // Vertex 0 is accessible, but the links do not lead back to it.
        sim.set_script_destination(21, &ai, 0, 1.1);
        sim.step_online_squads(1., &ai);
        assert_eq!(sim.entities[&21].position, end);
        assert!(sim.online_routes.destinations.is_empty());
        sim.set_script_destination(21, &ai, 5, 1.1);
        ai.header.guid[0] += 1;
        sim.step_online_squads(1., &ai);
        assert_eq!(sim.entities[&21].position, end);
        assert!(sim.online_routes.destinations.is_empty());
        sim.set_script_destination(21, &ai, 5, 1.1);
        assert!(sim.online_routes.destinations.contains_key(&21));
        sim.insert_entity(sim.entities[&21].clone());
        assert!(sim.online_routes.destinations.is_empty());
    }

    #[test]
    #[ignore = "requires XRAY_ANOMALY_ROOT with installed Anomaly 1.5.2 archives"]
    fn stock_online_routes() {
        let vfs =
            VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let mut sim = AlifeManager::load_new_game_spawn_context(&vfs, "all").unwrap();
        sim.set_spatial_level("l01_escape", true);
        let smarts = sim.register_cordon_smarts(&vfs).unwrap();
        let by_name = |name: &str| smarts.iter().find(|s| s.name == name).unwrap();
        let origin = by_name("esc_smart_terrain_2_12");
        let target = by_name("esc_smart_terrain_4_9");
        let ai =
            xray_formats::vfs_bridge::load_level_ai_from_vfs(&vfs, "levels/l01_escape").unwrap();
        let settings =
            xray_formats::vfs_bridge::load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[])
                .unwrap();
        let id = sim
            .register_scripted_squad(
                "stalker_sim_squad_novice",
                origin.position,
                origin.level_vertex_id,
                origin.game_vertex_id,
            )
            .unwrap();
        let mut members = Vec::new();
        for _ in 0..2 {
            let member = sim
                .register_cordon_stalker(&settings, "sim_default_stalker_0", origin)
                .unwrap();
            members.push(member);
        }
        members.sort_unstable();
        // Insert in reverse ID order to distinguish leader from first arrival.
        for &member in members.iter().rev() {
            sim.register_online_squad_member(id, member).unwrap();
            sim.set_member_smart(member, target.id, false);
        }
        assert!(sim.order_squad_travel(id, target.game_vertex_id, 2.));
        sim.step_online_squads(0.1, &ai);
        let route = &sim.online_routes.paths[&members[0]];
        assert!(route.nodes.len() > 2);
        for pair in route.nodes.windows(2) {
            assert!(ai.vertices[pair[0] as usize].links.contains(&pair[1]));
        }
        for _ in 0..10000 {
            let prev = sim.entities[&id].position;
            sim.step_online_squads(0.1, &ai);
            assert!(distance(prev, sim.entities[&id].position) <= 0.201);
            if sim.squad_destination(id).is_none() {
                break;
            }
        }
        assert!(sim.squad_destination(id).is_none());
        let g = &sim.entities[&id];
        assert!(g.online);
        assert_eq!(g.level_vertex_id, target.level_vertex_id);
        assert_eq!(g.game_vertex_id, target.game_vertex_id);
        assert_eq!(
            g.position,
            ai.vertex_position(target.level_vertex_id).unwrap()
        );
        assert_eq!(g.position, sim.entities[&members[0]].position);
        assert_ne!(g.position, sim.entities[&members[1]].position);
        assert_ne!(origin.position, sim.entities[&members[1]].position);

        // A resident leaves the column for the installed guard post.
        let member = members[1];
        let base = g.position;
        let path = "esc_smart_terrain_4_9_guard_1_walk";
        let post = sim.patrol_paths[path].points[0].clone();
        sim.set_member_smart(member, target.id, true);
        sim.local_jobs.insert(
            member,
            LocalJob {
                home: None,
                animpoint: None,
                smart: target.id,
                section: format!("logic@{path}"),
                path: path.into(),
                point: 0,
                look: None,
                posture: None,
                look_remaining: None,
            },
        );
        for _ in 0..400 {
            let prev = sim.entities[&member].position;
            sim.step_online_squads(0.1, &ai);
            assert!(distance(prev, sim.entities[&member].position) <= 0.141);
        }
        let resident = &sim.entities[&member];
        assert_eq!(resident.level_vertex_id, post.level_vertex_id);
        assert!(distance(resident.position, post.pos) <= ai.header.cell_size);
        assert_eq!(resident.game_vertex_id, post.game_vertex_id);
        assert_eq!(sim.entities[&id].position, base);
        assert!(!sim.online_routes.walking(member));
        let post_position = resident.position;
        // Only the guard has reached the post. His state must not become
        // the group task until command passes to him.
        let leader = members[0];
        assert_eq!(sim.squad_task(id), Some((target.id, false)));
        sim.set_script_destination(leader, &ai, post.level_vertex_id, 1.1);
        assert!(sim.online_routes.destinations.contains_key(&leader));
        sim.apply_combat_damage(leader, 1., None, 0.);
        assert!(!sim.online_routes.destinations.contains_key(&leader));
        sim.step(0.1);
        assert_eq!(sim.squad_task(id), Some((target.id, true)));
        assert_eq!(sim.entities[&id].position, post_position);
        assert_eq!(sim.local_jobs[&member].path, path);
        assert_eq!(sim.entities[&member].position, post_position);
        sim.apply_combat_damage(member, 1., None, 0.);
        assert!(sim.squad_task(id).is_none());
        assert!(!sim.entities[&id].online);
        assert!(!sim.local_jobs.contains_key(&member));
    }
}
