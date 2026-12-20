use super::ModBeTicker;
use mchyper_core::BlockPos;
use mchyper_jvmrt::heap::ObjHandle;
use mchyper_jvmrt::mod_shims::{PlacementState, block_entity_save::SavedTag};
use mchyper_world::block_entities::BlockEntityRecord;
use mchyper_world::nbt::{NbtCompound, NbtList, NbtTag};

impl ModBeTicker {
    fn registered_block(&self, name: &str) -> Option<ObjHandle> {
        self.runtime
            .direct_blocks
            .iter()
            .find_map(|(&block, id)| (id == name).then_some(ObjHandle(block)))
    }

    pub(crate) fn placement_state(
        &mut self,
        name: &str,
        yaw: f32,
    ) -> Result<Option<PlacementState>, String> {
        let Some(block) = self.registered_block(name) else {
            return Ok(None);
        };
        self.shim_probe
            .placement_state(&mut self.loader, &mut self.runtime, block, yaw)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn new_block_entity_record(
        &mut self,
        block: &str,
        state: Option<ObjHandle>,
        pos: BlockPos,
    ) -> Result<Option<BlockEntityRecord>, String> {
        let Some(block) = self.registered_block(block) else {
            return Ok(None);
        };
        let saved = self
            .shim_probe
            .initial_block_entity_tag(&mut self.loader, &mut self.runtime, block, state, pos)
            .map_err(|error| error.to_string())?;
        let Some(saved) = saved else { return Ok(None) };
        let NbtTag::Compound(compound) = world_tag(saved)? else {
            return Err("the block entity factory did not save a compound".to_owned());
        };
        BlockEntityRecord::from_compound(&compound)
            .map(Some)
            .ok_or_else(|| "new block entity has invalid save metadata".to_owned())
    }
}

fn world_tag(tag: SavedTag) -> Result<NbtTag, String> {
    Ok(match tag {
        SavedTag::Byte(v) => NbtTag::Byte(v),
        SavedTag::Short(v) => NbtTag::Short(v),
        SavedTag::Int(v) => NbtTag::Int(v),
        SavedTag::Long(v) => NbtTag::Long(v),
        SavedTag::Float(v) => NbtTag::Float(v),
        SavedTag::Double(v) => NbtTag::Double(v),
        SavedTag::ByteArray(v) => NbtTag::ByteArray(v),
        SavedTag::String(v) => NbtTag::String(v),
        SavedTag::List(items) => {
            let items = items
                .into_iter()
                .map(world_tag)
                .collect::<Result<Vec<_>, _>>()?;
            let element_type = items.first().map_or(0, NbtTag::id);
            if items.iter().any(|item| item.id() != element_type) {
                return Err("block entity contains a mixed-type NBT list".to_owned());
            }
            NbtTag::List(NbtList::new(element_type, items))
        }
        SavedTag::Compound(entries) => NbtTag::Compound(NbtCompound::from_entries(
            entries
                .into_iter()
                .map(|(key, tag)| Ok((key, world_tag(tag)?)))
                .collect::<Result<_, String>>()?,
        )),
        SavedTag::IntArray(v) => NbtTag::IntArray(v),
        SavedTag::LongArray(v) => NbtTag::LongArray(v),
    })
}
