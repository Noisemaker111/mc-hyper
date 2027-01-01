# Shared compatibility workflow (Legacy Rust & MMT Oracle Reference)

> **Reference-only for Rust `crates/`:** Active mod execution is in **pure Blood (`v0.0.19`)** (`blood-jvm/` and `blood-mod-aot/`). Keep using MMT (`modding-accelerator`) and HotSpot JDK 21/25 differential checks as the Java oracle; treat the `cargo` / `mchyper-jvmrt` commands below as stopped legacy Rust reference tooling.

The shared guide lives in [Minecraft Modding Tools](../../modding-accelerator/bench/oracle/api-parity.md). Run the documented commands from the server root.

## Ranking shared constructor failures

Run `bun tools/pack-blockers.ts DEMAND --launcher VERSION.json --library UNIVERSAL.jar --library GAME_LIBRARIES --library JAVA_BASE.jmod` on the directory printed by api-demand. Use the launcher profile under the installation's versions directory, the matching NeoForge universal jar, the named game libraries and the target JDK's java.base.jmod. The launcher option reads the local artifact list and checks its hashes. Supply extra libraries in classpath order. Omitting libraries is a useful missing-dependency control. It can change the first failure for hundreds of callers.

* Use `--smoke` for the first twelve unambiguous candidates. Save a full run before changing the runtime.
* Run `bun tools/pack-blockers.ts DEMAND --compare RUN --focus 'TEXT'` to replay only previous failures containing that text. A focused report counts every unselected jar as unattempted.
* Use `--compare RUN --initializer 'java/lang/ClassLoader.registerNatives'` to select every previous caller with that recorded initializer error, including normal returns. Multiple occurrences in one caller produce one attempt. Focus options are mutually exclusive.
* Combine repeated `--match TEXT` options to search both terminal failures and recorded initializer errors. Add `--enums` to include missing enum constants and `values()` methods verified against the pinned game declarations. One constructor matching several filters runs once in the original order. See the [server constructor plan](constructor-plan.md).
* Add `--plan` to that group selection to inspect a completed baseline without executing constructors. It checks the saved manifests, selection and counts, plus the actual declaration bytes for enums. The execution path rechecks the jars and libraries. Plan counts are prior observations only.
* Omit all filters to retest the full set, including previously successful callers. By default the comparison reuses and checks the ordered library hashes. Replacing the libraries tests a classpath change. Keep those results separate from runtime fixes.
* Supply `--declarations NAMED_GAME.jar` to resolve reflected fields and their types on host-backed game classes. The probe records the hash separately and reuses it on subsequent comparisons. This index cannot supply methods, run initializers or contribute service providers. Adding it changes a test input. Compare with a separate run without it before attributing gains to runtime changes.

### Isolate executable enum classes

Use `--compare RUN --enums` to choose callers from the previous run. This still uses the default reflection-only game archive. Add `--execute-enums` to load original enum initializers, constructors, constant-specific subclasses and methods on demand from that verified archive. Ordinary sibling classes remain unavailable. Test a missing dependency by adding `--support-class INTERNAL_NAME` for that exact class from the same trusted archive. Repeat for more than one class. A duplicate provider or missing class stops the comparison. Record these changes to the execution environment separately from runtime gains. The options are explicit on each run.

`bun tools/platform-proof.ts RUN` compares Java, interpreted Rust and native-first Rust on enum identity, array copies, overridden methods, exceptions, two game enums and a non-enum control. Use a JDK 21 or later with the matching game archive. This checks the caller and the loader, not world persistence.

Java reads annotations without loading the mod classes. Rust runs each eligible dedicated-server constructor with the server's normal injection and a fresh heap and statics. Duplicate root definitions are excluded. The immutable class indexes are shared. See `attempts.tsv` for first failures and normalized registry entries, including writes before a failure. `report.json` counts distinct affected jars, preserving exact errors under each lookup owner. Overlapping groups cannot be added. `changes.json` separates new returns, regressions, changed errors and changed writes. When both runs record initializer errors it also shows ordered error changes and gains or losses of clean returns per caller. The registry snapshot is sorted and deduplicated. Verify event order and repetitions separately with the MMT oracle.

The loader tolerates some platform initializer failures. See `initializers.tsv` for the affected callers, classes and errors in completion order. The separate `suppressed` section counts how often this happened even on a normal return. A suppressed error can be unrelated to the final result.

Run `bun tools/platform-proof.ts RUN` on a trusted local constructor run. It verifies the recorded java.base.jmod and NeoForge mergetool API hashes, then runs the Rust tests with the selected JDK's compiler and runtime. The scanner can keep using JDK 25. A conflicting `MCHYPER_JDK` fails before compilation. The mapped jar defaults to the 1.21.1 MMT cache and can be selected with `MCHYPER_MAPPED_SERVER_JAR`.

The tests compare disposable Java callers against Rust for system properties, default locale, Unicode strings, parent and child paths, service discovery, reflected fields, class initialization and the installed distribution enum. The directory comparison checks that java.io and NIO see each other's mutations and that duplicate creation throws. The isolated constructor probe mounts an in-memory directory tree at its working directory with empty config and mods directories. It cannot read or write the real pack through this provider. Production loaders do not opt in automatically. File contents, links and persistence remain outside this comparison.

The class loading comparison checks application, platform and bootstrap visibility, lookup without initialization, array component initialization and an initializer that writes before it throws. The resource test reverses two jars containing the same path, reopens the first stream, checks end of file and exhausts the enumeration. These checks cover indexed archives. Custom class loaders, dynamic class definitions, URL formatting inside nested jars and non-class module resource visibility remain unsupported. The VM snapshot covers the properties supplied by the host and keeps them separate from later System property writes. It does not model an entire JVM startup.

The service comparison separates classpath providers from services declared by the indexed JDK modules. It covers fresh stream products, iterator caching, throwing constructors and missing implementations. Reading a module declaration alone cannot establish provider behavior. The field comparison checks annotations with explicit and default string, boolean and enum values, a missing annotation and a field mutated after lookup.

Read `progress` and `previousProgress` together. Each measurement carries its own value and total over the same selected entries. Filtered entries and unsupported signatures stay outside the attempted constructor count. Every jar with a failed attempt counts as failing even when another entry returned. The strict jar count requires all attempts to return without any recorded initialization error. Unattempted jars remain visible. None of these counts establish gameplay compatibility.

To compare two installed FML providers, set `MCHYPER_METADATA_INPUTS` to their comma-separated indices in the pinned input manifest before running the platform proof. Select two single-mod jars with literal versions. The test verifies the classpath and both archive hashes, then compares injected containers and list lookup against NeoForge. The comparison includes both installed versions and 14 controls for Maven's numeric fields, build suffix and qualifier. The field model targets ASCII versions and the pinned Maven 3.8 layout. Version ordering and comparison are still unsupported. The pack probe and live server separately read root FML descriptors, resolving `${file.jarVersion}` from the main manifest. Embedded dependencies and ambiguous provider IDs do not supply versions.

Use `suppressed.first` to find the earliest observed initializer failure for each caller. `suppressed.byOwner` separates Windows-specific owners, other JDK owners and supporting libraries. These categories overlap across a jar's failures. `returnedWithoutInitError` counts constructors that returned without a recorded platform initializer failure. It cannot detect an unrelated shim returning a wrong value. For a native bridge failure, set `MCHYPER_TRACE_BRIDGE` to a substring of the error and replay with `--focus` to print the unwinding Java frames.

The stacks comparison also checks built-in registry order, root aliases, creative-tab keys and packet type identity. To check compiled field reads after mutating block properties, set `MCHYPER_MAPPED_SERVER_JAR` to the 1.21.1 named game jar and run `cargo test --locked -p mchyper-jvmrt --lib mapped_properties_expose_mutations_to_compiled_field_reads -- --ignored`.

The packet fixture round-trips a nonzero value through both static and member encoders. It checks a writer that throws after a mutation. A separate fixture resolves a static factory by name, calls it through reflection, and checks missing and throwing methods. This path supports unambiguous zero-argument static factories with reference or void results. Other reflective signatures remain unsupported. Neither fixture proves a live mod channel.

A lookup owner may hide multiple causes. A constructor may return without doing useful work. Check shared fixes against stock Java with a failing control, then check the player action separately. This probe skips the fallback sweep, lifecycle events and interactions between initialized mods. It never launches the pack.

### Registry and file boundaries

The 1.21.1 membership snapshot comes from the vanilla server with SHA-1 `59353fb40c36d304f2035d51e7d6e6baa98dc05c`. In a scratch directory run `java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports --output out`. Read `out/reports/registries.json` and write every registry name and its entry name as a tab-separated pair in ascending key order, UTF-8 with LF after each row. The 5,825 rows across 78 registries are checked by `platform-proof.ts`. They distinguish an absent key from an unresolved vanilla value. A known key alone cannot create a runtime object. Pending deferred entries stay outside the registry until registration. Aliases, freeze callbacks and automatic intrusive registration by vanilla constructors remain open.

The Windows channel comparison uses the same pinned Java runtime and libraries with two verified archive inputs. It creates a disposable stock directory, deletes it, then runs the same class files against the isolated in-memory mount. It compares config bytes, append and seek behavior, exception causes, collisions in string-keyed maps, and generated file contents. A write larger than the dense mount's 64 MiB per-file limit fails before allocation. File locks, memory mapping, direct buffers and writable access to real saves are outside this probe. Constructor errors still count if another operation returns successfully.

### Recheck a shared startup change

Use the complete, unfiltered baseline. The December 19 comparison used `demand-c2Bd90`, `constructors-hHWUQJ` and `constructors-U8vUmV`. Inputs and the 108 supporting libraries matched. The later run also executed game enums and the 11 supporting classes listed in its receipt. To reconstruct the command in PowerShell from that receipt run

```powershell
$support = foreach ($name in Get-Content .runs/constructors-U8vUmV/support-classes.txt) { '--support-class'; $name }
bun tools/pack-blockers.ts .runs/demand-c2Bd90 --compare .runs/constructors-hHWUQJ --execute-enums @support
```

Add `--interpreter` to start each attempt without a native executor. This is a separate run with fresh state. Use `--match` against the full baseline for a narrower group. Set `MCHYPER_TRACE_BRIDGE` to a distinctive part of an error to trace the frames where it surfaced, including missing fields and Java exceptions.

The replay covered 447/494 archives and attempted 471/562 entrypoints. Clean constructors rose from 207/471 to 212/471. There were 10 clean gains and 5 losses. Eight previous returns now failed and six failures returned. Compare registrations even for failing constructors. Nine callers lost 1,119 earlier entries. Two of those callers account for 689 entries and stop in `Rarity.valueOf`. Both declare loader enum extensions. The vanilla enum provider has no loader transformation. Compare the original loader's transformed class, constructor parameters, names, ordinals and callbacks before treating those values as installed. Never synthesize an enum member from a requested name.

### Compare installed enum extensions

Use MMT's `enum-proof` command on the same full constructor receipt and the NeoForge 21.1.268 patched game jar. The verified 1.21.1 comparison used these PowerShell arguments, where `$patched` names the local patched client jar and `$proof` is the output directory printed by the first command.

```powershell
bun tools/mmt-oracle.ts enum-proof (Resolve-Path .runs/constructors-U8vUmV) $patched net/minecraft/world/item/Rarity 106 133
$extra = 'net/minecraft/network/chat/Style','net/minecraft/network/chat/Style$1','net/minecraft/network/chat/TextColor','net/minecraft/core/particles/ParticleGroup'
$classes = @(Get-Content .runs/constructors-U8vUmV/support-classes.txt) + $extra
$support = foreach ($name in $classes) { '--support-class'; $name }
bun tools/pack-blockers.ts .runs/demand-c2Bd90 --compare .runs/constructors-hHWUQJ --execute-enums --enum-proof $proof @support
```

The archive numbers identify providers only in that manifest. The Java control rejects the final extension before transformation. The Rust probe checks the transformed class digest, every name, ordinal, serialized name and lookup identity in a separate loader before running constructors. Changing one byte in the class must stop the replay. A completed transformed constructor directory also works as `--enum-proof` input. The regression review retains this class for focused replays and flags changes to the execution settings.

In the focused comparison both execution paths agreed on 8/8 enum values and on all registrations from the two extension callers. The previous vanilla-only comparison had lost 441/501 and 248/250 entries respectively. The transformed comparison recovered all of them, reaching 707 and 716 entries before stopping at a missing campfire field and block set type. The probe selects two providers and a single transformed enum. It does not install the transformation in live servers or prove a successful join.

An initial implementation reached the same registration counts with a wrong italic flag. Minecraft compares boxed booleans by identity. The platform differential now tests shared constants, explicit false, inherited color, mutation and failure atomicity. Keep the real pipe default check alongside this test. A correct count of 256 states still allows the wrong default to be selected.

The unfiltered follow-up `constructors-ltFf81` used the same 494 archive and 108 library inputs. All 471 attempts across 447 jars reproduced the earlier enum run's 19,524 registration entries by caller and added 1,570. Clean outcomes remained at 191/447 jars. Compared with the earlier declaration-only baseline, 430 of 18,761 entries were still missing across seven callers. Compare all three with

```powershell
bun tools/constructor-loop.ts .runs/constructors-hHWUQJ .runs/constructors-U8vUmV .runs/constructors-ltFf81
```

The first initializer failure among 17/18 returns with errors was in Java method handles. To trace the original call chain, use `MCHYPER_TRACE_BRIDGE=MethodHandleNatives.resolve` with the focused replay. The first two extension callers reach Log4j's service factory. MMT's optional service control compares a lazy provider, a throwing provider and provider removal. This is a Java reference for the next Rust comparison.

On Windows the constructor process inherits output directly. Two earlier runs finished the Rust test and wrote the rows, then the wrapper stalled before writing a report. Only use complete reports as replay baselines. The focused and unfiltered runs both exited and wrote reports with the direct output path.
