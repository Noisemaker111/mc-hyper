// minecraft-data has released nothing past 26.1. Its newer versions exist only on unmerged
// branches, so their packet layouts are taken from pinned commits of those and added to the
// installed package (gen's and e2e's, both by their `bun install` postinstall). Only JSON is read from
// them. Ids come from Mojang's own reports, and `oracle/Decode.java` checks every translated
// packet against the stock decoder. Drop a version here once a release carries it.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";

const REPO = "https://github.com/PrismarineJS/minecraft-data.git";
// `ref` is where the commit is fetched from; `commit` is what must be there. `from` names the
// drafted version whose layouts a release shares (its stock codecs decode the same bytes) and
// `protocol` its own number.
const DRAFTS: { version: string; ref: string; commit: string; from?: string; protocol?: number; dataVersion?: number }[] = [
  { version: "26.2", ref: "refs/heads/pc_26_2", commit: "282f19b" },
  { version: "26.3", ref: "refs/pull/1345/head", commit: "312f3ca" },
  { version: "26.4", ref: "refs/pull/1359/head", commit: "a2dc0ae" },
  { version: "26.4.1", ref: "refs/pull/1359/head", commit: "a2dc0ae", from: "26.4", protocol: 779, dataVersion: 5141 },
];

const cache = join(process.env.REFRACT_CACHE ?? join(homedir(), ".cache/mchyper-refract"), "minecraft-data");

function git(...args: string[]): string {
  const out = Bun.spawnSync(["git", "-C", cache, ...args], { stdout: "pipe", stderr: "pipe" });
  if (out.exitCode !== 0) throw new Error(`git ${args.join(" ")}: ${out.stderr}`);
  return out.stdout.toString();
}

// The branches name a few hand-written types no released library has. Each is rewritten into plain
// ones. A movement delta is `properties` (step count above bit 0, on-ground in it) and, at zero
// steps, the three shorts; a 1.21.1 server never sends steps. `nullableVarInt` is the value plus one.
const MOVE = ["onGround:varint", "dX:i16", "dY:i16", "dZ:i16"].map((f) => ({ name: f.split(":")[0], type: f.split(":")[1] }));
function plainTypes(node: any): any {
  if (node === "nullableVarInt") return "varint";
  if (Array.isArray(node)) return node.map(plainTypes);
  if (!node || typeof node !== "object") return node;
  if (node.type === "entityDelta" || node.type === "entityDeltaV2") return { anon: true, type: ["container", MOVE] };
  return Object.fromEntries(Object.entries(node).filter(([k]) => !["nullableVarInt", "entityDelta", "entityDeltaV2"].includes(k))
    .map(([k, v]) => [k, plainTypes(v)]));
}

// An installed file may be a hard link into bun's shared cache: replace it, never write through it.
function replace(file: string, text: string) {
  rmSync(file, { force: true });
  writeFileSync(file, text);
}

// What the stock decoder rejects in a branch's layout. From 26.3 the previous game mode is an
// optional number (26.4's branch says so; 26.3's still says a byte).
function corrected(version: string, protocol: any) {
  if (version === "26.3") {
    const field = protocol.types.SpawnInfo?.[1].find((f: any) => f.name === "previousGamemode")
      ?? protocol.play.toClient.types.SpawnInfo?.[1].find((f: any) => f.name === "previousGamemode");
    if (field?.type !== "u8") throw new Error("26.3: previousGamemode changed; drop this correction");
    field.type = "varint";
  }
  return protocol;
}

export function addDrafts(project: string) {
  const root = join(project, "node_modules/minecraft-data");
  const data = join(root, "minecraft-data/data");
  if (!existsSync(data)) throw new Error(`${root} is not installed: run bun install first`);
  if (!existsSync(join(cache, "HEAD"))) {
    mkdirSync(cache, { recursive: true });
    git("init", "-q", "--bare");
  }
  const paths = JSON.parse(readFileSync(join(data, "dataPaths.json"), "utf8"));
  const protocols = JSON.parse(readFileSync(join(data, "pc/common/protocolVersions.json"), "utf8"));
  const versions: string[] = JSON.parse(readFileSync(join(data, "pc/common/versions.json"), "utf8"));
  for (const { version, ref, commit, from = version, protocol, dataVersion } of DRAFTS) {
    try { git("cat-file", "-e", `${commit}^{commit}`); } catch {
      // The branch may have moved on; the pinned commit is then behind its tip.
      git("fetch", "-q", "--depth=200", REPO, ref);
      try { git("cat-file", "-e", `${commit}^{commit}`); } catch { throw new Error(`${version}: ${ref} no longer holds ${commit}; review it and repin`); }
    }
    const show = (path: string) => git("show", `${commit}:data/${path}`);
    const theirs = JSON.parse(show("dataPaths.json")).pc[from];
    // Everything the version's entry points at in its own folder; the rest is already installed.
    for (const file of git("ls-tree", "--name-only", commit, `data/pc/${from}/`).trim().split("\n")) {
      const to = join(data, file.slice("data/".length).replace(`pc/${from}/`, `pc/${version}/`));
      mkdirSync(dirname(to), { recursive: true });
      const text = show(file.slice("data/".length));
      replace(to, file.endsWith("/protocol.json") ? JSON.stringify(corrected(from, plainTypes(JSON.parse(text)))) : text);
    }
    // A branch may name a file a newer master added elsewhere; the last release's stands in.
    const here = (dir: string, kind: string) => existsSync(join(data, dir, `${kind}.json`)) || existsSync(join(data, dir, `${kind}.yml`));
    paths.pc[version] = Object.fromEntries(Object.entries<string>(theirs)
      .map(([kind, dir]) => [kind, dir === `pc/${from}` ? `pc/${version}` : dir])
      .map(([kind, dir]) => [kind, here(dir, kind) ? dir : paths.pc["26.1"][kind]])
      .filter(([, dir]) => dir));
    let info = JSON.parse(show("pc/common/protocolVersions.json")).find((v: any) => v.minecraftVersion === from);
    if (from !== version) info = { ...info, minecraftVersion: version, version: protocol, dataVersion };
    // The headless checks' chunk and entity libraries pick their code by major version.
    info = { ...info, majorVersion: "26.1" };
    replace(join(data, `pc/${version}/version.json`), JSON.stringify({ version: info.version, minecraftVersion: version, majorVersion: info.majorVersion }));
    const at = protocols.findIndex((v: any) => v.minecraftVersion === version);
    if (at < 0) protocols.unshift(info);
    else protocols[at] = info;
    if (!versions.includes(version)) versions.push(version);
  }
  replace(join(data, "dataPaths.json"), JSON.stringify(paths, null, 2));
  replace(join(data, "pc/common/protocolVersions.json"), JSON.stringify(protocols, null, 2));
  replace(join(data, "pc/common/versions.json"), JSON.stringify(versions, null, 2));
  rmSync(join(root, "data.js"), { force: true });
  const built = Bun.spawnSync(["node", "bin/generate_data.js"], { cwd: root, stdout: "pipe", stderr: "pipe" });
  if (built.exitCode !== 0) throw new Error(`minecraft-data rebuild: ${built.stderr}`);
}

if (import.meta.main) {
  // Each package.json's postinstall, so `bun install` is enough.
  addDrafts(process.cwd());
}
