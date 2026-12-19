# Factory d'objets : reprise du 18 décembre 2026

La tranche livrée protège les enregistrements et les références Lua ; **elle n'ajoute pas les créateurs d'armes**, ne charge pas `utils_item` ou `utils_ui` et ne termine pas le constructeur de faction. Ces objectifs restent ouverts.

## Référence et état de `wpn_pm_s`

Le `class_registrator.script` installé associe `WP_PM` / `wpn_pm_s` au client `CWeaponPM` et au serveur `se_item.se_weapon_magazined`. `CWeaponPM` dérive de `CWeaponPistol` ; l'export `WeaponPM.cpp` le présente à Luabind comme dérivé de `CGameObject`. Le serveur Lua dérive de `cse_alife_item_weapon_magazined`, lui-même dérivé de `CSE_ALifeItemWeapon`, `CSE_ALifeItem` et des objets dynamiques ALife. Le constructeur reçoit la section de configuration. Le chemin C++ `CObjectItemScript` invoque le créateur client, adopte l'objet puis appelle `_construct` ; côté serveur il invoque le créateur avec la section, adopte et appelle `init`. La durée de vie s'inscrit ensuite dans celle des objets et registres de jeu.

Le contrôleur HUD Rust et les structures de format d'arme existent, mais ne constituent pas ces créateurs ni des objets serveur vivants : il manque notamment la hiérarchie exportée, l'adoption, les registres et services ALife. Aucun symbole `wpn_pm_s` n'a été publié artificiellement. `TEXT2CLSID` complète `WP_PM` par des espaces ; l'entier Lua est l'index dans la liste des enregistrements effectivement réussis triée par CLASS_ID, et ne peut pas être fixé sans ces enregistrements.

## Inventaire ciblé des armes stock

Le tableau reprend les enregistrements actifs du `class_registrator.script` installé. Les classes serveur sont dans le module `se_item`. Pour toutes les lignes : les créateurs ne sont pas encore enregistrés dans la VM Rust ; les classes de base et objets vivants nécessaires ne sont pas raccordés ; les structures de données ne prouvent pas la création. `utils_item` utilise les indices de plusieurs de ces classes pour classer les objets. Aucune création/destruction de ces paires n'est testée.

| Symbole | CLASS_ID texte | Client | Serveur |
| --- | --- | --- | --- |
| `wpn_binocular_s` | `WP_BINOC` | `CWeaponBinoculars` | `se_weapon_magazined` |
| `wpn_knife_s` | `WP_KNIFE` | `CWeaponKnife` | `se_weapon` |
| `wpn_bm16_s` | `WP_BM16` | `CWeaponBM16` | `se_weapon_shotgun` |
| `wpn_groza_s` | `WP_GROZA` | `CWeaponGroza` | `se_weapon_magazined_w_gl` |
| `wpn_svd_s` | `WP_SVD` | `CWeaponSVD` | `se_weapon_magazined` |
| `wpn_ak74_s` | `WP_AK74` | `CWeaponAK74` | `se_weapon_magazined_w_gl` |
| `wpn_lr300_s` | `WP_LR300` | `CWeaponLR300` | `se_weapon_magazined` |
| `wpn_hpsa_s` | `WP_HPSA` | `CWeaponHPSA` | `se_weapon_magazined` |
| `wpn_pm_s` | `WP_PM` | `CWeaponPM` | `se_weapon_magazined` |
| `wpn_rg6_s` | `WP_RG6` | `CWeaponRG6` | `se_weapon_shotgun` |
| `wpn_rpg7_s` | `WP_RPG7` | `CWeaponRPG7` | `se_weapon_magazined` |
| `wpn_shotgun_s` | `WP_SHOTG` | `CWeaponShotgun` | `se_weapon_shotgun` |
| `wpn_auto_shotgun_s` | `WP_ASHTG` | `CWeaponAutomaticShotgun` | `se_weapon_automatic_shotgun` |
| `wpn_svu_s` | `WP_SVU` | `CWeaponSVU` | `se_weapon_magazined` |
| `wpn_usp45_s` | `WP_USP45` | `CWeaponUSP45` | `se_weapon_magazined` |
| `wpn_val_s` | `WP_VAL` | `CWeaponVal` | `se_weapon_magazined` |
| `wpn_vintorez_s` | `WP_VINT` | `CWeaponVintorez` | `se_weapon_magazined` |
| `wpn_walther_s` | `WP_WALTH` | `CWeaponWalther` | `se_weapon_magazined` |

Les bases serveur natives correspondantes sont respectivement `CSE_ALifeItemWeapon`, `CSE_ALifeItemWeaponMagazined`, `CSE_ALifeItemWeaponMagazinedWGL`, `CSE_ALifeItemWeaponShotGun` et `CSE_ALifeItemWeaponAutoShotGun` (voir `xrServer_Objects_ALife_Items.h`). Cette liste ne couvre pas encore tous les objets d'inventaire et leurs dépendances.

## Changement de registre

**Implémenté et intégré** : le proxy de Factory rejette désormais les CLSID invalides, les doublons de CLSID et de nom, y compris face aux entrées natives, avant mutation du registre. Les références Lua provisoires sont libérées si l'ajout est refusé ; une référence partagée entre client et serveur n'est libérée qu'une fois. Le comportement répond aux contrôles de doublons de `CObjectFactory::add` (`object_factory_inline.h`).

**Testé** : le test du registre vérifie les refus et la possibilité de construire encore le créateur initial après collecte Lua. Il ne prouve pas l'adoption et la destruction d'objets de jeu. Aucun nouveau créateur de jeu n'a été ajouté. **Validé avec Anomaly** : voir les résultats de la suite et de la sonde stock consignés dans `PORTING_STATUS.md`.

Fichiers modifiés : `crates/xray-script/native/lua_compat.cpp`, `crates/xray-script/src/lib.rs`, documentation. Sauvegarde : `backups/factory_lifecycle_20261218`.

Vérifications : `cargo test -p xray-script -p xray-engine --no-fail-fast -j 1` avec les ressources stock : 108 réussis, 7 ignorés, code 0. Builds debug et release du binaire `xray-engine` : code 0, exécutables vérifiés. Aucun affichage visuel n'a été testé.
