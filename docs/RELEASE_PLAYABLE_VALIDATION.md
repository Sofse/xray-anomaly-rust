# Validation du parcours jouable en Release

**Jalon ouvert.** Le menu original a permis de démarrer une partie au Cordon, d'écrire une sauvegarde F5, de quitter proprement et de reprendre une sauvegarde depuis **Last save** dans un nouveau processus. La reprise a affiché le Fort équipé. Le menu Chargement a été exercé par des tests avec les ressources stock et attend une observation en fenêtre visible. Les Options restent bloquées sur `InitKeyBinding`.

## Périmètre

Validation dans `xray-anomaly-rust-publish`, branche `ai-development`, avec l'installation Anomaly 1.5.2 et le code C++ local comme références. Le travail sur le combat des PNJ et les escouades était déjà présent dans le répertoire de travail. Le menu et les modèles proviennent du VFS de l'installation. La session visible a utilisé un profil temporaire distinct pour les sauvegardes et les préférences.

## Parcours en fenêtre visible

| Étape | Observation |
| --- | --- |
| Démarrage Release sous DX12 | Menu original affiché à 1 024 × 640. Le journal de bootstrap compte zéro erreur de namespace et 48 commandes de profil rejetées. |
| Création de partie | Clic sur **New game**, réglages affichés avec le personnage **Stalker**, puis clic sur **Start** avec les choix proposés. L'écran de chargement stock a affiché le Cordon. |
| Arrivée | Le Cordon a été synchronisé au GPU. La vue à la première personne, les mains, le PM et le HUD étaient visibles. La description de faction débordait de son panneau et affichait des balises de couleur littérales. |
| Sauvegarde et sortie | F5 a écrit `quicksave.scop` et `quicksave.scoc`. Le menu de pause a ouvert la confirmation **Exit to Windows**, puis le processus a quitté avec le code 0. |
| Reprise depuis le menu | Une nouvelle Release a utilisé un profil avec deux copies de sauvegarde. La plus récente, `fort_validation`, provenait du test stock de reprise. Après la sélection à la souris puis Entrée sur **Last save**, le journal a confirmé le Cordon, neuf entrées d'inventaire au chargement du compagnon SCOC et la synchronisation GPU. |
| Acteur et objets restaurés | La fenêtre a affiché le Fort équipé, le compteur à 0/12, le bandage au sol avec son invite de ramassage et le fusil déposé. L'inventaire a présenté les emplacements et les objets de la sauvegarde. Sur la partie neuve déjà démarrée dans la Release corrigée, le joueur se trouvait à l'intérieur du bâtiment du village. Le test stock compare exactement la position initiale au LTX et les coordonnées restaurées au SCOP. |
| Combat et Fort | Le déplacement et le tir au PM sont déjà documentés dans le rapport d'armes. Le ramassage et l'équipement du Fort sont testés avec les ressources stock. Le trajet, le ramassage, l'équipement et le tir avec le Fort dans une même fenêtre restent à observer. |

Les observations ont été effectuées en pilotant la fenêtre Windows. La revue automatique a refusé la fermeture de la première fenêtre par crainte de perdre une progression non sauvegardée. La reprise a donc utilisé une autre instance et des copies de sauvegarde. Le contrôle Windows a ensuite été arrêté avec Échap. Les derniers changements des dialogues ont été vérifiés en DX12 masqué. Aucune validation manuelle des dialogues par l'utilisateur n'a été observée.

## Écrans secondaires et terrain

- **Chargement.** `InitWindow` configure le contrôle existant depuis le XML stock. La liste lit les sauvegardes via le VFS, présente leur date de modification, gère sélection et défilement, et lit le niveau, la santé et l'heure dans le SCOP. Le test utilise le vrai dialogue, déclenche ses événements de souris et vérifie la commande de chargement, le retour au menu et la suppression d'une sauvegarde de test dans le répertoire configuré. Le chargement déclenché depuis le dialogue ferme le menu Lua à la fin de la reprise.
- **Options.** `InitFrameLine` crée le contrôle orienté et transmet ses textures de bord et de fond au rendu DX12. Un test DX12 masqué isole et soumet le cadre extrait de `ui_options.xml`. Le dialogue avance jusqu'à `InitKeyBinding` dans `ui_options.script:2497`. Le contrôle stock doit encore lire la table des commandes, éditer les deux raccourcis de chaque action et raccorder la validation, l'annulation et le routage des touches moteur. Son absence bloque toujours l'ouverture d'Options.
- **Placement et terrain.** Le port conserve la position serveur au lieu de choisir une surface depuis le ciel. Après le placement, la capsule reprend les contacts avec le niveau. La reprise à froid vérifie aussi la santé et la transition vers le Dépotoir. Le diagnostic des ressources couvre la résolution VFS et le décodage DDS. La comparaison de la déformation historique depuis un point de vue commun aux deux moteurs reste ouverte.

## Persistance et intégration

Le test `stock_world_items_restart` effectue la sauvegarde F5 puis démarre un second processus sur le Cordon. Il retrouve le Fort dans l'emplacement pistolet avec un chargeur vide de 12 places, le PM, l'AK-74U, les munitions et accessoires contrôlés, la trousse entamée et le bandage au sol à sa position enregistrée. Les identifiants serveur des objets témoins correspondent entre les deux processus. Le changement de niveau vers le Dépotoir conserve 478 objets. Cette vérification couvre les identifiants ALife persistants et le test de transition couvre l'annulation réseau. Les identifiants de transport d'une nouvelle connexion après redémarrage restent hors de cette preuve.

La sonde Anomaly charge `sim_squad_scripted` avec `cse_alife_online_offline_group`. Le test `stock_factory_squad_is_registered_in_alife_and_released_in_lua` couvre la création explicite depuis Lua, la publication dans ALife et `sim_board`, le retour arrière après un hook défaillant et la gestion des membres. Le peuplement automatique, la restauration Lua du groupe et la bascule complète en ligne et hors ligne restent ouverts. La feuille de route et les sections historiques qui citaient la classe manquante décrivent des états antérieurs.

## Vérifications

| Contrôle | Portée |
| --- | --- |
| `anomaly_bootstrap_probe` | Sonde Lua avec les ressources stock. Le test ajouté exerce `Size`, `GetAt` et le tri par date avec deux fichiers isolés. |
| `engine_lifecycle` | 18 tests réussis, dont le menu Lua en DX12 masqué. Le test ciblé du Chargement et de FrameLine passe aussi après ajout du double clic. |
| `actor_origin`, `level_transition_coop_integration` et `world_alife_integration` | Tests automatisés de placement, de chargement, de transition, de restauration et d'annulation. |
| `stock_world_items_restart` | Test Anomaly en deux processus. La campagne des 532 armes n'a pas été relancée. |
| `live_level_diagnostics` | Diagnostic automatisé des textures du Cordon, sans comparaison visuelle pixel à pixel. |
| `hud_weapon_combat_integration`, `render_physics_pipeline` et `ui_inventory_pda_integration` | Neuf tests réussis pour le combat, le rendu et la physique, l'inventaire et le PDA. |

Les compilations Debug et Release réussissent après les corrections d'interface. La Release finale se trouve dans `crates/target/x86_64-pc-windows-msvc/release/xray-engine.exe`. La cible explicite a permis de construire à côté du binaire verrouillé par la fenêtre de validation. Les contrôles visibles de Last save ont précédé les dernières modifications de Chargement et d'Options.

Le jalon et sa publication restent ouverts tant que les écarts ci-dessus empêchent de valider le parcours demandé. La branche locale contient aussi les modifications préexistantes sur les PNJ.

[État du portage](PORTING_STATUS.md) · [Rapport armes](RAPPORT_SYSTEME_ARMES_COMPLET.md) · [Rapport IA](RAPPORT_NPC_COMBAT_AI.md) · [Feuille de route](ROADMAP_PRIORITES_STRATEGIQUES.md)
