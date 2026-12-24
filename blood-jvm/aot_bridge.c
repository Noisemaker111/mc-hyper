// Dynamic AOT shared-library loader (`dlopen`/`dlsym`) + zero-overhead direct call
// + reentrant 64-slot stackful fiber pool for `VmHostCtx` callbacks in `blood-jvm`.
#define _GNU_SOURCE
#include <stdio.h>
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#define aot_dlopen(path) ((void *)LoadLibraryA(path))
#define aot_dlsym(handle, name) ((void *)GetProcAddress((HMODULE)(handle), name))
#define aot_dlclose(handle) (FreeLibrary((HMODULE)(handle)) ? 0 : -1)
#else
#include <dlfcn.h>
#define aot_dlopen(path) dlopen(path, RTLD_NOW | RTLD_LOCAL)
#define aot_dlsym(handle, name) dlsym(handle, name)
#define aot_dlclose(handle) dlclose(handle)
#endif
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* Blood builds a dependency's C (the client's copy of this file) without inline assembly: that build switches
 * fibers with ucontext, or with Windows fibers. */
#if defined(__x86_64__) && defined(__linux__) && __has_extension(gnu_asm)
#define AOT_ASM_SWITCH 1
#elif !defined(_WIN32)
#include <ucontext.h>
#endif

#define AOT_MAX_FIBERS 64
#define AOT_FIBER_STACK_SIZE (512 * 1024)
#define AOT_MAX_ARGS 64

typedef uint64_t (*aot_host_dispatch_fn)(
    uint64_t ctx,
    uint32_t op,
    uint32_t a0,
    uint32_t a1,
    uint64_t v0,
    const uint64_t *extra_args,
    uint32_t extra_argc
);

typedef struct VmHostCtx {
    aot_host_dispatch_fn dispatch;
    uint32_t has_exception;
    uint32_t _pad;
} VmHostCtx;

typedef uint64_t (*aot_reg6_fn)(uint64_t ctx, uint64_t a0, uint64_t a1, uint64_t a2, uint64_t a3, uint64_t a4, uint64_t a5);
typedef uint64_t (*aot_slice_fn)(uint64_t ctx, const uint64_t *args, size_t len);

typedef struct AotFiber {
    VmHostCtx ctx; // MUST be first field so `(uintptr_t)&f->ctx == (uintptr_t)f`
    int32_t in_use;
    int32_t done;
    int32_t is_slice;
    uint32_t argc;
    uint64_t target_fp;
    uint64_t args[AOT_MAX_ARGS];
    uint64_t ret_val;

    // Pending host request
    uint32_t req_op;
    uint32_t req_a0;
    uint32_t req_a1;
    uint64_t req_v0;
    uint32_t req_extra_argc;
    uint64_t req_extra[AOT_MAX_ARGS];
    uint64_t resp;

    uint8_t *stack;
#ifdef AOT_ASM_SWITCH
    void *host_sp;
    void *aot_sp;
#elif defined(_WIN32)
    void *host_fiber;
    void *aot_fiber;
#else
    ucontext_t host_uc;
    ucontext_t aot_uc;
#endif
} AotFiber;

static AotFiber g_fibers[AOT_MAX_FIBERS];

#ifdef AOT_ASM_SWITCH
__attribute__((naked, noinline))
static void aot_ctx_switch(void **save_sp, void *load_sp) {
    __asm__ volatile(
        "pushq %%rbx\n\t"
        "pushq %%rbp\n\t"
        "pushq %%r12\n\t"
        "pushq %%r13\n\t"
        "pushq %%r14\n\t"
        "pushq %%r15\n\t"
        "movq %%rsp, (%%rdi)\n\t"
        "movq %%rsi, %%rsp\n\t"
        "popq %%r15\n\t"
        "popq %%r14\n\t"
        "popq %%r13\n\t"
        "popq %%r12\n\t"
        "popq %%rbp\n\t"
        "popq %%rbx\n\t"
        "ret\n\t"
        ::: "memory"
    );
}

static void aot_fiber_entry(int32_t fid) __attribute__((used));

__attribute__((naked, noinline))
static void aot_fiber_trampoline(void) {
    __asm__ volatile(
        "movl %%r12d, %%edi\n\t"
        "call aot_fiber_entry\n\t"
        "ud2\n\t"
        ::: "memory"
    );
}
#elif defined(_WIN32)
static void aot_fiber_entry(int32_t fid);
static void CALLBACK aot_win_trampoline(void *fid) {
    aot_fiber_entry((int32_t)(intptr_t)fid);
}
#else
static int32_t g_active_start_fid = 0;
static void aot_fiber_entry(int32_t fid);
static void aot_ucontext_trampoline(void) {
    aot_fiber_entry(g_active_start_fid);
}
#endif

static uint64_t aot_fiber_dispatch(
    uint64_t ctx_raw,
    uint32_t op,
    uint32_t a0,
    uint32_t a1,
    uint64_t v0,
    const uint64_t *extra_args,
    uint32_t extra_argc
) {
    AotFiber *f = (AotFiber *)(uintptr_t)ctx_raw;
    f->req_op = op;
    f->req_a0 = a0;
    f->req_a1 = a1;
    f->req_v0 = v0;
    uint32_t n = extra_argc > AOT_MAX_ARGS ? AOT_MAX_ARGS : extra_argc;
    f->req_extra_argc = n;
    for (uint32_t i = 0; i < n; i++) {
        f->req_extra[i] = extra_args[i];
    }
#ifdef AOT_ASM_SWITCH
    aot_ctx_switch(&f->aot_sp, f->host_sp);
#elif defined(_WIN32)
    SwitchToFiber(f->host_fiber);
#else
    swapcontext(&f->aot_uc, &f->host_uc);
#endif
    return f->resp;
}

static void aot_fiber_entry(int32_t fid) {
    AotFiber *f = &g_fibers[fid];
    uint64_t ctx_raw = (uint64_t)(uintptr_t)&f->ctx;
    if (f->is_slice) {
        aot_slice_fn fn = (aot_slice_fn)(uintptr_t)f->target_fp;
        f->ret_val = fn(ctx_raw, f->args, (size_t)f->argc);
    } else {
        aot_reg6_fn fn = (aot_reg6_fn)(uintptr_t)f->target_fp;
        f->ret_val = fn(ctx_raw, f->args[0], f->args[1], f->args[2], f->args[3], f->args[4], f->args[5]);
    }
    f->done = 1;
#ifdef AOT_ASM_SWITCH
    aot_ctx_switch(&f->aot_sp, f->host_sp);
#elif defined(_WIN32)
    SwitchToFiber(f->host_fiber);
#else
    swapcontext(&f->aot_uc, &f->host_uc);
#endif
}

// ── Dynamic Library Loader (`dlopen` / `dlsym` / `dlclose`) ─────────────────

/* One observation line of `mmt dev oracle diff-trace`, on stderr. */
void jvm_aot_trace_line(const uint8_t *line, size_t len) {
    fwrite(line, 1, len, stderr);
    fputc('\n', stderr);
}

uint64_t jvm_aot_dlopen(const uint8_t *path, size_t len) {
    char *buf = (char *)malloc(len + 1);
    if (!buf) return 0ULL;
    memcpy(buf, path, len);
    buf[len] = '\0';
    void *h = aot_dlopen(buf);
    free(buf);
    if (!h) return 0ULL;

    // Initialize Blood cdylib runtime on this thread and run lowered <clinit> statics once
    void (*enter_fn)(void) = (void (*)(void))aot_dlsym(h, "blood_thread_enter");
    if (enter_fn) enter_fn();
    uint32_t (*init_statics_fn)(void) = (uint32_t (*)(void))aot_dlsym(h, "aot_init_statics");
    if (init_statics_fn) (void)init_statics_fn();

    return (uint64_t)(uintptr_t)h;
}

uint64_t jvm_aot_dlsym(uint64_t handle, const uint8_t *sym, size_t len) {
    if (!handle) return 0ULL;
    char *buf = (char *)malloc(len + 1);
    if (!buf) return 0ULL;
    memcpy(buf, sym, len);
    buf[len] = '\0';
    void *p = aot_dlsym((void *)(uintptr_t)handle, buf);
    free(buf);
    return (uint64_t)(uintptr_t)p;
}

int32_t jvm_aot_dlclose(uint64_t handle) {
    if (!handle) return 0;
    void *h = (void *)(uintptr_t)handle;
    void (*leave_fn)(void) = (void (*)(void))aot_dlsym(h, "blood_thread_leave");
    if (leave_fn) leave_fn();
    return aot_dlclose(h);
}

// ── Zero-Overhead Direct Native Call Paths (Pure AOT Methods) ───────────────

uint64_t jvm_aot_call_direct_reg6(
    uint64_t fp,
    uint64_t a0,
    uint64_t a1,
    uint64_t a2,
    uint64_t a3,
    uint64_t a4,
    uint64_t a5
) {
    aot_reg6_fn fn = (aot_reg6_fn)(uintptr_t)fp;
    return fn(0ULL, a0, a1, a2, a3, a4, a5);
}

uint64_t jvm_aot_call_direct_slice(uint64_t fp, const uint64_t *args, size_t len) {
    aot_slice_fn fn = (aot_slice_fn)(uintptr_t)fp;
    return fn(0ULL, args, len);
}

// ── Reentrant Fiber Pool (VmHostCtx Bridged AOT Methods) ────────────────────

int32_t jvm_aot_fiber_alloc(void) {
    for (int32_t i = 0; i < AOT_MAX_FIBERS; i++) {
        if (!g_fibers[i].in_use) {
            g_fibers[i].in_use = 1;
#ifndef _WIN32
            if (!g_fibers[i].stack) {
                void *mem = NULL;
                if (posix_memalign(&mem, 16, AOT_FIBER_STACK_SIZE) != 0) {
                    g_fibers[i].in_use = 0;
                    return -1;
                }
                g_fibers[i].stack = (uint8_t *)mem;
            }
#endif
            return i;
        }
    }
    return -1;
}

void jvm_aot_fiber_free(int32_t fid) {
    if (fid >= 0 && fid < AOT_MAX_FIBERS) {
        g_fibers[fid].in_use = 0;
    }
}

static int32_t aot_fiber_launch(int32_t fid) {
    AotFiber *f = &g_fibers[fid];
    f->ctx.dispatch = aot_fiber_dispatch;
    f->ctx.has_exception = 0u;
    f->ctx._pad = 0u;
    f->done = 0;
    f->ret_val = 0ULL;
    f->req_op = 0u;
    f->req_extra_argc = 0u;

#ifdef AOT_ASM_SWITCH
    uintptr_t top_addr = ((uintptr_t)(f->stack + AOT_FIBER_STACK_SIZE)) & ~(uintptr_t)15;
    uint64_t *top = (uint64_t *)top_addr;
    top[-1] = (uint64_t)(uintptr_t)aot_fiber_trampoline; // popped by ret -> rsp == top (16B aligned!)
    top[-2] = 0ULL;                                      // rbx
    top[-3] = 0ULL;                                      // rbp
    top[-4] = (uint64_t)(uint32_t)fid;                   // r12 -> passed as edi to aot_fiber_entry
    top[-5] = 0ULL;                                      // r13
    top[-6] = 0ULL;                                      // r14
    top[-7] = 0ULL;                                      // r15
    f->aot_sp = (void *)&top[-7];
    aot_ctx_switch(&f->host_sp, f->aot_sp);
#elif defined(_WIN32)
    f->host_fiber = IsThreadAFiber() ? GetCurrentFiber() : ConvertThreadToFiber(NULL);
    // A finished fiber never returns from its entry, so the slot's last one is deleted here.
    if (f->aot_fiber) DeleteFiber(f->aot_fiber);
    f->aot_fiber = CreateFiber(AOT_FIBER_STACK_SIZE, aot_win_trampoline, (void *)(intptr_t)fid);
    if (!f->host_fiber || !f->aot_fiber) {
        fprintf(stderr, "blood-jvm: could not create an AOT fiber (%lu)\n", GetLastError());
        abort();
    }
    SwitchToFiber(f->aot_fiber);
#else
    g_active_start_fid = fid;
    getcontext(&f->aot_uc);
    f->aot_uc.uc_stack.ss_sp = f->stack;
    f->aot_uc.uc_stack.ss_size = AOT_FIBER_STACK_SIZE;
    f->aot_uc.uc_link = NULL;
    makecontext(&f->aot_uc, aot_ucontext_trampoline, 0);
    swapcontext(&f->host_uc, &f->aot_uc);
#endif
    return f->done;
}

int32_t jvm_aot_fiber_start_reg6(
    int32_t fid,
    uint64_t fp,
    uint64_t a0,
    uint64_t a1,
    uint64_t a2,
    uint64_t a3,
    uint64_t a4,
    uint64_t a5
) {
    if (fid < 0 || fid >= AOT_MAX_FIBERS) return 1;
    AotFiber *f = &g_fibers[fid];
    f->target_fp = fp;
    f->is_slice = 0;
    f->argc = 6u;
    f->args[0] = a0;
    f->args[1] = a1;
    f->args[2] = a2;
    f->args[3] = a3;
    f->args[4] = a4;
    f->args[5] = a5;
    return aot_fiber_launch(fid);
}

int32_t jvm_aot_fiber_start_slice(int32_t fid, uint64_t fp, const uint64_t *args, size_t len) {
    if (fid < 0 || fid >= AOT_MAX_FIBERS) return 1;
    AotFiber *f = &g_fibers[fid];
    f->target_fp = fp;
    f->is_slice = 1;
    uint32_t n = len > AOT_MAX_ARGS ? AOT_MAX_ARGS : (uint32_t)len;
    f->argc = n;
    for (uint32_t i = 0; i < n; i++) {
        f->args[i] = args[i];
    }
    return aot_fiber_launch(fid);
}

int32_t jvm_aot_fiber_resume(int32_t fid, uint64_t resp, uint32_t set_exc) {
    if (fid < 0 || fid >= AOT_MAX_FIBERS) return 1;
    AotFiber *f = &g_fibers[fid];
    f->resp = resp;
    if (set_exc == 1u) {
        f->ctx.has_exception = 1u;
    } else if (set_exc == 2u) {
        f->ctx.has_exception = 0u;
    }
#ifdef AOT_ASM_SWITCH
    aot_ctx_switch(&f->host_sp, f->aot_sp);
#elif defined(_WIN32)
    f->host_fiber = GetCurrentFiber();
    SwitchToFiber(f->aot_fiber);
#else
    swapcontext(&f->host_uc, &f->aot_uc);
#endif
    return f->done;
}

uint32_t jvm_aot_fiber_req_op(int32_t fid) { return g_fibers[fid].req_op; }
uint32_t jvm_aot_fiber_req_a0(int32_t fid) { return g_fibers[fid].req_a0; }
uint32_t jvm_aot_fiber_req_a1(int32_t fid) { return g_fibers[fid].req_a1; }
uint64_t jvm_aot_fiber_req_v0(int32_t fid) { return g_fibers[fid].req_v0; }
uint32_t jvm_aot_fiber_req_extra_argc(int32_t fid) { return g_fibers[fid].req_extra_argc; }
uint64_t jvm_aot_fiber_req_extra_at(int32_t fid, uint32_t idx) {
    return idx < AOT_MAX_ARGS ? g_fibers[fid].req_extra[idx] : 0ULL;
}
uint64_t jvm_aot_fiber_ret(int32_t fid) { return g_fibers[fid].ret_val; }
uint32_t jvm_aot_fiber_has_exc(int32_t fid) { return g_fibers[fid].ctx.has_exception; }

/* ── Off-heap memory: the addresses Java holds are real ones, so native libraries read the same bytes. ── */

static void *mem_at(uint64_t address) {
    if (address < 4096) {
        fprintf(stderr, "blood-jvm: off-heap access at invalid address 0x%llx\n", (unsigned long long)address);
        abort();
    }
    return (void *)(uintptr_t)address;
}

uint64_t jvm_aot_mem_alloc(uint64_t size) { return (uint64_t)(uintptr_t)calloc(1, size ? size : 1); }
uint64_t jvm_aot_mem_realloc(uint64_t address, uint64_t size) {
    return (uint64_t)(uintptr_t)realloc((void *)(uintptr_t)address, size ? size : 1);
}
void jvm_aot_mem_free(uint64_t address) { free((void *)(uintptr_t)address); }
/* `width` bytes, little-endian, at any alignment. */
uint64_t jvm_aot_mem_peek(uint64_t address, uint32_t width) {
    uint64_t v = 0;
    memcpy(&v, mem_at(address), width > 8 ? 8 : width);
    return v;
}
void jvm_aot_mem_poke(uint64_t address, uint32_t width, uint64_t value) {
    memcpy(mem_at(address), &value, width > 8 ? 8 : width);
}
void jvm_aot_mem_set(uint64_t address, uint64_t len, uint8_t value) {
    if (len) memset(mem_at(address), value, len);
}
void jvm_aot_mem_copy(uint64_t from, uint64_t to, uint64_t len) {
    if (len) memmove(mem_at(to), mem_at(from), len);
}
void jvm_aot_mem_write(uint64_t address, const uint8_t *from, size_t len) {
    if (len) memcpy(mem_at(address), from, len);
}
void jvm_aot_mem_read(uint64_t address, uint8_t *to, size_t len) {
    if (len) memcpy(to, mem_at(address), len);
}
