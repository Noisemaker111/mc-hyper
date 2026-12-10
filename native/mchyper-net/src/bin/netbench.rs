//! netbench: the same Minecraft-shaped traffic through each server backend, interleaved, one JSON line per run.
//!   cargo run --release -p mchyper-net --bin netbench -- --players 80 --packets 60 --size 24 --ticks 200 --repeat 3
//! Server side is measured on its own thread (CLOCK_THREAD_CPUTIME_ID, exact syscall counts); a client thread reads
//! every frame, timestamps delivery (send→receive latency) and sends each player's 1 move packet per tick.
use mchyper_net::*;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct Args { players: usize, packets: usize, size: usize, ticks: usize, rate: u64, repeat: usize, backends: Vec<String> }

fn args() -> Args {
    let mut a = Args { players: 80, packets: 60, size: 24, ticks: 200, rate: 20, repeat: 3, backends: vec!["epoll-packet".into(), "epoll-batch".into(), "uring".into()] };
    let v: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i + 1 < v.len() {
        let x = &v[i + 1];
        match v[i].as_str() {
            "--players" => a.players = x.parse().unwrap(),
            "--packets" => a.packets = x.parse().unwrap(),
            "--size" => a.size = x.parse().unwrap(),
            "--ticks" => a.ticks = x.parse().unwrap(),
            "--rate" => a.rate = x.parse().unwrap(),
            "--repeat" => a.repeat = x.parse().unwrap(),
            "--backends" => a.backends = x.split(',').map(String::from).collect(),
            o => panic!("unknown arg {o}"),
        }
        i += 2;
    }
    assert!(a.size >= FRAME_HDR, "--size must be >= {FRAME_HDR}");
    a
}

/// Client side: drains every socket, parses frames, records latency of each frame; sends one move packet per player per tick.
fn client(socks: Vec<std::net::TcpStream>, stop: Arc<AtomicBool>, rate: u64) -> (Vec<u32>, u64) {
    let fds: Vec<i32> = socks.iter().map(|s| s.as_raw_fd()).collect();
    let ep = unsafe { libc::epoll_create1(0) };
    for (i, &fd) in fds.iter().enumerate() {
        let mut ev = libc::epoll_event { events: libc::EPOLLIN as u32, u64: i as u64 };
        unsafe { libc::epoll_ctl(ep, libc::EPOLL_CTL_ADD, fd, &mut ev) };
    }
    let mut pending: Vec<Vec<u8>> = vec![Vec::new(); fds.len()];
    let mut lat_us = Vec::with_capacity(1 << 20);
    let mut frames = 0u64;
    let mut buf = vec![0u8; 1 << 16];
    let mut evs = vec![libc::epoll_event { events: 0, u64: 0 }; fds.len()];
    let period = 1_000_000_000 / rate;
    let mut next_move = now_ns();
    let mut mv = [0u8; 40];
    while !stop.load(Ordering::Relaxed) {
        let wait_ms = ((next_move.saturating_sub(now_ns())) / 1_000_000) as i32;
        let n = unsafe { libc::epoll_wait(ep, evs.as_mut_ptr(), evs.len() as i32, wait_ms.min(5)) };
        for e in &evs[..n.max(0) as usize] {
            let i = e.u64 as usize;
            loop {
                let r = unsafe { libc::read(fds[i], buf.as_mut_ptr() as *mut _, buf.len()) };
                if r <= 0 { break; }
                let t = now_ns();
                let p = &mut pending[i];
                p.extend_from_slice(&buf[..r as usize]);
                let mut off = 0;
                while p.len() - off >= FRAME_HDR {
                    let len = u32::from_le_bytes(p[off..off + 4].try_into().unwrap()) as usize;
                    if p.len() - off < len { break; }
                    let ts = u64::from_le_bytes(p[off + 4..off + 12].try_into().unwrap());
                    lat_us.push(((t.saturating_sub(ts)) / 1000) as u32);
                    frames += 1;
                    off += len;
                }
                p.drain(..off);
            }
        }
        if now_ns() >= next_move {
            put_frame(&mut mv, 40, now_ns());
            for &fd in &fds { unsafe { libc::write(fd, mv.as_ptr() as *const _, 40) }; }
            next_move += period;
        }
    }
    unsafe { libc::close(ep) };
    (lat_us, frames)
}

fn pct(v: &mut [u32], p: f64) -> u32 {
    if v.is_empty() { return 0; }
    v.sort_unstable();
    v[((p / 100.0) * (v.len() - 1) as f64).round() as usize]
}

fn run(name: &str, a: &Args) -> String {
    let (srv, cli) = socket_pairs(a.players).expect("sockets");
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let rate = a.rate;
    let ct = std::thread::spawn(move || client(cli, s2, rate));
    let mut be: Box<dyn Backend> = match name {
        "epoll-packet" => Box::new(Epoll::new(srv, false).unwrap()),
        "epoll-batch" => Box::new(Epoll::new(srv, true).unwrap()),
        "uring" => Box::new(Uring::new(srv, a.packets * a.size).unwrap()),
        o => panic!("unknown backend {o}"),
    };
    let period = 1_000_000_000 / a.rate;
    let mut cpu = Vec::with_capacity(a.ticks);
    let mut tot = TickStats::default();
    let start = now_ns();
    for t in 0..a.ticks as u64 {
        let target = start + t * period;
        let now = now_ns();
        if target > now { std::thread::sleep(Duration::from_nanos(target - now)); }
        let c0 = thread_cpu_ns();
        let st = be.tick(a.packets, a.size);
        cpu.push(((thread_cpu_ns() - c0) / 1000) as u32);
        tot.syscalls += st.syscalls;
        tot.bytes_in += st.bytes_in;
        tot.bytes_out += st.bytes_out;
        tot.short_writes += st.short_writes;
    }
    std::thread::sleep(Duration::from_millis(200));
    stop.store(true, Ordering::Relaxed);
    let (mut lat, frames) = ct.join().unwrap();
    let pkts = (a.players * a.packets * a.ticks) as f64;
    let cpu_sum: u64 = cpu.iter().map(|&x| x as u64).sum();
    let mut cpu_s = cpu.clone();
    format!(
        "{{\"type\":\"netbench\",\"backend\":\"{}\",\"players\":{},\"packetsPerPlayerTick\":{},\"size\":{},\"ticks\":{},\"cpuUsPerTick\":{{\"avg\":{:.1},\"p50\":{},\"p99\":{}}},\"nsPerPacket\":{:.1},\"syscallsPerTick\":{:.1},\"shortWrites\":{},\"framesDelivered\":{},\"framesSent\":{},\"latencyUs\":{{\"p50\":{},\"p99\":{},\"max\":{}}},\"mbOutPerS\":{:.1}}}",
        name, a.players, a.packets, a.size, a.ticks,
        cpu_sum as f64 / a.ticks as f64, pct(&mut cpu_s, 50.0), pct(&mut cpu_s, 99.0),
        cpu_sum as f64 * 1000.0 / pkts, tot.syscalls as f64 / a.ticks as f64, tot.short_writes, frames, pkts as u64,
        pct(&mut lat, 50.0), pct(&mut lat, 99.0), lat.iter().max().copied().unwrap_or(0),
        tot.bytes_out as f64 / 1e6 / (a.ticks as f64 / a.rate as f64)
    )
}

fn main() {
    let a = args();
    for r in 0..a.repeat {
        let order: Vec<&String> = if r % 2 == 0 { a.backends.iter().collect() } else { a.backends.iter().rev().collect() };
        for b in order { println!("{}", run(b, &a)); }
    }
}
