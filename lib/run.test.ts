import {expect, test} from "bun:test";
import {exec} from "./run";

test("inherited constructor output still checks exit status and respects quiet capture", async () => {
  const cmd = [process.execPath, "-e", 'console.log("observed"); console.error("diagnostic")'];
  const child = await exec(cmd, {inheritOutput:true});
  expect(child.code).toBe(0);
  expect(child.out).toBe("");
  for (const inheritOutput of [true, false]) {
    const {out} = await exec(cmd, {quiet:true, inheritOutput});
    expect(out).toContain("observed");
    expect(out).toContain("diagnostic");
  }
  await expect(exec([process.execPath, "-e", "process.exit(17)"], {inheritOutput:true})).rejects.toThrow("exit 17");
});
