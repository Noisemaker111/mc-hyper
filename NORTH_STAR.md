# MC Hyper

A Rust client and server that let friends keep their Minecraft worlds, launchers and mods across every Java Edition version. MMT owns the knowledge of what changed between versions and loaders. Both runtimes should work without a JVM. Stock Java remains the reference for behavior.

## Drop-in acceptance

A player changes the runtime in the launcher they already use. A server operator changes the launch command in the folder they already manage. Both can switch back. Count and record every manual step from a fresh installation.

- Client. Open an existing instance with its mods, configs, options and resource packs intact. Use the launcher’s normal account flow. Keep tokens out of logs and generated files outside the instance.
- Server. Load an existing world with its settings, player data, mods and permissions. Discover versions and loaders from the installation. Explain unsupported inputs before writing anything. Manual repacking, conversions and mod removal count as compatibility gaps.
- Recovery. Use disposable copies with a known stock baseline. Check original file contents after success, an unsupported pack and an interrupted launch. Opt in to saves only on a copy. Reopen that copy in stock and verify the same inventory, block and player position. Record any rollback steps.
- Scope. A developer command or simulated launcher can isolate a failure. Repeat through the actual launcher and server startup before calling that combination drop-in.

## First shared play session

Start with 1.21.1 and a disposable world because the original server has a recorded join there. Confirm the client can target that protocol before building a pack around it. If the client only boots a different version, capture the missing route as the first failing test.

1. Pin both builds, game version, loader, seed and MMT knowledge fingerprint. Compare one version-sensitive registry entry in both processes. Change the source fixture and require both results to change or reject the mismatch.
2. Join stock from the fork and join our server from stock separately. Record the first packet or registry difference. A matching bug in two Rust implementations can look like success.
3. Join the Rust pair on a desktop, move, craft, place a block, save, restart and reconnect. Compare inventory and block state with stock and retain a screenshot plus the save and packet evidence.
4. Verify a shared modded behavior on both sides with an absent-provider control. Use these desktop checks for integration and acceptance. Drive daily work from compiled API comparisons across callers, versions and loaders. A stock ATM10 launch is unnecessary.

## What counts

The [shared MMT test guide](../modding-accelerator/bench/oracle/README.md) describes the comparison commands. Run `bun tools/mmt-oracle.ts check` for one Java reference replayed by both products.

A version claim covers only the tested combination and action. Keep receipts with exact inputs and a failing control. A loader reaching discovery, a jar census and a headless login each answer different questions. None measures playable frame time.

## When to optimize

Measure development tools now against identical inputs and outputs. Defer gameplay tuning until compatibility, ordinary installation, persistence and rollback work. Compare equivalent workloads and saves.
