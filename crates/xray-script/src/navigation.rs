//! Synchronous calls on the active level. Lua never owns the graph or its nodes.
use super::{SquadHost, host_from_userdata};
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[derive(Clone, Copy)]
pub enum LevelTarget {
    Vertex(u32),
    Position([f32; 3]),
}

fn with_world<T>(host: *mut c_void, f: impl FnOnce(&mut dyn SquadHost) -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(|| {
        let world = host_from_userdata(host)?.squad_host.as_ref()?;
        Some(f(&mut *world.try_borrow_mut().ok()?))
    }))
    .ok()
    .flatten()
}

#[unsafe(no_mangle)]
extern "C" fn xray_rust_vertex_id(host: *mut c_void, x: f32, y: f32, z: f32) -> u32 {
    with_world(host, |w| w.vertex_id([x, y, z]))
        .flatten()
        .unwrap_or(u32::MAX)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_vertex_position(host: *mut c_void, node: u32, out: *mut [f32; 3]) {
    // SAFETY: the bridge supplies a writable, aligned array of three floats.
    if let Some(out) = unsafe { out.as_mut() } {
        *out = with_world(host, |w| w.vertex_position(node))
            .flatten()
            .unwrap_or_default();
    }
}

#[unsafe(no_mangle)]
extern "C" fn xray_rust_accessible_position(
    host: *mut c_void,
    id: u16,
    x: f32,
    y: f32,
    z: f32,
) -> bool {
    with_world(host, |w| w.accessible(id, LevelTarget::Position([x, y, z]))).unwrap_or(false)
}

#[unsafe(no_mangle)]
extern "C" fn xray_rust_accessible_vertex(host: *mut c_void, id: u16, node: u32) -> bool {
    with_world(host, |w| w.accessible(id, LevelTarget::Vertex(node))).unwrap_or(false)
}

#[unsafe(no_mangle)]
extern "C" fn xray_rust_set_level_destination(host: *mut c_void, id: u16, node: u32) {
    with_world(host, |w| w.set_level_destination(id, node));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_accessible_nearest(
    host: *mut c_void,
    id: u16,
    x: f32,
    y: f32,
    z: f32,
    out: *mut [f32; 3],
) -> u32 {
    // SAFETY: the C++ caller supplies three writable floats on its stack.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return u32::MAX;
    };
    let Some((node, point)) = with_world(host, |w| w.accessible_nearest(id, [x, y, z])).flatten()
    else {
        return u32::MAX;
    };
    *out = point;
    node
}
