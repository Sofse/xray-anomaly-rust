# Génération des adaptateurs C++ et Rust

Depuis la racine du dépôt avec Python 3.10+ et la référence Anomaly 1.5.2 voisine, exécuter les commandes suivantes.

```powershell
python -B scripts/port_vectors.py ../xray-anomaly-main --check
python -B scripts/port_vectors.py ../xray-anomaly-main
python -B -m unittest discover -s scripts -p test_port_vectors.py
```

Le contrôle lit les signatures de `src/xrCore/_vector3d.h`, les exports de `src/xrServerEntities/script_fvector_script.cpp` et les symboles C de `crates/xray-script/src/vector.rs`. Le script reconnaît une liste revue de méthodes de Fvector. Un changement de type, de surcharge, de politique de retour ou un symbole Rust absent impose une revue. Une modification du corps C++ change aussi les empreintes des fichiers sources. Examiner le diff et relancer la [comparaison](CPP_RUST_DIFFERENTIAL_TESTS.md) avant de valider une régénération.

| Élément | État vérifié |
|---|---|
| Structure et constantes | Trois coordonnées float, seuil EPS_S et angles identifiés dans xrCore. Structure repr(C) et opérations écrites à la main. Le banc extrait les fonctions et constantes mathématiques dans un répertoire temporaire. |
| Déclarations et appels | vector_methods.inc génère les déclarations et adaptateurs simples. La gestion des alias et de la mutation reste explicite dans lua_compat.cpp et vector.rs. |
| Exports | vector_exports.inc inscrit 14 signatures pour 12 noms Lua, dont deux surcharges pour chaque nom de normalisation. build.rs surveille les deux fichiers. |
| Autres générateurs | Le catalogue de touches existant traite les énumérations. generate_object_factory_clsids dans build.rs extrait déjà les identifiants Factory. Aucun constructeur généré. |
| LTX et sérialisation | Le bootstrap charge les paramètres via le VFS existant. Les conditions de version et l’ordre de sérialisation demandent une vérification par classe avant automatisation. Aucun format modifié. |

Les deux sorties sont signées par empreinte de contenu. Une édition manuelle, un fichier sans marque ou un lien symbolique entraîne un refus avant écriture. Un second passage sans modification conserve les dates de modification. Les tests comparent aussi les sorties au C++ inclus dans le dépôt. Les candidats hors de ce périmètre restent dans la [cartographie](LUA_API_DEPENDENCIES.md).
