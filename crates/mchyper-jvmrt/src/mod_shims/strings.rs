//! Shims standing in for `String`.

use super::*;

pub(super) fn register(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {
    reg_ctx(loader, state, count, "java/lang/String", "charAt", "(I)C", |loader, _, rt, args| {
        let receiver = recv_handle(args)?;
        let index = i32_arg(args, 1)?;
        let text = rt.heap.java_string(receiver).map_err(|_| "charAt on non-string".to_owned())?;
        let unit = usize::try_from(index).ok().and_then(|i| text.encode_utf16().nth(i));
        unit.map(|c| Some(JValue::I32(i32::from(c))))
            .ok_or_else(|| loader.implicit_exception("java/lang/StringIndexOutOfBoundsException", rt))
    });
    reg_ctx(loader, state, count, "java/lang/String", "length", "()I", |loader, _, rt, args| {
        let receiver = recv_handle(args)?;
        let text = heap_string(rt, JValue::Ref(receiver))
            .ok_or_else(|| format!("length on non-string {:?}", loader.class_name_of_handle(receiver, rt)))?;
        Ok(Some(JValue::I32(text.encode_utf16().count() as i32)))
    });
    reg(loader, state, count, "java/lang/String", "isEmpty", "()Z", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "isEmpty on non-string".to_owned())?;
        Ok(Some(JValue::I32(i32::from(text.is_empty()))))
    });
    reg(loader, state, count, "java/lang/String", "isBlank", "()Z", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "isBlank on non-string".to_owned())?;
        Ok(Some(JValue::I32(i32::from(text.trim().is_empty()))))
    });
    reg(loader, state, count, "java/lang/String", "strip", "()Ljava/lang/String;", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "strip on non-string".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text.trim().to_owned()))))
    });
    reg(loader, state, count, "java/lang/String", "lines", "()Ljava/util/stream/Stream;", |state, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
            .ok_or_else(|| "lines on non-string".to_owned())?;
        let items: Vec<JValue> = text
            .lines()
            .map(|line| JValue::Ref(rt.heap.alloc_string(line.to_owned())))
            .collect();
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, state, count, "java/lang/String", "equals", "(Ljava/lang/Object;)Z", |state, rt, args| {
        let st = lock(state);
        let equal = values_equal(rt, &st, args.first().copied().unwrap_or(JValue::Null), args.get(1).copied().unwrap_or(JValue::Null));
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, state, count, "java/lang/String", "equalsIgnoreCase", "(Ljava/lang/String;)Z", |_, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).unwrap_or_default();
        let b = heap_string(rt, args.get(1).copied().unwrap_or(JValue::Null)).unwrap_or_default();
        Ok(Some(JValue::I32(i32::from(a.eq_ignore_ascii_case(&b) && a.to_lowercase() == b.to_lowercase()))))
    });
    reg(loader, state, count, "java/lang/String", "startsWith", "(Ljava/lang/String;)Z", |_, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "startsWith on non-string".to_owned())?;
        let b = str_arg(rt, args, 1)?;
        Ok(Some(JValue::I32(i32::from(a.starts_with(&b)))))
    });
    reg(loader, state, count, "java/lang/String", "endsWith", "(Ljava/lang/String;)Z", |_, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "endsWith on non-string".to_owned())?;
        let b = str_arg(rt, args, 1)?;
        Ok(Some(JValue::I32(i32::from(a.ends_with(&b)))))
    });
    reg(loader, state, count, "java/lang/String", "contains", "(Ljava/lang/CharSequence;)Z", |state, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "contains on non-string".to_owned())?;
        let arg1 = args.get(1).copied().unwrap_or(JValue::Null);
        let b = heap_string(rt, arg1).unwrap_or_else(|| {
            let st = lock(state);
            stringify(rt, &st, arg1)
        });
        Ok(Some(JValue::I32(i32::from(a.contains(&b)))))
    });
    reg(loader, state, count, "java/lang/String", "substring", "(I)Ljava/lang/String;", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "substring on non-string".to_owned())?;
        let begin = i32_arg(args, 1)?;
        let chars: Vec<char> = text.chars().collect();
        if begin < 0 || begin as usize > chars.len() {
            return Err(format!("substring begin {begin} out of bounds"));
        }
        let out: String = chars[begin as usize..].iter().collect();
        Ok(Some(JValue::Ref(rt.heap.alloc_string(out))))
    });
    reg(loader, state, count, "java/lang/String", "substring", "(II)Ljava/lang/String;", |_, rt, args| {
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
    reg(loader, state, count, "java/lang/String", "concat", "(Ljava/lang/String;)Ljava/lang/String;", |_, rt, args| {
        let a = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "concat on non-string".to_owned())?;
        let b = str_arg(rt, args, 1)?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(format!("{a}{b}")))))
    });
    reg(loader, state, count, "java/lang/String", "toLowerCase", "()Ljava/lang/String;", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "toLowerCase on non-string".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text.to_lowercase()))))
    });
    reg(loader, state, count, "java/lang/String", "toUpperCase", "()Ljava/lang/String;", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "toUpperCase on non-string".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text.to_uppercase()))))
    });
    reg(loader, state, count, "java/lang/String", "hashCode", "()I", |_, rt, args| {
        let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null)).ok_or_else(|| "hashCode on non-string".to_owned())?;
        Ok(Some(JValue::I32(java_hash(&text))))
    });
    reg(loader, state, count, "java/lang/String", "valueOf", "(C)Ljava/lang/String;", |_, rt, args| {
        let unit = i32_arg(args, 0)? as u16;
        let text = String::from_utf16(&[unit])
            .map_err(|_| "String.valueOf: isolated UTF-16 surrogate unsupported".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, state, count, "java/lang/String", "valueOf", "(I)Ljava/lang/String;", |_, rt, args| {
        Ok(Some(JValue::Ref(rt.heap.alloc_string(i32_arg(args, 0)?.to_string()))))
    });
    reg(loader, state, count, "java/lang/String", "valueOf", "(J)Ljava/lang/String;", |_, rt, args| {
        Ok(Some(JValue::Ref(rt.heap.alloc_string(i64_arg(args, 0)?.to_string()))))
    });
    reg(loader, state, count, "java/lang/String", "valueOf", "(Z)Ljava/lang/String;", |_, rt, args| {
        let text = if i32_arg(args, 0)? != 0 { "true" } else { "false" };
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, state, count, "java/lang/String", "intern", "()Ljava/lang/String;", |_, rt, args| {
        let handle = recv_handle(args)?;
        let Some(text) = heap_string(rt, JValue::Ref(handle)) else {
            return Ok(Some(JValue::Ref(handle)));
        };
        let canonical = rt.heap.intern_string(text, Some(handle));
        Ok(Some(JValue::Ref(canonical)))
    });
    reg(loader, state, count, "java/lang/StringUTF16", "isBigEndian", "()Z", |_, _, _| {
        Ok(Some(JValue::I32(0)))
    });

    reg(
        loader,
        state,
        count,
        "java/lang/String",
        "format",
        "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;",
        |state, rt, args| {
            let format = str_arg(rt, args, 0)?;
            let values = args
                .get(1)
                .and_then(|value| value.as_ref())
                .map(|handle| array_values(rt, handle))
                .unwrap_or_default();
            let st = lock(state);
            let text = java_string_format(rt, &st, &format, &values)?;
            drop(st);
            Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/lang/String",
        "format",
        "(Ljava/util/Locale;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;",
        |state, rt, args| {
            let format = str_arg(rt, args, 1)?;
            let values = args
                .get(2)
                .and_then(|value| value.as_ref())
                .map(|handle| array_values(rt, handle))
                .unwrap_or_default();
            let st = lock(state);
            let text = java_string_format(rt, &st, &format, &values)?;
            drop(st);
            Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
        },
    );

    reg(
        loader,
        state,
        count,
        "java/lang/String",
        "toLowerCase",
        "(Ljava/util/Locale;)Ljava/lang/String;",
        |_, rt, args| {
            let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
                .ok_or_else(|| "toLowerCase(Locale) on non-string".to_owned())?;
            Ok(Some(JValue::Ref(rt.heap.alloc_string(text.to_lowercase()))))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/lang/String",
        "toUpperCase",
        "(Ljava/util/Locale;)Ljava/lang/String;",
        |_, rt, args| {
            let text = heap_string(rt, args.first().copied().unwrap_or(JValue::Null))
                .ok_or_else(|| "toUpperCase(Locale) on non-string".to_owned())?;
            Ok(Some(JValue::Ref(rt.heap.alloc_string(text.to_uppercase()))))
        },
    );
}
