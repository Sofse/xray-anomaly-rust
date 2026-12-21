//! Resolve an installed Anomaly 1.5.2 tree for stock VFS tests (no committed install path).

use std::path::{Path, PathBuf};

use xray_formats::vfs_bridge::load_ltx_tree_from_vfs;
use xray_vfs::VirtualFileSystem;

const DESKTOP_ANOMALY: &str = r"C:\Users\bob\Desktop\anomaly";

/// Install root for stock tests: `XRAY_ANOMALY_ROOT` or first valid candidate path.
pub fn resolve_anomaly_root() -> Option<PathBuf> {
    if let Ok(env) = std::env::var("XRAY_ANOMALY_ROOT") {
        let path = PathBuf::from(env);
        if install_looks_valid(&path) {
            return Some(path);
        }
    }
    for candidate in default_install_candidates() {
        if install_looks_valid(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Known local layouts (dev machines only; not required for CI).
pub fn default_install_candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(home) = std::env::var("USERPROFILE") {
        paths.push(PathBuf::from(home).join("Desktop").join("anomaly"));
    }
    paths.push(PathBuf::from(DESKTOP_ANOMALY));
    paths
}

fn install_looks_valid(root: &Path) -> bool {
    root.join("fsgame.ltx").is_file()
        && (root.join("db").is_dir() || root.join("gamedata").is_dir())
}

#[derive(Debug, Default, Clone)]
pub struct StockVfsProbe {
    pub root: PathBuf,
    pub fsgame_ltx: bool,
    pub system_ltx: bool,
    pub game_relations: bool,
    pub visual_memory_script: bool,
    pub all_spawn: bool,
    pub level_cordon: bool,
    pub stalker_perception: bool,
    pub weapon_pm: bool,
}

impl std::fmt::Display for StockVfsProbe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "Stock VFS probe @ {}", self.root.display())?;
        writeln!(f, "  fsgame.ltx (disk): {}", self.fsgame_ltx)?;
        writeln!(f, "  configs/system.ltx: {}", self.system_ltx)?;
        writeln!(f, "  configs/game_relations.ltx: {}", self.game_relations)?;
        writeln!(f, "  scripts/visual_memory_manager.script: {}", self.visual_memory_script)?;
        writeln!(f, "  spawns/all.spawn: {}", self.all_spawn)?;
        writeln!(f, "  levels/l01_escape (Cordon): {}", self.level_cordon)?;
        writeln!(f, "  stalker vision block: {}", self.stalker_perception)?;
        writeln!(f, "  wpn_pm section: {}", self.weapon_pm)?;
        Ok(())
    }
}

/// Mount stock archives and report assets needed by `stock_cordon_combat_pipeline`.
pub fn probe_stock_assets(root: &Path) -> Result<StockVfsProbe, xray_vfs::VfsError> {
    let mut report = StockVfsProbe {
        root: root.to_path_buf(),
        fsgame_ltx: root.join("fsgame.ltx").is_file(),
        ..StockVfsProbe::default()
    };
    let vfs = VirtualFileSystem::mount_game_root(root)?;
    report.system_ltx = vfs.exists("configs/system.ltx");
    report.game_relations = vfs.exists("configs/creatures/game_relations.ltx")
        || vfs.exists("configs/game_relations.ltx");
    report.visual_memory_script = vfs.exists("scripts/visual_memory_manager.script");
    report.all_spawn = vfs.exists("spawns/all.spawn");
    report.level_cordon = vfs.exists("levels/l01_escape")
        || vfs.exists("levels/l01_escape/level")
        || vfs.exists("levels/l01_escape/level.ai");
    report.weapon_pm = vfs.exists("configs/weapons/w_pm.ltx") || vfs.exists("configs/weapons/w_beretta.ltx");
    if report.system_ltx {
        let settings = load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[])?;
        report.stalker_perception = settings.read_str("stalker", "vision_free_section").is_some();
    }
    Ok(report)
}