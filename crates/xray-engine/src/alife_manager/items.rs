//! Inventory objects: a spawn vertex is a template, never a live network ID.
use super::*;
use crate::actor::{ServerItem, ServerLifecycleState};
use crate::server_ids::ServerIds;
use crate::ui_inventory::InventoryItem;
use xray_core::ltx_loader::OwnedLtxDocument;
use xray_formats::spawns::{
    AlifeDynamicVisualState, AlifeInventoryItemState, AlifeItemWeaponState, ServerVisualState,
};

pub(super) fn shotgun(class: &str) -> bool {
    matches!(class, "WP_BM16" | "WP_ASHTG" | "WP_SHOTG" | "WP_RG6")
}

fn ammo_box(class: &str) -> bool {
    matches!(class, "AMMO" | "AMMO_S" | "S_VOG25" | "S_OG7B" | "S_M209")
}

pub(crate) fn hand_grenade(class: &str) -> bool {
    matches!(class, "G_F1" | "G_F1_S" | "G_RGD5_S")
}

pub(crate) fn throwable(class: &str) -> bool {
    hand_grenade(class) || class == "II_BOLT"
}

fn addon(class: &str) -> bool {
    matches!(class, "WP_SCOPE" | "WP_GLAUN" | "WP_SILEN")
}

// CSE_ALifeInventoryItem::UPDATE_Write, after the optional WGL mode byte.
// The high three bits are enable, angular-null and linear-null.
fn payload_offset(update: &[u8], wgl: bool) -> Option<usize> {
    let start = usize::from(wgl);
    let flag = *update.get(start)?;
    let len = if flag == 0 {
        1
    } else {
        54 + 12 * usize::from(flag & 0x40 == 0) + 12 * usize::from(flag & 0x80 == 0)
    };
    Some(start + len)
}

impl ServerItem {
    pub fn is_ammo_box(&self) -> bool {
        ammo_box(self.class())
    }

    pub fn class(&self) -> &str {
        std::str::from_utf8(&self.clsid)
            .expect("ASCII CLSID")
            .trim_end()
    }

    pub(crate) fn initialize_weapon_packet(&mut self) {
        let alife = AlifeObjectState {
            game_vertex_id: self.game_vertex_id,
            level_vertex_id: self.level_vertex_id,
            distance: 0.,
            direct_control: true,
            flags: alife_object_flags::SWITCH_ONLINE
                | alife_object_flags::SWITCH_OFFLINE
                | alife_object_flags::CAN_SAVE
                | alife_object_flags::INTERACTIVE
                | alife_object_flags::VISIBLE_FOR_AI,
            custom_data: String::new(),
            story_id: self.story_id,
            spawn_story_id: INVALID_STORY_ID,
            subclass_payload: vec![],
        };
        let weapon = AlifeItemWeaponState {
            item: AlifeInventoryItemState {
                base: AlifeDynamicVisualState {
                    alife,
                    visual: ServerVisualState::default(),
                    trailing: vec![],
                },
                condition: self.condition,
                upgrades: vec![],
                trailing: vec![],
            },
            ammo_current: 0,
            ammo_elapsed: self.ammo_elapsed,
            wpn_state: 0,
            addon_flags: self.addon_flags,
            ammo_type: self.ammo_type,
            ammo_elapsed_grenades: 0,
            trailing: vec![],
        };
        self.source_packet = Some(ScopAlifeEntity::new(
            self.id,
            &self.section,
            &self.name,
            self.position,
            self.angle,
            if self.is_ammo_box()
                || throwable(self.class())
                || addon(self.class())
                || self.class() == "II_FOOD"
            {
                ScopAlifePayload::InventoryItem(weapon.item)
            } else {
                ScopAlifePayload::Weapon(weapon)
            },
        ));
        self.sync_packet();
    }

    /// Construct a scripted inventory spawn with explicit contents, including empty weapons.
    pub fn from_loadout(
        settings: &OwnedLtxDocument,
        section: &str,
        script_clsid: i32,
        owner: &LiveAlifeEntity,
        rounds: u16,
        ammo_type: u8,
    ) -> Result<Self, String> {
        let class = supported(settings, section)
            .filter(|c| {
                *c != "II_FOOD"
                    || settings.read_str("addons_table", section) == Some("scope")
                    || crate::weapon_upgrades::maintenance_kit(settings, section)
            })
            .ok_or_else(|| format!("unsupported weapon item {section}"))?;
        let mut clsid = [b' '; 8];
        clsid[..class.len()].copy_from_slice(class.as_bytes());
        let capacity =
            if throwable(class) || addon(class) || matches!(class, "WP_BINOC" | "II_FOOD") {
                0
            } else {
                settings
                    .read_str(
                        section,
                        if ammo_box(class) {
                            "box_size"
                        } else {
                            "ammo_mag_size"
                        },
                    )
                    .and_then(|s| s.parse::<u16>().ok())
                    .filter(|&n| n > 0)
                    .ok_or("invalid capacity")?
            };
        let types = settings
            .read_str(section, "ammo_class")
            .map_or(1, |s| s.split(',').count());
        if rounds > capacity || ammo_type as usize >= types || (shotgun(class) && capacity > 255) {
            return Err(format!("invalid loadout {section}"));
        }
        let mut item = Self::spawn_new(
            section,
            clsid,
            script_clsid,
            owner.position,
            owner.level_vertex_id,
            owner.game_vertex_id,
            owner.id,
            capacity,
        );
        item.ammo_elapsed = rounds;
        item.ammo_type = ammo_type;
        if class == "II_FOOD" && crate::weapon_upgrades::maintenance_kit(settings, section) {
            item.remaining_uses = Some(settings.read_i32(section, "max_uses", 1) as u8);
        }
        item.fire_mode_index = settings
            .read_str(section, "fire_modes")
            .map_or(0, |s| s.split(',').count().saturating_sub(1) as u8);
        if shotgun(class) {
            item.cartridges.resize(rounds as usize, ammo_type);
        }
        let base = match &mut item.source_packet.as_mut().unwrap().payload {
            ScopAlifePayload::Weapon(w) => &mut w.item,
            ScopAlifePayload::InventoryItem(i) => i,
            _ => unreachable!(),
        };
        base.base.visual.visual_name = settings
            .read_str(section, "visual")
            .ok_or("missing visual")?
            .to_owned();
        item.sync_packet();
        Ok(item)
    }

    /// The WGL variant prefixes grenade mode. Both magazined variants end with
    /// the eight CSE_ALifeItemWeapon fields and the CSE fire-mode byte.
    fn from_record(
        mut packet: ScopAlifeEntity,
        settings: &OwnedLtxDocument,
        class: &str,
        script_clsid: i32,
    ) -> Result<Self, String> {
        let section = packet.section().to_owned();
        let mut clsid = [b' '; 8];
        clsid[..class.len()].copy_from_slice(class.as_bytes());
        let mut item = Self {
            id: packet.id(),
            parent_id: packet.parent_id(),
            spawn_id: packet.spawn.spawn_id,
            story_id: packet.story_id(),
            name: packet.name().to_owned(),
            clsid,
            script_clsid,
            position: packet.position(),
            angle: packet.angle(),
            game_vertex_id: packet.game_vertex_id(),
            level_vertex_id: packet.level_vertex_id(),
            online: packet.is_online(),
            attached: packet.parent_id() != INVALID_OBJECT_ID,
            ammo_elapsed: 0,
            ammo_magsize: 0,
            ammo_type: 0,
            addon_flags: 0,
            grenade_mode: false,
            grenade_feed: 0,
            transient_bolt: false,
            thrown: if hand_grenade(class) && packet.parent_id() == INVALID_OBJECT_ID {
                crate::actor::ThrownItem::decode(&packet.spawn.client_data)?
            } else {
                None
            },
            fire_mode_index: 0,
            upgrades: Vec::new(),
            cartridges: Vec::new(),
            jammed: false,
            condition: packet
                .inventory_item_client_state()
                .map_or(1., |(_, cond)| cond),
            remaining_uses: None,
            lifecycle: ServerLifecycleState::Constructed,
            source_packet: None,
            section,
        };
        match &mut packet.payload {
            ScopAlifePayload::Weapon(w) if !ammo_box(class) && !addon(class) => {
                item.ammo_magsize = settings
                    .read_str(&item.section, "ammo_mag_size")
                    .and_then(|n| n.parse::<u16>().ok())
                    .filter(|&n| n > 0 || class == "WP_BINOC")
                    .ok_or_else(|| format!("{}: invalid ammo_mag_size", item.section))?;
                item.condition = w.item.condition;
                item.upgrades.clone_from(&w.item.upgrades);
                item.ammo_elapsed = w.ammo_elapsed;
                item.ammo_type = w.ammo_type;
                item.addon_flags = w.addon_flags;
                item.grenade_feed = w.ammo_elapsed_grenades;
                item.grenade_mode = matches!(class, "WP_AK74" | "WP_GROZA")
                    && packet.update_payload.first().is_some_and(|&n| n != 0);
                // CSE applies UPDATE_Read after STATE_Read, including q8 wear.
                if !packet.update_payload.is_empty() {
                    let update = &packet.update_payload;
                    let off = payload_offset(update, matches!(class, "WP_AK74" | "WP_GROZA"))
                        .unwrap_or(update.len());
                    let tail = update
                        .get(off..)
                        .filter(|v| v.len() >= if class == "WP_KNIFE" { 8 } else { 9 })
                        .ok_or_else(|| {
                            format!("{}: truncated weapon update {:?}", item.name, update)
                        })?;
                    // Preserve the full STATE value when it quantizes to the same UPDATE.
                    if (item.condition * 255.).round() as u8 != tail[0] {
                        item.condition = f32::from(tail[0]) / 255.;
                    }
                    item.ammo_elapsed = u16::from_le_bytes([tail[2], tail[3]]);
                    item.addon_flags = tail[4];
                    item.ammo_type = tail[5];
                    w.wpn_state = tail[6];
                    item.fire_mode_index = tail.get(8).copied().unwrap_or(0);
                    if shotgun(class) {
                        let n = *tail.get(9).ok_or("missing cartridge count")? as usize;
                        item.cartridges = tail
                            .get(10..10 + n)
                            .ok_or("truncated cartridge list")?
                            .to_vec();
                        if n != 0 && n != usize::from(item.ammo_elapsed) {
                            return Err(format!("{}: inconsistent cartridge count", item.name));
                        }
                    }
                }
                item.jammed = w.wpn_state == 8; // CHUDState::eBore + 4
                if shotgun(class) && item.cartridges.is_empty() {
                    item.cartridges
                        .resize(item.ammo_elapsed as usize, item.ammo_type);
                }
                if item.ammo_elapsed > item.ammo_magsize {
                    return Err(format!("{}: magazine overflow", item.name));
                }
            }
            ScopAlifePayload::InventoryItem(state) if ammo_box(class) => {
                item.condition = state.condition;
                item.ammo_magsize = settings
                    .read_str(&item.section, "box_size")
                    .and_then(|n| n.parse().ok())
                    .filter(|&n| n > 0)
                    .ok_or("invalid ammo box size")?;
                let data = if packet.update_payload.is_empty() {
                    &state.trailing[..]
                } else {
                    let off = payload_offset(&packet.update_payload, false)
                        .ok_or("missing ammo update")?;
                    packet
                        .update_payload
                        .get(off..)
                        .ok_or("truncated ammo update")?
                };
                item.ammo_elapsed = u16::from_le_bytes(
                    data.get(..2)
                        .ok_or("missing ammo count")?
                        .try_into()
                        .unwrap(),
                );
                // Legacy all.spawn boxes can exceed today's configuration (WeaponAmmo::net_Spawn).
                if packet.id() == INVALID_OBJECT_ID {
                    item.ammo_elapsed = item.ammo_elapsed.min(item.ammo_magsize);
                } else if item.ammo_elapsed > item.ammo_magsize {
                    return Err(format!("{}: saved ammo box overflow", item.name));
                }
            }
            ScopAlifePayload::InventoryItem(state)
                if throwable(class)
                    || addon(class)
                    || (class == "II_FOOD"
                        && settings.read_str("addons_table", &item.section) == Some("scope")) =>
            {
                item.condition = state.condition
            }
            ScopAlifePayload::InventoryItem(state) if class == "II_FOOD" => {
                item.condition = state.condition;
                item.remaining_uses = Some(
                    packet
                        .eatable_item_remaining_uses()
                        .or_else(|| settings.read_str(&item.section, "max_uses")?.parse().ok())
                        .unwrap_or(1),
                );
            }
            _ => return Err(format!("{}: incompatible item payload", item.name)),
        }
        item.source_packet = Some(packet);
        Ok(item)
    }

    pub(crate) fn sync_packet(&mut self) {
        let wgl = matches!(self.class(), "WP_AK74" | "WP_GROZA");
        let shells = shotgun(self.class());
        let melee = self.class() == "WP_KNIFE";
        let is_box = self.is_ammo_box();
        let record = self.source_packet.as_mut().expect("typed item");
        let p = &mut record.spawn;
        p.id = self.id;
        p.parent_id = self.parent_id;
        p.spawn_id = self.spawn_id;
        p.name_replace.clone_from(&self.name);
        p.position = self.position;
        p.angle = self.angle;
        let update = &mut record.update_payload;
        let state = match &mut record.payload {
            ScopAlifePayload::Weapon(w) => {
                w.ammo_elapsed = self.ammo_elapsed;
                w.item.upgrades.clone_from(&self.upgrades);
                w.addon_flags = self.addon_flags;
                w.ammo_type = self.ammo_type;
                if update.is_empty() {
                    update.resize(10 + usize::from(wgl) - usize::from(melee), 0);
                }
                if wgl {
                    update[0] = u8::from(self.grenade_mode);
                    w.ammo_elapsed_grenades = self.grenade_feed;
                }
                let start = payload_offset(update, wgl).unwrap();
                if shells {
                    update.resize(start + 10 + self.cartridges.len(), 0);
                    update[start + 9] = self.cartridges.len() as u8;
                    update[start + 10..].copy_from_slice(&self.cartridges);
                }
                let tail = &mut update[start..];
                if !melee {
                    tail[8] = self.fire_mode_index;
                }
                tail[0] = (self.condition.clamp(0., 1.) * 255.).round() as u8;
                tail[2..4].copy_from_slice(&self.ammo_elapsed.to_le_bytes());
                tail[4] = self.addon_flags;
                tail[5] = self.ammo_type;
                if self.jammed {
                    w.wpn_state = 8;
                } else if w.wpn_state == 8 {
                    w.wpn_state = 0;
                }
                tail[6] = w.wpn_state;
                &mut w.item
            }
            ScopAlifePayload::InventoryItem(i) if is_box => {
                if update.is_empty() {
                    update.resize(3, 0);
                }
                let start = payload_offset(update, false).unwrap();
                let count = self.ammo_elapsed.to_le_bytes();
                update[start..start + 2].copy_from_slice(&count);
                if i.trailing.len() < 2 {
                    i.trailing.resize(2, 0);
                }
                i.trailing[..2].copy_from_slice(&count);
                i
            }
            ScopAlifePayload::InventoryItem(i) => i,
            _ => unreachable!("item payload"),
        };
        // CSE_ALifeInventoryItem::UPDATE_Write stores force + torque before position.
        let offset = usize::from(wgl);
        if update.len() >= offset + 54 && update[offset] != 0 {
            for (dst, v) in update[offset + 25..offset + 37]
                .chunks_exact_mut(4)
                .zip(self.position)
            {
                dst.copy_from_slice(&v.to_le_bytes());
            }
        }
        state.condition = self.condition;
        state.base.alife.game_vertex_id = self.game_vertex_id;
        state.base.alife.level_vertex_id = self.level_vertex_id;
        state.base.alife.story_id = self.story_id;
        if self.clsid != *b"II_BOLT "
            && let Some(thrown) = self.thrown
        {
            thrown.encode(&mut p.client_data);
        }
        if let Some(uses) = self.remaining_uses {
            // Held-item layout used by inventory_item_client_state + CEatableItem.
            if p.client_data.is_empty() {
                p.client_data.resize(9, 0);
            }
            if p.client_data.len() >= 9 {
                p.client_data[1..3]
                    .copy_from_slice(&(if self.attached { 3u16 } else { 0 }).to_le_bytes());
                p.client_data[3..7].copy_from_slice(&self.condition.to_le_bytes());
                p.client_data[8] = uses;
            }
        }
        record.sync_state_payload();
    }
}

fn supported<'a>(settings: &'a OwnedLtxDocument, section: &str) -> Option<&'a str> {
    let class = settings.read_str(section, "class")?;
    match class {
        c if (ammo_box(c) && settings.read_i32(section, "box_size", 0) > 0 || addon(c))
            && settings.read_str(section, "visual").is_some() =>
        {
            Some(c)
        }
        c if throwable(c) && settings.read_i32(section, "destroy_time", 0) > 0 => Some(c),
        "WP_BINOC" if settings.read_str(section, "slot") == Some("4") || section == "wpn_upd" => Some(class),
        "WP_KNIFE" | "WP_PM" | "WP_AK74" | "WP_GROZA" | "WP_SVD" | "WP_LR300" | "WP_HPSA"
        | "WP_USP45" | "WP_VAL" | "WP_SVU" | "WP_VINT" | "WP_WALTH" | "WP_BM16" | "WP_ASHTG"
        | "WP_SHOTG" | "WP_RG6" | "WP_RPG7"
            if settings.read_str(section, "ammo_class").is_some() =>
        {
            Some(class)
        }
        "II_FOOD"
            if settings.read_str("addons_table", section) == Some("scope")
                || crate::weapon_upgrades::maintenance_kit(settings, section) =>
        {
            Some(class)
        }
        "II_FOOD" if matches!(section, "bandage" | "medkit" | "medkit_army" | "antirad") => {
            Some(class)
        }
        _ => None,
    }
}
impl AlifeManager {
    pub(crate) fn supports_item(settings: &OwnedLtxDocument, section: &str) -> bool {
        supported(settings, section).is_some()
    }

    /// Only independent leaves are supported. Group probability and respawn
    /// rules must not be bypassed by enumerating their children.
    pub(crate) fn build_items(
        &mut self,
        settings: &OwnedLtxDocument,
        scripts: &crate::script::ScriptEngine,
    ) -> Result<(), String> {
        if self.server_actor.is_none() {
            return Ok(());
        }
        let mut origins = BTreeSet::new();
        if let Some(archive) = self.new_game_spawns.clone() {
            // The starter loadout is created once. Its network identity and
            // parent come from registration, its capacity and mesh from system.ltx.
            if self.server_items.is_empty() {
                let actor = self.host_actor().ok_or("missing live actor")?;
                let section = "wpn_pm";
                let class = supported(settings, section)
                    .filter(|&c| c == "WP_PM")
                    .ok_or("missing WP_PM starter definition")?;
                let capacity = settings
                    .read_str(section, "ammo_mag_size")
                    .and_then(|v| v.parse().ok())
                    .filter(|&v| v > 0)
                    .ok_or("invalid PM magazine")?;
                let pm = ServerItem::from_loadout(
                    settings,
                    section,
                    scripts.script_clsid_index(class).unwrap_or(-1),
                    actor,
                    capacity,
                    0,
                )?;
                self.register_server_item(pm)
                    .map_err(|e| format!("wpn_pm: {e:?}"))?;
            }
            let roots: BTreeSet<_> = self.new_game_spawn_roots.iter().copied().collect();
            let groups: BTreeSet<_> = archive.edges.iter().map(|edge| edge.from).collect();
            origins.extend(self.server_items.values().map(|item| item.spawn_id));
            for vertex in &archive.spawns {
                let p = &vertex.spawn;
                if !roots.contains(&vertex.spawn_id)
                    || groups.contains(&vertex.spawn_id)
                    || p.parent_id != INVALID_OBJECT_ID
                    || origins.contains(&vertex.spawn_id)
                {
                    continue;
                }
                let Some(class) = supported(settings, &p.section) else {
                    continue;
                };
                let mut packet = ScopAlifeEntity::from_save_object(&SaveObjectRecord {
                    spawn: p.clone(),
                    update_msg_id: M_UPDATE,
                    update_payload: vertex.update_packet.get(2..).unwrap_or_default().to_vec(),
                })
                .map_err(|e| e.to_string())?;
                packet.spawn.spawn_id = vertex.spawn_id;
                if self
                    .resolve_level_for_game_vertex(packet.game_vertex_id())
                    .is_none()
                {
                    continue;
                }
                let mut item = ServerItem::from_record(
                    packet,
                    settings,
                    class,
                    scripts.script_clsid_index(class).unwrap_or(-1),
                )?;
                item.online = self.on_current_level(&item);
                self.register_server_item(item)
                    .map_err(|e| format!("spawn {}: {e:?}", vertex.spawn_id))?;
                origins.insert(vertex.spawn_id);
            }
        } else {
            // Reserve every loaded object first, including those outside the supported families.
            let mut ids = ServerIds::new();
            for &id in self.entities.keys() {
                ids.reserve(id)
                    .map_err(|e| format!("save id {id}: {e:?}"))?;
            }
            let mut restored = Vec::new();
            for ent in self.entities.values() {
                let Some(class) = supported(settings, &ent.section) else {
                    continue;
                };
                if ent.parent_id != INVALID_OBJECT_ID
                    && Some(ent.parent_id) != self.host_actor_id
                    && !self
                        .entities
                        .get(&ent.parent_id)
                        .is_some_and(|e| e.role == EntityRole::Stalker)
                {
                    continue;
                }
                let Some(source) = &ent.source_scop else {
                    continue;
                };
                if !matches!(
                    source.payload,
                    ScopAlifePayload::Weapon(_) | ScopAlifePayload::InventoryItem(_)
                ) {
                    continue;
                }
                let mut item = ServerItem::from_record(
                    source.clone(),
                    settings,
                    class,
                    scripts.script_clsid_index(class).unwrap_or(-1),
                )?;
                if item.spawn_id != INVALID_OBJECT_ID && !origins.insert(item.spawn_id) {
                    return Err(format!("duplicate saved spawn {}", item.spawn_id));
                }
                item.online = self.on_current_level(&item);
                item.lifecycle = if item.online {
                    ServerLifecycleState::Online
                } else {
                    ServerLifecycleState::Registered
                };
                restored.push(item);
            }
            self.new_game_server_ids = Some(ids);
            for item in restored {
                let id = item.id;
                if item.attached && Some(item.parent_id) == self.host_actor_id {
                    self.server_actor
                        .as_mut()
                        .unwrap()
                        .attach_child(id)
                        .map_err(|e| e.to_string())?;
                } else if !item.attached
                    && let Some((level, _)) =
                        self.resolve_level_for_game_vertex(item.game_vertex_id)
                {
                    self.graph_objects.entry(level).or_default().insert(id);
                }
                self.scheduled_objects.insert(id);
                self.server_items.insert(id, item);
                self.publish_item(id);
            }
        }
        Ok(())
    }

    fn on_current_level(&self, item: &ServerItem) -> bool {
        if item.attached {
            return Some(item.parent_id) == self.host_actor_id
                || self
                    .entities
                    .get(&item.parent_id)
                    .is_some_and(|owner| owner.online && self.entity_on_active_level(owner));
        }
        item.source_packet.as_ref().is_some_and(|p| p.is_online())
            && self
                .resolve_level_for_game_vertex(item.game_vertex_id)
                .is_some_and(|(_, name)| name == self.level_name)
    }

    pub(super) fn publish_item(&mut self, id: u16) {
        let Some(item) = self.server_items.get_mut(&id) else {
            return;
        };
        item.sync_packet();
        let mut live = item.to_live_entity();
        live.dirty_net_sync = true;
        self.entities.insert(id, live);
    }

    pub(crate) fn update_item_levels(&mut self) {
        let changed: Vec<_> = self
            .server_items
            .values()
            .filter(|item| item.online != self.on_current_level(item))
            .map(|item| item.id)
            .collect();
        for id in changed {
            let item = self.server_items.get_mut(&id).unwrap();
            item.online = !item.online;
            item.lifecycle = if item.online {
                ServerLifecycleState::Online
            } else {
                ServerLifecycleState::Registered
            };
            self.publish_item(id);
        }
    }

    pub(crate) fn take_item(&mut self, id: u16) -> bool {
        let Some(item) = self.server_items.get(&id) else {
            return false;
        };
        if !item.online
            || item.transient_bolt
            || (item.thrown.is_some() && item.class() != "II_BOLT")
            || item.attached
            || item.parent_id != INVALID_OBJECT_ID
            || !self
                .entities
                .get(&id)
                .is_some_and(|e| e.parent_id == INVALID_OBJECT_ID && e.online)
            || !self.on_current_level(item)
        {
            return false;
        }
        let Some(actor) = self.server_actor.as_mut() else {
            return false;
        };
        if Some(actor.id) != self.host_actor_id || actor.attach_child(id).is_err() {
            return false;
        }
        let item = self.server_items.get_mut(&id).unwrap();
        item.parent_id = actor.id;
        item.attached = true;
        item.thrown = None;
        item.position = actor.position;
        item.game_vertex_id = actor.game_vertex_id;
        item.level_vertex_id = actor.level_vertex_id;
        for set in self.graph_objects.values_mut() {
            set.remove(&id);
        }
        self.publish_item(id);
        true
    }

    pub(crate) fn set_thrown(
        &mut self,
        id: u16,
        position: [f32; 3],
        flight: crate::actor::ThrownItem,
    ) {
        let Some(item) = self.server_items.get_mut(&id) else {
            return;
        };
        item.position = position;
        item.thrown = Some(flight);
        self.publish_item(id);
    }

    pub(crate) fn drop_item(&mut self, id: u16, position: [f32; 3], gvid: u16, lvid: u32) -> bool {
        let Some((level, name)) = self.resolve_level_for_game_vertex(gvid) else {
            return false;
        };
        if name != self.level_name || !position.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Some(item) = self.server_items.get_mut(&id) else {
            return false;
        };
        let Some(actor) = self.server_actor.as_mut() else {
            return false;
        };
        if !item.attached || item.parent_id != actor.id || !actor.detach_child(id) {
            return false;
        }
        item.parent_id = INVALID_OBJECT_ID;
        item.attached = false;
        item.position = position;
        item.game_vertex_id = gvid;
        item.level_vertex_id = lvid;
        self.graph_objects.entry(level).or_default().insert(id);
        self.publish_item(id);
        true
    }

    pub(crate) fn sync_owned(&mut self, entry: &InventoryItem) {
        let Some(id) = entry.source_id.and_then(|id| u16::try_from(id).ok()) else {
            return;
        };
        let Some(actor) = self.server_actor.as_ref() else {
            return;
        };
        let Some(item) = self.server_items.get_mut(&id) else {
            return;
        };
        if item.parent_id != actor.id || item.section != entry.section {
            return;
        }
        let count = entry
            .ammo_elapsed
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or(item.ammo_elapsed);
        let ammo_type = entry
            .ammo_type
            .and_then(|n| u8::try_from(n).ok())
            .unwrap_or(item.ammo_type);
        let uses = entry.remaining_uses.and_then(|n| u8::try_from(n).ok());
        if count > item.ammo_magsize || !entry.condition.is_finite() {
            return;
        }
        if item.position == actor.position
            && item.condition == entry.condition
            && item.ammo_elapsed == count
            && item.ammo_type == ammo_type
            && item.remaining_uses == uses
            && item.cartridges == entry.cartridges
            && item.grenade_feed == entry.grenade_feed
            && item.grenade_mode == entry.grenade_mode
            && item.jammed == entry.jammed
            && item.addon_flags == entry.addon_flags
            && item.fire_mode_index == entry.fire_mode_index
            && item.upgrades == entry.upgrades
            && item.game_vertex_id == actor.game_vertex_id
            && item.level_vertex_id == actor.level_vertex_id
        {
            return;
        }
        item.position = actor.position;
        item.game_vertex_id = actor.game_vertex_id;
        item.level_vertex_id = actor.level_vertex_id;
        item.condition = entry.condition;
        item.ammo_elapsed = count;
        item.ammo_type = ammo_type;
        item.remaining_uses = uses;
        item.cartridges.clone_from(&entry.cartridges);
        item.grenade_feed = entry.grenade_feed;
        item.grenade_mode = entry.grenade_mode;
        item.jammed = entry.jammed;
        item.addon_flags = entry.addon_flags;
        item.fire_mode_index = entry.fire_mode_index;
        item.upgrades.clone_from(&entry.upgrades);
        self.publish_item(id);
    }
}
