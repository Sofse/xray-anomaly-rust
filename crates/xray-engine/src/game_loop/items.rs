use super::*;
mod grenades;
mod maintenance;
#[cfg(test)]
mod stock_tests;
use crate::ui_inventory::UseTarget;
use xray_script::item::ItemState;

impl EngineRuntime {
    /// Scripted rewards and starting supplies use the same registry as all.spawn objects.
    pub fn give_weapon_item(
        &mut self,
        section: &str,
        rounds: u16,
        ammo_type: u8,
    ) -> Result<u16, String> {
        let settings = self
            .inventory
            .item_settings
            .as_ref()
            .ok_or("missing system.ltx")?;
        let manager = self.alife.as_mut().ok_or("no session")?;
        let class = settings.read_str(section, "class").ok_or("unknown item")?;
        let clsid = self.scripts.script_clsid_index(class).unwrap_or(-1);
        let item = crate::actor::ServerItem::from_loadout(
            settings,
            section,
            clsid,
            manager.host_actor().ok_or("no actor")?,
            rounds,
            ammo_type,
        )?;
        if item.is_ammo_box() && rounds == 0 {
            return Err("empty box".into());
        }
        let id = manager
            .register_server_item(item)
            .map_err(|e| format!("{e:?}"))?;
        if let Err(e) = self.sync_item_views() {
            self.alife.as_mut().unwrap().remove_entity(id);
            return Err(e.to_string());
        }
        self.inventory.reconcile_items(self.alife.as_ref().unwrap());
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        Ok(id)
    }

    /// Return the current feed by cartridge section, preserving mixed shell types.
    /// Stage new boxes before mutating any existing stack or the weapon.
    pub fn unload_active_weapon(&mut self) -> Result<bool, String> {
        let Some(op) = self.hud_weapon.active_weapon().operation.as_ref() else {
            return Ok(false);
        };
        let uid = op.uid;
        let Some(gun) = self.inventory.item(uid) else {
            return Ok(false);
        };
        let count = u16::try_from(gun.loaded_count()).map_err(|_| "invalid clip")?;
        if count == 0 || op.binoculars || op.dynamo || op.melee_secondary.is_some() {
            return Ok(false);
        }
        let settings = self.inventory.item_settings.as_ref().ok_or("no settings")?;
        let feeds: Vec<_> = settings
            .read_str(&gun.section, gun.feed_key())
            .ok_or("no ammo_class")?
            .split(',')
            .map(str::trim)
            .collect();
        let mut returned = std::collections::BTreeMap::new();
        if gun.grenade_mode || gun.cartridges.is_empty() {
            returned.insert(
                *feeds.get(gun.feed_index()).ok_or("invalid ammo type")?,
                count,
            );
        } else {
            if gun.cartridges.len() != usize::from(count) {
                return Err("invalid shell count".into());
            }
            for &kind in &gun.cartridges {
                *returned
                    .entry(*feeds.get(usize::from(kind)).ok_or("invalid shell type")?)
                    .or_default() += 1;
            }
        }
        let manager = self.alife.as_mut().ok_or("no session")?;
        let actor = manager.host_actor().ok_or("no actor")?;
        let owned = |id: i64| {
            manager
                .server_item(u16::try_from(id).ok()?)
                .filter(|it| it.parent_id == actor.id && it.attached)
        };
        let source = gun
            .source_id
            .and_then(owned)
            .ok_or("missing owned weapon")?;
        if source.section != gun.section
            || source.ammo_elapsed as i64 != gun.ammo_elapsed.unwrap_or_default()
            || source.grenade_feed != gun.grenade_feed
            || source.cartridges != gun.cartridges
        {
            return Err("weapon state changed".into());
        }
        let mut fills = Vec::new();
        let mut supply = Vec::new();
        for (ammo, mut remaining) in returned {
            let capacity = u16::try_from(settings.read_i32(ammo, "box_size", 0))
                .ok()
                .filter(|n| *n > 0)
                .ok_or("invalid box capacity")?;
            let class = settings.read_str(ammo, "class").ok_or("unknown ammo")?;
            let clsid = self.scripts.script_clsid_index(class).unwrap_or(-1);
            // CWeaponMagazined::UnloadMagazine completes exactly one box per
            // section: the first non-empty one found by CInventory::GetAny
            // (CWeaponAmmo::Useful rejects empty boxes), up to its free space;
            // the remainder spawns fresh boxes.
            if let Some(entry) = self.inventory.items.iter().find(|it| {
                it.section == ammo
                    && it.source_id.and_then(owned).is_some_and(|s| {
                        s.is_ammo_box()
                            && s.section == ammo
                            && s.ammo_elapsed > 0
                            && Some(i64::from(s.ammo_elapsed)) == it.ammo_elapsed
                    })
            }) {
                let n = remaining.min(capacity.saturating_sub(entry.ammo_elapsed.unwrap() as u16));
                if n > 0 {
                    fills.push((entry.uid, n));
                    remaining -= n;
                }
            }
            while remaining > 0 {
                let n = remaining.min(capacity);
                supply.push(crate::actor::ServerItem::from_loadout(
                    settings, ammo, clsid, actor, n, 0,
                )?);
                remaining -= n;
            }
        }
        let mut created = Vec::new();
        for item in supply {
            match manager.register_server_item(item) {
                Ok(id) => created.push(id),
                Err(err) => {
                    for id in created {
                        manager.remove_entity(id);
                    }
                    return Err(format!("{err:?}"));
                }
            }
        }
        for (id, n) in fills {
            *self
                .inventory
                .item_mut(id)
                .unwrap()
                .ammo_elapsed
                .as_mut()
                .unwrap() += i64::from(n);
        }
        let gun = self.inventory.item_mut(uid).unwrap();
        if gun.grenade_mode {
            gun.grenade_feed &= 0xc0;
        } else {
            gun.ammo_elapsed = Some(0);
            gun.cartridges.clear();
        }
        self.sync_item_views().map_err(|e| e.to_string())?;
        self.inventory.reconcile_items(self.alife.as_ref().unwrap());
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        Ok(true)
    }

    pub(crate) fn change_ammo(&mut self) -> Result<bool, String> {
        let Some(op) = self.hud_weapon.active_weapon().operation.as_ref() else {
            return Ok(false);
        };
        if op.jammed || self.inventory.next_ammo(op.uid).is_none() {
            return Ok(false);
        }
        if !op.per_shell
            && self.hud_weapon.active_weapon().ammo_in_clip > 0
            && !self.unload_active_weapon()?
        {
            return Ok(false);
        }
        Ok(self.inventory.cycle_ammo(&mut self.hud_weapon))
    }

    /// WeaponMagazined::CanAttach / Detach for single-section, removable addons.
    fn removable_addon(&self, weapon: &str, mask: u8) -> Option<&str> {
        let settings = self.inventory.item_settings.as_ref()?;
        crate::ui_inventory::InventoryItem::addon_section(settings, weapon, mask)
    }

    // item_weapon.script attach_scope / detach_scope replace the weapon with
    // its configured child or parent. Both sections must exist and agree.
    fn swap_script_scope(&mut self, scope: Option<u64>) -> Result<bool, String> {
        self.sync_item_views().map_err(|e| e.to_string())?;
        let Some(gun) = self
            .hud_weapon
            .active_weapon()
            .operation
            .as_ref()
            .and_then(|op| self.inventory.item(op.uid))
        else {
            return Ok(false);
        };
        let Some(id) = gun.source_id.and_then(|v| u16::try_from(v).ok()) else {
            return Ok(false);
        };
        let uid = gun.uid;
        let settings = self.inventory.item_settings.as_ref().ok_or("no settings")?;
        let Some(parent) = settings.read_str(&gun.section, "parent_section") else {
            return Ok(false);
        };
        let manager = self.alife.as_mut().ok_or("no session")?;
        let actor = manager.host_actor().ok_or("no actor")?;
        let Some(old) = manager.server_item(id).filter(|s| {
            s.parent_id == actor.id && s.section == gun.section && s.attached && s.online
        }) else {
            return Ok(false);
        };
        let (target, name, taken) = if let Some(scope) = scope {
            if parent != gun.section || gun.addon_flags & 1 != 0 {
                return Ok(false);
            }
            let Some(it) = self.inventory.item(scope) else {
                return Ok(false);
            };
            let Some(item) = it
                .source_id
                .and_then(|i| manager.server_item(u16::try_from(i).ok()?))
                .filter(|s| {
                    s.parent_id == actor.id && s.attached && s.online && s.section == it.section
                })
            else {
                return Ok(false);
            };
            (
                format!("{parent}_{}", item.section),
                item.section.as_str(),
                Some(item.id),
            )
        } else {
            let Some(name) = gun
                .section
                .strip_prefix(parent)
                .and_then(|s| s.strip_prefix('_'))
            else {
                return Ok(false);
            };
            (parent.to_owned(), name, None)
        };
        if settings.read_str("addons_table", name) != Some("scope")
            || !settings
                .read_str(parent, "scopes")
                .is_some_and(|s| s.split(',').any(|n| n.trim() == name))
            || settings.read_str(&target, "parent_section") != Some(parent)
            || ["class", "ammo_class", "ammo_mag_size", "grenade_class"]
                .iter()
                .any(|key| settings.read_str(&target, key) != settings.read_str(&gun.section, key))
        {
            return Ok(false);
        }
        let mut replacement = crate::actor::ServerItem::from_loadout(
            settings,
            &target,
            old.script_clsid,
            actor,
            old.ammo_elapsed,
            old.ammo_type,
        )?;
        replacement.addon_flags = old.addon_flags;
        replacement.grenade_feed = old.grenade_feed;
        replacement.grenade_mode = old.grenade_mode;
        replacement.cartridges.clone_from(&old.cartridges);
        replacement.upgrades.clone_from(&old.upgrades);
        replacement.condition = old.condition;
        replacement.jammed = old.jammed;
        replacement.fire_mode_index = old.fire_mode_index;
        replacement.spawn_id = old.spawn_id;
        let returned = if taken.is_none() {
            Some(crate::actor::ServerItem::from_loadout(
                settings,
                name,
                self.scripts.script_clsid_index("II_FOOD").unwrap_or(-1),
                actor,
                0,
                0,
            )?)
        } else {
            None
        };
        let new_id = manager
            .register_server_item(replacement)
            .map_err(|e| format!("{e:?}"))?;
        if let Some(item) = returned
            && let Err(e) = manager.register_server_item(item)
        {
            manager.remove_entity(new_id);
            return Err(format!("{e:?}"));
        }
        if let Some(taken) = taken
            && manager.remove_entity(taken).is_none()
        {
            manager.remove_entity(new_id);
            return Ok(false);
        }
        manager
            .remove_entity(id)
            .ok_or("cannot retire source weapon")?;
        self.inventory
            .replace_weapon_entry(uid, manager.server_item(new_id).unwrap());
        self.inventory.reconcile_items(manager);
        self.sync_item_views().map_err(|e| e.to_string())?;
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        Ok(true)
    }

    pub fn attach_active_addon(&mut self, uid: u64) -> Result<bool, String> {
        let Some(weapon) = self
            .hud_weapon
            .active_weapon()
            .operation
            .as_ref()
            .and_then(|op| self.inventory.item(op.uid))
        else {
            return Ok(false);
        };
        let Some(addon) = self.inventory.item(uid) else {
            return Ok(false);
        };
        let Some(id) = addon.source_id.and_then(|id| u16::try_from(id).ok()) else {
            return Ok(false);
        };
        if self
            .inventory
            .item_settings
            .as_ref()
            .is_some_and(|s| s.read_str("addons_table", &addon.section) == Some("scope"))
        {
            return self.swap_script_scope(Some(uid));
        }
        let Some(mask) = [1, 2, 4].into_iter().find(|&mask| {
            weapon.addon_flags & mask == 0
                && self.removable_addon(&weapon.section, mask) == Some(addon.section.as_str())
        }) else {
            return Ok(false);
        };
        let weapon_uid = weapon.uid;
        let Some(manager) = self.alife.as_mut() else {
            return Ok(false);
        };
        if !manager
            .server_item(id)
            .is_some_and(|s| s.attached && s.section == addon.section)
            || weapon
                .source_id
                .and_then(|v| manager.server_item(v as u16))
                .is_none_or(|s| !s.attached || s.section != weapon.section)
        {
            return Ok(false);
        }
        if manager.remove_entity(id).is_none() {
            return Ok(false);
        }
        self.inventory.set_addon_flag(weapon_uid, mask, true);
        self.inventory.remove_item_entry(uid);
        self.sync_item_views().map_err(|e| e.to_string())?;
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        Ok(true)
    }

    pub fn detach_active_addon(&mut self, mask: u8) -> Result<bool, String> {
        let Some(weapon) = self
            .hud_weapon
            .active_weapon()
            .operation
            .as_ref()
            .and_then(|op| self.inventory.item(op.uid))
        else {
            return Ok(false);
        };
        if mask == 1 && weapon.addon_flags & 1 == 0 {
            return self.swap_script_scope(None);
        }
        if mask == 2 && (weapon.grenade_mode || weapon.grenade_feed & 63 != 0) {
            return Ok(false);
        }
        if weapon.addon_flags & mask == 0 || weapon.source_id.is_none() {
            return Ok(false);
        }
        let uid = weapon.uid;
        let Some(section) = self
            .removable_addon(&weapon.section, mask)
            .map(str::to_owned)
        else {
            return Ok(false);
        };
        self.give_weapon_item(&section, 0, 0)?;
        self.inventory.set_addon_flag(uid, mask, false);
        self.sync_item_views().map_err(|e| e.to_string())?;
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        Ok(true)
    }

    pub fn reload_npc_weapon(&mut self, npc: u16) -> Result<bool, ScriptError> {
        let (Some(manager), Some(settings)) = (&mut self.alife, &self.inventory.item_settings)
        else {
            return Ok(false);
        };
        let changed = manager.npc_reload(npc, settings);
        if changed {
            self.sync_item_views()?;
        }
        Ok(changed)
    }

    pub fn fire_npc_weapon(
        &mut self,
        npc: u16,
        origin: [f32; 3],
        direction: [f32; 3],
    ) -> Result<bool, ScriptError> {
        if !origin.iter().chain(&direction).all(|n| n.is_finite()) {
            return Ok(false);
        }
        let length = direction[0].hypot(direction[1]).hypot(direction[2]);
        if length <= f32::EPSILON || !length.is_finite() {
            return Ok(false);
        }
        let Some(manager) = &mut self.alife else {
            return Ok(false);
        };
        let Some(spec) = manager.npc_round(
            &self.inventory,
            npc,
            self.elapsed_sec,
            self.hud_weapon.unit_random(),
        ) else {
            return Ok(false);
        };
        let velocity = manager.entities[&npc].velocity;
        if let Some(op) = &spec.operation {
            self.hud_weapon.particles.shoot(
                &op.effects,
                origin,
                None,
                direction.map(|v| v / length),
                velocity,
            );
        }
        let hearing_distance = self.hud_weapon
            .play_report(&mut self.audio, &spec, origin, velocity, false);
        manager.remember_gunshot(npc, origin, self.elapsed_sec, hearing_distance);
        self.hud_weapon.launch(
            spec,
            manager.level_id,
            origin,
            direction.map(|v| v / length),
            velocity,
            Some(npc),
        );
        self.sync_item_views()?;
        Ok(true)
    }

    pub fn client_item(&self, id: u16) -> Option<&ItemState> {
        self.client_items.get(&id)
    }

    /// The direct level launcher has no script registrators. A bootstrapped
    /// session also owns the Lua pair for each active item.
    pub(super) fn sync_item_views(&mut self) -> Result<(), ScriptError> {
        let Some(manager) = self.alife.as_mut() else {
            return Ok(());
        };
        if self
            .inventory
            .apply_script_edits(self.scripts.take_weapon_edits())
        {
            self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        }
        for entry in &self.inventory.items {
            manager.sync_owned(entry);
        }
        let depleted: Vec<_> = manager
            .server_items()
            .values()
            .filter(|it| it.attached && it.is_ammo_box() && it.ammo_elapsed == 0)
            .map(|it| it.id)
            .collect();
        for id in depleted {
            manager.remove_entity(id);
        }
        let scripted = self.scripts.has_factory_class("S_ACTOR");
        if scripted && let Some(actor) = manager.server_actor() {
            let transform = (
                actor.position,
                actor.angle,
                actor.game_vertex_id,
                actor.level_vertex_id,
            );
            if self.item_owner_transform != Some(transform) {
                self.scripts.publish_item_owner(
                    actor.id,
                    actor.parent_id,
                    actor.script_clsid,
                    &actor.section,
                    &actor.name,
                    actor.position,
                    actor.angle,
                    actor.game_vertex_id,
                    actor.level_vertex_id,
                    actor.story_id,
                )?;
                self.item_owner_transform = Some(transform);
            }
        }
        let retired: Vec<_> = self
            .client_items
            .keys()
            .copied()
            .filter(|&id| !manager.server_item(id).is_some_and(|s| s.online))
            .collect();
        for id in retired {
            self.client_items.remove(&id);
            if let Some(uid) = self
                .inventory
                .items
                .iter()
                .find(|it| it.source_id == Some(i64::from(id)))
                .map(|it| it.uid)
            {
                self.inventory.remove_item_entry(uid);
                self.inventory.sync_hud_weapon(&mut self.hud_weapon);
            }
            if scripted {
                self.scripts.retire_item(id)?;
            }
        }
        for item in manager.server_items().values().filter(|s| s.online) {
            let previous = self.client_items.get(&item.id);
            if previous.is_some_and(|s| {
                s.parent == item.parent_id
                    && s.position == item.position
                    && s.angle == item.angle
                    && s.game_vertex == item.game_vertex_id
                    && s.level_vertex == item.level_vertex_id
                    && s.rounds == item.ammo_elapsed
                    && s.condition == item.condition
                    && s.uses == item.remaining_uses
                    && s.ammo_type == item.ammo_type
                    && s.fire_mode_index == item.fire_mode_index
                    && s.jammed == item.jammed
                    && s.upgrades == item.upgrades
                    && s.grenade_feed == item.grenade_feed
                    && s.grenade_mode == item.grenade_mode
                    && s.addon_flags == item.addon_flags
                    && s.capacity == item.ammo_magsize
                    && s.section == item.section
                    && s.name == item.name
            }) {
                continue;
            }
            let state = ItemState {
                id: item.id,
                parent: item.parent_id,
                class: item.clsid,
                script_class: item.script_clsid,
                name: item.name.clone(),
                section: item.section.clone(),
                position: item.position,
                angle: item.angle,
                game_vertex: item.game_vertex_id,
                level_vertex: item.level_vertex_id,
                story: item.story_id,
                ammo_type: item.ammo_type,
                addon_flags: item.addon_flags,
                fire_mode_index: item.fire_mode_index,
                jammed: item.jammed,
                upgrades: item.upgrades.clone(),
                allowed_upgrades: if item.attached
                    && manager
                        .server_actor()
                        .is_some_and(|a| a.id == item.parent_id)
                    && item.class().starts_with("WP_")
                    && item.ammo_magsize > 0
                {
                    self.inventory
                        .item_settings
                        .as_ref()
                        .map(|settings| {
                            crate::weapon_upgrades::available(
                                settings,
                                &item.section,
                                &item.upgrades,
                            )
                        })
                        .unwrap_or_default()
                } else {
                    Vec::new()
                },
                grenade_feed: item.grenade_feed,
                grenade_mode: item.grenade_mode,
                capacity: item.ammo_magsize,
                rounds: item.ammo_elapsed,
                uses: item.remaining_uses,
                condition: item.condition,
                can_take:!item.transient_bolt,
            };
            if scripted {
                self.scripts.publish_item(
                    &state,
                    previous.is_none(),
                    &item.source_packet.as_ref().unwrap().alife().custom_data,
                )?;
            }
            self.client_items.insert(item.id, state);
        }
        self.refresh_level_clients();
        Ok(())
    }

    fn line_clear(&self, point: [f32; 3]) -> bool {
        let start = self.camera.position;
        let delta: [f32; 3] = std::array::from_fn(|i| point[i] - start[i]);
        let length = delta[0].hypot(delta[1]).hypot(delta[2]);
        length.is_finite()
            && length > 0.04
            && self.world.as_ref().is_some_and(|world| {
                world
                    .raycast_cform(start, delta.map(|v| v / length), length - 0.04, false)
                    .is_none()
            })
    }

    pub(super) fn scan_interaction(&mut self) {
        if let Some(UseTarget::Pickup { entity_id, .. }) = self.inventory.scan_use_target(
            self.camera.position,
            self.camera.forward(),
            self.alife.as_ref(),
        ) {
            if !self
                .alife
                .as_ref()
                .and_then(|mgr| mgr.entity(entity_id))
                .is_some_and(|item| {
                    let mut target = item.position;
                    target[1] += 0.15;
                    self.line_clear(target)
                })
            {
                self.inventory.hover_target = None;
            }
        }
    }

    pub fn interact(&mut self) -> Result<bool, ScriptError> {
        if self.use_mount() { return Ok(true); }
        self.scan_interaction();
        let taken = self
            .inventory
            .interact_with_target(self.alife.as_mut(), Some(&mut self.audio));
        if taken {
            self.sync_item_views()?;
        }
        Ok(taken)
    }

    /// Reject a blocked throw or a void below the target without detaching anything.
    pub fn drop_inventory_item(&mut self, uid: u64) -> Result<bool, ScriptError> {
        let Some(entry) = self.inventory.item(uid) else {
            return Ok(false);
        };
        if self.inventory.item_settings.as_ref().is_some_and(|cfg| cfg.read_bool(&entry.section, "quest_item", false)) {
            return Ok(false);
        }
        let Some(id) = entry.source_id.and_then(|id| u16::try_from(id).ok()) else {
            return Ok(false);
        };
        let Some(world) = self.world.as_ref() else {
            return Ok(false);
        };
        let [x, y, z] = self.physics.feet_position;
        // A pickup may have been on a table. Probe from eye height and
        // shorten the throw if a wall occludes the landing point.
        let Some(model) = &world.cform else {
            return Ok(false);
        };
        let bvh = model.build_bvh();
        let eye = self.camera.position;
        let Some(pos) = [1.25, 0.95, 0.65].into_iter().find_map(|reach| {
            let origin = [
                x + self.camera.yaw.sin() * reach,
                eye[1],
                z + self.camera.yaw.cos() * reach,
            ];
            let hit = bvh.raycast_nearest(origin, [0., -1., 0.], eye[1] - y + 2., true)?;
            let pos = [origin[0], hit.point[1] + 0.07, origin[2]];
            let delta: [f32; 3] = std::array::from_fn(|i| pos[i] - eye[i]);
            let length = delta[0].hypot(delta[1]).hypot(delta[2]);
            (length < 3.2
                && bvh
                    .raycast_nearest(eye, delta.map(|v| v / length), length - 0.04, false)
                    .is_none())
            .then_some(pos)
        }) else {
            return Ok(false);
        };
        let Some(mgr) = self.alife.as_mut() else {
            return Ok(false);
        };
        if !mgr
            .server_item(id)
            .is_some_and(|s| s.section == entry.section && s.attached)
        {
            return Ok(false);
        }
        let Some(level) = mgr.level_id else {
            return Ok(false);
        };
        let Some(ai) = world.level_ai.as_ref() else {
            return Ok(false);
        };
        let Some(local) = ai
            .find_vertex_by_position(pos)
            .or_else(|| ai.nearest_vertex(pos))
        else {
            return Ok(false);
        };
        let Some((game, _)) = mgr.game_graph().and_then(|g| {
            g.resolve_game_vertex_from_level(level, local)
                .or_else(|| g.nearest_vertex_on_level(level, pos))
        }) else {
            return Ok(false);
        };
        mgr.sync_owned(entry);
        if !mgr.drop_item(id, pos, game, local) {
            return Ok(false);
        }
        if entry.equipped_slot.and_then(|slot| slot.hud_slot_number())
            == Some(self.hud_weapon.active_slot)
        {
            self.hud_weapon.select_inventory_slot(1);
        }
        self.inventory.remove_item_entry(uid);
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        self.sync_item_views()?;
        Ok(true)
    }
}
