//! CWeaponStatMgun. The two solo sections use the same single-barrel
//! skeleton. Neither declares a reload_consume callback or unlimited_ammo.
use super::*;
use crate::{alife_manager::LiveAlifeEntity, hud_weapon::WeaponSpec, ui_inventory::InventoryItem};
use xray_formats::{
    ogf::OgfModel,
    scop::{ScopAlifeEntity, ScopAlifePayload},
    spawns::{
        AlifeDynamicVisualState, AlifeObjectState, AlifeStationaryMgunState, INVALID_OBJECT_ID,
        INVALID_STORY_ID, ServerVisualState, alife_object_flags,
    },
};

pub(super) struct Mount {
    spec: WeaponSpec,
    state: AlifeStationaryMgunState,
    piv: [f32; 3],
    eye: [f32; 3],
    muzzle: [f32; 3],
    pitch: [f32; 2],
    yaw: [f32; 2],
    heat: f32,
    overheated: bool,
    heating: f32,
    cooling: f32,
    limit: f32,
    delay: f32,
}

fn point(pos: [f32; 3], pivot: [f32; 3], local: [f32; 3], yaw: f32, pitch: f32) -> [f32; 3] {
    let (s, c) = yaw.sin_cos();
    let (u, v) = pitch.sin_cos();
    let x = local[0] - pivot[0];
    let y = local[1] - pivot[1];
    let z = local[2] - pivot[2];
    let d = z * v - y * u;
    [
        pos[0] + pivot[0] + x * c + d * s,
        pos[1] + pivot[1] + y * v + z * u,
        pos[2] + pivot[2] + d * c - x * s,
    ]
}

impl Mount {
    fn build(
        inventory: &InventoryManager,
        vfs: &VirtualFileSystem,
        section: &str,
        state: AlifeStationaryMgunState,
    ) -> Result<Self, String> {
        let cfg = inventory
            .item_settings
            .as_ref()
            .ok_or("missing system.ltx")?;
        if cfg.read_str(section, "class") != Some("W_STMGUN")
            || cfg.read_bool(section, "unlimited_ammo", false)
            || cfg.read_str(section, "reload_consume").is_some()
            || !state.barrel_ammo_elapsed.is_empty()
            || state.ammo_type != 0
        {
            return Err(format!("unsupported stationary gun layout: {section}"));
        }
        let ammo = cfg
            .read_str(section, "ammo_class")
            .ok_or("missing mounted ammo")?;
        let visual = cfg.read_str(section, "visual").ok_or("missing visual")?;
        let bytes = vfs
            .read_bytes(&format!("meshes/{visual}"))
            .map_err(|e| e.to_string())?;
        let skel = OgfModel::parse(&bytes)
            .map_err(|e| e.to_string())?
            .skeleton
            .ok_or("no mounted skeleton")?;
        let include = skel
            .user_data
            .as_deref()
            .and_then(|s| s.trim().strip_prefix("#include"))
            .ok_or("no mounted definition")?
            .trim()
            .trim_matches('"');
        let def = xray_formats::vfs_bridge::load_ltx_tree_from_vfs(
            vfs,
            &format!("configs/{include}"),
            &[],
        )
        .map_err(|e| e.to_string())?;
        let pose = skel
            .compute_bind_pose_matrices()
            .ok_or("invalid mounted bind pose")?;
        let bone = |key: &str| -> Result<usize, String> {
            let name = def
                .read_str("mounted_weapon_definition", key)
                .ok_or_else(|| format!("missing {key}"))?
                .trim_end_matches('\0');
            skel.bones
                .iter()
                .position(|b| b.name == name)
                .ok_or_else(|| format!("missing bone {name}"))
        };
        let xyz = |id: usize| std::array::from_fn(|i| pose[id].model_bind[3][i]);
        let x = bone("rotate_x_bone")?;
        let y = bone("rotate_y_bone")?;
        let pitch = skel.bones[x]
            .ik
            .as_ref()
            .ok_or("missing pitch IK")?
            .ik_data
            .limits[0]
            .limit;
        let yaw = skel.bones[y]
            .ik
            .as_ref()
            .ok_or("missing yaw IK")?
            .ik_data
            .limits[1]
            .limit;
        let mut spec = crate::ui_inventory::build_weapon_spec_for_section(0, section, None);
        spec.clip_capacity = cfg.read_i32(section, "ammo_mag_size", 1).max(0) as u32;
        spec.rpm = cfg.read_f32(section, "rpm", 0.);
        spec.reserve_ammo = 0;
        spec.ammo_in_clip = state.ammo_elapsed.into();
        if spec.clip_capacity == 0
            || spec.ammo_in_clip > spec.clip_capacity
            || spec.rpm <= 0.
            || pitch[0] > pitch[1]
            || yaw[0] > yaw[1]
        {
            return Err(format!("invalid stationary gun parameters for {section}"));
        }
        spec.configure_operation(cfg, &InventoryItem::from_section(0, section), ammo);
        let heat = cfg.read_bool(section, "overheat_enabled", false);
        Ok(Self {
            spec,
            state,
            piv: xyz(x),
            muzzle: xyz(bone("fire_bone")?),
            eye: xyz(bone("camera_bone")?),
            pitch,
            yaw,
            heat: 0.,
            overheated: false,
            delay: 0.,
            heating: if heat {
                cfg.read_f32(section, "overheat_time_quant", 0.025)
            } else {
                0.
            },
            cooling: cfg.read_f32(section, "overheat_decr_quant", 0.002),
            limit: cfg.read_f32(section, "overheat_threshold", 110.),
        })
    }

    fn packet(&self) -> Result<ScopAlifePayload, String> {
        let base =
            AlifeObjectState::parse(xray_formats::spawns::SPAWN_VERSION, &self.state.to_bytes())
                .map_err(|e| e.to_string())?;
        Ok(ScopAlifePayload::DynamicObject(base))
    }

    fn cool(&mut self, dt: f32) {
        self.delay = (self.delay - dt).max(0.);
        self.heat = (self.heat - self.cooling).max(0.);
        if self.heat < 100. {
            self.overheated = false;
        }
    }

    fn update(&mut self, input: &EngineInput) -> bool {
        // IsReloadConsume() returns false in the absence of the callback.
        if input.is_action_just_pressed(Action::Reload) && self.delay == 0. {
            self.spec.ammo_in_clip = self.spec.clip_capacity;
            self.state.ammo_elapsed = self.spec.ammo_in_clip as u16;
            return false;
        }
        if self.overheated
            || !input.is_action_down(Action::PrimaryFire)
            || self.state.ammo_elapsed == 0
        {
            return false;
        }
        self.heat = (self.heat + self.heating).min(self.limit);
        self.overheated = self.heat >= self.limit;
        if self.overheated || self.delay > 0. {
            return false;
        }
        self.delay = self.spec.fire_interval_sec();
        self.spec.ammo_in_clip -= 1;
        self.state.ammo_elapsed -= 1;
        true
    }
}

impl EngineRuntime {
    /// Explicit placement by a scenario at a navigable game vertex.
    pub fn spawn_stationary_weapon(
        &mut self,
        section: &str,
        position: [f32; 3],
        yaw: f32,
    ) -> Result<u16, String> {
        let vfs = self.vfs.as_ref().ok_or("missing VFS")?;
        let manager = self.alife.as_mut().ok_or("no session")?;
        let level = manager.level_id.ok_or("missing level")?;
        let ai = self
            .world
            .as_ref()
            .and_then(|w| w.level_ai.as_ref())
            .ok_or("missing level.ai")?;
        if !position.into_iter().all(f32::is_finite) || !yaw.is_finite() {
            return Err("invalid transform".into());
        }
        let local = ai
            .find_vertex_by_position(position)
            .or_else(|| ai.nearest_vertex(position))
            .ok_or("no level vertex")?;
        let (game, _) = manager
            .game_graph()
            .and_then(|g| {
                g.resolve_game_vertex_from_level(level, local)
                    .or_else(|| g.nearest_vertex_on_level(level, position))
            })
            .ok_or("no game vertex")?;
        let cfg = self
            .inventory
            .item_settings
            .as_ref()
            .ok_or("missing system.ltx")?;
        let visual = cfg
            .read_str(section, "visual")
            .ok_or("missing visual")?
            .to_owned();
        let state = AlifeStationaryMgunState {
            base: AlifeDynamicVisualState {
                alife: AlifeObjectState {
                    game_vertex_id: game,
                    level_vertex_id: local,
                    distance: 0.,
                    direct_control: true,
                    flags: alife_object_flags::SWITCH_ONLINE
                        | alife_object_flags::SWITCH_OFFLINE
                        | alife_object_flags::CAN_SAVE
                        | alife_object_flags::INTERACTIVE
                        | alife_object_flags::VISIBLE_FOR_AI,
                    story_id: INVALID_STORY_ID,
                    spawn_story_id: INVALID_STORY_ID,
                    custom_data: String::new(),
                    subclass_payload: vec![],
                },
                visual: ServerVisualState {
                    visual_name: visual.clone(),
                    flags: 0,
                },
                trailing: vec![],
            },
            skeleton: Default::default(),
            ammo_type: 0,
            ammo_elapsed: cfg.read_i32(
                section,
                "ammo_elapsed",
                cfg.read_i32(section, "ammo_mag_size", 1),
            ) as u16,
            barrel_ammo_elapsed: vec![],
            trailing: vec![],
        };
        let mount = Mount::build(&self.inventory, vfs, section, state)?;
        let record = ScopAlifeEntity::new(
            INVALID_OBJECT_ID,
            section,
            section,
            position,
            [0., yaw, 0.],
            mount.packet()?,
        );
        let mut entity = LiveAlifeEntity::from_scop_entity(&record);
        entity.visual_name = Some(visual);
        let id = manager
            .register_constructed_server_entity(entity)
            .map_err(|e| format!("{e:?}"))?;
        self.mounts.insert(id, mount);
        Ok(id)
    }

    pub(super) fn restore_mounts(&mut self, vfs: &VirtualFileSystem) -> Result<(), String> {
        self.mounts.clear();
        self.hud_weapon.mounted = None;
        let Some(manager) = &mut self.alife else {
            return Ok(());
        };
        let Some(cfg) = &self.inventory.item_settings else {
            return Ok(());
        };
        for (&id, ent) in &mut manager.entities {
            if cfg.read_str(&ent.section, "class") != Some("W_STMGUN") {
                continue;
            }
            let record = ent.source_scop.as_ref().ok_or("missing stationary state")?;
            let state = record
                .spawn
                .decode_stationary_mgun_state()
                .map_err(|e| e.to_string())?;
            ent.visual_name = Some(state.base.visual.visual_name.clone());
            self.mounts
                .insert(id, Mount::build(&self.inventory, vfs, &ent.section, state)?);
        }
        Ok(())
    }

    pub(super) fn use_mount(&mut self) -> bool {
        if self.hud_weapon.mounted.take().is_some() {
            return true;
        }
        if !matches!(
            self.hud_weapon.state,
            WeaponState::Idle | WeaponState::Aiming
        ) {
            return false;
        }
        let Some(manager) = &self.alife else {
            return false;
        };
        let eye = self.camera.position;
        let forward = self.camera.forward();
        let target = self
            .mounts
            .iter()
            .filter_map(|(&id, m)| {
                let ent = manager.entity(id)?;
                if !ent.online
                    || manager.resolve_level_for_game_vertex(ent.game_vertex_id)?.0
                        != manager.level_id?
                {
                    return None;
                }
                let d: [f32; 3] = std::array::from_fn(|i| ent.position[i] + m.piv[i] - eye[i]);
                let len = d[0].hypot(d[1]).hypot(d[2]);
                let dot = (0..3).map(|i| d[i] * forward[i]).sum::<f32>();
                if len > 2. || dot < 0.7 * len || len < 0.01 {
                    return None;
                }
                if let Some(model) = self.world.as_ref().and_then(|w| w.cform.as_ref())
                    && xray_formats::cform::CformBvh::build(model)
                        .raycast_nearest(eye, d.map(|a| a / len), len - 0.01, false)
                        .is_some()
                {
                    return None;
                }
                Some((id, len))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        self.hud_weapon.mounted = target.map(|p| p.0);
        self.hud_weapon.mounted.is_some()
    }

    pub(super) fn step_mount(&mut self, input: &EngineInput, dt: f32) {
        for mount in self.mounts.values_mut() {
            mount.cool(dt);
        }
        let Some(id) = self.hud_weapon.mounted else {
            return;
        };
        let Some(manager) = &mut self.alife else {
            return;
        };
        let Some(ent) = manager.entities.get_mut(&id).filter(|e| e.online) else {
            self.hud_weapon.mounted = None;
            return;
        };
        let Some(m) = self.mounts.get_mut(&id) else {
            self.hud_weapon.mounted = None;
            return;
        };
        let delta = self.camera.yaw - ent.angle[1];
        self.camera.yaw = ent.angle[1] + delta.sin().atan2(delta.cos()).clamp(m.yaw[0], m.yaw[1]);
        self.camera.pitch = self.camera.pitch.clamp(m.pitch[0], m.pitch[1]);
        let transform = |p| point(ent.position, m.piv, p, self.camera.yaw, self.camera.pitch);
        self.camera.position = transform(m.eye);
        let origin = transform(m.muzzle);
        let before = m.state.ammo_elapsed;
        let fire = m.update(input);
        if before != m.state.ammo_elapsed
            && let Some(record) = &mut ent.source_scop
        {
            record.payload = m.packet().expect("previously validated stationary state");
            record.sync_state_payload();
            ent.dirty_net_sync = true;
        }
        if fire {
            self.hud_weapon.fire_mounted(
                &m.spec,
                manager.level_id,
                origin,
                self.camera.forward(),
                &mut self.audio,
            );
        }
    }
}
