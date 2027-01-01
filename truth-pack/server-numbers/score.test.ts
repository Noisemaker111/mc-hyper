import { test, expect } from "bun:test";
import { join } from "node:path";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import { tmpdir } from "node:os";
import { analyzeFamilyFiles, apart, byCause, familyCacheKey, publishOnce } from "./score";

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

test("editing goals.blood does not invalidate unrelated families like packets or loot", () => {
  const familyFiles = analyzeFamilyFiles(join(import.meta.dir, "answer/families"));
  expect(familyFiles.get("goals.blood")!.deps.size).toBeLessThan(familyFiles.size);
  expect(familyFiles.get("block_actions.blood")!.prefixes.length).toBeGreaterThan(0);
  expect(familyFiles.get("bodies.blood")!.prefixes.length).toBeGreaterThan(0);
  expect(familyFiles.get("effects.blood")!.prefixes.length).toBeGreaterThan(0);
  expect(familyFiles.get("impacts.blood")!.prefixes.length).toBeGreaterThan(0);
  expect(familyFiles.get("liquids.blood")!.prefixes.length).toBeGreaterThan(0);
  const input = (family: string, kind: string) => readFileSync(join(import.meta.dir, "recorded", `${family}.${kind}.gz`));
  const checkUnaffected = (family: string) => {
    const asked = input(family, "asked"), said = input(family, "said"), text = gunzipSync(asked).toString();
    const key = () => familyCacheKey({ coreHash: "same", binary: "same", familyFiles }, family, text, asked, said, "same");
    const before = key();
    const goals = familyFiles.get("goals.blood")!;
    const saved = goals.hash;
    goals.hash = "changed";
    expect(key()).toBe(before);
    goals.hash = saved;
  };
  checkUnaffected("packets");
  checkUnaffected("loot");
  checkUnaffected("recipes");
  checkUnaffected("mobs");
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

test("the compiled comparison keeps question order, uncertain fields and scene details", async () => {
  const { buildJudge, compared } = await import("./score");
  const dir = mkdtempSync(join(tmpdir(), "numbers-compare-"));
  try {
    const q = Buffer.from("S icy 🌨\nQ a/x+b/y first\nQ a/x second\nQ a/x+b/y third\nQ b/y fourth\n");
    const v = Buffer.from("ok\ndice=? fixed=y\nexpected\n\n");
    const a = Buffer.from("ok\ndice=7 fixed=y\nactual\n\n");
    const binary = await buildJudge();
    const run = (actual: Buffer, suffix: string) => {
      const files = ["q", "v", "a", suffix].map(f => join(dir, f));
      [q, v, actual].forEach((data, i) => writeFileSync(files[i]!, data));
      const result = Bun.spawnSync([binary, ...files]);
      expect(result.exitCode).toBe(0);
      return files[3]!;
    };
    const wrong = { scene: "icy 🌨", asked: "third", vanilla: "expected", ours: "actual" };
    expect(compared(readFileSync(run(a, "report"), "utf8"), q, v, a)).toEqual([
      ["a/x", { right: 2, wrong: 1, first: [wrong], stirred: true }],
      ["b/y", { right: 2, wrong: 1, first: [wrong], stirred: true }],
    ]);
    expect(existsSync(run(Buffer.from("ok\n"), "short"))).toBe(false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}, 30000);

test("a goal that vanilla never ran proves nothing, however right the answer", async () => {
  const { buildJudge, compared, showsSomething } = await import("./score");
  const dir = mkdtempSync(join(tmpdir(), "numbers-never-"));
  try {
    const q = Buffer.from("Q goal/idle a\nQ goal/idle b\nQ goal/woken a\nQ goal/woken b\nQ goal/silent a\n");
    const v = Buffer.from("looks=0,0 ran=never\nran=never\nlooks=0,0 ran=never x=1\nlooks=0,0 ran=1-4\n\n");
    const files = ["q", "v", "a", "report"].map(f => join(dir, f));
    [q, v, v].forEach((data, i) => writeFileSync(files[i]!, data));
    expect(Bun.spawnSync([await buildJudge(), ...files]).exitCode).toBe(0);
    const stirred = Object.fromEntries(compared(readFileSync(files[3]!, "utf8"), q, v, v).map(([t, r]) => [t, r.stirred === true]));
    expect(stirred).toEqual({ "goal/idle": false, "goal/woken": true, "goal/silent": false });
    expect(v.toString().split("\n").slice(0, 5).map(showsSomething)).toEqual([false, false, false, true, false]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}, 30000);
test("wrong things are told together when they are wrong in the same words", () => {
  expect(apart("Health=17 Motion.1=-0.07 heard=a", "Health=16 Motion.1=-0.07 heard=a")).toEqual({ what: "Health", vanilla: "Health=17", ours: "Health=16" });
  expect(apart("answer=false x=?", "answer=true heard=b x=3")).toEqual({ what: "answer and heard", vanilla: "answer=false", ours: "answer=true heard=b" });
  const wrong = (vanilla: string, ours: string) => ({ right: 0, wrong: 1, first: [{ scene: "", asked: "q", vanilla, ours }] });
  const said = byCause([["a/1", wrong("x=1", "x=2")], ["a/2", wrong("Health=3", "Health=4")], ["b/3", wrong("Health=5", "")]]);
  expect(said.indexOf("2 things differ in Health: a/2, b/3")).toBeGreaterThan(-1);
  expect(said.indexOf("1 thing differs in x: a/1")).toBeGreaterThan(said.indexOf("2 things differ"));
});
