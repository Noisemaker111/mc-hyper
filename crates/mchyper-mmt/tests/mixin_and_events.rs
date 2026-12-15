//! Mixin weaver + unified EventBus tests. Purely structural: fake
//! namespaces and loader event contracts only, no mod/game names.

use std::cell::RefCell;
use std::rc::Rc;

use mchyper_core::BlockPos;
use mchyper_mmt::events::{detect_loader_event_kind, EventBus, EventKind, EventPayload};
use mchyper_mmt::mixin::{
    parse_java_mixins, parse_mixin_config_json, InjectPoint, MixinKind, MixinWeaver,
};

fn hook_src(target: &str, class: &str, body: &str, priority: i32) -> String {
    format!("@Mixin(value = {target}.class, priority = {priority})\nclass {class} {{\n{body}\n}}\n")
}

#[test]
fn mixin_json_and_java_weave_in_priority_order_and_conflicts_fail_closed() {
    // Real-shaped mixins.json parses cleanly; unknown keys ignored.
    let cfg = parse_mixin_config_json(
        "{\r\n  \"required\": false,\r\n  \"minVersion\": \"0.8\",\r\n\
         \"package\": \"com.example.alpha.mixins\",\r\n\
         \"compatibilityLevel\": \"JAVA_21\",\r\n\
         \"mixins\": [\"AlphaHooks\"], \"server\": [\"AlphaServerHooks\"], \"client\": []\r\n}",
    )
    .expect("mixins.json parses");
    assert_eq!(cfg.package, "com.example.alpha.mixins");
    assert_eq!(cfg.compatibility_level.as_deref(), Some("JAVA_21"));
    assert_eq!(cfg.mixins, ["AlphaHooks"]);
    assert_eq!(cfg.server, ["AlphaServerHooks"]);
    assert_eq!(cfg.entry_count(), 2);
    assert!(parse_mixin_config_json("{not json").is_err());

    // Two mods inject at HEAD/TAIL of the same target method.
    let target = "com.example.world.TickHost";
    let alpha_src = hook_src(
        target,
        "AlphaTickHook",
        "    @Inject(method = \"tick\", at = @At(\"HEAD\"), cancellable = true)\n    void alphaHead() {}\n\
         @Inject(method = \"tick\", at = @At(\"TAIL\"))\n    void alphaTail() {}",
        500,
    );
    let beta_src = hook_src(
        target,
        "BetaTickHook",
        "    @Inject(method = \"tick\", at = @At(\"HEAD\"))\n    void betaHead() {}",
        1500,
    );
    let mut alpha_hooks = parse_java_mixins("alpha-mod", &alpha_src);
    let beta_hooks = parse_java_mixins("beta-mod", &beta_src);
    assert_eq!(alpha_hooks.len(), 2);
    assert_eq!(beta_hooks.len(), 1);
    assert_eq!(alpha_hooks[0].target_class, target);
    assert_eq!(alpha_hooks[0].target_method, "tick");
    assert_eq!(alpha_hooks[0].mixin_class, "AlphaTickHook");
    assert_eq!(alpha_hooks[0].priority, 500);
    assert_eq!(alpha_hooks[0].kind, MixinKind::Inject(InjectPoint::Head));
    assert!(alpha_hooks[0].cancellable);
    assert_eq!(alpha_hooks[1].kind, MixinKind::Inject(InjectPoint::Tail));
    assert_eq!(beta_hooks[0].priority, 1500);

    // Register in reverse order: plan must still be deterministic.
    let mut weaver = MixinWeaver::new();
    weaver.register(beta_hooks[0].clone());
    weaver.register(alpha_hooks.pop().expect("tail"));
    weaver.register(alpha_hooks.pop().expect("head"));
    let plan = weaver.build_plan().expect("injects compose");
    assert_eq!(plan.len(), 3);
    let order: Vec<(&str, &str)> = plan
        .ordered
        .iter()
        .map(|h| (h.mod_id.as_str(), h.mixin_class.as_str()))
        .collect();
    assert_eq!(
        order,
        [
            ("alpha-mod", "AlphaTickHook"), // priority 500 HEAD
            ("alpha-mod", "AlphaTickHook"), // priority 500 TAIL (stable kind order)
            ("beta-mod", "BetaTickHook"),   // priority 1500 HEAD
        ]
    );
    let kinds: Vec<MixinKind> = plan.ordered.iter().map(|h| h.kind.clone()).collect();
    assert_eq!(
        kinds,
        [
            MixinKind::Inject(InjectPoint::Head),
            MixinKind::Inject(InjectPoint::Tail),
            MixinKind::Inject(InjectPoint::Head),
        ]
    );
    assert_eq!(plan.hooks_for(target, "tick").len(), 3);
    assert!(plan.hooks_for(target, "missing").is_empty());

    // Conflicting @Redirects from two distinct mods fail closed.
    let invoke = "Lcom/example/world/Host;step()V";
    let make_redirect = |class: &str| {
        format!(
            "@Mixin(com.example.world.TickHost.class)\nclass {class} {{\n\
             @Redirect(method = \"tick\", at = @At(value = \"INVOKE\", target = \"{invoke}\"))\n\
             void hooked() {{}}\n}}"
        )
    };
    let mut conflict_weaver = MixinWeaver::new();
    for (mod_id, src) in [
        ("alpha-mod", make_redirect("AlphaRedirect")),
        ("beta-mod", make_redirect("BetaRedirect")),
    ] {
        let hooks = parse_java_mixins(mod_id, &src);
        assert_eq!(hooks.len(), 1, "{src}");
        assert_eq!(hooks[0].kind, MixinKind::Redirect { target_invoke: invoke.to_string() });
        conflict_weaver.register(hooks.into_iter().next().expect("hook"));
    }
    let err = conflict_weaver.build_plan().expect_err("conflicting redirects");
    let text = err.to_string();
    assert!(text.contains("alpha-mod") && text.contains("beta-mod"), "{text}");
    assert_eq!(err.target_invoke.as_deref(), Some(invoke));

    // Conflicting @Overwrites from two distinct mods also fail closed,
    // while multiple @Injects at HEAD/TAIL compose (proved above).
    let make_overwrite = |class: &str| {
        format!("@Mixin(com.example.world.TickHost.class)\nclass {class} {{\n@Overwrite\nvoid tick() {{}}\n}}")
    };
    let mut ow = MixinWeaver::new();
    for (mod_id, class) in [("alpha-mod", "OWAlpha"), ("beta-mod", "OWBeta")] {
        let hooks = parse_java_mixins(mod_id, &make_overwrite(class));
        assert_eq!(hooks[0].target_method, "tick");
        ow.register(hooks.into_iter().next().expect("hook"));
    }
    let err = ow.build_plan().expect_err("conflicting overwrites");
    assert!(err.to_string().contains("alpha-mod") && err.to_string().contains("beta-mod"));
}

#[test]
fn multi_loader_event_parity_priority_order_and_cancellation() {
    // Forge/NeoForge and Fabric names resolve to identical kinds.
    let pairs: [(&str, &str, EventKind); 5] = [
        ("ServerTickEvent.Pre", "ServerTickEvents.START_SERVER_TICK", EventKind::ServerTickStart),
        ("ServerTickEvent.Post", "ServerTickEvents.END_SERVER_TICK", EventKind::ServerTickEnd),
        ("BlockEvent.BreakEvent", "PlayerBlockBreakEvents.BEFORE", EventKind::BlockBreak),
        ("EntityJoinLevelEvent", "ServerEntityEvents.ENTITY_LOAD", EventKind::EntitySpawn),
        ("PlayerEvent.PlayerLoggedInEvent", "ServerPlayConnectionEvents.JOIN", EventKind::PlayerJoin),
    ];
    for (forge, fabric, kind) in pairs {
        assert_eq!(detect_loader_event_kind(forge), Some(kind), "{forge}");
        assert_eq!(detect_loader_event_kind(fabric), Some(kind), "{fabric}");
    }
    assert_eq!(detect_loader_event_kind("BlockEvent.EntityPlaceEvent"), Some(EventKind::BlockPlace));
    assert_eq!(detect_loader_event_kind("UnrelatedContract"), None);

    // Deterministic priority order (ascending priority value).
    let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let mut bus = EventBus::new();
    for (name, priority) in [("late", 30), ("early", 10), ("mid", 20)] {
        let log = Rc::clone(&log);
        bus.register(EventKind::BlockBreak, priority, format!("m-{name}"), move |p: &mut EventPayload| {
            log.borrow_mut().push(name.to_string());
            p.pos = Some(BlockPos::new(1, 64, -2));
            p.state_id = 7;
        });
    }
    // Unrelated kind must not fire.
    let log2 = Rc::clone(&log);
    bus.register(EventKind::BlockPlace, 1, "m-place", move |_: &mut EventPayload| {
        log2.borrow_mut().push("place".to_string());
    });
    let mut payload = EventPayload::new(EventKind::BlockBreak, 42);
    assert_eq!(bus.dispatch(&mut payload), 3);
    assert_eq!(*log.borrow(), ["early", "mid", "late"]);
    assert_eq!(payload.pos, Some(BlockPos::new(1, 64, -2)));
    assert_eq!(payload.state_id, 7);
    assert_eq!(payload.tick, 42);
    assert_eq!(bus.dispatch_count(EventKind::BlockBreak), 1);
    assert_eq!(bus.total_dispatches(), 1);

    // Cancellation stops lower-priority (later) ordinary listeners,
    // but a cancelled-receiving listener still runs.
    let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let mut bus = EventBus::new();
    let first_log = Rc::clone(&log);
    bus.register(EventKind::BlockBreak, 10, "m-first", move |p: &mut EventPayload| {
        first_log.borrow_mut().push("first".to_string());
        p.cancelled = true;
    });
    let skipped_log = Rc::clone(&log);
    bus.register(EventKind::BlockBreak, 20, "m-skipped", move |_: &mut EventPayload| {
        skipped_log.borrow_mut().push("skipped".to_string());
    });
    let tail_log = Rc::clone(&log);
    bus.register_receiving_cancelled(EventKind::BlockBreak, 30, "m-tail", move |_: &mut EventPayload| {
        tail_log.borrow_mut().push("tail".to_string());
    });
    let mut payload = EventPayload::new(EventKind::BlockBreak, 43);
    assert_eq!(bus.dispatch(&mut payload), 2);
    assert!(payload.cancelled);
    assert_eq!(*log.borrow(), ["first", "tail"]);
    assert_eq!(bus.handler_invocations(), 2);
}
