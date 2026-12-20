//! Local squad motion on the directed level.ai links. Only the order is saved.
//! Paths are rebuilt on demand after load, a switch or an external displacement.
use super::*;
use std::sync::Arc;
use xray_formats::ai_graph::{AiSearchParams, AiSearchWorkspace, LevelAccessMask, LevelGraph};

#[derive(Debug, Clone, Default)]
pub(super) struct OnlineRoutes {
    workspace: AiSearchWorkspace,
    paths: BTreeMap<u16, Route>,
}

impl OnlineRoutes {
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

// Avoid scanning every node in the level for each dynamic restrictor. Mark
// forbidden cells encountered on the proposed route, then search again.
// If the retry budget expires the squad waits instead of crossing the zone.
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
    let mut mask = None;
    for _ in 0..8 {
        let route = ai
            .find_path_astar_with_workspace(start, goal, &params, mask.as_ref(), workspace)?
            .path;
        let mut valid = true;
        for &node in route.iter().skip(1) {
            if !spatial::default_destination_allowed(zones, ai.vertex_position(node)?) {
                mask.get_or_insert_with(|| LevelAccessMask::all_accessible(ai.vertices.len()))
                    .set_accessible(node, false);
                valid = false;
            }
        }
        if valid {
            return Some(route.into());
        }
    }
    None
}

impl Route {
    fn walk(
        &mut self,
        ai: &LevelGraph,
        zones: &[SpatialZone<'_>],
        mut budget: f32,
        rank: usize,
    ) -> Option<(u32, bool)> {
        let delay = budget.min(self.delay);
        budget -= delay;
        self.delay -= delay;
        // Keep followers in a column behind the commander at the destination.
        let end = self.nodes.len().saturating_sub(rank * 2).max(1);
        while self.next < end && budget > 0. {
            let target = ai.vertex_position(self.nodes[self.next])?;
            let length = distance(target, self.position);
            let stop = if budget >= length {
                target
            } else {
                std::array::from_fn(|i| {
                    self.position[i] + (target[i] - self.position[i]) * (budget / length)
                })
            };
            if !spatial::default_destination_allowed(zones, stop) {
                return None;
            }
            self.position = stop;
            if budget < length {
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
        Some((node, self.next >= end))
    }
}

impl AlifeManager {
    /// Advance active online orders after ALife has decided online/offline
    /// status. Never integrate velocity here: the ordinary step already did.
    pub fn step_online_squads(&mut self, dt: f32, ai: &LevelGraph) {
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        let mut cache = std::mem::take(&mut self.online_routes);
        let mut old = std::mem::take(&mut cache.paths);
        let mut moves = Vec::new();
        let mut groups = Vec::new();
        let mut zones = None;
        for (&group, order) in &self.squad_sim.groups {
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
            let zones = zones.get_or_insert_with(|| {
                self.spatial_zones()
                    .filter(|z| {
                        matches!(
                            z.kind,
                            RestrictionKind::DefaultIn | RestrictionKind::DefaultOut
                        )
                    })
                    .collect::<Vec<_>>()
            });
            let mut shared = BTreeMap::new();
            let mut arrived = true;
            for (rank, id) in ids.into_iter().enumerate() {
                let Some(m) = self.entity(id).filter(|m| {
                    m.online
                        && matches!(m.role, EntityRole::Stalker | EntityRole::Mutant)
                        && m.health > 0.
                        && self.entity_on_active_level(m)
                        && m.velocity == [0.; 3]
                        && self
                            .npc_combat_state(id)
                            .is_none_or(|(_, target)| target.is_none())
                }) else {
                    arrived = false;
                    continue;
                };
                let mut route = old
                    .remove(&id)
                    .filter(|r| {
                        r.group == group
                            && r.goal == goal
                            && r.guid == ai.header.guid
                            && r.position == m.position
                    })
                    .unwrap_or_else(|| Route {
                        group,
                        goal,
                        guid: ai.header.guid,
                        position: m.position,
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
                        // Offline travel interpolates between game vertices, so its
                        // last level vertex can be far behind the actual position.
                        let start = ai
                            .find_vertex_by_position(m.position)
                            .or_else(|| ai.nearest_vertex(m.position))
                            .filter(|&v| {
                                ai.vertex_position(v).is_some_and(|p| {
                                    distance(p, m.position) <= ai.header.cell_size * 2.
                                })
                            });
                        if let Some(start) = start
                            && let Some(nodes) = shared
                                .entry(start)
                                .or_insert_with(|| {
                                    path(ai, start, goal, &mut cache.workspace, zones)
                                })
                                .clone()
                        {
                            route.nodes = nodes;
                            route.delay = rank as f32 * ai.header.cell_size * 2.;
                        }
                    }
                    if route.nodes.is_empty() {
                        cache.paths.insert(id, route);
                        arrived = false;
                        continue;
                    }
                }
                let Some((node, done)) = route.walk(ai, zones, dt * order.speed, rank) else {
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
    #[test]
    fn online_routes_detour_around_forbidden_cells() {
        use xray_formats::ai_graph::{AiGraphHeader, AiVertex};
        use xray_formats::scop::ScopSmartTerrainState;
        use xray_formats::spawns::{AlifeSpaceRestrictorState, ServerShapeDef};
        // Six cells in two rows. The direct 0->2->4 route crosses the sphere.
        let ai = LevelGraph {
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
            sim.register_online_squad_member(id, member).unwrap();
            sim.set_member_smart(member, target.id, false);
            members.push(member);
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
    }
}
