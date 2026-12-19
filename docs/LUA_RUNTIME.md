# Lua runtime: C++ reference and Anomaly bootstrap status

## C++ reference

The vendored engine source identifies its Lua runtime as **LuaJIT 2.0.4** in
`src/3rd party/luajit-2/src/luajit.h` (`LUAJIT_VERSION_NUM == 20004`). Its normal
`CScriptStorage::reinit` path in `src/xrServerEntities/script_storage.cpp` creates a Lua state,
opens the LuaJIT standard libraries, then calls `luaopen_lua_extensions` and
`disable_os_funcs`. The latter removes `os.execute`, `os.rename`, `os.remove`, `os.exit`, and
`io.popen`. A separate compile-time `USE_LUAJIT_ONE` path opens libraries individually.

`CScriptEngine::init` in `src/xrServerEntities/script_engine.cpp` initializes storage, opens
luabind, installs error/panic handlers and class registrators, configures auto-loading, and calls
`load_common_scripts`. `CScriptStorage::do_file` in `script_storage.cpp` reads from X-Ray's VFS,
can apply configured unlocalizers, and evaluates scripts in engine-managed namespaces. The engine
also supports lazy loading and callbacks; a plain Lua `require` is only one part of that model.

`CScriptEngine::script_register` in `src/xrServerEntities/script_engine_script.cpp` registers
`log`, `time_global`, `time_global_async`, `bit_and`, `bit_or`, `bit_xor`, `bit_not`, `editor`,
`user_name`, `prefetch`, error/stack helpers, scope-radii support, and `profile_timer`. Other
registrators expose the world, ALife simulator, entities, inventory, physics, UI, and gameplay.
The separate `lua_extensions` library opens additional modules, including `lfs` and `marshal`;
debug builds can add more libraries and debugger integration.

## Rust implementation

`crates/xray-script` builds the repository's bundled LuaJIT 2.0.4 as a static library on the
Windows MSVC target. Its build script copies the source into Cargo's `OUT_DIR`, runs the bundled
MSVC build, and compiles `native/lua_bridge.c`. This keeps DynASM-generated headers and objects
out of the source tree. Native LuaJIT API entry is serialized across VM instances; callbacks do
not reacquire that lock. The C bridge contains protected `lua_cpcall` boundaries for
initialization, loading, running, and calling chunks. Lua callback code that can raise Lua errors
stays in C; Rust callbacks exchange host data, opaque handles and status codes, and catch
Rust panics at the FFI edge.

`ScriptEngine` owns one persistent state and can run either the basic Rust scripting mode or
`prepare_anomaly_bootstrap` / `bootstrap_anomaly`. The Anomaly path opens the bundled native Lua
extensions and Luabind, installs the Rust host callbacks and the subset of exports implemented so
far, connects namespace loading to the game VFS, then executes `_G`, configured class registrators,
the generated object-factory ID table and `common.script` in C++ order. Script bytes are passed
unchanged, preserving legacy Windows-1251 comments and strings. `EngineRuntime` exposes an
explicit bootstrap entry point; a successful bootstrap report does not mean every requested native
class was exported or that gameplay is compatible.

| Global or capability | Rust status | Reference / limitation |
| --- | --- | --- |
| LuaJIT / standard libraries | Implemented | Bundled LuaJIT 2.0.4. |
| `lua_extensions`, `lfs`, `marshal` | Opened through the native shim | Debugger and optional debug-only socket/Panda initialization are not reproduced. |
| Luabind and `setup_callbacks` | Luabind opens; host-safe error, cast, `pcall`, and panic callbacks are installed | Callback behavior and X-Ray stack diagnostics are not identical to C++ yet. |
| `command_line`, `editor` | Available before `_G` | Rust host implementations cover the bootstrap needs, not every C++ game export. |
| `vector`, `game.CTime` | Partial native proxies | Implements bootstrap operations and tested time serialization behavior; not the complete C++ method surface. |
| `CScriptIniFile`, `CConsole` | Partial VFS-backed proxies | INI reads used by `_G` work; console implements the `_G` startup command and updates the Rust renderer setting. |
| object factory / `clsid_table` | C++ built-in inventory generated from source; configured script registrators invoked | The run still reports 72 unresolved client classes and one failed server import, so many registrations are skipped and object creation is not at parity. |
| VFS namespace loading / auto-loader | Integrated for the observed stock path | Full reload, unlocalizer, error stack, callback and thread policies remain incomplete. |
| save integration | Engine integration | The runtime saves actor and inventory state through paired SCOP/SCOC files. See [the world item lifecycle report](RAPPORT_OBJETS_MONDE_20261218.md). |

## Initial bootstrap observations

These observations come from the initial bootstrap probe. Later work added actor and item exports, Lua UI drawing and the experimental New Game path. See [PORTING_STATUS.md](PORTING_STATUS.md) for subsequent scenarios and open compatibility gaps.
The original files completed in the order _G, class_registrator, ui_main_menu, utils_xml,
ui_options and game_registrator. Both configured registrators returned and the common script
_G was already cached. The VM verified all 183 published IDs. The first client class missing
is ce_smart_zone. The import of axr_main failed on line 19 during first-run preset loading,
which interrupted sim_squad_scripted. The profile requested 55 settings and 48 were rejected.

The registered MAIN_MNU creator reads the installed XML and reaches InitMMShniaga
in ui_main_menu.script line 44 after InitStatic. An independent XML fixture exercises
generic static widgets from the Lua dialog tree through DX12 texture and glyph draws.
A separate probe of xr_effects stops at particles_object. Bootstrap remains opt-in.
The C++ -nojit and debugger options remain open.

## Remaining C++ surface to reproduce

The measured blockers, observed order and next parity backlog are maintained in
[`ANOMALY_LUA_BOOTSTRAP.md`](ANOMALY_LUA_BOOTSTRAP.md). The all-script lexical usage inventory is
`anomaly_1_5_2_lua_manifest.json`. Generate it locally as described in [the bootstrap guide](ANOMALY_LUA_BOOTSTRAP.md). The manifest deliberately
labels call targets as unresolved lexical symbols rather than claiming they map to C++ exports.

## Source provenance and notices

- X-Ray code and adaptations are covered by the repository’s [GSC Game World notice](../License.txt). The native compatibility layer credits Dmitriy Iassenev for calendar arithmetic from [date_time.cpp](../src/xrGame/date_time.cpp).
- See the vendored notices for [LuaJIT](../src/3rd%20party/luajit-2/src/luajit.h), [Luabind](../src/3rd%20party/luabind/luabind.hpp) and [Lua Marshal](../src/3rd%20party/lua-extensions/lmarshal.c). The [LuaFileSystem source](../src/3rd%20party/lua-extensions/lfs.c) credits the Kepler Project. Its license is published with [LuaFileSystem](https://lunarmodules.github.io/luafilesystem/license.html).
- The key catalog combines X-Ray action IDs with [DirectInput keyboard constants](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee418641(v=vs.85)). The generator reads a local `dinput.h`.

## Tests

Set `XRAY_ANOMALY_ROOT` to the Anomaly installation and run
`cargo test --manifest-path crates/Cargo.toml -p xray-script --test anomaly_bootstrap_probe -- --nocapture`
for the ordered stock-asset bootstrap assertions. Building this crate currently requires Windows
with Visual Studio C++ Build Tools and the Windows MSVC Rust target; other targets fail with an
explicit build-script message rather than silently selecting a different Lua version.
