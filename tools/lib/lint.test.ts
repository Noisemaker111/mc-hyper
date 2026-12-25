// Each class of bug from docs/HISTORY.md Stage 0, made impossible to reintroduce anywhere under tools/ (a fix used to land in
// one file and stay broken next door). Each rule names the incident and the one place that does it right.
import { test, expect } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { ROOT } from "./machine.ts";
import { manifest } from "./manifest.ts";

const TOOLS = join(ROOT, "tools");
const files = (d: string): string[] => readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(join(d, e.name)) : e.name.endsWith(".ts") && !e.name.endsWith(".test.ts") ? [join(d, e.name)] : []));
const SRC = files(TOOLS).map((f) => ({ f: relative(ROOT, f).replaceAll("\\", "/"), text: readFileSync(f, "utf8") }));
const hits = (re: RegExp, except: string[] = []) => SRC.filter(({ f }) => !except.includes(f)).flatMap(({ f, text }) => text.split("\n").map((l, i) => [l, i] as const).filter(([l]) => re.test(l) && !/^\s*(\/\/|\*)/.test(l)).map(([l, i]) => `${f}:${i + 1}: ${l.trim().slice(0, 120)}`));

test("no shell operators inside a Bun shell template (a Bun update broke `$` strings with && and >): use exec() argv", () => {
  const bad = SRC.flatMap(({ f, text }) => [...text.matchAll(/\$`([^`]*)`/g)].filter((m) => /&&|\|\||[|;<>]|(^|\s)cd\s/.test(m[1].replace(/\$\{[^}]*\}/g, ""))).map((m) => `${f}: $\`${m[1].slice(0, 80)}\``));
  expect(bad).toEqual([]);
});

test("no symlinked server trees (NeoForge could not read a mod's mixin config through a symlinked mods/): use linkTree", () => {
  expect(hits(/symlinkSync\(/, ["tools/lib/proc.ts"])).toEqual([]);
});

test("every pinned input has a checksum", () => {
  for (const [k, v] of Object.entries(manifest.vanilla)) { expect(v.server_sha1, `vanilla ${k}`).toMatch(/^[0-9a-f]{40}$/); expect(v.java, `vanilla ${k} java`).toBeGreaterThan(0); }
  for (const [k, v] of Object.entries(manifest.jdk)) { expect(v.sha256, `jdk ${k}`).toMatch(/^[0-9a-f]{64}$/); expect(v.url).toContain(encodeURIComponent(v.release).replace("%2B", "%2B")); }
  for (const t of [manifest.packs, manifest.loaders, manifest.files]) for (const [k, v] of Object.entries(t)) expect(v.sha1 ?? v.sha256, k).toMatch(/^[0-9a-f]{40}([0-9a-f]{24})?$/);
  expect(manifest.cargo.calcite).toBe("dist");
  expect(manifest.bun).toMatch(/^\d+\.\d+\.\d+$/);
});

test("PATH lookups go through machine.ts which() (Bun.which without a PATH ignores a program installed mid-run: rustup's cargo)", () => {
  expect(hits(/Bun\.which\((?![^)]*PATH)/)).toEqual([]);
});
