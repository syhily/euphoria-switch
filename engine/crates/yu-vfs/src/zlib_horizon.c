#include <stdint.h>
#include <zlib.h>

int yu_zlib_inflate(
    const uint8_t *src,
    size_t src_len,
    uint8_t *dst,
    size_t dst_len,
    int window_bits,
    size_t *out_consumed,
    size_t *out_produced
) {
    if (!src || !out_consumed || !out_produced) {
        return Z_STREAM_ERROR;
    }
    *out_consumed = 0;
    *out_produced = 0;

    z_stream strm;
    strm.zalloc = Z_NULL;
    strm.zfree = Z_NULL;
    strm.opaque = Z_NULL;
    strm.avail_in = 0;
    strm.next_in = Z_NULL;

    int rc = inflateInit2(&strm, window_bits);
    if (rc != Z_OK) {
        return rc;
    }

    uint8_t extra = 0;
    strm.next_in = (Bytef *)src;
    strm.avail_in = (uInt)src_len;
    strm.next_out = dst_len > 0 ? dst : &extra;
    strm.avail_out = (uInt)dst_len;

    rc = inflate(&strm, Z_FINISH);
    size_t produced = (size_t)strm.total_out;
    size_t consumed = (size_t)strm.total_in;

    if (rc == Z_BUF_ERROR && strm.avail_out == 0 && strm.avail_in > 0) {
        strm.next_out = &extra;
        strm.avail_out = 1;
        int probe = inflate(&strm, Z_FINISH);
        if (probe == Z_STREAM_END && strm.total_out == (uLong)produced) {
            rc = Z_STREAM_END;
            consumed = (size_t)strm.total_in;
        }
    }

    inflateEnd(&strm);
    *out_consumed = consumed;
    *out_produced = produced;
    return rc;
}
