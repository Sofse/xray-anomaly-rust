//! Engine Game Loop & Subsystem Coordinator
//!
//! Ties together Win32 window event polling, high-precision timing, camera updates,
//! fixed-timestep simulation ticks (capsule physics/ALife/network), and the 7-stage
//! DirectX 12 render graph frame pipeline.
//!
//! ## Gameplay call graph (host sim)
//! 1. `AlifeManager::step` — clock, default spatial filters, offline squad sim
//! 2. `step_calife_online_offline` — standalone CALife distance switches (chantier C)
//! 3. `AlifeManager::step_online_squads` — level.ai routes (needs `world.level_ai`)
//! 4. `step_mutant_abilities` — no-op until chantier B
//! 5. `AlifeManager::step_npc_combat` → `CombatOrder` → `fire_npc_weapon` / melee
//!
//! Merge still required for full parity: A (`memory` / stalker tactics inside `npc_combat`),
//! B (boar/monster brain inside `npc_combat`), C (`online_routes` + CALife switches).
//! Those files are not owned here; inherent methods with the hook names below replace
//! the trait no-ops automatically after merge (Rust prefers inherent methods).

mod items;
mod mounted;
mod squads;

/// Fallback for chantier B API when not merged into `npc_combat`.
trait PendingAlifeMergeHooks {
    fn step_mutant_abilities(&mut self, _dt: f32) {}
}

impl PendingAlifeMergeHooks for crate::alife_manager::AlifeManager {}

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::alife_manager::{AlifeManager, EntityRole};
use crate::camera::FirstPersonCamera;
use crate::hud_weapon::{HudWeaponController, WeaponState};
use crate::input::{Action, EngineInput};
use crate::level_transition::{
    LevelTransitionManager, canonical_level_name, resolve_level_vfs_dir,
};
use crate::physics::StalkerController;
use crate::render_bridge::{HudOverlayState, RenderBridge, RenderBridgeConfig};
use crate::save_store::{SavePaths, SaveStore};
use crate::script::{AnomalyBootstrapReport, ScriptEngine, ScriptError};
use crate::timer::EngineTimer;
use crate::ui_inventory::{InventoryManager, ItemGridIndex};
use crate::ui_pause::{Extras, LiveOptions, MenuOutcome, MenuSettings, PauseMenu};
use crate::ui_pda::PdaManager;
use crate::window::{CursorMode, EngineWindow, WindowConfig};
use crate::world_loader::{LevelLoadConfig, LoadedWorld, WorldLoader};
use xray_audio::{AudioListener, AudioManager, AudioManagerConfig};
use xray_formats::scoc::ScocFile;
use xray_net::{ClientSession, ClientState, EntityDelta, HostSession, LevelChangeNotice};
use xray_render_dx12::Dx12Renderer;
use xray_vfs::VirtualFileSystem;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub window: WindowConfig,
    pub fixed_dt: f32,
    pub vsync: bool,
    pub move_speed: f32,
    pub sprint_speed: f32,
    pub crouch_speed: f32,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            window: WindowConfig::default(),
            fixed_dt: 1.0 / 60.0,
            vsync: true,
            move_speed: 5.0,
            sprint_speed: 9.0,
            crouch_speed: 2.5,
        }
    }
}

pub enum NetworkSession {
    Host(HostSession),
    Client(ClientSession),
}

/// Owns the current menu implementation and the script-visible service together.
struct MainMenuController {
    menu: PauseMenu,
    service: Arc<xray_script::MainMenuService>,
    original_active: bool,
}

impl Default for MainMenuController {
    fn default() -> Self {
        Self {
            menu: PauseMenu::default(),
            service: Arc::new(xray_script::MainMenuService::default()),
            original_active: false,
        }
    }
}

impl std::ops::Deref for MainMenuController {
    type Target = PauseMenu;
    fn deref(&self) -> &PauseMenu {
        &self.menu
    }
}

impl std::ops::DerefMut for MainMenuController {
    fn deref_mut(&mut self) -> &mut PauseMenu {
        &mut self.menu
    }
}

impl NetworkSession {
    pub fn update(&mut self) -> std::io::Result<Vec<EntityDelta>> {
        match self {
            Self::Host(h) => h.update(),
            Self::Client(c) => c.update(),
        }
    }

    pub fn send_entity_delta(&mut self, delta: &EntityDelta) -> std::io::Result<()> {
        match self {
            Self::Host(h) => h.send_entity_delta(delta),
            Self::Client(c) => c.send_entity_delta(delta),
        }
    }

    pub fn send_level_change_notice(&mut self, notice: &LevelChangeNotice) -> std::io::Result<()> {
        match self {
            Self::Host(h) => h.send_level_change_notice(notice),
            Self::Client(c) => c.send_level_change_notice(notice),
        }
    }

    pub fn drain_level_change_notices(&mut self) -> Vec<LevelChangeNotice> {
        match self {
            Self::Host(h) => h.drain_level_change_notices(),
            Self::Client(c) => c.drain_level_change_notices(),
        }
    }

    pub fn is_host(&self) -> bool {
        matches!(self, Self::Host(_))
    }

    pub fn is_connected_to_peer(&self) -> bool {
        match self {
            Self::Host(h) => h.has_peer(),
            Self::Client(c) => c.state() == ClientState::Connected,
        }
    }

    pub fn local_slot(&self) -> u8 {
        match self {
            Self::Host(_) => 0,
            Self::Client(c) => c.assigned_slot().unwrap_or(1),
        }
    }
}

pub struct EngineRuntime {
    pub config: EngineConfig,
    pub window: EngineWindow,
    pub timer: EngineTimer,
    pub input: EngineInput,
    pub camera: FirstPersonCamera,
    pub physics: StalkerController,
    pub renderer: Option<Dx12Renderer>,
    pub render_bridge: Option<RenderBridge>,
    pub audio: AudioManager,
    pub hud: HudOverlayState,
    pub hud_weapon: HudWeaponController,
    pub inventory: InventoryManager,
    pub pda: PdaManager,
    pub level_transition: LevelTransitionManager,
    pub network: Option<NetworkSession>,
    pub world: Option<LoadedWorld>,
    pub alife: Option<AlifeManager>,
    pub vfs: Option<Arc<VirtualFileSystem>>,
    /// Persistent LuaJIT state. Anomaly bootstrap remains explicit until required engine bindings exist.
    pub scripts: ScriptEngine,
    save_store: Option<SaveStore>,
    pub item_grid_index: Option<Arc<ItemGridIndex>>,
    pub elapsed_sec: f32,
    pub running: bool,
    pause_menu: MainMenuController,
    backpack_animations: bool,
    live_options: LiveOptions,
    profile_options: LiveOptions,
    display_selection: (u32, [u32; 2]),
    visibility_scale: f32,
    /// Real server/client session state for the active local player (explicitly distinct
    /// from raw `all.spawn` templates and `AlifeManager.entities` projections).
    client_actor: Option<crate::actor::ClientActor>,
    npc_path_search: xray_formats::ai_graph::AiSearchWorkspace,
    client_items: BTreeMap<u16, xray_script::item::ItemState>,
    script_squads: BTreeMap<u16, squads::ScriptSquadSnapshot>,
    cordon_population: Option<squads::CordonPopulation>,
    item_owner_transform: Option<([f32; 3], [f32; 3], u16, u32)>,
    /// Pending new-game character choices submitted by the original menu scripts.
    pending_new_game_params: Option<NewGameParams>,
    mounts: BTreeMap<u16, mounted::Mount>,
    weapon_economy: u32,
    camera_eye_height: f32,
}

/// Parameters transferred from the original Anomaly New Game menu (`character_creation` config).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewGameParams {
    pub character_name: Option<String>,
    pub faction: Option<String>,
    pub start_location: Option<String>,
    pub money: Option<u32>,
    pub difficulty: Option<u32>,
    pub economy: Option<u32>,
    pub story_mode: Option<bool>,
    pub loadout: Vec<String>,
}

/// Parse `configs/plugins/new_game_start_locations.ltx` to resolve a chosen start location
/// into `(level_name, feet_position, level_vertex_id, game_vertex_id)`.
pub fn resolve_start_location_from_vfs(
    vfs: &VirtualFileSystem,
    location_key: &str,
    faction: Option<&str>,
) -> Option<(String, [f32; 3], u32, u16)> {
    let doc = xray_formats::vfs_bridge::load_ltx_tree_from_vfs(
        vfs,
        "configs/plugins/new_game_start_locations.ltx",
        &[],
    )
    .ok()?;
    let x = doc.read_str(location_key, "x")?.parse::<f32>().ok()?;
    let y = doc.read_str(location_key, "y")?.parse::<f32>().ok()?;
    let z = doc.read_str(location_key, "z")?.parse::<f32>().ok()?;
    let lvid = doc
        .read_str(location_key, "lvid")
        .and_then(|s| s.parse::<f32>().ok())
        .map(|v| v.max(0.0) as u32)?;
    let gvid = doc
        .read_str(location_key, "gvid")
        .and_then(|s| s.parse::<f32>().ok())
        .map(|v| v.max(0.0) as u16)?;

    let mut level_name = None;
    if let Some(fac) = faction {
        let sec = format!("{fac}_start_locations");
        if let Some(raw) = doc.read_str(&sec, location_key) {
            level_name = raw
                .split(',')
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
    }
    if level_name.is_none() {
        for sec in doc.sections.keys() {
            if sec.ends_with("_start_locations")
                && let Some(raw) = doc.read_str(sec, location_key)
            {
                level_name = raw
                    .split(',')
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                if level_name.is_some() {
                    break;
                }
            }
        }
    }
    Some((level_name?, [x, y, z], lvid, gvid))
}

impl EngineRuntime {
    /// Initialize full runtime, optionally creating and binding the DirectX 12 renderer
    /// and render graph pipeline bridge.
    pub fn new(
        config: EngineConfig,
        init_renderer: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Self::new_with_preferences(config, init_renderer, None)
    }

    /// Create the window in the saved screen mode before displaying it.
    pub fn new_with_preferences(
        config: EngineConfig,
        init_renderer: bool,
        preferences: Option<&std::path::Path>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let startup = preferences
            .and_then(|path| MenuSettings::load(path, MenuSettings::default()).ok())
            .unwrap_or_default();
        let mut window_config = config.window.clone();
        if startup.resolution != [0, 0] {
            [window_config.width, window_config.height] = startup.resolution;
        }
        let window = EngineWindow::new_with_screen_mode(
            &window_config,
            startup.borderless,
            startup.monitor,
        )?;
        let timer = EngineTimer::new();
        let input = EngineInput::new();
        let camera = FirstPersonCamera::new(window.width(), window.height());
        let mut physics = StalkerController::default();
        physics.sync_from_eye(camera.position);
        let camera_eye_height = physics.active_eye_height();

        let (renderer, render_bridge) = if init_renderer {
            let mut r = Dx12Renderer::new(1)?;
            r.attach_window_with_frame_latency(
                window.hwnd(),
                window.width(),
                window.height(),
                config.window.visible,
            )?;
            let rb = RenderBridge::new(&mut r, RenderBridgeConfig::default())?;
            (Some(r), Some(rb))
        } else {
            (None, None)
        };

        let audio = AudioManager::new(AudioManagerConfig {
            prefer_hardware_output: init_renderer && config.window.visible,
            ..Default::default()
        });
        let pause_menu = MainMenuController::default();
        let mut scripts = ScriptEngine::new()?;
        scripts.attach_main_menu(&pause_menu.service);

        Ok(Self {
            config,
            window,
            timer,
            input,
            camera,
            physics,
            renderer,
            render_bridge,
            audio,
            hud: HudOverlayState::default(),
            hud_weapon: HudWeaponController::default(),
            inventory: InventoryManager::new_starter(),
            pda: PdaManager::new(),
            level_transition: LevelTransitionManager::default(),
            network: None,
            world: None,
            alife: None,
            vfs: None,
            scripts,
            save_store: None,
            item_grid_index: None,
            elapsed_sec: 0.0,
            running: true,
            pause_menu,
            backpack_animations: true,
            live_options: LiveOptions::default(),
            profile_options: LiveOptions::default(),
            display_selection: (startup.monitor, startup.resolution),
            visibility_scale: 1.0,
            client_actor: None,
            npc_path_search: xray_formats::ai_graph::AiSearchWorkspace::default(),
            client_items: BTreeMap::new(),
            script_squads: BTreeMap::new(),
            cordon_population: None,
            item_owner_transform: None,
            pending_new_game_params: None,
            mounts: BTreeMap::new(),
            weapon_economy: 1,
            camera_eye_height,
        })
    }

    /// Attach a shared [`VirtualFileSystem`] for on-demand dynamic model/texture/audio streaming.
    pub fn attach_vfs(&mut self, vfs: Arc<VirtualFileSystem>) {
        self.attach_title_vfs(Arc::clone(&vfs));
        self.load_gameplay_assets(&vfs);
    }

    /// Execute a Lua chunk in the persistent runtime owned by this engine session.
    pub fn execute_script(&mut self, source: &[u8], source_name: &str) -> Result<(), ScriptError> {
        self.refresh_script_squads();
        self.with_world_squads(|scripts| scripts.execute(source, source_name))
    }

    /// Read and execute a Lua script from the currently attached game VFS.
    pub fn execute_script_file(&mut self, virtual_path: &str) -> Result<(), ScriptError> {
        self.refresh_script_squads();
        self.with_world_squads(|scripts| scripts.execute_vfs_file(virtual_path))
    }

    /// Run the stock Anomaly Lua bootstrap against the attached game VFS.
    ///
    /// This is explicit because the bootstrap still reports the first C++ gameplay export that
    /// the Rust runtime has not ported. Startup console settings successfully reached before
    /// that point are applied to the renderer bridge.
    pub fn bootstrap_anomaly_scripts(
        &mut self,
        command_line: &str,
    ) -> Result<AnomalyBootstrapReport, ScriptError> {
        self.scripts
            .set_viewport(self.window.width(), self.window.height());
        let result = self.scripts.bootstrap_anomaly(command_line);
        self.apply_script_console()?;
        result
    }

    fn apply_script_console(&mut self) -> Result<(), ScriptError> {
        use xray_script::EngineCommand;
        let commands = self.scripts.take_engine_commands();
        if let Some(bridge) = &mut self.render_bridge {
            bridge.set_clear_models_on_unload(self.scripts.clear_models_on_unload());
        }
        for command in commands {
            let mut options = self.pause_menu.settings();
            let video_option = match command {
                EngineCommand::FieldOfView(value) => {
                    options.fov = value;
                    true
                }
                EngineCommand::HudFieldOfView(value) => {
                    options.hud_fov = value;
                    true
                }
                EngineCommand::Vsync(value) => {
                    options.vsync = value;
                    true
                }
                EngineCommand::FrameLimit(value) => {
                    options.live.frame_limit = value;
                    true
                }
                EngineCommand::ScreenMode(value) => {
                    options.borderless = value;
                    true
                }
                EngineCommand::Resolution(value) => {
                    options.resolution = value;
                    true
                }
                _ => false,
            };
            if video_option {
                self.apply_menu_settings(options)
                    .map_err(|error| ScriptError {
                        source: "video options".into(),
                        message: error.to_string(),
                    })?;
                self.pause_menu.set_stock_settings(options);
                continue;
            }
            if let EngineCommand::SaveSettings = command {
                self.pause_menu
                    .save_stock_settings()
                    .map_err(|error| ScriptError {
                        source: "cfg_save".into(),
                        message: error.to_string(),
                    })?;
                continue;
            }
            if let EngineCommand::WeaponDegradation(scale) = command {
                self.inventory.weapon_degradation = scale;
                self.inventory.sync_hud_weapon(&mut self.hud_weapon);
                continue;
            }
            if let EngineCommand::VisibilityScale(scale) = command {
                self.visibility_scale = scale;
                continue;
            }
            if let EngineCommand::MusicVolume(volume) = command {
                self.audio
                    .set_category_volume(xray_audio::AudioCategory::Music, volume);
                continue;
            }
            if let EngineCommand::Quit = command {
                self.running = false;
                continue;
            }
            if let EngineCommand::Disconnect = command {
                self.destroy_session_entities();
                self.world = None;
                self.alife = None;
                self.scripts.set_level_present(false);
                self.scripts.set_alife_active(false);
                self.network = None;
                continue;
            }
            if let EngineCommand::StartSession {
                server_args,
                client_args,
            } = command
            {
                self.handle_start_session_command(&server_args, &client_args)?;
                continue;
            }
            if let EngineCommand::MainMenu(requested) = command {
                let active = requested.unwrap_or(!self.pause_menu.original_active);
                if active != self.pause_menu.original_active {
                    if active {
                        self.scripts.activate_main_menu_dialog()?;
                        self.pause_menu.close();
                        self.pause_menu.original_active = true;
                        self.audio.set_gameplay_paused(true);
                        self.sync_cursor();
                    } else {
                        self.close_original_main_menu()?;
                    }
                }
                continue;
            }
            let Some(bridge) = &mut self.render_bridge else {
                continue;
            };
            let mut scene = bridge.scene_settings();
            match command {
                EngineCommand::Sun(on) => scene.sunlight = on,
                EngineCommand::VolumetricShafts(on) => scene.volumetric_shafts = on,
                EngineCommand::TextureLod(lod) => bridge.configure_texture_lod(lod),
                EngineCommand::GrassRadius(radius) => scene.grass_radius = radius,
                EngineCommand::GrassDensity(density) => scene.grass_density = density,
                EngineCommand::GeometryLod(lod) => scene.geometry_lod = lod,
                EngineCommand::VisibilityScale(_) | EngineCommand::WeaponDegradation(_) => {
                    unreachable!()
                }
                EngineCommand::MusicVolume(_)
                | EngineCommand::FieldOfView(_)
                | EngineCommand::HudFieldOfView(_)
                | EngineCommand::Vsync(_)
                | EngineCommand::FrameLimit(_)
                | EngineCommand::ScreenMode(_)
                | EngineCommand::Resolution(_)
                | EngineCommand::SaveSettings => unreachable!(),
                EngineCommand::Quit => unreachable!(),
                EngineCommand::Disconnect => unreachable!(),
                EngineCommand::StartSession { .. } => unreachable!(),
                EngineCommand::MainMenu(_) => unreachable!(),
            }
            bridge.set_scene_settings(scene);
        }
        Ok(())
    }

    /// Configure the writable `appdata/savedgames` destination resolved from `fsgame.ltx`.
    pub fn set_save_directory(&mut self, directory: impl Into<std::path::PathBuf>) {
        let directory = directory.into();
        self.scripts.set_save_directory(directory.clone());
        self.save_store = Some(SaveStore::new(directory));
    }

    /// Serialize the current live world and player inventory to a native SCOP/SCOC pair.
    pub fn save_game(&mut self, name: &str) -> std::io::Result<SavePaths> {
        if let Some(manager) = self.alife.as_mut() {
            manager.actor_stats = self.inventory.actor_stats.clone();
            manager.set_host_camera_transform(
                self.physics.feet_position,
                self.camera.yaw,
                self.camera.pitch,
                self.physics.velocity,
            );
        }
        self.sync_item_views().map_err(std::io::Error::other)?;
        let store = self.save_store.as_ref().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "save directory is not configured",
            )
        })?;
        let manager = self.alife.as_mut().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotConnected, "no active game to save")
        })?;
        let world_weather = self.world.as_ref().map(|world| &world.weather);
        let scop = manager
            .export_to_scop(world_weather)
            .to_bytes()
            .map_err(|error| {
                std::io::Error::other(format!("could not encode SCOP save: {error}"))
            })?;
        let mut companion = self.inventory.export_to_scoc();
        companion.root.set_str(
            "weapon_economy",
            xray_formats::scoc::ScocValue::int(i64::from(self.weapon_economy)),
        );
        companion.root.set_str(
            "active_slot",
            xray_formats::scoc::ScocValue::int(i64::from(self.hud_weapon.active_slot)),
        );
        let scoc = companion.to_bytes().map_err(|error| {
            std::io::Error::other(format!("could not encode SCOC save: {error}"))
        })?;
        store.write_pair(name, &scop, &scoc)
    }

    /// Attach the assets and preferences needed before showing the title menu.
    pub fn attach_title_vfs(&mut self, vfs: Arc<VirtualFileSystem>) {
        self.scripts.attach_vfs(Arc::clone(&vfs));
        if self
            .vfs
            .as_ref()
            .is_none_or(|mounted| !Arc::ptr_eq(mounted, &vfs))
        {
            self.hud_weapon.reset_backpack_assets();
        }
        if let Ok(profile) = vfs.read_to_string_lossy("user.ltx") {
            if let Some(bridge) = &mut self.render_bridge {
                bridge.load_render_profile(&profile);
            }
            self.profile_options = LiveOptions::default();
            for line in profile.lines() {
                let mut args = line.split_whitespace();
                let (Some(command), Some(value)) = (args.next(), args.next()) else {
                    continue;
                };
                if command.eq_ignore_ascii_case("snd_volume_music")
                    && let Ok(volume) = value.parse::<f32>()
                    && (0.0..=1.0).contains(&volume)
                {
                    self.scripts.set_music_volume(volume);
                    self.audio
                        .set_category_volume(xray_audio::AudioCategory::Music, volume);
                }
                self.profile_options.read(command, value);
                let Ok(value) = value.parse::<f32>() else {
                    continue;
                };
                match command {
                    "fov" if (5.0..180.0).contains(&value) => {
                        self.camera.fov_deg = value;
                        self.hud_weapon.base_world_fov_deg = value;
                    }
                    "hud_fov" if (0.1..=1.0).contains(&value) => {
                        self.hud_weapon.base_hud_fov_factor = value;
                    }
                    "rs_vis_distance" if (0.4..=1.5).contains(&value) => {
                        self.visibility_scale = value;
                    }
                    "head_bob_factor" if (0.0..=2.0).contains(&value) => {
                        self.hud_weapon.set_head_bob_factor(value);
                    }
                    _ => {}
                }
            }
        }
        self.pause_menu.reset_layouts();
        if let Some(bridge) = &mut self.render_bridge {
            bridge.reset_pause_fonts();
            bridge.load_ui_cursor(&vfs);
        }
        self.inventory.load_item_picker_default(&vfs);
        self.item_grid_index = None;
        self.audio.attach_vfs(Arc::clone(&vfs));
        self.pda.invalidate_map_cache();
        self.level_transition.invalidate_vfs_cache();
        self.vfs = Some(vfs);
    }

    fn load_gameplay_assets(&mut self, vfs: &VirtualFileSystem) {
        self.scripts.ensure_relations(vfs);
        self.hud_weapon.particles.load(vfs);
        self.inventory.load_ui_layouts(vfs);
        let mut grid_index = ItemGridIndex::load_from_vfs(vfs);
        self.inventory.resolve_inventory_icons(&mut grid_index);
        let grid_index = Arc::new(grid_index);
        self.inventory.set_grid_index(Arc::clone(&grid_index));
        self.inventory
            .fit_bag_to_viewport(self.window.width(), self.window.height());
        self.item_grid_index = Some(grid_index);
        self.pda.ensure_world_maps_loaded(vfs);
        self.level_transition.ensure_game_levels_loaded(vfs);
    }

    /// Load rewrite-owned preferences after establishing the installed Anomaly defaults.
    pub fn load_extras_preferences(&mut self, path: std::path::PathBuf) {
        self.scripts
            .set_binding_profile(path.with_file_name("bindings.ltx"));
        let defaults = MenuSettings {
            extras: Extras {
                backpack_animations: true,
                item_picker: self.inventory.item_picker_enabled(),
                menu_mouse_acceleration: false,
                menu_mouse_smoothing: false,
            },
            fov: self.hud_weapon.base_world_fov_deg,
            hud_fov: self.hud_weapon.base_hud_fov_factor,
            visibility_scale: self.visibility_scale,
            vsync: self.config.vsync,
            scene: self
                .render_bridge
                .as_ref()
                .map(RenderBridge::scene_settings)
                .unwrap_or_default(),
            live: self.profile_options,
            ..Default::default()
        };
        let settings = self.pause_menu.configure(defaults, Some(path));
        if self.world.is_none()
            && let Some(bridge) = &mut self.render_bridge
        {
            bridge.configure_texture_lod(settings.live.texture_lod);
        }
        if let Err(error) = self.apply_menu_settings(settings) {
            eprintln!("[options] Could not apply saved settings: {error}");
            let _ = self.apply_menu_settings(defaults);
            self.pause_menu
                .sync_screen_mode(self.window.is_borderless());
        }
    }

    fn apply_menu_settings(&mut self, settings: MenuSettings) -> windows::core::Result<()> {
        if self.config.window.visible {
            let selection = (settings.monitor, settings.resolution);
            if self.display_selection != selection {
                let size = if settings.resolution == [0, 0] {
                    [self.config.window.width, self.config.window.height]
                } else {
                    settings.resolution
                };
                self.window
                    .apply_display(settings.borderless, settings.monitor, size)?;
                self.display_selection = selection;
                self.inventory
                    .fit_bag_to_viewport(self.window.width(), self.window.height());
            } else if self.window.is_borderless() != settings.borderless {
                self.window.toggle_fullscreen()?;
                self.inventory
                    .fit_bag_to_viewport(self.window.width(), self.window.height());
            }
        }
        self.backpack_animations = settings.extras.backpack_animations;
        self.inventory
            .set_item_picker_enabled(settings.extras.item_picker);
        self.camera.fov_deg = settings.fov;
        self.hud_weapon.base_world_fov_deg = settings.fov;
        self.hud_weapon.base_hud_fov_factor = settings.hud_fov;
        self.visibility_scale = settings.visibility_scale;
        self.config.vsync = settings.vsync;
        self.live_options = settings.live;
        self.input
            .set_sensitivity(settings.live.mouse_sensitivity / 50.0);
        self.inventory.set_hud_visible(settings.live.draw_hud);
        self.hud_weapon
            .set_head_bob_factor(settings.live.head_bob.unwrap_or(1.0));
        if let Some(bridge) = &mut self.render_bridge {
            bridge.set_scene_settings(settings.scene);
            bridge.set_hud_visibility(settings.live.draw_hud, settings.live.draw_weapon);
            bridge.set_geometry_optimization(
                settings.live.static_optimization,
                settings.live.dynamic_optimization,
                settings.live.optimize_shadows,
            );
        }
        self.audio.set_category_volume(
            xray_audio::AudioCategory::Ambient,
            settings.live.ambient_volume,
        );
        self.audio.set_wind_enabled(settings.live.wind_sound);
        self.audio.set_master_volume(settings.master_volume);
        Ok(())
    }

    fn sync_cursor(&mut self) {
        let drawn = self
            .render_bridge
            .as_ref()
            .is_some_and(|bridge| bridge.ui_cursor_drawn);
        let mode = if self.level_transition.is_loading() {
            CursorMode::Hidden
        } else if self.pause_menu.original_active {
            CursorMode::System
        } else if self.pause_menu.is_open() {
            CursorMode::Menu {
                drawn,
                acceleration: self.pause_menu.settings().extras.menu_mouse_acceleration,
            }
        } else if !self.hud_weapon.backpack_blocks_input()
            && (self.inventory.is_modal_open()
                || self.pda.open
                || self.level_transition.is_modal_open())
        {
            if drawn {
                CursorMode::Drawn
            } else {
                CursorMode::System
            }
        } else {
            CursorMode::Captured
        };
        self.window.set_cursor_mode(mode, &mut self.input);
    }

    fn render_pause_menu(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let (Some(renderer), Some(bridge)) = (&mut self.renderer, &mut self.render_bridge) {
            let draws = self.scripts.collect_ui_draws()?;
            renderer.begin_frame()?;
            let cursor = self
                .pause_menu
                .pointer_position(self.input.mouse_position());
            bridge.render_pause_menu(
                renderer,
                &self.pause_menu,
                self.vfs.as_deref(),
                self.network.is_none(),
                cursor,
            )?;
            bridge.render_script_ui(renderer, self.vfs.as_deref(), &draws)?;
            renderer.end_frame(self.config.vsync)?;
        }
        self.sync_cursor();
        Ok(())
    }

    /// Open the title menu before any level has been started.
    pub fn show_main_menu(&mut self) {
        self.pause_menu.open_title();
        self.pause_menu.refresh_saves(self.vfs.as_deref());
        self.audio.set_gameplay_paused(true);
        self.sync_cursor();
    }

    /// Start the original script dialog; failures remain visible to the caller.
    pub fn show_original_main_menu(
        &mut self,
        command_line: &str,
    ) -> Result<AnomalyBootstrapReport, ScriptError> {
        self.scripts.set_console_option("renderer", "renderer_dx12");
        self.scripts.set_console_option(
            "vid_mode",
            &format!("{}x{}", self.window.width(), self.window.height()),
        );
        self.scripts.set_console_option(
            "rs_screenmode",
            if self.window.is_borderless() {
                "borderless"
            } else {
                "windowed"
            },
        );
        self.scripts
            .set_console_option("fov", &self.hud_weapon.base_world_fov_deg.to_string());
        self.scripts
            .set_console_option("hud_fov", &self.hud_weapon.base_hud_fov_factor.to_string());
        let report = self.bootstrap_anomaly_scripts(command_line)?;
        let mut resolutions: Vec<_> = crate::window::Monitor::available()
            .iter()
            .flat_map(crate::window::Monitor::resolutions)
            .collect();
        resolutions.push([self.window.width(), self.window.height()]);
        resolutions.sort_unstable();
        resolutions.dedup();
        let resolutions = resolutions
            .iter()
            .map(|[width, height]| format!("{width}x{height}"))
            .collect::<Vec<_>>()
            .join(",");
        let display = format!("function game.get_resolutions() return {resolutions:?} end");
        self.scripts
            .execute(display.as_bytes(), "@xray/display_modes.lua")?;
        self.scripts.activate_main_menu_dialog()?;
        self.pause_menu.close();
        self.pause_menu.original_active = true;
        self.audio.set_gameplay_paused(true);
        self.sync_cursor();
        self.apply_script_console()?;
        Ok(report)
    }

    pub fn close_original_main_menu(&mut self) -> Result<(), ScriptError> {
        self.scripts.deactivate_main_menu_dialog()?;
        self.pause_menu.original_active = false;
        self.audio.set_gameplay_paused(false);
        self.sync_cursor();
        Ok(())
    }

    pub fn client_actor(&self) -> Option<&crate::actor::ClientActor> {
        self.client_actor.as_ref()
    }

    pub fn set_pending_new_game_params(&mut self, params: NewGameParams) {
        self.pending_new_game_params = Some(params);
    }

    /// Read character-creation parameters persisted by the original Anomaly menu in `axr_options.ltx`.
    fn read_new_game_params_from_vfs(&self, vfs: &VirtualFileSystem) -> Option<NewGameParams> {
        let doc =
            xray_formats::vfs_bridge::load_ltx_tree_from_vfs(vfs, "configs/axr_options.ltx", &[])
                .ok()?;
        let sect = "character_creation";
        let get = |key: &str| {
            doc.read_str(sect, key)
                .map(|s| s.trim().trim_matches('"').to_string())
                .filter(|s| !s.is_empty())
        };
        let params = NewGameParams {
            character_name: get("new_game_character_name").map(|s| s.replace('_', " ")),
            faction: get("new_game_faction"),
            start_location: get("new_game_map"),
            money: get("new_game_money").and_then(|s| s.parse::<u32>().ok()),
            difficulty: get("new_game_difficulty").and_then(|s| s.parse::<u32>().ok()),
            economy: get("new_game_economy").and_then(|s| s.parse::<u32>().ok()),
            story_mode: get("new_game_story_mode").map(|s| s == "true" || s == "1"),
            loadout: get("new_game_loadout")
                .map(|s| {
                    s.split(',')
                        .map(str::trim)
                        .filter(|p| !p.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        };
        if params.character_name.is_some()
            || params.faction.is_some()
            || params.start_location.is_some()
            || params.money.is_some()
            || !params.loadout.is_empty()
        {
            Some(params)
        } else {
            None
        }
    }

    fn community_index_for_faction(faction: &str) -> i32 {
        match faction {
            "stalker" | "actor_stalker" => 0,
            "bandit" | "actor_bandit" => 1,
            "csky" | "actor_csky" => 2,
            "dolg" | "actor_dolg" => 3,
            "freedom" | "actor_freedom" => 4,
            "killer" | "actor_killer" => 5,
            "army" | "actor_army" => 6,
            "ecolog" | "actor_ecolog" => 7,
            "monolith" | "actor_monolith" => 8,
            "renegade" | "actor_renegade" => 9,
            "greh" | "actor_greh" => 10,
            "isg" | "actor_isg" => 11,
            "zombied" | "actor_zombied" => 12,
            _ => 0,
        }
    }

    /// Construct the real client/server actor pair via the Factory when available,
    /// instantiate from the retained `all.spawn` template (starting in `fake_start`
    /// for a new game), register into `AlifeManager`, and attach the initial weapon item.
    fn establish_session_actor(
        &mut self,
        alife: &mut AlifeManager,
        is_new_game: bool,
        params: Option<&NewGameParams>,
    ) {
        let script_clsid = self.scripts.script_clsid_index("S_ACTOR").unwrap_or(-1);
        if is_new_game {
            alife.set_can_register_objects(false);
            if alife.server_actor().is_none()
                && let Err(err) =
                    alife.instantiate_new_game_actor_from_archive(*b"S_ACTOR ", script_clsid)
            {
                eprintln!("[session] Could not instantiate stock actor from all.spawn: {err}");
            }
            if let Some(p) = params {
                let updated_scop = if let Some(srv) = alife.server_actor_mut() {
                    let community = p.faction.as_deref().map(Self::community_index_for_faction);
                    srv.apply_character_creation(p.character_name.as_deref(), community, p.money);
                    srv.to_scop_entity()
                } else {
                    None
                };
                if let Some(scop) = updated_scop
                    && let Some(ent) = alife.entities.get_mut(&0)
                {
                    ent.source_scop = Some(scop);
                }
            }
            alife.finalize_new_game_registration();
        } else if alife.server_actor().is_none()
            && let Some(actor_ent) = alife
                .entities
                .values()
                .find(|e| matches!(e.role, EntityRole::LocalHostActor))
                .and_then(|e| e.source_scop.as_ref())
            && let Ok(mut srv) =
                crate::actor::ServerActor::from_scop_entity(actor_ent, *b"S_ACTOR ", script_clsid)
        {
            let _ = srv.on_before_register();
            let _ = srv.on_register();
            alife.host_actor_id = Some(srv.id);
            let _ = alife.register_entity_if_missing_server_actor(srv);
        }

        // Mirror Lua factory objects when `class_registrator` has registered `S_ACTOR`.
        if let Some(srv) = alife.server_actor()
            && self.scripts.has_factory_class("S_ACTOR")
        {
            let _ = self.scripts.destroy_server_object(srv.id);
            let _ = self.scripts.destroy_client_object(srv.id);
            if self
                .scripts
                .create_server_object("S_ACTOR", &srv.section, srv.id)
                .is_ok()
            {
                let _ = self.scripts.sync_server_object(
                    srv.id,
                    srv.id,
                    srv.parent_id,
                    srv.script_clsid,
                    &srv.name,
                    srv.position,
                    srv.angle,
                );
            }
            let _ = self.scripts.create_client_object("S_ACTOR", srv.id);
        }

        if let Some(srv) = alife.server_actor_mut() {
            let mut client = crate::actor::ClientActor::construct(srv.clsid, srv.script_clsid);
            if client
                .net_spawn(srv, true, true, self.physics.active_eye_height())
                .is_ok()
            {
                if let Some(p) = params {
                    if let Some(name) = &p.character_name {
                        alife.actor_stats.actor_name = name.clone();
                    }
                    if let Some(fac) = &p.faction {
                        alife.actor_stats.community_index = Self::community_index_for_faction(fac);
                    }
                    if let Some(money) = p.money {
                        alife.actor_stats.money = money;
                        client.money = money;
                    }
                }
                // net_spawn updates the server actor. Perception reads the live
                // entity, which may still carry the offline flag from all.spawn.
                if let Some(entity) = alife.entities.get_mut(&client.id) {
                    entity.online = client.spawned;
                }
                self.client_actor = Some(client);
            }
        }
    }

    /// Destroy active Lua and Rust server/client actor & weapon objects cleanly.
    pub fn destroy_session_entities(&mut self) {
        self.clear_level_clients();
        self.retire_script_squads();
        self.mounts.clear();
        self.hud_weapon.mounted = None;
        self.scripts.clear_weapon_edits();
        let mut item_ids = Vec::new();
        let mut actor_id = None;
        if let Some(alife) = self.alife.as_ref() {
            item_ids.extend(alife.server_items().keys().copied());
            actor_id = alife.server_actor().map(|a| a.id);
        }
        if let Some(mut client) = self.client_actor.take() {
            let srv = self.alife.as_mut().and_then(|a| a.server_actor_mut());
            let _ = client.net_destroy(srv);
        }
        for (id, _) in std::mem::take(&mut self.client_items) {
            if self.scripts.has_factory_class("S_ACTOR")
                && let Err(error) = self.scripts.retire_item(id)
            {
                eprintln!("[session] {error}");
            }
        }
        self.item_owner_transform = None;
        self.hud_weapon.inventory_bound = false;
        self.inventory.clear_session_items();
        for id in item_ids {
            if let Some(alife) = self.alife.as_mut() {
                let _ = alife.unregister_server_item(id, self.timer.total_time() as u32);
            }
        }
        if let Some(id) = actor_id {
            let _ = self.scripts.destroy_client_object(id);
            let _ = self.scripts.destroy_server_object(id);
            if let Some(alife) = self.alife.as_mut() {
                let _ = alife.unregister_server_actor(self.timer.total_time() as u32);
            }
        }
    }

    /// Handle `start server(<args>) client(<args>)` emitted by the original Anomaly main menu.
    fn handle_start_session_command(
        &mut self,
        server_args: &str,
        _client_args: &str,
    ) -> Result<(), ScriptError> {
        let parts: Vec<&str> = server_args.split('/').collect();
        let spawn_or_save = parts.first().copied().unwrap_or("all");
        let is_new = parts.iter().any(|p| p.eq_ignore_ascii_case("new"));
        let Some(vfs) = self.vfs.clone() else {
            return Err(ScriptError {
                source: "start".into(),
                message: "no VFS attached to start game session".into(),
            });
        };
        if is_new {
            if let Some(params) = self.read_new_game_params_from_vfs(&vfs) {
                self.pending_new_game_params = Some(params);
            }
            let target_level = self
                .pending_new_game_params
                .as_ref()
                .and_then(|p| p.start_location.as_deref())
                .and_then(|loc| {
                    let fac = self
                        .pending_new_game_params
                        .as_ref()
                        .and_then(|p| p.faction.as_deref());
                    resolve_start_location_from_vfs(&vfs, loc, fac)
                        .map(|(lvl, _, _, _)| resolve_level_vfs_dir(Some(&vfs), &lvl))
                });
            eprintln!(
                "[session] Starting new game via original console command: server({server_args}) -> level {:?}",
                target_level
            );
            if let Err(err) = self.start_game_from_vfs(&vfs, target_level, None) {
                return Err(ScriptError {
                    source: "start".into(),
                    message: format!("failed to start new game ({spawn_or_save}): {err}"),
                });
            }
        } else {
            let save_path = format!("savedgames/{spawn_or_save}.scop");
            if let Err(err) = self.start_game_from_vfs(&vfs, None, Some(&save_path)) {
                return Err(ScriptError {
                    source: "start".into(),
                    message: format!("failed to load save ({save_path}): {err}"),
                });
            }
            if self.pause_menu.original_active {
                self.close_original_main_menu()?;
            }
        }
        Ok(())
    }

    /// Shared level and save entry point for the launcher and title menu.
    pub fn start_game_from_vfs(
        &mut self,
        vfs: &VirtualFileSystem,
        level: Option<String>,
        save: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.window
            .set_cursor_mode(CursorMode::Hidden, &mut self.input);
        let result = self.start_game_with_loading_screen(vfs, level, save);
        self.sync_cursor();
        self.timer.skip_frame();
        if self.running { result } else { Ok(()) }
    }

    fn start_game_with_loading_screen(
        &mut self,
        vfs: &VirtualFileSystem,
        level: Option<String>,
        save: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::loading_screen::{LoadStage, LoadingScreen};

        let mut loading = self.renderer.is_some().then(LoadingScreen::default);
        self.present_loading(vfs, loading.as_mut(), LoadStage::ReadSave)?;
        let is_new_game = save.is_none();
        let params = if is_new_game {
            self.pending_new_game_params
                .take()
                .or_else(|| self.read_new_game_params_from_vfs(vfs))
        } else {
            None
        };
        let mut alife = if let Some(path) = save {
            AlifeManager::load_from_vfs(vfs, path)?
        } else {
            AlifeManager::load_new_game_spawn_context(vfs, "all")?
        };
        // Cleanly tear down any prior session only after the replacement archive/save succeeded.
        if self.client_actor.is_some() || self.alife.is_some() {
            self.destroy_session_entities();
        }
        self.weapon_economy = params
            .as_ref()
            .and_then(|p| p.economy)
            .filter(|n| (1..=3).contains(n))
            .unwrap_or(1);
        self.present_loading(vfs, loading.as_mut(), LoadStage::ResolveLevel)?;
        if save.is_some() {
            alife.restore_game_graph(vfs);
        } else {
            // Original Anomaly flow: actor is created in `fake_start` (gvid 5303 / lvid 315),
            // then `ui_mm_faction_select.script` resolves `new_game_start_locations.ltx` and
            // transitions to the selected start level via ChangeLevel.
            self.establish_session_actor(&mut alife, true, params.as_ref());
        }
        let mut start_override: Option<(String, [f32; 3], u32, u16)> = None;
        if let Some(p) = params.as_ref()
            && let Some(loc) = p.start_location.as_deref()
        {
            start_override = resolve_start_location_from_vfs(vfs, loc, p.faction.as_deref());
        } else if is_new_game && level.is_none() {
            // Default stock story start location from `configs/plugins/new_game_start_locations.ltx`
            // (never hardcoded Cordon coordinates).
            start_override =
                resolve_start_location_from_vfs(vfs, "rookie_village", Some("stalker"));
        }
        if let Some((ref dest_level, dest_pos, dest_lvid, dest_gvid)) = start_override {
            let allow_override = level.as_deref().is_none_or(|explicit| {
                canonical_level_name(explicit) == canonical_level_name(dest_level)
            });
            if allow_override {
                alife.move_actor_graph_vertex(dest_gvid, dest_lvid);
                if let (Some(srv), Some(client)) =
                    (alife.server_actor_mut(), self.client_actor.as_mut())
                {
                    client.reposition_for_level_change(
                        srv,
                        dest_pos,
                        srv.angle,
                        dest_gvid,
                        dest_lvid,
                        self.physics.active_eye_height(),
                    );
                }
                if let Some(actor_id) = alife.host_actor_id
                    && let Some(ent) = alife.entities.get_mut(&actor_id)
                {
                    ent.position = dest_pos;
                    ent.game_vertex_id = dest_gvid;
                    ent.level_vertex_id = dest_lvid;
                }
                if let Some(srv) = alife.server_actor()
                    && self.scripts.has_factory_class("S_ACTOR")
                {
                    let _ = self.scripts.sync_server_object(
                        srv.id,
                        srv.id,
                        srv.parent_id,
                        srv.script_clsid,
                        &srv.name,
                        srv.position,
                        srv.angle,
                    );
                }
                if let Some(actor_id) = alife.host_actor_id {
                    alife.reposition_server_items_for_parent(actor_id, dest_pos);
                }
                alife.actor_stats.position = dest_pos;
                alife.level_name = dest_level.clone();
            }
        }
        let level_dir = level.unwrap_or_else(|| {
            let level = alife.level_name.as_str();
            let level = if level.is_empty() || level == "fake_start" {
                alife
                    .graph_and_quests
                    .graph_mappings
                    .iter()
                    .find(|mapping| !mapping.level_name.is_empty())
                    .map_or("l01_escape", |mapping| mapping.level_name.as_str())
            } else {
                level
            };
            resolve_level_vfs_dir(Some(vfs), level)
        });
        if let Some(screen) = &mut loading {
            screen.set_level(vfs, &level_dir, self.inventory.ui_language());
        }
        let config = LevelLoadConfig {
            level_dir,
            ..Default::default()
        };
        eprintln!("[engine] Loading level from VFS: {}", config.level_dir);
        self.load_world(vfs, &config, save, alife, loading.as_mut())?;
        self.present_loading(vfs, loading.as_mut(), LoadStage::Ready)?;
        if self.renderer.is_some() && self.render_bridge.is_some() && self.world.is_some() {
            eprintln!("[engine] Level loaded and synced to GPU successfully");
        } else {
            eprintln!("[engine] Level loaded without GPU synchronization");
        }
        self.pause_menu.close();
        self.audio.set_gameplay_paused(false);
        Ok(())
    }

    fn present_loading(
        &mut self,
        vfs: &VirtualFileSystem,
        screen: Option<&mut crate::loading_screen::LoadingScreen>,
        stage: crate::loading_screen::LoadStage,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let (Some(screen), Some(renderer)) = (screen, &mut self.renderer) else {
            return Ok(());
        };
        if !self.window.poll_events(&mut self.input) {
            self.running = false;
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
        }
        let (width, height) = (self.window.width(), self.window.height());
        if (renderer.width, renderer.height) != (width, height) {
            renderer.resize(width, height)?;
            self.camera.resize(width, height);
            self.inventory.fit_bag_to_viewport(width, height);
        }
        renderer.begin_frame()?;
        screen.draw(renderer, vfs, stage)?;
        renderer.end_frame(self.config.vsync)?;
        Ok(())
    }

    /// Hydrate player inventory & `item_remaining_uses` from a host/player `.scoc` file.
    pub fn attach_host_scoc(&mut self, scoc: &ScocFile) {
        self.inventory.load_from_scoc(scoc);
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        if let Some(eco) = scoc
            .root
            .get_str("weapon_economy")
            .and_then(|v| v.as_i64())
            .filter(|n| (1..=3).contains(n))
        {
            self.weapon_economy = eco as u32;
        }
        if let Some(slot) = scoc.root.get_str("active_slot").and_then(|v| v.as_i64())
            && (1..=self.hud_weapon.slots.len() as i64).contains(&slot)
        {
            self.hud_weapon.active_slot = slot as u8;
        }
    }

    /// Attach a peer-to-peer co-op multiplayer session.
    pub fn attach_network(&mut self, session: NetworkSession) {
        self.network = Some(session);
    }

    // A successful level switch keeps server entities, but client userdata
    // retained by scripts from the source level must never become live again.
    fn rebind_level_clients(&mut self) -> Result<(), ScriptError> {
        self.clear_level_clients();
        if !self.scripts.has_factory_class("S_ACTOR") {
            return Ok(());
        }
        if let Some(actor) = self.client_actor.as_ref().filter(|a| a.spawned) {
            self.scripts.destroy_client_object(actor.id)?;
            self.scripts.create_client_object("S_ACTOR", actor.id)?;
            self.item_owner_transform = None;
        }
        for (&id, item) in &self.client_items {
            if !self
                .alife
                .as_ref()
                .is_some_and(|m| m.server_item(id).is_some_and(|i| i.online))
            {
                continue;
            }
            self.scripts.destroy_client_object(id)?;
            let class = std::str::from_utf8(&item.class)
                .expect("ASCII CLSID")
                .trim_end();
            self.scripts.create_client_object(class, id)?;
            self.scripts.publish_item(item, false, "")?;
        }
        Ok(())
    }

    /// Attach a streamed level world bundle.
    pub fn attach_world(&mut self, world: LoadedWorld) {
        let lvl = canonical_level_name(&world.level_dir);
        self.set_world(world);
        self.level_transition.discover_changers_with_vfs(
            &lvl,
            self.world.as_ref(),
            self.alife.as_ref(),
            self.vfs.as_deref(),
        );
    }

    fn set_world(&mut self, mut world: LoadedWorld) {
        self.clear_level_clients();
        if let Some(manager) = &mut self.alife {
            manager.set_spatial_level(&world.level_dir, world.level_ai.is_some());
        }
        self.hud_weapon.reset_locomotion();
        if let Some(alife) = &self.alife {
            world.weather.apply_scop_weather(&alife.weather_snapshot);
        }
        if let Some(rb) = &mut self.render_bridge {
            rb.invalidate_world();
        }
        self.audio
            .set_occlusion_mesh(world.sound_occlusion.clone().map(Arc::new));
        self.world = Some(world);
        self.scripts.set_level_present(true);
    }

    fn update_actor_camera(&mut self, dt: f32) {
        // CActor::cam_Update interpolates eye height separately from the active collision box.
        let target = self.physics.active_eye_height();
        self.camera_eye_height += (target - self.camera_eye_height) * (4.0 * dt).min(1.0);
        let [x, y, z] = self.physics.feet_position;
        self.camera.position = [x, y + self.camera_eye_height, z];
    }

    fn apply_travel_rejection(&mut self) {
        if let Some((feet, angles)) = self.level_transition.take_reject_position() {
            self.physics.feet_position = feet;
            self.physics.velocity = [0.0; 3];
            self.update_actor_camera(0.0);
            if let Some([pitch, yaw]) = angles {
                self.camera.pitch = pitch;
                self.camera.yaw = yaw;
            }
            if let Some(alife) = self.alife.as_mut() {
                alife.set_host_camera_transform(
                    self.physics.feet_position,
                    self.camera.yaw,
                    self.camera.pitch,
                    [0.0; 3],
                );
            }
        }
    }

    fn render_world_frame(&mut self, dt: f32) -> Result<(), Box<dyn std::error::Error>> {
        if let (Some(r), Some(rb)) = (&mut self.renderer, &mut self.render_bridge) {
            let animated_camera = self
                .hud_weapon
                .backpack_camera_offset()
                .map(|offset| self.camera.with_render_offset(&offset))
                .or_else(|| self.hud_weapon.movement_camera(&self.camera));
            rb.queue_ui_cursor(
                (!self.input.is_cursor_locked() && !self.level_transition.is_loading())
                    .then(|| self.input.mouse_position()),
            );
            let draws = self.scripts.collect_ui_draws()?;
            r.begin_frame()?;
            rb.render_frame_with_transition(
                r,
                animated_camera.as_ref().unwrap_or(&self.camera),
                self.world.as_ref(),
                self.alife.as_ref(),
                self.vfs.as_deref(),
                &self.hud,
                Some(&mut self.hud_weapon),
                Some(&self.inventory),
                Some(&mut self.pda),
                Some(&self.level_transition),
                dt,
                self.elapsed_sec,
            )?;
            rb.render_script_ui(r, self.vfs.as_deref(), &draws)?;
            r.end_frame(self.config.vsync)?;
        }
        self.sync_cursor();
        Ok(())
    }

    fn ensure_combat_catalog(
        alife: &mut AlifeManager,
        vfs: &VirtualFileSystem,
        settings: Option<&xray_core::ltx_loader::OwnedLtxDocument>,
    ) {
        if alife.character_catalog.is_some() {
            return;
        }
        let Some(settings) = settings else {
            eprintln!("[alife] character catalog skipped: item settings not loaded");
            return;
        };
        match crate::alife_manager::characters::CharacterCatalog::load(vfs, settings) {
            Ok(catalog) => alife.character_catalog = Some(Arc::new(catalog)),
            Err(error) => eprintln!("[alife] character catalog: {error}"),
        }
    }

    fn warn_npc_combat_prerequisites_once(
        relations: bool,
        settings: bool,
        world: bool,
        bvh: bool,
    ) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static WARNED: AtomicBool = AtomicBool::new(false);
        if WARNED.swap(true, Ordering::Relaxed) {
            return;
        }
        if !relations {
            eprintln!("[game_loop] step_npc_combat disabled: relations registry missing (load game_relations.ltx via VFS)");
        }
        if !settings {
            eprintln!("[game_loop] step_npc_combat disabled: item/LTX settings not loaded");
        }
        if !world {
            eprintln!("[game_loop] step_npc_combat disabled: loaded world missing");
        }
        if !bvh {
            eprintln!("[game_loop] step_npc_combat disabled: level collision BVH missing");
        }
    }

    /// Attach an ALife simulation manager and synchronize camera, physics, inventory & weather initial state.
    pub fn attach_alife(&mut self, mut alife: AlifeManager) {
        self.clear_level_clients();
        if let Some(world) = &self.world {
            alife.set_spatial_level(&world.level_dir, world.level_ai.is_some());
        }
        if let Some(vfs) = self.vfs.as_deref() {
            Self::ensure_combat_catalog(&mut alife, vfs, self.inventory.item_settings.as_deref());
        }
        self.hud_weapon.inventory_bound = !alife.server_items().is_empty();
        // Hydrate inventory from ALife entities
        self.inventory
            .hydrate_from_alife(&alife, self.item_grid_index.as_deref());
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        if let Some(native) = &self.inventory.native_inventory {
            self.hud_weapon.active_slot = native.active_slot;
        }

        self.inventory.actor_stats = alife.actor_stats.clone();
        if self.backpack_animations
            && let Some(vfs) = &self.vfs
        {
            self.hud_weapon.preload_backpack_sounds(
                vfs,
                self.inventory.actor_stats.community_index,
                &mut self.audio,
            );
        }
        if let (Some(vfs), Some(renderer), Some(bridge)) =
            (&self.vfs, &mut self.renderer, &mut self.render_bridge)
            && let Err(error) = bridge.preload_inventory_art(renderer, &self.inventory, vfs)
        {
            eprintln!("[inventory] Could not preload panel textures: {error}");
        }
        let (mut pos, mut angles, hp) = if let Some(actor) = alife.host_actor() {
            (
                actor.position,
                [actor.angle[0], actor.angle[1]],
                actor.health,
            )
        } else {
            (
                alife.actor_stats.position,
                [alife.actor_stats.angles[0], alife.actor_stats.angles[1]],
                alife.actor_stats.health,
            )
        };

        if let Some(world) = &self.world {
            let current_level = canonical_level_name(&world.level_dir);
            let save_level = canonical_level_name(&alife.level_name);
            let level_mismatch = !save_level.is_empty() && current_level != save_level;
            if level_mismatch {
                eprintln!(
                    "[engine] Savegame level mismatch (save on '{}', running '{}'); relocating actor to level spawn",
                    save_level, current_level
                );
                if let Some((spawn_pos, spawn_ang)) = world.default_actor_spawn() {
                    pos = spawn_pos;
                    angles = [spawn_ang[0], spawn_ang[1]];
                }
            }

            if let Some(cform) = &world.cform {
                let bvh = cform.build_bvh();
                let aabb = bvh.aabb();
                let in_bounds = pos[0] >= aabb.min[0]
                    && pos[0] <= aabb.max[0]
                    && pos[2] >= aabb.min[2]
                    && pos[2] <= aabb.max[2];
                if !in_bounds {
                    eprintln!(
                        "[engine] Actor position {:?} outside level bounds; relocating to level spawn",
                        pos
                    );
                    if let Some((spawn_pos, spawn_ang)) = world.default_actor_spawn() {
                        pos = spawn_pos;
                        angles = [spawn_ang[0], spawn_ang[1]];
                    }
                }
            }
        }

        self.camera.pitch = angles[0];
        self.camera.yaw = angles[1];
        // Start from the server transform. A probe from above the level can land on
        // a roof over this position; the capsule finds its own floor during stepping.
        self.physics.feet_position = pos;
        self.physics.velocity = [0.0; 3];
        self.physics.grounded = false;
        self.physics.ground_normal = [0.0, 1.0, 0.0];
        self.physics.ground_material = None;
        self.camera_eye_height = self.physics.active_eye_height();
        self.camera.position = self.physics.eye_position();
        if let Some(srv) = alife.server_actor_mut() {
            srv.position = self.physics.feet_position;
            srv.angle = [self.camera.pitch, self.camera.yaw, 0.0];
            srv.torso = srv.angle;
        }
        if let Some(client) = self.client_actor.as_mut() {
            client.feet_position = self.physics.feet_position;
            client.eye_height = self.physics.active_eye_height();
            client.pitch = self.camera.pitch;
            client.yaw = self.camera.yaw;
        }

        alife.set_host_camera_transform(
            self.physics.feet_position,
            self.camera.yaw,
            self.camera.pitch,
            self.physics.velocity,
        );
        self.inventory.actor_stats.health = hp.clamp(0.0, 1.0);
        self.hud.health = self.inventory.actor_stats.health.clamp(0.0, 1.0);
        self.hud.stamina = self.inventory.actor_stats.stamina.clamp(0.0, 1.0);
        if let Some(world) = &mut self.world {
            world.weather.apply_scop_weather(&alife.weather_snapshot);
            world.weather.time_factor = alife.time_factor;
        }
        let lvl = self
            .world
            .as_ref()
            .map_or(alife.level_name.as_str(), |world| &world.level_dir);
        let lvl = canonical_level_name(lvl);
        if alife.server_actor().is_none() {
            self.establish_session_actor(&mut alife, false, None);
        }
        self.retire_script_squads();
        self.alife = Some(alife);
        self.scripts.set_alife_active(true);
        self.refresh_level_clients();
        self.level_transition.discover_changers_with_vfs(
            &lvl,
            self.world.as_ref(),
            self.alife.as_ref(),
            self.vfs.as_deref(),
        );
    }

    /// Programmatically start a dynamic level transition and broadcast `PrepareTransition` if networked.
    pub fn initiate_level_transition(
        &mut self,
        target_level: &str,
        spawn_pos: [f32; 3],
        spawn_angles: [f32; 3],
    ) -> bool {
        let local_slot = self.network.as_ref().map_or(0, NetworkSession::local_slot);
        let networked = self
            .network
            .as_ref()
            .is_some_and(NetworkSession::is_connected_to_peer);
        let maybe_notice = self.level_transition.begin_transition(
            target_level,
            spawn_pos,
            spawn_angles,
            local_slot,
            networked,
        );
        let started = self.level_transition.is_loading();
        if started {
            self.hud_weapon.mounted = None;
        }
        if let Some(notice) = maybe_notice
            && let Some(session) = self.network.as_mut()
        {
            let _ = session.send_level_change_notice(&notice);
        }
        started
    }

    /// Synchronize currently attached world geometry, textures, lights, and grass details onto GPU.
    pub fn sync_world_to_gpu(
        &mut self,
        vfs: Option<&VirtualFileSystem>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let (Some(r), Some(rb), Some(w)) =
            (&mut self.renderer, &mut self.render_bridge, &mut self.world)
        {
            rb.sync_world(r, w, vfs)?;
            w.drop_cpu_geometry_after_gpu_upload();
        }
        Ok(())
    }

    /// Stream level world assets and optional `.scop` savegame from `VirtualFileSystem`.
    pub fn load_world_and_save_from_vfs(
        &mut self,
        vfs: &VirtualFileSystem,
        level_config: &LevelLoadConfig,
        scop_vpath: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let alife = match scop_vpath {
            Some(path) => {
                let mut alife = AlifeManager::load_from_vfs(vfs, path)?;
                alife.restore_game_graph(vfs);
                alife
            }
            None => AlifeManager::default(),
        };
        self.load_world_with_alife(vfs, level_config, scop_vpath, alife)
    }

    /// Load a level using the save state already parsed during launch.
    pub fn load_world_with_alife(
        &mut self,
        vfs: &VirtualFileSystem,
        level_config: &LevelLoadConfig,
        scop_vpath: Option<&str>,
        alife: AlifeManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.load_world(vfs, level_config, scop_vpath, alife, None)
    }

    fn load_world(
        &mut self,
        vfs: &VirtualFileSystem,
        level_config: &LevelLoadConfig,
        scop_vpath: Option<&str>,
        mut alife: AlifeManager,
        mut loading: Option<&mut crate::loading_screen::LoadingScreen>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::loading_screen::LoadStage;

        let mut world = WorldLoader::load_with_stages(vfs, level_config, |stage| {
            self.present_loading(vfs, loading.as_deref_mut(), stage)
        })?;
        self.present_loading(vfs, loading.as_deref_mut(), LoadStage::RestoreActor)?;
        if self.item_grid_index.is_none() {
            self.load_gameplay_assets(vfs);
        }
        if self.renderer.is_some() && level_config.resolve_visual_meshes {
            world.drop_source_geometry();
        }

        if alife.entities.is_empty()
            && let Some(spawn) = &world.level_spawn
        {
            alife.seed_from_level_spawn(&world.level_dir, spawn);
        }
        let companion = scop_vpath.and_then(|path| {
            let path = format!("{}.scoc", path.trim_end_matches(".scop"));
            xray_formats::vfs_bridge::load_scoc_from_vfs(vfs, &path).ok()
        });
        if alife.weather_snapshot.current_weather.is_empty()
            && let Some(weather) = companion
                .as_ref()
                .and_then(|save| save.root.get_str("weather_manager"))
                .and_then(|value| value.as_table())
        {
            let cycle = |key| {
                weather.get_str(key)?.as_xray_string().filter(|name| {
                    !name.is_empty()
                        && world
                            .weather
                            .weather_lib
                            .as_ref()
                            .is_none_or(|lib| lib.cycles.contains_key(name))
                })
            };
            // Anomaly's WeatherManager keeps the active preset in script-side m_data.
            if let Some(current) = ["curr_weather", "weather_file", "preset"]
                .into_iter()
                .find_map(cycle)
            {
                alife.weather_snapshot.next_weather =
                    cycle("next_weather").unwrap_or_else(|| current.clone());
                alife.weather_snapshot.current_weather = current;
                eprintln!(
                    "[engine] Restored weather cycle from companion save: {}",
                    alife.weather_snapshot.current_weather
                );
            }
        }
        if alife.server_actor().is_none() {
            self.establish_session_actor(&mut alife, false, None);
        }
        if let Some(settings) = self.inventory.item_settings.as_deref() {
            alife.build_items(settings, &self.scripts)?;
        } else if alife.server_actor().is_some() && alife.new_game_spawns().is_some() {
            return Err("cannot build stock items without system.ltx".into());
        }
        self.set_world(world);
        self.attach_alife(alife);

        if let Some(scoc) = companion {
            let peer = scoc.extract_peer_state();
            if !peer.inventory.is_empty() {
                eprintln!(
                    "[engine] Loaded {} inventory items from companion .scoc state",
                    peer.inventory.len()
                );
                self.attach_host_scoc(&scoc);
            } else {
                self.inventory.restore_saved_item_uses(&peer);
            }
        }

        // The companion save can override the new-game economy. Reinitialise
        // the script table even when the previous session used another preset.
        let eco = self.weapon_economy;
        if self.scripts.has_factory_class("S_ACTOR") {
            self.execute_script(
                format!("game_difficulties.setup_eco_factors({eco})\ngame_difficulties.set_weapon_degradation()").as_bytes(),
                "@xray/weapon_economy",
            )?;
            self.apply_script_console()?;
        } else if let Ok(cfg) = xray_formats::vfs_bridge::load_ltx_tree_from_vfs(
            vfs,
            "configs/plugins/difficulty.ltx",
            &[],
        ) {
            self.inventory.weapon_degradation =
                cfg.read_f32(&format!("econ_{eco}"), "weapon_degradation", 1.0);
        }

        if let Some(manager) = &self.alife
            && !manager.server_items().is_empty()
        {
            self.inventory.reconcile_items(manager);
            self.inventory.sync_hud_weapon(&mut self.hud_weapon);
            if self.inventory.native_inventory.is_none() {
                if self
                    .hud_weapon
                    .active_weapon()
                    .section
                    .starts_with("unequipped_")
                {
                    let slot = if self
                        .inventory
                        .item_in_slot(crate::ui_inventory::EquipmentSlot::Pistol)
                        .is_some()
                    {
                        2
                    } else {
                        1
                    };
                    self.hud_weapon.select_inventory_slot(slot);
                }
            }
        }
        if let Err(error) = self.sync_item_views() {
            self.destroy_session_entities();
            self.scripts.set_alife_active(false);
            return Err(error.into());
        }
        self.restore_mounts(vfs)?;
        self.activate_cordon_population(vfs, scop_vpath.is_none());
        self.present_loading(vfs, loading, LoadStage::Upload)?;
        self.sync_world_to_gpu(Some(vfs))?;
        if self.renderer.is_some() {
            self.hud_weapon.ensure_active_ogfs_loaded(vfs);
        }
        Ok(())
    }

    fn dispatch_script_dialogs(&mut self, active: bool) -> Result<(), ScriptError> {
        use crate::input::MouseButton;
        use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC_EX, MapVirtualKeyW};
        use xray_script::DialogEvent;

        let paused = self.pause_menu.is_open() || self.pause_menu.original_active;
        self.scripts
            .set_viewport(self.window.width(), self.window.height());
        self.scripts.advance_device(active, paused);
        // CMainMenu::IgnorePause() is true for every dialog in its holder.
        let dispatch_paused = paused && !self.pause_menu.original_active;
        let mut send = |event| self.scripts.dispatch_dialog(dispatch_paused, event);
        if active {
            for vk in 0..256 {
                for (down, changed) in [
                    (true, self.input.is_key_just_pressed(vk)),
                    (false, self.input.is_key_just_released(vk)),
                ] {
                    if changed {
                        let code = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX) };
                        if let Some(scan) = self.input.physical_scan(vk).or_else(|| {
                            if code != 0 {
                                // MapVirtualKeyW may omit the E0 prefix for navigation keys.
                                // DirectInput represents those scan codes with bit 7 set.
                                let extended = code > 255
                                    || matches!(vk, 0x21..=0x28 | 0x2d | 0x2e | 0xa3 | 0xa5 | 0x6f);
                                Some(code as u8 | if extended { 0x80 } else { 0 })
                            } else {
                                None
                            }
                        }) {
                            send(DialogEvent::Key { scan, down })?;
                        }
                    }
                }
            }
            for character in
                std::char::decode_utf16(self.input.text_input().iter().copied()).flatten()
            {
                if !character.is_control() {
                    send(DialogEvent::Text(character))?;
                }
            }
            let (x, y) = self.input.mouse_position();
            let (dx, dy) = self.input.mouse_delta();
            let ui_vp = xray_formats::xml_ui::UiViewport::new(
                self.window.width() as f32,
                self.window.height() as f32,
            );
            let (vx, vy) = (
                ui_vp.screen_to_virtual_width(x),
                ui_vp.screen_to_virtual_height(y),
            );
            if dx != 0.0 || dy != 0.0 {
                send(DialogEvent::Relative(dx, dy))?;
                send(DialogEvent::Mouse {
                    x: vx,
                    y: vy,
                    message: 6,
                })?;
            }
            for (index, button) in [MouseButton::Left, MouseButton::Right, MouseButton::Middle]
                .into_iter()
                .enumerate()
            {
                if self.input.is_mouse_just_pressed(button) {
                    send(DialogEvent::Mouse {
                        x: vx,
                        y: vy,
                        message: index as u8,
                    })?;
                }
                if self.input.is_mouse_just_released(button) {
                    send(DialogEvent::Mouse {
                        x: vx,
                        y: vy,
                        message: 3 + index as u8,
                    })?;
                }
            }
            let wheel = self.input.wheel_delta();
            if wheel != 0.0 {
                send(DialogEvent::Mouse {
                    x: vx,
                    y: vy,
                    message: if wheel > 0.0 { 7 } else { 8 },
                })?;
            }
        }
        send(DialogEvent::Update)
    }

    /// Advance one frame of the game loop. Returns `false` when window closes or user quits.
    pub fn step_frame(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        let start = std::time::Instant::now();
        let running = self.step_frame_inner()?;
        let limit = self.live_options.frame_limit;
        if running && self.renderer.is_some() && limit > 0 {
            let interval = std::time::Duration::from_secs_f64(1.0 / f64::from(limit));
            if let Some(remaining) = interval.checked_sub(start.elapsed()) {
                std::thread::sleep(remaining);
            }
        }
        Ok(running)
    }

    fn step_frame_inner(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        if !self.running {
            return Ok(false);
        }

        if let Some(renderer) = &mut self.renderer {
            renderer
                .prepare_menu_frame(self.pause_menu.is_open() && self.window.is_foreground())?;
        }

        // 1. Process OS window messages
        let previous_size = (self.window.width(), self.window.height());
        let active = self.window.poll_events(&mut self.input);
        if !active {
            self.running = false;
            return Ok(false);
        }

        if self.config.window.visible
            && !self.pause_menu.original_active
            && self.level_transition.active_prompt.is_none()
            && self.input.is_key_just_pressed(EngineInput::VK_F11)
        {
            match self.window.toggle_fullscreen() {
                Ok(()) => {
                    if let Err(err) = self
                        .pause_menu
                        .save_screen_mode(self.window.is_borderless())
                    {
                        eprintln!("[options] Could not save screen mode: {err}");
                    }
                }
                Err(err) => eprintln!("[window] Could not toggle fullscreen: {err}"),
            }
        }

        // Monolith continues simulation while inactive and skips submitting frames.
        let render_active = !self.config.window.visible || self.window.is_foreground();
        if !render_active {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        // 2. Handle window resize
        let (width, height) = (self.window.width(), self.window.height());
        if (width, height) != previous_size {
            self.inventory.fit_bag_to_viewport(width, height);
        }
        self.camera.resize(width, height);
        if let Some(r) = &mut self.renderer
            && (r.stats().width, r.stats().height) != (width, height)
        {
            r.resize(width, height)?;
        }

        if self.scripts.dialogs_ready() {
            self.dispatch_script_dialogs(render_active)?;
        }
        self.apply_script_console()?;
        self.input.apply_xray_bindings(&self.scripts);
        self.inventory.use_key_label = self.scripts.gameplay_binding_label("use");
        if !self.running {
            return Ok(false);
        }

        if self.pause_menu.original_active {
            self.timer.skip_frame();
            if render_active
                && let (Some(renderer), Some(bridge)) =
                    (&mut self.renderer, &mut self.render_bridge)
            {
                let draws = self.scripts.collect_ui_draws()?;
                renderer.begin_frame()?;
                renderer.clear_backbuffer([0.0, 0.0, 0.0, 1.0]);
                bridge.render_script_ui(renderer, self.vfs.as_deref(), &draws)?;
                renderer.end_frame(self.config.vsync)?;
            }
            self.sync_cursor();
            return Ok(true);
        }

        // Escape belongs to the topmost dialog. The level only receives it when
        // the pause menu is closed, just as CLevel::IR_OnKeyboardPress does.
        let open_pause_menu = !self.pause_menu.is_open()
            && self.input.is_action_just_pressed(Action::Menu)
            && !self.level_transition.is_loading()
            && !self.level_transition.is_modal_open()
            && !self.inventory.is_modal_open()
            && !self.pda.open
            && !self.hud_weapon.backpack_blocks_input();
        if open_pause_menu || self.pause_menu.is_open() {
            self.pause_menu.sync_layouts(
                self.vfs.as_deref(),
                [width, height],
                self.network.is_none(),
                self.inventory.ui_language(),
            );
        }
        if self.pause_menu.is_open() {
            let drawn_cursor = render_active
                && self
                    .render_bridge
                    .as_ref()
                    .is_some_and(|bridge| bridge.ui_cursor_drawn);
            match self
                .pause_menu
                .handle_input(&self.input, width, height, drawn_cursor)
            {
                MenuOutcome::Quit => {
                    self.window
                        .set_cursor_mode(CursorMode::System, &mut self.input);
                    self.running = false;
                    return Ok(false);
                }
                MenuOutcome::Resume => {
                    self.audio.set_gameplay_paused(false);
                    self.sync_cursor();
                    self.timer.skip_frame();
                    return Ok(true);
                }
                MenuOutcome::Apply(settings) => {
                    let previous = self.pause_menu.settings();
                    let result = self
                        .apply_menu_settings(settings)
                        .map_err(|error| -> Box<dyn std::error::Error> { error.into() })
                        .and_then(|()| Ok(self.pause_menu.save_settings()?));
                    if let Err(error) = result {
                        eprintln!("[options] Could not apply settings: {error}");
                        if let Err(error) = self.apply_menu_settings(previous) {
                            eprintln!("[options] Could not restore settings: {error}");
                        }
                        self.pause_menu.settings_failed();
                    }
                    self.sync_cursor();
                    return Ok(true);
                }
                MenuOutcome::Start(save) => {
                    if let Some(vfs) = self.vfs.clone()
                        && let Err(error) = self.start_game_from_vfs(&vfs, None, save.as_deref())
                    {
                        eprintln!("[engine] Could not start game: {error}");
                        self.pause_menu
                            .load_failed("Could not load the game. See the engine log.".to_owned());
                    }
                    return Ok(true);
                }
                MenuOutcome::Title => {
                    self.destroy_session_entities();
                    self.world = None;
                    self.alife = None;
                    self.scripts.set_level_present(false);
                    self.scripts.set_alife_active(false);
                    self.network = None;
                    self.show_main_menu();
                    return Ok(true);
                }
                MenuOutcome::Stay => {}
            }
        } else if open_pause_menu {
            self.pause_menu.open();
            self.pause_menu.refresh_saves(self.vfs.as_deref());
            self.audio.set_gameplay_paused(true);
        }
        let menu_open = self.pause_menu.is_open();
        if menu_open && self.network.is_none() {
            self.sync_cursor();
            self.timer.skip_frame();
            if render_active {
                self.render_pause_menu()?;
            }
            return Ok(true);
        }

        if self.network.is_none() && self.level_transition.active_prompt.is_some() {
            self.sync_cursor();
            self.level_transition.prepare_travel_dialog(
                self.vfs.as_deref(),
                [width, height],
                self.inventory.ui_language(),
            );
            self.level_transition.handle_input(
                &self.input,
                width,
                height,
                0,
                false,
                Some(&mut self.audio),
            );
            self.apply_travel_rejection();
            self.timer.skip_frame();
            if self.level_transition.active_prompt.is_none() {
                self.audio.set_gameplay_paused(false);
            }
            self.sync_cursor();
            if render_active {
                self.render_world_frame(0.0)?;
            }
            return Ok(true);
        }

        if self.network.is_none()
            && self.input.is_action_just_pressed(Action::QuickSave)
            && !self.inventory.is_modal_open()
            && !self.pda.open
            && !self.level_transition.is_modal_open()
            && !self.level_transition.is_loading()
            && !self.hud_weapon.backpack_blocks_input()
            && self.inventory.actor_stats.health > 0.0
        {
            match self.save_game("quicksave") {
                Ok(paths) => {
                    eprintln!(
                        "[save] Wrote {} and {}",
                        paths.scop.display(),
                        paths.scoc.display()
                    );
                    self.pause_menu.refresh_saves(self.vfs.as_deref());
                }
                Err(error) => eprintln!("[save] Could not write quicksave: {error}"),
            }
        }

        // 3. Update timer
        let dt = self.timer.tick();
        self.elapsed_sec += dt;
        self.scripts.set_game_time(self.timer.total_time());
        self.level_transition
            .advance_invitation_clock(self.timer.raw_delta_time());

        // If a multi-stage level transition is active, pump network sync + advance loader + render loading screen
        if self.level_transition.is_loading() {
            self.sync_cursor();
            let local_slot = self.network.as_ref().map_or(0, NetworkSession::local_slot);
            if let Some(session) = self.network.as_mut() {
                if let Ok(deltas) = session.update()
                    && let Some(mgr) = self.alife.as_mut()
                {
                    for delta in &deltas {
                        mgr.apply_network_delta(delta);
                    }
                }
                for notice in session.drain_level_change_notices() {
                    self.level_transition
                        .handle_network_notice(&notice, local_slot);
                }
            }

            let is_host = self.network.as_ref().is_none_or(NetworkSession::is_host);
            let has_connected_peer = self
                .network
                .as_ref()
                .is_some_and(NetworkSession::is_connected_to_peer);
            let step_out = self.level_transition.step_transition(
                dt,
                self.vfs.as_deref(),
                &mut self.world,
                &mut self.alife,
                &mut self.renderer,
                &mut self.render_bridge,
                &mut self.inventory,
                &mut self.hud_weapon,
                &mut self.camera,
                &mut self.physics,
                &mut self.audio,
                is_host,
                has_connected_peer,
                local_slot,
            );
            if let Some(session) = self.network.as_mut() {
                for notice in &step_out.outgoing_notices {
                    let _ = session.send_level_change_notice(notice);
                }
            }
            if step_out.completed {
                self.rebind_level_clients()?;
                if let Some(mgr) = self.alife.as_mut() {
                    mgr.update_item_levels();
                    if let (Some(client), Some(server)) =
                        (self.client_actor.as_mut(), mgr.server_actor_mut())
                    {
                        client.reposition_for_level_change(
                            server,
                            self.physics.feet_position,
                            [self.camera.pitch, self.camera.yaw, 0.0],
                            server.game_vertex_id,
                            server.level_vertex_id,
                            self.physics.active_eye_height(),
                        );
                    }
                    self.inventory.reconcile_items(mgr);
                }
                self.sync_item_views()?;
                self.camera_eye_height = self.physics.active_eye_height();
                if let Some(mgr) = self.alife.as_ref() {
                    self.hud.health = mgr.actor_stats.health.clamp(0.0, 1.0);
                    self.hud.stamina = mgr.actor_stats.stamina.clamp(0.0, 1.0);
                }
                self.sync_cursor();
            }

            if render_active
                && let (Some(r), Some(rb)) = (&mut self.renderer, &mut self.render_bridge)
            {
                r.begin_frame()?;
                rb.render_frame_with_transition(
                    r,
                    &self.camera,
                    self.world.as_ref(),
                    self.alife.as_ref(),
                    self.vfs.as_deref(),
                    &self.hud,
                    Some(&mut self.hud_weapon),
                    Some(&self.inventory),
                    Some(&mut self.pda),
                    Some(&self.level_transition),
                    dt,
                    self.elapsed_sec,
                )?;
                r.end_frame(self.config.vsync)?;
            }
            return Ok(true);
        }

        // Ignore modal and gameplay bindings until the backpack transition is complete.
        let inventory_was_transitioning = self.hud_weapon.backpack_blocks_input();
        if self
            .hud_weapon
            .advance_backpack(self.timer.raw_delta_time(), &mut self.audio)
        {
            self.inventory.set_open(true, None);
        }
        let travel_prompt_open = self.level_transition.active_prompt.is_some();
        if !menu_open
            && !travel_prompt_open
            && !inventory_was_transitioning
            && self.input.is_action_just_pressed(Action::Menu)
        {
            if self.inventory.dialogue.is_some() {
                self.inventory.dialogue = None;
                self.audio.play_ui_close();
            } else if self.inventory.open {
                let animated =
                    self.backpack_animations && self.hud_weapon.close_backpack(&mut self.audio);
                self.inventory
                    .set_open(false, (!animated).then_some(&mut self.audio));
            } else if self.pda.open {
                self.pda.set_open(false, Some(&mut self.audio));
            }
        } else if !menu_open
            && !travel_prompt_open
            && !inventory_was_transitioning
            && self.input.is_action_just_pressed(Action::Inventory)
        {
            if self.inventory.dialogue.is_some() {
                self.inventory.dialogue = None;
            }
            if !self.inventory.open && self.pda.open {
                self.pda.open = false;
            }
            if self.inventory.open {
                let animated =
                    self.backpack_animations && self.hud_weapon.close_backpack(&mut self.audio);
                self.inventory
                    .set_open(false, (!animated).then_some(&mut self.audio));
            } else if !self.backpack_animations
                || !self.vfs.as_deref().is_some_and(|vfs| {
                    self.hud_weapon.start_backpack(
                        vfs,
                        self.inventory.actor_stats.community_index,
                        self.physics.crouching || self.input.is_action_down(Action::Crouch),
                        &mut self.audio,
                    )
                })
            {
                self.inventory.set_open(true, Some(&mut self.audio));
            }
        } else if !menu_open
            && !travel_prompt_open
            && !inventory_was_transitioning
            && self.input.is_action_just_pressed(Action::Pda)
        {
            if !self.pda.open && (self.inventory.open || self.inventory.dialogue.is_some()) {
                if self.backpack_animations
                    && self.inventory.open
                    && self.hud_weapon.close_backpack(&mut self.audio)
                {
                    self.inventory.set_open(false, None);
                } else {
                    self.inventory.set_open(false, None);
                    self.pda.toggle(Some(&mut self.audio));
                }
                self.inventory.dialogue = None;
            } else {
                self.pda.toggle(Some(&mut self.audio));
            }
        }

        let inventory_input_locked =
            inventory_was_transitioning || self.hud_weapon.backpack_blocks_input();
        let modal_open = self.inventory.is_modal_open()
            || self.pda.open
            || self.level_transition.is_modal_open()
            || inventory_input_locked
            || menu_open;
        self.sync_cursor();
        if !modal_open {
            for slot in 0..crate::ui_inventory::QUICK_SLOT_COUNT {
                if self.input.is_key_just_pressed(EngineInput::VK_F1 + slot) {
                    self.inventory.use_quick_slot(
                        slot,
                        None,
                        self.alife.as_mut(),
                        Some(&mut self.audio),
                    );
                }
            }
        }

        // 4. Update camera orientation from mouse delta & compute world-space XZ wish vector
        if !modal_open && self.input.is_cursor_locked() {
            let (dx, dy) = self.input.mouse_delta();
            if dx != 0.0 || dy != 0.0 {
                let aiming = self.hud_weapon.state == WeaponState::Aiming;
                let fov_scale = self.camera.fov_deg / self.hud_weapon.base_world_fov_deg;
                let aim_scale = if aiming {
                    self.live_options.aim_sensitivity
                } else {
                    1.0
                };
                let vertical = if self.live_options.invert_mouse {
                    -0.75
                } else {
                    0.75
                };
                self.camera.rotate(
                    dx,
                    dy * vertical,
                    self.input.sensitivity() * fov_scale * aim_scale,
                );
            }
        }

        let intent = if modal_open || self.hud_weapon.mounted.is_some() {
            [0.0, 0.0]
        } else {
            self.input.movement_intent()
        };
        let crouch_held = self.hud_weapon.backpack_crouch().unwrap_or(
            (!modal_open || inventory_was_transitioning)
                && self.input.is_action_down(Action::Crouch),
        );
        let moving_intent = intent[0].abs() > 0.01 || intent[1].abs() > 0.01;
        let sprinting = !modal_open
            && self.input.is_action_down(Action::Sprint)
            && !crouch_held
            && moving_intent
            && self.inventory.actor_stats.stamina > 0.05;
        if sprinting {
            self.inventory.actor_stats.stamina =
                (self.inventory.actor_stats.stamina - 0.18 * dt).clamp(0.0, 1.0);
        } else {
            self.inventory.actor_stats.stamina =
                (self.inventory.actor_stats.stamina + 0.14 * dt).clamp(0.0, 1.0);
        }
        if self.inventory.actor_stats.bleeding > 0.001 {
            self.inventory.actor_stats.health = (self.inventory.actor_stats.health
                - self.inventory.actor_stats.bleeding * 0.02 * dt)
                .clamp(0.0, 1.0);
        }

        let mut speed = self.config.move_speed;
        if sprinting {
            speed = self.config.sprint_speed;
        } else if crouch_held {
            speed = self.config.crouch_speed;
        }

        let forward_horiz = [self.camera.yaw.sin(), self.camera.yaw.cos()];
        let right_full = self.camera.right();
        let wish_xz = [
            right_full[0] * intent[0] + forward_horiz[0] * intent[1],
            right_full[2] * intent[0] + forward_horiz[1] * intent[1],
        ];
        let mut jump_pending = !modal_open
            && self.hud_weapon.mounted.is_none()
            && self.input.is_action_just_pressed(Action::Jump);

        // Use pre-built BVH acceleration structure from `LoadedWorld`
        let cform_bvh = self
            .world
            .as_ref()
            .and_then(|w| w.cform.as_ref())
            .map(|c| c.build_bvh());
        let gamemtl_ref = self.world.as_ref().and_then(|w| w.gamemtl.as_ref());

        // 5. Fixed-timestep simulation steps (capsule physics, footsteps, ALife, network sync)
        let fixed_dt = self.config.fixed_dt;
        let level_ai = self.world.as_ref().and_then(|w| w.level_ai.as_ref());
        let now = self.elapsed_sec;
        let physics = &mut self.physics;
        let camera = &self.camera;
        let net = &mut self.network;
        let alife = &mut self.alife;
        let hud = &mut self.hud;
        let audio = &mut self.audio;
        let level_transition = &mut self.level_transition;
        self.timer.step_fixed(fixed_dt, |f_dt| {
            let jump_req = std::mem::take(&mut jump_pending);
            physics.step(
                wish_xz,
                speed,
                jump_req,
                crouch_held,
                f_dt,
                cform_bvh.as_ref(),
            );
            let horiz_speed = physics.velocity[0].hypot(physics.velocity[2]);
            let footstep = audio.step_footsteps(
                f_dt,
                physics.feet_position,
                horiz_speed,
                physics.grounded,
                physics.crouching,
                physics.ground_material,
                gamemtl_ref,
            );

            if let Some(session) = net.as_mut() {
                let local_slot = session.local_slot();
                if let Ok(deltas) = session.update()
                    && let Some(mgr) = alife.as_mut()
                {
                    for delta in &deltas {
                        mgr.apply_network_delta(delta);
                    }
                }
                for notice in session.drain_level_change_notices() {
                    level_transition.handle_network_notice(&notice, local_slot);
                }
            }
            if let Some(mgr) = alife.as_mut() {
                mgr.set_host_camera_transform(
                    physics.feet_position,
                    camera.yaw,
                    camera.pitch,
                    physics.velocity,
                );
                if let Some(actor) = mgr.host_actor() {
                    hud.health = actor.health.clamp(0.0, 1.0);
                }
                if let Some((distance, gain)) =
                    footstep.and_then(|voice| audio.ai_sound_parameters(voice))
                {
                    mgr.remember_footstep(physics.feet_position, now, distance, gain);
                }
                mgr.step(f_dt);
                mgr.step_calife_online_offline(f_dt);
                if let Some(ai) = level_ai {
                    mgr.step_online_squads(f_dt, ai);
                    if mgr.host_actor_id.is_some() {
                        for id in mgr
                            .entities
                            .values()
                            .filter(|e| e.online && matches!(e.role, crate::alife_manager::EntityRole::Stalker | crate::alife_manager::EntityRole::Mutant))
                            .map(|e| e.id)
                            .collect::<Vec<_>>()
                        {
                            mgr.synchronize_dynamic_location(id, ai);
                        }
                    }
                }
                mgr.step_mutant_abilities(f_dt);
                if let Some(session) = net.as_mut() {
                    for delta in mgr.collect_outgoing_deltas() {
                        let _ = session.send_entity_delta(&delta);
                    }
                }
            }
        });
        let mut combat_orders = Vec::new();
        let refresh_factory_clients = self.alife.as_ref().is_some_and(|manager| {
            manager.pending_client_factory_ids().next().is_some()
        });
        if let Some(vfs) = self.vfs.clone() {
            self.scripts.ensure_relations(&vfs);
            if let Some(manager) = self.alife.as_mut() {
                Self::ensure_combat_catalog(manager, &vfs, self.inventory.item_settings.as_deref());
            }
        }
        if dt > 0. && self.network.as_ref().is_none_or(NetworkSession::is_host) {
            let combat_ready = self.alife.is_some()
                && self.scripts.relations().is_some()
                && self.inventory.item_settings.is_some()
                && self.world.is_some()
                && cform_bvh.is_some();
            if self.alife.is_some() && !combat_ready {
                Self::warn_npc_combat_prerequisites_once(
                    self.scripts.relations().is_some(),
                    self.inventory.item_settings.is_some(),
                    self.world.is_some(),
                    cform_bvh.is_some(),
                );
            }
            if let (Some(manager), Some(relations), Some(settings), Some(world), Some(bvh)) = (
                &mut self.alife,
                self.scripts.relations(),
                &self.inventory.item_settings,
                &self.world,
                cform_bvh.as_ref(),
            ) {
            manager.step_npc_combat(
                &crate::alife_manager::CombatFrame {
                    now: self.elapsed_sec,
                    vfs: self.vfs.as_deref(),
                    dt,
                    relations,
                    settings,
                    inventory: &self.inventory,
                    graph: world.level_ai.as_ref(),
                    cross: world.level_gct.as_ref(),
                    bvh,
                    materials: world.gamemtl.as_ref(),
                },
                &mut self.npc_path_search,
                &mut combat_orders,
            );
            }
        }
        if refresh_factory_clients {
            self.refresh_level_clients();
        }
        self.update_actor_camera(dt);
        self.hud.health = self.inventory.actor_stats.health.clamp(0.0, 1.0);
        self.hud.stamina = self.inventory.actor_stats.stamina.clamp(0.0, 1.0);
        if let Some(client) = self.client_actor.as_mut() {
            let mut mstate: u16 = 0;
            if self.physics.crouching {
                mstate |= 1;
            }
            if !self.physics.grounded {
                mstate |= 2;
            }
            if sprinting {
                mstate |= 4;
            }
            let active_slot = self.hud_weapon.active_slot as u8;
            client.sync_from_simulation(
                &self.physics,
                &self.camera,
                self.camera_eye_height,
                &self.inventory.actor_stats,
                active_slot,
                mstate,
            );
            if let Some(srv) = self.alife.as_mut().and_then(|a| a.server_actor_mut()) {
                client.sync_to_server(srv);
            }
        }

        // Sync any pending weapon loadout edits from Inventory into HudWeaponController
        if self.inventory.hud_sync_dirty {
            self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        }

        // Attach VFS asset cache to HUD viewmodels if already mounted
        if let Some(vfs) = &self.vfs {
            self.hud_weapon.ensure_active_ogfs_loaded(vfs);
            self.hud_weapon.prepare_backpack_weapon_draw(vfs);
        }

        // Step first-person weapon state machine (suppress firing/ADS/swaps when a modal UI is open)
        let mut weapon_input = if modal_open {
            self.input.without_combat_inputs()
        } else {
            self.input.clone()
        };
        if self.hud_weapon.mounted.is_none()
            && weapon_input.is_key_just_pressed(EngineInput::VK_LAUNCHER)
            && self.hud_weapon.state == crate::hud_weapon::WeaponState::Idle
        {
            self.inventory.switch_launcher(&mut self.hud_weapon);
        }
        if self.hud_weapon.mounted.is_none()
            && matches!(
                self.hud_weapon.state,
                crate::hud_weapon::WeaponState::Idle | crate::hud_weapon::WeaponState::Aiming
            )
        {
            if weapon_input.is_key_just_pressed(EngineInput::VK_NEXT_AMMO) {
                if self.change_ammo()? {
                    weapon_input.on_key_down(EngineInput::VK_KEY_R);
                }
            } else if weapon_input.is_action_just_pressed(Action::Reload)
                && self.hud_weapon.active_weapon().reserve_ammo == 0
            {
                self.inventory.cycle_ammo(&mut self.hud_weapon);
            }
        }
        let health_before = self
            .alife
            .as_ref()
            .and_then(|m| m.host_actor())
            .map(|a| a.health);
        for order in combat_orders {
            use crate::alife_manager::CombatOrder;
            match order {
                CombatOrder::Reload(id) => {
                    self.reload_npc_weapon(id)?;
                }
                CombatOrder::Fire(id, origin, direction) => {
                    self.fire_npc_weapon(id, origin, direction)?;
                }
                CombatOrder::MeleeHit {
                    source,
                    victim,
                    power,
                } => {
                    if let Some(manager) = &mut self.alife {
                        manager.apply_npc_melee_hit(source, victim, power, self.elapsed_sec);
                    }
                }
            }
        }
        self.advance_grenades(dt);
        let _shot = self.hud_weapon.step(
            dt,
            &weapon_input,
            &mut self.camera,
            self.physics.velocity,
            self.elapsed_sec,
            self.world.as_ref(),
            self.alife.as_mut(),
            Some(&mut self.audio),
        );
        self.step_mount(&weapon_input, dt);
        if let (Some(before), Some(actor)) = (
            health_before,
            self.alife.as_ref().and_then(|m| m.host_actor()),
        ) {
            self.inventory.actor_stats.health =
                (self.inventory.actor_stats.health + (actor.health - before)).clamp(0., 1.);
        }
        self.release_grenade();
        self.inventory.commit_magazine(&self.hud_weapon);
        let moving_on_ground = moving_intent
            && self.physics.grounded
            && self.physics.velocity[0].hypot(self.physics.velocity[2]) > 0.01;
        self.hud_weapon.step_locomotion(
            dt,
            moving_on_ground,
            self.physics.crouching,
            sprinting,
            [
                self.inventory.actor_stats.health,
                self.inventory.actor_stats.stamina,
            ],
        );

        let vw = self.window.width();
        let vh = self.window.height();

        // Check level changer trigger volumes & travel confirmation prompt when no Inventory/PDA is open
        if !menu_open
            && !inventory_input_locked
            && !self.inventory.is_modal_open()
            && !self.pda.open
            && !self.level_transition.is_loading()
        {
            let local_slot = self.network.as_ref().map_or(0, NetworkSession::local_slot);
            let networked = self
                .network
                .as_ref()
                .is_some_and(NetworkSession::is_connected_to_peer);
            let actor_center = [
                self.physics.feet_position[0],
                self.physics.feet_position[1] + 0.9,
                self.physics.feet_position[2],
            ];
            let prompt_was_open = self.level_transition.active_prompt.is_some();
            if self.inventory.actor_stats.health > 0.0
                && let Some(notice) =
                    self.level_transition
                        .scan_player_triggers(actor_center, local_slot, networked)
                && let Some(session) = self.network.as_mut()
            {
                let _ = session.send_level_change_notice(&notice);
            }
            if self.level_transition.active_prompt.is_some() {
                self.level_transition.prepare_travel_dialog(
                    self.vfs.as_deref(),
                    [vw, vh],
                    self.inventory.ui_language(),
                );
                self.sync_cursor();
                if self.network.is_none() {
                    self.audio.set_gameplay_paused(true);
                }
            }
            if prompt_was_open
                && let Some(notice) = self.level_transition.handle_input(
                    &self.input,
                    vw,
                    vh,
                    local_slot,
                    networked,
                    Some(&mut self.audio),
                )
                && let Some(session) = self.network.as_mut()
            {
                let _ = session.send_level_change_notice(&notice);
            }
            self.apply_travel_rejection();
        }

        // Proximity `'E'` (`Action::Use`) NPC/Trader dialogue & ground item pickup, plus modal UI input
        if !menu_open
            && !inventory_input_locked
            && !self.inventory.is_modal_open()
            && !self.pda.open
            && !self.level_transition.is_modal_open()
        {
            self.scan_interaction();
        }
        if !menu_open
            && !inventory_input_locked
            && self.input.is_action_just_pressed(Action::Use)
            && !self.inventory.open
            && !self.pda.open
            && !self.level_transition.is_modal_open()
        {
            self.interact()?;
        }

        if !inventory_input_locked && self.inventory.is_modal_open() {
            self.inventory.handle_input(
                &self.input,
                vw,
                vh,
                Some(&mut self.hud_weapon),
                self.alife.as_mut(),
                Some(&mut self.audio),
            );
        }

        if !menu_open
            && !inventory_input_locked
            && self.inventory.open
            && self.inventory.dialogue.is_none()
            && !self.pda.open
            && let Some(uid) = self.inventory.selected_uid
        {
            if self.input.is_key_just_pressed(0x42) {
                self.inventory.repair_support =
                    (self.inventory.repair_support != Some(uid)).then_some(uid);
            } else if self.input.is_key_just_pressed(EngineInput::VK_KEY_R) {
                self.maintain_active_weapon(uid, self.inventory.repair_support)?;
            }
        }
        if !menu_open && !inventory_input_locked && self.inventory.open
            && self.inventory.dialogue.is_none() && !self.pda.open
            && self.input.is_key_just_pressed(0x55) // U: unload selected active weapon
            && self.hud_weapon.active_weapon().operation.as_ref().is_some_and(|op|Some(op.uid)==self.inventory.selected_uid)
            && matches!(self.hud_weapon.state,crate::hud_weapon::WeaponState::Idle|crate::hud_weapon::WeaponState::Aiming)
        {
            self.unload_active_weapon()?;
        }
        if !menu_open
            && !inventory_input_locked
            && self.inventory.open
            && self.inventory.dialogue.is_none()
            && !self.pda.open
            && self.input.is_key_just_pressed(0x54)
        // T: selected addon / active weapon
        {
            if let Some(uid) = self.inventory.selected_uid {
                if self
                    .hud_weapon
                    .active_weapon()
                    .operation
                    .as_ref()
                    .is_some_and(|op| op.uid == uid)
                {
                    for mask in [4, 1, 2] {
                        if self.detach_active_addon(mask)? {
                            break;
                        }
                    }
                } else {
                    self.attach_active_addon(uid)?;
                }
            }
        }
        if !menu_open
            && !inventory_input_locked
            && self.inventory.open
            && self.inventory.dialogue.is_none()
            && !self.pda.open
            && self.input.is_key_just_pressed(EngineInput::VK_DELETE)
            && let Some(uid) = self.inventory.selected_uid
        {
            self.drop_inventory_item(uid)?;
        }
        self.sync_item_views()?;

        // Keep PDA minimap blips & quest tracker synced while open (and pre-warm VFS maps if attached)
        if let Some(vfs) = &self.vfs {
            self.pda.ensure_world_maps_loaded(vfs);
        }
        if self.pda.open {
            let level_name = self
                .alife
                .as_ref()
                .map(|a| a.level_name.as_str())
                .or_else(|| self.world.as_ref().map(|w| w.level_dir.as_str()))
                .unwrap_or("l01_escape");
            self.pda.sync_from_world_state(
                level_name,
                self.camera.position,
                self.camera.yaw,
                self.alife.as_ref(),
            );
            self.pda.handle_input(
                &self.input,
                vw,
                vh,
                self.alife.as_mut(),
                Some(&mut self.audio),
            );
        }

        // Keep HUD health/stamina synced cleanly with inventory vital stats & ALife actor
        if let Some(mgr) = self.alife.as_mut() {
            mgr.actor_stats.health = self.inventory.actor_stats.health;
            mgr.actor_stats.stamina = self.inventory.actor_stats.stamina;
            mgr.actor_stats.bleeding = self.inventory.actor_stats.bleeding;
            mgr.actor_stats.radiation = self.inventory.actor_stats.radiation;
            if let Some(actor_id) = mgr.host_actor_id
                && let Some(actor_ent) = mgr.entities.get_mut(&actor_id)
            {
                actor_ent.health = self.inventory.actor_stats.health;
            }
        }
        self.hud.health = self.inventory.actor_stats.health.clamp(0.0, 1.0);
        self.hud.stamina = self.inventory.actor_stats.stamina.clamp(0.0, 1.0);
        let ui_open_after = self.inventory.is_modal_open()
            || self.pda.open
            || self.level_transition.is_modal_open()
            || menu_open;
        let backpack_transition = self.hud_weapon.backpack_blocks_input();
        self.sync_cursor();
        self.hud.show_crosshair = self.live_options.draw_crosshair
            && !ui_open_after
            && !backpack_transition
            && self.hud_weapon.state != WeaponState::Aiming;

        // Keep actor state and the 3D listener synced to their respective positions.
        if let Some(mgr) = &mut self.alife {
            mgr.set_host_camera_transform(
                self.physics.feet_position,
                self.camera.yaw,
                self.camera.pitch,
                self.physics.velocity,
            );
        }
        self.refresh_script_squads();
        self.tick_cordon_population();
        self.audio.update_listener(AudioListener::from_basis(
            self.camera.position,
            self.camera.forward(),
            self.camera.up(),
            self.camera.right(),
            self.physics.velocity,
        ));

        if let Some(world) = &mut self.world {
            if let Some(env) = world.step_weather(
                dt,
                self.camera.position,
                self.camera.forward(),
                self.visibility_scale,
            ) && env.far_plane.is_finite()
                && env.far_plane > self.camera.near_z
            {
                self.camera.far_z = env.far_plane;
            }

            let (wind_vel, rain_dens) = world
                .weather
                .current_env
                .as_ref()
                .map(|e| (e.wind_velocity, e.rain_density))
                .unwrap_or((1.5, 0.0));
            let thunder_trigger = world.weather.last_thunderbolt.as_ref().and_then(|tb| {
                tb.triggered_sound.as_deref().map(|snd| {
                    (
                        snd,
                        tb.triggered_sound_pos,
                        tb.triggered_distance.max(450.0),
                    )
                })
            });
            self.audio.update_weather(
                wind_vel,
                rain_dens,
                world.weather.wetness.factor,
                self.camera.position,
                thunder_trigger,
            );

            if let Some(static_sounds) = &world.static_sounds {
                let hour_24 = world.weather.cycle_time_sec / 3600.0;
                self.audio.sync_static_sounds(static_sounds, hour_24);
            }
        }

        if let Some(mgr) = &self.alife {
            let mut active_keys = BTreeSet::new();
            for entity in mgr.entities.values() {
                if !entity.online || entity.role == EntityRole::LocalHostActor {
                    continue;
                }
                let tracked = matches!(
                    entity.role,
                    EntityRole::Stalker
                        | EntityRole::Mutant
                        | EntityRole::Trader
                        | EntityRole::RemotePeerActor { .. }
                );
                if tracked {
                    let key = u64::from(entity.id);
                    active_keys.insert(key);
                    let speed_sq = entity.velocity[0] * entity.velocity[0]
                        + entity.velocity[2] * entity.velocity[2];
                    let moving = speed_sq > 0.05 || entity.anim_state != 0;
                    self.audio.update_alife_emitter(
                        key,
                        entity.position,
                        entity.velocity,
                        moving,
                        dt,
                    );
                }
            }
            self.audio.retain_alife_emitters(&active_keys);
        }

        // 6. Direct3D 12 7-stage render graph presentation + first-person HUD weapon + UI Canvas pass
        if render_active && menu_open {
            self.render_pause_menu()?;
        } else if render_active {
            self.render_world_frame(dt)?;
        }

        Ok(true)
    }

    /// Run engine main loop until window close
    pub fn run(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        while self.running {
            if !self.step_frame()? {
                break;
            }
        }

        if let Some(r) = &mut self.renderer {
            let _ = r.wait_for_gpu();
        }

        Ok(())
    }
}
