use super::{LuaState, ScriptEngine, ScriptError, c_int, lock_luajit};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LevelLocation {
    pub position: [f32; 3],
    pub vertex: u32,
    pub id: u16,
    pub game: u16,
    pub factory: u8,
    pub replaced: u8,
    pub actor: u8,
}

unsafe extern "C" {
    fn xray_lua_sync_level(
        state: *mut LuaState,
        entries: *const LevelLocation,
        count: usize,
    ) -> c_int;
}

impl ScriptEngine {
    /// Publish an ordered view of the current level. Lua owns client userdata only.
    pub fn sync_level_objects(&mut self, entries: &[LevelLocation]) -> Result<(), ScriptError> {
        if !entries.windows(2).all(|p| p[0].id < p[1].id)
            || entries.last().is_some_and(|e| e.id == u16::MAX)
        {
            return Err(ScriptError {
                source: "level.objects".into(),
                message: "expected unique, ordered network IDs below 65535".into(),
            });
        }
        let _guard = lock_luajit();
        // The protected call reads the slice synchronously and copies coordinates by value.
        let status =
            unsafe { xray_lua_sync_level(self.state.as_ptr(), entries.as_ptr(), entries.len()) };
        self.finish_call("level.objects", status)
    }
}
