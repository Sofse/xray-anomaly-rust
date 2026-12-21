# Parity integration — 2026-12-21

## Publication baseline

| Item | Value |
| --- | --- |
| Checkpoint ancestor | `9c4c1017` (required) |
| Prior publish | `a92c0768` — chantiers A/B/C merge + P0 |
| Phase 2 | Stalker `fire_make_sense`, MEM1 P1-1 fix, `parity_step_integration` test |
| P1 closure | SCH1 scheduled_objects chunk, squad switch P1-5/6, combat archive offline, `game_loop` prerequisite warnings, SCOP + MEM1 tests |

## Worktrees (unchanged)

| Path | Branch | HEAD (pre–Phase 2 commit) |
| --- | --- | --- |
| `xray-anomaly-rust-publish` | `ai-development` | `a92c0768` |
| `xray-parity-stalker` | `parity/chantier-a-stalker` | `05ee521c` |
| `xray-parity-mutant` | `parity/chantier-b-mutants` | `f8da0c33` |
| `xray-parity-alife\xray-parity-alife-c` | `parity/chantier-c-alife` | `677f5d64` |
| `xray-parity-integration` | `parity/integration-merge` | `a92c0768` |

Sandbox `ac27fc6` modules (`mutant_abilities`, `tactical_stalker`, velocity merge) remain **not** merged.

## Tests (Phase 2 session)

`cargo check --workspace`; targeted `xray-engine` suites listed in `docs/reports/TEST_CAMPAIGN_RESULTS.md`.

**Chantier A addendum (2026-12-21):** `stock_cordon_combat_pipeline` passes against `C:\Users\bob\Desktop\anomaly` (auto `resolve_anomaly_root()`). C++ `fire_make_sense` constants match `ai_stalker_fire.cpp` — see `parity/chantier-a-stalker/DIVERGENCES-chantier-a-stalker.md`. Full `stock_npc_combat_*` live boar/DX12 tail still **not** green headless.