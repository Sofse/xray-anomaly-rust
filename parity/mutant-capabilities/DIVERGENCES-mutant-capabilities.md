# Mutant capabilities — divergences from C++ Anomaly 1.5.2

## In GitHub `ai-development` (canonical)

- Species hostility, memory, melee angles, jump attacks (dog/cat/pseudodog), boar charge hooks in `npc_combat`.
- Camp / home-radius motion via squads and Lua-driven destinations.

## Sandbox `ac27fc6` (not merged)

- Render-only bloodsucker cloak bit (`MUTANT_CLOAK_WEAPON_STATE`) without `CAI_Bloodsucker` client simulation.
- Generic charge list by section name substring.

## Remaining gaps vs Monolith

- Per-section LTX invisibility particles, psi/gravi/burer scripted attacks, `CMonsterSquad` command channel.
- Shader / PPE invisibility parity (not render-cull alone).