//! Character profiles and specific-character selection from the installed game.
//! XML order is significant for Random.randI and the team_default fallback.

use std::collections::BTreeMap;
use xray_core::ltx_loader::OwnedLtxDocument;
use xray_formats::{XmlNode, vfs_bridge::load_xml_from_vfs};
use xray_vfs::VirtualFileSystem;

#[derive(Debug, Clone)]
pub(crate) struct CharacterChoice {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) community: i32,
    pub(crate) team: u8,
    pub(crate) rank: i32,
    pub(crate) reputation: i32,
    pub(crate) money: u32,
    pub(crate) visual: String,
    #[cfg(test)]
    pub(crate) supplies: String,
}

#[derive(Clone, Copy, Debug)]
struct Range(i32, i32);

impl Range {
    fn read(node: &XmlNode, key: &str) -> Option<Self> {
        let field = node.navigate(key, 0)?;
        if let (Some(a), Some(b)) = (field.attr("min"), field.attr("max")) {
            let a = a.parse::<i32>().ok()?;
            let b = b.parse::<i32>().ok()?;
            return Some(Self(a.min(b), a.max(b)));
        }
        let value = field.read_text()?.trim().parse().ok()?;
        Some(Self(value, value))
    }

    fn draw(self, rng: &mut impl FnMut(u32) -> u32) -> i32 {
        if self.0 == self.1 {
            return self.0;
        }
        self.0.wrapping_add_unsigned(rng(self.0.abs_diff(self.1)))
    }
}

#[derive(Debug)]
struct Variant {
    id: String,
    name: String,
    class: String,
    no_random: bool,
    default: bool,
    community: String,
    rank: Range,
    reputation: Range,
    money: Range,
    visual: String,
    #[cfg(test)]
    supplies: String,
}

#[derive(Debug)]
pub(crate) struct CharacterCatalog {
    profiles: BTreeMap<String, XmlNode>,
    variants: Vec<Variant>,
    pub(super) panic_thresholds: BTreeMap<String, f32>,
    communities: BTreeMap<String, (i32, u8)>,
}

fn text<'a>(node: &'a XmlNode, key: &str) -> &'a str {
    node.navigate(key, 0)
        .and_then(XmlNode::read_text)
        .unwrap_or_default()
        .trim()
}

impl CharacterChoice {
    pub(super) fn resolve_name(
        &self,
        settings: &OwnedLtxDocument,
        rng: &mut impl FnMut(u32) -> u32,
    ) -> Result<String, String> {
        let Some(subset) = self.name.strip_prefix("GENERATE_NAME_") else {
            return Ok(self.name.clone());
        };
        let section = format!("stalker_names_{subset}");
        let mut draw = |key: &str| {
            let count = settings.read_i32(&section, key, 0);
            if count <= 0 {
                return Err(format!("invalid {section}.{key}"));
            }
            Ok(rng(count as u32))
        };
        let first = draw("name_cnt")?;
        let last = draw("last_name_cnt")?;
        Ok(format!("name_{subset}_{first}:lname_{subset}_{last}"))
    }
}

impl CharacterCatalog {
    pub(crate) fn load(
        vfs: &VirtualFileSystem,
        settings: &OwnedLtxDocument,
    ) -> Result<Self, String> {
        let fields = settings
            .read_str("game_relations", "communities")
            .ok_or("missing game_relations.communities")?
            .split(',')
            .map(str::trim)
            .collect::<Vec<_>>();
        let mut communities = BTreeMap::new();
        // CHARACTER_COMMUNITY indexes the registry by ordinal. The second
        // column of each pair supplies the creature's team.
        for (index, pair) in fields.chunks_exact(2).enumerate() {
            let team = pair[1]
                .parse()
                .map_err(|_| format!("invalid team for {}", pair[0]))?;
            communities.insert(pair[0].to_ascii_lowercase(), (index as i32, team));
        }
        let mut profiles = BTreeMap::new();
        let mut variants = Vec::new();
        let mut panic_thresholds = BTreeMap::new();
        for (key, tag) in [
            ("files", "character"),
            ("specific_characters_files", "specific_character"),
        ] {
            let names = settings
                .read_str("profiles", key)
                .ok_or_else(|| format!("missing profiles.{key}"))?;
            for name in names.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let path = format!("configs/gameplay/{}.xml", name.trim_end_matches(".xml"));
                let doc = load_xml_from_vfs(vfs, &path).map_err(|e| format!("{path}: {e:?}"))?;
                for node in doc.roots.iter().flat_map(|r| r.children_named(tag)) {
                    let id = node
                        .attr("id")
                        .ok_or_else(|| format!("{path}: missing {tag} id"))?;
                    if tag == "character" {
                        profiles
                            .entry(id.to_owned())
                            .or_insert_with(|| node.clone());
                        continue;
                    }
                    // CAI_Stalker keeps the section value for a zero XML override.
                    if let Ok(value) = text(node, "panic_threshold").parse::<f32>()
                        && value.is_finite() && value.abs() >= 1e-5
                    {
                        panic_thresholds.entry(id.to_owned()).or_insert(value);
                    }
                    let money = node
                        .navigate("money", 0)
                        .map(|m| {
                            let min = m.attr_i32("min", 0).max(0);
                            Range(min, m.attr_i32("max", 0).max(min))
                        })
                        .unwrap_or(Range(0, 0));
                    variants.push(Variant {
                        id: id.into(),
                        name: text(node, "name").into(),
                        class: text(node, "class").to_ascii_lowercase(),
                        no_random: node.attr_i32("no_random", 0) == 1,
                        default: node.attr_i32("team_default", 0) == 1,
                        community: text(node, "community").to_ascii_lowercase(),
                        rank: Range::read(node, "rank")
                            .ok_or_else(|| format!("{path}: {id} invalid rank"))?,
                        reputation: Range::read(node, "reputation")
                            .ok_or_else(|| format!("{path}: {id} invalid reputation"))?,
                        money,
                        visual: text(node, "visual").trim_end_matches(".ogf").into(),
                        #[cfg(test)]
                        supplies: text(node, "supplies").replace("\\n", "\n"),
                    });
                }
            }
        }
        Ok(Self {
            profiles,
            variants,
            panic_thresholds,
            communities,
        })
    }

    pub(crate) fn community_name(&self, index: i32) -> Option<&str> {
        self.communities
            .iter()
            .find(|(_, (id, _))| *id == index)
            .map(|(key, _)| key.as_str())
    }

    /// The caller supplies Random.randI(upper), with an exclusive upper bound.
    pub(crate) fn select(
        &self,
        profile: &str,
        used: &[(String, i32)],
        rng: &mut impl FnMut(u32) -> u32,
    ) -> Result<CharacterChoice, String> {
        let node = self
            .profiles
            .get(profile)
            .ok_or_else(|| format!("unknown character profile {profile}"))?;
        let direct = text(node, "specific_character");
        let selected = if !direct.is_empty() {
            self.variants
                .iter()
                .find(|v| v.id == direct)
                .ok_or_else(|| format!("missing specific character {direct}"))?
        } else {
            let class = text(node, "class").to_ascii_lowercase();
            let rank = Range::read(node, "rank").map(|v| v.draw(rng));
            let reputation = Range::read(node, "reputation").map(|v| v.draw(rng));
            let mut candidates = Vec::new();
            let mut defaults = Vec::new();
            for v in &self.variants {
                if v.no_random || (!class.is_empty() && v.class != class) {
                    continue;
                }
                if v.default {
                    defaults.push(v);
                }
                // CSpecificCharacter::Rank()/Reputation() return the scalar
                // fields initialized to NO_RANK/NO_REPUTATION. XML populates
                // RankDef/ReputationDef, rolled only by set_specific_character.
                if rank.is_some_and(|x| x.abs_diff(-i32::MAX) >= 10)
                    || reputation.is_some_and(|x| x.abs_diff(-i32::MAX) >= 10)
                    || used.iter().any(|(id, _)| id == &v.id)
                {
                    continue;
                }
                candidates.push(v);
            }
            if candidates.is_empty() {
                candidates = defaults;
            }
            if candidates.is_empty() {
                return Err(format!("no matching specific character for {profile}"));
            }
            candidates[rng(candidates.len() as u32) as usize]
        };
        let &(community, team) = self
            .communities
            .get(&selected.community)
            .ok_or_else(|| format!("{}: unknown community {}", selected.id, selected.community))?;
        Ok(CharacterChoice {
            id: selected.id.clone(),
            name: selected.name.clone(),
            community,
            team,
            rank: selected.rank.draw(rng),
            reputation: selected.reputation.draw(rng),
            money: if selected.money.0 > 0 {
                selected.money.draw(rng) as u32
            } else {
                0
            },
            visual: selected.visual.clone(),
            #[cfg(test)]
            supplies: selected.supplies.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires XRAY_ANOMALY_ROOT with original Anomaly 1.5.2 archives"]
    fn stock_character_catalog_resolves_variants_and_supplies() {
        let vfs =
            VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let settings =
            xray_formats::vfs_bridge::load_ltx_tree_from_vfs(&vfs, "configs/system.ltx", &[])
                .unwrap();
        let catalog = CharacterCatalog::load(&vfs, &settings).unwrap();
        let profile = settings
            .read_str("sim_default_stalker_0", "character_profile")
            .unwrap();
        let first = catalog.select(profile, &[], &mut |_| 0).unwrap();
        assert_eq!(
            first.resolve_name(&settings, &mut |_| 0).unwrap(),
            "name_stalker_0:lname_stalker_0"
        );
        assert_eq!(first.id, "sim_default_stalker_0_default_0");
        assert_eq!((first.community, first.team), (13, 13));
        assert_eq!(
            (first.rank, first.reputation, first.money),
            (500, -500, 500)
        );
        assert_eq!(first.visual, r"actors\stalker_neutral\stalker_neutral_1");
        assert!(first.supplies.contains("[spawn_loadout]:equipment_base"));
        assert!(first.supplies.contains("[spawn]"));
        assert!(!first.supplies.contains("\\n"));
        let next = catalog
            .select(profile, &[(first.id.clone(), 1)], &mut |_| 0)
            .unwrap();
        assert_ne!(first.id, next.id);
        let all: Vec<_> = catalog
            .variants
            .iter()
            .filter(|v| v.class == profile)
            .map(|v| (v.id.clone(), 1))
            .collect();
        let fallback = catalog.select(profile, &all, &mut |_| 0).unwrap();
        assert_eq!(fallback.id, first.id);
        let bandit = catalog
            .select("sim_default_bandit_1", &[], &mut |n| n - 1)
            .unwrap();
        assert_eq!((bandit.community, bandit.team), (5, 5));
        assert_eq!(
            (bandit.rank, bandit.reputation, bandit.money),
            (2999, -501, 1999)
        );
        assert_eq!(
            catalog.select("actor_stalker", &[], &mut |_| 0).unwrap().id,
            "actor_stalker"
        );
    }
}
