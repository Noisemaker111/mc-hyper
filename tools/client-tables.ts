// Client bench tables: renders a run's means, pop-in and per-segment render-thread profiles as the markdown tables PERF.md quotes -> results/client/<run>/tables.md.
//
//   bun tools/client-bench.ts tables [runId]
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

type Row = Record<string, any>;
const jsonl = (f: string): Row[] => readFileSync(f, "utf8").trim().split("\n").filter(Boolean).map((l) => JSON.parse(l));
const avg = (xs: number[]) => (xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : NaN);
const f1 = (x: number | null | undefined, d = 1) => (typeof x === "number" && Number.isFinite(x) ? x.toFixed(d) : "—");
const f0 = (x: number | null | undefined) => (typeof x === "number" && Number.isFinite(x) ? Math.round(x).toLocaleString("en-US") : "—");

/** Stage columns of the render-thread split, in the order the tables print them (client-profile.ts names). */
const STAGE_COLS: [string, string[]][] = [
  ["driver", ["driver (GL/VK calls, present)"]],
  ["entity/BE models", ["models (entity/BE submit)"]],
  ["entities", ["entities"]],
  ["block entities", ["block entities"]],
  ["meshing", ["meshing (compile/upload)"]],
  ["terrain", ["terrain (cull + draw)"]],
  ["particles", ["particles"]],
];

export function tables(resDir: string): string {
  const meta = JSON.parse(readFileSync(join(resDir, "run.json"), "utf8"));
  const means = jsonl(join(resDir, "means.jsonl"));
  const summary = jsonl(join(resDir, "summary.jsonl"));
  const configs: string[] = meta.configs;
  const rds: number[] = meta.rds ?? [meta.renderDistance];
  const segs: string[] = meta.path.segs.map((s: { name: string }) => s.name);
  const cap = meta.maxFps && meta.maxFps < 260 ? meta.maxFps : null;
  const m = (cfg: string, rd: number, seg: string) => means.find((r) => r.config === cfg && r.rd === rd && r.segment === seg);
  const out: string[] = [];

  out.push(`# ${meta.runId}`, "", `${meta.gpu ?? "no GPU"}, ${meta.size}, ${configs.length} configs × render distance ${rds.join(" and ")} × ${meta.repeats} interleaved repeats, scene \`${meta.scene}\`${cap ? `, game frame cap ${cap} FPS` : ""}. Means over repeats (\`means.jsonl\`).`, "");

  out.push("## Frame time per scene", "", `Cell: FPS · frame p50 / p99 ms · % of frames over 6.94 ms (a missed 144 Hz refresh).${cap ? ` FPS at the ${cap} cap means "at least ${cap}".` : ""}`, "");
  out.push(`| scene | rd | ${configs.join(" | ")} |`, `| --- | --- | ${configs.map(() => "---").join(" | ")} |`);
  for (const seg of segs) for (const rd of rds) {
    const cells = configs.map((c) => {
      const r = m(c, rd, seg);
      return r ? `${f0(r.fps)} · ${f1(r.ft_p50, 2)} / ${f1(r.ft_p99)} · ${f1(r.over144_pct)}%` : "—";
    });
    out.push(`| ${seg} | ${rd} | ${cells.join(" | ")} |`);
  }

  out.push("", "## Render thread and GPU per frame", "", "Cell: render-thread CPU ms per frame · GPU busy ms per frame (nvidia-smi utilisation × frame time; under a frame cap the GPU clocks down, so only scenes slower than the cap are comparable) · mesh-thread cores.", "");
  out.push(`| scene | rd | ${configs.join(" | ")} |`, `| --- | --- | ${configs.map(() => "---").join(" | ")} |`);
  for (const seg of segs) for (const rd of rds) {
    const cells = configs.map((c) => {
      const r = m(c, rd, seg);
      return r ? `${f1(r.cpu_mean, 2)} · ${f1(r.gpu_busy_ms, 2)} · ${f1(r.mesh_cores, 2)}` : "—";
    });
    out.push(`| ${seg} | ${rd} | ${cells.join(" | ")} |`);
  }

  // Pop-in: GPU-side (terrain upload bytes, every config) and on-screen (GL readback shots vs the settled frame).
  const popSegs = meta.path.segs.filter((s: { popin?: boolean }) => s.popin).map((s: { name: string }) => s.name);
  if (popSegs.length) {
    out.push("", "## Pop-in", "", "Time from the segment start until 50 / 90 / 99% of the terrain bytes it streamed had reached the GPU (ms), MB streamed, and (GL configs) % of pixels still different from the settled frame at 0.5 / 1 / 2 / 4 s. `*` = terrain still arriving in the segment's last second in some repeat.", "");
    out.push("| scene | rd | config | drawn 50 / 90 / 99% ms | MB | on screen: % pixels missing at 0.5 / 1 / 2 / 4 s |", "| --- | --- | --- | --- | --- | --- |");
    for (const seg of popSegs) for (const rd of rds) for (const c of configs) {
      const r = m(c, rd, seg);
      if (!r) continue;
      const runs = summary.filter((x) => x.segment === "_run" && x.config === c && x.rd === rd);
      const conv = ["t10", "t20", "t40", "t80"].map((t) => avg(runs.map((x) => x.converge?.[`${seg}.${t}`]).filter((v): v is number => typeof v === "number")));
      const still = (r.still_streaming ?? 0) > 0 ? " *" : "";
      out.push(`| ${seg} | ${rd} | ${c} | ${f0(r.drawn50_ms)} / ${f0(r.drawn90_ms)} / ${f0(r.drawn99_ms)}${still} | ${f0(r.stream_MB)} | ${conv.some(Number.isFinite) ? conv.map((v) => f1(v)).join(" / ") : "no GL shots"} |`);
    }
  }

  // Render-thread split per segment, averaged over repeats, from profile/<cfg>-rd<rd>-r<rep>.json.
  const profDir = join(resDir, "profile");
  if (existsSync(profDir)) {
    out.push("", "## Render-thread split (JFR)", "", "Busy ms = frame time × (1 − share of samples in the frame cap's wait); the stage columns are % of the busy samples (driver first: any sample inside a GL/VK call or present; the rest is Java by stage). \"entity/BE models\" is 26.x's batched model submit that entities and block entities share: in a mob scene it is entity time, in the storage room block-entity time.", "");
    out.push(`| scene | rd | config | busy ms | ${STAGE_COLS.map(([n]) => n).join(" | ")} | other |`, `| --- | --- | --- | --- | ${STAGE_COLS.map(() => "---").join(" | ")} | --- |`);
    const files = readdirSync(profDir);
    for (const seg of segs) for (const rd of rds) for (const c of configs) {
      const ps = files.filter((f) => f.startsWith(`${c}-rd${rd}-r`)).map((f) => JSON.parse(readFileSync(join(profDir, f), "utf8")).renderSegments?.[seg]).filter(Boolean);
      if (!ps.length) continue;
      // Per profile: stage share of the non-idle samples, then averaged over repeats.
      const busyShare = (p: Row) => 1 - (p.stages["idle (frame cap wait)"] ?? 0) / 100;
      const col = (names: string[]) => avg(ps.map((p: Row) => names.reduce((n, k) => n + (p.stages[k] ?? 0), 0) / Math.max(busyShare(p), 1e-9)));
      const vals = STAGE_COLS.map(([, names]) => col(names));
      const other = 100 - vals.reduce((a, b) => a + b, 0);
      const r = m(c, rd, seg);
      const busyMs = r?.fps ? (1000 / r.fps) * avg(ps.map(busyShare)) : NaN;
      out.push(`| ${seg} | ${rd} | ${c} | ${f1(busyMs, 2)} | ${vals.map((v) => f1(v)).join(" | ")} | ${f1(other)} |`);
    }
  }
  out.push("", `Frame-time histograms (edges ${JSON.stringify(meta.histEdgesMs)} ms, summed over repeats) are in \`means.jsonl\` (\`hist\`); per-frame logs stay in \`.runs/\`.`, "");
  const md = out.join("\n");
  writeFileSync(join(resDir, "tables.md"), md);
  return md;
}
