// Parallel named steps, streamed line by line and timed; the first failure
// stops the rest. Copied from the ship skill's templates/pipeline/check.ts.
export interface Step {
  name: string;
  cmd: string[];
  cwd?: string;
}

export interface StepResult {
  name: string;
  ok: boolean;
  /** Exit code, or null when the process was killed / could not start. */
  code: number | null;
  ms: number;
}

export interface RunOptions {
  cwd?: string;
  /** Receives prefixed stdout lines. Default: process.stdout. */
  stdout?: (line: string) => void;
  /** Receives prefixed stderr lines. Default: process.stderr. */
  stderr?: (line: string) => void;
}

const fmt = (ms: number) => `${(ms / 1000).toFixed(2)}s`;

/** Pumps a stream to `write`, one prefixed line at a time, as bytes arrive. */
async function pump(stream: ReadableStream<Uint8Array>, prefix: string, write: (line: string) => void): Promise<void> {
  const decoder = new TextDecoder();
  let buf = "";
  const emit = (line: string) => write(`${prefix}${line.replace(/\r$/, "")}\n`);
  for await (const chunk of stream) {
    buf += decoder.decode(chunk, { stream: true });
    let i: number;
    while ((i = buf.indexOf("\n")) >= 0) {
      emit(buf.slice(0, i));
      buf = buf.slice(i + 1);
    }
  }
  buf += decoder.decode();
  if (buf !== "") emit(buf);
}

export async function runSteps(
  steps: Step[],
  options: RunOptions = {},
): Promise<{ code: number; results: StepResult[] }> {
  const stdout = options.stdout ?? ((line: string) => process.stdout.write(line));
  const stderr = options.stderr ?? ((line: string) => process.stderr.write(line));
  const total0 = performance.now();

  type Proc = Bun.Subprocess<"ignore", "pipe", "pipe">;
  const running = new Map<string, Proc>();
  // Held in an object because it is set inside callbacks, which a bare `let` would hide from the type checker.
  const first: { failed: StepResult | null } = { failed: null };

  const killOthers = (except: string) => {
    for (const [name, proc] of running) {
      if (name !== except) {
        try {
          proc.kill();
        } catch {
          /* already gone */
        }
      }
    }
  };

  const runOne = async (step: Step): Promise<StepResult> => {
    const start = performance.now();
    const done = (code: number | null): StepResult => ({
      name: step.name,
      ok: code === 0,
      code,
      ms: Math.round(performance.now() - start),
    });
    let proc: Proc;
    try {
      proc = Bun.spawn([...step.cmd], {
        cwd: step.cwd ?? options.cwd ?? process.cwd(),
        stdin: "ignore",
        stdout: "pipe",
        stderr: "pipe",
      });
    } catch (error) {
      stderr(`[${step.name}] could not start (${step.cmd.join(" ")}): ${error instanceof Error ? error.message : error}\n`);
      const result = done(null);
      if (first.failed === null) {
        first.failed = result;
        killOthers(step.name);
      }
      return result;
    }
    running.set(step.name, proc);
    const prefix = `[${step.name}] `;
    const [code] = await Promise.all([
      proc.exited,
      pump(proc.stdout, prefix, stdout),
      pump(proc.stderr, prefix, stderr),
    ]).catch(async () => {
      try {
        proc.kill();
      } catch {
        /* already gone */
      }
      return [null] as const;
    });
    running.delete(step.name);
    const result = done(code);
    // Say so the moment a step ends, so a long run shows what is still going.
    if (first.failed === null) (result.ok ? stdout : stderr)(`[${step.name}] ${result.ok ? "done" : `failed (exit ${result.code ?? "killed"})`} in ${fmt(result.ms)}\n`);
    if (!result.ok && first.failed === null) {
      first.failed = result;
      killOthers(step.name);
    }
    return result;
  };

  for (const step of steps) stdout(`[${step.name}] $ ${step.cmd.join(" ")}\n`);
  const results = await Promise.all(steps.map(runOne));

  for (const r of results) {
    const mark = r.ok ? "ok  " : "FAIL";
    const tail = r.ok ? "" : ` (exit ${r.code ?? "killed"})`;
    (r.ok ? stdout : stderr)(`  ${mark} ${r.name} (${fmt(r.ms)})${tail}\n`);
  }
  const total = fmt(performance.now() - total0);
  if (first.failed) {
    stderr(`check FAILED at step "${first.failed.name}" after ${total} (exit ${first.failed.code ?? 1})\n`);
    return { code: first.failed.code ?? 1, results };
  }
  stdout(`check passed: ${results.length} step${results.length === 1 ? "" : "s"} in ${total}\n`);
  return { code: 0, results };
}
