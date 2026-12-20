# Dépendances Lua et API natives

Reproduire le relevé depuis la racine avec une installation Anomaly 1.5.2. Les sorties restent locales.

```powershell
$env:XRAY_ANOMALY_ROOT = (Resolve-Path ../anomaly).Path
cargo run --locked --manifest-path crates/Cargo.toml -p xray-script --example anomaly_lua_manifest -- "$env:TEMP/anomaly-manifest.json"
python -B scripts/lua_dependencies.py ../xray-anomaly-main "$env:TEMP/anomaly-manifest.json" "$env:TEMP/anomaly-deps.json"
cargo test --locked --manifest-path crates/Cargo.toml -p xray-script --test stock_vectors -- --ignored
```

Le relevé du 20 décembre 2026 croise 413 fichiers du VFS avec les exports def des fichiers *script*.cpp de xrGame, xrServerEntities et xrEngine, les ponts natifs et les méthodes Lua du port. Il contient 1 000 noms candidats. Les scripts du dépôt sont relevés séparément par expression régulière dans overlay. Les résultats installed proviennent du lexeur VFS. Chaque ligne conserve le type d’appel, les déclarations Lua possibles, les fichiers et lignes des correspondances C++ et les services nécessaires. Les domaines sont estimés par nom de script. Le score multiplie impact, nombre de scripts et un plus le nombre de domaines, puis divise par l’effort estimé. Impact et effort sont des estimations de 1 à 3.

**Limites.** Le nom seul ne résout ni le type du receveur ni les appels dynamiques. Un résultat absent du scan peut être enregistré autrement. Un symbole présent peut appartenir à une autre classe. Par exemple task:position dans planning.lua ne résout pas npc:position. Le générateur vérifie les signatures de la famille vector séparément.

| Appel | Fichiers installés | Décision et dépendances |
|---|---:|---|
| distance_to_sqr et distance_to | 53 chacun | Calculs f32 Rust disponibles dès le bootstrap. Suppression des deux redéfinitions du planificateur. Appels dans smart_terrain, sim_squad_scripted, tasks_guide et xr_conditions. |
| normalize, getH, dotproduct | 14, 9 et 3 fichiers respectivement | utils_data.angle_diff normalise les deux directions avant le produit scalaire. getH et getP conservent les conventions angulaires de X-Ray. |
| position et object_by_id | 130 et 73 | Priorité aux objets vivants et à leur résolution par niveau. Contrôler durée de vie et passage hors ligne avant d’exposer la position aux conditions de mission. |
| character_community | 74 | Relier la communauté de l’objet au registre des relations, puis vérifier les dialogues et le commerce. |
| level_vertex_id et game_vertex_id | 65 et 36 | Vérifier le type des objets côté client et serveur, puis les affectations et réapparitions. |
| give_info_portion et iterate_inventory | 37 et 34 | L’attribution persistante des informations et les callbacks d’inventaire dépendent du propriétaire et du cycle de vie des objets. |

103 fichiers contiennent au moins un appel de méthode de même nom que les nouveaux exports. Le test stock exécute réellement psi_storm_manager.distance_3d, utils_data.angle_diff, angle_left et angle_left_xz dans LuaJIT. Il vérifie aussi la mutation du receveur, le cas nul et le rejet d’un mauvais argument. Les comparaisons numériques sont [documentées séparément](CPP_RUST_DIFFERENTIAL_TESTS.md). Aucune validation interactive des 103 fichiers.
