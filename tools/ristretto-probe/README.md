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
