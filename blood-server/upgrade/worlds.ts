// Makes a world with an old release itself that holds every block entity, item and entity kind it has, for
// `compare.ts` to upgrade. The kinds are asked of the release: its own tab completion, numbers or language file.
// Every block, item and entity is given one tag with all the fields any kind reads; each takes what is its own.
//   bun blood-server/upgrade/worlds.ts <release> <dir>
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, writeFileSync, readFileSync, renameSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { inflateRawSync } from "node:zlib";
import { offlineUuid } from "../../tools/bot/proto.ts";
import { javaFor } from "../../truth-pack/server/folders.ts";
import { Player } from "../../truth-pack/server/player.ts";

export const CACHE = join(homedir(), ".cache/mc-hyper/upgrade-worlds");
const MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const WITH_PLAYER = ["1.8.9", "1.12.2", "1.16.5", "1.18.2", "1.20.1"];
const NAME = "Keeper";

export async function serverJar(release: string): Promise<string> {
  const to = join(CACHE, "jars", `${release}.jar`);
  if (existsSync(to)) return to;
  const list: any = await (await fetch(MANIFEST)).json();
  const meta: any = await (await fetch(list.versions.find((v: any) => v.id === release).url)).json();
  const bytes = Buffer.from(await (await fetch(meta.downloads.server.url)).arrayBuffer());
  if (new Bun.CryptoHasher("sha1").update(bytes).digest("hex") !== meta.downloads.server.sha1) throw new Error(`${release}: not Mojang's jar`);
  mkdirSync(join(CACHE, "jars"), { recursive: true });
  writeFileSync(`${to}.part`, bytes);
  renameSync(`${to}.part`, to);
  return to;
}

/** A file out of a jar, or out of the jar a bundled server holds. */
function inJar(jar: Buffer, wanted: (name: string) => boolean): Buffer | undefined {
  let end = jar.length - 22;
  while (jar.readUInt32LE(end) !== 0x06054b50) end--;
  let at = jar.readUInt32LE(end + 16);
  const nested: Buffer[] = [];
  for (let i = jar.readUInt16LE(end + 10); i > 0; i--) {
    const [method, size, nameLength, extra, comment, header] = [jar.readUInt16LE(at + 10), jar.readUInt32LE(at + 20), jar.readUInt16LE(at + 28), jar.readUInt16LE(at + 30), jar.readUInt16LE(at + 32), jar.readUInt32LE(at + 42)];
    const name = jar.toString("utf8", at + 46, at + 46 + nameLength);
    at += 46 + nameLength + extra + comment;
    const inner = name.startsWith("META-INF/versions/") && name.endsWith(".jar");
    if (!wanted(name) && !inner) continue;
    const start = header + 30 + jar.readUInt16LE(header + 26) + jar.readUInt16LE(header + 28);
    const data = jar.subarray(start, start + size), out = method === 8 ? inflateRawSync(data) : data;
    if (wanted(name)) return out;
    nested.push(out);
  }
  for (const n of nested) { const found = inJar(n, wanted); if (found) return found; }
}

export type Server = { command: (c: string) => Promise<void>; said: (of: RegExp, ms?: number) => Promise<string>; stop: () => Promise<void>; log: string[] };
/** A server in `dir`, commanded through its console. */
export async function boot(release: string, dir: string, args: string[] = []): Promise<Server> {
  const child = spawn(javaFor(release), ["-Xmx3G", "-jar", await serverJar(release), ...args, "nogui"], { cwd: dir, stdio: ["pipe", "pipe", "pipe"] });
  const log: string[] = [];
  let waiting: (() => void)[] = [], gone = false;
  const take = (d: Buffer) => { log.push(...d.toString().split("\n").filter(Boolean)); waiting.splice(0).forEach((w) => w()); };
  child.stdout.on("data", take);
  child.stderr.on("data", take);
  const ended = new Promise<void>((done) => child.on("exit", () => { gone = true; waiting.splice(0).forEach((w) => w()); done(); }));
  let read = 0;
  const said = async (of: RegExp, ms = 240_000) => {
    const until = Date.now() + ms;
    for (;;) {
      for (; read < log.length; read++) if (of.test(log[read])) return log[read++];
      if (gone || Date.now() > until) throw new Error(`${release} never said ${of}:\n${log.slice(-30).join("\n")}`);
      await new Promise<void>((w) => { waiting.push(w); setTimeout(w, 1000); });
    }
  };
  let sent = 0;
  const command = async (c: string) => {
    if (!child.stdin.write(`${c}\n`)) await new Promise((w) => child.stdin.once("drain", w));
    if (++sent % 100 === 0) await Bun.sleep(100);
  };
  await said(/Done \(/);
  return { command, said, log, stop: async () => { await command("stop"); await ended; } };
}

export async function join_(release: string, port: number, server: Server) {
  const me = new Player({ host: "127.0.0.1", port, name: NAME, version: release }, async (c) => { await server.command(c); return ""; });
  await me.start();
  for (const until = Date.now() + 60_000; !me.spawned; await Bun.sleep(20)) if (me.closed || Date.now() > until) throw new Error(`the player could not join: ${me.closeReason}`);
  await Bun.sleep(2000);
  return me;
}

export const properties = (dir: string, release: string, port: number) => {
  const minor = Number(release.split(".")[1]);
  const set = { "server-port": port, "level-type": minor < 13 ? "FLAT" : minor < 19 ? "flat" : "minecraft\\:flat", "generate-structures": false, "level-seed": 1211, "view-distance": 6,
    "simulation-distance": 6, difficulty: minor < 14 ? 1 : "easy", gamemode: minor < 14 ? 1 : "creative", "spawn-protection": 0, "spawn-monsters": true, "spawn-animals": true, "spawn-npcs": true,
    "online-mode": false, "enforce-secure-profile": false, "allow-flight": true, "network-compression-threshold": -1, "max-tick-time": -1, "enable-command-block": true };
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  writeFileSync(join(dir, "server.properties"), Object.entries(set).map(([k, v]) => `${k}=${v}\n`).join(""));
  const uuid = offlineUuid(NAME).toString("hex").replace(/(.{8})(.{4})(.{4})(.{4})(.{12})/, "$1-$2-$3-$4-$5");
  writeFileSync(join(dir, "ops.json"), JSON.stringify([{ uuid, name: NAME, level: 4 }]));
};

type Names = { blocks: string[]; items: string[]; entities: string[] };

async function namesFromLang(release: string): Promise<Names> {
  const jar = readFileSync(await serverJar(release));
  const json = inJar(jar, (n) => n === "assets/minecraft/lang/en_us.json");
  const keys: string[] = json ? Object.keys(JSON.parse(json.toString()))
    : inJar(jar, (n) => /^assets\/minecraft\/lang\/en_us\.lang$/i.test(n))!.toString().split("\n").map((l) => l.split("=")[0]);
  const of = (re: RegExp) => [...new Set(keys.map((k) => re.exec(k)?.[1]).filter((n): n is string => !!n))];
  if (!json) return { blocks: [], items: [], entities: of(/^entity\.([A-Za-z_.]+)\.name$/) };
  const blocks = of(/^block\.minecraft\.([a-z0-9_]+)$/);
  return { blocks, items: [...new Set([...of(/^item\.minecraft\.([a-z0-9_]+)$/), ...blocks])], entities: of(/^entity\.minecraft\.([a-z0-9_]+)$/) };
}

/** What the release itself offers to complete, asked by a player. */
async function completions(me: Player, text: string): Promise<string[]> {
  let got: string[] | undefined;
  me.heard = (name, body) => { if (name === "tab_complete") { const p = me.v.read("play", "toClient", name, body); got = p.matches.map((m: any) => typeof m === "string" ? m : m.match ?? (console.log(JSON.stringify(m)), m.text)); } };
  me.tell("tab_complete", { text, assumeCommand: true, hasPosition: false });
  for (const until = Date.now() + 10_000; !got; await Bun.sleep(20)) if (Date.now() > until || me.closed) throw new Error(`nothing completes ${text}`);
  me.heard = undefined;
  return got;
}

const range = (a: number, b: number) => Array.from({ length: b - a + 1 }, (_, i) => a + i);
const q = (s: string) => `"${s.replaceAll("\\", "\\\\").replaceAll('"', '\\"')}"`;

async function make(release: string, dir: string) {
  const [, minor, patch = 0] = release.split(".").map(Number);
  const flat = minor >= 13, components = minor > 20 || (minor === 20 && patch >= 5);
  const port = 26000 + Math.floor(Math.random() * 3000);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  properties(dir, release, port);
  // The world's spawn is moved to the build before anything is put there, so its chunks stay loaded.
  let server = await boot(release, dir);
  await server.command("setworldspawn 8 4 8");
  await Bun.sleep(1000);
  await server.stop();
  server = await boot(release, dir);
  for (const rule of ["randomTickSpeed 0", "doMobSpawning false", "doTileDrops false", "doFireTick false", "mobGriefing false", "doDaylightCycle false", "doEntityDrops false", "commandBlockOutput false"]) await server.command(`gamerule ${rule}`);
  if (release === "1.14.4" || minor > 14 || (minor === 13 && patch > 0)) await server.command("forceload add -64 -64 80 80");
  const me = WITH_PLAYER.includes(release) ? await join_(release, port, server) : undefined;
  if (me) { await server.command(`tp ${NAME} 8 30 8`); await Bun.sleep(3000); }

  let names: Names;
  const kept = join(CACHE, "names-1.12.2.json");
  if (minor >= 13) names = await namesFromLang(release);
  else {
    // 1.8.9 and 1.12.2 are asked what they complete. 1.9 to 1.11 take 1.12.2's names, which their consoles refuse
    // where they have none; before 1.11 entities go by the names in the language file.
    if (me) {
      const of = async (text: string) => (await completions(me, text)).map((n) => n.replace(/^minecraft:/, ""));
      names = { blocks: await of("/setblock 8 4 8 "), items: await of(`/give ${NAME} `), entities: release === "1.12.2" ? await of("/summon ") : (await namesFromLang(release)).entities };
      if (release === "1.12.2") { mkdirSync(CACHE, { recursive: true }); writeFileSync(kept, JSON.stringify(names)); }
    } else names = JSON.parse(readFileSync(kept, "utf8"));
    if (!me && minor < 11) names.entities = (await namesFromLang(release)).entities;
  }

  // A small world of a few kinds, for a quick look.
  if (process.env.FEW) names = { blocks: names.blocks.filter((n) => /^(chest|standing_sign|sign|oak_sign|furnace|mob_spawner|spawner|skull|jukebox)$/.test(n)),
    items: names.items.filter((n) => /^(stone|diamond_sword|potion|written_book|banner|skull|spawn_egg|leather_chestplate)$/.test(n)), entities: names.entities.filter((n) => /^(minecraft:)?(Item|item|Zombie|zombie|EntityHorse|horse|Villager|villager|ItemFrame|item_frame|ArmorStand|armor_stand|Painting|painting|MinecartChest|chest_minecart)$/.test(n)) };
  const sharp = flat ? `Enchantments:[{id:"minecraft:sharpness",lvl:5s},{id:"minecraft:unbreaking",lvl:3s}]` : `ench:[{id:16s,lvl:5s},{id:34s,lvl:3s}]`;
  const label = flat ? q(`{"text":"Kept name","color":"gold"}`) : q("§6Kept name");
  const lore = minor >= 14 ? q(`{"text":"a line of lore"}`) : q("a line of lore");
  const id = (n: string) => `"minecraft:${n}"`;
  const stack = (slot: number | null, item: string, rich: boolean, damage = 0) => {
    const at = slot === null ? "" : `Slot:${slot}b,`;
    if (components) {
      const parts = rich ? `,components:{"minecraft:custom_name":${label},"minecraft:enchantments":{levels:{"minecraft:sharpness":5}},"minecraft:lore":[${lore}],"minecraft:custom_data":{mark:7}}` : "";
      return `{${at}id:${id(item)},count:1${parts}}`;
    }
    const inner = `{id:${id("stone")},Count:2b}`;
    const holds = /banner|shield|shulker_box|chest|skull|furnace|sign/.test(item), hatches = /spawn_egg|armor_stand/.test(item);
    const tag = !rich ? "" : `,tag:{${sharp},StoredEnchantments:[${flat ? `{id:"minecraft:mending",lvl:1s}` : "{id:70s,lvl:1s}"}],display:{Name:${label},Lore:[${lore}],color:3361970,MapColor:255},`
      + `RepairCost:3,Unbreakable:1b,HideFlags:1,SkullOwner:"Notch",pages:[${q(`{"text":"page one"}`)}],title:"A title",author:"An author",generation:1,Potion:"minecraft:long_swiftness",`
      + `CustomPotionEffects:[{Id:1b,Amplifier:1b,Duration:200}],Fireworks:{Flight:2b,Explosions:[{Type:1b,Colors:[255],FadeColors:[65280],Flicker:1b,Trail:1b}]},Explosion:{Type:2b,Colors:[16711680]},`
      + `${holds ? `BlockEntityTag:{Base:1,Patterns:[{Pattern:"bs",Color:4}],Items:[{Slot:0b,${flat ? `id:"minecraft:diamond"` : `id:"minecraft:diamond"`},Count:3b}]},` : ""}${hatches ? `EntityTag:{id:"${minor >= 11 ? "minecraft:zombie" : "Zombie"}"},` : ""}`
      + `AttributeModifiers:[{AttributeName:"generic.attackDamage",Name:"m",Amount:2.0d,Operation:0,UUIDLeast:1L,UUIDMost:2L}],CanDestroy:["minecraft:stone"],CanPlaceOn:["minecraft:dirt"],map:0,Damage:${damage},Trim:{material:"minecraft:gold",pattern:"minecraft:coast"},`
      + `Items:[${inner}],LodestoneTracked:1b,LodestoneDimension:"minecraft:overworld",LodestonePos:{X:1,Y:2,Z:3},Effects:[{EffectId:1b,EffectDuration:100}],BucketVariantTag:1,instrument:"minecraft:ponder_goat_horn",mark:7}`;
    return `{${at}id:${id(item)},Count:1b,Damage:${damage}s${tag}}`;
  };

  const text = (n: number) => q(`{"text":"line ${n}"}`);
  const trade = `Offers:{Recipes:[{buy:${stack(null, "emerald", false)},sell:${stack(null, "diamond_sword", true)},uses:1,maxUses:7,rewardExp:1b}]}`;
  const chestful = `[${stack(0, "diamond_sword", true)},${stack(1, "stone", false)},${stack(13, "enchanted_book", true)}]`;
  const tile = [`Items:${chestful}`, `CustomName:${label}`, `Lock:"key"`, `Text1:${text(1)},Text2:${text(2)},Text3:${text(3)},Text4:${text(4)},Color:"red",GlowingText:1b`,
    `front_text:{messages:[${[1, 2, 3, 4].map(text).join(",")}],color:"blue",has_glowing_text:1b},back_text:{messages:[${[4, 3, 2, 1].map(text).join(",")}]},is_waxed:1b`,
    `Command:"say kept",SuccessCount:3,TrackOutput:0b,powered:0b,auto:0b`, `Base:1,Patterns:[{Pattern:"bs",Color:4},{Pattern:"cr",Color:14}]`,
    `SkullType:3b,Rot:4b,ExtraType:"Notch",Owner:{Name:"Notch"}`, `Item:${minor === 8 ? q("minecraft:red_flower") : "38"},Data:2`,
    flat ? `RecordItem:${stack(null, "music_disc_cat", false)},Book:${stack(null, "written_book", true)},Page:0` : `Record:2257,RecordItem:${stack(null, "2257", false)}`,
    `SpawnData:{id:"${minor >= 11 ? "minecraft:pig" : "Pig"}",entity:{id:"minecraft:pig"}},EntityId:"Pig",Delay:40s,MinSpawnDelay:100s,MaxSpawnDelay:400s,SpawnCount:3s`,
    `Levels:1,Primary:1,Secondary:0,BrewTime:100s,Fuel:5b,BurnTime:100s,CookTime:40s,CookTimeTotal:200s,OutputSignal:5,note:7b,Age:500L,ExitPortal:{X:1,Y:70,Z:1},TransferCooldown:4`,
    `Bees:[{MinOccupationTicks:100,TicksInHive:5,EntityData:{id:"minecraft:bee"}}],item:${stack(null, "stone", false)},LootTableSeed:0L`].join(",");

  // Blocks: each on a stone of its own, two apart, at heights the flat world's ground.
  const at = (i: number, step: number, x0: number, z0: number, wide: number) => [x0 + (i % wide) * step, z0 + Math.floor(i / wide) * step];
  await server.command("fill -60 3 -60 75 3 75 minecraft:stone");
  const blocks = names.blocks.filter((n) => !/water|lava|^fire$|soul_fire|portal|structure_void|^(8|9|10|11|51|90|119)$/.test(n));
  for (const [i, b] of blocks.entries()) {
    const [x, z] = at(i, 2, -56, -56, 56);
    await server.command(flat ? `setblock ${x} 4 ${z} minecraft:${b}{${tile}}` : `setblock ${x} 4 ${z} minecraft:${b} 0 replace {${tile}}`);
  }
  // Every item, in chests: plain, with a tag, and before 1.13 by its other damage values.
  const stacks: [string, boolean, number][] = names.items.flatMap((n): [string, boolean, number][] =>
    [[n, false, 0], [n, true, 0], ...(flat ? [] : [1, 14, 8193].map((d): [string, boolean, number] => [n, d % 2 === 1, d]))]);
  const chest = flat ? "minecraft:chest" : "minecraft:chest 0 replace ";
  // A release refuses a whole chest for one item it lacks, so names are tried alone first where they are borrowed.
  const borrowed = !flat && !me;
  for (let i = 0, c = 0; i < stacks.length; i += borrowed ? 1 : 27, c++) {
    const some = stacks.slice(i, i + (borrowed ? 1 : 27));
    const [x, z] = at(c, 1, -56, 0, 128);
    await server.command(`setblock ${x} 6 ${z * 2} ${chest}{Items:[${some.map(([n, rich, d], s) => stack(s, n, rich, d)).join(",")}]}`);
  }

  const armour = ["diamond_boots", "diamond_leggings", "diamond_chestplate", "diamond_helmet"].map((n, i) => stack(null, n, i === 3));
  const held = stack(null, "diamond_sword", true);
  const mob = [`PersistenceRequired:1b,NoAI:1b,NoGravity:1b,Silent:1b,Invulnerable:1b`, `CustomName:${label},CustomNameVisible:1b,Tags:["kept"]`,
    `Item:${held},Age:0,PickupDelay:32767`, `Equipment:[${held},${armour.join(",")}],ArmorItems:[${armour.join(",")}],HandItems:[${held},{}]`,
    `Items:${chestful},Inventory:[${held}],SaddleItem:${stack(null, "saddle", false)},ArmorItem:${stack(null, "iron_horse_armor", false)}`,
    `ChestedHorse:1b,Tame:1b,Saddle:1b,Sitting:1b,Sheared:1b,Color:14b,Size:2,CatType:3,Variant:2,RabbitType:3,Profession:2,Career:1,${trade}`,
    `Owner:"Notch",OwnerUUID:"069a79f4-44e9-4726-a5be-fca90e38aaf5",Health:7.5f,HealF:7.5f,AbsorptionAmount:2f,ActiveEffects:[{Id:1b,Amplifier:1b,Duration:100000}]`,
    `Attributes:[{Name:"generic.maxHealth",Base:30.0d}],Motive:"Kebab",Facing:2b,Direction:2b,ItemRotation:3b,TileX:8,TileY:4,TileZ:8,Fuse:30000s,Block:"minecraft:sand",Time:1,DisplayTile:"minecraft:stone",CustomDisplayTile:1b,DisplayOffset:4`].join(",");
  const variants = minor < 11 ? ["", "Type:1,", "Type:2,", "Type:3,SkeletonType:1b,", "Type:4,IsVillager:1b,Elder:1b,"] : [""];
  let e = 0;
  for (const name of names.entities.filter((n) => !/^(player|fishing_bobber|lightning_bolt|LightningBolt|EnderDragon|ender_dragon|marker)$/i.test(n))) {
    for (const extra of variants) {
      const [x, z] = at(e++, 3, -56, 40, 40);
      await server.command(`summon ${/^[A-Z]/.test(name) ? name : `minecraft:${name}`} ${x} 8 ${z} {${extra}${mob}}`);
    }
  }
  if (me) {
    for (const [i, [slot, item, data]] of ([["hotbar.0", "diamond_sword", 0], ["inventory.3", "written_book", 0], ["armor.head", "leather_helmet", 0], ["enderchest.5", "potion", 8193]] as const).entries()) {
      const tag = `{${sharp},display:{Name:${label}},pages:[${text(i)}],title:"T",author:"A",Potion:"minecraft:swiftness"}`;
      await server.command(minor >= 17 ? `item replace entity ${NAME} ${slot} with minecraft:${item}${tag}` : flat ? `replaceitem entity ${NAME} ${slot} minecraft:${item}${tag}`
        : `replaceitem entity ${NAME} slot.${slot} minecraft:${item} 1 ${data} ${tag}`);
    }
    await server.command(flat ? `effect give ${NAME} minecraft:speed 100000 1` : `effect ${NAME} minecraft:speed 100000 1`);
    await server.command(flat ? `experience add ${NAME} 17 levels` : `xp 17L ${NAME}`);
  }
  await Bun.sleep(8000);
  await server.command("save-all flush");
  await Bun.sleep(3000);
  if (me) { me.stop?.(); (me as any).close?.(); await Bun.sleep(1000); }
  await server.stop();
  writeFileSync(join(dir, "server.log"), server.log.join("\n"));
  console.log(`${release}: ${blocks.length} blocks, ${stacks.length} stacks, ${e} entities summoned in ${dir}`);
}

if (import.meta.main) {
  const [release, dir] = process.argv.slice(2);
  await make(release, dir);
  process.exit(0);
}
