# What lags real ATM10 servers

Our benchmark is a fresh world with bots and summoned mobs. Real servers lag from what players build. Jon (2026-12-14): "the more you would extend pipes, the laggier it would get", and right-clicking or placing a block could stall the whole server. This file collects the evidence from live servers (research on 2026-12-14; spark links expire after about 60 days, so most older ATM10 links were already dead). It drives the "lived-in base" scenario.

## Ranked sources

1. **AE2 storage, import or IO buses pointed at a big non-AE storage block.**
   - Functional Storage controller, ATM10 (Functional Storage #566, Dec 2026): about 1,700 drawers spent 32-50% of the tick in `ArrayList.contains` on every slot access, which is O(n²). An item that fits nowhere made one tick take over 180 s, and the watchdog crashed the server. A cached check brought it to 1%.
   - Armory cabinets: ATM-10 #4051 (ATM10 5.5) ran 796 ticks behind with nobody online. `spark.lucko.me/YlFIqYbCQx` (ATM11, same mods, 2 players, TPS 10.9): an IO port inserting through a storage bus took 91% of the server thread in `ArmoryCabinetInventoryHandler.isCertifiedResource`.
   - Sophisticated Storage controller: `spark.lucko.me/QP8vGyBX7x` (1.21.1, not ATM; TPS 6.2): 77-80% of the thread went to a controller rebuild that calls `setChanged()` once per linked storage (SophisticatedCore #533).
   - A 60-player ATM10 server reports AE2 at 36% of the server thread (reddit 1yh311f, no link). In an AE2 lab grid, 225 storage buses plus 675 export buses and interfaces waiting on a missing item cost 100 ms+ per grid tick (AE2 #9070/#9071).
2. **Pipez into large or full inventories.**
   - An ATM10 server with very bad `/neoforge tps` traced it to Pipez emptying Sophisticated Storage (reddit 1yfbysl, Dec 2026).
   - Older numbers: about 700 µs per tick per pipe in ATM7 (Pipez #139), and TPS 20 → 11 when filtering a full chest (#121).
3. **Entities.**
   - `spark.lucko.me/dDHdrxbB37` (ATM10, Oct 2026, 1 player, 651 entities, about 9,300 chunks, MSPT median 17.5, max 1,220): entity ticking took 45.5% of the server thread and block entities only 3.5%.
   - About 4,000 entities gave 11 TPS (reddit 1u0qhed). ATM10 8.7 drops Apotheosis affixed items by the thousand (ATM-10 #4586).
4. **Create funnel behind an Inventory Access Port** rescans every slot on every try: 47.6% of the thread with under 10 ports (`spark.lucko.me/OKYlL8CfB7`, Create 6.0.10, not ATM).
5. **Structure-checking multiblocks** (Hephaestus forge, runic altars) cost 200-400 µs per tick each while idle. Time wands and soul surges multiply that (ATM-10 #2155).
6. **Smaller sources:** Modular Bees centrifuge (#4161), the IE fermenter (#2207), and Mekanism cables under time acceleration (no numbers).

## Why longer pipes lag more

- **Pipez** (from its source):
  - Placing, breaking or wrenching a pipe, or any neighbour change that alters a connection, runs `markPipesDirty`. That walks the whole network with `ArrayList`/`LinkedList.contains`, which is O(N²), and clears every pipe's cache.
  - Each extracting pipe then walks the network again, with a capability lookup per connection. The total is about extractors × N².
  - Each tick, every extractor also checks every destination slot by slot.
  - Measured: about 200 ms per pipe placed once a network passes 2,000 pipes (Pipez #302, 1.20.1).
- **Mekanism logistical transporters:** idle stacks re-pathfind every tick, and each pathfind scans every stack in transit, so the cost grows with the square of the backlog. The analysis is of 1.12 code (#8602), and ATM9 shows the same symptom (#7983).

## Single actions that stall the server

- Placing, breaking or configuring a Pipez pipe (the network rebuild above).
- An AE2 terminal shift-click bulk craft with a storage bus on a Sophisticated controller: a 30 s freeze (ATM11 #154).
- Opening a crafting grid next to Integrated Dynamics batteries: infinite recursion, watchdog crash (ATM-10 #3846).
- Capturing a dragon in an Ars containment jar (ATM-10 #4575), 9×9 mining with Mystical Agriculture (#519), a 7×7 pick under the Relics loot modifier (#1862), and taking damage with Steadfast Spikes (#1676).

## Reading for MC Hyper

The worst cases are mod code with quadratic loops: `contains` on lists, rescanning every slot, and rebuilding a whole network on every change. A drop-in that never names a mod cannot rewrite a mod's algorithm. It can only:
- make the calls those loops hammer cheaper (capability lookups, `setChanged`, `ItemStack` comparisons, inventory slot access),
- spread work across a tick budget,
- point a server owner at the block that costs the time (a per-block-entity cost report).

The fresh-world profile can't find these, so the next scenario builds them.

## Proposed lived-in base (built with commands on a fresh ATM10 world, sized in steps)

- **A. Pipez:** item networks of 500 / 2,000 / 4,000 pipes, 100-200 extracting sides on full chests, ultimate upgrades and filters, feeding mostly full chests. The scripted action places and removes one pipe every 10 s, and every tick is timed.
- **B. Functional Storage:** a controller with 200 / 800 / 1,700 drawers, an AE2 storage bus on it, and an import bus pushing an item that fits nowhere.
- **C. AE2:** 225 storage buses on barrels, plus 675 export buses and interfaces asking for a missing item.
- **D. Sophisticated Storage:** a controller with 50+ linked chests and a hopper upgrade.
- **E. Entities:** 650-1,000 mixed (bee hives, villagers, mobs) plus 2,500 item entities.
- **F. Mekanism:** about 30 transporters fed by a sorter from a full chest into slow sinks.
- **G. Multiblocks:** 10 idle Hephaestus forges or runic altars, some under time wands.

## Not verified

- Twelve expired spark links (listed in the research hand-back).
- The profiles behind Functional Storage #566 and the 36% AE2 figure were never posted.
- Mekanism cable and EnderIO conduit costs on ATM10 are anecdotes only.
- The Pipez code was read from a later-MC commit.
