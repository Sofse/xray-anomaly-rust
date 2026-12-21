# ALife continuity & saves — divergences from C++ Anomaly 1.5.2

## In GitHub `ai-development` (canonical)

- `[alife]` `switch_distance` / `switch_factor` → `SquadSimulation::configure` (`alife_manager.rs`).
- Online/offline squad members, `scheduled_objects`, save round-trips covered in `npc_combat/tests.rs` and `world_alife_integration.rs`.
- `.scop` export/import, spawn GUID, level transitions (existing engine paths).
- Rust extension chunk `SCH1` persists `scheduled_objects` set (offline CALife ids); legacy saves without `SCH1` infer from `!online` entities.

## Sandbox `ac27fc6` (not merged)

- Standalone `online_offline.rs` parallel to squad switch manager (duplicate, entity-only).

## Remaining gaps vs Monolith

- `CALifeSwitchManager::add_online` client entity factory parity for every dynamic class.
- `online_offline_group` batch switching identical to `alife_online_offline_group.cpp` at frame level.