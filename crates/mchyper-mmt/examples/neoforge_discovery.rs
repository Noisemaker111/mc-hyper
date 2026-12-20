//! Print the stock NeoForge selection for a server folder as TSV:
//! `kind  file  parent  sha256  copies` (parent and digest are `-` for root
//! jars; copies is `differ` when several parents ship different bytes).
//!   cargo run -p mchyper-mmt --example neoforge_discovery -- SERVER_DIR [UNIVERSAL_JAR]
//! The universal jar defaults to the server folder's own NeoForge install.
use mchyper_mmt::neoforge_discovery::{construction_order, discover_neoforge_mods, neoforge_server_install};
use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("usage: neoforge_discovery SERVER_DIR"));
    let (version, universal) = match std::env::args().nth(2) {
        Some(jar) => ("external".to_owned(), PathBuf::from(jar)),
        None => neoforge_server_install(&dir).expect("no NeoForge server install"),
    };
    let report = discover_neoforge_mods(&dir.join("mods"), &[universal], &["minecraft"]).expect("discovery");
    eprintln!("neoforge {version}: {} files", report.files.len());
    for file in &report.files {
        println!(
            "{}\t{}\t{}\t{}\t{}",
            file.kind.name(),
            file.file_name,
            file.parent.as_deref().unwrap_or("-"),
            file.sha256().unwrap_or_else(|| "-".into()),
            if file.ambiguous_copy { "differ" } else { "same" }
        );
    }
    match construction_order(&report, &dir) {
        Ok(order) => {
            for (i, m) in order.iter().enumerate() {
                eprintln!("order\t{i}\t{}\t{}", m.mod_id, m.predecessors.join(","));
            }
        }
        Err(err) => eprintln!("error\t{err}"),
    }
    for path in &report.service_jars {
        eprintln!("service\t{}", path.display());
    }
    for (path, why) in &report.skipped {
        eprintln!("skipped\t{}\t{why}", path.display());
    }
    for warning in &report.warnings {
        eprintln!("warning\t{warning}");
    }
    for error in &report.errors {
        eprintln!("error\t{error}");
    }
    if !report.errors.is_empty() {
        std::process::exit(3);
    }
}
