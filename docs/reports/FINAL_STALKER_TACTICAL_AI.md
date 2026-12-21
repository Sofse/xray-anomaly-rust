# Stalker tactical AI — status (Agent 14)

**Baseline:** `9c4c1017` (`ai-development` / `parity/integration-merge`), 2026-12-21.  
**Verdict global:** **PARTIELLE** — do not claim C++ `CAI_Stalker` parity.

Labels: `TERMINÉE ET TESTÉE` · `IMPLÉMENTÉE MAIS NON VALIDÉE` · `PARTIELLE` · `NON` · `BLOQUÉE`

## Scope vs C++ Anomaly 1.5.2

Canonical GitHub code is `crates/xray-engine/src/alife_manager/npc_combat/*` plus Lua squad jobs. Sandbox module `tactical_stalker.rs` (`ac27fc6`) was **not** merged (would regress this controller). See `parity/stalker-tactical-ai/DIVERGENCES-stalker-tactical-ai.md`.

| Capability | C++ reference | Rust @ 9c4c1017 | Status |
| --- | --- | --- | --- |
| Hostility / goodwill | `RELATION_REGISTRY`, `game_relations.ltx` | `xray-script/relations.rs` + combat brain | **PARTIELLE** (unit + Cordon fixtures; no live campaign) |
| Visual memory (LTX delay, cone, loss) | `visual_memory_manager` | `npc_combat` perception | **PARTIELLE** (isolated C++ benches in prior docs; no native vision collection) |
| Sound / hit memory | sound/hit managers | Actor/NPC shots, footsteps, attributed hits | **PARTIELLE** |
| Action selection | planner + `CEnemyManager` | Heuristic `plan_npc_action` (search/advance/cover/fire/reload/retreat) | **PARTIELLE** |
| Cover / detour | `CCoverEvaluator*` | Graph cover + angle detour | **PARTIELLE** |
| Weapon select / fire / reload | `CObjectHandler`, magazine weapons | `npc_weapons` + shared projectile path | **PARTIELLE** (PM Cordon fixture; cadence/dispersion vs C++ open) |
| Aim / torso / weapon bone | `CStalkerAnimationManager` | Combat + guard animations | **PARTIELLE** |
| Lua jobs (guard, camp, patrol) | `xr_logic` / movement manager | Cordon Smart Terrain host | **PARTIELLE** |
| `CAI_Stalker` GOAP / `CScriptActionPlanner` | `xrGame` planner | Not present | **NON** |
| Grenades, wounded, smart covers | agent managers | Not present | **NON** |
| Squad `CAgentEnemyManager` | native agent | Lua `sim_squad` + reports | **PARTIELLE** |
| Interactive firefight validation | in-game | Not claimed | **NON** |

## Tests cited (not re-run this session)

Prior reports (`docs/AI_PARITY_IMPLEMENTATION.md`, `docs/RAPPORT_NPC_COMBAT_AI.md`) document targeted `cargo test -p xray-engine --lib -- npc_combat …` with `XRAY_ANOMALY_ROOT`. Agent 14 did not re-execute those suites.

Slices that **were** previously automated (still **not** full parity):

- Visual delay / cone benches vs compiled C++ excerpts.
- Cordon patrol stop, camp seat, Lua `set_dest_level_vertex_id`, squad succession.
- Controlled bandit PM fire/reload/cover fixture (hidden DX12 in some runs).

## Implementation-agent poll

| Worktree | Branch | HEAD |
| --- | --- | --- |
| `xray-parity-stalker` | `parity/stalker-tactical-ai` | `ac27fc6` (sandbox, **no new commits**) |
| `xray-parity-integration` | `parity/chantier-a-stalker` | `9c4c1017` (same as baseline, **no extra commits**) |

No additional stalker planner work landed after `9c4c1017` at poll time.

## Remaining (honest)

Cover search, grenades, morale/wounded, full Lua schemes, native frustum/head orientation, and a stock-VFS combat recording vs C++ remain open. **Full tactical AI parity: NON.**
