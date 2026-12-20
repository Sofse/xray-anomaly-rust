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

impl PoseCache {
    pub(crate) fn pose(
        &mut self,
        vfs: &VirtualFileSystem,
        alife: &AlifeManager,
        id: u16,
        inventory: &InventoryManager,
        now: f32,
    ) -> Option<Vec<SkinnedMeshPart>> {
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
        let slot = if ready {
            let cfg = inventory.item_settings.as_ref()?;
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
                .map(|item| cfg.read_i32(&item.section, "animation_slot", 0))
                .unwrap_or(0)
        } else {
            0
        };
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
        skin_ogf_hierarchy(&rig.model, &palette).ok()
    }
}
