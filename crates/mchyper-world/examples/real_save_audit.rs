//! Real-world save auditor CLI.
//!
//! Usage: `cargo run --release -p mchyper-world --example real_save_audit -- <path-to-mca-or-dir>`
//!
//! Audits one `.mca` file, or every `.mca` file found recursively under
//! a directory. Prints a compact summary and exits `0` only when every
//! file parsed and round-tripped with zero structural diffs.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use mchyper_world::audit::audit_region_bytes;

fn collect_mca_files(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_path_buf()];
    }
    let mut out = Vec::new();
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        children.sort();
        for child in children {
            if child.is_dir() {
                stack.push(child);
            } else if child.extension().is_some_and(|ext| ext == "mca") {
                out.push(child);
            }
        }
    }
    out.sort();
    out
}

fn main() -> ExitCode {
    let started = Instant::now();
    let Some(arg) = std::env::args().nth(1) else {
        eprintln!("usage: real_save_audit <path-to-mca-or-dir>");
        return ExitCode::from(2);
    };
    let path = Path::new(&arg);
    if !path.exists() {
        eprintln!("path does not exist: {}", path.display());
        return ExitCode::from(1);
    }
    let files = collect_mca_files(path);
    if files.is_empty() {
        eprintln!("no .mca files found under {}", path.display());
        return ExitCode::from(1);
    }

    let mut total_chunks: usize = 0;
    let mut total_tags: usize = 0;
    let mut total_diffs: usize = 0;
    let mut failures = 0usize;

    for file in &files {
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(err) => {
                eprintln!("{}: read failed: {err}", file.display());
                failures += 1;
                continue;
            }
        };
        let label = file
            .file_name()
            .map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned());
        match audit_region_bytes(&bytes, &label) {
            Ok(report) => {
                total_chunks += report.populated_chunks;
                total_tags += report.tag_count;
                total_diffs += report.diff_count();
                println!(
                    "{} chunks={} tags={} diffs={} dataVersion={:?} sections={}",
                    file.display(),
                    report.populated_chunks,
                    report.tag_count,
                    report.diff_count(),
                    report.data_version,
                    report.section_count,
                );
                for diff in &report.diffs {
                    eprintln!("{}: {diff}", file.display());
                }
            }
            Err(err) => {
                eprintln!("{}: audit failed: {err}", file.display());
                failures += 1;
            }
        }
    }

    let elapsed_ms = started.elapsed().as_millis();
    println!(
        "files={} chunks={} tags={} diffs={} failures={} elapsedMs={}",
        files.len(),
        total_chunks,
        total_tags,
        total_diffs,
        failures,
        elapsed_ms
    );
    if total_diffs == 0 && failures == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
