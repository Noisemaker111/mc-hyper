use super::*;

/// Shim Pack #4: full NBT model helpers, JDK collections/UUID/IO,
/// Mojang Codec/StreamCodec/DFU, JOML math, Guava, NeoForge fluids/energy,
/// capabilities/config, recipe builders, containers/menus, and MC client UI
/// state. Structural standard APIs only.
pub(super) fn register_pack4_shims(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {
    // ---- Pack #4: java/util/UUID ----
    reg(loader, state, count, "java/util/UUID", "<init>", "(JJ)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let msb = i64_arg(args, 1)?;
        let lsb = i64_arg(args, 2)?;
        lock(state).uuids.insert(handle.0, (msb, lsb));
        Ok(None)
    });
    reg(loader, state, count, "java/util/UUID", "randomUUID", "()Ljava/util/UUID;", |state, rt, _| {
        let mut st = lock(state);
        let (msb, lsb) = next_uuid_bits(&mut st);
        Ok(Some(alloc_uuid(rt, &mut st, msb, lsb)))
    });
    reg(loader, state, count, "java/util/UUID", "fromString", "(Ljava/lang/String;)Ljava/util/UUID;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?;
        let (msb, lsb) = parse_uuid_text(&text)?;
        let mut st = lock(state);
        Ok(Some(alloc_uuid(rt, &mut st, msb, lsb)))
    });
    reg(loader, state, count, "java/util/UUID", "nameUUIDFromBytes", "([B)Ljava/util/UUID;", |state, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "nameUUIDFromBytes arg not array".to_owned())?;
        let len = array_len_of(rt, array).unwrap_or(0);
        let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
        let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
        for index in 0..len {
            let byte = array_elem_of(rt, array, index).and_then(|v| v.as_i32()).unwrap_or(0) as u8 as u64;
            h1 = (h1 ^ byte).wrapping_mul(0x0000_0100_0000_01B3);
            h2 = h2.rotate_left(13) ^ h1 ^ byte.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        let msb = ((h1 & !0xF000) | 0x3000) as i64;
        let lsb = ((h2 & !(0xC000_0000_0000_0000_u64)) | 0x8000_0000_0000_0000_u64) as i64;
        let mut st = lock(state);
        Ok(Some(alloc_uuid(rt, &mut st, msb, lsb)))
    });
    reg(loader, state, count, "java/util/UUID", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let (msb, lsb) = uuid_bits(&lock(state), handle).ok_or_else(|| "toString on non-UUID".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(uuid_to_string_text(msb, lsb)))))
    });
    reg(loader, state, count, "java/util/UUID", "equals", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let equal = match (uuid_bits(&st, handle), other.as_ref().and_then(|h| uuid_bits(&st, h))) {
            (Some(a), Some(b)) => a == b,
            _ => other.as_ref() == Some(handle),
        };
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, state, count, "java/util/UUID", "hashCode", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let (msb, lsb) = uuid_bits(&lock(state), handle).ok_or_else(|| "hashCode on non-UUID".to_owned())?;
        let hash = (msb ^ (msb >> 32) ^ lsb ^ (lsb >> 32)) as i32;
        Ok(Some(JValue::I32(hash)))
    });
    reg(loader, state, count, "java/util/UUID", "getMostSignificantBits", "()J", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::I64(uuid_bits(&lock(state), handle).map_or(0, |bits| bits.0))))
    });
    reg(loader, state, count, "java/util/UUID", "getLeastSignificantBits", "()J", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::I64(uuid_bits(&lock(state), handle).map_or(0, |bits| bits.1))))
    });

    // ---- Pack #4: java/util/Arrays extras ----
    reg(loader, state, count, "java/util/Arrays", "fill", "([II)V", |_, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Arrays.fill array missing".to_owned())?;
        let value = i32_arg(args, 1)?;
        let len = array_len_of(rt, array).unwrap_or(0);
        for index in 0..len {
            set_array_elem(rt, array, index, JValue::I32(value));
        }
        Ok(None)
    });
    reg(loader, state, count, "java/util/Arrays", "fill", "([Ljava/lang/Object;Ljava/lang/Object;)V", |_, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Arrays.fill array missing".to_owned())?;
        let value = args.get(1).copied().unwrap_or(JValue::Null);
        let len = array_len_of(rt, array).unwrap_or(0);
        for index in 0..len {
            set_array_elem(rt, array, index, value);
        }
        Ok(None)
    });
    reg(loader, state, count, "java/util/Arrays", "sort", "([I)V", |_, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Arrays.sort array missing".to_owned())?;
        let len = array_len_of(rt, array).unwrap_or(0);
        let mut values: Vec<i32> = (0..len).map(|i| array_elem_of(rt, array, i).and_then(|v| v.as_i32()).unwrap_or(0)).collect();
        values.sort_unstable();
        for (index, value) in values.into_iter().enumerate() {
            set_array_elem(rt, array, index, JValue::I32(value));
        }
        Ok(None)
    });
    reg(loader, state, count, "java/util/Arrays", "sort", "([Ljava/lang/Object;)V", |state, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Arrays.sort array missing".to_owned())?;
        let len = array_len_of(rt, array).unwrap_or(0);
        let st = lock(state);
        let mut values: Vec<JValue> = (0..len).map(|i| array_elem_of(rt, array, i).unwrap_or(JValue::Null)).collect();
        values.sort_by(|a, b| default_value_cmp(rt, &st, *a, *b));
        drop(st);
        for (index, value) in values.into_iter().enumerate() {
            set_array_elem(rt, array, index, value);
        }
        Ok(None)
    });
    reg_ctx(loader, state, count, "java/util/Arrays", "sort", "([Ljava/lang/Object;Ljava/util/Comparator;)V", |loader, state, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Arrays.sort array missing".to_owned())?;
        let comparator = args.get(1).copied().unwrap_or(JValue::Null);
        let len = array_len_of(rt, array).unwrap_or(0);
        let mut values: Vec<JValue> = (0..len).map(|i| array_elem_of(rt, array, i).unwrap_or(JValue::Null)).collect();
        sort_values_by_comparator(loader, state, rt, &mut values, comparator)?;
        for (index, value) in values.into_iter().enumerate() {
            set_array_elem(rt, array, index, value);
        }
        Ok(None)
    });
    reg(loader, state, count, "java/util/Arrays", "toString", "([I)Ljava/lang/String;", |_, rt, args| {
        let array = args.first().and_then(|v| v.as_ref());
        let len = array.and_then(|a| array_len_of(rt, a)).unwrap_or(0);
        let parts: Vec<String> = (0..len).map(|i| array_elem_of(rt, array.unwrap(), i).and_then(|v| v.as_i32()).unwrap_or(0).to_string()).collect();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(format!("[{}]", parts.join(", "))))))
    });
    reg(loader, state, count, "java/util/Arrays", "toString", "([Ljava/lang/Object;)Ljava/lang/String;", |state, rt, args| {
        let array = args.first().and_then(|v| v.as_ref());
        let len = array.and_then(|a| array_len_of(rt, a)).unwrap_or(0);
        let st = lock(state);
        let parts: Vec<String> = (0..len).map(|i| stringify(rt, &st, array.and_then(|a| array_elem_of(rt, a, i)).unwrap_or(JValue::Null))).collect();
        drop(st);
        Ok(Some(JValue::Ref(rt.heap.alloc_string(format!("[{}]", parts.join(", "))))))
    });
    reg(loader, state, count, "java/util/Arrays", "equals", "([I[I)Z", |_, rt, args| {
        let a = args.first().and_then(|v| v.as_ref());
        let b = args.get(1).and_then(|v| v.as_ref());
        let same = match (a, b) {
            (Some(a), Some(b)) => {
                let len = array_len_of(rt, a).unwrap_or(0);
                len == array_len_of(rt, b).unwrap_or(usize::MAX)
                    && (0..len).all(|i| {
                        array_elem_of(rt, a, i).and_then(|v| v.as_i32())
                            == array_elem_of(rt, b, i).and_then(|v| v.as_i32())
                    })
            }
            _ => false,
        };
        Ok(Some(JValue::I32(i32::from(same))))
    });
    reg(loader, state, count, "java/util/Arrays", "stream", "([I)Ljava/util/stream/IntStream;", |state, rt, args| {
        let array = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Arrays.stream array missing".to_owned())?;
        let len = array_len_of(rt, array).unwrap_or(0);
        let values: Vec<i32> = (0..len).map(|i| array_elem_of(rt, array, i).and_then(|v| v.as_i32()).unwrap_or(0)).collect();
        let handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_INT_STREAM, 0);
        lock(state).int_streams.insert(handle.0, values);
        Ok(Some(JValue::Ref(handle)))
    });

    // ---- Pack #4: java/util/Collections extras ----
    reg(loader, state, count, "java/util/Collections", "shuffle", "(Ljava/util/List;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        st.uuid_counter = st.uuid_counter.wrapping_add(0x9E37_79B9);
        let seed = st.uuid_counter;
        let mut rng = seed | 1;
        if let Some(list) = st.lists.get_mut(&handle.0) {
            for i in (1..list.len()).rev() {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                let j = (rng % (i as u64 + 1)) as usize;
                list.swap(i, j);
            }
        }
        Ok(None)
    });
    reg(loader, state, count, "java/util/Collections", "unmodifiableSet", "(Ljava/util/Set;)Ljava/util/Set;", |state, rt, args| {
        let src = args.first().and_then(|v| v.as_ref()).map(|h| set_values(&lock(state), h)).unwrap_or_default();
        let mut st = lock(state);
        Ok(Some(alloc_immutable_set(rt, &mut st, src)))
    });
    reg(loader, state, count, "java/util/Collections", "unmodifiableMap", "(Ljava/util/Map;)Ljava/util/Map;", |state, rt, args| {
        let src = args.first().and_then(|v| v.as_ref()).map(|h| map_string_values(&lock(state), h)).unwrap_or_default();
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(SHIM_CLASS_IMMUTABLE_MAP, 0);
        st.maps.insert(handle.0, src);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Collections", "max", "(Ljava/util/Collection;)Ljava/lang/Object;", |state, rt, args| {
        let handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Collections.max collection missing".to_owned())?;
        let items = list_values(&lock(state), handle);
        let st = lock(state);
        let max = items.into_iter().max_by(|a, b| default_value_cmp(rt, &st, *a, *b));
        match max {
            Some(value) => Ok(Some(value)),
            None => Err("NoSuchElementException".to_owned()),
        }
    });
    reg(loader, state, count, "java/util/Collections", "min", "(Ljava/util/Collection;)Ljava/lang/Object;", |state, rt, args| {
        let handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Collections.min collection missing".to_owned())?;
        let items = list_values(&lock(state), handle);
        let st = lock(state);
        let min = items.into_iter().min_by(|a, b| default_value_cmp(rt, &st, *a, *b));
        match min {
            Some(value) => Ok(Some(value)),
            None => Err("NoSuchElementException".to_owned()),
        }
    });
    reg_ctx(loader, state, count, "java/util/Collections", "sort", "(Ljava/util/List;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let mut values = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
        sort_values_by_comparator(loader, state, rt, &mut values, JValue::Null)?;
        lock(state).lists.insert(handle.0, values);
        Ok(None)
    });
    reg_ctx(loader, state, count, "java/util/Collections", "sort", "(Ljava/util/List;Ljava/util/Comparator;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let comparator = args.get(1).copied().unwrap_or(JValue::Null);
        let mut values = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
        sort_values_by_comparator(loader, state, rt, &mut values, comparator)?;
        lock(state).lists.insert(handle.0, values);
        Ok(None)
    });
    reg(loader, state, count, "java/util/Collections", "reverse", "(Ljava/util/List;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        if let Some(list) = lock(state).lists.get_mut(&handle.0) {
            list.reverse();
        }
        Ok(None)
    });
    reg(loader, state, count, "java/util/Collections", "swap", "(Ljava/util/List;II)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let i = i32_arg(args, 1)?;
        let j = i32_arg(args, 2)?;
        if let Some(list) = lock(state).lists.get_mut(&handle.0) {
            let (Ok(i), Ok(j)) = (usize::try_from(i), usize::try_from(j)) else { return Err("swap index out of bounds".to_owned()); };
            if i >= list.len() || j >= list.len() {
                return Err("swap index out of bounds".to_owned());
            }
            list.swap(i, j);
        }
        Ok(None)
    });
    reg(loader, state, count, "java/util/Collections", "addAll", "(Ljava/util/Collection;[Ljava/lang/Object;)Z", |state, rt, args| {
        let handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Collections.addAll target missing".to_owned())?;
        let mut additions = Vec::new();
        if let Some(array) = args.get(1).and_then(|v| v.as_ref()) {
            let len = array_len_of(rt, array).unwrap_or(0);
            for index in 0..len {
                additions.push(array_elem_of(rt, array, index).unwrap_or(JValue::Null));
            }
        }
        let mut st = lock(state);
        let mut changed = false;
        if st.sets.contains_key(&handle.0) {
            for value in additions {
                if !st.sets[&handle.0].iter().any(|v| item_stack_set::equals(rt, &st, handle, *v, value)) {
                    st.sets.entry(handle.0).or_default().push(value);
                    changed = true;
                }
            }
        } else {
            changed = !additions.is_empty();
            st.lists.entry(handle.0).or_default().extend(additions);
        }
        Ok(Some(JValue::I32(i32::from(changed))))
    });

    // ---- Pack #4: java/util/Comparator ----
    reg(loader, state, count, "java/util/Comparator", "comparingInt", "(Ljava/util/function/ToIntFunction;)Ljava/util/Comparator;", |state, rt, args| {
        let f = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let props = st.object_props.entry(handle.0).or_default();
        props.insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string("comparingInt".to_owned())));
        props.insert("fn".to_owned(), f);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Comparator", "comparingLong", "(Ljava/util/function/ToLongFunction;)Ljava/util/Comparator;", |state, rt, args| {
        let f = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let props = st.object_props.entry(handle.0).or_default();
        props.insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string("comparingLong".to_owned())));
        props.insert("fn".to_owned(), f);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Comparator", "comparingDouble", "(Ljava/util/function/ToDoubleFunction;)Ljava/util/Comparator;", |state, rt, args| {
        let f = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let props = st.object_props.entry(handle.0).or_default();
        props.insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string("comparingDouble".to_owned())));
        props.insert("fn".to_owned(), f);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Comparator", "naturalOrder", "()Ljava/util/Comparator;", |state, rt, _| {
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        st.object_props.entry(handle.0).or_default().insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string("natural".to_owned())));
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Comparator", "reverseOrder", "()Ljava/util/Comparator;", |state, rt, _| {
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        st.object_props.entry(handle.0).or_default().insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string("reverse".to_owned())));
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Comparator", "reversed", "()Ljava/util/Comparator;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let existing = st.object_props.get(&handle.0).cloned().unwrap_or_default();
        let new_handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let new_props = st.object_props.entry(new_handle.0).or_default();
        for (key, value) in existing {
            new_props.insert(key, value);
        }
        let reversed = new_props.get("reversed").and_then(|v| v.as_i32()).unwrap_or(0) == 0;
        new_props.insert("reversed".to_owned(), JValue::I32(i32::from(reversed)));
        Ok(Some(JValue::Ref(new_handle)))
    });
    reg_ctx(loader, state, count, "java/util/Comparator", "thenComparingDouble", "(Ljava/util/function/ToDoubleFunction;)Ljava/util/Comparator;", |_, state, rt, args| {
        let handle = recv_handle(args)?;
        let f = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let existing = st.object_props.get(&handle.0).cloned().unwrap_or_default();
        let new_handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let new_props = st.object_props.entry(new_handle.0).or_default();
        for (key, value) in existing {
            new_props.insert(key, value);
        }
        new_props.insert("then_double".to_owned(), f);
        Ok(Some(JValue::Ref(new_handle)))
    });
    reg_ctx(loader, state, count, "java/util/Comparator", "compare", "(Ljava/lang/Object;Ljava/lang/Object;)I", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let lhs = args.get(1).copied().unwrap_or(JValue::Null);
        let rhs = args.get(2).copied().unwrap_or(JValue::Null);
        let props = lock(state).object_props.get(&handle.0).cloned().unwrap_or_default();
        let kind = props.get("kind").copied().map(|value| {
            heap_string(rt, value).unwrap_or_else(|| "natural".to_owned())
        }).unwrap_or_else(|| "natural".to_owned());
        let fn_value = props.get("fn").copied().unwrap_or(JValue::Null);
        let mut ordering = match kind.as_str() {
            "comparingInt" => {
                let a = invoke_object_method(loader, rt, fn_value, "applyAsInt", "(Ljava/lang/Object;)I", &[lhs])?.unwrap_or(JValue::I32(0));
                let b = invoke_object_method(loader, rt, fn_value, "applyAsInt", "(Ljava/lang/Object;)I", &[rhs])?.unwrap_or(JValue::I32(0));
                a.as_i32().unwrap_or(0).cmp(&b.as_i32().unwrap_or(0))
            }
            "comparingLong" => {
                let a = invoke_object_method(loader, rt, fn_value, "applyAsLong", "(Ljava/lang/Object;)J", &[lhs])?.unwrap_or(JValue::I64(0));
                let b = invoke_object_method(loader, rt, fn_value, "applyAsLong", "(Ljava/lang/Object;)J", &[rhs])?.unwrap_or(JValue::I64(0));
                a.as_i64().unwrap_or(0).cmp(&b.as_i64().unwrap_or(0))
            }
            "comparingDouble" => {
                let a = invoke_object_method(loader, rt, fn_value, "applyAsDouble", "(Ljava/lang/Object;)D", &[lhs])?.unwrap_or(JValue::F64(0.0));
                let b = invoke_object_method(loader, rt, fn_value, "applyAsDouble", "(Ljava/lang/Object;)D", &[rhs])?.unwrap_or(JValue::F64(0.0));
                match (a, b) {
                    (JValue::F64(a), JValue::F64(b)) => a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal),
                    _ => std::cmp::Ordering::Equal,
                }
            }
            "comparing" => {
                let a = invoke_function(loader, rt, fn_value, lhs)?;
                let b = invoke_function(loader, rt, fn_value, rhs)?;
                let st = lock(state);
                default_value_cmp(rt, &st, a, b)
            }
            "reverse" => std::cmp::Ordering::Equal,
            _ => {
                let st = lock(state);
                let a = stringify(rt, &st, lhs);
                let b = stringify(rt, &st, rhs);
                if kind == "reverse" { b.cmp(&a) } else { a.cmp(&b) }
            }
        };
        if let Some(then_fn) = props.get("then_double").copied()
            && ordering == std::cmp::Ordering::Equal
        {
            let a = invoke_object_method(loader, rt, then_fn, "applyAsDouble", "(Ljava/lang/Object;)D", &[lhs])?.unwrap_or(JValue::F64(0.0));
            let b = invoke_object_method(loader, rt, then_fn, "applyAsDouble", "(Ljava/lang/Object;)D", &[rhs])?.unwrap_or(JValue::F64(0.0));
            if let (JValue::F64(a), JValue::F64(b)) = (a, b) {
                ordering = a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);
            }
        }
        if props.get("reversed").and_then(|v| v.as_i32()).unwrap_or(0) != 0 {
            ordering = ordering.reverse();
        }
        let result = match ordering {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        };
        Ok(Some(JValue::I32(result)))
    });

    for owner in [
        "java/util/List",
        "java/util/ArrayList",
        "java/util/concurrent/ConcurrentLinkedQueue",
        "java/util/Collection",
        "java/lang/Iterable",
    ] {
        reg_ctx(loader, state, count, owner, "forEach", "(Ljava/util/function/Consumer;)V", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let consumer = args.get(1).copied().unwrap_or(JValue::Null);
            let items = {
                let st = lock(state);
                let mut items = st.lists.get(&handle.0).cloned().unwrap_or_default();
                if items.is_empty() {
                    items = st.sets.get(&handle.0).cloned().unwrap_or_default();
                }
                items
            };
            for item in items {
                invoke_consumer(loader, rt, consumer, item)?;
            }
            Ok(None)
        });
        reg(loader, state, count, owner, "iterator", "()Ljava/util/Iterator;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let items = {
                let st = lock(state);
                let mut items = st.lists.get(&handle.0).cloned().unwrap_or_default();
                if items.is_empty() {
                    items = st.sets.get(&handle.0).cloned().unwrap_or_default();
                }
                items
            };
            let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
            lock(state).iterators.insert(iter_handle.0, (items, 0));
            lock(state).iterator_sources.insert(iter_handle.0, handle.0);
            Ok(Some(JValue::Ref(iter_handle)))
        });
    }
    // List.sort with comparator access through a context shim.
    reg_ctx(loader, state, count, "java/util/List", "sort", "(Ljava/util/Comparator;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let comparator = args.get(1).copied().unwrap_or(JValue::Null);
        let mut values = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
        sort_values_by_comparator(loader, state, rt, &mut values, comparator)?;
        lock(state).lists.insert(handle.0, values);
        Ok(None)
    });
    {
        let owner = "java/util/ArrayList";
        reg_ctx(loader, state, count, owner, "sort", "(Ljava/util/Comparator;)V", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let comparator = args.get(1).copied().unwrap_or(JValue::Null);
            let mut values = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
            sort_values_by_comparator(loader, state, rt, &mut values, comparator)?;
            lock(state).lists.insert(handle.0, values);
            Ok(None)
        });
    }
    // ---- Pack #4: java/util/Set extras ----
    for owner in ["java/util/Set", "java/util/HashSet"] {
        reg(loader, state, count, owner, "addAll", "(Ljava/util/Collection;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let additions = args.get(1).and_then(|v| v.as_ref()).map(|h| {
                let st = lock(state);
                let mut items = st.lists.get(&h.0).cloned().unwrap_or_default();
                if items.is_empty() {
                    items = st.sets.get(&h.0).cloned().unwrap_or_default();
                }
                items
            }).unwrap_or_default();
            let mut st = lock(state);
            let mut changed = false;
            for item in additions {
                let exists = st.sets.get(&handle.0).is_some_and(|set| set.iter().any(|v| item_stack_set::equals(rt, &st, handle, *v, item)));
                if !exists {
                    st.sets.entry(handle.0).or_default().push(item);
                    changed = true;
                }
            }
            Ok(Some(JValue::I32(i32::from(changed))))
        });
        reg(loader, state, count, owner, "removeAll", "(Ljava/util/Collection;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let removals = args.get(1).and_then(|v| v.as_ref()).map(|h| {
                let st = lock(state);
                let mut items = st.lists.get(&h.0).cloned().unwrap_or_default();
                if items.is_empty() {
                    items = st.sets.get(&h.0).cloned().unwrap_or_default();
                }
                items
            }).unwrap_or_default();
            let mut st = lock(state);
            let before_set = st.sets.get(&handle.0).cloned().unwrap_or_default();
            let before = before_set.len();
            let kept: Vec<JValue> = before_set
                .into_iter()
                .filter(|item| !removals.iter().any(|r| item_stack_set::equals(rt, &st, handle, *item, *r)))
                .collect();
            let changed = kept.len() != before;
            st.sets.insert(handle.0, kept);
            Ok(Some(JValue::I32(i32::from(changed))))
        });
        reg_ctx(loader, state, count, owner, "forEach", "(Ljava/util/function/Consumer;)V", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let consumer = args.get(1).copied().unwrap_or(JValue::Null);
            let items = set_values(&lock(state), handle);
            for item in items {
                invoke_consumer(loader, rt, consumer, item)?;
            }
            Ok(None)
        });
        reg(loader, state, count, owner, "toArray", "()[Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let items = set_values(&lock(state), handle);
            Ok(Some(alloc_object_array(rt, &items)))
        });
        reg(loader, state, count, owner, "containsAll", "(Ljava/util/Collection;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let other = args.get(1).and_then(|v| v.as_ref());
            let st = lock(state);
            let set = st.sets.get(&handle.0).cloned().unwrap_or_default();
            let needle = other.map(|h| {
                let mut items = st.lists.get(&h.0).cloned().unwrap_or_default();
                if items.is_empty() {
                    items = st.sets.get(&h.0).cloned().unwrap_or_default();
                }
                items
            }).unwrap_or_default();
            let all = needle.iter().all(|item| set.iter().any(|v| item_stack_set::equals(rt, &st, handle, *v, *item)));
            Ok(Some(JValue::I32(i32::from(all))))
        });
    }

    // ---- Pack #4: java/util/Map / HashMap / LinkedHashMap / EnumMap / TreeMap / IdentityHashMap / ConcurrentHashMap ----
    let map_owners = [
        "java/util/Map",
        "java/util/HashMap",
        "java/util/LinkedHashMap",
        "java/util/EnumMap",
        "java/util/TreeMap",
        "java/util/IdentityHashMap",
        "java/util/concurrent/ConcurrentHashMap",
    ];
    for owner in map_owners {
        if matches!(owner, "java/util/HashMap" | "java/util/LinkedHashMap") {
            // Keep construction and mutation on the same backing store.
            // JDK putMapEntries cannot use a shim-initialized loadFactor.
            reg_ctx(loader, state, count, owner, "<init>", "(Ljava/util/Map;)V", move |loader, state, rt, args| {
                let dest = recv_handle(args)?;
                let value = args.get(1).copied().ok_or("missing map source".to_owned())?;
                if is_null_value(value) {
                    return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
                }
                let src = value.as_ref().ok_or("invalid map source".to_owned())?;
                // MapNIterator reads statics from the enclosing class, which
                // the JVM initializes lazily. Do this before taking the lock.
                if loader.class_name_of_handle(src, rt).as_deref() == Some("java/util/ImmutableCollections$MapN") {
                    loader.ensure_initialized("java/util/ImmutableCollections", rt)?;
                }
                let mut st = lock(state);
                let (entries, keys, order) = if let Some(entries) = st.maps.get(&src.0) {
                    (entries.clone(), st.map_keys.get(&src.0).cloned().unwrap_or_default(),
                        ordered_keys(&st, src, entries))
                } else {
                    let mut entries = HashMap::new();
                    let mut keys = HashMap::new();
                    let mut order = Vec::new();
                    for (key, value) in immutable_map_entries(loader, rt, src)? {
                        let id = key_of(rt, &st, key);
                        if entries.insert(id.clone(), value).is_some() {
                            return Err("ambiguous immutable map key".to_owned().into());
                        }
                        keys.insert(id.clone(), key);
                        order.push(id);
                    }
                    (entries, keys, order)
                };
                let capacity = (entries.len() * 4).div_ceil(3).max(1).next_power_of_two();
                st.maps.insert(dest.0, entries);
                st.map_keys.insert(dest.0, keys);
                st.map_order.insert(dest.0, MapOrder {
                    linked: owner == "java/util/LinkedHashMap",
                    capacity: if order.is_empty() { 16 } else { capacity },
                    entries: order,
                });
                Ok(None)
            });
        }
        reg(loader, state, count, owner, "<init>", "()V", move |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            st.maps.insert(handle.0, HashMap::new());
            if matches!(owner, "java/util/HashMap" | "java/util/LinkedHashMap" | "java/util/concurrent/ConcurrentHashMap") {
                st.map_order.insert(handle.0, MapOrder {
                    linked: owner == "java/util/LinkedHashMap", capacity: 16, entries: Vec::new(),
                });
            }
            Ok(None)
        });
        reg(loader, state, count, owner, "<init>", "(I)V", |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state).maps.insert(handle.0, HashMap::new());
            Ok(None)
        });
        reg(loader, state, count, owner, "<init>", "(Ljava/util/Comparator;)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            st.maps.insert(handle.0, HashMap::new());
            if let Some(cmp) = args.get(1).copied() {
                st.object_props.entry(handle.0).or_default().insert("comparator".to_owned(), cmp);
            }
            Ok(None)
        });
        if owner == "java/util/EnumMap" {
            reg(loader, state, count, owner, "<init>", "(Ljava/lang/Class;)V", |state, _, args| {
                let handle = recv_handle(args)?;
                lock(state).maps.insert(handle.0, HashMap::new());
                Ok(None)
            });
            reg(loader, state, count, owner, "put", "(Ljava/lang/Enum;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
                let handle = recv_handle(args)?;
                let key_value = args.get(1).copied().unwrap_or(JValue::Null);
                let value = args.get(2).copied().unwrap_or(JValue::Null);
                let mut st = lock(state);
                let key = key_of(rt, &st, key_value);
                note_key(&mut st, handle, &key);
                st.map_keys.entry(handle.0).or_default().insert(key.clone(), key_value);
                let old = st.maps.entry(handle.0).or_default().insert(key, value);
                Ok(Some(old.unwrap_or(JValue::Null)))
            });
        }
        reg(loader, state, count, owner, "put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let key_value = args.get(1).copied().unwrap_or(JValue::Null);
            let value = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let key = key_of(rt, &st, key_value);
            note_key(&mut st, handle, &key);
            st.map_keys.entry(handle.0).or_default().insert(key.clone(), key_value);
            let old = st.maps.entry(handle.0).or_default().insert(key, value);
            Ok(Some(old.unwrap_or(JValue::Null)))
        });
        reg(loader, state, count, owner, "get", "(Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let found = st.maps.get(&handle.0).and_then(|map| map.get(&key)).copied();
            Ok(Some(found.unwrap_or(JValue::Null)))
        });
        reg(loader, state, count, owner, "getOrDefault", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let fallback = args.get(2).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let found = st.maps.get(&handle.0).and_then(|map| map.get(&key)).copied();
            Ok(Some(found.unwrap_or(fallback)))
        });
        reg(loader, state, count, owner, "containsKey", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            let found = st.maps.get(&handle.0).is_some_and(|map| map.contains_key(&key));
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, state, count, owner, "containsValue", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let needle = args.get(1).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let found = st.maps.get(&handle.0).is_some_and(|map| map.values().any(|v| values_equal(rt, &st, *v, needle)));
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, state, count, owner, "remove", "(Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let key = key_of(rt, &st, args.get(1).copied().unwrap_or(JValue::Null));
            if let Some(kmap) = st.map_keys.get_mut(&handle.0) {
                kmap.remove(&key);
            }
            if let Some(order) = st.map_order.get_mut(&handle.0) { order.entries.retain(|k| k != &key); }
            let old = st.maps.get_mut(&handle.0).and_then(|map| map.remove(&key));
            Ok(Some(old.unwrap_or(JValue::Null)))
        });
        reg_ctx(loader, state, count, owner, "putIfAbsent", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", move |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let key_value = args.get(1).copied().unwrap_or(JValue::Null);
            let value = args.get(2).copied().unwrap_or(JValue::Null);
            if owner == "java/util/concurrent/ConcurrentHashMap" && (is_null_value(key_value) || is_null_value(value)) {
                return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
            }
            let mut st = lock(state);
            let key = key_of(rt, &st, key_value);
            let existing = st.maps.get(&handle.0).and_then(|map| map.get(&key)).copied();
            let old = match existing {
                Some(existing) if !is_null_value(existing) => existing,
                _ => {
                    note_key(&mut st, handle, &key);
                    st.map_keys.entry(handle.0).or_default().insert(key.clone(), key_value);
                    st.maps.entry(handle.0).or_default().insert(key, value);
                    JValue::Null
                }
            };
            Ok(Some(old))
        });
        reg(loader, state, count, owner, "putAll", "(Ljava/util/Map;)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let (source, source_keys) = args
                .get(1)
                .and_then(|v| v.as_ref())
                .map(|h| {
                    let st = lock(state);
                    (
                        map_string_values(&st, h),
                        st.map_keys.get(&h.0).cloned().unwrap_or_default(),
                    )
                })
                .unwrap_or_default();
            let mut st = lock(state);
            if let Some(src) = args[1].as_ref() {
                for key in ordered_keys(&st, src, &source) {
                    note_key(&mut st, handle, &key);
                }
            }
            st.maps.entry(handle.0).or_default().extend(source);
            st.map_keys.entry(handle.0).or_default().extend(source_keys);
            Ok(None)
        });
        reg(loader, state, count, owner, "size", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let size = lock(state).maps.get(&handle.0).map_or(0, HashMap::len);
            Ok(Some(JValue::I32(size as i32)))
        });
        reg(loader, state, count, owner, "isEmpty", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let empty = lock(state).maps.get(&handle.0).is_none_or(HashMap::is_empty);
            Ok(Some(JValue::I32(i32::from(empty))))
        });
        reg(loader, state, count, owner, "clear", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            if let Some(map) = st.maps.get_mut(&handle.0) {
                map.clear();
                if let Some(order) = st.map_order.get_mut(&handle.0) { order.entries.clear(); }
            }
            if let Some(kmap) = st.map_keys.get_mut(&handle.0) {
                kmap.clear();
            }
            Ok(None)
        });
        reg(loader, state, count, owner, "entrySet", "()Ljava/util/Set;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let map = map_string_values(&lock(state), handle);
            let mut st = lock(state);
            let entries = map_entry_values_for(rt, &mut st, handle, &map);
            Ok(Some(alloc_hash_set(rt, &mut st, entries)))
        });
        reg(loader, state, count, owner, "keySet", "()Ljava/util/Set;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let map = map_string_values(&lock(state), handle);
            let mut st = lock(state);
            let keys = map_key_values_for(rt, &mut st, handle, &map);
            Ok(Some(alloc_hash_set(rt, &mut st, keys)))
        });
        reg(loader, state, count, owner, "values", "()Ljava/util/Collection;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let values: Vec<JValue> = {
                let map = st.maps.get(&handle.0).cloned().unwrap_or_default();
                ordered_keys(&st, handle, &map).into_iter().map(|k| map[&k]).collect()
            };
            let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
            st.lists.insert(list_handle.0, values);
            Ok(Some(JValue::Ref(list_handle)))
        });
        reg_ctx(loader, state, count, owner, "forEach", "(Ljava/util/function/BiConsumer;)V", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let consumer = args.get(1).copied().unwrap_or(JValue::Null);
            let (map, preserved) = {
                let st = lock(state);
                (
                    map_string_values(&st, handle),
                    st.map_keys.get(&handle.0).cloned().unwrap_or_default(),
                )
            };
            let keys = ordered_keys(&lock(state), handle, &map);
            for key in keys {
                let value = map[&key];
                let key_value = preserved
                    .get(&key)
                    .copied()
                    .unwrap_or_else(|| decode_map_key(rt, &mut lock(state), &key));
                invoke_object_method(loader, rt, consumer, "accept", "(Ljava/lang/Object;Ljava/lang/Object;)V", &[key_value, value])?;
            }
            Ok(None)
        });
        reg_ctx(loader, state, count, owner, "computeIfAbsent", "(Ljava/lang/Object;Ljava/util/function/Function;)Ljava/lang/Object;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let key_value = args.get(1).copied().unwrap_or(JValue::Null);
            let function = args.get(2).copied().unwrap_or(JValue::Null);
            let key = {
                let st = lock(state);
                key_of(rt, &st, key_value)
            };
            let existing = lock(state).maps.get(&handle.0).and_then(|map| map.get(&key)).copied();
            if let Some(value) = existing
                && !is_null_value(value)
            {
                return Ok(Some(value));
            }
            let computed = invoke_function(loader, rt, function, key_value)?;
            if !is_null_value(computed) {
                let mut st = lock(state);
                note_key(&mut st, handle, &key);
                st.map_keys.entry(handle.0).or_default().insert(key.clone(), key_value);
                st.maps.entry(handle.0).or_default().insert(key, computed);
            }
            Ok(Some(computed))
        });
        reg_ctx(loader, state, count, owner, "merge", "(Ljava/lang/Object;Ljava/lang/Object;Ljava/util/function/BiFunction;)Ljava/lang/Object;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let key_value = args.get(1).copied().unwrap_or(JValue::Null);
            let value = args.get(2).copied().unwrap_or(JValue::Null);
            let function = args.get(3).copied().unwrap_or(JValue::Null);
            let key = {
                let st = lock(state);
                key_of(rt, &st, key_value)
            };
            let existing = lock(state).maps.get(&handle.0).and_then(|map| map.get(&key)).copied();
            let merged = match existing {
                Some(old) if !is_null_value(old) => invoke_bifunction(loader, rt, function, old, value)?,
                _ => value,
            };
            if is_null_value(merged) {
                let mut st = lock(state);
                if let Some(map) = st.maps.get_mut(&handle.0) {
                    map.remove(&key);
                    if let Some(order) = st.map_order.get_mut(&handle.0) { order.entries.retain(|k| k != &key); }
                }
                if let Some(kmap) = st.map_keys.get_mut(&handle.0) {
                    kmap.remove(&key);
                }
            } else {
                let mut st = lock(state);
                note_key(&mut st, handle, &key);
                st.map_keys.entry(handle.0).or_default().insert(key.clone(), key_value);
                st.maps.entry(handle.0).or_default().insert(key, merged);
            }
            Ok(Some(merged))
        });
    }
    reg(loader, state, count, "java/util/Map", "of", "()Ljava/util/Map;", |state, rt, _| {
        let mut st = lock(state);
        let handle = rt.heap.alloc_instance(SHIM_CLASS_IMMUTABLE_MAP, 0);
        st.maps.insert(handle.0, HashMap::new());
        Ok(Some(JValue::Ref(handle)))
    });
    for (params, desc) in [
        (1_usize, "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map;"),
        (2_usize, "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map;"),
        (3_usize, "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map;"),
    ] {
        reg(loader, state, count, "java/util/Map", "of", desc, move |state, rt, args| {
            let mut st = lock(state);
            let mut map = HashMap::new();
            let mut kmap = HashMap::new();
            for index in 0..params {
                let key_value = args.get(index * 2).copied().unwrap_or(JValue::Null);
                let key = key_of(rt, &st, key_value);
                let value = args.get(index * 2 + 1).copied().unwrap_or(JValue::Null);
                kmap.insert(key.clone(), key_value);
                map.insert(key, value);
            }
            let handle = rt.heap.alloc_instance(SHIM_CLASS_IMMUTABLE_MAP, 0);
            st.maps.insert(handle.0, map);
            st.map_keys.insert(handle.0, kmap);
            Ok(Some(JValue::Ref(handle)))
        });
    }
    reg(loader, state, count, "java/util/Map", "of", "([Ljava/lang/Object;)Ljava/util/Map;", |state, rt, args| {
        let mut st = lock(state);
        let mut map = HashMap::new();
        let mut kmap = HashMap::new();
        if let Some(array) = args.first().and_then(|v| v.as_ref()) {
            let len = array_len_of(rt, array).unwrap_or(0);
            let mut index = 0;
            while index + 1 < len {
                let key_value = array_elem_of(rt, array, index).unwrap_or(JValue::Null);
                let key = key_of(rt, &st, key_value);
                let value = array_elem_of(rt, array, index + 1).unwrap_or(JValue::Null);
                kmap.insert(key.clone(), key_value);
                map.insert(key, value);
                index += 2;
            }
        }
        let handle = rt.heap.alloc_instance(SHIM_CLASS_IMMUTABLE_MAP, 0);
        st.maps.insert(handle.0, map);
        st.map_keys.insert(handle.0, kmap);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "java/util/Map$Entry", "getKey", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let key = lock(state).map_entries.get(&handle.0).map(|(key, _)| *key).unwrap_or(JValue::Null);
        Ok(Some(key))
    });
    reg(loader, state, count, "java/util/Map$Entry", "getValue", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = lock(state).map_entries.get(&handle.0).map(|(_, value)| *value).unwrap_or(JValue::Null);
        Ok(Some(value))
    });
    reg(loader, state, count, "java/util/Map$Entry", "setValue", "(Ljava/lang/Object;)Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let entry = st.map_entries.entry(handle.0).or_insert((JValue::Null, JValue::Null));
        let old = entry.1;
        entry.1 = value;
        Ok(Some(old))
    });
    reg(loader, state, count, "java/util/Map$Entry", "equals", "(Ljava/lang/Object;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let equal = match (st.map_entries.get(&handle.0), other.as_ref().and_then(|h| st.map_entries.get(&h.0))) {
            (Some((ka, va)), Some((kb, vb))) => values_equal(rt, &st, *ka, *kb) && values_equal(rt, &st, *va, *vb),
            _ => false,
        };
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, state, count, "java/util/Map$Entry", "hashCode", "()I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let (key, value) = st.map_entries.get(&handle.0).copied().unwrap_or((JValue::Null, JValue::Null));
        let hash = hash_of(rt, &st, key) ^ hash_of(rt, &st, value);
        Ok(Some(JValue::I32(hash)))
    });

    // ---- Pack #4: Object.getClass / Comparable / Exception / Annotation / UnaryOperator ----
    reg_ctx(loader, state, count, "java/lang/Object", "getClass", "()Ljava/lang/Class;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let _ = state;
        let name = loader.class_name_of_handle(handle, rt).unwrap_or_else(|| "java/lang/Object".to_owned());
        Ok(Some(loader.class_object_for_name(&name, rt)))
    });
    reg(loader, state, count, "java/lang/Comparable", "equals", "(Ljava/lang/Object;)Z", |state, rt, args| {
        let st = lock(state);
        let lhs = args.first().copied().unwrap_or(JValue::Null);
        let rhs = args.get(1).copied().unwrap_or(JValue::Null);
        Ok(Some(JValue::I32(i32::from(values_equal(rt, &st, lhs, rhs)))))
    });
    reg(loader, state, count, "java/lang/Exception", "printStackTrace", "()V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let message = {
            let st = lock(state);
            st.exceptions.get(&handle.0).map(|(name, msg)| if msg.is_empty() { name.clone() } else { format!("{name}: {msg}") }).unwrap_or_default()
        };
        let _ = rt;
        lock(state).render_state.insert("last_stack_trace".to_owned(), JValue::Ref(rt.heap.alloc_string(message)));
        Ok(None)
    });
    reg_ctx(loader, state, count, "java/lang/annotation/Annotation", "annotationType", "()Ljava/lang/Class;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let name = loader.class_name_of_handle(handle, rt).unwrap_or_else(|| "java/lang/annotation/Annotation".to_owned());
        let _ = state;
        Ok(Some(loader.class_object_for_name(&name, rt)))
    });
    reg(loader, state, count, "java/util/function/UnaryOperator", "apply", "(Ljava/lang/Object;)Ljava/lang/Object;", |_, _, args| {
        Ok(Some(args.get(1).copied().unwrap_or(JValue::Null)))
    });
    reg(loader, state, count, "java/util/concurrent/CompletableFuture", "thenAccept", "(Ljava/util/function/Consumer;)Ljava/util/concurrent/CompletableFuture;", |state, _rt, args| {
        let handle = recv_handle(args)?;
        let _ = state;
        Ok(Some(JValue::Ref(handle)))
    });
    for owner in ["java/lang/IOException", "java/io/IOException"] {
        reg(loader, state, count, owner, "<init>", "(Ljava/lang/String;)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let message = exception_message_arg(rt, args, 1);
            lock(state).exceptions.insert(handle.0, ("java/io/IOException".to_owned(), message));
            Ok(None)
        });
    }
    reg(loader, state, count, "java/lang/Runnable", "run", "()V", |state, _, args| {
        if let Ok(handle) = recv_handle(args) {
            let mut st = lock(state);
            let runs = st.object_props.get(&handle.0).and_then(|p| p.get("runs")).and_then(|v| v.as_i32()).unwrap_or(0);
            st.object_props.entry(handle.0).or_default().insert("runs".to_owned(), JValue::I32(runs + 1));
        }
        Ok(None)
    });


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
    for owner in ["net/minecraft/network/FriendlyByteBuf", "net/minecraft/network/RegistryFriendlyByteBuf"] {
        reg(loader, state, count, owner, "writeNbt", "(Lnet/minecraft/nbt/Tag;)Lnet/minecraft/network/FriendlyByteBuf;", |state, _rt, args| {
            let handle = recv_handle(args)?;
            let tag = args.get(1).copied().unwrap_or(JValue::Null);
            let text = nbt_stringify(&lock(state), tag);
            let mut st = lock(state);
            let buf = st.byte_bufs.entry(handle.0).or_default();
            buf.write_utf(&text);
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, state, count, owner, "readNbt", "()Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let text = {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(handle.0).or_default();
                buf.read_utf()?
            };
            let mut parser = SnbtParser { bytes: text.as_bytes(), pos: 0 };
            let parsed = parser.parse_value().map_err(|err| format!("readNbt: {err}"))?;
            let mut st = lock(state);
            let value = parsed_to_nbt(rt, &mut st, &parsed);
            if value.as_ref().is_some_and(|h| matches!(st.nbt_tags.get(&h.0), Some(NbtTag::Compound(_)))) {
                return Ok(Some(value));
            }
            Ok(Some(alloc_nbt_compound(rt, &mut st)))
        });
        reg(loader, state, count, owner, "writeUUID", "(Ljava/util/UUID;)Lnet/minecraft/network/FriendlyByteBuf;", |state, _rt, args| {
            let handle = recv_handle(args)?;
            let uuid = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "writeUUID uuid missing".to_owned())?;
            let (msb, lsb) = uuid_bits(&lock(state), uuid).ok_or_else(|| "writeUUID arg not UUID".to_owned())?;
            let mut st = lock(state);
            let buf = st.byte_bufs.entry(handle.0).or_default();
            buf.data.extend_from_slice(&msb.to_be_bytes());
            buf.data.extend_from_slice(&lsb.to_be_bytes());
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, state, count, owner, "readUUID", "()Ljava/util/UUID;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let (msb, lsb) = {
                let mut st = lock(state);
                let buf = st.byte_bufs.entry(handle.0).or_default();
                let bytes = buf.read_exact(16)?;
                let msb = i64::from_be_bytes(bytes[0..8].try_into().map_err(|_| "bad uuid".to_owned())?);
                let lsb = i64::from_be_bytes(bytes[8..16].try_into().map_err(|_| "bad uuid".to_owned())?);
                (msb, lsb)
            };
            let mut st = lock(state);
            Ok(Some(alloc_uuid(rt, &mut st, msb, lsb)))
        });
        reg_ctx(loader, state, count, owner, "writeEnum", "(Ljava/lang/Enum;)Lnet/minecraft/network/FriendlyByteBuf;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let enum_value = args.get(1).copied().unwrap_or(JValue::Null);
            let ordinal = enum_value.as_ref().and_then(|h| lock(state).enums.get(&h.0).map(|e| e.1)).unwrap_or_else(|| {
                let _ = loader.class_name_of_handle(handle, rt);
                0
            });
            let mut st = lock(state);
            st.byte_bufs.entry(handle.0).or_default().write_varint(ordinal);
            Ok(Some(JValue::Ref(handle)))
        });
        reg_ctx(loader, state, count, owner, "readEnum", "(Ljava/lang/Class;)Ljava/lang/Enum;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let class_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "readEnum class missing".to_owned())?;
            let ordinal = {
                let mut st = lock(state);
                st.byte_bufs.entry(handle.0).or_default().read_varint()?
            };
            let class_name = loader.class_name_of_object(class_handle).unwrap_or("java/lang/Enum").to_owned();
            let values_desc = format!("()[L{class_name};");
            if let Ok(Some(JValue::Ref(array))) = loader.invoke_static(&class_name, "values", &values_desc, &[], rt)
                && let Some(value) = array_elem_of(rt, array, ordinal.max(0) as usize)
            {
                return Ok(Some(value));
            }
            Ok(Some(JValue::Null))
        });
        reg_ctx(loader, state, count, owner, "writeCollection", "(Ljava/util/Collection;Lnet/minecraft/network/codec/StreamEncoder;)V", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let collection = args.get(1).and_then(|v| v.as_ref()).map(|h| list_values(&lock(state), h)).unwrap_or_default();
            let encoder = args.get(2).copied().unwrap_or(JValue::Null);
            {
                let mut st = lock(state);
                st.byte_bufs.entry(handle.0).or_default().write_varint(collection.len() as i32);
            }
            for item in collection {
                let _ = invoke_object_method(loader, rt, encoder, "encode", "(Ljava/lang/Object;Ljava/lang/Object;)V", &[item, JValue::Ref(handle)]);
            }
            Ok(None)
        });
        reg_ctx(loader, state, count, owner, "readList", "(Lnet/minecraft/network/codec/StreamDecoder;)Ljava/util/List;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let decoder = args.get(1).copied().unwrap_or(JValue::Null);
            let count = {
                let mut st = lock(state);
                st.byte_bufs.entry(handle.0).or_default().read_varint()?
            };
            let mut items = Vec::new();
            for _ in 0..count.max(0) {
                let item = invoke_object_method(loader, rt, decoder, "decode", "(Ljava/lang/Object;)Ljava/lang/Object;", &[JValue::Ref(handle)])?.unwrap_or(JValue::Null);
                items.push(item);
            }
            let mut st = lock(state);
            let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
            st.lists.insert(list_handle.0, items);
            Ok(Some(JValue::Ref(list_handle)))
        });
    }


    // ---- Pack #4: Minecraft math/physics/value types ----
    // Vec3: thin x/y/z accessors only. Construction/arithmetic/length lift
    // from real server-mojang.jar bytecode via PlatformClassIndex; shim-made
    // instances read the state map, real-bytecode instances read heap fields.
    for (method, axis) in [("x", 0_usize), ("y", 1), ("z", 2)] {
        reg(loader, state, count, "net/minecraft/world/phys/Vec3", method, "()D", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let mapped = lock(state).vec3s.get(&handle.0).copied();
            let value = match mapped {
                Some(v) => [v.0, v.1, v.2][axis],
                None => rt.heap.get_field(handle, axis).ok().and_then(|v| v.as_f64()).unwrap_or(0.0),
            };
            Ok(Some(JValue::F64(value)))
        });
    }
    // RandomSource
    for owner in ["net/minecraft/util/RandomSource", "net/minecraft/world/level/levelgen/GenerationPiece"] {
        let _ = owner;
    }
    reg(loader, state, count, "net/minecraft/util/RandomSource", "create", "()Lnet/minecraft/util/RandomSource;", |state, rt, _| {
        let handle = rt.heap.alloc_instance(SHIM_CLASS_RANDOM_SOURCE, 0);
        lock(state).random_seed.insert(handle.0, 0x9E37_79B9_7F4A_7C15);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "net/minecraft/util/RandomSource", "create", "(J)Lnet/minecraft/util/RandomSource;", |state, rt, args| {
        let handle = rt.heap.alloc_instance(SHIM_CLASS_RANDOM_SOURCE, 0);
        lock(state).random_seed.insert(handle.0, i64_arg(args, 0)? as u64);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "net/minecraft/util/RandomSource", "nextInt", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = next_random(&mut lock(state), handle.0);
        Ok(Some(JValue::I32(value as i32)))
    });
    reg(loader, state, count, "net/minecraft/util/RandomSource", "nextInt", "(I)I", |state, _, args| {
        let handle = recv_handle(args)?;
        let bound = i32_arg(args, 1)?.max(1) as u32;
        let value = next_random(&mut lock(state), handle.0) as u32;
        Ok(Some(JValue::I32((value % bound) as i32)))
    });
    reg(loader, state, count, "net/minecraft/util/RandomSource", "nextInt", "(II)I", |state, _, args| {
        let handle = recv_handle(args)?;
        let min = i32_arg(args, 1)?;
        let max = i32_arg(args, 2)?;
        if max <= min { return Ok(Some(JValue::I32(min))); }
        let value = next_random(&mut lock(state), handle.0) as u32;
        Ok(Some(JValue::I32(min + (value % ((max - min) as u32)) as i32)))
    });
    reg(loader, state, count, "net/minecraft/util/RandomSource", "nextFloat", "()F", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = next_random(&mut lock(state), handle.0);
        Ok(Some(JValue::F64(f64::from((value >> 40) as f32 / (1u32 << 24) as f32))))
    });
    reg(loader, state, count, "net/minecraft/util/RandomSource", "nextDouble", "()D", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = next_random(&mut lock(state), handle.0);
        Ok(Some(JValue::F64((value >> 11) as f64 / (1u64 << 53) as f64)))
    });
    reg(loader, state, count, "net/minecraft/util/RandomSource", "nextBoolean", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = next_random(&mut lock(state), handle.0) as u32;
        Ok(Some(JValue::I32((value & 1) as i32)))
    });
    reg(loader, state, count, "net/minecraft/util/RandomSource", "setSeed", "(J)V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).random_seed.insert(handle.0, i64_arg(args, 1)? as u64);
        Ok(None)
    });
    // ItemStack extras
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getComponentsPatch", "()Lnet/minecraft/core/component/DataComponentPatch;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let components = lock(state).item_components.get(&handle.0).cloned().unwrap_or_default();
        let patch = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        st.component_patches.insert(patch.0, components.clone());
        st.maps.insert(patch.0, components);
        Ok(Some(JValue::Ref(patch)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getHoverName", "()Lnet/minecraft/network/chat/Component;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = {
            let st = lock(state);
            st.item_components.get(&handle.0).and_then(|c| c.get("dc:minecraft:custom_name").copied()).and_then(|v| heap_string(rt, v))
        };
        let text = name.unwrap_or_else(|| {
            let st = lock(state);
            st.item_ids.get(&handle.0).and_then(|item| item.as_ref()).and_then(|h| st.data_components.get(&h.0).cloned()).unwrap_or_else(|| "item".to_owned())
        });
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "applyComponents", "(Lnet/minecraft/core/component/DataComponentPatch;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let patch = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "applyComponents patch missing".to_owned())?;
        let incoming = lock(state).maps.get(&patch.0).cloned().unwrap_or_default();
        let mut st = lock(state);
        st.component_patches.entry(patch.0).or_insert_with(|| incoming.clone());
        st.item_components.entry(handle.0).or_default().extend(incoming);
        let _ = rt;
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getCapability", "(Lnet/neoforged/neoforge/capabilities/ItemCapability;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let capability = args.get(1).copied().unwrap_or(JValue::Null);
        let existing = object_prop_get(&lock(state), handle, "capability_item").as_ref().and_then(|h| lock(state).maps.get(&h.0).and_then(|m| m.get("item_capability")).copied());
        if let Some(value) = existing { return Ok(Some(value)); }
        let cap_handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        st.object_props.entry(cap_handle.0).or_default().insert("capability".to_owned(), capability);
        st.object_props.entry(cap_handle.0).or_default().insert("item_stack".to_owned(), JValue::Ref(handle));
        let map_handle = rt.heap.alloc_instance(crate::heap::CLASS_HASH_MAP, 0);
        let mut m = HashMap::new();
        m.insert("item_capability".to_owned(), JValue::Ref(cap_handle));
        st.maps.insert(map_handle.0, m);
        st.object_props.entry(handle.0).or_default().insert("capability_item".to_owned(), JValue::Ref(map_handle));
        Ok(Some(JValue::Ref(cap_handle)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getCapability", "(Lnet/neoforged/neoforge/capabilities/ItemCapability;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let capability = args.get(1).copied().unwrap_or(JValue::Null);
        let context = args.get(2).copied().unwrap_or(JValue::Null);
        let cap_handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        let props = st.object_props.entry(cap_handle.0).or_default();
        props.insert("capability".to_owned(), capability);
        props.insert("context".to_owned(), context);
        props.insert("item_stack".to_owned(), JValue::Ref(handle));
        Ok(Some(JValue::Ref(cap_handle)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getDamageValue", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::I32(lock(state).item_damage.get(&handle.0).copied().unwrap_or(0))))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "setDamageValue", "(I)V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).item_damage.insert(handle.0, i32_arg(args, 1)?);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "save", "(Lnet/minecraft/core/HolderLookup$Provider;)Lnet/minecraft/nbt/Tag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let tag = nbt_tag_from_stack(rt, &mut st, JValue::Ref(handle));
        Ok(Some(tag))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "save", "(Lnet/minecraft/core/HolderLookup$Provider;Lnet/minecraft/nbt/Tag;)Lnet/minecraft/nbt/Tag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = args.get(2).and_then(|v| v.as_ref());
        let mut st = lock(state);
        let source = nbt_tag_from_stack(rt, &mut st, JValue::Ref(handle));
        if let Some(existing) = existing {
            let mut source_map = match st.nbt_tags.get(&source.as_ref().map_or(0, |h| h.0)).cloned() { Some(NbtTag::Compound(m)) => m, _ => HashMap::new() };
            if let Some(NbtTag::Compound(target)) = st.nbt_tags.get_mut(&existing.0) {
                for (key, value) in source_map.drain() {
                    target.insert(key, value);
                }
            }
            return Ok(Some(JValue::Ref(existing)));
        }
        Ok(Some(source))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "saveOptional", "(Lnet/minecraft/core/HolderLookup$Provider;)Lnet/minecraft/nbt/Tag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let tag = nbt_tag_from_stack(rt, &mut st, JValue::Ref(handle));
        Ok(Some(tag))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "parseOptional", "(Lnet/minecraft/core/HolderLookup$Provider;Lnet/minecraft/nbt/CompoundTag;)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let tag = args.get(2).and_then(|v| v.as_ref());
        let (item, count) = tag.and_then(|h| {
            let st = lock(state);
            match st.nbt_tags.get(&h.0) {
                Some(NbtTag::Compound(map)) => {
                    let count = map.get("count").and_then(|v| v.as_ref()).and_then(|ch| st.nbt_tags.get(&ch.0)).and_then(|t| match t { NbtTag::Int(v) => Some(*v), NbtTag::Byte(v) => Some(i32::from(*v)), _ => None }).unwrap_or(1);
                    Some((JValue::Null, count))
                }
                _ => None,
            }
        }).unwrap_or((JValue::Null, 0));
        let mut st = lock(state);
        Ok(Some(alloc_item_stack_with(rt, &mut st, item, count)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "split", "(I)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let amount = i32_arg(args, 1)?.max(0);
        let mut st = lock(state);
        let current = st.item_stacks.get(&handle.0).copied().unwrap_or(0);
        let take = amount.min(current);
        st.item_stacks.insert(handle.0, current - take);
        if let Some(crate_count) = st.item_stacks.get_mut(&handle.0) { let _ = crate_count; }
        let item = st.item_ids.get(&handle.0).copied().unwrap_or(JValue::Null);
        Ok(Some(alloc_item_stack_with(rt, &mut st, item, take)))
    });
    // Level / LevelReader / ServerLevel / ClientLevel extras
    reg(loader, state, count, "net/minecraft/world/level/Level", "getCapability", "(Lnet/neoforged/neoforge/capabilities/BlockCapability;Lnet/minecraft/core/BlockPos;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let cap = args.get(1).copied().unwrap_or(JValue::Null);
        let pos = args.get(2).copied().unwrap_or(JValue::Null);
        let _context = args.get(3).copied().unwrap_or(JValue::Null);
        let cap_handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        let props = st.object_props.entry(cap_handle.0).or_default();
        props.insert("capability".to_owned(), cap);
        props.insert("pos".to_owned(), pos);
        props.insert("level".to_owned(), JValue::Ref(handle));
        Ok(Some(JValue::Ref(cap_handle)))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "dimension", "()Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "dimension");
        if !is_null_value(existing) {
            return Ok(Some(existing));
        }
        let mut st = lock(state);
        let key = alloc_resource_key(rt, &mut st, "minecraft:dimension".to_owned(), "minecraft".to_owned(), "overworld".to_owned());
        set_object_prop(&mut st, handle, "dimension", key);
        Ok(Some(key))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "getChunkAt", "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/chunk/LevelChunk;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let pos = args.get(1).copied().unwrap_or(JValue::Null);
        let existing = object_prop_get(&lock(state), handle, "chunk");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let chunk = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        let props = st.object_props.entry(chunk.0).or_default();
        props.insert("level".to_owned(), JValue::Ref(handle));
        props.insert("pos".to_owned(), pos);
        st.object_props.entry(handle.0).or_default().insert("chunk".to_owned(), JValue::Ref(chunk));
        Ok(Some(JValue::Ref(chunk)))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "getChunkSource", "()Lnet/minecraft/world/level/chunk/ChunkSource;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "chunk_source");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let source = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        set_object_prop(&mut lock(state), handle, "chunk_source", JValue::Ref(source));
        Ok(Some(JValue::Ref(source)))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "getFluidState", "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/material/FluidState;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let pos = args.get(1).copied().unwrap_or(JValue::Null);
        let fluid_state = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STATE, 0);
        let mut st = lock(state);
        let props = st.object_props.entry(fluid_state.0).or_default();
        props.insert("level".to_owned(), JValue::Ref(handle));
        props.insert("pos".to_owned(), pos);
        props.insert("amount".to_owned(), JValue::I32(0));
        Ok(Some(JValue::Ref(fluid_state)))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "invalidateCapabilities", "(Lnet/minecraft/core/BlockPos;)V", |state, _rt, args| {
        let handle = recv_handle(args)?;
        let pos = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let entry = st.object_props.entry(handle.0).or_default();
        entry.insert("last_invalidated".to_owned(), pos);
        Ok(None)
    });
    for owner in ["net/minecraft/world/level/Level", "net/minecraft/server/level/ServerLevel"] {
        reg(loader, state, count, owner, "playSound", "(Lnet/minecraft/world/entity/player/Player;DDDLnet/minecraft/sounds/SoundEvent;Lnet/minecraft/sounds/SoundSource;FF)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let sound = args.get(5).copied().unwrap_or(JValue::Null);
            let source = args.get(6).copied().unwrap_or(JValue::Null);
            let volume = args.get(7).and_then(|value| value.as_f64()).unwrap_or(0.0);
            let pitch = args.get(8).and_then(|value| value.as_f64()).unwrap_or(0.0);
            let x = args.get(2).and_then(|value| value.as_f64()).unwrap_or(0.0);
            let y = args.get(3).and_then(|value| value.as_f64()).unwrap_or(0.0);
            let z = args.get(4).and_then(|value| value.as_f64()).unwrap_or(0.0);
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            let count = props.get("sound_count").and_then(|value| value.as_i32()).unwrap_or(0) + 1;
            props.insert("last_sound".to_owned(), sound);
            props.insert("last_sound_source".to_owned(), source);
            props.insert("last_sound_volume".to_owned(), JValue::F64(volume));
            props.insert("last_sound_pitch".to_owned(), JValue::F64(pitch));
            props.insert("last_sound_x".to_owned(), JValue::F64(x));
            props.insert("last_sound_y".to_owned(), JValue::F64(y));
            props.insert("last_sound_z".to_owned(), JValue::F64(z));
            props.insert("sound_count".to_owned(), JValue::I32(count));
            Ok(None)
        });
        reg(loader, state, count, owner, "playSound", "(Lnet/minecraft/world/entity/player/Player;Lnet/minecraft/core/BlockPos;Lnet/minecraft/sounds/SoundEvent;Lnet/minecraft/sounds/SoundSource;FF)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let pos = args.get(2).copied().unwrap_or(JValue::Null);
            let sound = args.get(3).copied().unwrap_or(JValue::Null);
            let source = args.get(4).copied().unwrap_or(JValue::Null);
            let volume = args.get(5).and_then(|value| value.as_f64()).unwrap_or(0.0);
            let pitch = args.get(6).and_then(|value| value.as_f64()).unwrap_or(0.0);
            let coords = pos.as_ref().and_then(|pos_handle| {
                let st = lock(state);
                pos_of(rt, &st, pos_handle)
            });
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            let count = props.get("sound_count").and_then(|value| value.as_i32()).unwrap_or(0) + 1;
            props.insert("last_sound".to_owned(), sound);
            props.insert("last_sound_source".to_owned(), source);
            props.insert("last_sound_volume".to_owned(), JValue::F64(volume));
            props.insert("last_sound_pitch".to_owned(), JValue::F64(pitch));
            props.insert("last_sound_pos".to_owned(), pos);
            if let Some((x, y, z)) = coords {
                props.insert("last_sound_x".to_owned(), JValue::F64(f64::from(x)));
                props.insert("last_sound_y".to_owned(), JValue::F64(f64::from(y)));
                props.insert("last_sound_z".to_owned(), JValue::F64(f64::from(z)));
            }
            props.insert("sound_count".to_owned(), JValue::I32(count));
            Ok(None)
        });
        reg(loader, state, count, owner, "addFreshEntity", "(Lnet/minecraft/world/entity/Entity;)Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let entity = args.get(1).copied().unwrap_or(JValue::Null);
            if is_null_value(entity) {
                return Ok(Some(JValue::I32(0)));
            }
            let mut st = lock(state);
            st.levels.entry(handle.0).or_default().entities.push(entity);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("last_entity".to_owned(), entity);
            let count = props.get("entity_count").and_then(|value| value.as_i32()).unwrap_or(0) + 1;
            props.insert("entity_count".to_owned(), JValue::I32(count));
            Ok(Some(JValue::I32(1)))
        });
        reg(loader, state, count, owner, "addParticle", "(Lnet/minecraft/core/particles/ParticleOptions;DDDDDD)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let particle = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("last_particle".to_owned(), particle);
            let count = props.get("particle_count").and_then(|value| value.as_i32()).unwrap_or(0) + 1;
            props.insert("particle_count".to_owned(), JValue::I32(count));
            for (index, key) in [(2_usize, "last_particle_x"), (3, "last_particle_y"), (4, "last_particle_z")] {
                if let Some(value) = args.get(index).and_then(|value| value.as_f64()) {
                    props.insert(key.to_owned(), JValue::F64(value));
                }
            }
            Ok(None)
        });
        reg(loader, state, count, owner, "sendBlockUpdated", "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/block/state/BlockState;I)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let pos_handle = args.get(1).and_then(|value| value.as_ref()).ok_or_else(|| "Level.sendBlockUpdated pos missing".to_owned())?;
            let block_state = args.get(3).copied().unwrap_or(JValue::Null);
            let flags = args.get(4).and_then(|value| value.as_i32()).unwrap_or(0);
            let mut st = lock(state);
            let coords = pos_of(rt, &st, pos_handle).ok_or_else(|| "Level.sendBlockUpdated pos not BlockPos".to_owned())?;
            let level = st.levels.entry(handle.0).or_default();
            level.blocks.insert(coords, block_state);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("last_block_update_state".to_owned(), block_state);
            props.insert("last_block_update_flags".to_owned(), JValue::I32(flags));
            Ok(None)
        });
        reg(loader, state, count, owner, "getDayTime", "()J", |state, _, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let day_time = st.levels.get(&handle.0).map_or(0, |level| level.day_time);
            Ok(Some(JValue::I64(day_time)))
        });
        reg(loader, state, count, owner, "setDayTime", "(J)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let day_time = i64_arg(args, 1)?;
            let mut st = lock(state);
            st.levels.entry(handle.0).or_default().day_time = day_time;
            Ok(None)
        });
    }
    for (method, desc) in [
        ("sendParticles", "(Lnet/minecraft/core/particles/ParticleOptions;DDDIDDDD)I"),
        ("sendParticles", "(Lnet/minecraft/core/particles/ParticleOptions;DDDIDDDDDZ)I"),
        ("sendParticles", "(Lnet/minecraft/core/particles/ParticleOptions;DDDIDDDD)Z"),
        ("sendParticles", "(Lnet/minecraft/core/particles/ParticleOptions;DDDIDDDDDZ)Z"),
        ("sendParticles", "(Lnet/minecraft/server/level/ServerPlayer;Lnet/minecraft/core/particles/ParticleOptions;ZDDDIDDDD)I"),
        ("sendParticles", "(Lnet/minecraft/server/level/ServerPlayer;Lnet/minecraft/core/particles/ParticleOptions;ZDDDIDDDD)Z"),
    ] {
        reg(loader, state, count, "net/minecraft/server/level/ServerLevel", method, desc, |state, _, args| {
            let handle = recv_handle(args)?;
            let particle = args.get(1).filter(|value| value.as_ref().is_some_and(|h| !h.is_null())).copied()
                .or_else(|| args.get(2).copied())
                .unwrap_or(JValue::Null);
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("last_particle".to_owned(), particle);
            let count = props.get("particle_count").and_then(|value| value.as_i32()).unwrap_or(0) + 1;
            props.insert("particle_count".to_owned(), JValue::I32(count));
            Ok(Some(JValue::I32(1)))
        });
    }
    reg(loader, state, count, "net/minecraft/server/level/ServerLevel", "isClientSide", "()Z", |_, _, _| Ok(Some(JValue::I32(0))));
    reg(loader, state, count, "net/minecraft/client/multiplayer/ClientLevel", "getGameTime", "()J", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::I64(lock(state).levels.get(&handle.0).map_or(0, |l| l.game_time))))
    });
    reg(loader, state, count, "net/minecraft/client/multiplayer/ClientLevel", "isAreaLoaded", "(Lnet/minecraft/core/BlockPos;I)Z", |_, _, _| Ok(Some(JValue::I32(1))));
    reg(loader, state, count, "net/minecraft/client/multiplayer/ClientLevel", "registryAccess", "()Lnet/minecraft/core/RegistryAccess;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "registry_access");
        if !is_null_value(existing) {
            return Ok(Some(existing));
        }
        let mut st = lock(state);
        let obj = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        st.object_props.entry(obj.0).or_default().insert("level".to_owned(), JValue::Ref(handle));
        set_object_prop(&mut st, handle, "registry_access", JValue::Ref(obj));
        Ok(Some(JValue::Ref(obj)))
    });
    reg(loader, state, count, "net/minecraft/server/level/ServerLevel", "getGameTime", "()J", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::I64(lock(state).levels.get(&handle.0).map_or(0, |l| l.game_time))))
    });
    // Player / Inventory / Container / Slot / Menu
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getInventory", "()Lnet/minecraft/world/entity/player/Inventory;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "inventory");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let inv_handle = rt.heap.alloc_instance(SHIM_CLASS_CONTAINER, 0);
        let mut st = lock(state);
        let slots = vec![empty_item_stack(rt, &mut st); 36];
        st.containers.insert(inv_handle.0, slots);
        st.object_props.entry(handle.0).or_default().insert("inventory".to_owned(), JValue::Ref(inv_handle));
        Ok(Some(JValue::Ref(inv_handle)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getAbilities", "()Lnet/minecraft/world/entity/player/Abilities;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "abilities");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let abilities = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        st.object_props.entry(abilities.0).or_default();
        st.object_props.entry(handle.0).or_default().insert("abilities".to_owned(), JValue::Ref(abilities));
        Ok(Some(JValue::Ref(abilities)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getUUID", "()Ljava/util/UUID;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "uuid");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let mut st = lock(state);
        let (msb, lsb) = next_uuid_bits(&mut st);
        let uuid = alloc_uuid(rt, &mut st, msb, lsb);
        st.object_props.entry(handle.0).or_default().insert("uuid".to_owned(), uuid);
        Ok(Some(uuid))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "setItemInHand", "(Lnet/minecraft/world/InteractionHand;Lnet/minecraft/world/item/ItemStack;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let hand = args.get(1).and_then(|v| v.as_ref()).map(|h| lock(state).enums.get(&h.0).map(|e| e.0.clone()).unwrap_or_else(|| "MAIN_HAND".to_owned())).unwrap_or_else(|| "MAIN_HAND".to_owned());
        let stack = args.get(2).copied().unwrap_or(JValue::Null);
        lock(state).object_props.entry(handle.0).or_default().insert(format!("hand:{hand}"), stack);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "displayClientMessage", "(Lnet/minecraft/network/chat/Component;Z)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let message = args.get(1).copied().unwrap_or(JValue::Null);
        let action_bar = bool_arg(args, 2);
        lock(state).object_props.entry(handle.0).or_default().insert(if action_bar { "action_bar_message".to_owned() } else { "chat_message".to_owned() }, message);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getEntityData", "()Lnet/minecraft/network/syncher/SynchedEntityData;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "entity_data");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let data = rt.heap.alloc_instance(SHIM_CLASS_SYNCED_DATA, 0);
        let mut st = lock(state);
        st.object_props.entry(data.0).or_default().insert("player".to_owned(), JValue::Ref(handle));
        st.entity_data.entry(data.0).or_default().insert("player".to_owned(), JValue::Ref(handle));
        st.object_props.entry(handle.0).or_default().insert("entity_data".to_owned(), JValue::Ref(data));
        Ok(Some(JValue::Ref(data)))
    });
    for (method, desc, value) in [
        ("getLuck", "()F", JValue::F64(0.0)),
        ("isShiftKeyDown", "()Z", JValue::I32(0)),
    ] {
        reg(loader, state, count, "net/minecraft/world/entity/player/Player", method, desc, move |state, _, args| {
            let handle = recv_handle(args)?;
            let stored = object_prop_get(&lock(state), handle, method);
            Ok(Some(if is_null_value(stored) { value } else { stored }))
        });
    }
    for owner in [
        "net/minecraft/world/entity/Entity",
        "net/minecraft/world/entity/player/Player",
        "net/minecraft/world/entity/LivingEntity",
        "net/minecraft/server/level/ServerPlayer",
        "net/minecraft/world/entity/item/ItemEntity",
    ] {
        for (method, axis) in [("getX", "x"), ("getY", "y"), ("getZ", "z")] {
            reg(loader, state, count, owner, method, "()D", move |state, _, args| {
                let handle = recv_handle(args)?;
                let value = entity_coord(&lock(state), handle, axis);
                Ok(Some(JValue::F64(value)))
            });
        }
    }
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "position", "()Lnet/minecraft/world/phys/Vec3;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let x = entity_coord(&st, handle, "x");
        let y = entity_coord(&st, handle, "y");
        let z = entity_coord(&st, handle, "z");
        drop(st);
        let pos = rt.heap.alloc_instance(SHIM_CLASS_VEC3, 0);
        lock(state).vec3s.insert(pos.0, (x, y, z));
        Ok(Some(JValue::Ref(pos)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getName", "()Lnet/minecraft/network/chat/Component;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let name = object_prop_get(&lock(state), handle, "name_component");
        if !is_null_value(name) { return Ok(Some(name)); }
        let mut st = lock(state);
        let component = alloc_component(rt, "Player".to_owned(), &mut st);
        st.object_props.entry(handle.0).or_default().insert("name_component".to_owned(), component);
        Ok(Some(component))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getGameProfile", "()Lcom/mojang/authlib/GameProfile;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "profile");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let profile = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let st_lock = lock(state);
        let uuid = st_lock.object_props.get(&handle.0).and_then(|p| p.get("uuid")).copied().unwrap_or(JValue::Null);
        drop(st_lock);
        let mut st = lock(state);
        let props = st.object_props.entry(profile.0).or_default();
        props.insert("uuid".to_owned(), uuid);
        props.insert("name".to_owned(), JValue::Ref(rt.heap.alloc_string("Player".to_owned())));
        st.object_props.entry(handle.0).or_default().insert("profile".to_owned(), JValue::Ref(profile));
        Ok(Some(JValue::Ref(profile)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getMainHandItem", "()Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let stack = object_prop_get(&lock(state), handle, "hand:MAIN_HAND");
        if !is_null_value(stack) { return Ok(Some(stack)); }
        let mut st = lock(state);
        Ok(Some(empty_item_stack(rt, &mut st)))
    });
    // ---- Pack #4: NeoForge fluids / energy / capabilities / network / config / events ----
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "<init>", "(Lnet/minecraft/world/level/material/Fluid;I)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let fluid = args.get(1).copied().unwrap_or(JValue::Null);
        let amount = i32_arg(args, 2)?.max(0);
        lock(state).fluid_stacks.insert(handle.0, (fluid, amount));
        Ok(None)
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "<init>", "(Lnet/minecraft/world/level/material/Fluid;ILnet/minecraft/core/component/DataComponentPatch;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let fluid = args.get(1).copied().unwrap_or(JValue::Null);
        let amount = i32_arg(args, 2)?.max(0);
        let patch = args.get(3).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        st.fluid_stacks.insert(handle.0, (fluid, amount));
        st.object_props.entry(handle.0).or_default().insert("components_patch".to_owned(), patch);
        Ok(None)
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "getFluid", "()Lnet/minecraft/world/level/material/Fluid;", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(lock(state).fluid_stacks.get(&handle.0).map_or(JValue::Null, |fs| fs.0)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "getAmount", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::I32(lock(state).fluid_stacks.get(&handle.0).map_or(0, |fs| fs.1))))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "setAmount", "(I)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let amount = i32_arg(args, 1)?.max(0);
        if let Some(fs) = lock(state).fluid_stacks.get_mut(&handle.0) { fs.1 = amount; }
        Ok(None)
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "isEmpty", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let empty = lock(state).fluid_stacks.get(&handle.0).is_none_or(|fs| fs.1 <= 0 || is_null_value(fs.0));
        Ok(Some(JValue::I32(i32::from(empty))))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "copy", "()Lnet/neoforged/neoforge/fluids/FluidStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let (fluid, amount) = lock(state).fluid_stacks.get(&handle.0).copied().unwrap_or((JValue::Null, 0));
        let out = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
        let mut st = lock(state);
        st.fluid_stacks.insert(out.0, (fluid, amount));
        let patch = st.object_props.get(&handle.0).and_then(|p| p.get("components_patch")).copied();
        if let Some(patch) = patch { st.object_props.entry(out.0).or_default().insert("components_patch".to_owned(), patch); }
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "grow", "(I)Lnet/neoforged/neoforge/fluids/FluidStack;", |state, _, args| {
        let handle = recv_handle(args)?;
        let delta = i32_arg(args, 1)?;
        if let Some(fs) = lock(state).fluid_stacks.get_mut(&handle.0) { fs.1 = (fs.1 + delta).max(0); }
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "shrink", "(I)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let delta = i32_arg(args, 1)?;
        if let Some(fs) = lock(state).fluid_stacks.get_mut(&handle.0) { fs.1 = (fs.1 - delta).max(0); }
        Ok(None)
    });
    for (method, desc) in [
        ("is", "(Lnet/minecraft/world/level/material/Fluid;)Z"),
        ("is", "(Lnet/minecraft/tags/TagKey;)Z"),
    ] {
        reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", method, desc, move |state, _, args| {
            let handle = recv_handle(args)?;
            let other = args.get(1).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let fluid = st.fluid_stacks.get(&handle.0).map_or(JValue::Null, |fs| fs.0);
            let matches = if desc.contains("TagKey") {
                false
            } else {
                other.as_ref().is_some_and(|h| fluid.as_ref() == Some(h))
            };
            Ok(Some(JValue::I32(i32::from(matches))))
        });
    }
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "isSameFluid", "(Lnet/neoforged/neoforge/fluids/FluidStack;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).and_then(|v| v.as_ref());
        let st = lock(state);
        let lhs = st.fluid_stacks.get(&handle.0).map(|fs| fs.0);
        let rhs = other.and_then(|h| st.fluid_stacks.get(&h.0).map(|fs| fs.0));
        Ok(Some(JValue::I32(i32::from(lhs.is_some() && lhs == rhs))))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "isSameFluidSameComponents", "(Lnet/neoforged/neoforge/fluids/FluidStack;Lnet/neoforged/neoforge/fluids/FluidStack;)Z", |state, _, args| {
        let lhs = args.first().and_then(|v| v.as_ref());
        let rhs = args.get(1).and_then(|v| v.as_ref());
        let st = lock(state);
        let same = lhs.and_then(|h| st.fluid_stacks.get(&h.0).map(|fs| fs.0)) == rhs.and_then(|h| st.fluid_stacks.get(&h.0).map(|fs| fs.0));
        Ok(Some(JValue::I32(i32::from(same && lhs.is_some()))))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "getComponentsPatch", "()Lnet/minecraft/core/component/DataComponentPatch;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "components_patch");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let patch = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        st.maps.insert(patch.0, HashMap::new());
        st.object_props.entry(handle.0).or_default().insert("components_patch".to_owned(), JValue::Ref(patch));
        Ok(Some(JValue::Ref(patch)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "getHoverName", "()Lnet/minecraft/network/chat/Component;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let fluid = lock(state).fluid_stacks.get(&handle.0).map_or(JValue::Null, |fs| fs.0);
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, format!("fluid#{}", fluid.as_ref().map_or(0, |h| h.0)), &mut st)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "equals", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).and_then(|v| v.as_ref());
        let st = lock(state);
        let lhs = st.fluid_stacks.get(&handle.0).map(|fs| (fs.0, fs.1));
        let rhs = other.and_then(|h| st.fluid_stacks.get(&h.0).map(|fs| (fs.0, fs.1)));
        Ok(Some(JValue::I32(i32::from(lhs.is_some() && lhs == rhs))))
    });
    // Fluid handler / FluidTank
    for owner in [
        "net/neoforged/neoforge/fluids/FluidTank",
        "net/neoforged/neoforge/fluids/capability/IFluidHandler",
    ] {
        reg(loader, state, count, owner, "<init>", "(I)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let capacity = i32_arg(args, 1)?.max(0);
            let fluid = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
            lock(state).fluid_stacks.insert(fluid.0, (JValue::Null, 0));
            lock(state).fluid_handlers.insert(handle.0, vec![(JValue::Ref(fluid), 0, capacity)]);
            Ok(None)
        });
        reg(loader, state, count, owner, "getTanks", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::I32(lock(state).fluid_handlers.get(&handle.0).map_or(0, |t| t.len() as i32))))
        });
        reg(loader, state, count, owner, "getFluidInTank", "(I)Lnet/neoforged/neoforge/fluids/FluidStack;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let index = i32_arg(args, 1)?.max(0) as usize;
            let tank = lock(state).fluid_handlers.get(&handle.0).and_then(|t| t.get(index)).cloned();
            let Some((fluid_stack_handle, amount, _capacity)) = tank else {
                let mut st = lock(state);
                let out = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
                st.fluid_stacks.insert(out.0, (JValue::Null, 0));
                return Ok(Some(JValue::Ref(out)));
            };
            let fluid = fluid_stack_handle.as_ref().and_then(|h| lock(state).fluid_stacks.get(&h.0).map(|fs| fs.0)).unwrap_or(JValue::Null);
            let out = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
            lock(state).fluid_stacks.insert(out.0, (fluid, amount));
            Ok(Some(JValue::Ref(out)))
        });
        reg(loader, state, count, owner, "getTankCapacity", "(I)I", |state, _, args| {
            let handle = recv_handle(args)?;
            let index = i32_arg(args, 1)?.max(0) as usize;
            Ok(Some(JValue::I32(lock(state).fluid_handlers.get(&handle.0).and_then(|t| t.get(index)).map_or(0, |t| t.2))))
        });
        reg_ctx(loader, state, count, owner, "fill", "(Lnet/neoforged/neoforge/fluids/FluidStack;Lnet/neoforged/neoforge/fluids/capability/IFluidHandler$FluidAction;)I", |_, state, rt, args| {
            let handle = recv_handle(args)?;
            let stack = args.get(1).and_then(|v| v.as_ref());
            let action = args.get(2).and_then(|v| v.as_ref());
            let (incoming_fluid, incoming_amount) = stack.and_then(|h| lock(state).fluid_stacks.get(&h.0).copied()).unwrap_or((JValue::Null, 0));
            let simulate = action_name(state, action).contains("SIMULATE");
            let (mut tanks, fluids) = {
                let st = lock(state);
                let tanks = st.fluid_handlers.get(&handle.0).cloned().unwrap_or_default();
                (tanks, st.fluid_stacks.clone())
            };
            if tanks.is_empty() {
                let fluid_stack = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
                let mut st = lock(state);
                st.fluid_stacks.insert(fluid_stack.0, (JValue::Null, 0));
                tanks.push((JValue::Ref(fluid_stack), 0, 0));
            }
            let mut accepted = 0_i32;
            for (fluid_handle, amount, capacity) in tanks.iter_mut() {
                let fluid = fluid_handle.as_ref().and_then(|h| fluids.get(&h.0).map(|fs| fs.0)).unwrap_or(JValue::Null);
                let matches = (is_null_value(fluid) || fluid.as_ref() == incoming_fluid.as_ref()) && *amount < *capacity;
                if matches {
                    accepted = incoming_amount.max(0).min((*capacity - *amount).max(0));
                    if !simulate && accepted > 0 {
                        *amount += accepted;
                        if let Some(h) = fluid_handle.as_ref()
                            && let Some(fs) = fluids.get(&h.0) {
                                let _ = fs;
                            }
                    }
                    break;
                }
            }
            let mut st = lock(state);
            if !simulate && accepted > 0 {
                for (index, (fluid_handle, amount, _capacity)) in tanks.iter().enumerate() {
                    if let Some(h) = fluid_handle.as_ref()
                        && let Some(fs) = st.fluid_stacks.get_mut(&h.0)
                            && (fs.1 != *amount || *amount > 0) {
                                fs.0 = incoming_fluid;
                                fs.1 = *amount;
                            }
                    let _ = index;
                }
            }
            st.fluid_handlers.insert(handle.0, tanks);
            Ok(Some(JValue::I32(accepted)))
        });
        reg_ctx(loader, state, count, owner, "drain", "(Lnet/neoforged/neoforge/fluids/FluidStack;Lnet/neoforged/neoforge/fluids/capability/IFluidHandler$FluidAction;)Lnet/neoforged/neoforge/fluids/FluidStack;", |_, state, rt, args| {
            let handle = recv_handle(args)?;
            let requested = args.get(1).and_then(|v| v.as_ref()).and_then(|h| lock(state).fluid_stacks.get(&h.0).map(|fs| fs.1)).unwrap_or(0);
            let action = args.get(2).and_then(|v| v.as_ref());
            let simulate = action_name(state, action).contains("SIMULATE");
            let mut drained = (JValue::Null, 0);
            {
                let mut st = lock(state);
                let mut tanks = st.fluid_handlers.get(&handle.0).cloned().unwrap_or_default();
                if let Some((fluid_handle, amount, _capacity)) = tanks.first_mut() {
                    let take = requested.max(0).min(*amount);
                    let fluid = fluid_handle.as_ref().and_then(|h| st.fluid_stacks.get(&h.0).map(|fs| fs.0)).unwrap_or(JValue::Null);
                    if !simulate {
                        *amount -= take;
                        if let Some(h) = fluid_handle.as_ref()
                            && let Some(fs) = st.fluid_stacks.get_mut(&h.0) { fs.1 = *amount; }
                    }
                    drained = (fluid, take);
                }
                st.fluid_handlers.insert(handle.0, tanks);
            }
            let out = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
            lock(state).fluid_stacks.insert(out.0, drained);
            Ok(Some(JValue::Ref(out)))
        });
        reg_ctx(loader, state, count, owner, "drain", "(ILnet/neoforged/neoforge/fluids/capability/IFluidHandler$FluidAction;)Lnet/neoforged/neoforge/fluids/FluidStack;", |_, state, rt, args| {
            let handle = recv_handle(args)?;
            let requested = i32_arg(args, 1)?.max(0);
            let action = args.get(2).and_then(|v| v.as_ref());
            let simulate = action_name(state, action).contains("SIMULATE");
            let mut drained = (JValue::Null, 0);
            {
                let mut st = lock(state);
                let mut tanks = st.fluid_handlers.get(&handle.0).cloned().unwrap_or_default();
                if let Some((fluid_handle, amount, _capacity)) = tanks.first_mut() {
                    let take = requested.min(*amount);
                    let fluid = fluid_handle.as_ref().and_then(|h| st.fluid_stacks.get(&h.0).map(|fs| fs.0)).unwrap_or(JValue::Null);
                    if !simulate {
                        *amount -= take;
                        if let Some(h) = fluid_handle.as_ref()
                            && let Some(fs) = st.fluid_stacks.get_mut(&h.0) { fs.1 = *amount; }
                    }
                    drained = (fluid, take);
                }
                st.fluid_handlers.insert(handle.0, tanks);
            }
            let out = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
            lock(state).fluid_stacks.insert(out.0, drained);
            Ok(Some(JValue::Ref(out)))
        });
        reg(loader, state, count, owner, "isFluidValid", "(ILnet/neoforged/neoforge/fluids/FluidStack;)Z", |_, _, _| Ok(Some(JValue::I32(1))));
    }
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidActionResult", "success", "(Lnet/minecraft/world/item/ItemStack;)Lnet/neoforged/neoforge/fluids/FluidActionResult;", |state, rt, args| {
        let result = args.first().copied().unwrap_or(JValue::Null);
        let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        let props = st.object_props.entry(handle.0).or_default();
        props.insert("success".to_owned(), JValue::I32(1));
        props.insert("result".to_owned(), result);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidActionResult", "isSuccess", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::I32(i32::from(object_prop_int(&lock(state), handle, "success", 0) != 0))))
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidActionResult", "getResult", "()Lnet/minecraft/world/item/ItemStack;", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(object_prop_get(&lock(state), handle, "result")))
    });
    // EnergyStorage / IEnergyStorage
    for owner in [
        "net/neoforged/neoforge/energy/EnergyStorage",
        "net/neoforged/neoforge/energy/IEnergyStorage",
    ] {
        for (desc, arity) in [("(I)V", 1_usize), ("(II)V", 2), ("(III)V", 3), ("(IIII)V", 4)] {
            reg(loader, state, count, owner, "<init>", desc, move |state, _, args| {
                let handle = recv_handle(args)?;
                let capacity = i32_arg(args, 1)?.max(0);
                let max_receive = if arity >= 2 { i32_arg(args, 2)? } else { capacity };
                let max_extract = if arity >= 3 { i32_arg(args, 3)? } else { capacity };
                let energy = if arity >= 4 { i32_arg(args, 4)? } else { 0 };
                let mut st = lock(state);
                st.energy.insert(handle.0, EnergyData {
                    energy: energy.min(capacity),
                    capacity,
                    max_receive,
                    max_extract,
                    can_receive: true,
                    can_extract: true,
                });
                Ok(None)
            });
        }
        reg(loader, state, count, owner, "receiveEnergy", "(IZ)I", |state, _, args| {
            let handle = recv_handle(args)?;
            let amount = i32_arg(args, 1)?.max(0);
            let simulate = bool_arg(args, 2);
            let mut st = lock(state);
            let data = st.energy.entry(handle.0).or_default();
            let accepted = if data.can_receive { amount.min(data.max_receive.min((data.capacity - data.energy).max(0))).max(0) } else { 0 };
            if !simulate { data.energy += accepted; }
            Ok(Some(JValue::I32(accepted)))
        });
        reg(loader, state, count, owner, "extractEnergy", "(IZ)I", |state, _, args| {
            let handle = recv_handle(args)?;
            let amount = i32_arg(args, 1)?.max(0);
            let simulate = bool_arg(args, 2);
            let mut st = lock(state);
            let data = st.energy.entry(handle.0).or_default();
            let extracted = if data.can_extract { amount.min(data.max_extract).min(data.energy).max(0) } else { 0 };
            if !simulate { data.energy -= extracted; }
            Ok(Some(JValue::I32(extracted)))
        });
        reg(loader, state, count, owner, "getEnergyStored", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::I32(lock(state).energy.get(&handle.0).map_or(0, |e| e.energy))))
        });
        reg(loader, state, count, owner, "getMaxEnergyStored", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::I32(lock(state).energy.get(&handle.0).map_or(0, |e| e.capacity))))
        });
        reg(loader, state, count, owner, "canExtract", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::I32(i32::from(lock(state).energy.get(&handle.0).is_some_and(|e| e.can_extract)))))
        });
        reg(loader, state, count, owner, "canReceive", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::I32(i32::from(lock(state).energy.get(&handle.0).is_some_and(|e| e.can_receive)))))
        });
    }
    reg(loader, state, count, "net/neoforged/neoforge/energy/EnergyStorage", "setEnergy", "(I)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = i32_arg(args, 1)?;
        if let Some(data) = lock(state).energy.get_mut(&handle.0) {
            data.energy = value.clamp(0, data.capacity);
        }
        Ok(None)
    });
    // Capabilities
    for (owner, capability_kind) in [
        ("net/neoforged/neoforge/capabilities/BlockCapability", "block"),
        ("net/neoforged/neoforge/capabilities/ItemCapability", "item"),
    ] {
        reg(loader, state, count, owner, "createSided", "(Lnet/minecraft/resources/ResourceLocation;Ljava/lang/Class;)Lnet/neoforged/neoforge/capabilities/BlockCapability;", move |state, rt, args| {
            let location = args.first().copied().unwrap_or(JValue::Null);
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("location".to_owned(), location);
            props.insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string(capability_kind.to_owned())));
            Ok(Some(JValue::Ref(handle)))
        });
    }
    for owner in [
        "net/neoforged/neoforge/capabilities/RegisterCapabilitiesEvent",
        "net/neoforged/bus/api/Event",
        "net/neoforged/fml/event/config/ModConfigEvent$Loading",
        "net/neoforged/fml/event/config/ModConfigEvent$Reloading",
    ] {
        if owner.ends_with("Loading") || owner.ends_with("Reloading") {
            reg(loader, state, count, owner, "getConfig", "()Lnet/neoforged/fml/config/ModConfig;", |state, _, args| {
                let handle = recv_handle(args)?;
                let existing = object_prop_get(&lock(state), handle, "config");
                if !is_null_value(existing) { return Ok(Some(existing)); }
                Ok(Some(JValue::Null))
            });
        }
    }
    loader.register_static_field_factory("net/neoforged/neoforge/capabilities/Capabilities$ItemHandler", "BLOCK", "Lnet/neoforged/neoforge/capabilities/ItemCapability;", {
        let captured = state.clone();
        Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            lock(&captured).object_props.entry(handle.0).or_default().insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string("item_handler:block".to_owned())));
            JValue::Ref(handle)
        })
    });
    loader.register_static_field_factory("net/neoforged/neoforge/capabilities/Capabilities$FluidHandler", "BLOCK", "Lnet/neoforged/neoforge/capabilities/BlockCapability;", {
        let captured = state.clone();
        Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            lock(&captured).object_props.entry(handle.0).or_default().insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string("fluid_handler:block".to_owned())));
            JValue::Ref(handle)
        })
    });
    loader.register_static_field_factory("net/neoforged/neoforge/capabilities/Capabilities$EnergyStorage", "BLOCK", "Lnet/neoforged/neoforge/capabilities/BlockCapability;", {
        let captured = state.clone();
        Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            lock(&captured).object_props.entry(handle.0).or_default().insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string("energy:block".to_owned())));
            JValue::Ref(handle)
        })
    });
    for (owner, fields) in [
        ("net/neoforged/neoforge/capabilities/Capabilities$ItemHandler", &["ITEM", "ENTITY"][..]),
        ("net/neoforged/neoforge/capabilities/Capabilities$FluidHandler", &["ITEM", "ENTITY"][..]),
        ("net/neoforged/neoforge/capabilities/Capabilities$EnergyStorage", &["ITEM", "ENTITY"][..]),
    ] {
        for field in fields {
            let captured = state.clone();
            let field_owned = (*field).to_owned();
            let owner_kind = owner.rsplit('$').next().unwrap_or("capability").to_owned();
            loader.register_static_field_factory(owner, field, "Lnet/neoforged/neoforge/capabilities/BlockCapability;", Arc::new(move |rt| {
                let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
                lock(&captured).object_props.entry(handle.0).or_default().insert("kind".to_owned(), JValue::Ref(rt.heap.alloc_string(format!("{owner_kind}:{field_owned}"))));
                JValue::Ref(handle)
            }));
        }
    }
    // Network payloads
    reg(loader, state, count, "net/neoforged/neoforge/network/handling/IPayloadContext", "player", "()Lnet/minecraft/world/entity/player/Player;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "player");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let player = rt.heap.alloc_instance(SHIM_CLASS_PLAYER, 0);
        let mut st = lock(state);
        st.object_props.entry(player.0).or_default();
        st.object_props.entry(handle.0).or_default().insert("player".to_owned(), JValue::Ref(player));
        Ok(Some(JValue::Ref(player)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/network/handling/IPayloadContext", "level", "()Lnet/minecraft/world/level/Level;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let level = st.minecraft_objects.get("player_level").copied().unwrap_or_else(|| { let h = rt.heap.alloc_instance(crate::heap::CLASS_LEVEL, 0); st.minecraft_objects.insert("player_level".to_owned(), JValue::Ref(h)); JValue::Ref(h) });
        st.object_props.entry(handle.0).or_default().insert("level".to_owned(), level);
        Ok(Some(level))
    });
    reg_ctx(loader, state, count, "net/neoforged/neoforge/network/handling/IPayloadContext", "enqueueWork", "(Ljava/lang/Runnable;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let runnable = args.get(1).copied().unwrap_or(JValue::Null);
        if let Some(runnable_handle) = runnable.as_ref() {
            if loader.lambda_of(runnable_handle).is_some() {
                invoke_object_method(loader, rt, runnable, "run", "()V", &[])?;
            } else {
                let count = object_prop_int(&lock(state), handle, "work_items", 0) + 1;
                lock(state).object_props.entry(handle.0).or_default().insert("work_items".to_owned(), JValue::I32(count));
            }
        }
        Ok(None)
    });
    // ModConfigSpec$Builder and ModConfigSpec$*Value are pure Java in
    // NeoForge's platform library jar and lift cleanly via PlatformClassIndex.
    // FML / mod loading / events
    for container_owner in [
        "net/neoforged/fml/ModContainer",
        "net/neoforged/fml/javafmlmod/FMLModContainer",
    ] {
        reg(loader, state, count, container_owner, "getEventBus", "()Lnet/neoforged/bus/api/IEventBus;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let existing = object_prop_get(&lock(state), handle, "event_bus");
            if !is_null_value(existing) { return Ok(Some(existing)); }
            let bus = rt.heap.alloc_instance(SHIM_CLASS_EVENT_BUS, 0);
            let mut st = lock(state);
            st.event_bus_listeners.entry(bus.0).or_default();
            st.object_props.entry(handle.0).or_default().insert("event_bus".to_owned(), JValue::Ref(bus));
            Ok(Some(JValue::Ref(bus)))
        });
        for ep_desc in [
            "(Ljava/lang/Class;Lnet/neoforged/fml/IExtensionPoint;)V",
            "(Ljava/lang/Class;Ljava/util/function/Supplier;)V",
        ] {
            reg(loader, state, count, container_owner, "registerExtensionPoint", ep_desc, |_, _, _| {
                Ok(None)
            });
        }
    }
    let config_type = "net/neoforged/fml/config/ModConfig$Type";
    let scopes = ["COMMON", "CLIENT", "SERVER", "STARTUP"];
    for (ordinal, field) in scopes.into_iter().enumerate() {
        let captured = state.clone();
        let field_owned = field.to_owned();
        loader.register_static_field_factory(
            config_type,
            field,
            "Lnet/neoforged/fml/config/ModConfig$Type;",
            Arc::new(move |rt| {
                let handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_CONFIG_TYPE, 0);
                let mut st = lock(&captured);
                st.enums.insert(handle.0, (field_owned.clone(), ordinal as i32));
                st.object_props.entry(handle.0).or_default().insert(
                    "enum_name".to_owned(),
                    JValue::Ref(rt.heap.alloc_string(field_owned.clone())),
                );
                JValue::Ref(handle)
            }),
        );
    }
    reg(loader, state, count, config_type, "ordinal", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let ordinal = lock(state).enums.get(&handle.0).ok_or("unknown config type")?.1;
        Ok(Some(JValue::I32(ordinal)))
    });
    reg_ctx(loader, state, count, config_type, "values", "()[Lnet/neoforged/fml/config/ModConfig$Type;", move |loader, _, rt, _| {
        let values = scopes.map(|name| loader.resolve_static_field_shim(config_type, name, "Lnet/neoforged/fml/config/ModConfig$Type;", rt));
        let values = values.into_iter().collect::<Option<Vec<_>>>().ok_or_else(|| "missing config type".to_owned())?;
        Ok(Some(alloc_object_array(rt, &values)))
    });
    reg(loader, state, count, "net/neoforged/fml/ModContainer", "registerConfig", "(Lnet/neoforged/fml/config/ModConfig$Type;Lnet/neoforged/fml/config/IConfigSpec;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let config_type = args.get(1).copied().unwrap_or(JValue::Null);
        let spec = args.get(2).copied().unwrap_or(JValue::Null);
        let (mod_id, is_server) = {
            let st = lock(state);
            let mod_id = st
                .object_props
                .get(&handle.0)
                .and_then(|props| props.get("mod_id"))
                .copied()
                .and_then(|value| heap_string(rt, value))
                .or_else(|| rt.active_mod_id.clone())
                .unwrap_or_else(|| "mod".to_owned());
            let is_server = config_type
                .as_ref()
                .and_then(|config_handle| st.enums.get(&config_handle.0).map(|(name, _)| name.clone()))
                .as_deref()
                == Some("SERVER");
            (mod_id, is_server)
        };
        if is_server {
            rt.record_server_config(format!("{mod_id}-server.toml"));
        }
        let mut st = lock(state);
        let props = st.object_props.entry(handle.0).or_default();
        props.insert("config_type".to_owned(), config_type);
        props.insert("config_spec".to_owned(), spec);
        Ok(None)
    });
    reg(loader, state, count, "net/neoforged/fml/ModContainer", "registerConfig", "(Lnet/neoforged/fml/config/ModConfig$Type;Lnet/neoforged/fml/config/IConfigSpec;Ljava/lang/String;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let config_type = args.get(1).copied().unwrap_or(JValue::Null);
        let spec = args.get(2).copied().unwrap_or(JValue::Null);
        let file_name = str_arg(rt, args, 3)?;
        let is_server = {
            let st = lock(state);
            config_type
                .as_ref()
                .and_then(|config_handle| st.enums.get(&config_handle.0).map(|(name, _)| name.clone()))
                .as_deref()
                == Some("SERVER")
        };
        if is_server {
            rt.record_server_config(file_name);
        }
        let mut st = lock(state);
        let props = st.object_props.entry(handle.0).or_default();
        props.insert("config_type".to_owned(), config_type);
        props.insert("config_spec".to_owned(), spec);
        Ok(None)
    });
    reg(loader, state, count, "net/neoforged/fml/ModLoadingContext", "get", "()Lnet/neoforged/fml/ModLoadingContext;", |state, rt, _| {
        let mut st = lock(state);
        if let Some(existing) = st.object_props.get(&0).and_then(|p| p.get("mod_loading_context")).copied() {
            return Ok(Some(existing));
        }
        let handle = rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_MOD_CONTEXT, 0);
        st.object_props.entry(0).or_default().insert("mod_loading_context".to_owned(), JValue::Ref(handle));
        st.object_props.entry(handle.0).or_default();
        Ok(Some(JValue::Ref(handle)))
    });
    let dist = "net/neoforged/api/distmarker/Dist";
    for (owner, field, ordinal) in [
        (dist, "CLIENT", 0),
        (dist, "DEDICATED_SERVER", 1),
        ("net/neoforged/fml/loading/FMLEnvironment", "dist", 1),
    ] {
        let captured = state.clone();
        loader.register_static_field_factory(
            owner, field, "Lnet/neoforged/api/distmarker/Dist;",
            Arc::new(move |rt| distribution(&mut lock(&captured), rt, ordinal)),
        );
    }
    for (method, ordinal) in [("isClient", 0), ("isDedicatedServer", 1)] {
        reg(loader, state, count, dist, method, "()Z", move |state, _, args| {
            let handle = recv_handle(args)?;
            let matches = lock(state).distributions[ordinal] == Some(handle);
            Ok(Some(JValue::I32(i32::from(matches))))
        });
    }
    reg(loader, state, count, dist, "ordinal", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let ordinal = lock(state).enums.get(&handle.0).ok_or("missing distribution".to_owned())?.1;
        Ok(Some(JValue::I32(ordinal)))
    });
    reg(loader, state, count, "net/neoforged/fml/loading/FMLLoader", "getDist", "()Lnet/neoforged/api/distmarker/Dist;", |state, rt, _| {
        Ok(Some(distribution(&mut lock(state), rt, 1)))
    });
    reg(loader, state, count, "net/neoforged/fml/loading/FMLLoader", "isProduction", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(1)))
    });
    for owner in ["net/neoforged/fml/config/ModConfig", "net/neoforged/fml/event/config/ModConfigEvent"] {
        reg(loader, state, count, owner, "getType", "()Lnet/neoforged/fml/config/ModConfig$Type;", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(object_prop_get(&lock(state), handle, "config_type")))
        });
    }
    // common NeoForge event/mod event objects
    for owner in [
        "net/neoforged/neoforge/event/entity/player/PlayerInteractEvent$LeftClickBlock",
        "net/neoforged/neoforge/event/entity/player/PlayerInteractEvent$RightClickBlock",
        "net/neoforged/neoforge/event/entity/player/PlayerInteractEvent$RightClickItem",
    ] {
        for (method, desc) in [
            ("getPos", "()Lnet/minecraft/core/BlockPos;"),
            ("getFace", "()Lnet/minecraft/core/Direction;"),
            ("getLevel", "()Lnet/minecraft/world/level/Level;"),
            ("getEntity", "()Lnet/minecraft/world/entity/player/Player;"),
            ("getItemStack", "()Lnet/minecraft/world/item/ItemStack;"),
            ("getHand", "()Lnet/minecraft/world/InteractionHand;"),
            ("getUseBlock", "()Lnet/minecraft/world/InteractionResult;"),
            ("getUseItem", "()Lnet/minecraft/world/InteractionResult;"),
            ("setCanceled", "(Z)V"),
        ] {
            reg(loader, state, count, owner, method, desc, move |state, rt, args| {
                let handle = recv_handle(args)?;
                if method == "setCanceled" {
                    let canceled = bool_arg(args, 1);
                    lock(state).object_props.entry(handle.0).or_default().insert("canceled".to_owned(), JValue::I32(i32::from(canceled)));
                    return Ok(None);
                }
                let existing = object_prop_get(&lock(state), handle, "event_data");
                let map = existing.as_ref().and_then(|h| lock(state).maps.get(&h.0).cloned()).unwrap_or_default();
                if let Some(value) = map.get(method).copied() {
                    return Ok(Some(value));
                }
                match method {
                    "getLevel" => {
                        let mut st = lock(state);
                        let level = st.minecraft_objects.get("player_level").copied().unwrap_or_else(|| { let h = rt.heap.alloc_instance(crate::heap::CLASS_LEVEL, 0); st.minecraft_objects.insert("player_level".to_owned(), JValue::Ref(h)); JValue::Ref(h) });
                        Ok(Some(level))
                    }
                    "getEntity" => {
                        let player = rt.heap.alloc_instance(SHIM_CLASS_PLAYER, 0);
                        lock(state).object_props.entry(player.0).or_default();
                        Ok(Some(JValue::Ref(player)))
                    }
                    "getItemStack" => {
                        let mut st = lock(state);
                        Ok(Some(empty_item_stack(rt, &mut st)))
                    }
                    _ => Ok(Some(JValue::Null)),
                }
            });
        }
        reg(loader, state, count, owner, "isCanceled", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::I32(i32::from(object_prop_int(&lock(state), handle, "canceled", 0) != 0))))
        });
    }

    // ---- Pack #4: key static fields for NeoForge/MC enums & fluid stacks ----
    loader.register_static_field_factory(
        "net/neoforged/neoforge/fluids/FluidStack",
        "EMPTY",
        "Lnet/neoforged/neoforge/fluids/FluidStack;",
        Arc::new({
            let captured = state.clone();
            move |rt| {
                let handle = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
                lock(&captured).fluid_stacks.insert(handle.0, (JValue::Null, 0));
                JValue::Ref(handle)
            }
        }),
    );
    for (owner, field, name) in [
        ("net/neoforged/neoforge/fluids/capability/IFluidHandler$FluidAction", "EXECUTE", "EXECUTE"),
        ("net/neoforged/neoforge/fluids/capability/IFluidHandler$FluidAction", "SIMULATE", "SIMULATE"),
        ("net/minecraft/world/InteractionHand", "MAIN_HAND", "MAIN_HAND"),
        ("net/minecraft/world/InteractionHand", "OFF_HAND", "OFF_HAND"),
        ("net/minecraft/world/InteractionResult", "SUCCESS", "SUCCESS"),
        ("net/minecraft/world/InteractionResult", "CONSUME", "CONSUME"),
        ("net/minecraft/world/InteractionResult", "PASS", "PASS"),
        ("net/minecraft/world/InteractionResult", "FAIL", "FAIL"),
        ("net/minecraft/world/item/Rarity", "COMMON", "COMMON"),
        ("net/minecraft/world/item/Rarity", "UNCOMMON", "UNCOMMON"),
        ("net/minecraft/world/item/Rarity", "RARE", "RARE"),
        ("net/minecraft/world/item/Rarity", "EPIC", "EPIC"),
        ("net/minecraft/world/level/material/PushReaction", "NORMAL", "NORMAL"),
        ("net/minecraft/world/level/material/PushReaction", "DESTROY", "DESTROY"),
        ("net/minecraft/world/level/material/PushReaction", "BLOCK", "BLOCK"),
        ("net/minecraft/world/level/material/PushReaction", "IGNORE", "IGNORE"),
        ("net/minecraft/world/level/material/PushReaction", "PUSH_ONLY", "PUSH_ONLY"),
    ] {
        let captured = state.clone();
        let name_owned = name.to_owned();
        loader.register_static_field_factory(owner, field, "Ljava/lang/Object;", Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            let mut st = lock(&captured);
            st.enums.insert(handle.0, (name_owned.clone(), 0));
            st.object_props.entry(handle.0).or_default().insert("enum_name".to_owned(), JValue::Ref(rt.heap.alloc_string(name_owned.clone())));
            JValue::Ref(handle)
        }));
    }
    loader.register_static_field_factory(
        "net/minecraft/nbt/EndTag",
        "INSTANCE",
        "Lnet/minecraft/nbt/EndTag;",
        Arc::new({
            let captured = state.clone();
            move |rt| {
                let mut st = lock(&captured);
                alloc_nbt_tag(rt, &mut st, NbtTag::End)
            }
        }),
    );
    for fluid_name in ["WATER", "LAVA", "EMPTY", "FLOWING_WATER", "FLOWING_LAVA"] {
        let captured = state.clone();
        let name_owned = fluid_name.to_owned();
        loader.register_static_field_factory("net/minecraft/world/level/material/Fluids", fluid_name, "Lnet/minecraft/world/level/material/Fluid;", Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(SHIM_CLASS_FLUID, 0);
            lock(&captured).object_props.entry(handle.0).or_default().insert("fluid_name".to_owned(), JValue::Ref(rt.heap.alloc_string(name_owned.clone())));
            JValue::Ref(handle)
        }));
    }

    // JsonOps uses the executable DFU provider, including its compression flag.
    {
        let (owner, field) = ("net/minecraft/nbt/NbtOps", "INSTANCE");
        let captured = state.clone();
        loader.register_static_field_factory(owner, field, "Lcom/mojang/serialization/DynamicOps;", Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(SHIM_CLASS_DYNAMIC_OPS, 0);
            lock(&captured).object_props.entry(handle.0).or_default();
            JValue::Ref(handle)
        }));
    }

    // ---- Pack #4 residual coverage: close remaining allowed gaps ----
    // Reflection
    reg_ctx(loader, state, count, "java/lang/Class", "cast", "(Ljava/lang/Object;)Ljava/lang/Object;", |_, _, _, args| Ok(args.get(1).copied()));
    reg_ctx(loader, state, count, "java/lang/Class", "getEnumConstants", "()[Ljava/lang/Object;", |loader, _, rt, args| {
        let mirror = recv_handle(args)?;
        let owner = loader.class_name_of_object(mirror).ok_or_else(|| "invalid Class receiver".to_owned())?.to_owned();
        if !loader.ensure_class_loaded(&owner) || !loader.is_enum(&owner) {
            return Ok(Some(JValue::Null));
        }
        loader.invoke_static(&owner, "values", &format!("()[L{owner};"), &[], rt)
    });
    for owner in ["java/lang/Class", "java/lang/reflect/Field"] {
        for method in ["getAnnotation", "getDeclaredAnnotation", "isAnnotationPresent"] {
            let present = method == "isAnnotationPresent";
            let desc = if present { "(Ljava/lang/Class;)Z" } else { "(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;" };
            reg_ctx(loader, state, count, owner, method, desc, move |loader, _, rt, args| {
                let receiver = recv_handle(args)?;
                let class = recv_handle(&args[1..]).map_err(|_| loader.implicit_exception("java/lang/NullPointerException", rt))?;
                let annotation = loader.class_name_of_object(class).ok_or_else(|| "annotation type is not a class".to_owned())?.to_owned();
                let (target, field) = if owner == "java/lang/reflect/Field" {
                    let (target, name) = reflected_fields::identity(loader, rt, receiver)?;
                    (target, Some(name))
                } else {
                    (loader.class_name_of_object(receiver).ok_or_else(|| "invalid Class receiver".to_owned())?.to_owned(), None)
                };
                let value = loader.reflected_annotation(&target, field.as_deref(), &annotation, method != "getDeclaredAnnotation", rt)?;
                Ok(Some(if present { JValue::I32(i32::from(!is_null_value(value))) } else { value }))
            });
        }
    }
    {
        let owner = "java/lang/reflect/Field";
        reg(loader, state, count, owner, "setAccessible", "(Z)V", |state, _, args| {
            set_object_prop(&mut lock(state), recv_handle(args)?, "accessible", JValue::I32(i32::from(bool_arg(args, 1))));
            Ok(None)
        });
    }
    reg(loader, state, count, "net/minecraft/network/chat/Component", "getVisualOrderText", "()Lnet/minecraft/util/FormattedCharSequence;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = lock(state).components.get(&handle.0).cloned().unwrap_or_default();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, state, count, "net/minecraft/network/chat/MutableComponent", "getVisualOrderText", "()Lnet/minecraft/util/FormattedCharSequence;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = lock(state).components.get(&handle.0).cloned().unwrap_or_default();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    // EquipmentSlot / InteractionHand enum values via shared static enums
    for (owner, names) in [
        ("net/minecraft/world/entity/EquipmentSlot", &["MAINHAND", "OFFHAND", "FEET", "LEGS", "CHEST", "HEAD", "BODY"][..]),
        ("net/minecraft/world/InteractionHand", &["MAIN_HAND", "OFF_HAND"][..]),
    ] {
        for field in names {
            let captured = state.clone();
            let field_owned = (*field).to_owned();
            loader.register_static_field_factory(owner, field, "Ljava/lang/Object;", Arc::new(move |rt| {
                let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
                lock(&captured).enums.insert(handle.0, (field_owned.clone(), 0));
                JValue::Ref(handle)
            }));
        }
        let count_len = names.len() as i32;
        reg(loader, state, count, owner, "values", &format!("()[L{owner};"), move |state, rt, _| {
            let handles: Vec<JValue> = (0..count_len).map(|_| JValue::Ref(alloc_bare_object(rt, state, ClassId::OBJECT))).collect();
            Ok(Some(alloc_object_array(rt, &handles)))
        });
    }
    reg(loader, state, count, "net/minecraft/world/entity/Entity", "getXRot", "()F", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::F64(lock(state).object_props.get(&handle.0).and_then(|p| p.get("x_rot")).and_then(|v| v.as_f64()).unwrap_or(0.0))))
    });
    for field in ["NONE", "THIRD_PERSON_LEFT_HAND", "THIRD_PERSON_RIGHT_HAND", "FIRST_PERSON_LEFT_HAND", "FIRST_PERSON_RIGHT_HAND", "HEAD", "GUI", "GROUND", "FIXED"] {
        let captured = state.clone();
        let field_owned = field.to_owned();
        loader.register_static_field_factory("net/minecraft/world/item/ItemDisplayContext", field, "Lnet/minecraft/world/item/ItemDisplayContext;", Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            lock(&captured).enums.insert(handle.0, (field_owned.clone(), 0));
            JValue::Ref(handle)
        }));
    }
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getDescriptionId", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let item = lock(state).item_ids.get(&handle.0).copied().unwrap_or(JValue::Null);
        let id = item.as_ref().and_then(|h| lock(state).data_components.get(&h.0).cloned()).unwrap_or_else(|| "item".to_owned());
        Ok(Some(JValue::Ref(rt.heap.alloc_string(format!("item.{id}")))))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getTooltipLines", "(Lnet/minecraft/world/item/Item$TooltipContext;Lnet/minecraft/world/entity/player/Player;Lnet/minecraft/world/item/TooltipFlag;)Ljava/util/List;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let list = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        let name = {
            let st = lock(state);
            st.item_ids.get(&handle.0).and_then(|item| item.as_ref()).and_then(|h| st.data_components.get(&h.0).cloned()).unwrap_or_else(|| "item".to_owned())
        };
        let mut st = lock(state);
        let component = alloc_component(rt, name, &mut st);
        st.lists.insert(list.0, vec![component]);
        Ok(Some(JValue::Ref(list)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "isDamageableItem", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let item = lock(state).item_ids.get(&handle.0).copied().unwrap_or(JValue::Null);
        let damage = {
            let st = lock(state);
            item.as_ref().and_then(|h| st.object_props.get(&h.0)).and_then(|p| p.get("max_damage")).and_then(|v| v.as_i32()).unwrap_or(0)
        };
        Ok(Some(JValue::I32(i32::from(damage > 0))))
    });
    // Level / server / player residuals
    reg(loader, state, count, "net/minecraft/world/level/Level", "getRecipeManager", "()Lnet/minecraft/world/item/crafting/RecipeManager;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "recipe_manager");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        lock(state).object_props.entry(out.0).or_default();
        set_object_prop(&mut lock(state), handle, "recipe_manager", JValue::Ref(out));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "isOutsideBuildHeight", "(Lnet/minecraft/core/BlockPos;)Z", |state, rt, args| {
        let pos = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "isOutsideBuildHeight pos missing".to_owned())?;
        let y = { let st = lock(state); pos_of(rt, &st, pos).map(|c| c.1).unwrap_or(0) };
        Ok(Some(JValue::I32(i32::from(!(-64..320).contains(&y)))))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "updateNeighborsAt", "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/Block;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let count = st.object_props.entry(handle.0).or_default().get("neighbor_updates").and_then(|v| v.as_i32()).unwrap_or(0) + 1;
        st.object_props.entry(handle.0).or_default().insert("neighbor_updates".to_owned(), JValue::I32(count));
        let _ = (rt, args);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "updateNeighbourForOutputSignal", "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/Block;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let count = st.object_props.entry(handle.0).or_default().get("output_signal_updates").and_then(|v| v.as_i32()).unwrap_or(0) + 1;
        st.object_props.entry(handle.0).or_default().insert("output_signal_updates".to_owned(), JValue::I32(count));
        let _ = (rt, args);
        Ok(None)
    });
    for (method, desc) in [
        ("getOptionalParameter", "(Lnet/minecraft/world/level/storage/loot/parameters/LootContextParam;)Ljava/lang/Object;"),
        ("withLuck", "(F)Lnet/minecraft/world/level/storage/loot/LootParams$Builder;"),
        ("withParameter", "(Lnet/minecraft/world/level/storage/loot/parameters/LootContextParam;Ljava/lang/Object;)Lnet/minecraft/world/level/storage/loot/LootParams$Builder;"),
        ("create", "(Lnet/minecraft/world/level/storage/loot/parameters/LootContextParamSet;)Lnet/minecraft/world/level/storage/loot/LootParams;"),
    ] {
        // LootParams$Builder implemented below with both constructors
        let _ = (method, desc);
    }
    // Player / entities
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "distanceToSqr", "(DDD)D", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let x = entity_coord(&st, handle, "x");
        let y = entity_coord(&st, handle, "y");
        let z = entity_coord(&st, handle, "z");
        let (tx, ty, tz) = (f64_arg(args, 1)?, f64_arg(args, 2)?, f64_arg(args, 3)?);
        Ok(Some(JValue::F64((x - tx).powi(2) + (y - ty).powi(2) + (z - tz).powi(2))))
    });
    reg(loader, state, count, "net/minecraft/server/level/ServerPlayer", "distanceToSqr", "(DDD)D", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let x = entity_coord(&st, handle, "x");
        let y = entity_coord(&st, handle, "y");
        let z = entity_coord(&st, handle, "z");
        let (tx, ty, tz) = (f64_arg(args, 1)?, f64_arg(args, 2)?, f64_arg(args, 3)?);
        Ok(Some(JValue::F64((x - tx).powi(2) + (y - ty).powi(2) + (z - tz).powi(2))))
    });
    for owner in [
        "net/minecraft/world/entity/player/Player",
        "net/minecraft/server/level/ServerPlayer",
    ] {
        reg(loader, state, count, owner, "isCreative", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let creative = player_flag(&lock(state), handle, "creative");
            Ok(Some(JValue::I32(i32::from(creative))))
        });
        reg(loader, state, count, owner, "isSpectator", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let spectator = player_flag(&lock(state), handle, "spectator");
            Ok(Some(JValue::I32(i32::from(spectator))))
        });
    }
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "drop", "(Lnet/minecraft/world/item/ItemStack;Z)Lnet/minecraft/world/entity/item/ItemEntity;", |state, rt, args| {
        let player_level = args.first().and_then(|value| value.as_ref()).and_then(|handle| {
            let existing = object_prop_get(&lock(state), handle, "level");
            if is_null_value(existing) { None } else { Some(existing) }
        });
        let stack = args.get(1).copied().unwrap_or(JValue::Null);
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        let props = st.object_props.entry(out.0).or_default();
        props.insert("item".to_owned(), stack);
        if let Some(level) = player_level {
            props.insert("level".to_owned(), level);
        }
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getCapability", "(Lnet/neoforged/neoforge/capabilities/EntityCapability;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let cap = args.get(1).copied().unwrap_or(JValue::Null);
        let out = alloc_bare_object(rt, state, ClassId::OBJECT);
        let mut st = lock(state);
        let props = st.object_props.entry(out.0).or_default();
        props.insert("capability".to_owned(), cap);
        props.insert("player".to_owned(), JValue::Ref(handle));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getHandSlots", "()Ljava/lang/Iterable;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let main = object_prop_get(&lock(state), handle, "hand:MAIN_HAND");
        let off = object_prop_get(&lock(state), handle, "hand:OFF_HAND");
        let mut st = lock(state);
        let main = if is_null_value(main) { empty_item_stack(rt, &mut st) } else { main };
        let off = if is_null_value(off) { empty_item_stack(rt, &mut st) } else { off };
        Ok(Some(alloc_immutable_list(rt, &mut st, vec![main, off])))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getItemBySlot", "(Lnet/minecraft/world/entity/EquipmentSlot;)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let slot = args.get(1).and_then(|v| v.as_ref()).map(|h| lock(state).enums.get(&h.0).map(|e| e.0.clone()).unwrap_or_default()).unwrap_or_default();
        let key = format!("equip:{slot}");
        let stack = object_prop_get(&lock(state), handle, &key);
        if !is_null_value(stack) { return Ok(Some(stack)); }
        let mut st = lock(state);
        Ok(Some(empty_item_stack(rt, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "getServer", "()Lnet/minecraft/server/MinecraftServer;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "server");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        lock(state).object_props.entry(out.0).or_default();
        set_object_prop(&mut lock(state), handle, "server", JValue::Ref(out));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "isCrouching", "()Z", |_, _, _| Ok(Some(JValue::I32(0))));
    reg(loader, state, count, "net/minecraft/world/entity/player/Player", "playSound", "(Lnet/minecraft/sounds/SoundEvent;FF)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let sound = args.first().copied().unwrap_or(JValue::Null);
        lock(state).object_props.entry(handle.0).or_default().insert("last_sound".to_owned(), sound);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/entity/LivingEntity", "getOffhandItem", "()Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let stack = object_prop_get(&lock(state), handle, "hand:OFF_HAND");
        if !is_null_value(stack) { return Ok(Some(stack)); }
        let mut st = lock(state);
        Ok(Some(empty_item_stack(rt, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/item/ItemEntity", "<init>", "(Lnet/minecraft/world/level/Level;DDDLnet/minecraft/world/item/ItemStack;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let level = args.get(1).copied().unwrap_or(JValue::Null);
        let x = f64_arg(args, 2)?;
        let y = f64_arg(args, 3)?;
        let z = f64_arg(args, 4)?;
        let item = args.get(5).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let props = st.object_props.entry(handle.0).or_default();
        props.insert("level".to_owned(), level);
        props.insert("x".to_owned(), JValue::F64(x));
        props.insert("y".to_owned(), JValue::F64(y));
        props.insert("z".to_owned(), JValue::F64(z));
        props.insert("item".to_owned(), item);
        props.insert("pickup_delay".to_owned(), JValue::I32(0));
        drop(st);
        mirror_field(rt, handle, 0, level);
        mirror_field(rt, handle, 1, JValue::F64(x));
        mirror_field(rt, handle, 2, JValue::F64(y));
        mirror_field(rt, handle, 3, JValue::F64(z));
        mirror_field(rt, handle, 4, item);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/entity/item/ItemEntity", "getItem", "()Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let stack = object_prop_get(&lock(state), handle, "item");
        if !is_null_value(stack) { return Ok(Some(stack)); }
        let mut st = lock(state);
        Ok(Some(empty_item_stack(rt, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/item/ItemEntity", "setDefaultPickUpDelay", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).object_props.entry(handle.0).or_default().insert("pickup_delay".to_owned(), JValue::I32(10));
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/entity/item/ItemEntity", "getPickUpDelay", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::I32(object_prop_int(&lock(state), handle, "pickup_delay", 0))))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Inventory", "add", "(Lnet/minecraft/world/item/ItemStack;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let stack = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let items = st.containers.entry(handle.0).or_default();
        items.push(stack);
        Ok(Some(JValue::I32(1)))
    });
    // Server infrastructure
    reg(loader, state, count, "net/minecraft/server/level/ServerLevel", "getDataStorage", "()Lnet/minecraft/world/level/storage/DimensionDataStorage;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "data_storage");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        lock(state).object_props.entry(out.0).or_default();
        set_object_prop(&mut lock(state), handle, "data_storage", JValue::Ref(out));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/server/level/ServerLevel", "getPlayers", "(Ljava/util/function/Predicate;)Ljava/util/List;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let predicate = args.get(1).copied().unwrap_or(JValue::Null);
        let existing = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
        let mut st = lock(state);
        let list = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        st.lists.insert(list.0, existing);
        let _ = predicate;
        Ok(Some(JValue::Ref(list)))
    });
    reg(loader, state, count, "net/minecraft/server/level/ServerLevel", "getServer", "()Lnet/minecraft/server/MinecraftServer;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "server");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        lock(state).object_props.entry(out.0).or_default();
        set_object_prop(&mut lock(state), handle, "server", JValue::Ref(out));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/server/level/ServerLevel", "registryAccess", "()Lnet/minecraft/core/RegistryAccess;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "registry_access");
        if !is_null_value(existing) {
            return Ok(Some(existing));
        }
        let mut st = lock(state);
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        st.object_props.entry(out.0).or_default().insert("level".to_owned(), JValue::Ref(handle));
        set_object_prop(&mut st, handle, "registry_access", JValue::Ref(out));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/server/level/ServerPlayer", "getUUID", "()Ljava/util/UUID;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "uuid");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let mut st = lock(state);
        let (msb, lsb) = next_uuid_bits(&mut st);
        let uuid = alloc_uuid(rt, &mut st, msb, lsb);
        st.object_props.entry(handle.0).or_default().insert("uuid".to_owned(), uuid);
        Ok(Some(uuid))
    });
    reg(loader, state, count, "net/minecraft/server/level/ServerPlayer", "openMenu", "(Lnet/minecraft/world/MenuProvider;Ljava/util/function/Consumer;)Ljava/util/OptionalInt;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let provider = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        st.object_props.entry(handle.0).or_default().insert("open_menu".to_owned(), provider);
        let id = st.object_props.get(&handle.0).and_then(|p| p.get("menu_id")).and_then(|v| v.as_i32()).unwrap_or(0) + 1;
        st.object_props.entry(handle.0).or_default().insert("menu_id".to_owned(), JValue::I32(id));
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let props = st.object_props.entry(out.0).or_default();
        props.insert("present".to_owned(), JValue::I32(1));
        props.insert("value".to_owned(), JValue::I32(id));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/server/level/ServerPlayer", "registryAccess", "()Lnet/minecraft/core/RegistryAccess;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        lock(state).object_props.entry(out.0).or_default().insert("player".to_owned(), JValue::Ref(handle));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/server/level/ServerPlayer", "serverLevel", "()Lnet/minecraft/server/level/ServerLevel;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "server_level");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let out = rt.heap.alloc_instance(crate::heap::CLASS_LEVEL, 0);
        lock(state).object_props.entry(out.0).or_default();
        set_object_prop(&mut lock(state), handle, "server_level", JValue::Ref(out));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/server/MinecraftServer", "getLevel", "(Lnet/minecraft/resources/ResourceKey;)Lnet/minecraft/server/level/ServerLevel;", |state, rt, args| {
        let key = args.get(1).copied().unwrap_or(JValue::Null);
        let out = rt.heap.alloc_instance(crate::heap::CLASS_LEVEL, 0);
        lock(state).object_props.entry(out.0).or_default().insert("dimension".to_owned(), key);
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/server/MinecraftServer", "getWorldPath", "(Lnet/minecraft/world/level/storage/LevelResource;)Ljava/nio/file/Path;", |state, rt, args| {
        let resource = args.get(1).and_then(|v| v.as_ref()).and_then(|h| lock(state).properties.get(&h.0).cloned()).unwrap_or_else(|| "world".to_owned());
        let path = rt.heap.alloc_instance(SHIM_CLASS_PATH, 0);
        lock(state).files.insert(path.0, format!("world:{resource}"));
        Ok(Some(JValue::Ref(path)))
    });
    reg(loader, state, count, "net/minecraft/server/MinecraftServer", "registryAccess", "()Lnet/minecraft/core/RegistryAccess$Frozen;", |state, rt, _| {
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        lock(state).object_props.entry(out.0).or_default();
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/minecraft/server/MinecraftServer", "reloadableRegistries", "()Lnet/minecraft/server/ReloadableServerRegistries$Holder;", |state, rt, _| {
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        lock(state).object_props.entry(out.0).or_default();
        Ok(Some(JValue::Ref(out)))
    });
    // Fluid tank templates + fluid stack residuals
    for owner in [
        "net/neoforged/neoforge/fluids/capability/templates/FluidTank",
        "net/neoforged/neoforge/fluids/FluidTank",
    ] {
        reg(loader, state, count, owner, "<init>", "(I)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let capacity = i32_arg(args, 1)?.max(0);
            let fluid_handle = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
            let mut st = lock(state);
            st.fluid_stacks.insert(fluid_handle.0, (JValue::Null, 0));
            st.fluid_handlers.insert(handle.0, vec![(JValue::Ref(fluid_handle), 0, capacity)]);
            Ok(None)
        });
        reg(loader, state, count, owner, "<init>", "(ILjava/util/function/Predicate;)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let capacity = i32_arg(args, 1)?.max(0);
            let predicate = args.get(2).copied().unwrap_or(JValue::Null);
            let fluid_handle = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
            let mut st = lock(state);
            st.fluid_stacks.insert(fluid_handle.0, (JValue::Null, 0));
            st.fluid_handlers.insert(handle.0, vec![(JValue::Ref(fluid_handle), 0, capacity)]);
            st.object_props.entry(handle.0).or_default().insert("validator".to_owned(), predicate);
            Ok(None)
        });
        reg(loader, state, count, owner, "getCapacity", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::I32(lock(state).fluid_handlers.get(&handle.0).and_then(|t| t.first()).map_or(0, |t| t.2))))
        });
        reg(loader, state, count, owner, "getFluid", "()Lnet/neoforged/neoforge/fluids/FluidStack;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let tank = lock(state).fluid_handlers.get(&handle.0).and_then(|t| t.first()).cloned();
            let (fluid_handle, amount) = tank.map_or((None, 0), |(fh, amount, _)| (fh.as_ref(), amount));
            let fluid = fluid_handle.and_then(|h| lock(state).fluid_stacks.get(&h.0).map(|fs| fs.0)).unwrap_or(JValue::Null);
            let out = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
            lock(state).fluid_stacks.insert(out.0, (fluid, amount));
            Ok(Some(JValue::Ref(out)))
        });
        reg(loader, state, count, owner, "getFluidAmount", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::I32(lock(state).fluid_handlers.get(&handle.0).and_then(|t| t.first()).map_or(0, |t| t.1))))
        });
        reg_ctx(loader, state, count, owner, "fill", "(Lnet/neoforged/neoforge/fluids/FluidStack;Lnet/neoforged/neoforge/fluids/capability/IFluidHandler$FluidAction;)I", |_, state, _rt, args| {
            let handle = recv_handle(args)?;
            let incoming_fluid = args.get(1).and_then(|v| v.as_ref()).and_then(|h| lock(state).fluid_stacks.get(&h.0).map(|fs| fs.0)).unwrap_or(JValue::Null);
            let incoming_amount = args.get(1).and_then(|v| v.as_ref()).and_then(|h| lock(state).fluid_stacks.get(&h.0).map(|fs| fs.1)).unwrap_or(0);
            let simulate = action_name(state, args.get(2).and_then(|v| v.as_ref())).contains("SIMULATE");
            let mut st = lock(state);
            let (capacity, current, tank_fluid) = {
                let tanks = st.fluid_handlers.entry(handle.0).or_default();
                let first = tanks.first().cloned();
                first.map_or((0, 0, None), |(fh, amount, cap)| (cap, amount, fh.as_ref()))
            };
            let accepted = incoming_amount.max(0).min((capacity - current).max(0));
            if !simulate && accepted > 0 {
                if let Some(tanks) = st.fluid_handlers.get_mut(&handle.0)
                    && let Some(tank) = tanks.first_mut() {
                        tank.1 += accepted;
                    }
                if let Some(h) = tank_fluid
                    && let Some(fs) = st.fluid_stacks.get_mut(&h.0) { fs.0 = incoming_fluid; fs.1 = current + accepted; }
            }
            Ok(Some(JValue::I32(accepted)))
        });
        for drain_desc in [
            "(ILnet/neoforged/neoforge/fluids/capability/IFluidHandler$FluidAction;)Lnet/neoforged/neoforge/fluids/FluidStack;",
            "(Lnet/neoforged/neoforge/fluids/FluidStack;Lnet/neoforged/neoforge/fluids/capability/IFluidHandler$FluidAction;)Lnet/neoforged/neoforge/fluids/FluidStack;",
        ] {
            reg_ctx(loader, state, count, owner, "drain", drain_desc, |_, state, rt, args| {
                let handle = recv_handle(args)?;
                let requested = if drain_desc.starts_with("(I") {
                    i32_arg(args, 1)?.max(0)
                } else {
                    args.get(1).and_then(|v| v.as_ref()).and_then(|h| lock(state).fluid_stacks.get(&h.0).map(|fs| fs.1)).unwrap_or(0)
                };
                let simulate = action_name(state, args.get(2).and_then(|v| v.as_ref())).contains("SIMULATE");
                let mut st = lock(state);
                let mut drained = (JValue::Null, 0);
                let tank_info = {
                    let tanks = st.fluid_handlers.entry(handle.0).or_default();
                    tanks.first().cloned()
                };
                if let Some((fh, amount, _)) = tank_info {
                    let take = requested.min(amount);
                    let fluid = fh.as_ref().and_then(|h| st.fluid_stacks.get(&h.0).map(|fs| fs.0)).unwrap_or(JValue::Null);
                    if !simulate {
                        if let Some(tanks) = st.fluid_handlers.get_mut(&handle.0)
                            && let Some(tank) = tanks.first_mut() {
                                tank.1 -= take;
                            }
                        if let Some(h) = fh.as_ref()
                            && let Some(fs) = st.fluid_stacks.get_mut(&h.0) { fs.1 = amount - take; }
                    }
                    drained = (fluid, take);
                }
                let out = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
                st.fluid_stacks.insert(out.0, drained);
                Ok(Some(JValue::Ref(out)))
            });
        }
        for (method, desc) in [
            ("getFluidInTank", "(I)Lnet/neoforged/neoforge/fluids/FluidStack;"),
            ("getTankCapacity", "(I)I"),
        ] {
            reg(loader, state, count, owner, method, desc, move |state, rt, args| {
                let handle = recv_handle(args)?;
                let index = i32_arg(args, 1)?.max(0) as usize;
                let tank = lock(state).fluid_handlers.get(&handle.0).and_then(|t| t.get(index)).cloned();
                if method == "getTankCapacity" {
                    return Ok(Some(JValue::I32(tank.map_or(0, |t| t.2))));
                }
                let (fluid_handle, amount) = tank.map_or((None, 0), |(fh, amount, _)| (fh.as_ref(), amount));
                let fluid = fluid_handle.and_then(|h| lock(state).fluid_stacks.get(&h.0).map(|fs| fs.0)).unwrap_or(JValue::Null);
                let out = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
                lock(state).fluid_stacks.insert(out.0, (fluid, amount));
                Ok(Some(JValue::Ref(out)))
            });
        }
    }
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "applyComponents", "(Lnet/minecraft/core/component/DataComponentPatch;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let patch = args.get(1).copied().unwrap_or(JValue::Null);
        lock(state).object_props.entry(handle.0).or_default().insert("components_patch".to_owned(), patch);
        Ok(None)
    });
    reg(loader, state, count, "net/neoforged/neoforge/fluids/FluidStack", "copyWithAmount", "(I)Lnet/neoforged/neoforge/fluids/FluidStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let fluid = lock(state).fluid_stacks.get(&handle.0).map_or(JValue::Null, |fs| fs.0);
        let amount = i32_arg(args, 1)?.max(0);
        let out = rt.heap.alloc_instance(SHIM_CLASS_FLUID_STACK, 0);
        lock(state).fluid_stacks.insert(out.0, (fluid, amount));
        Ok(Some(JValue::Ref(out)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/network/handling/IPayloadContext", "flow", "()Lnet/minecraft/network/protocol/PacketFlow;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "flow");
        if !is_null_value(existing) { return Ok(Some(existing)); }
        let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        lock(state).enums.insert(out.0, ("CLIENTBOUND".to_owned(), 0));
        set_object_prop(&mut lock(state), handle, "flow", JValue::Ref(out));
        Ok(Some(JValue::Ref(out)))
    });
    for (owner, method, desc) in [
        ("net/neoforged/neoforge/network/event/RegisterPayloadHandlersEvent", "registrar", "(Ljava/lang/String;)Lnet/neoforged/neoforge/network/registration/PayloadRegistrar;"),
        ("net/neoforged/neoforge/network/registration/PayloadRegistrar", "versioned", "(Ljava/lang/String;)Lnet/neoforged/neoforge/network/registration/PayloadRegistrar;"),
        ("net/neoforged/neoforge/network/registration/PayloadRegistrar", "playToClient", "(Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload$Type;Lnet/minecraft/network/codec/StreamCodec;Lnet/neoforged/neoforge/network/handling/IPayloadHandler;)Lnet/neoforged/neoforge/network/registration/PayloadRegistrar;"),
        ("net/neoforged/neoforge/network/registration/PayloadRegistrar", "playToServer", "(Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload$Type;Lnet/minecraft/network/codec/StreamCodec;Lnet/neoforged/neoforge/network/handling/IPayloadHandler;)Lnet/neoforged/neoforge/network/registration/PayloadRegistrar;"),
    ] {
        let method_owned = method.to_owned();
        reg(loader, state, count, owner, method, desc, move |state, rt, args| {
            if method_owned == "registrar" {
                let handle = recv_handle(args)?;
                let version = str_arg(rt, args, 1)?;
                let registrar = rt.heap.alloc_instance(ClassId::OBJECT, 0);
                let mut st = lock(state);
                st.object_props.entry(registrar.0).or_default().insert("version".to_owned(), JValue::Ref(rt.heap.alloc_string(version)));
                st.object_props.entry(handle.0).or_default().insert("registrar".to_owned(), JValue::Ref(registrar));
                return Ok(Some(JValue::Ref(registrar)));
            }
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            if method_owned == "versioned" {
                props.insert("version".to_owned(), args.get(1).copied().unwrap_or(JValue::Null));
            } else {
                props.insert("payload_type".to_owned(), args.get(1).copied().unwrap_or(JValue::Null));
                props.insert("codec".to_owned(), args.get(2).copied().unwrap_or(JValue::Null));
                props.insert("handler".to_owned(), args.get(3).copied().unwrap_or(JValue::Null));
            }
            Ok(Some(JValue::Ref(handle)))
        });
    }
    for (owner, method, desc) in [
        ("net/neoforged/neoforge/event/entity/living/LivingDeathEvent", "getEntity", "()Lnet/minecraft/world/entity/LivingEntity;"),
        ("net/neoforged/neoforge/event/entity/living/LivingDropsEvent", "getEntity", "()Lnet/minecraft/world/entity/LivingEntity;"),
        ("net/neoforged/neoforge/event/entity/living/LivingDropsEvent", "getDrops", "()Ljava/util/Collection;"),
        ("net/neoforged/neoforge/event/entity/living/LivingDropsEvent", "getSource", "()Lnet/minecraft/world/damagesource/DamageSource;"),
        ("net/neoforged/neoforge/event/entity/player/ItemTooltipEvent", "getItemStack", "()Lnet/minecraft/world/item/ItemStack;"),
        ("net/neoforged/neoforge/event/entity/player/ItemTooltipEvent", "getToolTip", "()Ljava/util/List;"),
        ("net/neoforged/neoforge/event/entity/player/PlayerInteractEvent$LeftClickBlock", "getSide", "()Lnet/neoforged/fml/LogicalSide;"),
        ("net/neoforged/neoforge/event/entity/player/PlayerInteractEvent$RightClickBlock", "getHitVec", "()Lnet/minecraft/world/phys/BlockHitResult;"),
        ("net/neoforged/neoforge/event/entity/player/PlayerInteractEvent$RightClickBlock", "setCancellationResult", "(Lnet/minecraft/world/InteractionResult;)V"),
        ("net/neoforged/neoforge/event/entity/player/PlayerInteractEvent$RightClickBlock", "setUseItem", "(Lnet/neoforged/neoforge/common/util/TriState;)V"),
        ("net/neoforged/neoforge/event/server/ServerAboutToStartEvent", "getServer", "()Lnet/minecraft/server/MinecraftServer;"),
    ] {
        let method_owned = method.to_owned();
        reg(loader, state, count, owner, method, desc, move |state, rt, args| {
            let handle = recv_handle(args)?;
            if method_owned.starts_with("set") {
                let value = args.get(1).copied().unwrap_or(JValue::Null);
                lock(state).object_props.entry(handle.0).or_default().insert(method_owned.clone(), value);
                return Ok(None);
            }
            let existing = object_prop_get(&lock(state), handle, "event_data");
            let map = existing.as_ref().and_then(|h| lock(state).maps.get(&h.0).cloned()).unwrap_or_default();
            if let Some(value) = map.get(&method_owned).copied() { return Ok(Some(value)); }
            let value = match method_owned.as_str() {
                "getDrops" | "getToolTip" => {
                    let list = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
                    lock(state).lists.insert(list.0, Vec::new());
                    JValue::Ref(list)
                }
                "getItemStack" => { let mut st = lock(state); empty_item_stack(rt, &mut st) }
                _ => {
                    let out = rt.heap.alloc_instance(ClassId::OBJECT, 0);
                    lock(state).object_props.entry(out.0).or_default();
                    JValue::Ref(out)
                }
            };
            Ok(Some(value))
        });
    }
    for field in [
        "WOOD", "GRAVEL", "GRASS", "STONE", "METAL", "GLASS", "WOOL", "SAND", "SNOW",
        "POWDER_SNOW", "LADDER", "ANVIL", "SLIME_BLOCK", "HONEY_BLOCK", "CROP",
        "HARD_CROP", "VINE", "NETHER_WART", "LANTERN", "STEM", "NYLIUM", "FUNGUS",
        "ROOTS", "SHROOMLIGHT", "WEEPING_VINES", "TWISTING_VINES", "SOUL_SAND",
        "SOUL_SOIL", "BASALT", "NETHERRACK", "NETHER_BRICKS", "NETHER_SPROUTS",
        "NETHER_ORE", "BONE_BLOCK", "NETHERITE_BLOCK", "ANCIENT_DEBRIS", "LODESTONE",
        "CHAIN", "NETHER_GOLD_ORE", "GILDED_BLACKSTONE", "CANDLE", "AMETHYST_BLOCK",
        "AMETHYST_CLUSTER", "TUFF", "CALCITE", "DRIPSTONE_BLOCK", "POINTED_DRIPSTONE",
        "COPPER", "COPPER_BULB", "COPPER_GRATE", "COPPER_DOOR", "COPPER_TRAPDOOR",
        "SPRUCE_WOOD", "INTENTIONALLY_EMPTY", "EMPTY",
    ] {
        let captured = state.clone();
        let field_owned = field.to_owned();
        loader.register_static_field_factory("net/minecraft/world/level/block/SoundType", field, "Lnet/minecraft/world/level/block/SoundType;", Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            lock(&captured).object_props.entry(handle.0).or_default().insert("name".to_owned(), JValue::Ref(rt.heap.alloc_string(field_owned.clone())));
            JValue::Ref(handle)
        }));
    }
    for (field, rgb) in [
        ("COLOR_WHITE", 0xFFFF_FFFF_u32 as i32),
        ("COLOR_LIGHT_GRAY", 0xFFA0_A0A0_u32 as i32),
        ("COLOR_GRAY", 0xFF80_8080_u32 as i32),
        ("COLOR_DARK_GRAY", 0xFF40_4040_u32 as i32),
        ("COLOR_BLACK", 0xFF00_0000_u32 as i32),
        ("COLOR_RED", 0xFFA0_2727_u32 as i32),
        ("COLOR_PINK", 0xFFD8_8C8C_u32 as i32),
        ("COLOR_ORANGE", 0xFFD8_7D33_u32 as i32),
        ("COLOR_YELLOW", 0xFFE5_E533_u32 as i32),
        ("COLOR_GREEN", 0xFF49_4959_u32 as i32),
        ("COLOR_LIME", 0xFF70_B919_u32 as i32),
        ("COLOR_CYAN", 0xFF4C_7F99_u32 as i32),
        ("COLOR_LIGHT_BLUE", 0xFF66_99D8_u32 as i32),
        ("COLOR_BLUE", 0xFF3C_44AA_u32 as i32),
        ("COLOR_PURPLE", 0xFF89_32B8_u32 as i32),
        ("COLOR_MAGENTA", 0xFFB0_4BCD_u32 as i32),
        ("COLOR_BROWN", 0xFF72_4729_u32 as i32),
        ("COLOR_LIGHT_GREEN", 0xFF80_B280_u32 as i32),
        ("COLOR_TERRACOTTA", 0xFF9C_6043_u32 as i32),
        ("COLOR_NONE", 0xFF00_0000_u32 as i32),
    ] {
        let captured = state.clone();
        loader.register_static_field_factory("net/minecraft/world/level/material/MapColor", field, "Lnet/minecraft/world/level/material/MapColor;", Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            let mut st = lock(&captured);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("rgb".to_owned(), JValue::I32(rgb));
            props.insert("col".to_owned(), JValue::I32(rgb));
            JValue::Ref(handle)
        }));
    }
    for (owner, field, kind) in [
        ("net/minecraft/core/UUIDUtil", "CODEC", "STRING"),
        ("net/minecraft/resources/ResourceLocation", "CODEC", "STRING"),
        ("net/minecraft/core/BlockPos", "CODEC", "INT"),
        ("net/minecraft/core/Direction", "CODEC", "STRING"),
        ("net/minecraft/nbt/CompoundTag", "CODEC", "STRING"),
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
        "net/minecraft/nbt/CompoundTag",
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
    for (owner, field, name) in [
        ("java/lang/Boolean", "TYPE", "boolean"),
        ("java/lang/Integer", "TYPE", "int"),
        ("java/lang/Long", "TYPE", "long"),
        ("java/lang/Double", "TYPE", "double"),
        ("java/lang/Float", "TYPE", "float"),
        ("java/lang/Byte", "TYPE", "byte"),
        ("java/lang/Short", "TYPE", "short"),
        ("java/lang/Character", "TYPE", "char"),
        ("java/lang/Void", "TYPE", "void"),
    ] {
        loader.register_context_field(owner, field, "Ljava/lang/Class;", Arc::new(move |loader, rt| {
            loader.class_object_for_name(name, rt)
        }));
    }
    {
        let captured = state.clone();
        loader.register_static_field_factory("net/minecraft/world/item/crafting/Ingredient", "CONTENTS_STREAM_CODEC", "Lnet/minecraft/network/codec/StreamCodec;", Arc::new(move |rt| {
            let mut st = lock(&captured);
            alloc_stream_codec(rt, &mut st, StreamCodecData::Unit(JValue::Null))
        }));
    }
    {
        let captured = state.clone();
        loader.register_static_field_factory("net/minecraft/world/level/block/Block", "stateDefinition", "Lnet/minecraft/world/level/block/state/StateDefinition;", Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            let mut st = lock(&captured);
            st.maps.entry(handle.0).or_default();
            st.object_props.entry(handle.0).or_default();
            JValue::Ref(handle)
        }));
        let _ = captured;
    }
    {
        let captured = state.clone();
        loader.register_static_field_factory("net/minecraft/util/Unit", "INSTANCE", "Lnet/minecraft/util/Unit;", Arc::new(move |rt| {
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            lock(&captured).object_props.entry(handle.0).or_default();
            JValue::Ref(handle)
        }));
    }
    {
        let captured = state.clone();
        loader.register_static_field_factory("net/minecraft/core/UUIDUtil", "STREAM_CODEC", "Lnet/minecraft/network/codec/StreamCodec;", Arc::new(move |rt| {
            let mut st = lock(&captured);
            alloc_stream_codec(rt, &mut st, StreamCodecData::Primitive("UUID".to_owned()))
        }));
    }


    // ---- Thin Native Host-Boundary: commands / server / loader lifecycle ----
    reg(loader, state, count, "net/minecraft/commands/Commands", "literal", "(Ljava/lang/String;)Lcom/mojang/brigadier/builder/LiteralArgumentBuilder;", |state, rt, args| {
        let literal = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_literal_builder(rt, &mut st, literal)))
    });
    for owner in [
        "com/mojang/brigadier/builder/LiteralArgumentBuilder",
        "com/mojang/brigadier/builder/ArgumentBuilder",
    ] {
        for desc in [
            "(Ljava/util/function/Predicate;)Lcom/mojang/brigadier/builder/LiteralArgumentBuilder;",
            "(Ljava/util/function/Predicate;)Lcom/mojang/brigadier/builder/ArgumentBuilder;",
        ] {
            reg(loader, state, count, owner, "requires", desc, |state, _, args| {
                let handle = recv_handle(args)?;
                let requirement = args.get(1).copied().unwrap_or(JValue::Null);
                lock(state).object_props.entry(handle.0).or_default().insert("requirement".to_owned(), requirement);
                Ok(Some(JValue::Ref(handle)))
            });
        }
        for desc in [
            "(Lcom/mojang/brigadier/builder/ArgumentBuilder;)Lcom/mojang/brigadier/builder/LiteralArgumentBuilder;",
            "(Lcom/mojang/brigadier/builder/ArgumentBuilder;)Lcom/mojang/brigadier/builder/ArgumentBuilder;",
        ] {
            reg(loader, state, count, owner, "then", desc, |state, _, args| {
                let handle = recv_handle(args)?;
                let child = args.get(1).copied().unwrap_or(JValue::Null);
                let mut st = lock(state);
                let children = st.object_props.get(&handle.0).and_then(|props| props.get("children")).and_then(|value| value.as_ref());
                if let Some(children) = children {
                    st.lists.entry(children.0).or_default().push(child);
                }
                Ok(Some(JValue::Ref(handle)))
            });
        }
        for desc in [
            "(Lcom/mojang/brigadier/Command;)Lcom/mojang/brigadier/builder/LiteralArgumentBuilder;",
            "(Lcom/mojang/brigadier/Command;)Lcom/mojang/brigadier/builder/ArgumentBuilder;",
        ] {
            reg(loader, state, count, owner, "executes", desc, |state, _, args| {
                let handle = recv_handle(args)?;
                let command = args.get(1).copied().unwrap_or(JValue::Null);
                lock(state).object_props.entry(handle.0).or_default().insert("command".to_owned(), command);
                Ok(Some(JValue::Ref(handle)))
            });
        }
        reg(loader, state, count, owner, "getRequirement", "()Ljava/util/function/Predicate;", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(object_prop_get(&lock(state), handle, "requirement")))
        });
        reg(loader, state, count, owner, "getCommand", "()Lcom/mojang/brigadier/Command;", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(object_prop_get(&lock(state), handle, "command")))
        });
        reg(loader, state, count, owner, "getArguments", "()Ljava/util/Collection;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let existing = object_prop_get(&lock(state), handle, "children");
            if !is_null_value(existing) {
                return Ok(Some(existing));
            }
            let list = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
            let mut st = lock(state);
            st.lists.insert(list.0, Vec::new());
            set_object_prop(&mut st, handle, "children", JValue::Ref(list));
            Ok(Some(JValue::Ref(list)))
        });
    }
    for owner in [
        "com/mojang/brigadier/builder/LiteralArgumentBuilder",
        "com/mojang/brigadier/builder/ArgumentBuilder",
    ] {
        reg(loader, state, count, owner, "getLiteral", "()Ljava/lang/String;", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(object_prop_get(&lock(state), handle, "literal")))
        });
    }
    reg(loader, state, count, "net/minecraft/commands/CommandSourceStack", "hasPermission", "(I)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let required = i32_arg(args, 1)?;
        let st = lock(state);
        let props = st.object_props.get(&handle.0);
        let level = props
            .and_then(|props| props.get("permission_level").or_else(|| props.get("permissionLevel")))
            .and_then(|value| value.as_i32())
            .unwrap_or(4);
        Ok(Some(JValue::I32(i32::from(level >= required))))
    });
    reg(loader, state, count, "net/minecraft/commands/CommandSourceStack", "withPermission", "(I)Lnet/minecraft/commands/CommandSourceStack;", |state, _, args| {
        let handle = recv_handle(args)?;
        let level = i32_arg(args, 1)?;
        lock(state).object_props.entry(handle.0).or_default().insert("permission_level".to_owned(), JValue::I32(level));
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "net/minecraft/server/MinecraftServer", "getPlayerList", "()Lnet/minecraft/server/players/PlayerList;", |state, rt, args| {
        let server = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), server, "player_list");
        if !is_null_value(existing) {
            return Ok(Some(existing));
        }
        let player_list = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let players = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        let mut st = lock(state);
        st.lists.insert(players.0, Vec::new());
        let props = st.object_props.entry(player_list.0).or_default();
        props.insert("players".to_owned(), JValue::Ref(players));
        set_object_prop(&mut st, server, "player_list", JValue::Ref(player_list));
        Ok(Some(JValue::Ref(player_list)))
    });
    reg(loader, state, count, "net/minecraft/server/players/PlayerList", "getPlayers", "()Ljava/util/List;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "players");
        if !is_null_value(existing) {
            return Ok(Some(existing));
        }
        let players = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        let mut st = lock(state);
        st.lists.insert(players.0, Vec::new());
        set_object_prop(&mut st, handle, "players", JValue::Ref(players));
        Ok(Some(JValue::Ref(players)))
    });
    reg(loader, state, count, "net/minecraft/server/players/PlayerList", "getPlayerCount", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let count = object_prop_get(&st, handle, "players")
            .as_ref()
            .and_then(|players| st.lists.get(&players.0))
            .map_or(0, |list| list.len() as i32);
        Ok(Some(JValue::I32(count)))
    });
    reg(loader, state, count, "java/util/concurrent/CompletableFuture", "isDone", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::I32(i32::from(object_prop_int(&lock(state), handle, "completed", 0) != 0))))
    });
    reg(loader, state, count, "java/util/concurrent/CompletableFuture", "isCompletedExceptionally", "()Z", |_, _, _| Ok(Some(JValue::I32(0))));
    reg(loader, state, count, "java/util/concurrent/CompletableFuture", "isCancelled", "()Z", |_, _, _| Ok(Some(JValue::I32(0))));
    reg(loader, state, count, "java/util/concurrent/CompletableFuture", "join", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(object_prop_get(&lock(state), handle, "result")))
    });
    reg(loader, state, count, "java/util/concurrent/CompletableFuture", "get", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(object_prop_get(&lock(state), handle, "result")))
    });
    reg(loader, state, count, "java/util/concurrent/CompletableFuture", "complete", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let result = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let props = st.object_props.entry(handle.0).or_default();
        let was_completed = props.get("completed").and_then(|value| value.as_i32()).unwrap_or(0) != 0;
        if !was_completed {
            props.insert("completed".to_owned(), JValue::I32(1));
            props.insert("result".to_owned(), result);
        }
        Ok(Some(JValue::I32(i32::from(!was_completed))))
    });
    reg(loader, state, count, "java/util/concurrent/CompletableFuture", "completedFuture", "(Ljava/lang/Object;)Ljava/util/concurrent/CompletableFuture;", |state, rt, args| {
        let result = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_completed_future(rt, &mut st, result)))
    });
    for owner in [
        "net/neoforged/fml/event/lifecycle/FMLClientSetupEvent",
        "net/neoforged/fml/event/lifecycle/FMLCommonSetupEvent",
        "net/neoforged/fml/event/lifecycle/FMLDedicatedServerSetupEvent",
    ] {
        reg_ctx(loader, state, count, owner, "enqueueWork", "(Ljava/lang/Runnable;)Ljava/util/concurrent/CompletableFuture;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let runnable = args.get(1).copied().unwrap_or(JValue::Null);
            if !is_null_value(runnable) {
                match invoke_object_method(loader, rt, runnable, "run", "()V", &[]) {
                    Ok(_) => {}
                    Err(err) => {
                        if runnable.as_ref().is_some_and(|handle| loader.lambda_of(handle).is_some()) {
                            return Err(err);
                        }
                        loader
                            .invoke_static("java/lang/Runnable", "run", "()V", &[runnable], rt)
                            .map_err(|err| err.to_string())?;
                    }
                }
            }
            let mut st = lock(state);
            let count = object_prop_int(&st, handle, "work_items", 0) + 1;
            st.object_props.entry(handle.0).or_default().insert("work_items".to_owned(), JValue::I32(count));
            let future = alloc_completed_future(rt, &mut st, JValue::Null);
            Ok(Some(future))
        });
    }

    // ---- Wave #3: top Pareto thin native host-boundary bridges ----
    // Commands / Brigadier argument builders.
    reg(loader, state, count, "net/minecraft/commands/Commands", "argument", "(Ljava/lang/String;Lcom/mojang/brigadier/arguments/ArgumentType;)Lcom/mojang/brigadier/builder/RequiredArgumentBuilder;", |state, rt, args| {
        let name = args.first().copied().unwrap_or(JValue::Null);
        let argument_type = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        Ok(Some(alloc_argument_builder(rt, &mut st, name, argument_type)))
    });
    {
        let builder_owner = "com/mojang/brigadier/builder/RequiredArgumentBuilder";
        for return_owner in [
            "com/mojang/brigadier/builder/RequiredArgumentBuilder",
            "com/mojang/brigadier/builder/ArgumentBuilder",
        ] {
            let requires_desc = format!("(Ljava/util/function/Predicate;)L{return_owner};");
            reg(loader, state, count, builder_owner, "requires", &requires_desc, |state, _, args| {
                let handle = recv_handle(args)?;
                let requirement = args.get(1).copied().unwrap_or(JValue::Null);
                lock(state)
                    .object_props
                    .entry(handle.0)
                    .or_default()
                    .insert("requirement".to_owned(), requirement);
                Ok(Some(JValue::Ref(handle)))
            });
            let then_desc = format!("(Lcom/mojang/brigadier/builder/ArgumentBuilder;)L{return_owner};");
            reg(loader, state, count, builder_owner, "then", &then_desc, |state, rt, args| {
                let handle = recv_handle(args)?;
                let child = args.get(1).copied().unwrap_or(JValue::Null);
                let mut st = lock(state);
                let children = st
                    .object_props
                    .get(&handle.0)
                    .and_then(|props| props.get("children"))
                    .and_then(|value| value.as_ref())
                    .map(|children| children.0);
                if let Some(children) = children {
                    st.lists.entry(children).or_default().push(child);
                } else {
                    let list = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
                    st.lists.insert(list.0, vec![child]);
                    set_object_prop(&mut st, handle, "children", JValue::Ref(list));
                }
                Ok(Some(JValue::Ref(handle)))
            });
            let executes_desc = format!("(Lcom/mojang/brigadier/Command;)L{return_owner};");
            reg(loader, state, count, builder_owner, "executes", &executes_desc, |state, _, args| {
                let handle = recv_handle(args)?;
                let command = args.get(1).copied().unwrap_or(JValue::Null);
                lock(state)
                    .object_props
                    .entry(handle.0)
                    .or_default()
                    .insert("command".to_owned(), command);
                Ok(Some(JValue::Ref(handle)))
            });
            let suggests_desc = format!("(Lcom/mojang/brigadier/suggestion/SuggestionProvider;)L{return_owner};");
            reg(loader, state, count, builder_owner, "suggests", &suggests_desc, |state, _, args| {
                let handle = recv_handle(args)?;
                let provider = args.get(1).copied().unwrap_or(JValue::Null);
                lock(state)
                    .object_props
                    .entry(handle.0)
                    .or_default()
                    .insert("suggestion_provider".to_owned(), provider);
                Ok(Some(JValue::Ref(handle)))
            });
        }
        reg(loader, state, count, builder_owner, "getName", "()Ljava/lang/String;", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(object_prop_get(&lock(state), handle, "name")))
        });
        reg(loader, state, count, builder_owner, "getType", "()Lcom/mojang/brigadier/arguments/ArgumentType;", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(object_prop_get(&lock(state), handle, "argument_type")))
        });
        reg(loader, state, count, builder_owner, "getRequirement", "()Ljava/util/function/Predicate;", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(object_prop_get(&lock(state), handle, "requirement")))
        });
        reg(loader, state, count, builder_owner, "getCommand", "()Lcom/mojang/brigadier/Command;", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(object_prop_get(&lock(state), handle, "command")))
        });
        reg(loader, state, count, builder_owner, "getArguments", "()Ljava/util/Collection;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let existing = object_prop_get(&lock(state), handle, "children");
            if !is_null_value(existing) {
                return Ok(Some(existing));
            }
            let list = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
            let mut st = lock(state);
            st.lists.insert(list.0, Vec::new());
            set_object_prop(&mut st, handle, "children", JValue::Ref(list));
            Ok(Some(JValue::Ref(list)))
        });
        reg(loader, state, count, builder_owner, "getSuggestionsProvider", "()Lcom/mojang/brigadier/suggestion/SuggestionProvider;", |state, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(object_prop_get(&lock(state), handle, "suggestion_provider")))
        });
    }

    // Player / Entity / LivingEntity / Inventory host boundary.
    for owner in [
        "net/minecraft/world/entity/Entity",
        "net/minecraft/world/entity/player/Player",
        "net/minecraft/world/entity/LivingEntity",
        "net/minecraft/server/level/ServerPlayer",
        "net/minecraft/world/entity/item/ItemEntity",
    ] {
        reg(loader, state, count, owner, "blockPosition", "()Lnet/minecraft/core/BlockPos;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let coords = (
                entity_coord(&st, handle, "x").floor() as i32,
                entity_coord(&st, handle, "y").floor() as i32,
                entity_coord(&st, handle, "z").floor() as i32,
            );
            drop(st);
            let mut st = lock(state);
            Ok(Some(JValue::Ref(alloc_block_pos(rt, &mut st, coords))))
        });
        reg(loader, state, count, owner, "position", "()Lnet/minecraft/world/phys/Vec3;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let (x, y, z) = {
                let st = lock(state);
                (
                    entity_coord(&st, handle, "x"),
                    entity_coord(&st, handle, "y"),
                    entity_coord(&st, handle, "z"),
                )
            };
            let pos = rt.heap.alloc_instance(SHIM_CLASS_VEC3, 0);
            lock(state).vec3s.insert(pos.0, (x, y, z));
            Ok(Some(JValue::Ref(pos)))
        });
        reg(loader, state, count, owner, "isRemoved", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let removed = object_prop_int(&lock(state), handle, "removed", 0) != 0;
            Ok(Some(JValue::I32(i32::from(removed))))
        });
        reg(loader, state, count, owner, "discard", "()V", |state, _, args| {
            let handle = recv_handle(args)?;
            set_object_prop(&mut lock(state), handle, "removed", JValue::I32(1));
            Ok(None)
        });
        reg(loader, state, count, owner, "getUUID", "()Ljava/util/UUID;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let existing = object_prop_get(&lock(state), handle, "uuid");
            if !is_null_value(existing) {
                return Ok(Some(existing));
            }
            let mut st = lock(state);
            let (msb, lsb) = next_uuid_bits(&mut st);
            let uuid = alloc_uuid(rt, &mut st, msb, lsb);
            set_object_prop(&mut st, handle, "uuid", uuid);
            Ok(Some(uuid))
        });
        reg(loader, state, count, owner, "getId", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let id = entity_id_value(&mut st, handle);
            Ok(Some(JValue::I32(id)))
        });
    }

    for owner in [
        "net/minecraft/world/entity/player/Player",
        "net/minecraft/world/entity/LivingEntity",
        "net/minecraft/server/level/ServerPlayer",
    ] {
        reg(loader, state, count, owner, "getItemInHand", "(Lnet/minecraft/world/InteractionHand;)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let hand = args.get(1).copied().unwrap_or(JValue::Null);
            let key = {
                let st = lock(state);
                interaction_hand_key(&st, hand)
            };
            let stored = {
                let st = lock(state);
                object_prop_get(&st, handle, &format!("hand:{key}"))
            };
            if !is_null_value(stored) {
                return Ok(Some(stored));
            }
            let mut st = lock(state);
            Ok(Some(empty_item_stack(rt, &mut st)))
        });
        reg(loader, state, count, owner, "setItemInHand", "(Lnet/minecraft/world/InteractionHand;Lnet/minecraft/world/item/ItemStack;)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let hand = args.get(1).copied().unwrap_or(JValue::Null);
            let stack = args.get(2).copied().unwrap_or(JValue::Null);
            let key = {
                let st = lock(state);
                interaction_hand_key(&st, hand)
            };
            lock(state)
                .object_props
                .entry(handle.0)
                .or_default()
                .insert(format!("hand:{key}"), stack);
            Ok(None)
        });
        reg(loader, state, count, owner, "getMainHandItem", "()Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            Ok(Some(entity_hand_stack(rt, &mut st, handle, "MAIN_HAND")))
        });
        reg(loader, state, count, owner, "getOffhandItem", "()Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            Ok(Some(entity_hand_stack(rt, &mut st, handle, "OFF_HAND")))
        });
    }

    reg(loader, state, count, "net/minecraft/world/entity/player/Inventory", "getItem", "(I)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)?.max(0) as usize;
        let existing = lock(state)
            .containers
            .get(&handle.0)
            .and_then(|slots| slots.get(index))
            .copied();
        if let Some(stack) = existing
            && !is_null_value(stack)
        {
            return Ok(Some(stack));
        }
        let mut st = lock(state);
        Ok(Some(empty_item_stack(rt, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Inventory", "setItem", "(ILnet/minecraft/world/item/ItemStack;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)?.max(0) as usize;
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let mut slots = st.containers.get(&handle.0).cloned().unwrap_or_default();
        if slots.len() <= index {
            let empty = empty_item_stack(rt, &mut st);
            slots.resize(index + 1, empty);
        }
        slots[index] = value;
        st.containers.insert(handle.0, slots);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Inventory", "getContainerSize", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let size = lock(state).containers.get(&handle.0).map_or(0, |slots| slots.len() as i32);
        Ok(Some(JValue::I32(size)))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Inventory", "add", "(Lnet/minecraft/world/item/ItemStack;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let stack = args.get(1).copied().unwrap_or(JValue::Null);
        let Some(stack_handle) = stack.as_ref().filter(|handle| !handle.is_null()) else {
            return Ok(Some(JValue::I32(0)));
        };
        let mut st = lock(state);
        if item_count(rt, &st, stack_handle) <= 0 {
            return Ok(Some(JValue::I32(0)));
        }
        let mut slots = st.containers.get(&handle.0).cloned().unwrap_or_default();
        let mut placed = false;
        for slot in slots.iter_mut() {
            let empty = slot.as_ref().is_none_or(|handle| {
                st.item_stacks.get(&handle.0).copied().unwrap_or(0) <= 0
            });
            if empty {
                *slot = stack;
                placed = true;
                break;
            }
        }
        if !placed && slots.len() < 36 {
            slots.push(stack);
            placed = true;
        }
        st.containers.insert(handle.0, slots);
        Ok(Some(JValue::I32(i32::from(placed))))
    });
    reg(loader, state, count, "net/minecraft/world/entity/player/Inventory", "removeItem", "(II)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)?.max(0) as usize;
        let amount = i32_arg(args, 2)?.max(0);
        let mut st = lock(state);
        let existing = st
            .containers
            .get(&handle.0)
            .and_then(|slots| slots.get(index))
            .copied();
        let Some(existing_handle) = existing
            .and_then(|value| value.as_ref())
            .filter(|handle| !handle.is_null())
        else {
            return Ok(Some(empty_item_stack(rt, &mut st)));
        };
        let count = item_count(rt, &st, existing_handle);
        let removed = count.min(amount);
        if removed <= 0 {
            return Ok(Some(empty_item_stack(rt, &mut st)));
        }
        let copy = item_stack_copy(rt, &mut st, existing_handle);
        if let Some(copy_handle) = copy.as_ref() {
            set_item_count(rt, &mut st, copy_handle, removed);
        }
        let remaining = count - removed;
        if remaining <= 0 {
            let empty = empty_item_stack(rt, &mut st);
            if let Some(slots) = st.containers.get_mut(&handle.0)
                && index < slots.len()
            {
                slots[index] = empty;
            }
        } else {
            set_item_count(rt, &mut st, existing_handle, remaining);
        }
        Ok(Some(copy))
    });

    for owner in [
        "net/minecraft/world/entity/LivingEntity",
        "net/minecraft/world/entity/player/Player",
        "net/minecraft/server/level/ServerPlayer",
    ] {
        reg(loader, state, count, owner, "getHealth", "()F", |state, _, args| {
            let handle = recv_handle(args)?;
            let health = lock(state)
                .object_props
                .get(&handle.0)
                .and_then(|props| props.get("health"))
                .and_then(|value| value.as_f64())
                .unwrap_or(20.0);
            Ok(Some(JValue::F64(health)))
        });
        reg(loader, state, count, owner, "setHealth", "(F)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let value = f64::from(f32_arg(args, 1)?);
            let mut st = lock(state);
            let max_health = st
                .object_props
                .get(&handle.0)
                .and_then(|props| props.get("max_health"))
                .and_then(|value| value.as_f64())
                .unwrap_or(20.0);
            let clamped = value.clamp(0.0, max_health);
            set_object_prop(&mut st, handle, "health", JValue::F64(clamped));
            Ok(None)
        });
        reg(loader, state, count, owner, "heal", "(F)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let amount = f64::from(f32_arg(args, 1)?);
            let mut st = lock(state);
            let props = st.object_props.get(&handle.0).cloned().unwrap_or_default();
            let current = props
                .get("health")
                .and_then(|value| value.as_f64())
                .unwrap_or(20.0);
            let max_health = props
                .get("max_health")
                .and_then(|value| value.as_f64())
                .unwrap_or(20.0);
            if current > 0.0 {
                let healed = (current + amount).min(max_health);
                set_object_prop(&mut st, handle, "health", JValue::F64(healed));
            }
            Ok(None)
        });
        reg(loader, state, count, owner, "hurt", "(Lnet/minecraft/world/damagesource/DamageSource;F)Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let source = args.get(1).copied().unwrap_or(JValue::Null);
            let amount = f64::from(f32_arg(args, 2)?);
            let mut st = lock(state);
            let current = st
                .object_props
                .get(&handle.0)
                .and_then(|props| props.get("health"))
                .and_then(|value| value.as_f64())
                .unwrap_or(20.0);
            if current <= 0.0 || amount <= 0.0 {
                return Ok(Some(JValue::I32(0)));
            }
            let new_health = (current - amount).max(0.0);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("health".to_owned(), JValue::F64(new_health));
            props.insert("last_damage_source".to_owned(), source);
            props.insert("last_damage".to_owned(), JValue::F64(amount));
            Ok(Some(JValue::I32(1)))
        });
    }

    reg(loader, state, count, "net/minecraft/server/level/ServerPlayer", "sendSystemMessage", "(Lnet/minecraft/network/chat/Component;)V", |state, _, args| {
        let handle = recv_handle(args)?;
        let message = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let props = st.object_props.entry(handle.0).or_default();
        props.insert("chat_message".to_owned(), message);
        let count = props
            .get("chat_message_count")
            .and_then(|value| value.as_i32())
            .unwrap_or(0)
            + 1;
        props.insert("chat_message_count".to_owned(), JValue::I32(count));
        Ok(None)
    });
    for owner in [
        "net/minecraft/world/entity/player/Player",
        "net/minecraft/server/level/ServerPlayer",
    ] {
        reg(loader, state, count, owner, "displayClientMessage", "(Lnet/minecraft/network/chat/Component;Z)V", |state, _, args| {
            let handle = recv_handle(args)?;
            let message = args.get(1).copied().unwrap_or(JValue::Null);
            let action_bar = bool_arg(args, 2);
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            if action_bar {
                props.insert("action_bar_message".to_owned(), message);
                let count = props
                    .get("action_bar_count")
                    .and_then(|value| value.as_i32())
                    .unwrap_or(0)
                    + 1;
                props.insert("action_bar_count".to_owned(), JValue::I32(count));
            } else {
                props.insert("chat_message".to_owned(), message);
                let count = props
                    .get("chat_message_count")
                    .and_then(|value| value.as_i32())
                    .unwrap_or(0)
                    + 1;
                props.insert("chat_message_count".to_owned(), JValue::I32(count));
            }
            Ok(None)
        });
    }

    reg(loader, state, count, "net/minecraft/world/entity/EntityType", "create", "(Lnet/minecraft/world/level/Level;)Lnet/minecraft/world/entity/Entity;", |state, rt, args| {
        let entity_type = recv_handle(args)?;
        let level = args.get(1).copied().unwrap_or(JValue::Null);
        let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        let _ = entity_id_value(&mut st, handle);
        let props = st.object_props.entry(handle.0).or_default();
        props.insert("level".to_owned(), level);
        props.insert("entityType".to_owned(), JValue::Ref(entity_type));
        props.insert("entity_type".to_owned(), JValue::Ref(entity_type));
        props.insert("removed".to_owned(), JValue::I32(0));
        props.insert("x".to_owned(), JValue::F64(0.0));
        props.insert("y".to_owned(), JValue::F64(0.0));
        props.insert("z".to_owned(), JValue::F64(0.0));
        Ok(Some(JValue::Ref(handle)))
    });

    // World / chunk / random host boundary.
    for owner in [
        "net/minecraft/world/level/Level",
        "net/minecraft/server/level/ServerLevel",
    ] {
        reg(loader, state, count, owner, "getRandom", "()Lnet/minecraft/util/RandomSource;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            Ok(Some(level_random_value(rt, &mut st, handle)))
        });
        reg(loader, state, count, owner, "isLoaded", "(Lnet/minecraft/core/BlockPos;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let pos_handle = args
                .get(1)
                .and_then(|value| value.as_ref())
                .ok_or_else(|| "Level.isLoaded pos missing".to_owned())?;
            let st = lock(state);
            let coords = pos_of(rt, &st, pos_handle)
                .ok_or_else(|| "Level.isLoaded pos not BlockPos".to_owned())?;
            let chunk = (coords.0.div_euclid(16), coords.2.div_euclid(16));
            let loaded = st
                .levels
                .get(&handle.0)
                .is_some_and(|level| level.loaded_chunks.contains(&chunk));
            Ok(Some(JValue::I32(i32::from(loaded))))
        });
        reg(loader, state, count, owner, "hasChunk", "(II)Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let chunk_x = i32_arg(args, 1)?;
            let chunk_z = i32_arg(args, 2)?;
            let loaded = lock(state)
                .levels
                .get(&handle.0)
                .is_some_and(|level| level.loaded_chunks.contains(&(chunk_x, chunk_z)));
            Ok(Some(JValue::I32(i32::from(loaded))))
        });
        reg(loader, state, count, owner, "setBlockAndUpdate", "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)Z", |state, rt, args| {
            let level_handle = recv_handle(args)?;
            let pos_handle = args
                .get(1)
                .and_then(|value| value.as_ref())
                .ok_or_else(|| "Level.setBlockAndUpdate pos missing".to_owned())?;
            let block_state = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let coords = pos_of(rt, &st, pos_handle)
                .ok_or_else(|| "Level.setBlockAndUpdate pos not BlockPos".to_owned())?;
            let level = st.levels.entry(level_handle.0).or_default();
            level.blocks.insert(coords, block_state);
            level
                .loaded_chunks
                .insert((coords.0.div_euclid(16), coords.2.div_euclid(16)));
            Ok(Some(JValue::I32(1)))
        });
        reg(loader, state, count, owner, "removeBlock", "(Lnet/minecraft/core/BlockPos;Z)Z", |state, rt, args| {
            let level_handle = recv_handle(args)?;
            let pos_handle = args
                .get(1)
                .and_then(|value| value.as_ref())
                .ok_or_else(|| "Level.removeBlock pos missing".to_owned())?;
            let mut st = lock(state);
            let coords = pos_of(rt, &st, pos_handle)
                .ok_or_else(|| "Level.removeBlock pos not BlockPos".to_owned())?;
            let removed = st
                .levels
                .get_mut(&level_handle.0)
                .and_then(|level| level.blocks.remove(&coords))
                .is_some();
            Ok(Some(JValue::I32(i32::from(removed))))
        });
    }
    reg(loader, state, count, "net/minecraft/world/level/Level", "getChunkSource", "()Lnet/minecraft/world/level/chunk/ChunkSource;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        Ok(Some(level_chunk_source_value(rt, &mut st, handle)))
    });
    for desc in [
        "()Lnet/minecraft/server/level/ServerChunkCache;",
        "()Lnet/minecraft/world/level/chunk/ChunkSource;",
    ] {
        reg(loader, state, count, "net/minecraft/server/level/ServerLevel", "getChunkSource", desc, |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            Ok(Some(level_chunk_source_value(rt, &mut st, handle)))
        });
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

    // Pack #4 continuation: end of pack 4.
}
