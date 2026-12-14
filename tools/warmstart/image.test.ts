// A restore must refuse when what the checkpoint was made from changed (docs/warmstart.md "When it refuses"). These
// replay each class on a throwaway pack and JDK folder: an edited config, an added mod, a CPU without a feature the
// checkpoint's CPU had, a changed JDK. Needs docker (the container image id is part of the check).
import { test, expect } from "bun:test";
import { mkdtempSync, mkdirSync, writeFileSync, utimesSync, rmSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { treeFingerprint, restoreChecks, cpuFacts, containerImageId, type Manifest } from "./image.ts";

const hasDocker = Bun.spawnSync(["docker", "info"], { stdout: "ignore", stderr: "ignore" }).exitCode === 0 && containerImageId() !== "";

function fixture() {
  const root = mkdtempSync(join(tmpdir(), "warmstart-test-"));
  const pack = join(root, "pack"), jdk = join(root, "jdk");
  for (const d of [join(pack, "mods"), join(pack, "config"), join(pack, "world"), join(jdk, "bin")]) mkdirSync(d, { recursive: true });
  writeFileSync(join(pack, "mods", "a.jar"), "a");
  writeFileSync(join(pack, "config", "a.toml"), "x = 1\n");
  writeFileSync(join(pack, "world", "level.dat"), "w");
  writeFileSync(join(jdk, "bin", "java"), "java");
  const m = {
    version: 1, createdAt: "", name: "t", pack: { src: pack, label: "t", ...treeFingerprint(pack) },
    jdk: { dir: jdk, release: "", fingerprint: treeFingerprint(jdk, new Set()).fingerprint }, containerImage: containerImageId(), criu: "", kernel: "",
    cpu: cpuFacts(), memoryMb: 0, argv: [], mc: "1.21.1", port: 25565, seed: "1", warm: {}, dump: {}, fds: { total: 0, byKind: {}, blockers: [], notes: [] },
  } as Manifest;
  return { root, pack, jdk, m };
}

test.if(hasDocker)("an unchanged pack restores; the world and logs are the run's own and never count", () => {
  const f = fixture();
  writeFileSync(join(f.pack, "world", "level.dat"), "played since"); // runtime state, not the pack
  mkdirSync(join(f.pack, "logs")); writeFileSync(join(f.pack, "logs", "latest.log"), "...");
  expect(restoreChecks(f.m, f.pack).refuse).toEqual([]);
  rmSync(f.root, { recursive: true });
});

test.if(hasDocker)("an edited config, an added mod or a touched jar refuses", () => {
  for (const change of [
    (p: string) => writeFileSync(join(p, "config", "a.toml"), "x = 2\n"),
    (p: string) => writeFileSync(join(p, "mods", "b.jar"), "b"),
    (p: string) => utimesSync(join(p, "mods", "a.jar"), new Date(), new Date(Date.now() + 5000)),
  ]) {
    const f = fixture();
    change(f.pack);
    const r = restoreChecks(f.m, f.pack).refuse;
    expect(r.length).toBe(1);
    expect(r[0]).toContain("the pack's files changed");
    rmSync(f.root, { recursive: true });
  }
});

test.if(hasDocker)("a CPU lacking a feature the checkpoint's CPU had refuses; extra features do not", () => {
  const f = fixture();
  f.m.cpu = { ...f.m.cpu, flags: [...f.m.cpu.flags, "avx512f_from_another_cpu"] };
  expect(restoreChecks(f.m, f.pack).refuse.join()).toContain("lacks 1 feature");
  f.m.cpu = { ...f.m.cpu, flags: f.m.cpu.flags.filter((x) => x !== "avx512f_from_another_cpu").slice(1) };
  expect(restoreChecks(f.m, f.pack).refuse).toEqual([]);
  rmSync(f.root, { recursive: true });
});

test.if(hasDocker)("a changed or missing JDK refuses", () => {
  const f = fixture();
  writeFileSync(join(f.jdk, "bin", "java"), "another build");
  expect(restoreChecks(f.m, f.pack).refuse.join()).toContain("JDK");
  rmSync(f.jdk, { recursive: true });
  expect(restoreChecks(f.m, f.pack).refuse.join()).toContain("JDK the image runs on is gone");
  rmSync(f.root, { recursive: true });
});
