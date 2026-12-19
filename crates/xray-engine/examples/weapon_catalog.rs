#[path = "../../test_support/stock_overlay.rs"]
mod stock_overlay;
use std::io::{BufWriter, Write};
use xray_formats::vfs_bridge::load_system_ltx_from_vfs;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (_guard, vfs) = stock_overlay::StockOverlay::mount(
        std::env::var_os("XRAY_ANOMALY_ROOT").expect("XRAY_ANOMALY_ROOT"),
    )?;
    let settings = load_system_ltx_from_vfs(&vfs)?;
    let registry = vfs.read_to_string_lossy("scripts/class_registrator.script")?;
    let mut creators = std::collections::BTreeMap::new();
    for line in registry
        .lines()
        .filter(|l| l.trim_start().starts_with("cs_register"))
    {
        let quoted: Vec<_> = line.split('"').skip(1).step_by(2).collect();
        if let [client, server, class, name] = &quoted[..] {
            creators.insert(*class, (*client, *server, *name));
        }
    }
    creators.insert("AMMO", ("CWeaponAmmo", "CSE_ALifeItemAmmo", "wpn_ammo"));
    creators.insert(
        "G_FAKE",
        ("CExplosiveRocket", "CSE_Temporary", "wpn_grenade_fake"),
    );
    creators.insert(
        "G_RPG7",
        ("CExplosiveRocket", "CSE_Temporary", "wpn_grenade_rpg7"),
    );
    creators.insert("II_FOOD", ("CFoodItem", "CSE_ALifeItem", "obj_food"));
    creators.insert("II_BOLT", ("CBolt", "CSE_ALifeItemBolt", "obj_bolt"));
    creators.insert("G_F1", ("CF1", "CSE_ALifeItemGrenade", "wpn_grenade_f1"));
    creators.insert(
        "W_STMGUN",
        (
            "CWeaponStatMgun",
            "CSE_ALifeStationaryMgun",
            "wpn_stat_mgun",
        ),
    );
    let mut names: Vec<_> = settings.sections.keys().collect();
    names.sort();
    let mut out = BufWriter::new(std::fs::File::create(
        std::env::args_os().nth(1).expect("TSV path"),
    )?);
    let columns = "class kind repair_type repair_only repair_min_condition repair_max_condition repair_add_condition repair_use_parts repair_parts_sections repair_part_bonus max_uses empty_weight cam_max_angle cam_max_angle_horz cam_step_angle_horz cam_dispersion_frac cam_return zoom_cam_relax_speed zoom_cam_step_angle_horz k_cam_dispersion cycle_down base_dispersioned_bullets_count base_dispersioned_bullets_speed light_disabled light_color light_range light_var_color light_var_range light_time silencer_light_range silencer_light_time silencer_smoke_particles silencer_flame_particles grenade_flame_particles explode_particles parent_section use_engine_attachments modular_attachments slot inv_weight hit_power_2 PDM_disp_base PDM_disp_vel_factor PDM_disp_accel_factor PDM_disp_crouch PDM_disp_crouch_no_acc ammo_class ammo_mag_size fire_modes rpm hit_power fire_distance bullet_speed fire_dispersion_base condition_shot_dec condition_queue_shot_dec misfire_start_condition misfire_end_condition misfire_start_prob misfire_end_prob scope_status scopes silencer_status silencer_name grenade_launcher_status grenade_launcher_name grenade_class upgrades hud visual snd_shoot snd_reload snd_empty fire_particles shell_particles box_size k_disp k_hit k_dist k_ap buck_shot bullet_material cam_dispersion cam_dispersion_inc cam_relax_speed zoom_cam_dispersion scope_zoom_factor tri_state_reload scope_name scopes_sect rocket_class launch_speed ammo_grenade_vel scope_zoom_factor_alt scope_texture snd_silncer_shot snd_draw snd_holster snd_open_weapon snd_add_cartridge snd_close_weapon snd_shoot_grenade snd_reload_grenade flame_particles smoke_particles grenade_vel k_air_resistance impair allow_ricochet magnetic_beam rpm_mode_2 fake_grenade_name blast blast_r blast_impulse frag_hit fragments frag_hit_power frag_hit_impulse force_min force_max force_const force_grow_speed destroy_time frags frags_r fragment_speed frags_ap frags_air_resistance frags_allow_ricochet frags_magnetic_beam_shot explosion_particles snd_explode bullet_hit_power_k bullet_speed_k fire_dispersion_base_k cam_dispersion_k condition_shot_dec_k";
    let animations = "item_visual anm_attack anm_attack2 anm_throw_begin anm_throw_idle anm_throw anm_show anm_hide anm_shots anm_shots_aim anm_reload anm_reload_empty anm_reload_misfire anm_idle_aim anm_open anm_add_cartridge anm_close";
    writeln!(
        out,
        "section\tclient\tserveur\tfactory\tcouverture\tpersistance\tcas_campagne\t{}\t{}",
        columns.replace(' ', "\t"),
        animations.replace(' ', "\t")
    )?;
    for name in names {
        let value = |key: &str| settings.read_str(name, key).unwrap_or("");
        let class = value("class");
        if name.starts_with("mp_") || name == "helicopter_missile" {
            continue;
        }
        let optic = settings.read_str("addons_table", name) == Some("scope");
        let kit = class == "II_FOOD"
            && value("kind") == "i_repair"
            && value("repair_only")
                .split(',')
                .map(str::trim)
                .any(|s| matches!(s, "pistol" | "shotgun" | "rifle_5" | "rifle_7" | "knife"));
        if !(kit
            || optic
            || class.starts_with("WP_")
            || matches!(
                class,
                "G_F1"
                    | "G_F1_S"
                    | "G_RGD5_S"
                    | "II_BOLT"
                    | "W_STMGUN"
                    | "AMMO"
                    | "AMMO_S"
                    | "S_OG7B"
                    | "S_M209"
                    | "S_VOG25"
                    | "G_FAKE"
                    | "G_RPG7"
            ))
        {
            continue;
        }
        let (client, server, factory) = creators.get(class).copied().unwrap_or(("", "", ""));
        let (status, state) = match class {
            _ if kit => ("partielle", "inventaire / utilisations"),
            _ if optic => ("partielle", "inventaire / section enfant"),
            "G_F1" | "G_F1_S" | "G_RGD5_S" => ("partielle", "inventaire / minuterie"),
            "II_BOLT" => ("partielle", "inventaire / hors vol"),
            "W_STMGUN" => ("partielle", "objet dynamique / état CSE de l’affût"),
            _ if name == "ammo_binoc" => ("capacité nulle", ""),
            _ if name == "ammo_base" => ("base LTX", ""),
            _ if name == "wpn_upd" => ("partielle", "inventaire / condition"),
            "WP_BINOC" | "WP_KNIFE" => ("partielle", "inventaire + état arme"),
            "G_FAKE" | "G_RPG7" => ("partielle", "projectile en vol non sauvegardé"),
            "WP_SCOPE" | "WP_SILEN" | "WP_GLAUN" => ("partielle", "inventaire / drapeau"),
            "AMMO" | "AMMO_S" | "S_OG7B" | "S_M209" | "S_VOG25" => ("partielle", "a_elapsed"),
            "WP_BM16" | "WP_ASHTG" | "WP_SHOTG" | "WP_RG6" => ("partielle", "arme + AmmoIDs"),
            "WP_AK74" | "WP_GROZA" => ("partielle", "arme + mode et réserve grenade"),
            _ if name == "wpn_dynamo_hand" => ("partielle", "inventaire / cycle et condition"),
            _ => ("partielle", "arme"),
        };
        let test = match class {
            _ if state.is_empty() || matches!(class, "G_FAKE" | "G_RPG7") => "",
            _ if kit => "entretien et consommation",
            "W_STMGUN" => "poste, caméra, tir, rechargement et reprise à froid",
            "II_BOLT" => "lancer, limite Lua et ramassage",
            _ if name == "wpn_upd" => "objet de quête, refus de dépôt et reprise à froid",
            _ if name == "wpn_dynamo_hand" => "cycle interne, animation et reprise à froid",
            "WP_BINOC" => "zoom",
            "G_F1" | "G_F1_S" | "G_RGD5_S" => "lancer et temporisation",
            "WP_KNIFE" => "attaque secondaire",
            "WP_SCOPE" | "WP_SILEN" | "WP_GLAUN" | "II_FOOD" => "paire Factory",
            "AMMO" | "AMMO_S" | "S_OG7B" | "S_M209" | "S_VOG25" => "boîte et capacité",
            _ => "chargement et tir de chaque munition, poids et montages compatibles",
        };
        write!(
            out,
            "{name}\t{client}\t{server}\t{factory}\t{status}\t{state}\t{test}"
        )?;
        for key in columns.split_whitespace() {
            let field = if key == "scope_name" && !value("scopes_sect").is_empty() {
                settings.read_str(value("scopes_sect"), key).unwrap_or("")
            } else {
                value(key)
            };
            write!(out, "\t{}", field.replace('\t', " "))?;
        }
        for key in animations.split_whitespace() {
            write!(
                out,
                "\t{}",
                settings
                    .read_str(value("hud"), key)
                    .unwrap_or("")
                    .replace('\t', " ")
            )?;
        }
        writeln!(out)?;
    }
    out.flush()?;
    Ok(())
}
