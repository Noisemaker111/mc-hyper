//! Bukkit/Paper/Bungee/Velocity plugin bridge proof: real in-memory
//! ZIP plugin jars, topological load order, fail-closed missing/cyclic
//! dependencies, command + alias dispatch, and a Paper BlockBreak
//! listener cancelling an event before a lower-priority mod listener
//! on the unified EventBus. Fake plugin/command names only.

use std::cell::RefCell;
use std::io::Write as _;
use std::rc::Rc;

use mchyper_core::BlockPos;
use mchyper_mmt::events::{EventKind, EventPayload};
use mchyper_mmt::plugin_bridge::{
    parse_bungee_yml, parse_plugin_jar, resolve_load_order, PluginEvent, PluginLifecycle,
    PluginLoadError, PluginPlatform, PluginRegistry,
};

fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    zip(entries, false)
}

fn deflated_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    zip(entries, true)
}

fn zip(entries: &[(&str, &[u8])], deflate: bool) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let payload: Vec<u8> = if deflate {
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(data).expect("deflate write");
            encoder.finish().expect("deflate finish")
        } else {
            (*data).to_vec()
        };
        let method: u16 = if deflate { 8 } else { 0 };
        let offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

const CORE_YML: &str = "name: CoreLib\nversion: '1.0'\nmain: com.example.core.Main\napi-version: '1.20'\n\
commands:\n  corelib:\n    description: Core info\n    aliases: [cl, core]\n    permission: core.use\n\
permissions:\n  core.use:\n    default: true\n";

const ECON_YML: &str = "name: EconPlugin\nversion: '2.1'\nmain: com.example.econ.Main\napi-version: '1.20'\n\
dependencies:\n  server:\n    CoreLib:\n      load: BEFORE\n      required: true\n\
commands:\n  econ:\n    description: Economy\n    aliases:\n      - eco\n      - money\npermissions:\n  econ.use:\n    default: true\n";

const SHOP_JSON: &str = r#"{"id":"shopplugin","name":"ShopPlugin","version":"3.0","main":"com.example.shop.Main",
"dependencies":[{"id":"EconPlugin"}],"softdepend":["CoreLib"],
"commands":[{"name":"buy","aliases":["b","store"],"permission":"shop.use","description":"Buy"}],
"permissions":["shop.use"]}"#;

fn core_jar() -> Vec<u8> {
    stored_zip(&[("plugin.yml", CORE_YML.as_bytes())])
}

fn econ_jar() -> Vec<u8> {
    // Deflated entry proves the deflate path of the ZIP reader.
    deflated_zip(&[("paper-plugin.yml", ECON_YML.as_bytes())])
}

fn shop_jar() -> Vec<u8> {
    stored_zip(&[("velocity-plugin.json", SHOP_JSON.as_bytes())])
}

#[test]
fn parses_bukkit_paper_and_velocity_descriptors_from_jar_bytes() {
    let core = parse_plugin_jar(&core_jar()).expect("bukkit descriptor parses");
    assert_eq!(core.platform, PluginPlatform::Bukkit);
    assert_eq!(core.name, "CoreLib");
    assert_eq!(core.version, "1.0");
    assert_eq!(core.main_class, "com.example.core.Main");
    assert_eq!(core.api_version.as_deref(), Some("1.20"));
    assert_eq!(core.commands.len(), 1);
    assert_eq!(core.commands[0].name, "corelib");
    assert_eq!(core.commands[0].aliases, ["cl", "core"]);
    assert_eq!(core.commands[0].permission.as_deref(), Some("core.use"));
    assert_eq!(core.permissions, ["core.use"]);

    let econ = parse_plugin_jar(&econ_jar()).expect("paper descriptor parses (deflated)");
    assert_eq!(econ.platform, PluginPlatform::Paper);
    assert_eq!(econ.name, "EconPlugin");
    assert_eq!(econ.depend, ["CoreLib"]);
    assert!(econ.softdepend.is_empty());
    assert_eq!(econ.commands[0].aliases, ["eco", "money"]);

    let shop = parse_plugin_jar(&shop_jar()).expect("velocity descriptor parses");
    assert_eq!(shop.platform, PluginPlatform::Velocity);
    assert_eq!(shop.name, "ShopPlugin");
    assert_eq!(shop.depend, ["EconPlugin"]);
    assert_eq!(shop.softdepend, ["CoreLib"]);
    assert_eq!(shop.commands[0].name, "buy");
    assert_eq!(shop.commands[0].aliases, ["b", "store"]);
    assert_eq!(shop.permissions, ["shop.use"]);

    let bungee = parse_bungee_yml(
        "name: ProxyBridge\nversion: '0.9'\nmain: com.example.proxy.Main\ndepends:\n  - CoreLib\n",
    )
    .expect("bungee descriptor parses");
    assert_eq!(bungee.platform, PluginPlatform::Bungee);
    assert_eq!(bungee.depend, ["CoreLib"]);

    assert_eq!(
        parse_plugin_jar(b"not a zip"),
        Err(PluginLoadError::InvalidJar(
            "truncated zip end-of-central-directory".into()
        ))
    );
    let empty_jar = stored_zip(&[("data.txt", b"hello")]);
    assert_eq!(parse_plugin_jar(&empty_jar), Err(PluginLoadError::MissingDescriptor));
}

#[test]
fn load_order_is_topological_and_fail_closed() {
    let core = parse_plugin_jar(&core_jar()).expect("core");
    let econ = parse_plugin_jar(&econ_jar()).expect("econ");
    let shop = parse_plugin_jar(&shop_jar()).expect("shop");

    // Input order must not matter: CoreLib -> EconPlugin -> ShopPlugin.
    let order = resolve_load_order(&[shop.clone(), core.clone(), econ.clone()])
        .expect("load order resolves");
    assert_eq!(order, ["CoreLib", "EconPlugin", "ShopPlugin"]);

    // Missing hard dependency rejects the whole batch (no partial order).
    let mut needy = econ.clone();
    needy.depend = vec!["MissingLib".to_string()];
    assert_eq!(
        resolve_load_order(&[core.clone(), needy]),
        Err(PluginLoadError::MissingDependency {
            plugin: "EconPlugin".to_string(),
            dependency: "MissingLib".to_string(),
        })
    );

    // Absent soft dependencies are ignored, present ones order first.
    let mut soft_only = shop.clone();
    soft_only.depend.clear();
    let order = resolve_load_order(&[soft_only, core.clone()]).expect("soft order resolves");
    assert_eq!(order, ["CoreLib", "ShopPlugin"]);

    // A cycle rejects with the remaining names, sorted.
    let mut a = core.clone();
    a.name = "AlphaPlugin".to_string();
    a.depend = vec!["BetaPlugin".to_string()];
    let mut b = core.clone();
    b.name = "BetaPlugin".to_string();
    b.depend = vec!["AlphaPlugin".to_string()];
    assert_eq!(
        resolve_load_order(&[b, a]),
        Err(PluginLoadError::DependencyCycle(vec![
            "AlphaPlugin".to_string(),
            "BetaPlugin".to_string(),
        ]))
    );
}

#[test]
fn registry_dispatches_commands_by_name_and_alias() {
    let core = parse_plugin_jar(&core_jar()).expect("core");
    let econ = parse_plugin_jar(&econ_jar()).expect("econ");
    let shop = parse_plugin_jar(&shop_jar()).expect("shop");

    let mut registry = PluginRegistry::new();
    let order = registry
        .register_all(vec![shop, econ, core])
        .expect("register all");
    assert_eq!(order, ["CoreLib", "EconPlugin", "ShopPlugin"]);
    assert_eq!(registry.descriptors().len(), 3);
    assert_eq!(registry.plugin("econplugin").map(|d| d.name.as_str()), Some("EconPlugin"));

    let by_alias = registry
        .dispatch_command("CL", "Steve", &["status".to_string()])
        .expect("alias dispatch");
    assert_eq!(by_alias.plugin, "CoreLib");
    assert_eq!(by_alias.command, "corelib");
    assert_eq!(by_alias.sender, "Steve");
    assert_eq!(by_alias.args, ["status"]);

    let by_name = registry
        .dispatch_command("buy", "Alex", &["apple".to_string(), "3".to_string()])
        .expect("name dispatch");
    assert_eq!(by_name.plugin, "ShopPlugin");
    assert_eq!(by_name.command, "buy");
    assert_eq!(by_name.args, ["apple", "3"]);

    assert!(registry.dispatch_command("no_such_command", "Steve", &[]).is_none());

    // Registering a colliding command fails closed and changes nothing.
    let mut conflict = parse_plugin_jar(&shop_jar()).expect("shop again");
    conflict.name = "OtherShop".to_string();
    conflict.depend.clear();
    conflict.softdepend.clear();
    assert_eq!(
        conflict.commands[0].name, "buy",
        "fixture sanity"
    );
    let before = registry.descriptors().len();
    assert_eq!(
        registry.register_plugin(conflict),
        Err(PluginLoadError::DuplicateCommand("buy".to_string()))
    );
    assert_eq!(registry.descriptors().len(), before);
}

#[test]
fn paper_block_break_cancels_before_lower_priority_mod_listener() {
    let core = parse_plugin_jar(&core_jar()).expect("core");
    let econ = parse_plugin_jar(&econ_jar()).expect("econ");
    let shop = parse_plugin_jar(&shop_jar()).expect("shop");

    let mut registry = PluginRegistry::new();
    registry
        .register_all(vec![shop, econ, core])
        .expect("register all");

    // Lifecycle events are recorded by the registry.
    let mut ignored = EventPayload::new(EventKind::BlockBreak, 1);
    assert_eq!(
        registry.dispatch_plugin_event(PluginEvent::PluginEnable, "EconPlugin", &mut ignored),
        0
    );
    assert!(registry.is_enabled("EconPlugin"));
    assert_eq!(registry.lifecycle_log().len(), 1);
    assert_eq!(registry.lifecycle_log()[0].1, PluginLifecycle::Enable);
    assert_eq!(registry.lifecycle_log()[0].2, PluginEvent::PluginEnable);

    // Paper plugin listener (priority 10) cancels; the lower-priority
    // (later) mod listener on the SAME bus must be skipped.
    let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let paper_log = Rc::clone(&log);
    assert!(registry.register_plugin_listener(
        PluginEvent::BlockBreak,
        10,
        "EconPlugin",
        move |payload: &mut EventPayload| {
            paper_log.borrow_mut().push("paper".to_string());
            payload.cancelled = true;
            payload.pos = Some(BlockPos::new(4, 64, -9));
        },
    ));
    let mod_log = Rc::clone(&log);
    registry.event_bus_mut().register(
        EventKind::BlockBreak,
        20,
        "example-mod",
        move |_: &mut EventPayload| {
            mod_log.borrow_mut().push("mod".to_string());
        },
    );

    let mut payload = EventPayload::new(EventKind::ServerTickStart, 99);
    let invoked = registry.dispatch_plugin_event(PluginEvent::BlockBreak, "EconPlugin", &mut payload);
    assert_eq!(invoked, 1);
    assert!(payload.cancelled);
    assert_eq!(payload.kind, EventKind::BlockBreak);
    assert_eq!(payload.pos, Some(BlockPos::new(4, 64, -9)));
    assert_eq!(*log.borrow(), ["paper"]);
    assert_eq!(registry.event_bus().handler_invocations(), 1);

    // Disable is recorded; enabled state flips back.
    assert_eq!(
        registry.dispatch_plugin_event(PluginEvent::PluginDisable, "EconPlugin", &mut payload),
        0
    );
    assert!(!registry.is_enabled("EconPlugin"));
    assert_eq!(registry.lifecycle_log().len(), 2);
    assert_eq!(registry.lifecycle_log()[1].1, PluginLifecycle::Disable);
}
