//! Run the same compiled probe sequence as the isolated JDK oracle.
use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::heap::JValue;
use mchyper_jvmrt::mc_thunks::McRuntime;
use std::{env, fs};

fn main() {
    let mut args = env::args().skip(1);
    let path = args.next().expect("expected case file");
    let mut loader = ModClassLoader::new();
    mchyper_jvmrt::mod_shims::register_default_mod_shims(&mut loader);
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
    for class in args {
        loader
            .define_class_bytes(&fs::read(class).unwrap())
            .unwrap();
    }
    let mut count = 0;
    for row in cases.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        let [owner, name, input, output] = fields.as_slice() else {
            panic!("invalid probe row: {row}");
        };
        let value = loader
            .invoke_static(
                owner,
                name,
                "(I)I",
                &[JValue::I32(input.parse().unwrap())],
                &mut rt,
            )
            .unwrap_or_else(|error| panic!("failed {row}: {error:?}"));
        assert_eq!(
            value,
            Some(JValue::I32(output.parse().unwrap())),
            "first mismatch: {row}"
        );
        count += 1;
    }
    assert!(count > 0, "empty oracle");
    println!("matched {count} compiled calls");
}
