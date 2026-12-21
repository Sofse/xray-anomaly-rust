# Parity workstream dependency graph (recovery into GitHub — 2026-12-21)

## Source and target

| Repository | Role |
| --- | --- |
| `xray-anomaly-main rust` @ `ac27fc6` | Legacy sandbox integration (7 597 files — **not** merged wholesale) |
| `xray-anomaly-rust-publish` @ `origin/ai-development` | Canonical GitHub engine |

## Recovery decision

The GitHub tree already ships **supersets** of the three sandbox streams:

| Sandbox module | Canonical counterpart |
| --- | --- |
| `tactical_stalker.rs`, `game_relations.rs` | `alife_manager/npc_combat/*`, `xray-script/relations.rs` |
| `mutant_abilities.rs` | `npc_combat` species controllers (boar, dog jumps, melee, memory) |
| `online_offline.rs` | `squads.rs` (`SquadSimulation::configure`, switch tests in `npc_combat/tests.rs`) |

Only non-regressive additions and documentation are ported on `parity/recovery-integration`.

## Shared interfaces (unchanged on GitHub)

| Interface | Owner | Consumers |
| --- | --- | --- |
| `AlifeManager::step` | squads + npc_combat | game loop, saves |
| `SquadSimulation::configure` | alife.ltx `[alife]` | online/offline distances |
| `set_entity_level_origin` | spatial | tests, spawn pinning |
| `RelationRegistry` (Lua/Rust) | `xray-script/relations.rs` | UI, combat hostility |

## Ordering rule

1. Switch distances / squad offline state (`squads`) before tactical combat ticks.
2. `npc_combat` and `online_routes` remain independent of each other at the member level.