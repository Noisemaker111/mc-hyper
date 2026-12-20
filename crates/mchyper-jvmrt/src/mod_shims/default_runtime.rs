use super::*;

pub(super) fn register(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {
    // ---- Shim Pack #3: FriendlyByteBuf / RegistryFriendlyByteBuf ----
    for owner in [
        "net/minecraft/network/FriendlyByteBuf",
        "net/minecraft/network/RegistryFriendlyByteBuf",
    ] {
        reg(loader, state, count, owner, "<init>", "()V", |state, rt, args| {
            let handle = recv_handle(args)?;
            lock(state).byte_bufs.insert(handle.0, ByteBufState::default());
            let _ = rt;
            Ok(None)
        });
        reg(loader, state, count, owner, "<init>", "(Lio/netty/buffer/ByteBuf;Lnet/minecraft/core/RegistryAccess;)V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).byte_bufs.insert(handle.0, ByteBufState::default());
            Ok(None)
        });
        reg(loader, state, count, owner, "writeInt", "(I)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = i32_arg(args, 1)?;
            lock(state).byte_bufs.entry(handle.0).or_default().data.extend_from_slice(&value.to_be_bytes());
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, state, count, owner, "readInt", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let bytes = st.byte_bufs.entry(handle.0).or_default().read_exact(4)?;
            Ok(Some(JValue::I32(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))))
        });
        reg(loader, state, count, owner, "writeVarInt", "(I)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = i32_arg(args, 1)?;
            lock(state).byte_bufs.entry(handle.0).or_default().write_varint(value);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, state, count, owner, "readVarInt", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = lock(state).byte_bufs.entry(handle.0).or_default().read_varint()?;
            Ok(Some(JValue::I32(value)))
        });
        reg(loader, state, count, owner, "writeLong", "(J)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = i64_arg(args, 1)?;
            lock(state).byte_bufs.entry(handle.0).or_default().data.extend_from_slice(&value.to_be_bytes());
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, state, count, owner, "readLong", "()J", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let bytes = st.byte_bufs.entry(handle.0).or_default().read_exact(8)?;
            Ok(Some(JValue::I64(i64::from_be_bytes(bytes.try_into().map_err(|_| "bad long bytes".to_owned())?))))
        });
        reg(loader, state, count, owner, "writeBoolean", "(Z)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = if i32_arg(args, 1)? != 0 { 1_u8 } else { 0_u8 };
            lock(state).byte_bufs.entry(handle.0).or_default().data.push(value);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, state, count, owner, "readBoolean", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = lock(state).byte_bufs.entry(handle.0).or_default().read_u8()?;
            Ok(Some(JValue::I32(i32::from(value != 0))))
        });
        reg(loader, state, count, owner, "writeByte", "(I)Lnet/minecraft/network/FriendlyByteBuf;", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = i32_arg(args, 1)? as u8;
            lock(state).byte_bufs.entry(handle.0).or_default().data.push(value);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, state, count, owner, "readByte", "()B", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = lock(state).byte_bufs.entry(handle.0).or_default().read_u8()?;
            Ok(Some(JValue::I32(i32::from(value as i8))))
        });
        reg(loader, state, count, owner, "writeUtf", "(Ljava/lang/String;)Lnet/minecraft/network/FriendlyByteBuf;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let text = str_arg(rt, args, 1)?;
            let bytes = text.as_bytes();
            let mut st = lock(state);
            let buf = st.byte_bufs.entry(handle.0).or_default();
            buf.write_varint(bytes.len() as i32);
            buf.data.extend_from_slice(bytes);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, state, count, owner, "readUtf", "()Ljava/lang/String;", |state, rt, args| {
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
        reg(loader, state, count, owner, "writeBlockPos", "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/network/FriendlyByteBuf;", |state, rt, args| {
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
        reg(loader, state, count, owner, "readBlockPos", "()Lnet/minecraft/core/BlockPos;", |state, rt, args| {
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
    reg(loader, state, count, "java/lang/Record", "<init>", "()V", |_, _, _| Ok(None));
    reg(loader, state, count, "java/lang/Character", "valueOf", "(C)Ljava/lang/Character;", |state, rt, args| {
        let code = i32_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_boxed_character(rt, &mut st, code)))
    });
    reg(loader, state, count, "java/lang/Character", "charValue", "()C", |state, rt, args| {
        let st = lock(state);
        let inner = boxed_inner(rt, &st, args.first().copied().unwrap_or(JValue::Null))?;
        match inner {
            JValue::I32(value) => Ok(Some(JValue::I32(value & 0xFFFF))),
            JValue::I64(value) => Ok(Some(JValue::I32((value as i32) & 0xFFFF))),
            other => Err(format!("charValue on {other:?}")),
        }
    });
    reg(loader, state, count, "java/lang/Character", "isDigit", "(I)Z", |_, _, args| {
        let code = i32_arg(args, 0)?;
        let is_digit = u32::try_from(code).ok().and_then(char::from_u32).is_some_and(|ch| ch.is_numeric());
        Ok(Some(JValue::I32(i32::from(is_digit))))
    });
    reg_ctx(loader, state, count, "java/lang/Enum", "valueOf", "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;", |loader, _state, rt, args| {
        if args.iter().any(|v| is_null_value(*v)) {
            return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
        }
        let class_handle = recv_handle(args)?;
        let name = str_arg(rt, args, 1)?;
        let class_name = loader.class_name_of_object(class_handle).ok_or_else(|| "Enum.valueOf on non-Class".to_owned())?.to_owned();
        loader.ensure_initialized(&class_name, rt)?;
        let constant = loader.loaded_class(&class_name).is_some_and(|c| {
            c.super_name.as_deref() == Some("java/lang/Enum")
                && c.fields.iter().any(|f| f.name == name && f.is_static
                    && f.descriptor == format!("L{class_name};")
                    && (c.access_flags & 0x4000 == 0 || f.access_flags & 0x4000 != 0))
        });
        if constant && let Some(value) = loader.get_static(&class_name, &name) {
            return Ok(Some(value));
        }
        Err(loader.implicit_exception("java/lang/IllegalArgumentException", rt))
    });

    // ---- Shim Pack #3: Optional higher-order methods ----
    reg_ctx(loader, state, count, "java/util/Optional", "map", "(Ljava/util/function/Function;)Ljava/util/Optional;", |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/Optional", "filter", "(Ljava/util/function/Predicate;)Ljava/util/Optional;", |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/Optional", "ifPresent", "(Ljava/util/function/Consumer;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let consumer = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        if let Some(value) = inner {
            invoke_consumer(loader, rt, consumer, value)?;
        }
        Ok(None)
    });
    reg_ctx(loader, state, count, "java/util/Optional", "flatMap", "(Ljava/util/function/Function;)Ljava/util/Optional;", |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/Optional", "orElseGet", "(Ljava/util/function/Supplier;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        match inner {
            Some(value) => Ok(Some(value)),
            None => Ok(Some(invoke_supplier(loader, rt, supplier)?)),
        }
    });
    reg_ctx(loader, state, count, "java/util/Optional", "orElseThrow", "(Ljava/util/function/Supplier;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let inner = lock(state).optionals.get(&handle.0).copied().flatten();
        match inner {
            Some(value) => Ok(Some(value)),
            None => {
                let supplied = invoke_supplier(loader, rt, supplier)?;
                match supplied.as_ref().filter(|h| !h.is_null()) {
                    Some(object) => Err(loader.thrown(object, rt)),
                    None => Err(loader.implicit_exception("java/lang/NullPointerException", rt)),
                }
            }
        }
    });
    reg_ctx(loader, state, count, "java/util/Optional", "orElseThrow", "()Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        match lock(state).optionals.get(&handle.0).copied().flatten() {
            Some(value) => Ok(Some(value)),
            None => Err(loader.implicit_exception("java/util/NoSuchElementException", rt)),
        }
    });
    reg(loader, state, count, "java/util/Optional", "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items: Vec<JValue> = lock(state).optionals.get(&handle.0).copied().flatten().into_iter().collect();
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, state, count, "java/util/Optional", "or", "(Ljava/util/function/Supplier;)Ljava/util/Optional;", |state, rt, args| {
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
    reg(loader, state, count, "java/util/EnumSet", "of", "(Ljava/lang/Enum;)Ljava/util/EnumSet;", |state, rt, args| {
        let value = args.first().copied().unwrap_or(JValue::Null);
        let set_handle = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
        lock(state).sets.insert(set_handle.0, vec![value]);
        Ok(Some(JValue::Ref(set_handle)))
    });
    reg(loader, state, count, "java/util/EnumSet", "of", "(Ljava/lang/Enum;[Ljava/lang/Enum;)Ljava/util/EnumSet;", |state, rt, args| {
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
    reg(loader, state, count, "java/util/EnumSet", "noneOf", "(Ljava/lang/Class;)Ljava/util/EnumSet;", |state, rt, _| {
        let set_handle = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
        lock(state).sets.insert(set_handle.0, Vec::new());
        Ok(Some(JValue::Ref(set_handle)))
    });
    for (owner, desc) in [
        ("java/util/EnumSet", "()Ljava/util/EnumSet;"),
        ("java/util/HashSet", "()Ljava/util/EnumSet;"),
        ("java/util/HashSet", "()Ljava/lang/Object;"),
    ] {
        reg(loader, state, count, owner, "clone", desc, |state, rt, args| {
            let handle = recv_handle(args)?;
            let cloned = lock(state).sets.get(&handle.0).cloned().unwrap_or_default();
            let out = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
            lock(state).sets.insert(out.0, cloned);
            Ok(Some(JValue::Ref(out)))
        });
    }



    reg(loader, state, count, "net/minecraft/world/item/Item$Properties", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).object_props.entry(handle.0).or_default().insert("max_stack_size".to_owned(), JValue::I32(64));
        Ok(None)
    });
    reg_ctx(loader, state, count, "net/minecraft/world/level/block/state/BlockBehaviour$Properties", "of", "()Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;", |loader, state, rt, _| {
        // The 1.21.1 factory constructs a new Properties. Compiled setters
        // access its real instance fields, including constructor defaults.
        let owner = "net/minecraft/world/level/block/state/BlockBehaviour$Properties";
        let handle = if loader.ensure_class_loaded(owner) {
            let instance = loader.new_instance(owner, rt)?;
            loader.invoke_constructor(instance, owner, "()V", &[], rt)?;
            instance
        } else {
            rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_BLOCK_PROPERTIES, 0)
        };
        lock(state).object_props.entry(handle.0).or_default();
        Ok(Some(JValue::Ref(handle)))
    });
    reg_ctx(loader, state, count, "net/minecraft/world/item/Item", "<init>", "(Lnet/minecraft/world/item/Item$Properties;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        block_properties::initialize_item(loader, state, rt, handle, args.get(1))?;
        Ok(None)
    });
    reg_ctx(loader, state, count, "net/minecraft/world/item/BlockItem", "<init>", "(Lnet/minecraft/world/level/block/Block;Lnet/minecraft/world/item/Item$Properties;)V", |loader, state, rt, args| {
        let item = recv_handle(args)?;
        let block = args.get(1).and_then(|v| v.as_ref()).filter(|h| !h.is_null())
            .ok_or_else(|| "BlockItem requires a block".to_owned())?;
        block_properties::initialize_item(loader, state, rt, item, args.get(2))?;
        rt.block_item_targets.insert(item.0, block.0);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/item/BlockItem", "getBlock", "()Lnet/minecraft/world/level/block/Block;", |_, rt, args| {
        let item = recv_handle(args)?;
        let block = rt.block_item_targets.get(&item.0)
            .ok_or_else(|| "BlockItem has no block".to_owned())?;
        Ok(Some(JValue::Ref(ObjHandle(*block))))
    });

    // ---- Shim Pack #3: DataComponentType builder / TagKey / tags ----
    reg(loader, state, count, "net/minecraft/tags/TagKey", "create", "(Lnet/minecraft/resources/ResourceKey;Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/tags/TagKey;", |state, rt, args| {
        let registry_key = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "TagKey.create registry key missing".to_owned())?;
        let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "TagKey.create location missing".to_owned())?;
        tag_key(rt, &mut lock(state), registry_key, location).map(Some)
    });
    reg(loader, state, count, "net/minecraft/tags/TagKey", "location", "()Lnet/minecraft/resources/ResourceLocation;", |state, _, args| {
        let handle = recv_handle(args)?;
        let location = lock(state).tag_keys.get(&handle.0).map(|t| t.1).ok_or_else(|| "TagKey.location on non-TagKey".to_owned())?;
        Ok(Some(JValue::Ref(location)))
    });
    reg(loader, state, count, "net/minecraft/tags/TagKey", "registry", "()Lnet/minecraft/resources/ResourceKey;", |state, _, args| {
        let handle = recv_handle(args)?;
        let registry = lock(state).tag_keys.get(&handle.0).map(|t| t.0).ok_or_else(|| "TagKey registry unavailable".to_owned())?;
        Ok(Some(JValue::Ref(registry)))
    });
    for (owner, id) in [
        ("net/minecraft/tags/ItemTags", "minecraft:item"),
        ("net/minecraft/tags/BlockTags", "minecraft:block"),
        ("net/minecraft/tags/FluidTags", "minecraft:fluid"),
    ] {
        reg(loader, state, count, owner, "create", "(Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/tags/TagKey;", move |state, rt, args| {
            let location = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "TagKey.create location missing".to_owned())?;
            let mut st = lock(state);
            let registry = tag_registry(rt, &mut st, id);
            tag_key(rt, &mut st, registry, location).map(Some)
        });
    }

    // ---- Shim Pack #3: math / creative tab / level resource / packets / reflection / loader misc ----
    reg(loader, state, count, "java/lang/System", "currentTimeMillis", "()J", |_, rt, _| {
        Ok(Some(JValue::I64(rt.world.current_tick().saturating_mul(50) as i64)))
    });
    reg(loader, state, count, "java/lang/System", "nanoTime", "()J", |_, rt, _| {
        Ok(Some(JValue::I64(rt.world.current_tick().saturating_mul(50_000_000) as i64)))
    });
    reg(loader, state, count, "java/lang/System", "identityHashCode", "(Ljava/lang/Object;)I", |_, _, args| {
        let code = match args.first().copied() {
            Some(JValue::Ref(h)) => h.0,
            _ => 0,
        };
        Ok(Some(JValue::I32(code)))
    });
    reg(loader, state, count, "java/lang/System", "registerNatives", "()V", |_, _, _| Ok(None));
    reg(loader, state, count, "java/lang/System", "arraycopy", "(Ljava/lang/Object;ILjava/lang/Object;II)V", |_, rt, args| {
        let src = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "System.arraycopy null src".to_owned())?;
        let src_pos = i32_arg(args, 1)?.max(0) as usize;
        let dst = args.get(2).and_then(|v| v.as_ref()).ok_or_else(|| "System.arraycopy null dst".to_owned())?;
        let dst_pos = i32_arg(args, 3)?.max(0) as usize;
        let len = i32_arg(args, 4)?.max(0) as usize;
        let mut copied = Vec::with_capacity(len);
        for offset in 0..len {
            copied.push(array_elem_of(rt, src, src_pos + offset).unwrap_or(JValue::Null));
        }
        for (offset, val) in copied.into_iter().enumerate() {
            set_array_elem(rt, dst, dst_pos + offset, val);
        }
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/level/block/entity/BlockEntity", "<init>", "(Lnet/minecraft/world/level/block/entity/BlockEntityType;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let pos = args.get(2).copied().unwrap_or(JValue::Null);
        let _ = rt;
        let mut st = lock(state);
        st.block_entity_positions.insert(handle.0, pos);
        set_object_prop(&mut st, handle, "block_entity_type", args.get(1).copied().unwrap_or(JValue::Null));
        set_object_prop(&mut st, handle, "block_entity_state", args.get(3).copied().unwrap_or(JValue::Null));
        Ok(None)
    });

    // ---- Shim Pack #3: reflection / logging / mod list / event bus / minecraft singleton ----
    reg_ctx(loader, state, count, "java/lang/Class", "getSuperclass", "()Ljava/lang/Class;", |loader, _, rt, args| {
        let class_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Class.getSuperclass receiver missing".to_owned())?;
        let Some(class_name) = loader.class_name_of_object(class_handle).map(str::to_owned) else {
            return Ok(Some(JValue::Null));
        };
        match loader.superclass_of(&class_name) {
            Some(super_name) => Ok(Some(loader.class_object_for_name(&super_name, rt))),
            None => Ok(Some(JValue::Null)),
        }
    });
    reg_ctx(loader, state, count, "java/lang/Class", "getComponentType", "()Ljava/lang/Class;", |loader, _, rt, args| {
        let class_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Class.getComponentType receiver missing".to_owned())?;
        let Some(class_name) = loader.class_name_of_object(class_handle).map(str::to_owned) else {
            return Ok(Some(JValue::Null));
        };
        if let Some(rest) = class_name.strip_prefix('[') {
            let component = rest
                .strip_prefix('L')
                .and_then(|s| s.strip_suffix(';'))
                .unwrap_or(rest);
            return Ok(Some(loader.class_object_for_name(component, rt)));
        }
        Ok(Some(loader.class_object_for_name("java/lang/Object", rt)))
    });
    reg_ctx(loader, state, count, "java/lang/Class", "isPrimitive", "()Z", |loader, _, _, args| {
        let class_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Class.isPrimitive receiver missing".to_owned())?;
        let is_prim = loader
            .class_name_of_object(class_handle)
            .is_some_and(|n| matches!(n, "boolean" | "byte" | "char" | "short" | "int" | "long" | "float" | "double" | "void" | "Z" | "B" | "C" | "S" | "I" | "J" | "F" | "D" | "V"));
        Ok(Some(JValue::I32(i32::from(is_prim))))
    });
    reg_ctx(loader, state, count, "java/lang/Class", "isArray", "()Z", |loader, _, _, args| {
        let class_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Class.isArray receiver missing".to_owned())?;
        let is_arr = loader
            .class_name_of_object(class_handle)
            .is_some_and(|n| n.starts_with('['));
        Ok(Some(JValue::I32(i32::from(is_arr))))
    });
    class_modifiers::register(loader, state, count);
    reg_ctx(loader, state, count, "java/lang/Class", "isAssignableFrom", "(Ljava/lang/Class;)Z", |loader, _, _, args| {
        let target_h = args.first().and_then(|v| v.as_ref());
        let other_h = args.get(1).and_then(|v| v.as_ref());
        let (Some(th), Some(oh)) = (target_h, other_h) else {
            return Ok(Some(JValue::I32(0)));
        };
        let target = loader.class_name_of_object(th).map(str::to_owned);
        let other = loader.class_name_of_object(oh).map(str::to_owned);
        let ok = match (target, other) {
            (Some(t), Some(o)) => loader.is_assignable_from(&t, &o),
            _ => false,
        };
        Ok(Some(JValue::I32(i32::from(ok))))
    });
    for (method, desc) in [
        ("getDeclaredMethods0", "(Z)[Ljava/lang/reflect/Method;"),
        ("getDeclaredClasses0", "()[Ljava/lang/Class;"),
        ("getNestMembers0", "()[Ljava/lang/Class;"),
        ("getPermittedSubclasses0", "()[Ljava/lang/Class;"),
        ("getRecordComponents0", "()[Ljava/lang/reflect/RecordComponent;"),
    ] {
        reg(loader, state, count, "java/lang/Class", method, desc, |_, rt, _| {
            Ok(Some(alloc_object_array(rt, &[])))
        });
    }
    reg_ctx(loader, state, count, "java/lang/Class", "getInterfaces0", "()[Ljava/lang/Class;", |loader, _, rt, args| {
        let ifaces = args
            .first()
            .and_then(|v| v.as_ref())
            .and_then(|h| loader.class_name_of_object(h).map(str::to_owned))
            .map(|cn| loader.interfaces_of(&cn))
            .unwrap_or_default();
        let elems: Vec<JValue> = ifaces
            .into_iter()
            .map(|name| loader.class_object_for_name(&name, rt))
            .collect();
        Ok(Some(alloc_object_array(rt, &elems)))
    });
    reg_ctx(loader, state, count, "java/lang/Class", "initClassName", "()Ljava/lang/String;", |loader, _, rt, args| {
        let name = args
            .first()
            .and_then(|v| v.as_ref())
            .and_then(|h| loader.class_name_of_object(h).map(str::to_owned))
            .unwrap_or_else(|| "java/lang/Object".to_owned())
            .replace('/', ".");
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });
    reg_ctx(loader, state, count, "java/lang/Class", "getPrimitiveClass", "(Ljava/lang/String;)Ljava/lang/Class;", |loader, _, rt, args| {
        let name = str_arg(rt, args, 0).unwrap_or_else(|_| "int".to_owned());
        Ok(Some(loader.class_object_for_name(&name, rt)))
    });
    reg(loader, state, count, "java/lang/Class", "getNestHost0", "()Ljava/lang/Class;", |_, _, args| {
        Ok(Some(args.first().copied().unwrap_or(JValue::Null)))
    });
    reg(loader, state, count, "java/lang/Class", "registerNatives", "()V", |_, _, _| Ok(None));
    for (method, desc) in [
        ("getEnclosingMethod0", "()[Ljava/lang/Object;"),
        ("getDeclaringClass0", "()Ljava/lang/Class;"),
        ("getSimpleBinaryName0", "()Ljava/lang/String;"),
        ("getGenericSignature0", "()Ljava/lang/String;"),
    ] {
        reg(loader, state, count, "java/lang/Class", method, desc, |_, _, _| Ok(Some(JValue::Null)));
    }
    for (method, desc) in [
        ("isRecord0", "()Z"),
        ("isHidden", "()Z"),
        ("desiredAssertionStatus0", "(Ljava/lang/Class;)Z"),
    ] {
        reg(loader, state, count, "java/lang/Class", method, desc, |_, _, _| Ok(Some(JValue::I32(0))));
    }
    reg(loader, state, count, "java/lang/Class", "getClassFileVersion0", "()I", |_, _, _| Ok(Some(JValue::I32(65))));
    reg(loader, state, count, "java/lang/Class", "getClassAccessFlagsRaw0", "()I", |_, _, _| Ok(Some(JValue::I32(1))));
    reg_ctx(loader, state, count, "jdk/internal/reflect/Reflection", "getCallerClass", "()Ljava/lang/Class;", |loader, _, rt, _| {
        let caller = loader.parent_class().map(str::to_owned);
        Ok(Some(caller.map_or(JValue::Null, |name| loader.class_object_for_name(&name, rt))))
    });
    reg(loader, state, count, "jdk/internal/reflect/Reflection", "getClassAccessFlags", "(Ljava/lang/Class;)I", |_, _, _| Ok(Some(JValue::I32(1))));
    reg(loader, state, count, "jdk/internal/reflect/Reflection", "areNestMates", "(Ljava/lang/Class;Ljava/lang/Class;)Z", |_, _, _| Ok(Some(JValue::I32(1))));
    reg(loader, state, count, "java/security/AccessController", "ensureMaterializedForStackWalk", "(Ljava/lang/Object;)V", |_, _, _| Ok(None));
    reg(loader, state, count, "java/security/AccessController", "getStackAccessControlContext", "()Ljava/security/AccessControlContext;", |_, _, _| Ok(Some(JValue::Null)));
    reg(loader, state, count, "java/security/AccessController", "getInheritedAccessControlContext", "()Ljava/security/AccessControlContext;", |_, _, _| Ok(Some(JValue::Null)));
    for desc in [
        "(Ljava/security/PrivilegedAction;)Ljava/lang/Object;",
        "(Ljava/security/PrivilegedExceptionAction;)Ljava/lang/Object;",
    ] {
        reg_ctx(loader, state, count, "java/security/AccessController", "doPrivileged", desc, |loader, _, rt, args| {
            let Some(action) = args.first().and_then(|v| v.as_ref()) else {
                return Ok(Some(JValue::Null));
            };
            loader
                .invoke_virtual(action, "run", "()Ljava/lang/Object;", &[], rt)
                .map(|opt| Some(opt.unwrap_or(JValue::Null)))
        });
    }
    for method in ["newInstance", "newArray"] {
        reg(loader, state, count, "java/lang/reflect/Array", method, "(Ljava/lang/Class;I)Ljava/lang/Object;", |_, rt, args| {
            let len = i32_arg(args, 1)?.max(0) as usize;
            let elems = vec![JValue::Null; len];
            Ok(Some(alloc_object_array(rt, &elems)))
        });
    }
    reg_ctx(loader, state, count, "jdk/internal/misc/Unsafe", "getUnsafe", "()Ljdk/internal/misc/Unsafe;", |loader, state, rt, _| {
        let existing = lock(state)
            .object_props
            .get(&0)
            .and_then(|p| p.get("jdk_unsafe"))
            .copied();
        if let Some(val) = existing {
            return Ok(Some(val));
        }
        let handle = loader
            .new_instance("jdk/internal/misc/Unsafe", rt)
            .unwrap_or_else(|_| rt.heap.alloc_instance(ClassId::OBJECT, 0));
        lock(state)
            .object_props
            .entry(0)
            .or_default()
            .insert("jdk_unsafe".to_owned(), JValue::Ref(handle));
        Ok(Some(JValue::Ref(handle)))
    });
    reg_ctx(loader, state, count, "jdk/internal/misc/Unsafe", "objectFieldOffset0", "(Ljava/lang/reflect/Field;)J", |loader, _, rt, args| {
        let field = recv_handle(&args[1..])?;
        let (owner, name) = reflected_fields::identity(loader, rt, field)?;
        let Some(meta) = loader.loaded_class(&owner).and_then(|c| c.fields.iter().find(|f| f.name == name)) else {
            return Err(ClassLoadError::FieldNotFound(format!("{owner}.{name}")));
        };
        if meta.is_static {
            return Err(loader.implicit_exception("java/lang/IllegalArgumentException", rt));
        }
        let slot = loader.field_slot(&owner, &name, &meta.descriptor)
            .ok_or_else(|| ClassLoadError::FieldNotFound(format!("{owner}.{name}")))?;
        Ok(Some(JValue::I64(slot as i64)))
    });
    reg_ctx(loader, state, count, "jdk/internal/misc/Unsafe", "objectFieldOffset", "(Ljava/lang/Class;Ljava/lang/String;)J", |loader, _, rt, args| {
        let cls = args.get(1).and_then(|v| v.as_ref());
        let field_name = str_arg(rt, args, 2).unwrap_or_default();
        let slot = cls
            .and_then(|h| loader.class_name_of_object(h).map(str::to_owned))
            .and_then(|cn| loader.field_slot_by_name(&cn, &field_name))
            .unwrap_or(0);
        Ok(Some(JValue::I64(slot as i64)))
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "compareAndSetReference", "(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::I32(0)));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let expected = args.get(3).copied().unwrap_or(JValue::Null);
        let new_val = args.get(4).copied().unwrap_or(JValue::Null);
        let current = rt.heap.get_field(obj, slot).unwrap_or(JValue::Null);
        if current == expected {
            let _ = rt.heap.set_field(obj, slot, new_val);
            Ok(Some(JValue::I32(1)))
        } else {
            Ok(Some(JValue::I32(0)))
        }
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "compareAndSetInt", "(Ljava/lang/Object;JII)Z", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::I32(0)));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let expected = i32_arg(args, 3)?;
        let new_val = i32_arg(args, 4)?;
        let current = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i32()).unwrap_or(0);
        if current == expected {
            let _ = rt.heap.set_field(obj, slot, JValue::I32(new_val));
            Ok(Some(JValue::I32(1)))
        } else {
            Ok(Some(JValue::I32(0)))
        }
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "compareAndSetLong", "(Ljava/lang/Object;JJJ)Z", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::I32(0)));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let expected = i64_arg(args, 3)?;
        let new_val = i64_arg(args, 4)?;
        let current = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i64()).unwrap_or(0);
        if current == expected {
            let _ = rt.heap.set_field(obj, slot, JValue::I64(new_val));
            Ok(Some(JValue::I32(1)))
        } else {
            Ok(Some(JValue::I32(0)))
        }
    });
    for method in ["getReferenceVolatile", "getReferenceAcquire", "getReference"] {
        reg(loader, state, count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;J)Ljava/lang/Object;", |_, rt, args| {
            let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
                return Ok(Some(JValue::Null));
            };
            let slot = i64_arg(args, 2)?.max(0) as usize;
            Ok(Some(rt.heap.get_field(obj, slot).unwrap_or(JValue::Null)))
        });
    }
    for method in ["putReferenceVolatile", "putReferenceRelease", "putReference"] {
        reg(loader, state, count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;JLjava/lang/Object;)V", |_, rt, args| {
            if let Some(obj) = args.get(1).and_then(|v| v.as_ref()) {
                let slot = i64_arg(args, 2)?.max(0) as usize;
                let val = args.get(3).copied().unwrap_or(JValue::Null);
                let _ = rt.heap.set_field(obj, slot, val);
            }
            Ok(None)
        });
    }
    reg(loader, state, count, "java/util/concurrent/ConcurrentLinkedQueue", "offer", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = args.get(1).copied().unwrap_or(JValue::Null);
        lock(state).lists.entry(handle.0).or_default().push(value);
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, state, count, "java/util/concurrent/ConcurrentLinkedQueue", "poll", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let list = st.lists.entry(handle.0).or_default();
        Ok(Some(if list.is_empty() { JValue::Null } else { list.remove(0) }))
    });
    reg(loader, state, count, "java/util/concurrent/ConcurrentLinkedQueue", "peek", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        Ok(Some(st.lists.get(&handle.0).and_then(|l| l.first().copied()).unwrap_or(JValue::Null)))
    });
    reg(loader, state, count, "java/lang/Float", "floatToRawIntBits", "(F)I", |_, _, args| {
        Ok(Some(JValue::I32((f32_arg(args, 0)?).to_bits() as i32)))
    });
    reg(loader, state, count, "java/lang/Float", "intBitsToFloat", "(I)F", |_, _, args| {
        Ok(Some(JValue::F64(f64::from(f32::from_bits(i32_arg(args, 0)? as u32)))))
    });
    reg(loader, state, count, "java/lang/Double", "doubleToRawLongBits", "(D)J", |_, _, args| {
        Ok(Some(JValue::I64((f64_arg(args, 0)?).to_bits() as i64)))
    });
    reg(loader, state, count, "java/lang/Double", "longBitsToDouble", "(J)D", |_, _, args| {
        Ok(Some(JValue::F64(f64::from_bits(i64_arg(args, 0)? as u64))))
    });
    // This runtime enters through mod code without System.initPhase1. At
    // the VM's native bootstrap boundary publish its private property map
    // for the original VM.getSavedProperty/getSavedProperties bytecode.
    reg_ctx(loader, state, count, "jdk/internal/misc/VM", "initialize", "()V", |loader, state, rt, _| {
        let mut st = lock(state);
        system_properties(loader, &mut st, rt)?;
        let saved = st.boot_properties.ok_or_else(|| "missing VM startup properties".to_owned())?;
        loader.set_static("jdk/internal/misc/VM", "savedProps", JValue::Ref(saved));
        Ok(None)
    });
    // Java caches this at VM startup. Changing the public property must
    // not change a later Writer.newLine() or the identity of this String.
    reg_ctx(loader, state, count, "java/lang/System", "lineSeparator", "()Ljava/lang/String;", |loader, state, rt, _| {
        let mut st = lock(state);
        system_properties(loader, &mut st, rt)?;
        let separator = st.boot_properties.and_then(|saved| st.maps.get(&saved.0))
            .and_then(|values| values.get(&string_key("line.separator"))).copied()
            .ok_or_else(|| "missing startup line separator".to_owned())?;
        Ok(Some(separator))
    });
    reg_ctx(loader, state, count, "java/lang/System", "setProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", |loader, state, rt, args| {
        if is_null_value(args[0]) {
            return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
        }
        let key = str_arg(rt, args, 0)?;
        if key.is_empty() {
            return Err(loader.implicit_exception("java/lang/IllegalArgumentException", rt));
        }
        if is_null_value(args[1]) {
            return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
        }
        let mut st = lock(state);
        let handle = system_properties(loader, &mut st, rt)?;
        let map = st.maps.get_mut(&handle.0).ok_or_else(|| "missing System properties".to_owned())?;
        Ok(Some(map.insert(string_key(&key), args[1]).unwrap_or(JValue::Null)))
    });
    reg_ctx(loader, state, count, "java/lang/System", "getProperties", "()Ljava/util/Properties;", |loader, state, rt, _| {
        Ok(Some(JValue::Ref(system_properties(loader, &mut lock(state), rt)?)))
    });
    for descriptor in [
        "(Ljava/lang/String;)Ljava/lang/String;",
        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
    ] {
        reg_ctx(loader, state, count, "java/lang/System", "getProperty", descriptor, |loader, state, rt, args| {
            if args.first().copied().is_some_and(is_null_value) {
                return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
            }
            let key = str_arg(rt, args, 0)?;
            if key.is_empty() {
                return Err(loader.implicit_exception("java/lang/IllegalArgumentException", rt));
            }
            let mut st = lock(state);
            let handle = system_properties(loader, &mut st, rt)?;
            let value = st.maps[&handle.0].get(&string_key(&key)).copied();
            Ok(Some(value.or_else(|| args.get(1).copied()).unwrap_or(JValue::Null)))
        });
    }
    reg(loader, state, count, "java/util/Properties", "getProperty", "(Ljava/lang/String;)Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = heap_string(rt, args.get(1).copied().unwrap_or(JValue::Null)).unwrap_or_default();
        let val = lock(state).maps.get(&handle.0).and_then(|m| m.get(&string_key(&key)).copied());
        Ok(Some(val.unwrap_or(JValue::Null)))
    });
    reg(loader, state, count, "java/util/Properties", "getProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = heap_string(rt, args.get(1).copied().unwrap_or(JValue::Null)).unwrap_or_default();
        let default = args.get(2).copied().unwrap_or(JValue::Null);
        let val = lock(state).maps.get(&handle.0).and_then(|m| m.get(&string_key(&key)).copied());
        Ok(Some(val.unwrap_or(default)))
    });
    reg(loader, state, count, "java/lang/Runtime", "availableProcessors", "()I", |_, _, _| {
        let cpus = std::thread::available_parallelism().map(std::num::NonZeroUsize::get).unwrap_or(4);
        Ok(Some(JValue::I32(i32::try_from(cpus).unwrap_or(4))))
    });
    reg(loader, state, count, "java/lang/Thread", "registerNatives", "()V", |_, _, _| {
        Ok(None)
    });
    stack_walker::register(loader, state, count);
    thread_groups::register(loader, state, count);
    voxel_shapes::register(loader, state, count);
    reg(loader, state, count, "java/lang/String", "intern", "()Ljava/lang/String;", |_, rt, args| {
        let handle = recv_handle(args)?;
        let Some(text) = heap_string(rt, JValue::Ref(handle)) else {
            return Ok(Some(JValue::Ref(handle)));
        };
        let canonical = rt.heap.intern_string(text, Some(handle));
        Ok(Some(JValue::Ref(canonical)))
    });
    for desc in [
        "(I)Ljava/lang/Class;",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        "(Ljava/lang/Class;)Ljava/lang/Class;",
        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Class;",
    ] {
        reg_ctx(loader, state, count, "org/apache/logging/log4j/util/StackLocatorUtil", "getCallerClass", desc, |loader, _, rt, _| {
            Ok(Some(loader.class_object_for_name("java/lang/Object", rt)))
        });
    }
    for desc in [
        "(Z)Lorg/apache/logging/log4j/spi/LoggerContext;",
        "(Ljava/lang/ClassLoader;Z)Lorg/apache/logging/log4j/spi/LoggerContext;",
        "(Ljava/lang/ClassLoader;ZLjava/net/URI;)Lorg/apache/logging/log4j/spi/LoggerContext;",
    ] {
        reg(loader, state, count, "org/apache/logging/log4j/LogManager", "getContext", desc, |_, rt, _| {
            Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
        });
    }
    for desc in [
        "(Ljava/lang/String;Lorg/apache/logging/log4j/Level;)V",
        "(Ljava/util/Map;)V",
        "(Ljava/lang/Class;Lorg/apache/logging/log4j/Level;)V",
    ] {
        reg(loader, state, count, "org/apache/logging/log4j/core/config/Configurator", "setLevel", desc, |_, _, _| {
            Ok(None)
        });
    }
    service_loader::register(loader, state, count);
    reg(loader, state, count, "java/nio/file/Path", "getFileSystem", "()Ljava/nio/file/FileSystem;", |state, rt, _| {
        let mut st = lock(state);
        let handle = *st.default_file_system.get_or_insert_with(|| {
            rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_FILE_SYSTEM, 0)
        });
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/nio/file/FileSystems", "getDefault", "()Ljava/nio/file/FileSystem;", |state, rt, _| {
        let mut st = lock(state);
        let handle = *st.default_file_system.get_or_insert_with(|| {
            rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_FILE_SYSTEM, 0)
        });
        Ok(Some(JValue::Ref(handle)))
    });
    directories::register(loader, state, count);
    path_operations::register(loader, state, count);
    system_streams::register(loader, state, count);
    reg(loader, state, count, "java/util/concurrent/atomic/AtomicLong", "VMSupportsCS8", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(1)))
    });
    for method in ["getIntVolatile", "getIntAcquire", "getInt"] {
        reg(loader, state, count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;J)I", |_, rt, args| {
            let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
                return Ok(Some(JValue::I32(0)));
            };
            let slot = i64_arg(args, 2)?.max(0) as usize;
            let val = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i32()).unwrap_or(0);
            Ok(Some(JValue::I32(val)))
        });
    }
    for method in ["putIntVolatile", "putIntRelease", "putInt"] {
        reg(loader, state, count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;JI)V", |_, rt, args| {
            if let Some(obj) = args.get(1).and_then(|v| v.as_ref()) {
                let slot = i64_arg(args, 2)?.max(0) as usize;
                let val = i32_arg(args, 3)?;
                let _ = rt.heap.set_field(obj, slot, JValue::I32(val));
            }
            Ok(None)
        });
    }
    for method in ["getLongVolatile", "getLongAcquire", "getLong"] {
        reg(loader, state, count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;J)J", |_, rt, args| {
            let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
                return Ok(Some(JValue::I64(0)));
            };
            let slot = i64_arg(args, 2)?.max(0) as usize;
            let val = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i64()).unwrap_or(0);
            Ok(Some(JValue::I64(val)))
        });
    }
    for method in ["putLongVolatile", "putLongRelease", "putLong"] {
        reg(loader, state, count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;JJ)V", |_, rt, args| {
            if let Some(obj) = args.get(1).and_then(|v| v.as_ref()) {
                let slot = i64_arg(args, 2)?.max(0) as usize;
                let val = i64_arg(args, 3)?;
                let _ = rt.heap.set_field(obj, slot, JValue::I64(val));
            }
            Ok(None)
        });
    }
    for fence in ["fullFence", "loadFence", "storeFence"] {
        reg(loader, state, count, "jdk/internal/misc/Unsafe", fence, "()V", |_, _, _| {
            Ok(None)
        });
    }
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "park", "(ZJ)V", |_, _, _| {
        Ok(None)
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "unpark", "(Ljava/lang/Object;)V", |_, _, _| {
        Ok(None)
    });
    reg_ctx(loader, state, count, "jdk/internal/misc/PreviewFeatures", "isPreviewEnabled", "()Z", |loader, _, _, _| {
        Ok(Some(JValue::I32(i32::from(loader.preview_enabled()))))
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "registerNatives", "()V", |_, _, _| {
        Ok(None)
    });
    reg(loader, state, count, "jdk/internal/misc/CDS", "isDumpingClassList0", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, state, count, "jdk/internal/misc/CDS", "isDumpingArchive0", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, state, count, "jdk/internal/misc/CDS", "isSharingEnabled0", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, state, count, "jdk/internal/misc/CDS", "initializeFromArchive", "(Ljava/lang/Class;)V", |_, _, _| {
        Ok(None)
    });
    reg(loader, state, count, "jdk/internal/misc/CDS", "getRandomSeedForDumping", "()J", |_, _, _| {
        Ok(Some(JValue::I64(0)))
    });
    // HotSpot initializes Reference at VM startup. For a lazy JDK index,
    // run its original initializer before the first shared-service read.
    // The embedded VM starts after System.initPhase1. Install the JDK's own
    // accessor lazily, preserving an already installed provider.
    reg_ctx(loader, state, count, "jdk/internal/access/SharedSecrets", "getJavaLangAccess", "()Ljdk/internal/access/JavaLangAccess;", |loader, _, rt, _| {
        let owner = "jdk/internal/access/SharedSecrets";
        loader.ensure_initialized(owner, rt)?;
        if loader.get_static(owner, "javaLangAccess").is_none_or(is_null_value) {
            loader.invoke_static("java/lang/System", "setJavaLangAccess", "()V", &[], rt)?;
        }
        let access = loader.get_static(owner, "javaLangAccess").filter(|v| !is_null_value(*v))
            .ok_or_else(|| "System.setJavaLangAccess did not install a provider".to_owned())?;
        Ok(Some(access))
    });
    reg_ctx(loader, state, count, "jdk/internal/access/SharedSecrets", "getJavaLangRefAccess", "()Ljdk/internal/access/JavaLangRefAccess;", |loader, _, rt, _| {
        loader.ensure_initialized("jdk/internal/access/SharedSecrets", rt)?;
        loader.ensure_initialized("java/lang/ref/Reference", rt)?;
        let access = loader.get_static("jdk/internal/access/SharedSecrets", "javaLangRefAccess")
            .filter(|v| v.as_ref().is_some())
            .ok_or_else(|| "Reference did not install JavaLangRefAccess".to_owned())?;
        Ok(Some(access))
    });
    reg_ctx(loader, state, count, "java/lang/ref/Reference", "get0", "()Ljava/lang/Object;", |loader, _, rt, args| {
        let handle = recv_handle(args)?;
        let slot = loader
            .field_slot("java/lang/ref/Reference", "referent", "Ljava/lang/Object;")
            .unwrap_or(0);
        Ok(Some(rt.heap.get_field(handle, slot).unwrap_or(JValue::Null)))
    });
    reg_ctx(loader, state, count, "java/lang/ref/Reference", "refersTo0", "(Ljava/lang/Object;)Z", |loader, _, rt, args| {
        let handle = recv_handle(args)?;
        let target = args.get(1).copied().unwrap_or(JValue::Null);
        let slot = loader
            .field_slot("java/lang/ref/Reference", "referent", "Ljava/lang/Object;")
            .unwrap_or(0);
        let referent = rt.heap.get_field(handle, slot).unwrap_or(JValue::Null);
        Ok(Some(JValue::I32(i32::from(referent == target))))
    });
    reg_ctx(loader, state, count, "java/lang/ref/Reference", "clear0", "()V", |loader, _, rt, args| {
        let handle = recv_handle(args)?;
        let slot = loader
            .field_slot("java/lang/ref/Reference", "referent", "Ljava/lang/Object;")
            .unwrap_or(0);
        let _ = rt.heap.set_field(handle, slot, JValue::Null);
        Ok(None)
    });
    reg(loader, state, count, "java/lang/StringUTF16", "isBigEndian", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, state, count, "java/lang/Throwable", "fillInStackTrace", "(I)Ljava/lang/Throwable;", |_, _, args| {
        Ok(Some(args.first().copied().unwrap_or(JValue::Null)))
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "getAndAddInt", "(Ljava/lang/Object;JI)I", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::I32(0)));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let delta = i32_arg(args, 3)?;
        let old = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i32()).unwrap_or(0);
        let _ = rt.heap.set_field(obj, slot, JValue::I32(old.wrapping_add(delta)));
        Ok(Some(JValue::I32(old)))
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "getAndAddLong", "(Ljava/lang/Object;JJ)J", |state, rt, args| {
        let offset = i64_arg(args, 2)?;
        let delta = i64_arg(args, 3)?;
        if matches!(args.get(1), Some(JValue::Null)) {
            return thread_groups::atomic_add(state, offset, delta).map_err(|e|e.to_string());
        }
        let obj = recv_handle(&args[1..])?;
        let slot = usize::try_from(offset).map_err(|_| "invalid atomic field offset".to_owned())?;
        let old = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i64()).unwrap_or(0);
        let _ = rt.heap.set_field(obj, slot, JValue::I64(old.wrapping_add(delta)));
        Ok(Some(JValue::I64(old)))
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "getAndSetInt", "(Ljava/lang/Object;JI)I", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::I32(0)));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let new_val = i32_arg(args, 3)?;
        let old = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i32()).unwrap_or(0);
        let _ = rt.heap.set_field(obj, slot, JValue::I32(new_val));
        Ok(Some(JValue::I32(old)))
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "getAndSetLong", "(Ljava/lang/Object;JJ)J", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::I64(0)));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let new_val = i64_arg(args, 3)?;
        let old = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i64()).unwrap_or(0);
        let _ = rt.heap.set_field(obj, slot, JValue::I64(new_val));
        Ok(Some(JValue::I64(old)))
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "getAndSetReference", "(Ljava/lang/Object;JLjava/lang/Object;)Ljava/lang/Object;", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::Null));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let new_val = args.get(3).copied().unwrap_or(JValue::Null);
        let old = rt.heap.get_field(obj, slot).ok().unwrap_or(JValue::Null);
        let _ = rt.heap.set_field(obj, slot, new_val);
        Ok(Some(old))
    });
    reg(loader, state, count, "jdk/internal/misc/Unsafe", "arrayBaseOffset0", "(Ljava/lang/Class;)I", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg_ctx(loader, state, count, "jdk/internal/misc/Unsafe", "arrayIndexScale0", "(Ljava/lang/Class;)I", |loader, _, rt, args| {
        // ArraysSupport derives its vector width from long[]. A unit stride
        // for every primitive made the JDK attempt overlapping 8-byte reads.
        // References still use one slot in the interpreter's reference heap.
        let mirror = args.get(1).and_then(|v| v.as_ref())
            .ok_or_else(|| loader.implicit_exception("java/lang/NullPointerException", rt))?;
        let width = match loader.class_name_of_object(mirror) {
            Some("[Z" | "[B") => 1,
            Some("[S" | "[C") => 2,
            Some("[I" | "[F") => 4,
            Some("[J" | "[D") => 8,
            Some(name) if name.starts_with("[L") || name.starts_with("[[") => 1,
            // This HotSpot build attempts to throw java/lang/InvalidClassException
            // for non-arrays. The class does not exist in java.lang.
            _ => return Err(loader.implicit_exception("java/lang/NoClassDefFoundError", rt)),
        };
        Ok(Some(JValue::I32(width)))
    });
    reg_ctx(loader, state, count, "jdk/internal/misc/Unsafe", "allocateUninitializedArray", "(Ljava/lang/Class;I)Ljava/lang/Object;", |loader, _, rt, args| {
        let cls = args.get(1).and_then(|v| v.as_ref());
        let len = i32_arg(args, 2)?.max(0) as usize;
        let default = match cls.and_then(|h| loader.class_name_of_object(h)) {
            Some("long" | "J") => JValue::I64(0),
            Some("float" | "double" | "F" | "D") => JValue::F64(0.0),
            Some("boolean" | "byte" | "char" | "short" | "int" | "Z" | "B" | "C" | "S" | "I") => JValue::I32(0),
            _ => JValue::I32(0),
        };
        let elems = vec![default; len];
        Ok(Some(alloc_object_array(rt, &elems)))
    });
    reg(loader, state, count, "net/neoforged/fml/ModList", "get", "()Lnet/neoforged/fml/ModList;", |state, rt, _| {
        let mut st = lock(state);
        if st.mod_list.is_none() {
            let handle = rt.heap.alloc_instance(SHIM_CLASS_MOD_LIST, 0);
            st.mod_list = Some(JValue::Ref(handle));
        }
        Ok(Some(st.mod_list.unwrap_or(JValue::Null)))
    });
    reg(loader, state, count, "net/neoforged/fml/ModList", "getAllScanData", "()Ljava/util/List;", |state, rt, _| {
        let list = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list.0, Vec::new());
        Ok(Some(JValue::Ref(list)))
    });
    reg(loader, state, count, "net/neoforged/fml/ModList", "getModFileById", "(Ljava/lang/String;)Lnet/neoforged/neoforgespi/language/IModFileInfo;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
    });
    reg(loader, state, count, "net/neoforged/neoforgespi/language/IModFileInfo", "getFile", "()Lnet/neoforged/neoforgespi/locating/IModFile;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
    });
    reg(loader, state, count, "net/neoforged/neoforgespi/locating/IModFile", "getScanResult", "()Lnet/neoforged/neoforgespi/language/ModFileScanData;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
    });
    reg(loader, state, count, "net/neoforged/neoforgespi/language/ModFileScanData", "getAnnotations", "()Ljava/util/Set;", |state, rt, _| {
        let set = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
        lock(state).sets.insert(set.0, Vec::new());
        Ok(Some(JValue::Ref(set)))
    });
    logger_identity::register(loader, state, count);
    logging_markers::register(loader, state, count);
    netty_maps::register(loader, state, count);
    for (field, relative) in [
        ("CONFIGDIR", "config"),
        ("DEFAULTCONFIGSDIR", "defaultconfigs"),
        ("FMLCONFIG", "config/fml.toml"),
        ("GAMEDIR", ""),
        ("MODSDIR", "mods"),
    ] {
        let captured = state.clone();
        loader.register_static_field_factory(
            "net/neoforged/fml/loading/FMLPaths", field, "Lnet/neoforged/fml/loading/FMLPaths;",
            Arc::new(move |rt| {
                let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
                set_object_prop(&mut lock(&captured), handle, "relative", JValue::Ref(rt.heap.alloc_string(relative)));
                JValue::Ref(handle)
            }),
        );
    }
    reg_ctx(loader, state, count, "net/neoforged/fml/loading/FMLPaths", "get", "()Ljava/nio/file/Path;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let cached = object_prop_get(&st, handle, "absolutePath");
        if !is_null_value(cached) { return Ok(Some(cached)); }
        let relative = heap_string(rt, object_prop_get(&st, handle, "relative")).ok_or_else(|| "unknown FML path".to_owned())?;
        let mut path = match &loader.isolated_root {
            Some(root) => root.clone(),
            None => std::env::current_dir().map_err(|err| err.to_string())?,
        };
        for component in relative.split('/').filter(|s| !s.is_empty()) { path.push(component); }
        let text = path.into_os_string().into_string().map_err(|_| "non-Unicode FML path".to_owned())?;
        let value = path_operations::alloc_path(&mut st, rt, text);
        set_object_prop(&mut st, handle, "absolutePath", value);
        Ok(Some(value))
    });
    loader.register_static_field(
        "net/neoforged/fml/loading/FMLEnvironment",
        "production",
        "Z",
        JValue::I32(1),
    );
    for owner in ["org/apache/logging/log4j/Logger", "org/slf4j/Logger"] {
        for method in ["info", "warn", "error", "debug", "trace", "fatal"] {
            for desc in [
                "(Ljava/lang/String;)V",
                "(Ljava/lang/Object;)V",
                "(Ljava/lang/String;Ljava/lang/Object;)V",
                "(Ljava/lang/String;Ljava/lang/Object;Ljava/lang/Object;)V",
                "(Ljava/lang/String;[Ljava/lang/Object;)V",
                "(Ljava/lang/String;Ljava/lang/Throwable;)V",
                "(Lorg/apache/logging/log4j/Marker;Ljava/lang/String;)V",
                "(Lorg/apache/logging/log4j/Marker;Ljava/lang/String;Ljava/lang/Object;)V",
                "(Lorg/apache/logging/log4j/Marker;Ljava/lang/String;Ljava/lang/Object;Ljava/lang/Object;)V",
                "(Lorg/apache/logging/log4j/Marker;Ljava/lang/String;[Ljava/lang/Object;)V",
                "(Lorg/slf4j/Marker;Ljava/lang/String;)V",
                "(Lorg/slf4j/Marker;Ljava/lang/String;Ljava/lang/Object;)V",
            ] {
                reg(loader, state, count, owner, method, desc, |_, _, _| Ok(None));
            }
        }
        for method in ["isDebugEnabled", "isTraceEnabled", "isInfoEnabled", "isWarnEnabled", "isErrorEnabled"] {
            reg(loader, state, count, owner, method, "()Z", |_, _, _| Ok(Some(JValue::I32(0))));
        }
    }
    reg(loader, state, count, "net/neoforged/bus/api/IEventBus", "addListener", "(Ljava/util/function/Consumer;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let listener = args.get(1).copied().unwrap_or(JValue::Null);
        lock(state).event_bus_listeners.entry(handle.0).or_default().push(listener);
        Ok(None)
    });
    for (desc, idx) in [
        ("(Lnet/neoforged/bus/api/EventPriority;Ljava/util/function/Consumer;)V", 2_usize),
        ("(ZLjava/util/function/Consumer;)V", 2),
        ("(Ljava/lang/Class;Ljava/util/function/Consumer;)V", 2),
        ("(Lnet/neoforged/bus/api/EventPriority;ZLjava/util/function/Consumer;)V", 3),
        ("(Lnet/neoforged/bus/api/EventPriority;Ljava/lang/Class;Ljava/util/function/Consumer;)V", 3),
        ("(ZLjava/lang/Class;Ljava/util/function/Consumer;)V", 3),
        ("(Lnet/neoforged/bus/api/EventPriority;ZLjava/lang/Class;Ljava/util/function/Consumer;)V", 4),
    ] {
        reg(loader, state, count, "net/neoforged/bus/api/IEventBus", "addListener", desc, move |state, _, args| {
            let handle = recv_handle(args)?;
            let listener = args.get(idx).copied().unwrap_or(JValue::Null);
            lock(state).event_bus_listeners.entry(handle.0).or_default().push(listener);
            Ok(None)
        });
    }
    reg(loader, state, count, "net/neoforged/bus/api/IEventBus", "register", "(Ljava/lang/Object;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let listener = args.get(1).copied().unwrap_or(JValue::Null);
        lock(state).event_bus_listeners.entry(handle.0).or_default().push(listener);
        Ok(None)
    });
    reg(loader, state, count, "net/neoforged/bus/api/IEventBus", "post", "(Lnet/neoforged/bus/api/Event;)Lnet/neoforged/bus/api/Event;", |_, _, args| {
        Ok(Some(args.get(1).copied().unwrap_or(JValue::Null)))
    });
    reg(loader, state, count, "net/minecraft/client/Minecraft", "getInstance", "()Lnet/minecraft/client/Minecraft;", |state, rt, _| {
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
        reg(loader, state, count, "net/minecraft/client/Minecraft", method, desc, move |state, rt, _| {
            let mut st = lock(state);
            if let Some(value) = st.minecraft_objects.get(method) {
                return Ok(Some(*value));
            }
            let value = JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0));
            st.minecraft_objects.insert(method.to_owned(), value);
            Ok(Some(value))
        });
    }
    for owner in [
        "net/minecraft/world/entity/Entity",
        "net/minecraft/world/entity/player/Player",
        "net/minecraft/world/entity/LivingEntity",
        "net/minecraft/server/level/ServerPlayer",
        "net/minecraft/world/entity/item/ItemEntity",
    ] {
        reg(loader, state, count, owner, "level", "()Lnet/minecraft/world/level/Level;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            Ok(Some(entity_level_value(rt, &mut st, handle)))
        });
    }
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getItemInHand", "(Lnet/minecraft/world/InteractionHand;)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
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
                empty_item_stack(rt, &mut st)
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
                    boolean_constant(rt, &mut st, truth != 0)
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
        for row in include_str!("../builtin_registries_1_21_1.tsv").lines() {
            let (field, rest) = row.split_once('\t').expect("registry field");
            let (descriptor, id) = rest.split_once('\t').expect("registry type");
            let captured = state.clone();
            loader.register_static_field_factory(
                "net/minecraft/core/registries/BuiltInRegistries", field, descriptor,
                Arc::new(move |rt| builtin_registry(rt, &mut lock(&captured), id)),
            );
        }
        for row in include_str!("../creative_tabs_1_21_1.tsv").lines() {
            let (field, rest) = row.split_once('\t').expect("tab field");
            let (descriptor, id) = rest.split_once('\t').expect("tab type");
            let (ns, path) = id.split_once(':').expect("tab location");
            let captured = state.clone();
            loader.register_static_field_factory(
                "net/minecraft/world/item/CreativeModeTabs", field, descriptor,
                Arc::new(move |rt| alloc_resource_key(rt, &mut lock(&captured),
                    "minecraft:creative_mode_tab".to_owned(), ns.to_owned(), path.to_owned())),
            );
        }
        // Field names do not determine paths (e.g. BIOME is worldgen/biome).
        // Verify the complete table against bootstrapped stock Java in StackFixture.
        for row in include_str!("../registry_keys_1_21_1.tsv").lines() {
            let (field_name, rest) = row.split_once('\t').expect("registry field");
            let (registry, id) = rest.split_once('\t').expect("registry id");
            let (namespace, path) = id.split_once(':').expect("namespaced key");
            let captured = state.clone();
            loader.register_static_field_factory(
                "net/minecraft/core/registries/Registries",
                field_name,
                "Lnet/minecraft/resources/ResourceKey;",
                Arc::new(move |rt| {
                    let mut st = lock(&captured);
                    alloc_resource_key(
                        rt,
                        &mut st,
                        registry.to_owned(),
                        namespace.to_owned(),
                        path.to_owned(),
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
        const COMPONENTS:&str = "net/minecraft/core/component/DataComponents";
        loader.require_exact_fields(COMPONENTS);
        for row in include_str!("../component_fields_1_21_1.tsv").lines() {
            let (field, rest) = row.split_once('\t').expect("component field");
            let (descriptor,id) = rest.split_once('\t').expect("component registry key");
            let captured = state.clone();
            loader.register_static_field_factory(COMPONENTS, field, descriptor, Arc::new(move |rt| {
                alloc_data_component(rt, &mut lock(&captured), id)
            }));
        }
        // MMT observes the canonical registry and location after stock bootstrap.
        for row in include_str!("../tag_fields_1_21_1.tsv").lines() {
            let (owner, rest) = row.split_once('\t').expect("tag owner");
            let (field, rest) = rest.split_once('\t').expect("tag field");
            let (registry, id) = rest.split_once('\t').expect("tag registry");
            loader.require_exact_fields(owner);
            let captured = state.clone();
            loader.register_static_field_factory(owner, field, "Lnet/minecraft/tags/TagKey;", Arc::new(move |rt| {
                let mut st = lock(&captured);
                let registry = tag_registry(rt, &mut st, registry);
                let (ns, path) = parse_location(id);
                let location = alloc_location(rt, &mut st, ns, path).as_ref().unwrap();
                tag_key(rt, &mut st, registry, location).expect("stock tag identity")
            }));
        }
        // Loader-owned tags use their original initializer and game providers.
        // The field and both registry lookup directions share one per-heap identity.
        loader.require_exact_fields("net/minecraft/world/level/block/Blocks");
        for (name, descriptor, id, _) in stock_blocks() {
            let captured = state.clone();
            loader.register_static_field_factory(
                "net/minecraft/world/level/block/Blocks", name, descriptor,
                Arc::new(move |rt| {
                    let mut st = lock(&captured);
                    let registry = builtin_registry(rt, &mut st, "minecraft:block").as_ref().unwrap();
                    st.registries[&registry.0].entries[id]
                }),
            );
        }
        let captured = state.clone();
        loader.register_static_field_factory(
            "net/minecraft/core/registries/Registries", "ROOT_REGISTRY_NAME",
            "Lnet/minecraft/resources/ResourceLocation;",
            Arc::new(move |rt| alloc_location(rt, &mut lock(&captured), "minecraft".into(), "root".into())),
        );
        // Stock public static final Item identities, checked by StackFixture.
        // The table only supplies identity. Item-specific behavior is separate.
        for name in include_str!("../item_fields_1_21_1.txt").lines() {
            let captured = state.clone();
            loader.register_static_field_factory(
                "net/minecraft/world/item/Items",
                name,
                "Lnet/minecraft/world/item/Item;",
                Arc::new(move |rt| {
                    if name == "AIR" {
                        return air_item(rt, &mut lock(&captured));
                    }
                    let handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_ITEM, 0);
                    lock(&captured).data_components.insert(handle.0, format!("item:{name}"));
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

}
