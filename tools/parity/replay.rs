//! Run the same compiled probe sequence as the isolated JDK oracle.
#[path = "compare.rs"]
mod compare;
use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::mc_thunks::McRuntime;
use std::{env, fs};

/// Run `body` on a thread with room for deep Java call chains, as the java
/// launcher runs `main` on a new thread rather than the process's primordial
/// one (JVMS 2.5.2: each JVM thread has its own stack). The JDK's own code
/// (e.g. `jdk/internal/util/Preconditions.outOfBoundsCheckFromToIndex`
/// formatting its message through `java/lang/String.format`) nests deeper than
/// a 1 MB main thread holds in our debug-build frames.
pub fn on_java_thread(body: fn()) {
    std::thread::Builder::new()
        .name("java-main".into())
        .stack_size(512 << 20)
        .spawn(body)
        .expect("spawn the Java main thread")
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

pub fn replay(loader: &mut ModClassLoader) {
    let mut args = env::args().skip(1);
    let mut path = args.next().expect("expected case file");
    let standard_streams = path == "--standard-streams";
    if standard_streams {
        path = args.next().expect("expected case file");
    }
    if path == "--intermediary" {
        let table = fs::read(args.next().expect("expected MMT snapshot")).unwrap();
        let names = mchyper_jvmrt::classloader::intermediary::Intermediary::decode(&table).unwrap();
        loader.set_intermediary(std::sync::Arc::new(names));
        path = args.next().expect("expected case file");
    }
    let (_, host) = mchyper_jvmrt::mod_shims::register_default_mod_shims_with_probe(loader);
    // The Java side runs on the pinned JDK 21, so its class library (java.base
    // and the other jmods) is on our side too; StringBuilder and friends run
    // from that original bytecode rather than from shims.
    if path != "--registry" {
        let jmods = env::var_os("MCHYPER_JDK")
            .map(|home| std::path::PathBuf::from(home).join("jmods"))
            .filter(|dir| dir.is_dir())
            .or_else(mchyper_jvmrt::platform_loader::discover_jmods_dir)
            .expect("JDK 21 jmods: set MCHYPER_JDK to the pinned JDK");
        loader.set_platform_index(std::sync::Arc::new(
            mchyper_jvmrt::platform_loader::PlatformClassIndex::from_dirs(&[jmods.as_path()]),
        ));
    }
    if path == "--registry" {
        for (owner, name, descriptor) in loader
            .registered_shim_keys()
            .into_iter()
            .chain(loader.registered_static_field_keys())
            .chain(mchyper_jvmrt::classloader::bootstrap_keys())
        {
            println!("{owner}.{name}:{descriptor}");
        }
        return;
    }
    let cases = fs::read_to_string(path).unwrap();
    let mut rt = McRuntime::new();
    if standard_streams {
        host.bind_standard_streams(loader, &mut rt).unwrap();
    }
    for class in args {
        loader
            .define_class_bytes(&fs::read(class).unwrap())
            .unwrap();
    }
    compare::calls(loader, &mut rt, &cases);
}
