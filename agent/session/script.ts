// What the recorded player does, one step per tick after joining. Only `session.ts record` runs this; replays send the recorded bytes.
import { Bot } from "../../tools/bot/bot.ts";
import { Writer } from "../../tools/bot/proto.ts";

const X = 0, Y = 200, Z = 0;
const position = (x: number, y: number, z: number) => BigInt.asIntN(64, (BigInt(x & 0x3ffffff) << 38n) | (BigInt(z & 0x3ffffff) << 12n) | BigInt(y & 0xfff));
let sequence = 1000;

export function script(bot: Bot, step: number): "stop" | void {
  const command = (c: string) => bot.send("chat_command", new Writer().str(c));
  const dig = (x: number, y: number, z: number) => { bot.send("block_dig", new Writer().varInt(0).i64(position(x, y, z)).u8(1).varInt(sequence++)); bot.send("arm_animation", new Writer().varInt(0)); };
  const hold = (item: string) => command(`item replace entity @s weapon.mainhand with ${item} 64`);
  const fly = (x: number, z: number) => bot.moveTo(x, Y + 3, z, 90);

  if (step === 0) { bot.send("abilities", new Writer().u8(2)); command(`tp @s ${X}.5 ${Y + 3} ${Z}.5`); command("gamerule doDaylightCycle true"); }
  if (step === 2) { bot.send("abilities", new Writer().u8(2)); command(`fill ${X - 12} ${Y} ${Z - 12} ${X + 12} ${Y} ${Z + 12} minecraft:grass_block`); hold("minecraft:stone"); }
  // A wall and lamps placed by hand, then half of it broken again.
  if (step >= 5 && step < 25) bot.useItemOn(X - 4 + ((step - 5) % 5), Y + Math.floor((step - 5) / 5), Z + 2, 1);
  if (step === 25) hold("minecraft:glowstone");
  if (step >= 27 && step < 32) bot.useItemOn(X - 4 + (step - 27), Y, Z - 2, 1);
  if (step >= 32 && step < 44) dig(X - 4 + ((step - 32) % 5), Y + 4 - Math.floor((step - 32) / 5), Z + 2);
  if (step >= 44 && step < 47) dig(X - 4 + (step - 44), Y + 1, Z - 2);
  // Animals, monsters and dropped items for the tracker.
  const mobs = ["cow", "sheep", "pig", "chicken", "zombie", "skeleton", "villager", "rabbit"];
  if (step >= 47 && step < 77) for (let i = 0; i < 4; i++) { const n = (step - 47) * 4 + i; command(`summon minecraft:${mobs[n % mobs.length]} ${X - 9 + (n * 7) % 19} ${Y + 1} ${Z - 9 + (n * 5) % 19}`); }
  // A crowd of 1024 armor stands, doubled ten times: what a mob farm or a decorated base is to the tracker.
  const stand = "{Tags:[\"crowd\"],NoGravity:1b}";
  if (step === 60) command(`summon minecraft:armor_stand ${X - 16} ${Y + 2} ${Z - 16} ${stand}`);
  if (step >= 61 && step < 71) { const n = step - 61, by = 1 << n % 5; command(`execute at @e[tag=crowd] run summon minecraft:armor_stand ${n < 5 ? `~${by} ~ ~` : `~ ~ ~${by}`} ${stand}`); }
  // Out over new land, a rest, and home again: the land behind is saved, dropped and read back.
  const OUT = 80, FAR = 144, REST = 20, BACK = OUT + FAR + REST, END = BACK + FAR;
  if (step >= OUT && step < OUT + FAR) fly(X + 0.5 + (step - OUT + 1), Z + 0.5);
  if (step === OUT + FAR + 5) command("save-all flush");
  if (step >= BACK && step < END) fly(X + 0.5 + FAR - (step - BACK + 1), Z + 0.5);
  // Back and forth between two known places, as with /home or a waystone: each arrival reads the land there from disk.
  const HOPS = 8, EVERY = 12, HELL = END + HOPS * EVERY;
  if (step >= END && step < HELL && (step - END) % EVERY === 6) command(`tp @s ${((step - END) / EVERY | 0) % 2 ? X : X + FAR + 96}.5 ${Y + 3} ${Z}.5`);
  // The Nether: new terrain of the other kind, and light without a sky.
  if (step === HELL + 5) command("execute in minecraft:the_nether run tp @s 0.5 100 0.5");
  if (step === HELL + 40) return "stop";
}
