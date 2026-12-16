//! BFS block-light and sky-light propagation over a bounded 3D region.
//!
//! Light levels are `0..=15`. Entering a cell costs `max(1, opacity)`
//! (air costs 1, a fully opaque cell costs 15 and so receives nothing
//! from any neighbour). Placement floods light outward from a source;
//! removal uses the classic two-phase algorithm: a darkening BFS queue
//! erases light that depended on the removed source, then a
//! re-illumination BFS queue regrows light from surviving emitters and
//! border cells, leaving no stale ghost light behind.

use std::collections::VecDeque;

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
