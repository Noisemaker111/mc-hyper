//! Real pure-Rust shims for the top external JDK + Minecraft API
//! surface found in real mod jars, registered on a
//! [`ModClassLoader`] by [`register_default_mod_shims`]. Stateful
//! objects (`StringBuilder`, `ArrayList`, `Iterator`, `HashMap`,
//! `Optional`, `ResourceLocation`, `BlockPos`, `ItemStack`,
//! `CompoundTag`, boxed numerics) keep their mutable state in one
//! shared [`ShimState`] keyed by heap handle; strings live on the
//! runtime heap as usual.

use crate::classloader::{
    ModClassLoader, SHIM_CLASS_BLOCK_POS, SHIM_CLASS_BOOLEAN, SHIM_CLASS_COMPONENT,
    SHIM_CLASS_DIRECTION, SHIM_CLASS_HASH_SET, SHIM_CLASS_ILLEGAL_ARGUMENT,
    SHIM_CLASS_ILLEGAL_STATE, SHIM_CLASS_INTEGER, SHIM_CLASS_ITERATOR, SHIM_CLASS_LONG,
    SHIM_CLASS_NULL_POINTER, SHIM_CLASS_OBJECT_ARRAY, SHIM_CLASS_OPTIONAL,
    SHIM_CLASS_RESOURCE_LOCATION, SHIM_CLASS_RUNTIME,
};
use crate::heap::{JValue, ObjHandle};
use crate::host_abi::HostWorld;
use crate::mc_thunks::McRuntime;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// Mutable state behind every registered shim closure.
#[derive(Default)]
struct ShimState {
    builders: HashMap<i32, String>,
    lists: HashMap<i32, Vec<JValue>>,
    iterators: HashMap<i32, (Vec<JValue>, usize)>,
    maps: HashMap<i32, HashMap<String, JValue>>,
    optionals: HashMap<i32, Option<JValue>>,
    locations: HashMap<i32, (String, String)>,
    block_positions: HashMap<i32, (i32, i32, i32)>,
    item_stacks: HashMap<i32, i32>,
    compound_tags: HashMap<i32, HashMap<String, TagValue>>,
    boxed: HashMap<i32, JValue>,
    sets: HashMap<i32, Vec<JValue>>,
    enums: HashMap<i32, (String, i32)>,
    directions: HashMap<i32, (String, i32, i32, i32, i32)>,
    components: HashMap<i32, String>,
    exceptions: HashMap<i32, (String, String)>,
    block_entity_positions: HashMap<i32, JValue>,
}

#[derive(Clone)]
enum TagValue {
    Int(i32),
    Str(String),
    Bool(bool),
}

type ShimResult = Result<Option<JValue>, String>;

fn lock(state: &Arc<Mutex<ShimState>>) -> MutexGuard<'_, ShimState> {
    state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn is_null_value(value: JValue) -> bool {
    matches!(value, JValue::Null) || matches!(value, JValue::Ref(handle) if handle.is_null())
}

fn recv_handle(args: &[JValue]) -> Result<ObjHandle, String> {
    args.first()
        .and_then(|value| value.as_ref())
        .filter(|handle| !handle.is_null())
        .ok_or_else(|| "missing receiver".to_owned())
}

fn i32_arg(args: &[JValue], index: usize) -> Result<i32, String> {
    match args.get(index) {
        Some(JValue::I32(value)) => Ok(*value),
        Some(JValue::I64(value)) => Ok(*value as i32),
        slot => Err(format!("arg {index} not i32: {slot:?}")),
    }
}

fn i64_arg(args: &[JValue], index: usize) -> Result<i64, String> {
    match args.get(index) {
        Some(JValue::I64(value)) => Ok(*value),
        Some(JValue::I32(value)) => Ok(i64::from(*value)),
        slot => Err(format!("arg {index} not i64: {slot:?}")),
    }
}

fn heap_string(rt: &McRuntime, value: JValue) -> Option<String> {
    let handle = value.as_ref()?;
    rt.heap.java_string(handle).ok().map(ToOwned::to_owned)
}

fn str_arg(rt: &McRuntime, args: &[JValue], index: usize) -> Result<String, String> {
    let value = args
        .get(index)
        .copied()
        .ok_or_else(|| format!("arg {index} missing"))?;
    heap_string(rt, value).ok_or_else(|| format!("arg {index} not a string: {value:?}"))
}

fn format_f64(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value.is_infinite() {
        if value > 0.0 {
            "Infinity".to_owned()
        } else {
            "-Infinity".to_owned()
        }
    } else if value.fract() == 0.0 && value.abs() < 1.0e15 {
        format!("{value:.1}")
    } else {
        format!("{value}")
    }
}

/// Exact Java `String.hashCode` over UTF-16 code units.
fn java_hash(text: &str) -> i32 {
    let mut hash: i32 = 0;
    for unit in text.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    hash
}

fn pos_of(rt: &McRuntime, state: &ShimState, handle: ObjHandle) -> Option<(i32, i32, i32)> {
    if let Some(coords) = state.block_positions.get(&handle.0) {
        return Some(*coords);
    }
    let x = rt.heap.get_field(handle, 0).ok()?.as_i32()?;
    let y = rt.heap.get_field(handle, 1).ok()?.as_i32()?;
    let z = rt.heap.get_field(handle, 2).ok()?.as_i32()?;
    Some((x, y, z))
}

fn stringify(rt: &McRuntime, state: &ShimState, value: JValue) -> String {
    match value {
        JValue::Null => "null".to_owned(),
        JValue::I32(int_value) => int_value.to_string(),
        JValue::I64(long_value) => long_value.to_string(),
        JValue::F64(float_value) => format_f64(float_value),
        JValue::Ref(handle) => {
            if let Some(text) = heap_string(rt, value) {
                return text;
            }
            if let Some(text) = state.builders.get(&handle.0) {
                return text.clone();
            }
            if let Some((ns, path)) = state.locations.get(&handle.0) {
                return format!("{ns}:{path}");
            }
            if let Some(inner) = state.boxed.get(&handle.0) {
                return stringify(rt, state, *inner);
            }
            if let Some((x, y, z)) = pos_of(rt, state, handle) {
                return format!("BlockPos{{x={x}, y={y}, z={z}}}");
            }
            if let Some(Some(inner)) = state.optionals.get(&handle.0) {
                return format!("Optional[{}]", stringify(rt, state, *inner));
            }
            if let Some((name, _)) = state.enums.get(&handle.0) {
                return name.clone();
            }
            if let Some((name, _, _, _, _)) = state.directions.get(&handle.0) {
                return name.clone();
            }
            if let Some(text) = state.components.get(&handle.0) {
                return text.clone();
            }
            if let Some((_, message)) = state.exceptions.get(&handle.0) {
                return message.clone();
            }
            format!("object#{}", handle.0)
        }
    }
}

fn values_equal(rt: &McRuntime, state: &ShimState, lhs: JValue, rhs: JValue) -> bool {
    match (lhs, rhs) {
        (JValue::Null, JValue::Null) => true,
        (JValue::Ref(a), JValue::Ref(b)) => {
            if a == b {
                return true;
            }
            if let (Some(text_a), Some(text_b)) =
                (heap_string(rt, lhs), heap_string(rt, rhs))
            {
                return text_a == text_b;
            }
            if let (Some(inner_a), Some(inner_b)) =
                (state.boxed.get(&a.0), state.boxed.get(&b.0))
            {
                return values_equal(rt, state, *inner_a, *inner_b);
            }
            if let (Some(loc_a), Some(loc_b)) =
                (state.locations.get(&a.0), state.locations.get(&b.0))
            {
                return loc_a == loc_b;
            }
            if let (Some(pos_a), Some(pos_b)) = (pos_of(rt, state, a), pos_of(rt, state, b)) {
                return pos_a == pos_b;
            }
            if let (Some(ea), Some(eb)) = (state.enums.get(&a.0), state.enums.get(&b.0)) {
                return ea == eb;
            }
            if let (Some(da), Some(db)) = (state.directions.get(&a.0), state.directions.get(&b.0)) {
                return da.0 == db.0;
            }
            if let (Some(ca), Some(cb)) = (state.components.get(&a.0), state.components.get(&b.0)) {
                return ca == cb;
            }
            false
        }
        (JValue::I32(a), JValue::I32(b)) => a == b,
        (JValue::I64(a), JValue::I64(b)) => a == b,
        (JValue::I32(a), JValue::I64(b)) | (JValue::I64(b), JValue::I32(a)) => {
            i64::from(a) == b
        }
        (JValue::F64(a), JValue::F64(b)) => a == b,
        (JValue::I32(a), JValue::F64(b)) => f64::from(a) == b,
        (JValue::F64(a), JValue::I32(b)) => a == f64::from(b),
        (JValue::I64(a), JValue::F64(b)) => a as f64 == b,
        (JValue::F64(a), JValue::I64(b)) => a == b as f64,
        _ => false,
    }
}

fn hash_of(rt: &McRuntime, state: &ShimState, value: JValue) -> i32 {
    match value {
        JValue::Null => 0,
        JValue::I32(int_value) => int_value,
        JValue::I64(long_value) => (long_value ^ (long_value >> 32)) as i32,
        JValue::F64(float_value) => {
            let bits = float_value.to_bits();
            (bits ^ (bits >> 32)) as i32
        }
        JValue::Ref(handle) => {
            if let Some(text) = heap_string(rt, value) {
                return java_hash(&text);
            }
            if let Some(inner) = state.boxed.get(&handle.0) {
                return hash_of(rt, state, *inner);
            }
            if let Some((x, y, z)) = pos_of(rt, state, handle) {
                return block_pos_hash(x, y, z);
            }
            if let Some((ns, path)) = state.locations.get(&handle.0) {
                return java_hash(&format!("{ns}:{path}"));
            }
            if let Some((name, ordinal)) = state.enums.get(&handle.0) {
                return java_hash(name).wrapping_add(*ordinal);
            }
            if let Some((name, _, _, _, _)) = state.directions.get(&handle.0) {
                return java_hash(name);
            }
            if let Some(text) = state.components.get(&handle.0) {
                return java_hash(text);
            }
            handle.0
        }
    }
}

fn block_pos_hash(x: i32, y: i32, z: i32) -> i32 {
    let mut hash = x;
    hash = hash.wrapping_mul(31).wrapping_add(y);
    hash.wrapping_mul(31).wrapping_add(z)
}

fn key_of(rt: &McRuntime, state: &ShimState, value: JValue) -> String {
    match value {
        JValue::Null => "n:".to_owned(),
        JValue::I32(int_value) => format!("i:{int_value}"),
        JValue::I64(long_value) => format!("l:{long_value}"),
        JValue::F64(float_value) => format!("f:{}", float_value.to_bits()),
        JValue::Ref(handle) => {
            if let Some(text) = heap_string(rt, value) {
                return format!("s:{text}");
            }
            if let Some(inner) = state.boxed.get(&handle.0) {
                return key_of(rt, state, *inner);
            }
            if let Some((ns, path)) = state.locations.get(&handle.0) {
                return format!("rl:{ns}:{path}");
            }
            if let Some((x, y, z)) = pos_of(rt, state, handle) {
                return format!("bp:{x},{y},{z}");
            }
            if let Some((name, ordinal)) = state.enums.get(&handle.0) {
                return format!("en:{name}:{ordinal}");
            }
            if let Some((name, _, _, _, _)) = state.directions.get(&handle.0) {
                return format!("dir:{name}");
            }
            if let Some(text) = state.components.get(&handle.0) {
                return format!("comp:{text}");
            }
            format!("r:{}", handle.0)
        }
    }
}

/// Mirrors a value into a heap field slot on a best-effort basis:
/// handles that are not heap instances keep their authoritative
/// state in [`ShimState`] instead.
fn mirror_field(rt: &mut McRuntime, handle: ObjHandle, slot: usize, value: JValue) {
    if rt.heap.set_field(handle, slot, value).is_err() {
        // State map remains authoritative for this handle.
    }
}

fn clamp_count(count: i32) -> i32 {
    count.clamp(0, 64)
}

fn item_count(rt: &McRuntime, state: &ShimState, handle: ObjHandle) -> i32 {
    if let Some(count) = state.item_stacks.get(&handle.0) {
        return *count;
    }
    rt.heap
        .get_field(handle, 1)
        .ok()
        .and_then(|value| value.as_i32())
        .unwrap_or(0)
}

fn set_item_count(rt: &mut McRuntime, state: &mut ShimState, handle: ObjHandle, count: i32) {
    let clamped = clamp_count(count);
    state.item_stacks.insert(handle.0, clamped);
    mirror_field(rt, handle, 1, JValue::I32(clamped));
}

fn alloc_block_pos(
    rt: &mut McRuntime,
    state: &mut ShimState,
    coords: (i32, i32, i32),
) -> ObjHandle {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_BLOCK_POS, 3);
    state.block_positions.insert(handle.0, coords);
    mirror_field(rt, handle, 0, JValue::I32(coords.0));
    mirror_field(rt, handle, 1, JValue::I32(coords.1));
    mirror_field(rt, handle, 2, JValue::I32(coords.2));
    handle
}

fn alloc_location(
    rt: &mut McRuntime,
    state: &mut ShimState,
    namespace: String,
    path: String,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_RESOURCE_LOCATION, 2);
    state.locations.insert(handle.0, (namespace, path));
    JValue::Ref(handle)
}

fn alloc_optional(
    rt: &mut McRuntime,
    state: &mut ShimState,
    value: Option<JValue>,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_OPTIONAL, 1);
    state.optionals.insert(handle.0, value);
    JValue::Ref(handle)
}

fn alloc_boxed(
    rt: &mut McRuntime,
    state: &mut ShimState,
    class_id: crate::heap::ClassId,
    inner: JValue,
) -> JValue {
    let handle = rt.heap.alloc_instance(class_id, 1);
    state.boxed.insert(handle.0, inner);
    mirror_field(rt, handle, 0, inner);
    JValue::Ref(handle)
}

const DIRECTIONS: [(&str, i32, i32, i32, i32, &str); 6] = [
    ("down", 0, -1, 0, 0, "up"),
    ("up", 0, 1, 0, 1, "down"),
    ("north", 0, 0, -1, 2, "south"),
    ("south", 0, 0, 1, 3, "north"),
    ("west", -1, 0, 0, 4, "east"),
    ("east", 1, 0, 0, 5, "west"),
];

fn alloc_direction(rt: &mut McRuntime, state: &mut ShimState, name: &str) -> JValue {
    let entry = DIRECTIONS
        .iter()
        .find(|entry| entry.0 == name)
        .copied()
        .unwrap_or(DIRECTIONS[2]);
    let handle = rt.heap.alloc_instance(SHIM_CLASS_DIRECTION, 1);
    state
        .directions
        .insert(handle.0, (entry.0.to_owned(), entry.1, entry.2, entry.3, entry.4));
    mirror_field(rt, handle, 0, JValue::I32(entry.4));
    JValue::Ref(handle)
}

fn direction_of(state: &ShimState, handle: ObjHandle) -> Option<(String, i32, i32, i32, i32)> {
    state.directions.get(&handle.0).cloned()
}

fn alloc_component(rt: &mut McRuntime, text: String, state: &mut ShimState) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_COMPONENT, 1);
    state.components.insert(handle.0, text);
    JValue::Ref(handle)
}

fn alloc_object_array(rt: &mut McRuntime, elements: &[JValue]) -> JValue {
    let handle = rt
        .heap
        .alloc_instance(SHIM_CLASS_OBJECT_ARRAY, elements.len());
    for (slot, value) in elements.iter().enumerate() {
        mirror_field(rt, handle, slot, *value);
    }
    JValue::Ref(handle)
}

fn array_len_of(rt: &McRuntime, handle: ObjHandle) -> Option<usize> {
    if let Ok(crate::heap::HeapObject::Instance { fields, .. }) = rt.heap.object(handle) {
        return Some(fields.len());
    }
    rt.heap.int_array_len(handle).ok()
}

fn array_elem_of(rt: &McRuntime, handle: ObjHandle, index: usize) -> Option<JValue> {
    if let Ok(value) = rt.heap.get_field(handle, index) {
        return Some(value);
    }
    rt.heap.int_array_get(handle, index).ok().map(JValue::I32)
}

fn exception_message_arg(rt: &McRuntime, args: &[JValue], index: usize) -> String {
    if args.len() <= index {
        return String::new();
    }
    heap_string(rt, args[index]).unwrap_or_default()
}

fn boxed_inner(
    rt: &McRuntime,
    state: &ShimState,
    value: JValue,
) -> Result<JValue, String> {
    match value {
        JValue::I32(_) | JValue::I64(_) => Ok(value),
        JValue::Ref(handle) => {
            if let Some(inner) = state.boxed.get(&handle.0) {
                return Ok(*inner);
            }
            rt.heap
                .get_field(handle, 0)
                .map_err(|err| format!("boxed field: {err:?}"))
        }
        other => Err(format!("not a boxed value: {other:?}")),
    }
}

#[allow(clippy::too_many_arguments)]
fn reg<F>(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
    owner: &str,
    name: &str,
    descriptor: &str,
    shim: F,
) where
    F: Fn(&Arc<Mutex<ShimState>>, &mut McRuntime, &[JValue]) -> ShimResult + Send + Sync + 'static,
{
    let captured = state.clone();
    loader.register_native_shim(
        owner,
        name,
        descriptor,
        Arc::new(move |rt, args| shim(&captured, rt, args)),
    );
    *count += 1;
}

/// Registers the full default JDK + Minecraft API shim surface on
/// `loader`; returns the exact number of shims registered.
pub fn register_default_mod_shims(loader: &mut ModClassLoader) -> usize {
    let state = Arc::new(Mutex::new(ShimState::default()));
    let mut count = 0_usize;

    // ---- java/lang/Object ----
    reg(loader, &state, &mut count, "java/lang/Object", "<init>", "()V", |_, _, _| {
        Ok(None)
    });
    reg(loader, &state, &mut count, "java/lang/Object", "equals", "(Ljava/lang/Object;)Z", |state, rt, args| {
        let st = lock(state);
        let equal = values_equal(rt, &st, args.first().copied().unwrap_or(JValue::Null), args.get(1).copied().unwrap_or(JValue::Null));
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, &state, &mut count, "java/lang/Object", "hashCode", "()I", |state, rt, args| {
        let st = lock(state);
        Ok(Some(JValue::I32(hash_of(rt, &st, args.first().copied().unwrap_or(JValue::Null)))))
    });
    reg(loader, &state, &mut count, "java/lang/Object", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let st = lock(state);
        let text = stringify(rt, &st, args.first().copied().unwrap_or(JValue::Null));
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });

    // ---- java/lang/String ----
    reg(loader, &state, &mut count, "java/lang/String", "length", "()I", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "length on non-string".to_owned())?;
        Ok(Some(JValue::I32(text.chars().count() as i32)))
    });
    reg(loader, &state, &mut count, "java/lang/String", "isEmpty", "()Z", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "isEmpty on non-string".to_owned())?;
        Ok(Some(JValue::I32(i32::from(text.is_empty()))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "equals", "(Ljava/lang/Object;)Z", |state, rt, args| {
        let st = lock(state);
        let equal = values_equal(rt, &st, args.first().copied().unwrap_or(JValue::Null), args.get(1).copied().unwrap_or(JValue::Null));
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "equalsIgnoreCase", "(Ljava/lang/String;)Z", |_, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).unwrap_or_default();
        let b = heap_string(rt, args.get(1).copied().unwrap_or(JValue::Null)).unwrap_or_default();
        Ok(Some(JValue::I32(i32::from(a.eq_ignore_ascii_case(&b) && a.to_lowercase() == b.to_lowercase()))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "startsWith", "(Ljava/lang/String;)Z", |_, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "startsWith on non-string".to_owned())?;
        let b = str_arg(rt, args, 1)?;
        Ok(Some(JValue::I32(i32::from(a.starts_with(&b)))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "endsWith", "(Ljava/lang/String;)Z", |_, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "endsWith on non-string".to_owned())?;
        let b = str_arg(rt, args, 1)?;
        Ok(Some(JValue::I32(i32::from(a.ends_with(&b)))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "contains", "(Ljava/lang/CharSequence;)Z", |_, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "contains on non-string".to_owned())?;
        let b = str_arg(rt, args, 1)?;
        Ok(Some(JValue::I32(i32::from(a.contains(&b)))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "substring", "(I)Ljava/lang/String;", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "substring on non-string".to_owned())?;
        let begin = i32_arg(args, 1)?;
        let chars: Vec<char> = text.chars().collect();
        if begin < 0 || begin as usize > chars.len() {
            return Err(format!("substring begin {begin} out of bounds"));
        }
        let out: String = chars[begin as usize..].iter().collect();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(out))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "substring", "(II)Ljava/lang/String;", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "substring on non-string".to_owned())?;
        let begin = i32_arg(args, 1)?;
        let end = i32_arg(args, 2)?;
        let chars: Vec<char> = text.chars().collect();
        if begin < 0 || end < begin || end as usize > chars.len() {
            return Err(format!("substring [{begin}, {end}) out of bounds"));
        }
        let out: String = chars[begin as usize..end as usize].iter().collect();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(out))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "concat", "(Ljava/lang/String;)Ljava/lang/String;", |_, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "concat on non-string".to_owned())?;
        let b = str_arg(rt, args, 1)?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(format!("{a}{b}")))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "toLowerCase", "()Ljava/lang/String;", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "toLowerCase on non-string".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text.to_lowercase()))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "toUpperCase", "()Ljava/lang/String;", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "toUpperCase on non-string".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text.to_uppercase()))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "hashCode", "()I", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "hashCode on non-string".to_owned())?;
        Ok(Some(JValue::I32(java_hash(&text))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "valueOf", "(I)Ljava/lang/String;", |_, rt, args| {
        Ok(Some(JValue::Ref(rt.heap.alloc_string(i32_arg(args, 0)?.to_string()))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "valueOf", "(J)Ljava/lang/String;", |_, rt, args| {
        Ok(Some(JValue::Ref(rt.heap.alloc_string(i64_arg(args, 0)?.to_string()))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "valueOf", "(Z)Ljava/lang/String;", |_, rt, args| {
        let text = if i32_arg(args, 0)? != 0 { "true" } else { "false" };
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "valueOf", "(Ljava/lang/Object;)Ljava/lang/String;", |state, rt, args| {
        let value = args.first().copied().unwrap_or(JValue::Null);
        if heap_string(rt, value).is_some() {
            return Ok(Some(value));
        }
        let st = lock(state);
        let text = stringify(rt, &st, value);
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });

    // ---- java/lang/StringBuilder ----
    reg(loader, &state, &mut count, "java/lang/StringBuilder", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).builders.insert(handle.0, String::new());
        Ok(None)
    });
    reg(loader, &state, &mut count, "java/lang/StringBuilder", "<init>", "(Ljava/lang/String;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = str_arg(rt, args, 1)?;
        lock(state).builders.insert(handle.0, text);
        Ok(None)
    });
    let sb_append = |loader: &mut ModClassLoader, count: &mut usize, descriptor: &str, kind: u8| {
        reg(loader, &state, count, "java/lang/StringBuilder", "append", descriptor, move |state, rt, args| {
            let handle = recv_handle(args)?;
            let fragment = match kind {
                0 => heap_string(rt, args.get(1).copied().unwrap_or(JValue::Null)).unwrap_or_else(|| "null".to_owned()),
                1 => i32_arg(args, 1)?.to_string(),
                2 => i64_arg(args, 1)?.to_string(),
                3 => if i32_arg(args, 1)? != 0 { "true".to_owned() } else { "false".to_owned() },
                4 => char::from_u32(i32_arg(args, 1)? as u32).unwrap_or('\u{fffd}').to_string(),
                _ => {
                    let st = lock(state);
                    stringify(rt, &st, args.get(1).copied().unwrap_or(JValue::Null))
                }
            };
            let mut st = lock(state);
            st.builders.entry(handle.0).or_default().push_str(&fragment);
            Ok(Some(JValue::Ref(handle)))
        });
    };
    sb_append(loader, &mut count, "(Ljava/lang/String;)Ljava/lang/StringBuilder;", 0);
    sb_append(loader, &mut count, "(I)Ljava/lang/StringBuilder;", 1);
    sb_append(loader, &mut count, "(J)Ljava/lang/StringBuilder;", 2);
    sb_append(loader, &mut count, "(Z)Ljava/lang/StringBuilder;", 3);
    sb_append(loader, &mut count, "(C)Ljava/lang/StringBuilder;", 4);
    sb_append(loader, &mut count, "(Ljava/lang/Object;)Ljava/lang/StringBuilder;", 5);
    reg(loader, &state, &mut count, "java/lang/StringBuilder", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = lock(state).builders.get(&handle.0).cloned().unwrap_or_default();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, &state, &mut count, "java/lang/StringBuilder", "length", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let len = lock(state).builders.get(&handle.0).map_or(0, |text| text.chars().count());
        Ok(Some(JValue::I32(len as i32)))
    });

    // ---- java/lang/Math ----
    reg(loader, &state, &mut count, "java/lang/Math", "min", "(II)I", |_, _, args| {
        Ok(Some(JValue::I32(i32_arg(args, 0)?.min(i32_arg(args, 1)?))))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "max", "(II)I", |_, _, args| {
        Ok(Some(JValue::I32(i32_arg(args, 0)?.max(i32_arg(args, 1)?))))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "abs", "(I)I", |_, _, args| {
        Ok(Some(JValue::I32(i32_arg(args, 0)?.wrapping_abs())))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "min", "(JJ)J", |_, _, args| {
        Ok(Some(JValue::I64(i64_arg(args, 0)?.min(i64_arg(args, 1)?))))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "max", "(JJ)J", |_, _, args| {
        Ok(Some(JValue::I64(i64_arg(args, 0)?.max(i64_arg(args, 1)?))))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "abs", "(J)J", |_, _, args| {
        Ok(Some(JValue::I64(i64_arg(args, 0)?.wrapping_abs())))
    });
    let math_d = |loader: &mut ModClassLoader, count: &mut usize, name: &str, kind: u8| {
        reg(loader, &state, count, "java/lang/Math", name, "(D)D", move |_, _, args| {
            let value = match args.first() {
                Some(JValue::F64(float_value)) => *float_value,
                Some(JValue::I32(int_value)) => f64::from(*int_value),
                Some(JValue::I64(long_value)) => *long_value as f64,
                slot => return Err(format!("Math arg not double: {slot:?}")),
            };
            let out = match kind {
                0 => value.floor(),
                1 => value.ceil(),
                _ => value.sqrt(),
            };
            Ok(Some(JValue::F64(out)))
        });
    };
    math_d(loader, &mut count, "floor", 0);
    math_d(loader, &mut count, "ceil", 1);
    math_d(loader, &mut count, "sqrt", 2);
    reg(loader, &state, &mut count, "java/lang/Math", "clamp", "(III)I", |_, _, args| {
        let value = i32_arg(args, 0)?;
        let min = i32_arg(args, 1)?;
        let max = i32_arg(args, 2)?;
        if min > max {
            return Err("Math.clamp min > max".to_owned());
        }
        Ok(Some(JValue::I32(value.clamp(min, max))))
    });

    // ---- java/lang/Integer, Long, Boolean ----
    reg(loader, &state, &mut count, "java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;", |state, rt, args| {
        let mut st = lock(state);
        Ok(Some(alloc_boxed(rt, &mut st, SHIM_CLASS_INTEGER, JValue::I32(i32_arg(args, 0)?))))
    });
    reg(loader, &state, &mut count, "java/lang/Integer", "intValue", "()I", |state, rt, args| {
        let st = lock(state);
        let inner = boxed_inner(rt, &st, args.first().copied().unwrap_or(JValue::Null))?;
        match inner {
            JValue::I32(value) => Ok(Some(JValue::I32(value))),
            JValue::I64(value) => Ok(Some(JValue::I32(value as i32))),
            other => Err(format!("intValue on {other:?}")),
        }
    });
    reg(loader, &state, &mut count, "java/lang/Integer", "parseInt", "(Ljava/lang/String;)I", |_, rt, args| {
        let text = str_arg(rt, args, 0)?;
        text.parse::<i32>().map(|value| Some(JValue::I32(value))).map_err(|_| format!("parseInt: {text:?}"))
    });
    reg(loader, &state, &mut count, "java/lang/Integer", "compare", "(II)I", |_, _, args| {
        Ok(Some(JValue::I32(i32_arg(args, 0)?.cmp(&i32_arg(args, 1)?) as i32)))
    });
    reg(loader, &state, &mut count, "java/lang/Integer", "toString", "(I)Ljava/lang/String;", |_, rt, args| {
        Ok(Some(JValue::Ref(rt.heap.alloc_string(i32_arg(args, 0)?.to_string()))))
    });
    reg(loader, &state, &mut count, "java/lang/Long", "valueOf", "(J)Ljava/lang/Long;", |state, rt, args| {
        let mut st = lock(state);
        Ok(Some(alloc_boxed(rt, &mut st, SHIM_CLASS_LONG, JValue::I64(i64_arg(args, 0)?))))
    });
    reg(loader, &state, &mut count, "java/lang/Long", "longValue", "()J", |state, rt, args| {
        let st = lock(state);
        let inner = boxed_inner(rt, &st, args.first().copied().unwrap_or(JValue::Null))?;
        match inner {
            JValue::I64(value) => Ok(Some(JValue::I64(value))),
            JValue::I32(value) => Ok(Some(JValue::I64(i64::from(value)))),
            other => Err(format!("longValue on {other:?}")),
        }
    });
    reg(loader, &state, &mut count, "java/lang/Long", "compare", "(JJ)I", |_, _, args| {
        Ok(Some(JValue::I32(i64_arg(args, 0)?.cmp(&i64_arg(args, 1)?) as i32)))
    });
    reg(loader, &state, &mut count, "java/lang/Boolean", "valueOf", "(Z)Ljava/lang/Boolean;", |state, rt, args| {
        let mut st = lock(state);
        let inner = JValue::I32(i32::from(i32_arg(args, 0)? != 0));
        Ok(Some(alloc_boxed(rt, &mut st, SHIM_CLASS_BOOLEAN, inner)))
    });
    reg(loader, &state, &mut count, "java/lang/Boolean", "booleanValue", "()Z", |state, rt, args| {
        let st = lock(state);
        let inner = boxed_inner(rt, &st, args.first().copied().unwrap_or(JValue::Null))?;
        let truth = match inner {
            JValue::I32(value) => value != 0,
            JValue::I64(value) => value != 0,
            other => return Err(format!("booleanValue on {other:?}")),
        };
        Ok(Some(JValue::I32(i32::from(truth))))
    });

    // ---- java/util/Objects ----
    reg(loader, &state, &mut count, "java/util/Objects", "requireNonNull", "(Ljava/lang/Object;)Ljava/lang/Object;", |_, _, args| {
        match args.first() {
            Some(JValue::Null) | None => Err("NullPointerException".to_owned()),
            Some(JValue::Ref(handle)) if handle.is_null() => Err("NullPointerException".to_owned()),
            Some(value) => Ok(Some(*value)),
        }
    });
    reg(loader, &state, &mut count, "java/util/Objects", "requireNonNull", "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/Object;", |_, _, args| {
        match args.first() {
            Some(JValue::Null) | None => Err("NullPointerException".to_owned()),
            Some(JValue::Ref(handle)) if handle.is_null() => Err("NullPointerException".to_owned()),
            Some(value) => Ok(Some(*value)),
        }
    });
    reg(loader, &state, &mut count, "java/util/Objects", "equals", "(Ljava/lang/Object;Ljava/lang/Object;)Z", |state, rt, args| {
        let st = lock(state);
        let equal = values_equal(rt, &st, args.first().copied().unwrap_or(JValue::Null), args.get(1).copied().unwrap_or(JValue::Null));
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, &state, &mut count, "java/util/Objects", "hashCode", "(Ljava/lang/Object;)I", |state, rt, args| {
        let st = lock(state);
        Ok(Some(JValue::I32(hash_of(rt, &st, args.first().copied().unwrap_or(JValue::Null)))))
    });
    reg(loader, &state, &mut count, "java/util/Objects", "isNull", "(Ljava/lang/Object;)Z", |_, _, args| {
        let is_null = is_null_value(args.first().copied().unwrap_or(JValue::Null));
        Ok(Some(JValue::I32(i32::from(is_null))))
    });
    reg(loader, &state, &mut count, "java/util/Objects", "nonNull", "(Ljava/lang/Object;)Z", |_, _, args| {
        let non_null = !is_null_value(args.first().copied().unwrap_or(JValue::Null));
        Ok(Some(JValue::I32(i32::from(non_null))))
    });

    // ---- java/util/Optional ----
    reg(loader, &state, &mut count, "java/util/Optional", "empty", "()Ljava/util/Optional;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, None)))
    });
    reg(loader, &state, &mut count, "java/util/Optional", "of", "(Ljava/lang/Object;)Ljava/util/Optional;", |state, rt, args| {
        let value = args.first().copied().unwrap_or(JValue::Null);
        if matches!(value, JValue::Null) {
            return Err("NullPointerException: Optional.of".to_owned());
        }
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, Some(value))))
    });
    reg(loader, &state, &mut count, "java/util/Optional", "ofNullable", "(Ljava/lang/Object;)Ljava/util/Optional;", |state, rt, args| {
        let value = args.first().copied().unwrap_or(JValue::Null);
        let stored = if is_null_value(value) {
            None
        } else {
            Some(value)
        };
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, stored)))
    });
    reg(loader, &state, &mut count, "java/util/Optional", "isPresent", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let present = matches!(lock(state).optionals.get(&handle.0), Some(Some(_)));
        Ok(Some(JValue::I32(i32::from(present))))
    });
    reg(loader, &state, &mut count, "java/util/Optional", "isEmpty", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let present = matches!(lock(state).optionals.get(&handle.0), Some(Some(_)));
        Ok(Some(JValue::I32(i32::from(!present))))
    });
    reg(loader, &state, &mut count, "java/util/Optional", "get", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        match lock(state).optionals.get(&handle.0) {
            Some(Some(value)) => Ok(Some(*value)),
            _ => Err("NoSuchElementException".to_owned()),
        }
    });
    reg(loader, &state, &mut count, "java/util/Optional", "orElse", "(Ljava/lang/Object;)Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        match lock(state).optionals.get(&handle.0) {
            Some(Some(value)) => Ok(Some(*value)),
            _ => Ok(args.get(1).copied()),
        }
    });

    // ---- java/util/ArrayList + java/util/List ----
    for owner in ["java/util/ArrayList", "java/util/List"] {
        reg(loader, &state, &mut count, owner, "<init>", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).lists.insert(handle.0, Vec::new());
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "<init>", "(I)V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).lists.insert(handle.0, Vec::new());
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "add", "(Ljava/lang/Object;)Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = args.get(1).copied().unwrap_or(JValue::Null);
            lock(state).lists.entry(handle.0).or_default().push(value);
            Ok(Some(JValue::I32(1)))
        });
        reg(loader, &state, &mut count, owner, "get", "(I)Ljava/lang/Object;", |state, _, args| {
            let handle = recv_handle(args)?;
            let index = i32_arg(args, 1)?;
            let st = lock(state);
            let list = st.lists.get(&handle.0).ok_or_else(|| "get on non-list".to_owned())?;
            list.get(usize::try_from(index).map_err(|_| format!("list index {index} out of bounds"))?)
                .copied()
                .ok_or_else(|| format!("list index {index} out of bounds"))
                .map(Some)
        });
        reg(loader, &state, &mut count, owner, "set", "(I)Ljava/lang/Object;)Ljava/lang/Object;", |state, _, args| {
            let handle = recv_handle(args)?;
            let index = i32_arg(args, 1)?;
            let value = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let list = st.lists.get_mut(&handle.0).ok_or_else(|| "set on non-list".to_owned())?;
            let slot = list.get_mut(usize::try_from(index).map_err(|_| format!("list index {index} out of bounds"))?)
                .ok_or_else(|| format!("list index {index} out of bounds"))?;
            let old = *slot;
            *slot = value;
            Ok(Some(old))
        });
        reg(loader, &state, &mut count, owner, "size", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let size = lock(state).lists.get(&handle.0).map_or(0, Vec::len);
            Ok(Some(JValue::I32(size as i32)))
        });
        reg(loader, &state, &mut count, owner, "isEmpty", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let empty = lock(state).lists.get(&handle.0).is_none_or(Vec::is_empty);
            Ok(Some(JValue::I32(i32::from(empty))))
        });
        reg(loader, &state, &mut count, owner, "contains", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let needle = args.get(1).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let found = st.lists.get(&handle.0).is_some_and(|list| {
                list.iter().any(|value| values_equal(rt, &st, *value, needle))
            });
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, &state, &mut count, owner, "clear", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            if let Some(list) = st.lists.get_mut(&handle.0) {
                list.clear();
            }
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "remove", "(I)Ljava/lang/Object;", |state, _, args| {
            let handle = recv_handle(args)?;
            let index = i32_arg(args, 1)?;
            let mut st = lock(state);
            let list = st.lists.get_mut(&handle.0).ok_or_else(|| "remove on non-list".to_owned())?;
            let idx = usize::try_from(index).map_err(|_| format!("list index {index} out of bounds"))?;
            if idx >= list.len() {
                return Err(format!("list index {index} out of bounds"));
            }
            Ok(Some(list.remove(idx)))
        });
        reg(loader, &state, &mut count, owner, "iterator", "()Ljava/util/Iterator;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let snapshot = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
            let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
            lock(state).iterators.insert(iter_handle.0, (snapshot, 0));
            Ok(Some(JValue::Ref(iter_handle)))
        });
    }

    // ---- java/util/Iterator ----
    reg(loader, &state, &mut count, "java/util/Iterator", "hasNext", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let has = st.iterators.get(&handle.0).is_some_and(|(items, cursor)| *cursor < items.len());
        Ok(Some(JValue::I32(i32::from(has))))
    });
    reg(loader, &state, &mut count, "java/util/Iterator", "next", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let entry = st.iterators.get_mut(&handle.0).ok_or_else(|| "next on non-iterator".to_owned())?;
        let value = entry.0.get(entry.1).copied().ok_or_else(|| "NoSuchElementException".to_owned())?;
        entry.1 += 1;
        Ok(Some(value))
    });

    // ---- java/util/HashMap + java/util/Map ----
    for owner in ["java/util/HashMap", "java/util/Map"] {
        reg(loader, &state, &mut count, owner, "<init>", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).maps.insert(handle.0, HashMap::new());
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let value = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let old = st.maps.entry(handle.0).or_default().insert(key, value);
            Ok(Some(old.unwrap_or(JValue::Null)))
        });
        reg(loader, &state, &mut count, owner, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let found = st.maps.get(&handle.0).and_then(|map| map.get(&key)).copied();
            Ok(Some(found.unwrap_or(JValue::Null)))
        });
        reg(loader, &state, &mut count, owner, "getOrDefault", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let fallback = args.get(2).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let found = st.maps.get(&handle.0).and_then(|map| map.get(&key)).copied();
            Ok(Some(found.unwrap_or(fallback)))
        });
        reg(loader, &state, &mut count, owner, "containsKey", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let found = st.maps.get(&handle.0).is_some_and(|map| map.contains_key(&key));
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, &state, &mut count, owner, "remove", "(Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let old = st.maps.get_mut(&handle.0).and_then(|map| map.remove(&key));
            Ok(Some(old.unwrap_or(JValue::Null)))
        });
        reg(loader, &state, &mut count, owner, "size", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let size = lock(state).maps.get(&handle.0).map_or(0, HashMap::len);
            Ok(Some(JValue::I32(size as i32)))
        });
        reg(loader, &state, &mut count, owner, "isEmpty", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let empty = lock(state).maps.get(&handle.0).is_none_or(HashMap::is_empty);
            Ok(Some(JValue::I32(i32::from(empty))))
        });
        reg(loader, &state, &mut count, owner, "clear", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            if let Some(map) = st.maps.get_mut(&handle.0) {
                map.clear();
            }
            Ok(None)
        });
    }

    // ---- net/minecraft/resources/ResourceLocation ----
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceLocation", "fromNamespaceAndPath", "(Ljava/lang/String;Ljava/lang/String;)Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let namespace = str_arg(rt, args, 0)?;
        let path = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceLocation", "parse", "(Ljava/lang/String;)Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?;
        let (namespace, path) = match text.split_once(':') {
            Some((ns, path)) => (ns.to_owned(), path.to_owned()),
            None => ("minecraft".to_owned(), text),
        };
        let mut st = lock(state);
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceLocation", "withDefaultNamespace", "(Ljava/lang/String;)Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let path = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_location(rt, &mut st, "minecraft".to_owned(), path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceLocation", "getNamespace", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let ns = lock(state).locations.get(&handle.0).map(|loc| loc.0.clone())
            .ok_or_else(|| "getNamespace on non-ResourceLocation".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(ns))))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceLocation", "getPath", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let path = lock(state).locations.get(&handle.0).map(|loc| loc.1.clone())
            .ok_or_else(|| "getPath on non-ResourceLocation".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(path))))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceLocation", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = lock(state).locations.get(&handle.0)
            .map(|loc| format!("{}:{}", loc.0, loc.1))
            .ok_or_else(|| "toString on non-ResourceLocation".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceLocation", "equals", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).and_then(|value| value.as_ref());
        let st = lock(state);
        let equal = match (st.locations.get(&handle.0), other.and_then(|h| st.locations.get(&h.0))) {
            (Some(a), Some(b)) => a == b,
            _ => other == Some(handle),
        };
        Ok(Some(JValue::I32(i32::from(equal))))
    });

    // ---- net/minecraft/core/BlockPos ----
    reg(loader, &state, &mut count, "net/minecraft/core/BlockPos", "<init>", "(III)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let coords = (i32_arg(args, 1)?, i32_arg(args, 2)?, i32_arg(args, 3)?);
        let mut st = lock(state);
        st.block_positions.insert(handle.0, coords);
        mirror_field(rt, handle, 0, JValue::I32(coords.0));
        mirror_field(rt, handle, 1, JValue::I32(coords.1));
        mirror_field(rt, handle, 2, JValue::I32(coords.2));
        Ok(None)
    });
    for (name, slot) in [("getX", 0_usize), ("getY", 1_usize), ("getZ", 2_usize)] {
        reg(loader, &state, &mut count, "net/minecraft/core/BlockPos", name, "()I", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let coords = pos_of(rt, &st, handle).ok_or_else(|| format!("{name} on non-BlockPos"))?;
            let value = [coords.0, coords.1, coords.2][slot];
            Ok(Some(JValue::I32(value)))
        });
    }
    let blockpos_move = |loader: &mut ModClassLoader, count: &mut usize, name: &str, dx: i32, dy: i32, dz: i32| {
        let name_owned = name.to_owned();
        reg(loader, &state, count, "net/minecraft/core/BlockPos", name, "()Lnet/minecraft/core/BlockPos;", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let (x, y, z) = pos_of(rt, &st, handle).ok_or_else(|| format!("{name_owned} on non-BlockPos"))?;
            let moved = alloc_block_pos(rt, &mut st, (x.wrapping_add(dx), y.wrapping_add(dy), z.wrapping_add(dz)));
            Ok(Some(JValue::Ref(moved)))
        });
    };
    blockpos_move(loader, &mut count, "above", 0, 1, 0);
    blockpos_move(loader, &mut count, "below", 0, -1, 0);
    blockpos_move(loader, &mut count, "north", 0, 0, -1);
    blockpos_move(loader, &mut count, "south", 0, 0, 1);
    blockpos_move(loader, &mut count, "east", 1, 0, 0);
    blockpos_move(loader, &mut count, "west", -1, 0, 0);
    reg(loader, &state, &mut count, "net/minecraft/core/BlockPos", "offset", "(III)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let (x, y, z) = pos_of(rt, &st, handle).ok_or_else(|| "offset on non-BlockPos".to_owned())?;
        let moved = alloc_block_pos(rt, &mut st, (
            x.wrapping_add(i32_arg(args, 1)?),
            y.wrapping_add(i32_arg(args, 2)?),
            z.wrapping_add(i32_arg(args, 3)?),
        ));
        Ok(Some(JValue::Ref(moved)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/BlockPos", "equals", "(Ljava/lang/Object;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).and_then(|value| value.as_ref());
        let st = lock(state);
        let equal = match (pos_of(rt, &st, handle), other.and_then(|h| pos_of(rt, &st, h))) {
            (Some(a), Some(b)) => a == b,
            _ => other == Some(handle),
        };
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/BlockPos", "hashCode", "()I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let (x, y, z) = pos_of(rt, &st, handle).ok_or_else(|| "hashCode on non-BlockPos".to_owned())?;
        Ok(Some(JValue::I32(block_pos_hash(x, y, z))))
    });

    // ---- net/minecraft/world/item/ItemStack ----
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "<init>", "()V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        set_item_count(rt, &mut st, handle, 0);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "<init>", "(Lnet/minecraft/world/item/Item;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        set_item_count(rt, &mut st, handle, 1);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "<init>", "(Lnet/minecraft/world/item/Item;I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let count_value = i32_arg(args, 2)?;
        let mut st = lock(state);
        set_item_count(rt, &mut st, handle, count_value);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "isEmpty", "()Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        Ok(Some(JValue::I32(i32::from(item_count(rt, &st, handle) == 0))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "getCount", "()I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        Ok(Some(JValue::I32(item_count(rt, &st, handle))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "setCount", "(I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let count_value = i32_arg(args, 1)?;
        let mut st = lock(state);
        set_item_count(rt, &mut st, handle, count_value);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "grow", "(I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let delta = i32_arg(args, 1)?;
        let mut st = lock(state);
        let current = item_count(rt, &st, handle);
        set_item_count(rt, &mut st, handle, current.saturating_add(delta));
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "shrink", "(I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let delta = i32_arg(args, 1)?;
        let mut st = lock(state);
        let current = item_count(rt, &st, handle);
        set_item_count(rt, &mut st, handle, current.saturating_sub(delta));
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "getMaxStackSize", "()I", |_, _, _| {
        Ok(Some(JValue::I32(64)))
    });

    // ---- net/minecraft/nbt/CompoundTag ----
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).compound_tags.insert(handle.0, HashMap::new());
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putInt", "(Ljava/lang/String;I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = i32_arg(args, 2)?;
        lock(state).compound_tags.entry(handle.0).or_default().insert(key, TagValue::Int(value));
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getInt", "(Ljava/lang/String;)I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = match st.compound_tags.get(&handle.0).and_then(|tag| tag.get(&key)) {
            Some(TagValue::Int(int_value)) => *int_value,
            _ => 0,
        };
        Ok(Some(JValue::I32(value)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putString", "(Ljava/lang/String;Ljava/lang/String;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = str_arg(rt, args, 2)?;
        lock(state).compound_tags.entry(handle.0).or_default().insert(key, TagValue::Str(value));
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getString", "(Ljava/lang/String;)Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = match st.compound_tags.get(&handle.0).and_then(|tag| tag.get(&key)) {
            Some(TagValue::Str(text)) => text.clone(),
            _ => String::new(),
        };
        Ok(Some(JValue::Ref(rt.heap.alloc_string(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putBoolean", "(Ljava/lang/String;Z)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = i32_arg(args, 2)? != 0;
        lock(state).compound_tags.entry(handle.0).or_default().insert(key, TagValue::Bool(value));
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getBoolean", "(Ljava/lang/String;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = matches!(st.compound_tags.get(&handle.0).and_then(|tag| tag.get(&key)), Some(TagValue::Bool(true)));
        Ok(Some(JValue::I32(i32::from(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "contains", "(Ljava/lang/String;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let found = st.compound_tags.get(&handle.0).is_some_and(|tag| tag.contains_key(&key));
        Ok(Some(JValue::I32(i32::from(found))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "remove", "(Ljava/lang/String;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        if let Some(tag) = st.compound_tags.get_mut(&handle.0) {
            tag.remove(&key);
        }
        Ok(None)
    });

    // ---- net/minecraft/world/level/Level ----
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "isClientSide", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "getGameTime", "()J", |_, rt, _| {
        Ok(Some(JValue::I64(rt.world.current_tick() as i64)))
    });

    // ---- Shim Pack #2: java/lang/Enum ----
    reg(loader, &state, &mut count, "java/lang/Enum", "<init>", "(Ljava/lang/String;I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = str_arg(rt, args, 1)?;
        let ordinal = i32_arg(args, 2)?;
        lock(state).enums.insert(handle.0, (name, ordinal));
        Ok(None)
    });
    reg(loader, &state, &mut count, "java/lang/Enum", "name", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = lock(state).enums.get(&handle.0).map(|e| e.0.clone()).unwrap_or_default();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });
    reg(loader, &state, &mut count, "java/lang/Enum", "ordinal", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let ordinal = lock(state).enums.get(&handle.0).map_or(0, |e| e.1);
        Ok(Some(JValue::I32(ordinal)))
    });
    reg(loader, &state, &mut count, "java/lang/Enum", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = lock(state).enums.get(&handle.0).map(|e| e.0.clone()).unwrap_or_default();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });
    reg(loader, &state, &mut count, "java/lang/Enum", "equals", "(Ljava/lang/Object;)Z", |_, _, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).and_then(|v| v.as_ref());
        Ok(Some(JValue::I32(i32::from(other == Some(handle)))))
    });

    // ---- Shim Pack #2: java/lang/Class ----
    reg(loader, &state, &mut count, "java/lang/Class", "getName", "()Ljava/lang/String;", |_, rt, args| {
        let handle = recv_handle(args)?;
        let field = rt.heap.get_field(handle, 0).map_err(|e| format!("Class name field: {e:?}"))?;
        let name_handle = field.as_ref().ok_or_else(|| "Class name not a ref".to_owned())?;
        let name = rt.heap.java_string(name_handle).map_err(|e| format!("Class name: {e:?}"))?.to_owned();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });
    reg(loader, &state, &mut count, "java/lang/Class", "getSimpleName", "()Ljava/lang/String;", |_, rt, args| {
        let handle = recv_handle(args)?;
        let field = rt.heap.get_field(handle, 0).map_err(|e| format!("Class name field: {e:?}"))?;
        let name_handle = field.as_ref().ok_or_else(|| "Class name not a ref".to_owned())?;
        let name = rt.heap.java_string(name_handle).map_err(|e| format!("Class name: {e:?}"))?.to_owned();
        let simple = name.rsplit(['/', '.']).next().unwrap_or(&name).to_owned();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(simple))))
    });

    // ---- Shim Pack #2: java/util/Arrays ----
    reg(loader, &state, &mut count, "java/util/Arrays", "asList", "([Ljava/lang/Object;)Ljava/util/List;", |state, rt, args| {
        let arr = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "asList arg not array".to_owned())?;
        let len = array_len_of(rt, arr).ok_or_else(|| "asList on non-array".to_owned())?;
        let mut elems = Vec::with_capacity(len);
        for i in 0..len {
            elems.push(array_elem_of(rt, arr, i).unwrap_or(JValue::Null));
        }
        let handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(handle.0, elems);
        Ok(Some(JValue::Ref(handle)))
    });
    for desc in ["([Ljava/lang/Object;I)[Ljava/lang/Object;", "([II)[I"] {
        reg(loader, &state, &mut count, "java/util/Arrays", "copyOf", desc, |_, rt, args| {
            let arr = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "copyOf arg not array".to_owned())?;
            let new_len = i32_arg(args, 1)?;
            if new_len < 0 {
                return Err("copyOf negative length".to_owned());
            }
            let old_len = array_len_of(rt, arr).unwrap_or(0);
            let mut elems = Vec::with_capacity(new_len as usize);
            for i in 0..new_len as usize {
                elems.push(if i < old_len { array_elem_of(rt, arr, i).unwrap_or(JValue::Null) } else { JValue::Null });
            }
            Ok(Some(alloc_object_array(rt, &elems)))
        });
    }

    // ---- Shim Pack #2: java/util/Collections ----
    reg(loader, &state, &mut count, "java/util/Collections", "emptyList", "()Ljava/util/List;", |state, rt, _| {
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        st.lists.insert(handle.0, Vec::new());
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "java/util/Collections", "emptyMap", "()Ljava/util/Map;", |state, rt, _| {
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(crate::heap::CLASS_HASH_MAP, 0);
        st.maps.insert(handle.0, HashMap::new());
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "java/util/Collections", "emptySet", "()Ljava/util/Set;", |state, rt, _| {
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
        st.sets.insert(handle.0, Vec::new());
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "java/util/Collections", "singletonList", "(Ljava/lang/Object;)Ljava/util/List;", |state, rt, args| {
        let value = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        st.lists.insert(handle.0, vec![value]);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "java/util/Collections", "unmodifiableList", "(Ljava/util/List;)Ljava/util/List;", |state, rt, args| {
        let src = args.first().and_then(|v| v.as_ref());
        let snapshot = src.and_then(|h| lock(state).lists.get(&h.0).cloned()).unwrap_or_default();
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        st.lists.insert(handle.0, snapshot);
        Ok(Some(JValue::Ref(handle)))
    });

    // ---- Shim Pack #2: java/util/HashSet & Set ----
    for owner in ["java/util/HashSet", "java/util/Set"] {
        reg(loader, &state, &mut count, owner, "<init>", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).sets.insert(handle.0, Vec::new());
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "add", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let value = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let exists = st
                .sets
                .get(&handle.0)
                .is_some_and(|set| set.iter().any(|v| values_equal(rt, &st, *v, value)));
            if exists {
                return Ok(Some(JValue::I32(0)));
            }
            st.sets.entry(handle.0).or_default().push(value);
            Ok(Some(JValue::I32(1)))
        });
        reg(loader, &state, &mut count, owner, "contains", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let needle = args.get(1).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let found = st.sets.get(&handle.0).is_some_and(|set| set.iter().any(|v| values_equal(rt, &st, *v, needle)));
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, &state, &mut count, owner, "remove", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let needle = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let pos = st
                .sets
                .get(&handle.0)
                .and_then(|set| set.iter().position(|v| values_equal(rt, &st, *v, needle)));
            match pos {
                Some(index) => {
                    if let Some(set) = st.sets.get_mut(&handle.0) {
                        set.remove(index);
                    }
                    Ok(Some(JValue::I32(1)))
                }
                None => Ok(Some(JValue::I32(0))),
            }
        });
        reg(loader, &state, &mut count, owner, "size", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let size = lock(state).sets.get(&handle.0).map_or(0, Vec::len);
            Ok(Some(JValue::I32(size as i32)))
        });
        reg(loader, &state, &mut count, owner, "isEmpty", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let empty = lock(state).sets.get(&handle.0).is_none_or(Vec::is_empty);
            Ok(Some(JValue::I32(i32::from(empty))))
        });
        reg(loader, &state, &mut count, owner, "clear", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            if let Some(set) = st.sets.get_mut(&handle.0) {
                set.clear();
            }
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "iterator", "()Ljava/util/Iterator;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let snapshot = lock(state).sets.get(&handle.0).cloned().unwrap_or_default();
            let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
            lock(state).iterators.insert(iter_handle.0, (snapshot, 0));
            Ok(Some(JValue::Ref(iter_handle)))
        });
    }

    // ---- Shim Pack #2: LinkedHashMap / EnumMap ----
    for owner in ["java/util/LinkedHashMap", "java/util/EnumMap"] {
        reg(loader, &state, &mut count, owner, "<init>", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).maps.insert(handle.0, HashMap::new());
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "<init>", "(Ljava/lang/Class;)V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).maps.insert(handle.0, HashMap::new());
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let value = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let old = st.maps.entry(handle.0).or_default().insert(key, value);
            Ok(Some(old.unwrap_or(JValue::Null)))
        });
        reg(loader, &state, &mut count, owner, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            Ok(Some(st.maps.get(&handle.0).and_then(|m| m.get(&key)).copied().unwrap_or(JValue::Null)))
        });
        reg(loader, &state, &mut count, owner, "containsKey", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let found = st.maps.get(&handle.0).is_some_and(|m| m.contains_key(&key));
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, &state, &mut count, owner, "remove", "(Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let old = st.maps.get_mut(&handle.0).and_then(|m| m.remove(&key));
            Ok(Some(old.unwrap_or(JValue::Null)))
        });
        reg(loader, &state, &mut count, owner, "size", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let size = lock(state).maps.get(&handle.0).map_or(0, HashMap::len);
            Ok(Some(JValue::I32(size as i32)))
        });
        reg(loader, &state, &mut count, owner, "isEmpty", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let empty = lock(state).maps.get(&handle.0).is_none_or(HashMap::is_empty);
            Ok(Some(JValue::I32(i32::from(empty))))
        });
        reg(loader, &state, &mut count, owner, "clear", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            if let Some(map) = st.maps.get_mut(&handle.0) {
                map.clear();
            }
            Ok(None)
        });
    }

    // ---- Shim Pack #2: java/util/function/* (lambda fallbacks; loader intercepts lambda handles) ----
    reg(loader, &state, &mut count, "java/util/function/Supplier", "get", "()Ljava/lang/Object;", |_, _, _| Ok(Some(JValue::Null)));
    reg(loader, &state, &mut count, "java/util/function/Function", "apply", "(Ljava/lang/Object;)Ljava/lang/Object;", |_, _, args| Ok(Some(args.get(1).copied().unwrap_or(JValue::Null))));
    reg(loader, &state, &mut count, "java/util/function/Consumer", "accept", "(Ljava/lang/Object;)V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "java/util/function/Predicate", "test", "(Ljava/lang/Object;)Z", |_, _, _| Ok(Some(JValue::I32(0))));
    reg(loader, &state, &mut count, "java/util/function/BiFunction", "apply", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", |_, _, _| Ok(Some(JValue::Null)));
    reg(loader, &state, &mut count, "java/util/function/Runnable", "run", "()V", |_, _, _| Ok(None));

    // ---- Shim Pack #2: Direction ----
    reg(loader, &state, &mut count, "net/minecraft/core/Direction", "values", "()[Lnet/minecraft/core/Direction;", |state, rt, _| {
        let mut st = lock(state);
        let mut elems = Vec::with_capacity(DIRECTIONS.len());
        for entry in DIRECTIONS {
            elems.push(alloc_direction(rt, &mut st, entry.0));
        }
        Ok(Some(alloc_object_array(rt, &elems)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/Direction", "getOpposite", "()Lnet/minecraft/core/Direction;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let (name, _, _, _, _) = direction_of(&st, handle).ok_or_else(|| "getOpposite on non-Direction".to_owned())?;
        let opposite = DIRECTIONS.iter().find(|e| e.0 == name).map(|e| e.5).unwrap_or("south");
        Ok(Some(alloc_direction(rt, &mut st, opposite)))
    });
    for (method, slot) in [("getStepX", 1_usize), ("getStepY", 2_usize), ("getStepZ", 3_usize)] {
        reg(loader, &state, &mut count, "net/minecraft/core/Direction", method, "()I", move |state, _, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let dir = direction_of(&st, handle).ok_or_else(|| format!("{method} on non-Direction"))?;
            let value = [dir.0.len() as i32, dir.1, dir.2, dir.3, dir.4][slot];
            Ok(Some(JValue::I32(value)))
        });
    }
    reg(loader, &state, &mut count, "net/minecraft/core/Direction", "get3DDataValue", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let dir = direction_of(&st, handle).ok_or_else(|| "get3DDataValue on non-Direction".to_owned())?;
        Ok(Some(JValue::I32(dir.4)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/Direction", "getName", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let dir = direction_of(&st, handle).ok_or_else(|| "getName on non-Direction".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(dir.0))))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/Direction", "name", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let name = direction_of(&st, handle).map_or_else(|| "DOWN".to_owned(), |d| d.0.to_uppercase());
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/Direction", "ordinal", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let dir = direction_of(&st, handle).ok_or_else(|| "ordinal on non-Direction".to_owned())?;
        Ok(Some(JValue::I32(dir.4)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/Direction", "byName", "(Ljava/lang/String;)Lnet/minecraft/core/Direction;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?.to_lowercase();
        let mut st = lock(state);
        if DIRECTIONS.iter().any(|e| e.0 == text) {
            Ok(Some(alloc_direction(rt, &mut st, &text)))
        } else {
            Ok(Some(JValue::Null))
        }
    });

    // ---- Shim Pack #2: Component / MutableComponent ----
    reg(loader, &state, &mut count, "net/minecraft/network/chat/Component", "literal", "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, &state, &mut count, "net/minecraft/network/chat/Component", "translatable", "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, &state, &mut count, "net/minecraft/network/chat/Component", "empty", "()Lnet/minecraft/network/chat/MutableComponent;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, String::new(), &mut st)))
    });
    for owner in ["net/minecraft/network/chat/Component", "net/minecraft/network/chat/MutableComponent"] {
        reg(loader, &state, &mut count, owner, "getString", "()Ljava/lang/String;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let text = lock(state).components.get(&handle.0).cloned().unwrap_or_default();
            Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
        });
        reg(loader, &state, &mut count, owner, "append", "(Ljava/lang/Object;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let fragment = {
                let st = lock(state);
                stringify(rt, &st, args.get(1).copied().unwrap_or(JValue::Null))
            };
            let mut st = lock(state);
            st.components.entry(handle.0).or_default().push_str(&fragment);
            Ok(Some(JValue::Ref(handle)))
        });
    }

    // ---- Shim Pack #2: BlockEntity ----
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntity", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).block_entity_positions.remove(&handle.0);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntity", "getBlockPos", "()Lnet/minecraft/core/BlockPos;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        if let Some(pos) = st.block_entity_positions.get(&handle.0).copied() {
            return Ok(Some(pos));
        }
        let pos = JValue::Ref(alloc_block_pos(rt, &mut st, (0, 0, 0)));
        st.block_entity_positions.insert(handle.0, pos);
        Ok(Some(pos))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntity", "setChanged", "()V", |_, _, _| Ok(None));

    // ---- Shim Pack #2: exceptions ----
    for (owner, _class_id, class_name) in [
        ("java/lang/IllegalArgumentException", SHIM_CLASS_ILLEGAL_ARGUMENT, "java/lang/IllegalArgumentException"),
        ("java/lang/IllegalStateException", SHIM_CLASS_ILLEGAL_STATE, "java/lang/IllegalStateException"),
        ("java/lang/RuntimeException", SHIM_CLASS_RUNTIME, "java/lang/RuntimeException"),
        ("java/lang/NullPointerException", SHIM_CLASS_NULL_POINTER, "java/lang/NullPointerException"),
    ] {
        reg(loader, &state, &mut count, owner, "<init>", "()V", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            st.exceptions.insert(handle.0, (class_name.to_owned(), String::new()));
            let msg = rt.heap.alloc_string(String::new());
            mirror_field(rt, handle, 0, JValue::Ref(msg));
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "<init>", "(Ljava/lang/String;)V", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let message = exception_message_arg(rt, args, 1);
            let mut st = lock(state);
            st.exceptions.insert(handle.0, (class_name.to_owned(), message.clone()));
            let msg = rt.heap.alloc_string(message);
            mirror_field(rt, handle, 0, JValue::Ref(msg));
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "getMessage", "()Ljava/lang/String;", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let message = lock(state).exceptions.get(&handle.0).map_or_else(String::new, |e| e.1.clone());
            Ok(Some(JValue::Ref(rt.heap.alloc_string(message))))
        });
    }

    // ---- Shim Pack #2: external static fields ----
    {
        let dir_desc = "Lnet/minecraft/core/Direction;";
        for (upper, lower) in [("DOWN", "down"), ("UP", "up"), ("NORTH", "north"), ("SOUTH", "south"), ("WEST", "west"), ("EAST", "east")] {
            let captured = state.clone();
            let lower_owned = lower.to_owned();
            loader.register_static_field_factory(
                "net/minecraft/core/Direction",
                upper,
                dir_desc,
                Arc::new(move |rt| {
                    let mut st = lock(&captured);
                    alloc_direction(rt, &mut st, &lower_owned)
                }),
            );
        }
        let captured = state.clone();
        loader.register_static_field_factory(
            "net/minecraft/core/BlockPos",
            "ZERO",
            "Lnet/minecraft/core/BlockPos;",
            Arc::new(move |rt| {
                let mut st = lock(&captured);
                JValue::Ref(alloc_block_pos(rt, &mut st, (0, 0, 0)))
            }),
        );
        let captured = state.clone();
        loader.register_static_field_factory(
            "net/minecraft/world/item/ItemStack",
            "EMPTY",
            "Lnet/minecraft/world/item/ItemStack;",
            Arc::new(move |rt| {
                let mut st = lock(&captured);
                let handle = rt.heap.alloc_instance(crate::heap::CLASS_ITEM_STACK, 2);
                st.item_stacks.insert(handle.0, 0);
                JValue::Ref(handle)
            }),
        );
        for (name, truth) in [("TRUE", 1), ("FALSE", 0)] {
            let captured = state.clone();
            loader.register_static_field_factory(
                "java/lang/Boolean",
                name,
                "Ljava/lang/Boolean;",
                Arc::new(move |rt| {
                    let mut st = lock(&captured);
                    alloc_boxed(rt, &mut st, SHIM_CLASS_BOOLEAN, JValue::I32(truth))
                }),
            );
        }
        let captured = state.clone();
        loader.register_static_field_factory(
            "java/util/Collections",
            "EMPTY_LIST",
            "Ljava/util/List;",
            Arc::new(move |rt| {
                let mut st = lock(&captured);
                let handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
                st.lists.insert(handle.0, Vec::new());
                JValue::Ref(handle)
            }),
        );
        loader.register_static_field("java/lang/Integer", "MAX_VALUE", "I", JValue::I32(i32::MAX));
        loader.register_static_field("java/lang/Integer", "MIN_VALUE", "I", JValue::I32(i32::MIN));
        loader.register_static_field("java/lang/Long", "MAX_VALUE", "J", JValue::I64(i64::MAX));
        loader.register_static_field("java/lang/Long", "MIN_VALUE", "J", JValue::I64(i64::MIN));
    }

    count
}
