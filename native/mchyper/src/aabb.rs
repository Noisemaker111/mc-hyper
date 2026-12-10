//! Batched box query: for each query box, the indices of every box it intersects, ascending.
//!
//! The predicate is Minecraft's `AABB.intersects(AABB)` exactly (strict `<`/`>` on doubles, NaN never
//! intersects, touching boxes do not intersect). Results come back in input-index order, so a caller that
//! fills the box array in the order Java would have iterated gets the same list Java would have built.
//!
//! Method: a uniform XZ hash grid (cell 4 blocks, box filed under the cell of its min corner) built by a
//! counting sort into aligned SoA buckets, scanned 4 boxes per AVX2 op with ordered-quiet compares. Boxes
//! the grid can't place safely (wider than 3 blocks, non-finite, |coord| >= 2^40) and queries it can't
//! bound safely are tested against everything, so the result is always the exact brute-force answer.

use crate::cpu;

pub const CELL: f64 = 4.0;
const INV_CELL: f64 = 0.25;
/// Boxes up to this width in X and Z go in the grid; with CELL = 4 the one-cell lower margin stays exact.
const MAX_GRID_WIDTH: f64 = 3.0;
/// Coordinates the grid will place; below this every f64 has ulp <= 2^-12, far inside the 1-block slack.
const GRID_LIMIT: f64 = (1u64 << 40) as f64;
/// A query covering more cells than this scans everything instead.
const MAX_QUERY_CELLS: i64 = 256;
/// Below this many boxes, building the grid costs more than scanning.
const GRID_MIN_BOXES: usize = 48;

/// Six SoA columns of one box array: min x, min y, min z, max x, max y, max z.
#[derive(Clone, Copy)]
pub struct Soa<'a> {
    pub col: [&'a [f64]; 6],
}

impl<'a> Soa<'a> {
    pub fn len(&self) -> usize {
        self.col[0].len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    #[inline(always)]
    pub fn get(&self, i: usize) -> [f64; 6] {
        [self.col[0][i], self.col[1][i], self.col[2][i], self.col[3][i], self.col[4][i], self.col[5][i]]
    }
    /// # Safety
    /// `base` points at 6 columns of `stride` doubles each, readable for the first `n` of every column.
    pub unsafe fn from_raw(base: *const f64, n: usize, stride: usize) -> Self {
        let c = |k: usize| unsafe { std::slice::from_raw_parts(base.add(k * stride), n) };
        Soa { col: [c(0), c(1), c(2), c(3), c(4), c(5)] }
    }
}

/// `AABB.intersects`: `b.minX < q.maxX && b.maxX > q.minX && ...` for y and z.
#[inline(always)]
pub fn intersects(b: [f64; 6], q: [f64; 6]) -> bool {
    b[0] < q[3] && b[3] > q[0] && b[1] < q[4] && b[4] > q[1] && b[2] < q[5] && b[5] > q[2]
}

/// Collects hits into Java's CSR output: `offsets[m+1]`, `indices[cap]`. Counts past `cap` without writing.
pub struct Out<'a> {
    pub offsets: &'a mut [i32],
    pub indices: &'a mut [i32],
    pub total: usize,
}

impl Out<'_> {
    #[inline(always)]
    fn push(&mut self, i: u32) {
        if let Some(slot) = self.indices.get_mut(self.total) {
            *slot = i as i32;
        }
        self.total += 1;
    }
}

/// Section bounds for the stock section walk (see docs/bridge.md): each box's storage section, each query's
/// inclusive section range. A hit counts only if the box's section is inside the query's range.
#[derive(Clone, Copy)]
pub struct Sections<'a> {
    pub boxes: [&'a [i32]; 3],
    pub queries: [&'a [i32]; 6],
}

impl Sections<'_> {
    #[inline(always)]
    pub fn keep(&self, i: usize, q: usize) -> bool {
        (0..3).all(|k| {
            let s = self.boxes[k][i];
            self.queries[k][q] <= s && s <= self.queries[k + 3][q]
        })
    }
}

/// The parity reference: every query against every box, in order.
pub fn query_reference(boxes: Soa, queries: Soa, sections: Option<Sections>, out: &mut Out) {
    for q in 0..queries.len() {
        out.offsets[q] = out.total as i32;
        let qb = queries.get(q);
        for i in 0..boxes.len() {
            if intersects(boxes.get(i), qb) && sections.is_none_or(|s| s.keep(i, q)) {
                out.push(i as u32);
            }
        }
    }
    out.offsets[queries.len()] = out.total as i32;
}

#[repr(C, align(32))]
#[derive(Clone, Copy, Default)]
struct Lane4([f64; 4]);

/// 32-byte-aligned f64 column that only grows (so steady-state ticks never allocate).
#[derive(Default)]
struct Col(Vec<Lane4>);

impl Col {
    fn reserve(&mut self, n: usize) {
        let lanes = n.div_ceil(4) + 1; // one spare lane: 4-wide loads may run past the last bucket
        if self.0.len() < lanes {
            self.0.resize(lanes, Lane4::default());
        }
    }
    fn ptr(&mut self) -> *mut f64 {
        self.0.as_mut_ptr() as *mut f64
    }
    fn cptr(&self) -> *const f64 {
        self.0.as_ptr() as *const f64
    }
}

/// Reusable scratch for one thread's calls. Grows to the largest batch seen, then never allocates.
#[derive(Default)]
pub struct Ctx {
    cols: [Col; 6],
    idx: Vec<u32>,
    bucket: Vec<u32>,
    start: Vec<u32>,
    big: Vec<u32>,
    hits: Vec<u32>,
    table_bits: u32,
}

#[inline(always)]
fn cell(v: f64) -> i64 {
    // CELL is a power of two, so the multiply is exact and floor is monotonic in v.
    (v * INV_CELL).floor() as i64
}

#[inline(always)]
fn hash(cx: i64, cz: i64, bits: u32) -> usize {
    let h = (cx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (cz as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    (h.wrapping_mul(0xFF51_AFD7_ED55_8CCD) >> (64 - bits)) as usize
}

#[inline(always)]
fn grid_safe_box(b: &[f64; 6]) -> bool {
    let w = b[3] - b[0];
    let d = b[5] - b[2];
    // Comparisons are false for NaN, so NaN or infinite boxes fail here and go to the brute list.
    b[0].abs() < GRID_LIMIT && b[2].abs() < GRID_LIMIT && w <= MAX_GRID_WIDTH && d <= MAX_GRID_WIDTH
        && w >= -GRID_LIMIT && d >= -GRID_LIMIT
}

impl Ctx {
    pub fn new() -> Self {
        Self::default()
    }

    fn build(&mut self, boxes: Soa) {
        let n = boxes.len();
        let bits = (n.max(16).next_power_of_two().trailing_zeros() + 1).min(30);
        self.table_bits = bits;
        let t = 1usize << bits;
        self.start.clear();
        self.start.resize(t + 1, 0);
        self.bucket.clear();
        self.big.clear();
        for i in 0..n {
            let b = boxes.get(i);
            if grid_safe_box(&b) {
                let h = hash(cell(b[0]), cell(b[2]), bits);
                self.bucket.push(h as u32);
                self.start[h + 1] += 1;
            } else {
                self.bucket.push(u32::MAX);
                self.big.push(i as u32);
            }
        }
        for h in 0..t {
            self.start[h + 1] += self.start[h];
        }
        let placed = self.start[t] as usize;
        for c in &mut self.cols {
            c.reserve(placed);
        }
        self.idx.clear();
        self.idx.resize(placed + 4, 0);
        let mut cursor: Vec<u32> = std::mem::take(&mut self.hits); // reuse a scratch vec as cursors
        cursor.clear();
        cursor.extend_from_slice(&self.start[..t]);
        let ptrs: [*mut f64; 6] = std::array::from_fn(|k| self.cols[k].ptr());
        for i in 0..n {
            let h = self.bucket[i];
            if h == u32::MAX {
                continue;
            }
            let at = cursor[h as usize] as usize;
            cursor[h as usize] += 1;
            for (k, p) in ptrs.iter().enumerate() {
                unsafe { *p.add(at) = boxes.col[k][i] };
            }
            self.idx[at] = i as u32;
        }
        cursor.clear();
        self.hits = cursor;
    }

    /// The exact answer of `query_reference`, through the grid, with AVX2 when available.
    pub fn query(&mut self, boxes: Soa, queries: Soa, sections: Option<Sections>, out: &mut Out) {
        self.query_with(cpu::use_avx2(), boxes, queries, sections, out)
    }

    /// `avx2 = false` runs the scalar path (also the fallback on CPUs without AVX2).
    pub fn query_with(&mut self, avx2: bool, boxes: Soa, queries: Soa, sections: Option<Sections>, out: &mut Out) {
        let avx2 = avx2 && cfg!(target_arch = "x86_64");
        let n = boxes.len();
        let mut hits = std::mem::take(&mut self.hits);
        let grid = n >= GRID_MIN_BOXES;
        if grid {
            self.build(boxes);
        }
        let bits = self.table_bits;
        let sorted = Soa { col: std::array::from_fn(|k| unsafe { std::slice::from_raw_parts(self.cols[k].cptr(), self.idx.len()) }) };
        for q in 0..queries.len() {
            out.offsets[q] = out.total as i32;
            let qb = queries.get(q);
            hits.clear();
            let grid_ok = grid && qb[0].abs() < GRID_LIMIT && qb[2].abs() < GRID_LIMIT && qb[3].abs() < GRID_LIMIT && qb[5].abs() < GRID_LIMIT;
            let (x0, x1, z0, z1) = if grid_ok {
                (cell(qb[0] - CELL), cell(qb[3]), cell(qb[2] - CELL), cell(qb[5]))
            } else {
                (0, -1, 0, -1)
            };
            let cells = (x1 - x0 + 1).max(0).saturating_mul((z1 - z0 + 1).max(0));
            if !grid_ok || cells > MAX_QUERY_CELLS {
                if !qb.iter().any(|v| v.is_nan()) {
                    scan_all(avx2, boxes, qb, &mut hits); // ascending already
                }
            } else {
                for cz in z0..=z1 {
                    for cx in x0..=x1 {
                        let h = hash(cx, cz, bits);
                        let (s, e) = (self.start[h] as usize, self.start[h + 1] as usize);
                        if s < e {
                            scan_bucket(avx2, sorted, &self.idx, s, e, qb, &mut hits);
                        }
                    }
                }
                for &i in &self.big {
                    if intersects(boxes.get(i as usize), qb) {
                        hits.push(i);
                    }
                }
                if hits.len() > 1 {
                    hits.sort_unstable();
                    hits.dedup(); // two visited cells can hash to the same bucket
                }
            }
            match sections {
                None => hits.iter().for_each(|&i| out.push(i)),
                Some(s) => hits.iter().filter(|&&i| s.keep(i as usize, q)).for_each(|&i| out.push(i)),
            }
        }
        out.offsets[queries.len()] = out.total as i32;
        self.hits = hits;
    }
}

fn scan_all(avx2: bool, boxes: Soa, q: [f64; 6], hits: &mut Vec<u32>) {
    #[cfg(target_arch = "x86_64")]
    if avx2 {
        unsafe { avx::scan_all(boxes, q, hits) };
        return;
    }
    let _ = avx2;
    for i in 0..boxes.len() {
        if intersects(boxes.get(i), q) {
            hits.push(i as u32);
        }
    }
}

fn scan_bucket(avx2: bool, sorted: Soa, idx: &[u32], s: usize, e: usize, q: [f64; 6], hits: &mut Vec<u32>) {
    #[cfg(target_arch = "x86_64")]
    if avx2 {
        unsafe { avx::scan_bucket(sorted, idx, s, e, q, hits) };
        return;
    }
    let _ = avx2;
    for j in s..e {
        if intersects(sorted.get(j), q) {
            hits.push(idx[j]);
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod avx {
    use super::*;
    use std::arch::x86_64::*;

    /// 4 boxes vs one query: the six ordered-quiet compares of `intersects`, ANDed. NaN lanes are false,
    /// exactly like Java's `<`/`>`.
    #[inline(always)]
    unsafe fn mask4(p: [*const f64; 6], at: usize, q: &[__m256d; 6]) -> i32 {
        unsafe {
            let a = _mm256_cmp_pd::<_CMP_LT_OQ>(_mm256_loadu_pd(p[0].add(at)), q[3]);
            let b = _mm256_cmp_pd::<_CMP_GT_OQ>(_mm256_loadu_pd(p[3].add(at)), q[0]);
            let c = _mm256_cmp_pd::<_CMP_LT_OQ>(_mm256_loadu_pd(p[1].add(at)), q[4]);
            let d = _mm256_cmp_pd::<_CMP_GT_OQ>(_mm256_loadu_pd(p[4].add(at)), q[1]);
            let e = _mm256_cmp_pd::<_CMP_LT_OQ>(_mm256_loadu_pd(p[2].add(at)), q[5]);
            let f = _mm256_cmp_pd::<_CMP_GT_OQ>(_mm256_loadu_pd(p[5].add(at)), q[2]);
            let m = _mm256_and_pd(_mm256_and_pd(_mm256_and_pd(a, b), _mm256_and_pd(c, d)), _mm256_and_pd(e, f));
            _mm256_movemask_pd(m)
        }
    }

    #[inline(always)]
    fn bq(q: [f64; 6]) -> [__m256d; 6] {
        unsafe { std::array::from_fn(|k| _mm256_set1_pd(q[k])) }
    }

    #[target_feature(enable = "avx2")]
    pub unsafe fn scan_all(boxes: Soa, q: [f64; 6], out: &mut Vec<u32>) {
        let n = boxes.len();
        let p: [*const f64; 6] = std::array::from_fn(|k| boxes.col[k].as_ptr());
        let qv = bq(q);
        let mut i = 0;
        while i + 4 <= n {
            let mut m = unsafe { mask4(p, i, &qv) } as u32;
            while m != 0 {
                out.push((i + m.trailing_zeros() as usize) as u32);
                m &= m - 1;
            }
            i += 4;
        }
        // Java's buffers carry no padding, so the tail is scalar.
        while i < n {
            if intersects(boxes.get(i), q) {
                out.push(i as u32);
            }
            i += 1;
        }
    }

    #[target_feature(enable = "avx2")]
    pub unsafe fn scan_bucket(sorted: Soa, idx: &[u32], s: usize, e: usize, q: [f64; 6], hits: &mut Vec<u32>) {
        // The sorted columns carry a spare lane, so loads past `e` are in bounds; lanes past `e` are masked off.
        let p: [*const f64; 6] = std::array::from_fn(|k| sorted.col[k].as_ptr());
        let qv = bq(q);
        let mut j = s;
        while j < e {
            let mut m = unsafe { mask4(p, j, &qv) } as u32;
            let left = e - j;
            if left < 4 {
                m &= (1u32 << left) - 1;
            }
            while m != 0 {
                hits.push(unsafe { *idx.get_unchecked(j + m.trailing_zeros() as usize) });
                m &= m - 1;
            }
            j += 4;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub struct Rng(pub u64);
    impl Rng {
        pub fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        pub fn f(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    const SPECIAL: [f64; 12] = [0.0, -0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300, 1.0, 4.0, -4.0, 5e-324, 1.0e15];

    fn make(r: &mut Rng, n: usize, spread: f64, weird: f64) -> [Vec<f64>; 6] {
        let mut c: [Vec<f64>; 6] = Default::default();
        for _ in 0..n {
            let (x, y, z) = ((r.f() - 0.5) * spread, (r.f() - 0.5) * 64.0, (r.f() - 0.5) * spread);
            // snap some to the half-block grid so touching faces are common
            let snap = |v: f64, r: &mut Rng| if r.next() % 3 == 0 { (v * 2.0).round() / 2.0 } else { v };
            let (x, y, z) = (snap(x, r), snap(y, r), snap(z, r));
            let (w, h, d) = match r.next() % 10 {
                0 => (16.0, 8.0, 16.0),
                1 => (0.0, 0.0, 0.0),
                2 => (1.0, 1.0, 1.0),
                _ => (r.f() * 2.0, r.f() * 2.0, r.f() * 2.0),
            };
            let mut b = [x, y, z, x + w, y + h, z + d];
            if r.f() < weird {
                let k = (r.next() % 6) as usize;
                b[k] = SPECIAL[(r.next() % SPECIAL.len() as u64) as usize];
            }
            for k in 0..6 {
                c[k].push(b[k]);
            }
        }
        c
    }

    fn soa(c: &[Vec<f64>; 6]) -> Soa<'_> {
        Soa { col: std::array::from_fn(|k| c[k].as_slice()) }
    }

    fn run(boxes: Soa, queries: Soa, f: impl FnOnce(&mut Out)) -> (Vec<i32>, Vec<i32>) {
        let mut off = vec![0; queries.len() + 1];
        let mut idx = vec![0; boxes.len() * queries.len() + 16];
        let total = {
            let mut o = Out { offsets: &mut off, indices: &mut idx, total: 0 };
            f(&mut o);
            o.total
        };
        assert!(total <= idx.len(), "test buffer too small");
        idx.truncate(total);
        (off, idx)
    }

    fn check(boxes: &[Vec<f64>; 6], queries: &[Vec<f64>; 6]) {
        check_s(boxes, queries, None);
        // Section filter: box section from floor of its min corner / 16, query range from a 2-block margin.
        let bs: [Vec<i32>; 3] = std::array::from_fn(|k| boxes[k].iter().map(|v| (v / 16.0).floor() as i32).collect());
        let qs: [Vec<i32>; 6] = std::array::from_fn(|k| {
            let m = if k < 3 { -2.0 } else { 2.0 };
            queries[k].iter().map(|v| ((v + m) / 16.0).floor() as i32).collect()
        });
        let s = Sections { boxes: std::array::from_fn(|k| bs[k].as_slice()), queries: std::array::from_fn(|k| qs[k].as_slice()) };
        check_s(boxes, queries, Some(s));
    }

    fn check_s(boxes: &[Vec<f64>; 6], queries: &[Vec<f64>; 6], s: Option<Sections>) {
        let (b, q) = (soa(boxes), soa(queries));
        let want = run(b, q, |o| query_reference(b, q, s, o));
        let mut ctx = Ctx::new();
        for avx2 in [false, std::arch::is_x86_feature_detected!("avx2")] {
            let got = run(b, q, |o| ctx.query_with(avx2, b, q, s, o));
            assert_eq!(got, want, "avx2={avx2}");
        }
    }

    #[test]
    fn random_parity() {
        let mut r = Rng(0x1234_5678_9abc_def1);
        for round in 0..60 {
            let n = [0, 1, 3, 47, 48, 49, 200, 1000][round % 8];
            let spread = [8.0, 64.0, 400.0, 3.0e7][round % 4];
            let weird = if round % 3 == 0 { 0.05 } else { 0.0 };
            let boxes = make(&mut r, n, spread, weird);
            let mut queries = make(&mut r, 150, spread, weird);
            // half the queries are inflated copies of boxes, like getEntities(entity.getBoundingBox().inflate(..))
            for k in 0..queries[0].len().min(n) / 2 {
                for c in 0..3 {
                    queries[c][k] = boxes[c][k] - 0.5;
                    queries[c + 3][k] = boxes[c + 3][k] + 0.5;
                }
            }
            check(&boxes, &queries);
        }
    }

    #[test]
    fn touching_and_signed_zero() {
        // unit boxes on an integer lattice: neighbours touch but never intersect
        let mut b: [Vec<f64>; 6] = Default::default();
        for x in -5..5 {
            for z in -5..5 {
                let v = [x as f64, 0.0, z as f64, x as f64 + 1.0, 1.0, z as f64 + 1.0];
                for k in 0..6 {
                    b[k].push(v[k]);
                }
            }
        }
        let mut q: [Vec<f64>; 6] = Default::default();
        for v in [
            [-0.0, -0.0, -0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            [-0.0, 0.0, -0.0, 1.0, 1.0, 1.0],
            [0.5, 0.5, 0.5, 0.5, 0.5, 0.5],
            [f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY, f64::INFINITY],
            [f64::NAN, 0.0, 0.0, 1.0, 1.0, 1.0],
            [3.0, 0.0, 3.0, -3.0, 1.0, -3.0], // inverted
        ] {
            for k in 0..6 {
                q[k].push(v[k]);
            }
        }
        check(&b, &q);
    }

    #[test]
    fn crowded_cell() {
        // a mob farm: 600 boxes in one block column
        let mut r = Rng(7);
        let mut b: [Vec<f64>; 6] = Default::default();
        for _ in 0..600 {
            let (x, y, z) = (r.f() * 0.4, r.f() * 3.0, r.f() * 0.4);
            for (k, v) in [x, y, z, x + 0.6, y + 1.8, z + 0.6].into_iter().enumerate() {
                b[k].push(v);
            }
        }
        check(&b, &b.clone());
    }
}
