# MC Hyper

Zero-JVM Minecraft server (`hyper-v1` trunk, Rust + pure-Blood stack: `blood-server/`, `blood-anvil/`, `blood-jvm/`, `blood-mod-aot/`), paired with `mc-client-hyper` (client) and `modding-accelerator` (version/loader rules & Java oracle). Update `scoreboard.md` after each measured step.

- **Real game assets only (zero mocks/toy benches):** verify and benchmark against real unmodified Minecraft server JARs, real `.mca` regions, and real Fabric/NeoForge mod JARs with bit-for-bit parity against HotSpot JDK 25; keep copyrighted Mojang JARs out of Git.
- **Real Mojang `.nbt` & Jigsaw templates only (`blood-worldgen/`):** `blood-worldgen` MUST load and assemble real Mojang `1.21.1` `.nbt` structure templates and `template_pool/*.json` Jigsaw graphs directly from the real read-only `1.21.1` server JAR (preserving exact blockstate `Name` + `Properties`, rotation, and mirroring) — NEVER hand-code boxy imitation structure rooms!
- **Blood builds & gates:** run heavy Blood builds, scrubbed tests (`BLOOD_RT_SCRUB=1 blood test --release`), `blood check --all-errors`, explicit-file `blood lint`, and benchmarks on Linux `dev-box` (`ssh t3`). Keep `package.lock` at the workspace/package root.
- **Rust golden guard:** `tools/land.ts` (`fixtures/golden/`). Keep public Rust module lists and dispatch tables alphabetical; keep missing providers explicit; leave live ARK servers untouched.
- Land with `door` on `hyper-v1` (private repo, no push CI).
