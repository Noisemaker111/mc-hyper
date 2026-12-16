//! Unified, read-only, deterministic modpack runtime plan orchestrator.
//!
//! Runs all 7 pure-Rust modpack intelligence stages against an existing
//! server/modpack directory while writing all disk caches strictly inside an
//! external `cache_dir` (refusing `cache_dir` inside or equal to `pack_dir`).

use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use crate::access_widener::{PackAccessPlan, scan_pack_access_rules};
use crate::auto_map::load_or_generate_pack_auto_map;
use crate::coexist::{CoexistencePlan, analyze_coexistence};
use crate::content_registry::{PackContentRegistry, load_or_extract_pack_content_registry};
use crate::kubejs_recipes::apply_kubejs_scripts;
use crate::map_jsonl::ServerMapCorpus;
use crate::pack_config::{PackConfigInventory, inspect_pack_configs};
use crate::pack_import::{ServerPackProfile, inspect_existing_server};

/// Request parameters for preparing a complete [`PackRuntimePlan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackPipelineRequest {
    pub pack_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub auto_map_max_jars: usize,
    pub apply_kubejs: bool,
}

/// Per-stage and total wall-clock timings (in milliseconds) for [`prepare_pack_runtime_plan`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PackPipelineTimings {
    pub inspect_ms: u64,
    pub coexist_ms: u64,
    pub access_ms: u64,
    pub config_ms: u64,
    pub content_ms: u64,
    pub kubejs_ms: u64,
    pub auto_map_ms: u64,
    pub total_ms: u64,
}

/// Complete read-only runtime plan for booting a modpack on MC Hyper.
#[derive(Debug, Clone)]
pub struct PackRuntimePlan {
    pub profile: ServerPackProfile,
    pub coexistence: CoexistencePlan,
    pub access_plan: PackAccessPlan,
    pub config_inventory: PackConfigInventory,
    pub content_registry: PackContentRegistry,
    pub content_cache_hit: bool,
    pub kubejs_removed_recipes: usize,
    pub kubejs_added_recipes: usize,
    pub auto_map_corpus: ServerMapCorpus,
    pub auto_map_cache_hit: bool,
    pub timings: PackPipelineTimings,
}

impl PackRuntimePlan {
    /// Formats a concise one-line summary of the prepared pack runtime plan.
    pub fn format_summary(&self) -> String {
        format!(
            "pack_plan: mods={} active={}/12 suppressed={} at_rules={} blocks={} recipes={} kubejs=-{}/+{} map_rows={} content_hit={} map_hit={} total_ms={}",
            self.profile.mods.len(),
            self.coexistence.active_families.len(),
            self.coexistence.suppressed_mixin_entries.len(),
            self.access_plan.merged_rules.len(),
            self.content_registry.blocks.len(),
            self.content_registry.recipes.len(),
            self.kubejs_removed_recipes,
            self.kubejs_added_recipes,
            self.auto_map_corpus.len(),
            self.content_cache_hit,
            self.auto_map_cache_hit,
            self.timings.total_ms,
        )
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn lexical_normalize(path: &Path) -> io::Result<PathBuf> {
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
    let lex = lexical_normalize(path)?;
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

fn ensure_cache_outside_pack(pack_dir: &Path, cache_dir: &Path) -> io::Result<()> {
    let lex_pack = lexical_normalize(pack_dir)?;
    let lex_cache = lexical_normalize(cache_dir)?;
    if lex_cache.starts_with(&lex_pack) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "refusing to place cache_dir ({}) inside pack_dir ({})",
                cache_dir.display(),
                pack_dir.display()
            ),
        ));
    }
    if pack_dir.exists() {
        let canon_pack = std::fs::canonicalize(pack_dir)?;
        let canon_cache = resolve_with_existing_ancestor(cache_dir)?;
        if canon_cache.starts_with(&canon_pack) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "refusing to place cache_dir ({}) inside pack_dir ({})",
                    cache_dir.display(),
                    pack_dir.display()
                ),
            ));
        }
    }
    Ok(())
}

/// Runs all 7 read-only modpack intelligence stages in deterministic order,
/// persisting caches strictly inside `req.cache_dir` and returning a unified
/// [`PackRuntimePlan`].
///
/// Fails closed with [`io::ErrorKind::InvalidInput`] if `req.cache_dir` lies
/// inside or equals `req.pack_dir`.
pub fn prepare_pack_runtime_plan(req: &PackPipelineRequest) -> io::Result<PackRuntimePlan> {
    let total_started = Instant::now();

    ensure_cache_outside_pack(&req.pack_dir, &req.cache_dir)?;
    if !req.pack_dir.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("pack_dir does not exist: {}", req.pack_dir.display()),
        ));
    }
    if !req.pack_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("pack_dir is not a directory: {}", req.pack_dir.display()),
        ));
    }

    std::fs::create_dir_all(&req.cache_dir)?;

    let inspect_started = Instant::now();
    let profile = inspect_existing_server(&req.pack_dir)
        .map_err(|err| io::Error::other(format!("inspect_existing_server failed: {err}")))?;
    let inspect_ms = elapsed_ms(inspect_started);

    let coexist_started = Instant::now();
    let coexistence = analyze_coexistence(&profile);
    let coexist_ms = elapsed_ms(coexist_started);

    let access_started = Instant::now();
    let access_plan = scan_pack_access_rules(&req.pack_dir)?;
    let access_ms = elapsed_ms(access_started);

    let config_started = Instant::now();
    let config_inventory = inspect_pack_configs(&req.pack_dir)?;
    let config_ms = elapsed_ms(config_started);

    let content_started = Instant::now();
    let mut content_result = load_or_extract_pack_content_registry(&req.pack_dir, &req.cache_dir)?;
    let content_ms = elapsed_ms(content_started);

    let kubejs_started = Instant::now();
    let (kubejs_removed_recipes, kubejs_added_recipes) = if req.apply_kubejs {
        let report = apply_kubejs_scripts(&req.pack_dir, &mut content_result.registry)?;
        (report.recipes_removed, report.recipes_added)
    } else {
        (0, 0)
    };
    let kubejs_ms = elapsed_ms(kubejs_started);

    let auto_map_started = Instant::now();
    let auto_map_result =
        load_or_generate_pack_auto_map(&req.pack_dir, &req.cache_dir, req.auto_map_max_jars, true)?;
    let auto_map_ms = elapsed_ms(auto_map_started);

    let total_ms = elapsed_ms(total_started);

    Ok(PackRuntimePlan {
        profile,
        coexistence,
        access_plan,
        config_inventory,
        content_registry: content_result.registry,
        content_cache_hit: content_result.cache_hit,
        kubejs_removed_recipes,
        kubejs_added_recipes,
        auto_map_corpus: auto_map_result.corpus,
        auto_map_cache_hit: auto_map_result.cache_hit,
        timings: PackPipelineTimings {
            inspect_ms,
            coexist_ms,
            access_ms,
            config_ms,
            content_ms,
            kubejs_ms,
            auto_map_ms,
            total_ms,
        },
    })
}
