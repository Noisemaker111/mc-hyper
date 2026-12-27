/* Executable memory and entry for the baseline compiler (`jit_compile.blood` writes the x86-64 code).
 * Code memory is mapped twice: a view that can be written and one that can be run, never both in one view, so
 * installing a method is a copy and changes no page's rights. Installed code is not changed again: links are cells
 * outside it (`jvm_jit_cells`). */
#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE /* mremap */
#endif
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
#include <pthread.h>
#include <sys/mman.h>
#endif
#endif

#define JIT_NONE 0xffffffffu

/* What compiled code knows about object `id`: `dir[id]` of the table's directory, the layout fixed by
 * `jit_access.blood`. `kind_cls` is the kind in the top byte and the class below; kind 0 is an empty entry. */
typedef struct {
    const void *data;
    uint32_t len, kind_cls;
} jit_ref;

/* A call site's way as compiled code reads it (`jit_calls.blood`: entry, class | method << 32,
 * a word unused), and the site's cells it belongs to. */
typedef struct {
    uint64_t entry, who, unused, cell;
} jit_way;

/* A short string's text, or the next free cell. */
#define CELL_BYTES 32u
typedef union text_cell {
    union text_cell *next;
    char text[CELL_BYTES];
} text_cell;

/* Ways for sites that have seen more receiver classes than their own four, shared by every site and kept across
 * collections (they hold no references). Compiled code finds them at context word 11. */
#define MEGA 16384u
/* `Class.cast` pairs that pass, `mirror << 32 | class`, one per slot: compiled code reads the table right after
 * the shared ways (`jit_cast`, `jit_calls.blood`), so its size and place are fixed. */
#define CASTS 4096u
/* Answers of type tests past a site's own (`jit_type`): the site's cells, then class | answer. Right after the casts. */
#define TYPES 4096u

/* Every id a `u32` can name, 16 bytes each: reserved address space, committed as ids are handed out
 * (`docs/object-layout.md`). It never moves, so compiled code keeps its address. */
#define DIR_IDS ((uint64_t)1 << 32)
#define DIR_BYTES (DIR_IDS * sizeof(jit_ref))
#define DIR_STEP ((uint64_t)1 << 21)

typedef struct {
    jit_ref *dir;
    uint64_t committed; /* bytes of `dir` that may be read */
    jit_way mega[MEGA];
    uint64_t casts[CASTS];
    uint64_t types[TYPES][2];
    text_cell *cells;
} jit_table;

_Static_assert(offsetof(jit_table, casts) - offsetof(jit_table, mega) == 524288, "jit_calls.blood finds the casts");
_Static_assert(offsetof(jit_table, types) - offsetof(jit_table, mega) == 557056, "jit_calls.blood finds the types");

_Static_assert(sizeof(jit_ref) == 16, "jit_access.blood indexes the directory by id * 16");

static jit_ref *dir_reserve(void) {
#if defined(JIT_X64) && defined(_WIN32)
    return VirtualAlloc(NULL, DIR_BYTES, MEM_RESERVE, PAGE_READWRITE);
#elif defined(JIT_X64)
    void *p = mmap(NULL, DIR_BYTES, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    if (p == MAP_FAILED) return NULL;
#ifdef MADV_HUGEPAGE
    /* Read at every field and array access, all over: small pages would miss the TLB each time. */
    madvise(p, DIR_BYTES, MADV_HUGEPAGE);
#endif
    return p;
#else
    return NULL;
#endif
}

/* Entries of ids below `ids` may be read from now on. Unix maps the whole range zeroed on first touch. */
static void dir_commit(jit_table *t, uint64_t ids) {
    uint64_t want = (ids * sizeof(jit_ref) + DIR_STEP - 1) / DIR_STEP * DIR_STEP;
    if (want <= t->committed) return;
    if (want > DIR_BYTES) want = DIR_BYTES;
#if defined(JIT_X64) && defined(_WIN32)
    if (VirtualAlloc((uint8_t *)t->dir + t->committed, want - t->committed, MEM_COMMIT, PAGE_READWRITE) == NULL) {
        fputs("blood-jvm: cannot commit the object directory\n", stderr);
        abort();
    }
#else
    /* The first touch is a write: a huge page first read is the kernel's shared zero page, split up at the first write. */
    for (uint64_t at = t->committed; at < want; at += DIR_STEP) *(volatile uint32_t *)((uint8_t *)t->dir + at) = 0;
#endif
    t->committed = want;
}

/* One table per VM, kept for the life of the process. */
uint64_t jvm_jit_table(void) {
    jit_table *t = calloc(1, sizeof(jit_table));
    if (t == NULL) return 0;
    t->dir = dir_reserve();
    if (t->dir == NULL) {
        fputs("blood-jvm: cannot reserve the object directory (64 GiB of address space)\n", stderr);
        abort();
    }
    return (uint64_t)(uintptr_t)t;
}

/* The collector freed these ids (`gc.blood`): their entries go, so a reused id misses first. */
/* An ASCII string's entry (`jit_access.blood`, kind JIT_TEXT) points at its own copy of the bytes, freed with it. */
#define JIT_TEXT 0x81u
/* Most are short: those copies are cells of one size, handed from a dead string to the next. */
static void drop_text(jit_table *t, jit_ref *r) {
    if (r->kind_cls >> 24 != JIT_TEXT) return;
    if (r->len > CELL_BYTES) {
        free((void *)r->data);
        return;
    }
    text_cell *c = (text_cell *)r->data;
    c->next = t->cells;
    t->cells = c;
}

static void *text_room(jit_table *t, size_t len) {
    if (len > CELL_BYTES) return malloc(len);
    if (t->cells == NULL) {
        size_t n = 32768;
        text_cell *fresh = malloc(n * sizeof(text_cell));
        if (fresh == NULL) return NULL;
        for (size_t i = 0; i < n; i++) fresh[i].next = i + 1 < n ? &fresh[i + 1] : NULL;
        t->cells = fresh;
    }
    text_cell *c = t->cells;
    t->cells = c->next;
    return c;
}

void jvm_jit_forget(uint64_t table, const uint32_t *ids, size_t count) {
    jit_table *t = (jit_table *)(uintptr_t)table;
    for (size_t i = 0; i < count; i++)
        if ((uint64_t)ids[i] * sizeof(jit_ref) < t->committed) {
            drop_text(t, &t->dir[ids[i]]);
            t->dir[ids[i]] = (jit_ref){NULL, 0, 0};
        }
}

/* `count` zeroed link cells for one method's call, field and static sites. */
uint64_t jvm_jit_cells(uint64_t count) { return (uint64_t)(uintptr_t)calloc(count ? count : 1, 8); }

uint64_t jvm_jit_peek(uint64_t address) { return *(const uint64_t *)(uintptr_t)address; }

void jvm_jit_poke(uint64_t address, uint64_t value) { *(uint64_t *)(uintptr_t)address = value; }

static void refer(uint64_t table, uint32_t id, uint32_t kind, uint32_t cls, const void *data, size_t len) {
    jit_table *t = (jit_table *)(uintptr_t)table;
    if (len > 0xffffffffu || cls > 0xffffffu) return; /* stays a miss */
    dir_commit(t, (uint64_t)id + 1);
    drop_text(t, &t->dir[id]);
    t->dir[id] = (jit_ref){data, (uint32_t)len, kind << 24 | cls};
}

void jvm_jit_ref_text(uint64_t table, uint32_t id, uint32_t cls, const void *data, size_t len) {
    void *copy = text_room((jit_table *)(uintptr_t)table, len);
    if (!copy) return; /* stays a miss */
    memcpy(copy, data, len);
    refer(table, id, JIT_TEXT, cls, copy, len);
}

void jvm_jit_ref_values(uint64_t table, uint32_t id, uint32_t kind, uint32_t cls, const void *data, size_t len) {
    refer(table, id, kind, cls, data, len);
}

#define REF(name) \
    void jvm_jit_ref_##name(uint64_t table, uint32_t id, uint32_t kind, const void *data, size_t len) { \
        refer(table, id, kind & 0xffu, kind >> 8, data, len); \
    }
REF(i8) REF(u16) REF(i16) REF(i32) REF(u32) REF(f32) REF(f64)

/* Kind JIT_WORD (`jit_access.blood`) with a class in the bits above: an object without fields (a box, a string)
 * whose entry holds `data[0]` (a box's value) in place of a pointer, length 0, so field access still leaves. */
#define JIT_WORD 0x80u
void jvm_jit_ref_i64(uint64_t table, uint32_t id, uint32_t kind, const void *data, size_t len) {
    if ((kind & 0xffu) != JIT_WORD) {
        refer(table, id, kind & 0xffu, kind >> 8, data, len);
        return;
    }
    if (len == 0) return;
    refer(table, id, 1u, kind >> 8, (const void *)(uintptr_t)*(const uint64_t *)data, 0);
}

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
#define CHUNK ((size_t)1 << 20)
static jit_method *blocks[4096];
static uint32_t method_count;
static _Thread_local uint8_t *chunk; /* the view that runs */
static _Thread_local ptrdiff_t chunk_write; /* from there to the same bytes in the view that is written */
static _Thread_local size_t chunk_used, chunk_size;

/* Both views of `n` fresh bytes (whole pages): false when there are none. */
static int chunk_map(size_t n, uint8_t **run, uint8_t **write) {
#if defined(_WIN32)
    HANDLE whole = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READWRITE, (DWORD)((uint64_t)n >> 32), (DWORD)n, NULL);
    if (whole == NULL) return 0;
    *write = MapViewOfFile(whole, FILE_MAP_WRITE, 0, 0, n);
    *run = MapViewOfFile(whole, FILE_MAP_READ | FILE_MAP_EXECUTE, 0, 0, n);
    CloseHandle(whole); /* the views keep it */
    return *write != NULL && *run != NULL;
#else
    void *w = mmap(NULL, n, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS | MAP_POPULATE, -1, 0);
    if (w == MAP_FAILED) return 0;
    void *x = mremap(w, 0, n, MREMAP_MAYMOVE); /* length 0: the same pages once more */
    if (x == MAP_FAILED || mprotect(x, n, PROT_READ | PROT_EXEC) != 0) return 0;
    *write = w;
    *run = x;
    return 1;
#endif
}

#if !defined(_WIN32)
/* A copy of the process (`jvm_posix_copy_process`) sees the same pages: it fills a chunk of its own. */
static void chunk_leave(void) { chunk = NULL; }
static void chunk_watch(void) { pthread_atfork(NULL, NULL, chunk_leave); }
#endif

static jit_method *method_of(uint32_t handle) {
    return &blocks[(handle - 1) / BLOCK][(handle - 1) % BLOCK];
}

/* `offsets[pc]` is where the interpreter may enter at `pc`, or JIT_NONE, and the second half of `offsets` where the
 * call at `pc` returns; `call_entry` is where a compiled caller enters. */
uint32_t jvm_jit_install(const uint8_t *code, size_t n, const uint32_t *offsets, size_t count, uint32_t call_entry) {
    size_t need = (n + 15) & ~(size_t)15;
    if (chunk == NULL || chunk_used + need > chunk_size) {
#if !defined(_WIN32)
        static pthread_once_t watched = PTHREAD_ONCE_INIT;
        pthread_once(&watched, chunk_watch);
#endif
        size_t size = need > CHUNK ? (need + 4095) & ~(size_t)4095 : CHUNK;
        uint8_t *run, *write;
        if (!chunk_map(size, &run, &write)) {
            fputs("blood-jvm: cannot map memory for compiled code\n", stderr);
            abort();
        }
        chunk = run;
        chunk_write = write - run;
        chunk_size = size;
        chunk_used = 0;
    }
    uint8_t *at = chunk + chunk_used;
    memcpy(at + chunk_write, code, n);
    chunk_used += need;
#if defined(_WIN32)
    FlushInstructionCache(GetCurrentProcess(), at, n);
#endif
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
    if (handle == 0 || !jvm_jit_profiling()) return;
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
        for (size_t pc = 0; pc < m->count / 2; pc++) {
            if (m->offsets[pc] == JIT_NONE) continue;
            k = snprintf(line, sizeof line, " %zu:%x", pc, m->offsets[pc] & 0x7fffffffu);
            put(line, (size_t)k);
        }
        put("\n", 1);
    }
}

/* Where a compiled caller calls `handle`: its arguments in registers (`jit_native.blood`). */
uint64_t jvm_jit_entry(uint32_t handle) {
    jit_method *m = method_of(handle);
    return (uint64_t)(uintptr_t)(m->code + m->call_entry);
}

/* Where the call at `pc` of `handle` returns to when compiled code made it, or 0 when it has no such place. The
 * second half of `offsets` holds them. */
uint64_t jvm_jit_return_at(uint32_t handle, uint32_t pc) {
    jit_method *m = method_of(handle);
    uint32_t offset = pc < m->count / 2 ? m->offsets[m->count / 2 + pc] : JIT_NONE;
    return offset == JIT_NONE ? 0 : (uint64_t)(uintptr_t)(m->code + offset);
}

/* Context words (`jit_calls.blood`). */
enum { C_DIR = 2, C_LOCALS = 4, C_MEGA = 11, C_IDS = 12, C_SP_BASE = 16, C_VM_SP = 18 };
#define JIT_STACK ((uintptr_t)256 << 10) /* `CTX_STACK_WORDS` */
static _Thread_local const uint64_t *jit_context; /* for the sampler */

/* Run compiled code from `pc` until it reaches an instruction it leaves to the interpreter, or the budget of
 * back-edges and calls is spent. Returns `pc << 32 | sp`; `context` says which frame that is (`jit.blood`) and holds
 * the stack compiled code calls on. Values are 16 bytes: a u32 tag, then the payload at offset 8. Bit 30 of `pc`
 * enters a method just called, its arguments in its locals. */
uint64_t jvm_jit_run(uint32_t handle, uint32_t pc, uint64_t stack, uint64_t sp, uint64_t table, uint64_t *context,
                     size_t words) {
    (void)words;
    jit_method *m = method_of(handle);
    /* The top bit of an offset marks an entry only a resume takes, which the top bit of `pc` asks for. */
    uint32_t resume = pc >> 30;
    pc &= 0x3fffffffu;
    uint32_t offset = pc < m->count / 2 ? m->offsets[pc] : JIT_NONE;
    if (offset == JIT_NONE || (offset >> 31 && !resume)) return (uint64_t)pc << 32 | sp;
    jit_table *t = (jit_table *)(uintptr_t)table;
    /* Every id the frames can hold is below `context[C_IDS]`, the heap's id count. */
    dir_commit(t, context[C_IDS]);
    context[C_DIR] = (uint64_t)(uintptr_t)t->dir;
    context[C_MEGA] = (uint64_t)(uintptr_t)t->mega;
    jit_context = context;
    uint8_t *base = (uint8_t *)(uintptr_t)stack;
    return ((jit_entry)(void *)m->code)((void *)(uintptr_t)context[C_LOCALS], m->code + (offset & 0x7fffffffu), base,
                                        base + sp * 16, context);
}

/* The VM's stack under compiled code interrupted with `sp` on its own stack, for the sampler: `rbp` at 8, the return
 * into `jvm_jit_run` at 48 (`emit_prologue`, `jit_x86.blood`). 0 for any other `sp`. */
uintptr_t jvm_jit_vm_stack(uintptr_t sp) {
    const uint64_t *c = jit_context;
    return c != NULL && sp <= c[C_SP_BASE] && c[C_SP_BASE] - sp < JIT_STACK - 64 ? (uintptr_t)c[C_VM_SP] : 0;
}

/* The compiled code itself, for `tools/jvm-profile.ts` to disassemble: per method its start, size, then the bytes. */
void jvm_jit_write_code(void (*put)(const char *text, size_t len)) {
    uint32_t count = __atomic_load_n(&method_count, __ATOMIC_ACQUIRE);
    for (uint32_t slot = 0; slot < count; slot++) {
        jit_method *m = &blocks[slot / BLOCK][slot % BLOCK];
        if (m->code == NULL) continue;
        uint64_t head[2] = {(uint64_t)(uintptr_t)m->code, m->size};
        put((const char *)head, sizeof head);
        put((const char *)m->code, m->size);
    }
}
#else
uint32_t jvm_jit_profiling(void) { return 0; }

void jvm_jit_write_code(void (*put)(const char *text, size_t len)) { (void)put; }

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

uint64_t jvm_jit_return_at(uint32_t handle, uint32_t pc) {
    (void)handle, (void)pc;
    return 0;
}

uint64_t jvm_jit_run(uint32_t handle, uint32_t pc, uint64_t stack, uint64_t sp, uint64_t table, uint64_t *context,
                     size_t words) {
    (void)handle, (void)stack, (void)table, (void)context, (void)words;
    return (uint64_t)pc << 32 | sp;
}
#endif

// What the profile (`sampler.c`) still has to write, for a process that ends without `atexit`.
void (*jvm_jit_at_end)(void);
void jvm_jit_profile_end(void) {
    if (jvm_jit_at_end) jvm_jit_at_end();
}
