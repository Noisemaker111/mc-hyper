//! Pure-Rust Structure-of-Arrays (SoA) entity AI simulator with:
//! - Flat SoA entity storage (`pos_x`, `pos_y`, `pos_z`, `goal_x`, `goal_z`,
//!   `backoff_ticks`, `backoff_cap`, `stuck_world_version`, `alive`, `entity_kind`)
//! - **F9 O(1) Spatial Hash Grid:** 16×16 chunk-aligned cell buckets updated
//!   incrementally on movement so nearby crowd queries avoid O(N²) scans.
//! - **F10 Exponential Trapped-Mob Pathfinding Backoff:** Mobs boxed in by
//!   solid obstacles double their backoff `1 -> 2 -> 4 -> ... -> 64` ticks and
//!   wake immediately on the exact tick an obstacle changes in their chunk
//!   neighborhood.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::time::Instant;

/// Fast non-cryptographic hasher (FxHash-style multiply-rotate) for internal
/// hot-loop lookups without changing public `HashMap`/`HashSet` field types.
#[derive(Debug, Default)]
struct FastHasher {
    state: u64,
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.state
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.state = (self.state.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517C_C1B7_2722_0A95);
        }
    }

    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.state = (self.state.rotate_left(5) ^ (i as u32 as u64)).wrapping_mul(0x517C_C1B7_2722_0A95);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.state = (self.state.rotate_left(5) ^ i).wrapping_mul(0x517C_C1B7_2722_0A95);
    }
}

type FastBuildHasher = BuildHasherDefault<FastHasher>;

/// Side length of one spatial-grid chunk cell in blocks.
pub const CHUNK_WIDTH: i32 = 16;
/// Default maximum F10 backoff interval in ticks.
pub const DEFAULT_BACKOFF_CAP: u16 = 64;
/// Crowd-check radius (blocks) used during entity ticking.
pub const CROWD_RADIUS: i32 = 2;
const CROWD_RADIUS_SQ: i64 = (CROWD_RADIUS as i64) * (CROWD_RADIUS as i64);

/// Local A*/BFS search half-width (window is `(2*R + 1)^2` = 625 cells).
const BFS_RADIUS: i32 = 12;
const BFS_SIDE: usize = (BFS_RADIUS as usize) * 2 + 1;
const BFS_CELLS: usize = BFS_SIDE * BFS_SIDE;

/// Entity AI category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntityKind {
    /// Passive farm animals (sheep, cows, pigs).
    Passive,
    /// Hostile mobs (zombies, skeletons, creepers).
    Hostile,
    /// Villagers (frequent trapped-pathfinding lag offenders).
    Villager,
    /// Dropped item stacks (participates in spatial grid, skips AI pathing).
    ItemDrop,
}

impl EntityKind {
    /// Returns `true` when this entity runs pathfinding AI.
    #[inline]
    pub const fn has_ai(self) -> bool {
        !matches!(self, Self::ItemDrop)
    }
}

/// Summary metrics emitted by one simulation tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntityTickReport {
    /// Total alive entities processed in this tick.
    pub alive: usize,
    /// Entities that changed `(x, z)` block coordinates in this tick.
    pub moved: usize,
    /// Total pathfinding searches executed in this tick.
    pub path_evals: usize,
    /// Pathfinding searches skipped by F10 backoff in this tick.
    pub path_skips_f10: usize,
    /// Total candidate neighbor pairs inspected during crowd checks.
    pub crowd_pairs_checked: usize,
    /// Wall-clock duration of this tick in microseconds.
    pub elapsed_us: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PathStep {
    AtGoal,
    Move(i32, i32),
    Blocked,
}

/// Pre-allocated scratch buffers for zero-allocation bounded A*/BFS.
#[derive(Debug, Clone)]
struct BfsScratch {
    visit_gen: u32,
    visited: Vec<u32>,
    g_cost: Vec<u16>,
    first_step: Vec<u8>,
    heap: BinaryHeap<Reverse<(u64, u64, u16)>>,
}

impl Default for BfsScratch {
    fn default() -> Self {
        Self {
            visit_gen: 0,
            visited: vec![0; BFS_CELLS],
            g_cost: vec![0; BFS_CELLS],
            first_step: vec![0; BFS_CELLS],
            heap: BinaryHeap::with_capacity(128),
        }
    }
}

impl BfsScratch {
    fn next_gen(&mut self) -> u32 {
        if self.visit_gen == u32::MAX {
            self.visited.fill(0);
            self.visit_gen = 1;
        } else {
            self.visit_gen += 1;
        }
        self.visit_gen
    }
}

/// Pure-Rust SoA entity world simulator with F9 spatial hash grid and F10
/// exponential trapped-mob backoff.
#[derive(Debug, Clone, Default)]
pub struct EntityWorldSim {
    /// Entity X positions in blocks.
    pub pos_x: Vec<i32>,
    /// Entity Y positions in blocks.
    pub pos_y: Vec<i32>,
    /// Entity Z positions in blocks.
    pub pos_z: Vec<i32>,
    /// Target goal X coordinate per entity.
    pub goal_x: Vec<i32>,
    /// Target goal Z coordinate per entity.
    pub goal_z: Vec<i32>,
    /// Remaining ticks to skip pathfinding under F10 backoff.
    pub backoff_ticks: Vec<u16>,
    /// Maximum F10 backoff duration (defaults to `64`).
    pub backoff_cap: Vec<u16>,
    /// Next F10 backoff duration on consecutive blocked checks (`1 -> 2 -> ... -> cap`).
    backoff_next: Vec<u16>,
    /// Chunk version recorded when the entity last became trapped.
    pub stuck_world_version: Vec<u64>,
    /// Whether each entity slot is alive.
    pub alive: Vec<bool>,
    /// Kind of each entity.
    pub entity_kind: Vec<EntityKind>,

    /// Solid obstacle coordinates `(x, y, z)`.
    pub obstacles: HashSet<(i32, i32, i32)>,
    /// Fast-hashed mirror of `obstacles` for hot-loop A* checks.
    fast_obstacles: HashSet<(i32, i32, i32), FastBuildHasher>,
    /// Monotonic version per 16×16 chunk cell for instant F10 wakeup on block changes.
    pub chunk_versions: HashMap<(i32, i32), u64>,
    /// F9 16×16 chunk-aligned spatial hash buckets holding entity indices.
    pub spatial_grid: HashMap<(i32, i32), Vec<usize>>,
    /// Per-chunk count of solid obstacle blocks for fast open-chunk pathing.
    chunk_obstacle_counts: HashMap<(i32, i32), usize, FastBuildHasher>,
    /// Reusable local search buffers.
    bfs_scratch: BfsScratch,
}

impl EntityWorldSim {
    /// Creates an empty entity world simulator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Maps block `(x, z)` to its 16×16 chunk-aligned spatial cell `(cx, cz)`.
    #[inline]
    pub const fn cell_of(x: i32, z: i32) -> (i32, i32) {
        (x.div_euclid(CHUNK_WIDTH), z.div_euclid(CHUNK_WIDTH))
    }

    /// Total number of spawned entity slots (alive or dead).
    #[inline]
    pub fn len(&self) -> usize {
        self.pos_x.len()
    }

    /// Returns `true` if no entities have been spawned.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.pos_x.is_empty()
    }

    /// Returns `(x, y, z)` for entity `id` if in bounds.
    #[inline]
    pub fn position(&self, id: usize) -> Option<(i32, i32, i32)> {
        if id < self.pos_x.len() {
            Some((self.pos_x[id], self.pos_y[id], self.pos_z[id]))
        } else {
            None
        }
    }

    /// Spawns a new entity into the SoA storage and F9 spatial grid, returning its index.
    pub fn spawn(
        &mut self,
        kind: EntityKind,
        x: i32,
        y: i32,
        z: i32,
        goal_x: i32,
        goal_z: i32,
    ) -> usize {
        let id = self.pos_x.len();
        self.pos_x.push(x);
        self.pos_y.push(y);
        self.pos_z.push(z);
        self.goal_x.push(goal_x);
        self.goal_z.push(goal_z);
        self.backoff_ticks.push(0);
        self.backoff_cap.push(DEFAULT_BACKOFF_CAP);
        self.backoff_next.push(1);
        let cell = Self::cell_of(x, z);
        let ver = self.cell_version(cell);
        self.stuck_world_version.push(ver);
        self.alive.push(true);
        self.entity_kind.push(kind);
        self.spatial_grid.entry(cell).or_default().push(id);
        id
    }

    /// Marks an entity dead and removes it from its F9 spatial bucket.
    pub fn kill(&mut self, id: usize) {
        if id >= self.alive.len() || !self.alive[id] {
            return;
        }
        self.alive[id] = false;
        let cell = Self::cell_of(self.pos_x[id], self.pos_z[id]);
        self.remove_from_cell(cell, id);
    }

    /// Places or removes a solid obstacle block and bumps `chunk_versions` for
    /// that cell and its surrounding neighbors so trapped mobs wake immediately.
    pub fn set_obstacle(&mut self, x: i32, y: i32, z: i32, solid: bool) {
        let changed = if solid {
            let inserted = self.obstacles.insert((x, y, z));
            if inserted {
                self.fast_obstacles.insert((x, y, z));
            }
            inserted
        } else {
            let removed = self.obstacles.remove(&(x, y, z));
            if removed {
                self.fast_obstacles.remove(&(x, y, z));
            }
            removed
        };
        if !changed {
            return;
        }
        let (cx, cz) = Self::cell_of(x, z);
        if solid {
            *self.chunk_obstacle_counts.entry((cx, cz)).or_insert(0) += 1;
        } else if let Some(count) = self.chunk_obstacle_counts.get_mut(&(cx, cz)) {
            if *count <= 1 {
                self.chunk_obstacle_counts.remove(&(cx, cz));
            } else {
                *count -= 1;
            }
        }
        // Bump this cell and all adjacent cells (including 4-neighbors and
        // diagonal corners within BFS_RADIUS) so trapped mobs wake on the very
        // next tick regardless of chunk-border placement.
        for dx in -1..=1 {
            for dz in -1..=1 {
                let ver = self.chunk_versions.entry((cx + dx, cz + dz)).or_insert(0);
                *ver = ver.wrapping_add(1);
            }
        }
    }

    /// Counts alive entities within Euclidean XZ `radius` of `(x, z)` using the
    /// F9 16×16 spatial hash grid (O(1) for bounded radius).
    pub fn query_nearby_f9(&self, x: i32, z: i32, radius: i32) -> usize {
        if radius < 0 {
            return 0;
        }
        let r = i64::from(radius);
        let r_sq = r * r;
        let x64 = i64::from(x);
        let z64 = i64::from(z);
        let min_cx = (x64 - r).div_euclid(i64::from(CHUNK_WIDTH)) as i32;
        let max_cx = (x64 + r).div_euclid(i64::from(CHUNK_WIDTH)) as i32;
        let min_cz = (z64 - r).div_euclid(i64::from(CHUNK_WIDTH)) as i32;
        let max_cz = (z64 + r).div_euclid(i64::from(CHUNK_WIDTH)) as i32;

        let mut count = 0usize;
        for cx in min_cx..=max_cx {
            for cz in min_cz..=max_cz {
                let Some(bucket) = self.spatial_grid.get(&(cx, cz)) else {
                    continue;
                };
                for &idx in bucket {
                    if !self.alive[idx] {
                        continue;
                    }
                    let dx = i64::from(self.pos_x[idx]) - x64;
                    let dz = i64::from(self.pos_z[idx]) - z64;
                    if dx * dx + dz * dz <= r_sq {
                        count += 1;
                    }
                }
            }
        }
        count
    }

    /// Counts alive entities within Euclidean XZ `radius` of `(x, z)` via a full
    /// O(N) linear scan (reference baseline).
    pub fn query_nearby_naive(&self, x: i32, z: i32, radius: i32) -> usize {
        if radius < 0 {
            return 0;
        }
        let r = i64::from(radius);
        let r_sq = r * r;
        let x64 = i64::from(x);
        let z64 = i64::from(z);

        let mut count = 0usize;
        for i in 0..self.pos_x.len() {
            if !self.alive[i] {
                continue;
            }
            let dx = i64::from(self.pos_x[i]) - x64;
            let dz = i64::from(self.pos_z[i]) - z64;
            if dx * dx + dz * dz <= r_sq {
                count += 1;
            }
        }
        count
    }

    /// Executes one optimized simulation tick using F9 spatial-grid crowd checks,
    /// chunk-obstacle fast paths, and F10 exponential trapped-mob backoff.
    pub fn tick_optimized(&mut self) -> EntityTickReport {
        let start = Instant::now();
        let n = self.pos_x.len();
        let mut report = EntityTickReport::default();

        for i in 0..n {
            if !self.alive[i] {
                continue;
            }
            report.alive += 1;

            let ex = self.pos_x[i];
            let ey = self.pos_y[i];
            let ez = self.pos_z[i];
            let (checked, _nearby) = self.count_crowd_f9(i, ex, ez);
            report.crowd_pairs_checked += checked;

            if !self.entity_kind[i].has_ai() {
                continue;
            }
            let gx = self.goal_x[i];
            let gz = self.goal_z[i];
            if ex == gx && ez == gz {
                continue;
            }

            let cell = Self::cell_of(ex, ez);
            let world_ver = self.cell_version(cell);

            // Immediately wake trapped mobs if a block changed in their chunk neighborhood.
            if self.backoff_ticks[i] > 0 && self.stuck_world_version[i] != world_ver {
                self.backoff_ticks[i] = 0;
                self.backoff_next[i] = 1;
            }

            if self.backoff_ticks[i] > 0 {
                self.backoff_ticks[i] -= 1;
                report.path_skips_f10 += 1;
                continue;
            }

            report.path_evals += 1;
            match self.find_next_step(ex, ey, ez, gx, gz, true) {
                PathStep::AtGoal => {}
                PathStep::Move(nx, nz) => {
                    self.move_entity(i, ex, ez, nx, nz);
                    self.backoff_ticks[i] = 0;
                    self.backoff_next[i] = 1;
                    report.moved += 1;
                }
                PathStep::Blocked => {
                    let wait = self.backoff_next[i].min(self.backoff_cap[i]);
                    self.backoff_ticks[i] = wait;
                    self.backoff_next[i] = wait.saturating_mul(2).min(self.backoff_cap[i]);
                    self.stuck_world_version[i] = world_ver;
                }
            }
        }

        report.elapsed_us = start.elapsed().as_micros() as u64;
        report
    }

    /// Executes one unoptimized baseline tick: O(N²) crowd checks plus
    /// unconditional per-tick pathfinding without F10 backoff.
    pub fn tick_naive(&mut self) -> EntityTickReport {
        let start = Instant::now();
        let n = self.pos_x.len();
        let mut report = EntityTickReport::default();

        for i in 0..n {
            if !self.alive[i] {
                continue;
            }
            report.alive += 1;

            let ex = self.pos_x[i];
            let ey = self.pos_y[i];
            let ez = self.pos_z[i];
            let (checked, _nearby) = self.count_crowd_naive(i, ex, ez);
            report.crowd_pairs_checked += checked;

            if !self.entity_kind[i].has_ai() {
                continue;
            }
            let gx = self.goal_x[i];
            let gz = self.goal_z[i];
            if ex == gx && ez == gz {
                continue;
            }

            report.path_evals += 1;
            if let PathStep::Move(nx, nz) = self.find_next_step(ex, ey, ez, gx, gz, false) {
                self.move_entity(i, ex, ez, nx, nz);
                report.moved += 1;
            }
        }

        report.elapsed_us = start.elapsed().as_micros() as u64;
        report
    }

    #[inline]
    fn cell_version(&self, cell: (i32, i32)) -> u64 {
        self.chunk_versions.get(&cell).copied().unwrap_or(0)
    }

    fn remove_from_cell(&mut self, cell: (i32, i32), id: usize) {
        if let Some(bucket) = self.spatial_grid.get_mut(&cell) {
            if let Some(pos) = bucket.iter().position(|&entry| entry == id) {
                bucket.swap_remove(pos);
            }
            if bucket.is_empty() {
                self.spatial_grid.remove(&cell);
            }
        }
    }

    #[inline]
    fn move_entity(&mut self, id: usize, old_x: i32, old_z: i32, new_x: i32, new_z: i32) {
        self.pos_x[id] = new_x;
        self.pos_z[id] = new_z;
        let old_cell = Self::cell_of(old_x, old_z);
        let new_cell = Self::cell_of(new_x, new_z);
        if old_cell != new_cell {
            self.remove_from_cell(old_cell, id);
            self.spatial_grid.entry(new_cell).or_default().push(id);
        }
    }

    fn count_crowd_f9(&self, self_id: usize, x: i32, z: i32) -> (usize, usize) {
        let min_cx = (x - CROWD_RADIUS).div_euclid(CHUNK_WIDTH);
        let max_cx = (x + CROWD_RADIUS).div_euclid(CHUNK_WIDTH);
        let min_cz = (z - CROWD_RADIUS).div_euclid(CHUNK_WIDTH);
        let max_cz = (z + CROWD_RADIUS).div_euclid(CHUNK_WIDTH);
        let x64 = i64::from(x);
        let z64 = i64::from(z);

        let mut checked = 0usize;
        let mut nearby = 0usize;
        for cx in min_cx..=max_cx {
            for cz in min_cz..=max_cz {
                let Some(bucket) = self.spatial_grid.get(&(cx, cz)) else {
                    continue;
                };
                for &j in bucket {
                    if j == self_id || !self.alive[j] {
                        continue;
                    }
                    checked += 1;
                    let dx = i64::from(self.pos_x[j]) - x64;
                    let dz = i64::from(self.pos_z[j]) - z64;
                    if dx * dx + dz * dz <= CROWD_RADIUS_SQ {
                        nearby += 1;
                    }
                }
            }
        }
        (checked, nearby)
    }

    fn count_crowd_naive(&self, self_id: usize, x: i32, z: i32) -> (usize, usize) {
        let x64 = i64::from(x);
        let z64 = i64::from(z);
        let mut checked = 0usize;
        let mut nearby = 0usize;
        for j in 0..self.pos_x.len() {
            if j == self_id || !self.alive[j] {
                continue;
            }
            checked += 1;
            let dx = i64::from(self.pos_x[j]) - x64;
            let dz = i64::from(self.pos_z[j]) - z64;
            if dx * dx + dz * dz <= CROWD_RADIUS_SQ {
                nearby += 1;
            }
        }
        (checked, nearby)
    }

    #[inline]
    fn is_solid_column(&self, x: i32, y: i32, z: i32, fast: bool) -> bool {
        if fast {
            self.fast_obstacles.contains(&(x, y, z))
                || self.fast_obstacles.contains(&(x, y + 1, z))
        } else {
            self.obstacles.contains(&(x, y, z)) || self.obstacles.contains(&(x, y + 1, z))
        }
    }

    fn window_has_obstacles(&self, sx: i32, sz: i32) -> bool {
        if self.obstacles.is_empty() {
            return false;
        }
        let min_cx = (sx - BFS_RADIUS).div_euclid(CHUNK_WIDTH);
        let max_cx = (sx + BFS_RADIUS).div_euclid(CHUNK_WIDTH);
        let min_cz = (sz - BFS_RADIUS).div_euclid(CHUNK_WIDTH);
        let max_cz = (sz + BFS_RADIUS).div_euclid(CHUNK_WIDTH);
        for cx in min_cx..=max_cx {
            for cz in min_cz..=max_cz {
                if self.chunk_obstacle_counts.contains_key(&(cx, cz)) {
                    return true;
                }
            }
        }
        false
    }

    fn find_next_step(
        &mut self,
        sx: i32,
        sy: i32,
        sz: i32,
        gx: i32,
        gz: i32,
        use_chunk_cache: bool,
    ) -> PathStep {
        if sx == gx && sz == gz {
            return PathStep::AtGoal;
        }

        let check_obstacles = !use_chunk_cache || self.window_has_obstacles(sx, sz);
        let start_h = manhattan(sx, sz, gx, gz);

        let visit_stamp = self.bfs_scratch.next_gen();
        let start_idx = (BFS_RADIUS as usize) * BFS_SIDE + (BFS_RADIUS as usize);
        self.bfs_scratch.visited[start_idx] = visit_stamp;
        self.bfs_scratch.g_cost[start_idx] = 0;
        self.bfs_scratch.first_step[start_idx] = 0;
        self.bfs_scratch.heap.clear();
        self.bfs_scratch
            .heap
            .push(Reverse((start_h, start_h, start_idx as u16)));

        let mut best_h = start_h;
        let mut best_g = 0u16;
        let mut best_dir = 0u8;

        const DIRS: [(i32, i32, u8); 4] = [(1, 0, 1), (-1, 0, 2), (0, 1, 3), (0, -1, 4)];
        let max_local = BFS_SIDE as i32 - 1;

        while let Some(Reverse((f, h, idx_u16))) = self.bfs_scratch.heap.pop() {
            let idx = idx_u16 as usize;
            let g = self.bfs_scratch.g_cost[idx];
            if f > u64::from(g) + h {
                continue;
            }

            let lx = (idx % BFS_SIDE) as i32;
            let lz = (idx / BFS_SIDE) as i32;
            let wx = sx + (lx - BFS_RADIUS);
            let wz = sz + (lz - BFS_RADIUS);
            let dir = self.bfs_scratch.first_step[idx];

            if wx == gx && wz == gz {
                return step_from_dir(sx, sz, dir);
            }
            if dir != 0 && (h < best_h || (h == best_h && g < best_g)) {
                best_h = h;
                best_g = g;
                best_dir = dir;
            }
            if dir != 0 && h < start_h && (lx == 0 || lx == max_local || lz == 0 || lz == max_local)
            {
                return step_from_dir(sx, sz, dir);
            }

            let next_g = g + 1;
            for &(dx, dz, dir_code) in &DIRS {
                let nlx = lx + dx;
                let nlz = lz + dz;
                if nlx < 0 || nlx > max_local || nlz < 0 || nlz > max_local {
                    continue;
                }
                let nidx = (nlz as usize) * BFS_SIDE + (nlx as usize);
                if self.bfs_scratch.visited[nidx] == visit_stamp
                    && next_g >= self.bfs_scratch.g_cost[nidx]
                {
                    continue;
                }
                let nwx = wx + dx;
                let nwz = wz + dz;
                if check_obstacles && self.is_solid_column(nwx, sy, nwz, use_chunk_cache) {
                    continue;
                }
                let first = if dir == 0 { dir_code } else { dir };
                self.bfs_scratch.visited[nidx] = visit_stamp;
                self.bfs_scratch.g_cost[nidx] = next_g;
                self.bfs_scratch.first_step[nidx] = first;
                let nh = manhattan(nwx, nwz, gx, gz);
                self.bfs_scratch
                    .heap
                    .push(Reverse((u64::from(next_g) + nh, nh, nidx as u16)));
            }
        }

        if best_h < start_h && best_dir != 0 {
            step_from_dir(sx, sz, best_dir)
        } else {
            PathStep::Blocked
        }
    }
}

#[inline]
fn manhattan(ax: i32, az: i32, bx: i32, bz: i32) -> u64 {
    i64::from(ax).abs_diff(i64::from(bx)) + i64::from(az).abs_diff(i64::from(bz))
}

#[inline]
fn step_from_dir(sx: i32, sz: i32, dir: u8) -> PathStep {
    match dir {
        1 => PathStep::Move(sx + 1, sz),
        2 => PathStep::Move(sx - 1, sz),
        3 => PathStep::Move(sx, sz + 1),
        4 => PathStep::Move(sx, sz - 1),
        _ => PathStep::Blocked,
    }
}
