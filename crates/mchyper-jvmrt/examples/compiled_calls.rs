//! Replay the Java oracle with the Rust bytecode loader.
#[path = "../../../tools/parity/replay.rs"]
mod oracle;

fn main() {
    oracle::on_java_thread(|| oracle::replay(&mut mchyper_jvmrt::classloader::ModClassLoader::new()));
}
