# Chantier A — stalker tactical (`parity/chantier-a-stalker`)

## Implemented

- **MEM1 attach** (`memory.rs`): keep deferred rows when `CombatFrame::graph` is missing; drop rows on `game.graph` GUID mismatch without wiping on first bind (`replace` bug vs `None`).
- **Squad enemy distribution** (`squads.rs` + `npc_combat.rs`): `distribute_stalker_enemies` + `refresh_stalker_enemy_assignments` — `CAgentEnemyManager::permutate_enemies` subset (distance split, no weapon-effectiveness gates).
- **API**: `squad_commander_id`, `stalker_enemy_assignment`.
- **Tests**: `tactical_stalker_*` in `squads.rs`, `tests/tactical_stalker_scenarios.rs`; existing Cordon MEM1 integration unchanged.

## Not ported (P0 remainder / P1)

- `CMonsterSquad` command channel (`MG_*` / `SC_*`), exclusive cover/corpse locks (`CAgentLocationManager`).
- Full `assign_enemies` probability model from `agent_enemy_manager.cpp`.
- Lua/Cordon collective camp, Warfare, `trailing` CSE field.

## C++ reference

- `agent_enemy_manager.cpp` (`permutate_enemies`, `assign_enemies`)
- `CSE_ALifeOnlineOfflineGroup::commander_id` (min member id)