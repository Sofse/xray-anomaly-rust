//! Equipment operations requested by a stalker controller. Target choice,
//! visibility and the decision to fire stay with the AI.
use super::*;
use crate::{hud_weapon::WeaponSpec, ui_inventory::InventoryManager};

#[derive(Debug, Clone)]
pub(super) struct NpcWeapon {
    pub id: u16,
    pub next_shot: f32,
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
            .and_modify(|s| s.id = id)
            .or_insert(NpcWeapon { id, next_shot: 0. });
        true
    }

    fn npc_weapon(&self, npc: u16) -> Option<u16> {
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
        let Some(ammo) = cfg.read_str(&gun.section, "ammo_class") else {
            return false;
        };
        let types: Vec<_> = ammo.split(',').map(str::trim).collect();
        let selected = usize::from(gun.ammo_type);
        let mut sources = Vec::new();
        let mut index = selected;
        for kind in std::iter::once(selected)
            .chain((0..types.len()).filter(|&i| i != selected && gun.ammo_elapsed == 0))
        {
            let Some(name) = types.get(kind) else {
                continue;
            };
            sources.extend(
                self.server_items
                    .values()
                    .filter(|s| {
                        s.parent_id == npc
                            && s.is_ammo_box()
                            && s.section == *name
                            && s.ammo_elapsed > 0
                    })
                    .map(|s| s.id),
            );
            if !sources.is_empty() {
                index = kind;
                break;
            }
        }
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
        gun.ammo_type = index as u8;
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
        self.npc_weapons.get_mut(&npc)?.next_shot = now + spec.fire_interval_sec();
        self.publish_item(id);
        Some(spec)
    }
}
