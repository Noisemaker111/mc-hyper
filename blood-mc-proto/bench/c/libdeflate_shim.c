#include <dlfcn.h>
#include <stddef.h>
#include <stdint.h>

typedef void *(*fn_alloc_t)(int);
typedef void (*fn_free_t)(void *);
typedef size_t (*fn_bound_t)(void *, size_t);
typedef size_t (*fn_compress_t)(void *, const void *, size_t, void *, size_t);

static void *g_lib = NULL;
static fn_alloc_t g_alloc = NULL;
static fn_free_t g_free = NULL;
static fn_bound_t g_bound = NULL;
static fn_compress_t g_compress = NULL;
static int g_init = 0;

static void ensure_loaded(void) {
    if (g_init) return;
    g_init = 1;
    g_lib = dlopen("libdeflate.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!g_lib) g_lib = dlopen("libdeflate.so", RTLD_NOW | RTLD_LOCAL);
    if (!g_lib) return;
    g_alloc = (fn_alloc_t)dlsym(g_lib, "libdeflate_alloc_compressor");
    g_free = (fn_free_t)dlsym(g_lib, "libdeflate_free_compressor");
    g_bound = (fn_bound_t)dlsym(g_lib, "libdeflate_zlib_compress_bound");
    g_compress = (fn_compress_t)dlsym(g_lib, "libdeflate_zlib_compress");
}

int32_t mc_libdeflate_available(void) {
    ensure_loaded();
    return (g_alloc && g_free && g_bound && g_compress) ? 1 : 0;
}

uint64_t mc_libdeflate_alloc(int32_t level) {
    ensure_loaded();
    if (!g_alloc) return 0;
    return (uint64_t)(uintptr_t)g_alloc((int)level);
}

void mc_libdeflate_free(uint64_t handle) {
    if (!g_free || handle == 0) return;
    g_free((void *)(uintptr_t)handle);
}

uint64_t mc_libdeflate_zlib_bound(uint64_t handle, uint64_t in_len) {
    if (!g_bound || handle == 0) return 0;
    return (uint64_t)g_bound((void *)(uintptr_t)handle, (size_t)in_len);
}

uint64_t mc_libdeflate_zlib_compress(
    uint64_t handle,
    const uint8_t *in_ptr,
    size_t in_len,
    uint8_t *out_ptr,
    size_t out_len
) {
    if (!g_compress || handle == 0) return 0;
    return (uint64_t)g_compress((void *)(uintptr_t)handle, in_ptr, in_len, out_ptr, out_len);
}
