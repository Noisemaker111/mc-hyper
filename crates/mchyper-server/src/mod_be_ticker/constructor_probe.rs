//! Replay only the selected @Mod constructor. Each attempt gets fresh
//! statics and heap, while the immutable pack classpath is shared.
use super::*;
mod checkpoint;
use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

#[test]
#[ignore = "uses verified local inputs from bun tools/pack-blockers.ts"]
fn isolated_constructors() {
    let root = PathBuf::from(env::var_os("MCHYPER_PROBE_DIR").unwrap());
    let binary = mchyper_mmt::sha256_hex(&fs::read(env::current_exe().unwrap()).unwrap());
    fs::write(root.join("probe-binary.sha256"), &binary).unwrap();
    let paths = fs::read_to_string(root.join("inputs.tsv")).unwrap();
    let mut jars: Vec<_> = paths
        .lines()
        .map(|row| PathBuf::from(row.splitn(3, '\t').nth(2).unwrap()))
        .collect();
    // Separate experiment using the installed loader's actual selection.
    // Keep root jar IDs stable. Unselected files in this cache are ignored.
    let nested = root.join("nested/selected.tsv");
    if nested.exists() {
        let mut seen = std::collections::BTreeSet::new();
        for line in fs::read_to_string(nested).unwrap().lines() {
            let (digest, _) = line.split_once('\t').unwrap();
            assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(seen.insert(digest.to_owned()), "duplicate selected archive");
            let file = root.join("nested").join(format!("{digest}.jar"));
            assert_eq!(mchyper_mmt::sha256_hex(&fs::read(&file).unwrap()), digest);
            jars.push(file);
        }
        assert!(!seen.is_empty(), "empty nested selection");
    }
    use mchyper_mmt::dep_graph::{FML_METADATA, MAX_DESCRIPTOR_BYTES, fml_versions_from_entries};
    let mut versions = Vec::new();
    let index = Arc::new(PlatformClassIndex::from_jars_with_resources(
        jars,
        FML_METADATA,
        MAX_DESCRIPTOR_BYTES,
        |_, entries| versions.extend(fml_versions_from_entries(entries)),
    ));
    let versions = versions.as_slice();
    let libraries = fs::read_to_string(root.join("libraries.tsv")).unwrap();
    let platform = Arc::new(PlatformClassIndex::from_jars(
        libraries
            .lines()
            .map(|row| PathBuf::from(row.split_once('\t').unwrap().1))
            .collect(),
    ));
    let declarations = root.join("declarations.tsv");
    let declarations = declarations.exists().then(|| {
        let pin = fs::read_to_string(declarations).unwrap();
        let path = PathBuf::from(pin.trim_end().split_once('\t').unwrap().1);
        Arc::new(PlatformClassIndex::from_jars(vec![path]))
    });
    let marker = root.join("executable-enums.sha256");
    let lift_enums = marker.exists();
    let mut support = Vec::new();
    if lift_enums {
        let pin = fs::read_to_string(root.join("declarations.tsv")).unwrap();
        assert_eq!(
            pin.split_once('\t').unwrap().0,
            fs::read_to_string(marker).unwrap()
        );
        let transformed = root.join("enum.tsv");
        if transformed.exists() {
            let descriptor = fs::read_to_string(transformed).unwrap();
            let (name, digest) = descriptor.split_once('\t').unwrap();
            assert!(
                !index.contains(name) && !platform.contains(name),
                "duplicate provider {name}"
            );
            let bytes = fs::read(root.join("enum.class")).unwrap();
            assert_eq!(mchyper_mmt::sha256_hex(&bytes), digest);
            let parsed = mchyper_jvmrt::classloader::parse_jvm_class(&bytes).unwrap();
            assert_eq!(parsed.name, name);
            assert_eq!(parsed.super_name.as_deref(), Some("java/lang/Enum"));
            assert_ne!(parsed.access_flags & 0x4000, 0);
            support.push((name.to_owned(), bytes));
        }
        let extra = root.join("support-classes.txt");
        if extra.exists() {
            let source = declarations.as_ref().unwrap();
            // Only the explicitly selected classes can use loader-patched
            // bytecode. Do not promote the entire jar to the class path.
            let patch = root.join("patched-game.tsv");
            let mut patched = std::collections::BTreeMap::new();
            if patch.exists() {
                let pin = fs::read_to_string(patch).unwrap();
                let mut parts = pin.split('\t');
                let digest = parts.next().unwrap();
                let path = PathBuf::from(parts.next().unwrap());
                assert_eq!(mchyper_mmt::sha256_hex(&fs::read(&path).unwrap()), digest);
                let provider = PlatformClassIndex::from_jars(vec![path]);
                for name in parts {
                    let bytes = provider.load_class_bytes(name).expect("missing patched class");
                    assert!(patched.insert(name.to_owned(), bytes).is_none());
                }
                assert!(!patched.is_empty());
            }
            for name in fs::read_to_string(extra).unwrap().lines() {
                assert!(
                    !index.contains(name) && !platform.contains(name),
                    "duplicate provider {name}"
                );
                let bytes = patched
                    .remove(name)
                    .or_else(|| source.load_class_bytes(name))
                    .unwrap_or_else(|| panic!("missing {name}"));
                support.push((name.to_owned(), bytes));
            }
            assert!(patched.is_empty(), "unexpected patched classes");
        }
    }
    let support = support.as_slice();
    let fresh = || {
        let mut ticker = ModBeTicker::new();
        if env::var_os("MCHYPER_INTERPRET_PROBE").as_deref() == Some(std::ffi::OsStr::new("1")) {
            ticker.loader = ModClassLoader::new();
            ticker.shim_probe = register_default_mod_shims_with_probe(&mut ticker.loader).1;
        }
        ticker.loader.install_mod_versions(versions.iter().cloned());
        ticker.loader.set_application_index(index.clone());
        ticker.loader.capture_platform_init_errors();
        ticker.set_platform_index(platform.clone()).expect("install constructor platform");
        if support.iter().any(|(owner, _)| owner == "net/minecraft/world/phys/Vec3") {
            mchyper_jvmrt::mod_shims::codec_providers::bind_platform_codecs(&mut ticker.loader)
                .expect("selected vector support requires real DFU and JDK providers");
        }
        if let Some(index) = declarations.clone() {
            if lift_enums {
                ticker.loader.set_enum_index(index.clone());
                for (owner, bytes) in support {
                    assert_eq!(ticker.loader.define_class_bytes(bytes).unwrap(), *owner);
                }
            }
            ticker.loader.set_declaration_index(index);
        }
        ticker
            .loader
            .use_isolated_game_directory(env::current_dir().unwrap());
        ticker
    };
    if root.join("enum.tsv").exists() {
        // Keep verification's heap and static side effects out of every probe.
        let expected = fs::read_to_string(root.join("enum-values.txt")).unwrap();
        check_transformed(fresh(), &support[0].0, &expected);
    }
    let selected = fs::read_to_string(root.join("selected.tsv")).unwrap();
    let lines: Vec<_> = selected.lines().collect();
    // Schedule each archive once, including every entrypoint and any
    // side-filtered companions. Keep the result order independent of timing.
    let mut groups = std::collections::BTreeMap::<usize, Vec<usize>>::new();
    for (i, line) in lines.iter().enumerate() {
        let id = line.split_once('\t').unwrap().0.parse::<usize>().unwrap();
        groups.entry(id).or_default().push(i);
    }
    let first_path = root.join("first-batch.txt");
    let mut batches = Vec::new();
    if first_path.exists() {
        let mut first = Vec::new();
        for entry in fs::read_to_string(first_path).unwrap().lines() {
            let id = entry.parse::<usize>().unwrap();
            first.push((id, groups.remove(&id).expect("duplicate or unknown first-batch jar")));
        }
        assert!(!first.is_empty() && !groups.is_empty());
        batches.push(first);
    }
    batches.push(groups.into_iter().collect());
    let mut owners = vec![None; lines.len()];
    let mut rows = vec![String::new(); lines.len()];
    let mut initializers = vec![String::new(); lines.len()];
    let checkpoint = checkpoint::Store::open(&root, &binary);
    let mut completed = 0;
    for batch in &batches {
        let mut pending = Vec::new();
        for (jar, indices) in batch {
            let prior = checkpoint.as_ref().and_then(|store|store.read(*jar, indices, &lines));
            if let Some((worker, entries)) = prior {
                for (&i, (row, errors)) in indices.iter().zip(entries) {
                    owners[i] = Some(worker);
                    rows[i] = row;
                    initializers[i] = errors;
                    completed += 1;
                }
            } else {
                pending.push((*jar, indices));
            }
        }
        if pending.len() < batch.len() {
            eprintln!("Reused {} complete archive checkpoints", batch.len()-pending.len());
        }
        let groups = &pending;
        let next = AtomicUsize::new(0);
        let workers = thread::available_parallelism()
            .map_or(1, usize::from)
            .min(groups.len())
            .min(4);
        thread::scope(|scope| {
            let (send, receive) = std::sync::mpsc::channel();
            for worker in 0..workers {
                let send = send.clone();
                let active = root.join(format!("active-{worker}.tsv"));
                let (lines, next, fresh, checkpoint) = (&lines, &next, &fresh, &checkpoint);
                scope.spawn(move || {
                    loop {
                        let job = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(jar, indices)) = groups.get(job) else { break };
                        let mut entries = Vec::with_capacity(indices.len());
                        for &i in indices {
                            let line = lines[i];
                            fs::write(&active, line).unwrap();
                            entries.push(probe(line, fresh()));
                        }
                        if let Some(store) = checkpoint {
                            store.save(jar, worker, &entries);
                        }
                        for (&i, entry) in indices.iter().zip(entries) {
                            send.send((worker, i, entry)).unwrap();
                        }
                        fs::remove_file(&active).unwrap();
                    }
                });
            }
            drop(send);
            let mut last = Instant::now();
            for (count, (worker, i, (row, errors))) in receive.into_iter().enumerate() {
                assert!(owners[i].replace(worker).is_none(), "duplicate constructor result");
                rows[i] = row;
                initializers[i] = errors;
                if last.elapsed().as_secs() >= 10 {
                    eprintln!("Completed {}/{} constructors", completed + count + 1, lines.len());
                    last = Instant::now();
                }
            }
        });
        completed += groups.iter().map(|(_, indices)| indices.len()).sum::<usize>();
        eprintln!("Batch complete: {completed}/{} entries", lines.len());
    }
    assert!(rows.iter().all(|row| !row.is_empty()));
    let mut assignments = String::new();
    for (jar, indices) in batches.into_iter().flatten() {
        let worker = owners[indices[0]].unwrap();
        assert!(indices.iter().all(|&i| owners[i] == Some(worker)));
        assignments.push_str(&format!("{jar}\t{worker}\t{}\n", indices.len()));
    }
    fs::write(root.join("workers.tsv"), assignments).unwrap();
    fs::write(root.join("initializers.tsv"), initializers.concat()).unwrap();
    fs::write(root.join("attempts.tsv"), rows.concat()).unwrap();
}

fn probe(line: &str, mut ticker: ModBeTicker) -> (String, String) {
    let (_, class) = line.split_once('\t').unwrap();
    let mut status = "unreadable";
    let mut error = String::new();
    let mut descriptor = String::new();
    let mut id = String::new();
    if ticker.loader.ensure_class_loaded(class) {
        status = "filtered";
        let entry = ticker
            .loader
            .mod_entrypoints()
            .into_iter()
            .find(|(name, _, _)| name == class);
        if let Some(entry) = entry {
            status = "unsupported_constructor";
            id.clone_from(&entry.1);
            ticker.run_constructors(vec![entry], false, |desc, result| {
                descriptor = desc.to_owned();
                match result {
                    Ok(()) => status = "returned",
                    Err(reason) => {
                        status = "failed";
                        error = reason;
                    }
                }
            });
        }
    }
    let clean = |v: &str| v.replace(['\t', '\n', '\r'], " ");
    let writes = ticker
        .registered_mod_entries_by_registry()
        .into_iter()
        .flat_map(|(registry, names)| {
            names
                .into_iter()
                .map(move |name| format!("{registry}={name}"))
        })
        .collect::<Vec<_>>()
        .join(",");
    let errors = ticker
        .loader
        .platform_init_errors()
        .iter()
        .map(|(owner, message)| format!("{line}\t{}\t{}\n", clean(owner), clean(message)))
        .collect();
    let row = format!(
        "{line}\t{}\t{}\t{status}\t{}\t{}\n",
        clean(&id),
        clean(&descriptor),
        clean(&error),
        clean(&writes)
    );
    (row, errors)
}

fn check_transformed(mut ticker: ModBeTicker, owner: &str, expected: &str) {
    let loader = &mut ticker.loader;
    let rt = &mut ticker.runtime;
    let array = loader
        .invoke_static(owner, "values", &format!("()[L{owner};"), &[], rt)
        .unwrap()
        .and_then(JValue::as_ref)
        .unwrap();
    let mut count = 0;
    for (i, line) in expected.lines().enumerate() {
        let value = rt.heap.get_field(array, i).unwrap();
        let handle = value.as_ref().unwrap();
        let name = loader
            .invoke_virtual(handle, "name", "()Ljava/lang/String;", &[], rt)
            .unwrap()
            .unwrap();
        let ordinal = loader
            .invoke_virtual(handle, "ordinal", "()I", &[], rt)
            .unwrap()
            .unwrap()
            .as_i32()
            .unwrap();
        let text = loader
            .invoke_virtual(handle, "getSerializedName", "()Ljava/lang/String;", &[], rt)
            .unwrap()
            .and_then(JValue::as_ref)
            .unwrap();
        assert_eq!(ordinal as usize, i);
        assert_eq!(
            format!(
                "VALUE {} {ordinal} {}",
                rt.heap.java_string(name.as_ref().unwrap()).unwrap(),
                rt.heap.java_string(text).unwrap()
            ),
            line
        );
        assert_eq!(
            loader
                .invoke_static(
                    owner,
                    "valueOf",
                    &format!("(Ljava/lang/String;)L{owner};"),
                    &[name],
                    rt
                )
                .unwrap(),
            Some(value)
        );
        count += 1;
    }
    assert!(count > 0 && rt.heap.get_field(array, count).is_err());
    eprintln!("Verified {count}/{count} enum values against Java for {owner}");
}
