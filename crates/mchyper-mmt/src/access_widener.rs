//! Structural Access Transformer (Forge/NeoForge) and Access Widener
//! (Fabric) parser and deterministic pack-wide rule merger.
//!
//! Pure-Rust, zero-JVM, read-only across all `.jar` files in a pack or
//! `mods/` directory. All rules normalize class names to JVM internal
//! slash form (`net/minecraft/...`) and merge monotonically so widening
//! never narrows.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

const MAX_ENTRY_BYTES: usize = 4 * 1024 * 1024;

/// Format of a parsed access widening file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccessFormat {
    ForgeAccessTransformer,
    FabricAccessWidenerV1,
    FabricAccessWidenerV2,
}

/// Kind of JVM target covered by an [`AccessRule`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccessTargetKind {
    Class,
    Field,
    Method,
}

/// Monotonic widening flags for a class, field, or method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct AccessFlags {
    pub make_public: bool,
    pub make_protected: bool,
    pub remove_final: bool,
    pub extendable: bool,
}

impl AccessFlags {
    /// Monotonic union: widening never narrows an already-widened flag.
    pub fn merge(&mut self, other: &AccessFlags) {
        self.make_public |= other.make_public;
        self.make_protected |= other.make_protected;
        self.remove_final |= other.remove_final;
        self.extendable |= other.extendable;
    }

    /// Returns `true` if at least one widening flag is enabled.
    pub const fn is_any_widening(&self) -> bool {
        self.make_public || self.make_protected || self.remove_final || self.extendable
    }
}

/// Canonical rule parsed from an Access Transformer or Access Widener file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessRule {
    pub format: AccessFormat,
    pub target_kind: AccessTargetKind,
    pub owner_class: String,
    pub member_name: Option<String>,
    pub descriptor: Option<String>,
    pub flags: AccessFlags,
    pub source_jar: String,
}

/// Deterministic merge key: `(target_kind, owner_class, member_name, descriptor)`.
pub type AccessTargetKey = (AccessTargetKind, String, Option<String>, Option<String>);

/// Monotonically merged widening state for one [`AccessTargetKey`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MergedAccessRule {
    pub flags: AccessFlags,
    pub formats: BTreeSet<AccessFormat>,
    pub sources: BTreeSet<String>,
}

/// Pack-wide deterministic summary of all discovered AT and AW rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackAccessPlan {
    pub jars_scanned: usize,
    pub at_files_found: usize,
    pub aw_files_found: usize,
    pub raw_rule_count: usize,
    pub merged_rules: BTreeMap<AccessTargetKey, MergedAccessRule>,
    pub unique_target_classes: usize,
    pub elapsed_ms: u64,
}

impl PackAccessPlan {
    /// Looks up merged widening flags for an exact target key.
    pub fn get_flags(
        &self,
        target_kind: AccessTargetKind,
        owner_class: &str,
        member_name: Option<&str>,
        descriptor: Option<&str>,
    ) -> Option<&AccessFlags> {
        self.get(target_kind, owner_class, member_name, descriptor)
            .map(|entry| &entry.flags)
    }

    /// Looks up the merged rule entry for an exact target key.
    pub fn get(
        &self,
        target_kind: AccessTargetKind,
        owner_class: &str,
        member_name: Option<&str>,
        descriptor: Option<&str>,
    ) -> Option<&MergedAccessRule> {
        let key = (
            target_kind,
            normalize_class_name(owner_class),
            member_name.map(str::to_string),
            descriptor.map(normalize_descriptor),
        );
        self.merged_rules.get(&key)
    }
}

/// Fail-closed parse error for malformed Access Transformer or Access Widener input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessParseError {
    pub source_jar: String,
    pub line: usize,
    pub message: String,
}

impl AccessParseError {
    fn new(source_jar: &str, line: usize, message: impl Into<String>) -> Self {
        Self {
            source_jar: source_jar.to_string(),
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for AccessParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {}",
            self.source_jar, self.line, self.message
        )
    }
}

impl std::error::Error for AccessParseError {}

/// Normalizes a JVM class name from dotted (`net.minecraft.Foo`) to
/// internal slash form (`net/minecraft/Foo`).
fn normalize_class_name(raw: &str) -> String {
    raw.trim().replace('.', "/")
}

/// Normalizes any dotted class references inside a JVM descriptor.
fn normalize_descriptor(raw: &str) -> String {
    raw.trim().replace('.', "/")
}

fn strip_comment(line: &str) -> &str {
    line.split('#').next().unwrap_or("").trim()
}

fn parse_at_modifier(token: &str) -> Option<AccessFlags> {
    let lower = token.to_ascii_lowercase();
    let (vis, final_op) = if let Some(base) = lower.strip_suffix("-f") {
        (base, Some(false))
    } else if let Some(base) = lower.strip_suffix("+f") {
        (base, Some(true))
    } else {
        (lower.as_str(), None)
    };

    let mut flags = match vis {
        "public" => AccessFlags {
            make_public: true,
            ..AccessFlags::default()
        },
        "protected" => AccessFlags {
            make_protected: true,
            ..AccessFlags::default()
        },
        "default" | "private" => AccessFlags::default(),
        _ => return None,
    };

    // Widening never narrows: `-f` sets `remove_final = true`; `+f` leaves
    // `remove_final = false` without overriding any wider rule on merge.
    if final_op == Some(false) {
        flags.remove_final = true;
    }
    Some(flags)
}

/// Parses a Forge/NeoForge `META-INF/accesstransformer.cfg` or `*_at.cfg` text.
pub fn parse_access_transformer_cfg(
    text: &str,
    source_jar: &str,
) -> Result<Vec<AccessRule>, AccessParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rules = Vec::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let clean = strip_comment(raw_line);
        if clean.is_empty() {
            continue;
        }

        let tokens: Vec<&str> = clean.split_whitespace().collect();
        let flags = parse_at_modifier(tokens[0]).ok_or_else(|| {
            AccessParseError::new(
                source_jar,
                line_no,
                format!("unknown access transformer modifier '{}'", tokens[0]),
            )
        })?;

        let (target_kind, owner_class, member_name, descriptor) = match tokens.len() {
            2 => {
                let owner = normalize_class_name(tokens[1]);
                if owner.is_empty() {
                    return Err(AccessParseError::new(
                        source_jar,
                        line_no,
                        "empty owner class in class rule",
                    ));
                }
                (AccessTargetKind::Class, owner, None, None)
            }
            3 => {
                let owner = normalize_class_name(tokens[1]);
                let member = tokens[2];
                if owner.is_empty() || member.is_empty() {
                    return Err(AccessParseError::new(
                        source_jar,
                        line_no,
                        "empty class or member in rule",
                    ));
                }
                if let Some(paren) = member.find('(') {
                    let name = &member[..paren];
                    let desc = &member[paren..];
                    if name.is_empty() {
                        return Err(AccessParseError::new(
                            source_jar,
                            line_no,
                            "missing method name before descriptor",
                        ));
                    }
                    (
                        AccessTargetKind::Method,
                        owner,
                        Some(name.to_string()),
                        Some(normalize_descriptor(desc)),
                    )
                } else {
                    (
                        AccessTargetKind::Field,
                        owner,
                        Some(member.to_string()),
                        None,
                    )
                }
            }
            4 if tokens[3].starts_with('(') => {
                let owner = normalize_class_name(tokens[1]);
                let name = tokens[2];
                let desc = tokens[3];
                if owner.is_empty() || name.is_empty() {
                    return Err(AccessParseError::new(
                        source_jar,
                        line_no,
                        "empty class or method name in rule",
                    ));
                }
                (
                    AccessTargetKind::Method,
                    owner,
                    Some(name.to_string()),
                    Some(normalize_descriptor(desc)),
                )
            }
            _ => {
                return Err(AccessParseError::new(
                    source_jar,
                    line_no,
                    format!("expected 2 or 3 tokens in AT rule, found {}", tokens.len()),
                ));
            }
        };

        rules.push(AccessRule {
            format: AccessFormat::ForgeAccessTransformer,
            target_kind,
            owner_class,
            member_name,
            descriptor,
            flags,
            source_jar: source_jar.to_string(),
        });
    }

    Ok(rules)
}

fn parse_aw_header(line: &str, source_jar: &str, line_no: usize) -> Result<AccessFormat, AccessParseError> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() != 3 || tokens[0] != "accessWidener" || tokens[2].is_empty() {
        return Err(AccessParseError::new(
            source_jar,
            line_no,
            format!("invalid accessWidener header '{line}'"),
        ));
    }
    match tokens[1] {
        "v1" => Ok(AccessFormat::FabricAccessWidenerV1),
        "v2" => Ok(AccessFormat::FabricAccessWidenerV2),
        other => Err(AccessParseError::new(
            source_jar,
            line_no,
            format!("unsupported accessWidener version '{other}'"),
        )),
    }
}

fn parse_aw_access(token: &str, format: AccessFormat) -> Option<AccessFlags> {
    let base = if let Some(stripped) = token.strip_prefix("transitive-") {
        if format == AccessFormat::FabricAccessWidenerV1 {
            return None;
        }
        stripped
    } else {
        token
    };

    match base {
        "accessible" => Some(AccessFlags {
            make_public: true,
            ..AccessFlags::default()
        }),
        "extendable" => Some(AccessFlags {
            extendable: true,
            remove_final: true,
            ..AccessFlags::default()
        }),
        "mutable" => Some(AccessFlags {
            remove_final: true,
            ..AccessFlags::default()
        }),
        _ => None,
    }
}

/// Parses a Fabric `*.accesswidener` (`v1` or `v2`) file, failing closed
/// on missing or invalid headers and malformed rule lines.
pub fn parse_access_widener(
    text: &str,
    source_jar: &str,
) -> Result<Vec<AccessRule>, AccessParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut format: Option<AccessFormat> = None;
    let mut rules = Vec::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let clean = strip_comment(raw_line);
        if clean.is_empty() {
            continue;
        }

        let Some(fmt) = format else {
            format = Some(parse_aw_header(clean, source_jar, line_no)?);
            continue;
        };

        let tokens: Vec<&str> = clean.split_whitespace().collect();
        if tokens.len() < 3 {
            return Err(AccessParseError::new(
                source_jar,
                line_no,
                "accessWidener rule requires at least 3 tokens",
            ));
        }

        let flags = parse_aw_access(tokens[0], fmt).ok_or_else(|| {
            AccessParseError::new(
                source_jar,
                line_no,
                format!("invalid accessWidener modifier '{}'", tokens[0]),
            )
        })?;

        let (target_kind, owner_class, member_name, descriptor) = match tokens[1] {
            "class" => {
                if tokens.len() != 3 {
                    return Err(AccessParseError::new(
                        source_jar,
                        line_no,
                        "class accessWidener rule expects 3 tokens",
                    ));
                }
                (
                    AccessTargetKind::Class,
                    normalize_class_name(tokens[2]),
                    None,
                    None,
                )
            }
            "field" => {
                if tokens.len() != 5 {
                    return Err(AccessParseError::new(
                        source_jar,
                        line_no,
                        "field accessWidener rule expects 5 tokens",
                    ));
                }
                (
                    AccessTargetKind::Field,
                    normalize_class_name(tokens[2]),
                    Some(tokens[3].to_string()),
                    Some(normalize_descriptor(tokens[4])),
                )
            }
            "method" => {
                if tokens.len() != 5 {
                    return Err(AccessParseError::new(
                        source_jar,
                        line_no,
                        "method accessWidener rule expects 5 tokens",
                    ));
                }
                (
                    AccessTargetKind::Method,
                    normalize_class_name(tokens[2]),
                    Some(tokens[3].to_string()),
                    Some(normalize_descriptor(tokens[4])),
                )
            }
            other => {
                return Err(AccessParseError::new(
                    source_jar,
                    line_no,
                    format!("unknown accessWidener target kind '{other}'"),
                ));
            }
        };

        rules.push(AccessRule {
            format: fmt,
            target_kind,
            owner_class,
            member_name,
            descriptor,
            flags,
            source_jar: source_jar.to_string(),
        });
    }

    if format.is_none() {
        return Err(AccessParseError::new(
            source_jar,
            1,
            "missing accessWidener header",
        ));
    }

    Ok(rules)
}

/// Merges a sequence of [`AccessRule`] values monotonically by
/// `(target_kind, owner_class, member_name, descriptor)`.
pub fn merge_access_rules(
    rules: impl IntoIterator<Item = AccessRule>,
) -> BTreeMap<AccessTargetKey, MergedAccessRule> {
    let mut merged: BTreeMap<AccessTargetKey, MergedAccessRule> = BTreeMap::new();
    for rule in rules {
        let key: AccessTargetKey = (
            rule.target_kind,
            rule.owner_class,
            rule.member_name,
            rule.descriptor,
        );
        let entry = merged.entry(key).or_default();
        entry.flags.merge(&rule.flags);
        entry.formats.insert(rule.format);
        entry.sources.insert(rule.source_jar);
    }
    merged
}

// ------------------------------------------------------------ zip bits

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryKind {
    AccessTransformer,
    AccessWidener,
}

fn classify_entry(name: &str) -> Option<EntryKind> {
    if name.ends_with('/') {
        return None;
    }
    let normalized = name.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    if lower.starts_with("meta-inf/versions/") {
        return None;
    }
    if lower == "meta-inf/accesstransformer.cfg"
        || (lower.starts_with("meta-inf/") && lower.ends_with("_at.cfg"))
    {
        Some(EntryKind::AccessTransformer)
    } else if lower.ends_with(".accesswidener") {
        Some(EntryKind::AccessWidener)
    } else {
        None
    }
}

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

fn extract_access_entries(jar: &[u8]) -> Option<Vec<(EntryKind, String, Vec<u8>)>> {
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

        let Some(kind) = classify_entry(&name) else {
            continue;
        };
        if uncompressed_size > MAX_ENTRY_BYTES || u32le(jar, local_offset) != Some(0x0403_4b50) {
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
                let mut decoder = flate2::read::DeflateDecoder::new(data)
                    .take((MAX_ENTRY_BYTES + 1) as u64);
                let mut buf = Vec::with_capacity(uncompressed_size);
                if decoder.read_to_end(&mut buf).is_err() || buf.len() > MAX_ENTRY_BYTES {
                    continue;
                }
                buf
            }
            _ => continue,
        };
        out.push((kind, name, entry_bytes));
    }
    Some(out)
}

#[derive(Default)]
struct JarScanSummary {
    at_files: usize,
    aw_files: usize,
    rules: Vec<AccessRule>,
}

fn scan_single_jar(path: &Path) -> JarScanSummary {
    let mut summary = JarScanSummary::default();
    let Ok(bytes) = std::fs::read(path) else {
        return summary;
    };
    let Some(entries) = extract_access_entries(&bytes) else {
        return summary;
    };
    let jar_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown.jar");

    for (kind, entry_name, raw_bytes) in entries {
        let Ok(text) = std::str::from_utf8(&raw_bytes) else {
            continue;
        };
        let source_label = format!("{jar_name}!/{entry_name}");
        match kind {
            EntryKind::AccessTransformer => {
                summary.at_files += 1;
                if let Ok(parsed) = parse_access_transformer_cfg(text, &source_label) {
                    summary.rules.extend(parsed);
                }
            }
            EntryKind::AccessWidener => {
                summary.aw_files += 1;
                if let Ok(parsed) = parse_access_widener(text, &source_label) {
                    summary.rules.extend(parsed);
                }
            }
        }
    }

    summary
}

fn collect_jars(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_jars(&path, out);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
        {
            out.push(path);
        }
    }
}

/// Read-only parallel scan of all `.jar` files in `pack_or_mods_dir` (or
/// `pack_or_mods_dir/mods` if present), collecting and monotonically
/// merging all Forge/NeoForge Access Transformers and Fabric Access Wideners.
pub fn scan_pack_access_rules(pack_or_mods_dir: &Path) -> Result<PackAccessPlan, io::Error> {
    if !pack_or_mods_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "pack or mods directory not found: {}",
                pack_or_mods_dir.display()
            ),
        ));
    }

    let started = Instant::now();
    let scan_dir = if pack_or_mods_dir.join("mods").is_dir() {
        pack_or_mods_dir.join("mods")
    } else {
        pack_or_mods_dir.to_path_buf()
    };

    let mut jar_paths = Vec::new();
    collect_jars(&scan_dir, &mut jar_paths);
    jar_paths.sort();
    let jars_scanned = jar_paths.len();

    let chunk_summaries: Vec<Vec<JarScanSummary>> = if jar_paths.is_empty() {
        Vec::new()
    } else {
        let workers = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4)
            .clamp(1, 16)
            .min(jar_paths.len());
        let chunk_size = jar_paths.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let handles: Vec<_> = jar_paths
                .chunks(chunk_size)
                .map(|chunk| {
                    scope.spawn(move || {
                        chunk
                            .iter()
                            .map(|path| scan_single_jar(path))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        })
    };

    let mut at_files_found = 0usize;
    let mut aw_files_found = 0usize;
    let mut all_rules = Vec::new();
    for group in chunk_summaries {
        for jar in group {
            at_files_found += jar.at_files;
            aw_files_found += jar.aw_files;
            all_rules.extend(jar.rules);
        }
    }

    let raw_rule_count = all_rules.len();
    let merged_rules = merge_access_rules(all_rules);
    let unique_classes: BTreeSet<&str> = merged_rules
        .keys()
        .map(|(_, owner_class, _, _)| owner_class.as_str())
        .collect();
    let unique_target_classes = unique_classes.len();
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    Ok(PackAccessPlan {
        jars_scanned,
        at_files_found,
        aw_files_found,
        raw_rule_count,
        merged_rules,
        unique_target_classes,
        elapsed_ms,
    })
}
