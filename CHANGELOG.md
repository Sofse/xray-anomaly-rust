# Changelog

## Unreleased — Rust Anomaly engine development

### Added (ALife client factory, 2026-12-21)

- `client_factory.rs` + `respawn_alife_factory_clients`: Lua ObjectFactory recreate on online switch for stalkers and cordon mutants (`CSE_CLIENT_FACTORY.md`).
- Partial `synchronize_dynamic_location` with `level.ai`; game loop refresh when `retired_clients` pending.

### Added (ALife client factory integrator, 2026-12-22)

- Full CSE factory matrix (`client_factory_matrix`, create/restore/destroy columns) + `plan_factory_respawn` diagnostics for unsupported families.
- Idempotent `apply_dynamic_online_registries(..., transitioning)`; `client_factory_invariant_violations`; squad online factory queue test; SCOP reload → online factory queue test.

### Added / Fixed (Chantier A+B, 2026-12-21)

- Stock Cordon combat pipeline test (`stock_cordon_combat_pipeline`) with `resolve_anomaly_root()` / `XRAY_ANOMALY_ROOT` (hostile→fire→MEM1→Lua route).
- ALife online/offline registries aligned with C++ switch manager: `apply_dynamic_*_registries`, SCH1 `reconcile_runtime_online_with_schedule`.
- Six `alife_online_offline_persistence` scenarios including SCOP round-trip.

### Added / Fixed (P1 closure integrator, 2026-12-21)

- SCOP chunk `SCH1` for `scheduled_objects` export/import (`tests/scop_scheduled_objects.rs`).
- Squad online switch requires actor proximity (P1-5); offline combat archives to MEM1 pending via `archive_combat_before_offline` (P1-6).
- `game_loop` logs missing NPC-combat prerequisites once (P1-8); `npc_combat` logs missing weapon/victory VFS tables.
- `RelationRegistry::testing_community_matrix` for integration tests.

### Added (finalisation 1.5.2 — Phase 2, 2026-12-21)

- Stalker suppression fire subset: `fire_make_sense` / fire-at-last-known (`tactics.rs`, `ai_stalker_fire.cpp` defaults), GOAP peek analogue (`LookOut` → cover at last-seen vertex), `parity_step_integration` publish test (P1-7).
- Mutant priority B: `npc_combat/bloodsucker.rs` behavioural camouflage on perception tracks (`full` / `partial` / `no` visibility radii from LTX); bloodsuckers enrolled in online combat without fake `weapon_state` cloak.

### Fixed

- MEM1 `attach_memory`: validate `game.graph` GUID before taking pending rows (P1-1); keep deferred rows when graph absent (P1-2).

### Added

- NPC combat memory persistence (`npc_combat/memory.rs`) with SCOP-tagged records and mutant hit lifetime aligned to stock constants (**integrated**, unit/integration tests; not live Anomaly replay).
- Lua pause/load flow: save file enumeration via Rust VFS (`save_files.rs` + `lua_compat.cpp`), expanded `ui.lua` load dialog (**integrated**, `engine_lifecycle` / bootstrap probes; visible-window validation in [`RELEASE_PLAYABLE_VALIDATION.md`](docs/RELEASE_PLAYABLE_VALIDATION.md)).
- Stock keybinding profile routing: `Action::ALL`, X-Ray DIK mapping, optional `QuickSave` (**integrated**; fallback to default keys when profile slots are empty — fixes Escape → pause/inventory stack in tests).
- Level attachment keeps pending combat contacts when first entering a level; item online state refreshed before tactical ticks (`spatial.rs`, `alife_manager.rs`).
- Boar attack motion profile source (`npc_combat/boar.rs`) landed for upcoming brain wiring (**not yet hooked** to `Brain`; generic `monster` path remains active).

### Added (parity recovery — daa36af)

- Documented recovery of the three sandbox parity workstreams (`parity/*`) into the GitHub tree without merging legacy commit `ac27fc6`. Confirmed `npc_combat`, squads and `relations.rs` supersede the minimal prototypes. Added `set_entity_level_origin` for level pinning in tests and a unit test locking the CALife switch-distance formula.

### Fixed

- Connected dog, cat and pseudodog jump attacks to visual contact, graph restrictions, collision movement and the existing melee damage pipeline. Attackers finish landing even if the target dies in flight.

- Connected the original victory tables to stalker and mutant retreat decisions. Dogs share a timed home alert, and wounded fleshes can interrupt flight to fight back.

- Mutants now prioritize remembered enemies inside their home radius, apply species hostility and use the native 20-second memory window. Melee uses the original angle checks and draws animation variants with the X-Ray random generator.

- Bound Lua level vertex queries, `accessible`, `accessible_nearest` and `set_dest_level_vertex_id` to the active graph. Stalker orders now survive save/load on the same level. Combat, patrol and squad paths account for personal restrictions.

- NPC sight now respects the configured visibility delay and clears detection progress on lost sight. Squad reports and enemy weapon updates require a direct observation. See the [AI parity report](docs/AI_PARITY_IMPLEMENTATION.md).

- Corrected the east-west heading of stalkers and mutants in the renderer. Synced the live actor’s online flag after client spawn so hostile NPCs can detect the player.
- Correction de l’orientation est-ouest des stalkers et mutants et de la détection du joueur après son apparition. Le test des chiens utilise désormais le démarrage de session.

### Added

- Connected Lua `level.object_by_id`, `:position()` and `:level_vertex_id()` to active ALife clients and the existing Factory. Added lifecycle tests and a [paired actor probe](docs/CPP_RUST_DIFFERENTIAL_TESTS.md#objets-clients).
- Les scripts d’origine peuvent créer une escouade depuis un client actif. Les tests couvrent aussi les anciennes références après destruction et transition. Voir le [bilan et les écarts](docs/LIVE_OBJECT_API_IMPLEMENTATION.md).

- Generated Lua vector bindings, installed-script dependency ranking and a paired xrCore/Rust test. ALife planning now shares native distance calculations with the original Lua scripts.
- Génération des bindings vectoriels Lua, classement des dépendances des scripts installés et comparaison xrCore/Rust. La planification ALife partage les calculs de distance natifs avec les scripts originaux.

- Dogs can slow down to sniff on short walks around their home. Reloading preserves the current gait and the number of short walks left in the sequence. Injured mutants use the walking speed and animation configured for their species.
- Les chiens peuvent ralentir pour renifler sur les trajets courts autour du repaire. Le rechargement conserve l’allure et le nombre de trajets restants dans la séquence. Les mutants blessés utilisent la vitesse et l’animation de marche prévues pour leur espèce.
- At Cordon home sites, online mutant packs spread out and walk between individual destinations chosen within the Lua home radii. Saving preserves each member’s destination and rest timer.
- Au Cordon, les mutants en ligne se dispersent autour de leur repaire et marchent entre des points individuels choisis dans les rayons définis par Lua. La sauvegarde conserve la destination et le temps de repos de chaque membre.
- Cordon squads now keep their arrival time across saves even when Lua accepts a nearby graph vertex. Squads waiting for a free destination also retain their next retry time.
- Au Cordon, les escouades conservent leur heure d’arrivée après rechargement, même si Lua a accepté un sommet voisin. Les groupes qui attendent une destination libre gardent aussi la date de leur prochaine tentative.
- On multi-point Cordon patrols, stalkers can stop, face a Lua-selected target and resume their route when the wait ends. Reloading preserves the waypoint and remaining wait.
- Sur les patrouilles à plusieurs points du Cordon, les stalkers peuvent s’arrêter, regarder une cible choisie par Lua puis reprendre leur trajet. Le rechargement conserve le point de passage et la durée restante.
- When Lua reassigns a seated stalker, the stalker stands up before walking to the new destination. A save made mid-motion preserves the pose and the new order.
- Quand Lua réaffecte un stalker assis, il se relève avant de rejoindre sa nouvelle destination. Une sauvegarde en cours de mouvement conserve sa pose et son nouvel ordre.
- Camp residents play the installed entry motion before the idle loop. Saves preserve progress through both phases.
- Au camp, le PNJ joue le mouvement prévu pour s’asseoir avant de passer à la pose de repos. La sauvegarde conserve la progression des deux phases.

- At `esc_smart_terrain_5_7` in the Cordon, a squad member can now walk to an assigned camp seat and use its seated animation while another stands guard.
- Au Cordon, sur `esc_smart_terrain_5_7`, un membre de l’escouade peut rejoindre sa place au camp et s’asseoir pendant qu’un autre monte la garde.

- Stationary guards now change their gaze on the schedule defined by the patrol points. Saving preserves the remaining wait.
- Les gardes à poste fixe changent de direction selon les délais des points de patrouille. La sauvegarde conserve le temps restant.

- Armed stalkers use their weapon’s animation slot to aim, fire and reload. Recoil starts when a shot consumes a round.
- Les stalkers armés utilisent les animations de visée, de tir et de rechargement de leur arme. Le recul commence quand le tir consomme une cartouche.

- At fixed posts, Lua can also tell the guard to sling a compatible weapon or leave it out of view.
- À un poste fixe, Lua peut aussi demander au garde de porter une arme compatible en bandoulière ou de garder les mains libres sans afficher d’arme.

- When a stalker carries a weapon in hand, its world model follows the animated hand bones while walking or standing guard.
- Quand un stalker tient son arme en main, le modèle de l’arme suit les os animés pendant la marche et la garde.

- Online stalkers now use installed skeletal animation cycles for forward walking and relaxed standing at fixed guard posts.
- Les stalkers en ligne utilisent désormais les animations squelettiques installées pour marcher et monter la garde à un poste fixe.

- At a fixed guard post, the stalker faces the look point chosen by Anomaly’s Lua movement manager.
- À un poste de garde fixe, le stalker se tourne vers le point de regard choisi par le gestionnaire de déplacement Lua d’Anomaly.

- When a Cordon squad arrives, Anomaly’s Lua scripts assign individual jobs to its stalkers. Online guards follow the level navigation graph to their posts. Saves retain the job and patrol waypoint.
- À l’arrivée d’une escouade au Cordon, les scripts Lua d’Anomaly attribuent des postes individuels aux stalkers. En ligne, les gardes rejoignent leur poste sur le graphe du niveau. La sauvegarde conserve le poste et le point de patrouille.

- New Cordon stalkers receive equipment through the installed Lua loadout handler. Server items follow their owners across graph vertices and online changes and retain their IDs on reload.
- Les nouveaux stalkers du Cordon reçoivent leur équipement via le script Lua installé. Les objets suivent leur propriétaire sur le graphe et lors des bascules en ligne. Ils conservent leurs identifiants au rechargement.

- Cordon squad creation now resolves installed XML character variants, records their IDs in ALife and exposes profile data to Lua after creation and reload.
- La création des escouades du Cordon sélectionne les variantes XML installées, inscrit leurs identifiants dans ALife et expose les profils à Lua après création et rechargement.

- Online stalkers share contacts and use cover, inventory and ballistics. Boars, dogs, cats, flesh and tushkanos use the installed movement and melee clips. A member resumes its route after losing its combat target.
- Les stalkers partagent leurs observations et utilisent les couverts, leur inventaire et la balistique du moteur. Les sangliers, chiens, chats, chairs et tushkanos utilisent leurs animations de déplacement et de mêlée. Après le combat, le membre reprend son trajet.

- Cordon terrain scripts now spawn mutant packs through the Anomaly server factory. Members retain their class, visual, Smart Terrain and movement order across saves.
- Au Cordon, les scripts des terrains créent des meutes via la fabrique serveur d’Anomaly. La reprise conserve les classes, les modèles, la destination et le trajet.

- The host now populates the Cordon with common stalker and bandit squads through Anomaly’s Lua scripts. Online members walk the links in `level.ai`. Saves retain the terrain cooldowns and each group’s origin.
- Au Cordon, l’hôte utilise les scripts Lua d’Anomaly pour créer des escouades ordinaires de stalkers et de bandits. En ligne, les membres suivent les liens de `level.ai`. La sauvegarde conserve les délais de réapparition et l’origine de chaque groupe.

- Cordon squad tasks through the original Anomaly Lua factory, simulation board and Smart Terrain conditions. The engine can reserve a target, follow a game graph route, restore it in a fresh session and release capacity on reassignment or loss of the last member.

- ALife squad registration, commander tracking, distance-based switching and same-level offline travel. The optional `SQD1` save chunk retains online state and travel orders across Rust restarts.

- Windows MSVC `xray-script` crate integrating bundled LuaJIT 2.0.4, Luabind and selected Lua extensions with VFS-backed namespaces, UI bindings and INI persistence.
- Experimental `--original-menu` path and Lua New Game integration with actor creation and an initial equipped weapon.
- Server entity IDs and item lifecycle for pickup, drop, equipment and consumption. F5 writes paired `.scop` and `.scoc` files for cold restart.
- Data-driven weapon and ammunition compatibility, weapon attachment and upgrade state, HUD and reload transitions, and initial handling for grenades, launchers, mounted weapons and selected utility items.
- Regression tests for actor position, item ownership and restart, Lua bindings, inventory, HUD state, audio and level transition recovery.

### Changed

- Level transitions carry the active ALife session and restore source state after a failed destination load.
- Weapon audio resolves configured layers with gain, delay and HUD or positional playback.
- The runtime routes Lua UI input and draws through the DX12 bridge. Writable VFS mounts support script-generated configuration and game state.
- The English and French setup guides, architecture and Lua documentation describe the Windows build and the scope of the port.

See the [porting status](docs/PORTING_STATUS.md) for scenario evidence and remaining parity work.
