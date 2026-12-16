//! Pure-Rust, strictly read-only Pack Config, KubeJS Script & Datapack Inspector.
//!
//! Structurally scans `config/`, `defaultconfigs/`, `kubejs/` (`server_scripts/`,
//! `startup_scripts/`, `client_scripts/`), and `datapacks/` (plus `<world>/datapacks/`)
//! with zero hardcoded mod or game names and zero new dependencies.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::pack_import::parse_server_properties;

/// Structural inventory of a modpack's configuration files, KubeJS scripts, and datapacks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackConfigInventory {
    pub config_files: usize,
    pub toml_files: usize,
    pub json_files: usize,
    pub cfg_files: usize,
    pub properties_files: usize,
    pub snbt_files: usize,
    pub defaultconfig_files: usize,
    pub estimated_top_level_keys: usize,
    pub kubejs_server_scripts: usize,
    pub kubejs_startup_scripts: usize,
    pub kubejs_client_scripts: usize,
    pub kubejs_recipe_hooks: usize,
    pub kubejs_tag_hooks: usize,
    pub kubejs_loot_hooks: usize,
    pub kubejs_startup_hooks: usize,
    pub datapacks: usize,
    pub total_config_bytes: u64,
    pub elapsed_ms: u64,
}

impl PackConfigInventory {
    /// Total KubeJS script files across server, startup, and client directories.
    pub const fn total_kubejs_scripts(&self) -> usize {
        self.kubejs_server_scripts + self.kubejs_startup_scripts + self.kubejs_client_scripts
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfigFormat {
    Toml,
    Json,
    Cfg,
    Properties,
    Snbt,
}

fn classify_config_file(path: &Path) -> Option<ConfigFormat> {
    let ext = path.extension()?.to_str()?;
    match ext.to_ascii_lowercase().as_str() {
        "toml" => Some(ConfigFormat::Toml),
        "json" | "json5" => Some(ConfigFormat::Json),
        "cfg" => Some(ConfigFormat::Cfg),
        "properties" => Some(ConfigFormat::Properties),
        "snbt" => Some(ConfigFormat::Snbt),
        _ => None,
    }
}

fn is_script_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "js" | "ts"))
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let ft = meta.file_type();
        if ft.is_dir() {
            collect_files_recursive(&path, out);
        } else if ft.is_file() {
            out.push(path);
        }
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
        } else if in_single {
            if b == b'\'' {
                in_single = false;
            }
        } else {
            match b {
                b'"' => in_double = true,
                b'\'' => in_single = true,
                b'#' => return &line[..idx],
                _ => {}
            }
        }
    }
    line
}

fn estimate_toml_top_level_keys(text: &str) -> usize {
    let mut root_keys = 0usize;
    let mut top_tables: BTreeSet<String> = BTreeSet::new();
    let mut multiline_delim: Option<&str> = None;

    for raw_line in text.lines() {
        if let Some(delim) = multiline_delim {
            if raw_line.contains(delim) {
                multiline_delim = None;
            }
            continue;
        }
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.contains("\"\"\"") {
            let count = line.matches("\"\"\"").count();
            if count % 2 == 1 {
                multiline_delim = Some("\"\"\"");
            }
        } else if line.contains("'''") {
            let count = line.matches("'''").count();
            if count % 2 == 1 {
                multiline_delim = Some("'''");
            }
        }
        if line.starts_with('[') {
            let inner = line
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim();
            if let Some(root) = inner.split('.').next().map(str::trim)
                && !root.is_empty()
            {
                top_tables.insert(root.to_string());
            }
        } else if top_tables.is_empty() && line.contains('=') {
            root_keys += 1;
        }
    }
    root_keys + top_tables.len()
}

fn estimate_brace_top_level_keys(text: &str, strip_comments: bool) -> usize {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut keys = 0usize;

    while i < len {
        let b = bytes[i];
        if strip_comments && b == b'/' && i + 1 < len {
            if bytes[i + 1] == b'/' {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            } else if bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(len);
                continue;
            }
        }
        if b == b'"' || b == b'\'' {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(len);
                } else if bytes[i] == quote {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        match b {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            b':' if depth == 1 => keys += 1,
            _ => {}
        }
        i += 1;
    }
    keys
}

fn estimate_json_top_level_keys(text: &str) -> usize {
    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(text) {
        return map.len();
    }
    estimate_brace_top_level_keys(text, true)
}

fn estimate_cfg_top_level_keys(text: &str) -> usize {
    let mut depth = 0usize;
    let mut top_keys = 0usize;
    let mut flat_keys = 0usize;

    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }
        let open_braces = trimmed.bytes().filter(|&b| b == b'{').count();
        let close_braces = trimmed.bytes().filter(|&b| b == b'}').count();
        if depth == 0 {
            if trimmed.ends_with('{') || (open_braces > close_braces) {
                top_keys += 1;
            } else if trimmed.contains('=') {
                top_keys += 1;
                flat_keys += 1;
            }
        } else if trimmed.contains('=') {
            flat_keys += 1;
        }
        depth = depth + open_braces - close_braces.min(depth + open_braces);
    }

    if top_keys > 0 { top_keys } else { flat_keys }
}

fn estimate_properties_top_level_keys(text: &str) -> usize {
    text.lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with('#')
                && !line.starts_with('!')
                && line.contains(['=', ':'])
        })
        .count()
}

fn estimate_top_level_keys(format: ConfigFormat, text: &str) -> usize {
    match format {
        ConfigFormat::Toml => estimate_toml_top_level_keys(text),
        ConfigFormat::Json => estimate_json_top_level_keys(text),
        ConfigFormat::Cfg => estimate_cfg_top_level_keys(text),
        ConfigFormat::Properties => estimate_properties_top_level_keys(text),
        ConfigFormat::Snbt => estimate_brace_top_level_keys(text, false),
    }
}

fn scan_config_dir(dir: &Path, is_defaultconfigs: bool, inv: &mut PackConfigInventory) {
    if !dir.is_dir() {
        return;
    }
    let mut files = Vec::new();
    collect_files_recursive(dir, &mut files);
    for path in files {
        let Some(fmt) = classify_config_file(&path) else {
            continue;
        };
        inv.config_files += 1;
        if is_defaultconfigs {
            inv.defaultconfig_files += 1;
        }
        match fmt {
            ConfigFormat::Toml => inv.toml_files += 1,
            ConfigFormat::Json => inv.json_files += 1,
            ConfigFormat::Cfg => inv.cfg_files += 1,
            ConfigFormat::Properties => inv.properties_files += 1,
            ConfigFormat::Snbt => inv.snbt_files += 1,
        }
        if let Ok(bytes) = fs::read(&path) {
            inv.total_config_bytes += bytes.len() as u64;
            let text = String::from_utf8_lossy(&bytes);
            inv.estimated_top_level_keys += estimate_top_level_keys(fmt, &text);
        } else if let Ok(meta) = fs::metadata(&path) {
            inv.total_config_bytes += meta.len();
        }
    }
}

/// Blanks out `//` comments, `/* ... */` block comments, and quoted/template
/// string contents so structural hook scanning ignores comments and string literals.
fn blank_js_non_code(text: &str) -> String {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        if b == b'/' && i + 1 < len {
            if bytes[i + 1] == b'/' {
                out.extend_from_slice(b"  ");
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    out.push(b' ');
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b'*' {
                out.extend_from_slice(b"  ");
                i += 2;
                while i < len {
                    if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                        out.extend_from_slice(b"  ");
                        i += 2;
                        break;
                    }
                    out.push(if bytes[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
                continue;
            }
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            let quote = b;
            out.push(quote);
            i += 1;
            while i < len {
                let cur = bytes[i];
                if cur == b'\\' {
                    out.push(b' ');
                    i += 1;
                    if i < len {
                        out.push(if bytes[i] == b'\n' { b'\n' } else { b' ' });
                        i += 1;
                    }
                } else if cur == quote {
                    out.push(quote);
                    i += 1;
                    break;
                } else {
                    out.push(if cur == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
            }
            continue;
        }
        out.push(b);
        i += 1;
    }

    String::from_utf8_lossy(&out).into_owned()
}

fn is_js_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn count_js_pattern(code: &str, pattern: &str) -> usize {
    let bytes = code.as_bytes();
    let pat_len = pattern.len();
    let mut count = 0usize;
    let mut offset = 0usize;

    while let Some(rel) = code[offset..].find(pattern) {
        let start = offset + rel;
        let end = start + pat_len;
        let left_ok = start == 0
            || (!is_js_ident_byte(bytes[start - 1]) && bytes[start - 1] != b'.');
        let right_ok = end >= bytes.len() || !is_js_ident_byte(bytes[end]);
        if left_ok && right_ok {
            count += 1;
        }
        offset = end;
    }
    count
}

fn scan_kubejs_dir(kubejs_dir: &Path, inv: &mut PackConfigInventory) {
    if !kubejs_dir.is_dir() {
        return;
    }
    let buckets = [
        ("server_scripts", 0u8),
        ("startup_scripts", 1u8),
        ("client_scripts", 2u8),
    ];
    for (subdir, bucket) in buckets {
        let dir = kubejs_dir.join(subdir);
        if !dir.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        collect_files_recursive(&dir, &mut files);
        for path in files {
            if !is_script_file(&path) {
                continue;
            }
            match bucket {
                0 => inv.kubejs_server_scripts += 1,
                1 => inv.kubejs_startup_scripts += 1,
                _ => inv.kubejs_client_scripts += 1,
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let raw = String::from_utf8_lossy(&bytes);
            let code = blank_js_non_code(&raw);

            inv.kubejs_recipe_hooks += count_js_pattern(&code, "ServerEvents.recipes")
                + count_js_pattern(&code, "event.remove")
                + count_js_pattern(&code, "event.shaped")
                + count_js_pattern(&code, "event.shapeless")
                + count_js_pattern(&code, "event.custom");
            inv.kubejs_tag_hooks += count_js_pattern(&code, "ServerEvents.tags");
            inv.kubejs_loot_hooks += count_js_pattern(&code, "ServerEvents.lootTables");
            inv.kubejs_startup_hooks += count_js_pattern(&code, "StartupEvents.registry");
        }
    }
}

fn collect_datapack_roots(pack_dir: &Path) -> BTreeSet<PathBuf> {
    let mut roots = BTreeSet::new();
    let mut candidates = vec![
        pack_dir.join("datapacks"),
        pack_dir.join("world").join("datapacks"),
    ];

    if let Ok(props_text) = fs::read_to_string(pack_dir.join("server.properties")) {
        let props = parse_server_properties(&props_text);
        if let Some(level_name) = props.level_name.filter(|s| !s.trim().is_empty()) {
            candidates.push(pack_dir.join(level_name).join("datapacks"));
        }
    }

    if let Ok(entries) = fs::read_dir(pack_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && path.join("level.dat").is_file() {
                candidates.push(path.join("datapacks"));
            }
        }
    }

    for candidate in candidates {
        if candidate.is_dir() {
            let canonical = fs::canonicalize(&candidate).unwrap_or(candidate);
            roots.insert(canonical);
        }
    }
    roots
}

fn count_datapacks(pack_dir: &Path) -> usize {
    let mut count = 0usize;
    for dp_root in collect_datapack_roots(pack_dir) {
        let Ok(entries) = fs::read_dir(&dp_root) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for entry_path in children {
            if entry_path.is_file() {
                if entry_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
                {
                    count += 1;
                }
            } else if entry_path.is_dir() && entry_path.join("pack.mcmeta").is_file() {
                count += 1;
            }
        }
    }
    count
}

/// Inspects a modpack or server directory strictly read-only for configs,
/// KubeJS scripts/hooks, and datapacks. Missing subdirectories yield `0` counts.
pub fn inspect_pack_configs(pack_dir: &Path) -> Result<PackConfigInventory, io::Error> {
    if !pack_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("pack directory not found: {}", pack_dir.display()),
        ));
    }

    let started = Instant::now();
    let mut inv = PackConfigInventory::default();

    scan_config_dir(&pack_dir.join("config"), false, &mut inv);
    scan_config_dir(&pack_dir.join("defaultconfigs"), true, &mut inv);
    scan_kubejs_dir(&pack_dir.join("kubejs"), &mut inv);
    inv.datapacks = count_datapacks(pack_dir);
    inv.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    Ok(inv)
}
