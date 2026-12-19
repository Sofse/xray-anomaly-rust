use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ReloadPhase {
    #[default]
    Magazine,
    Opening,
    Insert,
    Closing,
}

impl HudWeaponController {
    fn has_motion(&self, alias: &str) -> bool {
        self.movement_clip(alias, false).is_some()
    }

    pub(super) fn select_shot_alias(&self) -> &'static str {
        let weapon = self.active_weapon();
        if weapon.fire_mode == WeaponFireMode::Melee {
            return if self.secondary_attack {
                "anm_attack2"
            } else {
                "anm_attack"
            };
        }
        if weapon.operation.as_ref().is_some_and(|op| op.grenade_mode) {
            return "anm_shots_g";
        }
        let available = |alias| {
            self.movement_clip(alias, false).is_some_and(|(clip, _)| {
                self.cached_motion(&self.active_hands_ogfs()[0], clip)
                    .is_some()
            })
        };
        if weapon.ammo_in_clip == 1 && available("anm_shot_l") {
            if self.aim_requested && available("anm_shots_aim_l") {
                return "anm_shots_aim_l";
            }
            return "anm_shot_l";
        }
        if self.aim_requested && available("anm_shots_aim") {
            return "anm_shots_aim";
        }
        "anm_shots"
    }

    pub(super) fn action_alias(&self) -> Option<&'static str> {
        if self.state == WeaponState::Reloading
            && let Some(alias) = self.reload_alias
        {
            return Some(alias);
        }
        let w = self.active_weapon();
        let empty = w.ammo_in_clip == 0;
        let grenade = w.operation.as_ref().is_some_and(|op| op.grenade_mode);
        Some(match self.state {
            WeaponState::ThrowStart => "anm_throw_begin",
            WeaponState::ThrowReady => "anm_throw_idle",
            WeaponState::Throwing => "anm_throw",
            WeaponState::Holstering if empty && self.has_motion("anm_hide_empty") => {
                "anm_hide_empty"
            }
            WeaponState::Holstering => "anm_hide",
            WeaponState::Unholstering if empty && self.has_motion("anm_show_empty") => {
                "anm_show_empty"
            }
            WeaponState::Unholstering => "anm_show",
            WeaponState::Firing => self.shot_alias.unwrap_or_else(|| self.select_shot_alias()),
            WeaponState::Reloading => match self.reload_phase {
                ReloadPhase::Opening => "anm_open",
                ReloadPhase::Insert => "anm_add_cartridge",
                ReloadPhase::Closing => "anm_close",
                ReloadPhase::Magazine if grenade => "anm_reload_g",
                ReloadPhase::Magazine
                    if w.operation.as_ref().is_some_and(|op| op.jammed)
                        && self.has_motion("anm_reload_misfire") =>
                {
                    "anm_reload_misfire"
                }
                ReloadPhase::Magazine if empty && self.has_motion("anm_reload_empty") => {
                    "anm_reload_empty"
                }
                ReloadPhase::Magazine => "anm_reload",
            },
            _ => return None,
        })
    }

    pub(crate) fn action_duration(&self) -> Option<f32> {
        self.action_timing().map(|(duration, _)| duration)
    }

    pub(super) fn select_aim_transition(&self, entering: bool) -> Option<(&'static str, f32)> {
        let weapon = self.active_weapon();
        let launcher = weapon
            .operation
            .as_ref()
            .is_some_and(|op| op.launcher_attached);
        let grenade = weapon.operation.as_ref().is_some_and(|op| op.grenade_mode);
        let (normal, empty) = match (entering, launcher, grenade) {
            (true, true, true) => ("anm_idle_aim_start_g", "anm_idle_aim_start_g_empty"),
            (false, true, true) => ("anm_idle_aim_end_g", "anm_idle_aim_end_g_empty"),
            (true, true, false) => ("anm_idle_aim_start_w_gl", "anm_idle_aim_start_w_gl_empty"),
            (false, true, false) => ("anm_idle_aim_end_w_gl", "anm_idle_aim_end_w_gl_empty"),
            (true, false, _) => ("anm_idle_aim_start", "anm_idle_aim_start_empty"),
            (false, false, _) => ("anm_idle_aim_end", "anm_idle_aim_end_empty"),
        };
        let hands = self.active_hands_ogfs();
        let resolved = |alias| {
            let (clip, speed) = self.movement_clip(alias, false)?;
            let motion = self.cached_motion(&hands[0], clip)?;
            let clip = &motion.library.clips[motion.index];
            let rate = motion
                .library
                .defs
                .iter()
                .find(|def| def.name == clip.name)
                .map_or(1., |def| def.quantized_speed())
                * speed;
            let duration = clip.duration_seconds() / rate;
            (duration.is_finite() && duration > 0.).then_some((alias, duration))
        };
        (weapon.ammo_in_clip == 0)
            .then(|| resolved(empty))
            .flatten()
            .or_else(|| resolved(normal))
    }

    fn action_timing(&self) -> Option<(f32, Option<f32>)> {
        let (name, speed) = self.movement_clip(self.action_alias()?, false)?;
        let motion = self.cached_motion(&self.active_hands_ogfs()[0], name)?;
        let clip = &motion.library.clips[motion.index];
        let definition = motion.library.defs.iter().find(|def| def.name == clip.name);
        let rate = definition.map_or(1., |def| def.quantized_speed()) * speed;
        let duration = clip.duration_seconds() / rate;
        let mark = if self.state == WeaponState::Reloading
            && self.reload_phase == ReloadPhase::Magazine
            && self.action_alias() != Some("anm_reload_misfire")
        {
            let filter = self
                .active_weapon()
                .operation
                .as_ref()
                .and_then(|op| op.reload_mark.as_deref());
            definition
                .into_iter()
                .flat_map(|def| &def.marks)
                .filter(|mark| {
                    mark.name == "reload" && filter.is_none_or(|f| f.is_empty() || f == mark.name)
                })
                .flat_map(|mark| &mark.intervals)
                .map(|&(start, _)| start / rate)
                .filter(|&start| start >= 0. && start <= duration)
                .min_by(f32::total_cmp)
        } else {
            None
        };
        (duration.is_finite() && duration > 0.).then_some((duration, mark))
    }

    pub(super) fn transfer_reload_rounds(&mut self, insert: bool) {
        self.reload_transferred = true;
        let spec = self.active_weapon_mut();
        let needed = spec.clip_capacity.saturating_sub(spec.ammo_in_clip);
        let transfer = if spec.operation.as_ref().is_some_and(|op| op.jammed) {
            0
        } else {
            needed
                .min(spec.reserve_ammo)
                .min(if insert { 1 } else { u32::MAX })
        };
        if let Some(op) = &mut spec.operation {
            op.jammed = false;
        }
        spec.ammo_in_clip += transfer;
        spec.reserve_ammo -= transfer;
    }

    pub(super) fn begin_reload(
        &mut self,
        phase: ReloadPhase,
        audio: Option<&mut AudioManager>,
        eye: [f32; 3],
        velocity: [f32; 3],
    ) {
        self.state = WeaponState::Reloading;
        self.reload_phase = phase;
        self.reload_alias = None;
        self.reload_alias = self.action_alias();
        let (duration, mark) = self
            .action_timing()
            .unwrap_or((self.active_weapon().reload_duration_sec, None));
        self.state_timer_sec = duration;
        self.reload_transfer_at = mark.map(|time| duration - time);
        self.reload_transferred = false;
        if let Some(aud) = audio {
            let key = match phase {
                ReloadPhase::Opening => "snd_open_weapon",
                ReloadPhase::Insert => "snd_add_cartridge",
                ReloadPhase::Closing => "snd_close_weapon",
                ReloadPhase::Magazine
                    if self
                        .active_weapon()
                        .operation
                        .as_ref()
                        .is_some_and(|op| op.grenade_mode) =>
                {
                    "snd_reload_grenade"
                }
                ReloadPhase::Magazine
                    if self
                        .active_weapon()
                        .operation
                        .as_ref()
                        .is_some_and(|op| op.jammed) =>
                {
                    "snd_reload_misfire"
                }
                ReloadPhase::Magazine if self.active_weapon().ammo_in_clip == 0 => {
                    "snd_reload_empty"
                }
                ReloadPhase::Magazine => "snd_reload",
            };
            let sound = self
                .sound_config
                .as_ref()
                .and_then(|cfg| configured_sound(cfg, &self.active_weapon().section, key));
            if self.active_weapon().operation.is_some() {
                self.play_action(aud, key, eye, velocity);
            } else if let Some(sound) = sound.as_deref().or_else(|| {
                matches!(phase, ReloadPhase::Insert | ReloadPhase::Magazine)
                    .then_some(self.active_weapon().reload_sound.as_str())
            }) {
                aud.trigger_weapon_sound(sound, eye, velocity);
            }
        }
        // Each shell starts the same clip from its first keyframe.
        if phase == ReloadPhase::Insert {
            self.locomotion_players = Default::default();
        }
    }

    pub(super) fn start_reload(
        &mut self,
        audio: Option<&mut AudioManager>,
        eye: [f32; 3],
        velocity: [f32; 3],
    ) {
        let phase = if self
            .active_weapon()
            .operation
            .as_ref()
            .is_some_and(|op| op.per_shell && !op.jammed)
        {
            ReloadPhase::Opening
        } else {
            ReloadPhase::Magazine
        };
        self.begin_reload(phase, audio, eye, velocity);
    }
}
