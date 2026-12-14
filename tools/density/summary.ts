/** key=value pairs from DensityBench's (and Calcite terrain_1211's) summary lines, for one density row.
 * `medianNsPerChunk` is always the fill this JVM timed: stock's under stock/ab modes, the compiled fill's under
 * `--fill compiled`. A timed row without it is refused by `requireTiming`, so a format change cannot pass as "ok". */
export function parseSummary(lines: string[]) {
  const r: Record<string, unknown> = {};
  for (const raw of lines) {
    const l = raw.replace(/^.*\[STDOUT\]: /, ""); // after Bootstrap, vanilla's log4j wraps System.out lines
    let m;
    if ((m = l.match(/^median(?:_fill)?_ns_per_chunk=([\d.]+)/))) r.medianNsPerChunk = Number(m[1]);
    if ((m = l.match(/^repeats_ns_per_chunk=(.*)$/))) r.repeatsNsPerChunk = m[1];
    if ((m = l.match(/^checksum=(\S+)/))) r.checksum = m[1];
    if ((m = l.match(/^compiled_median stock_points=([\d.]+) compiled_points=([\d.]+) speedup=([\d.]+)/))) r.compiled = { stockPointsNs: Number(m[1]), compiledPointsNs: Number(m[2]), speedup: Number(m[3]) };
    if ((m = l.match(/^compiled_density_hash=(\S+) stock_density_hash=(\S+) match=(\S+)/))) r.compiledMatch = m[3] === "true";
    if ((m = l.match(/^fill_median compiled=([\d.]+)(?:.* stock=([\d.]+).* speedup=([\d.]+))?/)))
      r.fill = { ...(r.fill as object), compiledNs: Number(m[1]), ...(m[2] ? { stockNs: Number(m[2]), speedup: Number(m[3]) } : {}) };
    if ((m = l.match(/^fill_repeats_ns_per_chunk compiled=(.*)$/))) r.fill = { ...(r.fill as object), compiledRepeatsNs: m[1] };
    if ((m = l.match(/^fill_checksum mode=(\S+) blocks=(\S+) all_repeats_match=(\S+)/))) r.fill = { ...(r.fill as object), blocks: m[2], allRepeatsMatch: m[3] === "true" };
    if ((m = l.match(/^fill_checksum .* postprocess=(\S+)/)) || (m = l.match(/^fill_postprocess stock=(\S+)/))) r.postprocess = m[1];
    if ((m = l.match(/^fill_cpu_median compiled=([\d.]+)(?: stock=([\d.]+) speedup=([\d.]+))?/)))
      r.fill = { ...(r.fill as object), cpuCompiledNs: Number(m[1]), ...(m[2] ? { cpuStockNs: Number(m[2]), cpuSpeedup: Number(m[3]) } : {}) };
    if ((m = l.match(/^compiled_fill_stats .* aquifers=(\d+) aquifer_stock=(\d+)/))) r.aquifer = { compiled: Number(m[1]), stock: Number(m[2]) };
  }
  const fill = r.fill as { compiledNs?: number; compiledRepeatsNs?: string } | undefined;
  if (r.medianNsPerChunk === undefined && fill?.compiledNs !== undefined) {
    r.medianNsPerChunk = fill.compiledNs;
    r.repeatsNsPerChunk = fill.compiledRepeatsNs;
  }
  return r;
}

/** Throws unless a timed run produced its number: an "ok" row with no timing is how the 2026-12-14 density-fill job
 * recorded its compiled side (the numbers survived only in the console log). */
export function requireTiming(row: Record<string, unknown>) {
  if (typeof row.medianNsPerChunk !== "number" || !Number.isFinite(row.medianNsPerChunk))
    throw new Error(`no ns/chunk median in the bench output (mode ${row.mode}): its summary format and tools/density/summary.ts disagree`);
}
