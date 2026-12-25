// What a stopped server left on disk, as facts: the script's own chunk above y 190, the player and the world's settings.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync, inflateSync } from "node:zlib";
import { canon, fileNbt, unordered, type Nbt } from "../truth-pack/server/facts.ts";

type Tag = { [k: string]: Nbt };

/** Chunk 0, 0 of a region folder. */
function chunk(dir: string): Tag | undefined {
  const path = join(dir, "r.0.0.mca");
  if (!existsSync(path)) return;
  const file = readFileSync(path), at = file.readUIntBE(0, 3) * 4096;
  if (!at) return;
  const body = file.subarray(at + 5, at + 4 + file.readUInt32BE(at));
  return fileNbt(file[at + 4] === 2 ? inflateSync(body) : file[at + 4] === 1 ? gunzipSync(body) : body);
}

export function saved(world: string): Map<string, string> {
  const out = new Map<string, string>();
  const c = chunk(join(world, "region"));
  for (const s of (c?.sections ?? []) as Tag[]) {
    if ((s.Y as number) !== 12) continue; // y 192 to 207
    const states = s.block_states as { palette: Nbt[]; data?: string[] };
    const palette = states.palette.map(canon), bits = Math.max(4, Math.ceil(Math.log2(palette.length))), per = Math.floor(64 / bits);
    for (let i = 0; i < 4096; i++) {
      const v = states.data ? Number((BigInt.asUintN(64, BigInt(states.data[Math.floor(i / per)])) >> BigInt((i % per) * bits)) & ((1n << BigInt(bits)) - 1n)) : 0;
      if (palette[v] !== '{Name:"minecraft:air"}') out.set(`blocks ${i & 15} ${192 + (i >> 8)} ${(i >> 4) & 15}`, palette[v]);
    }
  }
  for (const e of (c?.block_entities ?? []) as Tag[]) if ((e.y as number) > 190) out.set(`block-entities ${e.x} ${e.y} ${e.z}`, canon(e));
  const players = join(world, "playerdata");
  for (const name of existsSync(players) ? readdirSync(players).filter((n) => n.endsWith(".dat")) : [])
    for (const [k, v] of Object.entries(fileNbt(readFileSync(join(players, name))))) out.set(`player ${k}`, k === "attributes" ? unordered(canon(v)) : canon(v));
  if (existsSync(join(world, "level.dat"))) for (const [k, v] of Object.entries(fileNbt(readFileSync(join(world, "level.dat"))).Data as Tag)) out.set(`level ${k}`, canon(v));
  return out;
}
