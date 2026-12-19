//! Pure-Rust universal mod dependency and deterministic load-order graph solver.
//!
//! Extracts dependency edges directly from jar descriptors across NeoForge
//! (`META-INF/neoforge.mods.toml`), Forge (`META-INF/mods.toml`, `mcmod.info`),
//! Fabric (`fabric.mod.json`), and Quilt (`quilt.mod.json`), including nested
//! jar-in-jar modules (`META-INF/jarjar/*.jar`, `META-INF/jars/*.jar`), with
//! zero JVM execution and zero hardcoded mod or game names.
//!
//! Topological load order uses Kahn's algorithm backed by a `BTreeSet` for
//! deterministic lexicographic tie-breaking, and Tarjan's SCC over remaining
//! unvisited nodes to report exact cycle participants fail-closed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::Value;

/// Standard runtime/loader virtual mod IDs always satisfied by the environment.
const BUILTIN_PLATFORMS: &[&str] = &[
    "minecraft",
    "java",
    "forge",
    "neoforge",
    "fabricloader",
    "fabric",
    "quilt_loader",
    "fml",
    "mcp",
];

/// Maximum expanded size for a single mod descriptor.
pub const MAX_DESCRIPTOR_BYTES: usize = 4 * 1024 * 1024;
const MAX_NESTED_JAR_BYTES: usize = 32 * 1024 * 1024;

/// Dependency relationship declared by a mod toward a target mod ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DepRelation {
    Required,
    Optional,
    Incompatible,
}

/// Relative load-order constraint declared by a mod toward a target mod ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum DepOrdering {
    #[default]
    None,
    Before,
    After,
}

/// One directed dependency/ordering declaration on a [`ModNode`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModDepEdge {
    pub target_id: String,
    pub relation: DepRelation,
    pub ordering: DepOrdering,
}

/// One mod vertex and its declared dependency edges.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModNode {
    pub mod_id: String,
    pub version: String,
    pub provides: Vec<String>,
    pub deps: Vec<ModDepEdge>,
}

/// Deterministic dependency & topological load-order resolution report.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DepGraphReport {
    pub total_mods: usize,
    pub total_edges: usize,
    pub boot_order: Vec<String>,
    pub missing_required: Vec<(String, String)>,
    pub incompatibilities: Vec<(String, String)>,
    pub cycle_nodes: Vec<String>,
    pub elapsed_ms: u64,
}

impl DepGraphReport {
    /// Returns `true` only when no required dependency is missing, no
    /// incompatible mod pair is present, and no ordering cycle exists.
    pub fn is_healthy(&self) -> bool {
        self.missing_required.is_empty()
            && self.incompatibilities.is_empty()
            && self.cycle_nodes.is_empty()
    }
}

fn is_builtin_platform(id: &str) -> bool {
    let lower = id.trim().to_ascii_lowercase();
    BUILTIN_PLATFORMS.contains(&lower.as_str())
}

// ------------------------------------------------------------ Graph Solver

/// Resolves deterministic topological boot order and health diagnostics for `nodes`.
///
/// Uses Kahn's algorithm with `BTreeSet` lexicographic tie-breaking so identical
/// inputs always produce the exact same `boot_order`.
pub fn resolve_mod_load_order(nodes: &[ModNode]) -> DepGraphReport {
    let started = Instant::now();

    // Canonicalize unique nodes by lowercased mod_id while preserving display ID.
    let mut unique: Vec<ModNode> = Vec::with_capacity(nodes.len());
    let mut id_to_idx: HashMap<String, usize> = HashMap::with_capacity(nodes.len());
    let mut total_edges = 0usize;

    for node in nodes {
        total_edges += node.deps.len();
        let trimmed = node.mod_id.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_ascii_lowercase();
        if let Some(&existing_idx) = id_to_idx.get(&key) {
            let existing = &mut unique[existing_idx];
            if existing.version.is_empty() && !node.version.is_empty() {
                existing.version = node.version.clone();
            }
            existing.provides.extend(node.provides.iter().cloned());
            existing.deps.extend(node.deps.iter().cloned());
        } else {
            let idx = unique.len();
            id_to_idx.insert(key, idx);
            unique.push(ModNode {
                mod_id: trimmed.to_string(),
                version: node.version.clone(),
                provides: node.provides.clone(),
                deps: node.deps.clone(),
            });
        }
    }

    let mut alias_to_idxs: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, node) in unique.iter().enumerate() {
        for alias in &node.provides {
            let trimmed = alias.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_ascii_lowercase();
            let list = alias_to_idxs.entry(key).or_default();
            if !list.contains(&idx) {
                list.push(idx);
            }
        }
    }

    let resolve_targets = |target_id: &str| -> Vec<usize> {
        let key = target_id.trim().to_ascii_lowercase();
        if key.is_empty() {
            return Vec::new();
        }
        if let Some(&idx) = id_to_idx.get(&key) {
            return vec![idx];
        }
        alias_to_idxs.get(&key).cloned().unwrap_or_default()
    };

    let n = unique.len();
    let mut adj: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    let mut in_degree: Vec<usize> = vec![0; n];
    let mut missing_set: BTreeSet<(String, String)> = BTreeSet::new();
    let mut incompat_set: BTreeSet<(String, String)> = BTreeSet::new();

    for (u, node) in unique.iter().enumerate() {
        for edge in &node.deps {
            let target_trimmed = edge.target_id.trim();
            if target_trimmed.is_empty() {
                continue;
            }
            let targets = resolve_targets(target_trimmed);
            match edge.relation {
                DepRelation::Required => {
                    if targets.is_empty() && !is_builtin_platform(target_trimmed) {
                        missing_set.insert((node.mod_id.clone(), target_trimmed.to_string()));
                    }
                }
                DepRelation::Optional => {}
                DepRelation::Incompatible => {
                    for v in &targets {
                        if *v != u {
                            incompat_set.insert((node.mod_id.clone(), target_trimmed.to_string()));
                        }
                    }
                    continue;
                }
            }

            for v in targets {
                if v == u {
                    continue;
                }
                let (from, to) = match edge.ordering {
                    DepOrdering::After => (v, u),
                    DepOrdering::Before => (u, v),
                    DepOrdering::None => {
                        if edge.relation == DepRelation::Required {
                            (v, u)
                        } else {
                            continue;
                        }
                    }
                };
                if adj[from].insert(to) {
                    in_degree[to] += 1;
                }
            }
        }
    }

    // Kahn's algorithm with deterministic lexicographic tie-breaking.
    let mut ready: BTreeSet<(String, usize)> = BTreeSet::new();
    for (idx, &deg) in in_degree.iter().enumerate() {
        if deg == 0 {
            ready.insert((unique[idx].mod_id.clone(), idx));
        }
    }

    let mut boot_order: Vec<String> = Vec::with_capacity(n);
    let mut visited: Vec<bool> = vec![false; n];

    while let Some((_, u)) = ready.pop_first() {
        visited[u] = true;
        boot_order.push(unique[u].mod_id.clone());
        for &v in &adj[u] {
            in_degree[v] -= 1;
            if in_degree[v] == 0 {
                ready.insert((unique[v].mod_id.clone(), v));
            }
        }
    }

    // Identify exact cycle participants among unvisited nodes using Tarjan's SCC.
    let cycle_indices = find_cycle_participants(&adj, &visited);
    let mut cycle_nodes: Vec<String> = cycle_indices
        .into_iter()
        .map(|idx| unique[idx].mod_id.clone())
        .collect();
    cycle_nodes.sort();
    cycle_nodes.dedup();

    DepGraphReport {
        total_mods: n,
        total_edges,
        boot_order,
        missing_required: missing_set.into_iter().collect(),
        incompatibilities: incompat_set.into_iter().collect(),
        cycle_nodes,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    }
}

/// Iterative Tarjan's SCC on unvisited nodes to return exact nodes inside cycles.
fn find_cycle_participants(adj: &[BTreeSet<usize>], visited: &[bool]) -> Vec<usize> {
    let n = adj.len();
    let mut index_counter = 0usize;
    let mut indices: Vec<Option<usize>> = vec![None; n];
    let mut lowlink: Vec<usize> = vec![0; n];
    let mut on_stack: Vec<bool> = vec![false; n];
    let mut scc_stack: Vec<usize> = Vec::new();
    let mut cycle_nodes: Vec<usize> = Vec::new();

    struct Frame {
        u: usize,
        neighbors: Vec<usize>,
        pos: usize,
    }

    for start in 0..n {
        if visited[start] || indices[start].is_some() {
            continue;
        }
        let mut call_stack: Vec<Frame> = vec![Frame {
            u: start,
            neighbors: adj[start].iter().copied().filter(|&v| !visited[v]).collect(),
            pos: 0,
        }];
        indices[start] = Some(index_counter);
        lowlink[start] = index_counter;
        index_counter += 1;
        on_stack[start] = true;
        scc_stack.push(start);

        while let Some(frame) = call_stack.last_mut() {
            let u = frame.u;
            if frame.pos < frame.neighbors.len() {
                let v = frame.neighbors[frame.pos];
                frame.pos += 1;
                if indices[v].is_none() {
                    indices[v] = Some(index_counter);
                    lowlink[v] = index_counter;
                    index_counter += 1;
                    on_stack[v] = true;
                    scc_stack.push(v);
                    call_stack.push(Frame {
                        u: v,
                        neighbors: adj[v].iter().copied().filter(|&w| !visited[w]).collect(),
                        pos: 0,
                    });
                } else if on_stack[v]
                    && let Some(idx_v) = indices[v]
                {
                    lowlink[u] = lowlink[u].min(idx_v);
                }
            } else {
                if let (Some(idx_u), low_u) = (indices[u], lowlink[u])
                    && low_u == idx_u
                {
                    let mut component: Vec<usize> = Vec::new();
                    while let Some(w) = scc_stack.pop() {
                        on_stack[w] = false;
                        component.push(w);
                        if w == u {
                            break;
                        }
                    }
                    if component.len() >= 2 {
                        cycle_nodes.extend(component);
                    }
                }
                let finished_low = lowlink[u];
                call_stack.pop();
                if let Some(parent) = call_stack.last() {
                    lowlink[parent.u] = lowlink[parent.u].min(finished_low);
                }
            }
        }
    }

    cycle_nodes
}

// ------------------------------------------------------------ TOML Parser

#[derive(Debug, Default)]
struct TomlModDraft {
    mod_id: String,
    version: String,
    provides: Vec<String>,
}

#[derive(Debug, Default)]
struct TomlDepDraft {
    owner_id: String,
    target_id: String,
    dep_type: Option<String>,
    mandatory: Option<bool>,
    ordering: Option<String>,
    side: Option<String>,
}

enum TomlSection {
    None,
    Mod(usize),
    Dep(usize),
}

fn unquote_toml_string(raw: &str) -> String {
    let s = raw.trim();
    if let Some(inner) = s.strip_prefix("\"\"\"").and_then(|r| r.strip_suffix("\"\"\"")) {
        let trimmed = inner
            .strip_prefix("\r\n")
            .or_else(|| inner.strip_prefix('\n'))
            .unwrap_or(inner);
        return unescape_basic_toml(trimmed);
    }
    if let Some(inner) = s.strip_prefix("'''").and_then(|r| r.strip_suffix("'''")) {
        return inner
            .strip_prefix("\r\n")
            .or_else(|| inner.strip_prefix('\n'))
            .unwrap_or(inner)
            .to_string();
    }
    if let Some(inner) = s.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        return unescape_basic_toml(inner);
    }
    if let Some(inner) = s.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        return inner.to_string();
    }
    s.to_string()
}

fn unescape_basic_toml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_toml_string_array(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix('[').and_then(|r| r.strip_suffix(']')) else {
        let single = unquote_toml_string(trimmed);
        return if single.is_empty() {
            Vec::new()
        } else {
            vec![single]
        };
    };
    let mut out = Vec::new();
    let bytes = inner.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n' | b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let (val, next_i) = read_toml_value(inner, i);
        let item = unquote_toml_string(&val);
        if !item.is_empty() {
            out.push(item);
        }
        i = next_i.max(i + 1);
    }
    out
}

fn scan_quoted(text: &str, start: usize, quote: u8, escape: bool) -> usize {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        if escape && bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn scan_triple_quoted(text: &str, start: usize, quote: u8, escape: bool) -> usize {
    let bytes = text.as_bytes();
    let mut i = start + 3;
    while i < bytes.len() {
        if escape && bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if i + 2 < bytes.len()
            && bytes[i] == quote
            && bytes[i + 1] == quote
            && bytes[i + 2] == quote
        {
            return i + 3;
        }
        i += 1;
    }
    bytes.len()
}

fn scan_balanced(text: &str, start: usize, open: u8, close: u8) -> usize {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            i = if text[i..].starts_with("\"\"\"") {
                scan_triple_quoted(text, i, b'"', true)
            } else {
                scan_quoted(text, i, b'"', true)
            };
            continue;
        }
        if b == b'\'' {
            i = if text[i..].starts_with("'''") {
                scan_triple_quoted(text, i, b'\'', false)
            } else {
                scan_quoted(text, i, b'\'', false)
            };
            continue;
        }
        if b == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == open {
            depth += 1;
        } else if b == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return i + 1;
            }
        }
        i += 1;
    }
    bytes.len()
}

fn read_toml_value(text: &str, start: usize) -> (String, usize) {
    let rest = &text[start..];
    let bytes = text.as_bytes();
    let end = if rest.starts_with("\"\"\"") {
        scan_triple_quoted(text, start, b'"', true)
    } else if rest.starts_with("'''") {
        scan_triple_quoted(text, start, b'\'', false)
    } else if bytes[start] == b'"' {
        scan_quoted(text, start, b'"', true)
    } else if bytes[start] == b'\'' {
        scan_quoted(text, start, b'\'', false)
    } else if bytes[start] == b'[' {
        scan_balanced(text, start, b'[', b']')
    } else if bytes[start] == b'{' {
        scan_balanced(text, start, b'{', b'}')
    } else {
        let mut i = start;
        while i < bytes.len() && !matches!(bytes[i], b'#' | b'\r' | b'\n') {
            i += 1;
        }
        i
    };
    (text[start..end].trim().to_string(), end)
}

fn parse_dependencies_owner(header: &str) -> Option<String> {
    let trimmed = header.trim();
    if trimmed.eq_ignore_ascii_case("dependencies") {
        return Some(String::new());
    }
    let prefix_len = "dependencies.".len();
    if trimmed.len() > prefix_len && trimmed[..prefix_len].eq_ignore_ascii_case("dependencies.") {
        let owner_raw = trimmed[prefix_len..].trim();
        return Some(unquote_toml_string(owner_raw));
    }
    None
}

/// Parses `META-INF/neoforge.mods.toml` or `META-INF/mods.toml` into `ModNode`s.
pub fn parse_mods_toml(text: &str) -> Vec<ModNode> {
    let mut mods: Vec<TomlModDraft> = Vec::new();
    let mut deps: Vec<TomlDepDraft> = Vec::new();
    let mut section = TomlSection::None;

    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'[' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                let mut end = i + 2;
                while end < bytes.len() {
                    if bytes[end] == b'"' {
                        end = scan_quoted(text, end, b'"', true);
                        continue;
                    }
                    if bytes[end] == b'\'' {
                        end = scan_quoted(text, end, b'\'', false);
                        continue;
                    }
                    if end + 1 < bytes.len() && bytes[end] == b']' && bytes[end + 1] == b']' {
                        break;
                    }
                    end += 1;
                }
                let header = text[i + 2..end].trim();
                if header.eq_ignore_ascii_case("mods") {
                    let idx = mods.len();
                    mods.push(TomlModDraft::default());
                    section = TomlSection::Mod(idx);
                } else if let Some(owner) = parse_dependencies_owner(header) {
                    let idx = deps.len();
                    deps.push(TomlDepDraft {
                        owner_id: owner,
                        ..TomlDepDraft::default()
                    });
                    section = TomlSection::Dep(idx);
                } else {
                    section = TomlSection::None;
                }
                i = (end + 2).min(bytes.len());
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            let end = scan_balanced(text, i, b'[', b']');
            section = TomlSection::None;
            i = end;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // Key-value pair: key = value
        let key_start = i;
        while i < bytes.len() && !matches!(bytes[i], b'=' | b'\n' | b'\r' | b'#') {
            if bytes[i] == b'"' {
                i = scan_quoted(text, i, b'"', true);
            } else if bytes[i] == b'\'' {
                i = scan_quoted(text, i, b'\'', false);
            } else {
                i += 1;
            }
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let key = unquote_toml_string(&text[key_start..i]);
        i += 1; // skip '='
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        if i >= bytes.len() || matches!(bytes[i], b'\n' | b'\r' | b'#') {
            continue;
        }
        let (raw_val, next_i) = read_toml_value(text, i);
        i = next_i;

        match section {
            TomlSection::Mod(idx) => {
                let entry = &mut mods[idx];
                if key.eq_ignore_ascii_case("modId") {
                    entry.mod_id = unquote_toml_string(&raw_val);
                } else if key.eq_ignore_ascii_case("version") {
                    entry.version = unquote_toml_string(&raw_val);
                } else if key.eq_ignore_ascii_case("provides") {
                    entry.provides.extend(parse_toml_string_array(&raw_val));
                }
            }
            TomlSection::Dep(idx) => {
                let entry = &mut deps[idx];
                if key.eq_ignore_ascii_case("modId") {
                    entry.target_id = unquote_toml_string(&raw_val);
                } else if key.eq_ignore_ascii_case("type") {
                    entry.dep_type = Some(unquote_toml_string(&raw_val));
                } else if key.eq_ignore_ascii_case("mandatory") {
                    let b = unquote_toml_string(&raw_val);
                    if b.eq_ignore_ascii_case("true") {
                        entry.mandatory = Some(true);
                    } else if b.eq_ignore_ascii_case("false") {
                        entry.mandatory = Some(false);
                    }
                } else if key.eq_ignore_ascii_case("ordering") {
                    entry.ordering = Some(unquote_toml_string(&raw_val));
                } else if key.eq_ignore_ascii_case("side") {
                    entry.side = Some(unquote_toml_string(&raw_val));
                }
            }
            TomlSection::None => {}
        }
    }

    let mut nodes: Vec<ModNode> = mods
        .into_iter()
        .filter(|m| !m.mod_id.trim().is_empty())
        .map(|m| ModNode {
            mod_id: m.mod_id.trim().to_string(),
            version: m.version.trim().to_string(),
            provides: m.provides,
            deps: Vec::new(),
        })
        .collect();

    for dep in deps {
        let target = dep.target_id.trim();
        if target.is_empty() {
            continue;
        }
        // Dedicated server skips CLIENT-only dependency declarations.
        if dep
            .side
            .as_deref()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("CLIENT"))
        {
            continue;
        }
        let relation = match dep.dep_type.as_deref().map(str::trim) {
            Some(t) if t.eq_ignore_ascii_case("required") => DepRelation::Required,
            Some(t) if t.eq_ignore_ascii_case("incompatible") => DepRelation::Incompatible,
            Some(_) => DepRelation::Optional,
            None => match dep.mandatory {
                Some(true) => DepRelation::Required,
                _ => DepRelation::Optional,
            },
        };
        let ordering = match dep.ordering.as_deref().map(str::trim) {
            Some(o) if o.eq_ignore_ascii_case("BEFORE") => DepOrdering::Before,
            Some(o) if o.eq_ignore_ascii_case("AFTER") => DepOrdering::After,
            _ => DepOrdering::None,
        };
        let edge = ModDepEdge {
            target_id: target.to_string(),
            relation,
            ordering,
        };

        if nodes.is_empty() {
            continue;
        }
        let owner_idx = if dep.owner_id.trim().is_empty() {
            Some(0)
        } else {
            nodes
                .iter()
                .position(|m| m.mod_id.eq_ignore_ascii_case(dep.owner_id.trim()))
                .or(Some(0))
        };
        if let Some(idx) = owner_idx {
            nodes[idx].deps.push(edge);
        }
    }

    nodes
}

// ------------------------------------------------------------ JSON Parsers

fn sanitize_lenient_json(text: &str) -> String {
    // Pass 1: escape raw control chars (\n, \r, \t) inside JSON strings.
    let mut escaped = String::with_capacity(text.len());
    let mut in_str = false;
    let mut esc = false;
    for ch in text.chars() {
        if in_str {
            if esc {
                escaped.push(ch);
                esc = false;
            } else if ch == '\\' {
                escaped.push(ch);
                esc = true;
            } else if ch == '"' {
                escaped.push(ch);
                in_str = false;
            } else if ch == '\n' {
                escaped.push_str("\\n");
            } else if ch == '\r' {
                escaped.push_str("\\r");
            } else if ch == '\t' {
                escaped.push_str("\\t");
            } else {
                escaped.push(ch);
            }
        } else {
            if ch == '"' {
                in_str = true;
            }
            escaped.push(ch);
        }
    }

    // Pass 2: strip trailing commas before ']' or '}'.
    let bytes = escaped.as_bytes();
    let mut out = String::with_capacity(escaped.len());
    let mut i = 0usize;
    in_str = false;
    esc = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            out.push(b as char);
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b',' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b']' | b'}') {
                i += 1;
                continue;
            }
        }
        out.push(b as char);
        i += 1;
    }
    out
}

fn parse_json_lenient(text: &str) -> Option<Value> {
    let trimmed = text.trim_start_matches('\u{feff}');
    serde_json::from_str::<Value>(trimmed)
        .ok()
        .or_else(|| serde_json::from_str::<Value>(&sanitize_lenient_json(trimmed)).ok())
}

/// Parses `fabric.mod.json` into a [`ModNode`].
pub fn parse_fabric_mod_json(text: &str) -> Option<ModNode> {
    let root = parse_json_lenient(text)?;
    let obj = root.as_object()?;
    let mod_id = obj.get("id")?.as_str()?.trim().to_string();
    if mod_id.is_empty() {
        return None;
    }
    let version = obj
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let provides = obj
        .get("provides")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut deps = Vec::new();
    let push_map = |field: &str, relation: DepRelation, out: &mut Vec<ModDepEdge>| {
        if let Some(map) = obj.get(field).and_then(Value::as_object) {
            for target in map.keys() {
                let t = target.trim();
                if !t.is_empty() {
                    out.push(ModDepEdge {
                        target_id: t.to_string(),
                        relation,
                        ordering: DepOrdering::None,
                    });
                }
            }
        }
    };
    push_map("depends", DepRelation::Required, &mut deps);
    push_map("recommends", DepRelation::Optional, &mut deps);
    push_map("suggests", DepRelation::Optional, &mut deps);
    push_map("breaks", DepRelation::Incompatible, &mut deps);
    push_map("conflicts", DepRelation::Incompatible, &mut deps);

    Some(ModNode {
        mod_id,
        version,
        provides,
        deps,
    })
}

/// Parses `quilt.mod.json` into a [`ModNode`].
pub fn parse_quilt_mod_json(text: &str) -> Option<ModNode> {
    let root = parse_json_lenient(text)?;
    let ql = root.get("quilt_loader").unwrap_or(&root).as_object()?;
    let mod_id = ql.get("id")?.as_str()?.trim().to_string();
    if mod_id.is_empty() {
        return None;
    }
    let version = ql
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let provides = ql
        .get("provides")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    v.as_str()
                        .or_else(|| v.get("id").and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();

    let mut deps = Vec::new();
    if let Some(arr) = ql.get("depends").and_then(Value::as_array) {
        for item in arr {
            if let Some(id) = item.as_str() {
                let t = id.trim();
                if !t.is_empty() {
                    deps.push(ModDepEdge {
                        target_id: t.to_string(),
                        relation: DepRelation::Required,
                        ordering: DepOrdering::None,
                    });
                }
            } else if let Some(obj) = item.as_object()
                && let Some(id) = obj.get("id").and_then(Value::as_str)
            {
                let t = id.trim();
                if !t.is_empty() {
                    let optional = obj
                        .get("optional")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    deps.push(ModDepEdge {
                        target_id: t.to_string(),
                        relation: if optional {
                            DepRelation::Optional
                        } else {
                            DepRelation::Required
                        },
                        ordering: DepOrdering::None,
                    });
                }
            }
        }
    }
    if let Some(arr) = ql.get("breaks").and_then(Value::as_array) {
        for item in arr {
            let id = item
                .as_str()
                .or_else(|| item.get("id").and_then(Value::as_str));
            if let Some(t) = id.map(str::trim).filter(|s| !s.is_empty()) {
                deps.push(ModDepEdge {
                    target_id: t.to_string(),
                    relation: DepRelation::Incompatible,
                    ordering: DepOrdering::None,
                });
            }
        }
    }

    Some(ModNode {
        mod_id,
        version,
        provides,
        deps,
    })
}

fn parse_legacy_forge_dep(
    raw: &str,
    default_relation: DepRelation,
    default_ordering: DepOrdering,
) -> Option<ModDepEdge> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (relation, ordering, rest) = if let Some((prefix, tail)) = trimmed.split_once(':') {
        let p = prefix.trim().to_ascii_lowercase();
        match p.as_str() {
            "required-after" => (DepRelation::Required, DepOrdering::After, tail),
            "required-before" => (DepRelation::Required, DepOrdering::Before, tail),
            "required" => (DepRelation::Required, DepOrdering::None, tail),
            "after" => (default_relation, DepOrdering::After, tail),
            "before" => (default_relation, DepOrdering::Before, tail),
            _ => (default_relation, default_ordering, trimmed),
        }
    } else {
        (default_relation, default_ordering, trimmed)
    };

    let target = rest
        .split(['@', '[', '('])
        .next()
        .unwrap_or("")
        .trim();
    if target.is_empty() || target == "*" {
        return None;
    }
    Some(ModDepEdge {
        target_id: target.to_string(),
        relation,
        ordering,
    })
}

/// Parses legacy Forge `mcmod.info` (array or `{ "modList": [...] }`) into `ModNode`s.
pub fn parse_mcmod_info(text: &str) -> Vec<ModNode> {
    let Some(root) = parse_json_lenient(text) else {
        return Vec::new();
    };
    let entries: &[Value] = if let Some(arr) = root.as_array() {
        arr.as_slice()
    } else if let Some(arr) = root.get("modList").and_then(Value::as_array) {
        arr.as_slice()
    } else {
        return Vec::new();
    };

    let mut nodes = Vec::new();
    for item in entries {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let mod_id = obj
            .get("modid")
            .or_else(|| obj.get("modId"))
            .or_else(|| obj.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if mod_id.is_empty() {
            continue;
        }
        let version = obj
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();

        // Merge edges by lowercased target_id so requiredMods + dependencies combine cleanly.
        let mut by_target: BTreeMap<String, ModDepEdge> = BTreeMap::new();
        let mut record_edge = |edge: ModDepEdge| {
            let key = edge.target_id.to_ascii_lowercase();
            if let Some(prev) = by_target.get_mut(&key) {
                if edge.relation == DepRelation::Required {
                    prev.relation = DepRelation::Required;
                }
                if prev.ordering == DepOrdering::None && edge.ordering != DepOrdering::None {
                    prev.ordering = edge.ordering;
                }
            } else {
                by_target.insert(key, edge);
            }
        };

        if let Some(arr) = obj.get("requiredMods").and_then(Value::as_array) {
            for val in arr {
                if let Some(s) = val.as_str()
                    && let Some(edge) =
                        parse_legacy_forge_dep(s, DepRelation::Required, DepOrdering::None)
                {
                    record_edge(edge);
                }
            }
        }
        if let Some(arr) = obj.get("dependencies").and_then(Value::as_array) {
            for val in arr {
                if let Some(s) = val.as_str()
                    && let Some(edge) =
                        parse_legacy_forge_dep(s, DepRelation::Optional, DepOrdering::After)
                {
                    record_edge(edge);
                }
            }
        }
        if let Some(arr) = obj.get("dependants").and_then(Value::as_array) {
            for val in arr {
                if let Some(s) = val.as_str()
                    && let Some(edge) =
                        parse_legacy_forge_dep(s, DepRelation::Optional, DepOrdering::Before)
                {
                    record_edge(edge);
                }
            }
        }

        nodes.push(ModNode {
            mod_id: mod_id.to_string(),
            version,
            provides: Vec::new(),
            deps: by_target.into_values().collect(),
        });
    }
    nodes
}

// ------------------------------------------------------------ ZIP Extractor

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

enum JarEntryKind {
    Descriptor,
    NestedJar,
}

fn classify_jar_entry(name: &str) -> Option<JarEntryKind> {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("meta-inf/versions/") {
        return None;
    }
    if (lower.starts_with("meta-inf/jarjar/") || lower.starts_with("meta-inf/jars/"))
        && lower.ends_with(".jar")
    {
        return Some(JarEntryKind::NestedJar);
    }
    match lower.as_str() {
        "meta-inf/neoforge.mods.toml"
        | "meta-inf/mods.toml"
        | "fabric.mod.json"
        | "quilt.mod.json"
        | "mcmod.info" => Some(JarEntryKind::Descriptor),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JarScan {
    IncludeNested,
    Versions,
    Root,
    FabricDiscovery,
    FabricPack,
}

impl JarScan {
    fn discovery(self) -> bool {
        matches!(self, Self::FabricDiscovery | Self::FabricPack)
    }
}

fn extract_jar_entries(jar: &[u8], scan: JarScan) -> Option<Vec<(String, Vec<u8>)>> {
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

        // Discovery must distinguish an absent descriptor from one we couldn't read.
        // FML markers alone suffice to leave the jar to its own loader.
        if scan.discovery() {
            if scan == JarScan::FabricDiscovery && is_fml_descriptor(&name) {
                return Some(Vec::new());
            }
            if name != "fabric.mod.json" {
                continue;
            }
        }
        let max_bytes = match classify_jar_entry(&name) {
            _ if scan == JarScan::Versions && name.eq_ignore_ascii_case("META-INF/MANIFEST.MF") => MAX_DESCRIPTOR_BYTES,
            Some(JarEntryKind::Descriptor) => MAX_DESCRIPTOR_BYTES,
            Some(JarEntryKind::NestedJar) if scan == JarScan::IncludeNested => MAX_NESTED_JAR_BYTES,
            _ => continue,
        };
        let payload =
            if uncompressed_size > max_bytes || u32le(jar, local_offset) != Some(0x0403_4b50) {
                None
            } else {
                let local_name_len = usize::from(u16le(jar, local_offset + 26)?);
                let local_extra_len = usize::from(u16le(jar, local_offset + 28)?);
                let start = local_offset + 30 + local_name_len + local_extra_len;
                jar.get(start..start + compressed_size)
            };
        let decoded = payload.and_then(|data| match method {
            0 if !scan.discovery() || data.len() == uncompressed_size => {
                Some(data.to_vec())
            }
            8 => {
                let mut buf = Vec::with_capacity(uncompressed_size);
                flate2::read::DeflateDecoder::new(data)
                    .take(uncompressed_size as u64 + 1)
                    .read_to_end(&mut buf)
                    .ok()?;
                (buf.len() == uncompressed_size).then_some(buf)
            }
            _ => None,
        });
        match decoded {
            Some(bytes) => out.push((name, bytes)),
            None if scan.discovery() => return None,
            None => continue,
        }
    }
    Some(out)
}

/// Server-side Java declarations. A client-only jar contributes no classes.
#[derive(Debug, Default)]
pub struct FabricServer {
    pub client_only: bool,
    pub main: Vec<String>,
    pub server: Vec<String>,
}

/// Read just root descriptors, without inflating classes or nested dependencies.
/// Preserve the existing FML path for jars that ship both loader descriptors.
pub fn fabric_server(jar: &[u8]) -> Result<Option<FabricServer>, String> {
    fabric_descriptor(jar, JarScan::Root)?
        .as_ref()
        .map(fabric_server_plan)
        .transpose()
}

fn is_fml_descriptor(path: &str) -> bool {
    matches!(path, "META-INF/mods.toml" | "META-INF/neoforge.mods.toml")
}

fn fabric_descriptor(jar: &[u8], scan: JarScan) -> Result<Option<Value>, String> {
    let entries = extract_jar_entries(jar, scan).ok_or("invalid mod archive")?;
    if entries.iter().any(|(path, _)| is_fml_descriptor(path)) {
        return Ok(None);
    }
    let mut descriptors = entries.iter().filter(|(path, _)| path == "fabric.mod.json");
    let Some((_, json)) = descriptors.next() else {
        return Ok(None);
    };
    if scan.discovery() && descriptors.next().is_some() {
        return Err("duplicate fabric.mod.json".to_owned());
    }
    let spec: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    if !spec.is_object()
        || spec
            .get("entrypoints")
            .is_some_and(|entries| !entries.is_object())
    {
        return Err("invalid Fabric entrypoint descriptor".to_owned());
    }
    Ok(Some(spec))
}

fn fabric_server_plan(spec: &Value) -> Result<FabricServer, String> {
    if spec["environment"] == "client" {
        return Ok(FabricServer {
            client_only: true,
            ..Default::default()
        });
    }
    let mut plan = FabricServer::default();
    for (kind, owners) in [("main", &mut plan.main), ("server", &mut plan.server)] {
        let Some(targets) = spec["entrypoints"].get(kind) else {
            continue;
        };
        for target in targets
            .as_array()
            .ok_or("expected an array of Fabric entrypoints")?
        {
            if let Some(adapter) = target.get("adapter")
                && adapter != "default"
            {
                return Err(format!("unsupported Fabric adapter {adapter}"));
            }
            let owner = target
                .as_str()
                .or_else(|| target["value"].as_str())
                .filter(|s| !s.is_empty() && !s.contains("::"))
                .ok_or_else(|| format!("expected a Fabric {kind} class, got {target}"))?;
            owners.push(owner.replace('.', "/"));
        }
    }
    Ok(plan)
}

/// Re-read a jar already selected for a Fabric session. Never fall back to
/// sweeping all classes if the jar changes after discovery.
pub fn selected_fabric_server(jar: &[u8]) -> Result<FabricServer, String> {
    let spec = fabric_descriptor(jar, JarScan::FabricPack)?
        .ok_or("selected jar has no Fabric descriptor")?;
    fabric_server_plan(&spec)
}

fn fabric_server_id(jar: &[u8], scan: JarScan) -> Result<Option<String>, String> {
    let Some(spec) = fabric_descriptor(jar, scan)? else {
        return Ok(None);
    };
    if let Some(env) = spec.get("environment")
        && !matches!(env.as_str(), Some("*" | "client" | "server"))
    {
        return Err(format!("invalid Fabric environment {env}"));
    }
    let id = spec["id"]
        .as_str()
        .ok_or("missing or invalid Fabric mod id")?;
    if !(2..=64).contains(&id.len())
        || !id.as_bytes()[0].is_ascii_lowercase()
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return Err(format!("invalid Fabric mod id {id:?}"));
    }
    if let Some(schema) = spec.get("schemaVersion")
        && !matches!(schema.as_u64(), Some(0 | 1))
    {
        return Err(format!("unsupported Fabric schemaVersion {schema}"));
    }
    if !spec["version"]
        .as_str()
        .is_some_and(|s| !s.trim().is_empty())
    {
        return Err("missing or invalid Fabric mod version".to_owned());
    }
    // Older Fabric descriptors used "side" before schema 1 introduced "environment".
    if (spec["schemaVersion"] != 1 && spec["side"] == "client")
        || fabric_server_plan(&spec)?.client_only
    {
        return Ok(None);
    }
    Ok(Some(id.to_owned()))
}

// A multi-loader jar alone does not tell us which entrypoint the player
// installed. Match the launcher metadata used by the desktop client.
fn profile_selects_fabric(root: &Path) -> io::Result<bool> {
    for (name, pointer) in [
        ("minecraftinstance.json", "/baseModLoader/name"),
        ("profile.json", "/loader"),
    ] {
        let path = root.join(name);
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
            Ok(meta) if !meta.is_file() || meta.len() > MAX_DESCRIPTOR_BYTES as u64 => return Ok(false),
            Ok(_) => {}
        }
        let Ok(profile) = serde_json::from_slice::<Value>(&std::fs::read(path)?) else {
            return Ok(false);
        };
        return Ok(profile.pointer(pointer).and_then(Value::as_str).is_some_and(|name| {
            name.split('-').next().is_some_and(|kind| kind.eq_ignore_ascii_case("fabric"))
        }));
    }
    Ok(false)
}

/// Select direct, regular Fabric server jars in filename order, including
/// libraries with no entrypoints. A missing mods directory is an empty set.
/// Invalid descriptors and conflicting server IDs fail the whole discovery.
pub fn discover_fabric_server_jars(mods_dir: &Path) -> io::Result<Vec<PathBuf>> {
    // A trailing separator would make symlink_metadata follow the final link.
    let mods_dir = mods_dir.components().as_path();
    match std::fs::symlink_metadata(mods_dir) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
        Ok(meta) if meta.is_symlink() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("linked mods directory: {}", mods_dir.display()),
            ));
        }
        Ok(_) => {}
    }
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(mods_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            && entry.file_type()?.is_file()
        {
            candidates.push(path);
        }
    }
    candidates.sort();
    let scan = if mods_dir.parent().map(profile_selects_fabric).transpose()?.unwrap_or(false) {
        JarScan::FabricPack
    } else {
        JarScan::FabricDiscovery
    };
    let mut selected = Vec::new();
    let mut by_id = HashMap::new();
    for path in &candidates {
        let mut file = std::fs::File::open(path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let Some(id) = fabric_server_id(&bytes, scan).map_err(|err| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {err}", path.display()),
            )
        })?
        else {
            continue;
        };
        if let Some(previous) = by_id.insert(id.clone(), path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "duplicate Fabric mod id {id:?} in {} and {}",
                    previous.display(),
                    path.display()
                ),
            ));
        }
        selected.push(path.clone());
    }
    Ok(selected)
}

/// Archive resources needed for the installed FML version index.
pub const FML_METADATA: &[&str] = &[
    "META-INF/neoforge.mods.toml",
    "META-INF/mods.toml",
    "META-INF/MANIFEST.MF",
];

/// Installed FML providers only. Never infer an ID or version from a filename,
/// an embedded dependency, or a different loader's descriptor.
pub fn fml_versions(jar: &[u8]) -> Vec<(String, String)> {
    let Some(entries) = extract_jar_entries(jar, JarScan::Versions) else {
        return Vec::new();
    };
    fml_versions_from_entries(&entries)
}

/// Resolve versions from the same root entries when the classpath scanner
/// already has the central directory and can read only the requested data.
pub fn fml_versions_from_entries(entries: &[(String, Vec<u8>)]) -> Vec<(String, String)> {
    let text = |key: &str| {
        let mut found = entries
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(key));
        let (_, value) = found.next()?;
        if found.next().is_some() {
            return None;
        }
        std::str::from_utf8(value).ok()
    };
    let Some(descriptor) =
        text("META-INF/neoforge.mods.toml").or_else(|| text("META-INF/mods.toml"))
    else {
        return Vec::new();
    };
    // Main manifest attributes end at the first blank line. Continuation
    // lines begin with one space, even in the middle of a version string.
    let version = text("META-INF/MANIFEST.MF").and_then(|manifest| {
        let mut lines = manifest
            .lines()
            .take_while(|line| !line.is_empty())
            .peekable();
        while let Some(line) = lines.next() {
            if let Some((key, value)) = line.split_once(": ")
                && key.eq_ignore_ascii_case("Implementation-Version")
            {
                let mut version = value.to_owned();
                while let Some(line) = lines.next_if(|next| next.starts_with(' ')) {
                    version.push_str(&line[1..]);
                }
                return Some(version);
            }
        }
        None
    });
    parse_mods_toml(descriptor)
        .into_iter()
        .map(|node| {
            let resolved = match &version {
                Some(v) => node.version.replace("${file.jarVersion}", v),
                None => node.version,
            };
            (node.mod_id, resolved)
        })
        .collect()
}

fn nodes_from_descriptor_texts(entries: &[(String, Vec<u8>)]) -> Vec<ModNode> {
    let find_text = |want_lower: &str| -> Option<String> {
        entries.iter().find_map(|(name, data)| {
            name.eq_ignore_ascii_case(want_lower)
                .then(|| String::from_utf8_lossy(data).into_owned())
        })
    };

    if let Some(toml) = find_text("META-INF/neoforge.mods.toml") {
        let parsed = parse_mods_toml(&toml);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    if let Some(toml) = find_text("META-INF/mods.toml") {
        let parsed = parse_mods_toml(&toml);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    if let Some(json) = find_text("fabric.mod.json")
        && let Some(node) = parse_fabric_mod_json(&json)
    {
        return vec![node];
    }
    if let Some(json) = find_text("quilt.mod.json")
        && let Some(node) = parse_quilt_mod_json(&json)
    {
        return vec![node];
    }
    if let Some(info) = find_text("mcmod.info") {
        let parsed = parse_mcmod_info(&info);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    Vec::new()
}

fn fallback_mod_id(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string()
}

fn extract_mod_nodes_from_jar(path: &Path) -> Vec<ModNode> {
    let Ok(bytes) = std::fs::read(path) else {
        return vec![ModNode {
            mod_id: fallback_mod_id(path),
            ..ModNode::default()
        }];
    };
    let extracted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        extract_jar_entries(&bytes, JarScan::IncludeNested)
    }));
    let Some(entries) = extracted.ok().flatten() else {
        return vec![ModNode {
            mod_id: fallback_mod_id(path),
            ..ModNode::default()
        }];
    };

    let mut nodes = nodes_from_descriptor_texts(&entries);
    if nodes.is_empty() {
        nodes.push(ModNode {
            mod_id: fallback_mod_id(path),
            ..ModNode::default()
        });
    }

    // Collect nested jar-in-jar mod IDs/aliases into the parent jar's `provides`.
    let mut nested_provides: HashSet<String> = HashSet::new();
    for (name, data) in &entries {
        if !matches!(classify_jar_entry(name), Some(JarEntryKind::NestedJar)) {
            continue;
        }
        if let Some(nested_entries) = extract_jar_entries(data, JarScan::Root) {
            for nested_node in nodes_from_descriptor_texts(&nested_entries) {
                nested_provides.insert(nested_node.mod_id);
                for alias in nested_node.provides {
                    nested_provides.insert(alias);
                }
            }
        }
    }
    if !nested_provides.is_empty() {
        let mut sorted_nested: Vec<String> = nested_provides.into_iter().collect();
        sorted_nested.sort();
        nodes[0].provides.extend(sorted_nested);
    }

    nodes
}

fn collect_mod_jars(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_mod_jars(&path, out);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
        {
            out.push(path);
        }
    }
}

/// Strictly read-only dependency extraction & load-order resolution over `<pack_dir>/mods/*.jar`.
pub fn analyze_pack_dependency_graph(pack_dir: &Path) -> io::Result<DepGraphReport> {
    if !pack_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("pack directory not found: {}", pack_dir.display()),
        ));
    }

    let started = Instant::now();
    let mods_dir = pack_dir.join("mods");
    let mut jar_paths = Vec::new();
    if mods_dir.is_dir() {
        collect_mod_jars(&mods_dir, &mut jar_paths);
    }

    let workers = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(jar_paths.len().max(1));

    let mut per_jar: Vec<Vec<ModNode>> = vec![Vec::new(); jar_paths.len()];
    if workers <= 1 || jar_paths.len() < 8 {
        for (idx, path) in jar_paths.iter().enumerate() {
            per_jar[idx] = extract_mod_nodes_from_jar(path);
        }
    } else {
        let chunk_size = jar_paths.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for (chunk_idx, chunk) in jar_paths.chunks(chunk_size).enumerate() {
                let start_idx = chunk_idx * chunk_size;
                handles.push(scope.spawn(move || {
                    chunk
                        .iter()
                        .enumerate()
                        .map(|(offset, path)| (start_idx + offset, extract_mod_nodes_from_jar(path)))
                        .collect::<Vec<_>>()
                }));
            }
            for handle in handles {
                if let Ok(results) = handle.join() {
                    for (idx, nodes) in results {
                        per_jar[idx] = nodes;
                    }
                }
            }
        });
    }

    let all_nodes: Vec<ModNode> = per_jar.into_iter().flatten().collect();
    let mut report = resolve_mod_load_order(&all_nodes);
    report.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(report)
}
