import { test, expect } from "bun:test";
import { join } from "node:path";
import { readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import { analyzeFamilyFiles, familyCacheKey } from "./score";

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
