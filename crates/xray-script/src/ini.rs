use super::*;
use std::fmt::Write as _;

pub(super) struct IniView {
    doc: OwnedLtxDocument,
    save_path: String,
    system_ini_sections: Vec<String>,
    ini_string_cache: HashMap<String, CString>,
    lines: HashMap<String, Vec<CString>>,
    // Flags for save behavior, mirroring C++ CInifile
    read_only: bool,
    save_at_end: bool,
}

impl IniView {
    pub(super) fn new(doc: OwnedLtxDocument, save_path: String, read_only: bool, save_at_end: bool) -> Self {
        let mut sections = doc.sections.keys().cloned().collect::<Vec<_>>();
        sections.sort_unstable();
        Self {
            doc,
            save_path,
            system_ini_sections: sections,
            ini_string_cache: HashMap::new(),
            lines: HashMap::new(),
            read_only,
            save_at_end,
        }
    }

    pub(super) fn read_str(&self, section: &str, key: &str) -> Option<&str> {
        self.doc.read_str(section, key)
    }

    pub(super) fn set_save_at_end(&mut self, value: bool) {
        self.save_at_end = value;
    }

    pub(super) fn set_read_only(&mut self, value: bool) {
        self.read_only = value;
    }

    pub(super) fn should_auto_save(&self) -> bool {
        !self.read_only && self.save_at_end
    }

    fn serialize(&mut self) -> Result<String, &'static str> {
        let mut output = String::new();
        for section in self.system_ini_sections.clone() {
            if section.contains(['\r', '\n', ']', '\0']) {
                return Err("unrepresentable INI section");
            }
            write!(output, "[{section}]\r\n").unwrap();
            // The C++ writer emits the resolved DATA, including inherited keys.
            let keys = self.keys(&section).to_vec();
            for key in keys {
                let key = key.to_str().map_err(|_| "unrepresentable INI key")?;
                if key.is_empty() {
                    continue;
                }
                if key.contains(['\r', '\n', '=']) {
                    return Err("unrepresentable INI key");
                }
                let value = self.doc.read_str(&section, key).unwrap_or_default();
                if value.contains(['\r', '\n', '\0']) {
                    return Err("unrepresentable INI value");
                }
                let mut decorated = String::new();
                let mut quoted = false;
                let mut chars = value.chars().peekable();
                while let Some(c) = chars.next() {
                    decorated.push(c);
                    if c == '"' {
                        quoted = !quoted;
                    }
                    // Values decoded by the existing Rust loader may already have the separator space.
                    if c == ',' && !quoted && !chars.peek().is_some_and(|c| c.is_whitespace()) {
                        decorated.push(' ');
                    }
                }
                let line = format!("        {key:<32} = {decorated}");
                output.push_str(line.trim_end());
                output.push_str("\r\n");
            }
            // IWriter::w_string(" ") ends each section with a blank line.
            output.push_str(" \r\n");
        }
        Ok(output)
    }

    fn keys(&mut self, section: &str) -> &[CString] {
        // xr_ini.cpp sorts effective keys after merging parents. Resolve
        // values via the same inherited lookup used for named reads.
        self.lines.entry(section.to_owned()).or_insert_with(|| {
            let mut keys = std::collections::BTreeSet::new();
            let mut pending = vec![section];
            let mut visited = HashSet::new();
            while let Some(name) = pending.pop() {
                if visited.insert(name)
                    && let Some(s) = self.doc.sections.get(name)
                {
                    keys.extend(s.entries.keys());
                    pending.extend(s.parents.iter().map(String::as_str));
                }
            }
            keys.into_iter()
                .filter_map(|s| CString::new(s.as_bytes()).ok())
                .collect()
        })
    }
}

impl Drop for IniView {
    fn drop(&mut self) {
        // Note: Automatic save on drop is handled via xray_rust_ini_drop_with_save
        // which is called by the C++ wrapper XrayScriptIni destructor.
        // This ensures VFS access is available for the save operation.
    }
}

// One stable allocation per file. system_ini is owned by the VM host, other
// views are owned by their Luabind userdata. No borrow survives a callback.
fn ini_view<'a>(p: *mut c_void) -> Option<&'a mut IniView> {
    unsafe { p.cast::<IniView>().as_mut() }
}

// CSE_Abstract::spawn_ini reads the entity's inline LTX without a backing file.
#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_spawn_ini(text: *const c_char) -> *mut c_void {
    catch_unwind(AssertUnwindSafe(|| {
        let source = xray_core::ltx_loader::LoadedLtxSource {
            virtual_path: String::new(),
            depth: 0,
            text: unsafe { c_string(text) }?.to_owned(),
        };
        let doc = OwnedLtxDocument::from_sources(&[source]);
        Some(Box::into_raw(Box::new(IniView::new(doc, String::new(), true, false))).cast())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_open(userdata: *mut c_void, path: *const c_char) -> *mut c_void {
    catch_unwind(AssertUnwindSafe(|| {
        let host = host_from_userdata(userdata)?;
        let name = unsafe { c_string(path) }?;
        let path = format!("configs/{name}");
        let vfs = host.vfs.as_ref()?;
        let doc = load_ltx_tree_from_vfs(vfs, &path, &[])
            .map_err(|e| host.logs.push(format!("{path}: {e}")))
            .ok()?;
        host.trace.push(format!("ini {path}"));
        let save_path = vfs
            .update_path("$game_config$", name)
            .unwrap_or_else(|| format!("$game_config$/{name}"));

        // Match C++ CInifile default constructor behavior:
        // CInifile(szFileName, ReadOnly=TRUE, bLoad=TRUE, SaveAtEnd=TRUE)
        // But when opened from Lua with ini_file constructor, should be writable
        let read_only = false;  // Allow writes from Lua
        let save_at_end = true; // Auto-save on destruction by default

        Some(Box::into_raw(Box::new(IniView::new(doc, save_path, read_only, save_at_end))).cast())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_save_as(
    userdata: *mut c_void,
    view: *mut c_void,
    path: *const c_char,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let host = host_from_userdata(userdata)?;
        let ini = ini_view(view)?;
        let path = unsafe { c_string(path) }?;
        if !path.is_empty() {
            ini.save_path = path.to_owned();
        }
        let result = ini.serialize().map_err(str::to_owned).and_then(|contents| {
            host.vfs
                .as_ref()
                .ok_or_else(|| "no game VFS is attached".to_owned())?
                .write_mounted_file(&ini.save_path, contents.as_bytes())
                .map_err(|error| error.to_string())
        });
        match result {
            Ok(path) => {
                host.trace.push(format!("ini saved {path}"));
                Some(1)
            }
            Err(error) => {
                host.logs
                    .push(format!("ini_file:save_as({}): {error}", ini.save_path));
                Some(0)
            }
        }
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_drop(view: *mut c_void) {
    if !view.is_null() {
        unsafe { drop(Box::from_raw(view.cast::<IniView>())) }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_drop_with_save(userdata: *mut c_void, view: *mut c_void) {
    if view.is_null() {
        return;
    }

    catch_unwind(AssertUnwindSafe(|| {
        let mut ini = unsafe { Box::from_raw(view.cast::<IniView>()) };

        // Reproduce C++ CInifile::~CInifile behavior:
        // if (!m_flags.test(eReadOnly) && m_flags.test(eSaveAtEnd)) { save_as(); }
        if ini.should_auto_save() {
            let host = host_from_userdata(userdata)?;
            let result = ini.serialize().map_err(str::to_owned).and_then(|contents| {
                host.vfs
                    .as_ref()
                    .ok_or_else(|| "no game VFS is attached".to_owned())?
                    .write_mounted_file(&ini.save_path, contents.as_bytes())
                    .map_err(|error| error.to_string())
            });

            match result {
                Ok(path) => {
                    host.trace.push(format!("ini auto-saved on drop: {path}"));
                }
                Err(error) => {
                    // Match C++ behavior: Log("!Can't save inifile:", m_file_name)
                    host.logs.push(format!("!Can't save inifile: {}: {error}", ini.save_path));
                }
            }
        }
        // ini is dropped here
        Some(())
    }))
    .ok();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_set_save_at_end(view: *mut c_void, value: c_int) {
    catch_unwind(AssertUnwindSafe(|| {
        ini_view(view)?.set_save_at_end(value != 0);
        Some(())
    }))
    .ok();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_set_read_only(view: *mut c_void, value: c_int) {
    catch_unwind(AssertUnwindSafe(|| {
        ini_view(view)?.set_read_only(value != 0);
        Some(())
    }))
    .ok();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_key(
    view: *mut c_void,
    section: *const c_char,
    index: usize,
) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let section = unsafe { c_string(section) }?;
        Some(ini_view(view)?.keys(section).get(index)?.as_ptr())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_section_exists(
    userdata: *mut c_void,
    section: *const c_char,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(section) = (unsafe { c_string(section) }) else {
            return 0;
        };
        ini_view(userdata).is_some_and(|ini| ini.doc.sections.contains_key(section)) as c_int
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_line_exists(
    userdata: *mut c_void,
    section: *const c_char,
    line: *const c_char,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(section), Some(line)) = (unsafe { c_string(section) }, unsafe { c_string(line) })
        else {
            return 0;
        };
        ini_view(userdata).is_some_and(|ini| ini.doc.read_str(section, line).is_some()) as c_int
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_value(
    userdata: *mut c_void,
    section: *const c_char,
    line: *const c_char,
) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(section), Some(line)) = (unsafe { c_string(section) }, unsafe { c_string(line) })
        else {
            return std::ptr::null();
        };
        let Some(host) = ini_view(userdata) else {
            return std::ptr::null();
        };
        let Some(value) = host.doc.read_str(section, line).map(str::to_owned) else {
            return std::ptr::null();
        };
        let key = format!("{section}\0{line}");
        let cached = host
            .ini_string_cache
            .entry(key)
            .or_insert_with(|| CString::new(value).unwrap_or_default());
        cached.as_ptr()
    }))
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_section_count(userdata: *mut c_void) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        ini_view(userdata)
            .map(|host| host.system_ini_sections.len())
            .unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_section_at(
    userdata: *mut c_void,
    index: usize,
) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(host) = ini_view(userdata) else {
            return std::ptr::null();
        };
        let Some(name) = host.system_ini_sections.get(index) else {
            return std::ptr::null();
        };
        let key = format!("\0section\0{name}");
        let cached = host
            .ini_string_cache
            .entry(key)
            .or_insert_with(|| CString::new(name.as_str()).unwrap_or_default());
        cached.as_ptr()
    }))
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_line_count(
    userdata: *mut c_void,
    section: *const c_char,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(section) = (unsafe { c_string(section) }) else {
            return 0;
        };
        ini_view(userdata)
            .map(|ini| ini.keys(section).len())
            .unwrap_or(0)
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_update_path(
    userdata: *mut c_void,
    alias: *const c_char,
    suffix: *const c_char,
) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let host = host_from_userdata(userdata)?;
        let value = host
            .vfs
            .as_ref()?
            .update_path(unsafe { c_string(alias) }?, unsafe { c_string(suffix) }?)?;
        host.last_path = Some(CString::new(value).ok()?);
        Some(host.last_path.as_ref()?.as_ptr())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_write(
    view: *mut c_void,
    section: *const c_char,
    key: *const c_char,
    value: *const c_char,
    replace: c_int,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let ini = ini_view(view)?;
        let (section, key, value) =
            unsafe { (c_string(section)?, c_string(key)?, c_string(value)?) };
        if replace == 0 && ini.doc.read_str(section, key).is_some() {
            return None;
        }
        let entry = ini.doc.sections.entry(section.into()).or_insert_with(|| {
            ini.system_ini_sections.push(section.into());
            ini.system_ini_sections.sort_unstable();
            xray_core::ltx_loader::OwnedLtxSection {
                name: section.into(),
                ..Default::default()
            }
        });
        entry.entries.insert(key.into(), value.into());
        // Other sections can inherit this value.
        ini.lines.clear();
        ini.ini_string_cache.clear();
        Some(1)
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ini_view_flags() {
        let doc = OwnedLtxDocument::default();
        let save_path = "test.ltx".to_string();

        // Test default flags
        let ini_writable = IniView::new(doc.clone(), save_path.clone(), false, true);
        assert!(!ini_writable.read_only);
        assert!(ini_writable.save_at_end);
        assert!(ini_writable.should_auto_save());

        // Test readonly
        let ini_readonly = IniView::new(doc.clone(), save_path.clone(), true, true);
        assert!(ini_readonly.read_only);
        assert!(ini_readonly.save_at_end);
        assert!(!ini_readonly.should_auto_save()); // readonly blocks auto-save

        // Test save_at_end disabled
        let ini_no_save = IniView::new(doc.clone(), save_path.clone(), false, false);
        assert!(!ini_no_save.read_only);
        assert!(!ini_no_save.save_at_end);
        assert!(!ini_no_save.should_auto_save());

        // Test mutability
        let mut ini_mutable = IniView::new(doc.clone(), save_path.clone(), false, false);
        assert!(!ini_mutable.should_auto_save());

        ini_mutable.set_save_at_end(true);
        assert!(ini_mutable.should_auto_save());

        ini_mutable.set_read_only(true);
        assert!(!ini_mutable.should_auto_save()); // readonly blocks
    }

    #[test]
    fn test_ini_view_c_plus_plus_behavior() {
        // Reproduce C++ CInifile default constructor:
        // CInifile(szFileName, ReadOnly=TRUE, bLoad=TRUE, SaveAtEnd=TRUE)
        // But Lua-opened files should be writable by default

        let doc = OwnedLtxDocument::default();
        let save_path = "lua_opened.ltx".to_string();

        // Lua ini_file() constructor behavior
        let lua_ini = IniView::new(doc.clone(), save_path.clone(), false, true);
        assert!(!lua_ini.read_only); // Writable from Lua
        assert!(lua_ini.save_at_end);  // Auto-save enabled
        assert!(lua_ini.should_auto_save());

        // system_ini behavior (read-only, no auto-save)
        let system_ini = IniView::new(doc.clone(), "system.ltx".to_string(), true, false);
        assert!(system_ini.read_only);
        assert!(!system_ini.save_at_end);
        assert!(!system_ini.should_auto_save());
    }
}
