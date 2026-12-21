//! Single-player X-Ray key bindings; IDs and key names come from the reference catalog.
use super::key_catalog::{ACTIONS, KEYS, NOT_BOUND};

#[derive(Clone, Default)]
pub(super) struct KeyBindings {
    slots: std::collections::BTreeMap<i32, [Option<i32>; 2]>,
}

impl KeyBindings {
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    pub fn bind(&mut self, action: &str, key: &str, slot: usize) -> bool {
        let Some(&(_, _, id, group)) = ACTIONS
            .iter()
            .find(|(name, _, _, _)| name.eq_ignore_ascii_case(action))
        else {
            return false;
        };
        let Some(&(_, code)) = KEYS.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)) else {
            return false;
        };
        if slot > 1 {
            return false;
        }
        for &(_, _, other, other_group) in ACTIONS {
            if other != id
                && !((group == "_sp" && other_group == "_mp")
                    || (group == "_mp" && other_group == "_sp"))
            {
                if let Some(keys) = self.slots.get_mut(&other) {
                    for bound in keys {
                        if *bound == Some(code) {
                            *bound = None;
                        }
                    }
                }
            }
        }
        self.slots.entry(id).or_default()[slot] = Some(code);
        true
    }

    pub fn key_name(code: i32) -> Option<&'static str> {
        KEYS.iter()
            .find(|(_, id)| *id == code)
            .map(|(name, _)| *name)
    }

    pub fn action_id(action: &str) -> Option<i32> {
        ACTIONS
            .iter()
            .find(|(name, _, _, _)| name.eq_ignore_ascii_case(action))
            .map(|(_, _, id, _)| *id)
    }

    pub fn set_code(&mut self, action: &str, slot: usize, code: i32) -> bool {
        if code == 0 {
            self.unbind(action, slot)
        } else {
            Self::key_name(code).is_some_and(|key| self.bind(action, key, slot))
        }
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        use std::io::Write;
        let mut contents = String::from("unbindall\n");
        for &(name, _, action, _) in ACTIONS {
            for (slot, command) in ["bind", "bind_sec"].into_iter().enumerate() {
                if let Some(key) = Self::key_name(self.key_for(action, slot as i32)) {
                    use std::fmt::Write as _;
                    writeln!(&mut contents, "{command} {name} {key}").unwrap();
                }
            }
        }
        let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
        std::fs::create_dir_all(parent)?;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        let result = file
            .write_all(contents.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        let result = result.and_then(|()| std::fs::rename(&temp, path));
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }

    pub fn unbind(&mut self, action: &str, slot: usize) -> bool {
        let Some(&(_, _, id, _)) = ACTIONS
            .iter()
            .find(|(name, _, _, _)| name.eq_ignore_ascii_case(action))
        else {
            return false;
        };
        if slot > 1 {
            return false;
        }
        self.slots.entry(id).or_default()[slot] = None;
        true
    }

    pub fn action_for(&self, code: i32) -> i32 {
        ACTIONS
            .iter()
            .filter(|(_, _, _, group)| *group != "_mp")
            .find_map(|(_, _, id, _)| {
                self.slots
                    .get(id)
                    .filter(|slots| slots.contains(&Some(code)))
                    .map(|_| *id)
            })
            .unwrap_or(NOT_BOUND)
    }

    pub fn key_for(&self, action: i32, slot: i32) -> i32 {
        let Some(keys) = self.slots.get(&action) else {
            return 0;
        };
        match slot {
            -1 => keys[0].or(keys[1]).unwrap_or(0),
            0 | 1 => keys[slot as usize].unwrap_or(0),
            _ => 0,
        }
    }

    /// Apply only binding commands; other console commands remain handled by their owners.
    pub fn apply_line(&mut self, line: &str) -> bool {
        let mut words = line.split_whitespace();
        let Some(cmd) = words.next() else {
            return false;
        };
        match cmd.to_ascii_lowercase().as_str() {
            "unbindall" => {
                self.clear();
                true
            }
            "bind" | "bind_sec" => {
                let slot = usize::from(cmd.eq_ignore_ascii_case("bind_sec"));
                words
                    .next()
                    .zip(words.next())
                    .is_some_and(|(action, key)| self.bind(action, key, slot))
            }
            "unbind" | "unbind_sec" => {
                let slot = usize::from(cmd.eq_ignore_ascii_case("unbind_sec"));
                words.next().is_some_and(|action| self.unbind(action, slot))
            }
            _ => false,
        }
    }
}

impl super::HostState {
    pub(super) fn load_binding_profile(&mut self) {
        if let Some(path) = self.binding_profile.as_ref()
            && let Ok(contents) = std::fs::read_to_string(path)
        {
            for line in contents.lines() {
                self.keys.apply_line(line);
            }
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_binding_edit(
    host: *mut std::ffi::c_void,
    operation: i32,
    action: *const std::ffi::c_char,
    slot: i32,
    code: i32,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let host = super::host_from_userdata(host)?;
        match operation {
            0 => {
                host.pending_keys = Some(host.keys.clone());
                Some(1)
            }
            1 => {
                let name = unsafe { super::c_string(action) }?;
                let id = KeyBindings::action_id(name)?;
                Some(
                    host.pending_keys
                        .as_ref()
                        .unwrap_or(&host.keys)
                        .key_for(id, slot),
                )
            }
            2 => {
                let name = unsafe { super::c_string(action) }?;
                let keys = host.pending_keys.get_or_insert_with(|| host.keys.clone());
                Some(i32::from(keys.set_code(name, slot.try_into().ok()?, code)))
            }
            3 => {
                if let Some(keys) = &host.pending_keys {
                    if let Some(path) = &host.binding_profile {
                        if let Err(error) = keys.save(path) {
                            host.logs
                                .push(format!("could not save key bindings: {error}"));
                            return Some(0);
                        }
                    }
                    host.keys = host.pending_keys.take()?;
                }
                Some(1)
            }
            4 => {
                host.pending_keys = None;
                host.backup_keys = None;
                Some(1)
            }
            5 => {
                host.backup_keys = Some(host.pending_keys.as_ref().unwrap_or(&host.keys).clone());
                Some(1)
            }
            6 => {
                host.pending_keys = host.backup_keys.clone();
                Some(1)
            }
            _ => None,
        }
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}
