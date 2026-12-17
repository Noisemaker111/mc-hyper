//! Thin compatibility re-export over world-free [`mchyper_jvmrt_core`].

pub use mchyper_jvmrt_core::*;

#[cfg(test)]
mod tests {
    use super::IndexedVec;
    use mchyper_core::BlockPos;
    use mchyper_world::SectionIdx;

    #[test]
    fn indexes_core_and_world_keys() {
        let mut blocks: IndexedVec<BlockPos> = IndexedVec::new();
        blocks.push(BlockPos::new(1, 64, 1));
        blocks.push(BlockPos::new(2, 64, 2));
        blocks.push(BlockPos::new(1, 64, 1));
        assert_eq!(blocks.positions_of(&BlockPos::new(1, 64, 1)), &[0, 2]);

        let mut sections: IndexedVec<SectionIdx> = IndexedVec::new();
        sections.push(SectionIdx::from_block_y(-1));
        sections.push(SectionIdx::from_block_y(64));
        sections.push(SectionIdx::from_block_y(-20));
        assert_eq!(sections.count_of(&SectionIdx::new(-1)), 1);
        assert!(sections.contains(&SectionIdx::new(-2)));
    }
}
