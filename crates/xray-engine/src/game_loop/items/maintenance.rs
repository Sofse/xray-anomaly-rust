//! Weapon targets of item_repair.script, UIRepair::InitInventory/OnItemSelect/OnRepair.
use super::*;

struct Repair {
    weapon: u64,
    condition: f32,
    costs: Vec<(u64, u16, i64)>,
}

impl EngineRuntime {
    fn plan_weapon_repair(&self, kit: u64, extra: Option<u64>) -> Option<Repair> {
        let inv = &self.inventory;
        let manager = self.alife.as_ref()?;
        let owner = manager.host_actor_id?;
        let cfg = inv.item_settings.as_ref()?;
        let gun = inv.item(self.hud_weapon.active_weapon().operation.as_ref()?.uid)?;
        let supply = inv.item(kit)?;
        let section = &supply.section;
        let owned = |uid| {
            let item = inv.item(uid)?;
            let id = u16::try_from(item.source_id?).ok()?;
            let s = manager.server_item(id)?;
            (s.attached && s.parent_id == owner && s.section == item.section && s.online)
                .then_some(id)
        };
        let weapon_id = owned(gun.uid)?;
        let kit_id = owned(kit)?;
        let permits = |key: &str, target: &str| {
            cfg.read_str(section, key)
                .is_some_and(|s| s.split(',').any(|v| v.trim() == target))
        };
        let ty = cfg
            .read_str(&gun.section, "repair_type")
            .unwrap_or(&gun.section);
        let old = (f64::from(gun.condition) * 100.).ceil();
        let num = |key: &str| {
            cfg.read_str(section, key)?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        };
        if weapon_id == kit_id
            || !crate::weapon_upgrades::maintenance_kit(cfg, section)
            || !permits("repair_only", ty)
            || !old.is_finite()
            || old < num("repair_min_condition")? * 100.
            || old > num("repair_max_condition")? * 100.
        {
            return None;
        }
        let mut costs = vec![(kit, kit_id, supply.remaining_uses?)];
        let mut new = old + (num("repair_add_condition")? * 100.).floor();
        if let Some(uid) = extra {
            let part = inv.item(uid)?;
            let part_id = owned(uid)?;
            if part_id == weapon_id
                || part_id == kit_id
                || !cfg.read_bool(section, "repair_use_parts", false)
                || !permits("repair_parts_sections", &part.section)
                || !crate::weapon_upgrades::maintenance_kit(cfg, &part.section)
            {
                return None;
            }
            let bonus = cfg
                .read_str(&part.section, "repair_part_bonus")
                .and_then(|s| s.parse::<f64>().ok())
                .or_else(|| num("repair_part_bonus"))?;
            new +=
                ((bonus * 100.).floor() * num("repair_parts_multi").unwrap_or(1.)).clamp(0., 100.);
            costs.push((uid, part_id, part.remaining_uses?));
        }
        if !new.is_finite() || new <= old || costs.iter().any(|&(_, _, n)| n < 1) {
            return None;
        }
        Some(Repair {
            weapon: gun.uid,
            condition: (new.min(100.) / 100.) as f32,
            costs,
        })
    }

    /// R in the inventory applies the selected kit to the active weapon. B
    /// marks an optional second product. Validate both before any discharge.
    pub fn maintain_active_weapon(&mut self, kit: u64, extra: Option<u64>) -> Result<bool, String> {
        self.sync_item_views().map_err(|e| e.to_string())?;
        let Some(plan) = self.plan_weapon_repair(kit, extra) else {
            return Ok(false);
        };
        let manager = self.alife.as_mut().unwrap();
        self.inventory.item_mut(plan.weapon).unwrap().condition = plan.condition;
        for (uid, id, uses) in plan.costs {
            if uses == 1 {
                manager.remove_entity(id);
                self.inventory.remove_item_entry(uid);
            } else {
                self.inventory.item_mut(uid).unwrap().remaining_uses = Some(uses - 1);
            }
        }
        self.inventory.repair_support = None;
        self.sync_item_views().map_err(|e| e.to_string())?;
        self.inventory.reconcile_items(self.alife.as_ref().unwrap());
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        Ok(true)
    }
}
