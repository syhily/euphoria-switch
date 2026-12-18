"""Block cipher and key schedule of the protection module, transcribed instruction by instruction.

0x1003D560  key expansion -> key object (18 round keys, 4 x 256 S-box dwords, flag at +0x1048)
0x1003D2A0  "encrypt" direction (flag == 0)
0x1003D400  "decrypt" direction (flag != 0)
0x10038850  CBC over one of the two, in place, IV passed as two dwords

Standard Blowfish tables and schedule; the 8-byte block is two little-endian dwords
(block[0:4] = ecx, block[4:8] = edi), so the byte order differs from classic Blowfish.
"""

import functools
import struct

M = 0xFFFFFFFF
KEYOBJ_SIZE = 0x104C


@functools.lru_cache(maxsize=None)
def _init_tables():
    """The initial P-array and S-boxes (module offsets 0xF990 and 0xF9D8): the first
    18 + 4 * 256 32-bit words of the hexadecimal digits of the fractional part of pi."""
    digits = (18 + 4 * 256) * 8
    guard = 10
    scale = 1 << (4 * (digits + guard))
    pi = 16 * _atan_inv(5, scale) - 4 * _atan_inv(239, scale)
    text = format((pi - 3 * scale) >> (4 * guard), "x").zfill(digits)
    words = [int(text[i : i + 8], 16) for i in range(0, digits, 8)]
    return words[:18], [words[18 + i * 256 : 18 + (i + 1) * 256] for i in range(4)]


def _atan_inv(x, scale):
    """atan(1 / x) in fixed point with the given scale."""
    total, sign = 0, 1
    term, k, xx = scale // x, 0, x * x
    while term:
        total += sign * (term // (2 * k + 1))
        term //= xx
        k += 1
        sign = -sign
    return total


def _block(P, S0, S1, S2, S3, x, y, encrypt):
    """One call of 0x1003D2A0 (encrypt) / 0x1003D400 (decrypt) on (x, y); returns (x', y')."""
    if encrypt:
        p = P
        a, b, c, d, w, v = 0, 1, 2, 3, 17, 16
    else:
        p = P[::-1]
        a, b, c, d, w, v = 0, 1, 2, 3, 0, 1
    for _ in range(4):
        x ^= p[a]
        a += 4
        x, y = (
            (((S0[x >> 24] + S1[(x >> 16) & 255]) & M) ^ S2[(x >> 8) & 255])
            + S3[x & 255]
        ) & M ^ y ^ p[a - 3], x
        x, y = (
            (((S0[x >> 24] + S1[(x >> 16) & 255]) & M) ^ S2[(x >> 8) & 255])
            + S3[x & 255]
        ) & M ^ y ^ p[a - 2], x
        y = (
            (
                (((S0[x >> 24] + S1[(x >> 16) & 255]) & M) ^ S2[(x >> 8) & 255])
                + S3[x & 255]
            )
            & M
            ^ y
            ^ p[a - 1]
        )
        x ^= (
            (((S0[y >> 24] + S1[(y >> 16) & 255]) & M) ^ S2[(y >> 8) & 255])
            + S3[y & 255]
        ) & M
    return y ^ p[w], x ^ p[v]


def expand_key(key):
    """0x1003D560 followed by `flag = 1` (decrypt). Returns the 0x104C-byte key object."""
    init_p, init_s = _init_tables()
    P, S = list(init_p), [list(s) for s in init_s]
    j = 0
    for i in range(18):
        d = 0
        for _ in range(4):
            d = ((d << 8) | key[j]) & M
            j = (j + 1) % len(key)
        P[i] ^= d
    x = y = 0
    for i in range(0, 18, 2):
        x, y = _block(P, S[0], S[1], S[2], S[3], x, y, True)
        P[i], P[i + 1] = x, y
    for b in range(4):
        for i in range(0, 256, 2):
            x, y = _block(P, S[0], S[1], S[2], S[3], x, y, True)
            S[b][i], S[b][i + 1] = x, y
    ko = bytearray(KEYOBJ_SIZE)
    ko[:72] = struct.pack("<18I", *P)
    for i in range(4):
        ko[0x48 + i * 0x400 : 0x48 + (i + 1) * 0x400] = struct.pack("<256I", *S[i])
    ko[0x1048:0x104C] = struct.pack("<I", 1)
    return bytes(ko)


class ModCipher:
    def __init__(self, key_obj):
        self.P = list(struct.unpack("<18I", key_obj[:72]))
        self.S0 = struct.unpack("<256I", key_obj[0x48:0x448])
        self.S1 = struct.unpack("<256I", key_obj[0x448:0x848])
        self.S2 = struct.unpack("<256I", key_obj[0x848:0xC48])
        self.S3 = struct.unpack("<256I", key_obj[0xC48:0x1048])
        P, S0, S1, S2, S3 = self.P, self.S0, self.S1, self.S2, self.S3

        def enc(block):
            x = struct.unpack_from("<I", block)[0]
            y = struct.unpack_from("<I", block, 4)[0]
            esi = 8
            for _ in range(4):
                x ^= P[(esi - 8) >> 2]
                esi += 16
                x, y = (
                    (((S0[x >> 24] + S1[(x >> 16) & 255]) & M) ^ S2[(x >> 8) & 255])
                    + S3[x & 255]
                ) & M ^ y ^ P[(esi - 0x14) >> 2], x
                x, y = (
                    (((S0[x >> 24] + S1[(x >> 16) & 255]) & M) ^ S2[(x >> 8) & 255])
                    + S3[x & 255]
                ) & M ^ y ^ P[(esi - 0x10) >> 2], x
                y = (
                    (
                        (((S0[x >> 24] + S1[(x >> 16) & 255]) & M) ^ S2[(x >> 8) & 255])
                        + S3[x & 255]
                    )
                    & M
                    ^ y
                    ^ P[(esi - 0xC) >> 2]
                )
                x ^= (
                    (((S0[y >> 24] + S1[(y >> 16) & 255]) & M) ^ S2[(y >> 8) & 255])
                    + S3[y & 255]
                ) & M
            return struct.pack("<II", P[17] ^ y, P[16] ^ x)

        def dec(block):
            x = struct.unpack_from("<I", block)[0]
            y = struct.unpack_from("<I", block, 4)[0]
            esi = 0x3C
            for _ in range(4):
                x ^= P[(esi + 8) >> 2]
                esi -= 16
                x, y = (
                    (((S0[x >> 24] + S1[(x >> 16) & 255]) & M) ^ S2[(x >> 8) & 255])
                    + S3[x & 255]
                ) & M ^ y ^ P[(esi + 0x14) >> 2], x
                x, y = (
                    (((S0[x >> 24] + S1[(x >> 16) & 255]) & M) ^ S2[(x >> 8) & 255])
                    + S3[x & 255]
                ) & M ^ y ^ P[(esi + 0x10) >> 2], x
                y = (
                    (
                        (((S0[x >> 24] + S1[(x >> 16) & 255]) & M) ^ S2[(x >> 8) & 255])
                        + S3[x & 255]
                    )
                    & M
                    ^ y
                    ^ P[(esi + 0xC) >> 2]
                )
                x ^= (
                    (((S0[y >> 24] + S1[(y >> 16) & 255]) & M) ^ S2[(y >> 8) & 255])
                    + S3[y & 255]
                ) & M
            return struct.pack("<II", P[0] ^ y, P[1] ^ x)

        self.encrypt = enc
        self.decrypt = dec


def _xor8(a, b):
    return bytes(a[i] ^ b[i] for i in range(8))


def cbc(cipher, data, decrypt=True, iv=b"\x00" * 8):
    """0x10038850: in place CBC over whole 8-byte blocks; a partial tail block is left untouched."""
    n = len(data) // 8
    out = bytearray(data)
    prev = iv
    op = cipher.decrypt if decrypt else cipher.encrypt
    for i in range(n):
        o = i * 8
        c = bytes(out[o : o + 8])
        out[o : o + 8] = _xor8(op(c), prev)
        prev = c
    return bytes(out)
