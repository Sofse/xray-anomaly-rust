use xray_formats::{ByteCursor, FormatError};
use xray_vfs::VirtualFileSystem;

const ASSET: &str = "ai/common/weaponeffectiveness.efd";

#[derive(Clone, Debug)]
pub(super) struct WeaponEffectiveness {
    variables: [(u32, usize); 3],
    patterns: Vec<Pattern>,
    parameters: Vec<f32>,
}

#[derive(Clone, Debug)]
struct Pattern {
    variables: Vec<usize>,
    offset: usize,
}

impl WeaponEffectiveness {
    pub(super) fn load(vfs: &VirtualFileSystem) -> Option<Self> {
        Self::parse(&vfs.read_bytes(ASSET).ok()?).ok()
    }

    fn parse(bytes: &[u8]) -> Result<Self, FormatError> {
        let invalid = FormatError::InvalidValue("WeaponEffectiveness.efd");
        let mut reader = ByteCursor::new(bytes);
        if reader.read_u32()? != 1 || reader.read_u32()? != 1 || reader.read_u32()? != 3 {
            return Err(invalid);
        }
        let mut variables = [(0, 0); 3];
        for (_, bins) in &mut variables {
            *bins = reader.read_u32()? as usize;
        }
        for (kind, _) in &mut variables {
            *kind = reader.read_u32()?;
        }
        if ![0, 24, 43]
            .into_iter()
            .all(|kind| variables.iter().any(|&(id, bins)| id == kind && bins >= 3))
            || reader.read_u32()? != 61
        {
            return Err(invalid);
        }
        reader.read_f32()?;
        reader.read_f32()?;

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
            variables,
            patterns,
            parameters,
        })
    }

    pub(super) fn score(&self, weapon: u32, enemy: u32, distance: f32) -> f32 {
        // CDistanceFunction and CPersonalWeaponTypeFunction discretizations.
        let values = self.variables.map(|(kind, bins)| match kind {
            0 if distance <= 3. => 0,
            0 if distance >= 20. => bins - 1,
            0 => 1,
            _ => {
                let kind = if kind == 24 { weapon } else { enemy };
                ((kind.clamp(1, 12) - 1) as f32 / 11. * (bins - 1) as f32 + 0.5).floor() as usize
            }
        });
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
