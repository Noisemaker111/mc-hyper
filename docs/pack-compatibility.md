# Pack compatibility work order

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

## Next comparisons from constructors-rQTLUI

Use the current exclusive groups for assignment. They contain 228 clean controls, 62 runtime, 55 game, 54 registry, 32 exception, 13 file, six property, five provider and one initializer-only jar. For diagnosis, count unique jars across terminal and initializer events. The following groups overlap.

1. Registry value and holder codecs reach 16 jars, including 11 terminal failures. They fall within 47 jars mentioning codecs overall. MMT should capture stock encode/decode results, default and missing keys, cross-registry values and holder identity with the same input under different registry IDs. The server needs real bidirectional conversion and explicit failure for missing registry contents before wiring the provider into both products. Test that a failed decode preserves existing values.
2. Twelve jars report out-of-bounds field access. Compare runtime allocations against declared owner, inherited slot count and descriptor on the pinned JDK, especially reflection objects. Fix the allocating boundary before extending individual methods. Verify that an unrelated receiver still fails and a field write survives a second read.
3. Thirty-two jars throw Java exceptions. Collect a bounded first-throw trace and separate expected rejection from missing runtime behavior before assigning fixes. In the file group, the three callers that reached isolated FileInputStream now reach writer or string failures. Compare the exact writer input with Java before expanding file support.
4. Keep these independent of the live simulation work. Exercise real constructor arguments and compare a state-changing callback against detached and unregistered controls. The strict test still reports the missing concurrent key set operation. Recheck the same target population, then actual placement and world writes, before attempting player recovery.
