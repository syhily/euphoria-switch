#!/usr/bin/env python3
"""SteelBox container cipher of 乐园.exe in plain Python (see emulate_stub.py).

Usage: blockcipher.py SCHEDULE_FILE < ENCRYPTED > DECRYPTED
SCHEDULE_FILE is the 60-byte key schedule written by emulate_stub.py (header_sched.bin).
"""

import sys
from pathlib import Path

SBOX = (Path(__file__).resolve().parent / "sbox_runtime.bin").read_bytes()


def decrypt_block(block, key):
    b = bytearray(block)
    k = key
    for _ in range(8):
        t = SBOX[k[3] ^ b[3]] ^ b[7]
        b[7] = t
        t = SBOX[k[0] ^ b[0]] ^ b[4]
        b[4] = t
        t = SBOX[k[2] ^ b[2]] ^ b[6]
        b[6] = t
        t = SBOX[k[1] ^ b[1]] ^ b[5]
        b[5] = t
        t = SBOX[k[4] ^ b[4]] ^ b[1]
        b[1] = t
        t = SBOX[b[5] ^ b[4]] ^ b[2]
        b[2] = t
        t = SBOX[k[5] ^ b[6]] ^ b[3]
        b[3] = t
        t = SBOX[k[6] ^ b[7]] ^ b[0]
        b[0] = t
        k = k[7:]
    for j in range(4):
        b[j + 4] = SBOX[k[j] ^ b[j]] ^ b[j + 4]
    return bytes(b)


def cbc_decrypt(data, key, iv=b"\x00" * 8):
    out = bytearray()
    prev = iv
    n = len(data) - (len(data) % 8)
    for i in range(0, n, 8):
        block = data[i : i + 8]
        dec = decrypt_block(block, key)
        out += bytes(a ^ b for a, b in zip(dec, prev))
        prev = block
    return bytes(out)


if __name__ == "__main__":
    key = Path(sys.argv[1]).read_bytes()
    data = Path(sys.argv[2]).read_bytes()
    out = cbc_decrypt(data, key)
    sys.stdout.buffer.write(out)
