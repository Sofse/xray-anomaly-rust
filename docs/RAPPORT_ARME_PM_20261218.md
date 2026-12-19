# Intégration de `wpn_pm_s` : tranche préparatoire

L'objectif demandé n'est pas atteint : aucun créateur client ou serveur d'arme n'a été ajouté et aucune instance de `wpn_pm_s` n'a été créée par la Factory. `utils_item` échoue toujours sur `clsid.wpn_pm_s` et `utils_ui` ne termine pas son import. Il n'y a pas de validation de création, destruction ou utilisation d'une arme réelle.

Le script stock associe `WP_PM` / `wpn_pm_s` à `CWeaponPM` et `se_item.se_weapon_magazined`. Le premier dérive de `CWeaponPistol` (`WeaponPM.h`), le second de `cse_alife_item_weapon_magazined`. `TEXT2CLSID` transforme `WP_PM` complété par des espaces ; l'entier Lua est l'index après tri de la Factory et dépend des enregistrements réussis. `CObjectItemScript` crée et adopte respectivement le client et le serveur, avec `_construct` et `init` (`object_item_script.cpp`). Le port possède un contrôleur HUD et des formats d'arme, mais ils ne fournissent pas encore ces objets vivants ni leur adoption, leurs références et leur raccordement aux registres ALife.

**Implémenté** : `AlifeManager::register_entity` refuse l'identifiant invalide, un identifiant d'objet occupé ou un identifiant de scénario déjà enregistré sans écraser les données existantes. `CALifeObjectRegistry::add` et `CALifeStoryRegistry::add` sont les références pour les contrôles de collision. `insert_entity` reste disponible avec sa sémantique de remplacement pour les chemins existants ; le nouveau contrôle ne couvre donc pas tous les appels publics. Les champs publics du registre permettent encore des mutations directes.

**Intégré** : le chargement des entités issues de `level.spawn` utilise le contrôle, journalise et ignore les objets refusés. Cette intégration concerne l'identité dans le registre existant ; elle n'implémente pas l'adoption C++, les callbacks d'enregistrement, les relations d'inventaire ou la Factory d'arme.

**Testé** : le test `live_registry_rejects_duplicate_identity_without_overwriting` vérifie le refus de doublons et de l'identifiant invalide, la préservation des index, la suppression et la réinscription d'une fixture. Il ne valide ni une instance réelle ni l'absence de fuite mémoire d'un objet Lua. **Validé avec Anomaly** : la suite utilise l'installation pour ses sondes stock, mais aucune arme créée depuis celle-ci n'a été validée.

Fichiers modifiés : `crates/xray-engine/src/alife_manager.rs`, `crates/xray-engine/tests/world_alife_integration.rs`, documentation. Sauvegarde : `backups/weapon_lifecycle_20261218`.

Prochain travail : raccorder au propriétaire moteur la création et l'adoption des vrais objets client/serveur `WP_PM`, leurs bases et le cycle de vie dans les registres et l'inventaire, puis rejouer les scripts originaux. Les autres créateurs partageant les bases `se_weapon_magazined` pourront ensuite suivre ; aucun ordre de priorité supplémentaire n'a été validé par un import complet.

Tests groupés `cargo test -p xray-script -p xray-engine --no-fail-fast -j 1` avec installation stock : 109 réussis, 7 ignorés, code 0. Builds debug et release `xray-engine` : code 0 et exécutables vérifiés. Aucune capture ou validation graphique n'a été réalisée.
