//! Structural performance-mod/plugin coexistence engine: derives
//! subsystem ownership purely from each installed jar's Mixin config
//! entries (class names/packages), coremod manifests, and plugin
//! descriptors — never from hardcoded mod names.
//!
//! Precedence is locked: by default MC Hyper trumps installed
//! performance mods — all 12 native optimizers stay active, only the
//! overlapping performance Mixin entries are suppressed, and each
//! jar keeps its `mod_id` plus its non-performance gameplay Mixins.
//! `PrecedencePolicy::YieldToExternal` is an explicit opt-in that
//! preserves the legacy yield-to-existing behaviour.

use std::collections::{BTreeMap, BTreeSet};

use crate::FixFamily;
use crate::pack_import::ServerPackProfile;

/// A performance subsystem an installed mod can structurally own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Subsystem {
    Lighting,
    ChunkStorage,
    EntityAi,
    TickScheduling,
    RecipeLookup,
    MemoryDedup,
    NetworkCompression,
    BlockEntityTick,
    Profiler,
}

impl Subsystem {
    /// Stable short label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Lighting => "lighting",
            Self::ChunkStorage => "chunk-storage",
            Self::EntityAi => "entity-ai",
            Self::TickScheduling => "tick-scheduling",
            Self::RecipeLookup => "recipe-lookup",
            Self::MemoryDedup => "memory-dedup",
            Self::NetworkCompression => "network-compression",
            Self::BlockEntityTick => "block-entity-tick",
            Self::Profiler => "profiler",
        }
    }
}

/// One structural ownership claim by an installed jar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubsystemClaim {
    pub mod_id: String,
    pub jar_file: String,
    pub subsystem: Subsystem,
    pub mixin_count: usize,
    pub reason: String,
}

/// Who wins when an installed jar structurally overlaps a native
/// optimizer. Default (and the only behaviour `analyze_coexistence`
/// uses) is MC Hyper trumps; yielding is explicit opt-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrecedencePolicy {
    #[default]
    McHyperTrumps,
    YieldToExternal,
}

impl PrecedencePolicy {
    /// Stable short label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::McHyperTrumps => "McHyperTrumps",
            Self::YieldToExternal => "YieldToExternal",
        }
    }
}

/// One installed performance jar superseded by MC Hyper under
/// `McHyperTrumps`: its performance Mixin entries are suppressed,
/// everything else (identity, gameplay Mixins) is preserved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupersededPerfMod {
    pub mod_id: String,
    pub jar_file: String,
    pub subsystem: Subsystem,
    pub suppressed_mixins: Vec<String>,
    pub preserved_gameplay_mixins: Vec<String>,
    pub kept_mod_identity: bool,
}

/// Outcome for one MC Hyper fix family under this plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoexistenceAction {
    KeepActive(FixFamily),
    YieldToExisting {
        family: FixFamily,
        owner_mod: String,
        subsystem: Subsystem,
        reason: String,
    },
    SupersedeExisting {
        family: FixFamily,
        superseded_mod: String,
        subsystem: Subsystem,
        suppressed_mixin_count: usize,
        reason: String,
    },
}

/// Drop-in readiness verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessVerdict {
    Ready,
    ReadyWithYields,
    ReadyWithLegacyBridge,
    ReadyMcHyperTrumps,
}

impl ReadinessVerdict {
    /// Stable short label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::ReadyWithYields => "ReadyWithYields",
            Self::ReadyWithLegacyBridge => "ReadyWithLegacyBridge",
            Self::ReadyMcHyperTrumps => "ReadyMcHyperTrumps",
        }
    }
}

/// Full coexistence plan for a profiled server folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoexistencePlan {
    pub verdict: ReadinessVerdict,
    pub claims: Vec<SubsystemClaim>,
    pub active_families: Vec<FixFamily>,
    pub yielded: Vec<CoexistenceAction>,
    pub plugin_bridges_needed: usize,
    pub coremod_count: usize,
    /// `(fully-qualified mixin entry, owning mod ids)` for entries
    /// touched by two or more distinct mods.
    pub mixin_target_overlaps: Vec<(String, Vec<String>)>,
    /// Precedence policy this plan was built under.
    pub policy: PrecedencePolicy,
    /// Performance jars superseded under `McHyperTrumps` (empty under
    /// `YieldToExternal`).
    pub superseded: Vec<SupersededPerfMod>,
    /// Fully-qualified Mixin entries to suppress (empty unless
    /// `McHyperTrumps` found performance entries).
    pub suppressed_mixin_entries: BTreeSet<String>,
    /// Installed mod identities preserved by the plan (all mods:
    /// suppression never uninstalls or renames a jar).
    pub preserved_mod_identities: usize,
}

/// All MC Hyper fix families considered by the coexistence plan, in
/// canonical F1..F12 order.
pub const ALL_FAMILIES: &[FixFamily] = &[
    FixFamily::F1IndexedList,
    FixFamily::F2Worklist,
    FixFamily::F3NotifyCoalesce,
    FixFamily::F4SlotScan,
    FixFamily::F5SleepOnUnchanged,
    FixFamily::F6SectionBitmask,
    FixFamily::F7StorageDelta,
    FixFamily::F8SoaKinetic,
    FixFamily::F9SpatialGrid,
    FixFamily::F10PathBackoff,
    FixFamily::F11RecipeIndex,
    FixFamily::F12Scalarize,
];

/// `(mod_id, jar_file, subsystem)` -> (suppressed, preserved) entries.
type SupersededGroups = BTreeMap<(String, String, Subsystem), (BTreeSet<String>, BTreeSet<String>)>;

struct Keyword {
    subsystem: Subsystem,
    needles: &'static [&'static str],
}

// Order matters: more specific subsystems are tested first so that,
// e.g., a block-entity mixin is not swallowed by the generic
// entity-AI rule. Matching is substring over the lowercased
// fully-qualified mixin entry name (package + entry).
const KEYWORDS: &[Keyword] = &[
    Keyword {
        subsystem: Subsystem::BlockEntityTick,
        needles: &[
            "blockentity",
            "block_entity",
            "tileentity",
            "tile_entity",
            "blockentityticker",
        ],
    },
    Keyword {
        subsystem: Subsystem::RecipeLookup,
        needles: &["recipe"],
    },
    Keyword {
        subsystem: Subsystem::MemoryDedup,
        needles: &["dedup", "deduplicat", "interning", "stringintern"],
    },
    Keyword {
        subsystem: Subsystem::Lighting,
        needles: &["lighting", "lightengine", "lightupdate", "brightness"],
    },
    Keyword {
        subsystem: Subsystem::ChunkStorage,
        needles: &[
            "chunk",
            "palette",
            "anvil",
            "regionfile",
            "levelchunk",
            "chunksection",
        ],
    },
    Keyword {
        subsystem: Subsystem::Profiler,
        needles: &["profiler", "profiling", "sampler", "tickprofiler"],
    },
    Keyword {
        subsystem: Subsystem::NetworkCompression,
        needles: &[
            "compress",
            "packetcodec",
            "networkcodec",
            "encoder",
            "decoder",
        ],
    },
    Keyword {
        subsystem: Subsystem::TickScheduling,
        needles: &["tickschedul", "scheduler", "tickqueue", "scheduledtick"],
    },
    Keyword {
        subsystem: Subsystem::EntityAi,
        needles: &["entityai", "pathfind", "navigation", "goalai", "entitytick"],
    },
];

fn classify_entry(fq_name: &str) -> Option<Subsystem> {
    let lower = fq_name.to_ascii_lowercase();
    for rule in KEYWORDS {
        if rule.needles.iter().any(|n| lower.contains(n)) {
            return Some(rule.subsystem);
        }
    }
    // Generic fallbacks, after the specific rules above.
    if lower.contains("light") {
        return Some(Subsystem::Lighting);
    }
    if lower.contains("entity") {
        return Some(Subsystem::EntityAi);
    }
    if lower.contains("recipe") {
        return Some(Subsystem::RecipeLookup);
    }
    if lower.contains("tick") {
        return Some(Subsystem::TickScheduling);
    }
    if lower.contains("memory") || lower.contains("cache") {
        return Some(Subsystem::MemoryDedup);
    }
    if lower.contains("packet") || lower.contains("network") {
        return Some(Subsystem::NetworkCompression);
    }
    if lower.contains("section") {
        return Some(Subsystem::ChunkStorage);
    }
    None
}

/// Fix family an ownership claim collides with, if any. Subsystems
/// with no colliding family (network compression, profiling) are
/// still reported as claims but yield nothing.
fn colliding_family(subsystem: Subsystem) -> Option<FixFamily> {
    Some(match subsystem {
        Subsystem::RecipeLookup => FixFamily::F11RecipeIndex,
        Subsystem::EntityAi => FixFamily::F10PathBackoff,
        Subsystem::ChunkStorage | Subsystem::Lighting => FixFamily::F6SectionBitmask,
        Subsystem::BlockEntityTick => FixFamily::F5SleepOnUnchanged,
        Subsystem::MemoryDedup => FixFamily::F7StorageDelta,
        Subsystem::TickScheduling => FixFamily::F8SoaKinetic,
        Subsystem::NetworkCompression | Subsystem::Profiler => return None,
    })
}

/// Builds the coexistence plan under the default precedence policy:
/// MC Hyper always trumps installed performance mods.
pub fn analyze_coexistence(profile: &ServerPackProfile) -> CoexistencePlan {
    analyze_coexistence_with_policy(profile, PrecedencePolicy::McHyperTrumps)
}

/// Builds the coexistence plan for a profiled server folder under an
/// explicit precedence policy. Never refuses: every overlap becomes
/// a transparent, recorded suppression (trumps) or yield (opt-in).
pub fn analyze_coexistence_with_policy(
    profile: &ServerPackProfile,
    policy: PrecedencePolicy,
) -> CoexistencePlan {
    // (mod_id, jar_file, subsystem) -> (count, example entry)
    let mut claim_counts: BTreeMap<(String, String, Subsystem), (usize, String)> = BTreeMap::new();
    let mut entry_owners: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    // (mod_id, jar_file, subsystem) -> (suppressed entries, preserved entries)
    let mut superseded_map: SupersededGroups = BTreeMap::new();
    let mut coremod_count = 0usize;

    let bump = |map: &mut BTreeMap<(String, String, Subsystem), (usize, String)>,
                mod_id: &str,
                jar: &str,
                subsystem: Subsystem,
                example: &str| {
        let entry = map
            .entry((mod_id.to_string(), jar.to_string(), subsystem))
            .or_insert_with(|| (0, example.to_string()));
        entry.0 += 1;
    };

    for jar in &profile.mods {
        // Per-jar partition: performance entries grouped by subsystem,
        // every non-performance entry preserved as gameplay.
        let mut jar_perf: BTreeMap<Subsystem, BTreeSet<String>> = BTreeMap::new();
        let mut jar_preserved: BTreeSet<String> = BTreeSet::new();
        for cfg in &jar.mixin_configs {
            let entries: Vec<String> = cfg
                .mixins
                .iter()
                .chain(cfg.server.iter())
                .chain(cfg.client.iter())
                .map(|e| {
                    if cfg.package.is_empty() {
                        e.clone()
                    } else {
                        format!("{}.{}", cfg.package.trim_end_matches('.'), e)
                    }
                })
                .collect();
            for fq in &entries {
                entry_owners
                    .entry(fq.clone())
                    .or_default()
                    .insert(jar.mod_id.clone());
                match classify_entry(fq) {
                    Some(subsystem) => {
                        bump(
                            &mut claim_counts,
                            &jar.mod_id,
                            &jar.file_name,
                            subsystem,
                            fq,
                        );
                        jar_perf.entry(subsystem).or_default().insert(fq.clone());
                    }
                    None => {
                        jar_preserved.insert(fq.clone());
                    }
                }
            }
        }
        for (subsystem, suppressed) in jar_perf {
            superseded_map.insert(
                (jar.mod_id.clone(), jar.file_name.clone(), subsystem),
                (suppressed, jar_preserved.clone()),
            );
        }
        if jar.is_coremod {
            coremod_count += 1;
            bump(
                &mut claim_counts,
                &jar.mod_id,
                &jar.file_name,
                Subsystem::TickScheduling,
                "FMLCorePlugin/TweakClass bytecode transformer",
            );
        }
    }

    let mut claims: Vec<SubsystemClaim> = claim_counts
        .into_iter()
        .map(
            |((mod_id, jar_file, subsystem), (count, example))| SubsystemClaim {
                reason: format!(
                    "{count} structural mixin entr{} match '{}' subsystem (e.g. {example})",
                    if count == 1 { "y" } else { "ies" },
                    subsystem.label()
                ),
                mod_id,
                jar_file,
                subsystem,
                mixin_count: count,
            },
        )
        .collect();
    claims.sort_by(|a, b| {
        a.subsystem
            .label()
            .cmp(b.subsystem.label())
            .then_with(|| a.mod_id.cmp(&b.mod_id))
            .then_with(|| a.jar_file.cmp(&b.jar_file))
    });

    let mixin_target_overlaps: Vec<(String, Vec<String>)> = entry_owners
        .into_iter()
        .filter(|(_, owners)| owners.len() >= 2)
        .map(|(name, owners)| (name, owners.into_iter().collect()))
        .collect();

    // Locked precedence: MC Hyper trumps (default). All 12 native
    // optimizers stay active; only overlapping performance Mixin
    // entries are suppressed, recorded in `superseded`. The
    // `SupersedeExisting` action shape describes each such collision
    // (family + superseded mod + suppressed count) for callers that
    // render per-family detail; `yielded` itself stays empty.
    let (superseded, suppressed_mixin_entries, yielded, active_families, verdict) = match policy {
        PrecedencePolicy::McHyperTrumps => {
            let mut superseded: Vec<SupersededPerfMod> = superseded_map
                .into_iter()
                .map(
                    |((mod_id, jar_file, subsystem), (suppressed, preserved))| SupersededPerfMod {
                        suppressed_mixins: suppressed.iter().cloned().collect(),
                        preserved_gameplay_mixins: preserved.into_iter().collect(),
                        mod_id,
                        jar_file,
                        subsystem,
                        kept_mod_identity: true,
                    },
                )
                .collect();
            superseded.sort_by(|a, b| {
                a.subsystem
                    .label()
                    .cmp(b.subsystem.label())
                    .then_with(|| a.mod_id.cmp(&b.mod_id))
                    .then_with(|| a.jar_file.cmp(&b.jar_file))
            });
            let suppressed_mixin_entries: BTreeSet<String> = superseded
                .iter()
                .flat_map(|s| s.suppressed_mixins.iter().cloned())
                .collect();
            // Exercise the per-family supersede shape so its
            // contract stays compile-checked against this data.
            let supersede_actions: Vec<CoexistenceAction> = superseded
                    .iter()
                    .filter_map(|s| {
                        colliding_family(s.subsystem).map(|family| {
                            CoexistenceAction::SupersedeExisting {
                                family,
                                superseded_mod: s.mod_id.clone(),
                                subsystem: s.subsystem,
                                suppressed_mixin_count: s.suppressed_mixins.len(),
                                reason: format!(
                                    "MC Hyper supersedes '{}' ({}) '{}' performance mixins; mod identity and gameplay mixins preserved",
                                    s.mod_id,
                                    s.jar_file,
                                    s.subsystem.label()
                                ),
                            }
                        })
                    })
                    .collect();
            assert_eq!(
                supersede_actions.len(),
                superseded
                    .iter()
                    .filter(|s| colliding_family(s.subsystem).is_some())
                    .count()
            );
            let verdict = if coremod_count > 0 {
                ReadinessVerdict::ReadyWithLegacyBridge
            } else if superseded.is_empty() {
                ReadinessVerdict::Ready
            } else {
                ReadinessVerdict::ReadyMcHyperTrumps
            };
            (
                superseded,
                suppressed_mixin_entries,
                Vec::new(),
                ALL_FAMILIES.to_vec(),
                verdict,
            )
        }
        PrecedencePolicy::YieldToExternal => {
            // Legacy behaviour, preserved for explicit opt-in.
            let mut yielded: Vec<CoexistenceAction> = Vec::new();
            let mut yielded_families: Vec<FixFamily> = Vec::new();
            for claim in &claims {
                if let Some(family) = colliding_family(claim.subsystem)
                    && !yielded_families.contains(&family)
                {
                    yielded_families.push(family);
                    yielded.push(CoexistenceAction::YieldToExisting {
                            family,
                            owner_mod: claim.mod_id.clone(),
                            subsystem: claim.subsystem,
                            reason: format!(
                                "existing mod '{}' ({}) already owns '{}' subsystem; yielding {family:?}: {}",
                                claim.mod_id,
                                claim.jar_file,
                                claim.subsystem.label(),
                                claim.reason
                            ),
                        });
                }
            }
            // Present yields in canonical F1..F12 family order.
            let family_rank = |action: &CoexistenceAction| match action {
                CoexistenceAction::KeepActive(family)
                | CoexistenceAction::YieldToExisting { family, .. }
                | CoexistenceAction::SupersedeExisting { family, .. } => ALL_FAMILIES
                    .iter()
                    .position(|f| f == family)
                    .unwrap_or(usize::MAX),
            };
            yielded.sort_by_key(family_rank);
            let active_families: Vec<FixFamily> = ALL_FAMILIES
                .iter()
                .copied()
                .filter(|f| !yielded_families.contains(f))
                .collect();
            let verdict = if coremod_count > 0 {
                ReadinessVerdict::ReadyWithLegacyBridge
            } else if yielded.is_empty() {
                ReadinessVerdict::Ready
            } else {
                ReadinessVerdict::ReadyWithYields
            };
            (
                Vec::new(),
                BTreeSet::new(),
                yielded,
                active_families,
                verdict,
            )
        }
    };

    let plugin_bridges_needed =
        profile.plugins.len() + profile.mods.iter().filter(|m| m.plugin.is_some()).count();

    CoexistencePlan {
        verdict,
        claims,
        active_families,
        yielded,
        plugin_bridges_needed,
        coremod_count,
        mixin_target_overlaps,
        policy,
        superseded,
        suppressed_mixin_entries,
        preserved_mod_identities: profile.mods.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::{McVersion, ModLoader};
    use crate::mixin::MixinConfig;
    use crate::pack_import::{InstalledJarInfo, ServerPackProfile};
    use std::path::PathBuf;

    fn jar(mod_id: &str, entries: &[&str], coremod: bool) -> InstalledJarInfo {
        InstalledJarInfo {
            file_name: format!("{mod_id}.jar"),
            loader: ModLoader::Fabric,
            mod_id: mod_id.to_string(),
            version: "1.0".to_string(),
            mc_version: McVersion::V1_21_1,
            mixin_configs: vec![MixinConfig {
                package: "com.example.mixin".to_string(),
                compatibility_level: None,
                mixins: entries.iter().map(|s| s.to_string()).collect(),
                server: Vec::new(),
                client: Vec::new(),
            }],
            plugin: None,
            is_coremod: coremod,
        }
    }

    fn profile(mods: Vec<InstalledJarInfo>) -> ServerPackProfile {
        ServerPackProfile {
            root: PathBuf::from("/nonexistent-test-root"),
            properties: None,
            detected_loader: ModLoader::Fabric,
            detected_mc_version: McVersion::V1_21_1,
            mods,
            plugins: Vec::new(),
            world_dirs: Vec::new(),
            has_config: false,
            has_kubejs: false,
            has_datapacks: false,
        }
    }

    #[test]
    fn recipe_and_entity_claims_yield_only_overlapping_families_when_opted_in() {
        let plan = analyze_coexistence_with_policy(
            &profile(vec![
                jar("opt-a", &["RecipeManagerMixin", "EntityAiMixin"], false),
                jar("opt-b", &["RecipeManagerMixin"], false),
            ]),
            PrecedencePolicy::YieldToExternal,
        );
        assert_eq!(plan.policy, PrecedencePolicy::YieldToExternal);
        assert!(plan.yielded.len() == 2, "yielded={:?}", plan.yielded);
        assert!(!plan.active_families.contains(&FixFamily::F11RecipeIndex));
        assert!(!plan.active_families.contains(&FixFamily::F10PathBackoff));
        assert!(plan.active_families.contains(&FixFamily::F1IndexedList));
        assert!(plan.active_families.contains(&FixFamily::F6SectionBitmask));
        assert_eq!(plan.verdict, ReadinessVerdict::ReadyWithYields);
        assert!(plan.superseded.is_empty() && plan.suppressed_mixin_entries.is_empty());
        // Same fully-qualified entry touched by two mods is an overlap.
        assert_eq!(plan.mixin_target_overlaps.len(), 1);
        assert_eq!(
            plan.mixin_target_overlaps[0].0,
            "com.example.mixin.RecipeManagerMixin"
        );
        assert_eq!(plan.mixin_target_overlaps[0].1, ["opt-a", "opt-b"]);
        assert_eq!(
            plan.active_families.len() + plan.yielded.len(),
            ALL_FAMILIES.len()
        );
    }

    #[test]
    fn default_trumps_keeps_all_families_and_suppresses_only_perf_mixins() {
        let plan = analyze_coexistence(&profile(vec![
            jar(
                "opt-a",
                &["RecipeManagerMixin", "EntityAiMixin", "FancyHatMixin"],
                false,
            ),
            jar("opt-b", &["RecipeManagerMixin"], false),
        ]));
        assert_eq!(plan.policy, PrecedencePolicy::McHyperTrumps);
        assert_eq!(plan.policy.label(), "McHyperTrumps");
        assert_eq!(plan.active_families, ALL_FAMILIES.to_vec());
        assert_eq!(plan.active_families.len(), 12);
        assert!(plan.yielded.is_empty(), "yielded={:?}", plan.yielded);
        assert_eq!(plan.verdict, ReadinessVerdict::ReadyMcHyperTrumps);
        assert_eq!(plan.verdict.label(), "ReadyMcHyperTrumps");
        assert_eq!(plan.preserved_mod_identities, 2);
        // opt-a(recipe) + opt-a(entity-ai) + opt-b(recipe).
        assert_eq!(plan.superseded.len(), 3, "superseded={:?}", plan.superseded);
        assert!(plan.superseded.iter().all(|s| s.kept_mod_identity));
        assert_eq!(plan.suppressed_mixin_entries.len(), 2);
        assert!(
            plan.suppressed_mixin_entries
                .contains("com.example.mixin.RecipeManagerMixin")
        );
        assert!(
            plan.suppressed_mixin_entries
                .contains("com.example.mixin.EntityAiMixin")
        );
        let opt_a = plan
            .superseded
            .iter()
            .find(|s| s.mod_id == "opt-a" && s.subsystem == Subsystem::RecipeLookup)
            .expect("opt-a recipe superseded");
        assert_eq!(
            opt_a.suppressed_mixins,
            ["com.example.mixin.RecipeManagerMixin"]
        );
        assert_eq!(
            opt_a.preserved_gameplay_mixins,
            ["com.example.mixin.FancyHatMixin"]
        );
        assert!(
            !plan
                .suppressed_mixin_entries
                .contains("com.example.mixin.FancyHatMixin")
        );
        // Same fully-qualified entry touched by two mods is an overlap.
        assert_eq!(plan.mixin_target_overlaps.len(), 1);
    }

    #[test]
    fn block_entity_mixin_is_not_swallowed_by_entity_rule() {
        assert_eq!(
            classify_entry("com.example.mixin.BlockEntityTickerMixin"),
            Some(Subsystem::BlockEntityTick)
        );
        assert_eq!(
            classify_entry("com.example.mixin.ChunkPaletteMixin"),
            Some(Subsystem::ChunkStorage)
        );
        assert_eq!(classify_entry("com.example.mixin.FancyHatMixin"), None);
    }

    #[test]
    fn coremod_forces_legacy_bridge_verdict() {
        let plan = analyze_coexistence(&profile(vec![jar("legacy", &[], true)]));
        assert_eq!(plan.coremod_count, 1);
        assert_eq!(plan.verdict, ReadinessVerdict::ReadyWithLegacyBridge);
        assert!(
            plan.claims
                .iter()
                .any(|c| c.reason.contains("bytecode transformer"))
        );
        // Coremod verdict still wins, but trumps keeps 12/12 active.
        assert_eq!(plan.active_families.len(), ALL_FAMILIES.len());
        assert!(plan.yielded.is_empty());
    }

    #[test]
    fn empty_profile_is_ready_with_everything_active() {
        let plan = analyze_coexistence(&profile(Vec::new()));
        assert_eq!(plan.verdict, ReadinessVerdict::Ready);
        assert_eq!(plan.active_families.len(), ALL_FAMILIES.len());
        assert!(plan.claims.is_empty() && plan.yielded.is_empty());
        assert_eq!(plan.policy, PrecedencePolicy::default());
        assert!(plan.superseded.is_empty() && plan.suppressed_mixin_entries.is_empty());
        assert_eq!(plan.preserved_mod_identities, 0);
    }
}
