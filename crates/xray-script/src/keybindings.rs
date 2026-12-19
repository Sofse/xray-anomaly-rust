//! Single-player X-Ray key bindings; IDs and key names come from the reference catalog.
use super::key_catalog::{ACTIONS, KEYS, NOT_BOUND};

#[derive(Default)]
pub(super) struct KeyBindings {
    slots: std::collections::BTreeMap<i32, [Option<i32>; 2]>,
}

impl KeyBindings {
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    pub fn bind(&mut self, action: &str, key: &str, slot: usize) -> bool {
        let Some(&(_, _, id, group)) = ACTIONS
            .iter()
            .find(|(name, _, _, _)| name.eq_ignore_ascii_case(action))
        else {
            return false;
        };
        let Some(&(_, code)) = KEYS.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)) else {
            return false;
        };
        if slot > 1 {
            return false;
        }
        for &(_, _, other, other_group) in ACTIONS {
            if other != id
                && !((group == "_sp" && other_group == "_mp")
                    || (group == "_mp" && other_group == "_sp"))
            {
                if let Some(keys) = self.slots.get_mut(&other) {
                    for bound in keys {
                        if *bound == Some(code) {
                            *bound = None;
                        }
                    }
                }
            }
        }
        self.slots.entry(id).or_default()[slot] = Some(code);
        true
    }

    pub fn unbind(&mut self, action: &str, slot: usize) -> bool {
        let Some(&(_, _, id, _)) = ACTIONS
            .iter()
            .find(|(name, _, _, _)| name.eq_ignore_ascii_case(action))
        else {
            return false;
        };
        if slot > 1 {
            return false;
        }
        self.slots.entry(id).or_default()[slot] = None;
        true
    }

    pub fn action_for(&self, code: i32) -> i32 {
        ACTIONS
            .iter()
            .filter(|(_, _, _, group)| *group != "_mp")
            .find_map(|(_, _, id, _)| {
                self.slots
                    .get(id)
                    .filter(|slots| slots.contains(&Some(code)))
                    .map(|_| *id)
            })
            .unwrap_or(NOT_BOUND)
    }

    pub fn key_for(&self, action: i32, slot: i32) -> i32 {
        let Some(keys) = self.slots.get(&action) else {
            return 0;
        };
        match slot {
            -1 => keys[0].or(keys[1]).unwrap_or(0),
            0 | 1 => keys[slot as usize].unwrap_or(0),
            _ => 0,
        }
    }

    /// Apply only binding commands; other console commands remain handled by their owners.
    pub fn apply_line(&mut self, line: &str) -> bool {
        let mut words = line.split_whitespace();
        let Some(cmd) = words.next() else {
            return false;
        };
        match cmd.to_ascii_lowercase().as_str() {
            "unbindall" => {
                self.clear();
                true
            }
            "bind" | "bind_sec" => {
                let slot = usize::from(cmd.eq_ignore_ascii_case("bind_sec"));
                words
                    .next()
                    .zip(words.next())
                    .is_some_and(|(action, key)| self.bind(action, key, slot))
            }
            "unbind" | "unbind_sec" => {
                let slot = usize::from(cmd.eq_ignore_ascii_case("unbind_sec"));
                words.next().is_some_and(|action| self.unbind(action, slot))
            }
            _ => false,
        }
    }
}
