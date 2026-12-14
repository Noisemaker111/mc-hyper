#!/usr/bin/env bun
// Rebuilds the finder test fixtures (tools/lib/map.test.ts) from tools/map/fixtures/src with the newest pinned JDK:
//   bun tools/map/fixtures.ts
// platform/ stands in for the game and loader (a callback, a notification, a non-repeat-safe call, slot
// interfaces), mod/ holds one positive and one negative per finder, other/ is a second mod that loops over a platform
// interface. The .class files are committed so the tests run on a machine without a JDK (CI's bare container).
import { readdirSync, rmSync, mkdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { jdk, jdkTool } from "../lib/fetch.ts";
import { manifest } from "../lib/manifest.ts";

const HERE = join(import.meta.dir, "fixtures");
const SETS = ["platform", "mod", "other"] as const;
const javaFiles = (d: string): string[] => readdirSync(d).flatMap((f) => statSync(join(d, f)).isDirectory() ? javaFiles(join(d, f)) : f.endsWith(".java") ? [join(d, f)] : []);

const major = Math.max(...Object.keys(manifest.jdk).map(Number));
const javac = jdkTool(jdk(major), "javac");
for (const set of SETS) {
  const out = join(HERE, "classes", set);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  // bytecode level of Minecraft 1.21 mods; -g keeps local variable tables, as most mod builds do
  const p = Bun.spawnSync([javac, "--release", "21", "-g", "-d", out, "-cp", join(HERE, "classes", "platform"), ...javaFiles(join(HERE, "src", set))], { stderr: "pipe" });
  if (p.exitCode !== 0) { console.error(p.stderr.toString()); process.exit(1); }
  console.log(`${set}: compiled with JDK ${major} into ${out}`);
}
