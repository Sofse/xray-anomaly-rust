//! Stalker locomotion, combat and weapon attachment from CStalkerAnimationManager.
use super::*;
use crate::alife_manager::{NpcCombatAction, StalkerWeaponMotion};
use xray_formats::{
    ogf::BonePoseMatrices,
    omf::OmfMotions,
    skinning::{BonePalette, SkinnedMeshPart, skin_ogf_hierarchy},
    vfs_bridge::load_omf_from_vfs,
};
use xray_script::WeaponPosture;

struct Rig {
    model: OgfModel,
    bind: Vec<BonePoseMatrices>,
    reference: String,
    camp_clips: BTreeMap<String, Option<CampClip>>,
}

#[derive(Clone, Copy)]
struct CampClip {
    library: usize,
    motion: usize,
    speed: f32,
    duration: f32,
}

impl CampClip {
    fn resolve(
        vfs: &VirtualFileSystem,
        refs: &[String],
        libraries: &mut BTreeMap<String, Option<OmfMotions>>,
        name: &str,
    ) -> Option<Self> {
        for (library, path) in refs.iter().enumerate() {
            let Some(motions) = libraries
                .entry(path.clone())
                .or_insert_with(|| load_omf_from_vfs(vfs, path).ok())
                .as_ref()
            else {
                continue;
            };
            let Some((_, def)) = motions
                .find_def(name)
                .filter(|(_, d)| !d.is_fx() && d.speed.is_finite() && d.speed > 0.)
            else {
                continue;
            };
            let motion = usize::from(def.motion);
            let clip = motions
                .clips
                .get(motion)
                .filter(|clip| clip.frame_count > 0)?;
            return Some(Self {
                library,
                motion,
                speed: def.speed,
                duration: clip.duration_seconds(),
            });
        }
        None
    }

    // One-shot motions stop on the last key. The interpolator would
    // otherwise blend back to the first frame during the final interval.
    fn entry_seconds(self) -> f32 {
        (self.duration - xray_formats::omf::SAMPLE_SPF).max(0.) / self.speed
    }
}

impl Rig {
    fn load(vfs: &VirtualFileSystem, visual: &str) -> Option<Self> {
        let key = normalize_virtual_path(visual).ok()?;
        let model =
            model_search_paths(&key, None).find_map(|path| load_ogf_from_vfs(vfs, &path).ok())?;
        let skeleton = model.skeleton.as_ref()?;
        let reference = skeleton
            .motion_refs
            .iter()
            .find(|name| {
                name.replace('\\', "/")
                    .trim_end_matches(".omf")
                    .ends_with("/stalker_animation")
            })?
            .clone();
        let bind = skeleton.compute_bind_pose_matrices()?;
        Some(Self {
            model,
            bind,
            reference,
            camp_clips: Default::default(),
        })
    }
}

#[derive(Default)]
pub(crate) struct PoseCache {
    rigs: BTreeMap<String, Option<Rig>>,
    libraries: BTreeMap<String, Option<OmfMotions>>,
}

#[derive(PartialEq)]
pub(crate) struct StalkerPose {
    pub at_animpoint: bool,
    #[cfg(test)]
    pub torso: String,
    pub surfaces: Vec<SkinnedMeshPart>,
    pub weapon: Option<WeaponModel>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct WeaponModel {
    pub strapped: bool,
    pub visual: String,
    pub transform: XRayMatrix,
}

// CAI_Stalker::g_WeaponBones and CWeapon::UpdateXForm / UpdatePosition.
// Keep the right axis unscaled by normalization, as in the original matrix.
fn weapon_model(
    strapped: bool,
    reloading: bool,
    inventory: &InventoryManager,
    owner: &str,
    section: &str,
    skeleton: &xray_formats::ogf::OgfSkeleton,
    pose: &[XRayMatrix],
) -> Option<WeaponModel> {
    let cfg = inventory.item_settings.as_ref()?;
    let (source, origin, aim, orientation, position) = if strapped {
        // CObjectHandler::weapon_bones uses the same second bone for both grips.
        (
            section,
            "strap_bone0",
            "strap_bone1",
            "strap_orientation",
            "strap_position",
        )
    } else {
        let aim = if reloading || cfg.read_i32(section, "hand_dependence", 0) == 1 {
            "weapon_bone2"
        } else {
            "weapon_bone1"
        };
        (owner, "weapon_bone0", aim, "orientation", "position")
    };
    let bone = |key| pose.get(usize::from(skeleton.bone_id(cfg.read_str(source, key)?)?));
    let right = bone(origin)?;
    let target = bone(aim)?;
    let vector = |key| {
        let mut parts = cfg.read_str(section, key)?.split(',');
        let mut next = || parts.next()?.trim().parse::<f32>().ok();
        Some([next()?, next()?, next()?])
    };
    let [h, p, b] = vector(orientation)?.map(f32::to_radians);
    let mut offset = xray_formats::ogf::matrix_set_hpb(h, p, b);
    offset[3][..3].copy_from_slice(&vector(position)?);
    let transform = matrix_mul_43(&grip(right, target)?, &offset);
    transform
        .iter()
        .flatten()
        .all(|x| x.is_finite())
        .then_some(WeaponModel {
            strapped,
            visual: inventory.world_visual_for_section(section)?.to_owned(),
            transform,
        })
}

fn grip(right: &XRayMatrix, target: &XRayMatrix) -> Option<XRayMatrix> {
    let cross =
        |[a, b, c]: [f32; 3], [x, y, z]: [f32; 3]| [b * z - c * y, c * x - a * z, a * y - b * x];
    let unit = |v: [f32; 3]| {
        let length = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        (length > 1e-6).then(|| v.map(|x| x / length))
    };
    let d = unit(std::array::from_fn(|i| target[3][i] - right[3][i]))?;
    let r = cross([right[1][0], right[1][1], right[1][2]], d);
    let n = unit(cross(d, r))?;
    let axis = |[x, y, z]: [f32; 3]| [x, y, z, 0.];
    Some([axis(r), axis(n), axis(d), right[3]])
}

// CObjectHandlerPlanner::set_goal falls back to ordinary idle for a
// firearm without the four strap fields checked by CWeapon::reload.
fn can_strap(cfg: &xray_core::ltx_loader::OwnedLtxDocument, section: &str) -> bool {
    [
        "strap_bone0",
        "strap_bone1",
        "strap_position",
        "strap_orientation",
    ]
    .iter()
    .all(|key| cfg.read_str(section, key).is_some_and(|s| !s.is_empty()))
}

fn direction([x, _, z]: [f32; 3], yaw: f32) -> &'static str {
    let (sin, cos) = yaw.sin_cos();
    let forward = x * sin + z * cos;
    let right = x * cos - z * sin;
    if forward >= right.abs() {
        "fwd"
    } else if forward < -right.abs() {
        "back"
    } else if right > 0. {
        "rs"
    } else {
        "ls"
    }
}

// CStalkerAnimationManager::weapon_animation. Attack is restarted only
// after ALife consumes a round. Reload spans the controller's transfer timer.
fn combat_torso(
    motions: &OmfMotions,
    body: &str,
    slot: i32,
    motion: StalkerWeaponMotion,
    running: bool,
    now: f32,
) -> (String, f32) {
    let index = if running { 3 } else { 0 };
    let aim = || (format!("{body}_torso_{slot}_aim_{index}"), now);
    let name = match motion {
        StalkerWeaponMotion::Aim => return aim(),
        StalkerWeaponMotion::Shot(_) => format!("{body}_torso_{slot}_attack_{index}"),
        StalkerWeaponMotion::Reload(_) => format!("{body}_torso_{slot}_reload_0"),
    };
    let Some((_, def)) = motions.find_def(&name).filter(|(_, d)| d.speed > 0.) else {
        return aim();
    };
    let Some(clip) = motions.clips.get(usize::from(def.motion)) else {
        return aim();
    };
    let last =
        clip.frame_count.saturating_sub(1) as f32 * xray_formats::omf::SAMPLE_SPF / def.speed;
    match motion {
        StalkerWeaponMotion::Shot(t) if t <= last => (name, t),
        StalkerWeaponMotion::Reload(progress) => (name, last * progress),
        _ => aim(),
    }
}

impl PoseCache {
    pub(crate) fn pose(
        &mut self,
        vfs: &VirtualFileSystem,
        alife: &AlifeManager,
        id: u16,
        inventory: &InventoryManager,
        now: f32,
    ) -> Option<StalkerPose> {
        let entity = alife.entity(id)?;
        let combat = alife.stalker_weapon_motion(id, now);
        let (walking, posture) = if combat.is_some() {
            (
                entity.velocity[0].hypot(entity.velocity[2]) > 0.01,
                WeaponPosture::InHand,
            )
        } else {
            alife.stalker_gait(id)?
        };
        let visual = entity.visual_name.as_deref()?;
        let rig = self
            .rigs
            .entry(visual.to_owned())
            .or_insert_with(|| Rig::load(vfs, visual))
            .as_mut()?;
        let skeleton = rig.model.skeleton.as_ref()?;
        let departure = if combat.is_none() {
            alife.camp_departure(id)
        } else {
            None
        };
        let camp = if !walking && combat.is_none() && departure.is_none() {
            alife
                .local_jobs
                .get(&id)
                .and_then(|job| job.animpoint.as_ref())
        } else {
            None
        };
        let weapon = if combat.is_some() {
            Some(alife.server_items().get(&alife.npc_weapon(id)?)?)
        } else if posture != WeaponPosture::Hidden {
            let equipped = alife.npc_weapon(id);
            alife
                .server_items()
                .values()
                .filter(|item| {
                    item.parent_id == id
                        && item.attached
                        && item.ammo_magsize > 0
                        && !item.is_ammo_box()
                })
                .min_by_key(|item| (Some(item.id) != equipped, item.id))
        } else {
            None
        };
        let strapped = posture == WeaponPosture::Strapped
            && weapon
                .zip(inventory.item_settings.as_ref())
                .is_some_and(|(item, cfg)| can_strap(cfg, &item.section));
        let slot = weapon
            .zip(inventory.item_settings.as_ref())
            .filter(|_| !strapped)
            .map_or(0, |(item, cfg)| {
                cfg.read_i32(&item.section, "animation_slot", 0)
            });
        let at_animpoint = camp.is_some() || departure.is_some();
        let (pose, torso) = if at_animpoint {
            let refs = &skeleton.motion_refs;
            let mut resolve = |name: &str| {
                *rig.camp_clips
                    .entry(name.to_owned())
                    .or_insert_with(|| CampClip::resolve(vfs, refs, &mut self.libraries, name))
            };
            let (name, clip, time) = if let Some((name, elapsed)) = departure {
                let clip = resolve(name)?;
                (name, clip, elapsed.min(clip.entry_seconds()) * clip.speed)
            } else {
                let camp = camp?;
                let elapsed = camp.elapsed.as_secs_f32();
                let entry = camp
                    .entry
                    .as_deref()
                    .and_then(|name| resolve(name).map(|clip| (name, clip)));
                let duration = entry.map_or(0., |(_, clip)| clip.entry_seconds());

                if let Some((name, clip)) = entry.filter(|_| elapsed < duration) {
                    (name, clip, elapsed * clip.speed)
                } else {
                    let idle = resolve(&camp.clip)?;
                    (
                        camp.clip.as_str(),
                        idle,
                        ((elapsed - duration) * idle.speed).rem_euclid(idle.duration),
                    )
                }
            };
            let library = self.libraries.get(&refs[clip.library])?.as_ref()?;
            (
                library
                    .evaluate_skeleton_pose(skeleton, clip.motion, time)
                    .ok()?,
                name.to_owned(),
            )
        } else {
            let motions = self
                .libraries
                .entry(rig.reference.clone())
                .or_insert_with(|| load_omf_from_vfs(vfs, &rig.reference).ok())
                .as_ref()?;
            let (legs, torso, torso_time) = if let Some(motion) = combat {
                let cover = alife.npc_combat_state(id)?.0 == NpcCombatAction::Cover;
                let body = if cover { "cr" } else { "norm" };
                let cfg = inventory.item_settings.as_ref()?;
                let condition = cfg
                    .read_str(&entity.section, "condition_sect")
                    .unwrap_or("");
                let limping = entity.health < cfg.read_f32(condition, "limping_threshold", 0.);
                let legs = if walking {
                    let gait = if limping { "walk" } else { "run" };
                    let dir = direction(entity.velocity, entity.angle[1]);
                    format!("{body}_{gait}_{dir}_0")
                } else {
                    format!("{body}_idle_0")
                };
                let (torso, time) =
                    combat_torso(motions, body, slot, motion, walking && !limping, now);
                (legs, torso, time)
            } else {
                let (legs, action) = if walking {
                    ("norm_walk_fwd_1", "walk")
                } else {
                    ("norm_idle_1", "idle")
                };
                (
                    legs.to_owned(),
                    format!("norm_torso_{slot}_{action}_1"),
                    now,
                )
            };
            let cycles = [
                ("legs", legs.as_str()),
                ("torso", torso.as_str()),
                ("head", "head_idle_0"),
            ];
            let pose = motions
                .evaluate_partition_times(rig.model.skeleton.as_ref()?, &cycles, |part| {
                    if part == "torso" { torso_time } else { now }
                })
                .ok()?;
            (pose, torso)
        };
        let palette = BonePalette::from_model_transforms_with_bind(&rig.bind, &pose).ok()?;
        let weapon = weapon
            .filter(|_| !at_animpoint || strapped || posture == WeaponPosture::InHand)
            .and_then(|item| {
                weapon_model(
                    strapped,
                    torso.contains("_reload_"),
                    inventory,
                    &entity.section,
                    &item.section,
                    rig.model.skeleton.as_ref()?,
                    &pose,
                )
            });
        Some(StalkerPose {
            at_animpoint,
            #[cfg(test)]
            torso,
            surfaces: skin_ogf_hierarchy(&rig.model, &palette).ok()?,
            weapon,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camp_entry_stops_at_last_key_and_scales_by_motion_speed() {
        let clip = CampClip {
            library: 0,
            motion: 0,
            speed: 2.,
            duration: 31. * xray_formats::omf::SAMPLE_SPF,
        };
        assert!((clip.entry_seconds() - 0.5).abs() < 1e-6);
        let single = CampClip {
            duration: xray_formats::omf::SAMPLE_SPF,
            ..clip
        };
        assert_eq!(single.entry_seconds(), 0.);
    }

    #[test]
    fn combat_steps_are_relative_to_aim_yaw() {
        let yaw = std::f32::consts::FRAC_PI_2;
        assert_eq!(direction([1., 0., 0.], yaw), "fwd");
        assert_eq!(direction([-1., 0., 0.], yaw), "back");
        assert_eq!(direction([0., 0., 1.], yaw), "ls");
        assert_eq!(direction([0., 0., -1.], yaw), "rs");
    }

    #[test]
    fn strap_requires_both_bones_and_both_offsets() {
        use xray_core::ltx_loader::{LoadedLtxSource, OwnedLtxDocument};
        let keys = [
            "strap_bone0",
            "strap_bone1",
            "strap_position",
            "strap_orientation",
        ];
        for missing in 0..=keys.len() {
            let mut text = String::from("[test]\n");
            for (i, key) in keys.iter().enumerate() {
                if i != missing {
                    text.push_str(&format!("{key} = value\n"));
                }
            }
            let cfg = OwnedLtxDocument::from_sources(&[LoadedLtxSource {
                virtual_path: "test.ltx".into(),
                depth: 0,
                text,
            }]);
            assert_eq!(can_strap(&cfg, "test"), missing == keys.len());
        }
    }

    #[test]
    fn grip_tracks_hand_and_transforms_the_local_offset() {
        let mut hand = XRAY_IDENTITY_MATRIX;
        hand[3] = [1., 2., 3., 1.];
        let mut finger = hand;
        finger[3][0] += 0.125;
        let grip = grip(&hand, &finger).unwrap();
        assert_eq!(grip[0], [0., 0., -1., 0.]);
        assert_eq!(grip[1], hand[1]);
        assert_eq!(grip[2], [1., 0., 0., 0.]);
        assert_eq!(
            matrix_transform_point(&grip, [0.25, 0., 0.5]),
            [1.5, 2., 2.75]
        );
    }

    #[test]
    fn degenerate_grip_has_no_draw_transform() {
        let hand = XRAY_IDENTITY_MATRIX;
        let mut finger = hand;
        assert!(grip(&hand, &finger).is_none());
        finger[3][1] = 0.25;
        assert!(grip(&hand, &finger).is_none());
    }
}
