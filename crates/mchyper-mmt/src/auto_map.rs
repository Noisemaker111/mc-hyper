//! Universal structural Server Map auto-generator: scans any
//! modpack's `mods/*.jar` in parallel (zero JVM, zero hardcoded mod or
//! game names), applies MC Hyper Trumps suppression filtering from
//! coexistence analysis, classifies lifted IR methods across all 12
//! structural optimization families (`F1`–`F12`), and atomically emits
//! deterministic `ServerMapRow` JSONL corpora.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{self, Read as _, Write as _};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use mchyper_core::ShapeHash;
use mchyper_ir::classfile::{lift_class_method, parse_class};
use mchyper_ir::pack_cache::{
    compute_flags, FLAG_F10_PATH_LOOP, FLAG_F11_RECIPE_SCAN, FLAG_F12_LOOP_ALLOC,
    FLAG_F1_CANDIDATE, FLAG_F2_GRAPH_WALK, FLAG_F3_LOOP_NOTIFY, FLAG_F4_SLOT_SCAN,
    FLAG_F5_POLL_LOOP, FLAG_F6_SECTION_SCAN, FLAG_F7_GRID_REINDEX, FLAG_F8_BELT_LOOP,
    FLAG_F9_AABB_SCAN,
};
use mchyper_ir::sha256::sha256;
use mchyper_ir::{compute_ir_shape_hash, IrFunc, IrType};
use serde::Serialize;

use crate::coexist::analyze_coexistence;
use crate::map_jsonl::ServerMapCorpus;
use crate::optimize::structural_f1_candidate;
use crate::pack_import::inspect_existing_server;
use crate::{FixFamily, ServerMapRow};

/// Configuration for [`generate_pack_auto_map`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoMapRequest {
    /// Server or mods directory containing the pack's `.jar` artifacts.
    pub pack_dir: PathBuf,
    /// Optional destination JSONL path (must never reside inside `pack_dir`).
    pub out_jsonl: Option<PathBuf>,
    /// Maximum number of jars to scan (`0` scans every jar in the pack).
    pub max_jars: usize,
    /// When `true`, runs coexistence analysis (MC Hyper Trumps) and skips
    /// suppressed performance-mixin classes before lifting.
    pub respect_trumps_suppressions: bool,
}

/// Summary metrics produced by [`generate_pack_auto_map`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutoMapSummary {
    pub jars_scanned: usize,
    pub methods_scanned: usize,
    pub rows_generated: usize,
    pub classes_suppressed: usize,
    pub family_counts: BTreeMap<String, usize>,
    pub elapsed_ms: u64,
}

/// Canonical `(flag, FixFamily, code, rank)` table for all 12 families.
const FAMILY_SPECS: &[(u32, FixFamily, &str, u8)] = &[
    (FLAG_F1_CANDIDATE, FixFamily::F1IndexedList, "F1", 1),
    (FLAG_F2_GRAPH_WALK, FixFamily::F2Worklist, "F2", 2),
    (FLAG_F3_LOOP_NOTIFY, FixFamily::F3NotifyCoalesce, "F3", 3),
    (FLAG_F4_SLOT_SCAN, FixFamily::F4SlotScan, "F4", 4),
    (FLAG_F5_POLL_LOOP, FixFamily::F5SleepOnUnchanged, "F5", 5),
    (FLAG_F6_SECTION_SCAN, FixFamily::F6SectionBitmask, "F6", 6),
    (FLAG_F7_GRID_REINDEX, FixFamily::F7StorageDelta, "F7", 7),
    (FLAG_F8_BELT_LOOP, FixFamily::F8SoaKinetic, "F8", 8),
    (FLAG_F9_AABB_SCAN, FixFamily::F9SpatialGrid, "F9", 9),
    (FLAG_F10_PATH_LOOP, FixFamily::F10PathBackoff, "F10", 10),
    (FLAG_F11_RECIPE_SCAN, FixFamily::F11RecipeIndex, "F11", 11),
    (FLAG_F12_LOOP_ALLOC, FixFamily::F12Scalarize, "F12", 12),
];

/// Returns the short canonical code (`"F1"`..`"F12"`) for a [`FixFamily`].
pub const fn family_code(family: FixFamily) -> &'static str {
    match family {
        FixFamily::Unknown => "Unknown",
        FixFamily::Stock => "Stock",
        FixFamily::Vectorized => "Vectorized",
        FixFamily::BatchedJni => "BatchedJni",
        FixFamily::F1IndexedList => "F1",
        FixFamily::F2Worklist => "F2",
        FixFamily::F3NotifyCoalesce => "F3",
        FixFamily::F4SlotScan => "F4",
        FixFamily::F5SleepOnUnchanged => "F5",
        FixFamily::F6SectionBitmask => "F6",
        FixFamily::F7StorageDelta => "F7",
        FixFamily::F8SoaKinetic => "F8",
        FixFamily::F9SpatialGrid => "F9",
        FixFamily::F10PathBackoff => "F10",
        FixFamily::F11RecipeIndex => "F11",
        FixFamily::F12Scalarize => "F12",
    }
}

const fn family_rank(family: FixFamily) -> u8 {
    match family {
        FixFamily::F1IndexedList => 1,
        FixFamily::F2Worklist => 2,
        FixFamily::F3NotifyCoalesce => 3,
        FixFamily::F4SlotScan => 4,
        FixFamily::F5SleepOnUnchanged => 5,
        FixFamily::F6SectionBitmask => 6,
        FixFamily::F7StorageDelta => 7,
        FixFamily::F8SoaKinetic => 8,
        FixFamily::F9SpatialGrid => 9,
        FixFamily::F10PathBackoff => 10,
        FixFamily::F11RecipeIndex => 11,
        FixFamily::F12Scalarize => 12,
        FixFamily::Stock => 13,
        FixFamily::Vectorized => 14,
        FixFamily::BatchedJni => 15,
        FixFamily::Unknown => 255,
    }
}

fn format_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Formats a [`ShapeHash`] as 16 lowercase hexadecimal digits.
pub fn format_shape_hash_hex(shape: &ShapeHash) -> String {
    format_hex(shape.as_bytes())
}

/// Classifies one lifted [`IrFunc`] across all 12 structural optimization
/// families (`F1`–`F12`) without inspecting any mod, package, or game names.
pub fn classify_structural_families(func: &IrFunc) -> Vec<FixFamily> {
    let flags = compute_flags(func);
    let mut out = Vec::new();
    for &(mask, family, _, _) in FAMILY_SPECS {
        let matched = if family == FixFamily::F1IndexedList {
            (flags & mask) != 0 || structural_f1_candidate(func)
        } else {
            (flags & mask) != 0
        };
        if matched {
            out.push(family);
        }
    }
    out
}

// --------------------------------------------------------- path safety

fn normalize_lexical(path: &Path) -> io::Result<PathBuf> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                }
            }
            Component::Normal(s) => out.push(s),
        }
    }
    Ok(out)
}

fn resolve_with_existing_ancestor(path: &Path) -> io::Result<PathBuf> {
    let lex = normalize_lexical(path)?;
    let mut existing = lex.as_path();
    let mut tail: Vec<&std::ffi::OsStr> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            return Ok(lex);
        };
        tail.push(name);
        let Some(parent) = existing.parent() else {
            return Ok(lex);
        };
        existing = parent;
    }
    let mut resolved = std::fs::canonicalize(existing)?;
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    Ok(resolved)
}

fn is_path_inside_dir(target: &Path, dir: &Path) -> io::Result<bool> {
    let lex_target = normalize_lexical(target)?;
    let lex_dir = normalize_lexical(dir)?;
    if lex_target.starts_with(&lex_dir) {
        return Ok(true);
    }
    let canon_target = resolve_with_existing_ancestor(target)?;
    let canon_dir = resolve_with_existing_ancestor(dir)?;
    Ok(canon_target.starts_with(&canon_dir))
}

// ------------------------------------------------------ lenient zip read

const MAX_CLASS_ENTRY_BYTES: usize = 16 * 1024 * 1024;

fn u16le(bytes: &[u8], off: usize) -> Option<u16> {
    bytes
        .get(off..off + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32le(bytes: &[u8], off: usize) -> Option<u32> {
    bytes
        .get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Lenient central-directory `.class` extractor: skips `META-INF/`
/// (including multi-release `META-INF/versions/`), `module-info.class`,
/// `package-info.class`, and individual corrupt/unsupported entries
/// without aborting the jar.
fn extract_jar_classes_lenient(jar: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    if jar.len() < 22 {
        return None;
    }
    let window_start = jar.len().saturating_sub(22 + 65_535);
    let mut eocd = None;
    let mut pos = jar.len() - 22;
    loop {
        if u32le(jar, pos) == Some(0x0605_4b50) {
            let comment_len = usize::from(u16le(jar, pos + 20)?);
            if pos + 22 + comment_len <= jar.len() {
                eocd = Some(pos);
                break;
            }
        }
        if pos == window_start {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd?;
    let count = usize::from(u16le(jar, eocd + 10)?);
    let mut cursor = u32le(jar, eocd + 16)? as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        if u32le(jar, cursor)? != 0x0201_4b50 {
            return None;
        }
        let method = u16le(jar, cursor + 10)?;
        let compressed_size = u32le(jar, cursor + 20)? as usize;
        let uncompressed_size = u32le(jar, cursor + 24)? as usize;
        let name_len = usize::from(u16le(jar, cursor + 28)?);
        let extra_len = usize::from(u16le(jar, cursor + 30)?);
        let comment_len = usize::from(u16le(jar, cursor + 32)?);
        let local_offset = u32le(jar, cursor + 42)? as usize;
        let name_start = cursor + 46;
        let name_bytes = jar.get(name_start..name_start + name_len)?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        cursor = name_start + name_len + extra_len + comment_len;

        if !name.ends_with(".class")
            || name.starts_with("META-INF/")
            || name.ends_with("module-info.class")
            || name.ends_with("package-info.class")
            || uncompressed_size > MAX_CLASS_ENTRY_BYTES
            || u32le(jar, local_offset) != Some(0x0403_4b50)
        {
            continue;
        }
        let local_name_len = usize::from(u16le(jar, local_offset + 26)?);
        let local_extra_len = usize::from(u16le(jar, local_offset + 28)?);
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let Some(data) = jar.get(data_start..data_start + compressed_size) else {
            continue;
        };
        let entry_bytes = match method {
            0 => data.to_vec(),
            8 => {
                let mut decoder = flate2::read::DeflateDecoder::new(data);
                let mut buf = Vec::with_capacity(uncompressed_size);
                if decoder.read_to_end(&mut buf).is_err() || buf.len() != uncompressed_size {
                    continue;
                }
                buf
            }
            _ => continue,
        };
        out.push((name, entry_bytes));
    }
    Some(out)
}

// ------------------------------------------------------ jar scanning

fn collect_jar_paths(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_jar_paths(&path, out);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            && path.is_file()
        {
            out.push(path);
        }
    }
}

fn is_suppressed_internal_name(internal_name: &str, suppressed: &BTreeSet<String>) -> bool {
    if suppressed.is_empty() {
        return false;
    }
    let trimmed = internal_name
        .trim_start_matches('/')
        .strip_suffix(".class")
        .unwrap_or(internal_name.trim_start_matches('/'));
    let dotted = trimmed.replace('/', ".");
    if suppressed.contains(&dotted) {
        return true;
    }
    if let Some((outer, _)) = dotted.split_once('$') {
        return suppressed.contains(outer);
    }
    false
}

#[derive(Debug, Clone)]
struct CandidateRow {
    shape: ShapeHash,
    family: FixFamily,
    result_type: IrType,
    jar_file: String,
    class_name: String,
    method_name: String,
}

#[derive(Debug, Default)]
struct JarScanOutcome {
    methods_scanned: usize,
    classes_suppressed: usize,
    candidates: Vec<CandidateRow>,
}

fn scan_one_jar(path: &Path, suppressed: &BTreeSet<String>) -> JarScanOutcome {
    let mut outcome = JarScanOutcome::default();
    let jar_file = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown.jar")
        .to_string();
    let Ok(bytes) = std::fs::read(path) else {
        return outcome;
    };
    let extracted = panic::catch_unwind(AssertUnwindSafe(|| {
        extract_jar_classes_lenient(&bytes)
    }));
    let Some(classes) = extracted.ok().flatten() else {
        return outcome;
    };

    for (entry_name, class_bytes) in classes {
        if is_suppressed_internal_name(&entry_name, suppressed) {
            outcome.classes_suppressed += 1;
            continue;
        }
        let parsed = panic::catch_unwind(AssertUnwindSafe(|| parse_class(&class_bytes)));
        let Ok(Ok(parsed)) = parsed else {
            continue;
        };
        if is_suppressed_internal_name(&parsed.name, suppressed) {
            outcome.classes_suppressed += 1;
            continue;
        }
        let mut seen_names: HashSet<&str> = HashSet::new();
        for method in &parsed.methods {
            if method.code.is_none() || !seen_names.insert(method.name.as_str()) {
                continue;
            }
            let lifted = panic::catch_unwind(AssertUnwindSafe(|| {
                lift_class_method(&parsed, &method.name)
            }));
            let Ok(Ok(func)) = lifted else {
                continue;
            };
            outcome.methods_scanned += 1;
            let shape = if func.shape.is_zero() {
                compute_ir_shape_hash(&func)
            } else {
                func.shape
            };
            if shape.is_zero() {
                continue;
            }
            for family in classify_structural_families(&func) {
                outcome.candidates.push(CandidateRow {
                    shape,
                    family,
                    result_type: func.ret,
                    jar_file: jar_file.clone(),
                    class_name: parsed.name.clone(),
                    method_name: method.name.clone(),
                });
            }
        }
    }
    outcome
}

// ------------------------------------------------------ JSONL serialization

#[derive(Serialize)]
struct JsonlJar<'a> {
    file: &'a str,
}

#[derive(Serialize)]
struct JsonlWhere<'a> {
    class: &'a str,
    method: &'a str,
    #[serde(rename = "shapeHash")]
    shape_hash: String,
}

#[derive(Serialize)]
struct JsonlRow<'a> {
    status: &'static str,
    finder: &'static str,
    shape: &'static str,
    jar: JsonlJar<'a>,
    #[serde(rename = "where")]
    location: JsonlWhere<'a>,
}

fn serialize_jsonl(candidates: &[CandidateRow]) -> Result<String, io::Error> {
    let mut out = String::new();
    for c in candidates {
        let line_obj = JsonlRow {
            status: "proven",
            finder: family_code(c.family),
            shape: "structural-ir",
            jar: JsonlJar { file: &c.jar_file },
            location: JsonlWhere {
                class: &c.class_name,
                method: &c.method_name,
                shape_hash: format_shape_hash_hex(&c.shape),
            },
        };
        let encoded = serde_json::to_string(&line_obj)
            .map_err(|e| io::Error::other(format!("serialize auto-map jsonl row: {e}")))?;
        out.push_str(&encoded);
        out.push('\n');
    }
    Ok(out)
}

fn cleanup_tmp_and_err(tmp: &Path, err: io::Error) -> io::Error {
    if tmp.exists()
        && let Err(rm_err) = std::fs::remove_file(tmp)
    {
        return io::Error::new(
            err.kind(),
            format!("{err}; cleanup tmp {}: {rm_err}", tmp.display()),
        );
    }
    err
}

fn write_atomic(path: &Path, content: &str) -> io::Result<()> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            std::fs::create_dir_all(p)?;
            p
        }
        _ => Path::new("."),
    };
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("auto_map.jsonl");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = parent.join(format!(".{base}.tmp.{}.{nanos}", std::process::id()));
    let write_res = (|| -> io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        return Err(cleanup_tmp_and_err(&tmp, err));
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        return Err(cleanup_tmp_and_err(&tmp, err));
    }
    Ok(())
}

fn validate_pack_dir(pack_dir: &Path) -> io::Result<()> {
    if !pack_dir.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("pack_dir does not exist: {}", pack_dir.display()),
        ));
    }
    if !pack_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("pack_dir is not a directory: {}", pack_dir.display()),
        ));
    }
    Ok(())
}

fn discover_pack_jars(pack_dir: &Path, max_jars: usize) -> io::Result<Vec<PathBuf>> {
    validate_pack_dir(pack_dir)?;
    let mods_dir = if pack_dir.join("mods").is_dir() {
        pack_dir.join("mods")
    } else {
        pack_dir.to_path_buf()
    };
    let mut jar_paths: Vec<PathBuf> = Vec::new();
    collect_jar_paths(&mods_dir, &mut jar_paths);
    jar_paths.sort_by(|a, b| {
        let an = a.file_name().unwrap_or_default();
        let bn = b.file_name().unwrap_or_default();
        an.cmp(bn).then_with(|| a.cmp(b))
    });
    if max_jars > 0 && jar_paths.len() > max_jars {
        jar_paths.truncate(max_jars);
    }
    Ok(jar_paths)
}

/// Computes a deterministic SHA-256 fingerprint for a pack's auto-map
/// inputs: schema version `"v1"`, `max_jars`,
/// `respect_trumps_suppressions`, and sorted
/// `(jar_filename, file_len, modified_epoch_secs)` metadata. Never
/// writes inside `pack_dir`.
pub fn compute_pack_auto_map_fingerprint(
    pack_dir: &Path,
    max_jars: usize,
    respect_trumps_suppressions: bool,
) -> io::Result<String> {
    let jar_paths = discover_pack_jars(pack_dir, max_jars)?;
    let mut entries: Vec<(String, u64, u64)> = Vec::with_capacity(jar_paths.len());
    for path in &jar_paths {
        let jar_filename = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let meta = std::fs::metadata(path)?;
        let file_len = meta.len();
        let modified_epoch_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        entries.push((jar_filename, file_len, modified_epoch_secs));
    }
    entries.sort();

    let mut payload = Vec::new();
    payload.extend_from_slice(b"v1\0");
    payload.extend_from_slice(&(max_jars as u64).to_be_bytes());
    payload.push(u8::from(respect_trumps_suppressions));
    payload.extend_from_slice(&(entries.len() as u64).to_be_bytes());
    for (jar_filename, file_len, modified_epoch_secs) in entries {
        let name_bytes = jar_filename.as_bytes();
        payload.extend_from_slice(&(name_bytes.len() as u64).to_be_bytes());
        payload.extend_from_slice(name_bytes);
        payload.extend_from_slice(&file_len.to_be_bytes());
        payload.extend_from_slice(&modified_epoch_secs.to_be_bytes());
    }
    Ok(format_hex(&sha256(&payload)))
}

/// Result returned by [`load_or_generate_pack_auto_map`].
#[derive(Debug, Clone)]
pub struct CachedAutoMapResult {
    pub corpus: ServerMapCorpus,
    pub jsonl_path: PathBuf,
    pub fingerprint: String,
    pub cache_hit: bool,
    pub summary: Option<AutoMapSummary>,
    pub elapsed_ms: u64,
}

/// Loads a pack's fingerprinted `auto-map-<fingerprint>.jsonl` from
/// `cache_dir`, or generates and persists it atomically on cache miss or
/// corrupt cache file. Rejects `cache_dir` inside `pack_dir` with
/// [`io::ErrorKind::InvalidInput`].
pub fn load_or_generate_pack_auto_map(
    pack_dir: &Path,
    cache_dir: &Path,
    max_jars: usize,
    respect_trumps_suppressions: bool,
) -> io::Result<CachedAutoMapResult> {
    let started = Instant::now();
    if is_path_inside_dir(cache_dir, pack_dir)? {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "refusing to place auto-map cache inside pack_dir: {}",
                cache_dir.display()
            ),
        ));
    }

    let fingerprint =
        compute_pack_auto_map_fingerprint(pack_dir, max_jars, respect_trumps_suppressions)?;
    let jsonl_path = cache_dir.join(format!("auto-map-{fingerprint}.jsonl"));
    if is_path_inside_dir(&jsonl_path, pack_dir)? {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "refusing to write auto-map cache inside pack_dir: {}",
                jsonl_path.display()
            ),
        ));
    }

    if jsonl_path.is_file()
        && let Ok(text) = std::fs::read_to_string(&jsonl_path)
        && let Ok(corpus) = ServerMapCorpus::from_jsonl(&text)
    {
        return Ok(CachedAutoMapResult {
            corpus,
            jsonl_path,
            fingerprint,
            cache_hit: true,
            summary: None,
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        });
    }

    let (_rows, summary) = generate_pack_auto_map(&AutoMapRequest {
        pack_dir: pack_dir.to_path_buf(),
        out_jsonl: Some(jsonl_path.clone()),
        max_jars,
        respect_trumps_suppressions,
    })?;
    let text = std::fs::read_to_string(&jsonl_path)?;
    let corpus = ServerMapCorpus::from_jsonl(&text).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("parse generated auto-map jsonl {}: {e}", jsonl_path.display()),
        )
    })?;

    Ok(CachedAutoMapResult {
        corpus,
        jsonl_path,
        fingerprint,
        cache_hit: false,
        summary: Some(summary),
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

/// Scans a modpack's `mods/*.jar` in parallel, filters suppressed
/// performance-mixin classes under MC Hyper Trumps when enabled,
/// classifies all 12 structural optimization families (`F1`–`F12`),
/// deduplicates deterministically by `(shape_hash, family)`, and
/// optionally writes the JSONL corpus atomically.
pub fn generate_pack_auto_map(
    req: &AutoMapRequest,
) -> Result<(Vec<ServerMapRow>, AutoMapSummary), io::Error> {
    let started = Instant::now();

    if let Some(out_path) = &req.out_jsonl
        && is_path_inside_dir(out_path, &req.pack_dir)?
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "refusing to write auto-map JSONL inside pack_dir: {}",
                out_path.display()
            ),
        ));
    }

    let jar_paths = discover_pack_jars(&req.pack_dir, req.max_jars)?;

    let suppressed: BTreeSet<String> = if req.respect_trumps_suppressions {
        let profile = inspect_existing_server(&req.pack_dir)
            .map_err(|e| io::Error::other(format!("inspect pack {}: {e}", req.pack_dir.display())))?;
        analyze_coexistence(&profile).suppressed_mixin_entries
    } else {
        BTreeSet::new()
    };

    let jars_scanned = jar_paths.len();
    let outcomes: Vec<JarScanOutcome> = if jar_paths.is_empty() {
        Vec::new()
    } else {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .max(1)
            .min(jar_paths.len());
        let next = AtomicUsize::new(0);
        let jar_ref = &jar_paths;
        let suppressed_ref = &suppressed;
        let next_ref = &next;
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                handles.push(scope.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = jar_ref.get(idx) else {
                            break;
                        };
                        local.push(scan_one_jar(path, suppressed_ref));
                    }
                    local
                }));
            }
            let mut merged = Vec::with_capacity(jar_paths.len());
            for handle in handles {
                if let Ok(part) = handle.join() {
                    merged.extend(part);
                }
            }
            merged
        })
    };

    let mut methods_scanned = 0usize;
    let mut classes_suppressed = 0usize;
    let mut candidates: Vec<CandidateRow> = Vec::new();
    for outcome in outcomes {
        methods_scanned += outcome.methods_scanned;
        classes_suppressed += outcome.classes_suppressed;
        candidates.extend(outcome.candidates);
    }

    candidates.sort_by(|a, b| {
        a.shape
            .0
            .cmp(&b.shape.0)
            .then_with(|| family_rank(a.family).cmp(&family_rank(b.family)))
            .then_with(|| a.jar_file.cmp(&b.jar_file))
            .then_with(|| a.class_name.cmp(&b.class_name))
            .then_with(|| a.method_name.cmp(&b.method_name))
    });

    let mut seen_keys: HashSet<(ShapeHash, FixFamily)> = HashSet::new();
    let mut deduped: Vec<CandidateRow> = Vec::new();
    for cand in candidates {
        if !cand.shape.is_zero() && seen_keys.insert((cand.shape, cand.family)) {
            deduped.push(cand);
        }
    }

    if let Some(out_path) = &req.out_jsonl {
        let jsonl = serialize_jsonl(&deduped)?;
        write_atomic(out_path, &jsonl)?;
    }

    let mut family_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut rows: Vec<ServerMapRow> = Vec::with_capacity(deduped.len());
    for (idx, cand) in deduped.iter().enumerate() {
        *family_counts
            .entry(family_code(cand.family).to_string())
            .or_insert(0) += 1;
        rows.push(ServerMapRow::new(
            idx as u64,
            cand.shape,
            cand.family,
            cand.result_type,
        ));
    }

    let summary = AutoMapSummary {
        jars_scanned,
        methods_scanned,
        rows_generated: rows.len(),
        classes_suppressed,
        family_counts,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    };
    Ok((rows, summary))
}
