# X-Ray Monolith — Moteur Rust pour Anomaly

[Attaques sautées](docs/AI_PARITY_IMPLEMENTATION.md#attaques-sautées) · Les chiens, chats et pseudochiens utilisent le graphe du niveau pour leur élan et le contrôleur physique pour le vol et la réception. Les tests du Cordon utilisent les animations et les dégâts d’origine. La vérification en partie reste à faire.

[Décisions de combat](docs/AI_PARITY_IMPLEMENTATION.md#panique-et-repli) · Les stalkers et les mutants utilisent les six tables originales pour évaluer leurs chances face aux menaces visibles. Au Cordon, un flesh fuit, contre-attaque après une blessure et reprend son objectif de groupe.

[Combat des mutants](docs/AI_PARITY_IMPLEMENTATION.md#mutants) · Les mutants privilégient les menaces connues dans leur territoire. Les tests du Cordon vérifient la poursuite, le moment de la frappe, les dégâts et la reprise de l’objectif des groupes de chiens, chats, tushkanos et fleshs.

[Navigation Lua](docs/AI_PARITY_IMPLEMENTATION.md#navigation-lua) · L’hôte résout les sommets et les restrictions propres à chaque PNJ. Les stalkers suivent les ordres Lua sur le graphe orienté, donnent la priorité au combat et reconstruisent le trajet après chargement.

[Bilan de l’IA](docs/AI_PARITY_IMPLEMENTATION.md) · Les PNJ distinguent la perte de vue du dépassement de la portée de détection. La dernière position vue reste fixe pendant le délai configuré. Le test du Cordon exerce cette boucle de combat avec les ressources originales.

La [carte des API Lua](docs/LUA_API_DEPENDENCIES.md) relie les scripts installés aux exports natifs possibles. Les [bindings générés](docs/CPP_RUST_GENERATORS.md) exposent les calculs vectoriels Rust à LuaJIT. Le [test différentiel](docs/CPP_RUST_DIFFERENTIAL_TESTS.md) compare dix cas avec l’en-tête xrCore original.

[English README](README.md) · [Journal des changements](CHANGELOG.md)

Récupération parité (2026-12-21) : les prototypes du bac à sable `ac27fc6` n’ont **pas** été fusionnés en bloc ; voir [`parity/integration/INTEGRATION_REPORT.md`](parity/integration/INTEGRATION_REPORT.md). La branche GitHub `ai-development` contient déjà l’IA stalker/mutant via `npc_combat` et les escouades.

WIP récent sur `ai-development` : persistance mémoire PNJ, liste des sauvegardes pour le menu Lua, bindings pause avec repli sur touches par défaut, et bilan du parcours jouable dans [`docs/RELEASE_PLAYABLE_VALIDATION.md`](docs/RELEASE_PLAYABLE_VALIDATION.md) (observations en fenêtre, sans parité live automatisée).

Le rendu des stalkers et des mutants suit désormais l’orientation utilisée par la navigation et le combat. À son apparition, le joueur devient détectable par l’IA. Le test du Cordon vérifie la poursuite et les dégâts de morsure sans forcer le joueur en ligne. Le résultat visuel reste à confirmer en jeu.

Les scripts Lua originaux peuvent [retrouver un objet client](docs/LIVE_OBJECT_API_IMPLEMENTATION.md) et lire sa position et son vertex de navigation. Les tests sur données installées couvrent la création d’escouade, le déplacement, la suppression d’un objet, la restauration et le changement de niveau. Des écarts subsistent à l’apparition face au C++.

À l’arrivée d’une escouade au Cordon, les scripts Lua d’Anomaly attribuent des postes individuels aux stalkers. En ligne, les gardes rejoignent leur poste sur le graphe du niveau. La sauvegarde conserve le poste et le point de patrouille. À un poste de garde fixe, le stalker se tourne vers le point de regard choisi par le gestionnaire de déplacement Lua d’Anomaly. Les stalkers en ligne utilisent désormais les animations squelettiques installées pour marcher et monter la garde à un poste fixe. Quand un stalker tient son arme en main, le modèle de l’arme suit les os animés pendant la marche et la garde. À un poste fixe, Lua peut aussi demander au garde de porter une arme compatible en bandoulière ou de garder les mains libres sans afficher d’arme. Les gardes à poste fixe changent de direction selon les délais des points de patrouille. La sauvegarde conserve le temps restant. Au Cordon, sur `esc_smart_terrain_5_7`, un membre de l’escouade peut rejoindre sa place au camp et s’asseoir pendant qu’un autre monte la garde. Au camp, le PNJ joue le mouvement prévu pour s’asseoir avant de passer à la pose de repos. La sauvegarde conserve la progression des deux phases. Quand Lua réaffecte un stalker assis, il se relève avant de rejoindre sa nouvelle destination. Une sauvegarde en cours de mouvement conserve sa pose et son nouvel ordre. Sur les patrouilles à plusieurs points du Cordon, les stalkers peuvent s’arrêter, regarder une cible choisie par Lua puis reprendre leur trajet. Le rechargement conserve le point de passage et la durée restante.

Au Cordon, les escouades conservent leur heure d’arrivée après rechargement, même si Lua a accepté un sommet voisin. Les groupes qui attendent une destination libre gardent aussi la date de leur prochaine tentative. Au Cordon, les mutants en ligne se dispersent autour de leur repaire et marchent entre des points individuels choisis dans les rayons définis par Lua. La sauvegarde conserve la destination et le temps de repos de chaque membre. Les chiens peuvent ralentir pour renifler sur les trajets courts autour du repaire. Le rechargement conserve l’allure et le nombre de trajets restants dans la séquence. Les mutants blessés utilisent la vitesse et l’animation de marche prévues pour leur espèce.

Les stalkers armés utilisent les animations de visée, de tir et de rechargement de leur arme. Le recul commence quand le tir consomme une cartouche.

Les nouveaux stalkers du Cordon reçoivent leur identité, leur faction, leur modèle, leur rang, leur réputation et leur argent à partir des profils installés. Ils conservent ces valeurs après rechargement. Le script Lua d’Anomaly choisit leur équipement. La sauvegarde conserve le propriétaire, les munitions et les accessoires de chaque objet.

Au Cordon, l’hôte utilise les scripts Lua d’Anomaly pour créer des groupes de stalkers, de bandits et de mutants. En ligne, les membres suivent les liens de `level.ai`. La sauvegarde conserve les délais de réapparition et l’origine de chaque groupe.

L’API Rust d’ALife permet de créer une escouade, d’y inscrire des membres vivants et de fixer une destination avec `order_squad_travel`. En ligne, le groupe suit son chef. Hors ligne, il se déplace entre les sommets d’un même niveau de `game.graph`. La sauvegarde conserve sa position, sa destination et sa vitesse. La commande `cargo test --manifest-path crates/Cargo.toml -p xray-engine --test world_alife_integration squad_lifecycle` reproduit le scénario synthétique à deux membres. Le [scénario ALife du Cordon](docs/RAPPORT_ALIFE_LUA_TASKS.md) utilise les scripts Lua d’Anomaly pour choisir parmi 21 Smart Terrains et restaure la réservation après redémarrage du moteur.

Portage expérimental du moteur X-Ray Monolith pour Windows, avec DirectX 12, audio spatial WASAPI et lecture des archives Anomaly par VFS. Le parcours solo vise une installation locale d’Anomaly 1.5.2, qui fournit les scripts et ressources du jeu.

## Fonctionnalités

- LuaJIT 2.0.4 et Luabind, scripts et interfaces chargés par VFS, menu Lua d’origine expérimental avec `--original-menu` et sauvegarde des INI inscriptibles.
- Création de l’acteur et suivi des objets côté client et serveur, équipement, ramassage, dépôt, sauvegarde rapide F5 en `.scop` et `.scoc` et reprise sur les parcours testés.
- Gestion du HUD et des armes à partir des définitions du jeu, avec munitions, accessoires, modes de tir, rechargement, animations et couches audio. Les armes spéciales et objets lancés ont une prise en charge partielle.
- Sessions réseau directes et synchronisation des changements de niveau. Le détail des transports figure dans le [README anglais](README.md#native-p2p-co-op-multiplayer).

## Compilation et lancement

Utiliser Windows x64, Rust stable pour `x86_64-pc-windows-msvc`, les outils C++ x64 de Visual Studio Build Tools et le SDK Windows. Le rendu nécessite un GPU DirectX 12 compatible Shader Model 6.6 et `dxc.exe` avec ses DLL. Le moteur recherche DXC via le SDK, `PATH` ou `DXC_PATH`.

Depuis la racine du dépôt, adapter `D:\Anomaly` au chemin de l’installation locale.

```powershell
cargo build --release --locked --manifest-path crates/Cargo.toml -p xray-engine --bin xray-engine
.\crates\target\release\xray-engine.exe --headless --max-frames 60
.\crates\target\release\xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx --original-menu
.\crates\target\release\xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level l01_escape
```

`E` ramasse l’objet visé. `Tab` ou `I` ouvre l’inventaire et `Suppr` dépose l’objet sélectionné. `F5` écrit `quicksave.scop` et son compagnon `quicksave.scoc` dans le dossier `savedgames` de l’appdata configuré.

## Vérification

```powershell
cargo check --locked --manifest-path crates/Cargo.toml --workspace --all-targets
cargo test --locked --manifest-path crates/Cargo.toml --workspace --no-fail-fast
```

Les sondes qui utilisent Anomaly demandent `XRAY_ANOMALY_ROOT`. Certains scénarios doivent également être sélectionnés avec `--ignored`. Les résultats, commandes et limites figurent dans le [suivi du portage](docs/PORTING_STATUS.md) et le [rapport armes et munitions](docs/RAPPORT_SYSTEME_ARMES_COMPLET.md).

## Limites et provenance

Les exports Lua, les écrans secondaires, la simulation des PNJ, les quêtes et la validation interactive de bout en bout restent partiels. La parité du rendu, du son et des classes d’armes spéciales reste à vérifier. Le CLI assure les sessions directes. STUN et le relais XRRL restent disponibles au niveau de la bibliothèque.

Les escouades en ligne conservent leur réservation pendant le combat. Le [test du Cordon](docs/RAPPORT_NPC_COMBAT_AI.md) vérifie la poursuite, la morsure et la reprise du trajet Lua. Les stalkers utilisent les armes et les munitions déjà en leur possession. L’équipement automatique depuis les profils XML reste à intégrer.

Voir les [conditions de redistribution non commerciale de GSC Game World](License.txt), les [crédits des dépendances natives](docs/LUA_RUNTIME.md#source-provenance-and-notices) et le [guide d’architecture](docs/ARCHITECTURE.md).
