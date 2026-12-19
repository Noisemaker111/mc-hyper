//! Exercise the pack boot path with the original verified intermediary jars.
//! The same cache survives provider swaps. The pack and Java inputs are disposable
//! copies or read-only, and no desktop or stock launch is required here.
use mchyper_server::pack_runner::{DropInOptions, start_dropin_with_options};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[test]
#[ignore = "requires the verified jars from tools/registry-calls.ts --discovery"]
fn installed_provider_changes_the_live_registry() {
    let jars = PathBuf::from(std::env::var_os("MCHYPER_REGISTRY_JARS").unwrap());
    let work = std::env::temp_dir().join(format!("mc-hyper-fabric-{}", std::process::id()));
    fs::create_dir(&work).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(work.clone());
    let pack = work.join("instance");
    let mods = pack.join("mods");
    fs::create_dir_all(&mods).unwrap();
    fs::write(pack.join("server.properties"), "view-distance=2\n").unwrap();
    let installed = mods.join("installed.jar");
    let boot = |mod_jars| {
        let session = start_dropin_with_options(
            &pack,
            DropInOptions {
                bind_override: Some("127.0.0.1:0".to_owned()),
                aot_cache_dir: Some(work.join("cache")),
                aot_compile_limit: 0,
                mod_jars,
                ..DropInOptions::default()
            },
        )?;
        let stats = session.server().mod_be_stats();
        let entries = session
            .server()
            .with_mod_be_ticker(|ticker| ticker.registered_mod_entries_by_registry())
            .unwrap();
        Ok::<_, String>((stats.loaded_jars, entries))
    };
    let reduced = jars.join("reduced.jar");
    let explicit = boot(vec![reduced.clone()]).unwrap();
    assert_eq!(explicit.0, 1);
    assert_eq!(explicit.1["minecraft:item"], ["probe:other"]);
    fs::copy(&reduced, &installed).unwrap();
    assert_eq!(
        boot(vec![]).unwrap(),
        explicit,
        "folder and explicit registration differ"
    );
    assert_eq!(fs::read(&installed).unwrap(), fs::read(&reduced).unwrap());
    // A bare CLI pack must enter the same session, even without --vanilla.
    let launch = std::process::Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .current_dir(&work)
        .args(["--serve", "--pack"])
        .arg(&pack)
        .args(["--bind", "127.0.0.1:0", "--max-ticks", "1"])
        .output()
        .unwrap();
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&launch.stdout),
        String::from_utf8_lossy(&launch.stderr)
    );
    assert!(
        launch.status.success() && output.contains("mod_be_jars=1 "),
        "{output}"
    );
    fs::copy(jars.join("full.jar"), &installed).unwrap();
    let (count, full) = boot(vec![]).unwrap();
    assert_eq!(count, 1);
    assert_eq!(full["minecraft:item"], ["probe:other", "probe:switch"]);
    assert_eq!(full["minecraft:block"], ["probe:switch"]);
    // Keep the same classes, but add a second loader descriptor. Both
    // discovery and the live session must follow the selected profile.
    fs::create_dir(work.join("META-INF")).unwrap();
    fs::write(work.join("META-INF/neoforge.mods.toml"), b"").unwrap();
    assert!(std::process::Command::new("jar")
        .current_dir(&work)
        .arg("uf")
        .arg(&installed)
        .arg("META-INF/neoforge.mods.toml")
        .status().unwrap().success());
    let profile = pack.join("minecraftinstance.json");
    fs::write(&profile, r#"{"baseModLoader":{"name":"neoforge-21.1"}}"#).unwrap();
    assert_eq!(boot(vec![]).unwrap(), (0, BTreeMap::new()));
    fs::write(&profile, r#"{"baseModLoader":{"name":"fabric-0.16.10"}}"#).unwrap();
    assert_eq!(boot(vec![]).unwrap(), (count, full));
    fs::remove_file(profile).unwrap();
    fs::copy(jars.join("broken.jar"), &installed).unwrap();
    assert_eq!(
        boot(vec![reduced]).unwrap(),
        explicit,
        "explicit selection must replace discovery"
    );
    let error = boot(vec![]).unwrap_err();
    assert!(
        error.contains("onInitialize") && error.contains("IllegalStateException"),
        "{error}"
    );
    fs::remove_file(installed).unwrap();
    assert_eq!(boot(vec![]).unwrap(), (0, BTreeMap::new()));
    assert!(!pack.join("world").exists());
    println!("Pack discovery matched explicit registration, replacement, failure and removal");
}
