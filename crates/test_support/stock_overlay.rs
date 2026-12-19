use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use xray_vfs::{VfsError, VirtualFileSystem};

pub struct StockOverlay(PathBuf);

impl StockOverlay {
    /// Keep stock resources as lower-priority reads and route writes to temporary mounts.
    pub fn mount(stock: impl AsRef<Path>) -> Result<(Self, VirtualFileSystem), VfsError> {
        let mut vfs = VirtualFileSystem::mount_game_root(stock)?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("xray-stock-overlay-{}-{nonce}", std::process::id()));
        fs::create_dir(&directory)?;
        let overlay = Self(directory);
        vfs.mount_loose_dir(overlay.0.join("gamedata"));
        vfs.mount_app_data_dir(overlay.0.join("appdata"));
        Ok((overlay, vfs))
    }
}

impl Drop for StockOverlay {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
