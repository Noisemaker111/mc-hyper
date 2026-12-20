use mchyper_aot::real_mod_aot::CraneliftClassloaderExecutor;
use mchyper_jvmrt::{
    classloader::ModClassLoader, heap::JValue, mc_thunks::McRuntime,
    mod_shims::register_default_mod_shims, platform_loader::PlatformClassIndex,
};
use std::{path::PathBuf, sync::Arc};

#[test]
#[ignore = "requires MCHYPER_JDK"]
fn java_float_decimals_match_in_both_modes() {
    let home = PathBuf::from(std::env::var_os("MCHYPER_JDK").unwrap());
    let platform = Arc::new(PlatformClassIndex::from_jars(vec![
        home.join("jmods/java.base.jmod"),
    ]));
    for native in [false, true] {
        eprintln!("native={native}");
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        loader.set_platform_index(platform.clone());
        if native {
            loader.set_native_executor(Box::new(CraneliftClassloaderExecutor::new()));
        }
        let mut rt = McRuntime::new();
        for (value, expected) in [
            (1.5f32, "1.5"),
            (0.15, "0.15"),
            (0.1, "0.1"),
            (3.5e-6, "3.5E-6"),
        ] {
            let string = loader
                .invoke_static(
                    "java/lang/Float",
                    "toString",
                    "(F)Ljava/lang/String;",
                    &[JValue::F64(f64::from(value))],
                    &mut rt,
                )
                .unwrap()
                .unwrap();
            assert_eq!(
                rt.heap.java_string(string.as_ref().unwrap()).unwrap(),
                expected
            );
            let parsed = loader.invoke_static(
                "java/lang/Float",
                "parseFloat",
                "(Ljava/lang/String;)F",
                &[string],
                &mut rt,
            );
            assert_eq!(parsed.unwrap(), Some(JValue::F64(f64::from(value))));
        }
        if native {
            assert!(loader.native_exec_stats().1 > 0);
        }
    }
}
