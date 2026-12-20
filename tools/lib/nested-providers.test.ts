// nested-providers: hand-built jar fixtures. Parents/paths/versions use the
// misleading shapes seen in the wild (META-INF/jars/ instead of jarjar/, a
// two-level chain, an interface-declared field) to prove selection follows
// metadata.json only, and refuses everything it cannot prove.
import { expect, test } from "bun:test";
import {
  buildProviderIndex, isSafeContainedPath, parseJarJarMetadata, rangeProvablyContains,
  type JarSource,
} from "./nested-providers.ts";

const u2 = (n: number) => { const b = Buffer.alloc(2); b.writeUInt16BE(n); return b; };
const u4 = (n: number) => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; };

type Member = { name: string; desc: string; access?: number };
type ClassSpec = {
  owner: string; superName?: string | null; interfaces?: string[]; access?: number;
  fields?: Member[]; methods?: Member[];
};

function classBytes(spec: ClassSpec): Buffer {
  const cp: Buffer[] = [];
  const utf8Idx = new Map<string, number>();
  const utf8 = (s: string) => {
    let hit = utf8Idx.get(s);
    if (hit === undefined) {
      hit = cp.length + 1;
      utf8Idx.set(s, hit);
      cp.push(Buffer.concat([Buffer.from([1]), u2(Buffer.byteLength(s)), Buffer.from(s)]));
    }
    return hit;
  };
  const classIdx = (name: string) => {
    utf8(name);
    cp.push(Buffer.concat([Buffer.from([7]), u2(utf8Idx.get(name)!)]));
    return cp.length;
  };
  const thisIdx = classIdx(spec.owner);
  const superIdx = spec.superName === null ? 0 : classIdx(spec.superName ?? "java/lang/Object");
  const ifaceIdx = (spec.interfaces ?? []).map(classIdx);
  const members = (list: Member[] = []) => Buffer.concat([
    u2(list.length),
    ...list.map((m) => Buffer.concat([u2(m.access ?? 0x0001), u2(utf8(m.name)), u2(utf8(m.desc)), u2(0)])),
  ]);
  const fieldsBuf = members(spec.fields);
  const methodsBuf = members(spec.methods);
  return Buffer.concat([
    Buffer.from([0xca, 0xfe, 0xba, 0xbe]), u2(0), u2(65), u2(cp.length + 1), ...cp,
    u2(spec.access ?? 0x0021), u2(thisIdx), u2(superIdx), u2(ifaceIdx.length), ...ifaceIdx.map(u2),
    fieldsBuf, methodsBuf, u2(0),
  ]);
}

function storedZip(entries: { name: string; data: Buffer }[]): Buffer {
  const parts: Buffer[] = []; const central: Buffer[] = []; let offset = 0;
  for (const e of entries) {
    const name = Buffer.from(e.name, "utf8");
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0); local.writeUInt16LE(20, 4);
    local.writeUInt32LE(e.data.length, 18); local.writeUInt32LE(e.data.length, 22);
    local.writeUInt16LE(name.length, 26);
    parts.push(local, name, e.data);
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 6);
    c.writeUInt32LE(e.data.length, 20); c.writeUInt32LE(e.data.length, 24);
    c.writeUInt16LE(name.length, 28); c.writeUInt32LE(offset, 42);
    central.push(c, name);
    offset += local.length + name.length + e.data.length;
  }
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0); eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10); eocd.writeUInt32LE(central.reduce((a, b) => a + b.length, 0), 12);
  eocd.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, ...central, eocd]);
}

const metadata = (jars: unknown[]) => Buffer.from(JSON.stringify({ jars }));
const contained = (group: string, artifact: string, version: string, path: string, range = `[${version},)`) =>
  ({ identifier: { group, artifact }, version: { range, artifactVersion: version }, path, isObfuscated: false });
const src = (label: string, bytes: Buffer): JarSource => ({ label, bytes });

const fluidAmounts = classBytes({
  owner: "earth/terrarium/lib/resources/fluid/util/FluidAmounts",
  methods: [{ name: "toPlatformAmount", desc: "(J)J" }, { name: "toMillibuckets", desc: "(J)J" }],
});
const json5Options = classBytes({
  owner: "de/marhali/json5/config/Json5Options",
  methods: [{ name: "builder", desc: "()Lde/marhali/json5/config/Json5Options$Builder;" }],
});

test("rangeProvablyContains is textual equality at an inclusive bound only", () => {
  expect(rangeProvablyContains("[0.0.10,)", "0.0.10")).toBe(true);
  expect(rangeProvablyContains("[2.0.0,3)", "2.0.0")).toBe(true);
  expect(rangeProvablyContains("[2.0.0]", "2.0.0")).toBe(true);
  expect(rangeProvablyContains("2.0.0", "2.0.0")).toBe(true);
  expect(rangeProvablyContains("[1.0,)", "2.0.0")).toBe(false); // needs a version ordering
  expect(rangeProvablyContains("(2.0.0,)", "2.0.0")).toBe(false); // exclusive bound
  expect(rangeProvablyContains("[1.0,2.0.0]", "2.0.0")).toBe(true);
  expect(rangeProvablyContains("[1.0,2.0]", "2.0.0")).toBe(false); // "2.0" != "2.0.0" textually: unproven
  expect(rangeProvablyContains("(,1.0),[2.0,)", "2.0.0")).toBe(false); // multi-restriction
});

test("path safety and metadata shape", () => {
  expect(isSafeContainedPath("META-INF/jars/x.jar")).toBe(true);
  expect(isSafeContainedPath("../evil.jar")).toBe(false);
  expect(isSafeContainedPath("/abs.jar")).toBe(false);
  expect(isSafeContainedPath("C:\\evil.jar")).toBe(false);
  expect(isSafeContainedPath("a//b.jar")).toBe(false);
  expect(() => parseJarJarMetadata("{}")).toThrow();
  expect(() => parseJarJarMetadata(JSON.stringify({ jars: [{ identifier: { group: "g" } }] }))).toThrow();
});

test("depth-1 provider under META-INF/jars/ (not jarjar/) is found by metadata path", () => {
  const resources = storedZip([{ name: "earth/terrarium/lib/resources/fluid/util/FluidAmounts.class", data: fluidAmounts }]);
  const providerRoot = storedZip([
    { name: "META-INF/jarjar/metadata.json", data: metadata([contained("earth.terrarium.lib", "lib-resources", "0.0.10", "META-INF/jars/lib-resources-0.0.10.jar")]) },
    { name: "META-INF/jars/lib-resources-0.0.10.jar", data: resources },
  ]);
  const caller = storedZip([{ name: "example/Caller.class", data: classBytes({ owner: "example/Caller" }) }]);
  const idx = buildProviderIndex([src("caller.jar", caller), src("provider-root.jar", providerRoot)]);
  expect(idx.selections).toEqual([expect.objectContaining({ artifact: "lib-resources", status: "selected", artifactVersion: "0.0.10" })]);
  const r = idx.lookupMember("earth/terrarium/lib/resources/fluid/util/FluidAmounts", { kind: "method", name: "toPlatformAmount", desc: "(J)J" });
  expect(r.status).toBe("found");
  if (r.status === "found") {
    expect(r.location.kind).toBe("nested-selected");
    expect(r.location.label).toBe("provider-root.jar!META-INF/jars/lib-resources-0.0.10.jar");
    expect(r.declaringOwner).toBe("earth/terrarium/lib/resources/fluid/util/FluidAmounts");
  }
});

test("depth-2 transitive provider (caller -> lib -> json5) is found", () => {
  const json5 = storedZip([{ name: "de/marhali/json5/config/Json5Options.class", data: json5Options }]);
  const lib = storedZip([
    { name: "META-INF/jarjar/metadata.json", data: metadata([contained("de.marhali", "json5-java", "3.0.0", "META-INF/jarjar/json5-java-3.0.0.jar")]) },
    { name: "META-INF/jarjar/json5-java-3.0.0.jar", data: json5 },
  ]);
  const caller = storedZip([
    { name: "META-INF/jarjar/metadata.json", data: metadata([contained("maven.modrinth", "apollib", "1.2.0", "META-INF/jarjar/apollib-1.2.0.jar")]) },
    { name: "META-INF/jarjar/apollib-1.2.0.jar", data: lib },
  ]);
  const idx = buildProviderIndex([src("litho-like.jar", caller)]);
  const r = idx.lookupMember("de/marhali/json5/config/Json5Options", { kind: "method", name: "builder", desc: "()Lde/marhali/json5/config/Json5Options$Builder;" });
  expect(r.status).toBe("found");
  if (r.status === "found")
    expect(r.location.label).toBe("litho-like.jar!META-INF/jarjar/apollib-1.2.0.jar!META-INF/jarjar/json5-java-3.0.0.jar");
});

test("a jar under META-INF/jarjar/ with no metadata entry is not a provider (stock-same)", () => {
  const hidden = storedZip([{ name: "de/marhali/json5/config/Json5Options.class", data: json5Options }]);
  const root = storedZip([{ name: "META-INF/jarjar/json5-java-3.0.0.jar", data: hidden }]);
  const idx = buildProviderIndex([src("root.jar", root)]);
  expect(idx.lookupMember("de/marhali/json5/config/Json5Options", { kind: "method", name: "builder" }).status).toBe("absent");
});

test("ambiguous distinct versions, and same version with different bytes, are never selected", () => {
  const mk = (version: string, tag: string) => storedZip([
    { name: "META-INF/jarjar/metadata.json", data: metadata([contained("g", "lib", version, "META-INF/jarjar/lib.jar")]) },
    { name: "META-INF/jarjar/lib.jar", data: storedZip([{ name: "example/Lib.class", data: classBytes({ owner: "example/Lib", methods: [{ name: tag, desc: "()V" }] }) }]) },
  ]);
  const diffVersion = buildProviderIndex([src("a.jar", mk("1.0", "v1")), src("b.jar", mk("2.0", "v2"))]);
  expect(diffVersion.selections[0].status).toBe("ambiguous");
  expect(diffVersion.lookupMember("example/Lib", { kind: "method", name: "v2", desc: "()V" }).status).toBe("nested-not-selected");

  const sameVersionOtherBytes = buildProviderIndex([src("a.jar", mk("1.0", "v1")), src("b.jar", mk("1.0", "other"))]);
  expect(sameVersionOtherBytes.selections[0].status).toBe("ambiguous");
  expect(sameVersionOtherBytes.lookupMember("example/Lib", { kind: "method", name: "v1", desc: "()V" }).status).toBe("nested-not-selected");
});

test("identical duplicates collapse to one selection with both occurrences", () => {
  const inner = storedZip([{ name: "example/Lib.class", data: classBytes({ owner: "example/Lib", methods: [{ name: "go", desc: "()V" }] }) }]);
  const mk = () => storedZip([
    { name: "META-INF/jarjar/metadata.json", data: metadata([contained("g", "lib", "1.0", "META-INF/jarjar/lib.jar")]) },
    { name: "META-INF/jarjar/lib.jar", data: inner },
  ]);
  const idx = buildProviderIndex([src("a.jar", mk()), src("b.jar", mk())]);
  expect(idx.selections[0].status).toBe("selected");
  expect(idx.selections[0].occurrences).toHaveLength(2);
  expect(idx.lookupMember("example/Lib", { kind: "method", name: "go", desc: "()V" }).status).toBe("found");
  const missing = storedZip([
    {name: "META-INF/jarjar/metadata.json", data: metadata([contained("g","lib","2.0","META-INF/jarjar/missing.jar")])},
  ]);
  const incomplete = buildProviderIndex([src("a.jar",mk()),src("b.jar",missing)]);
  expect(incomplete.selections[0].status).toBe("absent");
  expect(incomplete.lookupMember("example/Lib", {kind:"method",name:"go",desc:"()V"}).status).toBe("nested-not-selected");
});

test("missing and unsafe metadata paths yield no provider", () => {
  const missing = storedZip([
    { name: "META-INF/jarjar/metadata.json", data: metadata([contained("g", "lib", "1.0", "META-INF/jarjar/nope.jar")]) },
  ]);
  const idx = buildProviderIndex([src("root.jar", missing)]);
  expect(idx.selections[0].status).toBe("absent");
  expect(idx.selections[0].missingOccurrences).toBe(1);
  expect(idx.problems).toEqual([expect.objectContaining({ kind: "missing-path" })]);
  expect(idx.lookupMember("example/Lib", { kind: "method", name: "go" }).status).toBe("absent");

  const unsafe = storedZip([
    { name: "META-INF/jarjar/metadata.json", data: metadata([contained("g", "lib", "1.0", "../evil.jar")]) },
    { name: "../evil.jar", data: storedZip([{ name: "example/Lib.class", data: classBytes({ owner: "example/Lib" }) }]) },
  ]);
  const idx2 = buildProviderIndex([src("root.jar", unsafe)]);
  expect(idx2.selections[0].status).toBe("absent");
  expect(idx2.problems).toEqual([expect.objectContaining({ kind: "unsafe-path", detail: "../evil.jar" })]);
  expect(idx2.lookupMember("example/Lib", { kind: "method", name: "go" }).status).toBe("absent");
});

test("a range this file cannot prove is unverified, never selected on a guess", () => {
  const inner = storedZip([{ name: "example/Lib.class", data: classBytes({ owner: "example/Lib" }) }]);
  const root = storedZip([
    { name: "META-INF/jarjar/metadata.json", data: metadata([contained("g", "lib", "2.0", "META-INF/jarjar/lib.jar", "[1.0,)")]) },
    { name: "META-INF/jarjar/lib.jar", data: inner },
  ]);
  const idx = buildProviderIndex([src("root.jar", root)]);
  expect(idx.selections[0].status).toBe("unverified-range");
  expect(idx.lookupMember("example/Lib", { kind: "method", name: "go" }).status).toBe("nested-not-selected");
});

test("interface-declared field resolves through the implementing class (not nested)", () => {
  const platform = classBytes({
    owner: "example/Platform", access: 0x0601, superName: "java/lang/Object",
    fields: [{ name: "INSTANCE", desc: "Lexample/Platform;", access: 0x0019 }],
    methods: [{ name: "getConfig", desc: "()Lexample/Config;" }],
  });
  const proxy = classBytes({
    owner: "example/PlatformProxy", interfaces: ["example/Platform"],
    fields: [{ name: "platform", desc: "Lexample/Platform;", access: 0x0002 }],
    methods: [{ name: "ensureLoaded", desc: "()Lexample/Platform;" }],
  });
  const root = storedZip([
    { name: "example/Platform.class", data: platform },
    { name: "example/PlatformProxy.class", data: proxy },
  ]);
  const idx = buildProviderIndex([src("step-like.jar", root)]);
  const r = idx.lookupMember("example/PlatformProxy", { kind: "field", name: "INSTANCE", desc: "Lexample/Platform;" });
  expect(r.status).toBe("found");
  if (r.status === "found") {
    expect(r.declaringOwner).toBe("example/Platform");
    expect(r.via).toEqual(["example/PlatformProxy", "example/Platform"]);
    expect(r.location.kind).toBe("root");
  }
  // And a genuinely absent member on a present class stays member-not-found.
  const miss = idx.lookupMember("example/PlatformProxy", { kind: "field", name: "NOPE", desc: "I" });
  expect(miss.status).toBe("member-not-found");
  if (miss.status === "member-not-found") expect(miss.searched).toContain("example/Platform");
});

test("obfuscated contained jars are blocked, not selected", () => {
  const inner = storedZip([{ name: "example/Lib.class", data: classBytes({ owner: "example/Lib" }) }]);
  const root = storedZip([
    { name: "META-INF/jarjar/metadata.json", data: metadata([{ ...contained("g", "lib", "1.0", "META-INF/jarjar/lib.jar"), isObfuscated: true }]) },
    { name: "META-INF/jarjar/lib.jar", data: inner },
  ]);
  const idx = buildProviderIndex([src("root.jar", root)]);
  expect(idx.selections[0].status).toBe("blocked-obfuscated");
  expect(idx.lookupMember("example/Lib", { kind: "method", name: "go" }).status).toBe("nested-not-selected");
});
