# Stock API comparison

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
Horizon checks inbound slot translation and clears only. The transfer cases
invoke Slot.safeInsert with ordinary same-item stacks at capacity boundaries.
Rust must reproduce the resulting slot, cursor and mutation flag. The game
methods supply expected limits. Rust looks up each protocol ID in its item
table and reads the limit by name from a separately generated report. A
changed limit must fail validation. The desktop runner stages that report
beside the executable. Without it the legacy default of 64 remains a gap.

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
is stock Java. The protocol probe is Horizon. This covers ordinary pickup
clicks only. Compare the complete stock menu handler next, including quick
move, crafting remainders, special recipes, component-bearing stacks and
stale inventory state. These are outside the two matcher comparisons.

Query a recorded path with the evidence directory printed by the runner.

```powershell
bun tools/api-path.ts $run server ServerGamePacketListenerImpl.handleContainerClick 'net/minecraft/world/inventory/Slot.safeInsert:(Lnet/minecraft/world/item/ItemStack;I)Lnet/minecraft/world/item/ItemStack;'
```

A null binding means no direct comparison. Ambiguous names require the full
signature. The query excludes dynamic call sites and field references.

For independent investigations, append `--plan` and the exact player action.

```powershell
bun tools/api-path.ts $run server ServerGamePacketListenerImpl.handleContainerClick 'net/minecraft/world/inventory/Slot.safeInsert:(Lnet/minecraft/world/item/ItemStack;I)Lnet/minecraft/world/item/ItemStack;' --plan 'Pick up a partial stack with an occupied cursor'
```

This checks the replay receipt, index and jar before returning one candidate
research task per unbound signature on the path. Use the same host as the
evidence directory. Each task includes the obfuscated JVM descriptor and
`javap` arguments. Keep the evidence local. Dispatch only independent tasks
that affect the action, skipping any already claimed. The lead resolves
unknown declarations in `unresolved` and reviews the scope of existing
bindings. A fixture proposal still needs a stock comparison and failing
control before it can count as verified.
