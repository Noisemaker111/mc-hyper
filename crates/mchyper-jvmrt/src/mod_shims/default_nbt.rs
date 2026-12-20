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

    // ---- net/minecraft/nbt (Pack #4 full tag model) ----
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).nbt_tags.insert(handle.0, NbtTag::Compound(HashMap::new()));
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putInt", "(Ljava/lang/String;I)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getInt", "(Ljava/lang/String;)I", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putString", "(Ljava/lang/String;Ljava/lang/String;)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getString", "(Ljava/lang/String;)Ljava/lang/String;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putBoolean", "(Ljava/lang/String;Z)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getBoolean", "(Ljava/lang/String;)Z", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "contains", "(Ljava/lang/String;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let found = matches!(st.nbt_tags.get(&handle.0), Some(NbtTag::Compound(map)) if map.contains_key(&key));
        Ok(Some(JValue::I32(i32::from(found))))
    });
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "contains", "(Ljava/lang/String;I)Z", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "remove", "(Ljava/lang/String;)V", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        if let Some(NbtTag::Compound(map)) = st.nbt_tags.get_mut(&handle.0) {
            map.remove(&key);
        }
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "remove", "(Ljava/lang/String;)Lnet/minecraft/nbt/Tag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let old = match st.nbt_tags.get_mut(&handle.0) {
            Some(NbtTag::Compound(map)) => map.remove(&key),
            _ => None,
        };
        Ok(Some(old.unwrap_or(JValue::Null)))
    });
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "put", "(Ljava/lang/String;Lnet/minecraft/nbt/Tag;)Lnet/minecraft/nbt/Tag;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "get", "(Ljava/lang/String;)Lnet/minecraft/nbt/Tag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let key = str_arg(rt, args, 1)?;
        let st = lock(state);
        let found = match st.nbt_tags.get(&handle.0) {
            Some(NbtTag::Compound(map)) => map.get(&key).copied().unwrap_or(JValue::Null),
            _ => JValue::Null,
        };
        Ok(Some(found))
    });
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "size", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let size = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Compound(map)) => map.len(),
            _ => 0,
        };
        Ok(Some(JValue::I32(size as i32)))
    });
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "isEmpty", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let empty = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Compound(map)) => map.is_empty(),
            _ => true,
        };
        Ok(Some(JValue::I32(i32::from(empty))))
    });
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "copy", "()Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let copied = nbt_deep_copy(rt, &mut st, JValue::Ref(handle));
        Ok(Some(copied))
    });
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getAllKeys", "()Ljava/util/Set;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putByte", "(Ljava/lang/String;B)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getByte", "(Ljava/lang/String;)B", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putShort", "(Ljava/lang/String;S)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getShort", "(Ljava/lang/String;)S", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putLong", "(Ljava/lang/String;J)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getLong", "(Ljava/lang/String;)J", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putFloat", "(Ljava/lang/String;F)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getFloat", "(Ljava/lang/String;)F", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putDouble", "(Ljava/lang/String;D)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getDouble", "(Ljava/lang/String;)D", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putUUID", "(Ljava/lang/String;Ljava/util/UUID;)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getUUID", "(Ljava/lang/String;)Ljava/util/UUID;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putIntArray", "(Ljava/lang/String;[I)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getIntArray", "(Ljava/lang/String;)[I", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putByteArray", "(Ljava/lang/String;[B)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getByteArray", "(Ljava/lang/String;)[B", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "putLongArray", "(Ljava/lang/String;[J)V", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getLongArray", "(Ljava/lang/String;)[J", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getCompound", "(Ljava/lang/String;)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "getList", "(Ljava/lang/String;I)Lnet/minecraft/nbt/ListTag;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "merge", "(Lnet/minecraft/nbt/CompoundTag;)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "toString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = nbt_stringify(&lock(state), JValue::Ref(handle));
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, state, count, "net/minecraft/nbt/CompoundTag", "hashCode", "()I", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = nbt_stringify(&lock(state), JValue::Ref(handle));
        let _ = rt;
        Ok(Some(JValue::I32(java_hash(&text))))
    });

    // ---- ListTag / primitive tags / Tag ----
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "<init>", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        lock(state).nbt_tags.insert(handle.0, NbtTag::List(Vec::new()));
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "add", "(Ljava/lang/Object;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let value = args.get(1).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let stored = nbt_wrap_value(rt, &mut st, value);
        if let Some(NbtTag::List(items)) = st.nbt_tags.get_mut(&handle.0) {
            items.push(stored);
        }
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "size", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let size = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items.len(),
            _ => 0,
        };
        Ok(Some(JValue::I32(size as i32)))
    });
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "isEmpty", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let empty = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items.is_empty(),
            _ => true,
        };
        Ok(Some(JValue::I32(i32::from(empty))))
    });
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "get", "(I)Lnet/minecraft/nbt/Tag;", |state, _, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "getCompound", "(I)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "getString", "(I)Ljava/lang/String;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items.clone(),
            _ => Vec::new(),
        };
        let mut st = lock(state);
        Ok(Some(alloc_stream(rt, &mut st, items)))
    });
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "iterator", "()Ljava/util/Iterator;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let items = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::List(items)) => items.clone(),
            _ => Vec::new(),
        };
        let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
        lock(state).iterators.insert(iter_handle.0, (items, 0));
        Ok(Some(JValue::Ref(iter_handle)))
    });
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "clear", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        if let Some(NbtTag::List(items)) = lock(state).nbt_tags.get_mut(&handle.0) {
            items.clear();
        }
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/nbt/ListTag", "copy", "()Lnet/minecraft/nbt/ListTag;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let copied = nbt_deep_copy(rt, &mut st, JValue::Ref(handle));
        Ok(Some(copied))
    });
    reg(loader, state, count, "net/minecraft/nbt/Tag", "getId", "()B", |state, _, args| {
        let handle = recv_handle(args)?;
        let id = lock(state).nbt_tags.get(&handle.0).map_or(0, NbtTag::type_id);
        Ok(Some(JValue::I32(i32::from(id))))
    });
    reg(loader, state, count, "net/minecraft/nbt/Tag", "equals", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let other = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        Ok(Some(JValue::I32(i32::from(nbt_equal(&st, JValue::Ref(handle), other)))))
    });
    reg(loader, state, count, "net/minecraft/nbt/Tag", "toString", "()Ljava/lang/String;", |state, rt, args| {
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
        reg(loader, state, count, owner, "getId", "()B", |state, _, args| {
            let handle = recv_handle(args)?;
            let id = lock(state).nbt_tags.get(&handle.0).map_or(0, NbtTag::type_id);
            Ok(Some(JValue::I32(i32::from(id))))
        });
        reg(loader, state, count, owner, "equals", "(Ljava/lang/Object;)Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let other = args.get(1).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            Ok(Some(JValue::I32(i32::from(nbt_equal(&st, JValue::Ref(handle), other)))))
        });
    }
    reg(loader, state, count, "net/minecraft/nbt/ByteTag", "valueOf", "(Z)Lnet/minecraft/nbt/ByteTag;", |state, rt, args| {
        let value = i8::from(i32_arg(args, 0)? != 0);
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Byte(value))))
    });
    reg(loader, state, count, "net/minecraft/nbt/ByteTag", "valueOf", "(B)Lnet/minecraft/nbt/ByteTag;", |state, rt, args| {
        let value = i32_arg(args, 0)? as i8;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Byte(value))))
    });
    reg(loader, state, count, "net/minecraft/nbt/ByteTag", "getAsByte", "()B", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Byte(v)) => i32::from(*v),
            _ => 0,
        };
        Ok(Some(JValue::I32(value)))
    });
    reg(loader, state, count, "net/minecraft/nbt/StringTag", "valueOf", "(Ljava/lang/String;)Lnet/minecraft/nbt/StringTag;", |state, rt, args| {
        let value = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::String(value))))
    });
    reg(loader, state, count, "net/minecraft/nbt/StringTag", "getAsString", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let value = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::String(text)) => text.clone(),
            _ => String::new(),
        };
        Ok(Some(JValue::Ref(rt.heap.alloc_string(value))))
    });
    reg(loader, state, count, "net/minecraft/nbt/IntTag", "valueOf", "(I)Lnet/minecraft/nbt/IntTag;", |state, rt, args| {
        let value = i32_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Int(value))))
    });
    reg(loader, state, count, "net/minecraft/nbt/IntTag", "getAsInt", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Int(v)) => *v,
            _ => 0,
        };
        Ok(Some(JValue::I32(value)))
    });
    reg(loader, state, count, "net/minecraft/nbt/LongTag", "valueOf", "(J)Lnet/minecraft/nbt/LongTag;", |state, rt, args| {
        let value = i64_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Long(value))))
    });
    reg(loader, state, count, "net/minecraft/nbt/LongTag", "getAsLong", "()J", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = match lock(state).nbt_tags.get(&handle.0) {
            Some(NbtTag::Long(v)) => *v,
            _ => 0,
        };
        Ok(Some(JValue::I64(value)))
    });
    reg(loader, state, count, "net/minecraft/nbt/FloatTag", "valueOf", "(F)Lnet/minecraft/nbt/FloatTag;", |state, rt, args| {
        let value = f32_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Float(value))))
    });
    reg(loader, state, count, "net/minecraft/nbt/DoubleTag", "valueOf", "(D)Lnet/minecraft/nbt/DoubleTag;", |state, rt, args| {
        let value = f64_arg(args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_nbt_tag(rt, &mut st, NbtTag::Double(value))))
    });
    reg(loader, state, count, "net/minecraft/nbt/TagParser", "parseTag", "(Ljava/lang/String;)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/NbtIo", "read", "(Ljava/nio/file/Path;)Lnet/minecraft/nbt/CompoundTag;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/nbt/NbtIo", "write", "(Lnet/minecraft/nbt/CompoundTag;Ljava/nio/file/Path;)V", |state, rt, args| {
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
}
