# Mutant capabilities — divergences from C++ Anomaly 1.5.2

## In GitHub `ai-development` (canonical)

- Species hostility, memory, melee angles, jump attacks (dog/cat/pseudodog) in `npc_combat/monster.rs`.
- **Boar specialized path (chantier B):** `npc_combat.rs` declares `mod boar`; `Brain` holds `boar::BoarState` beside `monster::MonsterState`. Species `boar` loads `BoarProfile`, uses `plan_boar_action` / `step_boar_attack` (sequential `stand_attack_*` clips). Movement stays on `move_combatant` — no sandbox `mutant_abilities` velocity merge.
- **P0-4 unprofiled mutants:** combat species without a resolvable `visual` or failed VFS profile load enter `unprofiled_mutants` (still get `Brain`, enemy selection, graph advance/search) instead of being silently omitted from combat ids.
- **Phase 2 bloodsucker (priority B):** `npc_combat/bloodsucker.rs` — distance-based `VisibilityState` from `full_visibility_radius` / `partial_visibility_radius` (`CAI_Bloodsucker::update_invisibility`); observers get `Sight::Lost` when `!can_be_seen()` (same rule as `visual_memory_manager` + `can_be_seen`). Unprofiled combat brain + `plan_unprofiled_mutant`; **no** `MUTANT_CLOAK_WEAPON_STATE` / render cull (**integrated**, unit + `parity_step_integration`).
- Camp / home-radius motion via squads and Lua-driven destinations.

## Sandbox `ac27fc6` (not merged)

- Render-only bloodsucker cloak bit (`MUTANT_CLOAK_WEAPON_STATE`) without `CAI_Bloodsucker` client simulation.
- Generic charge list by section name substring.

## Remaining gaps vs Monolith

- Per-section LTX invisibility particles, psi/gravi/burer scripted attacks, `CMonsterSquad` command channel.
- Shader / PPE invisibility parity (not render-cull alone).