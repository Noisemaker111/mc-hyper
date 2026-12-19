import { test, expect } from "bun:test";
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathBetween, queryBatch, queryPath } from "../api-path.ts";

const digest = (text: string) => createHash("sha256").update(text).digest("hex");
const start = "stock/A.click:()V";
const end = "stock/C.insert:()V";
const middle = "stock/B.route:(I)V";
const missing = "external/D.call:()V";
const declarations = [
  "method\tstock/A\tclick\t()V\t1\ta\tb\t()V",
  "method\tstock/B\troute\t(I)V\t1\tf\tg\t(I)V",
  "method\tstock/B\troute\t()V\t1\tf\tg\t()V",
  "method\tstock/C\tinsert\t()V\t1\tz\tv\t()V",
].join("\r\n");
const edges = [
  [start, "GETFIELD", end], [start, "INVOKEDYNAMIC", end],
  [start, "INVOKESTATIC", middle], [middle, "INVOKEVIRTUAL", start],
  [middle, "INVOKEVIRTUAL", missing], [missing, "INVOKESPECIAL", end],
].map(row => row.join("\t"));

test("ignores field access, dynamic edges and cycles", () => {
  expect(pathBetween(edges, start, end)).toEqual([start, middle, missing, end]);
  expect(() => pathBetween(edges, end, start)).toThrow("No recorded");
});

test("briefs require intact verified inputs and exclude bound or unresolved methods", async () => {
  const dir = mkdtempSync(join(tmpdir(), "mc-api-path-"));
  const write = (file: string, data: string) => Bun.write(join(dir, file), data);
  const plan = () => queryPath(dir, "server", "A.click", end, "place one");
  const refs = edges.join("\n");
  const report = {
    pins: {}, scope: "insertion",
    inventory: {server: {declarations: digest(declarations), references: digest(refs)}},
    bindings: {[end]: "rust::insert"},
  };
  try {
    await write("surface.json", JSON.stringify(report));
    await write("server/declarations.tsv", declarations);
    await write("server/references.tsv", refs);
    const route = await queryPath(dir, "server", start, end);
    expect(Array.isArray(route)).toBe(true);
    await expect(queryPath(dir, "server", "B.route", end)).rejects.toThrow("matches 2");
    await expect(plan()).rejects.toThrow("verified.json");
    await write("verified.json", JSON.stringify({...report, control: "wrong output rejected"}));
    await write("META-INF/versions.list", digest("stock") + "\t1.21.1\t1.21.1/server-1.21.1.jar");
    const jar = "META-INF/versions/1.21.1/server-1.21.1.jar";
    await write(jar, "stock");
    const result = await plan();
    if (Array.isArray(result)) throw Error("Expected worker briefs");
    expect(result.unresolved).toEqual([missing]);
    expect(result.tasks).toHaveLength(2);
    expect(result.tasks[1].task).toContain("g:(I)V");
    for (const [index, task] of result.tasks.entries()) {
      expect(task.task.startsWith("Needs this PC:")).toBe(process.platform === "win32" && /^[a-z]:[\\/]/i.test(dir));
      expect(task.task).toContain([start, middle][index]);
      for (const label of ["Goal:", "Inputs:", "Ownership:", "Proof:", "Stop:"])
        expect(task.task).toContain(label);
    }
    const batch = () => queryBatch(dir, "server", [
      {from: start, to: end}, {from: "A.click", to: end, action: "place one"},
    ]);
    expect(await batch()).toEqual([route, result]);
    await write(jar, "other");
    await expect(batch()).rejects.toThrow("Changed stock jar");
    await expect(plan()).rejects.toThrow("Changed stock jar");
    await write("server/references.tsv", refs + "\n");
    await expect(plan()).rejects.toThrow("Changed stock evidence");
    await expect(batch()).rejects.toThrow("Changed stock evidence");
  } finally {
    rmSync(dir, {recursive: true, force: true});
  }
});
