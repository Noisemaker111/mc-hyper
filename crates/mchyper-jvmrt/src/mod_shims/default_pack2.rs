use super::*;

pub(super) fn register(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {

    // ---- Shim Pack #2: java/lang/Enum ----
    reg(loader, state, count, "java/lang/Enum", "<init>", "(Ljava/lang/String;I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = str_arg(rt, args, 1)?;
        let ordinal = i32_arg(args, 2)?;
        lock(state).enums.insert(handle.0, (name, ordinal));
        Ok(None)
    });
    reg(loader, state, count, "java/lang/Enum", "name", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = lock(state).enums.get(&handle.0).map(|e| e.0.clone()).unwrap_or_default();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });
    reg(loader, state, count, "java/lang/Enum", "ordinal", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let ordinal = lock(state).enums.get(&handle.0).map_or(0, |e| e.1);
        Ok(Some(JValue::I32(ordinal)))
    });
    reg(loader, state, count, "java/lang/Enum", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = lock(state).enums.get(&handle.0).map(|e| e.0.clone()).unwrap_or_default();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });
    reg(loader, state, count, "java/lang/Enum", "equals", "(Ljava/lang/Object;)Z", |_, _, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).and_then(|v| v.as_ref());
        Ok(Some(JValue::I32(i32::from(other == Some(handle)))))
    });

    // ---- Shim Pack #2: java/lang/Class ----
    reg_ctx(loader, state, count, "java/lang/Class", "getName", "()Ljava/lang/String;", |loader, _, rt, args| {
        let name = loader.class_name_of_object(recv_handle(args)?)
            .ok_or_else(|| "Class.getName requires a class mirror".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name.replace('/', ".")))))
    });
    reg_ctx(loader, state, count, "java/lang/Class", "getSimpleName", "()Ljava/lang/String;", |loader, _, rt, args| {
        let name = loader.class_name_of_object(recv_handle(args)?)
            .ok_or_else(|| "Class.getSimpleName requires a class mirror".to_owned())?;
        let tail = name.rsplit(['/', '.']).next().unwrap_or(name);
        let simple = tail.rsplit(['$']).next().unwrap_or(tail).to_owned();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(simple))))
    });

    // ---- Shim Pack #2: java/util/Arrays ----
    reg(loader, state, count, "java/util/Arrays", "asList", "([Ljava/lang/Object;)Ljava/util/List;", |state, rt, args| {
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
        reg(loader, state, count, "java/util/Arrays", "copyOf", desc, |_, rt, args| {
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
    reg(loader, state, count, "java/util/Collections", "emptyList", "()Ljava/util/List;", |state, rt, _| {
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        st.lists.insert(handle.0, Vec::new());
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Collections", "emptyMap", "()Ljava/util/Map;", |state, rt, _| {
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(crate::heap::CLASS_HASH_MAP, 0);
        st.maps.insert(handle.0, HashMap::new());
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Collections", "emptySet", "()Ljava/util/Set;", |state, rt, _| {
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
        st.sets.insert(handle.0, Vec::new());
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Collections", "singletonList", "(Ljava/lang/Object;)Ljava/util/List;", |state, rt, args| {
        let value = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        st.lists.insert(handle.0, vec![value]);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Collections", "unmodifiableList", "(Ljava/util/List;)Ljava/util/List;", |state, rt, args| {
        let src = args.first().and_then(|v| v.as_ref());
        let snapshot = src.and_then(|h| lock(state).lists.get(&h.0).cloned()).unwrap_or_default();
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        st.lists.insert(handle.0, snapshot);
        Ok(Some(JValue::Ref(handle)))
    });

    item_stack_set::register(loader, state, count);
    // ---- Shim Pack #2: java/util/HashSet & Set ----
    for owner in ["java/util/HashSet", "java/util/Set"] {
        reg(loader, state, count, owner, "<init>", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).sets.insert(handle.0, Vec::new());
            Ok(None)
        });
        reg(loader, state, count, owner, "add", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let value = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let exists = st
                .sets
                .get(&handle.0)
                .is_some_and(|set| set.iter().any(|v| item_stack_set::equals(rt, &st, handle, *v, value)));
            if exists {
                return Ok(Some(JValue::I32(0)));
            }
            st.sets.entry(handle.0).or_default().push(value);
            Ok(Some(JValue::I32(1)))
        });
        reg(loader, state, count, owner, "contains", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let needle = args.get(1).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let found = st.sets.get(&handle.0).is_some_and(|set| set.iter().any(|v| item_stack_set::equals(rt, &st, handle, *v, needle)));
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, state, count, owner, "remove", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let needle = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let pos = st
                .sets
                .get(&handle.0)
                .and_then(|set| set.iter().position(|v| item_stack_set::equals(rt, &st, handle, *v, needle)));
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
        reg(loader, state, count, owner, "size", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let size = lock(state).sets.get(&handle.0).map_or(0, Vec::len);
            Ok(Some(JValue::I32(size as i32)))
        });
        reg(loader, state, count, owner, "isEmpty", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let empty = lock(state).sets.get(&handle.0).is_none_or(Vec::is_empty);
            Ok(Some(JValue::I32(i32::from(empty))))
        });
        reg(loader, state, count, owner, "clear", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            if let Some(set) = st.sets.get_mut(&handle.0) {
                set.clear();
            }
            Ok(None)
        });
        reg(loader, state, count, owner, "iterator", "()Ljava/util/Iterator;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let snapshot = lock(state).sets.get(&handle.0).cloned().unwrap_or_default();
            let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
            lock(state).iterators.insert(iter_handle.0, (snapshot, 0));
            lock(state).iterator_sources.insert(iter_handle.0, handle.0);
            Ok(Some(JValue::Ref(iter_handle)))
        });
    }

    // Abstract functional interfaces have no fallback implementation.
    // Dispatch concrete receivers and captured lambdas in the loader.

    // ---- Shim Pack #2: Component / MutableComponent ----
    reg(loader, state, count, "net/minecraft/network/chat/Component", "literal", "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/network/chat/Component", "translatable", "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/network/chat/Component", "empty", "()Lnet/minecraft/network/chat/MutableComponent;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, String::new(), &mut st)))
    });
    for owner in ["net/minecraft/network/chat/Component", "net/minecraft/network/chat/MutableComponent"] {
        reg(loader, state, count, owner, "getString", "()Ljava/lang/String;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let text = lock(state).components.get(&handle.0).cloned().unwrap_or_default();
            Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
        });
        reg(loader, state, count, owner, "append", "(Ljava/lang/Object;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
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

    // The lightweight text receiver keeps its own style, but precedence,
    // inheritance and empty-style identity belong to the game's Style.applyTo.
    for owner in ["net/minecraft/network/chat/Component", "net/minecraft/network/chat/MutableComponent"] {
        reg_ctx(loader, state, count, owner, "getStyle", "()Lnet/minecraft/network/chat/Style;", |loader, state, rt, args| {
            component_style(loader, state, rt, recv_handle(args)?).map(Some)
        });
    }
    reg_ctx(loader, state, count, "net/minecraft/network/chat/MutableComponent", "withStyle",
        "(Lnet/minecraft/network/chat/Style;)Lnet/minecraft/network/chat/MutableComponent;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let current = component_style(loader, state, rt, handle)?;
            let overlay = args[1].as_ref().filter(|h| !h.is_null())
                .ok_or_else(|| loader.implicit_exception("java/lang/NullPointerException", rt))?;
            let merged = loader.invoke_virtual(overlay, "applyTo",
                "(Lnet/minecraft/network/chat/Style;)Lnet/minecraft/network/chat/Style;", &[current], rt)?
                .ok_or("Style.applyTo returned void".to_owned())?;
            set_object_prop(&mut lock(state), handle, "style", merged);
            Ok(Some(JValue::Ref(handle)))
        });

    component_formatting::register(loader, state, count);

    // ---- Shim Pack #2: BlockEntity ----
    reg(loader, state, count, "net/minecraft/world/level/block/entity/BlockEntity", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).block_entity_positions.remove(&handle.0);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/level/block/entity/BlockEntity", "getBlockPos", "()Lnet/minecraft/core/BlockPos;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        if let Some(pos) = st.block_entity_positions.get(&handle.0).copied() {
            return Ok(Some(pos));
        }
        let pos = JValue::Ref(alloc_block_pos(rt, &mut st, (0, 0, 0)));
        st.block_entity_positions.insert(handle.0, pos);
        Ok(Some(pos))
    });
    reg(loader, state, count, "net/minecraft/world/level/block/entity/BlockEntity", "setChanged", "()V", |_, _, _| Ok(None));

    // ---- Shim Pack #2: exceptions ----
    for (owner, _class_id, class_name) in [
        ("java/lang/IllegalArgumentException", SHIM_CLASS_ILLEGAL_ARGUMENT, "java/lang/IllegalArgumentException"),
        ("java/lang/IllegalStateException", SHIM_CLASS_ILLEGAL_STATE, "java/lang/IllegalStateException"),
        ("java/lang/RuntimeException", SHIM_CLASS_RUNTIME, "java/lang/RuntimeException"),
        ("java/lang/NullPointerException", SHIM_CLASS_NULL_POINTER, "java/lang/NullPointerException"),
    ] {
        reg(loader, state, count, owner, "<init>", "()V", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            st.exceptions.insert(handle.0, (class_name.to_owned(), String::new()));
            set_object_prop(&mut st, handle, "detailMessage", JValue::Null);
            mirror_field(rt, handle, 0, JValue::Null);
            Ok(None)
        });
        reg(loader, state, count, owner, "<init>", "(Ljava/lang/String;)V", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let message = exception_message_arg(rt, args, 1);
            let mut st = lock(state);
            st.exceptions.insert(handle.0, (class_name.to_owned(), message));
            let detail = args.get(1).copied().unwrap_or(JValue::Null);
            set_object_prop(&mut st, handle, "detailMessage", detail);
            mirror_field(rt, handle, 0, detail);
            Ok(None)
        });
    }

    // ---- Shim Pack #3: java/util/stream + Collectors ----
    for owner in [
        "java/util/List",
        "java/util/Collection",
        "java/util/ArrayList",
        "java/util/concurrent/ConcurrentLinkedQueue",
        "java/lang/Iterable",
    ] {
        reg(loader, state, count, owner, "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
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
        reg(loader, state, count, owner, "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let items = lock(state).sets.get(&handle.0).cloned().unwrap_or_default();
            let mut st = lock(state);
            Ok(Some(alloc_stream(rt, &mut st, items)))
        });
    }
    for owner in [
        "java/util/Collection",
        "java/util/AbstractCollection",
        "java/util/List",
        "java/util/ArrayList",
        "java/util/LinkedList",
        "java/util/concurrent/ConcurrentLinkedQueue",
        "java/util/Set",
        "java/util/HashSet",
        "java/util/LinkedHashSet",
        "net/minecraft/core/NonNullList",
    ] {
        reg(loader, state, count, owner, "toArray", "()[Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let items = st
                .lists
                .get(&handle.0)
                .or_else(|| st.sets.get(&handle.0))
                .cloned()
                .unwrap_or_default();
            drop(st);
            Ok(Some(alloc_object_array(rt, &items)))
        });
        reg(loader, state, count, owner, "toArray", "([Ljava/lang/Object;)[Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let target = args.get(1).and_then(|v| v.as_ref());
            let st = lock(state);
            let items = st
                .lists
                .get(&handle.0)
                .or_else(|| st.sets.get(&handle.0))
                .cloned()
                .unwrap_or_default();
            drop(st);
            if let Some(arr) = target
                && array_len_of(rt, arr).unwrap_or(0) >= items.len()
            {
                for (i, item) in items.iter().enumerate() {
                    set_array_elem(rt, arr, i, *item);
                }
                if array_len_of(rt, arr).unwrap_or(0) > items.len() {
                    set_array_elem(rt, arr, items.len(), JValue::Null);
                }
                return Ok(Some(JValue::Ref(arr)));
            }
            Ok(Some(alloc_object_array(rt, &items)))
        });
    }
    reg_ctx(loader, state, count, "net/minecraft/core/NonNullList", "stream", "()Ljava/util/stream/Stream;", |_loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let items = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, state, count, "java/util/Arrays", "stream", "([Ljava/lang/Object;)Ljava/util/stream/Stream;", |state, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Arrays.stream arg not array".to_owned())?;
        let len = array_len_of(rt, array).ok_or_else(|| "Arrays.stream on non-array".to_owned())?;
        let mut items = Vec::with_capacity(len);
        for index in 0..len {
            items.push(array_elem_of(rt, array, index).unwrap_or(JValue::Null));
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, state, count, "java/util/stream/Stream", "empty", "()Ljava/util/stream/Stream;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, Vec::new())))
    });
    reg(loader, state, count, "java/util/stream/Stream", "of", "([Ljava/lang/Object;)Ljava/util/stream/Stream;", |state, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Stream.of arg not array".to_owned())?;
        let len = array_len_of(rt, array).unwrap_or(0);
        let mut items = Vec::with_capacity(len);
        for index in 0..len {
            items.push(array_elem_of(rt, array, index).unwrap_or(JValue::Null));
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, state, count, "java/util/stream/Stream", "of", "(Ljava/lang/Object;)Ljava/util/stream/Stream;", |state, rt, args| {
        let item = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, vec![item])))
    });
    reg(loader, state, count, "java/util/stream/Stream", "concat", "(Ljava/util/stream/Stream;Ljava/util/stream/Stream;)Ljava/util/stream/Stream;", |state, rt, args| {
        let first = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Stream.concat first not stream".to_owned())?;
        let second = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Stream.concat second not stream".to_owned())?;
        let mut st = lock(state);
        let mut items = st.streams.get(&first.0).cloned().ok_or_else(|| "Stream.concat first not stream".to_owned())?;
        items.extend(st.streams.get(&second.0).cloned().ok_or_else(|| "Stream.concat second not stream".to_owned())?);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg_ctx(loader, state, count, "java/util/stream/Stream", "map", "(Ljava/util/function/Function;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/stream/Stream", "filter", "(Ljava/util/function/Predicate;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/stream/Stream", "forEach", "(Ljava/util/function/Consumer;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let consumer = args.get(1).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.forEach receiver not stream".to_owned())?;
        for item in items {
            invoke_consumer(loader, rt, consumer, item)?;
        }
        Ok(None)
    });
    reg_ctx(loader, state, count, "java/util/stream/Stream", "peek", "(Ljava/util/function/Consumer;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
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
        reg_ctx(loader, state, count, "java/util/stream/Stream", method, "(Ljava/util/function/Predicate;)Z", move |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/stream/Stream", "flatMap", "(Ljava/util/function/Function;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/stream/Stream", "mapToInt", "(Ljava/util/function/ToIntFunction;)Ljava/util/stream/IntStream;", |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/stream/Stream", "reduce", "(Ljava/lang/Object;Ljava/util/function/BinaryOperator;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let mut accumulator = args.get(1).copied().unwrap_or(JValue::Null);
        let function = args.get(2).copied().unwrap_or(JValue::Null);
        let items = lock(state).streams.get(&handle.0).cloned().ok_or_else(|| "Stream.reduce receiver not stream".to_owned())?;
        for item in items {
            accumulator = invoke_bifunction(loader, rt, function, accumulator, item)?;
        }
        Ok(Some(accumulator))
    });
    reg_ctx(loader, state, count, "java/util/stream/Stream", "reduce", "(Ljava/util/function/BinaryOperator;)Ljava/util/Optional;", |loader, state, rt, args| {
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
    reg(loader, state, count, "java/util/stream/Stream", "findFirst", "()Ljava/util/Optional;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let first = lock(state).streams.get(&handle.0).and_then(|items| items.first().copied());
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, first)))
    });
    reg(loader, state, count, "java/util/stream/Stream", "findAny", "()Ljava/util/Optional;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let first = lock(state).streams.get(&handle.0).and_then(|items| items.first().copied());
        let mut st = lock(state);
        Ok(Some(alloc_optional(rt, &mut st, first)))
    });
    reg(loader, state, count, "java/util/stream/Stream", "count", "()J", |state, _, args| {
        let handle = recv_handle(args)?;
        let len = lock(state).streams.get(&handle.0).map_or(0, Vec::len);
        Ok(Some(JValue::I64(len as i64)))
    });
    reg(loader, state, count, "java/util/stream/Stream", "limit", "(J)Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let limit = i64_arg(args, 1)?.max(0) as usize;
        let mut items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        items.truncate(limit);
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, state, count, "java/util/stream/Stream", "skip", "(J)Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let skip = i64_arg(args, 1)?.max(0) as usize;
        let items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        let remaining = items.into_iter().skip(skip).collect();
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, remaining)))
    });
    reg(loader, state, count, "java/util/stream/Stream", "sorted", "()Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let mut items = st.streams.get(&handle.0).cloned().unwrap_or_default();
        items.sort_by_key(|value| stringify(rt, &st, *value));
        drop(st);
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg_ctx(loader, state, count, "java/util/stream/Stream", "sorted", "(Ljava/util/Comparator;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let comparator = args.get(1).copied().unwrap_or(JValue::Null);
        let mut items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        if let Err(err) = sort_values_by_comparator(loader, state, rt, &mut items, comparator) {
            if std::env::var_os("MCHYPER_TRACE_BLOCK_STATES").is_some() {
                eprintln!("Stream.sorted failed: cmp={comparator:?} items={items:?} err={err}");
            }
            return Err(err.into());
        }
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, state, count, "java/util/stream/Stream", "distinct", "()Ljava/util/stream/Stream;", |state, rt, args| {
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
    reg(loader, state, count, "java/util/stream/Stream", "toList", "()Ljava/util/List;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list_handle.0, items);
        Ok(Some(JValue::Ref(list_handle)))
    });
    reg(loader, state, count, "java/util/stream/Stream", "toArray", "()[Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        Ok(Some(alloc_object_array(rt, &items)))
    });
    reg_ctx(loader, state, count, "java/util/stream/Stream", "toArray", "(Ljava/util/function/IntFunction;)[Ljava/lang/Object;", |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/stream/Stream", "collect", "(Ljava/util/stream/Collector;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let collector_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Stream.collect collector not ref".to_owned())?;
        let items = lock(state).streams.get(&handle.0).cloned().unwrap_or_default();
        let kind_opt = lock(state).collectors.get(&collector_handle.0).cloned();
        let Some(kind) = kind_opt else {
            // Generic Java Collector contract for any lifted JDK/Guava/mod Collector:
            // supplier().get() -> accumulator().accept(acc, elem) -> finisher().apply(acc)
            let supplier = loader
                .invoke_virtual(collector_handle, "supplier", "()Ljava/util/function/Supplier;", &[], rt)?
                .and_then(|v| v.as_ref())
                .ok_or_else(|| "Stream.collect unknown collector (null supplier)".to_owned())?;
            let accumulator = loader
                .invoke_virtual(collector_handle, "accumulator", "()Ljava/util/function/BiConsumer;", &[], rt)?
                .and_then(|v| v.as_ref())
                .ok_or_else(|| "Stream.collect null accumulator".to_owned())?;
            let finisher = loader
                .invoke_virtual(collector_handle, "finisher", "()Ljava/util/function/Function;", &[], rt)?
                .and_then(|v| v.as_ref());
            let acc = loader
                .invoke_virtual(supplier, "get", "()Ljava/lang/Object;", &[], rt)?
                .unwrap_or(JValue::Null);
            for item in items {
                loader
                    .invoke_virtual(
                        accumulator,
                        "accept",
                        "(Ljava/lang/Object;Ljava/lang/Object;)V",
                        &[acc, item],
                        rt,
                    )?;
            }
            let final_val = if let Some(fin_handle) = finisher {
                loader
                    .invoke_virtual(
                        fin_handle,
                        "apply",
                        "(Ljava/lang/Object;)Ljava/lang/Object;",
                        &[acc],
                        rt,
                    )?
                    .unwrap_or(acc)
            } else {
                acc
            };
            return Ok(Some(final_val));
        };
        let st = lock(state);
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
    reg(loader, state, count, "java/util/stream/Collectors", "toList", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::ToList)))
    });
    reg(loader, state, count, "java/util/stream/Collectors", "toSet", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::ToSet)))
    });
    reg(loader, state, count, "java/util/stream/Collectors", "toUnmodifiableList", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::ToList)))
    });
    reg(loader, state, count, "java/util/stream/Collectors", "toUnmodifiableSet", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::ToSet)))
    });
    reg(loader, state, count, "java/util/stream/Collectors", "counting", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::Counting)))
    });
    reg(loader, state, count, "java/util/stream/Collectors", "joining", "()Ljava/util/stream/Collector;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::Joining {
            delimiter: String::new(),
            prefix: String::new(),
            suffix: String::new(),
        })))
    });
    // StringJoiner requires non-null CharSequences and stores their toString().
    let char_sequence = |loader: &mut ModClassLoader, rt: &mut McRuntime, value: JValue| -> Result<String, ClassLoadError> {
        if let Some(text) = heap_string(rt, value) {
            return Ok(text);
        }
        let handle = value.as_ref().filter(|h| !h.is_null())
            .ok_or_else(|| loader.implicit_exception("java/lang/NullPointerException", rt))?;
        let text = loader.invoke_virtual(handle, "toString", "()Ljava/lang/String;", &[], rt)?.unwrap_or(JValue::Null);
        heap_string(rt, text).ok_or_else(|| "CharSequence.toString returned a non-string".to_owned().into())
    };
    reg_ctx(loader, state, count, "java/util/stream/Collectors", "joining", "(Ljava/lang/CharSequence;)Ljava/util/stream/Collector;", move |loader, state, rt, args| {
        let delimiter = char_sequence(loader, rt, args.first().copied().unwrap_or(JValue::Null))?;
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::Joining {
            delimiter,
            prefix: String::new(),
            suffix: String::new(),
        })))
    });
    reg_ctx(loader, state, count, "java/util/stream/Collectors", "joining", "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Ljava/util/stream/Collector;", move |loader, state, rt, args| {
        let arg = |index: usize| args.get(index).copied().unwrap_or(JValue::Null);
        let delimiter = char_sequence(loader, rt, arg(0))?;
        let prefix = char_sequence(loader, rt, arg(1))?;
        let suffix = char_sequence(loader, rt, arg(2))?;
        let mut st = lock(state);
        Ok(Some(alloc_collector(rt, &mut st, CollectorKind::Joining { delimiter, prefix, suffix })))
    });

    // ---- Shim Pack #3: java/util/stream/IntStream ----
    reg(loader, state, count, "java/util/stream/IntStream", "range", "(II)Ljava/util/stream/IntStream;", |state, rt, args| {
        let start = i32_arg(args, 0)?;
        let end = i32_arg(args, 1)?;
        let ints: Vec<i32> = if start < end { (start..end).collect() } else { Vec::new() };
        let handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_INT_STREAM, 0);
        lock(state).int_streams.insert(handle.0, ints);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/stream/IntStream", "rangeClosed", "(II)Ljava/util/stream/IntStream;", |state, rt, args| {
        let start = i32_arg(args, 0)?;
        let end = i32_arg(args, 1)?;
        let ints: Vec<i32> = if start <= end { (start..=end).collect() } else { Vec::new() };
        let handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_INT_STREAM, 0);
        lock(state).int_streams.insert(handle.0, ints);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/stream/IntStream", "toArray", "()[I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let ints = lock(state).int_streams.get(&handle.0).cloned().unwrap_or_default();
        let array_handle = rt.heap.alloc_int_array(ints.len());
        for (index, value) in ints.iter().enumerate() {
            let _ = rt.heap.int_array_set(array_handle, index, *value);
        }
        Ok(Some(JValue::Ref(array_handle)))
    });
    reg(loader, state, count, "java/util/stream/IntStream", "limit", "(J)Ljava/util/stream/IntStream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let limit = i64_arg(args, 1)?.max(0) as usize;
        let mut ints = lock(state).int_streams.get(&handle.0).cloned().unwrap_or_default();
        ints.truncate(limit);
        let out = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_INT_STREAM, 0);
        lock(state).int_streams.insert(out.0, ints);
        Ok(Some(JValue::Ref(out)))
    });
    reg_ctx(loader, state, count, "java/util/stream/IntStream", "forEach", "(Ljava/util/function/IntConsumer;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let consumer = args.get(1).copied().unwrap_or(JValue::Null);
        let ints = lock(state).int_streams.get(&handle.0).cloned().unwrap_or_default();
        for value in ints {
            invoke_object_method(loader, rt, consumer, "accept", "(I)V", &[JValue::I32(value)])?;
        }
        Ok(None)
    });
    reg_ctx(loader, state, count, "java/util/stream/IntStream", "allMatch", "(Ljava/util/function/IntPredicate;)Z", |loader, state, rt, args| {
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
    reg_ctx(loader, state, count, "java/util/stream/IntStream", "mapToObj", "(Ljava/util/function/IntFunction;)Ljava/util/stream/Stream;", |loader, state, rt, args| {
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

    for owner in ["net/minecraft/network/chat/Component", "net/minecraft/network/chat/MutableComponent"] {
        loader.restrict_shim_receiver(owner, &["getStyle", "setStyle", "withStyle"], SHIM_CLASS_COMPONENT);
    }
    loader.restrict_shim_receiver("net/minecraft/core/Direction", &["getName", "getSerializedName"], SHIM_CLASS_DIRECTION);

}
