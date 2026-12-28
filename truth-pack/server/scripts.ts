// What the player of the wider rounds does. Sweeps go over everything a release or a mod registers, by the
// names the running game gives, not over chosen examples; the rest is play every release knows, each command
// said the way that release says it. A step's name is the feature it becomes. Recorder only.
import type { Player } from "./player.ts";
import type { Version } from "./wire.ts";

/** Everything a running server can place, give and summon, asked of it before the round. */
export type Names = { blocks: string[]; items: string[]; mobs: string[]; commands: string[] };
export type Script = (me: Player, names: Names) => Promise<void>;
export const NAME = "StockBot";

/** One release's way of saying a command. Heights are written `@100` (Player.command). */
export class Said {
  readonly flat: boolean;
  constructor(readonly pv: number) { this.flat = pv >= 393; }
  id = (name: string) => (name.includes(":") ? name : `minecraft:${name}`);
  set(x: number, y: number, z: number, name: string, o: { was?: string; data?: number; state?: string; nbt?: string } = {}) {
    if (this.flat) return `setblock ${x} @${y} ${z} ${this.id(name)}${o.state ? `[${o.state}]` : ""}${o.nbt ?? ""}`;
    return `setblock ${x} @${y} ${z} ${this.id(o.was ?? name)} ${o.data ?? 0} replace${o.nbt ? ` ${o.nbt}` : ""}`;
  }
  fill = (x: number, y: number, z: number, X: number, Y: number, Z: number, name: string) => `fill ${x} @${y} ${z} ${X} @${Y} ${Z} ${this.id(name)}`;
  give = (name: string, n = 1) => `give ${NAME} ${this.id(name)} ${n}`;
  /** `at` is `hotbar.0`, `inventory.0` or `armor.head`. */
  put(at: string, name: string, n = 1, data = 0) {
    if (this.pv >= 755) return `item replace entity ${NAME} ${at} with ${this.id(name)} ${n}`;
    return this.flat ? `replaceitem entity ${NAME} ${at} ${this.id(name)} ${n}` : `replaceitem entity ${NAME} slot.${at} ${this.id(name)} ${n} ${data}`;
  }
  stow(x: number, y: number, z: number, slot: number, name: string, n = 1) {
    if (this.pv >= 755) return `item replace block ${x} @${y} ${z} container.${slot} with ${this.id(name)} ${n}`;
    return `replaceitem block ${x} @${y} ${z} ${this.flat ? "" : "slot."}container.${slot} ${this.id(name)} ${n}`;
  }
  summon(name: string, x: number, y: number, z: number, nbt = "{NoAI:1b,Silent:1b}") {
    const old = this.pv < 315 ? OLD_MOBS[name] ?? name.replace(/(^|_)(.)/g, (_, __, c) => c.toUpperCase()) : this.id(name);
    return `summon ${old} ${x} @${y} ${z} ${nbt}`;
  }
  /** Everything but the player. */
  clearMobs = () => `kill @e[type=!${this.pv < 315 ? "Player" : this.flat ? "minecraft:player" : "player"}]`;
  effect = (name: string, seconds: number, level: number) => `effect ${this.flat ? "give " : ""}${NAME} minecraft:${name} ${seconds} ${level}`;
  noEffect = () => (this.flat ? `effect clear ${NAME}` : `effect ${NAME} clear`);
  levels = (n: number) => (this.flat ? `experience add ${NAME} ${n} levels` : `xp ${n}L ${NAME}`);
  sound = (was: string, name: string) => (this.pv < 107 ? `playsound ${was} ${NAME}` : `playsound minecraft:${name} master ${NAME}`);
  rule(name: string, value: string) {
    const now: Record<string, string> = { doMobSpawning: "spawn_mobs", doDaylightCycle: "advance_time", doWeatherCycle: "advance_weather", mobGriefing: "mob_griefing", randomTickSpeed: "random_tick_speed",
      doPatrolSpawning: "spawn_patrols", doTraderSpawning: "spawn_wandering_traders", doInsomnia: "spawn_phantoms", spawnRadius: "respawn_radius", doEntityDrops: "entity_drops", naturalRegeneration: "natural_health_regeneration" };
    return `gamerule ${this.pv >= 774 ? now[name] ?? name : name} ${value}`;
  }
}
const OLD_MOBS: Record<string, string> = { horse: "EntityHorse", mooshroom: "MushroomCow", snow_golem: "SnowMan", iron_golem: "VillagerGolem", magma_cube: "LavaSlime", ocelot: "Ozelot", zombie_pigman: "PigZombie", wither: "WitherBoss",
  minecart: "MinecartRideable", chest_minecart: "MinecartChest", tnt_minecart: "MinecartTNT", furnace_minecart: "MinecartFurnace", hopper_minecart: "MinecartHopper" };
/** A mob's name now, of the one it had before 1.11; any other name as it is. */
export const today = (name: string) => Object.keys(OLD_MOBS).find((k) => OLD_MOBS[k] === name) ?? name.replace(/(?<!^)([A-Z])/g, "_$1").toLowerCase();

const parts = <T>(all: T[], n: number): T[][] => Array.from({ length: Math.ceil(all.length / n) }, (_, i) => all.slice(i * n, i * n + n));
/** Places two apart, so that no block leans on the next. */
const FIELD = Array.from({ length: 64 }, (_, i) => [(i % 8) * 2, (i >> 3) * 2] as const);

async function stage(me: Player, s: Said) {
  for (const c of [s.rule("doMobSpawning", "false"), s.fill(-1, 99, -1, 17, 99, 17, "stone"), s.fill(-1, 100, -1, 17, 112, 17, "air"), `tp ${NAME} 8.5 @100 16.5 180 30`, `gamemode creative ${NAME}`, s.clearMobs(), `clear ${NAME}`]) await me.command(c);
  await me.step("stage-is-built", 900);
}

// Fluids and fire spread (lumisene by a shuffle no seed holds), a portal carries off, and a lectern controller set by command stops Create's own server.
const FLUID = /(^|:)(flowing_|still_)?(water|lava|fire|soul_fire|bubble_column|tnt|air|cave_air|void_air|piston_head|piston_extension|moving_piston|lumisene|end_portal|nether_portal|portal|end_gateway|(repeating_|chain_)?command_block)$|^create:lectern_controller$/;
/** Goes there in hops short enough that stock takes every one: whether it takes more than ten blocks at once depends on
 * where its tick stood. Two hops may still land in one tick. */
async function hop(me: Player, x: number, y: number, z: number) {
  const from = [me.x, me.y, me.z], n = Math.ceil(Math.hypot(x - from[0], y - from[1], z - from[2]) / 6);
  for (let i = 1; i < n; i++) {
    // Over the blocks, not through them.
    me.walk(from[0] + ((x - from[0]) * i) / n, 101.5, from[2] + ((z - from[2]) * i) / n);
    await Bun.sleep(60);
  }
  me.walk(x, y, z);
}

/** Every block, 64 at a time, seen as it stands; `use` also has each clicked with an empty hand. */
async function sweepBlocks(me: Player, s: Said, name: string, blocks: string[], use: boolean) {
  for (const [n, some] of parts(blocks.filter((b) => !FLUID.test(b)), 64).entries()) {
    await me.command(s.fill(-1, 100, -1, 17, 112, 17, "air"));
    await me.command(s.clearMobs());
    await Bun.sleep(60);
    for (const [i, b] of some.entries()) await me.command(s.set(FIELD[i][0], 100, FIELD[i][1], b));
    await me.step(`${name}blocks-${n + 1}-stand`, 400);
    if (!use) continue;
    await me.command(`clear ${NAME}`);
    for (const i of some.keys()) {
      const [x, z] = FIELD[i];
      // Within reach of each in turn.
      await hop(me, x + 0.5, 101.5, z + 1.9);
      me.useOn(x, 100, z, 1);
      await Bun.sleep(50);
      if (me.window) { me.shut(); await Bun.sleep(25); }
    }
    await hop(me, 8.5, 100, 16.5);
    await me.step(`${name}blocks-${n + 1}-are-used`, 400);
  }
  await me.command(s.fill(-1, 100, -1, 17, 112, 17, "air"));
  await me.command(s.clearMobs());
}

/** Every item, 90 at a time, in an open double chest and the player's own slots. */
async function sweepItems(me: Player, s: Said, name: string, items: string[]) {
  await me.command(`clear ${NAME}`);
  await me.command(s.set(7, 100, 14, "chest", { state: "facing=south,type=right", data: 3 }));
  await me.command(s.set(8, 100, 14, "chest", { state: "facing=south,type=left", data: 3 }));
  await Bun.sleep(100);
  me.useOn(8, 100, 14, 3);
  const opened = Date.now();
  await me.step(`${name}chest-opens`, 500);
  for (const [n, some] of parts(items.filter((i) => !/(^|:)air$/.test(i)), 90).entries()) {
    for (const [i, item] of some.entries()) await me.command(i < 54 ? s.stow(i < 27 ? 7 : 8, 100, 14, i % 27, item) : i < 81 ? s.put(`inventory.${i - 54}`, item) : s.put(`hotbar.${i - 81}`, item));
    await me.step(`${name}items-${n + 1}-are-held`, 300);
  }
  // Stock looks again every quarter second after a chest opens who has it open; a close falling on that look is told once or
  // twice as its tick stands, so this one falls halfway between two looks.
  await Bun.sleep((375 - ((Date.now() - opened) % 250)) % 250);
  me.shut();
  // A chest closed as it is taken away is told of or not as stock's tick stands.
  await Bun.sleep(150);
  await me.command(`clear ${NAME}`);
  await me.command(s.fill(7, 100, 14, 8, 100, 14, "air"));
  await me.command(s.clearMobs());
  await Bun.sleep(100);
}

const NOT_SUMMONED = /(^|:)(player|ender_dragon|wither|lightning_bolt|fishing_bobber|item|falling_block|area_effect_cloud|tnt|experience_orb|xp_orb|marker|interaction|.*display|leash_knot|painting|item_frame|glow_item_frame|evoker_fangs|eye_of_ender|firework_rocket|mob|monster|warden|giant)$/i;
async function sweepMobs(me: Player, s: Said, name: string, mobs: string[]) {
  for (const [n, some] of parts(mobs.filter((m) => !NOT_SUMMONED.test(m)), 16).entries()) {
    for (const [i, m] of some.entries()) await me.command(s.summon(m, (i % 4) * 4 + 2.5, 100, (i >> 2) * 3 + 1.5, "{NoAI:1b,Silent:1b,NoGravity:1b}"));
    await me.step(`${name}mobs-${n + 1}-appear`, 500);
    await me.command(s.clearMobs());
    await me.step(`${name}mobs-${n + 1}-are-gone`, 1300);
    await me.command(s.clearMobs());
  }
}

/** The play every release from 1.8 on knows. */
async function playing(me: Player, s: Said) {
  await me.command(s.set(6, 100, 14, "chest", { state: "facing=south", data: 3 }));
  await me.command(s.stow(6, 100, 14, 0, "diamond", 5));
  await me.command(s.stow(6, 100, 14, 13, "bread", 3));
  await me.command(s.set(10, 100, 14, "crafting_table"));
  await me.command(s.set(12, 100, 14, "furnace", { state: "facing=south", data: 3 }));
  await me.command(s.set(4, 100, 14, "lever", { state: "face=floor,facing=north", data: 5 }));
  await me.command(s.set(3, 100, 14, "redstone_lamp"));
  await me.command(s.put("hotbar.0", "stone", 10));
  await me.command(s.put("hotbar.1", "iron_sword"));
  await me.command(s.put("hotbar.2", "bread", 4));
  await me.command(s.put("hotbar.3", "leather_helmet"));
  await me.step("things-are-ready");
  me.hold(0); await Bun.sleep(100);
  me.useOn(8, 99, 14); await me.step("a-block-is-placed");
  me.dig(0, 8, 100, 14); await me.step("creative-breaks-it-at-once");
  me.useOn(4, 100, 14); await me.step("a-lever-lights-a-lamp");
  me.useOn(4, 100, 14); await me.step("and-puts-it-out");
  me.useOn(6, 100, 14, 3); await me.step("a-chest-opens");
  me.click(0); await me.step("its-diamonds-are-picked-up", 400);
  me.click(28); await me.step("and-put-in-the-inventory", 400);
  me.click(13, 0, 1); await me.step("bread-is-sent-over", 400);
  me.shut(); await me.step("the-chest-is-shut", 400);
  me.useOn(10, 100, 14, 3); await me.step("a-crafting-table-opens", 400);
  me.shut(); await Bun.sleep(100);
  me.useOn(12, 100, 14, 3); await me.step("a-furnace-opens", 400);
  me.shut(); await Bun.sleep(100);
  await me.command(`gamemode survival ${NAME}`); await me.step("survival");
  me.hold(0); await Bun.sleep(100);
  me.useOn(8, 99, 14); await me.step("placing-uses-one-up");
  await me.command(s.set(8, 100, 14, "dirt")); await Bun.sleep(150);
  me.dig(0, 8, 100, 14); await Bun.sleep(1300); me.dig(2, 8, 100, 14); await me.step("dirt-is-dug-by-hand", 500);
  me.hold(0); await Bun.sleep(100);
  me.dig(4); await me.step("one-is-thrown");
  await me.command(s.put("hotbar.0", "stone", 2)); await me.step("a-stack-is-replaced", 400);
  me.hold(3); await Bun.sleep(100); me.useHeld(); await me.step("a-helmet-is-put-on");
  await me.command(s.summon("cow", 8.5, 100, 14.5)); await me.step("a-cow-appears");
  me.hold(1); await Bun.sleep(900); me.hit("cow"); me.hit("Cow"); await me.step("a-sword-hurts-it");
  await me.command(s.clearMobs()); await me.step("it-dies", 1500);
  await me.command(s.clearMobs());
  await me.command(s.effect("hunger", 2, 100)); await me.step("hunger-bites", 2600);
  me.hold(2); await Bun.sleep(100); me.useHeld(); await me.step("bread-is-eaten", 2200);
  await me.command(s.effect("speed", 30, 1)); await me.step("speed-is-given");
  await me.command(s.noEffect()); await me.step("and-taken-away");
  await me.command(s.levels(7)); await me.step("levels-are-gained");
  me.type("hello from the player"); await me.step("a-player-speaks");
  me.type("/time set 6000"); await me.step("an-operator-sets-the-time");
  me.type("/nosuchcommand"); await me.step("an-unknown-command-is-refused");
  await me.command("say hello from the console"); await me.step("the-console-speaks");
  await me.command(`tellraw ${NAME} {"text":"told","color":"red"}`); await me.step("raw-text-is-told");
  await me.command(`title ${NAME} title {"text":"Big"}`); await me.step("a-title-is-shown");
  await me.command(s.sound("random.orb", "entity.experience_orb.pickup")); await me.step("a-sound-is-played");
  await me.command("scoreboard objectives add kills dummy"); await me.command("scoreboard objectives setdisplay sidebar kills");
  await me.command(`scoreboard players set ${NAME} kills 3`); await me.step("a-score-is-kept");
  await me.command("weather rain"); await me.step("it-rains"); await me.command("weather clear"); await me.step("it-clears");
  await me.command(`kill ${NAME}`); await me.step("the-player-dies", 800);
  me.respawn(); await me.step("and-comes-back", 1200);
  await me.command(`tp ${NAME} 8.5 @100 16.5 180 30`); await me.step("back-to-the-stage");
}

/** What is left for the second session, after the server was stopped and started. */
async function leave(me: Player, s: Said, extra: string[]) {
  await me.command(s.fill(-1, 100, -1, 17, 112, 17, "air")); await me.command(s.clearMobs()); await me.command(`clear ${NAME}`);
  await me.command(s.set(6, 100, 14, "chest", { state: "facing=south", data: 3 }));
  const held = ["diamond", "bread", "stone", ...extra].slice(0, 27);
  for (const [i, item] of held.entries()) await me.command(s.stow(6, 100, 14, i, item, i < 3 ? i + 2 : 1));
  await me.command(s.put("hotbar.0", "iron_sword")); await me.command(s.put("inventory.4", "bread", 9)); await me.command(s.put("armor.head", "iron_helmet"));
  await me.command(s.levels(4)); await me.command(`gamemode survival ${NAME}`);
  await me.step("things-are-left-behind", 800);
}
export const back: Script = async (me) => {
  await me.step("everything-is-still-there", 1200);
  me.useOn(6, 100, 14, 3); await me.step("the-chest-kept-its-things");
  me.shut(); await me.step("and-shuts", 300);
};

export const vanilla: Script = async (me, names) => {
  const s = new Said(me.v.protocol);
  await stage(me, s);
  await playing(me, s);
  await me.command(`gamemode creative ${NAME}`);
  await sweepBlocks(me, s, "", names.blocks, false);
  await sweepItems(me, s, "", names.items);
  await sweepMobs(me, s, "", names.mobs);
  await leave(me, s, []);
};

const modOf = (name: string) => name.split(":")[0];
export const modded: Script = async (me, names) => {
  const s = new Said(me.v.protocol), added = (l: string[]) => l.filter((n) => modOf(n) !== "minecraft");
  const mods = [...new Set([...added(names.blocks), ...added(names.items), ...added(names.mobs)].map(modOf))].sort();
  await stage(me, s);
  for (const c of names.commands) me.type(`/${c}`), await me.step(`command-${c}`, 300);
  for (const mod of mods) {
    const of = (l: string[]) => l.filter((n) => modOf(n) === mod);
    if (of(names.blocks).length) await sweepBlocks(me, s, `${mod}-`, of(names.blocks), true);
    if (of(names.items).length) await sweepItems(me, s, `${mod}-`, of(names.items));
    if (of(names.mobs).length) await sweepMobs(me, s, `${mod}-`, of(names.mobs));
  }
  await leave(me, s, mods.flatMap((m) => names.items.filter((n) => modOf(n) === m).slice(0, 2)));
  const kept = mods.flatMap((m) => names.blocks.filter((n) => modOf(n) === m && !FLUID.test(n)).slice(0, 3)).slice(0, 40);
  for (const [i, b] of kept.entries()) await me.command(s.set(FIELD[i][0], 100, FIELD[i][1], b));
  await me.step("modded-blocks-are-left-behind");
};

/** What people install plugins for, one after another: their commands, what they stop and change of play, and who may do what. */
export const plugins: Script = async (me) => {
  const s = new Said(me.v.protocol), type = async (name: string, ...lines: string[]) => { for (const l of lines) { me.type(l); await Bun.sleep(150); } await me.step(name, 700); };
  const place = async (name: string, x: number, z: number) => { me.useOn(x, 99, z); await me.step(name); };
  await stage(me, s);
  await type("the-plugins-are-listed", "/plugins");
  // LuckPerms: permissions.
  await me.command(`deop ${NAME}`); await me.command(`gamemode survival ${NAME}`); await me.step("no-longer-an-operator");
  await type("luckperms-a-command-is-not-allowed", "/gamemode creative");
  await me.command(`lp user ${NAME} permission set minecraft.command.gamemode true`); await me.step("luckperms-the-console-allows-it", 900);
  await type("luckperms-now-it-is", "/gamemode creative");
  await me.command("lp creategroup builders"); await me.command("lp group builders permission set worldedit.* true"); await me.command(`lp user ${NAME} parent add builders`); await me.step("luckperms-a-group-is-joined", 900);
  // WorldEdit: by a member of that group.
  await type("worldedit-a-region-is-set", "//pos1 2,100,2", "//pos2 5,102,5", "//set stone");
  await type("worldedit-is-replaced", "//replace stone oak_planks");
  await type("worldedit-walls", "//walls glass");
  await type("worldedit-is-undone", "//undo 2");
  await type("worldedit-is-copied", "//copy", "//paste -o");
  await type("worldedit-a-sphere", "//sphere glass 2");
  await type("worldedit-is-counted", "//size", "//count stone");
  await type("worldedit-gives-its-wand", "//wand");
  me.dig(0, 2, 99, 14); await me.step("worldedit-the-wand-marks-a-corner"); me.useOn(4, 99, 14); await me.step("worldedit-and-the-other");
  await me.command(s.fill(-1, 100, -1, 17, 112, 17, "air")); await me.command(`op ${NAME}`); await me.command(`clear ${NAME}`); await me.step("the-stage-is-cleared");
  // WorldGuard: a protected place.
  await type("worldguard-a-region-is-made", "//pos1 6,99,12", "//pos2 10,104,15", "/rg define spot", "/rg flag spot greeting Welcome");
  await type("worldguard-tells-of-it", "/rg info spot");
  await me.command(s.put("hotbar.0", "stone", 20)); await me.command(`deop ${NAME}`); await me.command(`gamemode survival ${NAME}`); me.hold(0); await me.step("a-visitor-with-stones");
  await place("worldguard-stops-a-visitor-building", 8, 14); await place("worldguard-not-outside-it", 12, 14);
  me.walk(8.5, 100, 14.5); await me.step("worldguard-greets-who-enters"); me.walk(8.5, 100, 16.5); await Bun.sleep(100);
  await me.command(`op ${NAME}`); await type("worldguard-is-removed", "/rg remove spot"); await me.command(`deop ${NAME}`);
  await place("and-anyone-builds-there", 8, 14);
  await me.command(`op ${NAME}`);
  // CoreProtect: who did it.
  await type("coreprotect-inspects", "/co inspect"); me.dig(0, 8, 100, 14); await me.step("coreprotect-tells-who-placed-it", 1200); await type("coreprotect-stops-inspecting", "/co inspect");
  await type("coreprotect-looks-up", `/co lookup user:${NAME} time:1h action:+block`);
  await type("coreprotect-rolls-back", `/co rollback user:${NAME} time:1h radius:10`); await me.step("coreprotect-took-it-away", 1200);
  // GriefPrevention.
  await me.command(s.fill(6, 100, 12, 13, 104, 15, "air")); await me.command(s.put("hotbar.1", "chest")); me.hold(1); await Bun.sleep(100);
  await place("griefprevention-a-first-chest-claims-the-land", 8, 13);
  await type("griefprevention-lists-claims", "/claimslist"); await type("griefprevention-trusts", "/trust someone"); await type("griefprevention-abandons", "/abandonclaim");
  await type("multiverse-lists-worlds", "/mv list"); await type("multiverse-tells-where", "/mv who");
  await type("placeholderapi-lists", "/papi list"); await type("placeholderapi-parses", "/papi parse me %nothing_here%");
  await type("sethome-keeps-a-place", "/sethome base"); me.walk(3.5, 100, 9.5); await type("sethome-goes-back", "/home base");
  await type("tpa-to-nobody", "/tpa Nobody");
  // VeinMiner: a whole vein with one stone.
  for (const [x, y] of [[8, 100], [9, 100], [8, 101], [9, 101]]) await me.command(s.set(x, y, 14, "iron_ore"));
  await me.command(s.put("hotbar.0", "diamond_pickaxe")); await me.command(`gamemode survival ${NAME}`); await me.step("a-vein-and-a-pickaxe");
  me.hold(0); me.crouch(true); await Bun.sleep(150); me.dig(0, 8, 100, 14); await Bun.sleep(1200); me.dig(2, 8, 100, 14); await me.step("veinminer-breaks-the-vein", 1000); me.crouch(false);
  await type("itemedit-names", "/itemedit rename &cPick"); await type("itemedit-writes-below", "/itemedit lore add First line"); await type("itemedit-enchants", "/itemedit enchant efficiency 5"); await type("itemedit-hides", "/itemedit hide HIDE_ENCHANTS true");
  await type("chunky-is-told", "/chunky center 8 8", "/chunky radius 16", "/chunky selection");
  await type("tab-reloads", "/tab reload");
  await type("minimotd-answers", "/minimotd about");
  await me.command(`gamemode creative ${NAME}`); await me.command("save-all"); await me.step("everything-is-saved", 1500);
};
export const pluginsBack: Script = async (me) => {
  const type = async (name: string, line: string) => { me.type(line); await me.step(name, 900); };
  await me.step("back-with-plugins", 1500);
  await type("home-is-kept", "/home base");
  await me.command(`deop ${NAME}`); await me.command(`gamemode survival ${NAME}`); await me.step("a-visitor-again");
  await type("the-permission-is-kept", "/gamemode creative"); await type("the-group-is-kept", "//size");
};

export function namesFrom(v: Version): Names {
  return { blocks: v.data.blocks.map((b) => b[0]), items: Object.values(v.data.items), mobs: [...new Set([...Object.values(v.data.entities), ...Object.values(v.data.objects)])], commands: [] };
}
