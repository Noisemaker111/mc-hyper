//! Live subprocess E2E tests for `mchyper-server --serve` RCON CLI flags
//! (`--rcon-bind`, `--rcon-password`).

use std::fs;
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mchyper_server::rcon::RconClient;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct ChildGuard {
    child: Child,
}

impl ChildGuard {
    fn new(child: Child) -> Self {
        Self { child }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait()
            && let Err(err) = self.child.kill()
        {
            eprintln!("child kill failed: {err}");
        }
        if let Err(err) = self.child.wait() {
            eprintln!("child wait failed: {err}");
        }
    }
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if self.0.exists()
            && let Err(err) = fs::remove_dir_all(&self.0)
        {
            eprintln!("temp dir cleanup failed ({}): {err}", self.0.display());
        }
    }
}

fn temp_dir(tag: &str) -> TempDirGuard {
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-cli-rcon-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    TempDirGuard(dir)
}

fn spawn_and_wait_for_rcon_addr(args: &[&str], cwd: Option<&PathBuf>) -> (ChildGuard, SocketAddr) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mchyper-server"));
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }

    let mut child = cmd.spawn().expect("spawn mchyper-server");
    let stdout = child.stdout.take().expect("capture child stdout");
    let stderr = child.stderr.take().expect("capture child stderr");
    let guard = ChildGuard::new(child);

    let (line_tx, line_rx) = mpsc::channel::<String>();
    let (err_tx, err_rx) = mpsc::channel::<String>();

    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        let mut receiver_open = true;
        for line in reader.lines().map_while(Result::ok) {
            if receiver_open && line_tx.send(line).is_err() {
                receiver_open = false;
            }
        }
    });

    thread::spawn(move || {
        let reader = BufReader::new(stderr);
        let mut collected = String::new();
        for line in reader.lines().map_while(Result::ok) {
            collected.push_str(&line);
            collected.push('\n');
        }
        if err_tx.send(collected).is_err() {
            // Main thread already found `rcon listening:` and dropped `err_rx`.
        }
    });

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen_stdout = Vec::new();
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match line_rx.recv_timeout(remaining.min(Duration::from_millis(200))) {
            Ok(line) => {
                if let Some(raw_addr) = line.strip_prefix("rcon listening:") {
                    let parsed: SocketAddr = raw_addr
                        .trim()
                        .parse()
                        .unwrap_or_else(|err| panic!("invalid rcon addr `{raw_addr}`: {err}"));
                    return (guard, parsed);
                }
                seen_stdout.push(line);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let stderr_text = err_rx.try_recv().unwrap_or_default();
    panic!(
        "timed out waiting for `rcon listening: <addr>`\nstdout:\n{}\nstderr:\n{}",
        seen_stdout.join("\n"),
        stderr_text
    );
}

#[test]
fn cli_serve_vanilla_with_rcon_answers_live_tps_and_profiler() {
    let (_guard, rcon_addr) = spawn_and_wait_for_rcon_addr(
        &[
            "--serve",
            "--vanilla",
            "--live-tick-ms",
            "5",
            "--bind",
            "127.0.0.1:0",
            "--rcon-bind",
            "127.0.0.1:0",
            "--rcon-password",
            "super-secret-pw",
        ],
        None,
    );

    let mut client = RconClient::connect(rcon_addr).expect("connect RconClient");

    let wrong_ok = client
        .authenticate("wrong")
        .expect("wrong password auth roundtrip");
    assert!(!wrong_ok, "wrong RCON password must be rejected");

    let right_ok = client
        .authenticate("super-secret-pw")
        .expect("valid password auth roundtrip");
    assert!(right_ok, "valid RCON password must authenticate");

    let wait_start = Instant::now();
    let mut tps_reply = String::new();
    while wait_start.elapsed() < Duration::from_secs(3) {
        tps_reply = client.command("/tps").expect("execute /tps");
        let live_ticks: u64 = tps_reply
            .split("live_ticks=")
            .nth(1)
            .and_then(|s| s.split_whitespace().next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        if live_ticks >= 1 {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }

    assert!(
        tps_reply.contains("MC Hyper /tps"),
        "expected /tps reply to contain `MC Hyper /tps`, got: {tps_reply}"
    );

    let profiler_reply = client.command("/profiler").expect("execute /profiler");
    assert!(
        profiler_reply.contains("MC Hyper profiler:")
            && profiler_reply.contains("subsystems(")
            && profiler_reply.contains("ticks="),
        "expected /profiler reply with real telemetry, got: {profiler_reply}"
    );
    let ticks_val: u64 = profiler_reply
        .split("ticks=")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .expect("parse ticks= from /profiler reply");
    assert!(
        ticks_val >= 1,
        "expected /profiler ticks >= 1, got {ticks_val} in {profiler_reply}"
    );
}

#[test]
fn cli_rcon_rejects_missing_or_empty_password() {
    let missing_pw = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .args(["--serve", "--vanilla", "--rcon-bind", "127.0.0.1:0"])
        .output()
        .expect("run --serve --vanilla --rcon-bind without password");
    assert_eq!(
        missing_pw.status.code(),
        Some(2),
        "--rcon-bind without --rcon-password must exit 2, got {:?}\nstderr={}",
        missing_pw.status,
        String::from_utf8_lossy(&missing_pw.stderr)
    );

    let empty_pw = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .args(["--serve", "--vanilla", "--rcon-password", ""])
        .output()
        .expect("run --serve --vanilla --rcon-password ''");
    assert_eq!(
        empty_pw.status.code(),
        Some(2),
        "empty --rcon-password must exit 2, got {:?}\nstderr={}",
        empty_pw.status,
        String::from_utf8_lossy(&empty_pw.stderr)
    );

    let whitespace_pw = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .args(["--serve", "--vanilla", "--rcon-password", "   "])
        .output()
        .expect("run --serve --vanilla --rcon-password '   '");
    assert_eq!(
        whitespace_pw.status.code(),
        Some(2),
        "whitespace --rcon-password must exit 2, got {:?}\nstderr={}",
        whitespace_pw.status,
        String::from_utf8_lossy(&whitespace_pw.stderr)
    );
}

#[test]
fn cli_serve_pack_vanilla_with_default_rcon_bind_serves_tps() {
    let root = temp_dir("pack-vanilla");
    let pack_dir = root.0.join("pack");
    fs::create_dir_all(pack_dir.join("mods")).expect("create pack mods dir");
    fs::write(
        pack_dir.join("server.properties"),
        "motd=RCON Pack Probe\nmax-players=8\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25595\nonline-mode=false\n",
    )
    .expect("write server.properties");

    let pack_str = pack_dir.to_str().expect("utf8 pack path").to_string();
    let (_guard, rcon_addr) = spawn_and_wait_for_rcon_addr(
        &[
            "--serve",
            "--pack",
            &pack_str,
            "--vanilla",
            "--live-tick-ms",
            "5",
            "--bind",
            "127.0.0.1:0",
            "--rcon-password",
            "pack-secret-pw",
        ],
        Some(&root.0),
    );

    let mut client = RconClient::connect(rcon_addr).expect("connect pack RconClient");
    assert!(
        !client.authenticate("nope").expect("wrong pw roundtrip"),
        "wrong password must fail on pack RCON"
    );
    assert!(
        client
            .authenticate("pack-secret-pw")
            .expect("valid pw roundtrip"),
        "valid password must succeed on pack RCON"
    );
    let tps_reply = client.command("/tps").expect("execute /tps on pack");
    assert!(
        tps_reply.contains("MC Hyper /tps"),
        "expected /tps reply on pack, got: {tps_reply}"
    );
}
