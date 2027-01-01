# Rejected fixes

Shortcuts that were tried or ruled out. Do not propose them again without something new. When you reject one, keep a test that fails if it comes back.

Comments in `tools/` refer to these by number, so add new ones at the end.

1. **Answering from a table of expected results, or hiding a difference.** No stubs, hardcoded answers, filters over differences or silent skips, in the product or in a scorer. If something cannot be done honestly, say so and leave it failing.
2. **Working out behaviour from a name.** A field called `MINEABLE_WITH_AXE` holds `minecraft:mineable/axe`, and NeoForge's `NUGGETS_IRON` holds `c:nuggets/iron`. Lowercasing a name or splitting it at underscores invents identifiers. Read the value the game sets, or run the original code. A folder called `client/` does not prove that a class is for the client either; the loader's metadata does.
3. **Writing single mods again in Blood by hand, or putting Mojang's or mods' files in the repository.** Mods' own bytecode is run as it is.
4. **Counting instead of checking.** "All packets covered" says nothing when half are stubs. A test has to put real input in and see real state change.
5. **Calling a packet player's run proof that the game is playable.** It shows that the bytes were right. What a person sees needs the real client.
6. **Debugging inside a slow live server or client.** Find the fault with `blood check`, one package's tests or one family of a scorer. A full session is the last check, not the working loop.
7. **Naming mods, game versions or game classes in a finder or an optimisation.** They must recognise shapes of bytecode and calls to the JDK. `tools/lib/map.test.ts` fails on any mod or game name in the finders.
8. **Calcite's code, tables or data.** It is AGPL-3.0.
9. **Symbolic links for `mods/` or `libraries/`** in a copied server folder. NeoForge then cannot read mixin configs. Use `linkTree` in `tools/lib/proc.ts`.
10. **Tuning Java's garbage collector, Java's ahead-of-time cache, or Netty's `io_uring` transport** to speed up a modded server. All were tried. The first two did not help, and the last corrupted the stream on Forge 1.20.1.
11. **Asserting an average tick time in a shared test machine's run.** One pause of the machine fails it. Use the median or a high percentile.
12. **Loading every missing class when Java code reflects over a jar.** Memory use exploded. Load what is asked for, and check a class's flags and parent before treating it as an enum.
13. **Hand-written answers for Java methods, one at a time.** This is what the former Rust server did. Run the original bytecode, and write native code only for what is native in Java too, or for what HotSpot replaces as well.
14. **Running Mojang's server for each test.** Record what it does once, with the recorder, and compare with the recording.
15. **Changing a recording or an expected answer so that a change passes.** A recording that looks wrong goes to the recorder, in a pull request of its own.
16. **A cache in front of slow code.** It gives old answers. Change the algorithm or the shape of the data.
