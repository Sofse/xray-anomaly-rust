# Parity recovery integration — 2026-12-21

## Worktree

| Path | Branch | Base |
| --- | --- | --- |
| `C:\Users\bob\Desktop\xray-parity-recovery-integration` | `parity/recovery-integration` | `origin/ai-development` (`3a675acd`) |

Primary clone `xray-anomaly-rust-publish` (local WIP on `ai-development`) was **not** modified.

## Migrated from sandbox `ac27fc6`

| Item | Action |
| --- | --- |
| `tactical_stalker.rs`, `mutant_abilities.rs`, `online_offline.rs`, `game_relations.rs` | **Skipped** — would regress `npc_combat` / squads |
| `parity/*/DIVERGENCES-*.md`, `DEPENDENCY_GRAPH.md` | **Added** (updated for GitHub layout) |
| `set_entity_level_origin` | **Added** to `alife_manager/spatial.rs` |
| `SquadSimulation` switch-distance unit test | **Added** (CALife formula guard) |

## Tests executed (recovery worktree)

```text
cargo check --workspace
cargo test -p xray-engine calife_switch_formula_matches_stock
cargo test -p xray-engine
```

`XRAY_ANOMALY_ROOT` was **not** set — no stock Anomaly runtime validation claimed.

## Publication

Push `parity/recovery-integration` → `origin/ai-development` only (no `main`, no force).