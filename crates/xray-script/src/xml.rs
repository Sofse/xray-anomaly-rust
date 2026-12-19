use super::*;
use xray_formats::vfs_bridge::{load_ui_xml_for_viewport_from_vfs, load_xml_from_vfs};
use xray_formats::xml_ui::{LocalizationTable, UiViewport, XmlDocument, XmlNode};
use xray_vfs::normalize_virtual_prefix;

struct XmlView {
    doc: XmlDocument,
    // Preserve the first-segment index at each navigation step. No references
    // into the document survive a change of local root or another ParseFile.
    local: Vec<(String, usize)>,
    result: CString,
}

impl XmlView {
    fn root(&self) -> Option<&XmlNode> {
        self.local
            .iter()
            .try_fold(self.doc.root()?, |node, (path, index)| {
                node.navigate(path, *index)
            })
    }
    fn node(&self, path: &str, index: i32) -> Option<&XmlNode> {
        if path.is_empty() {
            return None;
        }
        self.root()?.navigate(path, index.max(0) as usize)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_xml_open(
    host: *mut c_void,
    dir: *const c_char,
    file: *const c_char,
) -> *mut c_void {
    catch_unwind(AssertUnwindSafe(|| {
        let host = host_from_userdata(host)?;
        let (dir, file) = unsafe { (c_string(dir)?, c_string(file)?) };
        let path = format!("$game_config$/{dir}/{file}");
        let (w, h) = host.viewport;
        let viewport = UiViewport::new(w as f32, h as f32);
        let doc = load_ui_xml_for_viewport_from_vfs(host.vfs.as_ref()?, &path, &viewport)
            .map_err(|e| host.logs.push(format!("{path}: {e}")))
            .ok()?;
        doc.root()?;
        host.trace.push(format!("xml {path}"));
        Some(
            Box::into_raw(Box::new(XmlView {
                doc,
                local: Vec::new(),
                result: CString::default(),
            }))
            .cast(),
        )
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_xml_drop(view: *mut c_void) {
    if !view.is_null() {
        unsafe { drop(Box::from_raw(view.cast::<XmlView>())) }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_xml_node(
    view: *mut c_void,
    path: *const c_char,
    index: c_int,
    navigate: c_int,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let view = unsafe { view.cast::<XmlView>().as_mut() }?;
        if path.is_null() && navigate != 0 {
            if navigate == 2 {
                view.local.pop();
            } else {
                view.local.clear();
            }
            return Some(1);
        }
        let path = unsafe { c_string(path) }?;
        view.node(path, index)?;
        if navigate != 0 {
            view.local.push((path.to_owned(), index.max(0) as usize));
        }
        Some(1)
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_xml_count(
    view: *mut c_void,
    path: *const c_char,
    index: c_int,
    tag: *const c_char,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let view = unsafe { view.cast::<XmlView>().as_ref() }?;
        let path = unsafe { c_string(path) }.unwrap_or("");
        let node = view.node(path, index).or_else(|| view.root())?;
        Some(node.nodes_num(unsafe { c_string(tag) }) as c_int)
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_xml_read(
    view: *mut c_void,
    path: *const c_char,
    index: c_int,
    attr: *const c_char,
) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let view = unsafe { view.cast::<XmlView>().as_mut() }?;
        let node = view.node(unsafe { c_string(path) }?, index)?;
        let value = if attr.is_null() {
            node.read_text()?
        } else {
            node.attr(unsafe { c_string(attr) }?)?
        };
        view.result = CString::new(value).ok()?;
        Some(view.result.as_ptr())
    }))
    .ok()
    .flatten()
    .unwrap_or(c"".as_ptr())
}

fn merge_localization_dir(vfs: &VirtualFileSystem, table: &mut LocalizationTable, lang: &str) {
    let dir = format!("$game_configs$/text/{lang}");
    let Ok(prefix) = normalize_virtual_prefix(&dir) else {
        return;
    };
    let Ok(mut files) = vfs.list_files(&prefix) else {
        return;
    };
    files.sort_by_key(|p| p.to_ascii_lowercase());
    for path in files {
        let rest = path.strip_prefix(&prefix).unwrap_or(&path);
        if !rest.contains('\\')
            && rest.len() > 4
            && rest.as_bytes()[rest.len() - 4..].eq_ignore_ascii_case(b".xml")
            && let Ok(doc) = load_xml_from_vfs(vfs, &path)
        {
            table.merge_doc(&doc);
        }
    }
}

fn ensure_localization(host: &mut HostState) -> Option<&LocalizationTable> {
    if !host.localization_loaded {
        host.localization_loaded = true;
        if let Some(vfs) = &host.vfs {
            let language = host
                .system_ini
                .as_ref()
                .and_then(|ini| ini.read_str("string_table", "language").map(str::to_owned))
                .or_else(|| {
                    load_ltx_tree_from_vfs(vfs, "$game_configs$/localization.ltx", &[])
                        .ok()
                        .and_then(|doc| doc.read_str("string_table", "language").map(str::to_owned))
                })
                .unwrap_or_else(|| "eng".to_owned());
            let mut table = LocalizationTable::new(&language);
            if !language.eq_ignore_ascii_case("eng") {
                merge_localization_dir(vfs, &mut table, "eng");
            }
            merge_localization_dir(vfs, &mut table, &language);
            host.localization = Some(table);
        }
    }
    host.localization.as_ref()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_translate_string(
    host: *mut c_void,
    id: *const c_char,
) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let id_str = unsafe { c_string(id) }.unwrap_or("");
        if id_str.is_empty() {
            return c"".as_ptr();
        }
        let Some(host) = host_from_userdata(host) else {
            return id;
        };
        let translated = ensure_localization(host)
            .map_or(id_str, |table| table.translate(id_str))
            .to_owned();
        if let Ok(cstring) = CString::new(translated) {
            host.last_translation = Some(cstring);
            host.last_translation
                .as_ref()
                .map_or(c"".as_ptr(), |s| s.as_ptr())
        } else {
            id
        }
    }))
    .unwrap_or(c"".as_ptr())
}
