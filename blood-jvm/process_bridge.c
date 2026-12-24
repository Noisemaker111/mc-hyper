// Real processes behind `ProcessHandle`, `ProcessBuilder`, the environment and the management beans.
// Every call returns a result >= 0 or `-errno`. Linux `/proc`; elsewhere these fail with ENOSYS.
#define _GNU_SOURCE
#include <errno.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#ifdef __linux__
#include <dirent.h>
#include <fcntl.h>
#include <limits.h>
#include <pwd.h>
#include <sched.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/sysinfo.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

extern char **environ;

static volatile sig_atomic_t dump_wanted;
static void on_quit(int signal_number) { (void)signal_number; dump_wanted = 1; }

// HotSpot prints every Java thread's stack on SIGQUIT (`kill -3`). True once per signal.
int64_t jvm_posix_dump_wanted(void) {
    static int installed;
    if (!installed) {
        installed = 1;
        signal(SIGQUIT, on_quit);
    }
    int wanted = dump_wanted;
    dump_wanted = 0;
    return wanted;
}

int64_t jvm_posix_dump_line(const uint8_t *text, size_t len) { return fprintf(stderr, "%.*s\n", (int)len, (const char *)text); }

static int64_t slurp(const char *path, char *out, size_t cap) {
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -errno;
    size_t n = 0;
    while (n < cap) {
        ssize_t got = read(fd, out + n, cap - n);
        if (got < 0 && errno == EINTR) continue;
        if (got <= 0) break;
        n += (size_t)got;
    }
    close(fd);
    return (int64_t)n;
}

// The value in kB after `key` in a `/proc` table, as bytes.
static int64_t table_bytes(const char *path, const char *key) {
    char buf[8192];
    int64_t n = slurp(path, buf, sizeof buf - 1);
    if (n < 0) return n;
    buf[n] = 0;
    const char *at = strstr(buf, key);
    return at ? strtoll(at + strlen(key), 0, 10) * 1024 : -ENOENT;
}

static int64_t boot_ms(void) {
    static int64_t at;
    if (!at) {
        static char buf[1 << 16];
        int64_t n = slurp("/proc/stat", buf, sizeof buf - 1);
        if (n > 0) {
            buf[n] = 0;
            const char *b = strstr(buf, "btime ");
            if (b) at = strtoll(b + 6, 0, 10) * 1000;
        }
    }
    return at;
}

// `out`: parent pid, start time (ms since the epoch), CPU time (ns).
int64_t jvm_posix_proc_stat(int64_t pid, int64_t *out, size_t len) {
    char path[64], buf[1024];
    snprintf(path, sizeof path, "/proc/%lld/stat", (long long)pid);
    int64_t n = slurp(path, buf, sizeof buf - 1);
    if (n < 0) return n;
    buf[n] = 0;
    // The command name may hold spaces and parentheses; fields resume after the last ')'.
    const char *p = strrchr(buf, ')');
    if (!p || len < 3) return -EINVAL;
    long long ppid = 0;
    unsigned long long utime = 0, stime = 0, start = 0;
    if (sscanf(p + 2, "%*c %lld %*d %*d %*d %*d %*u %*u %*u %*u %*u %llu %llu %*d %*d %*d %*d %*d %*d %llu",
               &ppid, &utime, &stime, &start) != 4) return -EINVAL;
    int64_t hz = sysconf(_SC_CLK_TCK);
    out[0] = ppid;
    out[1] = boot_ms() + (int64_t)start * 1000 / hz;
    out[2] = (int64_t)(utime + stime) * (1000000000 / hz);
    return 0;
}

// Every process (`parent` 0) or the children of `parent`. Returns how many there are, which may exceed `n`.
int64_t jvm_posix_proc_pids(int64_t parent, int64_t *pids, size_t n, int64_t *ppids, size_t np, int64_t *starts, size_t ns) {
    if (np < n || ns < n) return -EINVAL;
    DIR *dir = opendir("/proc");
    if (!dir) return -errno;
    size_t count = 0;
    struct dirent *e;
    while ((e = readdir(dir))) {
        char *end;
        long pid = strtol(e->d_name, &end, 10);
        int64_t st[3];
        if (*end || pid <= 0 || jvm_posix_proc_stat(pid, st, 3) < 0) continue;
        if (parent && st[0] != parent) continue;
        if (count < n) {
            pids[count] = pid;
            ppids[count] = st[0];
            starts[count] = st[1];
        }
        count++;
    }
    closedir(dir);
    return (int64_t)count;
}

// 0: the executable's path. 1: the NUL-separated command line. 2: the owner's user name.
int64_t jvm_posix_proc_info(int64_t pid, int32_t what, uint8_t *out, size_t cap) {
    char path[64];
    if (what == 0) {
        snprintf(path, sizeof path, "/proc/%lld/exe", (long long)pid);
        ssize_t n = readlink(path, (char *)out, cap);
        return n < 0 ? -errno : n;
    }
    if (what == 1) {
        snprintf(path, sizeof path, "/proc/%lld/cmdline", (long long)pid);
        return slurp(path, (char *)out, cap);
    }
    snprintf(path, sizeof path, "/proc/%lld", (long long)pid);
    struct stat st;
    if (stat(path, &st) != 0) return -errno;
    struct passwd pw, *found = 0;
    char buf[4096];
    int rc = getpwuid_r(st.st_uid, &pw, buf, sizeof buf, &found);
    if (rc || !found) return rc ? -rc : -ENOENT;
    size_t n = strlen(pw.pw_name);
    if (n > cap) n = cap;
    memcpy(out, pw.pw_name, n);
    return (int64_t)n;
}

int64_t jvm_posix_proc_kill(int64_t pid, int32_t force) {
    return kill((pid_t)pid, force ? SIGKILL : SIGTERM) ? -errno : 0;
}

// A descriptor that becomes readable when the process exits.
int64_t jvm_posix_proc_pidfd(int64_t pid) {
    long fd = syscall(SYS_pidfd_open, (pid_t)pid, 0);
    return fd < 0 ? -errno : fd;
}

// The exit status of a child as Java reports it (128 + signal), or -EAGAIN while it runs.
int64_t jvm_posix_proc_wait(int64_t pid, int32_t reap) {
    siginfo_t info;
    info.si_pid = 0;
    if (waitid(P_PID, (id_t)pid, &info, WEXITED | WNOHANG | (reap ? 0 : WNOWAIT)) != 0) return -errno;
    if (!info.si_pid) return -EAGAIN;
    return info.si_code == CLD_EXITED ? info.si_status : 128 + info.si_status;
}

// `count` NUL-separated strings starting at `block` into `list`.
static void split(char *block, int32_t count, char **list) {
    for (int32_t i = 0; i < count; i++) {
        list[i] = block;
        block += strlen(block) + 1;
    }
    list[count] = 0;
}

// `fds`: the child's stdin, stdout and stderr, -1 asking for a pipe. Returns the pid, with the parent's
// pipe ends in `fds` (-1 where there is none). `envc` < 0 inherits this process's environment.
int64_t jvm_posix_proc_spawn(const uint8_t *prog, size_t prog_len, const uint8_t *args, size_t args_len, int32_t argc,
                             const uint8_t *env, size_t env_len, int32_t envc, const uint8_t *dir, size_t dir_len,
                             int32_t *fds, size_t nfds, int32_t merge_errors) {
    if (nfds < 3) return -EINVAL;
    char **argv = calloc((size_t)argc + 2, sizeof *argv);
    char **envp = envc < 0 ? 0 : calloc((size_t)envc + 1, sizeof *envp);
    if (!argv || (envc >= 0 && !envp)) {
        free(argv);
        free(envp);
        return -ENOMEM;
    }
    argv[0] = (char *)prog;
    split((char *)args, argc, argv + 1);
    if (envp) split((char *)env, envc, envp);

    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    int child[3] = {-1, -1, -1}, parent[3] = {-1, -1, -1};
    int rc = 0;
    for (int i = 0; i < 3 && !rc; i++) {
        if (i == 2 && merge_errors) {
            rc = posix_spawn_file_actions_adddup2(&actions, 1, 2);
        } else if (fds[i] < 0) {
            int pipes[2];
            if (pipe2(pipes, O_CLOEXEC) != 0) {
                rc = errno;
                break;
            }
            child[i] = pipes[i == 0 ? 0 : 1];
            parent[i] = pipes[i == 0 ? 1 : 0];
            rc = posix_spawn_file_actions_adddup2(&actions, child[i], i);
        } else if (fds[i] != i) {
            rc = posix_spawn_file_actions_adddup2(&actions, fds[i], i);
        }
    }
    if (!rc) rc = posix_spawn_file_actions_addchdir_np(&actions, (const char *)dir);
    if (!rc) rc = posix_spawn_file_actions_addclosefrom_np(&actions, 3);
    pid_t pid = -1;
    if (!rc) rc = posix_spawnp(&pid, (const char *)prog, &actions, 0, argv, envp ? envp : environ);
    posix_spawn_file_actions_destroy(&actions);
    for (int i = 0; i < 3; i++) {
        if (child[i] >= 0) close(child[i]);
        if (rc && parent[i] >= 0) close(parent[i]);
        fds[i] = rc ? -1 : parent[i];
    }
    free(argv);
    free(envp);
    return rc ? -(int64_t)rc : pid;
}

// `name=value` entries, each NUL-terminated. Returns the full length, which may exceed `cap`.
int64_t jvm_posix_environ(uint8_t *out, size_t cap) {
    size_t n = 0;
    for (char **e = environ; *e; e++) {
        size_t len = strlen(*e) + 1;
        if (n + len <= cap) memcpy(out + n, *e, len);
        n += len;
    }
    return (int64_t)n;
}

int64_t jvm_posix_is_pipe(int32_t fd) {
    struct stat st;
    return fstat(fd, &st) == 0 && S_ISFIFO(st.st_mode);
}

// One number about this process or the machine.
int64_t jvm_posix_system(int32_t what) {
    struct sysinfo si;
    struct rlimit limit;
    struct timespec ts;
    cpu_set_t cpus;
    switch (what) {
        case 0: return getpid();
        case 1: return sched_getaffinity(0, sizeof cpus, &cpus) ? -errno : CPU_COUNT(&cpus);
        case 2: return sysinfo(&si) ? -errno : (int64_t)si.totalram * si.mem_unit;
        case 3: return table_bytes("/proc/meminfo", "MemAvailable:");
        case 4: return sysinfo(&si) ? -errno : (int64_t)si.totalswap * si.mem_unit;
        case 5: return sysinfo(&si) ? -errno : (int64_t)si.freeswap * si.mem_unit;
        case 6: return clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &ts) ? -errno : ts.tv_sec * 1000000000LL + ts.tv_nsec;
        case 7: {
            DIR *dir = opendir("/proc/self/fd");
            if (!dir) return -errno;
            int64_t n = -3; // ".", ".." and the listing's own descriptor
            while (readdir(dir)) n++;
            closedir(dir);
            return n;
        }
        case 8: return getrlimit(RLIMIT_NOFILE, &limit) ? -errno : (int64_t)limit.rlim_cur;
        case 9: return table_bytes("/proc/self/status", "VmSize:");
        case 10: return table_bytes("/proc/self/status", "VmRSS:");
        case 11: return sysconf(_SC_NPROCESSORS_ONLN);
        case 12: return sysconf(_SC_NPROCESSORS_CONF);
        case 13: {
            char buf[512];
            int64_t n = slurp("/proc/stat", buf, sizeof buf - 1);
            if (n < 0) return n;
            buf[n] = 0;
            char *p = buf + 3; // "cpu"
            int64_t ticks = 0;
            for (int i = 0; i < 8; i++) ticks += strtoll(p, &p, 10);
            return ticks;
        }
        default: return -EINVAL;
    }
}

#else
int64_t jvm_posix_proc_stat(int64_t pid, int64_t *out, size_t len) { return -ENOSYS; }
int64_t jvm_posix_proc_pids(int64_t parent, int64_t *pids, size_t n, int64_t *ppids, size_t np, int64_t *starts, size_t ns) { return -ENOSYS; }
int64_t jvm_posix_proc_info(int64_t pid, int32_t what, uint8_t *out, size_t cap) { return -ENOSYS; }
int64_t jvm_posix_proc_kill(int64_t pid, int32_t force) { return -ENOSYS; }
int64_t jvm_posix_proc_pidfd(int64_t pid) { return -ENOSYS; }
int64_t jvm_posix_proc_wait(int64_t pid, int32_t reap) { return -ENOSYS; }
int64_t jvm_posix_proc_spawn(const uint8_t *prog, size_t prog_len, const uint8_t *args, size_t args_len, int32_t argc,
                             const uint8_t *env, size_t env_len, int32_t envc, const uint8_t *dir, size_t dir_len,
                             int32_t *fds, size_t nfds, int32_t merge_errors) { return -ENOSYS; }
int64_t jvm_posix_environ(uint8_t *out, size_t cap) { return -ENOSYS; }
int64_t jvm_posix_is_pipe(int32_t fd) { return 0; }
int64_t jvm_posix_dump_wanted(void) { return 0; }
int64_t jvm_posix_dump_line(const uint8_t *text, size_t len) { return -ENOSYS; }
int64_t jvm_posix_system(int32_t what) { return -ENOSYS; }
#endif
