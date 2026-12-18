use ristretto_classloader::ClassPath;
use ristretto_vm::{ConfigurationBuilder, ModuleExport, ModuleOpens, VM};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn parse_mod_spec(spec: &str) -> Option<(String, String, String)> {
    let (lhs, target) = spec.split_once('=')?;
    let (source, package) = lhs.split_once('/')?;
    Some((source.to_owned(), package.to_owned(), target.to_owned()))
}

fn dump_profile(vm: &VM) {
    let prof = vm.execution_profile();
    let mut tot_interp = 0u64;
    let mut tot_comp = 0u64;
    let mut tot_intr = 0u64;
    let mut tot_compile_ns = 0u128;
    let mut tot_ok = 0u64;
    let mut tot_fail = 0u64;
    let mut rej_by_reason: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut top_interp: Vec<(u64, String, String, Option<String>)> = Vec::new();
    let mut top_fail: BTreeMap<String, u64> = BTreeMap::new();

    for m in &prof.methods {
        tot_interp += m.interpreter_entries;
        tot_comp += m.compiled_entries;
        tot_intr += m.intrinsic_entries;
        tot_compile_ns += m.compilation_ns;
        tot_ok += m.compilation_successes;
        tot_fail += m.compilation_failures;
        if let Some(reason) = m.rejection_reason {
            let key = match m.rejected_bytecode {
                Some((_, op)) => format!("{reason}(0x{op:02x})"),
                None => reason.to_string(),
            };
            let e = rej_by_reason.entry(key).or_default();
            e.0 += 1;
            e.1 += m.interpreter_entries;
        }
        if let Some(ref err) = m.last_error {
            let short = err.chars().take(60).collect::<String>();
            *top_fail.entry(short).or_default() += 1;
        }
        if m.interpreter_entries > 0 {
            let r = m.rejection_reason.map(|s| match m.rejected_bytecode {
                Some((_, op)) => format!("{s}(0x{op:02x})"),
                None => s.to_string(),
            });
            top_interp.push((
                m.interpreter_entries,
                format!("{}.{}", m.class, m.name),
                m.compilation_state.to_string(),
                r,
            ));
        }
    }
    top_interp.sort_by(|a, b| b.0.cmp(&a.0));
    eprintln!("=== EXECUTION PROFILE ({} methods) ===", prof.methods.len());
    eprintln!(
        "entries: interp={} compiled={} intrinsic={} | jit_ok={} jit_fail={} jit_compile_ms={:.1}",
        tot_interp,
        tot_comp,
        tot_intr,
        tot_ok,
        tot_fail,
        tot_compile_ns as f64 / 1e6
    );
    eprintln!("rejections (reason -> methods, interp_entries):");
    for (k, (cnt, ent)) in &rej_by_reason {
        eprintln!("  {k:36} methods={cnt:6} interp_entries={ent}");
    }
    if !top_fail.is_empty() {
        eprintln!("compile failures:");
        for (k, v) in top_fail.iter().take(10) {
            eprintln!("  {v:5}x {k}");
        }
    }
    eprintln!("top 15 interpreted methods:");
    for (ent, name, state, rej) in top_interp.iter().take(15) {
        eprintln!("  {ent:10} [{state:10}] {:?} {name}", rej);
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.len() < 2 {
        eprintln!("Usage: spike [--profile-secs N] --java-home <dir> ... <main-class> [args...]");
        std::process::exit(2);
    }
    let mut expanded = Vec::new();
    for a in raw {
        if let Some(path) = a.strip_prefix('@') {
            let content = std::fs::read_to_string(path)?;
            for line in content.lines() {
                for tok in line.split_whitespace() {
                    if !tok.starts_with('#') {
                        expanded.push(tok.to_owned());
                    }
                }
            }
        } else {
            expanded.push(a);
        }
    }

    let mut builder = ConfigurationBuilder::new();
    let mut main_class: Option<String> = None;
    let mut app_args: Vec<String> = Vec::new();
    let mut profile_secs: Option<u64> = None;
    let mut i = 0;
    while i < expanded.len() {
        let tok = &expanded[i];
        if main_class.is_some() {
            app_args.push(tok.clone());
            i += 1;
            continue;
        }
        match tok.as_str() {
            "--profile-secs" => {
                i += 1;
                profile_secs = Some(expanded[i].parse()?);
            }
            "--java-home" => {
                i += 1;
                builder = builder.java_home(PathBuf::from(&expanded[i]));
            }
            "-cp" | "--class-path" => {
                i += 1;
                let entries: Vec<&str> = expanded[i].split(':').filter(|s| !s.is_empty()).collect();
                builder = builder.class_path(ClassPath::from(&entries));
            }
            "-p" | "--module-path" => {
                i += 1;
                let entries: Vec<&str> = expanded[i].split(':').filter(|s| !s.is_empty()).collect();
                let paths: Vec<PathBuf> = entries.iter().map(PathBuf::from).collect();
                builder = builder
                    .module_path(paths)
                    .class_path(ClassPath::from(&entries));
            }
            "--add-modules" => {
                i += 1;
                for m in expanded[i].split(',').filter(|s| !s.is_empty()) {
                    builder = builder.add_module(m);
                }
            }
            "--add-opens" => {
                i += 1;
                if let Some((source, package, target)) = parse_mod_spec(&expanded[i]) {
                    builder = builder.add_opens(ModuleOpens {
                        source,
                        package,
                        target,
                    });
                }
            }
            "--add-exports" => {
                i += 1;
                if let Some((source, package, target)) = parse_mod_spec(&expanded[i]) {
                    builder = builder.add_export(ModuleExport {
                        source,
                        package,
                        target,
                    });
                }
            }
            "--interpreted" => {
                builder = builder.interpreted(true);
            }
            s if s.starts_with("-D") => {
                let kv = &s[2..];
                if let Some((k, v)) = kv.split_once('=') {
                    builder = builder.add_system_property(k, v);
                } else {
                    builder = builder.add_system_property(kv, "");
                }
            }
            s if s.starts_with('-') => {}
            cls => {
                main_class = Some(cls.to_owned());
            }
        }
        i += 1;
    }
    let main_class = main_class.ok_or("missing main class")?;
    builder = builder.add_module("jdk.zipfs").main_class(&main_class);

    let t0 = Instant::now();
    let config = builder.build()?;
    let vm = VM::new(config).await?;
    eprintln!(
        "[spike] VM ready in {:.2}s (java={}, main={})",
        t0.elapsed().as_secs_f64(),
        vm.java_version(),
        main_class
    );
    let arg_refs: Vec<&str> = app_args.iter().map(String::as_str).collect();
    let t1 = Instant::now();
    // A busy VM can stay inside one poll longer than the entire sampling window.
    if let Some(secs) = profile_secs {
        let sample = vm.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(secs));
            eprintln!("[spike] INCOMPLETE sample after {secs}s");
            dump_profile(&sample);
            std::process::exit(124);
        });
    }
    let res = vm.invoke_main(&arg_refs).await;
    match res {
        Ok(r) => {
            eprintln!("[spike] OK({r:?}) in {:.2}s", t1.elapsed().as_secs_f64());
            dump_profile(&vm);
        }
        Err(e) => {
            eprintln!("[spike] ERR in {:.2}s:", t1.elapsed().as_secs_f64());
            if let ristretto_vm::Error::Throwable(ref t) = e {
                let _ = vm
                    .invoke("java.lang.Throwable", "printStackTrace()V", &[t.clone()])
                    .await;
            } else {
                eprintln!("{e:?}");
            }
            dump_profile(&vm);
            std::process::exit(1);
        }
    }
    Ok(())
}
