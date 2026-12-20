# MC Hyper scoreboard

The [README](README.md#player-acceptance) defines drop-in play and recovery. After each measured step, update the affected row with the result, input scope, receipt and first remaining gap. Keep the active plan current. Git records the previous scores.

## Plan

1. **Advance startup and play together.** Compare formatted-text decoding and file watching against Java. Trace the original food/effect providers and runtime lifecycle separately while their causes are independent. In parallel with those startup gaps, run the two stock cross-joins and take the controlled block fixture through a normal launcher and server start.
2. **Integrate and remeasure.** For shared execution, run `bun tools/mmt-oracle.ts check`. Replay both full constructor populations with `bun tools/pack-wave.ts` and grade the first remaining failures with `bun tools/pack-stops.ts`. Track changed providers as a separate experiment. Keep clean, failed and skipped counts and any lost returns, starts or registrations. See the [comparison steps](docs/compatibility-workflow.md#repeatable-work-queue).
3. **Finish the player journey.** Exercise two desktop players, crafting or placement, restart, rejoin and stock reopen on a disposable copy of a real pack. Record both directions of stock join, original-file integrity, interrupted launch, missing provider and manual rollback. Repeat per supported loader and game combination.
4. **Measure equivalent play.** Once the player checks pass, record startup and join time, server tick time, client frame time, CPU and peak memory against stock on the same pack, hardware and save.

## Results

| Outcome | Latest measured result | Pass condition |
| --- | --- | --- |
| Two-pack startup | **298/539** distinct attempted archives clean, **241** failing, **45** skipped. Expanded providers recovered 16 versus the original baseline. The fixed-provider follow-up recovered 2 versus the preceding run. Both comparisons had zero losses. | Zero unexplained startup and initializer failures, zero lost returns or registered IDs, and an evidence-backed reason for every skip. |
| Shared Java execution | **278/278** fixture calls matched on the server interpreter, native-first execution and Horizon in `compiled-g67JJI`. The run exercised wrong results, state, exceptions and missing providers. It included zero isolated stock integer or item predicate calls. | All affected Java comparisons agree on returns, writes, callback order and exceptions. Altered values, state and absent providers fail. |
| Stock cross-joins | Desktop evidence open for Horizon → stock and stock → Rust on the selected modded session. | Both directions complete login, receive the relevant registry and allow the selected action. Retain the first wire or registry difference for a failure. |
| Registered block and recovery | **1 controlled Fabric 1.21.1 fixture** exercised placement, restart, reconnect and stock reopen. The jar's model appears in the world, hand and hotbar. The real-pack two-player journey is open. | Two players agree on the placed block and item change. Restart and stock reopen preserve block state, inventory and position. Removing the provider makes the corresponding content unavailable. |
| Ordinary launch and rollback | Full-pack launcher, server startup and rollback are unverified. | Use an existing launcher profile and server folder with zero manual repacking, conversion or mod removals. Count manual steps and compare original files after success, unsupported inputs and an interrupted launch. |
| Comparable gameplay performance | Unmeasured on an accepted shared pack. | Record repeatable stock and MC Hyper timings and resource usage under equivalent play. |

## Startup baseline

Minecraft 1.21.1 on Windows with JDK 21.0.13 and native-first execution. Each installation retains its own libraries, patches and provider order.

| Installation | Demand and latest receipt | Clean / attempted | Skipped | Jars with initializer errors | Registration writes |
| --- | --- | ---: | ---: | ---: | ---: |
| ATM10, NeoForge 21.1.268 | `demand-c2Bd90`, `constructors-IpEtRk` | 257 / 456 | 38 | 18 | 27,270 |
| Second pack, NeoForge 21.1.233 | `demand-9bslYv`, `constructors-4t0EVL` | 52 / 99 | 7 | 2 | 1,678 |

Sixteen archives occur in both packs, leaving 584 distinct hashes overall. Twenty ATM10 skips and all seven second-pack skips had no selected entry. The other 18 ATM10 skips had only filtered entries. Registration writes can come from failed calls. The current failure queue includes formatted-text codecs, watch events, original game providers and lifecycle calls. Re-rank from the next complete pair.

```powershell
bun tools/pack-wave.ts --provider-experiment .runs/constructors-wdvnTR .runs/constructors-IpEtRk .runs/constructors-ocIasV .runs/constructors-4t0EVL
bun tools/pack-wave.ts .runs/constructors-GqFqbl .runs/constructors-IpEtRk .runs/constructors-fJtCWX .runs/constructors-4t0EVL --require-clean
bun tools/pack-stops.ts .runs/constructors-IpEtRk .runs/constructors-4t0EVL --exact
```

The saved clean-start gate exits 3 for the 241 failures. The controlled Fabric desktop evidence is in Horizon's `.tmp/desktop-rwt14w0w`, including the placement and reconnect captures and the independently reopened stock Fabric log. See the [desktop test guide](https://github.com/Noisemaker111/minecraft-modding-tools/blob/main/bench/oracle/api-parity.md) to reproduce it.
