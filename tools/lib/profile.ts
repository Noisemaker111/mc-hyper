// Turns an async-profiler collapsed (-t --sig, itimer) capture into "which stage owns the tick": main-thread CPU ms per
// tick by stage (work done between ticks, e.g. packet handlers, is labelled so: vanilla MSPT does not count it), entity sub-stages, CPU by thread group, top self frames and which code packages (game, loader, mods) own it.
import { readFileSync } from "node:fs";
import { Deobf } from "./deobf.ts";

// Deepest matching rule wins, so the specific stage beats the generic one above it in the stack.
const STAGES: [string, RegExp][] = [
  ["idle: waiting for next tick", /^MinecraftServer\.(waitUntilNextTick|managedBlock|waitForTasks)|^BlockableEventLoop\.(managedBlock|waitForTasks)/],
  ["server tick: other", /^MinecraftServer\.(tickServer|tickChildren)$/],
  ["level tick: other", /^ServerLevel\.tick$/],
  ["entity ticking", /^ServerLevel\.(tickNonPassenger|tickPassenger)$/],
  ["block entities", /^Level\.tickBlockEntities$/],
  ["scheduled block/fluid ticks", /^LevelTicks\.tick$/],
  ["block events", /^ServerLevel\.runBlockEvents$/],
  ["chunk tick: spawning, random ticks", /^ServerChunkCache\.tickChunks$|^NaturalSpawner\./],
  ["chunk system: load/unload, tickets", /^ServerChunkCache\.(tick|runDistanceManagerUpdates|getChunk\w*)$|^DistanceManager\.|^ChunkMap\.(processUnloads|scheduleUnload|promoteChunkMap|runGenerationTasks)|^ChunkHolder\./],
  // ChunkMap.move does both jobs on a player move: its own loop is entity tracking (every tracked entity), and its
  // deeper chunk calls (updateChunkTracking…) win as chunk sending. The MC Hyper agent's tracking sweep (Track 4's
  // request: mchyper/bridge/Track*, generated MchyperTrackOps) replaces stock tracking work, so it counts as tracking.
  ["entity tracking + update packets", /^ChunkMap\.(tick|move)$|^ChunkMap\$TrackedEntity\.|^ServerEntity\.|^mchyper\/bridge\/Track(Store)?\.|(^|[/.$])MchyperTrackOps\./],
  ["chunk sending", /^PlayerChunkSender\.|^ChunkMap\.(updateChunkTracking|playerLoadedChunk|markChunkPendingToSend|updatePlayerPos)|^ClientboundLevelChunkWithLightPacket\.<init>|^ClientboundLevelChunkPacketData\.<init>/],
  ["lighting", /^(ThreadedLevelLightEngine|LevelLightEngine|LightEngine|BlockLightEngine|SkyLightEngine)\./],
  ["packet handling (players)", /^ServerConnectionListener\.tick$|^Connection\.(tick|send\w*)$|^ServerGamePacketListenerImpl\.|^ServerCommonPacketListenerImpl\.|^PacketUtils\./],
  ["player tick", /^ServerPlayer\.(tick|doTick)$|^PlayerList\.tick$/],
  ["saving", /^MinecraftServer\.(saveAllChunks|saveEverything)|^ChunkMap\.(save\w*)|^ChunkSerializer\.|^RegionFile|^NbtIo\.|^IOWorker\./],
  ["commands (bench rcon)", /^Commands\.performCommand$|^RconClient\./],
];
const ENTITY_SUB: [string, RegExp][] = [
  ["AI goals", /^GoalSelector\.|^Goal\.|^WrappedGoal\./],
  ["brain AI (villagers…)", /^Brain\.|^Sensor\.|^Behavior\.|^\w+Sensor\.|^\w+Ai\.\w+/],
  ["pathfinding", /^PathFinder\.|^PathNavigation\.|^\w+NodeEvaluator\./],
  ["movement + block collision", /^Entity\.(move|collide\w*)$|^Shapes\.|^VoxelShape\.|^BlockCollisions\.|^CollisionGetter\.|^AABB\./],
  ["entity-entity push", /^LivingEntity\.pushEntities$|^Entity\.push$/],
  ["entity lookup (getEntities)", /^EntitySectionStorage\.|^LevelEntityGetterAdapter\.|^Level\.getEntities$|^EntitySection\./],
  ["fluid + inside-block checks", /^Entity\.(updateFluidHeightAndDoFluidPushing|updateInWaterStateAndDoFluidPushing|checkInsideBlocks|updateFluidOnEyes)$/],
  ["look/move control", /^(LookControl|MoveControl|JumpControl|BodyRotationControl)\./],
];
const GAME = /^(net\.minecraft|com\.mojang|net\.minecraftforge|cpw|org\.spongepowered|java|jdk|sun|io\.netty|it\.unimi|com\.google|org\.apache|org\.slf4j|org\.objectweb|net\.neoforged|net\.fabricmc|org\.joml)\b/;

export function summariseProfile(file: string, mappings: string | undefined, tsrg: string | undefined, ticks: number, intervalMs: number) {
  const d = new Deobf(mappings, tsrg);
  const stageSamples = new Map<string, number>(), subSamples = new Map<string, number>(), threadSamples = new Map<string, number>();
  const selfMain = new Map<string, number>(), pkgMain = new Map<string, number>();
  let mainTotal = 0, all = 0;
  const out: string[] = [];
  for (const line of readFileSync(file, "utf8").split("\n")) {
    if (!line) continue;
    const sp = line.lastIndexOf(" ");
    const n = Number(line.slice(sp + 1));
    const raw = line.slice(0, sp).split(";");
    const thread = raw[0].startsWith("[") ? raw[0].replace(/ tid=\d+\]$/, "]").replace(/\d+/g, "#") : "[?]";
    const frames = raw.slice(raw[0].startsWith("[") ? 1 : 0).map((f) => d.frame(f));
    out.push(`${thread};${frames.join(";")} ${n}`);
    all += n;
    threadSamples.set(thread, (threadSamples.get(thread) ?? 0) + n);
    if (thread !== "[Server thread]") continue;
    mainTotal += n;
    let stage = "outside tick loop", sub = "";
    let inEntity = false, inTick = false;
    for (const f of frames) {
      if (f.startsWith("MinecraftServer.tickServer")) inTick = true;
      const name = f.replace(/_\[[a-z0-9]\]$/, "");
      for (const [st, re] of STAGES) if (re.test(name)) { stage = st; if (st === "entity ticking") inEntity = true; }
      if (inEntity) for (const [s2, re] of ENTITY_SUB) if (re.test(name)) sub = s2;
    }
    if (!inTick && stage !== "outside tick loop") stage = `between ticks: ${stage}`;
    if (stage === "entity ticking") subSamples.set(sub || "other entity code", (subSamples.get(sub || "other entity code") ?? 0) + n);
    stageSamples.set(stage, (stageSamples.get(stage) ?? 0) + n);
    const leaf = frames[frames.length - 1]?.replace(/_\[[a-z0-9]\]$/, "") ?? "?";
    selfMain.set(leaf, (selfMain.get(leaf) ?? 0) + n);
    // innermost non-game frame owns the sample (mod code), else "game/JDK"
    let owner = "game + loader + JDK";
    for (let i = frames.length - 1; i >= 0; i--) {
      const f = frames[i];
      if (f.includes("$Lambda") || f.startsWith("[")) continue; // lambdas and VM frames belong to their caller
      // A mod's mixin code is merged into the game's class, but Mixin names the method after the mod
      // ("handler$zza000$securitycraft$onUpdate"), so it is the mod's time, not the game's.
      const mixin = f.match(/\.(?:handler|redirect|modify\w*|wrapOperation|wrapWithCondition|localvar)\$\w+?\$([a-z][\w-]*?)\$\w/);
      if (mixin) { owner = `mixin: ${mixin[1]}`; break; }
      const cls = f.slice(0, f.lastIndexOf("."));
      if (cls.includes(".") && !GAME.test(cls)) { owner = cls.split(".").slice(0, 3).join("."); break; }
    }
    pkgMain.set(owner, (pkgMain.get(owner) ?? 0) + n);
  }
  const ms = (s: number) => +((s * intervalMs) / Math.max(1, ticks)).toFixed(3);
  const pctOf = (s: number, tot: number) => +((100 * s) / Math.max(1, tot)).toFixed(1);
  const sorted = (m: Map<string, number>) => [...m.entries()].sort((x, y) => y[1] - x[1]);
  return {
    intervalMs, ticks, samplesAll: all, samplesMain: mainTotal,
    mainCpuMsPerTick: ms(mainTotal),
    stages: sorted(stageSamples).map(([stage, s]) => ({ stage, msPerTick: ms(s), pct: pctOf(s, mainTotal) })),
    entitySub: sorted(subSamples).map(([stage, s]) => ({ stage, msPerTick: ms(s), pct: pctOf(s, mainTotal) })),
    threads: sorted(threadSamples).slice(0, 15).map(([thread, s]) => ({ thread, cpuMsPerTick: ms(s), pctOfAll: pctOf(s, all) })),
    owners: sorted(pkgMain).slice(0, 15).map(([owner, s]) => ({ owner, msPerTick: ms(s), pct: pctOf(s, mainTotal) })),
    topSelf: sorted(selfMain).slice(0, 25).map(([frame, s]) => ({ frame, pct: pctOf(s, mainTotal) })),
    _deobf: out.join("\n") + "\n",
  };
}
