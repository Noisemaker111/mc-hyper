//! Run the same compiled probe sequence as the isolated JDK oracle.
use mchyper_jvmrt::classloader::{ClassLoadError, ModClassLoader};
use mchyper_jvmrt::heap::JValue;
use mchyper_jvmrt::mc_thunks::McRuntime;
use std::{env, fs};

pub fn replay(loader: &mut ModClassLoader) {
    let mut args = env::args().skip(1);
    let path = args.next().expect("expected case file");
    mchyper_jvmrt::mod_shims::register_default_mod_shims(loader);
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
    let mut receiver = None;
    let mut previous = None;
    let mut fields = Vec::new();
    for row in cases.lines() {
        let parts: Vec<_> = row.split('\t').collect();
        let [owner, name, descriptor, input, output, state] = parts.as_slice() else {
            panic!("invalid probe row: {row}");
        };
        let key = (*owner, *name, *descriptor);
        let method = loader
            .loaded_class(owner)
            .unwrap()
            .methods
            .iter()
            .find(|m| m.name == *name && m.descriptor == *descriptor)
            .expect("unknown probe signature");
        let is_static = method.is_static;
        if previous != Some(key) {
            previous = Some(key);
            receiver = None;
            if !is_static {
                fields = loader
                    .loaded_class(owner)
                    .unwrap()
                    .instance_field_slots
                    .keys()
                    .cloned()
                    .collect();
                assert!(!fields.is_empty(), "instance probe lacks state");
                let handle = loader.new_instance(owner, &mut rt).unwrap();
                loader
                    .invoke_constructor(handle, owner, "()V", &[], &mut rt)
                    .unwrap();
                for (i, field) in fields.iter().enumerate() {
                    assert!(loader.set_instance_field_by_name(
                        handle,
                        field,
                        JValue::I32(17 + i as i32),
                        &mut rt
                    ));
                }
                receiver = Some(handle);
            }
        }
        let args: Vec<_> = if input.is_empty() {
            Vec::new()
        } else {
            input
                .split(',')
                .map(|n| JValue::I32(n.parse().unwrap()))
                .collect()
        };
        let result = match receiver {
            Some(handle) => loader.invoke_virtual(handle, name, descriptor, &args, &mut rt),
            None => loader.invoke_static(owner, name, descriptor, &args, &mut rt),
        };
        let actual = match result {
            Ok(Some(JValue::I32(value))) => value.to_string(),
            Ok(None) if descriptor.ends_with('V') => "void".to_owned(),
            Err(ClassLoadError::JavaException { class, .. }) => format!("throws:{class}"),
            other => panic!("failed {row}: {other:?}"),
        };
        assert_eq!(actual, *output, "first mismatch: {row}");
        let observed = if let Some(handle) = receiver {
            let values: Vec<_> = fields
                .iter()
                .map(|field| {
                    let Some(JValue::I32(v)) =
                        loader.get_instance_field_by_name(handle, field, &rt)
                    else {
                        panic!("missing field {field}: {row}");
                    };
                    format!("{field}={v}")
                })
                .collect();
            format!("fields:{}", values.join(","))
        } else if loader
            .loaded_class(owner)
            .unwrap()
            .methods
            .iter()
            .any(|m| m.name == "snapshot" && m.descriptor == "()I")
        {
            let Some(JValue::I32(v)) = loader
                .invoke_static(owner, "snapshot", "()I", &[], &mut rt)
                .unwrap()
            else {
                panic!("missing snapshot: {row}");
            };
            format!("trace:{v}")
        } else {
            "-".to_owned()
        };
        assert_eq!(observed, *state, "state mismatch: {row}");
        count += 1;
    }
    assert!(count > 0, "empty oracle");
    println!("matched {count} compiled calls");
}
