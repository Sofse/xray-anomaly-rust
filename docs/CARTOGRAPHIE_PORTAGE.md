# Cartographie de travail du portage — 18 décembre 2026

## Déplacement pendant le saut

Dans `alife_manager/npc_combat/`, `monster.rs` associe les animations aux paramètres LTX et échantillonne la pose. `monster/jump.rs` transpose le contrôle de saut de `control_jump.cpp` et les conditions du chien de `dog.cpp`. `tactics.rs` actualise les sommets ALife du combattant et de son inventaire après chaque pas physique. Les [scénarios du Cordon](AI_PARITY_IMPLEMENTATION.md#attaques-sautées) passent par les groupes créés par Lua.

## De la perception au repli

Dans `alife_manager/npc_combat/`, `weapon_effectiveness.rs` décode les tables 61 à 66 et calcule les probabilités. `panic.rs` regroupe les combattants proches, applique le seuil et choisit la direction de fuite des mutants. `tactics.rs` conserve le choix des couverts pour les stalkers et exécute les deux types de trajet. [Comparaison C++](AI_PARITY_IMPLEMENTATION.md#panique-et-repli).

## Du contact à la frappe du mutant

`xray-script/src/relations.rs` traduit les valeurs de `monster_relations`. Dans `alife_manager/npc_combat.rs`, les observations alimentent `monster.rs`, qui classe les ennemis mémorisés et déclenche la frappe selon le mouvement OMF et les données LTX. Le scénario `pack_encounter` de `game_loop/squads/planning.rs` contrôle les dégâts et la reprise des ordres. [Résultats](AI_PARITY_IMPLEMENTATION.md#mutants).

## Du script au déplacement

`xray-script/native/level_objects.inc` transmet les requêtes à `xray-script/src/navigation.rs`. Pendant un appel monde, `game_loop/squads.rs` donne accès à ALife et à `level.ai`. Dans `alife_manager/`, `lua_navigation.rs` valide les ordres et les sérialise, `spatial.rs` résout les restrictions et `online_routes.rs` suit le chemin. Les tactiques et les routes partagent le filtre de cellules de la recherche A*. [Détails](AI_PARITY_IMPLEMENTATION.md#navigation-lua).

## Perception en ligne

Dans `crates/xray-engine/src/alife_manager/npc_combat.rs`, `Vision::exposure` et le rayon CFORM alimentent `Track::observe`. Le sélecteur conserve la dernière observation. `Brain::direct_sighting` conditionne les rapports et la lecture de l’arme dans `tactics.rs`. [Matrice IA](AI_PARITY_IMPLEMENTATION.md).

## Objets clients du niveau · 20 décembre 2026

| Appel Lua | Source C++ | Source Rust | Vérification |
|---|---|---|---|
| `level.object_by_id(id)` | `Level().Objects.net_Find` | Clients actifs issus de `AlifeManager.entities` et de la Factory | Acteur, stalker, mutant, arme, absences et invalidations |
| `obj:position()` | `CGameObject::Position` | Copie vectorielle de la position de l’entité | Mouvement, dépôt et restauration |
| `obj:level_vertex_id()` | `ai_location` | `level_vertex_id` enregistré | Changement de nœud et de niveau |

La carte des appels a guidé le choix de `_g` et `utils_obj`. Le parcours `alife_create` transmet la position et les deux vertex à une escouade serveur. Les trois appels sont intégrés et testés. Seul l’acteur a été comparé au client C++. La validation interactive Rust reste ouverte. Voir le [rapport](LIVE_OBJECT_API_IMPLEMENTATION.md).

## Ajout du 20 décembre 2026

| Fonction | Identifiée et extraite | Implémentée et intégrée | Testée | Comparée au C++ | En jeu |
|---|---|---|---|---|---|
| Distances, directions et produits vectoriels | Fvector et 14 [signatures générées](CPP_RUST_GENERATORS.md) | Rust et LuaJIT | Scripts installés et traces | [200 valeurs](CPP_RUST_DIFFERENTIAL_TESTS.md) | Non vérifié |
| angle_diff, angle_left, angle_left_xz, distance_3d | [Scripts installés](LUA_API_DEPENDENCIES.md) | Lua original chargé | Oui | Primitives seulement | Non vérifié |
| Autres noms de la carte | Candidats lexicaux | À vérifier par classe | Non établi par la carte | Non établi | Non établi |

Cette carte est un index de preuves et de dépendances, pas un inventaire exhaustif des fonctions ni une certification de parité. Les sources C++ du dépôt voisin sont la référence ; les chemins `src/` ci-dessous s'y rapportent. Les chemins `crates/` désignent le fork Rust actif. Les correspondances sont partielles : un fichier portant un nom analogue ne prouve pas l'équivalence. Le manifeste `anomaly_1_5_2_lua_manifest.json` est une observation antérieure. Le manifeste régénéré décrit la sonde de cette reprise et n'établit pas à lui seul l'intégration de toutes les interfaces UI.

## Systèmes et frontières

| Domaine | Référence C++ / dépendances | Points Rust et état établi |
|---|---|---|
| Démarrage, device, temps, niveaux | `src/xrEngine`, `src/xrGame`; ressources et VFS avant scripts et niveau | `xray-engine/src/main.rs`, `game_loop.rs`, `timer.rs`, `world_loader.rs`, `level_transition.rs` : boucle et chargement présents ; bootstrap Anomaly explicite, menu ordinaire Rust. Les transitions du jeu original restent à comparer. |
| Mémoire, fichiers, configurations | `src/xrCore`, `src/xrXMLParser`, `xrEngine` ; alias, archives, INI | `xray-core`, `xray-vfs`, `xray-formats` ; VFS et parseurs intégrés, `xray-script/src/ini.rs` expose un sous-ensemble. La compatibilité de tous les montages et cas d'erreur n'est pas établie. |
| Lua, Luabind, callbacks et durée de vie | `xrServerEntities/script_storage.cpp`, `script_engine.cpp`, `script_engine_export.cpp`, `object_item_script.cpp` ; exports avant registrateurs | `xray-script/src/lib.rs`, `native/lua_bridge.c`, `native/lua_compat.cpp` : LuaJIT et sous-ensemble d'exports, auto-import, factory et références. Les classes de jeu et l'adoption serveur sont incomplètes ; des erreurs d'import restent visibles. Voir `ANOMALY_LUA_BOOTSTRAP.md` pour l'ordre et `PORTING_STATUS.md` pour les corrections plus récentes. |
| UI, texte et menus | `xrGame/ui`, `ScriptXMLInit.cpp`, scripts `ui_main_menu` et XML via VFS | `xray-script/src/ui.lua`, `xml.rs`, `ui_draw.rs`; `xray-engine/src/render_bridge.rs`, `game_loop.rs` : hiérarchie, plusieurs widgets, callbacks, XML et dessins raccordés. `CUIMessageBoxEx` et constructeur `MAIN_MNU` testés avec services simulés ; saisie, styles, services et navigation réelle restent partiels. HUD, PDA, inventaire et dialogues du fork ne sont pas démontrés équivalents à leurs homologues scriptés. |
| Rendu, DDS, géométrie, éclairage, post-traitement | `src/Layers`, `xrEngine`, `xrParticles`; shaders, textures, caméra et ressources de niveau | `xray-render-dx12/src/{renderer,geometry,texture,lighting,postprocess,particle,ui_canvas}.rs`, `xray-formats/src/{ogf,shaders_xr}.rs`, `xray-engine/src/render_bridge.rs` : pipeline et soumission existent. Pas de comparaison visuelle générale avec Anomaly ; matériaux, blending, shaders et effets ne sont pas tous validés. |
| ALife, serveur, groupes et graphe | `xrServerEntities/object_factory_register.cpp`, `xrserver_objects_alife_monsters_script3.cpp`, `xrGame/alife_online_offline_group.cpp`, registres et scheduler | `xray-engine/src/alife_manager.rs`, `alife_manager/spatial.rs`, `xray-formats/src/{spawns,scop,scoc,ai_graph}.rs` : états et entités vivantes Rust utilisés dans le moteur. Aucune preuve d'une hiérarchie CSE Lua reliée au registre vivant ; groupe, bascule et planification originaux restent à porter ensemble. |
| Joueur, interactions, santé, objets, armes, quêtes, commerce, factions | `xrGame`, scripts, configurations, entités et physique | `xray-engine/src/{camera,physics,inventory_animation,hud_weapon,ui_inventory,ui_pda}.rs` et `game_loop.rs` contiennent des fondations ; ne prouvent pas les règles, interactions, quêtes ou dialogues complets du jeu. Adopter une paire client/serveur vivante précède leur extension fiable. |
| Physique et collisions | `xrPhysics`, `xrCDB`, géométrie et entités | `xray-engine/src/physics.rs`, `xray-formats/src/cform.rs`, `world_loader.rs` : contrôleur capsule et requêtes de collision présents ; pas de parité démontrée avec le solveur C++. |
| Son et audio 3D | `xrSound` ; ressources et position du monde | `xray-audio/src/{backend,manager,mixer,spatial,ogg_vorbis}.rs` : composants existants ; intégration et comportement complet des événements scriptés à vérifier. |
| Animations, squelettes et particules | `xrEngine`, `xrParticles`, modèles et temps | `xray-formats/src/{omf,skinning,particles,particle_sim}.rs`, `xray-render-dx12/src/particle.rs` : lecture/simulation ou rendu partiels, pas de parité des graphes d'animation démontrée. |
| Météo, jour/nuit | `xrEngine` ; configurations, horloges, rendu et audio | `xray-formats/src/weather.rs`, `xray-engine/src/world_loader.rs`, `xray-render-dx12/src/{sky,clouds,rain}.rs` : états et parties du rendu existent ; comparaison en jeu restant à faire. |
| Sauvegarde, configuration utilisateur | `xrGame`, `xrServerEntities`, cycle de vie des objets | `xray-engine/src/save_store.rs`, `xray-formats/src/{savegames,scop,scoc}.rs` : F5 et stockage ont des tests ; une sauvegarde complète de la simulation et la compatibilité des sauvegardes originales ne sont pas établies. |
| Réseau | `xrNetServer` | `xray-net/src/{transport,session,protocol,reliability}.rs` existe ; compatibilité protocolaire originale non établie et hors chemin critique solo. |

## Graphe de dépendances à vérifier par tranche

Les flèches vont du consommateur vers ses prérequis, et indiquent des dépendances de travail plutôt qu'un graphe exhaustif d'appels :

```mermaid
graph TD
  Menu[Menu original MAIN_MNU] --> Boot[VM, exports et registrateurs]
  Menu --> Services[Services menu, niveau, musique et commandes]
  Menu --> UI[UI, XML, localisation, entrée et callbacks]
  UI --> Draw[UiDraw, VFS, DDS, polices et DX12]
  Entree[Nouvelle partie / chargement] --> Menu
  Entree --> Niveau[Chargement niveau, spawn, acteur, caméra]
  Niveau --> VFS[VFS, configurations, formats et ressources]
  Niveau --> Vie[Factory CSE, identité, registre vivant, cycle de vie]
  Boot --> Vie
  Groupe[Groupes, escouades, smart terrains] --> Vie
  Groupe --> Sim[Graphe, restrictions, scheduler, online/offline]
  Gameplay[Inventaire, armes, quêtes, dialogues] --> Niveau
  Gameplay --> Vie
  Sauve[Sauvegarde complète] --> Vie
  Sauve --> Sim
```

## Ordre et choix

1. **Menu utilisable** : identifier les contrats réels de `main_menu`, `level` et musique, relier création/destruction du dialogue, entrée et commandes au cycle moteur ; tester avec scripts et ressources stock, puis vérifier visuellement. Impact très élevé, complexité et risque moyens/élevés. La sonde existante est une base, pas un test de démarrage réel.
2. **Entrée en partie verticale** : raccorder action de menu à chargement de sauvegarde/nouvelle partie, spawn, acteur et caméra ; tester explicitement les échecs et l'état du monde. Impact très élevé, dépend du lot précédent et de la factory.
3. **Identité et cycle de vie CSE** : factory, registre partagé accessible à Lua et consommateurs, spawn/destruction et sauvegarde d'une paire client/serveur ; puis groupe et simulation avec scheduler et transitions. Débloque de nombreux registrateurs, mais les diagnostics lexicaux ne suffisent pas à chiffrer les symboles réellement absents.
4. **Gameplay vertical** : déplacements/collisions, interactions et inventaire/armes, HUD puis dialogues et quêtes, en suivant les dépendances des scripts réels.
5. **Parité progressive des systèmes transversaux** : physique, audio, animation, météo, rendu et sauvegardes, sans les repousser lorsqu'une tranche précédente en dépend effectivement ; réseau après le solo sauf exigence contraire.

L'outil relançable depuis `crates/`, `cargo run -p xray-script --example anomaly_lua_manifest -- ../docs/anomaly_1_5_2_lua_manifest_current.json`, combine inventaire lexical et observation dynamique. Définir `XRAY_ANOMALY_ROOT` sur l'installation ; ajouter `--check` compare au manifeste existant. Les appels lexicaux peuvent viser des variables, alias ou valeurs dynamiques ; un échec d'import peut masquer les dépendances suivantes. La sonde `anomaly_bootstrap_probe` montre les exports et erreurs observés, mais injecte des services pour construire le menu. Ne pas traiter les nombres du manifeste comme un décompte de classes réellement manquantes.
