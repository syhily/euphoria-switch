# Encryption of the Chinese Localization Patch in `乐园.exe`, and How to Decrypt It

> Target: `乐园.exe` (71,888,391 bytes, MD5 `4790d37861b76e7a52f5d438a1cecc96`), executable of the HD
> Chinese localization patch of *euphoria* (a same-size `game.exe` beside it is an instrumented analysis
> build). Scope: every encryption layer from `.exe` to localized assets, with keys, formats, and test
> vectors. All offsets are file offsets in this exact build.

## 1. Overview

The patch appends a ~69 MB encrypted virtual file system (VFS) to the executable without modifying the
original `pac\*.ypf` archives. Everything decrypts offline without an emulator or debugger.

| Layer | Protects | Cipher / encoding | Key |
| --- | --- | --- | --- |
| SteelBox container (shell stub) | protection module, engine image | Custom 64-bit byte cipher, CBC, IV = 0 | 15 bytes in plaintext header (§3) |
| VFS (`QUICKBOX` / `STELPACK`) | all localized assets | Blowfish-CBC, IV = 0, little-endian 32-bit halves (`swab`), then zlib per block | Two 15-byte MD5-derived keys (§5) |
| YPF archives (`UPDATE2.YPF`, `UPDATE3.YPF`) | images, scripts | None (index name/hash obfuscation only) | — |
| YSTB scripts (`.ybn`) | scenario text | Repeating 4-byte XOR, reset per region | `78 1B 73 30` |

Recovered for this build: 17 VFS files; unpacking `UPDATE2.YPF`/`UPDATE3.YPF` plus 3 standalone dummy PNGs
gives 464 scenario scripts (37,774 Chinese lines) and 332 PNGs (329 in `UPDATE2.YPF` + 3 dummies).

## 2. File layout

```text
0x000000  PE header (4 sections, ImageBase 0x400000)
0x001000  .text    shell stub
0x009000  .rdata   import table (50 kernel32 functions)
0x00A000  .data    large BSS
0x00D000  .rsrc   1.7 MB (YS_BIN activation records, dialogs)
0x1AA000  SteelBox container
            0x1AA1F8  protection module  (0x3EAF4 compressed, 358,912 bytes)
            0x1E8CEC  engine section table (0x1CC)
            0x2BF20F  win10comp.dll       (0x34C)
            0x2BF55B  name table          (0x7C)
0x2BF5D8  appended data, ~69 MB
            0x2BF5DB   data area: 1,722 encrypted blocks, back to back
            0x44897D7  STELPACK directory block (0x55A8 bytes)
            0x448ED7F  stream header      (0x30 bytes)
            0x448EDAF  catalog            (0x50 bytes)
            0x448EDFF  trailer            (8 bytes)
0x448EE07  end of file
```

SteelBox header field `+0x1BC` equals `file size - 8` (the VFS trailer offset); decryption starts at the end
of the file and works backwards.

## 3. Stage 1 — the SteelBox container

Produces the **protection module** (VFS code and catalog key secret).

**Header**: 8-byte magic at `0x1AA000` (`u32 a ^ u32 b == 0x4A4E414D ^ 0x554A4F58`), then a `0x1F0`-byte
header at `0x1AA008`. Ranges `[0x000,0x170)` and `[0x180,0x1F0)` are encrypted; plaintext key material at
`[0x170,0x180)` (first 15 bytes are the key):

```text
3f b3 cd 5e 6d 83 2c 1a 6b 75 f5 28 df 24 88 1a
```

Decrypted header lists four `{offset, size, crc32}` entries (protection module, `win10comp.dll`, engine
section table, name table).

**Block cipher**: 64-bit byte cipher using a 256-byte S-box generated deterministically by stub function
`0x401158`; `0x401244` expands the 15-byte key into a 60-byte schedule (8 rounds × 7 bytes + 4 final bytes).
One-block decryption (`k` advances 7 bytes per round):

```text
repeat 8 times:
    b[7] ^= S[k[3] ^ b[3]];  b[4] ^= S[k[0] ^ b[0]]
    b[6] ^= S[k[2] ^ b[2]];  b[5] ^= S[k[1] ^ b[1]]
    b[1] ^= S[k[4] ^ b[4]];  b[2] ^= S[b[5] ^ b[4]]
    b[3] ^= S[k[5] ^ b[6]];  b[0] ^= S[k[6] ^ b[7]]
    (advance k by 7)
b[4+j] ^= S[k[j] ^ b[j]]    for j = 0..3
```

**Mode and payloads**: CBC with zero IV over whole 8-byte blocks. Most entries decrypt to
`[u32 original length][data]` where `data` is zlib or packer LZ (`0x40182C`); a few are plain structures.
Engine image is eight sections in the section table, each CBC + zlib compressed with the container key.

Tools: `python3 tools/decrypt/emulate_stub.py [EXE]` (default `乐园.exe`; needs `unicorn`) runs the stub's
S-box, key schedule, CBC, and LZ in Unicorn and writes `sbox_runtime.bin`, `header_sched.bin` (60-byte
schedule), and `protection_module.bin` next to itself. `tools/decrypt/blockcipher.py` loads
`sbox_runtime.bin` from its own directory at import and decrypts stdin→stdout:
`python3 tools/decrypt/blockcipher.py header_sched.bin < ENCRYPTED > DECRYPTED`.

## 4. The protection module: cryptographic primitives

358,912-byte `STEELBOX` image. Code addresses below are `0x10000000 + offset in protection_module.bin`.

| Address | Purpose |
| --- | --- |
| `0x1002C736` | Obfuscated-string decoder |
| `0x100299A0` | MD5 of a C string → raw 16-byte digest |
| `0x1003D560` | Blowfish key schedule (`0x104C`-byte key object) |
| `0x1003D2A0` / `0x1003D400` | Blowfish encrypt / decrypt 8-byte block |
| `0x10038850` | CBC decrypt in place |
| `0x1003C4A0` / `0x1003C5B0` | CRC-32 / CRC-16 |
| `0x10039960` / `0x10039D50` | Open VFS (trailer, catalog) / open stream (header, directory) |
| `0x10038E90` | Read one file block (seek, read, CBC, zlib, CRC-16) |
| `0x10029E20` | Path to record key: `MD5(UTF-16LE(upper-case path))` |

### 4.1 Obfuscated strings

Decoder (`table` at module offset `0x8FA4`):

```text
s      = ((seed ^ 0x243190) - 0x243190) & 0xFFFF
out[i] = table[s + 1 + i] ^ ror8(table[s], i)
```

Examples (`seed`, length, string): `0x195E7B76`, `0x21` → `7233DA04FCF24B388408701CB1F874F3`;
`0x19B97A99`, 9 → `STELPACK`; `0x198C7A84`, 9 → `QUICKBOX`; `0x1606761E`, 13 → `kernel32.dll`.

### 4.2 Blowfish with little-endian block halves

Standard published Blowfish: standard π P-array/S-boxes (module offsets `0xF990`/`0xF9D8`, `P[0] =
0x243F6A88`, `S1[0] = 0xD1310BA6`), standard key schedule (XOR P with key read as big-endian u32 words
cyclically, then chain-encrypt zero blocks through all P and S entries), standard 16-round Feistel.

The **only** difference is block byte order: bytes 0–3 and 4–7 are two little-endian u32 halves. Reverse
each 4-byte half on input and output of standard big-endian Blowfish libraries:

```python
from Crypto.Cipher import Blowfish

def swab(b):                       # reverse both 4-byte halves of an 8-byte block
    return b[3::-1] + b[7:3:-1]

cipher = Blowfish.new(key, Blowfish.MODE_ECB)
plain = swab(cipher.decrypt(swab(block)))
```

Verified against pycryptodome 4.7.0 on 1,200 random blocks across nine key lengths and all four real
encrypted regions (0 mismatches). The `0x104C`-byte key object from `0x1003D560` holds 18 P dwords at
`+0x00`, four 256-dword S-boxes at `+0x48`/`+0x448`/`+0x848`/`+0xC48`, and direction flag at `+0x1048`
(`0` encrypt, `1` decrypt). VFS always passes key length 15.

### 4.3 CBC and checksums

`0x10038850` decrypts `floor(len / 8)` blocks in place with IV 0 (standard CBC chaining, trailing partial
block untouched). CRC-32 is standard `zlib.crc32`. Block checksum is CRC-16/ARC (reflected poly `0xA001`,
init 0, no final XOR): `crc = table[(crc ^ byte) & 0xFF] ^ (crc >> 8)`, table at module offset `0xF550`.

## 5. Keys

| Key | Derivation | Value (hex) |
| --- | --- | --- |
| Catalog key | `MD5("7233DA04FCF24B388408701CB1F874F3")[:15]` (raw digest bytes, not hex ASCII) | `225d7483c2d911193674ba59b36e1b` |
| Stream key | First 15 bytes of catalog table-2 digest (`MD5("password")`) | `5f4dcc3b5aa765d61d8327deb882cf` |
| YSTB key | Derived from `YS_BIN` (§8.1) | `78 1b 73 30` |

Common mistakes: using ASCII hex characters of the secret or taking hex-string bytes instead of raw
`MD5(...).digest()[:15]` (length 15 is hard-coded at the call site).

## 6. Virtual file system format (`QUICKBOX` / `STELPACK`)

All structures below use `Blowfish_CBC_le` (zero IV, standard CBC with `swab` around each block).

### 6.1 Trailer (8 bytes at `file size - 8`)

One block decrypted with catalog key: `{ u32 catalog_size, u32 catalog_crc32 }`.

### 6.2 Catalog (`catalog_size` bytes before trailer, decrypted with catalog key)

```text
u32 table1_offset, table1_count          # streams
u32 table2_offset, table2_count          # keys
... length-prefixed names (u8 length, bytes, 00)

table 1 entry: { u32 stream_offset, u32 name_offset }        # 8 bytes
table 2 entry: { u32 id, u32 name_offset, u8 digest[16] }    # 0x18 bytes
```

A stream uses table-2 entry with the same name (this build: one stream `default`). Decrypted catalog:

```text
2a000000 01000000 32000000 01000000 00000000 00000000
07 "default" 00  07 "default" 00
7fed4804 19000000                      # stream at 0x0448ED7F, name at catalog+0x19
01000000 22000000 5f4dcc3b5aa765d61d8327deb882cf99 000000000000
```

### 6.3 Stream header (`0x30` bytes at `stream_offset`, decrypted with stream key)

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0x00 | 4 | Directory block offset (`dir_off`) | `0x044897D7` |
| 0x04 | 4 | Directory block size (`dir_size`) | `0x55A8` |
| 0x08 | 4 | Default/name record offset rel. to directory | `0x54E6` |
| 0x0C | 4 | Data reference (`data_ref`) | `0x041CF7A4` |
| 0x10 | 4 | Directory block CRC-32 (`dir_crc`) | `0x332EC704` |
| 0x14 | 4 | Record table offset rel. to directory (`table_off`) | `0x5556` |
| 0x18 | 4 | Record table count (`table_count`) | 19 |
| 0x1C | 4 | Unused | `0x088B103D` |
| 0x20 | 8 | Zero | |
| 0x28 | 8 | Magic `STELPACK` | |

`delta = stream_offset - data_ref` (`0x2BF5DB` here) converts block offsets to file offsets. Decrypting the
first 12 bytes of the data area with the stream key gives `QUICKBOX` + `u32 0x0270D68A` (purpose unknown);
the first file block starts at `delta + 0xC`. Directory block sits immediately before the stream header.

### 6.4 Directory block and records

Directory block is CRC-32 checked and starts with `u32 0x075BCD15`, followed by back-to-back records;
record table at `table_off` holds `table_count` `u32` record offsets relative to directory block start.

Record header is `0x34` bytes (`struct "<5I16s4I"`):

| Offset | Size | Field |
| --- | --- | --- |
| 0x00 | 20 | Five `u32`, zero for files |
| 0x14 | 16 | MD5 of upper-case path (§9) |
| 0x24 | 4 | File CRC-32 (zero for all files in this build) |
| 0x28 | 4 | Flags (`0x80000001` bit 31 set = directory node, else file `flags = 7`) |
| 0x2C | 4 | Uncompressed size |
| 0x30 | 4 | Entry count `count` |
| 0x34 | … | Entries (`count` items) |

Directory node entries are `count` `u32` child-record offsets relative to directory block start. File
entries are 12-byte block descriptors (`struct "<HHHHI"`, parsed by `stelpack_extract.py` at `off + 0x34 + i*12`):

| Entry offset | Size | Field |
| --- | --- | --- |
| 0 | 2 | Stored size (multiple of 8) |
| 2 | 2 | Original uncompressed size |
| 4 | 2 | Flags: `4` = Blowfish-CBC, `2` = zlib (`6` = both) |
| 6 | 2 | CRC-16 of uncompressed block |
| 8 | 4 | Block offset relative to `delta` |

### 6.5 Data blocks

Each block is ≤ 48 KB uncompressed, independent (own zero IV and own zlib stream). A file is the
concatenation of its blocks. In this build 1,722 blocks tile `delta + 0xC` to the directory block without
gaps (903 encrypted+compressed, 819 encrypted-only), totaling 84,008,154 uncompressed bytes.

### 6.6 Decryption procedure

```text
catalog_key = MD5("7233DA04FCF24B388408701CB1F874F3").digest()[:15]
size, crc   = unpack("<II", swab(Blowfish_ECB(catalog_key).decrypt(swab(exe[-8:]))))
catalog     = Blowfish_CBC_le(catalog_key, exe[-8-size : -8])   # check crc32

for stream in catalog.table1:
    key       = matching table2 entry (by stream name).digest[:15]
    header    = Blowfish_CBC_le(key, exe[stream.offset : stream.offset + 0x30])
    assert header[0x28:] == b"STELPACK"
    directory = Blowfish_CBC_le(key, exe[header.dir_off : header.dir_off + header.dir_size])
    assert crc32(directory) == header.dir_crc
    delta     = stream.offset - header.data_ref

    for record in records(directory, header.table_off, header.table_count):
        if record.flags & 0x80000000: continue
        for stored, original, bflags, bcrc, boff in record.blocks:
            data = exe[boff + delta : boff + delta + stored]
            if bflags & 4: data = Blowfish_CBC_le(key, data)
            if bflags & 2: data = zlib.decompress(data)
            data = data[:original]      # check crc16(data) == bcrc
```

`stelpack_extract.py` also handles a stream-header indirection via a `QUICKBOX` tag (not needed for the
direct `0x448ED7F` header here).

## 7. YPF archives

The two VFS archives are standard YU-RIS YPF version 292 (unencrypted payloads), with obfuscated index:

- 32-byte header: `YPF\0`, version, entry count, index size.
- Per entry: `u32` CRC-32 of name; 1-byte name length decoded via `TABLE[0xFF - byte]` (identity table with
  12 swapped pairs); name XOR `0xFF` (CP932); metadata `{u8 type, u8 compressed, u32 uncompressed, u32
  compressed, offset, payload hash}` (18 bytes for version < 479 with `u32` offset + Adler-32 hash; 22 bytes
  for later versions with `u64` offset + MurmurHash2).

`tools/decrypt/extract_ypf.py ARCHIVE [OUTPUT] [--check]` unpacks and verifies both metadata layouts. The
runtime `yu-vfs` parser (`crates/yu-vfs/src/ypf.rs`, `ypf/profile.rs`, `ypf/parse.rs`) is narrower: only
the 18-byte entry metadata (`ENTRY_META_LEN = 18`) of its fixed `YPF_PROFILE`, `u32` offset, zlib only, CRC-32
name hash with XOR `0xff` key, and always verifies Adler-32 payload hash (`verify_payload_hash` rejects
mismatches with `YPF_CHECKSUM`). Version 292 archives match that profile and pass these checks.

## 8. Scripts: YSTB (engine 0.474, V5 layout)

### 8.1 Key

Engine derives a 32-bit value from `YS_BIN` (50,000 records × 28 bytes: SHA-1 + two u32 shares): every
record's two shares sum to `0x781B7330`, stored big-endian at `0x7E58C8` in this executable and used as
XOR key `78 1B 73 30` (specific to this binary, not `euphoriaHD.exe`).

### 8.2 Layout

32-byte header (`YSTB`, version `474`, command count, byte sizes of regions A–D) followed by four regions
(engine **V5** script format). **Each region is XORed starting at key byte 0** (engine code `0x44A963`;
key index resets at each region boundary).

| Region | Size | Content |
| --- | --- | --- |
| A | count × 4 | `{u8 opcode, u8 argument count, u16}` |
| B | total args × 12 | `{u8 argument kind, u8, u16 scratch, u32 length, u32 offset into C}` |
| C | variable | Argument expression data |
| D | count × 4 | Source line number of each command |

Region A's last two bytes per entry are zero, exposing the key directly (`yst00138.ybn`):

```text
stored : 66 18 73 30  5f 19 73 30  5f 19 73 30 ...
XOR    : 1e 03 00 00  27 02 00 00  27 02 00 00      # command 0x1E with 3 args, 0x27 with 2, ...
```

`opcode` is the 0-based slot in `ysc.ybn` ([`§3 Command slots`](reverse/03-command-schema.md#3-command-slots-handler-tables-and-containers-s-u-c)).

### 8.3 Argument data

Arguments are sequences of tagged items (`tag, u16 length, data` for tags `< 0x80`); remaining tags are
operators not needed for text extraction:

| Tag | Meaning |
| --- | --- |
| `0x4D` | Quoted string: `u16 length`, bytes including both `"` |
| `0x48` | Variable reference (`u8 kind`, `u16 index`) |
| `0x4C` / `0x49` / `0x42` | 64-bit / 32-bit / 8-bit integer |
| `0xD5` | Run of bytes all `>= 0x80`, ending at first byte `< 0x80` |

### 8.4 Where the text is

Command `0x5B` (`WORD`) has one argument containing one line of plain GBK dialogue/narration with no tag or
length prefix (`角色名「台词」` or plain narration). All 37,774 lines in 453 of 464 scripts decode as valid
GBK. `0x4D` strings mostly hold identifiers/asset names (some Chinese; non-ASCII leftovers are often Shift-JIS,
so try both encodings).

## 9. File names in the VFS

Records carry no names; lookup key is `MD5(UTF-16LE(upper-case path))` with `\` separators (`0x10029E20`).
All 17 names (recovered from script strings, original `pac\`, and the two DLLs):

| Path | Size | Content |
| --- | --- | --- |
| `PAC\UPDATE2.YPF` | 48,205,403 | 329 PNGs: 284 Japanese `cgsys` replacements, 45 new (`cg\ev\ev_kan_h10_*`) |
| `PAC\UPDATE3.YPF` | 10,482,218 | 464 scripts `ysbin\yst*.ybn` |
| `1.TTF`, `2.TTF` | 10.0 MB, 12.1 MB | Fonts |
| `LOGPRINT.DLL` | 6,144 | Subtitle renderer (VSFilter via csri) |
| `AUTOSUB.DLL` | 19,456 | DirectShow subtitle filter |
| `OP.ASS` | 99,402 | Opening movie subtitles |
| `KAN_COMENT`, `RIN_COMMENT`, `RIK_COMMENT`, `NEM_COMMENT`, `NAT_COMMENTE`, `MIY_COMMENT` (`.ASS`) | 2–3 KB | Staff commentary subtitles |
| `YSHPD.DAT` | 10 | Activation code `DBQ24V7NN7` |
| `DUMMY012345678901234\DUMMY1/2/3.PNG` | 0.7–1.4 MB | Three 1280×768 placeholder images |

## 10. Test vectors

Hex strings are stored bytes (already little-endian halves). `E`/`D` are single-block Blowfish.

```text
catalog key (hex)                          225d7483c2d911193674ba59b36e1b
E(0000000000000000), catalog key           651022790c752cab

trailer at 0x448EDFF, ciphertext           e24a280d59fa9dd0
trailer, plaintext                         50000000ccf02330
                                           # size 0x50, CRC 0x3023F0CC

catalog at 0x448EDAF, ciphertext (10 blocks)
571f3c4064707b6108257674e99d14e2f7e1b249d7c1f99794784561ca0efc130462f9faa203b822267f5578bbf24e6979861bf2751154ae4a08643ea5623f36149032514b21eaddfc854ea984eabb08

stream key (hex)                           5f4dcc3b5aa765d61d8327deb882cf
E(0000000000000000), stream key            d1a1106ff099b879
D(0000000000000000), stream key            7312ef59b92fc42e

stream header at 0x448ED7F, ciphertext (6 blocks)
e961b334e0b5bd292fa2c98dd80f28e4dbd0971a535da7adc67e1ee969094df3fab4a9d65a2befc2d91d55acc539e87c
stream header, plaintext
d7974804a8550000e6540000a4f71c0404c72e3356550000130000003d108b0800000000000000005354454c5041434b

data area at 0x2BF5DB, ciphertext          f6d5a5ba9895f07bdbf52b00af2e9770
same bytes decrypted (CBC from 0x2BF5DB)   515549434b424f588ad6700249dd7e20   # "QUICKBOX" ...
```

## 11. Reference implementation

Scripts in [`tools/decrypt/`](../tools/decrypt/). Pure-Python scripts use only Python 3 stdlib;
`emulate_stub.py` needs `unicorn`; minimal snippets use `pycryptodome`.

| File | Usage / function |
| --- | --- |
| `tools/decrypt/stelpack_extract.py` | `乐园.exe [OUT] [--names FILE]` → `OUT/vfs/` files, `OUT/vfs_manifest.json`, unpacked YPFs (`OUT/ysbin/ysbin/*.ybn`) |
| `tools/decrypt/ystb_text.py` | `SCRIPTS_DIR OUTPUT_DIR [--key HEX]` (default `781b7330`) → `scenario_text.txt`/`.jsonl`, `strings.jsonl`, `by_script/*.txt` |
| `tools/decrypt/modcipher.py` | Pure-Python Blowfish (`expand_key`, `ModCipher`, `cbc`) |
| `tools/decrypt/extract_ypf.py` | `ARCHIVE [OUTPUT] [--check]` YPF unpacker with payload-hash verification |
| `tools/decrypt/emulate_stub.py`, `tools/decrypt/blockcipher.py` | SteelBox decryption (`emulate_stub.py` writes the three `.bin` files of §3) |

Run:

```sh
python3 tools/decrypt/stelpack_extract.py /path/to/乐园.exe OUT
python3 tools/decrypt/ystb_text.py OUT/ysbin/ysbin OUT/text
```

Verified on output: all 1,722 blocks pass CRC-16 and tile the data area; catalog and directory pass CRC-32;
all 793 YPF entries pass payload hashes; all 332 PNGs decode; all 37,774 lines map back to `.ybn` bytes.
Pure-Python `modcipher.py` takes ~2.5 min for full extraction; library Blowfish takes seconds.

### Minimal stream-opening snippet

Uses `pycryptodome`; assumes `n1 == n2 == 1` (for multiple streams match table-2 entries to streams by name):

```python
import hashlib, struct, zlib
from Crypto.Cipher import Blowfish

def swab(b):
    return b[3::-1] + b[7:3:-1]

def cbc_decrypt(key, data):
    ecb, prev, out = Blowfish.new(key, Blowfish.MODE_ECB), b"\0" * 8, bytearray()
    for i in range(0, len(data) // 8 * 8, 8):
        block = data[i:i + 8]
        out += bytes(a ^ b for a, b in zip(swab(ecb.decrypt(swab(block))), prev))
        prev = block
    return bytes(out)

exe = open("乐园.exe", "rb").read()
catalog_key = hashlib.md5(b"7233DA04FCF24B388408701CB1F874F3").digest()[:15]
size, crc = struct.unpack("<II", swab(Blowfish.new(catalog_key, Blowfish.MODE_ECB)
                                     .decrypt(swab(exe[-8:]))))
catalog = cbc_decrypt(catalog_key, exe[-8 - size:-8])
assert zlib.crc32(catalog) == crc
t1, n1, t2, n2 = struct.unpack_from("<4I", catalog)
stream_offset = struct.unpack_from("<I", catalog, t1)[0]
stream_key = catalog[t2 + 8:t2 + 24][:15]   # digest of the first table-2 entry
header = cbc_decrypt(stream_key, exe[stream_offset:stream_offset + 0x30])
assert header[0x28:] == b"STELPACK"
```
