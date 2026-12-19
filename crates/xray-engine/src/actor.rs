//! Real Server & Client Actor / Weapon entity runtime objects (`xray-engine`).
//!
//! Keeps an explicit architectural boundary matching X-Ray C++:
//! 1. **Serialized data** (`xray_formats::scop::ScopAlifeEntity`, `AlifeSpawnVertex`, `AlifeActorUpdate`)
//! 2. **Server entity** ([`ServerActor`], [`ServerWeaponItem`]) mirroring `CSE_ALifeCreatureActor` /
//!    `CSE_ALifeItemWeapon*`, created via the ObjectFactory path with explicit lifecycle states.
//! 3. **Client entity** ([`ClientActor`]) mirroring `CActor`, constructed via `_construct()`,
//!    bound to a server entity in `net_spawn()`, and released in `net_destroy()`.
//! 4. **Live ALife registry projection** (`LiveAlifeEntity` inside `AlifeManager`).

use crate::alife_manager::{EntityRole, LiveAlifeEntity};
use crate::camera::FirstPersonCamera;
use crate::physics::StalkerController;
use xray_formats::ai_graph::{INVALID_AI_VERTEX, INVALID_GAME_VERTEX};
use xray_formats::savegames::SaveObjectRecord;
use xray_formats::scop::{ScopActorStats, ScopAlifeEntity, ScopAlifeKind, ScopAlifePayload};
use xray_formats::spawns::{
    AlifeActorUpdate, INVALID_OBJECT_ID, INVALID_STORY_ID, M_UPDATE, SpawnVertex,
    alife_object_flags,
};

/// Lifecycle phase of a constructed server entity (`CSE_ALifeDynamicObject`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerLifecycleState {
    Constructed,
    BeforeRegister,
    Registered,
    Online,
    Unregistering,
    Destroyed,
}

/// Errors raised when constructing a real server entity from a spawn template or save record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActorCreationError {
    NotAnActorSection(String),
    InvalidPayload(String),
    InvalidLevelVertex,
    InvalidGameVertex,
}

impl std::fmt::Display for ActorCreationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAnActorSection(s) => write!(f, "section '{s}' is not an actor"),
            Self::InvalidPayload(msg) => write!(f, "invalid actor packet payload: {msg}"),
            Self::InvalidLevelVertex => write!(f, "actor requires a valid level_vertex_id"),
            Self::InvalidGameVertex => write!(f, "actor requires a valid game_vertex_id"),
        }
    }
}

impl std::error::Error for ActorCreationError {}

/// Lifecycle errors on server/client actor operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActorLifecycleError {
    InvalidLifecycleTransition {
        from: ServerLifecycleState,
        op: &'static str,
    },
    InvalidServerId,
    AlreadySpawned,
    NotSpawned,
    DuplicateChild(u16),
    HasChildren(usize),
}

impl std::fmt::Display for ActorLifecycleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidLifecycleTransition { from, op } => {
                write!(f, "cannot run '{op}' from lifecycle state {from:?}")
            }
            Self::InvalidServerId => write!(f, "server entity ID is invalid (0xFFFF)"),
            Self::AlreadySpawned => write!(f, "client actor is already spawned"),
            Self::NotSpawned => write!(f, "client actor is not spawned"),
            Self::DuplicateChild(id) => write!(f, "child entity {id} is already attached"),
            Self::HasChildren(n) => write!(f, "cannot destroy actor with {n} attached children"),
        }
    }
}

impl std::error::Error for ActorLifecycleError {}

/// Server-side representation of `CSE_ALifeCreatureActor`.
///
/// Created through the Factory/spawn-copy path (`from_spawn_template` or `from_scop_entity`).
/// Raw `all.spawn` records remain templates until converted and registered in `AlifeManager`.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerActor {
    pub id: u16,
    pub parent_id: u16,
    pub spawn_id: u16,
    pub story_id: u32,
    pub spawn_story_id: u32,
    pub section: String,
    pub name: String,
    pub clsid: [u8; 8],
    pub script_clsid: i32,
    pub position: [f32; 3],
    pub angle: [f32; 3],
    pub torso: [f32; 3],
    pub game_vertex_id: u16,
    pub level_vertex_id: u32,
    pub distance: f32,
    pub team: u8,
    pub squad: u8,
    pub group: u8,
    pub health: f32,
    pub radiation: f32,
    pub movement_state: u16,
    pub weapon: u8,
    pub holder_id: u16,
    pub visual_name: String,
    pub money: u32,
    pub specific_character: String,
    pub character_profile: String,
    pub character_name: String,
    pub community_index: i32,
    pub rank: i32,
    pub reputation: i32,
    pub trader_flags: u32,
    pub online: bool,
    pub alife_control: bool,
    pub direct_control: bool,
    pub can_save: bool,
    pub used_ai_locations: bool,
    pub switch_online: bool,
    pub switch_offline: bool,
    pub interactive: bool,
    pub start_position_filled: bool,
    pub registered: bool,
    pub children: Vec<u16>,
    pub lifecycle: ServerLifecycleState,
    pub source_packet: Option<ScopAlifeEntity>,
}

impl ServerActor {
    /// Construct a `ServerActor` by copying a spawn vertex template from `all.spawn`,
    /// mirroring `CALifeSimulatorBase::create` (`Spawn_Write`/`Spawn_Read` + `UPDATE_Read`).
    ///
    /// The returned object keeps `id = INVALID_OBJECT_ID` until registered by `AlifeManager`,
    /// which assigns `0` when no local actor exists yet.
    pub fn from_spawn_template(
        template: &SpawnVertex,
        clsid: [u8; 8],
        script_clsid: i32,
    ) -> Result<Self, ActorCreationError> {
        let update_payload = if template.update_packet.len() > 2 {
            template.update_packet[2..].to_vec()
        } else {
            Vec::new()
        };
        let record = SaveObjectRecord {
            spawn: template.spawn.clone(),
            update_msg_id: M_UPDATE,
            update_payload,
        };
        let decoded = ScopAlifeEntity::from_save_object(&record)
            .map_err(|e| ActorCreationError::InvalidPayload(e.to_string()))?;
        let mut actor = Self::from_scop_entity(&decoded, clsid, script_clsid)?;
        actor.id = INVALID_OBJECT_ID;
        actor.spawn_id = template.spawn_id;
        actor.alife_control = true;
        actor.online = false;
        actor.lifecycle = ServerLifecycleState::Constructed;
        Ok(actor)
    }

    /// Construct a `ServerActor` from a decoded `.scop` savegame entity record.
    pub fn from_scop_entity(
        ent: &ScopAlifeEntity,
        clsid: [u8; 8],
        script_clsid: i32,
    ) -> Result<Self, ActorCreationError> {
        let ScopAlifePayload::Actor(state) = &ent.payload else {
            return Err(ActorCreationError::NotAnActorSection(
                ent.section().to_string(),
            ));
        };
        let alife = &state.creature.base.alife;
        let used_ai_locations = (alife.flags & alife_object_flags::USED_AI_LOCATIONS) != 0;
        if used_ai_locations && alife.level_vertex_id == INVALID_AI_VERTEX {
            return Err(ActorCreationError::InvalidLevelVertex);
        }
        if used_ai_locations && alife.game_vertex_id == INVALID_GAME_VERTEX {
            return Err(ActorCreationError::InvalidGameVertex);
        }
        // CSE_ALifeCreatureActor::UPDATE_Read overrides o_Position/health/mstate/radiation/weapon.
        let update = AlifeActorUpdate::parse(&ent.update_payload).ok();
        let position = update.as_ref().map_or_else(|| ent.position(), |u| u.position);
        let health = update
            .as_ref()
            .map_or(state.creature.health, |u| u.health)
            .clamp(0.0, 1.0);
        let torso = update
            .as_ref()
            .map_or(ent.angle(), |u| u.torso_angles);
        let radiation = update.as_ref().map_or(0.0, |u| u.radiation);
        let movement_state = update.as_ref().map_or(0, |u| u.movement_state);
        let weapon = update.as_ref().map_or(0, |u| u.weapon);

        Ok(Self {
            id: ent.id(),
            parent_id: ent.parent_id(),
            spawn_id: INVALID_OBJECT_ID,
            story_id: alife.story_id,
            spawn_story_id: alife.spawn_story_id,
            section: ent.section().to_string(),
            name: ent.name().to_string(),
            clsid,
            script_clsid,
            position,
            angle: ent.angle(),
            torso,
            game_vertex_id: alife.game_vertex_id,
            level_vertex_id: alife.level_vertex_id,
            distance: alife.distance,
            team: update.as_ref().map_or(state.creature.team, |u| u.team),
            squad: update.as_ref().map_or(state.creature.squad, |u| u.squad),
            group: update.as_ref().map_or(state.creature.group, |u| u.group),
            health,
            radiation,
            movement_state,
            weapon,
            holder_id: state.holder_id,
            visual_name: state.creature.base.visual.visual_name.clone(),
            money: state.trader.money,
            specific_character: state.trader.specific_character.clone(),
            character_profile: state.trader.character_profile.clone(),
            character_name: state.trader.character_name.clone(),
            community_index: state.trader.community_index,
            rank: state.trader.rank,
            reputation: state.trader.reputation,
            trader_flags: state.trader.trader_flags,
            online: (alife.flags & alife_object_flags::SWITCH_ONLINE) != 0,
            alife_control: true,
            direct_control: alife.direct_control,
            can_save: (alife.flags & alife_object_flags::CAN_SAVE) != 0,
            used_ai_locations,
            switch_online: (alife.flags & alife_object_flags::SWITCH_ONLINE) != 0,
            switch_offline: (alife.flags & alife_object_flags::SWITCH_OFFLINE) != 0,
            interactive: (alife.flags & alife_object_flags::INTERACTIVE) != 0,
            start_position_filled: false,
            registered: false,
            children: Vec::new(),
            lifecycle: ServerLifecycleState::Constructed,
            source_packet: Some(ent.clone()),
        })
    }

    pub fn on_before_register(&mut self) -> Result<(), ActorLifecycleError> {
        if self.lifecycle != ServerLifecycleState::Constructed {
            return Err(ActorLifecycleError::InvalidLifecycleTransition {
                from: self.lifecycle,
                op: "on_before_register",
            });
        }
        self.lifecycle = ServerLifecycleState::BeforeRegister;
        Ok(())
    }

    pub fn on_register(&mut self) -> Result<(), ActorLifecycleError> {
        if !matches!(
            self.lifecycle,
            ServerLifecycleState::BeforeRegister | ServerLifecycleState::Registered
        ) {
            return Err(ActorLifecycleError::InvalidLifecycleTransition {
                from: self.lifecycle,
                op: "on_register",
            });
        }
        self.registered = true;
        if self.lifecycle == ServerLifecycleState::BeforeRegister {
            self.lifecycle = ServerLifecycleState::Registered;
        }
        Ok(())
    }

    pub fn on_spawn(&mut self) {
        self.start_position_filled = self.start_position_filled || self.registered;
    }

    pub fn on_unregister(&mut self) -> Result<(), ActorLifecycleError> {
        if !self.children.is_empty() {
            return Err(ActorLifecycleError::HasChildren(self.children.len()));
        }
        if !matches!(
            self.lifecycle,
            ServerLifecycleState::BeforeRegister
                | ServerLifecycleState::Registered
                | ServerLifecycleState::Online
        ) {
            return Err(ActorLifecycleError::InvalidLifecycleTransition {
                from: self.lifecycle,
                op: "on_unregister",
            });
        }
        self.registered = false;
        self.online = false;
        self.lifecycle = ServerLifecycleState::Unregistering;
        Ok(())
    }

    pub fn mark_destroyed(&mut self) {
        self.registered = false;
        self.online = false;
        self.lifecycle = ServerLifecycleState::Destroyed;
    }

    pub fn attach_child(&mut self, child_id: u16) -> Result<(), ActorLifecycleError> {
        if child_id == INVALID_OBJECT_ID {
            return Err(ActorLifecycleError::InvalidServerId);
        }
        if self.children.contains(&child_id) {
            return Err(ActorLifecycleError::DuplicateChild(child_id));
        }
        self.children.push(child_id);
        Ok(())
    }

    pub fn detach_child(&mut self, child_id: u16) -> bool {
        if let Some(pos) = self.children.iter().position(|&id| id == child_id) {
            self.children.remove(pos);
            true
        } else {
            false
        }
    }

    /// Apply new-game character customization values chosen from the original menu.
    pub fn apply_character_creation(
        &mut self,
        character_name: Option<&str>,
        community_index: Option<i32>,
        money: Option<u32>,
    ) {
        if let Some(name) = character_name
            && !name.is_empty()
        {
            self.character_name = name.to_string();
        }
        if let Some(community) = community_index {
            self.community_index = community;
        }
        if let Some(funds) = money {
            self.money = funds;
        }
    }

    /// Synchronize client-reported transform and vital state onto the server actor.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_from_client(
        &mut self,
        feet_position: [f32; 3],
        yaw: f32,
        pitch: f32,
        roll: f32,
        health: f32,
        radiation: f32,
        movement_state: u16,
        active_weapon: u8,
        money: u32,
    ) {
        self.position = feet_position;
        self.angle = [pitch, yaw, roll];
        self.torso = [pitch, yaw, roll];
        self.health = health.clamp(0.0, 1.0);
        self.radiation = radiation.clamp(0.0, 1.0);
        self.movement_state = movement_state;
        self.weapon = active_weapon;
        self.money = money;
    }

    /// Project this server actor into a `LiveAlifeEntity` entry for `AlifeManager.entities`.
    pub fn to_live_entity(&self) -> LiveAlifeEntity {
        LiveAlifeEntity {
            id: self.id,
            parent_id: self.parent_id,
            story_id: self.story_id,
            name: self.name.clone(),
            section: self.section.clone(),
            role: EntityRole::LocalHostActor,
            kind: ScopAlifeKind::Actor,
            position: self.position,
            angle: self.angle,
            velocity: [0.0; 3],
            health: self.health,
            online: self.online,
            game_vertex_id: self.game_vertex_id,
            level_vertex_id: self.level_vertex_id,
            anim_state: self.movement_state,
            weapon_state: u16::from(self.weapon),
            visual_name: (!self.visual_name.is_empty()).then(|| self.visual_name.clone()),
            dirty_net_sync: false,
            source_scop: self.to_scop_entity(),
        }
    }

    /// Serialize the current server actor state back into a `ScopAlifeEntity` packet.
    pub fn to_scop_entity(&self) -> Option<ScopAlifeEntity> {
        let mut cloned = self.source_packet.clone()?;
        cloned.spawn.id = self.id;
        cloned.spawn.parent_id = self.parent_id;
        cloned.spawn.position = self.position;
        cloned.spawn.angle = self.angle;
        cloned.spawn.name_replace = self.name.clone();
        if let ScopAlifePayload::Actor(state) = &mut cloned.payload {
            state.creature.base.alife.game_vertex_id = self.game_vertex_id;
            state.creature.base.alife.level_vertex_id = self.level_vertex_id;
            state.creature.base.alife.story_id = self.story_id;
            state.creature.base.alife.spawn_story_id = self.spawn_story_id;
            state.creature.base.visual.visual_name = self.visual_name.clone();
            state.creature.team = self.team;
            state.creature.squad = self.squad;
            state.creature.group = self.group;
            state.creature.health = self.health;
            state.holder_id = self.holder_id;
            state.trader.money = self.money;
            state.trader.character_name = self.character_name.clone();
            state.trader.character_profile = self.character_profile.clone();
            state.trader.specific_character = self.specific_character.clone();
            state.trader.community_index = self.community_index;
            state.trader.rank = self.rank;
            state.trader.reputation = self.reputation;
            state.trader.trader_flags = self.trader_flags;
        }
        if cloned.update_payload.len() >= 4 {
            cloned.update_payload[..4].copy_from_slice(&self.health.to_le_bytes());
        }
        if AlifeActorUpdate::parse(&cloned.update_payload).is_ok() {
            for (index, coordinate) in self.position.iter().enumerate() {
                let offset = 9 + index * 4;
                cloned.update_payload[offset..offset + 4]
                    .copy_from_slice(&coordinate.to_le_bytes());
            }
            // model_yaw (21..25), torso (25..37), team/squad/group (37..40), mstate (40..42)
            cloned.update_payload[21..25].copy_from_slice(&self.torso[1].to_le_bytes());
            for (index, value) in self.torso.iter().enumerate() {
                let offset = 25 + index * 4;
                cloned.update_payload[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
            cloned.update_payload[37] = self.team;
            cloned.update_payload[38] = self.squad;
            cloned.update_payload[39] = self.group;
            cloned.update_payload[40..42].copy_from_slice(&self.movement_state.to_le_bytes());
            cloned.update_payload[54..58].copy_from_slice(&self.radiation.to_le_bytes());
            cloned.update_payload[58] = self.weapon;
        }
        cloned.sync_state_payload();
        Some(cloned)
    }
}

/// Active CMissile shell, kept with the world item while its fuse runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThrownItem {
    pub remaining: f32,
    pub velocity: [f32; 3],
}

impl ThrownItem {
    // An optional, versioned trailer leaves existing opaque client data intact.
    const MAGIC: &'static [u8] = b"XRTHROW1";
    pub(crate) fn decode(bytes: &[u8]) -> Result<Option<Self>, String> {
        if bytes.len() < 24 || &bytes[bytes.len() - 24..bytes.len() - 16] != Self::MAGIC {
            return Ok(None);
        }
        let data = &bytes[bytes.len() - 16..];
        let [remaining, x, y, z] =
            std::array::from_fn(|i| f32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()));
        if ![remaining, x, y, z].iter().all(|n| n.is_finite()) || remaining < 0. {
            return Err("invalid thrown object".into());
        }
        Ok(Some(Self {
            remaining,
            velocity: [x, y, z],
        }))
    }
    pub(crate) fn encode(self, bytes: &mut Vec<u8>) {
        if bytes.len() >= 24 && &bytes[bytes.len() - 24..bytes.len() - 16] == Self::MAGIC {
            bytes.truncate(bytes.len() - 24);
        }
        bytes.extend_from_slice(Self::MAGIC);
        for n in std::iter::once(self.remaining).chain(self.velocity) {
            bytes.extend_from_slice(&n.to_le_bytes());
        }
    }
}

/// Server-side representation of `CSE_ALifeItemWeapon*` / `CSE_ALifeItem`.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerItem {
    pub thrown: Option<ThrownItem>,
    pub transient_bolt: bool,
    pub remaining_uses: Option<u8>,
    pub id: u16,
    pub parent_id: u16,
    pub spawn_id: u16,
    pub story_id: u32,
    pub section: String,
    pub name: String,
    pub clsid: [u8; 8],
    pub script_clsid: i32,
    pub position: [f32; 3],
    pub angle: [f32; 3],
    pub game_vertex_id: u16,
    pub level_vertex_id: u32,
    pub condition: f32,
    pub ammo_elapsed: u16,
    pub ammo_magsize: u16,
    pub ammo_type: u8,
    pub addon_flags: u8,
    pub grenade_mode: bool,
    /// CSE_ALifeItemWeapon::a_elapsed_grenades, count in 0..6 and type in 6..8.
    pub grenade_feed: u8,
    pub fire_mode_index: u8,
    pub upgrades: Vec<String>,
    pub cartridges: Vec<u8>,
    pub jammed: bool,
    pub attached: bool,
    pub online: bool,
    pub lifecycle: ServerLifecycleState,
    pub source_packet: Option<ScopAlifeEntity>,
}

/// Compatibility name for callers constructing a weapon directly.
pub type ServerWeaponItem = ServerItem;

impl ServerItem {
    /// Create a new server weapon item mirroring `CALifeSimulatorBase::spawn_item`.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_new(
        section: impl Into<String>,
        clsid: [u8; 8],
        script_clsid: i32,
        position: [f32; 3],
        level_vertex_id: u32,
        game_vertex_id: u16,
        parent_id: u16,
        ammo_magsize: u16,
    ) -> Self {
        let section = section.into();
        let name = section.clone();
        let mut item = Self {
            remaining_uses: None,
            id: INVALID_OBJECT_ID,
            parent_id,
            spawn_id: INVALID_OBJECT_ID,
            story_id: INVALID_STORY_ID,
            section,
            name,
            clsid,
            script_clsid,
            position,
            angle: [0.0; 3],
            game_vertex_id,
            level_vertex_id,
            condition: 1.0,
            ammo_elapsed: ammo_magsize,
            ammo_magsize,
            ammo_type: 0,
            addon_flags: 0,
            grenade_mode: false,
            grenade_feed: 0,
            thrown: None,
            transient_bolt:false,
            fire_mode_index: 0,
            upgrades: Vec::new(),
            cartridges: Vec::new(),
            jammed: false,
            attached: parent_id != INVALID_OBJECT_ID,
            online: true,
            lifecycle: ServerLifecycleState::Constructed,
            source_packet: None,
        };
        item.initialize_weapon_packet();
        item
    }

    pub fn format_name_replace(&mut self) {
        self.name = format!("{}{:04}", self.section, self.id);
    }

    pub fn to_live_entity(&self) -> LiveAlifeEntity {
        let mut live = LiveAlifeEntity::from_scop_entity(self.source_packet.as_ref().expect("registered items have typed state"));
        live.health = self.condition;
        live.online = self.online;
        live
    }
}

/// Client-side representation of `CActor` (`src/xrGame/Actor.cpp` & `Actor_Network.cpp`).
///
/// Explicitly distinct from [`ServerActor`] and raw spawn records.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientActor {
    pub id: u16,
    pub clsid: [u8; 8],
    pub script_clsid: i32,
    pub section: String,
    pub name: String,
    pub visual_name: String,
    pub is_local: bool,
    pub is_player: bool,
    pub spawned: bool,
    pub enabled: bool,
    pub in_scheduler: bool,
    pub map_locations_registered: bool,
    pub physics_active: bool,
    /// Bottom center of the actor capsule (feet contact point), distinct from eye height.
    pub feet_position: [f32; 3],
    pub eye_height: f32,
    pub velocity: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub model_yaw: f32,
    pub torso_yaw: f32,
    pub torso_pitch: f32,
    pub health: f32,
    pub stamina: f32,
    pub radiation: f32,
    pub bleeding: f32,
    pub psy_health: f32,
    pub satiety: f32,
    pub money: u32,
    pub active_slot: u8,
    pub prev_active_slot: u8,
    pub inventory_disabled: bool,
    pub movement_state: u16,
    pub holder_id: u16,
    pub night_vision_on: bool,
    pub owned_item_ids: Vec<u16>,
}

impl ClientActor {
    /// Mirror `CActor::_construct()`: allocates an unspawned client actor shell.
    pub fn construct(clsid: [u8; 8], script_clsid: i32) -> Self {
        Self {
            id: INVALID_OBJECT_ID,
            clsid,
            script_clsid,
            section: String::new(),
            name: String::new(),
            visual_name: String::new(),
            is_local: false,
            is_player: false,
            spawned: false,
            enabled: false,
            in_scheduler: false,
            map_locations_registered: false,
            physics_active: false,
            feet_position: [0.0; 3],
            eye_height: 1.65,
            velocity: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            model_yaw: 0.0,
            torso_yaw: 0.0,
            torso_pitch: 0.0,
            health: 1.0,
            stamina: 1.0,
            radiation: 0.0,
            bleeding: 0.0,
            psy_health: 1.0,
            satiety: 1.0,
            money: 0,
            active_slot: u8::MAX,
            prev_active_slot: u8::MAX,
            inventory_disabled: false,
            movement_state: 0,
            holder_id: INVALID_OBJECT_ID,
            night_vision_on: false,
            owned_item_ids: Vec::new(),
        }
    }

    /// Mirror `CActor::net_Spawn(CSE_Abstract* DC)`.
    pub fn net_spawn(
        &mut self,
        server: &mut ServerActor,
        is_local: bool,
        as_player: bool,
        eye_height: f32,
    ) -> Result<(), ActorLifecycleError> {
        if self.spawned {
            return Err(ActorLifecycleError::AlreadySpawned);
        }
        if server.id == INVALID_OBJECT_ID {
            return Err(ActorLifecycleError::InvalidServerId);
        }
        self.id = server.id;
        self.section = server.section.clone();
        self.name = server.name.clone();
        self.visual_name = server.visual_name.clone();
        self.is_local = is_local;
        self.is_player = as_player;
        self.feet_position = server.position;
        self.eye_height = eye_height;
        self.velocity = [0.0; 3];
        self.pitch = server.torso[0];
        self.yaw = server.torso[1];
        self.roll = 0.0;
        self.model_yaw = server.torso[1];
        self.torso_yaw = server.torso[1];
        self.torso_pitch = server.torso[0];
        self.health = server.health.clamp(0.0, 1.0);
        self.radiation = server.radiation.clamp(0.0, 1.0);
        self.money = server.money;
        self.movement_state = server.movement_state;
        self.holder_id = server.holder_id;
        self.prev_active_slot = u8::MAX;
        self.active_slot = server.weapon;
        self.spawned = true;
        self.enabled = is_local;
        self.in_scheduler = true;
        self.map_locations_registered = true;
        self.physics_active = server.holder_id == INVALID_OBJECT_ID;
        self.owned_item_ids = server.children.clone();
        server.online = true;
        if server.lifecycle == ServerLifecycleState::Registered {
            server.lifecycle = ServerLifecycleState::Online;
        }
        Ok(())
    }

    /// Eye-level world position for `eacFirstEye` camera binding (feet + eye_height).
    #[inline]
    pub fn cam_first_eye_position(&self) -> [f32; 3] {
        [
            self.feet_position[0],
            self.feet_position[1] + self.eye_height,
            self.feet_position[2],
        ]
    }

    /// Synchronize live physics, camera, inventory stats, and active slot into this `ClientActor`.
    pub fn sync_from_simulation(
        &mut self,
        controller: &StalkerController,
        camera: &FirstPersonCamera,
        eye_height: f32,
        stats: &ScopActorStats,
        active_slot: u8,
        movement_state: u16,
    ) {
        self.feet_position = controller.feet_position;
        self.eye_height = eye_height;
        self.velocity = controller.velocity;
        self.yaw = camera.yaw;
        self.pitch = camera.pitch;
        self.roll = 0.0;
        self.model_yaw = camera.yaw;
        self.torso_yaw = camera.yaw;
        self.torso_pitch = camera.pitch;
        self.health = stats.health.clamp(0.0, 1.0);
        self.stamina = stats.stamina.clamp(0.0, 1.0);
        self.radiation = stats.radiation.clamp(0.0, 1.0);
        self.bleeding = stats.bleeding.clamp(0.0, 1.0);
        self.money = stats.money;
        if self.active_slot != active_slot {
            self.prev_active_slot = self.active_slot;
            self.active_slot = active_slot;
        }
        self.movement_state = movement_state;
    }

    /// Export live client actor state back to its paired server actor (mirroring `net_Export`).
    pub fn sync_to_server(&self, server: &mut ServerActor) {
        server.sync_from_client(
            self.feet_position,
            self.yaw,
            self.pitch,
            self.roll,
            self.health,
            self.radiation,
            self.movement_state,
            self.active_slot,
            self.money,
        );
    }

    /// Relocate both client and server actor during a `ChangeLevel` transition.
    pub fn reposition_for_level_change(
        &mut self,
        server: &mut ServerActor,
        feet_position: [f32; 3],
        angles: [f32; 3],
        game_vertex_id: u16,
        level_vertex_id: u32,
        eye_height: f32,
    ) {
        self.feet_position = feet_position;
        self.velocity = [0.0; 3];
        self.eye_height = eye_height;
        self.pitch = angles[0];
        self.yaw = angles[1];
        self.roll = angles[2];
        self.model_yaw = angles[1];
        self.torso_pitch = angles[0];
        self.torso_yaw = angles[1];
        server.position = feet_position;
        server.angle = angles;
        server.torso = angles;
        if game_vertex_id != INVALID_GAME_VERTEX {
            server.game_vertex_id = game_vertex_id;
        }
        if level_vertex_id != INVALID_AI_VERTEX {
            server.level_vertex_id = level_vertex_id;
        }
    }

    /// Mirror `CActor::net_Destroy()`.
    pub fn net_destroy(&mut self, server: Option<&mut ServerActor>) -> Result<(), ActorLifecycleError> {
        if !self.spawned {
            return Err(ActorLifecycleError::NotSpawned);
        }
        self.spawned = false;
        self.enabled = false;
        self.in_scheduler = false;
        self.map_locations_registered = false;
        self.physics_active = false;
        self.holder_id = INVALID_OBJECT_ID;
        self.owned_item_ids.clear();
        if let Some(srv) = server {
            srv.online = false;
            if srv.lifecycle == ServerLifecycleState::Online {
                srv.lifecycle = ServerLifecycleState::Registered;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_formats::spawns::{
        AlifeCreatureAbstractState, AlifeCreatureActorState, AlifeDynamicVisualState,
        AlifeObjectState, AlifeTraderAbstractState, ServerPhSkeletonState, ServerVisualState,
    };

    fn sample_actor_scop() -> ScopAlifeEntity {
        let state = AlifeCreatureActorState {
            creature: AlifeCreatureAbstractState {
                base: AlifeDynamicVisualState {
                    alife: AlifeObjectState {
                        game_vertex_id: 5303,
                        distance: 0.0,
                        direct_control: true,
                        level_vertex_id: 315,
                        flags: alife_object_flags::VISIBLE_FOR_AI
                            | alife_object_flags::SWITCH_ONLINE
                            | alife_object_flags::CAN_SAVE
                            | alife_object_flags::USED_AI_LOCATIONS,
                        custom_data: String::new(),
                        story_id: INVALID_STORY_ID,
                        spawn_story_id: INVALID_STORY_ID,
                        subclass_payload: Vec::new(),
                    },
                    visual: ServerVisualState {
                        visual_name: "actors\\stalker_hero\\stalker_hero_1".into(),
                        flags: 0,
                    },
                    trailing: Vec::new(),
                },
                team: 0,
                squad: 0,
                group: 0,
                health: 0.9,
                dynamic_out_restrictions: Vec::new(),
                dynamic_in_restrictions: Vec::new(),
                killer_id: INVALID_OBJECT_ID,
                game_death_time: 0,
                trailing: Vec::new(),
            },
            trader: AlifeTraderAbstractState {
                money: 1500,
                specific_character: "actor".into(),
                trader_flags: 0,
                character_profile: "actor".into(),
                community_index: 0,
                rank: 0,
                reputation: 0,
                character_name: "Marked One".into(),
                deadbody_can_take: true,
                deadbody_closed: false,
            },
            skeleton: ServerPhSkeletonState::default(),
            holder_id: INVALID_OBJECT_ID,
            trailing: Vec::new(),
        };
        ScopAlifeEntity::new(
            0,
            "actor",
            "single_player",
            [1.0, 2.0, 3.0],
            [0.1, 0.5, 0.0],
            ScopAlifePayload::Actor(state),
        )
    }

    #[test]
    fn server_and_client_actor_lifecycle_and_camera_separation() {
        let scop = sample_actor_scop();
        let mut server = ServerActor::from_scop_entity(&scop, *b"S_ACTOR ", 42).unwrap();
        assert_eq!(server.lifecycle, ServerLifecycleState::Constructed);
        assert_eq!(server.game_vertex_id, 5303);
        assert_eq!(server.level_vertex_id, 315);
        assert_eq!(server.money, 1500);

        server.on_before_register().unwrap();
        server.on_register().unwrap();
        server.on_spawn();
        assert!(server.registered);
        assert!(server.start_position_filled);

        let mut client = ClientActor::construct(*b"S_ACTOR ", 42);
        assert!(!client.spawned);
        client.net_spawn(&mut server, true, true, 1.65).unwrap();
        assert!(client.spawned && client.enabled && client.is_local && client.is_player);
        assert_eq!(server.lifecycle, ServerLifecycleState::Online);
        assert_eq!(client.feet_position, [1.0, 2.0, 3.0]);
        assert!((client.cam_first_eye_position()[1] - 3.65).abs() < 1e-5);

        // Child blocks actor unregister until detached.
        server.attach_child(1).unwrap();
        assert!(matches!(
            server.on_unregister(),
            Err(ActorLifecycleError::HasChildren(1))
        ));
        assert!(server.detach_child(1));

        // Reposition for level change preserves feet vs eyes and updates vertex IDs.
        client.reposition_for_level_change(
            &mut server,
            [-221.0, -19.9, -168.1],
            [0.0, 1.2, 0.0],
            454,
            34075,
            1.65,
        );
        assert_eq!(server.game_vertex_id, 454);
        assert_eq!(server.level_vertex_id, 34075);
        assert_eq!(server.position, [-221.0, -19.9, -168.1]);
        assert!((client.cam_first_eye_position()[1] - (-18.25)).abs() < 1e-5);

        let roundtrip = server.to_scop_entity().unwrap();
        assert_eq!(roundtrip.position(), [-221.0, -19.9, -168.1]);
        assert_eq!(roundtrip.game_vertex_id(), 454);
        assert_eq!(roundtrip.level_vertex_id(), 34075);

        client.net_destroy(Some(&mut server)).unwrap();
        assert!(!client.spawned && !client.in_scheduler && !client.map_locations_registered);
        assert_eq!(server.lifecycle, ServerLifecycleState::Registered);
        server.on_unregister().unwrap();
        server.mark_destroyed();
        assert_eq!(server.lifecycle, ServerLifecycleState::Destroyed);
    }

    #[test]
    fn server_actor_rejects_invalid_ai_locations() {
        let mut scop = sample_actor_scop();
        if let ScopAlifePayload::Actor(state) = &mut scop.payload {
            state.creature.base.alife.level_vertex_id = INVALID_AI_VERTEX;
        }
        assert!(matches!(
            ServerActor::from_scop_entity(&scop, *b"S_ACTOR ", 0),
            Err(ActorCreationError::InvalidLevelVertex)
        ));
    }
}
