//! Free standing and forward walking from CStalkerAnimationManager.
use super::*;
use xray_formats::{
    ogf::BonePoseMatrices,
    omf::OmfMotions,
    skinning::{BonePalette, SkinnedMeshPart, skin_ogf_hierarchy},
    vfs_bridge::load_omf_from_vfs,
};

struct Rig {
    model: OgfModel,
    bind: Vec<BonePoseMatrices>,
    reference: String,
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
    pub surfaces: Vec<SkinnedMeshPart>,
    pub held: Option<HeldWeapon>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct HeldWeapon {
    pub visual: String,
    pub transform: XRayMatrix,
}

// CAI_Stalker::g_WeaponBones and CWeapon::UpdateXForm / UpdatePosition.
// Keep the right axis unscaled by normalization, as in the original matrix.
fn held_weapon(
    inventory: &InventoryManager,
    owner: &str,
    section: &str,
    skeleton: &xray_formats::ogf::OgfSkeleton,
    pose: &[XRayMatrix],
) -> Option<HeldWeapon> {
    let cfg = inventory.item_settings.as_ref()?;
    let bone = |key| pose.get(usize::from(skeleton.bone_id(cfg.read_str(owner, key)?)?));
    let right = bone("weapon_bone0")?;
    let target = bone(if cfg.read_i32(section, "hand_dependence", 0) == 1 {
        "weapon_bone2"
    } else {
        "weapon_bone1"
    })?;
    let vector = |key| {
        let mut parts = cfg.read_str(section, key)?.split(',');
        let mut next = || parts.next()?.trim().parse::<f32>().ok();
        Some([next()?, next()?, next()?])
    };
    let [h, p, b] = vector("orientation")?.map(f32::to_radians);
    let mut offset = xray_formats::ogf::matrix_set_hpb(h, p, b);
    offset[3][..3].copy_from_slice(&vector("position")?);
    let transform = matrix_mul_43(&grip(right, target)?, &offset);
    transform
        .iter()
        .flatten()
        .all(|x| x.is_finite())
        .then_some(HeldWeapon {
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

impl PoseCache {
    pub(crate) fn pose(
        &mut self,
        vfs: &VirtualFileSystem,
        alife: &AlifeManager,
        id: u16,
        inventory: &InventoryManager,
        now: f32,
    ) -> Option<StalkerPose> {
        let (walking, ready) = alife.stalker_gait(id)?;
        let visual = alife.entity(id)?.visual_name.as_deref()?;
        let rig = self
            .rigs
            .entry(visual.to_owned())
            .or_insert_with(|| Rig::load(vfs, visual))
            .as_ref()?;
        let motions = self
            .libraries
            .entry(rig.reference.clone())
            .or_insert_with(|| load_omf_from_vfs(vfs, &rig.reference).ok())
            .as_ref()?;
        let weapon = if ready {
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
        let slot = weapon
            .and_then(|item| {
                Some(
                    inventory
                        .item_settings
                        .as_ref()?
                        .read_i32(&item.section, "animation_slot", 0),
                )
            })
            .unwrap_or(0);
        let (legs, action) = if walking {
            ("norm_walk_fwd_1", "walk")
        } else {
            ("norm_idle_1", "idle")
        };
        let torso = format!("norm_torso_{slot}_{action}_1");
        let cycles = [
            ("legs", legs),
            ("torso", torso.as_str()),
            ("head", "head_idle_0"),
        ];
        let pose = motions
            .evaluate_partition_cycles(rig.model.skeleton.as_ref()?, &cycles, now)
            .ok()?;
        let palette = BonePalette::from_model_transforms_with_bind(&rig.bind, &pose).ok()?;
        let held = weapon.and_then(|item| {
            held_weapon(
                inventory,
                &alife.entity(id)?.section,
                &item.section,
                rig.model.skeleton.as_ref()?,
                &pose,
            )
        });
        Some(StalkerPose {
            surfaces: skin_ogf_hierarchy(&rig.model, &palette).ok()?,
            held,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
