//! MC Hyper native library (`libmchyper.so`). Contract: `docs/bridge.md`.
//! `ffi` holds the plain C ABI (`mchyper_*`, for FFM downcalls on Java 22+); `jni` wraps it for
//! `mchyper.bridge.Native` on every Java from 8 up. Neither may panic: the release profile aborts on panic,
//! which would take the server down, so every entry point validates its arguments and returns an error code.

pub mod aabb;
pub mod cpu;
pub mod deflate;
pub mod ffi;
pub mod jni;
pub mod track;

/// Bumped on any change to a symbol, signature, layout or meaning in `docs/bridge.md`.
pub const ABI_VERSION: i32 = 1;

/// Per-thread kernel scratch behind one `long` handle.
#[derive(Default)]
pub struct KernelCtx {
    pub aabb: aabb::Ctx,
    pub track: track::Scratch,
}
