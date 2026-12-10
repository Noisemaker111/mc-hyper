//! Whole-buffer deflate/inflate through libdeflate (static, with its own AVX2/BMI2 dispatch).
//! Formats: 0 raw deflate, 1 zlib (what `java.util.zip.Deflater` writes by default), 2 gzip.
//! Compressed bytes differ from zlib's; decompressed bytes are identical (tested against the JDK's Inflater).

use libdeflate_sys as ld;
use std::ffi::c_void;

pub const RAW: i32 = 0;
pub const ZLIB: i32 = 1;
pub const GZIP: i32 = 2;

/// Decompression result codes shared with Java.
pub const ERR_BAD_DATA: i32 = -1;
pub const ERR_SHORT_OUTPUT: i32 = -2;
pub const ERR_ARGS: i32 = -3;

pub struct Compressor(*mut ld::libdeflate_compressor);
pub struct Decompressor(*mut ld::libdeflate_decompressor);

impl Compressor {
    /// libdeflate levels 0..=12; 1..=9 track zlib's speed/ratio steps, 6 is `Deflater`'s default.
    pub fn new(level: i32) -> Option<Self> {
        if !(0..=12).contains(&level) {
            return None;
        }
        let p = unsafe { ld::libdeflate_alloc_compressor(level) };
        (!p.is_null()).then_some(Self(p))
    }

    pub fn bound(&self, format: i32, len: usize) -> usize {
        unsafe {
            match format {
                RAW => ld::libdeflate_deflate_compress_bound(self.0, len),
                ZLIB => ld::libdeflate_zlib_compress_bound(self.0, len),
                GZIP => ld::libdeflate_gzip_compress_bound(self.0, len),
                _ => 0,
            }
        }
    }

    /// Bytes written, or 0 when the output did not fit (or the format is unknown).
    ///
    /// # Safety
    /// `src` must be readable for `src_len` bytes and `dst` writable for `dst_cap` bytes.
    pub unsafe fn compress(&mut self, format: i32, src: *const u8, src_len: usize, dst: *mut u8, dst_cap: usize) -> usize {
        let (s, d) = (src as *const c_void, dst as *mut c_void);
        unsafe {
            match format {
                RAW => ld::libdeflate_deflate_compress(self.0, s, src_len, d, dst_cap),
                ZLIB => ld::libdeflate_zlib_compress(self.0, s, src_len, d, dst_cap),
                GZIP => ld::libdeflate_gzip_compress(self.0, s, src_len, d, dst_cap),
                _ => 0,
            }
        }
    }

    pub fn into_raw(self) -> *mut ld::libdeflate_compressor {
        let p = self.0;
        std::mem::forget(self);
        p
    }

    /// # Safety
    /// `p` must come from `into_raw` and not be used again by the caller while this value lives.
    pub unsafe fn borrow_raw<'a>(p: *mut ld::libdeflate_compressor) -> std::mem::ManuallyDrop<Self> {
        std::mem::ManuallyDrop::new(Self(p))
    }
}

impl Drop for Compressor {
    fn drop(&mut self) {
        unsafe { ld::libdeflate_free_compressor(self.0) }
    }
}

impl Decompressor {
    pub fn new() -> Option<Self> {
        let p = unsafe { ld::libdeflate_alloc_decompressor() };
        (!p.is_null()).then_some(Self(p))
    }

    /// Bytes written (>= 0), or `ERR_BAD_DATA` / `ERR_SHORT_OUTPUT` / `ERR_ARGS`.
    ///
    /// # Safety
    /// `src` must be readable for `src_len` bytes and `dst` writable for `dst_cap` bytes.
    pub unsafe fn decompress(&mut self, format: i32, src: *const u8, src_len: usize, dst: *mut u8, dst_cap: usize) -> i64 {
        let (s, d) = (src as *const c_void, dst as *mut c_void);
        let mut out = 0usize;
        let r = unsafe {
            match format {
                RAW => ld::libdeflate_deflate_decompress(self.0, s, src_len, d, dst_cap, &mut out),
                ZLIB => ld::libdeflate_zlib_decompress(self.0, s, src_len, d, dst_cap, &mut out),
                GZIP => ld::libdeflate_gzip_decompress(self.0, s, src_len, d, dst_cap, &mut out),
                _ => return ERR_ARGS as i64,
            }
        };
        match r {
            ld::libdeflate_result_LIBDEFLATE_SUCCESS => out as i64,
            ld::libdeflate_result_LIBDEFLATE_INSUFFICIENT_SPACE => ERR_SHORT_OUTPUT as i64,
            _ => ERR_BAD_DATA as i64,
        }
    }

    pub fn into_raw(self) -> *mut ld::libdeflate_decompressor {
        let p = self.0;
        std::mem::forget(self);
        p
    }

    /// # Safety
    /// `p` must come from `into_raw`.
    pub unsafe fn borrow_raw<'a>(p: *mut ld::libdeflate_decompressor) -> std::mem::ManuallyDrop<Self> {
        std::mem::ManuallyDrop::new(Self(p))
    }
}

impl Drop for Decompressor {
    fn drop(&mut self) {
        unsafe { ld::libdeflate_free_decompressor(self.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_formats_and_levels() {
        let mut data = Vec::new();
        let mut x = 0x9e3779b97f4a7c15u64;
        for i in 0..200_000u32 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            // mix of runs and noise, like palettes + packed longs
            data.push(if i % 7 < 4 { (i / 97) as u8 } else { x as u8 });
        }
        let mut d = Decompressor::new().unwrap();
        for level in [0, 1, 6, 9, 12] {
            let mut c = Compressor::new(level).unwrap();
            for format in [RAW, ZLIB, GZIP] {
                let mut out = vec![0u8; c.bound(format, data.len())];
                let n = unsafe { c.compress(format, data.as_ptr(), data.len(), out.as_mut_ptr(), out.len()) };
                assert!(n > 0);
                let mut back = vec![0u8; data.len()];
                let m = unsafe { d.decompress(format, out.as_ptr(), n, back.as_mut_ptr(), back.len()) };
                assert_eq!(m, data.len() as i64);
                assert_eq!(back, data);
                // one byte short must say so, never write past the end
                let m = unsafe { d.decompress(format, out.as_ptr(), n, back.as_mut_ptr(), back.len() - 1) };
                assert_eq!(m, ERR_SHORT_OUTPUT as i64);
                // truncated input is bad data, not a crash
                let m = unsafe { d.decompress(format, out.as_ptr(), n / 2, back.as_mut_ptr(), back.len()) };
                assert!(m == ERR_BAD_DATA as i64 || m == ERR_SHORT_OUTPUT as i64);
            }
        }
    }

    #[test]
    fn empty_input() {
        let mut c = Compressor::new(6).unwrap();
        let mut d = Decompressor::new().unwrap();
        let mut out = vec![0u8; c.bound(ZLIB, 0)];
        let n = unsafe { c.compress(ZLIB, [].as_ptr(), 0, out.as_mut_ptr(), out.len()) };
        assert!(n > 0);
        let mut back = [0u8; 1];
        assert_eq!(unsafe { d.decompress(ZLIB, out.as_ptr(), n, back.as_mut_ptr(), 0) }, 0);
    }
}
