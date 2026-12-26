// Real POSIX files for the JDK's own file natives (`java.io`, `sun.nio.fs`, `sun.nio.ch`).
// Paths arrive as bytes; every call returns a result >= 0 or `-errno`.
#define _GNU_SOURCE
#ifdef __linux__
#include <sys/epoll.h>
#include <sys/inotify.h>
#endif
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <poll.h>
#include <sys/socket.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/time.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <sys/xattr.h>
#include <signal.h>
#include <unistd.h>

static int cpath(const uint8_t *p, size_t len, char *out) {
    if (len >= PATH_MAX) return -ENAMETOOLONG;
    memcpy(out, p, len);
    out[len] = 0;
    return 0;
}

#define PATH(name, p, len)                \
    char name[PATH_MAX];                  \
    do {                                  \
        int rc_ = cpath((p), (len), name); \
        if (rc_ < 0) return rc_;          \
    } while (0)

#define RC(expr) ((expr) < 0 ? -(int64_t)errno : 0)

int64_t jvm_posix_open(const uint8_t *p, size_t len, int32_t flags, int32_t mode) {
    PATH(path, p, len);
    int fd = open(path, flags | O_CLOEXEC, (mode_t)mode);
    return fd < 0 ? -errno : fd;
}

int64_t jvm_posix_close(int32_t fd) {
    // The VM shares the process's standard streams with the program.
    if (fd >= 0 && fd <= 2) return 0;
    return RC(close(fd));
}

int64_t jvm_posix_dup(int32_t fd) {
    int copy = fcntl(fd, F_DUPFD_CLOEXEC, 3);
    return copy < 0 ? -errno : copy;
}

// Standard input with nothing to read returns -EAGAIN instead of blocking the whole VM.
static int would_block_stdin(int fd) {
    if (fd != 0) return 0;
    struct pollfd pfd = {0, POLLIN, 0};
    return poll(&pfd, 1, 0) == 0;
}

int64_t jvm_posix_wait_readable(int32_t fd) {
    struct pollfd pfd = {fd, POLLIN, 0};
    return RC(poll(&pfd, 1, -1));
}

// `offset` < 0 reads at the file position.
int64_t jvm_posix_read(int32_t fd, uint8_t *buf, size_t len, int64_t offset) {
    if (would_block_stdin(fd)) return -EAGAIN;
    for (;;) {
        ssize_t n = offset < 0 ? read(fd, buf, len) : pread(fd, buf, len, (off_t)offset);
        if (n >= 0) return n;
        if (errno != EINTR) return -errno;
    }
}

// Writes the whole buffer; `offset` < 0 writes at the file position.
int64_t jvm_posix_write(int32_t fd, const uint8_t *buf, size_t len, int64_t offset) {
    size_t done = 0;
    while (done < len) {
        ssize_t n = offset < 0 ? write(fd, buf + done, len - done)
                               : pwrite(fd, buf + done, len - done, (off_t)(offset + (int64_t)done));
        if (n < 0) {
            if (errno == EINTR) continue;
            return -errno;
        }
        done += (size_t)n;
    }
    return (int64_t)done;
}

// The end of `Shutdown.halt`: every thread stops and the process reports `status`.
void jvm_posix_exit(int32_t status) {
    fflush(NULL);
    _exit(status);
}

int64_t jvm_posix_seek(int32_t fd, int64_t offset, int32_t whence) {
    off_t r = lseek(fd, (off_t)offset, whence);
    return r < 0 ? -errno : (int64_t)r;
}

static void fill_stat(const struct stat *st, int64_t *out, size_t n) {
    int64_t v[14] = {
        st->st_mode, (int64_t)st->st_ino, (int64_t)st->st_dev, (int64_t)st->st_rdev,
        (int64_t)st->st_nlink, st->st_uid, st->st_gid, st->st_size,
        st->st_atim.tv_sec, st->st_atim.tv_nsec, st->st_mtim.tv_sec, st->st_mtim.tv_nsec,
        st->st_ctim.tv_sec, st->st_ctim.tv_nsec,
    };
    for (size_t i = 0; i < n && i < 14; i++) out[i] = v[i];
}

int64_t jvm_posix_stat(const uint8_t *p, size_t len, int32_t follow, int64_t *out, size_t n) {
    PATH(path, p, len);
    struct stat st;
    if ((follow ? stat(path, &st) : lstat(path, &st)) < 0) return -errno;
    fill_stat(&st, out, n);
    return 0;
}

int64_t jvm_posix_fstat(int32_t fd, int64_t *out, size_t n) {
    struct stat st;
    if (fstat(fd, &st) < 0) return -errno;
    fill_stat(&st, out, n);
    return 0;
}

int64_t jvm_posix_access(const uint8_t *p, size_t len, int32_t mode) {
    PATH(path, p, len);
    return RC(access(path, mode));
}

int64_t jvm_posix_mkdir(const uint8_t *p, size_t len, int32_t mode) {
    PATH(path, p, len);
    return RC(mkdir(path, (mode_t)mode));
}

int64_t jvm_posix_rmdir(const uint8_t *p, size_t len) {
    PATH(path, p, len);
    return RC(rmdir(path));
}

int64_t jvm_posix_unlink(const uint8_t *p, size_t len) {
    PATH(path, p, len);
    return RC(unlink(path));
}

// File or empty directory, as `java.io.File.delete` does.
int64_t jvm_posix_remove(const uint8_t *p, size_t len) {
    PATH(path, p, len);
    return RC(remove(path));
}

int64_t jvm_posix_rename(const uint8_t *a, size_t alen, const uint8_t *b, size_t blen) {
    PATH(from, a, alen);
    PATH(to, b, blen);
    return RC(rename(from, to));
}

int64_t jvm_posix_link(const uint8_t *a, size_t alen, const uint8_t *b, size_t blen) {
    PATH(from, a, alen);
    PATH(to, b, blen);
    return RC(link(from, to));
}

int64_t jvm_posix_symlink(const uint8_t *a, size_t alen, const uint8_t *b, size_t blen) {
    PATH(target, a, alen);
    PATH(at, b, blen);
    return RC(symlink(target, at));
}

int64_t jvm_posix_readlink(const uint8_t *p, size_t len, uint8_t *out, size_t cap) {
    PATH(path, p, len);
    ssize_t n = readlink(path, (char *)out, cap);
    return n < 0 ? -errno : (int64_t)n;
}

int64_t jvm_posix_realpath(const uint8_t *p, size_t len, uint8_t *out, size_t cap) {
    PATH(path, p, len);
    char resolved[PATH_MAX];
    if (!realpath(path, resolved)) return -errno;
    size_t n = strlen(resolved);
    if (n > cap) return -ENAMETOOLONG;
    memcpy(out, resolved, n);
    return (int64_t)n;
}

// `chmod` on a path, or on `fd` when `len` is 0.
int64_t jvm_posix_chmod(const uint8_t *p, size_t len, int32_t fd, int32_t mode) {
    if (len == 0) return RC(fchmod(fd, (mode_t)mode));
    PATH(path, p, len);
    return RC(chmod(path, (mode_t)mode));
}

int64_t jvm_posix_chown(const uint8_t *p, size_t len, int32_t fd, int32_t uid, int32_t gid, int32_t follow) {
    if (len == 0) return RC(fchown(fd, (uid_t)uid, (gid_t)gid));
    PATH(path, p, len);
    return RC(follow ? chown(path, (uid_t)uid, (gid_t)gid) : lchown(path, (uid_t)uid, (gid_t)gid));
}

// An open file's extended attributes, name and value at addresses: list them (`how` 0), get (1), set (2) or remove
// (3) one. A length for the first two; a `size` of 0 asks how long.
int64_t jvm_posix_xattr(int32_t fd, int32_t how, uint64_t name, uint64_t value, uint64_t size) {
    const char *n = (const char *)(uintptr_t)name;
    void *v = (void *)(uintptr_t)value;
#ifdef __APPLE__
    int64_t r = how == 0 ? flistxattr(fd, v, size, 0) : how == 1 ? fgetxattr(fd, n, v, size, 0, 0)
              : how == 2 ? fsetxattr(fd, n, v, size, 0, 0) : fremovexattr(fd, n, 0);
#else
    int64_t r = how == 0 ? flistxattr(fd, v, size) : how == 1 ? fgetxattr(fd, n, v, size)
              : how == 2 ? fsetxattr(fd, n, v, size, 0) : fremovexattr(fd, n);
#endif
    return r < 0 ? -(int64_t)errno : r;
}

// Times in nanoseconds since the epoch; a path, or `fd` when `len` is 0. INT64_MIN leaves a time alone.
int64_t jvm_posix_utimes(const uint8_t *p, size_t len, int32_t fd, int64_t atime, int64_t mtime, int32_t follow) {
    struct timespec ts[2];
    int64_t in[2] = {atime, mtime};
    for (int i = 0; i < 2; i++) {
        if (in[i] == INT64_MIN) {
            ts[i].tv_sec = 0;
            ts[i].tv_nsec = UTIME_OMIT;
            continue;
        }
        int64_t sec = in[i] / 1000000000, ns = in[i] % 1000000000;
        if (ns < 0) {
            sec -= 1;
            ns += 1000000000;
        }
        ts[i].tv_sec = (time_t)sec;
        ts[i].tv_nsec = (long)ns;
    }
    if (len == 0) return RC(futimens(fd, ts));
    PATH(path, p, len);
    return RC(utimensat(AT_FDCWD, path, ts, follow ? 0 : AT_SYMLINK_NOFOLLOW));
}

int64_t jvm_posix_truncate(int32_t fd, int64_t size) { return RC(ftruncate(fd, (off_t)size)); }

int64_t jvm_posix_fsync(int32_t fd, int32_t data_only) { return RC(data_only ? fdatasync(fd) : fsync(fd)); }

// size -1 means "to the end of the file".
int64_t jvm_posix_lock(int32_t fd, int32_t type, int64_t pos, int64_t size, int32_t block) {
    struct flock fl;
    memset(&fl, 0, sizeof fl);
    fl.l_type = type == 0 ? F_RDLCK : type == 1 ? F_WRLCK : F_UNLCK;
    fl.l_whence = SEEK_SET;
    fl.l_start = (off_t)pos;
    fl.l_len = size == INT64_MAX ? 0 : (off_t)size;
    return RC(fcntl(fd, block ? F_SETLKW : F_SETLK, &fl));
}

int64_t jvm_posix_available(int32_t fd) {
    struct stat st;
    if (fstat(fd, &st) < 0) return -errno;
    if (S_ISREG(st.st_mode)) {
        off_t cur = lseek(fd, 0, SEEK_CUR);
        if (cur < 0) return -errno;
        return st.st_size > cur ? (int64_t)(st.st_size - cur) : 0;
    }
    int n = 0;
    if (ioctl(fd, FIONREAD, &n) < 0) return 0;
    return n;
}

uint64_t jvm_posix_opendir(const uint8_t *p, size_t len, int32_t *err) {
    char path[PATH_MAX];
    int rc = cpath(p, len, path);
    DIR *d = rc < 0 ? NULL : opendir(path);
    *err = d ? 0 : (rc < 0 ? -rc : errno);
    return (uint64_t)(uintptr_t)d;
}

// Name length, or 0 at the end of the stream (`.` and `..` included, as `readdir` reports them).
int64_t jvm_posix_readdir(uint64_t dir, uint8_t *out, size_t cap) {
    errno = 0;
    struct dirent *e = readdir((DIR *)(uintptr_t)dir);
    if (!e) return errno ? -errno : 0;
    size_t n = strlen(e->d_name);
    if (n > cap) return -ENAMETOOLONG;
    memcpy(out, e->d_name, n);
    return (int64_t)n;
}

int64_t jvm_posix_closedir(uint64_t dir) { return RC(closedir((DIR *)(uintptr_t)dir)); }

// bsize-independent: block size, total, free and available blocks.
int64_t jvm_posix_statvfs(const uint8_t *p, size_t len, int64_t *out, size_t n) {
    PATH(path, p, len);
    struct statvfs vfs;
    if (statvfs(path, &vfs) < 0) return -errno;
    int64_t v[4] = {(int64_t)vfs.f_frsize, (int64_t)vfs.f_blocks, (int64_t)vfs.f_bfree, (int64_t)vfs.f_bavail};
    for (size_t i = 0; i < n && i < 4; i++) out[i] = v[i];
    return 0;
}

int64_t jvm_posix_strerror(int32_t err, uint8_t *out, size_t cap) {
    const char *s = strerror(err);
    size_t n = strlen(s);
    if (n > cap) n = cap;
    memcpy(out, s, n);
    return (int64_t)n;
}

int64_t jvm_posix_id(int32_t which) {
    switch (which) {
        case 0: return getuid();
        case 1: return geteuid();
        case 2: return getgid();
        case 4: return getpid();
        // `java.io.Console.ttyStatus`: which of stdin, stdout and stderr are terminals.
        case 5: return (isatty(0) ? 1 : 0) | (isatty(1) ? 2 : 0) | (isatty(2) ? 4 : 0);
        default: return getegid();
    }
}

// Appends everything left in `src` to `dst`.
int64_t jvm_posix_copy(int32_t dst, int32_t src) {
    char buf[1 << 16];
    for (;;) {
        ssize_t n = read(src, buf, sizeof buf);
        if (n == 0) return 0;
        if (n < 0) {
            if (errno == EINTR) continue;
            return -errno;
        }
        int64_t w = jvm_posix_write(dst, (const uint8_t *)buf, (size_t)n, -1);
        if (w < 0) return w;
    }
}

// ── File watching (sun/nio/fs/LinuxWatchService) ────────────────────────────

#ifdef __linux__
static int64_t value_or_errno(int rc) { return rc < 0 ? -(int64_t)errno : rc; }
int64_t jvm_posix_inotify_init(void) { return value_or_errno(inotify_init()); }
int64_t jvm_posix_inotify_add(int32_t fd, uint64_t path, int32_t mask) {
    return value_or_errno(inotify_add_watch(fd, (const char *)(uintptr_t)path, (uint32_t)mask));
}
int64_t jvm_posix_inotify_rm(int32_t fd, int32_t wd) { return RC(inotify_rm_watch(fd, wd)); }
// An epoll descriptor that is readable when either of two descriptors is, so one wait covers both.
int64_t jvm_posix_either(int32_t a, int32_t b) {
    int ep = epoll_create1(EPOLL_CLOEXEC);
    if (ep < 0) return -errno;
    struct epoll_event e = {.events = EPOLLIN};
    if (epoll_ctl(ep, EPOLL_CTL_ADD, a, &e) < 0 || epoll_ctl(ep, EPOLL_CTL_ADD, b, &e) < 0) {
        int64_t failed = -errno;
        close(ep);
        return failed;
    }
    return ep;
}
#else
int64_t jvm_posix_inotify_init(void) { return -ENOSYS; }
int64_t jvm_posix_inotify_add(int32_t fd, uint64_t path, int32_t mask) { return -ENOSYS; }
int64_t jvm_posix_inotify_rm(int32_t fd, int32_t wd) { return -ENOSYS; }
int64_t jvm_posix_either(int32_t a, int32_t b) { return -ENOSYS; }
#endif

int64_t jvm_posix_blocking(int32_t fd, int32_t blocking) {
    int flags = fcntl(fd, F_GETFL);
    if (flags < 0) return -errno;
    return RC(fcntl(fd, F_SETFL, blocking ? flags & ~O_NONBLOCK : flags | O_NONBLOCK));
}

// `first fd << 32 | second fd`.
int64_t jvm_posix_socketpair(void) {
    int sv[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) < 0) return -errno;
    return ((int64_t)sv[0] << 32) | (uint32_t)sv[1];
}

int64_t jvm_posix_fadvise(int32_t fd, int64_t offset, int64_t len, int32_t advice) {
    return -(int64_t)posix_fadvise(fd, (off_t)offset, (off_t)len, advice);
}

int64_t jvm_posix_read_at(int32_t fd, uint64_t address, uint64_t len, int64_t offset) {
    return jvm_posix_read(fd, (uint8_t *)(uintptr_t)address, (size_t)len, offset);
}

int64_t jvm_posix_write_at(int32_t fd, uint64_t address, uint64_t len, int64_t offset) {
    return jvm_posix_write(fd, (const uint8_t *)(uintptr_t)address, (size_t)len, offset);
}

// `FileChannelImpl.MAP_RO` 0, `MAP_RW` 1, `MAP_PV` 2. `want`: the address it must be at, 0 for any.
int64_t jvm_posix_mmap(uint64_t want, int32_t fd, int32_t mode, int64_t pos, uint64_t len) {
    int prot = mode == 0 ? PROT_READ : PROT_READ | PROT_WRITE;
    void *at = mmap((void *)(uintptr_t)want, (size_t)len, prot, mode == 2 ? MAP_PRIVATE : MAP_SHARED, fd, (off_t)pos);
    if (want && at != MAP_FAILED && at != (void *)(uintptr_t)want) {
        munmap(at, (size_t)len);
        return -EEXIST;
    }
    return at == MAP_FAILED ? -(int64_t)errno : (int64_t)(uintptr_t)at;
}

int64_t jvm_posix_munmap(uint64_t address, uint64_t len) { return RC(munmap((void *)(uintptr_t)address, (size_t)len)); }

int64_t jvm_posix_msync(uint64_t address, uint64_t len) { return RC(msync((void *)(uintptr_t)address, (size_t)len, MS_SYNC)); }

// ── Native stack room ───────────────────────────────────────────────────────
// The interpreter recurses once per Java frame, so Java depth is bounded by this thread's native stack.

#define JVM_STACK_WANTED ((size_t)112 << 20) // Fits under Linux's minimum 128 MiB stack gap.
#define JVM_STACK_MARGIN ((size_t)1 << 20)

static __thread uintptr_t jvm_stack_floor, jvm_stack_top;

static void jvm_find_stack(void) {
    char *low = NULL;
    size_t size = 0;
#ifdef __APPLE__
    size = pthread_get_stacksize_np(pthread_self());
    low = (char *)pthread_get_stackaddr_np(pthread_self()) - size;
#else
    // The main thread's stack grows on demand up to the soft limit, which may be raised while running.
    struct rlimit limit;
    if (getrlimit(RLIMIT_STACK, &limit) == 0 && limit.rlim_cur != RLIM_INFINITY && limit.rlim_cur < JVM_STACK_WANTED) {
        limit.rlim_cur = limit.rlim_max == RLIM_INFINITY || limit.rlim_max > JVM_STACK_WANTED ? JVM_STACK_WANTED : limit.rlim_max;
        setrlimit(RLIMIT_STACK, &limit);
    }
    pthread_attr_t attr;
    void *base = NULL;
    if (pthread_getattr_np(pthread_self(), &attr) != 0) return;
    pthread_attr_getstack(&attr, &base, &size);
    pthread_attr_destroy(&attr);
    low = base;
#endif
    jvm_stack_top = (uintptr_t)low + size;
    if (size > JVM_STACK_WANTED) low += size - JVM_STACK_WANTED;
    jvm_stack_floor = (uintptr_t)low + JVM_STACK_MARGIN;
}

// 0: room for another Java frame; 1: the thread's stack is nearly used up;
// 2: running on a stack that is not the thread's own (an AOT fiber).
int32_t jvm_posix_stack_room(void) {
    char here;
    uintptr_t at = (uintptr_t)&here;
    if (jvm_stack_top == 0) jvm_find_stack();
    if (at >= jvm_stack_top || at + JVM_STACK_WANTED + JVM_STACK_MARGIN < jvm_stack_top) return 2;
    return at < jvm_stack_floor ? 1 : 0;
}

// `windows_native.c` answers the natives only the Windows JDK declares; its class library never loads here.
int64_t jvm_win_call(int32_t op, const int64_t *args, size_t na, const uint8_t *in, size_t in_len, uint8_t *out,
                     size_t cap) {
    (void)op, (void)args, (void)na, (void)in, (void)in_len, (void)out, (void)cap;
    return -ENOSYS;
}

/* Has this process's memory in huge pages: a Java heap is read all over, and small pages miss the TLB nearly every
 * time. glibc asks the kernel for them only when told so before it starts, so the program starts again once, as the
 * same process; the setting is gone from the environment by the time anything reads that. */
void jvm_posix_huge_heap(void) {
#if defined(__linux__) && defined(__GLIBC__)
    static const char name[] = "GLIBC_TUNABLES", want[] = "glibc.malloc.hugetlb=1";
    const char *have = getenv(name);
    if (have != NULL) {
        if (strcmp(have, want) == 0) unsetenv(name);
        return;
    }
    int fd = open("/proc/self/cmdline", O_RDONLY | O_CLOEXEC);
    if (fd < 0) return;
    size_t len = 0, room = 65536;
    char *line = malloc(room + 1), **args = NULL;
    for (ssize_t n; line != NULL && (n = read(fd, line + len, room - len)) > 0;) {
        len += (size_t)n;
        if (len < room) continue;
        char *more = realloc(line, (room *= 2) + 1);
        if (more == NULL) { free(line); }
        line = more;
    }
    close(fd);
    if (line == NULL) return;
    line[len] = 0;
    size_t count = 0;
    for (size_t i = 0; i < len; i++) count += line[i] == 0;
    args = calloc(count + 1, sizeof(char *));
    if (args != NULL && count != 0 && setenv(name, want, 1) == 0) {
        size_t k = 0;
        for (size_t i = 0; i < len && k < count; i += strlen(line + i) + 1) args[k++] = line + i;
        const struct itimerval still = {{0, 0}, {0, 0}};
        setitimer(ITIMER_PROF, &still, NULL); /* the sampler's (`sampler.c`) would outlive its handler */
        execv("/proc/self/exe", args);
        unsetenv(name); /* still here: go on as before */
    }
    free(args);
    free(line);
#endif
}

/* A copy of this process that finishes one piece of work on its own (`saved_start.blood`): 1 here, 0 in the copy, -1
 * when there is none. The copy is nobody's child, holds none of the caller's sockets or output, so nobody waits for
 * it, and is stopped if it is not done in two minutes. Only the calling thread is in it. */
int32_t jvm_posix_copy_process(void) {
    int told[2];
    if (pipe(told) != 0) return -1;
    pid_t child = fork();
    if (child < 0) { close(told[0]); close(told[1]); return -1; }
    if (child == 0) {
        pid_t copy = fork();
        if (copy != 0) {
            char made = copy > 0;
            ssize_t said = write(told[1], &made, 1);
            _exit(said == 1 ? 0 : 1);
        }
        close(told[0]);
        close(told[1]);
        setsid();
        signal(SIGALRM, SIG_DFL);
        alarm(120);
        int nowhere = open("/dev/null", O_RDWR);
        for (int fd = 0; nowhere >= 0 && fd < 3; fd++) dup2(nowhere, fd);
        long most = sysconf(_SC_OPEN_MAX);
        if (most < 0 || most > 65536) most = 65536;
        for (int fd = 3; fd < most; fd++) {
            struct stat is;
            if (fstat(fd, &is) == 0 && (S_ISSOCK(is.st_mode) || S_ISFIFO(is.st_mode))) close(fd);
        }
        return 0;
    }
    close(told[1]);
    char made = 0;
    ssize_t heard;
    do heard = read(told[0], &made, 1); while (heard < 0 && errno == EINTR);
    close(told[0]);
    while (waitpid(child, NULL, 0) < 0 && errno == EINTR) {}
    return heard == 1 && made ? 1 : -1;
}

/* End the copy without running what the original does at its end. */
void jvm_posix_leave(int32_t code) { _exit(code); }
