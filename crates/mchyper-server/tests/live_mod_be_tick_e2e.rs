//! End-to-end proof for the live loaded-mod block-entity ticker:
//!
//! 1. A real deflated/stored `.jar` carries hand-assembled `.class`
//!    bytecode whose `tick()` increments a real block-entity heap field
//!    and grows a real `ItemStack` through the `McRuntime` item shim.
//! 2. [`ModBeTicker`] discovers the tick target structurally, allocates
//!    a live heap instance, and ticks it against a real `McRuntime`.
//! 3. A second class calls an unshimmed external method
//!    (`com/unknown/Ghost.tick()V`); the tick fails closed for that
//!    target while the valid block-entity keeps ticking.
//! 4. `VanillaSessionServer` wiring exercises both `mod_jars` startup
//!    loading and `register_mod_be_bytes`, live background ticks, `/mods`
//!    chat reporting, and exact live heap-state mutation counts.

use std::io::Write as _;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mchyper_core::BlockPos;
use mchyper_jvmrt::host_abi::HostWorld as _;
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, WireWriter,
    encode_compressed_frame, encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::modded_sync::ContainerSetSlotS2C;
use mchyper_proto::neoforge_1_21_1::{
    CHANNEL_COMMON_REGISTER, CHANNEL_COMMON_VERSION, CHANNEL_NEOFORGE_CONFIG_FILE,
    CHANNEL_NEOFORGE_FROZEN_REGISTRY, CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
    CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START, CHANNEL_NEOFORGE_NETWORK,
    CHANNEL_NEOFORGE_REGISTER, CommonRegisterPayload, CommonVersionPayload, ConfigFilePayload,
    ConnectionProtocol, FrozenRegistryPayload, FrozenRegistrySyncCompletedPayload,
    FrozenRegistrySyncStartPayload, ModdedNetworkComponent, ModdedNetworkPayload,
    ModdedNetworkQueryPayload, PacketFlow,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::plugin_channel::CustomPayloadPacket;
use mchyper_proto::recipe_1_21_1::UpdateRecipes1211S2C;
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchStartS2C,
    GameEventS2C, PlayKeepAliveS2C, PlayerActionC2S, RegistryDataS2C, SelectKnownPacksC2S,
    SelectKnownPacksS2C, SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C,
    UpdateTagsS2C, UseItemOnC2S, VanillaPlayLoginS2C,
};
use mchyper_server::mod_be_ticker::ModBeTicker;
use mchyper_server::vanilla_session::{
    CONFIG_CUSTOM_PAYLOAD_C2S_ID, CONFIG_CUSTOM_PAYLOAD_S2C_ID, VanillaSessionConfig,
    VanillaSessionServer,
};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            eprintln!("temp cleanup failed for {}: {err}", self.0.display());
        }
    }
}

fn temp_dir(tag: &str) -> TempDir {
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!(
        "mchyper-live-mod-be-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create temp dir");
    TempDir(path)
}

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if cond() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Builds a real ZIP/JAR with stored (method 0) entries, correct
/// CRC-32s, and a central directory.
fn build_stored_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut jar: Vec<u8> = Vec::new();
    let mut central: Vec<(String, usize, u32, usize)> = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let offset = jar.len();
        jar.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes()); // stored
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&crc.to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
        jar.extend_from_slice(data);
        central.push(((*name).to_owned(), offset, crc, data.len()));
    }
    let cd_offset = jar.len();
    for (name, offset, crc, len) in &central {
        jar.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes()); // stored
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&crc.to_le_bytes());
        jar.extend_from_slice(&(*len as u32).to_le_bytes());
        jar.extend_from_slice(&(*len as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(*offset as u32).to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
    }
    let cd_size = jar.len() - cd_offset;
    jar.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&(central.len() as u16).to_le_bytes());
    jar.extend_from_slice(&(central.len() as u16).to_le_bytes());
    jar.extend_from_slice(&(cd_size as u32).to_le_bytes());
    jar.extend_from_slice(&(cd_offset as u32).to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar
}

#[derive(Clone, PartialEq)]
enum Cp {
    Utf8(String),
    Class(u16),
    String(u16),
    Fieldref(u16, u16),
    Methodref(u16, u16),
    NameAndType(u16, u16),
}

#[derive(Default)]
struct CpBuilder {
    entries: Vec<Option<Cp>>,
}

impl CpBuilder {
    fn new() -> Self {
        Self {
            entries: vec![None],
        }
    }

    fn push(&mut self, entry: Cp) -> u16 {
        if let Some(pos) = self.entries.iter().position(|e| e.as_ref() == Some(&entry)) {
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
        self.push(Cp::String(utf8_index))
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

    fn encode_into(&self, out: &mut Vec<u8>) {
        push_u2(out, self.entries.len() as u16);
        for entry in self.entries.iter().skip(1).flatten() {
            match entry {
                Cp::Utf8(text) => {
                    out.push(1);
                    push_u2(out, text.len() as u16);
                    out.extend_from_slice(text.as_bytes());
                }
                Cp::Class(name_index) => {
                    out.push(7);
                    push_u2(out, *name_index);
                }
                Cp::String(string_index) => {
                    out.push(8);
                    push_u2(out, *string_index);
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
                Cp::NameAndType(name_index, descriptor_index) => {
                    out.push(12);
                    push_u2(out, *name_index);
                    push_u2(out, *descriptor_index);
                }
            }
        }
    }
}

fn push_u2(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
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

fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

fn u2(value: u16) -> Vec<u8> {
    value.to_be_bytes().to_vec()
}

fn build_class(
    cp: &mut CpBuilder,
    name: &str,
    super_name: &str,
    fields: Vec<FieldSpec>,
    methods: Vec<MethodSpec>,
) -> Vec<u8> {
    let this_class = cp.class(name);
    let super_class = cp.class(super_name);
    let code_name = cp.utf8("Code");
    let field_infos: Vec<(u16, u16, u16)> = fields
        .iter()
        .map(|field| {
            (
                field.access,
                cp.utf8(field.name),
                cp.utf8(field.descriptor),
            )
        })
        .collect();
    let method_infos: Vec<(u16, u16, u16)> = methods
        .iter()
        .map(|method| {
            (
                method.access,
                cp.utf8(method.name),
                cp.utf8(method.descriptor),
            )
        })
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    push_u2(&mut out, 0); // minor
    push_u2(&mut out, 52); // major (Java 8)
    cp.encode_into(&mut out);
    push_u2(&mut out, 0x0021); // public super
    push_u2(&mut out, this_class);
    push_u2(&mut out, super_class);
    push_u2(&mut out, 0); // interfaces
    push_u2(&mut out, field_infos.len() as u16);
    for (access, name, descriptor) in field_infos {
        push_u2(&mut out, access);
        push_u2(&mut out, name);
        push_u2(&mut out, descriptor);
        push_u2(&mut out, 0); // attributes
    }
    push_u2(&mut out, method_infos.len() as u16);
    for ((access, name, descriptor), method) in method_infos.into_iter().zip(methods) {
        push_u2(&mut out, access);
        push_u2(&mut out, name);
        push_u2(&mut out, descriptor);
        push_u2(&mut out, 1); // attributes
        push_u2(&mut out, code_name);
        let attr_len = (2 + 2 + 4 + method.code.len() + 2 + 2) as u32;
        out.extend_from_slice(&attr_len.to_be_bytes());
        push_u2(&mut out, method.max_stack);
        push_u2(&mut out, method.max_locals);
        out.extend_from_slice(&(method.code.len() as u32).to_be_bytes());
        out.extend_from_slice(&method.code);
        push_u2(&mut out, 0); // exception table
        push_u2(&mut out, 0); // code attributes
    }
    push_u2(&mut out, 0); // class attributes
    out
}

/// `mod/BeTicker` block-entity bytecode:
/// - fields: `int count`, `ItemStack stack`
/// - `<init>()V`: `this.count = 0; this.stack = new ItemStack();`
/// - `tick()V`: `this.count += 1; this.stack.grow(1);`
fn be_ticker_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let count_field = cp.fieldref("mod/BeTicker", "count", "I");
    let stack_field = cp.fieldref("mod/BeTicker", "stack", "Lnet/minecraft/world/item/ItemStack;");
    let object_init = cp.methodref("java/lang/Object", "<init>", "()V");
    let item_class = cp.class("net/minecraft/world/item/ItemStack");
    let item_init = cp.methodref("net/minecraft/world/item/ItemStack", "<init>", "()V");
    let item_grow = cp.methodref("net/minecraft/world/item/ItemStack", "grow", "(I)V");

    let init_code = cat(&[
        vec![0x2A], // aload_0
        vec![0xB7],
        u2(object_init), // invokespecial Object.<init>
        vec![0x2A],      // aload_0
        vec![0xBB],
        u2(item_class), // new ItemStack
        vec![0x59],     // dup
        vec![0xB7],
        u2(item_init), // invokespecial ItemStack.<init>
        vec![0xB5],
        u2(stack_field), // putfield stack
        vec![0xB1],      // return
    ]);
    let tick_code = cat(&[
        vec![0x2A, 0x59, 0xB4],
        u2(count_field), // aload_0; dup; getfield count
        vec![0x04, 0x60], // iconst_1; iadd
        vec![0xB5],
        u2(count_field), // putfield count
        vec![0x2A, 0xB4],
        u2(stack_field), // aload_0; getfield stack
        vec![0x04], // iconst_1
        vec![0xB6],
        u2(item_grow), // invokevirtual ItemStack.grow(1)
        vec![0xB1],    // return
    ]);

    build_class(
        &mut cp,
        "mod/BeTicker",
        "java/lang/Object",
        vec![
            FieldSpec {
                access: 0x0002,
                name: "count",
                descriptor: "I",
            },
            FieldSpec {
                access: 0x0002,
                name: "stack",
                descriptor: "Lnet/minecraft/world/item/ItemStack;",
            },
        ],
        vec![
            MethodSpec {
                access: 0x0001,
                name: "<init>",
                descriptor: "()V",
                max_stack: 3,
                max_locals: 1,
                code: init_code,
            },
            MethodSpec {
                access: 0x0001,
                name: "tick",
                descriptor: "()V",
                max_stack: 4,
                max_locals: 1,
                code: tick_code,
            },
        ],
    )
}

/// `mod/NativeBeTicker` block-entity whose `tick()V` is pure field
/// arithmetic (`this.count += 1` via getfield/putfield only), so it is
/// eligible for Cranelift native-first execution inside `ModBeTicker`.
fn native_be_ticker_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let count_field = cp.fieldref("mod/NativeBeTicker", "count", "I");
    let object_init = cp.methodref("java/lang/Object", "<init>", "()V");
    let init_code = cat(&[
        vec![0x2A], // aload_0
        vec![0xB7],
        u2(object_init), // invokespecial Object.<init>
        vec![0xB1],      // return
    ]);
    let tick_code = cat(&[
        vec![0x2A, 0x59, 0xB4],
        u2(count_field), // aload_0; dup; getfield count
        vec![0x04, 0x60], // iconst_1; iadd
        vec![0xB5],
        u2(count_field), // putfield count
        vec![0xB1],      // return
    ]);
    build_class(
        &mut cp,
        "mod/NativeBeTicker",
        "java/lang/Object",
        vec![FieldSpec {
            access: 0x0002,
            name: "count",
            descriptor: "I",
        }],
        vec![
            MethodSpec {
                access: 0x0001,
                name: "<init>",
                descriptor: "()V",
                max_stack: 1,
                max_locals: 1,
                code: init_code,
            },
            MethodSpec {
                access: 0x0001,
                name: "tick",
                descriptor: "()V",
                max_stack: 3,
                max_locals: 1,
                code: tick_code,
            },
        ],
    )
}

fn native_be_ticker_jar() -> Vec<u8> {
    let class = native_be_ticker_class_bytes();
    build_stored_jar(&[("mod/NativeBeTicker.class", &class)])
}

/// `mod/GhostCaller` static ticker calling an unshimmed external method:
/// `public static void tick() { com.unknown.Ghost.tick(); }`
fn ghost_caller_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let ghost_tick = cp.methodref("com/unknown/Ghost", "tick", "()V");
    let tick_code = cat(&[
        vec![0xB8],
        u2(ghost_tick), // invokestatic Ghost.tick()V
        vec![0xB1],     // return
    ]);
    build_class(
        &mut cp,
        "mod/GhostCaller",
        "java/lang/Object",
        Vec::new(),
        vec![MethodSpec {
            access: 0x0009,
            name: "tick",
            descriptor: "()V",
            max_stack: 1,
            max_locals: 0,
            code: tick_code,
        }],
    )
}

/// `sib/Helper` pure-Java sibling class: `public static int one() { return 1; }`
fn sibling_helper_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    build_class(
        &mut cp,
        "sib/Helper",
        "java/lang/Object",
        Vec::new(),
        vec![MethodSpec {
            access: 0x0009,
            name: "one",
            descriptor: "()I",
            max_stack: 1,
            max_locals: 0,
            code: vec![0x04, 0xAC], // iconst_1; ireturn
        }],
    )
}

/// `mod/SiblingTicker` instance block entity whose `tick()` calls the
/// unshimmed sibling `sib/Helper.one()I` and accumulates it into `count`.
fn sibling_ticker_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let count_field = cp.fieldref("mod/SiblingTicker", "count", "I");
    let object_init = cp.methodref("java/lang/Object", "<init>", "()V");
    let helper_one = cp.methodref("sib/Helper", "one", "()I");
    let init_code = cat(&[
        vec![0x2A], // aload_0
        vec![0xB7],
        u2(object_init), // invokespecial Object.<init>
        vec![0xB1],      // return
    ]);
    let tick_code = cat(&[
        vec![0x2A, 0x59, 0xB4],
        u2(count_field), // aload_0; dup; getfield count
        vec![0xB8],
        u2(helper_one),  // invokestatic sib/Helper.one()I
        vec![0x60],      // iadd
        vec![0xB5],
        u2(count_field), // putfield count
        vec![0xB1],      // return
    ]);
    build_class(
        &mut cp,
        "mod/SiblingTicker",
        "java/lang/Object",
        vec![FieldSpec {
            access: 0x0002,
            name: "count",
            descriptor: "I",
        }],
        vec![
            MethodSpec {
                access: 0x0001,
                name: "<init>",
                descriptor: "()V",
                max_stack: 1,
                max_locals: 1,
                code: init_code,
            },
            MethodSpec {
                access: 0x0001,
                name: "tick",
                descriptor: "()V",
                max_stack: 4,
                max_locals: 1,
                code: tick_code,
            },
        ],
    )
}

fn be_ticker_jar() -> Vec<u8> {
    let class = be_ticker_class_bytes();
    build_stored_jar(&[("mod/BeTicker.class", &class)])
}

fn ghost_jar() -> Vec<u8> {
    let class = ghost_caller_class_bytes();
    build_stored_jar(&[("mod/GhostCaller.class", &class)])
}

fn both_jar() -> Vec<u8> {
    let be = be_ticker_class_bytes();
    let ghost = ghost_caller_class_bytes();
    build_stored_jar(&[
        ("mod/BeTicker.class", &be),
        ("mod/GhostCaller.class", &ghost),
    ])
}

/// `dynmod/InitMod` static initializer registering a `SERVER` config and
/// a deferred item entry through the live shim surface:
/// `ModContainer.registerConfig(SERVER, spec, "dynamic/runtime_rule.toml")`
/// and `DeferredRegister.createItems("dynmod").registerSimpleItem("fast_gear")`.
fn dynamic_init_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let dynmod = cp.string("dynmod");
    let fast_gear = cp.string("fast_gear");
    let runtime_rule = cp.string("dynamic/runtime_rule.toml");
    let create_items = cp.methodref(
        "net/neoforged/neoforge/registries/DeferredRegister",
        "createItems",
        "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$Items;",
    );
    let register_simple_item = cp.methodref(
        "net/neoforged/neoforge/registries/DeferredRegister$Items",
        "registerSimpleItem",
        "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredItem;",
    );
    let context_get = cp.methodref(
        "net/neoforged/fml/ModLoadingContext",
        "get",
        "()Lnet/neoforged/fml/ModLoadingContext;",
    );
    let active_container = cp.methodref(
        "net/neoforged/fml/ModLoadingContext",
        "getActiveContainer",
        "()Lnet/neoforged/fml/ModContainer;",
    );
    let server_type = cp.fieldref(
        "net/neoforged/fml/config/ModConfig$Type",
        "SERVER",
        "Lnet/neoforged/fml/config/ModConfig$Type;",
    );
    let builder_class = cp.class("net/neoforged/neoforge/common/ModConfigSpec$Builder");
    let builder_init = cp.methodref(
        "net/neoforged/neoforge/common/ModConfigSpec$Builder",
        "<init>",
        "()V",
    );
    let builder_build = cp.methodref(
        "net/neoforged/neoforge/common/ModConfigSpec$Builder",
        "build",
        "()Lnet/neoforged/neoforge/common/ModConfigSpec;",
    );
    let register_config = cp.methodref(
        "net/neoforged/fml/ModContainer",
        "registerConfig",
        "(Lnet/neoforged/fml/config/ModConfig$Type;Lnet/neoforged/fml/config/IConfigSpec;Ljava/lang/String;)V",
    );
    let ldc = |index: u16| vec![0x12, u8::try_from(index).expect("ldc index fits u8")];
    let code = cat(&[
        ldc(dynmod),
        vec![0xB8],
        u2(create_items),
        ldc(fast_gear),
        vec![0xB6],
        u2(register_simple_item),
        vec![0x57], // pop holder
        vec![0xB8],
        u2(context_get),
        vec![0xB6],
        u2(active_container),
        vec![0xB2],
        u2(server_type),
        vec![0xBB],
        u2(builder_class),
        vec![0x59], // dup
        vec![0xB7],
        u2(builder_init),
        vec![0xB6],
        u2(builder_build),
        ldc(runtime_rule),
        vec![0xB6],
        u2(register_config),
        vec![0xB1], // return
    ]);
    build_class(
        &mut cp,
        "dynmod/InitMod",
        "java/lang/Object",
        Vec::new(),
        vec![MethodSpec {
            access: 0x0008,
            name: "<clinit>",
            descriptor: "()V",
            max_stack: 8,
            max_locals: 0,
            code,
        }],
    )
}

fn stub_mod_config_spec_builder_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let obj_init = cp.methodref("java/lang/Object", "<init>", "()V");
    build_class(
        &mut cp,
        "net/neoforged/neoforge/common/ModConfigSpec$Builder",
        "java/lang/Object",
        Vec::new(),
        vec![
            MethodSpec {
                access: 0x0001,
                name: "<init>",
                descriptor: "()V",
                max_stack: 2,
                max_locals: 1,
                code: cat(&[vec![0x2A, 0xB7], u2(obj_init), vec![0xB1]]),
            },
            MethodSpec {
                access: 0x0001,
                name: "build",
                descriptor: "()Lnet/neoforged/neoforge/common/ModConfigSpec;",
                max_stack: 1,
                max_locals: 1,
                code: vec![0x01, 0xB0], // aconst_null; areturn
            },
        ],
    )
}

fn dynamic_init_jar() -> Vec<u8> {
    let class = dynamic_init_class_bytes();
    let builder = stub_mod_config_spec_builder_class_bytes();
    build_stored_jar(&[
        ("dynmod/InitMod.class", &class),
        (
            "net/neoforged/neoforge/common/ModConfigSpec$Builder.class",
            &builder,
        ),
    ])
}

fn parse_u64_field(text: &str, prefix: &str) -> Option<u64> {
    let idx = text.find(prefix)?;
    let rest = &text[idx + prefix.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

struct LiveClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl LiveClient {
    fn connect_raw(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect live client");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("write timeout");
        stream.set_nodelay(true).expect("set nodelay");
        Self {
            stream,
            threshold: None,
        }
    }

    fn connect_and_join(addr: SocketAddr, chunk_count: usize) -> Self {
        let mut client = Self::connect_raw(addr);
        client.send(&Handshake {
            protocol_version: ProtocolVersion::V1_21_1.get(),
            server_addr: "127.0.0.1".to_owned(),
            server_port: addr.port(),
            next_state: 2,
        });
        client.send(&LoginStart {
            name: "ModBeObserver".to_owned(),
            uuid: [0x71u8; 16],
        });
        let compression: SetCompression = client.read_typed();
        client.threshold = Some(compression.threshold);
        let _login_success: LoginSuccess = client.read_typed();
        client.send(&LoginAcknowledged);
        let packs: SelectKnownPacksS2C = client.read_typed();
        client.send(&SelectKnownPacksC2S { packs: packs.packs });
        for _ in 0..11 {
            let _: RegistryDataS2C = client.read_typed();
        }
        let _: UpdateTagsS2C = client.read_typed();
        let _: FinishConfiguration = client.read_typed();
        client.send(&AcknowledgeFinishConfiguration);
        let _: VanillaPlayLoginS2C = client.read_typed();
        let _: SetDefaultSpawnPositionS2C = client.read_typed();
        let _: SetHeldItemS2C = client.read_typed();
        let _: GameEventS2C = client.read_typed();
        let _: SetCenterChunk = client.read_typed();
        let _: ChunkBatchStartS2C = client.read_typed();
        for _ in 0..chunk_count {
            let _: ChunkDataPacket = client.read_typed();
        }
        let _: ChunkBatchFinishedS2C = client.read_typed();
        let _: SynchronizePlayerPosition = client.read_typed();
        let _: PlayKeepAliveS2C = client.read_typed();
        client
    }

    fn send<P: Packet>(&mut self, packet: &P) {
        let frame = match self.threshold {
            Some(thr) => {
                encode_compressed_frame(P::ID, &packet.encode(), thr).expect("encode compressed")
            }
            None => encode_frame(P::ID, &packet.encode()),
        };
        self.stream.write_all(&frame).expect("send packet");
        self.stream.flush().expect("flush packet");
    }

    fn send_raw(&mut self, packet_id: i32, payload: &[u8]) {
        let frame = match self.threshold {
            Some(thr) => encode_compressed_frame(packet_id, payload, thr)
                .expect("encode compressed raw"),
            None => encode_frame(packet_id, payload),
        };
        self.stream.write_all(&frame).expect("send raw packet");
        self.stream.flush().expect("flush raw packet");
    }

    fn send_custom(&mut self, packet: &CustomPayloadPacket) {
        self.send_raw(CONFIG_CUSTOM_PAYLOAD_C2S_ID, &packet.encode());
    }

    fn read_custom(&mut self) -> CustomPayloadPacket {
        let frame = self.read_raw();
        assert_eq!(
            frame.packet_id, CONFIG_CUSTOM_PAYLOAD_S2C_ID,
            "expected a Configuration CustomPayloadS2C"
        );
        CustomPayloadPacket::decode(&frame.payload).expect("decode server custom payload")
    }

    fn read_raw(&mut self) -> RawFrame {
        match self.threshold {
            Some(thr) => read_compressed_frame_from(&mut self.stream, thr, DEFAULT_MAX_PACKET_BYTES)
                .expect("read compressed frame"),
            None => read_frame_from(&mut self.stream, DEFAULT_MAX_PACKET_BYTES)
                .expect("read frame"),
        }
    }

    fn read_next<P: Packet>(&mut self) -> P {
        let frame = self.read_raw();
        assert_eq!(
            frame.packet_id,
            P::ID,
            "expected {}",
            std::any::type_name::<P>()
        );
        P::decode(&frame.payload).expect("decode next packet")
    }

    fn read_typed<P: Packet>(&mut self) -> P {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let frame = self.read_raw();
            if frame.packet_id == P::ID {
                return P::decode(&frame.payload).unwrap_or_else(|err| {
                    panic!(
                        "decode {} (id=0x{:02x}): {err:?}",
                        std::any::type_name::<P>(),
                        P::ID
                    );
                });
            }
        }
        panic!("timed out waiting for {}", std::any::type_name::<P>());
    }

    fn send_command(&mut self, command: &str) -> String {
        self.send(&ChatCommandC2S {
            command: command.to_owned(),
        });
        let chat: SystemChatMessageS2C = self.read_typed();
        String::from_utf8_lossy(&chat.content_nbt).into_owned()
    }

    fn disconnect(self) {
        if self.stream.shutdown(Shutdown::Both).is_err() {
            // Socket closes on drop.
        }
    }
}

fn jar_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write jar");
    path
}

fn brand_payload(brand: &str) -> CustomPayloadPacket {
    let mut writer = WireWriter::new();
    writer.write_string(brand);
    CustomPayloadPacket::new("minecraft:brand", writer.into_bytes())
}

#[test]
fn live_mod_clinit_register_config_syncs_over_neoforge_handshake() {
    let class = dynamic_init_class_bytes();
    mchyper_jvmrt::classloader::parse_jvm_class(&class).expect("InitMod class parses");
    let temp = temp_dir("neoforge-init");
    let jar_path = jar_file(&temp.0, "dyn-init.jar", &dynamic_init_jar());

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        mod_jars: vec![jar_path],
        ..VanillaSessionConfig::default()
    })
    .expect("start server with dynamic init mod jar");
    let (registered_configs, mod_entries) = server
        .with_mod_be_ticker(|ticker| {
            (
                ticker.registered_server_configs().to_vec(),
                ticker.registered_mod_entries_count(),
            )
        })
        .expect("server state lock");
    assert_eq!(
        registered_configs,
        vec!["dynamic/runtime_rule.toml".to_owned()]
    );
    assert_eq!(mod_entries, 1);

    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    let mut client = LiveClient::connect_raw(addr);
    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send(&LoginStart {
        name: "NeoForgeInitObserver".to_owned(),
        uuid: [0x72u8; 16],
    });
    let compression: SetCompression = client.read_typed();
    client.threshold = Some(compression.threshold);
    let _login_success: LoginSuccess = client.read_typed();
    client.send(&LoginAcknowledged);
    let known_packs: SelectKnownPacksS2C = client.read_typed();

    client.send_custom(&brand_payload("neoforge"));
    let query = client.read_custom();
    assert_eq!(query.channel, CHANNEL_NEOFORGE_REGISTER);
    assert_eq!(query.data, vec![0x00]);

    let client_query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![ModdedNetworkComponent::new(
            "neoforge:config_file",
            "1",
            Some(PacketFlow::Clientbound),
            true,
        )],
        Vec::new(),
    );
    client.send_custom(&client_query.to_custom_payload());

    let network_packet = client.read_custom();
    assert_eq!(network_packet.channel, CHANNEL_NEOFORGE_NETWORK);
    let version_packet = client.read_custom();
    assert_eq!(version_packet.channel, CHANNEL_COMMON_VERSION);
    let register_packet = client.read_custom();
    assert_eq!(register_packet.channel, CHANNEL_COMMON_REGISTER);

    let mut synced_configs = std::collections::BTreeMap::new();
    for _ in 0..2 {
        let config_file = client.read_custom();
        assert_eq!(config_file.channel, CHANNEL_NEOFORGE_CONFIG_FILE);
        let parsed =
            ConfigFilePayload::decode(&config_file.data).expect("decode neoforge:config_file");
        synced_configs.insert(parsed.file_name, parsed.contents);
    }
    assert_eq!(
        synced_configs
            .get("dynamic/runtime_rule.toml")
            .map(Vec::as_slice),
        Some(b"\n".as_slice()),
        "live mod registerConfig SERVER file must sync over Configuration: {synced_configs:?}"
    );
    assert_eq!(
        synced_configs.get("neoforge-server.toml").map(Vec::as_slice),
        Some(b"\n".as_slice())
    );

    client.send(&SelectKnownPacksC2S {
        packs: known_packs.packs,
    });
    for _ in 0..11 {
        let _: RegistryDataS2C = client.read_typed();
    }
    let _: UpdateTagsS2C = client.read_typed();
    let _: FinishConfiguration = client.read_typed();
    client.send(&AcknowledgeFinishConfiguration);

    let _: VanillaPlayLoginS2C = client.read_typed();
    let _: SetDefaultSpawnPositionS2C = client.read_typed();
    let _: SetHeldItemS2C = client.read_typed();
    let _: GameEventS2C = client.read_typed();
    let _: SetCenterChunk = client.read_typed();
    let _: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let _: ChunkDataPacket = client.read_typed();
    }
    let _: ChunkBatchFinishedS2C = client.read_typed();
    let _: SynchronizePlayerPosition = client.read_typed();
    let _: PlayKeepAliveS2C = client.read_typed();
    let joined: SystemChatMessageS2C = client.read_typed();
    assert!(
        String::from_utf8_lossy(&joined.content_nbt).contains("joined the game"),
        "expected real-config join chat before /mods"
    );

    let mods_reply = client.send_command("mods");
    let entries = parse_u64_field(&mods_reply, "entries=").expect("entries= field");
    let configs = parse_u64_field(&mods_reply, "configs=").expect("configs= field");
    assert_eq!(entries, 1, "/mods reply: {mods_reply}");
    assert_eq!(configs, 1, "/mods reply: {mods_reply}");

    client.disconnect();
    server.shutdown();
}

#[test]
fn mod_be_ticker_discovers_targets_and_ticks_valid_while_ghost_fails_closed() {
    mchyper_jvmrt::classloader::parse_jvm_class(&be_ticker_class_bytes())
        .expect("BeTicker class parses");
    mchyper_jvmrt::classloader::parse_jvm_class(&ghost_caller_class_bytes())
        .expect("GhostCaller class parses");
    let jar = both_jar();
    let mut ticker = ModBeTicker::new();
    assert!(ticker.is_empty());
    let receipt = ticker.load_mod_jar_bytes(&jar).expect("load jar");
    assert_eq!(receipt.jar_classes, 2);
    assert_eq!(receipt.loaded_classes, 2);
    assert_eq!(receipt.skipped_classes, 0);
    assert_eq!(receipt.discovered_targets.len(), 2);
    assert!(receipt.discovered_targets.iter().any(|target| {
        target.class_name == "mod/BeTicker"
            && target.method_name == "tick"
            && target.descriptor == "()V"
            && !target.is_static
    }));
    assert!(receipt.discovered_targets.iter().any(|target| {
        target.class_name == "mod/GhostCaller"
            && target.method_name == "tick"
            && target.descriptor == "()V"
            && target.is_static
    }));

    let be_pos = BlockPos::new(4, 64, 4);
    let ghost_pos = BlockPos::new(5, 64, 5);
    assert_eq!(
        ticker
            .register_live_instance(be_pos, "mod/BeTicker", "tick", "()V")
            .expect("register valid instance"),
        1
    );
    assert_eq!(
        ticker
            .register_live_instance(ghost_pos, "mod/GhostCaller", "tick", "()V")
            .expect("register ghost static target"),
        2
    );
    assert!(!ticker.is_empty());
    assert!(ticker.active_handle(be_pos).is_some());
    assert!(ticker.active_handle(ghost_pos).is_none());
    assert!(
        ticker
            .register_live_instance(be_pos, "mod/NoSuchClass", "tick", "()V")
            .is_err()
    );

    for tick in 1..=5_u64 {
        let summary = ticker.tick_all(tick);
        assert_eq!(summary.invocations, 2);
        assert_eq!(summary.succeeded, 1);
        assert_eq!(summary.failed, 1);
        let failure = summary
            .last_failure
            .as_deref()
            .expect("ghost failure message");
        assert!(
            failure.contains("Ghost") || failure.contains("unknown"),
            "failure message should name the unshimmed call: {failure}"
        );
    }
    let stats = ticker.stats();
    assert_eq!(stats.loaded_jars, 1);
    assert_eq!(stats.loaded_classes, 2);
    assert_eq!(stats.discovered_tick_targets, 2);
    assert_eq!(stats.active_instances, 2);
    assert_eq!(stats.total_ticks_executed, 5);
    assert_eq!(stats.total_succeeded, 5);
    assert_eq!(stats.total_failed, 5);

    // Real heap state: the block-entity field incremented exactly five
    // times and the ItemStack count (heap slot 1) grew through the
    // ItemStack.grow McRuntime shim.
    assert_eq!(ticker.active_instance_field_i32(be_pos, "count"), Some(5));
    let stack = ticker
        .active_field_value(be_pos, "stack")
        .and_then(|value| value.as_ref())
        .expect("stack field holds ItemStack handle");
    assert_eq!(
        ticker
            .read_runtime_state()
            .heap
            .get_field(stack, 1)
            .expect("read ItemStack count slot"),
        mchyper_jvmrt::heap::JValue::I32(5)
    );
    assert_eq!(ticker.read_runtime_state().world.current_tick(), 5);
}

#[test]
fn mod_be_ticker_executes_field_tick_natively_via_cranelift_and_mods_reports_it() {
    mchyper_jvmrt::classloader::parse_jvm_class(&native_be_ticker_class_bytes())
        .expect("NativeBeTicker class parses");
    let jar = native_be_ticker_jar();

    // Direct ticker: the pure getfield/putfield tick must run
    // natively through Cranelift and mutate the live heap field.
    let mut ticker = ModBeTicker::new();
    let receipt = ticker.load_mod_jar_bytes(&jar).expect("load native jar");
    assert_eq!(receipt.loaded_classes, 1);
    assert_eq!(receipt.discovered_targets.len(), 1);
    let pos = BlockPos::new(7, 64, 7);
    ticker
        .register_live_instance(pos, "mod/NativeBeTicker", "tick", "()V")
        .expect("register native ticker");
    for tick in 1..=3_u64 {
        let summary = ticker.tick_all(tick);
        assert_eq!(summary.succeeded, 1, "tick {tick} succeeds: {summary:?}");
        assert_eq!(summary.failed, 0);
    }
    assert_eq!(ticker.active_instance_field_i32(pos, "count"), Some(3));
    let (compiled, native_hits, _misses) = ticker.native_exec_stats();
    println!(
        "mod_be_ticker_native: compiled={compiled} native_hits={native_hits} summary={}",
        ticker.summary()
    );
    assert!(compiled >= 1, "tick compiled native, got {compiled}");
    assert!(native_hits >= 1, "tick hit native code, got {native_hits}");
    let summary_text = ticker.summary();
    assert!(
        parse_u64_field(&summary_text, "native_compiled=").expect("native_compiled= present") >= 1,
        "summary reports native_compiled: {summary_text}"
    );
    assert!(
        parse_u64_field(&summary_text, "native_hits=").expect("native_hits= present") >= 1,
        "summary reports native_hits: {summary_text}"
    );

    // Live server: same jar through --mod-jar boot wiring, /mods
    // reply must report the native counters.
    let temp = temp_dir("native-be");
    let jar_path = jar_file(&temp.0, "native-be-ticker.jar", &jar);
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        live_tick_interval_ms: Some(15),
        mod_jars: vec![jar_path],
        ..VanillaSessionConfig::default()
    })
    .expect("start server with native ticker jar");
    let server_pos = BlockPos::new(8, 64, 8);
    server
        .register_mod_be_instance(server_pos, "mod/NativeBeTicker", "tick", "()V")
        .expect("register live native ticker");
    wait_until("native mod ticks >= 2", || {
        let stats = server.mod_be_stats();
        stats.total_ticks_executed >= 2 && stats.total_succeeded >= 2 && stats.total_failed == 0
    });

    let chunk_count = server.chunk_packets().len();
    let mut client = LiveClient::connect_and_join(server.addr(), chunk_count);
    let mods_reply = client.send_command("mods");
    assert!(
        mods_reply.contains("[MC Hyper] /mods:"),
        "unexpected /mods reply: {mods_reply}"
    );
    let native_compiled = parse_u64_field(&mods_reply, "native_compiled=")
        .expect("native_compiled= field in /mods reply");
    let native_hits_reply =
        parse_u64_field(&mods_reply, "native_hits=").expect("native_hits= field in /mods reply");
    assert!(native_compiled >= 1, "/mods reply: {mods_reply}");
    assert!(native_hits_reply >= 1, "/mods reply: {mods_reply}");

    let (stats, field_count) = server
        .with_mod_be_ticker(|ticker| {
            (
                ticker.stats(),
                ticker.active_instance_field_i32(server_pos, "count"),
            )
        })
        .expect("server state lock");
    assert_eq!(
        field_count,
        Some(i32::try_from(stats.total_succeeded).expect("tick count fits i32")),
        "live native tick must mutate the heap field once per success"
    );

    client.disconnect();
    server.shutdown();
}

#[test]
fn live_server_resolves_unshimmed_sibling_jar_class_via_platform_index() {
    let temp = temp_dir("platform-sibling");
    let mods_dir = temp.0.join("mods");
    std::fs::create_dir_all(&mods_dir).expect("create mods dir");
    let sibling_jar = build_stored_jar(&[(
        "sib/Helper.class",
        &sibling_helper_class_bytes(),
    )]);
    let ticker_jar = build_stored_jar(&[(
        "mod/SiblingTicker.class",
        &sibling_ticker_class_bytes(),
    )]);
    std::fs::write(mods_dir.join("sibling.jar"), &sibling_jar).expect("write sibling jar");
    let ticker_path = mods_dir.join("ticker.jar");
    std::fs::write(&ticker_path, &ticker_jar).expect("write ticker jar");

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        live_tick_interval_ms: Some(15),
        mod_jars: vec![ticker_path],
        platform_lib_dirs: vec![mods_dir],
        ..VanillaSessionConfig::default()
    })
    .expect("start server with platform class index");
    assert_eq!(server.mod_be_stats().loaded_jars, 1);
    assert_eq!(server.mod_be_stats().loaded_classes, 1);

    let pos = BlockPos::new(6, 64, 6);
    server
        .register_mod_be_instance(pos, "mod/SiblingTicker", "tick", "()V")
        .expect("register sibling-backed ticker");

    wait_until("sibling-backed mod ticks >= 3", || {
        let stats = server.mod_be_stats();
        stats.total_ticks_executed >= 3
            && stats.total_succeeded >= 3
            && stats.total_failed == 0
    });

    let (stats, lazy_classes, field_count) = server
        .with_mod_be_ticker(|ticker| {
            (
                ticker.stats(),
                ticker.lazy_loaded_class_count(),
                ticker.active_instance_field_i32(pos, "count"),
            )
        })
        .expect("server state lock");
    assert_eq!(
        stats.total_failed, 0,
        "unshimmed sibling call must resolve via platform index, not fail closed"
    );
    assert!(
        lazy_classes >= 1,
        "expected lazy sibling class load, got {lazy_classes}"
    );
    assert_eq!(
        field_count,
        Some(i32::try_from(stats.total_succeeded).expect("tick count fits i32")),
        "sibling-backed tick must mutate the live heap field once per tick"
    );

    let chunk_count = server.chunk_packets().len();
    let mut client = LiveClient::connect_and_join(server.addr(), chunk_count);
    let mods_reply = client.send_command("mods");
    assert!(
        mods_reply.contains("[MC Hyper] /mods:"),
        "unexpected /mods reply: {mods_reply}"
    );
    let lazy = parse_u64_field(&mods_reply, "lazy_classes=").expect("lazy_classes= field");
    let fail = parse_u64_field(&mods_reply, "fail=").expect("fail= field");
    assert!(lazy >= 1, "/mods reply: {mods_reply}");
    assert_eq!(fail, 0, "/mods reply: {mods_reply}");

    client.disconnect();
    server.shutdown();
}

#[test]
fn live_server_ticks_loaded_mod_block_entities_and_reports_mods_command() {
    let temp = temp_dir("e2e");
    let be_jar_path = jar_file(&temp.0, "be-ticker.jar", &be_ticker_jar());
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        live_tick_interval_ms: Some(15),
        mod_jars: vec![be_jar_path],
        ..VanillaSessionConfig::default()
    })
    .expect("start server with live mod jar");
    assert_eq!(server.mod_be_stats().loaded_jars, 1);
    assert!(server.mod_be_stats().loaded_classes >= 1);

    let ghost_receipt = server
        .register_mod_be_bytes(&ghost_jar())
        .expect("load ghost jar bytes");
    assert_eq!(ghost_receipt.loaded_classes, 1);
    assert_eq!(ghost_receipt.discovered_targets.len(), 1);

    let be_pos = BlockPos::new(2, 64, 2);
    let ghost_pos = BlockPos::new(3, 64, 3);
    server
        .register_mod_be_instance(be_pos, "mod/BeTicker", "tick", "()V")
        .expect("register live valid block entity");
    // Registration takes separate locks. Exercise a real tick in between.
    wait_until("valid block entity ticks before ghost registration", || {
        server.mod_be_stats().total_succeeded > 0
    });
    server
        .register_mod_be_instance(ghost_pos, "mod/GhostCaller", "tick", "()V")
        .expect("register live ghost block entity");
    let both = server.mod_be_stats();

    let chunk_count = server.chunk_packets().len();
    let mut client = LiveClient::connect_and_join(server.addr(), chunk_count);

    wait_until("mod block-entity live ticks >= 3", || {
        let stats = server.mod_be_stats();
        stats.total_ticks_executed >= both.total_ticks_executed + 3
            && stats.total_succeeded >= both.total_succeeded + 3
            && stats.total_failed >= both.total_failed + 3
    });

    let mods_reply = client.send_command("mods");
    assert!(
        mods_reply.contains("[MC Hyper] /mods:"),
        "unexpected /mods reply: {mods_reply}"
    );
    let jars = parse_u64_field(&mods_reply, "jars=").expect("jars= field");
    let classes = parse_u64_field(&mods_reply, "classes=").expect("classes= field");
    let targets = parse_u64_field(&mods_reply, "targets=").expect("targets= field");
    let active = parse_u64_field(&mods_reply, "active=").expect("active= field");
    let ticks = parse_u64_field(&mods_reply, "ticks=").expect("ticks= field");
    let ok = parse_u64_field(&mods_reply, "ok=").expect("ok= field");
    let fail = parse_u64_field(&mods_reply, "fail=").expect("fail= field");
    assert_eq!(jars, 2, "/mods reply: {mods_reply}");
    assert!(classes >= 2, "/mods reply: {mods_reply}");
    assert!(targets >= 2, "/mods reply: {mods_reply}");
    assert_eq!(active, 2, "/mods reply: {mods_reply}");
    assert!(ticks >= 3, "/mods reply: {mods_reply}");
    assert!(ok > 0, "no real target succeeded: {mods_reply}");
    assert!(ok >= 3, "/mods reply: {mods_reply}");
    assert!(fail >= 3, "/mods reply: {mods_reply}");

    // Snapshot stats and live McRuntime state under the same lock so
    // the exact mutation counts are race-free.
    let (stats, field_count, stack_count, world_tick) = server
        .with_mod_be_ticker(|ticker| {
            let stats = ticker.stats();
            let field_count = ticker.active_instance_field_i32(be_pos, "count");
            let stack_count = ticker
                .active_field_value(be_pos, "stack")
                .and_then(|value| value.as_ref())
                .and_then(|handle| {
                    ticker
                        .read_runtime_state()
                        .heap
                        .get_field(handle, 1)
                        .ok()
                })
                .and_then(|value| value.as_i32());
            let world_tick = ticker.read_runtime_state().world.current_tick();
            (stats, field_count, stack_count, world_tick)
        })
        .expect("server state lock");
    assert!(stats.total_ticks_executed >= 3);
    assert_eq!(stats.total_succeeded, stats.total_ticks_executed);
    assert_eq!(
        stats.total_failed - both.total_failed,
        stats.total_ticks_executed - both.total_ticks_executed,
        "the ghost must fail once per tick while registered"
    );
    assert_eq!(
        field_count,
        Some(i32::try_from(stats.total_succeeded).expect("tick count fits i32")),
        "live block-entity heap field must equal successful live tick count"
    );
    assert_eq!(
        stack_count,
        Some(i32::try_from(stats.total_succeeded.min(64)).expect("clamped stack count fits i32")),
        "live ItemStack heap count must equal successful live ticks (clamped at 64)"
    );
    assert!(
        world_tick >= stats.total_ticks_executed,
        "live runtime world tick {world_tick} must track live ticks {}",
        stats.total_ticks_executed
    );

    client.disconnect();
    server.shutdown();
}

/// `mod/RealStyleTicker` carries the 1.21.1 block-entity-ticker method
/// shapes (`tickServer`/`serverTick`/`tick` over Level+BlockPos+BlockState
/// with an optional BlockEntity parameter) using no mod-specific names.
fn real_style_ticker_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let ret_code = vec![0xB1];
    build_class(
        &mut cp,
        "mod/RealStyleTicker",
        "java/lang/Object",
        Vec::new(),
        vec![
            MethodSpec {
                access: 0x0009,
                name: "tickServer",
                descriptor: "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/block/entity/BlockEntity;)V",
                max_stack: 0,
                max_locals: 5,
                code: ret_code.clone(),
            },
            MethodSpec {
                access: 0x0009,
                name: "serverTick",
                descriptor: "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)V",
                max_stack: 0,
                max_locals: 4,
                code: ret_code.clone(),
            },
            MethodSpec {
                access: 0x0001,
                name: "tick",
                descriptor: "()V",
                max_stack: 0,
                max_locals: 1,
                code: ret_code,
            },
        ],
    )
}

#[test]
fn structural_discovery_matches_real_1211_ticker_shapes_and_registers_at_origin() {
    let class = real_style_ticker_class_bytes();
    let jar = build_stored_jar(&[("mod/RealStyleTicker.class", &class)]);
    let mut ticker = ModBeTicker::new();
    let receipt = ticker.load_mod_jar_bytes(&jar).expect("load real-style jar");
    assert_eq!(receipt.loaded_classes, 1);
    assert_eq!(receipt.discovered_targets.len(), 3);
    assert!(receipt.discovered_targets.iter().any(|target| {
        target.class_name == "mod/RealStyleTicker"
            && target.method_name == "tickServer"
            && target.is_static
    }));
    assert!(receipt.discovered_targets.iter().any(|target| {
        target.class_name == "mod/RealStyleTicker"
            && target.method_name == "serverTick"
            && !target.descriptor.contains("BlockEntity")
            && target.is_static
    }));
    assert!(receipt.discovered_targets.iter().any(|target| {
        target.class_name == "mod/RealStyleTicker"
            && target.method_name == "tick"
            && target.descriptor == "()V"
            && !target.is_static
    }));

    let registered = ticker.register_discovered_targets_at_origin(2);
    assert_eq!(registered, 2);
    assert_eq!(ticker.stats().active_instances, 2);
    let summary = ticker.tick_all(1);
    assert_eq!(summary.invocations, 2);
    assert_eq!(summary.succeeded, 2);
    assert_eq!(summary.failed, 0);
    assert_eq!(ticker.register_discovered_targets_at_origin(8), 1);
    assert_eq!(ticker.stats().active_instances, 3);
}

fn collect_mod_jars(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_mod_jars(&path, out);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
        {
            out.push(path);
        }
    }
}

fn real_mod_jar_candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(raw) = std::env::var("MCHYPER_REAL_MOD_JARS")
        && !raw.trim().is_empty()
    {
        for entry in std::env::split_paths(&raw) {
            if entry.is_dir() {
                collect_mod_jars(&entry, &mut paths);
            } else if entry.is_file() {
                paths.push(entry);
            }
        }
    }
    if paths.is_empty() {
        for key in ["USERPROFILE", "HOME"] {
            let Ok(profile) = std::env::var(key) else {
                continue;
            };
            let mods_dir = Path::new(&profile)
                .join(".mmt")
                .join("packs")
                .join("atm10-8.7")
                .join("server")
                .join("mods");
            if mods_dir.is_dir() {
                collect_mod_jars(&mods_dir, &mut paths);
            }
        }
    }
    paths.sort_by(|a, b| {
        a.file_name()
            .map(|name| name.to_string_lossy().to_ascii_lowercase())
            .cmp(&b.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()))
    });
    paths.dedup();
    paths
}

#[test]
fn real_unmodified_mod_jar_loads_and_ticks_live_in_server() {
    let candidates = real_mod_jar_candidates();
    if candidates.is_empty() {
        println!(
            "SKIP real_unmodified_mod_jar_loads_and_ticks_live_in_server: \
             no real mod jar found via MCHYPER_REAL_MOD_JARS or \
             $USERPROFILE/.mmt/packs/atm10-8.7/server/mods"
        );
        return;
    }

    let mut chosen: Option<(PathBuf, ModBeTicker, usize, usize)> = None;
    let mut probed = 0_usize;
    for jar_path in &candidates {
        probed += 1;
        let mut probe = ModBeTicker::new();
        let Ok(receipt) = probe.load_mod_jar_path(jar_path) else {
            continue;
        };
        if receipt.loaded_classes > 100 && !receipt.discovered_targets.is_empty() {
            chosen = Some((
                jar_path.clone(),
                probe,
                receipt.loaded_classes,
                receipt.discovered_targets.len(),
            ));
            break;
        }
    }
    let Some((jar_path, mut probe, probe_classes, probe_targets)) = chosen else {
        panic!(
            "real mod jars exist ({} candidates, {} probed) but none loaded \
             >100 classes with structural tick targets",
            candidates.len(),
            probed
        );
    };
    println!(
        "real mod jar selected: {} classes={} targets={} probed={}",
        jar_path.display(),
        probe_classes,
        probe_targets,
        probed
    );

    let registered = probe.register_discovered_targets_at_origin(4);
    assert!(
        registered >= 1,
        "no discovered real tick target could be registered at origin"
    );
    let probe_tick = probe.tick_all(1);
    assert_eq!(probe_tick.invocations as usize, registered);
    assert_eq!(
        (probe_tick.succeeded + probe_tick.failed) as usize,
        registered
    );
    println!(
        "real mod jar direct tick: registered={} ok={} fail={} last_failure={:?}",
        registered, probe_tick.succeeded, probe_tick.failed, probe_tick.last_failure
    );

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        live_tick_interval_ms: Some(15),
        mod_jars: vec![jar_path.clone()],
        ..VanillaSessionConfig::default()
    })
    .expect("start live server with real mod jar");

    let initial_stats = server.mod_be_stats();
    assert!(
        initial_stats.loaded_jars >= 1,
        "expected loaded_jars >= 1, got {initial_stats:?}"
    );
    assert!(
        initial_stats.loaded_classes > 100,
        "expected loaded_classes > 100, got {initial_stats:?}"
    );
    assert!(
        initial_stats.discovered_tick_targets > 0,
        "expected real tick targets, got {initial_stats:?}"
    );

    let mut targets = server
        .with_mod_be_ticker(|ticker| ticker.discovered_targets().to_vec())
        .expect("server ticker state lock");
    assert!(!targets.is_empty());
    targets.sort_by_key(|target| !target.is_static);
    let mut active = 0_usize;
    let mut next_x = 0_i32;
    for target in &targets {
        if active >= 4 {
            break;
        }
        let pos = BlockPos::new(next_x, 80, 0);
        next_x = next_x.saturating_add(1);
        if let Ok(count) = server.register_mod_be_instance(
            pos,
            &target.class_name,
            &target.method_name,
            &target.descriptor,
        ) {
            active = count;
        }
    }
    assert!(
        active >= 1,
        "no real mod tick target registered on server ({} discovered)",
        targets.len()
    );

    let chunk_count = server.chunk_packets().len();
    let mut client = LiveClient::connect_and_join(server.addr(), chunk_count);
    wait_until("real mod jar live ticks >= 3", || {
        let stats = server.mod_be_stats();
        stats.total_ticks_executed >= 3
            && stats.total_succeeded + stats.total_failed >= 3
    });

    let mods_reply = client.send_command("mods");
    println!("real mod /mods reply: {mods_reply}");
    assert!(
        mods_reply.contains("[MC Hyper] /mods:"),
        "unexpected /mods reply: {mods_reply}"
    );
    let jars = parse_u64_field(&mods_reply, "jars=").expect("jars= field");
    let classes = parse_u64_field(&mods_reply, "classes=").expect("classes= field");
    let targets_count = parse_u64_field(&mods_reply, "targets=").expect("targets= field");
    let active_count = parse_u64_field(&mods_reply, "active=").expect("active= field");
    let ticks = parse_u64_field(&mods_reply, "ticks=").expect("ticks= field");
    let ok = parse_u64_field(&mods_reply, "ok=").expect("ok= field");
    let fail = parse_u64_field(&mods_reply, "fail=").expect("fail= field");
    assert!(jars >= 1, "/mods reply: {mods_reply}");
    assert!(classes > 100, "/mods reply: {mods_reply}");
    assert!(targets_count >= 1, "/mods reply: {mods_reply}");
    assert!(active_count >= 1, "/mods reply: {mods_reply}");
    assert!(ticks >= 3, "/mods reply: {mods_reply}");

    let final_stats = server.mod_be_stats();
    client.disconnect();
    server.shutdown();

    // Keep both diagnostics even when the standalone invocation fails.
    // An attempted callback is not evidence that the method returned.
    assert_eq!(probe_tick.failed, 0, "direct tick: {:?}", probe_tick.last_failure);
    assert_eq!(probe_tick.succeeded as usize, registered);
    assert_eq!(fail, 0, "failed live target: {mods_reply}");
    assert!(ok >= ticks, "no successful invocation per tick: {mods_reply}");
    assert!(final_stats.loaded_jars >= 1);
    assert!(final_stats.loaded_classes > 100);
    assert!(final_stats.total_ticks_executed >= 3);
    assert_eq!(final_stats.total_failed, 0);
    assert!(final_stats.total_succeeded >= final_stats.total_ticks_executed);
}

/// `fluxmod/EnergyNode`: registers `fluxmod:energy_node` in both
/// `minecraft:item` and `minecraft:block` via `DeferredRegister`, and
/// implements a Cranelift-native `tick()V` (`this.ticks += 1`).
fn fluxmod_energy_node_jar() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let ns = cp.string("fluxmod");
    let entry = cp.string("energy_node");
    let create_items = cp.methodref(
        "net/neoforged/neoforge/registries/DeferredRegister",
        "createItems",
        "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$Items;",
    );
    let register_item = cp.methodref(
        "net/neoforged/neoforge/registries/DeferredRegister$Items",
        "registerSimpleBlockItem",
        "(Lnet/minecraft/core/Holder;)Lnet/neoforged/neoforge/registries/DeferredItem;",
    );
    let create_blocks = cp.methodref(
        "net/neoforged/neoforge/registries/DeferredRegister",
        "createBlocks",
        "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$Blocks;",
    );
    let register_block = cp.methodref(
        "net/neoforged/neoforge/registries/DeferredRegister$Blocks",
        "registerSimpleBlock",
        "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredBlock;",
    );
    let object_init = cp.methodref("java/lang/Object", "<init>", "()V");
    let ticks_field = cp.fieldref("fluxmod/EnergyNode", "ticks", "I");
    let ldc = |index: u16| vec![0x12, u8::try_from(index).expect("ldc fits u8")];

    let clinit_code = cat(&[
        ldc(ns),
        vec![0xB8],
        u2(create_items),
        ldc(ns),
        vec![0xB8],
        u2(create_blocks),
        ldc(entry),
        vec![0xB6],
        u2(register_block),
        vec![0xB6],
        u2(register_item), // Items.registerSimpleBlockItem(DeferredBlock)
        vec![0x57], // pop
        vec![0xB1], // return
    ]);
    let init_code = cat(&[vec![0x2A, 0xB7], u2(object_init), vec![0xB1]]);
    let tick_code = cat(&[
        vec![0x2A, 0x59, 0xB4],
        u2(ticks_field),
        vec![0x04, 0x60, 0xB5],
        u2(ticks_field),
        vec![0xB1],
    ]);
    let class = build_class(
        &mut cp,
        "fluxmod/EnergyNode",
        "java/lang/Object",
        vec![FieldSpec {
            access: 0x0002,
            name: "ticks",
            descriptor: "I",
        }],
        vec![
            MethodSpec {
                access: 0x0008,
                name: "<clinit>",
                descriptor: "()V",
                max_stack: 3,
                max_locals: 0,
                code: clinit_code,
            },
            MethodSpec {
                access: 0x0001,
                name: "<init>",
                descriptor: "()V",
                max_stack: 1,
                max_locals: 1,
                code: init_code,
            },
            MethodSpec {
                access: 0x0001,
                name: "tick",
                descriptor: "()V",
                max_stack: 3,
                max_locals: 1,
                code: tick_code,
            },
        ],
    );
    build_stored_jar(&[("fluxmod/EnergyNode.class", &class)])
}

fn energy_node_channel() -> ModdedNetworkComponent {
    ModdedNetworkComponent::new("fluxmod:sync", "1", None, true)
}

fn join_energy_node_server(
    server: &VanillaSessionServer,
) -> (LiveClient, ModdedNetworkPayload, Vec<FrozenRegistryPayload>) {
    // Keep registration failures distinct from per-connection namespace filtering.
    let captured = server
        .with_mod_be_ticker(|ticker| ticker.registered_mod_entries_by_registry())
        .expect("server state lock");
    for registry in ["minecraft:item", "minecraft:block"] {
        assert_eq!(captured[registry], ["fluxmod:energy_node"]);
    }

    let addr = server.addr();
    let chunk_count = server.chunk_packets().len();
    let mut client = LiveClient::connect_raw(addr);
    client.send(&Handshake {
        protocol_version: ProtocolVersion::V1_21_1.get(),
        server_addr: "127.0.0.1".to_owned(),
        server_port: addr.port(),
        next_state: 2,
    });
    client.send(&LoginStart {
        name: "ModdedBuilder".to_owned(),
        uuid: [0x77u8; 16],
    });
    let compression: SetCompression = client.read_typed();
    client.threshold = Some(compression.threshold);
    let _login_success: LoginSuccess = client.read_typed();
    client.send(&LoginAcknowledged);
    let known_packs: SelectKnownPacksS2C = client.read_typed();

    client.send_custom(&brand_payload("neoforge"));
    assert_eq!(
        client.read_custom(),
        ModdedNetworkQueryPayload::empty_query_packet()
    );
    // NeoForge 21.1.268 NetworkInitialization.register uses configurationToClient
    // for start and snapshots, then configurationBidirectional for completion.
    let client_query = ModdedNetworkQueryPayload::from_configuration_and_play(
        vec![
            ModdedNetworkComponent::new(
                CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START,
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            ModdedNetworkComponent::new(
                CHANNEL_NEOFORGE_FROZEN_REGISTRY,
                "1",
                Some(PacketFlow::Clientbound),
                true,
            ),
            ModdedNetworkComponent::new(
                CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED,
                "1",
                None,
                true,
            ),
        ],
        vec![energy_node_channel()],
    );
    client.send_custom(&client_query.to_custom_payload());

    let network = client.read_custom();
    assert_eq!(network.channel, CHANNEL_NEOFORGE_NETWORK);
    let setup = ModdedNetworkPayload::decode(&network.data).expect("network setup");
    for channel in client_query.configuration_components() {
        assert!(setup.offers(ConnectionProtocol::Configuration, &channel.id));
    }
    let version = CommonVersionPayload::default().to_custom_payload();
    assert_eq!(client.read_custom(), version);
    client.send_custom(&version);
    let channels = setup.channel_ids(ConnectionProtocol::Configuration);
    let register = CommonRegisterPayload::configuration(channels).to_custom_payload();
    assert_eq!(client.read_custom(), register);
    client.send_custom(&register);

    let start = client.read_custom();
    assert_eq!(start.channel, CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_START);
    let announced = FrozenRegistrySyncStartPayload::decode(&start.data).expect("sync start");
    let mut frozen = Vec::new();
    for registry in announced.to_access {
        let packet = client.read_custom();
        assert_eq!(packet.channel, CHANNEL_NEOFORGE_FROZEN_REGISTRY);
        let payload = FrozenRegistryPayload::decode(&packet.data).expect("frozen registry");
        assert_eq!(payload.registry_name, registry);
        frozen.push(payload);
    }
    let completed = FrozenRegistrySyncCompletedPayload.to_custom_payload();
    assert_eq!(client.read_custom(), completed);
    client.send_custom(&completed);

    client.send(&SelectKnownPacksC2S {
        packs: known_packs.packs,
    });
    for _ in 0..11 {
        let _: RegistryDataS2C = client.read_typed();
    }
    let _: UpdateTagsS2C = client.read_typed();
    let _: FinishConfiguration = client.read_typed();
    client.send(&AcknowledgeFinishConfiguration);
    let _: VanillaPlayLoginS2C = client.read_typed();
    let _: SetDefaultSpawnPositionS2C = client.read_typed();
    let _: SetHeldItemS2C = client.read_typed();
    let _: GameEventS2C = client.read_typed();
    let _: SetCenterChunk = client.read_typed();
    let _: ChunkBatchStartS2C = client.read_typed();
    for _ in 0..chunk_count {
        let _: ChunkDataPacket = client.read_typed();
    }
    let _: ChunkBatchFinishedS2C = client.read_typed();
    let _: SynchronizePlayerPosition = client.read_typed();
    let _: PlayKeepAliveS2C = client.read_typed();
    let joined: SystemChatMessageS2C = client.read_typed();
    assert!(
        String::from_utf8_lossy(&joined.content_nbt).contains("joined the game"),
        "expected join chat"
    );

    // Locally discovered vanilla base jars add one final recipe packet to the join.
    if server.content_registry().is_some() {
        let _: UpdateRecipes1211S2C = client.read_next();
    }
    (client, setup, frozen)
}

#[test]
fn live_modded_client_offer_alone_cannot_unlock_registered_item() {
    let temp = temp_dir("modded-unsubscribed");
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        live_tick_interval_ms: Some(15),
        mod_jars: vec![jar_file(&temp.0, "fluxmod.jar", &fluxmod_energy_node_jar())],
        ..VanillaSessionConfig::default()
    })
    .expect("start server without the optional Play channel");
    let (mut client, setup, frozen) = join_energy_node_server(&server);
    assert!(!setup.offers(ConnectionProtocol::Play, "fluxmod:sync"));
    assert!(frozen.is_empty(), "unnegotiated namespace leaked into sync");

    client.send(&ChatCommandC2S {
        command: "give fluxmod:energy_node 2".to_owned(),
    });
    // read_typed would silently skip a slot update before the error.
    let chat: SystemChatMessageS2C = client.read_next();
    let message = String::from_utf8_lossy(&chat.content_nbt);
    assert!(
        message.contains("invalid item 'fluxmod:energy_node'"),
        "{message}"
    );

    // The rejected give must leave the first slot free and the connection usable.
    client.send(&ChatCommandC2S {
        command: "give minecraft:stone 1".to_owned(),
    });
    let slot: ContainerSetSlotS2C = client.read_next();
    assert_eq!((slot.slot, slot.item_count, slot.item_id), (36, 1, Some(1)));
    let reply: SystemChatMessageS2C = client.read_next();
    assert!(String::from_utf8_lossy(&reply.content_nbt).contains("gave 1xminecraft:stone"));
    client.disconnect();
    server.shutdown();
}

#[test]
fn live_modded_give_place_native_tick_and_break_e2e() {
    let temp = temp_dir("modded-place-tick-break");
    let jar_path = jar_file(&temp.0, "fluxmod.jar", &fluxmod_energy_node_jar());

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        live_tick_interval_ms: Some(15),
        mod_jars: vec![jar_path],
        mod_payloads: vec![(ConnectionProtocol::Play, energy_node_channel())],
        ..VanillaSessionConfig::default()
    })
    .expect("start server with fluxmod jar");

    let (mut client, setup, frozen) = join_energy_node_server(&server);
    assert!(setup.offers(ConnectionProtocol::Play, "fluxmod:sync"));
    let frozen_id = |registry: &str| {
        frozen
            .iter()
            .find(|payload| payload.registry_name == registry)
            .and_then(|payload| {
                payload
                    .ids
                    .iter()
                    .find(|(_, name)| name == "fluxmod:energy_node")
            })
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("fluxmod:energy_node missing from {registry}"))
    };
    // One addition after each 1.21.1 vanilla registry. The block ID is distinct
    // from the baked state ID used for placement below.
    let expected_item_id = frozen_id("minecraft:item");
    assert_eq!(expected_item_id, 1_333);
    assert_eq!(frozen_id("minecraft:block"), 1_060);

    // 1. `/give fluxmod:energy_node 2` delivers the exact frozen-registry item id to hotbar slot 36.
    client.send(&ChatCommandC2S {
        command: "give fluxmod:energy_node 2".to_owned(),
    });
    let slot_pkt: ContainerSetSlotS2C = client.read_next();
    assert_eq!(slot_pkt.slot, 36);
    assert_eq!(slot_pkt.item_count, 2);
    assert_eq!(
        slot_pkt.item_id,
        Some(expected_item_id),
        "slot sync must carry exact FrozenRegistryPayload item id"
    );
    let give_reply: SystemChatMessageS2C = client.read_next();
    let give_text = String::from_utf8_lossy(&give_reply.content_nbt);
    assert!(
        give_text.contains("gave 2xfluxmod:energy_node"),
        "unexpected /give reply: {give_text}"
    );

    // 2. Place the held modded block via UseItemOnC2S (face=1 offsets y+1 -> (5, 65, 5))
    //    -> broadcasts modded block state id and attaches live Cranelift-compiled `fluxmod/EnergyNode`.
    let clicked_pos = WireBlockPos { x: 5, y: 64, z: 5 };
    let placed_pos = WireBlockPos { x: 5, y: 65, z: 5 };
    client.send(&UseItemOnC2S {
        hand: 0,
        location: clicked_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 11,
    });
    let ack: AcknowledgeBlockChangeS2C = client.read_next();
    assert_eq!(ack.sequence, 11);
    let update: BlockUpdate = client.read_next();
    assert_eq!(update.pos, placed_pos);
    // This single-state block is the only addition to the vanilla state table.
    assert_eq!(update.block_state_id, 26_684);
    assert_eq!(server.block_state(placed_pos), Some(update.block_state_id));
    let after_place_slot: ContainerSetSlotS2C = client.read_next();
    assert_eq!(after_place_slot.slot, 36);
    assert_eq!(after_place_slot.item_count, 1);
    assert_eq!(after_place_slot.item_id, Some(expected_item_id));

    // 3. Wait for live Cranelift-native ticking on the placed modded block entity.
    let be_pos = BlockPos::new(5, 65, 5);
    wait_until("placed modded BE ticks >= 4 natively", || {
        server
            .with_mod_be_ticker(|ticker| {
                ticker
                    .active_instance_field_i32(be_pos, "ticks")
                    .unwrap_or(0)
                    >= 4
            })
            .unwrap_or(false)
    });
    let mods_reply = client.send_command("mods");
    let active_before_break = parse_u64_field(&mods_reply, "active=").expect("active=");
    let native_compiled =
        parse_u64_field(&mods_reply, "native_compiled=").expect("native_compiled=");
    let native_hits = parse_u64_field(&mods_reply, "native_hits=").expect("native_hits=");
    assert_eq!(active_before_break, 1, "/mods reply: {mods_reply}");
    assert!(native_compiled >= 1, "/mods reply: {mods_reply}");
    assert!(native_hits >= 4, "/mods reply: {mods_reply}");

    // 4. Break the placed modded block -> active BE detaches cleanly.
    client.send(&PlayerActionC2S {
        status: 2,
        location: placed_pos,
        face: 1,
        sequence: 12,
    });
    let break_ack: AcknowledgeBlockChangeS2C = client.read_next();
    assert_eq!(break_ack.sequence, 12);
    let break_update: BlockUpdate = client.read_next();
    assert_eq!(break_update.pos, placed_pos);
    assert_eq!(break_update.block_state_id, 0);
    assert_eq!(server.block_state(placed_pos), Some(0));
    assert_eq!(
        server.mod_be_stats().active_instances,
        0,
        "breaking a placed modded block must detach its live BE ticker"
    );

    // 5. `/setblock` places a negotiated modded block with exact state id and attaches live BE.
    client.send(&ChatCommandC2S {
        command: "setblock 4 65 4 fluxmod:energy_node".to_owned(),
    });
    // A survival drop spawn can follow the break. Its entity type and loot
    // are separate from the block removal and ticker lifecycle checked here.
    let set_update: BlockUpdate = client.read_typed();
    assert_eq!(set_update.pos, WireBlockPos::new(4, 65, 4));
    assert_eq!(set_update.block_state_id, update.block_state_id);
    assert_eq!(
        server.block_state(set_update.pos),
        Some(set_update.block_state_id)
    );
    let set_chat: SystemChatMessageS2C = client.read_next();
    let set_reply = String::from_utf8_lossy(&set_chat.content_nbt);
    assert!(
        set_reply.contains("placed fluxmod:energy_node"),
        "unexpected /setblock reply: {set_reply}"
    );
    assert_eq!(
        server.mod_be_stats().active_instances,
        1,
        "/setblock on modded block must attach live BE ticker"
    );

    client.disconnect();
    server.shutdown();
}

#[test]
fn real_pipe_mod_materializes_exact_256_block_states_and_default_offsets() {
    use mchyper_jvmrt::mc_thunks::ModdedBlockStateLayout;
    use mchyper_server::pack_data_sync::BlockStateProtocolTable;
    use std::collections::{BTreeMap, BTreeSet, HashMap};

    // Synthetic unit proof of Minecraft's alphabetical StateDefinition Cartesian product:
    // properties { "a": ["true","false"], "b": ["north","east","south","west"] } -> 8 states.
    // default { "a": "false" (1), "b": "south" (2) } -> 1 * 4 + 2 = 6.
    let mut props = BTreeMap::new();
    props.insert("a".to_owned(), vec!["true".to_owned(), "false".to_owned()]);
    props.insert(
        "b".to_owned(),
        vec![
            "north".to_owned(),
            "east".to_owned(),
            "south".to_owned(),
            "west".to_owned(),
        ],
    );
    let mut defaults = HashMap::new();
    defaults.insert("a".to_owned(), "false".to_owned());
    defaults.insert("b".to_owned(), "south".to_owned());
    let layout = ModdedBlockStateLayout::from_properties(&props, &defaults);
    assert_eq!(layout.state_count, 8);
    assert_eq!(layout.default_offset, 6);

    let mut captured = BTreeMap::new();
    captured.insert(
        "minecraft:block".to_owned(),
        vec!["demo:first".to_owned(), "demo:second".to_owned()],
    );
    let mut layouts = BTreeMap::new();
    layouts.insert("demo:first".to_owned(), layout);
    let namespaces: BTreeSet<String> = ["demo".to_owned()].into_iter().collect();
    let table = BlockStateProtocolTable::for_captured(&captured, &namespaces, &layouts);
    assert_eq!(table.lookup_modded_range("demo:first"), Some((26_684, 8)));
    assert_eq!(table.lookup_modded_default("demo:first"), Some(26_684 + 6));
    assert_eq!(table.lookup_modded_range("demo:second"), Some((26_692, 1)));
    assert_eq!(table.lookup_modded_default("demo:second"), Some(26_692));

    // Real unmodified mod jar proof when ATM10 pack is present on host.
    let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) else {
        return;
    };
    let mods_dir = PathBuf::from(home).join(".mmt/packs/atm10-8.7/server/mods");
    let jar_path = mods_dir.join("pipez-neoforge-1.21.1-1.2.31.jar");
    if !jar_path.is_file() {
        eprintln!("skipping real block-state materialization proof: {} absent", jar_path.display());
        return;
    }
    let mut ticker = ModBeTicker::new();
    let pack_root = mods_dir.parent().expect("pack root");
    let mut extra_dirs = Vec::new();
    for base_jar in mchyper_mmt::content_registry::discover_vanilla_base_jars(Some(pack_root), &[]) {
        if let Some(parent) = base_jar.parent() {
            let parent_buf = parent.to_path_buf();
            if !extra_dirs.contains(&parent_buf) {
                extra_dirs.push(parent_buf);
            }
        }
    }
    for lib_dir in mchyper_jvmrt::platform_loader::discover_loader_libraries_dirs() {
        if !extra_dirs.contains(&lib_dir) {
            extra_dirs.push(lib_dir);
        }
    }
    if let Some(jmods) = mchyper_jvmrt::platform_loader::discover_jmods_dir()
        && !extra_dirs.contains(&jmods)
    {
        extra_dirs.push(jmods);
    }
    let lib_dirs = mchyper_jvmrt::platform_loader::discover_pack_class_dirs(pack_root, &extra_dirs);
    let dir_refs: Vec<&Path> = lib_dirs.iter().map(PathBuf::as_path).collect();
    let index = std::sync::Arc::new(mchyper_jvmrt::platform_loader::PlatformClassIndex::from_dirs(
        &dir_refs,
    ));
    ticker.set_platform_index(index).unwrap();
    ticker.load_mod_jar_path(&jar_path).expect("load real pipez jar");
    let elevator_jar = mods_dir.join("elevatorid-neoforge-1.21.1-1.11.4.jar");
    if elevator_jar.is_file() {
        ticker
            .load_mod_jar_path(&elevator_jar)
            .expect("load real elevatorid jar");
    }
    let fs_jar = mods_dir.join("functionalstorage-1.21.1-1.5.8.jar");
    if fs_jar.is_file() {
        ticker
            .load_mod_jar_path(&fs_jar)
            .expect("load real functionalstorage jar");
    }
    let if_jar = mods_dir.join("ironfurnaces-neoforge-1.21.1-4.3.2.jar");
    if if_jar.is_file() {
        ticker
            .load_mod_jar_path(&if_jar)
            .expect("load real ironfurnaces jar");
    }
    let tm_jar = mods_dir.join("torchmaster-neoforge-1.21.1-21.1.13.jar");
    if tm_jar.is_file() {
        ticker
            .load_mod_jar_path(&tm_jar)
            .expect("load real torchmaster jar");
    }
    let mgu_jar = mods_dir.join("mob_grinding_utils-1.1.10+mc1.21.1.jar");
    if mgu_jar.is_file() {
        ticker
            .load_mod_jar_path(&mgu_jar)
            .expect("load real mob_grinding_utils jar");
    }
    let ds_jar = mods_dir.join("DimStorage-1.21.1-9.1.1.jar");
    if ds_jar.is_file() {
        ticker
            .load_mod_jar_path(&ds_jar)
            .expect("load real DimStorage jar");
    }
    let receipt = ticker.run_loaded_mod_initializers();
    let states = ticker.registered_block_states();
    let captured_blocks = ticker
        .registered_mod_entries_by_registry()
        .get("minecraft:block")
        .cloned()
        .unwrap_or_default();
    eprintln!(
        "real pipez+elevator block-state materialization: clinits={}/{} entries={} blocks={} materialized_blocks={:?}",
        receipt.clinits_succeeded,
        receipt.clinits_attempted,
        receipt.registered_mod_entries,
        captured_blocks.len(),
        states
    );
    for block in [
        "pipez:energy_pipe",
        "pipez:fluid_pipe",
        "pipez:gas_pipe",
        "pipez:item_pipe",
        "pipez:universal_pipe",
    ] {
        let got = states
            .get(block)
            .unwrap_or_else(|| panic!("missing materialized layout for {block}: {states:?}"));
        assert_eq!(
            got.state_count, 256,
            "{block} has 8 BooleanProperties -> 256 states, got {got:?}"
        );
        assert_eq!(
            got.default_offset, 255,
            "{block} defaults all 8 BooleanProperties to false -> offset 255, got {got:?}"
        );
    }
    if elevator_jar.is_file() {
        for color in [
            "black", "blue", "brown", "cyan", "gray", "green", "light_blue", "light_gray",
            "lime", "magenta", "orange", "pink", "purple", "red", "white", "yellow",
        ] {
            let block = format!("elevatorid:elevator_{color}");
            let got = states
                .get(&block)
                .unwrap_or_else(|| panic!("missing materialized layout for {block}: {states:?}"));
            assert_eq!(
                got.state_count, 16,
                "{block} has directional(2) * facing(4) * show_arrow(2) -> 16 states, got {got:?}"
            );
            assert_eq!(
                got.default_offset, 8,
                "{block} defaults (directional=false, facing=north, show_arrow=true) -> offset 8, got {got:?}"
            );
        }
    }
    if fs_jar.is_file() {
        let fs_blocks = captured_blocks
            .iter()
            .filter(|b| b.starts_with("functionalstorage:"))
            .count();
        assert!(
            fs_blocks >= 48,
            "@Mod(\"functionalstorage\") constructor must register >= 48 wooden/controller drawer blocks, got {fs_blocks}"
        );
        let fs_materialized: Vec<(&String, &ModdedBlockStateLayout)> = states
            .iter()
            .filter(|(k, _)| k.starts_with("functionalstorage:"))
            .collect();
        assert!(
            fs_materialized.len() >= 48,
            "functionalstorage must materialize >= 48 real drawer/controller blocks, got {}: {fs_materialized:?}",
            fs_materialized.len()
        );
        for drawer in [
            "functionalstorage:oak_1",
            "functionalstorage:acacia_1",
            "functionalstorage:compacting_drawer",
            "functionalstorage:storage_controller",
        ] {
            let got = states
                .get(drawer)
                .unwrap_or_else(|| panic!("missing materialized layout for {drawer}: {states:?}"));
            assert!(
                got.state_count >= 4 && got.default_offset < got.state_count,
                "{drawer} must materialize real multi-property state space, got {got:?}"
            );
        }
        let armory = states
            .get("functionalstorage:armory_cabinet")
            .unwrap_or_else(|| {
                panic!("missing materialized layout for functionalstorage:armory_cabinet: {states:?}")
            });
        assert_eq!(armory.state_count, 4, "armory_cabinet has 4 horizontal facings: {armory:?}");
        assert_eq!(armory.default_offset, 0, "armory_cabinet defaults facing=north: {armory:?}");
    }
    if if_jar.is_file() {
        let if_materialized: Vec<(&String, &ModdedBlockStateLayout)> = states
            .iter()
            .filter(|(k, _)| k.starts_with("ironfurnaces:"))
            .collect();
        assert!(
            if_materialized.len() >= 14,
            "ironfurnaces must materialize >= 14 real furnace blocks, got {}: {if_materialized:?}",
            if_materialized.len()
        );
        for furnace in [
            "ironfurnaces:iron_furnace",
            "ironfurnaces:gold_furnace",
            "ironfurnaces:diamond_furnace",
            "ironfurnaces:copper_furnace",
        ] {
            let got = states
                .get(furnace)
                .unwrap_or_else(|| panic!("missing materialized layout for {furnace}: {states:?}"));
            assert!(
                got.state_count >= 8 && got.default_offset < got.state_count,
                "{furnace} must materialize real multi-property state space, got {got:?}"
            );
        }
    }
    if tm_jar.is_file() {
        let tm_materialized: Vec<(&String, &ModdedBlockStateLayout)> = states
            .iter()
            .filter(|(k, _)| k.starts_with("torchmaster:"))
            .collect();
        assert!(
            tm_materialized.len() >= 4,
            "torchmaster must materialize >= 4 real blocks via ServiceLoader + @Mod init, got {}: {tm_materialized:?}",
            tm_materialized.len()
        );
        for tm_block in [
            "torchmaster:megatorch",
            "torchmaster:dreadlamp",
            "torchmaster:feral_flare_lantern",
        ] {
            assert!(
                states.contains_key(tm_block),
                "missing materialized layout for {tm_block}: {tm_materialized:?}"
            );
        }
    }
    if mgu_jar.is_file() {
        let mgu_materialized: Vec<(&String, &ModdedBlockStateLayout)> = states
            .iter()
            .filter(|(k, _)| k.starts_with("mob_grinding_utils:"))
            .collect();
        assert!(
            mgu_materialized.len() >= 20,
            "mob_grinding_utils must materialize >= 20 real blocks via @Mod-first init, got {}: {mgu_materialized:?}",
            mgu_materialized.len()
        );
        assert!(
            states.contains_key("mob_grinding_utils:absorption_hopper"),
            "missing mob_grinding_utils:absorption_hopper"
        );
    }
    if ds_jar.is_file() {
        for ds_block in [
            "dimstorage:dimensional_chest",
            "dimstorage:dimensional_tank",
        ] {
            assert!(
                states.contains_key(ds_block),
                "missing materialized layout for {ds_block}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// BlockEntity level binding (named-jar `level` field semantics).
//
// `mod/LevelBe` extends the named Minecraft `BlockEntity` and its
// `tick(Level, BlockPos, BlockState)` mirrors SecurityCraft's
// `LinkableBlockEntity.tick` guard: return immediately unless
// `hasLevel()` (and `getLevel() != null`), otherwise increment `count`.
// A detached receiver therefore ticks "successfully" while doing no
// work; only a level-bound receiver mutates state. That distinction is
// the whole point of the binding: counting successes alone would hide
// the original all-null `getLevel()` failure.
// ---------------------------------------------------------------------------

const BLOCK_ENTITY_OWNER: &str = "net/minecraft/world/level/block/entity/BlockEntity";
const LEVEL_DESC: &str = "Lnet/minecraft/world/level/Level;";
const BE_TICK_DESC: &str = "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)V";
const BE_TYPE_DESC: &str = "Lnet/minecraft/world/level/block/entity/BlockEntityType;";
const BLOCK_POS_DESC: &str = "Lnet/minecraft/core/BlockPos;";
const BLOCK_STATE_DESC: &str = "Lnet/minecraft/world/level/block/state/BlockState;";

/// `mod/LevelBe extends BlockEntity`, field `int count`, no-arg ctor
/// delegating to the named-jar 3-arg `BlockEntity.<init>(type,pos,state)`
/// with nulls, and a guarded instance tick.
fn level_be_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let count_field = cp.fieldref("mod/LevelBe", "count", "I");
    let super_init = cp.methodref(
        BLOCK_ENTITY_OWNER,
        "<init>",
        &format!("({BE_TYPE_DESC}{BLOCK_POS_DESC}{BLOCK_STATE_DESC})V"),
    );
    let has_level = cp.methodref(BLOCK_ENTITY_OWNER, "hasLevel", "()Z");
    let get_level = cp.methodref(BLOCK_ENTITY_OWNER, "getLevel", &format!("(){LEVEL_DESC}"));

    let init_code = cat(&[
        vec![0x2A, 0x01, 0x01, 0x01], // aload_0; aconst_null x3
        vec![0xB7],
        u2(super_init), // invokespecial BlockEntity.<init>
        vec![0xB1],
    ]);
    // if (!hasLevel()) return; if (getLevel() == null) return; count++;
    let tick_code = cat(&[
        vec![0x2A], // 0: aload_0
        vec![0xB6],
        u2(has_level),          // 1: invokevirtual hasLevel()Z
        vec![0x9A, 0x00, 0x04], // 4: ifne +4 -> 8
        vec![0xB1],             // 7: return
        vec![0x2A],             // 8: aload_0
        vec![0xB6],
        u2(get_level),          // 9: invokevirtual getLevel()
        vec![0xC7, 0x00, 0x04], // 12: ifnonnull +4 -> 16
        vec![0xB1],             // 15: return
        vec![0x2A, 0x59, 0xB4],
        u2(count_field),  // 16: aload_0 dup getfield count
        vec![0x04, 0x60], // iconst_1 iadd
        vec![0xB5],
        u2(count_field), // putfield count
        vec![0xB1],
    ]);
    build_class(
        &mut cp,
        "mod/LevelBe",
        BLOCK_ENTITY_OWNER,
        vec![FieldSpec {
            access: 0x0002,
            name: "count",
            descriptor: "I",
        }],
        vec![
            MethodSpec {
                access: 0x0001,
                name: "<init>",
                descriptor: "()V",
                max_stack: 4,
                max_locals: 1,
                code: init_code,
            },
            MethodSpec {
                access: 0x0001,
                name: "tick",
                descriptor: BE_TICK_DESC,
                max_stack: 3,
                max_locals: 4,
                code: tick_code,
            },
        ],
    )
}

/// `mod/StaticLevelTicker.tick(Level, BlockPos, BlockState, LevelBe)`:
/// the 1.21.1 static ticker shape; increments the BE parameter's
/// `count` only when the BE parameter `hasLevel()`.
fn static_level_ticker_class_bytes() -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let has_level = cp.methodref(BLOCK_ENTITY_OWNER, "hasLevel", "()Z");
    let count_field = cp.fieldref("mod/LevelBe", "count", "I");
    let tick_code = cat(&[
        vec![0x2D], // 0: aload_3 (LevelBe param)
        vec![0xB6],
        u2(has_level),          // 1: invokevirtual hasLevel()Z
        vec![0x9A, 0x00, 0x04], // 4: ifne +4 -> 8
        vec![0xB1],             // 7: return
        vec![0x2D, 0x59, 0xB4],
        u2(count_field),  // 8: aload_3 dup getfield count
        vec![0x04, 0x60], // iconst_1 iadd
        vec![0xB5],
        u2(count_field), // putfield count
        vec![0xB1],
    ]);
    build_class(
        &mut cp,
        "mod/StaticLevelTicker",
        "java/lang/Object",
        Vec::new(),
        vec![MethodSpec {
            access: 0x0009,
            name: "tick",
            descriptor: "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;Lmod/LevelBe;)V",
            max_stack: 3,
            max_locals: 4,
            code: tick_code,
        }],
    )
}

fn level_binding_jar() -> Vec<u8> {
    let be = level_be_class_bytes();
    let ticker = static_level_ticker_class_bytes();
    build_stored_jar(&[
        ("mod/LevelBe.class", &be),
        ("mod/StaticLevelTicker.class", &ticker),
    ])
}

#[test]
fn level_bound_receivers_tick_and_detached_receivers_do_no_work() {
    mchyper_jvmrt::classloader::parse_jvm_class(&level_be_class_bytes())
        .expect("LevelBe class parses");
    mchyper_jvmrt::classloader::parse_jvm_class(&static_level_ticker_class_bytes())
        .expect("StaticLevelTicker class parses");
    let jar = level_binding_jar();

    // --- Attached instance receiver: registration binds the level. ---
    let mut ticker = ModBeTicker::new();
    let receipt = ticker
        .load_mod_jar_bytes(&jar)
        .expect("load level-binding jar");
    assert_eq!(receipt.loaded_classes, 2);
    assert!(receipt.discovered_targets.iter().any(|t| {
        t.class_name == "mod/LevelBe"
            && t.method_name == "tick"
            && t.descriptor == BE_TICK_DESC
            && !t.is_static
    }));
    assert!(
        receipt
            .discovered_targets
            .iter()
            .any(|t| { t.class_name == "mod/StaticLevelTicker" && t.is_static })
    );

    let pos = BlockPos::new(11, 64, 11);
    ticker
        .register_live_instance(pos, "mod/LevelBe", "tick", BE_TICK_DESC)
        .expect("register attached LevelBe");
    assert_eq!(
        ticker.active_has_level(pos),
        Some(true),
        "registration must bind a level"
    );
    assert!(ticker.peek_tick_level_handle().is_some());
    for tick in 1..=3_u64 {
        let summary = ticker.tick_all(tick);
        assert_eq!(summary.succeeded, 1, "attached tick {tick}: {summary:?}");
        assert_eq!(summary.failed, 0);
    }
    assert_eq!(ticker.active_instance_field_i32(pos, "count"), Some(3));

    // --- Detach control: same receiver, unbound -> guard returns. ---
    // Ticks still "succeed" (the guard is a plain return), so the field
    // count is the discriminating evidence, not the success counter.
    assert!(ticker.detach_active_level(pos));
    assert_eq!(ticker.active_has_level(pos), Some(false));
    for tick in 4..=5_u64 {
        let summary = ticker.tick_all(tick);
        assert_eq!(
            summary.succeeded, 1,
            "detached guard tick {tick} returns cleanly"
        );
    }
    assert_eq!(
        ticker.active_instance_field_i32(pos, "count"),
        Some(3),
        "detached ticks must not mutate state"
    );

    // --- Rebind control: binding again resumes real work. ---
    ticker.bind_active_level(pos).expect("rebind level");
    assert_eq!(ticker.active_has_level(pos), Some(true));
    let summary = ticker.tick_all(6);
    assert_eq!(summary.succeeded, 1);
    assert_eq!(ticker.active_instance_field_i32(pos, "count"), Some(4));

    // Removal detaches the receiver.
    assert!(ticker.active_handle(pos).is_some());
    assert!(ticker.remove_live_instance(pos));
    assert_eq!(ticker.active_has_level(pos), None);

    // --- Attached static receiver: the BE parameter is bound too. ---
    let static_pos = BlockPos::new(12, 64, 12);
    ticker
        .register_live_instance(
            static_pos,
            "mod/StaticLevelTicker",
            "tick",
            "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;Lmod/LevelBe;)V",
        )
        .expect("register static level ticker");
    assert_eq!(ticker.active_has_level(static_pos), Some(true));
    let be_handle = ticker
        .active_handle(static_pos)
        .expect("static BE parameter instance");
    let count_slot = mchyper_jvmrt::classloader::parse_jvm_class(&level_be_class_bytes())
        .expect("LevelBe parses")
        .instance_field_slots["count"];
    for tick in 7..=9_u64 {
        let summary = ticker.tick_all(tick);
        assert_eq!(summary.succeeded, 1, "static tick {tick}: {summary:?}");
        assert_eq!(summary.failed, 0);
    }
    assert_eq!(
        ticker
            .read_runtime_state()
            .heap
            .get_field(be_handle, count_slot),
        Ok(mchyper_jvmrt::heap::JValue::I32(3)),
        "static BE parameter must tick through its bound level"
    );
    assert!(ticker.detach_active_level(static_pos));
    assert_eq!(ticker.active_has_level(static_pos), Some(false));
    let summary = ticker.tick_all(10);
    assert_eq!(summary.succeeded, 1);
    assert_eq!(
        ticker
            .read_runtime_state()
            .heap
            .get_field(be_handle, count_slot),
        Ok(mchyper_jvmrt::heap::JValue::I32(3)),
        "detached static BE parameter must not tick"
    );

    // --- Never-registered control: a fresh detached instance loaded
    // directly (no ticker, no binding) runs the same guarded tick and
    // does no work, proving the guard - not the ticker - gates it. ---
    let mut loader = mchyper_jvmrt::classloader::ModClassLoader::new();
    mchyper_jvmrt::mod_shims::register_default_mod_shims(&mut loader);
    let mut rt = mchyper_jvmrt::mc_thunks::McRuntime::new();
    for (_name, bytes) in mchyper_ir::classfile::extract_jar_classes(&jar).expect("extract jar") {
        loader
            .define_class_bytes(&bytes)
            .expect("define LevelBe jar class");
    }
    let detached = loader
        .new_instance("mod/LevelBe", &mut rt)
        .expect("allocate detached LevelBe");
    loader
        .invoke_virtual(detached, "<init>", "()V", &[], &mut rt)
        .expect("construct detached LevelBe");
    loader
        .invoke_virtual(
            detached,
            "tick",
            BE_TICK_DESC,
            &[
                mchyper_jvmrt::heap::JValue::Null,
                mchyper_jvmrt::heap::JValue::Null,
                mchyper_jvmrt::heap::JValue::Null,
            ],
            &mut rt,
        )
        .expect("detached tick executes its guard and returns");
    assert_eq!(
        rt.heap.get_field(detached, count_slot),
        Ok(mchyper_jvmrt::heap::JValue::I32(0)),
        "never-bound receiver must do no tick work"
    );

    // Interpreter static control: a probe-bound BE parameter ticks
    // through the static shape without the ticker's native executor.
    let mut loader2 = mchyper_jvmrt::classloader::ModClassLoader::new();
    let (_count, probe2) =
        mchyper_jvmrt::mod_shims::register_default_mod_shims_with_probe(&mut loader2);
    let mut rt2 = mchyper_jvmrt::mc_thunks::McRuntime::new();
    for (_name, bytes) in mchyper_ir::classfile::extract_jar_classes(&jar).expect("extract jar") {
        loader2
            .define_class_bytes(&bytes)
            .expect("define jar class");
    }
    let be2 = loader2
        .new_instance("mod/LevelBe", &mut rt2)
        .expect("allocate static BE param");
    loader2
        .invoke_virtual(be2, "<init>", "()V", &[], &mut rt2)
        .expect("construct BE param");
    let level2 = rt2.heap.alloc_instance(mchyper_jvmrt::heap::CLASS_LEVEL, 0);
    mchyper_jvmrt::mod_shims::block_entity_level::bind_live(
        &loader2,
        &probe2,
        &mut rt2,
        be2,
        Some(level2),
    );
    loader2
        .invoke_static(
            "mod/StaticLevelTicker",
            "tick",
            "(Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;Lmod/LevelBe;)V",
            &[
                mchyper_jvmrt::heap::JValue::Ref(level2),
                mchyper_jvmrt::heap::JValue::Null,
                mchyper_jvmrt::heap::JValue::Null,
                mchyper_jvmrt::heap::JValue::Ref(be2),
            ],
            &mut rt2,
        )
        .expect("direct static tick");
    assert_eq!(
        rt2.heap.get_field(be2, count_slot),
        Ok(mchyper_jvmrt::heap::JValue::I32(1)),
        "interpreter static tick must increment the bound BE parameter"
    );
}

/// Explicit real-jar check against the exact SecurityCraft and pinned
/// named Minecraft jars (inputs/declarations digests recorded by the
/// constructor run). Ignored by default; run explicitly:
///
/// ```text
/// MCHYPER_REAL_SECURITYCRAFT_JAR=... MCHYPER_REAL_MINECRAFT_NAMED_JAR=... \
///   cargo test -p mchyper-server --test live_mod_be_tick_e2e \
///   real_securitycraft_linkable_tick_binds_level -- --ignored --nocapture
/// ```
///
/// Missing jars or zero successful ticks are failures, never skips:
/// this test cannot report 0/N as proof.
#[test]
#[ignore = "explicit real-jar check: set MCHYPER_REAL_SECURITYCRAFT_JAR and MCHYPER_REAL_MINECRAFT_NAMED_JAR"]
fn real_securitycraft_linkable_tick_binds_level() {
    let sc_jar = PathBuf::from(std::env::var_os("MCHYPER_REAL_SECURITYCRAFT_JAR")
        .expect("set MCHYPER_REAL_SECURITYCRAFT_JAR to the pinned jar"));
    let named_jar = PathBuf::from(std::env::var_os("MCHYPER_REAL_MINECRAFT_NAMED_JAR")
        .expect("set MCHYPER_REAL_MINECRAFT_NAMED_JAR to the pinned jar"));
    let named_bytes = std::fs::read(named_jar).expect("read named jar");
    let sc_bytes = std::fs::read(sc_jar).expect("read mod jar");
    assert_eq!(mchyper_mmt::sha256_hex(&named_bytes),
        "9bd927a24ab62f15caa9caa6db13d98317169100dc12595637cf93b7f83e7b3e");
    assert_eq!(mchyper_mmt::sha256_hex(&sc_bytes),
        "75ac9e73c60caf58df7069f167dbacc00a640e1418207dff654f56a5fdb5f229");
    let named_classes =
        mchyper_ir::classfile::extract_jar_classes(&named_bytes).expect("extract named jar");
    let block_entity = named_classes
        .iter()
        .find(|(name, _)| name == "net/minecraft/world/level/block/entity/BlockEntity.class")
        .expect("named jar contains BlockEntity.class");
    let parsed = mchyper_jvmrt::classloader::parse_jvm_class(&block_entity.1)
        .expect("parse named BlockEntity");
    for (name, desc) in [
        ("getLevel", "()Lnet/minecraft/world/level/Level;"),
        ("hasLevel", "()Z"),
        ("setLevel", "(Lnet/minecraft/world/level/Level;)V"),
    ] {
        assert!(
            parsed
                .methods
                .iter()
                .any(|m| m.name == name && m.descriptor == desc),
            "named BlockEntity must declare {name}{desc}; found: {:?}",
            parsed
                .methods
                .iter()
                .map(|m| format!("{}{}", m.name, m.descriptor))
                .collect::<Vec<_>>()
        );
    }

    // Live check against the exact SecurityCraft jar: its
    // `LinkableBlockEntity.tick` is discovered, registered receivers are
    // level-bound, and ticks must actually succeed (0/N is a failure).
    let mut ticker = ModBeTicker::new();
    let receipt = ticker
        .load_mod_jar_bytes(&sc_bytes)
        .expect("load real SecurityCraft jar");
    assert!(
        receipt.loaded_classes > 100,
        "SecurityCraft classes loaded: {}",
        receipt.loaded_classes
    );
    let linkable = "net/geforcemods/securitycraft/api/LinkableBlockEntity";
    assert!(
        receipt.discovered_targets.iter().any(|t| {
            t.class_name == linkable
                && t.method_name == "tick"
                && t.descriptor == BE_TICK_DESC
                && !t.is_static
        }),
        "SecurityCraft LinkableBlockEntity.tick{BE_TICK_DESC} target must be discovered; targets: {:?}",
        receipt
            .discovered_targets
            .iter()
            .map(|t| format!("{}.{}{}", t.class_name, t.method_name, t.descriptor))
            .collect::<Vec<_>>()
    );

    let pos = BlockPos::new(21, 64, 21);
    ticker
        .register_live_instance(pos, linkable, "tick", BE_TICK_DESC)
        .expect("register real LinkableBlockEntity receiver");
    assert_eq!(
        ticker.active_has_level(pos),
        Some(true),
        "registered real receiver must be level-bound before ticking"
    );
    let mut total_succeeded = 0_u64;
    for tick in 1..=3_u64 {
        let summary = ticker.tick_all(tick);
        assert_eq!(summary.invocations, 1);
        assert_eq!(
            summary.failed, 0,
            "real LinkableBlockEntity tick {tick} must not fail (last failure: {:?})",
            summary.last_failure
        );
        total_succeeded += summary.succeeded;
    }
    assert_eq!(total_succeeded, 3);
    println!(
        "real SecurityCraft LinkableBlockEntity: classes={} targets={} succeeded={total_succeeded}/3",
        receipt.loaded_classes,
        receipt.discovered_targets.len()
    );

    // Detached control on the same live receiver: unbinding flips
    // hasLevel without unregistering.
    assert!(ticker.detach_active_level(pos));
    assert_eq!(ticker.active_has_level(pos), Some(false));
    ticker.bind_active_level(pos).expect("rebind real receiver");
    assert_eq!(ticker.active_has_level(pos), Some(true));
}
