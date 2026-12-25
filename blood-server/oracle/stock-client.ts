// Plays a real 1.21.1 server folder with Mojang's own client code and no window (StockClient.java),
// restarts MC Hyper, plays it back, then opens the world MC Hyper saved in the stock server and
// compares what the same client sees on both.
//   bun stock-client.ts <server folder> <mchyper-blood> <mojang-named 1.21.1 jar> [suite]
// Suites: `gear` wears armour and shoots a bow on both servers at once; `village` finds and builds
// one far out and reopens it in stock; `play` (default) as above;
// `light` serves copies with `isLightOn`
// cleared, so both servers have to light every chunk themselves, and compares what arrives; `dims`
// builds in the Nether and the End and lights a portal, then restarts and reopens in stock; `duo`
// puts two clients on one server at once and has each check what it sees of the other; `rules`
// has stock generate a superflat world and checks the login, `/tp`, gamerules and death on both.
// The folder is a stock 1.21.1 server folder with `world`, `libraries` and `versions`; only copies
// of it are served. The work directory is printed and keeps the logs and dumps; the copied server
// folders are deleted when the run ends, however it ends.
import { cpSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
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

const work = mkdtempSync(join(tmpdir(), "stock-client-"));
console.log(`work ${work}`);
const javac = Bun.spawnSync(["javac", "-nowarn", "-d", join(work, "classes"), "-cp", classpath, join(import.meta.dir, "StockClient.java")]);
if (javac.exitCode !== 0) throw new Error(`StockClient.java does not compile:\n${javac.stderr}`);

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
    : ["java", "-Xmx2G", "-cp", [...jars(join(folder, "libraries")), serverJar].join(":"), "net.minecraft.server.Main", "nogui"];
  const proc = Bun.spawn(cmd, { cwd: dir, stdin: "ignore", stdout: Bun.file(out), stderr: Bun.file(`${out}.err`) });
  servers.push(proc);
  const ready = kind === "ours" ? /READY / : /RCON running on/;
  const deadline = Date.now() + 90_000;
  while (!(existsSync(out) && ready.test(readFileSync(out, "utf8")))) {
    if (proc.exitCode !== null || Date.now() > deadline) throw new Error(`${kind} did not start, see ${out}`);
    await Bun.sleep(50);
  }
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
  "java", "-cp", `${join(work, "classes")}:${classpath}`, "StockClient",
  String(server.port), String(server.rcon), PASSWORD, mode, join(work, dump), ...(name ? [name] : []),
];

function report(mode: string, dump: string, code: number | null, text: string, err: string) {
  console.log(`\n== ${dump}`);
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
  report(mode, dump, await proc.exited, await out, await err);
}

/** Two clients on one server at the same time: the builder and the watcher. */
async function pair(server: Server, kind: string) {
  await Promise.all([["duo-a", "StockBot"], ["duo-b", "StockPal"]].map(([mode, name]) => client(server, mode, `${kind}-${mode}.txt`, name)));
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
  const dumps: string[] = [];
  for (const kind of ["stock", "ours"] as const) {
    const dir = copy(`unlit-${kind}`);
    unlight(join(dir, "world/region"));
    const server = await start(kind, dir, `unlit-${kind}.log`);
    // Stock lights in the background after the first chunks go out: ask again once it has settled.
    if (kind === "stock") await client(server, "world", "unlit-first.txt");
    await client(server, "world", `unlit-${kind}.txt`);
    await server.stop();
    dumps.push(`unlit-${kind}.txt`);
  }
  // Against stock's first view: by its second, lava and fire have moved.
  compare("unlit world, lit by MC Hyper against lit by stock", dumps[1], "unlit-first.txt", sectionKey, true, /^section \S+ \S+ \S+ (sky|block)light /);
}

// Stock's side and MC Hyper's each have their own servers and world copies, so they run at once.
async function play() {
  const stock = async () => {
    // The untouched world, as each server streams it.
    let server = await start("stock", copy("pristine-stock"), "pristine-stock.log");
    await client(server, "world", "world-stock.txt");
    await server.stop();
    // The same session on stock: what fails there is the client's mistake, not MC Hyper's.
    server = await start("stock", copy("play-stock"), "play-stock.log");
    await client(server, "play", "stock-play.txt");
    await server.stop();
  };
  const hyper = async () => {
    const ours = copy("ours");
    let server = await start("ours", ours, "ours-1.log");
    await client(server, "world", "world-ours.txt");
    await server.stop();
    server = await start("ours", ours, "ours-2.log");
    await client(server, "play", "play.txt");
    await server.stop();
    server = await start("ours", ours, "ours-3.log");
    await client(server, "verify", "restart.txt");
    await server.stop();
    server = await start("stock", copy("reopen", join(ours, "world")), "reopen.log");
    await client(server, "verify", "reopen.txt");
    await server.stop();
  };
  await Promise.all([stock(), hyper()]);
  compare("untouched world, MC Hyper against stock", "world-ours.txt", "world-stock.txt", sectionKey, true);
  compare("after restarting MC Hyper", unlit("play.txt"), unlit("restart.txt"), stateKey);
  compare("MC Hyper's saved world in the stock server", unlit("play.txt"), unlit("reopen.txt"), stateKey);
  compare("light of the built blocks, MC Hyper against stock", "restart.txt", "reopen.txt", stateKey, false, /^light /);
  complaints("reopen.log");
}

async function gear() {
  await Promise.all((["stock", "ours"] as const).map(async (kind) => {
    const server = await start(kind, copy(`gear-${kind}`), `gear-${kind}.log`);
    await client(server, "gear", `gear-${kind}.txt`);
    await server.stop();
  }));
  compare("potion bursts and harm, MC Hyper against stock", "gear-ours.txt", "gear-stock.txt", () => 2, false, /^(burst|harm) /);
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

async function dims() {
  let server = await start("stock", copy("dims-stock"), "dims-stock.log");
  await client(server, "dims", "stock-dims.txt");
  await server.stop();

  const ours = copy("dims-ours");
  server = await start("ours", ours, "dims-ours-1.log");
  await client(server, "dims", "dims.txt");
  await server.stop();
  // Stock gets the world as the session left it: the restart run below moves the player on.
  const left = copy("dims-reopen", join(ours, "world"));

  server = await start("ours", ours, "dims-ours-2.log");
  await client(server, "verify-dims", "dims-restart.txt");
  await server.stop();
  compare("Nether and End after restarting MC Hyper", unlit("dims.txt"), unlit("dims-restart.txt"), stateKey);

  server = await start("stock", left, "dims-reopen.log");
  await client(server, "verify-dims", "dims-reopen.txt");
  await server.stop();
  compare("MC Hyper's Nether and End in the stock server", "dims-restart.txt", "dims-reopen.txt", stateKey);
  complaints("dims-reopen.log");
}

async function duo() {
  for (const kind of ["stock", "ours"] as const) {
    const server = await start(kind, copy(`duo-${kind}`), `duo-${kind}.log`);
    await pair(server, kind);
    await server.stop();
  }
}

async function rules() {
  const flat = copy("flat-stock", "", { "level-type": "minecraft\\:flat" });
  let server = await start("stock", flat, "flat-stock.log");
  await client(server, "rules", "rules-stock.txt");
  await server.stop();
  const ours = copy("flat-ours", join(flat, "world"));
  server = await start("ours", ours, "flat-ours.log");
  await client(server, "rules", "rules-ours.txt");
  await client(server, "flat-build", "flat-built.txt");
  await server.stop();
  compare("login to a superflat world, MC Hyper against stock", "rules-ours.txt", "rules-stock.txt", () => 3, false, /^login /);

  // Ground neither server had stored, built on by MC Hyper, then opened by both.
  server = await start("ours", ours, "flat-ours-2.log");
  await client(server, "flat", "flat-ours.txt");
  await server.stop();
  server = await start("stock", copy("flat-reopen", join(ours, "world")), "flat-reopen.log");
  await client(server, "flat", "flat-stock.txt");
  await server.stop();
  compare("superflat ground beyond the stored chunks", "flat-ours.txt", "flat-stock.txt", () => 2);
  complaints("flat-reopen.log");
}

const run = { play, gear, village, light, dims, duo, rules }[suite];
if (!run) throw new Error(`no suite ${suite}`);
await run();
console.log(failed ? "\nSTOCK-CLIENT: differences or failures above" : "\nSTOCK-CLIENT: all equal");
process.exit(failed ? 1 : 0);
