// Windows side of `net_bridge.c` on Winsock, speaking the same Linux ABI: poll bits, socket option numbers and
// `-errno` values. A socket's descriptor is `JVM_WIN_SOCKET_BASE` plus its slot, so it never collides with a
// file descriptor. As on macOS there is no epoll or eventfd.
#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include <mstcpip.h>
#include <windows.h>
#include <iphlpapi.h>
#include <io.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>

#pragma comment(lib, "iphlpapi")

#define JVM_WIN_SOCKET_BASE 0x40000000
#define JVM_WIN_PRECLOSE (JVM_WIN_SOCKET_BASE - 1)
#define JVM_WIN_SOCKETS 4096
#define ADDR_BYTES 24

enum {
    L_EIO = 5, L_EBADF = 9, L_EAGAIN = 11, L_ENOMEM = 12, L_EACCES = 13, L_EINVAL = 22, L_EMFILE = 24,
    L_ENOENT = 2, L_EPIPE = 32, L_ENOSYS = 38, L_ENOPROTOOPT = 92, L_EADDRINUSE = 98, L_EADDRNOTAVAIL = 99,
    L_ENETUNREACH = 101, L_ECONNABORTED = 103, L_ECONNRESET = 104, L_ENOBUFS = 105, L_EISCONN = 106,
    L_ENOTCONN = 107, L_ETIMEDOUT = 110, L_ECONNREFUSED = 111, L_EHOSTUNREACH = 113, L_EALREADY = 114,
    L_EINPROGRESS = 115, L_EAFNOSUPPORT = 97,
};

static SOCKET sockets[JVM_WIN_SOCKETS];
static uint8_t used[JVM_WIN_SOCKETS];

static void start(void) {
    static int started;
    WSADATA data;
    if (!started && WSAStartup(MAKEWORD(2, 2), &data) == 0) started = 1;
}

static int64_t wsa_error(int error) {
    switch (error) {
        case WSAEWOULDBLOCK: return -L_EAGAIN;
        case WSAEINPROGRESS: return -L_EINPROGRESS;
        case WSAEALREADY: return -L_EALREADY;
        case WSAENOTSOCK: case WSAEBADF: return -L_EBADF;
        case WSAEACCES: return -L_EACCES;
        case WSAEINVAL: case WSAEFAULT: return -L_EINVAL;
        case WSAEMFILE: return -L_EMFILE;
        case WSAENOPROTOOPT: return -L_ENOPROTOOPT;
        case WSAEADDRINUSE: return -L_EADDRINUSE;
        case WSAEADDRNOTAVAIL: return -L_EADDRNOTAVAIL;
        case WSAEAFNOSUPPORT: return -L_EAFNOSUPPORT;
        case WSAENETUNREACH: return -L_ENETUNREACH;
        case WSAECONNABORTED: return -L_ECONNABORTED;
        case WSAECONNRESET: return -L_ECONNRESET;
        case WSAENOBUFS: return -L_ENOBUFS;
        case WSAEISCONN: return -L_EISCONN;
        case WSAENOTCONN: return -L_ENOTCONN;
        case WSAESHUTDOWN: return -L_EPIPE;
        case WSAETIMEDOUT: return -L_ETIMEDOUT;
        case WSAECONNREFUSED: return -L_ECONNREFUSED;
        case WSAEHOSTUNREACH: return -L_EHOSTUNREACH;
        default: return -L_EIO;
    }
}

static int64_t last_wsa(void) { return wsa_error(WSAGetLastError()); }
static int64_t rc_of(int rc) { return rc == SOCKET_ERROR ? last_wsa() : rc; }

static SOCKET socket_of(int32_t fd) {
    int32_t slot = fd - JVM_WIN_SOCKET_BASE;
    return slot >= 0 && slot < JVM_WIN_SOCKETS && used[slot] ? sockets[slot] : INVALID_SOCKET;
}

// Takes ownership of `s`: non-blocking and in the table, or closed.
static int64_t adopt(SOCKET s) {
    u_long on = 1;
    if (ioctlsocket(s, FIONBIO, &on) == SOCKET_ERROR) {
        int64_t rc = last_wsa();
        closesocket(s);
        return rc;
    }
    SetHandleInformation((HANDLE)s, HANDLE_FLAG_INHERIT, 0);
    for (int slot = 0; slot < JVM_WIN_SOCKETS; slot++) {
        if (!used[slot]) {
            used[slot] = 1;
            sockets[slot] = s;
            return JVM_WIN_SOCKET_BASE + slot;
        }
    }
    closesocket(s);
    return -L_EMFILE;
}

int64_t jvm_win_socket_close(int32_t fd) {
    SOCKET s = socket_of(fd);
    if (s == INVALID_SOCKET) return -L_EBADF;
    used[fd - JVM_WIN_SOCKET_BASE] = 0;
    return rc_of(closesocket(s));
}

int64_t jvm_win_socket_read(int32_t fd, uint8_t *buf, size_t len) {
    return rc_of(recv(socket_of(fd), (char *)buf, len > 0x7fffffff ? 0x7fffffff : (int)len, 0));
}

int64_t jvm_win_socket_write(int32_t fd, const uint8_t *buf, size_t len) {
    return rc_of(send(socket_of(fd), (const char *)buf, len > 0x7fffffff ? 0x7fffffff : (int)len, 0));
}

int64_t jvm_win_socket_available(int32_t fd) {
    u_long n = 0;
    return ioctlsocket(socket_of(fd), FIONREAD, &n) == SOCKET_ERROR ? last_wsa() : (int64_t)n;
}

static int socket_family(SOCKET s) {
    WSAPROTOCOL_INFOW info;
    int len = sizeof info;
    if (getsockopt(s, SOL_SOCKET, SO_PROTOCOL_INFOW, (char *)&info, &len) == SOCKET_ERROR) return (int)last_wsa();
    return info.iAddressFamily;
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
static int take_address(const uint8_t *in, int family, struct sockaddr_storage *out) {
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
    start();
    SOCKET s = socket(AF_INET6, SOCK_STREAM, 0);
    if (s == INVALID_SOCKET) return 0;
    closesocket(s);
    return 1;
}

int64_t jvm_net_fd_limit(void) { return JVM_WIN_SOCKETS; }

// `reuse` needs nothing: Linux SO_REUSEADDR allows rebinding a port in TIME_WAIT, which Windows does by
// default, while Windows SO_REUSEADDR would let another process take a port that is in use.
int64_t jvm_net_socket(int32_t ipv6, int32_t stream, int32_t reuse) {
    (void)reuse;
    start();
    SOCKET s = socket(ipv6 ? AF_INET6 : AF_INET, stream ? SOCK_STREAM : SOCK_DGRAM, 0);
    if (s == INVALID_SOCKET) return last_wsa();
    DWORD zero = 0;
    if (ipv6 && setsockopt(s, IPPROTO_IPV6, IPV6_V6ONLY, (const char *)&zero, sizeof zero) == SOCKET_ERROR) {
        int64_t rc = last_wsa();
        closesocket(s);
        return rc;
    }
    return adopt(s);
}

int64_t jvm_net_bind(int32_t fd, const uint8_t *address, size_t len) {
    SOCKET s = socket_of(fd);
    int family = socket_family(s);
    if (family < 0) return family;
    struct sockaddr_storage sa;
    int salen = take_address(address, family, &sa);
    if (len != ADDR_BYTES || !salen) return -L_EAFNOSUPPORT;
    return rc_of(bind(s, (struct sockaddr *)&sa, salen));
}

int64_t jvm_net_listen(int32_t fd, int32_t backlog) { return rc_of(listen(socket_of(fd), backlog)); }

// 0 once connected, -EINPROGRESS while the handshake runs.
int64_t jvm_net_connect(int32_t fd, const uint8_t *address, size_t len) {
    SOCKET s = socket_of(fd);
    int family = socket_family(s);
    if (family < 0) return family;
    struct sockaddr_storage sa;
    int salen = take_address(address, family, &sa);
    if (len != ADDR_BYTES || !salen) return -L_EAFNOSUPPORT;
    if (connect(s, (struct sockaddr *)&sa, salen) != SOCKET_ERROR) return 0;
    int error = WSAGetLastError();
    return error == WSAEWOULDBLOCK ? -L_EINPROGRESS : wsa_error(error);
}

int64_t jvm_net_accept(int32_t fd, uint8_t *out, size_t len) {
    if (len != ADDR_BYTES) return -L_EINVAL;
    struct sockaddr_storage sa;
    int salen = sizeof sa;
    SOCKET accepted = accept(socket_of(fd), (struct sockaddr *)&sa, &salen);
    if (accepted == INVALID_SOCKET) return last_wsa();
    put_address((struct sockaddr *)&sa, out);
    return adopt(accepted);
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
    return which >= 0 && which < (int32_t)(sizeof layout / sizeof *layout) ? layout[which] : -L_EINVAL;
}

int64_t jvm_net_recvfrom(int32_t fd, uint64_t buffer, uint64_t len, uint64_t sender, int32_t connected) {
    for (;;) {
        int salen = sizeof(struct sockaddr_in6);
        int n = recvfrom(socket_of(fd), (char *)(uintptr_t)buffer, len > INT32_MAX ? INT32_MAX : (int)len, 0,
                         (struct sockaddr *)(uintptr_t)sender, &salen);
        if (n != SOCKET_ERROR) return n;
        if (WSAGetLastError() != WSAECONNRESET || connected) return last_wsa();
    }
}

int64_t jvm_net_sendto(int32_t fd, uint64_t buffer, uint64_t len, uint64_t target, int32_t target_len) {
    return rc_of(sendto(socket_of(fd), (const char *)(uintptr_t)buffer, len > INT32_MAX ? INT32_MAX : (int)len, 0,
                        (const struct sockaddr *)(uintptr_t)target, target_len));
}

int64_t jvm_net_disconnect(int32_t fd) {
    // Winsock takes the socket's own family with an all-zero address to mean "no peer"; `AF_UNSPEC` is invalid.
    struct sockaddr_storage none;
    memset(&none, 0, sizeof none);
    int salen = sizeof none;
    if (getsockname(socket_of(fd), (struct sockaddr *)&none, &salen) == SOCKET_ERROR) return last_wsa();
    ADDRESS_FAMILY family = none.ss_family;
    memset(&none, 0, sizeof none);
    none.ss_family = family;
    return rc_of(connect(socket_of(fd), (struct sockaddr *)&none, salen));
}

int64_t jvm_net_shutdown(int32_t fd, int32_t how) {
    if (shutdown(socket_of(fd), how == 0 ? SD_RECEIVE : how == 1 ? SD_SEND : SD_BOTH) != SOCKET_ERROR) return 0;
    int error = WSAGetLastError();
    return error == WSAENOTCONN ? 0 : wsa_error(error);
}

// The local (`peer` 0) or remote address.
int64_t jvm_net_name(int32_t fd, int32_t peer, uint8_t *out, size_t len) {
    if (len != ADDR_BYTES) return -L_EINVAL;
    struct sockaddr_storage sa;
    memset(&sa, 0, sizeof sa);
    int salen = sizeof sa;
    SOCKET s = socket_of(fd);
    int rc = peer ? getpeername(s, (struct sockaddr *)&sa, &salen) : getsockname(s, (struct sockaddr *)&sa, &salen);
    if (rc == SOCKET_ERROR) return last_wsa();
    put_address((struct sockaddr *)&sa, out);
    return 0;
}

// A Java (level, option) pair as Winsock's: a Linux JDK passes Linux's numbers, the Windows JDK its own (its
// `SOL_SOCKET` is 0xffff, and its IP, TCP and IPv6 numbers clash with none of Linux's here). 0 when there is none.
static int option_of(int32_t level, int32_t opt, int *to_level, int *to_opt) {
    static const int map[][4] = {
        {1, 4, SOL_SOCKET, SO_ERROR}, {1, 6, SOL_SOCKET, SO_BROADCAST}, {1, 7, SOL_SOCKET, SO_SNDBUF},
        {1, 8, SOL_SOCKET, SO_RCVBUF}, {1, 9, SOL_SOCKET, SO_KEEPALIVE}, {1, 10, SOL_SOCKET, SO_OOBINLINE},
        {1, 13, SOL_SOCKET, SO_LINGER}, {0, 1, IPPROTO_IP, IP_TOS}, {0, 32, IPPROTO_IP, IP_MULTICAST_IF},
        {0, 33, IPPROTO_IP, IP_MULTICAST_TTL}, {0, 34, IPPROTO_IP, IP_MULTICAST_LOOP},
        {6, 1, IPPROTO_TCP, TCP_NODELAY}, {6, 4, IPPROTO_TCP, TCP_KEEPIDLE}, {6, 5, IPPROTO_TCP, TCP_KEEPINTVL},
        {6, 6, IPPROTO_TCP, TCP_KEEPCNT}, {41, 17, IPPROTO_IPV6, IPV6_MULTICAST_IF},
        {41, 18, IPPROTO_IPV6, IPV6_MULTICAST_HOPS}, {41, 19, IPPROTO_IPV6, IPV6_MULTICAST_LOOP},
        {41, 26, IPPROTO_IPV6, IPV6_V6ONLY},
        {0xffff, 0x80, SOL_SOCKET, SO_LINGER}, {0xffff, 8, SOL_SOCKET, SO_KEEPALIVE},
        {0xffff, 0x1001, SOL_SOCKET, SO_SNDBUF}, {0xffff, 0x1002, SOL_SOCKET, SO_RCVBUF},
        {0xffff, 0x20, SOL_SOCKET, SO_BROADCAST}, {0xffff, 0x100, SOL_SOCKET, SO_OOBINLINE},
        {0xffff, 0x1007, SOL_SOCKET, SO_ERROR}, {0, 3, IPPROTO_IP, IP_TOS}, {0, 9, IPPROTO_IP, IP_MULTICAST_IF},
        {0, 10, IPPROTO_IP, IP_MULTICAST_TTL}, {0, 11, IPPROTO_IP, IP_MULTICAST_LOOP},
        {6, 16, IPPROTO_TCP, TCP_KEEPCNT}, {6, 17, IPPROTO_TCP, TCP_KEEPINTVL},
        {41, 9, IPPROTO_IPV6, IPV6_MULTICAST_IF}, {41, 10, IPPROTO_IPV6, IPV6_MULTICAST_HOPS},
        {41, 11, IPPROTO_IPV6, IPV6_MULTICAST_LOOP}, {41, 27, IPPROTO_IPV6, IPV6_V6ONLY},
    };
    for (size_t i = 0; i < sizeof map / sizeof map[0]; i++) {
        if (map[i][0] == level && map[i][1] == opt) {
            *to_level = map[i][2];
            *to_opt = map[i][3];
            return 1;
        }
    }
    return 0;
}

// `out[0]` receives the option. SO_LINGER is Java's one int: -1 when off.
int64_t jvm_net_get_option(int32_t fd, int32_t level, int32_t opt, int64_t *out, size_t n) {
    if (n != 1) return -L_EINVAL;
    int to_level, to_opt;
    if ((level == 1 && opt == 2) || (level == 0xffff && opt == 4)) {
        out[0] = 1;
        return 0;
    }
    if (!option_of(level, opt, &to_level, &to_opt)) return -L_ENOPROTOOPT;
    if (to_level == SOL_SOCKET && to_opt == SO_LINGER) {
        struct linger linger;
        int len = sizeof linger;
        if (getsockopt(socket_of(fd), to_level, to_opt, (char *)&linger, &len) == SOCKET_ERROR) return last_wsa();
        out[0] = linger.l_onoff ? linger.l_linger : -1;
        return 0;
    }
    int value = 0, len = sizeof value;
    if (getsockopt(socket_of(fd), to_level, to_opt, (char *)&value, &len) == SOCKET_ERROR) return last_wsa();
    // A pending connect's error is a Winsock code; the caller reads Linux's.
    if (to_opt == SO_ERROR && to_level == SOL_SOCKET && value) value = (int)-wsa_error(value);
    out[0] = value;
    return 0;
}

int64_t jvm_net_set_option(int32_t fd, int32_t level, int32_t opt, int32_t value) {
    int to_level, to_opt;
    // SO_REUSEADDR: see `jvm_net_socket`.
    if ((level == 1 && opt == 2) || (level == 0xffff && opt == 4)) return 0;
    if (!option_of(level, opt, &to_level, &to_opt)) return -L_ENOPROTOOPT;
    if (to_level == SOL_SOCKET && to_opt == SO_LINGER) {
        struct linger linger = {(u_short)(value >= 0), (u_short)(value >= 0 ? value : 0)};
        return rc_of(setsockopt(socket_of(fd), to_level, to_opt, (const char *)&linger, sizeof linger));
    }
    return rc_of(setsockopt(socket_of(fd), to_level, to_opt, (const char *)&value, sizeof value));
}

#define MC_RC(call) rc_of(call)

// Multicast (`sun/nio/ch/Net`). `op`: 0/1 set and get the IPv4 outgoing interface, 2/3 the IPv6 one; 4-7 join, leave,
// block and unblock an IPv4 group (`a` group, `b` interface, `c` source, host order); 8-11 the same for IPv6 (`a`
// interface index, `addrs` the group, then the source if any).
int64_t jvm_net_multicast(int32_t fd, int32_t op, int32_t a, int32_t b, int32_t c, const uint8_t *addrs, size_t n) {
    if (op == 0) {
        struct in_addr at;
        at.s_addr = htonl((uint32_t)a);
        return MC_RC(setsockopt(socket_of(fd), IPPROTO_IP, IP_MULTICAST_IF, (const char *)&at, sizeof at));
    }
    if (op == 1) {
        struct in_addr at;
        socklen_t len = sizeof at;
        if (getsockopt(socket_of(fd), IPPROTO_IP, IP_MULTICAST_IF, (char *)&at, &len) != 0) return last_wsa();
        return (int32_t)ntohl(at.s_addr);
    }
    if (op == 2) return MC_RC(setsockopt(socket_of(fd), IPPROTO_IPV6, IPV6_MULTICAST_IF, (const char *)&a, sizeof a));
    if (op == 3) {
        int index = 0;
        socklen_t len = sizeof index;
        if (getsockopt(socket_of(fd), IPPROTO_IPV6, IPV6_MULTICAST_IF, (char *)&index, &len) != 0) return last_wsa();
        return index;
    }
    if (op >= 4 && op <= 7) {
        if (op <= 5 && c == 0) {
            struct ip_mreq member;
            member.imr_multiaddr.s_addr = htonl((uint32_t)a);
            member.imr_interface.s_addr = htonl((uint32_t)b);
            return MC_RC(setsockopt(socket_of(fd), IPPROTO_IP, op == 4 ? IP_ADD_MEMBERSHIP : IP_DROP_MEMBERSHIP, (const char *)&member, sizeof member));
        }
        static const int options[4] = {IP_ADD_SOURCE_MEMBERSHIP, IP_DROP_SOURCE_MEMBERSHIP, IP_BLOCK_SOURCE, IP_UNBLOCK_SOURCE};
        struct ip_mreq_source member;
        member.imr_multiaddr.s_addr = htonl((uint32_t)a);
        member.imr_interface.s_addr = htonl((uint32_t)b);
        member.imr_sourceaddr.s_addr = htonl((uint32_t)c);
        return MC_RC(setsockopt(socket_of(fd), IPPROTO_IP, options[op - 4], (const char *)&member, sizeof member));
    }
    if (op >= 8 && op <= 11 && (n == 16 || n == 32)) {
        struct sockaddr_in6 group = {0}, source = {0};
        group.sin6_family = source.sin6_family = AF_INET6;
        memcpy(&group.sin6_addr, addrs, 16);
        if (op <= 9 && n == 16) {
            struct group_req member = {0};
            member.gr_interface = (uint32_t)a;
            memcpy(&member.gr_group, &group, sizeof group);
            return MC_RC(setsockopt(socket_of(fd), IPPROTO_IPV6, op == 8 ? MCAST_JOIN_GROUP : MCAST_LEAVE_GROUP, (const char *)&member, sizeof member));
        }
        if (n != 32) return -L_EINVAL;
        memcpy(&source.sin6_addr, addrs + 16, 16);
        static const int options[4] = {MCAST_JOIN_SOURCE_GROUP, MCAST_LEAVE_SOURCE_GROUP, MCAST_BLOCK_SOURCE, MCAST_UNBLOCK_SOURCE};
        struct group_source_req member = {0};
        member.gsr_interface = (uint32_t)a;
        memcpy(&member.gsr_group, &group, sizeof group);
        memcpy(&member.gsr_source, &source, sizeof source);
        return MC_RC(setsockopt(socket_of(fd), IPPROTO_IPV6, options[op - 8], (const char *)&member, sizeof member));
    }
    return -L_EINVAL;
}

// Linux poll bits: IN 1, OUT 4, ERR 8, HUP 16, NVAL 32.
static short poll_in(int32_t events) {
    return (short)((events & 1 ? POLLRDNORM : 0) | (events & 4 ? POLLWRNORM : 0));
}

static int32_t poll_out(short revents) {
    return (revents & POLLRDNORM ? 1 : 0) | (revents & POLLWRNORM ? 4 : 0) | (revents & POLLERR ? 8 : 0)
         | (revents & POLLHUP ? 16 : 0) | (revents & POLLNVAL ? 32 : 0);
}

// Winsock has no epoll: an instance is the list of sockets it watches, waited on with `WSAPoll`. Its descriptor is
// above every socket's and is readable while any of them has an event, as Linux's is.
#define JVM_WIN_EPOLL_BASE (JVM_WIN_SOCKET_BASE + 0x10000000)
#define JVM_WIN_EPOLLS 256
#define EPOLL_EVENT_BYTES 16
typedef struct { int used; size_t n, cap; int32_t *fd; short *want; } Epoll;
static Epoll epolls[JVM_WIN_EPOLLS];
int64_t jvm_net_wait(const int64_t *entries, size_t n, int64_t timeout_ns);

static Epoll *epoll_of(int64_t fd) {
    int64_t at = fd - JVM_WIN_EPOLL_BASE;
    return at >= 0 && at < JVM_WIN_EPOLLS && epolls[at].used ? &epolls[at] : NULL;
}

// `e`'s live sockets, ready or not, appended to `p` with their descriptors in `fds`.
static ULONG watch(const Epoll *e, WSAPOLLFD *p, int32_t *fds) {
    ULONG n = 0;
    for (size_t i = 0; i < e->n; i++) {
        SOCKET s = socket_of(e->fd[i]);
        if (s == INVALID_SOCKET) continue;
        p[n].fd = s;
        p[n].events = e->want[i];
        p[n].revents = 0;
        if (fds) fds[n] = e->fd[i];
        n++;
    }
    return n;
}

// Up to `max` ready events of `e` as `{uint32 events; uint32 pad; uint64 data}` at `out` (NULL: just count them).
static int64_t epoll_ready(const Epoll *e, uint8_t *out, int32_t max) {
    if (!e->n) return 0;
    WSAPOLLFD *p = malloc(e->n * sizeof *p);
    int32_t *fds = malloc(e->n * sizeof *fds);
    int64_t found = p && fds ? 0 : -L_ENOMEM;
    ULONG n = found ? 0 : watch(e, p, fds);
    if (n && WSAPoll(p, n, 0) == SOCKET_ERROR) found = last_wsa();
    for (ULONG i = 0; found >= 0 && i < n && found < max; i++) {
        uint32_t events = (uint32_t)poll_out(p[i].revents);
        if (!events) continue;
        if (out) {
            uint64_t data = (uint32_t)fds[i];
            memcpy(out + found * EPOLL_EVENT_BYTES, &events, 4);
            memcpy(out + found * EPOLL_EVENT_BYTES + 8, &data, 8);
        }
        found++;
    }
    free(p);
    free(fds);
    return found;
}

int64_t jvm_net_epoll_create(void) {
    start();
    for (int i = 0; i < JVM_WIN_EPOLLS; i++) {
        if (epolls[i].used) continue;
        epolls[i].used = 1;
        epolls[i].n = 0;
        return JVM_WIN_EPOLL_BASE + i;
    }
    return -L_EMFILE;
}

int64_t jvm_net_epoll_close(int32_t epfd) {
    Epoll *e = epoll_of(epfd);
    if (!e) return -L_EBADF;
    free(e->fd);
    free(e->want);
    memset(e, 0, sizeof *e);
    return 0;
}

// `op`: 1 add, 2 modify, 3 delete.
int64_t jvm_net_epoll_ctl(int32_t epfd, int32_t op, int32_t fd, int32_t events) {
    Epoll *e = epoll_of(epfd);
    if (!e) return -L_EBADF;
    size_t at = 0;
    while (at < e->n && e->fd[at] != fd) at++;
    if (op == 3) {
        if (at == e->n) return -L_ENOENT;
        e->n--;
        e->fd[at] = e->fd[e->n];
        e->want[at] = e->want[e->n];
        return 0;
    }
    if (op == 2 && at == e->n) return -L_ENOENT;
    if (at == e->n) {
        if (e->n == e->cap) {
            size_t cap = e->cap ? e->cap * 2 : 8;
            int32_t *fds = realloc(e->fd, cap * sizeof *fds);
            short *want = fds ? realloc(e->want, cap * sizeof *want) : NULL;
            if (fds) e->fd = fds;
            if (!want) return -L_ENOMEM;
            e->want = want;
            e->cap = cap;
        }
        e->fd[e->n++] = fd;
    }
    e->want[at] = poll_in(events);
    return 0;
}

int64_t jvm_net_epoll_poll(int32_t epfd, uint64_t address, int32_t max) {
    Epoll *e = epoll_of(epfd);
    return e ? epoll_ready(e, (uint8_t *)(uintptr_t)address, max) : -L_EBADF;
}

// Size of an event, then the offsets of its `events` and `data`.
int64_t jvm_net_epoll_layout(int32_t which) { return which == 0 ? EPOLL_EVENT_BYTES : which == 1 ? 0 : 8; }

// Events of `fd` that are ready within `timeout_ms` (-1: no limit). A file is always ready.
int64_t jvm_net_poll(int32_t fd, int32_t events, int32_t timeout_ms) {
    if (fd < JVM_WIN_SOCKET_BASE) return events & 5;
    Epoll *e = epoll_of(fd);
    if (e) {
        int64_t n = epoll_ready(e, NULL, 1);
        if (n == 0 && timeout_ms != 0) {
            int64_t entry = (int64_t)fd << 16 | events;
            int64_t rc = jvm_net_wait(&entry, 1, timeout_ms < 0 ? -1 : (int64_t)timeout_ms * 1000000);
            if (rc < 0) return rc;
            n = epoll_ready(e, NULL, 1);
        }
        return n < 0 ? n : n ? (events & 1) : 0;
    }
    SOCKET s = socket_of(fd);
    if (s == INVALID_SOCKET) return 32;
    WSAPOLLFD p = {s, poll_in(events), 0};
    int rc = WSAPoll(&p, 1, timeout_ms);
    if (rc == SOCKET_ERROR) return last_wsa();
    return rc ? poll_out(p.revents) : 0;
}

// Sleep until one of the waited descriptors is ready or `timeout_ns` passes (-1: no limit). Each entry is
// `fd << 16 | events`.
int64_t jvm_net_wait(const int64_t *entries, size_t n, int64_t timeout_ns) {
    int ms = -1;
    if (timeout_ns >= 0) {
        int64_t round = timeout_ns / 1000000 + (timeout_ns % 1000000 != 0);
        ms = round > 0x7fffffff ? 0x7fffffff : (int)round;
    }
    size_t most = n ? n : 1;
    for (size_t i = 0; i < n; i++) {
        Epoll *e = epoll_of(entries[i] >> 16);
        if (e) most += e->n;
    }
    WSAPOLLFD *p = calloc(most, sizeof *p);
    if (!p) return -L_ENOMEM;
    ULONG count = 0;
    for (size_t i = 0; i < n; i++) {
        int32_t fd = (int32_t)(entries[i] >> 16);
        if (fd < JVM_WIN_SOCKET_BASE) {
            free(p);
            return 0;
        }
        Epoll *e = epoll_of(fd);
        if (e) {
            count += watch(e, p + count, NULL);
            continue;
        }
        p[count].fd = socket_of(fd);
        p[count].events = poll_in((int32_t)(entries[i] & 0xffff));
        count++;
    }
    int64_t result = 0;
    if (count == 0) Sleep(ms < 0 ? INFINITE : (DWORD)ms);
    else if (WSAPoll(p, count, ms) == SOCKET_ERROR) result = last_wsa();
    free(p);
    return result;
}

// A connected pair over loopback: Winsock can only wait on sockets. `read fd << 32 | write fd`.
int64_t jvm_net_pipe(void) {
    start();
    struct sockaddr_in at;
    memset(&at, 0, sizeof at);
    at.sin_family = AF_INET;
    at.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int len = sizeof at;
    SOCKET listener = socket(AF_INET, SOCK_STREAM, 0), writer = INVALID_SOCKET, reader = INVALID_SOCKET;
    struct sockaddr_in from, peer;
    int from_len = sizeof from, peer_len = sizeof peer;
    if (listener == INVALID_SOCKET || bind(listener, (struct sockaddr *)&at, sizeof at) == SOCKET_ERROR ||
        getsockname(listener, (struct sockaddr *)&at, &len) == SOCKET_ERROR || listen(listener, 1) == SOCKET_ERROR)
        goto fail;
    writer = socket(AF_INET, SOCK_STREAM, 0);
    if (writer == INVALID_SOCKET || connect(writer, (struct sockaddr *)&at, sizeof at) == SOCKET_ERROR) goto fail;
    reader = accept(listener, (struct sockaddr *)&peer, &peer_len);
    // Another local process could have connected first.
    if (reader == INVALID_SOCKET || getsockname(writer, (struct sockaddr *)&from, &from_len) == SOCKET_ERROR ||
        from.sin_port != peer.sin_port)
        goto fail;
    closesocket(listener);
    int64_t r = adopt(reader), w = adopt(writer);
    if (r < 0 || w < 0) return r < 0 ? r : w;
    return (r << 32) | (uint32_t)w;
fail: {
        int64_t rc = last_wsa();
        if (listener != INVALID_SOCKET) closesocket(listener);
        if (writer != INVALID_SOCKET) closesocket(writer);
        if (reader != INVALID_SOCKET) closesocket(reader);
        return rc;
    }
}

// Linux `dup2`s a half-closed socket over a descriptor being closed so whoever polls it wakes. Here the
// descriptor is shut down instead.
int64_t jvm_net_preclose_fd(void) { return JVM_WIN_PRECLOSE; }

int64_t jvm_net_dup2(int32_t from, int32_t to) {
    if (from == JVM_WIN_PRECLOSE) {
        if (to >= JVM_WIN_SOCKET_BASE) shutdown(socket_of(to), SD_BOTH);
        return to;
    }
    if (from >= JVM_WIN_SOCKET_BASE || to >= JVM_WIN_SOCKET_BASE) return -L_ENOSYS;
    return _dup2(from, to) < 0 ? -L_EBADF : to;
}

int64_t jvm_net_eventfd(void) { return -L_ENOSYS; }

// One wake-up byte of a pipe.
int64_t jvm_net_signal(int32_t fd, int32_t eventfd) {
    (void)eventfd;
    char one = 1;
    if (send(socket_of(fd), &one, 1, 0) != SOCKET_ERROR) return 1;
    int error = WSAGetLastError();
    return error == WSAEWOULDBLOCK ? 0 : wsa_error(error);
}

int64_t jvm_net_drain(int32_t fd) {
    char buf[128];
    int64_t total = 0;
    for (;;) {
        int n = recv(socket_of(fd), buf, sizeof buf, 0);
        if (n > 0) total += n;
        if (n == SOCKET_ERROR) {
            int error = WSAGetLastError();
            return error == WSAEWOULDBLOCK ? total : wsa_error(error);
        }
        if (n < (int)sizeof buf) return total;
    }
}

// ── Names ────────────────────────────────────────────────────────────────

static void name_of(const uint8_t *p, size_t len, char *out, size_t cap) {
    size_t n = len < cap - 1 ? len : cap - 1;
    memcpy(out, p, n);
    out[n] = 0;
}

int64_t jvm_net_hostname(uint8_t *out, size_t cap) {
    start();
    if (gethostname((char *)out, (int)cap) == SOCKET_ERROR) return last_wsa();
    return (int64_t)strnlen((char *)out, cap);
}

// The addresses of `host`, ADDR_BYTES each, in the resolver's order. Returns the count, or -1000 - gai error.
int64_t jvm_net_resolve(const uint8_t *host, size_t len, uint8_t *out, size_t cap) {
    start();
    char name[1025];
    name_of(host, len, name, sizeof name);
    struct addrinfo hints, *list;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    int err = getaddrinfo(name, NULL, &hints, &list);
    if (err) return -1000 - (err < 0 ? -err : err);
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
    start();
    struct sockaddr_storage sa;
    if (len != ADDR_BYTES) return -L_EINVAL;
    int salen = take_address(address, address[0] == 4 ? AF_INET : AF_INET6, &sa);
    if (getnameinfo((struct sockaddr *)&sa, salen, (char *)out, (DWORD)cap, NULL, 0, NI_NAMEREQD)) return -L_ENOENT;
    return (int64_t)strnlen((char *)out, cap);
}

// ── Interfaces: not built on Windows ─────────────────────────────────────

// Adapters as `GetAdaptersAddresses` lists them, under the names Java gives them on Windows: `lo`, `eth<n>`,
// `wlan<n>`, then `net<n>` for any other kind.
static IP_ADAPTER_ADDRESSES *adapters(void) {
    ULONG size = 1 << 15;
    for (int tries = 0; tries < 4; tries++) {
        IP_ADAPTER_ADDRESSES *list = malloc(size);
        if (!list) return NULL;
        ULONG rc = GetAdaptersAddresses(AF_UNSPEC, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
                                        NULL, list, &size);
        if (rc == NO_ERROR) return list;
        free(list);
        if (rc != ERROR_BUFFER_OVERFLOW) return NULL;
    }
    return NULL;
}

static void adapter_name(const IP_ADAPTER_ADDRESSES *a, char *out, size_t cap) {
    const char *kind = a->IfType == IF_TYPE_SOFTWARE_LOOPBACK ? "lo" : a->IfType == IF_TYPE_ETHERNET_CSMACD ? "eth"
        : a->IfType == IF_TYPE_IEEE80211 ? "wlan" : "net";
    if (a->IfType == IF_TYPE_SOFTWARE_LOOPBACK) snprintf(out, cap, "lo");
    else snprintf(out, cap, "%s%lu", kind, (unsigned long)(a->IfIndex ? a->IfIndex : a->Ipv6IfIndex));
}

static const IP_ADAPTER_ADDRESSES *adapter_named(const IP_ADAPTER_ADDRESSES *list, const uint8_t *name, size_t len) {
    for (const IP_ADAPTER_ADDRESSES *a = list; a; a = a->Next) {
        char n[32];
        adapter_name(a, n, sizeof n);
        if (strlen(n) == len && memcmp(n, name, len) == 0) return a;
    }
    return NULL;
}

// The lines `net_bridge.c` writes: `I <index> <name>` then `A <index> <family> <prefix> <hex> <scope> <bcast|->`.
int64_t jvm_net_interfaces(uint8_t *out, size_t cap) {
    start();
    IP_ADAPTER_ADDRESSES *list = adapters();
    if (!list) return -L_EIO;
    size_t at_ = 0;
#define LINE(...)                                                      \
    do {                                                               \
        int w = snprintf((char *)out + at_, cap - at_, __VA_ARGS__);   \
        if (w < 0 || at_ + (size_t)w >= cap) {                         \
            free(list);                                                \
            return -L_ENOBUFS;                                         \
        }                                                              \
        at_ += (size_t)w;                                              \
    } while (0)
    for (IP_ADAPTER_ADDRESSES *a = list; a; a = a->Next) {
        char n[32];
        adapter_name(a, n, sizeof n);
        unsigned long index = a->IfIndex ? a->IfIndex : a->Ipv6IfIndex;
        LINE("I %lu %s\n", index, n);
        for (IP_ADAPTER_UNICAST_ADDRESS *u = a->FirstUnicastAddress; u; u = u->Next) {
            uint8_t address[ADDR_BYTES];
            put_address(u->Address.lpSockaddr, address);
            int prefix = u->OnLinkPrefixLength;
            char hex[33], cast[33] = "-";
            uint32_t scope;
            memcpy(&scope, address + 19, 4);
            for (int i = 0; i < 16; i++) snprintf(hex + i * 2, 3, "%02x", address[3 + i]);
            if (address[0] == 4 && a->IfType != IF_TYPE_SOFTWARE_LOOPBACK && prefix < 31)
                for (int i = 0; i < 16; i++) {
                    int bits = prefix - i * 8;
                    uint8_t mask = bits >= 8 ? 0xff : bits <= 0 ? 0 : (uint8_t)(0xff << (8 - bits));
                    snprintf(cast + i * 2, 3, "%02x", i < 4 ? (uint8_t)(address[3 + i] | ~mask) : 0);
                }
            LINE("A %lu %d %d %s %lu %s\n", index, address[0], prefix, hex, (unsigned long)ntohl(scope), cast);
        }
    }
#undef LINE
    free(list);
    return (int64_t)at_;
}

// Linux `IFF_*`: UP 1, BROADCAST 2, LOOPBACK 8, POINTOPOINT 0x10, RUNNING 0x40, MULTICAST 0x1000.
int64_t jvm_net_interface_flags(const uint8_t *name, size_t len) {
    IP_ADAPTER_ADDRESSES *list = adapters();
    const IP_ADAPTER_ADDRESSES *a = adapter_named(list, name, len);
    int64_t flags = -L_ENOENT;
    if (a) {
        flags = a->OperStatus == IfOperStatusUp ? 0x41 : 0;
        if (a->IfType == IF_TYPE_SOFTWARE_LOOPBACK) flags |= 8;
        else if (a->IfType == IF_TYPE_PPP || a->IfType == IF_TYPE_TUNNEL) flags |= 0x10;
        else flags |= 2;
        if (!(a->Flags & IP_ADAPTER_NO_MULTICAST)) flags |= 0x1000;
    }
    free(list);
    return flags;
}

int64_t jvm_net_interface_mtu(const uint8_t *name, size_t len) {
    IP_ADAPTER_ADDRESSES *list = adapters();
    const IP_ADAPTER_ADDRESSES *a = adapter_named(list, name, len);
    // Windows 10 gives the loopback adapter no limit (ULONG -1); the JDK reports its classic 1500.
    int64_t mtu = !a ? -L_ENOENT : a->Mtu > INT32_MAX ? 1500 : (int64_t)a->Mtu;
    free(list);
    return mtu;
}

// Returns the address length, 0 when the interface has none.
int64_t jvm_net_interface_mac(const uint8_t *name, size_t len, uint8_t *out, size_t cap) {
    IP_ADAPTER_ADDRESSES *list = adapters();
    const IP_ADAPTER_ADDRESSES *a = adapter_named(list, name, len);
    int64_t n = -L_ENOENT;
    if (a) {
        n = a->PhysicalAddressLength <= cap ? (int64_t)a->PhysicalAddressLength : -L_EINVAL;
        if (n > 0) memcpy(out, a->PhysicalAddress, (size_t)n);
    }
    free(list);
    return n;
}
