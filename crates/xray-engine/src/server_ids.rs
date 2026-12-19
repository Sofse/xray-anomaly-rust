//! Server network ID allocation, following `xrGame/id_generator.h`.
//!
//! This allocates identities only. Object ownership and registration remain the
//! responsibility of the server and ALife registries.

const BLOCK_SIZE: u16 = 256;
const INVALID: u16 = u16::MAX;

#[derive(Debug, Clone)]
struct Block {
    free: Vec<u8>,
    released_at: u32,
}

/// The `xrServer` CID_Generator specialization for IDs 0 through 65534.
#[derive(Debug, Clone)]
pub struct ServerIds {
    blocks: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdError {
    Invalid,
    AlreadyReserved,
    AlreadyFree,
    Exhausted,
}

impl Default for ServerIds {
    fn default() -> Self {
        Self::new()
    }
}

impl ServerIds {
    pub fn is_reserved(&self, id: u16) -> bool {
        id != INVALID
            && !self.blocks[usize::from(id / BLOCK_SIZE)]
                .free
                .contains(&((id % BLOCK_SIZE) as u8))
    }

    pub fn new() -> Self {
        let blocks = (0..256)
            .map(|block| {
                let count = if block == 255 { 255 } else { 256 };
                Block {
                    free: (0..count).rev().map(|value| value as u8).collect(),
                    released_at: 0,
                }
            })
            .collect();
        Self { blocks }
    }

    /// Reserve a requested ID, preserving the C++ swap-with-last free-list order.
    pub fn reserve(&mut self, id: u16) -> Result<u16, IdError> {
        if id == INVALID {
            return Err(IdError::Invalid);
        }
        let block = &mut self.blocks[usize::from(id / BLOCK_SIZE)];
        let value = (id % BLOCK_SIZE) as u8;
        let index = block
            .free
            .iter()
            .position(|&entry| entry == value)
            .ok_or(IdError::AlreadyReserved)?;
        block.free.swap_remove(index);
        Ok(id)
    }

    /// Allocate from the oldest nonempty block, with lower block index breaking ties.
    pub fn allocate(&mut self) -> Result<u16, IdError> {
        let index = self
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| !block.free.is_empty())
            .min_by_key(|(_, block)| block.released_at)
            .map(|(index, _)| index)
            .ok_or(IdError::Exhausted)?;
        let value = self.blocks[index].free.pop().expect("nonempty block");
        Ok((index as u16) * BLOCK_SIZE + u16::from(value))
    }

    /// Return an ID to its block and set that block's last release time.
    pub fn release(&mut self, id: u16, time: u32) -> Result<(), IdError> {
        if id == INVALID {
            return Err(IdError::Invalid);
        }
        let block = &mut self.blocks[usize::from(id / BLOCK_SIZE)];
        let value = (id % BLOCK_SIZE) as u8;
        if block.free.contains(&value) {
            return Err(IdError::AlreadyFree);
        }
        block.free.push(value);
        block.released_at = time;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reservation_release_and_block_age_follow_server_generator() {
        let mut ids = ServerIds::new();
        assert_eq!(ids.reserve(0), Ok(0));
        assert_eq!(ids.reserve(0), Err(IdError::AlreadyReserved));
        assert_eq!(ids.allocate(), Ok(1));
        assert_eq!(ids.reserve(3), Ok(3));
        assert_eq!(ids.allocate(), Ok(2));
        assert_eq!(ids.allocate(), Ok(4));
        assert_eq!(ids.release(1, 10), Ok(()));
        assert_eq!(ids.release(1, 10), Err(IdError::AlreadyFree));
        assert_eq!(ids.allocate(), Ok(256));
        assert_eq!(ids.reserve(INVALID), Err(IdError::Invalid));
        assert_eq!(ids.release(INVALID, 0), Err(IdError::Invalid));
    }

    #[test]
    fn exhausted_ids_can_be_reused() {
        let mut ids = ServerIds::new();
        for expected in 0..INVALID {
            assert_eq!(ids.allocate(), Ok(expected));
        }
        assert_eq!(ids.allocate(), Err(IdError::Exhausted));
        ids.release(1000, 5).unwrap();
        assert_eq!(ids.allocate(), Ok(1000));
    }
}
