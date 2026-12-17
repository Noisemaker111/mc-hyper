//! Lazy multi-jar class lookup over ZIP central directories.
//!
//! [`PlatformClassIndex::from_dirs`] walks every `.jar` under the given
//! directories and scans only each jar's end-of-central-directory record
//! and central directory (in parallel, never decompressing entries).
//! [`PlatformClassIndex::load_class_bytes`] later fetches a single
//! `.class` entry on demand by seeking straight to its ZIP local file
//! header and decoding just that entry (stored or raw DEFLATE).

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Location of one class entry inside a jar: the jar index into
/// [`PlatformClassIndex`]'s jar list plus the ZIP central-directory
/// fields needed to seek straight to the local entry data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JarClassLoc {
    /// Index into [`PlatformClassIndex`]'s `jar_paths`.
    pub jar_path_idx: usize,
    /// Byte offset of the entry's ZIP local file header.
    pub local_header_offset: u64,
    /// Compressed payload size in bytes.
    pub compressed_size: u32,
    /// Uncompressed `.class` size in bytes.
    pub uncompressed_size: u32,
    /// ZIP compression method (`0` = stored, `8` = deflate).
    pub compression_method: u16,
}

/// Index over every `.class` entry in a tree of jar files.
#[derive(Debug, Default, Clone)]
pub struct PlatformClassIndex {
    entries: HashMap<String, JarClassLoc>,
    jar_paths: Vec<PathBuf>,
}

impl PlatformClassIndex {
    /// Recursively finds `.jar` files under `dirs` (earlier directories
    /// take precedence when the same internal class name appears more
    /// than once) and indexes every class from ZIP central directories
    /// in parallel without reading any entry payloads.
    pub fn from_dirs(dirs: &[&Path]) -> Self {
        let mut jar_paths: Vec<PathBuf> = Vec::new();
        let mut seen_paths: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        for dir in dirs {
            let mut found: Vec<PathBuf> = Vec::new();
            collect_jars(dir, &mut found);
            found.sort();
            for path in found {
                if seen_paths.insert(path.clone()) {
                    jar_paths.push(path);
                }
            }
        }
        let mut index = Self {
            entries: HashMap::new(),
            jar_paths,
        };
        if index.jar_paths.is_empty() {
            return index;
        }
        let workers = std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1)
            .clamp(1, 16)
            .min(index.jar_paths.len());
        let chunk_size = index.jar_paths.len().div_ceil(workers);
        let mut scanned: Vec<Vec<(String, JarClassLoc)>> = Vec::new();
        {
            let jar_paths = &index.jar_paths;
            std::thread::scope(|scope| {
                let mut handles = Vec::new();
                for (chunk_idx, chunk) in jar_paths.chunks(chunk_size).enumerate() {
                    let start = chunk_idx * chunk_size;
                    handles.push(scope.spawn(move || {
                        let mut chunk_entries = Vec::with_capacity(chunk.len());
                        for (offset, path) in chunk.iter().enumerate() {
                            chunk_entries.push(scan_jar(path, start + offset));
                        }
                        chunk_entries
                    }));
                }
                for handle in handles {
                    if let Ok(chunk_entries) = handle.join() {
                        scanned.extend(chunk_entries);
                    }
                }
            });
        }
        let total: usize = scanned.iter().map(Vec::len).sum();
        index.entries.reserve(total);
        for jar_entries in scanned {
            for (class_name, loc) in jar_entries {
                index.entries.entry(class_name).or_insert(loc);
            }
        }
        index
    }

    /// Lazily reads and decodes one `.class` entry by seeking directly
    /// to its local file header in the owning jar.
    pub fn load_class_bytes(&self, class_name: &str) -> Option<Vec<u8>> {
        let loc = self.entries.get(class_name)?;
        let path = self.jar_paths.get(loc.jar_path_idx)?;
        let mut file = File::open(path).ok()?;
        file.seek(SeekFrom::Start(loc.local_header_offset)).ok()?;
        let mut header = [0_u8; 30];
        file.read_exact(&mut header).ok()?;
        if u32le(&header, 0)? != 0x0403_4b50 {
            return None;
        }
        let name_len = u64::from(u16le(&header, 26)?);
        let extra_len = u64::from(u16le(&header, 28)?);
        if name_len + extra_len != 0 {
            file.seek(SeekFrom::Current(i64::try_from(name_len + extra_len).ok()?))
                .ok()?;
        }
        let compressed_len = usize::try_from(loc.compressed_size).ok()?;
        let expected_len = usize::try_from(loc.uncompressed_size).ok()?;
        let mut compressed = vec![0_u8; compressed_len];
        file.read_exact(&mut compressed).ok()?;
        let bytes = match loc.compression_method {
            0 => compressed,
            8 => inflate_raw(&compressed, expected_len)?,
            _ => return None,
        };
        if bytes.len() != expected_len {
            return None;
        }
        Some(bytes)
    }

    /// Number of indexed class entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no class entries were indexed.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether an internal class name (e.g. `pkg/Name`) is indexed.
    pub fn contains(&self, class_name: &str) -> bool {
        self.entries.contains_key(class_name)
    }

    /// Number of indexed jars.
    pub fn jar_count(&self) -> usize {
        self.jar_paths.len()
    }
}

fn collect_jars(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_jars(&path, out);
        } else if file_type.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
        {
            out.push(path);
        }
    }
}

fn scan_jar(path: &Path, jar_idx: usize) -> Vec<(String, JarClassLoc)> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let Ok(file_len) = file.metadata().map(|meta| meta.len()) else {
        return Vec::new();
    };
    if file_len < 22 {
        return Vec::new();
    }
    let tail_len = file_len.min(22 + 65_535) as usize;
    let tail_start = file_len - tail_len as u64;
    let mut tail = vec![0_u8; tail_len];
    if file.seek(SeekFrom::Start(tail_start)).is_err() || file.read_exact(&mut tail).is_err() {
        return Vec::new();
    }
    let Some(eocd_pos) = find_eocd(&tail) else {
        return Vec::new();
    };
    let eocd_file_pos = tail_start + eocd_pos as u64;
    let Some(count_u16) = u16le(&tail, eocd_pos + 10) else {
        return Vec::new();
    };
    let Some(size_u32) = u32le(&tail, eocd_pos + 12) else {
        return Vec::new();
    };
    let Some(offset_u32) = u32le(&tail, eocd_pos + 16) else {
        return Vec::new();
    };
    let mut count = u64::from(count_u16);
    let mut cd_size = u64::from(size_u32);
    let mut cd_offset = u64::from(offset_u32);
    if (count_u16 == 0xFFFF || size_u32 == 0xFFFF_FFFF || offset_u32 == 0xFFFF_FFFF)
        && let Some((zip64_count, zip64_size, zip64_offset)) =
            read_zip64_eocd(&mut file, eocd_file_pos)
    {
        count = zip64_count;
        cd_size = zip64_size;
        cd_offset = zip64_offset;
    }
    let Ok(cd_size_usize) = usize::try_from(cd_size) else {
        return Vec::new();
    };
    if cd_size_usize == 0 || cd_size_usize > 256 * 1024 * 1024 {
        return Vec::new();
    }
    let mut cd = vec![0_u8; cd_size_usize];
    if file.seek(SeekFrom::Start(cd_offset)).is_err() || file.read_exact(&mut cd).is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cursor = 0_usize;
    for _ in 0..count {
        let Some(signature) = u32le(&cd, cursor) else {
            break;
        };
        if signature != 0x0201_4b50 {
            break;
        }
        let Some(method) = u16le(&cd, cursor + 10) else {
            break;
        };
        let Some(compressed_size) = u32le(&cd, cursor + 20) else {
            break;
        };
        let Some(uncompressed_size) = u32le(&cd, cursor + 24) else {
            break;
        };
        let Some(name_len) = u16le(&cd, cursor + 28).map(usize::from) else {
            break;
        };
        let Some(extra_len) = u16le(&cd, cursor + 30).map(usize::from) else {
            break;
        };
        let Some(comment_len) = u16le(&cd, cursor + 32).map(usize::from) else {
            break;
        };
        let Some(local_header_offset) = u32le(&cd, cursor + 42) else {
            break;
        };
        let Some(name_start) = cursor.checked_add(46) else {
            break;
        };
        let Some(name_end) = name_start.checked_add(name_len) else {
            break;
        };
        let Some(name_bytes) = cd.get(name_start..name_end) else {
            break;
        };
        let Some(next_cursor) = name_end
            .checked_add(extra_len)
            .and_then(|value| value.checked_add(comment_len))
        else {
            break;
        };
        cursor = next_cursor;
        if !name_bytes.ends_with(b".class") || name_bytes.starts_with(b"META-INF/versions/") {
            continue;
        }
        let base_name = name_bytes
            .rsplit(|byte| *byte == b'/')
            .next()
            .unwrap_or(name_bytes);
        if base_name == b"module-info.class" {
            continue;
        }
        let Ok(name_text) = std::str::from_utf8(name_bytes) else {
            continue;
        };
        let class_len = name_text.len().saturating_sub(".class".len());
        let class_name = &name_text[..class_len];
        if class_name.is_empty() {
            continue;
        }
        out.push((
            class_name.to_owned(),
            JarClassLoc {
                jar_path_idx: jar_idx,
                local_header_offset: u64::from(local_header_offset),
                compressed_size,
                uncompressed_size,
                compression_method: method,
            },
        ));
    }
    out
}

fn find_eocd(tail: &[u8]) -> Option<usize> {
    if tail.len() < 22 {
        return None;
    }
    for pos in (0..=tail.len() - 22).rev() {
        if u32le(tail, pos) == Some(0x0605_4b50) {
            let comment_len = u16le(tail, pos + 20).map(usize::from)?;
            if pos + 22 + comment_len <= tail.len() {
                return Some(pos);
            }
        }
    }
    None
}

fn read_zip64_eocd(file: &mut File, eocd_file_pos: u64) -> Option<(u64, u64, u64)> {
    let locator_pos = eocd_file_pos.checked_sub(20)?;
    file.seek(SeekFrom::Start(locator_pos)).ok()?;
    let mut locator = [0_u8; 20];
    file.read_exact(&mut locator).ok()?;
    if u32le(&locator, 0)? != 0x0706_4b50 {
        return None;
    }
    let record_offset = u64le(&locator, 8)?;
    file.seek(SeekFrom::Start(record_offset)).ok()?;
    let mut record = [0_u8; 56];
    file.read_exact(&mut record).ok()?;
    if u32le(&record, 0)? != 0x0606_4b50 {
        return None;
    }
    Some((
        u64le(&record, 32)?,
        u64le(&record, 40)?,
        u64le(&record, 48)?,
    ))
}

fn u16le(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn u64le(bytes: &[u8], offset: usize) -> Option<u64> {
    let slice = bytes.get(offset..offset + 8)?;
    Some(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

// ------------------------------------------------------- raw DEFLATE reader

const MAX_INFLATE_BITS: usize = 15;

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bits: u32,
    bit_count: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bits: 0,
            bit_count: 0,
        }
    }

    fn read_bits(&mut self, count: u8) -> Option<u32> {
        if count == 0 {
            return Some(0);
        }
        while self.bit_count < count {
            let byte = *self.data.get(self.pos)?;
            self.pos += 1;
            self.bits |= u32::from(byte) << self.bit_count;
            self.bit_count += 8;
        }
        let mask = (1_u32 << count) - 1;
        let value = self.bits & mask;
        self.bits >>= count;
        self.bit_count -= count;
        Some(value)
    }

    fn align_to_byte(&mut self) {
        let drop = self.bit_count % 8;
        if drop != 0 {
            self.bits >>= drop;
            self.bit_count -= drop;
        }
    }
}

struct HuffmanTable {
    counts: [u16; MAX_INFLATE_BITS + 1],
    symbols: Vec<u16>,
}

impl HuffmanTable {
    fn build(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0_u16; MAX_INFLATE_BITS + 1];
        for &length in lengths {
            let idx = usize::from(length);
            if idx > MAX_INFLATE_BITS {
                return None;
            }
            counts[idx] = counts[idx].checked_add(1)?;
        }
        let mut left: i32 = 1;
        for &count in counts.iter().skip(1) {
            left <<= 1;
            left -= i32::from(count);
            if left < 0 {
                return None;
            }
        }
        let mut offsets = [0_u16; MAX_INFLATE_BITS + 1];
        for bits in 1..MAX_INFLATE_BITS {
            offsets[bits + 1] = offsets[bits] + counts[bits];
        }
        let mut symbols = vec![0_u16; lengths.len()];
        for (symbol, &length) in lengths.iter().enumerate() {
            if length != 0 {
                let idx = usize::from(length);
                let slot = usize::from(offsets[idx]);
                *symbols.get_mut(slot)? = symbol as u16;
                offsets[idx] += 1;
            }
        }
        Some(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Option<u16> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: usize = 0;
        for len in 1..=MAX_INFLATE_BITS {
            code |= reader.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let slot = usize::try_from(index as i32 + (code - first)).ok()?;
                return self.symbols.get(slot).copied();
            }
            index = index.checked_add(usize::try_from(count).ok()?)?;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        None
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn fixed_tables() -> Option<(HuffmanTable, HuffmanTable)> {
    let mut lit_lengths = [0_u8; 288];
    for (index, length) in lit_lengths.iter_mut().enumerate() {
        *length = if index <= 143 {
            8
        } else if index <= 255 {
            9
        } else if index <= 279 {
            7
        } else {
            8
        };
    }
    let dist_lengths = [5_u8; 32];
    Some((
        HuffmanTable::build(&lit_lengths)?,
        HuffmanTable::build(&dist_lengths)?,
    ))
}

fn inflate_raw(compressed: &[u8], expected_len: usize) -> Option<Vec<u8>> {
    let mut reader = BitReader::new(compressed);
    let mut out: Vec<u8> = Vec::with_capacity(expected_len);
    let (fixed_lit, fixed_dist) = fixed_tables()?;
    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                reader.align_to_byte();
                let len = reader.read_bits(16)? as usize;
                let nlen = reader.read_bits(16)? as u16;
                if (len as u16) ^ nlen != 0xFFFF {
                    return None;
                }
                if out.len().checked_add(len)? > expected_len {
                    return None;
                }
                for _ in 0..len {
                    out.push(reader.read_bits(8)? as u8);
                }
            }
            1 => {
                decode_compressed_block(
                    &fixed_lit,
                    &fixed_dist,
                    &mut reader,
                    &mut out,
                    expected_len,
                )?;
            }
            2 => {
                let hlit = reader.read_bits(5)? as usize + 257;
                let hdist = reader.read_bits(5)? as usize + 1;
                let hclen = reader.read_bits(4)? as usize + 4;
                if hlit > 288 || hdist > 32 {
                    return None;
                }
                let mut code_lengths = [0_u8; CODE_LENGTH_ORDER.len()];
                for &idx in CODE_LENGTH_ORDER.iter().take(hclen) {
                    code_lengths[idx] = reader.read_bits(3)? as u8;
                }
                let code_table = HuffmanTable::build(&code_lengths)?;
                let total = hlit.checked_add(hdist)?;
                let mut lengths: Vec<u8> = Vec::with_capacity(total);
                while lengths.len() < total {
                    let symbol = code_table.decode(&mut reader)?;
                    match symbol {
                        0..=15 => lengths.push(symbol as u8),
                        16 => {
                            let previous = *lengths.last()?;
                            let repeat = reader.read_bits(2)? as usize + 3;
                            if lengths.len() + repeat > total {
                                return None;
                            }
                            lengths.extend(std::iter::repeat_n(previous, repeat));
                        }
                        17 => {
                            let repeat = reader.read_bits(3)? as usize + 3;
                            if lengths.len() + repeat > total {
                                return None;
                            }
                            lengths.extend(std::iter::repeat_n(0_u8, repeat));
                        }
                        18 => {
                            let repeat = reader.read_bits(7)? as usize + 11;
                            if lengths.len() + repeat > total {
                                return None;
                            }
                            lengths.extend(std::iter::repeat_n(0_u8, repeat));
                        }
                        _ => return None,
                    }
                }
                let lit_table = HuffmanTable::build(&lengths[..hlit])?;
                let dist_table = HuffmanTable::build(&lengths[hlit..])?;
                decode_compressed_block(
                    &lit_table,
                    &dist_table,
                    &mut reader,
                    &mut out,
                    expected_len,
                )?;
            }
            _ => return None,
        }
        if bfinal != 0 {
            break;
        }
    }
    if out.len() != expected_len {
        return None;
    }
    Some(out)
}

fn decode_compressed_block(
    lit_table: &HuffmanTable,
    dist_table: &HuffmanTable,
    reader: &mut BitReader<'_>,
    out: &mut Vec<u8>,
    expected_len: usize,
) -> Option<()> {
    loop {
        let symbol = lit_table.decode(reader)?;
        if symbol < 256 {
            if out.len() >= expected_len {
                return None;
            }
            out.push(symbol as u8);
        } else if symbol == 256 {
            return Some(());
        } else if symbol <= 285 {
            let idx = usize::from(symbol - 257);
            let length =
                usize::from(LENGTH_BASE[idx]) + reader.read_bits(LENGTH_EXTRA[idx])? as usize;
            let dist_symbol = usize::from(dist_table.decode(reader)?);
            let dist = usize::from(*DIST_BASE.get(dist_symbol)?)
                + reader.read_bits(*DIST_EXTRA.get(dist_symbol)?)? as usize;
            if dist == 0 || dist > out.len() {
                return None;
            }
            if out.len().checked_add(length)? > expected_len {
                return None;
            }
            for _ in 0..length {
                let byte = *out.get(out.len() - dist)?;
                out.push(byte);
            }
        } else {
            return None;
        }
    }
}
