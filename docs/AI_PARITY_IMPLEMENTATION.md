# Parité IA avec Anomaly 1.5.2

**Tranche publiée sur ai-development — mémoire visuelle en ligne.** Base Git `5b59c79b`. La parité globale reste ouverte.

Une cible occultée ou sortie du champ perd sa progression de détection. Si elle reste dans le champ et que le rayon passe, mais qu’elle dépasse la portée angulaire, la progression décroît selon `decrease_value`. La dernière position et sa date restent celles de l’observation. Le profil du stalker conserve l’indicateur de visibilité pendant 0 ms au repos et 200 ms en danger. Un contact ainsi maintenu ne suffit plus pour lire l’arme de la cible ni pour produire un nouveau rapport visuel. Un événement sonore plus récent peut encore mettre à jour le contact.

## Matrice de couverture

« Présent » désigne le code antérieur. Les deux colonnes suivantes séparent ce qui a été implémenté et son intégration. Les tests sont automatisés. **Validé en jeu — aucune des neuf catégories** n’a fait l’objet d’une partie interactive pendant cette tranche.

| Catégorie | Présent | Implémenté ici | Intégré dans | Testé ici | Comparé avec le C++ ici | Partiel, absent ou à vérifier |
|---|---|---|---|---|---|---|
| Perception | Vision LTX, matériaux CFORM, coups de feu, pas, impacts | Seuil de proximité corrigé, portée, perte, décroissance, délai | Vision, Track, boucle de perception | Accumulation, interruption, reprise, limite 200/201 ms, six cas Lua | Portée et délai par extraits compilés, perte par lecture | Luminosité, météo souterraine, orientation de la tête et frustum natif incomplets |
| Décisions | Sélection, recherche, repli, couvert | Conservation du contact à sa dernière position pendant le délai | Sélecteur et planificateur existants | Expiration, recherche et annulation à la mort | Règle de visibilité seule | Influence des profils XML et reprise de tâche après combat à vérifier |
| Combat | Arme, chargeur, projectiles, animations | Lecture de l’arme adverse limitée à la vue directe | plan_npc_action | PM, recharge, impact, changement de relation par Lua | Pas de comparaison balistique | Cadence, dispersion et adversaires multiples à comparer |
| Navigation | Graphe, restrictions, routes de groupe | Aucun nouveau déplacement | Parcours existants | Détour, impasse, liens et distances au Cordon | Exports et méthodes de CScriptGameObject repérés | Bindings Lua accessible et set_dest_level_vertex_id non trouvés dans le pont Rust, invalidation en cours de trajet à vérifier |
| Coopération | Rapports, retrait des membres | Pas de nouveau signalement à partir du seul délai | squad_contacts | Vue directe, rapport indirect, retrait | Pas de comparaison collective | Succession du commandant et conflits de postes à vérifier |
| Mutants | Profils sanglier, chien, tushkano, chat et flesh | Correction de vision commune | Contrôleurs utilisant Vision | Poursuite, animation, blessure et impact du sanglier. Profils de mouvement des cinq familles | Paramètres visuels communs seuls | Attaques des quatre autres familles non validées ici. Pseudochiens, loups, contrôleurs, bloodsuckers, snorks, burers, poltergeists, chimères et pseudogéants hors du filtre de ce contrôleur |
| Tâches individuelles | Patrouille, garde et marche locale | Aucun changement | Routes en ligne existantes | Poste esc_smart_terrain_4_9_guard_1_walk, fin de patrouille, séquence de flair | Non | Affectation du poste injectée par le test. Attribution Lua autonome à vérifier |
| Continuité ALife | Identités et calendrier des groupes | Aucun changement hors ligne | Filtrage existant des entités actives | Inscription et retrait du calendrier | Non | Bascule complète pendant un combat non testée |
| Sauvegardes et transitions | Registres SCOP et restauration des groupes | Aucun changement de format | Registre des relations existant | Sérialisation des relations et effet du goodwill restauré | Non | Mémoire tactique volatile, remise à zéro au changement de niveau dans spatial.rs. Pas de reprise complète testée |

## Comparaison et limites de mesure

- Référence dans `src/xrGame/visual_memory_manager.cpp` de la source C++ locale, fonctions `object_visible_distance`, `get_visible_value`, `visible`, `visible_right_now` et `update`. Le chargement du délai vient de `visual_memory_params.cpp`. Le C++ compare la portée effective à `always_visible_distance + EPS_L`. La proximité seule ne donne donc plus une détection instantanée derrière le PNJ.
- Un banc temporaire MSVC et Rust a isolé les expressions de portée et d’expiration avec une portée de base de 150 m, un demi-angle de 80°, les profils libre et danger du stalker et un facteur de portée de 1. Sur les angles entiers de 0 à 79°, écart maximal inférieur à 0,00004 m pour 160 valeurs. Sur les délais entiers de 0 à 201 ms dans les deux profils, 404 décisions identiques. La comparaison exclut le rendu, la collecte native des objets visibles et la boucle C++ complète.
- Le test Rust exécute le texte original de `scripts/visual_memory_manager.script` lu depuis les archives. À 0,01, 5 et 20 m, vitesses respectives 0, 1 et 3, six écarts absolus sous 0,0001 en extérieur à luminosité 1. En production, Rust applique la formule directement. L’appel dynamique du script et ses modificateurs restent à intégrer. La perception est échantillonnée toutes les 0,2 s environ, le délai est évalué aux mises à jour.
- Le graphe et les matériaux sont réels. Les placements du scénario sont contrôlés. Un son de pas de terre a utilisé le son de secours du moteur. La fidélité audio reste à vérifier.

## Reproduction et performances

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
