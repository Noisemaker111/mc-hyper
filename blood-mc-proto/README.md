# MC Hyper Blood Spike 2 — Live MC 1.21.1 TCP Server & Chunk Zlib Benchmark

> **Completed prototype spike (reference-only).** The live 1.21.1 TCP protocol and zlib framing proven here are now integrated into `blood-server/mc-proto/` (`mchyper-blood`). Make all live server protocol edits in `blood-server/`, not here.

Standalone pure-Blood (`v0.0.19`) Minecraft 1.21.1 (protocol `767`) TCP server and real-chunk zlib compression benchmark, built to validate Blood's networking (`std.sys.Net`, `std.sys.Uring`, `std.sys.Poll`, `std.sys.Signals`), `std.compress.deflate`, and `extern service` C-FFI ergonomics before expanding into the full Blood MC Hyper server.

## Layout

- `workspace.blood`: Blood workspace containing `server` and `bench`.
- `server/` (`mc_server`): Zero-FFI pure-Blood MC 1.21.1 TCP server:
  - Real Minecraft LEB128 VarInt codec + plain and `SetCompression(256)` threshold-compressed framing (`std.compress.deflate`).
  - Handshake (`0x00`), Status JSON + Ping/Pong (`0x00`/`0x01`), Offline Login + `SetCompression` + `LoginSuccess`, Configuration (`SelectKnownPacks`, all 11 full vanilla 1.21.1 registries with valid anonymous network NBT, `UpdateTags`, `FinishConfiguration`), Play Join burst (`VanillaPlayLoginS2C`, `SetDefaultSpawnPosition`, `SetHeldItem`, `GameEvent(13)`, `SetCenterChunk`, `ChunkBatchStart`, valid 16×16×384 24-section flat `ChunkData`, `ChunkBatchFinished`, `SynchronizePlayerPosition`, `PlayKeepAlive`), movement/keepalive acks, and `/tps` chat command replies.
  - `std.sys.Uring` (Linux `io_uring` multishot recv + provided buffer ring + zero-copy owned send buffers) with automatic fallback to `std.sys.Poll` (`epoll`/`kqueue`) + `std.sys.Signals` (`signalfd`) clean shutdown.
- `bench/` (`zlib_bench`): Reads 64 real uncompressed chunk NBT payloads from any Anvil `.mca` region file, verifies bit-for-bit inflate round-trip, and benchmarks pure-Blood `std.compress.deflate.deflate_zlib_level_with_scratch_into` against a tiny `extern service Libdeflate` C-FFI wrapper (`c/libdeflate_shim.c` resolving `libdeflate.so.0` via `dlopen`).

## Commands (run on the Linux build host with `blood 0.0.19`)

```sh
cd blood-mc-proto
blood check && blood test && blood lint
blood build mc_server.main -o ./build/mc_server
blood build zlib_bench.main -o ./build/zlib_bench

# Run server (auto-probes Uring, falls back to Poll; pass --poll or --compress -1 to override)
./build/mc_server --host 127.0.0.1 --port 25565 --compress 256

# Verify with mc-hyper's headless 1.21.1 TCP probe
bun ../tools/client-probe.ts --host 127.0.0.1 --port 25565 --mode status --protocol 767
bun ../tools/client-probe.ts --host 127.0.0.1 --port 25565 --mode play --protocol 767 --clients 50 --expect-registries 11 --expect-chunks 1 --test-move

# Benchmark 64 real .mca chunk payloads
./build/zlib_bench /path/to/r.0.0.mca 30
```

## Measured Results (Linux build host, Linux `6.8.0-155-generic`, `blood 0.0.19`)

- **Check / Test / Lint**: `blood check` OK, 5/5 native tests passed, 0 lint findings.
- **Compile time & binary size**:
  - `mc_server` (zero FFI): `5.52 s` cold / `1.82 s` cached release build, `651 KiB` (`666,424 B`) standalone native binary.
  - `zlib_bench` (with `libdeflate` C-FFI shim): `4.86 s` release build, `338 KiB` (`346,288 B`) native binary.
- **Live `client-probe.ts` (protocol `767`, `registries=11`, `chunks=1`, `terrain_ready=true`, `keepalive_acked=true`, `move_ok=true`, `cmd_reply=OK`)**:
  - 1 client status: `8–11 ms`
  - 1 client full play join: `12–14 ms`
  - 20 concurrent bots: `34–59 ms`
  - 50 concurrent bots (back-to-back waves proving fd/slot reuse): `60–109 ms` (compressed), `67–88 ms` (uncompressed)
- **Chunk Zlib Compression (64 real `.mca` chunks, bit-for-bit verified)**:
  - Vanilla Overworld (`1.52 MB` raw, avg `23.7 KB/chunk`):
    - Level 1: Pure Blood **430.09 MB/s** (`55 us/chunk`, `16.93%`) vs `libdeflate` `285.97 MB/s` (`82 us/chunk`, `15.43%`) — Blood **1.50× faster**
    - Level 4: Pure Blood **173.64 MB/s** (`136 us/chunk`, `14.60%`) vs `libdeflate` `179.34 MB/s` (`132 us/chunk`, `14.70%`) — parity
    - Level 6: Pure Blood **129.93 MB/s** (`182 us/chunk`, `14.12%`) vs `libdeflate` `129.00 MB/s` (`183 us/chunk`, `14.11%`) — parity
  - Modded ATM10 (`2.69 MB` raw, avg `42.0 KB/chunk`):
    - Level 1: Pure Blood **430.59 MB/s** (`97 us/chunk`, `21.61%`) vs `libdeflate` `254.90 MB/s` (`164 us/chunk`, `19.73%`) — Blood **1.69× faster**
    - Level 4: Pure Blood **155.74 MB/s** (`269 us/chunk`, `18.70%`) vs `libdeflate` `163.00 MB/s` (`257 us/chunk`, `18.75%`) — parity
    - Level 6: Pure Blood **115.42 MB/s** (`364 us/chunk`, `18.10%`) vs `libdeflate` `115.05 MB/s` (`365 us/chunk`, `18.12%`) — parity

## Networking & FFI Quirks Discovered

1. **`std.sys.Uring.open()` on Ubuntu `6.8.0-155-generic`**: `io_uring_setup` succeeds, but `io_uring_register(IORING_REGISTER_PBUF_RING)` returns `-EINVAL` (confirmed in standalone C even with `MAP_POPULATE`, `ring_entries=256`, `p.flags=0`, and `IOU_PBUF_RING_MMAP`). Blood's `std.sys.Uring.open()` cleanly returns `Option.None` and falls back to `std.sys.Poll`.
2. **Post-`io_uring` fallback spurious `EINTR` on first `Poll.wait`**: Tearing down a failed `IORING_SETUP_DEFER_TASKRUN` ring leaves a one-shot kernel `TIF_NOTIFY_SIGNAL` that interrupts the next `epoll_wait` with `-EINTR` (`poller.was_interrupted() == true`). Event loops must retry on spurious `EINTR` and use `std.sys.Signals` (`signalfd` registered via `Signals.poll_fd`) for clean shutdown.
3. **FFI slice ABI**: Blood's `extern service` passes `[u8]` / `mut [u8]` as `(ptr, size_t)`, matching `libdeflate_zlib_compress`'s `(in, in_nbytes, out, out_nbytes_avail)` signature directly with zero copies. Using `dlopen("libdeflate.so.0")` in a tiny C shim avoids requiring `-dev` headers/symlinks on machines that only have runtime `.so.0`.
4. **Linear `std.os.Fd` + `std.sys.SignalWatcher`**: Linear handles cannot be stored directly in a plain `Vec<Slot>` without linear `Vec` APIs; converting with `std.os.into_raw` / `std.os.from_raw` around `Net` / `Uring` calls while closing deterministically via `Net.close_quiet` keeps connection tables simple and leak-free, and Blood's linear checker catches any early-return leak on `SignalWatcher` at compile time.
