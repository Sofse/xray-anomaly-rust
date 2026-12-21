use super::*;
mod jump;
use crate::alife_manager::HomeWalk;
use jump::{Jump, JumpProfile};
use std::sync::Arc;
use xray_formats::vfs_bridge::load_ogf_from_vfs;
use xray_formats::{
    ogf::{BonePoseMatrices, OgfModel},
    omf::OmfMotions,
    skinning::{BonePalette, SkinnedMeshPart, skin_ogf_hierarchy},
};
use xray_vfs::normalize_virtual_path;

#[derive(Clone, Debug)]
pub(super) struct MonsterProfile {
    attacks: Vec<AttackClip>,
    jump: Option<JumpProfile>,
    animation: Arc<MonsterAnimation>,
    min_distance: f32,
    max_distance: f32,
    min_adapted_distance: f32,
    distance_step: f32,
    run_speed: f32,
    injured_speed: f32,
    injured_threshold: f32,
    body: [f32; 3],
    pub(super) panic_threshold: f32,
    hit_range: f32,
    sound_range: f32,
}

#[derive(Debug)]
struct MonsterAnimation {
    model: OgfModel,
    bind_pose: Vec<BonePoseMatrices>,
    libraries: Vec<OmfMotions>,
    locomotion: BTreeMap<MonsterGait, MonsterMotion>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum MonsterGait {
    #[default]
    Idle,
    InjuredIdle,
    Walk,
    InjuredWalk,
    Smelling,
    Run,
    InjuredRun,
}

impl MonsterGait {
    fn variant(species: &str, name: &str) -> Option<(Self, u32)> {
        let run = if matches!(species, "boar" | "cat") {
            "stand_run_fwd_"
        } else {
            "stand_run_"
        };
        [
            (Self::Idle, "stand_idle_"),
            (Self::Walk, "stand_walk_fwd_"),
            (
                Self::InjuredWalk,
                if matches!(species, "boar" | "flesh") {
                    "stand_walk_fwd_dmg_"
                } else {
                    "stand_walk_dmg_"
                },
            ),
            (Self::Smelling, "stand_walk_smelling_"),
            (Self::Run, run),
            (Self::InjuredIdle, "stand_idle_dmg_"),
            (Self::InjuredRun, "stand_run_dmg_"),
        ]
        .into_iter()
        .find_map(|(gait, prefix)| match (gait, species) {
            (Self::Smelling, s) if s != "dog" => None,
            (Self::InjuredRun | Self::InjuredWalk, "tushkano") => None,
            (Self::InjuredIdle, s) if s != "cat" => None,
            _ => Some((gait, name.strip_prefix(prefix)?.parse().ok()?)),
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct MonsterMotion {
    library: usize,
    clip: usize,
    speed: f32,
}

#[derive(Clone, Copy, Debug)]
struct AttackClip {
    duration: f32,
    impact_at: f32,
    motion: Option<MonsterMotion>,
    power: f32,
    yaw: [f32; 2],
    pitch: [f32; 2],
    reach: f32,
}

#[derive(Clone, Debug)]
pub(super) struct MonsterState {
    cycle: Option<AttackCycle>,
    jump: Option<Jump>,
    launched: Option<f32>,
    animation: Arc<MonsterAnimation>,
    distance: f32,
    previous_hit: Option<bool>,
    pub(super) gait: MonsterGait,
    gait_started_at: f32,
}

#[derive(Clone, Copy, Debug)]
struct AttackCycle {
    clip: AttackClip,
    started_at: f32,
    delivered: bool,
}

impl AttackCycle {
    fn impact(&mut self, now: f32) -> Option<AttackClip> {
        if self.delivered || now - self.started_at < self.clip.impact_at {
            return None;
        }
        self.delivered = true;
        Some(self.clip)
    }
}

// CBaseMonster initializes EnemyMemory with 20000 ms for these families.
pub(super) const MEMORY: f32 = 20.;

// CMonsterEnemyMemory::find_best_enemy first compares contacts at home,
// then danger. Use only the position recorded by perception.
pub(super) fn select_enemy(
    brain: &Brain,
    from: [f32; 3],
    now: f32,
    home: Option<([f32; 3], f32)>,
    relation: impl Fn(u16) -> Option<u8>,
    alive: impl Fn(u16) -> bool,
) -> Option<NpcContact> {
    let mut best = None;
    let mut priority = (false, 0.);
    for contact in brain.contacts(now, MEMORY).filter(|contact| alive(contact.id)) {
        let Some(kind @ (2 | 3)) = relation(contact.id) else {
            continue;
        };
        let at_home =
            home.is_none_or(|(center, radius)| length(delta(center, contact.position)) < radius);
        let distance = length(delta(from, contact.position));
        let danger = f32::from(1 + kind * kind * kind) / (1. + distance);
        if (at_home, danger) > priority {
            best = Some(contact);
            priority = (at_home, danger);
        }
    }
    best
}

impl MonsterProfile {
    pub(super) fn feels_hit(&self, from: [f32; 3], hit: &NpcContact, now: f32) -> bool {
        now - hit.observed_at < 1. && length(delta(from, hit.position)) < self.hit_range
    }

    pub(super) fn feels_sound(&self, from: [f32; 3], sound: [f32; 3]) -> bool {
        let [x, y, z] = delta(from, sound);
        y.abs() < 10. && x.hypot(z) < self.sound_range
    }

    pub(super) fn load(
        vfs: &VirtualFileSystem,
        doc: &OwnedLtxDocument,
        section: &str,
        visual: &str,
    ) -> Option<Self> {
        let visual = normalize_virtual_path(visual)
            .ok()?
            .replace(char::from(b'\\'), "/");
        let mut path = if visual.starts_with("meshes/") {
            visual
        } else {
            format!("meshes/{visual}")
        };
        if !path.ends_with(".ogf") {
            path.push_str(".ogf");
        }
        let model = load_ogf_from_vfs(vfs, &path).ok()?;
        let skeleton = model.skeleton.as_ref()?;
        let species = doc.read_str(section, "species")?;
        let params = doc.read_str(section, "attack_params")?;
        let bind_pose = skeleton.compute_bind_pose_matrices()?;
        let mut jumps = jump::Motions::default();
        let mut variants = BTreeMap::new();
        let mut libraries = Vec::new();
        let mut locomotion = BTreeMap::<MonsterGait, (u32, MonsterMotion)>::new();
        crate::hud_weapon::visit_model_motion_libraries(vfs, skeleton, &path, |motions| {
            let mut used = false;
            for def in motions.defs.iter().filter(|def| !def.is_fx()) {
                let Some(clip) = motions.clips.get(usize::from(def.motion)) else {
                    continue;
                };
                if clip.tracks.len() != skeleton.bones.len() {
                    continue;
                }
                let speed = def.quantized_speed();
                if speed <= 0. {
                    continue;
                }
                let motion = MonsterMotion {
                    library: libraries.len(),
                    clip: usize::from(def.motion),
                    speed,
                };
                used |= jumps.collect(
                    species,
                    &def.name,
                    motion,
                    clip.duration_seconds() / speed,
                    doc.read_str(params, &def.name),
                );
                if let Some((gait, variant)) = MonsterGait::variant(species, &def.name) {
                    if locomotion
                        .get(&gait)
                        .is_none_or(|(current, _)| variant < *current)
                    {
                        locomotion.insert(gait, (variant, motion));
                        used = true;
                    }
                    continue;
                }
                let Some(index) = def
                    .name
                    .strip_prefix("stand_attack_")
                    .and_then(|suffix| suffix.parse::<u32>().ok())
                else {
                    continue;
                };
                let duration = clip.duration_seconds() / speed;
                if let Some(mut attack) = doc
                    .read_str(params, &def.name)
                    .and_then(|line| AttackClip::read(line, duration))
                    && let std::collections::btree_map::Entry::Vacant(slot) = variants.entry(index)
                {
                    attack.motion = Some(motion);
                    slot.insert(attack);
                    used = true;
                }
            }
            if used {
                libraries.push(motions);
            }
            false
        });
        if variants.is_empty() {
            return None;
        }
        let read = |key| doc.read_str(section, key)?.trim().parse::<f32>().ok();
        let speed = |key| {
            doc.read_str(section, key)?
                .split(',')
                .next()?
                .trim()
                .parse::<f32>()
                .ok()
        };
        let body = config_vector(doc.read_str(section, "ph_box1_size")?)?;
        let profile = Self {
            jump: jumps.finish(doc, section, species),
            attacks: variants.into_values().collect(),
            animation: Arc::new(MonsterAnimation {
                model,
                bind_pose,
                libraries,
                locomotion: locomotion
                    .into_iter()
                    .map(|(gait, (_, motion))| (gait, motion))
                    .collect(),
            }),
            min_distance: read("MinAttackDist")?,
            max_distance: read("MaxAttackDist")?,
            min_adapted_distance: read("as_min_dist")?,
            distance_step: read("as_step")?,
            run_speed: speed("Velocity_RunFwdNormal")?,
            injured_speed: speed("Velocity_RunFwdDamaged")?,
            injured_threshold: read("DamagedThreshold")?,
            body,
            panic_threshold: read("panic_threshold")?,
            hit_range: doc.read_f32(section, "feel_enemy_who_just_hit_max_distance", 20.),
            sound_range: doc.read_f32(section, "feel_enemy_who_made_sound_max_distance", 49.),
        };
        (profile.min_distance > 0.
            && profile.max_distance >= profile.min_distance
            && profile.min_adapted_distance > 0.
            && profile.min_adapted_distance <= profile.min_distance
            && profile.distance_step.is_finite()
            && profile.distance_step >= 0.
            && profile.run_speed.is_finite()
            && profile.run_speed > 0.
            && profile.injured_speed.is_finite()
            && profile.injured_speed > 0.
            && profile.body.iter().all(|v| v.is_finite() && *v > 0.))
        .then_some(profile)
    }

    pub(super) fn speed(&self, health: f32) -> f32 {
        if health < self.injured_threshold {
            self.injured_speed
        } else {
            self.run_speed
        }
    }

    pub(super) fn controller(&self, position: [f32; 3]) -> StalkerController {
        let mut controller = StalkerController::new(position);
        controller.config.radius = self.body[0].max(self.body[2]);
        controller.config.height = self.body[1] * 2.;
        controller.config.crouch_height = controller.config.height;
        controller
    }
}

fn config_vector(line: &str) -> Option<[f32; 3]> {
    let v = floats(line)?;
    v.try_into().ok()
}

fn floats(line: &str) -> Option<Vec<f32>> {
    line.split(',')
        .map(|value| value.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
        .collect()
}

impl AttackClip {
    fn read(line: &str, duration: f32) -> Option<Self> {
        let values = floats(line)?;
        let [
            phase,
            power,
            _,
            _,
            _,
            _,
            yaw_from,
            yaw_to,
            pitch_from,
            pitch_to,
            reach,
        ] = values.as_slice()
        else {
            return None;
        };
        if !duration.is_finite()
            || duration <= 0.
            || !(0. ..=1.).contains(phase)
            || *power <= 0.
            || *reach <= 0.
        {
            return None;
        }
        let limit = std::f32::consts::FRAC_PI_2 - 0.001;
        let angle = |v: f32| v.clamp(-limit, limit);
        Some(Self {
            duration,
            impact_at: duration * phase,
            motion: None,
            power: *power,
            yaw: [angle(*yaw_from), angle(*yaw_to)],
            pitch: [angle(*pitch_from), angle(*pitch_to)],
            reach: *reach,
        })
    }

    fn reaches(self, origin: [f32; 3], yaw: f32, position: [f32; 3]) -> bool {
        let d = delta(origin, position);
        let horizontal = d[0].hypot(d[2]);
        // Fvector::getHP uses the opposite sign from Rust's world yaw.
        length(d) <= self.reach
            && in_hit_arc(-d[0].atan2(d[2]), -yaw, self.yaw)
            && in_hit_arc(d[1].atan2(horizontal), 0., self.pitch)
    }
}

// ai_monster_utils.h is_angle_between tests both distances strictly.
// Normalise the endpoints as in CControlAnimationBase::check_hit.
fn in_hit_arc(angle: f32, facing: f32, limits: [f32; 2]) -> bool {
    use std::f32::consts::{PI, TAU};
    let normalize_always = |a: f32| {
        let frac = (a / TAU).fract();
        if frac < 0. {
            (frac + 1.) * TAU
        } else {
            frac * TAU
        }
    };
    let normalize = |a: f32| {
        if (0. ..=TAU).contains(&a) {
            a
        } else {
            normalize_always(a)
        }
    };
    let signed = |a: f32| {
        if (-PI..=PI).contains(&a) {
            return a;
        }
        // angle_normalize_signed recomputes the fraction even inside [PI, TAU].
        let a = normalize_always(a);
        if a > PI { a - TAU } else { a }
    };
    let difference = |a: f32, b: f32| {
        let d = (a - b).abs();
        if d > PI { TAU - d } else { d }
    };
    let [from, to] = limits.map(|v| signed(normalize(facing + v)));
    let angle = signed(angle);
    let width = difference(from, to);
    difference(angle, from) < width && difference(angle, to) < width
}

impl MonsterState {
    pub(super) fn new(profile: &MonsterProfile, now: f32) -> Self {
        Self {
            cycle: None,
            jump: None,
            launched: None,
            animation: Arc::clone(&profile.animation),
            distance: profile.min_distance,
            previous_hit: None,
            gait: MonsterGait::Idle,
            gait_started_at: now,
        }
    }

    pub(super) fn stop_attack(&mut self) {
        self.cycle = None;
    }

    pub(super) fn update_gait(
        &mut self,
        profile: &MonsterProfile,
        active_path: bool,
        home_walk: Option<HomeWalk>,
        health: f32,
        now: f32,
    ) {
        let injured = health < profile.injured_threshold;
        let gait = if !active_path {
            if injured
                && self
                    .animation
                    .locomotion
                    .contains_key(&MonsterGait::InjuredIdle)
            {
                MonsterGait::InjuredIdle
            } else {
                MonsterGait::Idle
            }
        } else if let Some(walk) = home_walk
            && self.animation.locomotion.contains_key(&MonsterGait::Walk)
        {
            let desired = match walk {
                HomeWalk::Normal => MonsterGait::Walk,
                HomeWalk::Injured => MonsterGait::InjuredWalk,
                HomeWalk::Smelling => MonsterGait::Smelling,
            };
            if self.animation.locomotion.contains_key(&desired) {
                desired
            } else {
                MonsterGait::Walk
            }
        } else if injured
            && self
                .animation
                .locomotion
                .contains_key(&MonsterGait::InjuredRun)
        {
            MonsterGait::InjuredRun
        } else {
            MonsterGait::Run
        };
        if self.gait != gait {
            self.gait = gait;
            self.gait_started_at = now;
        }
    }

    #[cfg(test)]
    pub(super) fn gait_clip_name(&self) -> Option<&str> {
        let motion = self.animation.locomotion.get(&self.gait)?;
        Some(&self.animation.libraries[motion.library].clips[motion.clip].name)
    }

    pub(super) fn posed_surfaces(&self, now: f32) -> Option<Vec<SkinnedMeshPart>> {
        let (motion, elapsed, looped) = if let Some(jump) = self.jump {
            jump.pose(now)
        } else if let Some(cycle) = self.cycle {
            (
                cycle.clip.motion?,
                (now - cycle.started_at).clamp(0., cycle.clip.duration),
                false,
            )
        } else {
            let motion = *self.animation.locomotion.get(&self.gait).or_else(|| {
                (self.gait == MonsterGait::InjuredRun)
                    .then(|| self.animation.locomotion.get(&MonsterGait::Run))
                    .flatten()
            })?;
            (motion, (now - self.gait_started_at).max(0.), true)
        };
        let model = &self.animation.model;
        let skeleton = model.skeleton.as_ref()?;
        let library = &self.animation.libraries[motion.library];
        let clip = &library.clips[motion.clip];
        let sample_time = elapsed * motion.speed;
        let time = if looped {
            sample_time.rem_euclid(clip.duration_seconds())
        } else {
            sample_time
                .min(clip.frame_count.saturating_sub(1) as f32 * xray_formats::omf::SAMPLE_SPF)
        };
        let pose = library
            .evaluate_skeleton_pose(skeleton, motion.clip, time)
            .ok()?;
        let palette =
            BonePalette::from_model_transforms_with_bind(&self.animation.bind_pose, &pose).ok()?;
        skin_ogf_hierarchy(model, &palette).ok()
    }

    fn record_attempt(&mut self, hit: bool, profile: &MonsterProfile) {
        if self.previous_hit == Some(hit) {
            let change = if hit {
                profile.distance_step
            } else {
                -profile.distance_step
            };
            self.distance =
                (self.distance + change).clamp(profile.min_adapted_distance, profile.min_distance);
        }
        self.previous_hit = Some(hit);
    }
}

impl AlifeManager {
    #[cfg(test)]
    pub(crate) fn monster_strike(&self, id: u16) -> Option<(&str, f32, f32)> {
        let state = self.combat.brains.get(&id)?.monster.as_ref()?;
        let cycle = state.cycle?;
        let motion = cycle.clip.motion?;
        let clip = &state.animation.libraries[motion.library].clips[motion.clip];
        Some((&clip.name, cycle.started_at, cycle.clip.duration))
    }

    pub(super) fn plan_monster_action(
        &mut self,
        id: u16,
        brain: &mut Brain,
        profile: &MonsterProfile,
        frame: &CombatFrame<'_, '_>,
        workspace: &mut AiSearchWorkspace,
        leader: bool,
    ) {
        let Some(target) = brain.target else {
            brain.clear_order();
            if let Some(monster) = &mut brain.monster {
                monster.distance = profile.min_distance;
                monster.previous_hit = None;
            }
            return;
        };
        brain
            .monster
            .get_or_insert_with(|| MonsterState::new(profile, frame.now));
        if self.begin_jump(id, brain, profile, frame, leader) {
            return;
        }
        let monster = brain.monster.as_mut().unwrap();
        let entity = self.entities.get_mut(&id).unwrap();
        let direction = delta(entity.position, target.position);
        let distance = length(direction);
        let look = direction[0].atan2(direction[2]);
        if direction[0].hypot(direction[2]) > f32::EPSILON && entity.angle[1] != look {
            entity.angle[1] = look;
            entity.dirty_net_sync = true;
        }
        let stop_distance = profile.max_distance - (profile.min_distance - monster.distance);
        let melee = if brain.action == NpcCombatAction::Melee {
            distance <= stop_distance
        } else {
            target.visible && distance < monster.distance
        };
        if melee {
            brain.action = NpcCombatAction::Melee;
            brain.path.clear();
            brain.goal = None;
            return;
        }
        monster.cycle = None;
        brain.action = if target.visible {
            NpcCombatAction::Advance
        } else {
            NpcCombatAction::Search
        };
        if let Some(graph) = frame.graph
            && let Some(here) = graph.find_vertex_by_position(entity.position)
            && let Some(goal) = graph.find_vertex_by_position(target.position)
        {
            self.set_combat_path(id, brain, graph, here, goal, workspace);
        } else {
            brain.path.clear();
            brain.goal = None;
        }
    }

    pub(super) fn step_monster_attack(
        &self,
        id: u16,
        brain: &mut Brain,
        profile: &MonsterProfile,
        frame: &CombatFrame<'_, '_>,
        orders: &mut Vec<CombatOrder>,
        seed: &mut u32,
    ) {
        let Some(target) = brain.target else { return };
        let Some(monster) = brain.monster.as_mut() else {
            return;
        };
        if brain.action != NpcCombatAction::Melee {
            return;
        }
        if monster.cycle.is_none_or(|cycle| {
            cycle.delivered && frame.now - cycle.started_at >= cycle.clip.duration
        }) {
            // Draw once at cycle start, never while sampling an ongoing motion.
            let index = crate::alife_manager::rand_i(seed) as usize % profile.attacks.len();
            let clip = profile.attacks[index];
            monster.cycle = Some(AttackCycle {
                clip,
                started_at: frame.now,
                delivered: false,
            });
        }
        let cycle = monster.cycle.as_mut().unwrap();
        if let Some(clip) = cycle.impact(frame.now) {
            let source = &self.entities[&id];
            let hit = self.entities.get(&target.id).is_some_and(|victim| {
                victim.online
                    && victim.health > 0.
                    && clip.reaches(source.position, source.angle[1], victim.position)
                    && clear_ray(
                        frame.bvh,
                        torso(source.position, profile.body[1]),
                        torso(victim.position, body_center(frame.settings, victim)),
                    )
            });
            if hit {
                orders.push(CombatOrder::MeleeHit {
                    source: id,
                    victim: target.id,
                    power: clip.power,
                });
            }
            monster.record_attempt(hit, profile);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires installed Anomaly 1.5.2 models and motions"]
    fn stock_pack_motion_profiles() {
        let vfs =
            VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let settings =
            xray_formats::vfs_bridge::load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[])
                .unwrap();
        for section in [
            "boar_normal",
            "dog_normal_red",
            "tushkano_normal",
            "cat_normal_a",
            "flesh_01a_normal",
            "pseudodog_normal",
        ] {
            let visual = settings.read_str(section, "visual").unwrap();
            let profile = MonsterProfile::load(&vfs, &settings, section, visual)
                .unwrap_or_else(|| panic!("{section}"));
            let mut state = MonsterState::new(&profile, 0.);
            let hit = NpcContact {
                id: 1,
                position: [0.; 3],
                observed_at: 1.,
                visible: false,
            };
            assert!(profile.feels_hit([0.; 3], &hit, 1.99));
            assert!(!profile.feels_hit([0.; 3], &hit, 2.));
            assert!(!profile.feels_hit([profile.hit_range, 0., 0.], &hit, 1.));
            assert!(profile.feels_sound([0.; 3], [0., 9.99, 0.]));
            assert!(!profile.feels_sound([0.; 3], [0., 10., 0.]));
            assert!(!profile.feels_sound([0.; 3], [profile.sound_range, 0., 0.]));
            for (moving, health) in [(false, 1.), (true, 1.), (true, 0.1), (false, 0.1)] {
                state.update_gait(&profile, moving, None, health, 0.);
                eprintln!("{section} {:?} {:?}", state.gait, state.gait_clip_name());
                let name = state.gait_clip_name().unwrap();
                assert!(name.starts_with(if moving { "stand_run_" } else { "stand_idle_" }));
                assert_eq!(
                    name.contains("dmg"),
                    health < 0.2
                        && if moving {
                            section != "tushkano_normal"
                        } else {
                            section == "cat_normal_a"
                        }
                );
                assert!(!state.posed_surfaces(0.1).unwrap().is_empty());
            }
            state.update_gait(&profile, true, Some(HomeWalk::Normal), 1., 0.);
            let walk = state.gait_clip_name().unwrap();
            eprintln!("{section} home {walk}");
            assert!(walk.starts_with("stand_walk_fwd_"));
            assert_ne!(
                state.posed_surfaces(0.1).unwrap(),
                state.posed_surfaces(0.25).unwrap()
            );
            state.update_gait(&profile, true, Some(HomeWalk::Injured), 0.1, 0.);
            let damaged = state.gait_clip_name().unwrap();
            assert_eq!(damaged.contains("dmg"), section != "tushkano_normal");
            assert!(!state.posed_surfaces(0.1).unwrap().is_empty());
            if section == "dog_normal_red" {
                state.update_gait(&profile, true, Some(HomeWalk::Smelling), 1., 0.);
                assert_eq!(state.gait_clip_name(), Some("stand_walk_smelling_0"));
                assert_ne!(
                    state.posed_surfaces(0.1).unwrap(),
                    state.posed_surfaces(0.25).unwrap()
                );
            }
            for &clip in &profile.attacks {
                state.cycle = Some(AttackCycle {
                    clip,
                    started_at: 0.,
                    delivered: false,
                });
                let a = state.posed_surfaces(0.).unwrap();
                let b = state.posed_surfaces(clip.impact_at).unwrap();
                assert!(a.iter().zip(&b).any(|(a, b)| {
                    a.vertices
                        .iter()
                        .zip(&b.vertices)
                        .any(|(a, b)| a.position != b.position)
                }));
            }
        }
    }

    #[test]
    fn native_hit_arc_excludes_endpoints_and_crosses_the_heading_seam() {
        let arc = [0.25, 0.75];
        assert!(!in_hit_arc(0.25, 0., arc));
        assert!(!in_hit_arc(0.75, 0., arc));
        assert!(in_hit_arc(0.5, 0., arc));
        // Rounding at the lower edge when the other endpoint exceeds PI.
        assert!(in_hit_arc(1.4, 2.6, [-1.2, 1.2]));
        assert!(in_hit_arc(0.5, 0., [0.75, 0.25]));
        assert!(!in_hit_arc(0., 0., [0., 0.]));
        assert!(in_hit_arc(-3.1, 3.1, [-0.2, 0.2]));
        assert!(!in_hit_arc(0., 3.1, [-0.2, 0.2]));
    }

    #[test]
    fn melee_impact_uses_authored_phase_and_reaches_only_the_front_arc() {
        let clip = AttackClip::read("0.3, 0.65, 50, 0, 0.5, 0.5, -1, 1, -1, 1, 2.3", 2.).unwrap();
        let mut cycle = AttackCycle {
            clip,
            started_at: 4.,
            delivered: false,
        };
        assert!(cycle.impact(4.5).is_none());
        let hit = cycle.impact(4.7).unwrap();
        assert_eq!(hit.power, 0.65);
        assert!(hit.reaches([0.; 3], 0., [0., 0., 2.]));
        assert!(!hit.reaches([0.; 3], 0., [0., 0., -2.]));
        assert!(!hit.reaches([0.; 3], 0., [0., 0., 2.4]));
        assert!(cycle.impact(5.).is_none());
    }
}
