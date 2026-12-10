//! Runs tests/java/Harness.java against the freshly built libmchyper.so in real JVMs (Temurin 8/17/21/25 from
//! ~/.mmt/jdks, fetched by mmt), each inside a `systemd-run --user --scope` cgroup (2 cores, 4 GB).
//! Shared by tests/jvm.rs (parity) and examples/bench.rs (end-to-end benchmarks).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

pub const JDKS: [u32; 4] = [8, 17, 21, 25];

pub fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME"))
}

pub fn jdk(feature: u32) -> PathBuf {
    home().join(format!(".mmt/jdks/temurin-{feature}-linux-x64"))
}

/// Builds the cdylib with the same profile as the running binary and returns its path. (Test binaries do not get
/// the uplifted `target/<profile>/libmchyper.so` refreshed, so ask cargo for the artifact it just built.)
pub fn library() -> PathBuf {
    let release = !cfg!(debug_assertions);
    let mut cmd = Command::new(env!("CARGO"));
    cmd.current_dir(manifest()).args(["build", "-q", "-p", "mchyper", "--lib", "--message-format=json"]);
    if release {
        cmd.arg("--release");
    }
    let out = cmd.output().expect("cargo build");
    assert!(out.status.success(), "cargo build failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    let end = text.rfind("libmchyper.so\"").expect("no libmchyper.so artifact in cargo's output") + "libmchyper.so".len();
    let start = text[..end].rfind('"').unwrap() + 1;
    PathBuf::from(&text[start..end])
}

/// The `java` block of docs/bridge.md, written as mchyper/bridge/Native.java, plus the harness, compiled by javac 8.
pub fn compile() -> PathBuf {
    let doc = std::fs::read_to_string(manifest().join("../../docs/bridge.md")).expect("docs/bridge.md");
    let start = doc.find("```java\n").expect("bridge.md has a ```java block") + 8;
    let end = start + doc[start..].find("```").unwrap();
    let work = manifest().join("../../target/jvm-harness").join(std::process::id().to_string());
    let src = work.join("src/mchyper/bridge");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("Native.java"), &doc[start..end]).unwrap();
    let classes = work.join("classes");
    std::fs::create_dir_all(&classes).unwrap();
    let javac = jdk(8).join("bin/javac");
    assert!(javac.exists(), "{} missing: fetch Temurin 8 with mmt (JdkDownloads.install(8))", javac.display());
    let out = Command::new(javac)
        .args(["-nowarn", "-encoding", "UTF-8", "-d"])
        .arg(&classes)
        .arg(src.join("Native.java"))
        .arg(manifest().join("tests/java/Harness.java"))
        .output()
        .unwrap();
    assert!(out.status.success(), "javac failed:\n{}", String::from_utf8_lossy(&out.stderr));
    classes
}

/// Real region files (block chunks) from mmt's worlds, one per distinct world, at most `max`.
pub fn regions(max: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut seen_worlds = std::collections::HashSet::new();
    walk(&home().join(".mmt/packs"), 0, &mut |p| {
        if p.extension().is_some_and(|e| e == "mca") && p.parent().is_some_and(|d| d.ends_with("region")) {
            let world = p.parent().unwrap().to_path_buf();
            let size = p.metadata().map(|m| m.len()).unwrap_or(0);
            if size > 64 * 1024 && seen_worlds.insert(world) {
                found.push(p.to_path_buf());
            }
        }
    });
    found.sort();
    found.truncate(max);
    found
}

fn walk(dir: &Path, depth: u32, f: &mut dyn FnMut(&Path)) {
    if depth > 9 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&p, depth + 1, f),
            Ok(t) if t.is_file() => f(&p),
            _ => {}
        }
    }
}

/// A real Minecraft server (mmt's 26.1.2 install: unobfuscated `server-official.jar` plus its libraries) when present.
/// Its own `AABB`/`Vec3` give the expected values on Java 25 (26.x needs Java 25).
pub fn minecraft_classpath() -> Option<String> {
    let dir = home().join(".mmt/packs/minecraft/26.1.2");
    let jar = dir.join("server-official.jar");
    if !jar.exists() {
        return None;
    }
    let mut cp = vec![jar.display().to_string()];
    walk(&dir.join("libraries"), 0, &mut |p| {
        if p.extension().is_some_and(|e| e == "jar") {
            cp.push(p.display().to_string());
        }
    });
    Some(cp.join(":"))
}

pub struct Run {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Runs the harness in one JDK, inside a cgroup scope, single-threaded-ish (2 cores max).
pub fn run(feature: u32, lib: &Path, classes: &Path, mode: &str, regions: &[PathBuf]) -> Run {
    let java = jdk(feature).join("bin/java");
    assert!(java.exists(), "{} missing: fetch Temurin {feature} with mmt", java.display());
    let mut cp = classes.display().to_string();
    if feature >= 25 {
        if let Some(j) = minecraft_classpath() {
            cp = format!("{cp}:{j}");
        }
    }
    let out = Command::new("systemd-run")
        .args(["--user", "--scope", "-q", "-p", "CPUQuota=200%", "-p", "MemoryMax=4G", "--"])
        .arg(java)
        .args(["-Xms1g", "-Xmx1g", "-XX:+UseParallelGC"])
        // every JVM proves loading and binding; the newest one also walks every real chunk
        .args((mode == "parity" && feature != JDKS[JDKS.len() - 1]).then_some("-Dmchyper.maxChunks=150"))
        .args(["-cp", &cp, "Harness"])
        .arg(lib)
        .arg(mode)
        .args(regions)
        .output()
        .expect("systemd-run");
    Run {
        ok: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}
