# Cordon ALife squad tasks

## Runtime contract

The host now populates the Cordon with common stalker and bandit squads and mutant packs through Anomaly’s Lua scripts. Online members walk the links in `level.ai`. Saves retain the terrain cooldowns and each group’s origin.

World loading starts the scheduler when the actor, Lua factory, settings and both graphs are present. On a new game, `sim_board.script` runs `fill_start_position` against the installed spawn names and population settings. The bridge collects eligible Cordon requests and constructs the groups through the server factory. Every ten game seconds the host offers available terrains to `smart_terrain.script` for `try_respawn`. Its coroutine resumes with the registered group so the script can record the source and increment the correct counter. The scheduler calls `generic_update` every game second and reads `current_level_going_speed` with `going_speed` as fallback, following `xrServer_Objects_ALife_Monsters.cpp`.

The optional Rust save chunk `CP01` records the next checks, terrain timestamps, group IDs, origin sections, idle durations and stay times. Restoring those fields also rebuilds the Lua spawn counts. Online routes are computed again from the current member positions. The route cache uses directed A* and rejects paths through default restriction zones. A member too far from a valid cell waits for a new route.

### Manual integration test

For an isolated runtime without the automatic world loader, use the following API. After attaching the installed VFS, bootstrapping Anomaly and loading the Cordon world, actor and system settings, call `EngineRuntime::start_cordon_planning` once for the session. Pick a registered spawn terrain and call `spawn_cordon_squad("stalker_sim_squad_novice", origin)`. Pass the returned group ID and a positive speed in metres per simulation second to `plan_cordon_squad`. The caller decides when to request a planning update. The existing ALife step advances the route. Call the planning method again to process arrival or a later assignment. `cancel_cordon_task` releases the slot and stops the order.

The scenario uses the installed Cordon level, level AI and level spawn. Smart Terrain records come from the game graph and spawn packets in `all.spawn`. Their custom data points to individual LTX files. The engine resolves all 21 records for `l01_escape` and checks saved identities against the installed spawn GUID. The village terrain `esc_smart_terrain_2_12` declares the novice squad in its respawn list and has capacity for six squads.

## Source correspondence

| Original code | Port boundary |
| --- | --- |
| `class_registrator.script`, `sim_squad_scripted:on_register` | Lua factory creators for ON_OFF_S, SMRTTRRN and AI_STL_S. Server-only registration is used when the corresponding client class is unavailable. ALife owns IDs and membership. |
| `sim_squad_scripted:create_npc` | The bridge applies the non-Warfare section rules for npc, npc_random and npc_in_squad. It registers typed stalkers at the supplied terrain and emits squad_on_add_npc. |
| `smart_terrain.script`, `simulation_objects.script` | The planning portion of registration reads capacity and restrictions. Stock simulation_objects.register reads misc/simulation_objects_props.ltx and evaluates availability. The first stalker to arrive triggers local job generation. |
| `sim_squad_scripted:generic_update`, `sim_board:get_squad_target` | The installed scripts evaluate faction, availability, capacity and priority, including distance between global game points via utils_obj.graph_distance. The board keeps up to five candidates and chooses randomly or by priority. |
| `se_smart_terrain:on_reach_target`, `simulation_board:assign_squad_to_smart` | The original board owns population and emits entry and leave callbacks. A group reserves one slot even when it has several members. |
| `src/xrGame/alife_online_offline_group_brain.cpp`, `CALifeOnlineOfflineGroupBrain::update` | The bridge reads get_current_task, checks both vertex IDs against the registered terrain and passes the game vertex to the existing Rust graph traversal. |
| `src/xrGame/alife_online_offline_group.cpp` and `alife_switch_manager_inline.h` | The existing manager follows the commander online and uses the configured switch thresholds. Offline members share the group route. |

A member’s native smart_terrain_id and task_reached fields carry assignment state. The existing SQD1 extension carries the movement order. A fresh runtime reconstructs the Lua objects and reservation from saved IDs, validates the graph destination and resumes without choosing another target. The test uses an in-memory canonical Anomaly save and a second engine and Lua VM in the same process.

## Installed-data validation

Run from the repository root in PowerShell with a local Anomaly 1.5.2 installation. The tests use temporary writable mounts or read-only resource access.

```powershell
$env:XRAY_ANOMALY_ROOT = "C:\Games\Anomaly"
cargo test --manifest-path crates/Cargo.toml -p xray-engine --lib -- stock_autonomous_cordon stock_online_routes online_routes_detour --include-ignored --test-threads=1
cargo test --manifest-path crates/Cargo.toml -p xray-engine --lib -- stock_lua_cordon_planning stock_factory_squad stock_cordon_smart --ignored --nocapture --test-threads=1
cargo test --manifest-path crates/Cargo.toml -p xray-script --test anomaly_bootstrap_probe inspect_stock_anomaly_bootstrap_inputs
cargo test --manifest-path crates/Cargo.toml -p xray-engine --test world_alife_integration -- squad_lifecycle live_registry test_alife_manager_scop_scoc_and_coop_runtime_loop
```

The test seeds Lua’s RNG for reproducibility and locks the origin through the board so the trip must cross a graph edge. It moves the actor between installed terrain positions to exercise both switches, saves during travel, advances simulation time and checks arrival. It then locks the previous target, cancels the order, asks Lua for a new one and keeps creating competing groups until a terrain fills. No target ID is supplied to the selector.

### Observed results

The three installed engine tests, the Lua bootstrap probe and the three ALife regression tests passed. The two-member novice squad left esc_smart_terrain_2_12 (game vertex 378, level vertex 57415) for esc_smart_terrain_4_9 (game vertex 394). After restoring the route and reaching the target, the board reassigned it to esc_smart_terrain_5_7. The single slot at esc_smart_terrain_6_6 filled and the next group received a different destination. Removing one member preserved the reservation. Removing the last released it. The session teardown left the board and simulation object registry empty.

Before loadout integration, seed 152 on the installed Cordon produced 17 groups including dogs, cats, tushkanos, zombies and a mixed boar and flesh group. Sixteen groups acquired targets. A zombified stalker group waited without a route or reservation. The test checked the saved IDs and assignments in a fresh runtime. It also checked the four dogs in the travelling pack, released the source counter after removal and observed population growth after a simulated day.

### Mutant server objects

The paired registrations in `class_registrator.script` supply the monster class IDs. When the client constructor is absent, only the server creator is retained. `se_monster.script` calls `brain():can_choose_alife_tasks(false)` at registration. The pack follows the same Lua board as human squads. The `actor_week_in_zone` condition uses the configured ALife start date and time through `level.get_start_time`, following `level_script.cpp` and `CALifeTimeManager::init`. The native member payload follows `CSE_ALifeMonsterBase::STATE_Write`. Generic `simulation_*` groups are decoded as online/offline groups, with helicopter sections excluded.

A second run selected the travelling pack with the most room to cross the installed switch threshold. Four tushkanos walked online, resumed from the save, then travelled offline when the actor moved to esc_smart_terrain_3_16 about 1,061 metres away. Removing the leader transferred command and preserved the reservation. Removing the survivors freed the counter. Session teardown emptied the board. A separate two-member route reached esc_smart_terrain_4_9 via level.ai from esc_smart_terrain_2_12. A synthetic blocked-cell test checked the detour and unreachable goal.

## Combat during travel

The [pack encounter](RAPPORT_NPC_COMBAT_AI.md) starts with a Lua-selected terrain. An engaged member suspends local route following while the combat controller moves it. Once the target disappears, the member computes a new local path from its current position. The group retains its original order throughout the encounter.

## Stalker identity

The Cordon planner loads the XML lists in the installed `[profiles]` section once per world. New stalkers follow `CSE_ALifeTraderAbstract` selection, including explicit IDs, class matching, exclusion of registered IDs and the `team_default` fallback. The host stores name keys, community index, team, model, rank, reputation and money in the native save fields. The character generator uses the xrCore random formula independently of Lua. Reloading binds the saved values without drawing another profile. Older empty profiles remain unchanged.

The installed test `stock_character_catalog_resolves_variants_and_supplies` checks the selection rules. `stock_lua_cordon_planning` exercises the server getters and `stock_autonomous_cordon` compares identities across a save and a fresh runtime. The name getter returns translation keys.

## Initial equipment

After joining a group, each new stalker runs the installed `xrs_rnd_npc_loadout.on_creation` handler directly. The script reads `items/settings/npc_loadouts/npc_loadouts.ltx`, uses the actual squad, section, visual, community and rank and chooses the primary, secondary and extra slots. The bridge stages item creation and the weapon packet fields in the handler’s namespace, restoring its bindings even on error. Rust registers the selected sections as owned server items. As in `CALifeSimulatorBase::spawn_item`, each weapon starts with a full magazine. No extra ammunition boxes are inferred. This implements the loadout handler only. Other listeners for `se_stalker_on_spawn`, corpse loot and arbitrary mod inventories are outside the test.

The autonomous test compares item IDs, parents, sections, ammunition types and counts, attachment flags and shell order after reloading. One installed run produced 17 items for 16 human members across 17 groups including mutant packs. Equipment rolls consume Lua random numbers, so group composition and destination choices can differ from earlier runs. The travel test checks the item position, graph vertices and online state against the owner and removes owned items before destroying the member.

## Resident jobs and patrols

The host registers Cordon smart covers through the server side of `SMRT_C_S` and publishes patrol points from `all.spawn`. It filters points against the installed level and game graph. `se_smart_terrain:load_jobs` calls `gulag_general.load_job`, builds a dynamic LTX in memory and resolves tasks through `CALifeSmartTerrainTask`. The bridge calls `fill_npc_info` and `select_npc_job` for stalkers on arrival. The installed Lua tables own priority, preconditions and section occupancy. A squad reservation and an individual job are separate.

A path job uses directed `level.ai` links and the patrol graph’s weighted outgoing edges. The current walking speed is 1.4 m/s. Individual movement leaves the squad anchor in place and yields to combat, travel orders and offline simulation. The optional `JOB1` save chunk records the member, terrain, section, path and waypoint index. Lua checks restored assignments against the installed jobs. Reassignment releases the old section.

The installed test `stock_lua_cordon_planning` loaded jobs for all 21 terrains. Two novices received `guard_1_walk` and `guard_3_walk` at `esc_smart_terrain_4_9`. The first reached level vertex 196748. A second reload preserved both assignments. Cancellation cleared both the Rust jobs and Lua section owners before the board selected another target. The test covers server jobs and navigation. Sleeping, trading and coordinated camp activities remain open.

### Fixed guard orientation

For a single walk point, the bridge resolves `path_look` from the active job section. As in `move_mgr.script`, a zero walk flag uses the first look point. Other flags use `move_mgr.choose_look_point` with the original waypoint parameters and weights. The optional look path and index in `JOB1` preserve the choice across reloads. Earlier records still load. The guard turns on arrival. The host follows the terminal branch of `move_mgr:time_callback`. A stationary guard waits for the selected point’s `t` in milliseconds. An omitted value defaults to ten seconds and `*` disables the timeout. The clock advances in online simulation time only while the guard is at the post and out of combat. An optional third tab-separated field in `JOB1` stores the remaining nanoseconds. A restored job without this field starts with the authored duration.

When the interval ends, the host calls the original weighted selection again. The same point can win twice. The selected action updates the supported standing weapon posture and the next movement step applies the yaw. The installed test restored the remaining wait at `esc_smart_terrain_4_9`, then followed the reassigned squad online to `esc_smart_terrain_5_7`. Member 193 switched between points 0 and 1 on `camper_1_look` and faced the new point. Member 191 received `camp_work_2` without a walk path. Turns are immediate. Multi-point walking stops, timed scheme signals and custom gesture clips are still open.

### Guard animation

For `camp_work_2`, the active `animpoint` section names `esc_smart_terrain_5_7_animpoint_kamp2`. The bridge resolves the registered `se_smart_cover` and its spawn description. It follows the three-way seat selection in `xr_animpoint:calculate_position` and reads the idle clip through `state_lib` and `state_mgr_animstate_list_animpoint.add_animation_list`. The existing level AI route leads to cell 307428 and the precise cover position. The heading follows `Fvector::setHP`. The renderer samples the full skeleton from the model’s motion references. The test compared two distinct samples of `sit_0_idle_0` while the other member held the camper job.

The optional fourth field of `JOB1` stores the cover ID, seat state, idle clip and elapsed nanoseconds at the seat. Older records start at zero. Lua resolves the job against the registered covers again on load. After a fresh runtime loaded the save, the seat, position and sampled vertices matched and DX12 submitted draws for the seated character. The bridge reads the first `into[0]` motion from the installed animation table. Simulation time starts at the seat and advances even when the character is outside the camera view. The renderer scales the last key time by the OMF playback speed, then loops the idle motion using the remaining elapsed time. Missing entry clips fall back to idle. The Cordon test captures `idle_0_to_sit_0` after 100 ms and checks that it progresses into `sit_0_idle_0` after reload. Exit transitions, activity selection by the camp director, weather overrides, lighting the fire and explicit direction overrides remain open.

The selected look waypoint’s action goes through `xr_logic.pick_section_from_condlist` and `state_lib.states`. At the two guard posts the installed scripts selected different weapon postures. The renderer evaluates the original free-movement cycles for the legs, torso and head. A restored guard produced the same skinned vertices at the same sample time. The animation clock itself is session-local.

The renderer uses the same owned weapon for the torso cycle and the world model. Following `CObjectHandler::weapon_bones`, `CAI_Stalker::g_WeaponBones` and `CWeapon::UpdateXForm`, the grip starts at `weapon_bone0` and points toward `weapon_bone2` for one-handed weapons or `weapon_bone1` for two-handed weapons. The renderer applies the section’s position and HPB orientation before transforming into world space. Missing bones and degenerate axes suppress the weapon draw. The installed TT-33 moved between animation samples and recovered its transform after reload. The hidden DX12 test counted one held weapon draw in addition to four animated character draws. The second guard walked to `guard_3_walk` with an LR-300 and reached the `wait` posture. After reload, a second camera view counted five DX12 draws for the slung model.

The bridge distinguishes `unstrapped`, `strapped` and `none` from the installed standing states. Following `CObjectHandler::weapon_bones` and `CWeapon::reload`, the slung weapon uses its own `strap_bone0`, `strap_bone1`, `strap_position` and `strap_orientation`. If a field is missing, ordinary idle keeps the weapon in hand as in `CObjectHandlerPlanner::set_goal`. The bridge derives the posture again from the saved job on load. The change at arrival is immediate. The transition animation remains open. See [NPC combat](RAPPORT_NPC_COMBAT_AI.md) for the separate PM engagement test.

To include a hidden DX12 frame, set `$env:XRAY_GUARD_DX12="1"` with the installed game root and run `cargo test --manifest-path crates/Cargo.toml -p xray-engine --lib stock_lua_cordon_planning -- --ignored --nocapture`. The test observed four animated G-buffer draws. This checks submission. Interactive visual review is pending.

## Scope

Automatic creation covers common groups without a scripted target in the Cordon. Story roles, faction-controlled respawn tables, tactical navigation, crowd collisions, Warfare and inter-level simulation remain outside this scenario. The particle and sound resources needed by xr_effects and surge_manager are resolved at script load. Playback is outside the scenario. An interactive game session was not exercised.

## Résumé français

Les deux postes ont donné des postures différentes selon les actions Lua. Le test compare la marche et la garde sur le modèle installé et retrouve les mêmes sommets après restauration au même instant d’échantillonnage. L’horloge d’animation reste propre à la session. DX12 a soumis quatre dessins animés dans une fenêtre masquée. Le TT-33 du garde suit sa main et retrouve sa transformation après restauration au même instant. DX12 a soumis un dessin supplémentaire pour cette arme. Le deuxième garde porte son LR-300 en bandoulière à son arrivée au poste. Après restauration, DX12 a soumis cinq dessins pour cette arme. Les quatre paramètres de sangle sont nécessaires. Si un paramètre manque, l’arme reste en main. La transition est immédiate. Son animation reste à intégrer. Le [rapport de combat](RAPPORT_NPC_COMBAT_AI.md) décrit le test séparé du PM. La vérification visuelle interactive reste à faire.

À un poste fixe, le gestionnaire Lua sélectionne un point de regard selon les indicateurs et les poids de `path_look`. Le garde se tourne vers ce point à son arrivée. Le chemin de regard et son indice sont conservés dans la sauvegarde. Le délai indiqué par `t` est exprimé en millisecondes. Il vaut dix secondes par défaut et `*` désactive le renouvellement. Le décompte est suspendu en déplacement, hors ligne et en combat. Le temps restant est enregistré dans `JOB1`. À échéance, Lua choisit à nouveau un point pondéré et peut reprendre le même. Après restauration à `esc_smart_terrain_4_9`, l’escouade rejoint `esc_smart_terrain_5_7` en ligne. Le second membre change de direction entre les points 0 et 1 sur `camper_1_look`. Le premier reçoit `camp_work_2` sans chemin. Il rejoint la cellule 307428 de son emplacement et le moteur anime son squelette avec le cycle assis choisi par les scripts. Au camp, le PNJ joue le mouvement prévu pour s’asseoir avant de passer à la pose de repos. La sauvegarde conserve la progression des deux phases. Les anciennes sauvegardes sans durée reprennent au début de la transition. Après restauration, DX12 a soumis des dessins pour le personnage assis. Le mouvement pour se relever, les activités collectives, les variantes météo et l’allumage du feu restent à intégrer. La rotation est immédiate. Les signaux de fin de délai, les arrêts sur les itinéraires à plusieurs points et les gestes spécifiques restent à intégrer.

Les 21 terrains du Cordon chargent leurs postes via `gulag_general`. À l’arrivée, `select_npc_job` choisit les postes disponibles. Le test a attribué deux gardes à `esc_smart_terrain_4_9` et vérifié le déplacement du premier PNJ vers la cellule 196748. Les postes et le point courant sont sauvegardés dans `JOB1`. Une nouvelle affectation libère les anciens postes. La marche utilise une vitesse fixe de 1,4 m/s. Le sommeil, les échanges et les autres activités de camp restent à intégrer.

À la création, ALife lit les profils XML du jeu, écarte les variantes déjà utilisées et applique le choix par défaut prévu par le C++ si nécessaire. Les clés de nom, la communauté, l’équipe, le modèle, le rang, la réputation et l’argent sont enregistrés dans la sauvegarde native. La restauration réutilise ces données sans nouveau tirage. Les anciens profils vides restent inchangés. La création appelle directement le gestionnaire `on_creation` de `xrs_rnd_npc_loadout`. Le script choisit les objets et le moteur les rattache au PNJ avec un chargeur plein. Les tests contrôlent le trajet, les bascules en ligne et la restauration des identifiants, des propriétaires, des munitions et des accessoires. Les autres abonnés à `se_stalker_on_spawn` et le butin des corps restent hors de ce scénario.

Le scénario charge le Cordon installé, ses 21 Smart Terrains et les profils de l’escouade novice. Les scripts d’origine choisissent la destination et réservent une place par groupe. Le test verrouille le terrain de départ et fixe la graine aléatoire pour reproduire le trajet. Il recrée le moteur et la machine Lua à partir de la sauvegarde, vérifie la réservation, puis contrôle la réaffectation et la libération des places. Au Cordon, l’hôte utilise les scripts Lua d’Anomaly pour créer des groupes de stalkers, de bandits et de mutants. En ligne, les membres suivent les liens de `level.ai`. La sauvegarde conserve les délais de réapparition et l’origine de chaque groupe. La sauvegarde a restitué les 17 groupes et leurs affectations. Le test a suivi une meute de quatre chiens, vérifié la libération du compteur après dissolution et observé le renouvellement de la population après une journée simulée. Un second essai a suivi quatre tushkanos en ligne puis hors ligne, avec remplacement du chef après sa disparition. La poursuite et la mêlée interrompent temporairement le trajet du membre engagé. Les postes individuels et les trajets entre niveaux restent à intégrer.
