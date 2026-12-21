# Engine readiness — Agent 14

**Baseline:** `parity/integration-merge` post A/B/C (from `9c4c1017` WIP checkpoint).
**Ready for a full Anomaly 1.5.2 campaign?** **NON.**
**Ready for a constrained Cordon smoke?** **PARTIELLE** (prior Release window; milestone still open in `docs/RELEASE_PLAYABLE_VALIDATION.md`).

## Readiness board

| Pillar | Status | Notes |
| --- | --- | --- |
| Boot / original main menu | **PARTIELLE** | Lua bootstrap, DX12 menu observed in Release |
| New game → Cordon | **PARTIELLE** | Start locations from LTX; one interactive session |
| Actor + HUD + PM | **PARTIELLE** | Visible session + many automated HUD tests |
| World render DX12 | **PARTIELLE** | Sky, lighting, particles, shadows present; pixel match **NON** |
| Physics / capsule | **PARTIELLE** | Placement no longer sky-snaps; CFORM used |
| ALife population (Cordon Lua squads) | **PARTIELLE** | Factory registered; autonomous restore still open in older notes |
| Stalker / mutant AI | **PARTIELLE** | See `FINAL_STALKER_TACTICAL_AI.md`, `FINAL_MUTANT_CAPABILITIES.md` |
| Online/offline | **PARTIELLE** | Standalone CALife switches + formula tests; client lifecycle / full sim **NON** |
| Save F5 / Last save | **PARTIELLE** | Tests + one Release Last save |
| Load dialog | **IMPLÉMENTÉE MAIS NON VALIDÉE** | Stock tests; visible review pending |
| Options | **BLOQUÉE** | `InitKeyBinding` |
| Weapons catalog | **PARTIELLE** | 532-section campaign historical |
| Audio | **PARTIELLE** | PCM tests; device listen open |
| Script VM | **PARTIELLE** | Live objects, Fvector, relations; many callbacks unbound |
| Coop / net | **PARTIELLE** | Separate crate; not a solo gate |
| Full map list / story | **NON** | |

## Blockers to “playable milestone”

1. **BLOQUÉE** — Options (`InitKeyBinding` and command table).
2. Load UI not signed off in a visible window.
3. No interactive combat sign-off.
4. Boar module unwired; most mutant species missing.
5. ALife client switch factory incomplete.
6. Workspace test gate not recorded on this SHA.

## What *is* in good shape (still not parity)

- SCOP/SCOC atomic writes and several two-process item restores — **TERMINÉE ET TESTÉE** for those fixtures.
- Switch-distance arithmetic — **TERMINÉE ET TESTÉE**.
- Substantial `npc_combat` + Cordon Lua jobs — **PARTIELLE** but large.

## Publication constraint

Target remote remains **`origin/ai-development` only**. This docs commit stays on `parity/integration-merge` and **must not** be pushed by Agent 14.

## Method

Statuses are from tree + `parity/*` + existing `docs/*.md` at `9c4c1017`, plus `git log` on worktrees. Dirty files in `xray-anomaly-rust-publish` working tree were **ignored** (not part of this SHA).
