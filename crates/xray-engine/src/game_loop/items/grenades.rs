use super::*;
use crate::{actor::ThrownItem, ui_inventory::EquipmentSlot};

impl EngineRuntime {
    pub(in crate::game_loop) fn release_grenade(&mut self) {
        let Some((uid, force)) = self.hud_weapon.grenade_release.take() else {
            return;
        };
        let Some(gun) = self.inventory.item(uid) else {
            return;
        };
        let Some(id) = gun.source_id.and_then(|v| u16::try_from(v).ok()) else {
            return;
        };
        let Some(manager) = self.alife.as_mut() else {
            return;
        };
        let Some(actor) = manager.host_actor() else {
            return;
        };
        let Some(op) = self
            .hud_weapon
            .active_weapon()
            .operation
            .as_ref()
            .filter(|o| o.uid == uid)
        else {
            return;
        };
        let Some(throw) = op.throw.as_ref() else {
            return;
        };
        let bolt = manager
            .server_item(id)
            .is_some_and(|s| s.class() == "II_BOLT");
        let slot = if bolt {
            EquipmentSlot::NativeSlot(6)
        } else {
            EquipmentSlot::NativeSlot(4)
        };
        if gun.equipped_slot != Some(slot)
            || !manager.server_item(id).is_some_and(|s| {
                s.online
                    && s.attached
                    && s.parent_id == actor.id
                    && s.section == gun.section
                    && crate::alife_manager::throwable(s.class())
            })
        {
            return;
        }
        let position = self.camera.position;
        let forward = self.camera.forward();
        let velocity = std::array::from_fn(|i| forward[i] * force + self.physics.velocity[i]);
        let (gvid, lvid) = (actor.game_vertex_id, actor.level_vertex_id);
        let mut thrown_id = id;
        if bolt {
            let limited = if self.scripts.has_factory_class("S_ACTOR") {
                match self.scripts.bolt_is_limited(actor.id, self.weapon_economy) {
                    Ok(value) => value,
                    Err(err) => {
                        eprintln!("[bolt] CBolt__State: {err:?}");
                        return;
                    }
                }
            } else {
                false
            };
            if !limited {
                let Some(settings) = self.inventory.item_settings.as_ref() else {
                    return;
                };
                let Ok(mut missile) = crate::actor::ServerItem::from_loadout(
                    settings,
                    &gun.section,
                    self.scripts.script_clsid_index("II_BOLT").unwrap_or(-1),
                    actor,
                    0,
                    0,
                ) else {
                    return;
                };
                missile.transient_bolt = true;
                let Ok(new_id) = manager.register_server_item(missile) else {
                    return;
                };
                thrown_id = new_id;
            }
        }
        if !manager.drop_item(thrown_id, position, gvid, lvid) {
            if thrown_id != id {
                manager.remove_entity(thrown_id);
            }
            return;
        }
        manager.set_thrown(
            thrown_id,
            position,
            ThrownItem {
                velocity,
                remaining: throw.fuse,
            },
        );
        if thrown_id != id {
            return;
        }
        let section = gun.section.clone();
        self.inventory.remove_item_entry(uid);
        self.inventory.sync_hud_weapon(&mut self.hud_weapon);
        // CGrenade::PutNextToSlot prefers the same type.
        let next = self
            .inventory
            .items
            .iter()
            .filter(|it| {
                it.source_id
                    .and_then(|v| manager.server_item(u16::try_from(v).ok()?))
                    .is_some_and(|s| {
                        s.attached
                            && (if bolt {
                                s.class() == "II_BOLT"
                            } else {
                                crate::alife_manager::hand_grenade(s.class())
                            })
                    })
            })
            .min_by_key(|it| it.section != section)
            .map(|it| it.uid);
        if let Some(uid) = next {
            self.inventory
                .equip_item(uid, slot, Some(&mut self.hud_weapon), None);
        }
    }

    pub(in crate::game_loop) fn advance_grenades(&mut self, dt: f32) {
        let Some(manager) = self.alife.as_mut() else {
            return;
        };
        let active = manager
            .server_items()
            .values()
            .filter(|s| s.online && !s.attached)
            .filter_map(|s| Some((s.id, s.position, s.thrown?)))
            .collect::<Vec<_>>();
        if active.is_empty() {
            return;
        }
        let world = self.world.as_ref();
        let bvh = world.and_then(|w| w.cform.as_ref()).map(|m| m.build_bvh());
        let materials = world.and_then(|w| w.gamemtl.as_ref());
        for (id, mut pos, mut thrown) in active {
            let mut time = dt.min(thrown.remaining);
            thrown.remaining = (thrown.remaining - dt).max(0.);
            // Point contacts against the same static mesh as the actor. A full
            // rotating physics shell is still required for dynamic contacts.
            let bolt = manager
                .server_item(id)
                .is_some_and(|s| s.class() == "II_BOLT");
            while time > 1e-6 {
                let step = time.min(1. / 60.);
                time -= step;
                let velocity = &mut thrown.velocity;
                if bolt {
                    for component in velocity.iter_mut() {
                        *component *= 1. - 0.0001 * step;
                    }
                }
                velocity[1] -= 9.81 * step;
                let speed = velocity[0].hypot(velocity[1]).hypot(velocity[2]);
                if speed <= f32::EPSILON {
                    continue;
                }
                let dir = velocity.map(|c| c / speed);
                if let Some(hit) = bvh
                    .as_ref()
                    .and_then(|b| b.raycast_nearest(pos, dir, speed * step, false))
                {
                    let normal = crate::hud_weapon::compute_oriented_tri_normal(hit.verts, dir);
                    let material = materials.and_then(|l| l.material_by_idx(hit.material as usize));
                    let vn = velocity.iter().zip(normal).map(|(a, b)| a * b).sum::<f32>();
                    let bounce = material
                        .filter(|m| -vn >= m.ph_bounce_start_velocity)
                        .map_or(0., |m| m.ph_bouncing.clamp(0., 1.));
                    let friction = material.map_or(0., |m| m.ph_friction.max(0.));
                    let tangent = std::array::from_fn::<_, 3, _>(|i| velocity[i] - vn * normal[i]);
                    let slip = tangent[0].hypot(tangent[1]).hypot(tangent[2]);
                    let retain = (1. + vn * friction / slip.max(f32::EPSILON)).max(0.);
                    pos = std::array::from_fn(|i| hit.point[i] + normal[i] * 0.01);
                    *velocity =
                        std::array::from_fn(|i| retain * tangent[i] - bounce * vn * normal[i]);
                } else {
                    pos = std::array::from_fn(|i| pos[i] + velocity[i] * step);
                }
            }
            if thrown.remaining > 0. {
                manager.set_thrown(id, pos, thrown);
            } else if bolt {
                manager.remove_entity(id);
            } else if let Some(item) = manager.server_item(id) {
                let spec = self.inventory.server_weapon_spec(item);
                if manager.remove_entity(id).is_some() {
                    self.hud_weapon
                        .explode_thrown(spec, pos, manager, world, &mut self.audio);
                }
            }
        }
    }
}
