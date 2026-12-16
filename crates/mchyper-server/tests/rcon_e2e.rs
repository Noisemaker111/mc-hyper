//! Live TCP end-to-end tests for pure-Rust Source RCON (`rcon.rs`) attached to
//! `VanillaSessionServer`, including constant-time auth, fail-closed framing,
//! real live tick telemetry, concurrent clients, and clean <50 ms shutdown.

use std::io::{self, Cursor, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use mchyper_server::rcon::{
    MAX_RCON_PACKET_BYTES, RconClient, RconConfig, RconPacket, RconServer,
    SERVERDATA_EXECCOMMAND, constant_time_eq, encode_rcon_packet, read_rcon_packet,
};
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};

#[test]
fn rcon_auth_and_live_vanilla_server_commands_e2e() {
    let server = Arc::new(
        VanillaSessionServer::start_with_config(VanillaSessionConfig {
            live_tick_interval_ms: Some(5),
            ..Default::default()
        })
        .expect("start vanilla session server with live ticks"),
    );

    let wait_start = Instant::now();
    while server.live_ticks_executed() < 3 && wait_start.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        server.live_ticks_executed() >= 3,
        "expected live ticks to accumulate, got {}",
        server.live_ticks_executed()
    );

    let password = "hyper-rcon-secret-value";
    let mut rcon =
        RconServer::start_attached_to_vanilla("127.0.0.1:0", password, Arc::clone(&server))
            .expect("start RCON server");
    let rcon_addr = rcon.addr();

    let mut client = RconClient::connect(rcon_addr).expect("connect RconClient");

    // 1. Command before auth must fail closed with PermissionDenied.
    let unauth_err = client
        .command("/tps")
        .expect_err("command before auth must be rejected");
    assert_eq!(unauth_err.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(rcon.commands_executed(), 0);

    // 2. Wrong password must return Ok(false) and increment auth_failures().
    assert!(
        !client
            .authenticate("wrong-password")
            .expect("wrong password auth packet roundtrip"),
        "wrong password must fail authentication"
    );
    assert!(
        rcon.auth_failures() >= 1,
        "expected auth_failures >= 1, got {}",
        rcon.auth_failures()
    );
    assert!(!client.is_authenticated());

    // 3. Command after failed auth must still be rejected.
    let still_unauth = client
        .command("/status")
        .expect_err("command after failed auth must be rejected");
    assert_eq!(still_unauth.kind(), io::ErrorKind::PermissionDenied);

    // 4. Right password succeeds.
    assert!(
        client
            .authenticate(password)
            .expect("valid password auth packet roundtrip"),
        "valid password must authenticate"
    );
    assert!(client.is_authenticated());

    // 5. /tps returns live TPS and MSPT from VanillaSessionServer.
    let tps_reply = client.command("/tps").expect("execute /tps");
    assert!(
        tps_reply.contains("TPS=") && tps_reply.contains("MSPT"),
        "unexpected /tps reply: {tps_reply}"
    );

    // 6. /profiler returns real telemetry sample count >= 1.
    let profiler_reply = client.command("/profiler").expect("execute /profiler");
    assert!(
        profiler_reply.contains("MC Hyper profiler:"),
        "unexpected /profiler reply: {profiler_reply}"
    );
    let ticks_val: usize = profiler_reply
        .split("ticks=")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|num| num.parse().ok())
        .expect("parse ticks= from /profiler reply");
    assert!(
        ticks_val >= 1,
        "expected /profiler ticks >= 1, got {ticks_val} in {profiler_reply}"
    );

    let list_reply = client.command("/list").expect("execute /list");
    assert!(
        list_reply.contains("0 of a max of"),
        "unexpected /list reply: {list_reply}"
    );

    // 7. Run 10 concurrent RCON client commands simultaneously.
    let mut workers = Vec::with_capacity(10);
    for idx in 0..10usize {
        let addr = rcon_addr;
        let pw = password.to_owned();
        workers.push(thread::spawn(move || {
            let mut c = RconClient::connect(addr).expect("connect concurrent RconClient");
            assert!(
                c.authenticate(&pw).expect("concurrent auth"),
                "concurrent client {idx} failed auth"
            );
            let cmd = if idx % 2 == 0 { "/status" } else { "/players" };
            let reply = c.command(cmd).expect("concurrent command");
            assert!(!reply.is_empty(), "empty reply for client {idx}");
        }));
    }
    for worker in workers {
        worker.join().expect("concurrent RconClient worker panicked");
    }

    assert!(
        rcon.commands_executed() >= 12,
        "expected commands_executed >= 12, got {}",
        rcon.commands_executed()
    );

    // 8. Clean, idempotent shutdown within < 50 ms.
    let stop_start = Instant::now();
    rcon.stop();
    let stop_elapsed = stop_start.elapsed();
    rcon.stop();
    assert!(
        stop_elapsed < Duration::from_millis(50),
        "RconServer::stop took {stop_elapsed:?}, expected < 50 ms"
    );

    if let Ok(owned_server) = Arc::try_unwrap(server) {
        owned_server.shutdown();
    }
}

#[test]
fn rcon_rejects_empty_password_and_oversized_or_truncated_frames() {
    let handler: Arc<dyn Fn(&str) -> String + Send + Sync> =
        Arc::new(|cmd| format!("echo:{cmd}"));

    // 1. Empty password fails closed with InvalidInput.
    let err = match RconServer::start(
        RconConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            password: String::new(),
        },
        Arc::clone(&handler),
    ) {
        Ok(_) => panic!("empty password must be rejected"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);

    // 2. Constant-time comparison checks.
    assert!(constant_time_eq(b"alpha-secret", b"alpha-secret"));
    assert!(!constant_time_eq(b"alpha-secret", b"alpha-secreT"));
    assert!(!constant_time_eq(b"alpha-secret", b"alpha"));
    assert!(constant_time_eq(b"", b""));

    // 3. Unit-level frame validation: below-min, oversized, missing NULs, truncated.
    let mut below_min = Cursor::new(9i32.to_le_bytes().to_vec());
    assert_eq!(
        read_rcon_packet(&mut below_min)
            .expect_err("length < 10 must fail")
            .kind(),
        io::ErrorKind::InvalidData
    );

    let mut oversized_buf = Cursor::new(((MAX_RCON_PACKET_BYTES as i32) + 1).to_le_bytes().to_vec());
    assert_eq!(
        read_rcon_packet(&mut oversized_buf)
            .expect_err("length > 64 KiB must fail")
            .kind(),
        io::ErrorKind::InvalidData
    );

    let mut bad_nul = Vec::new();
    bad_nul.extend_from_slice(&10i32.to_le_bytes());
    bad_nul.extend_from_slice(&1i32.to_le_bytes());
    bad_nul.extend_from_slice(&SERVERDATA_EXECCOMMAND.to_le_bytes());
    bad_nul.extend_from_slice(&[0x00, 0x01]);
    assert_eq!(
        read_rcon_packet(&mut Cursor::new(bad_nul))
            .expect_err("missing 0x00 0x00 terminator must fail")
            .kind(),
        io::ErrorKind::InvalidData
    );

    let valid = encode_rcon_packet(&RconPacket {
        request_id: 7,
        packet_type: SERVERDATA_EXECCOMMAND,
        payload: "ping".to_string(),
    })
    .expect("encode valid packet");
    let truncated = &valid[..valid.len() - 3];
    assert_eq!(
        read_rcon_packet(&mut Cursor::new(truncated))
            .expect_err("truncated packet must fail")
            .kind(),
        io::ErrorKind::UnexpectedEof
    );

    // 4. Live TCP oversized frame & truncated frame fail closed without crashing the server.
    let mut rcon = RconServer::start(
        RconConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            password: "frame-guard-password".to_string(),
        },
        handler,
    )
    .expect("start RconServer");

    {
        let mut raw_oversized = TcpStream::connect(rcon.addr()).expect("connect oversized socket");
        raw_oversized
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("set timeout");
        raw_oversized
            .write_all(&((MAX_RCON_PACKET_BYTES as i32) + 64).to_le_bytes())
            .expect("send oversized header");
        raw_oversized.flush().expect("flush oversized header");
        let mut probe = [0u8; 16];
        let read_res = io::Read::read(&mut raw_oversized, &mut probe);
        assert!(
            matches!(read_res, Ok(0) | Err(_)),
            "oversized frame must close socket cleanly, got {read_res:?}"
        );
    }

    {
        let mut raw_truncated = TcpStream::connect(rcon.addr()).expect("connect truncated socket");
        raw_truncated
            .write_all(&14i32.to_le_bytes())
            .expect("send partial length");
        raw_truncated
            .write_all(&[1u8, 0, 0, 0])
            .expect("send partial header");
        raw_truncated.flush().expect("flush truncated");
        raw_truncated
            .shutdown(std::net::Shutdown::Write)
            .expect("shutdown write half");
        let mut probe = [0u8; 16];
        let read_res = io::Read::read(&mut raw_truncated, &mut probe);
        assert!(
            matches!(read_res, Ok(0) | Err(_)),
            "truncated frame must close socket cleanly, got {read_res:?}"
        );
    }

    // Server remains healthy and serves valid authenticated commands afterwards.
    let mut client = RconClient::connect(rcon.addr()).expect("connect valid client");
    assert!(
        client
            .authenticate("frame-guard-password")
            .expect("auth valid client")
    );
    assert_eq!(client.command("hello").expect("command"), "echo:hello");
    assert_eq!(rcon.commands_executed(), 1);

    rcon.stop();
}
