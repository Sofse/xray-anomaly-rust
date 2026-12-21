use super::*;
use xray_formats::spawns::AlifeOnlineOfflineGroupState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SquadRegistrationError {
    InvalidGroup(u16),
    InvalidMember(u16),
    MemberAlreadyRegistered { member: u16, group: u16 },
    DifferentLevel,
}

impl AlifeManager {
    pub(crate) fn squad_state(entity: &LiveAlifeEntity) -> Option<&AlifeOnlineOfflineGroupState> {
        match &entity.source_scop.as_ref()?.payload {
            ScopAlifePayload::OnlineOfflineGroup(group) => Some(group),
            _ => None,
        }
    }

    pub fn register_scripted_squad(
        &mut self,
        section: &str,
        position: [f32; 3],
        level_vertex_id: u32,
        game_vertex_id: u16,
    ) -> Result<u16, ServerRegistrationError> {
        let alife = AlifeObjectState {
            game_vertex_id,
            level_vertex_id,
            distance: 0.,
            direct_control: true,
            flags: !(alife_object_flags::OFFLINE_NO_MOVE | alife_object_flags::USED_AI_LOCATIONS),
            custom_data: String::new(),
            story_id: INVALID_STORY_ID,
            spawn_story_id: INVALID_STORY_ID,
            subclass_payload: Vec::new(),
        };
        let payload = ScopAlifePayload::OnlineOfflineGroup(AlifeOnlineOfflineGroupState {
            alife,
            member_ids: Vec::new(),
            trailing: Vec::new(),
        });
        let mut packet = ScopAlifeEntity::new(
            INVALID_OBJECT_ID,
            section,
            section,
            position,
            [0.; 3],
            payload,
        );
        packet.spawn.rp = u8::MAX;
        let mut entity = LiveAlifeEntity::from_scop_entity(&packet);
        entity.online = false;
        // A decoded save can receive orders before the item registry is rebuilt.
        if self.new_game_server_ids.is_none() && self.host_actor_id == Some(0) {
            let mut ids = crate::server_ids::ServerIds::new();
            for &id in self.entities.keys() {
                ids.reserve(id)
                    .map_err(ServerRegistrationError::IdAllocation)?;
            }
            self.new_game_server_ids = Some(ids);
        }
        let id = self.register_constructed_server_entity(entity)?;
        let entity = self.entities.get_mut(&id).expect("new squad registered");
        entity.name = format!("{section}{id:04}");
        let packet = entity
            .source_scop
            .as_mut()
            .expect("group packet constructed");
        packet.spawn.id = id;
        packet.spawn.name_replace.clone_from(&entity.name);
        Ok(id)
    }

    /// Register a constructed creature in a constructed squad on the active level.
    pub fn register_online_squad_member(
        &mut self,
        group_id: u16,
        member_id: u16,
    ) -> Result<(), SquadRegistrationError> {
        let group = self
            .entities
            .get(&group_id)
            .and_then(Self::squad_state)
            .ok_or(SquadRegistrationError::InvalidGroup(group_id))?;
        let member = self
            .entities
            .get(&member_id)
            .filter(|entity| {
                entity.online
                    && entity.health > 0.
                    && entity.parent_id == INVALID_OBJECT_ID
                    && matches!(entity.role, EntityRole::Stalker | EntityRole::Mutant)
            })
            .ok_or(SquadRegistrationError::InvalidMember(member_id))?;
        if let Some(owner) = self.entities.values().find(|entity| {
            Self::squad_state(entity).is_some_and(|group| group.member_ids.contains(&member_id))
        }) {
            return Err(SquadRegistrationError::MemberAlreadyRegistered {
                member: member_id,
                group: owner.id,
            });
        }
        let first = group.member_ids.is_empty();
        let assigned = self.squad_smart(group_id);
        if !self.entity_on_active_level(member)
            || (!first
                && (!self.entities[&group_id].online
                    || !self.entity_on_active_level(&self.entities[&group_id])))
        {
            return Err(SquadRegistrationError::DifferentLevel);
        }

        let (position, gvid, lvid) = (
            member.position,
            member.game_vertex_id,
            member.level_vertex_id,
        );
        let level = self
            .active_level
            .clone()
            .expect("active member level checked");
        let group = self.entities.get_mut(&group_id).unwrap();
        let source = group.source_scop.as_mut().unwrap();
        let ScopAlifePayload::OnlineOfflineGroup(state) = &mut source.payload else {
            unreachable!()
        };
        state.member_ids.push(member_id);
        if first {
            group.online = true;
            group.position = position;
            group.game_vertex_id = gvid;
            group.level_vertex_id = lvid;
            state.alife.game_vertex_id = gvid;
            state.alife.level_vertex_id = lvid;
            state.alife.flags |= alife_object_flags::USED_AI_LOCATIONS;
            source.spawn.position = position;
            group.dirty_net_sync = true;
            self.level_spawn_origins.insert(group_id, level);
            self.scheduled_objects.remove(&group_id);
            for entries in self.graph_objects.values_mut() {
                entries.remove(&group_id);
            }
        }
        source.sync_state_payload();
        for level in self.graph_objects.values_mut() {
            level.remove(&member_id);
        }
        self.scheduled_objects.remove(&member_id);
        if let Some(target) = assigned {
            self.set_member_smart(member_id, target, false);
        }
        Ok(())
    }

    pub fn unregister_online_squad_member(
        &mut self,
        group_id: u16,
        member_id: u16,
    ) -> Result<(), SquadRegistrationError> {
        let group = self
            .entities
            .get(&group_id)
            .and_then(Self::squad_state)
            .ok_or(SquadRegistrationError::InvalidGroup(group_id))?;
        if !group.member_ids.contains(&member_id) {
            return Err(SquadRegistrationError::InvalidMember(member_id));
        }
        self.unregister_squad_member(member_id);
        Ok(())
    }

    pub(super) fn unregister_squad_member(&mut self, id: u16) {
        if self.squad_sim.groups.is_empty() {
            return;
        }
        let mut removed = false;
        for group_id in self.squad_sim.groups.keys().copied().collect::<Vec<_>>() {
            let Some(entity) = self.entities.get_mut(&group_id) else {
                continue;
            };
            let Some(source) = entity.source_scop.as_mut() else {
                continue;
            };
            let ScopAlifePayload::OnlineOfflineGroup(group) = &mut source.payload else {
                continue;
            };
            let before = group.member_ids.len();
            group.member_ids.retain(|member| *member != id);
            if group.member_ids.len() == before {
                continue;
            }
            removed = true;
            if group.member_ids.is_empty() {
                group.alife.flags &= !alife_object_flags::USED_AI_LOCATIONS;
                entity.online = false;
                self.squad_sim.groups.insert(entity.id, None);
                self.scheduled_objects.remove(&entity.id);
                for entries in self.graph_objects.values_mut() {
                    entries.remove(&entity.id);
                }
            }
            source.sync_state_payload();
        }
        if removed {
            self.restore_independent_squad_member(id);
        }
    }

    pub(super) fn restore_independent_squad_member(&mut self, id: u16) {
        self.set_member_smart(id, INVALID_OBJECT_ID, false);
        self.camp.leaving.remove(&id);
        let Some(member) = self.entities.get(&id) else {
            return;
        };
        if let Some((level, _)) = self.resolve_level_for_game_vertex(member.game_vertex_id) {
            self.graph_objects.entry(level).or_default().insert(id);
        }
        self.scheduled_objects.insert(id);
    }
}

// SWITCH_ONLINE is permission, not runtime state. Keep the latter and the
// optional movement order in an extension, leaving native spawn flags intact.
const JOB_CHUNK: u32 = u32::from_le_bytes(*b"JOB1");
const SQUAD_CHUNK: u32 = u32::from_le_bytes(*b"SQD1");

#[derive(Debug, Clone, Default)]
pub(super) struct SquadSimulation {
    pub(super) groups: BTreeMap<u16, Option<Travel>>,
    distances: Option<(f32, f32)>,
    /// Online stalker member → assigned hostile id (`CAgentEnemyManager` distribute subset).
    pub(super) stalker_assignments: BTreeMap<u16, u16>,
}

#[derive(Debug, Clone)]
pub(super) struct Travel {
    pub(super) goal: u16,
    pub(super) speed: f32,
    // Reversed A* path. The current vertex is excluded.
    remaining: Vec<u16>,
}

impl SquadSimulation {
    pub(super) fn configure(&mut self, distance: Option<&str>, factor: Option<&str>) {
        if let (Some(d), Some(f)) = (
            distance.and_then(|s| s.parse::<f32>().ok()),
            factor.and_then(|s| s.parse::<f32>().ok()),
        ) && d.is_finite()
            && d > 0.
            && (0.0..1.0).contains(&f)
        {
            self.distances = Some((d * (1. - f), d * (1. + f)));
        }
    }

    pub(super) fn switch_thresholds(&self) -> (f32, f32) {
        const DEFAULT_DISTANCE: f32 = 150.0;
        const DEFAULT_FACTOR: f32 = 0.1;
        self.distances.unwrap_or((
            DEFAULT_DISTANCE * (1. - DEFAULT_FACTOR),
            DEFAULT_DISTANCE * (1. + DEFAULT_FACTOR),
        ))
    }
}

impl AlifeManager {
    pub(super) fn is_squad_member(&self, id: u16) -> bool {
        self.entities.values().any(|group| {
            Self::squad_state(group).is_some_and(|state| state.member_ids.contains(&id))
        })
    }
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

impl AlifeManager {
    pub(super) fn track_squad(&mut self, entity: &LiveAlifeEntity) {
        if Self::squad_state(entity).is_some() {
            self.squad_sim.groups.insert(entity.id, None);
        } else {
            self.squad_sim.groups.remove(&entity.id);
        }
    }

    /// Assign a same-level game.graph destination in metres per simulation second.
    /// A failed order leaves any existing route intact.
    pub fn order_squad_travel(&mut self, id: u16, goal: u16, speed: f32) -> bool {
        let Some(graph) = &self.game_graph else {
            return false;
        };
        let Some(entity) = self.entities.get(&id) else {
            return false;
        };
        if !speed.is_finite()
            || speed <= 0.
            || Self::squad_state(entity).is_none_or(|s| s.member_ids.is_empty())
        {
            return false;
        }
        let start = entity.game_vertex_id;
        let Some((mut path, _)) = graph.find_game_path(start, goal) else {
            return false;
        };
        let level = graph.vertices[start as usize].level_id;
        if path.iter().any(|&v| {
            let vertex = &graph.vertices[v as usize];
            vertex.level_id != level || !vertex.local_point.iter().all(|n| n.is_finite())
        }) {
            return false;
        }
        path.reverse();
        if path.len() > 1 {
            path.pop();
        }
        self.squad_sim.groups.insert(
            id,
            Some(Travel {
                goal,
                speed,
                remaining: path,
            }),
        );
        true
    }

    pub fn squad_destination(&self, id: u16) -> Option<u16> {
        Some(self.squad_sim.groups.get(&id)?.as_ref()?.goal)
    }

    pub(super) fn rebuild_squad_routes(&mut self) {
        for id in self.squad_sim.groups.keys().copied().collect::<Vec<_>>() {
            self.index_squad(id);
            if let Some(order) = self.squad_sim.groups.get_mut(&id).unwrap().take() {
                self.order_squad_travel(id, order.goal, order.speed);
            }
        }
    }

    fn index_squad(&mut self, id: u16) {
        for entries in self.graph_objects.values_mut() {
            entries.remove(&id);
        }
        self.scheduled_objects.remove(&id);
        let group = &self.entities[&id];
        if !group.online && Self::squad_state(group).is_some_and(|s| !s.member_ids.is_empty()) {
            self.scheduled_objects.insert(id);
            if let Some((level, _)) = self.resolve_level_for_game_vertex(group.game_vertex_id) {
                self.graph_objects.entry(level).or_default().insert(id);
            }
        }
    }

    fn advance_squad(&mut self, id: u16, dt: f32) {
        let Some(graph) = &self.game_graph else {
            return;
        };
        let slot = self.squad_sim.groups.get_mut(&id).unwrap();
        let Some(order) = slot else { return };
        let mut budget = dt * order.speed;
        let group = self.entities.get_mut(&id).unwrap();
        while let Some(&next) = order.remaining.last() {
            let vertex = &graph.vertices[next as usize];
            let length = distance(group.position, vertex.local_point);
            if length > budget {
                for (p, target) in group.position.iter_mut().zip(vertex.local_point) {
                    *p += (target - *p) * (budget / length);
                }
                break;
            }
            group.position = vertex.local_point;
            group.game_vertex_id = next;
            group.level_vertex_id = vertex.level_vertex_id;
            budget -= length;
            order.remaining.pop();
        }
        if order.remaining.is_empty() {
            *slot = None;
        }
        group.dirty_net_sync = true;
    }

    pub(super) fn step_squads(&mut self, dt: f32) {
        if self.squad_sim.groups.is_empty() {
            return;
        }
        let actor = self.host_actor().map(|a| a.position);
        let mut inventory_switch = false;
        for id in self.squad_sim.groups.keys().copied().collect::<Vec<_>>() {
            let Some(state) = self.entities.get(&id).and_then(Self::squad_state) else {
                continue;
            };
            let flags = state.alife.flags;
            let mut members = state.member_ids.clone();
            members.retain(|mid| {
                if self.entities.get(mid).is_some_and(|m| {
                    matches!(m.role, EntityRole::Stalker | EntityRole::Mutant)
                        && m.health > 0.
                        && m.parent_id == INVALID_OBJECT_ID
                }) {
                    true
                } else {
                    self.unregister_squad_member(*mid);
                    false
                }
            });
            let Some(&leader) = members.iter().min() else {
                continue;
            };
            let was_online = self.entities[&id].online;
            let mut online = was_online;
            if let (Some(actor), Some((near, far))) = (actor, self.squad_sim.distances) {
                let can_enter = flags & alife_object_flags::SWITCH_ONLINE != 0;
                let can_leave = flags & alife_object_flags::SWITCH_OFFLINE != 0;
                let close = members.iter().any(|mid| {
                    let m = &self.entities[mid];
                    self.entity_on_active_level(m)
                        && distance(actor, m.position) <= if was_online { far } else { near }
                });
                online = if was_online {
                    !can_leave || (can_enter && close)
                } else {
                    // P1-5: proximity required — no leader-on-level bypass without `close`.
                    can_enter && close
                };
            }
            if was_online {
                let m = &self.entities[&leader];
                let location = (m.position, m.game_vertex_id, m.level_vertex_id);
                let group = self.entities.get_mut(&id).unwrap();
                group.dirty_net_sync |= group.position != location.0;
                (group.position, group.game_vertex_id, group.level_vertex_id) = location;
                if !online && let Some(order) = self.squad_sim.groups.get_mut(&id).unwrap().take() {
                    self.order_squad_travel(id, order.goal, order.speed);
                }
            }
            if online != was_online {
                let group = self.entities.get_mut(&id).unwrap();
                group.online = online;
                group.dirty_net_sync = true;
                self.index_squad(id);
            }
            if !online && flags & alife_object_flags::OFFLINE_NO_MOVE == 0 {
                self.advance_squad(id, dt);
            }
            let g = &self.entities[&id];
            let location = (g.position, g.game_vertex_id, g.level_vertex_id);
            for mid in members.clone() {
                let was_member_online = self.entities[&mid].online;
                if was_member_online && !online {
                    self.apply_dynamic_offline_registries(mid);
                } else if !was_member_online && online {
                    let gvid = self.entities[&mid].game_vertex_id;
                    self.apply_dynamic_online_registries(mid, gvid, true);
                }
            }
            for mid in members {
                let member = self.entities.get_mut(&mid).unwrap();
                inventory_switch |= member.role == EntityRole::Stalker && member.online != online;
                member.dirty_net_sync |= member.online != online;
                member.online = online;
                if !online {
                    member.velocity = [0.; 3];
                    let moved = (
                        member.position,
                        member.game_vertex_id,
                        member.level_vertex_id,
                    ) != location;
                    member.dirty_net_sync |= moved;
                    (
                        member.position,
                        member.game_vertex_id,
                        member.level_vertex_id,
                    ) = location;
                    if moved && member.role == EntityRole::Stalker {
                        self.reposition_server_items_for_parent(mid, location.0);
                    }
                }
            }
        }
        if inventory_switch {
            self.update_item_levels();
        }
    }

    pub(super) fn squad_save_chunks(&self) -> Vec<(u32, Vec<u8>)> {
        let mut chunks = self.extra_chunks.clone();
        self.save_departures(&mut chunks);
        self.save_destinations(&mut chunks);
        let mut jobs = String::new();
        for (id, job) in &self.local_jobs {
            use std::fmt::Write;
            write!(
                jobs,
                "{id} {} {} {} {}",
                job.smart, job.point, job.section, job.path
            )
            .unwrap();
            if let Some((path, index)) = &job.look {
                write!(jobs, "\t{index} {path}").unwrap();
                if let Some(wait) = job.look_remaining {
                    write!(jobs, "\t{}", wait.as_nanos()).unwrap();
                }
            } else if let Some(wait) = job.look_remaining {
                write!(jobs, "\t\t{}", wait.as_nanos()).unwrap();
            }
            if let Some(a) = &job.animpoint {
                // A cover job has no patrol look point or remaining wait.
                write!(
                    jobs,
                    "\t\t\t{} {} {} {}",
                    a.cover,
                    a.state,
                    a.clip,
                    a.elapsed.as_nanos()
                )
                .unwrap();
            }
            if let Some(home) = job.home {
                write!(
                    jobs,
                    "\t\t\t\t{} {} {} {} {}",
                    home.goal.unwrap_or(u32::MAX),
                    home.seed,
                    home.pause.as_nanos(),
                    u8::from(home.smelling),
                    home.smell_remaining
                )
                .unwrap();
            }
            jobs.push('\n');
        }
        if !jobs.is_empty() {
            chunks.push((JOB_CHUNK, jobs.into_bytes()));
        }
        let mut bytes = Vec::new();
        for (&id, order) in &self.squad_sim.groups {
            bytes.extend(id.to_le_bytes());
            bytes.push(self.entities[&id].online as u8);
            bytes.extend(
                order
                    .as_ref()
                    .map_or(INVALID_OBJECT_ID, |o| o.goal)
                    .to_le_bytes(),
            );
            bytes.extend(order.as_ref().map_or(0., |o| o.speed).to_le_bytes());
        }
        if !bytes.is_empty() {
            chunks.push((SQUAD_CHUNK, bytes));
        }
        chunks
    }

    pub(super) fn restore_squads(&mut self) {
        self.extra_chunks.retain(|(tag, data)| {
            if *tag == JOB_CHUNK {
                for line in std::str::from_utf8(data).unwrap_or_default().lines() {
                    // JOB1 originally ended after the path or the optional look point.
                    let mut parts = line.split('\t');
                    let line = parts.next().unwrap();
                    let look = parts
                        .next()
                        .and_then(|extra| extra.split_once(' '))
                        .and_then(|(index, name)| Some((name.into(), index.parse().ok()?)));
                    let look_remaining = parts
                        .next()
                        .and_then(|ns| ns.parse().ok())
                        .map(std::time::Duration::from_nanos);
                    let animpoint = parts.next().and_then(|s| {
                        let mut fields = s.split_whitespace();
                        Some(Animpoint {
                            cover: fields.next()?.parse().ok()?,
                            state: fields.next()?.into(),
                            clip: fields.next()?.into(),
                            // Resolve the entry clip from the installed Lua state on load.
                            entry: None,
                            exit: None,
                            elapsed: fields
                                .next()
                                .and_then(|n| n.parse().ok())
                                .map(std::time::Duration::from_nanos)
                                .unwrap_or_default(),
                        })
                    });
                    // Home dimensions and speed are rebound from Lua and LTX.
                    let home = parts.next().and_then(|row| {
                        let mut fields = row.split_whitespace();
                        let goal = fields.next()?.parse::<u32>().ok()?;
                        Some(MonsterHome {
                            radii: [0.; 3],
                            speed: 0.,
                            injured: None,
                            smelling_speed: None,
                            goal: (goal != u32::MAX).then_some(goal),
                            seed: fields.next()?.parse().ok()?,
                            pause: std::time::Duration::from_nanos(fields.next()?.parse().ok()?)
                                .min(std::time::Duration::from_secs(2)),
                            // Old JOB1 home rows end after the pause.
                            smelling: fields.next() == Some("1"),
                            smell_remaining: fields
                                .next()
                                .and_then(|v| v.parse::<u8>().ok())
                                .unwrap_or(0)
                                .min(6),
                        })
                    });
                    let fields: Vec<_> = line.splitn(5, ' ').collect();
                    if let [id, smart, point, section, path] = fields.as_slice()
                        && let (Ok(id), Ok(smart), Ok(point)) =
                            (id.parse::<u16>(), smart.parse(), point.parse())
                        && self.entities.get(&id).is_some_and(|e| {
                            e.health > 0.
                                && match e.role {
                                    EntityRole::Stalker => home.is_none(),
                                    EntityRole::Mutant => {
                                        home.is_some()
                                            && path.is_empty()
                                            && look.is_none()
                                            && look_remaining.is_none()
                                            && animpoint.is_none()
                                    }
                                    _ => false,
                                }
                        })
                    {
                        self.local_jobs.insert(
                            id,
                            LocalJob {
                                home,
                                animpoint,
                                smart,
                                point,
                                section: section.to_string(),
                                path: path.to_string(),
                                look,
                                posture: None,
                                look_remaining,
                            },
                        );
                    }
                }
                return false;
            }
            if *tag != SQUAD_CHUNK {
                return true;
            }
            for record in data.chunks_exact(9) {
                let id = u16::from_le_bytes([record[0], record[1]]);
                let Some(slot) = self.squad_sim.groups.get_mut(&id) else {
                    continue;
                };
                self.entities.get_mut(&id).unwrap().online = record[2] == 1;
                let goal = u16::from_le_bytes([record[3], record[4]]);
                let speed = f32::from_le_bytes(record[5..9].try_into().unwrap());
                if goal != INVALID_OBJECT_ID && speed.is_finite() && speed > 0. {
                    *slot = Some(Travel {
                        goal,
                        speed,
                        remaining: Vec::new(),
                    });
                }
            }
            false
        });
        let mut claimed = BTreeSet::new();
        for id in self.squad_sim.groups.keys().copied().collect::<Vec<_>>() {
            let group = &self.entities[&id];
            let online = group.online;
            let mut members = Self::squad_state(group).unwrap().member_ids.clone();
            members.retain(|mid| {
                let Some(m) = self.entities.get_mut(mid) else {
                    return false;
                };
                if !matches!(m.role, EntityRole::Stalker | EntityRole::Mutant)
                    || m.parent_id != INVALID_OBJECT_ID
                    || !(m.health > 0.)
                    || !claimed.insert(*mid)
                {
                    return false;
                }
                m.online = online;
                true
            });
            let group = self.entities.get_mut(&id).unwrap();
            let source = group.source_scop.as_mut().unwrap();
            let ScopAlifePayload::OnlineOfflineGroup(state) = &mut source.payload else {
                unreachable!()
            };
            state.member_ids = members;
            if state.member_ids.is_empty() {
                state.alife.flags &= !alife_object_flags::USED_AI_LOCATIONS;
                group.online = false;
                self.squad_sim.groups.insert(id, None);
            }
            source.sync_state_payload();
            self.index_squad(id);
        }
        self.restore_destinations();
    }
}

fn horizontal_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

/// Greedy assignment with pairwise swaps when members collide on one enemy
/// (`CAgentEnemyManager::permutate_enemies`, without weapon-effectiveness gates).
pub(super) fn distribute_stalker_enemies(
    members: &[u16],
    positions: &BTreeMap<u16, [f32; 3]>,
    eligible: &BTreeMap<u16, Vec<u16>>,
) -> BTreeMap<u16, u16> {
    let mut assignment = BTreeMap::new();
    let pick_nearest = |member: u16, avoid: Option<u16>| {
        let pos = *positions.get(&member)?;
        let list = eligible.get(&member)?;
        list.iter()
            .filter(|enemy| avoid.is_none_or(|id| **enemy != id))
            .min_by(|a, b| {
                horizontal_dist(pos, positions[*a]).total_cmp(&horizontal_dist(pos, positions[*b]))
            })
            .copied()
    };
    for &member in members {
        if let Some(enemy) = pick_nearest(member, None) {
            assignment.insert(member, enemy);
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for i in 0..members.len() {
            for j in (i + 1)..members.len() {
                let m0 = members[i];
                let m1 = members[j];
                let Some(e0) = assignment.get(&m0).copied() else {
                    continue;
                };
                let Some(e1) = assignment.get(&m1).copied() else {
                    continue;
                };
                if e0 != e1 {
                    continue;
                }
                let alt0 = pick_nearest(m0, Some(e0));
                let alt1 = pick_nearest(m1, Some(e1));
                match (alt0, alt1) {
                    (Some(a0), Some(a1)) if a0 != a1 => {
                        assignment.insert(m0, a0);
                        assignment.insert(m1, a1);
                        changed = true;
                    }
                    (Some(a0), _) => {
                        assignment.insert(m0, a0);
                        changed = true;
                    }
                    (_, Some(a1)) => {
                        assignment.insert(m1, a1);
                        changed = true;
                    }
                    _ => {}
                }
            }
        }
    }
    assignment
}

impl AlifeManager {
    pub fn squad_commander_id(&self, group_id: u16) -> Option<u16> {
        let members = &Self::squad_state(self.entity(group_id)?)?.member_ids;
        members.iter().copied().min()
    }

    pub fn stalker_enemy_assignment(&self, member: u16) -> Option<u16> {
        self.squad_sim.stalker_assignments.get(&member).copied()
    }

    pub(super) fn refresh_stalker_enemy_assignments(
        &mut self,
        hostile_tracks: &BTreeMap<u16, Vec<u16>>,
    ) {
        self.squad_sim.stalker_assignments.clear();
        for entity in self.entities.values() {
            let Some(source) = entity.source_scop.as_ref() else {
                continue;
            };
            let ScopAlifePayload::OnlineOfflineGroup(group) = &source.payload else {
                continue;
            };
            let stalkers: Vec<u16> = group
                .member_ids
                .iter()
                .copied()
                .filter(|id| {
                    self.entities.get(id).is_some_and(|m| {
                        m.role == EntityRole::Stalker
                            && m.online
                            && m.health > 0.
                            && self.entity_on_active_level(m)
                    })
                })
                .collect();
            if stalkers.len() < 2 {
                continue;
            }
            let members: Vec<u16> = stalkers.iter().copied().collect();
            let positions: BTreeMap<_, _> = members
                .iter()
                .map(|id| (*id, self.entities[id].position))
                .collect();
            let mut eligible: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
            for &member in &members {
                let Some(tracked) = hostile_tracks.get(&member) else {
                    continue;
                };
                let alive: Vec<_> = tracked
                    .iter()
                    .copied()
                    .filter(|enemy| self.entities.get(enemy).is_some_and(|e| e.health > 0.))
                    .collect();
                if !alive.is_empty() {
                    eligible.insert(member, alive);
                }
            }
            if eligible.is_empty() {
                continue;
            }
            let enemy_positions: BTreeMap<u16, [f32; 3]> = eligible
                .values()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .filter_map(|id| self.entities.get(&id).map(|e| (id, e.position)))
                .collect();
            let mut merged = positions;
            merged.extend(enemy_positions);
            let assigned = distribute_stalker_enemies(&members, &merged, &eligible);
            self.squad_sim.stalker_assignments.extend(assigned);
        }
    }

    pub fn squad_smart(&self, id: u16) -> Option<u16> {
        self.squad_task(id).map(|(target, _)| target)
    }

    /// The group can stop within the Lua arrival radius on a neighbouring
    /// vertex. The server packet records this even for packs with no jobs.
    pub(crate) fn squad_task(&self, id: u16) -> Option<(u16, bool)> {
        let members = &Self::squad_state(self.entity(id)?)?.member_ids;
        // Match CSE_ALifeOnlineOfflineGroup::commander_id and the Lua
        // membership set even when registration order differs from ID order.
        let member = self.entity(*members.iter().min()?)?;
        let monster = match &member.source_scop.as_ref()?.payload {
            ScopAlifePayload::Stalker(s) => &s.human.monster,
            ScopAlifePayload::Mutant(s) => &s.monster,
            _ => return None,
        };
        (monster.smart_terrain_id != INVALID_OBJECT_ID)
            .then_some((monster.smart_terrain_id, monster.task_reached))
    }

    pub(crate) fn set_member_smart(&mut self, member: u16, target: u16, reached: bool) {
        if !reached
            || self
                .local_jobs
                .get(&member)
                .is_some_and(|job| job.smart != target)
        {
            self.release_local_job(member);
        }
        if let Some(packet) = self
            .entities
            .get_mut(&member)
            .and_then(|e| e.source_scop.as_mut())
        {
            let monster = match &mut packet.payload {
                ScopAlifePayload::Stalker(s) => &mut s.human.monster,
                ScopAlifePayload::Mutant(s) => &mut s.monster,
                _ => return,
            };
            monster.smart_terrain_id = target;
            monster.task_reached = reached;
            packet.sync_state_payload();
        }
    }

    pub(crate) fn finish_smart_travel(&mut self, id: u16) {
        if let Some(slot) = self.squad_sim.groups.get_mut(&id) {
            *slot = None;
        }
    }

    pub(crate) fn cancel_smart_task(&mut self, id: u16) {
        self.finish_smart_travel(id);
        if let Some(group) = self.entity(id).and_then(Self::squad_state) {
            for member in group.member_ids.clone() {
                self.set_member_smart(member, INVALID_OBJECT_ID, false);
            }
        }
    }
}

#[cfg(test)]
mod tactical_stalker_tests {
    use super::{distribute_stalker_enemies, *};
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn tactical_stalker_commander_uses_minimum_member_id() {
        let mut mgr = AlifeManager::default();
        mgr.new_game_server_ids = Some(crate::server_ids::ServerIds::new());
        let group = mgr
            .register_scripted_squad("sim_squad_bandit", [0.; 3], 0, 0)
            .unwrap();
        let source = mgr
            .entities
            .get_mut(&group)
            .unwrap()
            .source_scop
            .as_mut()
            .unwrap();
        let ScopAlifePayload::OnlineOfflineGroup(state) = &mut source.payload else {
            unreachable!()
        };
        state.member_ids = vec![42, 7, 99];
        assert_eq!(mgr.squad_commander_id(group), Some(7));
    }

    #[test]
    fn tactical_stalker_distribute_splits_duplicate_enemy() {
        let members = [10, 20];
        let positions = BTreeMap::from([
            (10, [0., 0., 0.]),
            (20, [2., 0., 0.]),
            (100, [5., 0., 0.]),
            (101, [5., 0., 10.]),
        ]);
        let eligible = BTreeMap::from([(10, vec![100, 101]), (20, vec![100, 101])]);
        let assigned = distribute_stalker_enemies(&members, &positions, &eligible);
        assert_eq!(assigned.len(), 2);
        let targets: BTreeSet<_> = assigned.values().copied().collect();
        assert_eq!(targets.len(), 2, "members must not stack on one enemy");
    }
}

#[cfg(test)]
mod switch_distance_tests {
    use super::SquadSimulation;

    #[test]
    fn calife_switch_formula_matches_stock() {
        let mut sim = SquadSimulation::default();
        sim.configure(Some("100"), Some("0.2"));
        let Some((online, offline)) = sim.distances else {
            panic!("configure should set distances");
        };
        assert!((online - 80.).abs() < 1e-4);
        assert!((offline - 120.).abs() < 1e-4);
    }
}

#[cfg(test)]
mod online_offline_group_factory {
    use crate::alife_manager::{
        AlifeManager, EntityRole, LiveAlifeEntity, ScopAlifeEntity, ScopAlifePayload,
    };
    use xray_formats::scop::ScopAlifeKind;
    use xray_formats::spawns::{
        AlifeObjectState, AlifeOnlineOfflineGroupState, INVALID_OBJECT_ID, INVALID_STORY_ID,
        alife_object_flags,
    };

    #[test]
    fn squad_going_online_queues_member_factory_respawn() {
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
            },
        );
        mgr.set_entity_level_origin(0, "l01_escape");
        let member = 31u16;
        mgr.insert_entity(LiveAlifeEntity {
            id: member,
            parent_id: INVALID_OBJECT_ID,
            story_id: member as u32,
            name: format!("npc_{member}"),
            section: "sim_default_stalker".into(),
            role: EntityRole::Stalker,
            kind: ScopAlifeKind::Stalker,
            position: [15.0, 0.0, 0.0],
            angle: [0.0; 3],
            velocity: [0.0; 3],
            health: 1.0,
            online: false,
            game_vertex_id: 0,
            level_vertex_id: 0,
            anim_state: 0,
            weapon_state: 0,
            visual_name: None,
            dirty_net_sync: false,
            source_scop: None,
        });
        mgr.set_entity_level_origin(member, "l01_escape");
        let flags = alife_object_flags::USE_SWITCHES
            | alife_object_flags::SWITCH_ONLINE
            | alife_object_flags::SWITCH_OFFLINE;
        let group_id = 32u16;
        let group_entity = ScopAlifeEntity::new(
            group_id,
            "sim_squad_bandit",
            String::from("leader_squad"),
            [15.0, 0.0, 0.0],
            [0.0; 3],
            ScopAlifePayload::OnlineOfflineGroup(AlifeOnlineOfflineGroupState {
                alife: AlifeObjectState {
                    game_vertex_id: 0,
                    level_vertex_id: 0,
                    distance: 0.0,
                    direct_control: true,
                    flags,
                    custom_data: String::new(),
                    story_id: INVALID_STORY_ID,
                    spawn_story_id: INVALID_STORY_ID,
                    subclass_payload: vec![],
                },
                member_ids: vec![member],
                trailing: vec![],
            }),
        );
        let mut group_live = LiveAlifeEntity::from_scop_entity(&group_entity);
        group_live.online = false;
        mgr.insert_entity(group_live);
        mgr.step_squads(0.1);
        assert!(mgr.entity(member).unwrap().online);
        assert!(mgr.needs_client_factory_respawn(member));
        assert!(mgr.client_factory_invariant_violations().is_empty());
    }
}
