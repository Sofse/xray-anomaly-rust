# First playable : Factory, inventaire et archive ALife

La première partie jouable n'est pas encore obtenue. Aucune arme originale n'a été créée par la Factory et aucune session Nouvelle partie, instance de joueur ou validation en jeu n'a été produite lors de ce sprint.

## Fonctionnalités

- **Implémenté, intégré et testé** : l'activation du menu conserve l'objet retourné par `_construct`, conformément au retour de `CObjectItemScript::client_object`, au lieu de conserver systématiquement l'objet créé avant cet appel. Le test utilise un constructeur qui retourne une autre fenêtre et vérifie que celle-ci est ouverte puis fermée ; il ne vérifie pas sa destruction. Cela ne porte pas la conversion/adoption C++ des objets d'armes.
- **Implémenté, intégré et testé** : l'hydratation de l'inventaire existant remplace les objets précédents même lorsque l'acteur n'en possède plus et ignore les enfants positivement identifiés comme non inventoriables. Un type inconnu reste accepté pour préserver les objets ajoutés par des mods : la classification courante repose sur des heuristiques et n'est pas une hiérarchie d'objets complète. La synchronisation vivante des instances reste à réaliser.
- **Implémenté et testé avec les ressources stock** : `AlifeManager::load_spawn_archive` charge l'archive et conserve son identité et son graphe ; `spawn_graph_roots` reproduit le calcul des racines de `CALifeSpawnRegistry::build_root_spawns`. Ces méthodes ne sont pas raccordées à Nouvelle partie et ne créent pas d'entités ou de session. La sélection des spawns, leurs créateurs et leurs enregistrements restent nécessaires.

## Interopérabilité C++

`F_entity_Create` dépend notamment de `pSettings`, de la factory, des créateurs Luabind, de la VM et de l'allocateur moteur. L'exécutable Anomaly DX11 installé est monolithique et n'exporte pas cette factory (inspection des exports : seuls les indicateurs GPU sont exposés). Une réutilisation C++ impose donc de construire un module dédié avec une ABI et des propriétaires cohérents ; appeler directement l'exécutable ne fournit pas cette intégration. Aucun pont ni classe factice n'a été ajouté.

## Vérification et reprise

La suite groupée `cargo test -p xray-script -p xray-engine --no-fail-fast -j 1` avec les ressources stock a terminé avec code 0 : 111 réussis et 7 ignorés. Elle précédait le dernier ajustement pour préserver les sections inconnues de l'inventaire ; le test ciblé correspondant a été relancé avec succès après cet ajustement. La sonde `stock_all_spawn_archive_loads_from_vfs`, ignorée par défaut, a été exécutée séparément avec succès sur l'installation. Aucune validation visuelle ou interactive en jeu n'a été réalisée.

Fichiers modifiés : `crates/xray-script/src/lib.rs`, `crates/xray-engine/src/alife_manager.rs`, `crates/xray-engine/src/ui_inventory.rs`, `crates/xray-engine/tests/world_alife_integration.rs`, et documentation. Sauvegardes : `backups/factory_construct_20261218`, `backups/alife_archive_20261218`, `backups/inventory_actor_20261218`, `backups/first_playable_sprint_20261218`.

Reprise : établir le propriétaire partagé et la frontière de cycle de vie entre Factory, objets serveur et `AlifeManager`, puis utiliser les véritables créateurs `WP_PM`. Le registre de spawns doit ensuite appliquer les critères et les callbacks C++ avant toute annonce de session ; le parcours stock reste bloqué dans `utils_item`.

Les builds debug et release `cargo build -p xray-engine --bin xray-engine -j 1` ont terminé avec code 0 ; exécutables vérifiés dans `crates/target/debug` et `crates/target/release`.
