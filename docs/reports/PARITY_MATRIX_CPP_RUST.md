# C++ / Rust parity matrix — Agent 14

**Baseline:** `9c4c1017` on `parity/integration-merge`, 2026-12-21.  
**Global:** **NON** (full campaign / engine parity is not claimed).

Sandbox `ac27fc6` (7 597 files) was **not** bulk-merged. Recovery (`daa36af2`) brought `parity/*` docs, `set_entity_level_origin`, and the switch-distance unit test only.

## How to read status

| Label | Meaning |
| --- | --- |
| **TERMINÉE ET TESTÉE** | Code + automated tests for that *slice*; still not whole-system parity |
| **IMPLÉMENTÉE MAIS NON VALIDÉE** | Code present; missing C++ or in-game proof |
| **PARTIELLE** | Subset of native behaviour |
| **NON** | Absent from GitHub tree |
| **BLOQUÉE** | Blocked on a known missing dependency |

## Matrix

| Domain | Native (Anomaly 1.5.2) | Rust location | Status |
| --- | --- | --- | --- |
| Stalker GOAP / script planner | `CAI_Stalker`, `CScriptActionPlanner` | — | **NON** |
| Stalker combat heuristic | cover, fire, reload, search | `npc_combat`, `tactics.rs` | **PARTIELLE** |
| Stalker visual memory | `visual_memory_manager` | `npc_combat` | **PARTIELLE** |
| Relations / goodwill | `RELATION_REGISTRY` | `xray-script/relations.rs` | **PARTIELLE** |
| Lua Cordon jobs | `xr_logic`, Smart Terrain | `squads`, `camp`, `online_routes` | **PARTIELLE** |
| Mutant melee (5 species) | `CBaseMonster` melee | `npc_combat/monster.rs` | **PARTIELLE** |
| Mutant jumps (dog/cat/pseudodog) | species jump FSM | `monster/jump.rs` | **PARTIELLE** |
| Boar dedicated module | `CAI_Boar` | `npc_combat/boar.rs` unwired | **IMPLÉMENTÉE MAIS NON VALIDÉE** |
| Bloodsucker cloak | `CAI_Bloodsucker` | sandbox only, not merged | **NON** |
| Other mutants (snork, burer, controller, …) | `xrGame/ai/monsters` | — | **NON** |
| Switch formula | `CALifeSwitchManager` | `SquadSimulation::configure` | **TERMINÉE ET TESTÉE** (math only) |
| Switch client lifecycle | add/remove online | — | **NON** |
| `cse_alife_online_offline_group` | native class | Lua factory registered | **PARTIELLE** |
| SCOP/SCOC I/O | save manager | `save_store`, formats | **PARTIELLE** |
| F5 / two-process items | native | stock tests | **TERMINÉE ET TESTÉE** (items fixture) |
| Load UI | mm load | `save_files.rs` + Lua | **IMPLÉMENTÉE MAIS NON VALIDÉE** (visible) |
| Options | `InitKeyBinding` | incomplete | **BLOQUÉE** |
| Weapons inventory (532 sections) | weapon classes | `hud_weapon`, items | **PARTIELLE** (matrix campaign; not recertified on this commit) |
| DX12 world + HUD | `xrRender` | `xray-render-dx12` | **PARTIELLE** |
| LuaJIT host / bootstrap | `xrGame` scripts | `xray-script` | **PARTIELLE** |
| Audio spatial | `xrSound` | `xray-audio` | **PARTIELLE** |
| Net / coop | `xrNetServer` | `xray-net` | **PARTIELLE** |
| Full single-player campaign | Monolith | — | **NON** |

## Cross-links

- Stream notes: `parity/*/DIVERGENCES-*.md`
- Recovery: `parity/integration/INTEGRATION_REPORT.md`
- Detail reports in this folder: `FINAL_*.md`, `REMAINING_DIVERGENCES.md`, `ENGINE_READINESS.md`
