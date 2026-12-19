# Objets du monde, inventaire et reprise à froid

18 décembre 2026 · Anomaly 1.5.2 · Portage Rust solo

Le jalon porte sur les objets indépendants de `all.spawn`. Le premier cas est le Fort du Cordon. La création du PM de départ reste un chemin distinct. La validation du First Playable par le joueur reste acquise.

## Ce qui a été vérifié

| Niveau de preuve | Résultat |
|---|---|
| Implémenté | Création typée, réservation des ID, adoption par l'acteur, changement d'équipement, dépôt, retrait, sauvegarde et reconstruction. |
| Intégré | Le moteur utilise ces chemins au démarrage, dans la boucle de jeu, dans l'inventaire, pendant les transitions et à la fermeture. |
| Testé | Les tests exercent les fonctions de production, y compris les refus de prise, les entrées clavier et souris, le chargeur au-delà de huit coups et la destruction. |
| Validé avec Anomaly | Les données installées, les scripts, les graphes et la géométrie de collision servent à créer les instances, jouer le scénario, relire les fichiers dans un second processus et changer de niveau. La validation du scénario se fait sans rendu GPU. |

## Instances suivies

| Objet | Section et créateur | Observation sur l'installation |
|---|---|---|
| PM de départ | `wpn_pm` · `WP_PM` | L'acteur le reçoit à la création. Le chargeur initial contient 8 cartouches. Un tir le laisse à 7/8 après relance. |
| `esc_wpn_fort` | `wpn_fort` · `WP_PM` | Au sol, sans parent, chargeur vide de 12 cartouches. Le Fort peut remplacer le PM au holster. Le PM reste dans le sac. |
| `esc_wpn_ak74u` | `wpn_ak74u` · `WP_AK74` | Chargeur vide de 30 cartouches, variante à préfixe de mode grenade, emplacement d'arme principale. |
| `esc_bandage` | `bandage` · `II_FOOD` | Une utilisation, affectation rapide, dépôt et reprise. |
| `esc_medkit` | `medkit` · `II_FOOD` | Deux utilisations. La première laisse une utilisation après relance. La dernière retire l'objet des registres. |

Le sélecteur accepte les armes `wpn_*` des deux classes ci-dessus et les sections `bandage`, `medkit`, `medkit_army` et `antirad` de la classe native `II_FOOD`. Pour les deux dernières, la configuration a été contrôlée, sans parcours complet individuel. Les groupes, les descendants et les objets déjà portés par un autre personnage sont exclus de la création de nouvelles instances indépendantes.

### Le Fort du Cordon

Dans les ressources inspectées, le marqueur d'acteur de `level.spawn` ne fournit pas cette arme. Son origine est le sommet de spawn **15761** de `all.spawn`, au sommet de jeu **362**, à **(343,03403, 18,706055, 242,7347)** dans `l01_escape`. La valeur 65535 indique un ID ou un parent absent. Le registre attribue l'ID de session et conserve le nom d'origine. Le test recherche les objets par nom et compare les ID obtenus par les deux processus.

Le moteur lit l'état de création puis la mise à jour, dans l'ordre de `CSE_ALifeItemWeapon::UPDATE_Read`. L'état du Fort et de l'AK-74U vaut **37/255** après lecture du champ de condition quantifié. La taille du chargeur vient de `ammo_mag_size` pour la section exacte. Le nombre de cartouches, leur type et les accessoires viennent de l'instance. Une arme vide reste vide. La réserve compte les cartouches portées dont la section correspond au type sélectionné.

## Parcours en jeu

1. Viser l'objet à portée et appuyer sur **E**. La sélection privilégie la direction du regard. Le moteur vérifie la distance, la ligne de vue dans le CFORM, le niveau, la présence de l'objet, son propriétaire, le poids et la place dans le sac.
2. La prise conserve l'ID. Le serveur rattache l'objet à l'acteur, retire son inscription comme objet libre du niveau et met à jour le paquet et la vue cliente. Le rendu du monde et le ciblage ignorent les objets portés. L'inventaire reçoit une entrée portant le même `source_id`.
3. Dans l'inventaire, utiliser le clic droit ou le glisser-déposer pour équiper une arme. Le clic droit sur son emplacement la remet dans le sac. Le HUD suit l'arme sélectionnée et affiche le nombre chargé et la capacité. Les raccourcis médicaux conservent les utilisations restantes.
4. Sélectionner l'objet puis appuyer sur **Suppr** dans l'inventaire. Le moteur cherche une surface devant le joueur, vérifie le trajet et les sommets de navigation. Un échec laisse la propriété inchangée. Un dépôt réussi enlève l'entrée, libère le parent et remet la même instance dans le monde.

## Registres, sauvegarde et changement de niveau

- Les instances Rust conservent leur état serveur et une vue cliente pendant leur période en ligne. Quand les scripts sont initialisés, les créateurs d'Anomaly et la paire native `CFoodItem` / `cse_alife_item` fournissent les objets Lua. La liaison conserve le type dérivé à l'initialisation et lit les données LTX internes via `spawn_ini()`. Les callbacks d'enregistrement et de retrait s'exécutent sur ces instances.
- Le PM reçoit un paquet d'arme dès sa construction. L'export de secours conserve aussi le parent. Le fichier `.scop` conserve l'identité, l'origine, la propriété, la position, les sommets, la condition et le contenu de l'objet. Le compagnon `.scoc` conserve les affectations d'inventaire, les raccourcis et l'emplacement actif.
- La reprise réserve les ID sauvegardés et reconstruit les relations avec l'acteur. La réconciliation élimine les doublons et les références obsolètes aux objets pris en charge. Elle ne repeuple pas le monde depuis les modèles de nouvelle partie. Un ID réseau invalide ou dupliqué entraîne un refus de chargement.
- La transition transporte les objets portés et conserve les autres sur leur niveau. La destination est résolue dans les graphes si le déplacement ne donne pas les sommets. Les marqueurs d'acteur déjà représenté et les points de graphe ne créent pas d'objets supplémentaires.
- La consommation complète et la suppression d'une instance libèrent l'ID et les index. La synchronisation retire la vue cliente, les objets Lua et les références d'interface. La fermeture retire les enfants avant l'acteur.

## Références et fichiers

Le comportement de référence est dans `xrServerEntities/xrServer_Objects_ALife_Items.cpp` (état physique et armes), `xrServerEntities/xrServer_Object_Base.cpp` (INI intégré), `xrGame/object_factory_register.cpp`, `xrGame/alife_simulator_base*.cpp` et `xrGame/Inventory.cpp`. Le script installé `story_objects.script` appelle le lecteur INI lors de l'enregistrement.

| Dossier | Fichiers modifiés ou créés |
|---|---|
| `crates/xray-engine/src` | `actor.rs`, `alife_manager.rs`, `alife_manager/items.rs`, `game_loop.rs`, `game_loop/items.rs`, `hud_weapon.rs`, `input.rs`, `level_transition.rs`, `lib.rs`, `ui_inventory.rs`, `ui_inventory/items.rs` |
| `crates/xray-engine/tests` | `world_items.rs`, `world_alife_integration.rs` |
| `crates/xray-script` | `src/ini.rs`, `src/item.rs`, `src/lib.rs`, `native/lua_compat.cpp` |
| `docs` | `PORTING_STATUS.md`, `RAPPORT_OBJETS_MONDE_20261218.md` |

La copie préalable est dans `backups/world_items_20261218_2106`. Les sauvegardes de test sont écrites dans un répertoire temporaire isolé. Les ressources d'origine sont restées inchangées. Aucune initialisation Git.

## Validation reproductible

Les commandes sont lancées depuis `crates`, avec `XRAY_ANOMALY_ROOT` et `XRAY_SETTINGS_STOCK_ROOT` pointant sur l'installation locale d'Anomaly.

```powershell
cargo test --locked -p xray-engine -p xray-script --no-fail-fast -j 2
cargo test --locked -p xray-engine --test world_items -- --ignored --nocapture --test-threads=1
cargo test --locked -p xray-engine --test engine_lifecycle --test world_alife_integration -- --ignored stock_new_game_creates_real_actor_and_pm_and_enters_cordon stock_original_menu_new_game_starts_cordon_session --nocapture --test-threads=1
cargo build --locked -p xray-engine
cargo build --locked -p xray-engine --release
```

- **Suite moteur et scripts** — 121 tests réussis, aucun échec. Les sondes optionnelles pertinentes sont lancées séparément. La régression qui masquait les mains et l'arme dans la scène de prévisualisation DX12 sans inventaire ALife a été corrigée. Le test `render_physics_pipeline` et la suite générale sont repassés.
- **Chargeur** — `reload_above_pm_capacity_spends_only_matching_rounds` fournit des données de test contrôlées à la logique de production. Le Fort passe de 9 à 12, puis à 11 après tir, déséquipement et rééquipement. Trois cartouches compatibles sont déduites. L'autre type reste intact.
- **Ressources installées** — `stock_item_sections` vérifie les classes, les capacités et les références de modèles. Les deux tests de démarrage acteur/PM et menu passent également.
- **Reprise à froid** — `stock_world_items_restart` a lancé un processus de sauvegarde (PID 15396) puis un processus de chargement (PID 24648). Chacun construit son propre `EngineRuntime`, monte le VFS et initialise les scripts. Les ID lus dans les deux sessions étaient PM 1, Fort 187, AK-74U 186, bandage 181 et trousse 183. Ces valeurs sont des observations de cette exécution. Le test compare les résultats, sans imposer ces numéros au moteur.
- **Propriété et durée de vie** — Le test place le joueur près de chaque objet d'origine, hors obstacle. Il envoie des événements de clavier et de souris et utilise aussi les fonctions de production pour équiper, déséquiper et reprendre les objets. La prise à distance et la prise du Fort dans une grille trop étroite échouent sans adoption. Les assertions portent sur l'unicité dans l'inventaire et les enfants de l'acteur, le graphe, les ID réservés, l'état Rust, les paquets et les registres Lua.
- **Monde et inventaire** — Quatre objets étaient portés lors de l'écriture. Le bandage est resté au sol à la position exacte du dépôt puis a été repris après relance. La trousse a disparu après sa deuxième utilisation. La transition du Cordon vers la Décharge a conservé les 194 objets alors présents dans le registre typé, tous niveaux confondus. Le test vérifie l'activation d'un objet de destination, le retrait des vues du niveau précédent et la suppression explicite du bandage.
- **Rendu réel** — La sonde supplémentaire `stock_fort_dx12_inventory_and_hud` a été exécutée séparément sur le Cordon avec DX12 en fenêtre masquée. Après **E**, le nombre de dessins dynamiques est passé de 4 à 2. Un clic droit au centre de l'icône dans la grille a équipé le Fort. Le moteur a compté 268 éléments d'interface dans l'inventaire, puis 6 dessins d'arme et 92 éléments du HUD, avec un état actif à 0/12. La synchronisation GPU a réussi. Ces compteurs et les assertions d'état ne vérifient pas la lisibilité à l'écran par inspection visuelle.
- **Compilations** — Les deux profils ont terminé avec le code de sortie 0. Les exécutables produits sont `crates/target/debug/xray-engine.exe` et `crates/target/release/xray-engine.exe`.

## Limites et prochain chantier

Le scénario de reprise utilise le moteur Rust en deux processus de test, avec la fenêtre masquée et sans GPU. Il n'atteste pas d'une lecture de ces sauvegardes par le binaire C++ d'origine. Le test déplace l'acteur vers les objets et ne valide pas un trajet à pied depuis le village. La trousse `esc_medkit_0000` n'a donné aucune ligne de vue libre parmi les angles essayés. Le cycle de consommation utilise `esc_medkit`. Le dépôt calcule un emplacement sur le décor, sans simulation d'un lancer avec rebonds.

Le périmètre couvre le joueur local. Les transferts concurrents en multijoueur, les conteneurs, les règles de groupes et de réapparition, les autres familles de créateurs et la compatibilité avec toutes les variantes de sauvegardes modifiées restent hors validation. Le contrôle des références Lua porte sur une partie initialisée avec les scripts d'origine.

**Prochain chantier recommandé** — Étendre le même registre aux boîtes de munitions d'origine. Vérifier la quantité restante par boîte, les différents types compatibles, le retrait des boîtes vides et une reprise à froid après rechargement du Fort avec des munitions ramassées dans le monde.
