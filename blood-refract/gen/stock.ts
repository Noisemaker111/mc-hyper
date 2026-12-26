// What a stock Mojang server of one version says about itself: its registry reports, its vanilla
// data files and, from 1.20.2 on, the Configuration phase it sends. Made once per version and kept
// in the cache directory; the generator and the headless checks read it. Run: bun stock.ts <version>...
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { homedir } from "node:os";
import { createServer } from "node:net";
import { join } from "node:path";

// The protocol client the headless checks already use.
const require = createRequire(new URL("../e2e/package.json", import.meta.url));

export const cacheRoot = process.env.REFRACT_CACHE ?? join(homedir(), ".cache/mchyper-refract");
export type TagGroups = { tagType: string; tags: { tagName: string; entries: number[] }[] }[];
/** Before 1.17 one Play packet lists four registries by position instead of by name. */
const PLAY_TAG_FIELDS: Record<string, string> = { blockTags: "minecraft:block", itemTags: "minecraft:item", fluidTags: "minecraft:fluid", entityTags: "minecraft:entity_type" };
export type Capture = {
  version: string;
  registries: Record<string, { entries: { key: string }[]; wire: string }>;
  tags: TagGroups;
  /** The server's own version only: its recipe book as sent in Play. */
  recipes?: string;
};
export type Stock = { dir: string; reports: string; data: string; capture?: Capture };

const fetchJson = async (url: string) => {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return res.json() as Promise<any>;
};

/** The official server jar: an existing MMT download, or fetched from Mojang's manifest. */
async function serverJar(version: string, dir: string): Promise<string> {
  const mmt = join(homedir(), `.mmt/mappings/server-${version}.jar`);
  if (existsSync(mmt)) return mmt;
  const jar = join(dir, "server.jar");
  if (existsSync(jar)) return jar;
  const manifest = await fetchJson("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json");
  const entry = manifest.versions.find((v: any) => v.id === version);
  if (!entry) throw new Error(`Mojang has no version ${version}`);
  const meta = await fetchJson(entry.url);
  const res = await fetch(meta.downloads.server.url);
  if (!res.ok) throw new Error(`server jar ${version}: HTTP ${res.status}`);
  const bytes = Buffer.from(await res.arrayBuffer());
  const sha1 = new Bun.CryptoHasher("sha1").update(bytes).digest("hex");
  if (sha1 !== meta.downloads.server.sha1) throw new Error(`server jar ${version}: checksum mismatch`);
  writeFileSync(jar, bytes);
  return jar;
}

function run(cmd: string[], cwd: string, what: string) {
  const out = Bun.spawnSync(cmd, { cwd, stdout: "pipe", stderr: "pipe" });
  if (out.exitCode !== 0) throw new Error(`${what} failed:\n${out.stdout}${out.stderr}`.slice(-3000));
}

const freePort = () => new Promise<number>((resolve, reject) => {
  const s = createServer();
  s.once("error", reject);
  s.listen(0, "127.0.0.1", () => {
    const { port } = s.address() as { port: number };
    s.close(() => resolve(port));
  });
});

/** One headless offline-mode login, declining known packs so every registry payload is sent. */
function configuration(version: string, port: number, recipes: boolean): Promise<Capture> {
  const { createClient } = require("minecraft-protocol");
  return new Promise((resolve, reject) => {
    const client = createClient({ host: "127.0.0.1", port, version, username: "RefractCapture", auth: "offline" });
    const registries: Capture["registries"] = {};
    let tags: Capture["tags"] | undefined;
    const deadline = setTimeout(() => reject(new Error(`${version}: no vanilla Configuration within 30s`)), 30_000);
    // The client library cannot parse the whole stock recipe packet, so it is taken off the
    // socket as bytes (the server is told not to compress for this capture).
    if (recipes) {
      const mappings = require("minecraft-data")(version).protocol.play.toClient.types.packet[1][0].type[1].mappings;
      const id = Number(Object.keys(mappings).find((k) => mappings[k] === "declare_recipes"));
      let playing = false;
      client.on("state", (state: string) => {
        if (state !== "play" || playing) return;
        playing = true;
        client.splitter.on("data", (frame: Buffer) => {
          let at = 0, got = 0;
          do { got |= (frame[at] & 127) << (7 * at); } while (frame[at++] & 128);
          if (got === id && !done) finish(frame.toString("hex"));
        });
      });
    }
    client.on("error", (e: Error) => { if (!done && !(recipes && client.state === "play")) reject(e); });
    client.on("end", (why: string) => reject(new Error(`${version}: stock server closed the capture: ${why}`)));
    let done = false;
    const finish = (wire?: string) => {
      done = true;
      clearTimeout(deadline);
      client.removeAllListeners("end");
      client.end();
      resolve({ version, registries, tags: tags!, recipes: wire });
    };
    client.on("packet", (data: any, meta: any, buffer: Buffer) => {
      // Before 1.20.2 there is no Configuration: the tags arrive in Play.
      if (meta.state === "play" && meta.name === "tags" && !done && require("minecraft-data")(version).version.version < 764) {
        tags = data.tags ?? Object.entries(PLAY_TAG_FIELDS).map(([field, tagType]) => ({ tagType, tags: data[field] }));
        finish();
      }
      if (meta.state !== "configuration") return;
      if (meta.name === "registry_data") {
        const wire = buffer.toString("hex");
        if (data.entries) {
          if (data.entries.some((e: any) => e.value == null)) reject(new Error(`Incomplete vanilla registry ${data.id}`));
          registries[data.id] = { entries: data.entries, wire };
        } else {
          // Before 1.20.5 one packet holds the whole codec; keep its bytes once, its keys per registry.
          let first = true;
          for (const [id, reg] of Object.entries<any>(data.codec.value)) {
            const entries = reg.value.value.value.value
              .sort((a: any, b: any) => a.id.value - b.id.value)
              .map((e: any) => ({ key: e.name.value, value: e.element }));
            registries[id] = { entries, wire: first ? wire : "" };
            first = false;
          }
        }
      }
      if (meta.name === "tags") tags = data.tags;
      if (meta.name === "finish_configuration") {
        if (!tags?.length || !Object.keys(registries).length) return reject(new Error(`Incomplete vanilla Configuration ${version}`));
        if (!recipes) finish();
      }
    });
  });
}

async function capture(version: string, jar: string, dir: string, recipes: boolean): Promise<Capture> {
  const work = join(dir, "server");
  rmSync(work, { recursive: true, force: true });
  mkdirSync(work, { recursive: true });
  const port = await freePort();
  writeFileSync(join(work, "eula.txt"), "eula=true\n");
  writeFileSync(join(work, "server.properties"),
    `online-mode=false\nwhite-list=false\nserver-ip=127.0.0.1\nserver-port=${port}\nlevel-type=${require("minecraft-data")(version).version.version < 759 ? "flat" : "minecraft\\:flat"}\ngenerate-structures=false\nspawn-protection=0\nnetwork-compression-threshold=-1\n`);
  const server = Bun.spawn(["java", "-Xmx2G", "-jar", jar, "nogui"], { cwd: work, stdout: "pipe", stderr: "inherit" });
  try {
    let text = "";
    const reader = server.stdout.getReader();
    const limit = setTimeout(() => server.kill(), 120_000);
    for (;;) {
      const { value, done } = await reader.read();
      if (done) throw new Error(`stock ${version} server did not start:\n${text.slice(-3000)}`);
      text += new TextDecoder().decode(value);
      if (/Done \(/.test(text)) break;
    }
    clearTimeout(limit);
    // Keep draining, so the server never blocks on a full pipe.
    (async () => { while (!(await reader.read()).done); })().catch(() => {});
    return await configuration(version, port, recipes);
  } finally {
    server.kill();
    await server.exited;
    rmSync(work, { recursive: true, force: true });
  }
}

/** The version the server itself speaks; its stock recipe packet is what the checks translate. */
export const SERVER_VERSION = "1.21.1";

export async function stock(version: string): Promise<Stock> {
  const dir = join(cacheRoot, version);
  mkdirSync(dir, { recursive: true });
  const out: Stock = { dir, reports: join(dir, "generated/reports"), data: join(dir, "vanilla") };
  const captureFile = join(dir, "capture.json");
  const done = join(dir, "done");
  if (!existsSync(done)) {
    const jar = await serverJar(version, dir);
    // 1.18 moved the game into a bundled inner jar with its own launcher property; its index names it. (1.17's
    // jar has a `META-INF/versions/` too: Java's multi-release classes.)
    const bundled = Bun.spawnSync(["unzip", "-l", jar, "META-INF/versions.list"], { stdout: "pipe" }).exitCode === 0;
    const main = bundled ? ["-DbundlerMainClass=net.minecraft.data.Main", "-jar", jar] : ["-cp", jar, "net.minecraft.data.Main"];
    run(["java", ...main, "--reports"], dir, `${version} data generator`);
    const inner = bundled ? join(dir, `versions/${version}/server-${version}.jar`) : jar;
    rmSync(out.data, { recursive: true, force: true });
    mkdirSync(out.data, { recursive: true });
    run(["unzip", "-qo", inner, "data/*", "-d", out.data], dir, `${version} data extraction`);
    writeFileSync(done, "");
  }
  if (!existsSync(captureFile)) {
    const jar = await serverJar(version, dir);
      writeFileSync(`${captureFile}.tmp`, JSON.stringify(await capture(version, jar, dir, version === SERVER_VERSION)));
      renameSync(`${captureFile}.tmp`, captureFile);
  }
  out.capture = JSON.parse(readFileSync(captureFile, "utf8"));
  return out;
}

export function reportRegistries(s: Stock): string[] {
  return Object.keys(JSON.parse(readFileSync(join(s.reports, "registries.json"), "utf8"))).map((k) => k.replace(/^minecraft:/, ""));
}

export function reportHas(s: Stock, registry: string): boolean {
  return !!JSON.parse(readFileSync(join(s.reports, "registries.json"), "utf8"))[`minecraft:${registry}`];
}

/** Entry names of one built-in registry, indexed by protocol id, from Mojang's report. */
export function reportNames(s: Stock, registry: string): string[] {
  const report = JSON.parse(readFileSync(join(s.reports, "registries.json"), "utf8"));
  const entries = report[`minecraft:${registry}`]?.entries;
  if (!entries) throw new Error(`${s.dir}: no minecraft:${registry} registry in the report`);
  const out: string[] = [];
  for (const [name, v] of Object.entries<any>(entries)) out[v.protocol_id] = name.replace(/^minecraft:/, "");
  return out;
}

export type ReportBlock = { properties?: Record<string, string[]>; states: { id: number; default?: boolean }[] };
export const reportBlocks = (s: Stock): Record<string, ReportBlock> => JSON.parse(readFileSync(join(s.reports, "blocks.json"), "utf8"));

/** Mojang's block report in minecraft-data's shape: state ids count through the properties in the
 *  order listed, the last one fastest. */
/** How many ids from the block's first until `property` first changes. */
function turnsAt(block: ReportBlock, property: string): number {
  const states = [...block.states].sort((a, b) => a.id - b.id), first = (states[0] as any).properties[property];
  return states.findIndex((s: any) => s.properties[property] !== first);
}

export function reportedBlocks(report: Record<string, ReportBlock>, names: string[]) {
  const blocksArray = names.map((name, id) => {
    const block = report[`minecraft:${name}`];
    if (!block) throw new Error(`block report lacks ${name}`);
    const ids = block.states.map((s) => s.id);
    return {
      id, name, minStateId: Math.min(...ids), maxStateId: Math.max(...ids),
      defaultState: block.states.find((s) => s.default)!.id,
      // A report may list properties in another order than it numbers states by (26.x's chest): the ids say which
      // turns fastest, the one that first differs from the first state soonest.
      states: Object.entries(block.properties ?? {}).map(([name, values]) => ({ name, values, num_values: values.length, turns: turnsAt(block, name) }))
        .sort((a, b) => b.turns - a.turns).map(({ turns, ...property }) => property),
    };
  });
  return { blocksArray, blocksByName: Object.fromEntries(blocksArray.map((b) => [b.name, b])) };
}

/** Sound event name to the audio files it plays, from the version's own `sounds.json` asset. Two
 *  events that play the same files are the same sound, whatever each version calls it. */
export async function soundFiles(version: string): Promise<Map<string, Set<string>>> {
  const dir = join(cacheRoot, version);
  mkdirSync(dir, { recursive: true });
  const file = join(dir, "sounds.json");
  if (!existsSync(file)) {
    const manifest = await fetchJson("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json");
    const entry = manifest.versions.find((v: any) => v.id === version);
    if (!entry) throw new Error(`Mojang has no version ${version}`);
    const meta = await fetchJson(entry.url);
    const index = await fetchJson(meta.assetIndex.url);
    const hash = index.objects["minecraft/sounds.json"]?.hash;
    if (!hash) throw new Error(`${version}: no sounds.json asset`);
    const res = await fetch(`https://resources.download.minecraft.net/${hash.slice(0, 2)}/${hash}`);
    if (!res.ok) throw new Error(`${version} sounds.json: HTTP ${res.status}`);
    writeFileSync(file, Buffer.from(await res.arrayBuffer()));
  }
  const events: Record<string, any> = JSON.parse(readFileSync(file, "utf8"));
  const plain = (s: string) => s.replace(/^minecraft:/, "");
  const out = new Map<string, Set<string>>();
  const resolve = (name: string, seen: Set<string>): Set<string> => {
    const done = out.get(name);
    if (done) return done;
    const files = new Set<string>();
    if (seen.has(name)) return files;
    seen.add(name);
    for (const s of events[name]?.sounds ?? []) {
      if (typeof s === "string") files.add(plain(s));
      else if (s.type === "event") for (const f of resolve(plain(s.name), seen)) files.add(f);
      else files.add(plain(s.name));
    }
    out.set(name, files);
    return files;
  };
  for (const name of Object.keys(events)) resolve(name, new Set());
  return out;
}

if (import.meta.main) {
  const versions = process.argv.slice(2);
  if (!versions.length) throw new Error("Usage: bun stock.ts <version>...");
  for (const v of versions) {
    const s = await stock(v);
    console.log(`${v}: ${s.dir}${s.capture ? ` (${Object.keys(s.capture.registries).length} synced registries)` : ""}`);
  }
}
