import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { SAID_IN, published, said } from "../../truth-pack/server/published.ts";

test("README.md and scoreboard.md say the score the scorer wrote down", () => {
  for (const f of SAID_IN) {
    const page = readFileSync(join(resolve(import.meta.dir, "../.."), f), "utf8");
    expect(page).toBe(said(page, published()));
  }
});
