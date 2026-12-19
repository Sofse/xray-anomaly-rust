# Anomaly 1.5.2 Lua bootstrap: parity status

## Résultat de la sonde initiale

Cette page documente la première sonde et les écarts constatés à cette étape. La [fiche de reprise](PORTING_STATUS.md) suit les travaux ultérieurs sur le menu, l’acteur et la nouvelle partie. La VM atteint la fin des scripts communs. Les 73 diagnostics correspondent à 72 noms de classes clientes manquantes et à un créateur serveur dont l'import échoue. La classe du menu est enregistrée, sa construction s'arrête sur InitMMShniaga.

La version 1.5.2 est la référence demandée. Le dépôt ne contient pas de preuve exécutable de la version de l’installation montée; la version de l’install doit être confirmée par ses métadonnées si un test reproductible de release est requis.

## Ordre vérifié dans le moteur C++

1. `CScriptStorage::reinit` (`src/xrServerEntities/script_storage.cpp`) crée l’état LuaJIT, ouvre les bibliothèques correspondant au build, appelle `luaopen_lua_extensions`, puis retire certaines fonctions dangereuses de `os` / `io` avec `disable_os_funcs`.
2. `CScriptEngine::init` (`src/xrServerEntities/script_engine.cpp`) appelle `luabind::open`, `setup_callbacks`, `export_classes`, puis `setup_auto_load`.
3. Le moteur charge `_G` via `process_file_if_exists` / `load_file_into_namespace`.
4. `register_script_classes` lit `common.class_registrators` dans `configs/script.ltx` et appelle les fonctions configurées.
5. `object_factory().register_script()` (`src/xrServerEntities/object_factory_script.cpp`) expose l’énumération `clsid` et la table `clsid_table` à partir des entrées réellement enregistrées.
6. `load_common_scripts` charge chaque entrée de `common.script`, puis appelle son éventuelle fonction `<nom>_initialize`.

Les exports du jeu sont enregistrés par `export_classes` (`src/xrServerEntities/script_engine_export.cpp`). Le fichier appelle explicitement les registrateurs de vecteurs, INI, console, `CLevel`, objets, ALife, inventaire, physique, UI et gameplay. `command_line` et `game.CTime` proviennent notamment de `CLevel::script_register` dans `src/xrGame/level_script.cpp`; `editor` et les globals d’utilitaires viennent de `CScriptEngine::script_register` dans `src/xrServerEntities/script_engine_script.cpp`.

## État de l’implémentation Rust

| Étape | État observé | Limite |
| --- | --- | --- |
| LuaJIT 2.0.4 et bibliothèques standard | Actif | Build natif Windows MSVC pour le LuaJIT fourni dans le dépôt. |
| `lua_extensions`, `lfs`, `marshal` | Ouverts par le shim `native/lua_compat.cpp` | Debugger, sockets et options de debug ne sont pas initialisés comme dans tous les builds C++. |
| Luabind et `setup_callbacks` | Luabind ouvert; callbacks d’erreur, de cast, de `pcall` et panic enregistrés par le shim | Le traitement des erreurs n’est pas encore identique aux callbacks C++ qui appellent `Debug.fatal`, impriment la stack X-Ray et consultent l’état du debugger. |
| Globals de base | `command_line`, `editor` et horloge de jeu disponible avant `_G` | Ce sont des adaptations du host Rust, pas l’ensemble de `CScriptEngine::script_register` / `CLevel::script_register`. |
| `vector` | Les opérations et champs nécessaires à l’exécution initiale de `_G` sont disponibles | Ce n’est pas la surface complète de `CScriptFvector::script_register` (`src/xrServerEntities/script_fvector_script.cpp`). |
| Console | L’appel réel `get_console():execute("r__clear_models_on_unload 0")` modifie le réglage de cache rendu Rust | Le proxy ne fournit pas la surface complète de `CConsole` ni les autres commandes enregistrées par le moteur. |
| INI système | Les lectures requises par `_G` sont reliées au LTX chargé depuis le VFS | Pas encore la classe complète `CScriptIniFile` ni toutes les mutations/cache du moteur C++. |
| Auto-loader et espaces de noms | Scripts originaux chargés depuis le VFS avec les headers configurés | Pas tous les détails de résolution, reload, unlocalizers, stack policy et callbacks de `CScriptStorage`. |
| Registrateurs de classes et factory | Ordre C++ suivi; inventaire de 182 classes natives généré à partir de `object_factory_register.cpp` et des macros CLSID | La plupart des userdata natifs nécessaires ne sont pas encore exportés. Les classes manquantes sont journalisées et ignorées comme dans le chemin de diagnostic C++. |
| Scripts communs | `common.script` est lu et parcouru; l’installation a `_G` comme script commun | Les scripts gameplay qui demandent des objets natifs ne sont pas encore compatibles. |

Les proxies `game.CTime`, `vector`, console et factory dans `native/lua_compat.cpp` restent des adaptateurs étroits. `CTime` reprend l’arithmétique calendaire de `src/xrGame/date_time.cpp` utilisée par la sérialisation de `_G`, mais `dateToString` / `timeToString` et toute la classe `xrTime` n’ont pas été reproduits. Aucun de ces proxies ne prouve une parité gameplay générale.

## Validation sur les scripts installés

La sonde `crates/xray-script/tests/anomaly_bootstrap_probe.rs`, lorsque `XRAY_ANOMALY_ROOT` pointe vers l’installation de référence, vérifie :

- le chargement de `_G`, `class_registrator`, `game_registrator` et `ui_main_menu`;
- `common.script == ["_G"]` et les deux registrateurs de `common.class_registrators`;
- l’ouverture de `lfs` et `marshal`;
- l’existence de `clsid_table.actor` et `clsid_table.level`;
- les vecteurs initiaux et le résultat de `game.CTime():get()`;
- l’exécution de la commande console présente au niveau supérieur de `_G`;
- la présence d’exports natifs manquants, notamment `CActor`, dans le rapport.

La sonde confirme la fin des corps de fichiers dans cet ordre. `_G`, `class_registrator`, `ui_main_menu`, `utils_xml`, `ui_options` puis `game_registrator`. Le premier client absent est `ce_smart_zone`. L'import de `axr_main` échoue ligne 19 pendant le traitement de `rspec_default.ltx`, provoquant aussi l'échec de `sim_squad_scripted`. Les deux espaces de noms interrompus sont retirés de la table globale. Chaque échec reste disponible dans `namespace_failures`.

Le test distingue l'inscription de la classe et son instanciation. Après plusieurs collectes mémoire, le créateur du menu lit le fichier XML original et exécute InitStatic. Il s'arrête sur InitMMShniaga à la ligne 44. Les 183 identifiants sont vérifiés après publication. Le moteur diffuse les entrées et les mises à jour aux dialogues après initialisation explicite.

### Manifeste des scripts

`docs/anomaly_1_5_2_lua_manifest.json` est généré depuis les fichiers résolus par le VFS de l’installation. Il contient les 413 fichiers `.script` / `.lua` observés, leurs imports `require` littéraux, fonctions déclarées, appels lexicaux et index symboles-vers-scripts, ainsi que l’observation du bootstrap et les classes qui manquent.

Commande de génération :

```powershell
$env:XRAY_ANOMALY_ROOT = 'D:\Anomaly'
cargo run --manifest-path crates/Cargo.toml -p xray-script --example anomaly_lua_manifest -- docs/anomaly_1_5_2_lua_manifest.json
```

Le manifeste est une extraction lexicale, pas un analyseur sémantique Lua : les noms d’appels ne sont pas résolus vers leurs définitions C++/Lua, les callbacks candidats sont détectés par convention de nom, et un `require` calculé dynamiquement ne peut pas être inventorié. Les 3 modules trouvés par `require` littéral sont `lua_extensions`, `lfs` (via `lua_ext.script`) et `marshal`.

## Écarts et blocages

### P0 — exports natifs indispensables

Le registre du bootstrap constate 73 symboles distincts non résolus. Les symboles représentatifs comprennent `CActor`, `CLevelChanger`, `CAI_Stalker`, `CHelicopter`, les classes de mutants et de zones, les armes, `CInventoryBox` et `sim_squad_scripted.sim_squad_scripted`. La liste effective est enregistrée dans `bootstrap_observation.missing_object_factory_classes` dans le JSON.

**Correction :** implémenter les dépendances C++ export par groupes, avec les objets Rust correspondants réellement connectés aux systèmes du monde; ne pas fabriquer des userdata vides. Commencer par types de base et objet/binder, entité de niveau/acteur, puis ALife et le factory. Garder la validation du chargement des scripts et des créations de classes séparée.

**Dépendances et critères :** bases `CScriptGameObject`, `CObjectScript`, `CScriptBinderObject`, registrateurs `script_engine_export.cpp`, factory `object_factory_register.cpp`; pour valider, rejouer les registrateurs sans erreurs, vérifier les IDs/name map, instancier les classes depuis les mêmes appels Lua que le C++, puis comparer les données résultantes.

La première tranche enregistre les volumes spatiaux dans les entités ALife et applique les restrictions ponctuelles par défaut du niveau chargé. Elle ne fournit pas encore les créateurs Lua ni le passage client et serveur par le factory. Voir le [suivi des tests des volumes](PORTING_STATUS.md#chantier-p0-des-volumes-alife).

### P1 — surface `CScriptStorage` et callbacks

Le shim doit encore couvrir précisément les headers de script, la résolution des namespaces, les reloads, unlocalizers, les hooks de callbacks, les règles de coroutine/thread, les erreurs Luabind et le debugger. Les callbacks ajoutés sont un premier traitement Rust sûr, pas une reproduction exacte des diagnostics X-Ray.

**Correction :** établir des tests différentiels pour `process_file_if_exists`, `load_file_into_namespace`, auto-load et callbacks, avec traces de chargement issues du moteur de référence.

### P1 — surface complète des types directement utilisés par `_G`

`CScriptFvector`, `CConsole`, `CScriptIniFile`, `xrTime` sont seulement partiels. `_G` les exerce actuellement assez pour les assertions de bootstrap, mais d’autres fonctions appelées plus tard ne sont pas implémentées.

**Correction :** compléter leurs overloads/propriétés d’après les `script_register` C++ et ajouter des tests de compatibilité par méthode avant de porter les registrateurs gameplay suivants.

### P2 — effets, audio et contenu gameplay

`particles_object` et `xr_effects` doivent être pris à leur place dans le graphe des imports réellement chargé après le bootstrap; ce n’est pas un motif pour court-circuiter `_G` ni pour remplacer les scripts stock. Le même travail s’applique aux systèmes audio, UI/PDA, quêtes, commerce et ALife.

**Correction :** utiliser le manifeste pour choisir le prochain groupe de dépendances, retrouver l’export C++ et ses usages avant toute implémentation.

## Chemin critique

1. Fermer les classes manquantes exigées par les registrateurs de bootstrap, en commençant par les types de base et `CActor`; zéro inscription silencieusement simulée.
2. Rejouer les registrateurs et comparer le contenu de `clsid` / `clsid_table` avec le C++.
3. Valider `CScriptStorage` (résolution, headers, erreurs, callbacks, reloads) avec des traces C++.
4. Porter les exports ALife / entités et vérifier une création, sauvegarde, reprise puis mise à jour de simulation.
5. Ajouter gameplay/UI/audio/effets en suivant les imports et appels dans le manifeste.
6. Établir des scénarios différentiels de sauvegarde et de progression. La co-op reste après la parité solo, conformément au périmètre choisi.

## Commandes de validation utilisées

```powershell
cargo check --manifest-path crates/Cargo.toml -p xray-script
cargo check --manifest-path crates/Cargo.toml -p xray-engine
$env:XRAY_ANOMALY_ROOT = 'D:\Anomaly'
cargo test --manifest-path crates/Cargo.toml -p xray-script --test anomaly_bootstrap_probe -- --nocapture
```

Les résultats, les limites et la commande de contrôle du manifeste figurent dans [PORTING_STATUS.md](PORTING_STATUS.md).
