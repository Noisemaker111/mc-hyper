//! Multi-era drop-in + coexistence proofs: a synthetic hybrid
//! server (Forge/NeoForge + Fabric mixin optimizer + legacy 1.12.2
//! coremod + Bukkit/Paper plugins + a source mod + a corrupt jar)
//! and the real ATM10 8.7 / RLCraft 2.9.3 packs when present.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mchyper_mmt::FixFamily;
use mchyper_mmt::coexist::{
    ALL_FAMILIES, CoexistenceAction, PrecedencePolicy, ReadinessVerdict, analyze_coexistence,
    analyze_coexistence_with_policy,
};
use mchyper_mmt::loader::{McVersion, ModLoader};
use mchyper_mmt::mixin::{InjectPoint, MixinConfig, MixinHook, MixinKind, MixinWeaver};
use mchyper_mmt::pack_import::{
    InstalledJarInfo, PluginKind, ServerPackProfile, inspect_existing_server,
};

// ------------------------------------------------------- stored-zip jars

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

fn crc32(data: &[u8]) -> u32 {
    let table = crc_table();
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn write_jar(path: &Path, entries: &[(&str, &[u8])]) {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let offset = out.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    fs::write(path, out).expect("write synthetic jar");
}

fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "mchyper-dropin-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

fn count_files(dir: &Path) -> usize {
    let mut n = 0;
    if let Ok(read) = fs::read_dir(dir) {
        for entry in read.flatten() {
            let p = entry.path();
            if p.is_dir() {
                n += count_files(&p);
            } else {
                n += 1;
            }
        }
    }
    n
}

// -------------------------------------------------------------- test 1

#[test]
fn synthetic_hybrid_server_with_perf_mixins_and_paper_plugins() {
    let root = unique_temp_dir("hybrid");
    let mods = root.join("mods");
    let plugins = root.join("plugins");
    fs::create_dir_all(mods.join("..")).ok();
    fs::create_dir_all(&mods).expect("mods dir");
    fs::create_dir_all(&plugins).expect("plugins dir");
    fs::create_dir_all(root.join("world/region")).expect("world dir");
    fs::create_dir_all(root.join("config")).expect("config dir");
    fs::create_dir_all(root.join("kubejs")).expect("kubejs dir");
    fs::create_dir_all(root.join("datapacks")).expect("datapacks dir");
    fs::write(root.join("world/level.dat"), b"not-a-real-level").expect("level.dat");

    fs::write(
        root.join("server.properties"),
        "server-port=25565\nlevel-name=world\nmotd=Synthetic Hybrid\nmax-players=20\nview-distance=10\nsimulation-distance=10\nnetwork-compression-threshold=256\nonline-mode=false\nlevel-seed=424242\ncustom-owner=dropin-proof\n",
    )
    .expect("server.properties");

    // NeoForge core mod owning recipe + entity-AI mixins.
    write_jar(
        &mods.join("synthetic-core-1.21.1.jar"),
        &[
            (
                "META-INF/neoforge.mods.toml",
                b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"synthetic-core\"\nversion=\"1.0.0\"\ndisplayName=\"Synthetic Core\"\n[[dependencies.synthetic-core]]\nmodId=\"minecraft\"\nversionRange=\"[1.21.1,)\"\n",
            ),
            (
                "synthetic.mixins.json",
                b"{\"package\":\"com.example.synthetic.mixin\",\"compatibilityLevel\":\"JAVA_21\",\"mixins\":[\"RecipeManagerMixin\",\"FancyHatMixin\"],\"server\":[\"EntityAiMixin\"]}",
            ),
        ],
    );
    // Fabric performance mod touching the SAME recipe mixin entry.
    write_jar(
        &mods.join("synthetic-optimizer-1.21.1.jar"),
        &[
            (
                "fabric.mod.json",
                b"{\"id\":\"synthetic-optimizer\",\"version\":\"2.0\",\"depends\":{\"minecraft\":\"1.21.1\"},\"mixins\":[\"opt.mixins.json\"]}",
            ),
            (
                "opt.mixins.json",
                b"{\"package\":\"com.example.synthetic.mixin\",\"mixins\":[\"RecipeManagerMixin\"]}",
            ),
        ],
    );
    // Legacy 1.12.2 coremod (mcmod.info + FMLCorePlugin manifest).
    write_jar(
        &mods.join("legacy-core-1.12.2.jar"),
        &[
            (
                "mcmod.info",
                b"[{\"modid\":\"legacy-core\",\"version\":\"2.0\",\"mcversion\":\"1.12.2\"}]",
            ),
            (
                "META-INF/MANIFEST.MF",
                b"Manifest-Version: 1.0\r\nFMLCorePlugin: com.example.LegacyCore\r\nTweakClass: org.spongepowered.asm.launch.MixinTweaker\r\n\r\n",
            ),
        ],
    );
    // Source-only mod + a corrupt jar that must never panic the scan.
    fs::write(
        mods.join("SourceMod.java"),
        "@Mod(modid = \"source-mod\", version = \"0.1\")\nclass SourceMod {}\n",
    )
    .expect("java source mod");
    fs::write(mods.join("broken-1.21.1.jar"), b"this is not a zip at all").expect("broken jar");

    // Bukkit + Paper plugin jars.
    write_jar(
        &plugins.join("synthetic-bukkit.jar"),
        &[(
            "plugin.yml",
            b"name: SyntheticBukkit\nversion: 1.2\nmain: com.example.BukkitMain\n",
        )],
    );
    write_jar(
        &plugins.join("synthetic-paper.jar"),
        &[(
            "paper-plugin.yml",
            b"name: SyntheticPaper\nversion: 3.0\nmain: com.example.PaperMain\n",
        )],
    );

    let before_count = count_files(&root);
    let core_before = fs::read(mods.join("synthetic-core-1.21.1.jar")).expect("read core jar");

    let profile = inspect_existing_server(&root).expect("hybrid server inspects cleanly");

    // Read-only proof: identical file count and byte-identical jar.
    assert_eq!(
        count_files(&root),
        before_count,
        "inspection must be read-only"
    );
    assert_eq!(
        fs::read(mods.join("synthetic-core-1.21.1.jar")).expect("re-read core jar"),
        core_before,
        "inspection must not mutate jars"
    );

    // server.properties: typed fields + custom key preserved.
    let props = profile.properties.as_ref().expect("properties parsed");
    assert_eq!(props.server_port, Some(25565));
    assert_eq!(props.level_name.as_deref(), Some("world"));
    assert_eq!(props.motd.as_deref(), Some("Synthetic Hybrid"));
    assert_eq!(props.max_players, Some(20));
    assert_eq!(props.view_distance, Some(10));
    assert_eq!(props.simulation_distance, Some(10));
    assert_eq!(props.network_compression_threshold, Some(256));
    assert_eq!(props.online_mode, Some(false));
    assert_eq!(props.level_seed.as_deref(), Some("424242"));
    assert_eq!(props.get("custom-owner"), Some("dropin-proof"));

    // Folders and detected identity.
    assert!(
        profile.world_dirs.iter().any(|w| w.ends_with("world")),
        "world detected"
    );
    assert!(profile.has_config && profile.has_kubejs && profile.has_datapacks);
    assert_eq!(profile.detected_loader, ModLoader::NeoForge);
    assert_eq!(profile.detected_mc_version, McVersion::V1_21_1);

    // All five mod artifacts (incl. source + corrupt) are reported.
    assert_eq!(profile.mods.len(), 5, "mods={:?}", profile.mods);
    let core = profile
        .mods
        .iter()
        .find(|m| m.mod_id == "synthetic-core")
        .expect("synthetic-core detected");
    assert_eq!(core.loader, ModLoader::NeoForge);
    assert_eq!(core.mixin_configs.len(), 1);
    assert_eq!(core.mixin_configs[0].entry_count(), 3);
    assert!(
        profile
            .mods
            .iter()
            .any(|m| m.mod_id == "synthetic-optimizer")
    );
    let legacy = profile
        .mods
        .iter()
        .find(|m| m.mod_id == "legacy-core")
        .expect("legacy coremod detected");
    assert!(
        legacy.is_coremod,
        "FMLCorePlugin manifest must mark a coremod"
    );
    assert_eq!(legacy.mc_version, McVersion::V1_12_2);
    assert!(profile.mods.iter().any(|m| m.mod_id == "source-mod"));
    assert!(
        profile
            .mods
            .iter()
            .any(|m| m.file_name == "broken-1.21.1.jar")
    );

    // Plugins: one classic Bukkit, one Paper, bridged cleanly.
    assert_eq!(profile.plugins.len(), 2, "plugins={:?}", profile.plugins);
    let bukkit = profile
        .plugins
        .iter()
        .find(|p| p.kind == PluginKind::BukkitSpigot)
        .expect("bukkit plugin");
    assert_eq!(bukkit.name, "SyntheticBukkit");
    assert_eq!(bukkit.main_class, "com.example.BukkitMain");
    let paper = profile
        .plugins
        .iter()
        .find(|p| p.kind == PluginKind::Paper)
        .expect("paper plugin");
    assert_eq!(paper.name, "SyntheticPaper");
    assert_eq!(paper.version, "3.0");

    // Coexistence under the locked default: MC Hyper trumps. All
    // 12/12 optimizers stay active, nothing yields, only the perf
    // Mixin entries are suppressed, identities+gameplay preserved.
    let plan = analyze_coexistence(&profile);
    assert_eq!(plan.policy, PrecedencePolicy::McHyperTrumps);
    assert_eq!(plan.coremod_count, 1);
    assert_eq!(plan.plugin_bridges_needed, 2);
    assert_eq!(plan.verdict, ReadinessVerdict::ReadyWithLegacyBridge);
    assert_eq!(plan.active_families, ALL_FAMILIES.to_vec());
    assert!(plan.yielded.is_empty(), "yielded={:?}", plan.yielded);
    assert_eq!(plan.preserved_mod_identities, profile.mods.len());

    let owners: Vec<&str> = plan
        .claims
        .iter()
        .filter(|c| c.subsystem.label() == "recipe-lookup")
        .map(|c| c.mod_id.as_str())
        .collect();
    assert!(
        owners.contains(&"synthetic-core") && owners.contains(&"synthetic-optimizer"),
        "claims={:?}",
        plan.claims
    );
    assert!(
        plan.claims
            .iter()
            .any(|c| c.subsystem.label() == "entity-ai")
    );

    // synthetic-core(recipe) + synthetic-core(entity-ai) + synthetic-optimizer(recipe).
    assert_eq!(plan.superseded.len(), 3, "superseded={:?}", plan.superseded);
    assert!(plan.superseded.iter().all(|s| s.kept_mod_identity));
    assert!(
        plan.suppressed_mixin_entries
            .contains("com.example.synthetic.mixin.RecipeManagerMixin")
    );
    assert!(
        plan.suppressed_mixin_entries
            .contains("com.example.synthetic.mixin.EntityAiMixin")
    );
    let core_sup = plan
        .superseded
        .iter()
        .find(|s| s.mod_id == "synthetic-core" && s.subsystem.label() == "entity-ai")
        .expect("synthetic-core entity-ai superseded");
    assert_eq!(
        core_sup.preserved_gameplay_mixins,
        ["com.example.synthetic.mixin.FancyHatMixin"]
    );
    assert!(
        !plan
            .suppressed_mixin_entries
            .contains("com.example.synthetic.mixin.FancyHatMixin")
    );

    // Exact mixin overlap: both mods touch the same recipe entry.
    assert_eq!(
        plan.mixin_target_overlaps.len(),
        1,
        "overlaps={:?}",
        plan.mixin_target_overlaps
    );
    assert_eq!(
        plan.mixin_target_overlaps[0].0,
        "com.example.synthetic.mixin.RecipeManagerMixin"
    );
    assert_eq!(
        plan.mixin_target_overlaps[0].1,
        ["synthetic-core", "synthetic-optimizer"]
    );

    fs::remove_dir_all(&root).expect("clean up synthetic server");
}

// -------------------------------------------------------------- test 2

#[test]
fn real_atm10_and_rlcraft_dropin_doctor() {
    let atm10 = Path::new(concat!(env!("HOME"), "/.mmt/packs/atm10-8.7/server"));
    let rlcraft = Path::new(concat!(env!("HOME"), "/.mmt/packs/rlcraft-2.9.3/server"));
    if !atm10.is_dir() {
        eprintln!("skipping ATM10 proof: {} absent", atm10.display());
    }
    if !rlcraft.is_dir() {
        eprintln!("skipping RLCraft proof: {} absent", rlcraft.display());
    }
    if !atm10.is_dir() && !rlcraft.is_dir() {
        return;
    }

    if atm10.is_dir() {
        let profile = inspect_existing_server(atm10).expect("ATM10 inspects cleanly");
        let plan = analyze_coexistence(&profile);
        eprintln!(
            "ATM10: loader={:?} mc={:?} mods={} plugins={} coremods={} claims={} active={} yielded={} verdict={:?}",
            profile.detected_loader,
            profile.detected_mc_version,
            profile.mods.len(),
            profile.plugins.len(),
            plan.coremod_count,
            plan.claims.len(),
            plan.active_families.len(),
            plan.yielded.len(),
            plan.verdict,
        );
        assert!(
            profile.mods.len() >= 400,
            "ATM10 mods={}",
            profile.mods.len()
        );
        assert_eq!(profile.detected_loader, ModLoader::NeoForge);
        assert_eq!(profile.detected_mc_version, McVersion::V1_21_1);
        assert_eq!(plan.policy, PrecedencePolicy::McHyperTrumps);
        assert_eq!(
            plan.active_families.len(),
            12,
            "MC Hyper trumps: never below 12/12"
        );
        assert!(plan.yielded.is_empty(), "yielded={:?}", plan.yielded);
        assert_eq!(plan.preserved_mod_identities, profile.mods.len());
        assert_eq!(plan.active_families.len() + plan.yielded.len(), 12);
        assert!(!profile.mods.is_empty());
    }

    if rlcraft.is_dir() {
        let profile = inspect_existing_server(rlcraft).expect("RLCraft inspects cleanly");
        let plan = analyze_coexistence(&profile);
        eprintln!(
            "RLCraft: loader={:?} mc={:?} mods={} plugins={} coremods={} claims={} active={} yielded={} verdict={:?}",
            profile.detected_loader,
            profile.detected_mc_version,
            profile.mods.len(),
            profile.plugins.len(),
            plan.coremod_count,
            plan.claims.len(),
            plan.active_families.len(),
            plan.yielded.len(),
            plan.verdict,
        );
        assert!(
            profile.mods.len() >= 150,
            "RLCraft mods={}",
            profile.mods.len()
        );
        assert_eq!(profile.detected_loader, ModLoader::Forge);
        assert_eq!(profile.detected_mc_version, McVersion::V1_12_2);
        assert!(
            plan.coremod_count > 0,
            "1.12.2 pack must expose legacy coremods"
        );
        assert_eq!(plan.verdict, ReadinessVerdict::ReadyWithLegacyBridge);
        assert_eq!(plan.policy, PrecedencePolicy::McHyperTrumps);
        assert_eq!(
            plan.active_families.len(),
            12,
            "MC Hyper trumps: never below 12/12"
        );
        assert!(plan.yielded.is_empty(), "yielded={:?}", plan.yielded);
        assert_eq!(plan.preserved_mod_identities, profile.mods.len());
        assert_eq!(plan.active_families.len() + plan.yielded.len(), 12);
    }
}

// -------------------------------------------------------------- test 3

fn synthetic_jar(mod_id: &str, entries: &[&str]) -> InstalledJarInfo {
    InstalledJarInfo {
        file_name: format!("{mod_id}.jar"),
        loader: ModLoader::Fabric,
        mod_id: mod_id.to_string(),
        version: "1.0".to_string(),
        mc_version: McVersion::V1_21_1,
        mixin_configs: vec![MixinConfig {
            package: "com.example.mixin".to_string(),
            compatibility_level: None,
            mixins: entries.iter().map(|e| e.to_string()).collect(),
            server: Vec::new(),
            client: Vec::new(),
        }],
        plugin: None,
        is_coremod: false,
    }
}

#[test]
fn trumps_suppresses_only_perf_mixins_across_five_subsystems_and_resolves_overwrite() {
    use std::collections::BTreeSet;

    // One synthetic perf mod per subsystem, each carrying exactly one
    // gameplay Mixin that must survive suppression untouched.
    let profile = ServerPackProfile {
        root: PathBuf::from("/nonexistent-test-root"),
        properties: None,
        detected_loader: ModLoader::Fabric,
        detected_mc_version: McVersion::V1_21_1,
        mods: vec![
            synthetic_jar("lighting-opt", &["LightingEngineMixin", "FancyHatMixin"]),
            synthetic_jar("chunk-opt", &["ChunkPaletteMixin", "CozyScarfMixin"]),
            synthetic_jar("ai-opt", &["EntityAiMixin", "DecorativePlantMixin"]),
            synthetic_jar("recipe-opt", &["RecipeManagerMixin", "GardenGnomeMixin"]),
            synthetic_jar("dedup-opt", &["StringInterningMixin", "TerracottaPotMixin"]),
        ],
        plugins: Vec::new(),
        world_dirs: Vec::new(),
        has_config: false,
        has_kubejs: false,
        has_datapacks: false,
    };

    // Default policy: MC Hyper trumps — 12/12 stay active even with
    // lighting + chunk + AI + recipe + dedup overlaps present.
    let plan = analyze_coexistence(&profile);
    assert_eq!(plan.policy, PrecedencePolicy::McHyperTrumps);
    assert_eq!(plan.active_families, ALL_FAMILIES.to_vec());
    assert_eq!(plan.active_families.len(), 12);
    assert!(plan.yielded.is_empty(), "yielded={:?}", plan.yielded);
    assert_eq!(plan.verdict, ReadinessVerdict::ReadyMcHyperTrumps);
    assert_eq!(plan.preserved_mod_identities, 5);
    assert_eq!(plan.superseded.len(), 5, "superseded={:?}", plan.superseded);
    assert_eq!(plan.suppressed_mixin_entries.len(), 5);

    let labels: BTreeSet<&str> = plan
        .superseded
        .iter()
        .map(|s| s.subsystem.label())
        .collect();
    assert_eq!(
        labels,
        [
            "chunk-storage".to_string(),
            "entity-ai".to_string(),
            "lighting".to_string(),
            "memory-dedup".to_string(),
            "recipe-lookup".to_string(),
        ]
        .iter()
        .map(|s| s.as_str())
        .collect()
    );
    let superseded_ids: BTreeSet<&str> =
        plan.superseded.iter().map(|s| s.mod_id.as_str()).collect();
    assert_eq!(
        superseded_ids,
        [
            "ai-opt",
            "chunk-opt",
            "dedup-opt",
            "lighting-opt",
            "recipe-opt"
        ]
        .into_iter()
        .collect()
    );
    for sup in &plan.superseded {
        assert!(sup.kept_mod_identity, "{sup:?}");
        assert_eq!(sup.suppressed_mixins.len(), 1, "{sup:?}");
        assert_eq!(sup.preserved_gameplay_mixins.len(), 1, "{sup:?}");
        assert!(
            plan.suppressed_mixin_entries
                .contains(&sup.suppressed_mixins[0])
        );
        assert!(
            !plan
                .suppressed_mixin_entries
                .contains(&sup.preserved_gameplay_mixins[0])
        );
    }

    // The suppressed set feeds the weaver directly: the lighting
    // perf @Overwrite conflicts with the native one until suppressed,
    // while the same mod's gameplay @Inject still weaves cleanly.
    let host = "com.example.world.Host";
    let hook =
        |mod_id: &str, mixin_class: &str, method: &str, kind: MixinKind, priority: i32| MixinHook {
            mod_id: mod_id.to_string(),
            mixin_class: mixin_class.to_string(),
            target_class: host.to_string(),
            target_method: method.to_string(),
            kind,
            priority,
            cancellable: false,
        };
    let mut weaver = MixinWeaver::new();
    weaver.register(hook(
        "lighting-opt",
        "LightingEngineMixin",
        "tick",
        MixinKind::Overwrite,
        500,
    ));
    weaver.register(hook(
        "mchyper-native",
        "NativeTickMixin",
        "tick",
        MixinKind::Overwrite,
        900,
    ));
    weaver.register(hook(
        "lighting-opt",
        "FancyHatMixin",
        "decorate",
        MixinKind::Inject(InjectPoint::Head),
        500,
    ));
    assert!(
        weaver.build_plan().is_err(),
        "perf overwrite must conflict unsuppressed"
    );
    let woven = weaver
        .weave_with_suppressions(&plan.suppressed_mixin_entries)
        .expect("suppression resolves the conflicting overwrite");
    assert_eq!(woven.suppressed_hooks, ["LightingEngineMixin"]);
    assert_eq!(woven.woven_hooks, 2);
    assert_eq!(woven.plan.len(), 2);
    assert_eq!(woven.plan.hooks_for(host, "tick").len(), 1);
    assert_eq!(
        woven.plan.hooks_for(host, "tick")[0].mod_id,
        "mchyper-native"
    );
    assert_eq!(woven.plan.hooks_for(host, "decorate").len(), 1);
    assert_eq!(
        woven.plan.hooks_for(host, "decorate")[0].mixin_class,
        "FancyHatMixin"
    );

    // Explicit opt-in restores legacy yielding on the same profile.
    let legacy = analyze_coexistence_with_policy(&profile, PrecedencePolicy::YieldToExternal);
    assert_eq!(legacy.policy, PrecedencePolicy::YieldToExternal);
    assert_eq!(legacy.verdict, ReadinessVerdict::ReadyWithYields);
    assert!(legacy.superseded.is_empty() && legacy.suppressed_mixin_entries.is_empty());
    let yielded_families: Vec<FixFamily> = legacy
        .yielded
        .iter()
        .filter_map(|a| match a {
            CoexistenceAction::YieldToExisting { family, .. } => Some(*family),
            CoexistenceAction::KeepActive(_) | CoexistenceAction::SupersedeExisting { .. } => None,
        })
        .collect();
    // F6 (lighting+chunk, once), F7 dedup, F10 AI, F11 recipe.
    assert_eq!(yielded_families.len(), 4, "yielded={:?}", legacy.yielded);
    assert_eq!(legacy.active_families.len(), 8);
    assert!(!legacy.active_families.contains(&FixFamily::F11RecipeIndex));
    assert!(!legacy.active_families.contains(&FixFamily::F10PathBackoff));
    assert!(
        !legacy
            .active_families
            .contains(&FixFamily::F6SectionBitmask)
    );
    assert!(!legacy.active_families.contains(&FixFamily::F7StorageDelta));
}
