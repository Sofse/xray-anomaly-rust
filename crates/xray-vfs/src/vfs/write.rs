use super::{VfsError, VirtualFileSystem};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

impl VirtualFileSystem {
    /// Write to the mounted gamedata or appdata destination selected by an X-Ray path.
    /// Archive contents and lower-priority loose layers are never modified.
    /// Returns the resolved alias path for diagnostics.
    pub fn write_mounted_file(&self, path: &str, data: &[u8]) -> Result<String, VfsError> {
        let invalid = || VfsError::InvalidPath(path.to_owned());
        let path = path.replace('/', "\\");
        if path.split('\\').any(|part| part == "..") {
            return Err(invalid());
        }
        let expanded = if let Some(alias) = path.strip_prefix('$') {
            let end = alias.find('$').ok_or_else(invalid)? + 2;
            self.update_path(&path[..end], path[end..].trim_start_matches('\\'))
                .ok_or_else(invalid)?
        } else if Path::new(&path).is_absolute() || path.contains(':') || path.starts_with('\\') {
            path.clone()
        } else {
            self.update_path("$game_data$", &path).ok_or_else(invalid)?
        };
        let expanded = std::path::absolute(expanded.replace('\\', std::path::MAIN_SEPARATOR_STR))?;
        let expanded = expanded.to_str().ok_or_else(invalid)?;
        let mut destination = None;
        for (alias, root) in [
            ("$game_data$", &self.game_data),
            ("$app_data_root$", &self.app_data),
        ] {
            let Some(root) = root else { continue };
            let root = std::path::absolute(root)?;
            let prefix = format!(
                "{}{}",
                root.to_str()
                    .ok_or_else(invalid)?
                    .trim_end_matches(['\\', '/']),
                std::path::MAIN_SEPARATOR
            );
            if let Some(head) = expanded.get(..prefix.len())
                && (head == prefix || cfg!(windows) && head.eq_ignore_ascii_case(&prefix))
                && destination
                    .as_ref()
                    .is_none_or(|(len, _, _)| prefix.len() > *len)
            {
                destination = Some((prefix.len(), root, alias));
            }
        }
        let (prefix_len, root, alias) = destination.ok_or_else(invalid)?;
        let suffix = &expanded[prefix_len..];
        if suffix.is_empty()
            || suffix.ends_with(['\\', '/'])
            || suffix.contains(':')
            || suffix.split(['\\', '/']).any(|segment| {
                segment.ends_with(['.', ' '])
                    || segment.starts_with('$')
                    || segment
                        .chars()
                        .any(|c| c.is_control() || "<>\"|?*".contains(c))
                    || reserved_device(segment)
            })
        {
            return Err(invalid());
        }
        let relative = suffix
            .split(['\\', '/'])
            .filter(|segment| !segment.is_empty())
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>()
            .join("\\");
        let mut components = relative.split('\\').peekable();
        fs::create_dir_all(&root)?;
        let mut parent = root.canonicalize()?;
        let filename = loop {
            let component = components.next().ok_or_else(invalid)?;
            if components.peek().is_none() {
                break component;
            }
            parent.push(component);
            match fs::create_dir(&parent) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
            let canonical = parent.canonicalize()?;
            let same_location = canonical == parent
                || (cfg!(windows)
                    && canonical
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&parent.to_string_lossy()));
            if !fs::metadata(&parent)?.is_dir() || !same_location {
                return Err(invalid());
            }
        };
        let target = parent.join(filename);
        match fs::symlink_metadata(&target) {
            Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => {
                return Err(invalid());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        replace_file(&target, data)?;
        Ok(format!("{alias}\\{relative}"))
    }
}

fn reserved_device(segment: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let stem = segment
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|number| {
                matches!(
                    number,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

fn replace_file(target: &Path, data: &[u8]) -> Result<(), VfsError> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let nonce = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let temporary = target.with_file_name(format!(".xray-{}-{nonce}.tmp", std::process::id()));
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = output.write_all(data).and_then(|_| output.sync_all());
    drop(output);
    let result = result.and_then(|_| fs::rename(&temporary, target));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result.map_err(Into::into)
}
