//! Level-local CScriptGameObject movement queries and orders.
use super::{AlifeManager, EntityRole, LiveAlifeEntity, spatial};
use xray_formats::ai_graph::LevelGraph;

// SCOP extension alongside SQD1 and JOB1. Never serialize computed paths or Lua handles.
const DESTINATION_CHUNK: u32 = u32::from_le_bytes(*b"NAV1");
const RECORD_SIZE: usize = 2 + 4 + 16 + 4;

#[derive(Clone, Copy, Debug)]
pub(super) struct Destination {
    pub node: u32,
    pub guid: [u64; 2],
    pub speed: f32,
}

impl AlifeManager {
    pub(super) fn save_destinations(&self, chunks: &mut Vec<(u32, Vec<u8>)>) {
        let mut bytes = Vec::new();
        for (&id, &Destination { node, guid, speed }) in &self.online_routes.destinations {
            if !self
                .moving_client(id)
                .is_some_and(|e| e.role == EntityRole::Stalker)
            {
                continue;
            }
            bytes.extend(id.to_le_bytes());
            bytes.extend(node.to_le_bytes());
            bytes.extend(guid[0].to_le_bytes());
            bytes.extend(guid[1].to_le_bytes());
            bytes.extend(speed.to_le_bytes());
        }
        if !bytes.is_empty() {
            chunks.push((DESTINATION_CHUNK, bytes));
        }
    }

    pub(super) fn restore_destinations(&mut self) {
        self.extra_chunks.retain(|(tag, bytes)| {
            if *tag != DESTINATION_CHUNK {
                return true;
            }
            if bytes.len() % RECORD_SIZE != 0 {
                return false;
            }
            for record in bytes.chunks_exact(RECORD_SIZE) {
                let id = u16::from_le_bytes(record[..2].try_into().unwrap());
                let node = u32::from_le_bytes(record[2..6].try_into().unwrap());
                let speed = f32::from_le_bytes(record[22..26].try_into().unwrap());
                if !speed.is_finite()
                    || speed <= 0.
                    || node == u32::MAX
                    || !self
                        .entities
                        .get(&id)
                        .is_some_and(|m| m.health > 0. && m.role == EntityRole::Stalker)
                {
                    continue;
                }
                let guid = [
                    u64::from_le_bytes(record[6..14].try_into().unwrap()),
                    u64::from_le_bytes(record[14..22].try_into().unwrap()),
                ];
                // Level GUID, online status, node and current restrictions
                // are rechecked when level.ai is attached and movement resumes.
                self.online_routes
                    .destinations
                    .insert(id, Destination { node, guid, speed });
            }
            false
        });
    }

    pub(super) fn moving_client(&self, id: u16) -> Option<&LiveAlifeEntity> {
        self.entity(id).filter(|m| {
            self.has_level_ai
                && m.online
                && m.health > 0.
                && self.entity_on_active_level(m)
                && matches!(m.role, EntityRole::Stalker | EntityRole::Mutant)
        })
    }

    pub fn script_accessible(
        &self,
        id: u16,
        ai: &LevelGraph,
        target: xray_script::LevelTarget,
    ) -> bool {
        let Some(m) = self.moving_client(id) else {
            return false;
        };
        let zones = self.movement_zones(m);
        match target {
            xray_script::LevelTarget::Vertex(node) => ai
                .vertex_position(node)
                .is_some_and(|center| spatial::cell_allowed(ai, &zones, node, center)),
            xray_script::LevelTarget::Position(pos) => {
                pos.into_iter().all(f32::is_finite)
                    && (zones.is_empty() || ai.quantize_xz(pos).is_some())
                    && spatial::default_destination_allowed(&zones, pos)
            }
        }
    }

    pub fn set_script_destination(&mut self, id: u16, ai: &LevelGraph, node: u32, speed: f32) {
        // CScriptGameObject only accepts this order on CAI_Stalker. An
        // invalid command leaves the previous destination intact.
        if speed.is_finite()
            && speed > 0.
            && self
                .entity(id)
                .is_some_and(|e| e.role == EntityRole::Stalker)
            && self.script_accessible(id, ai, xray_script::LevelTarget::Vertex(node))
        {
            self.online_routes.destinations.insert(
                id,
                Destination {
                    node,
                    guid: ai.header.guid,
                    speed,
                },
            );
        }
    }

    /// CSpaceRestrictionBridge::accessible_nearest first selects a border
    /// cell, then a linked accessible neighbour, then a point on its plane.
    pub(crate) fn script_accessible_nearest(
        &self,
        id: u16,
        ai: &LevelGraph,
        point: [f32; 3],
    ) -> Option<(u32, [f32; 3])> {
        let npc = self.moving_client(id)?;
        let zones = self.movement_zones(npc);
        let allowed = |p| spatial::default_destination_allowed(&zones, p);
        if !point.into_iter().all(f32::is_finite) || allowed(point) {
            return None;
        }
        let distance_sq = |[x, y, z]: [f32; 3]| {
            (x - point[0]).powi(2) + (y - point[1]).powi(2) + (z - point[2]).powi(2)
        };
        // level.ai is sorted by packed XZ. Search both ways from the
        // requested column, stopping when X alone exceeds the best distance.
        let pivot = ai
            .vertices
            .partition_point(|v| v.world_position(&ai.header)[0] < point[0]);
        let mut best = f32::INFINITY;
        let mut result = None;
        let mut visit = |index: usize| {
            let vertex = &ai.vertices[index];
            let pos = vertex.world_position(&ai.header);
            if (pos[0] - point[0]).powi(2) > best {
                return false;
            }
            let d = distance_sq(pos);
            if d >= best || spatial::cell_allowed(ai, &zones, index as u32, pos) {
                return true;
            }
            let next = vertex
                .links
                .into_iter()
                .filter_map(|node| {
                    let center = ai.vertex_position(node)?;
                    spatial::cell_allowed(ai, &zones, node, center).then_some((node, center))
                })
                .min_by(|a, b| distance_sq(a.1).total_cmp(&distance_sq(b.1)));
            if next.is_some() {
                result = next;
                best = d;
            }
            true
        };
        // Interleave the two sides so a border on either side limits the scan.
        let mut left = (0..pivot).rev();
        let mut right = pivot..ai.vertices.len();
        let (mut l, mut r) = (true, true);
        while l || r {
            l = l && left.next().is_some_and(&mut visit);
            r = r && right.next().is_some_and(&mut visit);
        }
        let (node, center) = result?;
        let selected = spatial::cell_samples(ai, node, center)
            .into_iter()
            .min_by(|&a, &b| distance_sq(a).total_cmp(&distance_sq(b)))?;
        Some((node, selected))
    }
}
