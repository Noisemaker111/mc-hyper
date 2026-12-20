use super::*;

pub(super) fn register(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {
    // ---- net/minecraft/resources/ResourceLocation ----
    block_properties::register(loader, state, count);
    class_initialization::register(loader, state, count);
    class_loading::register(loader, state, count);
    constant_pool::register(loader, state, count);
    data_component_type::register(loader, state, count);
    deferred_helpers::register(loader, state, count);
    field_handles::register(loader, state, count);
    heap_buffer::register(loader, state, count);
    id_resolver::register(loader, state, count);
    java_logging::register(loader, state, count);
    location_methods::register(loader, state, count);
    payload_type::register(loader, state, count);
    public_fields::register(loader, state, count);
    reflected_factory::register(loader, state, count);
    reflected_fields::register(loader, state, count);
    codec_providers::register(loader, state, count);
    registry_codecs::register(loader, state, count);
    registry_holders::register(loader, state, count);
    sound_events::register(loader, state, count);
    registry_set_builder::register(loader, state, count);
    reg_ctx(loader, state, count, "net/minecraft/resources/ResourceLocation", "fromNamespaceAndPath", "(Ljava/lang/String;Ljava/lang/String;)Lnet/minecraft/resources/ResourceLocation;", |loader, state, rt, args| {
        let namespace = str_arg(rt, args, 0)?;
        let path = str_arg(rt, args, 1)?;
        if !valid_location(&namespace, &path) {
            return Err(loader.implicit_exception("net/minecraft/ResourceLocationException", rt));
        }
        let mut st = lock(state);
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg_ctx(loader, state, count, "net/minecraft/resources/ResourceLocation", "parse", "(Ljava/lang/String;)Lnet/minecraft/resources/ResourceLocation;", |loader, state, rt, args| {
        let (namespace, path) = parse_location(&str_arg(rt, args, 0)?);
        if !valid_location(&namespace, &path) {
            return Err(loader.implicit_exception("net/minecraft/ResourceLocationException", rt));
        }
        let mut st = lock(state);
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceLocation", "withDefaultNamespace", "(Ljava/lang/String;)Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let path = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_location(rt, &mut st, "minecraft".to_owned(), path)))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceLocation", "getNamespace", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let ns = lock(state).locations.get(&handle.0).map(|loc| loc.0.clone())
            .ok_or_else(|| "getNamespace on non-ResourceLocation".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(ns))))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceLocation", "getPath", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let path = lock(state).locations.get(&handle.0).map(|loc| loc.1.clone())
            .ok_or_else(|| "getPath on non-ResourceLocation".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(path))))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceLocation", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = lock(state).locations.get(&handle.0)
            .map(|loc| format!("{}:{}", loc.0, loc.1))
            .ok_or_else(|| "toString on non-ResourceLocation".to_owned())?;
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceLocation", "equals", "(Ljava/lang/Object;)Z", |state, _, args| {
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
    reg(loader, state, count, "net/minecraft/core/BlockPos", "<init>", "(III)V", |state, rt, args| {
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
        reg(loader, state, count, "net/minecraft/core/BlockPos", name, "()I", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            let coords = pos_of(rt, &st, handle).ok_or_else(|| format!("{name} on non-BlockPos"))?;
            let value = [coords.0, coords.1, coords.2][slot];
            Ok(Some(JValue::I32(value)))
        });
    }
    let blockpos_move = |loader: &mut ModClassLoader, count: &mut usize, name: &str, dx: i32, dy: i32, dz: i32| {
        let name_owned = name.to_owned();
        reg(loader, state, count, "net/minecraft/core/BlockPos", name, "()Lnet/minecraft/core/BlockPos;", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let (x, y, z) = pos_of(rt, &st, handle).ok_or_else(|| format!("{name_owned} on non-BlockPos"))?;
            let moved = alloc_block_pos(rt, &mut st, (x.wrapping_add(dx), y.wrapping_add(dy), z.wrapping_add(dz)));
            Ok(Some(JValue::Ref(moved)))
        });
    };
    blockpos_move(loader, count, "above", 0, 1, 0);
    blockpos_move(loader, count, "below", 0, -1, 0);
    blockpos_move(loader, count, "north", 0, 0, -1);
    blockpos_move(loader, count, "south", 0, 0, 1);
    blockpos_move(loader, count, "east", 1, 0, 0);
    blockpos_move(loader, count, "west", -1, 0, 0);
    reg(loader, state, count, "net/minecraft/core/BlockPos", "offset", "(III)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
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
        reg(loader, state, count, "net/minecraft/core/Direction", method, "()Ljava/lang/String;", |_, rt, args| {
            let direction = recv_handle(args)?;
            let label = rt.heap.get_field(direction, 1)
                .map_err(|err| format!("missing direction name: {err:?}"))?;
            Ok(Some(label))
        });
    }
    reg(loader, state, count, "net/minecraft/core/BlockPos", "relative", "(Lnet/minecraft/core/Direction;)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/core/BlockPos", "relative", "(Lnet/minecraft/core/Direction;I)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/core/BlockPos", "offset", "(Lnet/minecraft/core/Direction;)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/core/BlockPos", "offset", "(Lnet/minecraft/core/Direction;I)Lnet/minecraft/core/BlockPos;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/core/BlockPos", "equals", "(Ljava/lang/Object;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).and_then(|value| value.as_ref());
        let st = lock(state);
        let equal = match (pos_of(rt, &st, handle), other.and_then(|h| pos_of(rt, &st, h))) {
            (Some(a), Some(b)) => a == b,
            _ => other == Some(handle),
        };
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, state, count, "net/minecraft/core/BlockPos", "hashCode", "()I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let (x, y, z) = pos_of(rt, &st, handle).ok_or_else(|| "hashCode on non-BlockPos".to_owned())?;
        Ok(Some(JValue::I32(block_pos_hash(x, y, z))))
    });

    // ---- net/minecraft/world/item/ItemStack ----
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "<init>", "()V", |state, rt, args| {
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
        reg(loader, state, count, "net/minecraft/world/item/ItemStack", "<init>", desc, |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "isEmpty", "()Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        Ok(Some(JValue::I32(i32::from(item_count(rt, &st, handle) == 0))))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getCount", "()I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        Ok(Some(JValue::I32(item_count(rt, &st, handle))))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "setCount", "(I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let count_value = i32_arg(args, 1)?;
        let mut st = lock(state);
        set_item_count(rt, &mut st, handle, count_value);
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "grow", "(I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let delta = i32_arg(args, 1)?;
        let mut st = lock(state);
        let current = item_count(rt, &st, handle);
        set_item_count(rt, &mut st, handle, current.wrapping_add(delta));
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "shrink", "(I)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let delta = i32_arg(args, 1)?;
        let mut st = lock(state);
        let current = item_count(rt, &st, handle);
        set_item_count(rt, &mut st, handle, current.wrapping_sub(delta));
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getMaxStackSize", "()I", |state, _, args| {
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
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "getItem", "()Lnet/minecraft/world/item/Item;", |state, rt, args| {
        let handle = recv_handle(args)?;
        Ok(Some(stack_item(rt, &mut lock(state), handle)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "copy", "()Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        Ok(Some(item_stack_copy(rt, &mut st, handle)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "copyWithCount", "(I)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "is", "(Lnet/minecraft/world/item/Item;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let item = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let own = stack_item(rt, &mut st, handle);
        let equal = item_identity(rt, &st, own) == item_identity(rt, &st, item);
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "get", "(Lnet/minecraft/core/component/DataComponentType;)Ljava/lang/Object;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "set", "(Lnet/minecraft/core/component/DataComponentType;Ljava/lang/Object;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let component = args.get(1).copied().unwrap_or(JValue::Null);
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let old = st.item_components.entry(handle.0).or_default().insert(key, value);
        Ok(Some(old.unwrap_or(JValue::Null)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "has", "(Lnet/minecraft/core/component/DataComponentType;)Z", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "remove", "(Lnet/minecraft/core/component/DataComponentType;)Ljava/lang/Object;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let component = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let old = st.item_components.get_mut(&handle.0).and_then(|map| map.remove(&key));
        Ok(Some(old.unwrap_or(JValue::Null)))
    });
    reg_ctx(loader, state, count, "net/minecraft/world/item/ItemStack", "has", "(Ljava/util/function/Supplier;)Z", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let component = invoke_supplier(loader, rt, supplier)?;
        let st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let found = st.item_components.get(&handle.0).is_some_and(|map| map.contains_key(&key));
        Ok(Some(JValue::I32(i32::from(found))))
    });
    reg_ctx(loader, state, count, "net/minecraft/world/item/ItemStack", "get", "(Ljava/util/function/Supplier;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let component = invoke_supplier(loader, rt, supplier)?;
        let st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let found = st.item_components.get(&handle.0).and_then(|map| map.get(&key)).copied();
        Ok(Some(found.unwrap_or(JValue::Null)))
    });
    reg_ctx(loader, state, count, "net/minecraft/world/item/ItemStack", "set", "(Ljava/util/function/Supplier;Ljava/lang/Object;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        let component = invoke_supplier(loader, rt, supplier)?;
        let mut st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let old = st.item_components.entry(handle.0).or_default().insert(key, value);
        Ok(Some(old.unwrap_or(JValue::Null)))
    });
    reg_ctx(loader, state, count, "net/minecraft/world/item/ItemStack", "getOrDefault", "(Ljava/util/function/Supplier;Ljava/lang/Object;)Ljava/lang/Object;", |loader, state, rt, args| {
        let handle = recv_handle(args)?;
        let supplier = args.get(1).copied().unwrap_or(JValue::Null);
        let fallback = args.get(2).copied().unwrap_or(JValue::Null);
        let component = invoke_supplier(loader, rt, supplier)?;
        let st = lock(state);
        let key = register_component_key(rt, &st, component, Some("dc"));
        let found = st.item_components.get(&handle.0).and_then(|map| map.get(&key)).copied();
        Ok(Some(found.unwrap_or(fallback)))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "isSameItemSameComponents", "(Lnet/minecraft/world/item/ItemStack;Lnet/minecraft/world/item/ItemStack;)Z", |state, rt, args| {
        let lhs = args.first().and_then(|v| v.as_ref());
        let rhs = args.get(1).and_then(|v| v.as_ref());
        let st = lock(state);
        let same = match (lhs, rhs) {
            (Some(a), Some(b)) => item_stack_set::same_stack(rt, &st, a, b),
            _ => false,
        };
        Ok(Some(JValue::I32(i32::from(same))))
    });
    reg(loader, state, count, "net/minecraft/world/item/ItemStack", "isSameItem", "(Lnet/minecraft/world/item/ItemStack;Lnet/minecraft/world/item/ItemStack;)Z", |state, rt, args| {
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

    // ---- net/minecraft/world/level/Level (stateful shims in Pack #3) ----
}
