//! Isolate the first property write in a block supplier, before `Block.<init>`.
//! Java 21 after vanilla bootstrap returns the receiver, replaces its mapColor
//! function and returns COLOR_GRAY when that function is applied to null.
//!
//! Set `MCHYPER_MAPPED_SERVER_JAR` to `server-1.21.1-20240808.144430-srg.jar`
//! (SHA256 26ca9c40d7e1681190b428583c38816852218e78df3f8bdb60a59a78503aec71).
//! `cargo test --locked -p mchyper-server --test block_properties_layout -- --ignored --nocapture`

use std::sync::Arc;

use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::heap::{HeapObject, JValue};
use mchyper_jvmrt::mc_thunks::McRuntime;
use mchyper_jvmrt::mod_shims::register_default_mod_shims;
use mchyper_jvmrt::platform_loader::PlatformClassIndex;

const PROPERTIES: &str = "net/minecraft/world/level/block/state/BlockBehaviour$Properties";
const COLOR: &str = "net/minecraft/world/level/material/MapColor";

#[test]
#[ignore = "requires MCHYPER_MAPPED_SERVER_JAR with Minecraft 1.21.1 mapped classes"]
fn properties_factory_supports_the_real_map_color_write() {
    let jar = std::env::var_os("MCHYPER_MAPPED_SERVER_JAR").expect("set MCHYPER_MAPPED_SERVER_JAR");
    let index = PlatformClassIndex::from_jars(vec![jar.into()]);
    assert!(index.contains(PROPERTIES), "missing mapped {PROPERTIES}");
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    loader.set_platform_index(Arc::new(index));
    let mut rt = McRuntime::new();
    let color = loader
        .resolve_static_field_shim(COLOR, "COLOR_GRAY", &format!("L{COLOR};"), &mut rt)
        .expect("COLOR_GRAY");
    assert!(color.as_ref().is_some());

    // Call the factory before loading the class, as a supplier can. Allocate
    // the control from the class's field layout without running its constructor.
    let factory = loader
        .invoke_static(PROPERTIES, "of", &format!("()L{PROPERTIES};"), &[], &mut rt)
        .expect("Properties.of()")
        .and_then(JValue::as_ref)
        .expect("factory receiver");
    let control = loader
        .new_instance(PROPERTIES, &mut rt)
        .expect("class layout");
    let slot = loader
        .field_slot(PROPERTIES, "mapColor", "Ljava/util/function/Function;")
        .expect("mapColor field");

    let collision = loader.field_slot(PROPERTIES, "hasCollision", "Z").unwrap();
    assert_eq!(
        rt.heap.get_field(factory, collision).unwrap(),
        JValue::I32(1)
    );
    assert_ne!(
        rt.heap.get_field(control, collision).unwrap(),
        JValue::I32(1)
    );

    for (source, receiver) in [("class layout", control), ("Properties.of()", factory)] {
        let HeapObject::Instance { fields, .. } = rt.heap.object(receiver).unwrap() else {
            panic!("{source} did not yield an instance");
        };
        let before = fields.get(slot).copied();
        eprintln!(
            "{source}: receiver={receiver:?}, fields={}, mapColor slot={slot}",
            fields.len()
        );
        let result = loader.invoke_virtual(
            receiver,
            "mapColor",
            &format!("(L{COLOR};)L{PROPERTIES};"),
            &[color],
            &mut rt,
        );
        assert_eq!(result, Ok(Some(JValue::Ref(receiver))), "{source}.mapColor");
        let stored = rt.heap.get_field(receiver, slot).expect("stored mapColor");
        assert_ne!(before, Some(stored), "{source} must replace the callback");
        let applied = loader.invoke_virtual(
            stored.as_ref().expect("mapColor callback"),
            "apply",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            &[JValue::Null],
            &mut rt,
        );
        assert_eq!(applied, Ok(Some(color)), "{source} must retain the color");
    }
}
