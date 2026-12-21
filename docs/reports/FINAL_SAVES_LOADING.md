# Saves and loading — status (Agent 14)

**Baseline:** `9c4c1017`, 2026-12-21.  
**Verdict global:** **PARTIELLE**. Options screen is **BLOQUÉE**.

## Scope vs C++ Anomaly 1.5.2

| Capability | C++ / stock UI | Rust @ 9c4c1017 | Status |
| --- | --- | --- | --- |
| `.scop` parse / export ALife | save format | `AlifeManager::from_scop` / `export_to_scop` | **PARTIELLE** (many automated round-trips; C++ read/write of Rust extras unproven) |
| `.scoc` companion (script/player) | paired files | `SaveStore` atomic pair write | **PARTIELLE** |
| F5 quicksave pair | engine | `SaveStore::write_pair` + game loop | **TERMINÉE ET TESTÉE** for item/ALife fixtures; **PARTIELLE** interactively (one Release session) |
| Cold restart second process | native | `stock_world_items_restart` (478 objects, Fort 0/12) | **TERMINÉE ET TESTÉE** (installed-data test, prior campaign) |
| Level change Cordon → Garbage | `CALifeUpdateManager` | `level_transition` + ALife retain | **PARTIELLE** (automated; network abort covered) |
| Load dialog (list, date, SCOP meta) | `ui_mm_load` | Lua UI + `save_files.rs` | **IMPLÉMENTÉE MAIS NON VALIDÉE** in a visible window (tests + hidden DX12) |
| Last save from main menu | stock | One Release observation | **PARTIELLE** |
| NAV1 optional SCOP block | none (Rust extension) | Destination restore | **IMPLÉMENTÉE MAIS NON VALIDÉE** vs C++ (C++ compatibility unknown) |
| `-ignore_save_incompatibility` | native | Not ported | **NON** |
| Spawn overlay replay on load | native | Incomplete | **NON** |
| Options / keybinding editor | `ui_options.script` | Stops at `InitKeyBinding` | **BLOQUÉE** |
| Tactical combat memory in save | native managers | Volatile / SCOP-tagged contacts in `memory.rs` | **PARTIELLE** |

## Tests cited (not re-run this session)

- `world_alife_integration`, `engine_lifecycle` (load dialog events), `anomaly_bootstrap_probe` (VFS save listing).
- Weapon persistence: 532 weapons two-process (older campaign; **not re-run** on `9c4c1017`).
- Release playable notes: `docs/RELEASE_PLAYABLE_VALIDATION.md` — milestone still **open**.

## Remaining (honest)

No claim that C++ can load every Rust `.scop`. Combat memory across save, Options, and spawn-overlay replay remain open. **Full save/load parity: NON.**
