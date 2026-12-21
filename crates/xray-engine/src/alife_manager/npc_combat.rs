use super::*;
use crate::{
    hud_weapon::raycast_alife_entities, physics::StalkerController, ui_inventory::InventoryManager,
};
use xray_core::ltx_loader::OwnedLtxDocument;
use xray_formats::{
    ai_graph::{AiSearchParams, AiSearchWorkspace, LevelGraph},
    cform::{CformBvh, RaycastOptions},
    gamemtl::GameMaterialLibrary,
};
use xray_script::relations::CharacterStanding;

const THINK_PERIOD: f32 = 0.2;
const MEMORY_SECONDS: f32 = 10.0;

const COMBAT_MUTANT_SPECIES: &[&str] = &["boar", "dog", "tushkano", "cat", "flesh", "pseudodog"];

fn combat_mutant_species(species: Option<&str>) -> bool {
    species.is_some_and(|s| COMBAT_MUTANT_SPECIES.contains(&s))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NpcCombatAction {
    #[default]
    Idle,
    Search,
    Detour,
    Advance,
    Cover,
    Retreat,
    Fire,
    Melee,
    Reload,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum StalkerWeaponMotion {
    Aim,
    Shot(f32),
    Reload(f32),
}

#[derive(Clone, Copy, Debug)]
pub struct NpcContact {
    pub id: u16,
    pub position: [f32; 3],
    pub observed_at: f32,
    /// Includes the LTX grace period. Only a fresh sighting updates position.
    pub visible: bool,
}

#[derive(Clone, Debug, Default)]
struct Track {
    evidence: f32,
    observation: Option<NpcContact>,
}

#[derive(Clone, Debug, Default)]
struct Brain {
    tracks: BTreeMap<u16, Track>,
    target: Option<NpcContact>,
    action: NpcCombatAction,
    last_think: Option<f32>,
    path: Vec<u32>,
    waypoint: usize,
    goal: Option<u32>,
    cover_search: Option<CoverSearch>,
    detour_observation: Option<(u16, f32)>,
    reload: Option<(u16, std::ops::Range<f32>)>,
    enemy_weapon: Option<(u16, u32)>,
    controller: Option<StalkerController>,
    monster: Option<monster::MonsterState>,
    boar: Option<boar::BoarState>,
    bloodsucker_visibility: Option<bloodsucker::VisibilityState>,
}

#[derive(Clone, Copy, Debug)]
struct CoverSearch {
    contact: NpcContact,
    action: NpcCombatAction,
    refresh_at: f32,
    occupancy_penalty: f32,
    goal: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct CombatState {
    memory: memory::Memory,
    brains: BTreeMap<u16, Brain>,
    relation_revision: u64,
    weapon_effectiveness: Option<Option<std::sync::Arc<weapon_effectiveness::WeaponEffectiveness>>>,
    dog_alerts: BTreeMap<u16, f32>,
    stalker_decisions: BTreeMap<u16, (f32, bool)>,
    victory: Option<Option<std::sync::Arc<weapon_effectiveness::Victory>>>,
    animation_seed: Option<u32>,
    monster_profiles: BTreeMap<(String, String), Option<monster::MonsterProfile>>,
    boar_profiles: BTreeMap<(String, String), Option<boar::BoarProfile>>,
    sounds: BTreeMap<(u16, SoundKind), AudibleEvent>,
    hits: BTreeMap<u16, NpcContact>,
}

#[derive(Clone, Copy, Debug)]
struct AudibleEvent {
    position: [f32; 3],
    time: f32,
    distance: f32,
    gain: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SoundKind {
    Gunshot,
    Footstep,
}

impl CombatState {
    pub(super) fn drives(&self, id: u16) -> bool {
        self.brains
            .get(&id)
            .is_some_and(|brain| brain.controller.is_some())
    }
    /// Drop live controllers without erasing deferred MEM1 rows (offline archive).
    pub(super) fn strip_runtime(&mut self, id: u16) {
        self.sounds.retain(|(source, _), _| *source != id);
        self.hits
            .retain(|victim, contact| *victim != id && contact.id != id);
        self.dog_alerts.remove(&id);
        self.stalker_decisions.remove(&id);
        self.brains.remove(&id);
        for brain in self.brains.values_mut() {
            brain.tracks.remove(&id);
            if brain.target.is_some_and(|target| target.id == id) {
                brain.clear_order();
            }
        }
    }

    pub(super) fn remove(&mut self, id: u16) {
        self.memory.remove(id);
        self.strip_runtime(id);
    }
}

impl Brain {
    fn contacts(&self, now: f32, lifetime: f32) -> impl Iterator<Item = NpcContact> + '_ {
        self.tracks
            .values()
            .filter_map(|track| track.observation)
            .filter(move |c| now - c.observed_at <= lifetime)
    }

    fn direct_sighting(&self) -> Option<NpcContact> {
        self.target
            .filter(|c| c.visible && Some(c.observed_at) == self.last_think)
    }

    fn due(&self, now: f32) -> bool {
        self.last_think
            .is_none_or(|last| now - last >= THINK_PERIOD)
    }

    fn receive(&mut self, report: NpcContact) {
        let track = self.tracks.entry(report.id).or_default();
        if track
            .observation
            .is_none_or(|old| !old.visible && old.observed_at < report.observed_at)
        {
            track.observation = Some(report);
        }
    }

    fn sync_live_target(&mut self, manager: &AlifeManager) {
        let Some(target) = &mut self.target else {
            return;
        };
        if !target.visible {
            return;
        }
        if !matches!(
            self.action,
            NpcCombatAction::Advance | NpcCombatAction::Melee
        ) {
            return;
        }
        let Some(entity) = manager.entities.get(&target.id) else {
            return;
        };
        let position = manager
            .host_actor_id
            .is_some_and(|actor| actor == target.id)
            .then_some(manager.actor_stats.position)
            .unwrap_or(entity.position);
        target.position = position;
        if let Some(track) = self.tracks.get_mut(&target.id)
            && let Some(observation) = &mut track.observation
        {
            observation.position = position;
        }
    }

    fn clear_order(&mut self) {
        self.target = None;
        self.enemy_weapon = None;
        self.action = NpcCombatAction::Idle;
        self.path.clear();
        self.goal = None;
        self.cover_search = None;
        self.detour_observation = None;
        self.reload = None;
        if let Some(monster) = &mut self.monster {
            monster.stop_attack();
        }
        if let Some(boar) = &mut self.boar {
            boar.stop_attack();
        }
    }
}

struct Candidate<'a> {
    id: u16,
    role: EntityRole,
    squad: Option<u16>,
    leader: bool,
    engaged: bool,
    standing: Option<CharacterStanding>,
    goodwill: Option<xray_formats::savegames::RelationData>,
    species: &'a str,
    center: f32,
    position: [f32; 3],
    speed: f32,
    yaw: f32,
}

impl<'a> Candidate<'a> {
    fn new(
        entity: &LiveAlifeEntity,
        actor_stats: &ScopActorStats,
        settings: &'a OwnedLtxDocument,
        goodwill: Option<&xray_formats::savegames::RelationData>,
    ) -> Self {
        let actor = entity.role == EntityRole::LocalHostActor;
        let standing = if actor {
            Some(CharacterStanding {
                community: actor_stats.community_index,
                rank: actor_stats.rank,
                reputation: actor_stats.reputation,
            })
        } else {
            match entity.source_scop.as_ref().map(|e| &e.payload) {
                Some(ScopAlifePayload::Stalker(s)) => Some(&s.human.trader),
                Some(ScopAlifePayload::Trader(s)) => Some(&s.trader),
                _ => None,
            }
            .map(|trader| CharacterStanding {
                community: trader.community_index,
                rank: trader.rank,
                reputation: trader.reputation,
            })
        }
        .filter(|standing| standing.community >= 0);
        let species = settings
            .read_str(&entity.section, "species")
            .unwrap_or(if actor {
                "actor"
            } else if entity.role == EntityRole::Mutant {
                ""
            } else {
                "human"
            });
        Self {
            id: entity.id,
            role: entity.role.clone(),
            squad: None,
            leader: true,
            engaged: false,
            standing,
            goodwill: goodwill.cloned(),
            species,
            center: body_center(settings, entity),
            position: entity.position,
            speed: length(entity.velocity),
            yaw: entity.angle[1],
        }
    }

    fn hostile_to(
        &self,
        other: &Self,
        relations: &xray_script::relations::RelationRegistry,
    ) -> bool {
        if let (Some(from), Some(to)) = (self.standing, other.standing) {
            let personal = self
                .goodwill
                .as_ref()
                .and_then(|saved| {
                    saved
                        .personal
                        .iter()
                        .find(|(target, _)| *target == other.id)
                })
                .map_or(0, |(_, value)| *value);
            let faction = other
                .goodwill
                .as_ref()
                .and_then(|saved| {
                    saved
                        .communities
                        .iter()
                        .find(|(community, _)| *community == from.community)
                })
                .map_or(0, |(_, value)| *value);
            return relations.characters_hostile(from, to, personal, faction);
        }
        (self.role == EntityRole::Mutant || other.role == EntityRole::Mutant)
            && relations.species_hostile(self.species, other.species)
    }

    fn eye(&self) -> [f32; 3] {
        torso(
            self.position,
            if self.role == EntityRole::Mutant {
                self.center
            } else {
                1.65
            },
        )
    }
}

#[derive(Clone, Copy)]
struct Vision {
    half_fov: f32,
    range: f32,
    min: f32,
    max: f32,
    threshold: f32,
    always: f32,
    quant: f32,
    decay: f32,
    velocity_factor: f32,
    transparency_threshold: f32,
    still_visible_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sight {
    Lost,
    BeyondReach,
    InRange(f32),
}

impl Vision {
    fn read(doc: &OwnedLtxDocument, section: &str, danger: bool) -> Option<Self> {
        let mode = if danger {
            "vision_danger_section"
        } else {
            "vision_free_section"
        };
        let block = doc.read_str(section, mode)?;
        Some(Self {
            half_fov: doc.read_f32(section, "eye_fov", 0.).to_radians() * 0.5,
            range: doc.read_f32(section, "eye_range", 0.),
            min: doc.read_f32(block, "min_view_distance", 0.),
            max: doc.read_f32(block, "max_view_distance", 0.),
            threshold: doc
                .read_f32(block, "visibility_threshold", 1.)
                .max(f32::EPSILON),
            always: doc.read_f32(block, "always_visible_distance", 0.),
            quant: doc.read_f32(block, "time_quant", 0.001).max(f32::EPSILON),
            decay: doc.read_f32(block, "decrease_value", 0.).max(0.),
            velocity_factor: doc.read_f32(block, "velocity_factor", 0.),
            still_visible_ms: doc
                .read_str(block, "still_visible_time")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            transparency_threshold: doc.read_f32(block, "transparency_threshold", 0.6),
        })
    }

    fn exposure(self, forward: (f32, f32), delta: [f32; 3], speed: f32, dt: f32) -> Sight {
        let [x, y, z] = delta;
        let squared = x * x + y * y + z * z;
        if !squared.is_finite() || self.half_fov <= 0. || self.range <= 0. {
            return Sight::Lost;
        }
        let distance = squared.sqrt();
        let angle = if distance == 0. {
            0.
        } else {
            ((forward.0 * x + forward.1 * z) / distance)
                .clamp(-0.99999, 0.99999)
                .acos()
        };
        if angle > self.half_fov {
            return Sight::Lost;
        }
        let min = self.range * self.min;
        let max = self.range * self.max;
        let reach = (1. - angle / self.half_fov) * (max - min) + min;
        if distance > reach {
            return Sight::BeyondReach;
        }
        // CVisualMemoryManager::get_visible_value compares the effective
        // range (not the target distance) before invoking the Lua formula.
        if reach <= self.always + 0.001 {
            return Sight::InRange(self.threshold);
        }
        // visual_memory_manager.script uses reach as the denominator.
        Sight::InRange(
            dt / self.quant * (1. + self.velocity_factor * speed) * (reach - distance) / reach,
        )
    }
}

fn delta(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| b[i] - a[i])
}

fn length(v: [f32; 3]) -> f32 {
    v[0].hypot(v[1]).hypot(v[2])
}

fn body_center(settings: &OwnedLtxDocument, entity: &LiveAlifeEntity) -> f32 {
    if entity.role == EntityRole::Mutant {
        // Use the configured collision box until an animated eye bone is available.
        if let Some(y) = settings
            .read_str(&entity.section, "ph_box1_size")
            .and_then(|line| line.split(',').nth(1)?.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.)
        {
            return y;
        }
    }
    1.
}

fn torso(mut p: [f32; 3], height: f32) -> [f32; 3] {
    p[1] += height;
    p
}

fn clear_ray(bvh: &CformBvh<'_>, from: [f32; 3], to: [f32; 3]) -> bool {
    let ray = delta(from, to);
    let distance = length(ray);
    distance.is_finite()
        && (distance <= 0.04
            || bvh
                .raycast_nearest(from, ray.map(|v| v / distance), distance - 0.04, false)
                .is_none())
}

fn visible_ray(frame: &CombatFrame<'_, '_>, from: [f32; 3], to: [f32; 3], threshold: f32) -> bool {
    if threshold > 1. {
        return false;
    }
    let ray = delta(from, to);
    let distance = length(ray);
    if !distance.is_finite() {
        return false;
    }
    if distance <= 0.04 {
        return true;
    }
    let dir = ray.map(|v| v / distance);
    let Some(hit) = frame.bvh.raycast_nearest(from, dir, distance - 0.04, false) else {
        return true;
    };
    let Some(materials) = frame.materials else {
        return false;
    };
    let transparency = |index: u16| {
        materials
            .material_by_idx(usize::from(index))
            .map_or(0., |material| {
                material.vis_transparency_factor.clamp(0., 1.)
            })
    };
    let mut power = transparency(hit.material);
    if power <= 0. || power < threshold {
        return false;
    }
    for hit in frame
        .bvh
        .raycast(from, dir, distance - 0.04, RaycastOptions::default())
        .into_iter()
        .filter(|other| other.tri_index != hit.tri_index)
    {
        power *= transparency(hit.material);
        if power <= 0. || power < threshold {
            return false;
        }
    }
    true
}

impl Track {
    fn observe(&mut self, id: u16, pos: [f32; 3], now: f32, vision: Vision, sight: Sight) {
        match sight {
            Sight::InRange(exposure) => {
                self.evidence = (self.evidence + exposure).min(vision.threshold);
                if self.evidence >= vision.threshold {
                    self.observation = Some(NpcContact {
                        id,
                        position: pos,
                        observed_at: now,
                        visible: true,
                    });
                    return;
                }
            }
            // Native update clears unprocessed evidence, but decays objects
            // still supplied by feel_vision_get beyond the angular range.
            Sight::BeyondReach => self.evidence = (self.evidence - vision.decay).max(0.),
            Sight::Lost => self.evidence = 0.,
        }
        if let Some(old) = &mut self.observation {
            let elapsed_ms = ((now - old.observed_at) * 1000.).round() as u32;
            old.visible &= elapsed_ms <= vision.still_visible_ms;
        }
    }
}

fn select_target(brain: &Brain, from: [f32; 3], now: f32) -> Option<NpcContact> {
    brain.contacts(now, MEMORY_SECONDS).min_by(|a, b| {
        let score = |c: &NpcContact| {
            let d = length(delta(from, c.position));
            d * d / 100. - if c.visible { 1000. } else { 0. }
        };
        score(a).total_cmp(&score(b))
    })
}

fn select_stalker_target(
    brain: &Brain,
    assigned_enemy: Option<u16>,
    from: [f32; 3],
    now: f32,
) -> Option<NpcContact> {
    if let Some(enemy_id) = assigned_enemy {
        if let Some(contact) = brain
            .contacts(now, MEMORY_SECONDS)
            .find(|c| c.id == enemy_id)
        {
            return Some(contact);
        }
    }
    select_target(brain, from, now)
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum CombatOrder {
    Reload(u16),
    Fire(u16, [f32; 3], [f32; 3]),
    MeleeHit {
        source: u16,
        victim: u16,
        power: f32,
    },
}

pub(crate) struct CombatFrame<'a, 'world> {
    pub now: f32,
    pub vfs: Option<&'a VirtualFileSystem>,
    pub dt: f32,
    pub relations: &'a xray_script::relations::RelationRegistry,
    pub settings: &'a OwnedLtxDocument,
    pub inventory: &'a InventoryManager,
    pub graph: Option<&'a LevelGraph>,
    pub cross: Option<&'a xray_formats::ai_graph::LevelCrossTable>,
    pub bvh: &'a CformBvh<'world>,
    pub materials: Option<&'a GameMaterialLibrary>,
}

impl AlifeManager {
    pub(super) fn live_contact_position(&self, contact: &NpcContact) -> [f32; 3] {
        if self.host_actor_id == Some(contact.id) {
            return self.actor_stats.position;
        }
        self.entities
            .get(&contact.id)
            .map(|entity| entity.position)
            .unwrap_or(contact.position)
    }

    pub fn npc_combat_state(&self, npc: u16) -> Option<(NpcCombatAction, Option<NpcContact>)> {
        let brain = self.combat.brains.get(&npc)?;
        Some((brain.action, brain.target))
    }

    pub(crate) fn stalker_weapon_motion(&self, id: u16, now: f32) -> Option<StalkerWeaponMotion> {
        let gun = self.npc_weapon(id)?;
        let brain = self.combat.brains.get(&id)?;
        if brain.action == NpcCombatAction::Idle && brain.target.is_none() {
            return None;
        }
        if brain.action == NpcCombatAction::Reload
            && let Some((weapon, interval)) = &brain.reload
            && *weapon == gun
        {
            return Some(StalkerWeaponMotion::Reload(
                ((now - interval.start) / (interval.end - interval.start)).clamp(0., 1.),
            ));
        }
        if let Some(shot) = self.npc_weapons.get(&id)?.last_shot.filter(|t| *t <= now) {
            return Some(StalkerWeaponMotion::Shot(now - shot));
        }
        Some(StalkerWeaponMotion::Aim)
    }

    pub(crate) fn npc_posed_surfaces(
        &self,
        id: u16,
        now: f32,
    ) -> Option<Vec<xray_formats::skinning::SkinnedMeshPart>> {
        let brain = self.combat.brains.get(&id)?;
        if let Some(boar) = brain.boar.as_ref() {
            return boar.posed_surfaces(now);
        }
        brain.monster.as_ref()?.posed_surfaces(now)
    }

    pub(crate) fn apply_npc_melee_hit(&mut self, source: u16, victim: u16, power: f32, now: f32) {
        let Some(attacker) = self
            .entities
            .get(&source)
            .filter(|e| e.online && e.health > 0.)
        else {
            return;
        };
        self.apply_combat_damage(victim, power, Some((source, attacker.position)), now);
    }

    pub(crate) fn apply_combat_damage(
        &mut self,
        victim: u16,
        damage: f32,
        source: Option<(u16, [f32; 3])>,
        now: f32,
    ) {
        if !damage.is_finite() || damage <= 0. {
            return;
        }
        let Some(target) = self
            .entities
            .get_mut(&victim)
            .filter(|e| e.online && e.health > 0.)
        else {
            return;
        };
        target.health = (target.health - damage).clamp(0., 1.);
        target.dirty_net_sync = true;
        if target.health == 0. {
            self.notify_combat_death(victim);
        } else if let Some((attacker, position)) = source {
            self.remember_npc_hit(victim, attacker, position, now);
        }
    }

    pub(crate) fn remember_gunshot(&mut self, id: u16, pos: [f32; 3], now: f32, distance: f32) {
        if distance.is_finite() && distance > 0. {
            self.combat.sounds.insert(
                (id, SoundKind::Gunshot),
                AudibleEvent {
                    position: pos,
                    time: now,
                    distance,
                    gain: 1.,
                },
            );
        }
    }

    pub(crate) fn remember_footstep(&mut self, pos: [f32; 3], now: f32, distance: f32, gain: f32) {
        if let Some(id) = self.host_actor_id
            && distance.is_finite()
            && distance > 0.
            && gain.is_finite()
            && gain > 0.
        {
            self.combat.sounds.insert(
                (id, SoundKind::Footstep),
                AudibleEvent {
                    position: pos,
                    time: now,
                    distance,
                    gain,
                },
            );
        }
    }

    pub(crate) fn remember_npc_hit(
        &mut self,
        victim: u16,
        attacker: u16,
        position: [f32; 3],
        now: f32,
    ) {
        if victim != attacker
            && self.entities.get(&victim).is_some_and(|e| {
                matches!(e.role, EntityRole::Stalker | EntityRole::Mutant) && e.health > 0.
            })
        {
            self.combat.hits.insert(
                victim,
                NpcContact {
                    id: attacker,
                    position,
                    observed_at: now,
                    visible: false,
                },
            );
        }
    }

    pub(crate) fn reset_npc_combat(&mut self) {
        for id in self.combat.brains.keys() {
            if let Some(entity) = self.entities.get_mut(id) {
                entity.velocity = [0.; 3];
            }
        }
        self.combat = CombatState::default();
    }

    pub(crate) fn step_npc_combat(
        &mut self,
        frame: &CombatFrame<'_, '_>,
        workspace: &mut AiSearchWorkspace,
        orders: &mut Vec<CombatOrder>,
    ) {
        let mut state = std::mem::take(&mut self.combat);
        let relations_changed = state.relation_revision != frame.relations.revision();
        state.relation_revision = frame.relations.revision();
        let is_present = |e: &LiveAlifeEntity| {
            e.online
                && e.health > 0.
                && (e.role == EntityRole::LocalHostActor || self.entity_on_active_level(e))
        };

        state
            .sounds
            .retain(|_, sound| frame.now - sound.time <= THINK_PERIOD * 2.);
        state
            .stalker_decisions
            .retain(|_, (time, _)| !relations_changed && frame.now - *time < 2.);
        state.dog_alerts.retain(|_, end| frame.now < *end);
        state.hits.retain(|id, hit| {
            let mutant = self
                .entity(*id)
                .is_some_and(|e| e.role == EntityRole::Mutant);
            frame.now - hit.observed_at <= memory::lifetime(mutant, true)
                && self.entity(hit.id).is_some_and(|e| e.health > 0.)
        });
        if let Some(vfs) = frame.vfs {
            state.weapon_effectiveness.get_or_insert_with(|| {
                let loaded = weapon_effectiveness::WeaponEffectiveness::load(vfs);
                if loaded.is_none() {
                    eprintln!(
                        "[npc_combat] weapon_effectiveness tables missing from VFS (configs/misc/weapons_*.ltx)"
                    );
                }
                loaded.map(std::sync::Arc::new)
            });
        }
        let mut monsters = BTreeMap::new();
        let mut boars = BTreeMap::new();
        let mut bloodsuckers = BTreeSet::new();
        let mut unprofiled_mutants = BTreeSet::new();
        for entity in self
            .entities
            .values()
            .filter(|e| e.role == EntityRole::Mutant && is_present(e))
        {
            let species = frame.settings.read_str(&entity.section, "species");
            if bloodsucker::entity_is_bloodsucker(&entity.section, species) {
                bloodsuckers.insert(entity.id);
                continue;
            }
        }
        if let Some(vfs) = frame.vfs {
            for entity in self
                .entities
                .values()
                .filter(|e| e.role == EntityRole::Mutant && is_present(e))
            {
                let species = frame.settings.read_str(&entity.section, "species");
                if bloodsuckers.contains(&entity.id) || !combat_mutant_species(species) {
                    continue;
                }
                let visual = entity
                    .visual_name
                    .as_deref()
                    .or_else(|| frame.settings.read_str(&entity.section, "visual"));
                let Some(visual) = visual else {
                    unprofiled_mutants.insert(entity.id);
                    continue;
                };
                let key = (entity.section.clone(), visual.to_owned());
                match species {
                    Some("boar") => {
                        let profile = state.boar_profiles.entry(key.clone()).or_insert_with(|| {
                            boar::BoarProfile::load(vfs, frame.settings, &entity.section, visual)
                        });
                        if profile.is_some() {
                            boars.insert(entity.id, key);
                        } else {
                            unprofiled_mutants.insert(entity.id);
                        }
                    }
                    Some("dog" | "tushkano" | "cat" | "flesh" | "pseudodog") => {
                        let profile =
                            state
                                .monster_profiles
                                .entry(key.clone())
                                .or_insert_with(|| {
                                    monster::MonsterProfile::load(
                                        vfs,
                                        frame.settings,
                                        &entity.section,
                                        visual,
                                    )
                                });
                        if profile.is_some() {
                            monsters.insert(entity.id, key);
                        } else {
                            unprofiled_mutants.insert(entity.id);
                        }
                    }
                    _ => {}
                }
            }
        }
        let ids = self
            .entities
            .values()
            .filter(|e| {
                (e.role == EntityRole::Stalker
                    || monsters.contains_key(&e.id)
                    || boars.contains_key(&e.id)
                    || unprofiled_mutants.contains(&e.id)
                    || bloodsuckers.contains(&e.id))
                    && is_present(e)
            })
            .map(|e| e.id)
            .collect::<BTreeSet<_>>();
        state.brains.retain(|id, _| {
            if ids.contains(id) {
                true
            } else {
                if let Some(entity) = self.entities.get_mut(id) {
                    entity.velocity = [0.; 3];
                }
                false
            }
        });
        if ids.is_empty() {
            state.attach_memory(frame, self);
            self.combat = state;
            return;
        }
        if let Some(vfs) = frame.vfs {
            state.victory.get_or_insert_with(|| {
                let loaded = weapon_effectiveness::Victory::load(vfs);
                if loaded.is_none() {
                    eprintln!("[npc_combat] victory EFD tables missing from VFS");
                }
                loaded.map(std::sync::Arc::new)
            });
        }
        // Offset new controllers by network ID to distribute initial perception work.
        for &id in &ids {
            state.brains.entry(id).or_insert_with(|| Brain {
                last_think: Some(
                    frame.now - THINK_PERIOD + f32::from(id % 8) * (THINK_PERIOD / 8.),
                ),
                ..Brain::default()
            });
        }
        state.attach_memory(frame, self);
        let effectiveness = state
            .weapon_effectiveness
            .as_ref()
            .and_then(|model| model.as_deref());
        let victory = state.victory.as_ref().and_then(|v| v.as_deref());
        let thinking = relations_changed || ids.iter().any(|id| state.brains[id].due(frame.now));
        let present = |e: &LiveAlifeEntity| {
            e.online
                && e.health > 0.
                && (e.role == EntityRole::LocalHostActor || self.entity_on_active_level(e))
        };
        let (candidates, reports) = if thinking {
            let goodwill: BTreeMap<_, _> = self
                .graph_and_quests
                .registries
                .character_relations
                .iter()
                .map(|(id, data)| (*id, data))
                .collect();
            let mut candidates = self
                .entities
                .values()
                .filter(|e| {
                    present(e)
                        && matches!(
                            e.role,
                            EntityRole::Stalker
                                | EntityRole::Mutant
                                | EntityRole::LocalHostActor
                                | EntityRole::Trader
                        )
                })
                .map(|e| {
                    let mut candidate = Candidate::new(
                        e,
                        &self.actor_stats,
                        frame.settings,
                        goodwill.get(&e.id).copied(),
                    );
                    candidate.engaged = state.brains.get(&e.id).is_some_and(|b| b.target.is_some());
                    (e.id, candidate)
                })
                .collect::<BTreeMap<_, _>>();
            let reports = self.squad_contacts(&state, &ids, &mut candidates);
            let mut hostile_tracks = BTreeMap::new();
            for &member in ids.iter().filter(|id| {
                self.entities
                    .get(id)
                    .is_some_and(|e| e.role == EntityRole::Stalker)
            }) {
                let Some(brain) = state.brains.get(&member) else {
                    continue;
                };
                let Some(own) = candidates.get(&member) else {
                    continue;
                };
                let tracked: Vec<u16> = brain
                    .contacts(frame.now, MEMORY_SECONDS)
                    .filter(|contact| {
                        candidates
                            .get(&contact.id)
                            .is_some_and(|enemy| own.hostile_to(enemy, frame.relations))
                    })
                    .map(|contact| contact.id)
                    .collect();
                if !tracked.is_empty() {
                    hostile_tracks.insert(member, tracked);
                }
            }
            self.refresh_stalker_enemy_assignments(&hostile_tracks);
            (candidates, reports)
        } else {
            (BTreeMap::new(), BTreeMap::new())
        };
        for id in ids {
            let profile = monsters
                .get(&id)
                .and_then(|key| state.monster_profiles[key].as_ref());
            let boar_profile = boars
                .get(&id)
                .and_then(|key| state.boar_profiles[key].as_ref());
            let is_bloodsucker = bloodsuckers.contains(&id);
            let unprofiled = unprofiled_mutants.contains(&id) || is_bloodsucker;
            let mutant = profile.is_some() || boar_profile.is_some() || unprofiled;
            let can_detour = state.brains.get(&id).is_some_and(|brain| {
                brain.due(frame.now)
                    && brain.action == NpcCombatAction::Search
                    && self.squad_can_detour(id, &state.brains)
            });
            let brain = state.brains.entry(id).or_default();
            if brain.target.is_some_and(|c| {
                !self.entities.get(&c.id).is_some_and(|e| {
                    e.online
                        && e.health > 0.
                        && (e.role == EntityRole::LocalHostActor || self.entity_on_active_level(e))
                })
            }) {
                brain.clear_order();
            }
            if relations_changed || brain.due(frame.now) {
                let dt = brain
                    .last_think
                    .replace(frame.now)
                    .map_or(THINK_PERIOD, |last| (frame.now - last).min(0.5));
                brain
                    .tracks
                    .retain(|other, _| candidates.contains_key(other));
                let own = &candidates[&id];
                let Some(vision) = Vision::read(
                    frame.settings,
                    &self.entities[&id].section,
                    brain.target.is_some(),
                ) else {
                    brain.clear_order();
                    continue;
                };
                let hit = state
                    .hits
                    .get(&id)
                    .filter(|hit| candidates.contains_key(&hit.id))
                    .filter(|hit| {
                        let feels = boar_profile
                            .map(|p| p.feels_hit(own.position, hit, frame.now))
                            .or_else(|| profile.map(|p| p.feels_hit(own.position, hit, frame.now)))
                            .unwrap_or(true);
                        feels && own.hostile_to(&candidates[&hit.id], frame.relations)
                    });
                self.update_npc_contacts(
                    brain,
                    own,
                    &candidates,
                    &state.sounds,
                    hit,
                    profile,
                    boar_profile,
                    frame,
                    vision,
                    dt,
                );
                if let Some(reports) = reports.get(&id) {
                    for report in reports
                        .iter()
                        .filter(|report| own.hostile_to(&candidates[&report.id], frame.relations))
                    {
                        brain.receive(*report);
                    }
                }
                if let Some(hit) = hit {
                    brain.receive(*hit);
                }
                let target_alive = |target: &NpcContact| {
                    self.entities.get(&target.id).is_some_and(|e| {
                        e.online
                            && e.health > 0.
                            && (e.role == EntityRole::LocalHostActor
                                || self.entity_on_active_level(e))
                    })
                };
                brain.target = if mutant {
                    let home = self.local_jobs.get(&id).and_then(|job| {
                        let center = frame
                            .graph?
                            .vertex_position(self.entity(job.smart)?.level_vertex_id)?;
                        Some((center, job.home?.radii))
                    });
                    let territory = home.map(|(center, radii)| (center, radii[2]));
                    monster::select_enemy(
                        brain,
                        own.position,
                        frame.now,
                        territory,
                        |other| {
                            frame
                                .relations
                                .species_relation_type(own.species, candidates.get(&other)?.species)
                        },
                        |other| candidates.contains_key(&other),
                    )
                    .filter(|target| {
                        target_alive(target)
                            && (own.species != "dog"
                                || panic::dog_defends(
                                    &mut state.dog_alerts,
                                    own.squad.unwrap_or(id),
                                    own.position,
                                    target.position,
                                    home,
                                    hit.is_some(),
                                    frame.now,
                                ))
                    })
                } else {
                    select_stalker_target(
                        brain,
                        self.squad_sim.stalker_assignments.get(&id).copied(),
                        own.position,
                        frame.now,
                    )
                    .filter(|target| target_alive(target))
                };
                let under_fire = hit.is_some_and(|hit| frame.now - hit.observed_at < 1.);
                if let Some(boar_profile) = boar_profile {
                    if let Some(target) = brain.target
                        && self.monster_panics(
                            own,
                            brain,
                            frame,
                            boar_profile.panic_threshold,
                            state.hits.contains_key(&id),
                            effectiveness.zip(victory),
                        )
                    {
                        self.panic_run(id, brain, target, frame, workspace);
                    }
                } else if let Some(profile) = profile {
                    // Perception continues while the jump owns movement.
                    if !brain
                        .monster
                        .as_ref()
                        .is_some_and(monster::MonsterState::jumping)
                    {
                        if let Some(target) = brain.target
                            && self.monster_panics(
                                own,
                                brain,
                                frame,
                                profile.panic_threshold,
                                state.hits.contains_key(&id),
                                effectiveness.zip(victory),
                            )
                        {
                            self.panic_run(id, brain, target, frame, workspace);
                        } else {
                            self.plan_monster_action(
                                id, brain, profile, frame, workspace, own.leader,
                            );
                        }
                    }
                } else if unprofiled {
                    if is_bloodsucker {
                        brain.bloodsucker_visibility = Some(
                            if let Some(target) = brain.target {
                                let dist = bloodsucker::horizontal_distance(
                                    self.entities[&id].position,
                                    target.position,
                                );
                                bloodsucker::visibility_from_enemy_distance(
                                    frame.settings,
                                    &self.entities[&id].section,
                                    dist,
                                )
                            } else {
                                bloodsucker::VisibilityState::Full
                            },
                        );
                    }
                    self.plan_unprofiled_mutant(id, brain, frame, workspace);
                } else {
                    let panic = brain.target.is_some()
                        && self.stalker_panics(
                            own,
                            brain,
                            frame,
                            effectiveness.zip(victory),
                            &mut state.stalker_decisions,
                            &candidates,
                        );
                    self.plan_npc_action(
                        brain,
                        panic,
                        own,
                        under_fire,
                        can_detour,
                        effectiveness,
                        frame,
                        workspace,
                        orders,
                    );
                }
            }
            if let Some(profile) = profile
                && brain
                    .monster
                    .as_ref()
                    .is_some_and(monster::MonsterState::jumping)
            {
                if self.step_jump(id, brain, profile, frame, orders) {
                    continue;
                }
                // Yield to the planner before starting a new melee cycle.
                brain.last_think = None;
                brain.action = NpcCombatAction::Idle;
            }
            brain.sync_live_target(self);
            if brain.target.is_some_and(|target| {
                !self.entities.get(&target.id).is_some_and(|e| {
                    e.online
                        && e.health > 0.
                        && (e.role == EntityRole::LocalHostActor
                            || self.entity_on_active_level(e))
                })
            }) {
                brain.clear_order();
            }
            if let Some(boar_profile) = boar_profile
                && brain.action != NpcCombatAction::Retreat
            {
                self.plan_boar_action(id, brain, boar_profile, frame, workspace);
            }
            self.move_combatant(id, brain, profile, boar_profile, frame);
            if let Some(boar_profile) = boar_profile {
                self.step_boar_attack(id, brain, boar_profile, frame, orders);
                let pursuit = brain.controller.is_some() && brain.waypoint < brain.path.len();
                let active_path = pursuit || self.online_routes.walking(id);
                let health = self.entities[&id].health;
                brain
                    .boar
                    .get_or_insert_with(|| boar::BoarState::new(boar_profile, frame.now))
                    .update_gait(boar_profile, active_path, health, frame.now);
                continue;
            }
            if let Some(profile) = profile {
                let seed = state.animation_seed.get_or_insert(self.character_seed);
                self.step_monster_attack(id, brain, profile, frame, orders, seed);
                let pursuit = brain.controller.is_some() && brain.waypoint < brain.path.len();
                let active_path = pursuit || self.online_routes.walking(id);
                let health = self.entities[&id].health;
                let home_walk = self
                    .local_jobs
                    .get(&id)
                    .and_then(|job| job.home)
                    .filter(|_| !pursuit && brain.target.is_none())
                    .map(|home| home.walk(health).0);
                brain
                    .monster
                    .get_or_insert_with(|| monster::MonsterState::new(profile, frame.now))
                    .update_gait(profile, active_path, home_walk, health, frame.now);
                continue;
            }
            if brain.action == NpcCombatAction::Fire
                && self
                    .npc_weapons
                    .get(&id)
                    .is_some_and(|w| frame.now >= w.next_shot)
                && let Some(contact) = brain.target
            {
                let origin = torso(self.entities[&id].position, 1.65);
                let direction = if contact.visible {
                    self.npc_shot_direction(origin, contact, id, frame.bvh)
                } else {
                    self.npc_suppression_shot_direction(origin, contact, id, frame.bvh)
                };
                if let Some(direction) = direction {
                    orders.push(CombatOrder::Fire(id, origin, direction));
                }
            }
        }
        self.combat = state;
    }

    fn squad_member_ids(&self, id: u16) -> &[u16] {
        self.entities
            .values()
            .filter_map(Self::squad_state)
            .find(|group| group.member_ids.contains(&id))
            .map_or(&[], |group| group.member_ids.as_slice())
    }

    fn online_squad_positions(&self, id: u16) -> Vec<[f32; 3]> {
        self.squad_member_ids(id)
            .iter()
            .copied()
            .filter(|&other| other != id)
            .filter_map(|other| self.entities.get(&other))
            .filter(|member| {
                member.online && member.health > 0. && self.entity_on_active_level(member)
            })
            .map(|member| member.position)
            .collect()
    }

    fn squad_can_detour(&self, id: u16, brains: &BTreeMap<u16, Brain>) -> bool {
        let mut members = 0;
        let mut detouring = 0;
        for &member in self.squad_member_ids(id) {
            if let Some(brain) = brains.get(&member) {
                members += 1;
                if brain.action == NpcCombatAction::Detour
                    && brain.waypoint < brain.path.len()
                    && brain.target.is_some_and(|target| {
                        self.entities
                            .get(&target.id)
                            .is_some_and(|entity| entity.online && entity.health > 0.)
                    })
                {
                    detouring += 1;
                }
            }
        }
        // CAgentMemberManager::can_detour allows the first detour and caps
        // subsequent ones at half the members.
        detouring == 0 || detouring < members / 2
    }

    fn squad_contacts(
        &self,
        state: &CombatState,
        ids: &BTreeSet<u16>,
        candidates: &mut BTreeMap<u16, Candidate>,
    ) -> BTreeMap<u16, Vec<NpcContact>> {
        let mut reports = BTreeMap::<u16, Vec<NpcContact>>::new();
        // Take reports before updating any controller. Relayed observations
        // never become direct sight and are not broadcast again.
        for source in self
            .entities
            .values()
            .filter_map(|entity| entity.source_scop.as_ref())
        {
            let ScopAlifePayload::OnlineOfflineGroup(group) = &source.payload else {
                continue;
            };
            let members = group
                .member_ids
                .iter()
                .copied()
                .filter(|id| ids.contains(id));
            let leader = members.clone().next();
            for reporter in members.clone() {
                // Capture membership alongside reports so each panic check
                // can look up its pack without rescanning all ALife objects.
                if let Some(candidate) = candidates.get_mut(&reporter) {
                    candidate.squad = Some(source.spawn.id);
                    candidate.leader = leader == Some(reporter);
                }
                let Some(contact) = state
                    .brains
                    .get(&reporter)
                    .and_then(Brain::direct_sighting)
                    .filter(|c| candidates.contains_key(&c.id))
                else {
                    continue;
                };
                for receiver in members.clone().filter(|id| *id != reporter) {
                    reports.entry(receiver).or_default().push(NpcContact {
                        visible: false,
                        ..contact
                    });
                }
            }
        }
        reports
    }

    fn plan_unprofiled_mutant(
        &mut self,
        id: u16,
        brain: &mut Brain,
        frame: &CombatFrame<'_, '_>,
        workspace: &mut AiSearchWorkspace,
    ) {
        // Bloodsucker: generic pursuit; camouflage affects observer tracks only (no weapon_state).
        let Some(target) = brain.target else {
            brain.clear_order();
            return;
        };
        brain.action = if target.visible {
            NpcCombatAction::Advance
        } else {
            NpcCombatAction::Search
        };
        if let Some(graph) = frame.graph
            && let Some(here) = graph.find_vertex_by_position(self.entities[&id].position)
            && let Some(goal) = graph.find_vertex_by_position(target.position)
        {
            self.set_combat_path(id, brain, graph, here, goal, workspace);
        } else {
            brain.path.clear();
            brain.goal = None;
        }
    }

    fn update_npc_contacts(
        &self,
        brain: &mut Brain,
        own: &Candidate,
        candidates: &BTreeMap<u16, Candidate>,
        sounds: &BTreeMap<(u16, SoundKind), AudibleEvent>,
        hit: Option<&NpcContact>,
        profile: Option<&monster::MonsterProfile>,
        boar_profile: Option<&boar::BoarProfile>,
        frame: &CombatFrame<'_, '_>,
        vision: Vision,
        dt: f32,
    ) {
        let section = &self.entities[&own.id].section;
        let sense = frame
            .settings
            .read_str(section, "sound_perceive_section")
            .unwrap_or("");
        let weapon_factor = frame.settings.read_f32(sense, "weapon", 10.);
        let npc_factor = frame.settings.read_f32(sense, "npc", 1.);
        let threshold = frame.settings.read_f32(section, "sound_threshold", 0.5);
        let eye = own.eye();
        let forward = own.yaw.sin_cos();
        for other in candidates.values().filter(|o| {
            o.id != own.id
                && (own.hostile_to(o, frame.relations) || hit.is_some_and(|h| h.id == o.id))
        }) {
            let center = torso(other.position, other.center);
            let mut sight = vision.exposure(forward, delta(eye, center), other.speed, dt);
            // An out-of-range object needs an occlusion query only while
            // there is evidence to decay. Sound remains independent.
            let check_ray = match sight {
                Sight::Lost => false,
                Sight::BeyondReach => brain.tracks.get(&other.id).is_some_and(|t| t.evidence > 0.),
                Sight::InRange(_) => true,
            };
            if check_ray && !visible_ray(frame, eye, center, vision.transparency_threshold) {
                sight = Sight::Lost;
            }
            let other_section = &self.entities[&other.id].section;
            let other_species = frame.settings.read_str(other_section, "species");
            if bloodsucker::entity_is_bloodsucker(other_section, other_species) {
                let dist =
                    bloodsucker::horizontal_distance(own.position, other.position);
                let camouflage = bloodsucker::visibility_from_enemy_distance(
                    frame.settings,
                    other_section,
                    dist,
                );
                sight = bloodsucker::camouflage_sight(sight, camouflage);
            }
            let sound = if sounds.is_empty() {
                None
            } else {
                [
                    (SoundKind::Gunshot, weapon_factor),
                    (SoundKind::Footstep, npc_factor),
                ]
                .into_iter()
                .filter_map(|(kind, factor)| {
                    let s = sounds.get(&(other.id, kind))?;
                    let distance = length(delta(eye, s.position));
                    if distance >= s.distance {
                        return None;
                    }
                    let obstruction = if clear_ray(frame.bvh, eye, s.position) {
                        1.
                    } else {
                        0.25
                    };
                    ((1. - distance / s.distance) * factor * obstruction * s.gain >= threshold)
                        .then_some(s)
                })
                .max_by(|a, b| a.time.total_cmp(&b.time))
            };
            if !matches!(sight, Sight::InRange(_))
                && sound.is_none()
                && !brain.tracks.contains_key(&other.id)
            {
                continue;
            }
            let track = brain.tracks.entry(other.id).or_default();
            track.observe(other.id, other.position, frame.now, vision, sight);
            if let Some(s) = sound
                && track.observation.is_none_or(|c| c.observed_at < s.time)
                && (track
                    .observation
                    .is_some_and(|c| frame.now - c.observed_at <= monster::MEMORY)
                    || boar_profile
                        .map(|p| p.feels_sound(own.position, s.position))
                        .or_else(|| profile.map(|p| p.feels_sound(own.position, s.position)))
                        .unwrap_or(true))
            {
                track.observation = Some(NpcContact {
                    id: other.id,
                    position: s.position,
                    observed_at: s.time,
                    visible: false,
                });
            }
        }
        let lifetime = memory::lifetime(profile.is_some() || boar_profile.is_some(), false);
        brain.tracks.retain(|id, track| {
            candidates.get(id).is_some_and(|target| {
                (own.hostile_to(target, frame.relations) || hit.is_some_and(|h| h.id == *id))
                    && (track.evidence > 0.
                        || track
                            .observation
                            .is_some_and(|c| frame.now - c.observed_at <= lifetime))
            })
        });
    }
}

mod bloodsucker;
mod boar;
mod memory;
mod monster;
#[cfg(test)]
mod mutant_brain_scenarios;
mod panic;
mod tactics;
#[cfg(test)]
mod tests;
mod weapon_effectiveness;
