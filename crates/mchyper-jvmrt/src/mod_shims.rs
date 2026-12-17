//! Real pure-Rust shims for the top external JDK + Minecraft API
//! surface found in real mod jars, registered on a
//! [`ModClassLoader`] by [`register_default_mod_shims`]. Stateful
//! objects (`StringBuilder`, `ArrayList`, `Iterator`, `HashMap`,
//! `Optional`, `ResourceLocation`, `BlockPos`, `ItemStack`,
//! `CompoundTag`, boxed numerics) keep their mutable state in one
//! shared [`ShimState`] keyed by heap handle; strings live on the
//! runtime heap as usual.

use crate::classloader::{
    ContextShimFn, ModClassLoader, SHIM_CLASS_BLOCK, SHIM_CLASS_BLOCK_ENTITY,
    SHIM_CLASS_BLOCK_POS, SHIM_CLASS_BLOCK_STATE, SHIM_CLASS_BOOLEAN,
    SHIM_CLASS_CHARACTER, SHIM_CLASS_CHAT_FORMATTING, SHIM_CLASS_COLLECTOR, SHIM_CLASS_COMPONENT,
    SHIM_CLASS_DATA_COMPONENT, SHIM_CLASS_DEFERRED_HOLDER, SHIM_CLASS_DEFERRED_REGISTER,
    SHIM_CLASS_DIRECTION, SHIM_CLASS_HASH_SET, SHIM_CLASS_ILLEGAL_ARGUMENT,
    SHIM_CLASS_ILLEGAL_STATE, SHIM_CLASS_INTEGER,
    SHIM_CLASS_ITERATOR, SHIM_CLASS_LONG, SHIM_CLASS_NONNULL_LIST,
    SHIM_CLASS_NULL_POINTER, SHIM_CLASS_OBJECT_ARRAY, SHIM_CLASS_OPTIONAL, SHIM_CLASS_PROPERTY,
    SHIM_CLASS_REGISTRY, SHIM_CLASS_RESOURCE_KEY, SHIM_CLASS_RESOURCE_LOCATION,
    SHIM_CLASS_RUNTIME, SHIM_CLASS_STREAM, SHIM_CLASS_TAG_KEY, SHIM_CLASS_VOXEL_SHAPE,
    SHIM_CLASS_CONSTRUCTOR, SHIM_CLASS_CREATIVE_TAB, SHIM_CLASS_MODEL_LOCATION,
    SHIM_CLASS_EVENT_BUS, SHIM_CLASS_MOD_LIST, SHIM_CLASS_MENU_TYPE,
    SHIM_CLASS_BLOCK_ENTITY_TYPE, SHIM_CLASS_LOGGER,
};
use crate::heap::{ClassId, JValue, ObjHandle};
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
    item_ids: HashMap<i32, JValue>,
    item_components: HashMap<i32, HashMap<String, JValue>>,
    compound_tags: HashMap<i32, HashMap<String, TagValue>>,
    boxed: HashMap<i32, JValue>,
    sets: HashMap<i32, Vec<JValue>>,
    enums: HashMap<i32, (String, i32)>,
    directions: HashMap<i32, (String, i32, i32, i32, i32)>,
    components: HashMap<i32, String>,
    component_styles: HashMap<i32, Vec<JValue>>,
    exceptions: HashMap<i32, (String, String)>,
    block_entity_positions: HashMap<i32, JValue>,
    streams: HashMap<i32, Vec<JValue>>,
    int_streams: HashMap<i32, Vec<i32>>,
    collectors: HashMap<i32, CollectorKind>,
    deferred_registers: HashMap<i32, DeferredRegisterData>,
    deferred_holders: HashMap<i32, DeferredHolderData>,
    resource_keys: HashMap<i32, ResourceKeyData>,
    registries: HashMap<i32, RegistryData>,
    item_handlers: HashMap<i32, Vec<JValue>>,
    block_states: HashMap<i32, BlockStateData>,
    blocks_air: HashMap<i32, bool>,
    levels: HashMap<i32, LevelData>,
    byte_bufs: HashMap<i32, ByteBufState>,
    properties: HashMap<i32, String>,
    chat_formattings: HashMap<i32, (String, i32)>,
    data_components: HashMap<i32, String>,
    tag_keys: HashMap<i32, (String, String, String)>,
    constructors: HashMap<i32, String>,
    model_locations: HashMap<i32, JValue>,
    event_bus_listeners: HashMap<i32, Vec<JValue>>,
    minecraft_singleton: Option<JValue>,
    minecraft_objects: HashMap<String, JValue>,
    mod_list: Option<JValue>,
    loggers: HashMap<i32, String>,
    block_entity_types: HashMap<i32, String>,
}

#[derive(Clone)]
enum CollectorKind {
    ToList,
    ToSet,
    Joining {
        delimiter: String,
        prefix: String,
        suffix: String,
    },
    Counting,
}

#[derive(Clone)]
struct DeferredRegisterData {
    namespace: String,
    registry: String,
    entries: Vec<ObjHandle>,
}

#[derive(Clone)]
struct DeferredHolderData {
    namespace: String,
    path: String,
    registry: String,
    supplier: Option<JValue>,
    value: Option<JValue>,
    bound: bool,
}

#[derive(Clone)]
struct ResourceKeyData {
    registry: String,
    namespace: String,
    path: String,
}

#[derive(Default)]
struct RegistryData {
    id: String,
    entries: HashMap<String, JValue>,
    order: Vec<String>,
}

#[derive(Clone)]
struct BlockStateData {
    block: JValue,
    air: bool,
    props: Vec<(String, JValue, JValue)>,
}

#[derive(Default)]
struct LevelData {
    client_side: bool,
    blocks: HashMap<(i32, i32, i32), JValue>,
    block_entities: HashMap<(i32, i32, i32), JValue>,
    game_time: i64,
}

#[derive(Default)]
struct ByteBufState {
    data: Vec<u8>,
    cursor: usize,
}

impl ByteBufState {
    fn write_varint(&mut self, value: i32) {
        let mut remaining = value as u32;
        loop {
            if remaining & !0x7F == 0 {
                self.data.push(remaining as u8);
                break;
            }
            self.data.push(((remaining & 0x7F) | 0x80) as u8);
            remaining >>= 7;
        }
    }

    fn read_varint(&mut self) -> Result<i32, String> {
        let mut result: u32 = 0;
        let mut shift = 0_u32;
        loop {
            let byte = *self
                .data
                .get(self.cursor)
                .ok_or_else(|| "VarInt read past end of buffer".to_owned())?;
            self.cursor += 1;
            result |= u32::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(result as i32);
            }
            shift += 7;
            if shift >= 35 {
                return Err("VarInt too long".to_owned());
            }
        }
    }

    fn read_exact(&mut self, count: usize) -> Result<Vec<u8>, String> {
        let end = self
            .cursor
            .checked_add(count)
            .ok_or_else(|| "buffer cursor overflow".to_owned())?;
        let slice = self
            .data
            .get(self.cursor..end)
            .ok_or_else(|| {
                format!(
                    "read {count} bytes at cursor {} past end {}",
                    self.cursor,
                    self.data.len()
                )
            })?;
        self.cursor = end;
        Ok(slice.to_vec())
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_exact(1)?[0])
    }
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

#[allow(clippy::too_many_arguments)]
fn reg_ctx<F>(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
    owner: &str,
    name: &str,
    descriptor: &str,
    shim: F,
) where
    F: Fn(&mut ModClassLoader, &Arc<Mutex<ShimState>>, &mut McRuntime, &[JValue]) -> ShimResult
        + Send
        + Sync
        + 'static,
{
    let captured = state.clone();
    let function: ContextShimFn = Arc::new(move |loader, rt, args| {
        shim(loader, &captured, rt, args)
    });
    loader.register_context_shim(owner, name, descriptor, function);
    *count += 1;
}

fn truthy(value: JValue) -> bool {
    match value {
        JValue::Null => false,
        JValue::I32(v) => v != 0,
        JValue::I64(v) => v != 0,
        JValue::F64(v) => v != 0.0,
        JValue::Ref(handle) => !handle.is_null(),
    }
}

fn invoke_object_method(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    target: JValue,
    method: &str,
    descriptor: &str,
    args: &[JValue],
) -> Result<Option<JValue>, String> {
    let handle = target
        .as_ref()
        .filter(|handle| !handle.is_null())
        .ok_or_else(|| format!("{method} target is not an object: {target:?}"))?;
    if loader.lambda_of(handle).is_some() {
        return loader
            .invoke_virtual(handle, method, descriptor, args, rt)
            .map_err(|err| err.to_string());
    }
    match loader.invoke_virtual(handle, method, descriptor, args, rt) {
        Ok(value) => Ok(value),
        Err(err) => {
            if method == "get"
                && descriptor == "()Ljava/lang/Object;"
                && let Ok(value) = loader.invoke_static(
                    "net/neoforged/neoforge/registries/DeferredHolder",
                    "get",
                    "()Ljava/lang/Object;",
                    &[JValue::Ref(handle)],
                    rt,
                )
            {
                return Ok(value);
            }
            Err(err.to_string())
        }
    }
}

fn invoke_function(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    function: JValue,
    value: JValue,
) -> Result<JValue, String> {
    Ok(
        invoke_object_method(
            loader,
            rt,
            function,
            "apply",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[value],
        )?
        .unwrap_or(JValue::Null),
    )
}

fn invoke_bifunction(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    function: JValue,
    lhs: JValue,
    rhs: JValue,
) -> Result<JValue, String> {
    Ok(
        invoke_object_method(
            loader,
            rt,
            function,
            "apply",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            &[lhs, rhs],
        )?
        .unwrap_or(JValue::Null),
    )
}

fn invoke_predicate(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    predicate: JValue,
    value: JValue,
) -> Result<bool, String> {
    let result = invoke_object_method(
        loader,
        rt,
        predicate,
        "test",
        "(Ljava/lang/Object;)Z",
        &[value],
    )?
    .unwrap_or(JValue::I32(0));
    Ok(truthy(result))
}

fn invoke_consumer(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    consumer: JValue,
    value: JValue,
) -> Result<(), String> {
    invoke_object_method(
        loader,
        rt,
        consumer,
        "accept",
        "(Ljava/lang/Object;)V",
        &[value],
    )?;
    Ok(())
}

fn invoke_int_function(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    function: JValue,
    value: i32,
) -> Result<JValue, String> {
    Ok(
        invoke_object_method(
            loader,
            rt,
            function,
            "apply",
            "(I)Ljava/lang/Object;",
            &[JValue::I32(value)],
        )?
        .unwrap_or(JValue::Null),
    )
}

fn invoke_to_int_function(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    function: JValue,
    value: JValue,
) -> Result<i32, String> {
    let result = invoke_object_method(
        loader,
        rt,
        function,
        "applyAsInt",
        "(Ljava/lang/Object;)I",
        &[value],
    )?
    .unwrap_or(JValue::I32(0));
    match result {
        JValue::I32(v) => Ok(v),
        JValue::I64(v) => Ok(v as i32),
        other => Err(format!("ToIntFunction returned {other:?}")),
    }
}

fn invoke_supplier(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    supplier: JValue,
) -> Result<JValue, String> {
    Ok(
        invoke_object_method(
            loader,
            rt,
            supplier,
            "get",
            "()Ljava/lang/Object;",
            &[],
        )?
        .unwrap_or(JValue::Null),
    )
}

fn alloc_stream(
    rt: &mut McRuntime,
    state: &mut ShimState,
    items: Vec<JValue>,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_STREAM, 0);
    state.streams.insert(handle.0, items);
    JValue::Ref(handle)
}

fn alloc_collector(
    rt: &mut McRuntime,
    state: &mut ShimState,
    kind: CollectorKind,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_COLLECTOR, 0);
    state.collectors.insert(handle.0, kind);
    JValue::Ref(handle)
}

fn alloc_boxed_character(rt: &mut McRuntime, state: &mut ShimState, code: i32) -> JValue {
    alloc_boxed(
        rt,
        state,
        SHIM_CLASS_CHARACTER,
        JValue::I32(code & 0xFFFF),
    )
}

fn alloc_resource_key(
    rt: &mut McRuntime,
    state: &mut ShimState,
    registry: String,
    namespace: String,
    path: String,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_RESOURCE_KEY, 0);
    state.resource_keys.insert(
        handle.0,
        ResourceKeyData {
            registry,
            namespace,
            path,
        },
    );
    JValue::Ref(handle)
}

fn alloc_registry(
    rt: &mut McRuntime,
    state: &mut ShimState,
    id: String,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_REGISTRY, 0);
    state.registries.insert(
        handle.0,
        RegistryData {
            id,
            entries: HashMap::new(),
            order: Vec::new(),
        },
    );
    JValue::Ref(handle)
}

fn alloc_property(
    rt: &mut McRuntime,
    state: &mut ShimState,
    name: String,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_PROPERTY, 0);
    state.properties.insert(handle.0, name);
    JValue::Ref(handle)
}

fn alloc_chat_formatting(
    rt: &mut McRuntime,
    state: &mut ShimState,
    name: &str,
) -> JValue {
    let color = match name {
        "BLACK" => 0,
        "DARK_BLUE" => 0x0000AA,
        "DARK_GREEN" => 0x00AA00,
        "DARK_AQUA" => 0x00AAAA,
        "DARK_RED" => 0xAA0000,
        "DARK_PURPLE" => 0xAA00AA,
        "GOLD" => 0xFFAA00,
        "GRAY" => 0xAAAAAA,
        "DARK_GRAY" => 0x555555,
        "BLUE" => 0x5555FF,
        "GREEN" => 0x55FF55,
        "AQUA" => 0x55FFFF,
        "RED" => 0xFF5555,
        "LIGHT_PURPLE" => 0xFF55FF,
        "YELLOW" => 0xFFFF55,
        "WHITE" => 0xFFFFFF,
        _ => -1,
    };
    let handle = rt.heap.alloc_instance(SHIM_CLASS_CHAT_FORMATTING, 0);
    state.chat_formattings.insert(handle.0, (name.to_owned(), color));
    JValue::Ref(handle)
}

fn alloc_data_component(
    rt: &mut McRuntime,
    state: &mut ShimState,
    name: &str,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_DATA_COMPONENT, 0);
    state.data_components.insert(handle.0, name.to_owned());
    JValue::Ref(handle)
}

fn alloc_block_entity(
    rt: &mut McRuntime,
    state: &mut ShimState,
    pos: JValue,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_BLOCK_ENTITY, 0);
    state.block_entity_positions.insert(handle.0, pos);
    JValue::Ref(handle)
}

fn alloc_block_state(
    rt: &mut McRuntime,
    state: &mut ShimState,
    block: JValue,
    air: bool,
    props: Vec<(String, JValue, JValue)>,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_BLOCK_STATE, 0);
    state.block_states.insert(
        handle.0,
        BlockStateData { block, air, props },
    );
    JValue::Ref(handle)
}

fn property_key(state: &ShimState, property: JValue) -> String {
    if let Some(handle) = property.as_ref()
        && let Some(name) = state.properties.get(&handle.0)
    {
        return format!("prop:{name}");
    }
    match property {
        JValue::Ref(handle) if !handle.is_null() => format!("prop_ref:{}", handle.0),
        other => format!("prop_val:{other:?}"),
    }
}

fn item_identity(rt: &McRuntime, state: &ShimState, item: JValue) -> String {
    match item {
        JValue::Null => "null".to_owned(),
        JValue::Ref(handle) => {
            if let Some(text) = heap_string(rt, item) {
                format!("s:{text}")
            } else {
                format!("ref:{}", handle.0)
            }
        }
        other => key_of(rt, state, other),
    }
}

fn item_stack_copy(
    rt: &mut McRuntime,
    state: &mut ShimState,
    source: ObjHandle,
) -> JValue {
    let count = state.item_stacks.get(&source.0).copied().unwrap_or(0);
    let item = state.item_ids.get(&source.0).copied().unwrap_or(JValue::Null);
    let components = state
        .item_components
        .get(&source.0)
        .cloned()
        .unwrap_or_default();
    let handle = rt.heap.alloc_instance(crate::heap::CLASS_ITEM_STACK, 2);
    state.item_stacks.insert(handle.0, count);
    state.item_ids.insert(handle.0, item);
    state.item_components.insert(handle.0, components);
    mirror_field(rt, handle, 0, item);
    mirror_field(rt, handle, 1, JValue::I32(count));
    JValue::Ref(handle)
}

fn alloc_item_stack_with(
    rt: &mut McRuntime,
    state: &mut ShimState,
    item: JValue,
    count: i32,
) -> JValue {
    let handle = rt.heap.alloc_instance(crate::heap::CLASS_ITEM_STACK, 2);
    let clamped = clamp_count(count);
    state.item_stacks.insert(handle.0, clamped);
    state.item_ids.insert(handle.0, item);
    state.item_components.insert(handle.0, HashMap::new());
    mirror_field(rt, handle, 0, item);
    mirror_field(rt, handle, 1, JValue::I32(clamped));
    JValue::Ref(handle)
}

fn empty_item_stack(rt: &mut McRuntime, state: &mut ShimState) -> JValue {
    alloc_item_stack_with(rt, state, JValue::Null, 0)
}

fn handler_slot_limit(_slot: i32) -> i32 {
    64
}

fn alloc_nonnull_list(
    rt: &mut McRuntime,
    state: &mut ShimState,
    items: Vec<JValue>,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_NONNULL_LIST, 0);
    state.lists.insert(handle.0, items);
    JValue::Ref(handle)
}

fn register_component_key(
    rt: &McRuntime,
    state: &ShimState,
    component: JValue,
    fallback: Option<&str>,
) -> String {
    if let Some(handle) = component.as_ref() {
        if let Some(name) = state.data_components.get(&handle.0) {
            return format!("dc:{name}");
        }
        if let Some(name) = state.properties.get(&handle.0) {
            return format!("prop:{name}");
        }
        if let Some(text) = heap_string(rt, component) {
            return format!("s:{text}");
        }
        if let Some(fallback) = fallback {
            return format!("{fallback}:{}", handle.0);
        }
        return format!("ref:{}", handle.0);
    }
    match component {
        JValue::Null => "null".to_owned(),
        other => key_of(rt, state, other),
    }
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
    reg(loader, &state, &mut count, "net/minecraft/core/BlockPos", "relative", "(Lnet/minecraft/core/Direction;)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let dir_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "relative direction missing".to_owned())?;
        let mut st = lock(state);
        let (x, y, z) = pos_of(rt, &st, handle).ok_or_else(|| "relative on non-BlockPos".to_owned())?;
        let dir = direction_of(&st, dir_handle).ok_or_else(|| "relative on non-Direction".to_owned())?;
        let moved = alloc_block_pos(rt, &mut st, (
            x.wrapping_add(dir.1),
            y.wrapping_add(dir.2),
            z.wrapping_add(dir.3),
        ));
        Ok(Some(JValue::Ref(moved)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/BlockPos", "relative", "(Lnet/minecraft/core/Direction;I)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let dir_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "relative direction missing".to_owned())?;
        let distance = i32_arg(args, 2)?;
        let mut st = lock(state);
        let (x, y, z) = pos_of(rt, &st, handle).ok_or_else(|| "relative on non-BlockPos".to_owned())?;
        let dir = direction_of(&st, dir_handle).ok_or_else(|| "relative on non-Direction".to_owned())?;
        let moved = alloc_block_pos(rt, &mut st, (
            x.wrapping_add(dir.1.wrapping_mul(distance)),
            y.wrapping_add(dir.2.wrapping_mul(distance)),
            z.wrapping_add(dir.3.wrapping_mul(distance)),
        ));
        Ok(Some(JValue::Ref(moved)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/BlockPos", "offset", "(Lnet/minecraft/core/Direction;)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let dir_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "offset direction missing".to_owned())?;
        let mut st = lock(state);
        let (x, y, z) = pos_of(rt, &st, handle).ok_or_else(|| "offset on non-BlockPos".to_owned())?;
        let dir = direction_of(&st, dir_handle).ok_or_else(|| "offset on non-Direction".to_owned())?;
        let moved = alloc_block_pos(rt, &mut st, (
            x.wrapping_add(dir.1),
            y.wrapping_add(dir.2),
            z.wrapping_add(dir.3),
        ));
        Ok(Some(JValue::Ref(moved)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/BlockPos", "offset", "(Lnet/minecraft/core/Direction;I)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let dir_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "offset direction missing".to_owned())?;
        let distance = i32_arg(args, 2)?;
        let mut st = lock(state);
        let (x, y, z) = pos_of(rt, &st, handle).ok_or_else(|| "offset on non-BlockPos".to_owned())?;
        let dir = direction_of(&st, dir_handle).ok_or_else(|| "offset on non-Direction".to_owned())?;
        let moved = alloc_block_pos(rt, &mut st, (
            x.wrapping_add(dir.1.wrapping_mul(distance)),
            y.wrapping_add(dir.2.wrapping_mul(distance)),
            z.wrapping_add(dir.3.wrapping_mul(distance)),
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
        st.item_ids.insert(handle.0, JValue::Null);
        st.item_components.insert(handle.0, HashMap::new());
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "<init>", "(Lnet/minecraft/world/item/Item;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let item = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        set_item_count(rt, &mut st, handle, 1);
        st.item_ids.insert(handle.0, item);
        st.item_components.insert(handle.0, HashMap::new());
        mirror_field(rt, handle, 0, item);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "<init>", "(Lnet/minecraft/world/item/Item;I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let item = args.get(1).copied().unwrap_or(JValue::Null);
        let count_value = i32_arg(args, 2)?;
        let mut st = lock(state);
        set_item_count(rt, &mut st, handle, count_value);
        st.item_ids.insert(handle.0, item);
        st.item_components.insert(handle.0, HashMap::new());
        mirror_field(rt, handle, 0, item);
        Ok(None)
    });
    for item_like_desc in [
        "(Lnet/minecraft/world/level/ItemLike;)V",
        "(Lnet/minecraft/core/Holder;)V",
    ] {
        reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "<init>", item_like_desc, |state, rt, args| {
            let handle = recv_handle(args)?;
            let item = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            set_item_count(rt, &mut st, handle, 1);
            st.item_ids.insert(handle.0, item);
            st.item_components.insert(handle.0, HashMap::new());
            mirror_field(rt, handle, 0, item);
            Ok(None)
        });
    }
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
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "getItem", "()Lnet/minecraft/world/item/Item;", |state, _, args| {
        let handle = recv_handle(args)?;
        let item = lock(state).item_ids.get(&handle.0).copied().unwrap_or(JValue::Null);
        Ok(Some(item))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "copy", "()Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        Ok(Some(item_stack_copy(rt, &mut st, handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "copyWithCount", "(I)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let count_value = i32_arg(args, 1)?;
        let mut st = lock(state);
        let copied = item_stack_copy(rt, &mut st, handle);
        if let Some(copied_handle) = copied.as_ref() {
            set_item_count(rt, &mut st, copied_handle, count_value);
        }
        Ok(Some(copied))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "is", "(Lnet/minecraft/world/item/Item;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let item = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let own = st.item_ids.get(&handle.0).copied().unwrap_or(JValue::Null);
        let equal = item_identity(rt, &st, own) == item_identity(rt, &st, item);
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "get", "(Lnet/minecraft/core/component/DataComponentType;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let component = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let found = st.item_components.get(&handle.0).and_then(|map| map.get(&key)).copied();
        Ok(Some(found.unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "set", "(Lnet/minecraft/core/component/DataComponentType;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let component = args.get(1).copied().unwrap_or(JValue::Null);
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let old = st.item_components.entry(handle.0).or_default().insert(key, value);
        Ok(Some(old.unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "has", "(Lnet/minecraft/core/component/DataComponentType;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let component = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let found = st.item_components.get(&handle.0).is_some_and(|map| map.contains_key(&key));
        Ok(Some(JValue::I32(i32::from(found))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "remove", "(Lnet/minecraft/core/component/DataComponentType;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let component = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let old = st.item_components.get_mut(&handle.0).and_then(|map| map.remove(&key));
        Ok(Some(old.unwrap_or(JValue::Null)))
    });
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "has", "(Ljava/util/function/Supplier;)Z", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let component = invoke_supplier(loader, rt, supplier)?;
        let st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let found = st.item_components.get(&handle.0).is_some_and(|map| map.contains_key(&key));
        Ok(Some(JValue::I32(i32::from(found))))
    });
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "get", "(Ljava/util/function/Supplier;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let component = invoke_supplier(loader, rt, supplier)?;
        let st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let found = st.item_components.get(&handle.0).and_then(|map| map.get(&key)).copied();
        Ok(Some(found.unwrap_or(JValue::Null)))
    });
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "set", "(Ljava/util/function/Supplier;Ljava/lang/Object;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        let component = invoke_supplier(loader, rt, supplier)?;
        let mut st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let old = st.item_components.entry(handle.0).or_default().insert(key, value);
        Ok(Some(old.unwrap_or(JValue::Null)))
    });
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "getOrDefault", "(Ljava/util/function/Supplier;Ljava/lang/Object;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let fallback = args.get(2).copied().unwrap_or(JValue::Null);
        let component = invoke_supplier(loader, rt, supplier)?;
        let st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let found = st.item_components.get(&handle.0).and_then(|map| map.get(&key)).copied();
        Ok(Some(found.unwrap_or(fallback)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "isSameItemSameComponents", "(Lnet/minecraft/world/item/ItemStack;Lnet/minecraft/world/item/ItemStack;)Z", |state, rt, args| {
        let lhs = args.first().and_then(|v| v.as_ref());
        let rhs = args.get(1).and_then(|v| v.as_ref());
        let st = lock(state);
        let same = match (lhs, rhs) {
            (Some(a), Some(b)) => {
                let item_a = st.item_ids.get(&a.0).copied().unwrap_or(JValue::Null);
                let item_b = st.item_ids.get(&b.0).copied().unwrap_or(JValue::Null);
                if item_identity(rt, &st, item_a) != item_identity(rt, &st, item_b) {
                    false
                } else {
                    st.item_components.get(&a.0).cloned().unwrap_or_default()
                        == st.item_components.get(&b.0).cloned().unwrap_or_default()
                }
            }
            _ => false,
        };
        Ok(Some(JValue::I32(i32::from(same))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "isSameItem", "(Lnet/minecraft/world/item/ItemStack;Lnet/minecraft/world/item/ItemStack;)Z", |state, rt, args| {
        let lhs = args.first().and_then(|v| v.as_ref());
        let rhs = args.get(1).and_then(|v| v.as_ref());
        let st = lock(state);
        let same = match (lhs, rhs) {
            (Some(a), Some(b)) => {
                let item_a = st.item_ids.get(&a.0).copied().unwrap_or(JValue::Null);
                let item_b = st.item_ids.get(&b.0).copied().unwrap_or(JValue::Null);
                item_identity(rt, &st, item_a) == item_identity(rt, &st, item_b)
            }
            _ => false,
        };
        Ok(Some(JValue::I32(i32::from(same))))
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

    // ---- net/minecraft/world/level/Level (stateful shims in Pack #3) ----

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
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name.replace('/', ".")))))
    });
    reg(loader, &state, &mut count, "java/lang/Class", "getSimpleName", "()Ljava/lang/String;", |_, rt, args| {
        let handle = recv_handle(args)?;
        let field = rt.heap.get_field(handle, 0).map_err(|e| format!("Class name field: {e:?}"))?;
        let name_handle = field.as_ref().ok_or_else(|| "Class name not a ref".to_owned())?;
        let name = rt.heap.java_string(name_handle).map_err(|e| format!("Class name: {e:?}"))?.to_owned();
        let tail = name.rsplit(['/', '.']).next().unwrap_or(&name);
        let simple = tail.rsplit(['$']).next().unwrap_or(tail).to_owned();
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

    // ---- Shim Pack #3: java/util/stream + Collectors ----
    for owner in [
        "java/util/List",
        "java/util/Collection",
        "java/util/ArrayList",
        "java/lang/Iterable",
    ] {
        reg(loader, &state, &mut count, owner, "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let items = st
                .lists
                .get(&handle.0)
                .or_else(|| st.sets.get(&handle.0))
                .cloned()
                .unwrap_or_default();
            drop(st);
            let mut st = lock(state);
            Ok(Some(alloc_stream(rt, &mut st, items)))
        });
    }
    for owner in ["java/util/Set", "java/util/HashSet"] {
        reg(loader, &state, &mut count, owner, "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let items = lock(state).sets.get(&handle.0).cloned().unwrap_or_default();
            let mut st = lock(state);
            Ok(Some(alloc_stream(rt, &mut st, items)))
        });
    }
    reg_ctx(loader, &state, &mut count, "net/minecraft/core/NonNullList", "stream", "()Ljava/util/stream/Stream;", |_loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let items = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, &state, &mut count, "java/util/Arrays", "stream", "([Ljava/lang/Object;)Ljava/util/stream/Stream;", |state, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Arrays.stream arg not array".to_owned())?;
        let len = array_len_of(rt, array).ok_or_else(|| "Arrays.stream on non-array".to_owned())?;
        let mut items = Vec::with_capacity(len);
        for index in 0..len {
            items.push(array_elem_of(rt, array, index).unwrap_or(JValue::Null));
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "empty", "()Ljava/util/stream/Stream;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, Vec::new())))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "of", "([Ljava/lang/Object;)Ljava/util/stream/Stream;", |state, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Stream.of arg not array".to_owned())?;
        let len = array_len_of(rt, array).unwrap_or(0);
        let mut items = Vec::with_capacity(len);
        for index in 0..len {
            items.push(array_elem_of(rt, array, index).unwrap_or(JValue::Null));
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "of", "(Ljava/lang/Object;)Ljava/util/stream/Stream;", |state, rt, args| {
        let item = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, vec![item])))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "concat", "(Ljava/util/stream/Stream;Ljava/util/stream/Stream;)Ljava/util/stream/Stream;", |state, rt, args| {
        let first = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Stream.concat first not stream".to_owned())?;
        let second = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Stream.concat second not stream".to_owned())?;
        let mut st = lock(state);
        let mut items = st.streams.get(&first.0).cloned().ok_or_else(|| "Stream.concat first not stream".to_owned())?;
        items.extend(st.streams.get(&second.0).cloned().ok_or_else(|| "Stream.concat second not stream".to_owned())?);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "map", "(Ljava/util/function/Function;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let function = args.get(1).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.map receiver not stream".to_owned())?;
        let mut mapped = Vec::with_capacity(items.len());
        for item in items {
            mapped.push(invoke_function(loader, rt, function, item)?);
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, mapped)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "filter", "(Ljava/util/function/Predicate;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let predicate = args.get(1).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.filter receiver not stream".to_owned())?;
        let mut kept = Vec::new();
        for item in items {
            if invoke_predicate(loader, rt, predicate, item)? {
                kept.push(item);
            }
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, kept)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "forEach", "(Ljava/util/function/Consumer;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let consumer = args.get(1).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.forEach receiver not stream".to_owned())?;
        for item in items {
            invoke_consumer(loader, rt, consumer, item)?;
        }
        Ok(None)
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "peek", "(Ljava/util/function/Consumer;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let consumer = args.get(1).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.peek receiver not stream".to_owned())?;
        for item in &items {
            invoke_consumer(loader, rt, consumer, *item)?;
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    for (method, mode) in [("anyMatch", 0_u8), ("allMatch", 1_u8), ("noneMatch", 2_u8)] {
        reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", method, "(Ljava/util/function/Predicate;)Z", move |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let predicate = args.get(1).copied().unwrap_or(JValue::Null);
            let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| format!("Stream.{method} receiver not stream"))?;
            let mut matched_any = false;
            let mut all = true;
            for item in items {
                let hit = invoke_predicate(loader, rt, predicate, item)?;
                matched_any |= hit;
                all &= hit;
            }
            let result = match mode {
                0 => matched_any,
                1 => all,
                _ => !matched_any,
            };
            Ok(Some(JValue::I32(i32::from(result))))
        });
    }
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "flatMap", "(Ljava/util/function/Function;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let function = args.get(1).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.flatMap receiver not stream".to_owned())?;
        let mut out = Vec::new();
        for item in items {
            let mapped = invoke_function(loader, rt, function, item)?;
            if let Some(mapped_handle) = mapped.as_ref() {
                let st = lock(state);
                if let Some(inner) = st.streams.get(&mapped_handle.0) {
                    out.extend(inner.iter().copied());
                } else if let Some(inner) = st.lists.get(&mapped_handle.0) {
                    out.extend(inner.iter().copied());
                }
            }
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, out)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "mapToInt", "(Ljava/util/function/ToIntFunction;)Ljava/util/stream/IntStream;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let function = args.get(1).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.mapToInt receiver not stream".to_owned())?;
        let mut ints = Vec::with_capacity(items.len());
        for item in items {
            ints.push(invoke_to_int_function(loader, rt, function, item)?);
        }
        let int_handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_INT_STREAM, 0);
        lock(state).int_streams.insert(int_handle.0, ints);
        Ok(Some(JValue::Ref(int_handle)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "reduce", "(Ljava/lang/Object;Ljava/util/function/BinaryOperator;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let mut accumulator = args.get(1).copied().unwrap_or(JValue::Null);
        let function = args.get(2).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.reduce receiver not stream".to_owned())?;
        for item in items {
            accumulator = invoke_bifunction(loader, rt, function, accumulator, item)?;
        }
        Ok(Some(accumulator))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "reduce", "(Ljava/util/function/BinaryOperator;)Ljava/util/Optional;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let function = args.get(1).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.reduce receiver not stream".to_owned())?;
        let mut iter = items.into_iter();
        let mut accumulator = iter.next();
        if let Some(first) = accumulator {
            accumulator = Some(first);
            for item in iter {
                accumulator = Some(invoke_bifunction(loader, rt, function, accumulator.unwrap_or(JValue::Null), item)?);
            }
        }
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, accumulator)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "findFirst", "()Ljava/util/Optional;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let first = lock(state).streams.get(&handle.0).and_then(|items| items.first().copied());
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, first)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "findAny", "()Ljava/util/Optional;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let first = lock(state).streams.get(&handle.0).and_then(|items| items.first().copied());
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, first)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "count", "()J", |state, _, args| {
        let handle = recv_handle(args)?;
        let len = lock(state).streams.get(&handle.0).map_or(0, Vec::len);
        Ok(Some(JValue::I64(len as i64)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "limit", "(J)Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let limit = i64_arg(args, 1)?.max(0) as usize;
        let mut items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        items.truncate(limit);
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "skip", "(J)Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let skip = i64_arg(args, 1)?.max(0) as usize;
        let items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        let remaining = items.into_iter().skip(skip).collect();
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, remaining)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "sorted", "()Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let mut items = st.streams.get(&handle.0).cloned().unwrap_or_default();
        items.sort_by_key(|value| stringify(rt, &st, *value));
        drop(st);
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "sorted", "(Ljava/util/Comparator;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let comparator = args.get(1).copied().unwrap_or(JValue::Null);
        let mut items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        for i in 1..items.len() {
            let mut j = i;
            while j > 0 {
                let cmp = invoke_object_method(
                    loader,
                    rt,
                    comparator,
                    "compare",
                    "(Ljava/lang/Object;Ljava/lang/Object;)I",
                    &[items[j - 1], items[j]],
                )?
                .unwrap_or(JValue::I32(0));
                if truthy(cmp) && matches!(cmp, JValue::I32(v) if v > 0) {
                    items.swap(j - 1, j);
                    j -= 1;
                } else {
                    break;
                }
            }
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "distinct", "()Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let items = st.streams.get(&handle.0).cloned().unwrap_or_default();
        let mut unique: Vec<JValue> = Vec::new();
        for item in items {
            if !unique.iter().any(|existing| values_equal(rt, &st, *existing, item)) {
                unique.push(item);
            }
        }
        drop(st);
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, unique)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "toList", "()Ljava/util/List;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list_handle.0, items);
        Ok(Some(JValue::Ref(list_handle)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "toArray", "()[Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        Ok(Some(alloc_object_array(rt, &items)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "toArray", "(Ljava/util/function/IntFunction;)[Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let generator = args.get(1).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        if let Ok(result) = invoke_int_function(loader, rt, generator, items.len() as i32)
            && let Some(array_handle) = result.as_ref()
        {
            for (index, value) in items.iter().enumerate() {
                mirror_field(rt, array_handle, index, *value);
            }
            return Ok(Some(result));
        }
        Ok(Some(alloc_object_array(rt, &items)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Stream", "collect", "(Ljava/util/stream/Collector;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let collector_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Stream.collect collector not ref".to_owned())?;
        let items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        let st = lock(state);
        let kind = st.collectors.get(&collector_handle.0).cloned().ok_or_else(|| "Stream.collect unknown collector".to_owned())?;
        let result = match kind {
            CollectorKind::ToList | CollectorKind::ToSet => {
                let to_set = matches!(kind, CollectorKind::ToSet);
                let values = if to_set {
                    let mut unique: Vec<JValue> = Vec::new();
                    for item in &items {
                        if !unique.iter().any(|existing| values_equal(rt, &st, *existing, *item)) {
                            unique.push(*item);
                        }
                    }
                    unique
                } else {
                    items
                };
                if to_set {
                    let set_handle = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
                    drop(st);
                    let mut st = lock(state);
                    st.sets.insert(set_handle.0, values);
                    JValue::Ref(set_handle)
                } else {
                    let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
                    drop(st);
                    let mut st = lock(state);
                    st.lists.insert(list_handle.0, values);
                    JValue::Ref(list_handle)
                }
            }
            CollectorKind::Joining { delimiter, prefix, suffix } => {
                let parts: Vec<String> = items
                    .iter()
                    .map(|item| stringify(rt, &st, *item))
                    .collect();
                drop(st);
                let text = format!("{prefix}{}{suffix}", parts.join(&delimiter));
                JValue::Ref(rt.heap.alloc_string(text))
            }
            CollectorKind::Counting => {
                drop(st);
                JValue::I64(items.len() as i64)
            }
        };
        Ok(Some(result))
    });

    // ---- java/util/stream/Collectors ----
    reg(loader, &state, &mut count, "java/util/stream/Collectors", "toList", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::ToList)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Collectors", "toSet", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::ToSet)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Collectors", "toUnmodifiableList", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::ToList)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Collectors", "toUnmodifiableSet", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::ToSet)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Collectors", "counting", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::Counting)))
    });
    reg(loader, &state, &mut count, "java/util/stream/Collectors", "joining", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::Joining {
            delimiter: String::new(),
            prefix: String::new(),
            suffix: String::new(),
        })))
    });
    reg(loader, &state, &mut count, "java/util/stream/Collectors", "joining", "(Ljava/lang/CharSequence;)Ljava/util/stream/Collector;", |state, rt, args| {
        let handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Collectors.joining arg not ref".to_owned())?;
        let delimiter = heap_string(rt, args[0]).or_else(|| lock(state).builders.get(&handle.0).cloned()).unwrap_or_default();
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::Joining {
            delimiter,
            prefix: String::new(),
            suffix: String::new(),
        })))
    });
    reg(loader, &state, &mut count, "java/util/stream/Collectors", "joining", "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/util/stream/Collector;", |state, rt, args| {
        let read = |index: usize| -> String {
            let Some(value) = args.get(index).copied() else { return String::new(); };
            let Some(handle) = value.as_ref() else { return String::new(); };
            heap_string(rt, value).or_else(|| lock(state).builders.get(&handle.0).cloned()).unwrap_or_default()
        };
        let delimiter = read(1);
        let prefix = read(2);
        let suffix = read(3);
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::Joining { delimiter, prefix, suffix })))
    });

    // ---- Shim Pack #3: java/util/stream/IntStream ----
    reg(loader, &state, &mut count, "java/util/stream/IntStream", "range", "(II)Ljava/util/stream/IntStream;", |state, rt, args| {
        let start = i32_arg(args, 0)?;
        let end = i32_arg(args, 1)?;
        let ints: Vec<i32> = if start < end { (start..end).collect() } else { Vec::new() };
        let handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_INT_STREAM, 0);
        lock(state).int_streams.insert(handle.0, ints);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "java/util/stream/IntStream", "rangeClosed", "(II)Ljava/util/stream/IntStream;", |state, rt, args| {
        let start = i32_arg(args, 0)?;
        let end = i32_arg(args, 1)?;
        let ints: Vec<i32> = if start <= end { (start..=end).collect() } else { Vec::new() };
        let handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_INT_STREAM, 0);
        lock(state).int_streams.insert(handle.0, ints);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "java/util/stream/IntStream", "toArray", "()[I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let ints = lock(state).int_streams.get(&handle.0).cloned().unwrap_or_default();
        let array_handle = rt.heap.alloc_int_array(ints.len());
        for (index, value) in ints.iter().enumerate() {
            let _ = rt.heap.int_array_set(array_handle, index, *value);
        }
        Ok(Some(JValue::Ref(array_handle)))
    });
    reg(loader, &state, &mut count, "java/util/stream/IntStream", "limit", "(J)Ljava/util/stream/IntStream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let limit = i64_arg(args, 1)?.max(0) as usize;
        let mut ints = lock(state).int_streams.get(&handle.0).cloned().unwrap_or_default();
        ints.truncate(limit);
        let out = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_INT_STREAM, 0);
        lock(state).int_streams.insert(out.0, ints);
        Ok(Some(JValue::Ref(out)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/IntStream", "forEach", "(Ljava/util/function/IntConsumer;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let consumer = args.get(1).copied().unwrap_or(JValue::Null);
        let ints = lock(state).int_streams.get(&handle.0).cloned().unwrap_or_default();
        for value in ints {
            invoke_object_method(loader, rt, consumer, "accept", "(I)V", &[JValue::I32(value)])?;
        }
        Ok(None)
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/IntStream", "allMatch", "(Ljava/util/function/IntPredicate;)Z", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let predicate = args.get(1).copied().unwrap_or(JValue::Null);
        let ints = lock(state).int_streams.get(&handle.0).cloned().unwrap_or_default();
        let mut all = true;
        for value in ints {
            let hit = invoke_object_method(loader, rt, predicate, "test", "(I)Z", &[JValue::I32(value)])?.unwrap_or(JValue::I32(0));
            all &= truthy(hit);
        }
        Ok(Some(JValue::I32(i32::from(all))))
    });
    reg_ctx(loader, &state, &mut count, "java/util/stream/IntStream", "mapToObj", "(Ljava/util/function/IntFunction;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let function = args.get(1).copied().unwrap_or(JValue::Null);
        let ints = lock(state).int_streams.get(&handle.0).cloned().unwrap_or_default();
        let mut items = Vec::with_capacity(ints.len());
        for value in ints {
            items.push(invoke_int_function(loader, rt, function, value)?);
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });

    // ---- Shim Pack #3: ResourceKey / Registry / DeferredRegister / DeferredHolder ----
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceKey", "createRegistryKey", "(Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let location = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "createRegistryKey location missing".to_owned())?;
        let mut st = lock(state);
        let (namespace, path) = st.locations.get(&location.0).cloned().ok_or_else(|| "createRegistryKey on non-ResourceLocation".to_owned())?;
        Ok(Some(alloc_resource_key(rt, &mut st, format!("{namespace}:{path}"), namespace, path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceKey", "create", "(Lnet/minecraft/resources/ResourceKey;Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let registry_key = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "ResourceKey.create registry key missing".to_owned())?;
        let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "ResourceKey.create location missing".to_owned())?;
        let mut st = lock(state);
        let registry = st.resource_keys.get(&registry_key.0).map(|key| format!("{}:{}", key.namespace, key.path)).unwrap_or_default();
        let (namespace, path) = st.locations.get(&location.0).cloned().ok_or_else(|| "ResourceKey.create location not ResourceLocation".to_owned())?;
        Ok(Some(alloc_resource_key(rt, &mut st, registry, namespace, path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceKey", "location", "()Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let (namespace, path) = st.resource_keys.get(&handle.0).map(|key| (key.namespace.clone(), key.path.clone())).ok_or_else(|| "location on non-ResourceKey".to_owned())?;
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    for owner in ["net/minecraft/core/Registry", "net/minecraft/core/DefaultedRegistry"] {
        reg(loader, &state, &mut count, owner, "get", "(Lnet/minecraft/resources/ResourceLocation;)Ljava/lang/Object;", |state, _rt, args| {
            let registry = recv_handle(args)?;
            let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Registry.get location missing".to_owned())?;
            let st = lock(state);
            let key_text = st.locations.get(&location.0).map(|(ns, path)| format!("{ns}:{path}")).ok_or_else(|| "Registry.get location not ResourceLocation".to_owned())?;
            let found = st.registries.get(&registry.0).and_then(|reg| reg.entries.get(&key_text)).copied();
            Ok(Some(found.unwrap_or(JValue::Null)))
        });
        reg(loader, &state, &mut count, owner, "containsKey", "(Lnet/minecraft/resources/ResourceLocation;)Z", |state, _rt, args| {
            let registry = recv_handle(args)?;
            let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Registry.containsKey location missing".to_owned())?;
            let st = lock(state);
            let key_text = st.locations.get(&location.0).map(|(ns, path)| format!("{ns}:{path}")).unwrap_or_default();
            let found = st.registries.get(&registry.0).is_some_and(|reg| reg.entries.contains_key(&key_text));
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, &state, &mut count, owner, "containsValue", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let registry = recv_handle(args)?;
            let needle = args.get(1).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let found = st.registries.get(&registry.0).is_some_and(|reg| {
                reg.entries.values().any(|value| values_equal(rt, &st, *value, needle))
            });
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, &state, &mut count, owner, "getKey", "(Ljava/lang/Object;)Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
            let registry = recv_handle(args)?;
            let needle = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let key_text = st.registries.get(&registry.0).and_then(|reg| {
                reg.order.iter().find(|key| {
                    reg.entries.get(*key).is_some_and(|value| values_equal(rt, &st, *value, needle))
                }).cloned()
            });
            match key_text {
                Some(text) => {
                    let (ns, path) = text.split_once(':').map(|(ns, path)| (ns.to_owned(), path.to_owned())).unwrap_or(("minecraft".to_owned(), text));
                    Ok(Some(alloc_location(rt, &mut st, ns, path)))
                }
                None => Err("Registry.getKey value not registered".to_owned()),
            }
        });
        reg(loader, &state, &mut count, owner, "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
            let registry = recv_handle(args)?;
            let items: Vec<JValue> = lock(state).registries.get(&registry.0).map(|reg| reg.order.iter().filter_map(|key| reg.entries.get(key).copied()).collect()).unwrap_or_default();
            let mut st = lock(state);
            Ok(Some(alloc_stream(rt, &mut st, items)))
        });
        reg(loader, &state, &mut count, owner, "getTag", "(Lnet/minecraft/tags/TagKey;)Ljava/util/Optional;", |state, rt, _| {
            let mut st = lock(state);
            Ok(Some(alloc_optional(rt, &mut st, None)))
        });
        reg(loader, &state, &mut count, owner, "wrapAsHolder", "(Ljava/lang/Object;)Lnet/minecraft/core/Holder;", |_, _, args| {
            Ok(Some(args.get(1).copied().unwrap_or(JValue::Null)))
        });
    }
    reg(loader, &state, &mut count, "net/minecraft/core/DefaultedRegistry", "getTagOrEmpty", "(Lnet/minecraft/tags/TagKey;)Ljava/lang/Iterable;", |state, rt, _| {
        let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list_handle.0, Vec::new());
        Ok(Some(JValue::Ref(list_handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/DefaultedRegistry", "key", "()Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let registry = recv_handle(args)?;
        let id = lock(state).registries.get(&registry.0).map(|reg| reg.id.clone()).unwrap_or_else(|| "minecraft:registry".to_owned());
        let (ns, path) = id.split_once(':').map(|(ns, path)| (ns.to_owned(), path.to_owned())).unwrap_or(("minecraft".to_owned(), id));
        let mut st = lock(state);
        Ok(Some(alloc_resource_key(rt, &mut st, format!("{ns}:{path}"), ns, path)))
    });

    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "create", "(Lnet/minecraft/core/Registry;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", |state, rt, args| {
        let registry = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "DeferredRegister.create registry missing".to_owned())?;
        let namespace = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let registry_id = st.registries.get(&registry.0).map(|reg| reg.id.clone()).unwrap_or_else(|| "minecraft:registry".to_owned());
        let handle = rt.heap.alloc_instance(SHIM_CLASS_DEFERRED_REGISTER, 0);
        st.deferred_registers.insert(handle.0, DeferredRegisterData { namespace, registry: registry_id, entries: Vec::new() });
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "create", "(Lnet/minecraft/resources/ResourceKey;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", |state, rt, args| {
        let resource_key = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "DeferredRegister.create key missing".to_owned())?;
        let namespace = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let registry_id = st.resource_keys.get(&resource_key.0).map(|key| key.registry.clone()).unwrap_or_else(|| "minecraft:registry".to_owned());
        let handle = rt.heap.alloc_instance(SHIM_CLASS_DEFERRED_REGISTER, 0);
        st.deferred_registers.insert(handle.0, DeferredRegisterData { namespace, registry: registry_id, entries: Vec::new() });
        Ok(Some(JValue::Ref(handle)))
    });
    for (method, registry_id) in [("createBlocks", "minecraft:block"), ("createItems", "minecraft:item")] {
        reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", method, "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", move |state, rt, args| {
            let namespace = str_arg(rt, args, 0)?;
            let handle = rt.heap.alloc_instance(SHIM_CLASS_DEFERRED_REGISTER, 0);
            lock(state).deferred_registers.insert(handle.0, DeferredRegisterData {
                namespace,
                registry: registry_id.to_owned(),
                entries: Vec::new(),
            });
            Ok(Some(JValue::Ref(handle)))
        });
    }
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "register", "(Ljava/lang/String;Ljava/util/function/Supplier;)Lnet/neoforged/neoforge/registries/DeferredHolder;", |state, rt, args| {
        let register = recv_handle(args)?;
        let path = str_arg(rt, args, 1)?;
        let supplier = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let (namespace, registry_id) = st.deferred_registers.get(&register.0)
            .map(|data| (data.namespace.clone(), data.registry.clone()))
            .ok_or_else(|| "DeferredRegister.register on non-register".to_owned())?;
        let holder = rt.heap.alloc_instance(SHIM_CLASS_DEFERRED_HOLDER, 0);
        st.deferred_holders.insert(holder.0, DeferredHolderData {
            namespace: namespace.clone(),
            path: path.clone(),
            registry: registry_id.clone(),
            supplier: Some(supplier),
            value: None,
            bound: true,
        });
        if let Some(data) = st.deferred_registers.get_mut(&register.0) {
            data.entries.push(holder);
        }
        let key_text = format!("{namespace}:{path}");
        for registry in st.registries.values_mut() {
            if registry.id == registry_id {
                registry.order.push(key_text.clone());
                registry.entries.insert(key_text.clone(), JValue::Ref(holder));
            }
        }
        Ok(Some(JValue::Ref(holder)))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "register", "(Lnet/neoforged/bus/api/IEventBus;)V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "getEntries", "()Ljava/util/Collection;", |state, rt, args| {
        let register = recv_handle(args)?;
        let entries: Vec<JValue> = lock(state).deferred_registers.get(&register.0).map(|data| data.entries.iter().map(|handle| JValue::Ref(*handle)).collect()).unwrap_or_default();
        let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list_handle.0, entries);
        Ok(Some(JValue::Ref(list_handle)))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "get", "()Ljava/util/function/Supplier;", |_, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::Ref(handle)))
    });
    reg_ctx(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredHolder", "get", "()Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let data = lock(state).deferred_holders.get(&handle.0).cloned().ok_or_else(|| "DeferredHolder.get on non-holder".to_owned())?;
        if let Some(value) = data.value {
            return Ok(Some(value));
        }
        if let Some(supplier) = data.supplier {
            let value = invoke_supplier(loader, rt, supplier)?;
            if let Some(holder) = lock(state).deferred_holders.get_mut(&handle.0) {
                holder.value = Some(value);
            }
            return Ok(Some(value));
        }
        Ok(Some(JValue::Null))
    });
    reg_ctx(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredHolder", "value", "()Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let data = lock(state).deferred_holders.get(&handle.0).cloned().ok_or_else(|| "DeferredHolder.value on non-holder".to_owned())?;
        if let Some(value) = data.value {
            return Ok(Some(value));
        }
        if let Some(supplier) = data.supplier {
            let value = invoke_supplier(loader, rt, supplier)?;
            if let Some(holder) = lock(state).deferred_holders.get_mut(&handle.0) {
                holder.value = Some(value);
            }
            return Ok(Some(value));
        }
        Ok(Some(JValue::Null))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredHolder", "isBound", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let bound = lock(state).deferred_holders.get(&handle.0).is_some_and(|data| data.bound || data.value.is_some());
        Ok(Some(JValue::I32(i32::from(bound))))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredHolder", "getId", "()Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let (namespace, path) = lock(state).deferred_holders.get(&handle.0).map(|data| (data.namespace.clone(), data.path.clone())).ok_or_else(|| "DeferredHolder.getId on non-holder".to_owned())?;
        let mut st = lock(state);
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredHolder", "getKey", "()Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let data = lock(state).deferred_holders.get(&handle.0).cloned().ok_or_else(|| "DeferredHolder.getKey on non-holder".to_owned())?;
        let mut st = lock(state);
        Ok(Some(alloc_resource_key(rt, &mut st, data.registry, data.namespace, data.path)))
    });

    // ---- Shim Pack #3: IItemHandler / ItemStackHandler ----
    for owner in [
        "net/neoforged/neoforge/items/IItemHandler",
        "net/neoforged/neoforge/items/IItemHandlerModifiable",
        "net/neoforged/neoforge/items/ItemStackHandler",
    ] {
        reg(loader, &state, &mut count, owner, "<init>", "()V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let empty = empty_item_stack(rt, &mut st);
            st.item_handlers.insert(handle.0, vec![empty; 9]);
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "<init>", "(I)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let size = i32_arg(args, 1)?.max(0) as usize;
            let mut st = lock(state);
            let empty = empty_item_stack(rt, &mut st);
            st.item_handlers.insert(handle.0, vec![empty; size]);
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "<init>", "(Lnet/minecraft/core/NonNullList;)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let source = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "ItemStackHandler nonnull list missing".to_owned())?;
            let mut slots = lock(state).lists.get(&source.0).cloned().unwrap_or_default();
            let empty = {
                let mut st = lock(state);
                empty_item_stack(rt, &mut st)
            };
            if slots.is_empty() {
                slots = vec![empty; 9];
            }
            lock(state).item_handlers.insert(handle.0, slots);
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "getSlots", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let slots = lock(state).item_handlers.get(&handle.0).map_or(0, Vec::len);
            Ok(Some(JValue::I32(slots as i32)))
        });
        reg(loader, &state, &mut count, owner, "getSlotLimit", "(I)I", |state, _, args| {
            let handle = recv_handle(args)?;
            let slot = i32_arg(args, 1)?;
            let limit = if slot >= 0 && lock(state).item_handlers.get(&handle.0).is_some_and(|slots| (slot as usize) < slots.len()) {
                handler_slot_limit(slot)
            } else {
                0
            };
            Ok(Some(JValue::I32(limit)))
        });
        reg(loader, &state, &mut count, owner, "getStackInSlot", "(I)Lnet/minecraft/world/item/ItemStack;", |state, _rt, args| {
            let handle = recv_handle(args)?;
            let slot = i32_arg(args, 1)?;
            if slot < 0 {
                return Err("getStackInSlot negative slot".to_owned());
            }
            let st = lock(state);
            let stack = st.item_handlers.get(&handle.0).and_then(|slots| slots.get(slot as usize).copied());
            Ok(Some(stack.unwrap_or(JValue::Null)))
        });
        reg(loader, &state, &mut count, owner, "setStackInSlot", "(ILnet/minecraft/world/item/ItemStack;)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let slot = i32_arg(args, 1)?;
            let stack = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let slots = st.item_handlers.get_mut(&handle.0).ok_or_else(|| "setStackInSlot on non-handler".to_owned())?;
            if slot < 0 || slot as usize >= slots.len() {
                return Err(format!("setStackInSlot slot {slot} out of bounds"));
            }
            slots[slot as usize] = stack;
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "isItemValid", "(ILnet/minecraft/world/item/ItemStack;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let slot = i32_arg(args, 1)?;
            let stack = args.get(2).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let in_range = st.item_handlers.get(&handle.0).is_some_and(|slots| slot >= 0 && (slot as usize) < slots.len());
            let non_empty = stack.as_ref().is_some_and(|h| st.item_stacks.get(&h.0).copied().unwrap_or(0) > 0);
            let _ = rt;
            Ok(Some(JValue::I32(i32::from(in_range && non_empty))))
        });
        reg(loader, &state, &mut count, owner, "insertItem", "(ILnet/minecraft/world/item/ItemStack;Z)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let slot = i32_arg(args, 1)?;
            let incoming = args.get(2).copied().unwrap_or(JValue::Null);
            let simulate = i32_arg(args, 3)? != 0;
            let incoming_handle = incoming.as_ref().ok_or_else(|| "insertItem stack missing".to_owned())?;
            let mut st = lock(state);
            let incoming_count = st.item_stacks.get(&incoming_handle.0).copied().unwrap_or(0);
            if incoming_count <= 0 {
                let empty = empty_item_stack(rt, &mut st);
                return Ok(Some(empty));
            }
            let incoming_item = st.item_ids.get(&incoming_handle.0).copied().unwrap_or(JValue::Null);
            let slots = st.item_handlers.get(&handle.0).cloned().ok_or_else(|| "insertItem on non-handler".to_owned())?;
            if slot < 0 || slot as usize >= slots.len() {
                return Err(format!("insertItem slot {slot} out of bounds"));
            }
            let existing = slots[slot as usize];
            let existing_handle = existing.as_ref();
            let existing_count = existing_handle.and_then(|h| st.item_stacks.get(&h.0).copied()).unwrap_or(0);
            let existing_item = existing_handle.and_then(|h| st.item_ids.get(&h.0).copied()).unwrap_or(JValue::Null);
            if existing_count > 0 && item_identity(rt, &st, existing_item) != item_identity(rt, &st, incoming_item) {
                let remainder = item_stack_copy(rt, &mut st, incoming_handle);
                return Ok(Some(remainder));
            }
            let limit = handler_slot_limit(slot);
            let capacity = (limit - existing_count).max(0);
            let moved = incoming_count.min(capacity);
            let remainder_count = incoming_count - moved;
            if !simulate && moved > 0 {
                if existing_count > 0 {
                    if let Some(existing_handle) = existing_handle {
                        set_item_count(rt, &mut st, existing_handle, existing_count + moved);
                    }
                } else {
                    let replacement = alloc_item_stack_with(rt, &mut st, incoming_item, moved);
                    if let Some(slots) = st.item_handlers.get_mut(&handle.0) {
                        slots[slot as usize] = replacement;
                    }
                }
                set_item_count(rt, &mut st, incoming_handle, remainder_count);
            }
            let remainder = item_stack_copy(rt, &mut st, incoming_handle);
            if let Some(rem_handle) = remainder.as_ref() {
                set_item_count(rt, &mut st, rem_handle, remainder_count);
            }
            Ok(Some(remainder))
        });
        reg(loader, &state, &mut count, owner, "extractItem", "(IIZ)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let slot = i32_arg(args, 1)?;
            let amount = i32_arg(args, 2)?;
            let simulate = i32_arg(args, 3)? != 0;
            let mut st = lock(state);
            let slots = st.item_handlers.get(&handle.0).cloned().ok_or_else(|| "extractItem on non-handler".to_owned())?;
            if slot < 0 || slot as usize >= slots.len() {
                return Err(format!("extractItem slot {slot} out of bounds"));
            }
            let Some(existing) = slots[slot as usize].as_ref() else {
                let empty = empty_item_stack(rt, &mut st);
                return Ok(Some(empty));
            };
            let existing_count = st.item_stacks.get(&existing.0).copied().unwrap_or(0);
            let extracted = existing_count.min(amount.max(0));
            if extracted <= 0 {
                let empty = empty_item_stack(rt, &mut st);
                return Ok(Some(empty));
            }
            let extracted_stack = item_stack_copy(rt, &mut st, existing);
            if let Some(extracted_handle) = extracted_stack.as_ref() {
                set_item_count(rt, &mut st, extracted_handle, extracted);
            }
            if !simulate {
                let remaining = existing_count - extracted;
                set_item_count(rt, &mut st, existing, remaining);
                if remaining == 0 {
                    let empty = empty_item_stack(rt, &mut st);
                    if let Some(slots) = st.item_handlers.get_mut(&handle.0) {
                        slots[slot as usize] = empty;
                    }
                }
            }
            Ok(Some(extracted_stack))
        });
    }

    // ---- Shim Pack #3: net/minecraft/core/NonNullList ----
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "withSize", "(ILjava/lang/Object;)Lnet/minecraft/core/NonNullList;", |state, rt, args| {
        let size = i32_arg(args, 0)?.max(0) as usize;
        let element = args.get(1).copied().unwrap_or(JValue::Null);
        let handle = rt.heap.alloc_instance(SHIM_CLASS_NONNULL_LIST, 0);
        lock(state).lists.insert(handle.0, vec![element; size]);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "create", "()Lnet/minecraft/core/NonNullList;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_nonnull_list(rt, &mut st, Vec::new())))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "of", "(Ljava/lang/Object;[Ljava/lang/Object;)Lnet/minecraft/core/NonNullList;", |state, rt, args| {
        let array = args.get(1).and_then(|v| v.as_ref());
        let mut items = Vec::new();
        if let Some(array) = array {
            let len = array_len_of(rt, array).unwrap_or(0);
            for index in 0..len {
                items.push(array_elem_of(rt, array, index).unwrap_or(JValue::Null));
            }
        }
        let mut st = lock(state);
        Ok(Some(alloc_nonnull_list(rt, &mut st, items)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "get", "(I)Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)?;
        let st = lock(state);
        let value = st.lists.get(&handle.0).and_then(|list| list.get(usize::try_from(index).ok()?)).copied().ok_or_else(|| format!("NonNullList index {index} out of bounds"))?;
        Ok(Some(value))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "set", "(ILjava/lang/Object;)Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)?;
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let slot = st.lists.get_mut(&handle.0).and_then(|list| list.get_mut(usize::try_from(index).ok()?)).ok_or_else(|| format!("NonNullList index {index} out of bounds"))?;
        let old = *slot;
        *slot = value;
        Ok(Some(old))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "size", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let size = lock(state).lists.get(&handle.0).map_or(0, Vec::len);
        Ok(Some(JValue::I32(size as i32)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "clear", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        if let Some(list) = st.lists.get_mut(&handle.0) {
            list.clear();
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "iterator", "()Ljava/util/Iterator;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let snapshot = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
        let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
        lock(state).iterators.insert(iter_handle.0, (snapshot, 0));
        Ok(Some(JValue::Ref(iter_handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "isEmpty", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let empty = lock(state).lists.get(&handle.0).is_none_or(Vec::is_empty);
        Ok(Some(JValue::I32(i32::from(empty))))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "add", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = args.get(1).copied().unwrap_or(JValue::Null);
        lock(state).lists.entry(handle.0).or_default().push(value);
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, &state, &mut count, "net/minecraft/core/NonNullList", "addAll", "(Ljava/util/Collection;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let source = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "NonNullList.addAll source missing".to_owned())?;
        let mut st = lock(state);
        let additions = st.lists.get(&source.0).cloned().unwrap_or_default();
        let list = st.lists.entry(handle.0).or_default();
        let changed = !additions.is_empty();
        list.extend(additions);
        Ok(Some(JValue::I32(i32::from(changed))))
    });

    // ---- Shim Pack #3: BlockState / Property / Block ----
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/properties/BooleanProperty", "create", "(Ljava/lang/String;)Lnet/minecraft/world/level/block/state/properties/BooleanProperty;", |state, rt, args| {
        let name = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_property(rt, &mut st, name)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/properties/DirectionProperty", "create", "(Ljava/lang/String;[Lnet/minecraft/core/Direction;)Lnet/minecraft/world/level/block/state/properties/DirectionProperty;", |state, rt, args| {
        let name = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_property(rt, &mut st, name)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/properties/Property", "getName", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = lock(state).properties.get(&handle.0).cloned().ok_or_else(|| "Property.getName on non-property".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/Block", "<init>", "(Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;)V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/Block", "defaultBlockState", "()Lnet/minecraft/world/level/block/state/BlockState;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let air = lock(state).blocks_air.get(&handle.0).copied().unwrap_or(false);
        let mut st = lock(state);
        Ok(Some(alloc_block_state(rt, &mut st, JValue::Ref(handle), air, Vec::new())))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/Block", "getDescriptionId", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = match lock(state).blocks_air.get(&handle.0).copied() {
            Some(true) => "block.minecraft.air".to_owned(),
            _ => format!("block.object.{}", handle.0),
        };
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/Block", "getName", "()Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = match lock(state).blocks_air.get(&handle.0).copied() {
            Some(true) => "block.minecraft.air".to_owned(),
            _ => format!("block.object.{}", handle.0),
        };
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "<init>", "()V", |state, _rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        st.block_states.insert(handle.0, BlockStateData { block: JValue::Null, air: true, props: Vec::new() });
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "getBlock", "()Lnet/minecraft/world/level/block/Block;", |state, _, args| {
        let handle = recv_handle(args)?;
        let block = lock(state).block_states.get(&handle.0).map(|data| data.block).unwrap_or(JValue::Null);
        Ok(Some(block))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "isAir", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let air = lock(state).block_states.get(&handle.0).is_some_and(|data| data.air);
        Ok(Some(JValue::I32(i32::from(air))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "getValue", "(Lnet/minecraft/world/level/block/state/properties/Property;)Ljava/lang/Comparable;", |state, _, args| {
        let handle = recv_handle(args)?;
        let property = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let key = property_key(&st, property);
        let value = st.block_states.get(&handle.0).and_then(|data| data.props.iter().find(|(k, _, _)| *k == key).map(|(_, _, v)| *v)).unwrap_or(JValue::Null);
        Ok(Some(value))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "setValue", "(Lnet/minecraft/world/level/block/state/properties/Property;Ljava/lang/Comparable;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let property = args.get(1).copied().unwrap_or(JValue::Null);
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let data = st.block_states.get(&handle.0).cloned().ok_or_else(|| "BlockState.setValue on non-state".to_owned())?;
        let key = property_key(&st, property);
        let mut props = data.props.clone();
        if let Some(entry) = props.iter_mut().find(|(k, _, _)| *k == key) {
            entry.2 = value;
        } else {
            props.push((key, property, value));
        }
        Ok(Some(alloc_block_state(rt, &mut st, data.block, data.air, props)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "is", "(Lnet/minecraft/world/level/block/Block;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let block = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let own = st.block_states.get(&handle.0).map(|data| data.block).unwrap_or(JValue::Null);
        let equal = item_identity(rt, &st, own) == item_identity(rt, &st, block);
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "hasProperty", "(Lnet/minecraft/world/level/block/state/properties/Property;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let property = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let key = property_key(&st, property);
        let found = st.block_states.get(&handle.0).is_some_and(|data| data.props.iter().any(|(k, _, _)| *k == key));
        Ok(Some(JValue::I32(i32::from(found))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "getProperties", "()Ljava/util/Collection;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let props: Vec<JValue> = lock(state).block_states.get(&handle.0).map(|data| data.props.iter().map(|(_, p, _)| *p).collect()).unwrap_or_default();
        let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list_handle.0, props);
        Ok(Some(JValue::Ref(list_handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "getLightEmission", "(Lnet/minecraft/world/level/block/BlockGetter;Lnet/minecraft/core/BlockPos;)I", |_, _, _| Ok(Some(JValue::I32(0))));

    // ---- Shim Pack #3: Level / LevelAccessor / BlockEntity ----
    let level_state_getter = |state: &Arc<Mutex<ShimState>>, rt: &mut McRuntime, args: &[JValue]| -> ShimResult {
        let level_handle = recv_handle(args)?;
        let pos_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Level.getBlockState pos missing".to_owned())?;
        let mut st = lock(state);
        let coords = pos_of(rt, &st, pos_handle).ok_or_else(|| "Level.getBlockState pos not BlockPos".to_owned())?;
        if let Some(value) = st.levels.get(&level_handle.0).and_then(|level| level.blocks.get(&coords)).copied() {
            return Ok(Some(value));
        }
        let air = alloc_block_state(rt, &mut st, JValue::Null, true, Vec::new());
        st.levels.entry(level_handle.0).or_default().blocks.insert(coords, air);
        Ok(Some(air))
    };
    let level_block_entity_getter = |state: &Arc<Mutex<ShimState>>, rt: &mut McRuntime, args: &[JValue]| -> ShimResult {
        let level_handle = recv_handle(args)?;
        let pos_value = args.get(1).copied().unwrap_or(JValue::Null);
        let pos_handle = pos_value.as_ref().ok_or_else(|| "Level.getBlockEntity pos missing".to_owned())?;
        let mut st = lock(state);
        let coords = pos_of(rt, &st, pos_handle).ok_or_else(|| "Level.getBlockEntity pos not BlockPos".to_owned())?;
        if let Some(value) = st.levels.get(&level_handle.0).and_then(|level| level.block_entities.get(&coords)).copied() {
            return Ok(Some(value));
        }
        let entity = alloc_block_entity(rt, &mut st, pos_value);
        st.levels.entry(level_handle.0).or_default().block_entities.insert(coords, entity);
        Ok(Some(entity))
    };
    for owner in [
        "net/minecraft/world/level/Level",
        "net/minecraft/world/level/LevelAccessor",
        "net/minecraft/world/level/BlockGetter",
        "net/minecraft/server/level/ServerLevel",
        "net/minecraft/client/multiplayer/ClientLevel",
    ] {
        {
            let captured = state.clone();
            let f = level_state_getter;
            reg(loader, &state, &mut count, owner, "getBlockState", "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;", move |_state, rt, args| f(&captured, rt, args));
        }
        {
            let captured = state.clone();
            let f = level_block_entity_getter;
            reg(loader, &state, &mut count, owner, "getBlockEntity", "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/entity/BlockEntity;", move |_state, rt, args| f(&captured, rt, args));
        }
    }
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "isClientSide", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let client = lock(state).levels.get(&handle.0).is_some_and(|level| level.client_side);
        Ok(Some(JValue::I32(i32::from(client))))
    });
    for owner in [
        "net/minecraft/world/level/LevelAccessor",
        "net/minecraft/world/level/BlockGetter",
    ] {
        reg(loader, &state, &mut count, owner, "isClientSide", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let client = lock(state).levels.get(&handle.0).is_some_and(|level| level.client_side);
            Ok(Some(JValue::I32(i32::from(client))))
        });
    }
    reg(loader, &state, &mut count, "net/minecraft/client/multiplayer/ClientLevel", "isClientSide", "()Z", |_, _, _| Ok(Some(JValue::I32(1))));
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "getGameTime", "()J", |state, rt, args| {
        let handle = recv_handle(args)?;
        let tick = lock(state).levels.get(&handle.0).map_or_else(|| rt.world.current_tick() as i64, |level| level.game_time);
        Ok(Some(JValue::I64(tick)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "setBlockAndUpdate", "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)Z", |state, rt, args| {
        let level_handle = recv_handle(args)?;
        let pos_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Level.setBlockAndUpdate pos missing".to_owned())?;
        let block_state = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let coords = pos_of(rt, &st, pos_handle).ok_or_else(|| "Level.setBlockAndUpdate pos not BlockPos".to_owned())?;
        st.levels.entry(level_handle.0).or_default().blocks.insert(coords, block_state);
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "setBlock", "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;I)Z", |state, rt, args| {
        let level_handle = recv_handle(args)?;
        let pos_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Level.setBlock pos missing".to_owned())?;
        let block_state = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let coords = pos_of(rt, &st, pos_handle).ok_or_else(|| "Level.setBlock pos not BlockPos".to_owned())?;
        st.levels.entry(level_handle.0).or_default().blocks.insert(coords, block_state);
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "removeBlockEntity", "(Lnet/minecraft/core/BlockPos;)V", |state, rt, args| {
        let level_handle = recv_handle(args)?;
        let pos_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Level.removeBlockEntity pos missing".to_owned())?;
        let mut st = lock(state);
        let coords = pos_of(rt, &st, pos_handle).ok_or_else(|| "Level.removeBlockEntity pos not BlockPos".to_owned())?;
        if let Some(level) = st.levels.get_mut(&level_handle.0) {
            level.block_entities.remove(&coords);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "isLoaded", "(Lnet/minecraft/core/BlockPos;)Z", |_, _, _| Ok(Some(JValue::I32(1))));
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "hasNeighborSignal", "(Lnet/minecraft/core/BlockPos;)Z", |_, _, _| Ok(Some(JValue::I32(0))));
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "registryAccess", "()Lnet/minecraft/core/RegistryAccess;", |_, _, _| Ok(Some(JValue::Null)));
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntity", "getBlockState", "()Lnet/minecraft/world/level/block/state/BlockState;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let pos = st.block_entity_positions.get(&handle.0).copied().unwrap_or(JValue::Null);
        st.block_states.entry(handle.0).or_insert_with(|| BlockStateData { block: pos, air: true, props: Vec::new() });
        Ok(Some(alloc_block_state(rt, &mut st, pos, true, Vec::new())))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntity", "getLevel", "()Lnet/minecraft/world/level/Level;", |_, _, _| Ok(Some(JValue::Null)));

    // ---- Shim Pack #3: MutableComponent styles/append + ChatFormatting ----
    for owner in ["net/minecraft/network/chat/Component", "net/minecraft/network/chat/MutableComponent"] {
        reg(loader, &state, &mut count, owner, "append", "(Lnet/minecraft/network/chat/Component;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let fragment = {
                let st = lock(state);
                stringify(rt, &st, args.get(1).copied().unwrap_or(JValue::Null))
            };
            let mut st = lock(state);
            st.components.entry(handle.0).or_default().push_str(&fragment);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "append", "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let fragment = str_arg(rt, args, 1)?;
            let mut st = lock(state);
            st.components.entry(handle.0).or_default().push_str(&fragment);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "withStyle", "(Lnet/minecraft/ChatFormatting;)Lnet/minecraft/network/chat/MutableComponent;", |state, _, args| {
            let handle = recv_handle(args)?;
            let formatting = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            st.component_styles.entry(handle.0).or_default().push(formatting);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "withStyle", "(Lnet/minecraft/network/chat/Style;)Lnet/minecraft/network/chat/MutableComponent;", |state, _, args| {
            let handle = recv_handle(args)?;
            let style = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            st.component_styles.entry(handle.0).or_default().push(style);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "setStyle", "(Lnet/minecraft/network/chat/Style;)Lnet/minecraft/network/chat/MutableComponent;", |state, _, args| {
            let handle = recv_handle(args)?;
            let style = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            st.component_styles.insert(handle.0, vec![style]);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "copy", "()Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let text = st.components.get(&handle.0).cloned().unwrap_or_default();
            let styles = st.component_styles.get(&handle.0).cloned().unwrap_or_default();
            drop(st);
            let mut st = lock(state);
            let copy = alloc_component(rt, text, &mut st);
            if let Some(copy_handle) = copy.as_ref() {
                st.component_styles.insert(copy_handle.0, styles);
            }
            Ok(Some(copy))
        });
    }
    reg(loader, &state, &mut count, "net/minecraft/network/chat/Component", "translatable", "(Ljava/lang/String;[Ljava/lang/Object;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
        let key = str_arg(rt, args, 0)?;
        let array = args.get(1).and_then(|v| v.as_ref());
        let mut text = key;
        if let Some(array) = array {
            let len = array_len_of(rt, array).unwrap_or(0);
            if len > 0 {
                let st = lock(state);
                let mut parts = Vec::with_capacity(len);
                for index in 0..len {
                    parts.push(stringify(rt, &st, array_elem_of(rt, array, index).unwrap_or(JValue::Null)));
                }
                text.push(' ');
                text.push_str(&parts.join(","));
            }
        }
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, &state, &mut count, "net/minecraft/ChatFormatting", "getColor", "()Ljava/lang/Integer;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let color = lock(state).chat_formattings.get(&handle.0).map(|(_, color)| *color).unwrap_or(-1);
        if color < 0 {
            return Ok(Some(JValue::Null));
        }
        let mut st = lock(state);
        Ok(Some(alloc_boxed(rt, &mut st, SHIM_CLASS_INTEGER, JValue::I32(color))))
    });

    // ---- Shim Pack #3: FriendlyByteBuf / RegistryFriendlyByteBuf ----
    for owner in [
        "net/minecraft/network/FriendlyByteBuf",
        "net/minecraft/network/RegistryFriendlyByteBuf",
    ] {
        reg(loader, &state, &mut count, owner, "<init>", "()V", |state, rt, args| {
            let handle = recv_handle(args)?;
            lock(state).byte_bufs.insert(handle.0, ByteBufState::default());
            let _ = rt;
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "<init>", "(Lio/netty/buffer/ByteBuf;Lnet/minecraft/core/RegistryAccess;)V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).byte_bufs.insert(handle.0, ByteBufState::default());
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "writeInt", "(I)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = i32_arg(args, 1)?;
            lock(state).byte_bufs.entry(handle.0).or_default().data.extend_from_slice(&value.to_be_bytes());
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "readInt", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let bytes = st.byte_bufs.entry(handle.0).or_default().read_exact(4)?;
            Ok(Some(JValue::I32(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))))
        });
        reg(loader, &state, &mut count, owner, "writeVarInt", "(I)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = i32_arg(args, 1)?;
            lock(state).byte_bufs.entry(handle.0).or_default().write_varint(value);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "readVarInt", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = lock(state).byte_bufs.entry(handle.0).or_default().read_varint()?;
            Ok(Some(JValue::I32(value)))
        });
        reg(loader, &state, &mut count, owner, "writeLong", "(J)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = i64_arg(args, 1)?;
            lock(state).byte_bufs.entry(handle.0).or_default().data.extend_from_slice(&value.to_be_bytes());
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "readLong", "()J", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let bytes = st.byte_bufs.entry(handle.0).or_default().read_exact(8)?;
            Ok(Some(JValue::I64(i64::from_be_bytes(bytes.try_into().map_err(|_| "bad long bytes".to_owned())?))))
        });
        reg(loader, &state, &mut count, owner, "writeBoolean", "(Z)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = if i32_arg(args, 1)? != 0 { 1_u8 } else { 0_u8 };
            lock(state).byte_bufs.entry(handle.0).or_default().data.push(value);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "readBoolean", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = lock(state).byte_bufs.entry(handle.0).or_default().read_u8()?;
            Ok(Some(JValue::I32(i32::from(value != 0))))
        });
        reg(loader, &state, &mut count, owner, "writeByte", "(I)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = i32_arg(args, 1)? as u8;
            lock(state).byte_bufs.entry(handle.0).or_default().data.push(value);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "readByte", "()B", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = lock(state).byte_bufs.entry(handle.0).or_default().read_u8()?;
            Ok(Some(JValue::I32(i32::from(value as i8))))
        });
        reg(loader, &state, &mut count, owner, "writeUtf", "(Ljava/lang/String;)Lnet/minecraft/network/FriendlyByteBuf;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let text = str_arg(rt, args, 1)?;
            let bytes = text.as_bytes();
            let mut st = lock(state);
            let buf = st.byte_bufs.entry(handle.0).or_default();
            buf.write_varint(bytes.len() as i32);
            buf.data.extend_from_slice(bytes);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "readUtf", "()Ljava/lang/String;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let (length, bytes) = {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(handle.0).or_default();
                let length = buf.read_varint()?.max(0) as usize;
                let bytes = buf.read_exact(length)?;
                (length, bytes)
            };
            let _ = length;
            let text = String::from_utf8(bytes).map_err(|err| format!("readUtf bad utf8: {err}"))?;
            Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
        });
        reg(loader, &state, &mut count, owner, "writeBlockPos", "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/network/FriendlyByteBuf;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let pos_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "writeBlockPos pos missing".to_owned())?;
            let coords = {
                let st = lock(state);
                pos_of(rt, &st, pos_handle).ok_or_else(|| "writeBlockPos pos not BlockPos".to_owned())?
            };
            let mut st = lock(state);
            let buf = st.byte_bufs.entry(handle.0).or_default();
            buf.data.extend_from_slice(&(coords.0 as i64).to_be_bytes());
            buf.data.extend_from_slice(&(coords.1 as i64).to_be_bytes());
            buf.data.extend_from_slice(&(coords.2 as i64).to_be_bytes());
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "readBlockPos", "()Lnet/minecraft/core/BlockPos;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let coords = {
                let buf = st.byte_bufs.entry(handle.0).or_default();
                let bx = buf.read_exact(8)?;
                let by = buf.read_exact(8)?;
                let bz = buf.read_exact(8)?;
                (
                    i64::from_be_bytes(bx.try_into().map_err(|_| "bad blockpos x".to_owned())?) as i32,
                    i64::from_be_bytes(by.try_into().map_err(|_| "bad blockpos y".to_owned())?) as i32,
                    i64::from_be_bytes(bz.try_into().map_err(|_| "bad blockpos z".to_owned())?) as i32,
                )
            };
            let moved = alloc_block_pos(rt, &mut st, coords);
            Ok(Some(JValue::Ref(moved)))
        });
    }

    // ---- Shim Pack #3: java/lang/Record / Character / Enum.valueOf ----
    reg(loader, &state, &mut count, "java/lang/Record", "<init>", "()V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "java/lang/Character", "valueOf", "(C)Ljava/lang/Character;", |state, rt, args| {
        let code = i32_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_boxed_character(rt, &mut st, code)))
    });
    reg(loader, &state, &mut count, "java/lang/Character", "charValue", "()C", |state, rt, args| {
        let st = lock(state);
        let inner = boxed_inner(rt, &st, args.first().copied().unwrap_or(JValue::Null))?;
        match inner {
            JValue::I32(value) => Ok(Some(JValue::I32(value & 0xFFFF))),
            JValue::I64(value) => Ok(Some(JValue::I32((value as i32) & 0xFFFF))),
            other => Err(format!("charValue on {other:?}")),
        }
    });
    reg(loader, &state, &mut count, "java/lang/Character", "isDigit", "(I)Z", |_, _, args| {
        let code = i32_arg(args, 0)?;
        let is_digit = u32::try_from(code).ok().and_then(char::from_u32).is_some_and(|ch| ch.is_numeric());
        Ok(Some(JValue::I32(i32::from(is_digit))))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/Enum", "valueOf", "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;", |loader, _state, rt, args| {
        let class_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Enum.valueOf class missing".to_owned())?;
        let name = str_arg(rt, args, 1)?;
        let class_name = loader.class_name_of_object(class_handle).ok_or_else(|| "Enum.valueOf on non-Class".to_owned())?.to_owned();
        loader.ensure_initialized(&class_name, rt).map_err(|err| err.to_string())?;
        match loader.get_static(&class_name, &name) {
            Some(value) => Ok(Some(value)),
            None => Err(format!("Enum constant {class_name}.{name} not found")),
        }
    });

    // ---- Shim Pack #3: Optional higher-order methods ----
    reg_ctx(loader, &state, &mut count, "java/util/Optional", "map", "(Ljava/util/function/Function;)Ljava/util/Optional;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let function = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        let mapped = match inner {
            Some(value) => Some(invoke_function(loader, rt, function, value)?),
            None => None,
        };
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, mapped)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/Optional", "filter", "(Ljava/util/function/Predicate;)Ljava/util/Optional;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let predicate = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        let kept = match inner {
            Some(value) if invoke_predicate(loader, rt, predicate, value)? => Some(value),
            _ => None,
        };
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, kept)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/Optional", "ifPresent", "(Ljava/util/function/Consumer;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let consumer = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        if let Some(value) = inner {
            invoke_consumer(loader, rt, consumer, value)?;
        }
        Ok(None)
    });
    reg_ctx(loader, &state, &mut count, "java/util/Optional", "flatMap", "(Ljava/util/function/Function;)Ljava/util/Optional;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let function = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        let mapped = match inner {
            Some(value) => {
                let result = invoke_function(loader, rt, function, value)?;
                result.as_ref().and_then(|h| lock(state).optionals.get(&h.0).copied().flatten())
            }
            None => None,
        };
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, mapped)))
    });
    reg_ctx(loader, &state, &mut count, "java/util/Optional", "orElseGet", "(Ljava/util/function/Supplier;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        match inner {
            Some(value) => Ok(Some(value)),
            None => Ok(Some(invoke_supplier(loader, rt, supplier)?)),
        }
    });
    reg_ctx(loader, &state, &mut count, "java/util/Optional", "orElseThrow", "(Ljava/util/function/Supplier;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        match inner {
            Some(value) => Ok(Some(value)),
            None => {
                let _ = invoke_supplier(loader, rt, supplier)?;
                Err("NoSuchElementException".to_owned())
            }
        }
    });
    reg(loader, &state, &mut count, "java/util/Optional", "orElseThrow", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        match lock(state).optionals.get(&handle.0).copied().flatten() {
            Some(value) => Ok(Some(value)),
            None => Err("NoSuchElementException".to_owned()),
        }
    });
    reg(loader, &state, &mut count, "java/util/Optional", "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items: Vec<JValue> = lock(state).optionals.get(&handle.0).copied().flatten().into_iter().collect();
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, &state, &mut count, "java/util/Optional", "or", "(Ljava/util/function/Supplier;)Ljava/util/Optional;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        let mut st = lock(state);
        if inner.is_some() {
            return Ok(Some(alloc_optional(rt, &mut st, inner)));
        }
        let _ = supplier;
        Ok(Some(alloc_optional(rt, &mut st, None)))
    });
    reg(loader, &state, &mut count, "java/util/EnumSet", "of", "(Ljava/lang/Enum;)Ljava/util/EnumSet;", |state, rt, args| {
        let value = args.first().copied().unwrap_or(JValue::Null);
        let set_handle = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
        lock(state).sets.insert(set_handle.0, vec![value]);
        Ok(Some(JValue::Ref(set_handle)))
    });
    reg(loader, &state, &mut count, "java/util/EnumSet", "of", "(Ljava/lang/Enum;[Ljava/lang/Enum;)Ljava/util/EnumSet;", |state, rt, args| {
        let mut values = vec![args.first().copied().unwrap_or(JValue::Null)];
        if let Some(array) = args.get(1).and_then(|v| v.as_ref()) {
            let len = array_len_of(rt, array).unwrap_or(0);
            for index in 0..len {
                values.push(array_elem_of(rt, array, index).unwrap_or(JValue::Null));
            }
        }
        let set_handle = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
        lock(state).sets.insert(set_handle.0, values);
        Ok(Some(JValue::Ref(set_handle)))
    });
    reg(loader, &state, &mut count, "java/util/EnumSet", "noneOf", "(Ljava/lang/Class;)Ljava/util/EnumSet;", |state, rt, _| {
        let set_handle = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
        lock(state).sets.insert(set_handle.0, Vec::new());
        Ok(Some(JValue::Ref(set_handle)))
    });

    // ---- Shim Pack #3: VoxelShape / Block box / Shapes / properties ----
    reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/VoxelShape", "optimize", "()Lnet/minecraft/world/phys/shapes/VoxelShape;", |state, rt, args| {
        let handle = recv_handle(args)?;
        if rt.heap.class_id_of(handle) == Some(SHIM_CLASS_VOXEL_SHAPE) {
            return Ok(Some(JValue::Ref(handle)));
        }
        let shape = rt.heap.alloc_instance(SHIM_CLASS_VOXEL_SHAPE, 0);
        let _ = state;
        Ok(Some(JValue::Ref(shape)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/VoxelShape", "toAabbs", "()Ljava/util/List;", |state, rt, args| {
        let _ = recv_handle(args)?;
        let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list_handle.0, Vec::new());
        Ok(Some(JValue::Ref(list_handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/VoxelShape", "closestPointTo", "(Lnet/minecraft/world/phys/Vec3;)Ljava/util/Optional;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, None)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/Block", "box", "(DDDDDD)Lnet/minecraft/world/phys/shapes/VoxelShape;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_VOXEL_SHAPE, 0))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/Shapes", "empty", "()Lnet/minecraft/world/phys/shapes/VoxelShape;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_VOXEL_SHAPE, 0))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/Shapes", "block", "()Lnet/minecraft/world/phys/shapes/VoxelShape;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_VOXEL_SHAPE, 0))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/Shapes", "box", "(DDDDDD)Lnet/minecraft/world/phys/shapes/VoxelShape;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_VOXEL_SHAPE, 0))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/Shapes", "create", "(Lnet/minecraft/world/phys/AABB;)Lnet/minecraft/world/phys/shapes/VoxelShape;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_VOXEL_SHAPE, 0))))
    });
    for method in ["or", "joinUnoptimized"] {
        reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/Shapes", method, "(Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/world/phys/shapes/VoxelShape;)Lnet/minecraft/world/phys/shapes/VoxelShape;", |_, rt, _| {
            Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_VOXEL_SHAPE, 0))))
        });
    }
    for method in ["or", "joinUnoptimized"] {
        reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/Shapes", method, "(Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/world/phys/shapes/BooleanOp;)Lnet/minecraft/world/phys/shapes/VoxelShape;", |_, rt, _| {
            Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_VOXEL_SHAPE, 0))))
        });
    }
    reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/Shapes", "joinIsNotEmpty", "(Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/world/phys/shapes/VoxelShape;Lnet/minecraft/world/phys/shapes/BooleanOp;)Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/phys/shapes/VoxelShape", "forAllEdges", "(Lnet/minecraft/world/phys/shapes/Shapes$DoubleLineConsumer;)V", |_, _, _| Ok(None));

    reg(loader, &state, &mut count, "net/minecraft/world/item/Item$Properties", "<init>", "()V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let _ = state;
        let _ = rt;
        let _ = handle;
        Ok(None)
    });
    for (method, desc) in [
        ("stacksTo", "(I)Lnet/minecraft/world/item/Item$Properties;"),
        ("durability", "(I)Lnet/minecraft/world/item/Item$Properties;"),
        ("fireResistant", "()Lnet/minecraft/world/item/Item$Properties;"),
        ("component", "(Ljava/util/function/Supplier;Ljava/lang/Object;)Lnet/minecraft/world/item/Item$Properties;"),
    ] {
        reg(loader, &state, &mut count, "net/minecraft/world/item/Item$Properties", method, desc, |_, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::Ref(handle)))
        });
    }
    reg(loader, &state, &mut count, "net/minecraft/world/item/Item", "<init>", "(Lnet/minecraft/world/item/Item$Properties;)V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "net/minecraft/world/item/BlockItem", "<init>", "(Lnet/minecraft/world/level/block/Block;Lnet/minecraft/world/item/Item$Properties;)V", |_, _, _| Ok(None));
    for owner in [
        "net/minecraft/world/level/block/state/BlockBehaviour$Properties",
        "net/minecraft/world/item/Item$Properties",
    ] {
        reg(loader, &state, &mut count, owner, "of", "()Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;", |state, rt, _| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            let _ = state;
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "ofFullCopy", "(Lnet/minecraft/world/level/block/state/BlockBehaviour;)Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;", |_, rt, _| {
            Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
        });
        for method in ["mapColor", "strength", "sound", "pushReaction", "noOcclusion", "isViewBlocking", "requiresCorrectToolForDrops", "destroyTime", "explosionResistance"] {
            let desc = match method {
                "mapColor" => "(Lnet/minecraft/world/level/material/MapColor;)Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;",
                "strength" | "destroyTime" | "explosionResistance" => "(F)Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;",
                "sound" => "(Lnet/minecraft/world/level/block/SoundType;)Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;",
                "pushReaction" => "(Lnet/minecraft/world/level/material/PushReaction;)Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;",
                "isViewBlocking" => "(Lnet/minecraft/world/level/block/state/BlockBehaviour$StatePredicate;)Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;",
                _ => "()Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;",
            };
            reg(loader, &state, &mut count, owner, method, desc, |_, _, args| {
                let handle = recv_handle(args)?;
                Ok(Some(JValue::Ref(handle)))
            });
        }
    }
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/properties/Property", "getName", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = lock(state).properties.get(&handle.0).cloned().unwrap_or_default();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });

    // ---- Shim Pack #3: DataComponentType builder / TagKey / tags ----
    reg(loader, &state, &mut count, "net/minecraft/core/component/DataComponentType", "builder", "()Lnet/minecraft/core/component/DataComponentType$Builder;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_data_component(rt, &mut st, &format!("custom#{}", rt.heap.live_count()))))
    });
    for method in ["persistent", "networkSynchronized"] {
        let desc = if method == "persistent" {
            "(Lcom/mojang/serialization/Codec;)Lnet/minecraft/core/component/DataComponentType$Builder;"
        } else {
            "(Lnet/minecraft/network/codec/StreamCodec;)Lnet/minecraft/core/component/DataComponentType$Builder;"
        };
        reg(loader, &state, &mut count, "net/minecraft/core/component/DataComponentType$Builder", method, desc, |_, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::Ref(handle)))
        });
    }
    reg(loader, &state, &mut count, "net/minecraft/core/component/DataComponentType$Builder", "build", "()Lnet/minecraft/core/component/DataComponentType;", |_, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/tags/TagKey", "create", "(Lnet/minecraft/resources/ResourceKey;Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/tags/TagKey;", |state, rt, args| {
        let registry_key = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "TagKey.create registry key missing".to_owned())?;
        let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "TagKey.create location missing".to_owned())?;
        let mut st = lock(state);
        let registry = st.resource_keys.get(&registry_key.0).map(|key| format!("{}:{}", key.namespace, key.path)).unwrap_or_else(|| "minecraft:registry".to_owned());
        let (namespace, path) = st.locations.get(&location.0).cloned().ok_or_else(|| "TagKey.create location not ResourceLocation".to_owned())?;
        let handle = rt.heap.alloc_instance(SHIM_CLASS_TAG_KEY, 0);
        st.tag_keys.insert(handle.0, (registry, namespace, path));
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/tags/TagKey", "location", "()Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let (_, namespace, path) = st.tag_keys.get(&handle.0).cloned().ok_or_else(|| "TagKey.location on non-TagKey".to_owned())?;
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    for owner in [
        "net/minecraft/tags/ItemTags",
        "net/minecraft/tags/BlockTags",
        "net/minecraft/tags/FluidTags",
    ] {
        reg(loader, &state, &mut count, owner, "create", "(Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/tags/TagKey;", |state, rt, args| {
            let location = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "TagKey.create location missing".to_owned())?;
            let mut st = lock(state);
            let (namespace, path) = st.locations.get(&location.0).cloned().ok_or_else(|| "TagKey.create location not ResourceLocation".to_owned())?;
            let registry = owner.rsplit('/').next().unwrap_or("tags").to_owned();
            let handle = rt.heap.alloc_instance(SHIM_CLASS_TAG_KEY, 0);
            st.tag_keys.insert(handle.0, (registry, namespace, path));
            Ok(Some(JValue::Ref(handle)))
        });
    }

    // ---- Shim Pack #3: math / creative tab / level resource / packets / reflection / loader misc ----
    reg(loader, &state, &mut count, "net/minecraft/util/Mth", "color", "(FFF)I", |_, _, args| {
        let f64_at = |index: usize| -> f64 {
            match args.get(index) {
                Some(JValue::F64(v)) => *v,
                Some(JValue::I32(v)) => f64::from(*v),
                Some(JValue::I64(v)) => *v as f64,
                _ => 0.0,
            }
        };
        let to_channel = |value: f64| -> u32 { ((value.clamp(0.0, 1.0) * 255.0).floor() as i32 & 0xFF) as u32 };
        let r = to_channel(f64_at(0));
        let g = to_channel(f64_at(1));
        let b = to_channel(f64_at(2));
        Ok(Some(JValue::I32(((r << 16) | (g << 8) | b) as i32)))
    });
    reg(loader, &state, &mut count, "net/minecraft/util/Mth", "hsvToRgb", "(FFF)I", |_, _, args| {
        let f64_at = |index: usize| -> f64 {
            match args.get(index) {
                Some(JValue::F64(v)) => *v,
                Some(JValue::I32(v)) => f64::from(*v),
                Some(JValue::I64(v)) => *v as f64,
                _ => 0.0,
            }
        };
        let h = f64_at(0).rem_euclid(1.0);
        let s = f64_at(1).clamp(0.0, 1.0);
        let v = f64_at(2).clamp(0.0, 1.0);
        let i = (h * 6.0).floor();
        let f = h * 6.0 - i;
        let p = v * (1.0 - s);
        let q = v * (1.0 - f * s);
        let t = v * (1.0 - (1.0 - f) * s);
        let (r, g, b) = match i as i32 % 6 {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };
        let channel = |value: f64| -> i32 { ((value * 255.0).floor() as i32).clamp(0, 255) };
        Ok(Some(JValue::I32((channel(r) << 16) | (channel(g) << 8) | channel(b))))
    });
    reg(loader, &state, &mut count, "net/minecraft/util/Mth", "ceil", "(D)I", |_, _, args| {
        let value = match args.first() {
            Some(JValue::F64(v)) => *v,
            Some(JValue::I32(v)) => f64::from(*v),
            Some(JValue::I64(v)) => *v as f64,
            _ => 0.0,
        };
        Ok(Some(JValue::I32(value.ceil() as i32)))
    });
    reg(loader, &state, &mut count, "net/minecraft/util/Mth", "sqrt", "(F)F", |_, _, args| {
        let value = match args.first() {
            Some(JValue::F64(v)) => f64::from(*v as f32),
            Some(JValue::I32(v)) => f64::from(*v),
            Some(JValue::I64(v)) => *v as f64,
            _ => 0.0,
        };
        Ok(Some(JValue::F64(value.sqrt())))
    });
    reg(loader, &state, &mut count, "net/minecraft/util/FastColor$ARGB32", "color", "(III)I", |_, _, args| {
        let r = i32_arg(args, 0)? & 0xFF;
        let g = i32_arg(args, 1)? & 0xFF;
        let b = i32_arg(args, 2)? & 0xFF;
        Ok(Some(JValue::I32((0xFF00_0000_u32 | ((r as u32) << 16) | ((g as u32) << 8) | b as u32) as i32)))
    });
    reg(loader, &state, &mut count, "net/minecraft/util/FastColor$ARGB32", "opaque", "(I)I", |_, _, args| {
        Ok(Some(JValue::I32(i32_arg(args, 0)? | 0xFF00_0000_u32 as i32)))
    });
    reg(loader, &state, &mut count, "java/lang/System", "currentTimeMillis", "()J", |_, rt, _| {
        Ok(Some(JValue::I64(rt.world.current_tick().saturating_mul(50) as i64)))
    });
    reg(loader, &state, &mut count, "net/minecraft/network/protocol/common/custom/CustomPacketPayload$Type", "<init>", "(Lnet/minecraft/resources/ResourceLocation;)V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "net/minecraft/world/level/storage/LevelResource", "<init>", "(Ljava/lang/String;)V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "net/minecraft/client/resources/model/ModelResourceLocation", "standalone", "(Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/client/resources/model/ModelResourceLocation;", |state, rt, args| {
        let location = args.first().copied().unwrap_or(JValue::Null);
        let handle = rt.heap.alloc_instance(SHIM_CLASS_MODEL_LOCATION, 0);
        lock(state).model_locations.insert(handle.0, location);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/client/resources/model/ModelManager", "getModel", "(Lnet/minecraft/client/resources/model/ModelResourceLocation;)Lnet/minecraft/client/resources/model/BakedModel;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/CreativeModeTab", "builder", "()Lnet/minecraft/world/item/CreativeModeTab$Builder;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_CREATIVE_TAB, 0))))
    });
    for (method, desc) in [
        ("icon", "(Ljava/util/function/Supplier;)Lnet/minecraft/world/item/CreativeModeTab$Builder;"),
        ("displayItems", "(Lnet/minecraft/world/item/CreativeModeTab$DisplayItemsGenerator;)Lnet/minecraft/world/item/CreativeModeTab$Builder;"),
        ("title", "(Lnet/minecraft/network/chat/Component;)Lnet/minecraft/world/item/CreativeModeTab$Builder;"),
    ] {
        reg(loader, &state, &mut count, "net/minecraft/world/item/CreativeModeTab$Builder", method, desc, |_, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::Ref(handle)))
        });
    }
    reg(loader, &state, &mut count, "net/minecraft/world/item/CreativeModeTab$Builder", "build", "()Lnet/minecraft/world/item/CreativeModeTab;", |_, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/CreativeModeTab$Output", "accept", "(Lnet/minecraft/world/item/ItemStack;)V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntityType$Builder", "of", "(Lnet/minecraft/world/level/block/entity/BlockEntityType$BlockEntitySupplier;[Lnet/minecraft/world/level/block/Block;)Lnet/minecraft/world/level/block/entity/BlockEntityType$Builder;", |state, rt, args| {
        let supplier = args.first().copied().unwrap_or(JValue::Null);
        let handle = rt.heap.alloc_instance(SHIM_CLASS_BLOCK_ENTITY_TYPE, 0);
        lock(state).block_entity_types.insert(handle.0, format!("{supplier:?}"));
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntityType$Builder", "build", "(Lcom/mojang/datafixers/types/Type;)Lnet/minecraft/world/level/block/entity/BlockEntityType;", |_, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntity", "<init>", "(Lnet/minecraft/world/level/block/entity/BlockEntityType;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let pos = args.get(2).copied().unwrap_or(JValue::Null);
        let _ = rt;
        lock(state).block_entity_positions.insert(handle.0, pos);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/common/extensions/IMenuTypeExtension", "create", "(Lnet/neoforged/neoforge/network/IContainerFactory;)Lnet/minecraft/world/inventory/MenuType;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_MENU_TYPE, 0))))
    });

    // ---- Shim Pack #3: reflection / logging / mod list / event bus / minecraft singleton ----
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "getDeclaredConstructor", "([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;", |loader, state, rt, args| {
        let class_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "getDeclaredConstructor class missing".to_owned())?;
        let class_name = loader.class_name_of_object(class_handle).ok_or_else(|| "getDeclaredConstructor on non-Class".to_owned())?.to_owned();
        let constructor = rt.heap.alloc_instance(SHIM_CLASS_CONSTRUCTOR, 0);
        lock(state).constructors.insert(constructor.0, class_name);
        Ok(Some(JValue::Ref(constructor)))
    });
    reg(loader, &state, &mut count, "java/lang/Class", "getDeclaredFields", "()[Ljava/lang/reflect/Field;", |_, rt, _| {
        Ok(Some(alloc_object_array(rt, &[])))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/reflect/Constructor", "newInstance", "([Ljava/lang/Object;)Ljava/lang/Object;", |loader, state, rt, args| {
        let constructor_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Constructor.newInstance ctor missing".to_owned())?;
        let class_name = lock(state).constructors.get(&constructor_handle.0).cloned().ok_or_else(|| "Constructor.newInstance on non-Constructor".to_owned())?;
        let mut setup_args: Vec<JValue> = Vec::new();
        if let Some(array) = args.get(1).and_then(|v| v.as_ref()) {
            let len = array_len_of(rt, array).unwrap_or(0);
            for index in 0..len {
                setup_args.push(array_elem_of(rt, array, index).unwrap_or(JValue::Null));
            }
        }
        let descriptor = format!("({})V", "Ljava/lang/Object;".repeat(setup_args.len()));
        let instance = loader.new_instance(&class_name, rt).map_err(|err| err.to_string())?;
        loader.invoke_virtual(instance, "<init>", &descriptor, &setup_args, rt).map_err(|err| err.to_string())?;
        Ok(Some(JValue::Ref(instance)))
    });
    reg(loader, &state, &mut count, "org/apache/logging/log4j/LogManager", "getLogger", "(Ljava/lang/String;)Lorg/apache/logging/log4j/Logger;", |state, rt, args| {
        let name = str_arg(rt, args, 0).unwrap_or_default();
        let handle = rt.heap.alloc_instance(SHIM_CLASS_LOGGER, 0);
        lock(state).loggers.insert(handle.0, name);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "org/apache/logging/log4j/LogManager", "getLogger", "(Ljava/lang/Class;)Lorg/apache/logging/log4j/Logger;", |state, rt, args| {
        let name = args.first().and_then(|v| v.as_ref()).map(|h| format!("class#{}", h.0)).unwrap_or_else(|| "logger".to_owned());
        let handle = rt.heap.alloc_instance(SHIM_CLASS_LOGGER, 0);
        lock(state).loggers.insert(handle.0, name);
        Ok(Some(JValue::Ref(handle)))
    });
    for method in ["info", "warn", "error", "debug", "trace"] {
        for desc in ["(Ljava/lang/String;)V", "(Ljava/lang/String;[Ljava/lang/Object;)V"] {
            reg(loader, &state, &mut count, "org/apache/logging/log4j/Logger", method, desc, |_, _, _| Ok(None));
        }
    }
    reg(loader, &state, &mut count, "net/neoforged/fml/ModList", "get", "()Lnet/neoforged/fml/ModList;", |state, rt, _| {
        let mut st = lock(state);
        if st.mod_list.is_none() {
            let handle = rt.heap.alloc_instance(SHIM_CLASS_MOD_LIST, 0);
            st.mod_list = Some(JValue::Ref(handle));
        }
        Ok(Some(st.mod_list.unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "net/neoforged/fml/ModList", "isLoaded", "(Ljava/lang/String;)Z", |_, rt, args| {
        let _ = args;
        let _ = rt;
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, &state, &mut count, "net/neoforged/bus/api/IEventBus", "addListener", "(Ljava/util/function/Consumer;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let listener = args.get(1).copied().unwrap_or(JValue::Null);
        lock(state).event_bus_listeners.entry(handle.0).or_default().push(listener);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/neoforged/bus/api/IEventBus", "addListener", "(Lnet/neoforged/bus/api/EventPriority;Ljava/util/function/Consumer;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let listener = args.get(2).copied().unwrap_or(JValue::Null);
        lock(state).event_bus_listeners.entry(handle.0).or_default().push(listener);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/neoforged/bus/api/IEventBus", "register", "(Ljava/lang/Object;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let listener = args.get(1).copied().unwrap_or(JValue::Null);
        lock(state).event_bus_listeners.entry(handle.0).or_default().push(listener);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/neoforged/bus/api/IEventBus", "post", "(Lnet/neoforged/bus/api/Event;)Lnet/neoforged/bus/api/Event;", |_, _, args| {
        Ok(Some(args.get(1).copied().unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "net/minecraft/client/Minecraft", "getInstance", "()Lnet/minecraft/client/Minecraft;", |state, rt, _| {
        let mut st = lock(state);
        if st.minecraft_singleton.is_none() {
            st.minecraft_singleton = Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0)));
        }
        Ok(Some(st.minecraft_singleton.unwrap_or(JValue::Null)))
    });
    for (method, desc) in [
        ("font", "()Lnet/minecraft/client/gui/Font;"),
        ("getModelManager", "()Lnet/minecraft/client/resources/model/ModelManager;"),
        ("getBlockEntityRenderDispatcher", "()Lnet/minecraft/client/renderer/blockentity/BlockEntityRenderDispatcher;"),
        ("getEntityRenderDispatcher", "()Lnet/minecraft/client/renderer/entity/EntityRenderDispatcher;"),
        ("getTextureManager", "()Lnet/minecraft/client/renderer/texture/TextureManager;"),
        ("getWindow", "()Lcom/mojang/blaze3d/platform/Window;"),
    ] {
        reg(loader, &state, &mut count, "net/minecraft/client/Minecraft", method, desc, move |state, rt, _| {
            let mut st = lock(state);
            if let Some(value) = st.minecraft_objects.get(method) {
                return Ok(Some(*value));
            }
            let value = JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0));
            st.minecraft_objects.insert(method.to_owned(), value);
            Ok(Some(value))
        });
    }
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/entity/player/Player", "level", "()Lnet/minecraft/world/level/Level;", |_, state, rt, args| {
        let _ = args;
        let mut st = lock(state);
        if let Some(value) = st.minecraft_objects.get("player_level") {
            return Ok(Some(*value));
        }
        let value = JValue::Ref(rt.heap.alloc_instance(crate::heap::CLASS_LEVEL, 0));
        st.minecraft_objects.insert("player_level".to_owned(), value);
        Ok(Some(value))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/entity/player/Player", "getItemInHand", "(Lnet/minecraft/world/InteractionHand;)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let _ = recv_handle(args)?;
        let mut st = lock(state);
        Ok(Some(empty_item_stack(rt, &mut st)))
    });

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
                st.item_ids.insert(handle.0, JValue::Null);
                st.item_components.insert(handle.0, HashMap::new());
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
        for (registry_id, descriptor) in [
            ("minecraft:item", "Lnet/minecraft/core/DefaultedRegistry;"),
            ("minecraft:block", "Lnet/minecraft/core/DefaultedRegistry;"),
            ("minecraft:fluid", "Lnet/minecraft/core/DefaultedRegistry;"),
            ("minecraft:data_component_type", "Lnet/minecraft/core/Registry;"),
            ("minecraft:block_entity_type", "Lnet/minecraft/core/Registry;"),
            ("minecraft:menu", "Lnet/minecraft/core/Registry;"),
            ("minecraft:recipe_serializer", "Lnet/minecraft/core/Registry;"),
        ] {
            let field_name = registry_id
                .split_once(':')
                .map_or(registry_id, |(_, path)| path)
                .to_uppercase();
            let captured = state.clone();
            loader.register_static_field_factory(
                "net/minecraft/core/registries/BuiltInRegistries",
                &field_name,
                descriptor,
                Arc::new(move |rt| {
                    let mut st = lock(&captured);
                    alloc_registry(rt, &mut st, registry_id.to_owned())
                }),
            );
        }
        for path in [
            "item",
            "block",
            "fluid",
            "menu",
            "recipe_type",
            "recipe_serializer",
            "data_component_type",
            "creative_mode_tab",
        ] {
            let field_name = path.to_uppercase();
            let captured = state.clone();
            let path_owned = path.to_owned();
            loader.register_static_field_factory(
                "net/minecraft/core/registries/Registries",
                &field_name,
                "Lnet/minecraft/resources/ResourceKey;",
                Arc::new(move |rt| {
                    let mut st = lock(&captured);
                    alloc_resource_key(
                        rt,
                        &mut st,
                        format!("minecraft:{}", path_owned),
                        "minecraft".to_owned(),
                        path_owned.clone(),
                    )
                }),
            );
        }
        let captured = state.clone();
        loader.register_static_field_factory(
            "net/minecraft/world/level/Level",
            "OVERWORLD",
            "Lnet/minecraft/resources/ResourceKey;",
            Arc::new(move |rt| {
                let mut st = lock(&captured);
                alloc_resource_key(
                    rt,
                    &mut st,
                    "minecraft:dimension".to_owned(),
                    "minecraft".to_owned(),
                    "overworld".to_owned(),
                )
            }),
        );
        for name in [
            "BLACK",
            "DARK_BLUE",
            "DARK_GREEN",
            "DARK_AQUA",
            "DARK_RED",
            "DARK_PURPLE",
            "GOLD",
            "GRAY",
            "DARK_GRAY",
            "BLUE",
            "GREEN",
            "AQUA",
            "RED",
            "LIGHT_PURPLE",
            "YELLOW",
            "WHITE",
            "RESET",
        ] {
            let captured = state.clone();
            loader.register_static_field_factory(
                "net/minecraft/ChatFormatting",
                name,
                "Lnet/minecraft/ChatFormatting;",
                Arc::new(move |rt| {
                    let mut st = lock(&captured);
                    alloc_chat_formatting(rt, &mut st, name)
                }),
            );
        }
        for name in [
            "CUSTOM_NAME",
            "CONTAINER",
            "CONTAINER_LOOT",
            "JUKEBOX_PLAYABLE",
        ] {
            let captured = state.clone();
            loader.register_static_field_factory(
                "net/minecraft/core/component/DataComponents",
                name,
                "Lnet/minecraft/core/component/DataComponentType;",
                Arc::new(move |rt| {
                    let mut st = lock(&captured);
                    alloc_data_component(rt, &mut st, name)
                }),
            );
        }
        for (block_name, is_air) in [("AIR", true), ("STONE", false), ("DIRT", false)] {
            let captured = state.clone();
            loader.register_static_field_factory(
                "net/minecraft/world/level/block/Blocks",
                block_name,
                "Lnet/minecraft/world/level/block/Block;",
                Arc::new(move |rt| {
                    let handle = rt.heap.alloc_instance(SHIM_CLASS_BLOCK, 0);
                    lock(&captured).blocks_air.insert(handle.0, is_air);
                    JValue::Ref(handle)
                }),
            );
        }
        let captured = state.clone();
        loader.register_static_field_factory(
            "net/minecraft/world/level/block/state/properties/BlockStateProperties",
            "WATERLOGGED",
            "Lnet/minecraft/world/level/block/state/properties/BooleanProperty;",
            Arc::new(move |rt| {
                let mut st = lock(&captured);
                alloc_property(rt, &mut st, "waterlogged".to_owned())
            }),
        );
        for (owner, names) in [
            (
                "net/minecraft/tags/ItemTags",
                &[
                    "PLANKS",
                    "SWORDS",
                    "AXES",
                    "HOES",
                    "PICKAXES",
                    "SHOVELS",
                    "HEAD_ARMOR",
                    "CHEST_ARMOR",
                    "LEG_ARMOR",
                    "FOOT_ARMOR",
                    "BOW_ENCHANTABLE",
                    "CROSSBOW_ENCHANTABLE",
                    "TRIDENT_ENCHANTABLE",
                    "MACE_ENCHANTABLE",
                ][..],
            ),
            (
                "net/minecraft/tags/BlockTags",
                &["MINEABLE_WITH_AXE", "MINEABLE_WITH_PICKAXE"][..],
            ),
            ("net/minecraft/tags/FluidTags", &["WATER"][..]),
            (
                "net/neoforged/neoforge/common/Tags$Items",
                &[
                    "NUGGETS_IRON",
                    "STONES",
                    "INGOTS_IRON",
                    "CHESTS_WOODEN",
                    "BUCKETS_EMPTY",
                    "OBSIDIANS",
                    "INGOTS_GOLD",
                    "STORAGE_BLOCKS_GOLD",
                    "GEMS_DIAMOND",
                    "STORAGE_BLOCKS_DIAMOND",
                    "INGOTS_NETHERITE",
                    "DUSTS_REDSTONE",
                    "CHESTS_ENDER",
                ][..],
            ),
            (
                "net/neoforged/neoforge/common/Tags$Blocks",
                &["RELOCATION_NOT_SUPPORTED"][..],
            ),
        ] {
            for name in names {
                let captured = state.clone();
                let registry = owner.rsplit('/').next().unwrap_or("tag").to_owned();
                let name_owned = (*name).to_owned();
                loader.register_static_field_factory(
                    owner,
                    name,
                    "Lnet/minecraft/tags/TagKey;",
                    Arc::new(move |rt| {
                        let mut st = lock(&captured);
                        let handle = rt.heap.alloc_instance(SHIM_CLASS_TAG_KEY, 0);
                        st.tag_keys.insert(
                            handle.0,
                            (
                                registry.clone(),
                                "minecraft".to_owned(),
                                name_owned.to_lowercase(),
                            ),
                        );
                        JValue::Ref(handle)
                    }),
                );
            }
        }
        for name in [
            "AIR",
            "STONE",
            "IRON_BLOCK",
            "PISTON",
            "OAK_PLANKS",
            "STONE_BRICKS",
            "ENDER_CHEST",
            "OAK_LOG",
            "SPRUCE_LOG",
            "SPRUCE_PLANKS",
            "BIRCH_LOG",
            "BIRCH_PLANKS",
            "JUNGLE_LOG",
            "JUNGLE_PLANKS",
            "ACACIA_LOG",
            "ACACIA_PLANKS",
            "DARK_OAK_LOG",
            "DARK_OAK_PLANKS",
            "CRIMSON_STEM",
            "CRIMSON_PLANKS",
            "WARPED_STEM",
            "WARPED_PLANKS",
            "MANGROVE_LOG",
            "MANGROVE_PLANKS",
            "CHERRY_LOG",
            "CHERRY_PLANKS",
            "BARRIER",
        ] {
            let captured = state.clone();
            let is_air = name == "AIR";
            loader.register_static_field_factory(
                "net/minecraft/world/level/block/Blocks",
                name,
                "Lnet/minecraft/world/level/block/Block;",
                Arc::new(move |rt| {
                    let handle = rt.heap.alloc_instance(SHIM_CLASS_BLOCK, 0);
                    lock(&captured).blocks_air.insert(handle.0, is_air);
                    JValue::Ref(handle)
                }),
            );
        }
        for name in [
            "AIR",
            "WHITE_CONCRETE",
            "QUARTZ_BLOCK",
            "COMPARATOR",
            "ENCHANTED_BOOK",
            "IRON_NUGGET",
            "REPEATER",
            "OBSIDIAN",
            "OAK_PLANKS",
            "PAPER",
            "EMERALD",
            "DIAMOND",
            "COPPER_INGOT",
            "COPPER_BLOCK",
            "REDSTONE",
            "REDSTONE_BLOCK",
            "NETHERITE_UPGRADE_SMITHING_TEMPLATE",
            "NETHERITE_INGOT",
            "HOPPER",
            "POINTED_DRIPSTONE",
            "LAVA_BUCKET",
            "CAULDRON",
            "WATER_BUCKET",
            "BUCKET",
            "GLOWSTONE_DUST",
            "GLOWSTONE",
            "MELON_SLICE",
            "MELON",
            "QUARTZ",
            "ICE",
            "PACKED_ICE",
            "BLUE_ICE",
            "AMETHYST_SHARD",
            "AMETHYST_BLOCK",
            "ELYTRA",
            "SHIELD",
            "FISHING_ROD",
            "FLINT_AND_STEEL",
            "SHEARS",
            "BRUSH",
        ] {
            let captured = state.clone();
            let name_owned = (*name).to_owned();
            loader.register_static_field_factory(
                "net/minecraft/world/item/Items",
                name,
                "Lnet/minecraft/world/item/Item;",
                Arc::new(move |rt| {
                    let handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_ITEM, 0);
                    lock(&captured).data_components.insert(handle.0, format!("item:{}", name_owned));
                    JValue::Ref(handle)
                }),
            );
        }
        let captured = state.clone();
        loader.register_static_field_factory(
            "net/neoforged/neoforge/common/NeoForge",
            "EVENT_BUS",
            "Lnet/neoforged/bus/api/IEventBus;",
            Arc::new(move |rt| {
                let handle = rt.heap.alloc_instance(SHIM_CLASS_EVENT_BUS, 0);
                lock(&captured).event_bus_listeners.entry(handle.0).or_default();
                JValue::Ref(handle)
            }),
        );
        let captured = state.clone();
        loader.register_static_field_factory(
            "java/util/stream/Collector$Characteristics",
            "IDENTITY_FINISH",
            "Ljava/util/stream/Collector$Characteristics;",
            Arc::new(move |rt| {
                let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
                lock(&captured).enums.insert(handle.0, ("IDENTITY_FINISH".to_owned(), 0));
                JValue::Ref(handle)
            }),
        );
    }

    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classloader::{ModClassLoader, SHIM_CLASS_BYTE_BUF};
    use crate::heap::CLASS_ITEM_STACK;
    use crate::mc_thunks::McRuntime;

    // ---------- minimal .class assembler for real lambda/enum/record bytecode ----------

    #[derive(Clone, PartialEq)]
    enum Cp {
        Utf8(String),
        Class(u16),
        Str(u16),
        Fieldref(u16, u16),
        Methodref(u16, u16),
        InterfaceMethodref(u16, u16),
        NameAndType(u16, u16),
        MethodHandle(u8, u16),
        MethodType(u16),
        InvokeDynamic(u16, u16),
    }

    #[derive(Default)]
    struct CpBuilder {
        entries: Vec<Option<Cp>>,
    }

    impl CpBuilder {
        fn new() -> Self {
            Self { entries: vec![None] }
        }

        fn push(&mut self, entry: Cp) -> u16 {
            if let Some(pos) = self
                .entries
                .iter()
                .position(|existing| existing.as_ref() == Some(&entry))
            {
                return pos as u16;
            }
            self.entries.push(Some(entry));
            (self.entries.len() - 1) as u16
        }

        fn utf8(&mut self, text: &str) -> u16 {
            self.push(Cp::Utf8(text.to_owned()))
        }

        fn class(&mut self, name: &str) -> u16 {
            let name_index = self.utf8(name);
            self.push(Cp::Class(name_index))
        }

        fn string(&mut self, text: &str) -> u16 {
            let utf8_index = self.utf8(text);
            self.push(Cp::Str(utf8_index))
        }

        fn nat(&mut self, name: &str, descriptor: &str) -> u16 {
            let name_index = self.utf8(name);
            let descriptor_index = self.utf8(descriptor);
            self.push(Cp::NameAndType(name_index, descriptor_index))
        }

        fn fieldref(&mut self, owner: &str, name: &str, descriptor: &str) -> u16 {
            let class_index = self.class(owner);
            let nat_index = self.nat(name, descriptor);
            self.push(Cp::Fieldref(class_index, nat_index))
        }

        fn methodref(&mut self, owner: &str, name: &str, descriptor: &str) -> u16 {
            let class_index = self.class(owner);
            let nat_index = self.nat(name, descriptor);
            self.push(Cp::Methodref(class_index, nat_index))
        }

        fn interface_methodref(&mut self, owner: &str, name: &str, descriptor: &str) -> u16 {
            let class_index = self.class(owner);
            let nat_index = self.nat(name, descriptor);
            self.push(Cp::InterfaceMethodref(class_index, nat_index))
        }

        fn method_handle(&mut self, kind: u8, methodref: u16) -> u16 {
            self.push(Cp::MethodHandle(kind, methodref))
        }

        fn method_type(&mut self, descriptor: &str) -> u16 {
            let descriptor_index = self.utf8(descriptor);
            self.push(Cp::MethodType(descriptor_index))
        }

        fn encode_table(&self, out: &mut Vec<u8>) {
            push_u2(out, self.entries.len() as u16);
            for entry in self.entries.iter().skip(1).flatten() {
                match entry {
                    Cp::Utf8(text) => {
                        out.push(1);
                        push_u2(out, text.len() as u16);
                        out.extend_from_slice(text.as_bytes());
                    }
                    Cp::Class(index) => {
                        out.push(7);
                        push_u2(out, *index);
                    }
                    Cp::Str(index) => {
                        out.push(8);
                        push_u2(out, *index);
                    }
                    Cp::Fieldref(class_index, nat_index) => {
                        out.push(9);
                        push_u2(out, *class_index);
                        push_u2(out, *nat_index);
                    }
                    Cp::Methodref(class_index, nat_index) => {
                        out.push(10);
                        push_u2(out, *class_index);
                        push_u2(out, *nat_index);
                    }
                    Cp::InterfaceMethodref(class_index, nat_index) => {
                        out.push(11);
                        push_u2(out, *class_index);
                        push_u2(out, *nat_index);
                    }
                    Cp::NameAndType(name_index, descriptor_index) => {
                        out.push(12);
                        push_u2(out, *name_index);
                        push_u2(out, *descriptor_index);
                    }
                    Cp::MethodHandle(kind, index) => {
                        out.push(15);
                        out.push(*kind);
                        push_u2(out, *index);
                    }
                    Cp::MethodType(index) => {
                        out.push(16);
                        push_u2(out, *index);
                    }
                    Cp::InvokeDynamic(bootstrap, nat_index) => {
                        out.push(18);
                        push_u2(out, *bootstrap);
                        push_u2(out, *nat_index);
                    }
                }
            }
        }
    }

    struct FieldSpec {
        access: u16,
        name: &'static str,
        descriptor: &'static str,
    }

    struct MethodSpec {
        access: u16,
        name: &'static str,
        descriptor: &'static str,
        max_stack: u16,
        max_locals: u16,
        code: Vec<u8>,
    }

    fn push_u2(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_be_bytes());
    }

    fn push_u4(out: &mut Vec<u8>, value: [u8; 4]) {
        out.extend_from_slice(&value);
    }

    fn ref_code(op: u8, index: u16) -> Vec<u8> {
        vec![op, (index >> 8) as u8, (index & 0xFF) as u8]
    }

    fn iface_code(index: u16, count: u8) -> Vec<u8> {
        vec![0xB9, (index >> 8) as u8, (index & 0xFF) as u8, count, 0]
    }

    fn ldc_code(index: u16) -> Vec<u8> {
        if index < 256 {
            vec![0x12, index as u8]
        } else {
            vec![0x13, (index >> 8) as u8, (index & 0xFF) as u8]
        }
    }

    fn invokedy_code(index: u16) -> Vec<u8> {
        vec![0xBA, (index >> 8) as u8, (index & 0xFF) as u8, 0, 0]
    }

    fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        for part in parts {
            out.extend_from_slice(part);
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn build_class(
        cp: &mut CpBuilder,
        name: &str,
        super_name: &str,
        fields: Vec<FieldSpec>,
        methods: Vec<MethodSpec>,
        bootstraps: Vec<(u16, Vec<u16>)>,
    ) -> Vec<u8> {
        let this_index = cp.class(name);
        let super_index = cp.class(super_name);
        let code_index = cp.utf8("Code");
        let field_refs: Vec<(u16, u16, u16)> = fields
            .iter()
            .map(|field| (field.access, cp.utf8(field.name), cp.utf8(field.descriptor)))
            .collect();
        let method_refs: Vec<(u16, u16, u16)> = methods
            .iter()
            .map(|method| {
                (
                    method.access,
                    cp.utf8(method.name),
                    cp.utf8(method.descriptor),
                )
            })
            .collect();
        let bootstrap_name_index = if bootstraps.is_empty() {
            0
        } else {
            cp.utf8("BootstrapMethods")
        };
        let mut out: Vec<u8> = Vec::new();
        push_u4(&mut out, [0xCA, 0xFE, 0xBA, 0xBE]);
        push_u2(&mut out, 0);
        push_u2(&mut out, 65);
        cp.encode_table(&mut out);
        push_u2(&mut out, 0x0021);
        push_u2(&mut out, this_index);
        push_u2(&mut out, super_index);
        push_u2(&mut out, 0);
        push_u2(&mut out, field_refs.len() as u16);
        for (access, name_index, descriptor_index) in &field_refs {
            push_u2(&mut out, *access);
            push_u2(&mut out, *name_index);
            push_u2(&mut out, *descriptor_index);
            push_u2(&mut out, 0);
        }
        push_u2(&mut out, method_refs.len() as u16);
        for (method, (access, name_index, descriptor_index)) in methods.iter().zip(&method_refs) {
            push_u2(&mut out, *access);
            push_u2(&mut out, *name_index);
            push_u2(&mut out, *descriptor_index);
            push_u2(&mut out, 1);
            push_u2(&mut out, code_index);
            push_u4(&mut out, (12 + method.code.len() as u32).to_be_bytes());
            push_u2(&mut out, method.max_stack);
            push_u2(&mut out, method.max_locals);
            push_u4(&mut out, (method.code.len() as u32).to_be_bytes());
            out.extend_from_slice(&method.code);
            push_u2(&mut out, 0);
            push_u2(&mut out, 0);
        }
        if bootstraps.is_empty() {
            push_u2(&mut out, 0);
        } else {
            push_u2(&mut out, 1);
            push_u2(&mut out, bootstrap_name_index);
            let payload_len: u32 = bootstraps
                .iter()
                .map(|(_, args)| 4 + 2 * args.len() as u32)
                .sum::<u32>()
                + 2;
            push_u4(&mut out, payload_len.to_be_bytes());
            push_u2(&mut out, bootstraps.len() as u16);
            for (handle_index, args) in &bootstraps {
                push_u2(&mut out, *handle_index);
                push_u2(&mut out, args.len() as u16);
                for arg in args {
                    push_u2(&mut out, *arg);
                }
            }
        }
        out
    }

    // ---------- demo class builders ----------

    fn stream_probe_bytes() -> Vec<u8> {
        let mut cp = CpBuilder::new();
        let list_class = cp.class("java/util/ArrayList");
        let list_init = cp.methodref("java/util/ArrayList", "<init>", "()V");
        let list_add = cp.methodref(
            "java/util/ArrayList",
            "add",
            "(Ljava/lang/Object;)Z",
        );
        let list_stream = cp.methodref(
            "java/util/ArrayList",
            "stream",
            "()Ljava/util/stream/Stream;",
        );
        let list_get = cp.interface_methodref(
            "java/util/List",
            "get",
            "(I)Ljava/lang/Object;",
        );
        let list_iface_class = cp.class("java/util/List");
        let integer_class = cp.class("java/lang/Integer");
        let integer_value_of = cp.methodref(
            "java/lang/Integer",
            "valueOf",
            "(I)Ljava/lang/Integer;",
        );
        let integer_int_value = cp.methodref("java/lang/Integer", "intValue", "()I");
        let stream_map = cp.methodref(
            "java/util/stream/Stream",
            "map",
            "(Ljava/util/function/Function;)Ljava/util/stream/Stream;",
        );
        let stream_filter = cp.methodref(
            "java/util/stream/Stream",
            "filter",
            "(Ljava/util/function/Predicate;)Ljava/util/stream/Stream;",
        );
        let stream_collect = cp.methodref(
            "java/util/stream/Stream",
            "collect",
            "(Ljava/util/stream/Collector;)Ljava/lang/Object;",
        );
        let collectors_to_list = cp.methodref(
            "java/util/stream/Collectors",
            "toList",
            "()Ljava/util/stream/Collector;",
        );
        let collectors_joining = cp.methodref(
            "java/util/stream/Collectors",
            "joining",
            "(Ljava/lang/CharSequence;)Ljava/util/stream/Collector;",
        );
        let string_concat = cp.methodref(
            "java/lang/String",
            "concat",
            "(Ljava/lang/String;)Ljava/lang/String;",
        );
        let str_bang = cp.string("!");
        let str_comma = cp.string(",");
        let str_a = cp.string("a");
        let str_b = cp.string("b");
        let lambdameta = cp.methodref(
            "java/lang/invoke/LambdaMetafactory",
            "metafactory",
            "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;",
        );
        let lambda_meta_handle = cp.method_handle(6, lambdameta);
        let interface_obj_obj = cp.method_type("(Ljava/lang/Object;)Ljava/lang/Object;");
        let interface_obj_z = cp.method_type("(Ljava/lang/Object;)Z");
        let double_target = cp.methodref(
            "demo/StreamProbe",
            "lambda$double",
            "(Ljava/lang/Integer;)Ljava/lang/Integer;",
        );
        let double_handle = cp.method_handle(6, double_target);
        let double_type = cp.method_type("(Ljava/lang/Integer;)Ljava/lang/Integer;");
        let gt4_target = cp.methodref(
            "demo/StreamProbe",
            "lambda$gt4",
            "(Ljava/lang/Integer;)Z",
        );
        let gt4_handle = cp.method_handle(6, gt4_target);
        let gt4_type = cp.method_type("(Ljava/lang/Integer;)Z");
        let bang_target = cp.methodref(
            "demo/StreamProbe",
            "lambda$bang",
            "(Ljava/lang/String;)Ljava/lang/String;",
        );
        let bang_handle = cp.method_handle(6, bang_target);
        let bang_type = cp.method_type("(Ljava/lang/String;)Ljava/lang/String;");
        let map_nat = cp.nat("apply", "()Ljava/util/function/Function;");
        let map_idy = cp.push(Cp::InvokeDynamic(0, map_nat));
        let filter_nat = cp.nat("test", "()Ljava/util/function/Predicate;");
        let filter_idy = cp.push(Cp::InvokeDynamic(1, filter_nat));
        let bang_nat = cp.nat("apply", "()Ljava/util/function/Function;");
        let bang_idy = cp.push(Cp::InvokeDynamic(2, bang_nat));

        let lambda_double = cat(&[
            vec![0x2A],
            ref_code(0xB6, integer_int_value),
            vec![0x05, 0x68], // iconst_2, imul
            ref_code(0xB8, integer_value_of),
            vec![0xB0],
        ]);
        let mut lambda_gt4 = cat(&[
            vec![0x2A],
            ref_code(0xB6, integer_int_value),
            vec![0x07], // iconst_4
        ]);
        let branch_pc = lambda_gt4.len();
        lambda_gt4.extend([0xA4, 0, 0]); // if_icmple
        lambda_gt4.extend([0x04, 0xAC]); // iconst_1, ireturn
        let false_pc = lambda_gt4.len();
        lambda_gt4.extend([0x03, 0xAC]); // iconst_0, ireturn
        let offset = (false_pc as i32 - branch_pc as i32) as i16;
        lambda_gt4[branch_pc + 1] = (offset >> 8) as u8;
        lambda_gt4[branch_pc + 2] = (offset & 0xFF) as u8;
        let lambda_bang = cat(&[
            vec![0x2A],
            ldc_code(str_bang),
            ref_code(0xB6, string_concat),
            vec![0xB0],
        ]);

        let mut probe = cat(&[
            ref_code(0xBB, list_class),
            vec![0x59],
            ref_code(0xB7, list_init),
            vec![0x4B], // astore_0
        ]);
        for value in 1..=4_i32 {
            probe.extend(cat(&[
                vec![0x2A],
                if value <= 5 {
                    vec![0x03 + value as u8]
                } else {
                    vec![0x10, value as u8]
                },
                ref_code(0xB8, integer_value_of),
                ref_code(0xB6, list_add),
                vec![0x57],
            ]));
        }
        probe.extend(cat(&[
            vec![0x2A],
            ref_code(0xB6, list_stream),
            invokedy_code(map_idy),
            ref_code(0xB6, stream_map),
            invokedy_code(filter_idy),
            ref_code(0xB6, stream_filter),
            ref_code(0xB8, collectors_to_list),
            ref_code(0xB6, stream_collect),
            ref_code(0xC0, list_iface_class),
            vec![0x4C], // astore_1
            vec![0x2B, 0x03],
            iface_code(list_get, 2),
            ref_code(0xC0, integer_class),
            ref_code(0xB6, integer_int_value),
            vec![0x2B, 0x04],
            iface_code(list_get, 2),
            ref_code(0xC0, integer_class),
            ref_code(0xB6, integer_int_value),
            vec![0x60, 0xAC],
        ]));

        let probe_join = cat(&[
            ref_code(0xBB, list_class),
            vec![0x59],
            ref_code(0xB7, list_init),
            vec![0x4B],
            vec![0x2A],
            ldc_code(str_a),
            ref_code(0xB6, list_add),
            vec![0x57],
            vec![0x2A],
            ldc_code(str_b),
            ref_code(0xB6, list_add),
            vec![0x57],
            vec![0x2A],
            ref_code(0xB6, list_stream),
            invokedy_code(bang_idy),
            ref_code(0xB6, stream_map),
            ldc_code(str_comma),
            ref_code(0xB8, collectors_joining),
            ref_code(0xB6, stream_collect),
            vec![0xB0],
        ]);

        build_class(
            &mut cp,
            "demo/StreamProbe",
            "java/lang/Object",
            Vec::new(),
            vec![
                MethodSpec {
                    access: 0x0009,
                    name: "lambda$double",
                    descriptor: "(Ljava/lang/Integer;)Ljava/lang/Integer;",
                    max_stack: 2,
                    max_locals: 1,
                    code: lambda_double,
                },
                MethodSpec {
                    access: 0x0009,
                    name: "lambda$gt4",
                    descriptor: "(Ljava/lang/Integer;)Z",
                    max_stack: 2,
                    max_locals: 1,
                    code: lambda_gt4,
                },
                MethodSpec {
                    access: 0x0009,
                    name: "lambda$bang",
                    descriptor: "(Ljava/lang/String;)Ljava/lang/String;",
                    max_stack: 2,
                    max_locals: 1,
                    code: lambda_bang,
                },
                MethodSpec {
                    access: 0x0009,
                    name: "probe",
                    descriptor: "()I",
                    max_stack: 5,
                    max_locals: 2,
                    code: probe,
                },
                MethodSpec {
                    access: 0x0009,
                    name: "probeJoin",
                    descriptor: "()Ljava/lang/String;",
                    max_stack: 4,
                    max_locals: 1,
                    code: probe_join,
                },
            ],
            vec![
                (
                    lambda_meta_handle,
                    vec![interface_obj_obj, double_handle, double_type],
                ),
                (
                    lambda_meta_handle,
                    vec![interface_obj_z, gt4_handle, gt4_type],
                ),
                (
                    lambda_meta_handle,
                    vec![interface_obj_obj, bang_handle, bang_type],
                ),
            ],
        )
    }

    fn counting_supplier_bytes() -> Vec<u8> {
        let mut cp = CpBuilder::new();
        let calls = cp.fieldref("demo/CountingSupplier", "CALLS", "I");
        let integer_value_of = cp.methodref(
            "java/lang/Integer",
            "valueOf",
            "(I)Ljava/lang/Integer;",
        );
        let get_code = cat(&[
            ref_code(0xB2, calls),
            vec![0x04, 0x60, 0x59],
            ref_code(0xB3, calls),
            ref_code(0xB8, integer_value_of),
            vec![0xB0],
        ]);
        build_class(
            &mut cp,
            "demo/CountingSupplier",
            "java/lang/Object",
            vec![FieldSpec {
                access: 0x0009,
                name: "CALLS",
                descriptor: "I",
            }],
            vec![
                MethodSpec {
                    access: 0x0001,
                    name: "<init>",
                    descriptor: "()V",
                    max_stack: 1,
                    max_locals: 1,
                    code: vec![0xB1],
                },
                MethodSpec {
                    access: 0x0001,
                    name: "get",
                    descriptor: "()Ljava/lang/Object;",
                    max_stack: 3,
                    max_locals: 1,
                    code: get_code,
                },
            ],
            Vec::new(),
        )
    }

    fn const_supplier_bytes() -> Vec<u8> {
        let mut cp = CpBuilder::new();
        let value_field = cp.fieldref("demo/ConstSupplier", "VALUE", "Ljava/lang/Object;");
        let str_comp = cp.string("comp");
        let clinit = cat(&[
            ldc_code(str_comp),
            ref_code(0xB3, value_field),
            vec![0xB1],
        ]);
        let get = cat(&[ref_code(0xB2, value_field), vec![0xB0]]);
        build_class(
            &mut cp,
            "demo/ConstSupplier",
            "java/lang/Object",
            vec![FieldSpec {
                access: 0x0009,
                name: "VALUE",
                descriptor: "Ljava/lang/Object;",
            }],
            vec![
                MethodSpec {
                    access: 0x0008,
                    name: "<clinit>",
                    descriptor: "()V",
                    max_stack: 1,
                    max_locals: 0,
                    code: clinit,
                },
                MethodSpec {
                    access: 0x0001,
                    name: "get",
                    descriptor: "()Ljava/lang/Object;",
                    max_stack: 1,
                    max_locals: 1,
                    code: get,
                },
            ],
            Vec::new(),
        )
    }

    fn enum_probe_bytes() -> Vec<u8> {
        let mut cp = CpBuilder::new();
        let self_class = cp.class("demo/Color");
        let enum_init = cp.methodref("java/lang/Enum", "<init>", "(Ljava/lang/String;I)V");
        let own_init = cp.methodref("demo/Color", "<init>", "(Ljava/lang/String;I)V");
        let red_field = cp.fieldref("demo/Color", "RED", "Ldemo/Color;");
        let green_field = cp.fieldref("demo/Color", "GREEN", "Ldemo/Color;");
        let str_red = cp.string("RED");
        let str_green = cp.string("GREEN");
        let enum_value_of = cp.methodref(
            "java/lang/Enum",
            "valueOf",
            "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;",
        );
        let enum_name = cp.methodref("java/lang/Enum", "name", "()Ljava/lang/String;");
        let class_get_name = cp.methodref("java/lang/Class", "getName", "()Ljava/lang/String;");
        let class_get_simple = cp.methodref("java/lang/Class", "getSimpleName", "()Ljava/lang/String;");
        let class_self = cp.class("demo/Color");
        let ctor = cat(&[
            vec![0x2A, 0x2B, 0x1C],
            ref_code(0xB7, enum_init),
            vec![0xB1],
        ]);
        let make = |field: u16, label: u16, ordinal: u8| -> Vec<u8> {
            cat(&[
                ref_code(0xBB, self_class),
                vec![0x59],
                ldc_code(label),
                vec![0x03 + ordinal],
                ref_code(0xB7, own_init),
                ref_code(0xB3, field),
            ])
        };
        let mut clinit = make(red_field, str_red, 0);
        clinit.extend(make(green_field, str_green, 1));
        clinit.push(0xB1);
        let probe = cat(&[
            ldc_code(class_self),
            ldc_code(str_green),
            ref_code(0xB8, enum_value_of),
            ref_code(0xB6, enum_name),
            vec![0xB0],
        ]);
        let class_name = cat(&[
            ldc_code(class_self),
            ref_code(0xB6, class_get_name),
            vec![0xB0],
        ]);
        let simple_name = cat(&[
            ldc_code(class_self),
            ref_code(0xB6, class_get_simple),
            vec![0xB0],
        ]);
        build_class(
            &mut cp,
            "demo/Color",
            "java/lang/Enum",
            vec![
                FieldSpec {
                    access: 0x0009,
                    name: "RED",
                    descriptor: "Ldemo/Color;",
                },
                FieldSpec {
                    access: 0x0009,
                    name: "GREEN",
                    descriptor: "Ldemo/Color;",
                },
            ],
            vec![
                MethodSpec {
                    access: 0x0001,
                    name: "<init>",
                    descriptor: "(Ljava/lang/String;I)V",
                    max_stack: 3,
                    max_locals: 3,
                    code: ctor,
                },
                MethodSpec {
                    access: 0x0008,
                    name: "<clinit>",
                    descriptor: "()V",
                    max_stack: 4,
                    max_locals: 0,
                    code: clinit,
                },
                MethodSpec {
                    access: 0x0009,
                    name: "probe",
                    descriptor: "()Ljava/lang/String;",
                    max_stack: 3,
                    max_locals: 0,
                    code: probe,
                },
                MethodSpec {
                    access: 0x0009,
                    name: "className",
                    descriptor: "()Ljava/lang/String;",
                    max_stack: 1,
                    max_locals: 0,
                    code: class_name,
                },
                MethodSpec {
                    access: 0x0009,
                    name: "simpleName",
                    descriptor: "()Ljava/lang/String;",
                    max_stack: 1,
                    max_locals: 0,
                    code: simple_name,
                },
            ],
            Vec::new(),
        )
    }

    fn record_probe_bytes() -> Vec<u8> {
        let mut cp = CpBuilder::new();
        let record_class = cp.class("demo/Rec");
        let record_init = cp.methodref("java/lang/Record", "<init>", "()V");
        let x_field = cp.fieldref("demo/Rec", "x", "I");
        let object_methods = cp.methodref(
            "java/lang/runtime/ObjectMethods",
            "bootstrap",
            "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;",
        );
        let object_methods_handle = cp.method_handle(6, object_methods);
        let names = cp.string("x");
        let to_string_nat = cp.nat("toString", "(Ldemo/Rec;)Ljava/lang/String;");
        let to_string_idy = cp.push(Cp::InvokeDynamic(0, to_string_nat));
        let hash_nat = cp.nat("hashCode", "(Ldemo/Rec;)I");
        let hash_idy = cp.push(Cp::InvokeDynamic(0, hash_nat));
        let equals_nat = cp.nat("equals", "(Ldemo/Rec;Ljava/lang/Object;)Z");
        let equals_idy = cp.push(Cp::InvokeDynamic(0, equals_nat));
        let ctor = cat(&[
            vec![0x2A],
            ref_code(0xB7, record_init),
            vec![0x2A, 0x1B],
            ref_code(0xB5, x_field),
            vec![0xB1],
        ]);
        let to_string = cat(&[
            vec![0x2A],
            invokedy_code(to_string_idy),
            vec![0xB0],
        ]);
        let hash = cat(&[vec![0x2A], invokedy_code(hash_idy), vec![0xAC]]);
        let equals = cat(&[
            vec![0x2A, 0x2B],
            invokedy_code(equals_idy),
            vec![0xAC],
        ]);
        build_class(
            &mut cp,
            "demo/Rec",
            "java/lang/Record",
            vec![FieldSpec {
                access: 0x0001,
                name: "x",
                descriptor: "I",
            }],
            vec![
                MethodSpec {
                    access: 0x0001,
                    name: "<init>",
                    descriptor: "(I)V",
                    max_stack: 2,
                    max_locals: 2,
                    code: ctor,
                },
                MethodSpec {
                    access: 0x0001,
                    name: "toString",
                    descriptor: "()Ljava/lang/String;",
                    max_stack: 2,
                    max_locals: 1,
                    code: to_string,
                },
                MethodSpec {
                    access: 0x0001,
                    name: "hashCode",
                    descriptor: "()I",
                    max_stack: 2,
                    max_locals: 1,
                    code: hash,
                },
                MethodSpec {
                    access: 0x0001,
                    name: "equals",
                    descriptor: "(Ljava/lang/Object;)Z",
                    max_stack: 3,
                    max_locals: 2,
                    code: equals,
                },
            ],
            vec![(object_methods_handle, vec![record_class, names])],
        )
    }

    // ---------- shim call helpers ----------

    fn jstr(rt: &mut McRuntime, text: &str) -> JValue {
        JValue::Ref(rt.heap.alloc_string(text))
    }

    fn call_shim(
        loader: &mut ModClassLoader,
        rt: &mut McRuntime,
        owner: &str,
        name: &str,
        descriptor: &str,
        args: &[JValue],
    ) -> Option<JValue> {
        loader
            .invoke_static(owner, name, descriptor, args, rt)
            .unwrap_or_else(|err| panic!("{owner}.{name}{descriptor}: {err}"))
    }

    fn str_value(rt: &McRuntime, value: Option<JValue>) -> String {
        match value {
            Some(JValue::Ref(handle)) => rt.heap.java_string(handle).expect("string").to_owned(),
            other => panic!("not a string: {other:?}"),
        }
    }

    #[test]
    fn stream_map_filter_collect_runs_real_bytecode_lambdas() {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        loader
            .define_class_bytes(&stream_probe_bytes())
            .expect("define demo/StreamProbe");
        let mut rt = McRuntime::new();
        let sum = loader
            .invoke_static("demo/StreamProbe", "probe", "()I", &[], &mut rt)
            .expect("probe stream sum");
        // [1,2,3,4] -> map *2 => [2,4,6,8] -> filter >4 => [6,8] -> sum 14.
        assert_eq!(sum, Some(JValue::I32(14)));
        let joined = loader
            .invoke_static("demo/StreamProbe", "probeJoin", "()Ljava/lang/String;", &[], &mut rt)
            .expect("probe stream join");
        assert_eq!(str_value(&rt, joined), "a!,b!");
    }

    #[test]
    fn deferred_register_and_holder_are_stateful() {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        loader
            .define_class_bytes(&counting_supplier_bytes())
            .expect("define demo/CountingSupplier");
        let mut rt = McRuntime::new();
        let registry = loader
            .resolve_static_field_shim(
                "net/minecraft/core/registries/BuiltInRegistries",
                "ITEM",
                "Lnet/minecraft/core/DefaultedRegistry;",
                &mut rt,
            )
            .expect("BuiltInRegistries.ITEM");
        let mod_id = jstr(&mut rt, "demo");
        let register = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/registries/DeferredRegister",
            "create",
            "(Lnet/minecraft/core/Registry;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;",
            &[registry, mod_id],
        )
        .expect("create register");
        let supplier = JValue::Ref(
            loader
                .new_instance("demo/CountingSupplier", &mut rt)
                .expect("new supplier"),
        );
        let thing = jstr(&mut rt, "thing");
        let holder = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/registries/DeferredRegister",
            "register",
            "(Ljava/lang/String;Ljava/util/function/Supplier;)Lnet/neoforged/neoforge/registries/DeferredHolder;",
            &[register, thing, supplier],
        )
        .expect("register holder");
        let bound = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/registries/DeferredHolder",
            "isBound",
            "()Z",
            &[holder],
        );
        assert_eq!(bound, Some(JValue::I32(1)));
        let id = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/registries/DeferredHolder",
            "getId",
            "()Lnet/minecraft/resources/ResourceLocation;",
            &[holder],
        )
        .expect("id handle");
        let id_text = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/resources/ResourceLocation",
            "toString",
            "()Ljava/lang/String;",
            &[id],
        );
        assert_eq!(str_value(&rt, id_text), "demo:thing");
        let first = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/registries/DeferredHolder",
            "get",
            "()Ljava/lang/Object;",
            &[holder],
        );
        let second = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/registries/DeferredHolder",
            "get",
            "()Ljava/lang/Object;",
            &[holder],
        );
        let mut value_of = |value: Option<JValue>| -> i32 {
            match value {
                Some(JValue::Ref(handle)) => call_shim(
                    &mut loader,
                    &mut rt,
                    "java/lang/Integer",
                    "intValue",
                    "()I",
                    &[JValue::Ref(handle)],
                )
                .and_then(|v| v.as_i32())
                .expect("intValue"),
                other => panic!("not boxed int: {other:?}"),
            }
        };
        let first_value = value_of(first);
        let second_value = value_of(second);
        assert_eq!((first_value, second_value), (1, 1));
        // Supplier invoked exactly once for two get() calls (cached).
        assert_eq!(
            loader.get_static("demo/CountingSupplier", "CALLS"),
            Some(JValue::I32(1))
        );
        let entries = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/registries/DeferredRegister",
            "getEntries",
            "()Ljava/util/Collection;",
            &[register],
        )
        .expect("getEntries");
        let entries_handle = entries.as_ref().expect("entries handle");
        let size = call_shim(
            &mut loader,
            &mut rt,
            "java/util/ArrayList",
            "size",
            "()I",
            &[JValue::Ref(entries_handle)],
        );
        assert_eq!(size, Some(JValue::I32(1)));
    }

    #[test]
    fn nonnull_list_is_stateful() {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        let mut rt = McRuntime::new();
        let initial = jstr(&mut rt, "seed");
        let list = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/NonNullList",
            "withSize",
            "(ILjava/lang/Object;)Lnet/minecraft/core/NonNullList;",
            &[JValue::I32(3), initial],
        )
        .expect("withSize");
        let handle = list.as_ref().expect("list handle");
        assert_eq!(
            call_shim(&mut loader, &mut rt, "net/minecraft/core/NonNullList", "size", "()I", &[list]),
            Some(JValue::I32(3))
        );
        let replacement = jstr(&mut rt, "replaced");
        let old = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/NonNullList",
            "set",
            "(ILjava/lang/Object;)Ljava/lang/Object;",
            &[list, JValue::I32(1), replacement],
        );
        assert_eq!(str_value(&rt, old), "seed");
        let fetched = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/NonNullList",
            "get",
            "(I)Ljava/lang/Object;",
            &[list, JValue::I32(1)],
        );
        assert_eq!(str_value(&rt, fetched), "replaced");
        let extra = jstr(&mut rt, "extra");
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/NonNullList",
            "add",
            "(Ljava/lang/Object;)Z",
            &[list, extra],
        );
        let stream = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/NonNullList",
            "stream",
            "()Ljava/util/stream/Stream;",
            &[list],
        )
        .expect("stream");
        let count = call_shim(
            &mut loader,
            &mut rt,
            "java/util/stream/Stream",
            "count",
            "()J",
            &[stream],
        );
        assert_eq!(count, Some(JValue::I64(4)));
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/NonNullList",
            "clear",
            "()V",
            &[list],
        );
        assert_eq!(
            call_shim(&mut loader, &mut rt, "net/minecraft/core/NonNullList", "isEmpty", "()Z", &[list]),
            Some(JValue::I32(1))
        );
        let _ = handle;
    }

    #[test]
    fn item_handler_inserts_and_extracts_stacks() {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        let mut rt = McRuntime::new();
        let handler = JValue::Ref(
            rt.heap
                .alloc_instance(crate::classloader::SHIM_CLASS_INVENTORY_HANDLER, 0),
        );
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/items/ItemStackHandler",
            "<init>",
            "(I)V",
            &[handler, JValue::I32(2)],
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/neoforged/neoforge/items/IItemHandler",
                "getSlots",
                "()I",
                &[handler],
            ),
            Some(JValue::I32(2))
        );
        let item = jstr(&mut rt, "demo:ingot");
        let incoming = JValue::Ref(rt.heap.alloc_instance(CLASS_ITEM_STACK, 2));
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "<init>",
            "(Lnet/minecraft/world/item/Item;I)V",
            &[incoming, item, JValue::I32(10)],
        );
        let remainder = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/items/IItemHandler",
            "insertItem",
            "(ILnet/minecraft/world/item/ItemStack;Z)Lnet/minecraft/world/item/ItemStack;",
            &[handler, JValue::I32(0), incoming, JValue::I32(0)],
        )
        .expect("insertItem");
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/world/item/ItemStack",
                "isEmpty",
                "()Z",
                &[remainder],
            ),
            Some(JValue::I32(1))
        );
        let stored = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/items/IItemHandler",
            "getStackInSlot",
            "(I)Lnet/minecraft/world/item/ItemStack;",
            &[handler, JValue::I32(0)],
        )
        .expect("getStackInSlot");
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/world/item/ItemStack",
                "getCount",
                "()I",
                &[stored],
            ),
            Some(JValue::I32(10))
        );
        let extracted = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/items/IItemHandler",
            "extractItem",
            "(IIZ)Lnet/minecraft/world/item/ItemStack;",
            &[handler, JValue::I32(0), JValue::I32(4), JValue::I32(0)],
        )
        .expect("extractItem");
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/world/item/ItemStack",
                "getCount",
                "()I",
                &[extracted],
            ),
            Some(JValue::I32(4))
        );
        let remaining = call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/items/IItemHandler",
            "getStackInSlot",
            "(I)Lnet/minecraft/world/item/ItemStack;",
            &[handler, JValue::I32(0)],
        )
        .expect("remaining");
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/world/item/ItemStack",
                "getCount",
                "()I",
                &[remaining],
            ),
            Some(JValue::I32(6))
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/neoforged/neoforge/items/IItemHandler",
                "getSlotLimit",
                "(I)I",
                &[handler, JValue::I32(0)],
            ),
            Some(JValue::I32(64))
        );
    }

    #[test]
    fn item_stack_components_and_copy_are_independent() {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        let mut rt = McRuntime::new();
        let item = jstr(&mut rt, "demo:item");
        let stack_handle = rt.heap.alloc_instance(CLASS_ITEM_STACK, 2);
        let stack = JValue::Ref(stack_handle);
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "<init>",
            "(Lnet/minecraft/world/item/Item;I)V",
            &[stack, item, JValue::I32(2)],
        );
        assert_eq!(
            call_shim(&mut loader, &mut rt, "net/minecraft/world/item/ItemStack", "getCount", "()I", &[stack]),
            Some(JValue::I32(2))
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/world/item/ItemStack",
                "getItem",
                "()Lnet/minecraft/world/item/Item;",
                &[stack],
            ),
            Some(item)
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/world/item/ItemStack",
                "is",
                "(Lnet/minecraft/world/item/Item;)Z",
                &[stack, item],
            ),
            Some(JValue::I32(1))
        );
        let component = loader
            .resolve_static_field_shim(
                "net/minecraft/core/component/DataComponents",
                "CUSTOM_NAME",
                "Lnet/minecraft/core/component/DataComponentType;",
                &mut rt,
            )
            .expect("DataComponents.CUSTOM_NAME");
        let name_value = jstr(&mut rt, "Name");
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "set",
            "(Lnet/minecraft/core/component/DataComponentType;Ljava/lang/Object;)Ljava/lang/Object;",
            &[stack, component, name_value],
        );
        let copy = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "copy",
            "()Lnet/minecraft/world/item/ItemStack;",
            &[stack],
        )
        .expect("copy");
        let changed_value = jstr(&mut rt, "Changed");
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "set",
            "(Lnet/minecraft/core/component/DataComponentType;Ljava/lang/Object;)Ljava/lang/Object;",
            &[stack, component, changed_value],
        );
        let copy_value = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "get",
            "(Lnet/minecraft/core/component/DataComponentType;)Ljava/lang/Object;",
            &[copy, component],
        );
        assert_eq!(str_value(&rt, copy_value), "Name");
        let original_value = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "get",
            "(Lnet/minecraft/core/component/DataComponentType;)Ljava/lang/Object;",
            &[stack, component],
        );
        assert_eq!(str_value(&rt, original_value), "Changed");
        // Supplier overload routes through a real loaded Supplier class.
        loader
            .define_class_bytes(&const_supplier_bytes())
            .expect("define demo/ConstSupplier");
        let supplier = JValue::Ref(
            loader
                .new_instance("demo/ConstSupplier", &mut rt)
                .expect("new ConstSupplier"),
        );
        let from_supplier = jstr(&mut rt, "FromSupplier");
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "set",
            "(Ljava/util/function/Supplier;Ljava/lang/Object;)Ljava/lang/Object;",
            &[stack, supplier, from_supplier],
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/world/item/ItemStack",
                "has",
                "(Ljava/util/function/Supplier;)Z",
                &[stack, supplier],
            ),
            Some(JValue::I32(1))
        );
        let via_supplier = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "get",
            "(Ljava/util/function/Supplier;)Ljava/lang/Object;",
            &[stack, supplier],
        );
        assert_eq!(str_value(&rt, via_supplier), "FromSupplier");
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "grow",
            "(I)V",
            &[stack, JValue::I32(3)],
        );
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/item/ItemStack",
            "shrink",
            "(I)V",
            &[stack, JValue::I32(1)],
        );
        assert_eq!(
            call_shim(&mut loader, &mut rt, "net/minecraft/world/item/ItemStack", "getCount", "()I", &[stack]),
            Some(JValue::I32(4))
        );
    }

    #[test]
    fn blockpos_relative_uses_direction_offsets() {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        let mut rt = McRuntime::new();
        let pos = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_BLOCK_POS, 3));
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/BlockPos",
            "<init>",
            "(III)V",
            &[pos, JValue::I32(10), JValue::I32(64), JValue::I32(2)],
        );
        let north = loader
            .resolve_static_field_shim(
                "net/minecraft/core/Direction",
                "NORTH",
                "Lnet/minecraft/core/Direction;",
                &mut rt,
            )
            .expect("Direction.NORTH");
        let up = loader
            .resolve_static_field_shim(
                "net/minecraft/core/Direction",
                "UP",
                "Lnet/minecraft/core/Direction;",
                &mut rt,
            )
            .expect("Direction.UP");
        let moved = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/BlockPos",
            "relative",
            "(Lnet/minecraft/core/Direction;)Lnet/minecraft/core/BlockPos;",
            &[pos, north],
        )
        .expect("relative north");
        let moved_up = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/BlockPos",
            "relative",
            "(Lnet/minecraft/core/Direction;I)Lnet/minecraft/core/BlockPos;",
            &[moved, up, JValue::I32(3)],
        )
        .expect("relative up 3");
        let mut coords = |value: JValue| -> (i32, i32, i32) {
            let get = |method: &str, loader: &mut ModClassLoader, rt: &mut McRuntime| {
                call_shim(
                    loader,
                    rt,
                    "net/minecraft/core/BlockPos",
                    method,
                    "()I",
                    &[value],
                )
                .and_then(|v| v.as_i32())
                .expect("coord")
            };
            (
                get("getX", &mut loader, &mut rt),
                get("getY", &mut loader, &mut rt),
                get("getZ", &mut loader, &mut rt),
            )
        };
        assert_eq!(coords(moved), (10, 64, 1));
        assert_eq!(coords(moved_up), (10, 67, 1));
    }

    #[test]
    fn friendly_byte_buf_round_trips_values() {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        let mut rt = McRuntime::new();
        let buf = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_BYTE_BUF, 0));
        let write_int = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/network/FriendlyByteBuf",
            "writeInt",
            "(I)Lnet/minecraft/network/FriendlyByteBuf;",
            &[buf, JValue::I32(0x1234_5678)],
        );
        assert_eq!(write_int, Some(buf));
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/network/RegistryFriendlyByteBuf",
            "writeVarInt",
            "(I)Lnet/minecraft/network/FriendlyByteBuf;",
            &[buf, JValue::I32(300)],
        );
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/network/FriendlyByteBuf",
            "writeLong",
            "(J)Lnet/minecraft/network/FriendlyByteBuf;",
            &[buf, JValue::I64(-1_234_567_890_123)],
        );
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/network/RegistryFriendlyByteBuf",
            "writeBoolean",
            "(Z)Lnet/minecraft/network/FriendlyByteBuf;",
            &[buf, JValue::I32(1)],
        );
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/network/FriendlyByteBuf",
            "writeByte",
            "(I)Lnet/minecraft/network/FriendlyByteBuf;",
            &[buf, JValue::I32(-5)],
        );
        let hello = jstr(&mut rt, "hello");
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/network/RegistryFriendlyByteBuf",
            "writeUtf",
            "(Ljava/lang/String;)Lnet/minecraft/network/FriendlyByteBuf;",
            &[buf, hello],
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/network/RegistryFriendlyByteBuf",
                "readInt",
                "()I",
                &[buf],
            ),
            Some(JValue::I32(0x1234_5678))
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/network/FriendlyByteBuf",
                "readVarInt",
                "()I",
                &[buf],
            ),
            Some(JValue::I32(300))
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/network/RegistryFriendlyByteBuf",
                "readLong",
                "()J",
                &[buf],
            ),
            Some(JValue::I64(-1_234_567_890_123))
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/network/FriendlyByteBuf",
                "readBoolean",
                "()Z",
                &[buf],
            ),
            Some(JValue::I32(1))
        );
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/network/RegistryFriendlyByteBuf",
                "readByte",
                "()B",
                &[buf],
            ),
            Some(JValue::I32(-5))
        );
        let utf = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/network/FriendlyByteBuf",
            "readUtf",
            "()Ljava/lang/String;",
            &[buf],
        );
        assert_eq!(str_value(&rt, utf), "hello");
        let eof = loader.invoke_static(
            "net/minecraft/network/FriendlyByteBuf",
            "readInt",
            "()I",
            &[buf],
            &mut rt,
        );
        assert!(eof.is_err(), "reading past end must fail closed: {eof:?}");
    }

    #[test]
    fn record_character_enum_and_class_shims_work() {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        loader
            .define_class_bytes(&enum_probe_bytes())
            .expect("define demo/Color");
        loader
            .define_class_bytes(&record_probe_bytes())
            .expect("define demo/Rec");
        let mut rt = McRuntime::new();

        call_shim(
            &mut loader,
            &mut rt,
            "java/lang/Record",
            "<init>",
            "()V",
            &[],
        );

        let char_a = call_shim(
            &mut loader,
            &mut rt,
            "java/lang/Character",
            "valueOf",
            "(C)Ljava/lang/Character;",
            &[JValue::I32(65)],
        );
        let char_code = call_shim(
            &mut loader,
            &mut rt,
            "java/lang/Character",
            "charValue",
            "()C",
            &[char_a.expect("char handle")],
        );
        assert_eq!(char_code, Some(JValue::I32(65)));
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "java/lang/Character",
                "isDigit",
                "(I)Z",
                &[JValue::I32(55)],
            ),
            Some(JValue::I32(1))
        );

        let enum_value = loader
            .invoke_static("demo/Color", "probe", "()Ljava/lang/String;", &[], &mut rt)
            .expect("enum valueOf probe");
        assert_eq!(str_value(&rt, enum_value), "GREEN");
        let class_name = loader
            .invoke_static("demo/Color", "className", "()Ljava/lang/String;", &[], &mut rt)
            .expect("class name probe");
        assert_eq!(str_value(&rt, class_name), "demo.Color");
        let simple_name = loader
            .invoke_static("demo/Color", "simpleName", "()Ljava/lang/String;", &[], &mut rt)
            .expect("simple name probe");
        assert_eq!(str_value(&rt, simple_name), "Color");

        let first = JValue::Ref(loader.new_instance("demo/Rec", &mut rt).expect("rec 1"));
        loader
            .invoke_virtual(first.as_ref().expect("handle"), "<init>", "(I)V", &[JValue::I32(7)], &mut rt)
            .expect("init rec 1");
        let second = JValue::Ref(loader.new_instance("demo/Rec", &mut rt).expect("rec 2"));
        loader
            .invoke_virtual(second.as_ref().expect("handle"), "<init>", "(I)V", &[JValue::I32(7)], &mut rt)
            .expect("init rec 2");
        let third = JValue::Ref(loader.new_instance("demo/Rec", &mut rt).expect("rec 3"));
        loader
            .invoke_virtual(third.as_ref().expect("handle"), "<init>", "(I)V", &[JValue::I32(8)], &mut rt)
            .expect("init rec 3");
        let text = loader
            .invoke_virtual(first.as_ref().expect("handle"), "toString", "()Ljava/lang/String;", &[], &mut rt)
            .expect("record toString");
        assert_eq!(str_value(&rt, text), "Rec[x=7]");
        let hash = loader
            .invoke_virtual(first.as_ref().expect("handle"), "hashCode", "()I", &[], &mut rt)
            .expect("record hashCode");
        assert_eq!(hash, Some(JValue::I32(7)));
        let equal_same = loader
            .invoke_virtual(
                first.as_ref().expect("handle"),
                "equals",
                "(Ljava/lang/Object;)Z",
                &[second],
                &mut rt,
            )
            .expect("record equals same");
        assert_eq!(equal_same, Some(JValue::I32(1)));
        let equal_diff = loader
            .invoke_virtual(
                first.as_ref().expect("handle"),
                "equals",
                "(Ljava/lang/Object;)Z",
                &[third],
                &mut rt,
            )
            .expect("record equals diff");
        assert_eq!(equal_diff, Some(JValue::I32(0)));
    }

    #[test]
    fn block_state_and_level_state_mutate_and_read_back() {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        let mut rt = McRuntime::new();
        let block = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_BLOCK, 0));
        let state = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/level/block/Block",
            "defaultBlockState",
            "()Lnet/minecraft/world/level/block/state/BlockState;",
            &[block],
        )
        .expect("defaultBlockState");
        let lit_name = jstr(&mut rt, "lit");
        let property = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/level/block/state/properties/BooleanProperty",
            "create",
            "(Ljava/lang/String;)Lnet/minecraft/world/level/block/state/properties/BooleanProperty;",
            &[lit_name],
        )
        .expect("BooleanProperty.create");
        let lit_value = jstr(&mut rt, "true");
        let updated = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/level/block/state/BlockState",
            "setValue",
            "(Lnet/minecraft/world/level/block/state/properties/Property;Ljava/lang/Comparable;)Ljava/lang/Object;",
            &[state, property, lit_value],
        )
        .expect("setValue");
        let old_value = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/level/block/state/BlockState",
            "getValue",
            "(Lnet/minecraft/world/level/block/state/properties/Property;)Ljava/lang/Comparable;",
            &[state, property],
        );
        assert_eq!(old_value, Some(JValue::Null));
        let new_value = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/level/block/state/BlockState",
            "getValue",
            "(Lnet/minecraft/world/level/block/state/properties/Property;)Ljava/lang/Comparable;",
            &[updated, property],
        );
        assert_eq!(str_value(&rt, new_value), "true");
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/world/level/block/state/BlockState",
                "getBlock",
                "()Lnet/minecraft/world/level/block/Block;",
                &[state],
            ),
            Some(block)
        );
        let level = JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0));
        let pos = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_BLOCK_POS, 3));
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/core/BlockPos",
            "<init>",
            "(III)V",
            &[pos, JValue::I32(1), JValue::I32(2), JValue::I32(3)],
        );
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/level/Level",
            "setBlockAndUpdate",
            "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)Z",
            &[level, pos, updated],
        );
        let got_state = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/level/Level",
            "getBlockState",
            "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;",
            &[level, pos],
        );
        assert_eq!(got_state, Some(updated));
        let be1 = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/level/Level",
            "getBlockEntity",
            "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/entity/BlockEntity;",
            &[level, pos],
        );
        let be2 = call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/world/level/Level",
            "getBlockEntity",
            "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/entity/BlockEntity;",
            &[level, pos],
        );
        assert_eq!(be1, be2);
        assert!(be1.is_some());
        assert_eq!(
            call_shim(
                &mut loader,
                &mut rt,
                "net/minecraft/world/level/Level",
                "isClientSide",
                "()Z",
                &[level],
            ),
            Some(JValue::I32(0))
        );
    }
}
