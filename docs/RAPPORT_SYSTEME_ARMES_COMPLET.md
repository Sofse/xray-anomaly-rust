# Système d'armes d'Anomaly 1.5.2 solo

État du 19 décembre 2026. **Portage en cours. Aucune section n'est certifiée entièrement fonctionnelle.** Les tests de session chargent les archives installées via le VFS. Leurs écritures passent par un répertoire temporaire. La sauvegarde préalable des sources se trouve dans `backups/armes_20261218_220635`. Le moteur audio a sa propre sauvegarde dans `backups/armes_audio_20261219_020729`. Deux sauvegardes supplémentaires précèdent les travaux sur les effets et les objets lancés, `backups/armes_particules_20261219_022605` et `backups/armes_boulons_20261219_030925`. Les travaux sur la dynamo et son alimentation ont été précédés par `backups/armes_utilitaires_20261219_031800`. Les sources avant intégration des affûts sont dans `backups/armes_affuts_20261219_032206`.

## Suivi du jalon Release

L'essai Release en fenêtre visible couvre désormais le lancement à la souris depuis le menu original jusqu'au Cordon, l'écriture F5 et la fermeture du processus. Le parcours du Fort s'appuie sur le test de reprise en deux processus avec les ressources stock, réexécuté pour ce jalon. Le déplacement et le tir au PM observés précédemment gardent leur portée initiale. La campagne des 532 armes conserve ses résultats historiques. [Validation Release](RELEASE_PLAYABLE_VALIDATION.md)

## Campagne finale des 532 armes — résultat de reprise

La dernière exécution retrouvée est `crates/target/armes-matrix7.log` (19 décembre, 03:30). Elle utilise les archives originales Anomaly par VFS. **532 armes examinées, 532 testées, 532 réussites, 0 échec final.** La campagne a contrôlé 4 245 couples arme–munition, 213 charges secondaires, 395 montages natifs et 281 optiques installées par changement de section. Les assertions internes valident aussi 1 035 sélections de mode.

Pour chaque arme, la matrice crée et enregistre l'objet, vérifie le mode initial, parcourt les modes configurés et tire, exerce les munitions listées, refuse une munition incompatible sans consommer la boîte, et refuse un silencieux incompatible sans modifier les drapeaux ni retirer l'objet. Elle monte et retire les accessoires compatibles présents dans la configuration. Les optiques scriptées sont testées séparément. Le test vérifie les incidents de tir à vide et l'état des chargeurs. **Aucune arme n'échoue dans le résultat final**; la liste des armes en échec final est donc vide.

Deux exécutions antérieures ont échoué pendant la correction du harnais et restent consignées. `armes-matrix5.log` signale `wpn_9a91` : le test attendait l'index zéro alors que le C++ démarre au dernier mode configuré. Le C++ `CWeaponMagazined::Load` dans `src/xrGame/WeaponMagazined.cpp` établit `m_iCurFireMode = ModesCount - 1`; le test a été corrigé pour parcourir les modes depuis cet index. `armes-matrix6.log` s'arrête pendant la préparation de la fourniture `ammo_vog-25` (`invalid loadout`) avant une assertion de comportement d'arme. Ce journal ne nomme pas la section d'arme parente; aucune attribution plus précise n'est démontrable. La campagne suivante a passé tous les 4 245 couples et toutes les 532 sections. Ces erreurs de harnais ne sont pas comptées comme des échecs d'arme, mais ne sont pas omises de l'historique.

### Persistance à froid par arme

Le nouveau test d'intégration `stock_all_weapon_states_restart` dans `crates/xray-engine/tests/world_items.rs` lance un processus de sauvegarde puis un second processus de restauration. Il crée les 532 sections depuis `system.ltx` original, charge un round du premier type configuré, applique une condition de 0,625 par l'API Lua stock `set_condition`, écrit une paire `.scop` / `.scoc`, puis vérifie après redémarrage l'identité, la section, le mode de tir, les cartouches chargées et leur type, les accessoires, le mode et l'alimentation du lanceur, la capacité, la condition, les registres serveur/client et la propriété inventaire. **Les 532 états reviennent correctement**; l'archive compagnon a restauré 533 objets d'inventaire au total, dont le PM de départ.

Commande utilisée depuis `crates` :

```powershell
$env:XRAY_ANOMALY_ROOT='D:\Anomaly'
cargo test -p xray-engine --test world_items stock_all_weapon_states_restart -- --ignored --exact --nocapture --test-threads=1
```

Résultat : deux phases terminées, le processus de sauvegarde a écrit les 532 armes et le nouveau processus a rétabli les 532 sans échec. La sortie complète est conservée dans `crates/target/armes-state-restart-final.log`. La reprise existante `stock_world_items_restart` ajoute un contrôle d'état modifié (munition, condition, amélioration, accessoires et mode d'une arme) et un changement de niveau; elle a conservé 478 objets dans le processus de jeu. La nouvelle campagne à 532 ne prouve pas chaque combinaison de chargeur et d'accessoire à froid; les combinaisons de munitions et accessoires sont couvertes en session par la matrice précédente.

### Niveau de preuve

| Niveau | Résultat observé |
|---|---|
| **Implémenté** | Création et registre des sections, tir, alimentation, modes et accessoires dans le port Rust; le travail de cette reprise a ajouté le test de persistance et n'a changé aucun comportement de jeu. |
| **Intégré** | Les essais montent les archives, scripts et configurations Anomaly originales dans le moteur via le VFS. La reprise sauvegarde les objets dans les deux fichiers natifs `.scop` et `.scoc`. |
| **Testé** | Campagne finale : 532/532. Reprise à froid : 532/532. Les essais ciblés précédents couvrent combat, effets, boulons, utilitaires, affûts, reprise F5 et transition. |
| **Comparé au C++** | Index de mode initial et séquence de changement comparés à `CWeaponMagazined::Load` / `UpdateFireMode`; modes et condition sérialisés dans l'état ALife et dans les données de sauvegarde. |
| **Validé en jeu** | Non pour la campagne complète. La fenêtre DX12 des effets était masquée; une ancienne session visible n'a observé que le PM et son compteur. Aucune arme n'est certifiée complète. |

Les compilations debug (`crates/target/armes-dbg5.log`) et release (`crates/target/armes-rel5.log`) ont réussi sur le code moteur. Le changement de cette reprise ne touche que le test d'intégration, recompilé avec succès en profil debug pendant son exécution.

## Vérification ciblée du moteur en session

Les deux campagnes de 532 sections restent acquises. La revue a porté sur les chemins HUD et audio du moteur Rust et sur les fonctions correspondantes de `WeaponMagazined.cpp` dans le dossier C++ de référence.

1. **Rechargement et interruption.** Le Rust transfère le contenu à la fin de la phase. La référence distingue aussi le transfert déclenché par un marqueur d’animation et le désenrayage seul. Les tests de combat couvrent l’interruption d’un chargement par cartouche et le désenrayage. Le transfert au marqueur et les interruptions autour de ce marqueur restent ouverts.
2. **Animations.** Les sélections sortie, rangement, tir visé et rechargement vide disposent déjà de chemins HUD. La sélection Rust ne couvre pas toutes les variantes observées dans la référence, notamment les clips de dernière cartouche et certaines transitions de visée. L’essai DX12 ne mesure pas la qualité de ces transitions.
3. **Sons.** Le résolveur Rust reconnaît désormais les noms de couches entre guillemets. Une définition sans échantillon ne masque plus le son de repli prévu pour un rechargement à vide. Le test unitaire vérifie aussi la conservation du volume et du délai configurés. L’écoute en fenêtre visible reste à vérifier.

Les huit tests unitaires de combat et le nouveau test audio passent. Le contrôle automatisé `stock_fort_dx12_inventory_and_hud` a également réussi en 75,31 s sur le build précédent. Il vérifie le ramassage et l’équipement du Fort, la visée 1P29 et la soumission DX12 des effets après un tir. Le compteur a atteint 18 instances texturées. Le test utilise une fenêtre masquée et des entrées injectées. Sauvegardes des trois fichiers modifiés dans `backups/weapon_runtime_review_20261219`.

## Transfert au marqueur de rechargement

Le contrôleur HUD lit le premier marqueur `reload` applicable dans la définition OMF du clip de rechargement à chargeur. Il tient compte de la vitesse de lecture et du filtre `motion_mark_reload`. Sans marqueur applicable, le transfert reste à la fin de la phase. La sélection du clip reste fixe pendant la phase, même si le chargeur se remplit en cours de lecture.

Le transfert passe par la mise à jour existante du chargeur et de la réserve, puis par `InventoryManager::commit_magazine` dans la même frame. La fin de la phase saute le transfert déjà effectué. Le test unitaire couvre le changement de créneau avant et après le seuil de transfert, ainsi que l’arrivée en fin de clip sans changement de créneau. La validation d’un marqueur depuis une motion installée et la reprise d’une sauvegarde prise précisément de part et d’autre de ce seuil restent ouvertes.

Fichiers Rust modifiés dans `crates/xray-engine/src` : `hud_weapon.rs`, `hud_weapon/actions.rs`, `hud_weapon/config.rs` et `hud_weapon/combat_tests.rs`. Les sources et les deux rapports antérieurs sont conservés dans `backups/reload_motion_commit_20261219`.

Les compilations debug et release du binaire passent. Le test du résolveur audio et les trois tests d’intégration de transition passent. La reprise stock `stock_world_items_restart` échoue lors de deux essais avant l’écriture F5. La trace situe l’échec au premier ramassage de `esc_medkit` dans `cycle`. L’objet reste sans propriétaire dans les trois registres alors que le test attend le joueur. La cause et le lien éventuel avec cette modification restent à établir. Cet échec laisse la reprise F5 de ce build sans validation sur ce scénario.

Le contrôle DX12 demandé sur le build courant passe en 74,41 s. Il retrouve le Fort, la visée 1P29 et un pic de 18 instances texturées. Ce contrôle automatisé utilise une fenêtre masquée. Les variantes HUD de dernière cartouche et la lecture effective des sons de l’installation restent à valider.

### Contrôles complémentaires

- **Reprise F5 rétablie.** Le harnais stabilise désormais la capsule sur la géométrie du Cordon avant de viser et d’envoyer E. Le test a repris le ramassage de la trousse, écrit la paire F5, restauré les objets dans un processus distinct et conservé 478 objets lors du passage au Dépotoir (95,33 s). Le scénario distinct de retour des cartouches a également réussi dans les deux processus (66,62 s).
- **Marqueur et clips installés.** Le test d’interruption passe désormais par la résolution de l’alias et d’une définition OMF de test contenant l’intervalle `reload`. La sonde des rechargements tactique et vide de l’AK74, de l’AK74U, du M4A1, du MP5 et du PKM n’a trouvé aucun marqueur de transfert dans les dix clips sélectionnés. Les deux essais exigeant un marqueur installé ont donc échoué. Le test permanent `stock_mp5_reload_clips_without_mark_commit_at_end` vérifie le comportement applicable à deux clips installés, `mp5_reload` et `mp5_reload_empty`, et leur transfert à la fin de la motion. Les dix tests de combat, essai stock inclus, passent.
- **Fichiers.** Cette reprise a modifié `crates/xray-engine/tests/world_items.rs`, `crates/xray-engine/src/hud_weapon/combat_tests.rs` et les deux rapports. Les versions antérieures sont dans `backups/world_pickup_approach_20261219`.

## Variantes HUD et sortie du mixeur

Le HUD choisit le clip de tir avant de décrémenter le chargeur et le conserve pendant le tir. Le choix de dernière cartouche utilise `anm_shot_l` puis, en visée et si la motion est chargée, `anm_shots_aim_l`. En visée à vide le lecteur donne la priorité à `anm_idle_aim_empty`. À défaut de motion chargée pour une variante, les alias ordinaires restent disponibles. La comparaison porte sur la sélection dans `CWeaponMagazined::PlayAnimShoot` et `PlayAnimAim`. Le test stock a chargé sur l’APS `pm_shoot` et `pm_idle_aim` via ces variantes, a fait avancer leur horloge et évalué la pose résultante. Les onze tests de combat passent, dont les deux essais sur ressources installées. Les transitions de visée et les variantes liées aux accessoires restent à vérifier.

Le test audio stock passe par les définitions installées, le VFS, le décodeur Ogg et le mixeur du moteur. Il vérifie le tir AK74 normal (trois couches) et avec silencieux, le rechargement AK74, l’insertion et la fermeture du MP133 ainsi que le tir de l’affût. Chaque cas décode au moins un fichier, programme une voix, produit du PCM non nul et retire ses voix une fois la lecture terminée. Le test du résolveur vérifie séparément le volume et le délai lus dans la configuration. La sortie WASAPI et l’écoute en jeu visible restent à vérifier.

Sur ce build, les binaires debug et release compilent. Les six tests inventaire/PDA et les trois tests de transition coop passent. Le contrôle automatisé DX12 retrouve le Fort, la visée 1P29 et 18 instances texturées en fenêtre masquée (75,93 s). Les deux campagnes des 532 armes restent acquises.

Fichiers modifiés : `hud_weapon.rs`, `hud_weapon/actions.rs`, `hud_weapon/combat_tests.rs` et `hud_weapon/sounds.rs` sous `crates/xray-engine/src`, ainsi que les deux rapports. Les copies précédentes sont dans `backups/hud_clip_selection_20261219`.

### Entrée et sortie de visée

Le lecteur HUD sélectionne les clips de transition chargés selon la direction, l’état de l’alimentation et la présence du lanceur. Les variantes `_w_gl` s’appliquent en mode principal avec lanceur. Les variantes `_g` s’appliquent en mode secondaire. Le chronomètre de la transition utilise la durée et la vitesse de lecture du clip. Une action prioritaire peut interrompre cette transition.

Deux sondes exigeant une paire de clips stock avec lanceur ont échoué. Les configurations installées examinées ne proposaient pas la paire demandée. Le test stock du Groza confirme le retour à la pose stable dans ses deux modes. Un test avec des motions de test confirme la sélection des variantes disponibles, la variante à vide et la fin de la transition. Les treize tests de combat, dont trois sur ressources installées, passent. Les builds debug et release compilent.

Fichiers modifiés : `hud_weapon.rs`, `hud_weapon/actions.rs`, `hud_weapon/config.rs` et `hud_weapon/combat_tests.rs` sous `crates/xray-engine/src`, ainsi que les deux rapports. Copies précédentes dans `backups/hud_aim_transitions_20261219`.

Le contrôle DX12 de ce build a réussi en 83,07 s avec le Fort, la visée 1P29 et un pic de 18 instances texturées. En fenêtre visible, le Cordon et le PM ont été observés avec deux poses distinctes et un compteur successivement à 6/8 puis 5/8. Le contrôle automatisé de la fenêtre a refusé les clics après avoir détecté une entrée utilisateur. Ces observations ne permettent pas d’attribuer le tir à une entrée automatisée ni de valider les clips du lanceur en jeu. La capture de sortie audio a été refusée par l’outil car le modèle ne prend pas en charge l’entrée audio. La preuve audio reste limitée au PCM produit par le mixeur.

## Périmètre et méthode

L'inventaire TSV donne une ligne par section, avec les paramètres hérités de `system.ltx`, la paire client/serveur, le nom Factory, la famille LTX, la capacité, les cartouches, les modes, l'usure, la balistique, les accessoires, les groupes d'améliorations, les ressources et les alias d'animation du HUD. Les noms Factory proviennent de `class_registrator.script` et, pour les paires natives, de `src/xrServerEntities/object_factory_register.cpp`. La colonne `cas_campagne` décrit l'opération testée pour cette ligne. Une référence à une ressource n'en prouve ni le chargement ni le rendu.

Les 749 lignes couvrent le solo, hors sections `mp_*` et missile d'hélicoptère. Les variantes équipées comptent séparément. Les 532 armes à tir se répartissent en 328 `w_rifle` dont les mitrailleuses, 62 `w_smg`, 56 `w_pistol`, 44 `w_sniper`, 39 `w_shotgun` et trois `w_explosive`. Il existe 125 sections distinctes dans leurs listes `ammo_class`. Le catalogue comprend aussi les équipements apparentés, les projectiles auxiliaires et les bases de configuration.

| Sections dans la campagne | Créateurs et comportement exercé |
|---|---|
| 303 WP_AK74, 4 WP_GROZA | CWeaponAK74 et CWeaponGroza, serveur se_weapon_magazined_w_gl. Mode secondaire conditionné par la configuration et le lanceur. |
| 68 WP_LR300, 22 WP_VAL, 27 WP_SVD, 8 WP_SVU | CWeaponLR300, CWeaponVal, CWeaponSVD et CWeaponSVU, serveur se_weapon_magazined. |
| 46 WP_PM, 5 WP_USP45, 3 WP_HPSA | CWeaponPM, CWeaponUSP45 et CWeaponHPSA. Le Fort utilise WP_PM. |
| 31 WP_ASHTG, 12 WP_BM16, 2 WP_RG6 | CWeaponAutomaticShotgun, CWeaponBM16 et CWeaponRG6. Les types des cartouches sont conservés dans l'ordre. M79 et RG-6 utilisent WP_RG6. |
| 1 WP_RPG7 | CWeaponRPG7 et se_weapon_magazined. La charge lit la section rocket_class. |
| 8 WP_KNIFE, 2 WP_BINOC | CWeaponKnife et CWeaponBinoculars. Attaque secondaire ou zoom sans consommation. |
| 142 boîtes | CWeaponAmmo, serveur natif ou se_ammo. Classes AMMO, AMMO_S, S_M209, S_OG7B et S_VOG25. Le relevé inclut les variantes dégradées et les consommables spéciaux. |
| 35 accessoires | 8 CScope, 16 CSilencer, 2 CGrenadeLauncher et 9 CFoodItem listés comme optiques dans addons_table. |
| 2 affûts | W_STMGUN, CWeaponStatMgun et CSE_ALifeStationaryMgun. Création explicite par le scénario, utilisation sans mise en inventaire. |
| 2 utilitaires | `wpn_upd` utilise WP_BINOC sans emplacement ni zoom. `wpn_dynamo_hand` utilise WP_SVD avec le cycle propre à son script. |
| 2 boulons | CBolt et CSE_ALifeItemBolt. Les deux modes de récupération passent par le rappel Lua CBolt__State. |
| 4 grenades à main | CF1 et CRGD5. Classes G_F1, G_F1_S et G_RGD5_S avec CSE_ALifeItemGrenade ou se_item.se_grenade. |
| 14 produits d'entretien | CFoodItem et CSE_ALifeItem. Huiles, solvant, kits et pierres à aiguiser. |

Les quatre sections G_FAKE et G_RPG7 alimentent les paramètres d'explosion. La création complète du couple CExplosiveRocket / CSE_Temporary reste ouverte. La campagne couvre donc au moins une opération sur 743 sections. Les quatre projectiles auxiliaires ne comptent pas dans ce total. `ammo_base` est une base de configuration et `ammo_binoc` a une capacité nulle.

## Utilisation et persistance

| Entrée du port Rust | Action |
|---|---|
| E face à un affût, clic gauche, R, E | Prendre le poste, tirer, recharger, quitter |
| E, inventaire, Suppr | Prendre un objet à portée, équiper ou déposer l'objet sélectionné |
| Clic gauche, clic droit | Tir et visée ou attaques primaire et secondaire au couteau |
| 6, puis clic gauche ou droit | Lancer le boulon équipé à force constante ou modulée |
| G, puis clic gauche ou droit | Sélectionner la grenade équipée, lancer à force constante ou moduler la force par maintien |
| R dans l’inventaire | Appliquer le kit sélectionné à l’arme active. B marque ou désélectionne un produit complémentaire compatible avant R |
| R, Y, V | Recharger ou désenrayer, choisir une autre cartouche disponible, basculer le lance-grenades |
| Touches Windows 0xDB et 0xDD | Mode précédent et suivant dans fire_modes |
| T dans l'inventaire | Installer l'accessoire sélectionné ou retirer un accessoire de l'arme active sélectionnée, dans l'ordre silencieux, optique, lanceur |
| U dans l'inventaire | Décharger l'alimentation active de l'arme sélectionnée |
| F5 | Sauvegarde rapide de session avec les deux fichiers compagnons |

Les raccourcis ajoutés sont des choix d'intégration au port. Le mode, la condition, le type et le nombre de cartouches, les drapeaux et les améliorations passent par les objets ALife et les données STATE/UPDATE. Les armes à canon lisse conservent leurs identifiants de cartouches. Le mode lance-grenades utilise le préfixe WGL et la seconde alimentation. L'inventaire compagnon conserve le placement. Les grenades à main lancées conservent leur identité, leur position, leur vitesse et leur délai restant grâce au bloc versionné `XRTHROW1`. Les autres projectiles et les animations en cours ne sont pas sérialisés.

Les poids suivent `CWeapon::Weight`, `CWeaponMagazinedWGrenade::Weight`, `CCartridge::Weight` et `CEatableItem::Weight`. Chaque alimentation, les cartouches de types différents, les accessoires amovibles et le contenu restant des kits sont comptés. Les optiques par remplacement utilisent la masse de la section enfant.

Une boîte vide est retirée des registres. Le déchargement regroupe les cartouches par section et complète une boîte entamée avant d'en créer d'autres. La limite CWeaponAmmo::net_Spawn s'applique aux modèles historiques d'all.spawn, dont une boîte de 50 pour une capacité de 14. Un dépassement dans une sauvegarde est refusé. Pour les optiques de `item_weapon.script`, le moteur vérifie `parent_section`, `scopes` et la section enfant. Comme dans le script, le remplacement utilise une nouvelle identité serveur. Le créneau équipé est conservé.

## Matrice de validation

« Partiel » désigne uniquement le sous-ensemble décrit. La colonne Jeu exige une observation interactive. Une fenêtre DX12 masquée reste un essai automatique. Une seule session visible a été observée sur la version release antérieure aux modifications du poids, des kits et du recul.

| Fonction | Implémentée | Intégrée au moteur | Automatisée | Ressources originales | Jeu |
|---|---|---|---|---|---|
| Factory, création et retrait des objets de la campagne | Oui | Oui | Oui | Oui | Non |
| Sauvegarde/restauration à froid de l'état des 532 armes | Oui | Oui | Oui | Oui, armes et munitions originales | Non |
| Ramassage, dépôt et changement d'arme | Oui | Oui | Partiel | Fort, AK74u, PM initial | Non |
| Boîtes, transfert, changement de variante, déchargement | Oui | Oui | Partiel | 4 245 couples, Fort, MP133 et Groza | Non |
| Poids des cartouches et des accessoires natifs | Oui | Oui | Oui | Tous les couples et montages testés | Non |
| Affûts et caméra | Partiel | Oui | Oui | Deux sections et état à froid | Non |
| Dynamo et UPD | Partiel | Oui | Oui | Animation résolue, usure et reprise à froid | Non |
| Lancer et récupération des boulons | Partiel | Oui | Oui | bolt et bolt_bullet, trois économies | Non |
| Lancer, temporisation, explosion et fragments | Partiel | Oui | Oui | Quatre sections et reprise en vol de la F1 | Non |
| Affichage de l'arme et du compteur | Oui | Oui | Oui | PM, Fort et optique 1P29 | PM pendant le déplacement et compteur de 5/8 à 0/8 |
| Modes, cadence, usure et incidents | Partiel | Oui | Oui | Partiel | Non |
| Rechargement par cartouche et interruption | Oui | Oui | Oui | Partiel | Non |
| Vol, gravité et impact retardé | Partiel | Oui | Oui | CFORM du Cordon | Non |
| Dégâts sur cible mobile, pénétration, ricochet | Partiel | Partiel | Partiel | Pas de comparaison exhaustive | Non |
| Recul, dispersion, position et visée | Partiel | Oui | Oui | Partiel | Non |
| Lunettes, lanceur et silencieux | Partiel | Oui | Oui | 395 montages natifs, 281 optiques et 213 charges secondaires | Non |
| Améliorations numériques et édition Lua de la condition | Partiel | Oui | Oui | PM | Non |
| Entretien par kit, produit complémentaire et solde | Partiel | Oui | Oui | 14 kits sur cinq familles et reprise à froid du Fort | Non |
| Réparation payante et prérequis économiques | Non | Non | Non | Non | Non |
| Animation, réticule et interface | Partiel | Oui | Oui | AK74, Fort et 1P29 | Non |
| Sons et effets | Partiel | Partiel | Partiel | Trois couches AK74 et quatre F1 décodées | Non |
| Flamme, fumée, douille et éclairage du tir | Partiel | Oui | Oui | Émission des groupes actifs et soumission DX12 sur AK74 | Non |
| Contrôleur PNJ, munitions et tir | Partiel | Interface | Oui | Sections originales, propriétaire de test | Non |
| Choix autonome des actions PNJ | Non | Non | Non | Non | Non |
| Sauvegarde à froid et transition | Partiel | Oui | Oui | Cordon et Dépotoir | Non |

## Écarts et dépendances

- **Création.** La campagne utilise l'attribution explicite de fournitures et les mêmes registres que les objets du monde. Le chargement des racines indépendantes d'all.spawn ne remplace pas l'évaluation des groupes, des probabilités, des marchands et des dotations de toutes les factions.
- **Affûts.** Aucun exemplaire direct des deux sections dans `all.spawn`. Le test appelle `spawn_stationary_weapon` dans le Cordon. La création Rust charge le squelette PKM et la définition incluse par le modèle, récupère les os de tir et de caméra, puis applique les limites de rotation du modèle. La version `STATIONARYMGUN_NEW` de `WeaponStatMgun.cpp` donne une unité par défaut. `IsReloadConsume` renvoie faux en l'absence de rappel. Le second processus vérifie l'identité et le compteur vide des deux postes dans l'état CSE. La génération par quête, les objets Lua de l'affût, la rotation visuelle des os, le placement de l'acteur, les effets de surchauffe et la restauration en poste restent ouverts.
- **Dynamo et UPD.** `bind_dynamo_hand.script` restaure une unité interne quand la dynamo est tenue. Le rappel `OnLButtonDown` quitte la fonction après le son. La branche de recharge de l’UPD est inaccessible dans cette installation. Le port reproduit le cycle sans projectile ni prélèvement sur une boîte. Les notifications à la relâche restent à intégrer. Le second processus retrouve les identités, les conditions, le cycle et l’économie 2 avec une usure à 0,75.
- **Boulons.** Le mode limité détache et rend récupérable le même objet. Le mode illimité crée un projectile temporaire non récupérable. Les boulons lancés sont exclus de la sauvegarde. Le moteur conserve ceux du sac et les dépôts manuels pour préserver les quantités, extension par rapport à `CSE_ALifeItemBolt::can_save`. Les contacts avec les anomalies restent à relier au système des zones.
- **Tir.** Les états lisent les modes, la cadence et l'usure. La commande `wpn_degradation` de `game_difficulties.script` multiplie les deux coûts de tir du joueur et du serveur. Le test du Fort vérifie les valeurs 0,5, 0,75 et 1 de `plugins/difficulty.ltx`. Le profil d'économie est enregistré dans le fichier compagnon. `WeaponMagazined.cpp` et `WeaponDispersion.cpp` servent de référence. Le changement de calibre d'un chargeur entamé rend les cartouches avant l'animation. Les huit variantes de l'Abakan définissent deux premiers tirs à partir de la direction initiale et une cadence de rafale distincte. L'option `cycle_down` est testée séparément, les variantes installées ne la déclarent pas. Les marques exactes de transfert et les interruptions à chaque instant ne sont pas toutes reproduites.
- **Trajectoire.** Le vol utilise des segments temporels, la gravité et la résistance, puis les requêtes BVH et les propriétés de gamemtl. Les références sont `Level_Bullet_Manager.cpp`, `Level_bullet_manager_firetrace.cpp` et `Explosive.cpp`. Les cibles ALife utilisent un volume approché. Les explosions appliquent le souffle et créent les fragments configurés, y compris les risques pour le tireur. La grenade à main utilise la gravité et les contacts CFORM. Les os, les protections, les objets destructibles et les contacts physiques des roquettes et des grenades restent incomplets.
- **Manipulation.** La contribution du joueur suit `Actor_Weapon.cpp` pour la vitesse linéaire, la posture et la visée stabilisée. La vitesse angulaire est déduite des directions successives de la caméra selon `ActorCameras.cpp`. Le recul applique les profils normal et zoom, le coefficient de la munition, l'incrément de rafale, les limites et le retour couplé des deux axes selon `EffectorShot.cpp`. Les options de découplage, d'arrêt du retour et d'inertie, ainsi que l'équivalence perceptive, restent à vérifier.
- **Image et son.** Les animations disponibles passent par les OGF/OMF et leurs alias. Les durées de secours restent utilisées en cas d'absence. Les os des accessoires suivent `UpdateHUDAddonsVisibility`. Les couches de visée viennent de `scopes.xml` et de ses variantes. Le mixeur gère les couches sonores et leurs retards. Les effets proviennent de `particles.xr` et des définitions libres. Le simulateur utilise les contacts CFORM. La sélection des effets tient compte du silencieux et du lanceur. La lumière utilise les paramètres LTX et leur variation selon `ShootingObject.cpp`. Le rendu des particules utilise les passes alpha et additive existantes. La distorsion, l'orientation de certaines particules, les différences de projection entre HUD et monde et l'écoute comparative restent à vérifier ou à compléter.
- **Scripts.** Les effets numériques reconnus sont appliqués par groupe et exclusions. Les conversions non prises en charge sont refusées. `inventory_upgrades.script` dépend encore des interactions avec le technicien. Le port de `item_repair.script` et `utils_item.discharge` vérifie le propriétaire, `repair_only`, les seuils, l'arrondi en pourcentage, le bonus et la consommation de chaque produit. Le complément est limité aux produits d'entretien pris en charge. La fenêtre Lua, les autres matériaux, le bonus lié au succès, les statistiques et les effets sur le joueur restent ouverts.
- **PNJ.** L'archive solo examinée ne contient aucun modèle AI_STL_S. Une entité de test enregistrée dans ALife, avec une section originale, exerce les méthodes de sélection, de rechargement et de tir. La création par les groupes de simulation, le planificateur CAI_Stalker et la sélection autonome ne sont pas validés. Aucune IA de substitution n'a été ajoutée.

## Essais et reproduction

Depuis `crates/xray-engine`, définir `XRAY_ANOMALY_ROOT` et `XRAY_SETTINGS_STOCK_ROOT` sur l'installation originale. Les essais marqués `ignored` sont lancés explicitement.

```powershell
cargo run --example weapon_catalog -- ../../docs/INVENTAIRE_ARMES_ANOMALY.tsv
cargo test --lib combat_tests
cargo test --lib stock_weapon_effects_emit_textured_particles -- --ignored --nocapture
cargo test --lib game_loop::items::stock_tests -- --ignored --test-threads=1 --nocapture
cargo test -p xray-engine --test world_items stock_all_weapon_states_restart -- --ignored --exact --nocapture --test-threads=1
cargo test -p xray-engine --test world_items --test world_alife_integration --test engine_lifecycle -- --ignored --test-threads=1 --nocapture
cargo test -p xray-engine -p xray-script -p xray-audio --no-fail-fast -j 2 -- --test-threads=2
cargo build --bin xray-engine
cargo build --release --bin xray-engine
```

- Les huit essais ciblés de combat passent. Ils contrôlent le délai, la gravité, les dégâts uniques, les rafales, le tir automatique, l'usure, la panne, l'interruption et la dispersion.
- La campagne dédiée des 532 armes passe en totalité après correction de l'index initial. Elle vérifie 1 035 changements/sélections de modes, 4 245 alimentations, les refus d'une munition et d'un silencieux incompatibles pour chaque section, 213 charges secondaires, 395 montages natifs et 281 optiques scriptées. Le résumé final est `crates/target/armes-matrix7.log`; deux échecs transitoires du harnais et leur portée sont décrits plus haut.
- Le test de cycle d'objets passe aussi sur 737 entrées, dont quatre grenades à main et 14 produits d'entretien. Le cas AK74 vérifie séparément une animation résolue et un impact retardé dans le Cordon. Le Groza vérifie les deux alimentations et le retour des cartouches. Le cas PNJ vérifie le délai entre deux tirs et l'absence de fuite dans le sac du joueur.
- Les essais du menu d'origine, de la nouvelle partie, de l'archive et du cycle des objets ont réussi. La dernière reprise F5 a conservé 478 objets entre le Cordon et le Dépotoir, processus 22680 puis 21148. Le test DX12 à 1280 × 720 contrôle le Fort, puis les trois couches du réticule 1P29 et la réapparition de l'arme.

- Les 32 définitions distinctes d'effets du périmètre solo ont été compilées et simulées. Les 31 groupes actifs ont produit des particules texturées. Le groupe `weapons\fake_shells` des SKS est désactivé dans les données et le test vérifie l'absence d'émission. Pour l'AK74, la campagne vérifie les noms de la douille, de la fumée et de la flamme, puis la décroissance de la lumière. Une exécution DX12 en fenêtre masquée a soumis jusqu'à 18 instances texturées après un tir avec la variante 1P29. Le compteur ne prouve pas le placement exact de chaque effet.
- La campagne exhaustive a tiré 4 245 couples arme–munition et 213 charges secondaires. Elle contrôle le débit des boîtes, le poids et le départ du projectile. Les 395 montages natifs et les 281 montages par changement de section vérifient la pose et le retrait. Ces essais ne mesurent pas la précision ni le rendu de chaque combinaison.
- Une seconde sauvegarde à froid a conservé les boîtes de FMJ et PMM du Fort et les cartouches regroupées du MP133. Le Fort a retrouvé sa condition de 95 %, le kit deux utilisations et l'huile une. Le dernier usage retire le produit des registres. Le même essai compare l'état de la F1 en vol, puis sa détonation et les 127 fragments.
- Le test `stock_all_weapon_states_restart` sauvegarde 532 armes avec un round réellement chargé et une condition modifiée par le rappel Lua; le second processus restaure leurs champs serveur/client, leurs identités, les registres et leur présence en inventaire. Il ne valide pas en jeu l'ensemble des modèles.
- La fenêtre DX12 visible à 1 024 × 640 a montré le chargement, le PM, le déplacement dans le Cordon et la diminution du compteur. La session a traité 8 189 images et s'est terminée avec le code 0. Le journal signale une erreur de namespace et 48 commandes rejetées au démarrage du menu. Les clics de lancement et le parcours complet du menu n'ont pas été observés directement. Des déformations du sol restent visibles. Le jalon First Playable demeure ouvert.

## Fichiers

- `crates/xray-engine/src` — `actor.rs`, `alife_manager.rs`, `alife_manager/items.rs`, `alife_manager/npc_weapons.rs`, `game_loop.rs`, `game_loop/items.rs`, `game_loop/mounted.rs`, `game_loop/items/stock_tests.rs`, `game_loop/items/grenades.rs`, `game_loop/items/maintenance.rs`, `input.rs`, `hud_weapon.rs`, `hud_weapon/actions.rs`, `hud_weapon/throwing.rs`, `hud_weapon/sounds.rs`, `hud_weapon/recoil.rs`, `hud_weapon/effects.rs`, `hud_weapon/config.rs`, `hud_weapon/flight.rs`, `hud_weapon/combat_tests.rs`, `render_bridge.rs`, `ui_inventory.rs`, `ui_inventory/items.rs`, `weapon_upgrades.rs`, `lib.rs`.
- `crates/xray-engine/examples/weapon_catalog.rs` et `crates/xray-engine/tests/world_items.rs`.
- `crates/xray-audio/src/manager.rs` et `crates/xray-audio/src/mixer.rs`.
- `crates/xray-script/src/lib.rs`, `crates/xray-script/src/console.rs`, `crates/xray-script/src/item.rs`, `crates/xray-script/native/lua_compat.cpp` et `crates/xray-formats/src/scop.rs`.
- `docs/PORTING_STATUS.md`, `docs/INVENTAIRE_ARMES_ANOMALY.tsv` et ce rapport.
