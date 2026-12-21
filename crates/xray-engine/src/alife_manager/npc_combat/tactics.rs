use super::{weapon_effectiveness::WeaponEffectiveness, *};
use std::f32::consts::FRAC_PI_2;

// Default g_ai_reload_threshold used by CAI_Stalker::ready_to_detour.
const DETOUR_AMMO_FRACTION: f32 = 0.5;

// `ai_stalker_fire.cpp` console defaults (KillIfNotVisible / fire_make_sense gate).
const FIRE_MAKE_SENSE_INTERVAL_MS: u32 = 10_000;
const FIRE_RANGE_EXTENSION: f32 = 2.5;
const FIRE_MAX_HEIGHT_DIFF: f32 = 2.0;
const FIRE_MIN_DIST: f32 = 2.5;
const AUTOMATIC_EF_WEAPON_TYPES: &[i32] = &[6, 7, 8, 10];

/// Stock `CAI_Stalker::fire_make_sense` subset for unseen targets (suppress at last known).
pub(super) fn stalker_fire_make_sense(
    visible: bool,
    observed_at: f32,
    now: f32,
    pick_distance: f32,
    distance_to_enemy: f32,
    height_diff: f32,
    ef_weapon_type: i32,
) -> bool {
    if visible {
        return true;
    }
    if distance_to_enemy > pick_distance + FIRE_RANGE_EXTENSION {
        return false;
    }
    if height_diff > FIRE_MAX_HEIGHT_DIFF {
        return false;
    }
    if pick_distance < FIRE_MIN_DIST {
        return false;
    }
    if observed_at.is_nan() || now < observed_at {
        return false;
    }
    let elapsed_ms = ((now - observed_at) * 1000.).round() as u32;
    if elapsed_ms > FIRE_MAKE_SENSE_INTERVAL_MS {
        return false;
    }
    AUTOMATIC_EF_WEAPON_TYPES.contains(&ef_weapon_type)
}

pub(super) fn choose_action(
    visible: bool,
    retreat: bool,
    reload: bool,
    distance: f32,
    range: f32,
    has_clear_shot: bool,
) -> NpcCombatAction {
    use NpcCombatAction::*;
    if retreat {
        Retreat
    } else if reload {
        Reload
    } else if !visible {
        Search
    } else if distance > range {
        Advance
    } else if !has_clear_shot {
        Cover
    } else {
        Fire
    }
}

impl AlifeManager {
    pub(super) fn plan_npc_action(
        &mut self,
        brain: &mut Brain,
        panic: bool,
        own: &Candidate,
        under_fire: bool,
        can_detour: bool,
        effectiveness: Option<&WeaponEffectiveness>,
        frame: &CombatFrame<'_, '_>,
        workspace: &mut AiSearchWorkspace,
        orders: &mut Vec<CombatOrder>,
    ) {
        let Some(target) = brain.target else {
            brain.clear_order();
            return;
        };
        let distance = length(delta(own.position, target.position));
        let id = own.id;
        if brain.direct_sighting().is_some() && effectiveness.is_some() {
            brain.enemy_weapon = Some((target.id, self.observed_weapon_type(target.id, frame)));
        } else if brain.enemy_weapon.is_some_and(|(id, _)| id != target.id) {
            brain.enemy_weapon = None;
        }
        let enemy_weapon = brain.enemy_weapon.map_or(0, |(_, kind)| kind);
        let weapon = self.choose_npc_firearm(
            id,
            distance,
            frame.inventory,
            frame.settings,
            effectiveness.map(|model| (model, enemy_weapon)),
        );
        let gun = weapon.and_then(|id| self.server_items.get(&id));
        let spec = gun.map(|gun| frame.inventory.server_weapon_spec(gun));
        let range = gun.zip(spec.as_ref()).map_or(0., |(gun, spec)| {
            frame
                .settings
                .read_f32(&gun.section, "max_radius", spec.range_meters)
                .min(spec.range_meters)
        });
        let retreat = panic || weapon.is_none();
        let reload = gun.is_some_and(|gun| gun.ammo_elapsed == 0 || gun.jammed);
        let ready_to_detour = gun.is_some_and(|gun| {
            !gun.jammed
                && f32::from(gun.ammo_elapsed) > f32::from(gun.ammo_magsize) * DETOUR_AMMO_FRACTION
        });
        let pick_distance = if target.visible {
            distance
        } else {
            range.min(distance.max(FIRE_MIN_DIST))
        };
        let height_diff = (own.position[1] - target.position[1]).abs();
        let weapon_type = gun.map(|g| frame.settings.read_i32(&g.section, "ef_weapon_type", 0));
        let make_sense = stalker_fire_make_sense(
            target.visible,
            target.observed_at,
            frame.now,
            pick_distance,
            distance,
            height_diff,
            weapon_type.unwrap_or(0),
        );
        let mut shot_clear = self
            .npc_shot_direction(own.eye(), target, id, frame.bvh)
            .is_some();
        if !target.visible && make_sense {
            shot_clear = self
                .npc_suppression_shot_direction(own.eye(), target, id, frame.bvh)
                .is_some();
        }
        let mut action =
            choose_action(target.visible, retreat, reload, distance, range, shot_clear);
        if !target.visible
            && make_sense
            && shot_clear
            && !retreat
            && !reload
            && distance <= range
            && action == NpcCombatAction::Search
        {
            action = NpcCombatAction::Fire;
        }
        if under_fire
            && matches!(action, NpcCombatAction::Fire | NpcCombatAction::Search)
            && let Some(graph) = frame.graph
            && let Some(here) = graph.find_vertex_by_position(own.position)
            && let Some(goal) = self.cached_cover_goal(
                brain,
                graph,
                here,
                own,
                target,
                NpcCombatAction::Cover,
                frame,
                workspace,
            )
        {
            action = NpcCombatAction::Cover;
            self.set_combat_path(id, brain, graph, here, goal, workspace);
            brain.action = action;
            brain.reload = None;
            return;
        }
        if action == NpcCombatAction::Search
            && !make_sense
            && let Some(graph) = frame.graph
            && let Some(here) = graph.find_vertex_by_position(own.position)
            && let Some(last_seen) = graph.find_vertex_by_position(target.position)
            && here == last_seen
            && let Some(goal) = self.cached_cover_goal(
                brain,
                graph,
                here,
                own,
                target,
                NpcCombatAction::Cover,
                frame,
                workspace,
            )
        {
            action = NpcCombatAction::Cover;
            self.set_combat_path(id, brain, graph, here, goal, workspace);
            brain.action = action;
            brain.reload = None;
            return;
        }
        if action == NpcCombatAction::Search
            && let Some(graph) = frame.graph
            && let Some(here) = graph.find_vertex_by_position(own.position)
            && let Some(last_seen) = graph.find_vertex_by_position(target.position)
        {
            let observation = (target.id, target.observed_at);
            if brain.action == NpcCombatAction::Detour
                && brain.detour_observation == Some(observation)
                && brain.waypoint < brain.path.len()
            {
                return;
            }
            if can_detour
                && ready_to_detour
                && here == last_seen
                && brain.detour_observation != Some(observation)
            {
                brain.detour_observation = Some(observation);
                if let Some(goal) =
                    self.detour_goal(id, graph, here, target.position, range, workspace)
                {
                    self.set_combat_path(id, brain, graph, here, goal, workspace);
                    if brain.path.len() > 1 {
                        brain.action = NpcCombatAction::Detour;
                        return;
                    }
                }
            }
        }
        brain.action = action;

        if action == NpcCombatAction::Reload {
            let gun_id = weapon.unwrap();
            let finish = brain
                .reload
                .as_ref()
                .filter(|(id, _)| *id == gun_id)
                .map(|(_, time)| time.end);
            if finish.is_some_and(|time| frame.now >= time) {
                orders.push(CombatOrder::Reload(id));
                brain.reload = None;
            } else if finish.is_none() {
                let duration = spec.as_ref().unwrap().reload_duration_sec.max(THINK_PERIOD);
                brain.reload = Some((gun_id, frame.now..frame.now + duration));
            }
        } else {
            brain.reload = None;
        }

        let look = delta(own.position, target.position);
        if look[0].hypot(look[2]) > f32::EPSILON {
            let entity = self.entities.get_mut(&id).unwrap();
            let yaw = look[0].atan2(look[2]);
            if (entity.angle[1] - yaw).abs() > 0.001 {
                entity.angle[1] = yaw;
                entity.dirty_net_sync = true;
            }
        }

        let goal = frame.graph.and_then(|graph| {
            let here = graph.find_vertex_by_position(own.position)?;
            match action {
                NpcCombatAction::Advance | NpcCombatAction::Search => graph
                    .find_vertex_by_position(target.position)
                    .map(|goal| (here, goal)),
                NpcCombatAction::Cover | NpcCombatAction::Retreat => self
                    .cached_cover_goal(brain, graph, here, own, target, action, frame, workspace)
                    .map(|goal| (here, goal)),
                _ => None,
            }
        });
        if let Some((here, goal)) = goal {
            self.set_combat_path(id, brain, frame.graph.unwrap(), here, goal, workspace);
        } else {
            brain.path.clear();
            brain.goal = None;
        }
    }

    pub(super) fn set_combat_path(
        &self,
        id: u16,
        brain: &mut Brain,
        graph: &LevelGraph,
        here: u32,
        goal: u32,
        workspace: &mut AiSearchWorkspace,
    ) {
        if brain.goal == Some(goal) && !brain.path.is_empty() {
            return;
        }
        brain.goal = Some(goal);
        let params = AiSearchParams {
            max_iteration_count: 6000,
            max_visited_node_count: 8000,
            ..Default::default()
        };
        let zones = self.movement_zones(&self.entities[&id]);
        brain.path = graph
            .find_path_astar_restricted_nodes(here, goal, &params, workspace, |node, pos| {
                spatial::cell_allowed(graph, &zones, node, pos)
            })
            .map_or_else(Vec::new, |result| result.path);
        brain.waypoint = 1;
    }

    pub(super) fn observed_weapon_type(&self, enemy: u16, frame: &CombatFrame<'_, '_>) -> u32 {
        use crate::ui_inventory::EquipmentSlot;

        let entity = &self.entities[&enemy];
        let kind = |section| frame.settings.read_i32(section, "ef_weapon_type", 0).max(0) as u32;
        if entity.role == EntityRole::Mutant {
            return kind(&entity.section);
        }
        let slotted_actor_items = frame.inventory.items.iter().filter_map(|item| {
            matches!(
                item.equipped_slot,
                Some(
                    EquipmentSlot::PrimaryWeapon
                        | EquipmentSlot::SecondaryWeapon
                        | EquipmentSlot::Pistol
                        | EquipmentSlot::NativeSlot(_)
                )
            )
            .then_some(item.source_id)
            .flatten()
            .and_then(|id| u16::try_from(id).ok())
        });
        let slotted_npc_item = self.npc_weapons.get(&enemy).map(|weapon| weapon.id);
        let weapon_ids = slotted_actor_items
            .filter(|_| entity.role == EntityRole::LocalHostActor)
            .chain(slotted_npc_item);
        weapon_ids
            .filter_map(|id| self.server_items.get(&id))
            .filter(|gun| {
                gun.parent_id == enemy && gun.online && gun.ammo_magsize > 0 && !gun.is_ammo_box()
            })
            .filter(|gun| {
                self.npc_compatible_rounds(gun, frame.settings) > u32::from(gun.ammo_magsize / 10)
            })
            .map(|gun| kind(&gun.section))
            .max()
            .unwrap_or(0)
    }

    pub(super) fn choose_npc_firearm(
        &mut self,
        npc: u16,
        distance: f32,
        inventory: &InventoryManager,
        settings: &OwnedLtxDocument,
        effectiveness: Option<(&WeaponEffectiveness, u32)>,
    ) -> Option<u16> {
        let mut best: Option<(u16, (bool, bool, bool, i32), Option<f32>)> = None;
        for gun in self.server_items.values().filter(|gun| {
            gun.parent_id == npc
                && gun.online
                && gun.ammo_magsize > 0
                && !gun.is_ammo_box()
                && !gun.grenade_mode
                && gun.class() != "WP_KNIFE"
                && gun.section != "wpn_dynamo_hand"
        }) {
            let loaded = gun.ammo_elapsed > 0;
            let spec = if loaded {
                inventory.server_weapon_spec(gun)
            } else {
                let Some((ammo_type, _)) = self.npc_reload_ammo(gun, settings) else {
                    continue;
                };
                if ammo_type == gun.ammo_type {
                    inventory.server_weapon_spec(gun)
                } else {
                    let mut reloaded = gun.clone();
                    reloaded.ammo_type = ammo_type;
                    inventory.server_weapon_spec(&reloaded)
                }
            };
            if !spec.operation.as_ref().is_some_and(|op| op.speed > 0.) {
                continue;
            }
            let range = settings
                .read_f32(&gun.section, "max_radius", spec.range_meters)
                .min(spec.range_meters);
            let min = settings.read_f32(&gun.section, "min_radius", 0.);
            let score = (
                distance >= min && distance <= range,
                loaded && !gun.jammed,
                self.npc_weapons.get(&npc).is_some_and(|w| w.id == gun.id),
                settings.read_i32(&gun.section, "cost", 0),
            );
            let native = effectiveness.and_then(|(model, enemy)| {
                let kind = settings.read_i32(&gun.section, "ef_weapon_type", -1);
                (1..=12)
                    .contains(&kind)
                    .then(|| model.score(kind as u32, enemy, distance))
            });
            let better = best.is_none_or(
                |(_, previous @ (_, _, _, previous_cost), previous_native)| match (
                    native,
                    previous_native,
                ) {
                    (Some(a), Some(b)) if (a - b).abs() < 0.00001 => score.3 > previous_cost,
                    (Some(a), Some(b)) => a > b,
                    (Some(_), None) => true,
                    (None, Some(_)) => false,
                    (None, None) => score > previous,
                },
            );
            if better {
                best = Some((gun.id, score, native));
            }
        }
        let (id, _, _) = best?;
        self.select_npc_weapon(npc, id).then_some(id)
    }

    pub(super) fn npc_suppression_shot_direction(
        &self,
        from: [f32; 3],
        target: NpcContact,
        _npc: u16,
        _bvh: &CformBvh<'_>,
    ) -> Option<[f32; 3]> {
        if target.visible {
            return None;
        }
        let center = torso(target.position, 1.);
        let direction = delta(from, center);
        let distance = length(direction);
        (distance > 0.04).then_some(direction)
    }

    pub(super) fn npc_shot_direction(
        &self,
        from: [f32; 3],
        target: NpcContact,
        npc: u16,
        bvh: &CformBvh<'_>,
    ) -> Option<[f32; 3]> {
        if !target.visible {
            return None;
        }
        let center = torso(target.position, 1.);
        let direction = delta(from, center);
        let distance = length(direction);
        if distance <= 0.04 || !clear_ray(bvh, from, center) {
            return None;
        }
        let hit = raycast_alife_entities(
            self,
            from,
            direction.map(|v| v / distance),
            distance,
            Some(npc),
            false,
        )?;
        (hit.0 == target.id).then_some(direction)
    }

    fn cached_cover_goal(
        &self,
        brain: &mut Brain,
        graph: &LevelGraph,
        here: u32,
        own: &Candidate,
        target: NpcContact,
        action: NpcCombatAction,
        frame: &CombatFrame<'_, '_>,
        workspace: &mut AiSearchWorkspace,
    ) -> Option<u32> {
        let retreat = action == NpcCombatAction::Retreat;
        let teammates = if retreat {
            Vec::new()
        } else {
            self.online_squad_positions(own.id)
        };
        let occupancy_penalty = |goal: Option<u32>| {
            goal.and_then(|id| graph.vertex_position(id))
                .map_or(0., |position| cover_occupancy_penalty(position, &teammates))
        };
        if let Some(search) = brain.cover_search
            && search.contact.id == target.id
            && search.action == action
            && frame.now < search.refresh_at
            && length(delta(search.contact.position, target.position))
                <= graph.header.cell_size * 2.
            && occupancy_penalty(search.goal) == search.occupancy_penalty
        {
            return search.goal;
        }
        let goal = self.cover_goal(
            &self.movement_zones(&self.entities[&own.id]),
            graph,
            here,
            own.position,
            target.position,
            frame.bvh,
            retreat,
            &teammates,
            workspace,
        );
        // CCoverEvaluator applies time inertia. Requery promptly if the threat moves.
        let refresh = frame.now + if retreat { 3. } else { 1. };
        brain.cover_search = Some(CoverSearch {
            contact: target,
            action,
            refresh_at: refresh,
            occupancy_penalty: occupancy_penalty(goal),
            goal,
        });
        goal
    }

    pub(super) fn cover_goal(
        &self,
        zones: &[SpatialZone<'_>],
        graph: &LevelGraph,
        here: u32,
        own: [f32; 3],
        threat: [f32; 3],
        bvh: &CformBvh<'_>,
        retreat: bool,
        teammates: &[[f32; 3]],
        workspace: &mut AiSearchWorkspace,
    ) -> Option<u32> {
        let params = AiSearchParams {
            max_range: if retreat { 30. } else { 16. },
            max_iteration_count: if retreat { 1600 } else { 800 },
            ..Default::default()
        };
        let current = length(delta(threat, own));
        let mut best: Option<(u32, f32)> = None;
        for (id, cost) in graph.flood_level(here, &params, None, workspace) {
            let pos = graph.vertex_position(id).unwrap();
            let difference = delta(pos, threat);
            let distance = length(difference);
            if (retreat && distance <= current + graph.header.cell_size)
                || !spatial::cell_allowed(graph, zones, id, pos)
            {
                continue;
            }
            let yaw = -difference[0].atan2(difference[2]);
            let exposed = graph
                .cover_in_direction(id, yaw, true)
                .unwrap_or(1.)
                .min(graph.cover_in_direction(id, yaw, false).unwrap_or(1.));
            let score = if retreat {
                // CCoverEvaluatorFarFromEnemy maximizes distance from the last
                // known enemy among the available cover points.
                -distance
            } else {
                exposed + cost / params.max_range + cover_occupancy_penalty(pos, teammates)
            };
            if exposed < 1.
                && best.is_none_or(|(_, old)| score < old)
                && !clear_ray(bvh, torso(threat, 1.65), torso(pos, 1.))
            {
                best = Some((id, score));
            }
        }
        best.map(|(id, _)| id)
    }

    /// CStalkerActionDetourEnemy prefers the direction where the enemy's last
    /// vertex offers the weakest cover over a half-circle.
    fn detour_goal(
        &self,
        npc: u16,
        graph: &LevelGraph,
        here: u32,
        threat: [f32; 3],
        effective_range: f32,
        workspace: &mut AiSearchWorkspace,
    ) -> Option<u32> {
        let angle = (0..360)
            .map(|degree| (degree as f32).to_radians())
            .max_by(|a, b| {
                let score = |angle| {
                    cover_sector_area(graph, here, angle, true)
                        .max(cover_sector_area(graph, here, angle, false))
                };
                score(*a).total_cmp(&score(*b))
            })?;
        let (sine, cosine) = angle.sin_cos();
        let zones = self.movement_zones(&self.entities[&npc]);
        for radius in [10., 30.] {
            let params = AiSearchParams {
                max_range: radius,
                max_iteration_count: 1600,
                ..Default::default()
            };
            let mut best: Option<(u32, f32)> = None;
            for (id, _) in graph.flood_level(here, &params, None, workspace) {
                let Some(pos) = graph.vertex_position(id) else {
                    continue;
                };
                let direction = delta(threat, pos);
                let distance = length(direction);
                if id == here
                    || distance <= graph.header.cell_size
                    || distance >= effective_range
                    || !spatial::cell_allowed(graph, &zones, id, pos)
                {
                    continue;
                }
                let cosine_to_open_side = (-direction[0] * sine + direction[2] * cosine) / distance;
                if best.is_none_or(|(_, score)| cosine_to_open_side > score) {
                    best = Some((id, cosine_to_open_side));
                }
            }
            if let Some((id, _)) = best {
                return Some(id);
            }
        }
        None
    }

    pub(super) fn move_combatant(
        &mut self,
        id: u16,
        brain: &mut Brain,
        monster: Option<&monster::MonsterProfile>,
        boar: Option<&boar::BoarProfile>,
        frame: &CombatFrame<'_, '_>,
    ) {
        let Some(graph) = frame.graph else { return };
        let Some(&next) = brain.path.get(brain.waypoint) else {
            if brain.controller.take().is_some() {
                self.entities.get_mut(&id).unwrap().velocity = [0.; 3];
            }
            return;
        };
        let entity = &self.entities[&id];
        let Some(point) = graph.vertex_position(next) else {
            return;
        };
        let step = delta(entity.position, point);
        let distance = step[0].hypot(step[2]);
        if distance < 0.1 {
            brain.waypoint += 1;
            return;
        }
        let crouch = brain.action == NpcCombatAction::Cover;
        let speeds = frame
            .settings
            .read_str(&entity.section, "movement_speeds")
            .unwrap_or("");
        let condition = frame
            .settings
            .read_str(&entity.section, "condition_sect")
            .unwrap_or("");
        let limping = entity.health < frame.settings.read_f32(condition, "limping_threshold", 0.);
        let key = match (crouch, limping) {
            (true, true) => "danger_crouch_walk_forward",
            (true, false) => "danger_crouch_run_forward",
            (false, true) => "danger_stand_walk_forward",
            (false, false) => "danger_stand_run_forward",
        };
        let speed = boar
            .map(|profile| profile.speed(entity.health))
            .or_else(|| monster.map(|profile| profile.speed(entity.health)))
            .unwrap_or_else(|| frame.settings.read_f32(speeds, key, 0.));
        let dt = frame.dt.clamp(0.001, 0.05);
        let controller = brain.controller.get_or_insert_with(|| {
            if let Some(profile) = boar {
                profile.controller(entity.position)
            } else if let Some(profile) = monster {
                profile.controller(entity.position)
            } else {
                StalkerController::new(entity.position)
            }
        });
        controller.feet_position = entity.position;
        controller.step(
            [step[0] / distance, step[2] / distance],
            speed.min(distance / dt),
            false,
            crouch,
            dt,
            Some(frame.bvh),
        );
        let pos = controller.feet_position;
        let Some(node) = graph.find_vertex_by_position(pos) else {
            brain.path.clear();
            brain.goal = None;
            brain.cover_search = None;
            return;
        };
        let zones = self.movement_zones(entity);
        if !spatial::default_destination_allowed(&zones, pos)
            || !spatial::cell_allowed(graph, &zones, next, point)
            || (pos[1] - graph.vertex_position(node).unwrap()[1]).abs() > 0.7
        {
            brain.path.clear();
            brain.goal = None;
            brain.cover_search = None;
            return;
        }
        let yaw = ((monster.is_some() || boar.is_some())
            && brain.action == NpcCombatAction::Retreat)
            .then(|| step[0].atan2(step[2]));
        self.commit_combat_motion(id, frame, node, controller, yaw);
    }

    pub(super) fn commit_combat_motion(
        &mut self,
        id: u16,
        frame: &CombatFrame<'_, '_>,
        node: u32,
        controller: &StalkerController,
        yaw: Option<f32>,
    ) {
        let pos = controller.feet_position;
        let game_vertex = frame
            .cross
            .and_then(|cross| cross.game_vertex_for_level_vertex(node))
            .map(|cell| cell.game_vertex_id)
            .or_else(|| self.resolve_local_game_vertex(node));
        let entity = self.entities.get_mut(&id).unwrap();
        entity.position = pos;
        if let Some(yaw) = yaw {
            entity.angle[1] = yaw;
        }
        entity.velocity = controller.velocity;
        entity.level_vertex_id = node;
        if let Some(game_vertex) = game_vertex {
            entity.game_vertex_id = game_vertex;
        }
        entity.dirty_net_sync = true;
        for item in self
            .server_items
            .values_mut()
            .filter(|item| item.parent_id == id)
        {
            item.level_vertex_id = entity.level_vertex_id;
            item.game_vertex_id = entity.game_vertex_id;
        }
        self.reposition_server_items_for_parent(id, pos);
    }
}

// CCoverEvaluatorBest penalizes a position for each teammate within 1.5 m.
pub(super) fn cover_occupancy_penalty(position: [f32; 3], teammates: &[[f32; 3]]) -> f32 {
    teammates
        .iter()
        .filter(|&&other| length(delta(position, other)) < 1.5)
        .count() as f32
        * 1000.
}

// Integral of the squared, linearly interpolated cover values across the
// native +/- 90 degree sector. Split the interval at cardinal directions.
fn cover_sector_area(graph: &LevelGraph, node: u32, center: f32, high: bool) -> f32 {
    let mut from = center - FRAC_PI_2;
    let end = center + FRAC_PI_2;
    let cover = |yaw| graph.cover_in_direction(node, yaw, high).unwrap_or(0.);
    let mut area = 0.;
    let mut next_axis = (from / FRAC_PI_2).floor() + 1.;
    while from < end {
        let to = (next_axis * FRAC_PI_2).min(end);
        let (a, b) = (cover(from), cover(to));
        area += (to - from) * (a * a + a * b + b * b) / 6.;
        from = to;
        next_axis += 1.;
    }
    area
}
