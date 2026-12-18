# MC Hyper

A Rust client and server that let friends keep their Minecraft worlds, launchers and mods across every Java Edition version. MMT owns the knowledge of what changed between versions and loaders. Both runtimes should work without a JVM. Stock Java remains the reference for behavior.

## First shared play session

Start with 1.21.1 and a disposable world because the original server has a recorded join there. Confirm the client can target that protocol before building a pack around it. If the client only boots a different version, capture the missing route as the first failing test.

1. Pin both builds, game version, loader, seed and MMT knowledge fingerprint. Compare one version-sensitive registry entry in both processes. Change the source fixture and require both results to change or reject the mismatch.
2. Join stock from the fork and join our server from stock separately. Record the first packet or registry difference. A matching bug in two Rust implementations can look like success.
3. Join the Rust pair on a desktop, move, craft, place a block, save, restart and reconnect. Compare inventory and block state with stock and retain a screenshot plus the save and packet evidence.
4. Repeat with one mod whose behavior is visible on both sides. Verify its effect disappears when removed. Expand one dimension at a time to another version, loader, then a real pack.

## What counts

A version claim covers only the tested combination and action. Keep receipts with exact inputs and a failing control. A loader reaching discovery, a jar census and a headless login each answer different questions. None measures playable frame time.

The performance ambition is tenfold server speed at equivalent simulation work. Compare the same world, ticks, hardware and mod effects. Track client frame times, memory and startup separately. Preserve mod identities and gameplay when replacing overlapping optimizations.
