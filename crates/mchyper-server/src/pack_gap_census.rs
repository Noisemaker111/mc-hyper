//! Whole-pack Pareto gap census: scans an entire modpack `mods/` folder
//! (hundreds of `.jar` files) in parallel using pure Rust (zero JVM) and
//! ranks every missing runtime/platform API, unsupported JVM opcode, and
//! handshake/config/data-map contract by how many distinct mods across the
//! whole pack each fix unlocks.
//!
//! Strictly structural: zero mod or game-specific names anywhere; classes
//! are bucketed only by standard JDK, library, loader, client-rendering,
//! and stateful host-boundary package contracts.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use mchyper_ir::classfile::{CpEntry, extract_jar_classes, parse_class};
use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::mod_shims::register_default_mod_shims;

/// Structural category for an external method reference found in a mod jar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GapCategory {
    /// Defined by another `.jar` inside the same `mods/` directory.
    PackSibling,
    /// Already covered by an installed shim or built-in bootstrap method.
    Shimmed,
    /// Client-only rendering/input/GUI/OpenGL call (not executed on server).
    ClientOnly,
    /// Pure-logic Java/library/value-object class whose real bytecode can be
    /// lifted directly from platform/loader jars instead of hand-written Rust.
    PlatformLiftable,
    /// Thin native host boundary (world/chunks/blocks/entities/capabilities/
    /// networking/registries/config/events/disk/threading).
    ThinHostBoundary,
}

impl GapCategory {
    /// Short machine-readable label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PackSibling => "pack_sibling",
            Self::Shimmed => "shimmed",
            Self::ClientOnly => "client_only",
            Self::PlatformLiftable => "platform_liftable",
            Self::ThinHostBoundary => "thin_host_boundary",
        }
    }
}

/// One ranked Pareto entry for a missing method, liftable owner class, or opcode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParetoEntry {
    /// Identifier (`owner.name:desc`, owner class `a/b/C`, or `0xXX MNEMONIC`).
    pub key: String,
    /// Number of distinct mod jars in the pack that reference this item.
    pub mods_unlocked: usize,
    /// Total distinct call sites / method occurrences across the pack.
    pub total_refs: usize,
    /// Whether this owner class was found as real `.class` bytecode in `--libs`.
    pub present_in_libs: bool,
}

/// Whole-pack structural handshake/config/registry/data-map footprint.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HandshakeCensus {
    /// Distinct jars calling `ModContainer.registerConfig` / `ModConfigSpec`.
    pub config_register_mods: usize,
    /// Distinct jars referencing `DataMapType` / `RegisterDataMapTypesEvent`.
    pub data_map_mods: usize,
    /// Distinct jars defining or sending `CustomPacketPayload` / network channels.
    pub custom_payload_mods: usize,
    /// Distinct jars using `DeferredRegister` / `RegisterEvent`.
    pub deferred_register_mods: usize,
    /// Distinct jars referencing Mixin annotations or `IMixinConfigPlugin`.
    pub mixin_mods: usize,
    /// Distinct literal `*.toml` config filenames/templates extracted from
    /// constant pools of jars that call config registration.
    pub extracted_toml_literals: Vec<String>,
}

/// Complete whole-pack Pareto gap census result.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackGapCensus {
    /// Directory scanned (`mods/` or pack root).
    pub scanned_dir: String,
    /// Total `.jar` files discovered and scanned.
    pub jars_scanned: usize,
    /// `.jar` files that failed ZIP extraction (corrupt or non-ZIP).
    pub jars_failed: usize,
    /// Total `.class` entries parsed across all jars.
    pub classes_parsed: usize,
    /// `.class` entries skipped due to malformed bytecode.
    pub classes_skipped: usize,
    /// Total concrete methods with `Code` attributes scanned.
    pub methods_scanned: usize,
    /// Distinct classes defined across all jars in the pack.
    pub pack_defined_classes: usize,
    /// Installed shims in `ModClassLoader`.
    pub installed_shims: usize,
    /// Platform library classes indexed from `--libs` (0 if `--libs` omitted).
    pub lib_indexed_classes: usize,
    /// Subset of `lib_indexed_classes` indexed from `.jmod` archives.
    pub jmod_indexed_classes: usize,
    /// Unique external `(owner, name, desc)` references counted per jar, grouped
    /// by structural category.
    pub refs_pack_sibling: usize,
    pub refs_shimmed: usize,
    pub refs_client_only: usize,
    pub refs_jdk_stdlib: usize,
    pub refs_jdk_stdlib_in_jmods: usize,
    pub refs_platform_liftable: usize,
    pub refs_platform_liftable_in_libs: usize,
    pub refs_thin_host_boundary: usize,
    /// Top missing JDK standard-library methods ranked by distinct mods unlocked.
    pub top_jdk_stdlib_methods: Vec<ParetoEntry>,
    /// Top missing platform classes ranked by distinct mods unlocked (direct
    /// bytecode lifting candidates to replace manual Rust shims).
    pub top_liftable_classes: Vec<ParetoEntry>,
    /// Top missing thin host-boundary methods ranked by distinct mods unlocked.
    pub top_host_boundary_methods: Vec<ParetoEntry>,
    /// Top missing thin host-boundary owner classes ranked by distinct mods.
    pub top_host_boundary_classes: Vec<ParetoEntry>,
    /// Top unsupported JVM opcodes ranked by distinct mods unlocked.
    pub top_unsupported_opcodes: Vec<ParetoEntry>,
    /// Whole-pack handshake / config / registry / data-map structural census.
    pub handshake: HandshakeCensus,
    /// Wall-clock duration in milliseconds.
    pub elapsed_ms: u64,
}

/// Options controlling [`scan_pack_gaps`].
#[derive(Debug, Clone, Default)]
pub struct PackGapOptions {
    /// Repeatable loader/Minecraft `libraries/` and JDK `jmods/` directories
    /// to measure how many liftable platform and JDK classes are already
    /// available as real `.class` entries.
    pub libs_dirs: Vec<PathBuf>,
    /// Maximum entries kept per Pareto table (default 15).
    pub top_n: usize,
}

#[derive(Default)]
struct JarScanData {
    ok: bool,
    classes_parsed: usize,
    classes_skipped: usize,
    methods_scanned: usize,
    defined_classes: HashSet<String>,
    external_calls: HashSet<(String, String, String)>,
    unsupported_opcodes: HashSet<u8>,
    opcode_hits: HashMap<u8, usize>,
    has_config_reg: bool,
    has_data_map: bool,
    has_custom_payload: bool,
    has_deferred_register: bool,
    has_mixin: bool,
    toml_literals: BTreeSet<String>,
}

/// Built-in bootstrap methods handled natively by `ModClassLoader`.
fn is_builtin_bsm(owner: &str, name: &str) -> bool {
    matches!(
        (owner, name),
        ("java/lang/invoke/LambdaMetafactory", "metafactory" | "altMetafactory")
            | ("java/lang/invoke/StringConcatFactory", "makeConcatWithConstants" | "makeConcat")
            | ("java/lang/runtime/ObjectMethods", "bootstrap")
    )
}

/// Whether `owner` belongs to client-only rendering/windowing/GUI packages.
fn is_client_only_owner(owner: &str) -> bool {
    owner.starts_with("net/minecraft/client/")
        || owner.starts_with("com/mojang/blaze3d/")
        || owner.starts_with("org/lwjgl/")
        || owner.starts_with("net/neoforged/neoforge/client/")
        || owner.starts_with("net/minecraftforge/client/")
        || owner.starts_with("net/fabricmc/fabric/api/client/")
        || owner.starts_with("java/awt/")
        || owner.starts_with("javax/swing/")
}

/// Whether `owner` belongs to the thin stateful native host boundary that
/// belongs in Rust (world/chunks/blocks/entities/capabilities/networking/
/// registries/config/events/disk I/O/threading) rather than lifted Java.
pub fn is_thin_host_boundary_owner(owner: &str) -> bool {
    // Low-level OS / I/O / threading / reflection / process boundary.
    if owner.starts_with("java/io/")
        || owner.starts_with("java/nio/file/")
        || owner.starts_with("java/nio/channels/")
        || owner.starts_with("java/net/")
        || owner.starts_with("java/lang/reflect/")
        || owner.starts_with("java/lang/invoke/")
        || owner.starts_with("java/util/concurrent/")
        || matches!(
            owner,
            "java/lang/System"
                | "java/lang/Runtime"
                | "java/lang/Thread"
                | "java/lang/Class"
                | "java/lang/ClassLoader"
        )
    {
        return true;
    }

    // Minecraft stateful server/world/entity/network/registry host boundary.
    if owner.starts_with("net/minecraft/server/")
        || owner.starts_with("net/minecraft/network/")
        || owner.starts_with("net/minecraft/world/level/Level")
        || owner.starts_with("net/minecraft/world/level/ServerLevel")
        || owner.starts_with("net/minecraft/world/level/WorldGenLevel")
        || owner.starts_with("net/minecraft/world/level/BlockGetter")
        || owner.starts_with("net/minecraft/world/level/LevelAccessor")
        || owner.starts_with("net/minecraft/world/level/LevelReader")
        || owner.starts_with("net/minecraft/world/level/LevelWriter")
        || owner.starts_with("net/minecraft/world/level/chunk/")
        || owner.starts_with("net/minecraft/world/level/block/entity/")
        || owner.starts_with("net/minecraft/world/level/storage/")
        || owner.starts_with("net/minecraft/world/entity/")
        || owner.starts_with("net/minecraft/world/inventory/")
        || owner.starts_with("net/minecraft/world/Container")
        || owner.starts_with("net/minecraft/core/Registry")
        || owner.starts_with("net/minecraft/core/registries/")
        || owner.starts_with("net/minecraft/commands/")
    {
        return true;
    }

    // Loader lifecycle / event bus / capability / network / config host boundary.
    if owner.starts_with("net/neoforged/bus/")
        || owner.starts_with("net/neoforged/fml/")
        || owner.starts_with("net/neoforged/neoforge/capabilities/")
        || owner.starts_with("net/neoforged/neoforge/items/")
        || owner.starts_with("net/neoforged/neoforge/fluids/capability/")
        || owner.starts_with("net/neoforged/neoforge/energy/")
        || owner.starts_with("net/neoforged/neoforge/network/")
        || owner.starts_with("net/neoforged/neoforge/registries/")
        || owner.starts_with("net/neoforged/neoforge/event/")
        || owner.starts_with("net/neoforged/neoforge/common/ModConfigSpec")
        || owner.starts_with("net/minecraftforge/event")
        || owner.starts_with("net/minecraftforge/fml/")
        || owner.starts_with("net/minecraftforge/network/")
        || owner.starts_with("net/minecraftforge/registries/")
        || owner.starts_with("net/minecraftforge/common/capabilities/")
        || owner.starts_with("net/fabricmc/fabric/api/networking/")
        || owner.starts_with("net/fabricmc/fabric/api/event/")
        || owner.starts_with("net/fabricmc/loader/")
    {
        return true;
    }

    false
}

/// Whether `opcode` is supported by MC Hyper's pure-Rust bytecode interpreter.
pub fn is_supported_interpreter_opcode(op: u8) -> bool {
    matches!(
        op,
        0x00..=0x35       // nop, constants, loads, array loads
        | 0x36..=0x56     // stores, array stores
        | 0x57..=0x5F     // pop, dup*, swap
        | 0x60..=0x84     // arithmetic, shifts, bitops, iinc
        | 0x85..=0x93     // numeric conversions
        | 0x94..=0xA6     // comparisons & conditional branches
        | 0xA7            // goto
        | 0xAA..=0xAB     // tableswitch, lookupswitch
        | 0xAC..=0xB1     // returns
        | 0xB2..=0xBA     // get/put static/field, invoke*, invokedynamic
        | 0xBB..=0xBF     // new, newarray, anewarray, arraylength, athrow
        | 0xC0..=0xC1     // checkcast, instanceof
        | 0xC2..=0xC3     // monitorenter, monitorexit
        | 0xC4..=0xC7     // wide, multianewarray, ifnull, ifnonnull
        | 0xC8            // goto_w
    )
}

/// Human-readable JVM opcode mnemonic for Pareto reports.
pub fn opcode_mnemonic(op: u8) -> &'static str {
    match op {
        0xA8 => "jsr",
        0xA9 => "ret",
        0xC9 => "jsr_w",
        0xCA => "breakpoint",
        0xFE => "impdep1",
        0xFF => "impdep2",
        _ => "unknown",
    }
}

/// Walks JVM bytecode accurately (skipping operands, wide, tableswitch,
/// lookupswitch) and records any opcode unsupported by the interpreter.
fn scan_method_opcodes(
    code: &[u8],
    unsupported: &mut HashSet<u8>,
    hits: &mut HashMap<u8, usize>,
) {
    let mut pc = 0usize;
    let len = code.len();
    while pc < len {
        let op = code[pc];
        if !is_supported_interpreter_opcode(op) {
            unsupported.insert(op);
            *hits.entry(op).or_insert(0) += 1;
        }
        let step = match op {
            // 1-byte instructions
            0x00..=0x0F
            | 0x1A..=0x35
            | 0x3B..=0x83
            | 0x85..=0x98
            | 0xAC..=0xB1
            | 0xBE
            | 0xBF
            | 0xC2
            | 0xC3 => 1,
            // 2-byte instructions
            0x10 | 0x12 | 0x15..=0x19 | 0x36..=0x3A | 0xA9 | 0xBC => 2,
            // 3-byte instructions
            0x11
            | 0x13
            | 0x14
            | 0x84
            | 0x99..=0xA8
            | 0xB2..=0xB8
            | 0xBB
            | 0xBD
            | 0xC0
            | 0xC1
            | 0xC6
            | 0xC7 => 3,
            // 4-byte instructions
            0xC5 => 4, // multianewarray
            // 5-byte instructions
            0xB9 | 0xBA | 0xC8 | 0xC9 => 5, // invokeinterface, invokedynamic, goto_w, jsr_w
            // wide prefix
            0xC4 => {
                if pc + 1 < len && code[pc + 1] == 0x84 {
                    6 // wide iinc
                } else {
                    4
                }
            }
            // tableswitch
            0xAA => {
                let pad = (4 - ((pc + 1) % 4)) % 4;
                let base = pc + 1 + pad;
                if base + 12 <= len {
                    let low = i32::from_be_bytes([
                        code[base + 4],
                        code[base + 5],
                        code[base + 6],
                        code[base + 7],
                    ]);
                    let high = i32::from_be_bytes([
                        code[base + 8],
                        code[base + 9],
                        code[base + 10],
                        code[base + 11],
                    ]);
                    let count = high.checked_sub(low).and_then(|d| d.checked_add(1));
                    if let Some(c) = count.filter(|&c| c >= 0) {
                        let jump_bytes = (c as usize).saturating_mul(4);
                        base.saturating_add(12).saturating_add(jump_bytes).saturating_sub(pc)
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            // lookupswitch
            0xAB => {
                let pad = (4 - ((pc + 1) % 4)) % 4;
                let base = pc + 1 + pad;
                if base + 8 <= len {
                    let npairs = i32::from_be_bytes([
                        code[base + 4],
                        code[base + 5],
                        code[base + 6],
                        code[base + 7],
                    ]);
                    if npairs >= 0 {
                        let pair_bytes = (npairs as usize).saturating_mul(8);
                        base.saturating_add(8).saturating_add(pair_bytes).saturating_sub(pc)
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            _ => 1,
        };
        if step == 0 {
            break;
        }
        pc = pc.saturating_add(step);
    }
}

fn looks_like_config_toml_literal(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.len() < 6 || trimmed.len() > 96 || !trimmed.ends_with(".toml") {
        return false;
    }
    if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains(' ') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with("mods.toml")
        || lower.ends_with("neoforge.mods.toml")
        || lower.ends_with("client.toml")
        || lower.ends_with("-client.toml")
        || lower.ends_with("_client.toml")
        || lower.ends_with("common.toml")
        || lower.ends_with("-common.toml")
        || lower.ends_with("_common.toml")
        || lower.ends_with("startup.toml")
        || lower.ends_with("-startup.toml")
        || lower.ends_with("_startup.toml")
    {
        return false;
    }
    trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

fn scan_one_jar(path: &Path) -> JarScanData {
    let mut data = JarScanData::default();
    let Ok(bytes) = fs::read(path) else {
        return data;
    };
    let Ok(entries) = extract_jar_classes(&bytes) else {
        return data;
    };
    data.ok = true;
    for (_entry_name, class_bytes) in entries {
        let Ok(parsed) = parse_class(&class_bytes) else {
            data.classes_skipped += 1;
            continue;
        };
        data.classes_parsed += 1;
        data.defined_classes.insert(parsed.name.clone());

        let mut class_registers_config = false;
        let mut class_toml_candidates: Vec<String> = Vec::new();

        for entry in &parsed.cp {
            match entry {
                CpEntry::Methodref {
                    class,
                    name_and_type,
                }
                | CpEntry::InterfaceMethodref {
                    class,
                    name_and_type,
                } => {
                    let Some(owner) = parsed.class_name(*class) else {
                        continue;
                    };
                    if owner.starts_with('[') {
                        continue;
                    }
                    let Some((name, desc)) = parsed.name_and_type(*name_and_type) else {
                        continue;
                    };
                    if (owner.ends_with("ModContainer") || owner.ends_with("ModLoadingContext"))
                        && name == "registerConfig"
                    {
                        data.has_config_reg = true;
                        class_registers_config = true;
                    }
                    if owner.contains("DataMapType") || owner.contains("RegisterDataMapTypesEvent") {
                        data.has_data_map = true;
                    }
                    if owner.contains("CustomPacketPayload")
                        || owner.contains("PayloadRegistrar")
                        || owner.contains("PacketDistributor")
                    {
                        data.has_custom_payload = true;
                    }
                    if owner.contains("DeferredRegister") {
                        data.has_deferred_register = true;
                    }
                    data.external_calls
                        .insert((owner.to_owned(), name.to_owned(), desc.to_owned()));
                }
                CpEntry::Class(idx) => {
                    if let Some(cname) = parsed.utf8(*idx) {
                        if cname.starts_with("org/spongepowered/asm/mixin/") {
                            data.has_mixin = true;
                        }
                        if cname.contains("DataMapType") {
                            data.has_data_map = true;
                        }
                        if cname.contains("CustomPacketPayload") {
                            data.has_custom_payload = true;
                        }
                    }
                }
                CpEntry::Utf8(s) if looks_like_config_toml_literal(s) => {
                    class_toml_candidates.push(s.clone());
                }
                _ => {}
            }
        }

        if class_registers_config {
            for candidate in class_toml_candidates {
                data.toml_literals.insert(candidate);
            }
        }

        for method in &parsed.methods {
            if let Some(code) = &method.code {
                data.methods_scanned += 1;
                scan_method_opcodes(
                    &code.code,
                    &mut data.unsupported_opcodes,
                    &mut data.opcode_hits,
                );
            }
        }
    }
    scan_nested_jar_classes(&bytes, &mut data);
    data
}

const MAX_NESTED_JAR_BYTES: usize = 32 * 1024 * 1024;

/// Adds class names defined inside bundled Jar-in-Jar archives
/// (`META-INF/jarjar/*.jar`, `META-INF/jars/*.jar`) to `defined_classes`
/// so sibling resolution does not report false unindexed gaps. Only the
/// nested `.jar` payloads are inflated; their own ZIP central directories
/// are parsed directly for `.class` entry names without decompressing or
/// parsing any nested class bytecode.
fn scan_nested_jar_classes(jar_bytes: &[u8], data: &mut JarScanData) {
    let nested = extract_zip_entries_matching(jar_bytes, MAX_NESTED_JAR_BYTES, |name| {
        let lower = name.to_ascii_lowercase();
        (lower.starts_with("meta-inf/jarjar/") || lower.starts_with("meta-inf/jars/"))
            && lower.ends_with(".jar")
    });
    for (_name, nested_bytes) in nested {
        collect_zip_class_names(&nested_bytes, false, &mut data.defined_classes);
    }
}

fn zip_u16(bytes: &[u8], off: usize) -> Option<u16> {
    bytes
        .get(off..off + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn zip_u32(bytes: &[u8], off: usize) -> Option<u32> {
    bytes
        .get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Extracts ZIP entries accepted by `accept` (stored or raw-deflated)
/// without failing the whole archive on a single malformed entry.
fn extract_zip_entries_matching(
    archive: &[u8],
    max_entry_bytes: usize,
    accept: impl Fn(&str) -> bool,
) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    if archive.len() < 22 {
        return out;
    }
    let window_start = archive.len().saturating_sub(22 + 65_535);
    let mut pos = archive.len() - 22;
    let mut eocd = None;
    loop {
        if zip_u32(archive, pos) == Some(0x0605_4b50) {
            let comment_len = usize::from(zip_u16(archive, pos + 20).unwrap_or(0));
            if pos + 22 + comment_len <= archive.len() {
                eocd = Some(pos);
                break;
            }
        }
        if pos == window_start {
            break;
        }
        pos -= 1;
    }
    let Some(eocd) = eocd else {
        return out;
    };
    let count = usize::from(zip_u16(archive, eocd + 10).unwrap_or(0));
    let central_size = zip_u32(archive, eocd + 12).unwrap_or(0) as usize;
    let central_offset = zip_u32(archive, eocd + 16).unwrap_or(0) as usize;
    // Corrects central/local offsets when the ZIP stream has a prepended
    // header (such as the 4-byte JMOD magic).
    let offset_delta = eocd
        .saturating_sub(central_size)
        .saturating_sub(central_offset);
    let mut cursor = central_offset.saturating_add(offset_delta);
    for _ in 0..count {
        if zip_u32(archive, cursor) != Some(0x0201_4b50) {
            break;
        }
        let method = zip_u16(archive, cursor + 10).unwrap_or(0);
        let compressed_size = zip_u32(archive, cursor + 20).unwrap_or(0) as usize;
        let uncompressed_size = zip_u32(archive, cursor + 24).unwrap_or(0) as usize;
        let name_len = usize::from(zip_u16(archive, cursor + 28).unwrap_or(0));
        let extra_len = usize::from(zip_u16(archive, cursor + 30).unwrap_or(0));
        let comment_len = usize::from(zip_u16(archive, cursor + 32).unwrap_or(0));
        let local_offset =
            (zip_u32(archive, cursor + 42).unwrap_or(0) as usize).saturating_add(offset_delta);
        let name_start = cursor + 46;
        let Some(name_bytes) = archive.get(name_start..name_start + name_len) else {
            break;
        };
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        cursor = name_start + name_len + extra_len + comment_len;
        if !accept(&name) || uncompressed_size > max_entry_bytes {
            continue;
        }
        let Some(link) = archive.get(local_offset..local_offset + 30) else {
            continue;
        };
        if u32::from_le_bytes([link[0], link[1], link[2], link[3]]) != 0x0403_4b50 {
            continue;
        }
        let local_name_len = usize::from(u16::from_le_bytes([link[26], link[27]]));
        let local_extra_len = usize::from(u16::from_le_bytes([link[28], link[29]]));
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let Some(data) = archive.get(data_start..data_start + compressed_size) else {
            continue;
        };
        let entry_bytes = match method {
            0 => data.to_vec(),
            8 => {
                let Some(buf) = inflate_raw(data, uncompressed_size) else {
                    continue;
                };
                buf
            }
            _ => continue,
        };
        if entry_bytes.len() != uncompressed_size {
            continue;
        }
        out.push((name, entry_bytes));
    }
    out
}

struct DeflateBits<'a> {
    data: &'a [u8],
    byte: usize,
    bit: u8,
}

impl<'a> DeflateBits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte: 0,
            bit: 0,
        }
    }

    fn read_bit(&mut self) -> Option<u32> {
        let byte = *self.data.get(self.byte)?;
        let value = (byte >> self.bit) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.byte += 1;
        }
        Some(u32::from(value))
    }

    fn read_bits(&mut self, count: u8) -> Option<u32> {
        let mut value = 0u32;
        for shift in 0..count {
            value |= self.read_bit()? << shift;
        }
        Some(value)
    }

    fn align_to_byte(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.byte += 1;
        }
    }

    fn read_u16_le(&mut self) -> Option<u16> {
        self.align_to_byte();
        let lo = *self.data.get(self.byte)?;
        let hi = *self.data.get(self.byte + 1)?;
        self.byte += 2;
        Some(u16::from_le_bytes([lo, hi]))
    }
}

struct HuffmanTable {
    codes: HashMap<(u8, u16), u16>,
}

impl HuffmanTable {
    fn new(lengths: &[u8]) -> Option<Self> {
        let mut bl_count = [0u16; 16];
        for &len in lengths {
            if len > 15 {
                return None;
            }
            if len > 0 {
                bl_count[usize::from(len)] += 1;
            }
        }
        let mut next_code = [0u16; 16];
        let mut code = 0u32;
        for bits in 1..=15usize {
            code = (code + u32::from(bl_count[bits - 1])) << 1;
            next_code[bits] = u16::try_from(code).ok()?;
        }
        let mut codes = HashMap::with_capacity(lengths.len());
        for (symbol, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let slot = next_code[usize::from(len)];
            next_code[usize::from(len)] = slot.checked_add(1)?;
            codes.insert((len, slot), u16::try_from(symbol).ok()?);
        }
        Some(Self { codes })
    }

    fn decode(&self, bits: &mut DeflateBits<'_>) -> Option<u16> {
        let mut code = 0u16;
        for len in 1..=15u8 {
            code = (code << 1) | u16::try_from(bits.read_bit()?).ok()?;
            if let Some(&symbol) = self.codes.get(&(len, code)) {
                return Some(symbol);
            }
        }
        None
    }
}

/// Minimal pure-Rust raw DEFLATE decoder used only for nested archive
/// entries (no external compression crate in the server crate).
fn inflate_raw(data: &[u8], expected_size: usize) -> Option<Vec<u8>> {
    let mut bits = DeflateBits::new(data);
    let mut out = Vec::with_capacity(expected_size.min(1 << 20));
    loop {
        let final_block = bits.read_bit()?;
        let block_type = bits.read_bits(2)?;
        match block_type {
            0 => {
                let len = bits.read_u16_le()?;
                let nlen = bits.read_u16_le()?;
                if len != !nlen {
                    return None;
                }
                let count = usize::from(len);
                let start = bits.byte;
                let end = start.checked_add(count)?;
                let slice = bits.data.get(start..end)?;
                if out.len().checked_add(count)? > expected_size {
                    return None;
                }
                out.extend_from_slice(slice);
                bits.byte = end;
            }
            1 => {
                let mut lit_lengths = [0u8; 288];
                for (symbol, len) in lit_lengths.iter_mut().enumerate() {
                    *len = match symbol {
                        0..=143 => 8,
                        144..=255 => 9,
                        256..=279 => 7,
                        _ => 8,
                    };
                }
                let lit = HuffmanTable::new(&lit_lengths)?;
                let dist = HuffmanTable::new(&[5u8; 32])?;
                decode_deflate_block(&lit, &dist, &mut bits, &mut out, expected_size)?;
            }
            2 => {
                let hlit = bits.read_bits(5)? as usize + 257;
                let hdist = bits.read_bits(5)? as usize + 1;
                let hclen = bits.read_bits(4)? as usize + 4;
                if hlit > 286 || hdist > 32 {
                    return None;
                }
                const CL_ORDER: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut cl_lengths = [0u8; 19];
                for &slot in CL_ORDER.iter().take(hclen) {
                    cl_lengths[slot] = bits.read_bits(3)? as u8;
                }
                let cl_tree = HuffmanTable::new(&cl_lengths)?;
                let total = hlit + hdist;
                let mut lengths = Vec::with_capacity(total);
                while lengths.len() < total {
                    let sym = cl_tree.decode(&mut bits)?;
                    match sym {
                        0..=15 => lengths.push(sym as u8),
                        16 => {
                            let prev = *lengths.last()?;
                            let repeat = bits.read_bits(2)? as usize + 3;
                            if lengths.len() + repeat > total {
                                return None;
                            }
                            let new_len = lengths.len() + repeat;
                            lengths.resize(new_len, prev);
                        }
                        17 => {
                            let repeat = bits.read_bits(3)? as usize + 3;
                            if lengths.len() + repeat > total {
                                return None;
                            }
                            let new_len = lengths.len() + repeat;
                            lengths.resize(new_len, 0);
                        }
                        18 => {
                            let repeat = bits.read_bits(7)? as usize + 11;
                            if lengths.len() + repeat > total {
                                return None;
                            }
                            let new_len = lengths.len() + repeat;
                            lengths.resize(new_len, 0);
                        }
                        _ => return None,
                    }
                }
                let lit = HuffmanTable::new(&lengths[..hlit])?;
                let dist = HuffmanTable::new(&lengths[hlit..])?;
                decode_deflate_block(&lit, &dist, &mut bits, &mut out, expected_size)?;
            }
            _ => return None,
        }
        if final_block == 1 {
            break;
        }
    }
    Some(out)
}

fn decode_deflate_block(
    lit: &HuffmanTable,
    dist: &HuffmanTable,
    bits: &mut DeflateBits<'_>,
    out: &mut Vec<u8>,
    expected_size: usize,
) -> Option<()> {
    const LENGTH_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LENGTH_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    loop {
        let sym = lit.decode(bits)?;
        match sym {
            0..=255 => {
                if out.len() >= expected_size {
                    return None;
                }
                out.push(sym as u8);
            }
            256 => return Some(()),
            257..=285 => {
                let idx = usize::from(sym - 257);
                let length =
                    usize::from(LENGTH_BASE[idx]) + bits.read_bits(LENGTH_EXTRA[idx])? as usize;
                let dist_sym = usize::from(dist.decode(bits)?);
                if dist_sym >= DIST_BASE.len() {
                    return None;
                }
                let distance = usize::from(DIST_BASE[dist_sym])
                    + bits.read_bits(DIST_EXTRA[dist_sym])? as usize;
                if distance == 0 || distance > out.len() {
                    return None;
                }
                if out.len().checked_add(length)? > expected_size {
                    return None;
                }
                for _ in 0..length {
                    let byte = out[out.len() - distance];
                    out.push(byte);
                }
            }
            _ => return None,
        }
    }
}

fn collect_archives_recursive(dir: &Path, out: &mut Vec<PathBuf>, include_jmod: bool) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_archives_recursive(&path, out, include_jmod);
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let is_jar = ext.eq_ignore_ascii_case("jar");
        let is_jmod = include_jmod && ext.eq_ignore_ascii_case("jmod");
        if is_jar || is_jmod {
            out.push(path);
        }
    }
}

fn collect_jars_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    collect_archives_recursive(dir, out, false);
}

/// Indexed library class names split into the full set and the `.jmod`
/// subset so JDK standard-library coverage can be reported separately.
#[derive(Default)]
struct LibraryClassIndex {
    all: HashSet<String>,
    jmod: HashSet<String>,
}

/// Scans only the ZIP central directory of each `.jar` and `.jmod` under
/// `libs_dir` to collect every available `.class` internal name without
/// decompressing entry bodies — completes in milliseconds across an entire
/// NeoForge `libraries/`.
pub fn index_library_class_names(libs_dir: &Path) -> HashSet<String> {
    index_library_dirs(&[libs_dir.to_path_buf()]).all
}

/// Indexes every `.jar` and `.jmod` across all `libs_dirs` in parallel,
/// tracking which class names came from `.jmod` archives.
fn index_library_dirs(libs_dirs: &[PathBuf]) -> LibraryClassIndex {
    let mut jar_paths = Vec::new();
    for dir in libs_dirs {
        collect_archives_recursive(dir, &mut jar_paths, true);
    }
    jar_paths.sort();
    jar_paths.dedup();
    if jar_paths.is_empty() {
        return LibraryClassIndex::default();
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 16)
        .min(jar_paths.len());
    let chunk_size = jar_paths.len().div_ceil(workers);
    let mut index = LibraryClassIndex::default();

    std::thread::scope(|scope| {
        let handles: Vec<_> = jar_paths
            .chunks(chunk_size)
            .map(|chunk| {
                scope.spawn(move || {
                    let mut all = HashSet::new();
                    let mut jmod = HashSet::new();
                    for path in chunk {
                        let is_jmod = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("jmod"));
                        if let Ok(bytes) = fs::read(path) {
                            if is_jmod {
                                collect_zip_class_names(&bytes, true, &mut jmod);
                            } else {
                                collect_zip_class_names(&bytes, false, &mut all);
                            }
                        }
                    }
                    all.extend(jmod.iter().cloned());
                    (all, jmod)
                })
            })
            .collect();
        for handle in handles {
            if let Ok((all_part, jmod_part)) = handle.join() {
                index.all.extend(all_part);
                index.jmod.extend(jmod_part);
            }
        }
    });
    index
}

/// Fast zero-decompression ZIP central directory class-name reader.
fn collect_zip_class_names(archive_bytes: &[u8], jmod_layout: bool, out: &mut HashSet<String>) {
    if archive_bytes.len() < 22 {
        return;
    }
    let window_start = archive_bytes.len().saturating_sub(22 + 65_535);
    let mut pos = archive_bytes.len() - 22;
    let mut eocd = None;
    loop {
        if archive_bytes[pos..pos + 4] == [0x50, 0x4b, 0x05, 0x06] {
            let comment_len =
                u16::from_le_bytes([archive_bytes[pos + 20], archive_bytes[pos + 21]]) as usize;
            if pos + 22 + comment_len <= archive_bytes.len() {
                eocd = Some(pos);
                break;
            }
        }
        if pos == window_start {
            break;
        }
        pos -= 1;
    }
    let Some(eocd) = eocd else {
        return;
    };
    let count = u16::from_le_bytes([archive_bytes[eocd + 10], archive_bytes[eocd + 11]]) as usize;
    let central_size = u32::from_le_bytes([
        archive_bytes[eocd + 12],
        archive_bytes[eocd + 13],
        archive_bytes[eocd + 14],
        archive_bytes[eocd + 15],
    ]) as usize;
    let central_offset = u32::from_le_bytes([
        archive_bytes[eocd + 16],
        archive_bytes[eocd + 17],
        archive_bytes[eocd + 18],
        archive_bytes[eocd + 19],
    ]) as usize;
    // Corrects for prepended archive headers such as JMOD's 4-byte magic.
    let offset_delta = eocd
        .saturating_sub(central_size)
        .saturating_sub(central_offset);
    let mut cursor = central_offset.saturating_add(offset_delta);
    for _ in 0..count {
        if cursor + 46 > archive_bytes.len() {
            break;
        }
        if archive_bytes[cursor..cursor + 4] != [0x50, 0x4b, 0x01, 0x02] {
            break;
        }
        let name_len =
            u16::from_le_bytes([archive_bytes[cursor + 28], archive_bytes[cursor + 29]]) as usize;
        let extra_len =
            u16::from_le_bytes([archive_bytes[cursor + 30], archive_bytes[cursor + 31]]) as usize;
        let comment_len =
            u16::from_le_bytes([archive_bytes[cursor + 32], archive_bytes[cursor + 33]]) as usize;
        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        if name_end > archive_bytes.len() {
            break;
        }
        if let Ok(raw_name) = std::str::from_utf8(&archive_bytes[name_start..name_end]) {
            let name = if jmod_layout {
                raw_name.strip_prefix("classes/").unwrap_or("")
            } else if raw_name.starts_with("META-INF/") {
                ""
            } else {
                raw_name
            };
            if let Some(stripped) = name.strip_suffix(".class")
                && !stripped.ends_with("module-info")
            {
                out.insert(stripped.to_owned());
            }
        }
        cursor = name_end + extra_len + comment_len;
    }
}

fn rank_pareto(
    map: HashMap<String, (usize, usize)>,
    lib_classes: &HashSet<String>,
    top_n: usize,
    key_is_owner: bool,
) -> Vec<ParetoEntry> {
    let mut rows: Vec<ParetoEntry> = map
        .into_iter()
        .map(|(key, (mods_unlocked, total_refs))| {
            let owner = if key_is_owner {
                key.as_str()
            } else {
                key.split('.').next().unwrap_or("")
            };
            let present_in_libs = lib_classes.contains(owner);
            ParetoEntry {
                key,
                mods_unlocked,
                total_refs,
                present_in_libs,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.mods_unlocked
            .cmp(&a.mods_unlocked)
            .then_with(|| b.total_refs.cmp(&a.total_refs))
            .then_with(|| a.key.cmp(&b.key))
    });
    rows.truncate(top_n);
    rows
}

/// Scans every `.jar` inside `target_dir` (accepting either a pack root
/// containing `mods/` or a directory of `.jar` files directly) in parallel
/// and returns a deterministic whole-pack Pareto gap census.
pub fn scan_pack_gaps(target_dir: &Path, options: &PackGapOptions) -> Result<PackGapCensus, String> {
    let started = Instant::now();
    let mods_dir = if target_dir.join("mods").is_dir() {
        target_dir.join("mods")
    } else {
        target_dir.to_path_buf()
    };
    if !mods_dir.is_dir() {
        return Err(format!("mods directory not found: {}", mods_dir.display()));
    }

    let mut jar_paths = Vec::new();
    collect_jars_recursive(&mods_dir, &mut jar_paths);
    jar_paths.sort();

    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    let shim_keys: HashSet<(String, String, String)> =
        loader.registered_shim_keys().into_iter().collect();
    let installed_shims = shim_keys.len();

    let library_classes = index_library_dirs(&options.libs_dirs);
    let lib_classes = library_classes.all;
    let jmod_classes = library_classes.jmod;

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(jar_paths.len().max(1));
    let chunk_size = jar_paths.len().div_ceil(workers);

    let mut per_jar: Vec<JarScanData> = Vec::with_capacity(jar_paths.len());
    if !jar_paths.is_empty() {
        std::thread::scope(|scope| {
            let handles: Vec<_> = jar_paths
                .chunks(chunk_size)
                .map(|chunk| {
                    scope.spawn(move || {
                        chunk
                            .iter()
                            .map(|path| scan_one_jar(path))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for handle in handles {
                if let Ok(batch) = handle.join() {
                    per_jar.extend(batch);
                }
            }
        });
    }

    // Union of every class defined across the whole pack (sibling resolution).
    let mut all_pack_classes: HashSet<String> = HashSet::new();
    let mut jars_failed = 0usize;
    let mut classes_parsed = 0usize;
    let mut classes_skipped = 0usize;
    let mut methods_scanned = 0usize;
    let mut handshake = HandshakeCensus::default();
    let mut all_toml_literals: BTreeSet<String> = BTreeSet::new();

    for jar in &per_jar {
        if !jar.ok {
            jars_failed += 1;
            continue;
        }
        classes_parsed += jar.classes_parsed;
        classes_skipped += jar.classes_skipped;
        methods_scanned += jar.methods_scanned;
        for c in &jar.defined_classes {
            all_pack_classes.insert(c.clone());
        }
        if jar.has_config_reg {
            handshake.config_register_mods += 1;
        }
        if jar.has_data_map {
            handshake.data_map_mods += 1;
        }
        if jar.has_custom_payload {
            handshake.custom_payload_mods += 1;
        }
        if jar.has_deferred_register {
            handshake.deferred_register_mods += 1;
        }
        if jar.has_mixin {
            handshake.mixin_mods += 1;
        }
        for lit in &jar.toml_literals {
            all_toml_literals.insert(lit.clone());
        }
    }
    handshake.extracted_toml_literals = all_toml_literals.into_iter().collect();

    let mut refs_pack_sibling = 0usize;
    let mut refs_shimmed = 0usize;
    let mut refs_client_only = 0usize;
    let mut refs_jdk_stdlib = 0usize;
    let mut refs_jdk_stdlib_in_jmods = 0usize;
    let mut refs_platform_liftable = 0usize;
    let mut refs_platform_liftable_in_libs = 0usize;
    let mut refs_thin_host_boundary = 0usize;

    // key -> (distinct_mods, total_refs)
    let mut jdk_method_counts: HashMap<String, (usize, usize)> = HashMap::new();
    let mut liftable_class_counts: HashMap<String, (usize, usize)> = HashMap::new();
    let mut host_method_counts: HashMap<String, (usize, usize)> = HashMap::new();
    let mut host_class_counts: HashMap<String, (usize, usize)> = HashMap::new();
    let mut opcode_counts: HashMap<String, (usize, usize)> = HashMap::new();

    for jar in &per_jar {
        if !jar.ok {
            continue;
        }
        let mut jar_liftable_owners: HashMap<&str, usize> = HashMap::new();
        let mut jar_host_owners: HashMap<&str, usize> = HashMap::new();

        for call in &jar.external_calls {
            let (owner, name, desc) = call;
            if jar.defined_classes.contains(owner) {
                continue;
            }
            if all_pack_classes.contains(owner) {
                refs_pack_sibling += 1;
                continue;
            }
            if is_client_only_owner(owner) {
                refs_client_only += 1;
                continue;
            }
            if shim_keys.contains(call) || is_builtin_bsm(owner, name) {
                refs_shimmed += 1;
                continue;
            }
            if is_thin_host_boundary_owner(owner) {
                refs_thin_host_boundary += 1;
                let sig = format!("{owner}.{name}:{desc}");
                let entry = host_method_counts.entry(sig).or_insert((0, 0));
                entry.0 += 1;
                entry.1 += 1;
                *jar_host_owners.entry(owner.as_str()).or_insert(0) += 1;
            } else if owner.starts_with("java/")
                || owner.starts_with("javax/")
                || owner.starts_with("jdk/")
                || owner.starts_with("sun/")
            {
                refs_jdk_stdlib += 1;
                if jmod_classes.contains(owner) {
                    refs_jdk_stdlib_in_jmods += 1;
                }
                let sig = format!("{owner}.{name}:{desc}");
                let entry = jdk_method_counts.entry(sig).or_insert((0, 0));
                entry.0 += 1;
                entry.1 += 1;
            } else {
                refs_platform_liftable += 1;
                if lib_classes.contains(owner) {
                    refs_platform_liftable_in_libs += 1;
                }
                *jar_liftable_owners.entry(owner.as_str()).or_insert(0) += 1;
            }
        }

        for (owner, calls) in jar_liftable_owners {
            let entry = liftable_class_counts.entry(owner.to_owned()).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += calls;
        }
        for (owner, calls) in jar_host_owners {
            let entry = host_class_counts.entry(owner.to_owned()).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += calls;
        }
        for (&op, &hits) in &jar.opcode_hits {
            let key = format!("0x{op:02X} {}", opcode_mnemonic(op));
            let entry = opcode_counts.entry(key).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += hits;
        }
    }

    let top_n = if options.top_n == 0 { 15 } else { options.top_n };

    Ok(PackGapCensus {
        scanned_dir: mods_dir.display().to_string(),
        jars_scanned: jar_paths.len().saturating_sub(jars_failed),
        jars_failed,
        classes_parsed,
        classes_skipped,
        methods_scanned,
        pack_defined_classes: all_pack_classes.len(),
        installed_shims,
        lib_indexed_classes: lib_classes.len(),
        jmod_indexed_classes: jmod_classes.len(),
        refs_pack_sibling,
        refs_shimmed,
        refs_client_only,
        refs_jdk_stdlib,
        refs_jdk_stdlib_in_jmods,
        refs_platform_liftable,
        refs_platform_liftable_in_libs,
        refs_thin_host_boundary,
        top_jdk_stdlib_methods: rank_pareto(jdk_method_counts, &lib_classes, top_n, false),
        top_liftable_classes: rank_pareto(liftable_class_counts, &lib_classes, top_n, true),
        top_host_boundary_methods: rank_pareto(host_method_counts, &lib_classes, top_n, false),
        top_host_boundary_classes: rank_pareto(host_class_counts, &lib_classes, top_n, true),
        top_unsupported_opcodes: rank_pareto(opcode_counts, &lib_classes, top_n, false),
        handshake,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

/// Formats a compact (`<=2 KB`) human-readable whole-pack Pareto report.
pub fn format_gap_census_report(c: &PackGapCensus) -> String {
    let server_refs = c.refs_pack_sibling
        + c.refs_shimmed
        + c.refs_jdk_stdlib
        + c.refs_platform_liftable
        + c.refs_thin_host_boundary;
    let jdk_stdlib_missing = c
        .refs_jdk_stdlib
        .saturating_sub(c.refs_jdk_stdlib_in_jmods);
    let instant_resolved = c.refs_pack_sibling
        + c.refs_shimmed
        + c.refs_platform_liftable_in_libs
        + c.refs_jdk_stdlib_in_jmods;
    let pct = |n: usize| -> f64 {
        if server_refs == 0 {
            0.0
        } else {
            (n as f64) * 100.0 / (server_refs as f64)
        }
    };
    let mut out = String::new();
    out.push_str(&format!(
        "Pack Gap Census: {} ({}ms)\n",
        c.scanned_dir, c.elapsed_ms
    ));
    out.push_str(&format!(
        "Pack: jars={} (failed={}) classes={} (pack_defined={}) methods={} shims={} lib_classes={} (jmod_classes={})\n",
        c.jars_scanned,
        c.jars_failed,
        c.classes_parsed,
        c.pack_defined_classes,
        c.methods_scanned,
        c.installed_shims,
        c.lib_indexed_classes,
        c.jmod_indexed_classes
    ));
    out.push_str(&format!(
        "Server Call Surface ({server_refs} per-jar refs; {} client-only excluded):\n  resolved_now={} ({:.1}% = shimmed {:.1}% + sibling {:.1}% + in_libs {:.1}% + jdk_in_jmods {:.1}%)\n  remaining_gaps: thin_host_boundary={} ({:.1}%)  jdk_stdlib={} ({:.1}%) [in_jmods={} missing={}]  other_unindexed={} ({:.1}%)\n",
        c.refs_client_only,
        instant_resolved,
        pct(instant_resolved),
        pct(c.refs_shimmed),
        pct(c.refs_pack_sibling),
        pct(c.refs_platform_liftable_in_libs),
        pct(c.refs_jdk_stdlib_in_jmods),
        c.refs_thin_host_boundary,
        pct(c.refs_thin_host_boundary),
        c.refs_jdk_stdlib,
        pct(jdk_stdlib_missing),
        c.refs_jdk_stdlib_in_jmods,
        jdk_stdlib_missing,
        c.refs_platform_liftable.saturating_sub(c.refs_platform_liftable_in_libs),
        pct(c.refs_platform_liftable.saturating_sub(c.refs_platform_liftable_in_libs)),
    ));
    out.push_str(&format!(
        "Handshake/Contract Footprint: config_reg={} data_maps={} custom_payloads={} deferred_reg={} mixins={} toml_literals={}\n",
        c.handshake.config_register_mods,
        c.handshake.data_map_mods,
        c.handshake.custom_payload_mods,
        c.handshake.deferred_register_mods,
        c.handshake.mixin_mods,
        c.handshake.extracted_toml_literals.len(),
    ));
    out.push_str("Top Platform Classes to Bytecode-Lift (ranked by mods unlocked):\n");
    for row in c.top_liftable_classes.iter().take(10) {
        let tag = if row.present_in_libs { " [in-libs]" } else { "" };
        out.push_str(&format!(
            "  {:>3} mods ({:>4} refs) {}{tag}\n",
            row.mods_unlocked, row.total_refs, row.key
        ));
    }
    out.push_str("Top Thin Host-Boundary Classes (ranked by mods unlocked):\n");
    for row in c.top_host_boundary_classes.iter().take(8) {
        out.push_str(&format!(
            "  {:>3} mods ({:>4} refs) {}\n",
            row.mods_unlocked, row.total_refs, row.key
        ));
    }
    out.push_str("Top Thin Host-Boundary Methods (ranked by mods unlocked):\n");
    for row in c.top_host_boundary_methods.iter().take(8) {
        out.push_str(&format!(
            "  {:>3} mods ({:>4} refs) {}\n",
            row.mods_unlocked, row.total_refs, row.key
        ));
    }
    if c.top_unsupported_opcodes.is_empty() {
        out.push_str("Unsupported Opcodes: 0 (100% opcode coverage across all scanned methods)\n");
    } else {
        out.push_str("Top Unsupported Opcodes (ranked by mods unlocked):\n");
        for row in c.top_unsupported_opcodes.iter().take(5) {
            out.push_str(&format!(
                "  {:>3} mods ({:>4} hits) {}\n",
                row.mods_unlocked, row.total_refs, row.key
            ));
        }
    }
    out
}

/// Serializes the census to deterministic JSON (no extra serde dependency in
/// `mchyper-server`).
pub fn format_gap_census_json(c: &PackGapCensus) -> String {
    fn esc(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for ch in s.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }
    fn fmt_rows(rows: &[ParetoEntry]) -> String {
        let items: Vec<String> = rows
            .iter()
            .map(|r| {
                format!(
                    "{{\"key\":{},\"mods_unlocked\":{},\"total_refs\":{},\"present_in_libs\":{}}}",
                    esc(&r.key),
                    r.mods_unlocked,
                    r.total_refs,
                    r.present_in_libs
                )
            })
            .collect();
        format!("[{}]", items.join(","))
    }
    let tomls: Vec<String> = c
        .handshake
        .extracted_toml_literals
        .iter()
        .map(|s| esc(s))
        .collect();
    let mut fields: BTreeMap<&str, String> = BTreeMap::new();
    fields.insert("scanned_dir", esc(&c.scanned_dir));
    fields.insert("jars_scanned", c.jars_scanned.to_string());
    fields.insert("jars_failed", c.jars_failed.to_string());
    fields.insert("classes_parsed", c.classes_parsed.to_string());
    fields.insert("classes_skipped", c.classes_skipped.to_string());
    fields.insert("methods_scanned", c.methods_scanned.to_string());
    fields.insert("pack_defined_classes", c.pack_defined_classes.to_string());
    fields.insert("installed_shims", c.installed_shims.to_string());
    fields.insert("lib_indexed_classes", c.lib_indexed_classes.to_string());
    fields.insert("jmod_indexed_classes", c.jmod_indexed_classes.to_string());
    fields.insert("refs_pack_sibling", c.refs_pack_sibling.to_string());
    fields.insert("refs_shimmed", c.refs_shimmed.to_string());
    fields.insert("refs_client_only", c.refs_client_only.to_string());
    fields.insert("refs_jdk_stdlib", c.refs_jdk_stdlib.to_string());
    fields.insert(
        "refs_jdk_stdlib_in_jmods",
        c.refs_jdk_stdlib_in_jmods.to_string(),
    );
    fields.insert("refs_platform_liftable", c.refs_platform_liftable.to_string());
    fields.insert(
        "refs_platform_liftable_in_libs",
        c.refs_platform_liftable_in_libs.to_string(),
    );
    fields.insert("refs_thin_host_boundary", c.refs_thin_host_boundary.to_string());
    fields.insert("top_jdk_stdlib_methods", fmt_rows(&c.top_jdk_stdlib_methods));
    fields.insert("top_liftable_classes", fmt_rows(&c.top_liftable_classes));
    fields.insert(
        "top_host_boundary_classes",
        fmt_rows(&c.top_host_boundary_classes),
    );
    fields.insert(
        "top_host_boundary_methods",
        fmt_rows(&c.top_host_boundary_methods),
    );
    fields.insert(
        "top_unsupported_opcodes",
        fmt_rows(&c.top_unsupported_opcodes),
    );
    fields.insert(
        "handshake",
        format!(
            "{{\"config_register_mods\":{},\"data_map_mods\":{},\"custom_payload_mods\":{},\"deferred_register_mods\":{},\"mixin_mods\":{},\"extracted_toml_literals\":[{}]}}",
            c.handshake.config_register_mods,
            c.handshake.data_map_mods,
            c.handshake.custom_payload_mods,
            c.handshake.deferred_register_mods,
            c.handshake.mixin_mods,
            tomls.join(","),
        ),
    );
    fields.insert("elapsed_ms", c.elapsed_ms.to_string());

    let pairs: Vec<String> = fields
        .into_iter()
        .map(|(k, v)| format!("{}:{}", esc(k), v))
        .collect();
    format!("{{{}}}\n", pairs.join(","))
}

#[cfg(test)]
mod inflate_check {
    use super::inflate_raw;

    #[test]
    fn inflate_matches_zlib_raw_deflate() {
        let compressed = [
            203u8, 72, 205, 201, 201, 87, 72, 73, 77, 203, 73, 44, 73, 85, 40, 207, 47, 202, 73,
            201, 24, 21, 162, 143, 16, 0,
        ];
        let expected = b"hello deflate world".repeat(20);
        assert_eq!(inflate_raw(&compressed, expected.len()), Some(expected));
    }
}
