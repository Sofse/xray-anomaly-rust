//! LuaJIT 2.0.4 scripting boundary for the X-Ray Rust runtime.
//!
//! The bundled C++ engine also exposes a large luabind surface and Lua extensions. This crate
//! deliberately exposes only verified host functions and does not claim Anomaly script parity.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;
use std::rc::Rc;
use std::slice;
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use xray_core::ltx_loader::OwnedLtxDocument;
use xray_formats::vfs_bridge::{load_ltx_tree_from_vfs, load_system_ltx_from_vfs};
use xray_vfs::VirtualFileSystem;

mod save_files;

include!(concat!(env!("OUT_DIR"), "/object_factory_clsids.rs"));

#[repr(C)]
struct LuaState {
    _opaque: [u8; 0],
}

unsafe extern "C" {
    fn xray_lua_ui_call(
        state: *mut LuaState,
        method: *const c_char,
        control: *const c_char,
        paused: c_int,
        event: c_int,
        x: f32,
        y: f32,
    ) -> c_int;
    fn xray_lua_collect_ui(state: *mut LuaState, host: *mut c_void) -> c_int;
    fn luaL_newstate() -> *mut LuaState;
    fn lua_close(state: *mut LuaState);
    fn lua_type(state: *mut LuaState, index: c_int) -> c_int;
    fn lua_settop(state: *mut LuaState, index: c_int);
    fn lua_tolstring(state: *mut LuaState, index: c_int, len: *mut usize) -> *const c_char;

    fn xray_lua_initialize(state: *mut LuaState, host: *mut c_void) -> c_int;
    fn xray_lua_open_extensions(state: *mut LuaState) -> c_int;
    fn xray_lua_open_luabind(state: *mut LuaState) -> c_int;
    fn xray_lua_setup_callbacks(state: *mut LuaState, host: *mut c_void) -> c_int;
    fn xray_lua_register_game_time(state: *mut LuaState) -> c_int;
    fn xray_lua_register_fs_base(state: *mut LuaState) -> c_int;
    fn xray_lua_register_ui(state: *mut LuaState) -> c_int;
    fn xray_lua_register_entities(state: *mut LuaState) -> c_int;
    fn xray_lua_register_vector(state: *mut LuaState) -> c_int;
    fn xray_lua_register_console(
        state: *mut LuaState,
        host: *mut c_void,
        proxy: *mut *mut c_void,
    ) -> c_int;
    fn xray_lua_destroy_console(proxy: *mut c_void);
    fn xray_lua_register_object_factory(
        state: *mut LuaState,
        host: *mut c_void,
        proxy: *mut *mut c_void,
    ) -> c_int;
    fn xray_lua_destroy_object_factory(proxy: *mut c_void);
    fn xray_lua_register_script_clsids(
        state: *mut LuaState,
        names: *const *const c_char,
        indices: *const c_int,
        count: usize,
    ) -> c_int;
    fn xray_lua_register_ini(
        state: *mut LuaState,
        host: *mut c_void,
        proxy: *mut *mut c_void,
    ) -> c_int;
    fn xray_lua_destroy_ini(proxy: *mut c_void);
    fn xray_lua_install_auto_loader(state: *mut LuaState, host: *mut c_void) -> c_int;
    fn xray_lua_exec_buffer(
        state: *mut LuaState,
        source: *const c_char,
        source_len: usize,
        name: *const c_char,
    ) -> c_int;
    fn xray_lua_spawn_squad(
        state: *mut LuaState,
        section: *const c_char,
        x: f32,
        y: f32,
        z: f32,
        level_vertex: u32,
        game_vertex: u16,
        id: *mut u16,
    ) -> c_int;
    fn xray_lua_call_global(state: *mut LuaState, name: *const c_char) -> c_int;
}

const VFS_SEARCHER: &[u8] = br#"
local function xray_vfs_searcher(module_name)
    local relative = string.gsub(module_name, "%.", "/")
    local paths = {
        "scripts/" .. relative .. ".script",
        "scripts/" .. relative .. ".lua",
    }
    local errors = {}
    for _, path in ipairs(paths) do
        local source = xray_vfs_read(path)
        if source ~= nil then
            local chunk, err = loadstring(source, "@" .. path)
            if not chunk then error(err, 0) end
            return chunk
        end
        errors[#errors + 1] = "\n\tno VFS file '" .. path .. "'"
    end
    return table.concat(errors)
end

table.insert(package.loaders, 2, xray_vfs_searcher)
package.path = ""
"#;

const DISABLE_UNSAFE_OS_FUNCTIONS: &[u8] = br#"
for _, name in ipairs({"execute", "rename", "remove", "exit"}) do
    os[name] = nil
end
io.popen = nil
"#;

// The bundled LuaJIT 2.0.4 build has process-global runtime state. Serialize native API entry
// across independent Rust VM instances; callbacks never reacquire this lock.
static LUAJIT_API_LOCK: Mutex<()> = Mutex::new(());

fn lock_luajit() -> std::sync::MutexGuard<'static, ()> {
    LUAJIT_API_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A Lua compile/runtime failure with the source label used for the chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptError {
    pub source: String,
    pub message: String,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Lua error in {}: {}", self.source, self.message)
    }
}

impl std::error::Error for ScriptError {}

/// Events delivered to the active X-Ray dialog. IDs follow ui/UIMessages.h.
pub enum DialogEvent<'a> {
    Update,
    Key { scan: u8, down: bool },
    Text(char),
    Mouse { x: f32, y: f32, message: u8 },
    Relative(f32, f32),
    Message(&'a CStr, i16),
}

/// Summary of the ordered bootstrap plus diagnostics for native exports still absent in Rust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnomalyBootstrapReport {
    pub globals_before_scripts: Vec<String>,
    pub trace: Vec<String>,
    pub namespace_failures: Vec<String>,
    pub executed_registrators: Vec<String>,
    pub missing_registrators: Vec<String>,
    pub factory_entries: Vec<(String, String)>,
    pub loaded_namespaces: Vec<String>,
    pub common_scripts: Vec<String>,
    pub class_registrators: Vec<String>,
    pub console_commands: Vec<String>,
    pub rejected_commands: Vec<String>,
    pub missing_object_factory_classes: Vec<String>,
    pub registered_script_classes: usize,
    /// False until the C++ builtin CLSID list is loaded into the Rust object factory.
    pub object_factory_ids_complete: bool,
}

/// Engine-owned menu service. Lua holds a weak reference to its owner.
pub struct MainMenuService {
    player_name: CString,
}

impl Default for MainMenuService {
    fn default() -> Self {
        // CMainMenu::GetPlayerName in the reference implementation returns Stalker.
        Self {
            player_name: CString::new("Stalker").unwrap(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScriptFactoryClass {
    client: String,
    server: String,
    clsid: String,
    script_clsid: String,
    creator_refs: [c_int; 2],
}

mod navigation;
pub use navigation::LevelTarget;

/// Host-side ALife operations available during a synchronous world script call.
pub trait SquadHost {
    fn vertex_id(&self, point: [f32; 3]) -> Option<u32>;
    fn vertex_position(&self, node: u32) -> Option<[f32; 3]>;
    fn accessible(&self, id: u16, target: LevelTarget) -> bool;
    fn accessible_nearest(&self, id: u16, point: [f32; 3]) -> Option<(u32, [f32; 3])>;
    fn set_level_destination(&mut self, id: u16, node: u32);

    fn create_squad(
        &mut self,
        section: &str,
        position: [f32; 3],
        level_vertex: u32,
        game_vertex: u16,
    ) -> Result<u16, String>;

    fn finish_squad(&mut self, id: u16, registered: bool);

    fn change_squad_member(
        &mut self,
        group: u16,
        member: u16,
        register: bool,
    ) -> Result<ScriptSquadLocation, String>;
}

/// Location of the authoritative CSE after a membership change.
#[repr(C)]
pub struct ScriptSquadLocation {
    pub position: [f32; 3],
    pub level_vertex: u32,
    pub game_vertex: u16,
    pub online: u8,
}

#[derive(Default)]
struct HostState {
    vfs: Option<Arc<VirtualFileSystem>>,
    relations: Option<relations::RelationRegistry>,
    elapsed_seconds: f64,
    started: Option<Instant>,
    logs: Vec<String>,
    last_vfs_read: Option<Vec<u8>>,
    last_path: Option<CString>,
    globals: Vec<String>,
    viewport: (u32, u32),
    active_time: std::time::Duration,
    last_frame: Option<Instant>,
    paused: bool,
    active: bool,
    frame: u32,
    level_present: bool,
    alife_active: bool,
    squad_host: Option<Rc<RefCell<dyn SquadHost>>>,
    music_volume: f32,
    keys: keybindings::KeyBindings,
    pending_keys: Option<keybindings::KeyBindings>,
    backup_keys: Option<keybindings::KeyBindings>,
    binding_profile: Option<std::path::PathBuf>,
    console_values: HashMap<String, CString>,
    save_directory: Option<std::path::PathBuf>,
    main_menu: Weak<MainMenuService>,
    last_main_menu_string: Option<CString>,
    command_line: String,
    loaded_namespaces: Vec<String>,
    loading: Vec<String>,
    failed: HashSet<String>,
    trace: Vec<String>,
    failures: Vec<String>,
    // Luabind borrows names until lua_close.
    factory_names: Vec<CString>,
    prepared: bool,
    preparation_started: bool,
    bootstrap_started: bool,
    pending_namespace_source: Vec<u8>,
    pending_namespace_name: CString,
    use_new_file_header: bool,
    system_ini: Option<Box<IniView>>,
    clear_models_on_unload: bool,
    console_commands: Vec<String>,
    rejected_commands: Vec<String>,
    engine_commands: Vec<EngineCommand>,
    ui_draws: Vec<UiDraw>,
    localization: Option<xray_formats::xml_ui::LocalizationTable>,
    localization_loaded: bool,
    last_translation: Option<CString>,
    missing_object_factory_classes: Vec<String>,
    script_factory_classes: Vec<ScriptFactoryClass>,
    weapon_edits: std::collections::BTreeMap<u16, item::WeaponEdit>,
}

/// A persistent LuaJIT 2.0.4 VM with VFS-backed `require` and a small set of real X-Ray globals.
pub struct ScriptEngine {
    state: NonNull<LuaState>,
    host: Box<HostState>,
    ini_proxy: Option<NonNull<c_void>>,
    console_proxy: Option<NonNull<c_void>>,
    object_factory_proxy: Option<NonNull<c_void>>,
    anomaly_extensions_open: bool,
    luabind_open: bool,
}

impl ScriptEngine {
    /// Create a LuaJIT state and open its standard libraries.
    pub fn new() -> Result<Self, ScriptError> {
        let mut engine = Self::new_vm()?;
        engine.execute(
            DISABLE_UNSAFE_OS_FUNCTIONS,
            "@xray/disable_unsafe_os_functions.lua",
        )?;
        engine.install_vfs_loader()?;
        Ok(engine)
    }

    /// Create a VM with the native Anomaly Lua extensions and the bundled Luabind class system.
    ///
    /// The order mirrors `CScriptStorage::reinit` followed by the opening portion of
    /// `CScriptEngine::init`: standard libraries, X-Ray extensions, restricted OS functions,
    /// Luabind, then the Rust VFS searcher. Engine-specific `export_classes` are still installed
    /// separately by the host and are not implied by this constructor.
    pub fn new_anomaly() -> Result<Self, ScriptError> {
        let mut engine = Self::new_vm()?;
        {
            let _api_guard = lock_luajit();
            let status = unsafe { xray_lua_open_extensions(engine.state.as_ptr()) };
            let initialization = engine.finish_call("X-Ray Lua extensions", status);
            drop(_api_guard);
            initialization?;
            engine.anomaly_extensions_open = true;
        }
        engine.execute(
            DISABLE_UNSAFE_OS_FUNCTIONS,
            "@xray/disable_unsafe_os_functions.lua",
        )?;
        {
            let _api_guard = lock_luajit();
            let status = unsafe { xray_lua_open_luabind(engine.state.as_ptr()) };
            let initialization = engine.finish_call("Luabind initialization", status);
            drop(_api_guard);
            initialization?;
            engine.luabind_open = true;
        }
        engine.install_vfs_loader()?;
        Ok(engine)
    }

    fn new_vm() -> Result<Self, ScriptError> {
        let _api_guard = lock_luajit();
        // LuaJIT's allocator owns VM memory; Lua retains only the stable HostState Box pointer.
        let state = NonNull::new(unsafe { luaL_newstate() }).ok_or_else(|| ScriptError {
            source: "LuaJIT initialization".into(),
            message: "luaL_newstate returned null".into(),
        })?;
        let mut host = Box::<HostState>::default();
        host.clear_models_on_unload = true;
        host.music_volume = 1.0;
        let mut engine = Self {
            state,
            host,
            ini_proxy: None,
            console_proxy: None,
            object_factory_proxy: None,
            anomaly_extensions_open: false,
            luabind_open: false,
        };
        engine.host.started = Some(Instant::now());
        let status = unsafe {
            xray_lua_initialize(
                engine.state.as_ptr(),
                (&mut *engine.host) as *mut _ as *mut c_void,
            )
        };
        let initialization = engine.finish_call("LuaJIT initialization", status);
        drop(_api_guard);
        initialization?;
        Ok(engine)
    }

    fn install_vfs_loader(&mut self) -> Result<(), ScriptError> {
        self.execute(VFS_SEARCHER, "@xray/vfs_searcher.lua")
    }

    pub fn set_save_directory(&mut self, directory: std::path::PathBuf) {
        self.host.save_directory = Some(directory);
    }

    pub fn set_binding_profile(&mut self, path: std::path::PathBuf) {
        self.host.binding_profile = Some(path);
        self.host.load_binding_profile();
    }

    pub fn gameplay_key_codes(&self, action: &str) -> Option<[i32; 2]> {
        self.host.binding_profile.as_ref()?;
        let id = keybindings::KeyBindings::action_id(action)?;
        Some([self.host.keys.key_for(id, 0), self.host.keys.key_for(id, 1)])
    }

    pub fn gameplay_binding_label(&self, action: &str) -> Option<String> {
        let codes = self.gameplay_key_codes(action)?;
        let Some(name) = codes
            .into_iter()
            .find_map(keybindings::KeyBindings::key_name)
        else {
            return Some(String::from("?"));
        };
        Some(name.strip_prefix('k').unwrap_or(name).to_ascii_uppercase())
    }

    /// Replace the VFS used by explicit file loading and Lua's module searcher.
    pub fn attach_vfs(&mut self, vfs: Arc<VirtualFileSystem>) {
        self.host.keys.clear();
        self.host.keys.bind("editor", "kF11", 0);
        if let Ok(defaults) = vfs.read_to_string_lossy("configs/default_controls.ltx") {
            for line in defaults.lines() {
                self.host.keys.apply_line(line);
            }
        }
        if let Ok(user) = vfs.read_to_string_lossy("user.ltx") {
            for line in user.lines() {
                if line.trim().eq_ignore_ascii_case("default_controls") {
                    self.host.keys.clear();
                    self.host.keys.bind("editor", "kF11", 0);
                    if let Ok(defaults) = vfs.read_to_string_lossy("configs/default_controls.ltx") {
                        for default in defaults.lines() {
                            self.host.keys.apply_line(default);
                        }
                    }
                } else {
                    self.host.keys.apply_line(line);
                }
            }
        }
        self.host.pending_keys = None;
        self.host.backup_keys = None;
        self.host.console_values.clear();
        for path in ["configs/default_controls.ltx", "user.ltx"] {
            if let Ok(profile) = vfs.read_to_string_lossy(path) {
                for line in profile.lines() {
                    let line = line.split(';').next().unwrap_or("").trim();
                    if !line.starts_with(['[', '#'])
                        && !line.starts_with("//")
                        && let Some((name, value)) = line.split_once(char::is_whitespace)
                        && let Ok(value) = CString::new(value.trim())
                    {
                        self.host
                            .console_values
                            .insert(name.to_ascii_lowercase(), value);
                    }
                }
            }
        }
        self.host.load_binding_profile();
        if self
            .host
            .vfs
            .as_ref()
            .is_none_or(|current| !Arc::ptr_eq(current, &vfs))
        {
            self.host.relations = relations::RelationRegistry::load(&vfs).ok();
        }
        self.host.vfs = Some(vfs);
        self.host.localization = None;
        self.host.localization_loaded = false;
    }

    /// Synchronize the level service with the engine's attached world lifecycle.
    pub fn set_level_present(&mut self, present: bool) {
        self.host.level_present = present;
    }

    pub fn set_alife_active(&mut self, active: bool) {
        self.host.alife_active = active;
    }

    pub fn set_console_option(&mut self, name: &str, value: &str) {
        if let Ok(value) = CString::new(value) {
            self.host
                .console_values
                .insert(name.to_ascii_lowercase(), value);
        }
    }

    pub fn set_music_volume(&mut self, volume: f32) {
        if volume.is_finite() && (0.0..=1.0).contains(&volume) {
            self.host.music_volume = volume;
        }
    }

    /// Attach the engine-owned menu controller without extending its lifetime.
    pub fn attach_main_menu(&mut self, menu: &Arc<MainMenuService>) {
        self.host.main_menu = Arc::downgrade(menu);
    }

    /// Set the engine command line returned by Anomaly's `command_line()` global.
    pub fn set_command_line(&mut self, command_line: impl Into<String>) {
        self.host.command_line = command_line.into();
        self.host.use_new_file_header = self.host.command_line.contains("-_g");
    }

    /// Load the real Anomaly configuration and initialize native globals needed by `_G`.
    ///
    /// This deliberately stops before the script class registrators. Calling
    /// [`Self::bootstrap_anomaly`] continues in the reference engine's exact order.
    pub fn prepare_anomaly_bootstrap(&mut self, command_line: &str) -> Result<(), ScriptError> {
        if self.host.prepared && command_line == self.host.command_line {
            return Ok(());
        }
        if self.host.preparation_started {
            return Err(ScriptError {
                source: "bootstrap".into(),
                message: "native initialization already started; use a fresh VM".into(),
            });
        }
        self.set_command_line(command_line.to_owned());
        let vfs = self.host.vfs.as_ref().ok_or_else(|| ScriptError {
            source: "Anomaly bootstrap".into(),
            message: "no game VFS is attached".into(),
        })?;
        let system_ini = load_system_ltx_from_vfs(vfs).map_err(|error| ScriptError {
            source: "$game_config$system.ltx".into(),
            message: format!("could not load system configuration: {error}"),
        })?;
        let script_config =
            load_ltx_tree_from_vfs(vfs, "configs/script.ltx", &[]).map_err(|error| {
                ScriptError {
                    source: "$game_config$script.ltx".into(),
                    message: format!("could not load script configuration: {error}"),
                }
            })?;
        if !script_config.sections.contains_key("common") {
            return Err(ScriptError {
                source: "$game_config$script.ltx".into(),
                message: "missing [common] section".into(),
            });
        }
        self.host.preparation_started = true;
        let system_path = vfs
            .update_path("$game_config$", "system.ltx")
            .unwrap_or_else(|| "$game_config$/system.ltx".to_owned());
        // system_ini should be read-only and not auto-save (match C++ behavior)
        self.host.system_ini = Some(Box::new(IniView::new(system_ini, system_path, true, false)));
        if !self.anomaly_extensions_open {
            let _api_guard = lock_luajit();
            let status = unsafe { xray_lua_open_extensions(self.state.as_ptr()) };
            let result = self.finish_call("X-Ray Lua extensions", status);
            drop(_api_guard);
            result?;
            self.anomaly_extensions_open = true;
        }
        self.execute(
            DISABLE_UNSAFE_OS_FUNCTIONS,
            "@xray/disable_unsafe_os_functions.lua",
        )?;
        if !self.luabind_open {
            let _api_guard = lock_luajit();
            let status = unsafe { xray_lua_open_luabind(self.state.as_ptr()) };
            let result = self.finish_call("Luabind initialization", status);
            drop(_api_guard);
            result?;
            self.luabind_open = true;
        }
        {
            let _api_guard = lock_luajit();
            let status = unsafe {
                xray_lua_setup_callbacks(
                    self.state.as_ptr(),
                    (&mut *self.host) as *mut _ as *mut c_void,
                )
            };
            let result = self.finish_call("CScriptEngine::setup_callbacks", status);
            drop(_api_guard);
            result?;
        }

        // `editor()` is exported by `CScriptEngine::script_register`, before the game registrators.
        self.execute(
            b"function editor() return false end",
            "@xray/editor_export.lua",
        )?;

        // Mirror the relevant order in `export_classes`: vector precedes the INI and console
        // registrators; command_line and `game.CTime` are part of the later CLevel export.
        {
            let _api_guard = lock_luajit();
            let status = unsafe { xray_lua_register_vector(self.state.as_ptr()) };
            let result = self.finish_call("vector binding", status);
            drop(_api_guard);
            result?;
        }
        let mut proxy = std::ptr::null_mut();
        {
            let _api_guard = lock_luajit();
            let status = unsafe {
                xray_lua_register_ini(
                    self.state.as_ptr(),
                    self.host.system_ini.as_deref_mut().unwrap() as *mut IniView as *mut c_void,
                    &mut proxy,
                )
            };
            let result = self.finish_call("CScriptIniFile bindings", status);
            drop(_api_guard);
            result?;
        }
        self.ini_proxy = NonNull::new(proxy);
        if self.ini_proxy.is_none() {
            return Err(ScriptError {
                source: "CScriptIniFile bindings".into(),
                message: "native ini proxy registration returned null".into(),
            });
        }

        let mut console_proxy = std::ptr::null_mut();
        {
            let _api_guard = lock_luajit();
            let status = unsafe {
                xray_lua_register_console(
                    self.state.as_ptr(),
                    (&mut *self.host) as *mut _ as *mut c_void,
                    &mut console_proxy,
                )
            };
            let result = self.finish_call("CConsole bindings", status);
            drop(_api_guard);
            result?;
        }
        self.console_proxy = NonNull::new(console_proxy);
        if self.console_proxy.is_none() {
            return Err(ScriptError {
                source: "CConsole bindings".into(),
                message: "native console proxy registration returned null".into(),
            });
        }
        {
            let _guard = lock_luajit();
            let status = unsafe { xray_lua_register_fs_base(self.state.as_ptr()) };
            self.finish_call("fs_registrator and DLL_Pure", status)?;
        }
        self.execute(br#"
            -- Generated job LTX uses the same in-memory Rust document and
            -- Lua-owned ini_file userdata as inline CSE spawn data.
            local inline_ini = ini_file
            function create_ini_file(text)
                assert(type(text) == "string", "expected LTX text")
                assert(not text:find(string.char(0), 1, true), "embedded NUL in LTX text")
                return inline_ini({custom_data=text})
            end
            local read = system_ini().r_line
            function ini_file:r_line(section,index,key,value)
                local ok,k,v=read(self,section,index,key,value)
                assert(ok,"invalid INI line "..index.." in ["..section.."]")
                return ok,k,v
            end
            local write, expand = system_ini().w_string, getFS().update_path
            function ini_file:w_string(section,key,value,_comment)
                -- C++ CInifile::w_string accepts an optional comment; stock Anomaly relies on this
                -- (e.g. ui_mm_faction_select.script:1754 passes string.gsub's match count as arg 4).
                assert(write(self,section,key,value), "INI write rejected (readonly, duplicate or system)")
            end
            function FS:exist(alias,suffix)
                local path=suffix and (alias.."/"..suffix) or alias
                if xray_vfs_read(path) then return path end
            end
            function FS:update_path(alias,suffix)
                local path=expand(self,alias,suffix)
                assert(path,"unsupported FS alias "..alias)
                return path
            end
        "#,"@xray/ini.lua")?;
        let command = lua_string(&self.host.command_line);
        let host_globals = format!("function command_line() return {command} end\n");
        self.execute(host_globals.as_bytes(), "@xray/command_line_export.lua")?;

        // `game.CTime` is registered by the reference `CLevel::script_register`; `_G.script`
        // installs its `__persist` serializer at top level, before class registrators run.
        {
            let _api_guard = lock_luajit();
            let status = unsafe { xray_lua_register_game_time(self.state.as_ptr()) };
            let result = self.finish_call("game.CTime binding", status);
            drop(_api_guard);
            result?;
        }
        {
            let _guard = lock_luajit();
            let status = unsafe { xray_lua_register_ui(self.state.as_ptr()) };
            self.finish_call("CUIDialogWndEx::script_register", status)?;
        }
        {
            let _guard = lock_luajit();
            let status = unsafe { xray_lua_register_entities(self.state.as_ptr()) };
            self.finish_call("entity and actor script exports", status)?;
        }
        let mut key_exports = String::from("key_bindings={} DIK_keys={} xray_key_names={}\n");
        for &(name, code) in key_catalog::KEYS.iter().rev() {
            key_exports.push_str(&format!("xray_key_names[{code}]={}\n", lua_string(name)));
        }
        for &(_, name, id, _) in key_catalog::ACTIONS {
            key_exports.push_str(&format!("key_bindings[{}]={id}\n", lua_string(name)));
        }
        for &(name, id) in key_catalog::DIK_EXPORTS {
            key_exports.push_str(&format!("DIK_keys[{}]={id}\n", lua_string(name)));
        }
        self.execute(key_exports.as_bytes(), "@xray/key_bindings.lua")?;
        // The vendored matcher counts out parameters. Preserve both the no-argument
        // form and the stock form with seven placeholder numbers.
        self.execute(
            br#"local get=game.CTime().get
            function game.CTime:get(...)
                if select('#',...)==0 then return get(self,0,0,0,0,0,0,0) end
                return get(self,...)
            end"#,
            "@xray/time.lua",
        )?;
        self.execute(include_bytes!("ui.lua"), "@xray/ui.lua")?;
        self.execute(include_bytes!("alife_squads.lua"), "@xray/alife_squads.lua")?;
        let mut object_factory_proxy = std::ptr::null_mut();
        {
            let _api_guard = lock_luajit();
            let status = unsafe {
                xray_lua_register_object_factory(
                    self.state.as_ptr(),
                    (&mut *self.host) as *mut _ as *mut c_void,
                    &mut object_factory_proxy,
                )
            };
            let result = self.finish_call("CObjectFactory bindings", status);
            drop(_api_guard);
            result?;
        }
        self.object_factory_proxy = NonNull::new(object_factory_proxy);
        if self.object_factory_proxy.is_none() {
            return Err(ScriptError {
                source: "CObjectFactory bindings".into(),
                message: "native object-factory proxy registration returned null".into(),
            });
        }

        {
            let _api_guard = lock_luajit();
            let status = unsafe {
                xray_lua_install_auto_loader(
                    self.state.as_ptr(),
                    (&mut *self.host) as *mut _ as *mut c_void,
                )
            };
            let result = self.finish_call("X-Ray script auto-loader", status);
            drop(_api_guard);
            result?;
        }
        self.host.globals.sort_unstable();
        self.host.prepared = true;
        Ok(())
    }

    /// Execute the `_G`, configured registrator, and common-script steps in C++ order.
    /// Missing native classes are recorded as C++-style registration diagnostics; a report with
    /// those diagnostics is not evidence of full gameplay compatibility.
    pub fn bootstrap_anomaly(
        &mut self,
        command_line: &str,
    ) -> Result<AnomalyBootstrapReport, ScriptError> {
        self.prepare_anomaly_bootstrap(command_line)?;
        if std::mem::replace(&mut self.host.bootstrap_started, true) {
            return Err(ScriptError {
                source: "bootstrap".into(),
                message: "bootstrap already started; use a fresh VM".into(),
            });
        }
        let mut executed_registrators = Vec::new();
        let mut missing_registrators = Vec::new();
        self.load_anomaly_namespace("_G")?;

        let config = self.read_script_config()?;
        let class_registrators = config
            .read_str("common", "class_registrators")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .collect::<Vec<_>>();
        for &registrator in &class_registrators {
            self.host
                .trace
                .push(format!("registrator requested {registrator}"));
            let call = format!(
                "local target = _G; for key in string.gmatch({}, '[^%.]+') do if type(target) == 'table' then target = target[key] else target = nil end end; if type(target) ~= 'function' then error('missing registrator', 0) end; target(get_object_factory())",
                lua_string(registrator)
            );
            match self.execute(call.as_bytes(), &format!("@{registrator}")) {
                Ok(()) => {
                    executed_registrators.push(registrator.to_owned());
                    self.host
                        .trace
                        .push(format!("registrator returned {registrator}"));
                }
                Err(e) if e.message == "missing registrator" => {
                    missing_registrators.push(registrator.to_owned());
                    self.host
                        .trace
                        .push(format!("registrator missing {registrator}"));
                }
                Err(e) => return Err(e),
            }
        }
        // A missing client class stops the paired registration before its server
        // creator is resolved. Register the server side via the stock registrar.
        if self.has_factory_class("ON_OFF_S") {
            for (id, creator, label) in [
                ("SMRT_C_S", "se_smart_cover.se_smart_cover", "smartcover_s"),
                (
                    "SMRTTRRN",
                    "smart_terrain.se_smart_terrain",
                    "smart_terrain",
                ),
                ("AI_STL_S", "se_stalker.se_stalker", "script_stalker"),
            ] {
                if !self.has_factory_class(id) {
                    self.execute(
                        format!("class_registrator.s_register(get_object_factory(),'{creator}','{id}','{label}')").as_bytes(),
                        "@xray/registration.lua",
                    )?;
                }
            }
        }
        let factory_entries = self.register_script_object_factory()?;
        self.host
            .trace
            .push(format!("published {} factory IDs", factory_entries.len()));

        let common_scripts = config
            .read_str("common", "script")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .collect::<Vec<_>>();
        for script in &common_scripts {
            self.host.trace.push(format!("common {script}"));
            self.load_anomaly_namespace(script)?;
            let initializer = format!("{script}_initialize");
            let call = format!(
                "local f = _G[{}]; if type(f) == 'function' then f() end",
                lua_string(&initializer)
            );
            self.execute(call.as_bytes(), &format!("@{initializer}"))?;
        }
        Ok(AnomalyBootstrapReport {
            globals_before_scripts: self.host.globals.clone(),
            trace: self.host.trace.clone(),
            namespace_failures: self.host.failures.clone(),
            executed_registrators,
            missing_registrators,
            factory_entries,
            loaded_namespaces: self.host.loaded_namespaces.clone(),
            common_scripts: common_scripts
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            class_registrators: class_registrators
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            console_commands: self.host.console_commands.clone(),
            rejected_commands: self.host.rejected_commands.clone(),
            missing_object_factory_classes: self.host.missing_object_factory_classes.clone(),
            registered_script_classes: self.host.script_factory_classes.len(),
            object_factory_ids_complete: true,
        })
    }

    fn register_script_object_factory(&mut self) -> Result<Vec<(String, String)>, ScriptError> {
        let mut entries = BUILTIN_SCRIPT_CLSIDS
            .iter()
            .map(|(clsid, name)| (clsid.to_string(), (*name).to_owned()))
            .collect::<Vec<_>>();
        for class in &self.host.script_factory_classes {
            entries.push((class_id_key(&class.clsid)?, class.script_clsid.clone()));
        }
        entries.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
        let mut ids = HashSet::new();
        let mut labels = HashSet::new();
        for (id, label) in &entries {
            if !ids.insert(id) || !labels.insert(label) {
                return Err(ScriptError {
                    source: "CObjectFactory::register_script".into(),
                    message: format!(
                        "duplicate native class id or script name: '{}' / '{}'",
                        id.trim_end(),
                        label
                    ),
                });
            }
        }
        let names = entries
            .iter()
            .map(|(_, name)| {
                CString::new(name.as_str()).map_err(|_| ScriptError {
                    source: "CObjectFactory::register_script".into(),
                    message: "script class name contains a NUL byte".into(),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.host.factory_names = names;
        let pointers = self
            .host
            .factory_names
            .iter()
            .map(|name| name.as_ptr())
            .collect::<Vec<_>>();
        let indices = (0..entries.len())
            .map(|index| index as c_int)
            .collect::<Vec<_>>();
        let _api_guard = lock_luajit();
        let status = unsafe {
            xray_lua_register_script_clsids(
                self.state.as_ptr(),
                pointers.as_ptr(),
                indices.as_ptr(),
                pointers.len(),
            )
        };
        self.finish_call("CObjectFactory::register_script", status)?;
        drop(_api_guard);
        let mut check = String::from("local factory=get_object_factory(); ");
        for (index, (id, name)) in entries.iter().enumerate() {
            let name = lua_string(name);
            check.push_str(&format!("assert(clsid_table[{name}]=={index} and clsid[{name}]=={index} and factory:script_clsid({})=={index}, {name}); ",lua_string(id)));
        }
        self.execute(check.as_bytes(), "@xray/verify_factory.lua")?;
        Ok(entries)
    }

    fn read_script_config(&self) -> Result<OwnedLtxDocument, ScriptError> {
        let vfs = self.host.vfs.as_ref().ok_or_else(|| ScriptError {
            source: "$game_config$script.ltx".into(),
            message: "no game VFS is attached".into(),
        })?;
        load_ltx_tree_from_vfs(vfs, "configs/script.ltx", &[]).map_err(|error| ScriptError {
            source: "$game_config$script.ltx".into(),
            message: format!("could not load script configuration: {error}"),
        })
    }

    /// Create and retain a real client object through the registered ObjectFactory creator.
    ///
    /// Mirrors `CObjectItemScript::client_object`: calls the creator with no arguments,
    /// invokes `_construct()`, and stores the returned object in `xray.engine.client_objects[key]`.
    pub fn create_client_object(&mut self, clsid: &str, key: u16) -> Result<i32, ScriptError> {
        let id = class_id_key(clsid)?;
        // II_FOOD is a native pair in object_factory_register.cpp, distinct from S_FOOD.
        let creator = if id == "II_FOOD " {
            "CFoodItem".to_owned()
        } else if id.trim_end() == "II_BOLT" {
            "CBolt".to_owned()
        } else if id.trim_end() == "G_F1" {
            "CF1".to_owned()
        } else if matches!(id.trim_end(), "AMMO" | "A_VOG25" | "A_OG7B" | "A_M209") {
            "CWeaponAmmo".to_owned()
        } else {
            let class = self
                .host
                .script_factory_classes
                .iter()
                .find(|class| class.clsid.trim_end() == id.trim_end() && class.creator_refs[0] >= 0)
                .ok_or_else(|| ScriptError {
                    source: clsid.into(),
                    message: "client creator not registered".into(),
                })?;
            format!(
                "registry['xray.factory.creators'][{}]",
                class.creator_refs[0]
            )
        };
        let script_clsid = object_factory_script_clsid(&self.host, clsid);
        let source = format!(
            r#"
            local registry = debug.getregistry()
            local clients = registry['xray.engine.client_objects']
            if not clients then clients = {{}}; registry['xray.engine.client_objects'] = clients end
            assert(clients[{key}] == nil, 'client object slot already occupied: {key}')
            local creator = {creator}
            local raw = assert(creator(), 'client creator returned nil')
            local constructed = assert(raw:_construct(), 'client _construct failed')
            clients[{key}] = constructed
            "#,
        );
        self.execute(source.as_bytes(), "@xray/create_client_object.lua")?;
        Ok(script_clsid)
    }

    /// Release a retained client object from the VM registry so GC can reclaim it.
    pub fn destroy_client_object(&mut self, key: u16) -> Result<bool, ScriptError> {
        let source = format!(
            r#"
            local registry = debug.getregistry()
            local clients = registry['xray.engine.client_objects']
            if not clients or clients[{key}] == nil then return end
            clients[{key}]:_retire_client()
            clients[{key}] = nil
            registry['xray.engine.last_destroyed'] = true
            "#
        );
        self.execute(
            b"debug.getregistry()['xray.engine.last_destroyed'] = false",
            "@xray/clear_flag.lua",
        )?;
        self.execute(source.as_bytes(), "@xray/destroy_client_object.lua")?;
        self.read_flag_registry("xray.engine.last_destroyed")
    }

    /// Create and retain a real server object through the registered ObjectFactory creator.
    ///
    /// Mirrors `CObjectItemScript::server_object(section)`: calls the creator with `section`,
    /// invokes `init()`, and retains the returned object in `xray.engine.server_objects[key]`.
    pub fn create_server_object(
        &mut self,
        clsid: &str,
        section: &str,
        key: u16,
    ) -> Result<i32, ScriptError> {
        let id = class_id_key(clsid)?;
        // II_FOOD is a native pair in object_factory_register.cpp, distinct from S_FOOD.
        let creator = if id == "II_FOOD " {
            "cse_alife_item".to_owned()
        } else if id.trim_end() == "II_BOLT" {
            "cse_alife_item_bolt".to_owned()
        } else if id.trim_end() == "G_F1" {
            "cse_alife_item_grenade".to_owned()
        } else if matches!(id.trim_end(), "AMMO" | "A_VOG25" | "A_OG7B" | "A_M209") {
            "cse_alife_item_ammo".to_owned()
        } else {
            let class = self
                .host
                .script_factory_classes
                .iter()
                .find(|class| class.clsid.trim_end() == id.trim_end())
                .ok_or_else(|| ScriptError {
                    source: clsid.into(),
                    message: "server creator not registered".into(),
                })?;
            format!(
                "registry['xray.factory.creators'][{}]",
                class.creator_refs[1]
            )
        };
        let script_clsid = object_factory_script_clsid(&self.host, clsid);
        let section_lit = lua_string(section);
        let source = format!(
            r#"
            local registry = debug.getregistry()
            local servers = registry['xray.engine.server_objects']
            if not servers then servers = {{}}; registry['xray.engine.server_objects'] = servers end
            assert(servers[{key}] == nil, 'server object slot already occupied: {key}')
            local creator = {creator}
            local raw = assert(creator({section_lit}), 'server creator returned nil')
            local initialized = assert(raw:init(), 'server init failed')
            initialized:_set_state(65535, 65535, {script_clsid}, {section_lit}, 0, 0, 0, 0, 0, 0)
            servers[{key}] = initialized
            "#,
        );
        self.execute(source.as_bytes(), "@xray/create_server_object.lua")?;
        Ok(script_clsid)
    }

    /// Update the identity and transform stored on a retained Lua server object.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_server_object(
        &mut self,
        key: u16,
        id: u16,
        parent_id: u16,
        script_clsid: i32,
        name: &str,
        position: [f32; 3],
        angle: [f32; 3],
    ) -> Result<(), ScriptError> {
        let name_lit = lua_string(name);
        let source = format!(
            r#"
            local servers = debug.getregistry()['xray.engine.server_objects']
            local obj = assert(servers and servers[{key}], 'server object not registered: {key}')
            obj:_set_state({id}, {parent_id}, {script_clsid}, {name_lit}, {}, {}, {}, {}, {}, {})
            "#,
            position[0], position[1], position[2], angle[0], angle[1], angle[2]
        );
        self.execute(source.as_bytes(), "@xray/sync_server_object.lua")
    }

    /// Publish the member IDs from the authoritative ALife group state to Lua.
    pub fn sync_server_squad(
        &mut self,
        key: u16,
        state: &xray_formats::spawns::AlifeOnlineOfflineGroupState,
    ) -> Result<(), ScriptError> {
        use std::fmt::Write as _;

        let mut source = format!(
            r#"local servers = debug.getregistry()['xray.engine.server_objects']
               local group = assert(servers and servers[{key}], 'server squad not registered: {key}')
               group:_replace_members({{"#
        );
        for member in &state.member_ids {
            write!(source, "{member},").expect("writing to a String");
        }
        source.push_str("})");
        self.execute(source.as_bytes(), "@xray/sync_server_squad.lua")
    }

    /// Run the stock registration and spawn hooks on a retained squad.
    pub fn register_server_squad(&mut self, key: u16) -> Result<(), ScriptError> {
        let source = format!(
            r#"local objects = debug.getregistry()['xray.engine.server_objects']
               local group = assert(objects and objects[{key}], 'server squad not registered')
               group:on_before_register()
               local ok, err = pcall(function() group:on_register(); group:on_spawn() end)
               if not ok then
                   pcall(function() group:on_unregister() end)
                   error(err, 0)
               end"#
        );
        self.execute(source.as_bytes(), "@xray/register_server_squad.lua")
    }

    pub fn unregister_server_squad(&mut self, key: u16) -> Result<(), ScriptError> {
        let source = format!(
            r#"local objects = debug.getregistry()['xray.engine.server_objects']
               local group = assert(objects and objects[{key}], 'server squad not registered')
               group:on_unregister()"#
        );
        self.execute(source.as_bytes(), "@xray/unregister_server_squad.lua")
    }

    pub fn sync_server_location(
        &mut self,
        key: u16,
        online: bool,
        level_vertex_id: u32,
        game_vertex_id: u16,
        story_id: u32,
    ) -> Result<(), ScriptError> {
        let source = format!(
            r#"local objects = debug.getregistry()['xray.engine.server_objects']
               local object = assert(objects and objects[{key}], 'server object not registered')
               object:_set_location({online}, {level_vertex_id}, {game_vertex_id}, {story_id})"#
        );
        self.execute(source.as_bytes(), "@xray/sync_server_location.lua")
    }

    /// Re-key a retained server object after its final server ID is assigned (e.g. sentinel -> 0).
    pub fn rekey_server_object(&mut self, old_key: u16, new_key: u16) -> Result<(), ScriptError> {
        if old_key == new_key {
            return Ok(());
        }
        let source = format!(
            r#"
            local servers = debug.getregistry()['xray.engine.server_objects']
            local obj = assert(servers and servers[{old_key}], 'server object not found: {old_key}')
            assert(servers[{new_key}] == nil, 'server object target slot occupied: {new_key}')
            servers[{new_key}] = obj
            servers[{old_key}] = nil
            "#
        );
        self.execute(source.as_bytes(), "@xray/rekey_server_object.lua")
    }

    /// Release a retained server object from the VM registry so GC can reclaim it.
    pub fn destroy_server_object(&mut self, key: u16) -> Result<bool, ScriptError> {
        let source = format!(
            r#"
            local registry = debug.getregistry()
            local servers = registry['xray.engine.server_objects']
            if not servers or servers[{key}] == nil then return end
            local planning = registry['xray.alife.planning']
            if planning then planning.unregister_member({key}) end
            servers[{key}] = nil
            registry['xray.engine.last_destroyed'] = true
            "#
        );
        self.execute(
            b"debug.getregistry()['xray.engine.last_destroyed'] = false",
            "@xray/clear_flag.lua",
        )?;
        self.execute(source.as_bytes(), "@xray/destroy_server_object.lua")?;
        self.read_flag_registry("xray.engine.last_destroyed")
    }

    /// Look up the sorted ObjectFactory script CLSID index for a registered class ID.
    pub fn script_clsid_index(&self, clsid: &str) -> Option<i32> {
        let index = object_factory_script_clsid(&self.host, clsid);
        (index >= 0).then_some(index)
    }

    /// Check whether a script class creator pair is currently registered for `clsid`.
    pub fn has_factory_class(&self, clsid: &str) -> bool {
        let Ok(id) = class_id_key(clsid) else {
            return false;
        };
        self.host
            .script_factory_classes
            .iter()
            .any(|class| class.clsid.trim_end() == id.trim_end())
    }

    /// Check whether a retained client object exists at `key`.
    pub fn has_client_object(&mut self, key: u16) -> Result<bool, ScriptError> {
        let source = format!(
            r#"
            local registry = debug.getregistry()
            local clients = registry['xray.engine.client_objects']
            registry['xray.engine.last_query'] = (clients ~= nil and clients[{key}] ~= nil)
            "#
        );
        self.execute(source.as_bytes(), "@xray/has_client_object.lua")?;
        self.read_flag_registry("xray.engine.last_query")
    }

    /// Check whether a retained server object exists at `key`.
    pub fn has_server_object(&mut self, key: u16) -> Result<bool, ScriptError> {
        let source = format!(
            r#"
            local registry = debug.getregistry()
            local servers = registry['xray.engine.server_objects']
            registry['xray.engine.last_query'] = (servers ~= nil and servers[{key}] ~= nil)
            "#
        );
        self.execute(source.as_bytes(), "@xray/has_server_object.lua")?;
        self.read_flag_registry("xray.engine.last_query")
    }

    fn read_flag_registry(&mut self, name: &str) -> Result<bool, ScriptError> {
        let key = lua_string(name);
        let source = format!("if debug.getregistry()[{key}] then error('__TRUE__', 0) end");
        match self.execute(source.as_bytes(), "@xray/read_flag.lua") {
            Ok(()) => Ok(false),
            Err(error) if error.message.ends_with("__TRUE__") => Ok(true),
            Err(error) => Err(error),
        }
    }

    /// Exercise a registered client creator and its _construct hook. The instance
    /// stays VM-owned and is collectible afterwards. This does not spawn a world object.
    pub fn probe_client_constructor(&mut self, clsid: &str) -> Result<(), ScriptError> {
        let id = class_id_key(clsid)?;
        let class = self
            .host
            .script_factory_classes
            .iter()
            .find(|class| class.clsid.trim_end() == id.trim_end() && class.creator_refs[0] >= 0)
            .ok_or_else(|| ScriptError {
                source: clsid.into(),
                message: "client creator not registered".into(),
            })?;
        let source = format!(
            "local creator=debug.getregistry()['xray.factory.creators'][{}]; local object=creator(); assert(object:_construct()~=nil, 'client _construct failed')",
            class.creator_refs[0]
        );
        self.execute(source.as_bytes(), "@xray/client_constructor.lua")
    }

    /// Create and retain the registered MAIN_MNU dialog until deactivation.
    pub fn activate_main_menu_dialog(&mut self) -> Result<(), ScriptError> {
        let id = class_id_key("MAIN_MNU")?;
        let class = self
            .host
            .script_factory_classes
            .iter()
            .find(|class| class.clsid.trim_end() == id.trim_end())
            .ok_or_else(|| ScriptError {
                source: "MAIN_MNU".into(),
                message: "client creator not registered".into(),
            })?;
        let source = format!(
            r#"
            local registry=debug.getregistry()
            assert(not registry['xray.engine.main_menu'], 'main menu dialog already active')
            local creator=registry['xray.factory.creators'][{}]
            local object=creator()
            local dialog=assert(object:_construct(), 'client _construct failed')
            dialog:AllowWorkInPause(true)
            dialog:ShowDialog(true)
            assert(dialog:IsShown(), 'main menu dialog did not open')
            registry['xray.engine.main_menu']=dialog
        "#,
            class.creator_refs[0]
        );
        self.execute(source.as_bytes(), "@xray/activate_main_menu.lua")
    }

    /// Remove the engine-owned dialog from the holder before releasing its Lua reference.
    pub fn deactivate_main_menu_dialog(&mut self) -> Result<(), ScriptError> {
        self.execute(
            br#"
            local registry=debug.getregistry()
            local dialog=registry['xray.engine.main_menu']
            if dialog then
                registry['xray.ui.close_owned'](dialog)
                registry['xray.engine.main_menu']=nil
            end
        "#,
            "@xray/deactivate_main_menu.lua",
        )
    }

    /// Load one X-Ray script into its own namespace, using the C++ file-header convention.
    pub fn load_anomaly_namespace(&mut self, namespace: &str) -> Result<(), ScriptError> {
        if self
            .host
            .loaded_namespaces
            .iter()
            .any(|name| name == namespace)
        {
            self.host.trace.push(format!("cached {namespace}"));
            return Ok(());
        }
        if !valid_namespace(namespace) || self.host.failed.contains(namespace) {
            return Err(ScriptError {
                source: namespace.into(),
                message: "invalid or previously failed namespace".into(),
            });
        }
        let source = self.resolve_namespace_source(namespace)?;
        let wrapped = wrap_namespace_source(namespace, &source, self.host.use_new_file_header);
        self.host.begin_namespace(namespace);
        let result = self.execute(&wrapped, &format!("@$game_scripts${namespace}.script"));
        self.host
            .end_namespace(namespace, result.as_ref().err().map(|e| e.message.as_str()));
        if result.is_err() && namespace != "_G" {
            let cleanup = format!(
                "rawset(_G,{},nil)",
                lua_string(namespace.split('.').next().unwrap())
            );
            self.execute(cleanup.as_bytes(), "@xray/cleanup.lua")?;
        }
        result
    }

    pub fn bootstrap_trace(&self) -> &[String] {
        &self.host.trace
    }

    fn resolve_namespace_source(&mut self, namespace: &str) -> Result<Vec<u8>, ScriptError> {
        let vfs = self.host.vfs.as_ref().ok_or_else(|| ScriptError {
            source: namespace.to_owned(),
            message: "no game VFS is attached".into(),
        })?;
        vfs.read_bytes(&format!("$game_scripts${namespace}.script"))
            .map_err(|error| ScriptError {
                source: format!("$game_scripts${namespace}.script"),
                message: format!("VFS read failed: {error}"),
            })
    }

    /// Standalone probes specify their own viewport. EngineRuntime passes the
    /// actual client dimensions at bootstrap and after polling window events.
    pub fn set_viewport(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.host.viewport = (width, height);
        }
    }

    pub fn advance_device(&mut self, active: bool, paused: bool) {
        let now = Instant::now();
        if let Some(last) = self.host.last_frame.replace(now)
            && self.host.active
        {
            self.host.active_time += now.duration_since(last);
        }
        self.host.active = active;
        self.host.paused = paused;
        self.host.frame = self.host.frame.wrapping_add(1);
    }

    /// Snapshot visible script widgets in draw order for the engine renderer.
    pub fn collect_ui_draws(&mut self) -> Result<Vec<UiDraw>, ScriptError> {
        if !self.dialogs_ready() {
            return Ok(Vec::new());
        }
        let _guard = lock_luajit();
        self.host.ui_draws.clear();
        let status = unsafe {
            xray_lua_collect_ui(
                self.state.as_ptr(),
                (&mut *self.host as *mut HostState).cast(),
            )
        };
        self.finish_call("script UI draw", status)?;
        Ok(std::mem::take(&mut self.host.ui_draws))
    }

    pub fn dialogs_ready(&self) -> bool {
        self.host.prepared
    }

    pub fn dispatch_dialog(
        &mut self,
        paused: bool,
        event: DialogEvent<'_>,
    ) -> Result<(), ScriptError> {
        if !self.dialogs_ready() {
            return Err(ScriptError {
                source: "UI".into(),
                message: "dialog classes not initialized".into(),
            });
        }
        let mut control = std::ptr::null();
        let text;
        let (method, id, x, y) = match event {
            DialogEvent::Update => (c"Update", -1, 0., 0.),
            DialogEvent::Key { scan, down } => {
                (c"OnKeyboard", if down { 10 } else { 11 }, scan as f32, 0.)
            }
            DialogEvent::Text(value) => {
                let mut bytes = [0; 4];
                text = CString::new(value.encode_utf8(&mut bytes).as_bytes()).map_err(|_| {
                    ScriptError {
                        source: "UI".into(),
                        message: "NUL is not a text input character".into(),
                    }
                })?;
                control = text.as_ptr();
                (c"OnText", -1, 0., 0.)
            }
            DialogEvent::Mouse {
                x,
                y,
                message: message @ 0..=9,
            } => (c"OnMouse", message as i32, x, y),
            DialogEvent::Mouse { .. } => {
                return Err(ScriptError {
                    source: "UI".into(),
                    message: "invalid mouse message".into(),
                });
            }
            DialogEvent::Relative(dx, dy) => (c"OnMouseMoveRelative", -2, dx, dy),
            DialogEvent::Message(name, message) => {
                control = name.as_ptr();
                (c"SendMessage", message as i32, 0., 0.)
            }
        };
        let _guard = lock_luajit();
        let status = unsafe {
            xray_lua_ui_call(
                self.state.as_ptr(),
                method.as_ptr(),
                control,
                paused as c_int,
                id,
                x,
                y,
            )
        };
        self.finish_call(method.to_str().unwrap(), status)
    }

    /// Set game elapsed time. `time_global()` exposes this value in wrapping milliseconds.
    pub fn set_game_time(&mut self, elapsed_seconds: f64) {
        self.host.elapsed_seconds = if elapsed_seconds.is_finite() {
            elapsed_seconds.max(0.0)
        } else {
            0.0
        };
    }

    pub fn take_engine_commands(&mut self) -> Vec<EngineCommand> {
        std::mem::take(&mut self.host.engine_commands)
    }

    /// State of Anomaly's `r__clear_models_on_unload` renderer console flag.
    pub fn clear_models_on_unload(&self) -> bool {
        self.host.clear_models_on_unload
    }

    /// Supply the world registry for one synchronous Lua operation.
    pub fn with_squad_host<T>(
        &mut self,
        host: Rc<RefCell<dyn SquadHost>>,
        operation: impl FnOnce(&mut Self) -> T,
    ) -> std::thread::Result<T> {
        assert!(self.host.squad_host.is_none());
        self.host.squad_host = Some(host);
        let result = catch_unwind(AssertUnwindSafe(|| operation(self)));
        self.host.squad_host = None;
        result
    }

    /// Create a world squad through the same factory and lifecycle as Lua's alife():create.
    pub fn spawn_world_squad(
        &mut self,
        section: &str,
        position: [f32; 3],
        level_vertex: u32,
        game_vertex: u16,
    ) -> Result<u16, ScriptError> {
        const SOURCE: &str = "CALifeSimulator::create";
        let section = CString::new(section).map_err(|_| ScriptError {
            source: SOURCE.into(),
            message: "section contains a NUL byte".into(),
        })?;
        let _guard = lock_luajit();
        let [x, y, z] = position;
        let mut id = u16::MAX;
        let status = unsafe {
            xray_lua_spawn_squad(
                self.state.as_ptr(),
                section.as_ptr(),
                x,
                y,
                z,
                level_vertex,
                game_vertex,
                &mut id,
            )
        };
        self.finish_call(SOURCE, status)?;
        Ok(id)
    }

    /// Execute source bytes in the persistent global Lua environment.
    ///
    /// Source is kept as bytes so legacy Windows-1251 script comments are not corrupted.
    pub fn execute(&mut self, source: &[u8], source_name: &str) -> Result<(), ScriptError> {
        let _api_guard = lock_luajit();
        self.execute_locked(source, source_name)
    }

    fn execute_locked(&mut self, source: &[u8], source_name: &str) -> Result<(), ScriptError> {
        let name = CString::new(source_name).map_err(|_| ScriptError {
            source: source_name.to_string(),
            message: "source name contains a NUL byte".into(),
        })?;
        let status = unsafe {
            xray_lua_exec_buffer(
                self.state.as_ptr(),
                source.as_ptr().cast(),
                source.len(),
                name.as_ptr(),
            )
        };
        self.finish_call(source_name, status)
    }

    /// Read and execute a script through the mounted Anomaly VFS.
    pub fn execute_vfs_file(&mut self, virtual_path: &str) -> Result<(), ScriptError> {
        let vfs = self.host.vfs.as_ref().ok_or_else(|| ScriptError {
            source: virtual_path.to_string(),
            message: "no VFS is attached to the script engine".into(),
        })?;
        let bytes = vfs.read_bytes(virtual_path).map_err(|error| ScriptError {
            source: virtual_path.to_string(),
            message: format!("VFS read failed: {error}"),
        })?;
        self.execute(&bytes, &format!("@{virtual_path}"))
    }

    /// Call a zero-argument global function in the persistent Lua environment.
    pub fn call_global(&mut self, name: &str) -> Result<(), ScriptError> {
        let _api_guard = lock_luajit();
        let c_name = CString::new(name).map_err(|_| ScriptError {
            source: format!("global {name}()"),
            message: "function name contains a NUL byte".into(),
        })?;
        let source = format!("global {name}()");
        let status = unsafe { xray_lua_call_global(self.state.as_ptr(), c_name.as_ptr()) };
        self.finish_call(&source, status)
    }

    /// Drain messages sent through the C++-compatible `log(string)` global.
    pub fn take_logs(&mut self) -> Vec<String> {
        std::mem::take(&mut self.host.logs)
    }

    fn finish_call(&mut self, source: &str, status: c_int) -> Result<(), ScriptError> {
        if status == 0 {
            unsafe { lua_settop(self.state.as_ptr(), 0) };
            return Ok(());
        }

        let mut len = 0;
        let message = unsafe {
            if lua_type(self.state.as_ptr(), -1) != 4 {
                "Lua returned a non-string error object".to_string()
            } else {
                let ptr = lua_tolstring(self.state.as_ptr(), -1, &mut len);
                String::from_utf8_lossy(slice::from_raw_parts(ptr.cast::<u8>(), len)).into_owned()
            }
        };
        unsafe { lua_settop(self.state.as_ptr(), 0) };
        Err(ScriptError {
            source: source.to_string(),
            message,
        })
    }
}

impl Drop for ScriptEngine {
    fn drop(&mut self) {
        let _api_guard = lock_luajit();
        unsafe { lua_close(self.state.as_ptr()) };
        if let Some(proxy) = self.ini_proxy.take() {
            unsafe { xray_lua_destroy_ini(proxy.as_ptr()) };
        }
        if let Some(proxy) = self.console_proxy.take() {
            unsafe { xray_lua_destroy_console(proxy.as_ptr()) };
        }
        if let Some(proxy) = self.object_factory_proxy.take() {
            unsafe { xray_lua_destroy_object_factory(proxy.as_ptr()) };
        }
    }
}

fn host_from_userdata<'a>(userdata: *mut c_void) -> Option<&'a mut HostState> {
    if userdata.is_null() {
        None
    } else {
        Some(unsafe { &mut *userdata.cast::<HostState>() })
    }
}

unsafe fn c_string<'a>(value: *const c_char) -> Option<&'a str> {
    if value.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(value) }.to_str().ok()
}

fn lua_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for byte in value.bytes() {
        match byte {
            b'\\' => output.push_str("\\\\"),
            b'"' => output.push_str("\\\""),
            b'\n' => output.push_str("\\n"),
            b'\r' => output.push_str("\\r"),
            b'\t' => output.push_str("\\t"),
            0..=31 | 127..=255 => output.push_str(&format!("\\{byte:03}")),
            _ => output.push(char::from(byte)),
        }
    }
    output.push('"');
    output
}

fn class_id_key(value: &str) -> Result<String, ScriptError> {
    if !value.is_ascii() || value.as_bytes().len() > 8 {
        return Err(ScriptError {
            source: "CObjectFactory::register_script".into(),
            message: format!("TEXT2CLSID requires an ASCII class id of at most 8 bytes: {value:?}"),
        });
    }
    Ok(format!("{value: <8}"))
}

fn object_factory_script_clsid(host: &HostState, value: &str) -> c_int {
    let Ok(value) = class_id_key(value) else {
        return -1;
    };
    let mut entries = BUILTIN_SCRIPT_CLSIDS
        .iter()
        .map(|(clsid, name)| (clsid.to_string(), (*name).to_owned()))
        .collect::<Vec<_>>();
    for class in &host.script_factory_classes {
        let Ok(clsid) = class_id_key(&class.clsid) else {
            continue;
        };
        entries.push((clsid, class.script_clsid.clone()));
    }
    entries.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
    entries
        .iter()
        .position(|(clsid, _)| clsid == &value)
        .map(|index| index as c_int)
        .unwrap_or(-1)
}

fn valid_namespace(name: &str) -> bool {
    name.split('.').all(|segment| {
        !segment.is_empty()
            && !segment.as_bytes()[0].is_ascii_digit()
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

impl HostState {
    fn begin_namespace(&mut self, name: &str) {
        self.loading.push(name.to_owned());
        self.trace
            .push(format!("loading {}", self.loading.join(" -> ")));
    }
    fn end_namespace(&mut self, name: &str, error: Option<&str>) {
        if let Some(reason) = error {
            self.failed.insert(name.into());
            let diagnostic = format!("{}: {reason}", self.loading.join(" -> "));
            self.failures.push(diagnostic.clone());
            self.logs.push(diagnostic.clone());
            self.trace.push(format!("failed {diagnostic}"));
        } else {
            self.loaded_namespaces.push(name.into());
            self.trace.push(format!("completed {name}"));
        }
        self.loading.pop();
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_namespace_finished(
    userdata: *mut c_void,
    module: *const c_char,
    status: c_int,
    error: *const c_char,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(host) = host_from_userdata(userdata) else {
            return;
        };
        let Some(name) = (unsafe { c_string(module) }) else {
            return;
        };
        let reason = (status != 0).then(|| {
            format!(
                "{}: {}",
                if status == 3 { "syntax" } else { "runtime" },
                unsafe { c_string(error) }.unwrap_or("non-string Lua error")
            )
        });
        host.end_namespace(name, reason.as_deref());
    }));
}

fn wrap_namespace_source(namespace: &str, source: &[u8], new_header: bool) -> Vec<u8> {
    if namespace == "_G" {
        return source.to_vec();
    }
    let parts = namespace.split('.').collect::<Vec<_>>();
    let mut prefix = String::new();
    prefix.push_str("local function script_name() return ");
    prefix.push_str(&lua_string(namespace));
    prefix.push_str(" end\nlocal this = {}\n");

    if new_header {
        prefix.push_str("this._G = _G\n");
    }
    for (index, part) in parts.iter().enumerate() {
        if index != 0 {
            prefix.push('{');
        }
        prefix.push_str(part);
        prefix.push('=');
    }
    prefix.push_str("this");
    for _ in 1..parts.len() {
        prefix.push('}');
    }
    prefix.push('\n');

    if !new_header {
        prefix.push_str("setmetatable(this, {__index = _G})\n");
    }
    prefix.push_str("setfenv(1, this)\n");
    let mut wrapped = prefix.replace('\n', " ").into_bytes();
    wrapped.extend_from_slice(source);
    wrapped
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_log(userdata: *mut c_void, message: *const c_char, len: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if message.is_null() {
            return;
        }
        if let Some(host) = host_from_userdata(userdata) {
            let bytes = unsafe { slice::from_raw_parts(message.cast::<u8>(), len) };
            let message = String::from_utf8_lossy(bytes).into_owned();
            eprintln!("[lua] {message}");
            host.logs.push(message);
        }
    }));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_export(
    userdata: *mut c_void,
    name: *const c_char,
    kind: *const c_char,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let (Some(host), Some(name), Some(kind)) = (
            host_from_userdata(userdata),
            unsafe { c_string(name) },
            unsafe { c_string(kind) },
        ) {
            host.globals.push(format!("{name}:{kind}"));
        }
    }));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_dik_to_bind(userdata: *mut c_void, code: c_int) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        host_from_userdata(userdata)
            .map_or(key_catalog::NOT_BOUND, |host| host.keys.action_for(code))
    }))
    .unwrap_or(key_catalog::NOT_BOUND)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_bind_to_dik(
    userdata: *mut c_void,
    action: c_int,
    slot: c_int,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        host_from_userdata(userdata).map_or(0, |host| host.keys.key_for(action, slot))
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_console_get_string(
    userdata: *mut c_void,
    name: *const c_char,
) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let host = host_from_userdata(userdata)?;
        let name = unsafe { c_string(name) }?.to_ascii_lowercase();
        Some(host.console_values.get(&name)?.as_ptr())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_console_get_float(
    userdata: *mut c_void,
    name: *const c_char,
    out: *mut f32,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let host = host_from_userdata(userdata)?;
        let name = unsafe { c_string(name) }?;
        if name != "snd_volume_music" || out.is_null() {
            return None;
        }
        unsafe {
            *out = host.music_volume;
        }
        Some(1)
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_main_menu_available(userdata: *mut c_void) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        host_from_userdata(userdata).is_some_and(|host| host.main_menu.upgrade().is_some()) as c_int
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_main_menu_player_name(userdata: *mut c_void) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let host = host_from_userdata(userdata)?;
        let menu = host.main_menu.upgrade()?;
        host.last_main_menu_string = Some(menu.player_name.clone());
        Some(host.last_main_menu_string.as_ref()?.as_ptr())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_level_present(userdata: *mut c_void) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        host_from_userdata(userdata).is_some_and(|host| host.level_present) as c_int
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_alife_active(userdata: *mut c_void) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        host_from_userdata(userdata).is_some_and(|host| host.alife_active) as c_int
    }))
    .unwrap_or(0)
}

#[repr(C)]
struct ScriptSquadRegistration {
    id: u16,
    creator: c_int,
    script_clsid: c_int,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_create_script_squad(
    userdata: *mut c_void,
    section: *const c_char,
    x: f32,
    y: f32,
    z: f32,
    level_vertex: u32,
    game_vertex: u16,
    output: *mut ScriptSquadRegistration,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(host) = host_from_userdata(userdata) else {
            return 0;
        };
        let Some(section) = (unsafe { c_string(section) }) else {
            return 0;
        };
        let (Some(world), Some(output)) = (&host.squad_host, unsafe { output.as_mut() }) else {
            return 0;
        };
        let Some(factory) = host
            .script_factory_classes
            .iter()
            .find(|class| class.clsid == "ON_OFF_S")
        else {
            return 0;
        };
        let script_clsid = object_factory_script_clsid(host, "ON_OFF_S");
        match world
            .borrow_mut()
            .create_squad(section, [x, y, z], level_vertex, game_vertex)
        {
            Ok(id) => {
                *output = ScriptSquadRegistration {
                    id,
                    creator: factory.creator_refs[1],
                    script_clsid,
                };
                1
            }
            Err(error) => {
                host.logs
                    .push(format!("alife():create({section}): {error}"));
                0
            }
        }
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_finish_script_squad(
    userdata: *mut c_void,
    id: u16,
    registered: c_int,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(world) = host_from_userdata(userdata).and_then(|host| host.squad_host.as_ref())
        {
            world.borrow_mut().finish_squad(id, registered != 0);
        }
    }));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_change_script_squad_member(
    userdata: *mut c_void,
    group: u16,
    member: u16,
    register: c_int,
    output: *mut ScriptSquadLocation,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(host) = host_from_userdata(userdata) else {
            return 0;
        };
        let (Some(world), Some(output)) = (&host.squad_host, unsafe { output.as_mut() }) else {
            return 0;
        };
        match world
            .borrow_mut()
            .change_squad_member(group, member, register != 0)
        {
            Ok(location) => {
                *output = location;
                1
            }
            Err(error) => {
                host.logs
                    .push(format!("squad {group}, member {member}: {error}"));
                0
            }
        }
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_device_set_paused(userdata: *mut c_void, paused: c_int) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(host) = host_from_userdata(userdata) {
            host.paused = paused != 0;
        }
    }));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_device_value(userdata: *mut c_void, field: c_int) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(host) = host_from_userdata(userdata) else {
            return 0;
        };
        match field {
            0 => host.viewport.0,
            1 => host.viewport.1,
            2 => host.frame,
            3 => host.paused as u32,
            4 => host.active_time.as_millis() as u32,
            _ => 0,
        }
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_time_global(userdata: *mut c_void) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        host_from_userdata(userdata)
            .map(|host| (host.elapsed_seconds * 1000.0).floor() as u64 as u32)
            .unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_time_global_async(userdata: *mut c_void) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        host_from_userdata(userdata)
            .and_then(|host| host.started)
            .map(|started| started.elapsed().as_millis() as u32)
            .unwrap_or(0)
    }))
    .unwrap_or(0)
}

mod level_objects;
pub use level_objects::LevelLocation;
mod console;
pub mod item;
pub mod relations;
mod vector;
pub use console::EngineCommand;

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_console_execute(
    userdata: *mut c_void,
    command: *const c_char,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(host) = host_from_userdata(userdata) else {
            return 0;
        };
        let Some(command) = (unsafe { c_string(command) }) else {
            return 0;
        };
        host.console(command.trim(), 0) as c_int
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_luabind_log(
    userdata: *mut c_void,
    message: *const c_char,
    message_len: usize,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if message.is_null() {
            return;
        }
        let Some(host) = host_from_userdata(userdata) else {
            return;
        };
        let bytes = unsafe { slice::from_raw_parts(message.cast::<u8>(), message_len) };
        host.logs
            .push(format!("Luabind: {}", String::from_utf8_lossy(bytes)));
    }));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_object_factory_missing(
    userdata: *mut c_void,
    client: *const c_char,
    server: *const c_char,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(host) = host_from_userdata(userdata) else {
            return;
        };
        for class_name in [unsafe { c_string(client) }, unsafe { c_string(server) }]
            .into_iter()
            .flatten()
            .filter(|name| !name.is_empty())
        {
            let diagnostic = format!("Cannot register class {class_name}");
            if !host.missing_object_factory_classes.contains(&diagnostic) {
                host.trace.push(diagnostic.clone());
                host.missing_object_factory_classes.push(diagnostic.clone());
                host.logs.push(diagnostic);
            }
        }
    }));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_object_factory_add(
    userdata: *mut c_void,
    client: *const c_char,
    server: *const c_char,
    clsid: *const c_char,
    script_clsid: *const c_char,
    client_ref: c_int,
    server_ref: c_int,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(host) = host_from_userdata(userdata) else {
            return 1;
        };
        let names = [
            unsafe { c_string(client) },
            unsafe { c_string(server) },
            unsafe { c_string(clsid) },
            unsafe { c_string(script_clsid) },
        ];
        let [Some(client), Some(server), Some(clsid), Some(script_clsid)] = names else {
            host.logs
                .push("object_factory.register received an invalid string".into());
            return 1;
        };
        let Ok(id) = class_id_key(clsid) else {
            return 1;
        };
        if BUILTIN_SCRIPT_CLSIDS.iter().any(|(key, _)| *key == id)
            || host
                .script_factory_classes
                .iter()
                .any(|class| class_id_key(&class.clsid).ok().as_deref() == Some(id.as_str()))
        {
            return 2;
        }
        if BUILTIN_SCRIPT_CLSIDS
            .iter()
            .any(|(_, name)| *name == script_clsid)
            || host
                .script_factory_classes
                .iter()
                .any(|class| class.script_clsid == script_clsid)
        {
            return 3;
        }
        host.script_factory_classes.push(ScriptFactoryClass {
            client: client.to_owned(),
            server: server.to_owned(),
            clsid: clsid.to_owned(),
            script_clsid: script_clsid.to_owned(),
            creator_refs: [client_ref, server_ref],
        });
        0
    }))
    .unwrap_or(1)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_object_factory_script_clsid(
    userdata: *mut c_void,
    clsid: *const c_char,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(host) = host_from_userdata(userdata) else {
            return -1;
        };
        let Some(clsid) = (unsafe { c_string(clsid) }) else {
            return -1;
        };
        object_factory_script_clsid(host, clsid)
    }))
    .unwrap_or(-1)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_vfs_read(
    userdata: *mut c_void,
    path: *const c_char,
    path_len: usize,
    data: *mut *const c_char,
    data_len: *mut usize,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if path.is_null() || data.is_null() || data_len.is_null() {
            return 0;
        }
        let Some(host) = host_from_userdata(userdata) else {
            return 0;
        };
        let Some(vfs) = host.vfs.as_ref() else {
            return 0;
        };
        let raw_path = unsafe { slice::from_raw_parts(path.cast::<u8>(), path_len) };
        let Ok(raw_path) = std::str::from_utf8(raw_path) else {
            return 0;
        };
        let Ok(contents) = vfs.read_bytes(raw_path) else {
            return 0;
        };
        host.last_vfs_read = Some(contents);
        let Some(contents) = host.last_vfs_read.as_ref() else {
            return 0;
        };
        unsafe {
            *data = contents.as_ptr().cast();
            *data_len = contents.len();
        }
        1
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_load_script(
    userdata: *mut c_void,
    module: *const c_char,
    module_len: usize,
    source: *mut *const c_char,
    source_len: *mut usize,
    source_name: *mut *const c_char,
    source_name_len: *mut usize,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if module.is_null()
            || source.is_null()
            || source_len.is_null()
            || source_name.is_null()
            || source_name_len.is_null()
        {
            return -1;
        }
        let Some(host) = host_from_userdata(userdata) else {
            return -1;
        };
        let module_bytes = unsafe { slice::from_raw_parts(module.cast::<u8>(), module_len) };
        let Ok(module_name) = std::str::from_utf8(module_bytes) else {
            return -1;
        };
        if !valid_namespace(module_name) || host.failed.contains(module_name) {
            return 0;
        }
        if host
            .loaded_namespaces
            .iter()
            .chain(&host.loading)
            .any(|s| s == module_name)
        {
            return 2;
        }
        let Some(vfs) = host.vfs.as_ref() else {
            return -1;
        };
        let virtual_path = format!("$game_scripts${module_name}.script");
        let Ok(raw_source) = vfs.read_bytes(&virtual_path) else {
            return 0;
        };

        host.pending_namespace_source =
            wrap_namespace_source(module_name, &raw_source, host.use_new_file_header);
        host.pending_namespace_name = CString::new(format!("@{virtual_path}"))
            .expect("a VFS script path cannot contain a NUL byte");
        host.begin_namespace(module_name);

        unsafe {
            *source = host.pending_namespace_source.as_ptr().cast();
            *source_len = host.pending_namespace_source.len();
            *source_name = host.pending_namespace_name.as_ptr();
            *source_name_len = host.pending_namespace_name.as_bytes().len();
        }
        1
    }))
    .unwrap_or(-1)
}

mod ini;
mod key_catalog;
mod planning;
pub use planning::{AnimpointAction, PostLook, WeaponPosture};
mod keybindings;
mod ui_draw;
mod xml;
use ini::IniView;
pub use ui_draw::UiDraw;

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, MutexGuard};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    static LUA_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn serial_lua_test() -> MutexGuard<'static, ()> {
        LUA_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    struct TempRoot(std::path::PathBuf);

    impl TempRoot {
        fn new() -> Self {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("xray-script-{}-{id}", std::process::id()));
            fs::create_dir_all(path.join("gamedata/scripts")).unwrap();
            Self(path)
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn test_vfs(root: &TempRoot) -> Arc<VirtualFileSystem> {
        let mut vfs = VirtualFileSystem::new();
        vfs.mount_loose_dir(root.0.join("gamedata"));
        Arc::new(vfs)
    }

    #[test]
    fn xray_key_bindings_follow_vfs_configuration_and_rebinding() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("system.ltx"), b"[system]\nx=1\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        fs::write(config.join("default_controls.ltx"), b"bind up kUP\nbind down kDOWN\nbind quit kESCAPE\nbind quick_save kF5\nbind quick_load kF9\n").unwrap();
        fs::write(
            root.0.join("gamedata/user.ltx"),
            b"bind_sec quick_save kF6\nbind quick_load kF8\n",
        )
        .unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                br#"
            assert(dik_to_bind(DIK_keys.DIK_UP) == key_bindings.kUP)
            assert(dik_to_bind(DIK_keys.DIK_DOWN) == key_bindings.kDOWN)
            assert(dik_to_bind(DIK_keys.DIK_ESCAPE) == key_bindings.kQUIT)
            assert(dik_to_bind(DIK_keys.DIK_F5) == key_bindings.kQUICK_SAVE)
            assert(dik_to_bind(DIK_keys.DIK_F6) == key_bindings.kQUICK_SAVE)
            assert(dik_to_bind(DIK_keys.DIK_F8) == key_bindings.kQUICK_LOAD)
            assert(dik_to_bind(DIK_keys.DIK_F9) == 97)
            assert(dik_to_bind(28) == 97) -- Return is not bound in this fixture.
            assert(dik_to_bind(99999) == 97)
            assert(bind_to_dik(key_bindings.kQUICK_SAVE, 0) == DIK_keys.DIK_F5)
            assert(bind_to_dik(key_bindings.kQUICK_SAVE, 1) == DIK_keys.DIK_F6)
            get_console():execute('bind quick_load kF5')
            assert(dik_to_bind(DIK_keys.DIK_F5) == key_bindings.kQUICK_LOAD)
            assert(bind_to_dik(key_bindings.kQUICK_SAVE, 0) == 0)
            assert(bind_to_dik(key_bindings.kQUICK_SAVE, -1) == DIK_keys.DIK_F6)
        "#,
                "@key_bindings_test",
            )
            .unwrap();
    }

    #[test]
    fn menu_proxy_tracks_engine_owner_and_returns_original_player_name() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let configs = root.0.join("gamedata/configs");
        fs::create_dir_all(&configs).unwrap();
        fs::write(configs.join("system.ltx"), b"[system]\nx=1\n").unwrap();
        fs::write(configs.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(b"assert(main_menu.get_main_menu() == nil)", "@no_menu")
            .unwrap();
        let owner = Arc::new(MainMenuService::default());
        engine.attach_main_menu(&owner);
        engine
            .execute(
                br#"
            held_menu = main_menu.get_main_menu()
            assert(held_menu ~= nil and rawequal(held_menu, main_menu.get_main_menu()))
            assert(held_menu:GetPlayerName() == "Stalker")
        "#,
                "@owned_menu",
            )
            .unwrap();
        drop(owner);
        engine
            .execute(
                br#"
            assert(main_menu.get_main_menu() == nil)
            assert(not pcall(function() return held_menu:GetPlayerName() end))
        "#,
                "@released_menu",
            )
            .unwrap();
    }

    #[test]
    fn music_console_volume_round_trips_and_rejects_invalid_values() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let configs = root.0.join("gamedata/configs");
        fs::create_dir_all(&configs).unwrap();
        fs::write(configs.join("system.ltx"), b"[system]\nx=1\n").unwrap();
        fs::write(configs.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                br#"
            local c = get_console()
            assert(c:get_float("snd_volume_music") == 1)
            c:execute("snd_volume_music 0.25")
            assert(c:get_float("snd_volume_music") == 0.25)
            assert(not pcall(function() c:execute("snd_volume_music 1.5") end))
            assert(c:get_float("snd_volume_music") == 0.25)
            assert(not pcall(function() c:get_float("unsupported") end))
        "#,
                "@music_volume",
            )
            .unwrap();
        assert_eq!(
            engine.take_engine_commands(),
            vec![EngineCommand::MusicVolume(0.25)]
        );
    }

    #[test]
    fn level_present_tracks_host_lifecycle() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let configs = root.0.join("gamedata/configs");
        fs::create_dir_all(&configs).unwrap();
        fs::write(configs.join("system.ltx"), b"[system]\nx=1\n").unwrap();
        fs::write(configs.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                b"assert(not level.present()); saved_present=level.present",
                "@initial_level",
            )
            .unwrap();
        engine.set_level_present(true);
        engine
            .execute(
                b"assert(level.present() and saved_present())",
                "@attached_level",
            )
            .unwrap();
        engine.set_level_present(false);
        engine
            .execute(
                b"assert(not level.present() and not saved_present())",
                "@detached_level",
            )
            .unwrap();
    }

    #[test]
    fn create_ini_file_reads_generated_job_sections_in_memory() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let configs = root.0.join("gamedata/configs");
        fs::create_dir_all(&configs).unwrap();
        fs::write(configs.join("system.ltx"), b"[system]\nx=1\n").unwrap();
        fs::write(configs.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                br#"
            local lines = {
                "[defaults]", "priority = 12",
                "[logic@guard]:defaults", "active = walker@guard",
                "[walker@guard]", "meet = {=is_wounded} nil, meet@guard",
            }
            local ini = create_ini_file(table.concat(lines, "\n"))
            lines = nil
            collectgarbage("collect")
            assert(ini:section_exist("logic@guard"))
            assert(ini:r_s32("logic@guard", "priority") == 12)
            assert(ini:line_count("logic@guard") == 2)
            local ok, key, value = ini:r_line("logic@guard", 0, "", "")
            assert(ok and key == "active" and value == "walker@guard")
            assert(ini:r_string(value, "meet") == "{=is_wounded} nil, meet@guard")
            assert(not create_ini_file(""):section_exist("logic@guard"))
            assert(not pcall(create_ini_file, {}))
            assert(not pcall(create_ini_file, "[bad]" .. string.char(0)))
        "#,
                "@generated_job_ini.lua",
            )
            .unwrap();
        assert_eq!(fs::read_dir(configs).unwrap().count(), 2);
    }

    #[test]
    fn ini_save_as_writes_resolved_sections_to_mounted_paths() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let gamedata = root.0.join("gamedata");
        let configs = gamedata.join("configs");
        let appdata = root.0.join("appdata");
        fs::create_dir_all(&configs).unwrap();
        fs::create_dir_all(appdata.join("configs")).unwrap();
        fs::create_dir(configs.join("blocked.ltx")).unwrap();
        fs::write(configs.join("system.ltx"), b"[system]\nvalue = 1\n").unwrap();
        fs::write(configs.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        let original = b"; discarded by CInifile\n[parent]\nlabel = \"a;b,c\" ; outside\nnumbers = 1,2\n[child]:parent\nkey = old\n";
        fs::write(configs.join("input.ltx"), original).unwrap();
        let profile_override = appdata.join("configs/input.ltx");
        fs::write(&profile_override, original).unwrap();
        let mut vfs = VirtualFileSystem::mount_game_root(&root.0).unwrap();
        vfs.mount_app_data_dir(&appdata);
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(Arc::new(vfs));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                br#"
            local fs = getFS()
            local configs = fs:update_path("$game_config$", "")
            local ini = ini_file("input.ltx")
            assert(ini:save_as(configs .. "readonly-copy.ltx"))
            ini:set_readonly(false)
            ini:set_override_names(true)
            ini:save_at_end(false)
            ini:w_string("child", "key", "changed", "")
            assert(ini:save_as(configs .. "new/output.ltx"))
            local saved = ini_file("new/output.ltx")
            assert(saved:r_string("child","label") == '"a;b,c"')
            assert(saved:r_string("child","numbers") == "1, 2")
            assert(saved:r_string("child","key") == "changed")
            ini:w_string("child", "key", "second", "")
            assert(ini:save_as(""))
            assert(ini_file("new/output.ltx"):r_string("child","key") == "second")
            assert(ini:save_as(fs:update_path("$app_data_root$", "other/copy.ltx")))
            assert(not ini:save_as(configs .. "../escape.ltx"))
            assert(not ini:save_as(configs .. "blocked.ltx"))
            assert(not pcall(function() ini:save_as(nil) end))
            assert(not pcall(function() ini:save_as() end))
        "#,
                "@ini_save_as_fixture",
            )
            .unwrap();
        assert_eq!(fs::read(configs.join("input.ltx")).unwrap(), original);
        assert_eq!(fs::read(profile_override).unwrap(), original);
        let output = fs::read(configs.join("new/output.ltx")).unwrap();
        assert!(output.starts_with(b"[child]\r\n"));
        let output_text = String::from_utf8_lossy(&output);
        assert!(!output_text.contains("discarded") && !output_text.contains("; outside"));
        assert!(output_text.contains("\"a;b,c\""));
        assert_eq!(fs::read(appdata.join("other/copy.ltx")).unwrap(), output);
        assert!(!gamedata.join("escape.ltx").exists());
    }

    #[test]
    fn cfg_load_logs_rejected_lines_and_applies_remaining_commands() {
        let root = TempRoot::new();
        let configs = root.0.join("gamedata/configs");
        fs::create_dir_all(&configs).unwrap();
        fs::write(
            configs.join("commands.ltx"),
            b"r2_sun off\nmissing_first one two\nr2_sun invalid\nmissing_second 42\nunknown_no_args\ntexture_lod 2\n",
        )
        .unwrap();
        let mut host = HostState {
            vfs: Some(test_vfs(&root)),
            ..Default::default()
        };
        assert!(host.console("cfg_load configs/commands", 0));
        assert_eq!(
            host.engine_commands,
            [EngineCommand::Sun(false), EngineCommand::TextureLod(2)]
        );
        assert_eq!(host.console_commands, ["r2_sun off", "texture_lod 2"]);
        assert_eq!(
            host.rejected_commands,
            [
                "missing_first one two",
                "r2_sun invalid",
                "missing_second 42",
                "unknown_no_args"
            ]
        );
        assert!(
            host.logs
                .iter()
                .any(|message| message == "invalid console command syntax: r2_sun invalid")
        );
        assert!(
            host.logs
                .iter()
                .any(|message| message == "unsupported console command: missing_first one two")
        );
        assert!(
            host.trace
                .iter()
                .any(|line| line.starts_with("invalid syntax ")
                    && line.ends_with(":3 r2_sun invalid"))
        );
        assert!(
            host.trace.iter().any(
                |line| line.starts_with("unsupported ") && line.ends_with(":5 unknown_no_args")
            )
        );

        // The direct console contract and mounted-VFS load failures remain unchanged.
        assert!(!host.console("texture_lod broken", 0));
        assert!(!host.console("cfg_load configs/absent", 0));
        assert!(!host.console("cfg_load ../outside", 0));
    }

    #[test]
    fn lazy_imports_fail_cleanly_and_retry_in_a_new_vm() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        let scripts = root.0.join("gamedata/scripts");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("system.ltx"), b"[base]\nx = 42\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        fs::write(
            config.join("good profile.ltx"),
            b"r2_sun off\nr__clear_models_on_unload 0\n",
        )
        .unwrap();
        fs::write(
            scripts.join("broken.script"),
            b"partial=1\nerror('broken body')",
        )
        .unwrap();
        fs::write(scripts.join("syntax.script"), b"function (").unwrap();
        fs::write(scripts.join("outer.script"), b"x=3 y=inner.z").unwrap();
        fs::write(scripts.join("inner.script"), b"z=outer.x+1").unwrap();
        let create = || {
            let mut engine = ScriptEngine::new_anomaly().unwrap();
            engine.attach_vfs(test_vfs(&root));
            engine.prepare_anomaly_bootstrap("").unwrap();
            engine
        };
        fs::write(config.join("items.xml"),br#"<root><group><item>A</item></group><group><item key="b">B</item><item>C</item></group></root>"#).unwrap();
        let mut engine = create();
        engine
            .execute(
                br#"
            assert(broken==nil and rawget(_G,"broken")==nil and syntax==nil)
            assert(outer.y==4 and inner.z==4)
            local xml=CScriptXmlInit()
            xml:ParseDirFile("","items.xml")
            assert(xml:ReadValue("group:item",1)=="B")
            assert(xml:GetNodesNum("group",1,"item")==2)
            assert(xml:NavigateToNode("group",1))
            assert(not xml:NavigateToNode("missing",0))
            assert(xml:ReadAttribute("item",0,"key")=="b")
            assert(xml:ReadValue("item",1)=="C" and xml:ReadValue("missing",1)=="")
            xml:NavigateToRoot()
            assert(xml:ReadValue("group:item",0)=="A")
            assert(not pcall(function() xml:ParseFile("absent.xml") end))
            assert(not pcall(function() CUIDialogWnd() end))
            assert(not pcall(function() ini_file("absent.ltx") end))
            assert(not pcall(function() system_ini():r_line("base",3,"","") end))
            local cmd=get_console()
            cmd:execute("cfg_load "..getFS():update_path("$game_config$","good profile"))
            assert(not pcall(function() cmd:execute("cfg_load ../outside") end))
            assert(not pcall(function() cmd:execute("unported_command 1") end))
            collectgarbage("collect")
            assert(system_ini():r_s32("base","x")==42)
        "#,
                "@test_imports",
            )
            .unwrap();
        assert_eq!(engine.take_engine_commands(), [EngineCommand::Sun(false)]);
        assert!(!engine.clear_models_on_unload());
        assert_eq!(engine.host.failures.len(), 2);
        assert!(engine.host.failures[0].contains("broken.script:2"));
        assert!(engine.host.failures[1].contains("syntax.script:1"));
        assert!(engine.host.loading.is_empty());
        fs::write(scripts.join("broken.script"), b"fixed=true").unwrap();
        assert!(engine.load_anomaly_namespace("broken").is_err());
        drop(engine);
        let mut engine = create();
        engine.execute(b"assert(broken.fixed)", "@new_vm").unwrap();
    }

    #[test]
    fn main_menu_uses_constructed_client_return_value() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("system.ltx"), b"[base]\nx=1\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript=_G\n").unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                br#"
            class "MenuCreator" (CUIScriptWnd)
            function MenuCreator:__init() super() end
            function MenuCreator:_construct() returned=CUIScriptWnd(); return returned end
            get_object_factory():register('MenuCreator','MAIN_MNU','main_menu')
        "#,
                "@menu_creator",
            )
            .unwrap();
        engine.activate_main_menu_dialog().unwrap();
        engine.execute(b"assert(debug.getregistry()['xray.engine.main_menu']==returned and returned:IsShown())", "@constructed_menu").unwrap();
        engine.deactivate_main_menu_dialog().unwrap();
        engine
            .execute(b"assert(not returned:IsShown())", "@closed_menu")
            .unwrap();
    }

    #[test]
    fn factory_retains_the_registered_creator_and_rejects_duplicate_ids() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("system.ltx"), b"[base]\nx=1\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript=_G\n").unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine.execute(br#"
            class "Creator" (CUIScriptWnd)
            function Creator:__init() super() end
            function Creator:_construct() _G.created=true return self end
            local factory=get_object_factory()
            local co=coroutine.create(function() factory:register("Creator","TEST_C","test_client") end)
            assert(coroutine.resume(co))
            Creator=nil
            collectgarbage("collect")
        "#,"@test_creator").unwrap();
        engine.probe_client_constructor("TEST_C").unwrap();
        engine
            .execute(
                br#"
            assert(created)
            local f=get_object_factory()
            local ok, err=pcall(function() f:register('CUIScriptWnd','TEST_C','other_client') end)
            assert(not ok and err:find('duplicate CLSID'))
            ok, err=pcall(function() f:register('CUIScriptWnd','TEST_D','test_client') end)
            assert(not ok and err:find('duplicate script class name'))
            ok=pcall(function() f:register('CUIScriptWnd','TOO_LONG_ID','other_client') end)
            assert(not ok)
            collectgarbage('collect')
        "#,
                "@duplicate",
            )
            .unwrap();
        engine.probe_client_constructor("TEST_C").unwrap();
        assert_eq!(engine.host.script_factory_classes.len(), 1);
        engine.register_script_object_factory().unwrap();
    }

    #[test]
    fn persistent_vm_runs_chunks_functions_and_host_bindings() {
        let _guard = serial_lua_test();
        let mut engine = ScriptEngine::new().unwrap();
        engine
            .execute(b"assert(jit.version_num == 20004)", "version_check.lua")
            .unwrap();
        engine.set_game_time(12.345);
        engine
            .execute(
                b"count = (count or 0) + 1; function check_runtime() assert(count == 2); assert(time_global() == 12345); log('ready') end",
                "runtime_test.lua",
            )
            .unwrap();
        engine
            .execute(b"count = count + 1", "second_chunk.lua")
            .unwrap();
        engine.call_global("check_runtime").unwrap();
        assert_eq!(engine.take_logs(), ["ready"]);
    }

    #[test]
    fn anomaly_vm_opens_vendored_extensions_and_luabind() {
        let _guard = serial_lua_test();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine
            .execute(
                br#"
                    assert(jit.version_num == 20004)
                    assert(type(lua_extensions) == "table")
                    assert(type(require("lua_extensions")) == "table")
                    assert(type(require("lfs").attributes) == "function")
                    assert(type(marshal.encode) == "function")
                    assert(type(marshal.decode) == "function")
                    assert(string.trim("  anomaly  ") == "anomaly")
                    assert(table.size({ a = 1, b = 2 }) == 2)
                    assert(type(class) == "function")
                    local original = { name = "stalker", rank = 3 }
                    local clone = marshal.clone(original)
                    assert(clone.name == original.name and clone.rank == original.rank)
                "#,
                "anomaly_native_extensions.script",
            )
            .unwrap();
    }

    #[test]
    fn anomaly_ini_proxy_uses_vfs_ltx_and_namespaced_bootstrap_header() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        fs::create_dir_all(root.0.join("gamedata/configs")).unwrap();
        fs::write(
            root.0.join("gamedata/configs/system.ltx"),
            b"[base]\nnumber = 42\nname = stalker\n[child]:base\nlocal = value\n",
        )
        .unwrap();
        fs::write(
            root.0.join("gamedata/configs/script.ltx"),
            b"[common]\nscript = _G\nclass_registrators =\n",
        )
        .unwrap();
        fs::write(
            root.0.join("gamedata/scripts/_G.script"),
            br#"
                assert(command_line() == "-dbg -_g")
                ini_sys = system_ini()
                assert(type(ini_sys) == "userdata")
                assert(ini_sys:section_exist("child"))
                assert(ini_sys:line_exist("child", "number"))
                assert(ini_sys:r_s32("child", "number") == 42)
                assert(ini_sys:r_string("child", "name") == "stalker")
                local seen = {}
                ini_sys:section_for_each(function(section)
                    seen[section] = true
                    return false
                end)
                assert(seen.base and seen.child)
                class "ini_file_ex"
                function ini_file_ex:is_registered() return true end
                assert(ini_file_ex:is_registered())
                assert(type(game) == "table" and type(game.CTime) == "userdata")
                local persisted_time = game.CTime()
                persisted_time:set(2007, 11, 3, 4, 5, 6, 789)
                local year, month, day, hours, minutes, seconds, millis = persisted_time:get(0, 0, 0, 0, 0, 0, 0)
                assert(year == 2007 and month == 11 and day == 3)
                assert(hours == 4 and minutes == 5 and seconds == 6 and millis == 789)
                get_console():execute("r__clear_models_on_unload 0")
                local v = vector():set(1, 2, 3):add(2, 3, 4):sub(1, 1, 1)
                assert(v.x == 2 and v.y == 4 and v.z == 6)
            "#,
        )
        .unwrap();

        let vfs = test_vfs(&root);
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(vfs);
        engine.prepare_anomaly_bootstrap("-dbg -_g").unwrap();
        engine
            .execute(
                b"get_object_factory():register('missing_client', 'missing_server', 'MISSING', 'missing_script')",
                "object_factory_registration_probe.script",
            )
            .unwrap();
        assert!(
            engine
                .take_logs()
                .iter()
                .any(|message| message == "Cannot register class missing_client")
        );
        engine.load_anomaly_namespace("_G").unwrap();
        assert!(!engine.clear_models_on_unload());
        engine.execute(br#"
            assert(not pcall(function() class "Broken" (nil) end))
            assert(not pcall(function() vector():set("bad") end))
            assert(getFS():path_exist("$game_config$"))
            assert(not getFS():path_exist("$unknown$"))
            assert(getFS():update_path("$game_config$","system.ltx"):find([[gamedata\configs\system.ltx]],1,true))
            local doc=ini_file("system.ltx")
            assert(doc:line_count("child")==3)
            local success,key,val=doc:r_line("child",1,"","")
            assert(success and key=="name" and val=="stalker")
            assert(not pcall(function() doc:w_string("base","name","changed","") end))
            doc:set_readonly(false)
            doc:save_at_end(false)
            assert(not pcall(function() doc:w_string("base","name","changed","") end))
            doc:set_override_names(true)
            doc:w_string("base","name","changed","")
            assert(doc:r_string("child","name")=="changed")
            assert(ini_file("system.ltx"):r_string("base","name")=="stalker")
            class "TestDialog" (CUIScriptWnd)
            function TestDialog:__init() super() self.count=0 end
            function TestDialog:Update() self.count=self.count+1 end
            class "NestedDialog" (CUIScriptWnd)
            function NestedDialog:__init()
                local previous=super
                local nested=TestDialog()
                assert(previous==super)
                super()
                error("intentional failure")
            end
            local ok,reason=pcall(function() NestedDialog() end)
            assert(not ok and reason:find("intentional failure",1,true))
            assert(rawget(_G,"super")==nil)
            local w=TestDialog()
            assert(rawget(_G,"super")==nil)
            local child=CUIWindow()
            child:SetWndRect(Frect():set(1,2,10,20))
            assert(child:GetWidth()==9 and child:GetHeight()==18)
            w:AttachChild(child)
            w:Register(child,"test")
            w:Register(child)
            assert(not pcall(function() child:AttachChild(w) end))
            assert(w:FindChild("test")==child)
            w:AddCallback("test",17,function(o) o.count=100 end,w)
            w:AddCallback("test",17,function(o) o.count=o.count+2 end,w)
            w:ShowDialog(true)
            local dispatch=debug.getregistry()["xray.ui.dispatch"]
            dispatch("Update",false)
            dispatch("SendMessage",false,"test",17)
            assert(w.count==3)
            dispatch("SendMessage",true,"test",17)
            assert(w.count==3)
            w:AllowWorkInPause(true)
            dispatch("SendMessage",true,"test",17)
            assert(w.count==5)
            w:HideDialog()
            dispatch("Update",false)
            assert(w.count==5)
            w:DetachChild(child)
            assert(w:FindChild("test")==nil)
            local weak=setmetatable({w},{__mode="v"})
            w=nil
            for i=1,3 do collectgarbage("collect") end
            assert(weak[1]==nil)
        "#,"@window_test").unwrap();
    }

    #[test]
    fn check_xml_toggle_callback_and_accelerator() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        fs::create_dir_all(config.join("ui")).unwrap();
        fs::write(config.join("system.ltx"), b"[system]\nvalue=1\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript=_G\n").unwrap();
        fs::write(config.join("ui/check.xml"), br#"<w><check x="10" y="20" width="28" height="23" accel="DIK_A"><texture>ui_inGame2_checkbox</texture></check></w>"#).unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine.execute(br#"
            host=CUIScriptWnd(); local xml=CScriptXmlInit(); xml:ParseFile('check.xml')
            check=xml:InitCheck('check',host); host:Register(check,'check')
            assert(check:IsAutoDelete() and not check:GetCheck())
            dep=CUIWindow(); check:SetDependControl(dep)
            host.count=0; host:AddCallback('check',ui_events.BUTTON_CLICKED,function(o) o.count=o.count+1 end,host)
            host:ShowDialog(true); check:Update(); assert(not dep:IsEnabled())
        "#, "@check_setup").unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 25.,
                    message: 0,
                },
            )
            .unwrap();
        engine.execute(b"assert(check:GetCheck() and host.count==1); check:Update(); assert(dep:IsEnabled())", "@check_click").unwrap();
        assert!(
            engine
                .collect_ui_draws()
                .unwrap()
                .iter()
                .any(|d| matches!(d, UiDraw::Texture {name,..} if name == "ui_inGame2_checkbox_t"))
        );
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 30,
                    down: true,
                },
            )
            .unwrap();
        engine
            .execute(
                b"assert(not check:GetCheck() and host.count==2); host:HideDialog()",
                "@check_key",
            )
            .unwrap();
    }

    #[test]
    fn combo_xml_selection_and_input() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        fs::create_dir_all(config.join("ui")).unwrap();
        fs::write(config.join("system.ltx"), b"[system]\nvalue = 1\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        fs::write(root.0.join("gamedata/scripts/_G.script"), b"ready = true").unwrap();
        fs::write(
            config.join("ui/combo.xml"),
            br#"<w><combo x="10" y="20" width="100" height="99" list_length="3"/></w>"#,
        )
        .unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine.execute(br#"
            host=CUIScriptWnd(); local xml=CScriptXmlInit(); xml:ParseFile('combo.xml')
            combo=xml:InitComboBox('combo',host); host:Register(combo,'combo')
            assert(combo:IsAutoDelete() and combo:GetHeight()==20 and combo:GetWidth()==100)
            combo:AddItem('Alpha',12); combo:AddItem('Beta',34)
            assert(combo:GetTextOf(0)=='Alpha' and combo:GetTextOf(2)=='')
            host.count=0; host:AddCallback('combo',ui_events.LIST_ITEM_SELECT,function(o) o.count=o.count+1 end,host)
            host:ShowDialog(true)
        "#, "@combo_setup").unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 25.,
                    message: 0,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 65.,
                    message: 0,
                },
            )
            .unwrap();
        engine.execute(b"assert(combo:GetText()=='Beta' and combo:CurrentID()==34 and combo:GetCurrentIdx()==1 and host.count==1)", "@combo_click").unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 200,
                    down: true,
                },
            )
            .unwrap();
        engine.execute(b"assert(combo:GetText()=='Alpha' and combo:CurrentID()==12 and host.count==2); combo:AddItem('Gamma',56); combo:AddItem('Delta',78); combo:AddItem('Epsilon',90); combo:SetVertScroll(false)", "@combo_key").unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 25.,
                    message: 0,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 45.,
                    message: 8,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 45.,
                    message: 8,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 85.,
                    message: 0,
                },
            )
            .unwrap();
        engine.execute(b"assert(combo:GetText()=='Epsilon' and combo:CurrentID()==90 and combo:GetCurrentIdx()==4); combo:ClearList(); assert(combo:GetText()=='' and combo:CurrentID()==0); host:HideDialog()", "@combo_scroll").unwrap();
    }

    #[test]
    fn xml_three_texture_button_routes_mouse_keyboard_and_states() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        fs::create_dir_all(config.join("ui")).unwrap();
        fs::write(config.join("system.ltx"), b"[system]\nvalue = 1\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        fs::write(root.0.join("gamedata/scripts/_G.script"), b"ready = true").unwrap();
        fs::write(config.join("ui/button.xml"), br#"<w>
            <button x="10" y="20" width="100" height="30" accel="kRETURN">
                <texture>button_art</texture><text font="medium">hello</text>
                <text_color><e a="255" r="255" g="255" b="255"/><d a="255" r="10" g="20" b="30"/></text_color>
            </button>
            <framed frame_mode="1"/><sound><sound_h>hover</sound_h></sound>
        </w>"#).unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine.execute(br#"
            host = CUIScriptWnd()
            local xml = CScriptXmlInit()
            xml:ParseFile('button.xml')
            button = xml:Init3tButton('button', host)
            assert(button:cast_3tButton() and button:IsAutoDelete())
            assert(button:GetWndPos().x==10 and button:GetWidth()==100 and button:GetHeight()==30)
            host:Register(button, 'button')
            host.clicks, host.downs = 0, 0
            host:AddCallback('button', ui_events.BUTTON_CLICKED, function(o) o.clicks=o.clicks+1 end, host)
            host:AddCallback('button', ui_events.BUTTON_DOWN, function(o) o.downs=o.downs+1 end, host)
            assert(not pcall(function() xml:Init3tButton('framed', host) end))
            assert(not pcall(function() xml:Init3tButton('sound', host) end))
            host:ShowDialog(true)
        "#, "@button_setup").unwrap();
        let has_texture = |engine: &mut ScriptEngine, expected: &str| {
            engine
                .collect_ui_draws()
                .unwrap()
                .iter()
                .any(|d| matches!(d, UiDraw::Texture { name, .. } if name == expected))
        };
        assert!(has_texture(&mut engine, "button_art_e"));
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 25.,
                    message: 6,
                },
            )
            .unwrap();
        assert!(has_texture(&mut engine, "button_art_h"));
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 25.,
                    message: 0,
                },
            )
            .unwrap();
        assert!(has_texture(&mut engine, "button_art_t"));
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 200.,
                    y: 25.,
                    message: 6,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 200.,
                    y: 25.,
                    message: 3,
                },
            )
            .unwrap();
        engine
            .execute(
                b"assert(host.downs == 1 and host.clicks == 0)",
                "@cancel_click",
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 25.,
                    message: 0,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 25.,
                    message: 3,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 28,
                    down: true,
                },
            )
            .unwrap();
        engine
            .execute(
                b"assert(host.downs == 2 and host.clicks == 2); button:Enable(false)",
                "@button_callbacks",
            )
            .unwrap();
        assert!(has_texture(&mut engine, "button_art_d"));
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 28,
                    down: true,
                },
            )
            .unwrap();
        engine
            .execute(b"assert(host.clicks == 2)", "@disabled_button")
            .unwrap();
    }

    #[test]
    fn xml_edit_box_accepts_focused_text_selection_and_limits() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        fs::create_dir_all(config.join("ui")).unwrap();
        fs::write(config.join("system.ltx"), b"[system]\nvalue = 1\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        fs::write(root.0.join("gamedata/scripts/_G.script"), b"ready = true").unwrap();
        fs::write(config.join("ui/edit.xml"), br#"<w>
            <edit x="10" y="20" width="120" height="20" max_symb_count="8"><text font="medium"/></edit>
            <numeric x="10" y="60" width="120" height="20" num_only="1"/>
            <readonly x="10" y="100" width="120" height="20" read_only="1"/>
            <password x="10" y="140" width="120" height="20" password="1"/>
        </w>"#).unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                br#"
            host = CUIScriptWnd()
            local xml = CScriptXmlInit()
            xml:ParseFile('edit.xml')
            edit = xml:InitEditBox('edit', host)
            number = xml:InitEditBox('numeric', host)
            readonly = xml:InitEditBox('readonly', host)
            password = xml:InitEditBox('password', host)
            assert(edit:GetWidth()==120 and edit:GetWndPos().y==20 and edit:IsAutoDelete())
            edit:SetText('123456789')
            assert(edit:GetText()=='1234567')
            password:SetText('secret')
            host:ShowDialog(true)
        "#,
                "@edit_setup",
            )
            .unwrap();
        let draws = engine.collect_ui_draws().unwrap();
        assert!(
            draws
                .iter()
                .any(|d| matches!(d, UiDraw::Text { text, .. } if text == "******"))
        );
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 25.,
                    message: 0,
                },
            )
            .unwrap();
        for (scan, down) in [(29, true), (30, true), (30, false), (29, false)] {
            engine
                .dispatch_dialog(false, DialogEvent::Key { scan, down })
                .unwrap();
        }
        for ch in "Éclair".chars() {
            engine
                .dispatch_dialog(false, DialogEvent::Text(ch))
                .unwrap();
        }
        engine
            .execute(
                "assert(edit:GetText()=='Éclair')".as_bytes(),
                "@edit_selection",
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 14,
                    down: true,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(false, DialogEvent::Text('!'))
            .unwrap();
        engine
            .execute(
                "assert(edit:GetText()=='Éclai!')".as_bytes(),
                "@edit_backspace",
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 65.,
                    message: 0,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(false, DialogEvent::Text('x'))
            .unwrap();
        engine
            .dispatch_dialog(false, DialogEvent::Text('5'))
            .unwrap();
        engine
            .execute(b"assert(number:GetText()=='5')", "@edit_number")
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 15.,
                    y: 105.,
                    message: 0,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(false, DialogEvent::Text('x'))
            .unwrap();
        engine
            .execute(b"assert(readonly:GetText()=='')", "@edit_readonly")
            .unwrap();
    }

    #[test]
    fn xml_scroll_view_constructs_and_lays_out_children() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        fs::create_dir_all(config.join("ui")).unwrap();
        fs::write(config.join("system.ltx"), b"[system]\nvalue = 1\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        fs::write(root.0.join("gamedata/scripts/_G.script"), b"ready = true").unwrap();
        fs::write(config.join("ui/scroll_test.xml"), br#"<w>
            <list x="10" y="20" width="120" height="50" right_ident="3" left_ident="5" top_indent="2" bottom_indent="4" vert_interval="6" always_show_scroll="1"/>
            <unsupported><text>hello</text></unsupported>
        </w>"#).unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                br#"
            local xml = CScriptXmlInit()
            xml:ParseFile('scroll_test.xml')
            local parent = CUIWindow()
            local view = xml:InitScrollView('list', parent)
            view:SetWindowName('list')
            assert(parent:FindChild('list') == view and view:IsAutoDelete())
            assert(view:GetWndPos().x == 10 and view:GetWndPos().y == 20)
            assert(view:GetWidth() == 120 and view:GetHeight() == 50)
            assert(view:GetDesiredChildWidth() == 96)
            local item = CUIWindow()
            item:SetWndSize(vector2():set(40, 30))
            view:AddWindow(item, true)
            view:Update()
            assert(item:GetWndPos().x == 3 and item:GetWndPos().y == 8)
            assert(item:IsAutoDelete())
            view:RemoveWindow(item)
            assert(parent:FindChild('list') == view)
            local detached = xml:InitScrollView('list', nil)
            assert(not detached:IsAutoDelete())
            assert(not pcall(function() xml:InitScrollView('unsupported', parent) end))
        "#,
                "@scroll_view_test",
            )
            .unwrap();
    }

    #[test]
    fn message_box_picture_is_drawn_and_removed_on_reinitialization() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        fs::create_dir_all(config.join("ui")).unwrap();
        fs::write(config.join("system.ltx"), b"[system]\nvalue = 1\n").unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        fs::write(
            config.join("ui/message_box.xml"),
            br#"<w>
                <with_picture type="info" x="10" y="20" width="100" height="80">
                    <texture>frame</texture>
                    <picture x="3" y="4" width="12" height="16"><texture>portrait</texture></picture>
                </with_picture>
                <without_picture type="info" x="10" y="20" width="100" height="80"><texture>other</texture></without_picture>
            </w>"#,
        ).unwrap();
        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                br#"
            box = CUIMessageBoxEx()
            box:InitMessageBox("with_picture")
            box:ShowDialog(true)
        "#,
                "@message_box_picture",
            )
            .unwrap();
        let draws = engine.collect_ui_draws().unwrap();
        assert!(draws.iter().any(|draw| matches!(draw, UiDraw::Texture { name, rect, .. } if name == "portrait" && *rect == [13.0, 24.0, 12.0, 16.0])));
        engine
            .execute(
                br#"box:InitMessageBox("without_picture")"#,
                "@message_box_replace",
            )
            .unwrap();
        let draws = engine.collect_ui_draws().unwrap();
        assert!(
            draws
                .iter()
                .any(|draw| matches!(draw, UiDraw::Texture { name, .. } if name == "other"))
        );
        assert!(
            !draws
                .iter()
                .any(|draw| matches!(draw, UiDraw::Texture { name, .. } if name == "portrait"))
        );
        engine
            .execute(br#"box:HideDialog()"#, "@message_box_hide")
            .unwrap();
        assert!(engine.collect_ui_draws().unwrap().is_empty());
    }

    #[test]
    fn mm_shniaga_builds_from_xml_renders_animates_and_handles_interactions() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let config = root.0.join("gamedata/configs");
        let ui = config.join("ui");
        let text_eng = config.join("text/eng");
        fs::create_dir_all(&ui).unwrap();
        fs::create_dir_all(&text_eng).unwrap();
        fs::write(
            config.join("system.ltx"),
            b"[string_table]\nlanguage = eng\n",
        )
        .unwrap();
        fs::write(config.join("script.ltx"), b"[common]\nscript = _G\n").unwrap();
        fs::write(root.0.join("gamedata/scripts/_G.script"), b"ready = true").unwrap();
        fs::write(
            text_eng.join("ui_st_mm.xml"),
            br#"<string_table>
                <string id="ui_mm_newgame"><text>New game</text></string>
                <string id="ui_mm_load_game"><text>Load game</text></string>
                <string id="ui_mm_options_n"><text>Settings</text></string>
                <string id="ui_mm_novice"><text>Rookie</text></string>
                <string id="ui_mm_back"><text>Back</text></string>
                <string id="ui_mp_internet"><text>Internet</text></string>
            </string_table>"#,
        )
        .unwrap();
        fs::write(
            ui.join("ui_mm_main.xml"),
            br#"<w>
                <shniaga_wnd x="400" y="419" width="392" height="280">
                    <buttons_region x="8" y="0" width="220" height="380" always_show_scroll="false" vert_interval="4"/>
                    <shniaga x="7" y="-20" width="219" height="61" stretch="1">
                        <texture>ui_inGame2_slider</texture>
                        <magnifire x="27" y="18" width="162" height="24" stretch="1">
                            <texture>ui_magnifier2</texture>
                            <y_offset>1</y_offset>
                        </magnifire>
                    </shniaga>
                </shniaga_wnd>
                <button h="24"/>
                <menu_main btn_height="34" font="graffiti19" a="255" r="240" g="240" b="240">
                    <btn name="btn_newgame" caption="ui_mm_newgame"/>
                    <btn name="btn_load" caption="ui_mm_load_game"/>
                    <btn name="btn_options" caption="ui_mm_options_n"/>
                </menu_main>
                <menu_new_game btn_height="34" font="graffiti19" a="255" r="240" g="240" b="240">
                    <btn name="btn_novice" caption="ui_mm_novice"/>
                    <btn name="btn_new_back" caption="ui_mm_back"/>
                </menu_new_game>
                <menu_network_game btn_height="30" font="graffiti19" a="255" r="240" g="240" b="240">
                    <btn name="btn_internet" caption="ui_mp_internet"/>
                    <btn name="btn_new_back" caption="ui_mm_back"/>
                </menu_network_game>
            </w>"#,
        )
        .unwrap();
        fs::write(
            ui.join("alt_menu.xml"),
            br#"<w>
                <button h="24"/>
                <menu_alt font="graffiti19" a="255" r="240" g="240" b="240">
                    <btn name="btn_internet" caption="ui_mp_internet"/>
                    <btn name="btn_new_back" caption="ui_mm_back"/>
                </menu_alt>
            </w>"#,
        )
        .unwrap();

        let mut engine = ScriptEngine::new_anomaly().unwrap();
        engine.set_viewport(1920, 1080);
        engine.attach_vfs(test_vfs(&root));
        engine.prepare_anomaly_bootstrap("").unwrap();
        engine
            .execute(
                br#"
            class "MenuHost" (CUIScriptWnd)
            function MenuHost:__init()
                super()
                self:SetWndRect(Frect():set(0, 0, 1024, 768))
                self.clicks = {}
                local xml = CScriptXmlInit()
                xml:ParseFile("ui_mm_main.xml")
                self.shniaga = xml:InitMMShniaga("shniaga_wnd", self)
                self:AddCallback("btn_newgame", ui_events.BUTTON_CLICKED, function(o) table.insert(o.clicks, "newgame") end, self)
                self:AddCallback("btn_load", ui_events.BUTTON_CLICKED, function(o) table.insert(o.clicks, "load") end, self)
                self:AddCallback("btn_options", ui_events.BUTTON_CLICKED, function(o) table.insert(o.clicks, "options") end, self)
                self:AddCallback("btn_novice", ui_events.BUTTON_CLICKED, function(o) table.insert(o.clicks, "novice") end, self)
                self:AddCallback("btn_internet", ui_events.BUTTON_CLICKED, function(o) table.insert(o.clicks, "internet") end, self)
            end
            menu_host = MenuHost()
            assert(menu_host.shniaga:cast_MMShniaga() ~= nil)
            assert(menu_host.shniaga:IsAutoDelete())
            local pos = menu_host.shniaga:GetWndPos()
            assert(pos.x == 400 and pos.y == 419)
            assert(menu_host.shniaga:GetWidth() == 392 and menu_host.shniaga:GetHeight() == 280)
            local btn_new = menu_host.shniaga:FindChild("btn_newgame")
            local btn_load = menu_host.shniaga:FindChild("btn_load")
            local btn_opt = menu_host.shniaga:FindChild("btn_options")
            assert(btn_new and btn_load and btn_opt)
            assert(btn_new:GetWidth() == 220 and btn_new:GetHeight() == 24)
            assert(btn_new:GetWndPos().x == 0 and btn_new:GetWndPos().y == 4)
            assert(btn_load:GetWndPos().y == 32 and btn_opt:GetWndPos().y == 60)
            btn_new:SetTextColor(GetARGB(128, 58, 123, 194))
            menu_host:ShowDialog(false)
        "#,
                "@shniaga_unit",
            )
            .unwrap();

        let draws = engine.collect_ui_draws().unwrap();
        assert_eq!(draws.len(), 5);
        assert_eq!(
            draws[0],
            UiDraw::Text {
                text: "New game".into(),
                font: "ui_font_graffiti19_russian".into(),
                rect: [408.0, 423.0, 220.0, 24.0],
                align: xray_formats::fonts::FontAlignment::Center,
                color: [58.0 / 255.0, 123.0 / 255.0, 194.0 / 255.0, 128.0 / 255.0,],
            }
        );
        assert_eq!(
            draws[3],
            UiDraw::Texture {
                name: "ui_inGame2_slider".into(),
                rect: [407.0, 399.0, 219.0, 61.0],
                source: None,
                color: [1.0, 1.0, 1.0, 1.0],
                stretch: true,
            }
        );
        assert_eq!(
            draws[4],
            UiDraw::Texture {
                name: "ui_magnifier2".into(),
                rect: [434.0, 417.0, 162.0, 24.0],
                source: None,
                color: [1.0, 1.0, 1.0, 1.0],
                stretch: true,
            }
        );

        // Advance past the 100ms slide duration so the magnifier snaps onto button 0.
        engine.advance_device(true, false);
        std::thread::sleep(std::time::Duration::from_millis(120));
        engine.advance_device(true, false);
        engine.dispatch_dialog(false, DialogEvent::Update).unwrap();
        let settled = engine.collect_ui_draws().unwrap();
        if let UiDraw::Texture { rect, .. } = &settled[3] {
            assert_eq!(*rect, [407.0, 406.0, 219.0, 61.0]);
        } else {
            panic!("expected slider texture draw");
        }
        if let UiDraw::Texture { rect, .. } = &settled[4] {
            assert_eq!(*rect, [434.0, 424.0, 162.0, 24.0]);
        } else {
            panic!("expected magnifier texture draw");
        }

        // Keyboard down -> load, return -> click, then up -> newgame, return -> click.
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 208,
                    down: true,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 28,
                    down: true,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 200,
                    down: true,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 28,
                    down: true,
                },
            )
            .unwrap();

        // Mouse hover over btn_options (408..628, 479..503), settle, and left-click on magnifier.
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 500.0,
                    y: 490.0,
                    message: 6,
                },
            )
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(120));
        engine.advance_device(true, false);
        engine.dispatch_dialog(false, DialogEvent::Update).unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 500.0,
                    y: 490.0,
                    message: 0,
                },
            )
            .unwrap();

        // SetVisibleMagnifier(false) hides magnifier offscreen and blocks magnifier clicks.
        engine
            .execute(
                br#"
            assert(#menu_host.clicks == 3)
            assert(menu_host.clicks[1] == "load" and menu_host.clicks[2] == "newgame" and menu_host.clicks[3] == "options")
            menu_host.shniaga:SetVisibleMagnifier(false)
        "#,
                "@check_clicks",
            )
            .unwrap();
        let hidden_mag = engine.collect_ui_draws().unwrap();
        if let UiDraw::Texture { rect, .. } = &hidden_mag[4] {
            assert!(rect[0] > 1024.0);
        } else {
            panic!("expected offscreen magnifier");
        }
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Mouse {
                    x: 500.0,
                    y: 490.0,
                    message: 0,
                },
            )
            .unwrap();
        engine
            .execute(
                br#"
            assert(#menu_host.clicks == 3)
            menu_host.shniaga:SetVisibleMagnifier(true)
            menu_host.shniaga:ShowPage(CUIMMShniaga.epi_new_game)
            assert(menu_host.shniaga:FindChild("btn_novice") ~= nil)
            assert(menu_host.shniaga:FindChild("btn_newgame") == nil)
        "#,
                "@check_new_game_page",
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 28,
                    down: true,
                },
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 1,
                    down: true,
                },
            )
            .unwrap();
        engine
            .execute(
                br#"
            assert(menu_host.clicks[4] == "novice")
            assert(menu_host.shniaga:FindChild("btn_newgame") ~= nil)
            menu_host.shniaga:SetPage(CUIMMShniaga.epi_new_network_game, "alt_menu.xml", "menu_alt")
            menu_host.shniaga:ShowPage(CUIMMShniaga.epi_new_network_game)
            assert(menu_host.shniaga:FindChild("btn_internet") ~= nil)
        "#,
                "@check_set_page",
            )
            .unwrap();
        engine
            .dispatch_dialog(
                false,
                DialogEvent::Key {
                    scan: 28,
                    down: true,
                },
            )
            .unwrap();
        engine
            .execute(
                br#"
            assert(menu_host.clicks[5] == "internet")
            menu_host.shniaga:Show(false)
        "#,
                "@hide_shniaga",
            )
            .unwrap();
        assert!(engine.collect_ui_draws().unwrap().is_empty());
        engine
            .execute(
                br#"
            menu_host.shniaga:Show(true)
            assert(#menu_host.shniaga:FindChild("btn_internet"):WindowName() > 0)
            menu_host:HideDialog()
            local weak = setmetatable({menu_host}, {__mode = "v"})
            menu_host = nil
            for i = 1, 3 do collectgarbage("collect") end
            assert(weak[1] == nil)
        "#,
                "@close_shniaga",
            )
            .unwrap();
        assert!(engine.collect_ui_draws().unwrap().is_empty());
    }

    #[test]
    fn syntax_and_runtime_errors_include_source_and_vm_recovers() {
        let _guard = serial_lua_test();
        let mut engine = ScriptEngine::new().unwrap();
        let syntax = engine.execute(b"function (", "broken.script").unwrap_err();
        assert!(syntax.source.contains("broken.script"));
        assert!(syntax.message.contains("broken.script"));

        let runtime = engine
            .execute(b"error('boom')", "runtime.script")
            .unwrap_err();
        assert!(runtime.message.contains("boom"));
        engine
            .execute(b"recovered = true", "recovery.script")
            .unwrap();
        engine
            .execute(b"assert(recovered)", "assert.script")
            .unwrap();
    }

    #[test]
    fn vfs_file_and_require_preserve_raw_script_bytes() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let module = root.0.join("gamedata/scripts/example.script");
        fs::write(
            &module,
            b"-- \xC0 comment in the installed code page\nmodule_value = 41",
        )
        .unwrap();
        fs::write(
            root.0.join("gamedata/scripts/entry.script"),
            b"require('example'); assert(module_value == 41)",
        )
        .unwrap();

        let mut engine = ScriptEngine::new().unwrap();
        engine.attach_vfs(test_vfs(&root));
        engine
            .execute_vfs_file("$game_scripts$entry.script")
            .unwrap();
        engine
            .execute(b"assert(module_value == 41)", "state_check.lua")
            .unwrap();
    }

    #[test]
    fn vfs_errors_name_the_requested_file() {
        let _guard = serial_lua_test();
        let root = TempRoot::new();
        let mut engine = ScriptEngine::new().unwrap();
        engine.attach_vfs(test_vfs(&root));
        let error = engine
            .execute_vfs_file("scripts/missing.script")
            .unwrap_err();
        assert!(error.source.contains("missing.script"));
        assert!(error.message.contains("VFS read failed"));
    }
}
