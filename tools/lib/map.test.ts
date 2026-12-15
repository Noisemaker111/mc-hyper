// Server map finders (tools/map): one positive and one negative per finder on compiled fixtures
// (tools/map/fixtures, rebuilt with `bun tools/map/fixtures.ts`), settled against a stand-in platform the way a real
// scan settles against the game and loader jars. Runs without a JDK.
import { expect, test } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { ROOT } from "./machine.ts";
import { parseClass, type Entry } from "./jar.ts";
import { scanClasses } from "../map/jarscan.ts";
import { Corpus, type Row } from "../map/corpus.ts";

const FIX = join(ROOT, "tools", "map", "fixtures");
const walk = (d: string): string[] => readdirSync(d).flatMap((f) => statSync(join(d, f)).isDirectory() ? walk(join(d, f)) : [join(d, f)]);
const load = (set: string) => walk(join(FIX, "classes", set)).filter((f) => f.endsWith(".class")).map((f) => ({ name: relative(join(FIX, "classes", set), f).replaceAll("\\", "/").slice(0, -6), buf: readFileSync(f) }));
const entries = (cls: { name: string; buf: Buffer }[]): Entry[] => cls.map((c) => ({ name: `${c.name}.class`, size: c.buf.length, read: () => c.buf }));

function scan(): Row[] {
  const corpus = new Corpus();
  corpus.addLibraryEntries(entries(load("platform")), "platform");
  const results = (["mod", "other"] as const).map((id) => {
    const cls = load(id);
    const r = scanClasses(cls.map((c) => parseClass(c.buf)), { sha256: id, file: `${id}.jar`, nested: null, modId: id, version: "1", loader: "test" });
    corpus.addJar(r, new Map(entries(cls).map((e) => [e.name.slice(0, -6), e])));
    return r;
  });
  return results.flatMap((r) => r.candidates.map((c) => corpus.settle(r, c)).filter((x): x is Row => !!x));
}
const rows = scan();
const at = (finder: string, cls: string, method?: string) => rows.filter((r) => r.finder === finder && r.where.class === cls && (!method || r.where.method === method));

test("every fixture source has its compiled class (rebuild: bun tools/map/fixtures.ts)", () => {
  for (const set of ["platform", "mod", "other"]) {
    const src = walk(join(FIX, "src", set)).filter((f) => f.endsWith(".java")).map((f) => relative(join(FIX, "src", set), f).replaceAll("\\", "/").slice(0, -5));
    const cls = new Set(load(set).map((c) => c.name));
    for (const s of src) expect(cls.has(s), `${set}/${s}`).toBe(true);
  }
});

test("F1: a visited list checked and grown in one loop is found; the same walk with a hash set is not", () => {
  const walk = at("F1", "mod/Network", "walk");
  expect(walk.length).toBe(1);
  expect(walk[0].facts.variant).toBe("visited-list");
  expect(walk[0].facts.element).toBe("plat/Pos");
  expect(walk[0].facts.elementEquality).toBe("both"); // Pos overrides both: a hash index would agree with the list
  expect(walk[0].facts.escapes).toContain("returned");
  expect(at("F1", "mod/Network", "walkSet")).toEqual([]);
});

test("F1: a list the object keeps, checked in a method another mod calls in a loop, is found; the same check nobody loops over is not", () => {
  const get = at("F1", "mod/ControllerHandler", "get");
  expect(get.length).toBe(1);
  expect(get[0].facts.variant).toBe("held-list-per-call");
  expect(get[0].facts.calledInLoopThrough).toEqual(["plat/Handler"]);
  expect(at("F1", "mod/ControllerHandler", "has")).toEqual([]);
});

test("F2: a worklist walk started by a platform callback is found; the same walk from no callback is not", () => {
  const w = at("F2", "mod/PipeBlock", "markDirty");
  expect(w.length).toBe(1);
  expect(String((w[0].facts.entries as string[])[0])).toContain("neighborChanged");
  expect(String((w[0].facts.entries as string[])[0])).toContain("plat/Block");
  expect(at("F2", "mod/Util")).toEqual([]);
  // the same method's visited list is an F1 row too
  expect(at("F1", "mod/PipeBlock", "markDirty").length).toBe(1);
});

test("F3: a repeat-safe notification once per element (through forEach and a lambda) is found; a call that pushes per element is not", () => {
  const n = rows.filter((r) => r.finder === "F3" && r.where.class === "mod/Controller");
  expect(n.length).toBe(1);
  expect(n[0].facts.call).toBe("mod/Controller.setChanged()V");
  expect(String(n[0].facts.calleeDeclaredBy)).toContain("plat/BlockEntity");
  expect(at("F3", "mod/Renderer")).toEqual([]);
});

test("F4: a slot search per insert attempt is found; a copy of every slot is not", () => {
  const ins = at("F4", "mod/Pusher", "insert");
  expect(ins.length).toBe(1);
  expect((ins[0].facts.loop as any).perAttempt).toBe("caller-loop");
  expect(at("F4", "mod/Pusher", "copy")).toEqual([]);
});

test("rows name the jar, the method and a shape hash that does not depend on the constant pool layout", () => {
  for (const r of rows) {
    expect(r.status).toBe("found");
    expect(r.jar.sha256.length).toBeGreaterThan(0);
    expect(r.where.shapeHash).toMatch(/^[0-9a-f]{16}$/);
  }
  const again = scan();
  expect(again.map((r) => r.where.shapeHash)).toEqual(rows.map((r) => r.where.shapeHash));
});

test("no mod, package or game class names in finder logic (rejected-fixes #7): only JDK types are named", () => {
  const bad: string[] = [];
  for (const f of ["bytecode.ts", "finders.ts", "corpus.ts", "jarscan.ts", "scan.ts", "cost.ts", "exercise.ts", "plan-f1.ts", "fix.ts", "show.ts"]) {
    readFileSync(join(ROOT, "tools", "map", f), "utf8").split("\n").forEach((l, i) => {
      if (/^\s*(\/\/|\/\*|\*)/.test(l)) return;
      const code = l.replace(/\/\/.*$/, "");
      if (/["'`](net|com|org|de|mekanism|appeng|dev|top|me|io)\/[a-z]/.test(code) || /minecraft|neoforge|fabric(?!\.mod\.json)|forge(?!-legacy|")|setChanged|markDirty|getSlots|IItemHandler/.test(code.replace(/["'](neoforge|forge|fabric|quilt)["']|META-INF\/(neoforge\.)?mods\.toml|fabric\.mod\.json|quilt\.mod\.json/g, "")))
        bad.push(`tools/map/${f}:${i + 1}: ${l.trim().slice(0, 100)}`);
    });
  }
  expect(bad).toEqual([]);
});
