import { describe, expect, test } from "bun:test";
import {
  countLinks, locateShim, oracleCoverage, originalKind, parseOracleMap, parseShimLinks, ratchetProblems, renderOracleMap,
  shimKey, unresolved,
} from "./shim-links.ts";

const HEADER = "kind\towner\tname\tdescriptor\taudit\tresolution\towner_layer\tdeclaring\tdeclaring_layer\taccess\tmissing_ancestor\tsame_name";
const table = (...rows: string[][]) => [HEADER, ...rows.map((r) => r.join("\t"))].join("\n") + "\n";
const LINKS = table(
  ["method", "java/lang/Thread", "currentThread", "()Ljava/lang/Thread;", "native-boundary", "declared", "jmods", "java/lang/Thread", "jmods", "0x0109", "-", "-"],
  ["method", "java/io/File", "exists", "()Z", "native-boundary", "declared", "jmods", "java/io/File", "jmods", "0x0001", "-", "-"],
  ["method", "java/util/ArrayList", "stream", "()Ljava/util/stream/Stream;", "original-in-jmods", "inherited", "jmods", "java/util/Collection", "jmods", "0x0001", "-", "-"],
  ["method", "java/lang/Math", "clamp", "(III)I", "original-in-jmods", "signature-blind", "jmods", "-", "-", "-", "-", "java/lang/Math.clamp:(JII)I"],
  ["method", "java/util/Map", "<init>", "()V", "original-in-jmods", "signature-blind", "jmods", "-", "-", "-", "-", "-"],
  ["method", "mchyper/runtime/IdResolver", "indexOf", "(Ljava/util/List;Ljava/lang/Object;)I", "unmapped", "owner-missing", "-", "-", "-", "-", "-", "-"],
  ["method", "dev/mod/Api", "go", "()V", "unmapped", "declared", "mods", "dev/mod/Api", "mods", "0x0001", "-", "-"],
  ["field", "net/minecraft/world/level/material/Fluids", "WATER", "Lnet/minecraft/world/level/material/Fluid;", "static-field", "signature-blind", "minecraft", "-", "-", "-", "-", "net/minecraft/world/level/material/Fluids.WATER:Lnet/minecraft/world/level/material/FlowingFluid;"],
  ["field", "net/minecraft/core/Direction", "CODEC", "Lnet/minecraft/util/StringRepresentable$EnumCodec;", "static-field", "declared", "minecraft", "net/minecraft/core/Direction", "minecraft", "0x0019", "-", "-"],
);

describe("shim links", () => {
  const rows = parseShimLinks(LINKS);

  test("counts resolved, pack-mod-only, signature-blind and owner-missing separately", () => {
    const methods = countLinks(rows, "method");
    expect(methods).toEqual({ total: 7, resolved: 3, resolvedInPackMods: 1, signatureBlind: 2, descriptorMismatch: 1, ownerMissing: 1 });
    expect(unresolved(methods)).toBe(3);
    expect(countLinks(rows, "field")).toEqual({ total: 2, resolved: 1, resolvedInPackMods: 0, signatureBlind: 1, descriptorMismatch: 1, ownerMissing: 0 });
  });

  test("rejects a table from an older server build", () => {
    expect(() => parseShimLinks("kind\towner\n")).toThrow(/rebuild/);
  });

  test("field keys keep a separator", () => {
    expect(shimKey(rows[7])).toBe("net/minecraft/world/level/material/Fluids.WATER:Lnet/minecraft/world/level/material/Fluid;");
    expect(shimKey(rows[0])).toBe("java/lang/Thread.currentThread()Ljava/lang/Thread;");
  });

  test("classifies what each native-boundary shim stands in for", () => {
    expect(originalKind(rows[0])).toBe("native");
    expect(originalKind(rows[1])).toBe("bytecode");
    expect(originalKind(rows[3])).toBe("signature-blind");
  });

  test("oracle map covers every native-boundary shim and keeps recorded status", () => {
    const first = renderOracleMap(rows, new Map());
    const map = parseOracleMap(first);
    expect([...map.keys()]).toEqual(["java/io/File.exists()Z", "java/lang/Thread.currentThread()Ljava/lang/Thread;"]);
    expect(map.get("java/lang/Thread.currentThread()Ljava/lang/Thread;")).toMatchObject({ original: "native", call: "static", status: "pending" });
    expect(map.get("java/io/File.exists()Z")?.oracle_check).toContain("receiver");
    // An operator records a verified oracle run; regeneration keeps it.
    const edited = first.replace(/(java\/io\/File\texists\t.*)\tpending/, "$1\tverified run-42");
    const again = parseOracleMap(renderOracleMap(rows, parseOracleMap(edited)));
    expect(again.get("java/io/File.exists()Z")?.status).toBe("verified run-42");
    expect(oracleCoverage(rows, again)).toEqual({ boundary: 2, mapped: 2, verified: 1, missing: [], stale: [] });
  });

  test("a new native-boundary shim without an oracle row is missing; a deleted one is stale", () => {
    const map = parseOracleMap(renderOracleMap(rows.filter((r) => r.name !== "exists"), new Map()));
    map.set("java/lang/Gone.x()V", { owner: "java/lang/Gone", name: "x", descriptor: "()V", original: "native", call: "static", oracle_check: "", scenario: "", status: "verified r" });
    const coverage = oracleCoverage(rows, map);
    expect(coverage.missing).toEqual(["java/io/File.exists()Z"]);
    expect(coverage.stale).toEqual(["java/lang/Gone.x()V"]);
    expect(coverage.verified).toBe(0);
  });
});

describe("locateShim", () => {
  const sources = [
    { path: "a.rs", lines: ['reg(loader, state, count, owner, "clamp", "(III)I", |_, _, a| {'] },
    { path: "b.rs", lines: ['const M: &str = "java/lang/Math";', "", 'reg(loader, &state, &mut count, M,', '    "clamp",', '    "(III)I",'] },
    { path: "c.rs", lines: ['("indexOf", "(Ljava/util/List;Ljava/lang/Object;)I")'] },
  ];
  test("prefers the file that names the owner", () => {
    expect(locateShim(sources, { owner: "java/lang/Math", name: "clamp", descriptor: "(III)I" })).toBe("b.rs:4");
  });
  test("falls back to a name+descriptor match elsewhere, else undefined", () => {
    expect(locateShim(sources, { owner: "mchyper/runtime/IdResolver", name: "indexOf", descriptor: "(Ljava/util/List;Ljava/lang/Object;)I" })).toBe("c.rs:1");
    expect(locateShim(sources, { owner: "x/Y", name: "nope", descriptor: "()V" })).toBeUndefined();
  });
});

describe("reference ratchet", () => {
  const base = { original: 100, shims: 10, staticShims: 5, inventedOpen: 1, unresolvedShims: 3, unresolvedStaticShims: 2 };
  test("passes when nothing got worse", () => {
    expect(ratchetProblems({ ...base, shims: 9, unresolvedShims: 2 }, base)).toEqual([]);
  });
  test("fails when unresolved shim keys rise even if the total shim count fell", () => {
    expect(ratchetProblems({ ...base, shims: 9, unresolvedShims: 4 }, base)).toEqual([
      "shims with no original member (signature-blind or owner missing) rose 3 -> 4",
    ]);
    expect(ratchetProblems({ ...base, unresolvedStaticShims: 3 }, base)[0]).toContain("static field shims with no original field");
  });
  test("an older baseline without the new keys does not fail", () => {
    const { unresolvedShims: _u, unresolvedStaticShims: _s, ...old } = base;
    expect(ratchetProblems({ ...base, unresolvedShims: 99, unresolvedStaticShims: 99 }, old)).toEqual([]);
  });
  test("fails when a native-boundary shim has no oracle check row", () => {
    const problems = ratchetProblems(base, base, { boundary: 1, mapped: 0, verified: 0, missing: ["java/io/File.exists()Z"], stale: [] });
    expect(problems[0]).toContain("--write-oracle-map");
  });
});
