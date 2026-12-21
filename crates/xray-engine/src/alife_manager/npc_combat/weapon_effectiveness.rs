use xray_formats::{ByteCursor, FormatError};
use xray_vfs::VirtualFileSystem;

const ASSET: &str = "ai/common/weaponeffectiveness.efd";

#[derive(Clone, Debug)]
pub(super) struct Evaluation<const N: usize> {
    range: [f32; 2],
    variables: [(u32, usize); N],
    patterns: Vec<Pattern>,
    parameters: Vec<f32>,
}

#[derive(Clone, Debug)]
struct Pattern {
    variables: Vec<usize>,
    offset: usize,
}

pub(super) type WeaponEffectiveness = Evaluation<3>;

impl<const N: usize> Evaluation<N> {
    fn parse(bytes: &[u8], output: u32, inputs: [u32; N]) -> Result<Self, FormatError> {
        let invalid = FormatError::InvalidValue("AI evaluation function");
        let mut reader = ByteCursor::new(bytes);
        if reader.read_u32()? != 1 || reader.read_u32()? != 1 || reader.read_u32()? as usize != N {
            return Err(invalid);
        }
        let mut variables = [(0, 0); N];
        for (_, bins) in &mut variables {
            *bins = reader.read_u32()? as usize;
        }
        for (kind, _) in &mut variables {
            *kind = reader.read_u32()?;
        }
        if !inputs
            .into_iter()
            .all(|kind| variables.iter().any(|&(id, bins)| id == kind && bins >= 3))
            || reader.read_u32()? != output
        {
            return Err(invalid);
        }
        let range = [reader.read_f32()?, reader.read_f32()?];
        if !range.iter().all(|v| v.is_finite()) || range[0] >= range[1] {
            return Err(invalid);
        }

        let pattern_count = reader.read_u32()? as usize;
        if pattern_count == 0 || pattern_count > reader.remaining() / 8 {
            return Err(invalid);
        }
        let mut patterns = Vec::with_capacity(pattern_count);
        let mut count = 0_usize;
        for _ in 0..pattern_count {
            let cardinality = reader.read_u32()? as usize;
            if !(1..=variables.len()).contains(&cardinality) {
                return Err(invalid);
            }
            let mut pattern = Pattern {
                variables: Vec::with_capacity(cardinality),
                offset: count,
            };
            let mut size = 1_usize;
            for _ in 0..cardinality {
                let index = reader.read_u32()? as usize;
                if index >= variables.len() || pattern.variables.contains(&index) {
                    return Err(invalid);
                }
                size = size
                    .checked_mul(variables[index].1)
                    .ok_or(invalid.clone())?;
                pattern.variables.push(index);
            }
            count = count.checked_add(size).ok_or(invalid.clone())?;
            patterns.push(pattern);
        }
        if count.checked_mul(4) != Some(reader.remaining()) {
            return Err(invalid);
        }
        let parameters = (0..count)
            .map(|_| reader.read_f32())
            .collect::<Result<Vec<_>, _>>()?;
        if parameters.iter().any(|value| !value.is_finite()) {
            return Err(invalid);
        }
        Ok(Self {
            range,
            variables,
            patterns,
            parameters,
        })
    }

    fn evaluate(&self, input: impl Fn(u32, usize) -> usize) -> f32 {
        let values = self.variables.map(|(kind, bins)| input(kind, bins));
        self.patterns
            .iter()
            .map(|pattern| {
                let index = pattern.variables.iter().fold(0, |index, &variable| {
                    index * self.variables[variable].1 + values[variable]
                });
                self.parameters[pattern.offset + index]
            })
            .sum()
    }
}

// CBaseFunction::dwfGetDiscreteValue rounds after scaling, except distance.
fn bucket(value: f32, [min, max]: [f32; 2], bins: usize) -> usize {
    if value <= min {
        0
    } else if value >= max {
        bins - 1
    } else {
        (((value - min) / (max - min) * (bins - 1) as f32 + 0.5).floor() as usize).min(bins - 1)
    }
}

impl WeaponEffectiveness {
    pub(super) fn load(vfs: &VirtualFileSystem) -> Option<Self> {
        Self::parse(&vfs.read_bytes(ASSET).ok()?, 61, [24, 43, 0]).ok()
    }

    pub(super) fn score(&self, weapon: u32, enemy: u32, distance: f32) -> f32 {
        self.evaluate(|kind, bins| match kind {
            0 if distance <= 3. => 0,
            0 if distance >= 20. => bins - 1,
            0 => 1,
            24 => bucket(weapon as f32, [1., 12.], bins),
            _ => bucket(enemy as f32, [1., 12.], bins),
        })
    }
}

#[derive(Debug)]
pub(super) struct Victory {
    creature: Evaluation<2>,
    intellect: Evaluation<2>,
    accuracy: Evaluation<2>,
    final_creature: Evaluation<4>,
    victory: Evaluation<2>,
}

#[derive(Clone, Copy)]
pub(super) struct Fighter {
    pub creature: u32,
    pub weapon: u32,
    pub health: f32,
    pub position: [f32; 3],
}

impl Victory {
    pub(super) fn load(vfs: &VirtualFileSystem) -> Option<Self> {
        let read = |name| vfs.read_bytes(&format!("ai/common/{name}.efd")).ok();
        Some(Self {
            creature: Evaluation::parse(&read("creatureeffectiveness")?, 62, [23, 42]).ok()?,
            intellect: Evaluation::parse(&read("intcreatureeffectiveness")?, 63, [62, 26]).ok()?,
            accuracy: Evaluation::parse(&read("accweaponeffectiveness")?, 64, [61, 25]).ok()?,
            final_creature: Evaluation::parse(
                &read("fincreatureeffectiveness")?,
                65,
                [63, 22, 21, 41],
            )
            .ok()?,
            victory: Evaluation::parse(&read("victoryprobability")?, 66, [65, 64]).ok()?,
        })
    }

    pub(super) fn probability(
        &self,
        guns: &WeaponEffectiveness,
        own: Fighter,
        enemy: Fighter,
    ) -> f32 {
        let distance = super::length(super::delta(own.position, enemy.position));
        let weapon = guns.score(own.weapon, enemy.weapon, distance);
        let creature = self.creature.evaluate(|id, n| {
            let kind = if id == 23 {
                own.creature
            } else {
                enemy.creature
            };
            bucket(kind as f32, [1., 21.], n)
        });
        // Online spawn defaults in entity_alive.cpp and Entity.cpp.
        let intellect = self.intellect.evaluate(|id, n| match id {
            62 => bucket(creature, self.creature.range, n),
            _ => bucket(25., [0., 100.], n),
        });
        let accuracy = self.accuracy.evaluate(|id, n| match id {
            61 => bucket(weapon, guns.range, n),
            _ => bucket(25., [0., 100.], n),
        });
        let final_creature = self.final_creature.evaluate(|id, n| match id {
            63 => bucket(intellect, self.intellect.range, n),
            22 => bucket(66., [0., 100.], n),
            21 => bucket(own.health, [0., 1.], n),
            _ => bucket(enemy.health, [0., 1.], n),
        });
        self.victory.evaluate(|id, n| match id {
            65 => bucket(final_creature, self.final_creature.range, n),
            _ => bucket(accuracy, self.accuracy.range, n),
        }) / 100.
    }
}

// bfGetActionSuccessProbability on the filtered lists of living creatures.
// The native strong-member loop advances the enemy count but keeps the
// iterator on the current opponent. Only a combined win advances both.
pub(super) fn can_win(
    members: usize,
    enemies: usize,
    threshold: f32,
    chance: impl Fn(usize, usize) -> f32,
) -> bool {
    if threshold.abs() < 1e-5 {
        return true;
    }
    let (mut i, mut j, mut enemy) = (0, 0, 0);
    while i < members && j < enemies {
        let p = chance(i, enemy);
        if p > threshold {
            let mut product = p;
            j += 1;
            while j < enemies {
                product *= p;
                if product < threshold {
                    i += 1;
                    break;
                }
                j += 1;
            }
        } else {
            let mut failure = 1. - p;
            i += 1;
            while i < members {
                failure *= 1. - chance(i, enemy);
                if failure < 1. - threshold {
                    enemy += 1;
                    j += 1;
                    break;
                }
                i += 1;
            }
        }
    }
    j >= enemies
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_thresholds_preserve_native_strict_inequalities() {
        assert!(can_win(1, 1, 0., |_, _| unreachable!()));
        assert!(!can_win(1, 1, 0.5, |_, _| 0.5));
        assert!(can_win(2, 1, 0.5, |_, _| 0.5));
        assert!(!can_win(2, 1, 0.75, |_, _| 0.5));
        assert!(can_win(1, 2, 0.25, |_, _| 0.5));
        assert!(!can_win(1, 2, 0.26, |_, _| 0.5));
        assert!(can_win(2, 2, 0.26, |_, _| 0.5));
    }

    #[test]
    #[ignore = "requires Anomaly evaluation tables"]
    fn stock_victory_against_actor() {
        let vfs =
            VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap();
        let guns = WeaponEffectiveness::load(&vfs).unwrap();
        let table = Victory::load(&vfs).unwrap();
        let actor = Fighter {
            creature: 17,
            weapon: 0,
            health: 1.,
            position: [0.; 3],
        };
        let flesh = Fighter {
            creature: 7,
            weapon: 2,
            position: [5., 0., 0.],
            ..actor
        };
        let p = table.probability(&guns, flesh, actor);
        assert!((p - 0.15).abs() < 0.001);
        assert!(!can_win(2, 1, 0.45, |_, _| p));
        assert!(can_win(4, 1, 0.45, |_, _| p));
        let injured = Fighter {
            health: 0.1,
            ..flesh
        };
        assert!(table.probability(&guns, injured, actor) < p);
        let mut corrupt = vfs.read_bytes(ASSET).unwrap();
        corrupt.pop();
        assert!(WeaponEffectiveness::parse(&corrupt, 61, [24, 43, 0]).is_err());
    }
}
