// Tracking stage with the patch's own frames counted as tracking (profile.ts files them under "chunk sending"): main-thread ms per tick and per wall-second, for bench profiles.
//   bun agent/stage.ts RUN_ID...   (reads .runs/runs/<id>/profile.deobf.collapsed and results/<id>.jsonl)
import { readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
const ROOT = join(import.meta.dir, "..");
const TRACK = /^ChunkMap\$TrackedEntity\.|^ServerEntity\.|^mchyper\/bridge\/Track|MchyperTrackOps|^mchyper\/bridge\/(SeenSet|IdMap)/;
for (const id of process.argv.slice(2)) {
  const runs = [join(ROOT, ".runs", "runs", id), ...["t3-0c76b7e2-8188d09feb82678c"].map((w) => join(ROOT, "..", w, ".runs", "runs", id))];
  const dir = runs.find((d) => existsSync(join(d, "profile.deobf.collapsed")));
  if (!dir) { console.log(`${id}: no profile`); continue; }
  const lines = readFileSync(join(ROOT, "results", id + ".jsonl"), "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  const s = lines.find((l) => l.type === "summary"), p = lines.find((l) => l.type === "profile"), run = lines.find((l) => l.type === "run");
  let track = 0, move = 0, chunkSend = 0, main = 0;
  for (const line of readFileSync(join(dir, "profile.deobf.collapsed"), "utf8").split("\n")) {
    if (!line.startsWith("[Server thread")) continue;
    const sp = line.lastIndexOf(" "), n = Number(line.slice(sp + 1)), fr = line.slice(0, sp).split(";");
    main += n;
    const mi = fr.findIndex((f) => /^ChunkMap\.(move|tick)$/.test(f));
    if (mi >= 0 && fr.slice(mi).some((f) => TRACK.test(f))) track += n;
    else if (fr.some((f) => /^PlayerChunkSender\.|^ChunkMap\.(updateChunkTracking|playerLoadedChunk|markChunkPendingToSend|updatePlayerPos)|LevelChunkWithLightPacket\.<init>/.test(f))) chunkSend += n;
    if (mi >= 0 && /move/.test(fr[mi])) move += n;
  }
  const t = p.ticks, wall = run.measureS;
  const f = (n: number) => `${(n / t).toFixed(0)} ms/tick, ${(n / wall / 10).toFixed(1)}% of a core`;
  console.log(`${id}  TPS ${s.tps}  main ${(main / t).toFixed(0)} ms/tick\n  tracking (incl. patch frames): ${f(track)}\n  ChunkMap.move total: ${f(move)}\n  real chunk sending: ${f(chunkSend)}`);
}
