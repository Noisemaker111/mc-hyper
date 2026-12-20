//! Shims standing in for `UUID` and `UUIDUtil`.

use super::*;

pub(super) fn register(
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
    {
        let captured = state.clone();
        loader.register_static_field_factory("net/minecraft/core/UUIDUtil", "STREAM_CODEC", "Lnet/minecraft/network/codec/StreamCodec;", Arc::new(move |rt| {
            let mut st = lock(&captured);
            alloc_stream_codec(rt, &mut st, StreamCodecData::Primitive("UUID".to_owned()))
        }));
    }
}
