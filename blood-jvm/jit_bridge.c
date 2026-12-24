/* Executable memory and entry for the baseline compiler (`jit_compile.blood` writes the x86-64 code).
 * Code pages are writable or executable, never both. One OS thread runs the VM, so no compiled frame is live
 * while a method is installed. */
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(__x86_64__) || defined(_M_X64)
#define JIT_X64 1
#if defined(_WIN32)
#include <windows.h>
#else
#include <sys/mman.h>
#endif
#endif

#define JIT_NONE 0xffffffffu
#define REFS 4096u

/* What compiled code knows about a reference; the layout is fixed by `jit_access.blood`. */
typedef struct {
    uint32_t id, kind;
    uint64_t len;
    const void *data;
} jit_ref;

typedef struct {
    uint64_t epoch;
    jit_ref refs[REFS];
} jit_table;

/* One table per VM, kept for the life of the process. */
uint64_t jvm_jit_table(void) { return (uint64_t)(uintptr_t)calloc(1, sizeof(jit_table)); }

static void refer(uint64_t table, uint32_t id, uint32_t kind, const void *data, size_t len) {
    ((jit_table *)(uintptr_t)table)->refs[id % REFS] = (jit_ref){id, kind, len, data};
}

#define REF(name) \
    void jvm_jit_ref_##name(uint64_t table, uint32_t id, uint32_t kind, const void *data, size_t len) { \
        refer(table, id, kind, data, len); \
    }
REF(values) REF(i8) REF(u16) REF(i16) REF(i32) REF(u32) REF(i64) REF(f32) REF(f64)

#ifdef JIT_X64
typedef uint64_t __attribute__((sysv_abi)) (*jit_entry)(void *locals, void *target, void *stack, void *top,
                                                        uint64_t *budget);

typedef struct {
    uint8_t *code;
    uint32_t *offsets;
    size_t count;
} jit_method;

/* Blocks of the method table never move, and each thread fills its own code chunk, so parallel VMs (the test
 * runner's) share nothing but the handle counter. */
#define BLOCK 1024u
static jit_method *blocks[4096];
static uint32_t method_count;
static _Thread_local uint8_t *chunk;
static _Thread_local size_t chunk_used, chunk_size;

static uint8_t *chunk_alloc(size_t n) {
#if defined(_WIN32)
    return VirtualAlloc(NULL, n, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
#else
    void *p = mmap(NULL, n, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    return p == MAP_FAILED ? NULL : p;
#endif
}

static int protect(uint8_t *p, size_t n, int exec) {
#if defined(_WIN32)
    DWORD old;
    if (!VirtualProtect(p, n, exec ? PAGE_EXECUTE_READ : PAGE_READWRITE, &old)) return 0;
    if (exec) FlushInstructionCache(GetCurrentProcess(), p, n);
    return 1;
#else
    return mprotect(p, n, exec ? PROT_READ | PROT_EXEC : PROT_READ | PROT_WRITE) == 0;
#endif
}

/* `offsets[pc]` is the native offset of the instruction at `pc`, or JIT_NONE where the interpreter runs it. */
uint32_t jvm_jit_install(const uint8_t *code, size_t n, const uint32_t *offsets, size_t count) {
    size_t need = (n + 15) & ~(size_t)15;
    if (chunk == NULL || chunk_used + need > chunk_size) {
        size_t size = need > (1u << 20) ? (need + 4095) & ~(size_t)4095 : (1u << 20);
        uint8_t *fresh = chunk_alloc(size);
        if (fresh == NULL) return 0;
        chunk = fresh;
        chunk_size = size;
        chunk_used = 0;
    } else if (!protect(chunk, chunk_size, 0)) {
        return 0;
    }
    uint8_t *at = chunk + chunk_used;
    memcpy(at, code, n);
    chunk_used += need;
    if (!protect(chunk, chunk_size, 1)) return 0;
    uint32_t *copy = malloc(count * sizeof *copy);
    if (copy == NULL) return 0;
    memcpy(copy, offsets, count * sizeof *copy);
    uint32_t slot = __atomic_fetch_add(&method_count, 1, __ATOMIC_RELAXED);
    if (slot >= BLOCK * 4096u) return 0;
    jit_method *block = __atomic_load_n(&blocks[slot / BLOCK], __ATOMIC_ACQUIRE);
    if (block == NULL) {
        jit_method *fresh = calloc(BLOCK, sizeof *fresh);
        if (fresh == NULL) return 0;
        if (__atomic_compare_exchange_n(&blocks[slot / BLOCK], &block, fresh, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            block = fresh;
        else
            free(fresh);
    }
    block[slot % BLOCK] = (jit_method){at, copy, count};
    return slot + 1;
}

uint64_t jvm_jit_addr(const uint8_t *values, size_t count) {
    (void)count;
    return (uint64_t)(uintptr_t)values;
}

/* Run compiled code from `pc` until it reaches an instruction it leaves to the interpreter, or `budget` back-edges
 * are spent. Returns `pc << 32 | sp`. Values are 16 bytes: a u32 tag, then the payload at offset 8. */
uint64_t jvm_jit_run(uint32_t handle, uint32_t pc, uint64_t locals, uint64_t stack, uint64_t sp, uint64_t table,
                     uint64_t epoch, uint64_t *state, size_t states) {
    (void)states;
    jit_method *m = &blocks[(handle - 1) / BLOCK][(handle - 1) % BLOCK];
    if (pc >= m->count || m->offsets[pc] == JIT_NONE) return (uint64_t)pc << 32 | sp;
    jit_table *t = (jit_table *)(uintptr_t)table;
    if (t->epoch != epoch) {
        memset(t->refs, 0, sizeof t->refs);
        t->epoch = epoch;
    }
    state[2] = (uint64_t)(uintptr_t)t->refs;
    uint8_t *base = (uint8_t *)(uintptr_t)stack;
    return ((jit_entry)(void *)m->code)((void *)(uintptr_t)locals, m->code + m->offsets[pc], base, base + sp * 16,
                                        state);
}
#else
uint32_t jvm_jit_install(const uint8_t *code, size_t n, const uint32_t *offsets, size_t count) {
    (void)code, (void)n, (void)offsets, (void)count;
    return 0;
}

uint64_t jvm_jit_addr(const uint8_t *values, size_t count) {
    (void)count;
    return (uint64_t)(uintptr_t)values;
}

uint64_t jvm_jit_run(uint32_t handle, uint32_t pc, uint64_t locals, uint64_t stack, uint64_t sp, uint64_t table,
                     uint64_t epoch, uint64_t *state, size_t states) {
    (void)handle, (void)locals, (void)stack, (void)table, (void)epoch, (void)state, (void)states;
    return (uint64_t)pc << 32 | sp;
}
#endif
