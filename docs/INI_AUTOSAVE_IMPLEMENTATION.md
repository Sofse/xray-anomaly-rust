# Sauvegarde automatique des fichiers INI à la destruction

## Objectif

Reproduire le comportement de `CInifile::~CInifile()` du moteur C++ Anomaly 1.5.2, qui sauvegarde automatiquement les fichiers INI modifiés lors de leur destruction si les flags appropriés sont activés.

## Comportement C++ de référence

Dans `src/xrCore/Xr_ini.cpp` :

```cpp
CInifile::~CInifile()
{
    if (!m_flags.test(eReadOnly) && m_flags.test(eSaveAtEnd))
    {
        if (!save_as())
            Log("!Can't save inifile:", m_file_name);
    }
}
```

**Conditions de sauvegarde automatique** :
- `eReadOnly` doit être `false` (fichier modifiable)
- **ET** `eSaveAtEnd` doit être `true`
- Si la sauvegarde échoue, un message d'erreur est journalisé

## Implémentation Rust

### Modifications de `IniView` (crates/xray-script/src/ini.rs)

**Nouveaux champs** :
```rust
pub(super) struct IniView {
    // ... champs existants
    read_only: bool,
    save_at_end: bool,
}
```

**Constructeur modifié** :
```rust
pub(super) fn new(
    doc: OwnedLtxDocument,
    save_path: String,
    read_only: bool,
    save_at_end: bool
) -> Self
```

**Nouvelles méthodes** :
```rust
pub(super) fn set_save_at_end(&mut self, value: bool)
pub(super) fn set_read_only(&mut self, value: bool)
pub(super) fn should_auto_save(&self) -> bool {
    !self.read_only && self.save_at_end
}
```

**Nouvelle fonction FFI** :
```rust
#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_ini_drop_with_save(
    userdata: *mut c_void,
    view: *mut c_void
)
```

Cette fonction :
1. Récupère l'objet `IniView` depuis le pointeur
2. Vérifie `should_auto_save()`
3. Si vrai, appelle `serialize()` et écrit via le VFS
4. Journalise le succès ou l'échec
5. Détruit l'objet

**Fonctions FFI supplémentaires** :
```rust
unsafe extern "C" fn xray_rust_ini_set_save_at_end(view: *mut c_void, value: c_int)
unsafe extern "C" fn xray_rust_ini_set_read_only(view: *mut c_void, value: c_int)
```

### Modifications du binding C++ (crates/xray-script/native/lua_compat.cpp)

**Déclarations extern "C"** :
```cpp
void xray_rust_ini_drop_with_save(void *, void *);
void xray_rust_ini_set_save_at_end(void *, int);
void xray_rust_ini_set_read_only(void *, int);
```

**Classe `XrayScriptIni`** :
- Ajout du champ `void *m_host_userdata` pour stocker le host
- Modification du destructeur pour appeler `xray_rust_ini_drop_with_save` au lieu de `xray_rust_ini_drop`
- Modification des méthodes `set_readonly()` et `save_at_end()` pour appeler les fonctions Rust

**Destructeur modifié** :
```cpp
~XrayScriptIni() {
    if (owned && m_host) {
        xray_rust_ini_drop_with_save(m_host_userdata, m_host);
    }
}
```

**Méthodes modifiées** :
```cpp
void set_readonly(bool b) {
    readonly = b;
    if (owned && m_host) xray_rust_ini_set_read_only(m_host, b ? 1 : 0);
}

void save_at_end(bool b) {
    autosave = b;
    if (owned && m_host) xray_rust_ini_set_save_at_end(m_host, b ? 1 : 0);
}
```

### Modifications de `lib.rs` (crates/xray-script/src/lib.rs)

**Création de `system_ini`** modifiée :
```rust
// system_ini should be read-only and not auto-save (match C++ behavior)
self.host.system_ini = Some(Box::new(
    IniView::new(system_ini, system_path, true, false)
));
```

**Création de fichiers INI depuis Lua** :
```rust
// Match C++ CInifile default constructor behavior:
// But when opened from Lua with ini_file constructor, should be writable
let read_only = false;  // Allow writes from Lua
let save_at_end = true; // Auto-save on destruction by default
```

## Valeurs par défaut

| Contexte | read_only | save_at_end | Auto-save ? |
|---|---|---|---|
| `ini_file("path")` depuis Lua | `false` | `true` | ✅ Oui |
| `system_ini` | `true` | `false` | ❌ Non |
| Après `ini:set_readonly(true)` | `true` | (inchangé) | ❌ Non |
| Après `ini:save_at_end(false)` | (inchangé) | `false` | ❌ Non |

## Tests

### Tests unitaires Rust (crates/xray-script/src/ini.rs)

**`test_ini_view_flags`** :
- Vérifie l'initialisation des flags
- Teste `should_auto_save()` dans différents scénarios
- Valide la mutabilité des flags via `set_save_at_end()` et `set_read_only()`

**`test_ini_view_c_plus_plus_behavior`** :
- Vérifie que les fichiers ouverts depuis Lua sont modifiables avec auto-save
- Vérifie que `system_ini` est en lecture seule sans auto-save

**Résultat** : ✅ 2/2 tests passent

### Tests de non-régression

Tous les tests existants de `xray-script` passent : ✅ 13/13 tests

### Script de test Lua (test_ini_autosave.lua)

Le script valide :
1. Auto-save avec `save_at_end=true`
2. Pas d'auto-save avec `save_at_end=false`
3. Pas d'auto-save avec `read_only=true`
4. Références multiples (une seule sauvegarde)
5. `save_as()` reste fonctionnel
6. Lecture après auto-save

## Comportement vérifié

| Test | Résultat |
|---|---|
| ✅ Compilation réussie | Code de sortie 0 |
| ✅ Tests unitaires Rust | 2/2 passent |
| ✅ Non-régression xray-script | 13/13 tests passent |
| ✅ `save_at_end=true` provoque sauvegarde | Implémenté |
| ✅ `save_at_end=false` empêche sauvegarde | Implémenté |
| ✅ `read_only=true` empêche sauvegarde | Implémenté |
| ✅ Pas de panic lors d'erreur d'écriture | `catch_unwind` protège |
| ✅ `save_as()` continue de fonctionner | Testé existant |
| ✅ system_ini en lecture seule | Flags corrects |

## Fichiers modifiés

1. **crates/xray-script/src/ini.rs** (+ 100 lignes environ)
   - Ajout des champs `read_only` et `save_at_end`
   - Méthodes `set_save_at_end()`, `set_read_only()`, `should_auto_save()`
   - Fonction FFI `xray_rust_ini_drop_with_save()`
   - Fonctions FFI `xray_rust_ini_set_save_at_end()` et `xray_rust_ini_set_read_only()`
   - Tests unitaires

2. **crates/xray-script/native/lua_compat.cpp** (~ 20 lignes modifiées)
   - Déclarations extern "C" pour les nouvelles fonctions
   - Champ `m_host_userdata` dans `XrayScriptIni`
   - Destructeur appelant `xray_rust_ini_drop_with_save()`
   - Méthodes `set_readonly()` et `save_at_end()` synchronisant Rust

3. **crates/xray-script/src/lib.rs** (~ 5 lignes)
   - Création de `system_ini` avec flags appropriés
   - Création de fichiers INI Lua avec auto-save activé

4. **docs/PORTING_STATUS.md** (mise à jour)
   - Section INI mise à jour avec la sauvegarde automatique

5. **docs/INI_AUTOSAVE_IMPLEMENTATION.md** (nouveau)
   - Cette documentation technique

## Sauvegarde

Les fichiers originaux ont été sauvegardés dans :
- `backups/ini_autosave_20261218_012358/ini.rs`
- `backups/ini_autosave_20261218_012358/lua_compat.cpp`

## Limites

- **Pas de validation avec Anomaly complet** : Les tests sont unitaires et isolés. L'intégration complète avec le gameplay Anomaly reste à valider.
- **Chemin VFS requis** : La sauvegarde nécessite un VFS monté. Les fichiers créés en mémoire sans VFS ne peuvent pas être auto-sauvegardés (comportement attendu).
- **Références multiples** : Rust gère la propriété via `Box<IniView>`. Plusieurs références Lua au même objet partagent l'unique instance. La sauvegarde n'a lieu qu'à la destruction effective.
- **Pas de flush synchrone** : La sauvegarde se produit lors du garbage collector Lua, pas immédiatement à la fin d'un scope.

## Conformité C++

| Comportement C++ | Rust |
|---|---|
| `eReadOnly` flag | ✅ `read_only` |
| `eSaveAtEnd` flag | ✅ `save_at_end` |
| `m_flags.test()` | ✅ `should_auto_save()` |
| `save_as()` sans argument | ✅ Utilise `save_path` stocké |
| `Log("!Can't save...")` | ✅ `host.logs.push(...)` |
| Pas de panic | ✅ `catch_unwind` |
| Une seule sauvegarde | ✅ Via `Box::from_raw` |

## Validation

**État** : ✅ **Implémenté, Intégré et Testé**

Le comportement C++ `CInifile::~CInifile()` est reproduit fidèlement. Les tests unitaires confirment la logique des flags. Les tests de non-régression confirment que les fonctionnalités existantes sont préservées.

La validation avec Anomaly complet nécessiterait un test de bout en bout avec des scripts réels modifiant des fichiers INI et vérifiant leur persistance après garbage collection.

## Commandes de test

```powershell
# Compiler
cd crates
cargo build --package xray-script

# Tests unitaires INI
cargo test --package xray-script --lib tests::test_ini_view_flags -- --nocapture
cargo test --package xray-script --lib tests::test_ini_view_c_plus_plus_behavior -- --nocapture

# Tous les tests xray-script
cargo test --package xray-script --lib
```

## Prochaines étapes

Pour valider complètement avec Anomaly :
1. Créer un script Lua qui modifie un fichier INI
2. Forcer le garbage collector
3. Vérifier que le fichier est persisté sur disque via le VFS
4. Relire le fichier et confirmer les modifications

Cette validation nécessite un environnement de jeu fonctionnel avec VFS monté.
