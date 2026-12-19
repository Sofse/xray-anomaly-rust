use super::*;
use crate::actor::ServerItem;

impl InventoryItem {
    pub(crate) fn addon_section<'a>(
        settings: &'a OwnedLtxDocument,
        weapon: &str,
        mask: u8,
    ) -> Option<&'a str> {
        let (status, name, class) = match mask {
            1 => ("scope_status", "scope_name", "WP_SCOPE"),
            2 => (
                "grenade_launcher_status",
                "grenade_launcher_name",
                "WP_GLAUN",
            ),
            4 => ("silencer_status", "silencer_name", "WP_SILEN"),
            _ => return None,
        };
        let owner = if mask == 1 {
            settings.read_str(weapon, "scopes_sect").unwrap_or(weapon)
        } else {
            weapon
        };
        let section = settings.read_str(owner, name)?;
        (settings.read_i32(weapon, status, 0) == 2
            && settings.read_str(section, "class") == Some(class))
        .then_some(section)
    }

    // CWeapon::Weight + CWeaponMagazinedWGrenade::Weight. A permanent
    // attachment is already part of inv_weight. Both magazines travel with
    // the weapon regardless of which one is currently active.
    pub(super) fn payload_weight(&self, cfg: &OwnedLtxDocument) -> f32 {
        let addon_weight: f32 = [1, 2, 4]
            .into_iter()
            .filter(|&flag| self.addon_flags & flag != 0)
            .filter_map(|flag| Self::addon_section(cfg, &self.section, flag))
            .map(|name| cfg.read_f32(name, "inv_weight", 0.))
            .sum();
        let cartridge = |key: &str, index: usize| {
            cfg.read_str(&self.section, key)
                .and_then(|list| list.split(',').nth(index))
                .map(str::trim)
                .map_or(0., |ammo| {
                    let size = cfg.read_f32(ammo, "box_size", 0.);
                    if size > 0. {
                        cfg.read_f32(ammo, "inv_weight", 0.) / size
                    } else {
                        0.
                    }
                })
        };
        let rounds = self.ammo_elapsed.unwrap_or_default().max(0) as usize;
        let typed = self.cartridges.len().min(rounds);
        let mut weight = addon_weight;
        if typed < rounds {
            weight += (rounds - typed) as f32
                * cartridge("ammo_class", self.ammo_type.unwrap_or_default() as usize);
        }
        for &idx in &self.cartridges[..typed] {
            weight += cartridge("ammo_class", idx as usize);
        }
        if self.grenade_feed & 63 != 0 {
            weight += f32::from(self.grenade_feed & 63)
                * cartridge("grenade_class", (self.grenade_feed >> 6) as usize);
        }
        weight
    }

    pub(crate) fn feed_key(&self) -> &'static str {
        if self.grenade_mode {
            "grenade_class"
        } else {
            "ammo_class"
        }
    }
    pub(crate) fn feed_index(&self) -> usize {
        if self.grenade_mode {
            usize::from(self.grenade_feed >> 6)
        } else {
            self.ammo_type.unwrap_or_default() as usize
        }
    }
    pub(crate) fn loaded_count(&self) -> i64 {
        if self.grenade_mode {
            i64::from(self.grenade_feed & 63)
        } else {
            self.ammo_elapsed.unwrap_or_default()
        }
    }
}
impl InventoryManager {
    pub(crate) fn set_addon_flag(&mut self, uid: u64, mask: u8, installed: bool) {
        let item = self
            .items
            .iter_mut()
            .find(|it| it.uid == uid)
            .expect("equipped weapon");
        if installed {
            item.addon_flags |= mask;
        } else {
            item.addon_flags &= !mask;
        }
        if let Some(cfg) = &self.item_settings {
            Self::apply_configured_weight(item, cfg);
        }
    }

    pub(crate) fn clear_session_items(&mut self) {
        self.items.clear();
        self.repair_support = None;
        self.hover_target = None;
        self.selected_uid = None;
        self.stack_picker = None;
        self.drag = None;
        self.native_inventory = None;
        self.dialogue = None;
        self.item_uses_extra.clear();
        self.open = false;
        self.hud_sync_dirty = true;
    }
    fn copy_server_state(entry: &mut InventoryItem, item: &ServerItem) {
        entry.source_id = Some(i64::from(item.id));
        entry.condition = item.condition;
        entry.fire_mode_index = item.fire_mode_index;
        entry.upgrades.clone_from(&item.upgrades);
        entry.has_upgrades = !entry.upgrades.is_empty();
        entry.cartridges.clone_from(&item.cartridges);
        entry.jammed = item.jammed;
        entry.addon_flags = item.addon_flags;
        entry.grenade_mode = item.grenade_mode;
        entry.grenade_feed = item.grenade_feed;
        entry.remaining_uses = item.remaining_uses.map(i64::from);
        if item.ammo_magsize > 0 {
            entry.ammo_elapsed = Some(i64::from(item.ammo_elapsed));
            entry.ammo_type = Some(i64::from(item.ammo_type));
        }
    }

    pub(crate) fn server_weapon_spec(&self, item: &ServerItem) -> WeaponSpec {
        let mut entry = InventoryItem::from_section(u64::from(item.id), &item.section);
        Self::copy_server_state(&mut entry, item);
        let mut spec = build_weapon_spec_for_section(3, &item.section, entry.ammo_elapsed);
        self.configure_magazine(&entry, &mut spec);
        spec.reserve_ammo = 0;
        spec
    }

    fn from_world_item(&mut self, item: &ServerItem) -> InventoryItem {
        let mut entry = InventoryItem::from_section_indexed(
            self.allocate_uid(),
            &item.section,
            self.grid_index.as_deref(),
        );
        Self::copy_server_state(&mut entry, item);
        self.apply_item_metadata(&mut entry);
        entry
    }

    pub(crate) fn replace_weapon_entry(&mut self, uid: u64, server: &ServerItem) {
        let mut replacement = self.from_world_item(server);
        let old = self.item_mut(uid).expect("active weapon");
        replacement.uid = old.uid;
        replacement.equipped_slot = old.equipped_slot;
        replacement.grid_pos = old.grid_pos;
        replacement.source_scoc = old.source_scoc.take();
        replacement.ammo_section = old.ammo_section.take();
        *old = replacement;
        self.hud_sync_dirty = true;
    }

    /// The companion owns UI placement. ALife owns identity, contents and ownership.
    pub(crate) fn reconcile_items(&mut self, manager: &AlifeManager) {
        let mut seen = BTreeSet::new();
        self.items.retain_mut(|entry| {
            let Some(id) = entry.source_id.and_then(|id| u16::try_from(id).ok()) else {
                return true;
            };
            let Some(item) = manager.server_item(id) else {
                // A stale companion must not recreate a consumed world item.
                return manager.entity(id).map_or_else(
                    || {
                        !self.item_settings.as_deref().is_some_and(|settings| {
                            AlifeManager::supports_item(settings, &entry.section)
                        })
                    },
                    |e| {
                        Some(e.parent_id) == manager.host_actor_id
                            && e.section == entry.section
                            && seen.insert(id)
                    },
                );
            };
            if item.section != entry.section
                || !item.attached
                || Some(item.parent_id) != manager.host_actor_id
                || !seen.insert(id)
            {
                return false;
            }
            Self::copy_server_state(entry, item);
            if let Some(settings) = &self.item_settings {
                Self::apply_configured_weight(entry, settings);
            }
            true
        });
        for item in manager.server_items().values().filter(|s| {
            s.attached && Some(s.parent_id) == manager.host_actor_id && !seen.contains(&s.id)
        }) {
            let mut entry = self.from_world_item(item);
            entry.grid_pos = self.place_in_bag(&entry);
            self.items.push(entry);
        }
        self.hud_sync_dirty = true;
    }

    pub(super) fn take_world_item(
        &mut self,
        manager: &mut AlifeManager,
        id: u16,
        section: &str,
    ) -> bool {
        if self
            .items
            .iter()
            .any(|entry| entry.source_id == Some(i64::from(id)))
        {
            return false;
        }
        let Some(owner) = manager.host_actor().map(|actor| actor.id) else {
            return false;
        };
        let Some(live) = manager.entity(id) else {
            return false;
        };
        if !live.online
            || live.parent_id != INVALID_OBJECT_ID
            || live.section != section
            || !matches!(live.role, EntityRole::Weapon | EntityRole::InventoryItem)
        {
            return false;
        }
        let typed = manager.server_item(id);
        let mut entry = if let Some(item) = typed {
            if item.attached || !item.online || item.section != section {
                return false;
            }
            self.from_world_item(item)
        } else {
            // Preserve the existing generic pickup path for other save objects.
            let mut entry = InventoryItem::from_section(self.allocate_uid(), section);
            self.apply_item_metadata(&mut entry);
            entry.source_id = Some(i64::from(id));
            if let Some(record) = &live.source_scop {
                match &record.payload {
                    ScopAlifePayload::InventoryItem(s) => entry.condition = s.condition,
                    ScopAlifePayload::Weapon(w) => {
                        entry.condition = w.item.condition;
                        entry.ammo_elapsed = Some(i64::from(w.ammo_elapsed));
                        entry.ammo_type = Some(i64::from(w.ammo_type));
                    }
                    _ => {}
                }
            }
            entry
        };
        if self.total_weight_kg() + entry.weight_kg > self.carry_limit_kg() {
            return false;
        }
        let Some(cell) = self.place_in_bag(&entry) else {
            return false;
        };
        if typed.is_some() {
            if !manager.take_item(id) {
                return false;
            }
        } else {
            let live = manager.entities.get_mut(&id).unwrap();
            live.parent_id = owner;
            live.online = false;
            live.dirty_net_sync = true;
        }
        entry.grid_pos = Some(cell);
        self.items.push(entry);
        self.hover_target = None;
        self.hud_sync_dirty = true;
        true
    }

    pub(crate) fn remove_item_entry(&mut self, uid: u64) {
        self.items.retain(|entry| entry.uid != uid);
        if self.repair_support == Some(uid) {
            self.repair_support = None;
        }
        if self.selected_uid == Some(uid) {
            self.selected_uid = None;
        }
        if self.drag.as_ref().is_some_and(|d| d.item_uid == uid) {
            self.drag = None;
        }
        self.stack_picker = None;
        self.hud_sync_dirty = true;
    }

    pub(crate) fn apply_script_edits(
        &mut self,
        edits: Vec<(u16, xray_script::item::WeaponEdit)>,
    ) -> bool {
        let Some(settings) = &self.item_settings else {
            return false;
        };
        let mut changed = false;
        for (id, edit) in edits {
            let Some(item) = self
                .items
                .iter_mut()
                .find(|it| it.source_id == Some(i64::from(id)) && it.section == edit.section)
            else {
                continue;
            };
            if let Some(condition) = edit.condition {
                item.condition = condition;
                changed = true;
            }
            if let Some(upgrade) = edit.upgrade
                && crate::weapon_upgrades::available(settings, &item.section, &item.upgrades)
                    .contains(&upgrade)
            {
                item.upgrades.push(upgrade);
                item.has_upgrades = true;
                Self::apply_configured_weight(item, settings);
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn switch_launcher(&mut self, hw: &mut HudWeaponController) -> bool {
        let Some(op) = hw.active_weapon().operation.as_ref() else {
            return false;
        };
        let Some(weapon) = self.item(op.uid) else {
            return false;
        };
        let Some(settings) = &self.item_settings else {
            return false;
        };
        if !matches!(
            settings.read_str(&weapon.section, "class"),
            Some("WP_AK74" | "WP_GROZA")
        ) || settings
            .read_str(&weapon.section, "grenade_class")
            .is_none()
            || !(weapon.addon_flags & 2 != 0
                || settings.read_i32(&weapon.section, "grenade_launcher_status", 0) == 1)
        {
            return false;
        }
        self.item_mut(op.uid).unwrap().grenade_mode = !weapon.grenade_mode;
        self.sync_hud_weapon(hw);
        true
    }

    pub(crate) fn next_ammo(&self, uid: u64) -> Option<(usize, String)> {
        let item = self.item(uid)?;
        let list = self
            .item_settings
            .as_ref()?
            .read_str(&item.section, item.feed_key())?;
        let classes: Vec<_> = list.split(',').map(str::trim).collect();
        let start = item.feed_index();
        let next = (1..classes.len())
            .map(|offset| (start + offset) % classes.len())
            .find(|&index| {
                self.items
                    .iter()
                    .any(|e| e.section == classes[index] && e.ammo_elapsed.unwrap_or(0) > 0)
            });
        let index = next?;
        if item.grenade_mode && index > 3 {
            return None;
        }
        Some((index, classes[index].to_owned()))
    }

    pub(crate) fn cycle_ammo(&mut self, hw: &mut HudWeaponController) -> bool {
        let Some(op) = hw.active_weapon().operation.as_ref() else {
            return false;
        };
        let Some(item) = self.item(op.uid) else {
            return false;
        };
        if item.loaded_count() > 0 && !op.per_shell {
            return false;
        }
        let Some((index, selected)) = self.next_ammo(op.uid) else {
            return false;
        };
        let entry = self.item_mut(op.uid).unwrap();
        if entry.grenade_mode {
            if index > 3 {
                return false;
            }
            entry.grenade_feed = (index as u8) << 6;
        } else {
            entry.ammo_type = Some(index as i64);
            entry.ammo_section = Some(selected);
        }
        self.sync_hud_weapon(hw);
        true
    }

    fn ammo_for<'a>(&'a self, entry: &InventoryItem) -> Option<&'a str> {
        let index = entry.feed_index();
        self.item_settings
            .as_ref()?
            .read_str(&entry.section, entry.feed_key())?
            .split(',')
            .nth(index)
            .map(str::trim)
    }

    pub(super) fn configure_magazine(&self, item: &InventoryItem, spec: &mut WeaponSpec) {
        let Some(settings) = &self.item_settings else {
            return;
        };
        if settings
            .read_str(&item.section, "class")
            .is_some_and(crate::alife_manager::throwable)
        {
            spec.configure_operation(settings, item, &item.section);
            spec.clip_capacity = 0;
            spec.ammo_in_clip = 0;
            spec.reserve_ammo = 0;
            return;
        }
        let Some(size) = settings
            .read_str(&item.section, "ammo_mag_size")
            .and_then(|v| v.parse::<u32>().ok())
        else {
            return;
        };
        spec.rpm =
            crate::weapon_upgrades::value(settings, &item.section, &item.upgrades, "rpm", spec.rpm);
        let size = if item.grenade_mode { 1 } else { size };
        spec.clip_capacity = size;
        let ammo = item
            .cartridges
            .last()
            .and_then(|&idx| {
                settings
                    .read_str(&item.section, "ammo_class")?
                    .split(',')
                    .nth(idx as usize)
                    .map(str::trim)
            })
            .or_else(|| self.ammo_for(item));
        if let Some(ammo) = ammo {
            spec.configure_operation(settings, item, ammo);
            if let Some(operation) = &mut spec.operation {
                for wear in &mut operation.wear {
                    *wear *= self.weapon_degradation;
                }
            }
        }
        spec.ammo_in_clip = item.loaded_count().clamp(0, i64::from(size)) as u32;
        spec.reserve_ammo = self.ammo_for(item).map_or(0, |section| {
            self.items
                .iter()
                .filter(|entry| entry.section == section)
                .filter_map(|entry| entry.ammo_elapsed.and_then(|n| u32::try_from(n).ok()))
                .fold(0, u32::saturating_add)
        });
    }

    /// Commit shot/reload mutations before an equipment edit can rebuild HUD slots.
    pub(crate) fn commit_magazine(&mut self, hw: &HudWeaponController) {
        let spec = hw.active_weapon();
        let Some(i) = self.items.iter().position(|it| {
            it.equipped_slot.and_then(EquipmentSlot::hud_slot_number) == Some(hw.active_slot)
                && it.section == spec.section
                && it.ammo_elapsed.is_some()
        }) else {
            return;
        };
        if let Some(op) = &spec.operation {
            if self.items[i].uid != op.uid {
                return;
            }
            self.items[i].condition = op.condition;
            self.items[i].jammed = op.jammed;
            if !self.items[i].grenade_mode {
                self.items[i].fire_mode_index = op.mode;
            }
        }
        if spec.fire_mode == WeaponFireMode::Melee {
            return;
        }
        let previous = self.items[i].loaded_count();
        let current = i64::from(spec.ammo_in_clip);
        if previous == current {
            return;
        }
        // bind_dynamo_hand.OnHold restores its internal cycle, never from a box.
        if current > previous && !spec.operation.as_ref().is_some_and(|op| op.dynamo) {
            let Some(section) = self.ammo_for(&self.items[i]).map(str::to_owned) else {
                self.hud_sync_dirty = true;
                return;
            };
            let mut needed = current - previous;
            let available: i64 = self
                .items
                .iter()
                .filter(|it| it.section == section)
                .filter_map(|it| it.ammo_elapsed)
                .map(|n| n.max(0))
                .sum();
            if available < needed {
                self.hud_sync_dirty = true;
                return;
            }
            let unit_weight = self.item_settings.as_ref().map(|settings| {
                settings.read_f32(&section, "inv_weight", 0.)
                    / settings.read_f32(&section, "box_size", 1.).max(1.)
            });
            for reserve in self.items.iter_mut().filter(|it| it.section == section) {
                if let Some(count) = reserve.ammo_elapsed.as_mut() {
                    let take = needed.min((*count).max(0));
                    *count -= take;
                    needed -= take;
                    if let Some(weight) = unit_weight {
                        reserve.weight_kg = *count as f32 * weight;
                    }
                    if needed == 0 {
                        break;
                    }
                }
            }
            self.hud_sync_dirty = true;
        }
        let entry = &mut self.items[i];
        if self.item_settings.as_ref().is_some_and(|cfg| {
            matches!(
                cfg.read_str(&entry.section, "class"),
                Some("WP_BM16" | "WP_SHOTG" | "WP_ASHTG" | "WP_RG6")
            )
        }) {
            entry
                .cartridges
                .resize(current as usize, entry.ammo_type.unwrap_or(0) as u8);
            self.hud_sync_dirty = true;
        }
        if entry.grenade_mode {
            entry.grenade_feed = (entry.grenade_feed & 0xc0) | current as u8;
        } else {
            entry.ammo_elapsed = Some(current);
        }
        if let Some(cfg) = &self.item_settings {
            Self::apply_configured_weight(entry, cfg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EngineInput, MouseButton, camera::FirstPersonCamera};
    use xray_core::ltx_loader::LoadedLtxSource;

    #[test]
    fn reload_above_pm_capacity_spends_only_matching_rounds() {
        let mut inventory = InventoryManager::new();
        let config = LoadedLtxSource {
            virtual_path: "weapons.ltx".into(),
            depth: 0,
            text: "[wpn_fort]\nammo_mag_size=12\nammo_class=ammo_9x18_fmj,ammo_9x18_pmm\n".into(),
        };
        inventory.item_settings = Some(Arc::new(OwnedLtxDocument::from_sources(&[config])));
        let fort = inventory.add_item("wpn_fort");
        let fmj = inventory.add_item("ammo_9x18_fmj");
        let pmm = inventory.add_item("ammo_9x18_pmm");
        inventory.item_mut(fort).unwrap().ammo_elapsed = Some(9);
        inventory.item_mut(fmj).unwrap().ammo_elapsed = Some(4);
        inventory.item_mut(pmm).unwrap().ammo_elapsed = Some(5);
        let mut hud = HudWeaponController::default();
        assert!(inventory.equip_item(fort, EquipmentSlot::Pistol, Some(&mut hud), None));
        assert_eq!(hud.active_weapon().reserve_ammo, 4);
        let mut input = EngineInput::new();
        let mut camera = FirstPersonCamera::default();
        input.on_key_down(EngineInput::VK_KEY_R);
        hud.step(0.01, &input, &mut camera, [0.; 3], 0., None, None, None);
        input.begin_frame();
        input.on_key_up(EngineInput::VK_KEY_R);
        hud.step(5., &input, &mut camera, [0.; 3], 5., None, None, None);
        inventory.commit_magazine(&hud);
        assert_eq!(inventory.item(fort).unwrap().ammo_elapsed, Some(12));
        assert_eq!(inventory.item(fmj).unwrap().ammo_elapsed, Some(1));
        assert_eq!(inventory.item(pmm).unwrap().ammo_elapsed, Some(5));
        input.begin_frame();
        input.on_mouse_down(MouseButton::Left);
        assert!(
            hud.step(0.1, &input, &mut camera, [0.; 3], 5.1, None, None, None)
                .is_some()
        );
        inventory.commit_magazine(&hud);
        assert!(inventory.unequip_slot(EquipmentSlot::Pistol, Some(&mut hud), None));
        assert!(inventory.equip_item(fort, EquipmentSlot::Pistol, Some(&mut hud), None));
        assert_eq!(hud.active_weapon().ammo_in_clip, 11);
        assert_eq!(hud.active_weapon().reserve_ammo, 1);
        assert_eq!(inventory.item(fort).unwrap().source_id, None);
    }
}
