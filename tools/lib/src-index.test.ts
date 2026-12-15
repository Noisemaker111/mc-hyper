// src-index: real fixture bytecode in -> TSV rows -> query back out (input -> mutation -> round-trip).
import { expect, test } from "bun:test";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import { formatIndexTsv, indexClassBytes, parseProguardMappings, queryIndexTsv } from "../src-index.ts";

const networkBytes = readFileSync(join(ROOT, "tools", "map", "fixtures", "classes", "mod", "mod", "Network.class"));
const posBytes = readFileSync(join(ROOT, "tools", "map", "fixtures", "classes", "platform", "plat", "Pos.class"));

// Mojang mapping lines list the deobfuscated name first; Network.walk(Pos,int)List is the fixture method.
const mappingsText = [
  "example.network.Network -> mod/Network:",
  "    java.util.List traverse(plat.Pos,int) -> walk",
  "    int count -> size",
  "example.network.Position -> plat/Pos:",
  "    int xCoord -> x",
  "    example.network.Position shifted(int) -> next",
  "",
].join("\n");

test("indexClassBytes emits class, field and method rows with a shape hash for coded methods", () => {
  const rows = [...indexClassBytes(networkBytes, "fixture.jar"), ...indexClassBytes(posBytes, "fixture.jar")];
  const classes = rows.filter((r) => r.kind === "class");
  const methods = rows.filter((r) => r.kind === "method");
  const fields = rows.filter((r) => r.kind === "field");
  expect(classes.map((r) => r.owner)).toEqual(["mod/Network", "plat/Pos"]);
  expect(fields).toEqual([expect.objectContaining({ owner: "plat/Pos", member: "x", desc: "I", jar: "fixture.jar" })]);
  expect(methods.map((r) => r.member)).toContain("walk");
  const walk = methods.find((r) => r.member === "walk")!;
  expect(walk.desc).toBe("(Lplat/Pos;I)Ljava/util/List;");
  expect(walk.shapeHash).toMatch(/^[0-9a-f]{16}$/);
  // deterministic: same bytes in, byte-identical TSV out
  expect(formatIndexTsv(rows)).toBe(formatIndexTsv(indexClassBytes(networkBytes, "fixture.jar").concat(indexClassBytes(posBytes, "fixture.jar"))));
});

test("ProGuard mappings remap symbols to deobfuscated names while owner/member keep bytecode names", () => {
  const mappings = parseProguardMappings(mappingsText);
  expect(mappings.classByObf.get("mod/Network")).toBe("example.network.Network");
  expect(mappings.methodByObf.get("mod/Network.walk(Lplat/Pos;I)Ljava/util/List;")).toBe("traverse");
  const rows = indexClassBytes(networkBytes, "fixture.jar", mappings);
  expect(rows[0]).toEqual(expect.objectContaining({ kind: "class", symbol: "example.network.Network", owner: "mod/Network" }));
  const walk = rows.find((r) => r.kind === "method" && r.member === "walk")!;
  expect(walk.symbol).toBe("example.network.Network.traverse");
  // unmapped methods keep their bytecode name in the symbol
  const walkSet = rows.find((r) => r.member === "walkSet")!;
  expect(walkSet.symbol).toBe("example.network.Network.walkSet");
});

test("TSV round-trips through queryIndexTsv: substring, regex, kind filter and limit all bite", () => {
  const tsv = formatIndexTsv([...indexClassBytes(networkBytes, "fixture.jar"), ...indexClassBytes(posBytes, "fixture.jar")]);
  expect(queryIndexTsv(tsv, { pattern: "WALK" }).total).toBe(2);
  expect(queryIndexTsv(tsv, { pattern: "walk", kind: "method", limit: 1 }).matches).toHaveLength(1);
  expect(queryIndexTsv(tsv, { pattern: "walk", kind: "field" }).total).toBe(0);
  expect(queryIndexTsv(tsv, { pattern: "/^mod\\/Network\\.walk/" }).total).toBe(2);
  expect(queryIndexTsv(tsv, { pattern: "plat/Pos" }).total).toBeGreaterThan(0);
  expect(queryIndexTsv(tsv, { pattern: "no-such-symbol-zzz" })).toEqual({ matches: [], total: 0 });
  const x = queryIndexTsv(tsv, { pattern: "x", kind: "field" });
  expect(x.matches[0]).toEqual(expect.objectContaining({ symbol: "plat/Pos.x", kind: "field", desc: "I" }));
});

test("CLI build+query over a real .class directory mutates state on disk and reads it back", () => {
  const dir = mkdtempSync(join(tmpdir(), "src-index-"));
  const out = join(dir, "index.tsv");
  const build = Bun.spawnSync(["bun", join(ROOT, "tools", "src-index.ts"), "build", join(ROOT, "tools", "map", "fixtures", "classes", "mod"), "--out", out], { stdout: "pipe", stderr: "pipe" });
  expect(build.exitCode).toBe(0);
  expect(new TextDecoder().decode(build.stdout)).toMatch(/indexed classes=7 methods=\d+ fields=\d+/);
  const query = Bun.spawnSync(["bun", join(ROOT, "tools", "src-index.ts"), "query", "walk", "--index", out, "--kind", "method", "--limit", "5"], { stdout: "pipe", stderr: "pipe" });
  expect(query.exitCode).toBe(0);
  const text = new TextDecoder().decode(query.stdout);
  expect(text).toContain("mod/Network.walk");
  expect(text).toMatch(/matches=3/);
  const zero = Bun.spawnSync(["bun", join(ROOT, "tools", "src-index.ts"), "query", "zzz-no-match", "--index", out], { stdout: "pipe", stderr: "pipe" });
  expect(zero.exitCode).toBe(0);
  expect(new TextDecoder().decode(zero.stdout)).toContain("matches=0");
  const bad = Bun.spawnSync(["bun", join(ROOT, "tools", "src-index.ts"), "query", "walk", "--bogus"], { stdout: "pipe", stderr: "pipe" });
  expect(bad.exitCode).toBe(2);
  writeFileSync(join(dir, "unused.txt"), "");
});
