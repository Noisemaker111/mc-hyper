// Resolve tags from Mojang's extracted vanilla data and generated registry report.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createRequire } from "node:module";
import { deepStrictEqual } from "node:assert";
const require = createRequire(import.meta.url);
const mcData = require("minecraft-data");

type Codec = Record<string, { entries: { key: string; value: unknown }[]; wire: string }>;
type Group = { tagType: string; tags: { tagName: string; entries: number[] }[] };
type TagEntry = string | { id: string; required?: boolean };
type Tag = { replace?: boolean; values: TagEntry[] };
const qualified = (s: string) => s.includes(":") ? s : `minecraft:${s}`;

export function vanillaTags(version: string, reports: string, vanilla: string, codec: Codec): Group[] {
  const report: Record<string, { entries: Record<string, { protocol_id: number }> }> =
    JSON.parse(readFileSync(join(reports, "registries.json"), "utf8"));
  // Static registries use Mojang's reported IDs. Synced registries use the exact entry order
  // written into Refract's registry_data packets, including when the client has the core pack.
  const ids = new Map(Object.entries(report).map(([key, { entries }]) =>
    [key, new Map(Object.entries(entries).map(([name, value]) => [name, value.protocol_id]))]));
  for (const [key, { entries }] of Object.entries(codec)) {
    ids.set(key, new Map(entries.map(({ key: name }, id) => [name, id])));
  }
  const groups = new Map<string, Map<string, Tag>>();
  const registryPaths = [...ids.keys()].sort((a, b) => b.length - a.length);
  for (const file of [...new Bun.Glob("data/*/tags/**/*.json").scanSync(vanilla)].sort()) {
    const [, namespace, , ...parts] = file.split("/");
    const path = parts.join("/");
    // Before 1.21 the block, item, fluid, entity type and game event folders were plural.
    const folder = (key: string) => {
      const name = key.split(":")[1];
      return [`${name}/`, `${name}s/`].find((f) => path.startsWith(f));
    };
    const reg = registryPaths.find((key) => folder(key));
    // The jar also holds server-only worldgen registries, which have no client-side IDs.
    if (!reg) continue;
    const name = `${namespace}:${path.slice(folder(reg)!.length, -5)}`;
    if (!groups.has(reg)) groups.set(reg, new Map());
    groups.get(reg)!.set(name, JSON.parse(readFileSync(join(vanilla, file), "utf8")));
  }
  const references = new Set<string>();
  function visit(node: unknown) {
    // Registry codecs serialize tag locations fully qualified; other # strings include RGB colors.
    if (typeof node === "string" && /^#[a-z0-9_.-]+:[a-z0-9_.\/-]+$/.test(node)) references.add(node.slice(1));
    if (node && typeof node === "object") Object.values(node).forEach(visit);
  }
  visit(codec);
  for (const name of references) {
    if (![...groups.values()].some((tags) => tags.has(name))) throw new Error(`Missing registry tag #${name} in ${version}`);
  }
  return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b)).map(([tagType, tags]) => {
    const entries = ids.get(tagType)!;
    const done = new Map<string, number[]>();
    const visiting = new Set<string>();
    function resolve(name: string): number[] {
      const cached = done.get(name);
      if (cached) return cached;
      if (visiting.has(name)) throw new Error(`Cyclic tag ${tagType} #${name}`);
      visiting.add(name);
      const out = new Set<number>();
      for (const value of tags.get(name)!.values) {
        const { id, required = true } = typeof value === "string" ? { id: value } : value;
        if (id.startsWith("#")) {
          const nested = qualified(id.slice(1));
          if (tags.has(nested)) { resolve(nested).forEach((n) => out.add(n)); continue; }
        } else {
          const entry = entries.get(qualified(id));
          if (entry !== undefined) { out.add(entry); continue; }
        }
        if (required) throw new Error(`Missing ${id} in ${tagType} #${name} (${version})`);
      }
      const resolved = [...out];
      done.set(name, resolved);
      visiting.delete(name);
      return resolved;
    }
    return { tagType, tags: [...tags.keys()].map((tagName) => ({ tagName, entries: resolve(tagName) })) };
  });
}

/** Writes `tables/config_<proto>.blood`: the vanilla registry and tag packets of one version. */
export function writeConfig(version: string, reports: string, vanilla: string, capture: { registries: Codec; tags: Group[] }) {
  const data = mcData(version);
  const proto = data.version.version;
  const rows = vanillaTags(version, reports, vanilla, capture.registries);
  const normalize = (groups: Group[]) => Object.fromEntries(groups.map(({ tagType, tags }) =>
    [tagType, Object.fromEntries(tags.map(({ tagName, entries }) => [tagName, [...entries].sort((a, b) => a - b)]))]));
  deepStrictEqual(normalize(rows), normalize(capture.tags), `${version}: generated tags must match the full vanilla wire inventory`);
  const types = data.protocol.configuration.toClient.types;
  const mappings = types.packet[1][0].type[1].mappings;
  const id = Object.keys(mappings).find((id) => mappings[id] === "tags");
  if (id === undefined) throw new Error(`No Configuration tags packet for ${version}`);
  const bytes: number[] = [];
  const varint = (n: number) => {
    while (n >= 128) { bytes.push((n & 127) | 128); n >>>= 7; }
    bytes.push(n);
  };
  const string = (s: string) => { const b = Buffer.from(s); varint(b.length); bytes.push(...b); };
  varint(Number(id));
  varint(rows.length);
  for (const { tagType, tags } of rows) {
    string(tagType);
    varint(tags.length);
    for (const { tagName, entries } of tags) {
      string(tagName);
      varint(entries.length);
      entries.forEach(varint);
    }
  }
  const raw = (s: string) => `r#"${s}"#`;
  const hex = (s: string) => s.match(/.{1,16000}/g)!.map(raw).join(",\n        ");
  // Before 1.20.5 one packet carries every registry, so only the first entry has its bytes.
  const packets = [...Object.values(capture.registries).map(({ wire }) => wire).filter(Boolean), Buffer.from(bytes).toString("hex")];
  const keys = Object.entries(capture.registries).map(([k, v]) => [k, ...v.entries.map(({ key }) => key)].join(" "));
  writeFileSync(new URL(`../tables/config_${proto}.blood`, import.meta.url),
    `// @generated by gen/generate.ts from Mojang ${version} vanilla tags, reports, and wire registries.\nnamespace refract\n\npub fn config_${proto}() -> Vec<Vec<str>> {\n    [\n${packets.map((s) => `        [${hex(s)}]`).join(",\n")}\n    ]\n}\n\npub fn registry_keys_${proto}() -> str {\n    ${raw(keys.join("\n"))}\n}\n`);
  console.log(`${version}: ${keys.length} synced registries (${Object.values(capture.registries).reduce((n, r) => n + r.entries.length, 0)} entries), ${rows.reduce((n, r) => n + r.tags.length, 0)} tags across ${rows.length} registries, ${bytes.length} tag packet bytes`);
}
