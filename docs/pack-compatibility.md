# Pack compatibility work order

Use the [compatibility workflow](compatibility-workflow.md) for new inputs. The observations below refer to local, read-only pack copies. Recompute the queue from current receipts before scheduling work.

## Plan and scoreboard

The first player milestone is one real registered modded block in an existing Java Edition instance. Join the Rust server from Horizon, use the block, save, restart, reconnect, and open the changed save in stock with the same provider. The full finish line is [drop-in play and recovery](../NORTH_STAR.md#drop-in-acceptance) for each supported loader and version, with the existing launcher, world, configuration, and rollback path.

| Outcome | Latest evidence | Pass condition |
| --- | --- | --- |
| Startup on the pinned packs | 298 of 539 distinct attempted archives clean, 241 failing, 45 skipped. The expanded provider comparison recovered 16 with zero lost returns, clean starts, or registered IDs. | Zero unexplained startup or initializer failures and zero losses on unchanged inputs. Every skipped archive has an evidence-backed disposition. |
| Shared execution | 278 Java fixture calls matched on interpreter, native-first execution, and Horizon. | Affected Java cases agree on returns, state, writes, and exceptions. Wrong-result, removed-provider, and failure controls reject. Current MMT fingerprints and Horizon dispatch agree with the candidate builds. |
| Real cross-joins and registered content | Desktop proof remains open. | Horizon joins a stock server, stock joins the Rust server, and the Rust pair agrees on the selected block's registration, delivery, rendering, and behavior. Preserve the first wire or registry difference for any failing direction. |
| Restart, stock reopen, and rollback | The complete player path remains unverified. | After craft or placement and restart without explicit jar arguments, reconnect and reopen a copy in stock. Position, block state, ownership, and item counts match, and the absent-provider control rejects the corresponding item and recipe. Preserve original worlds and instance files through the unsupported-input and interrupted-launch controls. |

1. **Verify the baseline.** Run `bun tools/product.ts` to check all three local checkouts. Regrade the frozen two-pack receipts below, keeping the expanded provider experiment distinct from the fixed-provider comparison. Check the exact failure queue and skipped-archive reasons before picking work.
2. **Cover the next independent gaps.** Trace formatted-text decoding and filesystem events against original Java in the same batch where their edits are independent. Verify original game providers and runtime lifecycle separately where the pinned data supports a useful comparison. Trace the first missing piece of the one-block player path alongside the startup work. Tackle shared causes across callers and packs and preserve negative controls.
3. **Integrate and remeasure.** Verify the Java comparisons on both server modes and Horizon, then run `bun ../mc-client-hyper/tools/hyper/sync-dispatch.ts --check` from the server checkout. Compare both complete packs with unchanged inputs and retain the per-caller loss checks. A changed stopping point stays an open failure. Update the scoreboard with clean, failing, and unverified counts plus the first remaining player-path gap.
4. **Close the product rows.** Use `bun tools/product.ts proof` to locate client evidence gaps, then go through the [first shared play session](../NORTH_STAR.md#first-shared-play-session) on isolated copies. Repeat through the ordinary launcher and server startup before crediting drop-in acceptance. Finish the cross-joins, play, restart, stock reopen, and rollback independently of the constructor census.

## Cross-pack startup evidence

The Windows replays use Minecraft 1.21.1, Microsoft JDK 21.0.13 and native-first execution. The original pair selected 26 executable support classes. The latest pair selects 36 per pack. Each installation retains its own provider order, libraries and patch receipts. ATM10 uses a transformed enum and selected client-patched classes. The second installation uses the reproduced NeoForge server patch for DyeColor. These runs measure constructor behavior. They cannot establish an effect of the loader version or prove that a world runs.

| Installation | Demand index | Original → latest | Clean jars / attempted | No attempt | Initializer errors by jar | Registration writes |
| --- | --- | --- | --- | --- | --- | --- |
| ATM10, NeoForge 21.1.268 | demand-c2Bd90 | constructors-wdvnTR → constructors-IpEtRk | 245 → 257 / 456 | 38 of 494 | 23 → 18 | 27,011 → 27,270 |
| Second pack, NeoForge 21.1.233 | demand-9bslYv | constructors-ocIasV → constructors-4t0EVL | 48 → 52 / 99 | 7 of 106 | 5 → 2 | 1,674 → 1,678 |

The aggregate provider experiment `wave-xjft41` covers 584 distinct archive hashes. Among 539 attempted hashes, 282 remained clean, 16 recovered, 38 reached a different failure and 203 retained the same failure. All 298 clean hashes passed wherever attempted. No previous return, clean start or registered ID was lost. No new caller reported an initializer error. Writes can come from partially failed calls. The 45 skipped archives remain outside the success rate. ATM10 had 20 without a selected entry and 18 with only filtered entries. All seven second-pack skips lacked a selected entry.

The intermediate complete pairs in ATM10 then second-pack order were `DSzocH / EtmYKs` (252 failures), `ZX0cvu / mN0GFJ` (245), and `GqFqbl / fJtCWX` (243). The last pair added seven original game geometry classes. The subsequent comparison kept these providers fixed and recovered two more hashes after correcting class mirror storage and constructor access. Only the isolated comparison can distinguish this change from provider expansion.

```powershell
bun tools/pack-wave.ts --provider-experiment .runs/constructors-wdvnTR .runs/constructors-IpEtRk .runs/constructors-ocIasV .runs/constructors-4t0EVL
bun tools/pack-wave.ts .runs/constructors-GqFqbl .runs/constructors-IpEtRk .runs/constructors-fJtCWX .runs/constructors-4t0EVL --require-clean
bun tools/pack-stops.ts .runs/constructors-IpEtRk .runs/constructors-4t0EVL --exact
```

The clean gate exits 3 because 241 hashes still fail. The exact queue contains 162 distinct recorded events, 106 seen in a single hash. Across all attempted environments, 219 failing hashes report one distinct event and 22 report multiple events. The event count measures observed failures. One generic exception may hide different causes. An earlier failure can prevent later calls from executing.

The two verified manifests share 16 identical archives. Among the other 90 second-pack jars, 17,157 of 19,414 distinct references to Java, Minecraft and NeoForge members also occurred in ATM10. They account for 344,312 of 347,670 static sites. The count uses owner, name and descriptor. It includes fields and bootstrap references and says nothing about execution order, reflection or dynamic frequency. Different bytes can still be different versions of the same mod.

The Java 21 comparison `compiled-g67JJI` matched 278 fixture calls on the interpreter, native-first path and Horizon, including list equality callbacks and exceptions. The checks rejected altered results, state, exceptions and absent providers. This run included zero isolated stock integer or item predicate calls. The live asset, registry, multiplayer and stock-save checks remain open.

## Next shared work in dependency order

1. **Trace text decoding.** Six distinct archives request the component codec. With the opt-in test adapters, the Java reference retains the nested children and styles. The interpreter produces JSON with both children and then loses siblings on decode. Keep the trusted stream adapters out of regular dispatch until accounting and failure behavior are verified. Five archives separately request the common space component. Check the actual provider graph before grouping these stops.
2. **Observe file events.** Six archives request a watch service. One other caller requests a path matcher. Compare isolated file creation, modification, deletion, event ordering, cancellation and closure against Java. A successful empty watcher would hide writes.
3. **Probe original game providers.** Four archives need the possible-effect class and three report the outer food properties class. Verify constructor descriptors and static codec producers against each installation before adding providers. Keep missing class, initializer and codec observations distinct.
4. **Separate lifecycle failures.** Four archives report process environment initialization failures and four report the cleaner reaching thread startup. Use a controlled environment and compare actual callbacks and state before exposing host services. Do not forward arbitrary host environment values to mods.

After every integration re-run the affected journeys and complete comparisons. The [drop-in acceptance checks](../NORTH_STAR.md#drop-in-acceptance) remain the release criteria. The following earlier plans and populations are retained for reproduction.

## Reference population and limits

The initial census below is historical. For the expanded 456-jar population see the replay results at the end.

December 19, 2026. Run `python tools/pack-scope.py INDEX --run RUN --mods MODS` and `bun tools/constructor-loop.ts RUN`. The installed ATM10 1.21.1 NeoForge 21.1.268 archive hash multiset matched demand-c2Bd90 and constructors-ltFf81 (manifest 8a277054124d8fbfb00db85d7e6290ed682c2f64d2856af7c04bb9651668d6e4). Keep this separate from the Linux ATM10 8.7 server and five Fabric-descriptor archives in demand-1Fufy5. The latter include one multi-loader jar. Neither is a second full compatibility trial.

* 494 distinct jars, 135589 indexed classes, 1139 duplicate class observations. 491 NeoForge descriptors, 494 distinct top-level IDs with one duplicate ID. 353 distinct direct server/both caller-to-required-ID edges across 229 callers, ignoring platform IDs. All ten IDs without a top-level match appear in first-level nested NeoForge descriptors, reaching 12 distinct direct callers. Thirteen nested IDs occur in multiple parents. Two nonstandard dependency shapes were excluded. Nested providers, versions, side, ordering and optional constraints still need loader resolution. 155 distinct callers require at least one ID declared by a terminally failing jar. This is exposure only.
* 562 selected entries, 81 filtered, 10 unsupported constructors, 471 attempts, 230 returns, 212 clean returns. Of 47 jars without an attempt, 20 had no selected entries, 18 only filtered entries, nine only unsupported injection. Of 447 attempted jars, 191 clean, 238 terminal (70 also have initializer errors), 18 initializer errors only. Isolated execution lacks pack lifecycle order.
* 226 jars have blockstate assets, 284 have models, 343 data. Horizon plans assets and wire surfaces, supports selected Fabric entrypoints and registry writes and has NeoForge handshake tables. The last client proof passed two component checks. Boot, live join and physical GPU recovery were unverified. The interrupted two-ID-range inventory log includes reverse writes and absent-provider rejection, without a complete session receipt.
* The server scans descriptors and plans access and mixin changes. Neither scanning nor source weaving establishes transformed runtime bytecode. The saved layout result is 380/391. A separate real-jar check selected four targets from 41 candidates in one jar and recorded 0/4 direct and 0/12 live calls. Its assertion counts failures. The last error names an inherited level check. The synthetic tick counter, survival tests and Java packet comparisons cannot establish real simulation, rendering or stock persistence.

## Implementation and decision gates

1. Lead owns the game execution source selection. Among 238 terminal jars, 21 lack a game class, 49 a field and 45 a method (115 unique). Match declarations from the pinned named game jar, distinguish missing definitions, inherited routes and unavailable dependencies. Exercise original bytecode in focused groups with and without exact support. Generate reusable selections from verified owners, reject changed digests, avoid blanket class initialization. Promote only with independent stateful callers and no lost registrations. Treat moved errors separately.
2. In parallel the runtime logging owner handles logger naming and identity (51 jars) with class, string and wrong-receiver controls. Trace method handles and protection domains separately (same 56 callers), plus scoped memory (12). Union 68, 50 also terminal. Never mark unsupported natives successful or assume removing one symptom clears a jar. Reflection owner handles descriptor-based parameter lookup, absent overload and throwing invocation in the reflection module. Lead owns shared wiring.
3. Server simulation owner binds the current world to tick receivers, tests detached/attached state, and requires observable tick success. Recheck the unmodified server jar with a pinned selection and explicit skip accounting. Verify real writes and save/reload before claiming simulation. Keep unsuccessful calls in telemetry.
4. Resolve nested providers and injection before interpreting ordering failures. Use MMT to capture stock loader choices, ordered entrypoints, post-transform signatures and registration events. Compare equivalent manifests with missing, duplicate and wrong-version providers. Replay access rules (248 jars), declared mixins (298), nested metadata (70) and enum extensions by verified input digest. Preserve conflicting transforms as failures. Use first differences to select generic transformations. Generate version-specific data in MMT only.
5. After integration check both locked MMT revisions and live fingerprints with changed input, synchronize Horizon dispatch, replay Java interpreter/native/client with exception, mutation and removal controls. Compare all pinned constructors including prior successes and writes. Check ordered registry, configuration, ping, completion, delivery and reconnect. Require server IDs and actual client registration before testing hand, world and chunk rendering. Expose unknown channels and unsupported graphics callbacks.
6. Collect stock client to Rust server and Horizon to stock controls, then a two-player desktop session on isolated copies with original launcher, craft/place/tick, save, restart without explicit jars, reconnect, check position and inventory and reopen a copy with stock. Remove a provider on another copy, interrupt a launch, rehash originals. Record manual steps. Repeat for each tested loader/version. Reserve desktop and writable save for one owner when gameplay is clear.

## Parallel constructor replays

Reuse the verified manifest above. The 562 selected entrypoints include 81 excluded by side. Supporting the actual FML container through both parameter types allowed ten more constructor calls from nine jars. That yields 481 calls from 456 jars. Of the other 38 archives, 18 have only client entrypoints, two have ambiguous owners, four have entrypoints only inside nested archives and 14 have no observed Mod annotation. Loader discovery still has to account for those inputs.

| Local evidence | All attempts clean per jar | Calls returned | Clean calls | Jars with any recorded initializer error |
| --- | ---: | ---: | ---: | ---: |
| constructors-ViJagq, expanded injection | 197/456 | 238/481 | 218/481 | 92 |
| constructors-3YiEqD, guarded game execution | 199/456 | 240/481 | 220/481 | 92 |
| constructors-jnBW06, same execution settings | 204/456 | 244/481 | 225/481 | 79 |
| constructors-neo47N, isolated reads, marker, logger and Netty providers | 223/456 | 248/481 | 246/481 | 26 |
| constructors-8Nf2t3, item setters with the wrong allocation assumption | 223/456 | 248/481 | 246/481 | 26 |
| constructors-rQTLUI, Java-allocated builders | 228/456 | 253/481 | 251/481 | 26 |
| constructors-hSuoDC, final code with original ViJagq settings | 226/456 | 251/481 | 249/481 | 26 |

The primary comparison uses the original 15 support classes in both constructors-ViJagq and constructors-hSuoDC. Clean starts increased by 29 and registrations rose from 21,147 to 23,020. No caller lost a return, clean result or registration. The same code with 26 support classes in constructors-rQTLUI yielded two more clean starts and one additional entry. Keep those two effects separate. Both runs are isolated discovery experiments.

The guarded experiment selects 26 support classes, using the named game and the exact NeoForge patch pinned by the MMT receipt. The unguarded selection in constructors-nYtebu replaced a working sound provider, losing four clean starts and 712 entries across nine jars. Keep the static-field owner exclusion. The two gains before constructors-3YiEqD involved a change of inputs. Measure code changes against constructors-3YiEqD with identical execution controls.

The first integrated replay assigned 132, 110, 78 and 136 attempted jars to four workers. Every entrypoint for a jar ran on one worker with fresh state per entrypoint. The manifest order was restored for comparison. The five new clean jars came from five distinct baseline groups. All 199 earlier clean jars and every prior registration survived. The 261 extra registration entries include partial writes by failing constructors. These are per-caller snapshots and do not establish callback order in a running pack.

With the final allocation fix, workers processed 108, 125, 89 and 134 attempted jars. Comparing constructors-3YiEqD to constructors-rQTLUI found 29 more clean jars and 13 additional returns. Registrations increased from 21,148 to 23,021 with zero losses. Of the 1,873 additions, 1,827 came from clean constructor calls and 46 from other calls. The clean-start gate correctly failed. Of 456 jars, 227 still have a failed call and one has only initialization errors. There are 228 failed calls and two returns with initialization errors. One affected return belongs to a jar with another entrypoint that failed.

The comparison with Java includes stock sound identity and ranges, path callbacks, named registry keys and superclass calls to inherited interface defaults. The latter failed on a separate Java fixture before the fix. Six installed callers then reached an unresolved logging operation. Trace initializer entry separately from error order with `MCHYPER_TRACE_INIT` set to an internal class name during a focused replay. Five of seven StatusLogger traces in constructors-KELqbb entered through a marker factory. Supporting marker identity exposed a second entry through Netty. Its constant pool only requests a fresh ConcurrentHashMap. The host factory verifies the installed instructions and constructor references, rejecting changed code. This path leaves direct buffers, VM limits and arbitrary method-handle natives unimplemented.

### Reproduce a full comparison

Use the private evidence directories under the server's `.runs`. A complete run prints a new evidence directory even when startup fails. Substitute that directory for CURRENT. The no-loss gate and clean-start gate have different meanings.

```powershell
bun tools/pack-blockers.ts .runs/demand-c2Bd90 --compare .runs/constructors-3YiEqD --same-mode
bun tools/constructor-lanes.ts .runs/constructors-3YiEqD CURRENT
bun tools/constructor-loop.ts .runs/constructors-3YiEqD CURRENT --require-no-loss
bun tools/constructor-coverage.ts CURRENT --expected-zero 38 --control 1 --require-no-unknown
bun tools/constructor-loop.ts CURRENT --require-clean
```

### Failure controls and player evidence

* Item property tests initially allocated the fixed host handle. Java `new` instead allocates an ID from the loader even for a class with no executable layout. The first integrated replay moved five failures to DataComponents and two to a missing field. Check the class name and the absence of a loaded layout before selecting host state. Check a real loaded field separately. The stock DataComponentMap builder still reaches an unsupported fastutil iterator on the loaded layout path.
* MMT verified the stock builder snapshots and the exception raised when building an item with damage and a stack size greater than one. The compiled-VDJs2a replay matched 225 fixture calls on the interpreter, native path and Horizon, including Java-allocated item builders. It rejects altered state, results and missing providers. This run contains no isolated stock integer methods. The file comparison uses JDK 21 separately. It checks raw bytes and decoded text side by side after reopening a stream, including malformed UTF-8 and invalid ranges. Files remain in an isolated, in-memory namespace.
* The generated Fabric replay completed discovery, replacement, removal, throwing initialization, two registry ID assignments, inventory delivery, reverse writes and missing-provider refusal. The real server tick sample improved to 3/12 invocations from 0/12 with a level bound. Nine calls still failed. Neither result establishes desktop play, two-player synchronization, recovery after a crash, or reopening a changed world in stock.

## Two batches from constructors-rQTLUI

The reference has 481 attempted constructors in 456 jars out of 494 installed archives. Its 228 clean jars stay in the full comparison. Use the [staged replay](constructor-plan.md) with the same ordered libraries, patched game, enum transformation and 26 support classes. All runs below read the same pack. Each constructor starts in a separate VM state. No test here restores a real player's inventory.

* First four groups, constructors-9kXHP2. Eleven of 161 jars became clean across 171 attempts. The groups were runtime 4/62, registry 3/54, file 2/13 and exception 2/32. Of 2,158 additional registration entries, 186 came from clean callers. One caller that still failed accounted for 1,942 entries.
* Second four groups, constructors-lQQxvl, before the formatting comparison. Four of 67 jars became clean across 81 attempts. The groups were game 0/55, properties 2/6, providers 1/5 and initializer-only 1/1. Of 894 additional entries, 113 came from clean callers. The groups in both batches refer to the original failures even after a change in the terminal error.
* Neither focused comparison lost a return, clean result or registration. These experiments exclude clean control jars and used different code revisions. Use the complete replay to measure total gains.

### Combined Windows replay

In constructors-grim8b the first batch ended at 204/562 selected entries before the remaining entries and clean controls ran. Four workers handled 94, 131, 97 and 134 attempted jars. The 481 attempts returned 267 times, with one return carrying initializer errors. Overall 21 jars recorded initializer errors. All 228 earlier clean jars stayed clean. The 15 newly clean jars give 243/456, leaving 213 jars with terminal failures across 214 attempts. The strict gate failed as expected.

The 23,021 original registration entries survived. Of 3,052 additional entries, 299 came from clean calls and 2,753 from calls still failing. No caller lost a return or a clean start. The 38 unattempted archives still include 18 with only filtered entries and 20 without a selected entry. This run uses the original Windows probe from revision 90d3c19, with the later runtime code through 62eafa6. The nested-provider experiment is separate. An incomplete remote run lacked enum-values.txt and contributes no results. The later runner includes this file. Record the execution host when comparing later runs, since host line endings and platform properties differ.

The separate nested-provider experiment found 161 occurrences of 144 distinct archives. All 105 conservative selections matched a stock-selected digest. The diagnostic declined 12 ambiguous selections and 10 unverified version ranges. NeoForge's own selector supplied the full 127. The two nested libraries resolved at depths one and two. A third provider was already in a root archive and needed interface field lookup.

For the next comparison, start with the following observed dependencies. The group counts describe symptoms and are not predictions of clean starts.

1. Six terminal callers require ComponentSerialization.CODEC. Compare the original game encoding of text, formatting and siblings, including invalid inputs. Three distinct other callers need ByteBufCodecs.holderRegistry. Use two different registry ID assignments and reject unknown IDs. Another three see StreamCodec.dispatch in an initializer but fail elsewhere. These three signatures cover 12 distinct jars, nine terminal. Keep encode and decode failures visible.
2. Five jars stop at ItemStackLinkedSet.createTypeAndComponentsSet. Check insertion order, equivalent copies, different counts, changed components and removals against stock. Retain the 1,942 writes exposed by the reflection change in one of these callers.
3. Four jars have both InnocuousThread initialization failures and a null Cleaner receiver. Trace construction first, then prove cleanup occurs exactly once. Count those four once. Four separate ProcessEnvironment failures occur during initialization. Avoid exposing the host environment to pack code.
4. Three callers cannot copy properties from bare block handles. Capture the source field values, registry identities and behavior callbacks before attempting copies. Verify a newly constructed modded block and a built-in block separately. The stock copy tests are controls for this work.

### Final formatting replay

The full Windows replay constructors-lSClV0 used the same two batches and Windows runner after the remaining formatting patch. All three previously affected jars reached a different error. The next stops were version discovery, a missing registry key and list selection with a random source. The registry caller added 758 entries before failing. All 26,073 entries from constructors-grim8b survived, bringing the total to 26,831. All 243 clean jars stayed clean. The strict startup check still failed with 214 failed calls in 213 jars. Coverage stayed at 456 of 494 archives.

The same compiled Java caller checked the order of color and decoration changes, preserved receiver identity, replacement, reset and null behavior on stock Java and in both runtime products. The installed Style implementation must run outside the shared host lock. The independent missing-provider control must fail instead of inventing an empty style.

Run `bun tools/constructor-blockers.ts .runs/constructors-rQTLUI .runs/constructors-lSClV0 --json` for per-caller evidence and unique jar IDs for each direct game declaration. Of the original 228 affected jars, 15 became clean, 34 changed their stopping error and 179 kept the same stop. Of the remaining 213, 89 have at least one exact declaration match across 59 signatures and 43 declaring classes. A declaration alone does not establish that its initialization, dependencies or downstream calls work. The report keeps initializer observations separate and rejects changed settings and lost baseline successes.

### What the controls separated

* Configuration reads in constructors-CvpiM9 and constructors-4nqybn had different outcomes under native and interpreted execution. For a Java float of 1.5 the former formatted a non-number. The bytecode compiler doubled the index of the second long argument on the path to Math.multiplyHigh. The decimal test now requires actual native hits and checks both paths. Single-precision arithmetic rounds after each instruction in the interpreter. Methods that need that rounding enter the interpreter before executing any native instructions. In constructors-T5aLtH the two installed callers reached an unfreeze operation and a block tag instead.
* The standalone Java preview probe checks both VM flags, the disabled exception, a class bearing the preview minor version and a mismatched release. The default VM rejects preview classes. The preview initializer appeared in four jars, of which just one returned cleanly after the change.
* The loader now searches interface declarations before a superclass when resolving static fields. The Java control observes the number of classes initialized. The installed proxy reaches an IllegalStateException after field resolution. The logger control rejects cross-factory identity and checks that disabled debug messages never convert their arguments.
* Use `bun tools/nested-providers.ts RUN --owner INTERNAL_NAME` for conservative diagnosis. Use `bun tools/nested-replay.ts RUN providers` with the pinned Windows JDK and MMT for the actual selector. The second command writes an isolated experiment outside the comparable startup runs. It verifies all root and supporting archives, records selected hashes and adds only those nested jars to the application index. Never put the entire extraction directory on the class path. In nested-wcbLju the installed JarJarSelector selected 127 libraries. The single-level fluid provider and two-level JSON provider were present. The two callers moved to ByteBufCodecs.holderRegistry and Encoder.encode. Neither became clean from the added providers.
* Adding only FoodProperties.PossibleEffect in constructors-ev432F moved all four affected callers to MobEffectInstance.CODEC. The original class initializer also consumes its stream codec. Keep this change of support classes outside the main comparison. Similarly, copying a built-in block's settings still needs the original properties. A block constructed with a real properties argument now retains it. An unavailable source fails explicitly.

The Java fixture comparison in compiled-BqNxC5 covers 246 calls, including inherited interface fields, wide arguments and float rounding. It contains zero isolated game integer methods. The separate stock setup checks copy isolation on wheat and the smithing table. The live SecurityCraft sample still reports one successful direct invocation out of four and three successful server calls out of twelve. The last failed call reads an option through a null receiver. Do not infer a working tick loop from one successful target.

## Original comparison plan from constructors-rQTLUI

Use the current exclusive groups for assignment. They contain 228 clean controls, 62 runtime, 55 game, 54 registry, 32 exception, 13 file, six property, five provider and one initializer-only jar. For diagnosis, count unique jars across terminal and initializer events. The following groups overlap.

1. Registry value and holder codecs reach 16 jars, including 11 terminal failures. They fall within 47 jars mentioning codecs overall. MMT should capture stock encode/decode results, default and missing keys, cross-registry values and holder identity with the same input under different registry IDs. The server needs real bidirectional conversion and explicit failure for missing registry contents before wiring the provider into both products. Test that a failed decode preserves existing values.
2. Twelve jars report out-of-bounds field access. Compare runtime allocations against declared owner, inherited slot count and descriptor on the pinned JDK, especially reflection objects. Fix the allocating boundary before extending individual methods. Verify that an unrelated receiver still fails and a field write survives a second read.
3. Thirty-two jars throw Java exceptions. Collect a bounded first-throw trace and separate expected rejection from missing runtime behavior before assigning fixes. In the file group, the three callers that reached isolated FileInputStream now reach writer or string failures. Compare the exact writer input with Java before expanding file support.
4. Keep these independent of the live simulation work. Exercise real constructor arguments and compare a state-changing callback against detached and unregistered controls. The strict test still reports the missing concurrent key set operation. Recheck the same target population, then actual placement and world writes, before attempting player recovery.
