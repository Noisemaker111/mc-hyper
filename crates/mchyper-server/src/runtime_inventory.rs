//! Upfront whole-classpath runtime inventory (Convert-Once architecture).
//!
//! Scans the complete Minecraft server JAR, loader/platform `libraries/`,
//! JDK `jmods/`, and modpack `mods/` (including nested Jar-in-Jar) in a
//! single parallel pass and catalogs:
//! - Total classes, concrete methods, and **exact `ACC_NATIVE` (`0x0100`)
//!   leaf methods** per layer (proving the true irreducible native boundary).
//! - Every `invokedynamic` bootstrap method signature, reflection / `Unsafe`
//!   / `MethodHandles` / `VarHandle` / `ClassLoader` call site, and Mixin
//!   footprint across the whole classpath.
//! - Complete `data/minecraft/**` and `data/<loader>/**` JSON asset census
//!   (recipes, tags, loot tables, registries, data maps) for generic MMT
//!   ingestion instead of hand-typed vanilla tables.
//! - Redundancy audit of `mchyper-jvmrt`'s manual shims against real pure-Java
//!   classes present in the Minecraft/loader/JDK archives so redundant shims
//!   can be systematically deleted rather than grown.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use mchyper_ir::classfile::{CpEntry, parse_class};
use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::mod_shims::register_default_mod_shims;
use mchyper_jvmrt::platform_loader::PlatformClassIndex;

const ACC_NATIVE: u16 = 0x0100;

/// Options controlling [`run_runtime_inventory`].
#[derive(Debug, Clone, Default)]
pub struct RuntimeInventoryOptions {
    /// Minecraft server / extra / loader JARs (e.g. `server-mojang.jar`,
    /// `neoforge-*-universal.jar`, `client-*-extra.jar`).
    pub mc_jars: Vec<PathBuf>,
    /// Platform library directories (`libraries/`).
    pub libs_dirs: Vec<PathBuf>,
    /// JDK `jmods/` directories.
    pub jmod_dirs: Vec<PathBuf>,
    /// Optional modpack root (or `mods/` directory).
    pub pack_dir: Option<PathBuf>,
    /// Top N rows per ranked table (default 15).
    pub top_n: usize,
}

/// Per-layer bytecode & native-leaf metrics.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayerInventory {
    pub archives_scanned: usize,
    pub classes_parsed: usize,
    pub classes_skipped: usize,
    pub concrete_methods: usize,
    pub native_methods: usize,
    pub native_owner_classes: usize,
    pub top_native_owners: Vec<(String, usize)>,
    pub reflection_call_sites: usize,
    pub unsafe_call_sites: usize,
    pub method_handle_call_sites: usize,
    pub invokedynamic_sites: usize,
    pub mixin_classes: usize,
}

/// Complete `data/<ns>/**` JSON asset inventory inside Minecraft / loader JARs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataAssetInventory {
    pub total_data_json_files: usize,
    /// `<namespace>:<category>` -> file count (e.g. `minecraft:recipe`,
    /// `minecraft:tags/block`, `minecraft:loot_table`, `minecraft:worldgen`).
    pub by_namespace_category: BTreeMap<String, usize>,
}

/// Audit of registered manual shims in `mchyper-jvmrt` against real pure-Java
/// classes available for bytecode lifting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShimRedundancyAudit {
    pub total_registered_shims: usize,
    pub true_native_or_kernel_shims: usize,
    pub redundant_in_mc_or_libs: usize,
    pub redundant_pure_java_in_jmods: usize,
    pub unmapped_shims: usize,
    /// Hand-written static field values (`register_static_field*`), with the
    /// share whose owner class ships as original bytecode.
    pub static_field_shims: usize,
    pub static_field_shims_in_mc_or_libs: usize,
    pub static_field_shims_in_jmods: usize,
    /// Top redundant pure-Java owners currently hand-shimmed (owner, shim_count).
    pub top_redundant_mc_lib_owners: Vec<(String, usize)>,
    pub top_redundant_jmod_owners: Vec<(String, usize)>,
    /// Every shim key linked to the exact original member it replaces.
    pub links: Vec<ShimLink>,
    pub method_links: ShimLinkCounts,
    pub static_field_links: ShimLinkCounts,
}

/// Complete upfront whole-classpath runtime inventory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeInventoryReport {
    pub minecraft: LayerInventory,
    pub libraries: LayerInventory,
    pub jmods: LayerInventory,
    pub mods: LayerInventory,
    pub data_assets: DataAssetInventory,
    pub shim_audit: ShimRedundancyAudit,
    /// Top reflection / `Unsafe` / `MethodHandles` / `ClassLoader` methods
    /// across Minecraft + Libraries + Mods.
    pub top_dynamic_runtime_calls: Vec<(String, usize)>,
    /// True irreducible native boundary: distinct `ACC_NATIVE` methods across
    /// Minecraft + Libraries + Mods (excluding JDK `jmods/`).
    pub non_jdk_native_methods: Vec<String>,
    /// Shim link table ([`format_shim_links_tsv`]), rendered while the class
    /// index is still alive so the report does not keep every class shape.
    pub shim_links_tsv: String,
    pub elapsed_ms: u64,
}

/// Whether `owner` belongs to the **true irreducible native/OS/kernel host
/// boundary** — strictly OS I/O, sockets, threads, clock, reflection/Unsafe,
/// and hot native chunk/kernel primitives. Pure-Java Minecraft/NeoForge logic
/// (`ModConfigSpec`, `EventBus`, `Commands`, `ByteBufCodecs`, `ItemStack`,
/// `Inventory`, `CompoundTag`, `Codec`, `StreamCodec`, `Entity`, `Player`,
/// `Level`, `LootPool`, `DeferredRegister`, etc.) is NOT in this boundary;
/// it belongs in lifted bytecode compiled via Cranelift AOT!
pub fn is_irreducible_native_boundary_owner(owner: &str) -> bool {
    owner.starts_with("java/io/")
        || owner.starts_with("java/nio/file/")
        || owner.starts_with("java/nio/channels/")
        || owner.starts_with("java/net/")
        || owner.starts_with("java/lang/reflect/")
        || owner.starts_with("java/lang/invoke/")
        || owner.starts_with("java/util/concurrent/")
        || owner.starts_with("sun/misc/")
        || owner.starts_with("jdk/internal/")
        || owner.starts_with("io/netty/channel/epoll/")
        || owner.starts_with("io/netty/channel/kqueue/")
        || owner.starts_with("org/lwjgl/")
        || matches!(
            owner,
            "java/lang/Object"
                | "java/lang/System"
                | "java/lang/Runtime"
                | "java/lang/Thread"
                | "java/lang/Class"
                | "java/lang/ClassLoader"
                | "java/lang/StrictMath"
                | "java/lang/Float"
                | "java/lang/Double"
                | "java/lang/Throwable"
        )
}

/// Input layer that defines a class. When two layers define the same name the
/// first one indexed wins, in this order: the loader's patched game classes
/// shadow the unpatched game jar exactly as on the loader's runtime classpath,
/// the game and loader shadow nothing in `java/**`, and pack mods never shadow
/// the pinned inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClassLayer {
    LoaderPatched,
    Minecraft,
    Libraries,
    Jmods,
    Mods,
}

impl ClassLayer {
    pub fn label(self) -> &'static str {
        match self {
            Self::LoaderPatched => "loader-patched",
            Self::Minecraft => "minecraft",
            Self::Libraries => "libraries",
            Self::Jmods => "jmods",
            Self::Mods => "mods",
        }
    }

    /// Pinned reference inputs (game jar, loader libraries, JDK jmods), as
    /// opposed to whatever mods the scanned pack happens to ship.
    pub fn is_pinned(self) -> bool {
        !matches!(self, Self::Mods)
    }
}

/// Declared shape of one class: enough to run JVMS 5.4.3 member resolution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassMembers {
    pub name: String,
    pub super_name: Option<String>,
    pub interfaces: Vec<String>,
    pub access: u16,
    /// `(name, descriptor, access)`.
    pub methods: Vec<(String, String, u16)>,
    /// `(name, descriptor, access)`.
    pub fields: Vec<(String, String, u16)>,
}

impl ClassMembers {
    fn from_parsed(parsed: &mchyper_ir::classfile::ParsedClass) -> Self {
        Self {
            name: parsed.name.clone(),
            super_name: parsed.super_name.clone(),
            interfaces: parsed.interfaces.clone(),
            access: parsed.access,
            methods: parsed
                .methods
                .iter()
                .map(|m| (m.name.clone(), m.descriptor.clone(), m.access))
                .collect(),
            fields: parsed
                .fields
                .iter()
                .map(|f| (f.name.clone(), f.descriptor.clone(), f.access))
                .collect(),
        }
    }

    fn method(&self, name: &str, descriptor: &str) -> Option<u16> {
        self.methods
            .iter()
            .find(|(n, d, _)| n == name && d == descriptor)
            .map(|(_, _, a)| *a)
    }

    fn field(&self, name: &str, descriptor: &str) -> Option<u16> {
        self.fields
            .iter()
            .find(|(n, d, _)| n == name && d == descriptor)
            .map(|(_, _, a)| *a)
    }
}

const ACC_PRIVATE: u16 = 0x0002;
const ACC_STATIC: u16 = 0x0008;
const ACC_VARARGS: u16 = 0x0080;
const ACC_INTERFACE: u16 = 0x0200;

/// How a hand-written shim key links to the original member it stands in for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShimResolution {
    /// The owner itself declares `name` + `descriptor`.
    Declared { layer: ClassLayer, access: u16 },
    /// JVMS 5.4.3.2-5.4.3.4 lookup finds it on a supertype of the owner
    /// (the call site names a subclass; the original body lives above it).
    Inherited { declaring: String, layer: ClassLayer, access: u16 },
    /// The owner exists but no original member has this name + descriptor:
    /// the shim answers a signature nothing in the reference declares.
    /// `missing_ancestor` names the first unindexed supertype, when the walk
    /// could not finish (the member might live there). `same_name` is the
    /// first original member with this name but another descriptor
    /// (`Declaring.name:descriptor`), found breadth-first over the owner and its
    /// supertypes: the runtime's descriptor-tolerant fallback may route that
    /// member's calls here, so the shim's registered signature is wrong rather
    /// than its member invented.
    SignatureBlind { layer: ClassLayer, missing_ancestor: Option<String>, same_name: Option<String> },
    /// No indexed input defines the owner class.
    OwnerMissing,
}

impl ShimResolution {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Declared { .. } => "declared",
            Self::Inherited { .. } => "inherited",
            Self::SignatureBlind { .. } => "signature-blind",
            Self::OwnerMissing => "owner-missing",
        }
    }

    /// Layer of the owner class (not of the declaring supertype).
    pub fn owner_layer(&self) -> Option<ClassLayer> {
        match self {
            Self::Declared { layer, .. } | Self::SignatureBlind { layer, .. } => Some(*layer),
            Self::Inherited { .. } | Self::OwnerMissing => None,
        }
    }

    pub fn is_resolved(&self) -> bool {
        matches!(self, Self::Declared { .. } | Self::Inherited { .. })
    }
}

/// Class shapes from every scanned input, keyed by internal name.
#[derive(Debug, Default)]
pub struct MemberIndex {
    classes: HashMap<String, (ClassLayer, ClassMembers)>,
}

impl MemberIndex {
    /// Adds a layer; classes already defined by an earlier layer keep that definition.
    pub fn add_layer(&mut self, layer: ClassLayer, members: impl IntoIterator<Item = ClassMembers>) {
        for class in members {
            self.classes.entry(class.name.clone()).or_insert((layer, class));
        }
    }

    pub fn class(&self, name: &str) -> Option<(ClassLayer, &ClassMembers)> {
        self.classes.get(name).map(|(layer, class)| (*layer, class))
    }

    /// Method resolution per JVMS 21 §5.4.3.3 (class) / §5.4.3.4 (interface):
    /// the owner, then its superclasses (for an interface, only
    /// `java/lang/Object`), then non-private non-static methods of every
    /// superinterface. Instance initializers are never inherited (§2.9.1).
    /// `MethodHandle`/`VarHandle` signature-polymorphic methods (§2.9.3) match
    /// any descriptor of their single native varargs declaration.
    pub fn resolve_method(&self, owner: &str, name: &str, descriptor: &str) -> ShimResolution {
        let Some((owner_layer, class)) = self.class(owner) else {
            return ShimResolution::OwnerMissing;
        };
        if let Some(access) = class.method(name, descriptor) {
            return ShimResolution::Declared { layer: owner_layer, access };
        }
        if matches!(owner, "java/lang/invoke/MethodHandle" | "java/lang/invoke/VarHandle") {
            let polymorphic: Vec<_> = class
                .methods
                .iter()
                .filter(|(n, d, a)| {
                    n == name
                        && d.starts_with("([Ljava/lang/Object;)")
                        && a & (ACC_VARARGS | ACC_NATIVE) == (ACC_VARARGS | ACC_NATIVE)
                })
                .collect();
            if let [(_, _, access)] = polymorphic.as_slice() {
                return ShimResolution::Declared { layer: owner_layer, access: *access };
            }
        }
        let blind = |missing_ancestor| ShimResolution::SignatureBlind {
            layer: owner_layer,
            missing_ancestor,
            same_name: self.same_name_member(owner, name, false),
        };
        if name == "<init>" || name == "<clinit>" {
            return blind(None);
        }
        let mut missing_ancestor = None;
        let is_interface = class.access & ACC_INTERFACE != 0;
        // Superclass chain (an interface's only "superclass" is Object, public members only).
        let mut next = if is_interface { Some("java/lang/Object".to_owned()) } else { class.super_name.clone() };
        while let Some(current) = next {
            let Some((layer, sup)) = self.class(&current) else {
                missing_ancestor.get_or_insert(current);
                break;
            };
            if let Some(access) = sup.method(name, descriptor)
                && (!is_interface || access & 0x0001 != 0)
            {
                return ShimResolution::Inherited { declaring: sup.name.clone(), layer, access };
            }
            next = if is_interface { None } else { sup.super_name.clone() };
        }
        // Superinterfaces of the owner and of every superclass, breadth first.
        let mut queue: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut cursor = Some(class);
        while let Some(c) = cursor {
            queue.extend(c.interfaces.iter().cloned());
            cursor = if is_interface { None } else { c.super_name.as_deref().and_then(|s| self.class(s)).map(|(_, m)| m) };
        }
        while let Some(current) = queue.pop_front() {
            if !seen.insert(current.clone()) {
                continue;
            }
            let Some((layer, iface)) = self.class(&current) else {
                missing_ancestor.get_or_insert(current);
                continue;
            };
            if let Some(access) = iface.method(name, descriptor)
                && access & (ACC_PRIVATE | ACC_STATIC) == 0
            {
                return ShimResolution::Inherited { declaring: iface.name.clone(), layer, access };
            }
            queue.extend(iface.interfaces.iter().cloned());
        }
        blind(missing_ancestor)
    }

    /// Field resolution per JVMS 21 §5.4.3.2: the owner, then its direct
    /// superinterfaces recursively, then its superclass recursively.
    pub fn resolve_field(&self, owner: &str, name: &str, descriptor: &str) -> ShimResolution {
        let Some((owner_layer, _)) = self.class(owner) else {
            return ShimResolution::OwnerMissing;
        };
        let mut missing_ancestor = None;
        let mut seen = HashSet::new();
        match self.lookup_field(owner, name, descriptor, &mut seen, &mut missing_ancestor) {
            Some((declaring, layer, access)) if declaring == owner => ShimResolution::Declared { layer, access },
            Some((declaring, layer, access)) => ShimResolution::Inherited { declaring, layer, access },
            None => ShimResolution::SignatureBlind {
                layer: owner_layer,
                missing_ancestor,
                same_name: self.same_name_member(owner, name, true),
            },
        }
    }

    /// First member named `name` (any descriptor) on `owner` or a supertype,
    /// breadth first, as `Declaring.name:descriptor`. Constructors only on `owner`.
    fn same_name_member(&self, owner: &str, name: &str, field: bool) -> Option<String> {
        let mut queue = std::collections::VecDeque::from([owner.to_owned()]);
        let mut seen = HashSet::new();
        while let Some(current) = queue.pop_front() {
            if !seen.insert(current.clone()) {
                continue;
            }
            let Some((_, class)) = self.class(&current) else { continue };
            let members = if field { &class.fields } else { &class.methods };
            if let Some((_, desc, _)) = members.iter().find(|(n, _, _)| n == name) {
                return Some(format!("{}.{name}:{desc}", class.name));
            }
            if name == "<init>" || name == "<clinit>" {
                return None;
            }
            queue.extend(class.super_name.iter().cloned());
            queue.extend(class.interfaces.iter().cloned());
        }
        None
    }

    fn lookup_field(
        &self,
        class_name: &str,
        name: &str,
        descriptor: &str,
        seen: &mut HashSet<String>,
        missing_ancestor: &mut Option<String>,
    ) -> Option<(String, ClassLayer, u16)> {
        if !seen.insert(class_name.to_owned()) {
            return None;
        }
        let Some((layer, class)) = self.class(class_name) else {
            missing_ancestor.get_or_insert_with(|| class_name.to_owned());
            return None;
        };
        if let Some(access) = class.field(name, descriptor) {
            return Some((class.name.clone(), layer, access));
        }
        for iface in &class.interfaces {
            if let Some(hit) = self.lookup_field(iface, name, descriptor, seen, missing_ancestor) {
                return Some(hit);
            }
        }
        let sup = class.super_name.clone()?;
        self.lookup_field(&sup, name, descriptor, seen, missing_ancestor)
    }
}

/// Which list a shim key was registered in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShimKind {
    Method,
    StaticField,
}

/// One hand-written shim linked to the original member it stands in for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShimLink {
    pub kind: ShimKind,
    pub owner: String,
    pub name: String,
    pub descriptor: String,
    /// Redundancy audit bucket: `native-boundary`, `original-in-mc-libs`,
    /// `original-in-jmods`, `unmapped` (methods) or `static-field`.
    pub audit: &'static str,
    pub resolution: ShimResolution,
}

/// Counts of [`ShimLink`] outcomes for one [`ShimKind`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShimLinkCounts {
    pub total: usize,
    /// Declared or inherited, owner in the pinned inputs.
    pub resolved: usize,
    pub resolved_inherited: usize,
    /// Declared or inherited, but the owner ships only in the pack's mods.
    pub resolved_in_pack_mods: usize,
    pub signature_blind: usize,
    /// Signature-blind where an original member has the same name but another
    /// descriptor (the shim's registered signature is wrong or erased).
    pub signature_blind_descriptor_mismatch: usize,
    /// Signature-blind where a supertype was not indexed (member may live there).
    pub signature_blind_incomplete_hierarchy: usize,
    pub owner_missing: usize,
}

impl ShimLinkCounts {
    pub fn tally<'a>(links: impl IntoIterator<Item = &'a ShimLink>, index: &MemberIndex) -> Self {
        let mut c = Self::default();
        for link in links {
            c.total += 1;
            match &link.resolution {
                ShimResolution::Declared { .. } | ShimResolution::Inherited { .. } => {
                    let pinned = index.class(&link.owner).is_some_and(|(layer, _)| layer.is_pinned());
                    if pinned {
                        c.resolved += 1;
                    } else {
                        c.resolved_in_pack_mods += 1;
                    }
                    if matches!(link.resolution, ShimResolution::Inherited { .. }) {
                        c.resolved_inherited += 1;
                    }
                }
                ShimResolution::SignatureBlind { missing_ancestor, same_name, .. } => {
                    c.signature_blind += 1;
                    if same_name.is_some() {
                        c.signature_blind_descriptor_mismatch += 1;
                    }
                    if missing_ancestor.is_some() {
                        c.signature_blind_incomplete_hierarchy += 1;
                    }
                }
                ShimResolution::OwnerMissing => c.owner_missing += 1,
            }
        }
        c
    }
}

/// Tab-separated shim link table (one row per registered shim key), the
/// machine-readable input `tools/reference-coverage.ts` ratchets on.
/// Columns: kind, owner, name, descriptor, audit, resolution, owner_layer,
/// declaring, declaring_layer, access (hex), missing_ancestor, same_name.
pub fn format_shim_links_tsv(links: &[ShimLink], index: &MemberIndex) -> String {
    let mut out = String::from(
        "kind\towner\tname\tdescriptor\taudit\tresolution\towner_layer\tdeclaring\tdeclaring_layer\taccess\tmissing_ancestor\tsame_name\n",
    );
    for link in links {
        let owner_layer = index.class(&link.owner).map_or("-", |(layer, _)| layer.label());
        let (declaring, declaring_layer, access, missing, same) = match &link.resolution {
            ShimResolution::Declared { layer, access } => (link.owner.as_str(), layer.label(), format!("0x{access:04x}"), "-", "-"),
            ShimResolution::Inherited { declaring, layer, access } => (declaring.as_str(), layer.label(), format!("0x{access:04x}"), "-", "-"),
            ShimResolution::SignatureBlind { missing_ancestor, same_name, .. } => (
                "-",
                "-",
                "-".to_owned(),
                missing_ancestor.as_deref().unwrap_or("-"),
                same_name.as_deref().unwrap_or("-"),
            ),
            ShimResolution::OwnerMissing => ("-", "-", "-".to_owned(), "-", "-"),
        };
        let kind = match link.kind {
            ShimKind::Method => "method",
            ShimKind::StaticField => "field",
        };
        out.push_str(&format!(
            "{kind}\t{}\t{}\t{}\t{}\t{}\t{owner_layer}\t{declaring}\t{declaring_layer}\t{access}\t{missing}\t{same}\n",
            link.owner,
            link.name,
            link.descriptor,
            link.audit,
            link.resolution.label(),
        ));
    }
    out
}

#[derive(Default)]
struct ArchiveScan {
    classes_parsed: usize,
    classes_skipped: usize,
    concrete_methods: usize,
    native_methods: usize,
    native_owners: HashMap<String, usize>,
    native_method_sigs: Vec<String>,
    defined_classes: HashSet<String>,
    native_method_keys: HashSet<(String, String, String)>,
    reflection_sites: usize,
    unsafe_sites: usize,
    mh_sites: usize,
    indy_sites: usize,
    mixin_classes: usize,
    dynamic_calls: HashMap<String, usize>,
    data_categories: HashMap<String, usize>,
    data_json_total: usize,
    class_members: Vec<ClassMembers>,
}

fn classify_data_json(entry_name: &str) -> Option<String> {
    if !entry_name.ends_with(".json") {
        return None;
    }
    let rel = entry_name.strip_prefix("data/")?;
    let mut segs = rel.split('/');
    let ns = segs.next()?;
    let cat1 = segs.next()?;
    if cat1 == "tags" {
        let cat2 = segs.next().unwrap_or("other");
        Some(format!("{ns}:tags/{cat2}"))
    } else {
        Some(format!("{ns}:{cat1}"))
    }
}

fn is_dynamic_runtime_owner(owner: &str) -> Option<&'static str> {
    if owner.starts_with("java/lang/reflect/")
        || owner == "java/lang/Class"
        || owner == "java/lang/ClassLoader"
    {
        Some("reflection")
    } else if owner == "sun/misc/Unsafe"
        || owner == "jdk/internal/misc/Unsafe"
        || owner.ends_with("/Unsafe")
    {
        Some("unsafe")
    } else if owner.starts_with("java/lang/invoke/") {
        Some("mh")
    } else {
        None
    }
}

/// Parses one `.jar` or `.jmod` archive directly from its ZIP central
/// directory without failing on malformed entries.
fn scan_archive(path: &Path, is_jmod: bool, scan_data_assets: bool) -> ArchiveScan {
    let mut out = ArchiveScan::default();
    let Ok(bytes) = fs::read(path) else {
        return out;
    };
    let zip_bytes = if is_jmod && bytes.len() > 4 && &bytes[0..2] == b"JM" {
        &bytes[4..]
    } else {
        bytes.as_slice()
    };
    if zip_bytes.len() < 22 {
        return out;
    }
    let window_start = zip_bytes.len().saturating_sub(22 + 65_535);
    let mut pos = zip_bytes.len() - 22;
    let mut eocd = None;
    loop {
        if zip_bytes[pos..pos + 4] == [0x50, 0x4b, 0x05, 0x06] {
            let comment_len =
                u16::from_le_bytes([zip_bytes[pos + 20], zip_bytes[pos + 21]]) as usize;
            if pos + 22 + comment_len <= zip_bytes.len() {
                eocd = Some(pos);
                break;
            }
        }
        if pos == window_start {
            break;
        }
        pos -= 1;
    }
    let Some(eocd) = eocd else {
        return out;
    };
    let count = u16::from_le_bytes([zip_bytes[eocd + 10], zip_bytes[eocd + 11]]) as usize;
    let mut cursor = u32::from_le_bytes([
        zip_bytes[eocd + 16],
        zip_bytes[eocd + 17],
        zip_bytes[eocd + 18],
        zip_bytes[eocd + 19],
    ]) as usize;

    for _ in 0..count {
        if cursor + 46 > zip_bytes.len()
            || zip_bytes[cursor..cursor + 4] != [0x50, 0x4b, 0x01, 0x02]
        {
            break;
        }
        let method = u16::from_le_bytes([zip_bytes[cursor + 10], zip_bytes[cursor + 11]]);
        let comp_size = u32::from_le_bytes([
            zip_bytes[cursor + 20],
            zip_bytes[cursor + 21],
            zip_bytes[cursor + 22],
            zip_bytes[cursor + 23],
        ]) as usize;
        let name_len = u16::from_le_bytes([zip_bytes[cursor + 28], zip_bytes[cursor + 29]]) as usize;
        let extra_len =
            u16::from_le_bytes([zip_bytes[cursor + 30], zip_bytes[cursor + 31]]) as usize;
        let comment_len =
            u16::from_le_bytes([zip_bytes[cursor + 32], zip_bytes[cursor + 33]]) as usize;
        let local_offset = u32::from_le_bytes([
            zip_bytes[cursor + 42],
            zip_bytes[cursor + 43],
            zip_bytes[cursor + 44],
            zip_bytes[cursor + 45],
        ]) as usize;
        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        if name_end > zip_bytes.len() {
            break;
        }
        let name = String::from_utf8_lossy(&zip_bytes[name_start..name_end]).into_owned();
        cursor = name_end + extra_len + comment_len;

        if scan_data_assets
            && let Some(cat) = classify_data_json(&name)
        {
            out.data_json_total += 1;
            *out.data_categories.entry(cat).or_insert(0) += 1;
            continue;
        }

        let is_class = if is_jmod {
            name.starts_with("classes/") && name.ends_with(".class")
        } else {
            name.ends_with(".class") && !name.starts_with("META-INF/versions/")
        };
        if !is_class || name.ends_with("module-info.class") {
            continue;
        }

        if local_offset + 30 > zip_bytes.len()
            || zip_bytes[local_offset..local_offset + 4] != [0x50, 0x4b, 0x03, 0x04]
        {
            continue;
        }
        let l_name_len =
            u16::from_le_bytes([zip_bytes[local_offset + 26], zip_bytes[local_offset + 27]])
                as usize;
        let l_extra_len =
            u16::from_le_bytes([zip_bytes[local_offset + 28], zip_bytes[local_offset + 29]])
                as usize;
        let data_start = local_offset + 30 + l_name_len + l_extra_len;
        let Some(raw) = zip_bytes.get(data_start..data_start.saturating_add(comp_size)) else {
            continue;
        };
        let class_bytes = match method {
            0 => raw.to_vec(),
            8 => {
                let mut dec = flate2::read::DeflateDecoder::new(raw);
                let mut buf = Vec::new();
                if dec.read_to_end(&mut buf).is_err() {
                    out.classes_skipped += 1;
                    continue;
                }
                buf
            }
            _ => {
                out.classes_skipped += 1;
                continue;
            }
        };

        let Ok(parsed) = parse_class(&class_bytes) else {
            out.classes_skipped += 1;
            continue;
        };
        out.classes_parsed += 1;
        out.defined_classes.insert(parsed.name.clone());
        out.class_members.push(ClassMembers::from_parsed(&parsed));

        let mut class_is_mixin = false;
        for entry in &parsed.cp {
            match entry {
                CpEntry::InvokeDynamic { .. } => {
                    out.indy_sites += 1;
                }
                CpEntry::Class(idx) => {
                    if let Some(cname) = parsed.utf8(*idx)
                        && cname.starts_with("org/spongepowered/asm/mixin/")
                    {
                        class_is_mixin = true;
                    }
                }
                CpEntry::Methodref {
                    class,
                    name_and_type,
                }
                | CpEntry::InterfaceMethodref {
                    class,
                    name_and_type,
                } => {
                    if let (Some(owner), Some((mname, desc))) =
                        (parsed.class_name(*class), parsed.name_and_type(*name_and_type))
                        && let Some(kind) = is_dynamic_runtime_owner(&owner)
                    {
                        match kind {
                            "reflection" => out.reflection_sites += 1,
                            "unsafe" => out.unsafe_sites += 1,
                            "mh" => out.mh_sites += 1,
                            _ => {}
                        }
                        if !is_jmod {
                            let sig = format!("{owner}.{mname}:{desc}");
                            *out.dynamic_calls.entry(sig).or_insert(0) += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        if class_is_mixin {
            out.mixin_classes += 1;
        }

        for m in &parsed.methods {
            if m.code.is_some() {
                out.concrete_methods += 1;
            }
            if (m.access & ACC_NATIVE) != 0 {
                out.native_methods += 1;
                *out.native_owners.entry(parsed.name.clone()).or_insert(0) += 1;
                out.native_method_keys.insert((
                    parsed.name.clone(),
                    m.name.clone(),
                    m.descriptor.clone(),
                ));
                if !is_jmod {
                    out.native_method_sigs
                        .push(format!("{}.{}:{}", parsed.name, m.name, m.descriptor));
                }
            }
        }
    }
    out
}

fn collect_ext_recursive(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_ext_recursive(&path, ext, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            out.push(path);
        }
    }
}

struct LayerScanOutcome {
    layer: LayerInventory,
    defined_classes: HashSet<String>,
    class_members: Vec<ClassMembers>,
    native_keys: HashSet<(String, String, String)>,
    native_sigs: Vec<String>,
    dynamic_calls: HashMap<String, usize>,
    data_cats: HashMap<String, usize>,
    data_total: usize,
}

fn scan_layer(
    paths: &[PathBuf],
    is_jmod: bool,
    scan_data_assets: bool,
    top_n: usize,
) -> LayerScanOutcome {
    let mut layer = LayerInventory {
        archives_scanned: paths.len(),
        ..LayerInventory::default()
    };
    let mut defined_classes = HashSet::new();
    let mut class_members = Vec::new();
    let mut native_keys = HashSet::new();
    let mut native_sigs = Vec::new();
    let mut native_owners: HashMap<String, usize> = HashMap::new();
    let mut dynamic_calls: HashMap<String, usize> = HashMap::new();
    let mut data_cats: HashMap<String, usize> = HashMap::new();
    let mut data_total = 0usize;

    if paths.is_empty() {
        return LayerScanOutcome {
            layer,
            defined_classes,
            class_members,
            native_keys,
            native_sigs,
            dynamic_calls,
            data_cats,
            data_total,
        };
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(paths.len());
    let chunk_size = paths.len().div_ceil(workers);
    let mut scans = Vec::with_capacity(paths.len());

    std::thread::scope(|scope| {
        let handles: Vec<_> = paths
            .chunks(chunk_size)
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .map(|p| scan_archive(p, is_jmod, scan_data_assets))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            if let Ok(batch) = h.join() {
                scans.extend(batch);
            }
        }
    });

    for s in scans {
        layer.classes_parsed += s.classes_parsed;
        layer.classes_skipped += s.classes_skipped;
        layer.concrete_methods += s.concrete_methods;
        layer.native_methods += s.native_methods;
        layer.reflection_call_sites += s.reflection_sites;
        layer.unsafe_call_sites += s.unsafe_sites;
        layer.method_handle_call_sites += s.mh_sites;
        layer.invokedynamic_sites += s.indy_sites;
        layer.mixin_classes += s.mixin_classes;
        defined_classes.extend(s.defined_classes);
        class_members.extend(s.class_members);
        native_keys.extend(s.native_method_keys);
        native_sigs.extend(s.native_method_sigs);
        for (owner, cnt) in s.native_owners {
            *native_owners.entry(owner).or_insert(0) += cnt;
        }
        for (sig, cnt) in s.dynamic_calls {
            *dynamic_calls.entry(sig).or_insert(0) += cnt;
        }
        data_total += s.data_json_total;
        for (cat, cnt) in s.data_categories {
            *data_cats.entry(cat).or_insert(0) += cnt;
        }
    }

    layer.native_owner_classes = native_owners.len();
    let mut ranked_natives: Vec<(String, usize)> = native_owners.into_iter().collect();
    ranked_natives.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked_natives.truncate(top_n);
    layer.top_native_owners = ranked_natives;
    native_sigs.sort();
    native_sigs.dedup();

    LayerScanOutcome {
        layer,
        defined_classes,
        class_members,
        native_keys,
        native_sigs,
        dynamic_calls,
        data_cats,
        data_total,
    }
}

/// Whether `path` is a loader installer's patched-game archive
/// (`neoforge-<v>-server.jar`, `forge-<v>-client.jar`, ...).
pub fn is_loader_patched_game_jar(path: &Path) -> bool {
    let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
        return false;
    };
    ["neoforge-", "forge-"].iter().any(|prefix| {
        file.strip_prefix(prefix).is_some_and(|rest| {
            rest.ends_with("-server.jar") || rest.ends_with("-client.jar")
        })
    })
}

/// Runs the complete upfront whole-classpath runtime inventory in one pass.
pub fn run_runtime_inventory(opts: &RuntimeInventoryOptions) -> RuntimeInventoryReport {
    let started = Instant::now();
    let top_n = if opts.top_n == 0 { 15 } else { opts.top_n };

    let mut mc_paths: Vec<PathBuf> = opts
        .mc_jars
        .iter()
        .filter(|p| p.is_file())
        .cloned()
        .collect();
    mc_paths.sort();
    mc_paths.dedup();

    let mut lib_paths = Vec::new();
    for dir in &opts.libs_dirs {
        collect_ext_recursive(dir, "jar", &mut lib_paths);
    }
    lib_paths.sort();
    lib_paths.dedup();

    let mut jmod_paths = Vec::new();
    for dir in &opts.jmod_dirs {
        collect_ext_recursive(dir, "jmod", &mut jmod_paths);
    }
    jmod_paths.sort();
    jmod_paths.dedup();

    let mut mod_paths = Vec::new();
    if let Some(pack) = opts.pack_dir.as_deref() {
        let mods_dir = if pack.join("mods").is_dir() {
            pack.join("mods")
        } else {
            pack.to_path_buf()
        };
        collect_ext_recursive(&mods_dir, "jar", &mut mod_paths);
        mod_paths.sort();
        mod_paths.dedup();
    }

    // The loader installer writes the binary-patched game classes to
    // `libraries/net/neoforged/neoforge/<v>/neoforge-<v>-{server,client}.jar`
    // (Forge: `net/minecraftforge/forge/<v>/forge-<v>-{server,client}.jar`).
    // Those classes replace the unpatched ones at runtime, including members
    // the patches add (`ItemStack#getCapability`, `BlockTags#create`, ...).
    let patched_paths: Vec<PathBuf> = lib_paths.iter().filter(|p| is_loader_patched_game_jar(p)).cloned().collect();
    let patched = scan_layer(&patched_paths, false, false, top_n);
    let mc = scan_layer(&mc_paths, false, true, top_n);
    let lib = scan_layer(&lib_paths, false, true, top_n);
    let jmod = scan_layer(&jmod_paths, true, false, top_n);
    let mods = scan_layer(&mod_paths, false, false, top_n);

    // Combine non-JDK native leaf methods across MC + Libraries + Mods.
    let mut non_jdk_native_methods = Vec::new();
    non_jdk_native_methods.extend(mc.native_sigs);
    non_jdk_native_methods.extend(lib.native_sigs);
    non_jdk_native_methods.extend(mods.native_sigs);
    non_jdk_native_methods.sort();
    non_jdk_native_methods.dedup();

    // Combine dynamic runtime calls (reflection/Unsafe/MethodHandles).
    let mut all_dyn: HashMap<String, usize> = HashMap::new();
    for map in [mc.dynamic_calls, lib.dynamic_calls, mods.dynamic_calls] {
        for (sig, cnt) in map {
            *all_dyn.entry(sig).or_insert(0) += cnt;
        }
    }
    let mut top_dynamic_runtime_calls: Vec<(String, usize)> = all_dyn.into_iter().collect();
    top_dynamic_runtime_calls.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_dynamic_runtime_calls.truncate(top_n);

    // Merge data/ JSON asset inventory from Minecraft + Loader JARs.
    let mut by_namespace_category = BTreeMap::new();
    for (k, v) in mc.data_cats.into_iter().chain(lib.data_cats) {
        *by_namespace_category.entry(k).or_insert(0) += v;
    }
    let data_assets = DataAssetInventory {
        total_data_json_files: mc.data_total + lib.data_total,
        by_namespace_category,
    };

    let mut index = MemberIndex::default();
    index.add_layer(ClassLayer::LoaderPatched, patched.class_members);
    index.add_layer(ClassLayer::Minecraft, mc.class_members);
    index.add_layer(ClassLayer::Libraries, lib.class_members);
    index.add_layer(ClassLayer::Jmods, jmod.class_members);
    index.add_layer(ClassLayer::Mods, mods.class_members);
    let (mc_layer, mc_classes) = (mc.layer, mc.defined_classes);
    let (lib_layer, lib_classes) = (lib.layer, lib.defined_classes);
    let (jmod_layer, jmod_classes, jmod_nkeys) = (jmod.layer, jmod.defined_classes, jmod.native_keys);
    let mod_layer = mods.layer;

    // Audit every hand-written shim in `ModClassLoader` against real classes.
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    let shims = loader.registered_shim_keys();

    // Also include PlatformClassIndex check on libs_dirs for completeness.
    let _platform_count = if !opts.libs_dirs.is_empty() {
        let dir_refs: Vec<&Path> = opts.libs_dirs.iter().map(PathBuf::as_path).collect();
        PlatformClassIndex::from_dirs(&dir_refs).len()
    } else {
        0
    };

    let mut shim_audit = ShimRedundancyAudit {
        total_registered_shims: shims.len(),
        ..ShimRedundancyAudit::default()
    };
    let mut red_mc_owners: HashMap<String, usize> = HashMap::new();
    let mut red_jmod_owners: HashMap<String, usize> = HashMap::new();

    for (owner, name, desc) in &shims {
        let is_jmod_native = jmod_nkeys.contains(&(owner.clone(), name.clone(), desc.clone()));
        let audit = if is_irreducible_native_boundary_owner(owner) || is_jmod_native {
            shim_audit.true_native_or_kernel_shims += 1;
            "native-boundary"
        } else if mc_classes.contains(owner) || lib_classes.contains(owner) {
            shim_audit.redundant_in_mc_or_libs += 1;
            *red_mc_owners.entry(owner.clone()).or_insert(0) += 1;
            "original-in-mc-libs"
        } else if jmod_classes.contains(owner) {
            shim_audit.redundant_pure_java_in_jmods += 1;
            *red_jmod_owners.entry(owner.clone()).or_insert(0) += 1;
            "original-in-jmods"
        } else {
            shim_audit.unmapped_shims += 1;
            "unmapped"
        };
        shim_audit.links.push(ShimLink {
            kind: ShimKind::Method,
            owner: owner.clone(),
            name: name.clone(),
            descriptor: desc.clone(),
            audit,
            resolution: index.resolve_method(owner, name, desc),
        });
    }

    let mut static_keys: Vec<_> = loader.registered_static_field_keys().collect();
    static_keys.sort();
    for (owner, name, desc) in static_keys {
        shim_audit.static_field_shims += 1;
        if mc_classes.contains(&owner) || lib_classes.contains(&owner) {
            shim_audit.static_field_shims_in_mc_or_libs += 1;
        } else if jmod_classes.contains(&owner) {
            shim_audit.static_field_shims_in_jmods += 1;
        }
        let resolution = index.resolve_field(&owner, &name, &desc);
        shim_audit.links.push(ShimLink { kind: ShimKind::StaticField, owner, name, descriptor: desc, audit: "static-field", resolution });
    }
    shim_audit.method_links =
        ShimLinkCounts::tally(shim_audit.links.iter().filter(|l| l.kind == ShimKind::Method), &index);
    shim_audit.static_field_links =
        ShimLinkCounts::tally(shim_audit.links.iter().filter(|l| l.kind == ShimKind::StaticField), &index);
    let shim_links_tsv = format_shim_links_tsv(&shim_audit.links, &index);
    drop(index);

    let mut r_mc: Vec<(String, usize)> = red_mc_owners.into_iter().collect();
    r_mc.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    r_mc.truncate(top_n);
    shim_audit.top_redundant_mc_lib_owners = r_mc;

    let mut r_jm: Vec<(String, usize)> = red_jmod_owners.into_iter().collect();
    r_jm.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    r_jm.truncate(top_n);
    shim_audit.top_redundant_jmod_owners = r_jm;

    RuntimeInventoryReport {
        minecraft: mc_layer,
        libraries: lib_layer,
        jmods: jmod_layer,
        mods: mod_layer,
        data_assets,
        shim_audit,
        top_dynamic_runtime_calls,
        non_jdk_native_methods,
        shim_links_tsv,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    }
}

/// Formats a compact human-readable upfront inventory summary.
pub fn format_runtime_inventory_report(r: &RuntimeInventoryReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "MC Hyper Upfront Runtime Inventory ({}ms)\n",
        r.elapsed_ms
    ));
    for (label, l) in [
        ("Minecraft JARs", &r.minecraft),
        ("Loader/Libs   ", &r.libraries),
        ("JDK jmods     ", &r.jmods),
        ("Modpack Mods  ", &r.mods),
    ] {
        out.push_str(&format!(
            "  {label}: archives={:<4} classes={:<7} methods={:<8} ACC_NATIVE={:<5} (owners={}) indy={} refl={} unsafe={} mh={} mixins={}\n",
            l.archives_scanned,
            l.classes_parsed,
            l.concrete_methods,
            l.native_methods,
            l.native_owner_classes,
            l.invokedynamic_sites,
            l.reflection_call_sites,
            l.unsafe_call_sites,
            l.method_handle_call_sites,
            l.mixin_classes,
        ));
    }
    out.push_str(&format!(
        "Non-JDK ACC_NATIVE leaves across MC+Libs+Mods: {}\n",
        r.non_jdk_native_methods.len()
    ));
    for sig in r.non_jdk_native_methods.iter().take(12) {
        out.push_str(&format!("  [native] {sig}\n"));
    }
    out.push_str(&format!(
        "Vanilla/Loader data/** JSON assets: {} total\n",
        r.data_assets.total_data_json_files
    ));
    let mut cats: Vec<(&String, &usize)> = r.data_assets.by_namespace_category.iter().collect();
    cats.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    for (cat, cnt) in cats.into_iter().take(12) {
        out.push_str(&format!("  {cnt:>5} {cat}\n"));
    }
    let sa = &r.shim_audit;
    out.push_str(&format!(
        "mod_shims.rs Redundancy Audit (total={}):\n  true_native_or_kernel={}  redundant_pure_java_in_mc_libs={}  redundant_pure_java_in_jmods={}  unmapped={}\n",
        sa.total_registered_shims,
        sa.true_native_or_kernel_shims,
        sa.redundant_in_mc_or_libs,
        sa.redundant_pure_java_in_jmods,
        sa.unmapped_shims,
    ));
    out.push_str(&format!(
        "Static field shims (total={}):\n  owner_in_mc_libs={}  owner_in_jmods={}\n",
        sa.static_field_shims, sa.static_field_shims_in_mc_or_libs, sa.static_field_shims_in_jmods,
    ));
    for (label, c) in [("Shim original links", &sa.method_links), ("Static field shim original links", &sa.static_field_links)] {
        out.push_str(&format!(
            "{label} (total={}):\n  resolved={}  resolved_inherited={}  resolved_in_pack_mods={}  signature_blind={}  signature_blind_descriptor_mismatch={}  signature_blind_incomplete_hierarchy={}  owner_missing={}\n",
            c.total, c.resolved, c.resolved_inherited, c.resolved_in_pack_mods, c.signature_blind,
            c.signature_blind_descriptor_mismatch, c.signature_blind_incomplete_hierarchy, c.owner_missing,
        ));
    }
    out.push_str("Top Redundant Pure-Java Shimmed Owners (MC+Libs — deletable once lifted):\n");
    for (owner, cnt) in sa.top_redundant_mc_lib_owners.iter().take(12) {
        out.push_str(&format!("  {cnt:>4} shims  {owner}\n"));
    }
    out.push_str("Top Reflection/Unsafe/MethodHandle Calls (MC+Libs+Mods):\n");
    for (sig, cnt) in r.top_dynamic_runtime_calls.iter().take(10) {
        out.push_str(&format!("  {cnt:>5}x {sig}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(name: &str, sup: Option<&str>, ifaces: &[&str], access: u16, methods: &[(&str, &str, u16)], fields: &[(&str, &str)]) -> ClassMembers {
        ClassMembers {
            name: name.into(),
            super_name: sup.map(Into::into),
            interfaces: ifaces.iter().map(|s| (*s).to_owned()).collect(),
            access,
            methods: methods.iter().map(|(n, d, a)| ((*n).into(), (*d).into(), *a)).collect(),
            fields: fields.iter().map(|(n, d)| ((*n).into(), (*d).into(), 0x0019)).collect(),
        }
    }

    /// `Object` <- `AbstractList` (implements `Collection`) <- `ArrayList`;
    /// `Collection` declares a default `stream()` and a static `of()`.
    fn jdk_index() -> MemberIndex {
        let mut index = MemberIndex::default();
        index.add_layer(ClassLayer::Jmods, [
            class("java/lang/Object", None, &[], 0x0021, &[("<init>", "()V", 0x0001), ("hashCode", "()I", 0x0101)], &[]),
            class("java/util/Collection", Some("java/lang/Object"), &[], 0x0601, &[
                ("stream", "()Ljava/util/stream/Stream;", 0x0001),
                ("of", "()Ljava/util/Collection;", 0x0009),
                ("size", "()I", 0x0401),
            ], &[("EMPTY", "Ljava/lang/Object;")]),
            class("java/util/AbstractList", Some("java/lang/Object"), &["java/util/Collection"], 0x0421, &[("<init>", "()V", 0x0004)], &[]),
            class("java/util/ArrayList", Some("java/util/AbstractList"), &[], 0x0021, &[
                ("<init>", "()V", 0x0001),
                ("get", "(I)Ljava/lang/Object;", 0x0001),
            ], &[]),
            class("java/lang/invoke/MethodHandle", Some("java/lang/Object"), &[], 0x0421, &[
                ("invokeExact", "([Ljava/lang/Object;)Ljava/lang/Object;", 0x0191),
            ], &[]),
            class("java/lang/Math", Some("java/lang/Object"), &[], 0x0031, &[("clamp", "(JII)I", 0x0009)], &[]),
        ]);
        index
    }

    #[test]
    fn declared_members_resolve_exactly() {
        let index = jdk_index();
        assert_eq!(index.resolve_method("java/util/ArrayList", "get", "(I)Ljava/lang/Object;"),
            ShimResolution::Declared { layer: ClassLayer::Jmods, access: 0x0001 });
    }

    #[test]
    fn inherited_members_resolve_through_superclasses_then_superinterfaces() {
        let index = jdk_index();
        assert_eq!(index.resolve_method("java/util/ArrayList", "hashCode", "()I"),
            ShimResolution::Inherited { declaring: "java/lang/Object".into(), layer: ClassLayer::Jmods, access: 0x0101 });
        assert_eq!(index.resolve_method("java/util/ArrayList", "stream", "()Ljava/util/stream/Stream;"),
            ShimResolution::Inherited { declaring: "java/util/Collection".into(), layer: ClassLayer::Jmods, access: 0x0001 });
        // JVMS 5.4.3.3: static interface methods are not found through a subclass.
        assert!(matches!(index.resolve_method("java/util/ArrayList", "of", "()Ljava/util/Collection;"),
            ShimResolution::SignatureBlind { .. }));
        // JVMS 5.4.3.2: fields are found through superinterfaces.
        assert_eq!(index.resolve_field("java/util/ArrayList", "EMPTY", "Ljava/lang/Object;"),
            ShimResolution::Inherited { declaring: "java/util/Collection".into(), layer: ClassLayer::Jmods, access: 0x0019 });
    }

    #[test]
    fn constructors_are_never_inherited() {
        let index = jdk_index();
        assert_eq!(index.resolve_method("java/util/AbstractList", "<init>", "(I)V"),
            ShimResolution::SignatureBlind { layer: ClassLayer::Jmods, missing_ancestor: None, same_name: Some("java/util/AbstractList.<init>:()V".into()) });
        assert!(matches!(index.resolve_method("java/util/Collection", "<init>", "()V"),
            ShimResolution::SignatureBlind { same_name: None, .. }));
    }

    #[test]
    fn signature_blind_names_the_original_with_another_descriptor() {
        let index = jdk_index();
        assert_eq!(index.resolve_method("java/lang/Math", "clamp", "(III)I"),
            ShimResolution::SignatureBlind { layer: ClassLayer::Jmods, missing_ancestor: None, same_name: Some("java/lang/Math.clamp:(JII)I".into()) });
        assert_eq!(index.resolve_method("java/lang/Iterable", "stream", "()V"), ShimResolution::OwnerMissing);
    }

    #[test]
    fn signature_polymorphic_method_handles_match_any_descriptor() {
        let index = jdk_index();
        assert!(index.resolve_method("java/lang/invoke/MethodHandle", "invokeExact", "(Ljava/lang/String;)I").is_resolved());
        assert!(!index.resolve_method("java/lang/invoke/MethodHandle", "invokeWithArguments", "()V").is_resolved());
    }

    #[test]
    fn unindexed_supertypes_are_reported() {
        let mut index = MemberIndex::default();
        index.add_layer(ClassLayer::Minecraft, [class("net/minecraft/A", Some("com/missing/B"), &[], 0x0021, &[], &[])]);
        assert_eq!(index.resolve_method("net/minecraft/A", "x", "()V"),
            ShimResolution::SignatureBlind { layer: ClassLayer::Minecraft, missing_ancestor: Some("com/missing/B".into()), same_name: None });
    }

    #[test]
    fn loader_patched_classes_shadow_the_unpatched_game() {
        let mut index = MemberIndex::default();
        index.add_layer(ClassLayer::LoaderPatched, [class("net/minecraft/Item", Some("java/lang/Object"), &[], 0x0021, &[("getCapability", "()V", 0x0001)], &[])]);
        index.add_layer(ClassLayer::Minecraft, [class("net/minecraft/Item", Some("java/lang/Object"), &[], 0x0021, &[], &[])]);
        assert_eq!(index.resolve_method("net/minecraft/Item", "getCapability", "()V"),
            ShimResolution::Declared { layer: ClassLayer::LoaderPatched, access: 0x0001 });
        assert!(is_loader_patched_game_jar(Path::new("libraries/net/neoforged/neoforge/21.1.268/neoforge-21.1.268-server.jar")));
        assert!(is_loader_patched_game_jar(Path::new("forge-1.20.1-47.2.0-client.jar")));
        assert!(!is_loader_patched_game_jar(Path::new("neoforge-21.1.268-universal.jar")));
    }

    #[test]
    fn link_counts_and_table_agree() {
        let index = jdk_index();
        let link = |owner: &str, name: &str, desc: &str| ShimLink {
            kind: ShimKind::Method, owner: owner.into(), name: name.into(), descriptor: desc.into(),
            audit: "original-in-jmods", resolution: index.resolve_method(owner, name, desc),
        };
        let links = vec![
            link("java/util/ArrayList", "get", "(I)Ljava/lang/Object;"),
            link("java/util/ArrayList", "stream", "()Ljava/util/stream/Stream;"),
            link("java/lang/Math", "clamp", "(III)I"),
            link("java/lang/Missing", "x", "()V"),
        ];
        let counts = ShimLinkCounts::tally(&links, &index);
        assert_eq!(counts, ShimLinkCounts { total: 4, resolved: 2, resolved_inherited: 1, resolved_in_pack_mods: 0,
            signature_blind: 1, signature_blind_descriptor_mismatch: 1, signature_blind_incomplete_hierarchy: 0, owner_missing: 1 });
        let tsv = format_shim_links_tsv(&links, &index);
        assert_eq!(tsv.lines().count(), 5);
        assert!(tsv.contains("method\tjava/lang/Math\tclamp\t(III)I\toriginal-in-jmods\tsignature-blind\tjmods\t-\t-\t-\t-\tjava/lang/Math.clamp:(JII)I\n"));
        assert!(tsv.contains("\tinherited\tjmods\tjava/util/Collection\tjmods\t0x0001\t-\t-\n"));
    }
}
