//! CPU feature detection, read once, plus the test knob that forces the scalar reference path.

use std::sync::atomic::{AtomicU32, Ordering};

pub const AVX2: u32 = 1;
pub const FMA: u32 = 2;
pub const BMI2: u32 = 4;
/// Set when the AVX2 kernels are the ones running (AVX2 present and scalar not forced).
pub const AVX2_ACTIVE: u32 = 0x100;

const UNKNOWN: u32 = u32::MAX;
static DETECTED: AtomicU32 = AtomicU32::new(UNKNOWN);
static FORCE_SCALAR: AtomicU32 = AtomicU32::new(UNKNOWN);

fn detected() -> u32 {
    let v = DETECTED.load(Ordering::Relaxed);
    if v != UNKNOWN {
        return v;
    }
    let mut f = 0;
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            f |= AVX2;
        }
        if std::arch::is_x86_feature_detected!("fma") {
            f |= FMA;
        }
        if std::arch::is_x86_feature_detected!("bmi2") {
            f |= BMI2;
        }
    }
    DETECTED.store(f, Ordering::Relaxed);
    f
}

fn forced_scalar() -> bool {
    let v = FORCE_SCALAR.load(Ordering::Relaxed);
    if v != UNKNOWN {
        return v != 0;
    }
    let on = std::env::var_os("MCHYPER_SCALAR").is_some_and(|s| s != "0" && !s.is_empty());
    FORCE_SCALAR.store(on as u32, Ordering::Relaxed);
    on
}

/// Force (or stop forcing) the scalar reference kernels. Used by parity tests to run both paths in one process.
pub fn force_scalar(on: bool) {
    FORCE_SCALAR.store(on as u32, Ordering::Relaxed);
}

/// True when the AVX2 kernels should run.
#[inline]
pub fn use_avx2() -> bool {
    detected() & AVX2 != 0 && !forced_scalar()
}

/// Bit mask reported to Java by `Native.cpuFeatures()`.
pub fn features() -> u32 {
    detected() | if use_avx2() { AVX2_ACTIVE } else { 0 }
}
