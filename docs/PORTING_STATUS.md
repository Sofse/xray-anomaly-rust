# Reprise du portage Lua pour Anomaly 1.5.2 solo

## Récupération des trois chantiers parity (21 décembre 2026)

Le dépôt bac à sable (`ac27fc6`, 7 597 fichiers) n’a **pas** été fusionné dans GitHub. L’audit montre que `ai-development` possède déjà des sur-ensembles : `npc_combat`, escouades ALife, `relations.rs`. Seuls la documentation `parity/*`, `set_entity_level_origin` et un test unitaire sur la formule `switch_distance`/`switch_factor` ont été ajoutés sur `parity/recovery-integration`. Rapport : [`parity/integration/INTEGRATION_REPORT.md`](../parity/integration/INTEGRATION_REPORT.md).

## Checkpoint WIP local (21 décembre 2026)

| Domaine | État | Preuve |
| --- | --- | --- |
| Mémoire PNJ (`memory.rs`) | Intégré | `cargo test -p xray-engine` (combat suites) |
| Menu pause / chargement Lua | Intégré | `engine_lifecycle`, `anomaly_bootstrap_probe` |
| Listage sauvegardes VFS | Intégré | `save_files.rs` + sonde bootstrap |
| Bindings touches stock | Intégré | `input.rs` + `escape_pauses_the_level…` |
| Boar animations LTX/OGF | Intégré (chantier B) | `npc_combat/boar.rs` + `plan_boar_action` |
| Bloodsucker camouflage (priority B) | Intégré | `npc_combat/bloodsucker.rs` — perception tracks, pas de bit `weapon_state` |
| Parcours jouable visible | Documenté seulement | [`RELEASE_PLAYABLE_VALIDATION.md`](RELEASE_PLAYABLE_VALIDATION.md) |

Pas de validation Anomaly live revendiquée pour ce checkpoint (`XRAY_ANOMALY_ROOT` optionnel sur les tests stock).

## Attaques sautées des mutants en ligne

[Le suivi des sauts](AI_PARITY_IMPLEMENTATION.md#attaques-sautées) couvre le chien, le chat et le pseudochien. L’IA vérifie le contact visuel, la portée, la hauteur, le cap et le délai avant de prendre la main sur le déplacement. Une fois le mutant en vol, la disparition de la cible laisse la gravité agir jusqu’au sol. Les capacités psychiques et les sauts de rotation restent à porter.

## Panique et repli en ligne

Les six tables EFD alimentent la décision de repli des stalkers et des cinq familles de mutants déjà raccordées. Le test du Cordon distingue le signalement indirect, la fuite du flesh et sa contre-attaque après une blessure. [Résultats et limites](AI_PARITY_IMPLEMENTATION.md#panique-et-repli).

## Mémoire des mutants en ligne

La sélection de cible utilise la dernière position connue, la relation entre espèces et le rayon du territoire autour du Smart Terrain. Les tests confrontent les impacts aux événements des animations originales. [Couverture et écarts par famille](AI_PARITY_IMPLEMENTATION.md#mutants).

## Navigation Lua et sauvegarde des destinations

Les requêtes de `utils_obj.script` consultent le graphe actif. Un ordre individuel suspend le déplacement ordinaire du stalker sans effacer sa tâche. Le bloc optionnel `NAV1` conserve le sommet, le GUID de niveau et la vitesse avec l’identifiant du PNJ. [Validation et limites](AI_PARITY_IMPLEMENTATION.md#navigation-lua).

## Mémoire visuelle des PNJ

La perception en ligne applique le délai du profil LTX et distingue le contact récent de la vue directe pour le partage en groupe et l’identification de l’arme adverse. [Mesures, tests et limites](AI_PARITY_IMPLEMENTATION.md).

## Live client objects · 20 December 2026

Original Lua can resolve online clients by network ID and read a vector copy and stored level vertex. Installed-data tests exercised `alife_create`, moving mutants, offline stalkers, item destruction, save restoration and the Cordon to Garbage transition. The paired actor probe agreed after movement on position and vertex. Initial coordinates and raw Lua identity differ. See the [implementation report](LIVE_OBJECT_API_IMPLEMENTATION.md) for coverage and remaining work. No interactive Rust validation.

## Vector bindings · 20 December 2026

The stock Lua functions for 3D distance, angle and turn direction now call Rust through the existing luabind bridge. ALife planning uses the same native distances. The isolated test tree passed 31 script unit tests and the installed Lua test. Ten paired xrCore and LuaJIT cases matched within explicit tolerances. Cordon planning, pack stays and autonomous squads passed with installed data. The autonomous test now creates a real unavailable-target case and checks the ten-second deadline after reload. No interactive validation for this change.

La [carte des API Lua](LUA_API_DEPENDENCIES.md) relie les scripts installés aux exports natifs possibles. Les [bindings générés](CPP_RUST_GENERATORS.md) exposent les calculs vectoriels Rust à LuaJIT. Le [test différentiel](CPP_RUST_DIFFERENTIAL_TESTS.md) compare dix cas avec l’en-tête xrCore original.

## Smart Terrain jobs

When a Cordon squad arrives, Anomaly’s Lua scripts assign individual jobs to its stalkers. Online guards follow the level navigation graph to their posts. Saves retain the job and patrol waypoint. At a fixed guard post, the stalker faces the look point chosen by Anomaly’s Lua movement manager. Online stalkers now use installed skeletal animation cycles for forward walking and relaxed standing at fixed guard posts. When a stalker carries a weapon in hand, its world model follows the animated hand bones while walking or standing guard. At fixed posts, Lua can also tell the guard to sling a compatible weapon or leave it out of view. Stationary guards now change their gaze on the schedule defined by the patrol points. Saving preserves the remaining wait. At `esc_smart_terrain_5_7` in the Cordon, a squad member can now walk to an assigned camp seat and use its seated animation while another stands guard. Camp residents play the installed entry motion before the idle loop. Saves preserve progress through both phases. When Lua reassigns a seated stalker, the stalker stands up before walking to the new destination. A save made mid-motion preserves the pose and the new order. On multi-point Cordon patrols, stalkers can stop, face a Lua-selected target and resume their route when the wait ends. Reloading preserves the waypoint and remaining wait.

Cordon squads now keep their arrival time across saves even when Lua accepts a nearby graph vertex. Squads waiting for a free destination also retain their next retry time. At Cordon home sites, online mutant packs spread out and walk between individual destinations chosen within the Lua home radii. Saving preserves each member’s destination and rest timer. Dogs can slow down to sniff on short walks around their home. Reloading preserves the current gait and the number of short walks left in the sequence. Injured mutants use the walking speed and animation configured for their species.

Armed stalkers use their weapon’s animation slot to aim, fire and reload. Recoil starts when a shot consumes a round.

À l’arrivée d’une escouade au Cordon, les scripts Lua d’Anomaly attribuent des postes individuels aux stalkers. En ligne, les gardes rejoignent leur poste sur le graphe du niveau. La sauvegarde conserve le poste et le point de patrouille. À un poste de garde fixe, le stalker se tourne vers le point de regard choisi par le gestionnaire de déplacement Lua d’Anomaly. Les stalkers en ligne utilisent désormais les animations squelettiques installées pour marcher et monter la garde à un poste fixe. Quand un stalker tient son arme en main, le modèle de l’arme suit les os animés pendant la marche et la garde. À un poste fixe, Lua peut aussi demander au garde de porter une arme compatible en bandoulière ou de garder les mains libres sans afficher d’arme. Les gardes à poste fixe changent de direction selon les délais des points de patrouille. La sauvegarde conserve le temps restant. Au Cordon, sur `esc_smart_terrain_5_7`, un membre de l’escouade peut rejoindre sa place au camp et s’asseoir pendant qu’un autre monte la garde. Au camp, le PNJ joue le mouvement prévu pour s’asseoir avant de passer à la pose de repos. La sauvegarde conserve la progression des deux phases. Quand Lua réaffecte un stalker assis, il se relève avant de rejoindre sa nouvelle destination. Une sauvegarde en cours de mouvement conserve sa pose et son nouvel ordre. Sur les patrouilles à plusieurs points du Cordon, les stalkers peuvent s’arrêter, regarder une cible choisie par Lua puis reprendre leur trajet. Le rechargement conserve le point de passage et la durée restante.

Au Cordon, les escouades conservent leur heure d’arrivée après rechargement, même si Lua a accepté un sommet voisin. Les groupes qui attendent une destination libre gardent aussi la date de leur prochaine tentative. Au Cordon, les mutants en ligne se dispersent autour de leur repaire et marchent entre des points individuels choisis dans les rayons définis par Lua. La sauvegarde conserve la destination et le temps de repos de chaque membre. Les chiens peuvent ralentir pour renifler sur les trajets courts autour du repaire. Le rechargement conserve l’allure et le nombre de trajets restants dans la séquence. Les mutants blessés utilisent la vitesse et l’animation de marche prévues pour leur espèce.

Les stalkers armés utilisent les animations de visée, de tir et de rechargement de leur arme. Le recul commence quand le tir consomme une cartouche.

## Online combat

Online squads keep their Smart Terrain reservation during combat. The [Cordon encounter](RAPPORT_NPC_COMBAT_AI.md) exercises pursuit, a timed bite and return to the Lua route. Stalkers use weapons and ammunition they already own. XML identities are active. New Cordon stalkers receive their initial equipment from `xrs_rnd_npc_loadout.script`.

Les escouades en ligne conservent leur réservation pendant le combat. Le [test du Cordon](RAPPORT_NPC_COMBAT_AI.md) vérifie la poursuite, la morsure et la reprise du trajet Lua. Les stalkers utilisent les armes et les munitions déjà en leur possession. Les identités XML sont actives. Les nouveaux stalkers du Cordon reçoivent leur équipement initial via `xrs_rnd_npc_loadout.script`.

## Cordon squad planning

The [installed-data test](RAPPORT_ALIFE_LUA_TASKS.md) covers the original squad factory, Lua task selection, competing reservations, offline travel and restart. Earlier notes about a missing `cse_alife_online_offline_group` describe previous builds. The host now populates the Cordon with common stalker and bandit squads and mutant packs through Anomaly’s Lua scripts. Online members walk the links in `level.ai`. Saves retain the terrain cooldowns and each group’s origin. Local jobs and simulation across levels remain open.

Au Cordon, l’hôte utilise les scripts Lua d’Anomaly pour créer des groupes de stalkers, de bandits et de mutants. En ligne, les membres suivent les liens de `level.ai`. La sauvegarde conserve les délais de réapparition et l’origine de chaque groupe. La sélection des tâches Lua fonctionne sur les 21 Smart Terrains du Cordon. Le test redémarre le moteur pendant le déplacement et vérifie la réservation après reprise. Les anciennes mentions de l’échec d’import de `sim_squad_scripted` décrivent les versions précédentes.

[Feuille de route des priorités stratégiques du portage](ROADMAP_PRIORITES_STRATEGIQUES.md) — 18 décembre 2026.

## Validation Release du parcours solo

La Release a affiché le menu original sous DX12 et atteint le Cordon via les clics **New game** et **Start**. F5 a écrit la paire SCOP/SCOC dans un profil isolé. Le menu a fermé le processus avec un code 0. Last save a ensuite repris une copie de la sauvegarde du test dans un second processus DX12, avec le Fort équipé à 0/12 et le bandage au sol. Le dialogue Chargement s'ouvre dans le test stock et la sélection déclenche la commande de reprise. Le cadre XML d'Options est soumis sous DX12 masqué. L'ouverture complète d'Options s'arrête sur `InitKeyBinding`. [Validation Release](RELEASE_PLAYABLE_VALIDATION.md)

Les diagnostics historiques sur la classe manquante ont précédé le travail local sur les escouades. La sonde actuelle charge `sim_squad_scripted` avec zéro erreur de namespace. Le test moteur vérifie une création explicite depuis Lua avec inscription dans ALife et dans `sim_board`, ainsi que les mutations de membres. Le peuplement autonome et la reconstruction des groupes Lua depuis une sauvegarde restent ouverts.

## Armes solo et munitions — 19 décembre 2026

[Rapport détaillé et limites](RAPPORT_SYSTEME_ARMES_COMPLET.md) · Inventaire par section LTX

- **Couverture partielle** — 749 lignes d'inventaire, dont 532 armes à tir, huit armes de mêlée, deux jumelles, quatre grenades à main, deux boulons, deux utilitaires, deux affûts, 142 boîtes, 35 accessoires et 14 produits d'entretien. La campagne contrôle 4 245 couples arme–munition, 213 charges secondaires, 395 montages natifs et 281 montages d'optiques par changement de section.
- **Campagne finale des armes** — 532 sections originales examinées et testées : 532 réussites, zéro arme en échec. La matrice a vérifié création/registre, mode initial C++ et parcours des modes (1 035 contrôles), tir, munitions compatibles et incompatibles, accessoires et refus d'un silencieux incompatible par section. Résultats retrouvés dans `crates/target/armes-matrix7.log`.
- **Persistance de toutes les armes** — Un test de reprise en deux processus sauvegarde 532 armes avec un round chargé et une condition modifiée par `set_condition(0.625)`, puis vérifie leurs champs serveur/client, leurs registres et leur possession après redémarrage. `stock_world_items_restart` garde en complément la reprise F5 et le changement de niveau sur 478 objets.
- **Comparaison C++ et portée de validation** — Le mode de départ correspond à `CWeaponMagazined::Load` (`ModesCount - 1`). Les essais utilisent les archives et scripts Anomaly montés par VFS. Les compilations debug et release sont passées. Aucune validation complète en jeu ni certification par arme n'est revendiquée.
- **Vérifications ciblées** — Usure du Fort selon les trois économies, récupération des boulons selon Lua, impact différé dans le Cordon, animation de l'AK74, inventaire et HUD du Fort sous DX12, visée 1P29, double alimentation, poids, reprise à froid des deux affûts, de la dynamo, de l'UPD, d'un kit entamé et d'une grenade en vol. Le test F5 a conservé 478 objets lors du passage au Dépotoir.
- **Observation interactive** — Le PM et son compteur ont été observés pendant le déplacement dans le Cordon. La session visible a produit 8 189 images. Les clics du menu initial et l'ensemble des comportements en jeu restent à vérifier.
- **Encore ouvert** — Classes spéciales, parité des explosions et des impacts, interactions avec le technicien, effets, décisions des PNJ et validation interactive par modèle. Aucune arme n'est certifiée complète.
- **Vérification en session** — Correction du résolveur audio pour les noms de couches entre guillemets et les définitions vides. Les huit tests de combat et le test de régression audio passent. Le rapport recense les écarts de transfert au rechargement et de sélection des animations HUD.
- **Rechargement en cours de motion** — Le contrôleur HUD peut valider le transfert sur le marqueur OMF du rechargement à chargeur. Les tests unitaires couvrent le changement d’arme avant et après le transfert ainsi que la fin de lecture sans double transfert. La validation en session d’un clip installé avec marqueur reste ouverte.
- **Contrôles complémentaires** — Le test F5 passe après stabilisation de la capsule dans le harnais. Les deux processus et la transition conservent 478 objets. Le MP5 transfère à la fin de ses clips installés de recharge tactique et à vide. Le transfert au marqueur est testé avec une définition OMF de test.
- **Animations et audio stock** — Les clips de dernière cartouche et de visée à vide avancent dans le lecteur HUD sur l’APS. Six cas de tir et de manipulation produisent du PCM à partir des sons installés et libèrent leurs voix. La validation visible et l’écoute par le périphérique restent ouvertes.
- **Transitions de visée** — Le HUD accepte les clips d’entrée et de sortie chargés, y compris les variantes avec lanceur et à vide. Le Groza installé revient à sa pose stable en l’absence de clips de transition. Treize tests de combat passent.

## Objets du Cordon et reprise à froid — 18 décembre 2026

[Rapport du cycle de vie des objets](RAPPORT_OBJETS_MONDE_20261218.md)

- **Implémenté** — Le PM initial possède son paquet source. Les objets indépendants pris en charge reçoivent un ID serveur distinct du sommet de spawn. L'adoption, le dépôt et la destruction maintiennent les relations avec l'acteur et les registres.
- **Intégré** — Viser puis presser **E** pour prendre un objet. Pour le déposer, le sélectionner dans l'inventaire puis presser **Suppr**. L'équipement et le HUD utilisent la section de l'instance. Le couple `.scop` / `.scoc` restaure la propriété, les chargeurs, les utilisations et les emplacements.
- **Testé** — Les suites moteur et scripts ont passé 121 tests hors tests optionnels. Les compilations debug et release ont réussi. Les tests de démarrage acteur/PM et menu ont aussi été exécutés avec les ressources installées.
- **Validé avec Anomaly** — Une nouvelle partie au Cordon, suivie d'un rechargement dans un second processus, conserve le Fort équipé à 0/12, le PM à 7/8, l'AK-74U à 0/30, la trousse entamée et le bandage déposé. Le test récupère le bandage puis vérifie la transition vers la Décharge. Les objets libres du Cordon restent sur leur niveau.

Un test DX12 distinct dans le Cordon a vérifié le retrait du Fort du rendu du monde, son équipement par clic droit dans la grille et les dessins de l'inventaire et du HUD. La fenêtre était masquée. La prochaine étape proposée concerne les boîtes de munitions d'origine et leur gestion par le même registre.

## Jalon acteur réel, Factory d'armes & parcours Nouvelle partie — 18 décembre 2026

Le bilan détaillé de cette reprise est dans [RAPPORT_FIRST_PLAYABLE_20261218.md](RAPPORT_FIRST_PLAYABLE_20261218.md).

**Avancées réalisées (sauvegarde : `backups/first_playable_actor_20261218_1840`) :**
- **Hiérarchie native & Factory (`crates/xray-script/native/lua_compat.cpp`, `src/lib.rs`, `src/console.rs`)** : ajout de `CActor`, `CActorCondition`, `CGameObject`, des 18 classes clientes d'armes (`CWeaponPM` jusqu'à `CWeaponAutomaticShotgun`), de la hiérarchie serveur `cse_alife_*` (avec `CseDynamicWrapper<Base>`), de `CUIListBox`/`CUIListBoxItem`/`CUIProgressBar`, de `device():pause(bool)`, de `alife():object(id)`/`valid_id(id)` et des commandes console `start server(...) client(...)` / `disconnect`. `class_registrator.script` enregistre désormais **20 classes script valides** (dont `script_actor` / `S_ACTOR `, `wpn_pm_s` / `WP_PM`, `wpn_auto_shotgun_s` / `WP_ASHTG`). `se_actor` et `se_item` se chargent sans erreur. Seule **1 erreur de namespace** subsiste (`sim_squad_scripted.script:33`, base `cse_alife_online_offline_group` manquante).
- **Acteur & arme serveur/client réels (`crates/xray-engine/src/actor.rs`)** : création explicite distincte entre données sérialisées (`ScopAlifeEntity` / `SpawnVertex` / `AlifeActorUpdate`), objet serveur (`ServerActor` / `ServerWeaponItem`), objet client (`ClientActor`, avec séparation pieds/hauteur des yeux) et projection registre vivant (`LiveAlifeEntity`). Cycle de vie complet (`before_register`, `register`, `online`, `unregister`, `destroyed`), gestion des enfants et nettoyage propre.
- **Session ALife & parcours Nouvelle partie (`crates/xray-engine/src/alife_manager.rs`, `src/game_loop.rs`, `crates/xray-script/src/ui.lua`)** : chargement de `[alife]` depuis `configs/alife.ltx`, instanciation de l'acteur stock dans `fake_start` (`gvid=5303`, `lvid=315`), création et synchronisation Lua/Rust de `wpn_pm` (`parent_id=0`, propagation des sommets/positions aux enfants via `move_actor_graph_vertex` et `reposition_server_items_for_parent`), nettoyage de la session précédente avant remplacement (`destroy_session_entities`), lecture de `configs/plugins/new_game_start_locations.ltx` (aucune coordonnée Cordon codée en dur), fermeture de `new_game_dlg` sur `main_menu off`, synchronisation `ClientActor -> ServerActor` et HUD (`health`/`stamina`/`bleeding`/`radiation`/munitions). UI `UINewGame` débloquée (`InitTexture`, `InitProgressBar`, `CUIListBox`, `relation_registry` sur `creatures\game_relations.ltx`, `AddCallback` nil silencieux, `GetCursorPosition`/`IsCursorOverWindow`, correction `ini_file:w_string` acceptant le commentaire optionnel de `gsub`).
- **Rollback de transition (`crates/xray-engine/src/level_transition.rs`)** : restauration cohérente du monde source, de l'ALife, de la transformée de l'acteur, de l'occlusion et des changeurs en cas d'annulation réseau (`LevelChangePhase::Abort`) ou d'échec d'upload GPU (`rb.sync_world`).

**Classification honnête par niveau de validation :**
- **Implémenté** : Factory `S_ACTOR`/`WP_PM` (20 classes), `ServerActor`/`ClientActor`/`ServerWeaponItem`, session ALife, `new_game_start_locations.ltx`, rollback `Abort`/GPU, `UINewGame` Lua.
- **Intégré** : `EngineRuntime` relie le menu original -> `UINewGame:OnStartGame()` -> commande `start server(all/single/alife/new) client(localhost)` -> `main_menu off` -> chargement `l01_escape` -> caméra première personne -> physique/collisions -> inventaire (`wpn_pm`) -> HUD.
- **Testé** : `xray-script` (`30/30` unitaires, `anomaly_bootstrap_probe`, `anomaly_probe`, `ini_autosave_integration` `1/1`), `xray-engine` (`46/46` unitaires, `main` `4/4`, `audio_engine_integration` `1/1`, `hud_weapon_combat_integration` `1/1`, `level_transition_coop_integration` `3/3`, `render_physics_pipeline` `2/2`, `ui_inventory_pda_integration` `6/6`, `visual_diagnostics` `2/2`, `world_alife_integration` `4/4` + `2/2` stock ignorés par défaut, `engine_lifecycle` `17/17` + `stock_original_menu_new_game_starts_cordon_session`). Builds debug (`12 597 248` octets) et release (`6 504 960` octets) : code de sortie `0`.
- **Validé avec Anomaly** : oui en headless/tests stock (`all.spawn`, `fake_start` -> `l01_escape` `gvid=454`/`lvid=34075`, `wpn_pm` équipé/déséquipé dans `EquipmentSlot::Pistol`, déplacement `W` synchronisé serveur/client, smoke release `--original-menu --headless`, `-level l01_escape --headless`, et chargement/sync GPU DX12 de `l01_escape` avec code `0`).
- **Validé en jeu (fenêtre graphique focalisée interactive)** : **NON**. Les lancements release DX12 non interactifs (`--original-menu --max-frames 15`, `-level l01_escape --max-frames 15`) se terminent avec `EXIT=0` mais sans soumission de frames (`FrameRenderStats` à zéro) car la fenêtre lancée en arrière-plan n'avait pas le focus (`self.window.is_foreground() == false`). Le jalon **First Playable** n'est donc pas encore déclaré franchi tant qu'un essai interactif en fenêtre visible focalisée (menu -> Nouvelle partie -> Start -> déplacement/inventaire dans le Cordon) n'a pas été observé.

**Blocages/limites restants :**
- Validation graphique interactive en fenêtre visible focalisée (`xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx --original-menu`).
- Écrans secondaires du menu original : Chargement (`ui_load_dialog.script:146`, méthode `InitWindow` manquante) et Options (`ui_options.script:2495`, méthode `InitFrameLine` manquante).
- `sim_squad_scripted.script:33` (`cse_alife_online_offline_group` non exportée) et 54 classes natives restantes hors chemin critique Nouvelle partie.
- Parité complète de population `level.spawn` vs `all.spawn` et injection de panne réelle sur upload GPU DX12.

## Grand sprint session ALife — 18 décembre 2026

**Conservation d'ALife pendant un changement de niveau.** Le chargement de destination reprend désormais le gestionnaire ALife existant au lieu de reconstruire un gestionnaire vide. L'identité de l'acteur, les index de scénario, le GUID de spawn et les autres données du gestionnaire survivent au changement. La position de destination est traitée comme celle des pieds ; la caméra utilise la hauteur des yeux du contrôleur. Les sommets de graphe fournis par un changeur sont transmis à l'acteur. Pour les transitions directes sans sommets fournis, les sentinelles invalides remplacent les zéros auparavant inventés.

Le test de transition hôte/client a été étendu avec un acteur synthétique, un ID de scénario et un GUID, et vérifie leur conservation, la position des pieds, la caméra et les sommets de destination. Il a réussi avec code 0 après ces changements. Les tests unitaires `xray-engine --lib` réussissent aussi ; la suite groupée moteur/scripts avait réussi avant la dernière propagation des sommets. Les builds debug et release ont terminé avec code 0, exécutables vérifiés à 11 503 104 et 5 754 880 octets. La transition conserve encore le chargement historique de `level.spawn` et ne reproduit pas tout le cycle sauvegarde / rechargement C++. Aucun acteur stock ni parcours de menu n'est validé. Sauvegarde : `backups/transition_alife_20261218_174635`.

**Échec de chargement de destination.** Le monde source et le gestionnaire ALife sont maintenant conservés pendant le chargement initial de destination. Si celui-ci échoue ou si le VFS manque, ils sont rétablis avec les changeurs et l'occlusion sonore. Les ressources GPU source restent en place jusqu'au chargement réussi ; la politique de nettoyage des modèles reste appliquée avant la synchronisation de la destination. Les deux niveaux sont conservés simultanément pendant une partie de la transition, ce qui augmente le pic de mémoire. Le test synthétique vérifie le monde, l'acteur, son ID de scénario, la caméra et une mutation du gestionnaire effectuée juste avant le déchargement. La suite groupée moteur/scripts a terminé avec code 0. Après une correction supplémentaire qui prend en compte les mises à jour de quêtes, temps, météo et pairs juste avant le transfert du gestionnaire, les deux tests de transition ont été relancés et ont terminé avec code 0. La restauration après un message d'annulation réseau ou un échec d'upload GPU n'est pas couverte par ce changement. Sauvegarde : `backups/transition_recovery_20261218_175227`.

Les builds finaux debug et release de cette reprise ont terminé avec code 0 ; les exécutables `crates/target/debug/xray-engine.exe` et `crates/target/release/xray-engine.exe` existent et mesurent respectivement 11 482 112 et 5 737 984 octets. Aucun acteur stock ni démarrage depuis le menu n'a été validé visuellement.

**Attribution et registre serveur.** `register_constructed_server_entity` accepte un objet déjà construit, affecte `0` au premier acteur local ou alloue un identifiant serveur, puis enregistre l'objet dans `AlifeManager.entities` et son index de scénario. Un échec de registre conserve l'état du générateur. `remove_constructed_server_entity` libère l'identifiant après retrait, à condition que l'appelant ait terminé les callbacks externes et retiré les enfants. `to_scop_entity` répercute l'ID courant dans le paquet conservé. Le test d'intégration utilise l'archive stock pour le contexte et des objets synthétiques pour vérifier attribution, collisions de scénario, enfants, suppression et cohérence de l'ID sauvegardé. Il ne valide pas une construction CSE.

Ce chemin n'est pas encore appelé par une Factory réelle. Les callbacks CSE, l'attachement / détachement d'inventaire, les registres de graphe et de planification, ainsi que l'intégration de `level.spawn` restent à réaliser. Il refuse un second acteur local car le registre actuel ne peut pas représenter correctement deux acteurs locaux. Le retrait exige que l'appelant utilise le chemin serveur approprié ; l'ancien `remove_entity` ne libère pas les réservations du générateur. Sauvegarde : `backups/server_registration_20261218_173710`.

La suite `cargo test -p xray-engine -p xray-script --no-fail-fast -j 1` a terminé avec code 0 avant la correction finale de l'ID sauvegardé. La sonde stock, incluant cette correction et les fixtures d'enregistrement, a ensuite terminé avec code 0. Les builds debug et release finaux ont terminé avec code 0, exécutables vérifiés à 11 478 016 et 5 733 376 octets. Aucune validation visuelle ou partie créée depuis le menu n'a été effectuée dans cette reprise.

**Vérification du graphe de spawn.** `AlifeManager::load_spawn_archive` contrôle désormais le GUID du graphe embarqué contre celui de l'en-tête de l'archive, avant toute mutation du gestionnaire. La sonde avec l'archive installée réussit ; une copie temporaire modifiée avec un GUID différent est refusée et laisse intact le contexte existant. Référence : `CALifeSpawnRegistry::load` dans `src/xrGame/alife_spawn_registry.cpp`. La branche C++ `-ignore_save_incompatibility` et l'application complète des overlays de spawn ne sont pas portées par cette vérification. Sauvegarde : `backups/spawn_guid_check_20261218_173221`.

**Position initiale stock.** L'acteur sérialisé de l'installation est associé au sommet de jeu 5303, niveau `fake_start`, et au sommet local 315. Il ne faut donc pas utiliser sa position brute comme position de départ dans le Cordon. Dans `ui_mm_faction_select.script`, les lignes 195–203 lisent `new_game_map` et les coordonnées / sommets de `plugins\\new_game_start_locations.ltx`, puis la ligne 416 demande `ChangeLevel` avec ces données. Ce chemin dépend des choix du menu et du cycle de vie du vrai acteur ; il reste à porter et valider. Le choix de `l01_escape` par défaut dans le lanceur Rust n'est pas cette transition originale.

**Générateur serveur, reprise suivante.** `server_ids::ServerIds` implémente la liste libre par blocs de `CID_Generator` avec réservation explicite, allocation depuis le bloc libre le plus ancien et libération horodatée. Le contexte de partie neuve initialise ce générateur et réserve `0` comme `CALifeUpdateManager::new_game`. La sonde stock vérifie cette réservation, puis l'attribution de `1`. Les tests couvrent les doublons, l'ordre de réutilisation et l'épuisement. La suite moteur et scripts a terminé avec code 0, de même que les builds debug et release. Les exécutables ont été vérifiés à 11 476 480 et 5 733 376 octets. Sauvegarde : `backups/server_id_generator_20261218_172655`.

Le générateur ne suit pas encore les identifiants hydratés depuis `level.spawn` et n'est pas raccordé aux créateurs ou destructeurs CSE. Les méthodes d'enregistrement et de retrait ajoutées ensuite sont décrites ci-dessus. Aucun acteur stock n'a été créé et l'objectif jouable reste ouvert.

Actualisation : le contexte de partie neuve conserve désormais les définitions sérialisées de `all.spawn` et les racines calculées pendant la durée de vie du gestionnaire. Leur présence ne crée aucune entité. La sonde stock mise à jour réussit avec code 0, y compris le maintien du contexte après un chargement échoué et son retrait après un nouveau chargement réussi. Les builds debug et release ont été relancés après cette modification et ont terminé avec code 0. Exécutables vérifiés : 11 467 264 et 5 730 816 octets respectivement. Sauvegardes : `backups/session_spawn_retention_20261218_172201` et `backups/spawn_selection_20261218_172352`.

Le générateur d'identifiants C++ (`src/xrGame/id_generator.h`) maintient des blocs de 256 identifiants libres, choisit le bloc disponible au temps de libération le plus ancien et permet la réservation d'un identifiant précis. `CALifeUpdateManager::new_game` réserve `0` avant la création des spawns. L'allocateur Rust existant, initialisé à 50 000, ne reproduit pas ces règles et n'est pas une preuve de parité serveur. Les définitions archivées ne constituent pas encore des objets CSE construits. La sélection des spawns attend les indicateurs provenant de ces constructeurs et les identifiants des objets vivants associés.

Le bilan détaillé est dans [RAPPORT_SESSION_ANOMALY_20261218.md](RAPPORT_SESSION_ANOMALY_20261218.md). Le démarrage Rust sans sauvegarde charge maintenant le contexte du vrai `all.spawn` via le VFS et conserve son graphe avant le chargement du niveau. L’intégration stock `stock_all_spawn_archive_loads_from_vfs` passe. Les builds debug et release du binaire `xray-engine` passent avec code 0 et leurs exécutables ont été vérifiés.

**Cette tranche ne crée pas encore une session Anomaly jouable et ne crée pas un acteur vivant.** Le menu original n’atteint pas encore la fin du parcours Nouvelle partie. Le C++ confirme l’ID acteur `0` quand `CALifeSimulatorBase::create` instancie un acteur avant qu’un acteur n’existe dans le graphe ; le paquet `actor` de l’archive a lui-même l’ID sentinelle `65535`. Rust ne dispose pas encore du créateur serveur/client de `CActor` / `CSE_ALifeCreatureActor`, de l’adoption, des callbacks et des registres liés. Aucun ID n’a été inventé et l’entrée sérialisée n’est pas déclarée vivante.

La Factory n’a pas reçu de nouveau créateur de jeu. Le test stock reproduit l’échec actuel de `utils_item.script:320` sur l’index absent `clsid.wpn_pm_s`, avant la référence à `wpn_auto_shotgun_s` ligne 326 ; les armes `wpn_pm` restent non instanciées. Le contrôleur de déplacement, la caméra FPS, la gravité et les collisions existaient déjà et leurs tests passent, mais ils ne sont pas encore associés à un acteur réellement créé depuis le menu stock. Aucune apparition graphique en jeu n’a été validée.

Vérifications de cette reprise : `cargo test -p xray-engine -p xray-script --no-fail-fast -j 1` avec les ressources stock, **114 réussis, 0 échec, 7 ignorés, code 0** ; sonde `all.spawn` explicitement exécutée, **1 réussie, code 0** ; lancement CLI stock de `l01_escape` en headless sur une frame, **code 0** ; builds debug et release, **code 0**. `cargo fmt --all -- --check` reste en échec sur des différences de formatage préexistantes ailleurs dans le workspace ; les trois fichiers Rust modifiés ont été formatés avec Rust 2024.

Sauvegarde avant modification : `backups/new_session_spawn_context_20261218_171042`. Prochain objectif : terminer le parcours Lua Nouvelle partie, puis porter les vrais types serveur/client de l’acteur et leurs contrats Factory / ALife pour enregistrer l’acteur à l’ID C++ `0`, lui associer la caméra et valider sa présence contrôlable dans une fenêtre.

## Menu original expérimental — 18 décembre 2026

Le [rapport de cette tranche](RAPPORT_MENU_ORIGINAL_20261218.md) remplace les constats de la section suivante pour le constructeur du menu. Le runtime possède maintenant un service `main_menu` et peut construire, conserver et dessiner le dialogue stock sans les services simulés historiques. Le binaire propose `--original-menu`, avec une surcouche temporaire pour les écritures du bootstrap. Le chemin de démarrage ordinaire reste le menu Rust tant que le chemin original est incomplet.

**Limites actuelles :** les touches atteignent le Lua stock mais `dik_to_bind` manque ; Nouvelle partie, Chargement et Options ne sont pas validés, et le comportement complet du contrôleur C++ n'est pas porté. Aucune partie jouable n'est annoncée. La construction et la soumission DX12 sont testées ; elles ne prouvent pas les pixels visibles. Une vérification visuelle reste à effectuer.

La suite groupée (avec `xray-audio`) a terminé avec **281 réussis, 0 échec et 6 ignorés**. Le test DX12 du menu original et le test ciblé du callback de confirmation ont ensuite réussi séparément. Les builds debug et release isolé ont réussi ; le debug a exécuté trois frames headless avec `--original-menu`. La sauvegarde des sources est `backups/original_menu_20261218_035632`. Le rapport précise les versions des binaires, les résultats et le prochain blocage.

## Reprise menu et niveau du 18 décembre 2026

Le [rapport de chantier](RAPPORT_MENU_20261218.md) détaille les contrats, fichiers, tests, limites et point de reprise. Le service Lua `level.present()` est **implémenté et raccordé** à l'attachement d'un monde et au retour au titre du runtime ; un test unitaire couvre les changements d'état et une sonde le vérifie avec les données réelles de `l01_escape`. Ce service ne reproduit pas encore toute la durée de vie de `g_pGameLevel`, et une écriture directe du champ public `world` le contourne.

**Le menu original et la nouvelle partie restent incomplets.** Sans services simulés, le constructeur stock s'arrête à `ui_main_menu.script:50`, sur `main_menu.get_main_menu`. Le lancement ordinaire utilise encore le menu Rust. L'échec d'import `sim_squad_scripted` et les 48 commandes rejetées subsistent. Aucune navigation du menu original ni création de session Anomaly n'a été validée.

La suite groupée exécutée avec les ressources installées a terminé avec code 0 : **268 réussis, 0 échec, 6 ignorés**. Après cette suite, seul un message de journalisation a été corrigé pour ne pas annoncer une synchronisation GPU en mode headless ; le test d'intégration monde/ALife ciblé a été relancé et passe. Le manifeste régénéré passe `--check` (413 scripts, 183 identifiants). Les logs et la nuance sur la sauvegarde du manifeste sont dans le rapport.

Les builds ont terminé avec code 0 : debug `crates/target/debug/xray-engine.exe` (10 670 080 octets, 03:49:09) et release isolé `crates/target/menu_validation_release/release/xray-engine.exe` (5 212 160 octets, 03:49:48), le 18 décembre 2026. Seul le binaire debug a été lancé : `-fsltx <installation>/fsgame.ltx -level l01_escape --headless --max-frames 1` a terminé avec code 0, après chargement direct du niveau et une frame. Le log `port_menu_services_stock_level_final_20261218.log` indique correctement l'absence de synchronisation GPU. Ce n'est ni une création de partie depuis le menu, ni une validation visuelle ou de gameplay ; le binaire release n'a pas été exécuté.

Sauvegarde des sources modifiées : `backups/menu_services_20261218_034304`. La version précédente du manifeste courant n'a pas été sauvegardée avant régénération à cause d'un chemin erroné ; le manifeste historique distinct est conservé.

## Actualisation stratégique du 18 décembre 2026

La [cartographie C++ / Rust / Lua et son graphe](CARTOGRAPHIE_PORTAGE.md) rassemblent les frontières identifiées, leurs preuves, les lacunes et un ordre de travail. C'est une première carte de systèmes, pas une comparaison exhaustive de chaque fonction. Le manifeste régénéré couvre 413 scripts et 183 identifiants de factory dans cette observation ; ses noms lexicaux ne constituent pas une liste certaine de symboles absents. L'ancien manifeste échoue maintenant `--check` et reste conservé comme historique. Le nouveau passe `--check`.

**État du menu.** La sonde avec ressources de l'installation confirme à nouveau que `CUIMessageBoxEx` existe et que `_construct` de `MAIN_MNU` termine avec `main_menu`, musique et `level` simulés. Le bootstrap observe encore l'échec de `sim_squad_scripted.script:33` et 48 commandes de profil rejetées. `main.rs` utilise toujours le menu Rust. Aucun démarrage original complet, affichage comparatif ou gameplay n'a été validé.

**Améliorations de cette tranche.** `CUIMessageBox::InitMessageBox` attache en C++ une image XML facultative `picture` avant le texte et les boutons (`src/xrGame/ui/UIMessageBox.cpp`). Le port l'ajoute maintenant à la hiérarchie et aux dessins ; un test synthétique vérifie sa géométrie, son retrait au changement de modèle et le masquage. L'utilisation effective d'un modèle Anomaly avec image et le rendu visuel restent à valider.

Le test `test_ini_autosave_flags_basic` échouait initialement parce qu'il attendait `ini_file` dans `ScriptEngine::new()` sans préparation Anomaly. Après correction de sa fixture, un test de persistance a révélé un défaut distinct : le binding interdisait `w_string` lorsque `save_at_end` était activé. `CInifile::w_string` vérifie la lecture seule, tandis que `save_at_end` règle la destruction (`xrCore/Xr_ini.cpp`, `xrServerEntities/script_ini_file.cpp`). Le binding autorise désormais l'écriture si l'INI est modifiable, indépendamment de ce flag. Le test vérifie l'écriture puis la persistance à la collecte, l'absence de persistance si le flag est désactivé et le refus en lecture seule, dans une fixture temporaire. Cela ne démontre pas à lui seul tous les comportements INI du jeu. Le test ignoré `test_ini_autosave_with_anomaly_vfs` reste ancien et insuffisant : il ne constitue pas une preuve de persistance stock.

**Vérifications après modifications.** Depuis `crates/`, avec `XRAY_ANOMALY_ROOT` et `XRAY_SETTINGS_STOCK_ROOT` pointant sur l'installation : `cargo test -p xray-engine -p xray-script -p xray-vfs -p xray-formats --no-fail-fast` a terminé avec code 0 : **266 réussis, 0 échec, 6 ignorés**. Sortie : `port_validation_20261218_final.log` à la racine. `cargo build -p xray-engine --bin xray-engine` a terminé avec code 0 en profil debug ; cet exécutable n'a pas été lancé pour cette reprise. `cargo check -p xray-script -p xray-engine -p xray-vfs` a réussi avant la dernière correction native ; la suite et le build ci-dessus ont ensuite recompilé le code. `cargo run -p xray-script --example anomaly_lua_manifest -- ../docs/anomaly_1_5_2_lua_manifest_current.json --check` a terminé avec code 0.

**Reprise prioritaire.** Raccorder les contrats réels des services `main_menu`, `level` et musique, puis créer et détruire le dialogue stock depuis le cycle moteur, router entrée et commandes, et tester les actions de menu sur des ressources stock avant validation visuelle. Ensuite relier nouvelle partie/chargement au niveau et à une première paire d'entités vivantes. Le lot ALife suivant doit partager identité, registre et cycle de vie entre factory, Lua et consommateurs avant d'exposer le groupe CSE. Aucun de ces raccordements n'est prétendu terminé ici.

Sauvegarde avant modification : `backups/strategic_port_20261218_033101`, hors compilation. Les anciens résultats ci-dessous sont historiques lorsqu'ils diffèrent de cette actualisation.

Le contrôle `rustfmt --check` passe sur `xray-script/src/lib.rs` après formatage ; il signale encore des différences dans `tests/ini_autosave_integration.rs`, dont des différences préexistantes, laissées en place. Le test ciblé de l'image a été relancé après formatage et passe. Aucun statut Git n'a pu être relevé : `git` n'est pas disponible dans le PATH et aucun répertoire `.git` n'a été trouvé à la racine ; aucune initialisation n'a été effectuée.

## Résultat de la reprise

Le parcours atteint la fin de la liste des scripts communs. Le bootstrap fonctionnel reste incomplet. Deux imports échouent pendant le premier registrateur. Le constructeur original `MAIN_MNU` termine désormais dans le test d'intégration VFS après l'ajout de l'interface `CUIMessageBoxEx` et des widgets `InitFrame`/`InitTextWnd`. Le démarrage reste explicite par `EngineRuntime::bootstrap_anomaly_scripts`. Le lancement ordinaire du binaire conserve son menu Rust, car plusieurs services de jeu requis par Anomaly ne sont pas encore fournis par le runtime Rust.

La dernière reprise a validé la restauration de super lors des retours et des erreurs de constructeur. Le test appelle un constructeur imbriqué, provoque une erreur volontaire, vérifie le global et constate la collecte d'un dialogue fermé à l'aide d'une référence faible.

La référence est l'installation désignée par l'utilisateur. La version n'a pas été authentifiée par un contrôle de distribution. Les comparaisons portent sur le code C++ local et l'exécution des scripts originaux dans le moteur Rust. Il n'y a pas de trace comparative d'une exécution du binaire C++.

## Séquence et preuves

| Étape | Référence | Mesure Rust |
|---|---|---|
| VM | src/xrServerEntities/script_storage.cpp, CScriptStorage::reinit | LuaJIT 2.0.4 MSVC, bibliothèques standard, extensions X-Ray, lfs, marshal et retrait des fonctions OS ciblées. Le moteur crée une VM de base puis la prépare explicitement. La sonde appelle new_anomaly directement. |
| Luabind | src/xrServerEntities/script_engine.cpp, CScriptEngine::init et setup_callbacks | Ouverture de Luabind puis gestionnaires d'erreur, cast, pcall et panic avant les exports de jeu. Le mode de base possède déjà log, les horloges et le chargeur VFS. |
| Exports | src/xrServerEntities/script_engine_export.cpp, export_classes | Sous-ensemble de vector, INI, console, FS, DLL_Pure, CLevel, render_device, UI et object_factory. Les globals sont relevés dans la VM avant l'auto-import. |
| Chargement | setup_auto_load, process_file_if_exists, CScriptStorage::load_file_into_namespace | _G est exécuté dans la table globale. Pour les autres fichiers, le préambule crée this et l'environnement avant le corps. La fin est enregistrée après retour réussi. Le préambule tient sur la première ligne pour conserver la numérotation originale. |
| Registrateurs | script_engine.cpp, register_script_classes | class_registrator.register puis game_registrator.register sont revenus. Le second est le dernier appelé. Leurs retours n'impliquent pas le succès de chaque création. |
| Identifiants | src/xrServerEntities/object_factory_script.cpp, CObjectFactory::register_script | 182 identifiants compilés depuis les sources et une classe Lua MAIN_MNU. Vérification des 183 correspondances dans clsid, clsid_table et script_clsid. Cet ensemble dépend des créations acceptées et diffère de la liste du jeu complet. |
| Scripts communs | script_engine.cpp, load_common_scripts | La liste contient uniquement _G, déjà chargé. Le moteur cherche ensuite _G_initialize. |

Ordre des fichiers dont le corps a terminé dans la VM de référence utilisée pour le test

1. _G
2. class_registrator
3. ui_main_menu
4. utils_xml
5. ui_options
6. game_registrator

Deux anciens indicateurs donnaient une impression erronée de réussite. La sonde comptait les demandes d'ouverture, y compris les imports interrompus. Les noms de l'énumération Luabind dépendaient aussi de chaînes Rust déjà libérées. Le rapport sépare désormais les chargements, les retours, les échecs et les références en cache.

## Diagnostic reproductible

- **Premier client absent** dans class_registrator.script ligne 22, ce_smart_zone. Le serveur smart_terrain.se_smart_terrain reste à évaluer pour cette demande.
- **Premier import interrompu** pendant class_registrator.script ligne 132. axr_main termine son chargement et persiste axr_options.ltx dans le montage temporaire de la sonde. sim_squad_scripted échoue ensuite ligne 33 sur sa base native cse_alife_online_offline_group.
- **Test séparé du constructeur** après les scripts communs. `CUIMessageBoxEx` et les initialisateurs XML nécessaires à `InitControls()` sont présents. `probe_client_constructor("MAIN_MNU")` termine avec les services de test `main_menu`, `xrs_dyn_music` et `level`; l'instance stock construit ses fenêtres depuis les ressources VFS et soumet les textures et libellés attendus. Ces services de test ne constituent pas une intégration des services moteur manquants.
- **Effets** testés en dehors du bootstrap. Le premier manque de xr_effects.script reste particles_object.

## Inventaire exploitable

Le manifeste associe chaque ligne de class_registrator.script aux créateurs client et serveur, au groupe de jeu, au CLSID et au nom script dans bootstrap_observation.registrations. Les emplacements cpp_client_candidates donnent les déclarations Luabind candidates avec chemin, ligne, classe et base. Une déclaration conditionnelle peut être inactive dans le build C++ choisi.

79 appels donnent 77 demandes clientes non résolues pour 72 symboles distincts, une demande serveur non résolue pour sim_squad_scripted.sim_squad_scripted et une inscription réussie. Les serveurs des 77 demandes clientes ne sont pas atteints. Les 73 diagnostics distincts ne représentent donc pas 73 classes C++ manquantes.

Le contrat commun est celui de src/xrServerEntities/object_item_script.cpp. CObjectItemScript::client_object appelle le créateur sans argument, adopte un CLIENT_SCRIPT_BASE_CLASS et retourne le CLIENT_BASE_CLASS fourni par _construct. CObjectItemScript::server_object appelle le créateur avec la section LTX, adopte un SERVER_SCRIPT_BASE_CLASS et retourne le SERVER_BASE_CLASS de init. Le nom qualifié serveur permet de retrouver son fichier dans scripts. La sonde client Rust appelle le créateur enregistré et _construct, en laissant la propriété à la VM. L'adoption C++ et le spawn dans le monde restent à implémenter.

| Groupe du manifeste | Comportement et dépendances à vérifier avant de valider l'export |
|---|---|
| GENERAL | Géométrie des zones, changement de niveau, acteur, personnages, véhicules et objets physiques. Relier le paquet de spawn, la position, les restrictions de navigation et la suppression au changement de niveau. |
| MONSTERS, ONLINE_OFFLINE_GROUP | Création par section, planification, navigation et bascule ALife en ligne et hors ligne. Vérifier la restauration d'une escouade. |
| ARTEFACTS, ANOMALY ZONES | Volumes, contacts, effets et dommages selon les paramètres LTX et les résistances. |
| DEVICES, OUTFITS, ITEMS, INVENTORY BOX | Propriétaire, emplacement, équipement, état, transferts et reprise après sauvegarde. |
| WEAPONS, AMMO, GRENADES, EXPLOSIVE | Compatibilité des munitions, action de tir, projectiles, impacts, explosions et conservation du chargeur. |
| EATABLE | Consommation, quantités, effets sur les conditions de l'acteur et suppression de l'objet épuisé. |

Le manifeste inventorie aussi les 413 scripts, les modules require littéraux, les noms de classes et bases, les candidats callbacks, les appels et les déclarations. Les noms d'appels sont lexicaux, sans résolution des variables, des alias calculés ou des surcharges. Les déclarations de fonctions ne comptent plus comme des appels. globals_before_scripts contient aussi les bibliothèques standard. Les entrées rejetées par le profil figurent dans rejected_commands et la trace indique leur ligne.

## Niveaux de validation

| Composant | Implémenté et intégré | Testé | Validé avec Anomaly et limites |
|---|---|---|---|
| Registre et imports | Références de créateurs isolées du registre numérique de Luabind, chaînes détenues jusqu'à lua_close, diagnostics d'import | GC, coroutine d'inscription, suppression du global, doublon de CLSID, import circulaire, syntaxe, erreur et nouvelle VM | Noms et indices vérifiés, constructeur du menu partiel. Les effets de bord globaux d'un import échoué ne sont pas annulés. |
| INI et chemins | getFS, FS.path_exist et update_path sur les alias du VFS, ini_file(path), r_line, set_readonly, set_override_names, save_at_end, w_string en mémoire, save_as explicite et **sauvegarde automatique à la destruction** | Index et héritage, doublons, isolation de deux fichiers, chemins avec espaces, **flags read_only/save_at_end (tests unitaires 2/2), destruction avec et sans auto-save (test unitaire), non-régression 13/13** | presets, localization, radio_zone_fm et axr_options chargés. La sonde persiste axr_options dans un montage temporaire. **Sauvegarde automatique implémentée** (reproduit `CInifile::~CInifile` : `if (!eReadOnly && eSaveAtEnd) save_as()`). Tests unitaires Rust validés. Tests synthétiques Lua créés. **Validation de bout en bout avec Anomaly VFS non exécutée (en attente)**. Les fichiers ouverts depuis Lua avec `ini_file()` ont `save_at_end=true` et `read_only=false` par défaut. `system_ini` reste en lecture seule sans auto-save. L'écrivain C++ omet les commentaires. |
| Interface | DLL_Pure, CUIWindow, CUIDialogWnd, CUIScriptWnd, CUIStatic, CUITextWnd, CUIFrameWindow, CUIMessageBoxEx, CUIScrollView, CUIMMShniaga, ui_events, vector2, Frect, hiérarchie, état, callbacks et diffusion des événements | Géométrie, affichage/masquage, callbacks, initialisation XML, styles de boîtes OK/Yes-No/Cancel/Copy, clics et clavier, collecte GC | Le constructeur stock `MAIN_MNU` termine avec des services de test; son rendu VFS produit textures et libellés. Le démarrage ordinaire et les interactions moteur du jeu ne sont pas encore raccordés. Capture exclusive, curseur script et widgets de saisie restent incomplets. |
| Couleurs et périphérique | GetARGB, ClrGet et ClrSet pour A, R, G et B. device fournit largeur, hauteur, numéro de frame, pause et horloges | Couleurs signées, changement de résolution, référence persistante | utils_xml.is_widescreen et ui_options exécutés. Sonde à 1920 × 1080 puis 1024 × 768. Le moteur utilise sa fenêtre. Les horloges ne sont pas calibrées contre une capture C++. |
| XML et localisation | CScriptXmlInit (`ParseFile`, `ParseDirFile`, `NodeExist`, `GetNodesNum`, `NavigateToNode`, `NavigateToRoot`, `ReadAttribute`, `ReadValue`, `InitStatic`, `InitMMShniaga`) et `game.translate_string` / `SetTextST` via xray-formats | Navigation locale, indices, attributs, traductions et erreurs | Lecture du menu (`background`, `shniaga_wnd`, `menu_main`, `menu_new_game`, `menu_network_game`, `static_version`) et rendu DX12 des textures et textes traduits depuis le VFS stock. Le callback de réécriture XML reste absent. |
| Console | r__clear_models_on_unload, lecture de profils VFS et transmission des options prises en charge au RenderBridge | Profil complet minimal, refus des chemins hors montage, commandes inconnues, ordre des sept réglages | Le profil réel demande soleil, rayons volumétriques, densité et rayon des herbes, LOD géométrique et texture, ainsi que distance de visibilité. Aucun rendu DX12 comparatif. Le chargeur poursuit après les diagnostics de commande. Les commandes rejetées restent absentes des commandes appliquées. |

## Frontière native

Le shim utilise lua_cpcall côté C et des appels protégés pour l'exécution. Les callbacks Rust capturent les panic avant retour et la VM reste sérialisée. Les vues INI et XML détenues par les userdata sont libérées à leur destruction. Le host et les proxies système survivent à lua_close. Les créateurs utilisent une sous-table dédiée car le mécanisme de src/3rd party/luabind/luabind/src/ref.cpp peut réutiliser les indices de luaL_ref.

Le build active les contrôles de classe et de surcharge dans les copies de travail de Luabind. Une erreur de méthode ne provoque plus une deuxième invocation après le catch global de la version release. Les tests recouvrent des erreurs récupérables, pas une preuve d'absence de comportement indéfini. Les défauts d'allocation, exceptions C++ imprévues, panic Lua non protégée et finalisation complexe n'ont pas fait l'objet d'injection de panne.

## Suite priorisée

1. **P0, zones et factory.** Partir de src/xrGame/script_zone_script.cpp, CSmartZone, smart_zone.h et CSpaceRestrictor::net_Spawn et net_Destroy dans space_restrictor.cpp. Relier les boîtes et sphères serveur au registre de niveau, au planificateur et au gestionnaire de restrictions. Réutiliser level_transition::point_in_server_shape, les états SCOP et AlifeManager. Tester les transformations et la désinscription avant d'exposer ce_smart_zone puis cse_alife_smart_zone et smart_terrain.se_smart_terrain.
2. **P0, premier démarrage.** Reprendre CCC_LoadCFG::Execute dans src/xrEngine/xr_ioc_cmd.cpp. Pour la première ligne, relier flAiUseTorchDynamicLights de src/xrGame/console_commands.cpp à CObjectHandler::can_use_dynamic_lights dans object_handler.cpp et à l'éclairage réel des PNJ. Puis relier CCC_PHIterations à un solveur avec itérations configurables. Comparer les 48 commandes restantes une par une. Tester ensuite la persistance de axr_options.ltx dans un dossier de test avant de laisser axr_main enregistrer ses callbacks.
3. **P1, interface.** `CUIMessageBoxEx`, `InitFrame` et `InitTextWnd` permettent au constructeur `MAIN_MNU` de terminer dans la sonde VFS. Poursuivre la validation des styles et événements de messages utilisés par les autres scripts, puis raccorder les services de jeu requis et le rendu/input du menu original au démarrage moteur sans supprimer le fallback Rust.
4. **P1, entités.** Valider une paire client et serveur de bout en bout avec adoption, spawn, tick, destruction et sauvegarde. Étendre ensuite acteur, stalkers, mutants et inventaire par groupe du manifeste.
5. **P2 puis P3.** Rejouer les effets, l'audio, les tâches et la progression sur une partie solo. Garder la coopération après la parité solo.

## Reproduction et contrôle

Exécuter depuis la racine du projet Rust dans PowerShell avec la chaîne MSVC. Les deux variables sont nécessaires pour inclure les sondes d'installation et le catalogue d'options.

~~~powershell
$env:XRAY_ANOMALY_ROOT = 'D:\Anomaly'
$env:XRAY_SETTINGS_STOCK_ROOT = $env:XRAY_ANOMALY_ROOT
cargo check --manifest-path crates/Cargo.toml -p xray-script -p xray-engine -p xray-vfs
cargo build --manifest-path crates/Cargo.toml -p xray-engine --bin xray-engine
cargo fmt --manifest-path crates/Cargo.toml -p xray-script -- --check
rustfmt --edition 2024 --check crates/xray-engine/src/main.rs crates/xray-engine/src/game_loop.rs crates/xray-engine/tests/engine_lifecycle.rs
rustfmt --edition 2024 --check crates/xray-vfs/src/vfs.rs
cargo test --manifest-path crates/Cargo.toml -p xray-script -- --nocapture
cargo test --manifest-path crates/Cargo.toml -p xray-engine --test engine_lifecycle -- --nocapture
cargo test --manifest-path crates/Cargo.toml -p xray-engine -p xray-script -p xray-vfs -p xray-formats --no-fail-fast
cargo test --manifest-path crates/Cargo.toml -p xray-engine --no-fail-fast -- --ignored --test-threads=1
cargo run --manifest-path crates/Cargo.toml -p xray-script --example anomaly_lua_manifest -- docs/anomaly_1_5_2_lua_manifest.json
cargo run --manifest-path crates/Cargo.toml -p xray-script --example anomaly_lua_manifest -- docs/anomaly_1_5_2_lua_manifest.json --check
~~~

Le contrôle du manifeste recalcule les observations sur une VM neuve et compare les octets. Les adresses natives de la pile et la racine locale sont normalisées. La génération compare aussi les diagnostics du factory aux appels extraits du registrateur. La vérification JSON indépendante relève 79 globals avant les scripts, 4 210 noms d'appels lexicaux, trois imports littéraux et au moins un emplacement C++ candidat pour chacun des 72 clients absents.

### Incidents identifiés pendant les essais

- La configuration de vérification générale de Luabind ne compilait pas avec les symboles de debug disponibles. Les contrôles ciblés du build remplacent ce premier essai.
- Une invocation de méthode par la classe FS déclenchait une erreur de fonction virtuelle pure. La liaison passe désormais par l'instance.
- Le premier test d'instanciation MAIN_MNU après GC retrouvait une table au lieu du créateur. La table de références dédiée corrige cette collision.
- Une erreur de durée de vie dans le générateur du manifeste a été corrigée en conservant les noms possédés.
- Le lancement via fsgame.ltx monte appdata après gamedata. Les deux destinations sont maintenant distinctes dans le VFS, même avec un répertoire personnalisé. L'ordre des recherches de fichiers et le format des sauvegardes sont conservés.

### Fichiers concernés

- crates/xray-script/build.rs, native/lua_bridge.c, native/lua_compat.cpp
- crates/xray-script/src/lib.rs, src/ini.rs, src/xml.rs, src/ui.lua, src/console.rs
- crates/xray-script/examples/anomaly_lua_manifest.rs et tests/anomaly_bootstrap_probe.rs
- crates/xray-engine/src/game_loop.rs, src/main.rs et tests/engine_lifecycle.rs
- crates/xray-vfs/src/vfs.rs
- docs/PORTING_STATUS.md, docs/ANOMALY_LUA_BOOTSTRAP.md, docs/LUA_RUNTIME.md et docs/anomaly_1_5_2_lua_manifest.json

Les sondes de lecture compilées pour l'investigation se trouvent dans le dossier de build crates/target/debug. Aucun script d'Anomaly ni fichier source C++ de référence n'a été remplacé.

## Vérifications de la dernière reprise

Les six écarts signalés par rustfmt dans vfs.rs ont été relus. Ils concernent la présentation de VfsSource, la mise en forme d'un bloc de lecture parallèle et quatre zones de tests. Le diff proposé ne change aucun token ayant un effet à l'exécution. Ils restent indépendants de la résolution appdata et gamedata.

La validation visuelle emploie une interface de test distincte et des ressources générées pour le test. La sonde de l'installation vérifie jusqu'où va le constructeur stock, hors affichage du menu.

La chaîne de rendu des statiques utilise les dimensions virtuelles UI, la hiérarchie des fenêtres, les ressources DDS de la VFS et le moteur de glyphes. Le test welcome.xml crée ses propres ressources dans un dossier temporaire. Il vérifie la soumission DX12 d'une texture et d'un texte ainsi que la suppression des dessins lors du masquage et de la fermeture. Le widget conserve l'ordre de CUIStatic::Draw, texture puis enfants puis texte. Il n'y a pas de comparaison pixel à pixel.

Le traitement générique de rs_vis_distance réutilise visibility_scale dans EngineRuntime. La plage 0,4 à 1,5 provient de CCC_Float dans src/xrEngine/xr_ioc_cmd.cpp. Le premier rejet reste la commande des torches IA. Avant la correction CFG ci-dessous, les paramètres rejetés empêchaient l'import de axr_main lorsque son fichier d'options était vide.

Les copies des fichiers concernés avant cette tranche se trouvent sous crates/target/ui_port_backup_1797542971.

La suite par défaut de xray-engine, xray-script, xray-vfs et xray-formats a réussi avec 248 tests et aucun échec. Elle inclut les 8 tests du cycle moteur, la sauvegarde F5 et la relecture SCOP/SCOC. Les cinq diagnostics marqués ignored par défaut ont réussi lors de leur exécution séparée, avec XRAY_ANOMALY_ROOT et XRAY_SETTINGS_STOCK_ROOT. La compilation de contrôle et la construction du binaire xray-engine ont réussi.

Le test de rendu ciblé se relance depuis la racine du dépôt.

~~~powershell
cargo test --manifest-path crates/Cargo.toml -p xray-engine --test engine_lifecycle xml_static_dialog_submits_and_removes_real_draws -- --nocapture
~~~

### Incidents et vérifications ciblées

- La suite Lua a réussi dès la reprise avec 8 tests unitaires et 2 sondes sur l'installation. La vérification GC couvre l'instance fermée et le global super après l'erreur volontaire. Elle ne mesure pas toutes les allocations de la VM.
- L'intégration de CUIStatic a révélé une comparaison de userdata qui appelait __eq sur des fenêtres distinctes. La hiérarchie utilise désormais rawequal pour tester l'identité.
- Le premier rendu complet à 320 × 240 a révélé des bornes inversées dans TransitionUiLayout::compute. Les marges ont priorité sur les dimensions minimales préférées. La même résolution passe ensuite dans le test DX12.
- Le manifeste régénéré passe --check. Vérification indépendante des 413 fichiers, 79 demandes, 183 identifiants, 72 noms clients absents, un créateur serveur en échec et 48 commandes rejetées.
- Le contrôle de formatage passe pour le crate Lua et les fichiers moteur touchés. Les six zones préexistantes de vfs.rs produisent toujours un diff de formatage.

### Fichiers de cette tranche

- crates/xray-script/native/lua_bridge.c, native/lua_compat.cpp, src/lib.rs, src/ui.lua, src/ui_draw.rs, src/xml.rs et src/console.rs
- crates/xray-script/tests/anomaly_bootstrap_probe.rs
- crates/xray-engine/src/game_loop.rs, src/render_bridge.rs, src/ui_pause/layout.rs, src/level_transition.rs et tests/engine_lifecycle.rs
- docs/PORTING_STATUS.md, docs/ANOMALY_LUA_BOOTSTRAP.md, docs/LUA_RUNTIME.md et docs/anomaly_1_5_2_lua_manifest.json


## Chantier P0 des volumes ALife

### Référence étudiée

- src/xrGame/gameobject.cpp applique Fmatrix::setXYZ à l'orientation de spawn. src/xrCore/_matrix.h définit la base correspondante.
- CSpaceRestrictor::net_Spawn dans src/xrGame/space_restrictor.cpp réserve les formes et calcule une enveloppe avant l'inscription. prepare transforme le centre local des sphères et compose la matrice des boîtes avec celle de l'entité. prepared_inside traite des sphères de requête contre les volumes et leurs plans. net_Destroy retire l'inscription si le graphe actif le permet.
- src/xrGame/space_restriction_holder.cpp et space_restriction.cpp décrivent les listes par défaut et par PNJ. Une destination reste à l'intérieur de l'union des restrictions Out et à l'extérieur des restrictions In.
- CSmartZone, exporté sous ce_smart_zone dans script_zone_script.cpp, est le client planifié. CSE_ALifeSmartZone, exporté sous cse_alife_smart_zone dans xrServer_Objects_ALife_script3.cpp, associe le restrictor serveur et CSE_ALifeSchedulable. smart_terrain.script déclare se_smart_terrain à la ligne 115 et passe la section au constructeur natif à la ligne suivante.
- CObjectItemScript::client_object et server_object dans src/xrServerEntities/object_item_script.cpp adoptent des types natifs distincts avant _construct ou init. La sonde actuelle du factory vérifie uniquement la résolution et un appel de constructeur.

### Implémenté et intégré

Les paquets smart_terrain et space_restrictor de level.spawn conservent leur état décodé dans AlifeManager et réutilisent le chemin SCOP de sauvegarde. Les vues des zones reposent sur le registre des entités vivantes. Une zone supprimée, inactive ou appartenant à un autre niveau cesse immédiatement d'être proposée aux requêtes. Les entités du spawn local sont rattachées à ce niveau. Pour une sauvegarde, le niveau de chaque zone est résolu via le sommet de game.graph. En l'absence de provenance fiable, la zone reste inactive.

EngineRuntime associe le niveau chargé et la présence de level.ai au gestionnaire. Le gestionnaire préparé lors d'une transition reçoit les mêmes paramètres. Le tick ALife vérifie la destination des déplacements locaux de stalkers et mutants contre les restrictions par défaut. Les acteurs locaux et réseau conservent leurs chemins existants. La géométrie invalide ne crée pas de volume actif. La vérification réutilise point_in_server_shape en annulant d'abord la transformation rigide de l'entité. Le seuil et la tolérance des boîtes restent ceux du test de point existant.

### Vérifié

Les tests synthétiques couvrent boîte, sphère, translation, rotation, frontière, répétition d'un paquet à identifiant stable, état invalide, désactivation par niveau, destruction répétée et effet des restrictions In et Out sur le déplacement. Un aller-retour SCOP conserve les formes et l'orientation. Avec l'installation locale, la sonde a pris un volume de rad2_loner_0000 au Radar dans all.spawn et vérifié la requête spatiale sur son état restauré. Elle contrôle explicitement le statut en ligne de cet objet pour isoler le test géométrique.

La suite de xray-engine, xray-script, xray-vfs et xray-formats donne 251 réussites et zéro échec. Les cinq diagnostics exécutés séparément ont aussi réussi, dont le chargement du niveau et le transfert des textures sur DX12. La compilation du binaire xray-engine réussit. Elle inclut F5 et la relecture SCOP/SCOC. Le contrôle du manifeste reste reproductible avec 413 scripts, 79 demandes d'inscription et 183 identifiants. Le premier client absent reste ce_smart_zone. Le créateur serveur en échec, InitMMShniaga, les interactions UI restantes et particles_object restent suivis.

~~~powershell
$env:XRAY_ANOMALY_ROOT = 'D:\Anomaly'
cargo test --manifest-path crates/Cargo.toml -p xray-engine --lib alife_manager::spatial -- --nocapture
cargo test --manifest-path crates/Cargo.toml -p xray-engine -p xray-script -p xray-vfs -p xray-formats --no-fail-fast
~~~

### Limites et prochaine tranche

Cette tranche vérifie les destinations ponctuelles. Elle ne modélise ni les requêtes à rayon, ni le franchissement des volumes entre deux ticks, ni les listes de restrictions par PNJ, ni la planification des tâches de smart terrain. La disponibilité en ligne utilise l'état du gestionnaire existant. Une nouvelle partie ne reçoit pas encore la population complète de all.spawn. La sonde lit l'archive pour vérifier les données, puis exerce le chemin des zones sur un enregistrement sélectionné.

Le prochain raccordement est l'adoption d'une paire client et serveur par le factory à partir d'une section LTX. Il faut relier les deux handles à un identifiant natif et séparer l'inscription au niveau client de l'inscription au planificateur serveur. Tester création, erreur de type et destruction avant de publier ce_smart_zone ou cse_alife_smart_zone dans Lua. Aucun nouvel export Lua n'est disponible dans cette tranche.

La commande ai_use_torch_dynamic_lights reste rejetée. CObjectHandler::can_use_dynamic_lights lit le flag des PNJ, consommé par CTorch et CFlashlight. Le moteur Rust ne branche pas encore les deux effets sur des objets d'éclairage de PNJ. CCC_PHIterations reste également en attente d'un solveur itératif équivalent. Aucune commande supplémentaire ni écriture de axr_options.ltx n'a été activée.

Fichiers modifiés pour cette tranche

- crates/xray-engine/src/alife_manager.rs et alife_manager/spatial.rs
- crates/xray-engine/src/game_loop.rs et level_transition.rs
- docs/PORTING_STATUS.md et ANOMALY_LUA_BOOTSTRAP.md

Les copies des fichiers sources modifiés avant cette tranche se trouvent sous Desktop/xray-alife-backup-1797543899, en dehors du workspace de compilation.


## Correction ciblée de cfg_load

**Référence.** CCC_LoadCFG::Execute dans src/xrEngine/xr_ioc_cmd.cpp parcourt les lignes et appelle CConsole::Execute, qui ne retourne aucun statut. XR_IOConsole.cpp journalise les commandes inconnues. IConsole_Command::InvalidSyntax dans xr_ioc_cmd.h journalise les arguments invalides. Ces diagnostics n'interrompent pas la lecture du profil.

**Implémenté et intégré.** La console Rust sépare les commandes non prises en charge, les arguments invalides et les échecs de chargement. Pendant cfg_load, les deux premiers cas gardent leur diagnostic et une trace avec chemin, numéro de ligne et texte original. Les commandes suivantes sont traitées dans l'ordre. Seules les commandes réellement appliquées figurent dans console_commands. La validation des arguments, les erreurs des appels directs et les protections du chargeur VFS restent en place, dont l'échec d'ouverture et la limite d'imbrication.

**Testé.** Le test cfg_load_logs_rejected_lines_and_applies_remaining_commands vérifie deux commandes reconnues autour de trois commandes inconnues et d'une commande reconnue invalide, les diagnostics distincts et les erreurs des chargements interdits ou absents. La suite xray-script donne 9 tests unitaires et 2 sondes réussis. Les 8 tests de cycle moteur passent, dont F5 et la relecture SCOP/SCOC. Le manifeste régénéré passe --check. Les deux variables d'installation étaient définies pour la sonde.

**Validé avec l'installation.** La sonde parcourt les 55 commandes de rspec_default.ltx et applique les sept commandes déjà prises en charge. La dernière, texture_lod 2, est observée après les refus. La liste intégrale des 48 commandes non prises en charge se trouve dans bootstrap_observation.rejected_commands du manifeste JSON. La première reste ai_use_torch_dynamic_lights on. Lors de cette tranche CFG, axr_main.script dépassait la ligne 19, écrivait son marqueur en mémoire, puis s'interrompait à la ligne 21. Le proxy INI ne fournissait pas encore save_as, appelé par _G.script à la ligne 1591. Les profils et scripts de l'installation ont servi à la lecture.

~~~powershell
$env:XRAY_ANOMALY_ROOT = 'D:\Anomaly'
$env:XRAY_SETTINGS_STOCK_ROOT = $env:XRAY_ANOMALY_ROOT
cargo test --manifest-path crates/Cargo.toml -p xray-script -- --nocapture
cargo test --manifest-path crates/Cargo.toml -p xray-engine --test engine_lifecycle
cargo run --manifest-path crates/Cargo.toml -p xray-script --example anomaly_lua_manifest -- docs/anomaly_1_5_2_lua_manifest.json --check
~~~

Fichiers modifiés pour cette correction

- crates/xray-script/src/console.rs
- crates/xray-script/src/lib.rs et tests/anomaly_bootstrap_probe.rs pour les tests
- docs/PORTING_STATUS.md et docs/anomaly_1_5_2_lua_manifest.json

Les copies antérieures se trouvent dans Desktop/xray-cfg-backup-1797544582, hors du dossier de compilation.


## Persistance explicite avec ini_file:save_as

**Contrat C++.** _G.script ligne 1591 appelle save_as avec le chemin généré par getFS():update_path('$game_config$', '') puis complété avec le nom du fichier. src/xrServerEntities/script_ini_file.cpp, CScriptIniFile::save_as, exige une chaîne non nulle et transmet le résultat booléen de CInifile::save_as. Dans src/xrCore/Xr_ini.cpp, une chaîne vide réutilise le dernier chemin. L'écrivain itère sur les sections et clés triées de DATA, écrit les entrées résolues, ajoute un espace après la virgule hors guillemets et termine les lignes en CRLF. Les commentaires de source sont omis et les caractères de commentaire entre guillemets font partie de la valeur. CLocatorAPI::w_open_ex et CFileWriter résolvent le nom et créent les répertoires nécessaires.

**Implémenté et intégré.** La méthode Lua prend un argument de chemin et retourne un booléen. Une chaîne vide réutilise le chemin associé à l'objet. La sauvegarde explicite est indépendante du drapeau de lecture seule de l'INI, comme dans le C++. L'écrivain matérialise les clés héritées sans modifier la vue en mémoire. Il passe par le VFS et écrit uniquement dans la destination gamedata ou appdata désignée. La priorité de lecture reste celle des montages existants. Un fichier temporaire voisin est écrit entièrement puis remplace la destination, avec diagnostic si l'écriture échoue. La lecture des données INI repose toujours sur le décodeur UTF-8 existant. La tranche ne couvre ni la conversion sans perte des encodages historiques ni la sauvegarde automatique à la destruction.

**Testé.** Le test ini_save_as_writes_resolved_sections_to_mounted_paths vérifie le chemin construit comme dans le script, la création physique, la relecture, les valeurs entre guillemets, l'héritage, le remplacement avec nom vide et les deux montages. Il contrôle aussi les arguments absents ou nuls, le refus d'une sortie du montage, l'échec sur une destination qui est un dossier et l'intégrité des fichiers source de la fixture.

**Validé avec Anomaly.** La sonde, la génération du manifeste et le test moteur utilisent les ressources installées et des montages temporaires d'écriture. La sonde vérifie le chemin physique produit dans le montage temporaire, la relecture de [temp] et rspec_default = true, ainsi que l'origine VFS et les octets intacts du fichier installé. axr_main termine son chargement. Le premier import qui échoue ensuite est sim_squad_scripted.script ligne 33. La base cse_alife_online_offline_group n'est pas exportée. La liaison de référence se trouve dans src/xrServerEntities/xrserver_objects_alife_monsters_script3.cpp.

**Résultats.** La suite xray-engine, xray-script, xray-vfs et xray-formats a réussi avec 253 tests, zéro échec et cinq diagnostics explicitement ignorés par défaut. Les tests de cycle moteur incluent F5 et la relecture SCOP/SCOC. Le manifeste a été régénéré puis vérifié avec --check.

~~~powershell
$env:XRAY_ANOMALY_ROOT = 'D:\Anomaly'
$env:XRAY_SETTINGS_STOCK_ROOT = $env:XRAY_ANOMALY_ROOT
cargo test --manifest-path crates/Cargo.toml -p xray-script -- --nocapture
cargo test --manifest-path crates/Cargo.toml -p xray-engine -p xray-script -p xray-vfs -p xray-formats --no-fail-fast
cargo run --manifest-path crates/Cargo.toml -p xray-script --example anomaly_lua_manifest -- docs/anomaly_1_5_2_lua_manifest.json --check
~~~

Fichiers modifiés pour cette tranche

- crates/xray-vfs/src/vfs.rs et vfs/write.rs pour l'écriture sous montage
- crates/xray-script/src/ini.rs, src/lib.rs et native/lua_compat.cpp
- crates/test_support/stock_overlay.rs, crates/xray-script/tests/anomaly_bootstrap_probe.rs, crates/xray-script/examples/anomaly_lua_manifest.rs et crates/xray-engine/tests/engine_lifecycle.rs
- docs/PORTING_STATUS.md et docs/anomaly_1_5_2_lua_manifest.json

Les copies antérieures sont dans Desktop/xray-ini-backup-1797544812, en dehors du dossier de compilation.


## Contrat du groupe ALife en ligne et hors ligne

Le seul h?ritage d?tect? dans le manifeste est sim_squad_scripted dans scripts/sim_squad_scripted.script. La ligne 33 d?rive de cse_alife_online_offline_group et la ligne 34 appelle super(section). Le constructeur appelle ensuite section_name et initialise les donn?es de squad. La m?thode update appelle explicitement cse_alife_online_offline_group.update(self) ? la ligne 146.

Le type C++ est CSE_ALifeOnlineOfflineGroup. Son export dans src/xrServerEntities/xrserver_objects_alife_monsters_script3.cpp utilise les deux bases CSE_ALifeDynamicObject et CSE_ALifeSchedulable, un wrapper de construction prenant LPCSTR section et les m?thodes virtuelles h?rit?es d?finies dans xrServer_script_macroses.h. Sous XRGAME_EXPORTS, l'export ajoute register_member, unregister_member, commander_id, squad_members, npc_count, add_location_type, clear_location_types et force_change_position. MEMBERS__value_type expose id et object. script_engine_export.cpp enregistre les bases avant le groupe.

L'?tat Rust AlifeOnlineOfflineGroupState d?code et r?encode les identifiants de membres. Il ne repr?sente pas le groupe vivant expos? par le C++. register_member et unregister_member modifient aussi les registres de graphe et de planification, le group_id des monstres, leurs ?tats en ligne et la position du groupe. update utilise le cerveau du groupe et synchronise les membres. ScriptEngine::HostState ne r?f?rence actuellement pas AlifeManager et la fronti?re Factory ne cr?e ni n'adopte encore d'objet serveur vivant.

**Impl?ment?**. Le format des membres existe dans xray-formats. **Int?gr?**. Aucun binding de groupe n'est raccord? ? l'?tat ALife. **Test?**. La suite xray-script ex?cut?e avec XRAY_ANOMALY_ROOT et XRAY_SETTINGS_STOCK_ROOT r?ussit avec 10 tests unitaires et 2 sondes. La sonde observe toujours l'?chec ? sim_squad_scripted.script:33 apr?s le chargement de axr_main. **Valid? avec Anomaly**. La lecture des scripts et le diagnostic de la classe manquante sont v?rifi?s sur l'installation, dans un montage temporaire.

La cr?ation et l'adoption d'une entit? serveur reli?e ? AlifeManager, son cycle de vie, les bases natives et les registres utilis?s par ses m?thodes constituent les d?pendances ? r?aliser avant l'exposition. Aucun nouveau symbole Lua n'a ?t? publi?. La sauvegarde ant?rieure de cette documentation est dans archive locale de travail.

## Implémentation de InitMMShniaga et CUIMMShniaga

### Comportement C++ reproduit

- **Entrée XML (`src/xrGame/ScriptXMLInit.cpp:310-316`)** : `CScriptXmlInit::InitMMShniaga(path, parent)` instancie un `CUIMMShniaga`, appelle `InitShniaga(xml_doc, path)` puis attache le widget au parent (`SetAutoDelete(true)` + `AttachChild`).
- **Construction et hiérarchie (`src/xrGame/ui/UIMMShniaga.cpp:21-155`, `UIScrollView.cpp`)** : `CUIMMShniaga` hérite de `CUIWindow` et possède trois enfants directs/hiérarchiques : `m_view` (`CUIScrollView` initialisé depuis `<path>:buttons_region`), `m_shniaga` (`CUIStatic` initialisé depuis `<path>:shniaga`) et `m_magnifier` (`CUIStatic` enfant de `m_shniaga` initialisé depuis `<path>:shniaga:magnifire`, avec `<y_offset>` lu dans `m_offset` et `m_mag_pos` conservé pour `SetVisibleMagnifier`). Les listes de boutons (`menu_main`, `menu_new_game`, `menu_network_game`) lisent `<button h="...">`, la police, la couleur RGBA et chaque `<btn name="..." caption="..."/>` en largeur `m_view:GetDesiredChildWidth()`, centrés horizontalement, avec traduction via `game.translate_string` (`CStringTable::Init` : fallback `text\eng\*.xml` puis langue configurée dans `[string_table] language`).
- **Pages, animation et interactions (`UIMMShniaga.cpp:157-514`, `UIWindow_script.cpp:336-418`)** : exposition de `CUIMMShniaga` (`epi_main`, `epi_new_game`, `epi_new_network_game`, `SetVisibleMagnifier`, `SetPage`, `ShowPage`, `cast_MMShniaga`), `CUIScrollView`, `CUIStatic:SetTextST`, `game.translate_string` et de l'énumération `ui_events`. `CUIMMShniaga:Update` anime logarithmiquement `m_shniaga.y` vers `m_selected.y - m_magnifier.y + m_offset` sur `max(100, floor(ln(1 + |origin - dest|) / ln(height) * 300))` ms à partir de `device():time_continual()` et gèle si un dialogue modal supérieur recouvre le propriétaire. `OnMouse` gère le survol (`WINDOW_MOUSE_MOVE = 6`) des boutons visibles et le clic gauche (`WINDOW_LBUTTON_DOWN = 0`) sur le rectangle absolu de `m_magnifier` ; `OnKeyboard` gère `DIK_UP` (`200`), `DIK_DOWN` (`208`), `DIK_RETURN` (`28`) et `DIK_ESCAPE` (`1`). `OnBtnClick` bascule vers `epi_new_game`/`epi_main` sur `btn_new_game`/`btn_new_back` ou envoie `ui_events.BUTTON_CLICKED` (`17`) au dialogue cible. Les coordonnées souris envoyées par `EngineRuntime::dispatch_script_dialogs` sont converties dans l'espace virtuel 1024×768 (`screen_to_virtual_width/height`). Les données de `<menu_sound>` sont parsées sans playback audio dédié dans le widget Lua.

### Statut par niveau

- **Implémenté** : `xray_rust_translate_string` dans `crates/xray-script/src/xml.rs`, `IniView::read_str` dans `crates/xray-script/src/ini.rs`, liaisons natives `game.translate_string`, `CUIScrollView`, `CUIMMShniaga`, `ui_events`, `cast_Static`/`cast_ScrollView`/`cast_MMShniaga` dans `crates/xray-script/native/lua_compat.cpp`, implémentation complète de `CUIScrollView`, `CUIMMShniaga` et `CScriptXmlInit:InitMMShniaga` dans `crates/xray-script/src/ui.lua`.
- **Intégré** : collecte des dessins via `xray.ui.collect` / `UiDraw` et soumission dans le pipeline DX12 existant (`render_script_ui`), routage des coordonnées virtuelles souris dans `crates/xray-engine/src/game_loop.rs`, cache de localisation réinitialisé sur `ScriptEngine::attach_vfs` dans `crates/xray-script/src/lib.rs`.
- **Testé** :
  - `mm_shniaga_builds_from_xml_renders_animates_and_handles_interactions` (`crates/xray-script/src/lib.rs`) : construction XML, dimensions, enfants, traduction, ordre des draws, animation logarithmique de `m_shniaga`, clavier (haut/bas/entrée/échap), survol et clic souris sur le magnifier, `SetVisibleMagnifier(false)`, `ShowPage`, `SetPage`, `Show(false/true)`, `HideDialog` et libération GC.
  - `mm_shniaga_submits_textures_text_interactions_and_hides_in_dx12` (`crates/xray-engine/tests/engine_lifecycle.rs`) : chargement DDS et police via VFS, soumission réelle des 5 draws DX12 (3 libellés + `ui_inGame2_slider` + `ui_magnifier2`), survol/clic synthétique en coordonnées fenêtre converties vers 1024×768, masquage `Show(false)` (0 draw soumis) et fermeture `HideDialog`.
- **Validé avec Anomaly** :
  - `inspect_stock_anomaly_bootstrap_inputs` (`crates/xray-script/tests/anomaly_bootstrap_probe.rs`) : `ui_main_menu.script` **dépasse la ligne 44** (`InitMMShniaga`), instancie le vrai widget `CUIMMShniaga` depuis `ui_mm_main.xml` (résolu vers `ui_mm_main_16.xml`), vérifie les dimensions `392×280`, les 5 boutons localisés (`New game`, `Load game`, `Last save`, `Settings`, `Exit to Windows`), les textures `ui_inGame2_slider` et `ui_magnifier2`, la sélection clavier + callback `BUTTON_CLICKED`, puis la disparition des draws après `HideDialog`.
  - `stock_anomaly_mm_shniaga_loads_vfs_resources_and_submits_dx12_draws` (`crates/xray-engine/tests/engine_lifecycle.rs`) : charge `ui_mm_main.xml`, les textures d'atlas (`ui_actor_main_menu.dds`, `ui_magnifier2.dds`, `moty2018.dds`, `moty2019.dds`), les traductions `configs/text/eng/*.xml` et la police `ui_font_graffiti19_russian` depuis l'installation Anomaly, soumet 10 draws DX12 (`background` + `shniaga_wnd`), passe à 3 draws après `shniaga:Show(false)` puis à 0 après `HideDialog`.
  - **Mise à jour de la reprise du 18 décembre 2026** : le constructeur stock `MAIN_MNU` termine désormais avec les services d'intégration explicites dans `anomaly_bootstrap_probe.rs`; voir la section « CUIMessageBoxEx et constructeur MAIN_MNU » ci-dessous.

### Fichiers modifiés et sauvegarde

- `crates/xray-script/src/lib.rs`, `src/ini.rs`, `src/xml.rs`, `src/ui.lua`, `native/lua_compat.cpp`
- `crates/xray-script/tests/anomaly_bootstrap_probe.rs`
- `crates/xray-engine/src/game_loop.rs`, `tests/engine_lifecycle.rs`
- `docs/anomaly_1_5_2_lua_manifest.json`, `docs/PORTING_STATUS.md`
- Sauvegarde des sources antérieures hors compilation : `archive locale de travail`

### Commandes et résultats observés

~~~powershell
$env:XRAY_ANOMALY_ROOT = 'D:\Anomaly'
$env:XRAY_SETTINGS_STOCK_ROOT = $env:XRAY_ANOMALY_ROOT
cargo fmt --manifest-path crates/Cargo.toml -p xray-script -- --check
rustfmt --edition 2024 --check crates/xray-engine/src/game_loop.rs crates/xray-engine/tests/engine_lifecycle.rs
cargo build --manifest-path crates/Cargo.toml -p xray-engine --bin xray-engine
cargo test --manifest-path crates/Cargo.toml -p xray-engine -p xray-script -p xray-vfs -p xray-formats --no-fail-fast
cargo run --manifest-path crates/Cargo.toml -p xray-script --example anomaly_lua_manifest -- docs/anomaly_1_5_2_lua_manifest.json --check
~~~

- Suite complète (`xray-engine`, `xray-script`, `xray-vfs`, `xray-formats`) : **256 tests réussis, 0 échec, 5 ignorés par défaut** (dont `xray-script` : 11 unitaires + `anomaly_bootstrap_probe` + `anomaly_probe` ; `xray-engine/engine_lifecycle` : 10 tests dont les 2 tests DX12 `InitMMShniaga`).
- Le manifeste ci-dessus décrit l'état antérieur à l'implémentation de `CUIMessageBoxEx`; il n'a pas été modifié par cette reprise.

## Vérification du rendu du menu et du format ARGB

### Cause établie et limites du diagnostic visuel

- **La conversion ARGB n'est pas la cause démontrée.** La référence `src/xrCore/_color.h` construit `0xAARRGGBB`; `color_get_R/G/B/A` et `_color::set` lisent respectivement les bits `16/8/0/24`. La fonction Rust `rgba()` fait la même extraction. La forme antérieure `[16, 8, 0, 24]` est identique à la forme actuelle : l'intervention précédente n'a donc pas modifié le résultat, malgré le rapport qui affirmait un échange rouge/bleu.
- **État actualisé du menu stock :** le constructeur `MAIN_MNU` passe `InitControls()` dans la sonde VFS après l'ajout de `CUIMessageBoxEx`, `InitFrame` et `InitTextWnd`. Le démarrage ordinaire appelle toujours `show_main_menu()` et ouvre le menu titre Rust; l'intégration complète reste bloquée par les services Anomaly requis par le constructeur (dont l'accès moteur au menu, le statut de niveau et les scripts de musique dynamique).
- **Ce qui est démontré pour le rendu Rust :** le test d'intégration `stock_anomaly_mm_shniaga_loads_vfs_resources_and_submits_dx12_draws` charge la disposition, les textures DDS, la traduction et la police via le VFS d'Anomaly et soumet les dessins au canvas DX12. Cela vérifie le chargement et la soumission, pas les pixels obtenus.
- **Ce qui reste inconnu :** l'apparence noire/grise précise rapportée ne peut pas être attribuée à une faute de canal de couleur. L'outil local n'a pas fourni de capture de la fenêtre du jeu; aucun contrôle visuel ni comparaison pixel n'a donc été effectué. La version de l'installation n'a pas été authentifiée indépendamment.

### Changements et tests de cette vérification

- **Implémenté :** aucun changement comportemental à `rgba()`. Ajout d'un test de la fonction de production pour `0xFF3A7BC2`, `0x003A7BC2` et `0x803A7BC2`, couvrant des canaux distincts ainsi que les alphas opaque, transparent et semi-transparent.
- **Intégré et testé :** le test Lua `mm_shniaga_builds_from_xml_renders_animates_and_handles_interactions` applique `GetARGB(128, 58, 123, 194)` à un statique puis vérifie la couleur du `UiDraw::Text` collecté. Il traverse le packing Lua, le callback natif C, le FFI Rust et `rgba()`.
- **Résultats ciblés :** `xray-script --lib` : 19 réussis, 0 échec; `inspect_stock_anomaly_bootstrap_inputs` : 1 réussi; `stock_anomaly_mm_shniaga_loads_vfs_resources_and_submits_dx12_draws` : 1 réussi. Total de ces trois exécutions : **21 réussis, 0 échec**. Voir le résultat élargi ci-dessous.
- **Non-régression groupée :** relancée en série après un premier échec de liens MSVC parallèles (`LNK1318`). Résultat des paquets `xray-engine`, `xray-script`, `xray-vfs` et `xray-formats` : **264 réussis, 1 échec, 6 ignorés**. L'échec est `test_ini_autosave_flags_basic` dans `tests/ini_autosave_integration.rs`: il crée `ScriptEngine::new()` puis attend `ini_file` global sans enregistrer le bootstrap Anomaly. Ce test n'a pas été modifié; il reste en échec et n'est pas compté comme réussite.
- **Compilation release :** la compilation standard échoue avec le code 101 car Windows refuse de remplacer `crates/target/release/xray-engine.exe` (accès refusé). Une compilation release isolée réussit avec `--target-dir crates/target/menu_validation_release`; l'exécutable produit fait 5 212 160 octets, horodaté 2026-12-18 02:30:09.
- **Exécution :** l'exécutable release isolé a démarré avec les ressources en mode headless pour 3 frames et terminé avec le code 0. L'exécutable release déjà présent au chemin standard a aussi été lancé avec `XRAY_ANOMALY_ROOT` et `--max-frames 30`; code 0. Ce dernier lancement précédait la compilation isolée. Aucun des deux ne constitue une validation visuelle du nouvel exécutable. La capture du jeu n'a pas pu être obtenue.
- **Formatage :** `rustfmt --edition 2024 --check --config skip_children=true` passe pour les deux fichiers Rust modifiés. Le contrôle Cargo de tout `xray-script` signale encore des différences préexistantes dans `ini.rs` et `tests/ini_autosave_integration.rs`; ces fichiers hors sujet n'ont pas été reformattés.

Fichiers modifiés pour cette vérification :

- `crates/xray-script/src/ui_draw.rs` (tests seulement)
- `crates/xray-script/src/lib.rs` (test de transport Lua/FFI)
- `ARGB_COLOR_FIX.md` (correction du rapport erroné)
- `docs/PORTING_STATUS.md`

Sauvegarde pré-modification : `backups/menu_ui_check_20261218_022526`.

## CUIMessageBoxEx et constructeur MAIN_MNU

### Référence C++ vérifiée

`src/xrGame/ui/UIMessageBoxEx.h/.cpp` déclare une classe dérivée de `CUIDialogWnd` et `CUIWndCallback`. Son constructeur crée et attache un `CUIMessageBox` nommé `msg_box`; son destructeur libère cette boîte. `InitMessageBox(template)` initialise la boîte depuis `configs/ui/message_box.xml`, transfère son rectangle au dialogue, replace l'enfant à `(0,0)` et branche les callbacks Yes/No selon le style. `SendMessage` exécute les callbacks, masque le dialogue sur OK/Yes/No/Cancel/Quit, puis transmet l'événement au propriétaire. Entrée, Entrée numérique et Espace appellent `OnYesOk`; Échap n'est pas activé dans le code C++ original. Les bindings Lua d'origine exposent seulement le constructeur, `InitMessageBox`, `SetText`, `GetHost` et `GetPassword`.

### Implémentation de cette reprise

- Le binding natif fournit `CUIMessageBoxEx` dérivé de `CUIDialogWnd`; `ui.lua` implémente initialisation XML, texte traduit, visibilité, clic gauche, touches d'activation, fermeture et transmission des événements au dialogue enregistré.
- Les boutons des styles `ok`, `yes_no`, `yes_no_cancel`, `yes_no_copy`, `quit_windows` et `quit_game` sont construits depuis les nœuds XML et routés vers leurs identifiants `ui_events`. Les styles avec champs d'édition réseau (`direct_ip`, `ra_login`, `password`) n'ont pas encore leurs contrôles de saisie natifs et ne sont donc pas annoncés comme compatibles.
- `CScriptXmlInit:InitFrame` et `InitTextWnd`, `CUIFrameWindow:SetColor`, `CUITextWnd:SetText` et `SetTextAlignment` débloquent la suite observée de `InitControls()`.
- `ShowDialog`/`HideDialog` appellent désormais un setter natif dédié à la visibilité. Le menu stock surcharge `Show` pour déplacer son magnifier; appeler cette méthode depuis `ShowDialog` laissait la fenêtre cachée et empêchait le rendu.
- Le test `inspect_stock_anomaly_bootstrap_inputs` valide le cycle d'une boîte Yes/No (construction XML, dimensions, boutons, texte, affichage, entrée, événement Yes, clic No, fermeture et collecte GC). Il appelle aussi `_construct` de `MAIN_MNU`, construit l'instance stock depuis les ressources VFS et vérifie que les libellés et textures de son menu sont collectés.

### Limites et prochain raccordement

Le test de constructeur configure explicitement des services de test pour `main_menu.get_main_menu`, `xrs_dyn_music` et `level.present`; il ne prouve pas l'initialisation moteur réelle. `EngineRuntime::new` crée encore `ScriptEngine::new`, le bootstrap Anomaly reste explicite, et `main.rs` appelle toujours le menu Rust. Il serait incorrect de remplacer ce chemin par des stubs de production : le runtime doit d'abord fournir les services Anomaly et relier le cycle de vie, les entrées, callbacks et commandes du menu stock. Aucune validation visuelle du jeu lancé n'a été effectuée.

Vérifications ciblées de cette reprise : `xray-script --lib` (19 réussis), `anomaly_bootstrap_probe::inspect_stock_anomaly_bootstrap_inputs` avec `XRAY_ANOMALY_ROOT` (1 réussi), `cargo check -p xray-script -p xray-engine` (réussi) et `rustfmt --check` sur le test modifié (réussi). La suite complète de `xray-script` a aussi été lancée; elle retrouve l'échec préexistant `test_ini_autosave_flags_basic` car ce test attend le global `ini_file` après `ScriptEngine::new()` sans bootstrap. Le test VFS valide la fin de `_construct` avec ses services de test; il ne valide pas le démarrage ordinaire.

## Nouvelle partie : ComboBox et diagnostic du 18 décembre 2026

Une première implémentation intégrée de `InitComboBox` permet au constructeur stock de franchir la ligne 619 ; elle couvre données, sélection, rendu, clavier, souris, défilement et callback, mais reste partielle pour les options, couleurs, polices, retour d'objet de `AddItem` et fidélité visuelle. Le constructeur s'arrête ensuite à la ligne 626 : l'import de `utils_ui` échoue car `utils_item.script:326` utilise `clsid.wpn_auto_shotgun_s`, absent des enregistrements du fork. La résolution doit s'appuyer sur sa définition réelle, sans inventer d'identifiant.

La suite `cargo test -p xray-script -p xray-engine --no-fail-fast -j 1` réussit avec l'installation Anomaly configurée : 108 réussis, 7 ignorés, code 0. La sonde explicitement exécutée sur l'archive `all.spawn` réussit séparément ; elle vérifie la lecture et l'analyse, pas la création de session ni d'entités. Le chargement de `l01_escape` par Nouvelle partie et la validation visuelle n'ont pas été réalisés. Voir `docs/RAPPORT_NOUVELLE_PARTIE_20261218.md` pour les détails, sauvegardes et limites.

Builds debug et release du binaire `xray-engine` : code 0 ; fichiers produits vérifiés. Aucune capture ni validation visuelle dans cette reprise.

## Factory client et fusil automatique — reprise du 18 décembre 2026

Le script original `scripts/class_registrator.script:88` enregistre `CWeaponAutomaticShotgun`, `se_item.se_weapon_automatic_shotgun`, `WP_ASHTG` et `wpn_auto_shotgun_s`. `TEXT2CLSID` (`src/xrCore/clsid.cpp` et `clsid.h`) convertit les huit octets de `WP_ASHTG` en `0x57505f4153485447` ; cette valeur est le CLASS_ID, pas l'entier exposé à Lua. `object_factory_script.cpp` publie pour Lua l'index de l'entrée après tri des CLASS_ID. Cet index dépend donc de tous les enregistrements réussis. Les classes C++ `CWeaponAutomaticShotgun` et `CSE_ALifeItemWeaponAutoShotGun` existent dans les sources, mais leurs créateurs ne sont pas raccordés au runtime Rust. La sonde stock rapporte `Cannot register class CWeaponAutomaticShotgun` ; le registre n'ajoute pas `WP_ASHTG`. La présence du créateur serveur n'a pas encore été démontrée dans la VM, car la résolution s'arrête au client manquant. Aucune valeur Lua artificielle n'a été ajoutée.

Correction intégrée à `crates/xray-script/build.rs` : `CObjectFactory::register_classes` retourne pour le client avant le bloc serveur dédié ; la génération reproduit désormais ce retour. Elle ne publie plus les 31 entrées du bloc dédié et contient 151 entrées natives client. Les indices publiés changent en conséquence ; la table reste incomplète tant que les vrais créateurs scriptés ne peuvent pas être enregistrés. La vérification des doublons demeure active. Le test stock vérifie l'enregistrement original, le CLASS_ID, l'absence de collision et le diagnostic des créateurs manquants.

Après cette correction, le constructeur atteint toujours `ui_mm_faction_select.script:626`, mais `utils_item.script` échoue maintenant dès la ligne 320 (`clsid.wpn_pm_s`), également fourni par un enregistrement scripté dont les créateurs ne sont pas disponibles. Le diagnostic précédent à la ligne 326 était masqué par l'inclusion incorrecte des entrées dédiées. `utils_item` et `utils_ui` ne se chargent pas encore ; aucun écran complet ou session n'est validé. La sonde stock constate 73 diagnostics de classes manquantes et une seule classe scriptée enregistrée. Le travail restant exige le port des créateurs et de leurs dépendances réelles, pas seulement la publication des noms.

Tests : `cargo test -p xray-script -p xray-engine --no-fail-fast -j 1`, ressources Anomaly configurées : 108 réussis, 7 ignorés, code 0. `cargo build -p xray-engine --bin xray-engine -j 1` : code 0. La release et une validation graphique n'ont pas été réexécutées pour cette modification. Sauvegarde : `backups/factory_client_20261218`.

## Factory : validation atomique des enregistrements — 18 décembre 2026

Le proxy refuse maintenant les identifiants invalides et les collisions de CLASS_ID ou de nom avant d'ajouter une entrée, en libérant les références Lua provisoires après refus. Le test vérifie les refus et la réutilisation du créateur retenu. La suite `cargo test -p xray-script -p xray-engine --no-fail-fast -j 1` réussit avec les ressources stock : 108 réussis, 7 ignorés, code 0. Le build debug a réussi.

Aucun créateur d'arme n'a été ajouté : `wpn_pm_s`, `utils_item`, `utils_ui` et le constructeur de faction restent bloqués. Le port nécessite les objets clients et serveurs vivants, leur adoption et les registres ALife, au-delà des structures sérialisées et du contrôleur HUD existants. L'inventaire ciblé et les limites sont dans `docs/RAPPORT_FACTORY_OBJETS_20261218.md`. Sauvegarde : `backups/factory_lifecycle_20261218`. Aucune validation visuelle n'a été effectuée.

Builds debug et release `cargo build -p xray-engine --bin xray-engine` : code 0 ; exécutables vérifiés dans `crates/target/debug` et `crates/target/release`. Aucun lancement graphique dans cette reprise.

## Registre vivant : préparation d'une arme — 18 décembre 2026

`AlifeManager::register_entity` refuse les collisions d'identité et de story ID avant mutation et est utilisé par le chargement `level.spawn`. La suppression et réinscription sont couvertes par une fixture ; `insert_entity` conserve sa sémantique de remplacement pour les chemins existants. Suite `cargo test -p xray-script -p xray-engine --no-fail-fast -j 1` avec les ressources stock : 109 réussis, 7 ignorés, code 0. Builds debug et release du binaire `xray-engine` : code 0, exécutables vérifiés.

Aucun créateur d'arme ni adoption client/serveur n'a été raccordé. `wpn_pm_s`, `utils_item` et `utils_ui` restent bloqués ; aucune instance d'arme issue de la Factory et aucune validation visuelle n'ont été obtenues. Voir `docs/RAPPORT_ARME_PM_20261218.md`. Sauvegarde : `backups/weapon_lifecycle_20261218`.

## First playable : sprint Factory, inventaire et archive ALife

L'activation du menu utilise maintenant l'objet renvoyé par `_construct`. L'hydratation de l'inventaire efface les anciens objets quand l'acteur n'en possède plus et garde les types inconnus possibles d'addons. `AlifeManager` peut charger `all.spawn` et calculer ses racines, sans encore initialiser de session ou d'entités. Les classes d'armes restent absentes et `utils_item` bloque toujours le parcours Nouvelle partie.

La suite groupée avec Anomaly a réussi : 111 tests, 7 ignorés, avant un dernier ajustement de l'inventaire vérifié séparément par test ciblé. La sonde explicite sur l'archive stock a réussi. Les builds debug et release du binaire `xray-engine` ont terminé avec code 0 ; exécutables vérifiés. Aucune validation visuelle ni en jeu. Voir `docs/RAPPORT_FIRST_PLAYABLE_SPRINT_20261218.md` pour les sauvegardes, la portée, l'étude FFI et le point de reprise.
