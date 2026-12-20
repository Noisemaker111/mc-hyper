//! Shims standing in for Mojang `Codec`/`DataResult`, `StreamCodec`, `ByteBufCodecs` and packet payloads.

use super::*;

pub(super) fn register(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {


    // ---- Pack #4: Mojang Codec / MapCodec / RecordCodecBuilder / DFU ----
    for owner in ["com/mojang/serialization/Codec", "com/mojang/serialization/codecs/PrimitiveCodec"] {
        for (field, kind) in [
            ("STRING", "STRING"),
            ("INT", "INT"),
            ("BOOL", "BOOL"),
            ("BOOLEAN", "BOOL"),
            ("LONG", "LONG"),
            ("DOUBLE", "DOUBLE"),
            ("FLOAT", "FLOAT"),
            ("BYTE", "BYTE"),
            ("SHORT", "SHORT"),
        ] {
            let captured = state.clone();
            let kind_owned = kind.to_owned();
            let factory = Arc::new(move |rt: &mut McRuntime| {
                let mut st = lock(&captured);
                alloc_codec(rt, &mut st, CodecData::Primitive(kind_owned.clone()))
            });
            let desc = if owner.ends_with("PrimitiveCodec") {
                "Lcom/mojang/serialization/codecs/PrimitiveCodec;"
            } else {
                "Lcom/mojang/serialization/Codec;"
            };
            loader.register_static_field_factory(owner, field, desc, factory.clone());
            loader.register_static_field_factory(owner, field, "Lcom/mojang/serialization/Codec;", factory);
        }
    }
    // ---- Pack #4: StreamCodec / ByteBufCodecs / ByteBuf NBT + UUID + enum ----
    let stream_codec_primitive_fields = [
        ("VAR_INT", "VAR_INT"),
        ("INT", "INT"),
        ("VAR_LONG", "VAR_LONG"),
        ("LONG", "LONG"),
        ("BOOL", "BOOL"),
        ("FLOAT", "FLOAT"),
        ("DOUBLE", "DOUBLE"),
        ("BYTE", "BYTE"),
        ("SHORT", "SHORT"),
        ("STRING_UTF8", "STRING_UTF8"),
        ("STRING", "STRING"),
        ("BYTE_ARRAY", "BYTE_ARRAY"),
        ("COMPOUND_TAG", "COMPOUND_TAG"),
        ("NBT", "COMPOUND_TAG"),
        ("UUID", "UUID"),
    ];
    for (field, kind) in stream_codec_primitive_fields {
        let captured = state.clone();
        let kind_owned = kind.to_owned();
        loader.register_static_field_factory(
            "net/minecraft/network/codec/ByteBufCodecs",
            field,
            "Lnet/minecraft/network/codec/StreamCodec;",
            Arc::new(move |rt| {
                let mut st = lock(&captured);
                alloc_stream_codec(rt, &mut st, StreamCodecData::Primitive(kind_owned.clone()))
            }),
        );
    }
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "collection", "(Ljava/util/function/IntFunction;Lnet/minecraft/network/codec/StreamCodec;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let factory = args.first().copied().unwrap_or(JValue::Null);
        let inner = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "ByteBufCodecs.collection inner missing".to_owned())?;
        let mut st = lock(state);
        Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::Collection { inner: inner.0, factory: Some(factory) })))
    });
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "optional", "(Lnet/minecraft/network/codec/StreamCodec;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let inner = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "ByteBufCodecs.optional inner missing".to_owned())?;
        let mut st = lock(state);
        Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::Optional { inner: inner.0 })))
    });
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "list", "(Lnet/minecraft/network/codec/StreamCodec;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let inner = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "ByteBufCodecs.list inner missing".to_owned())?;
        let mut st = lock(state);
        Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::Collection { inner: inner.0, factory: None })))
    });
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "fromCodec", "(Lcom/mojang/serialization/Codec;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let codec = args.first().and_then(|v| v.as_ref()).map_or(0, |h| h.0);
        let mut st = lock(state);
        Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::FromCodec(codec))))
    });
    for name in ["registry", "idMapper"] {
        let desc = if name == "registry" {
            "(Lnet/minecraft/resources/ResourceKey;)Lnet/minecraft/network/codec/StreamCodec;"
        } else {
            "(Lnet/minecraft/core/IdMap;)Lnet/minecraft/network/codec/StreamCodec;"
        };
        reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", name, desc, |state, rt, _| {
            let mut st = lock(state);
            Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::Unit(JValue::Null))))
        });
    }
    reg(loader, state, count, "net/minecraft/network/codec/StreamCodec", "unit", "(Ljava/lang/Object;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let value = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::Unit(value))))
    });
    reg(loader, state, count, "net/minecraft/network/codec/StreamCodec", "ofMember", "(Ljava/util/function/BiConsumer;Ljava/util/function/Function;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let writer = args.first().copied().unwrap_or(JValue::Null);
        let reader = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::Of { writer, reader })))
    });
    reg(loader, state, count, "net/minecraft/network/codec/StreamCodec", "of", "(Ljava/lang/Object;Ljava/lang/Object;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let writer = args.first().copied().unwrap_or(JValue::Null);
        let reader = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::Of { writer, reader })))
    });
    let stream = "net/minecraft/network/codec/StreamCodec";
    let member_desc = "(Lnet/minecraft/network/codec/StreamMemberEncoder;Lnet/minecraft/network/codec/StreamDecoder;)Lnet/minecraft/network/codec/StreamCodec;";
    for (owner, method, desc, member) in [
        (stream, "of", "(Lnet/minecraft/network/codec/StreamEncoder;Lnet/minecraft/network/codec/StreamDecoder;)Lnet/minecraft/network/codec/StreamCodec;", false),
        (stream, "ofMember", member_desc, true),
        ("net/minecraft/network/protocol/common/custom/CustomPacketPayload", "codec", member_desc, true),
    ] {
        reg(loader, state, count, owner, method, desc, move |state, rt, args| {
            let [encoder, decoder] = args else {
                return Err("StreamCodec needs encoder and decoder".to_owned());
            };
            Ok(Some(alloc_stream_codec(rt, &mut lock(state), StreamCodecData::StreamOf {
                encoder: *encoder, decoder: *decoder, member,
            })))
        });
    }
    reg(loader, state, count, stream, "cast", "()Lnet/minecraft/network/codec/StreamCodec;", |_, _, args| {
        Ok(Some(JValue::Ref(recv_handle(args)?)))
    });
    reg(loader, state, count, "net/minecraft/network/codec/StreamCodec", "map", "(Ljava/util/function/Function;Ljava/util/function/Function;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let receiver = recv_handle(args)?;
        // StreamCodec$4 applies `to` after decoding, and `from` before encoding.
        let decode = args.get(1).copied().unwrap_or(JValue::Null);
        let encode = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::Map { inner: receiver.0, decode, encode })))
    });
    reg_ctx(loader, state, count, "net/minecraft/network/codec/StreamCodec", "encode", "(Ljava/lang/Object;Ljava/lang/Object;)V", |loader, state, rt, args| {
        let receiver = recv_handle(args)?;
        let first = args.get(1).copied().unwrap_or(JValue::Null);
        let second = args.get(2).copied().unwrap_or(JValue::Null);
        // StreamCodec<B,V>.encode always takes B first, including arbitrary
        // user-defined buffers. Only the captured member encoder swaps them.
        let buf_handle = first.as_ref().ok_or_else(|| "StreamCodec.encode buffer missing".to_owned())?;
        stream_encode(loader, state, rt, JValue::Ref(receiver), buf_handle, second)?;
        Ok(None)
    });
    reg_ctx(loader, state, count, "net/minecraft/network/codec/StreamCodec", "decode", "(Ljava/lang/Object;)Ljava/lang/Object;", |loader, state, rt, args| {
        let receiver = recv_handle(args)?;
        let buf = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "StreamCodec.decode buffer missing".to_owned())?;
        Ok(Some(stream_decode(loader, state, rt, JValue::Ref(receiver), buf)?))
    });
    for arity in 1..=6_usize {
        let mut desc = "(".to_owned();
        for _ in 0..arity {
            desc.push_str("Lnet/minecraft/network/codec/StreamCodec;Ljava/util/function/Function;");
        }
        match arity {
            1 => desc.push_str("Ljava/util/function/Function;"),
            2 => desc.push_str("Ljava/util/function/BiFunction;"),
            n => desc.push_str(&format!("Lcom/mojang/datafixers/util/Function{n};")),
        }
        desc.push_str(")Lnet/minecraft/network/codec/StreamCodec;");
        reg(loader, state, count, "net/minecraft/network/codec/StreamCodec", "composite", &desc, |state, rt, args| {
            let mut parts = Vec::new();
            let mut index = 0_usize;
            while index + 1 < args.len() {
                let Some(codec_handle) = args[index].as_ref() else { break; };
                let getter = args[index + 1];
                parts.push((codec_handle.0, getter));
                index += 2;
            }
            let ctor = args.last().copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            Ok(Some(alloc_stream_codec(rt, &mut st, StreamCodecData::Composite { parts, ctor })))
        });
    }
    for (owner, field, kind) in [
        ("net/minecraft/core/UUIDUtil", "CODEC", "STRING"),
        ("net/minecraft/resources/ResourceLocation", "CODEC", "STRING"),
        ("net/minecraft/core/BlockPos", "CODEC", "INT"),
        ("net/minecraft/core/Direction", "CODEC", "STRING"),
        ("net/minecraft/world/item/ItemStack", "CODEC", "STRING"),
        ("net/minecraft/world/item/ItemStack", "OPTIONAL_CODEC", "STRING"),
        ("net/minecraft/world/item/ItemStack", "STRICT_CODEC", "STRING"),
        ("net/minecraft/world/item/crafting/Ingredient", "CODEC", "STRING"),
        ("net/minecraft/world/item/crafting/Ingredient", "CODEC_NONEMPTY", "STRING"),
        ("net/minecraft/world/item/crafting/Ingredient", "CODEC_EMPTY", "STRING"),
        ("net/neoforged/neoforge/fluids/FluidStack", "CODEC", "STRING"),
        ("net/neoforged/neoforge/fluids/FluidStack", "OPTIONAL_CODEC", "STRING"),
    ] {
        let captured = state.clone();
        let kind_owned = kind.to_owned();
        loader.register_static_field_factory(owner, field, "Lcom/mojang/serialization/Codec;", Arc::new(move |rt| {
            let mut st = lock(&captured);
            alloc_codec(rt, &mut st, CodecData::Primitive(kind_owned.clone()))
        }));
    }
    for owner in [
        "net/minecraft/resources/ResourceLocation",
        "net/minecraft/core/BlockPos",
        "net/minecraft/core/Direction",
        "net/minecraft/world/item/ItemStack",
        "net/minecraft/world/item/crafting/Ingredient",
        "net/neoforged/neoforge/fluids/FluidStack",
    ] {
        let captured = state.clone();
        loader.register_static_field_factory(owner, "STREAM_CODEC", "Lnet/minecraft/network/codec/StreamCodec;", Arc::new(move |rt| {
            let mut st = lock(&captured);
            alloc_stream_codec(rt, &mut st, StreamCodecData::Unit(JValue::Null))
        }));
    }
    {
        let captured = state.clone();
        loader.register_static_field_factory("net/minecraft/util/Unit", "INSTANCE", "Lnet/minecraft/util/Unit;", Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            lock(&captured).object_props.entry(handle.0).or_default();
            JValue::Ref(handle)
        }));
    }

    // ByteBufCodecs operations / map / registry codecs.
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "list", "()Lnet/minecraft/network/codec/StreamCodec$CodecOperation;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_codec_operation(rt, &mut st, "list", JValue::Null, i32::MAX)))
    });
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "list", "(I)Lnet/minecraft/network/codec/StreamCodec$CodecOperation;", |state, rt, args| {
        let max = i32_arg(args, 0)?.max(0);
        let mut st = lock(state);
        Ok(Some(alloc_codec_operation(rt, &mut st, "list", JValue::Null, max)))
    });
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "collection", "(Ljava/util/function/IntFunction;)Lnet/minecraft/network/codec/StreamCodec$CodecOperation;", |state, rt, args| {
        let factory = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_codec_operation(rt, &mut st, "collection", factory, i32::MAX)))
    });
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "map", "(Ljava/util/function/IntFunction;Lnet/minecraft/network/codec/StreamCodec;Lnet/minecraft/network/codec/StreamCodec;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let factory = args.first().copied().unwrap_or(JValue::Null);
        let key_codec = args
            .get(1)
            .and_then(|value| value.as_ref())
            .ok_or_else(|| "ByteBufCodecs.map key codec missing".to_owned())?;
        let value_codec = args
            .get(2)
            .and_then(|value| value.as_ref())
            .ok_or_else(|| "ByteBufCodecs.map value codec missing".to_owned())?;
        let mut st = lock(state);
        let codec = alloc_stream_codec(
            rt,
            &mut st,
            StreamCodecData::MapOf {
                key_codec: key_codec.0,
                value_codec: value_codec.0,
                _factory: factory,
            },
        );
        if let Some(handle) = codec.as_ref() {
            st.object_props
                .entry(handle.0)
                .or_default()
                .insert("factory".to_owned(), factory);
        }
        Ok(Some(codec))
    });
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "fromCodecWithRegistries", "(Lcom/mojang/serialization/Codec;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let codec_handle = args.first().and_then(|value| value.as_ref()).map_or(0, |handle| handle.0);
        let mut st = lock(state);
        let codec = alloc_stream_codec(rt, &mut st, StreamCodecData::FromCodec(codec_handle));
        if let Some(handle) = codec.as_ref() {
            st.object_props
                .entry(handle.0)
                .or_default()
                .insert("with_registries".to_owned(), JValue::I32(1));
        }
        Ok(Some(codec))
    });
    reg(loader, state, count, "net/minecraft/network/codec/ByteBufCodecs", "registry", "(Lnet/minecraft/resources/ResourceKey;)Lnet/minecraft/network/codec/StreamCodec;", |state, rt, args| {
        let key = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let codec = alloc_stream_codec(rt, &mut st, StreamCodecData::Unit(JValue::Null));
        if let Some(handle) = codec.as_ref() {
            st.object_props
                .entry(handle.0)
                .or_default()
                .insert("registry_key".to_owned(), key);
        }
        Ok(Some(codec))
    });

    reg(
        loader,
        state,
        count,
        "net/minecraft/network/codec/StreamCodec",
        "apply",
        "(Lnet/minecraft/network/codec/StreamCodec$CodecOperation;)Lnet/minecraft/network/codec/StreamCodec;",
        |state, rt, args| {
            let receiver = recv_handle(args)?;
            let operation = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let mut op_kind: Option<String> = None;
            let mut op_factory: Option<JValue> = None;
            let mut op_max: Option<i32> = None;
            if let Some(op_handle) = operation.as_ref()
                && let Some(props) = st.object_props.get(&op_handle.0)
            {
                if let Some(kind_value) = props.get("codec_operation").copied() {
                    op_kind = heap_string(rt, kind_value);
                }
                op_factory = props
                    .get("factory")
                    .copied()
                    .filter(|value| !is_null_value(*value));
                op_max = props.get("max").and_then(|value| value.as_i32());
            }
            let data = match op_kind.as_deref() {
                Some("list") | Some("collection") => StreamCodecData::Collection {
                    inner: receiver.0,
                    factory: op_factory,
                },
                _ => StreamCodecData::Applied {
                    inner: receiver.0,
                    _operation: operation,
                },
            };
            let derived = alloc_stream_codec(rt, &mut st, data);
            if let Some(handle) = derived.as_ref() {
                let props = st.object_props.entry(handle.0).or_default();
                props.insert("base_codec".to_owned(), JValue::Ref(receiver));
                props.insert("derived_from".to_owned(), JValue::Ref(receiver));
                props.insert("operation".to_owned(), operation);
                if let Some(max) = op_max {
                    props.insert("max".to_owned(), JValue::I32(max));
                }
                if let Some(factory) = op_factory {
                    props.insert("factory".to_owned(), factory);
                }
            }
            Ok(Some(derived))
        },
    );
}
