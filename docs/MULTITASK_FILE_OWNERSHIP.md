# Multitask file ownership matrix

**Repository:** `xray-anomaly-rust` (publish + integration worktrees)
**Orchestration checkpoint:** post chantiers A (`05ee521c`), B (`f8da0c33`), C (`677f5d64`) on `parity/integration-merge`
**Updated:** 2026-12-21 (central integrator)

Each path has **one** owning chantier during parallel work. Do not edit another owner’s paths except via `parity/integration-merge` after explicit merge. `src/xrGame/**` is **reference-only** (no Rust edits).

## Worktrees (expected)

| Path | Branch | Notes |
| --- | --- | --- |
| `C:\Users\bob\Desktop\xray-parity-stalker-chantier` | `parity/chantier-a-stalker` | Stalker tactical AI |
| `C:\Users\bob\Desktop\xray-parity-mutant` | `parity/chantier-b-mutants` | Mutant brain / boar |
| `C:\Users\bob\Desktop\xray-parity-alife-c` | `parity/chantier-c-alife` | ALife switches / saves |
| `C:\Users\bob\Desktop\xray-parity-integration` | `parity/integration-merge` | Game-loop wiring |
| `C:\Users\bob\Desktop\xray-anomaly-rust-publish` | `ai-development` | Publication checkout |

Protected (do not delete): `backup/wip-before-parity-sync-3a675acd`, `stash@{0}`.

## Chantier A — Stalker tactical AI (`parity/chantier-a-stalker`)

| Path | Owner |
| --- | --- |
| `crates/xray-engine/src/alife_manager/npc_combat/memory.rs` | A |
| `crates/xray-engine/src/alife_manager/npc_combat/tactics.rs` | A |
| `crates/xray-engine/src/alife_manager/squads.rs` | A |
| `crates/xray-engine/tests/tactical_stalker_scenarios.rs` | A |
| `parity/chantier-a-stalker/**` | A |

## Chantier B — Mutant capabilities (`parity/chantier-b-mutants`)

| Path | Owner |
| --- | --- |
| `crates/xray-engine/src/alife_manager/npc_combat/boar.rs` | B |
| `crates/xray-engine/src/alife_manager/npc_combat/monster.rs` | B |
| `crates/xray-engine/tests/mutant_brain_scenarios.rs` | B |
| `parity/mutant-capabilities/**` | B |

## Chantier C — ALife continuity (`parity/chantier-c-alife`)

| Path | Owner |
| --- | --- |
| `crates/xray-engine/src/alife_manager/online_offline.rs` | C |
| `crates/xray-engine/src/alife_manager/spatial.rs` | C |
| `crates/xray-engine/tests/alife_online_offline_persistence.rs` | C |

## Integration merge (`parity/integration-merge`)

| Path | Owner |
| --- | --- |
| `crates/xray-engine/src/game_loop.rs` | Integration |
| `docs/reports/**` | Integration |
| `docs/MULTITASK_FILE_OWNERSHIP.md` | Integration |

**Merge order used:** C hooks via `game_loop.rs` after A/B merged into `npc_combat` / `squads`.

## Validation (integration gate)

`cargo check --workspace`; `escape_pauses`; `calife_switch`; `tactical_stalker`; `mutant_brain`; `alife_online`; `engine_lifecycle`.