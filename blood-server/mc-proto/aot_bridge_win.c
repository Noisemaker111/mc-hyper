// Native Windows x64 AOT shared-library loader (`LoadLibraryA`/`GetProcAddress`) +
// zero-overhead direct call + reentrant 64-slot Win32 Fiber pool for `VmHostCtx`
// callbacks in `mchyper-blood.exe` (matching `blood-jvm/aot_bridge.c` 1:1).
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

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

typedef uint64_t (*aot_reg6_fn)(
    uint64_t ctx,
    uint64_t a0,
    uint64_t a1,
    uint64_t a2,
    uint64_t a3,
    uint64_t a4,
    uint64_t a5
);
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

    LPVOID host_fiber;
    LPVOID aot_fiber;
} AotFiber;

static AotFiber g_fibers[AOT_MAX_FIBERS];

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
    SwitchToFiber(f->host_fiber);
    return f->resp;
}

static VOID WINAPI aot_win_fiber_entry(LPVOID param) {
    int32_t fid = (int32_t)(uintptr_t)param;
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
    SwitchToFiber(f->host_fiber);
}

// ── Dynamic Library Loader (`LoadLibraryA` / `GetProcAddress` / `FreeLibrary`) ──

uint64_t jvm_aot_dlopen(const uint8_t *path, size_t len) {
    char *buf = (char *)malloc(len + 1);
    if (!buf) return 0ULL;
    memcpy(buf, path, len);
    buf[len] = '\0';
    HMODULE h = LoadLibraryA(buf);
    free(buf);
    if (!h) return 0ULL;

    void (*enter_fn)(void) = (void (*)(void))GetProcAddress(h, "blood_thread_enter");
    if (enter_fn) enter_fn();
    uint32_t (*init_statics_fn)(void) = (uint32_t (*)(void))GetProcAddress(h, "aot_init_statics");
    if (init_statics_fn) (void)init_statics_fn();

    return (uint64_t)(uintptr_t)h;
}

uint64_t jvm_aot_dlsym(uint64_t handle, const uint8_t *sym, size_t len) {
    if (!handle) return 0ULL;
    char *buf = (char *)malloc(len + 1);
    if (!buf) return 0ULL;
    memcpy(buf, sym, len);
    buf[len] = '\0';
    FARPROC p = GetProcAddress((HMODULE)(uintptr_t)handle, buf);
    free(buf);
    return (uint64_t)(uintptr_t)p;
}

int32_t jvm_aot_dlclose(uint64_t handle) {
    if (!handle) return 0;
    HMODULE h = (HMODULE)(uintptr_t)handle;
    void (*leave_fn)(void) = (void (*)(void))GetProcAddress(h, "blood_thread_leave");
    if (leave_fn) leave_fn();
    return FreeLibrary(h) ? 0 : -1;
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

// ── Reentrant Win32 Fiber Pool (VmHostCtx Bridged AOT Methods) ──────────────

int32_t jvm_aot_fiber_alloc(void) {
    for (int32_t i = 0; i < AOT_MAX_FIBERS; i++) {
        if (!g_fibers[i].in_use) {
            g_fibers[i].in_use = 1;
            return i;
        }
    }
    return -1;
}

void jvm_aot_fiber_free(int32_t fid) {
    if (fid >= 0 && fid < AOT_MAX_FIBERS) {
        if (g_fibers[fid].aot_fiber) {
            DeleteFiber(g_fibers[fid].aot_fiber);
            g_fibers[fid].aot_fiber = NULL;
        }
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

    if (f->aot_fiber) {
        DeleteFiber(f->aot_fiber);
        f->aot_fiber = NULL;
    }
    f->host_fiber = IsThreadAFiber() ? GetCurrentFiber() : ConvertThreadToFiber(NULL);
    if (!f->host_fiber) {
        f->done = 1;
        return 1;
    }
    f->aot_fiber = CreateFiber(AOT_FIBER_STACK_SIZE, aot_win_fiber_entry, (LPVOID)(uintptr_t)(uint32_t)fid);
    if (!f->aot_fiber) {
        f->done = 1;
        return 1;
    }
    SwitchToFiber(f->aot_fiber);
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
    if (f->aot_fiber) {
        SwitchToFiber(f->aot_fiber);
    }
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
