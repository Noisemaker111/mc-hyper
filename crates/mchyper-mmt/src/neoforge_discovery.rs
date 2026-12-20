//! NeoForge server mod discovery, ported from FancyModLoader 4.0.x
//! (`ModDiscoverer`, `ModsFolderLocator`, `JarModsDotTomlModFileReader`,
//! `NestedLibraryModReader`, `JarInJarDependencyLocator`,
//! `UniqueModListBuilder`), JarJarSelector 0.4.1 and securejarhandler's
//! module naming. Selection follows the stock Java hash-set iteration order
//! wherever that order is deterministic. Where stock depends on identity
//! hashes (which parent copy supplies an identical nested jar) the first
//! copy in discovery order is used and differing bytes are reported.
//!
//! Third-party launcher services in the mods folder are reported, never run.
mod maven;
mod zip;

pub use maven::{ArtifactVersion, VersionRange};
use maven::{java_list_hash, java_string_hash};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::{Path, PathBuf},
};
use zip::Jar;

const MODS_TOML: &str = "META-INF/neoforge.mods.toml";
const MANIFEST: &str = "META-INF/MANIFEST.MF";
const JARJAR_METADATA: &str = "META-INF/jarjar/metadata.json";
/// `TransformerDiscovererConstants.SERVICES`.
const SERVICE_LAYER: [&str; 6] = [
    "cpw.mods.modlauncher.api.ITransformationService",
    "net.neoforged.neoforgespi.locating.IModFileCandidateLocator",
    "net.neoforged.neoforgespi.locating.IModFileReader",
    "net.neoforged.neoforgespi.locating.IDependencyLocator",
    "net.neoforged.neoforgespi.earlywindow.GraphicsBootstrapper",
    "net.neoforged.neoforgespi.earlywindow.ImmediateWindowProvider",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModFileType {
    Mod,
    Library,
    GameLibrary,
}

impl ModFileType {
    pub fn name(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::Library => "library",
            Self::GameLibrary => "gamelibrary",
        }
    }
}

/// One file stock FML would add to the game, root or nested.
#[derive(Clone, Debug)]
pub struct DiscoveredModFile {
    pub file_name: String,
    pub kind: ModFileType,
    pub mod_ids: Vec<String>,
    /// Declared mods with dependency and ordering edges.
    pub mods: Vec<crate::dep_graph::ModNode>,
    /// `UniqueModListBuilder.getModId`: first mod ID or module name.
    pub module_name: String,
    /// Root jar on disk, or `None` for a nested jar.
    pub path: Option<PathBuf>,
    /// Immediate containing file name for a nested jar.
    pub parent: Option<String>,
    /// Exact archive bytes of a nested jar.
    pub nested_bytes: Option<std::sync::Arc<Vec<u8>>>,
    /// Several parents supplied this nested entry with different bytes.
    pub ambiguous_copy: bool,
}

impl DiscoveredModFile {
    pub fn sha256(&self) -> Option<String> {
        self.nested_bytes.as_ref().map(|b| crate::sha256_hex(b))
    }
}

#[derive(Debug, Default)]
pub struct NeoForgeDiscovery {
    /// Root files in mods-folder order, then nested files in stock order.
    pub files: Vec<DiscoveredModFile>,
    /// Launcher-service jars, located before the mods folder and skipped.
    pub service_jars: Vec<PathBuf>,
    /// Mods-folder jars no reader accepted, with the reason.
    pub skipped: Vec<(PathBuf, String)>,
    /// Errors stock FML reports as loading issues.
    pub errors: Vec<String>,
    /// Warnings stock FML logs (duplicate identifications, source overrides).
    pub warnings: Vec<String>,
    /// Mods declared by the launcher's own files (NeoForge universal).
    pub game_mods: Vec<crate::dep_graph::ModNode>,
}

impl NeoForgeDiscovery {
    /// Write each selected nested jar to `dir/<sha256>.jar` and return every
    /// selected path in order. Existing digests are reused.
    pub fn materialize(&self, dir: &Path) -> io::Result<Vec<PathBuf>> {
        std::fs::create_dir_all(dir)?;
        let mut out = Vec::with_capacity(self.files.len());
        for file in &self.files {
            match (&file.path, &file.nested_bytes) {
                (Some(path), _) => out.push(path.clone()),
                (None, Some(bytes)) => {
                    let target = dir.join(format!("{}.jar", crate::sha256_hex(bytes)));
                    if !target.exists() {
                        let tmp = target.with_extension("partial");
                        std::fs::write(&tmp, bytes.as_slice())?;
                        std::fs::rename(&tmp, &target)?;
                    }
                    out.push(target);
                }
                (None, None) => {}
            }
        }
        Ok(out)
    }
}

/// One mod in stock construction order. FML constructs mods in parallel,
/// each after its `predecessors` finish; a failed predecessor skips it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderedMod {
    pub mod_id: String,
    /// File that declares the mod; `None` for launcher-supplied mods.
    pub file_name: Option<String>,
    pub predecessors: Vec<String>,
}

/// `config/fml.toml` `[dependencyOverrides]`: target -> (`+`/`-`, mod ID).
fn dependency_overrides(game_dir: &Path) -> Vec<(String, bool, String)> {
    let Ok(text) = std::fs::read_to_string(game_dir.join("config/fml.toml")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            inside = line == "[dependencyOverrides]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| inside) else {
            continue;
        };
        let target = key.trim().trim_matches('"').to_owned();
        for item in value.split(['[', ']', ',']) {
            let item = item.trim().trim_matches('"');
            if let Some(dep) = item.strip_prefix('+') {
                out.push((target.clone(), true, dep.to_owned()));
            } else if let Some(dep) = item.strip_prefix('-') {
                out.push((target.clone(), false, dep.to_owned()));
            }
        }
    }
    out
}

/// `ModSorter.sort`: ordering edges from `BEFORE`/`AFTER` declarations and
/// `+` dependency overrides, Kahn's algorithm with file order as priority.
/// Required dependencies without an ordering add no edge, as in stock.
pub fn construction_order(report: &NeoForgeDiscovery, game_dir: &Path) -> Result<Vec<OrderedMod>, String> {
    use crate::dep_graph::DepOrdering;
    let mut nodes: Vec<(&crate::dep_graph::ModNode, Option<&str>)> = Vec::new();
    let minecraft = crate::dep_graph::ModNode { mod_id: "minecraft".into(), ..Default::default() };
    nodes.push((&minecraft, None));
    nodes.extend(report.game_mods.iter().map(|m| (m, None)));
    for file in report.files.iter().filter(|f| f.kind == ModFileType::Mod) {
        nodes.extend(file.mods.iter().map(|m| (m, Some(file.file_name.as_str()))));
    }
    let index: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, (m, _))| (m.mod_id.as_str(), i)).collect();
    let mut edges: std::collections::BTreeSet<(usize, usize)> = Default::default();
    for (i, (node, _)) in nodes.iter().enumerate() {
        for dep in &node.deps {
            let Some(&j) = index.get(dep.target_id.as_str()) else { continue };
            if i == j {
                continue;
            }
            match dep.ordering {
                DepOrdering::Before => edges.insert((i, j)),
                DepOrdering::After => edges.insert((j, i)),
                DepOrdering::None => false,
            };
        }
    }
    for (target, add, dep) in dependency_overrides(game_dir) {
        if let (true, Some(&t), Some(&d)) = (add, index.get(target.as_str()), index.get(dep.as_str())) {
            edges.insert((d, t));
        }
    }
    let mut indegree = vec![0usize; nodes.len()];
    let mut predecessors = vec![Vec::new(); nodes.len()];
    let mut successors = vec![Vec::new(); nodes.len()];
    for &(from, to) in &edges {
        indegree[to] += 1;
        predecessors[to].push(nodes[from].0.mod_id.clone());
        successors[from].push(to);
    }
    let mut ready: std::collections::BinaryHeap<std::cmp::Reverse<usize>> =
        (0..nodes.len()).filter(|&i| indegree[i] == 0).map(std::cmp::Reverse).collect();
    let mut out = Vec::with_capacity(nodes.len());
    while let Some(std::cmp::Reverse(i)) = ready.pop() {
        out.push(OrderedMod {
            mod_id: nodes[i].0.mod_id.clone(),
            file_name: nodes[i].1.map(str::to_owned),
            predecessors: std::mem::take(&mut predecessors[i]),
        });
        for &next in &successors[i] {
            indegree[next] -= 1;
            if indegree[next] == 0 {
                ready.push(std::cmp::Reverse(next));
            }
        }
    }
    if out.len() != nodes.len() {
        let cycle: Vec<&str> = (0..nodes.len()).filter(|&i| indegree[i] > 0).map(|i| nodes[i].0.mod_id.as_str()).collect();
        return Err(format!("mod ordering cycle among {}", cycle.join(", ")));
    }
    Ok(out)
}

/// The NeoForge server install in `game_dir`: version and universal jar.
/// The launch script's argument file decides between several installs.
pub fn neoforge_server_install(game_dir: &Path) -> Option<(String, PathBuf)> {
    let base = game_dir.join("libraries/net/neoforged/neoforge");
    let mut versions: Vec<String> = std::fs::read_dir(&base)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    versions.sort();
    let scripted = ["run.bat", "run.sh"].iter().find_map(|script| {
        let text = std::fs::read_to_string(game_dir.join(script)).ok()?;
        let at = text.find("libraries/net/neoforged/neoforge/")? + "libraries/net/neoforged/neoforge/".len();
        let version: String = text[at..].chars().take_while(|c| *c != '/' && *c != '\\').collect();
        versions.contains(&version).then_some(version)
    });
    let version = match scripted {
        Some(v) => v,
        None if versions.len() == 1 => versions.pop()?,
        None => return None,
    };
    let universal = base.join(&version).join(format!("neoforge-{version}-universal.jar"));
    universal.is_file().then_some((version, universal))
}

/// Read only what discovery needs from one archive.
struct Candidate {
    file_name: String,
    path: Option<PathBuf>,
    parent: Option<String>,
    bytes: std::sync::Arc<Vec<u8>>,
    kind: ModFileType,
    mod_ids: Vec<String>,
    mods: Vec<crate::dep_graph::ModNode>,
    /// First mod's version, or the jar version for files without mods.
    version: ArtifactVersion,
    module_name: String,
    metadata: Option<Vec<u8>>,
    /// Supplied by the launcher itself (NeoForge universal); never output.
    game: bool,
    /// Several parents supplied this nested entry with different bytes.
    ambiguous: bool,
}

impl Candidate {
    /// `IModFile` identification used by `JarInJarDependencyLocator`.
    fn identification(&self) -> String {
        if self.mod_ids.is_empty() {
            format!("library:{}", self.module_name)
        } else {
            self.mod_ids.concat()
        }
    }
}

fn manifest_main(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut last: Option<String> = None;
    for line in text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
        if line.is_empty() {
            break;
        }
        if let Some(rest) = line.strip_prefix(' ') {
            if let Some(key) = &last
                && let Some(v) = out.get_mut(key)
            {
                let v: &mut String = v;
                v.push_str(rest);
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            out.entry(key.clone()).or_insert_with(|| v.strip_prefix(' ').unwrap_or(v).to_owned());
            last = Some(key);
        }
    }
    out
}

/// `module-info.class` module name.
fn module_info_name(class: &[u8]) -> Option<String> {
    let u2 = |at: usize| class.get(at..at + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as usize);
    let u4 = |at: usize| class.get(at..at + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize);
    if u4(0)? != 0xCAFE_BABE {
        return None;
    }
    let count = u2(8)?;
    let mut pool: Vec<(u8, usize)> = vec![(0, 0); count];
    let mut at = 10;
    let mut i = 1;
    while i < count {
        let tag = *class.get(at)?;
        pool[i] = (tag, at + 1);
        at += 1 + match tag {
            1 => 2 + u2(at + 1)?,
            3 | 4 | 9 | 10 | 11 | 12 | 17 | 18 => 4,
            5 | 6 => 8,
            7 | 8 | 16 | 19 | 20 => 2,
            15 => 3,
            _ => return None,
        };
        if matches!(tag, 5 | 6) {
            i += 1;
        }
        i += 1;
    }
    let utf8 = |idx: usize| -> Option<String> {
        let (tag, pos) = *pool.get(idx)?;
        (tag == 1).then(|| {
            let len = u2(pos).unwrap_or(0);
            String::from_utf8_lossy(class.get(pos + 2..pos + 2 + len).unwrap_or(&[])).into_owned()
        })
    };
    at += 6; // access, this, super
    let interfaces = u2(at)?;
    at += 2 + 2 * interfaces;
    for _ in 0..2 {
        let members = u2(at)?;
        at += 2;
        for _ in 0..members {
            let attrs = u2(at + 6)?;
            at += 8;
            for _ in 0..attrs {
                at += 6 + u4(at + 2)?;
            }
        }
    }
    let attrs = u2(at)?;
    at += 2;
    for _ in 0..attrs {
        let name = utf8(u2(at)?)?;
        let len = u4(at + 2)?;
        if name == "Module" {
            let (tag, pos) = *pool.get(u2(at + 6)?)?;
            return if tag == 19 { utf8(u2(pos)?) } else { None };
        }
        at += 6 + len;
    }
    None
}

const KEYWORDS: [&str; 50] = [
    "abstract", "continue", "for", "new", "switch", "assert", "default", "goto", "package",
    "synchronized", "boolean", "do", "if", "private", "this", "break", "double", "implements",
    "protected", "throw", "byte", "else", "import", "public", "throws", "case", "enum",
    "instanceof", "return", "transient", "catch", "extends", "int", "short", "try", "char",
    "final", "interface", "static", "void", "class", "finally", "long", "strictfp", "volatile",
    "const", "float", "native", "super", "while",
];

/// securejarhandler `cleanModuleName`.
fn clean_module_name(name: &str) -> String {
    let mut dotted = String::with_capacity(name.len());
    for c in name.chars() {
        let c = if c.is_ascii_alphanumeric() { c } else { '.' };
        if !(c == '.' && dotted.ends_with('.')) {
            dotted.push(c);
        }
    }
    let trimmed = dotted.strip_prefix('.').unwrap_or(&dotted);
    let trimmed = trimmed.strip_suffix('.').unwrap_or(trimmed);
    trimmed
        .split('.')
        .map(|part| {
            if part.starts_with(|c: char| c.is_ascii_digit()) || KEYWORDS.contains(&part) {
                format!("_{part}")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// securejarhandler fallback file-name module naming.
fn file_module_name(file_name: &str) -> String {
    let stem = match file_name.rfind('.') {
        Some(i) if i > 0 => &file_name[..i],
        _ => file_name,
    };
    // DASH_VERSION `-([.\d]+)`; replaceAll removes every match.
    let b = stem.as_bytes();
    let mut out = String::with_capacity(stem.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'-' && b.get(i + 1).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
            i += 1;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            continue;
        }
        let ch = stem[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    clean_module_name(&out)
}

fn read_candidate(
    bytes: std::sync::Arc<Vec<u8>>,
    file_name: String,
    path: Option<PathBuf>,
    parent: Option<String>,
) -> Result<Option<Candidate>, String> {
    let jar = Jar::open(&bytes)?;
    let manifest = match jar.read(MANIFEST)? {
        Some(m) => manifest_main(&String::from_utf8_lossy(&m)),
        None => HashMap::new(),
    };
    let jar_version = manifest
        .get("implementation-version")
        .cloned()
        .unwrap_or_else(|| "0.0NONE".to_owned());
    let declared = match manifest.get("fmlmodtype").map(String::as_str) {
        None => None,
        Some("MOD") => Some(ModFileType::Mod),
        Some("LIBRARY") => Some(ModFileType::Library),
        Some("GAMELIBRARY") => Some(ModFileType::GameLibrary),
        Some(other) => return Err(format!("unknown FMLModType {other}")),
    };
    let toml = jar.read(MODS_TOML)?;
    let kind = match (&toml, declared, &parent) {
        (Some(_), t, _) => t.unwrap_or(ModFileType::Mod),
        (None, Some(t), _) => t,
        (None, None, Some(_)) => ModFileType::Library,
        (None, None, None) => return Ok(None),
    };
    let (mods, version) = match &toml {
        Some(text) => {
            let mods = crate::dep_graph::parse_mods_toml(&String::from_utf8_lossy(text));
            let version = mods.first().map(|m| m.version.replace("${file.jarVersion}", &jar_version));
            (mods, version.filter(|v| !v.is_empty()).unwrap_or_else(|| "1".to_owned()))
        }
        None => (Vec::new(), jar_version),
    };
    let mod_ids: Vec<String> = mods.iter().map(|m| m.mod_id.clone()).collect();
    let module_name = match mod_ids.first() {
        Some(id) => id.clone(),
        None => match jar.read("module-info.class")? {
            Some(class) => module_info_name(&class).ok_or("unreadable module-info.class")?,
            None => manifest
                .get("automatic-module-name")
                .cloned()
                .unwrap_or_else(|| file_module_name(&file_name)),
        },
    };
    let metadata = jar.read(JARJAR_METADATA)?;
    Ok(Some(Candidate {
        file_name,
        path,
        parent,
        kind,
        mod_ids,
        mods,
        version: ArtifactVersion::parse(&version),
        module_name,
        metadata,
        bytes,
        game: false,
        ambiguous: false,
    }))
}

fn provides_service_layer(bytes: &[u8]) -> bool {
    let Ok(jar) = Jar::open(bytes) else { return false };
    SERVICE_LAYER.iter().any(|service| {
        jar.read(&format!("META-INF/services/{service}"))
            .ok()
            .flatten()
            .is_some_and(|text| {
                String::from_utf8_lossy(&text).lines().any(|line| {
                    let line = line.split('#').next().unwrap_or("").trim();
                    !line.is_empty()
                })
            })
    })
}

/// Java `HashMap`/`HashSet` iteration order of distinct keys inserted in
/// `items` order into a table that starts at `initial` buckets.
fn java_hash_order<T>(items: Vec<(i32, T)>, initial: usize) -> Vec<T> {
    let mut cap = initial.max(1).next_power_of_two();
    for n in 1..=items.len() {
        if n > cap * 3 / 4 {
            cap *= 2;
        }
    }
    let mut keyed: Vec<(usize, usize, T)> = items
        .into_iter()
        .enumerate()
        .map(|(i, (h, t))| ((((h as u32) ^ ((h as u32) >> 16)) as usize) & (cap - 1), i, t))
        .collect();
    keyed.sort_by_key(|(bucket, i, _)| (*bucket, *i));
    keyed.into_iter().map(|(_, _, t)| t).collect()
}

/// `ContainedJarMetadata` with Java equality and hash.
#[derive(Clone, Debug)]
struct Contained {
    group: String,
    artifact: String,
    range: VersionRange,
    version: ArtifactVersion,
    path: String,
    obfuscated: bool,
}

impl PartialEq for Contained {
    fn eq(&self, o: &Self) -> bool {
        self.group == o.group
            && self.artifact == o.artifact
            && self.range == o.range
            && self.version == o.version
            && self.path == o.path
            && self.obfuscated == o.obfuscated
    }
}

impl Contained {
    fn id_hash(&self) -> i32 {
        java_list_hash([java_string_hash(&self.group), java_string_hash(&self.artifact)])
    }
    fn java_hash(&self) -> i32 {
        let version = java_list_hash([self.range.java_hash(), self.version.java_hash()]);
        java_list_hash([
            self.id_hash(),
            version,
            java_string_hash(&self.path),
            if self.obfuscated { 1231 } else { 1237 },
        ])
    }
}

/// `MetadataIOHandler.fromStream`: any parse failure yields no metadata.
fn parse_metadata(bytes: &[u8]) -> Option<Vec<Contained>> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let mut out = Vec::new();
    for jar in value.get("jars")?.as_array()? {
        let s = |v: Option<&serde_json::Value>| v.and_then(serde_json::Value::as_str).map(str::to_owned);
        let id = jar.get("identifier")?;
        let version = jar.get("version")?;
        out.push(Contained {
            group: s(id.get("group"))?,
            artifact: s(id.get("artifact"))?,
            range: VersionRange::parse(&s(version.get("range"))?).ok()?,
            version: ArtifactVersion::parse(&s(version.get("artifactVersion"))?),
            path: s(jar.get("path"))?,
            obfuscated: jar.get("isObfuscated").and_then(serde_json::Value::as_bool).unwrap_or(false),
        });
    }
    Some(out)
}

/// `UniqueModListBuilder`: newest file per module name, stable on ties.
fn unique(files: Vec<Candidate>, errors: &mut Vec<String>) -> Vec<Candidate> {
    let mut groups: Vec<(String, Vec<Candidate>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for file in files {
        match index.get(&file.module_name) {
            Some(&i) => groups[i].1.push(file),
            None => {
                index.insert(file.module_name.clone(), groups.len());
                groups.push((file.module_name.clone(), vec![file]));
            }
        }
    }
    let keyed = groups.into_iter().map(|(k, v)| (java_string_hash(&k), v)).collect();
    let mut out = Vec::new();
    for mut group in java_hash_order(keyed, 16) {
        group.sort_by(|a, b| b.version.cmp(&a.version));
        out.push(group.swap_remove(0));
    }
    let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for file in &out {
        for id in &file.mod_ids {
            owners.entry(id).or_default().push(&file.file_name);
        }
    }
    for (id, files) in owners.iter().filter(|(_, f)| f.len() > 1) {
        errors.push(format!("duplicate mod {id}: {}", files.join(", ")));
    }
    out
}

/// Stock NeoForge discovery for one server folder's `mods` directory.
/// `game_jars` are the launcher's own mod files (the NeoForge universal jar),
/// read as discovery sources but never returned. `game_mod_ids` are IDs the
/// launcher supplies without a readable jar (`minecraft`).
pub fn discover_neoforge_mods(
    mods_dir: &Path,
    game_jars: &[PathBuf],
    game_mod_ids: &[&str],
) -> io::Result<NeoForgeDiscovery> {
    let mut report = NeoForgeDiscovery::default();
    let mut paths: Vec<PathBuf> = Vec::new();
    match std::fs::read_dir(mods_dir) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(report),
        Err(err) => return Err(err),
        Ok(dir) => {
            for entry in dir {
                paths.push(entry?.path());
            }
        }
    }
    // ModDirTransformerDiscoverer: case-sensitive `.jar`, non-empty files.
    let mut located = Vec::new();
    for path in &paths {
        if path.to_string_lossy().ends_with(".jar")
            && std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
            && provides_service_layer(&std::fs::read(path)?)
        {
            located.push(path.clone());
        }
    }
    let lower = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut jars: Vec<PathBuf> = paths.into_iter().filter(|p| lower(p).ends_with(".jar")).collect();
    jars.sort_by_key(lower);
    let mut roots = Vec::new();
    for path in game_jars {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let bytes = std::sync::Arc::new(std::fs::read(path)?);
        match read_candidate(bytes, name, Some(path.clone()), None) {
            Ok(Some(mut c)) => {
                c.game = true;
                roots.push(c);
            }
            Ok(None) => report.errors.push(format!("{}: no NeoForge mod metadata", path.display())),
            Err(err) => report.errors.push(format!("{}: {err}", path.display())),
        }
    }
    for path in jars {
        if located.contains(&path) {
            report.service_jars.push(path);
            continue;
        }
        if !std::fs::metadata(&path).is_ok_and(|m| m.is_file()) {
            report.skipped.push((path, "not a regular file".into()));
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let bytes = std::sync::Arc::new(std::fs::read(&path)?);
        match read_candidate(bytes, name, Some(path.clone()), None) {
            Ok(Some(c)) => roots.push(c),
            Ok(None) => report.skipped.push((path, "no NeoForge mod metadata".into())),
            Err(err) => report.errors.push(format!("{}: {err}", path.display())),
        }
    }
    let root_order: HashMap<String, usize> =
        roots.iter().enumerate().map(|(i, c)| (c.file_name.clone(), i)).collect();
    let roots = unique(roots, &mut report.errors);
    let nested = select_nested(&roots, game_mod_ids, &mut report);
    let mut all: Vec<Candidate> = roots;
    all.extend(nested);
    let all = unique(all, &mut report.errors);
    report.game_mods = all.iter().filter(|c| c.game).flat_map(|c| c.mods.clone()).collect();
    let (mut root_files, nested_files): (Vec<_>, Vec<_>) =
        all.into_iter().filter(|c| !c.game).partition(|c| c.path.is_some());
    root_files.sort_by_key(|c| root_order.get(&c.file_name).copied().unwrap_or(usize::MAX));
    for c in root_files.into_iter().chain(nested_files) {
        report.files.push(DiscoveredModFile {
            file_name: c.file_name,
            kind: c.kind,
            mod_ids: c.mod_ids,
            mods: c.mods,
            module_name: c.module_name,
            nested_bytes: c.path.is_none().then_some(c.bytes),
            path: c.path,
            parent: c.parent,
            ambiguous_copy: c.ambiguous,
        });
    }
    Ok(report)
}

/// `JarSelector.detectAndSelect` with `JarInJarDependencyLocator` callbacks.
fn select_nested(roots: &[Candidate], game_mod_ids: &[&str], report: &mut NeoForgeDiscovery) -> Vec<Candidate> {
    // Detection: every contained jar of every source, breadth first.
    struct Source {
        bytes: std::sync::Arc<Vec<u8>>,
        file_name: String,
        metadata: Option<Vec<u8>>,
    }
    let mut keys: Vec<(Contained, Vec<usize>)> = Vec::new();
    let mut sources: Vec<Source> = roots
        .iter()
        .map(|c| Source { bytes: c.bytes.clone(), file_name: c.file_name.clone(), metadata: c.metadata.clone() })
        .collect();
    let mut queue: std::collections::VecDeque<usize> = (0..sources.len()).collect();
    while let Some(si) = queue.pop_front() {
        let Some(metadata) = sources[si].metadata.as_deref().and_then(parse_metadata) else {
            continue;
        };
        let parent_bytes = sources[si].bytes.clone();
        let parent = Jar::open(&parent_bytes);
        for contained in metadata {
            let child = match parent.as_ref().map_err(Clone::clone).and_then(|jar| jar.read(&contained.path)) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => {
                    report.errors.push(format!("{} lists missing {}", sources[si].file_name, contained.path));
                    continue;
                }
                Err(err) => {
                    report.errors.push(format!("{}: {err}", sources[si].file_name));
                    continue;
                }
            };
            let child_meta = Jar::open(&child).ok().and_then(|j| j.read(JARJAR_METADATA).ok().flatten());
            let child_index = sources.len();
            sources.push(Source {
                bytes: std::sync::Arc::new(child),
                file_name: contained.path.rsplit('/').next().unwrap_or(&contained.path).to_owned(),
                metadata: child_meta,
            });
            queue.push_back(child_index);
            match keys.iter_mut().find(|(k, _)| *k == contained) {
                Some((_, owners)) => owners.push(si),
                None => keys.push((contained, vec![si])),
            }
        }
    }
    // HashMultimap key order (Maps.capacity(12) = 16 buckets).
    let ordered: Vec<usize> = java_hash_order(
        keys.iter().enumerate().map(|(i, (k, _))| (k.java_hash(), i)).collect(),
        16,
    );
    // jarsByIdentifier: per-identifier sets of 4 buckets, filled in key order.
    let mut by_id: Vec<((String, String), Vec<usize>)> = Vec::new();
    for &k in &ordered {
        let id = (keys[k].0.group.clone(), keys[k].0.artifact.clone());
        match by_id.iter_mut().find(|(i, _)| *i == id) {
            Some((_, v)) => v.push(k),
            None => by_id.push((id, vec![k])),
        }
    }
    type Selection = (Vec<usize>, Option<usize>);
    let mut results: Vec<(i32, Selection)> = Vec::new();
    for (_, members) in by_id {
        let set = java_hash_order(members.iter().map(|&k| (keys[k].0.java_hash(), k)).collect(), 4);
        let selected = if set.len() <= 1 {
            set.first().copied()
        } else {
            let range = set
                .iter()
                .map(|&k| keys[k].0.range.clone())
                .reduce(|a, b| a.restrict(&b));
            match range {
                Some(r) if r.recommended.is_none() && r.has_restrictions() => {
                    set.iter().copied().find(|&k| r.contains(&keys[k].0.version))
                }
                _ => None,
            }
        };
        let candidates_hash = set.iter().fold(0i32, |h, &k| h.wrapping_add(keys[k].0.java_hash()));
        let hash = java_list_hash([
            keys[set[0]].0.id_hash(),
            candidates_hash,
            selected.map_or(0, |k| keys[k].0.java_hash()),
        ]);
        results.push((hash, (set, selected)));
    }
    let results = java_hash_order(results, 16);
    let failed: Vec<String> = results
        .iter()
        .filter(|(_, sel)| sel.is_none())
        .map(|(set, _)| format!("{}:{}", keys[set[0]].0.group, keys[set[0]].0.artifact))
        .collect();
    if !failed.is_empty() {
        report.errors.push(format!("Failed to select jars for {}", failed.join(", ")));
        return Vec::new();
    }
    // Produce each selected jar from its first detected parent.
    let mut selected = Vec::new();
    for (_, sel) in results {
        let k = sel.unwrap_or_default();
        let (contained, owners) = &keys[k];
        let owner = &sources[owners[0]];
        let Ok(Some(bytes)) = Jar::open(&owner.bytes).and_then(|j| j.read(&contained.path)) else {
            continue;
        };
        let differs = owners[1..].iter().any(|&o| {
            Jar::open(&sources[o].bytes)
                .and_then(|j| j.read(&contained.path))
                .ok()
                .flatten()
                .is_some_and(|b| b != bytes)
        });
        let name = contained.path.rsplit('/').next().unwrap_or(&contained.path).to_owned();
        match read_candidate(std::sync::Arc::new(bytes), name, None, Some(owner.file_name.clone())) {
            Ok(Some(mut c)) => {
                c.ambiguous = differs;
                selected.push(c);
            }
            Ok(None) => {}
            Err(err) => report.errors.push(format!("{} in {}: {err}", contained.path, owner.file_name)),
        }
    }
    // selectedJarsByIdentification: first wins; then drop root identifications.
    let mut by_ident: Vec<(String, Candidate)> = Vec::new();
    for c in selected {
        let ident = c.identification();
        if by_ident.iter().any(|(i, _)| *i == ident) {
            report.warnings.push(format!("two dependency jars share identification {ident}; dropped {}", c.file_name));
        } else {
            by_ident.push((ident, c));
        }
    }
    let root_idents: Vec<String> = game_mod_ids
        .iter()
        .map(|s| (*s).to_owned())
        .chain(roots.iter().map(Candidate::identification))
        .collect();
    by_ident.retain(|(ident, c)| {
        let keep = !root_idents.contains(ident);
        if !keep {
            report.warnings.push(format!("dependency {} was passed in as source: {ident}", c.file_name));
        }
        keep
    });
    java_hash_order(by_ident.into_iter().map(|(i, c)| (java_string_hash(&i), c)).collect(), 16)
}

#[cfg(test)]
mod tests;
