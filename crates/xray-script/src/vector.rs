//! Fvector methods exported by script_fvector_script.cpp. Keep f32 operation order.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vec3 {
    x: f32,
    y: f32,
    z: f32,
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_distance_to_sqr(a: Vec3, b: Vec3) -> f32 {
    let (x, y, z) = (a.x - b.x, a.y - b.y, a.z - b.z);
    x * x + y * y + z * z
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_distance_to(a: Vec3, b: Vec3) -> f32 {
    xr_vec_distance_to_sqr(a, b).sqrt()
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_distance_to_xz_sqr(a: Vec3, b: Vec3) -> f32 {
    let (x, z) = (a.x - b.x, a.z - b.z);
    x * x + z * z
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_distance_to_xz(a: Vec3, b: Vec3) -> f32 {
    xr_vec_distance_to_xz_sqr(a, b).sqrt()
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_dotproduct(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_magnitude(a: Vec3) -> f32 {
    xr_vec_dotproduct(a, a).sqrt()
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_normalize_safe(dst: Vec3, a: Vec3) -> Vec3 {
    let squared = xr_vec_dotproduct(a, a);
    if squared > f32::MIN_POSITIVE {
        let scale = (1.0 / squared).sqrt();
        Vec3 {
            x: a.x * scale,
            y: a.y * scale,
            z: a.z * scale,
        }
    } else {
        dst
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_crossproduct(mut a: Vec3, mut b: Vec3, left: bool, right: bool) -> Vec3 {
    // The original assigns sequentially even when the receiver aliases an operand.
    let x = a.y * b.z - a.z * b.y;
    if left {
        a.x = x;
    }
    if right {
        b.x = x;
    }
    let y = a.z * b.x - a.x * b.z;
    if left {
        a.y = y;
    }
    if right {
        b.y = y;
    }
    Vec3 {
        x,
        y,
        z: a.x * b.y - a.y * b.x,
    }
}

// vector.h fis_zero uses a strict threshold. Negative Z deliberately produces
// headings up to 3*pi/2 rather than atan2's signed range.
const EPS_S: f32 = 1e-7;
use std::f32::consts::{FRAC_PI_2, PI};

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_heading(a: Vec3) -> f32 {
    if a.z.abs() < EPS_S {
        if a.x.abs() < EPS_S {
            0.0
        } else if a.x > 0.0 {
            -FRAC_PI_2
        } else {
            FRAC_PI_2
        }
    } else if a.z < 0.0 {
        PI - (a.x / a.z).atan()
    } else {
        -(a.x / a.z).atan()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_pitch(a: Vec3) -> f32 {
    if a.x.abs() < EPS_S && a.z.abs() < EPS_S {
        if a.y.abs() < EPS_S {
            0.0
        } else if a.y > 0.0 {
            FRAC_PI_2
        } else {
            -FRAC_PI_2
        }
    } else {
        (a.y / (a.x * a.x + a.z * a.z).sqrt()).atan()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xr_vec_set_hp(h: f32, p: f32) -> Vec3 {
    Vec3 {
        x: -p.cos() * h.sin(),
        y: p.sin(),
        z: p.cos() * h.cos(),
    }
}
