# Results

Raw output of old measuring runs, kept as a record. It comes from earlier stages of the project, mostly Java servers and the former Rust code, and says nothing about the Blood server or client today. No speed is claimed for the rewrite until it is finished.

- `<date>-<time>-<target>-<scenario>-<tag>.jsonl`: one run of `tools/bench.ts`, a line for each stage.
- `chunks-*`, `density-*` and `jobs-*`: runs of `tools/chunks.ts`, `tools/density/run.ts` and `tools/job.ts`.
- `oracle-mask-*` and `oracle-proof-*`: runs of `tools/oracle.ts`, which compared a patched Java server with an unpatched one. It reads the `oracle-mask-*` files back, so keep them.
- `agent/`: runs of the Java drop-in, which is paused.
- `*-native-kernels-bench.jsonl` and `*-pure-rust-milestone-receipt.json`: the former Rust code. What wrote the first is gone; the second came from `tools/bench-rust.ts`.

These tools write here by default. Do not commit new runs.
