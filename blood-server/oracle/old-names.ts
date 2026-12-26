// Writes ../mc-proto/old_names.blood: what releases before 1.13 called items and mobs, and what 1.21.1 calls them.
// Display names come from each release's own language file in its server jar, data values and their names from
// minecraft-data, and the new names from the game's own upgrader (OldNames.java).
//   bun old-names.ts <dir with server-1.8.9.jar and server-1.12.2.jar> <captured 1.21.1 server dir> <mojang-named 1.21.1 jar>
import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [jars, server, named] = process.argv.slice(2);
const data = createRequire(join(import.meta.dir, "../../blood-refract/e2e/package.json"))("minecraft-data");
const RELEASES = ["1.8.9", "1.12.2"];

const lang = (release: string) => {
  const text = spawnSync("unzip", ["-p", join(jars, `server-${release}.jar`), "assets/minecraft/lang/en_[uU][sS].lang"], { encoding: "utf8", maxBuffer: 1 << 26 }).stdout;
  return new Map(text.split(/\r?\n/).filter((l) => l.includes("=")).map((l) => [l.slice(0, l.indexOf("=")), l.slice(l.indexOf("=") + 1)] as const));
};
const langs = RELEASES.map(lang);
// Many things are both a block and an item, and each list knows something the other lacks.
const items = RELEASES.map((r) => {
  const by = new Map<string, any>(data(r).itemsArray.map((i: any) => [i.name, i]));
  for (const block of data(r).blocksArray) by.set(block.name, { ...by.get(block.name), name: block.name, block, own: by.get(block.name) });
  return by;
});
const mobs = new Set<string>();
for (const [i, r] of RELEASES.entries()) {
  for (const k of langs[i].keys()) if (/^entity\.[A-Z]\w*\.name$/.test(k)) mobs.add(k.split(".")[1]);
  for (const e of data(r).entitiesArray) mobs.add(`minecraft:${e.name}`);
}
// The ids 1.8 gave that its language file has no name for.
for (const e of ["ThrownEgg", "ThrownEnderpearl", "ThrownExpBottle", "ThrownPotion", "EyeOfEnderSignal", "LeashKnot", "EnderCrystal", "SpectralArrow", "ShulkerBullet", "LlamaSpit", "EvocationFangs", "MinecartCommandBlock", "MinecartFurnace", "MinecartRideable", "MinecartSpawner", "MinecartTNT"]) mobs.add(e);

const input = join(tmpdir(), "old-names.txt");
writeFileSync(input, [...new Set(items.flatMap((m) => [...m.keys()]))].map((n) => `item ${n}`).concat([...mobs].map((e) => `entity ${e}`)).join("\n"));
const libraries = [...new Bun.Glob("libraries/**/*.jar").scanSync({ cwd: server, absolute: true })];
const java = spawnSync("java", ["-cp", [named, ...libraries, join(server, "versions/1.21.1/server-1.21.1.jar")].join(":"), join(import.meta.dir, "OldNames.java"), input], { cwd: server, encoding: "utf8", maxBuffer: 1 << 26 });
if (java.status !== 0) throw new Error(`OldNames.java failed:\n${java.stderr.split("\n").filter((l) => !l.startsWith("WARNING")).slice(0, 30).join("\n")}\n${java.stdout.slice(-600)}`);
const modern = new Map<string, string>(), summoned: [string, string][] = [];
for (const line of java.stdout.split("\n")) {
  const w = line.replace(/^.*STDOUT\]: /, "").split(" ");
  if (w[0] === "item") modern.set(`${w[1]} ${w[2]}`, w[3]);
  if (w[0] === "entity") summoned.push([w[1], w[2]]);
  if (w[0] === "failed") console.log(line.slice(0, 200));
}

/** Where the game words a plain one by what it holds or is made of, which no list says: the language file's key. */
const PLAIN_KEY: Record<string, string[]> = {
  sapling: ["tile.sapling.oak.name"], lit_pumpkin: ["tile.litpumpkin.name"], boat: ["item.boat.oak.name"], bed: ["item.bed.white.name"],
  banner: ["item.banner.black.name"], spawn_egg: ["item.monsterPlacer.name"], stained_hardened_clay: ["tile.clayHardenedStained.white.name"],
  silver_glazed_terracotta: ["tile.glazedTerracottaSilver.name"], potion: ["potion.effect.empty", "item.emptyPotion.name"],
  splash_potion: ["splash_potion.effect.empty"], lingering_potion: ["lingering_potion.effect.empty"], tipped_arrow: ["tipped_arrow.effect.empty"],
};

/** `name.damage=new;Display;unlocalized` for every data value that is a thing of its own. */
const itemTable = (i: number) => [...items[i].values()].flatMap((it: any) => {
  const reverse = new Map([...langs[i]].filter(([k]) => /^(tile|item)\..*\.name$/.test(k)).map(([k, v]) => [v, k.slice(0, -5)]));
  // Only what names a block or item: a mode or a setting is worded in the same file.
  const named = new Set([...langs[i]].filter(([k]) => /^(tile|item)\..*\.name$/.test(k)).map(([, v]) => v));
  const named_ending = (name: string) => name.split(" ").map((_, at, words) => words.slice(at).join(" ")).find((n) => named.has(n)) ?? name;
  // Some variations are only states ("Pores on all sides"), which no release had a name for.
  const variations = (it.own?.variations ?? it.block?.variations ?? it.variations)?.filter((v: any) => named.has(v.displayName));
  // The name the release's language file has: newer data's first, for the older lists carry a few it never used.
  const spoken = /^record_/.test(it.name) ? langs[i].get("item.record.name")
    : [items[1].get(it.name)?.block?.displayName, it.block?.displayName, it.own?.displayName, it.displayName].find((n) => n && named.has(n))
      // A kind the release did not tell apart goes by the last word of ours: "Stone Button" was a "Button".
      ?? named_ending(it.block?.displayName ?? it.displayName);
  const kinds: [number, string][] = (variations ?? []).map((v: any) => [v.metadata, v.displayName]);
  // Its plain damage is a thing of its own even where only other values are listed.
  if (!kinds.some(([damage]) => damage === 0)) kinds.unshift([0, spoken]);
  const own = PLAIN_KEY[it.name]?.map((k) => langs[i].get(k)).find((n) => n);
  if (own) kinds[kinds.findIndex(([damage]) => damage === 0)] = [0, own];
  // Grass is the one data value the older lists call by a name the language file does not.
  if (it.name === "tallgrass" && !kinds.some(([damage]) => damage === 1)) kinds.push([1, langs[i].get("tile.tallgrass.grass.name")!]);
  return kinds.map(([damage, shown]) => `${it.name}.${damage}=${modern.get(`${it.name} ${damage}`) ?? it.name};${shown};${reverse.get(shown) ?? `item.${it.name}`}`);
}).join("|");
/** `new=Display` of every mob and thing, as the release's console named it. */
const mobTable = (i: number) => {
  const by = new Map<string, string>();
  for (const [old, now] of summoned) {
    if (!/^[A-Z]/.test(old)) continue;
    const shown = langs[i].get(`entity.${old}.name`);
    if (shown || !by.has(now)) by.set(now, shown ?? `entity.${old}.name`);
  }
  return [...by].map(([k, v]) => `${k}=${v}`).join("|");
};
const table = (name: string, what: string, value: string) => `/// ${what}\n///\n/// @derived net/minecraft/util/datafix/DataFixers.addFixers\npub const ${name}: str = "${value.replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("$", "\\$")}"\n`;
writeFileSync(join(import.meta.dir, "../mc-proto/old_names.blood"), ["/// GENERATED by ../oracle/old-names.ts from the 1.8.9, 1.12.2 and 1.21.1 games. Do not edit. @generated\nnamespace mc_proto\n",
  table("ITEMS_1_8", "1.8.9's items by name and damage.", itemTable(0)), table("ITEMS_1_12", "1.12.2's items by name and damage.", itemTable(1)),
  table("MOBS_1_8", "What 1.8.9's console called each mob.", mobTable(0)), table("MOBS_1_12", "What 1.12.2's console called each mob.", mobTable(1)),
  table("SUMMONED", "What a mob summoned by an old name is now.", summoned.filter(([o, n]) => o !== `minecraft:${n}`).map(([o, n]) => `${o}=${n}`).join("|"))].join("\n"));
console.log(modern.size, "item values,", summoned.length, "mobs");
