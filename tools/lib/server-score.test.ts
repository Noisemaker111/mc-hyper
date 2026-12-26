import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { both, score, Timeline, type Expected } from "../../truth-pack/server/compare.ts";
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

test("another client's round forgives what only its shorter script brings about", () => {
  const step = (name: string, may: string[] = [], must: Expected["must"] = []): Expected => ({ name, from: 0, to: 1000, must, may });
  const armour = "chat chat.type.advancement.task(StockBot, obtain_armor)";
  const [first] = both([step("left")], [step("page-9", [], [["player", armour, null, 1, 2]]), step("left", ["experience"])], new Set(["left"]));
  expect(first.may).toContain(armour); // earned on a page this client never comes to
  expect(first.may).toContain("sound random.levelup"); // the level's sound before 1.9
  const [known] = both([step("page-9"), step("left")], [step("page-9", [], [["player", armour, null, 1, 2]]), step("left")], new Set(["left"])).slice(1);
  expect(known.may).not.toContain(armour);
});

test("what answers a page not asked for is not held against the step before it", () => {
  const steps: Expected[] = [{ name: "one", from: 0, to: 1000, must: [["player", "health", "1", 5, 9]], may: [] }, { name: "three", from: 2000, to: 3000, must: [], may: [] }];
  const at = (when: number) => score("r", steps, new Timeline([{ at: 7, facet: "player", key: "health", value: "1", event: false }, { at: when, facet: "player", key: "chat mode", value: "", event: true }] as Fact[]))[0].matched;
  expect(at(1000)).toBe(true);
  expect(at(999)).toBe(false);
});
