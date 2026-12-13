# MC Hyper

Modded Minecraft servers should run as lean as Calcite runs vanilla (Jon, 12/13).
Calcite (calcite.commonpowered.com) rewrote the vanilla server in Rust and
generates 1,024 new chunks in about a third of vanilla's time with a quarter of
the CPU and memory. It runs no mods and never will. MC Hyper brings that kind of
speed to the servers people actually run: modpacks like All the Mods 10 on
NeoForge, Forge and Fabric, any version.

Dropping it in must be as easy as Calcite: put one file in the server folder,
add one line to the pack's own `user_jvm_args.txt`, start the server the usual
way, and remove the line to go back. Nothing to convert in the world, the mods
or the configs.

Preserve exact gameplay: a patched server must behave like the same server
without it, mods included, proven by the parity oracle before any patch is on by
default. Unsure means unpatched. No version or mod names in patch logic. Every
speed claim is an interleaved A/B against the same stock server with its JSONL
in `results/`. Never touch the live ARK servers sharing the test box.

The headline numbers are the ones a host feels: seconds to generate new terrain,
tick time and TPS with players online, start-up time, and memory, on ATM10 first.
See STATE.md for the plan and PERF.md for every measurement.
