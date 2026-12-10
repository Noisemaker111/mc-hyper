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

/// Parity reference. `out` has `players.len() * words(entities.len())` words; returns the number of set bits.
pub fn sweep_reference(shape: i32, players: Side, entities: Side, out: &mut [u64]) -> u64 {
    let w = words(entities.len());
    let mut total = 0;
    for p in 0..players.len() {
        let row = &mut out[p * w..(p + 1) * w];
        row.fill(0);
        for e in 0..entities.len() {
            if pair(shape, players.x[p], players.z[p], players.range[p], entities.x[e], entities.z[e], entities.range[e]) {
                row[e / 64] |= 1 << (e % 64);
                total += 1;
            }
        }
    }
    total
}

/// Reusable scratch (squared entity ranges). Grows to the largest batch, then never allocates.
#[derive(Default)]
pub struct Scratch {
    r2: Vec<f64>,
}

pub fn sweep(shape: i32, players: Side, entities: Side, out: &mut [u64], scratch: &mut Scratch) -> u64 {
    sweep_with(crate::cpu::use_avx2(), shape, players, entities, out, scratch)
}

/// `avx2 = false` runs the scalar reference (also the fallback on CPUs without AVX2).
pub fn sweep_with(avx2: bool, shape: i32, players: Side, entities: Side, out: &mut [u64], scratch: &mut Scratch) -> u64 {
    #[cfg(target_arch = "x86_64")]
    if avx2 {
        return unsafe { avx::sweep(shape, players, entities, out, scratch) };
    }
    let _ = (scratch, avx2);
    sweep_reference(shape, players, entities, out)
}

#[cfg(target_arch = "x86_64")]
mod avx {
    use super::*;
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx2")]
    pub unsafe fn sweep(shape: i32, players: Side, entities: Side, out: &mut [u64], scratch: &mut Scratch) -> u64 {
        let ne = entities.len();
        let w = words(ne);
        let full = ne & !3;
        // For non-negative ranges, (double) min(a, b) squared == min(fl(a*a), fl(b*b)) (squaring is monotonic and
        // rounding is monotonic), so the per-pair int min, convert and multiply become one min_pd.
        let nonneg = entities.range.iter().all(|&r| r >= 0) && players.range.iter().all(|&r| r >= 0);
        let pre = shape == CIRCLE && nonneg;
        if pre {
            scratch.r2.clear();
            scratch.r2.extend(entities.range.iter().map(|&r| (r as f64) * (r as f64)));
        }
        let (ex, ez, er, er2) = (entities.x.as_ptr(), entities.z.as_ptr(), entities.range.as_ptr(), scratch.r2.as_ptr());
        let mut total = 0u64;
        for p in 0..players.len() {
            let (px, pz, pr) = (players.x[p], players.z[p], players.range[p]);
            let row = &mut out[p * w..(p + 1) * w];
            row.fill(0);
            let (pxv, pzv, prv) = (_mm256_set1_pd(px), _mm256_set1_pd(pz), _mm_set1_epi32(pr));
            let pr2 = _mm256_set1_pd((pr as f64) * (pr as f64));
            let mut i = 0;
            while i < full {
                let m = unsafe {
                    let dx = _mm256_sub_pd(pxv, _mm256_loadu_pd(ex.add(i)));
                    let dz = _mm256_sub_pd(pzv, _mm256_loadu_pd(ez.add(i)));
                    if shape == CIRCLE {
                        let r2 = if pre {
                            _mm256_min_pd(_mm256_loadu_pd(er2.add(i)), pr2)
                        } else {
                            let r = _mm256_cvtepi32_pd(_mm_min_epi32(_mm_loadu_si128(er.add(i) as *const __m128i), prv));
                            _mm256_mul_pd(r, r)
                        };
                        // separate multiplies and add, in Java's order: (dx*dx) + (dz*dz); never FMA
                        let d1 = _mm256_add_pd(_mm256_mul_pd(dx, dx), _mm256_mul_pd(dz, dz));
                        _mm256_movemask_pd(_mm256_cmp_pd::<_CMP_LE_OQ>(d1, r2))
                    } else {
                        let ri = _mm_min_epi32(_mm_loadu_si128(er.add(i) as *const __m128i), prv);
                        let hi = _mm256_cvtepi32_pd(ri);
                        let lo = _mm256_cvtepi32_pd(_mm_sub_epi32(_mm_setzero_si128(), ri));
                        let a = _mm256_and_pd(_mm256_cmp_pd::<_CMP_GE_OQ>(dx, lo), _mm256_cmp_pd::<_CMP_LE_OQ>(dx, hi));
                        let b = _mm256_and_pd(_mm256_cmp_pd::<_CMP_GE_OQ>(dz, lo), _mm256_cmp_pd::<_CMP_LE_OQ>(dz, hi));
                        _mm256_movemask_pd(_mm256_and_pd(a, b))
                    }
                } as u64;
                unsafe { *row.get_unchecked_mut(i >> 6) |= m << (i & 63) };
                i += 4;
            }
            while i < ne {
                if pair(shape, px, pz, pr, entities.x[i], entities.z[i], entities.range[i]) {
                    row[i >> 6] |= 1 << (i & 63);
                }
                i += 1;
            }
            for &word in row.iter() {
                total += word.count_ones() as u64;
            }
        }
        total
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
                let mut want = vec![0; np * words(ne)];
                let wt = sweep_reference(shape, ps, es, &mut want);
                let mut got = vec![!0; np * words(ne)];
                let gt = sweep_with(std::arch::is_x86_feature_detected!("avx2"), shape, ps, es, &mut got, &mut scratch);
                assert_eq!((gt, &got), (wt, &want), "round {round} shape {shape}");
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
        sweep(CIRCLE, ps, es, &mut got, &mut Scratch::default());
        assert_eq!(got[0], 0b00101);
        sweep(SQUARE, ps, es, &mut got, &mut Scratch::default());
        assert_eq!(got[0], 0b10101);
    }
}
