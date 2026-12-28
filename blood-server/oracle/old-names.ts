// Writes ../mc-proto/old_names.blood: what releases before 1.13 called items and mobs, and what 1.21.1 calls them.
// Items' names come from each release's own item list (OldShown.java), mobs' from its list and language file,
// and the new names from the game's own upgrader (OldNames.java).
//   bun old-names.ts <dir with server-1.8.9.jar and server-1.12.2.jar> <captured 1.21.1 server dir> <mojang-named 1.21.1 jar>
import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [jars, server, named] = process.argv.slice(2);
const RELEASES = ["1.8.9", "1.12.2"];
/** The data version each wrote; 1.8.9 wrote none, which the upgrader reads as 99. */
const WROTE = [99, 1343];

const lang = (release: string) => {
  const text = spawnSync("unzip", ["-p", join(jars, `server-${release}.jar`), "assets/minecraft/lang/en_[uU][sS].lang"], { encoding: "utf8", maxBuffer: 1 << 26 }).stdout;
  return new Map(text.split(/\r?\n/).filter((l) => l.includes("=")).map((l) => [l.slice(0, l.indexOf("=")), l.slice(l.indexOf("=") + 1)] as const));
};
const langs = RELEASES.map(lang);
// What OldShown.java needs each jar's names for: start-up, item, item list, stack, name shown, name before translation, mobs.
const CALLED = [["kb", "zw", "e", "zx", "q", "a"], ["ni", "ain", "g", "aip", "r", "a", "vi"]];
/** What 1.11 and 1.12 called each mob, and the name their language file has it under. */
const renamed = new Map<string, string>();
/** Every item of a release: its damages' shown and unlocalized names. */
const items = RELEASES.map((r, i) => {
  const java = spawnSync("java", ["-cp", join(jars, `server-${r}.jar`), join(import.meta.dir, "OldShown.java"), ...CALLED[i]], { cwd: jars, encoding: "utf8", maxBuffer: 1 << 26 });
  if (java.status !== 0) throw new Error(`OldShown.java failed on ${r}:\n${java.stderr.slice(0, 2000)}`);
  const by = new Map<string, [number, string, string][]>();
  for (const line of java.stdout.split("\n").filter((l) => l.split("\t").length === 2)) renamed.set(line.split("\t")[0], line.split("\t")[1].replace(/^null$/, "generic"));
  for (const line of java.stdout.split("\n").filter((l) => l.split("\t").length === 4)) {
    const [name, damage, shown, key] = line.split("\t");
    if (+damage > 15 && name !== "spawn_egg" && name !== "potion") continue;
    if (!by.has(name)) by.set(name, []);
    by.get(name)!.push([+damage, shown, key]);
  }
  return by;
});
const mobs = new Set(langs.flatMap((l) => [...l.keys()]).filter((k) => /^entity\.[A-Z]\w*\.name$/.test(k)).map((k) => k.split(".")[1]));
// The ids 1.8 gave that its language file has no name for.
for (const e of ["ThrownEgg", "ThrownEnderpearl", "ThrownExpBottle", "ThrownPotion", "EyeOfEnderSignal", "LeashKnot", "EnderCrystal", "SpectralArrow", "ShulkerBullet", "LlamaSpit", "EvocationFangs", "MinecartCommandBlock", "MinecartFurnace", "MinecartRideable", "MinecartSpawner", "MinecartTNT", "ItemFrame", "WitherSkull", "FireworksRocketEntity"]) mobs.add(e);

const input = join(tmpdir(), "old-names.txt");
writeFileSync(input, items.flatMap((m, i) => [...m.keys()].map((n) => `item ${n} ${WROTE[i]}`)).concat([...mobs].map((e) => `entity ${e} 99`), [...renamed.keys()].map((e) => `entity ${e} 1343`)).join("\n"));
const libraries = [...new Bun.Glob("libraries/**/*.jar").scanSync({ cwd: server, absolute: true })];
const java = spawnSync("java", ["-cp", [named, ...libraries, join(server, "versions/1.21.1/server-1.21.1.jar")].join(":"), join(import.meta.dir, "OldNames.java"), input], { cwd: server, encoding: "utf8", maxBuffer: 1 << 26 });
if (java.status !== 0) throw new Error(`OldNames.java failed:\n${java.stderr.split("\n").filter((l) => !l.startsWith("WARNING")).slice(0, 30).join("\n")}\n${java.stdout.slice(-600)}`);
const modern = new Map<string, string>(), summoned: [string, string][] = [];
for (const line of java.stdout.split("\n")) {
  const w = line.replace(/^.*STDOUT\]: /, "").split(" ");
  if (w[0] === "item") modern.set(`${w[1]} ${w[2]} ${w[3]}`, w[4]);
  // A name the upgrader leaves alone was not one yet in that release.
  if (w[0] === "entity" && w[1] !== w[2]) summoned.push([w[1], w[2]]);
  if (w[0] === "failed") console.log(line.slice(0, 200));
}

/** `name.damage=new;Display;unlocalized` for damage 0 and every damage that is a thing of its own. */
const itemTable = (i: number) => [...items[i]].sort(([a], [b]) => (a < b ? -1 : 1)).flatMap(([name, kinds]) => {
  const said = kinds.map(([damage, shown, key]) => [damage, `${modern.get(`${name} ${damage} ${WROTE[i]}`) ?? modern.get(`${name} 0 ${WROTE[i]}`)};${shown};${key}`] as const);
  return said.filter(([damage, what]) => damage === 0 || what !== said[0][1]).map(([damage, what]) => `${name}.${damage}=${what}`);
}).join("|");
/** `new=Display` of every mob and thing, as the release's console named it. */
const mobTable = (i: number) => {
  const by = new Map<string, string>();
  for (const [id, now] of summoned) {
    if (id.includes(":") !== (i === 1)) continue;
    const old = renamed.get(id) ?? id;
    const shown = langs[i].get(`entity.${old}.name`);
    if (shown || !by.has(now)) by.set(now, shown ?? `entity.${old}.name`);
  }
  return [...by].map(([k, v]) => `${k}=${v}`).join("|");
};
const table = (name: string, what: string, value: string) => `/// ${what}\n///\n/// @derived net/minecraft/util/datafix/DataFixers.addFixers\npub const ${name}: str = "${value.replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("$", "\\$")}"\n`;
writeFileSync(join(import.meta.dir, "../mc-proto/old_names.blood"), ["/// GENERATED by ../oracle/old-names.ts from the 1.8.9, 1.12.2 and 1.21.1 games. Do not edit. @generated\nnamespace mc_proto\n",
  table("ITEMS_1_8", "1.8.9's items by name and damage.", itemTable(0)), table("ITEMS_1_12", "1.12.2's items by name and damage.", itemTable(1)),
  table("MOBS_1_8", "What 1.8.9's console called each mob.", mobTable(0)), table("MOBS_1_12", "What 1.12.2's console called each mob.", mobTable(1)),
  table("SUMMONED", "What a mob summoned by an old name is now.", summoned.filter(([o, n]) => o !== `minecraft:${n}`).map(([o, n]) => `${o.replace("minecraft:", "")}=${n}`).join("|"))].join("\n"));
console.log(modern.size, "item values,", summoned.length, "mobs");
