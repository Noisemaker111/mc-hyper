# Results

One JSONL file per benchmark run, written by `bun tools/bench.ts`. Committed so every PERF.md number links to its raw data.

`*-native-kernels-bench.jsonl` come from `cargo run --release -p mchyper --example bench` (Track 2): kernel-only rows (`rust-*`) and end-to-end rows measured in a real JVM (`java-*`, `native-*`: copy into off-heap SoA + JNI + reading results).
