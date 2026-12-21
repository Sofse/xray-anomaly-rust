# Stalker tactical AI — divergences from C++ Anomaly 1.5.2

## In GitHub `ai-development` (canonical)

- Hostility and goodwill: `crates/xray-script/src/relations.rs` + `npc_combat` perception and squad reports.
- Combat motion, cover search, weapons: `alife_manager/npc_combat/*` (see `docs/RAPPORT_NPC_COMBAT_AI.md`).

## Sandbox `ac27fc6` (not merged)

- Minimal `tactical_stalker.rs` (patrol velocity, heuristic hostility, hitscan intents only).
- Would bypass planner, `xr_danger`, grenades, wounded logic, and existing combat state machine.

## Remaining gaps vs Monolith

- Full `CAI_Stalker` / `CScriptActionPlanner` Lua schemes where not yet bound to Rust host.
- Stock-VFS combat replay recording comparison (optional hard parity gate).