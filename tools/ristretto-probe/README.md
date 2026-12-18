# Isolated Ristretto startup probe

This experiment uses a JVM written in Rust and JDK 25 class libraries. It is outside
the MC Hyper workspace. It does not establish zero-JVM operation, production module
isolation, gameplay parity or a speedup. Only run trusted inputs. The experimental
patch changes module access and service discovery as well as class definition.

Build on Linux with Rust, Python 3, Git, Bash and JDK 25. From this directory run

```sh
git clone --depth 1 --branch v0.36.0 https://github.com/theseus-rs/ristretto.git upstream
test "$(git -C upstream rev-parse HEAD)" = d5242a83b5f6ffa469d379d37511e67984f08496
git -C upstream apply ../module.patch
RUSTFLAGS='--cap-lints allow' cargo build --release --locked
bin="${CARGO_TARGET_DIR:-target}/release/ristretto-spike"
bash check-sealed.sh "$bin"
python3 run.py "$bin" --java-home "$JAVA_HOME" --bundle "$SERVER_JAR"
python3 run.py "$bin" --java-home "$JAVA_HOME" --neoforge "$NEOFORGE_DIR"
```

Set JAVA_HOME to JDK 25, SERVER_JAR to the official 1.21.1 server bundle and
NEOFORGE_DIR to an installed NeoForge 21.1.268 folder. The latter run uses only
its libraries via a symlink and a copy of its existing eula.txt. Use a test installation. For stock controls replace
`"$bin" --java-home "$JAVA_HOME"` with `"$JAVA_HOME/bin/java"`.

Each run prints its fresh working directory. Inspect run.log there. Success requires
a clean return, newly generated server.properties and nonempty eula.txt. A sample timeout
exits 124. Counts cover method entries, including intrinsics, and cannot establish
CPU time per method. The probe accepts the tested loader argument file only and
does not implement the full Java command line. Do not use this instrumented build
for a speed comparison.

The sealed test creates a named module on a custom loader, then corrupts the
permitted subclass list in a second copy. Both runtimes must accept the valid
hierarchy and reject the invalid one.

## Profile one Linux startup

Install matching Linux perf tools, Python 3 and binutils. The wrapper uses
noninteractive sudo only for perf attached to its own stopped child. The Java
workload stays unprivileged. From this directory, after building, run

```sh
export PROBE_BIN=$(realpath "$bin")
python3 run.py ./trace.sh --java-home "$JAVA_HOME" --neoforge "$NEOFORGE_DIR" --seconds 1500
python3 analyze.py /tmp/mch-init-EXAMPLE
```

Replace the example with the printed run directory. Decode on the same host
before replacing the binary. Use `--previous DIRECTORY` to compare stage durations.
A timeout or failure still has diagnostic value. Check exit status, settings
and the last milestone before comparing two runs. Keep the entire directory.

* timing.json contains elapsed time and wait4 CPU seconds for the child.
* stages.jsonl partitions elapsed time by observed log markers. Labels name
  the starting event, not an exclusive attribution to one subsystem.
* events.jsonl records monotonic observation times with about 5 ms polling
  granularity. Buffered output can appear later than the work.
* sched.jsonl records CPU and runnable wait counters about every 100 ms.
  Stage totals use the ending snapshot and miss final intervals of exited
  threads. CPU work on multiple threads can overlap.
* cpu.data holds perf samples. samples.tsv gives nanoseconds from start,
  thread ID, instruction pointer and index into symbols.json. Categories
  use symbol names, so generic functions can span several subsystems.
  Unknown addresses include generated code. Sample counts are statistical,
  not elapsed milliseconds. Kernel CPU is included only in process accounting.
* Use `--partial` for provisional inspection. It writes partial.jsonl and
  refreshes samples.tsv and symbols.json. Decode again after exit.

For a 25-second call-chain sample while the probe is running, use
`bash stacks.sh DIRECTORY` and then `python3 stacks.py DIRECTORY`. Counts
overlap, include generic symbol names, and can end at generated frames.
Do not sum them or interpret them as exclusive function costs.
