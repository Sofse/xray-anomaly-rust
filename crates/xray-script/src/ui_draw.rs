use super::*;
use xray_formats::fonts::{FontAlignment, resolve_ui_font_section};

/// A visible widget draw in the virtual UI coordinate system.
#[derive(Debug, PartialEq)]
pub enum UiDraw {
    Texture {
        name: String,
        rect: [f32; 4],
        source: Option<[f32; 4]>,
        color: [f32; 4],
        stretch: bool,
    },
    FrameLine {
        name: String,
        rect: [f32; 4],
        color: [f32; 4],
        vertical: bool,
    },
    Text {
        text: String,
        font: String,
        rect: [f32; 4],
        align: FontAlignment,
        color: [f32; 4],
    },
}

/// Convert X-Ray ARGB u32 color to RGBA [f32; 4] for GPU shaders.
///
/// X-Ray engine uses ARGB format: 0xAARRGGBB
/// - Alpha: bits 24-31
/// - Red:   bits 16-23
/// - Green: bits 8-15
/// - Blue:  bits 0-7
///
/// Returns: [R, G, B, A] where each component is normalized to [0.0, 1.0]
#[inline]
pub(crate) fn rgba(argb: u32) -> [f32; 4] {
    [
        ((argb >> 16) & 0xFF) as f32 / 255.0, // Red from bits 16-23
        ((argb >> 8) & 0xFF) as f32 / 255.0,  // Green from bits 8-15
        (argb & 0xFF) as f32 / 255.0,         // Blue from bits 0-7
        ((argb >> 24) & 0xFF) as f32 / 255.0, // Alpha from bits 24-31
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgba_pure_red() {
        // 0xFFFF0000 = fully opaque red
        assert_eq!(rgba(0xFFFF0000), [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn test_rgba_pure_green() {
        // 0xFF00FF00 = fully opaque green
        assert_eq!(rgba(0xFF00FF00), [0.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn test_rgba_pure_blue() {
        // 0xFF0000FF = fully opaque blue
        assert_eq!(rgba(0xFF0000FF), [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn test_rgba_white() {
        // 0xFFFFFFFF = fully opaque white
        assert_eq!(rgba(0xFFFFFFFF), [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn test_rgba_black_transparent() {
        // 0x00000000 = fully transparent black
        assert_eq!(rgba(0x00000000), [0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn test_rgba_distinct_channels_and_alpha_modes() {
        let rgb = [58.0 / 255.0, 123.0 / 255.0, 194.0 / 255.0];
        assert_eq!(rgba(0xFF3A7BC2), [rgb[0], rgb[1], rgb[2], 1.0]);
        assert_eq!(rgba(0x003A7BC2), [rgb[0], rgb[1], rgb[2], 0.0]);
        assert_eq!(rgba(0x803A7BC2), [rgb[0], rgb[1], rgb[2], 128.0 / 255.0]);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ui_texture(
    host: *mut c_void,
    name: *const c_char,
    rect: *const [f32; 4],
    source: *const [f32; 4],
    color: u32,
    stretch: c_int,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let (Some(host), Some(name), Some(rect)) = (
            host_from_userdata(host),
            unsafe { c_string(name) },
            unsafe { rect.as_ref() },
        ) else {
            return;
        };
        if !rect.iter().all(|v| v.is_finite()) {
            return;
        }
        let source = unsafe { source.as_ref() }
            .copied()
            .filter(|rect| rect.iter().all(|v| v.is_finite()) && rect[2] > 0.0 && rect[3] > 0.0);
        host.ui_draws.push(UiDraw::Texture {
            name: name.to_owned(),
            rect: *rect,
            source,
            color: rgba(color),
            stretch: stretch != 0,
        });
    }));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ui_frame_line(
    host: *mut c_void,
    name: *const c_char,
    rect: *const [f32; 4],
    color: u32,
    vertical: c_int,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let (Some(host), Some(name), Some(rect)) = (
            host_from_userdata(host),
            unsafe { c_string(name) },
            unsafe { rect.as_ref() },
        ) else {
            return;
        };
        if rect.iter().all(|value| value.is_finite()) && rect[2] > 0.0 && rect[3] > 0.0 {
            host.ui_draws.push(UiDraw::FrameLine {
                name: name.to_owned(),
                rect: *rect,
                color: rgba(color),
                vertical: vertical != 0,
            });
        }
    }));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ui_text(
    host: *mut c_void,
    text: *const c_char,
    font: *const c_char,
    rect: *const [f32; 4],
    color: u32,
    align: *const c_char,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let (Some(host), Some(text), Some(font), Some(rect), Some(align)) = (
            host_from_userdata(host),
            unsafe { c_string(text) },
            unsafe { c_string(font) },
            unsafe { rect.as_ref() },
            unsafe { c_string(align) },
        ) else {
            return;
        };
        if !rect.iter().all(|v| v.is_finite()) || rect[2] <= 0.0 || rect[3] <= 0.0 {
            return;
        }
        host.ui_draws.push(UiDraw::Text {
            text: text.to_owned(),
            font: resolve_ui_font_section(font).to_owned(),
            rect: *rect,
            align: FontAlignment::parse_xml_align(align),
            color: rgba(color),
        });
    }));
}
