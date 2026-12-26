// `java.util.zip.Deflater` and `Inflater` on zlib, the library HotSpot uses, so archives and
// region files come out byte for byte.
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#ifndef _WIN32
#include <zlib.h>
#else
// Windows ships no zlib, so the package builds its own (`third_party/zlib`, 1.3.1).
#include "third_party/zlib/zlib.h"
#endif

typedef struct {
    z_stream z;
    int in_use;
    int inflating;
    int nowrap;
    int ended; // saw the end of its data since the last reset
} Stream;

static Stream **streams;
static size_t stream_count;

static z_stream *stream_of(int64_t id) {
    if (id <= 0 || (size_t)id > stream_count || !streams[id - 1]->in_use) return NULL;
    return &streams[id - 1]->z;
}

// A free slot's id, or zlib's (negative) memory error.
static int64_t stream_slot(void) {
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
    memset(&streams[i]->z, 0, sizeof(z_stream));
    return (int64_t)i + 1;
}

int64_t jvm_zlib_deflate_init(int32_t level, int32_t strategy, int32_t nowrap) {
    int64_t id = stream_slot();
    if (id < 0) return id;
    Stream *s = streams[id - 1];
    int rc = deflateInit2(&s->z, level, Z_DEFLATED, nowrap ? -MAX_WBITS : MAX_WBITS, 8, strategy);
    if (rc != Z_OK) return rc;
    s->in_use = 1;
    s->inflating = 0;
    s->nowrap = nowrap;
    s->ended = 0;
    return id;
}

int64_t jvm_zlib_inflate_init(int32_t nowrap) {
    int64_t id = stream_slot();
    if (id < 0) return id;
    Stream *s = streams[id - 1];
    int rc = inflateInit2(&s->z, nowrap ? -MAX_WBITS : MAX_WBITS);
    if (rc != Z_OK) return rc;
    s->in_use = 1;
    s->inflating = 1;
    s->nowrap = nowrap;
    s->ended = 0;
    return id;
}

// One `inflate` call as `Inflater.c` makes it. `out` receives: input consumed, output produced,
// finished, needs a preset dictionary. Z_DATA_ERROR leaves its counts there too.
int32_t jvm_zlib_inflate(int64_t id, const uint8_t *in, size_t in_len, uint8_t *buf, size_t cap,
                         int64_t *out, size_t n) {
    z_stream *z = stream_of(id);
    if (!z || n < 4) return Z_STREAM_ERROR;
    z->next_in = (Bytef *)in;
    z->avail_in = (uInt)in_len;
    z->next_out = buf;
    z->avail_out = (uInt)cap;
    int rc = inflate(z, Z_PARTIAL_FLUSH);
    if (rc == Z_STREAM_END) streams[id - 1]->ended = 1;
    out[0] = out[1] = out[2] = out[3] = 0;
    if (rc == Z_BUF_ERROR) return 0;
    if (rc != Z_OK && rc != Z_STREAM_END && rc != Z_NEED_DICT && rc != Z_DATA_ERROR) return rc;
    out[0] = (int64_t)(in_len - z->avail_in);
    out[1] = (int64_t)(cap - z->avail_out);
    out[2] = rc == Z_STREAM_END;
    out[3] = rc == Z_NEED_DICT;
    return rc == Z_DATA_ERROR ? Z_DATA_ERROR : 0;
}

// What zlib says went wrong with stream `id`: the bytes written to `out`, 0 when it says nothing.
int64_t jvm_zlib_message(int64_t id, uint8_t *out, size_t cap) {
    z_stream *z = stream_of(id);
    size_t n = z && z->msg ? strlen(z->msg) : 0;
    if (n > cap) n = cap;
    if (n) memcpy(out, z->msg, n);
    return (int64_t)n;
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
    if (!z) return Z_STREAM_ERROR;
    return streams[id - 1]->inflating ? inflateSetDictionary(z, dict, (uInt)len) : deflateSetDictionary(z, dict, (uInt)len);
}

int64_t jvm_zlib_adler(int64_t id) {
    z_stream *z = stream_of(id);
    return z ? (int64_t)z->adler : 0;
}

int32_t jvm_zlib_reset(int64_t id) {
    z_stream *z = stream_of(id);
    if (!z) return Z_STREAM_ERROR;
    streams[id - 1]->ended = 0;
    return streams[id - 1]->inflating ? inflateReset(z) : deflateReset(z);
}

int32_t jvm_zlib_end(int64_t id) {
    z_stream *z = stream_of(id);
    if (!z) return Z_STREAM_ERROR;
    if (streams[id - 1]->inflating) inflateEnd(z);
    else deflateEnd(z);
    streams[id - 1]->in_use = 0;
    return 0;
}

// What a saved start (`saved_start.blood`) keeps of stream `id`: -1 past the last one, 0 a free slot, 1 or 2 an
// inflater between two uses (2: raw data), 3 a stream in the middle of its data.
int32_t jvm_zlib_idle(int64_t id) {
    if (id <= 0 || (size_t)id > stream_count) return -1;
    Stream *s = streams[id - 1];
    if (!s->in_use) return 0;
    if (!s->inflating || (s->z.total_in && !s->ended)) return 3;
    return s->nowrap ? 2 : 1;
}

// Make stream `id` the inflater a saved start had there.
int32_t jvm_zlib_revive(int64_t id, int32_t nowrap) {
    while (stream_count < (size_t)id) {
        Stream **grown = realloc(streams, (stream_count + 1) * sizeof *grown);
        if (!grown) return Z_MEM_ERROR;
        streams = grown;
        streams[stream_count] = calloc(1, sizeof(Stream));
        if (!streams[stream_count]) return Z_MEM_ERROR;
        stream_count++;
    }
    Stream *s = streams[id - 1];
    if (s->in_use) return Z_STREAM_ERROR;
    memset(&s->z, 0, sizeof s->z);
    int rc = inflateInit2(&s->z, nowrap ? -MAX_WBITS : MAX_WBITS);
    if (rc != Z_OK) return rc;
    s->in_use = 1;
    s->inflating = 1;
    s->nowrap = nowrap;
    s->ended = 0;
    return 0;
}
