# Chantier A — stalker tactical (`parity/chantier-a-stalker`)

## Implemented

- **MEM1 attach** (`memory.rs`): keep deferred rows when `CombatFrame::graph` is missing; drop rows on `game.graph` GUID mismatch without wiping on first bind (`replace` bug vs `None`).
- **Squad enemy distribution** (`squads.rs` + `npc_combat.rs`): `distribute_stalker_enemies` + `refresh_stalker_enemy_assignments` — `CAgentEnemyManager::permutate_enemies` subset (distance split, no weapon-effectiveness gates).
- **API**: `squad_commander_id`, `stalker_enemy_assignment`.
- **Tests**: `tactical_stalker_*` in `squads.rs`, `tests/tactical_stalker_scenarios.rs`; existing Cordon MEM1 integration unchanged.

## Phase 2 (2026-12-21)

- **`fire_make_sense` / KillIfNotVisible** — implemented subset in `tactics.rs` (**integrated**, unit test; not live validated).
- **`LookOut` / `Hold`** — peek via cover at last-seen vertex; suppress-and-fire while interval active (**integrated**, not full GOAP planner).
- Relations — existing `game_relations` + `characters_hostile` path unchanged (**integrated** in `npc_combat.rs`).

## Not ported (P0 remainder / P1)

- `CMonsterSquad` command channel (`MG_*` / `SC_*`), exclusive cover/corpse locks (`CAgentLocationManager`).
- Full `assign_enemies` probability model from `agent_enemy_manager.cpp`.
- Lua/Cordon collective camp, Warfare, `trailing` CSE field.

## C++ reference

- `agent_enemy_manager.cpp` (`permutate_enemies`, `assign_enemies`)
- `CSE_ALifeOnlineOfflineGroup::commander_id` (min member id)

## `fire_make_sense` vs `ai_stalker_fire.cpp` (2026-12-21)

| C++ (`CAI_Stalker::fire_make_sense`) | Rust (`stalker_fire_make_sense` + `plan_npc_action`) | Status |
| --- | --- | --- |
| Visible enemy → always true | `visible` → true | **C++ compared / Tested** (`stalker_fire_make_sense_*`) |
| `pick_distance + g_ai_fire_range_extension` (2.5) vs distance | same constant `FIRE_RANGE_EXTENSION` | **C++ compared** |
| `g_ai_fire_max_height_diff` (2) | `FIRE_MAX_HEIGHT_DIFF` | **C++ compared** |
| `g_ai_fire_min_dist` (2.5) on pick distance | `FIRE_MIN_DIST` | **C++ compared** |
| `Device.dwTimeGlobal` vs last seen + 10000 ms | `frame.now - observed_at` ms vs `FIRE_MAKE_SENSE_INTERVAL_MS` | **C++ compared** (wall clock vs sim time — acceptable in tests) |
| Automatic `ef_weapon_type` 6,7,8,10 only | `AUTOMATIC_EF_WEAPON_TYPES` same set | **C++ compared** |
| `best_weapon()` required | implied by firearm selection path | **Integrated** (PM in Cordon fixture) |
| Suppression aim via planner / animation | `npc_suppression_shot_direction` when unseen + make_sense | **Integrated/Tested** (Cordon pipeline) |
| Full GOAP `choose_action` graph | `choose_action` heuristic (Search→Fire promotion) | **PARTIELLE** |

## Squad offline + MEM1 (2026-12-21)

| Behavior | Status |
| --- | --- |
| Standalone offline → MEM1 `pending` + `strip_runtime` | **Tested** (`parity_combat_offline_stashes_mem1`) |
| Squad member offline with group → strip combat, no member `scheduled_objects` | **Integrated/Tested** (Cordon pipeline) |
| `insert_entity` same-id replace → drop deferred contacts to that target id | **Integrated/Tested** |

## Stock VFS / Cordon pipeline (2026-12-21)

| Layer | Status |
| --- | --- |
| VFS mount + relations + `system.ltx` vision | **Tested** (`stock_anomaly_vfs_probe_documents_assets`) when install present |
| `all.spawn` + `l01_escape` load | **Tested** (`stock_cordon_combat_pipeline`) |
| Hostile → combat orders → fire/reload/damage | **Tested** (same pipeline) |
| LOS loss → Search → MEM1 → expiry → Lua route | **Tested** (core tail; no DX12 unless `XRAY_NPC_DX12`) |
| Live `EngineRuntime::step_frame` + render | **Integrated** — `stock_npc_combat_*` with `live_engine_tail` + optional DX12 |