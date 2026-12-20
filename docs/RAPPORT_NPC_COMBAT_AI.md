# NPC combat and ALife

## Resident navigation

At a fixed guard post, the stalker faces the look point chosen by Anomaly’s Lua movement manager. The vision cone reads the same yaw. An active combat action or target suspends local job movement. The job stays assigned while the member is alive and the group stays at the terrain. The route is rebuilt from the current AI cell once the member is idle. The [Cordon scenario](RAPPORT_ALIFE_LUA_TASKS.md) checks two guard assignments and movement to a guard cell. It does not exercise a firefight at that post.

À un poste de garde fixe, le stalker se tourne vers le point de regard choisi par le gestionnaire de déplacement Lua d’Anomaly. Le cône de vision utilise cette orientation. Une action de combat ou une cible suspend le déplacement vers le poste. Le poste reste attribué tant que le membre est vivant et que le groupe reste sur le terrain. Le chemin est recalculé au retour au calme. Le scénario vérifie deux affectations et le déplacement vers un poste, sans échange de tirs sur place.

## Stalker movement cycles

The renderer samples `norm_walk_fwd_1` or `norm_idle_1`, the matching `norm_torso` cycle and `head_idle_0` from the model’s stalker animation library. It composes local bone transforms before skinning. The torso uses the equipped weapon’s `animation_slot`, falling back to the first owned firearm when no active weapon has been selected. A strapped weapon uses slot zero. Combat suspends these free-movement poses. Attached weapon rendering, gestures and stalker combat cycles remain open.

Le moteur compose les mouvements des jambes, du torse et de la tête avant de déformer le maillage. Il choisit le cycle du torse selon l’arme équipée ou, à défaut, la première arme à feu possédée. Une arme rangée utilise le cycle sans arme. Le combat interrompt ces poses. L’affichage de l’arme attachée, les gestes et les cycles de combat des stalkers restent à intégrer.

## Cordon squad lifecycle

The [ALife task integration](RAPPORT_ALIFE_LUA_TASKS.md) connects registered stalkers to the Lua squad and its Smart Terrain. Losing the last member cancels the route and releases the board reservation. Online stalkers and mutants use directed level links and avoid default spatial restrictions. A moving NPC with external velocity retains control of its movement. The stock monster registration callback gives the squad control of task selection. Each engaged member pauses its own route until the combat controller releases it.

Le moteur enregistre les membres dans ALife et dans le groupe Lua. La disparition du dernier membre libère la place et annule le trajet. Les membres en ligne suivent le graphe local en évitant les cellules interdites. Le script serveur des mutants confie au groupe le choix des tâches. Le membre engagé conserve sa destination et reprend son trajet après le combat.


## Encounters on the installed Cordon

The host reads the faction and species matrices from `creatures/game_relations.ltx`. Stalkers with a known community use rank, reputation and saved goodwill. Lua changes to directional community relations trigger a new decision. Perception combines static visibility, reports from squad members, sounds and hit memory. The controller searches the level graph for cover and uses owned ammunition and the shared projectile system. It reads `WeaponEffectiveness.efd` from the local installation.

The standing melee controller reads the attack section of each creature and matches numbered attacks to skeletal motion clips. The clip duration and configured phase determine when a hit can occur. The contact must still be in the configured arc and reach, with an unobstructed ray. The controller adjusts the approach distance after two matching outcomes, following `CMeleeChecker`.

| C++ species directory under `src/xrGame/ai/monsters` | Running clips | Injury handling |
| --- | --- | --- |
| boar, cat | `stand_run_fwd_*` | Damaged run for both, damaged idle for the cat |
| dog, flesh | `stand_run_*` | Damaged run |
| tushkano | `stand_run_*` | Normal run clip at the injured speed |

## Verification

Run the following from the repository root with `XRAY_ANOMALY_ROOT` pointing to an installed copy. The DX12 test uses a hidden window.

```powershell
$env:XRAY_NPC_DX12 = '1'
cargo test --manifest-path crates/Cargo.toml -p xray-engine --lib -- npc_combat:: stock_dog_encounter --include-ignored --test-threads=1
```

- A Lua-created dog pack received a destination, then encountered the actor at controlled positions on the Cordon graph. The dog that hit the actor first pursued it and entered melee. The observed impact occurred at 1.417 simulated seconds with power 0.35. After the test removed the target by setting its health to zero, the leader resumed movement with the same Smart Terrain.
- Five installed profiles produced idle and running poses. The test compared skinned vertices at the beginning and impact of every loaded standing attack.
- A separate controlled encounter exercised a bandit with a PM, reloading, projectile damage, contact sharing, cover, removal and Lua hostility changes. A boar pursued the actor, changed gait after injury and delivered a hit. DX12 submitted its running and attack poses to the G-buffer.

The test does not establish full campaign combat parity. The host uses the collision box to estimate mutant sight height. Tactical memory is transient. Cordon stalkers now receive loaded weapons from the installed Lua handler at creation. Species-specific jumps, charge attacks, damage protection, dynamic crowd collisions and interactive visual review remain open.

## Résumé français

Les essais utilisent des positions contrôlées dans le Cordon installé. La meute créée par Lua poursuit le joueur et le mord avant de reprendre son trajet à la disparition de la cible. Les cinq profils produisent des poses animées. Le test DX12 vérifie la soumission des poses du sanglier dans une fenêtre masquée. La hauteur de perception des mutants est estimée depuis la boîte de collision. Les stalkers du Cordon reçoivent des armes chargées à leur création via Lua. Les attaques spéciales et les protections restent à intégrer.

## Cartographie avant portage

| Domaine | Référence C++ | Point de raccordement Rust |
| --- | --- | --- |
| Perception et mémoire | `visual_memory_manager`, `sound_memory_manager`, `hit_memory_manager`, `CAI_Stalker::feel_vision*` | Entités ALife vivantes et collisions `level.cform`. Accumulation visuelle et mémoire de combat à raccorder. |
| Relations et décision | `CEnemyManager`, `RELATION_REGISTRY`, `MONSTER_COMMUNITY`, planificateurs stalker et mutants | État CSE partiellement décodé, matrices LTX accessibles par VFS. Le registre Lua des communautés est indépendant de l'état ALife. |
| Navigation et couverture | `CLevelGraph`, `CCoverManager`, `cover_evaluators`, restrictions | `LevelGraph` décode les liens et couverts directionnels. A* et restrictions par défaut existent. La locomotion tactique reste à raccorder. |
| Armes | `CObjectHandler`, `CWeaponMagazined`, `CBulletManager` | `npc_weapons.rs` gère sélection, cadence et inventaire. `fire_npc_weapon` passe déjà par la balistique commune. |
| Escouades | `CAgentManager`, `CAgentEnemyManager`, `CSE_ALifeOnlineOfflineGroup` | Le scénario du Cordon raccorde les groupes Lua aux tâches et aux réservations ALife. |

## Tranche intégrée

`EngineRuntime` pilote les stalkers déjà enregistrés dans ALife sur le niveau actif, côté hôte. Le VFS fournit les matrices `communities_relations` et `monster_relations`. La communauté du stalker vient de son état CSE, celle du joueur des statistiques ALife et l'espèce du mutant de sa section LTX.

- **Attitude.** Les cinq termes de `RELATION_REGISTRY::GetAttitude` entrent dans le calcul d'hostilité. Le rang et la réputation utilisent les seuils exclusifs de `CHARACTER_RANK::ValueToIndex` et `CHARACTER_REPUTATION::ValueToIndex`. Le goodwill individuel et celui d'une faction envers un personnage sont lus depuis le registre canonique de sauvegarde. Le retrait d'un personnage efface ses relations individuelles sortantes et entrantes. La VM Lua et la décision Rust partagent le registre de relations. `relation_registry.set_community_relation` modifie une relation directionnelle et déclenche la réévaluation au prochain passage. Les modifications de la matrice inter-factions restent dans la VM.
- **Perception visuelle.** Le cône, la portée, le seuil, l'accumulation et la décroissance utilisent `vision_free_section` et `vision_danger_section`. Le calcul suit la formule de `visual_memory_manager.script` et emploie les coefficients de vitesse. `level.cform` et `gamemtl` fournissent les obstacles et leur transparence statique. La luminance, les volumes squelettiques et l'appel dynamique Lua restent à raccorder.
- **Mémoire auditive et impacts.** Les détonations portatives de l'acteur et du stalker ainsi que les pas et atterrissages de l'acteur exploitent la portée IA des échantillons joués. L'atténuation est linéaire et le rayon statique pénalise les obstacles. Les impacts attribués à un tireur peuvent signaler une attaque. Un contact perdu conserve sa dernière position et son horodatage. Les rapports d'un coéquipier restent des observations indirectes.
- **Décision et armes.** La sélection reprend la priorité à la visibilité et le terme de distance de `CEnemyManager::evaluate`. L'état d'arme serveur fournit la portée, les cartouches et l'enrayage. Le choix de l'arme et le rechargement partagent la recherche de munitions compatibles dans les boîtes possédées. Le classement des armes utilisables charge `ai/common/WeaponEffectiveness.efd` depuis le VFS. Il reprend les trois entrées du C++, avec le type LTX de chaque arme, le type d'arme observé chez l'ennemi et les seuils de distance à 3 et 20 m. À efficacité égale, le coût LTX départage les armes. Le type d'arme de l'ennemi est conservé pendant la recherche du dernier contact et le contrôleur utilise l'arme sélectionnée pour un stalker adverse. Le classement par portée, disponibilité et coût sert de repli quand la table EFD ou le type LTX de l'arme manque. Le tir vérifie l'obstruction et la première entité touchée, puis passe par les routines communes de cadence, d'usure, d'effets et de balistique. Le rechargement transfère les cartouches des boîtes possédées et republie les vues client. La durée emploie le modèle d'arme existant. Le callback Lua `npc_on_choose_weapon`, les marqueurs d'animation des PNJ, les rafales planifiées, les lanceurs et la mêlée des stalkers restent ouverts. Dans `scripts/_g.script` d'Anomaly 1.5.2, `update_best_weapon` émet le callback et laisse le C++ choisir si aucun objet valide n'est renvoyé.
- **Recherche, couvert, repli et détour.** Les ordres exploitent les liens de `level.ai`, le parcours de voisinage, A* et les restrictions par défaut. Le choix du couvert reprend les composantes géométriques de `CCoverEvaluatorBest` et `CCoverEvaluatorFarFromEnemy`. Après avoir rejoint la dernière position sous un ordre de recherche, le stalker peut tenter un détour à partir du secteur de couvert le plus exposé au dernier sommet connu, d'après `CCoverEvaluatorAngle`. Le détour emploie le seuil de chargeur par défaut de `CAI_Stalker::ready_to_detour` et le quota de `CAgentMemberManager::can_detour`. La capsule applique les collisions statiques. Le mouvement met à jour les sommets et les positions des objets possédés. Si le niveau ne fournit pas de `level.gct`, le moteur utilise la table du niveau intégrée à `game.graph`. Les restrictions dynamiques individuelles, le détail des chemins C++, les smart covers, les mouvements inter-niveaux et les collisions dynamiques entre agents restent ouverts.
- **Combat des mutants.** Les sections des cinq espèces prises en charge utilisent leurs paramètres de perception, de locomotion et de mêlée. La poursuite suit le graphe du niveau. Le passage entre poursuite et mêlée reprend `MinAttackDist`, `MaxAttackDist` et l'ajustement à deux tentatives de `CMeleeChecker`. Les variantes `stand_attack_*` définies à la fois dans l'OGF ou l'OMF et le bloc `attack_params` fournissent la durée, la phase du coup, la puissance, les limites angulaires et la portée. Le test des obstacles emploie la collision statique. La boucle hôte transmet les dégâts au même gestionnaire de santé que les projectiles. Le cycle de mêlée et le rendu échantillonnent le même clip sur la même horloge. La pose est calculée sur le squelette OGF puis utilisée par le G-buffer et les passes d'ombres. Les clips de mêlée se succèdent dans un ordre cyclique. Le contrôleur boucle le premier clip numéroté disponible pour chaque allure d'après les familles définies par `CAI_Boar::Load` pour ces trois états, à savoir `stand_idle_*`, `stand_run_fwd_*` et `stand_run_dmg_*`. Il choisit l'allure en fonction du déplacement et du seuil de blessure `DamagedThreshold`.
- **Escouades et cycle de vie.** Le registre Rust peut inscrire un stalker ou un mutant vivant dans un groupe déjà construit sur le niveau actif. La VM exporte `cse_alife_online_offline_group` avec les bases `cse_alife_dynamic_object` et `cse_alife_schedulable`. Le factory stock enregistre `ON_OFF_S` et peut construire `sim_squad_scripted`. L'entrée hôte `EngineRuntime::spawn_scripted_squad` vérifie les sommets du niveau, crée l'objet Lua, lui attribue l'identifiant serveur du groupe CSE et appelle les hooks stock. L'inscription dans le tableau de simulation Lua utilise le vrai `sim_board`. Les changements du registre ALife sont republiés à Lua. Le retrait exécute `on_unregister` et libère l'identifiant. Un échec du hook d'apparition retire l'objet des deux registres. La liaison permet de projeter les membres d'un état CSE dans la VM. Elle expose le nombre de membres, le commandant par ordre croissant d'identifiant et l'itération sur les références serveur déjà présentes. `alife():object(id)` renvoie l'objet conservé dans le registre Lua. Le premier membre fournit la position et les sommets du groupe. La dissolution restaure les membres dans les registres indépendants. Les membres partagent leurs contacts directs au passage suivant. Le choix du couvert applique la pénalité de `CCoverEvaluatorBest` à moins de 1,5 m d'un coéquipier. Une cible morte, retirée ou hors niveau cesse d'alimenter les ordres. Le changement de niveau libère l'état de combat local. Un décès par projectile ou explosion retire le membre des listes CSE. Les sauvegardes conservent la santé et les sommets des créatures via l'état CSE. La mémoire tactique reste transitoire.

Les fichiers C++ consultés correspondent aux sources du projet de référence après normalisation des fins de ligne. `m_stalker.ltx`, `stalkers.ltx`, `game_relations.ltx`, `visual_memory_manager.script` et `xr_combat.script` ont servi à confirmer les paramètres et la séparation entre le combat natif et les branches Lua camper, zombied et monolith.
