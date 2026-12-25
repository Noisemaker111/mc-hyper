// Plays a real 1.21.1 server folder with Mojang's own client code and no window (StockClient.java),
// restarts MC Hyper, plays it back, then opens the world MC Hyper saved in the stock server and
// compares what the same client sees on both.
//   bun stock-client.ts <server folder> <mchyper-blood> <mojang-named 1.21.1 jar> [suite]
// Each suite is one round that fits under two minutes; the table in README.md says what each covers:
// `play`, `move`, `craft`, `smith`, `books`, `gear`, `mobs`, `blows`, `shield`, `hands`, `linger`, `crossbow`, `trident`, `comparator`, `survival`, `village`, `nether`, `end`, `portal`, `duo`, `rules`, `flat`, `light`.
// The folder is a stock 1.21.1 server folder with `world`, `libraries` and `versions`; only copies
// of it are served. The work directory is printed and keeps the logs and dumps; the copied server
// folders are deleted when the run ends, however it ends.
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { deflateSync, inflateSync } from "node:zlib";

const [folder, binary, named] = process.argv.slice(2, 5).map((p) => resolve(p));
const suite = process.argv[5] ?? "play";
if (!folder || !binary || !named) throw new Error("usage: bun stock-client.ts <server folder> <mchyper-blood> <named jar>");
const serverJar = join(folder, "versions/1.21.1/server-1.21.1.jar");
for (const p of [folder, binary, named, serverJar]) if (!existsSync(p)) throw new Error(`missing ${p}`);

const jars = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? jars(join(dir, e.name)) : e.name.endsWith(".jar") ? [join(dir, e.name)] : [],
  );
const classpath = [named, ...jars(join(folder, "libraries")), serverJar].join(":");

const began = Date.now();
const elapsed = () => `[${((Date.now() - began) / 1000).toFixed(1)}s]`;
const work = mkdtempSync(join(tmpdir(), "stock-client-"));
console.log(`work ${work}`);

// The client is compiled once per source into a jar, both JVMs keep their loaded classes in an
// archive beside it, and neither compiles beyond the quick tier: a round is too short to earn the
// optimizing compiler back, and most of it is otherwise Minecraft starting up.
const source = join(import.meta.dir, "StockClient.java");
const caches = join(homedir(), ".cache/mchyper-stockclient");
const cache = join(caches, Bun.hash(readFileSync(source, "utf8") + classpath).toString(36));
const clientJar = join(cache, "client.jar");
if (!existsSync(clientJar)) {
  mkdirSync(cache, { recursive: true });
  const javac = Bun.spawnSync(["javac", "-nowarn", "-d", join(work, "classes"), "-cp", classpath, source]);
  if (javac.exitCode !== 0) throw new Error(`StockClient.java does not compile:\n${javac.stderr}`);
  const jar = Bun.spawnSync(["jar", "cf", `${clientJar}.${process.pid}`, "-C", join(work, "classes"), "."]);
  if (jar.exitCode !== 0) throw new Error(`jar failed:\n${jar.stderr}`);
  renameSync(`${clientJar}.${process.pid}`, clientJar);
}
// Stock's server keeps its archive when only the client changed.
const serverArchive = join(caches, `server-${Bun.hash(classpath).toString(36)}.jsa`);
const jvm = (archive: string, heap: string) => [
  "java", heap, "-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1", "-XX:+AutoCreateSharedArchive", `-XX:SharedArchiveFile=${archive}`, "-Xlog:cds=off",
];

const copies: string[] = [];
const servers: { kill: (signal?: NodeJS.Signals) => void }[] = [];
process.on("exit", () => {
  for (const s of servers) s.kill("SIGKILL");
  for (const dir of [...copies, join(work, "classes")]) rmSync(dir, { recursive: true, force: true });
});

const PASSWORD = "oracle";
const freePort = () => {
  const s = Bun.listen({ hostname: "127.0.0.1", port: 0, socket: { data() {} } });
  const { port } = s;
  s.stop(true);
  return port;
};

function copy(name: string, world = join(folder, "world"), extra: Record<string, string> = {}): string {
  const dir = join(work, name);
  copies.push(dir);
  cpSync(folder, dir, { recursive: true, filter: (p) => p !== join(folder, "world") });
  if (world) cpSync(world, join(dir, "world"), { recursive: true });
  const set: Record<string, string> = {
    "view-distance": "5", "simulation-distance": "5", difficulty: "peaceful", gamemode: "survival",
    "spawn-protection": "0", "online-mode": "false", "enable-rcon": "true", "rcon.password": PASSWORD,
    "server-ip": "127.0.0.1", "broadcast-rcon-to-ops": "false", "enforce-secure-profile": "false",
    ...extra,
  };
  const file = join(dir, "server.properties");
  const lines = readFileSync(file, "utf8").split("\n").filter((l) => !(l.split("=")[0] in set) && !/^(server-port|rcon\.port)=/.test(l));
  writeFileSync(file, [...lines, ...Object.entries(set).map(([k, v]) => `${k}=${v}`), ""].join("\n"));
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  return dir;
}

type Server = { port: number; rcon: number; stop: () => Promise<void> };

async function start(kind: "ours" | "stock", dir: string, log: string): Promise<Server> {
  const port = freePort();
  const rcon = freePort();
  const out = join(work, log);
  const file = join(dir, "server.properties");
  writeFileSync(file, `${readFileSync(file, "utf8").replace(/^(server-port|rcon\.port)=.*\n/gm, "")}server-port=${port}\nrcon.port=${rcon}\n`);
  const cmd = kind === "ours"
    ? [binary, "--pack", dir, "--host", "127.0.0.1", "--port", String(port), "--rcon-port", String(rcon), "--rcon-password", PASSWORD]
    : [...jvm(serverArchive, "-Xmx2G"), "-cp", [...jars(join(folder, "libraries")), serverJar].join(":"), "net.minecraft.server.Main", "nogui"];
  const proc = Bun.spawn(cmd, { cwd: dir, stdin: "ignore", stdout: Bun.file(out), stderr: Bun.file(`${out}.err`) });
  servers.push(proc);
  const ready = kind === "ours" ? /READY / : /RCON running on/;
  const deadline = Date.now() + 90_000;
  while (!(existsSync(out) && ready.test(readFileSync(out, "utf8")))) {
    if (proc.exitCode !== null || Date.now() > deadline) throw new Error(`${kind} did not start, see ${out}`);
    await Bun.sleep(50);
  }
  console.log(`${elapsed()} ${kind} ready: ${log}`);
  return {
    port, rcon,
    stop: async () => {
      proc.kill("SIGTERM");
      const code = await Promise.race([proc.exited, Bun.sleep(40_000).then(() => null)]);
      if (code === null) throw new Error(`${kind} did not stop, see ${out}`);
    },
  };
}

let failed = false;
const clientCmd = (server: Server, mode: string, dump: string, name?: string) => [
  ...jvm(join(cache, "client.jsa"), "-Xmx1G"), "-cp", `${clientJar}:${classpath}`, "StockClient",
  String(server.port), String(server.rcon), PASSWORD, mode, join(work, dump), ...(name ? [name] : []),
];

function report(mode: string, dump: string, code: number | null, text: string, err: string) {
  console.log(`\n== ${dump} ${elapsed()}`);
  writeFileSync(join(work, `${dump}.log`), text + err);
  // Minecraft's logging takes over stdout once it has started, so its prefix comes off first.
  const said = text.split("\n").map((l) => l.replace(/^\[[\d:]+\] \[[^\]]*\]: \[STDOUT\]: /, ""));
  console.log(said.filter((l) => /^(ok |FAIL|RESULT|     )/.test(l) || l.includes("Exception")).join("\n"));
  if (code !== 0) failed = true;
  if (!text.includes("RESULT ")) throw new Error(`the client died in ${mode}:\n${(text + err).slice(-3000)}`);
}

async function client(server: Server, mode: string, dump: string, name?: string) {
  const proc = Bun.spawn(clientCmd(server, mode, dump, name), { cwd: work, stdout: "pipe", stderr: "pipe", timeout: 100_000 });
  const out = new Response(proc.stdout).text(), err = new Response(proc.stderr).text();
  const code = await proc.exited;
  report(mode, dump, code, await out, await err);
  return code === 0;
}

/** Two clients on one server at the same time: the builder and the watcher. */
async function pair(server: Server, kind: string) {
  const passed = await Promise.all([["duo-a", "StockBot"], ["duo-b", "StockPal"]].map(([mode, name]) => client(server, mode, `${kind}-${mode}.txt`, name)));
  return passed.every(Boolean);
}

// Stock does the same thing every time, so its side of a round is recorded once and replayed: what
// its session wrote is kept under everything that could change it (this harness, the client, the
// jars and the world), and only MC Hyper's side runs again. A failing session records nothing.
const recordings = join(cache, "stock", Bun.hash(
  readFileSync(import.meta.path, "utf8") + folder + Bun.hash(readFileSync(join(folder, "world/level.dat"))),
).toString(36));

async function stockSide(dumps: string[], session: () => Promise<boolean>) {
  const kept = join(recordings, suite);
  if (existsSync(join(kept, "passed"))) {
    for (const dump of dumps) cpSync(join(kept, dump), join(work, dump));
    console.log(`${elapsed()} stock replayed from its recording`);
    return;
  }
  if (!(await session())) return;
  mkdirSync(kept, { recursive: true });
  for (const dump of dumps) cpSync(join(work, dump), join(kept, dump));
  // The session itself, for replay.ts.
  for (const name of readdirSync(work).filter((n) => n.endsWith(".trace") && n.includes("stock"))) cpSync(join(work, name), join(kept, name));
  writeFileSync(join(kept, "folder"), folder);
  writeFileSync(join(kept, "passed"), "");
}

/** The same session on each server at once, stock's replayed once it has been recorded. */
async function both(dumps: string[], session: (kind: "stock" | "ours") => Promise<boolean>) {
  // On a loaded host the two sides of a round's first run do not fit its clock together:
  // ONLY=stock records stock's side, ONLY=ours runs MC Hyper's and compares nothing.
  const only = process.env.ONLY;
  if (only === "ours") await session("ours");
  else if (only === "stock") await stockSide(dumps, () => session("stock"));
  else await Promise.all([stockSide(dumps, () => session("stock")), session("ours")]);
  if (only) process.exit(failed ? 1 : 0);
}

/** Lines the two dumps disagree on, by the key in front of each value. */
function compare(what: string, a: string, b: string, keyWords: (line: string) => number, onlyA = false, only = /./) {
  const load = (name: string) => {
    const map = new Map<string, string>();
    for (const line of readFileSync(join(work, name), "utf8").split("\n").filter((l) => l && only.test(l))) {
      const words = line.split(" ");
      const n = keyWords(line);
      map.set(words.slice(0, n).join(" "), words.slice(n).join(" "));
    }
    return map;
  };
  const left = load(a), right = load(b);
  // The two servers stream differently shaped views, so the world is compared where both sent it.
  const keys = onlyA ? [...left.keys()].filter((k) => right.has(k)) : [...new Set([...left.keys(), ...right.keys()])];
  if (onlyA) console.log(`\n${left.size - keys.length} lines only MC Hyper sent, ${right.size - keys.length} only stock sent`);
  const differ = keys.filter((k) => left.get(k) !== right.get(k));
  console.log(`\n== ${what}: ${keys.length - differ.length}/${keys.length} equal`);
  for (const k of differ.slice(0, 25)) console.log(`  ${k}: ${describe(left.get(k), right.get(k))}`);
  if (differ.length || !keys.length) failed = true;
}

/** Two values side by side; for chunk sections only the block counts that differ. */
function describe(a = "-", b = "-") {
  const counts = (v: string) => {
    const body = /\{(.*)\}$/.exec(v)?.[1];
    return body === undefined ? null : new Map([...body.matchAll(/(\w+(?:\[[^\]]*\])?)=(\d+)(?:, |$)/g)].map((m) => [m[1], Number(m[2])]));
  };
  const left = counts(a), right = counts(b);
  if (!left || !right) return `${a} | ${b}`;
  const names = [...new Set([...left.keys(), ...right.keys()])].filter((n) => left.get(n) !== right.get(n));
  if (!names.length) return "same blocks in different places";
  return names.slice(0, 6).map((n) => `${n} ${left.get(n) ?? 0}/${right.get(n) ?? 0}`).join(", ");
}

const sectionKey = () => 5;
const stateKey = (line: string) =>
  /^(block|sign|light) /.test(line) ? 4 : /^(inventory|chest\w*|furnace|lectern) /.test(line) ? 2 : 1;

/** A dump without what only a freshly streamed chunk can be asked: its light, and where the rooms are. */
function unlit(name: string) {
  const out = `unlit.${name}`;
  writeFileSync(join(work, out), readFileSync(join(work, name), "utf8").split("\n").filter((l) => !/^(light |origin_|login )/.test(l)).join("\n"));
  return out;
}

function complaints(log: string) {
  const lines = readFileSync(join(work, log), "utf8").split("\n").filter((l) => /\/(WARN|ERROR)\]/.test(l));
  console.log(`stock server warnings while reopening: ${lines.length}`);
  for (const l of lines.slice(0, 10)) console.log(`  ${l.slice(0, 220)}`);
}

/** Clears `isLightOn` in every stored chunk, so whoever loads it has to light it. */
function unlight(regions: string) {
  if (!existsSync(regions)) return;
  const tag = Buffer.from("\x01\x00\x09isLightOn", "latin1");
  for (const name of readdirSync(regions).filter((n) => n.endsWith(".mca"))) {
    const file = readFileSync(join(regions, name));
    if (file.length < 8192) continue;
    const header = Buffer.from(file.subarray(0, 8192));
    const chunks: Buffer[] = [];
    let sector = 2;
    for (let i = 0; i < 1024; i++) {
      const at = header.readUIntBE(i * 4, 3) * 4096;
      header.writeUInt32BE(0, i * 4);
      if (!at) continue;
      const body = file.subarray(at + 5, at + 4 + file.readUInt32BE(at));
      if (file[at + 4] !== 2) throw new Error(`${name}: chunk ${i} is not zlib`);
      const nbt = inflateSync(body);
      const lit = nbt.indexOf(tag);
      if (lit >= 0) nbt[lit + tag.length] = 0;
      const packed = deflateSync(nbt);
      const out = Buffer.alloc(Math.ceil((packed.length + 5) / 4096) * 4096);
      out.writeUInt32BE(packed.length + 1, 0);
      out[4] = 2;
      packed.copy(out, 5);
      header.writeUInt32BE(((sector << 8) | (out.length / 4096)) >>> 0, i * 4);
      sector += out.length / 4096;
      chunks.push(out);
    }
    writeFileSync(join(regions, name), Buffer.concat([header, ...chunks]));
  }
}

async function light() {
  await both(["unlit-stock.txt"], async (kind) => {
    const dir = copy(`unlit-${kind}`);
    unlight(join(dir, "world/region"));
    const server = await start(kind, dir, `unlit-${kind}.log`);
    // A second join: stock lights in the background, and saved water and lava have run by then.
    const ok = (await client(server, "settle", `settle-${kind}.txt`)) && (await client(server, "world", `unlit-${kind}.txt`));
    await server.stop();
    return ok;
  });
  compare("unlit world, lit by MC Hyper against lit by stock", "unlit-ours.txt", "unlit-stock.txt", sectionKey, true, /^section \S+ \S+ \S+ (sky|block)light /);
}

// The untouched world as each server streams it, then walking, sprinting and jumping on it.
async function move() {
  await both(["world-stock.txt"], async (kind) => {
    const server = await start(kind, copy(`move-${kind}`), `move-${kind}.log`);
    // The world is read by a second join, once its saved water and lava have run.
    const seen = (await client(server, "settle", `settle-${kind}.txt`)) && (await client(server, "world", `world-${kind}.txt`));
    const moved = await client(server, "move", `move-${kind}.txt`);
    await server.stop();
    return seen && moved;
  });
  compare("untouched world, MC Hyper against stock", "world-ours.txt", "world-stock.txt", sectionKey, true);
}

// One everyday session on both servers. Stock's own run shows the client is right; MC Hyper's is then
// restarted while stock's server opens a copy of the world it saved, and both are read back.
async function everyday(part: "play" | "craft" | "smith" | "books") {
  const stock = () => stockSide([], async () => {
    const server = await start("stock", copy("play-stock"), "play-stock.log");
    const ok = await client(server, part, "stock-play.txt");
    await server.stop();
    return ok;
  });
  const hyper = async () => {
    const ours = copy("ours");
    const server = await start("ours", ours, "ours-2.log");
    await client(server, part, "play.txt");
    await server.stop();
    const left = copy("reopen", join(ours, "world"));
    await Promise.all([
      (async () => {
        const again = await start("ours", ours, "ours-3.log");
        await client(again, "verify", "restart.txt");
        await again.stop();
      })(),
      (async () => {
        const stockAgain = await start("stock", left, "reopen.log");
        await client(stockAgain, "verify", "reopen.txt");
        await stockAgain.stop();
      })(),
    ]);
  };
  // ONLY=ours still restarts MC Hyper and opens its world in stock: nothing it compares needs
  // stock's own session.
  if (process.env.ONLY === "stock") {
    await stock();
    process.exit(failed ? 1 : 0);
  }
  await Promise.all(process.env.ONLY === "ours" ? [hyper()] : [stock(), hyper()]);
  compare("after restarting MC Hyper", unlit("play.txt"), unlit("restart.txt"), stateKey);
  compare("MC Hyper's saved world in the stock server", unlit("play.txt"), unlit("reopen.txt"), stateKey);
  compare("light of the built blocks, MC Hyper against stock", "restart.txt", "reopen.txt", stateKey, false, /^light /);
  complaints("reopen.log");
}

async function gear() {
  await both(["gear-stock.txt"], async (kind) => {
    const server = await start(kind, copy(`gear-${kind}`), `gear-${kind}.log`);
    const ok = await client(server, "gear", `gear-${kind}.txt`);
    await server.stop();
    return ok;
  });
  compare("potion bursts and harm, MC Hyper against stock", "gear-ours.txt", "gear-stock.txt", () => 2, false, /^(burst|harm) /);
}

async function mobs(part: "mobs" | "blows" | "shield" | "hands" | "linger" | "crossbow" | "trident" | "comparator") {
  await both([`${part}-stock.txt`], async (kind) => {
    const server = await start(kind, copy(`${part}-${kind}`), `${part}-${kind}.log`);
    const ok = await client(server, part, `${part}-${kind}.txt`);
    await server.stop();
    return ok;
  });
  compare(`${part}: MC Hyper against stock`, `${part}-ours.txt`, `${part}-stock.txt`, () => 3, false, /^(mob|shield|hand|linger|crossbow|trident|comparator) /);
}

async function survival() {
  await both(["survival-stock.txt"], async (kind) => {
    const server = await start(kind, copy(`survival-${kind}`), `survival-${kind}.log`);
    const ok = await client(server, "survival", `survival-${kind}.txt`);
    await server.stop();
    return ok;
  });
  compare("difficulty, hunger and burning, MC Hyper against stock", "survival-ours.txt", "survival-stock.txt", () => 2, false, /^(difficulty|hit|starve|fed|fire|lava) /);
}

// Ground nobody has stored: MC Hyper builds a village there, then stock opens the world it saved.
// Stock would put its own village elsewhere (the biomes differ), so only the saved one is compared.
async function village() {
  const ours = copy("village-ours");
  let server = await start("ours", ours, "village-ours.log");
  await client(server, "village", "village-ours.txt");
  await server.stop();
  server = await start("stock", copy("village-reopen", join(ours, "world")), "village-reopen.log");
  await client(server, "village-verify", "village-reopen.txt");
  await server.stop();
  complaints("village-reopen.log");
  compare("MC Hyper's village in the stock server", "village-ours.txt", "village-reopen.txt", (line) => (line.startsWith("village ") ? 1 : 2));
}

// Each builds in one small room far from anything stored, so only the ground around it is sent and
// generated.
const NEAR = { "view-distance": "3", "simulation-distance": "3" };
async function dims(stage: "nether" | "end") {
  const stock = () => stockSide([], async () => {
    const server = await start("stock", copy("dims-stock", undefined, NEAR), "dims-stock.log");
    const ok = await client(server, stage, "stock-dims.txt");
    await server.stop();
    return ok;
  });
  const hyper = async () => {
    const ours = copy("dims-ours", undefined, NEAR);
    const server = await start("ours", ours, "dims-ours-1.log");
    await client(server, stage, "dims.txt");
    await server.stop();
    // Stock gets the world as the session left it: the restart run moves the player on.
    const left = copy("dims-reopen", join(ours, "world"), NEAR);
    await Promise.all([
      (async () => {
        const again = await start("ours", ours, "dims-ours-2.log");
        await client(again, `verify-${stage}`, "dims-restart.txt");
        await again.stop();
      })(),
      (async () => {
        const reopened = await start("stock", left, "dims-reopen.log");
        await client(reopened, `verify-${stage}`, "dims-reopen.txt");
        await reopened.stop();
      })(),
    ]);
  };
  await Promise.all([stock(), hyper()]);
  compare(`the ${stage} after restarting MC Hyper`, unlit("dims.txt"), unlit("dims-restart.txt"), stateKey);
  compare(`MC Hyper's ${stage} in the stock server`, "dims-restart.txt", "dims-reopen.txt", stateKey);
  complaints("dims-reopen.log");
}

async function portal() {
  await both([], async (kind) => {
    const server = await start(kind, copy(`portal-${kind}`, undefined, NEAR), `portal-${kind}.log`);
    const ok = await client(server, "portal", `portal-${kind}.txt`);
    await server.stop();
    return ok;
  });
}

async function duo() {
  await both(["stock-duo-a.txt", "stock-duo-b.txt"], async (kind) => {
    const server = await start(kind, copy(`duo-${kind}`), `duo-${kind}.log`);
    const ok = await pair(server, kind);
    await server.stop();
    return ok;
  });
  for (const who of ["a", "b"]) compare(`an axe on a shield, player ${who}, MC Hyper against stock`, `ours-duo-${who}.txt`, `stock-duo-${who}.txt`, () => 3, false, /^duo /);
}

/** A superflat world stock generated and saved, kept beside its recordings and ready to copy. */
async function superflat(): Promise<string> {
  const kept = join(recordings, "superflat-world");
  if (!existsSync(kept)) {
    const flat = copy("flat-world", "", { "level-type": "minecraft\\:flat" });
    const server = await start("stock", flat, "flat-world.log");
    await server.stop();
    cpSync(join(flat, "world"), `${kept}.${process.pid}`, { recursive: true });
    renameSync(`${kept}.${process.pid}`, kept);
  }
  return kept;
}

// The login, `/tp`, gamerules, fire and death on a superflat world, both servers at once.
async function rules() {
  const world = await superflat();
  await both(["rules-stock.txt"], async (kind) => {
    const server = await start(kind, copy(`rules-${kind}`, world, { "level-type": "minecraft\\:flat" }), `rules-${kind}.log`);
    const ok = await client(server, "rules", `rules-${kind}.txt`);
    await server.stop();
    return ok;
  });
  compare("login to a superflat world, MC Hyper against stock", "rules-ours.txt", "rules-stock.txt", () => 3, false, /^login /);
}

// Ground neither server had stored, built on by MC Hyper, then opened by both.
async function flat() {
  const world = await superflat();
  const ours = copy("flat-ours", world);
  let server = await start("ours", ours, "flat-ours.log");
  await client(server, "flat-build", "flat-built.txt");
  await server.stop();
  server = await start("ours", ours, "flat-ours-2.log");
  await client(server, "flat", "flat-ours.txt");
  await server.stop();
  server = await start("stock", copy("flat-reopen", join(ours, "world")), "flat-reopen.log");
  await client(server, "flat", "flat-stock.txt");
  await server.stop();
  compare("superflat ground beyond the stored chunks", "flat-ours.txt", "flat-stock.txt", () => 2);
  complaints("flat-reopen.log");
}

const run = {
  move,
  play: () => everyday("play"),
  craft: () => everyday("craft"),
  smith: () => everyday("smith"),
  books: () => everyday("books"),
  mobs: () => mobs("mobs"),
  blows: () => mobs("blows"),
  shield: () => mobs("shield"),
  hands: () => mobs("hands"),
  linger: () => mobs("linger"),
  crossbow: () => mobs("crossbow"),
  trident: () => mobs("trident"),
  comparator: () => mobs("comparator"),
  nether: () => dims("nether"),
  end: () => dims("end"),
  gear, survival, village, light, portal, duo, rules, flat,
}[suite];
if (!run) throw new Error(`no suite ${suite}`);
await run();
console.log(failed ? "\nSTOCK-CLIENT: differences or failures above" : "\nSTOCK-CLIENT: all equal");
process.exit(failed ? 1 : 0);
