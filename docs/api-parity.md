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
Rust must reproduce the resulting slot, cursor and mutation flag. The stock
stack limit is supplied as input, so this does not verify Rust item metadata.

The next boundary is handleContainerClick through AbstractContainerMenu.clicked
and doClick. Capture window zero with one log in hotbar slot 36, pick it up,
place it in grid slot 1, then take the result. Compare cursor, all changed
slots, recipe output and saved inventory after each action. The current server
returns without applying the first click when no separate menu is active.
A successful command craft bypasses this path. Keep the desktop control
separate from function coverage.

Query a recorded path with the evidence directory printed by the runner.

```powershell
bun tools/api-path.ts $run server ServerGamePacketListenerImpl.handleContainerClick 'net/minecraft/world/inventory/Slot.safeInsert:(Lnet/minecraft/world/item/ItemStack;I)Lnet/minecraft/world/item/ItemStack;'
```

A null binding means no direct comparison. Ambiguous names require the full
signature. The query excludes dynamic call sites and field references.
