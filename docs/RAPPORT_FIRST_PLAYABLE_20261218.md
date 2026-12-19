# Rapport de reprise — First Playable (18 décembre 2026)

Sauvegarde des fichiers sources avant modifications : `backups/first_playable_actor_20261218_1840`.

## 1. Chantiers terminés (Implémenté / Intégré / Testé / Validé avec Anomaly)
- **Création du véritable joueur et de l'arme initiale (`crates/xray-engine/src/actor.rs`, `crates/xray-script/native/lua_compat.cpp`)**
  - Distinction explicite conservée entre données sérialisées (`ScopAlifeEntity` / `SpawnVertex` / `AlifeActorUpdate`), objet serveur (`ServerActor` / `ServerWeaponItem`), objet client (`ClientActor`, pieds vs hauteur des yeux) et projection registre vivant (`LiveAlifeEntity`).
  - Exports natifs ajoutés : `CActor`, `CActorCondition`, `CGameObject`, les 18 classes clientes d'armes (`CWeaponPM`..`CWeaponAutomaticShotgun`), la hiérarchie serveur `cse_alife_*` (`CseDynamicWrapper<Base>`), `CUIListBox`/`CUIListBoxItem`/`CUIProgressBar`, `device():pause(bool)`, `alife():object(id)`/`valid_id(id)`.
  - `class_registrator.script` enregistre désormais **20 classes script valides** (`script_actor` / `S_ACTOR `, `wpn_pm_s` / `WP_PM`, `wpn_auto_shotgun_s` / `WP_ASHTG`, etc.) ; `se_actor` et `se_item` se chargent sans erreur.
- **Session ALife & initialisation depuis `all.spawn` (`crates/xray-engine/src/alife_manager.rs`, `crates/xray-engine/src/game_loop.rs`)**
  - Lecture de `[alife]` depuis `configs/alife.ltx`.
  - Instanciation de l'acteur stock dans `fake_start` (`gvid=5303`, `lvid=315`), ID réseau `0` réservé/attribué, registres d'objets / scénario / graphe / planification mis à jour.
  - Création de `wpn_pm` en tant que `ServerWeaponItem` réel (`parent_id=0`), synchronisation des objets Lua serveur/client (`sync_server_object` ajouté lors de la création et du changement de position vers le lieu de départ).
  - Propagation des sommets et positions aux objets enfants (`move_actor_graph_vertex`, `reposition_server_items_for_parent`).
  - Nettoyage de toute session précédente avant remplacement (`destroy_session_entities`) uniquement après réussite du chargement du nouveau `all.spawn`/save.
  - Synchronisation immédiate `ServerActor` / `ClientActor` après `snap_to_ground` dans `attach_alife`.
- **Parcours Nouvelle partie original (`crates/xray-script/src/ui.lua`, `crates/xray-script/src/console.rs`, `crates/xray-script/src/lib.rs`, `crates/xray-engine/src/game_loop.rs`)**
  - Commandes console `start server(...) client(...)` et `disconnect`.
  - `UINewGame` fonctionnel : `InitTexture`, `InitProgressBar`, `CUIListBox`, `relation_registry` sur `creatures\game_relations.ltx`, `AddCallback` nil silencieux (aligné C++ `CCallbackEx`), `GetCursorPosition` / `IsCursorOverWindow`, `ini_file:w_string` tolérant le commentaire optionnel (`ui_mm_faction_select.script:1754`).
  - Lecture de `configs/plugins/new_game_start_locations.ltx` sans coordonnées Cordon codées en dur (`rookie_village` -> `l01_escape`, `gvid=454`, `lvid=34075`).
  - `xray.ui.close_owned` ferme également `new_game_dlg` lorsque `main_menu off` est exécuté.
- **Rollback de transition (`crates/xray-engine/src/level_transition.rs`)**
  - Restauration cohérente du monde source, de l'ALife, de la transformée acteur, de l'occlusion et des changeurs sur `LevelChangePhase::Abort` réseau et sur échec `rb.sync_world` (upload GPU).
- **HUD existant vérifié (`crates/xray-engine/src/ui_inventory.rs:3420-3505`, `crates/xray-engine/src/render_bridge.rs:2573`)**
  - Affiche en jeu : réticule, barre de vie (`actor_stats.health`), endurance (`stamina`), saignement/radiation si `> 0.02`, munitions dans le chargeur, mode de tir (`A`/`1`) et icône de munition depuis `hud_weapon.active_weapon()`.

## 2. Chantiers partiels / dépendances manquantes
- **Validation visuelle en jeu (`Validé en jeu`) : NON effectuée.** Les smokes DX12 non interactifs n'ont pas le focus fenêtre (`self.window.is_foreground() == false`), donc aucune frame 3D/UI n'a été inspectée à l'écran.
- **Écrans secondaires du menu original** :
  - Charger (`OnButton_load_clicked`) : `$game_scripts$ui_load_dialog.script:146: attempt to call method 'InitWindow' (a nil value)`.
  - Options (`OnButton_options_clicked`) : `$game_scripts$ui_options.script:2495: attempt to call method 'InitFrameLine' (a nil value)`.
- **Scripts/classes restants hors chemin critique Nouvelle partie** : `sim_squad_scripted.script:33` (`cse_alife_online_offline_group` manquante, seule erreur de namespace du bootstrap) et 54 classes natives non encore exportées.
- **Parité complète** : population complète `level.spawn` vs `all.spawn`, et test d'injection de panne réelle sur upload GPU DX12.

## 3. Résultats de tests
- **`xray-script`** (run groupé `task-425`, code 0 sur le crate) :
  - Unitaires : `30 passed; 0 failed`
  - `anomaly_bootstrap_probe` : `1 passed`
  - `anomaly_probe` : `1 passed`
  - `ini_autosave_integration` : `1 passed; 1 ignored`
- **`xray-engine`** (`task-425` + `task-503` + `task-528`) :
  - `lib` (relancé après les derniers edits dans `task-528`) : `46 passed; 0 failed; 1 ignored`
  - `main` (`task-425`) : `4 passed; 0 failed`
  - `audio_engine_integration` : `1 passed`
  - `hud_weapon_combat_integration` : `1 passed`
  - `level_transition_coop_integration` : `3 passed` (dont `network_abort_rolls_back_source_world_alife_and_actor_transform`)
  - `render_physics_pipeline` : `2 passed`
  - `ui_inventory_pda_integration` : `6 passed`
  - `visual_diagnostics` : `2 passed; 1 ignored`
  - `world_alife_integration` : `4 passed` (`task-425`) + `2 passed` stock ignorés par défaut (`task-503` : `stock_all_spawn_archive_loads_from_vfs`, `stock_new_game_creates_real_actor_and_pm_and_enters_cordon`)
  - `engine_lifecycle` (`task-503`) : `17 passed; 0 failed; 1 ignored` + `stock_original_menu_new_game_starts_cordon_session` (`1 passed`, `29.85s`) vérifiant :
    - fermeture complète du menu et de `UINewGame` sur `main_menu off`,
    - `level.present() and alife() ~= nil and alife():object(0) ~= nil`,
    - `ClientActor`/`ServerActor` ID `0` (`Marked Test`, `gvid=454`, `lvid=34075`, `l01_escape`),
    - `wpn_pm` serveur/client Lua et Rust (`parent_id=0`, `gvid=454`, `lvid=34075`), équipement/déséquipement dans `EquipmentSlot::Pistol`,
    - séparation caméra/pieds et déplacement `W` synchronisé sur `ServerActor`,
    - destruction propre de tous les objets serveur/client à `destroy_session_entities()`.

## 4. Compilations & exécutables vérifiés (`task-528`)
- Debug : `crates/target/debug/xray-engine.exe` — `12 597 248` octets (`18/12/2026 19:03:36`), code de sortie `0`.
- Release : `crates/target/release/xray-engine.exe` — `6 504 960` octets (`18/12/2026 19:07:48`), code de sortie `0`.

## 5. Validations binaires release (`task-543` + smoke menu)
- `--original-menu --headless --max-frames 3` : `EXIT=0`, `1 namespace errors, 48 rejected commands`.
- `-level l01_escape --headless --max-frames 3` : `EXIT=0`, `3 frames` exécutées.
- `--original-menu --max-frames 15` (DX12 visible) : `EXIT=0`, fenêtre/DX12 initialisés (`15 frames` en `26.58ms`), mais `FrameRenderStats` à zéro (fenêtre non focalisée en session non interactive).
- `-level l01_escape --max-frames 15` (DX12 visible) : `EXIT=0`, `[engine] Level loaded and synced to GPU successfully` (`15 frames` en `60.55ms`), mais `FrameRenderStats` à zéro car `self.window.is_foreground() == false`.

## 6. Prochain blocage exact (pour revendiquer First Playable)
Exécuter manuellement en fenêtre visible focalisée :
```powershell
& ".\crates\target\release\xray-engine.exe" -fsltx "D:\Anomaly\fsgame.ltx" --original-menu
```
Vérifier visuellement et interactivement :
1. Rendu du menu original Anomaly et clic sur *New game*.
2. Rendu et contrôles de `UINewGame` (faction, lieu `rookie_village`, nom, difficulté, bouton `btn_start`).
3. Transition et rendu 3D du Cordon (`l01_escape`), caméra première personne, déplacements `WASD`/souris, collisions, ouverture inventaire (`wpn_pm` équipable), et HUD (vie, endurance, munitions).
