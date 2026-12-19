# ARGB color conversion recheck

The earlier claim that the UI color conversion swapped red and blue was incorrect.
X-Ray's `color_argb(a, r, g, b)` packs `0xAARRGGBB`, and `_color::set` /
`color_get_R/G/B/A` read red from bits 16-23, green from 8-15, blue from 0-7,
and alpha from 24-31. The Rust `rgba()` function uses those same shifts in RGBA
output order.

The previously described shift list, `[16, 8, 0, 24]`, is identical to the
current extraction order. The earlier edit made the extraction more explicit
and added tests, but did not change color-conversion behavior. Tests using pure
red, green, blue, white, and transparent black did not establish that Lua's
packed values were passed through the production FFI path correctly.

`ui_draw.rs` now tests the production `rgba()` function with `0xFF3A7BC2`,
`0x003A7BC2`, and `0x803A7BC2`. The
`mm_shniaga_builds_from_xml_renders_animates_and_handles_interactions` test also
sets `GetARGB(128, 58, 123, 194)` on a script-created static and checks the
resulting collected `UiDraw::Text` color. This exercises Lua packing, the native
callback, the Rust FFI callback, and the production conversion.

This verifies the color format and its transport; it does not demonstrate a
visual correction to the Anomaly main menu. The normal executable opens the
Rust title menu. The original `MAIN_MNU` constructor remains blocked at
`CUIMessageBoxEx` in `ui_main_menu.script`, so successful color tests must not be
treated as proof that the original menu is rendered.
