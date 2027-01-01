# History

What came before the code that is here now. Nothing on this page describes how the project works today.

## The stages

1. **Making Java servers faster (December 2026).** An add-on for real Java servers and modpacks, with its heavy parts in Rust. It became the Java drop-in in [`agent/`](../agent/README.md), whose Rust parts were later rewritten in Blood ([`blood-dropin/`](../blood-dropin/README.md)). It is paused.
2. **A server in Rust.** It tried to run mods by answering Java's and Minecraft's classes one method at a time with hand-written code. That work never ends: every pack calls thousands of methods, and each hand-written answer is a guess at what the real one does. It was stopped, and its code (`crates/`, `native/`) has been removed. Some scripts in `tools/` were written for it and cannot run without it.
3. **The rewrite in Blood.** The server and the client are written from what Minecraft's own code and data say, and [`blood-jvm`](../blood-jvm/README.md) runs the original bytecode of plugins and mods instead of imitating it. This is the current work. The client grew up in [mc-client-hyper](https://github.com/Noisemaker111/mc-client-hyper), now archived, and moved here.

## Stage 0

Before the first measurements could be trusted, more than a dozen runs were lost to the tools themselves. Comments in `tools/` refer to these causes by number.

1. **Each tool discovered the machine on its own, in the middle of a run.** A missing JDK or a missing `systemd-run` showed an hour in. Now `tools/lib/machine.ts` looks first, and a run that cannot work exits with 2 before it takes a lock or downloads anything.
2. **Shell syntax inside Bun.** `&&`, `>` and `cd` in Bun's shell templates broke on a Bun update. Programs are now started from a list of arguments (`tools/lib/proc.ts`), and the Bun version is pinned in `tools/manifest.toml`.
3. **Runs that did not end cleanly.** Java was killed before its exit hooks could write their files. There was also a lock held through a hang: a question to a frozen server waited for ever while its run kept the machine. Now one run lifecycle (`tools/lib/run.ts`) stops a server in steps, releases every lock, and writes what happened even when a run fails. Every request to a server ends with an answer or an error.
4. **A fix landed in one tool and the others kept the fault.** Two examples: waiting for chunks with one command each, and copying a server folder with symbolic links, which stops NeoForge from reading mixin configs in `mods/`. What tools share is now in `tools/lib`, folders are hard-linked with `linkTree`, and `tools/lib/lint.test.ts` fails when a known fault comes back.
5. **Jobs that lived in somebody's shell history.** Each timed job is now a recipe in `tools/jobs.ts`.

## Ideas from elsewhere

- [Calcite](https://github.com/tinuxongit/calcite) (AGPL-3.0) is a rewrite of vanilla Minecraft in Rust. Its way of timing chunk generation was followed. None of its code or data is here, and none may be added.
- Lithium, C2ME, Krypton, ScalableLux, FerriteCore, ModernFix, Paper and its forks were read for what slows Minecraft down.
