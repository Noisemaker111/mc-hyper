// Tests for M3 Server Map F1 allocation planner (tools/map/plan-f1.ts) on the compiled fixture classes.
import { expect, test } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { ROOT } from "./machine.ts";
import { parseClass, type ClassFile, type Entry } from "./jar.ts";
import { scanClasses } from "../map/jarscan.ts";
import { Corpus, type Row } from "../map/corpus.ts";
import { planF1Row } from "../map/plan-f1.ts";

const FIX = join(ROOT, "tools", "map", "fixtures");
const walk = (d: string): string[] => readdirSync(d).flatMap((f) => statSync(join(d, f)).isDirectory() ? walk(join(d, f)) : [join(d, f)]);
const load = (set: string) => walk(join(FIX, "classes", set)).filter((f) => f.endsWith(".class")).map((f) => ({ name: relative(join(FIX, "classes", set), f).replaceAll("\\", "/").slice(0, -6), buf: readFileSync(f) }));
const entries = (cls: { name: string; buf: Buffer }[]): Entry[] => cls.map((c) => ({ name: `${c.name}.class`, size: c.buf.length, read: () => c.buf }));

function scanFixtures() {
  const corpus = new Corpus();
  corpus.addLibraryEntries(entries(load("platform")), "platform");
  const modCls = load("mod");
  const modParsed = new Map<string, ClassFile>(modCls.map((c) => { const cf = parseClass(c.buf); return [cf.name, cf]; }));
  const results = (["mod", "other"] as const).map((id) => {
    const cls = load(id);
    const r = scanClasses(cls.map((c) => parseClass(c.buf)), { sha256: id, file: `${id}.jar`, nested: null, modId: id, version: "1", loader: "test" });
    corpus.addJar(r, new Map(entries(cls).map((e) => [e.name.slice(0, -6), e])));
    return r;
  });
  const rows = results.flatMap((r) => r.candidates.map((c) => corpus.settle(r, c)).filter((x): x is Row => !!x));
  return { rows, modParsed };
}

test("planF1Row resolves local visited-list and held-list field allocations to exact ArrayList/LinkedList sites with shapeHash", () => {
  const { rows, modParsed } = scanFixtures();
  const netWalk = rows.find((r) => r.finder === "F1" && r.where.class === "mod/Network" && r.where.method === "walk")!;
  expect(netWalk).toBeDefined();
  const resWalk = planF1Row(netWalk, modParsed);
  expect(resWalk.fix).toBeDefined();
  expect(resWalk.fix?.family).toBe("F1-indexed-list");
  expect(resWalk.fix?.kind).toBe("ArrayList");
  expect(resWalk.fix?.allocs.length).toBe(1);
  expect(resWalk.fix?.allocs[0].class).toBe("mod/Network");
  expect(resWalk.fix?.allocs[0].method).toBe("walk");
  expect(resWalk.fix?.allocs[0].shapeHash).toBe(netWalk.where.shapeHash);

  const ctrlGet = rows.find((r) => r.finder === "F1" && r.where.class === "mod/ControllerHandler" && r.where.method === "get")!;
  expect(ctrlGet).toBeDefined();
  const resCtrl = planF1Row(ctrlGet, modParsed);
  expect(resCtrl.fix).toBeDefined();
  expect(resCtrl.fix?.kind).toBe("ArrayList");
  expect(resCtrl.fix?.allocs[0].class).toBe("mod/ControllerHandler");
  expect(resCtrl.fix?.allocs[0].method).toBe("<init>");
  expect(resCtrl.fix?.allocs[0].shapeHash).toMatch(/^[0-9a-f]{16}$/);
});

test("planF1Row rejects rows with mismatched equals-only or hashCode-only element contracts", () => {
  const { rows, modParsed } = scanFixtures();
  const netWalk = rows.find((r) => r.finder === "F1" && r.where.class === "mod/Network" && r.where.method === "walk")!;
  const badRow: Row = { ...netWalk, facts: { ...netWalk.facts, elementEquality: "equals-only" } };
  const res = planF1Row(badRow, modParsed);
  expect(res.fix).toBeUndefined();
  expect(res.reason).toContain("incompatible element equality");
});
