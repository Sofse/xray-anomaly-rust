# Portage Rust d’Anomaly 1.5.2 — où investir le prochain sprint

## Suite des rencontres avec les mutants

[Comparaisons des mutants](AI_PARITY_IMPLEMENTATION.md#mutants). Comparer les trajectoires de fuite et les changements de groupe pendant une alerte avec le moteur natif. Comparer les attaques en course du sanglier. Pour les [sauts du chien, du chat et du pseudochien](AI_PARITY_IMPLEMENTATION.md#attaques-sautées), enregistrer en partie les positions de l’os racine, la correction du cap sur cible mobile et les collisions entre personnages. Vérifier la reprise après une sauvegarde en vol. Valider les territoires définis par plusieurs points, la recherche prolongée, les sons et les changements de cible en jeu.

Dans les archives installées, `VictoryProbability.efd` (66) prend `FinCreatureEffectiveness` (65) et `AccWeaponEffectiveness` (64). La première dépend de `IntCreatureEffectiveness` (63), puis de `CreatureEffectiveness` (62). La seconde dépend de `WeaponEffectiveness` (61), déjà lu par les tactiques. Le [banc de décision](AI_PARITY_IMPLEMENTATION.md#panique-et-repli) couvre cette chaîne. Vérifier en partie les dérogations Lua aux profils et les rangs de combat enregistrés par le gestionnaire de groupe.

## Suite de la navigation Lua

[Parité IA](AI_PARITY_IMPLEMENTATION.md#navigation-lua). Le test du Cordon exerce le trajet individuel, la reprise après sauvegarde et le changement de niveau. Comparer les bordures des restrictions complexes avec le moteur natif. Vérifier les appels depuis les schémas Lua autonomes et le retour au poste après le remplacement du commandant. Poursuivre les mesures de vision de nuit et en souterrain.

## Mise à jour du 20 décembre 2026

Les distances et orientations de vector sont intégrées. La [carte des appels](LUA_API_DEPENDENCIES.md) place maintenant la résolution des objets actifs et leur position en tête des dépendances transversales à vérifier. Suivre un objet réel de object_by_id à position puis à une condition de mission lors du passage hors ligne. Étendre ensuite le [banc différentiel](CPP_RUST_DIFFERENTIAL_TESTS.md) aux changements de tâche et à la restauration. Le bilan du 18 décembre ci-dessous est historique.

**Audit du 18 décembre 2026 · Solo · Décision de développement**

**Priorité unique — rendre une arme du Cordon réellement ramassable et persistante.** Partir de la Nouvelle partie existante, matérialiser le Fort de `all.spawn`, le ramasser, l’équiper, modifier son état et retrouver la même arme après rechargement. Commencer par une passe Release au premier plan sur le parcours actuel. Cette passe fixe le point de départ et révèle les éventuels défauts d’entrée ou de rendu à corriger pour jouer la séquence.

Ce choix met à l’épreuve la Factory, ALife, le rendu des objets, la propriété, le HUD et les sauvegardes avec **un seul type de créateur déjà présent**. Le Fort et le PM ont le même CLSID mais des capacités différentes. Une confusion entre classe, section et instance se verra immédiatement. La réussite de cette tranche ne suffira pas à déclarer la parité de Nouvelle partie ou d’ALife.

## 1. État réel du portage

### Ce qui a changé

Le [rapport Nouvelle partie](RAPPORT_NOUVELLE_PARTIE_20261218.md), les rapports [Factory](RAPPORT_FACTORY_OBJETS_20261218.md) et [PM](RAPPORT_ARME_PM_20261218.md), le [sprint First Playable](RAPPORT_FIRST_PLAYABLE_SPRINT_20261218.md) et le [bilan de session ALife](RAPPORT_SESSION_ANOMALY_20261218.md) décrivent des étapes successives. Les échecs de `utils_item` sur les identifiants des armes ont été dépassés. Le [dernier bilan](RAPPORT_FIRST_PLAYABLE_20261218.md) documente la création du joueur. Les [essais du menu original](RAPPORT_MENU_ORIGINAL_20261218.md) restent utiles pour distinguer ouverture et rendu.

La comparaison avec `backups/first_playable_actor_20261218_1840` fait ressortir trois changements vérifiables dans les sources actuelles.

- `game_loop.rs` ajoute la récupération des choix, la session et ses objets. `alife_manager.rs` ajoute le registre spécialisé, les sommets et les enfants. `actor.rs` sépare l’objet serveur, le client et la représentation du registre. Les deux tests stock du parcours ont bien été ajoutés dans `engine_lifecycle.rs` et `world_alife_integration.rs`.
- `xray-script/src/lib.rs`, `native/lua_compat.cpp` et `src/ui.lua` relient les créateurs, les tables d’instances et les contrôles Lua. Le lanceur `main.rs` est inchangé par rapport à cette copie. L’option `--original-menu` reste nécessaire pour choisir le menu Anomaly.
- `level_transition.rs` ajoute `rollback_transition`. Le parcours initial vers le Cordon et le changement de carte en cours de partie empruntent deux chemins distincts.

Dans la suite, les fichiers Rust du moteur sont sous [crates/xray-engine/src](../crates/xray-engine/src), les tests sous [tests](../crates/xray-engine/tests), les bindings sous [xray-script](../crates/xray-script) et les formats sous [xray-formats/src](../crates/xray-formats/src). Les références C++ viennent du dépôt voisin `xray-anomaly-main/src`. Les scripts et LTX cités sont ceux lus par le VFS de l’installation `Desktop/anomaly`.

### Ce que contient le Cordon installé

| Source examinée | Observation | Conséquence |
|---|---|---|
| `levels/l01_escape/level.spawn` | 234 octets, un paquet `actor`, ID 65535, position approximative (−32,84, −6,42, −16,87) | Réutiliser tous ses paquets ne peuplera pas le Cordon. Son acteur local peut entrer en concurrence avec l’acteur de session. |
| `spawns/all.spawn` | 18 652 définitions. 875 rattachées à `l01_escape` par le sommet de jeu, dont 21 `smart_terrain`, 53 `inventory_box`, 53 `space_restrictor` et 6 `level_changer` | Réservoir de candidats. La sélection, les constructeurs, la localisation et les règles de mise en ligne déterminent les instances visibles. |
| Acteur et PM | `fake_actor` porte le spawn 1007. Les six `wpn_pm` de l’archive sont à Jupiter (4), Garbage (1) et Pripyat (1). Aucun au Cordon. | Le PM donné à la création est une instance créée par Rust. Il n’atteste aucun ramassage ni peuplement local. |
| `esc_wpn_fort` | Spawn 15761, section `wpn_fort`, version 128, sommet de jeu 362, ID et parent 65535, position ≈ (343,03, 18,71, 242,73). Modèle `meshes/dynamics/weapons/wpn_fort/wpn_fort.ogf` lisible. | Cas réel distinct du PM, éloigné du village. Son admissibilité et sa visibilité effectives restent à vérifier. |

Mesure en mémoire avec l’exemple existant `xray-vfs/examples/read_game_file.rs`. Lecture des sommets du bloc 1 et du graphe du bloc 4 suivant `spawns.rs:1066–1128` et `ai_graph.rs:2112–2166`. Jointure de l’identifiant de sommet de jeu lu dans le préfixe ALife de chaque état avec le niveau du graphe. Aucune arête de spawn lue dans cette archive. Cette observation ne dispense pas de gérer les indicateurs des constructeurs. Le total de 875 décrit les données brutes avant sélection, scripts et éventuelles corrections de localisation. Il ne constitue pas un objectif de population.

## 2. First Playable vérifié

**Verdict — le test pilote la session, la jouabilité interactive reste à démontrer.** Aucun élément ne démontre qu’une personne s’est déplacée dans une fenêtre active. « En jeu » exige ici une observation du parcours dans la Release visible au premier plan. « Avec Anomaly » désigne précisément ce que prouvent les ressources installées. « Partiel » limite le constat au comportement indiqué.

| Étape | Implémenté | Intégré | Testé | Avec Anomaly | En jeu | Preuve et limite |
|---|---|---|---|---|---|---|
| 1. Démarrer la Release | Oui | Oui | Rapport | Oui, rapport | Non établi | Exécutable présent, 6 504 960 octets. Lancements rapportés avec sortie 0, dont deux graphiques sans dessins observés. |
| 2. Afficher le menu original | Oui | Sur option | GPU masqué | Soumission oui | Non établi | `engine_lifecycle.rs:315–339`, commandes UI positives et attente GPU. Pixels non observés. |
| 3. Ouvrir Nouvelle partie | Oui | Oui | Entrée simulée | Oui, dialogue | Non établi | `engine_lifecycle.rs:393–475,526–544`. Dialogue, listes, nom et bouton construits. Navigation complète et clic Start à vérifier. |
| 4. Créer une session | Oui | Partiel | Lua dirigé | Oui, un choix | Non établi | `OnStartGame` puis commande console réelle. Choix injectés par le test. |
| 5. Acteur serveur et client | Oui | Oui, cas local | Stock | Oui | Non établi | `actor.rs`, `net_spawn`, ID 0, nom, instance locale, position. Adoption native complète non prouvée. |
| 6. Enregistrement ALife | Oui | Oui, acteur et PM | Stock | Oui, ciblé | Non établi | `world_alife_integration.rs:917–953`, réservation, enfant, refus de suppression du parent. `alife():object(0)` vérifié séparément. |
| 7. Transition originale depuis `fake_start` | Partiel | Raccourci Rust | Origine et arrivée | Partiel | Non établi | Origine 5303/315 et arrivée 454/34075. Aucune preuve d’exécution du `ChangeLevel` Lua ni d’un monde initial chargé. |
| 8. Charger le Cordon | Oui | Oui | Stock sans rendu | Oui | Non établi | `levels/l01_escape` chargé, pieds et caméra vérifiés. Diagnostic terrain séparé. |
| 9. Rendre la scène DX12 | Oui | Oui | Scène synthétique | Ressources et transfert seulement | Non établi | `render_physics_pipeline.rs:468–648`. La scène de test nommée `l01_escape` est fabriquée. Aucune image du Cordon confirmée. |
| 10. Caméra première personne | Oui | Oui | Stock et synthétique | Hauteur oui | Non établi | Hauteur des yeux à 0,05 près. Rotation relative et blocage en UI sur fixture. |
| 11. Déplacements | Oui | Oui | Entrée simulée | Oui, marche avant | Non établi | `engine_lifecycle.rs:617–635`, W sur dix pas de boucle, déplacement horizontal > 0,05 et X/Z serveur à 0,001 près. |
| 12. Collisions | Oui | Oui | Synthétique | Partiel | Non établi | Capsule, sol, murs et marches dans `physics.rs:833–939`. Mouvement stock sans assertion de blocage sur un obstacle du Cordon. |
| 13. Inventaire | Oui | Oui, limité | Stock et synthétique | PM présent | Non établi | Hydratation réelle. Affichage, glisser-déposer et raccourcis principalement sur fixtures. |
| 14. Équiper le PM | Oui | Oui | Appels directs | Oui, emplacement | Non établi | `equip_item` et `unequip_slot` sur `Pistol`, lignes 586–616. L’arme peut déjà être auto-équipée. Aucun clic ni tir stock vérifié. |
| 15. HUD du joueur | Oui | Partiel | Synthétique | Non établi de bout en bout | Non établi | Vie et endurance issues de l’acteur, munitions issues du contrôleur HUD. Pas d’assertion reliant un tir stock à la sauvegarde. |
| 16. Interagir avec le monde | Partiel | Partiel | Dialogue synthétique | Non démontré | Non établi | `scan_use_target` et `interact_with_target` appelés. Aucun objet du Cordon ramassé dans le test stock. |

### Deux écarts déterminants

1. **Le test franchit lui-même une partie de l’écran.** Dans [engine_lifecycle.rs](../crates/xray-engine/tests/engine_lifecycle.rs) lignes 516–550, la fenêtre est masquée, le renderer désactivé. Après Entrée, le test fixe `dlg.access`, faction, carte et nom puis appelle `dlg:OnStartGame()`. Le script installé branche `btn_start` ligne 743. L’essai distinct du bouton Retour emploie une fenêtre de test. Le chemin utilisateur reste à démontrer.
2. **La destination est correcte pour le cas testé.** Dans `ui_mm_faction_select.script:43,188–203,306–359,369–423`, les callbacks de chargement et de première mise à jour traitent les choix, créent les objets et demandent `ChangeLevel`. Rust relit `axr_options.ltx`, résout le LTX puis repositionne directement les instances avant `load_world` (`game_loop.rs:743–780,979–1171`). Il recherche uniquement `wpn_pm` et retombe toujours sur ce PM, capacité 8, même si le choix l’omet (840–861). Difficulté, économie et histoire sont lues sans application équivalente établie ici.

La boucle autorise le rendu si la fenêtre est masquée **ou** au premier plan (`game_loop.rs:1747–1786,2546–2549`). Le rapport attribue les statistiques nulles des deux essais visibles à l’absence de focus. La condition du code est cohérente avec cette explication. Une sortie 0 ou un compteur de boucle ne garantit aucune image présentée.

## 3. Maturité des systèmes

L’échelle va du format ou prototype (**1**) au raccordement partiel (**2**), puis au parcours ciblé vérifié sur données installées (**3**). Les niveaux supérieurs exigent un parcours interactif reproductible avec reprise (**4**) puis une parité vérifiée sur des scénarios variés (**5**). Le niveau porte sur le périmètre nommé. Aucune moyenne globale.

| Domaine | Niveau | Ce qui tourne effectivement | Limite décisive et preuve |
|---|---|---|---|
| A · Factory et objets | 3 acteur/PM, 2 général | CLSID normalisé et trié, refus des doublons de clé et de nom, créateurs conservés, `init` serveur et `_construct` client, rattachement au joueur et retrait. | `xray-script/src/lib.rs:799–946,1357–1386,1729–1745`. Les tables Lua retiennent des objets séparés. Retirer une référence laisse la collecte à Lua. Le contrat d’adoption, d’erreur et de destruction reste à établir par famille. |
| B · Inventaire | 3 PM, 2 reste | Hydratation native ou par parent, `source_id`, grille, emplacements, usages, soins, export SCOC. | `ui_inventory.rs:2007–2180,2676–2800,2822–2956,3103–3117`. Ramassage et consommation ne forment pas un transfert serveur complet. Artefacts et munitions classés, effets, réserves et échanges persistants non démontrés. |
| C · Session et joueur | 3 | Joueur local, identifiants, caméra, capsule, sprint, endurance, saignement, santé, synchronisation client → serveur. | `game_loop.rs:2145–2269,2431–2444`. La simulation met à jour le serveur Rust. Les appels `sync_server_object` repérés concernent création et repositionnement initial. Suivi Lua continu et autres choix de départ à tester. |
| D · ALife et IA | 3 archive, 1–2 simulation | GUID, racines, graphe, horloge, registres, volumes et contrôle de destination de stalkers ou mutants déjà animés d’une vitesse. | `alife_manager.rs:1278–1322` ignore les hors-ligne. `scheduled_objects` est alimenté mais son contenu ne pilote pas de décisions. Recherche de chemin dans `ai_graph.rs`, volumes dans `alife_manager/spatial.rs`, sans chaîne autonome objectifs → itinéraire → mouvement. Groupes, postes de smart terrains, relations dynamiques et simulation distante ouverts. |
| E · Gameplay | 2 | Visée, recul, tirs, rechargement, impacts, dégâts aux entités, sons, étincelles, HUD et ciblage. | `game_loop.rs:2272–2308,2372–2404`, `hud_weapon.rs:2221–2225,2322–2530`. La cible du test de combat est synthétique. Blessures détaillées, comportement adverse, état partagé de l’arme et équipement protecteur incomplets. |
| F · Monde | 2 | Heure, cycles météo, pluie, humidité, orage et audio avancent dans la boucle. | `world_loader.rs:221–320`, `game_loop.rs:2474–2510`, `test_world_loader_and_weather_cycle_from_vfs`. Une zone décodée ne prouve ni dégâts d’anomalie, ni émission avec mise à l’abri, ni renouvellement d’artefacts, écologie ou événements autonomes. |
| G · Activités | 1–2 | PDA alimenté par les quêtes enregistrées, choix de tâche active, communautés LTX, dialogue local. | `ui_pda.rs:252–415`, `xray-script/src/ui.lua:228–272`, `ui_inventory.rs:3070–3088`. Répliques et offre de trousse écrites en dur. Attribution de mission, récompense, prix, stocks, réputation et conséquences de faction stock non démontrés. |
| H · VFS, niveaux, rendu et physique | 3 lecture, 2 scène jouée | Archives, géométrie, DDS, CFORM et index spatial, passes DX12, volumes de voyage et restauration de source. | `world_loader.rs:682–715`, `render_bridge.rs:1103–1186`, `level_transition/routes.rs:85–145`. Vérifier pixels, collisions dynamiques et coût réel avec population. |
| H · Animation, son, particules | 2 | Pose des mains et armes OGF, animation du sac, pas, écouteur, occlusion, sons météo et particules d’impact. | `inventory_animation.rs`, `hud_weapon.rs:1384–1443,2566–2632`, `game_loop.rs:2203,2465–2542`. Pas de preuve de parité locomotion PNJ, mixage entendu ou bibliothèque complète d’effets. |
| H · Sauvegarde | 2 | Écriture par paire, lecture SCOP, compagnon SCOC, météo, quêtes, inventaire natif et raccourcis sur fixtures. | `save_store.rs:37–105`, `game_loop.rs:454–486,1548–1596`. La reconstruction des instances, références et créateurs du monde neuf reste ouverte. |
| H · Lua, UI, mods | 3 bootstrap/menu, 1–2 jeu | LuaJIT, VFS, namespace, XML, boutons, EditBox, ComboBox et services du menu. | `anomaly_bootstrap_probe.rs`, `ui.lua`, `lua_compat.cpp`. Un import interrompu, 48 commandes de préréglage rejetées. Absence de preuve de compatibilité étendue avec les mods ou de boucle complète des scripts de jeu. |

## 4. Dépendances structurantes

```text
VFS + LTX + all.spawn + graphe        Menu Lua → choix de personnage
              ↓                                   ↓
sélection des définitions admissibles     demandes de création par section
              └──────────────────┬────────────────┘
                  section → CLSID → créateur
                                ↓
         objet serveur typé + ID + origine + propriétaire
                                ↓
       registres ALife + callbacks + représentation Lua cohérente
               ├─ monde actif → client → rendu et ciblage
               ├─ parent → inventaire → équipement → HUD et combat
               ├─ état sérialisable → restauration et voyages
               └─ planification + bascule en ligne / hors ligne
                         ↓
              groupes + navigation + smart terrains
                         ↓
              PNJ, rencontres, factions, activités
```

La création par section doit aussi fonctionner pour un objet donné au départ, sans sommet de spawn d’origine. Les sauvegardes se vérifient dès la première famille, puis s’étendent à mesure que les contrats se stabilisent.

| Contrat C++ examiné | Écart du chemin Rust et effet |
|---|---|
| `xrGame/alife_update_manager.cpp:253–275`, `alife_surge_manager.cpp:53–68`, `alife_spawn_registry_spawn.cpp:71–153` | Le C++ réserve 0, considère les spawns déjà représentés, filtre les racines et diffère `on_register`. Rust conserve les racines puis cherche le premier `actor` (`alife_manager.rs:312–325,660–685`). Aucun parcours général des racines pour les objets du monde neuf. |
| `xrServerEntities/object_item_script.cpp:22–74`, `xrGame/alife_simulator_base.cpp:187–212` | Adoption, copie Spawn et Update, distinction de l’origine et de l’ID vivant. Rust crée d’abord ses structures et tente ensuite les miroirs Lua. Plusieurs erreurs sont ignorées (`game_loop.rs:815–946`). Une entité peut donc exister d’un seul côté. |
| `xrGame/alife_simulator_base2.cpp:23–82`, `Inventory.cpp:129–316` | Le C++ lie registres, parent, enfants et notifications. Le chemin spécialisé Rust gère l’enfant de l’acteur (`alife_manager.rs:472–548`). Le ramassage UI écrit directement dans `entities` puis ajoute une ligne, même si la cible n’a plus été trouvée. Risque de doublon et de propriétaire divergent. |
| `xrGame/alife_update_manager.cpp:92–117`, `alife_online_offline_group.cpp:55–173,212–380` | La bascule et la planification sont des traitements actifs. L’inscription dans un ensemble Rust ne fait pas tourner un cerveau. Un groupe dépend d’abord de membres enregistrés, de leur état, de leurs sommets et des notifications de mort. |
| `xrGame/alife_storage_manager.cpp:154`, `alife_update_manager.cpp:159–200` | Le rechargement C++ réenregistre les objets. `AlifeManager::from_scop` reconstruit les projections, sans allocateur de nouvelle partie ni collection spécialisée d’armes. `attach_alife` rétablit l’acteur quand possible. Un inventaire affiché ne garantit pas la reprise des instances. |

## 5. Blocages par ordre de propagation

1. **Aucune source générale d’objets jouables dans le Cordon neuf.** Après acteur et PM, `game_loop.rs:1543–1547` ignore `level.spawn` si le registre est déjà rempli. Enlever cette garde importerait ici un acteur supplémentaire. En revanche, les changeurs peuvent déjà venir de `all.spawn` par `discover_authored_changers`. Préserver ce chemin distinct.
2. **L’état d’un objet se fragmente.** `ServerWeaponItem::spawn_new` initialise `source_packet: None` (`actor.rs:485–518`). L’export sans source produit un `DynamicObject` (`alife_manager.rs:1395–1420`), dont le constructeur met parent et origine à la sentinelle (`scop.rs:697–724`). Le SCOC peut présenter une ligne d’inventaire malgré cette perte. Risque établi par lecture, aller-retour du PM stock encore à reproduire.
3. **Le contrôleur de tir possède ses propres compteurs.** `build_weapon_spec_for_section` classe le Fort avec le PM, prend le modèle de 8 coups et sa réserve de 64, puis plafonne les munitions sauvegardées (`ui_inventory.rs:4099–4143`, `hud_weapon.rs:579–585`). Le tir et la recharge modifient ces compteurs. Aucun retour symétrique vers `server_items` repéré. Le C++ diminue le magasin et le remplit depuis les munitions (`WeaponMagazined.cpp:444,534–569`).
4. **Risque d’identité lors du voyage.** `level_transition.rs:1290–1296` réinjecte les paquets locaux. Un paquet `actor` sentinelle peut recevoir un ID dynamique puis remplacer `host_actor_id` via `insert_entity` (`scop.rs:933–937`, `alife_manager.rs:51–54,936–955,1024–1035`). Scénario déduit à tester. Les tests de restauration sur chargement échoué et annulation réseau réussissent. La resynchronisation GPU de secours ignore son résultat (1558). De plus, remplacer une session détruit l’ancienne après lecture de l’archive, avant chargement complet du nouveau monde (1067–1071 de `game_loop.rs`).
5. **Dépendances Lua ciblées.** La sonde retrouve **20 classes script enregistrées et 54 diagnostics distincts** de type `Cannot register class …`, premier `ce_smart_zone`. Ce décompte dédupliqué (`lib.rs:1694–1698`) ne mesure pas toutes les classes ou méthodes manquantes. `class_registrator.script:132` atteint `sim_squad_scripted.script:33` sans `cse_alife_online_offline_group`. L’export C++ combine objet dynamique et planifiable (`xrServerEntities/xrserver_objects_alife_monsters_script3.cpp:95–108`). Il faut relier membres et mise à jour avant de créditer l’import d’une simulation.
6. **Deux dialogues échouent encore.** `ui_load_dialog.script:146` appelle `InitWindow`, `ui_options.script:2495` appelle `InitFrameLine`. Les erreurs ont été reproduites. Le test vert exige actuellement une erreur et devra évoluer avec chaque correction. Ces écrans peuvent avancer indépendamment du chemin de création.

## 6. Comparaison des investissements

**Priorité** de 1 (différable) à 5 (à engager). **F** estime la fidélité apportée. **C/R** estime complexité et risque de régression, de 1 faible à 5 élevé. **G/D** donne un minimum indicatif de comportements gagnés et de systèmes qui en dépendent dans le périmètre envisagé. Ce sont des estimations d’architecture, sans addition entre lignes. Exemple pour la première ligne : apparition, ciblage, prise, équipement, changement d’état, reprise. Les dépendants sont ALife, Lua, rendu, inventaire, combat/HUD et sauvegarde.

La charge **S** correspond à une passe ciblée dans une spécialité. **M** prévoit plusieurs itérations sur une interface et une à deux spécialités. **L** demande plusieurs tranches intégrées et deux à trois spécialités. **XL** désigne un programme en plusieurs étapes avec au moins trois compétences à coordonner. Les spécialités peuvent être assumées successivement. Aucune vélocité mesurée ne justifie un calendrier. La priorité favorise les dépendances levées tôt et les résultats réfutables sur données réelles.

| Chantier | Priorité | F | G/D | C/R | Charge | Parallélisation | Validation réelle possible et impact |
|---|---:|---:|---:|---:|---|---|---|
| Cycle de vie ciblé du Fort, du monde à la reprise | **5** | 5 | 6/6 | 4/4 | M–L | Formats et tests séparables | Fort stock avec le créateur du PM. Éprouve toute la chaîne en une famille. |
| Validation et stabilisation First Playable | 4 | 5 | 3/4 | 2/2 | S puis selon défauts | Essai indépendant | Release au premier plan. Rend les régressions observables immédiatement. Première action du chantier. |
| Parité des données de niveau et population | 4 | 5 | 5/6 | 4/5 | L | Inventaire des écarts autonome | Deux niveaux, racines et changeurs réels. Étendre après preuve sur un objet. |
| Factory et cycle de vie toutes familles | 4 | 5 | 6/7 | 5/5 | XL | Par famille après contrat | Créateurs stock et callbacks. Une généralisation immédiate multiplierait les chemins incohérents. |
| Inventaire et armes | 4 | 5 | 5/4 | 4/4 | L | LTX et interface séparables | PM, Fort et 9×18. L’économie et le combat ont besoin de quantités fiables. |
| Sauvegardes et chargements complets | 4 | 5 | 4/6 | 5/5 | XL | Corpus et comparateur autonomes | Paires SCOP/SCOC isolées. La reconstruction dépend des types et des liens. Tester la première paire dès maintenant. |
| Lua et scripts stock | 4 | 5 | 5/6 | 4/4 | L | Par scénario | Bootstrap, `se_item`, première mise à jour acteur. Corriger chaque contrat requis au moment de son usage. |
| ALife et groupes en ligne / hors ligne | 3 | 5 | 5/5 | 5/5 | XL | Analyse des groupes autonome | Observer une escouade, ses membres et son retour. Nécessite registres et planificateur actifs. |
| Physique et déplacement | 3 | 4 | 3/4 | 4/4 | M–L | Parcours CFORM indépendant | Sol, porte, escalier, objet derrière un mur. Corriger immédiatement tout obstacle bloquant le trajet témoin. |
| IA stalkers et mutants | 3 | 5 | 4/4 | 5/4 | XL | Navigation sur graphe isolable | `level.ai`, patrouilles et restrictions. Un agent réellement créé doit produire ses décisions. |
| Charger et Options | 2 | 3 | 2/2 | 2/2 | S–M | Oui, UI | XML et callbacks réels. Charger dépend d’une reprise fiable pour être validé complètement. |
| Quêtes, dialogues et commerce | 2 | 5 | 4/3 | 5/4 | XL | Analyse des scripts isolable | Mission et vente avec PNJ stock après propriété, argent et relations fiables. |
| Météo, émissions et simulation | 2 | 4 | 3/3 | 4/3 | L | Météo isolable | Cycle stock puis abris, effets et survie des PNJ. Les émissions dépendent de la population. |
| Animations et audio étendus | 2 | 4 | 3/3 | 4/3 | L | Oui, ressources | Comparer mains, tirs, marche et sons. Fixer les événements de jeu avant la couverture exhaustive. |

## 7. Classement des priorités

- **Immédiate** — une arme de `all.spawn` vivante, transférable et persistante. Commencer par constater le fonctionnement visible du parcours existant. Si la fenêtre ou Start bloque, corriger ce défaut dans la tranche.
- **Suivantes, dans l’ordre** — D’abord l’équipement de départ et les munitions issus des choix stock, avec les callbacks de création. Ensuite la population de plusieurs familles et le changement de niveau sans perte d’identité. Enfin la reprise des familles prises en charge depuis le menu original.
- **Intermédiaires** — planification, groupes, navigation, IA et combat avec adversaire. Introduire les bindings, interactions physiques, animations et sons indispensables à chaque scénario.
- **Finales pour la parité** — généralisation des activités, événements, modes, ressources, options et mods, puis campagnes longues de compatibilité. Ces travaux peuvent commencer par des cas isolés dès que leurs dépendances passent les tests.

## 8. Feuille de route par étapes

| Étape | Travail à engager | Preuve de sortie qui autorise la suite |
|---|---|---|
| 0 · Cas témoin | Valider le trajet visible actuel, puis faire fonctionner le Fort selon les §10–11. | Une seule arme identifiable avant prise, après prise et après redémarrage. |
| 1 · Départ choisi | Réutiliser la création par section. Porter les munitions nécessaires à `alife_create_item`, appliquer les choix et rapprocher `on_game_load` puis `actor_on_first_update` du parcours original. Éviter la double attribution lors du retrait du raccourci Rust. | Deux choix stock différents, dont un sans PM, donnent lieu, équipement, argent et munitions attendus. Tracer une seule demande de voyage et son résultat. |
| 2 · Population et voyage | Étendre sélection et enregistrement à un consommable, un conteneur et une zone. Distinguer définitions globales, données locales et objets déjà enregistrés. Fiabiliser le retour arrière. | Aller-retour Cordon → Garbage → Cordon avec un objet transporté. Même acteur, aucun doublon de spawn, mêmes propriétaires. Échec de chargement, annulation et panne GPU injectée conservent la source ou signalent explicitement l’échec de reprise. |
| 3 · Reprise durable | Réserver les ID chargés avant création, reconstruire registres puis liens puis callbacks. Définir la résolution SCOP/SCOC, traiter paire absente ou incohérente. Raccorder Charger. | Reprise après arrêt du processus, puis création sans collision. Comparer les références et les états avec des sauvegardes témoins isolées. |
| 4 · Première population autonome | Raccorder planification et bascule, un membre puis un groupe, smart terrain, recherche de chemin, relations, rencontre et combat. | Une escouade change de zone hors champ, revient avec ses membres et sa mission, réagit à une perte et survit au rechargement. |
| 5 · Boucles d’Anomaly | Dialogues, récompenses, transactions, réputation, factions, blessures, mutants, anomalies, artefacts et émission. | Une mission et un échange modifient durablement argent, objets et relations. Un événement affecte joueur et population. |
| 6 · Parité étendue | Étendre à toutes les cartes, familles, modes, scripts, menus, animations, effets, son et profils de mods documentés. | Comparaisons répétables avec Anomaly 1.5.2, sauvegardes croisées testées sur copies, écarts documentés par scénario. |

## 9. Travail parallélisable

Audit réalisé par un seul agent. Les lots suivants décrivent une organisation possible.

| Type | Lot et responsabilité | Limite de propriété |
|---|---|---|
| Analyses indépendantes | Observer le parcours Release, relever les valeurs du Fort dans le jeu de référence, comparer les paquets et inventorier les callbacks Lua. | Lecture et traces séparées. Aucun fichier moteur partagé. |
| Développement A | Décodage, conservation et réencodage de l’arme, tests binaires. | `xray-formats/src/spawns.rs`, `scop.rs` et leurs tests uniquement si un écart est reproduit. |
| Développement B | Créateurs, erreurs, notifications et durée de vie Lua. | `xray-script/src/lib.rs`, `native/lua_compat.cpp` et tests script. |
| Développement C | Projection d’inventaire, contrôle du slot et compteurs de tir. | `ui_inventory.rs`, `hud_weapon.rs` et tests ciblés. Aucune mutation directe du registre depuis l’UI. |
| Intégration centrale | Identité, attribution, rattachement, lecture et restauration de session, branchement rendu et test de bout en bout. | Un seul responsable de `actor.rs`, `alife_manager.rs`, `game_loop.rs`, `level_transition.rs` et des deux tests stock du parcours. |

**Interface à convenir avant séparation.** Origine facultative (GUID et spawn ID), ID serveur, section, CLSID résolu, parent, sommets, état en ligne, état d’arme et résultat explicite des opérations. Le serveur arbitre les mutations. Les projections UI, Lua et rendu reflètent le résultat accepté. Les lots A à C peuvent utiliser les mêmes cas de test décrits séparément. Le responsable central vérifie l’ordre des callbacks, les échecs et le scénario stock complet.

## 10. Prochain grand objectif recommandé

### Du Fort posé dans le Cordon au Fort retrouvé après reprise

**Pourquoi lui en premier.** `configs/items/weapons/w_fort.ltx` et `w_pm.ltx` déclarent tous deux `class = WP_PM`. `class_registrator.script:84` fournit déjà `CWeaponPM` et `se_item.se_weapon_magazined`. Le Fort exige 12 places, le PM 8. Deux instances distinctes partageant un créateur permettent de détecter un remplacement par section, une duplication ou une capacité inventée. L’objet situé loin du départ permet également de vérifier que la visibilité dépend du monde actif.

La validation graphique seule laisserait le joueur sans cible d’interaction démontrée. Un grand chantier de sauvegarde figerait des représentations encore divergentes. Les escouades introduiraient plusieurs propriétaires et une planification avant d’avoir établi le cycle d’un seul objet. Le Fort permet de résoudre ces dépendances avec une preuve observable.

### Périmètre exact

1. **Établir la référence.** En Release, fenêtre focalisée, parcourir le menu réel jusqu’au village. Relever séparément entrées, dessins et image. Dans Anomaly 1.5.2 de référence, vérifier la présence, l’état initial et les conditions d’apparition du Fort. Si un script le supprime ou le déplace, expliquer cet écart avant de définir l’attendu. Aucun placement artificiel dans le parcours normal.
2. **Sélectionner et construire.** Réutiliser l’archive conservée, son GUID, ses racines et le graphe. Pour la famille prise en charge, appliquer les règles de `can_spawn`, les valeurs du constructeur (`xrServerEntities/xrServer_Object_Base.cpp:105–110`) et la déduplication par origine. Résoudre le CLSID par LTX, lire Spawn et Update, état, condition, type et quantité de munitions. Réserver un ID vivant libre. Conserver 0 pour l’acteur. Le numéro 15761 sert d’oracle de test, jamais de constante de création.
3. **Enregistrer et exposer.** Définir un propriétaire serveur unique. Créer le serveur Lua, synchroniser ses champs et exécuter les notifications requises par `se_item.script`, dont `server_entity_on_register` et `server_entity_on_unregister`. Associer le client au moment approprié. En cas d’échec, annuler les mutations et libérer les références et l’ID. Respecter l’enregistrement différé de partie neuve.
4. **Rendre et transférer.** Réutiliser `render_bridge.rs:1136–1186` et le ciblage existant. Vérifier niveau, présence, portée et absence d’obstacle avant prise. Faire accepter le changement de parent par ALife, mettre à jour enfants, index, Lua et inventaire une fois, retirer l’instance des dessins du monde. Une cible périmée ne donne rien.
5. **Équiper et changer l’état.** Valider le passage PM ↔ Fort lorsque le PM est présent. Distinguer capacité et contenu. Lire la capacité de la section, conserver les cartouches de chaque instance. Un tir accepté décrémente l’arme concernée. Une réserve absente ne permet aucune recharge. Si l’arme stock est vide, tester le tir avec des munitions compatibles obtenues explicitement dans le test. Ne pas lui donner un chargeur plein par défaut.
6. **Sauvegarder et reconstruire.** Émettre un état d’arme typé avec parent et origine, puis rétablir les réservations, l’acteur et ses enfants, les références Lua, l’équipement et les compteurs. Vérifier la priorité des états SCOP/SCOC puis détruire la session proprement. Limiter cette garantie à l’acteur et aux armes considérées.

Hors périmètre immédiat — toutes les classes restantes, la simulation distante, la balistique exhaustive, toutes les politiques de réapparition et la rétrocompatibilité universelle des sauvegardes. Une erreur sur le parcours témoin reste bloquante.

## 11. Tests et critères de réussite

Tous les contrôles suivants sont requis pour fermer le chantier. Les noms des tests futurs sont indicatifs.

| Contrôle à ajouter | Résultat attendu |
|---|---|
| Sélection, identités et rejouabilité | L’archive installée retrouve `esc_wpn_fort`, son sommet et sa section. Deux passages de sélection créent au plus une instance admissible. L’ID vivant diffère de la sentinelle, l’origine reste stable. Un autre niveau ne la rend pas visible. |
| Construction interrompue | Injecter doublon d’ID ou de scénario, échec de créateur, de callback et de création client. Aucun résidu dans les index, enfants, tables Lua ou réservations. Nouvelle tentative possible. |
| Prise et propriété | Un objet proche et visible est ciblé. Trop loin, masqué, déjà pris ou disparu, il est refusé. Deux demandes successives laissent un seul enfant de 0, un seul `source_id`, aucune copie au sol. |
| PM et Fort ensemble | Même créateur, deux ID et deux états. Capacités respectives 8 et 12. Charger une fixture avec plus de huit cartouches dans le Fort pour déceler un plafond erroné. Tir, changement de slot et resynchronisation ne recréent aucune cartouche. |
| Sauvegarde et reprise à froid | Écrire dans un dossier de test isolé avant puis après prise. Recharger chaque état dans un nouveau runtime. Vérifier emplacement monde ou parent, état, munitions, sommets, origine, slot et identité Lua. Une nouvelle allocation ne réutilise aucun ID occupé. La fermeture ne laisse aucune instance retenue par le moteur. |
| Régression du démarrage | Conserver les sondes acteur/PM et les tests synthétiques de transition. Ajouter une entrée de `level.spawn` acteur sentinelle lors d’un voyage avec acteur 0 déjà présent. L’acteur local unique, ses enfants et la source après annulation restent cohérents. |
| Parcours UI sans appel direct | Piloter les événements clavier/souris jusqu’à `btn_start`, sans modifier `dlg.access`, fixer les champs internes ni invoquer `OnStartGame`. Vérifier les choix lus, la fermeture des dialogues, la session et la prise de contrôle. |
| Preuve graphique stock | Dans une même Release focalisée, observer menu, Nouvelle partie, Cordon, souris, déplacement, obstacle, inventaire, Fort au sol puis retiré et HUD après équipement. Conserver images avant/après, compteurs de dessins et trace des ID. Confirmer l’état après redémarrage. |

La **future** passe interactive peut être lancée depuis la racine du projet.

```powershell
& ".\crates\target\release\xray-engine.exe" -fsltx "D:\Anomaly\fsgame.ltx" --original-menu
```

Distinguer le trajet naturel depuis `rookie_village` d’une sonde technique positionnée près du Fort. Cette dernière accélère le diagnostic du rendu et du ciblage. Elle ne valide pas les déplacements depuis le départ. Prévoir un profil de sauvegarde isolé, car la surcouche du menu et le répertoire de sauvegarde sont configurés séparément dans `main.rs:365–402`.

**Règle de clôture.** Une seule chaîne de preuves doit relier le spawn, l’objet serveur, la référence Lua, l’objet visible, l’enfant d’inventaire et l’état rechargé. Un test de présence par nom de section ou un compteur positif de dessins reste insuffisant.

## 12. Périmètre des vérifications et incertitudes

### Résultats reproduits pendant l’audit

Exécutables de test debug déjà présents dans `crates/target/debug/build`, sans recompilation. Racine réelle `XRAY_ANOMALY_ROOT=D:\Anomaly`. Sondes ignorées par défaut sélectionnées explicitement. Les tests qui écrivent utilisent leurs montages temporaires ou leurs propres fixtures. Aucun manifeste régénéré.

| Binaire précompilé du 18 décembre | Résultat observé |
|---|---|
| `anomaly_bootstrap_probe-f26da0f98c82cd41` | 1 succès. `se_actor` et `se_item` chargés, 20 enregistrements script, 54 diagnostics, 48 commandes rejetées, une erreur de namespace. Le test attend l’erreur de groupe. |
| `engine_lifecycle-b87b13e8dc9b38cc` | 3 tests ciblés réussis. `stock_original_menu_new_game_starts_cordon_session` annonce `Level loaded without GPU synchronization`. `stock_original_menu_submits_draws_through_engine_renderer` réussit avec `XRAY_REQUIRE_PHASE_D_GPU=1`. `stock_original_menu_reports_unfinished_secondary_screens` reproduit les deux erreurs XML. |
| `world_alife_integration-3cc7b7d6b19aa121` | Les deux sondes stock ignorées passent. Archive, GUID, acteur, PM, destination et nettoyage. La deuxième fournit directement des `NewGameParams`, sans passer par le menu. |
| `live_level_diagnostics-c9e4445e228d69e6` | `test_verify_world_loader_resolves_terrain_textures` relève 16 385 maillages, 22 060 liens résolus, 314 DDS distincts décodés sans erreur, un paquet acteur local. Diagnostic de ressources, pas de capture. |
| `render_physics_pipeline-1d03a1a13047db34` et `hud_weapon_combat_integration-56a6bbc65958c930` | 2 et 1 succès. Dessins 3D, capsule, équipement, dégâts et effets sur données fabriquées. |
| `ui_inventory_pda_integration-a58e4b10a37a0f04` et `level_transition_coop_integration-847b644f871e54a8` | 6 et 3 succès sur fixtures avec les contrôles GPU C et D exigés. Comprend échec de chargement et annulation réseau, aucune panne réelle d’upload injectée. |

### Frontières de confiance

- Le binaire Release présent a pour SHA-256 `8B96ABC208E0C17CB07ACBDB3AB979040287D26E07A47E5929715BCB89AB983D`. Les lancements Release proviennent du [rapport du 18 décembre, §5](RAPPORT_FIRST_PLAYABLE_20261218.md). Aucun lancement interactif ni examen de pixels pendant cet audit.
- Certains exécutables de test précèdent les dernières écritures de `game_loop.rs` et `alife_manager.rs` à 19 h 03. Les deux binaires des parcours stock datent de 19 h 03 min 39 s et 19 h 04 min 39 s. Les dates ne prouvent pas à elles seules la correspondance binaire-source. Pas de nouvelle suite complète ni d’historique Git disponible à la racine.
- L’installation fournit les données de référence. Le dépôt C++ voisin documente les mécanismes attendus, sans garantie d’identité exacte avec le binaire distribué. Les conditions de présence effective du Fort, la persistance du PM neuf et le conflit potentiel d’acteur au retour de niveau n’ont pas été reproduits en jeu.
- La mesure de maturité porte sur les parcours inspectés. Elle n’autorise aucun pourcentage global de portage.

**Décision finale — engager le cycle de vie du Fort du Cordon, de sa définition stock jusqu’à la reprise après ramassage.** La première action est la passe Release focalisée. Le critère de sortie est la conservation observable d’une même arme à travers toute la session.
