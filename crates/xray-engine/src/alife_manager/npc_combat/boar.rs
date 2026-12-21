use super::*;
use std::sync::Arc;
use xray_formats::vfs_bridge::load_ogf_from_vfs;
use xray_formats::{
    ogf::{BonePoseMatrices, OgfModel},
    omf::OmfMotions,
    skinning::{BonePalette, SkinnedMeshPart, skin_ogf_hierarchy},
};
use xray_vfs::normalize_virtual_path;

#[derive(Clone, Debug)]
pub(super) struct BoarProfile {
    attacks: Vec<AttackClip>,
    animation: Arc<BoarAnimation>,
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
struct BoarAnimation {
    model: OgfModel,
    bind_pose: Vec<BonePoseMatrices>,
    libraries: Vec<OmfMotions>,
    locomotion: BTreeMap<BoarGait, BoarMotion>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum BoarGait {
    #[default]
    Idle,
    Run,
    InjuredRun,
}

impl BoarGait {
    fn variant(name: &str) -> Option<(Self, u32)> {
        [
            (Self::Idle, "stand_idle_"),
            (Self::Run, "stand_run_fwd_"),
            (Self::InjuredRun, "stand_run_dmg_"),
        ]
        .into_iter()
        .find_map(|(gait, prefix)| Some((gait, name.strip_prefix(prefix)?.parse().ok()?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct BoarMotion {
    library: usize,
    clip: usize,
    speed: f32,
}

#[derive(Clone, Copy, Debug)]
struct AttackClip {
    duration: f32,
    impact_at: f32,
    motion: Option<BoarMotion>,
    power: f32,
    yaw: [f32; 2],
    pitch: [f32; 2],
    reach: f32,
}

#[derive(Clone, Debug)]
pub(super) struct BoarState {
    cycle: Option<AttackCycle>,
    animation: Arc<BoarAnimation>,
    next_clip: usize,
    distance: f32,
    previous_hit: Option<bool>,
    pub(super) gait: BoarGait,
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

impl BoarProfile {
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
        let params = doc.read_str(section, "attack_params")?;
        let bind_pose = skeleton.compute_bind_pose_matrices()?;
        let mut variants = BTreeMap::new();
        let mut libraries = Vec::new();
        let mut locomotion = BTreeMap::<BoarGait, (u32, BoarMotion)>::new();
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
                let motion = BoarMotion {
                    library: libraries.len(),
                    clip: usize::from(def.motion),
                    speed,
                };
                if let Some((gait, variant)) = BoarGait::variant(&def.name) {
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
            attacks: variants.into_values().collect(),
            animation: Arc::new(BoarAnimation {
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
        let angle = |v: f32| v.clamp(-1.5698, 1.5698);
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
        let offset = yaw - d[0].atan2(d[2]);
        let yaw_offset = (offset + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        let pitch_offset = d[1].atan2(horizontal);
        length(d) <= self.reach
            && (self.yaw[0]..=self.yaw[1]).contains(&yaw_offset)
            && (self.pitch[0]..=self.pitch[1]).contains(&pitch_offset)
    }
}

impl BoarState {
    pub(super) fn new(profile: &BoarProfile, now: f32) -> Self {
        Self {
            cycle: None,
            animation: Arc::clone(&profile.animation),
            next_clip: 0,
            distance: profile.min_distance,
            previous_hit: None,
            gait: BoarGait::Idle,
            gait_started_at: now,
        }
    }

    pub(super) fn stop_attack(&mut self) {
        self.cycle = None;
    }

    pub(super) fn update_gait(
        &mut self,
        profile: &BoarProfile,
        active_path: bool,
        health: f32,
        now: f32,
    ) {
        let gait = if !active_path {
            BoarGait::Idle
        } else if health < profile.injured_threshold {
            BoarGait::InjuredRun
        } else {
            BoarGait::Run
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
        let (motion, elapsed, looped) = if let Some(cycle) = self.cycle {
            (
                cycle.clip.motion?,
                (now - cycle.started_at).clamp(0., cycle.clip.duration),
                false,
            )
        } else {
            let motion = *self.animation.locomotion.get(&self.gait).or_else(|| {
                (self.gait == BoarGait::InjuredRun)
                    .then(|| self.animation.locomotion.get(&BoarGait::Run))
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

    fn record_attempt(&mut self, hit: bool, profile: &BoarProfile) {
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
    pub(super) fn plan_boar_action(
        &mut self,
        id: u16,
        brain: &mut Brain,
        profile: &BoarProfile,
        frame: &CombatFrame<'_, '_>,
        workspace: &mut AiSearchWorkspace,
    ) {
        let Some(target) = brain.target else {
            brain.clear_order();
            if let Some(boar) = &mut brain.boar {
                boar.distance = profile.min_distance;
                boar.previous_hit = None;
            }
            return;
        };
        let boar = brain
            .boar
            .get_or_insert_with(|| BoarState::new(profile, frame.now));
        let target_position = self.live_contact_position(&target);
        let entity = self.entities.get_mut(&id).unwrap();
        let direction = delta(entity.position, target_position);
        let distance = length(direction);
        let look = direction[0].atan2(direction[2]);
        if direction[0].hypot(direction[2]) > f32::EPSILON && entity.angle[1] != look {
            entity.angle[1] = look;
            entity.dirty_net_sync = true;
        }
        let stop_distance = profile.max_distance - (profile.min_distance - boar.distance);
        let melee = if brain.action == NpcCombatAction::Melee {
            distance <= stop_distance
        } else {
            target.visible && distance < boar.distance
        };
        if melee {
            brain.action = NpcCombatAction::Melee;
            brain.path.clear();
            brain.goal = None;
            return;
        }
        boar.cycle = None;
        brain.action = if target.visible {
            NpcCombatAction::Advance
        } else {
            NpcCombatAction::Search
        };
        if let Some(graph) = frame.graph
            && let Some(here) = graph.find_vertex_by_position(entity.position)
            && let Some(goal) = graph.find_vertex_by_position(target_position)
        {
            self.set_combat_path(id, brain, graph, here, goal, workspace);
        } else {
            brain.path.clear();
            brain.goal = None;
        }
    }

    pub(super) fn step_boar_attack(
        &self,
        id: u16,
        brain: &mut Brain,
        profile: &BoarProfile,
        frame: &CombatFrame<'_, '_>,
        orders: &mut Vec<CombatOrder>,
    ) {
        let Some(target) = brain.target else { return };
        let target_position = self.live_contact_position(&target);
        let Some(boar) = brain.boar.as_mut() else {
            return;
        };
        if brain.action != NpcCombatAction::Melee {
            return;
        }
        if boar.cycle.is_none_or(|cycle| {
            cycle.delivered && frame.now - cycle.started_at >= cycle.clip.duration
        }) {
            let clip = profile.attacks[boar.next_clip];
            boar.next_clip = (boar.next_clip + 1) % profile.attacks.len();
            boar.cycle = Some(AttackCycle {
                clip,
                started_at: frame.now,
                delivered: false,
            });
        }
        let cycle = boar.cycle.as_mut().unwrap();
        if let Some(clip) = cycle.impact(frame.now) {
            let source = &self.entities[&id];
            let hit = self.entities.get(&target.id).is_some_and(|victim| {
                victim.online
                    && victim.health > 0.
                    && clip.reaches(source.position, source.angle[1], target_position)
                    && clear_ray(
                        frame.bvh,
                        torso(source.position, profile.body[1]),
                        torso(victim.position, 1.),
                    )
            });
            if hit {
                orders.push(CombatOrder::MeleeHit {
                    source: id,
                    victim: target.id,
                    power: clip.power,
                });
            }
            boar.record_attempt(hit, profile);
        }
    }
}

#[cfg(test)]
impl BoarState {
    pub(super) fn attack_active(&self) -> bool {
        self.cycle.is_some()
    }

    pub(super) fn attack_index(&self) -> usize {
        self.next_clip
    }

    pub(super) fn bump_attack_index(&mut self, attack_count: usize) {
        self.next_clip = (self.next_clip + 1) % attack_count.max(1);
    }

    pub(super) fn arm_test_cycle(&mut self) {
        self.cycle = Some(AttackCycle {
            clip: test_attack_clip(),
            started_at: 0.,
            delivered: false,
        });
    }
}

fn test_attack_clip() -> AttackClip {
    AttackClip::read("0.5, 0.4, 0, 0, 0, 0, -1, 1, -1, 1, 2.", 1.).unwrap()
}

#[cfg(test)]
pub(super) fn test_boar_profile(attack_count: usize) -> BoarProfile {
    use std::sync::Arc;
    use xray_formats::ogf::{OgfBBox, OgfBSphere, OgfHeader, OgfModel, OgfVisualType};

    BoarProfile {
        attacks: (0..attack_count).map(|_| test_attack_clip()).collect(),
        animation: Arc::new(BoarAnimation {
            model: OgfModel {
                header: OgfHeader {
                    format_version: 4,
                    visual_type: OgfVisualType::Normal,
                    shader_id: 0,
                    bbox: OgfBBox {
                        min: [0.; 3],
                        max: [0.; 3],
                    },
                    bsphere: OgfBSphere {
                        center: [0.; 3],
                        radius: 0.,
                    },
                },
                texture: None,
                vertices: None,
                indices: Vec::new(),
                swi: None,
                swi_container: None,
                gcontainer: None,
                vcontainer: None,
                icontainer: None,
                fastpath_gcontainer: None,
                fastpath_swi: None,
                lod_def: None,
                tree_def: None,
                skeleton: None,
                desc: None,
                child_links: Vec::new(),
                children: Vec::new(),
            },
            bind_pose: Vec::new(),
            libraries: Vec::new(),
            locomotion: BTreeMap::new(),
        }),
        min_distance: 2.,
        max_distance: 6.,
        min_adapted_distance: 1.,
        distance_step: 0.5,
        run_speed: 3.,
        injured_speed: 2.,
        injured_threshold: 0.2,
        body: [0.5, 0.9, 0.5],
        panic_threshold: 0.1,
        hit_range: 10.,
        sound_range: 20.,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
