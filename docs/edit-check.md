# Checking while you edit

## Blood

From the repository root (for the client, from `blood-client/`):

```sh
blood check                    # types and ownership; run this first
blood test                     # all of them, which is quicker than one package's; -k <text> for some
blood lint <file.blood>
```

Code that does not compile can make `blood test` hang without a word, and `blood check` names the error. For memory, FFI or unsafe changes also run `BLOOD_RT_SCRUB=1 blood test --release <package>`.

A pull request runs the tests of every package you changed and of every package that uses it (`.github/blood-tests.sh`). To see whether behaviour came closer to Minecraft's, run the scorer on the part you touched: see [the server's checks](../blood-server/README.md#building-and-testing).

## Bun tools

```sh
bun run check                                     # what the workflow runs: tool tests and the check on @derived notes
bun tools/edit-check.ts --lint-only tools/a.ts    # names and syntax of the files you changed
bun tools/edit-check.ts tools/a.ts                # that, and the tests that go with them
bun run inspect-code tools/a.ts:10-40 'tools/b.ts::needle'
```

`inspect-code` prints up to 12 places in one go, and fails if one of them is not there.

`edit-check` was written for the former Rust server. Always give it files: with none it looks for a Rust crate that is gone. Its `--logs` option reads test output of that server and is of no use now. `--watch` keeps checking as you save; `--status` shows its last result and `--stop` ends it. Results are in `.runs/edit-check/` and `.runs/edit-check-watch/`. A failing test is run once more by itself, and two different results are reported as inconsistent rather than as a pass.
