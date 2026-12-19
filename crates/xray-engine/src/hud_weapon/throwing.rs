//! CMissile input, HUD marks and release. The world owns a released object.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct ThrowParameters {
    pub minimum: f32,
    pub maximum: f32,
    pub constant: f32,
    pub growth: f32,
    pub fuse: f32,
}

impl ThrowParameters {
    pub(super) fn load(cfg: &OwnedLtxDocument, section: &str) -> Self {
        let read = |key| cfg.read_f32(section, key, 0.);
        Self {
            minimum: read("force_min"),
            maximum: read("force_max"),
            constant: read("force_const"),
            growth: read("force_grow_speed"),
            fuse: read("destroy_time") * 0.001,
        }
    }
}

impl HudWeaponController {
    fn throw_mark(&self) -> Option<f32> {
        let (name, speed) = self.movement_clip("anm_throw", false)?;
        let motion = self.cached_motion(&self.active_hands_ogfs()[0], name)?;
        let def = motion
            .library
            .defs
            .iter()
            .find(|def| def.name == motion.library.clips[motion.index].name)?;
        let start = def
            .marks
            .iter()
            .flat_map(|m| m.intervals.iter())
            .map(|&(s, _)| s)
            .min_by(f32::total_cmp)?;
        Some(start / (def.quantized_speed() * speed))
    }

    pub(super) fn step_throw(
        &mut self,
        input: &EngineInput,
        dt: f32,
        eye: [f32; 3],
        velocity: [f32; 3],
        audio: Option<&mut AudioManager>,
    ) {
        let Some(op) = self.active_weapon().operation.as_ref() else {
            return;
        };
        let Some(params) = op.throw.clone() else {
            return;
        };
        let uid = op.uid;
        match self.state {
            WeaponState::Idle
                if input.is_action_just_pressed(Action::PrimaryFire)
                    || input.is_action_just_pressed(Action::SecondaryFire) =>
            {
                self.secondary_attack = input.is_action_just_pressed(Action::SecondaryFire);
                self.throw_force = if self.secondary_attack {
                    params.minimum
                } else {
                    params.constant
                };
                self.state = WeaponState::ThrowStart;
                self.state_timer_sec = self.action_duration().unwrap_or_default();
                if let Some(aud) = audio {
                    self.play_action(aud, "snd_checkout", eye, velocity);
                }
            }
            WeaponState::ThrowStart | WeaponState::ThrowReady if self.state_timer_sec <= 0. => {
                if self.secondary_attack && input.is_action_down(Action::SecondaryFire) {
                    if self.state == WeaponState::ThrowReady {
                        self.throw_force =
                            (self.throw_force + params.growth * dt).min(params.maximum);
                    }
                    self.state = WeaponState::ThrowReady;
                } else {
                    self.state = WeaponState::Throwing;
                    self.state_timer_sec = self
                        .throw_mark()
                        .or_else(|| self.action_duration())
                        .unwrap_or_default();
                    if let Some(aud) = audio {
                        self.play_action(aud, "snd_throw", eye, velocity);
                    }
                }
            }
            WeaponState::Throwing if self.state_timer_sec <= 0. => {
                self.grenade_release = Some((uid, self.throw_force));
                self.state = WeaponState::Idle;
            }
            _ => {}
        }
    }
}
