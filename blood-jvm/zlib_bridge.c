// `java.util.zip.Deflater` on the system zlib, the compressor HotSpot uses, so archives and
// region files come out byte for byte.
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#ifndef _WIN32
#include <zlib.h>
#else
// Windows ships no zlib: the same calls into `zlib1.dll` from the search path, with zlib.h's x64 layout.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
typedef unsigned char Bytef;
typedef unsigned int uInt;
typedef unsigned long uLong;
typedef struct {
    const Bytef *next_in;
    uInt avail_in;
    uLong total_in;
    Bytef *next_out;
    uInt avail_out;
    uLong total_out;
    const char *msg;
    void *state;
    void *zalloc, *zfree, *opaque;
    int data_type;
    uLong adler, reserved;
} z_stream;
#define Z_OK 0
#define Z_STREAM_END 1
#define Z_STREAM_ERROR (-2)
#define Z_MEM_ERROR (-4)
#define Z_BUF_ERROR (-5)
#define Z_DEFLATED 8
#define MAX_WBITS 15

static struct {
    const char *(*version)(void);
    int (*init)(z_stream *, int, int, int, int, int, const char *, int);
    int (*deflate)(z_stream *, int);
    int (*params)(z_stream *, int, int);
    int (*dictionary)(z_stream *, const Bytef *, uInt);
    int (*reset)(z_stream *);
    int (*end)(z_stream *);
} zlib;

static void load_zlib(void) {
    if (zlib.end) return;
    HMODULE dll = LoadLibraryA("zlib1.dll");
    static const char *const names[] = {"zlibVersion", "deflateInit2_", "deflate", "deflateParams",
                                        "deflateSetDictionary", "deflateReset", "deflateEnd"};
    FARPROC *into = (FARPROC *)&zlib;
    for (int i = 0; i < 7; i++) {
        into[i] = dll ? GetProcAddress(dll, names[i]) : NULL;
        if (!into[i]) {
            fprintf(stderr, "blood-jvm: java.util.zip needs zlib1.dll on PATH (%s not found)\n", names[i]);
            abort();
        }
    }
}
#define deflateInit2(z, level, method, bits, mem, strategy) \
    (load_zlib(), zlib.init(z, level, method, bits, mem, strategy, zlib.version(), (int)sizeof(z_stream)))
#define deflate zlib.deflate
#define deflateParams zlib.params
#define deflateSetDictionary zlib.dictionary
#define deflateReset zlib.reset
#define deflateEnd zlib.end
#endif

typedef struct {
    z_stream z;
    int in_use;
} Stream;

static Stream **streams;
static size_t stream_count;

static z_stream *stream_of(int64_t id) {
    if (id <= 0 || (size_t)id > stream_count || !streams[id - 1]->in_use) return NULL;
    return &streams[id - 1]->z;
}

int64_t jvm_zlib_deflate_init(int32_t level, int32_t strategy, int32_t nowrap) {
    size_t i = 0;
    while (i < stream_count && streams[i]->in_use) i++;
    if (i == stream_count) {
        Stream **grown = realloc(streams, (stream_count + 1) * sizeof *grown);
        if (!grown) return Z_MEM_ERROR;
        streams = grown;
        streams[i] = calloc(1, sizeof(Stream));
        if (!streams[i]) return Z_MEM_ERROR;
        stream_count++;
    }
    z_stream *z = &streams[i]->z;
    memset(z, 0, sizeof *z);
    int rc = deflateInit2(z, level, Z_DEFLATED, nowrap ? -MAX_WBITS : MAX_WBITS, 8, strategy);
    if (rc != Z_OK) return rc;
    streams[i]->in_use = 1;
    return (int64_t)i + 1;
}

// `out` receives: input consumed, output produced, finished, still needs new parameters.
int32_t jvm_zlib_deflate(int64_t id, const uint8_t *in, size_t in_len, uint8_t *buf, size_t cap,
                         int32_t flush, int32_t params, int64_t *out, size_t n) {
    z_stream *z = stream_of(id);
    if (!z || n < 4) return Z_STREAM_ERROR;
    z->next_in = (Bytef *)in;
    z->avail_in = (uInt)in_len;
    z->next_out = buf;
    z->avail_out = (uInt)cap;
    int set_params = params & 1;
    int finished = 0, rc;
    if (set_params) {
        int level = params >> 3, strategy = (params >> 1) & 3;
        rc = deflateParams(z, level, strategy);
        if (rc == Z_OK) set_params = 0;
        else if (rc != Z_BUF_ERROR) return rc;
    } else {
        rc = deflate(z, flush);
        if (rc == Z_STREAM_END) finished = 1;
        else if (rc != Z_OK && rc != Z_BUF_ERROR) return rc;
    }
    out[0] = (int64_t)(in_len - z->avail_in);
    out[1] = (int64_t)(cap - z->avail_out);
    out[2] = finished;
    out[3] = set_params;
    return 0;
}

int32_t jvm_zlib_dictionary(int64_t id, const uint8_t *dict, size_t len) {
    z_stream *z = stream_of(id);
    return z ? deflateSetDictionary(z, dict, (uInt)len) : Z_STREAM_ERROR;
}

int64_t jvm_zlib_adler(int64_t id) {
    z_stream *z = stream_of(id);
    return z ? (int64_t)z->adler : 0;
}

int32_t jvm_zlib_reset(int64_t id) {
    z_stream *z = stream_of(id);
    return z ? deflateReset(z) : Z_STREAM_ERROR;
}

int32_t jvm_zlib_end(int64_t id) {
    z_stream *z = stream_of(id);
    if (!z) return Z_STREAM_ERROR;
    deflateEnd(z);
    streams[id - 1]->in_use = 0;
    return 0;
}
