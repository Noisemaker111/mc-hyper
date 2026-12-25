/* Executable memory and entry for the baseline compiler (`jit_compile.blood` writes the x86-64 code).
 * Code pages are writable or executable, never both. One OS thread runs the VM and compiled code always returns
 * before the VM installs or links, so nothing is live in a page while it changes. */
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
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
    uint32_t cls, unused;
} jit_ref;

/* A call site's way as compiled code reads it (`jit_calls.blood`: entry, class | method << 32,
 * max_locals | max_stack << 32), and the site's cells it belongs to. */
typedef struct {
    uint64_t entry, who, room, cell;
} jit_way;

/* Ways for sites that have seen more receiver classes than their own four, shared by every site and kept across
 * collections (they hold no references). Compiled code finds them right after `refs`. */
#define MEGA 16384u

typedef struct {
    uint64_t epoch;
    jit_ref refs[REFS];
    jit_way mega[MEGA];
} jit_table;

_Static_assert(sizeof(jit_ref) == 32 && offsetof(jit_table, mega) - offsetof(jit_table, refs) == REFS * 32u,
               "jit_calls.blood finds the shared ways 4096 * 32 bytes past the references");

/* One table per VM, kept for the life of the process. */
uint64_t jvm_jit_table(void) { return (uint64_t)(uintptr_t)calloc(1, sizeof(jit_table)); }

/* `count` zeroed link cells for one method's call, field and static sites. */
uint64_t jvm_jit_cells(uint64_t count) { return (uint64_t)(uintptr_t)calloc(count ? count : 1, 8); }

uint64_t jvm_jit_peek(uint64_t address) { return *(const uint64_t *)(uintptr_t)address; }

void jvm_jit_poke(uint64_t address, uint64_t value) { *(uint64_t *)(uintptr_t)address = value; }

static void refer(uint64_t table, uint32_t id, uint32_t kind, uint32_t cls, const void *data, size_t len) {
    ((jit_table *)(uintptr_t)table)->refs[id % REFS] = (jit_ref){id, kind, len, data, cls, 0};
}

/* The slot `jit_calls.blood` computes for a site's cells and a receiver class. */
static uint32_t mega_slot(uint64_t cell, uint32_t cls) { return ((uint32_t)(cell >> 3) ^ (cls * 0x9e3779b1u)) & (MEGA - 1u); }

void jvm_jit_mega(uint64_t table, uint64_t cell, uint32_t cls, uint64_t entry, uint64_t who, uint64_t room) {
    ((jit_table *)(uintptr_t)table)->mega[mega_slot(cell, cls)] = (jit_way){entry, who, room, cell};
}

void jvm_jit_ref_values(uint64_t table, uint32_t id, uint32_t kind, uint32_t cls, const void *data, size_t len) {
    refer(table, id, kind, cls, data, len);
}

#define REF(name) \
    void jvm_jit_ref_##name(uint64_t table, uint32_t id, uint32_t kind, const void *data, size_t len) { \
        refer(table, id, kind, 0, data, len); \
    }
REF(i8) REF(u16) REF(i16) REF(i32) REF(u32) REF(i64) REF(f32) REF(f64)

uint64_t jvm_jit_addr(const uint8_t *values, size_t count) {
    (void)count;
    return (uint64_t)(uintptr_t)values;
}

#ifdef JIT_X64
typedef uint64_t __attribute__((sysv_abi)) (*jit_entry)(void *locals, void *target, void *stack, void *top,
                                                        uint64_t *context);

typedef struct {
    uint8_t *code;
    uint32_t *offsets;
    size_t count;
    uint32_t call_entry;
    uint32_t size;
    char *name; /* only while profiling (`sampler.c`) */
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

static jit_method *method_of(uint32_t handle) {
    return &blocks[(handle - 1) / BLOCK][(handle - 1) % BLOCK];
}

/* `offsets[pc]` is where the interpreter may enter at `pc`, or JIT_NONE; `call_entry` is where a compiled caller
 * enters. */
uint32_t jvm_jit_install(const uint8_t *code, size_t n, const uint32_t *offsets, size_t count, uint32_t call_entry) {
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
    block[slot % BLOCK] = (jit_method){at, copy, count, call_entry, (uint32_t)n, NULL};
    return slot + 1;
}

/* 1 when `BLOOD_JVM_PROFILE` is set: the VM then also counts why compiled code leaves (`jit_census.blood`). */
uint32_t jvm_jit_profiling(void) { return getenv("BLOOD_JVM_PROFILE") != NULL; }

/* Names compiled code for the profiler: `BLOOD_JVM_PROFILE` set, `name` is kept for `jvm_jit_write_map`. */
void jvm_jit_name(uint32_t handle, const uint8_t *name, size_t len) {
    static int profiling = -1;
    if (profiling < 0) profiling = getenv("BLOOD_JVM_PROFILE") != NULL;
    if (!profiling || handle == 0) return;
    jit_method *m = method_of(handle);
    free(m->name);
    m->name = malloc(len + 1);
    if (m->name == NULL) return;
    memcpy(m->name, name, len);
    m->name[len] = 0;
}

/* One line per compiled method: start, size, name, then `pc:offset` for each instruction compiled code enters. */
void jvm_jit_write_map(void (*put)(const char *text, size_t len)) {
    char line[256];
    uint32_t count = __atomic_load_n(&method_count, __ATOMIC_ACQUIRE);
    for (uint32_t slot = 0; slot < count; slot++) {
        jit_method *m = &blocks[slot / BLOCK][slot % BLOCK];
        if (m->code == NULL) continue;
        int k = snprintf(line, sizeof line, "%llx %x ", (unsigned long long)(uintptr_t)m->code, m->size);
        put(line, (size_t)k);
        put(m->name ? m->name : "?", m->name ? strlen(m->name) : 1);
        for (size_t pc = 0; pc < m->count; pc++) {
            if (m->offsets[pc] == JIT_NONE) continue;
            k = snprintf(line, sizeof line, " %zu:%x", pc, m->offsets[pc] & 0x7fffffffu);
            put(line, (size_t)k);
        }
        put("\n", 1);
    }
}

/* Where a compiled caller jumps to enter `handle`. */
uint64_t jvm_jit_entry(uint32_t handle) {
    jit_method *m = method_of(handle);
    return (uint64_t)(uintptr_t)(m->code + m->call_entry);
}

/* Where code returning to `pc` of `handle` goes on (an entry, resume-only ones included), or 0 when there is none. */
uint64_t jvm_jit_entry_at(uint32_t handle, uint32_t pc) {
    jit_method *m = method_of(handle);
    uint32_t offset = pc < m->count ? m->offsets[pc] : JIT_NONE;
    return offset == JIT_NONE ? 0 : (uint64_t)(uintptr_t)(m->code + (offset & 0x7fffffffu));
}

/* Run compiled code from `pc` until it reaches an instruction it leaves to the interpreter, or the budget of
 * back-edges and calls is spent. Returns `pc << 32 | sp`; `context` says which frame that is (`jit.blood`).
 * Values are 16 bytes: a u32 tag, then the payload at offset 8. Bit 30 of `pc` enters where compiled callers do. */
uint64_t jvm_jit_run(uint32_t handle, uint32_t pc, uint64_t stack, uint64_t sp, uint64_t table, uint64_t epoch,
                     uint64_t *context, size_t words) {
    (void)words;
    jit_method *m = method_of(handle);
    /* The top bit of an offset marks an entry only a resume takes, which the top bit of `pc` asks for. */
    uint32_t resume = pc >> 31, call = pc >> 30 & 1u;
    pc &= 0x3fffffffu;
    uint32_t offset = call ? m->call_entry : pc < m->count ? m->offsets[pc] : JIT_NONE;
    if (offset == JIT_NONE || (offset >> 31 && !resume && !call)) return (uint64_t)pc << 32 | sp;
    jit_table *t = (jit_table *)(uintptr_t)table;
    if (t->epoch != epoch) {
        memset(t->refs, 0, sizeof t->refs);
        t->epoch = epoch;
    }
    context[2] = (uint64_t)(uintptr_t)t->refs;
    uint8_t *base = (uint8_t *)(uintptr_t)stack;
    return ((jit_entry)(void *)m->code)((void *)(uintptr_t)context[4], m->code + (offset & 0x7fffffffu), base,
                                        base + sp * 16, context);
}
#else
uint32_t jvm_jit_profiling(void) { return 0; }

void jvm_jit_name(uint32_t handle, const uint8_t *name, size_t len) { (void)handle, (void)name, (void)len; }

void jvm_jit_write_map(void (*put)(const char *text, size_t len)) { (void)put; }

uint32_t jvm_jit_install(const uint8_t *code, size_t n, const uint32_t *offsets, size_t count, uint32_t call_entry) {
    (void)code, (void)n, (void)offsets, (void)count, (void)call_entry;
    return 0;
}

uint64_t jvm_jit_entry(uint32_t handle) {
    (void)handle;
    return 0;
}

uint64_t jvm_jit_entry_at(uint32_t handle, uint32_t pc) {
    (void)handle, (void)pc;
    return 0;
}

uint64_t jvm_jit_run(uint32_t handle, uint32_t pc, uint64_t stack, uint64_t sp, uint64_t table, uint64_t epoch,
                     uint64_t *context, size_t words) {
    (void)handle, (void)stack, (void)table, (void)epoch, (void)context, (void)words;
    return (uint64_t)pc << 32 | sp;
}
#endif
