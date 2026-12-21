# Test campaign results — Agent 14

**As of:** 2026-12-21, Chantier A stock combat on `ai-development` @ `0ab87085` (unpushed).
**This session (Chantier A):** `stock_anomaly_vfs_probe_documents_assets` (1 pass); `stock_cordon_combat_pipeline` (1 pass, ~31s, core tail); `stalker_fire_make_sense` (1 pass); `parity_combat_offline_stashes_mem1` (1 pass); `stock_npc_combat_*` with `--include-ignored` — **core passes**, **boar `EngineRuntime` live tail fails** headless without pursuit/melee motion (`pursued && wound_up` @ ~46s). Root: `C:\Users\bob\Desktop\anomaly` (auto-detect + env). No `XRAY_NPC_DX12` / no interactive play.

**Overall campaign status:** **PARTIELLE** — integration gate green for listed suites; full workspace / stock VFS **NON**.

## Recorded campaigns (prior sessions)

| Suite | When / source | Result as documented | Status label |
| --- | --- | --- | --- |
| `calife_switch_formula_matches_stock` | recovery `daa36af2` | pass | **TERMINÉE ET TESTÉE** |
| `cargo test -p xray-engine` (recovery worktree) | `parity/integration/INTEGRATION_REPORT.md` | claimed pass, **no** `XRAY_ANOMALY_ROOT` | **PARTIELLE** (engine lib without stock VFS) |
| `npc_combat` + `online_routes` (perception) | `74b2d54b` / AI report | 13 pass | **TERMINÉE ET TESTÉE** (that SHA, not this) |
| Mutant pack + dog encounter | `1a335e6a` / AI report | 13 pass with installed data | **TERMINÉE ET TESTÉE** (that SHA) |
| Jump dog/cat/pseudodog | `3a675acd` | committed with tests | **PARTIELLE** (not re-run here) |
| `engine_lifecycle` | playable validation doc | 18 pass, hidden DX12 | **PARTIELLE** |
| `stock_world_items_restart` | PORTING_STATUS | two-process F5, 478 objects | **TERMINÉE ET TESTÉE** (items) |
| 532-weapon matrix | `RAPPORT_SYSTEME_ARMES_COMPLET.md` | 532/532 on older campaign | **IMPLÉMENTÉE MAIS NON VALIDÉE** on `9c4c1017` (not relaunched) |
| `anomaly_bootstrap_probe` | 9c4c1017 message | save listing + Lua | **PARTIELLE** |
| `parity_step_integration` | publish Phase 2 | 1 pass | **PARTIELLE** (switch + unprofiled mutant smoke; no combat intent drain) |
| Interactive Cordon combat | — | not claimed | **NON** |
| `stock_cordon_combat_pipeline` (lib) | 2026-12-21 Chantier A | 1 pass @ Desktop Anomaly | **TERMINÉE ET TESTÉE** (hostile→fire→MEM1→Lua route; not live DX12) |
| `stock_npc_combat_*` live boar tail | 2026-12-21 | fail headless without motion | **PARTIELLE** (needs `XRAY_NPC_DX12` or render) |
| Interactive Options | — | blocked `InitKeyBinding` | **BLOQUÉE** |
| Workspace `--offline --locked` | `SINGLE_PLAYER_PARITY.md` recipe | not recorded for this SHA | **NON** |

## Suggested reproduction (not executed here)

```powershell
# From crates/, with Anomaly 1.5.2 installed:
$env:XRAY_ANOMALY_ROOT = '<path-to-anomaly-1.5.2>'
cargo test --manifest-path crates/Cargo.toml -p xray-engine --lib -- npc_combat online_routes::tests --include-ignored --test-threads=1
cargo test --manifest-path crates/Cargo.toml -p xray-engine calife_switch_formula_matches_stock
cargo test --manifest-path crates/Cargo.toml -p xray-engine --test engine_lifecycle --test world_alife_integration --test world_items
```

Ignored / stock tests **require** `XRAY_ANOMALY_ROOT`. Absence of that env is **not** a pass.

## Honesty rule

Passing a unit filter is not engine parity. Hidden DX12 is not a player-visible campaign. Do not promote any row to **TERMINÉE ET TESTÉE** for “full Anomaly” without a new dated log on this commit.
