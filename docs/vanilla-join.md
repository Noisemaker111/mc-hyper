# Vanilla 1.21.1 join and rollback

Use PowerShell 7 on Windows from the server root with the three sibling checkouts, a JDK, a working Rust C/C++ toolchain and the MMT game cache for 1.21.1. The stock test uses a new offline profile on loopback. It opens a Minecraft window and closes it after capture. It does not use a launcher account.

1. Build the local debug server with `cargo build --locked -p mchyper-server`.
2. Run `bun tools/registry-proof.ts --join`. Keep the printed evidence directory. The jar hash, three revisions, MMT and registry hashes and wrong-ID result are in the receipt. The world uses seed 4242 and the adapter requests protocol 767.
3. Run `./tools/stock-desktop.ps1 .runs/registry-XXXXXX` using that directory. It copies the stopped server, launches Rust from inside the copy, joins with the stock client, waits 42 seconds after join and checks both trees against the original hashes. Inspect the captured frame and client log before claiming a rendered session.
4. Run `bun tools/stock-reopen.ts .runs/registry-XXXXXX/desktop-YYYY` with the printed desktop directory. Stock now writes to the disposable copy. The adapter checks the original player position and incoming chunks.

On this workstation the local compiler environment was loaded with `. .runs/cc/build.ps1` before the commands. It uses Zig 0.14.1 clang-cl and Windows SDK 10.0.26100.3916 headers with the existing xwin CRT.

## Scope

Stock and Rust returned the same player position (4.5, 65, 8.5). Before the fixes the default cache prevented startup inside the server folder, and launching from outside it left the stock client idle until it timed out after 30 seconds. A join log alone missed the timeout.

The first observed configuration difference with the Horizon probe was stock sending custom payload and enabled features before known packs. Rust went straight to known packs. When the probe declined the core pack, Rust supplied one biome versus stock's 64. Capture both configurations with the core pack accepted and declined to isolate the fallback. The stock desktop uses a different negotiation path.

This checks a read-only switch back. It does not prove inventory or block persistence, a Horizon desktop session, or launcher integration.
