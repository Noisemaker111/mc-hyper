//! MC Hyper networking experiments: three server-side send/receive backends on the same Minecraft-shaped workload
//! (N players, P packets of S bytes to each player per tick, one move packet from each player per tick), so the cost
//! of "one syscall per packet" (vanilla's writeAndFlush on epoll) can be set against batching and raw io_uring.
//!
//! - `EpollPerPacket`: epoll_wait + read until EAGAIN; one write() per packet (what a flush per packet costs).
//! - `EpollBatched`:   same receive; one write() per player per tick (a per-tick flush).
//! - `Uring`:          multishot recv into a provided-buffer ring (armed once per socket), one registered (fixed)
//!                     send buffer per player, every player's send queued as one SQE and submitted with one
//!                     io_uring_enter per tick; completions reaped without a syscall.
//!
//! Every syscall the server side makes is counted here, so "syscalls per tick" is exact, not sampled.

use io_uring::{IoUring, cqueue, opcode, types};
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::net::{TcpListener, TcpStream};

pub const FRAME_HDR: usize = 12; // u32 len + u64 send timestamp (CLOCK_MONOTONIC ns)

pub fn now_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

pub fn thread_cpu_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// Writes one frame of `size` bytes (>= FRAME_HDR) stamped with `ts` into `out`.
pub fn put_frame(out: &mut [u8], size: usize, ts: u64) {
    out[0..4].copy_from_slice(&(size as u32).to_le_bytes());
    out[4..12].copy_from_slice(&ts.to_le_bytes());
    for b in &mut out[12..size] {
        *b = 0x5a;
    }
}

/// N connected loopback pairs: server ends non-blocking (the backend owns them), client ends for the client thread.
pub fn socket_pairs(n: usize) -> io::Result<(Vec<TcpStream>, Vec<TcpStream>)> {
    let l = TcpListener::bind("127.0.0.1:0")?;
    let addr = l.local_addr()?;
    let (mut srv, mut cli) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for _ in 0..n {
        let c = TcpStream::connect(addr)?;
        let (s, _) = l.accept()?;
        c.set_nodelay(true)?;
        s.set_nodelay(true)?; // Minecraft sets TCP_NODELAY
        s.set_nonblocking(true)?;
        c.set_nonblocking(true)?;
        srv.push(s);
        cli.push(c);
    }
    Ok((srv, cli))
}

#[derive(Default, Clone, Copy, Debug)]
pub struct TickStats {
    pub syscalls: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub short_writes: u64,
}

pub trait Backend {
    fn name(&self) -> &'static str;
    /// One server tick: take in whatever the players sent, then send `per_player` packets of `size` bytes to each.
    fn tick(&mut self, per_player: usize, size: usize) -> TickStats;
}

// ---------------------------------------------------------------- epoll
pub struct Epoll {
    ep: RawFd,
    fds: Vec<RawFd>,
    _socks: Vec<TcpStream>,
    rbuf: Vec<u8>,
    wbuf: Vec<u8>,
    batched: bool,
    events: Vec<libc::epoll_event>,
}

impl Epoll {
    pub fn new(socks: Vec<TcpStream>, batched: bool) -> io::Result<Self> {
        let ep = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        if ep < 0 {
            return Err(io::Error::last_os_error());
        }
        let fds: Vec<RawFd> = socks.iter().map(|s| s.as_raw_fd()).collect();
        for (i, &fd) in fds.iter().enumerate() {
            let mut ev = libc::epoll_event { events: libc::EPOLLIN as u32, u64: i as u64 };
            if unsafe { libc::epoll_ctl(ep, libc::EPOLL_CTL_ADD, fd, &mut ev) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let n = fds.len();
        Ok(Self { ep, fds, _socks: socks, rbuf: vec![0; 65536], wbuf: Vec::new(), batched, events: vec![libc::epoll_event { events: 0, u64: 0 }; n.max(1)] })
    }
}

impl Backend for Epoll {
    fn name(&self) -> &'static str {
        if self.batched { "epoll-batch" } else { "epoll-packet" }
    }
    fn tick(&mut self, per_player: usize, size: usize) -> TickStats {
        let mut st = TickStats::default();
        // receive
        let n = unsafe { libc::epoll_wait(self.ep, self.events.as_mut_ptr(), self.events.len() as i32, 0) };
        st.syscalls += 1;
        for e in &self.events[..n.max(0) as usize] {
            let fd = self.fds[e.u64 as usize];
            loop {
                let r = unsafe { libc::read(fd, self.rbuf.as_mut_ptr() as *mut _, self.rbuf.len()) };
                st.syscalls += 1;
                if r <= 0 {
                    break;
                }
                st.bytes_in += r as u64;
            }
        }
        // send
        let ts = now_ns();
        if self.batched {
            self.wbuf.resize(per_player * size, 0);
            for p in 0..per_player {
                put_frame(&mut self.wbuf[p * size..], size, ts);
            }
            for &fd in &self.fds {
                let mut off = 0;
                while off < self.wbuf.len() {
                    let r = unsafe { libc::write(fd, self.wbuf[off..].as_ptr() as *const _, self.wbuf.len() - off) };
                    st.syscalls += 1;
                    if r <= 0 {
                        st.short_writes += 1;
                        break;
                    }
                    off += r as usize;
                }
                st.bytes_out += off as u64;
            }
        } else {
            self.wbuf.resize(size, 0);
            put_frame(&mut self.wbuf, size, ts);
            for &fd in &self.fds {
                for _ in 0..per_player {
                    let r = unsafe { libc::write(fd, self.wbuf.as_ptr() as *const _, size) };
                    st.syscalls += 1;
                    if r != size as isize {
                        st.short_writes += 1;
                        if r <= 0 {
                            break;
                        }
                    }
                    st.bytes_out += r.max(0) as u64;
                }
            }
        }
        st
    }
}

impl Drop for Epoll {
    fn drop(&mut self) {
        unsafe { libc::close(self.ep) };
    }
}

// ---------------------------------------------------------------- io_uring
const RECV: u64 = 1 << 62;
const SEND: u64 = 1 << 61;
const BGID: u16 = 7;
const RBUF: usize = 4096;

pub struct Uring {
    ring: IoUring,
    fds: Vec<RawFd>,
    _socks: Vec<TcpStream>,
    send_bufs: Vec<Vec<u8>>, // registered once: buffer i belongs to player i
    send_cap: usize,
    rbuf_mem: Vec<u8>,       // provided receive buffers
    nbufs: u16,
    pbuf_ring: Option<*mut types::BufRingEntry>, // kernel buffer ring if this kernel accepts one, else legacy ProvideBuffers
    tail: u16,
    pub inflight_sends: u64,
    busy: Vec<bool>, // a send still in flight owns its registered buffer
}

impl Uring {
    pub fn uses_buf_ring(&self) -> bool {
        self.pbuf_ring.is_some()
    }

    pub fn new(socks: Vec<TcpStream>, send_cap: usize) -> io::Result<Self> {
        let n = socks.len();
        let ring = IoUring::builder().setup_single_issuer().setup_coop_taskrun().build((4 * n).next_power_of_two().max(256) as u32).map_err(|e| io::Error::other(format!("setup: {e}")))?;
        let fds: Vec<RawFd> = socks.iter().map(|s| s.as_raw_fd()).collect();
        let mut send_bufs: Vec<Vec<u8>> = (0..n).map(|_| vec![0u8; send_cap]).collect();
        let iovs: Vec<libc::iovec> = send_bufs.iter_mut().map(|b| libc::iovec { iov_base: b.as_mut_ptr() as *mut _, iov_len: b.len() }).collect();
        unsafe { ring.submitter().register_buffers(&iovs).map_err(|e| io::Error::other(format!("register_buffers: {e}")))? };
        // receive buffers: a registered buffer ring (5.19+) when the kernel takes it; Ubuntu 6.8.0-151 on this box answers
        // EINVAL even to the raw syscall, so fall back to legacy provided buffers (5.7+), re-provided in the tick's submit
        let nbufs: u16 = (n * 4).next_power_of_two().clamp(64, 32768) as u16;
        let bytes = (nbufs as usize * std::mem::size_of::<types::BufRingEntry>()).max(4096);
        let mem = unsafe { libc::mmap(std::ptr::null_mut(), bytes, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_ANONYMOUS | libc::MAP_PRIVATE, -1, 0) };
        let pbuf_ring = if mem != libc::MAP_FAILED && unsafe { ring.submitter().register_buf_ring_with_flags(mem as u64, nbufs, BGID, 0) }.is_ok() {
            Some(mem as *mut types::BufRingEntry)
        } else {
            if mem != libc::MAP_FAILED { unsafe { libc::munmap(mem, bytes) }; }
            None
        };
        let rbuf_mem = vec![0u8; nbufs as usize * RBUF];
        let mut me = Self { ring, fds, _socks: socks, send_bufs, send_cap, rbuf_mem, nbufs, pbuf_ring, tail: 0, inflight_sends: 0, busy: vec![false; n] };
        if me.pbuf_ring.is_some() {
            for bid in 0..nbufs { me.give_back(bid); }
            me.publish_tail();
        } else {
            let sqe = opcode::ProvideBuffers::new(me.rbuf_mem.as_mut_ptr(), RBUF as i32, nbufs, BGID, 0).build().user_data(0);
            unsafe { me.ring.submission().push(&sqe).map_err(|_| io::Error::other("sq full"))? };
        }
        for i in 0..n {
            me.arm_recv(i)?;
        }
        me.ring.submit()?;
        Ok(me)
    }

    fn give_back(&mut self, bid: u16) {
        match self.pbuf_ring {
            Some(rm) => {
                let e = unsafe { &mut *rm.add((self.tail & (self.nbufs - 1)) as usize) };
                e.set_addr(self.rbuf_mem.as_ptr() as u64 + bid as u64 * RBUF as u64);
                e.set_len(RBUF as u32);
                e.set_bid(bid);
                self.tail = self.tail.wrapping_add(1);
            }
            None => {
                let p = unsafe { self.rbuf_mem.as_mut_ptr().add(bid as usize * RBUF) };
                let sqe = opcode::ProvideBuffers::new(p, RBUF as i32, 1, BGID, bid).build().user_data(0);
                while unsafe { self.ring.submission().push(&sqe) }.is_err() {
                    let _ = self.ring.submit();
                }
            }
        }
    }

    fn publish_tail(&mut self) {
        if let Some(rm) = self.pbuf_ring {
            unsafe {
                let t = types::BufRingEntry::tail(rm) as *mut u16;
                std::sync::atomic::fence(std::sync::atomic::Ordering::Release);
                std::ptr::write_volatile(t, self.tail);
            }
        }
    }

    fn arm_recv(&mut self, i: usize) -> io::Result<()> {
        let sqe = opcode::RecvMulti::new(types::Fd(self.fds[i]), BGID).build().user_data(RECV | i as u64);
        unsafe { self.ring.submission().push(&sqe).map_err(|_| io::Error::other("sq full"))? };
        Ok(())
    }

    fn reap(&mut self, st: &mut TickStats) {
        let mut rearm = Vec::new();
        let mut returned = false;
        let cqes: Vec<(u64, i32, u32)> = self.ring.completion().map(|c| (c.user_data(), c.result(), c.flags())).collect();
        for (ud, res, flags) in cqes {
            if ud & RECV != 0 {
                if res > 0 {
                    st.bytes_in += res as u64;
                }
                if let Some(bid) = cqueue::buffer_select(flags) {
                    self.give_back(bid);
                    returned = true;
                }
                if !cqueue::more(flags) && res != 0 {
                    rearm.push((ud & !RECV) as usize);
                }
            } else if ud & SEND != 0 {
                self.inflight_sends -= 1;
                self.busy[(ud & !SEND) as usize] = false;
                if res <= 0 {
                    st.short_writes += 1;
                } else {
                    st.bytes_out += res as u64;
                }
            }
        }
        if returned {
            self.publish_tail();
        }
        for i in rearm {
            let _ = self.arm_recv(i);
        }
    }
}

impl Backend for Uring {
    fn name(&self) -> &'static str {
        if self.pbuf_ring.is_some() { "uring" } else { "uring-legacy-pbuf" } // which receive-buffer mode the kernel allowed
    }
    fn tick(&mut self, per_player: usize, size: usize) -> TickStats {
        let mut st = TickStats::default();
        self.reap(&mut st); // receive: whatever the multishot recvs completed since last tick, no syscall
        let len = (per_player * size).min(self.send_cap);
        let ts = now_ns();
        for i in 0..self.fds.len() {
            if self.busy[i] {
                st.short_writes += 1; // previous send has not drained: the player is behind, skip like a full socket
                continue;
            }
            let b = &mut self.send_bufs[i];
            for p in 0..len / size {
                put_frame(&mut b[p * size..], size, ts);
            }
            let sqe = opcode::WriteFixed::new(types::Fd(self.fds[i]), b.as_ptr(), len as u32, i as u16).offset(u64::MAX).build().user_data(SEND | i as u64);
            while unsafe { self.ring.submission().push(&sqe) }.is_err() {
                self.ring.submit().ok();
                st.syscalls += 1;
                self.reap(&mut st);
            }
            self.inflight_sends += 1;
            self.busy[i] = true;
        }
        self.ring.submit().ok(); // one io_uring_enter for every player's send (and any re-armed recvs)
        st.syscalls += 1;
        self.reap(&mut st);
        st
    }
}

impl Drop for Uring {
    fn drop(&mut self) {
        if let Some(rm) = self.pbuf_ring {
            let _ = self.ring.submitter().unregister_buf_ring(BGID);
            unsafe { libc::munmap(rm as *mut _, (self.nbufs as usize * std::mem::size_of::<types::BufRingEntry>()).max(4096)) };
        }
    }
}
