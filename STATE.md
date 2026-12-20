# MC Hyper State

This file is a pointer, not a status board. Computed truth lives in commands and git history:

- Cockpit (branch sync, worktrees, local/remote unmerged branches, maps, receipts, recipes): `bun tools/status.ts`
- Build + unit + clippy gate: `bun tools/native-check.ts` (add `--clippy` for warnings-as-errors lint)
- Real unmodified desktop-client join proof: `bun tools/real-client-test.ts --help`
- Golden parity diff and guard: `bun tools/parity-diff.ts`
- Tool smoke / unit gate: `bun tools/job.ts smoke`
- Recent landed work: `git log --oneline --decorate -20`
- Player acceptance: [README](README.md#player-acceptance); current plan and results: [scoreboard](scoreboard.md)

Rules for keeping this honest:
- Never hand-type win counts, completion checkboxes, or readiness badges here; when this file and the commands disagree, the commands win.
- `hyper-v1` is trunk and the pure-Rust server (`crates/mchyper-*`); `client-v1` is the separate client rendering benchmark branch (`PERF.md`), not the server runtime.
- Gameplay or modpack readiness requires real desktop-client proof with `tools/real-client-test.ts`, never a headless probe alone.
