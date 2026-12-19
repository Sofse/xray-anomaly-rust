//! CWeaponShotEffector::Shot2 / Relax (default coupled horizontal recoil).
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    pub dispersion: f32,
    pub increment: f32,
    pub fraction: f32,
    pub vertical_limit: f32,
    pub horizontal_limit: f32,
    pub horizontal_step: f32,
    pub recovery: f32,
}

#[derive(Default)]
pub(super) struct Motion {
    pitch: f32,
    yaw: f32,
    recovery: f32,
    previous_axis: Option<[f32; 3]>,
    pub angular_speed: f32,
}

impl Motion {
    pub(super) fn step(&mut self, camera: &mut FirstPersonCamera, dt: f32) {
        // ActorCameras.cpp uses the chord of successive first-eye directions.
        let axis = camera.forward();
        self.angular_speed = if let Some(prev) = self.previous_axis.replace(axis)
            && dt > 0.
        {
            axis.into_iter()
                .zip(prev)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f32>()
                .sqrt()
                / dt
        } else {
            0.
        };
        if self.recovery <= 0. {
            return;
        }
        let fraction = if self.pitch.abs() > f32::EPSILON {
            (dt * self.recovery / self.pitch.abs()).min(1.)
        } else {
            1.
        };
        camera.pitch = (camera.pitch - self.pitch * fraction)
            .clamp(-crate::camera::PITCH_LIMIT, crate::camera::PITCH_LIMIT);
        camera.yaw -= self.yaw * fraction;
        self.pitch *= 1. - fraction;
        self.yaw *= 1. - fraction;
    }
}

impl HudWeaponController {
    pub(super) fn kick_camera(
        &mut self,
        spec: &WeaponSpec,
        camera: &mut FirstPersonCamera,
        shot: u32,
    ) {
        let Some(op) = &spec.operation else {
            camera.pitch = (camera.pitch + spec.recoil_pitch_kick * (1. - 0.35 * self.ads_blend))
                .clamp(-crate::camera::PITCH_LIMIT, crate::camera::PITCH_LIMIT);
            return;
        };
        if op.melee_secondary.is_some() || op.throw.is_some() {
            return;
        }
        let p = op.recoil[usize::from(self.aim_requested && self.ads_blend > 0.95)];
        let angle = p.dispersion + p.increment * (shot - 1) as f32;
        let delta = angle * (p.fraction + (2. * self.unit_random() - 1.) * (1. - p.fraction));
        if shot == 1 && self.motion.recovery == 0. {
            self.motion.pitch = 0.;
            self.motion.yaw = 0.;
        }
        let mut pitch = (self.motion.pitch + delta).clamp(-p.vertical_limit, p.vertical_limit);
        if pitch == p.vertical_limit {
            pitch *= 0.96 + 0.08 * self.unit_random();
        }
        let yaw = (self.motion.yaw
            + (pitch / p.vertical_limit) * (2. * self.unit_random() - 1.) * p.horizontal_step)
            .clamp(-p.horizontal_limit, p.horizontal_limit);
        let before = camera.pitch;
        camera.pitch = (before + pitch - self.motion.pitch)
            .clamp(-crate::camera::PITCH_LIMIT, crate::camera::PITCH_LIMIT);
        camera.yaw += yaw - self.motion.yaw;
        self.motion.pitch += camera.pitch - before;
        self.motion.yaw = yaw;
        self.motion.recovery = p.recovery;
    }
}
