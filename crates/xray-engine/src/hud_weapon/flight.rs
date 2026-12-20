use super::*;
use xray_formats::cform::{CformModel, RaycastHit};

pub(super) struct Projectile {
    pub(super) spec: Arc<WeaponSpec>,
    shot: u64,
    npc: Option<u16>,
    fragment: bool,
    level: Option<u8>,
    pub(super) origin: [f32; 3],
    pub(super) velocity: [f32; 3],
    age: f32,
    distance: f32,
    ricochet: bool,
    ap: f32,
}

fn length(v: [f32; 3]) -> f32 {
    v[0].hypot(v[1]).hypot(v[2])
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Projectile {
    // Level_Bullet_Manager::trajectory_position. Continue under gravity when the
    // horizontal deceleration phase ends. A new origin is set at each collision.
    fn sample(&self, t: f32) -> ([f32; 3], [f32; 3]) {
        let op = self.spec.operation.as_ref().unwrap();
        let k = if self.velocity[0].hypot(self.velocity[2]) > f32::EPSILON {
            op.drag.max(0.)
        } else {
            0.
        };
        let u = t.min((1. / k - 0.1).max(0.));
        let mut p = std::array::from_fn(|i| {
            self.origin[i] + self.velocity[i] * (t - k * u * (t - u * 0.5))
        });
        let mut v = self.velocity.map(|s| s * (1. - k * u));
        p[1] -= 0.5 * op.gravity * t * t;
        v[1] -= op.gravity * t;
        (p, v)
    }
}

impl HudWeaponController {
    pub fn projectiles_in_flight(&self) -> usize {
        self.projectiles.len()
    }

    pub(crate) fn unit_random(&mut self) -> f32 {
        self.random_state = self
            .random_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        (self.random_state >> 40) as f32 / 16777216.
    }

    fn scatter(&mut self, axis: [f32; 3], angle: f32) -> [f32; 3] {
        let (u, v) = vector_generate_orthonormal_basis(axis);
        let (s, c) = (std::f32::consts::TAU * self.unit_random()).sin_cos();
        let (a, b) = (angle * self.unit_random().sqrt()).sin_cos();
        normalize3(std::array::from_fn(|i| {
            axis[i] * b + (u[i] * c + v[i] * s) * a
        }))
    }

    pub(crate) fn launch(
        &mut self,
        mut spec: WeaponSpec,
        level: Option<u8>,
        origin: [f32; 3],
        axis: [f32; 3],
        velocity: [f32; 3],
        npc: Option<u16>,
    ) {
        let op = spec.operation.as_mut().unwrap();
        let spread = if npc.is_none() && self.mounted.is_none() {
            if self.queue_shots <= op.base_shots && op.base_speed > 0. {
                op.speed = op.base_speed;
            }
            op.player_spread(
                self.queue_shots,
                self.aim_requested && self.ads_blend > 0.95,
                length(velocity),
                self.motion.angular_speed,
                self.crouching,
                self.accelerated,
            )
        } else {
            op.dispersion * (1. + op.condition_dispersion * (1. - op.condition))
        };
        let spec = Arc::new(spec);
        let op = spec.operation.as_ref().unwrap();
        for _ in 0..op.pellets {
            let dir = self.scatter(axis, spread);
            self.projectiles.push(Projectile {
                spec: spec.clone(),
                level,
                npc,
                fragment: false,
                shot: self.shots_fired,
                origin,
                velocity: dir.map(|v| v * op.speed),
                age: 0.,
                distance: 0.,
                ricochet: op.ricochet,
                ap: spec.penetration_power,
            });
        }
    }

    /// CExplosive::Explode sends each fragment through the ordinary bullet manager.
    /// The new projectiles are queued separately while processing the parent.
    fn release_fragments(&mut self, bullet: &Projectile, point: [f32; 3]) {
        let mut spec = (*bullet.spec).clone();
        let op = spec.operation.as_mut().unwrap();
        let Some(frag) = op.fragments.take() else {
            return;
        };
        op.blast = None;
        op.speed = frag.speed;
        op.drag = frag.drag;
        op.magnetic = frag.magnetic;
        op.ricochet = frag.ricochet;
        spec.base_damage = 100. * frag.power;
        spec.range_meters = frag.range;
        spec.wallmark_size = frag.mark_size;
        spec.penetration_power = frag.ap;
        spec.bullet_material = Some(r"objects\bullet".into());
        let spec = Arc::new(spec);
        for _ in 0..frag.count {
            let z = 2. * self.unit_random() - 1.;
            let r = (1. - z * z).sqrt();
            let (s, c) = (std::f32::consts::TAU * self.unit_random()).sin_cos();
            self.projectiles.push(Projectile {
                spec: spec.clone(),
                level: bullet.level,
                shot: bullet.shot,
                npc: bullet.npc,
                fragment: true,
                origin: point,
                velocity: [r * c, r * s, z].map(|v| v * frag.speed),
                distance: 0.,
                age: 0.,
                ap: frag.ap,
                ricochet: frag.ricochet,
            });
        }
    }

    pub(crate) fn explode_thrown(
        &mut self,
        spec: WeaponSpec,
        point: [f32; 3],
        mgr: &mut AlifeManager,
        world: Option<&LoadedWorld>,
        audio: &mut AudioManager,
    ) {
        let bvh = world
            .and_then(|w| w.cform.as_ref())
            .map(CformModel::build_bvh);
        let source = Projectile {
            spec: Arc::new(spec),
            shot: 0,
            npc: None,
            fragment: false,
            level: mgr.level_id,
            origin: point,
            velocity: [0.; 3],
            age: 0.,
            distance: 0.,
            ricochet: false,
            ap: 0.,
        };
        self.detonate(
            &source,
            point,
            Some(mgr),
            bvh.as_ref(),
            world.and_then(|w| w.gamemtl.as_ref()),
            Some(audio),
        );
    }

    fn detonate(
        &mut self,
        bullet: &Projectile,
        point: [f32; 3],
        alife: Option<&mut AlifeManager>,
        bvh: Option<&CformBvh<'_>>,
        lib: Option<&GameMaterialLibrary>,
        audio: Option<&mut AudioManager>,
    ) {
        let op = bullet.spec.operation.as_ref().unwrap();
        let Some((power, radius)) = op.blast else {
            return;
        };
        if let Some(aud) = audio {
            op.sounds.play(
                aud,
                "snd_explode",
                point,
                [0.; 3],
                false,
                &mut self.sound_random,
            );
        }
        if let Some(n) = &op.effects.explosion {
            self.particles.play(n, point, [0., 1., 0.], [0.; 3]);
        }
        self.release_fragments(bullet, point);
        let Some(mgr) = alife else {
            return;
        };
        let mut deaths = Vec::new();
        for ent in mgr.entities.values_mut().filter(|e| {
            e.online
                && e.health > 0.
                && matches!(
                    e.role,
                    EntityRole::LocalHostActor
                        | EntityRole::Stalker
                        | EntityRole::Trader
                        | EntityRole::Mutant
                )
        }) {
            let mut center = ent.position;
            center[1] += 1.;
            let delta = std::array::from_fn(|i| center[i] - point[i]);
            let d = length(delta);
            if d > radius || radius <= 0. {
                continue;
            }
            let mut transmission = 1.;
            if d > f32::EPSILON
                && let Some(bvh) = bvh
            {
                let options = xray_formats::cform::RaycastOptions {
                    cull_backfaces: true,
                    only_first: false,
                    only_nearest: false,
                };
                for hit in bvh.raycast(point, normalize3(delta), d, options) {
                    let factor = lib
                        .and_then(|l| l.material_by_idx(hit.material as usize))
                        .map_or(1., |m| m.shoot_factor);
                    transmission *= 1. - factor.clamp(0., 1.);
                    if transmission <= 0.01 {
                        break;
                    }
                }
            }
            // CExplosive::TestPassEffect, using the existing torso proxy.
            let effect = radius * radius / (2. * d * d + radius * radius);
            let damage = power * effect * transmission;
            ent.health = (ent.health - damage).max(0.);
            if ent.health == 0. {
                deaths.push(ent.id);
            }
            ent.dirty_net_sync = true;
            if bullet.npc.is_none()
                && bullet.shot == self.shots_fired
                && let Some(last) = &mut self.last_shot_report
            {
                last.impacts.push(BallisticImpact {
                    point: center,
                    normal: normalize3(delta),
                    distance: d,
                    damage: damage * 100.,
                    material_id: None,
                    surface: SurfaceMaterialCategory::Dirt,
                    tri_index: usize::MAX,
                    suppress_wm: true,
                    hit_entity_id: Some(ent.id),
                });
            }
        }
        for id in deaths {
            mgr.notify_combat_death(id);
        }
    }

    pub(super) fn advance_projectiles(
        &mut self,
        dt: f32,
        now: f32,
        eye: [f32; 3],
        world: Option<&LoadedWorld>,
        mut alife: Option<&mut AlifeManager>,
        mut audio: Option<&mut AudioManager>,
    ) {
        if self.projectiles.is_empty() || dt <= 0. {
            return;
        }
        let model = world.and_then(|w| w.cform.as_ref());
        let bvh = model.map(CformModel::build_bvh);
        let lib = world.and_then(|w| w.gamemtl.as_ref());
        let mut pending = std::mem::take(&mut self.projectiles);
        pending.retain_mut(|bullet| {
            if bullet.level != alife.as_ref().and_then(|a| a.level_id) {
                return false;
            }
            let op = bullet.spec.operation.as_ref().unwrap();
            let mut time = dt;
            let mut contacts = 0;
            while time > 1e-6 {
                let step = time.min(0.033);
                let (p, _) = bullet.sample(bullet.age);
                let (end, _) = bullet.sample(bullet.age + step);
                let delta = std::array::from_fn(|i| end[i] - p[i]);
                let len = length(delta);
                let range = len.min(bullet.spec.range_meters - bullet.distance);
                if range <= 0. || !len.is_finite() {
                    return false;
                }
                let dir = normalize3(delta);
                let hit = bvh
                    .as_ref()
                    .and_then(|b| b.raycast_nearest(p, dir, range, false));
                let limit = hit.as_ref().map_or(range, |h| h.range);
                if let Some(mgr) = alife.as_deref_mut()
                    && let Some((id, d, point)) =
                        raycast_alife_entities(mgr, p, dir, limit, bullet.npc, bullet.fragment)
                {
                    if op.blast.is_some() {
                        self.detonate(
                            bullet,
                            point,
                            Some(mgr),
                            bvh.as_ref(),
                            lib,
                            audio.as_deref_mut(),
                        );
                        return false;
                    }
                    let speed = length(bullet.sample(bullet.age + step * d / len).1);
                    let damage = bullet.spec.base_damage * speed / op.speed;
                    let source = bullet.npc.or(mgr.host_actor_id).map(|id| (id, bullet.origin));
                    mgr.apply_combat_damage(id, damage * 0.01, source, now);
                    let normal = dir.map(|v| -v);
                    let surface = SurfaceMaterialCategory::Dirt;
                    let sparks = self.spawn_impact_sparks(point, normal, surface);
                    if bullet.npc.is_none()
                        && bullet.shot == self.shots_fired
                        && let Some(report) = &mut self.last_shot_report
                    {
                        report.sparks_spawned += sparks;
                        report.impacts.push(BallisticImpact {
                            point,
                            normal,
                            distance: bullet.distance + d,
                            damage,
                            material_id: None,
                            surface,
                            tri_index: usize::MAX,
                            suppress_wm: true,
                            hit_entity_id: Some(id),
                        });
                    }
                    return false;
                }
                bullet.distance += limit;
                let spent = step * limit / len;
                bullet.age += spent;
                time -= spent;
                let speed = length(bullet.sample(bullet.age).1);
                if speed < op.minimum_speed || bullet.distance >= bullet.spec.range_meters {
                    return false;
                }
                let Some(hit) = hit else {
                    continue;
                };
                let normal = compute_oriented_tri_normal(hit.verts, dir);
                if op.blast.is_some() {
                    self.detonate(
                        bullet,
                        std::array::from_fn(|i| hit.point[i] + normal[i] * 0.01),
                        alife.as_deref_mut(),
                        bvh.as_ref(),
                        lib,
                        audio.as_deref_mut(),
                    );
                    return false;
                }
                let (surface, _) = resolve_surface_category(Some(hit.material), lib);
                let material = lib.and_then(|lib| {
                    lib.material_by_idx(hit.material as usize)
                        .or_else(|| lib.material_by_id(hit.material as u32))
                });
                let cost = material.map_or_else(
                    || material_penetration_cost(hit.material, surface, lib),
                    |m| m.shoot_factor,
                );
                let mut out = dir;
                let mut scale = 1.;
                let mut penetrated = false;
                if cost > 0. {
                    let facing = dot(dir, normal);
                    let reflected = self.scatter(
                        std::array::from_fn(|i| dir[i] - 2. * normal[i] * facing),
                        10f32.to_radians(),
                    );
                    if bullet.ricochet
                        && material.is_some_and(|m| !m.has_flag(gamemtl_flags::FL_NO_RICOCHET))
                        && dot(dir, reflected) > 0.2 + 0.4 * self.unit_random()
                    {
                        bullet.ricochet = false;
                        out = reflected;
                        scale = (1. - facing.abs() * op.collision[0])
                            .clamp(0., op.collision[1].max(0.));
                    } else if bullet.ap > cost {
                        penetrated = true;
                        if op.magnetic {
                            bullet.ap -= cost * op.drag;
                        } else {
                            scale = (bullet.ap - cost) / bullet.ap;
                            out = self.scatter(dir, 2f32.to_radians());
                        }
                    } else {
                        scale = 0.;
                    }
                }
                let mut report = ShotReport::default();
                self.surface_impact(
                    &bullet.spec,
                    model.unwrap(),
                    bvh.as_ref().unwrap(),
                    lib,
                    &hit,
                    normal,
                    surface,
                    bullet.distance,
                    bullet.spec.base_damage * speed / op.speed,
                    eye,
                    now,
                    audio.as_deref_mut(),
                    &mut report,
                );
                if bullet.npc.is_none()
                    && bullet.shot == self.shots_fired
                    && let Some(last) = &mut self.last_shot_report
                {
                    last.impacts.extend(report.impacts);
                    last.wallmarks_spawned += report.wallmarks_spawned;
                    last.sparks_spawned += report.sparks_spawned;
                    last.penetrated_surfaces += usize::from(penetrated);
                }
                contacts += 1;
                if speed * scale < op.minimum_speed
                    || scale <= 0.
                    || contacts >= MAX_PENETRATION_STEPS
                {
                    return false;
                }
                bullet.origin = std::array::from_fn(|i| hit.point[i] + out[i] * 0.001);
                bullet.velocity = out.map(|s| s * speed * scale);
                bullet.age = 0.;
            }
            true
        });
        pending.append(&mut self.projectiles);
        self.projectiles = pending;
    }
}

impl HudWeaponController {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn surface_impact(
        &mut self,
        spec_snapshot: &WeaponSpec,
        model: &CformModel,
        bvh: &CformBvh<'_>,
        gamemtl: Option<&GameMaterialLibrary>,
        hit: &RaycastHit,
        tri_normal: [f32; 3],
        surface: SurfaceMaterialCategory,
        abs_dist: f32,
        damage: f32,
        eye: [f32; 3],
        elapsed_sec: f32,
        mut audio: Option<&mut AudioManager>,
        report: &mut ShotReport,
    ) {
        let bullet_material =
            spec_snapshot
                .bullet_material
                .as_deref()
                .unwrap_or(if spec_snapshot.slot == 1 {
                    r"objects\knife"
                } else {
                    r"objects\bullet"
                });
        // Trigger bullet impact 3D sound at surface point
        if let Some(aud) = audio.as_deref_mut() {
            aud.play_bullet_impact_on_surface(
                gamemtl,
                bullet_material,
                hit.material,
                surface,
                hit.point,
            );
        }

        // Spawn surface wallmark (bullet hole) via WallmarksManager unless suppressed
        let mtl_suppress_wm = gamemtl
            .and_then(|lib| {
                lib.material_by_idx(usize::from(hit.material))
                    .or_else(|| lib.material_by_id(u32::from(hit.material)))
            })
            .is_some_and(|m| m.has_flag(gamemtl_flags::FL_SUPPRESS_WALLMARKS));

        if !hit.suppress_wm && !mtl_suppress_wm {
            let wm_cfg = StaticWallmarkConfig {
                shader: "effects\\wallmark".to_string(),
                texture: surface_wallmark_texture(surface).to_string(),
                size: spec_snapshot.wallmark_size,
                ttl: 60.0,
                rotation_deg: ((self.shots_fired * 37) % 360) as f32,
                time_now: elapsed_sec,
                ignore_range_opt: true,
                camera_pos: Some(eye),
                respect_suppress_wm: true,
            };
            let wm_record =
                project_static_wallmark_on_cform(model, bvh, hit.tri_index, hit.point, &wm_cfg)
                    .or_else(|| build_quad_wallmark_fallback(hit.point, tri_normal, &wm_cfg));
            if let Some(rec) = wm_record {
                self.wallmarks.add(rec);
                self.wallmarks_spawned += 1;
                report.wallmarks_spawned += 1;
            }
        }

        if spec_snapshot.operation.is_some() {
            if let Some(lib) = gamemtl
                && let Some(src) = lib.material_by_name(bullet_material)
                && let Some(pair) = lib.find_pair(src.id, u32::from(hit.material))
            {
                let choices = pair.collide_particles();
                if let Some(name) = choices.get((self.shots_fired as usize) % choices.len().max(1))
                {
                    self.particles.play(name, hit.point, tri_normal, [0.; 3]);
                }
            }
        } else {
            report.sparks_spawned += self.spawn_impact_sparks(hit.point, tri_normal, surface);
        }

        report.impacts.push(BallisticImpact {
            point: hit.point,
            normal: tri_normal,
            distance: abs_dist,
            damage,
            material_id: Some(hit.material),
            surface,
            tri_index: hit.tri_index,
            suppress_wm: hit.suppress_wm || mtl_suppress_wm,
            hit_entity_id: None,
        });
    }
}
