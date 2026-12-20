# MC Hyper

A player should be able to open an existing Java Edition pack, join a friend and change the world together. After a restart, both should find their builds and inventory intact. The long-term target spans Java Edition versions and loaders. Each supported combination needs its own evidence.

## How support carries across packs

The unit of implementation is a shared Java, loader or game behavior. The unit of acceptance is a player journey. The [compatibility workflow](docs/compatibility-workflow.md) connects them. Use the compiler and interpreter for the original code, generate versioned data from original providers and give each external service one tested implementation. A new pack should supply inputs and test cases. It should never require a list of exceptions keyed by mod name.

## One block across three repositories

Consider a mod that adds a switch. A model in a jar tells us how the switch could look. The mod's initialization code determines whether the switch exists at all.

1. **Identify the inputs.** Minecraft Modding Tools (MMT) records version changes, loader rules and versioned data such as registry entries and network definitions. The Rust server and Horizon fork each load those inputs through `mmt-layer`. Check their fingerprints before comparing behavior. A matching fingerprint establishes the same inputs.
2. **Run the mod.** Each process loads the entrypoints for its side. Supported Java methods run as native code or through the Rust interpreter. The execution code originates in the server project. Horizon keeps a pinned copy of the parts that can run independently of the server world. Each process owns its own heap and registrations.
3. **Join and draw.** The server announces the registered content. Horizon associates the server's IDs with local items and block states, resolves the switch's model and textures, and draws it in the hotbar, hand and world. A visible model alone cannot tell us whether the server recognizes it.
4. **Change the world.** The server accepts or rejects placement, adjusts the stack, applies block behavior and broadcasts the resulting state. Horizon must show the same switch after a live update and after loading the chunk on a fresh connection.
5. **Check independently.** Restart the Rust server, reconnect, then reopen a copy in stock Minecraft with the same provider. Check the position, block state and remaining stack. On a separate copy without the provider, confirm the corresponding item and recipe are unavailable.

This division also tells us where a fix belongs. MMT owns reusable Java reference scenarios, version data and ordered comparisons. The server owns simulation, saves and the shared execution implementation. Horizon owns the client bindings, graphics, input and desktop checks. Both products own their live connections. Two Rust implementations can agree on the same mistake, so compare them to stock Java.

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

The [shared MMT test guide](https://github.com/Noisemaker111/minecraft-modding-tools/blob/main/bench/oracle/README.md) describes the comparison commands. Run `bun tools/mmt-oracle.ts check` for one Java reference replayed by both products.

A version claim covers only the tested combination and action. Keep receipts with exact inputs and a failing control. A loader reaching discovery, a jar census and a headless login each answer different questions. None measures playable frame time.

## When to optimize

Measure development tools now against identical inputs and outputs. Defer gameplay tuning until compatibility, ordinary installation, persistence and rollback work. Compare equivalent workloads and saves.
