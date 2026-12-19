//! A branch can skip a local-to-local copy even when both values dominate
//! the join. Check the native selection, the caller-visible result and a
//! side effect which must happen only once.
use mchyper_aot::real_mod_aot::CraneliftClassloaderExecutor;
use mchyper_jvmrt::{
    classloader::ModClassLoader, heap::JValue, mc_thunks::McRuntime,
    mod_shims::register_default_mod_shims, platform_loader::PlatformClassIndex,
};
use std::{fs, path::PathBuf, process::Command, sync::Arc};

const SOURCE: &str = r#"
import java.lang.invoke.MethodType;
public class LocalMerge {
    static int calls;
    static int pick(int first, int second, int flag) {
        calls++;
        if (flag != 0) first = second;
        return first;
    }
    static int overwrite(int first, int second, int flag) {
        if (flag != 0) first = second;
        first = second + 17;
        return first;
    }
    static int signature() {
        MethodType t = MethodType.methodType(String.class, String.class, Long.class);
        MethodType e = t.erase();
        if (e.returnType()!=Object.class || e.parameterType(0)!=Object.class || e.parameterType(1)!=Object.class) return -1;
        return t.parameterType(1)==Long.class && t.returnType()==String.class ? 83 : -2;
    }
    public static void main(String[] args) {
        System.out.println(pick(11, 37, 0));
        System.out.println(pick(11, 37, 1));
        System.out.println(calls);
        System.out.println(overwrite(11, 37, 0));
        System.out.println(signature());
    }
}
"#;
#[test]
#[ignore = "set MCHYPER_JDK to a pinned JDK 21"]
fn aliased_local_merges_match_selected_jdk() {
    let home = PathBuf::from(std::env::var_os("MCHYPER_JDK").unwrap());
    let dir = std::env::temp_dir().join(format!("mchyper-local-merge-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let tool = |name: &str| {
        Command::new(
            home.join("bin")
                .join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
        )
    };
    fs::write(dir.join("LocalMerge.java"), SOURCE).unwrap();
    assert!(
        tool("javac")
            .current_dir(&dir)
            .arg("LocalMerge.java")
            .status()
            .unwrap()
            .success()
    );
    let output = tool("java")
        .current_dir(&dir)
        .args(["-cp", ".", "LocalMerge"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stock: Vec<i32> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|s| s.parse().unwrap())
        .collect();
    assert_eq!(stock, [11, 37, 2, 54, 83]);
    let bytes = fs::read(dir.join("LocalMerge.class")).unwrap();
    fs::remove_dir_all(dir).unwrap();
    let index = Arc::new(PlatformClassIndex::from_jars(vec![
        home.join("jmods/java.base.jmod"),
    ]));
    for native in [false, true] {
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        loader.set_platform_index(index.clone());
        loader.capture_platform_init_errors();
        if native {
            loader.set_native_executor(Box::new(CraneliftClassloaderExecutor::new()));
        }
        loader.define_class_bytes(&bytes).unwrap();
        let mut rt = McRuntime::new();
        for (name, flag, i) in [("pick", 0, 0), ("pick", 1, 1), ("overwrite", 0, 3)] {
            let args = [11, 37, flag].map(JValue::I32);
            let before = loader.native_exec_stats();
            let actual = loader.invoke_static("LocalMerge", name, "(III)I", &args, &mut rt);
            if native {
                let after = loader.native_exec_stats();
                if name == "pick" {
                    assert_eq!(after.1, before.1, "must fall back before a write");
                    assert!(after.2 > before.2);
                } else {
                    assert!(after.1 > before.1, "overwritten local stays eligible");
                }
            }
            assert_eq!(
                actual,
                Ok(Some(JValue::I32(stock[i]))),
                "{name} flag={flag} native={native}"
            );
        }
        assert_eq!(
            loader.get_static("LocalMerge", "calls"),
            Some(JValue::I32(stock[2]))
        );
        let actual = loader.invoke_static("LocalMerge", "signature", "()I", &[], &mut rt);
        assert_eq!(
            actual,
            Ok(Some(JValue::I32(stock[4]))),
            "native={native} {:?}",
            loader.platform_init_errors()
        );
        assert!(
            loader.platform_init_errors().is_empty(),
            "{:?}",
            loader.platform_init_errors()
        );
    }
}
