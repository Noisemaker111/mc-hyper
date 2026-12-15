//! Unified dual-input mod bundle loader: compiled `.jar`/`.class`
//! bytecode mods and `.java` source mods (or mixed directories) all
//! flow through one pipeline — parse, lift to verified IR, run the
//! optimizer (including the F1 indexed-list rewrite), and collect
//! loader/version metadata.

use std::collections::HashSet;
use std::fmt;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use mchyper_core::ShapeHash;
use mchyper_ir::classfile::{extract_jar_classes, lift_class_method, parse_class, ClassError, ParsedClass};
use mchyper_ir::java_src::{lift_java_method, parse_java_source, JavaError};
use mchyper_ir::{verify_func, IrFunc};

use crate::loader::{detect_mod_descriptor, ModDescriptor};
use crate::map_jsonl::ServerMapCorpus;
use crate::optimize::{optimize_func, OptStats};

/// Which frontend produced a loaded method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// Method lifted from a `.jar` entry's bytecode.
    JarBytecode,
    /// Method lifted from a standalone `.class` file.
    ClassBytecode,
    /// Method lifted from `.java` source.
    JavaSource,
}

/// One lifted, optimized, verified method of a loaded mod.
#[derive(Debug, Clone)]
pub struct LoadedMethod {
    pub class_name: String,
    pub method_name: String,
    pub source_kind: SourceKind,
    /// Structural shape of the method before optimization.
    pub original_shape: ShapeHash,
    pub ir: IrFunc,
    pub opt: OptStats,
}

/// A loaded mod: detected descriptor plus its lifted methods.
#[derive(Debug, Clone)]
pub struct LoadedMod {
    pub descriptor: ModDescriptor,
    pub methods: Vec<LoadedMethod>,
    /// Methods present but not liftable/verifiable (skipped, counted).
    pub skipped_methods: usize,
}

/// Bundle loading failure.
#[derive(Debug)]
pub enum BundleError {
    Io(std::io::Error),
    Class(ClassError),
    Java(JavaError),
    InvalidUtf8(std::str::Utf8Error),
    UnsupportedExtension(String),
    Malformed(String),
}

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::Class(e) => write!(f, "class/jar error: {e}"),
            Self::Java(e) => write!(f, "java source error: {e}"),
            Self::InvalidUtf8(e) => write!(f, "invalid UTF-8: {e}"),
            Self::UnsupportedExtension(name) => write!(f, "unsupported mod artifact: {name}"),
            Self::Malformed(msg) => write!(f, "malformed bundle: {msg}"),
        }
    }
}

impl std::error::Error for BundleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Class(e) => Some(e),
            Self::Java(e) => Some(e),
            Self::InvalidUtf8(e) => Some(e),
            Self::UnsupportedExtension(_) | Self::Malformed(_) => None,
        }
    }
}

impl From<std::io::Error> for BundleError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<ClassError> for BundleError {
    fn from(e: ClassError) -> Self {
        Self::Class(e)
    }
}

impl From<JavaError> for BundleError {
    fn from(e: JavaError) -> Self {
        Self::Java(e)
    }
}

impl From<std::str::Utf8Error> for BundleError {
    fn from(e: std::str::Utf8Error) -> Self {
        Self::InvalidUtf8(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputKind {
    Jar,
    Class,
    Java,
}

fn kind_for_name(filename: &str, bytes: &[u8]) -> Result<InputKind, BundleError> {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".java") {
        Ok(InputKind::Java)
    } else if lower.ends_with(".class") {
        Ok(InputKind::Class)
    } else if lower.ends_with(".jar") {
        Ok(InputKind::Jar)
    } else if bytes.starts_with(&[0xca, 0xfe, 0xba, 0xbe]) {
        Ok(InputKind::Class)
    } else if bytes.starts_with(b"PK\x03\x04") {
        Ok(InputKind::Jar)
    } else {
        Err(BundleError::UnsupportedExtension(filename.to_string()))
    }
}

fn finish_method(
    class_name: &str,
    method_name: &str,
    source_kind: SourceKind,
    ir: IrFunc,
    corpus: &ServerMapCorpus,
    methods: &mut Vec<LoadedMethod>,
    skipped: &mut usize,
) {
    if verify_func(&ir).is_err() {
        *skipped += 1;
        return;
    }
    let original_shape = ir.shape;
    let (opt_ir, opt) = optimize_func(&ir, corpus);
    if verify_func(&opt_ir).is_err() {
        *skipped += 1;
        return;
    }
    methods.push(LoadedMethod {
        class_name: class_name.to_string(),
        method_name: method_name.to_string(),
        source_kind,
        original_shape,
        ir: opt_ir,
        opt,
    });
}

fn collect_class_methods(
    parsed: &ParsedClass,
    source_kind: SourceKind,
    corpus: &ServerMapCorpus,
    methods: &mut Vec<LoadedMethod>,
    skipped: &mut usize,
) {
    // The lifters resolve methods by name, so a repeated name
    // (overload) would relift the first overload; count extras as
    // skipped rather than mislabel them.
    let mut seen: HashSet<&str> = HashSet::new();
    for method in &parsed.methods {
        if method.code.is_none() || !seen.insert(&method.name) {
            *skipped += 1;
            continue;
        }
        match lift_class_method(parsed, &method.name) {
            Ok(ir) => finish_method(
                &parsed.name,
                &method.name,
                source_kind,
                ir,
                corpus,
                methods,
                skipped,
            ),
            Err(_) => *skipped += 1,
        }
    }
}

fn load_java(filename: &str, bytes: &[u8], corpus: &ServerMapCorpus) -> Result<LoadedMod, BundleError> {
    let src = std::str::from_utf8(bytes)?;
    let parsed = parse_java_source(src)?;
    let descriptor = detect_mod_descriptor(&[(filename, src)]);
    let mut methods = Vec::new();
    let mut skipped = 0usize;
    let mut seen: HashSet<&str> = HashSet::new();
    for ty in &parsed.types {
        let class_name = match &parsed.package {
            Some(pkg) if !pkg.is_empty() => format!("{pkg}.{}", ty.name),
            _ => ty.name.clone(),
        };
        for method in &ty.methods {
            if !method.has_body || !seen.insert(&method.name) {
                skipped += 1;
                continue;
            }
            match lift_java_method(&parsed, &method.name) {
                Ok(ir) => finish_method(
                    &class_name,
                    &method.name,
                    SourceKind::JavaSource,
                    ir,
                    corpus,
                    &mut methods,
                    &mut skipped,
                ),
                Err(_) => skipped += 1,
            }
        }
    }
    Ok(LoadedMod {
        descriptor,
        methods,
        skipped_methods: skipped,
    })
}

fn load_class(filename: &str, bytes: &[u8], corpus: &ServerMapCorpus) -> Result<LoadedMod, BundleError> {
    let parsed = parse_class(bytes)?;
    let descriptor = detect_mod_descriptor(&[(filename, "")]);
    let mut methods = Vec::new();
    let mut skipped = 0usize;
    collect_class_methods(&parsed, SourceKind::ClassBytecode, corpus, &mut methods, &mut skipped);
    Ok(LoadedMod {
        descriptor,
        methods,
        skipped_methods: skipped,
    })
}

const DESCRIPTOR_BASENAMES: &[&str] = &[
    "neoforge.mods.toml",
    "mods.toml",
    "fabric.mod.json",
    "quilt.mod.json",
    "mcmod.info",
];

fn is_descriptor_entry(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    DESCRIPTOR_BASENAMES.contains(&base)
}

fn zip_u16le(bytes: &[u8], off: usize) -> Result<u16, BundleError> {
    let slice = bytes
        .get(off..off + 2)
        .ok_or_else(|| BundleError::Malformed("truncated zip field".to_string()))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn zip_u32le(bytes: &[u8], off: usize) -> Result<u32, BundleError> {
    let slice = bytes
        .get(off..off + 4)
        .ok_or_else(|| BundleError::Malformed("truncated zip field".to_string()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// All entries of a jar (stored or deflated) via its central
/// directory — the text-entry counterpart to
/// [`extract_jar_classes`], which only returns `.class` entries.
fn extract_jar_entries(jar_bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, BundleError> {
    if jar_bytes.len() < 22 {
        return Err(BundleError::Malformed(
            "truncated zip end-of-central-directory".to_string(),
        ));
    }
    let window_start = jar_bytes.len().saturating_sub(22 + 65_535);
    let mut eocd = None;
    let mut pos = jar_bytes.len() - 22;
    loop {
        if zip_u32le(jar_bytes, pos)? == 0x0605_4b50 {
            let comment_len = usize::from(zip_u16le(jar_bytes, pos + 20)?);
            if pos + 22 + comment_len <= jar_bytes.len() {
                eocd = Some(pos);
                break;
            }
        }
        if pos == window_start {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd.ok_or_else(|| BundleError::Malformed("zip EOCD record not found".to_string()))?;
    let count = usize::from(zip_u16le(jar_bytes, eocd + 10)?);
    let mut cursor = zip_u32le(jar_bytes, eocd + 16)? as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        if zip_u32le(jar_bytes, cursor)? != 0x0201_4b50 {
            return Err(BundleError::Malformed(
                "bad central directory entry".to_string(),
            ));
        }
        let method = zip_u16le(jar_bytes, cursor + 10)?;
        let compressed_size = zip_u32le(jar_bytes, cursor + 20)? as usize;
        let uncompressed_size = zip_u32le(jar_bytes, cursor + 24)? as usize;
        let name_len = usize::from(zip_u16le(jar_bytes, cursor + 28)?);
        let extra_len = usize::from(zip_u16le(jar_bytes, cursor + 30)?);
        let comment_len = usize::from(zip_u16le(jar_bytes, cursor + 32)?);
        let local_offset = zip_u32le(jar_bytes, cursor + 42)? as usize;
        let name_start = cursor + 46;
        let name_bytes = jar_bytes
            .get(name_start..name_start + name_len)
            .ok_or_else(|| BundleError::Malformed("truncated zip entry name".to_string()))?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        cursor = name_start + name_len + extra_len + comment_len;
        if zip_u32le(jar_bytes, local_offset)? != 0x0403_4b50 {
            return Err(BundleError::Malformed("bad local file header".to_string()));
        }
        let local_name_len = usize::from(zip_u16le(jar_bytes, local_offset + 26)?);
        let local_extra_len = usize::from(zip_u16le(jar_bytes, local_offset + 28)?);
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let data = jar_bytes
            .get(data_start..data_start + compressed_size)
            .ok_or_else(|| BundleError::Malformed("truncated zip entry data".to_string()))?;
        let entry_bytes = match method {
            0 => data.to_vec(),
            8 => {
                let mut decoder = flate2::read::DeflateDecoder::new(data);
                let mut buf = Vec::with_capacity(uncompressed_size);
                decoder
                    .read_to_end(&mut buf)
                    .map_err(BundleError::Io)?;
                buf
            }
            other => {
                return Err(BundleError::Malformed(format!(
                    "unsupported zip compression method {other} for {name}"
                )));
            }
        };
        if entry_bytes.len() != uncompressed_size {
            return Err(BundleError::Malformed(format!(
                "zip entry {name} size mismatch: {} != {uncompressed_size}",
                entry_bytes.len()
            )));
        }
        out.push((name, entry_bytes));
    }
    Ok(out)
}

fn load_jar(bytes: &[u8], corpus: &ServerMapCorpus) -> Result<LoadedMod, BundleError> {
    let class_entries = extract_jar_classes(bytes)?;
    let all_entries = extract_jar_entries(bytes)?;
    let descriptor_texts: Vec<(String, String)> = all_entries
        .iter()
        .filter(|(name, _)| is_descriptor_entry(name))
        .map(|(name, data)| (name.clone(), String::from_utf8_lossy(data).into_owned()))
        .collect();
    let descriptor_refs: Vec<(&str, &str)> = descriptor_texts
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let descriptor = detect_mod_descriptor(&descriptor_refs);
    let mut methods = Vec::new();
    let mut skipped = 0usize;
    for (_entry_name, class_bytes) in &class_entries {
        match parse_class(class_bytes) {
            Ok(parsed) => {
                collect_class_methods(
                    &parsed,
                    SourceKind::JarBytecode,
                    corpus,
                    &mut methods,
                    &mut skipped,
                );
            }
            Err(_) => skipped += 1,
        }
    }
    Ok(LoadedMod {
        descriptor,
        methods,
        skipped_methods: skipped,
    })
}

/// Loads one mod artifact (`.jar`, `.class`, or `.java`) from bytes,
/// returning loader/version metadata and Server-Map-optimized,
/// verified methods.
pub fn load_mod_from_bytes(
    filename: &str,
    bytes: &[u8],
    corpus: &ServerMapCorpus,
) -> Result<LoadedMod, BundleError> {
    match kind_for_name(filename, bytes)? {
        InputKind::Java => load_java(filename, bytes, corpus),
        InputKind::Class => load_class(filename, bytes, corpus),
        InputKind::Jar => load_jar(bytes, corpus),
    }
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), BundleError> {
    let mut entries: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        entries.push(entry?.path());
    }
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// Loads a single `.jar`/`.class`/`.java` file, or scans a directory
/// (recursively) loading every such file in sorted path order.
pub fn load_mod_path(path: &Path, corpus: &ServerMapCorpus) -> Result<Vec<LoadedMod>, BundleError> {
    if path.is_dir() {
        let mut files = Vec::new();
        collect_files(path, &mut files)?;
        files.sort();
        let mut mods = Vec::new();
        for file in files {
            let name = file
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".jar") && !lower.ends_with(".class") && !lower.ends_with(".java") {
                continue;
            }
            let bytes = std::fs::read(&file)?;
            mods.push(load_mod_from_bytes(&name, &bytes, corpus)?);
        }
        Ok(mods)
    } else if path.is_file() {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bytes = std::fs::read(path)?;
        Ok(vec![load_mod_from_bytes(&name, &bytes, corpus)?])
    } else {
        Err(BundleError::Io(std::io::Error::from(
            std::io::ErrorKind::NotFound,
        )))
    }
}
