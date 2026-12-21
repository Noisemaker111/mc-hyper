//! Run identical calls through the production native-first loader.
#[path = "../../../tools/parity/replay.rs"]
mod oracle;

fn main() {
    oracle::on_java_thread(run);
}

fn run() {
    let mut loader = mchyper_jvmrt::classloader::ModClassLoader::new();
    loader.set_native_executor(Box::new(
        mchyper_aot::real_mod_aot::CraneliftClassloaderExecutor::new(),
    ));
    oracle::replay(&mut loader);
    let (compiled, hits, misses) = loader.native_exec_stats();
    println!("compiled methods={compiled}, native hits={hits}, fallback requests={misses}");
    assert!(hits > 0, "no native dispatch exercised");
}
