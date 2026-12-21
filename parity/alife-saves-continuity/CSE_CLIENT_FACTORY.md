# CSE_ALife* → client factory (`Process_spawn` parity)

Reference: `src/xrGame/alife_switch_manager.cpp` (`entity_Destroy` + `Process_spawn` with existing CSE), `src/xrGame/xrServer_process_spawn.cpp`, `src/xrServerEntities/xrServer_Factory.cpp`.

Rust entry: `crates/xray-engine/src/alife_manager/client_factory.rs`, `level_objects.rs::respawn_alife_factory_clients`.

| CSE type (Anomaly 1.5.2) | Client game class (C++) | Server CLSID (LTX `class`) | Rust support |
| --- | --- | --- | --- |
| `CSE_ALifeCreatureActor` | `CActor` | `S_ACTOR` (section `actor`) | **Integrated** — session bootstrap |
| `CSE_ALifeHumanStalker` | `CAI_Stalker` | `AI_STL_S` | **Integrated** — online switch factory |
| `CSE_ALifeMonsterBase` | `CAI_*` per species | `SM_BOARW`, `SM_DOG_S`, `SM_BLOOD`, … | **Integrated** — cordon mutant set |
| `CSE_ALifeTrader` | `CAI_Trader` | `AI_TRD_S` | **Partial** — CLSID mapped; trader spawn rare in tests |
| `CSE_ALifeItemWeapon*` | `CWeapon*` | `WP_*` | **Integrated** — `rebind_level_clients` / items |
| `CSE_ALifeInventoryItem` | `CInventoryItem` | `II_*`, `AMMO`, … | **Integrated** — attached items |
| `CSE_ALifeOnlineOfflineGroup` | (no level object) | `ON_OFF_S` | **Partial** — squad registry + member switches; no group `CGameObject` |
| `CSE_ALifeSmartTerrain` | `CSmartTerrain` | `SMRTTRRN` | **Absent** — planning server only |
| `CSE_ALifeDynamicObject` | varies | `O_PHYS_S`, … | **Partial** — SCOP only, no factory client |
| `CSE_ALifeHelicopter` / `CSE_ALifeCar` | `CHelicopter` / `CCar` | `C_HLCP_S` / `E_CAR` | **Absent** |

## `synchronize_location`

- **Integrated (subset):** `AlifeManager::synchronize_dynamic_location` — online stalkers/mutants on active level with `level.ai`.
- **NON:** offline `CALifeGraphRegistry::change`, invalid-node recovery identical to `alife_dynamic_object.cpp`.

## `online_offline_group`

- **Integrated:** member online/offline hooks, commander position copy (`squads.rs`).
- **NON:** frame-identical batch switch loop in `alife_online_offline_group.cpp::switch_online`.