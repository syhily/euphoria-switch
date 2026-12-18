use super::*;
pub(crate) static WIDE_TO_NARROW: [WideToNarrow; 126] = [
    WideToNarrow {
        src: 0xa7,
        dst: 0x8340,
        span: 1,
    },
    WideToNarrow {
        src: 0xb1,
        dst: 0x8341,
        span: 1,
    },
    WideToNarrow {
        src: 0xa8,
        dst: 0x8342,
        span: 1,
    },
    WideToNarrow {
        src: 0xb2,
        dst: 0x8343,
        span: 1,
    },
    WideToNarrow {
        src: 0xa9,
        dst: 0x8344,
        span: 1,
    },
    WideToNarrow {
        src: 0xb3,
        dst: 0x8345,
        span: 1,
    },
    WideToNarrow {
        src: 0xaa,
        dst: 0x8346,
        span: 1,
    },
    WideToNarrow {
        src: 0xb4,
        dst: 0x8347,
        span: 1,
    },
    WideToNarrow {
        src: 0xab,
        dst: 0x8348,
        span: 1,
    },
    WideToNarrow {
        src: 0xb5,
        dst: 0x8349,
        span: 1,
    },
    WideToNarrow {
        src: 0xb6,
        dst: 0x834a,
        span: 2,
    },
    WideToNarrow {
        src: 0xb7,
        dst: 0x834c,
        span: 2,
    },
    WideToNarrow {
        src: 0xb8,
        dst: 0x834e,
        span: 2,
    },
    WideToNarrow {
        src: 0xb9,
        dst: 0x8350,
        span: 2,
    },
    WideToNarrow {
        src: 0xba,
        dst: 0x8352,
        span: 2,
    },
    WideToNarrow {
        src: 0xbb,
        dst: 0x8354,
        span: 2,
    },
    WideToNarrow {
        src: 0xbc,
        dst: 0x8356,
        span: 2,
    },
    WideToNarrow {
        src: 0xbd,
        dst: 0x8358,
        span: 2,
    },
    WideToNarrow {
        src: 0xbe,
        dst: 0x835a,
        span: 2,
    },
    WideToNarrow {
        src: 0xbf,
        dst: 0x835c,
        span: 2,
    },
    WideToNarrow {
        src: 0xc0,
        dst: 0x835e,
        span: 2,
    },
    WideToNarrow {
        src: 0xc1,
        dst: 0x8360,
        span: 2,
    },
    WideToNarrow {
        src: 0xaf,
        dst: 0x8362,
        span: 1,
    },
    WideToNarrow {
        src: 0xc2,
        dst: 0x8363,
        span: 2,
    },
    WideToNarrow {
        src: 0xc3,
        dst: 0x8365,
        span: 2,
    },
    WideToNarrow {
        src: 0xc4,
        dst: 0x8367,
        span: 2,
    },
    WideToNarrow {
        src: 0xc5,
        dst: 0x8369,
        span: 1,
    },
    WideToNarrow {
        src: 0xc6,
        dst: 0x836a,
        span: 1,
    },
    WideToNarrow {
        src: 0xc7,
        dst: 0x836b,
        span: 1,
    },
    WideToNarrow {
        src: 0xc8,
        dst: 0x836c,
        span: 1,
    },
    WideToNarrow {
        src: 0xc9,
        dst: 0x836d,
        span: 1,
    },
    WideToNarrow {
        src: 0xca,
        dst: 0x836e,
        span: 3,
    },
    WideToNarrow {
        src: 0xcb,
        dst: 0x8371,
        span: 3,
    },
    WideToNarrow {
        src: 0xcc,
        dst: 0x8374,
        span: 3,
    },
    WideToNarrow {
        src: 0xcd,
        dst: 0x8377,
        span: 3,
    },
    WideToNarrow {
        src: 0xce,
        dst: 0x837a,
        span: 3,
    },
    WideToNarrow {
        src: 0xcf,
        dst: 0x837d,
        span: 1,
    },
    WideToNarrow {
        src: 0xd0,
        dst: 0x837e,
        span: 1,
    },
    WideToNarrow {
        src: 0xd1,
        dst: 0x8380,
        span: 1,
    },
    WideToNarrow {
        src: 0xd2,
        dst: 0x8381,
        span: 1,
    },
    WideToNarrow {
        src: 0xd3,
        dst: 0x8382,
        span: 1,
    },
    WideToNarrow {
        src: 0xac,
        dst: 0x8383,
        span: 1,
    },
    WideToNarrow {
        src: 0xd4,
        dst: 0x8384,
        span: 1,
    },
    WideToNarrow {
        src: 0xad,
        dst: 0x8385,
        span: 1,
    },
    WideToNarrow {
        src: 0xd5,
        dst: 0x8386,
        span: 1,
    },
    WideToNarrow {
        src: 0xae,
        dst: 0x8387,
        span: 1,
    },
    WideToNarrow {
        src: 0xd6,
        dst: 0x8388,
        span: 1,
    },
    WideToNarrow {
        src: 0xd7,
        dst: 0x8389,
        span: 1,
    },
    WideToNarrow {
        src: 0xd8,
        dst: 0x838a,
        span: 1,
    },
    WideToNarrow {
        src: 0xd9,
        dst: 0x838b,
        span: 1,
    },
    WideToNarrow {
        src: 0xda,
        dst: 0x838c,
        span: 1,
    },
    WideToNarrow {
        src: 0xdb,
        dst: 0x838d,
        span: 1,
    },
    WideToNarrow {
        src: 0xdc,
        dst: 0x838e,
        span: 2,
    },
    WideToNarrow {
        src: 0xb2,
        dst: 0x8390,
        span: 1,
    },
    WideToNarrow {
        src: 0xb4,
        dst: 0x8391,
        span: 1,
    },
    WideToNarrow {
        src: 0xa6,
        dst: 0x8392,
        span: 1,
    },
    WideToNarrow {
        src: 0xdd,
        dst: 0x8393,
        span: 1,
    },
    WideToNarrow {
        src: 0xb3,
        dst: 0x8394,
        span: 1,
    },
    WideToNarrow {
        src: 0xb6,
        dst: 0x8395,
        span: 1,
    },
    WideToNarrow {
        src: 0xb9,
        dst: 0x8396,
        span: 1,
    },
    WideToNarrow {
        src: 0xa7,
        dst: 0x829f,
        span: 1,
    },
    WideToNarrow {
        src: 0xb1,
        dst: 0x82a0,
        span: 1,
    },
    WideToNarrow {
        src: 0xa8,
        dst: 0x82a1,
        span: 1,
    },
    WideToNarrow {
        src: 0xb2,
        dst: 0x82a2,
        span: 1,
    },
    WideToNarrow {
        src: 0xa9,
        dst: 0x82a3,
        span: 1,
    },
    WideToNarrow {
        src: 0xb3,
        dst: 0x82a4,
        span: 1,
    },
    WideToNarrow {
        src: 0xaa,
        dst: 0x82a5,
        span: 1,
    },
    WideToNarrow {
        src: 0xb4,
        dst: 0x82a6,
        span: 1,
    },
    WideToNarrow {
        src: 0xab,
        dst: 0x82a7,
        span: 1,
    },
    WideToNarrow {
        src: 0xb5,
        dst: 0x82a8,
        span: 1,
    },
    WideToNarrow {
        src: 0xb6,
        dst: 0x82a9,
        span: 2,
    },
    WideToNarrow {
        src: 0xb7,
        dst: 0x82ab,
        span: 2,
    },
    WideToNarrow {
        src: 0xb8,
        dst: 0x82ad,
        span: 2,
    },
    WideToNarrow {
        src: 0xb9,
        dst: 0x82af,
        span: 2,
    },
    WideToNarrow {
        src: 0xba,
        dst: 0x82b1,
        span: 2,
    },
    WideToNarrow {
        src: 0xbb,
        dst: 0x82b3,
        span: 2,
    },
    WideToNarrow {
        src: 0xbc,
        dst: 0x82b5,
        span: 2,
    },
    WideToNarrow {
        src: 0xbd,
        dst: 0x82b7,
        span: 2,
    },
    WideToNarrow {
        src: 0xbe,
        dst: 0x82b9,
        span: 2,
    },
    WideToNarrow {
        src: 0xbf,
        dst: 0x82bb,
        span: 2,
    },
    WideToNarrow {
        src: 0xc0,
        dst: 0x82bd,
        span: 2,
    },
    WideToNarrow {
        src: 0xc1,
        dst: 0x82bf,
        span: 2,
    },
    WideToNarrow {
        src: 0xaf,
        dst: 0x82c1,
        span: 1,
    },
    WideToNarrow {
        src: 0xc2,
        dst: 0x82c2,
        span: 2,
    },
    WideToNarrow {
        src: 0xc3,
        dst: 0x82c4,
        span: 2,
    },
    WideToNarrow {
        src: 0xc4,
        dst: 0x82c6,
        span: 2,
    },
    WideToNarrow {
        src: 0xc5,
        dst: 0x82c8,
        span: 1,
    },
    WideToNarrow {
        src: 0xc6,
        dst: 0x82c9,
        span: 1,
    },
    WideToNarrow {
        src: 0xc7,
        dst: 0x82ca,
        span: 1,
    },
    WideToNarrow {
        src: 0xc8,
        dst: 0x82cb,
        span: 1,
    },
    WideToNarrow {
        src: 0xc9,
        dst: 0x82cc,
        span: 1,
    },
    WideToNarrow {
        src: 0xca,
        dst: 0x82cd,
        span: 3,
    },
    WideToNarrow {
        src: 0xcb,
        dst: 0x82d0,
        span: 3,
    },
    WideToNarrow {
        src: 0xcc,
        dst: 0x82d3,
        span: 3,
    },
    WideToNarrow {
        src: 0xcd,
        dst: 0x82d6,
        span: 3,
    },
    WideToNarrow {
        src: 0xce,
        dst: 0x82d9,
        span: 3,
    },
    WideToNarrow {
        src: 0xcf,
        dst: 0x82dc,
        span: 1,
    },
    WideToNarrow {
        src: 0xd0,
        dst: 0x82dd,
        span: 1,
    },
    WideToNarrow {
        src: 0xd1,
        dst: 0x82de,
        span: 1,
    },
    WideToNarrow {
        src: 0xd2,
        dst: 0x82df,
        span: 1,
    },
    WideToNarrow {
        src: 0xd3,
        dst: 0x82e0,
        span: 1,
    },
    WideToNarrow {
        src: 0xac,
        dst: 0x82e1,
        span: 1,
    },
    WideToNarrow {
        src: 0xd4,
        dst: 0x82e2,
        span: 1,
    },
    WideToNarrow {
        src: 0xad,
        dst: 0x82e3,
        span: 1,
    },
    WideToNarrow {
        src: 0xd5,
        dst: 0x82e4,
        span: 1,
    },
    WideToNarrow {
        src: 0xae,
        dst: 0x82e5,
        span: 1,
    },
    WideToNarrow {
        src: 0xd6,
        dst: 0x82e6,
        span: 1,
    },
    WideToNarrow {
        src: 0xd7,
        dst: 0x82e7,
        span: 1,
    },
    WideToNarrow {
        src: 0xd8,
        dst: 0x82e8,
        span: 1,
    },
    WideToNarrow {
        src: 0xd9,
        dst: 0x82e9,
        span: 1,
    },
    WideToNarrow {
        src: 0xda,
        dst: 0x82ea,
        span: 1,
    },
    WideToNarrow {
        src: 0xdb,
        dst: 0x82eb,
        span: 1,
    },
    WideToNarrow {
        src: 0xdc,
        dst: 0x82ec,
        span: 2,
    },
    WideToNarrow {
        src: 0xb2,
        dst: 0x82ee,
        span: 1,
    },
    WideToNarrow {
        src: 0xb4,
        dst: 0x82ef,
        span: 1,
    },
    WideToNarrow {
        src: 0xa6,
        dst: 0x82f0,
        span: 1,
    },
    WideToNarrow {
        src: 0xdd,
        dst: 0x82f1,
        span: 1,
    },
    WideToNarrow {
        src: 0x20,
        dst: 0x8140,
        span: 1,
    },
    WideToNarrow {
        src: 0xa1,
        dst: 0x8142,
        span: 1,
    },
    WideToNarrow {
        src: 0xa2,
        dst: 0x8175,
        span: 1,
    },
    WideToNarrow {
        src: 0xa3,
        dst: 0x8176,
        span: 1,
    },
    WideToNarrow {
        src: 0xa4,
        dst: 0x8141,
        span: 1,
    },
    WideToNarrow {
        src: 0xa5,
        dst: 0x8145,
        span: 1,
    },
    WideToNarrow {
        src: 0xb0,
        dst: 0x815b,
        span: 1,
    },
    WideToNarrow {
        src: 0xde,
        dst: 0x814a,
        span: 1,
    },
    WideToNarrow {
        src: 0xdf,
        dst: 0x814b,
        span: 1,
    },
];
