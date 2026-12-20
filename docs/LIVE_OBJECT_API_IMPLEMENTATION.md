# Objets clients accessibles à Lua · 20 décembre 2026

Le script Anomaly d’origine reste en Lua. Le moteur lui fournit l’objet client demandé, sa position et ses identifiants de navigation. Le parcours vérifié va jusqu’à la création d’une escouade serveur depuis cet objet.

## Référence C++ Anomaly 1.5.2

- Dans `src/xrGame/level_script.cpp` (134–160 et 2986–2988), `level.object_by_id(u16)` cherche un `CGameObject` avec `Level().Objects.net_Find`. La table réseau de `src/xrEngine/xr_object_list.h` exclut 0xffff. Un objet introuvable donne `nil`. Les surcharges sans ID ou avec `nil` signalent aussi l’erreur.
- `src/xrGame/GameObject.cpp` (1069) associe au client apparu un `CScriptGameObject` créé à la demande. Le cache C++ ne garantit pas une même enveloppe Lua à chaque appel.
- Dans `src/xrGame/script_game_object.cpp` (108 et 164), `position()` rend un `Fvector` par valeur issu de la translation de la transformation (`xrEngine/xr_object.h`). `level_vertex_id()` lit le nœud local `u32` de `ai_location` (`ai_object_location_inline.h`). Le getter ne lance aucune recherche spatiale.
- Le serveur reste accessible via `alife():object(id)` avec les champs `.id`, `.position` et `.m_level_vertex_id`. Un membre hors ligne peut donc exister sur le serveur sans client disponible.

## Implémentation et intégration

Dans `crates/xray-engine/src`, `alife_manager.rs`, `alife_manager/{level_objects,spatial,squads}.rs` sélectionnent les entités du niveau actif depuis `AlifeManager.entities`. L’acteur dépend de son apparition client, les membres de leur état en ligne et les objets attachés de leur propriétaire. Une escouade de simulation seule est exclue. Les ID retirés entre deux publications signalent les remplacements.

`game_loop.rs` et `game_loop/{items,squads}.rs` synchronisent le jeu et les scripts. À l’attachement, la position de l’acteur suit les pieds physiques. Le moteur publie les coordonnées et les vertex enregistrés par ALife. Le graphe global, le nœud local de **level.ai** et l’ID réseau restent distincts. Un nœud invalide conserve la valeur 4294967295. La transition recrée les clients de la Factory et la fermeture de session invalide les anciennes références.

Dans `crates/xray-script`, `src/{level_objects,lib}.rs`, `build.rs` et `native/{lua_compat.cpp,level_objects.inc}` raccordent les lots ordonnés au registre existant `xray.engine.client_objects`. Aucun pointeur vers les entités Rust ne survit à la publication. La Factory conserve les classes de l’acteur et des objets d’inventaire. Les autres clients compatibles utilisent la classe commune. Les méthodes `id()` et `game_vertex_id()` complètent les trois appels. Le vecteur utilise les bindings existants. Le namespace `db` reçoit l’acteur quand il est chargé.

Les références actives résistent au ramasse-miettes et suivent les mises à jour. Une recherche infructueuse renvoie `nil`. Une lecture sur une référence retirée provoque une erreur Lua interceptable par `pcall`. Rust refuse aussi les nombres négatifs, fractionnaires ou hors plage et omet l’avertissement C++ sur argument absent. Ces protections ne prouvent pas une conversion identique à luabind.

## Tests avec les données installées

Les tests de `alife_manager/level_objects.rs` et de `game_loop/squads/planning/tests/live_objects.rs`, déclarés par `planning.rs`, ont réussi sur l’arbre destiné à la publication.

| Scénario | Résultat observé |
|---|---|
| `stock_actor_level_location` | Acteur de all.spawn, Factory, nœud invalide, doublon refusé, destruction et réutilisation d’ID après collecte Lua |
| `stock_live_objects` au Cordon | Acteur 0 au nœud 34075, graphe 454. Stalker 664 et mutant 684 accessibles. Le mutant 733 change de position et de nœud en gardant sa référence |
| Inventaire et monde | L’arme wpn_fort passe au nœud 34076 après dépôt. La suppression invalide la référence conservée |
| Disponibilité et restauration | Le stalker hors ligne reste accessible au serveur. Nouvelle référence à son retour. Position et nœud restaurés depuis les données SCOP après fermeture de session |
| Passage à la Décharge | L’acteur rejoint le nœud 186053 du graphe 641. Les références du Cordon sont invalides |
| `stock_live_trace` | Sur fake_start, `_g.alife_create` crée une `stalker_sim_squad_novice` à partir du client acteur. Position et deux vertex vérifiés dans Lua et dans ALife, puis suppression de l’escouade |

Les fonctions installées `get_object_by_id`, `distance_between` et `utils_obj.get_commander` ont également été exécutées. Le test des boulons de la Factory et les 31 tests de bibliothèque de xray-script passent. La compilation de contrôle de xray-engine avec ses tests et dépendances réussit.

```powershell
$env:XRAY_ANOMALY_ROOT = (Resolve-Path ../anomaly).Path
cargo check --locked --manifest-path crates/Cargo.toml -p xray-engine --tests
cargo test --locked --manifest-path crates/Cargo.toml -p xray-script --lib
cargo test --locked --manifest-path crates/Cargo.toml -p xray-engine --lib -- --include-ignored --test-threads=1 stock_actor_level_location stock_live_objects stock_bolts_follow_economy
```

## Comparaison et limites de validation

La [procédure différentielle](CPP_RUST_DIFFERENTIAL_TESTS.md#objets-clients) utilise `scripts/live_object_probe.lua` et `scripts/live_object_diff.py`. Seul l’acteur de fake_start a été comparé au client C++ en exécution. Le déplacement est imposé par chaque moteur avant lecture. Après déplacement, les coordonnées et le nœud concordent. À l’apparition, Rust mesure environ +7,27 mm sur Y et −1,02 µm sur Z. Le premier update C++ et l’attachement Rust avec recalage au sol échantillonnent des phases différentes. La cause exacte reste ouverte. Pour satisfaire l’identité stable, Rust donne vrai pour `rawequal` entre deux recherches alors que le client C++ donne faux.

La validation Rust utilise le runtime sans fenêtre. Aucun contrôle visuel du rendu ou parcours manuel en jeu n’a été réalisé. Les appels directs à `ScriptEngine.execute` voient la dernière publication. Après une mutation externe, utiliser le parcours `EngineRuntime.execute_script` ou attendre la synchronisation du jeu. La classe commune ne couvre pas toutes les méthodes spécialisées des PNJ. Le déplacement par `utils_obj.send_to_nearest_accessible_vertex` dépend encore de `accessible` et `set_dest_level_vertex_id`. Les autres appelants repérés dans `xr_effects`, `axr_companions` et `tasks_agent_rescue` restent à valider dans leurs scénarios complets.
