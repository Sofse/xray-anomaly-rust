# Cordon ALife squad tasks

## Runtime contract

After attaching the installed VFS, bootstrapping Anomaly and loading the Cordon world, actor and system settings, call `EngineRuntime::start_cordon_planning` once for the session. Pick a registered spawn terrain and call `spawn_cordon_squad("stalker_sim_squad_novice", origin)`. Pass the returned group ID and a positive speed in metres per simulation second to `plan_cordon_squad`. The caller decides when to request a planning update. The existing ALife step advances the route. Call the planning method again to process arrival or a later assignment. `cancel_cordon_task` releases the slot and stops the order.

The scenario uses the installed Cordon level, level AI and level spawn. Smart Terrain records come from the game graph and spawn packets in `all.spawn`. Their custom data points to individual LTX files. The engine resolves all 21 records for `l01_escape` and checks saved identities against the installed spawn GUID. The village terrain `esc_smart_terrain_2_12` declares the novice squad in its respawn list and has capacity for six squads.

## Source correspondence

| Original code | Port boundary |
| --- | --- |
| `class_registrator.script`, `sim_squad_scripted:on_register` | Lua factory creators for ON_OFF_S, SMRTTRRN and AI_STL_S. Server-only registration is used when the corresponding client class is unavailable. ALife owns IDs and membership. |
| `sim_squad_scripted:create_npc` | The bridge applies the non-Warfare section rules for npc, npc_random and npc_in_squad. It registers typed stalkers at the supplied terrain and emits squad_on_add_npc. |
| `smart_terrain.script`, `simulation_objects.script` | The planning portion of registration reads capacity and restrictions. Stock simulation_objects.register reads misc/simulation_objects_props.ltx and evaluates availability. Local NPC jobs stay queued for later registration. |
| `sim_squad_scripted:generic_update`, `sim_board:get_squad_target` | The installed scripts evaluate faction, availability, capacity and priority, including distance between global game points via utils_obj.graph_distance. The board keeps up to five candidates and chooses randomly or by priority. |
| `se_smart_terrain:on_reach_target`, `simulation_board:assign_squad_to_smart` | The original board owns population and emits entry and leave callbacks. A group reserves one slot even when it has several members. |
| `src/xrGame/alife_online_offline_group_brain.cpp`, `CALifeOnlineOfflineGroupBrain::update` | The bridge reads get_current_task, checks both vertex IDs against the registered terrain and passes the game vertex to the existing Rust graph traversal. |
| `src/xrGame/alife_online_offline_group.cpp` and `alife_switch_manager_inline.h` | The existing manager follows the commander online and uses the configured switch thresholds. Offline members share the group route. |

A member’s native smart_terrain_id and task_reached fields carry assignment state. The existing SQD1 extension carries the movement order. A fresh runtime reconstructs the Lua objects and reservation from saved IDs, validates the graph destination and resumes without choosing another target. The test uses an in-memory canonical Anomaly save and a second engine and Lua VM in the same process.

## Installed-data validation

Run from the repository root in PowerShell with a local Anomaly 1.5.2 installation. The tests use temporary writable mounts or read-only resource access.

```powershell
$env:XRAY_ANOMALY_ROOT = "C:\Games\Anomaly"
cargo test --manifest-path crates/Cargo.toml -p xray-engine --lib -- stock_lua_cordon_planning stock_factory_squad stock_cordon_smart --ignored --nocapture --test-threads=1
cargo test --manifest-path crates/Cargo.toml -p xray-script --test anomaly_bootstrap_probe inspect_stock_anomaly_bootstrap_inputs
cargo test --manifest-path crates/Cargo.toml -p xray-engine --test world_alife_integration -- squad_lifecycle live_registry test_alife_manager_scop_scoc_and_coop_runtime_loop
```

The test seeds Lua’s RNG for reproducibility and locks the origin through the board so the trip must cross a graph edge. It moves the actor between installed terrain positions to exercise both switches, saves during travel, advances simulation time and checks arrival. It then locks the previous target, cancels the order, asks Lua for a new one and keeps creating competing groups until a terrain fills. No target ID is supplied to the selector.

### Observed results

The three installed engine tests, the Lua bootstrap probe and the three ALife regression tests passed. The two-member novice squad left esc_smart_terrain_2_12 (game vertex 378, level vertex 57415) for esc_smart_terrain_4_9 (game vertex 394). After restoring the route and reaching the target, the board reassigned it to esc_smart_terrain_5_7. The single slot at esc_smart_terrain_6_6 filled and the next group received a different destination. Removing one member preserved the reservation. Removing the last released it. The session teardown left the board and simulation object registry empty.

## Scope

This is an opt-in server simulation API for the Cordon. The campaign does not yet invoke it as a general population scheduler. Speed is supplied by the caller. The test covers local game graph travel, not online tactical navigation, patrol paths, XML loadout generation, individual gulag jobs, Warfare, or inter-level simulation. The particle and sound resources needed by xr_effects and surge_manager are resolved at script load. Playback is outside the scenario. An interactive game session was not exercised.

## Résumé français

Le scénario charge le Cordon installé, ses 21 Smart Terrains et les profils de l’escouade novice. Les scripts d’origine choisissent la destination et réservent une place par groupe. Le test verrouille le terrain de départ et fixe la graine aléatoire pour reproduire le trajet. Il recrée le moteur et la machine Lua à partir de la sauvegarde, vérifie la réservation, puis contrôle la réaffectation et la libération des places. L’API doit être activée explicitement. Les postes individuels, le peuplement automatique de la campagne et les trajets entre niveaux restent à intégrer.
