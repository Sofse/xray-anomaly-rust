# CSE_ALife* → client factory (`Process_spawn` parity)

Reference: `src/xrGame/alife_switch_manager.cpp` (`entity_Destroy` + `Process_spawn` with existing CSE), `src/xrGame/xrServer_process_spawn.cpp`, `src/xrServerEntities/xrServer_Factory.cpp`.

Rust entry: `crates/xray-engine/src/alife_manager/client_factory.rs`, `level_objects.rs::respawn_alife_factory_clients`.

Code matrix: `client_factory::client_factory_matrix()` (kept in sync with this table).

| CSE type | Client (C++) | Server CLSID | Create | Restore | Destroy | Status |
| --- | --- | --- | --- | --- | --- | --- |
| `CSE_ALifeCreatureActor` | `CActor` | `S_ACTOR` | Integrated | Integrated | Integrated | **Integrated** |
| `CSE_ALifeHumanStalker` | `CAI_Stalker` | `AI_STL_S` | Integrated | Integrated | Integrated | **Integrated** |
| `CSE_ALifeMonsterBase` | `CAI_*` | `SM_*` (cordon set) | Integrated | Integrated | Integrated | **Integrated** |
| `CSE_ALifeTrader` | `CAI_Trader` | `AI_TRD_S` | Partial | Partial | Partial | **Partial** |
| `CSE_ALifeItemWeapon*` | `CWeapon*` | `WP_*` | Integrated | Integrated | Integrated | **Integrated** |
| `CSE_ALifeInventoryItem` | `CInventoryItem` | `II_*`, `AMMO` | Integrated | Integrated | Integrated | **Integrated** |
| `CSE_ALifeOnlineOfflineGroup` | (none) | `ON_OFF_S` | Unsupported | Partial (SCOP) | Unsupported | **Partial** |
| `CSE_ALifeSmartTerrain` | `CSmartTerrain` | `SMRTTRRN` | Unsupported | Partial (SCOP) | Unsupported | **Absent** |
| `CSE_ALifeDynamicObject` | varies | `O_PHYS_S`, … | Unsupported | Partial (SCOP) | Partial | **Partial** |
| `CSE_ALifeSchedulableObject` | (schedule only) | CSE only | Unsupported | Partial (`SCH1`) | Unsupported | **Partial** |
| `CSE_ALifeHelicopter` | `CHelicopter` | `C_HLCP_S` | Unsupported | Unsupported | Unsupported | **Absent** |
| `CSE_ALifeCar` | `CCar` | `E_CAR` | Unsupported | Unsupported | Unsupported | **Absent** |

**Create** = online switch / `respawn_alife_factory_clients` via Lua ObjectFactory. **Restore** = load `.scop` + level attach + factory queue. **Destroy** = offline switch tears down Lua server/client when supported.

Unsupported families log `[level] client factory id N: skipped (...)` instead of empty stubs.

## Offline → online order (Rust vs C++)

| Step | C++ `CALifeSwitchManager::add_online` | Rust |
| --- | --- | --- |
| 1 | `m_bOnline = true` | `ent.online = true` (standalone/squad) |
| 2 | `entity_Destroy` + `Process_spawn` | `retired_clients` → `respawn_alife_factory_clients` |
| 3 | `object->add_online(update_registries)` | `apply_dynamic_online_registries` (graph + schedule) |
| Idempotent | N/A | Second `apply_dynamic_online_registries` while client live: registry only |

**Offline:** C++ `Perform_destroy` + `add_offline`; Rust `apply_dynamic_offline_registries` (`archive_combat_before_offline`, `SCH1`, factory destroy via same respawn pass).

## `synchronize_location`

- **Integrated (subset):** `AlifeManager::synchronize_dynamic_location` — online stalkers/mutants on active level with `level.ai`.
- **NON:** offline `CALifeGraphRegistry::change`, invalid-node recovery identical to `alife_dynamic_object.cpp`.

## `online_offline_group`

- **Integrated:** member online/offline hooks, commander position copy (`squads.rs`); C++ batch `add_online(member, false)` mirrored per member on group toggle.
- **NON:** frame-identical batch switch loop in `alife_online_offline_group.cpp::switch_online`; offline fold picks first online member (C++) vs min member id (Rust).