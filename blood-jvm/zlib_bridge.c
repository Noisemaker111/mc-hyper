// `java.util.zip.Deflater` on zlib, the compressor HotSpot uses, so archives and
// region files come out byte for byte.
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#ifndef _WIN32
#include <zlib.h>
#else
// Windows ships no zlib, so the package builds its own (`third_party/zlib`, 1.3.1, the compression half).
#include "third_party/zlib/zlib.h"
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
