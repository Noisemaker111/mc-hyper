use super::*;

pub(super) fn register_default_mod_shims_with_state(
    loader: &mut ModClassLoader,
) -> (usize, Arc<Mutex<ShimState>>) {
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
    string_construction::register(loader, &state, &mut count);
    reg_ctx(loader, &state, &mut count, "java/lang/String", "charAt", "(I)C", |loader, _, rt, args| {
        let receiver = recv_handle(args)?;
        let index = i32_arg(args, 1)?;
        let text = rt.heap.java_string(receiver).map_err(|_| "charAt on non-string".to_owned())?;
        let unit = usize::try_from(index).ok().and_then(|i| text.encode_utf16().nth(i));
        unit.map(|c| Some(JValue::I32(i32::from(c))))
            .ok_or_else(|| loader.implicit_exception("java/lang/StringIndexOutOfBoundsException", rt))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/String", "length", "()I", |loader, _, rt, args| {
        let receiver = recv_handle(args)?;
        let text = heap_string(rt, JValue::Ref(receiver))
            .ok_or_else(|| format!("length on non-string {:?}", loader.class_name_of_handle(receiver, rt)))?;
        Ok(Some(JValue::I32(text.encode_utf16().count() as i32)))
    });
    reg(loader, &state, &mut count, "java/lang/String", "isEmpty", "()Z", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "isEmpty on non-string".to_owned())?;
        Ok(Some(JValue::I32(i32::from(text.is_empty()))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "isBlank", "()Z", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "isBlank on non-string".to_owned())?;
        Ok(Some(JValue::I32(i32::from(text.trim().is_empty()))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "strip", "()Ljava/lang/String;", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "strip on non-string".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text.trim().to_owned()))))
    });
    reg(loader, &state, &mut count, "java/lang/String", "lines", "()Ljava/util/stream/Stream;", |state, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "lines on non-string".to_owned())?;
        let items: Vec<JValue> = text
            .lines()
            .map(|line| JValue::Ref(rt.heap.alloc_string(line.to_owned())))
            .collect();
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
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
    reg(loader, &state, &mut count, "java/lang/String", "contains", "(Ljava/lang/CharSequence;)Z", |state, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "contains on non-string".to_owned())?;
        let arg1 = args.get(1).copied().unwrap_or(JValue::Null);
        let b = heap_string(rt, arg1).unwrap_or_else(|| {
            let st = lock(state);
            stringify(rt, &st, arg1)
        });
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
    reg(loader, &state, &mut count, "java/lang/String", "valueOf", "(C)Ljava/lang/String;", |_, rt, args| {
        let unit = i32_arg(args, 0)? as u16;
        let text = String::from_utf16(&[unit])
            .map_err(|_| "String.valueOf: isolated UTF-16 surrogate unsupported".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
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
    reg_ctx(loader, &state, &mut count, "java/lang/StringBuilder", "<init>", "(I)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        if i32_arg(args, 1)? < 0 {
            return Err(loader.implicit_exception("java/lang/NegativeArraySizeException", rt));
        }
        lock(state).builders.insert(handle.0, Vec::new());
        Ok(None)
    });
    reg(loader, &state, &mut count, "java/lang/StringBuilder", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).builders.insert(handle.0, Vec::new());
        Ok(None)
    });
    reg(loader, &state, &mut count, "java/lang/StringBuilder", "<init>", "(Ljava/lang/String;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = str_arg(rt, args, 1)?;
        lock(state).builders.insert(handle.0, text.encode_utf16().collect());
        Ok(None)
    });
    reg_ctx(loader, &state, &mut count, "java/lang/StringBuilder", "setLength", "(I)V", |loader, state, rt, args| {
        let builder = recv_handle(args)?;
        let length = i32_arg(args, 1)?;
        let Ok(length) = usize::try_from(length) else {
            return Err(loader.implicit_exception("java/lang/StringIndexOutOfBoundsException", rt));
        };
        let mut st = lock(state);
        let units = st.builders.get_mut(&builder.0)
            .ok_or_else(|| "StringBuilder has no initialized buffer".to_owned())?;
        if length > 128 * 1024 * 1024 || units.try_reserve(length.saturating_sub(units.len())).is_err() {
            drop(st);
            return Err(loader.implicit_exception("java/lang/OutOfMemoryError", rt));
        }
        units.resize(length, 0);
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
                4 => {
                    let unit = i32_arg(args, 1)? as u16;
                    lock(state).builders.entry(handle.0).or_default().push(unit);
                    return Ok(Some(JValue::Ref(handle)));
                }
                _ => {
                    let st = lock(state);
                    stringify(rt, &st, args.get(1).copied().unwrap_or(JValue::Null))
                }
            };
            let mut st = lock(state);
            st.builders.entry(handle.0).or_default().extend(fragment.encode_utf16());
            Ok(Some(JValue::Ref(handle)))
        });
    };
    sb_append(loader, &mut count, "(Ljava/lang/String;)Ljava/lang/StringBuilder;", 0);
    sb_append(loader, &mut count, "(I)Ljava/lang/StringBuilder;", 1);
    sb_append(loader, &mut count, "(J)Ljava/lang/StringBuilder;", 2);
    sb_append(loader, &mut count, "(Z)Ljava/lang/StringBuilder;", 3);
    sb_append(loader, &mut count, "(C)Ljava/lang/StringBuilder;", 4);
    sb_append(loader, &mut count, "(Ljava/lang/Object;)Ljava/lang/StringBuilder;", 5);
    for desc in ["([C)Ljava/lang/StringBuilder;", "([CII)Ljava/lang/StringBuilder;"] {
        reg_ctx(loader, &state, &mut count, "java/lang/StringBuilder", "append", desc, |loader, state, rt, args| {
            let target = recv_handle(args)?;
            let source = args[1].as_ref().filter(|h| !h.is_null())
                .ok_or_else(|| loader.implicit_exception("java/lang/NullPointerException", rt))?;
            let len = array_len_of(rt, source).ok_or_else(|| "expected char array".to_owned())?;
            let (offset, count) = if args.len() == 4 { (i32_arg(args, 2)?, i32_arg(args, 3)?) } else { (0, len as i32) };
            if offset < 0 || count < 0 || offset as usize + count as usize > len {
                return Err(loader.implicit_exception("java/lang/IndexOutOfBoundsException", rt));
            }
            let units = (offset as usize..offset as usize + count as usize)
                .map(|i| array_elem_of(rt, source, i).and_then(JValue::as_i32).map(|v| v as u16)
                    .ok_or_else(|| "invalid char array".to_owned()))
                .collect::<Result<Vec<_>, _>>()?;
            lock(state).builders.entry(target.0).or_default().extend(units);
            Ok(Some(JValue::Ref(target)))
        });
    }
    reg_ctx(loader, &state, &mut count, "java/lang/StringBuilder", "append", "(Ljava/lang/CharSequence;II)Ljava/lang/StringBuilder;", |loader, state, rt, args| {
        let target = recv_handle(args)?;
        let start = i32_arg(args, 2)?;
        let end = i32_arg(args, 3)?;
        let source = args[1];
        // Java offsets are UTF-16 code units. Snapshot before a self-append.
        let units: Option<Vec<u16>> = if is_null_value(source) {
            Some("null".encode_utf16().collect())
        } else if let Some(text) = heap_string(rt, source) {
            Some(text.encode_utf16().collect())
        } else {
            source.as_ref().and_then(|h| lock(state).builders.get(&h.0).cloned())
        };
        let length = match &units {
            Some(text) => text.len() as i32,
            None => loader.invoke_virtual(recv_handle(&args[1..])?, "length", "()I", &[], rt)?
                .and_then(JValue::as_i32).ok_or("CharSequence.length missing result".to_owned())?,
        };
        if start < 0 || start > end || end > length {
            return Err(loader.implicit_exception("java/lang/IndexOutOfBoundsException", rt));
        }
        let mut fragment = Vec::new();
        if let Some(text) = units {
            fragment.extend_from_slice(&text[start as usize..end as usize]);
        } else {
            let sequence = recv_handle(&args[1..])?;
            for index in start..end {
                let unit = loader.invoke_virtual(sequence, "charAt", "(I)C", &[JValue::I32(index)], rt)?
                    .and_then(JValue::as_i32).ok_or("CharSequence.charAt missing result".to_owned())?;
                fragment.push(unit as u16);
            }
        }
        lock(state).builders.entry(target.0).or_default().extend(fragment);
        Ok(Some(JValue::Ref(target)))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/StringBuilder", "charAt", "(I)C", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)? as usize;
        let unit = lock(state).builders.get(&handle.0).and_then(|t| t.get(index)).copied()
            .ok_or_else(|| loader.implicit_exception("java/lang/StringIndexOutOfBoundsException", rt))?;
        Ok(Some(JValue::I32(i32::from(unit))))
    });
    reg(loader, &state, &mut count, "java/lang/StringBuilder", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = lock(state).builders.get(&handle.0).cloned().unwrap_or_default();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(String::from_utf16_lossy(&text)))))
    });
    reg(loader, &state, &mut count, "java/lang/StringBuilder", "length", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let len = lock(state).builders.get(&handle.0).map_or(0, Vec::len);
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
    reg(loader, &state, &mut count, "java/lang/Math", "min", "(DD)D", |_, _, args| {
        Ok(Some(JValue::F64(f64_arg(args, 0)?.min(f64_arg(args, 1)?))))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "max", "(DD)D", |_, _, args| {
        Ok(Some(JValue::F64(f64_arg(args, 0)?.max(f64_arg(args, 1)?))))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "min", "(FF)F", |_, _, args| {
        Ok(Some(JValue::F64(f64::from(f32_arg(args, 0)?.min(f32_arg(args, 1)?)))))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "max", "(FF)F", |_, _, args| {
        Ok(Some(JValue::F64(f64::from(f32_arg(args, 0)?.max(f32_arg(args, 1)?)))))
    });
    let math_d = |loader: &mut ModClassLoader, count: &mut usize, name: &str, kind: u8| {
        for owner in ["java/lang/Math", "java/lang/StrictMath"] {
            reg(loader, &state, count, owner, name, "(D)D", move |_, _, args| {
                let value = match args.first() {
                    Some(JValue::F64(float_value)) => *float_value,
                    Some(JValue::I32(int_value)) => f64::from(*int_value),
                    Some(JValue::I64(long_value)) => *long_value as f64,
                    slot => return Err(format!("Math arg not double: {slot:?}")),
                };
                let out = match kind {
                    0 => value.floor(),
                    1 => value.ceil(),
                    2 => value.sqrt(),
                    3 => value.sin(),
                    4 => value.cos(),
                    5 => value.tan(),
                    6 => value.asin(),
                    7 => value.acos(),
                    8 => value.atan(),
                    9 => value.exp(),
                    10 => value.ln(),
                    11 => value.log10(),
                    12 => value.cbrt(),
                    13 => value.sinh(),
                    14 => value.cosh(),
                    15 => value.tanh(),
                    _ => value.round_ties_even(),
                };
                Ok(Some(JValue::F64(out)))
            });
        }
    };
    math_d(loader, &mut count, "floor", 0);
    math_d(loader, &mut count, "ceil", 1);
    math_d(loader, &mut count, "sqrt", 2);
    math_d(loader, &mut count, "sin", 3);
    math_d(loader, &mut count, "cos", 4);
    math_d(loader, &mut count, "tan", 5);
    math_d(loader, &mut count, "asin", 6);
    math_d(loader, &mut count, "acos", 7);
    math_d(loader, &mut count, "atan", 8);
    math_d(loader, &mut count, "exp", 9);
    math_d(loader, &mut count, "log", 10);
    math_d(loader, &mut count, "log10", 11);
    math_d(loader, &mut count, "cbrt", 12);
    math_d(loader, &mut count, "sinh", 13);
    math_d(loader, &mut count, "cosh", 14);
    math_d(loader, &mut count, "tanh", 15);
    math_d(loader, &mut count, "rint", 16);
    for owner in ["java/lang/Math", "java/lang/StrictMath"] {
        reg(loader, &state, &mut count, owner, "atan2", "(DD)D", |_, _, args| {
            Ok(Some(JValue::F64(f64_arg(args, 0)?.atan2(f64_arg(args, 1)?))))
        });
        reg(loader, &state, &mut count, owner, "hypot", "(DD)D", |_, _, args| {
            Ok(Some(JValue::F64(f64_arg(args, 0)?.hypot(f64_arg(args, 1)?))))
        });
        reg(loader, &state, &mut count, owner, "pow", "(DD)D", |_, _, args| {
            Ok(Some(JValue::F64(f64_arg(args, 0)?.powf(f64_arg(args, 1)?))))
        });
    }
    reg(loader, &state, &mut count, "java/lang/Math", "abs", "(D)D", |_, _, args| {
        Ok(Some(JValue::F64(f64_arg(args, 0)?.abs())))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "abs", "(F)F", |_, _, args| {
        Ok(Some(JValue::F64(f64_arg(args, 0)?.abs())))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "round", "(D)J", |_, _, args| {
        let value = f64_arg(args, 0)?;
        let out = if value.is_nan() { 0_i64 } else { (value + 0.5).floor() as i64 };
        Ok(Some(JValue::I64(out)))
    });
    reg(loader, &state, &mut count, "java/lang/Math", "round", "(F)I", |_, _, args| {
        let value = f64_arg(args, 0)?;
        let out = if value.is_nan() { 0_i32 } else { (value + 0.5).floor() as i32 };
        Ok(Some(JValue::I32(out)))
    });
    for (name, quotient) in [("floorDiv", true), ("floorMod", false)] {
        reg_ctx(loader, &state, &mut count, "java/lang/Math", name, "(II)I", move |loader, _, rt, args| {
            let x = i32_arg(args, 0)?;
            let y = i32_arg(args, 1)?;
            if y == 0 {
                return Err(loader.implicit_exception("java/lang/ArithmeticException", rt));
            }
            // Java rounds toward negative infinity even for negative divisors.
            let rem = x.wrapping_rem(y);
            let adjust = rem != 0 && (x ^ y) < 0;
            let result = if quotient {
                x.wrapping_div(y) - i32::from(adjust)
            } else if adjust {
                rem + y
            } else {
                rem
            };
            Ok(Some(JValue::I32(result)))
        });
    }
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
        Ok(Some(boolean_constant(rt, &mut lock(state), i32_arg(args, 0)? != 0)))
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
    reg_ctx(loader, &state, &mut count, "java/util/Objects", "requireNonNull", "(Ljava/lang/Object;)Ljava/lang/Object;", |loader, _, rt, args| {
        match args.first() {
            Some(JValue::Null) | None => Err(loader.implicit_exception("java/lang/NullPointerException", rt)),
            Some(JValue::Ref(handle)) if handle.is_null() => Err(loader.implicit_exception("java/lang/NullPointerException", rt)),
            Some(value) => Ok(Some(*value)),
        }
    });
    reg_ctx(loader, &state, &mut count, "java/util/Objects", "requireNonNull", "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/Object;", |loader, _, rt, args| {
        match args.first() {
            Some(JValue::Null) | None => Err(loader.implicit_exception("java/lang/NullPointerException", rt)),
            Some(JValue::Ref(handle)) if handle.is_null() => Err(loader.implicit_exception("java/lang/NullPointerException", rt)),
            Some(value) => Ok(Some(*value)),
        }
    });
    object_equality::register(loader, &state, &mut count);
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
    reg_ctx(loader, &state, &mut count, "java/util/Optional", "of", "(Ljava/lang/Object;)Ljava/util/Optional;", |loader, state, rt, args| {
        let value = args.first().copied().unwrap_or(JValue::Null);
        if is_null_value(value) {
            return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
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
    reg_ctx(loader, &state, &mut count, "java/util/Optional", "get", "()Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        match lock(state).optionals.get(&handle.0) {
            Some(Some(value)) => Ok(Some(*value)),
            _ => Err(loader.implicit_exception("java/util/NoSuchElementException", rt)),
        }
    });
    reg(loader, &state, &mut count, "java/util/Optional", "orElse", "(Ljava/lang/Object;)Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        match lock(state).optionals.get(&handle.0) {
            Some(Some(value)) => Ok(Some(*value)),
            _ => Ok(args.get(1).copied()),
        }
    });

    // Keep the host list and indexed writes in the same storage. The JDK
    // ArrayList bytecode expects elementData, which host lists do not have.
    for owner in ["java/util/ArrayList", "java/util/List"] {
        reg_ctx(loader, &state, &mut count, owner, "add", "(ILjava/lang/Object;)V", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let index = i32_arg(args, 1)?;
            let value = *args.get(2).ok_or_else(|| "missing list element".to_owned())?;
            let mut st = lock(state);
            let list = st.lists.get_mut(&handle.0).ok_or_else(|| "indexed add on non-list".to_owned())?;
            if index < 0 || index as usize > list.len() {
                drop(st);
                return Err(loader.implicit_exception("java/lang/IndexOutOfBoundsException", rt));
            }
            list.insert(index as usize, value);
            Ok(None)
        });
    }

    // ---- java/util/ArrayList + java/util/List + ConcurrentLinkedQueue (VarHandle CAS native) ----
    for owner in [
        "java/util/ArrayList",
        "java/util/List",
        "java/util/concurrent/ConcurrentLinkedQueue",
    ] {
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
        reg_ctx(loader, &state, &mut count, owner, "addAll", "(Ljava/util/Collection;)Z", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let source = args.get(1).copied().unwrap_or(JValue::Null);
            let additions = extract_collection_items(loader, state, rt, source);
            let changed = !additions.is_empty();
            lock(state).lists.entry(handle.0).or_default().extend(additions);
            Ok(Some(JValue::I32(i32::from(changed))))
        });
        reg_ctx(loader, &state, &mut count, owner, "get", "(I)Ljava/lang/Object;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let index = i32_arg(args, 1)?;
            let st = lock(state);
            let list = st.lists.get(&handle.0).ok_or_else(|| "get on non-list".to_owned())?;
            usize::try_from(index).ok().and_then(|i| list.get(i))
                .copied()
                .ok_or_else(|| loader.implicit_exception("java/lang/IndexOutOfBoundsException", rt))
                .map(Some)
        });
        reg_ctx(loader, &state, &mut count, owner, "set", "(ILjava/lang/Object;)Ljava/lang/Object;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let index = i32_arg(args, 1)?;
            let value = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let list = st.lists.get_mut(&handle.0).ok_or_else(|| "set on non-list".to_owned())?;
            let slot = usize::try_from(index).ok().and_then(|i| list.get_mut(i))
                .ok_or_else(|| loader.implicit_exception("java/lang/IndexOutOfBoundsException", rt))?;
            let old = *slot;
            *slot = value;
            Ok(Some(old))
        });
        reg(loader, &state, &mut count, owner, "subList", "(II)Ljava/util/List;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let from = i32_arg(args, 1)?;
            let to = i32_arg(args, 2)?;
            let items = {
                let st = lock(state);
                let list = st.lists.get(&handle.0).cloned().unwrap_or_default();
                let len = list.len();
                let lo = usize::try_from(from).unwrap_or(0).min(len);
                let hi = usize::try_from(to).unwrap_or(lo).clamp(lo, len);
                list[lo..hi].to_vec()
            };
            let out = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
            lock(state).lists.insert(out.0, items);
            Ok(Some(JValue::Ref(out)))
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
            lock(state).iterator_sources.insert(iter_handle.0, handle.0);
            Ok(Some(JValue::Ref(iter_handle)))
        });
        reg(loader, &state, &mut count, owner, "listIterator", "()Ljava/util/ListIterator;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let snapshot = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
            let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
            lock(state).iterators.insert(iter_handle.0, (snapshot, 0));
            lock(state).iterator_sources.insert(iter_handle.0, handle.0);
            Ok(Some(JValue::Ref(iter_handle)))
        });
        reg(loader, &state, &mut count, owner, "listIterator", "(I)Ljava/util/ListIterator;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let start = i32_arg(args, 1)?.max(0) as usize;
            let snapshot = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
            let cursor = start.min(snapshot.len());
            let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
            lock(state).iterators.insert(iter_handle.0, (snapshot, cursor));
            lock(state).iterator_sources.insert(iter_handle.0, handle.0);
            Ok(Some(JValue::Ref(iter_handle)))
        });
    }

    for owner in ["java/util/ArrayList", "java/util/List"] {
        reg_ctx(loader, &state, &mut count, owner, "indexOf", "(Ljava/lang/Object;)I", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let needle = *args.get(1).ok_or_else(|| "indexOf missing argument".to_owned())?;
            let len = lock(state).lists.get(&handle.0).ok_or_else(|| "indexOf on non-list".to_owned())?.len();
            for index in 0..len {
                // Release the lock before equals. It can re-enter the list and
                // replace a later element, which the next comparison must see.
                let item = lock(state).lists.get(&handle.0)
                    .and_then(|list| list.get(index)).copied().unwrap_or(JValue::Null);
                let matched = if is_null_value(needle) {
                    is_null_value(item)
                } else {
                    let receiver = needle.as_ref().ok_or_else(|| "indexOf expected an object".to_owned())?;
                    loader.invoke_equals(receiver, item, rt)?
                };
                if matched {
                    return Ok(Some(JValue::I32(index as i32)));
                }
            }
            Ok(Some(JValue::I32(-1)))
        });
    }

    // ---- java/util/Iterator + java/util/ListIterator ----
    for iter_owner in ["java/util/Iterator", "java/util/ListIterator"] {
        reg(loader, &state, &mut count, iter_owner, "hasNext", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let has = st.iterators.get(&handle.0).is_some_and(|(items, cursor)| *cursor < items.len());
            Ok(Some(JValue::I32(i32::from(has))))
        });
        reg_ctx(loader, &state, &mut count, iter_owner, "next", "()Ljava/lang/Object;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let entry = st.iterators.get_mut(&handle.0).ok_or_else(|| "next on non-iterator".to_owned())?;
            let value = entry.0.get(entry.1).copied().ok_or_else(|| loader.implicit_exception("java/util/NoSuchElementException", rt))?;
            entry.1 += 1;
            if st.services.iterators.contains(&handle.0) {
                drop(st);
                return service_loader::cached(loader, state, rt, value).map(Some);
            }
            Ok(Some(value))
        });
    }
    reg(loader, &state, &mut count, "java/util/ListIterator", "hasPrevious", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let has = st.iterators.get(&handle.0).is_some_and(|(_, cursor)| *cursor > 0);
        Ok(Some(JValue::I32(i32::from(has))))
    });
    reg_ctx(loader, &state, &mut count, "java/util/ListIterator", "previous", "()Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let entry = st.iterators.get_mut(&handle.0).ok_or_else(|| "previous on non-iterator".to_owned())?;
        if entry.1 == 0 {
            return Err(loader.implicit_exception("java/util/NoSuchElementException", rt));
        }
        entry.1 -= 1;
        let value = entry.0.get(entry.1).copied().ok_or_else(|| loader.implicit_exception("java/util/NoSuchElementException", rt))?;
        Ok(Some(value))
    });
    reg(loader, &state, &mut count, "java/util/ListIterator", "nextIndex", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let idx = lock(state).iterators.get(&handle.0).map_or(0, |(_, cursor)| *cursor as i32);
        Ok(Some(JValue::I32(idx)))
    });
    reg(loader, &state, &mut count, "java/util/ListIterator", "previousIndex", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let idx = lock(state).iterators.get(&handle.0).map_or(-1, |(_, cursor)| *cursor as i32 - 1);
        Ok(Some(JValue::I32(idx)))
    });

    // Util.make invokes the supplied code exactly once. Keep exceptions and
    // partial mutations visible, including those from a captured lambda.
    reg_ctx(loader, &state, &mut count, "net/minecraft/Util", "make", "(Ljava/util/function/Supplier;)Ljava/lang/Object;", |loader, _, rt, args| {
        let [supplier] = args else { return Err("Util.make requires a supplier".to_owned().into()); };
        let Some(handle) = supplier.as_ref().filter(|h| !h.is_null()) else {
            return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
        };
        loader.invoke_virtual(handle, "get", "()Ljava/lang/Object;", &[], rt)
    });
    reg_ctx(loader, &state, &mut count, "net/minecraft/Util", "make", "(Ljava/lang/Object;Ljava/util/function/Consumer;)Ljava/lang/Object;", |loader, _, rt, args| {
        let [value, consumer] = args else { return Err("Util.make requires an object and consumer".to_owned().into()); };
        if is_null_value(*consumer) {
            return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
        }
        invoke_consumer(loader, rt, *consumer, *value)?;
        Ok(Some(*value))
    });


    default_nbt::register(loader, &state, &mut count);
    default_pack2::register(loader, &state, &mut count);
    default_registries::register(loader, &state, &mut count);
    default_runtime::register(loader, &state, &mut count);
    register_pack4_shims(loader, &state, &mut count);
    register_wave2_shims(loader, &state, &mut count);
    mod_metadata::register(loader, &state, &mut count);

    (count, state)
}
