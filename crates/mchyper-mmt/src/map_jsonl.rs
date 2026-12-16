//! Real Server Map JSONL corpus loader (`map/atm10-8.7.jsonl` schema):
//! `{"status": "...", "finder": "F1".."F12", "where": {"shapeHash": "<hex16>", ...}, ...}`.
//!
//! Fail-closed by construction: only `"fixed"`/`"proven"` rows are
//! enabled, and lookup additionally enforces
//! [`ServerMapRow::matches_shape`], so `"found"` rows and the zero hash
//! never match.

use std::collections::HashMap;
use std::fmt;

use mchyper_core::ShapeHash;

use crate::{FixFamily, IrType, ServerMapRow};

/// Corpus load failure. Carries the 1-based line number when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapLoadError {
    /// The line is not valid JSON.
    Parse { line: usize, message: String },
    /// The `shapeHash` value is missing or not 16 hex digits.
    InvalidShapeHash { line: usize, value: String },
}

impl fmt::Display for MapLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { line, message } => write!(f, "line {line}: invalid JSON: {message}"),
            Self::InvalidShapeHash { line, value } => {
                write!(f, "line {line}: invalid shapeHash {value:?}")
            }
        }
    }
}

impl std::error::Error for MapLoadError {}

/// Aggregate corpus counts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CorpusStats {
    pub total_rows: usize,
    pub enabled_rows: usize,
    /// Enabled-row counts keyed by fix family.
    pub by_family: HashMap<FixFamily, usize>,
}

impl CorpusStats {
    /// Enabled rows for one family (0 when absent).
    pub fn count(&self, family: FixFamily) -> usize {
        self.by_family.get(&family).copied().unwrap_or(0)
    }
}

/// An in-memory Server Map corpus with an O(1) fail-closed shape index.
#[derive(Debug, Clone, Default)]
pub struct ServerMapCorpus {
    rows: Vec<ServerMapRow>,
    index: HashMap<ShapeHash, usize>,
}

impl ServerMapCorpus {
    /// Builds a corpus from rows, indexing the first enabled proven
    /// non-zero row for each shape.
    pub fn new(rows: Vec<ServerMapRow>) -> Self {
        let mut index: HashMap<ShapeHash, usize> = HashMap::new();
        for (i, row) in rows.iter().enumerate() {
            if row.enabled && row.family.is_proven() && !row.shape.is_zero() {
                index.entry(row.shape).or_insert(i);
            }
        }
        Self { rows, index }
    }

    /// Parses the real `atm10-8.7.jsonl` / `auto_map` JSONL schema. Blank lines
    /// are skipped; `finder`/`fix`/`family` values `"F1"`..`"F12"` (or full
    /// enum names `"F1IndexedList"`..`"F12Scalarize"`) map to the 12
    /// structural [`FixFamily`] variants, and `enabled` is set only for
    /// `status == "fixed" || status == "proven"`.
    pub fn from_jsonl(text: &str) -> Result<ServerMapCorpus, MapLoadError> {
        let mut rows: Vec<ServerMapRow> = Vec::new();
        for (idx, raw) in text.lines().enumerate() {
            let line_no = idx + 1;
            let raw = raw.trim();
            if raw.is_empty() {
                continue;
            }
            let value: serde_json::Value = serde_json::from_str(raw).map_err(|e| {
                MapLoadError::Parse {
                    line: line_no,
                    message: e.to_string(),
                }
            })?;
            let hex = value
                .get("where")
                .and_then(|w| w.get("shapeHash"))
                .or_else(|| value.get("shapeHash"))
                .or_else(|| value.get("shape_hash"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let shape = parse_shape_hash_hex(hex).ok_or_else(|| MapLoadError::InvalidShapeHash {
                line: line_no,
                value: hex.to_string(),
            })?;
            let status = value
                .get("status")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let family_str = ["finder", "fix", "family"]
                .into_iter()
                .find_map(|k| value.get(k).and_then(serde_json::Value::as_str))
                .unwrap_or("");
            rows.push(ServerMapRow {
                id: rows.len() as u64,
                shape,
                family: family_from_str(family_str),
                result_type: IrType::Void,
                enabled: status == "fixed" || status == "proven",
            });
        }
        Ok(Self::new(rows))
    }

    /// O(1) fail-closed lookup: only an enabled, proven, byte-identical
    /// row matches ([`ServerMapRow::matches_shape`]).
    pub fn lookup(&self, shape: &ShapeHash) -> Option<&ServerMapRow> {
        let &i = self.index.get(shape)?;
        let row = self.rows.get(i)?;
        row.matches_shape(shape).then_some(row)
    }

    /// All rows, in file order.
    pub fn rows(&self) -> &[ServerMapRow] {
        &self.rows
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn stats(&self) -> CorpusStats {
        let mut by_family: HashMap<FixFamily, usize> = HashMap::new();
        let mut enabled_rows = 0usize;
        for row in &self.rows {
            if row.enabled {
                enabled_rows += 1;
                *by_family.entry(row.family).or_insert(0) += 1;
            }
        }
        CorpusStats {
            total_rows: self.rows.len(),
            enabled_rows,
            by_family,
        }
    }
}

/// Parses a 16-digit hex string (the JSONL `shapeHash` form) into a
/// [`ShapeHash`], byte `0` being the first hex pair.
pub fn parse_shape_hash_hex(hex: &str) -> Option<ShapeHash> {
    let hex = hex.trim();
    if hex.len() != 16 {
        return None;
    }
    let mut bytes = [0u8; 8];
    for i in 0..8 {
        bytes[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(ShapeHash::new(bytes))
}

/// Maps a finder/family string onto [`FixFamily`].
pub fn family_from_str(s: &str) -> FixFamily {
    match s.trim() {
        "F1" | "F1IndexedList" => FixFamily::F1IndexedList,
        "F2" | "F2Worklist" => FixFamily::F2Worklist,
        "F3" | "F3NotifyCoalesce" => FixFamily::F3NotifyCoalesce,
        "F4" | "F4SlotScan" => FixFamily::F4SlotScan,
        "F5" | "F5SleepOnUnchanged" => FixFamily::F5SleepOnUnchanged,
        "F6" | "F6SectionBitmask" => FixFamily::F6SectionBitmask,
        "F7" | "F7StorageDelta" => FixFamily::F7StorageDelta,
        "F8" | "F8SoaKinetic" => FixFamily::F8SoaKinetic,
        "F9" | "F9SpatialGrid" => FixFamily::F9SpatialGrid,
        "F10" | "F10PathBackoff" => FixFamily::F10PathBackoff,
        "F11" | "F11RecipeIndex" => FixFamily::F11RecipeIndex,
        "F12" | "F12Scalarize" => FixFamily::F12Scalarize,
        "Stock" => FixFamily::Stock,
        "Vectorized" => FixFamily::Vectorized,
        "BatchedJni" => FixFamily::BatchedJni,
        _ => FixFamily::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
{\"status\":\"fixed\",\"finder\":\"F1\",\"where\":{\"shapeHash\":\"1122334455667788\"}}\n\
\n\
{\"status\":\"found\",\"finder\":\"F3\",\"where\":{\"shapeHash\":\"975d5f640a1ef1f7\"}}\n";

    #[test]
    fn parses_fixed_enabled_and_found_disabled() {
        let corpus = ServerMapCorpus::from_jsonl(SAMPLE).expect("valid jsonl");
        let stats = corpus.stats();
        assert_eq!(stats.total_rows, 2);
        assert_eq!(stats.enabled_rows, 1);
        assert_eq!(stats.count(FixFamily::F1IndexedList), 1);
        let shape = parse_shape_hash_hex("1122334455667788").expect("hex");
        let row = corpus.lookup(&shape).expect("enabled row matches");
        assert_eq!(row.family, FixFamily::F1IndexedList);
        assert!(row.matches_shape(&shape));
        let found = parse_shape_hash_hex("975d5f640a1ef1f7").expect("hex");
        assert!(corpus.lookup(&found).is_none());
        assert!(corpus.lookup(&ShapeHash::ZERO).is_none());
    }

    #[test]
    fn rejects_malformed_json_and_bad_hash() {
        assert!(matches!(
            ServerMapCorpus::from_jsonl("not json"),
            Err(MapLoadError::Parse { .. })
        ));
        assert!(matches!(
            ServerMapCorpus::from_jsonl("{\"status\":\"fixed\",\"finder\":\"F1\"}"),
            Err(MapLoadError::InvalidShapeHash { .. })
        ));
    }

    #[test]
    fn parses_all_twelve_families_by_code_and_enum_name() {
        let cases = [
            ("F1", "F1IndexedList", FixFamily::F1IndexedList),
            ("F2", "F2Worklist", FixFamily::F2Worklist),
            ("F3", "F3NotifyCoalesce", FixFamily::F3NotifyCoalesce),
            ("F4", "F4SlotScan", FixFamily::F4SlotScan),
            ("F5", "F5SleepOnUnchanged", FixFamily::F5SleepOnUnchanged),
            ("F6", "F6SectionBitmask", FixFamily::F6SectionBitmask),
            ("F7", "F7StorageDelta", FixFamily::F7StorageDelta),
            ("F8", "F8SoaKinetic", FixFamily::F8SoaKinetic),
            ("F9", "F9SpatialGrid", FixFamily::F9SpatialGrid),
            ("F10", "F10PathBackoff", FixFamily::F10PathBackoff),
            ("F11", "F11RecipeIndex", FixFamily::F11RecipeIndex),
            ("F12", "F12Scalarize", FixFamily::F12Scalarize),
        ];
        for (code, enum_name, expected) in cases {
            assert_eq!(family_from_str(code), expected);
            assert_eq!(family_from_str(enum_name), expected);
        }
        assert_eq!(family_from_str("Stock"), FixFamily::Stock);
        assert_eq!(family_from_str("Vectorized"), FixFamily::Vectorized);
        assert_eq!(family_from_str("BatchedJni"), FixFamily::BatchedJni);
        assert_eq!(family_from_str("f5"), FixFamily::Unknown);
        assert_eq!(family_from_str("F13"), FixFamily::Unknown);
        assert_eq!(family_from_str(""), FixFamily::Unknown);
    }

    #[test]
    fn lookup_matches_enabled_f5_to_f12_and_rejects_found_or_zero() {
        let f5_to_f12 = [
            ("F5", FixFamily::F5SleepOnUnchanged, "5500000000000001", "5500000000000002"),
            ("F6", FixFamily::F6SectionBitmask, "6600000000000001", "6600000000000002"),
            ("F7", FixFamily::F7StorageDelta, "7700000000000001", "7700000000000002"),
            ("F8", FixFamily::F8SoaKinetic, "8800000000000001", "8800000000000002"),
            ("F9", FixFamily::F9SpatialGrid, "9900000000000001", "9900000000000002"),
            ("F10", FixFamily::F10PathBackoff, "aa00000000000001", "aa00000000000002"),
            ("F11", FixFamily::F11RecipeIndex, "bb00000000000001", "bb00000000000002"),
            ("F12", FixFamily::F12Scalarize, "cc00000000000001", "cc00000000000002"),
        ];
        let mut jsonl = String::new();
        for (i, (code, _, enabled_hex, found_hex)) in f5_to_f12.iter().enumerate() {
            let status = if i % 2 == 0 { "proven" } else { "fixed" };
            jsonl.push_str(&format!(
                "{{\"status\":\"{status}\",\"finder\":\"{code}\",\"where\":{{\"shapeHash\":\"{enabled_hex}\"}}}}\n"
            ));
            jsonl.push_str(&format!(
                "{{\"status\":\"found\",\"finder\":\"{code}\",\"where\":{{\"shapeHash\":\"{found_hex}\"}}}}\n"
            ));
        }
        jsonl.push_str(
            "{\"status\":\"proven\",\"finder\":\"F5\",\"where\":{\"shapeHash\":\"0000000000000000\"}}\n",
        );

        let corpus = ServerMapCorpus::from_jsonl(&jsonl).expect("valid F5..F12 jsonl");
        let stats = corpus.stats();
        assert_eq!(stats.count(FixFamily::Unknown), 0);
        for &(_, family, enabled_hex, found_hex) in &f5_to_f12 {
            let expected_enabled = if family == FixFamily::F5SleepOnUnchanged { 2 } else { 1 };
            assert_eq!(stats.count(family), expected_enabled);
            let enabled_shape = parse_shape_hash_hex(enabled_hex).expect("hex");
            let row = corpus.lookup(&enabled_shape).expect("enabled row matches");
            assert_eq!(row.family, family);
            assert!(row.enabled);
            let found_shape = parse_shape_hash_hex(found_hex).expect("hex");
            assert!(corpus.lookup(&found_shape).is_none());
        }
        assert!(corpus.lookup(&ShapeHash::ZERO).is_none());
    }
}
