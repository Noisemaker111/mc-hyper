// Writes ../mc-proto/recipes_1211.blood from stock 1.21.1 only: Mojang's recipe and tag files and
// data reports (kept by blood-refract/gen/stock.ts), and the rules Items.java asks the game's own
// code. The recipe packet it encodes is checked byte for byte against the one a stock server sent.
//   bun recipes.ts <mojang-named 1.21.1 jar>
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { stock } from "../../blood-refract/gen/stock";

const named = process.argv[2];
if (!named) throw new Error("usage: bun recipes.ts <mojang-named 1.21.1 jar>");
const s = await stock("1.21.1");
const json = (path: string) => JSON.parse(readFileSync(path, "utf8"));
const report = (name: string) => json(join(s.reports, name));
const registries = report("registries.json");
const registry = (name: string): Map<string, number> =>
  new Map(Object.entries<any>(registries[`minecraft:${name}`].entries).map(([k, v]) => [k, v.protocol_id]));
const items = registry("item");
const serializers = registry("recipe_serializer");
const itemId = (name: string) => {
  const id = items.get(name);
  if (id === undefined) throw new Error(`unknown item ${name}`);
  return id;
};

const tags = new Map<string, number[]>();
function tag(name: string): number[] {
  let out = tags.get(name);
  if (out) return out;
  out = [];
  for (const v of json(join(s.data, "data/minecraft/tags/item", `${name.replace("minecraft:", "")}.json`)).values as string[]) {
    if (v.startsWith("#")) out.push(...tag(v.slice(1)));
    else out.push(itemId(v));
  }
  tags.set(name, out);
  return out;
}
const ingredient = (v: any): number[] =>
  Array.isArray(v) ? v.flatMap(ingredient) : v.item ? [itemId(v.item)] : tag(v.tag);

// ---- what the code knows -------------------------------------------------------
const libraries = [...new Bun.Glob("libraries/**/*.jar").scanSync({ cwd: s.dir, absolute: true })];
const classpath = [named, ...libraries, join(s.dir, "versions/1.21.1/server-1.21.1.jar")].join(":");
const tagRoot = join(s.data, "data/minecraft/tags/item");
const tagFile = join(s.dir, "item-tags.txt");
writeFileSync(tagFile, [...new Bun.Glob("**/*.json").scanSync({ cwd: tagRoot })].sort()
  .map((f) => `minecraft:${f.replace(/\.json$/, "")}`).map((name) => `${name} ${tag(name).join(" ")}`).join("\n"));
const java = Bun.spawnSync(["java", "-cp", classpath, join(import.meta.dir, "Items.java"), tagFile], { cwd: s.dir });
if (java.exitCode !== 0) throw new Error(`Items.java failed:\n${java.stderr}`);
const facts = new Map<string, number[][]>();
for (const [, what, rest] of java.stdout.toString().matchAll(/(?:^|STDOUT\]: )(fuel|remainder|enchantability|dye|banner|banner_pattern|brew|conductor|lid|wear|repair|potion_mix|container_mix|color|banner_color|shulker|stew) ([\d ]+)$/gm)) {
  if (!facts.has(what)) facts.set(what, []);
  facts.get(what)!.push(rest.split(" ").map(Number));
}
const fact = (what: string) => {
  const rows = facts.get(what);
  if (!rows) throw new Error(`Items.java printed no ${what}`);
  return rows.sort((a, b) => a[0] - b[0]);
};

// ---- recipes and their wire form ----------------------------------------------
const sets: number[][] = [[]];
const setIds = new Map<string, number>([["", 0]]);
const set = (list: number[]) => {
  const key = list.join(",");
  if (!setIds.has(key)) {
    setIds.set(key, sets.length);
    sets.push(list);
  }
  return setIds.get(key)!;
};

const varint = (out: number[], n: number) => {
  let v = n >>> 0;
  while (v > 127) {
    out.push((v & 127) | 128);
    v >>>= 7;
  }
  out.push(v);
};
const str = (out: number[], v: string) => {
  const bytes = Buffer.from(v);
  varint(out, bytes.length);
  out.push(...bytes);
};
const stack = (out: number[], id: number, count: number) => {
  varint(out, count);
  varint(out, id);
  out.push(0, 0); // no component changes
};
const choice = (out: number[], list: number[]) => {
  varint(out, list.length);
  for (const id of list) stack(out, id, 1);
};
const CRAFTING: Record<string, number> = { building: 0, redstone: 1, equipment: 2, misc: 3 };
const COOKING: Record<string, number> = { food: 0, blocks: 1, misc: 2 };
const COOKERS: Record<string, number> = { "minecraft:smelting": 1, "minecraft:blasting": 2, "minecraft:smoking": 3 };

type Craft = { w: number; h: number; out: number; n: number; cells: number[] };
const crafts: Craft[] = [];
const cooks: { kind: number; set: number; out: number; ticks: number }[] = [];
const cuts: { set: number; out: number; n: number; key: string }[] = [];
const smiths: { template: number; base: number; addition: number; out: number }[] = [];
const smithParts: number[][] = [[], [], []];
const unmade: string[] = [];
const wire: number[][] = [];

const recipeDir = join(s.data, "data/minecraft/recipe");
for (const file of readdirSync(recipeDir).sort()) {
  const r = json(join(recipeDir, file));
  const name = `minecraft:${file.replace(/\.json$/, "")}`;
  const serializer = serializers.get(r.type);
  if (serializer === undefined) throw new Error(`${name}: unknown serializer ${r.type}`);
  if (r.result?.components) throw new Error(`${name}: result carries components`);
  const b: number[] = [];
  str(b, name);
  varint(b, serializer);
  const out = r.result ? itemId(r.result.id) : 0;
  const n = r.result?.count ?? 1;
  switch (r.type) {
    case "minecraft:crafting_shaped": {
      str(b, r.group ?? "");
      varint(b, CRAFTING[r.category ?? "misc"]);
      // ShapedRecipePattern drops blank rows and columns around the drawing.
      let rows: string[] = r.pattern;
      while (rows.length && !rows[0].trim()) rows = rows.slice(1);
      while (rows.length && !rows.at(-1)!.trim()) rows = rows.slice(0, -1);
      const first = Math.min(...rows.map((x) => x.length - x.trimStart().length));
      const last = Math.max(...rows.map((x) => x.trimEnd().length));
      rows = rows.map((x) => x.slice(first, last));
      const w = last - first;
      varint(b, w);
      varint(b, rows.length);
      const cells = rows.flatMap((row) => [...row].map((c) => (c === " " ? [] : ingredient(r.key[c]))));
      for (const c of cells) choice(b, c);
      stack(b, out, n);
      b.push(r.show_notification === false ? 0 : 1);
      crafts.push({ w, h: rows.length, out, n, cells: cells.map(set) });
      break;
    }
    case "minecraft:crafting_shapeless": {
      str(b, r.group ?? "");
      varint(b, CRAFTING[r.category ?? "misc"]);
      const cells: number[][] = r.ingredients.map(ingredient);
      varint(b, cells.length);
      for (const c of cells) choice(b, c);
      stack(b, out, n);
      crafts.push({ w: 0, h: cells.length, out, n, cells: cells.map(set) });
      break;
    }
    case "minecraft:smelting":
    case "minecraft:blasting":
    case "minecraft:smoking":
    case "minecraft:campfire_cooking": {
      str(b, r.group ?? "");
      varint(b, COOKING[r.category ?? "misc"]);
      const from = ingredient(r.ingredient);
      choice(b, from);
      stack(b, out, n);
      const xp = Buffer.alloc(4);
      xp.writeFloatBE(r.experience ?? 0);
      b.push(...xp);
      const ticks = r.cookingtime ?? (r.type === "minecraft:smelting" ? 200 : 100);
      varint(b, ticks);
      if (COOKERS[r.type]) cooks.push({ kind: COOKERS[r.type], set: set(from), out, ticks });
      break;
    }
    case "minecraft:stonecutting": {
      str(b, r.group ?? "");
      const from = ingredient(r.ingredient);
      choice(b, from);
      stack(b, out, n);
      // The client lists an input's cuts by the result's translation key, so buttons number alike.
      const path = r.result.id.replace("minecraft:", "");
      const block = report("blocks.json")[r.result.id] ? "block" : "item";
      cuts.push({ set: set(from), out, n, key: `${block}.minecraft.${path}` });
      break;
    }
    case "minecraft:smithing_transform":
    case "minecraft:smithing_trim": {
      const parts = [r.template, r.base, r.addition].map(ingredient);
      parts.forEach((p, i) => {
        choice(b, p);
        smithParts[i].push(...p);
      });
      if (r.result) {
        stack(b, out, n);
        smiths.push({ template: set(parts[0]), base: set(parts[1]), addition: set(parts[2]), out });
      } else unmade.push(name);
      break;
    }
    default:
      // Coded recipes (dyeing, fireworks, map copying, …) carry only their book tab.
      if (!r.type.startsWith("minecraft:crafting_")) throw new Error(`${name}: ${r.type} is not handled`);
      varint(b, CRAFTING[r.category ?? "misc"]);
      unmade.push(name);
  }
  wire.push(b);
}
cuts.sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));

// ---- the check against stock ---------------------------------------------------
if (!s.capture?.recipes) throw new Error("no stock recipe packet captured; delete the 1.21.1 cache capture and rerun");
const stockPacket = Buffer.from(s.capture.recipes, "hex");
const head: number[] = [];
varint(head, wire.length);
const body = Buffer.from([...head, ...wire.flat()]);
const stockBody = stockPacket.subarray(stockPacket.length - body.length);
const missing = wire.filter((b) => stockBody.indexOf(Buffer.from(b)) < 0);
if (stockPacket.length - body.length < 1 || stockPacket.length - body.length > 2 || missing.length) {
  throw new Error(`recipe packet differs from stock: ${body.length} bytes against ${stockPacket.length}, ${missing.length} entries absent, first ${Buffer.from(missing[0] ?? []).toString("latin1").slice(0, 80)}`);
}

// ---- menus by block ------------------------------------------------------------
// Block classes (from the block report) that open a window on a bare click, in MENU_* order.
const MENUS = ["crafting_table", "furnace", "blast_furnace", "smoker", "chest", "trapped_chest", "barrel", "shulker_box", "ender_chest",
  "hopper", "dispenser", "dropper", "brewing_stand", "anvil", "enchanting_table", "stonecutter", "smithing_table", "grindstone",
  "cartography_table", "loom", "beacon", "crafter"];
const TYPES: Record<string, string> = { enchantment_table: "enchanting_table" };
const blocks = Object.values<any>(report("blocks.json"));
const ranges: [number, number, number][] = [];
for (const b of blocks) {
  let type = String(b.definition.type).replace("minecraft:", "");
  type = TYPES[type] ?? type;
  const at = MENUS.indexOf(type);
  if (at >= 0) ranges.push([b.states[0].id, b.states.at(-1).id, at + 1]);
}
for (const m of MENUS) if (!ranges.some((r) => r[2] === MENUS.indexOf(m) + 1)) throw new Error(`no block of class ${m}`);
ranges.sort((a, b) => a[0] - b[0]);
// Chest halves: 0 single, 1 left, 2 right; facing north, south, west, east.
const chests: number[][] = [];
for (const b of blocks) {
  if (!/(^|:)(chest|trapped_chest)$/.test(b.definition.type)) continue;
  for (const st of b.states) {
    chests.push([st.id, ["single", "left", "right"].indexOf(st.properties.type), ["north", "south", "west", "east"].indexOf(st.properties.facing)]);
  }
}
chests.sort((a, b) => a[0] - b[0]);

// ---- emit ----------------------------------------------------------------------
const stacks = [...items].flatMap(([name, id]) => {
  const max = report("items.json")[name]?.components["minecraft:max_stack_size"];
  if (max === undefined) throw new Error(`no stack size for ${name}`);
  return max === 64 ? [] : [[id, max]];
}).sort((a, b) => a[0] - b[0]);

const array = (name: string, type: string, values: number[], source: string) => {
  const rows: string[] = [];
  for (let i = 0; i < values.length; i += 16) rows.push(`    ${values.slice(i, i + 16).map((v) => `${v}${type}`).join(", ")},`);
  return `/// @derived ${source}\npub const ${name}: [${type}; ${values.length}] = [\n${rows.join("\n")}\n]\n\n`;
};
const manager = "net/minecraft/world/item/crafting/RecipeManager.apply";
let at = 0;
const setStart = [0, ...sets.map((x) => (at += x.length))];
let cellAt = 0;
const craftAt = crafts.map((c) => (cellAt += c.cells.length) - c.cells.length);
const itemLists = (name: string, ids: number[], source: string) => array(name, "u16", [...new Set(ids)].sort((a, b) => a - b), source);

let out = `/// GENERATED by ../oracle/recipes.ts from stock 1.21.1 data and code. Do not edit. @generated
///
/// ${crafts.length} crafting, ${cooks.length} cooking, ${cuts.length} stonecutting and ${smiths.length} smithing recipes, the item rules
/// around them, which blocks open which window, and the recipe packet a stock server sends.
/// Not made here (their results need item components): ${unmade.length} coded and trim recipes.
///
/// @derived ${manager}
namespace mc_proto

`;
out += array("SET_START", "u32", setStart, manager) + array("SET_ITEMS", "u16", sets.flat(), manager);
out += array("CRAFT_W", "u8", crafts.map((c) => c.w), manager) + array("CRAFT_H", "u8", crafts.map((c) => c.h), manager);
out += array("CRAFT_OUT", "u16", crafts.map((c) => c.out), manager) + array("CRAFT_N", "u8", crafts.map((c) => c.n), manager);
out += array("CRAFT_AT", "u32", craftAt, manager) + array("CRAFT_CELLS", "u16", crafts.flatMap((c) => c.cells), manager);
out += array("COOK_KIND", "u8", cooks.map((c) => c.kind), manager) + array("COOK_SET", "u16", cooks.map((c) => c.set), manager);
out += array("COOK_OUT", "u16", cooks.map((c) => c.out), manager) + array("COOK_TICKS", "u16", cooks.map((c) => c.ticks), manager);
out += array("CUT_SET", "u16", cuts.map((c) => c.set), manager) + array("CUT_OUT", "u16", cuts.map((c) => c.out), manager);
out += array("CUT_N", "u8", cuts.map((c) => c.n), manager);
for (const [i, part] of ["TEMPLATE", "BASE", "ADDITION"].entries()) {
  const key = (["template", "base", "addition"] as const)[i];
  out += array(`SMITH_${part}`, "u16", smiths.map((c) => c[key]), manager);
  out += itemLists(`SMITH_${part}_ITEMS`, smithParts[i], "net/minecraft/world/inventory/SmithingMenu.createInputSlotDefinitions");
}
out += array("SMITH_OUT", "u16", smiths.map((c) => c.out), manager);
out += array("STACK_ITEM", "u16", stacks.map((x) => x[0]), "net/minecraft/world/item/Item.getDefaultMaxStackSize");
out += array("STACK_MAX", "u8", stacks.map((x) => x[1]), "net/minecraft/world/item/Item.getDefaultMaxStackSize");
const fuel = "net/minecraft/world/level/block/entity/AbstractFurnaceBlockEntity.getFuel";
out += array("FUEL_ITEM", "u16", fact("fuel").map((x) => x[0]), fuel) + array("FUEL_TICKS", "u16", fact("fuel").map((x) => x[1]), fuel);
const rest = "net/minecraft/world/item/Item.getCraftingRemainingItem";
out += array("REMAINDER_ITEM", "u16", fact("remainder").map((x) => x[0]), rest) + array("REMAINDER_LEFT", "u16", fact("remainder").map((x) => x[1]), rest);
const loom = "net/minecraft/world/inventory/LoomMenu.quickMoveStack";
out += itemLists("DYE_ITEMS", fact("dye").map((x) => x[0]), loom) + itemLists("BANNER_ITEMS", fact("banner").map((x) => x[0]), loom);
out += itemLists("BANNER_PATTERN_ITEMS", fact("banner_pattern").map((x) => x[0]), loom);
out += itemLists("DAMAGEABLE_ITEMS", [...items].filter(([name]) => report("items.json")[name].components["minecraft:max_damage"] !== undefined).map((x) => x[1]), "net/minecraft/world/inventory/GrindstoneMenu.mayPlace");
out += itemLists("BREW_INGREDIENT_ITEMS", fact("brew").map((x) => x[0]), "net/minecraft/world/inventory/BrewingStandMenu.quickMoveStack");
out += itemLists("BEACON_PAYMENT_ITEMS", tag("minecraft:beacon_payment_items"), "net/minecraft/world/inventory/BeaconMenu.quickMoveStack");
const conductor = "net/minecraft/world/level/block/ChestBlock.isChestBlockedAt";
out += array("CONDUCTOR_LO", "u16", fact("conductor").map((x) => x[0]), conductor) + array("CONDUCTOR_HI", "u16", fact("conductor").map((x) => x[1]), conductor);
const lid = "net/minecraft/world/level/block/ShulkerBoxBlock.canOpen";
out += array("LID_LO", "u16", fact("lid").map((x) => x[0]), lid) + array("LID_HI", "u16", fact("lid").map((x) => x[1]), lid);
out += array("LID_STOPS", "u8", fact("lid").map((x) => x[2]), lid);
const provider = "net/minecraft/world/level/block/state/BlockBehaviour.getMenuProvider";
MENUS.forEach((m, i) => (out += `/// @derived ${provider}\npub const BLOCK_MENU_${m.toUpperCase()}: u8 = ${i + 1}u8\n`));
out += "\n" + array("MENU_LO", "u16", ranges.map((r) => r[0]), provider) + array("MENU_HI", "u16", ranges.map((r) => r[1]), provider);
out += array("MENU_OF", "u8", ranges.map((r) => r[2]), provider);
const halves = "net/minecraft/world/level/block/ChestBlock.combine";
out += array("CHEST_STATE", "u16", chests.map((c) => c[0]), halves) + array("CHEST_HALF", "u8", chests.map((c) => c[1]), halves);
out += array("CHEST_FACING", "u8", chests.map((c) => c[2]), halves);
const hex = body.toString("hex").match(/.{1,30000}/g)!;
out += hex.map((h, i) => `priv const RECIPE_PACKET_${i}: str = "${h}"\n`).join("\n");
out += `
/// The body of \`ClientboundUpdateRecipesPacket\` (${wire.length} recipes), in hex.
///
/// @derived net/minecraft/network/protocol/game/ClientboundUpdateRecipesPacket.write
pub fn recipe_packet_hex_1211() -> Vec<str> {
    [${hex.map((_, i) => `RECIPE_PACKET_${i}.clone()`).join(", ")}]
}
`;
writeFileSync(join(import.meta.dir, "../mc-proto/recipes_1211.blood"), out);
console.log(`recipes_1211.blood: ${wire.length} recipes match the stock packet; ${unmade.length} need components; ${out.split("\n").length} lines`);

// ---- enchantments (../mc-proto/enchants_1211.blood) ------------------------------
// Ids are the registry's order as the server syncs it: by name.
const enchantDir = join(s.data, "data/minecraft/enchantment");
const enchantNames = readdirSync(enchantDir).sort().map((f) => f.replace(/\.json$/, ""));
if (enchantNames.length > 64) throw new Error("enchantment masks hold 64");
const enchants = enchantNames.map((n) => json(join(enchantDir, `${n}.json`)));
const enchantTag = (name: string): number[] =>
  (json(join(s.data, "data/minecraft/tags/enchantment", `${name.replace(/^#?minecraft:/, "")}.json`)).values as string[]).flatMap((v) => {
    if (v.startsWith("#")) return enchantTag(v);
    const id = enchantNames.indexOf(v.replace("minecraft:", ""));
    if (id < 0) throw new Error(`unknown enchantment ${v}`);
    return [id];
  });
const itemSet = (v: any): number[] =>
  v === undefined ? [] : typeof v === "string" ? (v.startsWith("#") ? tag(v.slice(1)) : [itemId(v)]) : v.flatMap(itemSet);
const bit = (ids: number[]) => ids.reduce((m, id) => m | (1n << BigInt(id)), 0n);
const supported = new Map<number, number[]>(), primary = new Map<number, number[]>();
enchants.forEach((e, id) => {
  const main = e.primary_items === undefined ? e.supported_items : e.primary_items;
  const takes = new Set(itemSet(e.supported_items));
  for (const item of takes) (supported.get(item) ?? supported.set(item, []).get(item)!).push(id);
  for (const item of itemSet(main)) if (takes.has(item)) (primary.get(item) ?? primary.set(item, []).get(item)!).push(id);
});
const values = new Map(fact("enchantability").map((x) => [x[0], x[1]]));
const rows = [...new Set([...supported.keys(), ...values.keys()])].sort((a, b) => a - b);
const exclusive = enchants.map((e) => {
  if (e.exclusive_set === undefined) return [];
  if (typeof e.exclusive_set === "string" && e.exclusive_set.startsWith("#")) return enchantTag(e.exclusive_set);
  return [e.exclusive_set].flat().map((v: string) => enchantNames.indexOf(v.replace("minecraft:", "")));
});
const curses = enchantTag("curse");
const big = (name: string, list: bigint[], source: string) =>
  `/// @derived ${source}\npub const ${name}: [u64; ${list.length}] = [\n${list.map((v) => `    ${v}u64,`).join("\n")}\n]\n\n`;
const kind = "net/minecraft/world/item/enchantment/Enchantment";
const nums = (name: string, get: (e: any) => number) => array(name, "u16", enchants.map(get), `${kind}.definition`);
let ench = `/// GENERATED by ../oracle/recipes.ts from stock 1.21.1 data and code. Do not edit. @generated
///
/// The ${enchantNames.length} enchantments, which items take them and how enchantable each item is.
///
/// @derived ${kind}.definition
namespace mc_proto

`;
ench += `/// @derived ${kind}.getFullname\npub const ENCHANT_NAMES: str = "${enchantNames.join(" ")}"\n\n`;
ench += nums("ENCH_WEIGHT", (e) => e.weight) + nums("ENCH_ANVIL_COST", (e) => e.anvil_cost) + nums("ENCH_MAX_LEVEL", (e) => e.max_level);
ench += nums("ENCH_MIN_BASE", (e) => e.min_cost.base) + nums("ENCH_MIN_PER", (e) => e.min_cost.per_level_above_first);
ench += nums("ENCH_MAX_BASE", (e) => e.max_cost.base) + nums("ENCH_MAX_PER", (e) => e.max_cost.per_level_above_first);
ench += big("ENCH_EXCLUSIVE", exclusive.map(bit), `${kind}.areCompatible`);
ench += big("ENCH_CURSES", [bit(curses)], "net/minecraft/world/inventory/GrindstoneMenu.removeNonCursesFrom");
ench += array("ENCH_TABLE", "u8", enchantTag("in_enchanting_table"), "net/minecraft/world/inventory/EnchantmentMenu.getEnchantmentList");
ench += array("ENCH_ITEM", "u16", rows, `${kind}.isSupportedItem`);
ench += big("ENCH_SUPPORTED", rows.map((i) => bit(supported.get(i) ?? [])), `${kind}.isSupportedItem`);
ench += big("ENCH_PRIMARY", rows.map((i) => bit(primary.get(i) ?? [])), `${kind}.isPrimaryItem`);
ench += array("ENCH_VALUE", "u8", rows.map((i) => values.get(i) ?? 0), "net/minecraft/world/item/Item.getEnchantmentValue");
writeFileSync(join(import.meta.dir, "../mc-proto/enchants_1211.blood"), ench.trimEnd() + "\n");
console.log(`enchants_1211.blood: ${enchantNames.length} enchantments over ${rows.length} items`);

// ---- durability, repair and brewing (items_1211.blood) ---------------------------
const wearRows = fact("wear");
const repairs = fact("repair").sort((a, b) => a[0] - b[0] || a[1] - b[1]);
const mixRows = (what: string) => (facts.get(what) ?? []).slice();
const potionMixes = mixRows("potion_mix"), containerMixes = mixRows("container_mix");
if (!potionMixes.length || !containerMixes.length) throw new Error("Items.java printed no brewing mixes");
const potions = [...registry("potion")].sort((a, b) => a[1] - b[1]).map(([name]) => name.replace("minecraft:", ""));
const components = registry("data_component_type");
const anvilMenu = "net/minecraft/world/inventory/AnvilMenu.createResult";
const hurt = "net/minecraft/world/item/ItemStack.hurtAndBreak";
const brewing = "net/minecraft/world/item/alchemy/PotionBrewing.addVanillaMixes";
let made = `/// GENERATED by ../oracle/recipes.ts from stock 1.21.1 data and code. Do not edit. @generated
///
/// What wears and what mends it, the brewing mixes, the potions by registry id and the ids of the
/// item components a stack carries.
///
/// @derived ${hurt}
namespace mc_proto

`;
made += array("WEAR_ITEM", "u16", wearRows.map((x) => x[0]), hurt) + array("WEAR_MAX", "u16", wearRows.map((x) => x[1]), hurt);
made += array("WEAR_MINE", "u8", wearRows.map((x) => x[2]), "net/minecraft/world/item/Item.mineBlock");
made += array("WEAR_ATTACK", "u8", wearRows.map((x) => x[3]), "net/minecraft/world/item/Item.postHurtEnemy");
made += array("WEAR_SPEED", "u8", wearRows.map((x) => x[4]), "net/minecraft/world/item/Item.BASE_ATTACK_SPEED_ID");
made += array("REPAIR_ITEM", "u16", repairs.map((x) => x[0]), anvilMenu) + array("REPAIR_WITH", "u16", repairs.map((x) => x[1]), anvilMenu);
for (const [name, mixes] of [["POTION", potionMixes], ["CONTAINER", containerMixes]] as const) {
  made += array(`${name}_MIX_FROM`, "u16", mixes.map((x) => x[0]), brewing) + array(`${name}_MIX_WITH`, "u16", mixes.map((x) => x[1]), brewing);
  made += array(`${name}_MIX_TO`, "u16", mixes.map((x) => x[2]), brewing);
}
made += `/// @derived ${brewing}\npub const POTION_NAMES: str = "${potions.join(" ")}"\n\n`;
for (const name of ["damage", "repair_cost", "potion_contents", "charged_projectiles"]) {
  const id = components.get(`minecraft:${name}`);
  if (id === undefined) throw new Error(`no data component ${name}`);
  made += `/// @derived net/minecraft/core/component/DataComponents.register\npub const COMPONENT_${name.toUpperCase()}: i32 = ${id}\n`;
}

// Coded crafting recipes and the loom.
const special = "net/minecraft/world/item/crafting/CustomRecipe.assemble";
const column = (name: string, type: string, what: string, i: number) => array(name, type, fact(what).map((x) => x[i]), special);
made += column("COLOR_ITEM", "u16", "color", 0) + column("COLOR_ID", "u8", "color", 1) + column("COLOR_RGB", "u32", "color", 2) + column("COLOR_FIREWORK", "u32", "color", 3);
made += column("BANNER_COLOR_ITEM", "u16", "banner_color", 0) + column("BANNER_COLOR_ID", "u8", "banner_color", 1);
made += column("SHULKER_ITEM", "u16", "shulker", 0) + column("SHULKER_COLOR", "u8", "shulker", 1);
made += column("STEW_ITEM", "u16", "stew", 0) + column("STEW_EFFECT", "u16", "stew", 1) + column("STEW_TICKS", "u16", "stew", 2);
made += array("DYEABLE_ITEMS", "u16", tag("minecraft:dyeable"), special);
const words = (name: string, list: string[], source: string) => `/// @derived ${source}\npub const ${name}: str = "${list.join(" ")}"\n\n`;
const bare = (name: string) => name.replace("minecraft:", "");
made += words("EFFECT_NAMES", [...registry("mob_effect")].sort((a, b) => a[1] - b[1]).map(([name]) => bare(name)), special);
// Banner patterns are a datapack registry: numbered in the order the server syncs them.
const patterns: string[] = s.capture.registries["minecraft:banner_pattern"].entries.map((e: any) => bare(e.key));
if (patterns.length > 63) throw new Error("banner layers hold 63 patterns");
const loomMenu = "net/minecraft/world/inventory/LoomMenu.getSelectablePatterns";
const patternTag = (file: string): number[] => json(join(s.data, "data/minecraft/tags/banner_pattern", file)).values.map((v: string) => {
  const at = patterns.indexOf(bare(v));
  if (at < 0) throw new Error(`unknown banner pattern ${v}`);
  return at;
});
made += words("PATTERN_NAMES", patterns, loomMenu) + array("PATTERNS_FREE", "u8", patternTag("no_item_required.json"), loomMenu);
const patternItems = [...items].filter(([name]) => name.endsWith("_banner_pattern"))
  .flatMap(([name, id]) => patternTag(`pattern_item/${bare(name).replace("_banner_pattern", "")}.json`).map((p) => [id, p]));
made += array("PATTERN_ITEM", "u16", patternItems.map((x) => x[0]), loomMenu) + array("PATTERN_OF", "u8", patternItems.map((x) => x[1]), loomMenu);
for (const name of ["dyed_color", "map_id", "banner_patterns", "base_color", "suspicious_stew_effects", "fireworks", "firework_explosion", "pot_decorations"]) {
  const id = components.get(`minecraft:${name}`);
  if (id === undefined) throw new Error(`no data component ${name}`);
  made += `/// @derived net/minecraft/core/component/DataComponents.register\npub const COMPONENT_${name.toUpperCase()}: i32 = ${id}\n`;
}
// Armour trims: both registries are data-pack ones, numbered in the order the server syncs them.
const trim = "net/minecraft/world/item/crafting/SmithingTrimRecipe.assemble";
const trims = (kind: "material" | "pattern", part: string) => {
  const names: string[] = s.capture!.registries[`minecraft:trim_${kind}`].entries.map((e: any) => bare(e.key));
  made += words(`TRIM_${kind.toUpperCase()}_NAMES`, names, trim);
  made += array(`TRIM_${kind.toUpperCase()}_ITEM`, "u16", names.map((n) => itemId(json(join(s.data, `data/minecraft/trim_${kind}/${n}.json`))[part])), trim);
};
trims("material", "ingredient");
trims("pattern", "template_item");
made += itemLists("TRIMMABLE_ITEMS", tag("minecraft:trimmable_armor"), trim);
for (const name of ["map_post_processing"]) {
  made += `/// @derived net/minecraft/core/component/DataComponents.register\npub const COMPONENT_${name.toUpperCase()}: i32 = ${components.get(`minecraft:${name}`)}\n`;
}
made += `/// @derived net/minecraft/core/component/DataComponents.register\npub const COMPONENT_TRIM: i32 = ${components.get("minecraft:trim")}\n`;
writeFileSync(join(import.meta.dir, "../mc-proto/items_1211.blood"), made);
console.log(`items_1211.blood: ${wearRows.length} items that wear, ${potionMixes.length} potion and ${containerMixes.length} container mixes`);
