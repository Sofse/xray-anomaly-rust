use super::*;
use crate::ui_inventory::InventoryItem;

#[derive(Clone, Debug, PartialEq)]
pub struct Fragmentation {
    pub count: u16,
    pub range: f32,
    pub speed: f32,
    pub power: f32,
    pub ap: f32,
    pub drag: f32,
    pub ricochet: bool,
    pub magnetic: bool,
    pub mark_size: f32,
}

impl Fragmentation {
    fn load(cfg: &OwnedLtxDocument, section: &str) -> Option<Self> {
        let count = u16::try_from(cfg.read_i32(section, "frags", 0)).ok()?;
        let range = cfg.read_f32(section, "frags_r", 0.);
        let speed = cfg.read_f32(section, "fragment_speed", 0.);
        if count == 0 || range <= 0. || speed <= 0. {
            return None;
        }
        Some(Self {
            count,
            range,
            speed,
            power: cfg.read_f32(section, "frag_hit", 0.),
            ap: cfg.read_f32(section, "frags_ap", 1.),
            drag: cfg.read_f32(section, "frags_air_resistance", 1.),
            ricochet: cfg.read_bool(section, "frags_allow_ricochet", true),
            magnetic: cfg.read_bool(section, "frags_magnetic_beam_shot", false),
            mark_size: cfg.read_f32(section, "wm_size", 0.),
        })
    }
}

/// Per-instance state mirrored from the inventory. No default ammunition is synthesized.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponOperation {
    pub uid: u64,
    pub modes: Vec<i8>,
    pub mode: u8,
    pub condition: f32,
    pub jammed: bool,
    pub melee_secondary: Option<f32>,
    pub binoculars: bool,
    pub dynamo: bool,
    pub per_shell: bool,
    pub(super) reload_mark: Option<String>,
    pub silenced: bool,
    pub grenade_mode: bool,
    pub(super) launcher_attached: bool,
    pub blast: Option<(f32, f32)>,
    pub throw: Option<super::throwing::ThrowParameters>,
    pub fragments: Option<Fragmentation>,
    pub sounds: Arc<super::sounds::WeaponSounds>,
    pub effects: Arc<super::effects::Effects>,
    pub scope_fov: Option<f32>,
    pub scope_texture: Option<String>,
    pub hidden_bones: Vec<&'static str>,
    pub speed: f32,
    pub gravity: f32,
    pub collision: [f32; 2],
    pub minimum_speed: f32,
    pub ricochet: bool,
    pub magnetic: bool,
    pub drag: f32,
    pub pellets: u16,
    pub dispersion: f32,
    pub actor_base: f32,
    pub actor_aim: f32,
    pub movement: f32,
    pub acceleration: f32,
    pub crouch: f32,
    pub crouch_still: f32,
    pub buckshot_factor: f32,
    pub base_shots: u32,
    pub base_speed: f32,
    pub condition_dispersion: f32,
    pub recoil: [recoil::Profile; 2],
    pub burst_rpm: f32,
    pub cycle_down: bool,
    pub wear: [f32; 2],
    pub misfire: [f32; 4],
}

impl WeaponOperation {
    pub fn jam_probability(&self) -> f32 {
        // CWeapon::GetConditionMisfireProbability
        let [start, end, low, high] = self.misfire;
        if self.condition > start {
            return 0.;
        }
        if self.condition < end {
            return high.clamp(0., 1.);
        }
        let t = if start > end {
            (start - self.condition) / (start - end)
        } else {
            0.
        };
        (low + (high - low) * t).clamp(0., 1.)
    }
    /// Actor_Weapon.cpp and WeaponDispersion.cpp. The owner contribution is
    /// added in radians. A stationary NPC controller has its own accuracy.
    pub(super) fn player_spread(
        &self,
        shot: u32,
        aimed: bool,
        speed: f32,
        angular_speed: f32,
        crouched: bool,
        accelerated: bool,
    ) -> f32 {
        let base = self.dispersion * (1. + self.condition_dispersion * (1. - self.condition));
        if shot <= self.base_shots || self.melee_secondary.is_some() || self.grenade_mode {
            return base;
        }
        if aimed {
            return base + self.actor_aim;
        }
        let mut extra = self.actor_base
            * (1. + speed / 10. * self.movement)
            * (1. + angular_speed / 10. * self.movement);
        if accelerated || !crouched {
            extra *= 1. + self.acceleration;
        }
        if crouched {
            extra *= 1. + self.crouch;
            if !accelerated {
                extra *= 1. + self.crouch_still;
            }
        }
        if self.pellets > 1 {
            extra *= self.buckshot_factor;
        }
        base + extra
    }

    pub fn queue(&self) -> i8 {
        self.modes[usize::from(self.mode)]
    }
}

impl WeaponSpec {
    pub(crate) fn configure_operation(
        &mut self,
        cfg: &OwnedLtxDocument,
        entry: &InventoryItem,
        ammo: &str,
    ) {
        let w = entry.section.as_str();
        let f = |k, d| crate::weapon_upgrades::value(cfg, w, &entry.upgrades, k, d);
        let a = |k, d| cfg.read_f32(ammo, k, d);
        self.bullet_material = cfg
            .read_str(ammo, "bullet_material")
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let melee = cfg.read_str(w, "class") == Some("WP_KNIFE");
        let binoculars = cfg.read_str(w, "class") == Some("WP_BINOC");
        let throw = cfg
            .read_str(w, "class")
            .filter(|c| crate::alife_manager::throwable(c))
            .map(|_| super::throwing::ThrowParameters::load(cfg, w));
        let missile = if cfg.read_str(w, "class") == Some("II_BOLT") {
            None
        } else if throw.is_some() {
            Some(w)
        } else if entry.grenade_mode || cfg.read_str(w, "class") == Some("WP_RG6") {
            cfg.read_str(ammo, "fake_grenade_name")
        } else {
            cfg.read_str(w, "rocket_class")
        };
        let blast = missile.and_then(|m| {
            let power = cfg.read_f32(m, "blast", 0.);
            let radius = cfg.read_f32(m, "blast_r", 0.);
            (throw.is_some() || (power > 0. && radius > 0.)).then_some((power, radius))
        });
        let speed = if entry.grenade_mode {
            let launcher = cfg.read_str(w, "grenade_launcher_name").unwrap_or("");
            a(
                "ammo_grenade_vel",
                f("grenade_vel", cfg.read_f32(launcher, "grenade_vel", 0.)),
            )
        } else if blast.is_some() {
            a("ammo_grenade_vel", f("launch_speed", 0.))
        } else {
            f("bullet_speed", 0.)
        };
        let installed = |key, flag| match cfg.read_i32(w, key, 0) {
            1 => true,
            2 => entry.addon_flags & flag != 0,
            _ => false,
        };
        let attached = installed("scope_status", 1);
        let scope_section = if attached && cfg.read_i32(w, "scope_status", 0) == 2 {
            cfg.read_str(cfg.read_str(w, "scopes_sect").unwrap_or(w), "scope_name")
        } else if attached || binoculars {
            Some(w)
        } else {
            None
        };
        let scope_section = scope_section.filter(|_| !entry.grenade_mode);
        let scope_fov = scope_section
            .map(|s| cfg.read_f32(s, "scope_zoom_factor", 0.) * 0.75)
            .filter(|&v| v > 0.);
        let scope_texture = scope_section
            .and_then(|s| cfg.read_str(s, "scope_texture"))
            .filter(|s| !s.is_empty() && *s != "none")
            .map(str::to_owned);
        let silenced = !entry.grenade_mode && installed("silencer_status", 4);
        // CWeapon::UpdateHUDAddonsVisibility
        let mut hidden_bones = Vec::new();
        if cfg.read_bool(w, "use_engine_attachments", true) {
            if cfg.read_bool(w, "modular_attachments", false) {
                hidden_bones.push("wpn_scope");
                if cfg.read_i32(w, "scope_status", 0) == 2 {
                    hidden_bones.push(if attached {
                        "wpn_scoped_hide"
                    } else {
                        "wpn_scoped_unhide"
                    });
                }
            } else if !attached {
                hidden_bones.push("wpn_scope");
            }
            if !installed("silencer_status", 4) {
                hidden_bones.push("wpn_silencer");
            }
            if !installed("grenade_launcher_status", 2) {
                hidden_bones.push("wpn_launcher");
            }
        }
        let sil = cfg.read_str(w, "silencer_name").unwrap_or("");
        let coef = |key| {
            if silenced && entry.addon_flags & 4 != 0 {
                cfg.read_f32(sil, key, 1.).clamp(0.01, 2.)
            } else {
                1.
            }
        };
        let handling = |key| {
            let mut k = coef(key);
            if let Some(s) = scope_section.filter(|&s| s != w) {
                k *= cfg.read_f32(s, key, 1.).clamp(0.01, 2.);
            }
            if entry.addon_flags & 2 != 0
                && let Some(s) = cfg.read_str(w, "grenade_launcher_name")
            {
                k *= cfg.read_f32(s, key, 1.).clamp(0.01, 2.);
            }
            k
        };
        let actor = |key| cfg.read_f32("actor", key, 0.);
        let mut modes: Vec<i8> = cfg
            .read_str(w, "fire_modes")
            .unwrap_or("1")
            .split(',')
            .filter_map(|s| s.trim().parse().ok())
            .filter(|&m| m == -1 || m > 0)
            .collect();
        if entry.grenade_mode {
            modes.clear();
        }
        if modes.is_empty() {
            modes.push(1);
        }
        let mode = entry.fire_mode_index.min((modes.len() - 1) as u8);
        let hit = cfg
            .read_str(w, "hit_power")
            .and_then(|v| v.split(',').next()?.trim().parse::<f32>().ok());
        if let Some(power) = hit {
            self.base_damage = 100. * power * a("k_hit", 1.) * coef("bullet_hit_power_k");
        }
        self.range_meters = f("fire_distance", self.range_meters) * a("k_dist", 1.);
        self.penetration_power = a("k_ap", self.penetration_power);
        self.wallmark_size = a("wm_size", self.wallmark_size);
        self.recoil_pitch_kick = f("cam_dispersion", 0.).to_radians()
            * handling("cam_dispersion_k")
            * a("k_cam_dispersion", 1.);
        let wear = f("condition_shot_dec", 0.);
        let impair = a("impair", 1.) * coef("condition_shot_dec_k");
        let manager = |key, default| cfg.read_f32("bullet_manager", key, default);
        self.operation = Some(WeaponOperation {
            uid: entry.uid,
            mode,
            modes,
            condition: entry.condition,
            jammed: entry.jammed,
            binoculars,
            dynamo: cfg.read_str(w, "script_binding") == Some("bind_dynamo_hand.init"),
            melee_secondary: melee.then(|| {
                cfg.read_str(w, "hit_power_2")
                    .and_then(|v| v.split(',').next()?.trim().parse::<f32>().ok())
                    .map_or(self.base_damage, |power| 100. * power)
            }),
            per_shell: cfg.read_bool(w, "tri_state_reload", false),
            reload_mark: cfg.read_str(w, "motion_mark_reload").map(str::to_owned),
            silenced,
            grenade_mode: entry.grenade_mode,
            launcher_attached: installed("grenade_launcher_status", 2),
            blast,
            throw,
            effects: Arc::new(effects::Effects::load(
                cfg,
                w,
                entry.grenade_mode,
                silenced,
                missile,
            )),
            scope_fov,
            scope_texture,
            hidden_bones,
            fragments: missile.and_then(|m| Fragmentation::load(cfg, m)),
            sounds: Arc::new(super::sounds::WeaponSounds::load(cfg, w, missile)),
            speed: speed * coef("bullet_speed_k"),
            gravity: manager("gravity_const", 9.81),
            minimum_speed: manager("min_bullet_speed", 3.),
            collision: [
                manager("collision_energy_min", 0.8),
                manager("collision_energy_max", 0.5),
            ],
            ricochet: cfg.read_bool(ammo, "allow_ricochet", true),
            magnetic: cfg.read_bool(ammo, "magnetic_beam", false),
            drag: if blast.is_some() {
                0.
            } else {
                a("k_air_resistance", manager("air_resistance_k", 0.))
            },
            pellets: cfg.read_i32(ammo, "buck_shot", 1).clamp(1, 255) as u16,
            dispersion: f("fire_dispersion_base", 0.).to_radians()
                * a("k_disp", 1.)
                * coef("fire_dispersion_base_k"),
            actor_base: actor("disp_base").to_radians()
                * f("PDM_disp_base", 1.)
                * handling("PDM_disp_base_k"),
            actor_aim: actor("disp_aim").to_radians(),
            movement: actor("disp_vel_factor")
                * f("PDM_disp_vel_factor", 1.)
                * handling("PDM_disp_vel_k"),
            acceleration: actor("disp_accel_factor")
                * f("PDM_disp_accel_factor", 1.)
                * handling("PDM_disp_accel_k"),
            crouch: actor("disp_crouch_factor") * f("PDM_disp_crouch", 1.),
            crouch_still: actor("disp_crouch_no_acc_factor") * f("PDM_disp_crouch_no_acc", 1.),
            buckshot_factor: f("PDM_disp_buckshot", 1.),
            base_shots: cfg.read_i32(w, "base_dispersioned_bullets_count", 0).max(0) as u32,
            base_speed: f("base_dispersioned_bullets_speed", speed) * coef("bullet_speed_k"),
            condition_dispersion: f("fire_dispersion_condition_factor", 0.),
            recoil: [false, true].map(|zoom| {
                let param = |key, zoom_key, fallback: f32| {
                    let base = f(key, fallback);
                    if zoom { f(zoom_key, base) } else { base }
                };
                let limit = |key, zoom_key| {
                    param(key, zoom_key, 0.)
                        .to_radians()
                        .abs()
                        .max(f32::EPSILON)
                };
                recoil::Profile {
                    dispersion: param("cam_dispersion", "zoom_cam_dispersion", 0.).to_radians()
                        * handling("cam_dispersion_k")
                        * a("k_cam_dispersion", 1.),
                    increment: param("cam_dispersion_inc", "zoom_cam_dispersion_inc", 0.)
                        .to_radians()
                        * handling("cam_dispersion_inc_k"),
                    fraction: param("cam_dispersion_frac", "zoom_cam_dispersion_frac", 0.7).abs(),
                    vertical_limit: limit("cam_max_angle", "zoom_cam_max_angle"),
                    horizontal_limit: limit("cam_max_angle_horz", "zoom_cam_max_angle_horz"),
                    horizontal_step: param("cam_step_angle_horz", "zoom_cam_step_angle_horz", 0.)
                        .to_radians(),
                    recovery: if cfg.read_i32(w, "cam_return", 1) != 0 {
                        param("cam_relax_speed", "zoom_cam_relax_speed", 0.)
                            .to_radians()
                            .abs()
                    } else {
                        0.
                    },
                }
            }),
            burst_rpm: f("rpm_mode_2", self.rpm),
            cycle_down: cfg.read_bool(w, "cycle_down", false),
            wear: [wear * impair, f("condition_queue_shot_dec", wear) * impair],
            misfire: [
                f("misfire_start_condition", 0.),
                f("misfire_end_condition", 0.),
                f("misfire_start_prob", 0.),
                f("misfire_end_prob", 0.),
            ],
        });
        if melee {
            self.clip_capacity = 0;
            self.recoil_pitch_kick = 0.;
            self.penetration_power = 0.;
            self.bullet_material = Some(r"objects\knife".to_owned());
            let op = self.operation.as_mut().unwrap();
            op.ricochet = false;
            op.pellets = 1;
        }
        self.select_mode(0);
        apply_weapon_sound_config(self, cfg);
    }

    pub(super) fn select_mode(&mut self, direction: i32) {
        if let Some(op) = &mut self.operation {
            op.mode = (i32::from(op.mode) + direction).rem_euclid(op.modes.len() as i32) as u8;
            if op.melee_secondary.is_some() {
                self.fire_mode = WeaponFireMode::Melee;
                return;
            }
            self.fire_mode = match op.queue() {
                1 => WeaponFireMode::SemiAuto,
                -1 => WeaponFireMode::FullAuto,
                n => WeaponFireMode::Burst(n as u8),
            };
        }
    }
}
