/**
 * The list: everything the 1.21.1 server has, as `ask/AskList.java` read it from the server's own classes and data, and what
 * this repository says it has of it. A claim is only that: the `@derived` note over a function that names the vanilla one, a
 * packet's number, a rule that is read somewhere. What is right is for the answers to say (score.ts).
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync } from "node:zlib";

export const ROOT = join(import.meta.dir, "../..");
export type Thing = { kind: string; name: string; where: string };
export const things = (): Thing[] => gunzipSync(readFileSync(join(import.meta.dir, "recorded/list.tsv.gz"))).toString().trimEnd().split("\n")
  .map((l) => { const [kind, name, where] = l.split("\t"); return { kind: kind!, name: name!, where: where! }; });

function parseSpaceListConst(src: string, constName: string): Set<string> {
  const m = new RegExp(`const\\s+${constName}\\s*:\\s*str\\s*=\\s*"([^"]+)"`).exec(src);
  return new Set(m ? m[1]!.split(/\s+/).filter(Boolean) : []);
}

/** Whether our sources say they do a thing. */
export function claims(): (t: Thing) => boolean {
  const text = new Map<string, string>();
  for (const dir of ["blood-server/mc-proto", "blood-server/mc-world", "blood-server/mc-tick", "blood-worldgen"])
    for (const f of new Bun.Glob("**/*.blood").scanSync(join(ROOT, dir))) if (!f.endsWith("_tests.blood")) text.set(`${dir}/${f}`, readFileSync(join(ROOT, dir, f), "utf8"));
  const derived = new Set<string>(), classes = new Set<string>(), playPackets = new Set<string>(), phasePackets = new Set<string>();
  const ruleReads = new Set<string>(), ordered = new Set<string>(), entityConsts = new Set<string>();
  let hand = "";
  for (const [f, t] of text) {
    for (const m of t.matchAll(/@derived (net\/minecraft\/[\w/$.<>]+)/g)) { derived.add(m[1]!); classes.add(m[1]!.split(".")[0]!.split("$")[0]!); }
    for (const m of t.matchAll(/const ([CS])2[SC]_(\w+): i32 = 0x([0-9a-fA-F]+)/g)) {
      const dir = m[1] === "C" ? "to-server" : "to-client";
      const id = parseInt(m[3]!, 16);
      const upper = m[2]!;
      const phaseMatch = /^(CONFIG|CONFIGURATION|LOGIN|STATUS|HANDSHAKE)_/.exec(upper);
      if (phaseMatch) {
        const phase = phaseMatch[1] === "CONFIG" ? "configuration" : phaseMatch[1]!.toLowerCase();
        phasePackets.add(`${phase}/${dir} ${id}`);
      } else {
        playPackets.add(`${dir} ${id}`);
      }
    }
    for (const m of t.matchAll(/\.(?:is_on|number)\("([a-zA-Z_]+)"\)/g)) ruleReads.add(m[1]!);
    for (const m of t.matchAll(/\bMOB_KIND_([A-Z0-9_]+)\b/g)) entityConsts.add(m[1]!.toLowerCase());
    if (f.includes("1211") || t.slice(0, 400).includes("GENERATED")) continue;
    if (/command/.test(f)) {
      for (const m of t.matchAll(/"([a-z][a-z0-9_-]*)"/g)) ordered.add(m[1]!);
    }
    if (!f.endsWith("game_rules.blood")) hand += t;
  }

  // Grounded registry tables from real generated/protocol files (never unconditional `true` or arbitrary quoted words).
  const itemNames = parseSpaceListConst(text.get("blood-server/mc-proto/item_ids_1211.blood") ?? "", "ITEM_NAMES_1211");
  const enchantNames = parseSpaceListConst(text.get("blood-server/mc-proto/enchants_1211.blood") ?? "", "ENCHANT_NAMES");
  const ruleNames = parseSpaceListConst(text.get("blood-server/mc-proto/game_rules.blood") ?? "", "RULE_NAMES");
  const attrNames = parseSpaceListConst(text.get("blood-server/mc-proto/attributes.blood") ?? "", "ATTRIBUTE_NAMES");
  const entityKindsMatch = /const\s+ENTITY_KINDS_1211\s*:\s*str\s*=\s*"([^"]+)"/.exec(text.get("blood-server/mc-world/entities_1211.blood") ?? "");
  const entityNames = new Set(entityKindsMatch ? entityKindsMatch[1]!.split("|").map((row) => row.split(" ")[0]!).filter(Boolean) : []);

  const effectSrc = (text.get("blood-server/mc-proto/effects.blood") ?? "") + "\n" + (text.get("blood-server/mc-proto/mob_effects.blood") ?? "");
  const effectNames = new Set([...effectSrc.matchAll(/"(?:minecraft:)?([a-z_]+)"/g)].map((m) => m[1]!));

  const blockNames = new Set<string>();
  const blockSrc = (text.get("blood-worldgen/blocks_1211.blood") ?? "") + "\n" + (text.get("blood-server/mc-proto/names_1211.blood") ?? "");
  for (const m of blockSrc.matchAll(/"(?:minecraft:)?([a-z0-9_]+)"/g)) blockNames.add(m[1]!);

  const recipeSrc = (text.get("blood-server/mc-proto/crafting.blood") ?? "") + "\n" + (text.get("blood-server/mc-proto/recipe_book.blood") ?? "") + "\n" + (text.get("blood-server/mc-proto/special_crafting.blood") ?? "");
  const recipeTypes = new Set([...recipeSrc.matchAll(/"(?:minecraft:)?([a-z0-9_]+)"/g)].map((m) => m[1]!));
  const hasRecipeLoader = derived.has("net/minecraft/world/item/crafting/RecipeManager.apply");
  const hasLootLoader = classes.has("net/minecraft/world/level/storage/loot/LootTable");

  const hasEntity = (name: string) => entityConsts.has(name) || entityNames.has(name);

  return ({ kind, name, where }) => {
    const first = name.split(" ")[0]!;
    if (kind === "packet") {
      const [phase, dir] = name.split("/");
      const id = name.split(" ")[1];
      if (phase === "play") return playPackets.has(`${dir} ${id}`);
      return phasePackets.has(`${phase}/${dir} ${id}`);
    }
    if (kind === "command") return ordered.has(first);
    if (kind === "game-rule") return ruleNames.has(name) && ruleReads.has(name);
    if (kind === "recipe") {
      const recipeType = where.split(" ")[2] ?? "";
      return hasRecipeLoader && (recipeType === "" || recipeTypes.has(recipeType));
    }
    if (kind === "loot-table") return hasLootLoader && derived.has("net/minecraft/world/level/storage/loot/LootTable.getRandomItems");
    if (kind === "block") return blockNames.has(first) || classes.has(where);
    if (kind === "item") return itemNames.has(first);
    if (kind === "brewing") return derived.has(where);
    if (kind === "enchantment" || kind === "enchantment-effect") return enchantNames.has(first);
    if (kind === "effect" || kind === "effect-attribute") return effectNames.has(first);
    if (kind === "goal" || kind === "spawn") return hasEntity(kind === "spawn" ? name.split(" ")[2]! : first) && (kind === "spawn" ? derived.has("net/minecraft/world/level/NaturalSpawner.spawnCategoryForPosition") : derived.has(where) || classes.has(where));
    if (kind === "entity") return hasEntity(first);
    if (kind === "attribute") {
      const attr = (name.split(" ")[1] ?? "").replace(/^(?:generic|player|zombie)\./, "");
      return hasEntity(first) && (attrNames.has(name.split(" ")[1] ?? "") || attrNames.has(attr));
    }
    if (kind.startsWith("entity-")) return hasEntity(first) && derived.has(where);
    if (kind === "block-entity" || kind === "block-entity-tick") return classes.has(where);
    return derived.has(where);
  };
}

if (import.meta.main) {
  const has = claims(), kinds = new Map<string, { all: number; ours: number; missing: string[] }>(), family = process.argv[2];
  for (const t of things()) {
    if (family && t.kind !== family) continue;
    const k = kinds.get(t.kind) ?? { all: 0, ours: 0, missing: [] };
    kinds.set(t.kind, k);
    k.all++;
    if (has(t)) k.ours++; else k.missing.push(`${t.name}  (${t.where})`);
  }
  let all = 0, ours = 0;
  for (const [kind, k] of [...kinds].sort((a, b) => b[1].missing.length - a[1].missing.length)) {
    all += k.all; ours += k.ours;
    console.log(`${kind.padEnd(34)} ${String(k.ours).padStart(5)} of ${String(k.all).padStart(5)} claimed`);
    if (family) for (const m of k.missing) console.log(`  not here: ${m}`);
  }
  console.log(`\n${ours} of ${all} things the server has are claimed by our sources; how many are right is for score.ts to say`);
}
