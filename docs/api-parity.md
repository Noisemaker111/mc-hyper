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
