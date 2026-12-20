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

    // ---- net/minecraft/resources/ResourceLocation ----
    block_properties::register(loader, &state, &mut count);
    class_initialization::register(loader, &state, &mut count);
    class_loading::register(loader, &state, &mut count);
    constant_pool::register(loader, &state, &mut count);
    data_component_type::register(loader, &state, &mut count);
    deferred_helpers::register(loader, &state, &mut count);
    field_handles::register(loader, &state, &mut count);
    heap_buffer::register(loader, &state, &mut count);
    id_resolver::register(loader, &state, &mut count);
    java_logging::register(loader, &state, &mut count);
    location_methods::register(loader, &state, &mut count);
    payload_type::register(loader, &state, &mut count);
    public_fields::register(loader, &state, &mut count);
    reflected_factory::register(loader, &state, &mut count);
    reflected_fields::register(loader, &state, &mut count);
    codec_providers::register(loader, &state, &mut count);
    registry_codecs::register(loader, &state, &mut count);
    registry_holders::register(loader, &state, &mut count);
    sound_events::register(loader, &state, &mut count);
    registry_set_builder::register(loader, &state, &mut count);
    reg_ctx(loader, &state, &mut count, "net/minecraft/resources/ResourceLocation", "fromNamespaceAndPath", "(Ljava/lang/String;Ljava/lang/String;)Lnet/minecraft/resources/ResourceLocation;", |loader, state, rt, args| {
        let namespace = str_arg(rt, args, 0)?;
        let path = str_arg(rt, args, 1)?;
        if !valid_location(&namespace, &path) {
            return Err(loader.implicit_exception("net/minecraft/ResourceLocationException", rt));
        }
        let mut st = lock(state);
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg_ctx(loader, &state, &mut count, "net/minecraft/resources/ResourceLocation", "parse", "(Ljava/lang/String;)Lnet/minecraft/resources/ResourceLocation;", |loader, state, rt, args| {
        let (namespace, path) = parse_location(&str_arg(rt, args, 0)?);
        if !valid_location(&namespace, &path) {
            return Err(loader.implicit_exception("net/minecraft/ResourceLocationException", rt));
        }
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
    // EnumProperty calls StringRepresentable through an interface. External
    // direction constants keep a stable name alongside the numeric id.
    for method in ["getName", "getSerializedName"] {
        reg(loader, &state, &mut count, "net/minecraft/core/Direction", method, "()Ljava/lang/String;", |_, rt, args| {
            let direction = recv_handle(args)?;
            let label = rt.heap.get_field(direction, 1)
                .map_err(|err| format!("missing direction name: {err:?}"))?;
            Ok(Some(label))
        });
    }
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
    for desc in [
        "(Lnet/minecraft/world/item/Item;)V",
        "(Lnet/minecraft/world/item/Item;I)V",
        "(Lnet/minecraft/world/level/ItemLike;)V",
        "(Lnet/minecraft/world/level/ItemLike;I)V",
        "(Lnet/minecraft/core/Holder;)V",
    ] {
        reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "<init>", desc, |state, rt, args| {
            let handle = recv_handle(args)?;
            let item = args.get(1).copied().unwrap_or(JValue::Null);
            let count = if args.len() > 2 { i32_arg(args, 2)? } else { 1 };
            let mut st = lock(state);
            set_item_count(rt, &mut st, handle, count);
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
        set_item_count(rt, &mut st, handle, current.wrapping_add(delta));
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "shrink", "(I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let delta = i32_arg(args, 1)?;
        let mut st = lock(state);
        let current = item_count(rt, &st, handle);
        set_item_count(rt, &mut st, handle, current.wrapping_sub(delta));
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "getMaxStackSize", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let item = st.item_ids.get(&handle.0).copied().unwrap_or(JValue::Null);
        let max_stack = item
            .as_ref()
            .and_then(|h| st.object_props.get(&h.0))
            .and_then(|props| props.get("max_stack_size"))
            .and_then(|value| value.as_i32())
            .unwrap_or(64);
        Ok(Some(JValue::I32(max_stack)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "getItem", "()Lnet/minecraft/world/item/Item;", |state, rt, args| {
        let handle = recv_handle(args)?;
        Ok(Some(stack_item(rt, &mut lock(state), handle)))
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
        if let Some(copied_handle) = copied.as_ref()
            && Some(copied_handle) != st.empty_stack
        {
            set_item_count(rt, &mut st, copied_handle, count_value);
        }
        Ok(Some(copied))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "is", "(Lnet/minecraft/world/item/Item;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let item = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let own = stack_item(rt, &mut st, handle);
        let equal = item_identity(rt, &st, own) == item_identity(rt, &st, item);
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/ItemStack", "get", "(Lnet/minecraft/core/component/DataComponentType;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let component = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let found = st
            .item_components
            .get(&handle.0)
            .and_then(|map| map.get(&key))
            .copied()
            .or_else(|| {
                let item = st.item_ids.get(&handle.0).copied()?;
                let item_handle = item.as_ref()?;
                let components = st.object_props.get(&item_handle.0)?.get("components").copied()?;
                let map_handle = components.as_ref()?;
                st.maps.get(&map_handle.0)?.get(&key).copied()
            });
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
        let found = st.item_components.get(&handle.0).is_some_and(|map| map.contains_key(&key))
            || (|| {
                let item = st.item_ids.get(&handle.0).copied()?;
                let item_handle = item.as_ref()?;
                let components = st.object_props.get(&item_handle.0)?.get("components").copied()?;
                let map_handle = components.as_ref()?;
                Some(st.maps.get(&map_handle.0)?.contains_key(&key))
            })()
            .unwrap_or(false);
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
            (Some(a), Some(b)) => item_stack_set::same_stack(rt, &st, a, b),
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

    // ---- net/minecraft/nbt (Pack #4 full tag model) ----
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).nbt_tags.insert(handle.0, NbtTag::Compound(HashMap::new()));
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putInt", "(Ljava/lang/String;I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = i32_arg(args, 2)?;
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::Int(value));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getInt", "(Ljava/lang/String;)I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
            NbtTag::Compound(map) => map.get(&key),
            _ => None,
        }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
            Some(NbtTag::Int(int_value)) => *int_value,
            Some(NbtTag::Short(v)) => i32::from(*v),
            Some(NbtTag::Byte(v)) => i32::from(*v),
            _ => 0,
        };
        Ok(Some(JValue::I32(value)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putString", "(Ljava/lang/String;Ljava/lang/String;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = str_arg(rt, args, 2)?;
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::String(value));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getString", "(Ljava/lang/String;)Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
            NbtTag::Compound(map) => map.get(&key),
            _ => None,
        }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
            Some(NbtTag::String(text)) => text.clone(),
            _ => String::new(),
        };
        Ok(Some(JValue::Ref(rt.heap.alloc_string(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putBoolean", "(Ljava/lang/String;Z)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = i32_arg(args, 2)? != 0;
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::Byte(i8::from(value)));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getBoolean", "(Ljava/lang/String;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = matches!(
            st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
                NbtTag::Compound(map) => map.get(&key),
                _ => None,
            }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)),
            Some(NbtTag::Byte(v)) if *v != 0
        );
        Ok(Some(JValue::I32(i32::from(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "contains", "(Ljava/lang/String;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let found = matches!(st.nbt_tags.get(&handle.0), Some(NbtTag::Compound(map)) if map.contains_key(&key));
        Ok(Some(JValue::I32(i32::from(found))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "contains", "(Ljava/lang/String;I)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let wanted = i32_arg(args, 2)? as i8;
        let st = lock(state);
        let found = st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
            NbtTag::Compound(map) => map.get(&key),
            _ => None,
        }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0))
            .is_some_and(|child| child.type_id() == wanted);
        Ok(Some(JValue::I32(i32::from(found))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "remove", "(Ljava/lang/String;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.remove(&key);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "remove", "(Ljava/lang/String;)Lnet/minecraft/nbt/Tag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let old = match st.nbt_tags.get_mut(&handle.0) {
            Some(NbtTag::Compound(map)) => map.remove(&key),
            _ => None,
        };
        Ok(Some(old.unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "put", "(Ljava/lang/String;Lnet/minecraft/nbt/Tag;)Lnet/minecraft/nbt/Tag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let stored = if value.as_ref().is_some_and(|h| st.nbt_tags.contains_key(&h.0)) {
            value
        } else if value.as_ref().is_some() {
            nbt_deep_copy(rt, &mut st, value)
        } else {
            JValue::Null
        };
        let old = match st.nbt_tags.get_mut(&handle.0) {
            Some(NbtTag::Compound(map)) => map.insert(key, stored),
            _ => None,
        };
        Ok(Some(old.unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "get", "(Ljava/lang/String;)Lnet/minecraft/nbt/Tag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let found = match st.nbt_tags.get(&handle.0) {
            Some(NbtTag::Compound(map)) => map.get(&key).copied().unwrap_or(JValue::Null),
            _ => JValue::Null,
        };
        Ok(Some(found))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "size", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let size = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Compound(map)) => map.len(),
            _ => 0,
        };
        Ok(Some(JValue::I32(size as i32)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "isEmpty", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let empty = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Compound(map)) => map.is_empty(),
            _ => true,
        };
        Ok(Some(JValue::I32(i32::from(empty))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "copy", "()Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let copied = nbt_deep_copy(rt, &mut st, JValue::Ref(handle));
        Ok(Some(copied))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getAllKeys", "()Ljava/util/Set;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let keys: Vec<String> = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Compound(map)) => map.keys().cloned().collect(),
            _ => Vec::new(),
        };
        let key_values: Vec<JValue> = keys
            .into_iter()
            .map(|key| JValue::Ref(rt.heap.alloc_string(key)))
            .collect();
        let mut st = lock(state);
        Ok(Some(alloc_hash_set(rt, &mut st, key_values)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putByte", "(Ljava/lang/String;B)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = i32_arg(args, 2)? as i8;
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::Byte(value));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getByte", "(Ljava/lang/String;)B", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
            NbtTag::Compound(map) => map.get(&key),
            _ => None,
        }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
            Some(NbtTag::Byte(v)) => *v,
            _ => 0,
        };
        Ok(Some(JValue::I32(i32::from(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putShort", "(Ljava/lang/String;S)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = i32_arg(args, 2)? as i16;
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::Short(value));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getShort", "(Ljava/lang/String;)S", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
            NbtTag::Compound(map) => map.get(&key),
            _ => None,
        }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
            Some(NbtTag::Short(v)) => i32::from(*v),
            _ => 0,
        };
        Ok(Some(JValue::I32(value)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putLong", "(Ljava/lang/String;J)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = i64_arg(args, 2)?;
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::Long(value));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getLong", "(Ljava/lang/String;)J", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
            NbtTag::Compound(map) => map.get(&key),
            _ => None,
        }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
            Some(NbtTag::Long(v)) => *v,
            _ => 0,
        };
        Ok(Some(JValue::I64(value)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putFloat", "(Ljava/lang/String;F)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = f32_arg(args, 2)?;
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::Float(value));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getFloat", "(Ljava/lang/String;)F", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
            NbtTag::Compound(map) => map.get(&key),
            _ => None,
        }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
            Some(NbtTag::Float(v)) => f64::from(*v),
            _ => 0.0,
        };
        Ok(Some(JValue::F64(value)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putDouble", "(Ljava/lang/String;D)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let value = f64_arg(args, 2)?;
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::Double(value));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getDouble", "(Ljava/lang/String;)D", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let value = match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
            NbtTag::Compound(map) => map.get(&key),
            _ => None,
        }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
            Some(NbtTag::Double(v)) => *v,
            Some(NbtTag::Float(v)) => f64::from(*v),
            _ => 0.0,
        };
        Ok(Some(JValue::F64(value)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putUUID", "(Ljava/lang/String;Ljava/util/UUID;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let uuid_handle = args.get(2).and_then(|v| v.as_ref()).ok_or_else(|| "putUUID uuid missing".to_owned())?;
        let mut st = lock(state);
        let (msb, lsb) = uuid_bits(&st, uuid_handle).ok_or_else(|| "putUUID arg not UUID".to_owned())?;
        let parts = vec![
            (msb >> 32) as i32,
            msb as i32,
            (lsb >> 32) as i32,
            lsb as i32,
        ];
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::IntArray(parts));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getUUID", "(Ljava/lang/String;)Ljava/util/UUID;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let parts = match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
            NbtTag::Compound(map) => map.get(&key),
            _ => None,
        }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
            Some(NbtTag::IntArray(values)) if values.len() == 4 => values.clone(),
            _ => vec![0, 0, 0, 0],
        };
        let msb = ((parts[0] as u32 as u64) << 32 | parts[1] as u32 as u64) as i64;
        let lsb = ((parts[2] as u32 as u64) << 32 | parts[3] as u32 as u64) as i64;
        Ok(Some(alloc_uuid(rt, &mut st, msb, lsb)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putIntArray", "(Ljava/lang/String;[I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut values = Vec::new();
        if let Some(array) = args.get(2).and_then(|v| v.as_ref()) {
            let len = array_len_of(rt, array).unwrap_or(0);
            for index in 0..len {
                values.push(array_elem_of(rt, array, index).and_then(|v| v.as_i32()).unwrap_or(0));
            }
        }
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::IntArray(values));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getIntArray", "(Ljava/lang/String;)[I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let values = {
            let st = lock(state);
            match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
                NbtTag::Compound(map) => map.get(&key),
                _ => None,
            }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
                Some(NbtTag::IntArray(values)) => values.clone(),
                _ => Vec::new(),
            }
        };
        let array = rt.heap.alloc_int_array(values.len());
        for (index, value) in values.iter().enumerate() {
            let _ = rt.heap.int_array_set(array, index, *value);
        }
        Ok(Some(JValue::Ref(array)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putByteArray", "(Ljava/lang/String;[B)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut values = Vec::new();
        if let Some(array) = args.get(2).and_then(|v| v.as_ref()) {
            let len = array_len_of(rt, array).unwrap_or(0);
            for index in 0..len {
                values.push(array_elem_of(rt, array, index).and_then(|v| v.as_i32()).unwrap_or(0) as i8);
            }
        }
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::ByteArray(values));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getByteArray", "(Ljava/lang/String;)[B", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let values = {
            let st = lock(state);
            match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
                NbtTag::Compound(map) => map.get(&key),
                _ => None,
            }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
                Some(NbtTag::ByteArray(values)) => values.clone(),
                _ => Vec::new(),
            }
        };
        let array_values: Vec<JValue> = values.iter().map(|v| JValue::I32(i32::from(*v))).collect();
        Ok(Some(alloc_object_array(rt, &array_values)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "putLongArray", "(Ljava/lang/String;[J)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut values = Vec::new();
        if let Some(array) = args.get(2).and_then(|v| v.as_ref()) {
            let len = array_len_of(rt, array).unwrap_or(0);
            for index in 0..len {
                values.push(array_elem_of(rt, array, index).and_then(|v| v.as_i64()).unwrap_or(0));
            }
        }
        let mut st = lock(state);
        let child = alloc_nbt_tag(rt, &mut st, NbtTag::LongArray(values));
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getLongArray", "(Ljava/lang/String;)[J", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let values = {
            let st = lock(state);
            match st.nbt_tags.get(&handle.0).and_then(|tag| match tag {
                NbtTag::Compound(map) => map.get(&key),
                _ => None,
            }).and_then(|child| child.as_ref()).and_then(|child| st.nbt_tags.get(&child.0)) {
                Some(NbtTag::LongArray(values)) => values.clone(),
                _ => Vec::new(),
            }
        };
        let array_values: Vec<JValue> = values.iter().map(|v| JValue::I64(*v)).collect();
        Ok(Some(alloc_object_array(rt, &array_values)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getCompound", "(Ljava/lang/String;)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let existing = match st.nbt_tags.get(&handle.0) {
            Some(NbtTag::Compound(map)) => map.get(&key).copied(),
            _ => None,
        };
        if let Some(child) = existing
            && child.as_ref().is_some_and(|h| matches!(st.nbt_tags.get(&h.0), Some(NbtTag::Compound(_))))
        {
            return Ok(Some(child));
        }
        let child = alloc_nbt_compound(rt, &mut st);
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(Some(child))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "getList", "(Ljava/lang/String;I)Lnet/minecraft/nbt/ListTag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let existing = match st.nbt_tags.get(&handle.0) {
            Some(NbtTag::Compound(map)) => map.get(&key).copied(),
            _ => None,
        };
        if let Some(child) = existing
            && child.as_ref().is_some_and(|h| matches!(st.nbt_tags.get(&h.0), Some(NbtTag::List(_))))
        {
            return Ok(Some(child));
        }
        let child = alloc_nbt_list(rt, &mut st, Vec::new());
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.insert(key, child);
        }
        Ok(Some(child))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "merge", "(Lnet/minecraft/nbt/CompoundTag;)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let other_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "merge other missing".to_owned())?;
        let mut st = lock(state);
        let other = match st.nbt_tags.get(&other_handle.0).cloned() {
            Some(NbtTag::Compound(map)) => map,
            _ => HashMap::new(),
        };
        for (key, value) in other {
            let copied = nbt_deep_copy(rt, &mut st, value);
            if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
                map.insert(key, copied);
            }
        }
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = nbt_stringify(&lock(state), JValue::Ref(handle));
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/CompoundTag", "hashCode", "()I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = nbt_stringify(&lock(state), JValue::Ref(handle));
        let _ = rt;
        Ok(Some(JValue::I32(java_hash(&text))))
    });

    // ---- ListTag / primitive tags / Tag ----
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).nbt_tags.insert(handle.0, NbtTag::List(Vec::new()));
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "add", "(Ljava/lang/Object;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let value = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let stored = nbt_wrap_value(rt, &mut st, value);
        if let Some(NbtTag::List(items)) = st.nbt_tags.get_mut(&handle.0) {
            items.push(stored);
        }
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "size", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let size = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items.len(),
            _ => 0,
        };
        Ok(Some(JValue::I32(size as i32)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "isEmpty", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let empty = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items.is_empty(),
            _ => true,
        };
        Ok(Some(JValue::I32(i32::from(empty))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "get", "(I)Lnet/minecraft/nbt/Tag;", |state, _, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)?;
        let value = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items
                .get(usize::try_from(index).unwrap_or(usize::MAX))
                .copied()
                .unwrap_or(JValue::Null),
            _ => JValue::Null,
        };
        Ok(Some(value))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "getCompound", "(I)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)? as usize;
        let mut st = lock(state);
        let existing = match st.nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items.get(index).copied(),
            _ => None,
        };
        if let Some(child) = existing
            && child.as_ref().is_some_and(|h| matches!(st.nbt_tags.get(&h.0), Some(NbtTag::Compound(_))))
        {
            return Ok(Some(child));
        }
        Ok(Some(alloc_nbt_compound(rt, &mut st)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "getString", "(I)Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)?;
        let resolved = {
            let st = lock(state);
            match st.nbt_tags.get(&handle.0) {
                Some(NbtTag::List(items)) => items
                    .get(usize::try_from(index).unwrap_or(usize::MAX))
                    .and_then(|item| item.as_ref())
                    .and_then(|h| st.nbt_tags.get(&h.0))
                    .map(|tag| match tag {
                        NbtTag::String(text) => text.clone(),
                        NbtTag::Byte(v) => v.to_string(),
                        NbtTag::Short(v) => v.to_string(),
                        NbtTag::Int(v) => v.to_string(),
                        NbtTag::Long(v) => v.to_string(),
                        NbtTag::Float(v) => v.to_string(),
                        NbtTag::Double(v) => v.to_string(),
                        _ => String::new(),
                    })
                    .unwrap_or_default(),
                _ => String::new(),
            }
        };
        Ok(Some(JValue::Ref(rt.heap.alloc_string(resolved))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items.clone(),
            _ => Vec::new(),
        };
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "iterator", "()Ljava/util/Iterator;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items.clone(),
            _ => Vec::new(),
        };
        let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
        lock(state).iterators.insert(iter_handle.0, (items, 0));
        Ok(Some(JValue::Ref(iter_handle)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "clear", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        if let Some(NbtTag::List(items)) = lock(state).nbt_tags.get_mut(&handle.0) {
            items.clear();
        }
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ListTag", "copy", "()Lnet/minecraft/nbt/ListTag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let copied = nbt_deep_copy(rt, &mut st, JValue::Ref(handle));
        Ok(Some(copied))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/Tag", "getId", "()B", |state, _, args| {
        let handle = recv_handle(args)?;
        let id = lock(state).nbt_tags.get(&handle.0).map_or(0, NbtTag::type_id);
        Ok(Some(JValue::I32(i32::from(id))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/Tag", "equals", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        Ok(Some(JValue::I32(i32::from(nbt_equal(&st, JValue::Ref(handle), other)))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/Tag", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = nbt_stringify(&lock(state), JValue::Ref(handle));
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    for (owner, type_name) in [
        ("net/minecraft/nbt/ByteTag", "Byte"),
        ("net/minecraft/nbt/ShortTag", "Short"),
        ("net/minecraft/nbt/IntTag", "Int"),
        ("net/minecraft/nbt/LongTag", "Long"),
        ("net/minecraft/nbt/FloatTag", "Float"),
        ("net/minecraft/nbt/DoubleTag", "Double"),
        ("net/minecraft/nbt/StringTag", "String"),
    ] {
        let _ = type_name;
        reg(loader, &state, &mut count, owner, "getId", "()B", |state, _, args| {
            let handle = recv_handle(args)?;
            let id = lock(state).nbt_tags.get(&handle.0).map_or(0, NbtTag::type_id);
            Ok(Some(JValue::I32(i32::from(id))))
        });
        reg(loader, &state, &mut count, owner, "equals", "(Ljava/lang/Object;)Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let other = args.get(1).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            Ok(Some(JValue::I32(i32::from(nbt_equal(&st, JValue::Ref(handle), other)))))
        });
    }
    reg(loader, &state, &mut count, "net/minecraft/nbt/ByteTag", "valueOf", "(Z)Lnet/minecraft/nbt/ByteTag;", |state, rt, args| {
        let value = i8::from(i32_arg(args, 0)? != 0);
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Byte(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ByteTag", "valueOf", "(B)Lnet/minecraft/nbt/ByteTag;", |state, rt, args| {
        let value = i32_arg(args, 0)? as i8;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Byte(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/ByteTag", "getAsByte", "()B", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Byte(v)) => i32::from(*v),
            _ => 0,
        };
        Ok(Some(JValue::I32(value)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/StringTag", "valueOf", "(Ljava/lang/String;)Lnet/minecraft/nbt/StringTag;", |state, rt, args| {
        let value = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::String(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/StringTag", "getAsString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let value = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::String(text)) => text.clone(),
            _ => String::new(),
        };
        Ok(Some(JValue::Ref(rt.heap.alloc_string(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/IntTag", "valueOf", "(I)Lnet/minecraft/nbt/IntTag;", |state, rt, args| {
        let value = i32_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Int(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/IntTag", "getAsInt", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Int(v)) => *v,
            _ => 0,
        };
        Ok(Some(JValue::I32(value)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/LongTag", "valueOf", "(J)Lnet/minecraft/nbt/LongTag;", |state, rt, args| {
        let value = i64_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Long(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/LongTag", "getAsLong", "()J", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Long(v)) => *v,
            _ => 0,
        };
        Ok(Some(JValue::I64(value)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/FloatTag", "valueOf", "(F)Lnet/minecraft/nbt/FloatTag;", |state, rt, args| {
        let value = f32_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Float(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/DoubleTag", "valueOf", "(D)Lnet/minecraft/nbt/DoubleTag;", |state, rt, args| {
        let value = f64_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Double(value))))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/TagParser", "parseTag", "(Ljava/lang/String;)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?;
        let mut parser = SnbtParser { bytes: text.as_bytes(), pos: 0 };
        let parsed = parser.parse_value().map_err(|err| format!("TagParser: {err}"))?;
        let mut st = lock(state);
        let value = parsed_to_nbt(rt, &mut st, &parsed);
        if let Some(handle) = value.as_ref()
            && matches!(st.nbt_tags.get(&handle.0), Some(NbtTag::Compound(_)))
        {
            return Ok(Some(value));
        }
        let compound = alloc_nbt_compound(rt, &mut st);
        if let Some(handle) = compound.as_ref() {
            st.nbt_tags.insert(handle.0, NbtTag::Compound(HashMap::new()));
        }
        Ok(Some(compound))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/NbtIo", "read", "(Ljava/nio/file/Path;)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
        let path_arg = args.first().copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let path_key = path_arg
            .as_ref()
            .and_then(|h| st.files.get(&h.0).cloned())
            .unwrap_or_default();
        if let Some(existing) = st.nbt_files.get(&path_key).copied() {
            let copied = nbt_deep_copy(rt, &mut st, existing);
            return Ok(Some(copied));
        }
        Ok(Some(alloc_nbt_compound(rt, &mut st)))
    });
    reg(loader, &state, &mut count, "net/minecraft/nbt/NbtIo", "write", "(Lnet/minecraft/nbt/CompoundTag;Ljava/nio/file/Path;)V", |state, rt, args| {
        let tag = args.first().copied().unwrap_or(JValue::Null);
        let path_arg = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let path_key = path_arg
            .as_ref()
            .and_then(|h| st.files.get(&h.0).cloned())
            .unwrap_or_default();
        let copied = nbt_deep_copy(rt, &mut st, tag);
        st.nbt_files.insert(path_key, copied);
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
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "getName", "()Ljava/lang/String;", |loader, _, rt, args| {
        let name = loader.class_name_of_object(recv_handle(args)?)
            .ok_or_else(|| "Class.getName requires a class mirror".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name.replace('/', ".")))))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "getSimpleName", "()Ljava/lang/String;", |loader, _, rt, args| {
        let name = loader.class_name_of_object(recv_handle(args)?)
            .ok_or_else(|| "Class.getSimpleName requires a class mirror".to_owned())?;
        let tail = name.rsplit(['/', '.']).next().unwrap_or(name);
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

    item_stack_set::register(loader, &state, &mut count);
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
                .is_some_and(|set| set.iter().any(|v| item_stack_set::equals(rt, &st, handle, *v, value)));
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
            let found = st.sets.get(&handle.0).is_some_and(|set| set.iter().any(|v| item_stack_set::equals(rt, &st, handle, *v, needle)));
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, &state, &mut count, owner, "remove", "(Ljava/lang/Object;)Z", |state, rt, args| {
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
            lock(state).iterator_sources.insert(iter_handle.0, handle.0);
            Ok(Some(JValue::Ref(iter_handle)))
        });
    }

    // Abstract functional interfaces have no fallback implementation.
    // Dispatch concrete receivers and captured lambdas in the loader.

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

    // The lightweight text receiver keeps its own style, but precedence,
    // inheritance and empty-style identity belong to the game's Style.applyTo.
    for owner in ["net/minecraft/network/chat/Component", "net/minecraft/network/chat/MutableComponent"] {
        reg_ctx(loader, &state, &mut count, owner, "getStyle", "()Lnet/minecraft/network/chat/Style;", |loader, state, rt, args| {
            component_style(loader, state, rt, recv_handle(args)?).map(Some)
        });
    }
    reg_ctx(loader, &state, &mut count, "net/minecraft/network/chat/MutableComponent", "withStyle",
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

    component_formatting::register(loader, &state, &mut count);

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
            set_object_prop(&mut st, handle, "detailMessage", JValue::Null);
            mirror_field(rt, handle, 0, JValue::Null);
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "<init>", "(Ljava/lang/String;)V", move |state, rt, args| {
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
        reg(loader, &state, &mut count, owner, "toArray", "()[Ljava/lang/Object;", |state, rt, args| {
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
        reg(loader, &state, &mut count, owner, "toArray", "([Ljava/lang/Object;)[Ljava/lang/Object;", |state, rt, args| {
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
        if let Err(err) = sort_values_by_comparator(loader, state, rt, &mut items, comparator) {
            if std::env::var_os("MCHYPER_TRACE_BLOCK_STATES").is_some() {
                eprintln!("Stream.sorted failed: cmp={comparator:?} items={items:?} err={err}");
            }
            return Err(err.into());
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
    reg_ctx(loader, &state, &mut count, "java/util/stream/Stream", "collect", "(Ljava/util/stream/Collector;)Ljava/lang/Object;", |loader, state, rt, args| {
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
        let delimiter = heap_string(rt, args[0]).or_else(|| lock(state).builders.get(&handle.0).map(|s| String::from_utf16_lossy(s))).unwrap_or_default();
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
            heap_string(rt, value).or_else(|| lock(state).builders.get(&handle.0).map(|s| String::from_utf16_lossy(s))).unwrap_or_default()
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

    for owner in ["net/minecraft/network/chat/Component", "net/minecraft/network/chat/MutableComponent"] {
        loader.restrict_shim_receiver(owner, &["getStyle", "setStyle", "withStyle"], SHIM_CLASS_COMPONENT);
    }
    loader.restrict_shim_receiver("net/minecraft/core/Direction", &["getName", "getSerializedName"], SHIM_CLASS_DIRECTION);

    // ---- Shim Pack #3: ResourceKey / Registry / DeferredRegister / DeferredHolder ----
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceKey", "createRegistryKey", "(Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let location = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "createRegistryKey location missing".to_owned())?;
        let mut st = lock(state);
        let (namespace, path) = st.locations.get(&location.0).cloned().ok_or_else(|| "createRegistryKey on non-ResourceLocation".to_owned())?;
        Ok(Some(alloc_resource_key(rt, &mut st, "minecraft:root".to_owned(), namespace, path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceKey", "create", "(Lnet/minecraft/resources/ResourceKey;Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let registry_key = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "ResourceKey.create registry key missing".to_owned())?;
        let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "ResourceKey.create location missing".to_owned())?;
        let mut st = lock(state);
        let registry = st.resource_keys.get(&registry_key.0).map(|key| format!("{}:{}", key.namespace, key.path))
            .ok_or_else(|| "ResourceKey.create on non-ResourceKey".to_owned())?;
        let (namespace, path) = st.locations.get(&location.0).cloned().ok_or_else(|| "ResourceKey.create location not ResourceLocation".to_owned())?;
        Ok(Some(alloc_resource_key(rt, &mut st, registry, namespace, path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceKey", "location", "()Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let (namespace, path) = st.resource_keys.get(&handle.0).map(|key| (key.namespace.clone(), key.path.clone())).ok_or_else(|| "location on non-ResourceKey".to_owned())?;
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceKey", "registry", "()Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let key = st.resource_keys.get(&handle.0).ok_or_else(|| "registry on non-ResourceKey".to_owned())?;
        let (namespace, path) = parse_location(&key.registry);
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceKey", "registryKey", "()Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let key = st.resource_keys.get(&handle.0).ok_or_else(|| "registryKey on non-ResourceKey".to_owned())?;
        let (namespace, path) = parse_location(&key.registry);
        Ok(Some(alloc_resource_key(rt, &mut st, "minecraft:root".to_owned(), namespace, path)))
    });
    reg(loader, &state, &mut count, "net/minecraft/resources/ResourceKey", "isFor", "(Lnet/minecraft/resources/ResourceKey;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let key = st.resource_keys.get(&handle.0).ok_or_else(|| "isFor on non-ResourceKey".to_owned())?;
        let other = args.get(1).and_then(|v| v.as_ref()).and_then(|h| st.resource_keys.get(&h.0))
            .ok_or_else(|| "isFor missing registry key".to_owned())?;
        Ok(Some(JValue::I32(i32::from(key.registry == format!("{}:{}", other.namespace, other.path)))))
    });
    for key_type in ["java/lang/String", "net/minecraft/resources/ResourceKey", "net/minecraft/resources/ResourceLocation"] {
        let descriptor = format!("(Lnet/minecraft/core/Registry;L{key_type};Ljava/lang/Object;)Ljava/lang/Object;");
        reg_ctx(loader, &state, &mut count, "net/minecraft/core/Registry", "register", &descriptor, move |loader, state, rt, args| {
            let [registry, key, value] = args else {
                return Err("Registry.register requires registry, key and value".to_owned().into());
            };
            let handle = |v: JValue| v.as_ref().filter(|h| !h.is_null());
            let Some((registry, key)) = handle(*registry).zip(handle(*key)) else {
                return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
            };
            let mut st = lock(state);
            let (ns, path) = match key_type {
                "java/lang/String" => parse_location(&str_arg(rt, args, 1)?),
                "net/minecraft/resources/ResourceKey" => {
                    let data = st.resource_keys.get(&key.0).ok_or_else(|| "invalid registry key".to_owned())?;
                    (data.namespace.clone(), data.path.clone())
                }
                _ => st.locations.get(&key.0).cloned().ok_or_else(|| "invalid registry location".to_owned())?,
            };
            if !valid_location(&ns, &path) {
                return Err(loader.implicit_exception("net/minecraft/ResourceLocationException", rt));
            }
            let Some(object) = handle(*value) else {
                return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
            };
            if !st.registries.contains_key(&registry.0) {
                return Err("unbound registry".to_owned().into());
            }
            if let Err(refusal) = registry_holders::bind_registration(rt, &mut st, registry, &ns, &path, *value) {
                drop(st);
                return Err(registry_holders::refusal_error(loader, rt, refusal));
            }
            let data = st.registries.get_mut(&registry.0).ok_or_else(|| "unbound registry".to_owned())?;
            let id = format!("{ns}:{path}");
            data.order.push(id.clone());
            data.by_value.insert(object.0, id.clone());
            data.entries.insert(id.clone(), *value);
            match data.id.as_str() {
                "minecraft:block" => {
                    rt.direct_blocks.insert(object.0, id.clone());
                    if let Some(builder) = rt.block_state_builders.get(&object.0)
                        && let Some(properties) = rt.state_def_builders.get(builder)
                    {
                        let defaults = rt.block_default_props.get(&object.0).cloned().unwrap_or_default();
                        rt.registered_block_states.insert(id.clone(), crate::mc_thunks::ModdedBlockStateLayout::from_properties(properties, &defaults));
                    }
                }
                "minecraft:item" => { rt.direct_items.insert(id.clone(), object.0); }
                _ => {}
            }
            rt.registry_writes.push((data.id.clone(), id));
            Ok(Some(*value))
        });
    }
    // NeoForge's RegistryBuilder constructs the receiver before setting sync
    // and tracking its key. Separate constructions can have the same key.
    let mapped = "net/minecraft/core/MappedRegistry";
    let base = "net/neoforged/neoforge/registries/BaseMappedRegistry";
    for descriptor in [
        "(Lnet/minecraft/resources/ResourceKey;Lcom/mojang/serialization/Lifecycle;)V",
        "(Lnet/minecraft/resources/ResourceKey;Lcom/mojang/serialization/Lifecycle;Z)V",
    ] {
        reg(loader, &state, &mut count, mapped, "<init>", descriptor, |state, _, args| {
            let receiver = recv_handle(args)?;
            let key = args.get(1).and_then(|value| value.as_ref())
                .ok_or_else(|| "MappedRegistry missing key".to_owned())?;
            let lifecycle = args.get(2).copied().ok_or_else(|| "MappedRegistry missing lifecycle".to_owned())?;
            let mut st = lock(state);
            let data = st.resource_keys.get(&key.0)
                .ok_or_else(|| "MappedRegistry invalid key".to_owned())?;
            let id = format!("{}:{}", data.namespace, data.path);
            let intrusive = matches!(args.get(3), Some(JValue::I32(flag)) if *flag != 0);
            st.registries.insert(receiver.0, RegistryData {
                id,
                key: Some(JValue::Ref(key)),
                holders: if intrusive {
                    registry_holders::Holders::intrusive()
                } else {
                    registry_holders::Holders::default()
                },
                ..RegistryData::default()
            });
            let props = st.object_props.entry(receiver.0).or_default();
            props.insert("registryLifecycle".to_owned(), lifecycle);
            props.insert("intrusiveHolders".to_owned(), args.get(3).copied().unwrap_or(JValue::I32(0)));
            Ok(None)
        });
    }
    for owner in [mapped, base] {
        reg(loader, &state, &mut count, owner, "setSync", "(Z)V", |state, _, args| {
            let receiver = recv_handle(args)?;
            let sync = i32_arg(args, 1)? != 0;
            lock(state).registries.get_mut(&receiver.0)
                .ok_or_else(|| "setSync on unbound registry".to_owned())?.sync = sync;
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "doesSync", "()Z", |state, _, args| {
            let receiver = recv_handle(args)?;
            let sync = lock(state).registries.get(&receiver.0)
                .ok_or_else(|| "doesSync on unbound registry".to_owned())?.sync;
            Ok(Some(JValue::I32(i32::from(sync))))
        });
    }
    for owner in [mapped, base, "net/minecraft/core/Registry", "net/minecraft/core/DefaultedRegistry"] {
        reg(loader, &state, &mut count, owner, "key", "()Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let data = st.registries.get(&handle.0).ok_or_else(|| "key on unbound registry".to_owned())?;
            if let Some(key) = data.key {
                return Ok(Some(key));
            }
            let (ns, path) = parse_location(&data.id);
            Ok(Some(alloc_resource_key(rt, &mut st, "minecraft:root".to_owned(), ns, path)))
        });
    }
    for owner in ["net/minecraft/core/Registry", "net/minecraft/core/DefaultedRegistry", mapped] {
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
                needle.as_ref().and_then(|h| reg.by_value.get(&h.0)).cloned().or_else(|| {
                    reg.order.iter().find(|key| reg.entries.get(*key) == Some(&needle)).cloned()
                })
            });
            match key_text {
                Some(text) => {
                    let (ns, path) = text.split_once(':').map(|(ns, path)| (ns.to_owned(), path.to_owned())).unwrap_or(("minecraft".to_owned(), text));
                    Ok(Some(alloc_location(rt, &mut st, ns, path)))
                }
                None => {
                    // Unregistered values still need a stable key; derive it
                    // from the object's own id/name properties when present.
                    let derived = needle
                        .as_ref()
                        .and_then(|h| st.object_props.get(&h.0))
                        .and_then(|props| props.get("id").or_else(|| props.get("registry_name")).or_else(|| props.get("name")))
                        .and_then(|value| heap_string(rt, *value));
                    let key = derived.unwrap_or_else(|| "minecraft:air".to_owned());
                    let (ns, path) = key
                        .split_once(':')
                        .map(|(ns, path)| (ns.to_owned(), path.to_owned()))
                        .unwrap_or(("minecraft".to_owned(), key));
                    Ok(Some(alloc_location(rt, &mut st, ns, path)))
                }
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

    for owner in [
        "net/minecraft/core/RegistryAccess",
        "net/minecraft/core/RegistryAccess$Frozen",
    ] {
        reg(loader, &state, &mut count, owner, "registryOrThrow", "(Lnet/minecraft/resources/ResourceKey;)Lnet/minecraft/core/Registry;", |state, rt, args| {
            let access = recv_handle(args)?;
            let key = args.get(1).and_then(|value| value.as_ref()).ok_or_else(|| "RegistryAccess.registryOrThrow key missing".to_owned())?;
            let mut st = lock(state);
            let key_data = st.resource_keys.get(&key.0).cloned().ok_or_else(|| "RegistryAccess.registryOrThrow key not ResourceKey".to_owned())?;
            let registry_id = format!("{}:{}", key_data.namespace, key_data.path);
            let prop_key = format!("registry:{registry_id}");
            if let Some(existing) = st.object_props.get(&access.0).and_then(|props| props.get(&prop_key)).copied() {
                return Ok(Some(existing));
            }
            let value = if let Some(id) = builtin_id(&registry_id) {
                builtin_registry(rt, &mut st, id)
            } else {
                let existing_handle = st.registries.iter().find(|(_, data)| data.id == registry_id).map(|(handle, _)| *handle);
                match existing_handle {
                    Some(handle) => JValue::Ref(ObjHandle(handle)),
                    None => alloc_registry(rt, &mut st, registry_id),
                }
            };
            st.object_props.entry(access.0).or_default().insert(prop_key, value);
            Ok(Some(value))
        });
    }

    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "create", "(Lnet/minecraft/core/Registry;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", |state, rt, args| {
        let registry = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "DeferredRegister.create registry missing".to_owned())?;
        let namespace = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let registry_id = st.registries.get(&registry.0).map(|reg| reg.id.clone())
            .ok_or_else(|| "DeferredRegister.create unbound registry".to_owned())?;
        Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, registry_id)))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "create", "(Lnet/minecraft/resources/ResourceKey;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", |state, rt, args| {
        let resource_key = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "DeferredRegister.create key missing".to_owned())?;
        let namespace = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let registry_id = st.resource_keys.get(&resource_key.0).map(|key| format!("{}:{}", key.namespace, key.path))
            .ok_or_else(|| "DeferredRegister.create invalid registry key".to_owned())?;
        Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, registry_id)))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "create", "(Lnet/minecraft/resources/ResourceLocation;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", |state, rt, args| {
        let loc = args.first().and_then(|v| v.as_ref());
        let namespace = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let registry_id = loc
            .and_then(|h| st.locations.get(&h.0))
            .map(|(ns, p)| format!("{ns}:{p}"))
            .unwrap_or_else(|| "minecraft:registry".to_owned());
        Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, registry_id)))
    });
    for desc in [
        "(Lnet/minecraft/resources/ResourceKey;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$DataComponents;",
        "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$DataComponents;",
    ] {
        reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "createDataComponents", desc, |state, rt, args| {
            let namespace = if args.len() >= 2 {
                str_arg(rt, args, 1)?
            } else {
                str_arg(rt, args, 0)?
            };
            let mut st = lock(state);
            Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, "minecraft:data_component_type".to_owned())))
        });
    }
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "createEntities", "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$Entities;", |state, rt, args| {
        let namespace = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, "minecraft:entity_type".to_owned())))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", "makeRegistry", "(Ljava/util/function/Consumer;)Lnet/minecraft/core/Registry;", |state, rt, args| {
        let register = recv_handle(args)?;
        let mut st = lock(state);
        let reg_id = st
            .deferred_registers
            .get(&register.0)
            .map(|d| d.registry.clone())
            .unwrap_or_else(|| "minecraft:registry".to_owned());
        Ok(Some(alloc_registry(rt, &mut st, reg_id)))
    });
    for (method, registry_id) in [("createBlocks", "minecraft:block"), ("createItems", "minecraft:item")] {
        reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", method, "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", move |state, rt, args| {
            let namespace = str_arg(rt, args, 0)?;
            let mut st = lock(state);
            Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, registry_id.to_owned())))
        });
        let desc = if method == "createBlocks" {
            "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$Blocks;"
        } else {
            "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$Items;"
        };
        reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister", method, desc, move |state, rt, args| {
            let namespace = str_arg(rt, args, 0)?;
            let mut st = lock(state);
            Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, registry_id.to_owned())))
        });
    }
    for owner in [
        "net/neoforged/neoforge/registries/DeferredRegister",
        "net/neoforged/neoforge/registries/DeferredRegister$DataComponents",
        "net/neoforged/neoforge/registries/DeferredRegister$Entities",
    ] {
        for desc in [
            "(Ljava/lang/String;Ljava/util/function/Supplier;)Lnet/neoforged/neoforge/registries/DeferredHolder;",
            "(Ljava/lang/String;Ljava/util/function/Function;)Lnet/neoforged/neoforge/registries/DeferredHolder;",
        ] {
            reg(loader, &state, &mut count, owner, "register", desc, |state, rt, args| {
                let register = recv_handle(args)?;
                let path = str_arg(rt, args, 1)?;
                let supplier = args.get(2).copied().unwrap_or(JValue::Null);
                let mut st = lock(state);
                let holder = register_deferred_holder(rt, &mut st, register, path, Some(supplier), None)?;
                Ok(Some(holder))
            });
        }
        reg(loader, &state, &mut count, owner, "register", "(Lnet/neoforged/bus/api/IEventBus;)V", |_, _, _| Ok(None));
    }
    reg(loader, &state, &mut count, "net/neoforged/neoforge/registries/DeferredRegister$DataComponents", "registerComponentType", "(Ljava/lang/String;Ljava/util/function/UnaryOperator;)Lnet/neoforged/neoforge/registries/DeferredHolder;", |state, rt, args| {
        let register = recv_handle(args)?;
        let path = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let val = JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0));
        Ok(Some(register_deferred_holder(rt, &mut st, register, path, None, Some(val))?))
    });
    for (owner, holder_owner, simple_method, props_type, default_factory) in [
        (
            "net/neoforged/neoforge/registries/DeferredRegister$Items",
            "net/neoforged/neoforge/registries/DeferredItem",
            "registerSimpleItem",
            "Lnet/minecraft/world/item/Item$Properties;",
            "item",
        ),
        (
            "net/neoforged/neoforge/registries/DeferredRegister$Blocks",
            "net/neoforged/neoforge/registries/DeferredBlock",
            "registerSimpleBlock",
            "Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;",
            "block",
        ),
    ] {
        let register_desc = format!("(Ljava/lang/String;Ljava/util/function/Supplier;)L{holder_owner};");
        let simple_desc = format!("(Ljava/lang/String;)L{holder_owner};");
        let simple_props_desc = format!("(Ljava/lang/String;{props_type})L{holder_owner};");
        let simple_supplier_desc = format!("(Ljava/lang/String;Ljava/util/function/Supplier;)L{holder_owner};");
        reg(loader, &state, &mut count, owner, "register", &register_desc, move |state, rt, args| {
            let register = recv_handle(args)?;
            let path = str_arg(rt, args, 1)?;
            let supplier = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            Ok(Some(register_deferred_holder(rt, &mut st, register, path, Some(supplier), None)?))
        });
        for desc in [&simple_desc, &simple_props_desc] {
            reg(loader, &state, &mut count, owner, simple_method, desc, move |state, rt, args| {
                let register = recv_handle(args)?;
                let path = str_arg(rt, args, 1)?;
                let mut st = lock(state);
                let value = if default_factory == "item" {
                    JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_ITEM, 0))
                } else {
                    let block_handle = rt.heap.alloc_instance(SHIM_CLASS_BLOCK, 0);
                    st.blocks_air.insert(block_handle.0, false);
                    JValue::Ref(block_handle)
                };
                Ok(Some(register_deferred_holder(rt, &mut st, register, path, None, Some(value))?))
            });
        }
        reg(loader, &state, &mut count, owner, simple_method, &simple_supplier_desc, move |state, rt, args| {
            let register = recv_handle(args)?;
            let path = str_arg(rt, args, 1)?;
            let supplier = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            Ok(Some(register_deferred_holder(rt, &mut st, register, path, Some(supplier), None)?))
        });
        reg(loader, &state, &mut count, owner, "getEntries", "()Ljava/util/Collection;", |state, rt, args| {
            let register = recv_handle(args)?;
            let entries: Vec<JValue> = lock(state).deferred_registers.get(&register.0).map(|data| data.entries.iter().map(|handle| JValue::Ref(*handle)).collect()).unwrap_or_default();
            let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
            lock(state).lists.insert(list_handle.0, entries);
            Ok(Some(JValue::Ref(list_handle)))
        });
        reg(loader, &state, &mut count, owner, "get", "()Ljava/util/function/Supplier;", |_, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, &state, &mut count, owner, "register", "(Lnet/neoforged/bus/api/IEventBus;)V", |_, _, _| Ok(None));
    }
    for owner in [
        "net/neoforged/neoforge/registries/DeferredRegister$Items",
        "net/neoforged/neoforge/registries/DeferredRegister",
    ] {
        for desc in [
            "(Ljava/lang/String;Ljava/util/function/Function;)Lnet/neoforged/neoforge/registries/DeferredItem;",
            "(Ljava/lang/String;Ljava/util/function/Function;Lnet/minecraft/world/item/Item$Properties;)Lnet/neoforged/neoforge/registries/DeferredItem;",
        ] {
            reg(loader, &state, &mut count, owner, "registerItem", desc, |state, rt, args| {
                let register = recv_handle(args)?;
                let path = str_arg(rt, args, 1)?;
                let mut st = lock(state);
                let item_val = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_ITEM, 0));
                Ok(Some(register_deferred_holder(rt, &mut st, register, path, None, Some(item_val))?))
            });
        }
        for desc in [
            "(Lnet/minecraft/core/Holder;)Lnet/neoforged/neoforge/registries/DeferredItem;",
            "(Lnet/minecraft/core/Holder;Lnet/minecraft/world/item/Item$Properties;)Lnet/neoforged/neoforge/registries/DeferredItem;",
        ] {
            reg(loader, &state, &mut count, owner, "registerSimpleBlockItem", desc, |state, rt, args| {
                let register = recv_handle(args)?;
                let block_holder = args
                    .get(1)
                    .and_then(|v| v.as_ref())
                    .ok_or_else(|| "registerSimpleBlockItem block holder missing".to_owned())?;
                let mut st = lock(state);
                let path = st
                    .deferred_holders
                    .get(&block_holder.0)
                    .map(|data| data.path.clone())
                    .ok_or_else(|| "registerSimpleBlockItem unknown block holder".to_owned())?;
                let item_val = JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_ITEM, 0));
                Ok(Some(register_deferred_holder(rt, &mut st, register, path, None, Some(item_val))?))
            });
        }
    }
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
    for owner in [
        "net/neoforged/neoforge/registries/DeferredHolder",
        "net/neoforged/neoforge/registries/DeferredItem",
        "net/neoforged/neoforge/registries/DeferredBlock",
    ] {
        loader.restrict_shim_receiver(owner, &["get", "value", "isBound", "getId", "getKey"], SHIM_CLASS_DEFERRED_HOLDER);
        reg_ctx(loader, &state, &mut count, owner, "get", "()Ljava/lang/Object;", move |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let data = lock(state).deferred_holders.get(&handle.0).cloned().ok_or_else(|| format!("{owner}.get on non-holder"))?;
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
        reg_ctx(loader, &state, &mut count, owner, "value", "()Ljava/lang/Object;", move |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let data = lock(state).deferred_holders.get(&handle.0).cloned().ok_or_else(|| format!("{owner}.value on non-holder"))?;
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
        reg(loader, &state, &mut count, owner, "isBound", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let bound = lock(state).deferred_holders.get(&handle.0).is_some_and(|data| data.bound || data.value.is_some());
            Ok(Some(JValue::I32(i32::from(bound))))
        });
        reg(loader, &state, &mut count, owner, "getId", "()Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let (namespace, path) = lock(state).deferred_holders.get(&handle.0).map(|data| (data.namespace.clone(), data.path.clone())).ok_or_else(|| "DeferredHolder.getId on non-holder".to_owned())?;
            let mut st = lock(state);
            Ok(Some(alloc_location(rt, &mut st, namespace, path)))
        });
        reg(loader, &state, &mut count, owner, "getKey", "()Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let data = lock(state).deferred_holders.get(&handle.0).cloned().ok_or_else(|| "DeferredHolder.getKey on non-holder".to_owned())?;
            let mut st = lock(state);
            Ok(Some(alloc_resource_key(rt, &mut st, data.registry, data.namespace, data.path)))
        });
    }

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
        lock(state).iterator_sources.insert(iter_handle.0, handle.0);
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
        Ok(Some(alloc_property_with_values(
            crate::classloader::SHIM_CLASS_BOOLEAN_PROPERTY,
            rt,
            &mut st,
            name,
            vec!["true".to_owned(), "false".to_owned()],
        )))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/properties/IntegerProperty", "create", "(Ljava/lang/String;II)Lnet/minecraft/world/level/block/state/properties/IntegerProperty;", |state, rt, args| {
        let name = str_arg(rt, args, 0)?;
        let min = args.get(1).and_then(|v| v.as_i32()).unwrap_or(0);
        let max = args.get(2).and_then(|v| v.as_i32()).unwrap_or(min).max(min);
        let values: Vec<String> = (min..=max.min(min.saturating_add(1024)))
            .map(|n| n.to_string())
            .collect();
        let mut st = lock(state);
        Ok(Some(alloc_property_with_values(crate::classloader::SHIM_CLASS_INTEGER_PROPERTY, rt, &mut st, name, values)))
    });
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/level/block/state/StateDefinition$Builder", "add", "([Lnet/minecraft/world/level/block/state/properties/Property;)Lnet/minecraft/world/level/block/state/StateDefinition$Builder;", |loader, state, rt, args| {
        let builder = recv_handle(args)?;
        if let Some(arr_handle) = args.get(1).and_then(|v| v.as_ref()) {
            let len = array_len_of(rt, arr_handle).unwrap_or(0);
            let mut entries = Vec::new();
            for idx in 0..len {
                let Some(JValue::Ref(prop_handle)) = array_elem_of(rt, arr_handle, idx) else {
                    if std::env::var_os("MCHYPER_TRACE_BLOCK_STATES").is_some() {
                        eprintln!("StateDefinition$Builder.add[{idx}]: null property");
                    }
                    continue;
                };
                if let Some((prop_name, values)) =
                    rt.property_possible_values.get(&prop_handle.0).cloned()
                {
                    entries.push((prop_name, values, prop_handle));
                    continue;
                }
                // Fall back to invoking real lifted Property.getName() + getPossibleValues()
                // so any vanilla or modded EnumProperty/DirectionProperty/IntegerProperty works
                // without manual property shims.
                let name_val = loader
                    .invoke_virtual(prop_handle, "getName", "()Ljava/lang/String;", &[], rt)
                    .ok()
                    .flatten();
                let Some(prop_name) = name_val.and_then(|v| heap_string(rt, v)) else {
                    continue;
                };
                let mut values = Vec::new();
                if let Ok(Some(JValue::Ref(coll_handle))) = loader.invoke_virtual(
                    prop_handle,
                    "getPossibleValues",
                    "()Ljava/util/Collection;",
                    &[],
                    rt,
                ) {
                    let raw_items: Vec<JValue> = {
                        let st = lock(state);
                        if let Some(list) = st.lists.get(&coll_handle.0) {
                            list.clone()
                        } else if let Some(set) = st.sets.get(&coll_handle.0) {
                            set.clone()
                        } else {
                            Vec::new()
                        }
                    };
                    let items = if !raw_items.is_empty() {
                        raw_items
                    } else if let Ok(Some(JValue::Ref(arr))) = loader.invoke_virtual(
                        coll_handle,
                        "toArray",
                        "()[Ljava/lang/Object;",
                        &[],
                        rt,
                    ) {
                        let n = array_len_of(rt, arr).unwrap_or(0);
                        (0..n)
                            .filter_map(|i| array_elem_of(rt, arr, i))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    for item in items {
                        let label = loader
                            .invoke_virtual(
                                prop_handle,
                                "getName",
                                "(Ljava/lang/Comparable;)Ljava/lang/String;",
                                &[item],
                                rt,
                            )
                            .ok()
                            .flatten()
                            .and_then(|v| heap_string(rt, v))
                            .unwrap_or_else(|| {
                                let st = lock(state);
                                stringify(rt, &st, item).to_ascii_lowercase()
                            });
                        values.push(label);
                    }
                }
                if !values.is_empty() {
                    rt.property_possible_values
                        .insert(prop_handle.0, (prop_name.clone(), values.clone()));
                    entries.push((prop_name, values, prop_handle));
                }
            }
            let target = rt.state_def_builders.entry(builder.0).or_default();
            let mut st = lock(state);
            let captured = st.state_builder_properties.entry(builder.0).or_default();
            for (prop_name, values, property) in entries {
                captured.insert(prop_name.clone(), property);
                target.insert(prop_name, values);
            }
        }
        Ok(Some(JValue::Ref(builder)))
    });
    for desc in ["()Lnet/minecraft/world/level/block/state/StateHolder;", "()Lnet/minecraft/world/level/block/state/BlockState;"] {
        reg(loader, &state, &mut count, "net/minecraft/world/level/block/state/StateDefinition", "any", desc, |state, _, args| {
            let value = object_prop_get(&lock(state), recv_handle(args)?, "first_state");
            if is_null_value(value) { return Err("StateDefinition.any on an uninitialized definition".into()) }
            Ok(Some(value))
        });
    }
    state_properties::register(loader, &state, &mut count);
    for owner in ["net/minecraft/world/level/block/Block", "net/minecraft/world/level/block/state/BlockBehaviour"] {
        reg_ctx(loader, &state, &mut count, owner, "<init>", "(Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;)V", move |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let props = args.get(1).copied().ok_or_else(|| "missing block properties".to_owned())?;
            if is_null_value(props) {
                return Err(loader.implicit_exception("java/lang/NullPointerException", rt));
            }
            if !props.as_ref().is_some_and(|h| loader.is_instance_of_name(h, "net/minecraft/world/level/block/state/BlockBehaviour$Properties", rt)) {
                return Err("expected BlockBehaviour.Properties".to_owned().into());
            }
            loader.set_instance_field_by_name(handle, "properties", props, rt);
            lock(state).object_props.entry(handle.0).or_default().insert("properties".into(), props);
            if owner == "net/minecraft/world/level/block/Block" && loader.is_instance_of_name(handle, owner, rt) {
                state_properties::initialize_block_states(loader, state, rt, handle)?;
            }
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "registerDefaultState", "(Lnet/minecraft/world/level/block/state/BlockState;)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let state_value = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let mut prop_map = HashMap::new();
            if let Some(state_handle) = state_value.as_ref()
                && let Some(data) = st.block_states.get_mut(&state_handle.0)
            {
                data.block = JValue::Ref(handle);
                let props_snapshot = data.props.clone();
                for (prop_name, prop_ref, prop_val) in props_snapshot {
                    let clean_name = prop_name
                        .strip_prefix("prop:")
                        .unwrap_or(&prop_name)
                        .to_owned();
                    let label = state_properties::saved_label(&st, prop_ref, prop_val)
                        .map(str::to_owned).unwrap_or_else(|| property_value_name(rt, &st, prop_val));
                    prop_map.insert(clean_name, label);
                }
            }
            if !prop_map.is_empty() {
                rt.block_default_props.insert(handle.0, prop_map);
            }
            st.object_props
                .entry(handle.0)
                .or_default()
                .insert("default_state".to_owned(), state_value);
            Ok(None)
        });
        reg(loader, &state, &mut count, owner, "defaultBlockState", "()Lnet/minecraft/world/level/block/state/BlockState;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let stored = object_prop_get(&lock(state), handle, "default_state");
            if !is_null_value(stored) {
                return Ok(Some(stored));
            }
            let air = lock(state).blocks_air.get(&handle.0).copied().unwrap_or(false);
            let mut st = lock(state);
            Ok(Some(alloc_block_state(rt, &mut st, JValue::Ref(handle), air, Vec::new())))
        });
    }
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
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockState", "setValue", "(Lnet/minecraft/world/level/block/state/properties/Property;Ljava/lang/Comparable;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let property = args.get(1).copied().unwrap_or(JValue::Null);
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        if let Some(h) = property.as_ref() {
            state_properties::label(loader, state, rt, h, value)?;
        }
        let lifted_prop_name = property
            .as_ref()
            .and_then(|h| loader.get_instance_field_by_name(h, "name", rt))
            .and_then(|v| heap_string(rt, v));
        let mut st = lock(state);
        if let (Some(h), Some(name)) = (property.as_ref(), lifted_prop_name) {
            st.properties.entry(h.0).or_insert(name);
        }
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
        "net/minecraft/world/level/LevelReader",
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
    reg(loader, &state, &mut count, "net/minecraft/world/level/Level", "registryAccess", "()Lnet/minecraft/core/RegistryAccess;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let existing = object_prop_get(&lock(state), handle, "registry_access");
        if !is_null_value(existing) {
            return Ok(Some(existing));
        }
        let access = rt.heap.alloc_instance(ClassId::OBJECT, 0);
        let mut st = lock(state);
        st.object_props.entry(access.0).or_default().insert("level".to_owned(), JValue::Ref(handle));
        set_object_prop(&mut st, handle, "registry_access", JValue::Ref(access));
        Ok(Some(JValue::Ref(access)))
    });
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntity", "getBlockState", "()Lnet/minecraft/world/level/block/state/BlockState;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let supplied = object_prop_get(&st, handle, "block_entity_state");
        if !is_null_value(supplied) {
            return Ok(Some(supplied));
        }
        let pos = st.block_entity_positions.get(&handle.0).copied().unwrap_or(JValue::Null);
        st.block_states.entry(handle.0).or_insert_with(|| BlockStateData { block: pos, air: true, props: Vec::new() });
        Ok(Some(alloc_block_state(rt, &mut st, pos, true, Vec::new())))
    });
    block_entity_level::register(loader, &state, &mut count);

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
                let supplied = invoke_supplier(loader, rt, supplier)?;
                match supplied.as_ref().filter(|h| !h.is_null()) {
                    Some(object) => Err(loader.thrown(object, rt)),
                    None => Err(loader.implicit_exception("java/lang/NullPointerException", rt)),
                }
            }
        }
    });
    reg_ctx(loader, &state, &mut count, "java/util/Optional", "orElseThrow", "()Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        match lock(state).optionals.get(&handle.0).copied().flatten() {
            Some(value) => Ok(Some(value)),
            None => Err(loader.implicit_exception("java/util/NoSuchElementException", rt)),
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
    for (owner, desc) in [
        ("java/util/EnumSet", "()Ljava/util/EnumSet;"),
        ("java/util/HashSet", "()Ljava/util/EnumSet;"),
        ("java/util/HashSet", "()Ljava/lang/Object;"),
    ] {
        reg(loader, &state, &mut count, owner, "clone", desc, |state, rt, args| {
            let handle = recv_handle(args)?;
            let cloned = lock(state).sets.get(&handle.0).cloned().unwrap_or_default();
            let out = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
            lock(state).sets.insert(out.0, cloned);
            Ok(Some(JValue::Ref(out)))
        });
    }



    reg(loader, &state, &mut count, "net/minecraft/world/item/Item$Properties", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).object_props.entry(handle.0).or_default().insert("max_stack_size".to_owned(), JValue::I32(64));
        Ok(None)
    });
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/level/block/state/BlockBehaviour$Properties", "of", "()Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;", |loader, state, rt, _| {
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
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/item/Item", "<init>", "(Lnet/minecraft/world/item/Item$Properties;)V", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        block_properties::initialize_item(loader, state, rt, handle, args.get(1))?;
        Ok(None)
    });
    reg_ctx(loader, &state, &mut count, "net/minecraft/world/item/BlockItem", "<init>", "(Lnet/minecraft/world/level/block/Block;Lnet/minecraft/world/item/Item$Properties;)V", |loader, state, rt, args| {
        let item = recv_handle(args)?;
        let block = args.get(1).and_then(|v| v.as_ref()).filter(|h| !h.is_null())
            .ok_or_else(|| "BlockItem requires a block".to_owned())?;
        block_properties::initialize_item(loader, state, rt, item, args.get(2))?;
        rt.block_item_targets.insert(item.0, block.0);
        Ok(None)
    });
    reg(loader, &state, &mut count, "net/minecraft/world/item/BlockItem", "getBlock", "()Lnet/minecraft/world/level/block/Block;", |_, rt, args| {
        let item = recv_handle(args)?;
        let block = rt.block_item_targets.get(&item.0)
            .ok_or_else(|| "BlockItem has no block".to_owned())?;
        Ok(Some(JValue::Ref(ObjHandle(*block))))
    });

    // ---- Shim Pack #3: DataComponentType builder / TagKey / tags ----
    reg(loader, &state, &mut count, "net/minecraft/tags/TagKey", "create", "(Lnet/minecraft/resources/ResourceKey;Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/tags/TagKey;", |state, rt, args| {
        let registry_key = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "TagKey.create registry key missing".to_owned())?;
        let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "TagKey.create location missing".to_owned())?;
        tag_key(rt, &mut lock(state), registry_key, location).map(Some)
    });
    reg(loader, &state, &mut count, "net/minecraft/tags/TagKey", "location", "()Lnet/minecraft/resources/ResourceLocation;", |state, _, args| {
        let handle = recv_handle(args)?;
        let location = lock(state).tag_keys.get(&handle.0).map(|t| t.1).ok_or_else(|| "TagKey.location on non-TagKey".to_owned())?;
        Ok(Some(JValue::Ref(location)))
    });
    reg(loader, &state, &mut count, "net/minecraft/tags/TagKey", "registry", "()Lnet/minecraft/resources/ResourceKey;", |state, _, args| {
        let handle = recv_handle(args)?;
        let registry = lock(state).tag_keys.get(&handle.0).map(|t| t.0).ok_or_else(|| "TagKey registry unavailable".to_owned())?;
        Ok(Some(JValue::Ref(registry)))
    });
    for (owner, id) in [
        ("net/minecraft/tags/ItemTags", "minecraft:item"),
        ("net/minecraft/tags/BlockTags", "minecraft:block"),
        ("net/minecraft/tags/FluidTags", "minecraft:fluid"),
    ] {
        reg(loader, &state, &mut count, owner, "create", "(Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/tags/TagKey;", move |state, rt, args| {
            let location = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "TagKey.create location missing".to_owned())?;
            let mut st = lock(state);
            let registry = tag_registry(rt, &mut st, id);
            tag_key(rt, &mut st, registry, location).map(Some)
        });
    }

    // ---- Shim Pack #3: math / creative tab / level resource / packets / reflection / loader misc ----
    reg(loader, &state, &mut count, "java/lang/System", "currentTimeMillis", "()J", |_, rt, _| {
        Ok(Some(JValue::I64(rt.world.current_tick().saturating_mul(50) as i64)))
    });
    reg(loader, &state, &mut count, "java/lang/System", "nanoTime", "()J", |_, rt, _| {
        Ok(Some(JValue::I64(rt.world.current_tick().saturating_mul(50_000_000) as i64)))
    });
    reg(loader, &state, &mut count, "java/lang/System", "identityHashCode", "(Ljava/lang/Object;)I", |_, _, args| {
        let code = match args.first().copied() {
            Some(JValue::Ref(h)) => h.0,
            _ => 0,
        };
        Ok(Some(JValue::I32(code)))
    });
    reg(loader, &state, &mut count, "java/lang/System", "registerNatives", "()V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "java/lang/System", "arraycopy", "(Ljava/lang/Object;ILjava/lang/Object;II)V", |_, rt, args| {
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
    reg(loader, &state, &mut count, "net/minecraft/world/level/block/entity/BlockEntity", "<init>", "(Lnet/minecraft/world/level/block/entity/BlockEntityType;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)V", |state, rt, args| {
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
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "getSuperclass", "()Ljava/lang/Class;", |loader, _, rt, args| {
        let class_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Class.getSuperclass receiver missing".to_owned())?;
        let Some(class_name) = loader.class_name_of_object(class_handle).map(str::to_owned) else {
            return Ok(Some(JValue::Null));
        };
        match loader.superclass_of(&class_name) {
            Some(super_name) => Ok(Some(loader.class_object_for_name(&super_name, rt))),
            None => Ok(Some(JValue::Null)),
        }
    });
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "getComponentType", "()Ljava/lang/Class;", |loader, _, rt, args| {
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
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "isPrimitive", "()Z", |loader, _, _, args| {
        let class_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Class.isPrimitive receiver missing".to_owned())?;
        let is_prim = loader
            .class_name_of_object(class_handle)
            .is_some_and(|n| matches!(n, "boolean" | "byte" | "char" | "short" | "int" | "long" | "float" | "double" | "void" | "Z" | "B" | "C" | "S" | "I" | "J" | "F" | "D" | "V"));
        Ok(Some(JValue::I32(i32::from(is_prim))))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "isArray", "()Z", |loader, _, _, args| {
        let class_handle = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "Class.isArray receiver missing".to_owned())?;
        let is_arr = loader
            .class_name_of_object(class_handle)
            .is_some_and(|n| n.starts_with('['));
        Ok(Some(JValue::I32(i32::from(is_arr))))
    });
    class_modifiers::register(loader, &state, &mut count);
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "isAssignableFrom", "(Ljava/lang/Class;)Z", |loader, _, _, args| {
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
        reg(loader, &state, &mut count, "java/lang/Class", method, desc, |_, rt, _| {
            Ok(Some(alloc_object_array(rt, &[])))
        });
    }
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "getInterfaces0", "()[Ljava/lang/Class;", |loader, _, rt, args| {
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
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "initClassName", "()Ljava/lang/String;", |loader, _, rt, args| {
        let name = args
            .first()
            .and_then(|v| v.as_ref())
            .and_then(|h| loader.class_name_of_object(h).map(str::to_owned))
            .unwrap_or_else(|| "java/lang/Object".to_owned())
            .replace('/', ".");
        Ok(Some(JValue::Ref(rt.heap.alloc_string(name))))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/Class", "getPrimitiveClass", "(Ljava/lang/String;)Ljava/lang/Class;", |loader, _, rt, args| {
        let name = str_arg(rt, args, 0).unwrap_or_else(|_| "int".to_owned());
        Ok(Some(loader.class_object_for_name(&name, rt)))
    });
    reg(loader, &state, &mut count, "java/lang/Class", "getNestHost0", "()Ljava/lang/Class;", |_, _, args| {
        Ok(Some(args.first().copied().unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "java/lang/Class", "registerNatives", "()V", |_, _, _| Ok(None));
    for (method, desc) in [
        ("getEnclosingMethod0", "()[Ljava/lang/Object;"),
        ("getDeclaringClass0", "()Ljava/lang/Class;"),
        ("getSimpleBinaryName0", "()Ljava/lang/String;"),
        ("getGenericSignature0", "()Ljava/lang/String;"),
    ] {
        reg(loader, &state, &mut count, "java/lang/Class", method, desc, |_, _, _| Ok(Some(JValue::Null)));
    }
    for (method, desc) in [
        ("isRecord0", "()Z"),
        ("isHidden", "()Z"),
        ("desiredAssertionStatus0", "(Ljava/lang/Class;)Z"),
    ] {
        reg(loader, &state, &mut count, "java/lang/Class", method, desc, |_, _, _| Ok(Some(JValue::I32(0))));
    }
    reg(loader, &state, &mut count, "java/lang/Class", "getClassFileVersion0", "()I", |_, _, _| Ok(Some(JValue::I32(65))));
    reg(loader, &state, &mut count, "java/lang/Class", "getClassAccessFlagsRaw0", "()I", |_, _, _| Ok(Some(JValue::I32(1))));
    reg_ctx(loader, &state, &mut count, "jdk/internal/reflect/Reflection", "getCallerClass", "()Ljava/lang/Class;", |loader, _, rt, _| {
        let caller = loader.parent_class().map(str::to_owned);
        Ok(Some(caller.map_or(JValue::Null, |name| loader.class_object_for_name(&name, rt))))
    });
    reg(loader, &state, &mut count, "jdk/internal/reflect/Reflection", "getClassAccessFlags", "(Ljava/lang/Class;)I", |_, _, _| Ok(Some(JValue::I32(1))));
    reg(loader, &state, &mut count, "jdk/internal/reflect/Reflection", "areNestMates", "(Ljava/lang/Class;Ljava/lang/Class;)Z", |_, _, _| Ok(Some(JValue::I32(1))));
    reg(loader, &state, &mut count, "java/security/AccessController", "ensureMaterializedForStackWalk", "(Ljava/lang/Object;)V", |_, _, _| Ok(None));
    reg(loader, &state, &mut count, "java/security/AccessController", "getStackAccessControlContext", "()Ljava/security/AccessControlContext;", |_, _, _| Ok(Some(JValue::Null)));
    reg(loader, &state, &mut count, "java/security/AccessController", "getInheritedAccessControlContext", "()Ljava/security/AccessControlContext;", |_, _, _| Ok(Some(JValue::Null)));
    for desc in [
        "(Ljava/security/PrivilegedAction;)Ljava/lang/Object;",
        "(Ljava/security/PrivilegedExceptionAction;)Ljava/lang/Object;",
    ] {
        reg_ctx(loader, &state, &mut count, "java/security/AccessController", "doPrivileged", desc, |loader, _, rt, args| {
            let Some(action) = args.first().and_then(|v| v.as_ref()) else {
                return Ok(Some(JValue::Null));
            };
            loader
                .invoke_virtual(action, "run", "()Ljava/lang/Object;", &[], rt)
                .map(|opt| Some(opt.unwrap_or(JValue::Null)))
        });
    }
    for method in ["newInstance", "newArray"] {
        reg(loader, &state, &mut count, "java/lang/reflect/Array", method, "(Ljava/lang/Class;I)Ljava/lang/Object;", |_, rt, args| {
            let len = i32_arg(args, 1)?.max(0) as usize;
            let elems = vec![JValue::Null; len];
            Ok(Some(alloc_object_array(rt, &elems)))
        });
    }
    reg_ctx(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "getUnsafe", "()Ljdk/internal/misc/Unsafe;", |loader, state, rt, _| {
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
    reg_ctx(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "objectFieldOffset0", "(Ljava/lang/reflect/Field;)J", |loader, _, rt, args| {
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
    reg_ctx(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "objectFieldOffset", "(Ljava/lang/Class;Ljava/lang/String;)J", |loader, _, rt, args| {
        let cls = args.get(1).and_then(|v| v.as_ref());
        let field_name = str_arg(rt, args, 2).unwrap_or_default();
        let slot = cls
            .and_then(|h| loader.class_name_of_object(h).map(str::to_owned))
            .and_then(|cn| loader.field_slot_by_name(&cn, &field_name))
            .unwrap_or(0);
        Ok(Some(JValue::I64(slot as i64)))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "compareAndSetReference", "(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z", |_, rt, args| {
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
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "compareAndSetInt", "(Ljava/lang/Object;JII)Z", |_, rt, args| {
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
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "compareAndSetLong", "(Ljava/lang/Object;JJJ)Z", |_, rt, args| {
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
        reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;J)Ljava/lang/Object;", |_, rt, args| {
            let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
                return Ok(Some(JValue::Null));
            };
            let slot = i64_arg(args, 2)?.max(0) as usize;
            Ok(Some(rt.heap.get_field(obj, slot).unwrap_or(JValue::Null)))
        });
    }
    for method in ["putReferenceVolatile", "putReferenceRelease", "putReference"] {
        reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;JLjava/lang/Object;)V", |_, rt, args| {
            if let Some(obj) = args.get(1).and_then(|v| v.as_ref()) {
                let slot = i64_arg(args, 2)?.max(0) as usize;
                let val = args.get(3).copied().unwrap_or(JValue::Null);
                let _ = rt.heap.set_field(obj, slot, val);
            }
            Ok(None)
        });
    }
    reg(loader, &state, &mut count, "java/util/concurrent/ConcurrentLinkedQueue", "offer", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = args.get(1).copied().unwrap_or(JValue::Null);
        lock(state).lists.entry(handle.0).or_default().push(value);
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, &state, &mut count, "java/util/concurrent/ConcurrentLinkedQueue", "poll", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let list = st.lists.entry(handle.0).or_default();
        Ok(Some(if list.is_empty() { JValue::Null } else { list.remove(0) }))
    });
    reg(loader, &state, &mut count, "java/util/concurrent/ConcurrentLinkedQueue", "peek", "()Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        Ok(Some(st.lists.get(&handle.0).and_then(|l| l.first().copied()).unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "java/lang/Float", "floatToRawIntBits", "(F)I", |_, _, args| {
        Ok(Some(JValue::I32((f32_arg(args, 0)?).to_bits() as i32)))
    });
    reg(loader, &state, &mut count, "java/lang/Float", "intBitsToFloat", "(I)F", |_, _, args| {
        Ok(Some(JValue::F64(f64::from(f32::from_bits(i32_arg(args, 0)? as u32)))))
    });
    reg(loader, &state, &mut count, "java/lang/Double", "doubleToRawLongBits", "(D)J", |_, _, args| {
        Ok(Some(JValue::I64((f64_arg(args, 0)?).to_bits() as i64)))
    });
    reg(loader, &state, &mut count, "java/lang/Double", "longBitsToDouble", "(J)D", |_, _, args| {
        Ok(Some(JValue::F64(f64::from_bits(i64_arg(args, 0)? as u64))))
    });
    // This runtime enters through mod code without System.initPhase1. At
    // the VM's native bootstrap boundary publish its private property map
    // for the original VM.getSavedProperty/getSavedProperties bytecode.
    reg_ctx(loader, &state, &mut count, "jdk/internal/misc/VM", "initialize", "()V", |loader, state, rt, _| {
        let mut st = lock(state);
        system_properties(loader, &mut st, rt)?;
        let saved = st.boot_properties.ok_or_else(|| "missing VM startup properties".to_owned())?;
        loader.set_static("jdk/internal/misc/VM", "savedProps", JValue::Ref(saved));
        Ok(None)
    });
    // Java caches this at VM startup. Changing the public property must
    // not change a later Writer.newLine() or the identity of this String.
    reg_ctx(loader, &state, &mut count, "java/lang/System", "lineSeparator", "()Ljava/lang/String;", |loader, state, rt, _| {
        let mut st = lock(state);
        system_properties(loader, &mut st, rt)?;
        let separator = st.boot_properties.and_then(|saved| st.maps.get(&saved.0))
            .and_then(|values| values.get(&string_key("line.separator"))).copied()
            .ok_or_else(|| "missing startup line separator".to_owned())?;
        Ok(Some(separator))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/System", "setProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", |loader, state, rt, args| {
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
    reg_ctx(loader, &state, &mut count, "java/lang/System", "getProperties", "()Ljava/util/Properties;", |loader, state, rt, _| {
        Ok(Some(JValue::Ref(system_properties(loader, &mut lock(state), rt)?)))
    });
    for descriptor in [
        "(Ljava/lang/String;)Ljava/lang/String;",
        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
    ] {
        reg_ctx(loader, &state, &mut count, "java/lang/System", "getProperty", descriptor, |loader, state, rt, args| {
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
    reg(loader, &state, &mut count, "java/util/Properties", "getProperty", "(Ljava/lang/String;)Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = heap_string(rt, args.get(1).copied().unwrap_or(JValue::Null)).unwrap_or_default();
        let val = lock(state).maps.get(&handle.0).and_then(|m| m.get(&string_key(&key)).copied());
        Ok(Some(val.unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "java/util/Properties", "getProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = heap_string(rt, args.get(1).copied().unwrap_or(JValue::Null)).unwrap_or_default();
        let default = args.get(2).copied().unwrap_or(JValue::Null);
        let val = lock(state).maps.get(&handle.0).and_then(|m| m.get(&string_key(&key)).copied());
        Ok(Some(val.unwrap_or(default)))
    });
    reg(loader, &state, &mut count, "java/lang/Runtime", "availableProcessors", "()I", |_, _, _| {
        let cpus = std::thread::available_parallelism().map(std::num::NonZeroUsize::get).unwrap_or(4);
        Ok(Some(JValue::I32(i32::try_from(cpus).unwrap_or(4))))
    });
    reg(loader, &state, &mut count, "java/lang/Thread", "registerNatives", "()V", |_, _, _| {
        Ok(None)
    });
    stack_walker::register(loader, &state, &mut count);
    thread_groups::register(loader, &state, &mut count);
    voxel_shapes::register(loader, &state, &mut count);
    reg(loader, &state, &mut count, "java/lang/String", "intern", "()Ljava/lang/String;", |_, rt, args| {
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
        reg_ctx(loader, &state, &mut count, "org/apache/logging/log4j/util/StackLocatorUtil", "getCallerClass", desc, |loader, _, rt, _| {
            Ok(Some(loader.class_object_for_name("java/lang/Object", rt)))
        });
    }
    for desc in [
        "(Z)Lorg/apache/logging/log4j/spi/LoggerContext;",
        "(Ljava/lang/ClassLoader;Z)Lorg/apache/logging/log4j/spi/LoggerContext;",
        "(Ljava/lang/ClassLoader;ZLjava/net/URI;)Lorg/apache/logging/log4j/spi/LoggerContext;",
    ] {
        reg(loader, &state, &mut count, "org/apache/logging/log4j/LogManager", "getContext", desc, |_, rt, _| {
            Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
        });
    }
    for desc in [
        "(Ljava/lang/String;Lorg/apache/logging/log4j/Level;)V",
        "(Ljava/util/Map;)V",
        "(Ljava/lang/Class;Lorg/apache/logging/log4j/Level;)V",
    ] {
        reg(loader, &state, &mut count, "org/apache/logging/log4j/core/config/Configurator", "setLevel", desc, |_, _, _| {
            Ok(None)
        });
    }
    service_loader::register(loader, &state, &mut count);
    reg(loader, &state, &mut count, "java/nio/file/Path", "getFileSystem", "()Ljava/nio/file/FileSystem;", |state, rt, _| {
        let mut st = lock(state);
        let handle = *st.default_file_system.get_or_insert_with(|| {
            rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_FILE_SYSTEM, 0)
        });
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, &state, &mut count, "java/nio/file/FileSystems", "getDefault", "()Ljava/nio/file/FileSystem;", |state, rt, _| {
        let mut st = lock(state);
        let handle = *st.default_file_system.get_or_insert_with(|| {
            rt.heap.alloc_instance(crate::classloader::SHIM_CLASS_FILE_SYSTEM, 0)
        });
        Ok(Some(JValue::Ref(handle)))
    });
    directories::register(loader, &state, &mut count);
    path_operations::register(loader, &state, &mut count);
    system_streams::register(loader, &state, &mut count);
    reg(loader, &state, &mut count, "java/util/concurrent/atomic/AtomicLong", "VMSupportsCS8", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(1)))
    });
    for method in ["getIntVolatile", "getIntAcquire", "getInt"] {
        reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;J)I", |_, rt, args| {
            let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
                return Ok(Some(JValue::I32(0)));
            };
            let slot = i64_arg(args, 2)?.max(0) as usize;
            let val = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i32()).unwrap_or(0);
            Ok(Some(JValue::I32(val)))
        });
    }
    for method in ["putIntVolatile", "putIntRelease", "putInt"] {
        reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;JI)V", |_, rt, args| {
            if let Some(obj) = args.get(1).and_then(|v| v.as_ref()) {
                let slot = i64_arg(args, 2)?.max(0) as usize;
                let val = i32_arg(args, 3)?;
                let _ = rt.heap.set_field(obj, slot, JValue::I32(val));
            }
            Ok(None)
        });
    }
    for method in ["getLongVolatile", "getLongAcquire", "getLong"] {
        reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;J)J", |_, rt, args| {
            let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
                return Ok(Some(JValue::I64(0)));
            };
            let slot = i64_arg(args, 2)?.max(0) as usize;
            let val = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i64()).unwrap_or(0);
            Ok(Some(JValue::I64(val)))
        });
    }
    for method in ["putLongVolatile", "putLongRelease", "putLong"] {
        reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", method, "(Ljava/lang/Object;JJ)V", |_, rt, args| {
            if let Some(obj) = args.get(1).and_then(|v| v.as_ref()) {
                let slot = i64_arg(args, 2)?.max(0) as usize;
                let val = i64_arg(args, 3)?;
                let _ = rt.heap.set_field(obj, slot, JValue::I64(val));
            }
            Ok(None)
        });
    }
    for fence in ["fullFence", "loadFence", "storeFence"] {
        reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", fence, "()V", |_, _, _| {
            Ok(None)
        });
    }
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "park", "(ZJ)V", |_, _, _| {
        Ok(None)
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "unpark", "(Ljava/lang/Object;)V", |_, _, _| {
        Ok(None)
    });
    reg_ctx(loader, &state, &mut count, "jdk/internal/misc/PreviewFeatures", "isPreviewEnabled", "()Z", |loader, _, _, _| {
        Ok(Some(JValue::I32(i32::from(loader.preview_enabled()))))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "registerNatives", "()V", |_, _, _| {
        Ok(None)
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/CDS", "isDumpingClassList0", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/CDS", "isDumpingArchive0", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/CDS", "isSharingEnabled0", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/CDS", "initializeFromArchive", "(Ljava/lang/Class;)V", |_, _, _| {
        Ok(None)
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/CDS", "getRandomSeedForDumping", "()J", |_, _, _| {
        Ok(Some(JValue::I64(0)))
    });
    // HotSpot initializes Reference at VM startup. For a lazy JDK index,
    // run its original initializer before the first shared-service read.
    // The embedded VM starts after System.initPhase1. Install the JDK's own
    // accessor lazily, preserving an already installed provider.
    reg_ctx(loader, &state, &mut count, "jdk/internal/access/SharedSecrets", "getJavaLangAccess", "()Ljdk/internal/access/JavaLangAccess;", |loader, _, rt, _| {
        let owner = "jdk/internal/access/SharedSecrets";
        loader.ensure_initialized(owner, rt)?;
        if loader.get_static(owner, "javaLangAccess").is_none_or(is_null_value) {
            loader.invoke_static("java/lang/System", "setJavaLangAccess", "()V", &[], rt)?;
        }
        let access = loader.get_static(owner, "javaLangAccess").filter(|v| !is_null_value(*v))
            .ok_or_else(|| "System.setJavaLangAccess did not install a provider".to_owned())?;
        Ok(Some(access))
    });
    reg_ctx(loader, &state, &mut count, "jdk/internal/access/SharedSecrets", "getJavaLangRefAccess", "()Ljdk/internal/access/JavaLangRefAccess;", |loader, _, rt, _| {
        loader.ensure_initialized("jdk/internal/access/SharedSecrets", rt)?;
        loader.ensure_initialized("java/lang/ref/Reference", rt)?;
        let access = loader.get_static("jdk/internal/access/SharedSecrets", "javaLangRefAccess")
            .filter(|v| v.as_ref().is_some())
            .ok_or_else(|| "Reference did not install JavaLangRefAccess".to_owned())?;
        Ok(Some(access))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/ref/Reference", "get0", "()Ljava/lang/Object;", |loader, _, rt, args| {
        let handle = recv_handle(args)?;
        let slot = loader
            .field_slot("java/lang/ref/Reference", "referent", "Ljava/lang/Object;")
            .unwrap_or(0);
        Ok(Some(rt.heap.get_field(handle, slot).unwrap_or(JValue::Null)))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/ref/Reference", "refersTo0", "(Ljava/lang/Object;)Z", |loader, _, rt, args| {
        let handle = recv_handle(args)?;
        let target = args.get(1).copied().unwrap_or(JValue::Null);
        let slot = loader
            .field_slot("java/lang/ref/Reference", "referent", "Ljava/lang/Object;")
            .unwrap_or(0);
        let referent = rt.heap.get_field(handle, slot).unwrap_or(JValue::Null);
        Ok(Some(JValue::I32(i32::from(referent == target))))
    });
    reg_ctx(loader, &state, &mut count, "java/lang/ref/Reference", "clear0", "()V", |loader, _, rt, args| {
        let handle = recv_handle(args)?;
        let slot = loader
            .field_slot("java/lang/ref/Reference", "referent", "Ljava/lang/Object;")
            .unwrap_or(0);
        let _ = rt.heap.set_field(handle, slot, JValue::Null);
        Ok(None)
    });
    reg(loader, &state, &mut count, "java/lang/StringUTF16", "isBigEndian", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg(loader, &state, &mut count, "java/lang/Throwable", "fillInStackTrace", "(I)Ljava/lang/Throwable;", |_, _, args| {
        Ok(Some(args.first().copied().unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "getAndAddInt", "(Ljava/lang/Object;JI)I", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::I32(0)));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let delta = i32_arg(args, 3)?;
        let old = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i32()).unwrap_or(0);
        let _ = rt.heap.set_field(obj, slot, JValue::I32(old.wrapping_add(delta)));
        Ok(Some(JValue::I32(old)))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "getAndAddLong", "(Ljava/lang/Object;JJ)J", |state, rt, args| {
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
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "getAndSetInt", "(Ljava/lang/Object;JI)I", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::I32(0)));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let new_val = i32_arg(args, 3)?;
        let old = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i32()).unwrap_or(0);
        let _ = rt.heap.set_field(obj, slot, JValue::I32(new_val));
        Ok(Some(JValue::I32(old)))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "getAndSetLong", "(Ljava/lang/Object;JJ)J", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::I64(0)));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let new_val = i64_arg(args, 3)?;
        let old = rt.heap.get_field(obj, slot).ok().and_then(|v| v.as_i64()).unwrap_or(0);
        let _ = rt.heap.set_field(obj, slot, JValue::I64(new_val));
        Ok(Some(JValue::I64(old)))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "getAndSetReference", "(Ljava/lang/Object;JLjava/lang/Object;)Ljava/lang/Object;", |_, rt, args| {
        let Some(obj) = args.get(1).and_then(|v| v.as_ref()) else {
            return Ok(Some(JValue::Null));
        };
        let slot = i64_arg(args, 2)?.max(0) as usize;
        let new_val = args.get(3).copied().unwrap_or(JValue::Null);
        let old = rt.heap.get_field(obj, slot).ok().unwrap_or(JValue::Null);
        let _ = rt.heap.set_field(obj, slot, new_val);
        Ok(Some(old))
    });
    reg(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "arrayBaseOffset0", "(Ljava/lang/Class;)I", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });
    reg_ctx(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "arrayIndexScale0", "(Ljava/lang/Class;)I", |loader, _, rt, args| {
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
    reg_ctx(loader, &state, &mut count, "jdk/internal/misc/Unsafe", "allocateUninitializedArray", "(Ljava/lang/Class;I)Ljava/lang/Object;", |loader, _, rt, args| {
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
    reg(loader, &state, &mut count, "net/neoforged/fml/ModList", "get", "()Lnet/neoforged/fml/ModList;", |state, rt, _| {
        let mut st = lock(state);
        if st.mod_list.is_none() {
            let handle = rt.heap.alloc_instance(SHIM_CLASS_MOD_LIST, 0);
            st.mod_list = Some(JValue::Ref(handle));
        }
        Ok(Some(st.mod_list.unwrap_or(JValue::Null)))
    });
    reg(loader, &state, &mut count, "net/neoforged/fml/ModList", "getAllScanData", "()Ljava/util/List;", |state, rt, _| {
        let list = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list.0, Vec::new());
        Ok(Some(JValue::Ref(list)))
    });
    reg(loader, &state, &mut count, "net/neoforged/fml/ModList", "getModFileById", "(Ljava/lang/String;)Lnet/neoforged/neoforgespi/language/IModFileInfo;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforgespi/language/IModFileInfo", "getFile", "()Lnet/neoforged/neoforgespi/locating/IModFile;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforgespi/locating/IModFile", "getScanResult", "()Lnet/neoforged/neoforgespi/language/ModFileScanData;", |_, rt, _| {
        Ok(Some(JValue::Ref(rt.heap.alloc_instance(ClassId::OBJECT, 0))))
    });
    reg(loader, &state, &mut count, "net/neoforged/neoforgespi/language/ModFileScanData", "getAnnotations", "()Ljava/util/Set;", |state, rt, _| {
        let set = rt.heap.alloc_instance(SHIM_CLASS_HASH_SET, 0);
        lock(state).sets.insert(set.0, Vec::new());
        Ok(Some(JValue::Ref(set)))
    });
    logger_identity::register(loader, &state, &mut count);
    logging_markers::register(loader, &state, &mut count);
    netty_maps::register(loader, &state, &mut count);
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
    reg_ctx(loader, &state, &mut count, "net/neoforged/fml/loading/FMLPaths", "get", "()Ljava/nio/file/Path;", |loader, state, rt, args| {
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
                reg(loader, &state, &mut count, owner, method, desc, |_, _, _| Ok(None));
            }
        }
        for method in ["isDebugEnabled", "isTraceEnabled", "isInfoEnabled", "isWarnEnabled", "isErrorEnabled"] {
            reg(loader, &state, &mut count, owner, method, "()Z", |_, _, _| Ok(Some(JValue::I32(0))));
        }
    }
    reg(loader, &state, &mut count, "net/neoforged/bus/api/IEventBus", "addListener", "(Ljava/util/function/Consumer;)V", |state, _, args| {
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
        reg(loader, &state, &mut count, "net/neoforged/bus/api/IEventBus", "addListener", desc, move |state, _, args| {
            let handle = recv_handle(args)?;
            let listener = args.get(idx).copied().unwrap_or(JValue::Null);
            lock(state).event_bus_listeners.entry(handle.0).or_default().push(listener);
            Ok(None)
        });
    }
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
    for owner in [
        "net/minecraft/world/entity/Entity",
        "net/minecraft/world/entity/player/Player",
        "net/minecraft/world/entity/LivingEntity",
        "net/minecraft/server/level/ServerPlayer",
        "net/minecraft/world/entity/item/ItemEntity",
    ] {
        reg(loader, &state, &mut count, owner, "level", "()Lnet/minecraft/world/level/Level;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            Ok(Some(entity_level_value(rt, &mut st, handle)))
        });
    }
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

    register_pack4_shims(loader, &state, &mut count);
    register_wave2_shims(loader, &state, &mut count);
    mod_metadata::register(loader, &state, &mut count);

    (count, state)
}
