use super::*;

#[derive(Default)]
pub(super) struct Motions {
    clips: [Option<(MonsterMotion, f32)>; 3],
    power: Option<f32>,
    first: Option<(String, f32)>,
}

impl Motions {
    pub(super) fn collect(
        &mut self,
        species: &str,
        name: &str,
        motion: MonsterMotion,
        duration: f32,
        params: Option<&str>,
    ) -> bool {
        let names = match species {
            "dog" => ["jump_ataka_01", "jump_ataka_02", "jump_ataka_03"],
            "cat" | "pseudodog" => ["run_jamp_0", "run_jamp_1", "run_jamp_2"],
            _ => return false,
        };
        let power = params
            .and_then(|s| AttackClip::read(s, duration))
            .map(|a| a.power);
        // AA_reload skips unknown motions and iterates sorted INI keys.
        // AA_GetParams returns its first entry after VERIFY3 in release builds.
        if species == "cat"
            && let Some(p) = power
            && self
                .first
                .as_ref()
                .is_none_or(|(key, _)| name < key.as_str())
        {
            self.first = Some((name.into(), p));
        }
        let Some(i) = names.iter().position(|&n| n == name) else {
            return false;
        };
        if !duration.is_finite() || duration <= 0. || self.clips[i].is_some() {
            return false;
        }
        self.clips[i] = Some((motion, duration));
        if i == 1 {
            self.power = power;
        }
        true
    }

    pub(super) fn finish(
        self,
        doc: &OwnedLtxDocument,
        section: &str,
        species: &str,
    ) -> Option<JumpProfile> {
        let [Some(a), Some(b), Some(c)] = self.clips else {
            return None;
        };
        let read = |key| {
            doc.read_str(section, key)?
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|x| x.is_finite() && *x > 0.)
        };
        let min = read("jump_min_distance")?;
        let max = read("jump_max_distance")?;
        if min > max {
            return None;
        }
        Some(JumpProfile {
            dog: species == "dog",
            clips: [a, b, c],
            power: self.power.or_else(|| self.first.map(|(_, p)| p))?,
            delay: doc.read_str(section, "jump_delay")?.trim().parse().ok()?,
            factor: read("jump_factor")?,
            min,
            max,
            angle: read("jump_max_angle")?,
            height: read("jump_max_height")?,
            trace: read("jump_hit_trace_range")?,
            ground: read("jump_ground_trace_range")?,
            runout: read("jump_build_line_distance")?,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct JumpProfile {
    dog: bool,
    clips: [(MonsterMotion, f32); 3],
    power: f32,
    delay: u32,
    factor: f32,
    min: f32,
    max: f32,
    angle: f32,
    height: f32,
    trace: f32,
    ground: f32,
    runout: f32,
}

impl JumpProfile {
    fn allowed(&self, d: [f32; 3], yaw: f32, leader: bool, aggressive: bool, elapsed: f32) -> bool {
        let min = if aggressive {
            self.min.min(1.)
        } else {
            self.min
        };
        let delay = if aggressive {
            self.delay.div_ceil(3)
        } else {
            self.delay
        };
        let angle = d[0].atan2(d[2]) - yaw;
        (!self.dog || leader || aggressive)
            && elapsed >= delay as f32 / 1000.
            && (min..=self.max).contains(&length(d))
            && d[1].abs() <= self.height
            && angle.sin().atan2(angle.cos()).abs() <= self.angle
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Prepare,
    Glide,
    Land,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Jump {
    target: u16,
    aim: [f32; 3],
    stage: Stage,
    started: f32,
    duration: f32,
    motion: MonsterMotion,
    direction: [f32; 2],
    speed: f32,
    hit: bool,
}
impl Jump {
    pub(super) fn pose(self, now: f32) -> (MonsterMotion, f32, bool) {
        (
            self.motion,
            (now - self.started).clamp(0., self.duration),
            false,
        )
    }
    fn transition(&mut self, stage: Stage, clip: (MonsterMotion, f32), now: f32) {
        self.stage = stage;
        self.started = now;
        (self.motion, self.duration) = clip;
    }
}

impl MonsterState {
    pub(in crate::alife_manager::npc_combat) fn jumping(&self) -> bool {
        self.jump.is_some()
    }
}

fn run_line(
    sim: &AlifeManager,
    source: &LiveAlifeEntity,
    graph: &LevelGraph,
    direction: [f32; 2],
    distance: f32,
) -> bool {
    let [x, y, z] = source.position;
    let end = [x + direction[0] * distance, y, z + direction[1] * distance];
    let Some((nodes, _)) =
        graph.create_straight_path_2d(source.level_vertex_id, source.position, end, true)
    else {
        return false;
    };
    let zones = sim.movement_zones(source);
    sim.jump_node(source, graph, end).is_some()
        && nodes.iter().all(|&n| {
            graph
                .vertex_position(n)
                .is_some_and(|p| spatial::cell_allowed(graph, &zones, n, p))
        })
}

// ThrowMinVelTime and TransferenceToThrowVel from xrPhysics/MathUtils.h.
fn launch_velocity(d: [f32; 3], gravity: f32, factor: f32) -> Option<(f32, [f32; 3])> {
    let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let t = (2. * distance / gravity).sqrt() / factor;
    if !t.is_finite() || t <= 0. {
        return None;
    }
    let mut velocity = d.map(|x| x * t.recip());
    velocity[1] += t * gravity / 2.;
    Some((t, velocity))
}

impl AlifeManager {
    #[cfg(test)]
    pub(crate) fn monster_jump(&self, id: u16) -> Option<(&str, bool)> {
        let state = self.combat.brains.get(&id)?.monster.as_ref()?;
        let j = state.jump?;
        Some((
            &state.animation.libraries[j.motion.library].clips[j.motion.clip].name,
            j.hit,
        ))
    }

    pub(super) fn begin_jump(
        &self,
        id: u16,
        brain: &mut Brain,
        profile: &MonsterProfile,
        frame: &CombatFrame<'_, '_>,
        leader: bool,
    ) -> bool {
        let (Some(cfg), Some(graph), Some(target)) =
            (profile.jump, frame.graph, brain.direct_sighting())
        else {
            return false;
        };
        let state = brain.monster.as_mut().unwrap();
        let source = &self.entities[&id];
        let victim = &self.entities[&target.id];
        let center = torso(target.position, body_center(frame.settings, victim));
        let aggressive = cfg.dog
            && target.position[1] - source.position[1]
                > if victim.role == EntityRole::LocalHostActor && victim.velocity[1] > 0. {
                    1.6
                } else {
                    0.8
                };
        if !cfg.allowed(
            delta(source.position, center),
            source.angle[1],
            leader,
            aggressive,
            state.launched.map_or(f32::INFINITY, |t| frame.now - t),
        ) || self.jump_node(source, graph, target.position).is_none()
        {
            return false;
        }
        let (sin, cos) = source.angle[1].sin_cos();
        let direction = [sin, cos];
        let (motion, mut duration) = cfg.clips[0];
        if !run_line(self, source, graph, direction, profile.run_speed * duration) {
            duration = 0.;
        }
        state.cycle = None;
        state.jump = Some(Jump {
            target: target.id,
            aim: target.position,
            stage: Stage::Prepare,
            started: frame.now,
            duration,
            motion,
            direction,
            speed: profile.run_speed,
            hit: false,
        });
        brain.path.clear();
        brain.goal = None;
        brain.action = NpcCombatAction::Advance;
        true
    }

    fn jump_node(
        &self,
        source: &LiveAlifeEntity,
        graph: &LevelGraph,
        pos: [f32; 3],
    ) -> Option<u32> {
        let node = graph.find_vertex_by_position(pos)?;
        let zones = self.movement_zones(source);
        (spatial::default_destination_allowed(&zones, pos)
            && graph
                .vertex_position(node)
                .is_some_and(|p| spatial::cell_allowed(graph, &zones, node, p)))
        .then_some(node)
    }

    pub(in crate::alife_manager::npc_combat) fn step_jump(
        &mut self,
        id: u16,
        brain: &mut Brain,
        profile: &MonsterProfile,
        frame: &CombatFrame<'_, '_>,
        orders: &mut Vec<CombatOrder>,
    ) -> bool {
        let visible = brain.direct_sighting();
        let Some(state) = brain.monster.as_mut() else {
            return false;
        };
        let Some(mut j) = state.jump.take() else {
            return false;
        };
        let (Some(graph), Some(cfg)) = (frame.graph, profile.jump) else {
            return false;
        };
        let source = &self.entities[&id];
        let dt = frame.dt.clamp(0.001, 0.05);
        let ctrl = brain
            .controller
            .get_or_insert_with(|| profile.controller(source.position));
        ctrl.feet_position = source.position;
        let mut launch = false;
        let done = frame.now - j.started >= j.duration;
        match j.stage {
            Stage::Prepare => {
                if visible.is_none_or(|t| t.id != j.target) {
                    return false;
                };
                if done {
                    let d = delta(source.position, j.aim);
                    let horizontal = d[0].hypot(d[2]);
                    let gravity = ctrl.config.gravity;
                    let Some((t, velocity)) = launch_velocity(d, gravity, cfg.factor) else {
                        return false;
                    };
                    if horizontal <= f32::EPSILON
                        || t < dt
                        || self.jump_node(source, graph, j.aim).is_none()
                    {
                        return false;
                    }
                    if !ctrl.grounded {
                        ctrl.step([0.; 2], 0., false, false, dt, Some(frame.bvh));
                        if !ctrl.grounded {
                            return false;
                        }
                    }
                    j.direction = [d[0] / horizontal, d[2] / horizontal];
                    j.speed = velocity[0].hypot(velocity[2]);
                    j.transition(Stage::Glide, cfg.clips[1], frame.now);
                    j.motion.speed *= j.duration / t;
                    j.duration = t;
                    ctrl.config.jump_impulse = velocity[1];
                    launch = true;
                    state.launched = Some(frame.now);
                }
            }
            Stage::Glide if ctrl.grounded && done => {
                let origin = torso(source.position, profile.body[1]);
                if frame
                    .bvh
                    .raycast_nearest(origin, [0., -1., 0.], cfg.ground, false)
                    .is_none()
                    || !run_line(self, source, graph, j.direction, cfg.runout)
                {
                    return false;
                }
                j.transition(Stage::Land, cfg.clips[2], frame.now);
                j.speed = profile.run_speed;
            }
            Stage::Land if done && ctrl.grounded => {
                return false;
            }
            _ => {}
        }
        let speed = if j.stage == Stage::Glide && !launch && ctrl.grounded {
            0.
        } else {
            j.speed
        };
        ctrl.step(j.direction, speed, launch, false, dt, Some(frame.bvh));
        let mut pos = ctrl.feet_position;
        let node = if let Some(node) = self.jump_node(source, graph, pos) {
            node
        } else {
            // Reject lateral movement across a restriction, but keep gravity active.
            pos[0] = source.position[0];
            pos[2] = source.position[2];
            ctrl.feet_position = pos;
            ctrl.velocity[0] = 0.;
            ctrl.velocity[2] = 0.;
            j.speed = 0.;
            source.level_vertex_id
        };
        let yaw = j.direction[0].atan2(j.direction[1]);
        self.commit_combat_motion(id, frame, node, ctrl, Some(yaw));
        if !j.hit
            && brain.target.is_some_and(|t| t.id == j.target)
            && let Some(victim) = self
                .entities
                .get(&j.target)
                .filter(|v| v.online && v.health > 0.)
        {
            let origin = torso(pos, profile.body[1]);
            let center = torso(victim.position, body_center(frame.settings, victim));
            let arc = [-std::f32::consts::FRAC_PI_6, std::f32::consts::FRAC_PI_6];
            let d = delta(pos, victim.position);
            let dir = [j.direction[0], 0., j.direction[1]];
            if d[0].hypot(d[2]) <= cfg.trace + crate::hud_weapon::ALIFE_TORSO_RADIUS
                && clear_ray(frame.bvh, origin, center)
                && ((length(d) <= cfg.trace
                    && in_hit_arc(-d[0].atan2(d[2]), -yaw, arc)
                    && in_hit_arc(d[1].atan2(d[0].hypot(d[2])), 0., arc))
                    || raycast_alife_entities(self, origin, dir, cfg.trace, Some(id), false)
                        .is_some_and(|(other, range, _)| other == j.target && range < cfg.trace))
            {
                orders.push(CombatOrder::MeleeHit {
                    source: id,
                    victim: j.target,
                    power: cfg.power,
                });
                j.hit = true;
            }
        }
        brain.action = if j.stage == Stage::Prepare {
            NpcCombatAction::Advance
        } else {
            NpcCombatAction::Melee
        };
        state.jump = Some(j);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jump_launch_velocity_and_time_reach_the_selected_point() {
        for d in [[4., 0., 0.], [-3., 2., 4.], [1., -1., -5.]] {
            let (time, v) = launch_velocity(d, 9.81, 2.).unwrap();
            let mut end = v.map(|x| x * time);
            end[1] -= 0.5 * 9.81 * time * time;
            for (p, q) in end.into_iter().zip(d) {
                assert!((p - q).abs() < 1e-5);
            }
        }
        assert!(launch_velocity([0.; 3], 9.81, 2.).is_none());
    }
    #[test]
    fn jump_checks_leadership_cooldown_height_and_heading() {
        let clip = (
            MonsterMotion {
                clip: 0,
                library: 0,
                speed: 1.,
            },
            0.5,
        );
        let cfg = JumpProfile {
            dog: true,
            clips: [clip; 3],
            power: 0.4,
            delay: 3001,
            factor: 2.,
            min: 2.,
            max: 7.,
            angle: 0.55,
            height: 3.,
            trace: 2.,
            ground: 1.5,
            runout: 7.,
        };
        let straight = [0., 0., 5.];
        assert!(!cfg.allowed(straight, 0., false, false, 10.));
        assert!(!cfg.allowed(straight, 0., true, false, 3.));
        assert!(cfg.allowed(straight, 0., true, false, 3.001));
        assert!(!cfg.allowed(straight, 0., false, true, 1.));
        assert!(cfg.allowed([0., 0., 1.], 0., false, true, 1.001));
        assert!(!cfg.allowed([0., 3.1, 2.], 0., true, true, 10.));
        assert!(!cfg.allowed(straight, 0.56, true, false, 10.));
        assert!(cfg.allowed(straight, std::f32::consts::TAU - 0.54, true, false, 10.));
        assert!(!cfg.allowed([0., 0., 7.1], 0., true, false, 10.));
    }
}
