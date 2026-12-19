// Systematic stock inventory. Keep generated Mojang data in the disposable run.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import { porterSources } from "../../modding-accelerator/bench/run-tests.ts";

const root = resolve(import.meta.dir, "..");
const mmt = resolve(root, "../modding-accelerator");
const game = join(homedir(), ".mmt/game/1.21.1");
mkdirSync(join(root, ".runs"), { recursive: true });
const run = mkdtempSync(join(root, ".runs/api-"));
console.log("Evidence", run);
const pins = {
  "client.jar": "30c73b1c5da787909b2f73340419fdf13b9def88",
  "server.jar": "59353fb40c36d304f2035d51e7d6e6baa98dc05c",
  "client_mappings.txt": "2244b6f072256667bcd9a73df124d6c58de77992",
  "server_mappings.txt": "03f8985492bda0afc0898465341eb0acef35f570",
};
async function digest(file: string, alg = "sha256") {
  return createHash(alg).update(await Bun.file(file).bytes()).digest("hex");
}
function execute(cwd: string, ...cmd: string[]) {
  console.log("Comparing", cmd[0], cmd[0] === "cargo" ? cmd.slice(1, 9).join(" ") : cmd[1]);
  const p = Bun.spawnSync(cmd, {cwd, env: {...process.env}, stdout: "pipe", stderr: "pipe", timeout: 300_000});
  if (!p.success) throw Error(p.stderr.toString() + p.stdout.toString());
  return p.stdout.toString().trim();
}
for (const [file, sha] of Object.entries(pins)) assert.equal(await digest(join(game, file), "sha1"), sha, file);
execute(run, "jar", "xf", join(game, "server.jar"), "META-INF/versions", "META-INF/libraries",
  "META-INF/versions.list", "META-INF/libraries.list");
async function bundled(kind: string) {
  const lines = (await Bun.file(join(run, "META-INF", kind + ".list")).text()).trim().split(/\r?\n/);
  return Promise.all(lines.map(async line => {
    const [sha, , relative] = line.split("\t");
    const file = join(run, "META-INF", kind, relative);
    assert.equal(await digest(file), sha);
    return file;
  }));
}
const versions = await bundled("versions");
assert.equal(versions.length, 1);
const libs = await bundled("libraries");
const classes = join(run, "classes");
const asm = join(mmt, "tools/perf/lib/*");
execute(mmt, "javac", "-J-XX:TieredStopAtLevel=1", "-cp", asm, "-d", classes, ...porterSources());
const packet = "net/minecraft/network/protocol/game/";
const buffer = "(Lnet/minecraft/network/RegistryFriendlyByteBuf;)V";
const bindings = new Map<string,string>();
for (const [name, rust] of [["ClientboundContainerSetSlotPacket","ContainerSetSlotS2C"],["ServerboundContainerClickPacket","ClickContainerC2S"],["ClientboundContainerSetContentPacket","ContainerSetContentS2C"]]) {
  bindings.set(packet + name + ".write:" + buffer, rust + "::encode");
  bindings.set(packet + name + ".<init>:" + buffer, rust + "::decode");
}
const stack = "Lnet/minecraft/world/item/ItemStack;";
const insert = "net/minecraft/world/inventory/Slot.safeInsert:(" + stack + "I)" + stack;
bindings.set(insert, "mchyper_server::vanilla_session::apply_stack_click (same-item insertion only)");
bindings.set("net/minecraft/world/inventory/Slot.safeTake:(IILnet/minecraft/world/entity/player/Player;)" + stack,
  "mchyper_server::vanilla_session::apply_stack_click (plain slot pickup)");
bindings.set("net/minecraft/world/inventory/CraftingMenu.quickMoveStack:(Lnet/minecraft/world/entity/player/Player;I)" + stack,
  "mchyper_server::vanilla_session::menu::Menu::table_quick_move (slots 1..45, two plain items)");
const crafting = "net/minecraft/world/item/crafting/";
bindings.set(crafting + "Recipe.getRemainingItems:(L" + crafting + "RecipeInput;)Lnet/minecraft/core/NonNullList;",
  "mchyper_server::vanilla_session::menu::Menu::take_result (default single ingredient)");
const input = "L" + crafting + "CraftingInput;";
const matcher = "mchyper_server::vanilla_session::menu::Menu::result (two synthetic recipes)";
bindings.set(crafting + "ShapedRecipePattern.matches:(" + input + ")Z", matcher);
bindings.set(crafting + "ShapelessRecipe.matches:(" + input + "Lnet/minecraft/world/level/Level;)Z", matcher);
const inventory: Record<string,unknown> = {};
for (const side of ["client", "server"]) {
  const folder = join(run, side);
  execute(run, "java", "-cp", [classes, asm].join(delimiter), "GameSurface",
    side === "client" ? join(game, "client.jar") : versions[0], join(game, side + "_mappings.txt"), folder);
  const table = join(folder, "declarations.tsv");
  const rows = (await Bun.file(table).text()).trimEnd().split("\n");
  const counts: Record<string,number> = {};
  const methods = new Set<string>();
  for (const row of rows) {
    const [kind, owner, name, desc] = row.split("\t");
    counts[kind] = (counts[kind] ?? 0) + 1;
    if (kind === "method") methods.add(owner + "." + name + ":" + desc);
  }
  for (const key of bindings.keys()) assert.ok(methods.has(key), "missing stock method " + key);
  const unassigned = [...methods].filter(id => !bindings.has(id)).sort();
  await Bun.write(join(folder, "unassigned.txt"), unassigned.join("\n") + "\n");
  // Index packet handlers independently of whether a matching Rust function exists.
  // Keep the implementation's direct dependencies, not just the listener interface.
  const handlers = new Map<string, Set<string>>();
  for (const method of methods) {
    if (/\.\w+:\(Lnet\/minecraft\/network\/protocol\/[^;]+Packet;\)V$/.test(method))
      handlers.set(method, new Set());
  }
  const references = join(folder, "references.tsv");
  const lines = (await Bun.file(references).text()).split("\n");
  assert.ok(lines.some(line => line.startsWith("net/minecraft/world/inventory/AbstractContainerMenu.doClick:")
    && line.endsWith("\t" + insert)), "stock menu insertion path changed");
  for (const line of lines) {
    const tab = line.indexOf("\t");
    const dependencies = handlers.get(line.slice(0, tab));
    if (dependencies) dependencies.add(line.slice(tab + 1));
  }
  await Bun.write(join(folder, "handlers.json"), JSON.stringify(Object.fromEntries(
    [...handlers].map(([method, dependencies]) => [method, [...dependencies].sort()])
  ), null, 2));
  inventory[side] = {counts, unassigned: unassigned.length, declarations: await digest(table),
    references: await digest(references), packetMethods: handlers.size};
  console.log(side, counts, "without a direct test binding", unassigned.length);
}
const report = {pins, inventory, bindings: Object.fromEntries(bindings), scope: "plain stacks only, not full method equivalence"};
await Bun.write(join(run, "surface.json"), JSON.stringify(report, null, 2));
const oracle = join(root, "tools/parity/StockInventory.java");
for (const side of ["client", "server"]) {
  const jar = side === "client" ? join(game, "client.jar") : versions[0];
  const cp = [jar, ...libs].join(delimiter);
  execute(run, "java", "-cp", cp, oracle, join(run, side, "declarations.tsv"), side + ".tsv",
    side + ".transfers", side + ".grids", side + ".remainders", side + ".quick");
}
const remainders = join(run, "server.remainders");
const remainderHash = await digest(remainders);
assert.equal(await digest(join(run, "client.remainders")), remainderHash);
const quick = join(run, "server.quick");
const quickHash = await digest(quick);
assert.equal(await digest(join(run, "client.quick")), quickHash);
process.env.MCHYPER_QUICK = quick;
const quickReplay = execute(root, "cargo", "test", "--locked", "-q", "-p", "mchyper-server",
  "--lib", "stock_table_quick_moves", "--", "--ignored");
assert.match(quickReplay, /1 passed/);
console.log("1,350 crafting table quick moves matched stock");
const grids = join(run, "server.grids");
const gridHash = await digest(grids);
assert.equal(await digest(join(run, "client.grids")), gridHash);
process.env.MCHYPER_GRIDS = grids;
const gridReplay = execute(root, "cargo", "test", "--locked", "-q", "-p", "mchyper-server",
  "--lib", "stock_recipe_grids", "--", "--ignored");
assert.match(gridReplay, /1 passed/);
console.log("19,764 grids matched stock for both shaped and shapeless recipes");
const transfers = join(run, "server.transfers");
execute(run, "java", "-DbundlerMainClass=net.minecraft.data.Main", "-jar", join(game, "server.jar"), "--reports");
process.env.MCHYPER_REMAINDERS = remainders;
const residueReplay = execute(root, "cargo", "test", "--locked", "-q", "-p", "mchyper-server",
  "--lib", "stock_remainders", "--", "--ignored");
assert.match(residueReplay, /1 passed/);
console.log("Default crafting remainders matched for 1,332 non-air items");
const transferHash = await digest(transfers);
assert.equal(await digest(join(run, "client.transfers")), transferHash);
const cases = (await Bun.file(transfers).text()).trim().split(/\r?\n/);
assert.equal(new Set(cases.map(row => row.split(" ")[0])).size, 1332);
assert.equal(new Set(cases.map(row => row.split(" ", 5).join(" "))).size, cases.length);
process.env.MCHYPER_TRANSFERS = transfers;
const replay = execute(root, "cargo", "test", "--locked", "-q", "-p", "mchyper-server",
  "--lib", "stock_slot_transfers", "--", "--ignored");
assert.match(replay, /1 passed/);
console.log(cases.length, "stock slot and cursor transfers matched");
const stock = join(run, "server.tsv");
const hash = await digest(stock);
assert.equal(await digest(join(run, "client.tsv")), hash, "stock client and server codecs differ");
const vectors = (await Bun.file(stock).text()).trim().split(/\r?\n/);
const distinct = new Set(vectors.map(row => row.split(" ", 4).join(" ")));
assert.equal(vectors.length, distinct.size, "duplicate stock vectors");
for (let id = 1; id <= 1332; id++) {
  for (const window of [-2, -1, 0, 1]) assert.ok(distinct.has(`slot ${window} ${window === -1 ? -1 : 36} ${id}`));
  for (const window of [0, 1]) assert.ok(distinct.has(`content ${window} 36 ${id}`));
  for (let mode = 0; mode < 7; mode++) assert.ok(distinct.has(`click ${mode} 36 ${id}`));
}
const args = ["cargo", "run", "--locked", "-q", "-p", "mchyper-proto", "--example", "stock_inventory", "--"];
const bad = join(run, "control.tsv");
const wrong = vectors[0].split(" ").slice(0, -1).concat("00").join(" ");
assert.notEqual(wrong, vectors[0]);
await Bun.write(bad, wrong + "\n");
const control = Bun.spawnSync([...args, bad], {cwd: root});
assert.equal(control.success, false);
assert.match(control.stderr.toString(), /first mismatch: slot/);
const result = execute(root, ...args, stock);
console.log(result);
const horizon = execute(resolve(root, "../mc-client-hyper"), "cargo", "run", "--locked", "-q",
  "-p", "horizon-mmt-net", "--example", "stock_inventory", "--", stock);
console.log(horizon);
await Bun.write(join(run, "verified.json"), JSON.stringify({...report, hash, result, horizon,
  quickHash, remainderHash, gridHash, grids: 19764, transferHash, transfers: cases.length, control: "wrong output rejected"}, null, 2));

// Use the receipt above for the independent compiled-call comparison.
// Its scope is separate from the inventory fixtures in verified.json.
for (const side of ["client", "server"]) {
  console.log(execute(root, "bun", "tools/compiled-proof.ts", run, side));
}
