// Windows side of `green_bridge.c`: the same stack-copying green threads, with `RtlCaptureContext` and
// `RtlRestoreContext` in place of `ucontext`. There is no copier stack: before a suspended thread's frames are
// copied back, the running code moves its own stack pointer below them.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <malloc.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Declared here: <intrin.h> brings inline assembly, which a Blood dependency's C may not contain.
void *_AddressOfReturnAddress(void);
#pragma intrinsic(_AddressOfReturnAddress)

typedef struct {
    CONTEXT ctx;
    unsigned char *copy;
    size_t len, cap;
    uintptr_t low;
    volatile int resumed;
    // Above every live frame of a sunk thread, 0 for one that is not.
    uintptr_t top;
} JvmGreen;

// One per VM: its threads by slot, and where its sunk threads' frames start (`green_bridge.c`).
typedef struct {
    JvmGreen **slots;
    size_t count;
    uintptr_t floor;
} JvmGreenSpace;

// Under Windows' 1 MB default main stack.
#define JVM_GREEN_HEADROOM ((uintptr_t)256 << 10)
#define JVM_GREEN_MARGIN ((uintptr_t)8 << 10)
// Above any one frame of the thread body, which the compiler may inline into the function that sinks it.
#define JVM_GREEN_DEPTH ((uintptr_t)48 << 10)

static __declspec(thread) JvmGreenSpace *g_space;
static __declspec(thread) uintptr_t g_base;
static __declspec(thread) volatile uint32_t g_first;
// Where the last level of a sinking thread called from.
static __declspec(thread) uintptr_t g_level;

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
    if (!s->slots[id]) {
        // CONTEXT must be 16-byte aligned.
        s->slots[id] = _aligned_malloc(sizeof(JvmGreen), 16);
        if (!s->slots[id]) g_fail("out of memory");
        memset(s->slots[id], 0, sizeof(JvmGreen));
    }
    return s->slots[id];
}

// Runs below every byte it writes.
static __declspec(noinline) void g_copy_in(JvmGreen *to) {
    memcpy((void *)to->low, to->copy, to->len);
    RtlRestoreContext(&to->ctx, NULL);
    g_fail("could not resume a thread");
}

static __declspec(noinline) void g_land(JvmGreen *to) {
    volatile char here = 0;
    size_t need = 64;
    if ((uintptr_t)&here + 8192 > to->low) need += (uintptr_t)&here + 8192 - to->low;
    volatile char *below = _alloca(need);
    below[0] = here;
    g_copy_in(to);
}

// Not optimized: every local stays in its own stack slot, which the saved copy preserves.
static __declspec(noinline) __attribute__((optnone)) void g_transfer(uint32_t from, uint32_t to) {
    JvmGreen *f = g_slot(from);
    JvmGreen *t = g_slot(to);
    volatile char probe = 0;
    // Below every live byte of this frame and of its callees' home space.
    f->low = ((uintptr_t)&probe - 1024) & ~(uintptr_t)15;
    f->resumed = 0;
    RtlCaptureContext(&f->ctx);
    if (f->resumed) return;
    f->resumed = 1;
    f->len = (f->top ? f->top : g_base) - f->low;
    if (f->len > f->cap) {
        free(f->copy);
        f->cap = f->len + f->len / 2;
        f->copy = malloc(f->cap);
        if (!f->copy) g_fail("out of memory for a suspended stack");
    }
    memcpy(f->copy, (void *)f->low, f->len);
    g_land(t);
}

// Frames below the caller's stack pointer belong to threads; the caller's frame and above are shared.
uint64_t jvm_green_space(void) {
    JvmGreenSpace *s = calloc(1, sizeof *s);
    if (!s) g_fail("out of memory");
    return (uint64_t)(uintptr_t)s;
}

__declspec(noinline) void jvm_green_base(uint64_t *vm, size_t n, uint64_t space) {
    (void)n;
    ++*vm;
    g_space = (JvmGreenSpace *)(uintptr_t)space;
    g_base = (uintptr_t)_AddressOfReturnAddress() + sizeof(void *);
    if (g_space->floor && g_base < g_space->floor + 4 * JVM_GREEN_MARGIN)
        g_fail("a host call is too deep in the stack to run beside the threads of an earlier one");
}

// Whether the caller, the body of new thread `self`, is far enough down for its frames to outlive this call.
__declspec(noinline) uint32_t jvm_green_sunk(uint64_t *vm, size_t n, uint32_t self) {
    (void)n;
    ++*vm;
    if (!g_space->floor) g_space->floor = (g_base - JVM_GREEN_HEADROOM) & ~(uintptr_t)15;
    // Above the caller's home space, which this call may still write.
    uintptr_t here = (uintptr_t)_AddressOfReturnAddress() + 5 * sizeof(void *);
    if (here >= g_space->floor - JVM_GREEN_DEPTH) {
        g_level = here;
        return 0;
    }
    // The level above is never returned to, so only what lies under its call is alive: the caller's own frame on.
    g_slot(self)->top = g_level > here && g_level <= g_space->floor ? g_level : g_space->floor;
    return 1;
}

// Save the running code as `from` and resume `to`.
__declspec(noinline) void jvm_green_switch(uint64_t *vm, size_t n, uint32_t from, uint32_t to) {
    (void)n;
    ++*vm;
    g_first = 0;
    g_transfer(from, to);
}

// Record the caller as `self`, then return 1 to run a new thread's body. Returns 0 when a later switch
// resumes `self`.
__declspec(noinline) uint32_t jvm_green_start(uint64_t *vm, size_t n, uint32_t self) {
    (void)n;
    ++*vm;
    // A scheduler inlined into the base frame would share its locals between threads.
    if ((uintptr_t)_AddressOfReturnAddress() + sizeof(void *) >= g_base) g_fail("scheduler has no frame of its own");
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
    g_land(g_slot(to));
    g_fail("could not leave a finished thread");
}

// Free a finished or abandoned thread's saved stack.
void jvm_green_drop(uint64_t space, uint32_t id) {
    JvmGreenSpace *s = (JvmGreenSpace *)(uintptr_t)space;
    if (id < s->count && s->slots[id]) {
        free(s->slots[id]->copy);
        _aligned_free(s->slots[id]);
        s->slots[id] = NULL;
    }
}

static int64_t wall_ticks(void) {
    FILETIME t;
    GetSystemTimePreciseAsFileTime(&t);
    return (int64_t)(((uint64_t)t.dwHighDateTime << 32) | t.dwLowDateTime) - 116444736000000000LL;
}

// Wall clock in milliseconds, for `LockSupport.parkUntil`.
int64_t jvm_green_wall_ms(void) { return wall_ticks() / 10000; }
int64_t jvm_green_wall_ns(void) { return wall_ticks() * 100; }

// Every Java thread waits on the clock: sleep until the first of them is due.
void jvm_green_idle_ns(uint64_t ns) {
    static __declspec(thread) HANDLE timer;
    if (!timer) timer = CreateWaitableTimerExW(NULL, NULL, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    if (!timer) g_fail("no high-resolution timer");
    LARGE_INTEGER due;
    due.QuadPart = -(int64_t)(ns / 100 + 1);
    if (SetWaitableTimer(timer, &due, 0, NULL, NULL, FALSE)) WaitForSingleObject(timer, INFINITE);
}
