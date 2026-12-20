//! NeoForge mod construction in stock order. FML constructs each mod after
//! its ordering predecessors and skips it when one of them threw. Stock
//! never sweeps class initializers speculatively, so neither does this.
use super::ModBeTicker;
use mchyper_mmt::neoforge_discovery::OrderedMod;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write as _,
    path::Path,
};

/// Counts for one construction pass; `rows` is the full receipt.
#[derive(Debug, Default)]
pub struct NeoForgeConstructReceipt {
    pub clean: usize,
    pub failed: usize,
    pub skipped: usize,
    pub without_entrypoint: usize,
    pub unlisted: usize,
    /// `mod_id  file  class  outcome  ms  detail`, one per attempt or skip.
    pub rows: Vec<String>,
}

impl ModBeTicker {
    /// What FML provides before construction: the server folder as a
    /// read-only game directory (writes stay in memory) and the selected
    /// jars as one application index for services and resources.
    pub(crate) fn prepare_neoforge(&mut self, jars: &[std::path::PathBuf], game_dir: &Path) -> Result<(), String> {
        self.shim_probe.mount_game_directory(&mut self.loader, game_dir)?;
        use mchyper_mmt::dep_graph::{FML_METADATA, MAX_DESCRIPTOR_BYTES};
        let index = mchyper_jvmrt::platform_loader::PlatformClassIndex::from_jars_with_resources(
            jars.to_vec(),
            FML_METADATA,
            MAX_DESCRIPTOR_BYTES,
            |_, _| {},
        );
        self.loader.set_application_index(std::sync::Arc::new(index));
        Ok(())
    }

    pub(crate) fn run_neoforge_mods(
        &mut self,
        order: &[OrderedMod],
        receipts: Option<&Path>,
    ) -> NeoForgeConstructReceipt {
        let trace = std::env::var_os("MCHYPER_TRACE_BLOCK_STATES").is_some();
        // Inner loop: construct only these mods and their ordering predecessors.
        let only: Option<BTreeSet<String>> = std::env::var("MCHYPER_CONSTRUCT_ONLY").ok().map(|list| {
            let mut wanted: BTreeSet<String> = list.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
            for module in order.iter().rev() {
                if wanted.contains(&module.mod_id) {
                    wanted.extend(module.predecessors.iter().cloned());
                }
            }
            wanted
        });
        // Print the hottest methods of each constructor slower than 1 s.
        let profile_top: usize = std::env::var("MCHYPER_PROFILE_METHODS").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
        if profile_top > 0 {
            self.loader.enable_method_profile();
        }
        let mut by_mod: BTreeMap<String, Vec<(String, String, Vec<String>)>> = BTreeMap::new();
        for entry in self.loader.mod_entrypoints() {
            by_mod.entry(entry.1.clone()).or_default().push(entry);
        }
        let mut receipt = NeoForgeConstructReceipt::default();
        // Append each row as it is decided so an interrupted launch keeps them.
        let mut sink = receipts.and_then(|path| match std::fs::File::create(path) {
            Ok(mut file) => {
                let _ = writeln!(file, "mod_id\tfile\tclass\toutcome\tms\tdetail");
                eprintln!("session phase: construction receipts in {}", path.display());
                Some(file)
            }
            Err(err) => {
                eprintln!("construction receipts not written to {}: {err}", path.display());
                None
            }
        });
        let mut emit = |rows: &mut Vec<String>, row: String| {
            if let Some(file) = sink.as_mut() {
                let _ = writeln!(file, "{row}");
                let _ = file.flush();
            }
            rows.push(row);
        };
        let mut broken: BTreeSet<String> = BTreeSet::new();
        let clean_text = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        for module in order {
            if only.as_ref().is_some_and(|only| !only.contains(&module.mod_id)) {
                by_mod.remove(&module.mod_id);
                continue;
            }
            let file = module.file_name.as_deref().unwrap_or("-");
            let mut entries = by_mod.remove(&module.mod_id).unwrap_or_default();
            entries.sort();
            if let Some(dep) = module.predecessors.iter().find(|p| broken.contains(*p)) {
                broken.insert(module.mod_id.clone());
                receipt.skipped += 1;
                emit(&mut receipt.rows, format!("{}\t{file}\t-\tskipped\t0\tpredecessor {dep} failed", module.mod_id));
                continue;
            }
            if entries.is_empty() {
                receipt.without_entrypoint += 1;
                continue;
            }
            for entry in entries {
                let class = entry.0.clone();
                let started = std::time::Instant::now();
                let mut detail = String::from("unsupported constructor parameters");
                let (ok, failed) = self.run_constructors(vec![entry], trace, |_, outcome| {
                    detail = match outcome {
                        Ok(()) => String::new(),
                        Err(err) => err,
                    };
                });
                let ms = started.elapsed().as_millis();
                if profile_top > 0 {
                    let rows = self.loader.take_method_profile();
                    if ms >= 1000 {
                        eprintln!("profile {} {ms} ms, top self time:", module.mod_id);
                        for (method, calls, incl, own) in rows.iter().take(profile_top) {
                            eprintln!("  self {:>8} ms  incl {:>8} ms  calls {calls:>9}  {method}", own / 1_000_000, incl / 1_000_000);
                        }
                    }
                }
                let outcome = if ok.contains(&class) {
                    receipt.clean += 1;
                    "clean"
                } else {
                    broken.insert(module.mod_id.clone());
                    receipt.failed += 1;
                    if failed.contains(&class) { "failed" } else { "unsupported" }
                };
                emit(&mut receipt.rows, format!(
                    "{}\t{file}\t{class}\t{outcome}\t{ms}\t{}",
                    module.mod_id,
                    clean_text(&detail)
                ));
            }
        }
        // `@Mod` classes whose ID no selected file declares: stock rejects them.
        for (mod_id, entries) in by_mod.into_iter().filter(|_| only.is_none()) {
            for entry in entries {
                receipt.unlisted += 1;
                emit(&mut receipt.rows, format!("{mod_id}\t-\t{}\tunlisted\t0\tno selected file declares this mod", entry.0));
            }
        }
        let suppliers = self.runtime.registered_block_suppliers.len();
        let sample: Option<usize> = std::env::var("MCHYPER_MATERIALIZE_SAMPLE").ok().and_then(|n| n.parse().ok());
        if let Some(limit) = sample {
            // Bounded look at the post-construction pass: per-supplier cost
            // of the first `limit` suppliers, slowest first.
            let started = std::time::Instant::now();
            let mut timings = self.materialize_block_states_sample(limit);
            let total = started.elapsed().as_millis();
            eprintln!(
                "session phase: sampled {} of {suppliers} block suppliers in {total} ms ({:.1} ms each)",
                timings.len(),
                total as f64 / timings.len().max(1) as f64
            );
            timings.sort_by_key(|row| std::cmp::Reverse(row.1));
            for (id, ms) in timings.iter().take(10) {
                eprintln!("  supplier {ms:>6} ms  {id}");
            }
            if profile_top > 0 {
                eprintln!("profile block suppliers, top self time:");
                for (method, calls, incl, own) in self.loader.take_method_profile().iter().take(profile_top) {
                    eprintln!("  self {:>8} ms  incl {:>8} ms  calls {calls:>9}  {method}", own / 1_000_000, incl / 1_000_000);
                }
            }
        } else if only.is_some() || profile_top > 0 {
            // Construct-only and profiling runs measure constructors alone.
            eprintln!("session phase: skipped materializing {suppliers} block suppliers (construct-only or profiling run)");
        } else {
            let started = std::time::Instant::now();
            self.materialize_registered_block_states();
            eprintln!(
                "session phase: materialized {suppliers} block suppliers in {} ms",
                started.elapsed().as_millis()
            );
        }
        eprintln!(
            "session phase: NeoForge construction {} clean, {} failed, {} skipped after a failed predecessor, {} unlisted, {} mods without an entrypoint",
            receipt.clean, receipt.failed, receipt.skipped, receipt.unlisted, receipt.without_entrypoint
        );
        if only.is_some() {
            // Construct-only is an inner-loop measurement: receipts are
            // already flushed, and world startup is not part of it.
            eprintln!("session phase: construct-only run complete, exiting");
            std::process::exit(0);
        }
        receipt
    }
}
