// CPU sampler for profiling the VM itself: `BLOOD_JVM_PROFILE=<file>` samples the process every millisecond of CPU
// time and writes, per sample, the interrupted instruction and the return addresses of up to 15 frames found by
// their frame pointers (`<file>`), then the process's memory map (`<file>.maps`). `tools/jvm-profile.ts` turns that
// into time per VM function and per compiled code. Without the variable nothing here runs.
#define _GNU_SOURCE
#if defined(__linux__) && defined(__x86_64__)
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <ucontext.h>
#include <unistd.h>

#define DEPTH 16
#define BATCH 4096

static int out_fd = -1;
static char maps_path[4096];
static uint64_t batch[BATCH * DEPTH];
static unsigned filled;
static uintptr_t stack_low, stack_high;

static void flush(void) {
    size_t left = (size_t)filled * DEPTH * sizeof batch[0];
    const char *p = (const char *)batch;
    while (left > 0) {
        ssize_t n = write(out_fd, p, left);
        if (n <= 0) break;
        p += n, left -= (size_t)n;
    }
    filled = 0;
}

uintptr_t jvm_jit_vm_stack(uintptr_t sp);

static void on_prof(int sig, siginfo_t *info, void *context) {
    (void)sig, (void)info;
    static int busy;
    if (out_fd < 0 || __atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE)) return; // another thread is in here
    const mcontext_t *m = &((const ucontext_t *)context)->uc_mcontext;
    uint64_t *row = &batch[(size_t)filled * DEPTH];
    memset(row, 0, DEPTH * sizeof *row);
    row[0] = (uint64_t)m->gregs[REG_RIP];
    uintptr_t sp = (uintptr_t)m->gregs[REG_RSP], fp = (uintptr_t)m->gregs[REG_RBP];
    // Compiled code has its own stack: go on from the VM's under it.
    uintptr_t vm = jvm_jit_vm_stack(sp);
    int first = 1;
    if (vm >= stack_low && vm < stack_high) {
        row[first++] = ((const uint64_t *)vm)[6];
        sp = vm, fp = ((const uintptr_t *)vm)[1];
    }
    // Only a frame chain inside the main thread's stack, going up, is followed.
    if (sp >= stack_low && sp < stack_high) {
        for (int i = first; i < DEPTH && fp >= sp && fp <= stack_high - 16 && (fp & 7) == 0; i++) {
            row[i] = ((const uint64_t *)fp)[1];
            uintptr_t next = ((const uintptr_t *)fp)[0];
            if (next <= fp) break;
            fp = next;
        }
    }
    if (++filled == BATCH) flush();
    __atomic_store_n(&busy, 0, __ATOMIC_RELEASE);
}

static void copy_maps(void) {
    int in = open("/proc/self/maps", O_RDONLY), out = open(maps_path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    char buf[8192];
    ssize_t n;
    while (in >= 0 && out >= 0 && (n = read(in, buf, sizeof buf)) > 0)
        if (write(out, buf, (size_t)n) != n) break;
    if (in >= 0) close(in);
    if (out >= 0) close(out);
}

extern void (*jvm_jit_at_end)(void);
void jvm_jit_write_map(void (*put)(const char *text, size_t len));
void jvm_jit_write_code(void (*put)(const char *text, size_t len));

static int map_fd = -1;
static void put_map(const char *text, size_t len) {
    if (write(map_fd, text, len) < 0) {}
}

static void finish(void) {
    if (out_fd < 0) return;
    struct itimerval off = {0};
    setitimer(ITIMER_PROF, &off, NULL);
    flush();
    close(out_fd);
    out_fd = -1;
    copy_maps();
    // The compiled methods, so samples in compiled code name their method and instruction.
    char jit_path[sizeof maps_path];
    strcpy(jit_path, maps_path);
    strcpy(jit_path + strlen(jit_path) - 5, ".jit");
    map_fd = open(jit_path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (map_fd >= 0) {
        jvm_jit_write_map(put_map);
        close(map_fd);
    }
    strcpy(jit_path + strlen(jit_path) - 4, ".code");
    map_fd = open(jit_path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (map_fd >= 0) {
        jvm_jit_write_code(put_map);
        close(map_fd);
    }
}

// A crash while profiling says where it was, so a fault the sampler causes is not mistaken for the VM's.
static void hex(char *out, uint64_t v) {
    for (int i = 15; i >= 0; i--, v >>= 4) out[i] = "0123456789abcdef"[v & 15];
}

static void on_segv(int sig, siginfo_t *info, void *context) {
    const mcontext_t *m = &((const ucontext_t *)context)->uc_mcontext;
    char line[64] = "PROFILE_FAULT rip=0000000000000000 at=0000000000000000\n";
    hex(line + 18, (uint64_t)m->gregs[REG_RIP]);
    hex(line + 38, (uint64_t)(uintptr_t)info->si_addr);
    if (write(2, line, 55) < 0) {}
    finish();
    signal(sig, SIG_DFL);
    raise(sig);
}

static void on_term(int sig) {
    finish();
    signal(sig, SIG_DFL);
    raise(sig);
}

__attribute__((constructor)) static void start(void) {
    const char *path = getenv("BLOOD_JVM_PROFILE");
    if (path == NULL || *path == 0 || strlen(path) + 6 > sizeof maps_path) return;
    out_fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (out_fd < 0) return;
    strcpy(maps_path, path);
    strcat(maps_path, ".maps");
    pthread_attr_t attr;
    void *base = NULL;
    size_t size = 0;
    if (pthread_getattr_np(pthread_self(), &attr) == 0) {
        pthread_attr_getstack(&attr, &base, &size);
        pthread_attr_destroy(&attr);
        // The main thread's stack may grow past what was mapped at start (`posix_bridge.c` raises its limit).
        stack_high = (uintptr_t)base + size;
        stack_low = stack_high > ((uintptr_t)256 << 20) ? stack_high - ((uintptr_t)256 << 20) : 0;
    }
    atexit(finish);
    jvm_jit_at_end = finish;
    // Green threads copy stacks back below the running frame, so the handler runs on a stack of its own.
    static char alt[1 << 16];
    stack_t ss = {.ss_sp = alt, .ss_size = sizeof alt, .ss_flags = 0};
    sigaltstack(&ss, NULL);
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = on_prof;
    sa.sa_flags = SA_SIGINFO | SA_RESTART | SA_ONSTACK;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGPROF, &sa, NULL);
    sa.sa_sigaction = on_segv;
    sa.sa_flags = SA_SIGINFO | SA_ONSTACK | SA_RESETHAND;
    sigaction(SIGSEGV, &sa, NULL);
    sigaction(SIGBUS, &sa, NULL);
    signal(SIGTERM, on_term);
    signal(SIGINT, on_term);
    struct itimerval every = {{0, 1000}, {0, 1000}};
    setitimer(ITIMER_PROF, &every, NULL);
}
#else
typedef int jvm_sampler_unused;
#endif
