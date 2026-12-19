# Shared compatibility workflow

Start with `bun tools/api-demand.ts JAR_OR_DIRECTORY ...` using JDK 25, Cargo and Bun.
Supply compiled artifacts in the same runtime namespace. Directory inputs
select top-level jars. Pass nested or remapped dependencies explicitly.
Never mix client and server definitions in one run. No game process starts.

## Ranking shared constructor failures

Run `bun tools/pack-blockers.ts DEMAND --launcher VERSION.json --library UNIVERSAL.jar --library GAME_LIBRARIES --library JAVA_BASE.jmod` on the directory printed by api-demand. Use the launcher profile under the installation's versions directory, the matching NeoForge universal jar, the named game libraries and the target JDK's java.base.jmod. The launcher option reads the local artifact list and checks its hashes. Supply extra libraries in classpath order. Omitting libraries is a useful missing-dependency control. It can change the first failure for hundreds of callers.

* Use `--smoke` for the first twelve unambiguous candidates. Save a full run before changing the runtime.
* Run `bun tools/pack-blockers.ts DEMAND --compare RUN --focus 'TEXT'` to replay only previous failures containing that text. A focused report counts every unselected jar as unattempted.
* Use `--compare RUN --initializer 'java/lang/ClassLoader.registerNatives'` to select every previous caller with that recorded initializer error, including normal returns. Multiple occurrences in one caller produce one attempt. Focus options are mutually exclusive.
* Omit both filters to retest the full set, including previously successful callers. By default the comparison reuses and checks the ordered library hashes. Replacing the libraries tests a classpath change. Keep those results separate from runtime fixes.
* Supply `--declarations NAMED_GAME.jar` to resolve reflected fields and their types on host-backed game classes. The probe records the hash separately and reuses it on subsequent comparisons. This index cannot supply methods, run initializers or contribute service providers. Adding it changes a test input. Compare with a separate run without it before attributing gains to runtime changes.

Java reads annotations without loading the mod classes. Rust runs each eligible dedicated-server constructor with the server's normal injection and a fresh heap and statics. Duplicate root definitions are excluded. The immutable class indexes are shared. See `attempts.tsv` for first failures and normalized registry entries, including writes before a failure. `report.json` counts distinct affected jars, preserving exact errors under each lookup owner. Overlapping groups cannot be added. `changes.json` separates new returns, regressions, changed errors and changed writes.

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

## Direct registration

Run `bun tools/registry-calls.ts --horizon` from a server checkout next to the Horizon fork. The named 1.21.1 jar and libraries stay under the local MMT game cache. One compiled caller exercises the string, location and resource key overloads against disposable Minecraft registries with intrusive holders, then both Rust execution paths. Java supplies plain value objects to check reference identity without constructing a world. The Rust side uses the item and block constructors. Only registry behavior is compared.

The Horizon comparison mounts three jars with identical assets and different initializer declarations. It compares the resulting item and block IDs against Java, rejects a missing declaration before mutation and checks a throw after a write. This command stops at content declarations.

### Packaged Fabric calls and slots

Run `bun tools/registry-calls.ts --fabric --horizon` with the MMT checkout alongside the server and the cached 1.21.1 game, mappings, Fabric API 0.116.18 and Fabric Loader 0.20.1 for compilation. Keep the printed evidence directory. MMT packages the same three jars and a fourth Java 21 ModInitializer with intermediary references. The fourth constructs a BlockItem referencing an actual registered block. The original full jar registers a plain Item with the same identifier as its block and acts as a negative control. The Rust loaders must fail on the untranslated field without the versioned table and match the Java trace with it. Only exact class and member references in the exercised descriptors are covered. Inherited owners, reflection, mixins and general loader compatibility remain open.

Fabric's direct registry encoder and decoder supply two transfers with different server item IDs. Horizon supplies the local names from each initializer. The test numbers them in reverse order in a disposable registry report, then sends a three-item slot update and returns a creative write through the protocol adapter. Removing one registration must fail before play with the missing name. The report substitutes for Horizon's content build. This leaves live inventory, rendering, block and state remapping, crafting and persistence unverified.

Run `bun tools/registry-calls.ts --replay RUN --horizon` for the same Rust checks after an edit. Use trusted local output only. Replay checks the compiled classes, jars, Java sources, expected outputs, encoder transcript and MMT table against the saved digests. It rebuilds changed Rust examples and runs the controls without starting Java. Generate a fresh run when changing the reference game, API, packaging tools or mappings.

Use `bun tools/registry-calls.ts --replay RUN --client-stacks` to include the game client's item decoder on Compute. This sends the small provider and packet transcripts to the off-PC check. The decoder must preserve the name and count for every stack. It stops before a live inventory update.

Add `--server-session` to exercise the server's actual loader on the full, reduced, placeable and throwing providers. It reads the declared main and dedicated-server classes, translates the compiled names with the pinned version map and runs all common initializers first. The throwing jar must stop startup after exactly one write. Client-only jars stay outside the server classpath. For a jar containing both Fabric and FML descriptors the CurseForge instance loader or Modrinth profile must select Fabric before automatic discovery runs its Fabric entrypoints. Without this distinction a multi-loader jar may appear in the pack report while never entering the live registry. Custom language adapters and method entrypoints are unsupported.

Run `bun tools/registry-calls.ts --replay RUN --discovery` to compare explicit selection against a bare `--serve --pack` launch and the session API. The test replaces the installed jar under the same filename, requires the throwing initializer to fail, checks the explicit override and removes the provider. The server selects top-level Fabric jars from the pack's mods directory in filename order, including common libraries. Client-only and non-Fabric jars are excluded from automatic application loading. Duplicate IDs and malformed Fabric descriptors stop startup. Explicit `--mod-jar` arguments replace the automatic selection. Nested dependencies and loader-specific dependency ordering remain open.

For a hotbar check run `bun tools/registry-calls.ts --replay RUN --inventory`. The local runtime executes the packaged initializers. Compute receives the two generated probe jars, recorded registration writes and Fabric packet bytes. Horizon mounts each jar, applies the writes, generates content over its prepared base and passes the translated updates to the game packet handler. The reverse check encodes the stack read from hotbar slot zero. The reduced provider must fail before play on both connections. Inspect `hotbar.log` in the run directory. This replay starts no network server.

For a separate physical GPU run open the `hyper` directory under the client checkout’s tools directory on Windows and run `python -u windows_play.py BASELINE --registered RUN` with current binaries. Use absolute paths to the verified 1.21.1 crafting baseline and trusted Fabric run. This checks the packaged initializer's active tables and exercises movement, crafting, placement, persistence, recipe removal and stock reopen on disposable saves. Install the item-only jar in the recipe copy’s mods directory. Both starts discover it without a jar argument. Require a Fabric completion packet and three registered items in the desktop inventory. Restart the server on that copy, reconnect and check the same named stack before issuing any commands. Repeat the original command on a separate copy with no server provider and require a refusal with inventory unchanged. This mode checks oak planks and vanilla rollback.

### Registered block placement and recovery

Run `bun tools/registry-calls.ts --fabric --horizon --server-session --discovery` to create fresh inputs. Set `FABRIC_JAVA` to a Java 21 executable for the independent reference. Fabric Loader 0.16.7's Mixin version cannot read Java 25 classes. Keep the usual JDK for preparing client resources.

Before the desktop check, run `cargo test -p mchyper-server --lib fabric_wire` and run `cargo test -p horizon-mmt-net --test fabric --test fabric_blocks` in the client checkout. The server must refuse placement from a same-name ordinary item, then place a differently named block and send the original stack id with a count reduced by one. The client checks two server orders, a missing entry and an ambiguous layout. Fabric sends raw block ids. The client binds contiguous one-state blocks in that order to the active generated state table by name. The first custom state in 1.21.1 is 26684, which would be an unrelated vanilla state in Horizon.

Run `python -u windows_play.py BASELINE --registered RUN --placeable` from the same directory as the item check. Use a fresh trusted run and current desktop binaries. This installs the same intermediary jar on both sides. Place one of three blocks beside the planks, check the stack of two and save. Reconnect to a restarted Rust server and then to stock Fabric on another copy of the written world. Stock loads the base, resource loader, networking and registry sync modules of Fabric API 0.116.18. Require its inventory query and conditional block command to agree with the client. Place another block against the restored one on stock Fabric. Check the new position with its own command and the remaining stack of one in Horizon. On an independent copy without the provider, require both give commands to fail, the recipe to disappear and the target to remain air. Check vanilla rollback separately.

The jar references a green block model so that a stone template or a missing held texture cannot satisfy the frame checks. Keep the before, placement, reconnect and stock screenshots. The earlier stone fixture demonstrated the problem on desktop even though placement and save checks passed. The frame checks require the green model in the world, held item and hotbar at placement, Rust rejoin and stock reopen. Run `python -m unittest test_active_reports` beside the desktop script to check that replacing any one region fails. This covers an isolated generated Fabric provider. Arbitrary state layouts, third-party mod behavior, real account login and installation through an existing launcher remain separate checks.

## Choose a shared gap

- `inputs.tsv` records each distinct jar by SHA-256. `demand.tsv` groups exact owner, name and descriptor across ordinary calls, field access, bootstrap methods and lambda implementation handles. Rank by independent jars, then distinct caller methods. These are static sites, not invocation frequencies.
- `registered` means an exact default Rust method, static field factory or built-in bootstrap key exists. `declared` includes inherited and abstract declarations. `ambiguous` marks duplicate definitions. `external` means class inputs are missing. `unresolved` means no declaration was found in the supplied hierarchy. None proves a working binding. Verify access, actual receiver, side and loader transformations before attributing a failure.
- `dynamic.tsv` records dynamic sites and lambda targets. `possible.tsv` lists candidate virtual and interface declarations by signature. Treat both as leads only. Reflection, generated code, duplicate class precedence and runtime mixins can change dispatch. Keep unknowns visible.
- A cache hit verifies the ordered jar hashes, extractor source, JDK version, current Rust registry and saved report hashes. Changing the jar set reuses unchanged per-jar facts and resolves the combined hierarchy again. A corrupted report fails closed. Keep generated artifacts in the ignored local run directory.
- Compare one common mechanism across independent consumers. An isolated method comparison is cheaper and more specific than launching a pack. A full pack is reserved for a question that depends on actual integration or player acceptance.

## Execute matching bytecode

`bun tools/compiled-proof.ts` runs one compiled sequence in Java, the Rust bytecode interpreter and the native-first Rust loader. It checks callback ordering, object identity, exceptions, catch order, rethrows and state after each call. Removing the provider must still fail through a Java catch-all. Corrupting the return value, exception class or state must fail both replays.

Run `bun tools/compiled-proof.ts --stacks` with the pinned named 1.21.1 game and stock resources. Bootstrap the real game once. Check the public static final Item fields against their published identities and the runtime's sorted list. The earlier implementation left the consumed item visible after spending the only item in a stack (mask 25 where Java returned 30). Compare copies, empty stacks, positive and negative counts and reference identity. Changing the expected result after spending one must fail both executors.

Append the directory printed by `bun tools/api-demand.ts` to `--stacks` for installed callers. Keep the sibling cache in place. The extractor verifies each jar hash, reads its indexed calls and remaps candidate classes through MMT. It accepts only a stack load, stock Item field read, virtual identity check and return. A receiver must be unused. The original four instructions run in isolation after consuming one item from matching and different stacks of three and one. Check the remaining count and reject an altered positive result. See `predicates.tsv` for each jar hash, method and field. Multiple loader variants can share a body. This comparison does not execute mod initialization or menu callbacks. The initial installed input failed with a missing stock book field before the check could run.

`bun tools/compiled-proof.ts RUN SIDE` adds a verified 1.21.1 client or server jar. It isolates self-contained integer methods with up to three arguments. Instance methods must write integer fields on the receiver. The extractor rebases fields onto a neutral class, preserving repeated references to the same field. Both implementations seed fields in name order and keep the receiver across seven calls. This omits original constructors, game initialization, dependencies, synchronization, exception tables and loops outside the supported counted form. The exception scenarios come from independent compiled fixtures.

- To test Horizon, pass the printed evidence directory to the client repository’s `dispatch-proof.ts` command, documented in its MC Client Hyper guide. Its session dispatcher loads the compiled classes lazily from jars and runs the same assertions and failing controls. A client jar passed to the server tool alone still tests only server code.
- Inspect `classes/origins.tsv` for signature and field mappings and `calls.tsv` for JVM descriptors, inputs, returns or thrown classes and state. Only a completed comparison writes `replay.json`. Report client and server separately because the jars overlap.
- Native hit and fallback counts include nested calls. A native-first pass can use the Rust interpreter. Integer division, remainder and handlers need that path until the native ABI supports Java unwinding. Never replace division by zero with the scalar evaluator's zero result. A caller could write that sentinel to the world after it should have stopped.
- A new case should distinguish a shared runtime rule across callers. Verify actual state changes and a failing control before expanding the accepted bytecode families.

For many existing mapped call paths, use `bun tools/api-path.ts RUN SIDE --batch requests.json`. Supply a JSON array of objects with `from`, `to` and optional `action`. One batch builds one graph. Any action requires a verified replay and intact jar and tables. Direct paths exclude dynamic calls. Use the compiled demand output for candidate dispatch. `bun tools/api-bench.ts RUN SIDE` checks identical results on distinct packet callers and records timings in the run directory.

## Stock API comparison

Run `bun tools/product.ts api` on the three sibling trunks with JDK 25, Rust, Bun,
the MMT porter dependencies and the official 1.21.1 jars and mappings in
`~/.mmt/game/1.21.1`. The runner checks all four input hashes and the bundled
server libraries. It runs Java in a fresh disposable directory. Keep the
generated files local.

Use the printed evidence directory. Each side has a declaration index,
bytecode references, packet handler dependencies and unassigned signatures.
The index includes private and synthetic members. A reference is a static
edge, not proof of runtime dispatch. Follow the handler through its callees
and bind the exact owner, name and JVM descriptor before testing it.

Only verified.json records a successful replay. Compare the two stock jars
first, then Rust against stock. The packet cases exercise plain stacks,
signed windows, state changes and click mode encoding. The control corrupts
the expected bytes and must produce a decoding or encoding mismatch.
Horizon checks inbound slot translation, clears and full inventory transfers
between a slot and the cursor for all 1,332 non-air items. The transfer cases
invoke Slot.safeInsert at capacity boundaries and Slot.safeTake for every
legal initial stack count. The plain-slot fixture supplies the requested
amount for left and right clicks.
Rust must reproduce the resulting slot, cursor and mutation flag. The game
methods supply expected limits. Rust looks up each protocol ID in its item
table and reads the limit by name from a separately generated report. A
changed limit must fail validation. The desktop runner stages that report
beside the executable along with MMT's verified crafting remainders. Without
the item report the legacy default of 64 and missing remainders remain gaps.

The table suite runs the original CraftingMenu.quickMoveStack on all 45
non-result slots for five source sizes and six destination layouts. The
fixture has no player entity and only exercises ordinary stacks. It checks
every destination and source slot, including the no-space cases.

## Live stock menu comparison

After the API check, use its printed directory as $run.

```powershell
cargo build --locked -p mchyper-server
bun tools/menu-proof.ts $run
```

This starts an isolated Java server and records the player save immediately
before each pickup, grid placement and result shift-click sequence. It replays
the same packets through the Rust menu and running server on copies. All
clicks deliberately have a stale revision to force full slot and cursor
snapshots. The initial revision offset varies with setup commands. Subsequent
changes must match. Two logs yield eight planks. Two honey bottles yield six
sugar with one empty bottle in inventory and one in the grid. Three stone
blocks yield three buttons. Dirt stays in the grid as the unchanged control.
The fixture covers default remainders and plain stacks. It does not establish
special recipe, equipment or arbitrary component behavior.

The grid comparison runs the original shaped and shapeless matchers for
all 19,764 arrangements of empty, A and B on 2×2 and 3×3 grids. It uses
two synthetic recipes with repeated ingredients, alternatives and mirroring.
This isolates matching from recipe loading and result consumption.

The original window-zero handler discarded every click without a separate
container. Command crafting bypassed it. Reproduce with the normal GUI on
isolated copies after building the server and running the registry capture.

```powershell
cargo build --locked -p mchyper-server
bun tools/registry-proof.ts --join --craft
# Set $base to the printed registry run directory.
./tools/stock-desktop.ps1 -Evidence $base -Reference
./tools/stock-desktop.ps1 -Evidence $base -Grid
# Set $session to the desktop-* directory name printed by the Grid run.
./tools/stock-desktop.ps1 -Evidence $base -RejoinFrom $session
bun tools/stock-reopen.ts (Join-Path $base $session)
```

Run the Rust rejoin first. It checks an independent read-only copy before
stock opens the writable test save. Expect one log to become four planks,
three left in slot zero, one at (0,91,2), position (0.5,90,0.5). The desktop
is stock Java. The protocol probe is Horizon. That desktop sequence uses ordinary pickup clicks. The live comparison
above covers a separate shift-click path.

From the Horizon checkout, use the registry run directory relative to
the server checkout for the paired game. These runs use software rendering
when no hardware adapter is available.

```powershell
bun tools/hyper/stock-play.ts --fabric
bun tools/hyper/stock-play.ts $base --recipe
```

The Fabric reference uses Loader 0.16.7, the base and resource loader modules
from Fabric API 0.116.5+1.21.1, and Java 21. Without the resource loader the
server discovered the mod but did not register its recipes. Java 25 failed
during the resource loader's class transformation. The removal control keeps
the loader modules. The pair also checks movement, restart and reopening the
edited copy with stock Java. It stages runtime resources and uses a synthetic
pack, so a player's launcher and signed-in account remain separate checks.

Query a recorded path with the evidence directory printed by the runner.

```powershell
bun tools/api-path.ts $run server ServerGamePacketListenerImpl.handleContainerClick 'net/minecraft/world/inventory/Slot.safeInsert:(Lnet/minecraft/world/item/ItemStack;I)Lnet/minecraft/world/item/ItemStack;'
```

A null binding means no direct comparison. Ambiguous names require the full
signature. The query excludes dynamic call sites and field references.

For diagnostics on a single direct path, append `--plan` and the exact player action.

```powershell
bun tools/api-path.ts $run server ServerGamePacketListenerImpl.handleContainerClick 'net/minecraft/world/inventory/Slot.safeInsert:(Lnet/minecraft/world/item/ItemStack;I)Lnet/minecraft/world/item/ItemStack;' --plan 'Pick up a partial stack with an occupied cursor'
```

This checks the replay receipt, index and jar before returning one candidate
research task per unbound signature on the path. Use the same host as the
evidence directory. Each task includes the obfuscated JVM descriptor and
`javap` arguments. Keep the evidence local. Group results by shared behavior before assigning work. The lead resolves
unknown declarations in `unresolved` and reviews the scope of existing
bindings. A fixture proposal still needs a stock comparison and failing
control before it can count as verified.
