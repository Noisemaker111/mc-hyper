// Writes tables/entity_data.blood: how every release numbers its entities' data, each field under 1.21.1's name for it.
//   bun gen/entity-data.ts <folder of oracle/EntityData.java's outputs, <release>.txt> [--say]
// A field is the same one across two neighbouring releases when it has the same name in the class that the same
// entities share, or, where a name changed or the jar has none (before 1.14.4), when it is the next of its type there.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const here = join(import.meta.dir, "..");
const from = process.argv[2];
const say = process.argv.includes("--say");
const table = (f: string) => readFileSync(join(here, "tables", f), "utf8");

type Field = { key: string; type: string; start: string };
type Release = { name: string; proto: number; classes: Map<string, Field[]>; types: Map<string, string[]> };

const protos = [...table("versions.blood").matchAll(/if proto == (\d+) \{ return "([\d.]+)" \}/g)].map((m) => [m[2], +m[1]] as const);
const NUMBERED = "byte int float string component item_stack boolean rotations block_pos optional_block_pos direction optional_uuid optional_block_state compound_tag".split(" ");
/** What each serializer number is called in a release's packets. */
function serializers(proto: number): string[] {
  if (proto < 393) return NUMBERED;
  const types: string[] = [];
  for (const m of table(`schema_${proto}.blood`).match(/entityMetadata\w* eml.*type map vi \d+ (.*?) value|entityMetadataEntry con.*type map vi \d+ (.*?) value/)!.slice(1).find(Boolean)!.matchAll(/(\d+) (\w+)/g)) types[+m[1]] = m[2];
  return types;
}
const OLD = Object.fromEntries(readFileSync(join(here, "../blood-server/mc-world/old_worlds_1211.blood"), "utf8").match(/OLD_ENTITIES: str = "(.*)"/)![1].split(" ").map((p) => p.split("=")));
OLD.EntityHorse = "horse";
/** A 1.8 value's type by the class that boxes it: a number is a type only where nothing was given. */
const BOXED: Record<string, string> = { Byte: "byte", Short: "short", Integer: "int", Float: "float", String: "string", type5: "item_stack", "?": "string" };

/** The value a field has before anyone sets it, as its packet spells it; "-" where the game works it out. */
const STARTS: Record<string, string> = {
  "Entity.DATA_AIR_SUPPLY_ID": "300", "LivingEntity.DATA_HEALTH_ID": "1.0", "Wolf.DATA_HEALTH_ID": "1.0", "VehicleEntity.DATA_ID_HURTDIR": "1", "Slime.ID_SIZE": "1", "EnderDragon.DATA_PHASE": "10", "Shulker.DATA_COLOR_ID": "10",
  "Wolf.DATA_COLLAR_COLOR": "14", "Cat.DATA_COLLAR_COLOR": "14", "Cat.DATA_VARIANT_ID": "1", "Goat.DATA_HAS_LEFT_HORN": "1", "Goat.DATA_HAS_RIGHT_HORN": "1", "MushroomCow.DATA_TYPE": "red", "AreaEffectCloud.DATA_PARTICLE:int": "15",
  "ArmorStand.DATA_HEAD_POSE": "0,0,0", "ArmorStand.DATA_BODY_POSE": "0,0,0", "ArmorStand.DATA_LEFT_ARM_POSE": "-10,0,-10", "ArmorStand.DATA_RIGHT_ARM_POSE": "-15,0,10", "ArmorStand.DATA_LEFT_LEG_POSE": "-1,0,-1", "ArmorStand.DATA_RIGHT_LEG_POSE": "1,0,1",
  "Villager.DATA_VILLAGER_DATA:villager_data": "2,0,1", "ZombieVillager.DATA_VILLAGER_DATA:villager_data": "2,0,1",
};
/** What such a field starts as, from its class' own constants (`ArmorStand.DEFAULT_LEFT_ARM_POSE`, `DyeColor.RED`, ...); any other number is 0. */
const worked = (name: string, f: Field) => (f.start !== "-" ? f.start : STARTS[`${name}:${f.type}`] ?? STARTS[name] ?? (/^(byte|short|int|float|boolean|cat_variant|frog_variant|painting_variant)$/.test(f.type) ? "0" : f.type === "string" ? "" : f.type === "item_stack" ? "none" : "-"));
function start(type: string, was: string): string {
  if (type.startsWith("optional_")) return "none";
  if (/^-?[\d.]+$/.test(was)) return was;
  if (was === "" && type === "string") return "";
  if (/^Entity\.(getMaxAirSupply\(\)|\w\w\(\))$|^\w+\.b[a-z]\(\)$/.test(was) && type === "int") return "300";
  if (type === "item_stack" || type === "compound_tag" || type === "component") return "none";
  if (type === "pose" || type === "block_pos" || type === "direction") return "0";
  return "-";
}

const effects = new Map<number, string>();
function read(name: string, proto: number): Release {
  const types = serializers(proto);
  const r: Release = { name, proto, classes: new Map(), types: new Map() };
  for (const l of readFileSync(join(from, `${name}.txt`), "utf8").trim().split("\n")) {
    const [was, ...rest] = l.split(" ");
    if (was === "#effects") { effects.set(proto, rest.join(" ")); continue; }
    const chain: string[] = [];
    for (const f of rest) {
      const m = f.match(/^(\d+)=(.*?)([.:])(.*?)[:=](.*)$/)!;
      // 1.8's numbers are its fields' own names: `4=pk:Byte=0`.
      const [at, owner, sep, field, value] = m.slice(1);
      const old = sep === ":";
      const type = old ? BOXED[field] ?? "string" : types[+value.slice(0, value.indexOf("="))];
      if (!type) throw Error(`${name} ${was}: no type for ${f}`);
      if (!chain.includes(owner)) chain.push(owner);
      const known = r.classes.get(owner) ?? r.classes.set(owner, []).get(owner)!;
      const key = old ? at : field;
      if (!known.some((k) => k.key === key)) known.push({ key, type, start: start(type, old ? value : value.slice(value.indexOf("=") + 1)) });
    }
    r.types.set(OLD[was] ?? was, chain);
  }
  return r;
}

const files = new Set(readdirSync(from).map((f) => f.replace(/\.txt$/, "")));
const releases = protos.filter(([v]) => files.has(v)).map(([v, p]) => read(v, p)).sort((a, b) => a.proto - b.proto);
const middle = releases.findIndex((r) => r.name === "1.21.1");
/** Release -> `Class.FIELD` of its own -> 1.21.1's name, or its own where 1.21.1 has no such field. */
const called = new Map<Release, Map<string, string>>();
called.set(releases[middle], new Map([...releases[middle].classes].flatMap(([c, fs]) => fs.map((f) => [`${c}.${f.key}`, `${c}.${f.key}`]))));

const under = (r: Release) => {
  const out = new Map<string, Set<string>>();
  for (const [t, chain] of r.types) for (const c of chain) (out.get(c) ?? out.set(c, new Set()).get(c)!).add(t);
  return out;
};
const alike = (a: Set<string>, b: Set<string>) => { const both = [...a].filter((x) => b.has(x)).length; return both / (a.size + b.size - both); };
/** Types that took another's place as the game grew: a field keeps its meaning across them. */
const GREW: Record<string, string> = { "optional_uuid>optional_living_entity_reference": "", "byte>int": "", "string>component": "", "string>optional_component": "", "component>optional_component": "", "int>optional_unsigned_int": "", "int>villager_data": "", "int>cat_variant": "", "item_stack>optional_component": "", "int>block_state": "", "block_state>optional_block_state": "", "int>particle": "", "int>particles": "", "byte>boolean": "", "short>int": "" };
const kin = (a: string, b: string) => a === b || `${a}>${b}` in GREW || `${b}>${a}` in GREW;

/** What order and type cannot tell: `entity index` of a release is 1.21.1's field of that name, or one of its own (`~`). */
const TOLD: Record<string, Record<string, string>> = {
  "1.13.2": { "wolf 15": "Wolf.DATA_HEALTH_ID", "ocelot 13": "~Ocelot.TYPE", "skeleton 12": "~AbstractSkeleton.SWINGING_ARMS", "evoker 12": "~AbstractIllager.FLAGS" },
  "1.10.2": { "horse 13": "AbstractHorse.DATA_ID_FLAGS", "horse 14": "~Horse.KIND", "horse 15": "Horse.DATA_ID_TYPE_VARIANT", "horse 16": "~Horse.OWNER", "horse 17": "~Horse.ARMOR", "guardian 12": "~Guardian.FLAGS", "skeleton 12": "~Skeleton.KIND", "zombie 13": "~Zombie.KIND" },
  "1.8.9": {
    "arrow 16": "AbstractArrow.ID_FLAGS", "wolf 16": "TamableAnimal.DATA_FLAGS_ID", "ocelot 17": "~TamableAnimal.OWNER", "wolf 18": "Wolf.DATA_HEALTH_ID:float", "wolf 19": "Wolf.DATA_INTERESTED_ID", "wolf 20": "Wolf.DATA_COLLAR_COLOR",
    "armor_stand 11": "ArmorStand.DATA_HEAD_POSE:rotations", "armor_stand 12": "ArmorStand.DATA_BODY_POSE:rotations", "armor_stand 13": "ArmorStand.DATA_LEFT_ARM_POSE:rotations", "armor_stand 14": "ArmorStand.DATA_RIGHT_ARM_POSE:rotations", "armor_stand 15": "ArmorStand.DATA_LEFT_LEG_POSE:rotations", "armor_stand 16": "ArmorStand.DATA_RIGHT_LEG_POSE:rotations",
    "horse 16": "AbstractHorse.DATA_ID_FLAGS", "horse 19": "~Horse.KIND", "horse 20": "Horse.DATA_ID_TYPE_VARIANT", "horse 21": "~Horse.OWNER_NAME", "horse 22": "~Horse.ARMOR", "guardian 16": "~Guardian.FLAGS", "guardian 17": "Guardian.DATA_ID_ATTACK_TARGET", "firework_rocket 8": "FireworkRocketEntity.DATA_ID_FIREWORKS_ITEM:item_stack",
    "wither 17": "WitherBoss.DATA_TARGET_A", "wither 18": "WitherBoss.DATA_TARGET_B:int", "wither 19": "WitherBoss.DATA_TARGET_C:int", "wither 20": "WitherBoss.DATA_ID_INV", "enderman 18": "EnderMan.DATA_CREEPY", "enderman 16": "~EnderMan.CARRIED", "enderman 17": "~EnderMan.CARRIED_DATA:byte", "skeleton 13": "~Skeleton.KIND", "ocelot 18": "~Ocelot.TYPE",
    "player 10": "Player.DATA_PLAYER_MODE_CUSTOMISATION", "player 16": "~Player.HIDES_CAPE", "player 17": "Player.DATA_PLAYER_ABSORPTION_ID", "player 18": "Player.DATA_SCORE_ID",
  },
};
/** The class and the field at `entity index`. */
function at(r: Release, spot: string): [string, Field] {
  const [type, n] = [spot.split(" ")[0], +spot.split(" ")[1]];
  let left = n;
  for (const c of r.types.get(type)!) {
    const fs = r.classes.get(c)!;
    if (r.proto === 47) { const f = fs.find((f) => +f.key === n); if (f) return [c, f]; }
    else if (left < fs.length) return [c, fs[left]];
    else left -= fs.length;
  }
  throw Error(`${r.name} has no ${spot}`);
}

/** Names `r`'s fields after `near`'s, whose are known. */
function follow(r: Release, near: Release) {
  const names = new Map<string, string>(), theirs = called.get(near)!;
  const [mine, others] = [under(r), under(near)];
  const isNamed = (f: Field) => /[A-Z]/.test(f.key);
  const gone: string[] = [];
  for (const [c, fs] of r.classes) {
    const named = isNamed(fs[0]) && isNamed([...near.classes.values()][0][0]);
    let best = "", score = 0;
    for (const [o, set] of others) { const s = alike(mine.get(c)!, set) + (named && o === c ? 1 : 0); if (s > score) [best, score] = [o, s]; }
    const left = [...(near.classes.get(best) ?? [])];
    const take = (f: Field, at: number, by = "") => { names.set(`${c}.${f.key}`, theirs.get(`${best}.${left[at].key}`)!); if (say && by) console.log(`${r.name} ${c}.${f.key}:${f.type} is ${near.name} ${best}.${left[at].key}:${left[at].type} = ${theirs.get(`${best}.${left[at].key}`)} by ${by}`); left.splice(at, 1); };
    let open = fs;
    if (named) {
      open = fs.filter((f) => { const at = left.findIndex((o) => o.key === f.key); if (at >= 0) take(f, at); return at < 0; });
      // The same name in a class that was split off or taken in.
      open = open.filter((f) => {
        for (const [o, set] of others) if (o !== best && alike(mine.get(c)!, set) > 0 && near.classes.get(o)!.some((k) => k.key === f.key && kin(k.type, f.type))) return names.set(`${c}.${f.key}`, theirs.get(`${o}.${f.key}`)!), false;
        return true;
      });
      if (best !== c) left.length = 0;
    }
    // In order: a field that is not here any more, or not yet, leaves the ones after it in step.
    let next = 0;
    for (const f of open) {
      let at = left.findIndex((o, i) => i >= next && o.type === f.type);
      if (at < 0) at = left.findIndex((o, i) => i >= next && kin(o.type, f.type));
      if (at >= 0) { take(f, at, named || left[at].type !== f.type || open.length !== near.classes.get(best)!.length ? "order" : ""); next = at; }
      else { names.set(`${c}.${f.key}`, `${r.name}:${c}.${f.key}`); gone.push(`${r.name} ${c}.${f.key}:${f.type} is its own; ${[...mine.get(c)!].slice(0, 3)} (${best}: ${left.map((o) => o.key + ":" + o.type)})`); }
    }
  }
  for (const [spot, name] of Object.entries(TOLD[r.name] ?? {})) {
    const [c, f] = at(r, spot), [n, type] = name.split(":");
    names.set(`${c}.${f.key}`, n);
    if (type) [f.type, f.start] = [type, "-"];
  }
  if (say) console.log(gone.join("\n"));
  called.set(r, names);
}
for (let i = middle - 1; i >= 0; i--) follow(releases[i], releases[i + 1]);
for (let i = middle + 1; i < releases.length; i++) follow(releases[i], releases[i - 1]);

// Every class' fields once, `NAME:type:start` each, and for every release the classes each entity is made of.
const kinds = new Map<string, number>();
const layouts: string[] = [];
for (const r of releases) {
  const names = called.get(r)!;
  const row = (c: string) => {
    const text = r.classes.get(c)!.map((f) => `${r.proto === 47 ? f.key + "@" : ""}${names.get(`${c}.${f.key}`)!.replace(/^[\d.]+:(.*)$/, (_, n) => (/[A-Z]{3}/.test(n) ? n : "~"))}:${f.type}:${r.proto < 761 ? worked(names.get(`${c}.${f.key}`)!, f) : "-"}`).join(" ");
    return kinds.get(text) ?? kinds.set(text, kinds.size).get(text)!;
  };
  layouts.push(`${r.proto} ${[...r.types].filter(([, chain]) => chain.length).map(([t, chain]) => `${t}=${chain.map(row).join(".")}`).join(" ")}`);
}
const quote = (lines: string[]) => lines.map((l) => `    r#"${l}"#,`).join("\n");
writeFileSync(join(here, "tables/entity_data.blood"), `// @generated by gen/entity-data.ts from every release's own server jar (oracle/EntityData.java). Do not edit.
namespace refract

/// The fields of every class of entity of every release, in the order it numbers them: 1.21.1's name for each, its type
/// and what it is before anyone sets it. \`~\` is one only that release has, \`-\` a start the game works out.
pub fn entity_field_rows() -> Vec<str> {
    [
${quote([...kinds.keys()])}
    ]
}

/// For each release the rows that make up each entity, from \`Entity\` down.
pub fn entity_layouts() -> Vec<str> {
    [
${quote(layouts)}
    ]
}

/// The colour each effect's particles have, for each release where they changed since the one before.
pub fn effect_colors() -> Vec<str> {
    [
${quote([...effects].sort((a, b) => a[0] - b[0]).filter(([, e], i, all) => !i || all[i - 1][1] !== e).map(([p, e]) => `${p} ${e}`))}
    ]
}
`);
if (say) {
  const unknown = new Map<string, number>();
  for (const r of releases) if (r.proto < 761) for (const [c, fs] of r.classes) for (const f of fs) if (worked(called.get(r)!.get(`${c}.${f.key}`)!, f) === "-") { const k = `${called.get(r)!.get(`${c}.${f.key}`)}:${f.type}`; unknown.set(k, (unknown.get(k) ?? 0) + 1); }
  console.log([...unknown].map(([k, n]) => `start unknown ${k} x${n}`).join("\n"));
}
console.log(`${releases.length} releases, ${kinds.size} classes, ${layouts.join("").length + [...kinds.keys()].join("").length} bytes`);
