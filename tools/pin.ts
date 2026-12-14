// Adds a pinned input to tools/manifest.toml, with the checksum its publisher lists (or, for a pack zip that has none,
// the sha256 of the bytes downloaded now). Every "not pinned" error from a tool names the exact command:
//   bun tools/pin.ts vanilla <mc>              Mojang's server jar + mappings sha1 and javaVersion for that release
//   bun tools/pin.ts jdk <major>               the current Temurin release for that major and its sha256 (Adoptium)
//   bun tools/pin.ts pack <name> <zip url>     a modpack's server-files zip: sha256 and size of the download
//   bun tools/pin.ts loader <id> <installer>   a loader installer, sha1 from its Maven (<url>.sha1)
//   bun tools/pin.ts file <name> <url>         any other file, sha1 from <url>.sha1 when published, else sha256 of the bytes
import { appendFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { MANIFEST_PATH, manifest } from "./lib/manifest.ts";

const [kind, key, url] = process.argv.slice(2);
const usage = "usage: bun tools/pin.ts vanilla <mc> | jdk <major> | pack <name> <url> | loader <id> <url> | file <name> <url>";
const get = async (u: string) => { const r = await fetch(u); if (!r.ok) throw new Error(`GET ${u}: ${r.status}`); return r; };
const q = (k: string) => (/^[A-Za-z0-9_-]+$/.test(k) ? k : JSON.stringify(k));

async function streamHash(u: string) {
  const r = await get(u);
  const h = createHash("sha256");
  let size = 0;
  for await (const chunk of r.body as any as AsyncIterable<Uint8Array>) { h.update(chunk); size += chunk.length; }
  return { sha256: h.digest("hex"), size };
}

async function sha1Of(u: string) {
  const r = await fetch(`${u}.sha1`);
  return r.ok ? (await r.text()).trim().split(/\s+/)[0] : undefined;
}

function already(table: Record<string, unknown> | undefined) {
  if (table?.[key]) { console.error(`${kind} ${key} is already pinned in ${MANIFEST_PATH}; edit it there to change it`); process.exit(1); }
}

let text = "";
if (!kind || !key) { console.error(usage); process.exit(2); }
if (kind === "vanilla") {
  already(manifest.vanilla);
  const m = await (await get("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")).json() as any;
  const v = m.versions.find((x: any) => x.id === key);
  if (!v) throw new Error(`Mojang has no version ${key}`);
  const j = await (await get(v.url)).json() as any;
  text = `\n[vanilla.${q(key)}]\nserver_sha1 = "${j.downloads.server.sha1}"\n${j.downloads.server_mappings ? `mappings_sha1 = "${j.downloads.server_mappings.sha1}"\n` : ""}java = ${j.javaVersion?.majorVersion ?? 8}\n`;
} else if (kind === "jdk") {
  already(manifest.jdk);
  const [asset] = await (await get(`https://api.adoptium.net/v3/assets/latest/${key}/hotspot?architecture=x64&image_type=jdk&os=linux&vendor=eclipse`)).json() as any[];
  if (!asset) throw new Error(`Adoptium has no JDK ${key} for linux x64`);
  text = `\n[jdk.${key}]\nrelease = "${asset.release_name}"\nurl = "${asset.binary.package.link}"\nsha256 = "${asset.binary.package.checksum}"\n`;
} else if (kind === "pack") {
  if (!url) { console.error(usage); process.exit(2); }
  already(manifest.packs);
  console.error(`downloading ${url} to hash it (not kept)`);
  const { sha256, size } = await streamHash(url);
  text = `\n[packs.${q(key)}]\nurl = "${url}"\nsha256 = "${sha256}"\nsize = ${size}\n`;
} else if (kind === "loader" || kind === "file") {
  if (!url) { console.error(usage); process.exit(2); }
  already(kind === "loader" ? manifest.loaders : manifest.files);
  const sha1 = await sha1Of(url);
  const sum = sha1 ? `sha1 = "${sha1}"` : `sha256 = "${(await streamHash(url)).sha256}"`;
  text = `\n[${kind === "loader" ? "loaders" : "files"}.${q(key)}]\nurl = "${url}"\n${sum}\n`;
} else { console.error(usage); process.exit(2); }
appendFileSync(MANIFEST_PATH, text);
console.log(`pinned in ${MANIFEST_PATH}:${text}`);
