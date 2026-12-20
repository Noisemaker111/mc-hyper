use super::*;

/// Wave #2: thin host-boundary bridges and core JDK intrinsics from the
/// Pareto gap census. Every bridge reads or mutates real host state and
/// exposes deterministic observable output.
pub(super) fn register_wave2_shims(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {
    // ---- Thin native host-boundary bridges ----
    reg_ctx(
        loader,
        state,
        count,
        "net/neoforged/neoforge/network/handling/IPayloadContext",
        "enqueueWork",
        "(Ljava/lang/Runnable;)Ljava/util/concurrent/CompletableFuture;",
        |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let runnable = args.get(1).copied().unwrap_or(JValue::Null);
            if !is_null_value(runnable) {
                match invoke_object_method(loader, rt, runnable, "run", "()V", &[]) {
                    Ok(_) => {}
                    Err(err) => {
                        if runnable
                            .as_ref()
                            .is_some_and(|handle| loader.lambda_of(handle).is_some())
                        {
                            return Err(err);
                        }
                        loader
                            .invoke_static("java/lang/Runnable", "run", "()V", &[runnable], rt)
                            .map_err(|err| err.to_string())?;
                    }
                }
            }
            let mut st = lock(state);
            let work_items = object_prop_int(&st, handle, "work_items", 0) + 1;
            st.object_props
                .entry(handle.0)
                .or_default()
                .insert("work_items".to_owned(), JValue::I32(work_items));
            let future = alloc_completed_future(rt, &mut st, JValue::Null);
            Ok(Some(future))
        },
    );

    for owner in [
        "net/minecraft/world/entity/Entity",
        "net/minecraft/world/entity/player/Player",
        "net/minecraft/world/entity/LivingEntity",
        "net/minecraft/server/level/ServerPlayer",
        "net/minecraft/world/entity/item/ItemEntity",
    ] {
        reg(
            loader,
            state,
            count,
            owner,
            "getType",
            "()Lnet/minecraft/world/entity/EntityType;",
            |state, rt, args| {
                let handle = recv_handle(args)?;
                let existing = {
                    let st = lock(state);
                    let direct = object_prop_get(&st, handle, "entityType");
                    if !is_null_value(direct) {
                        direct
                    } else {
                        object_prop_get(&st, handle, "entity_type")
                    }
                };
                if !is_null_value(existing) {
                    let mut st = lock(state);
                    set_object_prop(&mut st, handle, "entityType", existing);
                    mirror_field(rt, handle, 0, existing);
                    return Ok(Some(existing));
                }
                let entity_type = rt.heap.alloc_instance(ClassId::OBJECT, 0);
                let value = JValue::Ref(entity_type);
                let marker = JValue::Ref(rt.heap.alloc_string("EntityType".to_owned()));
                let mut st = lock(state);
                st.object_props
                    .entry(entity_type.0)
                    .or_default()
                    .insert("kind".to_owned(), marker);
                set_object_prop(&mut st, handle, "entityType", value);
                set_object_prop(&mut st, handle, "entity_type", value);
                mirror_field(rt, handle, 0, value);
                Ok(Some(value))
            },
        );
    }

    reg(
        loader,
        state,
        count,
        "net/minecraft/network/codec/StreamCodec",
        "apply",
        "(Lnet/minecraft/network/codec/StreamCodec$CodecOperation;)Lnet/minecraft/network/codec/StreamCodec;",
        |state, rt, args| {
            let receiver = recv_handle(args)?;
            let operation = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let mut op_kind: Option<String> = None;
            let mut op_factory: Option<JValue> = None;
            let mut op_max: Option<i32> = None;
            if let Some(op_handle) = operation.as_ref()
                && let Some(props) = st.object_props.get(&op_handle.0)
            {
                if let Some(kind_value) = props.get("codec_operation").copied() {
                    op_kind = heap_string(rt, kind_value);
                }
                op_factory = props
                    .get("factory")
                    .copied()
                    .filter(|value| !is_null_value(*value));
                op_max = props.get("max").and_then(|value| value.as_i32());
            }
            let data = match op_kind.as_deref() {
                Some("list") | Some("collection") => StreamCodecData::Collection {
                    inner: receiver.0,
                    factory: op_factory,
                },
                _ => StreamCodecData::Applied {
                    inner: receiver.0,
                    _operation: operation,
                },
            };
            let derived = alloc_stream_codec(rt, &mut st, data);
            if let Some(handle) = derived.as_ref() {
                let props = st.object_props.entry(handle.0).or_default();
                props.insert("base_codec".to_owned(), JValue::Ref(receiver));
                props.insert("derived_from".to_owned(), JValue::Ref(receiver));
                props.insert("operation".to_owned(), operation);
                if let Some(max) = op_max {
                    props.insert("max".to_owned(), JValue::I32(max));
                }
                if let Some(factory) = op_factory {
                    props.insert("factory".to_owned(), factory);
                }
            }
            Ok(Some(derived))
        },
    );

    reg_ctx(
        loader,
        state,
        count,
        "java/lang/Class",
        "isInstance",
        "(Ljava/lang/Object;)Z",
        |loader, state, rt, args| {
            let class_handle = recv_handle(args)?;
            let target = loader.class_name_of_object(class_handle)
                .ok_or_else(|| "Class.isInstance requires a class mirror".to_owned())?.to_owned();
            let value = args.get(1).copied().unwrap_or(JValue::Null);
            if is_null_value(value) {
                return Ok(Some(JValue::I32(0)));
            }
            let JValue::Ref(object_handle) = value else {
                return Ok(Some(JValue::I32(0)));
            };
            let st = lock(state);
            let actual = resolve_object_class_name(loader, rt, &st, object_handle);
            let matched = class_name_is_assignable(loader, &actual, &target);
            Ok(Some(JValue::I32(i32::from(matched))))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/lang/Class",
        "desiredAssertionStatus",
        "()Z",
        |_, _, _| Ok(Some(JValue::I32(0))),
    );

    reg_ctx(
        loader,
        state,
        count,
        "net/minecraft/commands/CommandSourceStack",
        "sendSuccess",
        "(Ljava/util/function/Supplier;Z)V",
        |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let supplier = args.get(1).copied().unwrap_or(JValue::Null);
            let broadcast = bool_arg(args, 2);
            let message = if is_null_value(supplier) {
                JValue::Null
            } else {
                let supplier_handle = supplier.as_ref();
                match invoke_supplier(loader, rt, supplier) {
                    Ok(value) => value,
                    Err(err) => {
                        if supplier_handle.is_some_and(|handle| loader.lambda_of(handle).is_some()) {
                            return Err(err);
                        }
                        let st = lock(state);
                        let mut message = JValue::Null;
                        if let Some(handle) = supplier_handle {
                            let value = object_prop_get(&st, handle, "value");
                            let message_prop = object_prop_get(&st, handle, "message");
                            if !is_null_value(value) {
                                message = value;
                            } else if !is_null_value(message_prop) {
                                message = message_prop;
                            } else {
                                message = supplier;
                            }
                        }
                        message
                    }
                }
            };
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("feedback".to_owned(), message);
            props.insert("last_feedback".to_owned(), message);
            props.insert("last_success".to_owned(), message);
            props.insert("last_broadcast".to_owned(), JValue::I32(i32::from(broadcast)));
            props.insert("has_feedback".to_owned(), JValue::I32(1));
            let success_count = props
                .get("success_count")
                .and_then(|value| value.as_i32())
                .unwrap_or(0)
                + 1;
            props.insert("success_count".to_owned(), JValue::I32(success_count));
            let feedback_count = props
                .get("feedback_count")
                .and_then(|value| value.as_i32())
                .unwrap_or(0)
                + 1;
            props.insert("feedback_count".to_owned(), JValue::I32(feedback_count));
            Ok(None)
        },
    );
    reg(
        loader,
        state,
        count,
        "net/minecraft/commands/CommandSourceStack",
        "sendFailure",
        "(Lnet/minecraft/network/chat/Component;)V",
        |state, _, args| {
            let handle = recv_handle(args)?;
            let message = args.get(1).copied().unwrap_or(JValue::Null);
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("feedback".to_owned(), message);
            props.insert("last_feedback".to_owned(), message);
            props.insert("last_failure".to_owned(), message);
            props.insert("has_feedback".to_owned(), JValue::I32(1));
            let failure_count = props
                .get("failure_count")
                .and_then(|value| value.as_i32())
                .unwrap_or(0)
                + 1;
            props.insert("failure_count".to_owned(), JValue::I32(failure_count));
            let feedback_count = props
                .get("feedback_count")
                .and_then(|value| value.as_i32())
                .unwrap_or(0)
                + 1;
            props.insert("feedback_count".to_owned(), JValue::I32(feedback_count));
            Ok(None)
        },
    );

    reg(
        loader,
        state,
        count,
        "net/neoforged/neoforge/event/RegisterCommandsEvent",
        "getDispatcher",
        "()Lcom/mojang/brigadier/CommandDispatcher;",
        |state, rt, args| {
            let event = recv_handle(args)?;
            let existing = object_prop_get(&lock(state), event, "dispatcher");
            if !is_null_value(existing) {
                return Ok(Some(existing));
            }
            let dispatcher = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            let commands = rt
                .heap
                .alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0);
            let mut st = lock(state);
            st.lists.entry(commands.0).or_default();
            let props = st.object_props.entry(dispatcher.0).or_default();
            props.insert("event".to_owned(), JValue::Ref(event));
            props.insert("commands".to_owned(), JValue::Ref(commands));
            props.insert("registered_commands".to_owned(), JValue::Ref(commands));
            props.insert("command_names".to_owned(), JValue::Ref(commands));
            props.insert("registered_command_names".to_owned(), JValue::Ref(commands));
            props.insert("command_count".to_owned(), JValue::I32(0));
            set_object_prop(&mut st, event, "dispatcher", JValue::Ref(dispatcher));
            Ok(Some(JValue::Ref(dispatcher)))
        },
    );
    reg(
        loader,
        state,
        count,
        "com/mojang/brigadier/CommandDispatcher",
        "register",
        "(Lcom/mojang/brigadier/builder/LiteralArgumentBuilder;)Lcom/mojang/brigadier/tree/LiteralCommandNode;",
        |state, rt, args| {
            let dispatcher = recv_handle(args)?;
            let builder = args
                .get(1)
                .and_then(|value| value.as_ref())
                .ok_or_else(|| "CommandDispatcher.register builder missing".to_owned())?;
            let builder_props = {
                let st = lock(state);
                let literal = {
                    let direct = object_prop_get(&st, builder, "literal");
                    if !is_null_value(direct) {
                        direct
                    } else {
                        object_prop_get(&st, builder, "name")
                    }
                };
                let mut props = st.object_props.get(&builder.0).cloned().unwrap_or_default();
                props.insert("literal".to_owned(), literal);
                props
            };
            let literal = builder_props
                .get("literal")
                .copied()
                .unwrap_or(JValue::Null);
            let _name_text = heap_string(rt, literal).unwrap_or_default();
            let existing_list = {
                let st = lock(state);
                object_prop_get(&st, dispatcher, "commands").as_ref()
            };
            let list_handle = match existing_list {
                Some(handle) => handle,
                None => rt.heap.alloc_instance(crate::heap::CLASS_ARRAY_LIST, 0),
            };
            let node = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            let mut st = lock(state);
            let list = st.lists.entry(list_handle.0).or_default();
            list.push(literal);
            let command_count = list.len() as i32;
            let dispatcher_props = st.object_props.entry(dispatcher.0).or_default();
            for key in [
                "commands",
                "registered_commands",
                "command_names",
                "registered_command_names",
            ] {
                dispatcher_props.insert(key.to_owned(), JValue::Ref(list_handle));
            }
            dispatcher_props.insert("command_count".to_owned(), JValue::I32(command_count));
            dispatcher_props.insert("last_command".to_owned(), literal);
            dispatcher_props.insert("last_node".to_owned(), JValue::Ref(node));
            let node_props = st.object_props.entry(node.0).or_default();
            node_props.insert("literal".to_owned(), literal);
            node_props.insert("name".to_owned(), literal);
            node_props.insert("dispatcher".to_owned(), JValue::Ref(dispatcher));
            for key in ["command", "requirement", "children"] {
                if let Some(value) = builder_props.get(key).copied() {
                    node_props.insert(key.to_owned(), value);
                }
            }
            Ok(Some(JValue::Ref(node)))
        },
    );
    for owner in [
        "com/mojang/brigadier/tree/LiteralCommandNode",
        "com/mojang/brigadier/tree/CommandNode",
    ] {
        for (method, desc, key) in [
            ("getName", "()Ljava/lang/String;", "name"),
            ("getLiteral", "()Ljava/lang/String;", "literal"),
            ("getCommand", "()Lcom/mojang/brigadier/Command;", "command"),
            ("getRequirement", "()Ljava/util/function/Predicate;", "requirement"),
            ("getDispatcher", "()Lcom/mojang/brigadier/CommandDispatcher;", "dispatcher"),
        ] {
            reg(
                loader,
                state,
                count,
                owner,
                method,
                desc,
                move |state, _, args| {
                    let handle = recv_handle(args)?;
                    let st = lock(state);
                    let value = object_prop_get(&st, handle, key);
                    if key == "name" && is_null_value(value) {
                        Ok(Some(object_prop_get(&st, handle, "literal")))
                    } else {
                        Ok(Some(value))
                    }
                },
            );
        }
    }

    // ---- Core JDK intrinsics ----
    for owner in [
        "java/util/ArrayList",
        "java/util/concurrent/ConcurrentLinkedQueue",
    ] {
        reg_ctx(
            loader,
            state,
            count,
            owner,
            "<init>",
            "(Ljava/util/Collection;)V",
            |loader, state, rt, args| {
                let handle = recv_handle(args)?;
                let source = args.get(1).copied().unwrap_or(JValue::Null);
                let items = extract_collection_items(loader, state, rt, source);
                lock(state).lists.insert(handle.0, items);
                Ok(None)
            },
        );
    }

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
        "java/lang/MatchException",
        "<init>",
        "(Ljava/lang/String;Ljava/lang/Throwable;)V",
        |state, rt, args| {
            let handle = recv_handle(args)?;
            let message = exception_message_arg(rt, args, 1);
            let cause = args.get(2).copied().unwrap_or(JValue::Null);
            let msg_handle = rt.heap.alloc_string(message.clone());
            let mut st = lock(state);
            st.exceptions
                .insert(handle.0, ("java/lang/MatchException".to_owned(), message));
            if !is_null_value(cause) {
                st.object_props
                    .entry(handle.0)
                    .or_default()
                    .insert("cause".to_owned(), cause);
            }
            mirror_field(rt, handle, 0, JValue::Ref(msg_handle));
            Ok(None)
        },
    );
    reg(
        loader,
        state,
        count,
        "java/lang/AssertionError",
        "<init>",
        "()V",
        |state, rt, args| {
            let handle = recv_handle(args)?;
            let msg_handle = rt.heap.alloc_string(String::new());
            let mut st = lock(state);
            st.exceptions
                .insert(handle.0, ("java/lang/AssertionError".to_owned(), String::new()));
            mirror_field(rt, handle, 0, JValue::Ref(msg_handle));
            Ok(None)
        },
    );
    reg(
        loader,
        state,
        count,
        "java/lang/AssertionError",
        "<init>",
        "(Ljava/lang/Object;)V",
        |state, rt, args| {
            let handle = recv_handle(args)?;
            let detail = args.get(1).copied().unwrap_or(JValue::Null);
            let (message, cause) = {
                let st = lock(state);
                let is_exception = detail
                    .as_ref()
                    .is_some_and(|handle| st.exceptions.contains_key(&handle.0));
                let message = if is_exception {
                    exception_display(rt, &st, detail)
                } else {
                    stringify(rt, &st, detail)
                };
                (message, if is_exception { Some(detail) } else { None })
            };
            let msg_handle = rt.heap.alloc_string(message.clone());
            let mut st = lock(state);
            st.exceptions
                .insert(handle.0, ("java/lang/AssertionError".to_owned(), message));
            if let Some(cause) = cause {
                st.object_props
                    .entry(handle.0)
                    .or_default()
                    .insert("cause".to_owned(), cause);
            }
            mirror_field(rt, handle, 0, JValue::Ref(msg_handle));
            Ok(None)
        },
    );
    reg(
        loader,
        state,
        count,
        "java/lang/RuntimeException",
        "<init>",
        "(Ljava/lang/Throwable;)V",
        |state, rt, args| {
            let handle = recv_handle(args)?;
            let cause = args.get(1).copied().unwrap_or(JValue::Null);
            let message = {
                let st = lock(state);
                if is_null_value(cause) {
                    String::new()
                } else {
                    exception_display(rt, &st, cause)
                }
            };
            let msg_handle = rt.heap.alloc_string(message.clone());
            let mut st = lock(state);
            st.exceptions
                .insert(handle.0, ("java/lang/RuntimeException".to_owned(), message));
            if !is_null_value(cause) {
                st.object_props
                    .entry(handle.0)
                    .or_default()
                    .insert("cause".to_owned(), cause);
            }
            mirror_field(rt, handle, 0, JValue::Ref(msg_handle));
            Ok(None)
        },
    );
    for owner in ["java/lang/Throwable", "java/lang/Exception", "java/lang/RuntimeException", "java/lang/IllegalArgumentException", "java/lang/IllegalStateException"] {
        reg(loader, state, count, owner, "<init>", "(Ljava/lang/String;Ljava/lang/Throwable;)V", move |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            st.exceptions.insert(handle.0, (owner.to_owned(), exception_message_arg(rt, args, 1)));
            set_object_prop(&mut st, handle, "detailMessage", args[1]);
            set_object_prop(&mut st, handle, "cause", args[2]);
            Ok(None)
        });
    }
    let init_error = "java/lang/ExceptionInInitializerError";
    reg(loader, state, count, init_error, "<init>", "(Ljava/lang/Throwable;)V", |state, _, args| {
        set_object_prop(&mut lock(state), recv_handle(args)?, "cause", args[1]);
        Ok(None)
    });
    reg(loader, state, count, init_error, "getException", "()Ljava/lang/Throwable;", |state, _, args| {
        Ok(Some(object_prop_get(&lock(state), recv_handle(args)?, "cause")))
    });
    for owner in [
        init_error,
        "java/lang/Throwable",
        "java/lang/Exception",
        "java/lang/RuntimeException",
        "java/lang/IllegalArgumentException",
        "java/lang/IllegalStateException",
        "java/lang/NullPointerException",
        "java/lang/AssertionError",
        "java/lang/MatchException",
    ] {
        reg_ctx(loader, state, count, owner, "getMessage", "()Ljava/lang/String;", |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let st = lock(state);
            // A missing message is null. Preserve an explicitly supplied empty
            // string (and its identity) as well as real JDK throwable fields.
            if let Some(detail) = st.object_props.get(&handle.0).and_then(|p| p.get("detailMessage")) {
                return Ok(Some(*detail));
            }
            if let Some((_, message)) = st.exceptions.get(&handle.0) {
                return Ok(Some(JValue::Ref(rt.heap.alloc_string(message.clone()))));
            }
            Ok(Some(loader.get_instance_field_by_name(handle, "detailMessage", rt).unwrap_or(JValue::Null)))
        });
        reg(
            loader,
            state,
            count,
            owner,
            "getCause",
            "()Ljava/lang/Throwable;",
            |state, _, args| {
                let handle = recv_handle(args)?;
                Ok(Some(object_prop_get(&lock(state), handle, "cause")))
            },
        );
    }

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

    reg_ctx(
        loader,
        state,
        count,
        "java/util/function/BiConsumer",
        "accept",
        "(Ljava/lang/Object;Ljava/lang/Object;)V",
        |loader, state, rt, args| {
            let handle = recv_handle(args)?;
            let first = args.get(1).copied().unwrap_or(JValue::Null);
            let second = args.get(2).copied().unwrap_or(JValue::Null);
            let is_lambda = loader.lambda_of(handle).is_some();
            let is_loaded = loader
                .class_name_of_handle(handle, rt)
                .and_then(|name| loader.loaded_class(&name).map(|_| ()))
                .is_some();
            if is_lambda || is_loaded {
                match loader.invoke_virtual(
                    handle,
                    "accept",
                    "(Ljava/lang/Object;Ljava/lang/Object;)V",
                    &[first, second],
                    rt,
                ) {
                    Ok(_) => return Ok(None),
                    Err(err) if is_lambda => return Err(err),
                    Err(_) => {}
                }
            }
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert("accepted_first".to_owned(), first);
            props.insert("accepted_second".to_owned(), second);
            let accepted = props
                .get("accept_count")
                .and_then(|value| value.as_i32())
                .unwrap_or(0)
                + 1;
            props.insert("accept_count".to_owned(), JValue::I32(accepted));
            Ok(None)
        },
    );

    for owner in [
        "java/lang/Throwable",
        "java/lang/Exception",
        "java/lang/RuntimeException",
        "java/lang/AssertionError",
        "java/lang/MatchException",
    ] {
        reg(
            loader,
            state,
            count,
            owner,
            "addSuppressed",
            "(Ljava/lang/Throwable;)V",
            |state, _, args| {
                let handle = recv_handle(args)?;
                let suppressed = args.get(1).copied().unwrap_or(JValue::Null);
                if suppressed.as_ref() == Some(handle) {
                    return Err("IllegalArgumentException: self-suppression not permitted".to_owned());
                }
                lock(state)
                    .suppressed
                    .entry(handle.0)
                    .or_default()
                    .push(suppressed);
                Ok(None)
            },
        );
        reg(
            loader,
            state,
            count,
            owner,
            "getSuppressed",
            "()[Ljava/lang/Throwable;",
            |state, rt, args| {
                let handle = recv_handle(args)?;
                let items = lock(state)
                    .suppressed
                    .get(&handle.0)
                    .cloned()
                    .unwrap_or_default();
                Ok(Some(alloc_object_array(rt, &items)))
            },
        );
    }

    reg(
        loader,
        state,
        count,
        "java/util/Set",
        "of",
        "()Ljava/util/Set;",
        |state, rt, _| {
            let mut st = lock(state);
            Ok(Some(alloc_hash_set(rt, &mut st, Vec::new())))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Set",
        "of",
        "(Ljava/lang/Object;)Ljava/util/Set;",
        |state, rt, args| {
            let items = vec![args.first().copied().unwrap_or(JValue::Null)];
            let dedup = {
                let st = lock(state);
                dedup_values(rt, &st, items)
            };
            let mut st = lock(state);
            Ok(Some(alloc_hash_set(rt, &mut st, dedup)))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Set",
        "of",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Set;",
        |state, rt, args| {
            let items = vec![
                args.first().copied().unwrap_or(JValue::Null),
                args.get(1).copied().unwrap_or(JValue::Null),
            ];
            let dedup = {
                let st = lock(state);
                dedup_values(rt, &st, items)
            };
            let mut st = lock(state);
            Ok(Some(alloc_hash_set(rt, &mut st, dedup)))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Set",
        "of",
        "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Set;",
        |state, rt, args| {
            let items = vec![
                args.first().copied().unwrap_or(JValue::Null),
                args.get(1).copied().unwrap_or(JValue::Null),
                args.get(2).copied().unwrap_or(JValue::Null),
            ];
            let dedup = {
                let st = lock(state);
                dedup_values(rt, &st, items)
            };
            let mut st = lock(state);
            Ok(Some(alloc_hash_set(rt, &mut st, dedup)))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Set",
        "of",
        "([Ljava/lang/Object;)Ljava/util/Set;",
        |state, rt, args| {
            let mut items = Vec::new();
            if let Some(array) = args.first().and_then(|value| value.as_ref()) {
                let len = array_len_of(rt, array).unwrap_or(0);
                for index in 0..len {
                    items.push(array_elem_of(rt, array, index).unwrap_or(JValue::Null));
                }
            }
            let dedup = {
                let st = lock(state);
                dedup_values(rt, &st, items)
            };
            let mut st = lock(state);
            Ok(Some(alloc_hash_set(rt, &mut st, dedup)))
        },
    );

    for owner in [
        "java/util/List",
        "java/util/ArrayList",
        "java/util/Collection",
        "java/util/AbstractList",
    ] {
        reg(
            loader,
            state,
            count,
            owner,
            "remove",
            "(Ljava/lang/Object;)Z",
            |state, rt, args| {
                let handle = recv_handle(args)?;
                let needle = args.get(1).copied().unwrap_or(JValue::Null);
                let mut st = lock(state);
                let position = {
                    let list = st
                        .lists
                        .get(&handle.0)
                        .ok_or_else(|| "remove on non-list".to_owned())?;
                    list.iter()
                        .position(|value| values_equal(rt, &st, *value, needle))
                };
                match position {
                    Some(index) => {
                        if let Some(list) = st.lists.get_mut(&handle.0) {
                            list.remove(index);
                        }
                        Ok(Some(JValue::I32(1)))
                    }
                    None => Ok(Some(JValue::I32(0))),
                }
            },
        );
    }

    reg(
        loader,
        state,
        count,
        "java/util/Iterator",
        "remove",
        "()V",
        |state, rt, args| {
            let handle = recv_handle(args)?;
            let mut st = lock(state);
            let source = st.iterator_sources.get(&handle.0).copied();
            let removed = {
                let (items, cursor) = st
                    .iterators
                    .get_mut(&handle.0)
                    .ok_or_else(|| "remove on non-iterator".to_owned())?;
                if *cursor == 0 {
                    return Err("IllegalStateException: remove before next".to_owned());
                }
                let index = *cursor - 1;
                let removed = items
                    .get(index)
                    .copied()
                    .ok_or_else(|| "IllegalStateException".to_owned())?;
                items.remove(index);
                *cursor = index;
                removed
            };
            if let Some(source) = source {
                let snapshot_list = st.lists.get(&source).cloned();
                if let Some(list_snapshot) = snapshot_list {
                    let position = list_snapshot
                        .iter()
                        .position(|value| values_equal(rt, &st, *value, removed));
                    if let Some(position) = position
                        && let Some(list) = st.lists.get_mut(&source)
                        && position < list.len()
                    {
                        list.remove(position);
                    }
                } else {
                    let snapshot_set = st.sets.get(&source).cloned();
                    if let Some(set_snapshot) = snapshot_set {
                        let position = set_snapshot
                            .iter()
                            .position(|value| values_equal(rt, &st, *value, removed));
                        if let Some(position) = position
                            && let Some(set) = st.sets.get_mut(&source)
                            && position < set.len()
                        {
                            set.remove(position);
                        }
                    }
                }
            }
            let props = st.object_props.entry(handle.0).or_default();
            let removed_count = props
                .get("removed_count")
                .and_then(|value| value.as_i32())
                .unwrap_or(0)
                + 1;
            props.insert("removed_count".to_owned(), JValue::I32(removed_count));
            Ok(None)
        },
    );

    reg(
        loader,
        state,
        count,
        "java/util/Comparator",
        "comparing",
        "(Ljava/util/function/Function;)Ljava/util/Comparator;",
        |state, rt, args| {
            let function = args.first().copied().unwrap_or(JValue::Null);
            let handle = rt.heap.alloc_instance(ClassId::OBJECT, 0);
            let mut st = lock(state);
            let props = st.object_props.entry(handle.0).or_default();
            props.insert(
                "kind".to_owned(),
                JValue::Ref(rt.heap.alloc_string("comparing".to_owned())),
            );
            props.insert("fn".to_owned(), function);
            Ok(Some(JValue::Ref(handle)))
        },
    );

    reg(
        loader,
        state,
        count,
        "java/util/Random",
        "<init>",
        "()V",
        |state, _, args| {
            let handle = recv_handle(args)?;
            lock(state)
                .random_seed
                .insert(handle.0, 0x1234_5678_9ABC_DEF0);
            Ok(None)
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Random",
        "<init>",
        "(J)V",
        |state, _, args| {
            let handle = recv_handle(args)?;
            let seed = i64_arg(args, 1)? as u64;
            lock(state).random_seed.insert(handle.0, seed);
            Ok(None)
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Random",
        "nextInt",
        "()I",
        |state, _, args| {
            let handle = recv_handle(args)?;
            let value = next_splitmix64(&mut lock(state), handle.0);
            Ok(Some(JValue::I32(value as i32)))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Random",
        "nextInt",
        "(I)I",
        |state, _, args| {
            let handle = recv_handle(args)?;
            let bound = i32_arg(args, 1)?;
            if bound <= 0 {
                return Err(format!("bound must be positive: {bound}"));
            }
            let value = next_splitmix64(&mut lock(state), handle.0) as u32;
            Ok(Some(JValue::I32((value % bound as u32) as i32)))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Random",
        "nextLong",
        "()J",
        |state, _, args| {
            let handle = recv_handle(args)?;
            let value = next_splitmix64(&mut lock(state), handle.0);
            Ok(Some(JValue::I64(value as i64)))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Random",
        "nextFloat",
        "()F",
        |state, _, args| {
            let handle = recv_handle(args)?;
            let value = next_splitmix64(&mut lock(state), handle.0);
            Ok(Some(JValue::F64(f64::from(
                (value >> 40) as f32 / (1_u32 << 24) as f32,
            ))))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Random",
        "nextDouble",
        "()D",
        |state, _, args| {
            let handle = recv_handle(args)?;
            let value = next_splitmix64(&mut lock(state), handle.0);
            Ok(Some(JValue::F64(
                (value >> 11) as f64 / (1_u64 << 53) as f64,
            )))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Random",
        "nextBoolean",
        "()Z",
        |state, _, args| {
            let handle = recv_handle(args)?;
            let value = next_splitmix64(&mut lock(state), handle.0);
            Ok(Some(JValue::I32(i32::from((value & 1) != 0))))
        },
    );
    reg(
        loader,
        state,
        count,
        "java/util/Random",
        "setSeed",
        "(J)V",
        |state, _, args| {
            let handle = recv_handle(args)?;
            let seed = i64_arg(args, 1)? as u64;
            lock(state).random_seed.insert(handle.0, seed);
            Ok(None)
        },
    );
}
