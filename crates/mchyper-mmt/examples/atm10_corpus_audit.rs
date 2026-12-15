//! Real bulk corpus audit: scans every `.jar`/`.java` in a mods
//! directory in parallel (ZERO JVM), reads each jar's central
//! directory, detects its loader, parses every `*.mixins.json` and
//! `.class`, lifts methods to IR, runs the Server Map optimizer
//! (F1 rewrite + fail-closed corpus hits), and prints one compact
//! summary line. Odd/signed/multi-release jars never panic: bad
//! entries are counted and skipped.

use std::collections::{BTreeMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use mchyper_ir::classfile::{lift_class_method, parse_class};
use mchyper_ir::java_src::{lift_java_method, parse_java_source};
use mchyper_mmt::loader::{detect_mod_descriptor, ModLoader};
use mchyper_mmt::map_jsonl::ServerMapCorpus;
use mchyper_mmt::mixin::{parse_java_mixins, parse_mixin_config_json};
use mchyper_mmt::optimize::optimize_func;

#[derive(Debug, Default)]
struct Stats {
    jars: usize,
    java_files: usize,
    loaders: BTreeMap<String, usize>,
    mixin_configs: usize,
    mixin_entries: usize,
    classes: usize,
    classes_failed: usize,
    lifted_methods: usize,
    skipped_methods: usize,
    f1_methods: usize,
    f1_ops: usize,
    map_hits: usize,
    corpus_hits: usize,
    unparseable_jars: usize,
}

impl Stats {
    fn merge(&mut self, other: Stats) {
        self.jars += other.jars;
        self.java_files += other.java_files;
        for (loader, n) in other.loaders {
            *self.loaders.entry(loader).or_insert(0) += n;
        }
        self.mixin_configs += other.mixin_configs;
        self.mixin_entries += other.mixin_entries;
        self.classes += other.classes;
        self.classes_failed += other.classes_failed;
        self.lifted_methods += other.lifted_methods;
        self.skipped_methods += other.skipped_methods;
        self.f1_methods += other.f1_methods;
        self.f1_ops += other.f1_ops;
        self.map_hits += other.map_hits;
        self.corpus_hits += other.corpus_hits;
        self.unparseable_jars += other.unparseable_jars;
    }
}

fn loader_name(loader: ModLoader) -> &'static str {
    match loader {
        ModLoader::Vanilla => "Vanilla",
        ModLoader::Forge => "Forge",
        ModLoader::NeoForge => "NeoForge",
        ModLoader::Fabric => "Fabric",
        ModLoader::Quilt => "Quilt",
        ModLoader::SourceOnly => "SourceOnly",
    }
}

fn u16le(bytes: &[u8], off: usize) -> Option<u16> {
    bytes.get(off..off + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32le(bytes: &[u8], off: usize) -> Option<u32> {
    bytes.get(off..off + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Lenient central-directory reader: returns `None` only when the zip
/// structure itself is unreadable; unsupported/odd entries are skipped.
fn extract_jar_entries(jar: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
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
    let mut out = Vec::with_capacity(count);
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
        // Multi-release versioned entries are alternates, not extra code.
        if name.starts_with("META-INF/versions/") {
            continue;
        }
        if u32le(jar, local_offset) != Some(0x0403_4b50) {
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

fn is_descriptor(name: &str) -> bool {
    matches!(
        name.rsplit('/').next().unwrap_or(name),
        "neoforge.mods.toml" | "mods.toml" | "fabric.mod.json" | "quilt.mod.json" | "mcmod.info"
    )
}

fn is_mixin_config(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".json") && lower.contains("mixin")
}

fn audit_jar(bytes: &[u8], corpus: &ServerMapCorpus, stats: &mut Stats) {
    stats.jars += 1;
    let Some(entries) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        extract_jar_entries(bytes)
    }))
    .ok()
    .flatten()
    else {
        stats.unparseable_jars += 1;
        *stats.loaders.entry("Unknown".to_string()).or_insert(0) += 1;
        return;
    };

    let descriptor_texts: Vec<(String, String)> = entries
        .iter()
        .filter(|(name, _)| is_descriptor(name))
        .map(|(name, data)| (name.clone(), String::from_utf8_lossy(data).into_owned()))
        .collect();
    let descriptor_refs: Vec<(&str, &str)> = descriptor_texts
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let descriptor = detect_mod_descriptor(&descriptor_refs);
    *stats.loaders.entry(loader_name(descriptor.loader).to_string()).or_insert(0) += 1;

    for (name, data) in &entries {
        if is_mixin_config(name) {
            stats.mixin_configs += 1;
            match parse_mixin_config_json(&String::from_utf8_lossy(data)) {
                Ok(cfg) => stats.mixin_entries += cfg.entry_count(),
                Err(_) => stats.classes_failed += 1,
            }
        }
    }

    for (name, data) in &entries {
        if !name.ends_with(".class") {
            continue;
        }
        // One bad class must never abort the audit.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let parsed = parse_class(data).ok()?;
            let mut lifted = 0usize;
            let mut skipped = 0usize;
            let mut f1_methods = 0usize;
            let mut f1_ops = 0usize;
            let mut map_hits = 0usize;
            let mut corpus_hits = 0usize;
            let mut seen: HashSet<&str> = HashSet::new();
            for method in &parsed.methods {
                if method.code.is_none() || !seen.insert(method.name.as_str()) {
                    skipped += 1;
                    continue;
                }
                match lift_class_method(&parsed, &method.name) {
                    Ok(ir) => {
                        lifted += 1;
                        if corpus.lookup(&ir.shape).is_some() {
                            corpus_hits += 1;
                        }
                        let (_opt, opt_stats) = optimize_func(&ir, corpus);
                        if opt_stats.server_map_applied.is_some() {
                            map_hits += 1;
                        }
                        if opt_stats.f1_ops_rewritten > 0 {
                            f1_methods += 1;
                            f1_ops += opt_stats.f1_ops_rewritten;
                        }
                    }
                    Err(_) => skipped += 1,
                }
            }
            Some((lifted, skipped, f1_methods, f1_ops, map_hits, corpus_hits))
        }));
        match outcome {
            Ok(Some((lifted, skipped, f1m, f1o, hits, corpus_hits))) => {
                stats.classes += 1;
                stats.lifted_methods += lifted;
                stats.skipped_methods += skipped;
                stats.f1_methods += f1m;
                stats.f1_ops += f1o;
                stats.map_hits += hits;
                stats.corpus_hits += corpus_hits;
            }
            _ => stats.classes_failed += 1,
        }
    }
}

fn audit_java(path: &Path, corpus: &ServerMapCorpus, stats: &mut Stats) {
    stats.java_files += 1;
    let Ok(bytes) = std::fs::read(path) else {
        stats.classes_failed += 1;
        return;
    };
    let src = String::from_utf8_lossy(&bytes);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("source");
    stats.mixin_entries += parse_java_mixins(stem, &src).len();
    if let Ok(parsed) = parse_java_source(&src) {
        let mut seen: HashSet<&str> = HashSet::new();
        for ty in &parsed.types {
            for method in &ty.methods {
                if !method.has_body || !seen.insert(method.name.as_str()) {
                    stats.skipped_methods += 1;
                    continue;
                }
                match lift_java_method(&parsed, &method.name) {
                    Ok(ir) => {
                        stats.lifted_methods += 1;
                        if corpus.lookup(&ir.shape).is_some() {
                            stats.corpus_hits += 1;
                        }
                        let (_opt, opt_stats) = optimize_func(&ir, corpus);
                        if opt_stats.server_map_applied.is_some() {
                            stats.map_hits += 1;
                        }
                        if opt_stats.f1_ops_rewritten > 0 {
                            stats.f1_methods += 1;
                            stats.f1_ops += opt_stats.f1_ops_rewritten;
                        }
                    }
                    Err(_) => stats.skipped_methods += 1,
                }
            }
        }
    }
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_files(&path, out);
        } else if path.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("jar") || ext.eq_ignore_ascii_case("java")
        }) {
            out.push(path);
        }
    }
}

fn audit_chunk(files: &[PathBuf], corpus: &ServerMapCorpus) -> Stats {
    let mut stats = Stats::default();
    for path in files {
        let is_java = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("java"));
        if is_java {
            audit_java(path, corpus, &mut stats);
        } else {
            match std::fs::read(path) {
                Ok(bytes) => audit_jar(&bytes, corpus, &mut stats),
                Err(_) => {
                    stats.jars += 1;
                    stats.unparseable_jars += 1;
                }
            }
        }
    }
    stats
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mods_dir: Option<PathBuf> = None;
    let mut map_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--map" => {
                i += 1;
                map_path = args.get(i).map(PathBuf::from);
            }
            other if !other.starts_with("--") && mods_dir.is_none() => {
                mods_dir = Some(PathBuf::from(other));
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    let Some(mods_dir) = mods_dir else {
        eprintln!("usage: atm10_corpus_audit <mods-dir> [--map <map.jsonl>]");
        std::process::exit(2);
    };
    if !mods_dir.is_dir() {
        eprintln!("{}: not a directory", mods_dir.display());
        std::process::exit(1);
    }

    let corpus = match &map_path {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => ServerMapCorpus::from_jsonl(&text).unwrap_or_else(|e| {
                eprintln!("warning: map {}: {e}; auditing with empty corpus", path.display());
                ServerMapCorpus::default()
            }),
            Err(e) => {
                eprintln!("warning: cannot read map {}: {e}; auditing with empty corpus", path.display());
                ServerMapCorpus::default()
            }
        },
        None => ServerMapCorpus::default(),
    };

    let mut files = Vec::new();
    collect_files(&mods_dir, &mut files);
    files.sort();

    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).max(1);
    let chunk_size = files.len().div_ceil(threads).max(1);
    let chunks: Vec<&[PathBuf]> = files.chunks(chunk_size).collect();
    let mut total = Stats::default();
    if chunks.len() <= 1 {
        total = audit_chunk(&files, &corpus);
    } else {
        let parts: Vec<Stats> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunks
                .iter()
                .map(|chunk| scope.spawn(|| audit_chunk(chunk, &corpus)))
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or_default()).collect()
        });
        for part in parts {
            total.merge(part);
        }
    }

    let loaders = total
        .loaders
        .iter()
        .map(|(name, n)| format!("{name}:{n}"))
        .collect::<Vec<_>>()
        .join(",");
    println!(
        "jars={} java={} loaders={} mixin_configs={} mixin_entries={} classes={} classes_failed={} lifted_methods={} skipped_methods={} f1_rewritten={} f1_ops={} map_hits={} corpus_hits={} unparseable={} elapsed_ms={}",
        total.jars,
        total.java_files,
        loaders,
        total.mixin_configs,
        total.mixin_entries,
        total.classes,
        total.classes_failed,
        total.lifted_methods,
        total.skipped_methods,
        total.f1_methods,
        total.f1_ops,
        total.map_hits,
        total.corpus_hits,
        total.unparseable_jars,
        start.elapsed().as_millis()
    );
}
