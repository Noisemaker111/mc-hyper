import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { score, Timeline, type Expected } from "../../truth-pack/server/compare.ts";
import type { Fact } from "../../truth-pack/server/facts.ts";
import { SAID_IN, published, said } from "../../truth-pack/server/published.ts";

test("README.md and scoreboard.md say the score the scorer wrote down", () => {
  for (const f of SAID_IN) {
    const page = readFileSync(join(resolve(import.meta.dir, "../.."), f), "utf8");
    expect(page).toBe(said(page, published()));
  }
});

test("a step's extra is not what the next step is owed", () => {
  const thrown = (at: number): Fact => ({ at, facet: "motion", key: "zombie is thrown", value: "", event: true });
  const steps: Expected[] = [
    { name: "one", from: 0, to: 1000, must: [["motion", "zombie is thrown", null, 900, 950, 1, 2]], may: [] },
    { name: "two", from: 1000, to: 2000, must: [["motion", "zombie is thrown", null, 24, 69]], may: [] },
  ];
  const matched = (...at: number[]) => score("r", steps, new Timeline(at.map(thrown))).map((r) => r.matched);
  expect(matched(940, 1008)).toEqual([true, true]);
  expect(matched(930, 950, 1008)).toEqual([true, true]); // the extra is still allowed
  expect(matched(940)).toEqual([true, false]);
});
