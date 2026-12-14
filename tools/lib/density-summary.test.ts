import { expect, test } from "bun:test";
import { parseSummary, requireTiming } from "../density/summary.ts";

// Lines from the density-fill job of 2026-12-14 (job density-fill-20261214-062958), as vanilla's log4j wraps them.
test("compiled-only fill rows carry the compiled median as their timing", () => {
  const r = parseSummary([
    "fill_repeat 1: compiled=21040824.2 ns/chunk blocks=e5e6e21218315f16 match=true loadavg=1.29,1.25,0.88",
    "fill_median compiled=21054969.9 spread_compiled=[21032223.1, 21360859.9]",
    "fill_repeats_ns_per_chunk compiled=21040824.2,21323874.8,21054969.9,21032223.1,21360859.9",
    "fill_checksum mode=compiled blocks=e5e6e21218315f16 all_repeats_match=true",
    "[06:46:08] [main/INFO]: [STDOUT]: checksum=e5e6e21218315f16/eb5ebca22104d9d7/1332bc6c030f7743",
  ]);
  expect(r.medianNsPerChunk).toBe(21054969.9);
  expect(r.repeatsNsPerChunk).toBe("21040824.2,21323874.8,21054969.9,21032223.1,21360859.9");
  expect(r.fill).toEqual({ compiledNs: 21054969.9, compiledRepeatsNs: "21040824.2,21323874.8,21054969.9,21032223.1,21360859.9", blocks: "e5e6e21218315f16", allRepeatsMatch: true });
  expect(r.checksum).toBe("e5e6e21218315f16/eb5ebca22104d9d7/1332bc6c030f7743");
  expect(() => requireTiming({ ...r, mode: "fill-compiled" })).not.toThrow();
});

test("ab fill rows keep stock as the median and record both sides", () => {
  const r = parseSummary([
    "median_ns_per_chunk=25365045.9 spread_ns_per_chunk=[25218880.9, 25669980.5] min=25218880.9 max=25669980.5 loadavg=1.15,0.83,0.44",
    "repeats_ns_per_chunk=25571023.9,25266716.4",
    "fill_median compiled=22126416.4 spread_compiled=[22022442.3, 22414597.4] stock=25365045.9 spread_stock=[25218880.9, 25669980.5] speedup=1.146",
  ]);
  expect(r.medianNsPerChunk).toBe(25365045.9);
  expect(r.fill).toEqual({ compiledNs: 22126416.4, stockNs: 25365045.9, speedup: 1.146 });
});

test("a timed row without a median is refused, not written as ok", () => {
  expect(() => requireTiming(parseSummary(["fill_median compiled=abc"]))).toThrow(/no ns\/chunk median/);
  expect(() => requireTiming(parseSummary([]))).toThrow();
});
