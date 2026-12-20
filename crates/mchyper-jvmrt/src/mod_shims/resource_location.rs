//! Shims standing in for `ResourceLocation`, `ResourceKey` and `TagKey`.

use super::*;

pub(super) fn register(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {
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
    // ---- Shim Pack #3: ResourceKey / Registry / DeferredRegister / DeferredHolder ----
    reg(loader, state, count, "net/minecraft/resources/ResourceKey", "createRegistryKey", "(Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let location = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "createRegistryKey location missing".to_owned())?;
        let mut st = lock(state);
        let (namespace, path) = st.locations.get(&location.0).cloned().ok_or_else(|| "createRegistryKey on non-ResourceLocation".to_owned())?;
        Ok(Some(alloc_resource_key(rt, &mut st, "minecraft:root".to_owned(), namespace, path)))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceKey", "create", "(Lnet/minecraft/resources/ResourceKey;Lnet/minecraft/resources/ResourceLocation;)Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let registry_key = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "ResourceKey.create registry key missing".to_owned())?;
        let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "ResourceKey.create location missing".to_owned())?;
        let mut st = lock(state);
        let registry = st.resource_keys.get(&registry_key.0).map(|key| format!("{}:{}", key.namespace, key.path))
            .ok_or_else(|| "ResourceKey.create on non-ResourceKey".to_owned())?;
        let (namespace, path) = st.locations.get(&location.0).cloned().ok_or_else(|| "ResourceKey.create location not ResourceLocation".to_owned())?;
        Ok(Some(alloc_resource_key(rt, &mut st, registry, namespace, path)))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceKey", "location", "()Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let (namespace, path) = st.resource_keys.get(&handle.0).map(|key| (key.namespace.clone(), key.path.clone())).ok_or_else(|| "location on non-ResourceKey".to_owned())?;
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceKey", "registry", "()Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let key = st.resource_keys.get(&handle.0).ok_or_else(|| "registry on non-ResourceKey".to_owned())?;
        let (namespace, path) = parse_location(&key.registry);
        Ok(Some(alloc_location(rt, &mut st, namespace, path)))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceKey", "registryKey", "()Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        let key = st.resource_keys.get(&handle.0).ok_or_else(|| "registryKey on non-ResourceKey".to_owned())?;
        let (namespace, path) = parse_location(&key.registry);
        Ok(Some(alloc_resource_key(rt, &mut st, "minecraft:root".to_owned(), namespace, path)))
    });
    reg(loader, state, count, "net/minecraft/resources/ResourceKey", "isFor", "(Lnet/minecraft/resources/ResourceKey;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let st = lock(state);
        let key = st.resource_keys.get(&handle.0).ok_or_else(|| "isFor on non-ResourceKey".to_owned())?;
        let other = args.get(1).and_then(|v| v.as_ref()).and_then(|h| st.resource_keys.get(&h.0))
            .ok_or_else(|| "isFor missing registry key".to_owned())?;
        Ok(Some(JValue::I32(i32::from(key.registry == format!("{}:{}", other.namespace, other.path)))))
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
}
