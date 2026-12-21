use crate::{ScriptEngine, c_string, host_from_userdata};
use std::{
    collections::BTreeMap,
    ffi::{c_char, c_int, c_void},
};
use xray_core::ltx_loader::OwnedLtxDocument;
use xray_formats::vfs_bridge::{AssetLoadError, load_ltx_tree_from_vfs};
use xray_vfs::VirtualFileSystem;

const NO_GOODWILL: i32 = -i32::MAX;

#[derive(Clone, Copy, Debug)]
pub struct CharacterStanding {
    pub community: i32,
    pub rank: i32,
    pub reputation: i32,
}

#[derive(Debug)]
pub struct RelationRegistry {
    community_ids: BTreeMap<String, i32>,
    humans: RelationMatrix<i32>,
    species: RelationMatrix<String>,
    ranks: StandingRelations,
    reputations: StandingRelations,
    neutral_threshold: i32,
    revision: u64,
}

#[derive(Debug)]
struct RelationMatrix<K>(BTreeMap<K, BTreeMap<K, i32>>);

impl<K: Clone + Ord> RelationMatrix<K> {
    fn read(doc: &OwnedLtxDocument, table: &str, columns: &[(K, &str)]) -> Self {
        Self(
            columns
                .iter()
                .filter_map(|(id, name)| {
                    let row = doc.read_str(table, name)?;
                    let values = row.split(',').map(|value| value.trim().parse::<i32>());
                    Some((
                        id.clone(),
                        columns
                            .iter()
                            .zip(values)
                            .filter_map(|((key, _), v)| Some((key.clone(), v.ok()?)))
                            .collect(),
                    ))
                })
                .collect(),
        )
    }

    fn get<Q: Ord + ?Sized>(&self, from: &Q, to: &Q) -> Option<i32>
    where
        K: std::borrow::Borrow<Q>,
    {
        self.0.get(from)?.get(to).copied()
    }
}

fn community_pairs<'a>(doc: &'a OwnedLtxDocument, section: &str) -> Vec<(&'a str, i32)> {
    let Some(value) = doc.read_str(section, "communities") else {
        return Vec::new();
    };
    let fields = value.split(',').map(str::trim).collect::<Vec<_>>();
    fields
        .chunks_exact(2)
        .filter_map(|pair| Some((pair[0], pair[1].parse().ok()?)))
        .collect()
}

/// Native rank/reputation thresholds are exclusive upper bounds in list order.
#[derive(Debug)]
struct StandingRelations {
    thresholds: Vec<Option<i32>>,
    matrix: RelationMatrix<usize>,
}

impl StandingRelations {
    fn read(doc: &OwnedLtxDocument, list: &str, table: &str) -> Self {
        let fields = doc
            .read_str("game_relations", list)
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .collect::<Vec<_>>();
        let mut columns = Vec::new();
        let mut thresholds = Vec::new();
        for pair in fields.chunks(2) {
            if pair[0].is_empty() {
                break;
            }
            columns.push((columns.len(), pair[0]));
            thresholds.push(pair.get(1).and_then(|value| value.parse().ok()));
        }
        Self {
            thresholds,
            matrix: RelationMatrix::read(doc, table, &columns),
        }
    }

    fn class(&self, value: i32) -> usize {
        self.thresholds
            .iter()
            .position(|bound| bound.is_none_or(|bound| value < bound))
            .unwrap_or_else(|| self.thresholds.len().saturating_sub(1))
    }

    fn goodwill(&self, from: i32, to: i32) -> i32 {
        self.matrix
            .get(&self.class(from), &self.class(to))
            .unwrap_or(0)
    }
}

impl RelationRegistry {
    /// Minimal community matrix for integration tests (not stock `game_relations.ltx`).
    #[doc(hidden)]
    pub fn testing_community_matrix(pairs: &[(i32, i32, i32)], neutral_threshold: i32) -> Self {
        let mut humans = BTreeMap::new();
        for &(from, to, goodwill) in pairs {
            humans.entry(from).or_insert_with(BTreeMap::new).insert(to, goodwill);
        }
        Self {
            community_ids: BTreeMap::new(),
            humans: RelationMatrix(humans),
            species: RelationMatrix(BTreeMap::new()),
            ranks: StandingRelations {
                thresholds: vec![None],
                matrix: RelationMatrix(BTreeMap::new()),
            },
            reputations: StandingRelations {
                thresholds: vec![None],
                matrix: RelationMatrix(BTreeMap::new()),
            },
            neutral_threshold,
            revision: 1,
        }
    }

    pub fn load(vfs: &VirtualFileSystem) -> Result<Self, AssetLoadError> {
        let doc = load_ltx_tree_from_vfs(vfs, "configs/creatures/game_relations.ltx", &[])?;
        let mut humans = community_pairs(&doc, "game_relations");
        humans.sort_unstable_by_key(|(_, index)| *index);
        let humans = humans
            .iter()
            .map(|(name, index)| (*index, *name))
            .collect::<Vec<_>>();
        let species = community_pairs(&doc, "monster_communities");
        // The numeric column is the species' team. Relation columns use list order.
        let species = species
            .iter()
            .map(|(name, _)| (name.to_string(), *name))
            .collect::<Vec<_>>();
        Ok(Self {
            community_ids: humans
                .iter()
                .map(|(index, name)| (name.to_string(), *index))
                .collect(),
            humans: RelationMatrix::read(&doc, "communities_relations", &humans),
            species: RelationMatrix::read(&doc, "monster_relations", &species),
            ranks: StandingRelations::read(&doc, "rating", "rank_relations"),
            reputations: StandingRelations::read(&doc, "reputation", "reputation_relations"),
            revision: 0,
            neutral_threshold: doc.read_i32("game_relations", "attitude_neutal_threshold", -999),
        })
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn community_relation(&self, from: i32, to: i32) -> Option<i32> {
        self.humans.get(&from, &to)
    }

    pub fn character_attitude(
        &self,
        from: CharacterStanding,
        to: CharacterStanding,
        personal_goodwill: i32,
        faction_goodwill: i32,
    ) -> Option<i32> {
        let community = self.community_relation(from.community, to.community)?;
        let rank = self.ranks.goodwill(from.rank, to.rank);
        let reputation = self.reputations.goodwill(from.reputation, to.reputation);
        let attitude = i64::from(community)
            + i64::from(rank)
            + i64::from(reputation)
            + i64::from(personal_goodwill)
            + i64::from(faction_goodwill);
        Some(attitude.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
    }

    pub fn characters_hostile(
        &self,
        from: CharacterStanding,
        to: CharacterStanding,
        personal_goodwill: i32,
        faction_goodwill: i32,
    ) -> bool {
        self.character_attitude(from, to, personal_goodwill, faction_goodwill)
            .is_some_and(|value| value != NO_GOODWILL && value < self.neutral_threshold)
    }

    /// CEntityAlive::tfGetRelationType maps the LTX row to ALife::ERelationType.
    pub fn species_relation_type(&self, from: &str, to: &str) -> Option<u8> {
        match self.species.get(from, to)? {
            1 => Some(0),
            0 => Some(1),
            -1 => Some(2),
            -2 => Some(3),
            _ => None,
        }
    }

    pub fn species_hostile(&self, from: &str, to: &str) -> bool {
        matches!(self.species_relation_type(from, to), Some(2 | 3))
    }

    fn set_by_name(&mut self, from: &str, to: &str, value: i32) {
        if value == NO_GOODWILL {
            return;
        }
        if let (Some(&from), Some(&to)) = (self.community_ids.get(from), self.community_ids.get(to))
        {
            let previous = self.humans.0.entry(from).or_default().insert(to, value);
            if previous != Some(value) {
                self.revision = self.revision.wrapping_add(1);
            }
        }
    }

    fn get_by_name(&self, from: &str, to: &str) -> Option<i32> {
        self.community_relation(*self.community_ids.get(from)?, *self.community_ids.get(to)?)
    }
}

impl ScriptEngine {
    /// Supply game relations for direct world loads that did not attach a title VFS.
    pub fn ensure_relations(&mut self, vfs: &VirtualFileSystem) {
        if self.host.relations.is_none() {
            self.host.relations = RelationRegistry::load(vfs).ok();
        }
    }

    pub fn relations(&self) -> Option<&RelationRegistry> {
        self.host.relations.as_ref()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xray_rust_community_relation(
    host: *mut c_void,
    from: *const c_char,
    to: *const c_char,
) -> c_int {
    let (Some(host), Some(from), Some(to)) = (
        host_from_userdata(host),
        unsafe { c_string(from) },
        unsafe { c_string(to) },
    ) else {
        return 0;
    };
    host.relations
        .as_ref()
        .and_then(|r| r.get_by_name(from, to))
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn xray_rust_set_community_relation(
    host: *mut c_void,
    from: *const c_char,
    to: *const c_char,
    value: c_int,
) {
    if let (Some(host), Some(from), Some(to)) = (
        host_from_userdata(host),
        unsafe { c_string(from) },
        unsafe { c_string(to) },
    ) && let Some(relations) = host.relations.as_mut()
    {
        relations.set_by_name(from, to, value);
    }
}
