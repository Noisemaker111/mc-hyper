//! `mchyper-server`: MC Hyper's pure-Rust binary entry point. No JVM, no
//! native libraries — it prints a version banner and runs a one-shot
//! self-check across every sibling crate so a broken link between crates
//! fails loudly at startup instead of mid-tick.

use std::process::ExitCode;

const USAGE: &str = "Usage: mchyper-server [--version] [--help]";

/// Exercises each sibling crate once and reports whether every result
/// was the expected one. Returns `false` on the first surprise.
fn self_check() -> bool {
    use mchyper_aot::{CompileResult, CompileUnit, Compiler, CountingCompiler, IrFunc};
    use mchyper_core::{BlockPos, ShapeHash, SplitMix64};
    use mchyper_jvmrt::IndexedVec;
    use mchyper_mmt::{FixFamily, IrType, ServerMapRow};
    use mchyper_proto::encode_varint;
    use mchyper_world::{SectionIdx, pack_local};

    let pos = BlockPos::new(-1, 64, 15);
    let mut rng = SplitMix64::new(0x4D43_4859_5045_5200);
    let rng_ok = rng.next_u64() != 0 && rng.next_below(16) < 16;

    let shape = ShapeHash::new([7; 8]);
    let row = ServerMapRow::new(1, shape, FixFamily::Vectorized, IrType::I32);
    let mut func = IrFunc::new("self-check", IrType::I32, shape);
    func.add_block();

    let mut indexed: IndexedVec<BlockPos> = IndexedVec::new();
    indexed.push(pos);
    indexed.push(pos);

    rng_ok
        && pos.chunk() == mchyper_core::ChunkPos::new(-1, 0)
        && SectionIdx::from_block_pos(&pos) == SectionIdx::new(4)
        && pack_local(1, 2, 3) == Ok((2 * 16 + 3) * 16 + 1)
        && encode_varint(-1) == [0xFF, 0xFF, 0xFF, 0xFF, 0x0F]
        && row.matches_shape(&shape)
        && !row.matches_shape(&ShapeHash::ZERO)
        && matches!(
            CountingCompiler.compile(&CompileUnit::new(func)),
            CompileResult::Compiled { .. }
        )
        && indexed.count_of(&pos) == 2
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => {
            println!(
                "mchyper-server {} (pure Rust, zero JVM)",
                env!("CARGO_PKG_VERSION")
            );
            if self_check() {
                println!("self-check: ok (all crates linked)");
                ExitCode::SUCCESS
            } else {
                eprintln!("self-check: FAILED");
                ExitCode::FAILURE
            }
        }
        [flag] if flag == "--version" || flag == "-V" => {
            println!(
                "mchyper-server {} (pure Rust, zero JVM)",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("Unknown arguments: {}\n{USAGE}", args.join(" "));
            ExitCode::from(2)
        }
    }
}
