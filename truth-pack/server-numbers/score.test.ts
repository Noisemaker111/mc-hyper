import { test, expect } from "bun:test";
import { join } from "node:path";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import { tmpdir } from "node:os";
import { analyzeFamilyFiles, familyCacheKey, publishOnce } from "./score";

test("touches invalidates when the player setup called by the dynamic body route changes", () => {
  const familyFiles = analyzeFamilyFiles(join(import.meta.dir, "answer/families"));
  const input = (kind: string) => readFileSync(join(import.meta.dir, "recorded", `touches.${kind}.gz`));
  const asked = input("asked"), said = input("said"), text = gunzipSync(asked).toString();
  const key = () => familyCacheKey({ coreHash: "same", binary: "same", familyFiles }, "touches", text, asked, said, "same");
  const before = key();
  const player = familyFiles.get("block_items.blood")!;
  const saved = player.hash;
  player.hash = "changed";
  expect(key()).not.toBe(before);
  player.hash = saved;
  expect(key()).toBe(before);
});

test("two scorers share one compilation and a failure releases the store", async () => {
  const dir = mkdtempSync(join(tmpdir(), "number-build-"));
  const binary = join(dir, "ready");
  try {
    await expect(publishOnce(dir, binary, async () => { throw new Error("build failed"); })).rejects.toThrow("build failed");
    const code = `
      import { publishOnce } from "./score.ts";
      import { appendFileSync, writeFileSync } from "node:fs";
      const work = process.env.PROOF_WORK;
      await publishOnce(work, work + "/ready", async () => {
        appendFileSync(work + "/calls", "compile");
        await Bun.sleep(100);
        writeFileSync(work + "/ready", "finished");
      });
    `;
    const run = () => Bun.spawn([process.execPath, "-e", code], {
      cwd: import.meta.dir, env: { ...process.env, PROOF_WORK: dir }, windowsHide: true,
    }).exited;
    expect(await Promise.all([run(), run()])).toEqual([0, 0]);
    expect(readFileSync(join(dir, "calls"), "utf8")).toBe("compile");
    expect(readFileSync(binary, "utf8")).toBe("finished");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
