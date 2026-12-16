//! Multi-era drop-in doctor: `pack_doctor <server-or-mods-dir>`
//! inspects an existing server/modpack folder read-only and prints
//! one compact readiness line (loader, MC version, counts, subsystem
//! claims, active/yielded fix families, verdict, elapsed time).

use std::path::PathBuf;
use std::time::Instant;

use mchyper_mmt::FixFamily;
use mchyper_mmt::access_widener::scan_pack_access_rules;
use mchyper_mmt::coexist::{ALL_FAMILIES, CoexistenceAction, analyze_coexistence};
use mchyper_mmt::loader::{McVersion, ModLoader};
use mchyper_mmt::pack_config::inspect_pack_configs;
use mchyper_mmt::pack_import::inspect_existing_server;

fn loader_name(loader: ModLoader) -> &'static str {
    match loader {
        ModLoader::Vanilla => "Vanilla",
        ModLoader::Forge => "Forge",
        ModLoader::NeoForge => "NeoForge",
        ModLoader::Fabric => "Fabric",
        ModLoader::Quilt => "Quilt",
        ModLoader::SourceOnly => "SourceOnly",
    }
}

fn mc_name(version: &McVersion) -> String {
    match version {
        McVersion::V1_7_10 => "1.7.10".to_string(),
        McVersion::V1_12_2 => "1.12.2".to_string(),
        McVersion::V1_16_5 => "1.16.5".to_string(),
        McVersion::V1_20_1 => "1.20.1".to_string(),
        McVersion::V1_21_1 => "1.21.1".to_string(),
        McVersion::V26_X => "26.x".to_string(),
        McVersion::Other(s) if s.is_empty() => "unknown".to_string(),
        McVersion::Other(s) => s.clone(),
    }
}

fn family_name(family: FixFamily) -> &'static str {
    match family {
        FixFamily::Unknown => "Unknown",
        FixFamily::Stock => "Stock",
        FixFamily::Vectorized => "Vectorized",
        FixFamily::BatchedJni => "BatchedJni",
        FixFamily::F1IndexedList => "F1",
        FixFamily::F2Worklist => "F2",
        FixFamily::F3NotifyCoalesce => "F3",
        FixFamily::F4SlotScan => "F4",
        FixFamily::F5SleepOnUnchanged => "F5",
        FixFamily::F6SectionBitmask => "F6",
        FixFamily::F7StorageDelta => "F7",
        FixFamily::F8SoaKinetic => "F8",
        FixFamily::F9SpatialGrid => "F9",
        FixFamily::F10PathBackoff => "F10",
        FixFamily::F11RecipeIndex => "F11",
        FixFamily::F12Scalarize => "F12",
    }
}

fn main() {
    let start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(dir) = args.iter().find(|a| !a.starts_with('-')).map(PathBuf::from) else {
        eprintln!("usage: pack_doctor <server-or-mods-dir>");
        std::process::exit(2);
    };

    let (profile_res, access_res, config_res) = std::thread::scope(|scope| {
        let dir_ref = &dir;
        let server_task = scope.spawn(move || inspect_existing_server(dir_ref));
        let access_task = scope.spawn(move || scan_pack_access_rules(dir_ref));
        let config_task = scope.spawn(move || inspect_pack_configs(dir_ref));
        (
            server_task.join().unwrap_or_else(|_| {
                Err(mchyper_mmt::pack_import::ImportError::Io(
                    "pack inspection worker panicked".to_string(),
                ))
            }),
            access_task.join().unwrap_or_else(|_| {
                Err(std::io::Error::other("access widener worker panicked"))
            }),
            config_task.join().unwrap_or_else(|_| {
                Err(std::io::Error::other("pack config worker panicked"))
            }),
        )
    });

    match profile_res {
        Ok(profile) => {
            let plan = analyze_coexistence(&profile);
            let mixin_configs: usize = profile.mods.iter().map(|m| m.mixin_configs.len()).sum();
            let mixin_entries: usize = profile
                .mods
                .iter()
                .flat_map(|m| &m.mixin_configs)
                .map(|c| c.entry_count())
                .sum();
            let coremods = profile.mods.iter().filter(|m| m.is_coremod).count();
            let active = plan
                .active_families
                .iter()
                .map(|f| family_name(*f))
                .collect::<Vec<_>>()
                .join(",");
            let yielded = plan
                .yielded
                .iter()
                .filter_map(|a| match a {
                    CoexistenceAction::YieldToExisting { family, .. } => Some(family_name(*family)),
                    CoexistenceAction::KeepActive(_)
                    | CoexistenceAction::SupersedeExisting { .. } => None,
                })
                .collect::<Vec<_>>()
                .join(",");
            println!(
                "pack_doctor loader={} mc={} mods={} plugins={} coremods={} mixin_configs={} mixin_entries={} claims={} policy={} active_families={}/{} superseded={} suppressed_mixins={} yielded={} mod_identities_preserved={} active_family_list={} yielded_family_list={} verdict={} worlds={} config={} kubejs={} datapacks={} elapsed_ms={}",
                loader_name(profile.detected_loader),
                mc_name(&profile.detected_mc_version),
                profile.mods.len(),
                profile.plugins.len(),
                coremods,
                mixin_configs,
                mixin_entries,
                plan.claims.len(),
                plan.policy.label(),
                plan.active_families.len(),
                ALL_FAMILIES.len(),
                plan.superseded.len(),
                plan.suppressed_mixin_entries.len(),
                plan.yielded.len(),
                plan.preserved_mod_identities,
                if active.is_empty() { "-" } else { &active },
                if yielded.is_empty() { "-" } else { &yielded },
                plan.verdict.label(),
                profile.world_dirs.len(),
                profile.has_config,
                profile.has_kubejs,
                profile.has_datapacks,
                start.elapsed().as_millis()
            );
            let (at_rules, aw_files) = match &access_res {
                Ok(access_plan) => (access_plan.merged_rules.len(), access_plan.aw_files_found),
                Err(_) => (0, 0),
            };
            let (config_files, kubejs_scripts, kubejs_recipe_hooks, datapacks) = match &config_res {
                Ok(inv) => (
                    inv.config_files,
                    inv.total_kubejs_scripts(),
                    inv.kubejs_recipe_hooks,
                    inv.datapacks,
                ),
                Err(_) => (0, 0, 0, 0),
            };
            println!(
                "pack_details: at_rules={} aw_files={} config_files={} kubejs_scripts={} kubejs_recipe_hooks={} datapacks={}",
                at_rules, aw_files, config_files, kubejs_scripts, kubejs_recipe_hooks, datapacks
            );
        }
        Err(e) => {
            eprintln!("pack_doctor: {e}");
            std::process::exit(1);
        }
    }
}
