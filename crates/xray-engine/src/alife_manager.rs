//! ALife World Entity Spawn Manager & Savegame State Synchronizer (`xray-engine`).
//!
//! Wires host `.scop` world saves ([`ScopSaveFile`]), level static spawns ([`LevelSpawnData`]),
//! and co-op peer `.scoc` inventory/state saves ([`ScocFile`] / [`ScocPeerState`]) into the live
//! fixed-timestep simulation loop, generating and consuming [`xray_net::EntityDelta`] packets.

use std::collections::{BTreeMap, BTreeSet};

use crate::world_loader::WorldWeatherState;
use xray_formats::ai_graph::GameGraph;
use xray_formats::chunk::FormatError;
use xray_formats::savegames::{GameDateTime, SaveObjectRecord};
use xray_formats::scoc::{ScocFile, ScocInventoryItem, ScocPeerState};
use xray_formats::scop::{
    ScopActorStats, ScopAlifeEntity, ScopAlifeKind, ScopAlifePayload, ScopGraphAndQuests,
    ScopHeader, ScopSaveFile, ScopWeatherState, classify_alife_section,
};
use xray_formats::spawns::{
    AlifeObjectState, INVALID_OBJECT_ID, INVALID_STORY_ID, LevelSpawnData, M_UPDATE,
    alife_object_flags,
};
use xray_formats::vfs_bridge::{AssetLoadError, load_scoc_from_vfs, load_scop_save_from_vfs};
use xray_net::EntityDelta;
use xray_vfs::VirtualFileSystem;

/// xrCore CRandom::randI(). Each caller owns its stream.
fn rand_i(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(214013).wrapping_add(2531011);
    (*seed >> 16) & 0x7fff
}

mod items;
pub(crate) use items::{hand_grenade, throwable};
mod npc_combat;
mod npc_weapons;
pub(crate) use npc_combat::{CombatFrame, CombatOrder, StalkerWeaponMotion};
pub use npc_combat::{NpcCombatAction, NpcContact};
mod camp;
pub(crate) mod characters;
mod client_factory;
pub mod cordon;
mod level_objects;
mod lua_navigation;
mod online_offline;
mod online_routes;
mod spatial;
mod squads;
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Animpoint {
    pub cover: u16,
    pub state: String,
    pub clip: String,
    pub entry: Option<String>,
    pub exit: Option<(String, std::time::Duration)>,
    pub elapsed: std::time::Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HomeWalk {
    Normal,
    Injured,
    Smelling,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MonsterHome {
    pub injured: Option<(f32, f32)>,
    pub smelling_speed: Option<f32>,
    pub smelling: bool,
    pub smell_remaining: u8,
    pub radii: [f32; 3],
    pub speed: f32,
    pub goal: Option<u32>,
    pub seed: u32,
    pub pause: std::time::Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LocalJob {
    pub home: Option<MonsterHome>,
    pub animpoint: Option<Animpoint>,
    pub smart: u16,
    pub section: String,
    pub path: String,
    pub point: usize,
    pub look: Option<(String, usize)>,
    // Recomputed from the active Lua section and the saved look point.
    pub posture: Option<xray_script::WeaponPosture>,
    pub look_remaining: Option<std::time::Duration>,
}
pub use spatial::{RestrictionKind, SpatialZone};
pub use squads::SquadRegistrationError;

/// High-level simulation role of a live entity inside [`AlifeManager`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityRole {
    LocalHostActor,
    RemotePeerActor { slot: u8, nickname: String },
    Stalker,
    Mutant,
    SmartTerrain,
    PhysicsObject,
    SpaceRestrictor,
    InventoryBox,
    LevelChanger,
    AnomalousZone,
    SmartCover,
    OnlineOfflineGroup,
    Trader,
    Weapon,
    InventoryItem,
    DynamicObject,
}

impl EntityRole {
    pub fn from_scop_kind(kind: ScopAlifeKind) -> Self {
        match kind {
            ScopAlifeKind::Actor => Self::LocalHostActor,
            ScopAlifeKind::Stalker => Self::Stalker,
            ScopAlifeKind::Mutant => Self::Mutant,
            ScopAlifeKind::SmartTerrain => Self::SmartTerrain,
            ScopAlifeKind::PhysicsObject => Self::PhysicsObject,
            ScopAlifeKind::SpaceRestrictor => Self::SpaceRestrictor,
            ScopAlifeKind::InventoryBox => Self::InventoryBox,
            ScopAlifeKind::LevelChanger => Self::LevelChanger,
            ScopAlifeKind::AnomalousZone => Self::AnomalousZone,
            ScopAlifeKind::SmartCover => Self::SmartCover,
            ScopAlifeKind::OnlineOfflineGroup => Self::OnlineOfflineGroup,
            ScopAlifeKind::Trader => Self::Trader,
            ScopAlifeKind::Weapon => Self::Weapon,
            ScopAlifeKind::InventoryItem => Self::InventoryItem,
            ScopAlifeKind::DynamicObject => Self::DynamicObject,
        }
    }
}

/// Live runtime entity spawned from `.scop`, `level.spawn`, or co-op `.scoc` peer connection.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveAlifeEntity {
    pub id: u16,
    pub parent_id: u16,
    pub story_id: u32,
    pub name: String,
    pub section: String,
    pub role: EntityRole,
    pub kind: ScopAlifeKind,
    pub position: [f32; 3],
    pub angle: [f32; 3],
    pub velocity: [f32; 3],
    pub health: f32,
    pub online: bool,
    pub game_vertex_id: u16,
    pub level_vertex_id: u32,
    pub anim_state: u16,
    pub weapon_state: u16,
    pub visual_name: Option<String>,
    pub dirty_net_sync: bool,
    pub source_scop: Option<ScopAlifeEntity>,
}

/// A live registration must not overwrite an existing object or story binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityRegistrationError {
    InvalidId,
    DuplicateId(u16),
    DuplicateStoryId(u32),
}

/// Failure while assigning a server identity to an already constructed entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerRegistrationError {
    NoNewGameContext,
    ActorAlreadyRegistered,
    EntityNotRegistered(u16),
    EntityHasChildren(u16),
    InvalidItemOwner(u16),
    IdAllocation(crate::server_ids::IdError),
    Registry(EntityRegistrationError),
}

impl LiveAlifeEntity {
    /// Convert this entity's current transform, health, and anim state into a network delta.
    #[inline]
    pub fn to_entity_delta(&self, tick: u32) -> EntityDelta {
        EntityDelta {
            tick,
            entity_id: self.id,
            pos: self.position,
            yaw: self.angle[1],
            pitch: self.angle[0],
            vel: self.velocity,
            anim_state: self.anim_state,
            weapon_state: self.weapon_state,
            health: self.health,
        }
    }

    /// Construct a `LiveAlifeEntity` from a decoded host `.scop` ALife record.
    pub fn from_scop_entity(ent: &ScopAlifeEntity) -> Self {
        // CSE_ALifeCreatureActor::UPDATE_Read follows Spawn_Read and replaces o_Position.
        // Older synthetic records may have only the four-byte health update.
        let actor_update = if matches!(&ent.payload, ScopAlifePayload::Actor(_)) {
            xray_formats::spawns::AlifeActorUpdate::parse(&ent.update_payload).ok()
        } else {
            None
        };
        let visual_name = ent
            .payload
            .visual()
            .map(|v| v.visual_name.clone())
            .filter(|s| !s.is_empty());
        Self {
            id: ent.id(),
            parent_id: ent.parent_id(),
            story_id: ent.story_id(),
            name: ent.name().to_string(),
            section: ent.section().to_string(),
            role: EntityRole::from_scop_kind(ent.kind()),
            kind: ent.kind(),
            position: actor_update.map_or_else(|| ent.position(), |update| update.position),
            angle: ent.angle(),
            velocity: [0.0; 3],
            health: ent.health().unwrap_or(1.0),
            online: ent.is_online(),
            game_vertex_id: ent.game_vertex_id(),
            level_vertex_id: ent.level_vertex_id(),
            anim_state: 0,
            weapon_state: 0,
            visual_name,
            dirty_net_sync: false,
            source_scop: Some(ent.clone()),
        }
    }

    /// Synchronize mutated transform/health back into the preserved [`ScopAlifeEntity`] record.
    pub fn to_scop_entity(&self) -> Option<ScopAlifeEntity> {
        let mut cloned = self.source_scop.clone()?;
        cloned.spawn.id = self.id;
        cloned.spawn.position = self.position;
        cloned.spawn.angle = self.angle;
        cloned.spawn.parent_id = self.parent_id;
        if matches!(
            &cloned.payload,
            ScopAlifePayload::Actor(_) | ScopAlifePayload::Stalker(_) | ScopAlifePayload::Mutant(_)
        ) && cloned.update_payload.len() >= 4
        {
            cloned.update_payload[..4].copy_from_slice(&self.health.to_le_bytes());
        }
        if matches!(&cloned.payload, ScopAlifePayload::Actor(_)) {
            let complete_update =
                xray_formats::spawns::AlifeActorUpdate::parse(&cloned.update_payload).is_ok();
            if complete_update {
                for (index, coordinate) in self.position.iter().enumerate() {
                    let offset = 9 + index * 4;
                    cloned.update_payload[offset..offset + 4]
                        .copy_from_slice(&coordinate.to_le_bytes());
                }
            }
        }
        match &mut cloned.payload {
            ScopAlifePayload::Actor(s) => {
                s.creature.health = self.health;
                s.creature.base.alife.game_vertex_id = self.game_vertex_id;
                s.creature.base.alife.level_vertex_id = self.level_vertex_id;
            }
            ScopAlifePayload::OnlineOfflineGroup(s) => {
                s.alife.game_vertex_id = self.game_vertex_id;
                s.alife.level_vertex_id = self.level_vertex_id;
            }
            ScopAlifePayload::Stalker(s) => {
                s.human.monster.creature.health = self.health;
                s.human.monster.creature.base.alife.game_vertex_id = self.game_vertex_id;
                s.human.monster.creature.base.alife.level_vertex_id = self.level_vertex_id;
            }
            ScopAlifePayload::Mutant(s) => {
                s.monster.creature.health = self.health;
                s.monster.creature.base.alife.game_vertex_id = self.game_vertex_id;
                s.monster.creature.base.alife.level_vertex_id = self.level_vertex_id;
            }
            _ => {}
        }
        cloned.sync_state_payload();
        Some(cloned)
    }
}

/// Connected co-op peer state backed by a peer `.scoc` save (`ScocPeerState`).
#[derive(Debug, Clone, PartialEq)]
pub struct RemotePeerAvatar {
    pub slot: u8,
    pub entity_id: u16,
    pub nickname: String,
    pub lan_id: u64,
    pub peer_state: ScocPeerState,
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub velocity: [f32; 3],
    pub health: f32,
    pub anim_state: u16,
    pub weapon_state: u16,
    pub last_sync_tick: u32,
}

impl RemotePeerAvatar {
    /// Count peer inventory items loaded from `.scoc`.
    #[inline]
    pub fn inventory(&self) -> &[ScocInventoryItem] {
        &self.peer_state.inventory
    }

    /// Preferred `.ogf` visual path from `head_tbl.visual` (if present in peer `.scoc`).
    #[inline]
    pub fn visual_path(&self) -> Option<&str> {
        self.peer_state.head_tbl.visual.as_deref()
    }
}

/// Live ALife world state, host actor stats, quests, spawned objects, and co-op peer registry.
#[derive(Debug, Clone)]
pub struct AlifeManager {
    pub tick: u32,
    pub alife_version: u32,
    pub format_version: u32,
    pub spawn_name: String,
    pub spawn_guid: [u8; 16],
    pub level_id: Option<u8>,
    pub level_name: String,
    pub game_time_ms: u64,
    pub time_factor: f32,
    pub normal_time_factor: f32,
    pub host_actor_id: Option<u16>,
    pub actor_stats: ScopActorStats,
    pub graph_and_quests: ScopGraphAndQuests,
    pub(crate) character_catalog: Option<std::sync::Arc<characters::CharacterCatalog>>,
    pub(crate) patrol_paths: std::sync::Arc<BTreeMap<String, xray_formats::spawns::PatrolPath>>,
    pub(crate) local_jobs: BTreeMap<u16, LocalJob>,
    camp: camp::CampState,
    character_seed: u32,
    squad_sim: squads::SquadSimulation,
    online_routes: online_routes::OnlineRoutes,
    pub(crate) game_graph: Option<GameGraph>,
    new_game_spawns: Option<std::sync::Arc<xray_formats::spawns::AlifeSpawnArchive>>,
    new_game_spawn_roots: Vec<u16>,
    new_game_server_ids: Option<crate::server_ids::ServerIds>,
    can_register_objects: bool,
    graph_objects: BTreeMap<u8, BTreeSet<u16>>,
    scheduled_objects: BTreeSet<u16>,
    server_actor: Option<crate::actor::ServerActor>,
    server_items: BTreeMap<u16, crate::actor::ServerWeaponItem>,
    combat: npc_combat::CombatState,
    npc_weapons: BTreeMap<u16, npc_weapons::NpcWeapon>,
    // IDs retired since the last Lua publication, including same-tick reuse.
    retired_clients: BTreeSet<u16>,
    active_level: Option<String>,
    has_level_ai: bool,
    level_spawn_origins: BTreeMap<u16, String>,
    pub weather_snapshot: ScopWeatherState,
    pub extra_chunks: Vec<(u32, Vec<u8>)>,
    pub entities: BTreeMap<u16, LiveAlifeEntity>,
    pub story_id_index: BTreeMap<u32, u16>,
    pub remote_peers: BTreeMap<u16, RemotePeerAvatar>,
    next_dynamic_id: u16,
}

impl Default for AlifeManager {
    fn default() -> Self {
        Self {
            tick: 0,
            alife_version: xray_formats::scop::SCOP_ALIFE_VERSION,
            format_version: xray_formats::scop::SCOP_FORMAT_VERSION,
            spawn_name: "all".to_string(),
            spawn_guid: [0u8; 16],
            level_id: Some(0),
            level_name: "l01_escape".to_string(),
            game_time_ms: 0,
            time_factor: 10.0,
            normal_time_factor: 10.0,
            host_actor_id: None,
            actor_stats: ScopActorStats::default(),
            graph_and_quests: ScopGraphAndQuests::default(),
            character_catalog: None,
            patrol_paths: Default::default(),
            local_jobs: Default::default(),
            camp: Default::default(),
            character_seed: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos(),
            squad_sim: Default::default(),
            online_routes: Default::default(),
            game_graph: None,
            new_game_spawns: None,
            new_game_spawn_roots: Vec::new(),
            new_game_server_ids: None,
            can_register_objects: true,
            graph_objects: BTreeMap::new(),
            scheduled_objects: BTreeSet::new(),
            server_actor: None,
            server_items: BTreeMap::new(),
            combat: npc_combat::CombatState::default(),
            npc_weapons: BTreeMap::new(),
            retired_clients: BTreeSet::new(),
            active_level: None,
            has_level_ai: false,
            level_spawn_origins: BTreeMap::new(),
            weather_snapshot: ScopWeatherState::default(),
            extra_chunks: Vec::new(),
            entities: BTreeMap::new(),
            story_id_index: BTreeMap::new(),
            remote_peers: BTreeMap::new(),
            next_dynamic_id: 50_000,
        }
    }
}

impl AlifeManager {
    /// Load the stock spawn archive and graph used to initialize a new game.
    ///
    /// This establishes the original ALife world context only. It deliberately does not
    /// instantiate spawn templates or claim that a server/client actor is alive.
    pub fn load_new_game_spawn_context(
        vfs: &VirtualFileSystem,
        spawn_name: &str,
    ) -> Result<Self, AssetLoadError> {
        let mut manager = Self::default();
        let archive = manager.load_spawn_archive(vfs, spawn_name)?;
        manager.load_alife_time_config(vfs);
        manager.new_game_spawn_roots = Self::spawn_graph_roots(&archive);
        manager.new_game_spawns = Some(std::sync::Arc::new(archive));
        let mut ids = crate::server_ids::ServerIds::new();
        // CALifeUpdateManager::new_game reserves zero before spawning objects.
        ids.reserve(0).expect("zero is available in a new server");
        manager.new_game_server_ids = Some(ids);
        Ok(manager)
    }

    /// Read `[alife]` time settings from `configs/alife.ltx`, matching `CALifeTimeManager::init`.
    pub fn load_alife_time_config(&mut self, vfs: &VirtualFileSystem) {
        let Ok(doc) =
            xray_formats::vfs_bridge::load_ltx_tree_from_vfs(vfs, "configs/alife.ltx", &[])
        else {
            return;
        };
        self.squad_sim.configure(
            doc.read_str("alife", "switch_distance"),
            doc.read_str("alife", "switch_factor"),
        );
        if let Some(tf) = doc
            .read_str("alife", "time_factor")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
        {
            self.time_factor = tf;
        }
        if let Some(ntf) = doc
            .read_str("alife", "normal_time_factor")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
        {
            self.normal_time_factor = ntf;
        }
        if let (Some(date), Some(time)) = (
            doc.read_str("alife", "start_date"),
            doc.read_str("alife", "start_time"),
        ) {
            let mut d = date.split('.').filter_map(|p| p.trim().parse::<u32>().ok());
            let mut t = time.split(':').filter_map(|p| p.trim().parse::<u32>().ok());
            if let (Some(day), Some(month), Some(year), Some(hour), Some(minute), Some(second)) =
                (d.next(), d.next(), d.next(), t.next(), t.next(), t.next())
            {
                let dt = GameDateTime {
                    year,
                    month,
                    day,
                    hour,
                    minute,
                    second,
                    millisecond: 0,
                };
                self.game_time_ms = dt.to_game_time_ms();
            }
        }
    }

    pub fn can_register_objects(&self) -> bool {
        self.can_register_objects
    }

    pub fn set_can_register_objects(&mut self, value: bool) {
        self.can_register_objects = value;
    }

    pub fn server_actor(&self) -> Option<&crate::actor::ServerActor> {
        self.server_actor.as_ref()
    }

    pub fn server_actor_mut(&mut self) -> Option<&mut crate::actor::ServerActor> {
        self.server_actor.as_mut()
    }

    pub(crate) fn register_entity_if_missing_server_actor(
        &mut self,
        actor: crate::actor::ServerActor,
    ) {
        if self.server_actor.is_none() {
            self.host_actor_id = Some(actor.id);
            self.scheduled_objects.insert(actor.id);
            if let Some((level_id, _)) = self.resolve_level_for_game_vertex(actor.game_vertex_id) {
                self.graph_objects
                    .entry(level_id)
                    .or_default()
                    .insert(actor.id);
            }
            self.server_actor = Some(actor);
        }
    }

    pub fn server_item(&self, id: u16) -> Option<&crate::actor::ServerWeaponItem> {
        self.server_items.get(&id)
    }

    pub fn server_items(&self) -> &BTreeMap<u16, crate::actor::ServerWeaponItem> {
        &self.server_items
    }

    pub fn graph_objects_on_level(&self, level_id: u8) -> Option<&BTreeSet<u16>> {
        self.graph_objects.get(&level_id)
    }

    pub fn scheduled_objects(&self) -> &BTreeSet<u16> {
        &self.scheduled_objects
    }

    /// Resolve `(level_id, level_name)` from the loaded `game.graph` for `gvid`.
    pub fn resolve_level_for_game_vertex(&self, gvid: u16) -> Option<(u8, String)> {
        let graph = self.game_graph.as_ref()?;
        let vertex = graph.vertices.get(usize::from(gvid))?;
        let info = graph
            .header
            .levels
            .iter()
            .find(|level| level.id == vertex.level_id)?;
        Some((info.id, info.name.clone()))
    }

    /// Register a constructed `ServerActor` mirroring `CALifeSimulatorBase::create` + `register_object`.
    ///
    /// Assigns reserved ID `0` when no local actor exists yet, inserts into object, story,
    /// graph, and schedule registries, and fires `on_before_register` (plus `on_register`
    /// when `can_register_objects` is true).
    pub fn register_server_actor(
        &mut self,
        mut actor: crate::actor::ServerActor,
    ) -> Result<u16, ServerRegistrationError> {
        if self.host_actor_id.is_some() || self.server_actor.is_some() {
            return Err(ServerRegistrationError::ActorAlreadyRegistered);
        }
        let ids = self
            .new_game_server_ids
            .as_ref()
            .ok_or(ServerRegistrationError::NoNewGameContext)?;
        let mut next_ids = ids.clone();
        if !next_ids.is_reserved(0) {
            next_ids
                .reserve(0)
                .map_err(ServerRegistrationError::IdAllocation)?;
        }
        actor.id = 0;
        let _ = actor.on_before_register();
        let live = actor.to_live_entity();
        self.register_entity(live)
            .map_err(ServerRegistrationError::Registry)?;
        if let Some((level_id, _)) = self.resolve_level_for_game_vertex(actor.game_vertex_id) {
            self.graph_objects.entry(level_id).or_default().insert(0);
        }
        self.scheduled_objects.insert(0);
        if self.can_register_objects {
            let _ = actor.on_register();
        }
        self.new_game_server_ids = Some(next_ids);
        self.server_actor = Some(actor);
        Ok(0)
    }

    /// Register a constructed `ServerWeaponItem` mirroring `CALifeSimulatorBase::spawn_item` + `register_object`.
    pub fn register_server_item(
        &mut self,
        mut item: crate::actor::ServerWeaponItem,
    ) -> Result<u16, ServerRegistrationError> {
        if item.attached != (item.parent_id != INVALID_OBJECT_ID)
            || (item.attached
                && self
                    .server_actor
                    .as_ref()
                    .is_none_or(|a| a.id != item.parent_id)
                && !self
                    .entities
                    .get(&item.parent_id)
                    .is_some_and(|e| e.role == EntityRole::Stalker))
        {
            return Err(ServerRegistrationError::InvalidItemOwner(item.parent_id));
        }
        if item.parent_id != INVALID_OBJECT_ID && !self.entities.contains_key(&item.parent_id) {
            return Err(ServerRegistrationError::EntityNotRegistered(item.parent_id));
        }
        let ids = self
            .new_game_server_ids
            .as_ref()
            .ok_or(ServerRegistrationError::NoNewGameContext)?;
        let mut next_ids = ids.clone();
        let id = next_ids
            .allocate()
            .map_err(ServerRegistrationError::IdAllocation)?;
        item.id = id;
        if item.attached
            && self
                .server_actor
                .as_ref()
                .is_some_and(|a| a.children.contains(&id))
        {
            return Err(ServerRegistrationError::Registry(
                EntityRegistrationError::DuplicateId(id),
            ));
        }
        if item.spawn_id == INVALID_OBJECT_ID {
            item.format_name_replace();
        }
        item.sync_packet();
        item.lifecycle = crate::actor::ServerLifecycleState::BeforeRegister;
        let live = item.to_live_entity();
        self.register_entity(live)
            .map_err(ServerRegistrationError::Registry)?;
        if item.parent_id != INVALID_OBJECT_ID && item.attached {
            if let Some(actor) = self.server_actor.as_mut()
                && actor.id == item.parent_id
            {
                actor
                    .attach_child(id)
                    .expect("owner and new child validated");
            }
        } else if let Some((level_id, _)) = self.resolve_level_for_game_vertex(item.game_vertex_id)
        {
            self.graph_objects.entry(level_id).or_default().insert(id);
        }
        self.scheduled_objects.insert(id);
        if self.can_register_objects {
            item.lifecycle = if item.online {
                crate::actor::ServerLifecycleState::Online
            } else {
                crate::actor::ServerLifecycleState::Registered
            };
        }
        self.new_game_server_ids = Some(next_ids);
        self.server_items.insert(id, item);
        Ok(id)
    }

    /// Unregister and remove a constructed `ServerWeaponItem`, detaching it from its parent.
    pub fn unregister_server_item(
        &mut self,
        id: u16,
        time: u32,
    ) -> Result<crate::actor::ServerWeaponItem, ServerRegistrationError> {
        if !self.server_items.contains_key(&id) {
            return Err(ServerRegistrationError::EntityNotRegistered(id));
        }
        let ids = self
            .new_game_server_ids
            .as_ref()
            .ok_or(ServerRegistrationError::NoNewGameContext)?;
        let mut next_ids = ids.clone();
        next_ids
            .release(id, time)
            .map_err(ServerRegistrationError::IdAllocation)?;
        let mut item = self.server_items.remove(&id).expect("checked above");
        item.lifecycle = crate::actor::ServerLifecycleState::Unregistering;
        if let Some(actor) = self.server_actor.as_mut() {
            actor.detach_child(id);
        }
        for set in self.graph_objects.values_mut() {
            set.remove(&id);
        }
        self.scheduled_objects.remove(&id);
        let _ = self.remove_registry_entry(id);
        self.new_game_server_ids = Some(next_ids);
        item.lifecycle = crate::actor::ServerLifecycleState::Destroyed;
        Ok(item)
    }

    /// Unregister and destroy the constructed `ServerActor` (children must be removed first).
    pub fn unregister_server_actor(
        &mut self,
        time: u32,
    ) -> Result<crate::actor::ServerActor, ServerRegistrationError> {
        let Some(actor_id) = self.server_actor.as_ref().map(|a| a.id) else {
            return Err(ServerRegistrationError::EntityNotRegistered(0));
        };
        if self
            .server_actor
            .as_ref()
            .is_some_and(|a| !a.children.is_empty())
            || self
                .entities
                .values()
                .any(|entity| entity.parent_id == actor_id)
        {
            return Err(ServerRegistrationError::EntityHasChildren(actor_id));
        }
        let ids = self
            .new_game_server_ids
            .as_ref()
            .ok_or(ServerRegistrationError::NoNewGameContext)?;
        let mut next_ids = ids.clone();
        next_ids
            .release(actor_id, time)
            .map_err(ServerRegistrationError::IdAllocation)?;
        let mut actor = self.server_actor.take().expect("checked above");
        let _ = actor.on_unregister();
        for set in self.graph_objects.values_mut() {
            set.remove(&actor_id);
        }
        self.scheduled_objects.remove(&actor_id);
        let _ = self.remove_registry_entry(actor_id);
        self.new_game_server_ids = Some(next_ids);
        actor.mark_destroyed();
        Ok(actor)
    }

    /// Update graph registry when the registered actor changes game vertex (e.g. `ChangeLevel`).
    pub fn move_actor_graph_vertex(&mut self, new_gvid: u16, new_lvid: u32) {
        let Some(actor_id) = self.host_actor_id else {
            return;
        };
        for set in self.graph_objects.values_mut() {
            set.remove(&actor_id);
        }
        if let Some((level_id, level_name)) = self.resolve_level_for_game_vertex(new_gvid) {
            self.graph_objects
                .entry(level_id)
                .or_default()
                .insert(actor_id);
            self.level_id = Some(level_id);
            self.level_name = level_name;
        }
        if let Some(actor) = self.server_actor.as_mut() {
            actor.game_vertex_id = new_gvid;
            actor.level_vertex_id = new_lvid;
        }
        if let Some(ent) = self.entities.get_mut(&actor_id) {
            ent.game_vertex_id = new_gvid;
            ent.level_vertex_id = new_lvid;
        }
        let child_ids: Vec<u16> = self
            .server_items
            .iter_mut()
            .filter_map(|(&id, item)| {
                if item.parent_id == actor_id {
                    item.game_vertex_id = new_gvid;
                    item.level_vertex_id = new_lvid;
                    Some(id)
                } else {
                    None
                }
            })
            .collect();
        for id in child_ids {
            self.publish_item(id);
        }
        self.update_item_levels();
    }

    /// Move all registered server items attached to `parent_id` to `pos` and return their Lua sync metadata.
    pub fn reposition_server_items_for_parent(
        &mut self,
        parent_id: u16,
        pos: [f32; 3],
    ) -> Vec<(u16, u16, i32, String, [f32; 3], [f32; 3])> {
        let owner_vertex = self
            .entities
            .get(&parent_id)
            .filter(|entity| entity.role == EntityRole::Stalker)
            .map(|entity| (entity.game_vertex_id, entity.level_vertex_id));
        let synced: Vec<_> = self
            .server_items
            .values_mut()
            .filter(|item| item.parent_id == parent_id)
            .map(|item| {
                item.position = pos;
                if let Some((game, level)) = owner_vertex {
                    item.game_vertex_id = game;
                    item.level_vertex_id = level;
                }
                (
                    item.id,
                    item.parent_id,
                    item.script_clsid,
                    item.name.clone(),
                    item.position,
                    item.angle,
                )
            })
            .collect();
        for (id, ..) in &synced {
            self.publish_item(*id);
        }
        synced
    }

    /// Instantiate the stock actor template from the retained `all.spawn` archive,
    /// mirroring `CALifeUpdateManager::new_game` (starts in its original spawn vertex, e.g. `fake_start`).
    pub fn instantiate_new_game_actor_from_archive(
        &mut self,
        clsid: [u8; 8],
        script_clsid: i32,
    ) -> Result<u16, String> {
        let template = self
            .new_game_spawns
            .as_ref()
            .ok_or_else(|| "new-game spawn archive not loaded".to_string())?
            .spawns
            .iter()
            .find(|v| v.spawn.section == "actor")
            .cloned()
            .ok_or_else(|| "stock spawn archive contains no 'actor' vertex".to_string())?;
        let actor = crate::actor::ServerActor::from_spawn_template(&template, clsid, script_clsid)
            .map_err(|e| e.to_string())?;
        let initial_gvid = actor.game_vertex_id;
        let id = self
            .register_server_actor(actor)
            .map_err(|e| format!("failed to register server actor: {e:?}"))?;
        if let Some((level_id, level_name)) = self.resolve_level_for_game_vertex(initial_gvid) {
            self.level_id = Some(level_id);
            self.level_name = level_name;
        }
        Ok(id)
    }

    /// Finalize new-game registration (`can_register_objects = true` then `on_register()` / `on_spawn()`).
    pub fn finalize_new_game_registration(&mut self) {
        self.can_register_objects = true;
        if let Some(actor) = self.server_actor.as_mut() {
            let _ = actor.on_register();
            actor.on_spawn();
            if let Some(ent) = self.entities.get_mut(&actor.id) {
                ent.online = actor.online;
                ent.source_scop = actor.to_scop_entity();
            }
        }
        for item in self.server_items.values_mut() {
            if item.lifecycle == crate::actor::ServerLifecycleState::BeforeRegister {
                item.lifecycle = if item.online {
                    crate::actor::ServerLifecycleState::Online
                } else {
                    crate::actor::ServerLifecycleState::Registered
                };
            }
        }
    }

    /// The server ID allocator for a new-game context, if one has been initialized.
    pub fn new_game_server_ids(&self) -> Option<&crate::server_ids::ServerIds> {
        self.new_game_server_ids.as_ref()
    }

    /// Serialized templates retained for new-game spawn selection, not live entities.
    pub fn new_game_spawns(&self) -> Option<&xray_formats::spawns::AlifeSpawnArchive> {
        self.new_game_spawns.as_deref()
    }

    /// Root vertices of the retained new-game spawn graph.
    pub fn new_game_spawn_roots(&self) -> &[u16] {
        &self.new_game_spawn_roots
    }

    /// Root spawn graph vertices (all vertices less vertices targeted by an edge),
    /// matching CALifeSpawnRegistry::build_root_spawns. Does not select or spawn objects.
    pub fn spawn_graph_roots(archive: &xray_formats::spawns::AlifeSpawnArchive) -> Vec<u16> {
        let mut roots: std::collections::BTreeSet<u16> = archive
            .spawns
            .iter()
            .map(|vertex| vertex.spawn_id)
            .collect();
        for edge in &archive.edges {
            roots.remove(&edge.to);
        }
        roots.into_iter().collect()
    }
    /// Load the original spawn archive and retain its graph and identity.
    /// This does not instantiate spawn objects or create an ALife session.
    pub fn load_spawn_archive(
        &mut self,
        vfs: &VirtualFileSystem,
        name: &str,
    ) -> Result<xray_formats::spawns::AlifeSpawnArchive, AssetLoadError> {
        let archive = xray_formats::vfs_bridge::load_all_spawn_from_vfs(vfs, name)?;
        let mut graph_guid = [0u8; 16];
        graph_guid[..8].copy_from_slice(&archive.game_graph.header.guid[0].to_le_bytes());
        graph_guid[8..].copy_from_slice(&archive.game_graph.header.guid[1].to_le_bytes());
        if archive.header.graph_guid != graph_guid {
            return Err(
                FormatError::InvalidValue("spawn and game graph GUIDs do not match").into(),
            );
        }
        self.new_game_spawns = None;
        self.new_game_spawn_roots.clear();
        self.new_game_server_ids = None;
        self.spawn_name = name.to_owned();
        self.spawn_guid = archive.header.guid;
        self.attach_game_graph(archive.game_graph.clone());
        Ok(archive)
    }

    /// Borrow the game graph loaded for this ALife world, when available.
    pub fn game_graph(&self) -> Option<&xray_formats::ai_graph::GameGraph> {
        self.game_graph.as_ref()
    }

    /// Register a new live entity without replacing an existing registry entry.
    /// Save hydration uses `insert_entity` separately because it supports replacement.
    pub fn register_entity(
        &mut self,
        entity: LiveAlifeEntity,
    ) -> Result<(), EntityRegistrationError> {
        if entity.id == INVALID_OBJECT_ID {
            return Err(EntityRegistrationError::InvalidId);
        }
        if self.entities.contains_key(&entity.id) {
            return Err(EntityRegistrationError::DuplicateId(entity.id));
        }
        if entity.story_id != INVALID_STORY_ID && self.story_id_index.contains_key(&entity.story_id)
        {
            return Err(EntityRegistrationError::DuplicateStoryId(entity.story_id));
        }
        self.insert_entity(entity);
        Ok(())
    }

    /// Assign a server ID to an already constructed object and register it.
    ///
    /// This does not construct an object or run CSE lifecycle callbacks. The caller
    /// must supply a real constructed object. The first local actor uses the ID zero
    /// reserved by `new_game`; other objects use the server generator.
    pub fn register_constructed_server_entity(
        &mut self,
        mut entity: LiveAlifeEntity,
    ) -> Result<u16, ServerRegistrationError> {
        let is_actor = matches!(entity.role, EntityRole::LocalHostActor);
        if is_actor && self.host_actor_id.is_some() {
            return Err(ServerRegistrationError::ActorAlreadyRegistered);
        }
        let ids = self
            .new_game_server_ids
            .as_ref()
            .ok_or(ServerRegistrationError::NoNewGameContext)?;
        let mut next_ids = ids.clone();
        let id = if is_actor {
            if !next_ids.is_reserved(0) {
                next_ids
                    .reserve(0)
                    .map_err(ServerRegistrationError::IdAllocation)?;
            }
            0
        } else {
            next_ids
                .allocate()
                .map_err(ServerRegistrationError::IdAllocation)?
        };
        entity.id = id;
        self.register_entity(entity)
            .map_err(ServerRegistrationError::Registry)?;
        self.new_game_server_ids = Some(next_ids);
        Ok(id)
    }

    /// Remove a server-registered object after its external lifecycle has completed.
    /// Child objects must be released first. `time` is the server's async clock in ms.
    pub fn remove_constructed_server_entity(
        &mut self,
        id: u16,
        time: u32,
    ) -> Result<LiveAlifeEntity, ServerRegistrationError> {
        if !self.entities.contains_key(&id) {
            return Err(ServerRegistrationError::EntityNotRegistered(id));
        }
        if self.entities.values().any(|entity| entity.parent_id == id) {
            return Err(ServerRegistrationError::EntityHasChildren(id));
        }
        if self.server_items.contains_key(&id) {
            let live = self.entities[&id].clone();
            self.unregister_server_item(id, time)?;
            return Ok(live);
        }
        if self
            .server_actor
            .as_ref()
            .is_some_and(|actor| actor.id == id)
        {
            let live = self.entities[&id].clone();
            self.unregister_server_actor(time)?;
            return Ok(live);
        }
        let ids = self
            .new_game_server_ids
            .as_ref()
            .ok_or(ServerRegistrationError::NoNewGameContext)?;
        let mut next_ids = ids.clone();
        next_ids
            .release(id, time)
            .map_err(ServerRegistrationError::IdAllocation)?;
        let entity = self.remove_entity(id).expect("entity checked above");
        self.new_game_server_ids = Some(next_ids);
        Ok(entity)
    }

    /// Construct a fresh manager from a parsed host [`ScopSaveFile`].
    pub fn from_scop(scop: &ScopSaveFile) -> Self {
        let mut mgr = Self {
            tick: 0,
            alife_version: scop.header.alife_version,
            format_version: scop.header.format_version,
            spawn_name: scop.header.spawn_name.clone(),
            spawn_guid: scop.header.spawn_guid,
            level_id: scop.header.level_id,
            level_name: scop.header.level_name.clone(),
            game_time_ms: scop.header.game_time.game_time_ms,
            time_factor: scop.header.game_time.time_factor,
            normal_time_factor: scop.header.game_time.normal_time_factor,
            host_actor_id: None,
            actor_stats: scop.header.actor_stats.clone(),
            graph_and_quests: scop.graph_and_quests.clone(),
            character_catalog: None,
            patrol_paths: Default::default(),
            local_jobs: Default::default(),
            camp: Default::default(),
            character_seed: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos(),
            squad_sim: Default::default(),
            online_routes: Default::default(),
            game_graph: None,
            new_game_spawns: None,
            new_game_spawn_roots: Vec::new(),
            new_game_server_ids: None,
            can_register_objects: true,
            graph_objects: BTreeMap::new(),
            scheduled_objects: BTreeSet::new(),
            server_actor: None,
            server_items: BTreeMap::new(),
            combat: npc_combat::CombatState::default(),
            npc_weapons: BTreeMap::new(),
            retired_clients: BTreeSet::new(),
            active_level: None,
            has_level_ai: false,
            level_spawn_origins: BTreeMap::new(),
            weather_snapshot: scop.weather.clone(),
            extra_chunks: scop.extra_chunks.clone(),
            entities: BTreeMap::new(),
            story_id_index: BTreeMap::new(),
            remote_peers: BTreeMap::new(),
            next_dynamic_id: 50_000,
        };

        for ent in &scop.entities {
            let live = LiveAlifeEntity::from_scop_entity(ent);
            mgr.insert_entity(live);
        }

        mgr.restore_squads();
        mgr.restore_combat_memory();
        mgr.restore_scheduled_objects();
        mgr
    }

    /// Parse compressed or uncompressed `.scop` bytes into a live [`AlifeManager`].
    pub fn from_scop_bytes(bytes: &[u8]) -> Result<Self, FormatError> {
        let scop = ScopSaveFile::parse(bytes)?;
        Self::checked_save(&scop)
    }

    /// Stream a `.scop` host savegame directly from [`VirtualFileSystem`].
    pub fn load_from_vfs(
        vfs: &VirtualFileSystem,
        scop_vpath: &str,
    ) -> Result<Self, AssetLoadError> {
        let scop = load_scop_save_from_vfs(vfs, scop_vpath)?;
        Ok(Self::checked_save(&scop)?)
    }

    fn checked_save(scop: &ScopSaveFile) -> Result<Self, FormatError> {
        let mut ids = BTreeSet::new();
        if scop
            .entities
            .iter()
            .any(|e| e.id() == INVALID_OBJECT_ID || !ids.insert(e.id()))
        {
            return Err(FormatError::InvalidValue(
                "invalid or duplicate saved ALife id",
            ));
        }
        Ok(Self::from_scop(scop))
    }

    /// Restore the world graph referenced by a native save.
    pub fn restore_game_graph(&mut self, vfs: &VirtualFileSystem) {
        let Ok(graph) =
            xray_formats::vfs_bridge::load_spawn_game_graph_from_vfs(vfs, &self.spawn_name)
        else {
            return;
        };
        if self.level_name.is_empty()
            && let Some(actor) = self.host_actor()
            && let Some(vertex) = graph.vertices.get(usize::from(actor.game_vertex_id))
            && let Some(info) = graph
                .header
                .levels
                .iter()
                .find(|level| level.id == vertex.level_id)
        {
            eprintln!(
                "[engine] Auto-resolved level from all.spawn game.graph (gvid {}): {}",
                actor.game_vertex_id, info.name
            );
            self.level_id = Some(info.id);
            self.level_name = info.name.clone();
        }
        if let Ok(doc) =
            xray_formats::vfs_bridge::load_ltx_tree_from_vfs(vfs, "configs/alife.ltx", &[])
        {
            self.squad_sim.configure(
                doc.read_str("alife", "switch_distance"),
                doc.read_str("alife", "switch_factor"),
            );
        }
        self.attach_game_graph(graph);
    }

    /// Attach the matching spawn graph after loading a save and rebuild squad routes.
    pub fn attach_game_graph(&mut self, graph: GameGraph) {
        self.game_graph = Some(graph);
        self.rebuild_squad_routes();
    }

    /// Insert or replace an entity while maintaining `host_actor_id`, `story_id_index`, and `next_dynamic_id`.
    ///
    /// Replacing with the same story/section/role keeps combat state; level pins are preserved when set.
    /// For new spawns, call [`AlifeManager::set_entity_level_origin`] after insert so switches and combat see the correct level.
    pub fn insert_entity(&mut self, entity: LiveAlifeEntity) {
        let pinned_level = self.level_spawn_origins.get(&entity.id).cloned();
        if let Some(previous) = self.entities.get(&entity.id) {
            self.retired_clients.insert(entity.id);
            self.online_routes.retire(entity.id);
            self.combat.drop_pending_contacts_to(entity.id);
            let same_identity = previous.story_id == entity.story_id
                && previous.section == entity.section
                && previous.role == entity.role;
            if !same_identity {
                self.combat.remove(entity.id);
            }
            if self.story_id_index.get(&previous.story_id) == Some(&entity.id) {
                self.story_id_index.remove(&previous.story_id);
            }
            if self.host_actor_id == Some(entity.id) {
                self.host_actor_id = None;
            }
        }
        if matches!(entity.role, EntityRole::LocalHostActor) || entity.id == 0 {
            self.host_actor_id = Some(entity.id);
        }
        if entity.story_id != INVALID_STORY_ID {
            self.story_id_index.insert(entity.story_id, entity.id);
        }
        if entity.id >= self.next_dynamic_id && entity.id < INVALID_OBJECT_ID {
            self.next_dynamic_id = entity.id.saturating_add(1);
        }
        if let Some(level) = pinned_level {
            self.level_spawn_origins.insert(entity.id, level);
        } else {
            self.level_spawn_origins.remove(&entity.id);
        }
        self.track_squad(&entity);
        self.entities.insert(entity.id, entity);
    }

    pub fn remove_entity(&mut self, id: u16) -> Option<LiveAlifeEntity> {
        if self.server_items.values().any(|it| it.parent_id == id) {
            return None;
        }
        if self.server_items.contains_key(&id)
            || self.server_actor.as_ref().is_some_and(|a| a.id == id)
        {
            return self.remove_constructed_server_entity(id, self.tick).ok();
        }
        self.remove_registry_entry(id)
    }

    fn remove_registry_entry(&mut self, id: u16) -> Option<LiveAlifeEntity> {
        let entity = self.entities.remove(&id)?;
        self.retired_clients.insert(id);
        self.online_routes.retire(id);
        self.scheduled_objects.remove(&id);
        for entries in self.graph_objects.values_mut() {
            entries.remove(&id);
        }
        self.combat.remove(id);
        self.camp.leaving.remove(&id);
        if let Some(ScopAlifePayload::Stalker(state)) =
            entity.source_scop.as_ref().map(|r| &r.payload)
        {
            let key = &state.human.trader.specific_character;
            if !key.is_empty()
                && !self.entities.values().any(|other| {
                    matches!(other.source_scop.as_ref().map(|r| &r.payload),
                    Some(ScopAlifePayload::Stalker(s)) if &s.human.trader.specific_character == key)
                })
            {
                self.graph_and_quests
                    .registries
                    .specific_characters
                    .retain(|(id, _)| id != key);
            }
        }
        if matches!(
            entity.role,
            EntityRole::LocalHostActor
                | EntityRole::RemotePeerActor { .. }
                | EntityRole::Stalker
                | EntityRole::Trader
        ) {
            let relations = &mut self.graph_and_quests.registries.character_relations;
            relations.retain_mut(|(owner, data)| {
                if *owner == id {
                    return false;
                }
                data.personal.retain(|(target, _)| *target != id);
                !data.personal.is_empty() || !data.communities.is_empty()
            });
        }

        if matches!(entity.role, EntityRole::Stalker | EntityRole::Mutant) {
            self.unregister_squad_member(id);
        } else if let Some(group) = Self::squad_state(&entity) {
            self.squad_sim.groups.remove(&id);
            for &member in &group.member_ids {
                self.restore_independent_squad_member(member);
            }
        }
        self.npc_weapons
            .retain(|owner, active| *owner != id && active.id != id);
        self.level_spawn_origins.remove(&id);
        self.remote_peers.remove(&id);
        if self.host_actor_id == Some(id) {
            self.host_actor_id = None;
        }
        if self.story_id_index.get(&entity.story_id) == Some(&id) {
            self.story_id_index.remove(&entity.story_id);
        }
        Some(entity)
    }

    pub(crate) fn notify_combat_death(&mut self, id: u16) {
        let Some(entity) = self.entities.get_mut(&id) else {
            return;
        };
        if !matches!(entity.role, EntityRole::Stalker | EntityRole::Mutant) {
            return;
        }
        entity.velocity = [0.; 3];
        self.online_routes.retire(id);
        self.combat.remove(id);
        self.npc_weapons.remove(&id);
        self.unregister_squad_member(id);
    }

    /// Allocate the next free entity ID below [`INVALID_OBJECT_ID`] (`0xFFFF`).
    pub fn allocate_entity_id(&mut self) -> u16 {
        self.try_allocate_entity_id()
            .expect("ALife entity ID space exhausted")
    }

    /// Return `None` when all non-reserved IDs are occupied, without looping forever.
    pub fn try_allocate_entity_id(&mut self) -> Option<u16> {
        let mut candidate = self.next_dynamic_id.max(1);
        for _ in 1..INVALID_OBJECT_ID {
            if candidate == INVALID_OBJECT_ID {
                candidate = 1;
            }
            if !self.entities.contains_key(&candidate) {
                self.next_dynamic_id = candidate.saturating_add(1);
                return Some(candidate);
            }
            candidate = candidate.saturating_add(1);
        }
        None
    }

    /// Seed initial world entities from a level's static `level.spawn` packets when starting without `.scop`.
    pub fn seed_from_level_spawn(&mut self, level_name: &str, spawn: &LevelSpawnData) {
        self.level_name = level_name.to_string();
        let origin = crate::level_transition::canonical_level_name(level_name);
        for pkt in &spawn.spawns {
            // CSE_ALifeGraphPoint has a separate STATE layout. It is an AI
            // graph marker, not a dynamic object with a story ID.
            if pkt.is_graph_point() {
                continue;
            }
            let kind = classify_alife_section(pkt.id, &pkt.section);
            // A compiled actor marker is not a second local player.
            if kind == ScopAlifeKind::Actor && self.host_actor_id.is_some() {
                continue;
            }
            let decoded_state = pkt.decode_alife_state().unwrap_or(AlifeObjectState {
                game_vertex_id: 0,
                distance: 0.0,
                direct_control: true,
                level_vertex_id: 0,
                flags: alife_object_flags::VISIBLE_FOR_AI | alife_object_flags::SWITCH_ONLINE,
                custom_data: String::new(),
                story_id: INVALID_STORY_ID,
                spawn_story_id: INVALID_STORY_ID,
                subclass_payload: Vec::new(),
            });
            let spatial = matches!(
                kind,
                ScopAlifeKind::SmartTerrain | ScopAlifeKind::SpaceRestrictor
            );
            if spatial
                && self.level_spawn_origins.get(&pkt.id) == Some(&origin)
                && self
                    .entities
                    .get(&pkt.id)
                    .and_then(|entity| entity.source_scop.as_ref())
                    .is_some_and(|entity| entity.spawn == *pkt)
            {
                continue;
            }
            let entity_id = if pkt.id == INVALID_OBJECT_ID || self.entities.contains_key(&pkt.id) {
                let Some(id) = self.try_allocate_entity_id() else {
                    eprintln!(
                        "[alife] Cannot register {}: entity ID space exhausted",
                        pkt.section
                    );
                    break;
                };
                id
            } else {
                pkt.id
            };
            let creature = matches!(kind, ScopAlifeKind::Stalker | ScopAlifeKind::Mutant);
            if spatial || creature {
                let mut packet = pkt.clone();
                packet.id = entity_id;
                let record = SaveObjectRecord {
                    spawn: packet,
                    update_msg_id: M_UPDATE,
                    update_payload: Vec::new(),
                };
                let decoded = ScopAlifeEntity::from_save_object(&record).ok();
                let live = decoded.as_ref().and_then(|source| {
                    if spatial {
                        Self::validated_spatial_entity(source)
                    } else {
                        (source.kind() == kind).then(|| LiveAlifeEntity::from_scop_entity(source))
                    }
                });
                if let Some(live) = live {
                    match self.register_entity(live) {
                        Ok(()) => {
                            self.level_spawn_origins.insert(entity_id, origin.clone());
                        }
                        Err(error) => {
                            eprintln!("[alife] Cannot register {}: {error:?}", pkt.section)
                        }
                    }
                    continue;
                }
                eprintln!(
                    "[alife] Cannot activate typed spawn {} ({})",
                    pkt.section, pkt.id
                );
                // Retain the existing entity fallback for damaged packets.
            }
            let online = (decoded_state.flags & alife_object_flags::SWITCH_ONLINE) != 0
                || kind == ScopAlifeKind::Actor;
            let live = LiveAlifeEntity {
                id: entity_id,
                parent_id: pkt.parent_id,
                story_id: decoded_state.story_id,
                name: pkt.name_replace.clone(),
                section: pkt.section.clone(),
                role: EntityRole::from_scop_kind(kind),
                kind,
                position: pkt.position,
                angle: pkt.angle,
                velocity: [0.0; 3],
                health: 1.0,
                online,
                game_vertex_id: decoded_state.game_vertex_id,
                level_vertex_id: decoded_state.level_vertex_id,
                anim_state: 0,
                weapon_state: 0,
                visual_name: None,
                dirty_net_sync: false,
                source_scop: None,
            };
            match self.register_entity(live) {
                Ok(()) => {
                    self.level_spawn_origins.insert(entity_id, origin.clone());
                }
                Err(error) => eprintln!("[alife] Cannot register {}: {error:?}", pkt.section),
            }
        }
    }

    /// Attach a connected co-op peer's `.scoc` state and spawn/update their `RemotePeerActor` entity.
    pub fn attach_peer_scoc(
        &mut self,
        slot: u8,
        nickname: impl Into<String>,
        lan_id: u64,
        scoc: &ScocFile,
    ) -> u16 {
        let nickname = nickname.into();
        let peer_state = scoc.extract_peer_state();

        // Reuse existing avatar entity if this co-op slot reconnects.
        if let Some((&existing_id, _)) = self.remote_peers.iter().find(|(_, p)| p.slot == slot) {
            if let Some(avatar) = self.remote_peers.get_mut(&existing_id) {
                avatar.nickname = nickname.clone();
                avatar.lan_id = lan_id;
                avatar.peer_state = peer_state.clone();
                avatar.last_sync_tick = self.tick;
            }
            if let Some(ent) = self.entities.get_mut(&existing_id) {
                ent.name = nickname.clone();
                ent.role = EntityRole::RemotePeerActor { slot, nickname };
                ent.visual_name = peer_state.head_tbl.visual.clone();
                ent.online = true;
            }
            return existing_id;
        }

        let entity_id = self.allocate_entity_id();
        let spawn_pos = self
            .host_actor()
            .map(|a| {
                [
                    a.position[0] + 1.5 * f32::from(slot),
                    a.position[1],
                    a.position[2],
                ]
            })
            .unwrap_or([0.0, 0.0, 0.0]);
        let visual_name = peer_state.head_tbl.visual.clone();

        let avatar = RemotePeerAvatar {
            slot,
            entity_id,
            nickname: nickname.clone(),
            lan_id,
            peer_state,
            position: spawn_pos,
            yaw: 0.0,
            pitch: 0.0,
            velocity: [0.0; 3],
            health: 1.0,
            anim_state: 0,
            weapon_state: 0,
            last_sync_tick: self.tick,
        };
        self.remote_peers.insert(entity_id, avatar);

        let entity = LiveAlifeEntity {
            id: entity_id,
            parent_id: INVALID_OBJECT_ID,
            story_id: INVALID_STORY_ID,
            name: nickname.clone(),
            section: "actor_coop_peer".to_string(),
            role: EntityRole::RemotePeerActor { slot, nickname },
            kind: ScopAlifeKind::Stalker,
            position: spawn_pos,
            angle: [0.0; 3],
            velocity: [0.0; 3],
            health: 1.0,
            online: true,
            game_vertex_id: self.host_actor().map_or(0, |a| a.game_vertex_id),
            level_vertex_id: self.host_actor().map_or(0, |a| a.level_vertex_id),
            anim_state: 0,
            weapon_state: 0,
            visual_name,
            dirty_net_sync: true,
            source_scop: None,
        };
        self.insert_entity(entity);
        entity_id
    }

    /// Parse raw `.scoc` bytes and attach the peer avatar into this manager.
    pub fn attach_peer_scoc_bytes(
        &mut self,
        slot: u8,
        nickname: impl Into<String>,
        lan_id: u64,
        bytes: &[u8],
    ) -> Result<u16, FormatError> {
        let scoc = ScocFile::parse(bytes)?;
        Ok(self.attach_peer_scoc(slot, nickname, lan_id, &scoc))
    }

    /// Stream a `.scoc` file from VFS and attach the peer avatar into this manager.
    pub fn attach_peer_scoc_from_vfs(
        &mut self,
        vfs: &VirtualFileSystem,
        scoc_vpath: &str,
        slot: u8,
        nickname: impl Into<String>,
        lan_id: u64,
    ) -> Result<u16, AssetLoadError> {
        let scoc = load_scoc_from_vfs(vfs, scoc_vpath)?;
        Ok(self.attach_peer_scoc(slot, nickname, lan_id, &scoc))
    }

    /// Update the local host actor transform from the first-person camera controller.
    pub fn set_host_camera_transform(
        &mut self,
        position: [f32; 3],
        yaw: f32,
        pitch: f32,
        velocity: [f32; 3],
    ) {
        self.actor_stats.position = position;
        self.actor_stats.angles = [pitch, yaw, 0.0];
        let Some(actor_id) = self.host_actor_id else {
            return;
        };
        if let Some(actor) = self.server_actor.as_mut()
            && actor.id == actor_id
        {
            actor.position = position;
            actor.angle = [pitch, yaw, 0.0];
            actor.torso = [pitch, yaw, 0.0];
        }
        if let Some(actor) = self.entities.get_mut(&actor_id) {
            let moved = (actor.position[0] - position[0]).abs() > 1e-4
                || (actor.position[1] - position[1]).abs() > 1e-4
                || (actor.position[2] - position[2]).abs() > 1e-4
                || (actor.angle[1] - yaw).abs() > 1e-4
                || (actor.angle[0] - pitch).abs() > 1e-4;
            actor.position = position;
            actor.angle = [pitch, yaw, 0.0];
            actor.velocity = velocity;
            if moved {
                actor.dirty_net_sync = true;
            }
        }
    }

    /// Drain all dirty entity transforms ready to transmit via [`xray_net::HostSession`] or `ClientSession`.
    pub fn collect_outgoing_deltas(&mut self) -> Vec<EntityDelta> {
        let tick = self.tick;
        let mut deltas = Vec::new();
        for ent in self.entities.values_mut() {
            if ent.dirty_net_sync {
                deltas.push(ent.to_entity_delta(tick));
                ent.dirty_net_sync = false;
            }
        }
        deltas
    }

    /// Apply an incoming network [`EntityDelta`] to a remote peer avatar or live ALife entity.
    pub fn apply_network_delta(&mut self, delta: &EntityDelta) -> bool {
        let mut applied = false;
        if let Some(avatar) = self.remote_peers.get_mut(&delta.entity_id) {
            avatar.position = delta.pos;
            avatar.yaw = delta.yaw;
            avatar.pitch = delta.pitch;
            avatar.velocity = delta.vel;
            avatar.health = delta.health;
            avatar.anim_state = delta.anim_state;
            avatar.weapon_state = delta.weapon_state;
            avatar.last_sync_tick = delta.tick;
            applied = true;
        }
        if let Some(ent) = self.entities.get_mut(&delta.entity_id) {
            ent.position = delta.pos;
            ent.angle = [delta.pitch, delta.yaw, 0.0];
            ent.velocity = delta.vel;
            ent.health = delta.health;
            ent.anim_state = delta.anim_state;
            ent.weapon_state = delta.weapon_state;
            applied = true;
        }
        applied
    }

    /// Advance the fixed-timestep ALife simulation tick and game clock.
    pub fn step(&mut self, fixed_dt: f32) {
        self.tick = self.tick.wrapping_add(1);
        if fixed_dt.is_finite() && fixed_dt > 0.0 {
            let delta_game_ms = (fixed_dt * self.time_factor * 1000.0).round().max(0.0) as u64;
            self.game_time_ms = self.game_time_ms.saturating_add(delta_game_ms);
        }

        if !fixed_dt.is_finite() || fixed_dt <= 0.0 {
            return;
        }
        // Check moves against the transforms at the beginning of this simulation step.
        let mut moves = Vec::new();
        let mut zones = None;
        for entity in self.entities.values() {
            if !entity.online
                || (matches!(entity.role, EntityRole::Stalker | EntityRole::Mutant)
                    && entity.health <= 0.)
                || self.combat.drives(entity.id)
                || entity.role == EntityRole::LocalHostActor
                || entity.velocity == [0.0; 3]
            {
                continue;
            }
            let destination =
                std::array::from_fn(|i| entity.position[i] + entity.velocity[i] * fixed_dt);
            if self.has_level_ai
                && matches!(entity.role, EntityRole::Stalker | EntityRole::Mutant)
                && self.entity_on_active_level(entity)
                && !spatial::default_destination_allowed(
                    zones.get_or_insert_with(|| self.spatial_zones().collect::<Vec<_>>()),
                    destination,
                )
            {
                continue;
            }
            moves.push((entity.id, destination));
        }
        for (id, destination) in moves {
            let entity = self
                .entities
                .get_mut(&id)
                .expect("entity belongs to this step");
            entity.position = destination;
            if !matches!(entity.role, EntityRole::RemotePeerActor { .. }) {
                entity.dirty_net_sync = true;
            }
            if entity.role == EntityRole::Stalker {
                self.reposition_server_items_for_parent(id, destination);
            }
        }
        self.step_squads(fixed_dt);
    }

    /// Current calendar date/time derived from `game_time_ms`.
    pub fn game_date_time(&self) -> GameDateTime {
        GameDateTime::from_game_time_ms(self.game_time_ms)
    }

    /// Borrow the local host actor entity (`ID = 0` or `ScopAlifeKind::Actor`).
    pub fn host_actor(&self) -> Option<&LiveAlifeEntity> {
        self.host_actor_id.and_then(|id| self.entities.get(&id))
    }

    /// Borrow any live entity by ALife object ID.
    pub fn entity(&self, id: u16) -> Option<&LiveAlifeEntity> {
        self.entities.get(&id)
    }

    /// Lookup an entity by its unique story ID.
    pub fn find_by_story_id(&self, story_id: u32) -> Option<&LiveAlifeEntity> {
        let id = *self.story_id_index.get(&story_id)?;
        self.entities.get(&id)
    }

    /// Lookup a connected co-op peer avatar by assigned network slot.
    pub fn peer_by_slot(&self, slot: u8) -> Option<&RemotePeerAvatar> {
        self.remote_peers.values().find(|p| p.slot == slot)
    }

    /// Count currently online ALife entities.
    pub fn online_entity_count(&self) -> usize {
        self.entities.values().filter(|e| e.online).count()
    }

    /// Return all live entities matching `kind`.
    pub fn entities_by_kind(&self, kind: ScopAlifeKind) -> Vec<&LiveAlifeEntity> {
        self.entities.values().filter(|e| e.kind == kind).collect()
    }

    /// Export live world, host actor, quest, and weather state back into a [`ScopSaveFile`].
    pub fn export_to_scop(&self, weather: Option<&WorldWeatherState>) -> ScopSaveFile {
        let mut header = ScopHeader {
            alife_version: self.alife_version,
            format_version: self.format_version,
            spawn_name: self.spawn_name.clone(),
            spawn_guid: self.spawn_guid,
            level_id: self.level_id,
            level_name: self.level_name.clone(),
            game_time: xray_formats::savegames::SaveGameTime {
                game_time_ms: self.game_time_ms,
                time_factor: self.time_factor,
                normal_time_factor: self.normal_time_factor,
            },
            actor_stats: self.actor_stats.clone(),
        };
        if let Some(actor) = self.host_actor() {
            header.actor_stats.position = actor.position;
            header.actor_stats.angles = actor.angle;
            header.actor_stats.health = actor.health;
        }
        if let Some(srv) = self.server_actor.as_ref() {
            header.actor_stats.money = srv.money;
            header.actor_stats.rank = srv.rank;
            header.actor_stats.reputation = srv.reputation;
            header.actor_stats.community_index = srv.community_index;
            header.actor_stats.actor_name = srv.character_name.clone();
        }

        let mut scop_entities = Vec::new();
        for ent in self.entities.values() {
            if self
                .server_items
                .get(&ent.id)
                .is_some_and(|s| s.class() == "II_BOLT" && s.thrown.is_some())
            {
                // CBolt missiles are temporary and CSE_ALifeItemBolt::can_save is false.
                continue;
            }
            if matches!(ent.role, EntityRole::RemotePeerActor { .. }) {
                // Co-op peer state persists to each client's `.scoc`, not host world `.scop`.
                continue;
            }
            if let Some(updated) = ent.to_scop_entity() {
                scop_entities.push(updated);
            } else {
                let fallback_alife = AlifeObjectState {
                    game_vertex_id: ent.game_vertex_id,
                    distance: 0.0,
                    direct_control: true,
                    level_vertex_id: ent.level_vertex_id,
                    flags: if ent.online {
                        alife_object_flags::SWITCH_ONLINE | alife_object_flags::VISIBLE_FOR_AI
                    } else {
                        alife_object_flags::VISIBLE_FOR_AI
                    },
                    custom_data: String::new(),
                    story_id: ent.story_id,
                    spawn_story_id: INVALID_STORY_ID,
                    subclass_payload: Vec::new(),
                };
                let mut record = ScopAlifeEntity::new(
                    ent.id,
                    ent.section.clone(),
                    ent.name.clone(),
                    ent.position,
                    ent.angle,
                    ScopAlifePayload::DynamicObject(fallback_alife),
                );
                record.spawn.parent_id = ent.parent_id;
                scop_entities.push(record);
            }
        }

        let weather_state = weather
            .map(WorldWeatherState::to_scop_weather)
            .unwrap_or_else(|| self.weather_snapshot.clone());

        let mut quests = self.graph_and_quests.clone();
        quests.sync_registries();

        ScopSaveFile {
            header,
            entities: scop_entities,
            graph_and_quests: quests,
            weather: weather_state,
            extra_chunks: {
                let mut chunks = self.squad_save_chunks();
                self.save_combat_memory(&mut chunks);
                self.save_scheduled_objects(&mut chunks);
                chunks
            },
        }
    }

    const SCHEDULED_CHUNK: u32 = u32::from_le_bytes(*b"SCH1");

    pub(in crate::alife_manager) fn restore_scheduled_objects(&mut self) {
        let mut loaded = false;
        self.extra_chunks.retain(|(tag, data)| {
            if *tag != Self::SCHEDULED_CHUNK {
                return true;
            }
            if !loaded {
                loaded = true;
                self.scheduled_objects = data
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .filter(|id| self.entities.contains_key(id))
                    .collect();
            }
            false
        });
        if !loaded {
            self.scheduled_objects.extend(
                self.entities
                    .values()
                    .filter(|e| {
                        !e.online
                            && e.id != self.host_actor_id.unwrap_or(INVALID_OBJECT_ID)
                            && matches!(
                                e.role,
                                EntityRole::Stalker
                                    | EntityRole::Mutant
                                    | EntityRole::Trader
                                    | EntityRole::DynamicObject
                                    | EntityRole::OnlineOfflineGroup
                            )
                    })
                    .map(|e| e.id),
            );
        }
        self.reconcile_runtime_online_with_schedule();
    }

    /// `ScopAlifeEntity::is_online` reflects `SWITCH_ONLINE` permission, not `m_bOnline`.
    fn reconcile_runtime_online_with_schedule(&mut self) {
        let host = self.host_actor_id.unwrap_or(INVALID_OBJECT_ID);
        for id in self.scheduled_objects.clone() {
            if id == host {
                continue;
            }
            if let Some(ent) = self.entities.get_mut(&id) {
                ent.online = false;
            }
        }
    }

    pub(in crate::alife_manager) fn save_scheduled_objects(&self, chunks: &mut Vec<(u32, Vec<u8>)>) {
        if self.scheduled_objects.is_empty() {
            return;
        }
        let mut data = Vec::with_capacity(self.scheduled_objects.len() * 2);
        for id in &self.scheduled_objects {
            data.extend(id.to_le_bytes());
        }
        chunks.push((Self::SCHEDULED_CHUNK, data));
    }

    /// Export a connected peer's live [`ScocPeerState`] back into a [`ScocFile`].
    pub fn export_peer_scoc(&self, entity_id: u16) -> Option<ScocFile> {
        let peer = self.remote_peers.get(&entity_id)?;
        Some(ScocFile::from_peer_state(&peer.peer_state))
    }
}
