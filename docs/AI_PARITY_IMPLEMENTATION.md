# Parité IA avec Anomaly 1.5.2

**Mémoire visuelle et navigation Lua sur ai-development.** La navigation prolonge le travail de perception publié dans `74b2d54b`. La parité globale reste ouverte.

Une cible occultée ou sortie du champ perd sa progression de détection. Si elle reste dans le champ et que le rayon passe, mais qu’elle dépasse la portée angulaire, la progression décroît selon `decrease_value`. La dernière position et sa date restent celles de l’observation. Le profil du stalker conserve l’indicateur de visibilité pendant 0 ms au repos et 200 ms en danger. Un contact ainsi maintenu ne suffit plus pour lire l’arme de la cible ni pour produire un nouveau rapport visuel. Un événement sonore plus récent peut encore mettre à jour le contact.

## Matrice de couverture

« Présent » désigne le code antérieur. Les deux colonnes suivantes séparent ce qui a été implémenté et son intégration. Les tests sont automatisés. **Validé en jeu — aucune des neuf catégories** n’a fait l’objet d’une partie interactive pendant cette tranche.

| Catégorie | Présent | Implémenté ici | Intégré dans | Testé ici | Comparé avec le C++ ici | Partiel, absent ou à vérifier |
|---|---|---|---|---|---|---|
| Perception | Vision LTX, matériaux CFORM, coups de feu, pas, impacts | Seuil de proximité corrigé, portée, perte, décroissance, délai | Vision, Track, boucle de perception | Accumulation, interruption, reprise, limite 200/201 ms, six cas Lua | Portée et délai par extraits compilés, perte par lecture | Luminosité, météo souterraine, orientation de la tête et frustum natif incomplets |
| Décisions | Sélection, recherche, repli, couvert | Dernière position conservée et priorité du combat sur les ordres Lua | Sélecteur et routes en ligne | Recherche puis reprise après mort de la cible | Délai de visibilité | Influence complète des profils XML à vérifier |
| Combat | Arme, chargeur, projectiles, animations | Arme adverse connue à vue directe, restrictions individuelles pour les déplacements | plan_npc_action, couvert et détour | PM, recharge, impact, changement de relation par Lua | Restrictions seules | Cadence, dispersion et adversaires multiples à comparer |
| Navigation | Graphe et routes de groupe | Sommets Lua, accessibilité et ordre individuel | Hôte Lua, A* et contrôleur en ligne | Cordon, détour, impasse, ordre invalidé | Échantillonnage de cellule et lecture des exports | Bordure approximative, tous les callbacks autonomes à vérifier |
| Coopération | Rapports et retrait des membres | Rapports limités aux observations directes et sélection du commandant par ID minimal | squad_contacts et squad_task | Inscription inversée, mort, succession et dernier retrait | Lecture de commander_id | Conflits de postes après réaffectation à vérifier |
| Mutants | Profils sanglier, chien, tushkano, chat et flesh | Vision commune et restrictions de poursuite | Contrôleurs utilisant Vision | Poursuite, animation, blessure et impact du sanglier. Attaque du chien et reprise du trajet de meute. Profils de mouvement des cinq familles | Paramètres visuels communs seuls | Attaques du tushkano, du chat et du flesh non validées ici. Pseudochiens, loups, contrôleurs, bloodsuckers, snorks, burers, poltergeists, chimères et pseudogéants hors du filtre de ce contrôleur |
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
