# Anomaly stock VFS probe — Chantier A (2026-12-21)

**Install probed:** `C:\Users\bob\Desktop\anomaly` (via `resolve_anomaly_root()` / `XRAY_ANOMALY_ROOT`)

## Layout

| Asset | Present | Notes |
| --- | --- | --- |
| `fsgame.ltx` | yes | Standard Anomaly root |
| `db/*.db*` | yes | Configs/scripts in archives (not loose `gamedata/configs/`) |
| `configs/system.ltx` | yes (VFS) | Stalker `vision_free_section` found |
| `configs/creatures/game_relations.ltx` | yes (VFS) | Relations loaded by `RelationRegistry` |
| `scripts/visual_memory_manager.script` | yes (VFS) | Lua exposure parity in Cordon test |
| `spawns/all.spawn` | yes (VFS) | `load_new_game_spawn_context` |
| `levels/l01_escape` | yes (VFS) | Cordon collision + AI graph |
| `configs/weapons/w_pm.ltx` | **not probed as loose path** | PM still instantiates via `wpn_pm` in combat test |

No missing assets blocked `stock_cordon_combat_pipeline` on this machine.

## Test hooks

- `stock_anomaly_vfs_probe_documents_assets` — mount + existence checks (skips if no install).
- `stock_cordon_combat_pipeline` — full combat pipeline through MEM1 expiry + Lua route (core; optional DX12 tail with `XRAY_NPC_DX12`).