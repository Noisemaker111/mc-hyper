//! Pure-Rust Mixin config (`*.mixins.json`) parsing and `@Mixin`
//! source weaving with fail-closed conflict detection. Matching is
//! purely structural over annotation/target names: no mod or game
//! names are inspected.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::Deserialize;

/// Parsed `*.mixins.json` config.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct MixinConfig {
    #[serde(default)]
    pub package: String,
    #[serde(default, rename = "compatibilityLevel")]
    pub compatibility_level: Option<String>,
    #[serde(default)]
    pub mixins: Vec<String>,
    #[serde(default)]
    pub server: Vec<String>,
    #[serde(default)]
    pub client: Vec<String>,
}

impl MixinConfig {
    /// Total mixin class entries across common, server, and client lists.
    pub fn entry_count(&self) -> usize {
        self.mixins.len() + self.server.len() + self.client.len()
    }
}

/// Mixin config parse failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MixinError {
    Json(String),
}

impl fmt::Display for MixinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(msg) => write!(f, "invalid mixins.json: {msg}"),
        }
    }
}

impl std::error::Error for MixinError {}

/// Parses a real Sponge/Fabric/NeoForge `*.mixins.json` document.
/// Unknown keys (`required`, `minVersion`, `refmap`, ...) are ignored
/// and absent lists default to empty.
pub fn parse_mixin_config_json(text: &str) -> Result<MixinConfig, MixinError> {
    serde_json::from_str(text).map_err(|e| MixinError::Json(e.to_string()))
}

/// Injection point of an `@Inject` hook.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum InjectPoint {
    Head,
    Tail,
    Return,
    Invoke(String),
}

impl InjectPoint {
    /// Stable discriminant label for deterministic ordering/debugging.
    pub fn label(&self) -> &str {
        match self {
            Self::Head => "HEAD",
            Self::Tail => "TAIL",
            Self::Return => "RETURN",
            Self::Invoke(_) => "INVOKE",
        }
    }
}

/// Kind of a single mixin hook.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MixinKind {
    Inject(InjectPoint),
    Redirect { target_invoke: String },
    Overwrite,
}

/// One extracted `@Mixin` hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixinHook {
    pub mod_id: String,
    pub mixin_class: String,
    pub target_class: String,
    pub target_method: String,
    pub kind: MixinKind,
    pub priority: i32,
    pub cancellable: bool,
}

/// Fail-closed weaver conflict naming both conflicting mods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixinConflict {
    pub first_mod_id: String,
    pub second_mod_id: String,
    pub target_class: String,
    pub target_method: String,
    pub target_invoke: Option<String>,
    pub reason: String,
}

impl fmt::Display for MixinConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "mixin conflict on {}.{}: {} vs {} ({})",
            self.target_class,
            self.target_method,
            self.first_mod_id,
            self.second_mod_id,
            self.reason
        )
    }
}

impl std::error::Error for MixinConflict {}

/// Hooks grouped by one `(target_class, target_method)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixinGroup {
    pub target_class: String,
    pub target_method: String,
    pub hooks: Vec<MixinHook>,
}

/// Deterministic weave plan: groups sorted by target, hooks inside a
/// group sorted by `(priority, mod_id, mixin_class)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MixinWeavePlan {
    pub groups: Vec<MixinGroup>,
    /// All hooks flattened in the same deterministic group order.
    pub ordered: Vec<MixinHook>,
}

/// Short alias matching the weaver's fluent `weave` naming.
pub type WeavePlan = MixinWeavePlan;

/// Result of weaving with performance-Mixin suppression applied:
/// the surviving weave plan, the suppressed Mixin class names
/// (deduplicated, sorted), and how many hooks actually wove.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeavedWithSuppressions {
    pub plan: WeavePlan,
    pub suppressed_hooks: Vec<String>,
    pub woven_hooks: usize,
}

impl MixinWeavePlan {
    pub fn len(&self) -> usize {
        self.ordered.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ordered.is_empty()
    }

    /// Hooks (in weave order) for one target method, if any.
    pub fn hooks_for(&self, target_class: &str, target_method: &str) -> &[MixinHook] {
        self.groups
            .iter()
            .find(|g| g.target_class == target_class && g.target_method == target_method)
            .map_or(&[], |g| &g.hooks)
    }
}

fn kind_rank(kind: &MixinKind) -> u8 {
    match kind {
        MixinKind::Inject(_) => 0,
        MixinKind::Redirect { .. } => 1,
        MixinKind::Overwrite => 2,
    }
}

/// Exact or dot-boundary suffix match between a hook's Mixin class
/// and one suppressed entry, in either direction (fully-qualified
/// vs simple class name).
fn class_matches_suppression(mixin_class: &str, suppressed: &str) -> bool {
    if mixin_class == suppressed {
        return true;
    }
    let suffix_of = |longer: &str, shorter: &str| {
        !shorter.is_empty()
            && longer.len() > shorter.len()
            && longer.ends_with(shorter)
            && longer.as_bytes()[longer.len() - shorter.len() - 1] == b'.'
    };
    suffix_of(mixin_class, suppressed) || suffix_of(suppressed, mixin_class)
}

fn kind_sort_key(kind: &MixinKind) -> (&str, &str) {
    match kind {
        MixinKind::Inject(InjectPoint::Invoke(target)) => ("INVOKE", target.as_str()),
        MixinKind::Inject(point) => (point.label(), ""),
        MixinKind::Redirect { target_invoke } => ("REDIRECT", target_invoke.as_str()),
        MixinKind::Overwrite => ("OVERWRITE", ""),
    }
}

/// Registers mixin hooks and builds a deterministic weave plan,
/// failing closed on conflicting redirects/overwrites.
#[derive(Debug, Clone, Default)]
pub struct MixinWeaver {
    hooks: Vec<MixinHook>,
}

impl MixinWeaver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, hook: MixinHook) {
        self.hooks.push(hook);
    }

    pub fn len(&self) -> usize {
        self.hooks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hooks.is_empty()
    }

    /// Alias for [`MixinWeaver::build_plan`]: weave every registered
    /// hook with fail-closed conflict detection.
    #[allow(clippy::result_large_err)] // conflict carries both mod ids by design
    pub fn weave(&self) -> Result<MixinWeavePlan, MixinConflict> {
        self.build_plan()
    }

    /// Weave after removing every hook whose Mixin class/entry
    /// matches `suppressed_entries` (exact match, or a dot-boundary
    /// suffix match in either direction, so a fully-qualified entry
    /// suppresses a simple class name and vice versa). Filtering
    /// happens BEFORE `@Redirect`/`@Overwrite` conflict detection,
    /// so suppressing a conflicting performance `@Overwrite` lets
    /// the surviving hooks weave cleanly. The registered hooks are
    /// not mutated.
    #[allow(clippy::result_large_err)] // conflict carries both mod ids by design
    pub fn weave_with_suppressions(
        &self,
        suppressed_entries: &BTreeSet<String>,
    ) -> Result<WeavedWithSuppressions, MixinConflict> {
        let mut suppressed_hooks: BTreeSet<String> = BTreeSet::new();
        let mut filtered = MixinWeaver::new();
        for hook in &self.hooks {
            if suppressed_entries
                .iter()
                .any(|entry| class_matches_suppression(&hook.mixin_class, entry))
            {
                suppressed_hooks.insert(hook.mixin_class.clone());
            } else {
                filtered.register(hook.clone());
            }
        }
        let plan = filtered.build_plan()?;
        let woven_hooks = plan.len();
        Ok(WeavedWithSuppressions {
            plan,
            suppressed_hooks: suppressed_hooks.into_iter().collect(),
            woven_hooks,
        })
    }

    #[allow(clippy::result_large_err)] // conflict carries both mod ids by design
    pub fn build_plan(&self) -> Result<MixinWeavePlan, MixinConflict> {
        let mut sorted: Vec<MixinHook> = self.hooks.clone();
        sorted.sort_by(|a, b| {
            (a.target_class.as_str(), a.target_method.as_str())
                .cmp(&(b.target_class.as_str(), b.target_method.as_str()))
                .then_with(|| a.priority.cmp(&b.priority))
                .then_with(|| a.mod_id.cmp(&b.mod_id))
                .then_with(|| a.mixin_class.cmp(&b.mixin_class))
                .then_with(|| kind_rank(&a.kind).cmp(&kind_rank(&b.kind)))
                .then_with(|| kind_sort_key(&a.kind).cmp(&kind_sort_key(&b.kind)))
                .then_with(|| a.cancellable.cmp(&b.cancellable))
        });

        // Fail-closed conflict detection over deterministic groups.
        let mut redirects: BTreeMap<(&str, &str, &str), &MixinHook> = BTreeMap::new();
        let mut overwrites: BTreeMap<(&str, &str), &MixinHook> = BTreeMap::new();
        for hook in &sorted {
            match &hook.kind {
                MixinKind::Redirect { target_invoke } => {
                    let key = (
                        hook.target_class.as_str(),
                        hook.target_method.as_str(),
                        target_invoke.as_str(),
                    );
                    if let Some(prev) = redirects.get(&key)
                        && prev.mod_id != hook.mod_id
                    {
                        return Err(MixinConflict {
                            first_mod_id: prev.mod_id.clone(),
                            second_mod_id: hook.mod_id.clone(),
                            target_class: hook.target_class.clone(),
                            target_method: hook.target_method.clone(),
                            target_invoke: Some(target_invoke.clone()),
                            reason: "conflicting @Redirect hooks".to_string(),
                        });
                    }
                    redirects.entry(key).or_insert(hook);
                }
                MixinKind::Overwrite => {
                    let key = (hook.target_class.as_str(), hook.target_method.as_str());
                    if let Some(prev) = overwrites.get(&key)
                        && prev.mod_id != hook.mod_id
                    {
                        return Err(MixinConflict {
                            first_mod_id: prev.mod_id.clone(),
                            second_mod_id: hook.mod_id.clone(),
                            target_class: hook.target_class.clone(),
                            target_method: hook.target_method.clone(),
                            target_invoke: None,
                            reason: "conflicting @Overwrite hooks".to_string(),
                        });
                    }
                    overwrites.entry(key).or_insert(hook);
                }
                MixinKind::Inject(_) => {}
            }
        }

        let mut groups: Vec<MixinGroup> = Vec::new();
        for hook in &sorted {
            match groups.last_mut() {
                Some(group)
                    if group.target_class == hook.target_class
                        && group.target_method == hook.target_method =>
                {
                    group.hooks.push(hook.clone());
                }
                _ => groups.push(MixinGroup {
                    target_class: hook.target_class.clone(),
                    target_method: hook.target_method.clone(),
                    hooks: vec![hook.clone()],
                }),
            }
        }
        Ok(MixinWeavePlan {
            groups,
            ordered: sorted,
        })
    }
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$'
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// Byte offsets of `@name` annotations with an identifier boundary.
fn annotation_positions(src: &str, name: &str) -> Vec<usize> {
    let bytes = src.as_bytes();
    let needle = format!("@{name}");
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = src[from..].find(&needle) {
        let at = from + rel;
        let after = at + needle.len();
        if after >= bytes.len() || !is_ident(bytes[after]) {
            out.push(at);
        }
        from = at + needle.len();
    }
    out
}

/// End offset (exclusive) of the balanced parens starting at `open`,
/// honoring quoted strings, or `src.len()` if unbalanced.
fn balanced_end(src: &str, open: usize) -> usize {
    let bytes = src.as_bytes();
    let mut depth: i32 = 0;
    let mut in_str = false;
    let mut escaped = false;
    let mut i = open;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return i + 1;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    src.len()
}

/// Full text of the annotation at `at` (including args), plus its end.
fn annotation_span<'a>(src: &'a str, at: usize, name: &str) -> (&'a str, usize) {
    let after_name = at + 1 + name.len();
    let mut i = after_name;
    let bytes = src.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'(' {
        let end = balanced_end(src, i);
        (&src[at..end], end)
    } else {
        (&src[at..after_name], after_name)
    }
}

fn first_quoted(text: &str) -> Option<String> {
    let start = text.find('"')? + 1;
    let rest = &text[start..];
    let mut out = String::new();
    let mut escaped = false;
    for ch in rest.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

/// String value after `key` (e.g. `method`), skipping `=`/space.
fn quoted_after_key(text: &str, key: &str) -> Option<String> {
    let pos = text.find(key)?;
    first_quoted(&text[pos + key.len()..])
}

fn int_after_key(text: &str, key: &str) -> Option<i32> {
    let pos = text.find(key)?;
    let rest = text[pos + key.len()..].trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

/// Target class from a `@Mixin(...)` annotation: `Foo.class`,
/// `value = Foo.class`, or a quoted internal name.
fn mixin_target(annotation: &str) -> String {
    let open = annotation.find('(');
    let close = annotation.rfind(')');
    let (open, close) = match (open, close) {
        (Some(o), Some(c)) if c > o => (o, c),
        _ => return String::new(),
    };
    let inner = &annotation[open + 1..close];
    let mut expr = inner.trim();
    if let Some(eq) = expr.find('=') {
        // `value = Foo.class, priority = ...` (only when LHS is a name).
        let lhs = expr[..eq].trim();
        if !lhs.is_empty() && lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            expr = expr[eq + 1..].trim();
        }
    }
    if let Some(comma) = expr.find(',') {
        expr = expr[..comma].trim();
    }
    if let Some(quoted) = first_quoted(expr) {
        return quoted;
    }
    expr.strip_suffix(".class")
        .unwrap_or(expr)
        .trim()
        .to_string()
}

/// Declared type name (`class`/`interface`/`enum`/`record` follower,
/// not a `.class` literal).
fn declared_type_name(src: &str) -> String {
    let bytes = src.as_bytes();
    for keyword in ["class", "interface", "enum", "record"] {
        let mut from = 0usize;
        while let Some(rel) = src[from..].find(keyword) {
            let pos = from + rel;
            let after = pos + keyword.len();
            let before_ok = pos == 0 || !(is_ident(bytes[pos - 1]) || bytes[pos - 1] == b'.');
            let after_ok = after < bytes.len() && bytes[after].is_ascii_whitespace();
            if before_ok && after_ok {
                let rest = src[after..].trim_start();
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
                    .collect();
                if !name.is_empty() {
                    return name;
                }
            }
            from = pos + keyword.len();
        }
    }
    String::new()
}

/// Name of the next method declaration at/after `from`: the identifier
/// immediately preceding the next `(` that is not a keyword.
fn next_method_name(src: &str, from: usize) -> String {
    let bytes = src.as_bytes();
    let mut i = from;
    let mut last_ident: Option<(usize, usize)> = None;
    while i < bytes.len() {
        if is_ident_start(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_ident(bytes[i]) {
                i += 1;
            }
            last_ident = Some((start, i));
            continue;
        }
        if bytes[i] == b'('
            && let Some((start, end)) = last_ident
        {
            let ident = &src[start..end];
            if !matches!(
                ident,
                "if" | "for" | "while" | "switch" | "catch" | "return" | "new" | "synchronized"
            ) && bytes[start.saturating_sub(1)] != b'@'
            {
                return ident.to_string();
            }
            last_ident = None;
        }
        if matches!(bytes[i], b';' | b'{' | b'}') {
            last_ident = None;
        }
        i += 1;
    }
    String::new()
}

fn inject_point(annotation: &str) -> InjectPoint {
    let Some(at_pos) = annotation.find("@At") else {
        return InjectPoint::Head;
    };
    let at_text = &annotation[at_pos..];
    let target = quoted_after_key(at_text, "target");
    let value = quoted_after_key(at_text, "value").or_else(|| first_quoted(at_text));
    let point_str = value.as_deref().unwrap_or("");
    // `@At(target = "...")` with no value: the Invoke target itself.
    let invoke_target = target.clone().unwrap_or_else(|| point_str.to_string());
    match point_str.to_ascii_uppercase().as_str() {
        "TAIL" => InjectPoint::Tail,
        "RETURN" => InjectPoint::Return,
        "INVOKE" | "INVOKE_ASSIGN" | "INVOKE_STRING" => InjectPoint::Invoke(invoke_target),
        _ if point_str == invoke_target && target.is_some() => InjectPoint::Invoke(invoke_target),
        _ => InjectPoint::Head,
    }
}

fn method_name_of(annotation: &str, src: &str, end: usize) -> String {
    if let Some(raw) = quoted_after_key(annotation, "method") {
        let name = raw.split('(').next().unwrap_or(&raw).trim();
        if !name.is_empty() && !name.contains('/') {
            return name.to_string();
        }
        // `method = "a/b/C.m(L...;)V"`-style: last segment before '('.
        let before_paren = raw.split('(').next().unwrap_or(&raw);
        if let Some(seg) = before_paren.rsplit(['.', '/']).next()
            && !seg.is_empty()
        {
            return seg.to_string();
        }
    }
    next_method_name(src, end)
}

/// Extracts `@Mixin(Target.class)` + `@Inject`/`@Redirect`/`@Overwrite`
/// hooks from `.java` source, in source order.
pub fn parse_java_mixins(mod_id: &str, src: &str) -> Vec<MixinHook> {
    let mixin_positions = annotation_positions(src, "Mixin");
    let (target_class, priority) = match mixin_positions.first() {
        Some(&at) => {
            let (text, _) = annotation_span(src, at, "Mixin");
            (
                mixin_target(text),
                int_after_key(text, "priority").unwrap_or(1000),
            )
        }
        None => return Vec::new(),
    };
    if target_class.is_empty() {
        return Vec::new();
    }
    let mixin_class = declared_type_name(src);

    let mut found: Vec<(usize, MixinHook)> = Vec::new();
    for at in annotation_positions(src, "Inject") {
        let (text, end) = annotation_span(src, at, "Inject");
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        found.push((
            at,
            MixinHook {
                mod_id: mod_id.to_string(),
                mixin_class: mixin_class.clone(),
                target_class: target_class.clone(),
                target_method: method_name_of(text, src, end),
                kind: MixinKind::Inject(inject_point(text)),
                priority,
                cancellable: compact.contains("cancellable=true")
                    || compact.contains("cancellable=\"true\""),
            },
        ));
    }
    for at in annotation_positions(src, "Redirect") {
        let (text, end) = annotation_span(src, at, "Redirect");
        let target_invoke = quoted_after_key(text, "target")
            .or_else(|| quoted_after_key(text, "method"))
            .unwrap_or_default();
        found.push((
            at,
            MixinHook {
                mod_id: mod_id.to_string(),
                mixin_class: mixin_class.clone(),
                target_class: target_class.clone(),
                target_method: method_name_of(text, src, end),
                kind: MixinKind::Redirect { target_invoke },
                priority,
                cancellable: false,
            },
        ));
    }
    for at in annotation_positions(src, "Overwrite") {
        let (_text, end) = annotation_span(src, at, "Overwrite");
        found.push((
            at,
            MixinHook {
                mod_id: mod_id.to_string(),
                mixin_class: mixin_class.clone(),
                target_class: target_class.clone(),
                target_method: next_method_name(src, end),
                kind: MixinKind::Overwrite,
                priority,
                cancellable: false,
            },
        ));
    }
    found.sort_by_key(|(pos, _)| *pos);
    found.into_iter().map(|(_, hook)| hook).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_config_and_java_hooks() {
        let cfg = parse_mixin_config_json(
            "{\"package\":\"com.example.mixins\",\"compatibilityLevel\":\"JAVA_21\",\"mixins\":[\"A\"],\"client\":[\"B\"]}",
        )
        .expect("config");
        assert_eq!(cfg.package, "com.example.mixins");
        assert_eq!(cfg.compatibility_level.as_deref(), Some("JAVA_21"));
        assert_eq!(cfg.entry_count(), 2);
        assert!(parse_mixin_config_json("nope").is_err());

        let src = "@Mixin(Target.class)\nclass Hook {\n\
                   @Inject(method = \"tick\", at = @At(\"TAIL\"), cancellable = true)\n\
                   void onTick() {}\n\
                   @Overwrite void tick() {}\n}";
        let hooks = parse_java_mixins("alpha-mod", src);
        assert_eq!(hooks.len(), 2);
        assert_eq!(hooks[0].target_method, "tick");
        assert_eq!(hooks[0].kind, MixinKind::Inject(InjectPoint::Tail));
        assert!(hooks[0].cancellable);
        assert_eq!(hooks[1].kind, MixinKind::Overwrite);
        assert_eq!(hooks[1].target_method, "tick");
    }
}
