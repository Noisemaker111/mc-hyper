# Refract phase 4 handoff (2026-12-24)

Twelve client versions join the one server port: 1.8.9, 1.12.2, 1.16.5, 1.18.2, 1.19.4, 1.20.1,
1.20.2, 1.20.4, 1.20.6, 1.21.1, 1.21.3 and 1.21.4. This is not every release in that range: 1.9–1.12.1,
1.13–1.16.4, 1.17.x, 1.18–1.18.1, 1.19–1.19.3, 1.20, 1.20.3, 1.20.5, 1.21, 1.21.2 and 1.21.5+ cannot
join. No graphical client was run; every client below is a headless protocol bot.

Landed on `hyper-v1`: `19171ccec` (generated tables), `cde4d8efa` (1.8.9, 1.16.5, pre-1.20.2 tags),
`c3e3054e6` (block support and right-clicks), `97f636ec1` (1.21.3/1.21.4 recipe book).

## Twelve clients against the server (`blood-refract/e2e/mchyper.cjs`, build of `97f636ec1`)

Per client: 897 block items placed with 0 wrong cells, 1,332 item stacks, 1,060 blocks in a live
chunk (98,304 cells; 65,536 on clients before 1.18), 11 vanilla crafts with 0 mismatches.

| Client | 1.8.9 | 1.12.2 | 1.16.5 | 1.18.2 | 1.19.4 | 1.20.1, 1.20.2 | 1.20.4 | 1.20.6 | 1.21.x |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Items shown as a named stand-in | 798 | 695 | 358 | 232 | 109 | 78 | 21 | 3 | 0 |

## Entities, sounds, recipes (`e2e/parity.cjs`, standalone adapter in front of a stand-in 1.21.1 server)

All 130 entity types, 1,611 sounds and 1,290 recipes, judged against Mojang's data. The per-version
table is in [blood-refract/README.md](../blood-refract/README.md). No wrong id on any version.
Older clients lack content: 1.8.9 hears nothing for 1,214 sounds and does not see 13 entity types.

## Server rules against stock 1.21.1 (build of `97f636ec1`)

| Check | Result |
| --- | --- |
| `oracle/placement.cjs check` | 109,920 / 109,920 placements |
| `oracle/support.cjs`, 800 scenarios, seed 1 | 59,964 / 60,000 cells (31 scenarios differ) |
| `oracle/connections.cjs`, 1,500 scenarios, seed 7 | 40,486 / 40,500 cells (12 scenarios differ) |
| `oracle/use.cjs check` | 7,824 / 8,314 states; 490 differ, see below |
| `mc-proto/proto_tests.blood`, `refract_tests.blood` | 20/20, 10/10 |

Click differences: 452 are redstone wire where only the power level differs (ours drains an unpowered
wire; the reference runs tick-frozen, so the count moves run to run). 29 oak door and 5 hopper states
are powered states with no power source, likely the same cause. 4 crimson fence gate states are
unexplained.

Support and connection differences seen: pressure plates not triggered by dropped items, candles,
signs and hanging signs (facing, or kept where stock drops them), bell facing, doors, coral drying
timing, redstone ore lighting on click, anvil falling, a stair, farmland and dirt path timing.

`support.cjs` and `connections.cjs` take the bundled server JAR (`~/.mmt/mappings/server-1.21.1.jar`).

## Not done

- Versions listed at the top cannot join.
- Stonecutter, loom and similar menus swallow the click without opening.
- No support rule for sugar cane, chorus, pointed dripstone or scaffolding.
- No recipe packets for 1.8.9 or 1.12.2. MC Hyper itself sends no recipe packets to any version, so
  recipe translation only applies to the standalone adapter.
- Custom datapack registries and tags are not translated.

## Next

1. Run a graphical client on 1.8.9, 1.16.5 and 1.21.4.
2. Open the workstation menus, then the four missing support families.
3. Have MC Hyper send its own recipes and advancements.
