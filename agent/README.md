# MC Hyper agent (`agent/`)

`-javaagent:mc-hyper.jar[=options]` finds the server's hot code by bytecode structure as classes load, writes what it found to a manifest, and patches only what a rule proved and the shadow check keeps confirming. Anything unsure stays stock.

## Commands

| command | what |
| --- | --- |
| `bun agent/build.ts` | `build/mc-hyper.jar` (+ `build/libmchyper.so` copied from `target/release` when built): Java 8 class files, ASM 9.11.1 shaded to `mchyper.shaded.asm`, rules inside |
| `bun agent/build.ts test` | unit tests on Java 8, 17, 21, 25, each on the JDK-zlib reference backend and on `target/release/libmchyper.so` when built (`cargo build --release -p mchyper`) |
| `java -jar build/mc-hyper.jar discover JAR... [--out F]` | runs the rules over server jars offline (bundler and jar-in-jar included), ~3 s per version |
| `java -jar build/mc-hyper.jar track JAR` | lists the per-player tracking sweeps the tracking patch would rewrite in a server jar, with the proved formula and the accessor trees, and why other range loops stay stock |
| `java -jar build/mc-hyper.jar facts JAR CLASS...` | prints the facts rules see for those classes (internal names); use it to write or debug a rule |
| `bun agent/check.ts MANIFEST...` | grades manifests against Mojang's official mappings (`server.txt` next to the jar) or runtime names; exits 1 on a misidentified class |
| `bun agent/smoke.ts --target T [--bot DIR]` | real server per mode (stock, discover, patch) in a 2-core systemd scope on ports 26000–26299: start, bot joins, clean stop, log errors diffed against stock. Targets: `forge-1.12.2`, `forge-1.20.1` (Track 3's 31 mods), `fabric-1.21` (Fabric API, Lithium, FerriteCore, Krypton). Results in `results/agent/<target>/` |

## Agent options

Comma-separated after `=`: `mode=discover|patch` (default patch), `out=DIR` (manifest and `mc-hyper.log`, default `./mc-hyper`), `backend=native|java|off`, `native=PATH` (default `libmchyper.so` next to the jar), `shadow=all|WARMUP/EVERY` (default `1000/64`: every call until 1000, then 1 in 64), `deflateMin=N` (deflate inputs below N bytes stay on zlib, default 2048, where Track 2 measured libdeflate stops winning), `fault=deflate+inflate+track` (corrupts the patched result, or shrinks the tracking mask to a quarter, on purpose, to prove the shadow check), `track=off` (leave entity tracking stock), `trackMin=N` (sweeps over fewer entries stay stock, default 128, Track 2's break-even), `rules=FILE`.

## How it fits together

- `Boot` (premain) appends the jar to the bootstrap class path and starts `Agent` there, so LaunchWrapper, Knot, ModLauncher, Paper's loaders and every child loader see one copy of `mchyper.*`. Any failure prints one line and leaves the server stock.
- `Agent.transform` sees every class any loader defines (Mixin and coremods transform before or after us; we only ever read our input and, for patches, rename constructor targets). `discovery/Discovery` keeps the candidates per rule; dependent rules (`{rule.id}`) resolve when the manifest is written (every 5 s and at shutdown).
- Patches: `patch/ZipSwap` turns `new Deflater/Inflater(...)` in a proven packet codec into `bridge/HyperDeflater`/`HyperInflater`, subclasses that run whole buffers through libdeflate (`bridge/Native`, contract `docs/bridge.md`, owned by Track 2) and hand any other call pattern to the stock code they extend. `bridge/Shadow` re-runs a sample stock-side (inflate the patched stream, or inflate with the stock Inflater) and disables a patch for the rest of the run on the first mismatch; the mismatching call itself returns the stock result.
- Entity tracking (`patch/TrackSweep`, `patch/TrackShape`, `patch/Sym`, `bridge/Track`): Java 15+ with the native library. `Sym` runs a method on expression trees; `TrackShape` uses it to prove that a per-(entry, player) update is `d = P - E` on two doubles (following the position type's subtract/add into its constructor), compared with `(double) min(A, B)` squared where `B` reads only the player (and the entry's outer instance), and that its out-of-range path does nothing but `set.remove(key)` guarding everything else. `TrackSweep` finds javac's for-each loop calling that update with a never-reassigned parameter, and rewrites it: `Track.begin(collection, player, site, MethodHandles.lookup())` before `iterator()`, `Track.update(entry, player, site)` for the call (same stack effect, frames untouched). `begin` snapshots the entries, reads coordinates through a hidden nestmate accessor class generated from the proved trees (defined with the sweep class's own Lookup, so it reaches private fields without opening modules), and makes one `trackXZ` call with the entity bound at infinity, so the mask is a superset of stock's in-range set. `update` runs stock for a marked pair or a pair whose player is in the watcher set; every other pair is a proved no-op. Anything unexpected (an entry not in the snapshot, another thread or player, a nested sweep, an exception while reading) runs stock. The shadow re-runs a sample of sweeps fully and checks that no skipped pair was added by stock. Not proved, stated in the manifest: value-returning calls before the compare are side-effect free, the position type is not subclassed with other arithmetic, the entity's own range is not negative. 1.12–1.17's tracker shapes are not matched and stay stock.
- Java 9+ only code lives in `src/java9` (module read edges, native access for our own module on Java 22+), compiled with `--release 9` and stamped as class version 52, because Forge 1.12.2 scans every classpath jar with an ASM that rejects newer class files.

## Rules (`src/main/resources/mchyper/rules.json`)

A rule never names a Minecraft or mod class, method or field. It names JDK and library APIs (`java/util/zip/Deflater.deflate`, `io/netty/...`, a logger), shapes and constants. `{rule.id}` means the class another rule found, `$self` the class under test.

| key | meaning |
| --- | --- |
| `id`, `title`, `confidence`, `note` | manifest text; `note` says why a found subsystem stays stock |
| `patch` | patch to apply when found (`zip-swap`), none = discover only |
| `max`, `prefer` | at most `max` classes may match, else all are rejected as ambiguous; `prefer: mostReferenced` keeps one if it is referenced by 3× more classes than the next |
| `anchor` | class-local conditions, checked as each class loads; also fed to a constant-pool prefilter so most classes are never parsed |
| `require` | list of conditions, all must hold; may use `{rule.id}` |

Conditions: `extends`, `implements`, `news` (constructs), `calls` (all of, `owner.name` or `owner.name(desc)`), `callsAny`, `uses` (calls into or constructs `{rule}`), `fields {desc, static, final, count}`, `method {...}`, `ints`/`longs` (constants used anywhere), `anyOf [cond...]`, `not cond`, `interface`. `method` matches methods by `desc`, `descContains`, `returns`, `params` (multiset), `paramCount`, `static`, `ctor`, `calls`, `callsAny`, `news`, `loop` (has a backward jump), `clockCalls` (static `()J` calls), `dcmp`, `dmul`, `darith`, `ownDoubleReads`, `ints`, `longs`, `maxInstructions` (minimums unless noted), `count` (how many methods must match, `[min, max]`), `label` (recorded in the manifest), `why` (manifest text).

A new rule is done when `discover` finds it on 1.12.2, 1.19.2, 1.20.4, 1.21, 1.21.10 and 26.1.2 jars and `check.ts` grades every result ok (add the official name to `EXPECTED` in `check.ts`).
