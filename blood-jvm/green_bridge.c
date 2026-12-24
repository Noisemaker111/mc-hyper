// Stack-copying green threads for blood-jvm (`green.blood`). Every Java thread runs on this native stack below
// one base address; a suspended thread's frames are copied aside and later copied back to the same addresses.
// Blood cannot enter a new stack without a C callback that would lose the VM's services, so nothing does.
//
// Each switch takes a slice inside the VM so the Blood compiler reloads VM fields after the call.
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <ucontext.h>

typedef struct {
    ucontext_t ctx;
    unsigned char *copy;
    size_t len, cap;
    uintptr_t low;
} JvmGreen;

static __thread JvmGreen **g_slots;
static __thread size_t g_count;
static __thread uintptr_t g_base;
static __thread ucontext_t g_copier;
static __thread unsigned char *g_copier_stack;
static __thread uint32_t g_from, g_to;
static __thread volatile uint32_t g_first;

#define JVM_GREEN_COPIER_STACK ((size_t)64 << 10)

static void g_fail(const char *what) {
    fprintf(stderr, "blood-jvm green threads: %s\n", what);
    abort();
}

static JvmGreen *g_slot(uint32_t id) {
    if (id >= g_count) {
        size_t count = (size_t)id * 2 + 8;
        g_slots = realloc(g_slots, count * sizeof *g_slots);
        if (!g_slots) g_fail("out of memory");
        memset(g_slots + g_count, 0, (count - g_count) * sizeof *g_slots);
        g_count = count;
    }
    if (!g_slots[id]) g_slots[id] = calloc(1, sizeof(JvmGreen));
    if (!g_slots[id]) g_fail("out of memory");
    return g_slots[id];
}

// Runs on its own stack, so it can overwrite the thread stack.
static void g_copy_loop(void) {
    for (;;) {
        if (g_from != UINT32_MAX) {
            JvmGreen *from = g_slot(g_from);
            from->len = g_base - from->low;
            if (from->len > from->cap) {
                free(from->copy);
                from->cap = from->len + from->len / 2;
                from->copy = malloc(from->cap);
                if (!from->copy) g_fail("out of memory for a suspended stack");
            }
            memcpy(from->copy, (void *)from->low, from->len);
        }
        JvmGreen *to = g_slot(g_to);
        memcpy((void *)to->low, to->copy, to->len);
        swapcontext(&g_copier, &to->ctx);
    }
}

static __attribute__((noinline)) void g_transfer(uint32_t from, uint32_t to) {
    JvmGreen *f = g_slot(from);
    volatile char probe = 0;
    // Below every live byte of this frame and of swapcontext's.
    f->low = ((uintptr_t)&probe - 1024) & ~(uintptr_t)15;
    g_from = from;
    g_to = to;
    swapcontext(&f->ctx, &g_copier);
}

// Frames below the caller's stack pointer belong to threads; the caller's frame and above are shared.
__attribute__((noinline)) void jvm_green_base(uint64_t *vm, size_t n) {
    (void)n;
    ++*vm;
    g_base = (uintptr_t)__builtin_frame_address(0) + 2 * sizeof(void *);
    if (!g_copier_stack) {
        g_copier_stack = malloc(JVM_GREEN_COPIER_STACK);
        if (!g_copier_stack) g_fail("out of memory");
    }
    getcontext(&g_copier);
    g_copier.uc_stack.ss_sp = g_copier_stack;
    g_copier.uc_stack.ss_size = JVM_GREEN_COPIER_STACK;
    g_copier.uc_link = NULL;
    makecontext(&g_copier, g_copy_loop, 0);
}

// Save the running code as `from` and resume `to`.
__attribute__((noinline)) void jvm_green_switch(uint64_t *vm, size_t n, uint32_t from, uint32_t to) {
    (void)n;
    ++*vm;
    g_first = 0;
    g_transfer(from, to);
}

// Record the caller as `self`, then return 1 to run a new thread's body. Returns 0 when a later switch
// resumes `self`.
__attribute__((noinline)) uint32_t jvm_green_start(uint64_t *vm, size_t n, uint32_t self) {
    (void)n;
    ++*vm;
    // A scheduler inlined into the base frame would share its locals between threads.
    if ((uintptr_t)__builtin_frame_address(0) + 2 * sizeof(void *) >= g_base) g_fail("scheduler has no frame of its own");
    g_first = 1;
    g_transfer(self, self);
    uint32_t first = g_first;
    g_first = 0;
    return first;
}

// Resume `to`, discarding the running thread.
void jvm_green_exit(uint64_t *vm, size_t n, uint32_t to) {
    (void)n;
    ++*vm;
    g_first = 0;
    g_from = UINT32_MAX;
    g_to = to;
    setcontext(&g_copier);
    g_fail("could not leave a finished thread");
}

// Free a finished or abandoned thread's saved stack.
void jvm_green_drop(uint32_t id) {
    if (id < g_count && g_slots[id]) {
        free(g_slots[id]->copy);
        free(g_slots[id]);
        g_slots[id] = NULL;
    }
}

// Wall clock in milliseconds, for `LockSupport.parkUntil`.
int64_t jvm_green_wall_ms(void) {
    struct timespec now;
    clock_gettime(CLOCK_REALTIME, &now);
    return (int64_t)now.tv_sec * 1000 + now.tv_nsec / 1000000;
}

int64_t jvm_green_wall_ns(void) {
    struct timespec now;
    clock_gettime(CLOCK_REALTIME, &now);
    return (int64_t)now.tv_sec * 1000000000 + now.tv_nsec;
}

// Every Java thread waits on the clock: sleep until the first of them is due.
void jvm_green_idle_ns(uint64_t ns) {
    struct timespec wait = {(time_t)(ns / 1000000000ULL), (long)(ns % 1000000000ULL)};
    nanosleep(&wait, NULL);
}
