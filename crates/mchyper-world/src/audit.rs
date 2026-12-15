//! Real-world save auditor.
//!
//! Hydrates every populated chunk of a region file, flushes the whole
//! region back out through the codec, re-parses the flushed bytes and
//! structurally diffs every tag, list element, array element, float bit
//! pattern, compression type and timestamp against the original. Any
//! silent drop or corruption surfaces as an exact diverging path.

use std::fmt;

use crate::mca::{McaError, RegionChunk, RegionFile, CHUNK_SLOTS};
use crate::nbt::{count_root_tags, diff_compound_nbt, NbtDiff, NbtTag};

/// Why an audit run failed outright (as opposed to reporting diffs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditError {
    /// The region bytes did not parse (or a re-flush/encode failed).
    Mca(McaError),
    /// The region contained no populated chunk to mutate.
    NoPopulatedChunk,
    /// No populated chunk contained a mutable scalar tag.
    NoMutableTag,
}

impl fmt::Display for AuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mca(err) => write!(f, "{err}"),
            Self::NoPopulatedChunk => write!(f, "region has no populated chunk"),
            Self::NoMutableTag => write!(f, "no mutable scalar tag found to plant a mutation in"),
        }
    }
}

impl std::error::Error for AuditError {}

impl From<McaError> for AuditError {
    fn from(err: McaError) -> Self {
        Self::Mca(err)
    }
}

/// Result of auditing one region file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegionAuditReport {
    /// Caller-supplied label (usually the file name).
    pub name: String,
    /// Populated chunks in the original region.
    pub populated_chunks: usize,
    /// Total tags across all populated chunks (root tags included).
    pub tag_count: usize,
    /// Chunk versions seen, from the first populated chunk carrying one.
    pub data_version: Option<i32>,
    /// Total sections across all populated chunks.
    pub section_count: usize,
    /// First divergence per affected chunk (empty when clean).
    pub diffs: Vec<NbtDiff>,
}

impl RegionAuditReport {
    /// Number of differing chunks.
    pub fn diff_count(&self) -> usize {
        self.diffs.len()
    }

    /// Whether the round-trip was structurally identical.
    pub fn is_clean(&self) -> bool {
        self.diffs.is_empty()
    }
}

fn chunk_tag_count(chunk: &RegionChunk) -> usize {
    count_root_tags(&chunk.root)
}

fn diff_chunk(
    index: usize,
    expected: &RegionFile,
    actual: &RegionFile,
) -> Option<NbtDiff> {
    let base = format!("chunk[{index}]");
    let exp = expected.chunk(index);
    let act = actual.chunk(index);
    match (exp, act) {
        (None, None) => {
            // Timestamps of empty slots are still part of the file.
            let exp_ts = expected.timestamps.get(index).copied().unwrap_or(0);
            let act_ts = actual.timestamps.get(index).copied().unwrap_or(0);
            if exp_ts != act_ts {
                return Some(NbtDiff {
                    path: format!("{base}.timestamp"),
                    expected: exp_ts.to_string(),
                    actual: act_ts.to_string(),
                });
            }
            None
        }
        (Some(_), None) | (None, Some(_)) => Some(NbtDiff {
            path: base,
            expected: exp.map_or_else(|| "<missing>".into(), |_| "<populated>".into()),
            actual: act.map_or_else(|| "<missing>".into(), |_| "<populated>".into()),
        }),
        (Some(exp_chunk), Some(act_chunk)) => {
            if exp_chunk.compression != act_chunk.compression {
                return Some(NbtDiff {
                    path: format!("{base}.compression"),
                    expected: exp_chunk.compression.to_string(),
                    actual: act_chunk.compression.to_string(),
                });
            }
            if exp_chunk.timestamp != act_chunk.timestamp {
                return Some(NbtDiff {
                    path: format!("{base}.timestamp"),
                    expected: exp_chunk.timestamp.to_string(),
                    actual: act_chunk.timestamp.to_string(),
                });
            }
            if exp_chunk.root.name != act_chunk.root.name {
                return Some(NbtDiff {
                    path: format!("{base}.name"),
                    expected: format!("{:?}", exp_chunk.root.name),
                    actual: format!("{:?}", act_chunk.root.name),
                });
            }
            diff_compound_nbt(&exp_chunk.root.value, &act_chunk.root.value, &base)
        }
    }
}

/// Audits region bytes: parse, flush via `to_bytes`, re-parse, diff
/// every chunk structurally (every tag, element, array entry, float
/// bit pattern, compression type and timestamp).
pub fn audit_region_bytes(bytes: &[u8], name: &str) -> Result<RegionAuditReport, AuditError> {
    let original = RegionFile::from_bytes(bytes)?;
    let flushed = original.to_bytes()?;
    let reparsed = RegionFile::from_bytes(&flushed)?;

    let mut report = RegionAuditReport {
        name: name.to_string(),
        populated_chunks: original.populated_chunks(),
        tag_count: original
            .chunks
            .iter()
            .flatten()
            .map(chunk_tag_count)
            .sum(),
        data_version: original.data_version(),
        section_count: original.section_count(),
        diffs: Vec::new(),
    };
    for index in 0..CHUNK_SLOTS {
        if let Some(diff) = diff_chunk(index, &original, &reparsed) {
            report.diffs.push(diff);
        }
    }
    Ok(report)
}

/// Finds the first mutable scalar tag in DFS order and flips it
/// (increment, or append a marker for strings). Returns the mutated
/// tag's path. Arrays and containers are descended into.
fn plant_mutation_in(tag: &mut NbtTag, path: &str) -> Option<String> {
    match tag {
        NbtTag::Byte(v) => {
            *v = v.wrapping_add(1);
            Some(path.to_string())
        }
        NbtTag::Short(v) => {
            *v = v.wrapping_add(1);
            Some(path.to_string())
        }
        NbtTag::Int(v) => {
            *v = v.wrapping_add(1);
            Some(path.to_string())
        }
        NbtTag::Long(v) => {
            *v = v.wrapping_add(1);
            Some(path.to_string())
        }
        NbtTag::Float(v) => {
            *v = f32::from_bits(v.to_bits().wrapping_add(1));
            Some(path.to_string())
        }
        NbtTag::Double(v) => {
            *v = f64::from_bits(v.to_bits().wrapping_add(1));
            Some(path.to_string())
        }
        NbtTag::String(v) => {
            v.push('\u{1}');
            Some(path.to_string())
        }
        NbtTag::ByteArray(values) => {
            let first = values.first_mut()?;
            *first = first.wrapping_add(1);
            Some(format!("{path}[0]"))
        }
        NbtTag::IntArray(values) => {
            let first = values.first_mut()?;
            *first = first.wrapping_add(1);
            Some(format!("{path}[0]"))
        }
        NbtTag::LongArray(values) => {
            let first = values.first_mut()?;
            *first = first.wrapping_add(1);
            Some(format!("{path}[0]"))
        }
        NbtTag::List(list) => {
            for (index, item) in list.items.iter_mut().enumerate() {
                if let Some(found) = plant_mutation_in(item, &format!("{path}[{index}]")) {
                    return Some(found);
                }
            }
            None
        }
        NbtTag::Compound(compound) => {
            for (key, value) in compound.entries_mut().iter_mut() {
                if let Some(found) = plant_mutation_in(value, &format!("{path}/{key}")) {
                    return Some(found);
                }
            }
            None
        }
        NbtTag::End => None,
    }
}

/// Planted-mutation negative control: parses and flushes the region,
/// flips exactly one scalar tag in the first populated chunk, re-encodes
/// that mutation through the full region writer, re-parses, and returns
/// the structural diff the auditor must catch. `Ok(Some(diff))` with the
/// exact diverging path proves the diff is not vacuous. Returns
/// `Ok(None)` only if the mutation somehow produced no divergence
/// (which callers should treat as a failure).
pub fn audit_detects_mutation(bytes: &[u8]) -> Result<Option<NbtDiff>, AuditError> {
    let original = RegionFile::from_bytes(bytes)?;
    let flushed = original.to_bytes()?;
    let baseline = RegionFile::from_bytes(&flushed)?;

    let mut mutated = baseline.clone();
    let mut mutated_index = None;
    for chunk in mutated.chunks.iter_mut().flatten() {
        let mut root = NbtTag::Compound(chunk.root.value.clone());
        if plant_mutation_in(&mut root, &format!("chunk[{}]", chunk.index)).is_some() {
            if let NbtTag::Compound(compound) = root {
                chunk.root.value = compound;
            }
            mutated_index = Some(chunk.index);
            break;
        }
    }
    let Some(index) = mutated_index else {
        // Distinguish "nothing to mutate" from "mutation lost".
        if mutated.populated_chunks() == 0 {
            return Err(AuditError::NoPopulatedChunk);
        }
        return Err(AuditError::NoMutableTag);
    };

    let mutated_bytes = mutated.to_bytes()?;
    let reparsed = RegionFile::from_bytes(&mutated_bytes)?;
    Ok(diff_chunk(index, &baseline, &reparsed))
}
