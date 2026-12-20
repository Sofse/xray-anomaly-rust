use super::{AlifeManager, EntityRole, LiveAlifeEntity, ScopAlifeEntity, ScopAlifePayload};
use crate::level_transition::{canonical_level_name, point_in_server_shape};
use xray_formats::spawns::{AlifeSpaceRestrictorState, ServerShapeDef};

/// Wire values from RestrictionSpace::ERestrictorTypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestrictionKind {
    ExplicitOnly,
    DefaultOut,
    DefaultIn,
    VolumeOnly,
    In,
    Out,
}

impl RestrictionKind {
    fn decode(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::ExplicitOnly,
            1 => Self::DefaultOut,
            2 => Self::DefaultIn,
            3 => Self::VolumeOnly,
            4 => Self::In,
            5 => Self::Out,
            _ => return None,
        })
    }
}

/// A point-query view into an online level entity. The entity owns the shapes.
pub struct SpatialZone<'a> {
    pub id: u16,
    pub kind: RestrictionKind,
    shapes: &'a [ServerShapeDef],
    origin: [f32; 3],
    basis: [[f32; 3]; 3],
}

impl SpatialZone<'_> {
    pub fn contains_point(&self, point: [f32; 3]) -> bool {
        if !point.iter().all(|coordinate| coordinate.is_finite()) {
            return false;
        }
        let offset: [f32; 3] = std::array::from_fn(|i| point[i] - self.origin[i]);
        // Invert the rigid entity transform by transposing its orthonormal basis.
        let local = self
            .basis
            .map(|axis| axis.iter().zip(offset).map(|(a, b)| a * b).sum());
        self.shapes
            .iter()
            .any(|shape| point_in_server_shape(local, [0.0; 3], shape))
    }
}

/// Fmatrix::setXYZ(pitch, heading, bank) forwards to setHPB(heading, pitch, bank).
fn entity_basis([pitch, heading, bank]: [f32; 3]) -> [[f32; 3]; 3] {
    let (sp, cp) = pitch.sin_cos();
    let (sh, ch) = heading.sin_cos();
    let (sb, cb) = bank.sin_cos();
    [
        [ch * cb - sp * sh * sb, -cp * sb, sp * ch * sb + sh * cb],
        [sp * sh * cb + ch * sb, cp * cb, sh * sb - sp * ch * cb],
        [-cp * sh, sp, cp * ch],
    ]
}

fn restrictor(source: &ScopAlifeEntity) -> Option<&AlifeSpaceRestrictorState> {
    match &source.payload {
        ScopAlifePayload::SmartTerrain(state) => Some(&state.zone),
        ScopAlifePayload::SpaceRestrictor(state) => Some(state),
        _ => None,
    }
}

fn valid_geometry(entity: &LiveAlifeEntity, state: &AlifeSpaceRestrictorState) -> bool {
    !state.shapes.is_empty()
        && entity
            .position
            .into_iter()
            .chain(entity.angle)
            .all(f32::is_finite)
        && state.shapes.iter().all(|shape| match shape {
            ServerShapeDef::Sphere { center, radius } => {
                center.iter().all(|value| value.is_finite()) && radius.is_finite() && *radius > 0.0
            }
            ServerShapeDef::Box(m) => {
                m.iter().all(|value| value.is_finite())
                    && point_in_server_shape([m[9], m[10], m[11]], [0.0; 3], shape)
            }
        })
}

impl AlifeManager {
    pub fn set_spatial_level(&mut self, level: &str, has_level_ai: bool) {
        let level = canonical_level_name(level);
        if self.active_level.as_ref() != Some(&level) {
            self.retired_clients.extend(self.entities.values().filter(|e| e.online).map(|e| e.id));
            self.reset_npc_combat();
        }
        self.active_level = Some(level);
        self.has_level_ai = has_level_ai;
    }

    pub(super) fn validated_spatial_entity(source: &ScopAlifeEntity) -> Option<LiveAlifeEntity> {
        let state = restrictor(source)?;
        RestrictionKind::decode(state.restrictor_type)?;
        let entity = LiveAlifeEntity::from_scop_entity(source);
        valid_geometry(&entity, state).then_some(entity)
    }

    pub(super) fn resolve_local_game_vertex(&self, node: u32) -> Option<u16> {
        let active = self.active_level.as_ref()?;
        let graph = self.game_graph()?;
        let level = graph.header.levels.iter().find(|level|
            canonical_level_name(&level.name) == *active
        )?;
        graph.resolve_game_vertex_from_level(level.id, node).map(|(vertex, _)| vertex)
    }

    pub(super) fn entity_on_active_level(&self, entity: &LiveAlifeEntity) -> bool {
        let Some(active) = &self.active_level else {
            return false;
        };
        if let Some(level) = self.level_spawn_origins.get(&entity.id) {
            return level == active;
        }
        let Some(graph) = &self.game_graph else {
            return false;
        };
        let Some(vertex) = graph.vertices.get(usize::from(entity.game_vertex_id)) else {
            return false;
        };
        graph.header.levels.iter().any(|level| {
            level.id == vertex.level_id && canonical_level_name(&level.name) == *active
        })
    }

    pub(crate) fn npc_ballistic_target_in_level(&self, entity: &LiveAlifeEntity) -> bool {
        entity.role == EntityRole::LocalHostActor
            || self.active_level.is_none()
            || self.entity_on_active_level(entity)
    }

    pub fn spatial_zones(&self) -> impl Iterator<Item = SpatialZone<'_>> {
        self.entities.values().filter_map(|entity| {
            if !entity.online || !self.entity_on_active_level(entity) {
                return None;
            }
            let state = restrictor(entity.source_scop.as_ref()?)?;
            let kind = RestrictionKind::decode(state.restrictor_type)?;
            if !valid_geometry(entity, state) {
                return None;
            }
            Some(SpatialZone {
                id: entity.id,
                kind,
                shapes: &state.shapes,
                origin: entity.position,
                basis: entity_basis(entity.angle),
            })
        })
    }

    /// Check default restrictions independent of NPC-specific lists.
    pub fn default_navigation_allows(&self, destination: [f32; 3]) -> bool {
        !self.has_level_ai
            || default_destination_allowed(&self.spatial_zones().collect::<Vec<_>>(), destination)
    }
}

/// CSpaceRestriction::accessible keeps a point inside the union of out
/// restrictions and outside the union of in restrictions.
pub(super) fn default_destination_allowed(
    zones: &[SpatialZone<'_>],
    destination: [f32; 3],
) -> bool {
    let mut has_out = false;
    let mut inside_out = false;
    for zone in zones {
        match zone.kind {
            RestrictionKind::DefaultIn if zone.contains_point(destination) => return false,
            RestrictionKind::DefaultOut => {
                has_out = true;
                inside_out |= zone.contains_point(destination);
            }
            _ => {}
        }
    }
    !has_out || inside_out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alife_manager::{ScopAlifeKind, classify_alife_section};
    use xray_formats::scop::ScopSmartTerrainState;
    use xray_formats::spawns::{
        AlifeObjectState, INVALID_STORY_ID, LevelSpawnData, alife_object_flags,
    };

    fn packet(id: u16, restriction: u8, shapes: Vec<ServerShapeDef>) -> ScopAlifeEntity {
        ScopAlifeEntity::new(
            id,
            "smart_terrain",
            format!("zone_{id}"),
            [10.0, 0.0, 20.0],
            [0.0; 3],
            ScopAlifePayload::SmartTerrain(ScopSmartTerrainState::new(
                format!("zone_{id}"),
                AlifeSpaceRestrictorState {
                    alife: AlifeObjectState {
                        game_vertex_id: 0,
                        distance: 0.0,
                        direct_control: true,
                        level_vertex_id: 0,
                        flags: alife_object_flags::SWITCH_ONLINE,
                        custom_data: String::new(),
                        story_id: INVALID_STORY_ID,
                        spawn_story_id: INVALID_STORY_ID,
                        subclass_payload: Vec::new(),
                    },
                    shapes,
                    restrictor_type: restriction,
                    trailing: vec![1, 2, 3],
                },
            )),
        )
    }

    #[test]
    fn spatial_zone_spawn_transforms_boundaries_and_removal() {
        let box_shape = ServerShapeDef::Box([4., 0., 0., 0., 2., 0., 0., 0., 2., 2., 0., 0.]);
        let entity = packet(
            15,
            3,
            vec![
                box_shape,
                ServerShapeDef::Sphere {
                    center: [-5., 0., 0.],
                    radius: 2.,
                },
            ],
        );
        let spawn = LevelSpawnData {
            spawns: vec![entity.spawn.clone()],
        };
        let mut manager = AlifeManager::default();
        for _ in 0..2 {
            manager.seed_from_level_spawn("levels/l01_escape", &spawn);
        }
        manager.set_spatial_level("l01_escape", true);
        let zone = manager.spatial_zones().next().unwrap();
        assert_eq!(manager.spatial_zones().count(), 1);
        assert!(zone.contains_point([14., 0., 20.]));
        assert!(!zone.contains_point([14.01, 0., 20.]));
        assert!(zone.contains_point([3., 0., 20.]));
        assert!(!zone.contains_point([2.99, 0., 20.]));
        assert!(manager.default_navigation_allows([12., 0., 20.]));

        manager.entities.get_mut(&15).unwrap().angle[1] = std::f32::consts::FRAC_PI_2;
        let zone = manager.spatial_zones().next().unwrap();
        assert!(zone.contains_point([10., 0., 24.]));
        assert!(!zone.contains_point([10., 0., 24.01]));
        assert!(zone.contains_point([10., 0., 13.]));
        let exported = manager.export_to_scop(None);
        let bytes = exported.to_bytes().unwrap();
        let restored = AlifeManager::from_scop_bytes(&bytes).unwrap();
        assert_eq!(
            restored.entity(15).unwrap().angle[1],
            std::f32::consts::FRAC_PI_2
        );
        let stored = restored.entity(15).unwrap().source_scop.as_ref().unwrap();
        assert_eq!(restrictor(stored).unwrap(), restrictor(&entity).unwrap());
        manager.set_spatial_level("l02_garbage", true);
        assert_eq!(manager.spatial_zones().count(), 0);
        manager.set_spatial_level("l01_escape", true);
        assert!(manager.remove_entity(15).is_some());
        assert!(manager.remove_entity(15).is_none());
        assert_eq!(manager.spatial_zones().count(), 0);
    }

    #[test]
    fn spatial_zone_defaults_filter_alife_ticks_and_invalid_geometry_stays_inactive() {
        let shape = ServerShapeDef::Sphere {
            center: [0.; 3],
            radius: 1.,
        };
        let zone = packet(15, 2, vec![shape]);
        let mut npc = packet(16, 3, Vec::new()).spawn;
        npc.section = "sim_default_stalker".to_owned();
        npc.position = [7., 0., 20.];
        let invalid = packet(17, 1, vec![ServerShapeDef::Box([0.; 12])]);
        let mut manager = AlifeManager::default();
        manager.seed_from_level_spawn(
            "l01_escape",
            &LevelSpawnData {
                spawns: vec![zone.spawn, npc, invalid.spawn],
            },
        );
        manager.set_spatial_level("l01_escape", true);
        assert_eq!(manager.spatial_zones().count(), 1);
        manager.entities.get_mut(&16).unwrap().velocity = [3., 0., 0.];
        assert!(!manager.default_navigation_allows([10., 0., 20.]));
        manager.step(1.);
        assert_eq!(manager.entity(16).unwrap().position, [7., 0., 20.]);
        manager.set_spatial_level("l01_escape", false);
        manager.step(1.);
        assert_eq!(manager.entity(16).unwrap().position, [10., 0., 20.]);

        manager.set_spatial_level("l01_escape", true);
        manager.remove_entity(15);
        let mut out = packet(
            18,
            1,
            vec![ServerShapeDef::Sphere {
                center: [0.; 3],
                radius: 5.,
            }],
        );
        out.spawn.position[0] = 15.;
        manager.seed_from_level_spawn(
            "l01_escape",
            &LevelSpawnData {
                spawns: vec![out.spawn],
            },
        );
        assert!(!manager.default_navigation_allows([22., 0., 20.]));
        assert!(manager.default_navigation_allows([13., 0., 20.]));
        manager.step(1.);
        assert_eq!(manager.entity(16).unwrap().position, [13., 0., 20.]);
    }

    #[test]
    fn installed_spawn_supplies_real_zone_geometry() {
        let Some(root) = std::env::var_os("XRAY_ANOMALY_ROOT") else {
            return;
        };
        let vfs = xray_vfs::VirtualFileSystem::mount_game_root(root).unwrap();
        let archive = xray_formats::vfs_bridge::load_all_spawn_from_vfs(&vfs, "all").unwrap();
        let graph = archive.game_graph;
        let mut candidates = 0;
        for vertex in archive.spawns {
            let mut spawn = vertex.spawn;
            spawn.id = 15;
            if classify_alife_section(spawn.id, &spawn.section) != ScopAlifeKind::SmartTerrain {
                continue;
            }
            candidates += 1;
            let position = spawn.position;
            let state = match AlifeSpaceRestrictorState::parse(spawn.version, &spawn.state_payload)
            {
                Ok(state) if !state.shapes.is_empty() => state,
                _ => continue,
            };
            let Some(graph_vertex) = graph.vertices.get(usize::from(state.alife.game_vertex_id))
            else {
                continue;
            };
            let Some(level) = graph
                .header
                .levels
                .iter()
                .find(|level| level.id == graph_vertex.level_id)
            else {
                continue;
            };
            let mut manager = AlifeManager::default();
            manager.seed_from_level_spawn(
                &level.name,
                &LevelSpawnData {
                    spawns: vec![spawn],
                },
            );
            let save_bytes = manager.export_to_scop(None).to_bytes().unwrap();
            let mut manager = AlifeManager::from_scop_bytes(&save_bytes).unwrap();
            manager.game_graph = Some(graph.clone());
            manager.set_spatial_level(&level.name, true);
            // The probe controls online status to exercise containment of the restored record.
            manager.entities.get_mut(&15).unwrap().online = true;
            if let Some(zone) = manager.spatial_zones().next() {
                let center = match &state.shapes[0] {
                    ServerShapeDef::Sphere { center, .. } => *center,
                    ServerShapeDef::Box(matrix) => [matrix[9], matrix[10], matrix[11]],
                };
                let point = std::array::from_fn(|i| {
                    position[i] + (0..3).map(|j| zone.basis[j][i] * center[j]).sum::<f32>()
                });
                assert!(zone.contains_point(point));
                eprintln!(
                    "Verified {} at {:?}, {} shapes, level {}",
                    manager.entity(15).unwrap().name,
                    position,
                    state.shapes.len(),
                    level.name
                );
                return;
            }
        }
        panic!("no usable smart zone in {candidates} installed spawn records");
    }
}
