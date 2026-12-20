use super::*;
use crate::platform_loader::PlatformClassIndex;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const VECTOR: &str = "net/minecraft/world/phys/Vec3";
const TEXT: &str = "net/minecraft/network/chat/ComponentSerialization";

#[test]
fn missing_dfu_is_not_a_codec_provider() {
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    assert_eq!(
        bind_platform_codecs(&mut loader),
        Err(ClassLoadError::ClassNotFound(
            "com/mojang/serialization/Codec".into()
        ))
    );
}

fn paths(file: &Path) -> Vec<PathBuf> {
    fs::read_to_string(file)
        .unwrap()
        .lines()
        .map(|line| PathBuf::from(line.split('\t').nth(1).unwrap()))
        .collect()
}

#[test]
#[ignore = "requires a verified MCHYPER_CONSTRUCTOR_RUN with named game, DFU and JDK"]
fn installed_codec_providers() {
    let run = PathBuf::from(env::var_os("MCHYPER_CONSTRUCTOR_RUN").unwrap());
    let game = paths(&run.join("declarations.tsv")).remove(0);
    let libs = paths(&run.join("libraries.tsv"));
    let jdk = libs
        .iter()
        .find(|p| p.ends_with("java.base.jmod"))
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let dir = env::temp_dir().join(format!("mch-codecs-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();

    let named = PlatformClassIndex::from_jars(vec![game.clone()]);
    let mut methods = vec![
        "roundTrip",
        "decode",
        "shortList",
        "longList",
        "badType",
        "strings",
        "callbacks",
    ];
    let mut classes = vec![named.load_class_bytes(VECTOR).unwrap()];
    // Optional strict reproducer for the separate text initializer failure.
    // Overlay just this class from the verified patch when available.
    if env::var_os("MCHYPER_PROBE_TEXT_CODEC").is_some() {
        let patch = run.join("patched-game.tsv");
        let bytes = if patch.exists() {
            PlatformClassIndex::from_jars(paths(&patch))
                .load_class_bytes(TEXT)
                .unwrap()
        } else {
            named.load_class_bytes(TEXT).unwrap()
        };
        let target = dir.join(format!("{TEXT}.class"));
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, &bytes).unwrap();
        classes.push(bytes);
        methods.push("text");
    }

    let cp = env::join_paths(
        [&dir, &game].into_iter().chain(
            libs.iter()
                .filter(|p| p.extension().is_some_and(|e| e == "jar")),
        ),
    )
    .unwrap();
    let cmd = |name: &str| {
        let mut cmd = Command::new(
            jdk.join("bin")
                .join(format!("{name}{}", env::consts::EXE_SUFFIX)),
        );
        cmd.current_dir(&dir).arg("-cp").arg(&cp);
        cmd
    };
    fs::write(dir.join("CodecCalls.java"), include_str!("CodecCalls.java")).unwrap();
    assert!(
        cmd("javac")
            .args(["-proc:none", "CodecCalls.java"])
            .status()
            .unwrap()
            .success()
    );
    let stock = cmd("java")
        .args(["-Xmx512m", "CodecCalls"])
        .args(&methods)
        .output()
        .unwrap();
    let output = String::from_utf8(stock.stdout).unwrap();
    assert!(
        stock.status.success(),
        "{output} {}",
        String::from_utf8_lossy(&stock.stderr)
    );
    let bytes = fs::read(dir.join("CodecCalls.class")).unwrap();
    classes.push(fs::read(dir.join("CodecCalls$ThrowingList.class")).unwrap());
    fs::remove_dir_all(&dir).unwrap();

    let platform = Arc::new(PlatformClassIndex::from_jars(libs));
    // Fresh loaders matter. An earlier DFU call or List.size() otherwise
    // warms up the exact classes whose cold lookup is under test.
    for method in methods {
        assert!(
            output.lines().any(|line| line == format!("{method}=1")),
            "{output}"
        );
        let mut loader = ModClassLoader::new();
        register_default_mod_shims(&mut loader);
        loader.set_platform_index(platform.clone());
        loader.capture_platform_init_errors();
        bind_platform_codecs(&mut loader).unwrap();
        for class in &classes {
            loader.define_class_bytes(class).unwrap();
        }
        loader.define_class_bytes(&bytes).unwrap();
        let mut rt = McRuntime::new();
        let result = loader.invoke_static("CodecCalls", method, "()I", &[], &mut rt);
        assert_eq!(
            result,
            Ok(Some(JValue::I32(1))),
            "{method}: {:?}",
            loader.platform_init_errors()
        );
        assert!(
            loader.platform_init_errors().is_empty(),
            "{method}: {:?}",
            loader.platform_init_errors()
        );
    }
}
