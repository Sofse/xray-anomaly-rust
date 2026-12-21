# ALife online / offline — status (Agent 14)

**Baseline:** `9c4c1017`, 2026-12-21.  
**Verdict global:** **PARTIELLE**.

## Scope vs C++ Anomaly 1.5.2

Canonical path: `SquadSimulation::configure` in `alife_manager/squads.rs`, loaded from `configs/alife.ltx` `[alife]` in `AlifeManager::load_alife_time_config`. Sandbox `online_offline.rs` (per-entity `try_switch_online` / `try_switch_offline`) was **not** merged.

| Capability | C++ reference | Rust @ 9c4c1017 | Status |
| --- | --- | --- | --- |
| `switch_distance` × `switch_factor` thresholds | `CALifeSwitchManager` | `online = d*(1-f)`, `offline = d*(1+f)` | **TERMINÉE ET TESTÉE** (`calife_switch_formula_matches_stock`) |
| Load `[alife]` from VFS | `CALifeTimeManager::init` | `load_alife_time_config` | **PARTIELLE** (wired; stock-file round-trip not isolated beyond new-game load) |
| Squad member online / offline | `CSE_ALifeOnlineOfflineGroup` | Lua `sim_squad_scripted` + squad sim | **PARTIELLE** |
| Client `add_online` / `remove_online` factory for every CSE class | switch manager | Not full class factory | **NON** |
| Per-entity distance switch (sandbox stream) | switch manager | Not in GitHub | **NON** (intentionally skipped) |
| `need_update` death / `synchronize_location` / graph `change` | native | Incomplete | **PARTIELLE** / **NON** |
| Frame-identical group batch switch | `alife_online_offline_group.cpp` | Not claimed | **NON** |
| Combat while switching | native | Explicitly unvalidated | **IMPLÉMENTÉE MAIS NON VALIDÉE** |

## Tests cited (not re-run this session)

- Recovery integration: `cargo test -p xray-engine calife_switch_formula_matches_stock`.
- Cordon autonomous squad / last-member-offline scenarios in `npc_combat` and planning tests (prior reports).
- `parity_step_integration` existed only on sandbox `ac27fc6` — **absent** from `9c4c1017`.

`XRAY_ANOMALY_ROOT` was not set on the recovery worktree; no live switch-population validation.

## Implementation-agent poll

| Worktree | Branch | HEAD |
| --- | --- | --- |
| `xray-parity-alife` | `parity/alife-saves-continuity` | `ac27fc6` (**no new commits**) |
| integration | `parity/chantier-c-alife` | `9c4c1017` (**no extra commits**) |

## Remaining (honest)

Client spawn/destroy parity, mixed online populations on stock saves, and sandbox-style per-entity switches are open. **Full ALife switch parity: NON.**
