// Sockets, selectors, pipes, name lookup and network interfaces behind `sun.nio.ch` and `java.net` natives
// (`natives_net.blood`). Results are >= 0, or -errno.
//
// Every descriptor is non-blocking: the JDK retries `IOStatus.UNAVAILABLE` after `Net.poll`, so the VM can run
// other Java threads there instead of blocking the one OS thread.
//
// An address crosses as 24 bytes: family (4 or 6), port (big endian), 16 address bytes, scope id (big endian).
#include <errno.h>
#include <fcntl.h>
#include <ifaddrs.h>
#include <net/if.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <unistd.h>
#ifdef __linux__
#include <netpacket/packet.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#endif

static int64_t rc_of(int64_t rc) { return rc < 0 ? -(int64_t)errno : rc; }
#define ADDR_BYTES 24

static int nonblocking(int fd) {
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags < 0 || fcntl(fd, F_SETFL, flags | O_NONBLOCK) < 0 || fcntl(fd, F_SETFD, FD_CLOEXEC) < 0) return -errno;
    return fd;
}

// A write to a closed socket is an error for Java, not a signal.
static void ignore_sigpipe(void) { signal(SIGPIPE, SIG_IGN); }

static int socket_family(int fd) {
    struct sockaddr_storage local;
    socklen_t len = sizeof local;
    return getsockname(fd, (struct sockaddr *)&local, &len) < 0 ? -errno : local.ss_family;
}

static void put_address(const struct sockaddr *sa, uint8_t *out) {
    memset(out, 0, ADDR_BYTES);
    if (sa->sa_family == AF_INET) {
        const struct sockaddr_in *in = (const struct sockaddr_in *)sa;
        out[0] = 4;
        memcpy(out + 1, &in->sin_port, 2);
        memcpy(out + 3, &in->sin_addr, 4);
    } else if (sa->sa_family == AF_INET6) {
        const struct sockaddr_in6 *in = (const struct sockaddr_in6 *)sa;
        out[0] = 6;
        memcpy(out + 1, &in->sin6_port, 2);
        memcpy(out + 3, &in->sin6_addr, 16);
        uint32_t scope = htonl(in->sin6_scope_id);
        memcpy(out + 19, &scope, 4);
    }
}

// The address for a socket of `family`: an IPv4 one is v4-mapped on an IPv6 socket, and its wildcard is `::`.
static socklen_t take_address(const uint8_t *in, int family, struct sockaddr_storage *out) {
    memset(out, 0, sizeof *out);
    if (family == AF_INET) {
        struct sockaddr_in *sa = (struct sockaddr_in *)out;
        if (in[0] != 4) return 0;
        sa->sin_family = AF_INET;
        memcpy(&sa->sin_port, in + 1, 2);
        memcpy(&sa->sin_addr, in + 3, 4);
        return sizeof *sa;
    }
    struct sockaddr_in6 *sa = (struct sockaddr_in6 *)out;
    sa->sin6_family = AF_INET6;
    memcpy(&sa->sin6_port, in + 1, 2);
    if (in[0] == 4) {
        if (in[3] || in[4] || in[5] || in[6]) {
            sa->sin6_addr.s6_addr[10] = 0xff;
            sa->sin6_addr.s6_addr[11] = 0xff;
            memcpy(&sa->sin6_addr.s6_addr[12], in + 3, 4);
        }
    } else {
        memcpy(&sa->sin6_addr, in + 3, 16);
        uint32_t scope;
        memcpy(&scope, in + 19, 4);
        sa->sin6_scope_id = ntohl(scope);
    }
    return sizeof *sa;
}

int64_t jvm_net_ipv6_supported(void) {
    int fd = socket(AF_INET6, SOCK_STREAM, 0);
    if (fd < 0) return 0;
    close(fd);
    return 1;
}

int64_t jvm_net_fd_limit(void) {
    struct rlimit limit;
    if (getrlimit(RLIMIT_NOFILE, &limit) < 0) return -errno;
    return limit.rlim_max > 0x7fffffff ? 0x7fffffff : (int64_t)limit.rlim_max;
}

int64_t jvm_net_socket(int32_t ipv6, int32_t stream, int32_t reuse) {
    ignore_sigpipe();
    int fd = socket(ipv6 ? AF_INET6 : AF_INET, stream ? SOCK_STREAM : SOCK_DGRAM, 0);
    if (fd < 0) return -errno;
    int zero = 0, one = 1;
    if (ipv6 && setsockopt(fd, IPPROTO_IPV6, IPV6_V6ONLY, &zero, sizeof zero) < 0) goto fail;
    if (reuse && setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one) < 0) goto fail;
    if (nonblocking(fd) < 0) goto fail;
    return fd;
fail: {
        int err = errno;
        close(fd);
        return -err;
    }
}

int64_t jvm_net_bind(int32_t fd, const uint8_t *address, size_t len) {
    int family = socket_family(fd);
    if (family < 0) return family;
    struct sockaddr_storage sa;
    socklen_t salen = take_address(address, family, &sa);
    if (len != ADDR_BYTES || !salen) return -EAFNOSUPPORT;
    return rc_of(bind(fd, (struct sockaddr *)&sa, salen));
}

int64_t jvm_net_listen(int32_t fd, int32_t backlog) { return rc_of(listen(fd, backlog)); }

// 0 once connected, -EINPROGRESS while the handshake runs.
int64_t jvm_net_connect(int32_t fd, const uint8_t *address, size_t len) {
    int family = socket_family(fd);
    if (family < 0) return family;
    struct sockaddr_storage sa;
    socklen_t salen = take_address(address, family, &sa);
    if (len != ADDR_BYTES || !salen) return -EAFNOSUPPORT;
    return rc_of(connect(fd, (struct sockaddr *)&sa, salen));
}

int64_t jvm_net_accept(int32_t fd, uint8_t *out, size_t len) {
    if (len != ADDR_BYTES) return -EINVAL;
    ignore_sigpipe();
    struct sockaddr_storage sa;
    socklen_t salen = sizeof sa;
    int accepted = accept(fd, (struct sockaddr *)&sa, &salen);
    if (accepted < 0) return -errno;
    int rc = nonblocking(accepted);
    if (rc < 0) {
        close(accepted);
        return rc;
    }
    put_address((struct sockaddr *)&sa, out);
    return accepted;
}

// `NativeSocketAddress`'s constants, in the order `natives_net.blood` numbers them: its struct lives in native
// memory, which Java fills and reads and `recvfrom`/`sendto` take as it is.
int64_t jvm_net_sockaddr_layout(int32_t which) {
    const int64_t layout[] = {
        AF_INET, AF_INET6, sizeof(struct sockaddr_in), sizeof(struct sockaddr_in6),
        sizeof(((struct sockaddr_storage *)0)->ss_family), offsetof(struct sockaddr_storage, ss_family),
        offsetof(struct sockaddr_in, sin_port), offsetof(struct sockaddr_in, sin_addr),
        offsetof(struct sockaddr_in6, sin6_port), offsetof(struct sockaddr_in6, sin6_addr),
        offsetof(struct sockaddr_in6, sin6_scope_id), offsetof(struct sockaddr_in6, sin6_flowinfo),
    };
    return which >= 0 && which < (int32_t)(sizeof layout / sizeof *layout) ? layout[which] : -EINVAL;
}

// A port-unreachable reply reaches only a connected socket's caller.
int64_t jvm_net_recvfrom(int32_t fd, uint64_t buffer, uint64_t len, uint64_t sender, int32_t connected) {
    for (;;) {
        socklen_t salen = sizeof(struct sockaddr_in6);
        ssize_t n = recvfrom(fd, (void *)(uintptr_t)buffer, len, 0, (struct sockaddr *)(uintptr_t)sender, &salen);
        if (n >= 0 || errno != ECONNREFUSED || connected) return rc_of(n);
    }
}

int64_t jvm_net_sendto(int32_t fd, uint64_t buffer, uint64_t len, uint64_t target, int32_t target_len) {
    return rc_of(sendto(fd, (const void *)(uintptr_t)buffer, len, 0, (const struct sockaddr *)(uintptr_t)target, (socklen_t)target_len));
}

int64_t jvm_net_disconnect(int32_t fd) {
    struct sockaddr none = {.sa_family = AF_UNSPEC};
    return connect(fd, &none, sizeof none) < 0 && errno != EAFNOSUPPORT ? -(int64_t)errno : 0;
}

int64_t jvm_net_shutdown(int32_t fd, int32_t how) {
    int rc = shutdown(fd, how == 0 ? SHUT_RD : how == 1 ? SHUT_WR : SHUT_RDWR);
    return rc < 0 && errno != ENOTCONN ? -(int64_t)errno : 0;
}

// The local (`peer` 0) or remote address.
int64_t jvm_net_name(int32_t fd, int32_t peer, uint8_t *out, size_t len) {
    if (len != ADDR_BYTES) return -EINVAL;
    struct sockaddr_storage sa;
    socklen_t salen = sizeof sa;
    int rc = peer ? getpeername(fd, (struct sockaddr *)&sa, &salen) : getsockname(fd, (struct sockaddr *)&sa, &salen);
    if (rc < 0) return -errno;
    put_address((struct sockaddr *)&sa, out);
    return 0;
}

// `out[0]` receives the option. SO_LINGER is Java's one int: -1 when off.
int64_t jvm_net_get_option(int32_t fd, int32_t level, int32_t opt, int64_t *out, size_t n) {
    if (n != 1) return -EINVAL;
    if (level == SOL_SOCKET && opt == SO_LINGER) {
        struct linger linger;
        socklen_t len = sizeof linger;
        if (getsockopt(fd, level, opt, &linger, &len) < 0) return -errno;
        out[0] = linger.l_onoff ? linger.l_linger : -1;
        return 0;
    }
    int value = 0;
    socklen_t len = sizeof value;
    if (getsockopt(fd, level, opt, &value, &len) < 0) return -errno;
    out[0] = value;
    return 0;
}

int64_t jvm_net_set_option(int32_t fd, int32_t level, int32_t opt, int32_t value) {
    if (level == SOL_SOCKET && opt == SO_LINGER) {
        struct linger linger = {value >= 0, value >= 0 ? value : 0};
        return rc_of(setsockopt(fd, level, opt, &linger, sizeof linger));
    }
    // An IPv4 option also applies to the v4-mapped traffic of an IPv6 socket.
    if (level == IPPROTO_IP && opt == IP_TOS && socket_family(fd) == AF_INET6) {
        if (setsockopt(fd, IPPROTO_IPV6, IPV6_TCLASS, &value, sizeof value) < 0) return -errno;
    }
    return rc_of(setsockopt(fd, level, opt, &value, sizeof value));
}

#define MC_RC(call) rc_of(call)

// Multicast (`sun/nio/ch/Net`). `op`: 0/1 set and get the IPv4 outgoing interface, 2/3 the IPv6 one; 4-7 join, leave,
// block and unblock an IPv4 group (`a` group, `b` interface, `c` source, host order); 8-11 the same for IPv6 (`a`
// interface index, `addrs` the group, then the source if any).
int64_t jvm_net_multicast(int32_t fd, int32_t op, int32_t a, int32_t b, int32_t c, const uint8_t *addrs, size_t n) {
    if (op == 0) {
        struct in_addr at;
        at.s_addr = htonl((uint32_t)a);
        return MC_RC(setsockopt(fd, IPPROTO_IP, IP_MULTICAST_IF, &at, sizeof at));
    }
    if (op == 1) {
        struct in_addr at;
        socklen_t len = sizeof at;
        if (getsockopt(fd, IPPROTO_IP, IP_MULTICAST_IF, (char *)&at, &len) != 0) return -(int64_t)errno;
        return (int32_t)ntohl(at.s_addr);
    }
    if (op == 2) return MC_RC(setsockopt(fd, IPPROTO_IPV6, IPV6_MULTICAST_IF, &a, sizeof a));
    if (op == 3) {
        int index = 0;
        socklen_t len = sizeof index;
        if (getsockopt(fd, IPPROTO_IPV6, IPV6_MULTICAST_IF, (char *)&index, &len) != 0) return -(int64_t)errno;
        return index;
    }
    if (op >= 4 && op <= 7) {
        if (op <= 5 && c == 0) {
            struct ip_mreq member;
            member.imr_multiaddr.s_addr = htonl((uint32_t)a);
            member.imr_interface.s_addr = htonl((uint32_t)b);
            return MC_RC(setsockopt(fd, IPPROTO_IP, op == 4 ? IP_ADD_MEMBERSHIP : IP_DROP_MEMBERSHIP, &member, sizeof member));
        }
        static const int options[4] = {IP_ADD_SOURCE_MEMBERSHIP, IP_DROP_SOURCE_MEMBERSHIP, IP_BLOCK_SOURCE, IP_UNBLOCK_SOURCE};
        struct ip_mreq_source member;
        member.imr_multiaddr.s_addr = htonl((uint32_t)a);
        member.imr_interface.s_addr = htonl((uint32_t)b);
        member.imr_sourceaddr.s_addr = htonl((uint32_t)c);
        return MC_RC(setsockopt(fd, IPPROTO_IP, options[op - 4], &member, sizeof member));
    }
    if (op >= 8 && op <= 11 && (n == 16 || n == 32)) {
        struct sockaddr_in6 group = {0}, source = {0};
        group.sin6_family = source.sin6_family = AF_INET6;
        memcpy(&group.sin6_addr, addrs, 16);
        if (op <= 9 && n == 16) {
            struct group_req member = {0};
            member.gr_interface = (uint32_t)a;
            memcpy(&member.gr_group, &group, sizeof group);
            return MC_RC(setsockopt(fd, IPPROTO_IPV6, op == 8 ? MCAST_JOIN_GROUP : MCAST_LEAVE_GROUP, &member, sizeof member));
        }
        if (n != 32) return -EINVAL;
        memcpy(&source.sin6_addr, addrs + 16, 16);
        static const int options[4] = {MCAST_JOIN_SOURCE_GROUP, MCAST_LEAVE_SOURCE_GROUP, MCAST_BLOCK_SOURCE, MCAST_UNBLOCK_SOURCE};
        struct group_source_req member = {0};
        member.gsr_interface = (uint32_t)a;
        memcpy(&member.gsr_group, &group, sizeof group);
        memcpy(&member.gsr_source, &source, sizeof source);
        return MC_RC(setsockopt(fd, IPPROTO_IPV6, options[op - 8], &member, sizeof member));
    }
    return -EINVAL;
}

// Events of `fd` that are ready within `timeout_ms` (-1: no limit). POLLNVAL reports a closed descriptor.
int64_t jvm_net_poll(int32_t fd, int32_t events, int32_t timeout_ms) {
    struct pollfd p = {fd, (short)events, 0};
    for (;;) {
        int rc = poll(&p, 1, timeout_ms);
        if (rc >= 0) return rc ? p.revents : 0;
        if (errno != EINTR) return -errno;
    }
}

// Sleep until one of the waited descriptors is ready or `timeout_ns` passes (-1: no limit). Each entry is
// `fd << 16 | events`.
int64_t jvm_net_wait(const int64_t *entries, size_t n, int64_t timeout_ns) {
    struct pollfd *p = calloc(n ? n : 1, sizeof *p);
    if (!p) return -ENOMEM;
    for (size_t i = 0; i < n; i++) {
        p[i].fd = (int)(entries[i] >> 16);
        p[i].events = (short)(entries[i] & 0xffff);
    }
    int ms = -1;
    if (timeout_ns >= 0) {
        int64_t round = timeout_ns / 1000000 + (timeout_ns % 1000000 != 0);
        ms = round > 0x7fffffff ? 0x7fffffff : (int)round;
    }
    int rc = poll(p, n, ms);
    int64_t result = rc < 0 && errno != EINTR ? -(int64_t)errno : 0;
    free(p);
    return result;
}

// `read fd << 32 | write fd`.
int64_t jvm_net_pipe(void) {
    int fds[2];
    if (pipe(fds) < 0) return -errno;
    if (nonblocking(fds[0]) < 0 || nonblocking(fds[1]) < 0) return -errno;
    return ((int64_t)fds[0] << 32) | (uint32_t)fds[1];
}

// A half-closed socket to `dup2` over a descriptor being closed, so whoever polls it wakes.
int64_t jvm_net_preclose_fd(void) {
    int sv[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) < 0) return -errno;
    close(sv[1]);
    fcntl(sv[0], F_SETFD, FD_CLOEXEC);
    return sv[0];
}

int64_t jvm_net_dup2(int32_t from, int32_t to) { return rc_of(dup2(from, to)); }

// An epoll instance is a descriptor here; only Windows' emulation is closed differently.
int64_t jvm_net_epoll_close(int32_t epfd) { return rc_of(close(epfd)); }

#ifdef __linux__
int64_t jvm_net_epoll_create(void) { return rc_of(epoll_create1(EPOLL_CLOEXEC)); }

int64_t jvm_net_epoll_ctl(int32_t epfd, int32_t op, int32_t fd, int32_t events) {
    struct epoll_event event;
    memset(&event, 0, sizeof event);
    event.events = (uint32_t)events;
    event.data.fd = fd;
    return rc_of(epoll_ctl(epfd, op, fd, &event));
}

// Ready events, without blocking, into Java's array of `struct epoll_event`.
int64_t jvm_net_epoll_poll(int32_t epfd, uint64_t address, int32_t max) {
    int rc = epoll_wait(epfd, (struct epoll_event *)(uintptr_t)address, max, 0);
    return rc < 0 ? (errno == EINTR ? 0 : -(int64_t)errno) : rc;
}

int64_t jvm_net_epoll_layout(int32_t which) {
    return which == 0 ? (int64_t)sizeof(struct epoll_event)
         : which == 1 ? (int64_t)offsetof(struct epoll_event, events)
                      : (int64_t)offsetof(struct epoll_event, data);
}

int64_t jvm_net_eventfd(void) { return rc_of(eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC)); }
#else
int64_t jvm_net_epoll_create(void) { return -ENOSYS; }
int64_t jvm_net_epoll_ctl(int32_t epfd, int32_t op, int32_t fd, int32_t events) { return -ENOSYS; }
int64_t jvm_net_epoll_poll(int32_t epfd, uint64_t address, int32_t max) { return -ENOSYS; }
int64_t jvm_net_epoll_layout(int32_t which) { return -ENOSYS; }
int64_t jvm_net_eventfd(void) { return -ENOSYS; }
#endif

// The count an eventfd or one wake-up byte of a pipe adds.
int64_t jvm_net_signal(int32_t fd, int32_t eventfd) {
    uint64_t one = 1;
    ssize_t n = write(fd, &one, eventfd ? 8 : 1);
    return n < 0 ? (errno == EAGAIN ? 0 : -(int64_t)errno) : n;
}

int64_t jvm_net_drain(int32_t fd) {
    char buf[128];
    int64_t total = 0;
    for (;;) {
        ssize_t n = read(fd, buf, sizeof buf);
        if (n > 0) total += n;
        if (n < (ssize_t)sizeof buf) return n < 0 && errno != EAGAIN ? -(int64_t)errno : total;
    }
}

// ── Names ────────────────────────────────────────────────────────────────

static void name_of(const uint8_t *p, size_t len, char *out, size_t cap) {
    size_t n = len < cap - 1 ? len : cap - 1;
    memcpy(out, p, n);
    out[n] = 0;
}

int64_t jvm_net_hostname(uint8_t *out, size_t cap) {
    if (gethostname((char *)out, cap) < 0) return -errno;
    return (int64_t)strnlen((char *)out, cap);
}

// The addresses of `host`, ADDR_BYTES each, in the resolver's order. Returns the count, or -1000 - gai error.
int64_t jvm_net_resolve(const uint8_t *host, size_t len, uint8_t *out, size_t cap) {
    char name[1025];
    name_of(host, len, name, sizeof name);
    struct addrinfo hints, *list;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    int err = getaddrinfo(name, NULL, &hints, &list);
    if (err) return -1000 + (err < 0 ? err : -err);
    size_t count = 0;
    for (struct addrinfo *a = list; a && (count + 1) * ADDR_BYTES <= cap; a = a->ai_next) {
        if (a->ai_family != AF_INET && a->ai_family != AF_INET6) continue;
        put_address(a->ai_addr, out + count * ADDR_BYTES);
        count++;
    }
    freeaddrinfo(list);
    return (int64_t)count;
}

int64_t jvm_net_reverse(const uint8_t *address, size_t len, uint8_t *out, size_t cap) {
    struct sockaddr_storage sa;
    if (len != ADDR_BYTES) return -EINVAL;
    socklen_t salen = take_address(address, address[0] == 4 ? AF_INET : AF_INET6, &sa);
    if (getnameinfo((struct sockaddr *)&sa, salen, (char *)out, cap, NULL, 0, NI_NAMEREQD)) return -ENOENT;
    return (int64_t)strnlen((char *)out, cap);
}

// ── Interfaces ───────────────────────────────────────────────────────────

static int64_t interface_ioctl(const char *name, unsigned long request, struct ifreq *req) {
    int fd = socket(AF_INET, SOCK_DGRAM, 0);
    if (fd < 0) return -errno;
    memset(req, 0, sizeof *req);
    snprintf(req->ifr_name, sizeof req->ifr_name, "%s", name);
    int64_t rc = rc_of(ioctl(fd, request, req));
    close(fd);
    return rc;
}

// One line per interface and per address:
//   `I <index> <name>` then `A <index> <family> <prefix> <32 hex address> <scope> <32 hex broadcast or ->`.
int64_t jvm_net_interfaces(uint8_t *out, size_t cap) {
    struct ifaddrs *list;
    if (getifaddrs(&list) < 0) return -errno;
    size_t used = 0;
    struct if_nameindex *names = if_nameindex();
    for (struct if_nameindex *n = names; n && n->if_index; n++) {
        int w = snprintf((char *)out + used, cap - used, "I %u %s\n", n->if_index, n->if_name);
        if (w < 0 || used + (size_t)w >= cap) goto full;
        used += (size_t)w;
    }
    for (struct ifaddrs *a = list; a; a = a->ifa_next) {
        if (!a->ifa_addr || (a->ifa_addr->sa_family != AF_INET && a->ifa_addr->sa_family != AF_INET6)) continue;
        uint8_t address[ADDR_BYTES], mask[ADDR_BYTES], broadcast[ADDR_BYTES];
        put_address(a->ifa_addr, address);
        memset(mask, 0, sizeof mask);
        if (a->ifa_netmask) put_address(a->ifa_netmask, mask);
        int bytes = address[0] == 4 ? 4 : 16, prefix = 0;
        for (int i = 0; i < bytes; i++) prefix += __builtin_popcount(mask[3 + i]);
        int has_broadcast = address[0] == 4 && (a->ifa_flags & IFF_BROADCAST) && a->ifa_broadaddr;
        if (has_broadcast) put_address(a->ifa_broadaddr, broadcast);
        char hex[33], cast[33] = "-";
        uint32_t scope;
        memcpy(&scope, address + 19, 4);
        for (int i = 0; i < 16; i++) snprintf(hex + i * 2, 3, "%02x", address[3 + i]);
        if (has_broadcast)
            for (int i = 0; i < 16; i++) snprintf(cast + i * 2, 3, "%02x", broadcast[3 + i]);
        // An alias such as `eth0:1` is listed under its interface.
        char base[IF_NAMESIZE];
        snprintf(base, sizeof base, "%s", a->ifa_name);
        base[strcspn(base, ":")] = 0;
        int w = snprintf((char *)out + used, cap - used, "A %u %d %d %s %u %s\n", if_nametoindex(base),
                         address[0], prefix, hex, ntohl(scope), cast);
        if (w < 0 || used + (size_t)w >= cap) goto full;
        used += (size_t)w;
    }
    if_freenameindex(names);
    freeifaddrs(list);
    return (int64_t)used;
full:
    if_freenameindex(names);
    freeifaddrs(list);
    return -ENOBUFS;
}

// The interface's `IFF_*` flags.
int64_t jvm_net_interface_flags(const uint8_t *name, size_t len) {
    char n[IF_NAMESIZE];
    struct ifreq req;
    name_of(name, len, n, sizeof n);
    int64_t rc = interface_ioctl(n, SIOCGIFFLAGS, &req);
    return rc < 0 ? rc : (int64_t)(uint16_t)req.ifr_flags;
}

int64_t jvm_net_interface_mtu(const uint8_t *name, size_t len) {
    char n[IF_NAMESIZE];
    struct ifreq req;
    name_of(name, len, n, sizeof n);
    int64_t rc = interface_ioctl(n, SIOCGIFMTU, &req);
    return rc < 0 ? rc : req.ifr_mtu;
}

// Returns the address length, 0 when the interface has none.
int64_t jvm_net_interface_mac(const uint8_t *name, size_t len, uint8_t *out, size_t cap) {
#ifdef __linux__
    char n[IF_NAMESIZE];
    struct ifreq req;
    name_of(name, len, n, sizeof n);
    int64_t rc = interface_ioctl(n, SIOCGIFHWADDR, &req);
    if (rc < 0) return rc;
    if (cap < 6) return -EINVAL;
    memcpy(out, req.ifr_hwaddr.sa_data, 6);
    for (int i = 0; i < 6; i++)
        if (out[i]) return 6;
    return 0;
#else
    return -ENOSYS;
#endif
}
