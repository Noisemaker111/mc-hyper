import { expect, test } from "bun:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { beginnings, mark, notProven, things, type Feature, type Thing } from "./list/list";
import { clientItems, itemsOf, used } from "./live";
import { Report } from "./report";
import { compareSends } from "./compare-sends";

const here = import.meta.dir, client = path.join(here, "../../blood-client/client");
const thing = (proof: string): Thing => ({ kind: "k", name: "n", where: "w", proof });
const check = (over: Partial<Feature> = {}): Feature => ({ id: "sky.noon/fog", pass: true, told: true, ...over });
const state = (features: Feature[], proof = "^sky\\.noon", weak: ReturnType<typeof notProven> = []) => mark([thing(proof)], features, weak)[0]!.state;

test("an entry is proven only by right answers about something vanilla does, from code the client runs", () => {
  expect(state([check()])).toBe("proven");
  expect(state([check(), check({ id: "sky.noon/light", pass: false })])).toBe("differs");
  expect(state([check({ told: false })])).toBe("silent");
  expect(state([check({ unused: "nothing calls it" })])).toBe("unused");
  expect(state([check()], "")).toBe("unasked");
  expect(state([check()], "^clouds\\.")).toBe("unasked");
  expect(state([check()], "^sky\\.noon", [{ kind: "k", name: /^n$/, why: "it cannot tell" }])).toBe("unasked");
});

test("a reason can take a proof away and never give one", () => {
  const weak = [{ kind: "k", name: /^n$/, why: "it cannot tell" }];
  expect(state([check({ pass: false })], "^sky\\.noon", weak)).toBe("differs");
  expect(() => mark([thing("")], [], [{ kind: "k", name: /^gone$/, why: "x" }])).toThrow();
  expect(() => mark(things(), [], notProven())).not.toThrow();
});

test("an answer that breaks off proves nothing of what came before", () => {
  const r = new Report("sky");
  r.asked("noon/fog"); r.unread("too short");
  expect(r.matched).toBe(0);
});

test("a packet said twice is not vanilla's packet", () => {
  const one = Buffer.from([7, 1, 2]), framed = Buffer.from([3, ...one]);
  const utf = (s: string) => Buffer.concat([Buffer.from([0, s.length]), Buffer.from(s)]), int = (n: number) => { const b = Buffer.alloc(4); b.writeInt32BE(n); return b; }, le = (n: number) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
  const said = Buffer.concat([int(1), utf("sends x"), utf("s"), Buffer.from([0, one.length]), one]);
  const wrong = (wire: Buffer) => { const r = new Report("sends"); compareSends(said, Buffer.concat([le(wire.length), wire]), r); return r.total - r.matched; };
  expect(wrong(framed)).toBe(0);
  expect(wrong(Buffer.concat([framed, framed]))).toBe(1);
  expect(wrong(Buffer.alloc(0))).toBe(1);
});

test("a send the client stops making no longer counts", () => {
  const copy = fs.mkdtempSync(path.join(os.tmpdir(), "live-"));
  try {
    for (const f of fs.readdirSync(client).filter((f) => f.endsWith(".blood"))) fs.copyFileSync(path.join(client, f), path.join(copy, f));
    const reason = () => used(copy, path.join(here, "answer")).packets.get("sends play/edit_book");
    expect(reason()).toBeUndefined();
    const main = path.join(copy, "main.blood"), text = fs.readFileSync(main, "utf8");
    expect(text).toContain("conn.send_edit_book(draft)");
    fs.writeFileSync(main, text.replaceAll("conn.send_edit_book(draft)", "true"));
    expect(reason()).toContain("send_edit_book");
  } finally { fs.rmSync(copy, { recursive: true, force: true }); }
});

test("a kind of pack file counts only while live code opens it", () => {
  const copy = fs.mkdtempSync(path.join(os.tmpdir(), "live-"));
  try {
    for (const f of fs.readdirSync(client).filter((f) => /.\.blood$/.test(f))) fs.copyFileSync(path.join(client, f), path.join(copy, f));
    const opens = () => { const { packKinds } = used(copy, path.join(here, "answer")); return ["lang", "textures/map", "shaders/core", "font/include", "gpu_warnlist.json", "textures/nothing"].map(packKinds); };
    expect(opens()).toEqual([true, true, true, true, fs.readdirSync(copy).some((f) => !/_tests\.blood$/.test(f) && f !== "resource_packs.blood" && fs.readFileSync(path.join(copy, f), "utf8").includes("read_gpu_warnlist(")), false]);
    const at = path.join(copy, "terrain_shaders.blood");
    fs.writeFileSync(at, fs.readFileSync(at, "utf8").replaceAll('"core/', '"gone/'));
    expect(opens()[2]).toBe(false);
  } finally { fs.rmSync(copy, { recursive: true, force: true }); }
});

test("what a shader or a comment says is not a call", () => {
  const [a] = itemsOf("x.blood", "fn a() {\n  // b()\n  c()\n}\n");
  expect([a!.names.has("b"), a!.names.has("c")]).toEqual([false, true]);
  expect(clientItems(client).some((i) => i.name === "main")).toBe(true);
});

test("a pattern is tried on every check it could match", () => {
  expect(beginnings("^a-b\\.stone/colour$")).toEqual(["a-b.stone/colour"]);
  expect(beginnings("^(slots|hands)\\.oak_door[ /]")).toEqual(["slots.oak_door", "hands.oak_door"]);
  expect(beginnings("^a\\.b |^c\\..*d$")).toEqual(["a.b ", "c."]);
  expect(beginnings("^ab?c")).toEqual(["a"]);
  expect(beginnings("^(a|b)?c")).toEqual([""]);
  expect(beginnings("charTyped,")).toEqual([""]);
  const every = [...new Set(things().map((t) => t.proof).filter(Boolean))], of = (p: string) => p.replace(/^\^|\$$/g, "").replace(/\\(.)/g, "$1");
  for (const p of every.filter((p) => !/[*+?()[\]{}|]/.test(p))) expect(beginnings(p).some((b) => of(p).startsWith(b))).toBe(true);
});
