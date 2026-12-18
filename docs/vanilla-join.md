# Vanilla 1.21.1 join and rollback

Use PowerShell 7 on Windows from the server root with the three sibling checkouts, a JDK, a working Rust C/C++ toolchain and the MMT game cache for 1.21.1. The stock test uses a new offline profile on loopback. It opens a Minecraft window and closes it after capture. It does not use a launcher account.

1. Build the local debug server with `cargo build --locked -p mchyper-server`.
2. Run `bun tools/registry-proof.ts --join`. Keep the printed evidence directory. The jar hash, three revisions, MMT and registry hashes and wrong-ID result are in the receipt. The world uses seed 4242 and the adapter requests protocol 767.
3. Run `./tools/stock-desktop.ps1 .runs/registry-XXXXXX` using that directory. It copies the stopped server and stages the executable beside the generated `1.21.1.registries` catalog. It checks all eleven registry packets and configuration packet order with the core pack both accepted and declined, joins with the stock client, waits 42 seconds after join and checks both trees against the original hashes. Inspect the captured frame and client log before claiming a rendered session.
4. Run `bun tools/stock-reopen.ts .runs/registry-XXXXXX/desktop-YYYY` with the printed desktop directory. Stock now writes to the disposable copy. The adapter checks the original player position and incoming chunks.

On this workstation the local compiler environment was loaded with `. .runs/cc/build.ps1` before the commands. It uses Zig 0.14.1 clang-cl and Windows SDK 10.0.26100.3916 headers with the existing xwin CRT.

## Scope

Stock and Rust returned the same player position (4.5, 65, 8.5). Before the fixes the default cache prevented startup inside the server folder, and launching from outside it left the stock client idle until it timed out after 30 seconds. A join log alone missed the timeout.

Without the catalog, the legacy fallback gives clients declining the core pack one biome. With the core pack accepted it sends 64 but assigns zero to plains instead of badlands. Keep the locally generated inline.bin beside the server executable as `1.21.1.registries` for stock ordering and inline data. A corrupt file fails startup. No Java process is needed to use it after capture. The server still uses a single plains fallback per chunk section. The check covers registry payloads and packet order, not tag values or per-cell biome fidelity.

This checks a read-only switch back. It does not prove inventory or block persistence, a Horizon desktop session, or launcher integration.

## Craft, place and reopen

1. Run `bun tools/registry-proof.ts --join --craft`. On a fresh stock world this creates a platform, places a stone target, moves HorizonProbe to (0.5, 90, 0.5) and gives the player one oak log.
2. Run `./tools/stock-desktop.ps1 .runs/registry-XXXXXX -Craft`. This enables saves only for the new copy. The stock desktop checks for the log, uses the server's `/craft planks` command, right-clicks the stone, checks the remaining three planks and requests a save. Window messages target only the isolated client. Inspect before.png, crafted.png and frame.png.
3. Run `bun tools/stock-reopen.ts .runs/registry-XXXXXX/desktop-YYYY`. The stock server reads the player's inventory and checks the block at (0, 91, 2) while the Horizon protocol probe is connected. The command must report three planks in slot zero, the placed plank and the original position.

The TCP restart test used to pass despite losing the remaining planks. After adding the inventory check, a separate desktop run exposed another defect. Both Rust codecs omitted the two component patch counts on plain stacks. The Java client disconnected as soon as it received the restored oak log. The stock client and stock server checks cover different failures.
