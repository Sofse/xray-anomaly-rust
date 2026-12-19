# Reprise menu et entrée en jeu — 18 décembre 2026

## Résultat et limites

Une partie du service `level` est maintenant reliée au runtime. **Le menu original ne démarre pas encore**, aucun parcours « nouvelle partie » complet n'a été exécuté, et aucune scène n'a été vérifiée visuellement. La présente reprise est une tranche préparatoire ; elle ne remplit pas le jalon de partie jouable.

Dans la référence, `src/xrGame/level_script.cpp` expose `level.present()` via `is_level_present`, qui teste `g_pGameLevel`. Le port n'a pas encore d'objet `CLevel` équivalent. `xray-script/native/lua_compat.cpp` expose maintenant cette fonction à partir d'un état détenu par la VM ; `xray-engine/src/game_loop.rs` actualise cet état lorsque `set_world` attache un `LoadedWorld` et lors du retour au titre. Ce modèle est plus étroit que le C++ : il ne couvre pas les moments où un `CLevel` existe avant qu'un monde Rust ait été attaché. `EngineRuntime.world` est public : une modification directe de ce champ contourne actuellement la synchronisation ; les chemins moteur `set_world` et retour au titre sont ceux raccordés. Aucun autre service de menu n'est annoncé comme raccordé.

Le test unitaire conserve une référence Lua à `level.present`, puis vérifie les valeurs initiale, attachée et détachée. Le test d'intégration `test_alife_manager_scop_scoc_and_coop_runtime_loop` vérifie la transition lors du chargement d'une fixture de monde et de sauvegarde. `stock_level_presence_follows_real_world_attachment` charge les données de `levels/l01_escape` depuis le VFS de l'installation et vérifie l'état avant et après `attach_world`. Ce dernier test utilise les fichiers réels mais ne démarre ni la partie d'origine, ni le renderer, ni une simulation ALife complète.

## Parcours original et blocages

`ui_main_menu.script` est lu inchangé dans le VFS. Son constructeur initialise widgets et callbacks, appelle `main_menu.get_main_menu()`, puis, si aucun niveau n'est présent, `xrs_debug_tools.on_game_start()`. La sonde sans les services simulés échoue actuellement à la ligne 50 sur `main_menu` absent. La sonde historique injecte un `main_menu` artificiel, de la musique et un `level.present` artificiels : elle montre seulement que le constructeur peut finir dans ces conditions. Le nouveau binding `level.present` ne remplace pas le contrôleur `CMainMenu`, son cycle d'activation `CMainMenu::Activate`/`ReloadUI` (`src/xrGame/MainMenu.cpp`), les événements ou les services nécessaires au dialogue.

Dans le script stock, `OnButton_new_game` appelle `ShowFactionUI`, qui crée `ui_mm_faction_select.UINewGame`. Les choix utilisent notamment `axr_main.config` et la section `character_creation`. `StartGame` transmet `start server(all/single/alife/new) client(localhost)` puis `main_menu off`. Le runtime possède `start_game_from_vfs`, `WorldLoader` et `AlifeManager`, mais ce chemin Rust ne reproduit pas encore la création de session ni les paramètres et le cycle de vie du jeu original. Il serait incorrect de brancher cette commande directement sur un chargement de scène et de déclarer la nouvelle partie fonctionnelle.

La sonde bootstrap reproduite signale encore l'échec d'import `sim_squad_scripted.script:33` et 48 commandes rejetées. Les registres ALife Rust ne sont pas encore reliés à la factory et à la hiérarchie CSE utilisées par les scripts ; aucune classe de groupe fictive n'a été ajoutée. La géométrie, les textures, le GPU et la visibilité effective ne sont pas validés par le test sans renderer.

Le nouvel exemple `cargo run -p xray-vfs --example read_game_file -- scripts/ui_main_menu.script` lit un fichier virtuel depuis `XRAY_ANOMALY_ROOT`, sans modifier les archives. Le manifeste `anomaly_1_5_2_lua_manifest_current.json` a été régénéré et son `--check` passe : 413 scripts, 183 identifiants de factory. Il conserve les limites de l'analyse lexicale et de la sonde dynamique.

## Vérifications

Depuis `crates/`, avec `XRAY_ANOMALY_ROOT` et `XRAY_SETTINGS_STOCK_ROOT` définis sur l'installation : `cargo test -p xray-engine -p xray-script -p xray-vfs -p xray-formats --no-fail-fast` a terminé avec code 0 : **268 réussis, 0 échec, 6 ignorés**. Sortie : `port_menu_services_20261218_tests.log` à la racine. Cette suite précède uniquement une correction du message de journalisation décrite ci-dessous. Le contrôle rustfmt passe pour les fichiers Rust formatés de cette tranche ; `world_alife_integration.rs` n'a pas été reformaté en entier afin de préserver ses différences préexistantes.

Le binaire debug a été lancé avec le vrai `fsgame.ltx`, `-level l01_escape --headless --max-frames 1` : le chargement direct et une frame ont terminé avec code 0. Le moteur ne lance pas ici le bootstrap ni le menu original ; aucune vérification visuelle n'est possible en headless. Une première exécution a révélé que le message « synced to GPU » était affiché même sans renderer. Il a été corrigé pour ne plus revendiquer une synchronisation GPU dans ce cas ; les résultats du nouveau lancement et des builds sont consignés dans `PORTING_STATUS.md`.

## Fichiers et sauvegarde

Sources modifiées : `crates/xray-script/src/lib.rs`, `native/lua_compat.cpp`, `tests/anomaly_bootstrap_probe.rs`, `crates/xray-engine/src/game_loop.rs`, `tests/engine_lifecycle.rs`, `tests/world_alife_integration.rs`. Nouvel outil : `crates/xray-vfs/examples/read_game_file.rs`. Documentation et manifeste régénéré sous `docs/`. Sauvegarde des sources et du statut avant modification : `backups/menu_services_20261218_034304`.

Une commande de sauvegarde du manifeste régénéré a échoué à cause d'un chemin relatif incorrect avant que le générateur ne remplace ce fichier. Sa version précédente n'a donc pas été sauvegardée par cette reprise ; l'ancien manifeste historique distinct reste disponible et le nouveau se régénère avec l'outil existant. Les sources et scripts du jeu installé n'ont pas été modifiés.

## Point exact de reprise

Porter le contrôleur réel de menu et ses responsabilités d'activation, de détention du dialogue, de pause, d'entrée, de rendu et de destruction ; exposer `main_menu.get_main_menu` sur ce contrôleur, sans objet factice. Puis exécuter le constructeur stock au titre avec `level.present() == false` et traiter les dépendances effectivement chargées, notamment `xrs_debug_tools`, ainsi que les callbacks et les commandes de session. Tester la sélection de faction et les paramètres stock avant de relier une création de session authentique, la factory d'entités et ALife. Tester ensuite l'affichage du monde, séparément du chargement et de la soumission GPU.
