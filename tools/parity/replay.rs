//! Run the same compiled probe sequence as the isolated JDK oracle.
#[path = "compare.rs"]
mod compare;
use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::mc_thunks::McRuntime;
use std::{env, fs};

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
