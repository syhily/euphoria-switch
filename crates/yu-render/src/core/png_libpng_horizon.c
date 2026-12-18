#include <png.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef uint8_t *(*yu_png_alloc_fn)(void *ctx, size_t len);

typedef struct {
    const uint8_t *data;
    size_t len;
    size_t pos;
} yu_png_reader;

static void yu_png_err_fn(png_structp png_ptr, png_const_charp msg) {
    (void)msg;
    png_longjmp(png_ptr, 1);
}

static void yu_png_warn_fn(png_structp png_ptr, png_const_charp msg) {
    (void)png_ptr;
    (void)msg;
}

static void yu_png_read_fn(png_structp png_ptr, png_bytep out, size_t len) {
    yu_png_reader *r = (yu_png_reader *)png_get_io_ptr(png_ptr);
    if (!r || len > r->len - r->pos) {
        png_error(png_ptr, "eof");
        return;
    }
    memcpy(out, r->data + r->pos, len);
    r->pos += len;
}

int yu_libpng_decode_rgba(
    const uint8_t *bytes,
    size_t len,
    yu_png_alloc_fn alloc_fn,
    void *alloc_ctx,
    uint32_t *out_w,
    uint32_t *out_h
) {
    if (!bytes || len < 8 || !alloc_fn || !out_w || !out_h) {
        return -1;
    }
    *out_w = 0;
    *out_h = 0;

    png_structp png = png_create_read_struct(
        PNG_LIBPNG_VER_STRING,
        NULL,
        yu_png_err_fn,
        yu_png_warn_fn
    );
    if (!png) {
        return -2;
    }
    png_infop info = png_create_info_struct(png);
    if (!info) {
        png_destroy_read_struct(&png, NULL, NULL);
        return -3;
    }

    png_bytep *volatile rows = NULL;
    if (setjmp(png_jmpbuf(png))) {
        free(rows);
        png_destroy_read_struct(&png, &info, NULL);
        return -4;
    }

    yu_png_reader reader = { bytes, len, 0 };
    png_set_read_fn(png, &reader, yu_png_read_fn);
    png_read_info(png, info);

    png_uint_32 width = png_get_image_width(png, info);
    png_uint_32 height = png_get_image_height(png, info);
    int bit_depth = png_get_bit_depth(png, info);
    int color_type = png_get_color_type(png, info);

    if (width == 0 || height == 0 || (uint64_t)width * (uint64_t)height > 64ULL * 1024 * 1024) {
        png_destroy_read_struct(&png, &info, NULL);
        return -5;
    }

    if (bit_depth == 16) {
        png_set_strip_16(png);
    }
    if (color_type == PNG_COLOR_TYPE_PALETTE) {
        png_set_palette_to_rgb(png);
    }
    if (color_type == PNG_COLOR_TYPE_GRAY && bit_depth < 8) {
        png_set_expand_gray_1_2_4_to_8(png);
    }
    int has_trns = png_get_valid(png, info, PNG_INFO_tRNS) != 0;
    if (has_trns) {
        png_set_tRNS_to_alpha(png);
    }
    if (!has_trns &&
        (color_type == PNG_COLOR_TYPE_RGB ||
         color_type == PNG_COLOR_TYPE_GRAY ||
         color_type == PNG_COLOR_TYPE_PALETTE)) {
        png_set_filler(png, 0xFF, PNG_FILLER_AFTER);
    }
    if (color_type == PNG_COLOR_TYPE_GRAY ||
        color_type == PNG_COLOR_TYPE_GRAY_ALPHA) {
        png_set_gray_to_rgb(png);
    }

    png_read_update_info(png, info);
    size_t rowbytes = png_get_rowbytes(png, info);
    if (rowbytes != (size_t)width * 4) {
        png_destroy_read_struct(&png, &info, NULL);
        return -6;
    }

    size_t total = rowbytes * (size_t)height;
    uint8_t *rgba = alloc_fn(alloc_ctx, total);
    if (!rgba) {
        png_destroy_read_struct(&png, &info, NULL);
        return -7;
    }

    rows = (png_bytep *)malloc(sizeof(png_bytep) * (size_t)height);
    if (!rows) {
        png_destroy_read_struct(&png, &info, NULL);
        return -8;
    }
    for (png_uint_32 y = 0; y < height; y++) {
        rows[y] = rgba + (size_t)y * rowbytes;
    }

    png_read_image(png, rows);
    png_read_end(png, NULL);

    free(rows);
    rows = NULL;
    png_destroy_read_struct(&png, &info, NULL);

    *out_w = (uint32_t)width;
    *out_h = (uint32_t)height;
    return 0;
}
