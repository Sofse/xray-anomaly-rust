//! Online departures survive release of the Lua job. Simulation owns the
//! clock even when no camera can see the resident.
use super::*;
use std::time::Duration;
use xray_formats::vfs_bridge::{load_ogf_from_vfs, load_omf_from_vfs};

use xray_script::WeaponPosture;

const EXIT_CHUNK: u32 = u32::from_le_bytes(*b"CEX1");

#[derive(Default, Debug, Clone)]
pub(super) struct CampState {
    pub(super) leaving: BTreeMap<u16, Departure>,
    references: BTreeMap<String, Vec<String>>,
    durations: BTreeMap<String, BTreeMap<String, Duration>>,
}

#[derive(Clone, Debug)]
pub(super) struct Departure {
    pub cover: u16,
    pub clip: String,
    pub duration: Duration,
    pub elapsed: Duration,
    pub posture: WeaponPosture,
}

impl AlifeManager {
    pub(crate) fn camp_exit_duration(
        &mut self,
        vfs: &VirtualFileSystem,
        id: u16,
        clip: &str,
    ) -> Option<Duration> {
        let visual = self.entities.get(&id)?.visual_name.as_ref()?;
        let refs = self
            .camp
            .references
            .entry(visual.clone())
            .or_insert_with(|| {
                let file = visual
                    .trim_end_matches(".ogf")
                    .trim_start_matches("meshes\\");
                load_ogf_from_vfs(vfs, &format!("meshes/{file}.ogf"))
                    .ok()
                    .and_then(|m| m.skeleton)
                    .map(|s| s.motion_refs)
                    .unwrap_or_default()
            });
        for path in refs {
            let durations = self.camp.durations.entry(path.clone()).or_insert_with(|| {
                let Ok(lib) = load_omf_from_vfs(vfs, path) else {
                    return BTreeMap::new();
                };
                lib.defs
                    .iter()
                    .filter_map(|def| {
                        if def.is_fx() || def.speed <= 0. {
                            return None;
                        }
                        let motion = lib.clips.get(usize::from(def.motion))?;
                        let seconds =
                            (motion.duration_seconds() - xray_formats::omf::SAMPLE_SPF) / def.speed;
                        let duration = Duration::try_from_secs_f32(seconds).ok()?;
                        (!duration.is_zero()).then(|| (def.name.to_ascii_lowercase(), duration))
                    })
                    .collect()
            });
            if let Some(&time) = durations.get(&clip.to_ascii_lowercase()) {
                return Some(time);
            }
        }
        None
    }

    pub(crate) fn release_local_job(&mut self, id: u16) {
        let Some(job) = self.local_jobs.remove(&id) else {
            return;
        };
        let Some(a) = job.animpoint else { return };
        let Some((clip, duration)) = a.exit else {
            return;
        };
        let Some(posture) = job.posture else { return };
        if a.elapsed.is_zero() || !self.at_camp(id, a.cover) {
            return;
        }
        self.camp.leaving.insert(
            id,
            Departure {
                cover: a.cover,
                clip,
                duration,
                elapsed: Duration::ZERO,
                posture,
            },
        );
    }

    fn at_camp(&self, id: u16, cover: u16) -> bool {
        self.entity(id).is_some_and(|e| {
            e.online
                && e.health > 0.
                && e.role == EntityRole::Stalker
                && e.velocity == [0.; 3]
                && self.entity_on_active_level(e)
                && self
                    .entity(cover)
                    .is_some_and(|c| c.role == EntityRole::SmartCover && c.position == e.position)
        }) && self
            .npc_combat_state(id)
            .is_none_or(|(a, t)| a == NpcCombatAction::Idle && t.is_none())
    }

    // A tick can straddle the last animation key. Only the unused time
    // is available to the next route, independently for each resident.
    pub(super) fn step_camp_departures(&mut self, dt: f32) -> BTreeMap<u16, f32> {
        let delta = Duration::try_from_secs_f32(dt).unwrap_or(Duration::MAX);
        let mut remaining = BTreeMap::new();
        let mut leaving = std::mem::take(&mut self.camp.leaving);
        leaving.retain(|&id, d| {
            if !self.at_camp(id, d.cover) {
                return false;
            }
            d.elapsed = d.elapsed.saturating_add(delta);
            remaining.insert(id, d.elapsed.saturating_sub(d.duration).as_secs_f32());
            d.elapsed < d.duration
        });
        self.camp.leaving = leaving;
        remaining
    }

    // The old job has already been released. Store only the transient
    // motion, independently of any new reservation or route in the save.
    pub(super) fn save_departures(&self, chunks: &mut Vec<(u32, Vec<u8>)>) {
        use std::fmt::Write;
        let mut rows = String::new();
        for (id, d) in &self.camp.leaving {
            let posture = match d.posture {
                WeaponPosture::InHand => "hand",
                WeaponPosture::Strapped => "strap",
                WeaponPosture::Hidden => "hidden",
            };
            writeln!(
                rows,
                "{id} {} {} {posture} {}",
                d.cover,
                d.elapsed.as_nanos(),
                d.clip
            )
            .unwrap();
        }
        if !rows.is_empty() {
            chunks.push((EXIT_CHUNK, rows.into_bytes()));
        }
    }

    pub(crate) fn restore_departures(&mut self, vfs: &VirtualFileSystem) {
        let Some(i) = self
            .extra_chunks
            .iter()
            .position(|(tag, _)| *tag == EXIT_CHUNK)
        else {
            return;
        };
        let (_, data) = self.extra_chunks.remove(i);
        for row in std::str::from_utf8(&data).unwrap_or_default().lines() {
            let mut fields = row.split_whitespace();
            let (Some(id), Some(cover), Some(ns)) = (
                fields.next().and_then(|n| n.parse().ok()),
                fields.next().and_then(|n| n.parse().ok()),
                fields.next().and_then(|n| n.parse().ok()),
            ) else {
                continue;
            };
            let posture = match fields.next() {
                Some("hand") => WeaponPosture::InHand,
                Some("strap") => WeaponPosture::Strapped,
                Some("hidden") => WeaponPosture::Hidden,
                _ => continue,
            };
            let Some(clip) = fields.next() else { continue };
            let elapsed = Duration::from_nanos(ns);
            if self.at_camp(id, cover)
                && let Some(duration) = self.camp_exit_duration(vfs, id, clip)
                && elapsed < duration
            {
                self.camp.leaving.insert(
                    id,
                    Departure {
                        cover,
                        clip: clip.into(),
                        elapsed,
                        duration,
                        posture,
                    },
                );
            }
        }
    }

    pub(crate) fn camp_departure(&self, id: u16) -> Option<(&str, f32)> {
        let d = self.camp.leaving.get(&id)?;
        Some((&d.clip, d.elapsed.as_secs_f32()))
    }
}
