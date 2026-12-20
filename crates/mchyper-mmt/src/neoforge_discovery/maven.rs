//! Maven `maven-artifact` 3.8.5 version semantics as used by NeoForge's
//! JarJar selector: `ComparableVersion`, `DefaultArtifactVersion`,
//! `Restriction` and `VersionRange`, including their Java `hashCode`s.
//! Stock selection walks Java hash sets of these values, so the hashes are
//! part of the observable behavior, not an implementation detail.
use std::cmp::Ordering;

/// `String.hashCode()` over UTF-16 code units.
pub fn java_string_hash(text: &str) -> i32 {
    text.encode_utf16()
        .fold(0i32, |h, unit| h.wrapping_mul(31).wrapping_add(i32::from(unit)))
}

/// `Arrays.hashCode` / `Objects.hash` / `List.hashCode` over element hashes.
pub fn java_list_hash(hashes: impl IntoIterator<Item = i32>) -> i32 {
    hashes
        .into_iter()
        .fold(1i32, |h, e| h.wrapping_mul(31).wrapping_add(e))
}

#[derive(Clone, Debug)]
enum Item {
    Int(i32),
    Long(i64),
    /// Decimal digits exactly as `new BigInteger(str)` received them.
    Big(String),
    Str(String),
    List(Vec<Item>),
}

const QUALIFIERS: [&str; 7] = ["alpha", "beta", "milestone", "rc", "snapshot", "", "sp"];

fn comparable_qualifier(q: &str) -> String {
    match QUALIFIERS.iter().position(|x| *x == q) {
        Some(i) => i.to_string(),
        None => format!("{}-{q}", QUALIFIERS.len()),
    }
}

/// Java `String.compareTo` sign over UTF-16 units.
fn java_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn big_digits(s: &str) -> &str {
    let t = s.trim_start_matches('0');
    if t.is_empty() { "0" } else { t }
}

fn big_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (big_digits(a), big_digits(b));
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// `BigInteger.hashCode()` for a non-negative decimal.
fn big_hash(s: &str) -> i32 {
    // Convert to big-endian 32-bit magnitude words.
    let mut words: Vec<u32> = Vec::new(); // little-endian during build
    for d in big_digits(s).bytes() {
        let mut carry = u64::from(d - b'0');
        for w in &mut words {
            let v = u64::from(*w) * 10 + carry;
            *w = v as u32;
            carry = v >> 32;
        }
        if carry != 0 {
            words.push(carry as u32);
        }
    }
    words
        .iter()
        .rev()
        .fold(0i32, |h, w| h.wrapping_mul(31).wrapping_add(*w as i32))
}

impl Item {
    fn is_null(&self) -> bool {
        match self {
            Item::Int(v) => *v == 0,
            Item::Long(v) => *v == 0,
            Item::Big(s) => big_digits(s) == "0",
            Item::Str(s) => comparable_qualifier(s) == "5",
            Item::List(l) => l.is_empty(),
        }
    }

    /// `Item.compareTo(item)`; `None` is Java `null`.
    fn compare(&self, other: Option<&Item>) -> Ordering {
        use Item::*;
        let Some(other) = other else {
            return match self {
                Int(_) | Long(_) | Big(_) => {
                    if self.is_null() { Ordering::Equal } else { Ordering::Greater }
                }
                Str(s) => java_cmp(&comparable_qualifier(s), "5"),
                List(l) => l
                    .iter()
                    .map(|i| i.compare(None))
                    .find(|o| o.is_ne())
                    .unwrap_or(Ordering::Equal),
            };
        };
        match (self, other) {
            (Int(a), Int(b)) => a.cmp(b),
            (Int(_), Long(_) | Big(_)) => Ordering::Less,
            (Long(_), Int(_)) => Ordering::Greater,
            (Long(a), Long(b)) => a.cmp(b),
            (Long(_), Big(_)) => Ordering::Less,
            (Big(_), Int(_) | Long(_)) => Ordering::Greater,
            (Big(a), Big(b)) => big_cmp(a, b),
            (Int(_) | Long(_) | Big(_), Str(_) | List(_)) => Ordering::Greater,
            (Str(_), Int(_) | Long(_) | Big(_) | List(_)) => Ordering::Less,
            (Str(a), Str(b)) => java_cmp(&comparable_qualifier(a), &comparable_qualifier(b)),
            (List(_), Int(_) | Long(_) | Big(_)) => Ordering::Less,
            (List(_), Str(_)) => Ordering::Greater,
            (List(a), List(b)) => cmp_lists(a, b),
        }
    }

    fn java_hash(&self) -> i32 {
        match self {
            Item::Int(v) => *v,
            Item::Long(v) => (*v ^ ((*v as u64) >> 32) as i64) as i32,
            Item::Big(s) => big_hash(s),
            Item::Str(s) => java_string_hash(s),
            Item::List(l) => java_list_hash(l.iter().map(Item::java_hash)),
        }
    }
}

fn cmp_lists(a: &[Item], b: &[Item]) -> Ordering {
    for i in 0..a.len().max(b.len()) {
        let result = match (a.get(i), b.get(i)) {
            (None, None) => Ordering::Equal,
            (None, Some(r)) => r.compare(None).reverse(),
            (Some(l), r) => l.compare(r),
        };
        if result.is_ne() {
            return result;
        }
    }
    Ordering::Equal
}

fn strip_leading_zeroes(buf: &str) -> &str {
    if buf.is_empty() {
        return "0";
    }
    match buf.find(|c| c != '0') {
        Some(i) => &buf[i..],
        None => buf,
    }
}

fn parse_item(is_digit: bool, buf: &str) -> Item {
    if is_digit {
        let buf = strip_leading_zeroes(buf);
        if buf.len() <= 9 {
            Item::Int(buf.parse().unwrap_or(0))
        } else if buf.len() <= 18 {
            Item::Long(buf.parse().unwrap_or(0))
        } else {
            Item::Big(buf.to_owned())
        }
    } else {
        string_item(buf, false)
    }
}

fn string_item(value: &str, followed_by_digit: bool) -> Item {
    let value = match (followed_by_digit, value) {
        (true, "a") => "alpha",
        (true, "b") => "beta",
        (true, "m") => "milestone",
        _ => value,
    };
    Item::Str(
        match value {
            "ga" | "final" | "release" => "",
            "cr" => "rc",
            v => v,
        }
        .to_owned(),
    )
}

enum Slot {
    Leaf(Item),
    List(usize),
}

/// `ComparableVersion` 3.8.5.
#[derive(Clone, Debug)]
pub struct ComparableVersion {
    items: Vec<Item>,
}

impl ComparableVersion {
    pub fn parse(version: &str) -> Self {
        let version = version.to_lowercase();
        let chars: Vec<(usize, char)> = version.char_indices().collect();
        let mut lists: Vec<Vec<Slot>> = vec![Vec::new()];
        let mut stack = vec![0usize];
        let mut list = 0usize;
        let mut is_digit = false;
        let mut start = 0usize; // byte offset
        let new_list = |lists: &mut Vec<Vec<Slot>>, stack: &mut Vec<usize>, list: &mut usize| {
            let id = lists.len();
            lists.push(Vec::new());
            lists[*list].push(Slot::List(id));
            *list = id;
            stack.push(id);
        };
        for &(i, c) in &chars {
            if c == '.' || c == '-' {
                let item = if i == start {
                    Item::Int(0)
                } else {
                    parse_item(is_digit, &version[start..i])
                };
                lists[list].push(Slot::Leaf(item));
                start = i + 1;
                if c == '-' {
                    new_list(&mut lists, &mut stack, &mut list);
                }
            } else if c.is_ascii_digit() {
                if !is_digit && i > start {
                    lists[list].push(Slot::Leaf(string_item(&version[start..i], true)));
                    start = i;
                    new_list(&mut lists, &mut stack, &mut list);
                }
                is_digit = true;
            } else {
                if is_digit && i > start {
                    lists[list].push(Slot::Leaf(parse_item(true, &version[start..i])));
                    start = i;
                    new_list(&mut lists, &mut stack, &mut list);
                }
                is_digit = false;
            }
        }
        if version.len() > start {
            let item = parse_item(is_digit, &version[start..]);
            lists[list].push(Slot::Leaf(item));
        }
        // Normalize innermost lists first, exactly like the Java stack pop.
        let mut built: Vec<Option<Vec<Item>>> = (0..lists.len()).map(|_| None).collect();
        while let Some(id) = stack.pop() {
            let slots = std::mem::take(&mut lists[id]);
            let mut items: Vec<Item> = slots
                .into_iter()
                .map(|slot| match slot {
                    Slot::Leaf(item) => item,
                    Slot::List(child) => Item::List(built[child].take().unwrap_or_default()),
                })
                .collect();
            let mut i = items.len();
            while i > 0 {
                i -= 1;
                if items[i].is_null() {
                    items.remove(i);
                } else if !matches!(items[i], Item::List(_)) {
                    break;
                }
            }
            built[id] = Some(items);
        }
        Self { items: built[0].take().unwrap_or_default() }
    }

    pub fn java_hash(&self) -> i32 {
        java_list_hash(self.items.iter().map(Item::java_hash))
    }
}

impl Ord for ComparableVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_lists(&self.items, &other.items)
    }
}
impl PartialOrd for ComparableVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for ComparableVersion {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for ComparableVersion {}

/// `DefaultArtifactVersion`: compares and hashes through its comparable form.
#[derive(Clone, Debug)]
pub struct ArtifactVersion {
    pub text: String,
    comparable: ComparableVersion,
}

impl ArtifactVersion {
    pub fn parse(text: &str) -> Self {
        Self { text: text.to_owned(), comparable: ComparableVersion::parse(text) }
    }
    pub fn java_hash(&self) -> i32 {
        11i32.wrapping_add(self.comparable.java_hash())
    }
}
impl Ord for ArtifactVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.comparable.cmp(&other.comparable)
    }
}
impl PartialOrd for ArtifactVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for ArtifactVersion {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for ArtifactVersion {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restriction {
    pub lower: Option<ArtifactVersion>,
    pub lower_inclusive: bool,
    pub upper: Option<ArtifactVersion>,
    pub upper_inclusive: bool,
}

impl Restriction {
    const EVERYTHING: Restriction =
        Restriction { lower: None, lower_inclusive: false, upper: None, upper_inclusive: false };

    pub fn contains(&self, version: &ArtifactVersion) -> bool {
        if let Some(lower) = &self.lower {
            match lower.cmp(version) {
                Ordering::Equal if !self.lower_inclusive => return false,
                Ordering::Greater => return false,
                _ => {}
            }
        }
        if let Some(upper) = &self.upper {
            match upper.cmp(version) {
                Ordering::Equal if !self.upper_inclusive => return false,
                Ordering::Less => return false,
                _ => {}
            }
        }
        true
    }

    fn java_hash(&self) -> i32 {
        let mut r = 13i32;
        r = r.wrapping_add(self.lower.as_ref().map_or(1, ArtifactVersion::java_hash));
        r = r.wrapping_mul(if self.lower_inclusive { 1 } else { 2 });
        r = r.wrapping_sub(self.upper.as_ref().map_or(3, ArtifactVersion::java_hash));
        r.wrapping_mul(if self.upper_inclusive { 2 } else { 3 })
    }
}

/// `VersionRange` as produced by `createFromVersionSpec`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionRange {
    pub recommended: Option<ArtifactVersion>,
    pub restrictions: Vec<Restriction>,
}

/// Java `String.trim()`.
fn jtrim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

impl VersionRange {
    pub fn parse(spec: &str) -> Result<Self, String> {
        let mut restrictions = Vec::new();
        let mut process = spec.to_owned();
        let mut upper_bound: Option<ArtifactVersion> = None;
        while process.starts_with('[') || process.starts_with('(') {
            let index1 = process.find(')').map_or(-1, |i| i as isize);
            let index2 = process.find(']').map_or(-1, |i| i as isize);
            let mut index = index2;
            if (index2 < 0 || index1 < index2) && index1 >= 0 {
                index = index1;
            }
            if index < 0 {
                return Err(format!("Unbounded range: {spec}"));
            }
            let index = index as usize;
            let restriction = Self::parse_restriction(&process[..=index])?;
            if let Some(upper) = &upper_bound
                && restriction.lower.as_ref().is_none_or(|lower| lower < upper)
            {
                return Err(format!("Ranges overlap: {spec}"));
            }
            upper_bound = restriction.upper.clone();
            restrictions.push(restriction);
            process = jtrim(&process[index + 1..]).to_owned();
            if let Some(rest) = process.strip_prefix(',') {
                process = jtrim(rest).to_owned();
            }
        }
        let mut recommended = None;
        if !process.is_empty() {
            if !restrictions.is_empty() {
                return Err(format!(
                    "Only fully-qualified sets allowed in multiple set scenario: {spec}"
                ));
            }
            recommended = Some(ArtifactVersion::parse(&process));
            restrictions.push(Restriction::EVERYTHING);
        }
        Ok(Self { recommended, restrictions })
    }

    fn parse_restriction(spec: &str) -> Result<Restriction, String> {
        let lower_inclusive = spec.starts_with('[');
        let upper_inclusive = spec.ends_with(']');
        let process = jtrim(&spec[1..spec.len() - 1]);
        match process.find(',') {
            None => {
                if !lower_inclusive || !upper_inclusive {
                    return Err(format!("Single version must be surrounded by []: {spec}"));
                }
                let v = ArtifactVersion::parse(process);
                Ok(Restriction {
                    lower: Some(v.clone()),
                    lower_inclusive,
                    upper: Some(v),
                    upper_inclusive,
                })
            }
            Some(index) => {
                let lower = jtrim(&process[..index]);
                let upper = jtrim(&process[index + 1..]);
                if lower == upper {
                    return Err(format!("Range cannot have identical boundaries: {spec}"));
                }
                let lower = (!lower.is_empty()).then(|| ArtifactVersion::parse(lower));
                let upper = (!upper.is_empty()).then(|| ArtifactVersion::parse(upper));
                if let (Some(l), Some(u)) = (&lower, &upper)
                    && u < l
                {
                    return Err(format!("Range defies version ordering: {spec}"));
                }
                Ok(Restriction { lower, lower_inclusive, upper, upper_inclusive })
            }
        }
    }

    pub fn contains(&self, version: &ArtifactVersion) -> bool {
        self.restrictions.iter().any(|r| r.contains(version))
    }

    pub fn has_restrictions(&self) -> bool {
        !self.restrictions.is_empty() && self.recommended.is_none()
    }

    pub fn java_hash(&self) -> i32 {
        let mut h = 7i32;
        h = h.wrapping_mul(31).wrapping_add(self.recommended.as_ref().map_or(0, ArtifactVersion::java_hash));
        h.wrapping_mul(31)
            .wrapping_add(java_list_hash(self.restrictions.iter().map(Restriction::java_hash)))
    }

    pub fn restrict(&self, other: &VersionRange) -> VersionRange {
        let restrictions = if self.restrictions.is_empty() || other.restrictions.is_empty() {
            Vec::new()
        } else {
            intersection(&self.restrictions, &other.restrictions)
        };
        let mut version = None;
        if !restrictions.is_empty() {
            for r in &restrictions {
                if let Some(rec) = &self.recommended
                    && r.contains(rec)
                {
                    version = Some(rec.clone());
                    break;
                } else if version.is_none()
                    && let Some(rec) = &other.recommended
                    && r.contains(rec)
                {
                    version = Some(rec.clone());
                }
            }
        } else if let Some(rec) = &self.recommended {
            version = Some(rec.clone());
        } else if let Some(rec) = &other.recommended {
            version = Some(rec.clone());
        }
        VersionRange { recommended: version, restrictions }
    }
}

fn intersection(r1: &[Restriction], r2: &[Restriction]) -> Vec<Restriction> {
    let mut out = Vec::new();
    let (mut i1, mut i2) = (0usize, 0usize);
    loop {
        let (res1, res2) = (&r1[i1], &r2[i2]);
        let lower_ok = match (&res1.lower, &res2.upper) {
            (Some(l), Some(u)) => l <= u,
            _ => true,
        };
        if !lower_ok {
            if i2 + 1 < r2.len() { i2 += 1; continue; } else { break; }
        }
        let upper_ok = match (&res1.upper, &res2.lower) {
            (Some(u), Some(l)) => u >= l,
            _ => true,
        };
        if !upper_ok {
            if i1 + 1 < r1.len() { i1 += 1; continue; } else { break; }
        }
        let (lower, lower_inclusive) = match (&res1.lower, &res2.lower) {
            (None, _) => (res2.lower.clone(), res2.lower_inclusive),
            (_, None) => (res1.lower.clone(), res1.lower_inclusive),
            (Some(a), Some(b)) => match a.cmp(b) {
                Ordering::Less => (res2.lower.clone(), res2.lower_inclusive),
                Ordering::Equal => (res1.lower.clone(), res1.lower_inclusive && res2.lower_inclusive),
                Ordering::Greater => (res1.lower.clone(), res1.lower_inclusive),
            },
        };
        // Java compares `upper == res2.getUpperBound()` by reference. Equal
        // bounds from distinct parsed specs are distinct objects; a shared
        // cached spec object is only observable with multi-set ranges.
        let (upper, upper_inclusive, upper_is_res2) = match (&res1.upper, &res2.upper) {
            (None, _) => (res2.upper.clone(), res2.upper_inclusive, true),
            (_, None) => (res1.upper.clone(), res1.upper_inclusive, false),
            (Some(a), Some(b)) => match a.cmp(b) {
                Ordering::Less => (res1.upper.clone(), res1.upper_inclusive, false),
                Ordering::Equal => (res1.upper.clone(), res1.upper_inclusive && res2.upper_inclusive, false),
                Ordering::Greater => (res2.upper.clone(), res2.upper_inclusive, true),
            },
        };
        let keep = match (&lower, &upper) {
            (Some(l), Some(u)) if l == u => lower_inclusive && upper_inclusive,
            _ => true,
        };
        if keep {
            out.push(Restriction { lower, lower_inclusive, upper, upper_inclusive });
        }
        if upper_is_res2 {
            if i2 + 1 < r2.len() { i2 += 1; } else { break; }
        } else if i1 + 1 < r1.len() {
            i1 += 1;
        } else {
            break;
        }
    }
    out
}
