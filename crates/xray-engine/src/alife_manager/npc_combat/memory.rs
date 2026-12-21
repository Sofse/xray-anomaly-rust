//! Persistent observations, separate from transient paths, visibility and actions.
use super::*;

const TAG: u32 = u32::from_le_bytes(*b"MEM1");
const GUID_SIZE: usize = 16;
const RECORD_SIZE: usize = 2 + 2 + 1 + 4 + 3 * 4;
const MUTANT_HIT_SECONDS: f32 = 50.;

#[derive(Clone, Copy, Debug)]
struct Record {
    owner: u16,
    hit: bool,
    contact: NpcContact,
}

#[derive(Clone, Default, Debug)]
pub(super) struct Memory {
    guid: Option<[u64; 2]>,
    now: f32,
    // Until the first combat tick, observed_at is relative to zero.
    pending: Vec<Record>,
}

pub(super) fn lifetime(mutant: bool, hit: bool) -> f32 {
    match (mutant, hit) {
        (true, true) => MUTANT_HIT_SECONDS,
        (true, false) => monster::MEMORY,
        _ => MEMORY_SECONDS,
    }
}

impl Memory {
    pub(super) fn remove(&mut self, id: u16) {
        self.pending.retain(|r| r.owner != id && r.contact.id != id);
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let records = bytes.get(GUID_SIZE..)?;
        if records.len() % RECORD_SIZE != 0 {
            return None;
        }
        let guid = [
            u64::from_le_bytes(bytes[..8].try_into().ok()?),
            u64::from_le_bytes(bytes[8..16].try_into().ok()?),
        ];
        let mut pending = Vec::new();
        for r in records.chunks_exact(RECORD_SIZE) {
            let owner = u16::from_le_bytes([r[0], r[1]]);
            let id = u16::from_le_bytes([r[2], r[3]]);
            let hit = match r[4] {
                0 => false,
                1 => true,
                _ => return None,
            };
            let age = u32::from_le_bytes(r[5..9].try_into().ok()?);
            let position = std::array::from_fn(|i| {
                let start = 9 + 4 * i;
                f32::from_le_bytes(r[start..start + 4].try_into().unwrap())
            });
            if owner == id || !position.iter().all(|v| v.is_finite()) {
                continue;
            }
            pending.push(Record {
                owner,
                hit,
                contact: NpcContact {
                    id,
                    position,
                    observed_at: -(age as f32) / 1000.,
                    visible: false,
                },
            });
        }
        pending.sort_unstable_by_key(|r| r.owner);
        Some(Self {
            guid: Some(guid),
            now: 0.,
            pending,
        })
    }
}

impl CombatState {
    /// Drop deferred MEM1 rows that reference a replaced server entity.
    pub(in crate::alife_manager) fn drop_pending_contacts_to(&mut self, target: u16) {
        self.memory
            .pending
            .retain(|r| r.contact.id != target);
    }

    pub(in crate::alife_manager) fn pending_contact(&self, id: u16) -> bool {
        self.memory
            .pending
            .binary_search_by_key(&id, |r| r.owner)
            .is_ok()
    }

    pub(super) fn attach_memory(&mut self, frame: &CombatFrame<'_, '_>, manager: &AlifeManager) {
        let Some(graph) = frame.graph else {
            // Combat may run before game.graph is restored; keep deferred MEM1 rows.
            return;
        };
        self.memory.now = frame.now;
        let current = graph.header.guid;
        match self.memory.guid {
            Some(existing) if existing != current => {
                // MEM1 chunk targets another game.graph — drop stale observations only.
                self.memory.pending.clear();
                self.memory.guid = Some(current);
                return;
            }
            None => self.memory.guid = Some(current),
            Some(_) => {}
        }
        let saved = std::mem::take(&mut self.memory.pending);
        for Record {
            owner,
            hit,
            mut contact,
        } in saved
        {
            let Some(brain) = self.brains.get_mut(&owner) else {
                continue;
            };
            if !manager.entities.get(&contact.id).is_some_and(|t| {
                t.online
                    && t.health > 0.
                    && (t.role == EntityRole::LocalHostActor || manager.entity_on_active_level(t))
            }) {
                continue;
            }
            contact.observed_at += frame.now;
            // Hostility, current level and direct sight are resolved by the normal
            // candidate sweep. Do not expose a target or a fire order before it.
            brain.last_think = None;
            if hit {
                self.hits.entry(owner).or_insert(contact);
            } else {
                brain.receive(contact);
            }
        }
    }
}

impl CombatState {
    /// Preserve tactical observations before CALife offline teardown (P1-6).
    pub(super) fn archive_before_offline(
        &mut self,
        owner: u16,
        now: f32,
        entities: &BTreeMap<u16, LiveAlifeEntity>,
    ) {
        let mut push = |r: Record| {
            if valid_record(r, now, entities) {
                self.memory.pending.push(r);
            }
        };
        if let Some(brain) = self.brains.get(&owner) {
            for contact in brain.tracks.values().filter_map(|t| t.observation) {
                push(Record {
                    owner,
                    hit: false,
                    contact,
                });
            }
        }
        if let Some(&contact) = self.hits.get(&owner) {
            push(Record {
                owner,
                hit: true,
                contact,
            });
        }
    }
}

fn valid_record(r: Record, now: f32, entities: &BTreeMap<u16, LiveAlifeEntity>) -> bool {
    let Some(owner) = entities.get(&r.owner) else {
        return false;
    };
    let age = (now - r.contact.observed_at).max(0.);
    owner.health > 0.
        && matches!(owner.role, EntityRole::Stalker | EntityRole::Mutant)
        && r.owner != r.contact.id
        && r.contact.observed_at.is_finite()
        && age <= lifetime(owner.role == EntityRole::Mutant, r.hit)
        && r.contact.position.iter().all(|v| v.is_finite())
        && entities.get(&r.contact.id).is_some_and(|e| {
            e.health > 0.
                && matches!(
                    e.role,
                    EntityRole::Stalker
                        | EntityRole::Mutant
                        | EntityRole::LocalHostActor
                        | EntityRole::Trader
                )
        })
}

impl AlifeManager {
    pub(in crate::alife_manager) fn archive_combat_before_offline(&mut self, id: u16) {
        // Online-offline squad members follow the group schedule; combat defers on the controller.
        if self.is_squad_member(id) {
            self.combat.remove(id);
            return;
        }
        let now = self.combat.memory.now;
        let entities = &self.entities;
        self.combat.archive_before_offline(id, now, entities);
        self.combat.strip_runtime(id);
    }

    pub(in crate::alife_manager) fn restore_combat_memory(&mut self) {
        let mut seen = false;
        let mut decoded = None;
        self.extra_chunks.retain(|(tag, data)| {
            if *tag != TAG {
                return true;
            }
            decoded = if seen { None } else { Memory::decode(data) };
            seen = true;
            false
        });
        if let Some(mut memory) = decoded {
            memory.pending.retain(|r| self.valid_memory(*r, 0.));
            self.combat.memory = memory;
        }
    }

    fn valid_memory(&self, r: Record, now: f32) -> bool {
        valid_record(r, now, &self.entities)
    }

    pub(in crate::alife_manager) fn save_combat_memory(&self, chunks: &mut Vec<(u32, Vec<u8>)>) {
        let state = &self.combat;
        let Some(guid) = state.memory.guid else {
            return;
        };
        let mut data = Vec::new();
        for word in guid {
            data.extend(word.to_le_bytes());
        }
        let mut write = |r: Record, now: f32| {
            if !self.valid_memory(r, now) {
                return;
            }
            data.extend(r.owner.to_le_bytes());
            data.extend(r.contact.id.to_le_bytes());
            data.push(u8::from(r.hit));
            let age = ((now - r.contact.observed_at).max(0.) * 1000.).round() as u32;
            data.extend(age.to_le_bytes());
            for p in r.contact.position {
                data.extend(p.to_le_bytes());
            }
        };
        for &r in &state.memory.pending {
            write(r, 0.);
        }
        for (&owner, brain) in &state.brains {
            for contact in brain.tracks.values().filter_map(|t| t.observation) {
                write(
                    Record {
                        owner,
                        hit: false,
                        contact,
                    },
                    state.memory.now,
                );
            }
        }
        for (&owner, &contact) in &state.hits {
            write(
                Record {
                    owner,
                    hit: true,
                    contact,
                },
                state.memory.now,
            );
        }
        if data.len() > GUID_SIZE {
            chunks.push((TAG, data));
        }
    }
}

#[cfg(test)]
mod mem1_level_change_tests {
    use super::*;
    use xray_formats::scop::ScopAlifeKind;
    use xray_formats::spawns::INVALID_OBJECT_ID;

    #[test]
    fn mem1_survives_level_change_until_restore() {
        let mut mgr = AlifeManager::default();
        mgr.extra_chunks.push((
            TAG,
            {
                let mut data = Vec::new();
                for word in [0_u64, 0_u64] {
                    data.extend(word.to_le_bytes());
                }
                let owner: u16 = 3;
                let contact: u16 = 0;
                data.extend(owner.to_le_bytes());
                data.extend(contact.to_le_bytes());
                data.push(0);
                data.extend(0_u32.to_le_bytes());
                for p in [5.0_f32, 0.0, 0.0] {
                    data.extend(p.to_le_bytes());
                }
                data
            },
        ));
        mgr.entities.insert(
            0,
            LiveAlifeEntity {
                id: 0,
                parent_id: INVALID_OBJECT_ID,
                story_id: 0,
                name: "actor".into(),
                section: "actor".into(),
                role: EntityRole::LocalHostActor,
                kind: ScopAlifeKind::Actor,
                position: [0.0; 3],
                angle: [0.0; 3],
                velocity: [0.0; 3],
                health: 1.0,
                online: true,
                game_vertex_id: 0,
                level_vertex_id: 0,
                anim_state: 0,
                weapon_state: 0,
                visual_name: None,
                dirty_net_sync: false,
                source_scop: None,
            },
        );
        mgr.host_actor_id = Some(0);
        mgr.entities.insert(
            3,
            LiveAlifeEntity {
                id: 3,
                parent_id: INVALID_OBJECT_ID,
                story_id: 3,
                name: "npc".into(),
                section: "stalker".into(),
                role: EntityRole::Stalker,
                kind: ScopAlifeKind::Stalker,
                position: [0.0; 3],
                angle: [0.0; 3],
                velocity: [0.0; 3],
                health: 1.0,
                online: true,
                game_vertex_id: 0,
                level_vertex_id: 0,
                anim_state: 0,
                weapon_state: 0,
                visual_name: None,
                dirty_net_sync: false,
                source_scop: None,
            },
        );
        mgr.set_spatial_level("l01_escape", true);
        mgr.set_spatial_level("l02_garbage", true);
        assert!(!mgr.combat.pending_contact(3));
        mgr.restore_combat_memory();
        assert!(
            mgr.combat.pending_contact(3),
            "P1-4: deferred MEM1 must reload after level travel reset"
        );
    }
}
