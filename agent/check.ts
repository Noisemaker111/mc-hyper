// Checks discovery manifests against Mojang's official mappings (`bun agent/check.ts MANIFEST.json... [--mappings server.txt] [--intermediary x.tiny]`); mappings only grade the rules, never feed them.
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";

/** What each rule must find, as the official name. Several names = any of them (the class moved or was split between versions). */
export const EXPECTED: Record<string, string[]> = {
  "net.compression-encoder": ["net.minecraft.network.CompressionEncoder", "net.minecraft.network.NettyCompressionEncoder"],
  "net.compression-decoder": ["net.minecraft.network.CompressionDecoder", "net.minecraft.network.NettyCompressionDecoder"],
  "net.server-bootstrap": ["net.minecraft.server.network.ServerConnectionListener", "net.minecraft.network.NetworkSystem"],
  "net.connection": ["net.minecraft.network.Connection", "net.minecraft.network.NetworkManager"],
  "phys.vec3": ["net.minecraft.world.phys.Vec3", "net.minecraft.util.math.Vec3d"],
  "phys.aabb": ["net.minecraft.world.phys.AABB", "net.minecraft.util.math.AxisAlignedBB"],
  "phys.collision-clip": [
    "net.minecraft.world.phys.shapes.VoxelShape", "net.minecraft.world.phys.shapes.Shapes", "net.minecraft.world.phys.AABB",
    "net.minecraft.util.math.AxisAlignedBB", "net.minecraft.world.phys.shapes.ArrayVoxelShape", "net.minecraft.world.phys.shapes.CubeVoxelShape",
    "net.minecraft.world.phys.shapes.SliceShape", "net.minecraft.world.phys.shapes.EmptyVoxelShape",
  ],
  "entity.tracker": ["net.minecraft.server.level.ChunkMap$TrackedEntity", "net.minecraft.entity.EntityTrackerEntry"],
  "tick.loop": ["net.minecraft.server.MinecraftServer"],
  "world.region-file": ["net.minecraft.world.level.chunk.storage.RegionFile", "net.minecraft.world.chunk.storage.RegionFile"],
  "world.chunk-compression": [
    "net.minecraft.world.level.chunk.storage.RegionFileVersion", "net.minecraft.nbt.NbtIo", "net.minecraft.nbt.CompressedStreamTools",
    "net.minecraft.world.chunk.storage.RegionFile",
  ],
};

/** obfuscated → official class names from a ProGuard mapping file (Mojang's client/server .txt). */
export function loadMappings(file: string): Map<string, string> {
  const m = new Map<string, string>();
  for (const line of readFileSync(file, "utf8").split("\n")) {
    if (line.startsWith("#") || line.startsWith(" ") || !line.includes(" -> ")) continue;
    const [official, obf] = line.slice(0, -1).split(" -> ");
    m.set(obf, official);
  }
  return m;
}

/** Fabric's intermediary (tiny v2, official -> intermediary) folded into an official-obf map: intermediary name -> official name. */
export function viaIntermediary(tiny: string, obfToOfficial: Map<string, string>): Map<string, string> {
  const m = new Map<string, string>();
  for (const line of readFileSync(tiny, "utf8").split("\n")) {
    if (!line.startsWith("c\t")) continue;
    const [, obf, inter] = line.split("\t");
    const off = obfToOfficial.get(obf.replace(/\//g, "."));
    if (off) m.set(inter.replace(/\//g, "."), off);
  }
  return m;
}

function guessMappings(manifest: string, json: any): string | undefined {
  const inputs: string[] = json.agent?.inputs ?? [];
  for (const i of inputs) {
    const t = join(i, "..", "server.txt");
    if (existsSync(t)) return t;
  }
  const v = basename(manifest).replace(/\.json$/, "");
  const t = join(homedir(), ".mmt", "packs", "minecraft", v, "server.txt");
  return existsSync(t) ? t : undefined;
}

const args = process.argv.slice(2);
let mappingsArg: string | undefined, tinyArg: string | undefined;
const files: string[] = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--mappings") mappingsArg = args[++i];
  else if (args[i] === "--intermediary") tinyArg = args[++i];
  else files.push(args[i]);
}
let bad = 0;
for (const f of files) {
  const json = JSON.parse(readFileSync(f, "utf8"));
  const mf = mappingsArg ?? guessMappings(f, json);
  let map = mf ? loadMappings(mf) : new Map<string, string>();
  if (tinyArg) map = viaIntermediary(tinyArg, map);
  console.log(`\n${f}  (${mf ? "mappings " + basename(mf) : "no mappings: names as the runtime saw them"})`);
  for (const s of json.subsystems) {
    const found: string[] = (s.found ?? []).map((x: any) => map.get(x.class) ?? x.class);
    const ok = EXPECTED[s.id];
    // Obfuscated names with no mapping (pre-1.14.4 vanilla) can't be graded here; Forge's runtime names can.
    const unnamed = found.some((c) => !c.includes("."));
    // A mod's own class can implement the same subsystem (Lithium's VoxelShapes): listed as "mod", for a human to confirm.
    const wrong = found.filter((c) => !ok?.includes(c) && c.startsWith("net.minecraft."));
    const mods = found.filter((c) => !c.startsWith("net.minecraft."));
    const verdict = s.status !== "found" ? s.status : unnamed ? "unchecked" : wrong.length ? "MISIDENTIFIED" : mods.length ? "ok+mod" : "ok";
    if (verdict === "MISIDENTIFIED") bad++;
    console.log(`  ${verdict.padEnd(14)} ${s.id.padEnd(26)} ${found.join(", ") || "-"}`);
  }
}
if (bad) process.exit(1);
