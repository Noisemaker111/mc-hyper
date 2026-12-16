//! Minecraft 1.16+ paletted-container bit packing and the 1.21.1 wire
//! encoder for section block states.
//!
//! The on-disk format is non-spanning: no entry crosses a 64-bit long
//! boundary. `bits_per_entry` is `max(4, ceil(log2(palette_len)))` for an
//! indirect palette, and `0` (single-valued) for a one-entry palette.

use std::fmt;

use crate::SECTION_VOLUME;

/// Why paletted-container unpacking failed. Decoding fails closed rather
/// than clamping or inventing entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteError {
    /// `palette_len == 0`.
    EmptyPalette,
    /// The `data` longs ran out before all 4096 entries were unpacked.
    Truncated {
        /// Longs required for a full section at this bits-per-entry.
        expected_longs: usize,
        /// Longs actually supplied (`0` when `data` was absent).
        actual_longs: usize,
    },
    /// An unpacked entry named a palette slot that does not exist.
    IndexOutOfRange {
        /// Position inside the section (`0..4096`).
        position: usize,
        /// The offending unpacked value.
        value: u16,
        /// Palette length it was checked against.
        palette_len: usize,
    },
}

impl fmt::Display for PaletteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPalette => write!(f, "empty palette"),
            Self::Truncated {
                expected_longs,
                actual_longs,
            } => write!(
                f,
                "truncated paletted data: need {expected_longs} longs, got {actual_longs}"
            ),
            Self::IndexOutOfRange {
                position,
                value,
                palette_len,
            } => write!(
                f,
                "palette index {value} at position {position} out of range for palette len {palette_len}"
            ),
        }
    }
}

impl std::error::Error for PaletteError {}

/// Bits per entry for an indirect palette of `palette_len` entries:
/// `max(4, ceil(log2(palette_len)))`; `0` for a single-valued palette.
pub fn bits_per_entry_for_palette(palette_len: usize) -> u8 {
    if palette_len <= 1 {
        return 0;
    }
    let ceil_log2 = usize::BITS - (palette_len - 1).leading_zeros();
    u8::try_from(ceil_log2.max(4)).unwrap_or(u8::MAX)
}

/// Number of packed longs needed for a full section at `bits_per_entry`
/// (non-spanning: entries never cross a long boundary).
pub fn packed_long_count(bits_per_entry: u8) -> usize {
    if bits_per_entry == 0 {
        return 0;
    }
    let entries_per_long = usize::from(64 / bits_per_entry);
    SECTION_VOLUME.div_ceil(entries_per_long)
}

/// Unpacks a 1.16+ non-spanning paletted container into flat SoA palette
/// indices (`pack_local` order).
pub fn unpack_section_indices(
    palette_len: usize,
    data: Option<&[i64]>,
) -> Result<Box<[u16; SECTION_VOLUME]>, PaletteError> {
    if palette_len == 0 {
        return Err(PaletteError::EmptyPalette);
    }
    let mut blocks = Box::new([0u16; SECTION_VOLUME]);
    if palette_len == 1 {
        return Ok(blocks);
    }
    let bits_per_entry = bits_per_entry_for_palette(palette_len);
    let entries_per_long = 64 / u64::from(bits_per_entry);
    let mask = (1u64 << u32::from(bits_per_entry)) - 1;
    let expected_longs = packed_long_count(bits_per_entry);
    let actual_longs = data.map_or(0, <[i64]>::len);
    if actual_longs < expected_longs {
        return Err(PaletteError::Truncated {
            expected_longs,
            actual_longs,
        });
    }
    let data = data.unwrap_or_default();
    for (position, slot) in blocks.iter_mut().enumerate() {
        let long = data[position / entries_per_long as usize] as u64;
        let shift = (position % entries_per_long as usize) * usize::from(bits_per_entry);
        let value = ((long >> shift) & mask) as u16;
        if usize::from(value) >= palette_len {
            return Err(PaletteError::IndexOutOfRange {
                position,
                value,
                palette_len,
            });
        }
        *slot = value;
    }
    Ok(blocks)
}

/// Number of packed longs needed for a full section in the pre-1.16
/// stretched format, where entries may span long boundaries.
pub fn packed_long_count_stretched(bits_per_entry: u8) -> usize {
    if bits_per_entry == 0 {
        return 0;
    }
    (SECTION_VOLUME * usize::from(bits_per_entry)).div_ceil(64)
}

/// Unpacks a 1.13-1.15 stretched paletted container into flat SoA
/// palette indices (`pack_local` order). Entries CAN span across 64-bit
/// word boundaries: `bit_index = position * bits_per_entry` indexes a
/// continuous bit stream over the longs. Fails closed on an empty
/// palette, truncated `data`, or an out-of-range palette index.
pub fn unpack_section_indices_stretched(
    palette_len: usize,
    data: Option<&[i64]>,
) -> Result<Box<[u16; SECTION_VOLUME]>, PaletteError> {
    if palette_len == 0 {
        return Err(PaletteError::EmptyPalette);
    }
    let mut blocks = Box::new([0u16; SECTION_VOLUME]);
    if palette_len == 1 {
        return Ok(blocks);
    }
    let bits_per_entry = bits_per_entry_for_palette(palette_len);
    let bits = usize::from(bits_per_entry);
    let expected_longs = packed_long_count_stretched(bits_per_entry);
    let actual_longs = data.map_or(0, <[i64]>::len);
    if actual_longs < expected_longs {
        return Err(PaletteError::Truncated {
            expected_longs,
            actual_longs,
        });
    }
    let data = data.unwrap_or_default();
    let mask = (1u64 << bits_per_entry) - 1;
    for (position, slot) in blocks.iter_mut().enumerate() {
        let bit_index = position * bits;
        let long_idx = bit_index / 64;
        let bit_offset = bit_index % 64;
        let low_word = data[long_idx] as u64;
        let mut value = (low_word >> bit_offset) & mask;
        if bit_offset + bits > 64 {
            let high_word = match data.get(long_idx + 1) {
                Some(word) => *word as u64,
                None => {
                    return Err(PaletteError::Truncated {
                        expected_longs,
                        actual_longs,
                    });
                }
            };
            value |= (high_word << (64 - bit_offset)) & mask;
        }
        let value = value as u16;
        if usize::from(value) >= palette_len {
            return Err(PaletteError::IndexOutOfRange {
                position,
                value,
                palette_len,
            });
        }
        *slot = value;
    }
    Ok(blocks)
}

/// Exact inverse of [`unpack_section_indices_stretched`]: spanning
/// packing of 4096 palette indices at `bits_per_entry` (0 yields no
/// longs).
pub fn pack_section_indices_stretched(
    indices: &[u16; SECTION_VOLUME],
    bits_per_entry: u8,
) -> Vec<i64> {
    if bits_per_entry == 0 {
        return Vec::new();
    }
    let bits = usize::from(bits_per_entry);
    let mut longs = vec![0i64; packed_long_count_stretched(bits_per_entry)];
    for (position, &value) in indices.iter().enumerate() {
        let bit_index = position * bits;
        let long_idx = bit_index / 64;
        let bit_offset = bit_index % 64;
        let shifted = u64::from(value) << bit_offset;
        longs[long_idx] |= shifted as i64;
        if bit_offset + bits > 64 {
            longs[long_idx + 1] |= (u64::from(value) >> (64 - bit_offset)) as i64;
        }
    }
    longs
}

/// Alias for [`unpack_section_indices`].
pub fn unpack_paletted_container(
    palette_len: usize,
    data: Option<&[i64]>,
) -> Result<Box<[u16; SECTION_VOLUME]>, PaletteError> {
    unpack_section_indices(palette_len, data)
}

/// Exact inverse of [`unpack_section_indices`]: non-spanning packing of
/// 4096 palette indices at `bits_per_entry` (0 yields no longs).
pub fn pack_section_indices(indices: &[u16; SECTION_VOLUME], bits_per_entry: u8) -> Vec<i64> {
    if bits_per_entry == 0 {
        return Vec::new();
    }
    let entries_per_long = usize::try_from(64 / u32::from(bits_per_entry)).unwrap_or_default();
    let mut longs = vec![0i64; SECTION_VOLUME.div_ceil(entries_per_long)];
    for (position, &value) in indices.iter().enumerate() {
        let shift = (position % entries_per_long) * usize::from(bits_per_entry);
        longs[position / entries_per_long] |= i64::from(value) << shift;
    }
    longs
}

/// Writes a signed VarInt (7 bits per byte, little-endian groups).
pub(crate) fn write_var_int(out: &mut Vec<u8>, value: i32) {
    let mut remaining = value as u32;
    loop {
        let mut byte = (remaining & 0x7F) as u8;
        remaining >>= 7;
        if remaining != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if remaining == 0 {
            break;
        }
    }
}

/// Encodes a 1.21.1 wire paletted block container from global state ids
/// and flat SoA palette indices.
///
/// Single-entry palettes use the single-value form (`bits = 0`). Larger
/// palettes use the indirect form with `bits_per_entry` in `4..=8`. A
/// palette above 256 entries cannot be represented indirectly, so it
/// falls back to the direct form (15 bits per entry) instead of
/// silently truncating indices.
pub fn encode_paletted_blocks_wire(
    palette_state_ids: &[i32],
    indices: &[u16; SECTION_VOLUME],
) -> Vec<u8> {
    let mut out = Vec::new();
    if palette_state_ids.len() <= 1 {
        out.push(0u8);
        write_var_int(&mut out, palette_state_ids.first().copied().unwrap_or(0));
        write_var_int(&mut out, 0);
        return out;
    }
    if palette_state_ids.len() > 256 {
        out.push(15u8);
        let longs = pack_section_indices(indices, 15);
        write_var_int(&mut out, i32::try_from(longs.len()).unwrap_or(i32::MAX));
        for long in &longs {
            out.extend_from_slice(&long.to_be_bytes());
        }
        return out;
    }
    let bits_per_entry = bits_per_entry_for_palette(palette_state_ids.len());
    out.push(bits_per_entry);
    write_var_int(
        &mut out,
        i32::try_from(palette_state_ids.len()).unwrap_or(i32::MAX),
    );
    for &state_id in palette_state_ids {
        write_var_int(&mut out, state_id);
    }
    let longs = pack_section_indices(indices, bits_per_entry);
    write_var_int(&mut out, i32::try_from(longs.len()).unwrap_or(i32::MAX));
    for long in &longs {
        out.extend_from_slice(&long.to_be_bytes());
    }
    out
}
