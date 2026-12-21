# Mutant capabilities — status (Agent 14)

**Baseline:** `9c4c1017`, 2026-12-21.  
**Verdict global:** **PARTIELLE** — five melee families + three jump species; not the C++ monster zoo.

## Scope vs C++ Anomaly 1.5.2

Canonical code: `npc_combat/monster.rs`, `monster/jump.rs`, `panic.rs`. Sandbox `mutant_abilities.rs` (bloodsucker cloak bit + generic charge list) was **not** merged. `npc_combat/boar.rs` is in `9c4c1017` as **preparatory source, not wired** to `Brain` (`mod boar` absent).

| Capability | C++ reference | Rust @ 9c4c1017 | Status |
| --- | --- | --- | --- |
| Melee stand-attack (boar, dog, cat, flesh, tushkano) | `CBaseMonster` / `CMeleeChecker` | LTX + OMF clips, Cordon encounters | **PARTIELLE** (automated with installed data in prior campaigns; no interactive cert) |
| Jump attacks (dog, cat, pseudodog) | species jump FSMs | `monster/jump.rs` + physics | **PARTIELLE** (`3a675acd`; not all jump families) |
| Enemy memory 20 s, territorial pick | `CMonsterEnemyMemory` | Shared combat memory | **PARTIELLE** (isolated C++ benches cited in AI report) |
| Panic / pack retreat, flesh inhibit, dog pack hold | EFD + species rules | `panic.rs` | **PARTIELLE** |
| Home walks, sniff, injured gait | Lua + `CAI_*::Load` | Squads + monster gaits | **PARTIELLE** |
| Boar dedicated motion module | `CAI_Boar` | `boar.rs` on disk, unused | **IMPLÉMENTÉE MAIS NON VALIDÉE** |
| Bloodsucker cloak / invis SM | `CAI_Bloodsucker` | Not in GitHub tree | **NON** |
| Snork jump, burer psi/gravi, controller, chimera, gigant, poltergeist, bloodsucker AI | species FSMs | Not in combat filter | **NON** |
| `CMonsterSquad` command channel | native | Lua pack jobs only | **PARTIELLE** |
| Shader / PPE invisibility | render + effector | OGF `is_invisible` flag exists; no mutant cloak cull | **NON** |

## Tests cited (not re-run this session)

From `docs/AI_PARITY_IMPLEMENTATION.md` / `docs/RAPPORT_NPC_COMBAT_AI.md`:

- `npc_combat`, `stock_pack_encounters`, `stock_dog_encounter` (prior: 13 passing with `XRAY_ANOMALY_ROOT`).
- Isolated benches: `find_best_enemy`, cone, `_random.h` sequences.

No Monolith PPE / cloak comparison. Jump attacks are **not** marked campaign-complete.

## Implementation-agent poll

| Worktree | Branch | HEAD |
| --- | --- | --- |
| `xray-parity-mutant` | `parity/mutant-capabilities` | `ac27fc6` (sandbox, **no new commits**) |
| integration | `parity/chantier-b-mutants` | `9c4c1017` (**no extra commits**) |

## Remaining (honest)

Bloodsucker, snork, burer, controller, chimera, gigant, particles, psi attacks, and wiring `boar.rs` remain open. **Full mutant capability parity: NON.**
