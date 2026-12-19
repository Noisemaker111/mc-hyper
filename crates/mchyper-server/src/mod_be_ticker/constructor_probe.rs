//! Replay only the selected @Mod constructor. Each attempt gets fresh
//! statics and heap, while the immutable pack classpath is shared.
use super::*;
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
    let paths = fs::read_to_string(root.join("inputs.tsv")).unwrap();
    let jars: Vec<_> = paths
        .lines()
        .map(|row| PathBuf::from(row.splitn(3, '\t').nth(2).unwrap()))
        .collect();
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
        assert_eq!(pin.split_once('\t').unwrap().0, fs::read_to_string(marker).unwrap());
        let extra = root.join("support-classes.txt");
        if extra.exists() {
            let source = declarations.as_ref().unwrap();
            for name in fs::read_to_string(extra).unwrap().lines() {
                assert!(!index.contains(name) && !platform.contains(name), "duplicate provider {name}");
                let bytes = source.load_class_bytes(name).unwrap_or_else(|| panic!("missing {name}"));
                support.push((name.to_owned(), bytes));
            }
        }
    }
    let support = support.as_slice();
    let selected = fs::read_to_string(root.join("selected.tsv")).unwrap();
    let lines: Vec<_> = selected.lines().collect();
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let mut rows = vec![String::new(); lines.len()];
    let mut initializers = vec![String::new(); lines.len()];
    thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::channel();
        for _ in 0..workers {
            let send = send.clone();
            let declarations = declarations.clone();
            let (lines, next, index, platform) = (&lines, &next, &index, &platform);
            scope.spawn(move || {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(line) = lines.get(i) else { break };
                    send.send((i, probe(line, index.clone(), platform.clone(), declarations.clone(), lift_enums, support, versions)))
                        .unwrap();
                }
            });
        }
        drop(send);
        let mut last = Instant::now();
        for (count, (i, (row, errors))) in receive.into_iter().enumerate() {
            rows[i] = row;
            initializers[i] = errors;
            if last.elapsed().as_secs() >= 10 {
                eprintln!("Completed {}/{} constructors", count + 1, lines.len());
                last = Instant::now();
            }
        }
    });
    assert!(rows.iter().all(|row| !row.is_empty()));
    fs::write(root.join("initializers.tsv"), initializers.concat()).unwrap();
    fs::write(root.join("attempts.tsv"), rows.concat()).unwrap();
}

fn probe(
    line: &str,
    index: Arc<PlatformClassIndex>,
    platform: Arc<PlatformClassIndex>,
    declarations: Option<Arc<PlatformClassIndex>>,
    lift_enums: bool,
    support: &[(String, Vec<u8>)],
    versions: &[(String, String)],
) -> (String, String) {
    let (_, class) = line.split_once('\t').unwrap();
    let mut ticker = ModBeTicker::new();
    if env::var_os("MCHYPER_INTERPRET_PROBE").as_deref() == Some(std::ffi::OsStr::new("1")) {
        ticker.loader = ModClassLoader::new();
        register_default_mod_shims(&mut ticker.loader);
    }
    ticker.loader.install_mod_versions(versions.iter().cloned());
    ticker.loader.set_application_index(index);
    ticker.set_platform_index(platform);
    if let Some(index) = declarations {
        if lift_enums {
            ticker.loader.set_enum_index(index.clone());
            for (owner, bytes) in support {
                assert_eq!(ticker.loader.define_class_bytes(bytes).unwrap(), *owner);
            }
        }
        ticker.loader.set_declaration_index(index);
    }
    ticker.loader.capture_platform_init_errors();
    ticker.loader.use_isolated_game_directory(env::current_dir().unwrap());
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
    let errors = ticker.loader.platform_init_errors().iter()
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
