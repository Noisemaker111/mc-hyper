// mod-scoop: compiled artifacts (fixture classes and a hand-built stored jar) and Java source parsing.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import { scoopClassBytes, scoopJarBytes, scoopJavaSource, formatScoop } from "../mod-scoop.ts";

const FIX = join(ROOT, "tools", "map", "fixtures");
const networkClass = readFileSync(join(FIX, "classes", "mod", "mod", "Network.class"));

const JAVA_SAMPLE = `
package example.deep;

import java.util.List;
import static java.util.Objects.requireNonNull;

/** A doc comment mentioning x.contains(y) and @Fake that must not be counted. */
@Mixin(Target.class)
public class Widget implements Handler {
  private List<String> items;
  private String label = "items.remove(0)";

  @Inject(method = "tick")
  public boolean tick(List<String> seen, String needle) {
    requireNonNull(seen);
    for (String s : seen) {
      if (items.contains(s)) items.remove(s);
    }
    int at = items.indexOf(needle);
    while (at >= 0) break;
    return at >= 0;
  }

  @Override public int size() { return items.size(); }
}

interface Handler { int size(); }
record Pair(String left, String right) {}
`;

test("java source: package, imports, types, annotations, methods and collection patterns", () => {
  const s = scoopJavaSource(JAVA_SAMPLE, "Widget.java");
  expect(s.kind).toBe("java");
  expect(s.pkg).toBe("example.deep");
  expect(s.imports).toContain("java.util.List");
  expect(s.imports).toContain("static java.util.Objects.requireNonNull".replace("static ", ""));
  expect(s.types.map((t) => t.name)).toEqual(["Widget", "Handler", "Pair"]);
  expect(s.types.map((t) => t.kind)).toEqual(["class", "interface", "record"]);
  expect(s.annotations).toContain("Mixin");
  expect(s.annotations).toContain("Inject");
  expect(s.annotations).not.toContain("Fake");
  const tick = s.methods.find((m) => m.name === "tick");
  expect(tick).toBeDefined();
  expect(tick!.owner).toBe("Widget");
  expect(tick!.signature).toContain("tick(List<String> seen, String needle)");
  expect(tick!.annotations).toContain("Inject");
  expect(tick!.loops).toBeGreaterThanOrEqual(2);
  expect(tick!.patterns.contains).toBe(1);
  expect(tick!.patterns.remove).toBe(1);
  expect(tick!.patterns.indexOf).toBe(1);
  expect(s.patterns.contains).toBe(1);
  expect(s.patterns.indexOf).toBe(1);
  expect(s.methods.some((m) => m.name === "size")).toBe(true);
});

test("java source: --method and --class filters narrow filteredMethods", () => {
  const byMethod = scoopJavaSource(JAVA_SAMPLE, "Widget.java", { method: "tick" });
  expect(byMethod.filteredMethods.map((m) => m.name)).toEqual(["tick"]);
  const byClass = scoopJavaSource(JAVA_SAMPLE, "Widget.java", { classFilter: "Widget" });
  expect(byClass.filteredMethods.length).toBeGreaterThan(0);
  expect(byClass.filteredMethods.every((m) => m.owner === "Widget")).toBe(true);
  const noMatch = scoopJavaSource(JAVA_SAMPLE, "Widget.java", { classFilter: "Nope" });
  expect(noMatch.filteredMethods).toEqual([]);
});

test("class bytes: identity, external packages and a filtered method with loops and shape hash", () => {
  const s = scoopClassBytes(networkClass, { fileName: "Network.class" });
  expect(s.kind).toBe("class");
  expect(s.className).toBe("mod/Network");
  expect(s.methods).toBeGreaterThanOrEqual(2);
  expect(s.externalPackages.length).toBeGreaterThan(0);
  expect(s.externalPackages.length).toBeLessThanOrEqual(8);

  const filtered = scoopClassBytes(networkClass, { classFilter: "Network", method: "walk" });
  expect(filtered.filteredMethods.length).toBe(1);
  const m = filtered.filteredMethods[0];
  expect(m.name).toBe("walk");
  expect(m.shapeHash).toMatch(/^[0-9a-f]{16}$/);
  expect(m.loops).toBeGreaterThanOrEqual(1);
  expect(m.invokesCount).toBeGreaterThan(0);
  expect(m.signature.startsWith("walk(")).toBe(true);
});

test("class bytes: Server Map rows match on class, method and shape hash", () => {
  const probe = scoopClassBytes(networkClass, { method: "walk" });
  const hash = probe.filteredMethods[0].shapeHash!;
  const rows = [
    { finder: "FX", where: { class: "mod/Network", method: "walk", shapeHash: hash } },
    { finder: "FX", where: { class: "mod/Network", method: "walk", shapeHash: "0000000000000000" } },
    { finder: "FX", where: { class: "mod/Network", method: "other", shapeHash: hash } },
  ];
  const s = scoopClassBytes(networkClass, { method: "walk", mapRows: rows });
  expect(s.filteredMethods[0].mapMatches).toBe(1);
});

function storedZip(entries: { name: string; data: Buffer }[]): Buffer {
  const parts: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  for (const e of entries) {
    const name = Buffer.from(e.name, "utf8");
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0, 8);
    local.writeUInt32LE(e.data.length, 18);
    local.writeUInt32LE(e.data.length, 22);
    local.writeUInt16LE(name.length, 26);
    parts.push(local, name, e.data);
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0);
    c.writeUInt16LE(20, 4);
    c.writeUInt16LE(20, 6);
    c.writeUInt32LE(e.data.length, 20);
    c.writeUInt32LE(e.data.length, 24);
    c.writeUInt16LE(name.length, 28);
    c.writeUInt32LE(offset, 42);
    central.push(c, name);
    offset += local.length + name.length + e.data.length;
  }
  const cd = Buffer.concat(central);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cd.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, cd, eocd]);
}

test("jar bytes: identity fallback, class and mixin config census, filtered methods", () => {
  const jar = storedZip([
    { name: "mod/Network.class", data: networkClass },
    { name: "example.mixins.json", data: Buffer.from("{}", "utf8") },
    { name: "notes.txt", data: Buffer.from("plain", "utf8") },
  ]);
  const s = scoopJarBytes(jar, { fileName: "sample.jar" });
  expect(s.kind).toBe("jar");
  expect(s.modId).toBe("sample");
  expect(s.classes).toBe(1);
  expect(s.methods).toBeGreaterThanOrEqual(2);
  expect(s.mixinConfigs).toEqual(["example.mixins.json"]);
  expect(s.externalPackages.length).toBeGreaterThan(0);

  const filtered = scoopJarBytes(jar, { fileName: "sample.jar", classFilter: "Network", method: "walk" });
  expect(filtered.filteredMethods.length).toBe(1);
  expect(filtered.filteredMethods[0].loops).toBeGreaterThanOrEqual(1);
  expect(formatScoop(filtered).length).toBeLessThanOrEqual(2048);
});

test("compact output stays within 2 KB", () => {
  const s = scoopJavaSource(JAVA_SAMPLE.repeat(20), "Widget.java");
  expect(formatScoop(s).length).toBeLessThanOrEqual(2048);
  const jb = scoopJarBytes(storedZip([{ name: "mod/Network.class", data: networkClass }]), { fileName: "sample.jar", classFilter: "Network" });
  expect(formatScoop(jb).length).toBeLessThanOrEqual(2048);
});

function runCli(args: string[]): { code: number; out: string } {
  const p = Bun.spawnSync(["bun", join(ROOT, "tools", "mod-scoop.ts"), ...args], { stdout: "pipe", stderr: "pipe" });
  return { code: p.exitCode, out: `${p.stdout.toString()}${p.stderr.toString()}` };
}

test("CLI: java fixture compacts, --json parses, unknown flag exits 2", () => {
  const src = join(FIX, "src", "mod", "mod", "Network.java");
  const compact = runCli([src]);
  expect(compact.code).toBe(0);
  expect(compact.out.length).toBeLessThanOrEqual(2048);
  expect(compact.out).toContain("Network");

  const json = runCli([src, "--json"]);
  expect(json.code).toBe(0);
  const parsed = JSON.parse(json.out) as { kind: string; pkg: string };
  expect(parsed.kind).toBe("java");

  const bad = runCli([src, "--bogus"]);
  expect(bad.code).toBe(2);

  const missing = runCli([]);
  expect(missing.code).toBe(2);
});

test("CLI: class fixture with --method prints the filtered signature", () => {
  const cls = join(FIX, "classes", "mod", "mod", "Network.class");
  const r = runCli([cls, "--class", "Network", "--method", "walk"]);
  expect(r.code).toBe(0);
  expect(r.out).toContain("walk(");
  expect(r.out).toContain("hash=");
});
