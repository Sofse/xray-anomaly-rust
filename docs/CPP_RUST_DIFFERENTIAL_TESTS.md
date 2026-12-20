# Comparaison de Fvector avec xrCore

Depuis la racine sous Windows avec les outils C++ x64 de Visual Studio, Python 3.10+, Cargo et les données installées, lancer le scénario suivant.

```powershell
python -B scripts/vector_diff.py ../xray-anomaly-main ../anomaly "$env:TEMP/anomaly-vectors.json"
```

Le banc compile scripts/vector_reference.cpp avec MSVC et le véritable en-tête xrCore/_vector3d.h du dépôt de référence. Les définitions mathématiques utilisées viennent de _std_extensions.h et vector.h. Les déclarations de CRandom permettent de lire les autres méthodes du modèle sans exécuter de tirage. Le binaire de référence appelle directement Fvector. La deuxième voie charge LuaJIT et les scripts d’Anomaly par le VFS de xray-script. Elle appelle la fonction originale psi_storm_manager.distance_3d et les méthodes natives de vector. Cette comparaison porte sur le composant mathématique. Elle ne lance pas le client graphique C++ et ne compare pas les deux machines virtuelles.

Les deux processus reçoivent les mêmes six coordonnées par ligne, sans horloge, identifiants temporaires ni hasard. Le JSON conserve les entrées, la source mathématique, l’empreinte de l’en-tête, les sorties brutes, les champs comparés, les deltas hors tolérance et les erreurs. La règle math.isclose utilise 1e-6 en absolu et en relatif. Une trace non finie, incomplète ou une compilation impossible donne incomparable (code 2). Un écart inexpliqué donne unexplained (1). Une exception documentée doit spécifier les entrées, le champ, les deux valeurs et le motif. Elle conserve le delta et donne expected (3). La liste des exceptions est vide.

Le 20 décembre 2026 les dix cas ont produit 200 champs concordants (match, code 0). Le test couvre distances 3D et XZ, carrés, produits scalaire et vectoriel, longueur, normalisation en place et avec source, cap, inclinaison et reconstruction par setHP. Il inclut les axes verticaux, le demi-plan arrière, le zéro, les très petites composantes et deux points proches éloignés de l’origine.

| Entrées (3,0,0) et (0,4,0) | C++ | Rust via LuaJIT | Écart |
|---|---|---|---|
| Distance 3D et carré | 5 et 25 | 5 et 25 | 0 |
| Distance XZ et carré | 3 et 9 | 3 et 9 | 0 |
| Produit vectoriel | (0,0,12) | (0,0,12) | 0 |
| Cap en radians | -1.57079637 | -1.57079637 | 0 |

Les tests Python vérifient les classifications avec des traces volontairement modifiées. Aucune divergence observée sur les entrées réelles. Les tests Rust du Cordon restent des tests de régression. Des adaptateurs de capture C++ séparés restent à construire pour la résolution VFS/LTX, la Factory, l’inventaire, la sauvegarde et les évènements de changement de tâche.

### Régression ALife

Le test stock_autonomous_cordon supposait qu’au moins une escouade manquerait de place. Deux démarrages du même binaire avec math.randomseed(152) ont donné zéro puis trois groupes sans cible. Pour exercer la sauvegarde du délai dans les deux cas, le test annule une affectation distincte du groupe en déplacement et ferme temporairement les terrains pendant une mise à jour. Il vérifie l’absence de cible, le délai exact de 10 000 ms calculé par le moteur et sa restauration. Le test rétablit les verrouillages d’origine avant la sauvegarde. Ce scénario ne change aucune règle de jeu.

## Objets clients

Le scénario utilise la même sonde `scripts/live_object_probe.lua` sur l’acteur de `fake_start` dans le client DX9 installé et dans le moteur Rust sans fenêtre. Depuis la racine du dépôt sous PowerShell, avec Anomaly installé dans le dossier voisin, exécuter les commandes dans cet ordre.

```powershell
$env:XRAY_ANOMALY_ROOT = (Resolve-Path ../anomaly).Path
cargo test --locked --manifest-path crates/Cargo.toml -p xray-engine --lib -- --ignored --nocapture --test-threads=1 stock_live_trace *> "$env:TEMP/live-rust.log"
if ($LASTEXITCODE) { throw "Échec de la capture Rust" }
python -B scripts/live_object_diff.py ../anomaly "$env:TEMP/live-rust.log" "$env:TEMP/live.json"
```

Le premier argument accepte également un journal C++ existant. Le lancement automatique utilise un répertoire temporaire avec ses propres données utilisateur. Deux lignes `XR_LIVE` sont requises par moteur. Le comparateur reprend les tolérances absolue et relative de `vector_diff.py` (1e-6) pour les coordonnées et exige l’égalité exacte des autres champs.

| Étape | C++ | Rust |
|---|---|---|
| Apparition | (0.0189797785, 0.00771662593, -0.0190599822) | (0.0189800002, 0.0149841309, -0.0190609992) |
| Déplacement imposé | (0.100000001, 0.200000003, 0.100000001) | (0.100000001, 0.200000003, 0.100000001) |

Dans les deux captures, les moteurs concordent sur l’ID 0, le vertex 315, la copie du vecteur et l’absence de l’ID 65535. L’identité brute Lua diffère volontairement. Les écarts initiaux sur Y et Z restent hors tolérance. Le résultat observé est donc `unexplained` (code 1). Les autres codes sont 0 pour un accord complet, 2 pour des traces incomparables et 3 pour des écarts attendus seuls. Le [rapport](LIVE_OBJECT_API_IMPLEMENTATION.md) distingue les phases de mesure et les tests Rust supplémentaires.
