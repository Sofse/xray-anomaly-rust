//! Disk-backed SCOP/SCOC save pairs for the game runtime.

#[cfg(not(windows))]
use std::fs::File;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static SAVE_TRANSACTION_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavePaths {
    pub scop: PathBuf,
    pub scoc: PathBuf,
}

/// Writes Anomaly's paired world (`.scop`) and script/player (`.scoc`) files.
#[derive(Debug, Clone)]
pub struct SaveStore {
    directory: PathBuf,
}

impl SaveStore {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Replace a named save pair. Both payloads are staged before the existing pair is moved;
    /// failed commits restore the previous files where possible.
    pub fn write_pair(&self, name: &str, scop: &[u8], scoc: &[u8]) -> io::Result<SavePaths> {
        let name = normalize_save_name(name)?;
        fs::create_dir_all(&self.directory)?;

        let paths = SavePaths {
            scop: self.directory.join(format!("{name}.scop")),
            scoc: self.directory.join(format!("{name}.scoc")),
        };
        let transaction_id = SAVE_TRANSACTION_ID.fetch_add(1, Ordering::Relaxed);
        let nonce = format!("{}-{transaction_id}", std::process::id());
        let scop_temp = self.directory.join(format!(".{name}.{nonce}.scop.tmp"));
        let scoc_temp = self.directory.join(format!(".{name}.{nonce}.scoc.tmp"));
        let scop_backup = self.directory.join(format!(".{name}.{nonce}.scop.bak"));
        let scoc_backup = self.directory.join(format!(".{name}.{nonce}.scoc.bak"));

        if let Err(error) = write_staged(&scop_temp, scop) {
            let _ = fs::remove_file(&scop_temp);
            return Err(error);
        }
        if let Err(error) = write_staged(&scoc_temp, scoc) {
            let _ = fs::remove_file(&scop_temp);
            return Err(error);
        }

        let had_scop = paths.scop.exists();
        let had_scoc = paths.scoc.exists();
        if had_scop && let Err(error) = fs::rename(&paths.scop, &scop_backup) {
            remove_staged(&scop_temp, &scoc_temp);
            return Err(error);
        }
        if had_scoc && let Err(error) = fs::rename(&paths.scoc, &scoc_backup) {
            if had_scop {
                let _ = fs::rename(&scop_backup, &paths.scop);
            }
            remove_staged(&scop_temp, &scoc_temp);
            return Err(error);
        }

        let install_result =
            fs::rename(&scoc_temp, &paths.scoc).and_then(|()| fs::rename(&scop_temp, &paths.scop));
        if let Err(error) = install_result {
            let _ = fs::remove_file(&paths.scop);
            let _ = fs::remove_file(&paths.scoc);
            let restore_scop = if had_scop {
                fs::rename(&scop_backup, &paths.scop)
            } else {
                Ok(())
            };
            let restore_scoc = if had_scoc {
                fs::rename(&scoc_backup, &paths.scoc)
            } else {
                Ok(())
            };
            remove_staged(&scop_temp, &scoc_temp);
            restore_scop?;
            restore_scoc?;
            return Err(error);
        }

        if had_scop {
            let _ = fs::remove_file(scop_backup);
        }
        if had_scoc {
            let _ = fs::remove_file(scoc_backup);
        }
        sync_directory(&self.directory)?;
        Ok(paths)
    }
}

fn normalize_save_name(raw: &str) -> io::Result<String> {
    let trimmed = raw.trim();
    let name = if trimmed.len() >= 5 && trimmed[trimmed.len() - 5..].eq_ignore_ascii_case(".scop") {
        &trimmed[..trimmed.len() - 5]
    } else {
        trimmed
    };
    if name.is_empty()
        || name == "."
        || name == ".."
        || matches!(name.chars().last(), Some('.' | ' '))
        || name.chars().any(|ch| {
            ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid save name",
        ));
    }
    Ok(name.to_owned())
}

fn write_staged(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let result = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn remove_staged(first: &Path, second: &Path) {
    let _ = fs::remove_file(first);
    let _ = fs::remove_file(second);
}

#[cfg(not(windows))]
fn sync_directory(path: &Path) -> io::Result<()> {
    let directory = File::open(path)?;
    directory.sync_all()
}

#[cfg(windows)]
fn sync_directory(_path: &Path) -> io::Result<()> {
    // Rust does not expose a portable way to open a directory handle for flushing on Windows.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_formats::scoc::ScocFile;
    use xray_formats::scop::ScopSaveFile;

    fn temp_dir(label: &str) -> PathBuf {
        let id = SAVE_TRANSACTION_ID.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "xray-save-store-{}-{id}-{label}",
            std::process::id()
        ))
    }

    #[test]
    fn writes_and_replaces_a_parseable_scop_scoc_pair() {
        let directory = temp_dir("roundtrip");
        let store = SaveStore::new(&directory);
        let mut scop = ScopSaveFile::default();
        scop.header.level_name = "l01_escape".to_owned();
        let scop_bytes = scop.to_bytes().expect("encode SCOP");
        let mut scoc = ScocFile::default();
        scoc.root.set_str(
            "test_marker",
            xray_formats::scoc::ScocValue::string("first"),
        );
        let scoc_bytes = scoc.to_bytes().expect("encode SCOC");

        let paths = store
            .write_pair("quicksave", &scop_bytes, &scoc_bytes)
            .unwrap();
        assert_eq!(
            ScopSaveFile::parse(&fs::read(&paths.scop).unwrap()).unwrap(),
            scop
        );
        assert_eq!(
            ScocFile::parse(&fs::read(&paths.scoc).unwrap()).unwrap(),
            scoc
        );

        scoc.root.set_str(
            "test_marker",
            xray_formats::scoc::ScocValue::string("second"),
        );
        let replacement = scoc.to_bytes().expect("encode replacement SCOC");
        let replaced = store
            .write_pair("quicksave.scop", &scop_bytes, &replacement)
            .unwrap();
        assert_eq!(replaced, paths);
        assert_eq!(
            ScocFile::parse(&fs::read(&paths.scoc).unwrap()).unwrap(),
            scoc
        );

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rejects_path_components_and_windows_invalid_characters() {
        let directory = temp_dir("invalid-name");
        let store = SaveStore::new(&directory);
        assert_eq!(
            store
                .write_pair("..\\outside", b"scop", b"scoc")
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            store
                .write_pair("save:name", b"scop", b"scoc")
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(!directory.exists());
    }
}
