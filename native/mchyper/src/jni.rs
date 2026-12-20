//! JNI entry points for `mchyper.bridge.Native` (static natives, no overloads, so names are unmangled).
//! Each one is a thin call into `ffi`; the declarations Java compiles against are the code block in docs/bridge.md.

use crate::ffi::*;
use jni_sys::{jboolean, jbyteArray, jclass, jint, jlong, jobject, JNIEnv, JNI_ABORT};
use std::ffi::c_void;

type Env = *mut JNIEnv;

#[unsafe(no_mangle)]
pub extern "system" fn Java_mchyper_bridge_Native_abiVersion(_: Env, _: jclass) -> jint {
    mchyper_abi_version()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_mchyper_bridge_Native_cpuFeatures(_: Env, _: jclass) -> jint {
    mchyper_cpu_features()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_mchyper_bridge_Native_forceScalar(_: Env, _: jclass, on: jboolean) {
    mchyper_force_scalar(on as i32);
}

/// # Safety
/// Called by the JVM with a valid env.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_allocAligned(env: Env, _: jclass, bytes: jlong) -> jobject {
    let p = mchyper_alloc_aligned(bytes);
    if p.is_null() {
        return std::ptr::null_mut();
    }
    unsafe {
        let Some(f) = (**env).NewDirectByteBuffer else { return std::ptr::null_mut() };
        let buf = f(env, p as *mut c_void, bytes);
        if buf.is_null() {
            mchyper_free_aligned(p);
        }
        buf
    }
}

/// # Safety
/// Called by the JVM with a valid env; `buf` from `allocAligned`, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_freeAligned(env: Env, _: jclass, buf: jobject) {
    unsafe {
        let p = Java_mchyper_bridge_Native_address(env, std::ptr::null_mut(), buf);
        mchyper_free_aligned(p as *mut u8);
    }
}

/// # Safety
/// Called by the JVM with a valid env.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_address(env: Env, _: jclass, buf: jobject) -> jlong {
    if buf.is_null() {
        return 0;
    }
    unsafe {
        match (**env).GetDirectBufferAddress {
            Some(f) => f(env, buf) as jlong,
            None => 0,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_mchyper_bridge_Native_compressorNew(_: Env, _: jclass, level: jint) -> jlong {
    mchyper_compressor_new(level) as jlong
}

/// # Safety
/// See `mchyper_compressor_free`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_compressorFree(_: Env, _: jclass, c: jlong) {
    unsafe { mchyper_compressor_free(c as *mut _) }
}

/// # Safety
/// See `mchyper_compress_bound`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_compressBound(_: Env, _: jclass, c: jlong, format: jint, len: jint) -> jint {
    unsafe { mchyper_compress_bound(c as *mut _, format, len) }
}

/// # Safety
/// See `mchyper_compress`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_compress(
    _: Env,
    _: jclass,
    c: jlong,
    format: jint,
    src: jlong,
    src_len: jint,
    dst: jlong,
    dst_cap: jint,
) -> jint {
    unsafe { mchyper_compress(c as *mut _, format, src as *const u8, src_len, dst as *mut u8, dst_cap) }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_mchyper_bridge_Native_decompressorNew(_: Env, _: jclass) -> jlong {
    mchyper_decompressor_new() as jlong
}

/// # Safety
/// See `mchyper_decompressor_free`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_decompressorFree(_: Env, _: jclass, d: jlong) {
    unsafe { mchyper_decompressor_free(d as *mut _) }
}

/// # Safety
/// See `mchyper_decompress`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_decompress(
    _: Env,
    _: jclass,
    d: jlong,
    format: jint,
    src: jlong,
    src_len: jint,
    dst: jlong,
    dst_cap: jint,
) -> jint {
    unsafe { mchyper_decompress(d as *mut _, format, src as *const u8, src_len, dst as *mut u8, dst_cap) }
}

/// Pins two `byte[]` ranges (`(array, offset, len)`, bounds-checked) and runs `f` on their addresses.
unsafe fn with_arrays(
    env: Env,
    (src, so, sl): (jbyteArray, jint, jint),
    (dst, d_off, dc): (jbyteArray, jint, jint),
    f: impl FnOnce(*const u8, *mut u8) -> i32,
) -> i32 {
    unsafe {
        let e = &**env;
        let (Some(len), Some(get), Some(rel)) = (e.GetArrayLength, e.GetPrimitiveArrayCritical, e.ReleasePrimitiveArrayCritical) else {
            return ERR_ARGS;
        };
        if src.is_null() || dst.is_null() || so < 0 || sl < 0 || d_off < 0 || dc < 0 {
            return ERR_ARGS;
        }
        if so as i64 + sl as i64 > len(env, src) as i64 || d_off as i64 + dc as i64 > len(env, dst) as i64 {
            return ERR_ARGS;
        }
        let s = get(env, src, std::ptr::null_mut()) as *const u8;
        if s.is_null() {
            return ERR_ARGS;
        }
        let d = get(env, dst, std::ptr::null_mut()) as *mut u8;
        if d.is_null() {
            rel(env, src, s as *mut c_void, JNI_ABORT);
            return ERR_ARGS;
        }
        let r = f(s.add(so as usize), d.add(d_off as usize));
        rel(env, dst, d as *mut c_void, 0);
        rel(env, src, s as *mut c_void, JNI_ABORT);
        r
    }
}

/// # Safety
/// Called by the JVM with a valid env.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_compressArray(
    env: Env,
    _: jclass,
    c: jlong,
    format: jint,
    src: jbyteArray,
    src_off: jint,
    src_len: jint,
    dst: jbyteArray,
    dst_off: jint,
    dst_cap: jint,
) -> jint {
    unsafe { with_arrays(env, (src, src_off, src_len), (dst, dst_off, dst_cap), |s, d| mchyper_compress(c as *mut _, format, s, src_len, d, dst_cap)) }
}

/// # Safety
/// Called by the JVM with a valid env.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_decompressArray(
    env: Env,
    _: jclass,
    d: jlong,
    format: jint,
    src: jbyteArray,
    src_off: jint,
    src_len: jint,
    dst: jbyteArray,
    dst_off: jint,
    dst_cap: jint,
) -> jint {
    unsafe { with_arrays(env, (src, src_off, src_len), (dst, dst_off, dst_cap), |s, o| mchyper_decompress(d as *mut _, format, s, src_len, o, dst_cap)) }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_mchyper_bridge_Native_kernelContextNew(_: Env, _: jclass) -> jlong {
    mchyper_kernel_ctx_new() as jlong
}

/// # Safety
/// See `mchyper_kernel_ctx_free`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_kernelContextFree(_: Env, _: jclass, ctx: jlong) {
    unsafe { mchyper_kernel_ctx_free(ctx as *mut _) }
}

/// # Safety
/// See `mchyper_aabb_query`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_aabbQuery(
    _: Env,
    _: jclass,
    ctx: jlong,
    section_filter: jint,
    boxes: jlong,
    n: jint,
    box_stride: jint,
    queries: jlong,
    m: jint,
    query_stride: jint,
    offsets: jlong,
    indices: jlong,
    cap: jint,
) -> jint {
    unsafe {
        mchyper_aabb_query(ctx as *mut _, section_filter, boxes as *const f64, n, box_stride, queries as *const f64, m, query_stride, offsets as *mut i32, indices as *mut i32, cap)
    }
}

/// # Safety
/// See `mchyper_track_xz`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_mchyper_bridge_Native_trackXZ(
    _: Env,
    _: jclass,
    ctx: jlong,
    shape: jint,
    players: jlong,
    p: jint,
    player_stride: jint,
    entities: jlong,
    e: jint,
    entity_stride: jint,
    seen: jlong,
    out: jlong,
) -> jlong {
    unsafe { mchyper_track_xz(ctx as *mut _, shape, players as *const u8, p, player_stride, entities as *const u8, e, entity_stride, seen as *const u64, out as *mut u64) }
}
