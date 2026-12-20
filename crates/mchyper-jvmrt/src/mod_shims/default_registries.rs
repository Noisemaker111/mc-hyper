use super::*;

pub(super) fn register(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {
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
    for key_type in ["java/lang/String", "net/minecraft/resources/ResourceKey", "net/minecraft/resources/ResourceLocation"] {
        let descriptor = format!("(Lnet/minecraft/core/Registry;L{key_type};Ljava/lang/Object;)Ljava/lang/Object;");
        reg_ctx(loader, state, count, "net/minecraft/core/Registry", "register", &descriptor, move |loader, state, rt, args| {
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
        reg(loader, state, count, mapped, "<init>", descriptor, |state, _, args| {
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
        reg(loader, state, count, owner, "setSync", "(Z)V", |state, _, args| {
            let receiver = recv_handle(args)?;
            let sync = i32_arg(args, 1)? != 0;
            lock(state).registries.get_mut(&receiver.0)
                .ok_or_else(|| "setSync on unbound registry".to_owned())?.sync = sync;
            Ok(None)
        });
        reg(loader, state, count, owner, "doesSync", "()Z", |state, _, args| {
            let receiver = recv_handle(args)?;
            let sync = lock(state).registries.get(&receiver.0)
                .ok_or_else(|| "doesSync on unbound registry".to_owned())?.sync;
            Ok(Some(JValue::I32(i32::from(sync))))
        });
    }
    for owner in [mapped, base, "net/minecraft/core/Registry", "net/minecraft/core/DefaultedRegistry"] {
        reg(loader, state, count, owner, "key", "()Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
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
        reg(loader, state, count, owner, "get", "(Lnet/minecraft/resources/ResourceLocation;)Ljava/lang/Object;", |state, _rt, args| {
            let registry = recv_handle(args)?;
            let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Registry.get location missing".to_owned())?;
            let st = lock(state);
            let key_text = st.locations.get(&location.0).map(|(ns, path)| format!("{ns}:{path}")).ok_or_else(|| "Registry.get location not ResourceLocation".to_owned())?;
            let found = st.registries.get(&registry.0).and_then(|reg| reg.entries.get(&key_text)).copied();
            Ok(Some(found.unwrap_or(JValue::Null)))
        });
        reg(loader, state, count, owner, "containsKey", "(Lnet/minecraft/resources/ResourceLocation;)Z", |state, _rt, args| {
            let registry = recv_handle(args)?;
            let location = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Registry.containsKey location missing".to_owned())?;
            let st = lock(state);
            let key_text = st.locations.get(&location.0).map(|(ns, path)| format!("{ns}:{path}")).unwrap_or_default();
            let found = st.registries.get(&registry.0).is_some_and(|reg| reg.entries.contains_key(&key_text));
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, state, count, owner, "containsValue", "(Ljava/lang/Object;)Z", |state, rt, args| {
            let registry = recv_handle(args)?;
            let needle = args.get(1).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let found = st.registries.get(&registry.0).is_some_and(|reg| {
                reg.entries.values().any(|value| values_equal(rt, &st, *value, needle))
            });
            Ok(Some(JValue::I32(i32::from(found))))
        });
        reg(loader, state, count, owner, "getKey", "(Ljava/lang/Object;)Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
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
        reg(loader, state, count, owner, "stream", "()Ljava/util/stream/Stream;", |state, rt, args| {
            let registry = recv_handle(args)?;
            let items: Vec<JValue> = lock(state).registries.get(&registry.0).map(|reg| reg.order.iter().filter_map(|key| reg.entries.get(key).copied()).collect()).unwrap_or_default();
            let mut st = lock(state);
            Ok(Some(alloc_stream(rt, &mut st, items)))
        });
        reg(loader, state, count, owner, "getTag", "(Lnet/minecraft/tags/TagKey;)Ljava/util/Optional;", |state, rt, _| {
            let mut st = lock(state);
            Ok(Some(alloc_optional(rt, &mut st, None)))
        });
        reg(loader, state, count, owner, "wrapAsHolder", "(Ljava/lang/Object;)Lnet/minecraft/core/Holder;", |_, _, args| {
            Ok(Some(args.get(1).copied().unwrap_or(JValue::Null)))
        });
    }
    reg(loader, state, count, "net/minecraft/core/DefaultedRegistry", "getTagOrEmpty", "(Lnet/minecraft/tags/TagKey;)Ljava/lang/Iterable;", |state, rt, _| {
        let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list_handle.0, Vec::new());
        Ok(Some(JValue::Ref(list_handle)))
    });

    for owner in [
        "net/minecraft/core/RegistryAccess",
        "net/minecraft/core/RegistryAccess$Frozen",
    ] {
        reg(loader, state, count, owner, "registryOrThrow", "(Lnet/minecraft/resources/ResourceKey;)Lnet/minecraft/core/Registry;", |state, rt, args| {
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

    reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", "create", "(Lnet/minecraft/core/Registry;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", |state, rt, args| {
        let registry = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "DeferredRegister.create registry missing".to_owned())?;
        let namespace = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let registry_id = st.registries.get(&registry.0).map(|reg| reg.id.clone())
            .ok_or_else(|| "DeferredRegister.create unbound registry".to_owned())?;
        Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, registry_id)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", "create", "(Lnet/minecraft/resources/ResourceKey;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", |state, rt, args| {
        let resource_key = args.first().and_then(|v| v.as_ref()).ok_or_else(|| "DeferredRegister.create key missing".to_owned())?;
        let namespace = str_arg(rt, args, 1)?;
        let mut st = lock(state);
        let registry_id = st.resource_keys.get(&resource_key.0).map(|key| format!("{}:{}", key.namespace, key.path))
            .ok_or_else(|| "DeferredRegister.create invalid registry key".to_owned())?;
        Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, registry_id)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", "create", "(Lnet/minecraft/resources/ResourceLocation;Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", |state, rt, args| {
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
        reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", "createDataComponents", desc, |state, rt, args| {
            let namespace = if args.len() >= 2 {
                str_arg(rt, args, 1)?
            } else {
                str_arg(rt, args, 0)?
            };
            let mut st = lock(state);
            Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, "minecraft:data_component_type".to_owned())))
        });
    }
    reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", "createEntities", "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$Entities;", |state, rt, args| {
        let namespace = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, "minecraft:entity_type".to_owned())))
    });
    reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", "makeRegistry", "(Ljava/util/function/Consumer;)Lnet/minecraft/core/Registry;", |state, rt, args| {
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
        reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", method, "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister;", move |state, rt, args| {
            let namespace = str_arg(rt, args, 0)?;
            let mut st = lock(state);
            Ok(Some(alloc_deferred_register_handle(rt, &mut st, namespace, registry_id.to_owned())))
        });
        let desc = if method == "createBlocks" {
            "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$Blocks;"
        } else {
            "(Ljava/lang/String;)Lnet/neoforged/neoforge/registries/DeferredRegister$Items;"
        };
        reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", method, desc, move |state, rt, args| {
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
            reg(loader, state, count, owner, "register", desc, |state, rt, args| {
                let register = recv_handle(args)?;
                let path = str_arg(rt, args, 1)?;
                let supplier = args.get(2).copied().unwrap_or(JValue::Null);
                let mut st = lock(state);
                let holder = register_deferred_holder(rt, &mut st, register, path, Some(supplier), None)?;
                Ok(Some(holder))
            });
        }
        reg(loader, state, count, owner, "register", "(Lnet/neoforged/bus/api/IEventBus;)V", |_, _, _| Ok(None));
    }
    reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister$DataComponents", "registerComponentType", "(Ljava/lang/String;Ljava/util/function/UnaryOperator;)Lnet/neoforged/neoforge/registries/DeferredHolder;", |state, rt, args| {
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
        reg(loader, state, count, owner, "register", &register_desc, move |state, rt, args| {
            let register = recv_handle(args)?;
            let path = str_arg(rt, args, 1)?;
            let supplier = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            Ok(Some(register_deferred_holder(rt, &mut st, register, path, Some(supplier), None)?))
        });
        for desc in [&simple_desc, &simple_props_desc] {
            reg(loader, state, count, owner, simple_method, desc, move |state, rt, args| {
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
        reg(loader, state, count, owner, simple_method, &simple_supplier_desc, move |state, rt, args| {
            let register = recv_handle(args)?;
            let path = str_arg(rt, args, 1)?;
            let supplier = args.get(2).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            Ok(Some(register_deferred_holder(rt, &mut st, register, path, Some(supplier), None)?))
        });
        reg(loader, state, count, owner, "getEntries", "()Ljava/util/Collection;", |state, rt, args| {
            let register = recv_handle(args)?;
            let entries: Vec<JValue> = lock(state).deferred_registers.get(&register.0).map(|data| data.entries.iter().map(|handle| JValue::Ref(*handle)).collect()).unwrap_or_default();
            let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
            lock(state).lists.insert(list_handle.0, entries);
            Ok(Some(JValue::Ref(list_handle)))
        });
        reg(loader, state, count, owner, "get", "()Ljava/util/function/Supplier;", |_, _, args| {
            let handle = recv_handle(args)?;
            Ok(Some(JValue::Ref(handle)))
        });
        reg(loader, state, count, owner, "register", "(Lnet/neoforged/bus/api/IEventBus;)V", |_, _, _| Ok(None));
    }
    for owner in [
        "net/neoforged/neoforge/registries/DeferredRegister$Items",
        "net/neoforged/neoforge/registries/DeferredRegister",
    ] {
        for desc in [
            "(Ljava/lang/String;Ljava/util/function/Function;)Lnet/neoforged/neoforge/registries/DeferredItem;",
            "(Ljava/lang/String;Ljava/util/function/Function;Lnet/minecraft/world/item/Item$Properties;)Lnet/neoforged/neoforge/registries/DeferredItem;",
        ] {
            reg(loader, state, count, owner, "registerItem", desc, |state, rt, args| {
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
            reg(loader, state, count, owner, "registerSimpleBlockItem", desc, |state, rt, args| {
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
    reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", "register", "(Lnet/neoforged/bus/api/IEventBus;)V", |_, _, _| Ok(None));
    reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", "getEntries", "()Ljava/util/Collection;", |state, rt, args| {
        let register = recv_handle(args)?;
        let entries: Vec<JValue> = lock(state).deferred_registers.get(&register.0).map(|data| data.entries.iter().map(|handle| JValue::Ref(*handle)).collect()).unwrap_or_default();
        let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list_handle.0, entries);
        Ok(Some(JValue::Ref(list_handle)))
    });
    reg(loader, state, count, "net/neoforged/neoforge/registries/DeferredRegister", "get", "()Ljava/util/function/Supplier;", |_, _, args| {
        let handle = recv_handle(args)?;
        Ok(Some(JValue::Ref(handle)))
    });
    for owner in [
        "net/neoforged/neoforge/registries/DeferredHolder",
        "net/neoforged/neoforge/registries/DeferredItem",
        "net/neoforged/neoforge/registries/DeferredBlock",
    ] {
        loader.restrict_shim_receiver(owner, &["get", "value", "isBound", "getId", "getKey"], SHIM_CLASS_DEFERRED_HOLDER);
        reg_ctx(loader, state, count, owner, "get", "()Ljava/lang/Object;", move |loader, state, rt, args| {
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
        reg_ctx(loader, state, count, owner, "value", "()Ljava/lang/Object;", move |loader, state, rt, args| {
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
        reg(loader, state, count, owner, "isBound", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let bound = lock(state).deferred_holders.get(&handle.0).is_some_and(|data| data.bound || data.value.is_some());
            Ok(Some(JValue::I32(i32::from(bound))))
        });
        reg(loader, state, count, owner, "getId", "()Lnet/minecraft/resources/ResourceLocation;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let (namespace, path) = lock(state).deferred_holders.get(&handle.0).map(|data| (data.namespace.clone(), data.path.clone())).ok_or_else(|| "DeferredHolder.getId on non-holder".to_owned())?;
            let mut st = lock(state);
            Ok(Some(alloc_location(rt, &mut st, namespace, path)))
        });
        reg(loader, state, count, owner, "getKey", "()Lnet/minecraft/resources/ResourceKey;", |state, rt, args| {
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
        reg(loader, state, count, owner, "<init>", "()V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let empty = empty_item_stack(rt, &mut st);
            st.item_handlers.insert(handle.0, vec![empty; 9]);
            Ok(None)
        });
        reg(loader, state, count, owner, "<init>", "(I)V", |state, rt, args| {
            let handle = recv_handle(args)?;
            let size = i32_arg(args, 1)?.max(0) as usize;
            let mut st = lock(state);
            let empty = empty_item_stack(rt, &mut st);
            st.item_handlers.insert(handle.0, vec![empty; size]);
            Ok(None)
        });
        reg(loader, state, count, owner, "<init>", "(Lnet/minecraft/core/NonNullList;)V", |state, rt, args| {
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
        reg(loader, state, count, owner, "getSlots", "()I", |state, _, args| {
            let handle = recv_handle(args)?;
            let slots = lock(state).item_handlers.get(&handle.0).map_or(0, Vec::len);
            Ok(Some(JValue::I32(slots as i32)))
        });
        reg(loader, state, count, owner, "getSlotLimit", "(I)I", |state, _, args| {
            let handle = recv_handle(args)?;
            let slot = i32_arg(args, 1)?;
            let limit = if slot >= 0 && lock(state).item_handlers.get(&handle.0).is_some_and(|slots| (slot as usize) < slots.len()) {
                handler_slot_limit(slot)
            } else {
                0
            };
            Ok(Some(JValue::I32(limit)))
        });
        reg(loader, state, count, owner, "getStackInSlot", "(I)Lnet/minecraft/world/item/ItemStack;", |state, _rt, args| {
            let handle = recv_handle(args)?;
            let slot = i32_arg(args, 1)?;
            if slot < 0 {
                return Err("getStackInSlot negative slot".to_owned());
            }
            let st = lock(state);
            let stack = st.item_handlers.get(&handle.0).and_then(|slots| slots.get(slot as usize).copied());
            Ok(Some(stack.unwrap_or(JValue::Null)))
        });
        reg(loader, state, count, owner, "setStackInSlot", "(ILnet/minecraft/world/item/ItemStack;)V", |state, _, args| {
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
        reg(loader, state, count, owner, "isItemValid", "(ILnet/minecraft/world/item/ItemStack;)Z", |state, rt, args| {
            let handle = recv_handle(args)?;
            let slot = i32_arg(args, 1)?;
            let stack = args.get(2).copied().unwrap_or(JValue::Null);
            let st = lock(state);
            let in_range = st.item_handlers.get(&handle.0).is_some_and(|slots| slot >= 0 && (slot as usize) < slots.len());
            let non_empty = stack.as_ref().is_some_and(|h| st.item_stacks.get(&h.0).copied().unwrap_or(0) > 0);
            let _ = rt;
            Ok(Some(JValue::I32(i32::from(in_range && non_empty))))
        });
        reg(loader, state, count, owner, "insertItem", "(ILnet/minecraft/world/item/ItemStack;Z)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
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
        reg(loader, state, count, owner, "extractItem", "(IIZ)Lnet/minecraft/world/item/ItemStack;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/core/NonNullList", "withSize", "(ILjava/lang/Object;)Lnet/minecraft/core/NonNullList;", |state, rt, args| {
        let size = i32_arg(args, 0)?.max(0) as usize;
        let element = args.get(1).copied().unwrap_or(JValue::Null);
        let handle = rt.heap.alloc_instance(SHIM_CLASS_NONNULL_LIST, 0);
        lock(state).lists.insert(handle.0, vec![element; size]);
        Ok(Some(JValue::Ref(handle)))
    });
    reg(loader, state, count, "net/minecraft/core/NonNullList", "create", "()Lnet/minecraft/core/NonNullList;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_nonnull_list(rt, &mut st, Vec::new())))
    });
    reg(loader, state, count, "net/minecraft/core/NonNullList", "of", "(Ljava/lang/Object;[Ljava/lang/Object;)Lnet/minecraft/core/NonNullList;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/core/NonNullList", "get", "(I)Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)?;
        let st = lock(state);
        let value = st.lists.get(&handle.0).and_then(|list| list.get(usize::try_from(index).ok()?)).copied().ok_or_else(|| format!("NonNullList index {index} out of bounds"))?;
        Ok(Some(value))
    });
    reg(loader, state, count, "net/minecraft/core/NonNullList", "set", "(ILjava/lang/Object;)Ljava/lang/Object;", |state, _, args| {
        let handle = recv_handle(args)?;
        let index = i32_arg(args, 1)?;
        let value = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let slot = st.lists.get_mut(&handle.0).and_then(|list| list.get_mut(usize::try_from(index).ok()?)).ok_or_else(|| format!("NonNullList index {index} out of bounds"))?;
        let old = *slot;
        *slot = value;
        Ok(Some(old))
    });
    reg(loader, state, count, "net/minecraft/core/NonNullList", "size", "()I", |state, _, args| {
        let handle = recv_handle(args)?;
        let size = lock(state).lists.get(&handle.0).map_or(0, Vec::len);
        Ok(Some(JValue::I32(size as i32)))
    });
    reg(loader, state, count, "net/minecraft/core/NonNullList", "clear", "()V", |state, _, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        if let Some(list) = st.lists.get_mut(&handle.0) {
            list.clear();
        }
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/core/NonNullList", "iterator", "()Ljava/util/Iterator;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let snapshot = lock(state).lists.get(&handle.0).cloned().unwrap_or_default();
        let iter_handle = rt.heap.alloc_instance(SHIM_CLASS_ITERATOR, 0);
        lock(state).iterators.insert(iter_handle.0, (snapshot, 0));
        lock(state).iterator_sources.insert(iter_handle.0, handle.0);
        Ok(Some(JValue::Ref(iter_handle)))
    });
    reg(loader, state, count, "net/minecraft/core/NonNullList", "isEmpty", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let empty = lock(state).lists.get(&handle.0).is_none_or(Vec::is_empty);
        Ok(Some(JValue::I32(i32::from(empty))))
    });
    reg(loader, state, count, "net/minecraft/core/NonNullList", "add", "(Ljava/lang/Object;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let value = args.get(1).copied().unwrap_or(JValue::Null);
        lock(state).lists.entry(handle.0).or_default().push(value);
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, state, count, "net/minecraft/core/NonNullList", "addAll", "(Ljava/util/Collection;)Z", |state, _, args| {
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
    reg(loader, state, count, "net/minecraft/world/level/block/state/properties/BooleanProperty", "create", "(Ljava/lang/String;)Lnet/minecraft/world/level/block/state/properties/BooleanProperty;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/world/level/block/state/properties/IntegerProperty", "create", "(Ljava/lang/String;II)Lnet/minecraft/world/level/block/state/properties/IntegerProperty;", |state, rt, args| {
        let name = str_arg(rt, args, 0)?;
        let min = args.get(1).and_then(|v| v.as_i32()).unwrap_or(0);
        let max = args.get(2).and_then(|v| v.as_i32()).unwrap_or(min).max(min);
        let values: Vec<String> = (min..=max.min(min.saturating_add(1024)))
            .map(|n| n.to_string())
            .collect();
        let mut st = lock(state);
        Ok(Some(alloc_property_with_values(crate::classloader::SHIM_CLASS_INTEGER_PROPERTY, rt, &mut st, name, values)))
    });
    reg_ctx(loader, state, count, "net/minecraft/world/level/block/state/StateDefinition$Builder", "add", "([Lnet/minecraft/world/level/block/state/properties/Property;)Lnet/minecraft/world/level/block/state/StateDefinition$Builder;", |loader, state, rt, args| {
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
        reg(loader, state, count, "net/minecraft/world/level/block/state/StateDefinition", "any", desc, |state, _, args| {
            let value = object_prop_get(&lock(state), recv_handle(args)?, "first_state");
            if is_null_value(value) { return Err("StateDefinition.any on an uninitialized definition".into()) }
            Ok(Some(value))
        });
    }
    state_properties::register(loader, state, count);
    for owner in ["net/minecraft/world/level/block/Block", "net/minecraft/world/level/block/state/BlockBehaviour"] {
        reg_ctx(loader, state, count, owner, "<init>", "(Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;)V", move |loader, state, rt, args| {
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
        reg(loader, state, count, owner, "registerDefaultState", "(Lnet/minecraft/world/level/block/state/BlockState;)V", |state, rt, args| {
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
        reg(loader, state, count, owner, "defaultBlockState", "()Lnet/minecraft/world/level/block/state/BlockState;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/world/level/block/Block", "getDescriptionId", "()Ljava/lang/String;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = match lock(state).blocks_air.get(&handle.0).copied() {
            Some(true) => "block.minecraft.air".to_owned(),
            _ => format!("block.object.{}", handle.0),
        };
        Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
    });
    reg(loader, state, count, "net/minecraft/world/level/block/Block", "getName", "()Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let text = match lock(state).blocks_air.get(&handle.0).copied() {
            Some(true) => "block.minecraft.air".to_owned(),
            _ => format!("block.object.{}", handle.0),
        };
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/world/level/block/state/BlockState", "<init>", "()V", |state, _rt, args| {
        let handle = recv_handle(args)?;
        let mut st = lock(state);
        st.block_states.insert(handle.0, BlockStateData { block: JValue::Null, air: true, props: Vec::new() });
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/level/block/state/BlockState", "getBlock", "()Lnet/minecraft/world/level/block/Block;", |state, _, args| {
        let handle = recv_handle(args)?;
        let block = lock(state).block_states.get(&handle.0).map(|data| data.block).unwrap_or(JValue::Null);
        Ok(Some(block))
    });
    reg(loader, state, count, "net/minecraft/world/level/block/state/BlockState", "isAir", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let air = lock(state).block_states.get(&handle.0).is_some_and(|data| data.air);
        Ok(Some(JValue::I32(i32::from(air))))
    });
    reg(loader, state, count, "net/minecraft/world/level/block/state/BlockState", "getValue", "(Lnet/minecraft/world/level/block/state/properties/Property;)Ljava/lang/Comparable;", |state, _, args| {
        let handle = recv_handle(args)?;
        let property = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let key = property_key(&st, property);
        let value = st.block_states.get(&handle.0).and_then(|data| data.props.iter().find(|(k, _, _)| *k == key).map(|(_, _, v)| *v)).unwrap_or(JValue::Null);
        Ok(Some(value))
    });
    reg_ctx(loader, state, count, "net/minecraft/world/level/block/state/BlockState", "setValue", "(Lnet/minecraft/world/level/block/state/properties/Property;Ljava/lang/Comparable;)Ljava/lang/Object;", |loader, state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/world/level/block/state/BlockState", "is", "(Lnet/minecraft/world/level/block/Block;)Z", |state, rt, args| {
        let handle = recv_handle(args)?;
        let block = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let own = st.block_states.get(&handle.0).map(|data| data.block).unwrap_or(JValue::Null);
        let equal = item_identity(rt, &st, own) == item_identity(rt, &st, block);
        Ok(Some(JValue::I32(i32::from(equal))))
    });
    reg(loader, state, count, "net/minecraft/world/level/block/state/BlockState", "hasProperty", "(Lnet/minecraft/world/level/block/state/properties/Property;)Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let property = args.get(1).copied().unwrap_or(JValue::Null);
        let st = lock(state);
        let key = property_key(&st, property);
        let found = st.block_states.get(&handle.0).is_some_and(|data| data.props.iter().any(|(k, _, _)| *k == key));
        Ok(Some(JValue::I32(i32::from(found))))
    });
    reg(loader, state, count, "net/minecraft/world/level/block/state/BlockState", "getProperties", "()Ljava/util/Collection;", |state, rt, args| {
        let handle = recv_handle(args)?;
        let props: Vec<JValue> = lock(state).block_states.get(&handle.0).map(|data| data.props.iter().map(|(_, p, _)| *p).collect()).unwrap_or_default();
        let list_handle = rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
        lock(state).lists.insert(list_handle.0, props);
        Ok(Some(JValue::Ref(list_handle)))
    });
    reg(loader, state, count, "net/minecraft/world/level/block/state/BlockState", "getLightEmission", "(Lnet/minecraft/world/level/block/BlockGetter;Lnet/minecraft/core/BlockPos;)I", |_, _, _| Ok(Some(JValue::I32(0))));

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
            reg(loader, state, count, owner, "getBlockState", "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;", move |_state, rt, args| f(&captured, rt, args));
        }
        {
            let captured = state.clone();
            let f = level_block_entity_getter;
            reg(loader, state, count, owner, "getBlockEntity", "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/entity/BlockEntity;", move |_state, rt, args| f(&captured, rt, args));
        }
    }
    reg(loader, state, count, "net/minecraft/world/level/Level", "isClientSide", "()Z", |state, _, args| {
        let handle = recv_handle(args)?;
        let client = lock(state).levels.get(&handle.0).is_some_and(|level| level.client_side);
        Ok(Some(JValue::I32(i32::from(client))))
    });
    for owner in [
        "net/minecraft/world/level/LevelAccessor",
        "net/minecraft/world/level/BlockGetter",
    ] {
        reg(loader, state, count, owner, "isClientSide", "()Z", |state, _, args| {
            let handle = recv_handle(args)?;
            let client = lock(state).levels.get(&handle.0).is_some_and(|level| level.client_side);
            Ok(Some(JValue::I32(i32::from(client))))
        });
    }
    reg(loader, state, count, "net/minecraft/client/multiplayer/ClientLevel", "isClientSide", "()Z", |_, _, _| Ok(Some(JValue::I32(1))));
    reg(loader, state, count, "net/minecraft/world/level/Level", "getGameTime", "()J", |state, rt, args| {
        let handle = recv_handle(args)?;
        let tick = lock(state).levels.get(&handle.0).map_or_else(|| rt.world.current_tick() as i64, |level| level.game_time);
        Ok(Some(JValue::I64(tick)))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "setBlockAndUpdate", "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;)Z", |state, rt, args| {
        let level_handle = recv_handle(args)?;
        let pos_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Level.setBlockAndUpdate pos missing".to_owned())?;
        let block_state = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let coords = pos_of(rt, &st, pos_handle).ok_or_else(|| "Level.setBlockAndUpdate pos not BlockPos".to_owned())?;
        st.levels.entry(level_handle.0).or_default().blocks.insert(coords, block_state);
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "setBlock", "(Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;I)Z", |state, rt, args| {
        let level_handle = recv_handle(args)?;
        let pos_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Level.setBlock pos missing".to_owned())?;
        let block_state = args.get(2).copied().unwrap_or(JValue::Null);
        let mut st = lock(state);
        let coords = pos_of(rt, &st, pos_handle).ok_or_else(|| "Level.setBlock pos not BlockPos".to_owned())?;
        st.levels.entry(level_handle.0).or_default().blocks.insert(coords, block_state);
        Ok(Some(JValue::I32(1)))
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "removeBlockEntity", "(Lnet/minecraft/core/BlockPos;)V", |state, rt, args| {
        let level_handle = recv_handle(args)?;
        let pos_handle = args.get(1).and_then(|v| v.as_ref()).ok_or_else(|| "Level.removeBlockEntity pos missing".to_owned())?;
        let mut st = lock(state);
        let coords = pos_of(rt, &st, pos_handle).ok_or_else(|| "Level.removeBlockEntity pos not BlockPos".to_owned())?;
        if let Some(level) = st.levels.get_mut(&level_handle.0) {
            level.block_entities.remove(&coords);
        }
        Ok(None)
    });
    reg(loader, state, count, "net/minecraft/world/level/Level", "isLoaded", "(Lnet/minecraft/core/BlockPos;)Z", |_, _, _| Ok(Some(JValue::I32(1))));
    reg(loader, state, count, "net/minecraft/world/level/Level", "hasNeighborSignal", "(Lnet/minecraft/core/BlockPos;)Z", |_, _, _| Ok(Some(JValue::I32(0))));
    reg(loader, state, count, "net/minecraft/world/level/Level", "registryAccess", "()Lnet/minecraft/core/RegistryAccess;", |state, rt, args| {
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
    reg(loader, state, count, "net/minecraft/world/level/block/entity/BlockEntity", "getBlockState", "()Lnet/minecraft/world/level/block/state/BlockState;", |state, rt, args| {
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
    block_entity_level::register(loader, state, count);

}
