//! Real pure-Rust shims for the top external JDK + Minecraft API
//! surface found in real mod jars, registered on a
//! [`ModClassLoader`] by [`register_default_mod_shims`]. Stateful
//! objects (`StringBuilder`, `ArrayList`, `Iterator`, `HashMap`,
//! `Optional`, `ResourceLocation`, `BlockPos`, `ItemStack`,
//! `CompoundTag`, boxed numerics) keep their mutable state in one
//! shared [`ShimState`] keyed by heap handle; strings live on the
//! runtime heap as usual.

pub mod block_entity_level;
pub mod block_entity_save;
mod block_properties;
mod class_initialization;
mod class_loading;
mod class_modifiers;
pub mod codec_providers;
mod component_formatting;
mod constant_pool;
mod data_component_type;
mod default_nbt;
mod default_pack2;
mod default_registries;
mod default_runtime;
mod default_shims;
mod deferred_helpers;
mod directories;
pub(crate) mod field_handles;
mod heap_buffer;
mod id_resolver;
mod item_stack_set;
mod java_logging;
mod location_methods;
mod logger_identity;
mod logging_markers;
mod mod_metadata;
mod netty_maps;
mod object_equality;
mod pack4;
mod path_operations;
mod payload_type;
mod platform_properties;
#[cfg(test)]
mod preview_tests;
mod public_fields;
mod reflected_factory;
pub(crate) mod reflected_fields;
mod registry_codecs;
mod registry_holders;
mod registry_set_builder;
mod service_loader;
mod sound_events;
mod stack_walker;
mod state_properties;
mod string_construction;
mod system_streams;
#[cfg(test)]
mod tests;
mod thread_groups;
mod voxel_shapes;
mod wave2;

pub use state_properties::PlacementState;
use default_shims::register_default_mod_shims_with_state;
use pack4::register_pack4_shims;
use wave2::register_wave2_shims;

#[cfg(test)]
fn oracle_source(name: &str) -> String {
    let mmt = std::env::var_os("MMT_ROOT").map(std::path::PathBuf::from).or_else(|| {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors()
            .map(|dir| dir.join("modding-accelerator"))
            .find(|path| path.join("bench/oracle/parity").is_dir())
    }).expect("set MMT_ROOT to a checkout containing bench/oracle/parity");
    let path = mmt.join("bench/oracle/parity").join(format!("{name}.java"));
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

use crate::classloader::{
    ClassLoadError, ContextShimFn, ModClassLoader, SHIM_CLASS_BLOCK, SHIM_CLASS_BLOCK_ENTITY,
    SHIM_CLASS_BLOCK_POS, SHIM_CLASS_BLOCK_STATE, SHIM_CLASS_BOOLEAN,
    SHIM_CLASS_CHARACTER, SHIM_CLASS_CHAT_FORMATTING, SHIM_CLASS_COLLECTOR, SHIM_CLASS_COMPONENT,
    SHIM_CLASS_DATA_COMPONENT, SHIM_CLASS_DEFERRED_HOLDER, SHIM_CLASS_DEFERRED_REGISTER,
    SHIM_CLASS_DIRECTION, SHIM_CLASS_HASH_SET, SHIM_CLASS_ILLEGAL_ARGUMENT,
    SHIM_CLASS_ILLEGAL_STATE, SHIM_CLASS_INTEGER,
    SHIM_CLASS_ITERATOR, SHIM_CLASS_LONG, SHIM_CLASS_NONNULL_LIST,
    SHIM_CLASS_NULL_POINTER, SHIM_CLASS_OBJECT_ARRAY, SHIM_CLASS_OPTIONAL,
    SHIM_CLASS_REGISTRY, SHIM_CLASS_RESOURCE_KEY, SHIM_CLASS_RESOURCE_LOCATION,
    SHIM_CLASS_RUNTIME, SHIM_CLASS_STREAM, SHIM_CLASS_TAG_KEY,
    SHIM_CLASS_EVENT_BUS, SHIM_CLASS_MOD_LIST,
    SHIM_CLASS_LIST_TAG, SHIM_CLASS_BYTE_TAG, SHIM_CLASS_SHORT_TAG, SHIM_CLASS_INT_TAG,
    SHIM_CLASS_LONG_TAG, SHIM_CLASS_FLOAT_TAG, SHIM_CLASS_DOUBLE_TAG, SHIM_CLASS_STRING_TAG,
    SHIM_CLASS_BYTE_ARRAY_TAG, SHIM_CLASS_INT_ARRAY_TAG, SHIM_CLASS_LONG_ARRAY_TAG,
    SHIM_CLASS_TAG, SHIM_CLASS_FLUID_STACK, SHIM_CLASS_CONTAINER,
    SHIM_CLASS_MAP_ENTRY, SHIM_CLASS_UUID,
    SHIM_CLASS_VEC3, SHIM_CLASS_CODEC,
    SHIM_CLASS_STREAM_CODEC, SHIM_CLASS_DATA_RESULT,
    SHIM_CLASS_PATH, SHIM_CLASS_SYNCED_DATA,
    SHIM_CLASS_DYNAMIC_OPS, SHIM_CLASS_IMMUTABLE_MAP, SHIM_CLASS_IMMUTABLE_LIST, SHIM_CLASS_IMMUTABLE_SET,
    SHIM_CLASS_FLUID_STATE, SHIM_CLASS_FLUID,
    SHIM_CLASS_RANDOM_SOURCE, SHIM_CLASS_PLAYER, SHIM_CLASS_ITEM,
};
use crate::classloader::SHIM_CLASS_COMPOUND_TAG;
use crate::heap::{ClassId, JValue, ObjHandle};
use crate::host_abi::HostWorld;
use crate::mc_thunks::McRuntime;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

/// Mutable state behind every registered shim closure.
#[derive(Default)]
struct ShimState {
    builders: HashMap<i32, Vec<u16>>,
    lists: HashMap<i32, Vec<JValue>>,
    iterators: HashMap<i32, (Vec<JValue>, usize)>,
    maps: HashMap<i32, HashMap<String, JValue>>,
    /// Preserves the exact original JVM `JValue` key object for every entry
    /// inserted into `maps[handle]`, so `keySet()`/`entrySet()`/`forEach()`
    /// maintain exact JVM reference identity (`==`) for enums, `Direction`,
    /// `Block`, `ResourceLocation`, etc.
    map_keys: HashMap<i32, HashMap<String, JValue>>,
    map_order: HashMap<i32, MapOrder>,
    /// Singleton `Thread.currentThread()` handle so re-entrant locks
    /// (`AbstractQueuedSynchronizer` / `ReentrantLock`) recognize the
    /// owning thread via reference identity (`current == exclusiveOwnerThread`).
    main_thread: Option<ObjHandle>,
    next_thread_id: Option<i64>,
    optionals: HashMap<i32, Option<JValue>>,
    locations: HashMap<i32, (String, String)>,
    block_positions: HashMap<i32, (i32, i32, i32)>,
    air_item: Option<ObjHandle>,
    empty_stack: Option<ObjHandle>,
    item_stacks: HashMap<i32, i32>,
    item_ids: HashMap<i32, JValue>,
    item_components: HashMap<i32, HashMap<String, JValue>>,
    nbt_tags: HashMap<i32, NbtTag>,
    nbt_files: HashMap<String, JValue>,
    boxed: HashMap<i32, JValue>,
    boolean_constants: [Option<JValue>; 2],
    sets: HashMap<i32, Vec<JValue>>,
    stack_sets: std::collections::HashSet<i32>,
    enums: HashMap<i32, (String, i32)>,
    directions: HashMap<i32, (String, i32, i32, i32, i32)>,
    components: HashMap<i32, String>,
    exceptions: HashMap<i32, (String, String)>,
    block_entity_positions: HashMap<i32, JValue>,
    streams: HashMap<i32, Vec<JValue>>,
    int_streams: HashMap<i32, Vec<i32>>,
    collectors: HashMap<i32, CollectorKind>,
    deferred_registers: HashMap<i32, DeferredRegisterData>,
    deferred_holders: HashMap<i32, DeferredHolderData>,
    resource_keys: HashMap<i32, ResourceKeyData>,
    interned_keys: HashMap<ResourceKeyData, ObjHandle>,
    registries: HashMap<i32, RegistryData>,
    builtins: HashMap<&'static str, JValue>,
    item_handlers: HashMap<i32, Vec<JValue>>,
    block_states: HashMap<i32, BlockStateData>,
    blocks_air: HashMap<i32, bool>,
    stock_block_predicates: HashMap<&'static str, JValue>,
    state_builder_properties: HashMap<i32, std::collections::BTreeMap<String, ObjHandle>>,
    levels: HashMap<i32, LevelData>,
    byte_bufs: HashMap<i32, ByteBufState>,
    properties: HashMap<i32, String>,
    stock_properties: state_properties::Properties,
    chat_formattings: HashMap<i32, (String, i32)>,
    data_components: HashMap<i32, String>,
    tag_keys: HashMap<i32, (ObjHandle, ObjHandle)>,
    interned_tags: HashMap<(ObjHandle, String, String), ObjHandle>,
    constructors: HashMap<i32, reflected_factory::Constructor>,
    event_bus_listeners: HashMap<i32, Vec<JValue>>,
    minecraft_singleton: Option<JValue>,
    minecraft_objects: HashMap<String, JValue>,
    mod_list: Option<JValue>,
    // ---- shim pack #4 state ----
    uuids: HashMap<i32, (i64, i64)>,
    uuid_counter: u64,
    object_props: HashMap<i32, HashMap<String, JValue>>,
    map_entries: HashMap<i32, (JValue, JValue)>,
    vec3s: HashMap<i32, (f64, f64, f64)>,
    fluid_stacks: HashMap<i32, (JValue, i32)>,
    fluid_handlers: HashMap<i32, Vec<(JValue, i32, i32)>>,
    energy: HashMap<i32, EnergyData>,
    containers: HashMap<i32, Vec<JValue>>,
    codecs: HashMap<i32, CodecData>,
    stream_codecs: HashMap<i32, StreamCodecData>,
    data_results: HashMap<i32, Option<JValue>>,
    files: HashMap<i32, String>,
    render_state: HashMap<String, JValue>,
    component_patches: HashMap<i32, HashMap<String, JValue>>,
    item_damage: HashMap<i32, i32>,
    entity_data: HashMap<i32, HashMap<String, JValue>>,
    random_seed: HashMap<i32, u64>,
    // ---- wave #2 state ----
    iterator_sources: HashMap<i32, i32>,
    suppressed: HashMap<i32, Vec<JValue>>,
    // ---- wave #3 state ----
    entity_id_counter: i32,
    default_file_system: Option<ObjHandle>,
    directories: directories::Directories,
    system_properties: Option<ObjHandle>,
    boot_properties: Option<ObjHandle>,
    distributions: [Option<ObjHandle>; 2],
    methods: HashMap<i32, reflected_factory::Method>,
    services: service_loader::Services,
    class_loaders: class_loading::Loaders,
    initialization_failures: HashMap<String, ClassLoadError>,
    logging: java_logging::Logging,
    logger_identity: logger_identity::Loggers,
    logging_markers: logging_markers::Markers,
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

#[derive(Clone, PartialEq, Eq, Hash)]
struct ResourceKeyData {
    registry: String,
    namespace: String,
    path: String,
}

#[derive(Default)]
struct RegistryData {
    id: String,
    key: Option<JValue>,
    sync: bool,
    // Java uses reference identity for the reverse lookup.
    by_value: HashMap<i32, String>,
    entries: HashMap<String, JValue>,
    order: Vec<String>,
    holders: registry_holders::Holders,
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
    entities: Vec<JValue>,
    game_time: i64,
    day_time: i64,
    loaded_chunks: HashSet<(i32, i32)>,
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

    fn write_varlong(&mut self, value: i64) {
        let mut remaining = value as u64;
        loop {
            if remaining & !0x7F == 0 {
                self.data.push(remaining as u8);
                break;
            }
            self.data.push(((remaining & 0x7F) | 0x80) as u8);
            remaining >>= 7;
        }
    }

    fn read_varlong(&mut self) -> Result<i64, String> {
        let mut result: u64 = 0;
        let mut shift = 0_u32;
        loop {
            let byte = self.read_u8()?;
            result |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(result as i64);
            }
            shift += 7;
            if shift >= 70 {
                return Err("VarLong too long".to_owned());
            }
        }
    }

    fn write_utf(&mut self, text: &str) {
        let bytes = text.as_bytes();
        self.write_varint(bytes.len() as i32);
        self.data.extend_from_slice(bytes);
    }

    fn read_utf(&mut self) -> Result<String, String> {
        let len = self.read_varint()?.max(0) as usize;
        let bytes = self.read_exact(len)?;
        String::from_utf8(bytes).map_err(|err| format!("bad utf8: {err}"))
    }
}

#[derive(Clone, Debug)]
enum NbtTag {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(Vec<JValue>),
    Compound(HashMap<String, JValue>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl NbtTag {
    fn type_id(&self) -> i8 {
        match self {
            NbtTag::End => 0,
            NbtTag::Byte(_) => 1,
            NbtTag::Short(_) => 2,
            NbtTag::Int(_) => 3,
            NbtTag::Long(_) => 4,
            NbtTag::Float(_) => 5,
            NbtTag::Double(_) => 6,
            NbtTag::ByteArray(_) => 7,
            NbtTag::String(_) => 8,
            NbtTag::List(_) => 9,
            NbtTag::Compound(_) => 10,
            NbtTag::IntArray(_) => 11,
            NbtTag::LongArray(_) => 12,
        }
    }

}

#[derive(Clone, Default)]
struct EnergyData {
    energy: i32,
    capacity: i32,
    max_receive: i32,
    max_extract: i32,
    can_receive: bool,
    can_extract: bool,
}

#[derive(Clone)]
enum CodecData {
    Primitive(String),
}

#[derive(Clone)]
enum StreamCodecData {
    Primitive(String),
    Of {
        writer: JValue,
        reader: JValue,
    },
    StreamOf {
        encoder: JValue,
        decoder: JValue,
        member: bool,
    },
    Composite {
        parts: Vec<(i32, JValue)>,
        ctor: JValue,
    },
    Map {
        inner: i32,
        decode: JValue,
        encode: JValue,
    },
    MapOf {
        key_codec: i32,
        value_codec: i32,
        _factory: JValue,
    },
    Collection {
        inner: i32,
        factory: Option<JValue>,
    },
    Optional {
        inner: i32,
    },
    FromCodec(i32),
    Unit(JValue),
    Applied {
        inner: i32,
        _operation: JValue,
    },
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

fn format_integer_arg(state: &ShimState, value: JValue) -> Option<i64> {
    match value {
        JValue::I32(v) => Some(i64::from(v)),
        JValue::I64(v) => Some(v),
        JValue::F64(v) => Some(v as i64),
        JValue::Ref(handle) => state
            .boxed
            .get(&handle.0)
            .and_then(|inner| format_integer_arg(state, *inner)),
        JValue::Null => None,
    }
}

fn format_float_arg(state: &ShimState, value: JValue) -> Option<f64> {
    match value {
        JValue::I32(v) => Some(f64::from(v)),
        JValue::I64(v) => Some(v as f64),
        JValue::F64(v) => Some(v),
        JValue::Ref(handle) => state
            .boxed
            .get(&handle.0)
            .and_then(|inner| format_float_arg(state, *inner)),
        JValue::Null => None,
    }
}

fn group_decimal_integer(text: &str) -> String {
    let (sign, body) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text),
    };
    let (integer, fraction) = body.split_once('.').unwrap_or((body, ""));
    let mut grouped = String::new();
    for (index, ch) in integer.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let integer: String = grouped.chars().rev().collect();
    if fraction.is_empty() {
        format!("{sign}{integer}")
    } else {
        format!("{sign}{integer}.{fraction}")
    }
}

fn pad_formatted(text: String, width: usize, left: bool, zero: bool) -> String {
    let len = text.chars().count();
    if width <= len {
        return text;
    }
    let pad = width - len;
    if left {
        format!("{text}{}", " ".repeat(pad))
    } else if zero {
        if let Some(rest) = text.strip_prefix('-') {
            format!("-{}{rest}", "0".repeat(pad))
        } else if let Some(rest) = text.strip_prefix('+') {
            format!("+{}{rest}", "0".repeat(pad))
        } else {
            format!("{}{text}", "0".repeat(pad))
        }
    } else {
        format!("{}{text}", " ".repeat(pad))
    }
}

fn java_string_format(
    rt: &McRuntime,
    state: &ShimState,
    format: &str,
    args: &[JValue],
) -> Result<String, String> {
    let mut chars = format.chars().peekable();
    let mut out = String::new();
    let mut arg_index = 0_usize;
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        match chars.peek().copied() {
            Some('%') => {
                chars.next();
                out.push('%');
                continue;
            }
            Some('n') => {
                chars.next();
                out.push('\n');
                continue;
            }
            None => return Err("incomplete format specifier".to_owned()),
            _ => {}
        }
        let mut flags = String::new();
        while let Some(flag) = chars.peek().copied() {
            if matches!(flag, '-' | '+' | ' ' | '0' | ',' | '(' | '#') {
                flags.push(flag);
                chars.next();
            } else {
                break;
            }
        }
        let mut width_text = String::new();
        while let Some(digit) = chars.peek().copied() {
            if digit.is_ascii_digit() {
                width_text.push(digit);
                chars.next();
            } else {
                break;
            }
        }
        let width: usize = width_text.parse().unwrap_or(0);
        let mut precision: Option<usize> = None;
        if chars.peek() == Some(&'.') {
            chars.next();
            let mut precision_text = String::new();
            while let Some(digit) = chars.peek().copied() {
                if digit.is_ascii_digit() {
                    precision_text.push(digit);
                    chars.next();
                } else {
                    break;
                }
            }
            precision = Some(precision_text.parse().unwrap_or(0));
        }
        let conversion = chars
            .next()
            .ok_or_else(|| "incomplete format specifier".to_owned())?;
        let value = args.get(arg_index).copied().unwrap_or(JValue::Null);
        arg_index += 1;
        let left = flags.contains('-');
        let zero = flags.contains('0');
        let formatted = match conversion {
            's' | 'S' => {
                let mut text = stringify(rt, state, value);
                if let Some(limit) = precision {
                    text = text.chars().take(limit).collect();
                }
                if conversion == 'S' {
                    text.to_uppercase()
                } else {
                    text
                }
            }
            'd' => {
                let integer = format_integer_arg(state, value)
                    .ok_or_else(|| format!("%d argument is not integral: {value:?}"))?;
                if flags.contains('+') && integer >= 0 {
                    format!("+{integer}")
                } else if flags.contains(' ') && integer >= 0 {
                    format!(" {integer}")
                } else {
                    integer.to_string()
                }
            }
            'f' => {
                let float = format_float_arg(state, value)
                    .ok_or_else(|| format!("%f argument is not numeric: {value:?}"))?;
                let digits = precision.unwrap_or(6);
                let mut text = format!("{float:.digits$}");
                if flags.contains(',') {
                    text = group_decimal_integer(&text);
                }
                if flags.contains('+') && !text.starts_with('-') {
                    text.insert(0, '+');
                } else if flags.contains(' ') && !text.starts_with('-') {
                    text.insert(0, ' ');
                }
                text
            }
            'x' | 'X' => {
                let integer = format_integer_arg(state, value)
                    .ok_or_else(|| format!("%x argument is not integral: {value:?}"))?;
                let text = if integer < 0 {
                    format!("{:x}", integer as u64)
                } else {
                    format!("{integer:x}")
                };
                if conversion == 'X' {
                    text.to_uppercase()
                } else {
                    text
                }
            }
            'b' | 'B' => {
                let truth = match value {
                    JValue::Null => false,
                    JValue::Ref(handle) => match state.boxed.get(&handle.0) {
                        Some(JValue::I32(v)) => *v != 0,
                        Some(_) => true,
                        None => true,
                    },
                    _ => true,
                };
                let text = if truth { "true" } else { "false" };
                if conversion == 'B' {
                    text.to_uppercase()
                } else {
                    text.to_owned()
                }
            }
            'c' | 'C' => {
                let code = format_integer_arg(state, value).unwrap_or(-1);
                let text = if code >= 0 {
                    char::from_u32(code as u32)
                        .unwrap_or('\u{fffd}')
                        .to_string()
                } else {
                    stringify(rt, state, value)
                        .chars()
                        .next()
                        .unwrap_or('\u{fffd}')
                        .to_string()
                };
                if conversion == 'C' {
                    text.to_uppercase()
                } else {
                    text
                }
            }
            other => {
                return Err(format!("unsupported format conversion %{other}"));
            }
        };
        out.push_str(&pad_formatted(formatted, width, left, zero));
    }
    Ok(out)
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
                return String::from_utf16_lossy(text);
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
            if state.enums.contains_key(&a.0) && state.enums.contains_key(&b.0) {
                // Identical handles already returned true. Distinct enum
                // classes can have the same constant name and ordinal.
                return false;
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

fn string_key(text: &str) -> String {
    format!("s:{text}")
}

fn key_of(rt: &McRuntime, state: &ShimState, value: JValue) -> String {
    match value {
        JValue::Null => "n:".to_owned(),
        JValue::I32(int_value) => format!("i:{int_value}"),
        JValue::I64(long_value) => format!("l:{long_value}"),
        JValue::F64(float_value) => format!("f:{}", float_value.to_bits()),
        JValue::Ref(handle) => {
            if let Some(text) = heap_string(rt, value) {
                return string_key(&text);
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

fn air_item(rt: &mut McRuntime, state: &mut ShimState) -> JValue {
    let handle = *state.air_item.get_or_insert_with(|| rt.heap.alloc_instance(SHIM_CLASS_ITEM, 0));
    state.data_components.entry(handle.0).or_insert_with(|| "item:AIR".to_owned());
    JValue::Ref(handle)
}

fn stack_item(rt: &mut McRuntime, state: &mut ShimState, handle: ObjHandle) -> JValue {
    if item_count(rt, state, handle) == 0 {
        return air_item(rt, state);
    }
    state.item_ids.get(&handle.0).copied().unwrap_or(JValue::Null)
}

fn item_count(rt: &McRuntime, state: &ShimState, handle: ObjHandle) -> i32 {
    if state.empty_stack == Some(handle)
        || state.air_item.is_some_and(|air| state.item_ids.get(&handle.0) == Some(&JValue::Ref(air)))
    {
        return 0;
    }
    if let Some(count) = state.item_stacks.get(&handle.0) {
        return (*count).max(0);
    }
    rt.heap
        .get_field(handle, 1)
        .ok()
        .and_then(|value| value.as_i32())
        .unwrap_or(0)
}

fn set_item_count(rt: &mut McRuntime, state: &mut ShimState, handle: ObjHandle, count: i32) {
    // Inventory limits constrain insertion. ItemStack itself stores the raw Java int.
    state.item_stacks.insert(handle.0, count);
    mirror_field(rt, handle, 1, JValue::I32(count));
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

// FileSystem obtains its separators and working directory through getProperties,
// while mods often call getProperty directly. Both read one per-loader snapshot.
fn system_properties(loader: &ModClassLoader, st: &mut ShimState, rt: &mut McRuntime) -> Result<ObjHandle, String> {
    if let Some(handle) = st.system_properties {
        return Ok(handle);
    }
    let mut values = HashMap::new();
    for (key, value) in platform_properties::snapshot(loader.java_home())? {
        values.insert(string_key(key), JValue::Ref(rt.heap.alloc_string(value)));
    }
    let handle = rt.heap.alloc_instance(crate::heap::CLASS_HASH_MAP, 0);
    // The JDK keeps a private startup copy even when code changes System
    // properties before the first lazy VM access.
    let saved = rt.heap.alloc_instance(crate::heap::CLASS_HASH_MAP, 0);
    st.maps.insert(saved.0, values.clone());
    st.boot_properties = Some(saved);
    st.maps.insert(handle.0, values);
    st.system_properties = Some(handle);
    Ok(handle)
}

fn distribution(st: &mut ShimState, rt: &mut McRuntime, ordinal: usize) -> JValue {
    let handle = *st.distributions[ordinal].get_or_insert_with(|| {
        rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_DIST, 0)
    });
    st.enums.entry(handle.0).or_insert_with(|| {
        (["CLIENT", "DEDICATED_SERVER"][ordinal].to_owned(), ordinal as i32)
    });
    JValue::Ref(handle)
}

fn parse_location(text: &str) -> (String, String) {
    let (ns, path) = text.split_once(':').unwrap_or(("minecraft", text));
    (if ns.is_empty() { "minecraft" } else { ns }.to_owned(), path.to_owned())
}

fn valid_location(ns: &str, path: &str) -> bool {
    let valid = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-');
    ns.bytes().all(valid) && path.bytes().all(|c| c == b'/' || valid(c))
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

// Both the no-loader native bridge and getstatic must see the same objects.
fn boolean_constant(rt: &mut McRuntime, state: &mut ShimState, value: bool) -> JValue {
    let slot = usize::from(value);
    if let Some(existing) = state.boolean_constants[slot] {
        return existing;
    }
    let boxed = alloc_boxed(rt, state, SHIM_CLASS_BOOLEAN, JValue::I32(i32::from(value)));
    state.boolean_constants[slot] = Some(boxed);
    boxed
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
    let handle = rt.heap.alloc_instance(SHIM_CLASS_DIRECTION, 2);
    let label = rt.heap.alloc_string(entry.0.to_owned());
    mirror_field(rt, handle, 1, JValue::Ref(label));
    state
        .directions
        .insert(handle.0, (entry.0.to_owned(), entry.1, entry.2, entry.3, entry.4));
    mirror_field(rt, handle, 0, JValue::I32(entry.4));
    JValue::Ref(handle)
}

fn direction_of(state: &ShimState, handle: ObjHandle) -> Option<(String, i32, i32, i32, i32)> {
    state.directions.get(&handle.0).cloned()
}

fn component_style(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    rt: &mut McRuntime,
    handle: ObjHandle,
) -> Result<JValue, ClassLoadError> {
    if rt.heap.class_id_of(handle) != Some(SHIM_CLASS_COMPONENT) {
        return Err("expected a lightweight text component".to_owned().into());
    }
    // Explicit setStyle(null) is distinguishable from an untouched component.
    if let Some(style) = lock(state).object_props.get(&handle.0).and_then(|p| p.get("style")).copied() {
        return Ok(style);
    }
    const STYLE: &str = "net/minecraft/network/chat/Style";
    loader.ensure_initialized(STYLE, rt)?;
    loader.get_static(STYLE, "EMPTY").filter(|v| !is_null_value(*v))
        .ok_or_else(|| ClassLoadError::FieldNotFound(format!("{STYLE}.EMPTY")))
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

// ---------- shim pack #4 helpers: NBT, UUID, collections, math ----------

fn nbt_class_id(tag: &NbtTag) -> ClassId {
    match tag {
        NbtTag::End => SHIM_CLASS_TAG,
        NbtTag::Byte(_) => SHIM_CLASS_BYTE_TAG,
        NbtTag::Short(_) => SHIM_CLASS_SHORT_TAG,
        NbtTag::Int(_) => SHIM_CLASS_INT_TAG,
        NbtTag::Long(_) => SHIM_CLASS_LONG_TAG,
        NbtTag::Float(_) => SHIM_CLASS_FLOAT_TAG,
        NbtTag::Double(_) => SHIM_CLASS_DOUBLE_TAG,
        NbtTag::ByteArray(_) => SHIM_CLASS_BYTE_ARRAY_TAG,
        NbtTag::String(_) => SHIM_CLASS_STRING_TAG,
        NbtTag::List(_) => SHIM_CLASS_LIST_TAG,
        NbtTag::Compound(_) => SHIM_CLASS_COMPOUND_TAG,
        NbtTag::IntArray(_) => SHIM_CLASS_INT_ARRAY_TAG,
        NbtTag::LongArray(_) => SHIM_CLASS_LONG_ARRAY_TAG,
    }
}

fn alloc_nbt_tag(rt: &mut McRuntime, state: &mut ShimState, tag: NbtTag) -> JValue {
    let handle = rt.heap.alloc_instance(nbt_class_id(&tag), 0);
    state.nbt_tags.insert(handle.0, tag);
    JValue::Ref(handle)
}

fn alloc_nbt_compound(rt: &mut McRuntime, state: &mut ShimState) -> JValue {
    alloc_nbt_tag(rt, state, NbtTag::Compound(HashMap::new()))
}

fn alloc_nbt_list(rt: &mut McRuntime, state: &mut ShimState, items: Vec<JValue>) -> JValue {
    alloc_nbt_tag(rt, state, NbtTag::List(items))
}

fn nbt_wrap_value(rt: &mut McRuntime, state: &mut ShimState, value: JValue) -> JValue {
    if let Some(handle) = value.as_ref()
        && state.nbt_tags.contains_key(&handle.0)
    {
        return value;
    }
    if let Some(text) = heap_string(rt, value) {
        return alloc_nbt_tag(rt, state, NbtTag::String(text));
    }
    match value {
        JValue::I32(v) => alloc_nbt_tag(rt, state, NbtTag::Int(v)),
        JValue::I64(v) => alloc_nbt_tag(rt, state, NbtTag::Long(v)),
        JValue::F64(v) => alloc_nbt_tag(rt, state, NbtTag::Double(v)),
        JValue::Null => JValue::Null,
        _ => value,
    }
}

fn nbt_deep_copy(rt: &mut McRuntime, state: &mut ShimState, value: JValue) -> JValue {
    let Some(handle) = value.as_ref() else {
        return value;
    };
    let Some(tag) = state.nbt_tags.get(&handle.0).cloned() else {
        return value;
    };
    match tag {
        NbtTag::Compound(map) => {
            let mut copied = HashMap::with_capacity(map.len());
            for (key, child) in map {
                copied.insert(key, nbt_deep_copy(rt, state, child));
            }
            alloc_nbt_tag(rt, state, NbtTag::Compound(copied))
        }
        NbtTag::List(items) => {
            let copied: Vec<JValue> = items
                .into_iter()
                .map(|item| nbt_deep_copy(rt, state, item))
                .collect();
            alloc_nbt_list(rt, state, copied)
        }
        other => alloc_nbt_tag(rt, state, other),
    }
}

fn nbt_escape_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn nbt_stringify(state: &ShimState, value: JValue) -> String {
    let Some(handle) = value.as_ref() else {
        return "null".to_owned();
    };
    let Some(tag) = state.nbt_tags.get(&handle.0) else {
        return format!("object#{}", handle.0);
    };
    match tag {
        NbtTag::End => "END".to_owned(),
        NbtTag::Byte(v) => format!("{v}b"),
        NbtTag::Short(v) => format!("{v}s"),
        NbtTag::Int(v) => v.to_string(),
        NbtTag::Long(v) => format!("{v}L"),
        NbtTag::Float(v) => format!("{}f", format_f64(f64::from(*v))),
        NbtTag::Double(v) => format!("{}d", format_f64(*v)),
        NbtTag::ByteArray(values) => {
            let parts: Vec<String> = values.iter().map(|v| format!("{v}b")).collect();
            format!("[B;{}]", parts.join(","))
        }
        NbtTag::String(text) => nbt_escape_string(text),
        NbtTag::List(items) => {
            let parts: Vec<String> = items.iter().map(|item| nbt_stringify(state, *item)).collect();
            format!("[{}]", parts.join(","))
        }
        NbtTag::Compound(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{}:{}", key, nbt_stringify(state, map[key])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        NbtTag::IntArray(values) => {
            let parts: Vec<String> = values.iter().map(i32::to_string).collect();
            format!("[I;{}]", parts.join(","))
        }
        NbtTag::LongArray(values) => {
            let parts: Vec<String> = values.iter().map(|v| format!("{v}L")).collect();
            format!("[L;{}]", parts.join(","))
        }
    }
}

fn nbt_equal(state: &ShimState, lhs: JValue, rhs: JValue) -> bool {
    let Some(lh) = lhs.as_ref() else { return false; };
    let Some(rh) = rhs.as_ref() else { return false; };
    if lh == rh {
        return true;
    }
    let (Some(a), Some(b)) = (state.nbt_tags.get(&lh.0), state.nbt_tags.get(&rh.0)) else {
        return false;
    };
    if a.type_id() != b.type_id() {
        return false;
    }
    match (a, b) {
        (NbtTag::Byte(x), NbtTag::Byte(y)) => x == y,
        (NbtTag::Short(x), NbtTag::Short(y)) => x == y,
        (NbtTag::Int(x), NbtTag::Int(y)) => x == y,
        (NbtTag::Long(x), NbtTag::Long(y)) => x == y,
        (NbtTag::Float(x), NbtTag::Float(y)) => x.to_bits() == y.to_bits(),
        (NbtTag::Double(x), NbtTag::Double(y)) => x.to_bits() == y.to_bits(),
        (NbtTag::String(x), NbtTag::String(y)) => x == y,
        (NbtTag::IntArray(x), NbtTag::IntArray(y)) => x == y,
        (NbtTag::LongArray(x), NbtTag::LongArray(y)) => x == y,
        (NbtTag::ByteArray(x), NbtTag::ByteArray(y)) => x == y,
        _ => nbt_stringify(state, lhs) == nbt_stringify(state, rhs),
    }
}

#[derive(Clone, Debug)]
enum ParsedNbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    List(Vec<ParsedNbt>),
    Compound(Vec<(String, ParsedNbt)>),
    ByteArray(Vec<i8>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

struct SnbtParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> SnbtParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<ParsedNbt, String> {
        match self.peek().ok_or_else(|| "unexpected end of SNBT".to_owned())? {
            b'{' => self.parse_compound(),
            b'[' => self.parse_bracket(),
            b'"' | b'\'' => Ok(ParsedNbt::String(self.parse_quoted()?)),
            _ => self.parse_primitive(),
        }
    }

    fn parse_quoted(&mut self) -> Result<String, String> {
        self.skip_ws();
        let quote = self.bytes.get(self.pos).copied().unwrap_or(b'"');
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let byte = self.bytes[self.pos];
            self.pos += 1;
            if byte == quote {
                return Ok(out);
            }
            if byte == b'\\' && self.pos < self.bytes.len() {
                let escaped = self.bytes[self.pos];
                self.pos += 1;
                match escaped {
                    b'n' => out.push('\n'),
                    b't' => out.push('\t'),
                    b'r' => out.push('\r'),
                    other => out.push(other as char),
                }
            } else {
                out.push(byte as char);
            }
        }
        Err("unterminated SNBT string".to_owned())
    }

    fn parse_key(&mut self) -> Result<String, String> {
        if matches!(self.peek(), Some(b'"') | Some(b'\'')) {
            return self.parse_quoted();
        }
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let byte = self.bytes[self.pos];
            if byte == b':' || byte.is_ascii_whitespace() || byte == b',' || byte == b'}' {
                break;
            }
            self.pos += 1;
        }
        if self.pos == start {
            return Err("empty SNBT key".to_owned());
        }
        Ok(String::from_utf8_lossy(&self.bytes[start..self.pos]).into_owned())
    }

    fn parse_compound(&mut self) -> Result<ParsedNbt, String> {
        self.pos += 1;
        let mut entries = Vec::new();
        loop {
            self.skip_ws();
            match self.bytes.get(self.pos).copied() {
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(ParsedNbt::Compound(entries));
                }
                None => return Err("unterminated SNBT compound".to_owned()),
                _ => {}
            }
            let key = self.parse_key()?;
            self.skip_ws();
            if self.bytes.get(self.pos).copied() != Some(b':') {
                return Err(format!("expected ':' after SNBT key {key}"));
            }
            self.pos += 1;
            let value = self.parse_value()?;
            entries.push((key, value));
            self.skip_ws();
            if self.bytes.get(self.pos).copied() == Some(b',') {
                self.pos += 1;
            }
        }
    }

    fn parse_bracket(&mut self) -> Result<ParsedNbt, String> {
        self.pos += 1;
        self.skip_ws();
        if matches!(self.bytes.get(self.pos).copied(), Some(b'B' | b'I' | b'L'))
            && self.bytes.get(self.pos + 1).copied() == Some(b';')
        {
            let kind = self.bytes[self.pos];
            self.pos += 2;
            let mut items = Vec::new();
            loop {
                self.skip_ws();
                if self.bytes.get(self.pos).copied() == Some(b']') {
                    self.pos += 1;
                    break;
                }
                let parsed = self.parse_primitive()?;
                items.push(parsed);
                self.skip_ws();
                if self.bytes.get(self.pos).copied() == Some(b',') {
                    self.pos += 1;
                }
            }
            return match kind {
                b'B' => Ok(ParsedNbt::ByteArray(
                    items
                        .into_iter()
                        .map(|item| match item {
                            ParsedNbt::Byte(v) => v,
                            ParsedNbt::Int(v) => v as i8,
                            _ => 0,
                        })
                        .collect(),
                )),
                b'I' => Ok(ParsedNbt::IntArray(
                    items
                        .into_iter()
                        .map(|item| match item {
                            ParsedNbt::Int(v) => v,
                            _ => 0,
                        })
                        .collect(),
                )),
                _ => Ok(ParsedNbt::LongArray(
                    items
                        .into_iter()
                        .map(|item| match item {
                            ParsedNbt::Long(v) => v,
                            ParsedNbt::Int(v) => i64::from(v),
                            _ => 0,
                        })
                        .collect(),
                )),
            };
        }
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.bytes.get(self.pos).copied() == Some(b']') {
                self.pos += 1;
                return Ok(ParsedNbt::List(items));
            }
            if self.pos >= self.bytes.len() {
                return Err("unterminated SNBT list".to_owned());
            }
            items.push(self.parse_value()?);
            self.skip_ws();
            if self.bytes.get(self.pos).copied() == Some(b',') {
                self.pos += 1;
            }
        }
    }

    fn parse_primitive(&mut self) -> Result<ParsedNbt, String> {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let byte = self.bytes[self.pos];
            if byte.is_ascii_whitespace() || matches!(byte, b',' | b']' | b'}' | b':') {
                break;
            }
            self.pos += 1;
        }
        let token = String::from_utf8_lossy(&self.bytes[start..self.pos]).into_owned();
        if token.is_empty() {
            return Err("empty SNBT token".to_owned());
        }
        if token == "true" {
            return Ok(ParsedNbt::Byte(1));
        }
        if token == "false" {
            return Ok(ParsedNbt::Byte(0));
        }
        if let Some(rest) = token.strip_suffix('b')
            && let Ok(v) = rest.parse::<i8>() {
                return Ok(ParsedNbt::Byte(v));
            }
        if let Some(rest) = token.strip_suffix('s')
            && let Ok(v) = rest.parse::<i16>() {
                return Ok(ParsedNbt::Short(v));
            }
        if let Some(rest) = token.strip_suffix('L')
            && let Ok(v) = rest.parse::<i64>() {
                return Ok(ParsedNbt::Long(v));
            }
        if let Some(rest) = token.strip_suffix('f')
            && let Ok(v) = rest.parse::<f32>() {
                return Ok(ParsedNbt::Float(v));
            }
        if let Some(rest) = token.strip_suffix('d')
            && let Ok(v) = rest.parse::<f64>() {
                return Ok(ParsedNbt::Double(v));
            }
        if let Ok(v) = token.parse::<i32>() {
            return Ok(ParsedNbt::Int(v));
        }
        if let Ok(v) = token.parse::<f64>() {
            return Ok(ParsedNbt::Double(v));
        }
        Ok(ParsedNbt::String(token))
    }
}

fn parsed_to_nbt(rt: &mut McRuntime, state: &mut ShimState, parsed: &ParsedNbt) -> JValue {
    match parsed {
        ParsedNbt::Byte(v) => alloc_nbt_tag(rt, state, NbtTag::Byte(*v)),
        ParsedNbt::Short(v) => alloc_nbt_tag(rt, state, NbtTag::Short(*v)),
        ParsedNbt::Int(v) => alloc_nbt_tag(rt, state, NbtTag::Int(*v)),
        ParsedNbt::Long(v) => alloc_nbt_tag(rt, state, NbtTag::Long(*v)),
        ParsedNbt::Float(v) => alloc_nbt_tag(rt, state, NbtTag::Float(*v)),
        ParsedNbt::Double(v) => alloc_nbt_tag(rt, state, NbtTag::Double(*v)),
        ParsedNbt::String(v) => alloc_nbt_tag(rt, state, NbtTag::String(v.clone())),
        ParsedNbt::ByteArray(v) => alloc_nbt_tag(rt, state, NbtTag::ByteArray(v.clone())),
        ParsedNbt::IntArray(v) => alloc_nbt_tag(rt, state, NbtTag::IntArray(v.clone())),
        ParsedNbt::LongArray(v) => alloc_nbt_tag(rt, state, NbtTag::LongArray(v.clone())),
        ParsedNbt::List(items) => {
            let children: Vec<JValue> = items
                .iter()
                .map(|item| parsed_to_nbt(rt, state, item))
                .collect();
            alloc_nbt_list(rt, state, children)
        }
        ParsedNbt::Compound(entries) => {
            let mut map = HashMap::new();
            for (key, value) in entries {
                let child = parsed_to_nbt(rt, state, value);
                map.insert(key.clone(), child);
            }
            alloc_nbt_tag(rt, state, NbtTag::Compound(map))
        }
    }
}

fn alloc_uuid(rt: &mut McRuntime, state: &mut ShimState, msb: i64, lsb: i64) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_UUID, 0);
    state.uuids.insert(handle.0, (msb, lsb));
    JValue::Ref(handle)
}

fn uuid_bits(state: &ShimState, handle: ObjHandle) -> Option<(i64, i64)> {
    state.uuids.get(&handle.0).copied()
}

fn parse_uuid_text(text: &str) -> Result<(i64, i64), String> {
    let hex: String = text.chars().filter(|ch| *ch != '-').collect();
    if hex.len() != 32 {
        return Err(format!("invalid UUID string: {text}"));
    }
    let high = u64::from_str_radix(&hex[..16], 16)
        .map_err(|_| format!("invalid UUID string: {text}"))?;
    let low = u64::from_str_radix(&hex[16..], 16)
        .map_err(|_| format!("invalid UUID string: {text}"))?;
    Ok((high as i64, low as i64))
}

fn uuid_to_string_text(msb: i64, lsb: i64) -> String {
    let high = msb as u64;
    let low = lsb as u64;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        high >> 32,
        (high >> 16) & 0xFFFF,
        high & 0xFFFF,
        low >> 48,
        low & 0x0000_FFFF_FFFF_FFFF
    )
}

fn next_uuid_bits(state: &mut ShimState) -> (i64, i64) {
    state.uuid_counter = state.uuid_counter.wrapping_add(1);
    let mut seed = state.uuid_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ 0xA5A5_5A5A_1234_5678;
    seed ^= seed >> 30;
    seed = seed.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    seed ^= seed >> 27;
    seed = seed.wrapping_mul(0x94D0_49BB_1331_11EB);
    seed ^= seed >> 31;
    let high = (seed as i64 & !0xF000_i64) | 0x4000_i64;
    let low = (seed.rotate_left(29) as i64 & !(0xC000_0000_0000_0000_u64 as i64))
        | 0x8000_0000_0000_0000_u64 as i64;
    (high, low)
}

fn object_prop_int(state: &ShimState, handle: ObjHandle, key: &str, default: i32) -> i32 {
    state
        .object_props
        .get(&handle.0)
        .and_then(|props| props.get(key))
        .and_then(|value| value.as_i32())
        .unwrap_or(default)
}

fn object_prop_get(state: &ShimState, handle: ObjHandle, key: &str) -> JValue {
    state
        .object_props
        .get(&handle.0)
        .and_then(|props| props.get(key))
        .copied()
        .unwrap_or(JValue::Null)
}

fn set_object_prop(state: &mut ShimState, handle: ObjHandle, key: &str, value: JValue) {
    state
        .object_props
        .entry(handle.0)
        .or_default()
        .insert(key.to_owned(), value);
}



fn alloc_map_entry(
    rt: &mut McRuntime,
    state: &mut ShimState,
    key: JValue,
    value: JValue,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_MAP_ENTRY, 0);
    state.map_entries.insert(handle.0, (key, value));
    JValue::Ref(handle)
}

fn alloc_immutable_list(
    rt: &mut McRuntime,
    state: &mut ShimState,
    items: Vec<JValue>,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_IMMUTABLE_LIST, 0);
    state.lists.insert(handle.0, items);
    JValue::Ref(handle)
}


fn alloc_immutable_set(
    rt: &mut McRuntime,
    state: &mut ShimState,
    items: Vec<JValue>,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_IMMUTABLE_SET, 0);
    state.sets.insert(handle.0, items);
    JValue::Ref(handle)
}

fn alloc_hash_set(
    rt: &mut McRuntime,
    state: &mut ShimState,
    items: Vec<JValue>,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
    state.sets.insert(handle.0, items);
    JValue::Ref(handle)
}

fn f32_arg(args: &[JValue], index: usize) -> Result<f32, String> {
    match args.get(index) {
        Some(JValue::F64(value)) => Ok(*value as f32),
        Some(JValue::I32(value)) => Ok(*value as f32),
        Some(JValue::I64(value)) => Ok(*value as f32),
        slot => Err(format!("arg {index} not float: {slot:?}")),
    }
}

fn f64_arg(args: &[JValue], index: usize) -> Result<f64, String> {
    match args.get(index) {
        Some(JValue::F64(value)) => Ok(*value),
        Some(JValue::I32(value)) => Ok(f64::from(*value)),
        Some(JValue::I64(value)) => Ok(*value as f64),
        slot => Err(format!("arg {index} not double: {slot:?}")),
    }
}

fn bool_arg(args: &[JValue], index: usize) -> bool {
    match args.get(index) {
        Some(JValue::I32(v)) => *v != 0,
        Some(JValue::I64(v)) => *v != 0,
        Some(JValue::F64(v)) => *v != 0.0,
        Some(JValue::Ref(handle)) => !handle.is_null(),
        _ => false,
    }
}

fn set_array_elem(rt: &mut McRuntime, handle: ObjHandle, index: usize, value: JValue) {
    if rt.heap.set_field(handle, index, value).is_ok() {
        return;
    }
    if let Some(int_value) = value.as_i32() {
        let _ = rt.heap.int_array_set(handle, index, int_value);
    }
}

fn default_value_cmp(
    rt: &McRuntime,
    state: &ShimState,
    lhs: JValue,
    rhs: JValue,
) -> std::cmp::Ordering {
    let unbox = |value: JValue| -> JValue {
        if let Some(handle) = value.as_ref()
            && let Some(inner) = state.boxed.get(&handle.0)
        {
            return *inner;
        }
        value
    };
    match (unbox(lhs), unbox(rhs)) {
        (JValue::I32(a), JValue::I32(b)) => a.cmp(&b),
        (JValue::I64(a), JValue::I64(b)) => a.cmp(&b),
        (JValue::I32(a), JValue::I64(b)) => i64::from(a).cmp(&b),
        (JValue::I64(a), JValue::I32(b)) => a.cmp(&i64::from(b)),
        (JValue::F64(a), JValue::F64(b)) => a.total_cmp(&b),
        (JValue::F64(a), JValue::I32(b)) => a.total_cmp(&f64::from(b)),
        (JValue::I32(a), JValue::F64(b)) => f64::from(a).total_cmp(&b),
        (JValue::F64(a), JValue::I64(b)) => a.total_cmp(&(b as f64)),
        (JValue::I64(a), JValue::F64(b)) => (a as f64).total_cmp(&b),
        (a, b) => stringify(rt, state, a).cmp(&stringify(rt, state, b)),
    }
}

fn extract_collection_items(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    rt: &mut McRuntime,
    source: JValue,
) -> Vec<JValue> {
    let Some(h) = source.as_ref() else {
        return Vec::new();
    };
    {
        let st = lock(state);
        if let Some(items) = st
            .lists
            .get(&h.0)
            .or_else(|| st.sets.get(&h.0))
            .or_else(|| st.containers.get(&h.0))
        {
            return items.clone();
        }
    }
    if let Ok(Some(JValue::Ref(arr))) =
        invoke_object_method(loader, rt, source, "toArray", "()[Ljava/lang/Object;", &[])
        && let Some(len) = array_len_of(rt, arr)
    {
        let mut out = Vec::with_capacity(len);
        for idx in 0..len {
            out.push(array_elem_of(rt, arr, idx).unwrap_or(JValue::Null));
        }
        return out;
    }
    Vec::new()
}

fn sort_values_by_comparator(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    rt: &mut McRuntime,
    values: &mut [JValue],
    comparator: JValue,
) -> Result<(), String> {
    if values.len() < 2 {
        return Ok(());
    }
    if is_null_value(comparator) {
        let st = lock(state);
        values.sort_by(|a, b| default_value_cmp(rt, &st, *a, *b));
        return Ok(());
    }
    // Stable insertion sort invoking the comparator shim through the loader.
    for i in 1..values.len() {
        let mut j = i;
        while j > 0 {
            let cmp = match invoke_object_method(
                loader,
                rt,
                comparator,
                "compare",
                "(Ljava/lang/Object;Ljava/lang/Object;)I",
                &[values[j - 1], values[j]],
            ) {
                Ok(value) => value.unwrap_or(JValue::I32(0)),
                Err(_) => loader
                    .invoke_static(
                        "java/util/Comparator",
                        "compare",
                        "(Ljava/lang/Object;Ljava/lang/Object;)I",
                        &[comparator, values[j - 1], values[j]],
                        rt,
                    )
                    .map_err(|err| err.to_string())?
                    .unwrap_or(JValue::I32(0)),
            };
            let greater = matches!(cmp, JValue::I32(v) if v > 0);
            if !greater {
                break;
            }
            values.swap(j - 1, j);
            j -= 1;
        }
    }
    Ok(())
}

fn alloc_codec(rt: &mut McRuntime, state: &mut ShimState, data: CodecData) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_CODEC, 0);
    state.codecs.insert(handle.0, data);
    JValue::Ref(handle)
}


fn alloc_stream_codec(
    rt: &mut McRuntime,
    state: &mut ShimState,
    data: StreamCodecData,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_STREAM_CODEC, 0);
    state.stream_codecs.insert(handle.0, data);
    JValue::Ref(handle)
}

fn alloc_data_result_ok(rt: &mut McRuntime, state: &mut ShimState, value: JValue) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_DATA_RESULT, 0);
    state.data_results.insert(handle.0, Some(value));
    JValue::Ref(handle)
}



fn next_random(state: &mut ShimState, handle: i32) -> u64 {
    let mut x = state.random_seed.get(&handle).copied().unwrap_or(0x9E37_79B9_7F4A_7C15);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    state.random_seed.insert(handle, x);
    x
}

/// SplitMix64 draw for `java.util.Random` seeded state.
fn next_splitmix64(state: &mut ShimState, handle: i32) -> u64 {
    let entry = state
        .random_seed
        .entry(handle)
        .or_insert(0x1234_5678_9ABC_DEF0);
    *entry = entry.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *entry;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn action_name(state: &Arc<Mutex<ShimState>>, handle: Option<ObjHandle>) -> String {
    let Some(handle) = handle else {
        return String::new();
    };
    let st = lock(state);
    if let Some((name, _)) = st.enums.get(&handle.0) {
        return name.clone();
    }
    st.object_props
        .get(&handle.0)
        .and_then(|props| props.get("enum_name"))
        .and_then(|value| value.as_ref())
        .map(|h| h.0.to_string())
        .unwrap_or_default()
}

fn nbt_tag_from_stack(rt: &mut McRuntime, state: &mut ShimState, stack: JValue) -> JValue {
    let Some(handle) = stack.as_ref() else {
        return alloc_nbt_compound(rt, state);
    };
    let count = state.item_stacks.get(&handle.0).copied().unwrap_or(0);
    let damage = state.item_damage.get(&handle.0).copied().unwrap_or(0);
    let item = state.item_ids.get(&handle.0).copied().unwrap_or(JValue::Null);
    let item_name = item
        .as_ref()
        .and_then(|item_handle| state.data_components.get(&item_handle.0).cloned())
        .unwrap_or_else(|| "minecraft:air".to_owned());
    let id_tag = alloc_nbt_tag(rt, state, NbtTag::String(item_name));
    let count_tag = alloc_nbt_tag(rt, state, NbtTag::Int(count));
    let damage_tag = alloc_nbt_tag(rt, state, NbtTag::Int(damage));
    let mut map = HashMap::new();
    map.insert("id".to_owned(), id_tag);
    map.insert("count".to_owned(), count_tag);
    map.insert("Damage".to_owned(), damage_tag);
    let components = state.item_components.get(&handle.0).cloned().unwrap_or_default();
    if !components.is_empty() {
        let mut comp_map = HashMap::new();
        for (key, value) in components {
            let wrapped = nbt_wrap_value(rt, state, value);
            comp_map.insert(key, wrapped);
        }
        let comp_tag = alloc_nbt_tag(rt, state, NbtTag::Compound(comp_map));
        map.insert("components".to_owned(), comp_tag);
    }
    alloc_nbt_tag(rt, state, NbtTag::Compound(map))
}

fn alloc_bare_object(
    rt: &mut McRuntime,
    state: &Arc<Mutex<ShimState>>,
    class_id: ClassId,
) -> ObjHandle {
    let handle = rt.heap.alloc_instance(class_id, 0);
    lock(state).object_props.entry(handle.0).or_default();
    handle
}

fn dedup_values(rt: &McRuntime, state: &ShimState, items: Vec<JValue>) -> Vec<JValue> {
    let mut out: Vec<JValue> = Vec::with_capacity(items.len());
    for item in items {
        if !out
            .iter()
            .any(|existing| values_equal(rt, state, *existing, item))
        {
            out.push(item);
        }
    }
    out
}

fn builtin_supertypes(name: &str) -> &'static [&'static str] {
    match name {
        "net/minecraft/core/component/DataComponentType$Builder$SimpleType" => &["net/minecraft/core/component/DataComponentType"],
        "java/util/ArrayList" | "java/util/Vector" | "java/util/Stack" | "java/util/AbstractList" => &[
            "java/util/List",
            "java/util/AbstractCollection",
            "java/util/Collection",
            "java/lang/Iterable",
            "java/util/RandomAccess",
            "java/lang/Cloneable",
            "java/io/Serializable",
        ],
        "java/util/LinkedList" | "java/util/AbstractSequentialList" => &[
            "java/util/List",
            "java/util/Deque",
            "java/util/Queue",
            "java/util/AbstractCollection",
            "java/util/Collection",
            "java/lang/Iterable",
        ],
        "java/util/ImmutableList" | "com/google/common/collect/ImmutableList" => &[
            "java/util/List",
            "java/util/Collection",
            "java/lang/Iterable",
        ],
        "java/util/List" | "java/util/Set" | "java/util/Queue" | "java/util/Deque"
        | "java/util/Collection" => &["java/lang/Iterable"],
        "java/util/HashSet"
        | "java/util/LinkedHashSet"
        | "java/util/TreeSet"
        | "java/util/EnumSet"
        | "java/util/AbstractSet" => &[
            "java/util/Set",
            "java/util/AbstractCollection",
            "java/util/Collection",
            "java/lang/Iterable",
            "java/lang/Cloneable",
            "java/io/Serializable",
        ],
        "java/util/ImmutableSet" | "com/google/common/collect/ImmutableSet" => &[
            "java/util/Set",
            "java/util/Collection",
            "java/lang/Iterable",
        ],
        "java/util/HashMap"
        | "java/util/LinkedHashMap"
        | "java/util/TreeMap"
        | "java/util/EnumMap"
        | "java/util/IdentityHashMap"
        | "java/util/concurrent/ConcurrentHashMap"
        | "java/util/AbstractMap" => &["java/util/Map", "java/lang/Cloneable", "java/io/Serializable"],
        "java/lang/String" => &[
            "java/lang/CharSequence",
            "java/lang/Comparable",
            "java/io/Serializable",
        ],
        "java/lang/StringBuilder" | "java/lang/StringBuffer" => &[
            "java/lang/CharSequence",
            "java/lang/Appendable",
            "java/io/Serializable",
        ],
        "java/lang/Integer"
        | "java/lang/Long"
        | "java/lang/Short"
        | "java/lang/Byte"
        | "java/lang/Float"
        | "java/lang/Double" => &[
            "java/lang/Number",
            "java/lang/Comparable",
            "java/io/Serializable",
        ],
        "java/lang/Boolean" | "java/lang/Character" => {
            &["java/lang/Comparable", "java/io/Serializable"]
        }
        "java/lang/AssertionError" => &["java/lang/Error", "java/lang/Throwable"],
        "java/lang/Error" => &["java/lang/Throwable"],
        "java/lang/StringIndexOutOfBoundsException" => &["java/lang/IndexOutOfBoundsException"],
        "java/lang/MatchException"
        | "java/lang/NegativeArraySizeException"
        | "java/lang/ArithmeticException"
        | "java/lang/IndexOutOfBoundsException"
        | "java/util/NoSuchElementException"
        | "net/minecraft/ResourceLocationException"
        | "java/lang/IllegalArgumentException"
        | "java/lang/IllegalStateException"
        | "java/lang/NullPointerException" => &[
            "java/lang/RuntimeException",
            "java/lang/Exception",
            "java/lang/Throwable",
        ],
        "java/lang/RuntimeException" => &["java/lang/Exception", "java/lang/Throwable"],
        "java/lang/Exception" => &["java/lang/Throwable"],
        "net/minecraft/world/level/Level"
        | "net/minecraft/server/level/ServerLevel"
        | "net/minecraft/client/multiplayer/ClientLevel" => &[
            "net/minecraft/world/level/LevelReader",
            "net/minecraft/world/level/LevelAccessor",
            "net/minecraft/world/level/BlockGetter",
        ],
        "net/minecraft/world/level/LevelAccessor" => &[
            "net/minecraft/world/level/LevelReader",
            "net/minecraft/world/level/BlockGetter",
        ],
        "net/minecraft/world/level/LevelReader" => &["net/minecraft/world/level/BlockGetter"],
        "net/minecraft/world/entity/item/ItemEntity" => &["net/minecraft/world/entity/Entity"],
        "net/minecraft/world/entity/player/Player"
        | "net/minecraft/server/level/ServerPlayer"
        | "net/minecraft/client/player/LocalPlayer" => &[
            "net/minecraft/world/entity/LivingEntity",
            "net/minecraft/world/entity/Entity",
        ],
        "net/minecraft/world/entity/LivingEntity" => &["net/minecraft/world/entity/Entity"],
        "net/minecraft/network/chat/MutableComponent" => &["net/minecraft/network/chat/Component"],
        _ => &[],
    }
}

pub(crate) fn class_name_is_assignable(loader: &ModClassLoader, actual: &str, target: &str) -> bool {
    if actual == target {
        return true;
    }
    if target == "java/lang/Object" {
        return true;
    }
    let mut pending = vec![actual.to_owned()];
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(name) = pending.pop() {
        if name == target {
            return true;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(class) = loader.loaded_class(&name) {
            if let Some(super_name) = &class.super_name {
                pending.push(super_name.clone());
            }
            for interface in &class.interfaces {
                pending.push(interface.clone());
            }
        }
        for super_name in builtin_supertypes(&name) {
            pending.push((*super_name).to_owned());
        }
    }
    false
}

fn resolve_object_class_name(
    loader: &ModClassLoader,
    rt: &McRuntime,
    state: &ShimState,
    handle: ObjHandle,
) -> String {
    if let Some((name, _)) = state.exceptions.get(&handle.0) {
        return name.clone();
    }
    if let Some(name) = loader.class_name_of_handle(handle, rt)
        && name != "java/lang/Object"
    {
        return name;
    }
    if state.lists.contains_key(&handle.0) {
        return "java/util/ArrayList".to_owned();
    }
    if state.sets.contains_key(&handle.0) {
        return "java/util/HashSet".to_owned();
    }
    if state.maps.contains_key(&handle.0) {
        return "java/util/HashMap".to_owned();
    }
    if state.optionals.contains_key(&handle.0) {
        return "java/util/Optional".to_owned();
    }
    if state.builders.contains_key(&handle.0) {
        return "java/lang/StringBuilder".to_owned();
    }
    if state.iterators.contains_key(&handle.0) {
        return "java/util/Iterator".to_owned();
    }
    if state.stream_codecs.contains_key(&handle.0) {
        return "net/minecraft/network/codec/StreamCodec".to_owned();
    }
    if state.locations.contains_key(&handle.0) {
        return "net/minecraft/resources/ResourceLocation".to_owned();
    }
    if state.block_positions.contains_key(&handle.0) {
        return "net/minecraft/core/BlockPos".to_owned();
    }
    if state.components.contains_key(&handle.0) {
        return "net/minecraft/network/chat/Component".to_owned();
    }
    if state.uuids.contains_key(&handle.0) {
        return "java/util/UUID".to_owned();
    }
    loader
        .class_name_of_handle(handle, rt)
        .unwrap_or_else(|| "java/lang/Object".to_owned())
}

fn exception_display(rt: &McRuntime, state: &ShimState, value: JValue) -> String {
    if let Some(handle) = value.as_ref()
        && let Some((class_name, message)) = state.exceptions.get(&handle.0)
    {
        let class_name = class_name.replace('/', ".");
        return if message.is_empty() {
            class_name
        } else {
            format!("{class_name}: {message}")
        };
    }
    stringify(rt, state, value)
}

fn array_values(rt: &McRuntime, handle: ObjHandle) -> Vec<JValue> {
    let len = array_len_of(rt, handle).unwrap_or(0);
    (0..len)
        .filter_map(|index| array_elem_of(rt, handle, index))
        .collect()
}



fn stream_write_primitive(
    buf: &mut ByteBufState,
    kind: &str,
    value: JValue,
) -> Result<(), String> {
    match kind {
        "VAR_INT" => buf.write_varint(value.as_i32().unwrap_or(0)),
        "INT" => buf
            .data
            .extend_from_slice(&value.as_i32().unwrap_or(0).to_be_bytes()),
        "VAR_LONG" => buf.write_varlong(value.as_i64().unwrap_or(0)),
        "LONG" => buf
            .data
            .extend_from_slice(&value.as_i64().unwrap_or(0).to_be_bytes()),
        "BOOL" => buf.data.push(if truthy(value) { 1 } else { 0 }),
        "BYTE" => buf.data.push(value.as_i32().unwrap_or(0) as u8),
        "SHORT" => buf
            .data
            .extend_from_slice(&(value.as_i32().unwrap_or(0) as i16).to_be_bytes()),
        "FLOAT" => {
            let f = match value {
                JValue::F64(v) => v as f32,
                JValue::I32(v) => v as f32,
                JValue::I64(v) => v as f32,
                _ => 0.0,
            };
            buf.data.extend_from_slice(&f.to_bits().to_be_bytes());
        }
        "DOUBLE" => {
            let f = match value {
                JValue::F64(v) => v,
                JValue::I32(v) => f64::from(v),
                JValue::I64(v) => v as f64,
                _ => 0.0,
            };
            buf.data.extend_from_slice(&f.to_bits().to_be_bytes());
        }
        other => return Err(format!("unsupported stream primitive kind {other}")),
    }
    Ok(())
}

fn stream_read_primitive(
    buf: &mut ByteBufState,
    kind: &str,
    rt: &mut McRuntime,
) -> Result<JValue, String> {
    Ok(match kind {
        "VAR_INT" => JValue::I32(buf.read_varint()?),
        "INT" => {
            let bytes = buf.read_exact(4)?;
            JValue::I32(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        }
        "VAR_LONG" => JValue::I64(buf.read_varlong()?),
        "LONG" => {
            let bytes = buf.read_exact(8)?;
            JValue::I64(i64::from_be_bytes(bytes.try_into().map_err(|_| "bad long".to_owned())?))
        }
        "BOOL" => JValue::I32(i32::from(buf.read_u8()? != 0)),
        "BYTE" => JValue::I32(i32::from(buf.read_u8()? as i8)),
        "SHORT" => {
            let bytes = buf.read_exact(2)?;
            JValue::I32(i32::from(i16::from_be_bytes([bytes[0], bytes[1]])))
        }
        "FLOAT" => {
            let bytes = buf.read_exact(4)?;
            let bits = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            JValue::F64(f64::from(f32::from_bits(bits)))
        }
        "DOUBLE" => {
            let bytes = buf.read_exact(8)?;
            let bits = u64::from_be_bytes(bytes.try_into().map_err(|_| "bad double".to_owned())?);
            JValue::F64(f64::from_bits(bits))
        }
        "STRING_UTF8" | "STRING" | "COMPOUND_TAG" | "NBT" => {
            let text = buf.read_utf()?;
            JValue::Ref(rt.heap.alloc_string(text))
        }
        other => return Err(format!("unsupported stream primitive kind {other}")),
    })
}

fn stream_encode(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    rt: &mut McRuntime,
    codec: JValue,
    buf_handle: ObjHandle,
    value: JValue,
) -> Result<(), ClassLoadError> {
    let handle = codec.as_ref().ok_or_else(|| "StreamCodec receiver missing".to_owned())?;
    let data = lock(state)
        .stream_codecs
        .get(&handle.0)
        .cloned()
        .ok_or_else(|| "unknown StreamCodec".to_owned())?;
    match data {
        StreamCodecData::Primitive(kind) => {
            if kind == "COMPOUND_TAG" || kind == "NBT" {
                let text = nbt_stringify(&lock(state), value);
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                buf.write_utf(&text);
                return Ok(());
            }
            if kind == "UUID" {
                let bits = value.as_ref().and_then(|h| uuid_bits(&lock(state), h));
                let (msb, lsb) = bits.ok_or_else(|| "StreamCodec UUID value not UUID".to_owned())?;
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                buf.data.extend_from_slice(&msb.to_be_bytes());
                buf.data.extend_from_slice(&lsb.to_be_bytes());
                return Ok(());
            }
            let mut st = lock(state);
            let unboxed = value
                .as_ref()
                .and_then(|h| st.boxed.get(&h.0).copied())
                .unwrap_or(value);
            let buf = st.byte_bufs.entry(buf_handle.0).or_default();
            if kind == "STRING_UTF8" || kind == "STRING" {
                let text = heap_string(rt, value).unwrap_or_default();
                buf.write_utf(&text);
                return Ok(());
            }
            stream_write_primitive(buf, &kind, unboxed)?;
            Ok(())
        }
        StreamCodecData::Of { writer, .. } => {
            invoke_object_method(loader, rt, writer, "accept", "(Ljava/lang/Object;Ljava/lang/Object;)V", &[value, JValue::Ref(buf_handle)])?;
            Ok(())
        }
        StreamCodecData::StreamOf { encoder, member, .. } => {
            let buffer = JValue::Ref(buf_handle);
            let arguments = if member { [value, buffer] } else { [buffer, value] };
            invoke_object_method(loader, rt, encoder, "encode", "(Ljava/lang/Object;Ljava/lang/Object;)V", &arguments)?;
            Ok(())
        }
        StreamCodecData::Composite { parts, .. } => {
            for (component_codec, getter) in parts {
                let component_value = invoke_function(loader, rt, getter, value)?;
                let component_codec_value = JValue::Ref(ObjHandle(component_codec));
                stream_encode(loader, state, rt, component_codec_value, buf_handle, component_value)?;
            }
            Ok(())
        }
        StreamCodecData::Map { inner, encode, .. } => {
            let mapped = invoke_function(loader, rt, encode, value)?;
            let inner_value = JValue::Ref(ObjHandle(inner));
            stream_encode(loader, state, rt, inner_value, buf_handle, mapped)
        }
        StreamCodecData::MapOf {
            key_codec,
            value_codec,
            ..
        } => {
            let entries: Vec<(JValue, JValue)> = {
                let mut st = lock(state);
                let raw = value
                    .as_ref()
                    .and_then(|handle| st.maps.get(&handle.0).cloned())
                    .unwrap_or_default();
                let mut pairs: Vec<(String, JValue)> = raw.into_iter().collect();
                pairs.sort_by(|a, b| a.0.cmp(&b.0));
                let mut out = Vec::with_capacity(pairs.len());
                for (key, entry_value) in pairs {
                    let decoded = decode_map_key(rt, &mut st, &key);
                    out.push((decoded, entry_value));
                }
                out
            };
            {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                buf.write_varint(entries.len() as i32);
            }
            for (key, entry_value) in entries {
                let key_value = JValue::Ref(ObjHandle(key_codec));
                let value_value = JValue::Ref(ObjHandle(value_codec));
                stream_encode(loader, state, rt, key_value, buf_handle, key)?;
                stream_encode(loader, state, rt, value_value, buf_handle, entry_value)?;
            }
            Ok(())
        }
        StreamCodecData::Unit(_unit) => Ok(()),
        StreamCodecData::Collection { inner, .. } => {
            let items = value.as_ref().map(|h| list_values(&lock(state), h)).unwrap_or_default();
            {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                buf.write_varint(items.len() as i32);
            }
            for item in items {
                let inner_value = JValue::Ref(ObjHandle(inner));
                stream_encode(loader, state, rt, inner_value, buf_handle, item)?;
            }
            Ok(())
        }
        StreamCodecData::Optional { inner } => {
            let present = !is_null_value(value);
            {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                buf.data.push(if present { 1 } else { 0 });
            }
            if present {
                let inner_value = JValue::Ref(ObjHandle(inner));
                stream_encode(loader, state, rt, inner_value, buf_handle, value)?;
            }
            Ok(())
        }
        StreamCodecData::FromCodec(inner) => {
            let codec_handle = JValue::Ref(ObjHandle(inner));
            let result = codec_encode_value(loader, state, rt, codec_handle, value)?;
            let encoded = result
                .as_ref()
                .and_then(|rh| lock(state).data_results.get(&rh.0).copied().flatten())
                .unwrap_or(value);
            let text = {
                let st = lock(state);
                stringify(rt, &st, encoded)
            };
            let mut st = lock(state);
            let buf = st.byte_bufs.entry(buf_handle.0).or_default();
            buf.write_utf(&text);
            Ok(())
        }
        StreamCodecData::Applied { inner, .. } => {
            let inner_value = JValue::Ref(ObjHandle(inner));
            stream_encode(loader, state, rt, inner_value, buf_handle, value)
        }
    }
}

fn stream_decode(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    rt: &mut McRuntime,
    codec: JValue,
    buf_handle: ObjHandle,
) -> Result<JValue, ClassLoadError> {
    let handle = codec.as_ref().ok_or_else(|| "StreamCodec receiver missing".to_owned())?;
    let data = lock(state)
        .stream_codecs
        .get(&handle.0)
        .cloned()
        .ok_or_else(|| "unknown StreamCodec".to_owned())?;
    match data {
        StreamCodecData::Primitive(kind) => {
            if kind == "COMPOUND_TAG" || kind == "NBT" {
                let text = {
                    let mut st = lock(state);
                    let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                    buf.read_utf()?
                };
                let mut parser = SnbtParser { bytes: text.as_bytes(), pos: 0 };
                let parsed = parser.parse_value().map_err(|err| format!("readNbt: {err}"))?;
                let mut st = lock(state);
                let value = parsed_to_nbt(rt, &mut st, &parsed);
                if value.as_ref().is_some_and(|h| matches!(st.nbt_tags.get(&h.0), Some(NbtTag::Compound(_)))) {
                    return Ok(value);
                }
                return Ok(alloc_nbt_compound(rt, &mut st));
            }
            if kind == "UUID" {
                let (msb, lsb) = {
                    let mut st = lock(state);
                    let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                    let bytes = buf.read_exact(16)?;
                    let msb = i64::from_be_bytes(bytes[0..8].try_into().map_err(|_| "bad uuid".to_owned())?);
                    let lsb = i64::from_be_bytes(bytes[8..16].try_into().map_err(|_| "bad uuid".to_owned())?);
                    (msb, lsb)
                };
                let mut st = lock(state);
                return Ok(alloc_uuid(rt, &mut st, msb, lsb));
            }
            if kind == "STRING_UTF8" || kind == "STRING" {
                let text = {
                    let mut st = lock(state);
                    let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                    buf.read_utf()?
                };
                return Ok(JValue::Ref(rt.heap.alloc_string(text)));
            }
            let mut st = lock(state);
            let buf = st.byte_bufs.entry(buf_handle.0).or_default();
            Ok(stream_read_primitive(buf, &kind, rt)?)
        }
        StreamCodecData::Of { reader, .. } => {
            let value = invoke_function(loader, rt, reader, JValue::Ref(buf_handle))?;
            Ok(value)
        }
        StreamCodecData::StreamOf { decoder, .. } => {
            let value = invoke_object_method(loader, rt, decoder, "decode", "(Ljava/lang/Object;)Ljava/lang/Object;", &[JValue::Ref(buf_handle)])?;
            Ok(value.unwrap_or(JValue::Null))
        }
        StreamCodecData::Composite { parts, ctor } => {
            let mut values = Vec::with_capacity(parts.len());
            for (component_codec, _) in &parts {
                let component_codec_value = JValue::Ref(ObjHandle(*component_codec));
                values.push(stream_decode(loader, state, rt, component_codec_value, buf_handle)?);
            }
            invoke_object_method(
                loader,
                rt,
                ctor,
                "apply",
                match values.len() {
                    1 => "(Ljava/lang/Object;)Ljava/lang/Object;",
                    2 => "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    3 => "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    4 => "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    5 => "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    _ => "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                },
                &values,
            )?
            .ok_or_else(|| "StreamCodec.composite constructor returned nothing".to_owned().into())
        }
        StreamCodecData::Map { inner, decode, .. } => {
            let inner_value = JValue::Ref(ObjHandle(inner));
            let raw = stream_decode(loader, state, rt, inner_value, buf_handle)?;
            invoke_function(loader, rt, decode, raw)
        }
        StreamCodecData::MapOf {
            key_codec,
            value_codec,
            ..
        } => {
            let count = {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                buf.read_varint()?
            };
            let mut map = HashMap::new();
            for _ in 0..count.max(0) {
                let key_value = JValue::Ref(ObjHandle(key_codec));
                let value_value = JValue::Ref(ObjHandle(value_codec));
                let key = stream_decode(loader, state, rt, key_value, buf_handle)?;
                let entry_value = stream_decode(loader, state, rt, value_value, buf_handle)?;
                let key_text = {
                    let st = lock(state);
                    key_of(rt, &st, key)
                };
                map.insert(key_text, entry_value);
            }
            let map_handle = rt.heap.alloc_instance(crate::heap::CLASS_HASH_MAP, 0);
            let mut st = lock(state);
            st.maps.insert(map_handle.0, map);
            Ok(JValue::Ref(map_handle))
        }
        StreamCodecData::Unit(unit) => Ok(unit),
        StreamCodecData::Collection { inner, factory } => {
            let count = {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                buf.read_varint()?
            };
            let mut items = Vec::new();
            for _ in 0..count.max(0) {
                let inner_value = JValue::Ref(ObjHandle(inner));
                items.push(stream_decode(loader, state, rt, inner_value, buf_handle)?);
            }
            if let Some(factory) = factory
                && let Ok(array) = invoke_int_function(loader, rt, factory, items.len() as i32)
                    && let Some(array_handle) = array.as_ref()
                {
                    for (index, value) in items.iter().enumerate() {
                        set_array_elem(rt, array_handle, index, *value);
                    }
                    return Ok(array);
                }
            let mut st = lock(state);
            let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
            st.lists.insert(list_handle.0, items);
            Ok(JValue::Ref(list_handle))
        }
        StreamCodecData::Optional { inner } => {
            let present = {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                buf.read_u8()? != 0
            };
            if present {
                let inner_value = JValue::Ref(ObjHandle(inner));
                stream_decode(loader, state, rt, inner_value, buf_handle)
            } else {
                Ok(JValue::Null)
            }
        }
        StreamCodecData::FromCodec(inner) => {
            let text = {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(buf_handle.0).or_default();
                buf.read_utf()?
            };
            let input = JValue::Ref(rt.heap.alloc_string(text));
            let codec_handle = JValue::Ref(ObjHandle(inner));
            let result = codec_decode_value(loader, state, rt, codec_handle, input)?;
            let decoded = result
                .as_ref()
                .and_then(|rh| lock(state).data_results.get(&rh.0).copied().flatten());
            Ok(decoded.unwrap_or(input))
        }
        StreamCodecData::Applied { inner, .. } => {
            let inner_value = JValue::Ref(ObjHandle(inner));
            stream_decode(loader, state, rt, inner_value, buf_handle)
        }
    }
}

fn codec_encode_value(
    _loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    rt: &mut McRuntime,
    codec: JValue,
    value: JValue,
) -> Result<JValue, String> {
    let handle = codec.as_ref().ok_or_else(|| "Codec receiver missing".to_owned())?;
    let data = lock(state)
        .codecs
        .get(&handle.0)
        .cloned()
        .ok_or_else(|| "unknown Codec".to_owned())?;
    match data {
        CodecData::Primitive(kind) => {
            let converted = match kind.as_str() {
                "INT" => JValue::I32(value.as_i32().or_else(|| value.as_f64().map(|v| v as i32)).unwrap_or(0)),
                "LONG" => JValue::I64(value.as_i64().or_else(|| value.as_i32().map(i64::from)).unwrap_or(0)),
                "DOUBLE" | "FLOAT" => JValue::F64(value.as_f64().or_else(|| value.as_i32().map(f64::from)).unwrap_or(0.0)),
                "BOOL" => JValue::I32(i32::from(truthy(value))),
                _ => value,
            };
            let mut st = lock(state);
            Ok(alloc_data_result_ok(rt, &mut st, converted))
        }
    }
}

fn codec_decode_value(
    _loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    rt: &mut McRuntime,
    codec: JValue,
    input: JValue,
) -> Result<JValue, String> {
    let handle = codec.as_ref().ok_or_else(|| "Codec receiver missing".to_owned())?;
    let data = lock(state)
        .codecs
        .get(&handle.0)
        .cloned()
        .ok_or_else(|| "unknown Codec".to_owned())?;
    match data {
        CodecData::Primitive(kind) => {
            let converted = match kind.as_str() {
                "INT" => JValue::I32(input.as_i32().or_else(|| input.as_f64().map(|v| v as i32)).unwrap_or(0)),
                "LONG" => JValue::I64(input.as_i64().or_else(|| input.as_i32().map(i64::from)).unwrap_or(0)),
                "DOUBLE" | "FLOAT" => JValue::F64(input.as_f64().or_else(|| input.as_i32().map(f64::from)).unwrap_or(0.0)),
                "BOOL" => JValue::I32(i32::from(truthy(input))),
                _ => input,
            };
            let mut st = lock(state);
            Ok(alloc_data_result_ok(rt, &mut st, converted))
        }
    }
}

fn list_values(state: &ShimState, handle: ObjHandle) -> Vec<JValue> {
    state
        .lists
        .get(&handle.0)
        .cloned()
        .or_else(|| state.containers.get(&handle.0).cloned())
        .unwrap_or_default()
}

fn set_values(state: &ShimState, handle: ObjHandle) -> Vec<JValue> {
    state.sets.get(&handle.0).cloned().unwrap_or_default()
}

fn map_string_values(state: &ShimState, handle: ObjHandle) -> HashMap<String, JValue> {
    state.maps.get(&handle.0).cloned().unwrap_or_default()
}

// Sources initialized by library bytecode do not have a shim backing store.
// Visit the JDK 21 MapN table in MapNIterator order. The seed and direction
// belong to this loader. A missing table must not silently become an empty map.
fn immutable_map_entries(
    loader: &ModClassLoader,
    rt: &McRuntime,
    source: ObjHandle,
) -> Result<Vec<(JValue, JValue)>, String> {
    let class = loader.class_name_of_handle(source, rt);
    let field = |handle, name| loader.get_instance_field_by_name(handle, name, rt)
        .ok_or_else(|| format!("missing immutable map field {name}"));
    match class.as_deref() {
        Some("java/util/ImmutableCollections$MapN") => {
            let size = field(source, "size")?.as_i32().ok_or("invalid MapN size")?;
            let table = field(source, "table")?.as_ref().ok_or("missing MapN table")?;
            let len = array_len_of(rt, table).ok_or("invalid MapN table")?;
            if size < 0 || len % 2 != 0 || size as usize > len / 2 {
                return Err("invalid MapN layout".into());
            }
            let mut pairs = Vec::new();
            if len != 0 {
                let owner = "java/util/ImmutableCollections";
                let Some(JValue::I64(salt)) = loader.get_static(owner, "SALT32L") else {
                    return Err("missing immutable map iteration salt".into());
                };
                let Some(JValue::I32(reverse)) = loader.get_static(owner, "REVERSE") else {
                    return Err("missing immutable map iteration direction".into());
                };
                let buckets = len / 2;
                let mut index = ((salt as u32 as u64 * buckets as u64) >> 32) as usize;
                for _ in 0..buckets {
                    index = (index + if reverse != 0 { 1 } else { buckets - 1 }) % buckets;
                    let key = array_elem_of(rt, table, index * 2).ok_or("missing MapN key")?;
                    let value = array_elem_of(rt, table, index * 2 + 1).ok_or("missing MapN value")?;
                    if is_null_value(key) != is_null_value(value) {
                        return Err("incomplete MapN entry".into());
                    }
                    if !is_null_value(key) { pairs.push((key, value)); }
                }
            }
            if pairs.len() != size as usize { return Err("incorrect MapN size".into()); }
            Ok(pairs)
        }
        Some("com/google/common/collect/RegularImmutableMap") => {
            let entries = field(source, "entries")?.as_ref().ok_or("missing immutable map entries")?;
            let len = array_len_of(rt, entries).ok_or("invalid immutable map entries")?;
            (0..len).map(|i| {
                let entry = array_elem_of(rt, entries, i).and_then(|e| e.as_ref())
                    .ok_or("missing immutable map entry")?;
                Ok((field(entry, "key")?, field(entry, "value")?))
            }).collect()
        }
        _ => Err(format!("unsupported map copy source {class:?}")),
    }
}

/// Converts a `key_of` map key back into a runtime value on a best-effort
/// basis. String/number keys decode to fresh string/boxed values; opaque
/// reference keys stay null.
fn decode_map_key(rt: &mut McRuntime, state: &mut ShimState, key: &str) -> JValue {
    if let Some(text) = key.strip_prefix("s:") {
        JValue::Ref(rt.heap.alloc_string(text.to_owned()))
    } else if let Some(value) = key.strip_prefix("i:").and_then(|v| v.parse::<i32>().ok()) {
        alloc_boxed(rt, state, SHIM_CLASS_INTEGER, JValue::I32(value))
    } else if let Some(value) = key.strip_prefix("l:").and_then(|v| v.parse::<i64>().ok()) {
        alloc_boxed(rt, state, SHIM_CLASS_LONG, JValue::I64(value))
    } else if let Some(value) = key.strip_prefix("f:")
        && let Ok(bits) = value.parse::<u64>()
    {
        JValue::F64(f64::from_bits(bits))
    } else if let Some(value) = key.strip_prefix("en:") {
        let (name, ordinal) = value.split_once(':').unwrap_or((value, "0"));
        let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        state
            .enums
            .insert(handle.0, (name.to_owned(), ordinal.parse().unwrap_or(0)));
        JValue::Ref(handle)
    } else if let Some(value) = key.strip_prefix("dir:") {
        alloc_direction(rt, state, value)
    } else if let Some(value) = key.strip_prefix("rl:")
        && let Some((namespace, path)) = value.split_once(':')
    {
        alloc_location(rt, state, namespace.to_owned(), path.to_owned())
    } else if let Some(value) = key.strip_prefix("bp:") {
        let mut parts = value.split(',');
        let x = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let y = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let z = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        JValue::Ref(alloc_block_pos(rt, state, (x, y, z)))
    } else if let Some(value) = key.strip_prefix("comp:") {
        alloc_component(rt, value.to_owned(), state)
    } else if let Some(value) = key.strip_prefix("n:") {
        let _ = value;
        JValue::Null
    } else {
        JValue::Null
    }
}

/// JDK HashMap visits buckets in index order, retaining insertion order
/// within ordinary chains. LinkedHashMap instead traverses its linked list.
/// Track default constructed maps separately from other Map implementations.
struct MapOrder {
    linked: bool,
    capacity: usize,
    entries: Vec<String>,
}

fn note_key(st: &mut ShimState, handle: ObjHandle, key: &str) {
    if st.maps.get(&handle.0).is_some_and(|m| m.contains_key(key)) { return; }
    if let Some(order) = st.map_order.get_mut(&handle.0) {
        order.entries.push(key.to_owned());
        if order.entries.len() > order.capacity * 3 / 4 {
            order.capacity *= 2;
        }
    }
}

fn ordered_keys(st: &ShimState, handle: ObjHandle, map: &HashMap<String, JValue>) -> Vec<String> {
    if let Some(order) = st.map_order.get(&handle.0)
        && order.entries.len() == map.len()
        && order.entries.iter().all(|k| map.contains_key(k))
    {
        if order.linked {
            return order.entries.clone();
        }
        if order.entries.iter().all(|key| key.starts_with("s:")) {
            let mut keys = order.entries.clone();
            keys.sort_by_key(|key| {
                let h = java_hash(&key[2..]) as u32;
                (h ^ (h >> 16)) as usize & (order.capacity - 1)
            });
            return keys;
        }
    }
    let mut keys: Vec<_> = map.keys().cloned().collect();
    keys.sort();
    keys
}

fn map_key_values_for(
    rt: &mut McRuntime,
    state: &mut ShimState,
    handle: ObjHandle,
    map: &HashMap<String, JValue>,
) -> Vec<JValue> {
    let keys = ordered_keys(state, handle, map);
    let preserved = state.map_keys.get(&handle.0).cloned();
    keys.iter()
        .map(|key| {
            preserved
                .as_ref()
                .and_then(|kmap| kmap.get(key).copied())
                .unwrap_or_else(|| decode_map_key(rt, state, key))
        })
        .collect()
}

fn map_entry_values_for(
    rt: &mut McRuntime,
    state: &mut ShimState,
    handle: ObjHandle,
    map: &HashMap<String, JValue>,
) -> Vec<JValue> {
    let pairs = ordered_keys(state, handle, map).into_iter().map(|k| (k.clone(), map[&k]));
    let preserved = state.map_keys.get(&handle.0).cloned();
    let mut out = Vec::with_capacity(map.len());
    for (key, value) in pairs {
        let decoded = preserved
            .as_ref()
            .and_then(|kmap| kmap.get(&key).copied())
            .unwrap_or_else(|| decode_map_key(rt, state, &key));
        out.push(alloc_map_entry(rt, state, decoded, value));
    }
    out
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
    F: Fn(&mut ModClassLoader, &Arc<Mutex<ShimState>>, &mut McRuntime, &[JValue]) -> Result<Option<JValue>, ClassLoadError>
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
) -> Result<Option<JValue>, ClassLoadError> {
    let handle = target
        .as_ref()
        .filter(|handle| !handle.is_null())
        .ok_or_else(|| format!("{method} target is not an object: {target:?}"))?;
    if loader.lambda_of(handle).is_some() {
        return loader
            .invoke_virtual(handle, method, descriptor, args, rt);
    }
    match loader.invoke_virtual(handle, method, descriptor, args, rt) {
        Ok(value) => Ok(value),
        Err(err) => {
            if matches!(err, ClassLoadError::MethodNotFound(_))
                && method == "get"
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
            Err(err)
        }
    }
}

fn invoke_function(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    function: JValue,
    value: JValue,
) -> Result<JValue, ClassLoadError> {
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
) -> Result<JValue, ClassLoadError> {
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
) -> Result<bool, ClassLoadError> {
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
) -> Result<(), ClassLoadError> {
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
) -> Result<JValue, ClassLoadError> {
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
) -> Result<i32, ClassLoadError> {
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
        other => Err(format!("ToIntFunction returned {other:?}").into()),
    }
}

fn invoke_supplier(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    supplier: JValue,
) -> Result<JValue, ClassLoadError> {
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
    let key = ResourceKeyData { registry, namespace, path };
    if let Some(&handle) = state.interned_keys.get(&key) {
        return JValue::Ref(handle);
    }
    let handle = rt.heap.alloc_instance(SHIM_CLASS_RESOURCE_KEY, 0);
    state.interned_keys.insert(key.clone(), handle);
    state.resource_keys.insert(handle.0, key);
    JValue::Ref(handle)
}

fn tag_key(
    rt: &mut McRuntime,
    state: &mut ShimState,
    registry: ObjHandle,
    location: ObjHandle,
) -> Result<JValue, String> {
    if !state.resource_keys.contains_key(&registry.0) {
        return Err("TagKey.create expected ResourceKey".to_owned());
    }
    let (namespace, path) = state.locations.get(&location.0).cloned()
        .ok_or_else(|| "TagKey.create expected ResourceLocation".to_owned())?;
    let key = (registry, namespace, path);
    let handle = *state.interned_tags.entry(key).or_insert_with(|| {
        let handle = rt.heap.alloc_instance(SHIM_CLASS_TAG_KEY, 0);
        state.tag_keys.insert(handle.0, (registry, location));
        handle
    });
    Ok(JValue::Ref(handle))
}

fn tag_registry(rt: &mut McRuntime, state: &mut ShimState, id: &str) -> ObjHandle {
    let (ns, path) = parse_location(id);
    alloc_resource_key(rt, state, "minecraft:root".to_owned(), ns, path).as_ref().unwrap()
}

fn builtin_id(id: &str) -> Option<&'static str> {
    include_str!("builtin_registries_1_21_1.tsv").lines()
        .filter_map(|row| row.rsplit_once('\t').map(|(_, name)| name))
        .find(|name| *name == id)
}

// Generated in registry order by MMT StockRegistries after stock bootstrap.
fn stock_blocks() -> impl Iterator<Item = (&'static str, &'static str, &'static str, bool)> {
    include_str!("block_fields_1_21_1.tsv").lines().map(|row| {
        let (field, rest) = row.split_once('\t').expect("block field");
        let (descriptor, rest) = rest.split_once('\t').expect("block type");
        let (id, air) = rest.split_once('\t').expect("block id");
        (field, descriptor, id, air.parse().expect("block air flag"))
    })
}

fn builtin_registry(rt: &mut McRuntime, st: &mut ShimState, id: &'static str) -> JValue {
    if let Some(value) = st.builtins.get(id) {
        return *value;
    }
    let value = alloc_registry(rt, st, id.to_owned());
    st.builtins.insert(id, value);
    if id != "minecraft:root" {
        let data = st.registries.get_mut(&value.as_ref().unwrap().0).unwrap();
        // The stock BlockEntityType constructor runs as Java bytecode and
        // creates its reference before Registry.register binds it.
        data.holders = registry_holders::Holders::builtin(id, id == "minecraft:block_entity_type");
    }
    if id == sound_events::REGISTRY {
        sound_events::install(rt, st, value.as_ref().unwrap());
    }
    if id == "minecraft:block" {
        let data = st.registries.get_mut(&value.as_ref().unwrap().0).unwrap();
        for (_, _, key, air) in stock_blocks() {
            let handle = rt.heap.alloc_instance(SHIM_CLASS_BLOCK, 0);
            st.blocks_air.insert(handle.0, air);
            data.order.push(key.to_owned());
            data.entries.insert(key.to_owned(), JValue::Ref(handle));
            data.by_value.insert(handle.0, key.to_owned());
        }
    }
    if id == "minecraft:root" {
        // The two root fields alias one registry. Its entries are the very
        // same objects exposed by the remaining static fields.
        for row in include_str!("builtin_registries_1_21_1.tsv").lines() {
            let (_, child) = row.rsplit_once('\t').expect("builtin id");
            if child == id {
                continue;
            }
            let entry = builtin_registry(rt, st, child);
            let root = st.registries.get_mut(&value.as_ref().unwrap().0).unwrap();
            root.order.push(child.to_owned());
            root.entries.insert(child.to_owned(), entry);
            root.by_value.insert(entry.as_ref().unwrap().0, child.to_owned());
        }
    }
    value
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
            ..RegistryData::default()
        },
    );
    JValue::Ref(handle)
}

fn alloc_deferred_register_handle(
    rt: &mut McRuntime,
    state: &mut ShimState,
    namespace: String,
    registry_id: String,
) -> JValue {
    let handle = rt.heap.alloc_instance(SHIM_CLASS_DEFERRED_REGISTER, 0);
    let namespace_value = JValue::Ref(rt.heap.alloc_string(namespace.clone()));
    let registry_value = JValue::Ref(rt.heap.alloc_string(registry_id.clone()));
    state.deferred_registers.insert(
        handle.0,
        DeferredRegisterData {
            namespace,
            registry: registry_id,
            entries: Vec::new(),
        },
    );
    let props = state.object_props.entry(handle.0).or_default();
    props.insert("namespace".to_owned(), namespace_value);
    props.insert("registry".to_owned(), registry_value);
    JValue::Ref(handle)
}

fn register_deferred_holder(
    rt: &mut McRuntime,
    state: &mut ShimState,
    register: ObjHandle,
    path: String,
    supplier: Option<JValue>,
    value: Option<JValue>,
) -> Result<JValue, String> {
    let (namespace, registry_id) = state
        .deferred_registers
        .get(&register.0)
        .map(|data| (data.namespace.clone(), data.registry.clone()))
        .ok_or_else(|| "DeferredRegister.register on non-register".to_owned())?;
    rt.record_mod_entry(registry_id.clone(), namespace.clone(), path.clone());
    let holder = rt.heap.alloc_instance(SHIM_CLASS_DEFERRED_HOLDER, 0);
    if matches!(registry_id.as_str(), "block" | "blocks" | "minecraft:block")
        && let Some(sup) = supplier
        && !is_null_value(sup)
    {
        rt.registered_block_suppliers
            .push((format!("{namespace}:{path}"), sup));
    }
    state.deferred_holders.insert(
        holder.0,
        DeferredHolderData {
            namespace: namespace.clone(),
            path: path.clone(),
            registry: registry_id.clone(),
            supplier,
            value,
            bound: true,
        },
    );
    if let Some(data) = state.deferred_registers.get_mut(&register.0) {
        data.entries.push(holder);
    }
    // DeferredRegister owns pending suppliers. They are observable via
    // getEntries, but do not become registry values before registration.
    Ok(JValue::Ref(holder))
}

fn alloc_literal_builder(
    rt: &mut McRuntime,
    state: &mut ShimState,
    literal: JValue,
) -> JValue {
    let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
    let children = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
    state.lists.insert(children.0, Vec::new());
    let props = state.object_props.entry(handle.0).or_default();
    props.insert("literal".to_owned(), literal);
    props.insert("children".to_owned(), JValue::Ref(children));
    JValue::Ref(handle)
}

fn entity_level_value(
    rt: &mut McRuntime,
    state: &mut ShimState,
    handle: ObjHandle,
) -> JValue {
    let existing = object_prop_get(state, handle, "level");
    if !is_null_value(existing) {
        return existing;
    }
    let level = rt.heap.alloc_instance(crate::heap::CLASS_LEVEL, 0);
    let value = JValue::Ref(level);
    set_object_prop(state, handle, "level", value);
    state.levels.entry(level.0).or_default();
    value
}

fn entity_coord(state: &ShimState, handle: ObjHandle, axis: &str) -> f64 {
    let Some(props) = state.object_props.get(&handle.0) else {
        return 0.0;
    };
    let getter = match axis {
        "x" => "getX",
        "y" => "getY",
        _ => "getZ",
    };
    for key in [axis, getter] {
        if let Some(value) = props.get(key) {
            if let Some(coord) = value.as_f64() {
                return coord;
            }
            if let Some(coord) = value.as_i32() {
                return f64::from(coord);
            }
        }
    }
    0.0
}

fn entity_id_value(state: &mut ShimState, handle: ObjHandle) -> i32 {
    if let Some(id) = state
        .object_props
        .get(&handle.0)
        .and_then(|props| props.get("id"))
        .and_then(|value| value.as_i32())
    {
        return id;
    }
    state.entity_id_counter = state.entity_id_counter.wrapping_add(1).max(1);
    let id = state.entity_id_counter;
    set_object_prop(state, handle, "id", JValue::I32(id));
    id
}

fn interaction_hand_key(state: &ShimState, hand: JValue) -> String {
    hand.as_ref()
        .and_then(|handle| state.enums.get(&handle.0))
        .map(|entry| entry.0.clone())
        .unwrap_or_else(|| "MAIN_HAND".to_owned())
}

fn entity_hand_stack(
    rt: &mut McRuntime,
    state: &mut ShimState,
    handle: ObjHandle,
    hand_key: &str,
) -> JValue {
    let stored = object_prop_get(state, handle, &format!("hand:{hand_key}"));
    if !is_null_value(stored) {
        stored
    } else {
        empty_item_stack(rt, state)
    }
}

fn alloc_argument_builder(
    rt: &mut McRuntime,
    state: &mut ShimState,
    name: JValue,
    argument_type: JValue,
) -> JValue {
    let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
    let children = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
    state.lists.insert(children.0, Vec::new());
    let props = state.object_props.entry(handle.0).or_default();
    props.insert("literal".to_owned(), name);
    props.insert("name".to_owned(), name);
    props.insert("argument_type".to_owned(), argument_type);
    props.insert("children".to_owned(), JValue::Ref(children));
    JValue::Ref(handle)
}

fn level_random_value(
    rt: &mut McRuntime,
    state: &mut ShimState,
    handle: ObjHandle,
) -> JValue {
    let existing = object_prop_get(state, handle, "random");
    if !is_null_value(existing) {
        return existing;
    }
    let random = rt.heap.alloc_instance(SHIM_CLASS_RANDOM_SOURCE, 0);
    let seed = 0x9E37_79B9_7F4A_7C15_u64
        ^ (handle.0 as u32 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    state.random_seed.insert(random.0, seed);
    let value = JValue::Ref(random);
    set_object_prop(state, handle, "random", value);
    set_object_prop(state, random, "level", JValue::Ref(handle));
    value
}

fn level_chunk_source_value(
    rt: &mut McRuntime,
    state: &mut ShimState,
    handle: ObjHandle,
) -> JValue {
    let existing = object_prop_get(state, handle, "chunk_source");
    if !is_null_value(existing) {
        return existing;
    }
    let source = rt.heap.alloc_instance(ClassId::OBJECT, 0);
    let value = JValue::Ref(source);
    set_object_prop(state, source, "level", JValue::Ref(handle));
    set_object_prop(state, handle, "chunk_source", value);
    value
}

fn alloc_codec_operation(
    rt: &mut McRuntime,
    state: &mut ShimState,
    kind: &str,
    factory: JValue,
    max: i32,
) -> JValue {
    let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
    let props = state.object_props.entry(handle.0).or_default();
    props.insert(
        "codec_operation".to_owned(),
        JValue::Ref(rt.heap.alloc_string(kind.to_owned())),
    );
    props.insert("factory".to_owned(), factory);
    props.insert("max".to_owned(), JValue::I32(max));
    JValue::Ref(handle)
}

fn player_flag(state: &ShimState, handle: ObjHandle, key: &str) -> bool {
    let Some(props) = state.object_props.get(&handle.0) else {
        return false;
    };
    if let Some(value) = props.get(key) {
        return truthy(*value);
    }
    if let Some(abilities) = props.get("abilities").and_then(|value| value.as_ref())
        && let Some(ability_props) = state.object_props.get(&abilities.0)
    {
        let ability_key = if key == "creative" {
            "instabuild"
        } else {
            "spectator"
        };
        if let Some(value) = ability_props.get(ability_key) {
            return truthy(*value);
        }
        if let Some(value) = ability_props.get(key) {
            return truthy(*value);
        }
    }
    false
}

fn alloc_completed_future(
    rt: &mut McRuntime,
    state: &mut ShimState,
    result: JValue,
) -> JValue {
    let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
    let props = state.object_props.entry(handle.0).or_default();
    props.insert("completed".to_owned(), JValue::I32(1));
    props.insert("result".to_owned(), result);
    JValue::Ref(handle)
}

fn alloc_property_with_values(
    class_id: ClassId,
    rt: &mut McRuntime,
    state: &mut ShimState,
    name: String,
    values: Vec<String>,
) -> JValue {
    let handle = rt.heap.alloc_instance(class_id, 0);
    state.properties.insert(handle.0, name.clone());
    rt.property_possible_values.insert(handle.0, (name, values));
    JValue::Ref(handle)
}

fn property_value_name(rt: &McRuntime, state: &ShimState, val: JValue) -> String {
    match val {
        JValue::I32(n) => n.to_string(),
        JValue::I64(n) => n.to_string(),
        JValue::F64(f) => f.to_string(),
        JValue::Null => "null".to_owned(),
        JValue::Ref(handle) => {
            if let Some(text) = heap_string(rt, JValue::Ref(handle)) {
                return text;
            }
            if let Some((dir_name, _, _, _, _)) = direction_of(state, handle) {
                return dir_name.to_ascii_lowercase();
            }
            if let Some(inner) = state.boxed.get(&handle.0).copied() {
                if rt.heap.class_id_of(handle) == Some(SHIM_CLASS_BOOLEAN) {
                    return if matches!(inner, JValue::I32(n) if n != 0) {
                        "true".to_owned()
                    } else {
                        "false".to_owned()
                    };
                }
                return property_value_name(rt, state, inner);
            }
            if let Ok(name_val) = rt.heap.get_field(handle, 0)
                && let Some(enum_name) = heap_string(rt, name_val)
            {
                return enum_name.to_ascii_lowercase();
            }
            format!("ref_{}", handle.0)
        }
    }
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
    let count = item_count(rt, state, source);
    if count == 0 {
        return empty_item_stack(rt, state);
    }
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
    set_item_count(rt, state, handle, count);
    state.item_ids.insert(handle.0, item);
    state.item_components.insert(handle.0, HashMap::new());
    mirror_field(rt, handle, 0, item);
    JValue::Ref(handle)
}

fn empty_item_stack(rt: &mut McRuntime, state: &mut ShimState) -> JValue {
    if let Some(handle) = state.empty_stack {
        return JValue::Ref(handle);
    }
    let empty = alloc_item_stack_with(rt, state, JValue::Null, 0);
    state.empty_stack = empty.as_ref();
    empty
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
            return string_key(&text);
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
    register_default_mod_shims_with_state(loader).0
}

/// Opaque handle to the mutable host-boundary shim state backing a
/// loader. Used by the stateful host-boundary proof tests to inject
/// inputs (such as creative mode flags) and inspect recorded host
/// events that have no public Minecraft getter.
#[doc(hidden)]
#[derive(Clone)]
pub struct HostBoundaryProbe {
    state: Arc<Mutex<ShimState>>,
}

impl HostBoundaryProbe {
    /// Install Java's process output streams once for this loader and heap.
    pub fn bind_standard_streams(
        &self,
        loader: &mut ModClassLoader,
        rt: &mut McRuntime,
    ) -> Result<(), ClassLoadError> {
        system_streams::install(loader, rt)
    }

    /// Bind the installed Fabric Loader before mod entrypoints run. Knot's
    /// constructor installs the launcher, and the loader builds both Paths.
    pub fn bind_fabric_profile(
        &self,
        loader: &mut ModClassLoader,
        rt: &mut McRuntime,
        game_dir: &std::path::Path,
        side: crate::platform_loader::FabricSide,
    ) -> Result<(), ClassLoadError> {
        const FABRIC: &str = "net/fabricmc/loader/api/FabricLoader";
        const LAUNCHER: &str = "net/fabricmc/loader/impl/launch/FabricLauncherBase";
        const KNOT: &str = "net/fabricmc/loader/impl/launch/knot/Knot";
        const ENV: &str = "Lnet/fabricmc/api/EnvType;";
        const GET_LAUNCHER: &str = "()Lnet/fabricmc/loader/impl/launch/FabricLauncher;";
        if !loader.ensure_class_loaded("net/fabricmc/loader/impl/FabricLoaderImpl") {
            return Ok(());
        }
        self.bind_standard_streams(loader, rt)?;
        self.mount_game_directory(loader, game_dir)?;
        let env_field = match side {
            crate::platform_loader::FabricSide::Client => "CLIENT",
            crate::platform_loader::FabricSide::Server => "SERVER",
        };
        let env = loader.read_platform_static("net/fabricmc/api/EnvType", env_field, ENV, rt)?;
        if is_null_value(env) {
            return Err(format!("Fabric environment {env_field} did not initialize").into());
        }
        let launcher = loader.invoke_static(LAUNCHER, "getLauncher", GET_LAUNCHER, &[], rt)?;
        if let Some(existing) = launcher.and_then(JValue::as_ref).filter(|h| !h.is_null()) {
            let actual = loader.invoke_virtual(
                existing, "getEnvironmentType", "()Lnet/fabricmc/api/EnvType;", &[], rt,
            )?;
            if actual != Some(env) {
                return Err(format!("Fabric launcher is already bound to a different environment than {env_field}").into());
            }
        } else {
            let knot = loader.new_instance(KNOT, rt)?;
            loader.invoke_constructor(knot, KNOT, "(Lnet/fabricmc/api/EnvType;)V", &[env], rt)?;
        }
        let root = loader.isolated_root.as_deref().and_then(std::path::Path::to_str).map(str::to_owned)
            .ok_or_else(|| "non-Unicode Fabric game directory".to_owned())?;
        let instance = loader
            .invoke_static(FABRIC, "getInstance", "()Lnet/fabricmc/loader/api/FabricLoader;", &[], rt)?
            .and_then(JValue::as_ref)
            .filter(|instance| !instance.is_null())
            .ok_or_else(|| "Fabric Loader has no installed instance".to_owned())?;
        let path = path_operations::alloc_path(&mut lock(&self.state), rt, root);
        loader.invoke_virtual(instance, "setGameDir", "(Ljava/nio/file/Path;)V", &[path], rt)?;
        Ok(())
    }

    /// Unfiltered insertions for checking addFreshEntity independently of
    /// the game provider's spatial and type query.
    pub fn inserted_entities(&self, level: ObjHandle) -> Vec<JValue> {
        lock(&self.state).levels.get(&level.0)
            .map(|data| data.entities.clone()).unwrap_or_default()
    }

    /// Reads a stored host-object property.
    pub fn object_prop(&self, handle: ObjHandle, key: &str) -> JValue {
        object_prop_get(&lock(&self.state), handle, key)
    }

    /// Sets a stored host-object property for proof input injection.
    pub fn set_object_prop(&self, handle: ObjHandle, key: &str, value: JValue) {
        set_object_prop(&mut lock(&self.state), handle, key, value);
    }

    /// Sets the client-side flag of a host Level for proof input injection.
    pub fn set_level_client_side(&self, handle: ObjHandle, client_side: bool) {
        lock(&self.state).levels.entry(handle.0).or_default().client_side = client_side;
    }

    /// Sets the game time of a host Level for proof input injection.
    pub fn set_level_game_time(&self, handle: ObjHandle, game_time: i64) {
        lock(&self.state).levels.entry(handle.0).or_default().game_time = game_time;
    }
}

/// Registers the default mod shims and returns the bridge count plus
/// an opaque [`HostBoundaryProbe`] over the same state.
#[doc(hidden)]
pub fn register_default_mod_shims_with_probe(
    loader: &mut ModClassLoader,
) -> (usize, HostBoundaryProbe) {
    let (count, state) = register_default_mod_shims_with_state(loader);
    (count, HostBoundaryProbe { state })
}

