// Downloads the most-used published Paper plugins for Minecraft 1.21.1 into ~/.cache/mc-hyper/corpus
// (never into Git) and pins them in tools/plugin-corpus.json, which later runs fetch unchanged.
//   bun tools/plugin-corpus.ts [count]        fetch the pinned list (pin the top `count` if there is none)
//   bun tools/plugin-corpus.ts --repin [count]
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

type Pin = { slug: string; version: string; url: string; sha512: string };
const list = join(import.meta.dir, "plugin-corpus.json");
const dir = join(homedir(), ".cache/mc-hyper/corpus");
const headers = { "User-Agent": "Noisemaker111/mc-hyper plugin corpus" };
const args = process.argv.slice(2);
const repin = args.includes("--repin");
const count = Number(args.find((a) => /^\d+$/.test(a)) ?? 80);
mkdirSync(dir, { recursive: true });

const api = async (path: string) => {
  const r = await fetch(`https://api.modrinth.com/v2/${path}`, { headers });
  if (!r.ok) throw new Error(`modrinth ${r.status} for ${path}`);
  return r.json() as Promise<any>;
};

async function pin(): Promise<Pin[]> {
  const facets = encodeURIComponent(JSON.stringify([["project_type:plugin", "project_type:mod"], ["categories:paper"], ["versions:1.21.1"]]));
  const pins: Pin[] = [];
  for (let offset = 0; pins.length < count && offset < 400; offset += 100) {
    const { hits } = await api(`search?facets=${facets}&index=downloads&limit=100&offset=${offset}`);
    for (const hit of hits) {
      if (pins.length >= count) break;
      const query = `loaders=${encodeURIComponent('["paper","spigot","bukkit"]')}&game_versions=${encodeURIComponent('["1.21.1"]')}`;
      const versions = await api(`project/${hit.project_id}/version?${query}`);
      const version = versions.find((v: any) => v.version_type === "release") ?? versions[0];
      const file = version?.files.find((f: any) => f.primary) ?? version?.files[0];
      // A jar over 30 MB is a bundle of models or a web server, not more API surface.
      if (!file || !file.filename.endsWith(".jar") || file.size > 30_000_000) continue;
      pins.push({ slug: hit.slug, version: version.version_number, url: file.url, sha512: file.hashes.sha512 });
    }
    if (hits.length < 100) break;
  }
  writeFileSync(list, JSON.stringify(pins, null, 1) + "\n");
  return pins;
}

const pins: Pin[] = !repin && existsSync(list) ? JSON.parse(readFileSync(list, "utf8")) : await pin();
const digest = (b: ArrayBuffer | Uint8Array) => new Bun.CryptoHasher("sha512").update(b).digest("hex");
let fetched = 0;
const queue = [...pins];
await Promise.all(Array.from({ length: 8 }, async () => {
  for (let p = queue.shift(); p; p = queue.shift()) {
    const to = join(dir, `${p.slug.replace(/[^A-Za-z0-9_.-]/g, "_")}.jar`);
    if (existsSync(to) && digest(readFileSync(to)) === p.sha512) continue;
    const r = await fetch(p.url, { headers });
    if (!r.ok) throw new Error(`${r.status} for ${p.slug}`);
    const bytes = new Uint8Array(await r.arrayBuffer());
    if (digest(bytes) !== p.sha512) throw new Error(`hash mismatch for ${p.slug}`);
    writeFileSync(to, bytes);
    fetched++;
  }
}));
console.log(`${pins.length} plugins in ${dir} (${fetched} downloaded)`);
