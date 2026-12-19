# Menu original : tranche du 18 décembre 2026

## Résultat

Le dialogue original `MAIN_MNU` est construit et attaché au runtime avec les ressources de l'installation et sans les services Lua simulés de l'ancienne sonde. Un chemin **expérimental** `--original-menu` lance son bootstrap et sa boucle de dessin. Le chemin standard conserve le menu Rust. Le menu original n'est pas encore utilisable de bout en bout : une touche atteint le script mais échoue sur `dik_to_bind` non exposé ; les écrans Nouvelle partie, Chargement et Options ne sont pas validés. Une capture de pixels n'a pas encore été réalisée au moment de ce rapport.

## Service, cycle de vie et dépendances

Dans la référence, `CGamePersistent::OnAppStart` crée `CMainMenu` et `OnAppEnd` le détruit (`src/xrGame/GamePersistent.cpp`). Son constructeur conserve son adresse dans `g_pGamePersistent->m_pMainMenu`; `main_menu.get_main_menu` l'expose par Luabind (`MainMenu.cpp`, `ui_export_script.cpp`). `Activate` et `ReloadUI` orchestrent pause, entrée, rendu et création du dialogue `MAIN_MNU`. Le binding C++ expose aussi plusieurs méthodes de patch, compte et réseau ; elles ne sont pas toutes portées.

Le contrôleur Rust possède le menu Rust existant et le service scripté. La VM conserve une référence faible à ce service ; `get_main_menu()` retourne un userdata stable de type `CMainMenu` tant que le propriétaire existe, et `nil` après sa destruction. Une référence Lua retenue ne prolonge pas la vie du service. `GetPlayerName` renvoie la valeur de `CMainMenu::GetPlayerName` dans la référence locale : `Stalker`. Les autres méthodes de `CMainMenu` ne sont pas publiées comme si elles étaient fonctionnelles.

`ScriptEngine::activate_main_menu_dialog` construit le créateur enregistré par la factory, appelle `_construct`, active le travail en pause, montre le dialogue et conserve une référence jusqu'à `deactivate_main_menu_dialog`. `EngineRuntime::show_original_main_menu` prépare le bootstrap et relie ce dialogue à la boucle et au rendu UI ; `close_original_main_menu` le retire. Ce n'est pas encore une reproduction complète de `CMainMenu::Activate`, notamment pour le retour en jeu, la console et les dialogues de service.

Après la ligne 50 de `ui_main_menu.script`, le callback stock `axr_main.main_menu_on_init` charge `xrs_dyn_music`. Celui-ci lit `snd_volume_music` par `CConsole::get_float`, puis réapplique la valeur. Le port expose cette lecture et cette commande pour cette variable, avec la plage 0–1 du `CCC_Float` C++ et propagation au bus musique du mixeur ; les commandes float non prises en charge signalent une erreur. La lecture audio complète des scripts et tous les autres paramètres console restent incomplets. Le constructeur stock termine maintenant au titre, y compris les callbacks et `xrs_debug_tools.on_game_start` avec `level.present() == false`.

## Validation

- Suite groupée, depuis `crates` avec les racines Anomaly configurées : `cargo test -p xray-engine -p xray-script -p xray-vfs -p xray-formats -p xray-audio --no-fail-fast` : **281 réussis, 0 échec, 6 ignorés**, code 0. Elle précède l'ajout du test DX12 ciblé et d'une assertion ciblée du callback ; ces deux tests ont ensuite réussi séparément. Log : `original_menu_tests_20261218.log`.
- Le test de durée de vie vérifie identité, `GetPlayerName`, destruction du propriétaire et refus d'utiliser la référence retenue après destruction. Le test stock construit le vrai dialogue, vérifie les dessins texture/texte, transmet un événement `BUTTON_CLICKED` au bouton Quitter et vérifie l'ouverture puis la fermeture de la confirmation. Il vérifie aussi le retrait du dialogue. Ce n'est pas un test de clic souris physique.
- `stock_original_menu_submits_draws_through_engine_renderer` est passé avec `XRAY_REQUIRE_PHASE_D_GPU=1` : le renderer DX12 est créé et reçoit les dessins du vrai dialogue. Ce test ne lit pas les pixels.
- Un test d'entrée stock confirme l'erreur actuelle `dik_to_bind` au clavier ; il documente le blocage, pas une navigation réussie. `level.present()` et le chargement de `l01_escape` restent couverts par la suite groupée.
- Builds debug et release isolé terminés avec code 0 : `crates/target/debug/xray-engine.exe` (11 269 632 octets, 04:07:10), `crates/target/menu_validation_release/release/xray-engine.exe` (5 637 120 octets, 04:07:31), le 18 décembre 2026. Le debug a été lancé avec `-fsltx <installation>/fsgame.ltx --original-menu --headless --max-frames 3`, code 0. Aucun rendu n'est soumis en headless. Le release n'a pas été lancé.
- Le contrôle rustfmt passe pour les fichiers Rust modifiés de cette tranche. Le bootstrap signale encore l'import `sim_squad_scripted` en échec et 48 commandes rejetées.

Le mode expérimental monte une surcouche unique dans le répertoire temporaire, pour que les écritures de configurations et d'appdata du bootstrap n'altèrent pas les fichiers du jeu installé ; son chemin est journalisé. La surcouche n'est pas supprimée automatiquement.

## Sources et reprise

Sources modifiées : `crates/xray-script/src/{lib.rs,console.rs}`, `native/lua_compat.cpp`, `tests/anomaly_bootstrap_probe.rs`, `crates/xray-engine/src/{game_loop.rs,main.rs}`, `tests/engine_lifecycle.rs`, `crates/xray-audio/src/mixer.rs`. Sauvegarde avant modification : `backups/original_menu_20261218_035632`.

Prochain lot : porter le registre réel des actions et touches (`key_binding_registrator_script.cpp`, `xr_level_controller.cpp`), alimenté par les contrôles utilisateur, puis tester clavier et souris jusqu'aux callbacks et fenêtres stock. Porter ensuite les commandes de session, options et chargement et les widgets qui leur manquent. Ne pas traiter la navigation ou une partie comme achevées avant leurs tests et leur validation visuelle.
