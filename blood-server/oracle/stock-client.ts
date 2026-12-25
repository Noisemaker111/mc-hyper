// Plays a real 1.21.1 server folder with Mojang's own client code and no window (StockClient.java),
// restarts MC Hyper, plays it back, then opens the world MC Hyper saved in the stock server and
// compares what the same client sees on both.
//   bun stock-client.ts <server folder> <mchyper-blood> <mojang-named 1.21.1 jar>
// The folder is a stock 1.21.1 server folder with `world`, `libraries` and `versions`; only copies
// of it are served. The work directory, with both servers' logs, is printed and kept.
import { cpSync, existsSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const [folder, binary, named] = process.argv.slice(2).map((p) => resolve(p));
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

const PASSWORD = "oracle";
const freePort = () => {
  const s = Bun.listen({ hostname: "127.0.0.1", port: 0, socket: { data() {} } });
  const { port } = s;
  s.stop(true);
  return port;
};

function copy(name: string, world = join(folder, "world")): string {
  const dir = join(work, name);
  cpSync(folder, dir, { recursive: true, filter: (p) => p !== join(folder, "world") });
  cpSync(world, join(dir, "world"), { recursive: true });
  const set: Record<string, string> = {
    "view-distance": "5", "simulation-distance": "5", difficulty: "peaceful", gamemode: "survival",
    "spawn-protection": "0", "online-mode": "false", "enable-rcon": "true", "rcon.password": PASSWORD,
    "server-ip": "127.0.0.1", "broadcast-rcon-to-ops": "false",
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
function client(server: Server, mode: "world" | "play" | "verify", dump: string) {
  console.log(`\n== ${dump}`);
  const run = Bun.spawnSync(
    ["java", "-cp", `${join(work, "classes")}:${classpath}`, "StockClient", String(server.port), String(server.rcon), PASSWORD, mode, join(work, dump)],
    { cwd: work, timeout: 180_000 },
  );
  const text = run.stdout.toString();
  writeFileSync(join(work, `${dump}.log`), text + run.stderr.toString());
  console.log(text.split("\n").filter((l) => /^(ok |FAIL|RESULT|     )/.test(l) || l.includes("Exception")).join("\n"));
  if (run.exitCode !== 0) failed = true;
  if (!text.includes("RESULT ")) throw new Error(`the client died in ${mode}:\n${(text + run.stderr).slice(-3000)}`);
}

/** Lines the two dumps disagree on, by the key in front of each value. */
function compare(what: string, a: string, b: string, keyWords: (line: string) => number, onlyA = false) {
  const load = (name: string) => {
    const map = new Map<string, string>();
    for (const line of readFileSync(join(work, name), "utf8").split("\n").filter(Boolean)) {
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
  /^(block|sign) /.test(line) ? 4 : /^(inventory|chest|furnace) /.test(line) ? 2 : 1;

// The untouched world, as each server streams it.
let server = await start("stock", copy("pristine-stock"), "pristine-stock.log");
client(server, "world", "world-stock.txt");
await server.stop();

// The same session on stock: what fails there is the client's mistake, not MC Hyper's.
server = await start("stock", copy("play-stock"), "play-stock.log");
client(server, "play", "stock-play.txt");
await server.stop();

const ours = copy("ours");
server = await start("ours", ours, "ours-1.log");
client(server, "world", "world-ours.txt");
await server.stop();
compare("untouched world, MC Hyper against stock", "world-ours.txt", "world-stock.txt", sectionKey, true);

server = await start("ours", ours, "ours-2.log");
client(server, "play", "play.txt");
await server.stop();

server = await start("ours", ours, "ours-3.log");
client(server, "verify", "restart.txt");
await server.stop();
compare("after restarting MC Hyper", "play.txt", "restart.txt", stateKey);

server = await start("stock", copy("reopen", join(ours, "world")), "reopen.log");
client(server, "verify", "reopen.txt");
await server.stop();
compare("MC Hyper's saved world in the stock server", "play.txt", "reopen.txt", stateKey);
const complaints = readFileSync(join(work, "reopen.log"), "utf8").split("\n").filter((l) => /\/(WARN|ERROR)\]/.test(l));
console.log(`stock server warnings while reopening: ${complaints.length}`);
for (const l of complaints.slice(0, 10)) console.log(`  ${l.slice(0, 220)}`);

console.log(failed ? "\nSTOCK-CLIENT: differences or failures above" : "\nSTOCK-CLIENT: all equal");
process.exit(failed ? 1 : 0);
