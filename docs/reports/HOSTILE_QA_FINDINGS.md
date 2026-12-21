# Hostile QA findings — Agent 15

## Chantier C ALife switch addendum (2026-12-21, publish `0ab87085`)

| Item | Status | Evidence |
| --- | --- | --- |
| P0-3 standalone CALife switches | **Cleared** | `online_offline.rs`, `step_calife_online_offline` |
| Client factory on online switch | **Integrated (subset)** | `respawn_alife_factory_clients` for `AI_STL_S` + cordon `SM_*`; table [`parity/alife-saves-continuity/CSE_CLIENT_FACTORY.md`](../parity/alife-saves-continuity/CSE_CLIENT_FACTORY.md); helicopters/cars/smart terrains **NON** |
| SCH1 + runtime `m_bOnline` on load | **Cleared** | `reconcile_runtime_online_with_schedule` after `restore_scheduled_objects` |
| Offline MEM1 + registries | **Tested** | `archive_combat_before_offline`; `alife_online_offline_scop_round_trip_then_online_again` |
| `alife_online_offline_persistence` | **6/6 pass** | publish worktree `cargo test --test alife_online_offline_persistence` |

## P1 closure addendum (2026-12-21 integrator, publish `ai-development`)

| P1 | Status | Evidence |
| --- | --- | --- |
| P1-1 MEM1 GUID | **Mitigated** | Phase 2 `memory.rs` |
| P1-2 no graph | **Cleared** | pending retained when `frame.graph` absent |
| P1-3 `insert_entity` | **Integrated/Tested** | level pin + same-identity combat preserved; doc on `insert_entity` |
| P1-4 level change combat | **Integrated/Tested** | `mem1_survives_level_change_until_restore`; C++ `set_level` + MEM1 hydrate pattern |
| P1-5 squad solo bypass | **Corrected** | `squads.rs` online requires proximity (`close`) |
| P1-6 squad offline combat | **Integrated/Tested** | `archive_combat_before_offline` + `strip_runtime`; `parity_combat_offline_stashes_mem1_*` |
| P1-7 integration test | **Integrated/Tested** | `parity_step_integration` smoke; cordon pipeline remains `#[ignore]` without `XRAY_ANOMALY_ROOT` |
| P1-8 combat prerequisites | **Integrated** | `game_loop` one-shot stderr when relations/BVH/world/settings missing; VFS table load warnings |
| P1-9 mutant charge race | **Cleared** | no sandbox velocity merge; boar via `move_combatant` |
| P1-10 bloodsucker cloak | **Integrated/Live (test)** | behavioural only; `weapon_state` stays 0 — **C++ compared**: no stock bit without client AI |

**Live validation:** `XRAY_ANOMALY_ROOT` **not set** — no interactive Cordon replay claim.

## Phase 2 addendum (2026-12-21 23:10)

| P1 | Status after Phase 2 |
| --- | --- |
| P1-1 MEM1 GUID | **Mitigated** — GUID checked before `take`; explicit stale clear on mismatch |
| P1-2 no graph | **Cleared** (prior) — early return keeps pending |
| P1-7 integration test | **Mitigated** — `tests/parity_step_integration.rs` on publish |
| P1-3…P1-6, P1-8…P1-10 | superseded by P1 closure table above |

New unit: `stalker_fire_make_sense_*` vs `ai_stalker_fire.cpp` interval/automatic gate.

---

## Post-integration addendum (2026-12-21 22:55)

**Integration HEAD:** `parity/integration-merge` after merges A (`05ee521c`), B (`f8da0c33`), C (`677f5d64`), wiring commit.

| P0 | Status after A/B/C merge |
| --- | --- |
| P0-1 Empty chantiers | **Cleared** — three substantive commits merged |
| P0-2 Boar unwired | **Cleared** — `mod boar`, `Brain` path in B |
| P0-3 Entity switches | **Cleared** — `online_offline.rs` + `step_calife_online_offline` hook |
| P0-4 Species combat gate | **Cleared** — `unprofiled_mutants` combat path in B |
| P0-5 Wrong worktree | **Mitigated** — publish/integration worktrees; sandbox `ac27fc6` not merged |

**Mandatory tests (integration worktree, this session):** `cargo check --workspace`; `escape_pauses`; `calife_switch` (2); `tactical_stalker` (2); `mutant_brain` (4); `alife_online_offline_persistence` (3); `engine_lifecycle` (18) — all **pass**.

**Ship verdict:** P0 blockers cleared for **`ai-development` fast-forward push**. P1 items below remain technical debt.

---

**Original audit time:** 2026-12-21  
**Baseline:** `9c4c1017` (`ai-development` / `parity/integration-merge`) in `C:\Users\bob\Desktop\xray-anomaly-rust-publish`  
**Integration worktree:** `C:\Users\bob\Desktop\xray-parity-integration` (`parity/integration-merge`, same HEAD)  
**Owner legend:** **A** = chantier-a-stalker · **B** = chantier-b-mutants · **C** = chantier-c-alife · **13** = integration (game_loop wiring)

## Branch poll (as observed)

| Branch | Exists | Commits ahead of `9c4c1017` | Worktree HEAD |
| --- | --- | --- | --- |
| `parity/chantier-a-stalker` | yes | **0** | `9c4c1017` (`xray-parity-stalker-chantier`) |
| `parity/chantier-b-mutants` | yes | **0** | `9c4c1017` (`xray-parity-mutant`) |
| `parity/chantier-c-alife` | yes | **0** | (branch only; no dedicated checkout beyond publish) |
| `parity/integration-merge` | yes | **0** | `9c4c1017` |

Legacy sandbox worktrees (`xray-parity-stalker` @ `ac27fc6` on `parity/stalker-tactical-ai`, etc.) still carry **`mutant_abilities.rs` / `tactical_stalker.rs` / `online_offline.rs`** — **not** in publish @ `9c4c1017`. Do not treat them as merged.

## Executive verdict

Chantier integration is **not merge-ready**: all `parity/chantier-*` tips equal the baseline with **no implementation commits**. Merging today would be a **no-op** while docs/tests on the old sandbox (`ac27fc6`) imply parity that **does not exist** on the publish tree.

---

## P0 (block merge / ship)

| ID | Finding | Location | Owner |
| --- | --- | --- | --- |
| P0-1 | **Chantier branches empty** — no delta from `9c4c1017`; integrator has nothing to merge except baseline. | git: all `parity/chantier-*` @ `9c4c1017` | **13** |
| P0-2 | **`npc_combat/boar.rs` dead stub (~522 LOC)** — dedicated boar FSM/profile never wired (`mod boar` absent); combat uses generic `monster::MonsterProfile` only. | `crates/xray-engine/src/alife_manager/npc_combat.rs:1185-1191` (no `mod boar`); `npc_combat/boar.rs:1-80+` | **B** |
| P0-3 | **Standalone NPCs lack distance online/offline switching** — publish has squad-based switch in `step_squads` only; no per-entity `try_switch_*` loop (sandbox `online_offline.rs` **not** in tree). Offline bandits/mutants never enter `step_npc_combat` unless forced `online`. | `alife_manager.rs:1582-1633` (`step` has no switch hook); `squads.rs:366-441` (member `online` follows squad only) | **C** |
| P0-4 | **Monster combat gate: six species + silent visual drop** — mutants outside `boar|dog|tushkano|cat|flesh|pseudodog` never get combat brains; missing `visual`/`visual_name` skips entity with `continue` (no fallback, no test alarm). Bloodsucker/snork/burer/chimera/controller = **out of combat**. | `npc_combat.rs:689-714` | **B** |
| P0-5 | **Fake parity surface on sandbox `ac27fc6`** — `parity/integration/INTEGRATION_REPORT.md` on main sandbox claims `step_stalker_tactical`, `step_mutant_abilities`, `parity_step_integration` tests “all passed”; **none** of that wiring/tests exist on publish @ `9c4c1017`. Risk of merging wrong worktree. | `xray-anomaly-main rust/parity/integration/INTEGRATION_REPORT.md:14-29` vs publish `alife_manager.rs:1582-1633` | **13** |

---

## P1 (high risk; fix before calling parity)

| ID | Finding | Location | Owner |
| --- | --- | --- | --- |
| P1-1 | **Combat memory dropped on graph GUID change** — `attach_memory` takes `pending`, then if `graph.header.guid` changes, **returns without restoring** saved records. Save/load across levels or graph replacement can wipe MEM1 hydration. | `npc_combat/memory.rs:96-100` | **A** |
| P1-2 | **Combat memory wiped when `frame.graph` is None** — full `Memory::default()` reset each combat tick without graph. | `npc_combat/memory.rs:92-94` | **A** |
| P1-3 | **`insert_entity` clears spatial pin + combat state** — `level_spawn_origins.remove` and `combat.remove` on replace; callers must re-pin level and re-hydrate memory. Easy to mis-wire after save/sync. | `alife_manager.rs:1144-1164` | **C** |
| P1-4 | **Level change resets combat** — `set_spatial_level` calls `reset_npc_combat()` when switching active level (not first attach). Correct for isolation but **save continuity** must call `restore_combat_memory` + spatial setup before first `step_npc_combat`. | `spatial.rs:104-110` | **C** |
| P1-5 | **Squad solo / leader-on-level bypass** — when squad offline, `online = can_enter && (close \|\| (!can_leave && leader on active level))` can bring squad online without actor proximity if `SWITCH_OFFLINE` clear. | `squads.rs:395-409` | **A** / **C** |
| P1-6 | **Squad offline strips member combat** — `combat.remove(mid)` when member online but squad offline; can fight amnesia when squad flickers. | `squads.rs:435-438` | **A** |
| P1-7 | **Weak / missing integration tests on publish** — no `parity_step_integration.rs` on publish/integration; sandbox test asserts non-zero `velocity` and cloak bit only, **discards** `drain_npc_combat_intents()` result, no boar/melee hit, no stock VFS. | sandbox `tests/parity_step_integration.rs:113-125`; absent under publish | **13** |
| P1-8 | **`step_npc_combat` hard prerequisites** — runs only when host, `dt>0`, and alife+relations+settings+world+bvh all `Some`; missing BVH/world silently disables all NPC combat. | `game_loop.rs:2465-2490` | **13** |
| P1-9 | **Sandbox `mutant_abilities` boar charge unwired and dangerous to merge** — velocity written in `AlifeManager::step` on sandbox would **race** `move_combatant` / `commit_combat_motion` on publish. | sandbox `mutant_abilities.rs:76-82` vs publish `npc_combat/tactics.rs:505-585` | **B** / **13** |
| P1-10 | **Cloak / charge “parity” is documentation-only on publish** — `parity/mutant-capabilities/DIVERGENCES` notes sandbox cloak bit; **no** `MUTANT_CLOAK_WEAPON_STATE` or `mutant_abilities.rs` in GitHub tree. | publish tree grep; `parity/mutant-capabilities/DIVERGENCES-mutant-capabilities.md:8-11` | **B** |

---

## Stubs and weak tests (summary)

| Area | Evidence |
| --- | --- |
| Unwired boar | `boar.rs` present; not in module tree (`npc_combat.rs:1185-1191`) |
| Unwired sandbox modules | `tactical_stalker.rs`, `mutant_abilities.rs`, `online_offline.rs` on `ac27fc6` worktrees only |
| Species stubs | Combat filter `npc_combat.rs:692-695`; everything else NON |
| Unit tests | `mutant_abilities::tests` / `bloodsucker_cloaks` exist only on sandbox, not publish |
| Stock combat | Rich tests in `npc_combat/tests.rs` require `XRAY_ANOMALY_ROOT` — not run in this QA session |

---

## Merge recommendation

**DO NOT MERGE** chantier → `parity/integration-merge` → `ai-development` until:

1. **A/B/C each have at least one substantive commit** on top of `9c4c1017` (current tips are empty).
2. **B** wires or deletes `boar.rs`; extends or documents species filter; does **not** land sandbox velocity `mutant_abilities` without reconciling `move_combatant`.
3. **C** lands per-entity online/offline switching (or explicit documented equivalent) so offline NPCs can fight when actor is near.
4. **A** fixes `attach_memory` GUID / no-graph data loss; addresses squad solo switch policy with tests.
5. **13** adds a publish-side integration test (minimal: offline NPC → online/switch → `step_npc_combat` produces intent or melee order) and removes/replaces misleading sandbox `INTEGRATION_REPORT` claims.

**Optional:** `parity/recovery-integration` (`daa36af2`) adds docs + `set_entity_level_origin` + `calife_switch` unit test — low risk but **does not** close P0-3/P0-4; merge only after chantier work lands, not instead of it.

**Push:** none (per task).

---

## References checked

- Publish HEAD `9c4c101710ecef2198f5379d30b78906097010fb`
- `parity/integration/INTEGRATION_REPORT.md` on publish (recovery-oriented, honest about skipped sandbox)
- Agent 14 drafts under `docs/reports/FINAL_*.md` on integration worktree (partial labels — aligned with this audit)