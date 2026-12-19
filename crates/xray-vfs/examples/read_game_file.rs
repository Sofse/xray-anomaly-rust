//! Inspect a virtual file without extracting or changing the installed game.
use std::io::{self, Write};
use xray_vfs::VirtualFileSystem;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::var_os("XRAY_ANOMALY_ROOT").ok_or("XRAY_ANOMALY_ROOT is not set")?;
    let path = std::env::args().nth(1).ok_or("expected a VFS path")?;
    let vfs = VirtualFileSystem::mount_game_root(root)?;
    io::stdout().write_all(&vfs.read_bytes(&path)?)?;
    Ok(())
}
