//! Player-to-entity tracking range sweep: one bit per (player, entity) pair saying whether the entity is
//! inside the player's tracking range, with Java's exact double arithmetic.
//!
//! Shape `CIRCLE` (1.18+ `ChunkMap.TrackedEntity.updatePlayer`):
//!   `Vec3 d = player.position().subtract(entity.position()); double r = (double) Math.min(entityRange, playerRange);`
//!   `d.x * d.x + d.z * d.z <= r * r`
//! Shape `SQUARE` (1.14-1.17, and 1.8-1.13's tracker with the entity's encoded position / 4096.0 passed in):
//!   `int i = Math.min(entityRange, playerRange); d.x >= (double) -i && d.x <= (double) i && d.z >= (double) -i && d.z <= (double) i`
//! `playerRange` is the int Java computed for that player (view distance × 16, or (view distance − 1) × 16).
//! The rest of Java's condition (`broadcastToPlayer`, chunk tracked) stays in Java and runs only where the bit is set,
//! which is exactly when Java's `&&` would have reached it.

pub const CIRCLE: i32 = 0;
pub const SQUARE: i32 = 1;

/// One side of the sweep (players or entities): x, z and the int range, SoA.
#[derive(Clone, Copy)]
pub struct Side<'a> {
    pub x: &'a [f64],
    pub z: &'a [f64],
    pub range: &'a [i32],
}

impl<'a> Side<'a> {
    pub fn len(&self) -> usize {
        self.x.len()
    }
    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }
    /// # Safety
    /// `base` holds `stride` f64 x, then `stride` f64 z, then `stride` i32 ranges; first `n` of each readable.
    pub unsafe fn from_raw(base: *const u8, n: usize, stride: usize) -> Self {
        unsafe {
            Side {
                x: std::slice::from_raw_parts(base as *const f64, n),
                z: std::slice::from_raw_parts((base as *const f64).add(stride), n),
                range: std::slice::from_raw_parts(base.add(16 * stride) as *const i32, n),
            }
        }
    }
}

pub fn words(e: usize) -> usize {
    e.div_ceil(64)
}

#[inline(always)]
pub fn pair(shape: i32, px: f64, pz: f64, pr: i32, ex: f64, ez: f64, er: i32) -> bool {
    let dx = px - ex;
    let dz = pz - ez;
    let i = er.min(pr);
    if shape == CIRCLE {
        let r = i as f64;
        dx * dx + dz * dz <= r * r
    } else {
        let lo = i.wrapping_neg() as f64;
        let hi = i as f64;
        dx >= lo && dx <= hi && dz >= lo && dz <= hi
    }
}

/// Parity reference. `out` has `players.len() * words(entities.len())` words: the in-range bits, ORed with `seen`
/// (same layout) when given; returns the number of set bits.
pub fn sweep_reference(shape: i32, players: Side, entities: Side, seen: Option<&[u64]>, out: &mut [u64]) -> u64 {
    let w = words(entities.len());
    let mut total = 0;
    for p in 0..players.len() {
        let row = &mut out[p * w..(p + 1) * w];
        match seen {
            Some(s) => row.copy_from_slice(&s[p * w..(p + 1) * w]),
            None => row.fill(0),
        }
        for e in 0..entities.len() {
            if pair(shape, players.x[p], players.z[p], players.range[p], entities.x[e], entities.z[e], entities.range[e]) {
                row[e / 64] |= 1 << (e % 64);
            }
        }
        total += row.iter().map(|x| x.count_ones() as u64).sum::<u64>();
    }
    total
}

/// Reusable scratch (squared entity ranges). Grows to the largest batch, then never allocates.
#[derive(Default)]
pub struct Scratch {
    r2: Vec<f64>,
}

pub fn sweep(shape: i32, players: Side, entities: Side, seen: Option<&[u64]>, out: &mut [u64], scratch: &mut Scratch) -> u64 {
    sweep_with(crate::cpu::use_avx2(), shape, players, entities, seen, out, scratch)
}

/// `avx2 = false` runs the scalar reference (also the fallback on CPUs without AVX2).
pub fn sweep_with(avx2: bool, shape: i32, players: Side, entities: Side, seen: Option<&[u64]>, out: &mut [u64], scratch: &mut Scratch) -> u64 {
    #[cfg(target_arch = "x86_64")]
    if avx2 {
        return unsafe { avx::sweep(shape, players, entities, seen, out, scratch) };
    }
    let _ = (scratch, avx2);
    sweep_reference(shape, players, entities, seen, out)
}

#[cfg(target_arch = "x86_64")]
mod avx {
    use super::*;
    use std::arch::x86_64::*;

    /// Entities per tile: x, z and r² of 1,024 entities is 24 KB, so a tile stays in L1 while every player
    /// sweeps it (the whole array would spill L2 above ~10k entities and be re-read from L3 per player).
    const TILE: usize = 1024;

    #[target_feature(enable = "avx2")]
    pub unsafe fn sweep(shape: i32, players: Side, entities: Side, seen: Option<&[u64]>, out: &mut [u64], scratch: &mut Scratch) -> u64 {
        let ne = entities.len();
        let w = words(ne);
        // For non-negative ranges, (double) min(a, b) squared == min(fl(a*a), fl(b*b)) (squaring and rounding are
        // both monotonic), so the per-pair int min, convert and multiply become one min_pd on precomputed squares.
        // Precomputing pays only when several players reuse it; with one player per call (ChunkMap.move) it would cost
        // as much as the sweep, so small batches take the per-pair min/convert/multiply path (same result).
        let nonneg = players.len() >= 4 && entities.range.iter().all(|&r| r >= 0) && players.range.iter().all(|&r| r >= 0);
        if shape == CIRCLE && nonneg {
            scratch.r2.clear();
            scratch.r2.extend(entities.range.iter().map(|&r| (r as f64) * (r as f64)));
        }
        match seen {
            Some(s) => out[..players.len() * w].copy_from_slice(&s[..players.len() * w]),
            None => out[..players.len() * w].fill(0),
        }
        let mut t = 0;
        while t < ne {
            let te = (t + TILE).min(ne);
            for p in 0..players.len() {
                let row = &mut out[p * w..(p + 1) * w];
                unsafe {
                    match (shape == CIRCLE, nonneg) {
                        (true, true) => tile::<0>(players, p, entities, &scratch.r2, t, te, row),
                        (true, false) => tile::<1>(players, p, entities, &scratch.r2, t, te, row),
                        _ => tile::<2>(players, p, entities, &scratch.r2, t, te, row),
                    }
                }
            }
            t = te;
        }
        out[..players.len() * w].iter().map(|x| x.count_ones() as u64).sum()
    }

    /// Entities `t..te` (t a multiple of 64) for one player. MODE 0: circle with precomputed r², 1: circle with
    /// per-pair int min (small batches or negative ranges), 2: square.
    #[inline(always)]
    unsafe fn tile<const MODE: u8>(players: Side, p: usize, entities: Side, r2: &[f64], t: usize, te: usize, row: &mut [u64]) {
        let (px, pz, pr) = (players.x[p], players.z[p], players.range[p]);
        let (ex, ez, er, er2) = (entities.x.as_ptr(), entities.z.as_ptr(), entities.range.as_ptr(), r2.as_ptr());
        unsafe {
            let (pxv, pzv, prv) = (_mm256_set1_pd(px), _mm256_set1_pd(pz), _mm_set1_epi32(pr));
            let pr2 = _mm256_set1_pd((pr as f64) * (pr as f64));
            let lanes4 = |i: usize| -> u64 {
                let dx = _mm256_sub_pd(pxv, _mm256_loadu_pd(ex.add(i)));
                let dz = _mm256_sub_pd(pzv, _mm256_loadu_pd(ez.add(i)));
                let m = if MODE == 2 {
                    let ri = _mm_min_epi32(_mm_loadu_si128(er.add(i) as *const __m128i), prv);
                    let hi = _mm256_cvtepi32_pd(ri);
                    let lo = _mm256_cvtepi32_pd(_mm_sub_epi32(_mm_setzero_si128(), ri));
                    let a = _mm256_and_pd(_mm256_cmp_pd::<_CMP_GE_OQ>(dx, lo), _mm256_cmp_pd::<_CMP_LE_OQ>(dx, hi));
                    let b = _mm256_and_pd(_mm256_cmp_pd::<_CMP_GE_OQ>(dz, lo), _mm256_cmp_pd::<_CMP_LE_OQ>(dz, hi));
                    _mm256_and_pd(a, b)
                } else {
                    let rr = if MODE == 0 {
                        _mm256_min_pd(_mm256_loadu_pd(er2.add(i)), pr2)
                    } else {
                        let r = _mm256_cvtepi32_pd(_mm_min_epi32(_mm_loadu_si128(er.add(i) as *const __m128i), prv));
                        _mm256_mul_pd(r, r)
                    };
                    // separate multiplies then the add, in Java's order: (dx*dx) + (dz*dz); never FMA
                    let d1 = _mm256_add_pd(_mm256_mul_pd(dx, dx), _mm256_mul_pd(dz, dz));
                    _mm256_cmp_pd::<_CMP_LE_OQ>(d1, rr)
                };
                _mm256_movemask_pd(m) as u64
            };
            let mut i = t;
            // whole words: 16 groups of 4 accumulate in a register, one store per 64 entities
            while i + 64 <= te {
                let mut word = 0u64;
                for k in 0..16 {
                    word |= lanes4(i + 4 * k) << (4 * k);
                }
                *row.get_unchecked_mut(i >> 6) |= word;
                i += 64;
            }
            let mut word = 0u64;
            while i + 4 <= te {
                word |= lanes4(i) << (i & 63);
                i += 4;
            }
            while i < te {
                if pair(if MODE == 2 { SQUARE } else { CIRCLE }, px, pz, pr, entities.x[i], entities.z[i], entities.range[i]) {
                    word |= 1 << (i & 63);
                }
                i += 1;
            }
            if te & 63 != 0 {
                *row.get_unchecked_mut(te >> 6) |= word;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn f(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    const SPECIAL: [f64; 8] = [0.0, -0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300, 3.0e7];
    const RANGES: [i32; 8] = [0, 1, 48, 80, 160, i32::MAX, i32::MIN, -5];

    fn make(r: &mut Rng, n: usize, weird: f64) -> (Vec<f64>, Vec<f64>, Vec<i32>) {
        let (mut x, mut z, mut g) = (vec![], vec![], vec![]);
        for _ in 0..n {
            let mut a = (r.f() - 0.5) * 600.0;
            let mut b = (r.f() - 0.5) * 600.0;
            if r.next() % 4 == 0 {
                a = a.round();
                b = b.round();
            }
            let mut c = [48, 64, 80, 128, 160, 10 * 16][(r.next() % 6) as usize];
            if r.f() < weird {
                match r.next() % 3 {
                    0 => a = SPECIAL[(r.next() % 8) as usize],
                    1 => b = SPECIAL[(r.next() % 8) as usize],
                    _ => c = RANGES[(r.next() % 8) as usize],
                }
            }
            x.push(a);
            z.push(b);
            g.push(c);
        }
        (x, z, g)
    }

    #[test]
    fn parity_random_and_edges() {
        let mut r = Rng(99);
        let mut scratch = Scratch::default();
        for round in 0..40 {
            let (np, ne) = ([1, 3, 17, 100][round % 4], [0, 1, 5, 63, 64, 65, 1000, 4099][round % 8]);
            let weird = if round % 2 == 0 { 0.1 } else { 0.0 };
            let p = make(&mut r, np, weird);
            let e = make(&mut r, ne, weird);
            let (ps, es) = (Side { x: &p.0, z: &p.1, range: &p.2 }, Side { x: &e.0, z: &e.1, range: &e.2 });
            for shape in [CIRCLE, SQUARE] {
                // seen mask: sparse random bits, only on real entity slots (tail bits of the last word stay 0)
                let seen: Vec<u64> = (0..np * words(ne))
                    .map(|k| {
                        let valid = if (k % words(ne)) == words(ne) - 1 && ne % 64 != 0 { (1u64 << (ne % 64)) - 1 } else { !0 };
                        r.next() & r.next() & r.next() & valid
                    })
                    .collect();
                for s in [None, Some(seen.as_slice())] {
                    let mut want = vec![0; np * words(ne)];
                    let wt = sweep_reference(shape, ps, es, s, &mut want);
                    let mut got = vec![!0; np * words(ne)];
                    let gt = sweep_with(std::arch::is_x86_feature_detected!("avx2"), shape, ps, es, s, &mut got, &mut scratch);
                    assert_eq!((gt, &got), (wt, &want), "round {round} shape {shape} seen {}", s.is_some());
                }
            }
        }
    }

    #[test]
    fn boundary_is_inclusive() {
        // entity exactly at range: Java's <= keeps it
        let (px, pz, pr) = (vec![0.0], vec![0.0], vec![48]);
        let (ex, ez, er) = (vec![48.0, 48.00000000000001, -0.0, 0.0, 47.0], vec![0.0, 0.0, -48.0, 48.5, 47.0], vec![100; 5]);
        let ps = Side { x: &px, z: &pz, range: &pr };
        let es = Side { x: &ex, z: &ez, range: &er };
        let mut got = vec![0u64; 1];
        sweep(CIRCLE, ps, es, None, &mut got, &mut Scratch::default());
        assert_eq!(got[0], 0b00101);
        sweep(SQUARE, ps, es, None, &mut got, &mut Scratch::default());
        assert_eq!(got[0], 0b10101);
    }
}
