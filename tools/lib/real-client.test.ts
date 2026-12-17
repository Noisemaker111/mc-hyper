import { test, expect } from "bun:test";
import { existsSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  ArgError, parseRealClientArgs, resolveManifestClasspath, mergeInheritedManifest, parseRealClientLog, parseServerTraceLog,
  evaluateCombinedVerdict, buildClientJvmArgs, mavenCoordPath, ensureMissingLibraries, sha1Hex, type VersionManifest,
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

  const pw = parseRealClientArgs(["--spawn-server", "/bin/srv", "--pack", "/packs/atm10", "--world", "/worlds/w", "--server-mod-jar", "/mods/a.jar,/mods/b.jar"]);
  expect(pw.pack).toBe("/packs/atm10");
  expect(pw.serverModJars).toEqual(["/mods/a.jar", "/mods/b.jar"]);
  expect(pw.world).toBe("/worlds/w");
  const pweq = parseRealClientArgs(["--pack=/p", "--world=/w", "--mods", "/a.jar,/b.jar", "--mods=/c.jar", "--port", "1"]);
  expect(pweq.pack).toBe("/p");
  expect(pweq.world).toBe("/w");
  expect(pweq.mods).toEqual(["/a.jar", "/b.jar", "/c.jar"]);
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

const FULL_TRACE = [
  "[wire] handshake from 127.0.0.1",
  "[wire] login_success accepted",
  "[wire] known_packs acknowledged",
  "[wire] finish_config complete",
  "[wire] play_join entered",
  "[wire] confirm_teleport id=1",
  "[wire] chunk_batch_ack received",
  "[wire] keep_alive_ack id=42",
];

test("parseServerTraceLog: full trace counts every phase and proves play acks", () => {
  const s = parseServerTraceLog(FULL_TRACE);
  expect(s.handshakes).toBe(1);
  expect(s.loginSuccess).toBe(1);
  expect(s.knownPacks).toBe(1);
  expect(s.finishConfig).toBe(1);
  expect(s.playJoins).toBe(1);
  expect(s.teleportsConfirmed).toBe(1);
  expect(s.chunkBatchesAcked).toBe(1);
  expect(s.keepAlivesAcked).toBe(1);
  expect(s.disconnects).toBe(0);
  expect(s.sawPlayAck).toBe(true);
  expect(s.lastLine).toBe("[wire] keep_alive_ack id=42");
});

test("parseServerTraceLog: stalled-at-login and empty traces fail closed", () => {
  const stalled = parseServerTraceLog([...FULL_TRACE.slice(0, 2), "unrelated noise"]);
  expect(stalled.handshakes).toBe(1);
  expect(stalled.loginSuccess).toBe(1);
  expect(stalled.playJoins).toBe(0);
  expect(stalled.sawPlayAck).toBe(false);
  expect(stalled.lastLine).toBe("[wire] login_success accepted");

  const empty = parseServerTraceLog([]);
  expect(empty).toEqual({
    handshakes: 0, loginSuccess: 0, knownPacks: 0, finishConfig: 0, playJoins: 0,
    teleportsConfirmed: 0, chunkBatchesAcked: 0, keepAlivesAcked: 0,
    posSamples: 0, onGroundCount: 0, lastPos: null,
    disconnects: 0, lastLine: "", sawPlayAck: false,
  });
  expect(parseServerTraceLog(["", "   "]).lastLine).toBe("");

  const ground = parseServerTraceLog([
    "[wire] pos x=0.50 y=80.00 z=0.50 on_ground=false user=Alice",
    "[wire] pos x=0.50 y=65.00 z=0.50 on_ground=true user=Alice",
  ]);
  expect(ground.posSamples).toBe(2);
  expect(ground.onGroundCount).toBe(1);
  expect(ground.lastPos).toBe("x=0.50 y=65.00 z=0.50 on_ground=true");
});

test("mergeInheritedManifest + buildClientJvmArgs expands NeoForge BootstrapLauncher args", () => {
  const child: VersionManifest = {
    id: "neoforge-21.1.267",
    inheritsFrom: "1.21.1",
    mainClass: "cpw.mods.bootstraplauncher.BootstrapLauncher",
    arguments: {
      jvm: ["-DlibraryDirectory=${library_directory}", "-p", "${library_directory}/boot.jar${classpath_separator}${library_directory}/asm.jar"],
      game: ["--launchTarget", "forgeclient"],
    },
    libraries: [
      { name: "com.example:always:2.0", downloads: { artifact: { path: "com/example/always/2.0/always-2.0.jar" } } },
    ],
  };
  const merged = mergeInheritedManifest(child, manifest);
  expect(merged.mainClass).toBe("cpw.mods.bootstraplauncher.BootstrapLauncher");
  expect(merged.assetIndex).toEqual({ id: "16" });
  // child library overrides parent same group:artifact
  const paths = (merged.libraries ?? []).map((l) => l.downloads?.artifact?.path);
  expect(paths).toContain("com/example/always/2.0/always-2.0.jar");
  expect(paths).not.toContain("com/example/always/1.0/always-1.0.jar");

  const resolved = resolveManifestClasspath(merged, "/c/1.21.1.jar", "/libs", "linux");
  const cfg = parseRealClientArgs(["--client-dir", "/c", "--version", "neoforge-21.1.267", "--libraries-dir", "/libs", "--port", "25610"]);
  const argv = buildClientJvmArgs({ ...cfg, platform: "linux", headless: false, java: "/usr/bin/java" }, resolved);
  expect(argv).toContain("-DlibraryDirectory=/libs");
  expect(argv).toContain("/libs/boot.jar:/libs/asm.jar");
  expect(argv).toContain("cpw.mods.bootstraplauncher.BootstrapLauncher");
  expect(argv).toContain("--launchTarget");
  expect(argv).toContain("forgeclient");
});

test("parseRealClientLog: [System] [CHAT] joined line counts as play join", () => {
  const line = "[00:00:05] [System] [CHAT] RealClientTest joined the game";
  const v = parseRealClientLog(["[00:00:02] [IO-Worker/INFO]: Connecting to 127.0.0.1:25610", line]);
  expect(v.connecting).toBe(true);
  expect(v.joinedPlay).toBe(true);
  expect(v.disconnected).toBe(false);
  expect(v.ok).toBe(true);
});

test("parseRealClientLog: loading-screen lines do not count as entering play", () => {
  const v = parseRealClientLog([
    "[00:00:02] [IO-Worker/INFO]: Connecting to 127.0.0.1:25610",
    '[00:00:03] [Render thread/INFO]: Preparing level "world"',
    "[00:00:04] [Render thread/INFO]: Saving chunks for level",
  ]);
  expect(v.connecting).toBe(true);
  expect(v.joinedPlay).toBe(false);
  expect(v.ok).toBe(false);
  const verdict = evaluateCombinedVerdict(v, null, 9000, 8);
  expect(verdict.ok).toBe(false);
  expect(verdict.reason).toContain("never entered play");
});

test("parseServerTraceLog: protocol names are anchored to [wire] lines", () => {
  const s = parseServerTraceLog([
    "[00:00:01] [main/INFO]: something LoginSuccess in a mod log",
    "SelectKnownPacks outside wire",
    "FinishConfiguration outside wire",
    "ConfirmTeleportation outside wire",
    "ChunkBatchReceived outside wire",
    "PlayKeepAlive outside wire",
    "enter_play outside wire",
    "[wire] login_success accepted",
  ]);
  expect(s.loginSuccess).toBe(1);
  expect(s.knownPacks).toBe(0);
  expect(s.finishConfig).toBe(0);
  expect(s.playJoins).toBe(0);
  expect(s.teleportsConfirmed).toBe(0);
  expect(s.chunkBatchesAcked).toBe(0);
  expect(s.keepAlivesAcked).toBe(0);
});

test("evaluateCombinedVerdict: PASS via client chat, but server play acks alone FAIL a stuck client", () => {
  const byChat = evaluateCombinedVerdict(
    parseRealClientLog(["Connecting to 127.0.0.1:25610", "[System] [CHAT] RealClientTest joined the game"]),
    null, 8000, 8,
  );
  expect(byChat.ok).toBe(true);
  expect(byChat.joinedPlay).toBe(true);

  const stuck = evaluateCombinedVerdict(
    parseRealClientLog(["Connecting to 127.0.0.1:25610"]),
    parseServerTraceLog(FULL_TRACE), 9000, 8,
  );
  expect(stuck.ok).toBe(false);
  expect(stuck.joinedPlay).toBe(false);
  expect(stuck.reason).toContain("client never entered play");
});

test("ensureMissingLibraries verifies sha1 when present and rejects a mismatch fail-closed", async () => {
  const payload = Buffer.from("library-bytes");
  const goodSha = sha1Hex(payload);
  const server = Bun.serve({
    port: 0,
    fetch(req) {
      const u = new URL(req.url);
      if (u.pathname === "/bad") return new Response(Buffer.from("tampered-bytes"));
      return new Response(payload);
    },
  });
  const dir = mkdtempSync(join(tmpdir(), "rc-dl-"));
  try {
    const goodPath = join(dir, "good", "lib.jar");
    const downloaded = await ensureMissingLibraries(
      [{ path: goodPath, url: `http://127.0.0.1:${server.port}/good`, sha1: goodSha }],
      join(dir, "libs"),
    );
    expect(downloaded).toEqual([goodPath]);
    expect(existsSync(goodPath)).toBe(true);

    const badPath = join(dir, "bad", "lib.jar");
    let err: Error | null = null;
    try {
      await ensureMissingLibraries(
        [{ path: badPath, url: `http://127.0.0.1:${server.port}/bad`, sha1: goodSha }],
        join(dir, "libs"),
      );
    } catch (e) {
      err = e as Error;
    }
    expect(err).not.toBeNull();
    expect(err!.message).toContain("sha1 mismatch");
    expect(existsSync(badPath)).toBe(false);
  } finally {
    server.stop(true);
    rmSync(dir, { recursive: true, force: true });
  }
});

test("resolveManifestClasspath carries sha1 metadata into missingJars", () => {
  const libs = mkdtempSync(join(tmpdir(), "rc-sha-"));
  try {
    const m: VersionManifest = {
      id: "1.21.1",
      mainClass: "com.example.Main",
      libraries: [{
        name: "com.example:lib:1.0",
        downloads: { artifact: { path: "com/example/lib/1.0/lib-1.0.jar", url: "https://example.invalid/lib.jar", sha1: "abc123" } },
      }],
    };
    const resolved = resolveManifestClasspath(m, "/c/client.jar", libs, "linux");
    expect(resolved.missingJars[0]?.sha1).toBe("abc123");
  } finally {
    rmSync(libs, { recursive: true, force: true });
  }
});

test("evaluateCombinedVerdict: disconnect or exception fails even with server play acks", () => {
  const server = parseServerTraceLog(FULL_TRACE);
  const discLine = "Connection lost: packet mismatch";
  const disc = evaluateCombinedVerdict(
    parseRealClientLog(["Connecting to 127.0.0.1:25610", discLine]), server, 9000, 8,
  );
  expect(disc.ok).toBe(false);
  expect(disc.reason).toContain(discLine);

  const exc = evaluateCombinedVerdict(
    parseRealClientLog(["Connecting to 127.0.0.1:25610", "io.netty.handler.codec.DecoderException: Bad packet id 99"]),
    server, 9000, 8,
  );
  expect(exc.ok).toBe(false);
  expect(exc.reason).toContain("DecoderException: Bad packet id 99");
});

test("evaluateCombinedVerdict: short hold and never-entered-play fail with a clear reason", () => {
  const short = evaluateCombinedVerdict(
    parseRealClientLog(["Connecting to 127.0.0.1:25610", "RealClientTest joined the game"]),
    null, 1000, 8,
  );
  expect(short.ok).toBe(false);
  expect(short.reason).toContain("8000");

  const never = evaluateCombinedVerdict(
    parseRealClientLog(["Connecting to 127.0.0.1:25610"]),
    parseServerTraceLog(FULL_TRACE.slice(0, 2)), 9000, 8,
  );
  expect(never.ok).toBe(false);
  expect(never.joinedPlay).toBe(false);
  expect(never.reason).toContain("never entered play");
  expect(never.reason).toContain("[wire] login_success accepted");
});
