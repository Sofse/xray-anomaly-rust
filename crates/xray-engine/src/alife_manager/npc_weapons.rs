//! Equipment operations requested by a stalker controller. Target choice,
//! visibility and the decision to fire stay with the AI.
use super::*;
use crate::{hud_weapon::WeaponSpec, ui_inventory::InventoryManager};

#[derive(Debug, Clone)]
pub(super) struct NpcWeapon {
    pub id: u16,
    pub next_shot: f32,
    pub last_shot: Option<f32>,
}

impl AlifeManager {
    pub fn select_npc_weapon(&mut self, npc: u16, id: u16) -> bool {
        if !self
            .entities
            .get(&npc)
            .is_some_and(|e| e.online && e.health > 0. && e.role == EntityRole::Stalker)
            || !self.server_items.get(&id).is_some_and(|it| {
                it.online
                    && it.parent_id == npc
                    && it.ammo_magsize > 0
                    && !it.is_ammo_box()
                    && it.class() != "WP_KNIFE"
                    && it.section != "wpn_dynamo_hand"
            })
        {
            return false;
        }
        self.npc_weapons
            .entry(npc)
            .and_modify(|s| {
                if s.id != id {
                    s.id = id;
                    s.last_shot = None;
                }
            })
            .or_insert(NpcWeapon { id, next_shot: 0., last_shot: None });
        true
    }

    pub(crate) fn npc_weapon(&self, npc: u16) -> Option<u16> {
        let id = self.npc_weapons.get(&npc)?.id;
        let owner = self.entities.get(&npc)?;
        let item = self.server_items.get(&id)?;
        (owner.online
            && owner.role == EntityRole::Stalker
            && owner.health > 0.
            && item.online
            && item.parent_id == npc
            && !item.grenade_mode)
            .then_some(id)
    }

    pub(super) fn npc_reload_ammo<'a>(
        &self,
        gun: &crate::actor::ServerItem,
        cfg: &'a xray_core::ltx_loader::OwnedLtxDocument,
    ) -> Option<(u8, &'a str)> {
        let types = cfg
            .read_str(&gun.section, "ammo_class")?
            .split(',')
            .map(str::trim);
        let selected = usize::from(gun.ammo_type);
        let preferred = types
            .clone()
            .nth(selected)
            .map(|section| (selected, section));
        let alternatives = types
            .take(usize::from(u8::MAX) + 1)
            .enumerate()
            .filter(|&(index, _)| gun.ammo_elapsed == 0 && index != selected);
        preferred
            .into_iter()
            .chain(alternatives)
            .find_map(|(index, section)| {
                self.npc_ammo_boxes(gun.parent_id, section)
                    .next()
                    .map(|_| (index as u8, section))
            })
    }

    pub(super) fn npc_compatible_rounds(
        &self,
        gun: &crate::actor::ServerItem,
        cfg: &xray_core::ltx_loader::OwnedLtxDocument,
    ) -> u32 {
        let reserve = cfg
            .read_str(&gun.section, "ammo_class")
            .into_iter()
            .flat_map(|list| list.split(',').map(str::trim))
            .flat_map(|section| self.npc_ammo_boxes(gun.parent_id, section))
            .map(|id| u32::from(self.server_items[&id].ammo_elapsed))
            .fold(0, u32::saturating_add);
        reserve.saturating_add(u32::from(gun.ammo_elapsed))
    }

    fn npc_ammo_boxes<'a>(
        &'a self,
        owner: u16,
        section: &'a str,
    ) -> impl Iterator<Item = u16> + 'a {
        self.server_items.values().filter_map(move |item| {
            (item.parent_id == owner
                && item.online
                && item.is_ammo_box()
                && item.section == section
                && item.ammo_elapsed > 0)
                .then_some(item.id)
        })
    }

    /// Called at the reload mark. Shell-fed weapons transfer one cartridge per mark.
    pub(crate) fn npc_reload(
        &mut self,
        npc: u16,
        cfg: &xray_core::ltx_loader::OwnedLtxDocument,
    ) -> bool {
        let Some(id) = self.npc_weapon(npc) else {
            return false;
        };
        let gun = &self.server_items[&id];
        if gun.jammed {
            self.server_items.get_mut(&id).unwrap().jammed = false;
            self.publish_item(id);
            return true;
        }
        let shell = cfg.read_bool(&gun.section, "tri_state_reload", false);
        let mut needed = gun.ammo_magsize.saturating_sub(gun.ammo_elapsed);
        if shell {
            needed = needed.min(1);
        }
        if needed == 0 {
            return false;
        }
        let Some((index, section)) = self.npc_reload_ammo(gun, cfg) else {
            return false;
        };
        let sources: Vec<_> = self.npc_ammo_boxes(npc, section).collect();
        let mut loaded = 0;
        for source in sources {
            let item = self.server_items.get_mut(&source).unwrap();
            let take = (needed - loaded).min(item.ammo_elapsed);
            item.ammo_elapsed -= take;
            loaded += take;
            if item.ammo_elapsed == 0 {
                self.remove_entity(source);
            } else {
                self.publish_item(source);
            }
            if loaded == needed {
                break;
            }
        }
        if loaded == 0 {
            return false;
        }
        let gun = self.server_items.get_mut(&id).unwrap();
        gun.ammo_type = index;
        gun.ammo_elapsed += loaded;
        if super::items::shotgun(gun.class()) {
            gun.cartridges
                .resize(gun.ammo_elapsed as usize, gun.ammo_type);
        }
        self.publish_item(id);
        true
    }

    pub(crate) fn npc_round(
        &mut self,
        inventory: &InventoryManager,
        npc: u16,
        now: f32,
        roll: f32,
    ) -> Option<WeaponSpec> {
        let id = self.npc_weapon(npc)?;
        if now < self.npc_weapons[&npc].next_shot {
            return None;
        }
        let item = self.server_items.get_mut(&id)?;
        if item.ammo_elapsed == 0 || item.jammed {
            return None;
        }
        let mut spec = inventory.server_weapon_spec(item);
        let op = spec.operation.as_mut()?;
        if op.speed <= 0. {
            return None;
        }
        item.ammo_elapsed -= 1;
        item.cartridges.pop();
        item.jammed = roll < op.jam_probability();
        item.condition = (item.condition - op.wear[0]).clamp(0., 1.);
        let weapon = self.npc_weapons.get_mut(&npc)?;
        weapon.next_shot = now + spec.fire_interval_sec();
        weapon.last_shot = Some(now);
        self.publish_item(id);
        Some(spec)
    }
}
