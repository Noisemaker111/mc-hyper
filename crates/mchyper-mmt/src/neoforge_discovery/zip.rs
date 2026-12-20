//! Minimal read-only jar access for discovery: central directory (with
//! ZIP64), stored and deflated entries. Entry names are matched exactly and
//! never resolved as host paths.
use std::{collections::HashMap, io::Read};

struct Entry {
    method: u16,
    compressed: u64,
    size: u64,
    offset: u64,
}

pub struct Jar<'a> {
    bytes: &'a [u8],
    entries: HashMap<String, Entry>,
}

fn le(bytes: &[u8], at: usize, n: usize) -> Option<u64> {
    let s = bytes.get(at..at.checked_add(n)?)?;
    Some(s.iter().rev().fold(0u64, |v, b| (v << 8) | u64::from(*b)))
}

/// Largest single entry discovery will inflate (nested jars included).
const MAX_ENTRY: u64 = 512 * 1024 * 1024;

impl<'a> Jar<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
        if bytes.len() < 22 {
            return Err("not a zip archive".into());
        }
        let floor = bytes.len().saturating_sub(22 + 65_535);
        let mut eocd = None;
        let mut pos = bytes.len() - 22;
        loop {
            if le(bytes, pos, 4) == Some(0x0605_4b50)
                && le(bytes, pos + 20, 2).is_some_and(|c| pos + 22 + c as usize <= bytes.len())
            {
                eocd = Some(pos);
                break;
            }
            if pos == floor {
                break;
            }
            pos -= 1;
        }
        let eocd = eocd.ok_or("missing end of central directory")?;
        let mut count = le(bytes, eocd + 10, 2).ok_or("truncated directory")?;
        let mut cursor = le(bytes, eocd + 16, 4).ok_or("truncated directory")?;
        if (count == 0xFFFF || cursor == 0xFFFF_FFFF)
            && eocd >= 20
            && le(bytes, eocd - 20, 4) == Some(0x0706_4b50)
        {
            let at = le(bytes, eocd - 12, 8).ok_or("truncated zip64 locator")? as usize;
            if le(bytes, at, 4) != Some(0x0606_4b50) {
                return Err("invalid zip64 directory".into());
            }
            count = le(bytes, at + 32, 8).ok_or("truncated zip64 directory")?;
            cursor = le(bytes, at + 48, 8).ok_or("truncated zip64 directory")?;
        }
        let mut cursor = cursor as usize;
        let mut entries = HashMap::new();
        for _ in 0..count {
            if le(bytes, cursor, 4) != Some(0x0201_4b50) {
                return Err("invalid central directory entry".into());
            }
            let field = |off: usize, n: usize| le(bytes, cursor + off, n).ok_or("truncated entry");
            let method = field(10, 2)? as u16;
            let mut compressed = field(20, 4)?;
            let mut size = field(24, 4)?;
            let name_len = field(28, 2)? as usize;
            let extra_len = field(30, 2)? as usize;
            let comment_len = field(32, 2)? as usize;
            let mut offset = field(42, 4)?;
            let name_at = cursor + 46;
            let name = bytes.get(name_at..name_at + name_len).ok_or("truncated name")?;
            let name = String::from_utf8_lossy(name).into_owned();
            // ZIP64 extended information replaces saturated fields in order.
            let mut extra = name_at + name_len;
            let extra_end = extra + extra_len;
            while extra + 4 <= extra_end {
                let id = le(bytes, extra, 2).unwrap_or(0);
                let len = le(bytes, extra + 2, 2).unwrap_or(0) as usize;
                if id == 1 {
                    let mut at = extra + 4;
                    for value in [&mut size, &mut compressed, &mut offset] {
                        if *value == 0xFFFF_FFFF {
                            *value = le(bytes, at, 8).ok_or("truncated zip64 field")?;
                            at += 8;
                        }
                    }
                }
                extra += 4 + len;
            }
            cursor = extra_end + comment_len;
            entries.entry(name).or_insert(Entry { method, compressed, size, offset });
        }
        Ok(Self { bytes, entries })
    }

    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(e) = self.entries.get(name) else {
            return Ok(None);
        };
        if e.size > MAX_ENTRY {
            return Err(format!("{name}: entry exceeds {MAX_ENTRY} bytes"));
        }
        let local = e.offset as usize;
        if le(self.bytes, local, 4) != Some(0x0403_4b50) {
            return Err(format!("{name}: invalid local header"));
        }
        let start = local
            + 30
            + le(self.bytes, local + 26, 2).ok_or("truncated local header")? as usize
            + le(self.bytes, local + 28, 2).ok_or("truncated local header")? as usize;
        let data = self
            .bytes
            .get(start..start + e.compressed as usize)
            .ok_or_else(|| format!("{name}: truncated data"))?;
        let out = match e.method {
            0 => data.to_vec(),
            8 => {
                let mut buf = Vec::with_capacity(e.size as usize);
                flate2::read::DeflateDecoder::new(data)
                    .take(e.size + 1)
                    .read_to_end(&mut buf)
                    .map_err(|err| format!("{name}: {err}"))?;
                buf
            }
            m => return Err(format!("{name}: unsupported compression method {m}")),
        };
        if out.len() as u64 != e.size {
            return Err(format!("{name}: size mismatch"));
        }
        Ok(Some(out))
    }
}
