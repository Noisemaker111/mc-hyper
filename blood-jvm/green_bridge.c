// Stack-copying green threads for blood-jvm (`green.blood`). Every Java thread runs on this native stack below
// one base address; a suspended thread's frames are copied aside and later copied back to the same addresses.
// A VM whose threads outlive the host call that started them (a "sunk" thread) puts their frames below a floor
// that every later call stays above, so another call's frames are never overwritten.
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
    // Above every live frame of a sunk thread, 0 for one that is not.
    uintptr_t top;
} JvmGreen;

// One per VM: its threads by slot, and where its sunk threads' frames start.
typedef struct {
    JvmGreen **slots;
    size_t count;
    uintptr_t floor;
} JvmGreenSpace;

// How far under the first call's frames sunk threads start, and how far a frame must be under that to count.
#define JVM_GREEN_HEADROOM ((uintptr_t)1 << 20)
#define JVM_GREEN_MARGIN ((uintptr_t)16 << 10)
// Above any one frame of the thread body, which the compiler may inline into the function that sinks it.
#define JVM_GREEN_DEPTH ((uintptr_t)192 << 10)

static __thread JvmGreenSpace *g_space;
static __thread uintptr_t g_base;
static __thread ucontext_t g_copier;
static __thread unsigned char *g_copier_stack;
static __thread uint32_t g_from, g_to;
static __thread volatile uint32_t g_first;
// Where the last level of a sinking thread called from.
static __thread uintptr_t g_level;

#define JVM_GREEN_COPIER_STACK ((size_t)64 << 10)

static void g_fail(const char *what) {
    fprintf(stderr, "blood-jvm green threads: %s\n", what);
    abort();
}

static JvmGreen *g_slot(uint32_t id) {
    JvmGreenSpace *s = g_space;
    if (id >= s->count) {
        size_t count = (size_t)id * 2 + 8;
        s->slots = realloc(s->slots, count * sizeof *s->slots);
        if (!s->slots) g_fail("out of memory");
        memset(s->slots + s->count, 0, (count - s->count) * sizeof *s->slots);
        s->count = count;
    }
    if (!s->slots[id]) s->slots[id] = calloc(1, sizeof(JvmGreen));
    if (!s->slots[id]) g_fail("out of memory");
    return s->slots[id];
}

// Runs on its own stack, so it can overwrite the thread stack.
static void g_copy_loop(void) {
    for (;;) {
        if (g_from != UINT32_MAX) {
            JvmGreen *from = g_slot(g_from);
            from->len = (from->top ? from->top : g_base) - from->low;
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

uint64_t jvm_green_space(void) {
    JvmGreenSpace *s = calloc(1, sizeof *s);
    if (!s) g_fail("out of memory");
    return (uint64_t)(uintptr_t)s;
}

// Frames below the caller's stack pointer belong to threads; the caller's frame and above are shared.
__attribute__((noinline)) void jvm_green_base(uint64_t *vm, size_t n, uint64_t space) {
    (void)n;
    ++*vm;
    g_space = (JvmGreenSpace *)(uintptr_t)space;
    g_base = (uintptr_t)__builtin_frame_address(0) + 2 * sizeof(void *);
    if (g_space->floor && g_base < g_space->floor + 4 * JVM_GREEN_MARGIN)
        g_fail("a host call is too deep in the stack to run beside the threads of an earlier one");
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

// Whether the caller, the body of new thread `self`, is far enough down for its frames to outlive this call.
__attribute__((noinline)) uint32_t jvm_green_sunk(uint64_t *vm, size_t n, uint32_t self) {
    (void)n;
    ++*vm;
    if (!g_space->floor) g_space->floor = (g_base - JVM_GREEN_HEADROOM) & ~(uintptr_t)15;
    uintptr_t here = (uintptr_t)__builtin_frame_address(0) + 2 * sizeof(void *);
    if (here >= g_space->floor - JVM_GREEN_DEPTH) {
        g_level = here;
        return 0;
    }
    // The level above is never returned to, so only what lies under its call is alive: the caller's own frame on.
    g_slot(self)->top = g_level > here && g_level <= g_space->floor ? g_level : g_space->floor;
    return 1;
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
void jvm_green_drop(uint64_t space, uint32_t id) {
    JvmGreenSpace *s = (JvmGreenSpace *)(uintptr_t)space;
    if (id < s->count && s->slots[id]) {
        free(s->slots[id]->copy);
        free(s->slots[id]);
        s->slots[id] = NULL;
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
