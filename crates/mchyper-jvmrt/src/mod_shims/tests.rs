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

fn call_str(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    owner: &str,
    name: &str,
    descriptor: &str,
    args: &[JValue],
) -> String {
    let value = call_shim(loader, rt, owner, name, descriptor, args);
    str_value(rt, value)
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
fn stock_tags_round_trip_through_registry_and_location_without_descriptor_fallback() {
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    let mut rt = McRuntime::new();
    let mut fields = std::collections::BTreeSet::new();
    let mut identities = std::collections::BTreeMap::new();
    let ty = "net/minecraft/tags/TagKey";
    let desc = "Lnet/minecraft/tags/TagKey;";
    let create = "(Lnet/minecraft/resources/ResourceKey;Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/tags/TagKey;";
    for row in include_str!("../tag_fields_1_21_1.tsv").lines() {
        let parts: Vec<_> = row.split('\t').collect();
        let &[owner, field, registry, id] = parts.as_slice() else { panic!("bad tag row") };
        assert!(fields.insert((owner, field)));
        let tag = loader.resolve_static_field_shim(owner, field, desc, &mut rt).unwrap();
        let key = call_shim(&mut loader, &mut rt, ty, "registry", "()Lnet/minecraft/resources/ResourceKey;", &[tag]).unwrap();
        let key_id = call_shim(&mut loader, &mut rt, "net/minecraft/resources/ResourceKey", "location", "()Lnet/minecraft/resources/ResourceLocation;", &[key]).unwrap();
        let location = call_shim(&mut loader, &mut rt, ty, "location", "()Lnet/minecraft/resources/ResourceLocation;", &[tag]).unwrap();
        for (value, expected) in [(location, id), (key_id, registry)] {
            let text = call_shim(&mut loader, &mut rt, "net/minecraft/resources/ResourceLocation", "toString", "()Ljava/lang/String;", &[value]);
            assert_eq!(str_value(&rt, text), expected);
        }
        assert_eq!(call_shim(&mut loader, &mut rt, ty, "create", create, &[key, location]), Some(tag));
        if let Some(previous) = identities.insert(tag.as_ref().unwrap().0, (registry, id)) {
            assert_eq!(previous, (registry, id));
        }
        assert!(loader.resolve_static_field_shim(owner, field, "Ljava/lang/Object;", &mut rt).is_none());
    }
    assert_eq!(fields.len(), 552);
    assert!(loader.resolve_static_field_shim("net/minecraft/tags/BlockTags", "NO_SUCH_TAG", desc, &mut rt).is_none());
    // This real loader field is c:nuggets/iron. Without a loader the
    // runtime cannot derive either the namespace or path from its name.
    assert!(loader.resolve_static_field_shim("net/neoforged/neoforge/common/Tags$Items", "NUGGETS_IRON", desc, &mut rt).is_none());
    let invalid = JValue::Ref(rt.heap.alloc_string("minecraft:block".to_owned()));
    assert!(loader.invoke_static(ty, "create", create, &[invalid, invalid], &mut rt).is_err());
}

#[test]
fn registry_fields_preserve_aliases_paths_and_lookup_identity() {
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    let mut rt = McRuntime::new();
    let mut keys = std::collections::BTreeMap::new();
    for row in include_str!("../registry_keys_1_21_1.tsv").lines() {
        let (name, _) = row.split_once('\t').unwrap();
        let key = loader.resolve_static_field_shim(
            "net/minecraft/core/registries/Registries", name,
            "Lnet/minecraft/resources/ResourceKey;", &mut rt,
        ).unwrap();
        assert!(keys.insert(name, key).is_none());
    }
    assert_eq!(keys["DIMENSION"], keys["LEVEL_STEM"]);
    assert_ne!(keys["BIOME"], keys["BIOME_SOURCE"]);
    let biome = call_shim(&mut loader, &mut rt, "net/minecraft/resources/ResourceKey",
        "location", "()Lnet/minecraft/resources/ResourceLocation;", &[keys["BIOME"]]).unwrap();
    let text = call_shim(&mut loader, &mut rt, "net/minecraft/resources/ResourceLocation",
        "toString", "()Ljava/lang/String;", &[biome]).unwrap();
    assert_eq!(str_value(&rt, Some(text)), "minecraft:worldgen/biome");
    let restored = call_shim(&mut loader, &mut rt, "net/minecraft/resources/ResourceKey",
        "createRegistryKey", "(Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/resources/ResourceKey;",
        &[biome]).unwrap();
    assert_eq!(restored, keys["BIOME"]);
    assert_eq!(loader.resolve_static_field_shim(
        "net/minecraft/core/registries/Registries", "UNDECLARED_REGISTRY",
        "Lnet/minecraft/resources/ResourceKey;", &mut rt,
    ), None);
}

#[test]
fn stock_root_and_creative_tab_keys_share_the_published_identities() {
    let mut loader = ModClassLoader::new();
    let (_, state) = register_default_mod_shims_with_state(&mut loader);
    let mut rt = McRuntime::new();
    let owner = "net/minecraft/core/registries/BuiltInRegistries";
    let root = loader.resolve_static_field_shim(owner, "WRITABLE_REGISTRY",
        "Lnet/minecraft/core/WritableRegistry;", &mut rt).unwrap();
    assert_eq!(Some(root), loader.resolve_static_field_shim(owner, "REGISTRY",
        "Lnet/minecraft/core/Registry;", &mut rt));
    for row in include_str!("../builtin_registries_1_21_1.tsv").lines() {
        let (field, rest) = row.split_once('\t').unwrap();
        let (desc, id) = rest.split_once('\t').unwrap();
        let value = loader.resolve_static_field_shim(owner, field, desc, &mut rt).unwrap();
        let st = lock(&state);
        let root = &st.registries[&root.as_ref().unwrap().0];
        if id == "minecraft:root" {
            assert!(!root.entries.contains_key(id));
        } else {
            assert_eq!(root.entries[id], value);
            assert_eq!(root.by_value[&value.as_ref().unwrap().0], id);
        }
    }
    for row in include_str!("../creative_tabs_1_21_1.tsv").lines() {
        let (field, rest) = row.split_once('\t').unwrap();
        let (desc, id) = rest.split_once('\t').unwrap();
        let key = loader.resolve_static_field_shim("net/minecraft/world/item/CreativeModeTabs",
            field, desc, &mut rt).unwrap();
        let (ns, path) = parse_location(id);
        let expected = alloc_resource_key(&mut rt, &mut lock(&state),
            "minecraft:creative_mode_tab".to_owned(), ns, path);
        assert_eq!(key, expected);
    }
}

#[test]
fn game_queries_require_the_provider_and_preserve_its_answer() {
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    let mut rt = McRuntime::new();
    let stack = "net/minecraft/world/item/ItemStack";
    let entities = "(Ljava/lang/Class;Lnet/minecraft/world/phys/AABB;)Ljava/util/List;";
    // The default table is consulted even before lazy platform loading.
    for (owner, name, desc) in [
        (stack, "hasFoil", "()Z"),
        (stack, "isEnchantable", "()Z"),
        ("net/minecraft/world/level/chunk/ChunkSource", "getChunkNow", "(II)Lnet/minecraft/world/level/chunk/LevelChunk;"),
        ("net/minecraft/world/level/Level", "getEntitiesOfClass", entities),
        ("net/minecraft/server/level/ServerLevel", "getEntitiesOfClass", entities),
    ] {
        assert!(!loader.registered_shim_keys().contains(&(owner.into(), name.into(), desc.into())));
        assert!(matches!(loader.new_instance(owner, &mut rt), Err(ClassLoadError::ClassNotFound(_))));
    }
    let mut cp = CpBuilder::new();
    let bytes = build_class(&mut cp, stack, "java/lang/Object", vec![], vec![
        MethodSpec { access: 1, name: "hasFoil", descriptor: "()Z", max_stack: 1,
            max_locals: 1, code: vec![0x04, 0xac] },
        MethodSpec { access: 1, name: "isEnchantable", descriptor: "()Z", max_stack: 1,
            max_locals: 1, code: vec![0x03, 0xac] },
    ], vec![]);
    loader.define_class_bytes(&bytes).unwrap();
    let handle = loader.new_instance(stack, &mut rt).unwrap();
    for (method, expected) in [("hasFoil", 1), ("isEnchantable", 0)] {
        assert_eq!(loader.invoke_virtual(handle, method, "()Z", &[], &mut rt).unwrap(),
            Some(JValue::I32(expected)));
    }
}

#[test]
fn immutable_table_copy_uses_the_loaded_iteration_direction_and_checks_pairs() {
    let mut loader = ModClassLoader::new();
    let mut rt = McRuntime::new();
    let owner = "java/util/ImmutableCollections$MapN";
    let statics = "java/util/ImmutableCollections";
    let bytes = build_class(&mut CpBuilder::new(), owner, "java/lang/Object", vec![
        FieldSpec { access: 0x10, name: "size", descriptor: "I" },
        FieldSpec { access: 0x10, name: "table", descriptor: "[Ljava/lang/Object;" },
    ], vec![], vec![]);
    loader.define_class_bytes(&bytes).unwrap();
    let map = loader.new_instance(owner, &mut rt).unwrap();
    let x = jstr(&mut rt, "x");
    let y = jstr(&mut rt, "y");
    let empty = JValue::Null;
    let table = alloc_object_array(&mut rt, &[x, y, y, x, empty, empty, empty, empty]);
    assert!(loader.set_instance_field_by_name(map, "table", table, &mut rt));
    assert!(loader.set_instance_field_by_name(map, "size", JValue::I32(2), &mut rt));
    loader.set_static(statics, "SALT32L", JValue::I64(1 << 31));
    loader.set_static(statics, "REVERSE", JValue::I32(1));
    assert_eq!(immutable_map_entries(&loader, &rt, map).unwrap(), [(x, y), (y, x)]);
    loader.set_static(statics, "REVERSE", JValue::I32(0));
    assert_eq!(immutable_map_entries(&loader, &rt, map).unwrap(), [(y, x), (x, y)]);
    rt.heap.set_field(table.as_ref().unwrap(), 1, JValue::Null).unwrap();
    assert!(immutable_map_entries(&loader, &rt, map).is_err());
}

#[test]
fn no_argument_loggers_use_the_java_caller_and_restore_the_frame() {
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    let mut rt = McRuntime::new();
    for (owner, expected) in [("demo/First", "demo.First"), ("demo/Second", "demo.Second")] {
        let mut cp = CpBuilder::new();
        let get = cp.methodref("org/apache/logging/log4j/LogManager", "getLogger",
            "()Lorg/apache/logging/log4j/Logger;");
        let name = cp.interface_methodref("org/apache/logging/log4j/Logger", "getName",
            "()Ljava/lang/String;");
        let bytes = build_class(&mut cp, owner, "java/lang/Object", vec![], vec![MethodSpec {
            access: 0x0009, name: "read", descriptor: "()Ljava/lang/String;",
            max_stack: 1, max_locals: 0,
            code: cat(&[ref_code(0xb8, get), iface_code(name, 1), vec![0xb0]]),
        }], vec![]);
        loader.define_class_bytes(&bytes).unwrap();
        let value = loader.invoke_static(owner, "read", "()Ljava/lang/String;", &[], &mut rt).unwrap().unwrap();
        assert_eq!(heap_string(&rt, value).as_deref(), Some(expected));
        assert_eq!(loader.caller_class(), None);
    }
}

#[test]
fn stock_block_fields_share_registry_order_and_reverse_lookup() {
    let mut loader = ModClassLoader::new();
    let (_, state) = register_default_mod_shims_with_state(&mut loader);
    let mut rt = McRuntime::new();
    let owner = "net/minecraft/world/level/block/Blocks";
    let registry = loader.resolve_static_field_shim("net/minecraft/core/registries/BuiltInRegistries",
        "BLOCK", "Lnet/minecraft/core/DefaultedRegistry;", &mut rt).unwrap().as_ref().unwrap();
    let mut handles = std::collections::HashSet::new();
    for (index, (field, descriptor, id, air)) in stock_blocks().enumerate() {
        let value = loader.resolve_static_field_shim(owner, field, descriptor, &mut rt).unwrap();
        let handle = value.as_ref().unwrap().0;
        assert!(handles.insert(handle));
        let st = lock(&state);
        let data = &st.registries[&registry.0];
        assert_eq!(data.order[index], id);
        assert_eq!(data.entries[id], value);
        assert_eq!(data.by_value[&handle], id);
        assert_eq!(st.blocks_air[&handle], air);
    }
    assert_eq!(handles.len(), 1060);
    assert_eq!(loader.resolve_static_field_shim(owner, "WHEAT", "Ljava/lang/Object;", &mut rt), None);
    assert_eq!(loader.resolve_static_field_shim(owner, "UNDECLARED", "Lnet/minecraft/world/level/block/Block;", &mut rt), None);
    assert!(rt.registered_mod_entries.is_empty());
}

#[test]
fn stock_item_fields_are_distinct_and_stable() {
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    let mut rt = McRuntime::new();
    let mut item = |name| loader.resolve_static_field_shim(
        "net/minecraft/world/item/Items",
        name,
        "Lnet/minecraft/world/item/Item;",
        &mut rt,
    );
    let mut identities = std::collections::HashSet::new();
    for field in include_str!("../item_fields_1_21_1.txt").lines() {
        let value = item(field).unwrap();
        assert!(identities.insert(value.as_ref().unwrap().0), "{field}");
        assert_eq!(item(field), Some(value));
    }
    assert_ne!(item("BOOK"), item("ENCHANTED_BOOK"));
    assert_eq!(item("UNDECLARED_ITEM"), None);
}

#[test]
fn mapped_registry_retains_its_own_key_sync_and_entries() {
    let mut loader = ModClassLoader::new();
    let (_, state) = register_default_mod_shims_with_state(&mut loader);
    let mut rt = McRuntime::new();
    let mapped = "net/minecraft/core/MappedRegistry";
    let base = "net/neoforged/neoforge/registries/BaseMappedRegistry";
    let key = alloc_resource_key(&mut rt, &mut lock(&state),
        "minecraft:root".into(), "test".into(), "things".into());
    let first = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_REGISTRY, 0));
    let other = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_REGISTRY, 0));
    for receiver in [first, other] {
        call_shim(&mut loader, &mut rt, mapped, "<init>",
            "(Lnet/minecraft/resources/ResourceKey;Lcom/mojang/serialization/Lifecycle;Z)V",
            &[receiver, key, JValue::Null, JValue::I32(0)]);
    }
    call_shim(&mut loader, &mut rt, base, "setSync", "(Z)V", &[first, JValue::I32(1)]);
    let id = alloc_location(&mut rt, &mut lock(&state), "demo".into(), "entry".into());
    let value = jstr(&mut rt, "unique");
    let saved = call_shim(&mut loader, &mut rt, "net/minecraft/core/Registry", "register",
        "(Lnet/minecraft/core/Registry;Lnet/minecraft/resources/ResourceLocation;Ljava/lang/Object;)Ljava/lang/Object;",
        &[first, id, value]);
    assert_eq!(saved, Some(value));
    assert_eq!(rt.registry_writes, vec![("test:things".to_owned(), "demo:entry".to_owned())]);
    for (receiver, sync, expected) in [(first, 1, value), (other, 0, JValue::Null)] {
        assert_eq!(call_shim(&mut loader, &mut rt, base, "doesSync", "()Z", &[receiver]),
            Some(JValue::I32(sync)));
        assert_eq!(call_shim(&mut loader, &mut rt, base, "key",
            "()Lnet/minecraft/resources/ResourceKey;", &[receiver]), Some(key));
        assert_eq!(call_shim(&mut loader, &mut rt, mapped, "get",
            "(Lnet/minecraft/resources/ResourceLocation;)Ljava/lang/Object;", &[receiver, id]), Some(expected));
    }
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
    assert_eq!(
        rt.registered_mod_entries,
        vec![(
            "minecraft:item".to_owned(),
            "demo".to_owned(),
            "thing".to_owned()
        )]
    );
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
    for (value, label) in [(north, "north"), (up, "up")] {
        let mut read = |method| loader.invoke_virtual(
            value.as_ref().unwrap(), method, "()Ljava/lang/String;", &[], &mut rt,
        ).unwrap();
        let name = read("getName");
        assert_eq!(read("getSerializedName"), name);
        assert_eq!(str_value(&rt, name), label);
    }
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
fn boolean_fields_and_boxing_share_identity_and_property_labels() {
    let mut loader = ModClassLoader::new();
    let (_, state) = register_default_mod_shims_with_state(&mut loader);
    let mut rt = McRuntime::new();
    const BOOL: &str = "java/lang/Boolean";
    const DESC: &str = "Ljava/lang/Boolean;";
    // Read TRUE first. Resolve FALSE after boxing to exercise both orders.
    let yes = loader.resolve_static_field_shim(BOOL, "TRUE", DESC, &mut rt).unwrap();
    for (n, field, text) in [(0, "FALSE", "false"), (1, "TRUE", "true")] {
        let boxed = call_shim(&mut loader, &mut rt, BOOL, "valueOf",
            "(Z)Ljava/lang/Boolean;", &[JValue::I32(n)]).unwrap();
        assert_eq!(Some(boxed), loader.resolve_static_field_shim(BOOL, field, DESC, &mut rt));
        assert_eq!(boxed == yes, n == 1);
        assert_eq!(property_value_name(&rt, &lock(&state), boxed), text);
    }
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

#[test]
fn nbt_compound_and_list_tags_are_stateful_and_round_trip() {
    let mut loader = ModClassLoader::new();
    let (registered, _state) = register_default_mod_shims_with_state(&mut loader);
    assert!(registered > 1000);
    let mut rt = McRuntime::new();

    let tag = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_COMPOUND_TAG, 0));
    call_shim(&mut loader, &mut rt, "net/minecraft/nbt/CompoundTag", "<init>", "()V", &[tag]);
    let count_key = jstr(&mut rt, "count");
    let name_key = jstr(&mut rt, "name");
    let open_key = jstr(&mut rt, "open");
    let nested_key = jstr(&mut rt, "nested");
    let list_key = jstr(&mut rt, "items");
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "putInt",
        "(Ljava/lang/String;I)V",
        &[tag, count_key, JValue::I32(42)],
    );
    let drawer_text = jstr(&mut rt, "drawer");
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "putString",
        "(Ljava/lang/String;Ljava/lang/String;)V",
        &[tag, name_key, drawer_text],
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "putBoolean",
        "(Ljava/lang/String;Z)V",
        &[tag, open_key, JValue::I32(1)],
    );

    let nested = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "getCompound",
        "(Ljava/lang/String;)Lnet/minecraft/nbt/CompoundTag;",
        &[tag, nested_key],
    )
    .expect("getCompound");
    let x_key = jstr(&mut rt, "x");
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "putInt",
        "(Ljava/lang/String;I)V",
        &[nested, x_key, JValue::I32(7)],
    );

    let list = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "getList",
        "(Ljava/lang/String;I)Lnet/minecraft/nbt/ListTag;",
        &[tag, list_key, JValue::I32(8)],
    )
    .expect("getList");
    let str_a = jstr(&mut rt, "a");
    let str_b = jstr(&mut rt, "b");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/ListTag",
            "add",
            "(Ljava/lang/Object;)Z",
            &[list, str_a],
        ),
        Some(JValue::I32(1))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/ListTag",
        "add",
        "(Ljava/lang/Object;)Z",
        &[list, str_b],
    );
    let item0 = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_COMPOUND_TAG, 0));
    call_shim(&mut loader, &mut rt, "net/minecraft/nbt/CompoundTag", "<init>", "()V", &[item0]);
    let slot_key = jstr(&mut rt, "slot");
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "putInt",
        "(Ljava/lang/String;I)V",
        &[item0, slot_key, JValue::I32(9)],
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/ListTag",
        "add",
        "(Ljava/lang/Object;)Z",
        &[list, item0],
    );

    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getInt",
            "(Ljava/lang/String;)I",
            &[tag, count_key],
        ),
        Some(JValue::I32(42))
    );
    assert_eq!(
        call_str(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getString",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[tag, name_key],
        ),
        "drawer"
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getBoolean",
            "(Ljava/lang/String;)Z",
            &[tag, open_key],
        ),
        Some(JValue::I32(1))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "size",
            "()I",
            &[tag],
        ),
        Some(JValue::I32(5))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "contains",
            "(Ljava/lang/String;I)Z",
            &[tag, count_key, JValue::I32(3)],
        ),
        Some(JValue::I32(1))
    );
    let count_tag = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "get",
        "(Ljava/lang/String;)Lnet/minecraft/nbt/Tag;",
        &[tag, count_key],
    )
    .expect("get count tag");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/IntTag",
            "getAsInt",
            "()I",
            &[count_tag],
        ),
        Some(JValue::I32(42))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/Tag",
            "getId",
            "()B",
            &[count_tag],
        ),
        Some(JValue::I32(3))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/ListTag",
            "size",
            "()I",
            &[list],
        ),
        Some(JValue::I32(3))
    );
    assert_eq!(
        call_str(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/ListTag",
            "getString",
            "(I)Ljava/lang/String;",
            &[list, JValue::I32(0)],
        ),
        "a"
    );
    let list_item0 = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/ListTag",
        "getCompound",
        "(I)Lnet/minecraft/nbt/CompoundTag;",
        &[list, JValue::I32(2)],
    )
    .expect("ListTag.getCompound");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getInt",
            "(Ljava/lang/String;)I",
            &[list_item0, slot_key],
        ),
        Some(JValue::I32(9))
    );

    let copied = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "copy",
        "()Lnet/minecraft/nbt/CompoundTag;",
        &[tag],
    )
    .expect("CompoundTag.copy");
    assert_ne!(copied, tag);
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/Tag",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[copied, tag],
        ),
        Some(JValue::I32(1))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "putInt",
        "(Ljava/lang/String;I)V",
        &[tag, count_key, JValue::I32(99)],
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "putInt",
        "(Ljava/lang/String;I)V",
        &[nested, x_key, JValue::I32(8)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getInt",
            "(Ljava/lang/String;)I",
            &[copied, count_key],
        ),
        Some(JValue::I32(42))
    );
    let copied_nested = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "getCompound",
        "(Ljava/lang/String;)Lnet/minecraft/nbt/CompoundTag;",
        &[copied, nested_key],
    )
    .expect("copied nested");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getInt",
            "(Ljava/lang/String;)I",
            &[copied_nested, x_key],
        ),
        Some(JValue::I32(7))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/Tag",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[copied, tag],
        ),
        Some(JValue::I32(0))
    );

    let overlay = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_COMPOUND_TAG, 0));
    call_shim(&mut loader, &mut rt, "net/minecraft/nbt/CompoundTag", "<init>", "()V", &[overlay]);
    let extra_key = jstr(&mut rt, "extra");
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "putInt",
        "(Ljava/lang/String;I)V",
        &[overlay, count_key, JValue::I32(5)],
    );
    let yes_text = jstr(&mut rt, "yes");
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "putString",
        "(Ljava/lang/String;Ljava/lang/String;)V",
        &[overlay, extra_key, yes_text],
    );
    let merged = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "merge",
        "(Lnet/minecraft/nbt/CompoundTag;)Lnet/minecraft/nbt/CompoundTag;",
        &[tag, overlay],
    )
    .expect("merge");
    assert_eq!(merged, tag);
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getInt",
            "(Ljava/lang/String;)I",
            &[tag, count_key],
        ),
        Some(JValue::I32(5))
    );
    let keys = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "getAllKeys",
        "()Ljava/util/Set;",
        &[tag],
    )
    .expect("getAllKeys");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/Set",
            "size",
            "()I",
            &[keys],
        ),
        Some(JValue::I32(6))
    );
    let removed = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "remove",
        "(Ljava/lang/String;)Lnet/minecraft/nbt/Tag;",
        &[tag, extra_key],
    )
    .expect("remove extra");
    assert_eq!(
        call_str(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/Tag",
            "toString",
            "()Ljava/lang/String;",
            &[removed],
        ),
        "\"yes\""
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "contains",
            "(Ljava/lang/String;)Z",
            &[tag, extra_key],
        ),
        Some(JValue::I32(0))
    );

    let snbt = call_str(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "toString",
        "()Ljava/lang/String;",
        &[tag],
    );
    assert!(snbt.contains("count:5"), "snbt: {snbt}");
    assert!(snbt.contains("name:\"drawer\""), "snbt: {snbt}");
    let snbt_text = jstr(&mut rt, &snbt);
    let parsed = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/TagParser",
        "parseTag",
        "(Ljava/lang/String;)Lnet/minecraft/nbt/CompoundTag;",
        &[snbt_text],
    )
    .expect("parseTag");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getInt",
            "(Ljava/lang/String;)I",
            &[parsed, count_key],
        ),
        Some(JValue::I32(5))
    );
    assert_eq!(
        call_str(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getString",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[parsed, name_key],
        ),
        "drawer"
    );
    let parsed_nested = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/CompoundTag",
        "getCompound",
        "(Ljava/lang/String;)Lnet/minecraft/nbt/CompoundTag;",
        &[parsed, nested_key],
    )
    .expect("parsed nested");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/CompoundTag",
            "getInt",
            "(Ljava/lang/String;)I",
            &[parsed_nested, x_key],
        ),
        Some(JValue::I32(8))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/Tag",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[parsed, tag],
        ),
        Some(JValue::I32(1))
    );

    let list_copy = call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/ListTag",
        "copy",
        "()Lnet/minecraft/nbt/ListTag;",
        &[list],
    )
    .expect("ListTag.copy");
    let c_text = jstr(&mut rt, "c");
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/ListTag",
        "add",
        "(Ljava/lang/Object;)Z",
        &[list_copy, c_text],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/ListTag",
            "size",
            "()I",
            &[list_copy],
        ),
        Some(JValue::I32(4))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/ListTag",
            "size",
            "()I",
            &[list],
        ),
        Some(JValue::I32(3))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/minecraft/nbt/ListTag",
        "clear",
        "()V",
        &[list_copy],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/ListTag",
            "isEmpty",
            "()Z",
            &[list_copy],
        ),
        Some(JValue::I32(1))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/minecraft/nbt/ListTag",
            "size",
            "()I",
            &[list],
        ),
        Some(JValue::I32(3))
    );
}

#[test]
fn fluid_stack_and_energy_storage_are_stateful() {
    let mut loader = ModClassLoader::new();
    let (registered, _state) = register_default_mod_shims_with_state(&mut loader);
    assert!(registered > 1000);
    let mut rt = McRuntime::new();

    let fluid = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_FLUID, 0));
    let stack = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0));
    call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/fluids/FluidStack",
        "<init>",
        "(Lnet/minecraft/world/level/material/Fluid;I)V",
        &[stack, fluid, JValue::I32(500)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "getFluid",
            "()Lnet/minecraft/world/level/material/Fluid;",
            &[stack],
        ),
        Some(fluid)
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "getAmount",
            "()I",
            &[stack],
        ),
        Some(JValue::I32(500))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "isEmpty",
            "()Z",
            &[stack],
        ),
        Some(JValue::I32(0))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/fluids/FluidStack",
        "setAmount",
        "(I)V",
        &[stack, JValue::I32(250)],
    );
    let grown = call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/fluids/FluidStack",
        "grow",
        "(I)Lnet/neoforged/neoforge/fluids/FluidStack;",
        &[stack, JValue::I32(100)],
    )
    .expect("grow");
    assert_eq!(grown, stack);
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "getAmount",
            "()I",
            &[stack],
        ),
        Some(JValue::I32(350))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/fluids/FluidStack",
        "shrink",
        "(I)V",
        &[stack, JValue::I32(50)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "getAmount",
            "()I",
            &[stack],
        ),
        Some(JValue::I32(300))
    );
    let copy = call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/fluids/FluidStack",
        "copy",
        "()Lnet/neoforged/neoforge/fluids/FluidStack;",
        &[stack],
    )
    .expect("copy");
    assert_ne!(copy, stack);
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[stack, copy],
        ),
        Some(JValue::I32(1))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/fluids/FluidStack",
        "setAmount",
        "(I)V",
        &[copy, JValue::I32(10)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[stack, copy],
        ),
        Some(JValue::I32(0))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "isSameFluid",
            "(Lnet/neoforged/neoforge/fluids/FluidStack;)Z",
            &[stack, copy],
        ),
        Some(JValue::I32(1))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "is",
            "(Lnet/minecraft/world/level/material/Fluid;)Z",
            &[stack, fluid],
        ),
        Some(JValue::I32(1))
    );
    let other_fluid = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_FLUID, 0));
    let other_stack = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0));
    call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/fluids/FluidStack",
        "<init>",
        "(Lnet/minecraft/world/level/material/Fluid;I)V",
        &[other_stack, other_fluid, JValue::I32(300)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "isSameFluid",
            "(Lnet/neoforged/neoforge/fluids/FluidStack;)Z",
            &[stack, other_stack],
        ),
        Some(JValue::I32(0))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/fluids/FluidStack",
            "is",
            "(Lnet/minecraft/world/level/material/Fluid;)Z",
            &[stack, other_fluid],
        ),
        Some(JValue::I32(0))
    );

    let storage = JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0));
    call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/energy/EnergyStorage",
        "<init>",
        "(IIII)V",
        &[storage, JValue::I32(1000), JValue::I32(200), JValue::I32(150), JValue::I32(50)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "getEnergyStored",
            "()I",
            &[storage],
        ),
        Some(JValue::I32(50))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "getMaxEnergyStored",
            "()I",
            &[storage],
        ),
        Some(JValue::I32(1000))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "canReceive",
            "()Z",
            &[storage],
        ),
        Some(JValue::I32(1))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "receiveEnergy",
            "(IZ)I",
            &[storage, JValue::I32(300), JValue::I32(1)],
        ),
        Some(JValue::I32(200))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "getEnergyStored",
            "()I",
            &[storage],
        ),
        Some(JValue::I32(50))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "receiveEnergy",
            "(IZ)I",
            &[storage, JValue::I32(300), JValue::I32(0)],
        ),
        Some(JValue::I32(200))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "getEnergyStored",
            "()I",
            &[storage],
        ),
        Some(JValue::I32(250))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "extractEnergy",
            "(IZ)I",
            &[storage, JValue::I32(100), JValue::I32(1)],
        ),
        Some(JValue::I32(100))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "getEnergyStored",
            "()I",
            &[storage],
        ),
        Some(JValue::I32(250))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "extractEnergy",
            "(IZ)I",
            &[storage, JValue::I32(500), JValue::I32(0)],
        ),
        Some(JValue::I32(150))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "getEnergyStored",
            "()I",
            &[storage],
        ),
        Some(JValue::I32(100))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/energy/EnergyStorage",
        "setEnergy",
        "(I)V",
        &[storage, JValue::I32(950)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "receiveEnergy",
            "(IZ)I",
            &[storage, JValue::I32(1000), JValue::I32(0)],
        ),
        Some(JValue::I32(50))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "getEnergyStored",
            "()I",
            &[storage],
        ),
        Some(JValue::I32(1000))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/EnergyStorage",
            "receiveEnergy",
            "(IZ)I",
            &[storage, JValue::I32(1), JValue::I32(0)],
        ),
        Some(JValue::I32(0))
    );

    let iface = JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0));
    call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/neoforge/energy/IEnergyStorage",
        "<init>",
        "(III)V",
        &[iface, JValue::I32(100), JValue::I32(50), JValue::I32(25)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/IEnergyStorage",
            "getEnergyStored",
            "()I",
            &[iface],
        ),
        Some(JValue::I32(0))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/IEnergyStorage",
            "receiveEnergy",
            "(IZ)I",
            &[iface, JValue::I32(60), JValue::I32(0)],
        ),
        Some(JValue::I32(50))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/IEnergyStorage",
            "extractEnergy",
            "(IZ)I",
            &[iface, JValue::I32(100), JValue::I32(0)],
        ),
        Some(JValue::I32(25))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "net/neoforged/neoforge/energy/IEnergyStorage",
            "getEnergyStored",
            "()I",
            &[iface],
        ),
        Some(JValue::I32(25))
    );
}

#[test]
fn uuid_arrays_and_collections_are_stateful() {
    let mut loader = ModClassLoader::new();
    let (registered, _state) = register_default_mod_shims_with_state(&mut loader);
    assert!(registered > 1000);
    let mut rt = McRuntime::new();

    let text = "123e4567-e89b-12d3-a456-426614174000";
    let uuid_text = jstr(&mut rt, text);
    let uuid = call_shim(
        &mut loader,
        &mut rt,
        "java/util/UUID",
        "fromString",
        "(Ljava/lang/String;)Ljava/util/UUID;",
        &[uuid_text],
    )
    .expect("UUID.fromString");
    assert_eq!(
        call_str(
            &mut loader,
            &mut rt,
            "java/util/UUID",
            "toString",
            "()Ljava/lang/String;",
            &[uuid],
        ),
        text
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/UUID",
            "getMostSignificantBits",
            "()J",
            &[uuid],
        ),
        Some(JValue::I64(0x123e_4567_e89b_12d3_u64 as i64))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/UUID",
            "getLeastSignificantBits",
            "()J",
            &[uuid],
        ),
        Some(JValue::I64(0xa456_4266_1417_4000_u64 as i64))
    );
    let same_uuid = call_shim(
        &mut loader,
        &mut rt,
        "java/util/UUID",
        "fromString",
        "(Ljava/lang/String;)Ljava/util/UUID;",
        &[uuid_text],
    )
    .expect("UUID.fromString same");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/UUID",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[uuid, same_uuid],
        ),
        Some(JValue::I32(1))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/UUID",
            "hashCode",
            "()I",
            &[uuid],
        ),
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/UUID",
            "hashCode",
            "()I",
            &[same_uuid],
        )
    );
    let random_a = call_shim(&mut loader, &mut rt, "java/util/UUID", "randomUUID", "()Ljava/util/UUID;", &[])
        .expect("randomUUID");
    let random_b = call_shim(&mut loader, &mut rt, "java/util/UUID", "randomUUID", "()Ljava/util/UUID;", &[])
        .expect("randomUUID");
    assert_ne!(random_a, random_b);
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/UUID",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[random_a, random_b],
        ),
        Some(JValue::I32(0))
    );
    let name_bytes = alloc_object_array(
        &mut rt,
        &[JValue::I32(1), JValue::I32(2), JValue::I32(3)],
    );
    let named_a = call_shim(
        &mut loader,
        &mut rt,
        "java/util/UUID",
        "nameUUIDFromBytes",
        "([B)Ljava/util/UUID;",
        &[name_bytes],
    )
    .expect("nameUUIDFromBytes");
    let named_b = call_shim(
        &mut loader,
        &mut rt,
        "java/util/UUID",
        "nameUUIDFromBytes",
        "([B)Ljava/util/UUID;",
        &[name_bytes],
    )
    .expect("nameUUIDFromBytes repeat");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/UUID",
            "equals",
            "(Ljava/lang/Object;)Z",
            &[named_a, named_b],
        ),
        Some(JValue::I32(1))
    );

    let array = rt.heap.alloc_int_array(5);
    for (index, value) in [5, 1, 4, 2, 3].into_iter().enumerate() {
        rt.heap.int_array_set(array, index, value).expect("set array");
    }
    let array_value = JValue::Ref(array);
    call_shim(
        &mut loader,
        &mut rt,
        "java/util/Arrays",
        "sort",
        "([I)V",
        &[array_value],
    );
    let sorted: Vec<i32> = (0..5)
        .map(|index| rt.heap.int_array_get(array, index).expect("get sorted"))
        .collect();
    assert_eq!(sorted, vec![1, 2, 3, 4, 5]);
    assert_eq!(
        call_str(
            &mut loader,
            &mut rt,
            "java/util/Arrays",
            "toString",
            "([I)Ljava/lang/String;",
            &[array_value],
        ),
        "[1, 2, 3, 4, 5]"
    );
    call_shim(
        &mut loader,
        &mut rt,
        "java/util/Arrays",
        "fill",
        "([II)V",
        &[array_value, JValue::I32(7)],
    );
    assert_eq!(
        call_str(
            &mut loader,
            &mut rt,
            "java/util/Arrays",
            "toString",
            "([I)Ljava/lang/String;",
            &[array_value],
        ),
        "[7, 7, 7, 7, 7]"
    );
    let other_array = rt.heap.alloc_int_array(5);
    for index in 0..5 {
        rt.heap.int_array_set(other_array, index, 7).expect("set other array");
    }
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/Arrays",
            "equals",
            "([I[I)Z",
            &[array_value, JValue::Ref(other_array)],
        ),
        Some(JValue::I32(1))
    );
    rt.heap.int_array_set(other_array, 2, 8).expect("change other array");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/Arrays",
            "equals",
            "([I[I)Z",
            &[array_value, JValue::Ref(other_array)],
        ),
        Some(JValue::I32(0))
    );
    let x_text = jstr(&mut rt, "x");
    let y_text = jstr(&mut rt, "y");
    let object_array = alloc_object_array(&mut rt, &[x_text, y_text]);
    let as_list = call_shim(
        &mut loader,
        &mut rt,
        "java/util/Arrays",
        "asList",
        "([Ljava/lang/Object;)Ljava/util/List;",
        &[object_array],
    )
    .expect("Arrays.asList");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/List",
            "get",
            "(I)Ljava/lang/Object;",
            &[as_list, JValue::I32(1)],
        )
        .and_then(|value| heap_string(&rt, value)),
        Some("y".to_owned())
    );

    let list = JValue::Ref(rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0));
    call_shim(
        &mut loader,
        &mut rt,
        "java/util/ArrayList",
        "<init>",
        "()V",
        &[list],
    );
    for value in [10, 2, 33] {
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/ArrayList",
            "add",
            "(Ljava/lang/Object;)Z",
            &[list, JValue::I32(value)],
        );
    }
    call_shim(
        &mut loader,
        &mut rt,
        "java/util/Collections",
        "sort",
        "(Ljava/util/List;)V",
        &[list],
    );
    let first = call_shim(
        &mut loader,
        &mut rt,
        "java/util/List",
        "get",
        "(I)Ljava/lang/Object;",
        &[list, JValue::I32(0)],
    );
    assert_eq!(first, Some(JValue::I32(2)));
    let last = call_shim(
        &mut loader,
        &mut rt,
        "java/util/List",
        "get",
        "(I)Ljava/lang/Object;",
        &[list, JValue::I32(2)],
    );
    assert_eq!(last, Some(JValue::I32(33)));
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/Collections",
            "max",
            "(Ljava/util/Collection;)Ljava/lang/Object;",
            &[list],
        ),
        Some(JValue::I32(33))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/Collections",
            "min",
            "(Ljava/util/Collection;)Ljava/lang/Object;",
            &[list],
        ),
        Some(JValue::I32(2))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "java/util/Collections",
        "reverse",
        "(Ljava/util/List;)V",
        &[list],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/List",
            "get",
            "(I)Ljava/lang/Object;",
            &[list, JValue::I32(0)],
        ),
        Some(JValue::I32(33))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "java/util/Collections",
        "swap",
        "(Ljava/util/List;II)V",
        &[list, JValue::I32(0), JValue::I32(2)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/List",
            "get",
            "(I)Ljava/lang/Object;",
            &[list, JValue::I32(0)],
        ),
        Some(JValue::I32(2))
    );
    let snapshot = call_shim(
        &mut loader,
        &mut rt,
        "java/util/Collections",
        "unmodifiableList",
        "(Ljava/util/List;)Ljava/util/List;",
        &[list],
    )
    .expect("unmodifiableList");
    call_shim(
        &mut loader,
        &mut rt,
        "java/util/ArrayList",
        "add",
        "(Ljava/lang/Object;)Z",
        &[list, JValue::I32(99)],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/List",
            "size",
            "()I",
            &[snapshot],
        ),
        Some(JValue::I32(3))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/List",
            "size",
            "()I",
            &[list],
        ),
        Some(JValue::I32(4))
    );
    let only_text = jstr(&mut rt, "only");
    let singleton = call_shim(
        &mut loader,
        &mut rt,
        "java/util/Collections",
        "singletonList",
        "(Ljava/lang/Object;)Ljava/util/List;",
        &[only_text],
    )
    .expect("singletonList");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/List",
            "size",
            "()I",
            &[singleton],
        ),
        Some(JValue::I32(1))
    );
    let empty = call_shim(
        &mut loader,
        &mut rt,
        "java/util/Collections",
        "emptyList",
        "()Ljava/util/List;",
        &[],
    )
    .expect("emptyList");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/List",
            "isEmpty",
            "()Z",
            &[empty],
        ),
        Some(JValue::I32(1))
    );
    let set = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0));
    call_shim(
        &mut loader,
        &mut rt,
        "java/util/HashSet",
        "<init>",
        "()V",
        &[set],
    );
    let set_a = jstr(&mut rt, "a");
    let set_b = jstr(&mut rt, "b");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/HashSet",
            "add",
            "(Ljava/lang/Object;)Z",
            &[set, set_a],
        ),
        Some(JValue::I32(1))
    );
    call_shim(
        &mut loader,
        &mut rt,
        "java/util/HashSet",
        "add",
        "(Ljava/lang/Object;)Z",
        &[set, set_b],
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/HashSet",
            "add",
            "(Ljava/lang/Object;)Z",
            &[set, set_a],
        ),
        Some(JValue::I32(0))
    );
    let unmodifiable_set = call_shim(
        &mut loader,
        &mut rt,
        "java/util/Collections",
        "unmodifiableSet",
        "(Ljava/util/Set;)Ljava/util/Set;",
        &[set],
    )
    .expect("unmodifiableSet");
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/Set",
            "size",
            "()I",
            &[unmodifiable_set],
        ),
        Some(JValue::I32(2))
    );
    assert_eq!(
        call_shim(
            &mut loader,
            &mut rt,
            "java/util/Set",
            "contains",
            "(Ljava/lang/Object;)Z",
            &[unmodifiable_set, set_b],
        ),
        Some(JValue::I32(1))
    );
}

#[test]
fn register_config_records_server_configs_only_and_dedupes() {
    let mut loader = ModClassLoader::new();
    let (_, state) = register_default_mod_shims_with_state(&mut loader);
    let mut rt = McRuntime::new();
    let server = loader
        .resolve_static_field_shim(
            "net/neoforged/fml/config/ModConfig$Type",
            "SERVER",
            "Lnet/neoforged/fml/config/ModConfig$Type;",
            &mut rt,
        )
        .expect("ModConfig$Type.SERVER");
    let common = loader
        .resolve_static_field_shim(
            "net/neoforged/fml/config/ModConfig$Type",
            "COMMON",
            "Lnet/neoforged/fml/config/ModConfig$Type;",
            &mut rt,
        )
        .expect("ModConfig$Type.COMMON");
    let container = rt.heap.alloc_instance(ClassId::OBJECT, 0);
    let mod_id = JValue::Ref(rt.heap.alloc_string("alpha".to_owned()));
    lock(&state)
        .object_props
        .entry(container.0)
        .or_default()
        .insert("mod_id".to_owned(), mod_id);
    let spec = JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0));
    let two_arg = "(Lnet/neoforged/fml/config/ModConfig$Type;Lnet/neoforged/fml/config/IConfigSpec;)V";
    let three_arg = "(Lnet/neoforged/fml/config/ModConfig$Type;Lnet/neoforged/fml/config/IConfigSpec;Ljava/lang/String;)V";
    let _ = call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/fml/ModContainer",
        "registerConfig",
        two_arg,
        &[JValue::Ref(container), server, spec],
    );
    let _ = call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/fml/ModContainer",
        "registerConfig",
        two_arg,
        &[JValue::Ref(container), server, spec],
    );
    assert_eq!(rt.registered_server_configs, vec!["alpha-server.toml".to_owned()]);
    let custom = jstr(&mut rt, "alpha-extra.toml");
    let _ = call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/fml/ModContainer",
        "registerConfig",
        three_arg,
        &[JValue::Ref(container), server, spec, custom],
    );
    let ignored = jstr(&mut rt, "alpha-common.toml");
    let _ = call_shim(
        &mut loader,
        &mut rt,
        "net/neoforged/fml/ModContainer",
        "registerConfig",
        three_arg,
        &[JValue::Ref(container), common, spec, ignored],
    );
    assert_eq!(
        rt.registered_server_configs,
        vec![
            "alpha-server.toml".to_owned(),
            "alpha-extra.toml".to_owned()
        ]
    );
}
