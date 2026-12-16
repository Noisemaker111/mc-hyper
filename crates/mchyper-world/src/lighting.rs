//! BFS block-light and sky-light propagation over a bounded 3D region.
//!
//! Light levels are `0..=15`. Entering a cell costs `max(1, opacity)`
//! (air costs 1, a fully opaque cell costs 15 and so receives nothing
//! from any neighbour). Placement floods light outward from a source;
//! removal uses the classic two-phase algorithm: a darkening BFS queue
//! erases light that depended on the removed source, then a
//! re-illumination BFS queue regrows light from surviving emitters and
//! border cells, leaving no stale ghost light behind.

use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

use crate::SectionIdx;
use crate::chunk::ChunkColumn;
use crate::pack_local;

/// One cell of a [`LightGrid`]: a `(x, y, z)` coordinate in range.
type Cell = (usize, usize, usize);

/// Maximum light level stored in any cell.
pub const MAX_LIGHT: u8 = 15;
/// Opacity of a fully opaque cell (blocks all light).
pub const OPAQUE: u8 = 15;

/// A bounded 3D light grid with per-cell opacity and two light channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightGrid {
    width: usize,
    height: usize,
    depth: usize,
    /// Per-cell opacity: `0` = air/transparent, `15` = solid opaque.
    pub opacity: Vec<u8>,
    /// Per-cell block light (`0..=15`).
    pub block_light: Vec<u8>,
    /// Per-cell sky light (`0..=15`).
    pub sky_light: Vec<u8>,
    /// Per-cell block-light emitter level (`0` = not an emitter).
    pub block_emitters: Vec<u8>,
}

impl LightGrid {
    /// Creates an all-air, all-dark grid of the given dimensions.
    pub fn new(width: usize, height: usize, depth: usize) -> Self {
        let n = width * height * depth;
        Self {
            width,
            height,
            depth,
            opacity: vec![0; n],
            block_light: vec![0; n],
            sky_light: vec![0; n],
            block_emitters: vec![0; n],
        }
    }

    /// Grid width (x extent).
    pub fn width(&self) -> usize {
        self.width
    }

    /// Grid height (y extent).
    pub fn height(&self) -> usize {
        self.height
    }

    /// Grid depth (z extent).
    pub fn depth(&self) -> usize {
        self.depth
    }

    fn index(&self, x: usize, y: usize, z: usize) -> usize {
        (y * self.depth + z) * self.width + x
    }

    fn in_bounds(&self, x: usize, y: usize, z: usize) -> bool {
        x < self.width && y < self.height && z < self.depth
    }

    fn neighbors(&self, x: usize, y: usize, z: usize) -> Vec<Cell> {
        let mut out = Vec::with_capacity(6);
        if x > 0 {
            out.push((x - 1, y, z));
        }
        if x + 1 < self.width {
            out.push((x + 1, y, z));
        }
        if y > 0 {
            out.push((x, y - 1, z));
        }
        if y + 1 < self.height {
            out.push((x, y + 1, z));
        }
        if z > 0 {
            out.push((x, y, z - 1));
        }
        if z + 1 < self.depth {
            out.push((x, y, z + 1));
        }
        out
    }

    /// Sets a cell's opacity (clamped to 15) and re-propagates both light
    /// channels so no lit cell can leak through a newly placed wall.
    pub fn set_opacity(&mut self, x: usize, y: usize, z: usize, opacity: u8) {
        if !self.in_bounds(x, y, z) {
            return;
        }
        let idx = self.index(x, y, z);
        let clamped = opacity.min(MAX_LIGHT);
        if self.opacity[idx] == clamped {
            return;
        }
        self.opacity[idx] = clamped;
        self.recompute_block_light();
        self.recompute_sky_light();
    }

    /// Opacity at a cell, or `None` when out of bounds.
    pub fn opacity_at(&self, x: usize, y: usize, z: usize) -> Option<u8> {
        self.in_bounds(x, y, z)
            .then(|| self.opacity[self.index(x, y, z)])
    }

    /// Block light at a cell, or `None` when out of bounds.
    pub fn block_light_at(&self, x: usize, y: usize, z: usize) -> Option<u8> {
        self.in_bounds(x, y, z)
            .then(|| self.block_light[self.index(x, y, z)])
    }

    /// Sky light at a cell, or `None` when out of bounds.
    pub fn sky_light_at(&self, x: usize, y: usize, z: usize) -> Option<u8> {
        self.in_bounds(x, y, z)
            .then(|| self.sky_light[self.index(x, y, z)])
    }

    fn attenuation(&self, idx: usize) -> u8 {
        self.opacity[idx].max(1)
    }

    /// Places (or replaces) a block-light emitter and BFS-floods light
    /// outward, attenuating by `max(1, opacity)` of each entered cell.
    pub fn set_block_light_source(&mut self, x: usize, y: usize, z: usize, level: u8) {
        if !self.in_bounds(x, y, z) {
            return;
        }
        let level = level.min(MAX_LIGHT);
        let idx = self.index(x, y, z);
        if self.block_emitters[idx] > 0 {
            // Replacing an emitter at a lower level must first run the
            // two-phase removal, or neighbours keep the old level's light.
            self.remove_block_light_source(x, y, z);
        }
        let idx = self.index(x, y, z);
        self.block_emitters[idx] = level;
        // A new emitter on an already-lit cell keeps the brighter ambient
        // light (light passes through emitter cells); dropping it to a
        // dimmer level would strand unjustified ghost light beyond it.
        self.block_light[idx] = self.block_light[idx].max(level);
        let mut queue: VecDeque<Cell> = VecDeque::new();
        if level > 0 {
            queue.push_back((x, y, z));
        }
        self.flood_block_light(&mut queue);
    }

    /// Removes a block-light emitter with the two-phase algorithm:
    /// (1) darkening BFS erases cells lit only through the removed source,
    /// (2) re-illumination BFS regrows light from surviving emitters and
    /// lit border cells. No stale ghost light survives phase 1.
    pub fn remove_block_light_source(&mut self, x: usize, y: usize, z: usize) {
        if !self.in_bounds(x, y, z) {
            return;
        }
        let idx = self.index(x, y, z);
        let old_level = self.block_emitters[idx];
        if old_level == 0 {
            return;
        }
        self.block_emitters[idx] = 0;
        let removed_light = self.block_light[idx].max(old_level);
        self.block_light[idx] = 0;

        // Phase 1: darken everything (transitively) lit only through the
        // removed source. A neighbour whose light would have dropped by
        // this path is erased and expands the dark queue; any other lit
        // neighbour is a surviving border cell for phase 2.
        let mut dark: VecDeque<(Cell, u8)> = VecDeque::new();
        dark.push_back(((x, y, z), removed_light));
        let mut stripped = vec![false; self.block_light.len()];
        while let Some(((cx, cy, cz), cur_light)) = dark.pop_front() {
            for (nx, ny, nz) in self.neighbors(cx, cy, cz) {
                let nidx = self.index(nx, ny, nz);
                if self.block_emitters[nidx] > 0 {
                    if stripped[nidx] {
                        continue;
                    }
                    let nlight = self.block_light[nidx];
                    let expected = cur_light.saturating_sub(self.attenuation(nidx));
                    if nlight <= expected {
                        // Surviving emitter whose brightness was lent by
                        // the removed source: strip it back to its own
                        // level and keep darkening beyond it (once).
                        stripped[nidx] = true;
                        self.block_light[nidx] = self.block_emitters[nidx];
                        dark.push_back(((nx, ny, nz), nlight));
                    }
                    // Otherwise a surviving border emitter: it stays lit
                    // and seeds phase 2 below.
                    continue;
                }
                let nlight = self.block_light[nidx];
                if nlight == 0 {
                    continue;
                }
                let expected = cur_light.saturating_sub(self.attenuation(nidx));
                if nlight <= expected {
                    self.block_light[nidx] = 0;
                    dark.push_back(((nx, ny, nz), nlight));
                }
                // Otherwise a surviving border cell: it stays lit and
                // seeds phase 2 below.
            }
        }

        // Phase 2: re-illuminate from surviving emitters and border cells.
        let mut queue: VecDeque<Cell> = VecDeque::new();
        let mut queued: Vec<bool> = vec![false; self.block_light.len()];
        for (ex, ey, ez, level) in self.emitter_cells() {
            let eidx = self.index(ex, ey, ez);
            // Reset every surviving emitter to its own level; the flood
            // re-raises any ambient excess justified by other survivors.
            self.block_light[eidx] = level;
            if !queued[eidx] {
                queued[eidx] = true;
                queue.push_back((ex, ey, ez));
            }
        }
        // Seed from every retained lit cell (border cells plus untouched
        // regions): the flood only enqueues cells it raises, so retained
        // cells must enter the queue explicitly or reset emitters next
        // to them would never be re-raised.
        for y in 0..self.height {
            for z in 0..self.depth {
                for x in 0..self.width {
                    let cidx = self.index(x, y, z);
                    if self.block_light[cidx] > 0 && !queued[cidx] {
                        queued[cidx] = true;
                        queue.push_back((x, y, z));
                    }
                }
            }
        }
        self.flood_block_light(&mut queue);
    }

    fn emitter_cells(&self) -> Vec<(usize, usize, usize, u8)> {
        let mut out = Vec::new();
        for y in 0..self.height {
            for z in 0..self.depth {
                for x in 0..self.width {
                    let idx = self.index(x, y, z);
                    if self.block_emitters[idx] > 0 {
                        out.push((x, y, z, self.block_emitters[idx]));
                    }
                }
            }
        }
        out
    }

    fn recompute_block_light(&mut self) {
        self.block_light.iter_mut().for_each(|v| *v = 0);
        let mut queue: VecDeque<Cell> = VecDeque::new();
        for (x, y, z, level) in self.emitter_cells() {
            let idx = self.index(x, y, z);
            self.block_light[idx] = level;
            queue.push_back((x, y, z));
        }
        self.flood_block_light(&mut queue);
    }

    /// BFS flood: raises neighbours to `cur - attenuation(neighbour)`
    /// whenever that exceeds their current light. Light passes through
    /// emitter cells, which may sit above their own emission level.
    fn flood_block_light(&mut self, queue: &mut VecDeque<Cell>) {
        while let Some((x, y, z)) = queue.pop_front() {
            let cur = self.block_light[self.index(x, y, z)];
            if cur == 0 {
                continue;
            }
            for (nx, ny, nz) in self.neighbors(x, y, z) {
                let nidx = self.index(nx, ny, nz);
                // Light passes through emitter cells: a brighter ambient
                // may raise an emitter above its own level.
                if self.opacity[nidx] >= OPAQUE && self.block_emitters[nidx] == 0 {
                    continue;
                }
                let cand = cur.saturating_sub(self.attenuation(nidx));
                if cand > self.block_light[nidx] {
                    self.block_light[nidx] = cand;
                    queue.push_back((nx, ny, nz));
                }
            }
        }
    }

    /// Recomputes sky light: `15` straight down every transparent column
    /// until a fully opaque cell, then orthogonal BFS spreading under
    /// roofs with the same per-cell attenuation as block light.
    pub fn recompute_sky_light(&mut self) {
        self.sky_light.iter_mut().for_each(|v| *v = 0);
        let mut queue: VecDeque<Cell> = VecDeque::new();
        for z in 0..self.depth {
            for x in 0..self.width {
                for y in (0..self.height).rev() {
                    let idx = self.index(x, y, z);
                    if self.opacity[idx] >= OPAQUE {
                        break;
                    }
                    self.sky_light[idx] = MAX_LIGHT;
                    queue.push_back((x, y, z));
                }
            }
        }
        while let Some((x, y, z)) = queue.pop_front() {
            let cur = self.sky_light[self.index(x, y, z)];
            if cur == 0 {
                continue;
            }
            for (nx, ny, nz) in self.neighbors(x, y, z) {
                let nidx = self.index(nx, ny, nz);
                if self.opacity[nidx] >= OPAQUE {
                    continue;
                }
                let cand = cur.saturating_sub(self.attenuation(nidx));
                if cand > self.sky_light[nidx] {
                    self.sky_light[nidx] = cand;
                    queue.push_back((nx, ny, nz));
                }
            }
        }
    }

    /// True when every cell above `(x, y, z)` in its column is
    /// transparent, i.e. the cell is seeded with full sky light.
    fn sky_exposed(&self, x: usize, y: usize, z: usize) -> bool {
        (y + 1..self.height).all(|above| self.opacity[self.index(x, above, z)] < OPAQUE)
            && self.opacity[self.index(x, y, z)] < OPAQUE
    }

    /// Verifies light invariants: levels `<= 15`, opaque non-emitters are
    /// dark, emitter cells hold at least their level, and every lit
    /// non-emitter cell is justified by a neighbour
    /// (`light <= neighbour_light - attenuation(cell)`). Sky-exposed
    /// cells are exempt from the neighbour rule (seeded at 15 by the
    /// sky column). Any violation is a ghost-light leak.
    pub fn check_invariants(&self) -> Result<(), String> {
        for y in 0..self.height {
            for z in 0..self.depth {
                for x in 0..self.width {
                    let idx = self.index(x, y, z);
                    if self.opacity[idx] > MAX_LIGHT
                        || self.block_light[idx] > MAX_LIGHT
                        || self.sky_light[idx] > MAX_LIGHT
                        || self.block_emitters[idx] > MAX_LIGHT
                    {
                        return Err(format!("level out of range at ({x},{y},{z})"));
                    }
                    let opaque = self.opacity[idx] >= OPAQUE;
                    let emitter = self.block_emitters[idx];
                    if opaque && emitter == 0 && self.block_light[idx] != 0 {
                        return Err(format!("opaque cell lit at ({x},{y},{z})"));
                    }
                    if opaque && self.sky_light[idx] != 0 {
                        return Err(format!("opaque cell sky-lit at ({x},{y},{z})"));
                    }
                    if emitter > 0 && self.block_light[idx] < emitter {
                        return Err(format!("emitter level mismatch at ({x},{y},{z})"));
                    }
                    let att = self.attenuation(idx);
                    if emitter == 0 && self.block_light[idx] > 0 {
                        let justified =
                            self.neighbors(x, y, z).iter().any(|&(nx, ny, nz)| {
                                let nlight = self.block_light[self.index(nx, ny, nz)];
                                self.block_light[idx]
                                    <= nlight.saturating_sub(att)
                            });
                        if !justified {
                            return Err(format!(
                                "ghost block light {} at ({x},{y},{z})",
                                self.block_light[idx]
                            ));
                        }
                    }
                    if self.sky_light[idx] > 0 && !self.sky_exposed(x, y, z) {
                        let justified =
                            self.neighbors(x, y, z).iter().any(|&(nx, ny, nz)| {
                                let nlight = self.sky_light[self.index(nx, ny, nz)];
                                self.sky_light[idx] <= nlight.saturating_sub(att)
                            });
                        if !justified {
                            return Err(format!(
                                "ghost sky light {} at ({x},{y},{z})",
                                self.sky_light[idx]
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Byte length of one Minecraft 16x16x16 4-bit nibble light section.
pub const LIGHT_SECTION_BYTES: usize = 2048;

/// Optical properties of a block state for sky and block light propagation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BlockLightProps {
    /// Light attenuation (`0` transparent, `1` water/leaves, `15` opaque).
    pub opacity: u8,
    /// Intrinsic block-light emission (`0..=15`).
    pub emission: u8,
}

impl BlockLightProps {
    /// Creates block optical properties clamped to `0..=15`.
    pub const fn new(opacity: u8, emission: u8) -> Self {
        Self {
            opacity: if opacity > MAX_LIGHT { MAX_LIGHT } else { opacity },
            emission: if emission > MAX_LIGHT { MAX_LIGHT } else { emission },
        }
    }
}

/// Derives canonical [`BlockLightProps`] from a Minecraft block state name
/// (e.g. `"minecraft:air"`, `"minecraft:torch"`, `"minecraft:glowstone"`).
pub fn block_light_props_for_name(name: &str) -> BlockLightProps {
    let base = name.strip_prefix("minecraft:").unwrap_or(name);
    let (key, props_part) = match base.split_once('[') {
        Some((k, p)) => (k, Some(p)),
        None => (base, None),
    };
    let is_lit = props_part.is_some_and(|p| p.contains("lit=true"));
    let is_unlit = props_part.is_some_and(|p| p.contains("lit=false"));

    match key {
        "air" | "cave_air" | "void_air" | "glass" | "glass_pane" | "barrier"
        | "structure_void" | "short_grass" | "tall_grass" | "grass" | "fern" | "large_fern"
        | "dead_bush" | "dandelion" | "poppy" | "blue_orchid" | "allium" | "azure_bluet"
        | "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip" | "oxeye_daisy"
        | "cornflower" | "lily_of_the_valley" | "sunflower" | "lilac" | "rose_bush"
        | "peony" | "wheat" | "carrots" | "potatoes" | "beetroots" | "nether_wart"
        | "sugar_cane" | "bamboo" | "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass"
        | "vine" | "ladder" | "rail" | "powered_rail" | "detector_rail" | "activator_rail"
        | "iron_bars" | "chain" | "lever" | "tripwire" | "tripwire_hook" | "string"
        | "flower_pot" | "scaffolding" | "chest" | "trapped_chest" | "anvil"
        | "chipped_anvil" | "damaged_anvil" | "cauldron" | "water_cauldron" | "lava_cauldron"
        | "hopper" | "snow" | "bell" | "lectern" | "farmland" | "dirt_path" | "cake" => {
            BlockLightProps::new(0, 0)
        }
        "water" | "flowing_water" | "bubble_column" | "ice" | "frosted_ice" | "cobweb" => {
            BlockLightProps::new(1, 0)
        }
        "tinted_glass" => BlockLightProps::new(OPAQUE, 0),
        "torch" | "wall_torch" | "end_rod" => BlockLightProps::new(0, 14),
        "soul_torch" | "soul_wall_torch" | "soul_lantern" | "soul_fire" => {
            BlockLightProps::new(0, 10)
        }
        "redstone_torch" | "redstone_wall_torch" => {
            let em = if is_unlit { 0 } else { 7 };
            BlockLightProps::new(0, em)
        }
        "lantern" | "fire" | "beacon" => BlockLightProps::new(0, 15),
        "campfire" => BlockLightProps::new(0, if is_unlit { 0 } else { 15 }),
        "soul_campfire" => BlockLightProps::new(0, if is_unlit { 0 } else { 10 }),
        "glowstone"
        | "sea_lantern"
        | "lava"
        | "flowing_lava"
        | "shroomlight"
        | "jack_o_lantern"
        | "ochre_froglight"
        | "verdant_froglight"
        | "pearlescent_froglight"
        | "conduit"
        | "end_gateway" => BlockLightProps::new(OPAQUE, 15),
        "lit_redstone_lamp" => BlockLightProps::new(OPAQUE, 15),
        "redstone_lamp" => BlockLightProps::new(OPAQUE, if is_lit { 15 } else { 0 }),
        "furnace" | "blast_furnace" | "smoker" => {
            BlockLightProps::new(OPAQUE, if is_lit { 13 } else { 0 })
        }
        "redstone_ore" | "deepslate_redstone_ore" => {
            BlockLightProps::new(OPAQUE, if is_lit { 9 } else { 0 })
        }
        "crying_obsidian" => BlockLightProps::new(OPAQUE, 10),
        "magma_block" => BlockLightProps::new(OPAQUE, 3),
        "sculk_catalyst" => BlockLightProps::new(OPAQUE, 6),
        "ender_chest" | "enchanting_table" | "glow_lichen" => BlockLightProps::new(0, 7),
        "sea_pickle" => BlockLightProps::new(0, 6),
        "amethyst_cluster" => BlockLightProps::new(0, 5),
        "large_amethyst_bud" => BlockLightProps::new(0, 4),
        "medium_amethyst_bud" => BlockLightProps::new(0, 2),
        "small_amethyst_bud" | "brown_mushroom" | "brewing_stand" | "dragon_egg"
        | "end_portal_frame" => BlockLightProps::new(0, 1),
        _ if key == "leaves" || key.ends_with("_leaves") || key == "mangrove_roots" => {
            BlockLightProps::new(1, 0)
        }
        _ if key.ends_with("_stained_glass")
            || key.ends_with("_stained_glass_pane")
            || key.ends_with("_glass")
            || key.ends_with("_glass_pane") =>
        {
            BlockLightProps::new(0, 0)
        }
        _ if key.ends_with("_candle") => BlockLightProps::new(0, if is_unlit { 0 } else { 3 }),
        _ if key.ends_with("_sapling")
            || key.ends_with("_carpet")
            || key.ends_with("_button")
            || key.ends_with("_pressure_plate")
            || key.ends_with("_sign")
            || key.ends_with("_hanging_sign")
            || key.ends_with("_banner")
            || key.ends_with("_fence")
            || key.ends_with("_fence_gate")
            || key.ends_with("_wall")
            || key.ends_with("_door")
            || key.ends_with("_trapdoor")
            || key.ends_with("_bed")
            || key.ends_with("_rail")
            || key.ends_with("_slab")
            || key.ends_with("_stairs") =>
        {
            BlockLightProps::new(0, 0)
        }
        _ => BlockLightProps::new(OPAQUE, 0),
    }
}

/// Packed 4-bit nibble light storage (`2048` bytes = `4096` blocks) matching
/// Minecraft's wire and Anvil `SkyLight` / `BlockLight` layout:
/// index `(y * 16 + z) * 16 + x`, low nibble for even indices, high nibble for odd.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightSection([u8; LIGHT_SECTION_BYTES]);

impl Default for LightSection {
    fn default() -> Self {
        Self::new()
    }
}

impl LightSection {
    /// Creates an all-zero (`0`) light section.
    pub const fn new() -> Self {
        Self([0u8; LIGHT_SECTION_BYTES])
    }

    /// Creates a uniform light section filled with `level` (clamped to `15`).
    pub const fn filled(level: u8) -> Self {
        let clamped = if level > MAX_LIGHT { MAX_LIGHT } else { level };
        Self([(clamped << 4) | clamped; LIGHT_SECTION_BYTES])
    }

    /// Wraps raw 2048-byte nibble storage.
    pub const fn from_bytes(bytes: [u8; LIGHT_SECTION_BYTES]) -> Self {
        Self(bytes)
    }

    /// Returns the 4-bit light level at local `(x, y, z)` (`0` if out of `0..16`).
    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> u8 {
        if x >= 16 || y >= 16 || z >= 16 {
            return 0;
        }
        self.get_packed((y << 8) | (z << 4) | x)
    }

    /// Sets the 4-bit light level at local `(x, y, z)` (no-op if out of `0..16`).
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, level: u8) {
        if x >= 16 || y >= 16 || z >= 16 {
            return;
        }
        self.set_packed((y << 8) | (z << 4) | x, level);
    }

    /// Raw packed nibble slice in Minecraft wire/Anvil order.
    pub const fn as_bytes(&self) -> &[u8; LIGHT_SECTION_BYTES] {
        &self.0
    }

    /// Mutable reference to the raw packed nibble slice.
    pub fn as_bytes_mut(&mut self) -> &mut [u8; LIGHT_SECTION_BYTES] {
        &mut self.0
    }

    #[inline]
    fn get_packed(&self, idx: usize) -> u8 {
        let byte = self.0[idx >> 1];
        if (idx & 1) == 0 {
            byte & 0x0F
        } else {
            (byte >> 4) & 0x0F
        }
    }

    #[inline]
    fn set_packed(&mut self, idx: usize, level: u8) {
        let clamped = level.min(MAX_LIGHT);
        let slot = &mut self.0[idx >> 1];
        if (idx & 1) == 0 {
            *slot = (*slot & 0xF0) | clamped;
        } else {
            *slot = (*slot & 0x0F) | (clamped << 4);
        }
    }

    fn from_flat_slice(flat: &[u8]) -> Self {
        let mut bytes = [0u8; LIGHT_SECTION_BYTES];
        for (i, dst) in bytes.iter_mut().enumerate() {
            let lo = flat[i * 2].min(MAX_LIGHT);
            let hi = flat[i * 2 + 1].min(MAX_LIGHT);
            *dst = lo | (hi << 4);
        }
        Self(bytes)
    }
}

/// Per-chunk column sky and block light sections keyed by [`SectionIdx`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChunkLightData {
    /// Sky-light nibble grids per vertical section.
    pub sky: BTreeMap<SectionIdx, LightSection>,
    /// Block-light nibble grids per vertical section.
    pub block: BTreeMap<SectionIdx, LightSection>,
}

impl ChunkLightData {
    /// Creates an empty [`ChunkLightData`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns sky light at `(local_x, y, local_z)` (`0` when absent or out of range).
    pub fn get_sky(&self, local_x: usize, y: i32, local_z: usize) -> u8 {
        get_channel(&self.sky, local_x, y, local_z)
    }

    /// Returns block light at `(local_x, y, local_z)` (`0` when absent or out of range).
    pub fn get_block(&self, local_x: usize, y: i32, local_z: usize) -> u8 {
        get_channel(&self.block, local_x, y, local_z)
    }

    /// Combined light level `max(sky, block)` at `(local_x, y, local_z)`.
    pub fn combined_light(&self, local_x: usize, y: i32, local_z: usize) -> u8 {
        self.get_sky(local_x, y, local_z)
            .max(self.get_block(local_x, y, local_z))
    }

    /// Sets sky light at `(local_x, y, local_z)`, creating the section if absent.
    pub fn set_sky(&mut self, local_x: usize, y: i32, local_z: usize, level: u8) {
        set_channel(&mut self.sky, local_x, y, local_z, level);
    }

    /// Sets block light at `(local_x, y, local_z)`, creating the section if absent.
    pub fn set_block(&mut self, local_x: usize, y: i32, local_z: usize, level: u8) {
        set_channel(&mut self.block, local_x, y, local_z, level);
    }
}

fn get_channel(
    map: &BTreeMap<SectionIdx, LightSection>,
    local_x: usize,
    y: i32,
    local_z: usize,
) -> u8 {
    if local_x >= 16 || local_z >= 16 {
        return 0;
    }
    let sec_idx = SectionIdx::from_block_y(y);
    let ly = y.rem_euclid(16) as usize;
    map.get(&sec_idx)
        .map_or(0, |sec| sec.get(local_x, ly, local_z))
}

fn set_channel(
    map: &mut BTreeMap<SectionIdx, LightSection>,
    local_x: usize,
    y: i32,
    local_z: usize,
    level: u8,
) {
    if local_x >= 16 || local_z >= 16 {
        return;
    }
    let sec_idx = SectionIdx::from_block_y(y);
    let ly = y.rem_euclid(16) as usize;
    map.entry(sec_idx)
        .or_default()
        .set(local_x, ly, local_z, level);
}

/// Metrics returned by [`update_light_on_block_change`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LightUpdateStats {
    /// Total BFS nodes popped across removal and re-propagation queues.
    pub nodes_visited: usize,
    /// Wall-clock duration in microseconds.
    pub elapsed_us: u64,
}

struct ChunkSectionMap {
    min_sec: i32,
    num_slots: usize,
    slot_to_sec: Vec<Option<usize>>,
}

impl ChunkSectionMap {
    fn from_chunk(chunk: &ChunkColumn) -> Option<Self> {
        if chunk.sections.is_empty() {
            return None;
        }
        let mut min_sec = i32::MAX;
        let mut max_sec = i32::MIN;
        for sec in &chunk.sections {
            let y = i32::from(sec.section_y);
            min_sec = min_sec.min(y);
            max_sec = max_sec.max(y);
        }
        let num_slots = usize::try_from(max_sec - min_sec + 1).ok()?;
        let mut slot_to_sec = vec![None; num_slots];
        for (idx, sec) in chunk.sections.iter().enumerate() {
            let slot = (i32::from(sec.section_y) - min_sec) as usize;
            slot_to_sec[slot] = Some(idx);
        }
        Some(Self {
            min_sec,
            num_slots,
            slot_to_sec,
        })
    }

    #[inline]
    fn has_gy(&self, gy: usize) -> bool {
        let rel = gy >> 4;
        rel < self.num_slots && self.slot_to_sec[rel].is_some()
    }

    #[inline]
    fn world_y_to_gy(&self, y: i32) -> Option<usize> {
        let sec_y = y.div_euclid(16);
        let rel = usize::try_from(sec_y - self.min_sec).ok()?;
        if rel >= self.num_slots || self.slot_to_sec[rel].is_none() {
            return None;
        }
        let ly = y.rem_euclid(16) as usize;
        Some((rel << 4) | ly)
    }
}

/// Computes full initial sky and block lighting for `chunk`.
///
/// When `has_skylight` is `true` (Overworld), direct sunlight `15` drops down
/// open transparent (`opacity == 0`) columns before orthogonal BFS attenuation
/// by `max(1, opacity)` per step. When `false` (Nether/End), sky light is zero.
pub fn compute_chunk_light(chunk: &ChunkColumn, has_skylight: bool) -> ChunkLightData {
    let Some(map) = ChunkSectionMap::from_chunk(chunk) else {
        return ChunkLightData::new();
    };
    let total_cells = map.num_slots * 4096;
    let mut opacity = vec![OPAQUE; total_cells];
    let mut emission = vec![0u8; total_cells];
    let mut sec_has_emitters = vec![false; map.num_slots];
    let mut sec_uniform_air = vec![false; map.num_slots];

    for (rel_sec, &maybe_sec) in map.slot_to_sec.iter().enumerate() {
        let Some(sec_idx) = maybe_sec else {
            continue;
        };
        let section = &chunk.sections[sec_idx];
        let palette_props: Vec<BlockLightProps> = section
            .palette
            .iter()
            .map(|entry| block_light_props_for_name(&entry.name))
            .collect();
        let base = rel_sec * 4096;
        if palette_props.len() == 1 {
            let p = palette_props[0];
            opacity[base..base + 4096].fill(p.opacity);
            if p.emission > 0 {
                emission[base..base + 4096].fill(p.emission);
                sec_has_emitters[rel_sec] = true;
            }
            if p.opacity == 0 && p.emission == 0 {
                sec_uniform_air[rel_sec] = true;
            }
            continue;
        }
        let mut any_emissive = false;
        for (i, &pal_id) in section.blocks.iter().enumerate() {
            let p = palette_props
                .get(usize::from(pal_id))
                .copied()
                .unwrap_or_else(|| BlockLightProps::new(OPAQUE, 0));
            opacity[base + i] = p.opacity;
            if p.emission > 0 {
                emission[base + i] = p.emission;
                any_emissive = true;
            }
        }
        sec_has_emitters[rel_sec] = any_emissive;
    }

    // Block light: seed emitters and flood via bucketed BFS (15 down to 2).
    let mut block_flat = vec![0u8; total_cells];
    let mut block_buckets: [Vec<u32>; 16] = std::array::from_fn(|_| Vec::new());
    for (rel_sec, &has_em) in sec_has_emitters.iter().enumerate() {
        if !has_em {
            continue;
        }
        let base = rel_sec * 4096;
        for i in 0..4096usize {
            let em = emission[base + i];
            if em > 0 {
                let idx = base + i;
                block_flat[idx] = em;
                if em > 1 {
                    block_buckets[usize::from(em)].push(idx as u32);
                }
            }
        }
    }
    run_bucketed_bfs(&mut block_buckets, &mut block_flat, &opacity, &map);

    // Sky light: direct top-down column pass then bucketed BFS.
    let mut sky_flat = vec![0u8; total_cells];
    if has_skylight {
        let mut sky_buckets: [Vec<u32>; 16] = std::array::from_fn(|_| Vec::new());
        let mut sec_all_sky15 = vec![false; map.num_slots];
        let mut col_open = [true; 256];
        let mut open_count = 256usize;

        for rel_sec in (0..map.num_slots).rev() {
            if map.slot_to_sec[rel_sec].is_none() || open_count == 0 {
                break;
            }
            let base = rel_sec * 4096;
            if sec_uniform_air[rel_sec] && open_count == 256 {
                sky_flat[base..base + 4096].fill(MAX_LIGHT);
                sec_all_sky15[rel_sec] = true;
                continue;
            }
            for z in 0..16usize {
                for x in 0..16usize {
                    let col = (z << 4) | x;
                    if !col_open[col] {
                        continue;
                    }
                    for ly in (0..16usize).rev() {
                        let idx = base | (ly << 8) | col;
                        if opacity[idx] != 0 {
                            col_open[col] = false;
                            open_count -= 1;
                            break;
                        }
                        sky_flat[idx] = MAX_LIGHT;
                    }
                }
            }
        }

        // Topmost cells with 0 < opacity < 15 receive attenuated sunlight from sky above.
        if map.slot_to_sec[map.num_slots - 1].is_some() {
            let top_base = (map.num_slots - 1) * 4096 + (15 << 8);
            for col in 0..256usize {
                let idx = top_base + col;
                let op = opacity[idx];
                if op > 0 && op < OPAQUE {
                    let level = MAX_LIGHT.saturating_sub(op.max(1));
                    if level > 0 {
                        sky_flat[idx] = level;
                        if level > 1 {
                            sky_buckets[usize::from(level)].push(idx as u32);
                        }
                    }
                }
            }
        }

        // Only enqueue sky==15 boundary cells adjacent to an unlit non-opaque neighbor.
        for rel_sec in 0..map.num_slots {
            if map.slot_to_sec[rel_sec].is_none() {
                continue;
            }
            let below_all_sky15 = rel_sec == 0
                || map.slot_to_sec[rel_sec - 1].is_none()
                || sec_all_sky15[rel_sec - 1];
            let above_all_sky15 = rel_sec + 1 == map.num_slots
                || map.slot_to_sec[rel_sec + 1].is_none()
                || sec_all_sky15[rel_sec + 1];
            if sec_all_sky15[rel_sec] && below_all_sky15 && above_all_sky15 {
                continue;
            }
            let base = rel_sec * 4096;
            for local in 0..4096usize {
                let idx = base + local;
                if sky_flat[idx] != MAX_LIGHT {
                    continue;
                }
                if flat_has_unlit_transparent_neighbor(idx, &opacity, &sky_flat, &map) {
                    sky_buckets[usize::from(MAX_LIGHT)].push(idx as u32);
                }
            }
        }
        run_bucketed_bfs(&mut sky_buckets, &mut sky_flat, &opacity, &map);
    }

    let mut out = ChunkLightData::new();
    for (rel_sec, &maybe_sec) in map.slot_to_sec.iter().enumerate() {
        let Some(sec_idx) = maybe_sec else {
            continue;
        };
        let section_y = SectionIdx::new(i32::from(chunk.sections[sec_idx].section_y));
        let base = rel_sec * 4096;
        out.sky
            .insert(section_y, LightSection::from_flat_slice(&sky_flat[base..base + 4096]));
        out.block
            .insert(section_y, LightSection::from_flat_slice(&block_flat[base..base + 4096]));
    }
    out
}

#[inline]
fn flat_has_unlit_transparent_neighbor(
    idx: usize,
    opacity: &[u8],
    sky: &[u8],
    map: &ChunkSectionMap,
) -> bool {
    let x = idx & 0xF;
    let z = (idx >> 4) & 0xF;
    let gy = idx >> 8;
    let xz = idx & 0xFF;

    let check = |n_idx: usize| opacity[n_idx] < OPAQUE && sky[n_idx] == 0;
    if x > 0 && check(idx - 1) {
        return true;
    }
    if x < 15 && check(idx + 1) {
        return true;
    }
    if z > 0 && check(idx - 16) {
        return true;
    }
    if z < 15 && check(idx + 16) {
        return true;
    }
    if gy > 0 && map.has_gy(gy - 1) && check(((gy - 1) << 8) | xz) {
        return true;
    }
    let top_gy = map.num_slots * 16;
    gy + 1 < top_gy && map.has_gy(gy + 1) && check(((gy + 1) << 8) | xz)
}

fn run_bucketed_bfs(
    buckets: &mut [Vec<u32>; 16],
    light: &mut [u8],
    opacity: &[u8],
    map: &ChunkSectionMap,
) {
    let top_gy = map.num_slots * 16;
    for level in (2..=usize::from(MAX_LIGHT)).rev() {
        while let Some(idx_u32) = buckets[level].pop() {
            let idx = idx_u32 as usize;
            let cur = light[idx];
            if usize::from(cur) != level {
                continue;
            }
            let x = idx & 0xF;
            let z = (idx >> 4) & 0xF;
            let gy = idx >> 8;
            let xz = idx & 0xFF;

            let mut relax = |n_idx: usize| {
                let op = opacity[n_idx];
                if op >= OPAQUE {
                    return;
                }
                let cand = cur.saturating_sub(op.max(1));
                if cand > light[n_idx] {
                    light[n_idx] = cand;
                    if cand > 1 {
                        buckets[usize::from(cand)].push(n_idx as u32);
                    }
                }
            };

            if x > 0 {
                relax(idx - 1);
            }
            if x < 15 {
                relax(idx + 1);
            }
            if z > 0 {
                relax(idx - 16);
            }
            if z < 15 {
                relax(idx + 16);
            }
            if gy > 0 && map.has_gy(gy - 1) {
                relax(((gy - 1) << 8) | xz);
            }
            if gy + 1 < top_gy && map.has_gy(gy + 1) {
                relax(((gy + 1) << 8) | xz);
            }
        }
    }
}

/// Incrementally updates `light` after the block at `(local_x, y, local_z)` in
/// `chunk` changed from `old_props` to `new_props`.
///
/// Uses exact two-phase darkening + re-illumination BFS for both block light
/// and (when `has_skylight` is `true`) sky light, matching a full
/// [`compute_chunk_light`] bake bit-for-bit with zero ghost light.
#[allow(clippy::too_many_arguments)]
pub fn update_light_on_block_change(
    chunk: &ChunkColumn,
    light: &mut ChunkLightData,
    local_x: usize,
    y: i32,
    local_z: usize,
    old_props: BlockLightProps,
    new_props: BlockLightProps,
    has_skylight: bool,
) -> LightUpdateStats {
    let start = Instant::now();
    if local_x >= 16 || local_z >= 16 {
        return LightUpdateStats::default();
    }
    let Some(map) = ChunkSectionMap::from_chunk(chunk) else {
        return LightUpdateStats::default();
    };
    let Some(gy) = map.world_y_to_gy(y) else {
        return LightUpdateStats::default();
    };
    let mut lookup = LazyPropsLookup {
        chunk,
        map,
        cached_props: vec![None; chunk.sections.len()],
        changed_coord: (local_x, gy, local_z),
        new_props,
    };

    let mut nodes_visited = 0usize;
    if old_props != new_props {
        nodes_visited += run_incremental_channel(
            &mut lookup,
            &mut light.block,
            (local_x, gy, local_z),
            old_props,
            false,
        );
    }
    if has_skylight && old_props.opacity != new_props.opacity {
        nodes_visited += run_incremental_channel(
            &mut lookup,
            &mut light.sky,
            (local_x, gy, local_z),
            old_props,
            true,
        );
    }

    LightUpdateStats {
        nodes_visited,
        elapsed_us: u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX),
    }
}

type Coord3 = (usize, usize, usize);

struct LazyPropsLookup<'a> {
    chunk: &'a ChunkColumn,
    map: ChunkSectionMap,
    cached_props: Vec<Option<Vec<BlockLightProps>>>,
    changed_coord: Coord3,
    new_props: BlockLightProps,
}

impl<'a> LazyPropsLookup<'a> {
    fn props_at(&mut self, coord: Coord3) -> BlockLightProps {
        if coord == self.changed_coord {
            return self.new_props;
        }
        let (x, gy, z) = coord;
        let rel_sec = gy >> 4;
        let Some(sec_idx) = self.map.slot_to_sec.get(rel_sec).copied().flatten() else {
            return BlockLightProps::new(OPAQUE, 0);
        };
        if self.cached_props[sec_idx].is_none() {
            let props = self.chunk.sections[sec_idx]
                .palette
                .iter()
                .map(|entry| block_light_props_for_name(&entry.name))
                .collect();
            self.cached_props[sec_idx] = Some(props);
        }
        let ly = gy & 0xF;
        let local_idx = pack_local(x as u8, ly as u8, z as u8).unwrap_or_default();
        let pal_id = usize::from(self.chunk.sections[sec_idx].blocks[local_idx]);
        self.cached_props[sec_idx]
            .as_ref()
            .and_then(|p| p.get(pal_id).copied())
            .unwrap_or_else(|| BlockLightProps::new(OPAQUE, 0))
    }

    fn neighbors_6(&self, (x, gy, z): Coord3) -> ([Coord3; 6], usize) {
        let mut out = [(0, 0, 0); 6];
        let mut len = 0usize;
        if x > 0 {
            out[len] = (x - 1, gy, z);
            len += 1;
        }
        if x < 15 {
            out[len] = (x + 1, gy, z);
            len += 1;
        }
        if z > 0 {
            out[len] = (x, gy, z - 1);
            len += 1;
        }
        if z < 15 {
            out[len] = (x, gy, z + 1);
            len += 1;
        }
        if gy > 0 && self.map.has_gy(gy - 1) {
            out[len] = (x, gy - 1, z);
            len += 1;
        }
        let top_gy = self.map.num_slots * 16;
        if gy + 1 < top_gy && self.map.has_gy(gy + 1) {
            out[len] = (x, gy + 1, z);
            len += 1;
        }
        (out, len)
    }
}

#[inline]
fn sec_get(secs: &[Option<&mut LightSection>], (x, gy, z): Coord3) -> u8 {
    let rel = gy >> 4;
    secs.get(rel)
        .and_then(|s| s.as_deref())
        .map_or(0, |s| s.get(x, gy & 0xF, z))
}

#[inline]
fn sec_set(secs: &mut [Option<&mut LightSection>], (x, gy, z): Coord3, val: u8) {
    let rel = gy >> 4;
    if let Some(Some(sec)) = secs.get_mut(rel) {
        sec.set(x, gy & 0xF, z, val);
    }
}

fn run_incremental_channel(
    lookup: &mut LazyPropsLookup<'_>,
    map: &mut BTreeMap<SectionIdx, LightSection>,
    coord: Coord3,
    old_props: BlockLightProps,
    is_sky: bool,
) -> usize {
    for sec in &lookup.chunk.sections {
        map.entry(SectionIdx::new(i32::from(sec.section_y)))
            .or_default();
    }
    let mut secs: Vec<Option<&mut LightSection>> =
        std::iter::repeat_with(|| None)
            .take(lookup.map.num_slots)
            .collect();
    for (sec_idx, sec) in map.iter_mut() {
        let rel = sec_idx.get() - lookup.map.min_sec;
        if let Ok(rel_u) = usize::try_from(rel)
            && rel_u < lookup.map.num_slots
            && lookup.map.slot_to_sec[rel_u].is_some()
        {
            secs[rel_u] = Some(sec);
        }
    }

    let new_props = lookup.new_props;
    let mut dark_queue: VecDeque<(Coord3, u8)> = VecDeque::new();
    let mut refill_queue: VecDeque<Coord3> = VecDeque::new();
    let mut restored_emitters: Vec<(Coord3, u8)> = Vec::new();

    if is_sky {
        let (x, gy, z) = coord;
        let top_gy = lookup.map.num_slots * 16;
        let above_sky_exposed =
            gy + 1 == top_gy || sec_get(&secs, (x, gy + 1, z)) == MAX_LIGHT;
        if new_props.opacity > old_props.opacity {
            if above_sky_exposed && old_props.opacity == 0 {
                let mut cur_gy = gy;
                loop {
                    if !lookup.map.has_gy(cur_gy) || sec_get(&secs, (x, cur_gy, z)) != MAX_LIGHT {
                        break;
                    }
                    sec_set(&mut secs, (x, cur_gy, z), 0);
                    dark_queue.push_back(((x, cur_gy, z), MAX_LIGHT));
                    if cur_gy == 0 {
                        break;
                    }
                    cur_gy -= 1;
                }
                if new_props.opacity < OPAQUE {
                    let level = MAX_LIGHT.saturating_sub(new_props.opacity.max(1));
                    if level > 0 {
                        restored_emitters.push((coord, level));
                    }
                }
            } else {
                let old_val = sec_get(&secs, coord);
                if old_val > 0 {
                    sec_set(&mut secs, coord, 0);
                    dark_queue.push_back((coord, old_val));
                }
            }
        } else if above_sky_exposed && new_props.opacity == 0 {
            let mut cur_gy = gy;
            loop {
                if !lookup.map.has_gy(cur_gy)
                    || lookup.props_at((x, cur_gy, z)).opacity != 0
                {
                    break;
                }
                sec_set(&mut secs, (x, cur_gy, z), MAX_LIGHT);
                refill_queue.push_back((x, cur_gy, z));
                if cur_gy == 0 {
                    break;
                }
                cur_gy -= 1;
            }
        } else {
            if above_sky_exposed && new_props.opacity < OPAQUE {
                let target = MAX_LIGHT.saturating_sub(new_props.opacity.max(1));
                if target > sec_get(&secs, coord) {
                    sec_set(&mut secs, coord, target);
                    refill_queue.push_back(coord);
                }
            }
            let (neighbors, len) = lookup.neighbors_6(coord);
            for &n in &neighbors[..len] {
                if sec_get(&secs, n) > 0 {
                    refill_queue.push_back(n);
                }
            }
        }
    } else {
        let old_val = sec_get(&secs, coord);
        if new_props.emission < old_props.emission || new_props.opacity > old_props.opacity {
            if old_val > 0 {
                sec_set(&mut secs, coord, 0);
                dark_queue.push_back((coord, old_val));
            }
            if new_props.emission > 0 {
                restored_emitters.push((coord, new_props.emission));
            }
        } else {
            if new_props.emission > old_val {
                sec_set(&mut secs, coord, new_props.emission);
                refill_queue.push_back(coord);
            }
            if new_props.opacity < old_props.opacity {
                if old_val > 0 {
                    refill_queue.push_back(coord);
                }
                let (neighbors, len) = lookup.neighbors_6(coord);
                for &n in &neighbors[..len] {
                    if sec_get(&secs, n) > 0 {
                        refill_queue.push_back(n);
                    }
                }
            }
        }
    }

    let mut nodes_visited = 0usize;

    // Phase 1: Darkening BFS erases cells that could only have been lit through the removed source.
    while let Some((cell, old_c)) = dark_queue.pop_front() {
        nodes_visited += 1;
        let (neighbors, len) = lookup.neighbors_6(cell);
        for &n in &neighbors[..len] {
            let n_val = sec_get(&secs, n);
            if n_val == 0 {
                continue;
            }
            let n_props = lookup.props_at(n);
            let self_lit = if is_sky {
                n_val == MAX_LIGHT
            } else {
                n_val <= n_props.emission
            };
            if self_lit {
                refill_queue.push_back(n);
                continue;
            }
            let n_att = n_props.opacity.max(1);
            if n_val <= old_c.saturating_sub(n_att) {
                sec_set(&mut secs, n, 0);
                dark_queue.push_back((n, n_val));
                if !is_sky && n_props.emission > 0 {
                    restored_emitters.push((n, n_props.emission));
                }
            } else {
                refill_queue.push_back(n);
            }
        }
    }

    for (cell, level) in restored_emitters {
        if level > sec_get(&secs, cell) {
            sec_set(&mut secs, cell, level);
        }
        refill_queue.push_back(cell);
    }

    // Phase 2: Re-illumination BFS from surviving border cells and emitters.
    while let Some(cell) = refill_queue.pop_front() {
        nodes_visited += 1;
        let cur = sec_get(&secs, cell);
        if cur <= 1 {
            continue;
        }
        let (neighbors, len) = lookup.neighbors_6(cell);
        for &n in &neighbors[..len] {
            let n_props = lookup.props_at(n);
            if n_props.opacity >= OPAQUE {
                continue;
            }
            let cand = cur.saturating_sub(n_props.opacity.max(1));
            if cand > sec_get(&secs, n) {
                sec_set(&mut secs, n, cand);
                refill_queue.push_back(n);
            }
        }
    }

    nodes_visited
}
