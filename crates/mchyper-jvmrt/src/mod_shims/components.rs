//! Shims standing in for chat `Component` / `MutableComponent`.

use super::*;

pub(super) fn register(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {

    // Abstract functional interfaces have no fallback implementation.
    // Dispatch concrete receivers and captured lambdas in the loader.

    // ---- Shim Pack #2: Component / MutableComponent ----
    reg(loader, state, count, "net/minecraft/network/chat/Component", "literal", "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/network/chat/Component", "translatable", "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
        let text = str_arg(rt, args, 0)?;
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, text, &mut st)))
    });
    reg(loader, state, count, "net/minecraft/network/chat/Component", "empty", "()Lnet/minecraft/network/chat/MutableComponent;", |state, rt, _| {
        let mut st = lock(state);
        Ok(Some(alloc_component(rt, String::new(), &mut st)))
    });
    for owner in ["net/minecraft/network/chat/Component", "net/minecraft/network/chat/MutableComponent"] {
        reg(loader, state, count, owner, "getString", "()Ljava/lang/String;", |state, rt, args| {
            let handle = recv_handle(args)?;
            let text = lock(state).components.get(&handle.0).cloned().unwrap_or_default();
            Ok(Some(JValue::Ref(rt.heap.alloc_string(text))))
        });
        reg(loader, state, count, owner, "append", "(Ljava/lang/Object;)Lnet/minecraft/network/chat/MutableComponent;", |state, rt, args| {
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
        reg_ctx(loader, state, count, owner, "getStyle", "()Lnet/minecraft/network/chat/Style;", |loader, state, rt, args| {
            component_style(loader, state, rt, recv_handle(args)?).map(Some)
        });
    }
    reg_ctx(loader, state, count, "net/minecraft/network/chat/MutableComponent", "withStyle",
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

    for owner in ["net/minecraft/network/chat/Component", "net/minecraft/network/chat/MutableComponent"] {
        loader.restrict_shim_receiver(owner, &["getStyle", "setStyle", "withStyle"], SHIM_CLASS_COMPONENT);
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
}
