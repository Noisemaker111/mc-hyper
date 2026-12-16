//! World indexing for MC Hyper's pure-Rust side: vertical section indices
//! and the packing of a block's local coordinates inside a 16x16x16 section
//! into a single palette index (`y` major, then `z`, then `x`).

pub mod audit;
pub mod block_entities;
pub mod chunk;
pub mod chunk_save;
pub mod dimension;
pub mod entity_sim;
pub mod islands;
pub mod level_dat;
pub mod lighting;
pub mod mca;
pub mod multi_dim_loader;
pub mod nbt;
pub mod palette;
pub mod playerdata;
pub mod redstone;
pub mod save_coordinator;
pub mod sim;
pub mod survival;
pub mod terrain;
pub mod world_pipeline;

use mchyper_core::BlockPos;

/// Blocks along one axis of a section.
pub const SECTION_SIZE: i32 = 16;
/// Blocks in one section: 16^3.
pub const SECTION_VOLUME: usize = 4096;

/// The vertical index of a 16-block-tall section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct SectionIdx(i32);

impl SectionIdx {
    /// Creates a section index from a raw section Y.
    pub const fn new(y: i32) -> Self {
        Self(y)
    }

    /// The raw section Y.
    pub const fn get(&self) -> i32 {
        self.0
    }

    /// The section containing the given block Y (floor division).
    pub const fn from_block_y(block_y: i32) -> Self {
        Self(block_y.div_euclid(SECTION_SIZE))
    }

    /// The section containing the given block position.
    pub const fn from_block_pos(pos: &BlockPos) -> Self {
        Self::from_block_y(pos.y)
    }
}

/// A block's coordinates inside its section: each axis in `0..16`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct LocalPos {
    /// East-west local coordinate.
    pub x: u8,
    /// Vertical local coordinate.
    pub y: u8,
    /// North-south local coordinate.
    pub z: u8,
}

/// Why coordinate packing failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldError {
    /// An axis value outside `0..16`, with the offending value.
    OutOfRange(i32),
}

impl LocalPos {
    /// Creates a local position, rejecting any axis at or past 16.
    pub fn new(x: u8, y: u8, z: u8) -> Result<Self, WorldError> {
        for value in [x, y, z] {
            if i32::from(value) >= SECTION_SIZE {
                return Err(WorldError::OutOfRange(i32::from(value)));
            }
        }
        Ok(Self { x, y, z })
    }

    /// The local coordinates of a block inside its own section.
    pub fn from_block_pos(pos: &BlockPos) -> Self {
        fn axis(value: i32) -> u8 {
            u8::try_from(value.rem_euclid(SECTION_SIZE)).unwrap_or_default()
        }
        Self {
            x: axis(pos.x),
            y: axis(pos.y),
            z: axis(pos.z),
        }
    }

    /// The palette index of this position inside its section.
    pub fn pack(&self) -> usize {
        pack_local(self.x, self.y, self.z).unwrap_or_default()
    }
}

/// Packs local coordinates into a palette index in `0..4096`:
/// `(y * 16 + z) * 16 + x`.
pub fn pack_local(x: u8, y: u8, z: u8) -> Result<usize, WorldError> {
    let pos = LocalPos::new(x, y, z)?;
    Ok((usize::from(pos.y) * 16 + usize::from(pos.z)) * 16 + usize::from(pos.x))
}

/// Unpacks a palette index back into local coordinates, or `None` when the
/// index is outside the section.
pub fn unpack_local(index: usize) -> Option<LocalPos> {
    if index >= SECTION_VOLUME {
        return None;
    }
    let x = (index % 16) as u8;
    let z = ((index / 16) % 16) as u8;
    let y = (index / 256) as u8;
    Some(LocalPos { x, y, z })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_idx_uses_floor_division() {
        assert_eq!(SectionIdx::from_block_y(-1), SectionIdx::new(-1));
        assert_eq!(SectionIdx::from_block_y(15), SectionIdx::new(0));
        assert_eq!(SectionIdx::from_block_y(16), SectionIdx::new(1));
        assert_eq!(
            SectionIdx::from_block_pos(&BlockPos::new(3, 64, -9)),
            SectionIdx::new(4)
        );
    }

    #[test]
    fn pack_local_corners_and_roundtrip() {
        assert_eq!(pack_local(0, 0, 0), Ok(0));
        assert_eq!(pack_local(15, 15, 15), Ok(SECTION_VOLUME - 1));
        for (x, y, z) in [(1, 2, 3), (15, 0, 8), (0, 9, 0), (7, 7, 7)] {
            let index = pack_local(x, y, z).expect("pack");
            assert_eq!(unpack_local(index), Some(LocalPos { x, y, z }));
        }
    }

    #[test]
    fn pack_local_rejects_out_of_range_axes() {
        assert_eq!(pack_local(16, 0, 0), Err(WorldError::OutOfRange(16)));
        assert_eq!(pack_local(0, 16, 0), Err(WorldError::OutOfRange(16)));
        assert_eq!(pack_local(0, 0, 255), Err(WorldError::OutOfRange(255)));
        assert_eq!(LocalPos::new(15, 15, 15).expect("ok").pack(), 4095);
    }

    #[test]
    fn unpack_local_rejects_indices_outside_the_section() {
        assert_eq!(unpack_local(SECTION_VOLUME), None);
        assert_eq!(unpack_local(usize::MAX), None);
        assert_eq!(unpack_local(0), Some(LocalPos { x: 0, y: 0, z: 0 }));
    }

    #[test]
    fn local_pos_from_block_pos_wraps_into_section() {
        assert_eq!(
            LocalPos::from_block_pos(&BlockPos::new(-1, 17, 32)),
            LocalPos { x: 15, y: 1, z: 0 }
        );
    }
}
