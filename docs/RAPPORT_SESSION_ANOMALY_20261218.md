# Session Anomaly et apparition du joueur — bilan du 18 décembre 2026

## Résultat

Le sprint complet demandé n’est pas terminé. Le chemin de démarrage Rust sans sauvegarde charge désormais l’archive réelle `all.spawn` depuis le VFS, conserve son GUID et son graphe de jeu, puis poursuit le chargement du niveau par le chargeur existant. La sonde de production avec les ressources stock réussit.

Aucune partie n’a été créée depuis le bouton Nouvelle partie du menu original. Aucun objet serveur/client vivant représentant le joueur n’est encore créé par la Factory et enregistré dans ALife. Il n’y a donc pas eu de première apparition graphique du joueur dans le Cordon. Cette limite est volontairement explicite, car le créateur réel, son adoption et son cycle d’enregistrement ne sont pas portés.

## Parcours C++ retracé

Le script stock de création de partie enregistre ses paramètres dans `axr_main.config`, puis demande `start server(all/single/alife/new) client(localhost)` (`docs/RAPPORT_NOUVELLE_PARTIE_20261218.md`). `game_sv_Single::Create` crée `CALifeSimulator` pour le mode `/alife` et démarre la phase de jeu (`src/xrGame/game_sv_single.cpp`). Le constructeur de `CALifeSimulator` vérifie les paramètres, construit la ligne de commande `all/single/alife`, exécute le callback `alife.start_game_callback`, puis charge la session neuve (`src/xrGame/alife_simulator.cpp`). La base ALife initialise ses registres serveur, temps, spawns, objets, graphe, story, groupes et terrains intelligents (`src/xrGame/alife_simulator_base.cpp`).

La lecture des entrées sérialisées de spawn appelle la factory serveur `F_entity_Create` (`src/xrGame/alife_object_registry.cpp`). L’instanciation d’un spawn crée un objet du même nom de section, recopie son paquet `Spawn_Write` / `Spawn_Read`, applique `PerformIDgen`, puis l’enregistre si demandé (`src/xrGame/alife_simulator_base.cpp`). Le cas spécial de `CALifeSimulatorBase::create` attribue l’ID `0` à un `CSE_ALifeCreatureActor` si le graphe n’a pas encore d’acteur ; les autres objets reçoivent `server().PerformIDgen(0xffff)`. `register_object` appelle `on_before_register`, met à jour les registres objets, graphe, planification, story, smart terrains et groupes, relie les objets d’inventaire et termine par `on_register` (`src/xrGame/alife_simulator_base2.cpp`).

La Factory client est distincte : `xrFactory_Create` appelle `object_factory().client_object`, assigne le CLSID et renvoie le `DLL_Pure` (`src/xrGame/xrGame.cpp`). Le type client du joueur est `CActor`. Son `_construct` initialise le support de physique, l’entité vivante, l’inventaire et le step manager (`src/xrGame/actor.cpp`). Le branchement de cette construction client sur une instance ALife créée côté serveur n’existe pas encore dans le runtime Rust.

## État Rust de la tranche

| Étape | État observé |
|---|---|
| Entrée de session | Le menu Rust appelle `start_game_from_vfs`. Le menu original stock ne termine pas encore Nouvelle partie et ne déclenche pas ce chemin. |
| Configuration de partie | Les paramètres du script stock et la commande serveur client C++ ont été retrouvés. Leur transmission complète depuis les formulaires stock n’est pas intégrée. |
| Contexte ALife neuf | `AlifeManager::load_new_game_spawn_context` appelle le lecteur VFS `load_spawn_archive("all")` et conserve le GUID et le graphe. Cette fonction est maintenant utilisée par le démarrage sans sauvegarde. |
| Chargement du Cordon | `start_game_with_loading_screen` choisit `l01_escape` par défaut, puis utilise `WorldLoader` et la synchronisation renderer existants. La sonde directe de niveau antérieure réussit. La suite prouve le chargement du contexte `all.spawn`, pas une partie complète issue du menu. |
| Entités du monde | `load_world` peut hydrater le registre depuis `level.spawn`. Ces paquets analysés ne prouvent pas qu’une instance serveur et cliente a été créée par les créateurs C++. |
| Acteur ALife | Absent comme entité vivante validée dans la session neuve. Le paquet `actor` de l’archive stock porte `entity_id=65535`, ID sentinelle. C++ lui donne `0` au moment de l’instanciation spéciale. Rust ne l’a pas instancié. |
| Factory | Les contrôles d’enregistrements et les fonctions client de menu existent. Aucun créateur d’acteur ni d’arme n’est ajouté dans cette tranche. |
| Registres | Le registre `AlifeManager.entities` reste le registre ALife Rust. La sonde d’archive confirme qu’elle ne fabrique pas d’entités en lisant `all.spawn`. |
| `utils_item` | Le test stock reproduit l’échec à `utils_item.script:320` sur `clsid.wpn_pm_s` absent. La référence `wpn_auto_shotgun_s` ligne 326 vient ensuite et reste également sans créateur raccordé. L’erreur n’a pas été contournée. |
| Armes initiales | Les six paquets `wpn_pm` de `all.spawn` ont aussi l’ID sentinelle `65535`. Aucun créateur client/serveur ou objet vivant correspondant n’a été raccordé. Ils ne sont pas traités comme des objets créés. |
| Caméra | La caméra est déjà actualisée depuis le contrôleur physique Rust et sa hauteur des yeux est distincte de la position des pieds. Elle n’est pas associée à un `CActor` réellement créé dans la session stock. |
| Déplacements | Le contrôleur existant comprend déplacement, gravité, maintien au sol et collisions avec la géométrie. Les tests de capsule passent. Cette tranche ne valide pas le contrôle d’un acteur né du menu original. |

## Audits et fichiers de travail récupérés

- Factory : `docs/RAPPORT_FACTORY_OBJETS_20261218.md` et `docs/RAPPORT_ARME_PM_20261218.md`, avec les sources conservées sous `backups/factory_lifecycle_20261218` et `backups/weapon_lifecycle_20261218`. Conclusions principales : aucun créateur d’arme n’est enregistré, `wpn_pm_s` désigne `CWeaponPM` / `se_item.se_weapon_magazined`, et les IDs de Factory sont déterminés par les inscriptions réussies et leur tri, pas par l’archive.
- Parcours Nouvelle partie : `docs/RAPPORT_NOUVELLE_PARTIE_20261218.md`, avec `backups/new_game_integration_20261218`, `backups/combo_20261218_155445`, `backups/combo_scroll_20261218_155832` et `backups/alife_spawn_probe_20261218_155620`. Le constructeur de faction s’interrompt à `ui_mm_faction_select.script:626`. Le diagnostic ultérieur de la Factory et le test actuel placent le premier échec de `utils_item` sur `wpn_pm_s` ligne 320.
- Joueur : le travail sauvegardé lié à l’origine et à l’état caméra se trouve sous `backups/actor_origin_20261218` (`game_loop.rs`, `engine_lifecycle.rs`, `ui_inventory_pda_integration.rs`) et dans le rapport First Playable. Les sources prouvent la correction pieds / caméra et les tests associés. Aucun rapport indépendant Player détaillé distinct n’a été trouvé dans `docs` ou `backups`.
- Server : les conclusions disponibles sont les références source C++ citées plus haut et les rapports d’intégration ALife. Aucun rapport indépendant Server séparé ni dossier de travail d’audit Server n’a été trouvé dans `docs` ou `backups`.
- La recherche de fichiers d’audit sur le Bureau a trouvé `xray-group-audit-1797545444/PORTING_STATUS.md`, qui porte sur le bootstrap Lua / Factory et ne constitue pas un audit Server ou Player.

## Vérification

- `stock_new_game_keyboard_reaches_edit_box_and_next_binding` avec les ressources stock : **code 0**, le test constate `utils_item.script:320: table index is nil`, suivi de l’échec d’import de `utils_ui` et de la ligne 626 du constructeur de faction. Il s’agit d’un test de diagnostic du blocage.
- `stock_all_spawn_archive_loads_from_vfs`, exécuté explicitement avec `XRAY_ANOMALY_ROOT=D:\Anomaly` : **1 réussi, 0 échec, code 0**. Il vérifie l’archive stock, le GUID, le graphe, les racines et l’absence d’objets vivants inventés. Il journalise l’acteur et les six `wpn_pm` avec l’ID sentinelle `65535`.
- Lancement `target/debug/xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level l01_escape --headless --max-frames 1` : **code 0**. Le log indique le chargement de `levels\\l01_escape`, l’absence de synchronisation GPU en mode headless et une frame exécutée. C’est le parcours CLI, sans menu original ni création validée d’acteur.
- `cargo test -p xray-engine -p xray-script --no-fail-fast -j 1` avec les ressources stock : **114 réussis, 0 échec, 7 ignorés, code 0**. La sonde `all.spawn` est ignorée dans cette suite par défaut, puis exécutée séparément comme ci-dessus.
- `cargo build -p xray-engine --bin xray-engine -j 1` : code **0**, `crates/target/debug/xray-engine.exe` présent, 11 396 096 octets.
- `cargo build -p xray-engine --bin xray-engine --release -j 1` : code **0**, `crates/target/release/xray-engine.exe` présent, 5 712 384 octets.
- `cargo fmt --all -- --check` : échec sur un grand nombre de différences préexistantes réparties dans le workspace. Les trois fichiers Rust modifiés ont été formatés individuellement avec `rustfmt --edition 2024`.
- Validation graphique : aucune fenêtre de jeu n’a été présentée pour cette tranche. Une partie visuelle aurait été une affirmation incorrecte sans acteur vivant créé et contrôlé.

## Protection et prochaine étape

Copie préalable des fichiers source concernés et du statut : `backups/new_session_spawn_context_20261218_171042`.

Priorité suivante : terminer les dépendances nécessaires du constructeur original Nouvelle partie, puis implémenter les vrais types serveur `CSE_ALifeCreatureActor` et client `CActor`, la sélection factory, les transitions de construction, l’attribution de l’ID `0`, l’enregistrement dans `AlifeManager`, et leur suppression. Ensuite synchroniser les pieds et angles du même acteur avec la caméra liée, lancer la simulation et valider à la fois une session stock depuis le menu et l’apparition contrôlable dans une vraie fenêtre. Les armes initiales et la création d’autres objets d’inventaire viennent après l’acteur.
