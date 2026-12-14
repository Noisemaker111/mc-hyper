// Scan worker: one jar per message, results posted back (tools/map/scan.ts runs one per core).
import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { scanJarBuffer } from "./jarscan.ts";

declare const self: Worker;
self.onmessage = (ev: MessageEvent<{ path: string }>) => {
  const { path } = ev.data;
  const t0 = performance.now();
  try {
    const results = scanJarBuffer(readFileSync(path), basename(path));
    // one JSON string: cloning millions of small objects across threads cost more than the analysis
    self.postMessage({ path, ms: performance.now() - t0, json: JSON.stringify(results) });
  } catch (e: any) {
    self.postMessage({ path, ms: performance.now() - t0, error: String(e?.message ?? e) });
  }
};
