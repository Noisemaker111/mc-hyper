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
        for (mod_id, entries) in by_mod {
            for entry in entries {
                receipt.unlisted += 1;
                emit(&mut receipt.rows, format!("{mod_id}\t-\t{}\tunlisted\t0\tno selected file declares this mod", entry.0));
            }
        }
        self.materialize_registered_block_states();
        eprintln!(
            "session phase: NeoForge construction {} clean, {} failed, {} skipped after a failed predecessor, {} unlisted, {} mods without an entrypoint",
            receipt.clean, receipt.failed, receipt.skipped, receipt.unlisted, receipt.without_entrypoint
        );
        receipt
    }
}
