//! `mchyper-server`: MC Hyper's pure-Rust binary entry point. No JVM, no
//! native libraries — with no arguments it prints a version banner and
//! runs a one-shot self-check across every sibling crate so a broken link
//! between crates fails loudly at startup instead of mid-tick. With
//! `--serve` it runs the live pure-Rust Minecraft 1.21.1 server.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mchyper_mmt::auto_map::{
    AutoMapRequest, generate_pack_auto_map, load_or_generate_pack_auto_map,
};
use mchyper_server::chaos_bench::{
    ChaosConfig, format_showcase, run_chaos_comparison, run_scaling_sweep,
};
use mchyper_server::mod_runtime::ModRuntime;
use mchyper_server::pack_gap_census::{
    PackGapOptions, format_gap_census_json, format_gap_census_report, scan_pack_gaps,
};
use mchyper_server::pack_runner::{
    DEFAULT_AOT_COMPILE_LIMIT, DropInOptions, DropInVanillaOptions, DropInVanillaSession,
    format_dropin_report, inspect_pack_dir, start_dropin_server_with_world_override,
    start_dropin_vanilla_multiplayer, start_dropin_vanilla_with_options, start_dropin_with_options,
};
use mchyper_server::rcon::{RconConfig, RconServer};
use mchyper_server::runtime_inventory::{
    RuntimeInventoryOptions, format_runtime_inventory_report, run_runtime_inventory,
};
mod fleet_emit;

use mchyper_server::server::{HyperServer, ServerConfig, serve};
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};
use mchyper_server::world_store::WorldStore;

const USAGE: &str = "Usage: mchyper-server [--version] [--help]";
const SERVE_USAGE: &str = concat!(
    "       --serve --bind <addr> [--world <dir>] [--max-ticks <n>]\n",
    "       [--motd <text>] [--max-players <n>] [--view-distance <n>]\n",
    "       [--mods <path>] [--map <map.jsonl>]\n",
    "       --trace-ticks <n> --trace-out <path.json> [--world <dir>]\n",
    "       --bench-mod <file.java> --method <name> [--n <n>]\n",
    "       --generate-world <dir> [--seed <u64>] [--radius <r>]\n",
    "       --bench-4base [--bases 4] [--ticks 100]\n",
    "       --serve --vanilla --bind <addr> [--world <dir>] [--max-ticks <n>] [--save-world] [--multiplayer]\n",
    "       [--mod-jar <path> ...] [--libs-dir <dir> ...] [--live-tick] [--live-tick-ms <ms>] [--rcon-bind <addr>] [--rcon-password <secret>]\n",
    "       --doctor <pack-dir> [--map <map.jsonl>]\n",
    "       --gap-census <pack-or-mods-dir> [--libs <libs-dir> ...] [--top <n>] [--json <out.json>]\n",
    "       --runtime-inventory [--mc-jar <jar> ...] [--libs <dir> ...] [--jmods <dir> ...] [--pack <dir>] [--top <n>] [--shim-links <tsv>]\n",
    "       --auto-map <pack-dir> (--out <jsonl-path> | --cache-dir <dir>) [--max-jars <n>]\n",
    "       --serve --pack <pack-dir> [--bind <addr>] [--vanilla] [--multiplayer] [--max-ticks <n>]\n",
    "       [--world <world-dir>] [--aot-limit <n>] [--aot-cache <dir>] [--auto-map-limit <n>]\n",
    "       [--live-tick] [--live-tick-ms <ms>] [--sync-content] [--save-world] [--mod-jar <path> ...]\n",
    "       [--libs-dir <dir> ...] [--rcon-bind <addr>] [--rcon-password <secret>]\n",
    "       --bench-scale [--ticks 100]"
);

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

fn usage_error(message: &str) -> ExitCode {
    eprintln!("{message}\n{USAGE}\n{SERVE_USAGE}");
    ExitCode::from(2)
}

/// Trims stray `\r` / whitespace from CLI path arguments (e.g. CRLF shell lines).
fn clean_cli_path(raw: &str) -> PathBuf {
    PathBuf::from(raw.trim())
}

fn resolve_rcon_config(
    rcon_bind: Option<String>,
    rcon_password: Option<String>,
) -> Result<Option<RconConfig>, &'static str> {
    match (rcon_bind, rcon_password) {
        (None, None) => Ok(None),
        (Some(_), None) => Err("--rcon-bind requires --rcon-password"),
        (Some(bind), Some(_)) if bind.trim().is_empty() => Err("--rcon-bind must not be empty"),
        (_, Some(password)) if password.trim().is_empty() => {
            Err("--rcon-password must not be empty")
        }
        (bind, Some(password)) => Ok(Some(RconConfig {
            bind_addr: bind.unwrap_or_else(|| "127.0.0.1:0".to_string()),
            password,
        })),
    }
}

fn run_serve(args: &[String]) -> ExitCode {
    let mut config = ServerConfig::default();
    let mut vanilla = false;
    let mut save_world = false;
    let mut multiplayer = false;
    let mut sync_content = true;
    let mut max_ticks: Option<u64> = None;
    let mut pack_dir: Option<PathBuf> = None;
    let mut bind_override: Option<String> = None;
    let mut aot_limit: usize = DEFAULT_AOT_COMPILE_LIMIT;
    let mut aot_cache_dir: Option<PathBuf> = None;
    let mut auto_map_limit: Option<usize> = None;
    let mut live_tick_interval_ms: Option<u64> = None;
    let mut rcon_bind: Option<String> = None;
    let mut rcon_password: Option<String> = None;
    let mut mod_jars: Vec<PathBuf> = Vec::new();
    let mut libs_dirs: Vec<PathBuf> = Vec::new();
    let mut index = 0usize;
    while index < args.len() {
        let flag = args[index].as_str();
        index += 1;
        match flag {
            "--bind" | "--world" | "--motd" | "--max-ticks" | "--max-players"
            | "--view-distance" | "--mods" | "--map" | "--pack" | "--aot-limit"
            | "--aot-cache" | "--auto-map-limit" | "--live-tick-ms" | "--rcon-bind"
            | "--rcon-password" | "--mod-jar" | "--libs-dir" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {flag}"));
                };
                index += 1;
                match flag {
                    "--bind" => {
                        config.bind_addr.clone_from(value);
                        bind_override = Some(value.clone());
                    }
                    "--pack" => pack_dir = Some(clean_cli_path(value)),
                    "--world" => config.world_dir = Some(clean_cli_path(value)),
                    "--motd" => config.motd.clone_from(value),
                    "--max-ticks" => match value.parse::<u64>() {
                        Ok(parsed) => max_ticks = Some(parsed),
                        Err(error) => {
                            return usage_error(&format!("invalid --max-ticks value: {error}"));
                        }
                    },
                    "--max-players" => match value.parse::<i32>() {
                        Ok(parsed) => config.max_players = parsed,
                        Err(error) => {
                            return usage_error(&format!("invalid --max-players value: {error}"));
                        }
                    },
                    "--view-distance" => match value.parse::<i32>() {
                        Ok(parsed) => config.view_distance = parsed,
                        Err(error) => {
                            return usage_error(&format!("invalid --view-distance value: {error}"));
                        }
                    },
                    "--mods" => config.mods_dir = Some(clean_cli_path(value)),
                    "--map" => config.server_map = Some(clean_cli_path(value)),
                    "--aot-limit" => match value.parse::<usize>() {
                        Ok(parsed) => aot_limit = parsed,
                        Err(error) => {
                            return usage_error(&format!("invalid --aot-limit value: {error}"));
                        }
                    },
                    "--aot-cache" => aot_cache_dir = Some(clean_cli_path(value)),
                    "--auto-map-limit" => match value.parse::<usize>() {
                        Ok(parsed) => auto_map_limit = Some(parsed),
                        Err(error) => {
                            return usage_error(&format!(
                                "invalid --auto-map-limit value: {error}"
                            ));
                        }
                    },
                    "--live-tick-ms" => match value.parse::<u64>() {
                        Ok(parsed) => live_tick_interval_ms = Some(parsed.max(1)),
                        Err(error) => {
                            return usage_error(&format!("invalid --live-tick-ms value: {error}"));
                        }
                    },
                    "--rcon-bind" => rcon_bind = Some(value.clone()),
                    "--rcon-password" => rcon_password = Some(value.clone()),
                    "--mod-jar" => mod_jars.push(clean_cli_path(value)),
                    "--libs-dir" => libs_dirs.push(clean_cli_path(value)),
                    _ => return usage_error(&format!("unknown flag: {flag}")),
                }
            }
            "--vanilla" => vanilla = true,
            "--save-world" => save_world = true,
            "--multiplayer" => multiplayer = true,
            "--sync-content" => sync_content = true,
            "--no-sync-content" => sync_content = false,
            "--live-tick" => live_tick_interval_ms = Some(50),
            _ => return usage_error(&format!("unknown flag: {flag}")),
        }
    }
    // The live loop sends Play keep-alives. Without it an idle vanilla
    // multiplayer client times out 30 seconds after the join burst.
    if multiplayer {
        live_tick_interval_ms.get_or_insert(50);
    }
    let rcon_config = match resolve_rcon_config(rcon_bind, rcon_password) {
        Ok(cfg) => cfg,
        Err(message) => return usage_error(message),
    };
    // Drop-in mode: boot directly on an existing server folder,
    // inheriting its server.properties; pack files are never saved over.
    if let Some(pack_dir) = pack_dir {
        return run_serve_pack(
            &pack_dir,
            bind_override.as_deref(),
            vanilla,
            max_ticks,
            config.world_dir.as_deref(),
            aot_limit,
            aot_cache_dir.as_deref(),
            auto_map_limit,
            live_tick_interval_ms,
            sync_content,
            save_world,
            multiplayer,
            rcon_config,
            mod_jars,
            libs_dirs,
        );
    }
    if !vanilla && rcon_config.is_some() {
        return usage_error("--rcon-password requires --vanilla or --pack --vanilla");
    }
    if !vanilla && !mod_jars.is_empty() {
        return usage_error("--mod-jar requires --vanilla or --pack");
    }
    // A fresh empty `--world` dir gets playable procedural terrain
    // before the server opens it, so first boot streams real chunks.
    if let Some(world_dir) = config.world_dir.clone() {
        match WorldStore::open(&world_dir) {
            Ok(mut store) => match store.ensure_spawn_chunks(0x5EED_1211, 2) {
                Ok(0) => {}
                Ok(chunks) => println!(
                    "generated fresh world spawn chunks: dir={} chunks={chunks}",
                    world_dir.display()
                ),
                Err(error) => {
                    eprintln!("mchyper-server failed: {error}");
                    return ExitCode::FAILURE;
                }
            },
            Err(error) => {
                eprintln!("mchyper-server failed: {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    if vanilla {
        return run_serve_vanilla(
            &config,
            max_ticks,
            save_world,
            multiplayer,
            live_tick_interval_ms,
            rcon_config,
            mod_jars,
            libs_dirs,
        );
    }
    match serve(config, max_ticks) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mchyper-server failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn wait_for_max_ticks(max_ticks: Option<u64>) {
    let mut ticks: u64 = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(50));
        ticks += 1;
        if let Some(limit) = max_ticks
            && ticks >= limit
        {
            break;
        }
    }
}

/// `--serve --vanilla`: exact Vanilla 1.21.1 session server (status
/// ping + login/config/play) on the requested bind/world.
#[allow(clippy::too_many_arguments)]
fn run_serve_vanilla(
    config: &ServerConfig,
    max_ticks: Option<u64>,
    save_world: bool,
    multiplayer: bool,
    live_tick_interval_ms: Option<u64>,
    rcon_config: Option<RconConfig>,
    mod_jars: Vec<PathBuf>,
    libs_dirs: Vec<PathBuf>,
) -> ExitCode {
    let has_mod_jars = !mod_jars.is_empty();
    let session_config = VanillaSessionConfig {
        bind_addr: config.bind_addr.clone(),
        motd: config.motd.clone(),
        max_players: config.max_players,
        world_dir: config.world_dir.clone(),
        save_world,
        multiplayer_visibility: multiplayer,
        live_tick_interval_ms,
        mod_jars,
        platform_lib_dirs: libs_dirs,
        ..VanillaSessionConfig::default()
    };
    match VanillaSessionServer::start_with_config(session_config) {
        Ok(server) => {
            let server = Arc::new(server);
            let rcon_server = match rcon_config {
                Some(rcon_cfg) => match RconServer::start_attached_to_vanilla(
                    rcon_cfg.bind_addr,
                    rcon_cfg.password,
                    Arc::clone(&server),
                ) {
                    Ok(rcon) => Some(rcon),
                    Err(error) => {
                        eprintln!("mchyper-server rcon failed: {error}");
                        if let Ok(owned) = Arc::try_unwrap(server) {
                            owned.shutdown();
                        }
                        return ExitCode::FAILURE;
                    }
                },
                None => None,
            };
            let live_tick_suffix = live_tick_interval_ms
                .map(|ms| format!(" live_tick_ms={ms}"))
                .unwrap_or_default();
            let mod_be_suffix = if has_mod_jars {
                let stats = server.mod_be_stats();
                format!(
                    " mod_be_jars={} mod_be_classes={} mod_be_targets={}",
                    stats.loaded_jars, stats.loaded_classes, stats.discovered_tick_targets
                )
            } else {
                String::new()
            };
            println!(
                "mchyper-server listening on {} (pure Rust, zero JVM, vanilla 1.21.1) chunks={} save_world={save_world} multiplayer={multiplayer}{live_tick_suffix}{mod_be_suffix}",
                server.addr(),
                server.chunk_packets().len()
            );
            if let Some(ref rcon) = rcon_server {
                println!("rcon listening: {}", rcon.addr());
            }
            wait_for_max_ticks(max_ticks);
            if let Some(mut rcon) = rcon_server {
                rcon.stop();
            }
            if let Ok(owned) = Arc::try_unwrap(server) {
                owned.shutdown();
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("mchyper-server failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--doctor <pack-dir> [--map <map.jsonl>]`: read-only drop-in
/// readiness inspection of an existing server folder.
fn run_doctor(args: &[String]) -> ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut map_path: Option<PathBuf> = None;
    let mut index = 0usize;
    while index < args.len() {
        let flag = args[index].as_str();
        index += 1;
        match flag {
            "--doctor" => {}
            "--map" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {flag}"));
                };
                index += 1;
                map_path = Some(clean_cli_path(value));
            }
            value if !value.starts_with('-') => {
                if dir.is_some() {
                    return usage_error(&format!("unexpected argument: {value}"));
                }
                dir = Some(clean_cli_path(value));
            }
            _ => return usage_error(&format!("unknown flag: {flag}")),
        }
    }
    let Some(dir) = dir else {
        return usage_error("--doctor <pack-dir> is required");
    };
    match inspect_pack_dir(&dir, map_path.as_deref()) {
        Ok(report) => {
            println!("{}", format_dropin_report(&report));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("mchyper-server failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--auto-map <pack-dir> (--out <jsonl-path> | --cache-dir <dir>) [--max-jars <n>]`:
/// scans a modpack's `mods/*.jar` in parallel (zero JVM), classifies F1–F12
/// structural optimization patterns, and writes an external JSONL corpus or
/// fingerprinted disk cache (strictly refusing writes inside `pack-dir`).
fn run_auto_map(args: &[String]) -> ExitCode {
    let mut pack_dir: Option<PathBuf> = None;
    let mut out_jsonl: Option<PathBuf> = None;
    let mut cache_dir: Option<PathBuf> = None;
    let mut max_jars: usize = 0;
    let mut index = 0usize;
    while index < args.len() {
        let flag = args[index].as_str();
        index += 1;
        match flag {
            "--auto-map" => {}
            "--out" | "--cache-dir" | "--max-jars" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {flag}"));
                };
                index += 1;
                match flag {
                    "--out" => out_jsonl = Some(clean_cli_path(value)),
                    "--cache-dir" => cache_dir = Some(clean_cli_path(value)),
                    "--max-jars" => match value.parse::<usize>() {
                        Ok(parsed) => max_jars = parsed,
                        Err(error) => {
                            return usage_error(&format!("invalid --max-jars value: {error}"));
                        }
                    },
                    _ => return usage_error(&format!("unknown flag: {flag}")),
                }
            }
            value if !value.starts_with('-') => {
                if pack_dir.is_some() {
                    return usage_error(&format!("unexpected argument: {value}"));
                }
                pack_dir = Some(clean_cli_path(value));
            }
            _ => return usage_error(&format!("unknown flag: {flag}")),
        }
    }
    let Some(pack_dir) = pack_dir else {
        return usage_error("--auto-map <pack-dir> is required");
    };
    if out_jsonl.is_none() && cache_dir.is_none() {
        return usage_error("--out <jsonl-path> or --cache-dir <dir> is required");
    }

    if let Some(cache_dir) = cache_dir {
        if let Some(ref out_path) = out_jsonl
            && is_path_inside_lex_or_canon(out_path, &pack_dir)
        {
            eprintln!(
                "mchyper-server failed: refusing to write auto-map JSONL inside pack_dir: {}",
                out_path.display()
            );
            return ExitCode::from(2);
        }
        return match load_or_generate_pack_auto_map(&pack_dir, &cache_dir, max_jars, true) {
            Ok(cached) => {
                if let Some(ref out_path) = out_jsonl {
                    if let Some(parent) = out_path.parent()
                        && !parent.as_os_str().is_empty()
                        && let Err(error) = std::fs::create_dir_all(parent)
                    {
                        eprintln!(
                            "mchyper-server failed: cannot create {}: {error}",
                            parent.display()
                        );
                        return ExitCode::FAILURE;
                    }
                    if let Err(error) = std::fs::copy(&cached.jsonl_path, out_path) {
                        eprintln!(
                            "mchyper-server failed: cannot write {}: {error}",
                            out_path.display()
                        );
                        return ExitCode::FAILURE;
                    }
                }
                let (jars, methods, suppressed) = match &cached.summary {
                    Some(summary) => (
                        summary.jars_scanned.to_string(),
                        summary.methods_scanned.to_string(),
                        summary.classes_suppressed.to_string(),
                    ),
                    None => (
                        "cached".to_string(),
                        "cached".to_string(),
                        "cached".to_string(),
                    ),
                };
                println!(
                    "auto_map: pack={} jars={jars} methods={methods} rows={} suppressed={suppressed} families=12 cache_hit={} jsonl={} elapsed_ms={}",
                    pack_dir.display(),
                    cached.corpus.len(),
                    cached.cache_hit,
                    cached.jsonl_path.display(),
                    cached.elapsed_ms,
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("mchyper-server failed: {error}");
                if error.kind() == std::io::ErrorKind::InvalidInput {
                    ExitCode::from(2)
                } else {
                    ExitCode::FAILURE
                }
            }
        };
    }

    let out_path = out_jsonl.expect("checked above");
    let req = AutoMapRequest {
        pack_dir: pack_dir.clone(),
        out_jsonl: Some(out_path.clone()),
        max_jars,
        respect_trumps_suppressions: true,
    };
    match generate_pack_auto_map(&req) {
        Ok((_rows, summary)) => {
            println!(
                "auto_map: pack={} jars={} methods={} rows={} suppressed={} families=12 out={} elapsed_ms={}",
                pack_dir.display(),
                summary.jars_scanned,
                summary.methods_scanned,
                summary.rows_generated,
                summary.classes_suppressed,
                out_path.display(),
                summary.elapsed_ms,
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("mchyper-server failed: {error}");
            if error.kind() == std::io::ErrorKind::InvalidInput {
                ExitCode::from(2)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn is_path_inside_lex_or_canon(target: &Path, dir: &Path) -> bool {
    let abs = |p: &Path| -> PathBuf {
        let joined = if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir().map_or_else(|_| p.to_path_buf(), |cwd| cwd.join(p))
        };
        let mut norm = PathBuf::new();
        for comp in joined.components() {
            match comp {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    norm.pop();
                }
                other => norm.push(other),
            }
        }
        norm
    };
    let lex_target = abs(target);
    let lex_dir = abs(dir);
    if lex_target.starts_with(&lex_dir) {
        return true;
    }
    if let (Ok(ct), Ok(cd)) = (std::fs::canonicalize(target), std::fs::canonicalize(dir)) {
        return ct.starts_with(&cd);
    }
    false
}

fn route_vanilla_rcon_command(cmd: &str, server: &VanillaSessionServer) -> String {
    let token = cmd
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_ascii_lowercase();

    match token.as_str() {
        "tps" => {
            let snap = server.telemetry_snapshot(1);
            let live_ticks = server.live_ticks_executed();
            format!(
                "MC Hyper /tps: TPS={:.2} MSPT mean={:.2}ms p50={:.2}ms p95={:.2}ms max={:.2}ms | ticks={} live_ticks={}",
                snap.tps,
                snap.mean_mspt,
                snap.p50_mspt,
                snap.p95_mspt,
                snap.max_mspt,
                snap.window_ticks,
                live_ticks,
            )
        }
        "profiler" | "spark" => {
            let snap = server.telemetry_snapshot(3);
            let live_ticks = server.live_ticks_executed();
            let top_chunks = if snap.top_hotspots.is_empty() {
                "none".to_string()
            } else {
                snap.top_hotspots
                    .iter()
                    .map(|c| {
                        format!(
                            "({},{}) {}us (e={},be={})",
                            c.chunk.x, c.chunk.z, c.total_us, c.entity_count, c.block_entity_count
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            format!(
                "MC Hyper profiler: tps={:.2} p50={:.2}ms p95={:.2}ms subsystems(islands={}us mods={}us net={}us save={}us) top_chunks=[{}] ticks={} live_ticks={}",
                snap.tps,
                snap.p50_mspt,
                snap.p95_mspt,
                snap.subsystem_avg_us.world_islands_us,
                snap.subsystem_avg_us.native_mods_us,
                snap.subsystem_avg_us.network_us,
                snap.subsystem_avg_us.save_flush_us,
                top_chunks,
                snap.window_ticks,
                live_ticks,
            )
        }
        "mc-hyper" => "[MC Hyper] /mc-hyper: pure-Rust zero-JVM Minecraft 1.21.1".to_string(),
        "status" => {
            let snap = server.telemetry_snapshot(1);
            format!(
                "MC Hyper status: addr={} players={}/{} tps={:.2} ticks={} live_ticks={} block_changes={}",
                server.addr(),
                server.online_players(),
                server.config().max_players,
                snap.tps,
                snap.window_ticks,
                server.live_ticks_executed(),
                server.block_changes(),
            )
        }
        "players" | "list" => format!(
            "There are {} of a max of {} players online",
            server.online_players(),
            server.config().max_players,
        ),
        _ => format!("command received: {cmd}"),
    }
}

fn wait_for_max_ticks_with_rcon(
    max_ticks: Option<u64>,
    cmd_rx: &mpsc::Receiver<(String, mpsc::Sender<String>)>,
    server: &VanillaSessionServer,
) {
    let mut ticks: u64 = 0;
    let tick_period = Duration::from_millis(50);
    loop {
        let deadline = Instant::now() + tick_period;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match cmd_rx.recv_timeout(remaining) {
                Ok((cmd, reply_tx)) => {
                    let reply = route_vanilla_rcon_command(&cmd, server);
                    if reply_tx.send(reply).is_err() {
                        eprintln!("rcon client disconnected before reply delivery");
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        ticks += 1;
        if let Some(limit) = max_ticks
            && ticks >= limit
        {
            break;
        }
    }
}

fn finish_dropin_session(
    session: DropInVanillaSession,
    pack_dir: &Path,
    max_ticks: Option<u64>,
    live_tick_interval_ms: Option<u64>,
    rcon_config: Option<RconConfig>,
) -> ExitCode {
    println!("{}", format_dropin_report(session.report()));
    println!("{}", session.banner());
    if let Some(ms) = live_tick_interval_ms {
        println!("live_tick: interval_ms={ms}");
    }
    let _ = std::io::Write::flush(&mut std::io::stdout());
    if let Some(summary) = session.auto_map_summary() {
        let jsonl = session
            .auto_map_jsonl_path()
            .map_or_else(|| "none".to_string(), |p| p.display().to_string());
        println!(
            "auto_map: pack={} jars={} methods={} rows={} suppressed={} families=12 out={jsonl} elapsed_ms={}",
            pack_dir.display(),
            summary.jars_scanned,
            summary.methods_scanned,
            summary.rows_generated,
            summary.classes_suppressed,
            summary.elapsed_ms,
        );
    }
    if let Some(rcon_cfg) = rcon_config {
        let (cmd_tx, cmd_rx) = mpsc::channel::<(String, mpsc::Sender<String>)>();
        let shared_tx = Arc::new(Mutex::new(cmd_tx));
        let handler: Arc<dyn Fn(&str) -> String + Send + Sync> = Arc::new(move |cmd| {
            let (reply_tx, reply_rx) = mpsc::channel::<String>();
            let send_res = shared_tx
                .lock()
                .map_err(|_| ())
                .and_then(|guard| guard.send((cmd.to_string(), reply_tx)).map_err(|_| ()));
            if send_res.is_err() {
                return "server shutting down".to_string();
            }
            reply_rx
                .recv()
                .unwrap_or_else(|_| "server shutting down".to_string())
        });
        let mut rcon = match RconServer::start(rcon_cfg, handler) {
            Ok(rcon) => rcon,
            Err(error) => {
                eprintln!("mchyper-server rcon failed: {error}");
                session.shutdown();
                return ExitCode::FAILURE;
            }
        };
        println!("rcon listening: {}", rcon.addr());
        wait_for_max_ticks_with_rcon(max_ticks, &cmd_rx, session.server());
        drop(cmd_rx);
        rcon.stop();
    } else {
        wait_for_max_ticks(max_ticks);
    }
    session.shutdown();
    ExitCode::SUCCESS
}

/// `--serve --pack <pack-dir> --vanilla [--world <dir>] [--aot-limit <n>]`:
/// unified drop-in runtime — exact Vanilla 1.21.1 session inherited
/// from `server.properties`, coexistence banner at startup, real
/// mod jars compiled to native `.o` files in `.runs/aot-cache`
/// (external, up to `aot_limit` jars), an optional external
/// `--world` `.mca` directory streamed read-safely instead of the
/// pack's own level folder, and the pack folder never written.
#[allow(clippy::too_many_arguments)]
fn run_serve_pack_vanilla(
    pack_dir: &Path,
    bind_override: Option<&str>,
    max_ticks: Option<u64>,
    world_override: Option<&Path>,
    aot_limit: usize,
    sync_content: bool,
    save_world: bool,
    multiplayer: bool,
    rcon_config: Option<RconConfig>,
    mod_jars: Vec<PathBuf>,
    libs_dirs: Vec<PathBuf>,
) -> ExitCode {
    let options = DropInVanillaOptions {
        bind_override: bind_override.map(str::to_string),
        aot_cache_dir: None,
        world_override: world_override.map(PathBuf::from),
        aot_compile_limit: aot_limit,
        sync_content,
        save_world,
        mod_jars,
        platform_lib_dirs: libs_dirs,
    };
    let session_result = if multiplayer {
        start_dropin_vanilla_multiplayer(pack_dir, options)
    } else {
        start_dropin_vanilla_with_options(pack_dir, options)
    };
    match session_result {
        Ok(session) => finish_dropin_session(session, pack_dir, max_ticks, None, rcon_config),
        Err(error) => {
            eprintln!("mchyper-server failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `--serve --pack <pack-dir> [--bind <addr>] [--vanilla]`: live
/// drop-in server on an existing folder. Unlike plain `--serve`, pack
/// mode never saves the world back into the existing folder.
#[allow(clippy::too_many_arguments)]
fn run_serve_pack(
    pack_dir: &Path,
    bind_override: Option<&str>,
    vanilla: bool,
    max_ticks: Option<u64>,
    world_override: Option<&Path>,
    aot_limit: usize,
    aot_cache_dir: Option<&Path>,
    auto_map_limit: Option<usize>,
    live_tick_interval_ms: Option<u64>,
    sync_content: bool,
    save_world: bool,
    multiplayer: bool,
    rcon_config: Option<RconConfig>,
    mod_jars: Vec<PathBuf>,
    libs_dirs: Vec<PathBuf>,
) -> ExitCode {
    if aot_cache_dir.is_some()
        || auto_map_limit.is_some()
        || live_tick_interval_ms.is_some()
        || !mod_jars.is_empty()
    {
        let options = DropInOptions {
            bind_override: bind_override.map(str::to_string),
            aot_cache_dir: aot_cache_dir.map(PathBuf::from),
            world_override: world_override.map(PathBuf::from),
            aot_compile_limit: aot_limit,
            sync_content,
            save_world,
            multiplayer_visibility: multiplayer,
            auto_map_limit: auto_map_limit.unwrap_or(0),
            live_tick_interval_ms,
            mod_jars,
            platform_lib_dirs: libs_dirs.clone(),
        };
        return match start_dropin_with_options(pack_dir, options) {
            Ok(session) => finish_dropin_session(
                session,
                pack_dir,
                max_ticks,
                live_tick_interval_ms,
                rcon_config,
            ),
            Err(error) => {
                eprintln!("mchyper-server failed: {error}");
                ExitCode::FAILURE
            }
        };
    }
    // Unified drop-in vanilla runtime: exact VanillaSessionServer
    // configured from the pack's server.properties, coexistence
    // banner at startup, pack folder strictly read-only.
    if vanilla || multiplayer {
        return run_serve_pack_vanilla(
            pack_dir,
            bind_override,
            max_ticks,
            world_override,
            aot_limit,
            sync_content,
            save_world,
            multiplayer,
            rcon_config,
            mod_jars,
            libs_dirs,
        );
    }
    let options = DropInOptions {
        bind_override: bind_override.map(str::to_string),
        world_override: world_override.map(PathBuf::from),
        aot_compile_limit: aot_limit,
        sync_content,
        save_world,
        platform_lib_dirs: libs_dirs,
        ..DropInOptions::default()
    };
    match mchyper_server::pack_runner::start_if_modded_pack(pack_dir, options) {
        Ok(Some(session)) => {
            return finish_dropin_session(session, pack_dir, max_ticks, None, rcon_config);
        }
        Ok(None) => {}
        Err(error) => {
            eprintln!("mchyper-server failed: {error}");
            return ExitCode::FAILURE;
        }
    }
    if rcon_config.is_some() {
        return usage_error("--rcon-password requires --vanilla");
    }
    match start_dropin_server_with_world_override(pack_dir, bind_override, vanilla, world_override)
    {
        Ok((report, server)) => {
            println!("{}", format_dropin_report(&report));
            println!(
                "mchyper-server listening on {} (pure Rust, zero JVM, drop-in pack{mano})",
                server.addr(),
                mano = if vanilla { ", vanilla session" } else { "" },
            );
            wait_for_max_ticks(max_ticks);
            server.shutdown();
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("mchyper-server failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_trace(args: &[String]) -> ExitCode {
    let mut ticks: Option<u64> = None;
    let mut out: Option<PathBuf> = None;
    let mut world_dir: Option<PathBuf> = None;
    let mut index = 0usize;
    while index < args.len() {
        let flag = args[index].as_str();
        index += 1;
        match flag {
            "--trace-ticks" | "--trace-out" | "--world" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {flag}"));
                };
                index += 1;
                match flag {
                    "--trace-ticks" => match value.parse::<u64>() {
                        Ok(parsed) => ticks = Some(parsed),
                        Err(error) => {
                            return usage_error(&format!("invalid --trace-ticks value: {error}"));
                        }
                    },
                    "--trace-out" => out = Some(clean_cli_path(value)),
                    "--world" => world_dir = Some(clean_cli_path(value)),
                    _ => return usage_error(&format!("unknown flag: {flag}")),
                }
            }
            _ => return usage_error(&format!("unknown flag: {flag}")),
        }
    }
    let (Some(ticks), Some(out)) = (ticks, out) else {
        return usage_error("--trace-ticks <n> and --trace-out <path.json> are required");
    };
    let config = ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        world_dir,
        ..ServerConfig::default()
    };
    let server = match HyperServer::start(config) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("mchyper-server failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    let metrics = match server.step_ticks(ticks) {
        Ok(metrics) => metrics,
        Err(error) => {
            eprintln!("mchyper-server tick failed: {error}");
            server.shutdown();
            return ExitCode::FAILURE;
        }
    };
    let json = server.export_parity_trace_json();
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        eprintln!(
            "mchyper-server failed: cannot create {}: {error}",
            parent.display()
        );
        server.shutdown();
        return ExitCode::FAILURE;
    }
    if let Err(error) = std::fs::write(&out, &json) {
        eprintln!(
            "mchyper-server failed: cannot write {}: {error}",
            out.display()
        );
        server.shutdown();
        return ExitCode::FAILURE;
    }
    println!(
        "trace written: {} ticks={} p50_us={} p95_us={}",
        out.display(),
        metrics.ticks_run,
        metrics.p50_us,
        metrics.p95_us
    );
    server.shutdown();
    ExitCode::SUCCESS
}

fn run_bench_mod(args: &[String]) -> ExitCode {
    let mut file: Option<PathBuf> = None;
    let mut method = "walkVisited".to_string();
    let mut n: i32 = 3000;
    let mut index = 0usize;
    while index < args.len() {
        let flag = args[index].as_str();
        index += 1;
        match flag {
            "--bench-mod" | "--method" | "--n" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {flag}"));
                };
                index += 1;
                match flag {
                    "--bench-mod" => file = Some(PathBuf::from(value)),
                    "--method" => method.clone_from(value),
                    "--n" => match value.parse::<i32>() {
                        Ok(parsed) => n = parsed,
                        Err(error) => {
                            return usage_error(&format!("invalid --n value: {error}"));
                        }
                    },
                    _ => return usage_error(&format!("unknown flag: {flag}")),
                }
            }
            _ => return usage_error(&format!("unknown flag: {flag}")),
        }
    }
    let Some(file) = file else {
        return usage_error("--bench-mod <file.java> is required");
    };
    let java_src = match std::fs::read_to_string(&file) {
        Ok(src) => src,
        Err(error) => {
            eprintln!(
                "mchyper-server failed: cannot read {}: {error}",
                file.display()
            );
            return ExitCode::FAILURE;
        }
    };
    match ModRuntime::run_bench_unoptimized_vs_f1(&java_src, &method, n) {
        Ok(bench) => {
            println!(
                "bench-mod method={method} n={} result={} linear_result={} f1_result={} \
                 linear_us={} f1_us={} speedup_x={:.2} linear_bytes={} f1_bytes={} \
                 linear_contains_calls={} indexed_contains_calls={}",
                bench.n,
                bench.result,
                bench.linear_result,
                bench.f1_result,
                bench.linear_us,
                bench.f1_us,
                bench.speedup_x,
                bench.linear_bytes,
                bench.f1_bytes,
                bench.linear_contains_calls,
                bench.indexed_contains_calls,
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("mchyper-server bench-mod failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_generate_world(args: &[String]) -> ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut seed: u64 = 0x5EED_1211;
    let mut radius: i32 = 2;
    let mut index = 0usize;
    while index < args.len() {
        let flag = args[index].as_str();
        index += 1;
        match flag {
            "--seed" | "--radius" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {flag}"));
                };
                index += 1;
                if flag == "--seed" {
                    match value.parse::<u64>() {
                        Ok(parsed) => seed = parsed,
                        Err(error) => {
                            return usage_error(&format!("invalid --seed value: {error}"));
                        }
                    }
                } else {
                    match value.parse::<i32>() {
                        Ok(parsed) => radius = parsed,
                        Err(error) => {
                            return usage_error(&format!("invalid --radius value: {error}"));
                        }
                    }
                }
            }
            value if !value.starts_with('-') => {
                if dir.is_some() {
                    return usage_error(&format!("unexpected argument: {value}"));
                }
                dir = Some(PathBuf::from(value));
            }
            _ => return usage_error(&format!("unknown flag: {flag}")),
        }
    }
    let Some(dir) = dir else {
        return usage_error("--generate-world <dir> is required");
    };
    let started = std::time::Instant::now();
    match WorldStore::generate_and_save(&dir, seed, radius) {
        Ok(store) => {
            let stats = store.stats();
            println!(
                "generated world: dir={} seed={seed} regions={} chunks={} elapsed_ms={}",
                dir.display(),
                stats.regions,
                stats.chunks,
                started.elapsed().as_millis()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("mchyper-server failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_bench_4base(args: &[String]) -> ExitCode {
    let mut config = ChaosConfig::default();
    let mut index = 0usize;
    while index < args.len() {
        let flag = args[index].as_str();
        index += 1;
        match flag {
            "--bench-4base" => {}
            "--bases" | "--ticks" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {flag}"));
                };
                index += 1;
                match flag {
                    "--bases" => match value.parse::<usize>() {
                        Ok(parsed) => config.bases = parsed,
                        Err(error) => {
                            return usage_error(&format!("invalid --bases value: {error}"));
                        }
                    },
                    "--ticks" => match value.parse::<u64>() {
                        Ok(parsed) => config.ticks = parsed,
                        Err(error) => {
                            return usage_error(&format!("invalid --ticks value: {error}"));
                        }
                    },
                    _ => return usage_error(&format!("unknown flag: {flag}")),
                }
            }
            _ => return usage_error(&format!("unknown flag: {flag}")),
        }
    }
    let comparison = run_chaos_comparison(&config);
    println!("{}", format_showcase(&comparison));
    if comparison.parity_exact {
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "4-base chaos parity MISMATCH: initial={} unopt_final={} mchyper_final={}",
            comparison.initial_items, comparison.unopt_final_items, comparison.mchyper_final_items
        );
        ExitCode::FAILURE
    }
}

fn run_bench_scale(args: &[String]) -> ExitCode {
    let mut ticks: u64 = 100;
    let mut index = 0usize;
    while index < args.len() {
        let flag = args[index].as_str();
        index += 1;
        match flag {
            "--bench-scale" => {}
            "--ticks" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {flag}"));
                };
                index += 1;
                match value.parse::<u64>() {
                    Ok(parsed) => ticks = parsed,
                    Err(error) => {
                        return usage_error(&format!("invalid --ticks value: {error}"));
                    }
                }
            }
            _ => return usage_error(&format!("unknown flag: {flag}")),
        }
    }
    let sweep = run_scaling_sweep(&[1, 4, 8, 16], ticks);
    println!(
        "bases | pipes | slots | machines | entities | unopt_p50_us | mchyper_p50_us | speedup_x | parity"
    );
    let mut exact = true;
    for comparison in &sweep {
        exact &= comparison.parity_exact && comparison.dupes == 0 && comparison.losses == 0;
        println!(
            "{} | {} | {} | {} | {} | {} | {} | {:.2} | {}",
            comparison.bases,
            comparison.unopt.total_pipes,
            comparison.unopt.total_drawer_slots,
            comparison.unopt.total_machines,
            comparison.unopt.total_entities,
            comparison.unopt_p50_us,
            comparison.mchyper_p50_us,
            comparison.p50_speedup_x,
            if comparison.parity_exact {
                "EXACT"
            } else {
                "MISMATCH"
            }
        );
    }
    if exact {
        ExitCode::SUCCESS
    } else {
        eprintln!("bench-scale parity MISMATCH");
        ExitCode::FAILURE
    }
}

fn run_gap_census(args: &[String]) -> ExitCode {
    let mut target: Option<PathBuf> = None;
    let mut libs_dirs: Vec<PathBuf> = Vec::new();
    let mut json_out: Option<PathBuf> = None;
    let mut top_n: usize = 15;
    let mut index = 0usize;
    while index < args.len() {
        let arg = args[index].as_str();
        index += 1;
        match arg {
            "--libs" | "--json" | "--top" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {arg}"));
                };
                index += 1;
                match arg {
                    "--libs" => libs_dirs.push(clean_cli_path(value)),
                    "--json" => json_out = Some(clean_cli_path(value)),
                    "--top" => match value.parse::<usize>() {
                        Ok(n) if n > 0 => top_n = n,
                        _ => return usage_error(&format!("invalid --top value: {value}")),
                    },
                    _ => {}
                }
            }
            flag if flag.starts_with("--") => return usage_error(&format!("unknown flag: {flag}")),
            path => {
                if target.is_some() {
                    return usage_error(&format!("unexpected extra path: {path}"));
                }
                target = Some(clean_cli_path(path));
            }
        }
    }
    let Some(target) = target else {
        return usage_error("--gap-census requires <pack-or-mods-dir>");
    };
    let options = PackGapOptions { libs_dirs, top_n };
    match scan_pack_gaps(&target, &options) {
        Ok(census) => {
            if let Some(json_path) = json_out {
                if let Some(parent) = json_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(err) = std::fs::write(&json_path, format_gap_census_json(&census)) {
                    eprintln!("gap-census failed writing {}: {err}", json_path.display());
                    return ExitCode::FAILURE;
                }
            }
            print!("{}", format_gap_census_report(&census));
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("gap-census failed: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_runtime_inventory_cli(args: &[String]) -> ExitCode {
    let mut opts = RuntimeInventoryOptions {
        top_n: 15,
        ..RuntimeInventoryOptions::default()
    };
    let mut shim_links = None;
    let mut index = 0usize;
    while index < args.len() {
        let arg = args[index].as_str();
        index += 1;
        match arg {
            "--mc-jar" | "--libs" | "--jmods" | "--pack" | "--top" | "--shim-links" => {
                let Some(value) = args.get(index) else {
                    return usage_error(&format!("missing value for {arg}"));
                };
                index += 1;
                match arg {
                    "--mc-jar" => opts.mc_jars.push(clean_cli_path(value)),
                    "--libs" => opts.libs_dirs.push(clean_cli_path(value)),
                    "--jmods" => opts.jmod_dirs.push(clean_cli_path(value)),
                    "--pack" => opts.pack_dir = Some(clean_cli_path(value)),
                    "--shim-links" => shim_links = Some(clean_cli_path(value)),
                    "--top" => match value.parse::<usize>() {
                        Ok(n) if n > 0 => opts.top_n = n,
                        _ => return usage_error(&format!("invalid --top value: {value}")),
                    },
                    _ => {}
                }
            }
            flag => return usage_error(&format!("unknown --runtime-inventory flag: {flag}")),
        }
    }
    if opts.mc_jars.is_empty()
        && opts.libs_dirs.is_empty()
        && opts.jmod_dirs.is_empty()
        && opts.pack_dir.is_none()
    {
        return usage_error(
            "--runtime-inventory requires at least one --mc-jar, --libs, --jmods, or --pack",
        );
    }
    let report = run_runtime_inventory(&opts);
    print!("{}", format_runtime_inventory_report(&report));
    if let Some(path) = shim_links
        && let Err(err) = std::fs::write(&path, &report.shim_links_tsv)
    {
        eprintln!("runtime-inventory: cannot write {}: {err}", path.display());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    // Windows PE main threads default to a 1 MB stack, which deep lifted
    // mod `<clinit>` chains in debug builds can exhaust. Run on a 16 MB
    // stack matching Linux/JVM host conventions.
    match std::thread::Builder::new()
        .name("mchyper-main".to_owned())
        .stack_size(16 * 1024 * 1024)
        .spawn(run_main)
    {
        Ok(handle) => handle.join().unwrap_or(ExitCode::FAILURE),
        Err(_) => run_main(),
    }
}

fn run_main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    fleet_emit::emit(
        "cli.invoke",
        args.first().map(String::as_str).unwrap_or("self-check"),
    );
    if args.first().map(String::as_str) == Some("--serve") {
        fleet_emit::emit("server.start", "serve");
    }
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
            println!("{USAGE}\n{SERVE_USAGE}");
            ExitCode::SUCCESS
        }
        [first, ..] if first == "--doctor" => run_doctor(&args[1..]),
        [first, ..] if first == "--gap-census" => run_gap_census(&args[1..]),
        [first, ..] if first == "--runtime-inventory" => run_runtime_inventory_cli(&args[1..]),
        [first, ..] if first == "--auto-map" => run_auto_map(&args[1..]),
        [first, ..] if first == "--serve" => run_serve(&args[1..]),
        [first, ..] if first == "--trace-ticks" => run_trace(&args),
        [first, ..] if first == "--bench-mod" => run_bench_mod(&args),
        [first, ..] if first == "--generate-world" => run_generate_world(&args[1..]),
        [first, ..] if first == "--bench-4base" => run_bench_4base(&args),
        [first, ..] if first == "--bench-scale" => run_bench_scale(&args),
        _ => {
            eprintln!("Unknown arguments: {}\n{USAGE}", args.join(" "));
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_cli_path_trims_crlf_and_whitespace() {
        assert_eq!(
            clean_cli_path("  /tmp/my-pack\r\n "),
            PathBuf::from("/tmp/my-pack")
        );
        assert_eq!(
            clean_cli_path("C:\\packs\\atm10\r"),
            PathBuf::from("C:\\packs\\atm10")
        );
    }

    #[test]
    fn doctor_accepts_pack_and_map_paths_with_trailing_cr() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "mchyper-cli-trim-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(root.join("mods")).expect("create pack mods");
        let map_file = root.join("map.jsonl");
        std::fs::write(&map_file, "").expect("write empty map");

        let dirty_pack = format!("{}\r\n ", root.display());
        let dirty_map = format!(" {}\r", map_file.display());
        let code = run_doctor(&[dirty_pack, "--map".to_string(), dirty_map]);
        assert_eq!(code, ExitCode::SUCCESS);

        std::fs::remove_dir_all(&root).expect("remove temp doctor test dir");
    }
}
