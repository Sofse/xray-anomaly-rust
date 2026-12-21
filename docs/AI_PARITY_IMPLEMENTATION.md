# Parité IA avec Anomaly 1.5.2

**Mémoire visuelle, navigation Lua et combat des mutants sur ai-development.** La navigation prolonge le travail de perception publié dans `74b2d54b`. La parité globale reste ouverte.

Une cible occultée ou sortie du champ perd sa progression de détection. Si elle reste dans le champ et que le rayon passe, mais qu’elle dépasse la portée angulaire, la progression décroît selon `decrease_value`. La dernière position et sa date restent celles de l’observation. Le profil du stalker conserve l’indicateur de visibilité pendant 0 ms au repos et 200 ms en danger. Un contact ainsi maintenu ne suffit plus pour lire l’arme de la cible ni pour produire un nouveau rapport visuel. Un événement sonore plus récent peut encore mettre à jour le contact.

## Matrice de couverture

« Présent » désigne le code antérieur. Les deux colonnes suivantes séparent ce qui a été implémenté et son intégration. Les tests sont automatisés. **Validé en jeu — aucune des neuf catégories** n’a fait l’objet d’une partie interactive pendant cette tranche.

| Catégorie | Présent | Implémenté ici | Intégré dans | Testé ici | Comparé avec le C++ ici | Partiel, absent ou à vérifier |
|---|---|---|---|---|---|---|
| Perception | Vision LTX, matériaux CFORM, coups de feu, pas, impacts | Seuil de proximité corrigé, portée, perte, décroissance, délai | Vision, Track, boucle de perception | Accumulation, interruption, reprise, limite 200/201 ms, six cas Lua | Portée et délai par extraits compilés, perte par lecture | Luminosité, météo souterraine, orientation de la tête et frustum natif incomplets |
| Décisions | Sélection, recherche, repli, couvert | Priorité du combat sur les ordres Lua, seuil de panique XML et LTX | Sélecteur et routes en ligne | Recherche, reprise et réévaluation du repli à 2 s | Délai de visibilité et probabilités EFD | Influence complète des profils XML à vérifier |
| Combat | Arme, chargeur, projectiles, animations | Arme adverse connue à vue directe, restrictions individuelles pour les déplacements | plan_npc_action, couvert et détour | PM, recharge, impact, changement de relation par Lua | Restrictions seules | Cadence, dispersion et adversaires multiples à comparer |
| Navigation | Graphe et routes de groupe | Sommets Lua, accessibilité et ordre individuel | Hôte Lua, A* et contrôleur en ligne | Cordon, détour, impasse, ordre invalidé | Échantillonnage de cellule et lecture des exports | Bordure approximative, tous les callbacks autonomes à vérifier |
| Coopération | Rapports et retrait des membres | Rapports directs, commandant par ID minimal et évaluation du groupe | squad_contacts et squad_task | Inscription inversée, mort, succession et dernier retrait | Lecture de commander_id et calcul collectif compilé | Conflits de postes après réaffectation à vérifier |
| Mutants | Profils sanglier, chien, tushkano, chat et flesh | Mémoire de 20 s, priorité territoriale, danger, frappe, fuite et saut | Perception, mêlée, profil du pseudochien et contrôleur physique | Mêlée, alerte des chiens, fuite du flesh et sauts de trois espèces | Sélection, angles, tirages et vitesse de départ sur extraits compilés | Fuite, visée en vol, attaques en course et autres familles à compléter |
| Tâches individuelles | Patrouille, garde et marche locale | Ordre temporaire sans effacement du poste | Routes existantes | Arrêt de patrouille au Cordon et maintien du poste après succession | Lecture de set_dest_level_vertex_id | Affectation du poste contrôlée dans le test. Retour autonome à chaque type de poste à vérifier |
| Continuité ALife | Identités et calendrier des groupes | Annulation des ordres locaux lors du retrait du client | Bascule de groupe et décès | Groupe autonome du Cordon et retrait du calendrier | Lecture de la gestion des groupes | Bascule en plein combat non validée |
| Sauvegardes et transitions | Registres SCOP et restauration des groupes | Extension optionnelle NAV1 | Export et chargement ALife | Goodwill, reprise avec nouvelle VM, transition Cordon vers Décharge et anciennes références | Pas de lecture croisée native | Mémoire tactique volatile et extension spécifique à Rust |

## Mémoire visuelle — comparaison et limites

- Référence dans `src/xrGame/visual_memory_manager.cpp` de la source C++ locale, fonctions `object_visible_distance`, `get_visible_value`, `visible`, `visible_right_now` et `update`. Le chargement du délai vient de `visual_memory_params.cpp`. Le C++ compare la portée effective à `always_visible_distance + EPS_L`. La proximité seule ne donne donc plus une détection instantanée derrière le PNJ.
- Un banc temporaire MSVC et Rust a isolé les expressions de portée et d’expiration avec une portée de base de 150 m, un demi-angle de 80°, les profils libre et danger du stalker et un facteur de portée de 1. Sur les angles entiers de 0 à 79°, écart maximal inférieur à 0,00004 m pour 160 valeurs. Sur les délais entiers de 0 à 201 ms dans les deux profils, 404 décisions identiques. La comparaison exclut le rendu, la collecte native des objets visibles et la boucle C++ complète.
- Le test Rust exécute le texte original de `scripts/visual_memory_manager.script` lu depuis les archives. À 0,01, 5 et 20 m, vitesses respectives 0, 1 et 3, six écarts absolus sous 0,0001 en extérieur à luminosité 1. En production, Rust applique la formule directement. L’appel dynamique du script et ses modificateurs restent à intégrer. La perception est échantillonnée toutes les 0,2 s environ, le délai est évalué aux mises à jour.
- Le graphe et les matériaux sont réels. Les placements du scénario sont contrôlés. Un son de pas de terre a utilisé le son de secours du moteur. La fidélité audio reste à vérifier.

### Reproduction et performances de la perception dans `74b2d54b`

Depuis `crates/`, définir `XRAY_ANOMALY_ROOT` vers l’installation 1.5.2 puis exécuter la commande suivante.

```powershell
cargo test -p xray-engine --lib -- npc_combat online_routes::tests --include-ignored --nocapture --test-threads=1
```

**13 réussites, 0 échec, 0 ignoré** sur un export isolé des sources suivies et des changements Rust de cette tranche. Le scénario du Cordon utilise aussi `EngineRuntime::step_frame` sans fenêtre de jeu interactive.

Mesure debug Windows pour 90 appels de `step_npc_combat` à 60 Hz simulés, deux factions sans armes, chargement et clonage exclus. La base a reçu la même variation du nombre de contrôleurs dans le banc temporaire.

| PNJ | Temps écoulé avant (ms) | Temps écoulé après (ms) | CPU du fil après (ms) |
|---:|---:|---:|---:|
| 8 | 575,4 | 516,7 | 515,6 |
| 16 | 1 180,4 | 992,5 | 1 000,0 |
| 32 | 2 115,0 | 2 153,6 | 2 156,3 |

La boucle calcule la position des yeux et la direction une fois par observateur. Elle évite les consultations d’une table sonore vide et les rayons hors portée sans progression à perdre. La recherche parcourt encore les candidats par observateur. Le temps CPU provient de GetThreadTimes avec sa granularité propre. Un passage par taille, dont +1,8 % de temps écoulé à 32 PNJ, ne permet pas de conclure sur les régressions. Répéter en Release avant de fixer un budget par image.

## Navigation Lua

Les scripts exécutés avec l’hôte du monde accèdent au graphe actif par `level.vertex_id` et `level.vertex_position`. Les clients stalker et mutant peuvent interroger `accessible` par position ou sommet, ainsi que `accessible_nearest` avec sa position de sortie. Seul un stalker vivant en ligne peut recevoir `set_dest_level_vertex_id`. La vitesse de marche provient de `movement_speeds.free_stand_walk_forward` dans les données du stalker.

### Comportement intégré

- Le test `stock_live_objects` appelle les fonctions originales `valid_vertex`, `accessible` et `send_to_nearest_accessible_vertex` de `utils_obj.script`. Il vérifie une restriction dynamique, plusieurs liens orientés, la distance parcourue, la reprise après sauvegarde puis le changement de niveau.
- L’accessibilité locale ne garantit pas de chemin. Une demande invalide préserve l’ordre précédent. Une impasse interrompt le trajet. Le test `online_routes_detour_around_forbidden_cells` change une restriction pendant le mouvement et vérifie aussi le cas où seul un coin de la cellule est interdit.
- Le combat suspend la marche scriptée. Les tests du Cordon vérifient la reprise après recherche pour un stalker et le retour à l’objectif de meute après l’attaque du chien. Le test `stock_online_routes` enregistre les membres dans l’ordre inverse des identifiants, tue le commandant puis le survivant. Le groupe suit le nouveau commandant avant de passer hors ligne.
- Le bloc facultatif `NAV1` de SCOP conserve par ordre 26 octets pour l’identifiant, le sommet, le GUID de niveau et la vitesse. Le moteur reconstruit le chemin avec les restrictions actuelles. La mort, le retrait du client, le passage hors ligne ou le changement de niveau mettent fin à l’ordre local. La compatibilité de ce bloc avec une lecture et une réécriture C++ reste inconnue.

### Référence native et écarts

Les exports et leurs conditions sont tirés de `level_script.cpp`, `script_game_object_inventory_owner.cpp` et `script_game_object3.cpp`. La sélection du commandant suit `CSE_ALifeOnlineOfflineGroup::commander_id` dans `alife_online_offline_group.cpp`. Ces vérifications reposent sur la lecture du code.

Le banc isolé compare le corps compilé de `CSpaceRestrictionBase::inside` et les fonctions Rust de contrôle de cellule. Pour une cellule de largeur 1, le centre et les quatre coins en retrait de 0,001 sont évalués sur trois plans de pentes −0,5, 0 et 0,5. Une sphère est décalée de −1 à 1 par pas de 0,1 avec 16 rayons de 0,1 à 1,6. **2 016 décisions identiques** pour les deux modes de restriction. Le banc utilise une géométrie analytique commune et ne compare ni les collisions complètes ni les chemins A*.

Le moteur Rust résout les zones en ligne par défaut, les noms CSE et les identifiants dynamiques. Une requête par position teste un point. La recherche de bordure parcourt les colonnes du graphe puis les voisins accessibles. Elle peut rester coûteuse et différer du cache natif de `space_restriction_bridge_inline.h`. Il reste à comparer les formes combinées, les volumes natifs et les accès depuis les schémas Lua qui ne passent pas par l’hôte du monde.

### Vérification de la navigation

Depuis `crates/` avec `XRAY_ANOMALY_ROOT` défini, les filtres suivants regroupent les scénarios exécutés sur un export isolé de l’index Git.

```powershell
cargo test -p xray-formats --lib ai_graph::tests
cargo test -p xray-engine --lib -- online_routes::tests spatial::tests npc_combat stock_live_objects stock_dog_encounter_resumes_lua_order stock_cordon_patrol_stops stock_autonomous_cordon --include-ignored --nocapture --test-threads=1
```

Les campagnes ciblées couvrent 5 tests de graphe et 20 tests moteur distincts. Les 19 premiers scénarios moteur ont été complétés par `stock_autonomous_cordon` après la modification de la succession. Les contrôles ciblés après optimisation reprennent les tests de géométrie, de routes, de combat et d’objets Lua.

La marche en groupe réutilise la liste des zones du niveau pendant une mise à jour. Les restrictions personnelles restent distinctes. Le calcul des quatre hauteurs partage désormais le décodage du plan et la transformation locale évite les itérateurs dans le test de volume.

| PNJ | CPU de la perception et du combat dans `74b2d54b` (ms) | Avec restrictions avant optimisation (ms) | Après optimisation (ms) |
|---:|---:|---:|---:|
| 8 | 515,6 | 609,4 | 593,8 |
| 16 | 1 000,0 | 1 281,3 | 1 218,8 |
| 32 | 2 156,3 | 2 546,9 | 2 421,9 |

Même scénario de 90 mises à jour en debug. Le coût observé à 32 PNJ reste supérieur de 12,3 % à la mesure historique. Un passage par configuration ne permet pas d’isoler la part des restrictions dans cette hausse. Des séries en Release sont nécessaires pour conclure sur le budget CPU.

## Mutants

Le sanglier, le chien, le chat, le tushkano et le flesh partagent le contrôleur existant. Les mouvements, les vitesses, les distances d’attaque, les phases et les dégâts proviennent des profils installés. La validation porte sur la poursuite et la mêlée debout. **Aucune famille n’est considérée comme terminée.**

### Mémoire et choix de cible

- `CBaseMonster` initialise `EnemyMemory` avec 20 000 ms. La fenêtre reste inclusive à son dernier instant. Les stalkers conservent leur propre durée de 10 s.
- La position enregistrée à la réception d’un coup peut signaler un ennemi pendant moins d’une seconde et à moins de `feel_enemy_who_just_hit_max_distance` (20 m par défaut). Pour acquérir un nouveau contact sonore, la distance horizontale doit rester sous `feel_enemy_who_made_sound_max_distance` (49 m par défaut) et le dénivelé sous 10 m. Un son plus récent peut actualiser le contact connu.
- Comme dans `monster_enemy_memory.cpp`, les ennemis dont la dernière position connue est strictement dans le rayon maximal du territoire sont prioritaires. À priorité égale, le score vaut `(1 + relation³) / (1 + distance)`. Les valeurs LTX −1 et −2 correspondent aux indices 2 et 3 de `ALife::ERelationType` selon `CEntityAlive::tfGetRelationType`. La comparaison utilise les observations mémorisées, sans consulter la position courante des cibles cachées.

### Comparaisons isolées C++ et Rust

| Code natif compilé | Entrées identiques | Résultat |
|---|---|---|
| `CMonsterEnemyMemory::find_best_enemy` et formule de danger | Deux ennemis de 1 à 20 m par pas de 1 m, quatre couples de relations hostiles, 13 rayons de 0 à 12 m, même ordre de parcours | 20 800 choix identiques |
| `ai_monster_utils.h` et normalisation de `xrCore/vector.h` | 65 orientations et 65 directions de −3,2 à 3,2 radians, cinq demi-angles de 0,5 à π/2 − 0,001 | 21 125 décisions identiques après correction de l’arrondi à la limite du cône |
| `xrCore/_random.h` | Graine 1 et bornes exclusives 2, 3 et 4 en alternance | 4 096 tirages identiques |

Ces bancs temporaires isolent la sélection, la comparaison d’angles et le générateur. L’ordre des objets à score égal peut différer. Le flux aléatoire des animations reste séparé des tirages de personnages et des scripts. Il est initialisé depuis la graine des personnages et ne reproduit pas la séquence globale d’une partie C++.

### Rencontres au Cordon

La campagne initiale dans `1a335e6a` charge les groupes Lua originaux sur un tronçon dégagé du graphe choisi pour l’essai. Il vérifie la détection et la poursuite du joueur, l’absence de mouvement concurrent de l’escouade et la perte de santé. À chaque frappe, le test relit la ligne LTX de la motion OMF jouée et contrôle la portée, la puissance et le premier pas de simulation atteignant la phase d’impact. Il met ensuite la santé de la cible à zéro pour vérifier la disparition du contact et la reprise du déplacement vers le même Smart Terrain.

Depuis `crates/`, avec `XRAY_ANOMALY_ROOT` défini, lancer les scénarios ciblés.

```powershell
cargo test -p xray-engine --lib -- npc_combat stock_pack_encounters stock_dog_encounter --include-ignored --nocapture --test-threads=1
```

**13 tests réussis, aucun échec** sur l’export de l’index. Quatre autres tests ciblés de sauvegarde au Cordon et de trajets locaux ont vérifié la mise en commun du générateur aléatoire. La compilation de la bibliothèque dans le dépôt de travail passe aussi avec `cargo check -p xray-engine --lib`.

| Profil ayant frappé | Mouvement observé | Temps depuis le début de la rencontre | Portée mesurée | Puissance LTX |
|---|---|---:|---:|---:|
| dog_normal_brown | stand_attack_3 | 1,550 s | 1,652 m | 0,35 |
| cat_normal_c | stand_attack_0 | 1,283 s | 1,119 m | 0,52 |
| tushkano_normal_b | stand_attack_1 | 1,433 s | 0,839 m | 0,10 |
| flesh_02a_normal | stand_attack_0 | 1,200 s | 1,468 m | 0,40 |

Ces mesures décrivent une exécution à 60 Hz. La variante tirée peut changer. Le banc CPU des 90 mises à jour de combat sans armes a relevé 656,3, 1 156,3 et 2 531,3 ms pour 8, 16 et 32 contrôleurs. Ce scénario ne mesure pas le coût d’une meute.

### Écarts connus

La priorité territoriale couvre le sommet du Smart Terrain. Les territoires à plusieurs points de patrouille restent à raccorder. La mémoire sonore n’intègre pas encore toutes les conditions de danger et de visibilité du joueur de `CMonsterEnemyMemory::update`. La direction de frappe utilise un axe horizontal et le moteur conserve son rayon de contrôle des obstacles. Le comportement de recherche à 12 s, les autres sauts, la charge, les attaques composées et les sons spécifiques restent à vérifier ou à porter. Loups, contrôleurs, bloodsuckers, snorks, burers, poltergeists, chimères et pseudogéants restent hors du filtre de ce contrôleur.

## Panique et repli

### Implémentation et intégration

Le lecteur EFD commun charge les six fonctions de `ai/common`. La branche créature combine les types des deux combattants, l’intelligence, le moral et les deux états de santé. La branche arme combine les types des armes, la distance et la précision. Les deux résultats alimentent `VictoryProbability.efd`. Le moteur conserve les tables chargées pendant la session de combat. Il lit l’équipement adverse et la santé uniquement sur observation directe. Un rapport de groupe peut déclencher une recherche.

| Contrôleur | Règle de décision | Effet observé ou testé |
|---|---|---|
| Stalker | Seuil LTX, remplacé par une valeur XML non nulle. Alliés à moins de 300 m, stalkers engagés et observateur. Résultat partagé pendant 2 s | Repli du tireur armé sans tir, maintien à 1,75 s et nouvelle décision à 2 s dans une copie contrôlée de la rencontre |
| Cinq familles de mutants | Seuil LTX, membres vivants en ligne à moins de 30 m, décision à chaque réflexion | Trajet A* soumis aux restrictions. La direction de fuite ordinaire vise un point à 30 m à l’opposé de la menace connue |
| Flesh | La mémoire d’un coup reçu inhibe la fuite pendant au plus 50 s | Deux fleshs face au joueur, recherche après rapport, fuite du chef, blessure contrôlée puis poursuite, impact et reprise du trajet |
| Chien | Défense du territoire médian, alerte partagée de 8 s en cas d’intrusion dans le rayon intérieur, de proximité inférieure à 6 m ou de coup perçu. Au-delà de deux membres vivants, la meute poursuit l’attaque | Test de seuils et d’expiration par meute, rencontre avec trois chiens au Cordon |

La lecture des archives installées a trouvé deux balises XML explicites de seuil à zéro. Le scénario du tireur injecte donc un seuil de 1 dans une copie du catalogue puis retire cette surcharge. Les fichiers installés restent inchangés. Pour le flesh, la blessure de 0,1 est appliquée par le moteur de dégâts du test une fois la distance accrue de plus de 0,3 m. L’impact de la contre-attaque utilise l’animation et la puissance LTX.

### Comparaison différentielle

- Un banc MSVC temporaire compile les fonctions de discrétisation de `ef_base.h` et `ef_primary.h`, l’indexation de `ef_pattern.h` et l’évaluation de `ef_pattern.cpp`. Le banc alimente les six tables installées avec 20 000 couples de types de créatures et d’armes, de distances et de niveaux de santé. Les 20 000 probabilités coïncident bit à bit avec celles du lecteur Rust.
- Le corps de `bfGetActionSuccessProbability` dans `ai/ai_monsters_misc.cpp` donne les mêmes 24 240 décisions que Rust pour 1 à 8 membres vivants, 1 à 6 ennemis, 101 jeux de probabilités contrôlées et cinq seuils. La boucle native peut incrémenter le compteur d’ennemis tout en gardant le même itérateur. Rust reproduit cette particularité.
- La lecture de `stalker_property_evaluators.cpp`, `ai_stalker.cpp`, `monster_enemy_manager.cpp`, des gestionnaires du chien et du flesh et des états de panique guide l’intégration. Ces comparaisons isolées ne couvrent pas une partie complète.

### Limites

La liste ALife et l’engagement constaté à la réflexion précédente approchent le registre de combat C++. Le test emploie les valeurs initiales natives de précision et d’intelligence (25), de moral (66) et la santé normalisée. Les modifications dynamiques de ces attributs et du profil par Lua restent à comparer. Si les tables ne sont pas disponibles, les décisions préexistantes restent actives. La mémoire des coups conserve le dernier agresseur. Les alertes et décisions temporaires restent locales à la session en ligne.

La fuite utilise une projection et, si nécessaire, une recherche locale de sommet suivie d’un trajet restreint. Le choix aléatoire du point de retour des chiens, les phases d’attente et les animations et sons de peur restent incomplets. La campagne utilise un moteur sans fenêtre et des positions initiales contrôlées. Validation interactive en attente.

### Reproduction

Depuis `crates/` avec `XRAY_ANOMALY_ROOT` vers l’installation 1.5.2.

```powershell
cargo test -p xray-engine --lib -- npc_combat stock_character_catalog stock_pack_encounters stock_flesh_retreat stock_dog_encounter --include-ignored --nocapture --test-threads=1
```

Les **18 tests ciblés** ont réussi sur un export isolé des sources préparées. Après regroupement de la collecte des combattants et activation des tables dans le banc CPU, les deux scénarios de combat au Cordon et de contre-attaque du flesh ont été revérifiés. Le chef est passé de 5,60 à 5,98 m du joueur avant la blessure, puis a frappé à 1,15 m avec une puissance de 0,4.

Le banc de 90 mises à jour en debug avec 8, 16 et 32 stalkers sans armes a mesuré respectivement 500,0, 984,4 et 1 953,1 ms de CPU du fil. Les tables étaient préchargées et le test vérifie la présence de décisions EFD. Un passage unique ne suffit pas pour conclure à un gain de performances. Le budget en Release et le coût de fuite des meutes restent à mesurer.

## Attaques sautées

**Implémenté et intégré.** Le chien utilise `jump_ataka_01/02/03`, le chat et le pseudochien `run_jamp_0/1/2`. Le profil requiert les trois animations et les paramètres de saut. Le dernier contact visuel direct fixe la destination. Un rapport de groupe seul ne suffit pas. Le chien laisse le saut au chef, sauf si l’ennemi est en hauteur. Dans ce cas, le moteur soustrait les deux tiers entiers du délai en millisecondes.

Le graphe et les restrictions déterminent si la course d’élan est possible. Comme dans `load_jump_data`, le drapeau `eGlideOnPrepareFailed` autorise le départ direct si cette ligne est impraticable. Le contrôleur de personnage applique la vitesse initiale, la gravité et les collisions CFORM. L’IA continue à observer ses contacts pendant le vol. La réception utilise la distance de trace et la ligne de sortie du profil.

Le contrôle `hit_test` est actif dès l’élan. La frappe peut donc précéder le décollage. Elle utilise le rayon ou le secteur de 30° de chaque côté et ne produit qu’un seul ordre de dégâts pour la séquence. Chez le chat, `run_jamp_1` est présent dans les animations mais absent de `cat_attack_params`. Après son assertion, `AA_GetParams` renvoie en version sans assertions la première entrée valide de la liste triée. Avec les fichiers installés, il s’agit de `jump_attack_2` (0,85).

**Comparé avec le C++.** Un exécutable MSVC temporaire a repris `ThrowMinVelTime` et `TransferenceToThrowVel` de `xrPhysics/MathUtils.h`. Pour 28 700 vecteurs sur une grille de 0,25 m, avec une gravité commune de 9,81 et un facteur de 2, le temps et les trois composantes de vitesse coïncident bit à bit en f32 avec `launch_velocity`. Ce test isole le départ. La sélection, le repli du chat et la réception ont été comparés par lecture du code.

**Testé sur les archives installées.** Les 20 tests ciblés ont réussi dans un export isolé de l’index. Au Cordon, seul le chef des trois chiens a sauté (puissance 0,4). Les deux autres ont mordu au sol. Sur une distance initiale de 7,7 m, un chat a frappé en vol et le second pendant son élan. Le pseudochien a infligé 0,88 puis a atterri après la mort de la cible provoquée par le test. Les scénarios vérifient la reprise de l’ordre Lua. Les positions initiales sont contrôlées sur le graphe réel. Le banc de référence en debug a mesuré 515,6, 984,4 et 1 968,8 ms de CPU pour 90 mises à jour de 8, 16 et 32 stalkers sans armes. Il ne mesure pas les sauts.

Depuis `crates/`, avec `XRAY_ANOMALY_ROOT` vers l’installation 1.5.2.

```powershell
cargo test -p xray-engine --lib -- npc_combat stock_flesh_retreat stock_pack_encounters stock_dog_encounter stock_pseudodog_encounter --include-ignored --nocapture --test-threads=1
```

**Limites et validation en jeu.** Aucune partie interactive pour cette tranche. La position observée aux pieds remplace l’os racine animé. La correction de visée en vol, les collisions dynamiques et les impulsions sur la victime restent incomplètes. Le premier membre en ligne représente le chef et la vitesse verticale positive sert d’indice du saut du joueur. Les transferts de commandement, les variantes psychiques, le pilotage par script, la reprise en vol après chargement et le coût CPU propre à chaque espèce restent à vérifier.
