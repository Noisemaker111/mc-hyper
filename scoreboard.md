# MC Hyper scoreboard

The [README](README.md#player-acceptance) defines drop-in play and recovery. After each measured step, update the affected row with the result, input scope, receipt and first remaining gap. Keep the active plan current. Git records the previous scores.

## Plan

1. **Prioritize shared startup causes and the first player journey.** Start with codec construction, stream byte accounting and exception behavior against original Java. The codec cohort touches 47 of 241 failing archives, across explicit stops and initializer errors. Inspect initializer errors before treating a later receiver failure as a separate fix. In parallel, run Disenchanting Table with providers selected from the original Fabric descriptors and verify the placement state, inventory and position on the Rust restart and the stock copy. Keep the JDK file watcher, environment and cleanup boundaries on their own reference captures.
2. **Integrate and remeasure.** For shared execution, run `bun tools/mmt-oracle.ts check`. Replay both full constructor populations with `bun tools/pack-wave.ts`. Use `bun tools/pack-stops.ts RUN_A RUN_B --plan` to check what the next batch covers and what it leaves open. Add `--json` for the full archive log. Track changed providers separately and keep any lost returns, starts or registrations. See the [comparison steps](docs/compatibility-workflow.md#repeatable-work-queue).
3. **Finish the player journey.** Exercise two desktop players, crafting or placement, restart, rejoin and stock reopen on a disposable copy of a real pack. Record both directions of stock join, original-file integrity, interrupted launch, missing provider and manual rollback. Repeat per supported loader and game combination.
4. **Measure equivalent play.** Once the player checks pass, record startup and join time, server tick time, client frame time, CPU and peak memory against stock on the same pack, hardware and save.

## Results

| Outcome | Latest measured result | Pass condition |
| --- | --- | --- |
| Two-pack startup | **298/539** distinct attempted archives clean, **241** failing, **45** skipped. The same-provider replay `wave-xDPUvW` retained all returns, clean starts and registered IDs. One failure changed its recorded stop. The earlier provider expansion recovered 16 versus the original baseline. | Zero unexplained startup and initializer failures, zero lost returns or registered IDs, and an evidence-backed reason for every skip. |
| Shared Java execution | **278/278** fixture calls matched Java 21 on the server interpreter, native-first execution and Horizon in `compiled-bySQAR`. Wrong values, state, exceptions and absent providers failed. Both pinned installations passed nested text and style decode with diagnostic adapters. The component builder now calls the original encoder cache during Rust startup. Cache behavior and the normal codec wire providers still need parity checks. | All affected Java comparisons agree on returns, writes, callback order and exceptions. Altered values, state and absent providers fail. |
| Stock cross-joins | Horizon joined stock Fabric and placed the controlled block in `desktop-yml5sh_j`. The stock Java 1.21.1 desktop client joined the rebuilt Rust server and held play for 10 seconds with zero exceptions in `real-client-2026-12-20T06-44-35-046Z`. With the original mods, stock Fabric verified the table and Horizon stopped during item registration before connecting in `dt-stock-control-qtf8k7tp`. | Both directions complete login, receive the relevant registry and allow the selected action. Retain the first wire or registry difference for a failure. |
| Registered block and recovery | **1 controlled Fabric 1.21.1 fixture** exercised placement, jar discovery on restart, reconnect and stock reopen. The state, stack of two and player position survived. The original table's registration and four placement directions passed in Rust. The Rust server discovered all three original jars and reached listen in `encoder-cache-xqdy88n4` after using the original `EncoderCache.wrap`. Player placement, restart, reconnect and stock reopen for the original mod remain unverified. | Two players agree on the placed block and item change. Restart and stock reopen preserve block state, inventory and position. Removing the provider makes the corresponding content unavailable. |
| Ordinary launch and rollback | The staged Fabric fixture preserved its instance files, rejected recipe and item access without its provider, and reopened the vanilla control in stock. Full-pack launcher, two-player recovery and interrupted-launch rollback are unverified. | Use an existing launcher profile and server folder with zero manual repacking, conversion or mod removals. Count manual steps and compare original files after success, unsupported inputs and an interrupted launch. |
| Comparable gameplay performance | Unmeasured on an accepted shared pack. | Record repeatable stock and MC Hyper timings and resource usage under equivalent play. |

## Startup baseline

Minecraft 1.21.1 on Windows with JDK 21.0.13 and native-first execution. Each installation retains its own libraries, patches and provider order.

| Installation | Demand and latest receipt | Clean / attempted | Skipped | Jars with initializer errors | Registration writes |
| --- | --- | ---: | ---: | ---: | ---: |
| ATM10, NeoForge 21.1.268 | `demand-c2Bd90`, `constructors-jft5Z9` | 257 / 456 | 38 | 18 | 27,345 |
| Second pack, NeoForge 21.1.233 | `demand-9bslYv`, `constructors-8LnBI7` | 52 / 99 | 7 | 2 | 1,678 |

Sixteen archives occur in both packs, leaving 584 distinct hashes overall. Twenty ATM10 skips and all seven second-pack skips had no selected entry. The other 18 ATM10 skips had only filtered entries. Registration writes can come from failed calls. The current failure queue includes formatted-text codecs, watch events, original game providers and lifecycle calls. Re-rank from the next complete pair.

```powershell
bun tools/pack-wave.ts --provider-experiment .runs/constructors-wdvnTR .runs/constructors-IpEtRk .runs/constructors-ocIasV .runs/constructors-4t0EVL
bun tools/pack-wave.ts .runs/constructors-GqFqbl .runs/constructors-IpEtRk .runs/constructors-fJtCWX .runs/constructors-4t0EVL --require-clean
bun tools/pack-wave.ts .runs/constructors-IpEtRk .runs/constructors-kcflRy .runs/constructors-4t0EVL .runs/constructors-lySMf8 --require-clean
bun tools/pack-wave.ts .runs/constructors-kcflRy .runs/constructors-xonJbN .runs/constructors-lySMf8 .runs/constructors-ePcUgz --require-clean
bun tools/pack-wave.ts .runs/constructors-xonJbN .runs/constructors-jft5Z9 .runs/constructors-ePcUgz .runs/constructors-8LnBI7 --require-clean
bun tools/pack-stops.ts .runs/constructors-jft5Z9 .runs/constructors-8LnBI7 --plan
```

The clean-start gate exits 3 for the 241 failures. Regrading the saved pair reproduced 298 clean, 241 failing and 45 skipped. In `wave-xDPUvW`, Kiwi's `CustomizationHooks` moved past `WinNTFileSystem.list0(File)` and stopped at a missing receiver. In the previous wave, three ATM10 callers moved past `FeatureFlags.VANILLA_SET`. Applied Mekanistics and AE2 Import Export Card stop at `FeatureFlags.DEFAULT_FLAGS`. Rechiseled stops at `FeatureFlagSet.of()`. The twelve highest-ranked individual targets account for 57 of the 241 failing archives. Across overlapping categories, 47 have a codec or stream-codec event, 37 have an exception without a frame in the receipt, and 35 have an invalid-bytecode event. Eleven of 32 archives with receiver errors also have an initializer error. These counts locate candidate fixes. Replays measure the effect of a change.

Six distinct archives require `ComponentSerialization.CODEC`. The nested and styled text in `compatibility-text-2026-12-20.json` re-encoded to the exact original JSON bytes. In `compiled-vO9JUK/codec-wire-stock.txt`, stock Java's four codec stream adapters each wrote and consumed a six-byte NBT string tag and rejected a truncated tag at byte three. The accounting limit rejected a list after 1,080,042 bytes. The trusted adapter read all 2,400,086 bytes. Promotion of the diagnostic adapters is pending NBT/DFU and accounting parity.

The stock watcher capture `watch-service-51afa60a` observed creation, modification, deletion, cancellation and rejection after close. Six ATM10 callers still stop at `FileSystem.newWatchService`. Stock Windows Java allocates a completion port and starts a poller. The runtime still needs event delivery and closure. Four ATM10 callers lack `ProcessEnvironment.environmentBlock`. Four others fail at `Thread.start0` in `CleanerFactory`. The stock trace establishes the native boundaries for later isolated environment and cleanup checks.

Adding the exact patched food properties and effect-instance classes in `constructors-PJtea1` and `constructors-SvARZs` moved seven callers and recovered none. Four now require `MobEffect.CODEC`. Three require `ExtraCodecs.NON_NEGATIVE_INT`. The same-settings results retain their original provider lists.

The server and Horizon MMT ingestion probes agreed in `mmt-fingerprint-d1a0778b`. Each of three contract edits changed both fingerprints, and restoring the inputs restored the original. The Horizon dispatch pin and the Java transcript replay both passed. The integrated Windows Horizon executable built and ran the original-mod stock control to its startup failure.

The controlled Fabric desktop evidence is in Horizon's `.tmp/desktop-yml5sh_j`. Java capture `compiled-AEnS2E` recorded enchanting table and obsidian settings and inherited declaring classes. Fourteen Rust property checks passed. `placement-callback-test.log` checks four original table directions, and `saved-state-test.log` recovers a non-default state through a changed registry assignment. Removing Fabric API from a disposable pack restores the missing `FabricItemGroup.builder()` error in `rust-missing-fabric-api.log`. The directory mount and host streams let the three pinned original jars advance through MonoLib configuration. `rust-fabric-component-trace.log` identifies the first missing call as `EncoderCache.wrap(Codec)` during `DataComponents.<clinit>` before `COMMON_ITEM_COMPONENTS` is written. Thirteen embedded Fabric entrypoint providers remain unexecuted. These receipts are in `disenchanting-properties-64571b21`. See the [desktop test guide](https://github.com/Noisemaker111/minecraft-modding-tools/blob/main/bench/oracle/api-parity.md) to reproduce the controlled run.
