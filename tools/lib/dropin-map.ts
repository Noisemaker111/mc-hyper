import { readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";

export type FamilyId =
  | "render-draw"
  | "chunk-meshing"
  | "worldgen-chunks"
  | "lighting"
  | "entity-tick"
  | "block-entity-tick"
  | "fluid-random-tick"
  | "world-io-nbt"
  | "net-protocol"
  | "gc-memory"
  | "client-tick-input"
  | "mod-loader-events"
  | "jvm-runtime"
  | "unclassified";

export interface FamilyDef {
  id: FamilyId;
  title: string;
  side: "client" | "server" | "both" | "jvm";
  description: string;
}

export const FAMILIES: readonly FamilyDef[] = [
  { id: "render-draw", title: "Render & Draw Calls", side: "client", description: "OpenGL/LWJGL/Blaze3D/Sodium/Flywheel rendering, shaders, framebuffers, HUD/GUI draw submission" },
  { id: "chunk-meshing", title: "Chunk Meshing & Models", side: "client", description: "Sodium/vanilla section compilation, quad tessellation, baked models, vertex buffer builds" },
  { id: "worldgen-chunks", title: "Worldgen & Chunk Loading", side: "server", description: "Noise/density terrain gen, biome/feature/structure placement, ChunkMap & ChunkStatusTasks" },
  { id: "lighting", title: "Lighting Engine", side: "both", description: "Block & sky light propagation (LevelLightEngine, LayerLightEngine, ThreadedLevelLightEngine)" },
  { id: "entity-tick", title: "Entity Ticking & AI", side: "both", description: "Entity tick loops, AI brains/goals, pathfinding, physics/collision, spawning, entity tracking" },
  { id: "block-entity-tick", title: "Block Entities & Mod Machines", side: "both", description: "BlockEntity tickers, Create kinetics, Mekanism, AE2 grids/buses, Pipez, Storage drawers/chests" },
  { id: "fluid-random-tick", title: "Block, Fluid & Random Ticks", side: "server", description: "Random block ticks, scheduled block/fluid ticks, LevelTicks, neighbor & shape updates" },
  { id: "world-io-nbt", title: "World Save, NBT & I/O", side: "server", description: "Region/MCA file I/O, chunk serialization, NBT codecs, DFU, zlib/LZ4 compression" },
  { id: "net-protocol", title: "Networking & Packet Codec", side: "both", description: "Netty event loops, packet encode/decode, FriendlyByteBuf, connection & chunk batching" },
  { id: "gc-memory", title: "GC & Memory Pauses", side: "jvm", description: "G1GC stop-the-world pauses, concurrent mark/refine, safepoints, heap/TLAB allocation" },
  { id: "client-tick-input", title: "Client Tick, Audio & Particles", side: "client", description: "Minecraft.tick, ClientLevel tick, particle engine, OpenAL sound engine, input polling" },
  { id: "mod-loader-events", title: "Mod Loader & Event Dispatch", side: "both", description: "NeoForge EventBus, FML/ModLauncher, Mixin hooks, JEI/Jade/Curios/GeckoLib glue" },
  { id: "jvm-runtime", title: "JVM JIT & Runtime Overhead", side: "jvm", description: "HotSpot C1/C2 JIT compilers, classloading, thread park/sleep, JFR/instrumentation" },
  { id: "unclassified", title: "Unclassified", side: "both", description: "Samples not matched by any named family rule" },
];

export const FAMILY_IDS = new Set<string>(FAMILIES.map((f) => f.id));

export interface TickSample {
  seq: number;
  tMs: number;
  durUs: number;
}

export interface FrameSample {
  seq: number;
  tMs: number;
  durUs: number;
}

export interface GcPauseSample {
  seq: number;
  tMs: number;
  durUs: number;
  name: string;
  action: string;
  cause: string;
  beforeMb: number;
  afterMb: number;
}

export type SampleKind = "cpu" | "native" | "alloc" | "lock";
export type ThreadGroup = "server" | "client" | "worker" | "gc" | "jvm";

export interface FoldedStackSample {
  thread: string;
  threadGroup: ThreadGroup;
  kind: SampleKind;
  count: number;
  weight: number; // for cpu/native: count; for alloc: bytes; for lock: durationUs
  frames: string[]; // leaf-first: frames[0] is top of stack
}

export interface TruthMetadata {
  schemaVersion: number;
  recordedAtIso: string;
  packName: string;
  packBase: string;
  modCount: number;
  mods: string[];
  mcVersion: string;
  loader: string;
  javaVersion: string;
  jvmFlags: string[];
  hardware: {
    cpu: string;
    gpu: string;
    ramGb: number;
    os: string;
  };
  bootMs: number;
  liveDurationMs: number;
  renderDistance: number;
  simulationDistance: number;
  resolution: string;
  notes?: string;
}

export interface DropinTruthRecording {
  meta: TruthMetadata;
  ticks: TickSample[];
  frames: FrameSample[];
  gcPauses: GcPauseSample[];
  safepointCount: number;
  safepointTotalUs: number;
  samples: FoldedStackSample[];
}

export interface StatsSummary {
  count: number;
  totalMs: number;
  meanMs: number;
  p50Ms: number;
  p95Ms: number;
  p99Ms: number;
  maxMs: number;
}

export interface HotMethod {
  method: string;
  samples: number;
  pctOfFamily: number;
}

export interface FamilyMetrics {
  id: FamilyId;
  title: string;
  side: FamilyDef["side"];
  cpuSamples: number;
  nativeSamples: number;
  totalActiveSamples: number;
  totalActivePct: number;
  serverSamples: number;
  serverPct: number;
  estServerMsPerTick: number;
  clientSamples: number;
  clientPct: number;
  estClientMsPerFrame: number;
  workerSamples: number;
  workerPct: number;
  gcPauseMs: number;
  gcPctOfWall: number;
  allocBytes: number;
  allocPct: number;
  lockUs: number;
  topMethods: HotMethod[];
  topStacks: Array<{ threadGroup: ThreadGroup; count: number; stack: string[] }>;
}

export interface MapAnalysis {
  meta: TruthMetadata;
  tickStats: StatsSummary;
  frameStats: StatsSummary;
  avgFps: number;
  avgTps: number;
  gcStats: StatsSummary;
  gcPctOfWall: number;
  safepointCount: number;
  safepointTotalMs: number;
  totalActiveSamples: number;
  idleWaitSamples: number;
  totalServerSamples: number;
  totalClientSamples: number;
  totalWorkerSamples: number;
  totalAllocBytes: number;
  classifiedActivePct: number;
  classifiedServerPct: number;
  classifiedClientPct: number;
  classifiedAllocPct: number;
  families: FamilyMetrics[];
}

export const IDLE_WAIT_RE =
  /(WindowsNativeDispatcher\.GetQueuedCompletionStatus0|sun\.nio\.ch\.WEPoll\.wait|sun\.nio\.ch\.EPoll\.wait|sun\.nio\.ch\.KQueue\.poll|sun\.nio\.ch\.Net\.poll|sun\.nio\.fs\.AbstractWatchService|FileWatcher\$FsWatcher|java\.net\.PlainSocketImpl\.socketAccept|java\.net\.DualStackPlainSocketImpl|sun\.nio\.ch\.ServerSocketChannelImpl\.accept|sun\.nio\.ch\.SocketDispatcher\.read0)/;

export function isIdleOsWait(kind: SampleKind, frames: string[]): boolean {
  if (kind !== "native" && kind !== "cpu") return false;
  for (let i = 0; i < Math.min(4, frames.length); i++) {
    if (IDLE_WAIT_RE.test(frames[i])) return true;
  }
  return false;
}

export function classifyThreadGroup(threadName: string): ThreadGroup {
  const t = threadName.toLowerCase();
  if (t.includes("server thread")) return "server";
  if (t.includes("render thread")) return "client";
  if (
    t.startsWith("gc thread") ||
    t.startsWith("g1 ") ||
    t.includes("vm thread") ||
    t.includes("gc ") ||
    t.includes("finalizer") ||
    t.includes("reference handler") ||
    t.includes("cleaner")
  ) {
    return "gc";
  }
  if (
    t.includes("compilerthread") ||
    t.includes("jfr") ||
    t.includes("sweeper") ||
    t.includes("signal dispatcher") ||
    t.includes("attach listener") ||
    t.includes("notification thread") ||
    t.includes("monitor deflation") ||
    t.includes("service thread") ||
    t.includes("dropin-recorder")
  ) {
    return "jvm";
  }
  return "worker";
}

interface FrameRule {
  family: FamilyId;
  pattern: RegExp;
}

// Ordered from most specific subsystem to broader game/mod subsystem.
// Evaluated leaf-to-root on each stack so generic JDK/fastutil helpers inherit the caller's true family.
const FRAME_RULES: readonly FrameRule[] = [
  // GC / memory / safepoint
  { family: "gc-memory", pattern: /^(jdk\.internal\.ref\.|java\.lang\.ref\.|sun\.misc\.Unsafe\.allocate|jdk\.internal\.misc\.Unsafe\.allocate)/i },

  // Lighting
  { family: "lighting", pattern: /(net\.minecraft\.world\.level\.lighting\.|LevelLightEngine|LightEngine|LayerLight|SkyLight|BlockLight|Starlight|LightEventListener|LightSectionStorage|DynamicGraphMinFixedPoint)/ },

  // Chunk meshing / client section compilation / baked models
  {
    family: "chunk-meshing",
    pattern: /(ChunkBuilder|ChunkBuildTask|SectionCompiler|SectionRenderDispatcher|ChunkRenderDispatcher|RenderChunk|RenderSection|MeshBuilder|BlockRenderer|FluidRenderer|ModelBlockRenderer|BakedQuad|BakedModel|QuadLighter|SmoothLightPipeline|FlatLightPipeline|caffeinemc\.mods\.sodium\.client\.(render\.chunk\.compile|render\.chunk\.translucent|model|world\.cloned)|ChunkMesh|VertexBufferWriter|RegionChunkRenderer\.upload|SectionBuilder|net\.fabricmc\.fabric\.impl\.renderer)/,
  },

  // Render & draw calls (OpenGL, LWJGL, Blaze3D, Sodium renderer, Flywheel, ImmediateFast, GUI)
  {
    family: "render-draw",
    pattern: /(org\.lwjgl\.opengl|org\.lwjgl\.glfw|org\.lwjgl\.system\.JNI|com\.mojang\.blaze3d|net\.minecraft\.client\.renderer|net\.minecraft\.client\.gui|net\.caffeinemc\.mods\.sodium\.client\.render|net\.caffeinemc\.mods\.sodium\.client\.gl|dev\.engine_room\.flywheel|net\.raphimc\.immediatelyfast|com\.mojang\.math|RenderSystem|GameRenderer|LevelRenderer|EntityRenderDispatcher|BlockEntityRenderDispatcher|ParticleEngine\.render|GuiGraphics|ShaderInstance|BufferUploader|VertexBuffer|GlStateManager|Window\.updateDisplay|GLFW\.glfwSwapBuffers|nvoglv64|opengl32)/,
  },

  // Worldgen & chunk loading
  {
    family: "worldgen-chunks",
    pattern: /(net\.minecraft\.world\.level\.levelgen|net\.minecraft\.world\.level\.biome|net\.minecraft\.world\.level\.chunk\.status|net\.minecraft\.server\.level\.(ChunkMap|ServerChunkCache|ChunkHolder|GenerationChunkHolder|DistanceManager|ChunkGenerationTask)|net\.minecraft\.world\.level\.chunk\.(ProtoChunk|PalettedContainer|LevelChunkSection)|org\.embeddedt\.modernfix\.world\.gen|twilightforest\.asmhooks\.WorldgenHooks|ChunkGenerator|NoiseChunk|DensityFunction|WorldGenRegion|StructureManager|StructureStart|ConfiguredFeature|PlacedFeature|terrablender|biomeswevegone|ohthetreesyoullgrow|twilightforest\.world)/,
  },

  // World save, NBT & I/O
  {
    family: "world-io-nbt",
    pattern: /(net\.minecraft\.world\.level\.chunk\.storage|net\.minecraft\.world\.level\.storage|net\.minecraft\.nbt|com\.mojang\.serialization|com\.mojang\.datafixers|RegionFile|IOWorker|ChunkSerializer|NbtIo|CompoundTag|java\.util\.zip\.(Deflater|Inflater|GZIP)|net\.jpountz\.lz4|java\.nio\.channels\.FileChannel|sun\.nio\.ch\.FileDispatcher)/,
  },

  // Networking & packet codec
  {
    family: "net-protocol",
    pattern: /(io\.netty\.|net\.minecraft\.network\.|net\.minecraft\.server\.network\.|net\.minecraft\.client\.multiplayer\.ClientCommonPacketListener|ClientPacketListener|ServerGamePacketListener|FriendlyByteBuf|RegistryFriendlyByteBuf|PacketEncoder|PacketDecoder|CompressionEncoder|CompressionDecoder|VarInt|Connection\.tick|ChunkBatchSender)/,
  },

  // Block entities & mod machines/pipes/storage
  {
    family: "block-entity-tick",
    pattern: /(net\.minecraft\.world\.level\.block\.entity|BoundTickingBlockEntity|RebindableTickingBlockEntity|TickingBlockEntity|com\.simibubi\.create\.content|mekanism\.common\.(tile|content\.network|lib\.transmitter)|appeng\.(me|blockentity|parts|crafting)|de\.maxhenkel\.pipez|com\.buuz135\.functionalstorage|net\.p3pp3rf1y\.sophisticated|com\.hollingsworth\.arsnouveau\.common\.block\.tile|com\.blakebr0\.mysticalagriculture\.tileentity)/,
  },

  // Entity ticking, AI, pathfinding, physics, spawning
  {
    family: "entity-tick",
    pattern: /(net\.minecraft\.world\.entity|net\.minecraft\.world\.level\.entity|net\.minecraft\.world\.level\.pathfinder|net\.minecraft\.world\.level\.NaturalSpawner|net\.minecraft\.world\.level\.EntityGetter|net\.minecraft\.world\.level\.CollisionGetter|net\.minecraft\.world\.phys\.shapes|net\.minecraft\.world\.phys\.AABB|twilightforest\.util\.multiparts|EntityTickList|PersistentEntitySectionManager|TrackedEntity|Brain\.tick|GoalSelector|PathNavigation|MoveControl|LookControl|Sensing|LivingEntity|Mob\.serverAiStep|ServerPlayer\.doTick)/,
  },

  // Fluid, random & scheduled block ticks
  {
    family: "fluid-random-tick",
    pattern: /(net\.minecraft\.world\.ticks|net\.minecraft\.world\.level\.material|net\.minecraft\.world\.level\.redstone|ServerLevel\.tickChunk|ServerLevel\.tickFluid|ServerLevel\.tickBlock|BlockBehaviour\.randomTick|FluidState\.tick|FlowingFluid|CollectingNeighborUpdater|InstantNeighborUpdater|Level\.updateNeighbors|BlockStateBase\.updateShape)/,
  },

  // Client tick, audio, particles, input
  {
    family: "client-tick-input",
    pattern: /(net\.minecraft\.client\.sounds|net\.minecraft\.client\.particle|net\.minecraft\.client\.multiplayer\.ClientLevel|net\.minecraft\.client\.MouseHandler|net\.minecraft\.client\.KeyboardHandler|net\.minecraft\.client\.Minecraft\.tick|org\.lwjgl\.openal|SoundEngine|SoundManager|ChannelAccess|ParticleEngine\.tick)/,
  },

  // Mod loader, EventBus, Mixin, JEI/Jade/Curios/GeckoLib/ModernFix
  {
    family: "mod-loader-events",
    pattern: /(net\.neoforged\.bus|net\.neoforged\.fml|net\.neoforged\.neoforge|org\.spongepowered\.asm|cpw\.mods\.|mezz\.jei|snownee\.jade|top\.theillusivec4\.curios|software\.bernie\.geckolib|org\.embeddedt\.modernfix|malte0811\.ferritecore|vazkii\.patchouli|com\.simibubi\.create|mekanism\.|appeng\.|com\.hollingsworth\.arsnouveau|twilightforest\.|com\.blakebr0\.|corgitaco\.)/,
  },

  // Broad Minecraft server/level fallback (after specific subsystems)
  { family: "worldgen-chunks", pattern: /(net\.minecraft\.world\.level\.chunk\.|net\.minecraft\.world\.level\.Level\.getChunk|net\.minecraft\.world\.level\.Level\.getBlockState)/ },
  { family: "entity-tick", pattern: /(net\.minecraft\.server\.level\.ServerLevel\.tick|net\.minecraft\.server\.MinecraftServer\.tickChildren)/ },
  { family: "render-draw", pattern: /(net\.minecraft\.client\.Minecraft\.runTick)/ },
  { family: "world-io-nbt", pattern: /(net\.minecraft\.server\.MinecraftServer\.save|net\.minecraft\.world\.level\.storage)/ },
  { family: "client-tick-input", pattern: /(net\.minecraft\.client\.)/ },
  { family: "entity-tick", pattern: /(net\.minecraft\.server\.|net\.minecraft\.world\.)/ },

  // JVM runtime (JIT, classloading, JFR, instrumentation, thread park)
  {
    family: "jvm-runtime",
    pattern: /(mchyper\.recorder\.|jdk\.jfr\.|sun\.instrument\.|java\.lang\.ClassLoader|jdk\.internal\.loader\.|java\.lang\.invoke\.|jdk\.internal\.reflect\.|java\.util\.concurrent\.locks\.LockSupport\.park|java\.lang\.Thread\.sleep|java\.lang\.Object\.wait)/,
  },
];

// Generic helper & value-accessor frames we walk past leaf-to-root so the calling domain subsystem gets attributed.
const GENERIC_HELPER_RE =
  /^(java\.(util|lang|math|io|nio\.Buffer|nio\.ByteBuffer|nio\.Heap)|it\.unimi\.dsi\.fastutil|com\.google\.common|org\.apache\.commons|org\.joml\.|org\.slf4j\.|org\.apache\.logging\.|net\.minecraft\.core\.(BlockPos|SectionPos|Vec3i|Direction|Holder|IdMap|Registry|MappedRegistry)|net\.minecraft\.util\.(Mth|RandomSource|BitStorage|SimpleBitStorage|ClassInstanceMultiMap)|net\.minecraft\.world\.level\.ChunkPos|net\.minecraft\.world\.level\.block\.state\.(BlockBehaviour\$BlockStateBase|StateHolder)|net\.minecraft\.world\.level\.Level\.dimensionType|malte0811\.ferritecore\.fastmap\.)/;

export function classifyStack(thread: string, kind: SampleKind, frames: string[]): FamilyId {
  const tg = classifyThreadGroup(thread);
  if (tg === "gc") return "gc-memory";
  if (tg === "jvm") return "jvm-runtime";

  // Pass 1: walk leaf-to-root, matching the first non-generic domain frame.
  for (const frame of frames) {
    if (GENERIC_HELPER_RE.test(frame)) continue;
    for (const rule of FRAME_RULES) {
      if (rule.pattern.test(frame)) return rule.family;
    }
  }

  // Pass 2: allow generic frames (e.g. LockSupport.park, FileChannel, zip) if stack was purely JDK/native.
  for (const frame of frames) {
    for (const rule of FRAME_RULES) {
      if (rule.pattern.test(frame)) return rule.family;
    }
  }

  // Pass 3: thread-name attribution when native/JIT frame list is empty (e.g. native GL driver or thread pool).
  const tl = thread.toLowerCase();
  if (tl.includes("render thread")) return "render-draw";
  if (tl.includes("chunk") || tl.includes("sodium") || tl.includes("mesh")) return "chunk-meshing";
  if (tl.includes("io-worker") || tl.includes("region")) return "world-io-nbt";
  if (tl.includes("netty")) return "net-protocol";
  if (tl.includes("sound") || tl.includes("openal")) return "client-tick-input";
  if (tl.includes("worker-main") || tl.includes("worldgen")) return "worldgen-chunks";
  if (tl.includes("server thread")) return "entity-tick";
  if (kind === "native" && frames.length === 0) return "jvm-runtime";

  return "unclassified";
}

export function computeStats(valuesMs: number[]): StatsSummary {
  if (valuesMs.length === 0) {
    return { count: 0, totalMs: 0, meanMs: 0, p50Ms: 0, p95Ms: 0, p99Ms: 0, maxMs: 0 };
  }
  const sorted = [...valuesMs].sort((a, b) => a - b);
  const totalMs = sorted.reduce((acc, v) => acc + v, 0);
  const pct = (p: number) => sorted[Math.min(sorted.length - 1, Math.floor((p / 100) * sorted.length))];
  return {
    count: sorted.length,
    totalMs,
    meanMs: totalMs / sorted.length,
    p50Ms: pct(50),
    p95Ms: pct(95),
    p99Ms: pct(99),
    maxMs: sorted[sorted.length - 1],
  };
}

export function loadTruthRecording(path: string): DropinTruthRecording {
  const raw = readFileSync(path);
  const text = path.endsWith(".gz") ? gunzipSync(raw).toString("utf8") : raw.toString("utf8");
  return JSON.parse(text) as DropinTruthRecording;
}

export function analyzeRecording(rec: DropinTruthRecording): MapAnalysis {
  const tickStats = computeStats(rec.ticks.map((t) => t.durUs / 1000));
  const frameStats = computeStats(rec.frames.map((f) => f.durUs / 1000));
  const gcStats = computeStats(rec.gcPauses.map((g) => g.durUs / 1000));
  const liveMs = Math.max(1, rec.meta.liveDurationMs);
  const avgFps = rec.frames.length / (liveMs / 1000);
  const avgTps = rec.ticks.length / (liveMs / 1000);
  const gcPctOfWall = (gcStats.totalMs / liveMs) * 100;

  interface Accum {
    cpuSamples: number;
    nativeSamples: number;
    serverSamples: number;
    clientSamples: number;
    workerSamples: number;
    allocBytes: number;
    lockUs: number;
    methods: Map<string, number>;
    stacks: Array<{ threadGroup: ThreadGroup; count: number; stack: string[] }>;
  }

  const accMap = new Map<FamilyId, Accum>();
  for (const f of FAMILIES) {
    accMap.set(f.id, {
      cpuSamples: 0,
      nativeSamples: 0,
      serverSamples: 0,
      clientSamples: 0,
      workerSamples: 0,
      allocBytes: 0,
      lockUs: 0,
      methods: new Map(),
      stacks: [],
    });
  }

  let totalActiveSamples = 0;
  let idleWaitSamples = 0;
  let totalServerSamples = 0;
  let totalClientSamples = 0;
  let totalWorkerSamples = 0;
  let totalAllocBytes = 0;

  for (const s of rec.samples) {
    if (isIdleOsWait(s.kind, s.frames)) {
      idleWaitSamples += s.count;
      continue;
    }
    const fam = classifyStack(s.thread, s.kind, s.frames);
    const acc = accMap.get(fam)!;

    if (s.kind === "cpu" || s.kind === "native") {
      if (s.kind === "cpu") acc.cpuSamples += s.count;
      else acc.nativeSamples += s.count;
      totalActiveSamples += s.count;

      if (s.threadGroup === "server") {
        acc.serverSamples += s.count;
        totalServerSamples += s.count;
      } else if (s.threadGroup === "client") {
        acc.clientSamples += s.count;
        totalClientSamples += s.count;
      } else if (s.threadGroup === "worker") {
        acc.workerSamples += s.count;
        totalWorkerSamples += s.count;
      }

      // Attribute top non-generic method (or leaf) for hotspot ranking
      const hotFrame = s.frames.find((fr) => !GENERIC_HELPER_RE.test(fr)) ?? s.frames[0] ?? `<${s.thread}>`;
      acc.methods.set(hotFrame, (acc.methods.get(hotFrame) ?? 0) + s.count);
      if (s.frames.length > 0) {
        acc.stacks.push({ threadGroup: s.threadGroup, count: s.count, stack: s.frames.slice(0, 8) });
      }
    } else if (s.kind === "alloc") {
      acc.allocBytes += s.weight;
      totalAllocBytes += s.weight;
    } else if (s.kind === "lock") {
      acc.lockUs += s.weight;
    }
  }

  const families: FamilyMetrics[] = FAMILIES.map((def) => {
    const acc = accMap.get(def.id)!;
    const active = acc.cpuSamples + acc.nativeSamples;
    const totalActivePct = totalActiveSamples > 0 ? (active / totalActiveSamples) * 100 : 0;
    const serverPct = totalServerSamples > 0 ? (acc.serverSamples / totalServerSamples) * 100 : 0;
    const clientPct = totalClientSamples > 0 ? (acc.clientSamples / totalClientSamples) * 100 : 0;
    const workerPct = totalWorkerSamples > 0 ? (acc.workerSamples / totalWorkerSamples) * 100 : 0;
    const allocPct = totalAllocBytes > 0 ? (acc.allocBytes / totalAllocBytes) * 100 : 0;

    const topMethods: HotMethod[] = [...acc.methods.entries()]
      .sort((a, b) => b[1] - a[1])
      .slice(0, 8)
      .map(([method, samples]) => ({
        method,
        samples,
        pctOfFamily: active > 0 ? (samples / active) * 100 : 0,
      }));

    const topStacks = acc.stacks.sort((a, b) => b.count - a.count).slice(0, 5);

    return {
      id: def.id,
      title: def.title,
      side: def.side,
      cpuSamples: acc.cpuSamples,
      nativeSamples: acc.nativeSamples,
      totalActiveSamples: active,
      totalActivePct,
      serverSamples: acc.serverSamples,
      serverPct,
      estServerMsPerTick: (serverPct / 100) * tickStats.meanMs,
      clientSamples: acc.clientSamples,
      clientPct,
      estClientMsPerFrame: (clientPct / 100) * frameStats.meanMs,
      workerSamples: acc.workerSamples,
      workerPct,
      gcPauseMs: def.id === "gc-memory" ? gcStats.totalMs : 0,
      gcPctOfWall: def.id === "gc-memory" ? gcPctOfWall : 0,
      allocBytes: acc.allocBytes,
      allocPct,
      lockUs: acc.lockUs,
      topMethods,
      topStacks,
    };
  }).sort((a, b) => {
    if (a.id === "unclassified") return 1;
    if (b.id === "unclassified") return -1;
    return b.totalActiveSamples - a.totalActiveSamples;
  });

  const unclass = families.find((f) => f.id === "unclassified")!;
  const classifiedActivePct = totalActiveSamples > 0 ? 100 - unclass.totalActivePct : 100;
  const classifiedServerPct = totalServerSamples > 0 ? 100 - unclass.serverPct : 100;
  const classifiedClientPct = totalClientSamples > 0 ? 100 - unclass.clientPct : 100;
  const classifiedAllocPct = totalAllocBytes > 0 ? 100 - unclass.allocPct : 100;

  return {
    meta: rec.meta,
    tickStats,
    frameStats,
    avgFps,
    avgTps,
    gcStats,
    gcPctOfWall,
    safepointCount: rec.safepointCount,
    safepointTotalMs: rec.safepointTotalUs / 1000,
    totalActiveSamples,
    idleWaitSamples,
    totalServerSamples,
    totalClientSamples,
    totalWorkerSamples,
    totalAllocBytes,
    classifiedActivePct,
    classifiedServerPct,
    classifiedClientPct,
    classifiedAllocPct,
    families,
  };
}

export function formatMapReport(analysis: MapAnalysis, familyFilter?: string): string {
  const lines: string[] = [];
  const m = analysis.meta;
  lines.push(`Hyper MC Drop-In Truth Map — ${m.packName} (${m.modCount} mods, ${m.loader}, MC ${m.mcVersion}, Java ${m.javaVersion})`);
  lines.push(
    `Live window: ${(m.liveDurationMs / 1000).toFixed(1)}s | ` +
      `Server: ${analysis.tickStats.count} ticks (${analysis.avgTps.toFixed(1)} TPS, mean ${analysis.tickStats.meanMs.toFixed(2)}ms, p95 ${analysis.tickStats.p95Ms.toFixed(2)}ms, p99 ${analysis.tickStats.p99Ms.toFixed(2)}ms, max ${analysis.tickStats.maxMs.toFixed(2)}ms)`,
  );
  lines.push(
    `Client: ${analysis.frameStats.count} frames (${analysis.avgFps.toFixed(1)} FPS, mean ${analysis.frameStats.meanMs.toFixed(2)}ms, p95 ${analysis.frameStats.p95Ms.toFixed(2)}ms, p99 ${analysis.frameStats.p99Ms.toFixed(2)}ms, max ${analysis.frameStats.maxMs.toFixed(2)}ms)`,
  );
  lines.push(
    `GC & Safepoints: ${analysis.gcStats.count} GC pauses (total ${analysis.gcStats.totalMs.toFixed(1)}ms = ${analysis.gcPctOfWall.toFixed(2)}% wall, p99 ${analysis.gcStats.p99Ms.toFixed(2)}ms, max ${analysis.gcStats.maxMs.toFixed(2)}ms) | ${analysis.safepointCount} safepoints (${analysis.safepointTotalMs.toFixed(1)}ms)`,
  );
  lines.push(
    `Coverage: ${analysis.classifiedActivePct.toFixed(2)}% active CPU/native | ${analysis.classifiedServerPct.toFixed(2)}% server | ${analysis.classifiedClientPct.toFixed(2)}% client | ${analysis.classifiedAllocPct.toFixed(2)}% alloc (${analysis.totalActiveSamples.toLocaleString()} active samples; ${analysis.idleWaitSamples.toLocaleString()} blocked OS idle-wait samples excluded)`,
  );
  lines.push("");

  if (familyFilter) {
    const fam = analysis.families.find((f) => f.id === familyFilter);
    if (!fam) {
      throw new Error(`Unknown family "${familyFilter}". Valid: ${FAMILIES.map((f) => f.id).join(", ")}`);
    }
    lines.push(`Family: ${fam.id} (${fam.title}) [${fam.side}]`);
    lines.push(`  Active CPU+Native: ${fam.totalActiveSamples} samples (${fam.totalActivePct.toFixed(2)}% of all active time)`);
    lines.push(`  Server thread:     ${fam.serverSamples} samples (${fam.serverPct.toFixed(2)}% server, ~${fam.estServerMsPerTick.toFixed(3)} ms/tick)`);
    lines.push(`  Client thread:     ${fam.clientSamples} samples (${fam.clientPct.toFixed(2)}% client, ~${fam.estClientMsPerFrame.toFixed(3)} ms/frame)`);
    lines.push(`  Worker threads:    ${fam.workerSamples} samples (${fam.workerPct.toFixed(2)}% workers)`);
    lines.push(`  Allocations:       ${(fam.allocBytes / (1024 * 1024)).toFixed(1)} MB sampled (${fam.allocPct.toFixed(2)}%)`);
    if (fam.id === "gc-memory") {
      lines.push(`  GC Pauses:         ${fam.gcPauseMs.toFixed(1)} ms (${fam.gcPctOfWall.toFixed(2)}% of wall)`);
    }
    lines.push("  Top hot methods:");
    for (const hm of fam.topMethods) {
      lines.push(`    - ${hm.samples.toString().padStart(5)} (${hm.pctOfFamily.toFixed(1).padStart(5)}%)  ${hm.method}`);
    }
    return lines.join("\n");
  }

  lines.push(
    `${"Family".padEnd(20)} ${"Side".padEnd(7)} ${"Total%".padStart(7)} ${"Srv%".padStart(7)} ${"ms/t".padStart(7)} ${"Cli%".padStart(7)} ${"ms/f".padStart(7)} ${"Wrk%".padStart(7)} ${"Alloc%".padStart(7)}  Top Hotspot`,
  );
  lines.push("-".repeat(120));
  for (const f of analysis.families) {
    const top = f.topMethods[0]?.method ?? "-";
    lines.push(
      `${f.id.padEnd(20)} ${f.side.padEnd(7)} ${f.totalActivePct.toFixed(2).padStart(6)}% ${f.serverPct.toFixed(2).padStart(6)}% ${f.estServerMsPerTick.toFixed(2).padStart(7)} ${f.clientPct.toFixed(2).padStart(6)}% ${f.estClientMsPerFrame.toFixed(2).padStart(7)} ${f.workerPct.toFixed(2).padStart(6)}% ${f.allocPct.toFixed(2).padStart(6)}%  ${top}`,
    );
  }
  return lines.join("\n");
}
