# Remaining divergences — Agent 14

**Baseline:** `9c4c1017`. **Full parity: NON.**

This consolidates `parity/*/DIVERGENCES-*.md` plus engine gaps that those streams do not own.

## Intentionally not merged from sandbox `ac27fc6`

| Sandbox file | Why skipped | Residual gap |
| --- | --- | --- |
| `tactical_stalker.rs` | Would bypass `npc_combat` planner-ish FSM | Heuristic combat still ≠ `CAI_Stalker` |
| `game_relations.rs` (sandbox) | GitHub already has `xray-script/relations.rs` | — |
| `mutant_abilities.rs` | Cloak bit + substring charge would regress species controllers | Bloodsucker cloak still **NON** |
| `online_offline.rs` | Duplicate of squad switch path | Per-entity CALife client lifecycle still **NON** |
| `parity_step_integration.rs` | Tied to skipped modules | Integration test **NON** on GitHub |

## Open vs Monolith (priority-shaped)

### Stalker — **PARTIELLE**

- No GOAP / `CScriptActionPlanner` / `xr_combat` / `xr_danger`.
- No grenades, wounded states, agent cover occupancy like native `CAgentManager`.
- Vision: no luminance, underground weather, native frustum, head bone.
- No stock combat recording vs C++.

### Mutants — **PARTIELLE**

- `boar.rs` unwired (**IMPLÉMENTÉE MAIS NON VALIDÉE**).
- Missing: bloodsucker, snork, burer, controller, chimera, gigant, poltergeist, psi/gravi, particles, `CMonsterSquad`.
- Cloak is not render-cull + AI-blind as in C++.

### ALife switches — **PARTIELLE**

- Formula test only (**TERMINÉE ET TESTÉE**).
- `add_online` / `remove_online` class factory **NON**.
- Group batch switch frame identity **NON**.
- Switch during firefight **IMPLÉMENTÉE MAIS NON VALIDÉE**.

### Saves — **PARTIELLE**

- NAV1 Rust-only block: C++ round-trip unknown.
- `-ignore_save_incompatibility`, spawn overlay replay **NON**.
- Options **BLOQUÉE** (`InitKeyBinding`).
- Combat memory persistence incomplete.

### Engine (outside the three streams)

- Pixel sky/HUD vs C++ **IMPLÉMENTÉE MAIS NON VALIDÉE**.
- Full HUD motion aliases, script IK **PARTIELLE**.
- Audio device playback **IMPLÉMENTÉE MAIS NON VALIDÉE**.
- Net IDs after reconnect **NON**.
- Campaign beyond Cordon start **NON**.

## Poll: no later implementation commits

At 2026-12-21 poll, `parity/stalker-tactical-ai`, `parity/mutant-capabilities`, `parity/alife-saves-continuity` remain `ac27fc6`; chantier branches on this repo remain `9c4c1017`. Update this file when those HEADs move.
