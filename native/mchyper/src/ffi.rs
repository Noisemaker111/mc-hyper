//! Plain C ABI. Every function here is also what the JNI wrappers call, so FFM and JNI share one code path.
//! Pointers are raw native addresses from `mchyper_alloc_aligned` / direct buffers; the caller guarantees
//! they are valid for the sizes given (like `sun.misc.Unsafe`). Counts and strides are checked here.

use crate::{aabb, cpu, deflate, track, KernelCtx, ABI_VERSION};
use std::alloc::{alloc_zeroed, dealloc, Layout};

pub const ERR_ARGS: i32 = -3;
const ALIGN: usize = 64;

#[unsafe(no_mangle)]
pub extern "C" fn mchyper_abi_version() -> i32 {
    ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn mchyper_cpu_features() -> i32 {
    cpu::features() as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn mchyper_force_scalar(on: i32) {
    cpu::force_scalar(on != 0);
}

/// 64-byte-aligned, zeroed native memory; null on failure. The size lives in a header line before the pointer.
#[unsafe(no_mangle)]
pub extern "C" fn mchyper_alloc_aligned(bytes: i64) -> *mut u8 {
    if bytes < 0 || bytes as u64 > (isize::MAX as u64) - ALIGN as u64 {
        return std::ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(bytes as usize + ALIGN, ALIGN) else {
        return std::ptr::null_mut();
    };
    unsafe {
        let base = alloc_zeroed(layout);
        if base.is_null() {
            return base;
        }
        (base as *mut u64).write(bytes as u64);
        base.add(ALIGN)
    }
}

/// # Safety
/// `p` must be null or a pointer returned by `mchyper_alloc_aligned`, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mchyper_free_aligned(p: *mut u8) {
    if p.is_null() {
        return;
    }
    unsafe {
        let base = p.sub(ALIGN);
        let bytes = (base as *const u64).read() as usize;
        dealloc(base, Layout::from_size_align_unchecked(bytes + ALIGN, ALIGN));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn mchyper_compressor_new(level: i32) -> *mut libdeflate_sys::libdeflate_compressor {
    deflate::Compressor::new(level).map_or(std::ptr::null_mut(), |c| c.into_raw())
}

/// # Safety
/// `c` is null or from `mchyper_compressor_new`, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mchyper_compressor_free(c: *mut libdeflate_sys::libdeflate_compressor) {
    if !c.is_null() {
        drop(std::mem::ManuallyDrop::into_inner(unsafe { deflate::Compressor::borrow_raw(c) }));
    }
}

/// # Safety
/// `c` is from `mchyper_compressor_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mchyper_compress_bound(c: *mut libdeflate_sys::libdeflate_compressor, format: i32, len: i32) -> i32 {
    if c.is_null() || len < 0 || !(0..=2).contains(&format) {
        return ERR_ARGS;
    }
    let b = unsafe { deflate::Compressor::borrow_raw(c) }.bound(format, len as usize);
    b.min(i32::MAX as usize) as i32
}

/// Bytes written; 0 if it did not fit; `ERR_ARGS` on bad arguments.
///
/// # Safety
/// `c` from `mchyper_compressor_new` and used by one thread at a time; `src`/`dst` valid for the lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mchyper_compress(
    c: *mut libdeflate_sys::libdeflate_compressor,
    format: i32,
    src: *const u8,
    src_len: i32,
    dst: *mut u8,
    dst_cap: i32,
) -> i32 {
    if c.is_null() || src_len < 0 || dst_cap < 0 || (src.is_null() && src_len > 0) || (dst.is_null() && dst_cap > 0) || !(0..=2).contains(&format) {
        return ERR_ARGS;
    }
    let mut cc = unsafe { deflate::Compressor::borrow_raw(c) };
    unsafe { cc.compress(format, src, src_len as usize, dst, dst_cap as usize) as i32 }
}

#[unsafe(no_mangle)]
pub extern "C" fn mchyper_decompressor_new() -> *mut libdeflate_sys::libdeflate_decompressor {
    deflate::Decompressor::new().map_or(std::ptr::null_mut(), |d| d.into_raw())
}

/// # Safety
/// `d` is null or from `mchyper_decompressor_new`, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mchyper_decompressor_free(d: *mut libdeflate_sys::libdeflate_decompressor) {
    if !d.is_null() {
        drop(std::mem::ManuallyDrop::into_inner(unsafe { deflate::Decompressor::borrow_raw(d) }));
    }
}

/// Bytes written (>= 0), -1 bad data, -2 output too small, -3 bad arguments.
///
/// # Safety
/// `d` from `mchyper_decompressor_new`, one thread at a time; `src`/`dst` valid for the lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mchyper_decompress(
    d: *mut libdeflate_sys::libdeflate_decompressor,
    format: i32,
    src: *const u8,
    src_len: i32,
    dst: *mut u8,
    dst_cap: i32,
) -> i32 {
    if d.is_null() || src_len < 0 || dst_cap < 0 || (src.is_null() && src_len > 0) || (dst.is_null() && dst_cap > 0) || !(0..=2).contains(&format) {
        return ERR_ARGS;
    }
    let mut dd = unsafe { deflate::Decompressor::borrow_raw(d) };
    unsafe { dd.decompress(format, src, src_len as usize, dst, dst_cap as usize) as i32 }
}

#[unsafe(no_mangle)]
pub extern "C" fn mchyper_kernel_ctx_new() -> *mut KernelCtx {
    Box::into_raw(Box::default())
}

/// # Safety
/// `ctx` is null or from `mchyper_kernel_ctx_new`, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mchyper_kernel_ctx_free(ctx: *mut KernelCtx) {
    if !ctx.is_null() {
        drop(unsafe { Box::from_raw(ctx) });
    }
}

fn soa_ok(p: *const f64, n: i32, stride: i32) -> bool {
    n >= 0 && stride >= n && (n == 0 || !p.is_null()) && (stride as i64) * 12 <= i32::MAX as i64
}

/// Total hits (may exceed `cap`, in which case only `cap` indices were written: grow and call again),
/// or `ERR_ARGS`. `offsets` gets `m + 1` ints.
///
/// # Safety
/// Buffers valid as laid out in docs/bridge.md; `ctx` used by one thread at a time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mchyper_aabb_query(
    ctx: *mut KernelCtx,
    section_filter: i32,
    boxes: *const f64,
    n: i32,
    box_stride: i32,
    queries: *const f64,
    m: i32,
    query_stride: i32,
    offsets: *mut i32,
    indices: *mut i32,
    cap: i32,
) -> i32 {
    if ctx.is_null() || !(section_filter == 0 || section_filter == 1) || !soa_ok(boxes, n, box_stride) || !soa_ok(queries, m, query_stride) || offsets.is_null() || cap < 0 || (cap > 0 && indices.is_null()) {
        return ERR_ARGS;
    }
    unsafe {
        let b = aabb::Soa::from_raw(boxes, n as usize, box_stride as usize);
        let q = aabb::Soa::from_raw(queries, m as usize, query_stride as usize);
        let mut out = aabb::Out {
            offsets: std::slice::from_raw_parts_mut(offsets, m as usize + 1),
            indices: if cap == 0 { &mut [] } else { std::slice::from_raw_parts_mut(indices, cap as usize) },
            total: 0,
        };
        let sections = (section_filter == 1).then(|| {
            let bi = boxes.add(6 * box_stride as usize) as *const i32;
            let qi = queries.add(6 * query_stride as usize) as *const i32;
            aabb::Sections {
                boxes: std::array::from_fn(|k| std::slice::from_raw_parts(bi.add(k * box_stride as usize), n as usize)),
                queries: std::array::from_fn(|k| std::slice::from_raw_parts(qi.add(k * query_stride as usize), m as usize)),
            }
        });
        (*ctx).aabb.query(b, q, sections, &mut out);
        if out.total > i32::MAX as usize { ERR_ARGS } else { out.total as i32 }
    }
}

fn side_ok(p: *const u8, n: i32, stride: i32) -> bool {
    n >= 0 && stride >= n && (n == 0 || !p.is_null())
}

/// Number of set bits, or `ERR_ARGS`. `out` gets `p * ceil(e / 64)` u64 words, row per player: the in-range bits ORed
/// with `seen` (same layout; null = none). `seen` must not overlap `out`.
///
/// # Safety
/// Buffers valid as laid out in docs/bridge.md; `ctx` used by one thread at a time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mchyper_track_xz(
    ctx: *mut KernelCtx,
    shape: i32,
    players: *const u8,
    p: i32,
    player_stride: i32,
    entities: *const u8,
    e: i32,
    entity_stride: i32,
    seen: *const u64,
    out: *mut u64,
) -> i64 {
    if ctx.is_null() || !(shape == track::CIRCLE || shape == track::SQUARE) || !side_ok(players, p, player_stride) || !side_ok(entities, e, entity_stride) {
        return ERR_ARGS as i64;
    }
    let words = track::words(e as usize) * p as usize;
    if words > 0 && out.is_null() {
        return ERR_ARGS as i64;
    }
    unsafe {
        let ps = track::Side::from_raw(players, p as usize, player_stride as usize);
        let es = track::Side::from_raw(entities, e as usize, entity_stride as usize);
        let o = if words == 0 { &mut [][..] } else { std::slice::from_raw_parts_mut(out, words) };
        if !seen.is_null() && words > 0 && (seen as usize) < (out as usize) + 8 * words && (out as usize) < (seen as usize) + 8 * words {
            return ERR_ARGS as i64;
        }
        let s = (!seen.is_null() && words > 0).then(|| std::slice::from_raw_parts(seen, words));
        track::sweep(shape, ps, es, s, o, &mut (*ctx).track) as i64
    }
}
