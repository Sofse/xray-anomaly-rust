# X-Ray Monolith — Rust engine for Anomaly

[Jump attacks](docs/AI_PARITY_IMPLEMENTATION.md#attaques-sautées) · Dogs, cats and pseudodogs use the level graph for the run-up and the character controller for flight and landing. The Cordon tests exercise the original motion clips and damage tables. Interactive gameplay checks are pending.

[Combat decisions](docs/AI_PARITY_IMPLEMENTATION.md#panique-et-repli) · Stalkers and mutants use the six stock evaluation tables to weigh nearby support against visible threats. In the Cordon test, a flesh retreats, counterattacks after a wound and resumes its squad order.

[Mutant combat](docs/AI_PARITY_IMPLEMENTATION.md#mutants) · Mutants prioritize known threats within their home territory. Cordon tests check pursuit, attack timing, damage and return to the squad objective for dog, cat, tushkano and flesh packs.

[Lua navigation](docs/AI_PARITY_IMPLEMENTATION.md#navigation-lua) · The host resolves level vertices and individual restrictions. Stalkers follow scripted orders on the directed AI graph, yield to combat and rebuild their routes after a save.

[AI parity report](docs/AI_PARITY_IMPLEMENTATION.md) · NPCs now distinguish losing sight from exceeding their effective detection range. The last seen position stays fixed during the configured visibility delay. The Cordon test exercises this combat loop with stock assets.

The [Lua API map](docs/LUA_API_DEPENDENCIES.md) links installed scripts to native export candidates. [Generated bindings](docs/CPP_RUST_GENERATORS.md) expose Rust vector math to LuaJIT. The [differential test](docs/CPP_RUST_DIFFERENTIAL_TESTS.md) compares ten cases against the original xrCore header.

[Version française](README.fr.md) · [Changelog](CHANGELOG.md)

Parity recovery (2026-12-21): sandbox prototypes from legacy worktree `ac27fc6` were **not** merged wholesale; see [`parity/integration/INTEGRATION_REPORT.md`](parity/integration/INTEGRATION_REPORT.md). GitHub `ai-development` already hosts the full stalker/mutant ALife stack via `npc_combat` and squads.

Recent WIP on `ai-development`: NPC combat memory persistence, Lua load/save listing, pause-menu bindings with stock-key fallback, and documented playable-path checks in [`docs/RELEASE_PLAYABLE_VALIDATION.md`](docs/RELEASE_PLAYABLE_VALIDATION.md) (visible-window observations, not automated live parity).

Stalkers and mutants now face the heading used by navigation and combat. Session spawn updates the player’s online state for AI perception. The Cordon dog encounter checks pursuit and bite damage without manually enabling the player. Visual confirmation in gameplay remains pending.

[Live object lookup](docs/LIVE_OBJECT_API_IMPLEMENTATION.md) lets original Lua scripts read the position and navigation vertex of an online client. Installed-data tests cover squad creation, movement, item removal, restoration and a level change. The C++ comparison still shows differences at spawn.

When a Cordon squad arrives, Anomaly’s Lua scripts assign individual jobs to its stalkers. Online guards follow the level navigation graph to their posts. Saves retain the job and patrol waypoint. At a fixed guard post, the stalker faces the look point chosen by Anomaly’s Lua movement manager. Online stalkers now use installed skeletal animation cycles for forward walking and relaxed standing at fixed guard posts. When a stalker carries a weapon in hand, its world model follows the animated hand bones while walking or standing guard. At fixed posts, Lua can also tell the guard to sling a compatible weapon or leave it out of view. Stationary guards now change their gaze on the schedule defined by the patrol points. Saving preserves the remaining wait. At `esc_smart_terrain_5_7` in the Cordon, a squad member can now walk to an assigned camp seat and use its seated animation while another stands guard. Camp residents play the installed entry motion before the idle loop. Saves preserve progress through both phases. When Lua reassigns a seated stalker, the stalker stands up before walking to the new destination. A save made mid-motion preserves the pose and the new order. On multi-point Cordon patrols, stalkers can stop, face a Lua-selected target and resume their route when the wait ends. Reloading preserves the waypoint and remaining wait.

Cordon squads now keep their arrival time across saves even when Lua accepts a nearby graph vertex. Squads waiting for a free destination also retain their next retry time. At Cordon home sites, online mutant packs spread out and walk between individual destinations chosen within the Lua home radii. Saving preserves each member’s destination and rest timer. Dogs can slow down to sniff on short walks around their home. Reloading preserves the current gait and the number of short walks left in the sequence. Injured mutants use the walking speed and animation configured for their species.

Armed stalkers use their weapon’s animation slot to aim, fire and reload. Recoil starts when a shot consumes a round.

New Cordon stalkers draw their identity, faction, model, rank, reputation and money from the installed character profiles. These values survive a save and reload. Anomaly’s Lua loadout script chooses their equipment. Saves preserve each item’s owner, ammunition and attachments.

The host now populates the Cordon with common stalker and bandit squads and mutant packs through Anomaly’s Lua scripts. Online members walk the links in `level.ai`. Saves retain the terrain cooldowns and each group’s origin.

The Rust ALife API can register a squad, bind living members and accept a destination through `order_squad_travel`. Online groups follow their commander. Offline groups move between vertices on one level of `game.graph`. A save retains the current position, destination and speed. Run `cargo test --manifest-path crates/Cargo.toml -p xray-engine --test world_alife_integration squad_lifecycle` for the synthetic two-member scenario. The [Cordon ALife scenario](docs/RAPPORT_ALIFE_LUA_TASKS.md) runs Anomaly’s Lua target selection against 21 installed Smart Terrains and restores the reservation in a fresh runtime.

A Rust port of the **X-Ray 1.6 / S.T.A.L.K.E.R. Anomaly (Monolith)** engine runtime (`crates/`), featuring a bindless **DirectX 12 (Shader Model 6.6)** 7-stage render graph, **pure-Rust Ogg Vorbis I / WASAPI 3D spatial audio**, native **3-tier P2P co-op multiplayer** (no third-party VPN drivers required), native VFS streaming of `.db*`/`.xdb*`/gamedata assets, first-person ballistic combat, interactive Inventory/PDA UI, and synchronized co-op level transitions.

This development update targets a local Anomaly 1.5.2 installation. It adds an experimental Lua menu and New Game path, actor and item lifecycle support, paired quicksaves and cold restart, and data-driven weapon and HUD behavior. The [porting status](docs/PORTING_STATUS.md) records the scenarios exercised with installed game data.

> For a deep dive into crate boundaries, the render graph pass order, and state machines, see the **[Architecture Guide](docs/ARCHITECTURE.md)**.

---

## Table of Contents

- [Workspace Architecture](#workspace-architecture)
- [Prerequisites](#prerequisites)
- [Build and verification](#build-and-verification)
- [CLI Usage Guide](#cli-usage-guide)
- [Controls](#controls)
- [Native P2P Co-Op Multiplayer](#native-p2p-co-op-multiplayer)
- [Visual & Audio Subsystems](#visual--audio-subsystems)
- [Compatibility limits](#compatibility-limits)
- [License and credits](#license-and-credits)

---

## Workspace Architecture

The Rust engine is organized as a Cargo workspace under [`crates/Cargo.toml`](crates/Cargo.toml):

| Crate | Role |
| --- | --- |
| [`xray-core`](crates/xray-core/Cargo.toml) | Zero-copy LTX parser, multi-parent inheritance, **DLTX** mod diff/override/tombstone resolution, `#include`/wildcard loader, and concurrent `shared_str` string table. |
| [`xray-core-ffi`](crates/xray-core-ffi/Cargo.toml) | Optional C ABI `cdylib` wrapper around `xray-core` with generational handle safety. |
| [`xray-vfs`](crates/xray-vfs/Cargo.toml) | Win32 memory-mapped `.db*` / `.xdb*` Chunk 666 archive reader, pure-Rust **LZO1X** & **LZHuf** decompressors, `$game_*$` alias resolver, and `gamedata/` priority layering. |
| [`xray-formats`](crates/xray-formats/Cargo.toml) | Pure-Rust binary/config codecs for `level` / `level.geom` / `level.cform` (BVH + SAT), `level.hom` (`OccRasterizer`), `ogf` / `omf` / skinning, `details`, `particles.xr`, `shaders.xr`, `sun` CSM, `weather`, `lanims`, `gamemtl.xr`, `level.som` / `snd_static`, `ai_graph` / `game.graph`, `all.spawn` / `spawn_overlays`, `.scop` saves, `.scoc` Lua marshal state, UI XML DOM & bitmap fonts, and `world_maps`. |
| [`xray-render-dx12`](crates/xray-render-dx12/Cargo.toml) | DirectX 12 SM 6.6 bindless renderer, DAG Render Graph barrier compiler, transient heap aliasing, 3-split CSM shadows, deferred MRT + SSFX volumetric lighting, filmic postprocessing, weather/particles/wallmarks, and `UiCanvas`. |
| [`xray-net`](crates/xray-net/Cargo.toml) | Reliable UDP co-op protocol (`HostSession` / `ClientSession`), 32-bit ACK bitmask reliability, RFC 5389 STUN hole punching, XRRL fallback relay, and synchronous `LevelChangeNotice` handshakes. |
| [`xray-audio`](crates/xray-audio/Cargo.toml) | Pure-Rust OggS + Vorbis I stream decoder, `xr_sound` metadata parser, `level.som` occlusion + 3D spatial attenuation/panning, 48 kHz software mixer, and Windows WASAPI backend with headless fallback. |
| [`xray-script`](crates/xray-script/Cargo.toml) | LuaJIT and Luabind, VFS-backed Lua namespaces, native compatibility bindings, Lua UI, and writable INI views. |
| [`xray-engine`](crates/xray-engine/Cargo.toml) | Standalone runtime & binary (`xray-engine.exe`) combining Win32 windowing, input, 60 Hz capsule/BVH physics, ALife & co-op sync, HUD weapons & ballistics, Inventory/PDA/Dialogue UI, dynamic level transitions, audio, and DX12 rendering. |

---

## Prerequisites

- **OS:** Windows 10 (1903+) / Windows 11 (x86_64) with DirectX 12 (Feature Level 12_0 / Shader Model 6.6 capable GPU) and WASAPI audio.
- **Toolchain:** Rust stable for `x86_64-pc-windows-msvc`, Visual Studio Build Tools with the C++ x64 toolchain, and the Windows SDK. Verified with Cargo 1.100.0.
- **Runtime shaders:** DirectX Shader Compiler (`dxc.exe` and its companion DLLs) from the Windows SDK, discoverable via `DXC_PATH` (full executable path), SDK locations, or `PATH`. Required for rendered execution; headless mode skips DX12.
- **Game data:** Use an existing Anomaly 1.5.2 installation for the original Lua menu, level play and stock-data tests. Point the engine at its `fsgame.ltx` to mount local archives and loose files.

---

## Build and verification

Build the optimized release executable (`crates/target/release/xray-engine.exe`, thin LTO, `opt-level = 3`):

```powershell
cargo build --release --locked --manifest-path crates/Cargo.toml -p xray-engine --bin xray-engine
```

From `crates/`, the equivalent short command is `cargo build --release -p xray-engine`. Use `--offline` only with dependencies already cached. Headless execution below exercises the runtime loop without GPU rendering or a loaded game level.

Verify headless execution (60 frames):

```powershell
crates/target/release/xray-engine.exe --headless --max-frames 60
```

Run the workspace checks from the repository root. Asset-dependent probes require `XRAY_ANOMALY_ROOT`, and some also require explicit selection of ignored tests.

```powershell
cargo check --locked --manifest-path crates/Cargo.toml --workspace --all-targets
cargo test --locked --manifest-path crates/Cargo.toml --workspace --no-fail-fast
```

---

## CLI Usage Guide

`crates/xray-engine/src/main.rs` supports classic X-Ray launch flags alongside standalone runtime options:

```text
xray-engine [OPTIONS]

OPTIONS:
  -fsltx <path>         Path to fsgame.ltx (default: ./fsgame.ltx if present)
  -level <name>         Level name or vpath (e.g. l01_escape or levels/l01_escape)
  -save <name>          Saved game name or .scop vpath (e.g. quicksave)
  -connect <ip[:port]>  Connect to co-op host (default port 5445)
  --host [port]         Listen as co-op host (default port 5445)
  --nickname <name>     Player nickname for co-op sessions (default: Stalker)
  --width <px>          Window width (default: 1280)
  --height <px>         Window height (default: 720)
  --no-vsync            Disable VSync swapchain present
  --headless            Create hidden window without DX12 initialization
  --original-menu       Run the experimental original Lua menu
  --max-frames <n>      Exit cleanly after rendering <n> frames
  -h, --help            Print help message
```

### Common Launch Examples

```powershell
# Open the original Lua menu
crates\target\release\xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx --original-menu

# Launch Cordon from an existing Anomaly installation
crates\target\release\xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level l01_escape

# Load a saved .scop game at 1920x1080 without VSync
crates\target\release\xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level l01_escape -save quicksave --width 1920 --height 1080 --no-vsync

# Host a 2+ player co-op session in Zaton on UDP port 5445
crates\target\release\xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level zaton --host 5445 --nickname Host

# Join the current CLI host over IPv4
crates\target\release\xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level zaton -connect 192.168.1.42:5445 --nickname Guest
```

---

## Controls

| Input | Action |
| --- | --- |
| `W` / `A` / `S` / `D` | Move |
| `Shift` / `Ctrl` / `Space` | Sprint / Crouch / Jump |
| `LMB` / `RMB` | Fire / Aim Down Sights (ADS with FOV zoom & crosshair auto-hide) |
| `R` / `1`–`6` | Reload / Swap Weapon Slots 1–6 |
| `Tab` or `I` | Toggle Inventory & Equipment Grid (drag-and-drop equip, right-click consumables) |
| `P` | Toggle PDA (level minimap, co-op peer radar, active story quests) |
| `E` | Interact (NPC/Trader dialogue, item pickup, confirm Level Transition) |
| `Delete` | Drop the selected inventory item |
| `F5` | Write the current world to `savedgames/quicksave.scop` under the configured appdata root, with the player inventory in the paired `.scoc` file |
| `Esc` | Dismiss active modal / menu |

---

## Native P2P Co-Op Multiplayer

`xray-net` provides built-in P2P networking with **zero third-party virtual LAN drivers (no Radmin/Hamachi required)**:

The library exposes three transport tiers; the shipped CLI currently wires direct sessions only:

1. **Tier 1 — IPv6 direct UDP:** supported by `TransportConfig` and the session API. An IPv6 client is selected by an IPv6 `-connect` address, but `--host` currently calls `HostSession::new(port, false)` and binds IPv4. IPv6 hosting requires library integration.
2. **Tier 2 — STUN / UDP hole punching:** `HolePunchCoordinator` implements endpoint discovery and punching. The binary does not invoke it or expose rendezvous configuration. Success depends on NAT behavior; arbitrary CGNAT traversal is not guaranteed.
3. **Tier 3 — XRRL relay:** `RelayServer` / `RelayClient` implement relay datagrams. A reachable relay and library integration are required; the binary has no relay flag or automatic fallback.

For the available CLI path, host with `--host 5445` and join with `-connect <host IPv4>:5445`, using reachable UDP endpoints and matching game assets. Internet connectivity may require existing firewall/router configuration; no public rendezvous or relay service is bundled. WAN traversal was not verified by the headless smoke check.

Co-op gameplay synchronization includes:
- Reliable sequenced & 32-bit ACK-bitmask delivery alongside unreliable entity transform deltas (`EntityDelta`).
- Cross-player `.scoc` inventory/avatar state (`RemotePeerAvatar` blips on the PDA radar and rendered in-world avatars).
- Synchronous **Level Transition Handshake** (`PacketType::LevelChangeNotice`: `PrepareTransition` → `ReadyAtDestination` → `CommitSpawn` / `Abort`) so host and clients save `.scoc`/`.scop` state, load destination assets, and spawn together.

---

## Visual & Audio Subsystems

### DirectX 12 7-Stage Render Graph (`xray-render-dx12` + `render_bridge.rs`)
- **SM 6.6 Bindless Descriptor Indexing**: Zero per-draw descriptor table churn across world/dynamic meshes and textures (`DXT1`, `DXT5`, `ATI1`/`BC4`, `ATI2`/`BC5`, `BGRA8`).
- **Pass Pipeline**: Early-Z Depth Prepass → G-Buffer MRT → 3-Split Cascaded Shadow Map (`CascadedShadowAtlas`) → Deferred Combine (**SSFX 16-step volumetric sun shafts** + dynamic `GpuLight`s) → Filmic Postprocess (`Bloom` + `Uncharted2`/`ACES`/`Reinhard`) → Depth-tested Forward Sky/Clouds/Grass Details/Bullet Wallmarks/Rain/Sparks + dedicated **HUD projection weapon pass** → `UiCanvas` overlay & Loading Splash screen.

### Pure-Rust 3D Spatial Audio (`xray-audio`)
- **Streaming Vorbis Decoder**: Pure-Rust `OggS` demuxer + Vorbis I decoder (Floor 0/1, Residue 0/1/2, polar coupling, FFT IMDCT) reading directly from `xray-vfs` plus `xr_sound` OGG comment chunks (`min_dist`, `max_dist`, `base_volume`, `game_type`).
- **3D Spatial Mixer**: Listener-relative distance attenuation, equal-power stereo panning, `level.som` acoustic occlusion, Doppler shift, and soft `tanh` limiting mixed at 48 kHz onto Windows **WASAPI** shared mode (with automatic `HeadlessNull` fallback for CI/headless runs).
- **Gameplay Triggers**: Material-aware footsteps/landings (`gamemtl.xr`), weather wind/rain/3D thunder, `level.snd_static` ambient loops, 3D weapon discharge & bullet impact audio, and UI/consumable feedback.

---

## Compatibility limits

- The original Lua menu and New Game path are experimental. Lua exports, menu screens, NPC simulation, and quest progression remain incomplete.
- Online squads keep their Smart Terrain reservation during combat. The [Cordon encounter](docs/RAPPORT_NPC_COMBAT_AI.md) exercises pursuit, a timed bite and return to the Lua route. Stalkers use weapons and ammunition they already own. Automatic XML equipment generation remains open.
- Weapon families, save/reload and level transitions have targeted coverage. Visual and audio parity, special weapon classes, and a complete solo playthrough remain open.

## License and credits

- The runtime uses Rust workspace crates and Microsoft's `windows` crate family. The `xray-script` crate builds the vendored LuaJIT, Luabind and selected Lua extensions together with a C/C++ compatibility layer. The Windows build requires Visual Studio C++ Build Tools. See [License.txt](License.txt) for GSC Game World's non-commercial redistribution terms and the [Lua runtime guide](docs/LUA_RUNTIME.md#source-provenance-and-notices) for native dependency credits.
- The compatibility layer incorporates the calendar arithmetic from `src/xrGame/date_time.cpp` by Dmitriy Iassenev. Existing code and documentation reference canonical C++ behavior.
- The runtime requires Windows system DLLs and uses DXC for shader compilation. The original Anomaly scripts and assets used by the port are loaded from a local installation. See the [Phase E verification record](docs/PHASE_E_VERIFICATION.md) for the earlier standalone build.
