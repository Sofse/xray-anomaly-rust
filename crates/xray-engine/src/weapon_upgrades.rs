//! Equipment upgrades from the groups referenced by the item's section.
//! Merchant availability, parts and charges belong to the invoking script.
use xray_core::ltx_loader::OwnedLtxDocument;

fn list<'a>(
    cfg: &'a OwnedLtxDocument,
    section: &str,
    key: &str,
) -> impl Clone + Iterator<Item = &'a str> {
    cfg.read_str(section, key)
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn available(
    cfg: &OwnedLtxDocument,
    section: &str,
    installed: &[String],
) -> Vec<String> {
    let mut result = Vec::new();
    let groups = list(cfg, section, "upgrades");
    let locked: std::collections::BTreeSet<_> = groups
        .clone()
        .flat_map(|group| list(cfg, group, "elements"))
        .filter(|&id| !installed.iter().any(|up| up == id))
        .flat_map(|id| list(cfg, id, "effects"))
        .collect();
    for group in groups {
        if locked.contains(group)
            && !installed
                .iter()
                .any(|id| list(cfg, id, "effects").any(|g| g == group))
        {
            continue;
        }
        let elements = list(cfg, group, "elements").collect::<Vec<_>>();
        if installed.iter().any(|id| elements.contains(&id.as_str())) {
            continue;
        }
        for id in elements {
            let Some(effect) = cfg
                .read_str(id, "section")
                .and_then(|s| cfg.sections.get(s))
            else {
                continue;
            };
            // Do not approve a partial edit when an effect needs a calibre
            // conversion or other unsupported operation.
            let mut changed = false;
            let supported = effect
                .entries
                .iter()
                .all(|(key, value)| match key.as_str() {
                    "value" | "cost" => true,
                    "inv_weight"
                    | "rpm"
                    | "fire_dispersion_base"
                    | "fire_distance"
                    | "bullet_speed"
                    | "cam_dispersion"
                    | "cam_dispersion_inc"
                    | "zoom_cam_dispersion"
                    | "zoom_cam_dispersion_inc"
                    | "zoom_cam_relax_speed"
                    | "cam_dispersion_frac"
                    | "zoom_cam_dispersion_frac"
                    | "cam_max_angle"
                    | "zoom_cam_max_angle"
                    | "cam_max_angle_horz"
                    | "zoom_cam_max_angle_horz"
                    | "cam_step_angle_horz"
                    | "zoom_cam_step_angle_horz"
                    | "cam_relax_speed"
                    | "condition_shot_dec"
                    | "condition_queue_shot_dec"
                    | "misfire_start_condition"
                    | "misfire_end_condition"
                    | "misfire_start_prob"
                    | "misfire_end_prob"
                    | "fire_dispersion_condition_factor"
                    | "PDM_disp_base"
                    | "PDM_disp_vel_factor"
                    | "PDM_disp_accel_factor"
                    | "PDM_disp_crouch_no_acc"
                    | "PDM_disp_crouch" => {
                        changed = true;
                        value.parse::<f32>().is_ok_and(f32::is_finite)
                    }
                    _ => false,
                });
            if changed && supported {
                result.push(id.to_owned());
            }
        }
    }
    result
}

pub(crate) fn value(
    cfg: &OwnedLtxDocument,
    section: &str,
    installed: &[String],
    key: &str,
    default: f32,
) -> f32 {
    let base = cfg.read_f32(section, key, default);
    installed
        .iter()
        .filter_map(|up| cfg.read_str(up, "section"))
        .fold(base, |v, e| v + cfg.read_f32(e, key, 0.))
}

pub(crate) fn maintenance_kit(cfg: &OwnedLtxDocument, section: &str) -> bool {
    cfg.read_str(section, "class") == Some("II_FOOD")
        && cfg.read_str(section, "kind") == Some("i_repair")
        && (1..=255).contains(&cfg.read_i32(section, "max_uses", 0))
        && cfg.read_f32(section, "repair_add_condition", 0.) > 0.
        && list(cfg, section, "repair_only")
            .any(|ty| matches!(ty, "pistol" | "shotgun" | "rifle_5" | "rifle_7" | "knife"))
}
