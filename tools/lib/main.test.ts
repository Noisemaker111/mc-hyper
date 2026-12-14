// main() end to end, as a real tool process: Ctrl-C mid-run stops the child cleanly, starts no next round, writes
// status "interrupted" and exits 130 (the "Ctrl-C started the next round" incident); preflight failures exit 2 in
// seconds before anything starts; a failed body exits 1 with the cause in status.json.
import { test, expect, beforeAll } from "bun:test";
import { mkdirSync, writeFileSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { ROOT } from "./machine.ts";

const T = join(ROOT, ".runs", "test-main");
beforeAll(() => { rmSync(T, { recursive: true, force: true }); mkdirSync(T, { recursive: true }); });
const RUN = JSON.stringify(join(import.meta.dir, "run.ts"));

function tool(name: string, body: string) {
  const p = join(T, `${name}.ts`);
  writeFileSync(p, `import { main } from ${RUN};\n${body}`);
  return p;
}
const statusOf = (stderr: string) => {
  const log = stderr.match(/log (\S+\/run\.log)\s*$/m)?.[1];
  return JSON.parse(readFileSync(log!.replace(/run\.log$/, "status.json"), "utf8"));
};

test("Ctrl-C: the running child stops cleanly, no next round starts, status interrupted, exit 130", async () => {
  const marks = join(T, "rounds.txt");
  const p = tool("rounds", `
await main("rounds", {}, async (run) => {
  for (let r = 1; r <= 3; r++) {
    run.check();
    require("node:fs").appendFileSync(${JSON.stringify(marks)}, "round " + r + "\\n");
    const c = run.spawn("srv" + r, [process.execPath, "-e", 'console.log("up"); for await (const l of console) if (l === "stop") { console.log("saved"); process.exit(0); }'], { cwd: ${JSON.stringify(T)}, stdin: "pipe", stopLine: "stop" });
    await c.exited;
  }
});`);
  const proc = Bun.spawn([process.execPath, p], { stdout: "pipe", stderr: "pipe" });
  await Bun.sleep(1500);
  proc.kill("SIGINT");
  const code = await proc.exited;
  const err = await new Response(proc.stderr).text();
  expect(code).toBe(130);
  expect(readFileSync(marks, "utf8").trim().split("\n")).toEqual(["round 1"]);
  expect(err).toContain("saved"); // the child got the console stop and exited by itself
  const st = statusOf(err);
  expect(st.status).toBe("interrupted");
  expect(st.code).toBe(130);
}, 30_000);

test("preflight failure: exit 2 in seconds, nothing started, every cause listed", async () => {
  const p = tool("pre", `await main("pre", { vanilla: ["0.0.1-nope"], bins: ["no-such-bin-xyz"] }, async () => { throw new Error("body must not run"); });`);
  const t0 = Date.now();
  const proc = Bun.spawn([process.execPath, p], { stdout: "pipe", stderr: "pipe" });
  const code = await proc.exited;
  const err = await new Response(proc.stderr).text();
  expect(code).toBe(2);
  expect(Date.now() - t0).toBeLessThan(5000);
  expect(err).toContain("no-such-bin-xyz");
  expect(err).toContain("bun tools/pin.ts vanilla 0.0.1-nope");
  expect(err).not.toContain("body must not run");
  expect(statusOf(err).status).toBe("preflight");
}, 30_000);

test("a failing child fails the run with its exit described, status failed, exit 1", async () => {
  const p = tool("fail", `
import { RunFailure } from ${RUN};
await main("fail", {}, async (run) => {
  const c = run.spawn("jvm", [process.execPath, "-e", 'console.log("Error: Could not find or load main class net.minecraft.Main"); process.exit(1)'], { cwd: ${JSON.stringify(T)} });
  await c.exited;
  throw new RunFailure("server exited during start: " + c.describeExit());
});`);
  const proc = Bun.spawn([process.execPath, p], { stdout: "pipe", stderr: "pipe" });
  const code = await proc.exited;
  const err = await new Response(proc.stderr).text();
  expect(code).toBe(1);
  expect(err).toContain("Could not find or load main class");
  const st = statusOf(err);
  expect(st.status).toBe("failed");
  expect(st.cause).toContain("server exited during start");
}, 30_000);
