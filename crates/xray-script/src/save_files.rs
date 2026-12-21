use super::{c_string, host_from_userdata};
use std::ffi::{CString, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::UNIX_EPOCH;
use xray_vfs::VfsSource;

type SaveFileVisitor = unsafe extern "C" fn(*mut c_void, *const c_char, u64) -> c_int;

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_list_save_files(
    userdata: *mut c_void,
    mask: *const c_char,
    visitor: SaveFileVisitor,
    context: *mut c_void,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let vfs = host_from_userdata(userdata)?.vfs.as_ref()?;
        let mask = unsafe { c_string(mask) }?.to_ascii_lowercase();
        let paths = vfs.list_files("savedgames").ok()?;
        for path in paths {
            let Some(name) = path.strip_prefix("savedgames\\") else {
                continue;
            };
            if name.contains('\\')
                || !mask
                    .strip_prefix('*')
                    .map_or(name == mask, |suffix| name.ends_with(suffix))
            {
                continue;
            }
            let Ok(VfsSource::LooseFile(file)) = vfs.resolve(&path) else {
                continue;
            };
            let Ok(metadata) = file.metadata() else {
                continue;
            };
            let Ok(name) = CString::new(name) else {
                continue;
            };
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX));
            if unsafe { visitor(context, name.as_ptr(), modified) } == 0 {
                return None;
            }
        }
        Some(1)
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_saved_game_info(
    userdata: *mut c_void,
    name: *const c_char,
    health: *mut f32,
    date: *mut [u32; 7],
) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let host = host_from_userdata(userdata)?;
        let name = unsafe { c_string(name) }?;
        if name.is_empty()
            || matches!(name, "." | "..")
            || name
                .chars()
                .any(|character| character.is_control() || "/\\\\:".contains(character))
        {
            return None;
        }
        let path = format!("savedgames/{name}.scop");
        let bytes = host.vfs.as_ref()?.read_bytes(&path).ok()?;
        let header = xray_formats::scop::ScopSaveFile::parse(&bytes).ok()?.header;
        let time = header.date_time();
        *unsafe { health.as_mut() }? = header.actor_stats.health;
        *unsafe { date.as_mut() }? = [
            time.year,
            time.month,
            time.day,
            time.hour,
            time.minute,
            time.second,
            time.millisecond,
        ];
        host.last_path = Some(CString::new(header.level_name).ok()?);
        Some(host.last_path.as_ref()?.as_ptr())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_delete_save_file(
    userdata: *mut c_void,
    name: *const c_char,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let directory = host_from_userdata(userdata)?.save_directory.as_ref()?;
        let name = unsafe { c_string(name) }?;
        let path = std::path::Path::new(name);
        if path.file_name()?.to_str()? != name
            || name
                .chars()
                .any(|character| character.is_control() || "<>:/\\\\|?*".contains(character))
            || !matches!(
                path.extension()?.to_str()?.to_ascii_lowercase().as_str(),
                "scop" | "scoc" | "dds"
            )
        {
            return None;
        }
        let target = directory.join(name);
        if !std::fs::symlink_metadata(&target).ok()?.is_file() {
            return None;
        }
        std::fs::remove_file(target).ok()?;
        Some(1)
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}
