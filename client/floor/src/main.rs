// Meshing CPU floor on real sections: occupancy bitmasks, branchless face culling, 4-corner AO, one packed u64 per visible face.
//   cargo run --release -- <sections.bin> [iterations]
// Prints JSON: sections, faces, ns per section, ns per face, bytes out vs Sodium's 80 B/quad and vanilla's 112 B/quad.
use std::collections::HashMap;
use std::time::Instant;

const N: usize = 16;
const P: usize = 18; // padded

struct World {
    sections: HashMap<(i32, i32, i32), Vec<u16>>, // (cx, sy, cz) -> 4096 ids, YZX
    opaque: Vec<u8>,
}

fn load(path: &str) -> World {
    let b = std::fs::read(path).expect("read sections file");
    assert_eq!(&b[0..4], b"SECT");
    let cols = u32::from_le_bytes(b[4..8].try_into().unwrap());
    let mut o = 8;
    let mut sections = HashMap::new();
    for _ in 0..cols {
        let cx = i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let cz = i32::from_le_bytes(b[o + 4..o + 8].try_into().unwrap());
        let n = u32::from_le_bytes(b[o + 8..o + 12].try_into().unwrap());
        o += 12;
        for _ in 0..n {
            let y = i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
            let ids: Vec<u16> = b[o + 5..o + 5 + 8192].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            o += 5 + 8192;
            sections.insert((cx, y, cz), ids);
        }
    }
    let n = u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
    let opaque = b[o + 4..o + 4 + n].to_vec();
    World { sections, opaque }
}

/// Padded occupancy: occ[y][z] bit (x+1) = opaque block at (x, y, z) relative to the section, borders from neighbours.
#[inline(always)]
fn occupancy(w: &World, key: (i32, i32, i32), occ: &mut [[u32; P]; P]) {
    let op = &w.opaque;
    *occ = [[0; P]; P];
    let get = |dx: i32, dy: i32, dz: i32| w.sections.get(&(key.0 + dx, key.1 + dy, key.2 + dz));
    let me = get(0, 0, 0).unwrap();
    for y in 0..N {
        for z in 0..N {
            let row = &me[(y * N + z) * N..(y * N + z) * N + N];
            let mut bits = 0u32;
            for x in 0..N {
                bits |= (op[row[x] as usize] as u32) << (x + 1);
            }
            occ[y + 1][z + 1] = bits;
        }
    }
    // Six neighbour faces (missing neighbour = air, so its faces show).
    if let Some(s) = get(0, -1, 0) {
        for z in 0..N { let mut b = 0; for x in 0..N { b |= (op[s[(15 * N + z) * N + x] as usize] as u32) << (x + 1); } occ[0][z + 1] = b; }
    }
    if let Some(s) = get(0, 1, 0) {
        for z in 0..N { let mut b = 0; for x in 0..N { b |= (op[s[z * N + x] as usize] as u32) << (x + 1); } occ[17][z + 1] = b; }
    }
    if let Some(s) = get(0, 0, -1) {
        for y in 0..N { let mut b = 0; for x in 0..N { b |= (op[s[(y * N + 15) * N + x] as usize] as u32) << (x + 1); } occ[y + 1][0] = b; }
    }
    if let Some(s) = get(0, 0, 1) {
        for y in 0..N { let mut b = 0; for x in 0..N { b |= (op[s[(y * N) * N + x] as usize] as u32) << (x + 1); } occ[y + 1][17] = b; }
    }
    if let Some(s) = get(-1, 0, 0) {
        for y in 0..N { for z in 0..N { occ[y + 1][z + 1] |= op[s[(y * N + z) * N + 15] as usize] as u32; } }
    }
    if let Some(s) = get(1, 0, 0) {
        for y in 0..N { for z in 0..N { occ[y + 1][z + 1] |= (op[s[(y * N + z) * N] as usize] as u32) << 17; } }
    }
}

#[inline(always)]
fn bit(occ: &[[u32; P]; P], x: usize, y: usize, z: usize) -> u32 {
    (occ[y][z] >> x) & 1
}

/// Vanilla-style corner AO: 0..3 per corner from two sides and the diagonal, 2 bits per corner.
#[inline(always)]
fn ao4(s: [u32; 8]) -> u64 {
    // s: neighbours around the face in the plane in front of it, clockwise from (-u,-v): 0=(-u,-v) 1=(0,-v) 2=(+u,-v) 3=(+u,0) 4=(+u,+v) 5=(0,+v) 6=(-u,+v) 7=(-u,0)
    let c = |a: u32, d: u32, b: u32| -> u64 { if a & b == 1 { 0 } else { 3 - (a + d + b) as u64 } };
    c(s[7], s[0], s[1]) | c(s[1], s[2], s[3]) << 2 | c(s[3], s[4], s[5]) << 4 | c(s[5], s[6], s[7]) << 6
}

/// Meshes one section: returns faces written. Quad = x4 y4 z4 face3 ao8 id16 (+ spare bits for light/texture variant).
fn mesh(w: &World, key: (i32, i32, i32), occ: &mut [[u32; P]; P], out: &mut Vec<u64>) -> usize {
    occupancy(w, key, occ);
    let ids = w.sections.get(&key).unwrap();
    let start = out.len();
    const INNER: u32 = 0x1FFFE;
    for y in 1..=N {
        for z in 1..=N {
            let row = occ[y][z];
            if row == 0 {
                continue;
            }
            let masks = [
                row & !(row >> 1) & INNER,          // +X: next x is open
                row & !(row << 1) & INNER,          // -X
                row & !occ[y + 1][z] & INNER,       // +Y
                row & !occ[y - 1][z] & INNER,       // -Y
                row & !occ[y][z + 1] & INNER,       // +Z
                row & !occ[y][z - 1] & INNER,       // -Z
            ];
            for (f, &m0) in masks.iter().enumerate() {
                let mut m = m0;
                while m != 0 {
                    let x = m.trailing_zeros() as usize;
                    m &= m - 1;
                    // Plane in front of the face and the 8 neighbours around it.
                    let s = match f {
                        0 | 1 => { let px = if f == 0 { x + 1 } else { x - 1 };
                            [bit(occ, px, y - 1, z - 1), bit(occ, px, y - 1, z), bit(occ, px, y - 1, z + 1), bit(occ, px, y, z + 1),
                             bit(occ, px, y + 1, z + 1), bit(occ, px, y + 1, z), bit(occ, px, y + 1, z - 1), bit(occ, px, y, z - 1)] }
                        2 | 3 => { let py = if f == 2 { y + 1 } else { y - 1 };
                            [bit(occ, x - 1, py, z - 1), bit(occ, x, py, z - 1), bit(occ, x + 1, py, z - 1), bit(occ, x + 1, py, z),
                             bit(occ, x + 1, py, z + 1), bit(occ, x, py, z + 1), bit(occ, x - 1, py, z + 1), bit(occ, x - 1, py, z)] }
                        _ => { let pz = if f == 4 { z + 1 } else { z - 1 };
                            [bit(occ, x - 1, y - 1, pz), bit(occ, x, y - 1, pz), bit(occ, x + 1, y - 1, pz), bit(occ, x + 1, y, pz),
                             bit(occ, x + 1, y + 1, pz), bit(occ, x, y + 1, pz), bit(occ, x - 1, y + 1, pz), bit(occ, x - 1, y, pz)] }
                    };
                    let id = ids[((y - 1) * N + (z - 1)) * N + (x - 1)] as u64;
                    out.push(((x - 1) as u64) | ((y - 1) as u64) << 4 | ((z - 1) as u64) << 8 | (f as u64) << 12 | ao4(s) << 15 | id << 23);
                }
            }
        }
    }
    out.len() - start
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let w = load(&args[1]);
    let iters: usize = args.get(2).map(|s| s.parse().unwrap()).unwrap_or(20);
    let mut keys: Vec<_> = w.sections.iter().filter(|(_, v)| v.iter().any(|&i| w.opaque[i as usize] != 0)).map(|(k, _)| *k).collect();
    keys.sort();
    let mut occ = [[0u32; P]; P];
    let mut out: Vec<u64> = Vec::with_capacity(4 << 20);
    let mut faces = 0;
    for &k in &keys {
        faces += mesh(&w, k, &mut occ, &mut out);
    }
    let mut best = f64::MAX;
    let mut cull_best = f64::MAX;
    let mut checksum = 0u64;
    for _ in 0..iters {
        out.clear();
        let t = Instant::now();
        for &k in &keys {
            mesh(&w, k, &mut occ, &mut out);
        }
        best = best.min(t.elapsed().as_secs_f64());
        checksum = checksum.wrapping_add(out.iter().fold(0u64, |a, &q| a.wrapping_mul(31).wrapping_add(q)));
        let t = Instant::now();
        let mut n = 0u32;
        for &k in &keys {
            occupancy(&w, k, &mut occ);
            n = n.wrapping_add(occ[8][8]);
        }
        cull_best = cull_best.min(t.elapsed().as_secs_f64());
        checksum = checksum.wrapping_add(n as u64);
    }
    let ns_sec = best * 1e9 / keys.len() as f64;
    println!(
        "{{\"file\":{:?},\"sections\":{},\"faces\":{},\"facesPerSection\":{:.1},\"nsPerSection\":{:.0},\"nsPerFace\":{:.2},\"occupancyNsPerSection\":{:.0},\"msAllSections1Core\":{:.2},\"bytesPacked\":{},\"bytesSodium80\":{},\"bytesVanilla112\":{},\"checksum\":{}}}",
        args[1], keys.len(), faces, faces as f64 / keys.len() as f64, ns_sec, best * 1e9 / faces as f64,
        cull_best * 1e9 / keys.len() as f64, best * 1e3, faces * 8, faces * 80, faces * 112, checksum
    );
}
