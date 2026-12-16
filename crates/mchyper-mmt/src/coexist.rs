//! Structural performance-mod/plugin coexistence engine: derives
//! subsystem ownership purely from each installed jar's Mixin config
//! entries (class names/packages), coremod manifests, and plugin
//! descriptors — never from hardcoded mod names. Where an installed
//! mod already owns a subsystem, the overlapping MC Hyper fix family
//! yields cleanly; everything else stays active.

use std::collections::{BTreeMap, BTreeSet};

use crate::pack_import::ServerPackProfile;
use crate::FixFamily;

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
}

/// Drop-in readiness verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessVerdict {
    Ready,
    ReadyWithYields,
    ReadyWithLegacyBridge,
}

impl ReadinessVerdict {
    /// Stable short label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::ReadyWithYields => "ReadyWithYields",
            Self::ReadyWithLegacyBridge => "ReadyWithLegacyBridge",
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
        needles: &["chunk", "palette", "anvil", "regionfile", "levelchunk", "chunksection"],
    },
    Keyword {
        subsystem: Subsystem::Profiler,
        needles: &["profiler", "profiling", "sampler", "tickprofiler"],
    },
    Keyword {
        subsystem: Subsystem::NetworkCompression,
        needles: &["compress", "packetcodec", "networkcodec", "encoder", "decoder"],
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

/// Builds the coexistence plan for a profiled server folder. Never
/// refuses: every overlap becomes a transparent, recorded yield.
pub fn analyze_coexistence(profile: &ServerPackProfile) -> CoexistencePlan {
    // (mod_id, jar_file, subsystem) -> (count, example entry)
    let mut claim_counts: BTreeMap<(String, String, Subsystem), (usize, String)> = BTreeMap::new();
    let mut entry_owners: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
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
                if let Some(subsystem) = classify_entry(fq) {
                    bump(&mut claim_counts, &jar.mod_id, &jar.file_name, subsystem, fq);
                }
            }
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
        .map(|((mod_id, jar_file, subsystem), (count, example))| SubsystemClaim {
            reason: format!(
                "{count} structural mixin entr{} match '{}' subsystem (e.g. {example})",
                if count == 1 { "y" } else { "ies" },
                subsystem.label()
            ),
            mod_id,
            jar_file,
            subsystem,
            mixin_count: count,
        })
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
        CoexistenceAction::KeepActive(family) | CoexistenceAction::YieldToExisting { family, .. } => {
            ALL_FAMILIES.iter().position(|f| f == family).unwrap_or(usize::MAX)
        }
    };
    yielded.sort_by_key(family_rank);

    let active_families: Vec<FixFamily> = ALL_FAMILIES
        .iter()
        .copied()
        .filter(|f| !yielded_families.contains(f))
        .collect();

    let plugin_bridges_needed = profile.plugins.len()
        + profile
            .mods
            .iter()
            .filter(|m| m.plugin.is_some())
            .count();

    let verdict = if coremod_count > 0 {
        ReadinessVerdict::ReadyWithLegacyBridge
    } else if yielded.is_empty() {
        ReadinessVerdict::Ready
    } else {
        ReadinessVerdict::ReadyWithYields
    };

    CoexistencePlan {
        verdict,
        claims,
        active_families,
        yielded,
        plugin_bridges_needed,
        coremod_count,
        mixin_target_overlaps,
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
    fn recipe_and_entity_claims_yield_only_overlapping_families() {
        let plan = analyze_coexistence(&profile(vec![
            jar("opt-a", &["RecipeManagerMixin", "EntityAiMixin"], false),
            jar("opt-b", &["RecipeManagerMixin"], false),
        ]));
        assert!(plan.yielded.len() == 2, "yielded={:?}", plan.yielded);
        assert!(!plan.active_families.contains(&FixFamily::F11RecipeIndex));
        assert!(!plan.active_families.contains(&FixFamily::F10PathBackoff));
        assert!(plan.active_families.contains(&FixFamily::F1IndexedList));
        assert!(plan.active_families.contains(&FixFamily::F6SectionBitmask));
        assert_eq!(plan.verdict, ReadinessVerdict::ReadyWithYields);
        // Same fully-qualified entry touched by two mods is an overlap.
        assert_eq!(plan.mixin_target_overlaps.len(), 1);
        assert_eq!(
            plan.mixin_target_overlaps[0].0,
            "com.example.mixin.RecipeManagerMixin"
        );
        assert_eq!(plan.mixin_target_overlaps[0].1, ["opt-a", "opt-b"]);
        assert_eq!(plan.active_families.len() + plan.yielded.len(), ALL_FAMILIES.len());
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
        assert!(plan
            .claims
            .iter()
            .any(|c| c.reason.contains("bytecode transformer")));
    }

    #[test]
    fn empty_profile_is_ready_with_everything_active() {
        let plan = analyze_coexistence(&profile(Vec::new()));
        assert_eq!(plan.verdict, ReadinessVerdict::Ready);
        assert_eq!(plan.active_families.len(), ALL_FAMILIES.len());
        assert!(plan.claims.is_empty() && plan.yielded.is_empty());
    }
}
