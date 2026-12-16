import { test, expect } from "bun:test";
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  ArgError, parseRealClientArgs, resolveManifestClasspath, parseRealClientLog, buildClientJvmArgs,
  mavenCoordPath, type VersionManifest,
} from "./real-client.ts";

const manifest: VersionManifest = {
  id: "1.21.1",
  mainClass: "com.example.Main",
  assetIndex: { id: "16" },
  libraries: [
    { name: "com.example:always:1.0", downloads: { artifact: { path: "com/example/always/1.0/always-1.0.jar", url: "https://example.invalid/always.jar" } } },
    { name: "com.example:linuxonly:1.0", rules: [{ action: "allow", os: { name: "linux" } }], downloads: { artifact: { path: "com/example/linuxonly/1.0/linuxonly-1.0.jar" } } },
    { name: "com.example:notwin:1.0", rules: [{ action: "allow" }, { action: "disallow", os: { name: "windows" } }], downloads: { artifact: { path: "com/example/notwin/1.0/notwin-1.0.jar" } } },
    {
      name: "org.example:nativeslib:2.0",
      downloads: {
        artifact: { path: "org/example/nativeslib/2.0/nativeslib-2.0.jar" },
        classifiers: {
          "natives-linux": { path: "org/example/nativeslib/2.0/nativeslib-2.0-natives-linux.jar", url: "https://example.invalid/n-linux.jar" },
          "natives-windows": { path: "org/example/nativeslib/2.0/nativeslib-2.0-natives-windows.jar", url: "https://example.invalid/n-windows.jar" },
        },
      },
    },
  ],
};

test("parseRealClientArgs: defaults, explicit flags, dry-run and spawn-server without port", () => {
  const d = parseRealClientArgs(["--client-dir", "/tmp/c", "--port", "25610"]);
  expect(d.version).toBe("1.21.1");
  expect(d.host).toBe("127.0.0.1");
  expect(d.username).toBe("RealClientTest");
  expect(d.holdS).toBe(8);
  expect(d.timeoutS).toBe(90);
  expect(d.port).toBe(25610);
  expect(d.dryRun).toBe(false);

  const s = parseRealClientArgs(["--spawn-server", "/bin/srv", "--dry-run", "--hold-s", "3", "--timeout-s", "30"]);
  expect(s.spawnServer).toBe("/bin/srv");
  expect(s.dryRun).toBe(true);
  expect(s.holdS).toBe(3);
  expect(s.timeoutS).toBe(30);
  expect(s.port).toBeUndefined();

  const eq = parseRealClientArgs(["--port=25611", "--username=Bob"]);
  expect(eq.port).toBe(25611);
  expect(eq.username).toBe("Bob");

  expect(parseRealClientArgs(["--help"]).help).toBe(true);
});

test("parseRealClientArgs: unknown flag and missing port fail closed (exit 2)", () => {
  expect(() => parseRealClientArgs(["--bogus"])).toThrow(ArgError);
  try { parseRealClientArgs(["--bogus"]); } catch (e) { expect((e as ArgError).exitCode).toBe(2); }
  expect(() => parseRealClientArgs([])).toThrow(/--port is required/);
  expect(() => parseRealClientArgs(["--port"])).toThrow(ArgError);
  expect(() => parseRealClientArgs(["--port", "99999"])).toThrow(/out of range/);
  expect(() => parseRealClientArgs(["--port", "x"])).toThrow(ArgError);
});

test("resolveManifestClasspath: OS rules filtering, natives classifier, missing detection, main/asset", () => {
  const libs = mkdtempSync(join(tmpdir(), "rc-libs-"));
  mkdirSync(join(libs, "com/example/always/1.0"), { recursive: true });
  writeFileSync(join(libs, "com/example/always/1.0/always-1.0.jar"), "x");
  const norm = (p: string) => p.replaceAll("\\", "/");

  const linux = resolveManifestClasspath(manifest, "/c/client.jar", libs, "linux");
  expect(linux.mainClass).toBe("com.example.Main");
  expect(linux.assetIndex).toBe("16");
  const lcp = linux.classpath.map(norm);
  expect(lcp[0]).toContain("client.jar");
  expect(lcp.some((p) => p.includes("always-1.0.jar"))).toBe(true);
  expect(lcp.some((p) => p.includes("linuxonly-1.0.jar"))).toBe(true);
  expect(lcp.some((p) => p.includes("notwin-1.0.jar"))).toBe(true);
  expect(lcp.some((p) => p.includes("natives-linux.jar"))).toBe(true);
  expect(lcp.some((p) => p.includes("natives-windows"))).toBe(false);
  // the one jar we created is present; the rest are reported missing, in order
  expect(linux.missingJars.some((m) => norm(m.path).includes("always-1.0.jar"))).toBe(false);
  expect(linux.missingJars.map((m) => norm(m.path))).toContain(norm(join(libs, "com/example/linuxonly/1.0/linuxonly-1.0.jar")));
  expect(linux.missingJars.find((m) => norm(m.path).includes("natives-linux"))?.url).toBe("https://example.invalid/n-linux.jar");

  const win = resolveManifestClasspath(manifest, "/c/client.jar", libs, "windows");
  const wcp = win.classpath.map(norm);
  expect(wcp.some((p) => p.includes("linuxonly"))).toBe(false);
  expect(wcp.some((p) => p.includes("notwin"))).toBe(false);
  expect(wcp.some((p) => p.includes("natives-windows.jar"))).toBe(true);
  expect(wcp.some((p) => p.includes("natives-linux"))).toBe(false);
});

test("mavenCoordPath derives the repo path and classifier", () => {
  expect(mavenCoordPath("org.example:lib:1.2.3").path).toBe("org/example/lib/1.2.3/lib-1.2.3.jar");
  expect(mavenCoordPath("org.example:lib:1.2.3:natives-linux").path).toBe("org/example/lib/1.2.3/lib-1.2.3-natives-linux.jar");
});

test("parseRealClientLog: clean connect + play is ok", () => {
  const v = parseRealClientLog([
    "[00:00:01] [main/INFO]: Setting user: RealClientTest",
    "[00:00:02] [IO-Worker/INFO]: Connecting to 127.0.0.1:25610",
    "[00:00:03] [Render thread/INFO]: Loaded 42 chunks",
    "RealClientTest joined the game",
    "[00:00:09] [Render thread/INFO]: Saving chunks for level",
  ]);
  expect(v.connecting).toBe(true);
  expect(v.joinedPlay).toBe(true);
  expect(v.disconnected).toBe(false);
  expect(v.disconnectReason).toBeNull();
  expect(v.exceptions).toEqual([]);
  expect(v.ok).toBe(true);
});

test("parseRealClientLog: DecoderException during configuration reports the exact first line", () => {
  const bad = "io.netty.handler.codec.DecoderException: Bad packet id 99";
  const v = parseRealClientLog([
    "Connecting to 127.0.0.1:25610",
    "Failed to handle packet received from server",
    bad,
    "Caused by: java.lang.RuntimeException: unknown packet",
  ]);
  expect(v.connecting).toBe(true);
  expect(v.disconnected).toBe(true);
  expect(v.disconnectReason).toContain("Failed to handle packet");
  expect(v.exceptions[0]).toContain("Failed to handle packet");
  expect(v.exceptions.some((e) => e.includes("DecoderException: Bad packet id 99"))).toBe(true);
  expect(v.exceptions.length).toBeLessThanOrEqual(5);
  expect(v.ok).toBe(false);
});

test("parseRealClientLog: Connection lost extracts the exact reason", () => {
  const line = "Connection lost: Internal Exception: packet mismatch";
  const v = parseRealClientLog(["Connecting to 127.0.0.1:9", line]);
  expect(v.disconnected).toBe(true);
  expect(v.disconnectReason).toBe(line);
  expect(v.ok).toBe(false);
});

test("buildClientJvmArgs: quick-play target, classpath, and xvfb-run wrapping on headless linux only", () => {
  const base = parseRealClientArgs(["--client-dir", "/tmp/c", "--port", "25610", "--libraries-dir", "/tmp/c/libraries", "--natives-dir", "/tmp/c/natives", "--assets-dir", "/tmp/c/assets"]);
  const resolved = resolveManifestClasspath(manifest, "/tmp/c/client.jar", "/tmp/c/libraries", "linux");

  const linux = buildClientJvmArgs({ ...base, platform: "linux", headless: true, java: "/usr/bin/java" }, resolved);
  expect(linux[0]).toBe("xvfb-run");
  expect(linux).toContain("-a");
  expect(linux.join(" ")).toContain("854x480x24");
  expect(linux).toContain("--quickPlayMultiplayer");
  expect(linux[linux.indexOf("--quickPlayMultiplayer") + 1]).toBe("127.0.0.1:25610");
  expect(linux.join(" ")).toContain("-Djava.library.path=");
  expect(linux.join(" ")).toContain("-Xmx2G");
  expect(linux[linux.indexOf("-cp") + 1]).toContain("client.jar");
  expect(linux).toContain("com.example.Main");
  expect(linux).toContain("--accessToken");
  expect(linux[linux.indexOf("--accessToken") + 1]).toBe("0");

  const win = buildClientJvmArgs({ ...base, platform: "windows", headless: false, java: "java.exe" }, resolved);
  expect(win[0]).toBe("java.exe");
  expect(win.join(" ")).not.toContain("xvfb-run");
  expect(win[win.indexOf("--quickPlayMultiplayer") + 1]).toBe("127.0.0.1:25610");
});
