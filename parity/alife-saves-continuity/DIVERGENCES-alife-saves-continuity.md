# ALife continuity & saves — divergences from C++ Anomaly 1.5.2

## In GitHub `ai-development` (canonical)

- `[alife]` `switch_distance` / `switch_factor` → `SquadSimulation::configure` (`alife_manager.rs`).
- Per-entity distance switches (`USE_SWITCHES`) via `online_offline.rs` + `step_calife_online_offline`.
- Registry parity subset for `CALifeSwitchManager::add_online` / `remove_online`:
  - `apply_dynamic_online_registries` / `apply_dynamic_offline_registries` update `scheduled_objects`, `graph_objects`, `retired_clients` (level client factory `replaced`), `archive_combat_before_offline`.
  - Squad members share the same hooks when the group toggles online/offline (`squads.rs`).
- `.scop` export/import with `SCH1` scheduled set; `reconcile_runtime_online_with_schedule` fixes load when `ScopAlifeEntity::is_online` reflects `SWITCH_ONLINE` permission, not `m_bOnline`.
- Tests: `alife_online_offline_persistence.rs` (6), `npc_combat/tests.rs`, `world_alife_integration.rs`, `scop_scheduled_objects.rs`.

## Sandbox `ac27fc6` (not merged)

- Standalone `online_offline.rs` duplicate (superseded by chantier C module in publish).

## Remaining gaps vs Monolith

- **PARTIELLE:** Client `add_online` — Rust marks `retired_clients` + `level_client.replaced` for `sync_level_objects`; not a full per-class `Process_spawn` / `entity_Destroy` for every `CSE_ALife*` type.
- **NON:** `online_offline_group` batch switching frame-identical to `alife_online_offline_group.cpp`.
- **NON:** `synchronize_location` / graph `change` on cross-vertex offline moves (native `CALifeSwitchManager::synchronize_location`).