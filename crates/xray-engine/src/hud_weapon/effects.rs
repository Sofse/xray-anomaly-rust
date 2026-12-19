//! Weapon emitters backed by particles.xr and loose .pe/.pg resources.
use super::*;
use xray_formats::ogf::XRAY_IDENTITY_MATRIX;
use xray_formats::particle_sim::{
    ParticleBillboardDrawBatch, ParticleEffectInstance, ParticleGroupInstance,
};
use xray_formats::particles::ParticlesLibrary;

#[derive(Clone, Debug, PartialEq)]
pub struct Effects {
    pub flash: Option<Flash>,
    pub flame: Option<String>,
    pub smoke: Option<String>,
    pub shell: Option<String>,
    pub explosion: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flash {
    color: [f32; 3],
    range: f32,
    color_variance: f32,
    range_variance: f32,
    pub duration: f32,
}

impl Flash {
    fn load(cfg: &OwnedLtxDocument, section: &str, quiet: bool) -> Option<Self> {
        if cfg.read_bool(section, "light_disabled", false) {
            return None;
        }
        let key = |key: &str| {
            if quiet {
                format!("silencer_light_{key}")
            } else {
                format!("light_{key}")
            }
        };
        let num = |name: &str| cfg.read_f32(section, &key(name), 0.);
        let duration = num("time");
        let range = num("range");
        let color = hud_measure_vec3(cfg, section, &key("color"))?;
        (duration > 0. && range > 0.).then_some(Self {
            duration,
            range,
            color,
            color_variance: num("var_color"),
            range_variance: num("var_range"),
        })
    }

    pub(super) fn sample(mut self, seed: &mut u64) -> Self {
        let mut unit = || {
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (*seed >> 40) as f32 / 8388608. - 1.
        };
        self.range += unit() * self.range_variance;
        self.color = self.color.map(|v| v + unit() * self.color_variance);
        self
    }

    pub(super) fn light(self, remaining: f32) -> (f32, [f32; 4]) {
        let scale = (remaining / self.duration).clamp(0., 1.);
        let [r, g, b] = self.color;
        ((self.range * scale).max(0.1), [r, g, b, scale])
    }
}

impl Effects {
    pub(super) fn load(
        cfg: &OwnedLtxDocument,
        section: &str,
        secondary: bool,
        silenced: bool,
        missile: Option<&str>,
    ) -> Self {
        let effect = |name: &str, key: &str| {
            cfg.read_str(name, key)
                .filter(|s| !s.is_empty() && *s != "none")
                .map(str::to_owned)
        };
        let flame = if secondary {
            "grenade_flame_particles"
        } else if silenced {
            "silencer_flame_particles"
        } else {
            "flame_particles"
        };
        let smoke = if silenced {
            "silencer_smoke_particles"
        } else {
            "smoke_particles"
        };
        Self {
            flash: Flash::load(cfg, section, silenced),
            flame: effect(section, flame),
            smoke: if secondary {
                None
            } else {
                effect(section, smoke)
            },
            shell: if secondary {
                None
            } else {
                effect(section, "shell_particles")
            },
            explosion: missile.and_then(|m| effect(m, "explode_particles")),
        }
    }
}

enum Emitter {
    Group(ParticleGroupInstance),
    Effect(Box<ParticleEffectInstance>),
}

#[derive(Default)]
pub(crate) struct WeaponParticles {
    library: Option<ParticlesLibrary>,
    emitters: Vec<Emitter>,
    pub(super) seed: u64,
    remaining_ms: f64,
}

impl WeaponParticles {
    // Shaders may list the colour atlas followed by a distortion map.
    pub(crate) fn textures(value: &str) -> impl Iterator<Item = &str> {
        value
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.trim_end_matches(".dds").trim_end_matches(".tga"))
    }

    pub(crate) fn load(&mut self, vfs: &VirtualFileSystem) {
        self.clear();
        self.library = xray_formats::vfs_bridge::load_particles_from_vfs(vfs)
            .map_err(|e| eprintln!("[particles] cannot read weapon effects: {e:?}"))
            .ok();
    }
    pub(crate) fn shoot(
        &mut self,
        fx: &Effects,
        muzzle: [f32; 3],
        shell: Option<[f32; 3]>,
        forward: [f32; 3],
        velocity: [f32; 3],
    ) {
        for n in [&fx.flame, &fx.smoke].into_iter().flatten() {
            self.play(n, muzzle, forward, velocity);
        }
        if let (Some(n), Some(pos)) = (&fx.shell, shell) {
            self.play(n, pos, forward, velocity);
        }
    }

    pub(super) fn clear(&mut self) {
        self.emitters.clear();
        self.remaining_ms = 0.;
    }
    pub(super) fn play(
        &mut self,
        name: &str,
        pos: [f32; 3],
        direction: [f32; 3],
        velocity: [f32; 3],
    ) {
        let Some(lib) = self.library.as_ref() else {
            return;
        };
        let z = normalize3(direction);
        let (x, y) = if z[1].abs() < 0.9999 {
            let x = normalize3([z[2], 0., -z[0]]);
            (x, [z[1] * x[2], z[2] * x[0] - z[0] * x[2], -z[1] * x[0]])
        } else {
            let (up, right) = vector_generate_orthonormal_basis(z);
            (right, up)
        };
        let mut matrix = XRAY_IDENTITY_MATRIX;
        for (row, v) in matrix.iter_mut().zip([x, y, z, pos]) {
            row[..3].copy_from_slice(&v);
        }
        self.seed = self.seed.wrapping_add(0x9e3779b97f4a7c15);
        let source = if let Some(group) = lib.find_group(name) {
            let Ok(mut g) = ParticleGroupInstance::compile(group.clone(), lib, self.seed) else {
                return;
            };
            g.update_parent(matrix, velocity, false);
            g.play();
            Emitter::Group(g)
        } else if let Some(def) = lib.find_effect(name) {
            let mut effect = Box::new(ParticleEffectInstance::new(def.clone(), self.seed));
            effect.update_parent(matrix, velocity, false);
            effect.play();
            Emitter::Effect(effect)
        } else {
            return;
        };
        self.emitters.push(source);
    }

    pub(super) fn advance(&mut self, dt: f32, world: Option<&LoadedWorld>) {
        if self.emitters.is_empty() || dt <= 0. {
            return;
        }
        let Some(lib) = &self.library else {
            return;
        };
        self.remaining_ms += f64::from(dt) * 1000.;
        let ms = self.remaining_ms as u32;
        self.remaining_ms -= f64::from(ms);
        if ms == 0 {
            return;
        }
        let geometry = world.and_then(|w| w.cform.as_ref()).map(|m| m.build_bvh());
        self.emitters.retain_mut(|source| match source {
            Emitter::Group(g) => {
                if let Some(bvh) = &geometry {
                    g.step_with_cform(ms, lib, bvh);
                } else {
                    g.step(ms, lib);
                }
                g.is_playing()
            }
            Emitter::Effect(e) => {
                if let Some(bvh) = &geometry {
                    e.step_with_cform(ms, bvh);
                } else {
                    e.step(ms);
                }
                if e.is_looped() {
                    e.stop(true);
                }
                e.is_playing()
            }
        });
    }

    pub(crate) fn batches(&self, camera: &FirstPersonCamera) -> Vec<ParticleBillboardDrawBatch> {
        let (x, y, z) = (camera.right(), camera.up(), camera.forward());
        let mut out = Vec::new();
        for emitter in &self.emitters {
            match emitter {
                Emitter::Group(g) => out.extend(g.emit_billboards(x, y, z)),
                Emitter::Effect(e) => {
                    let instances = e.emit_billboards(x, y, z);
                    if !instances.is_empty() {
                        out.push(ParticleBillboardDrawBatch {
                            instances,
                            effect_name: e.def.name.clone(),
                            texture: e.def.texture.clone(),
                            shader: e.def.shader.clone(),
                        });
                    }
                }
            }
        }
        out
    }
}

impl HudWeaponController {
    // Use the same animated hand anchor and item palette as collect_draw_parts.
    pub(super) fn shot_points(&self, camera: &FirstPersonCamera) -> ([f32; 3], Option<[f32; 3]>) {
        let fallback = self.compute_muzzle_world_pos(camera);
        let Some((cfg, hud)) = self.weapon_hud_config() else {
            return (fallback, None);
        };
        let [right, _] = self.active_hands_ogfs();
        let weapon = self.active_weapon_ogf();
        let draw = self.backpack_weapon_draw.as_ref();
        let time = draw.map_or(0., |d| d.right.duration() - self.state_timer_sec);
        let animated = draw
            .and_then(|d| d.right.pose(self.cached_ogf(&right)?, time, false))
            .or_else(|| self.locomotion_players[0].pose(self.cached_ogf(&right)?, &right, false));
        let root = animated
            .as_ref()
            .map(|(_, pose)| pose)
            .or_else(|| self.idle_pose(&right, false).map(|p| p.1))
            .and_then(|pose| self.configured_attachment_transforms(camera, &right, pose))
            .map(|(_, weapon)| weapon);
        let item = draw
            .and_then(|d| d.item.as_ref()?.pose(self.cached_ogf(&weapon)?, time, true))
            .or_else(|| self.locomotion_players[2].pose(self.cached_ogf(&weapon)?, &weapon, true));
        let pose = item
            .as_ref()
            .map(|(_, p)| p)
            .or_else(|| self.idle_pose(&weapon, true).map(|p| p.1));
        let point = |key: &str, bone: &str| {
            let local = hud_measure_vec3(cfg, hud, key)?;
            let id = self
                .cached_ogf(&weapon)?
                .model
                .skeleton
                .as_ref()?
                .bone_id(cfg.read_str(hud, bone)?)?;
            let transform = matrix_mul_43(&root?, pose?.model_transforms.get(id as usize)?);
            Some(transform_point_mat(&transform, local))
        };
        let muzzle = if self
            .active_weapon()
            .operation
            .as_ref()
            .is_some_and(|op| op.grenade_mode)
        {
            point("fire_point2", "fire_bone2")
        } else {
            point("fire_point", "fire_bone")
        };
        let shell = point("shell_point", "shell_bone").or_else(|| {
            let at = hud_measure_vec3(cfg, &self.active_weapon().section, "shell_point")?;
            Some(transform_point_mat(&root?, at))
        });
        let shell = shell.filter(|v| {
            v.iter()
                .zip(camera.position)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f32>()
                <= 4.
        });
        (muzzle.unwrap_or(fallback), shell)
    }
}

#[cfg(test)]
#[path = "../../../test_support/stock_overlay.rs"]
mod stock_overlay;

#[test]
#[ignore = "uses the installed particle library, textures and LTX definitions"]
fn stock_weapon_effects_emit_textured_particles() {
    let (_guard, vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let cfg = xray_formats::vfs_bridge::load_system_ltx_from_vfs(&vfs).unwrap();
    let mut fx = WeaponParticles::default();
    fx.load(&vfs);
    let mut names = std::collections::BTreeSet::new();
    for section in cfg.sections.keys().filter(|n| {
        !n.starts_with("mp_")
            && *n != "helicopter_missile"
            && cfg
                .read_str(n, "class")
                .is_some_and(|s| s.starts_with("WP_") || s.starts_with("G_"))
    }) {
        for key in [
            "shell_particles",
            "flame_particles",
            "smoke_particles",
            "explode_particles",
            "silencer_smoke_particles",
            "silencer_flame_particles",
            "grenade_flame_particles",
        ] {
            if let Some(name) = cfg
                .read_str(section, key)
                .filter(|s| !s.is_empty() && *s != "none")
            {
                names.insert(name);
            }
        }
    }
    let camera = FirstPersonCamera::default();
    let mut missing = std::collections::BTreeSet::new();
    let mut empty = Vec::new();
    for &name in &names {
        fx.clear();
        fx.play(name, [0., 1., 3.], [0., 0., 1.], [0.; 3]);
        assert_eq!(fx.emitters.len(), 1, "{name}");
        let enabled = fx
            .library
            .as_ref()
            .unwrap()
            .find_group(name)
            .is_none_or(|g| {
                g.effects
                    .iter()
                    .any(|e| e.flags & xray_formats::particles::pg_effect_flags::FL_ENABLED != 0)
            });
        let mut visible = false;
        for _ in 0..32 {
            fx.advance(0.033, None);
            for b in fx.batches(&camera) {
                for texture in b
                    .texture
                    .as_deref()
                    .into_iter()
                    .flat_map(WeaponParticles::textures)
                {
                    let path = format!(r"textures\{}.dds", texture.trim_end_matches(".dds"));
                    if !vfs.exists(&path) {
                        missing.insert(path);
                    } else {
                        visible = true;
                    }
                }
                assert!(
                    b.instances.iter().all(|i| i
                        .center
                        .iter()
                        .chain(&i.half_size)
                        .all(|v| v.is_finite())),
                    "{name}"
                );
            }
            if fx.emitters.is_empty() {
                break;
            }
        }
        if !enabled {
            assert_eq!(name, r"weapons\fake_shells");
            assert!(!visible, "disabled group emitted particles");
        } else if !visible {
            empty.push(name);
        }
    }
    eprintln!(
        "{} particle definitions, no textured emission: {empty:?}, missing: {missing:?}",
        names.len()
    );
    assert_eq!(names.len(), 32);
    assert!(empty.is_empty() && missing.is_empty());
}
