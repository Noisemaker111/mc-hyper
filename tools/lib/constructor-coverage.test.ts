// constructor-coverage: tiny hand-built class/jar fixtures in a temp run dir.
// The fixture owners deliberately use misleading names (a "client" path with
// no @Mod dist element) to prove classification follows bytecode, not names.
import { afterAll, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import {
  classifyEvidence, classifyRun, modClassEvidence, parseAnnotations, supportedConstructor,
  type ModClassEvidence,
} from "./constructor-coverage.ts";
import { parseClass } from "./jar.ts";

const sha256 = (b: Uint8Array | string) => new Bun.CryptoHasher("sha256").update(b).digest("hex");
const u2 = (n: number) => { const b = Buffer.alloc(2); b.writeUInt16BE(n); return b; };
const u4 = (n: number) => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; };
const DIST = "Lnet/neoforged/api/distmarker/Dist;";
const MOD = "Lnet/neoforged/fml/common/Mod;";
const ONLYIN = "Lnet/neoforged/api/distmarker/OnlyIn;";

type AnnSpec = { type: string; value?: string; dist?: string[]; distSingle?: string; onlyIn?: string };

function classBytes(owner: string, inits: string[], anns: AnnSpec[] = []): Buffer {
  const cp: Buffer[] = [];
  const utf8Idx = new Map<string, number>();
  const utf8 = (s: string) => {
    const hit = utf8Idx.get(s);
    if (hit) return hit;
    utf8Idx.set(s, cp.length + 1);
    cp.push(Buffer.concat([Buffer.from([1]), u2(Buffer.byteLength(s)), Buffer.from(s)]));
    return cp.length;
  };
  const classIdx = (name: string) => {
    utf8(name);
    cp.push(Buffer.concat([Buffer.from([7]), u2(utf8Idx.get(name)!)]));
    return cp.length;
  };
  const thisIdx = classIdx(owner);
  const superIdx = classIdx("java/lang/Object");
  const initIdx = utf8("<init>");
  const descIdx = inits.map(utf8);
  const enumValue = (name: string) => Buffer.concat([Buffer.from("e"), u2(utf8(DIST)), u2(utf8(name))]);
  const annBody = Buffer.concat([
    u2(anns.length),
    ...anns.map((a) => {
      const pairs: Buffer[] = [];
      let pairCount = 0;
      if (a.distSingle !== undefined) { pairs.push(u2(utf8("dist")), enumValue(a.distSingle)); pairCount++; }
      if (a.dist) { pairs.push(u2(utf8("dist")), Buffer.from("["), u2(a.dist.length), ...a.dist.map(enumValue)); pairCount++; }
      if (a.onlyIn !== undefined) { pairs.push(u2(utf8("value")), enumValue(a.onlyIn)); pairCount++; }
      if (a.value !== undefined) { pairs.push(u2(utf8("value")), Buffer.from("s"), u2(utf8(a.value))); pairCount++; }
      return Buffer.concat([u2(utf8(a.type)), u2(pairCount), ...pairs]);
    }),
  ]);
  const annNameIdx = anns.length ? utf8("RuntimeVisibleAnnotations") : 0;
  const methods = Buffer.concat([
    u2(inits.length),
    ...inits.map((_, i) => Buffer.concat([u2(0x0001), u2(initIdx), u2(descIdx[i]), u2(0)])),
  ]);
  const classAttrs = anns.length
    ? Buffer.concat([u2(1), u2(annNameIdx), u4(annBody.length), annBody])
    : u2(0);
  return Buffer.concat([
    Buffer.from([0xca, 0xfe, 0xba, 0xbe]), u2(0), u2(65), u2(cp.length + 1), ...cp,
    u2(0x0021), u2(thisIdx), u2(superIdx), u2(0), u2(0), methods, classAttrs,
  ]);
}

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

const BUS = "(Lnet/neoforged/bus/api/IEventBus;)V";
const mod = (id: string, extra: Partial<AnnSpec> = {}): AnnSpec => ({ type: MOD, value: id, ...extra });
const jarWith = (owner: string, inits: string[], anns: AnnSpec[]) =>
  storedZip([{ name: owner + ".class", data: classBytes(owner, inits, anns) }]);

// Fixture jars: 1 attempted control, 2 filtered/dist, 3 unsupported,
// 4+5 duplicate owner, 6 no @Mod anywhere, 7 nested-only (+dist overlap),
// 8 filtered trap (client path + @OnlyIn but no @Mod dist), 9 selected class missing.
const inner7 = storedZip([
  { name: "example/NestedClient.class", data: classBytes("example/NestedClient", [BUS], [mod("nested_client", { distSingle: "CLIENT" })]) },
  { name: "example/NestedServer.class", data: classBytes("example/NestedServer", [BUS], [mod("nested_server")]) },
]);
const jars: Buffer[] = [
  jarWith("example/Control", [BUS], [mod("control")]),
  jarWith("example/Filtered", [BUS], [mod("filtered", { dist: ["CLIENT"] })]),
  jarWith("example/NeedsContainer", ["(Lexample/UnknownContainer;)V"], [mod("needs")]),
  jarWith("example/Dup", [BUS], [mod("dup")]),
  storedZip([
    { name: "example/Dup.class", data: classBytes("example/Dup", [BUS], [mod("dup")]) },
    { name: "notes.txt", data: Buffer.from("twin") },
  ]),
  storedZip([
    { name: "example/Plain.class", data: classBytes("example/Plain", ["()V"]) },
    { name: "META-INF/neoforge.mods.toml", data: Buffer.from('modLoader = "lowcodefml"\n[[mods]]\nmodId = "plain"\n') },
  ]),
  storedZip([
    { name: "example/Wrapper.class", data: classBytes("example/Wrapper", ["()V"]) },
    { name: "META-INF/jarjar/inner.jar", data: inner7 },
  ]),
  jarWith("trap/client/ClientTrap", [BUS], [
    { type: ONLYIN, onlyIn: "CLIENT" },
    mod("trap"),
  ]),
  jarWith("example/Other", ["()V"], []),
];

const dir = mkdtempSync(join(tmpdir(), "constructor-coverage-"));
const jarPaths = jars.map((bytes, i) => {
  const path = join(dir, `jar${i + 1}.jar`);
  writeFileSync(path, bytes);
  return path;
});
writeFileSync(join(dir, "inputs.tsv"), jars.map((b, i) => `${i + 1}\t${sha256(b)}\t${jarPaths[i]}`).join("\n") + "\n");
writeFileSync(join(dir, "selected.tsv"), [
  "1\texample/Control", "2\texample/Filtered", "3\texample/NeedsContainer",
  "8\ttrap/client/ClientTrap", "9\texample/Gone",
].join("\n") + "\n");
writeFileSync(join(dir, "attempts.tsv"), [
  `1\texample/Control\tcontrol\t${BUS}\treturned\t\t`,
  "2\texample/Filtered\t\t\tfiltered\t\t",
  "3\texample/NeedsContainer\tneeds\t\tunsupported_constructor\t\t",
  "8\ttrap/client/ClientTrap\t\t\tfiltered\t\t",
  "9\texample/Gone\t\t\tfiltered\t\t",
].join("\n") + "\n");
writeFileSync(join(dir, "ambiguous.tsv"), "4\texample/Dup\n5\texample/Dup\n");
afterAll(() => rmSync(dir, { recursive: true, force: true }));

test("supportedConstructor mirrors the probe injection set", () => {
  expect(supportedConstructor(["()V", BUS, "(Lnet/neoforged/bus/api/IEventBus;Lnet/neoforged/fml/ModContainer;)V"]))
    .toBe("(Lnet/neoforged/bus/api/IEventBus;Lnet/neoforged/fml/ModContainer;)V");
  expect(supportedConstructor(["(I)V"])).toBeUndefined();
  const concrete = "Lnet/neoforged/fml/javafmlmod/FMLModContainer;";
  expect(supportedConstructor([`(${concrete})V`])).toBe(`(${concrete})V`);
  expect(supportedConstructor([`(${concrete}${concrete})V`])).toBeUndefined();
  expect(supportedConstructor(["(Lnet/neoforged/bus/api/IEventBus;)I"])).toBeUndefined();
  expect(supportedConstructor([])).toBeUndefined();
});

test("annotation parsing reads @Mod dist (array and single enum) and @OnlyIn from bytecode", () => {
  const cf = parseClass(classBytes("example/X", [BUS], [mod("x", { dist: ["CLIENT", "DEDICATED_SERVER"] })]));
  expect(modClassEvidence(cf)).toMatchObject({ modId: "x", dist: ["CLIENT", "DEDICATED_SERVER"], distExcluded: false });
  const single = parseClass(classBytes("example/Y", [BUS], [mod("y", { distSingle: "CLIENT" })]));
  expect(modClassEvidence(single)).toMatchObject({ modId: "y", dist: ["CLIENT"], distExcluded: true });
  const trap = parseClass(classBytes("trap/client/ClientTrap", [BUS], [{ type: ONLYIN, onlyIn: "CLIENT" }, mod("trap")]));
  expect(parseAnnotations(trap).map((a) => a.type)).toEqual([ONLYIN, MOD]);
  expect(modClassEvidence(trap)).toMatchObject({ dist: null, distExcluded: false, onlyIn: ["CLIENT"] });
});

test("classifyEvidence never infers dist from names and flags unexplained filtering unknown", () => {
  const ev: ModClassEvidence = {
    owner: "trap/client/ClientTrap", source: "root", modType: MOD, modId: "trap",
    dist: null, distExcluded: false, onlyIn: ["CLIENT"], inits: [BUS], supportedInit: BUS,
    annotationTypes: [ONLYIN, MOD],
  };
  const labels = classifyEvidence({
    selectedOwners: [ev.owner], ambiguousOwners: [],
    attempts: [{ owner: ev.owner, modId: "", descriptor: "", status: "filtered" }],
    relevant: [ev], foundRoot: 0, foundNested: 0, missingOwners: [], scanErrors: 0,
  });
  expect(labels).toEqual(["unknown"]);
});

test("classifyRun counts unique jars per non-exclusive label and keeps a clean negative control", async () => {
  const fingerprint = () => [...jarPaths, join(dir, "inputs.tsv"), join(dir, "selected.tsv"),
    join(dir, "attempts.tsv"), join(dir, "ambiguous.tsv")].map((p) => sha256(readFileSync(p)));
  const before = fingerprint();
  const report = await classifyRun(dir, { controls: [1], expectedZeroAttempts: 8 });
  expect(fingerprint()).toEqual(before);
  expect(report.zeroAttemptJars).toBe(8);
  expect(report.cohorts).toEqual({
    "no-selected": 4, "selected-only-filtered": 3, "selected-only-unsupported": 1, "selected-mixed": 0,
  });
  expect(report.labels).toEqual({
    "dist-excluded": 2, "unsupported-injection": 1, "duplicate-owner-excluded": 2,
    "no-selected-entry": 4, "nested-mod-only": 1, "no-mod-annotation": 1, "unknown": 2,
  });
  expect(report.labelJars["dist-excluded"]).toEqual([2, 7]);
  const byJar = new Map(report.jars.map((j) => [j.jar, j]));
  expect(byJar.get(7)!.labels).toEqual(["dist-excluded", "no-selected-entry", "nested-mod-only"]);
  expect(byJar.get(4)!.labels).toEqual(["duplicate-owner-excluded", "no-selected-entry"]);
  expect(byJar.get(6)!.labels).toEqual(["no-selected-entry", "no-mod-annotation"]);
  expect(byJar.get(6)!.metadataLoaders).toEqual(["lowcodefml"]);
  expect(byJar.get(8)!.labels).toEqual(["unknown"]);
  expect(byJar.get(9)!.labels).toEqual(["unknown"]);
  expect(byJar.get(9)!.missingOwners).toEqual(["example/Gone"]);
  expect(report.controls).toEqual([expect.objectContaining({ jar: 1, attempted: true, labels: [] })]);
});

test("CLI: --json report, digest pin and control validation exit codes", () => {
  const cli = join(ROOT, "tools", "constructor-coverage.ts");
  const run = (args: string[]) => {
    const p = Bun.spawnSync(["bun", cli, ...args], { stdout: "pipe", stderr: "pipe" });
    return { code: p.exitCode, out: p.stdout.toString(), err: p.stderr.toString() };
  };
  const good = run([dir, "--control", "1", "--expected-zero", "8", "--json"]);
  expect(good.code).toBe(0);
  expect(JSON.parse(good.out).labels["dist-excluded"]).toBe(2);
  expect(run([dir, "--inputs-sha256", "0".repeat(64)]).code).toBe(2);
  expect(run([dir, "--control", "2"]).code).toBe(2);
  expect(run([dir, "--expected-zero", "3"]).code).toBe(2);
});
