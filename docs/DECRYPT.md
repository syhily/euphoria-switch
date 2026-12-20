# Encryption of the Chinese Localization Patch in `乐园.exe`, and How to Decrypt It

> Target: `乐园.exe` (71,888,391 bytes, MD5 `4790d37861b76e7a52f5d438a1cecc96`), the executable of the
> High-Definition Chinese localization patch of *euphoria*. A `game.exe` of the same size found next to
> it is an instrumented analysis build and is not the subject of this document.
> Scope: every encryption layer between the `.exe` and the localized assets, with keys, file formats,
> and test vectors. All offsets below are file offsets in this exact build.

## 1. Overview

The patch does not modify the original game's `pac\*.ypf` archives. Instead it appends a ~69 MB encrypted
virtual file system (VFS) to the executable, and the game reads localized files from there.

| Layer | Protects | Cipher / encoding | Key |
| --- | --- | --- | --- |
| SteelBox container (shell stub) | protection module, engine image | Custom 64-bit byte-oriented block cipher, CBC, IV = 0 | 15 bytes stored in plaintext in the container header |
| Virtual file system (`QUICKBOX` / `STELPACK`) | all localized assets | Blowfish, CBC, IV = 0 (little-endian 32-bit halves), then zlib per block | Two 15-byte keys derived through MD5 |
| YPF archives (`UPDATE2.YPF`, `UPDATE3.YPF`) | images, scripts | None (index obfuscation only) | — |
| YSTB scripts (`.ybn`) | scenario text | Repeating 4-byte XOR per region | `78 1B 73 30` |

The only real cryptography is Blowfish (differing only in the byte order of the two 32-bit halves of a
block). Everything decrypts offline with a standard Blowfish implementation, without an emulator,
debugger, or memory dump.

Results for this build: 17 files recovered from the VFS. Unpacking `UPDATE2.YPF` and `UPDATE3.YPF` and
counting the standalone dummy PNGs yields 464 scenario scripts (37,774 Chinese text lines) and 332 PNG
images (329 in `UPDATE2.YPF` plus 3 dummy placeholder PNGs).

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
            0x2BF5DB   data area: 1,722 encrypted blocks, laid out back to back
            0x44897D7  STELPACK directory block (0x55A8 bytes)
            0x448ED7F  stream header      (0x30 bytes)
            0x448EDAF  catalog            (0x50 bytes)
            0x448EDFF  trailer            (8 bytes)
0x448EE07  end of file
```

The field at SteelBox container header `+0x1BC` equals `file size - 8`, pointing at the VFS trailer.
Decryption therefore starts at the end of the file and works backwards.

## 3. Stage 1 — the SteelBox container

This is the packer's own protection layer. It matters here because it produces the **protection
module**, which contains the VFS code and the secret from which the VFS catalog key is derived.

**Header.** An 8-byte magic at `0x1AA000` (`u32 a ^ u32 b == 0x4A4E414D ^ 0x554A4F58`), followed by a
`0x1F0`-byte header at `0x1AA008`. Header bytes `[0x000,0x170)` and `[0x180,0x1F0)` are encrypted; bytes
`[0x170,0x180)` are plaintext key material:

```text
3f b3 cd 5e 6d 83 2c 1a 6b 75 f5 28 df 24 88 1a   (first 15 bytes are the key)
```

The decrypted header lists four `{offset, size, crc32}` entries: the protection module,
`win10comp.dll`, the engine section table, and a name table.

**Block cipher.** A 64-bit block cipher operating on bytes with a 256-byte S-box generated at startup by
stub function `0x401158` (deterministic, constant for this build). Function `0x401244` expands the
15-byte key into 60 bytes: 7 bytes per round for 8 rounds plus 4 bytes for final mixing. One-block
decryption (`k` walks the schedule):

```text
repeat 8 times, k advancing by 7 bytes each time:
    b[7] ^= S[k[3] ^ b[3]]
    b[4] ^= S[k[0] ^ b[0]]
    b[6] ^= S[k[2] ^ b[2]]
    b[5] ^= S[k[1] ^ b[1]]
    b[1] ^= S[k[4] ^ b[4]]
    b[2] ^= S[b[5] ^ b[4]]
    b[3] ^= S[k[5] ^ b[6]]
    b[0] ^= S[k[6] ^ b[7]]
b[4+j] ^= S[k[j] ^ b[j]]    for j = 0..3
```

**Mode and payloads.** CBC with zero IV over whole 8-byte blocks. Most entries decrypt to
`[u32 original length][data]`, where `data` is zlib or the packer's own LZ (stub function `0x40182C`);
a few are plain structures. The engine image is stored as eight sections in the section table, each
CBC-encrypted and zlib-compressed with the same container key.

`tools/decrypt/emulate_stub.py` runs the stub's S-box generator, key schedule, CBC, and LZ in Unicorn
and writes `sbox_runtime.bin`, `header_sched.bin` (60-byte schedule), and `protection_module.bin` next
to itself (it needs `unicorn` and takes the input exe path as `sys.argv[1]`, default `乐园.exe`).
`tools/decrypt/blockcipher.py` is the Python block cipher built from it; it loads `sbox_runtime.bin` from
its own directory at import time and is used as a stdin/stdout filter:
`python3 tools/decrypt/blockcipher.py SCHEDULE_FILE < ENCRYPTED > DECRYPTED` (e.g.
`.../header_sched.bin`).

## 4. The protection module: cryptographic primitives

The module is a 358,912-byte image starting with `STEELBOX`. Code addresses below are
`0x10000000 + offset in protection_module.bin`.

| Address | Purpose |
| --- | --- |
| `0x1002C736` | Obfuscated-string decoder |
| `0x100299A0` | MD5 of a C string, returns the raw 16-byte digest |
| `0x1003D560` | Blowfish key schedule (builds a `0x104C`-byte key object) |
| `0x1003D2A0` / `0x1003D400` | Blowfish encrypt / decrypt one 8-byte block |
| `0x10038850` | CBC, in place |
| `0x1003C4A0` / `0x1003C5B0` | CRC-32 / CRC-16 |
| `0x10039960` | Open the VFS (trailer, then catalog) |
| `0x10039D50` | Open a stream (header, then directory block) |
| `0x10038E90` | Read one file block (seek, read, CBC, zlib, CRC-16) |
| `0x10029E20` | File name to record key: `MD5(UTF-16LE(upper-case path))` |

### 4.1 Obfuscated strings

Strings such as magic values and the catalog secret are stored encoded. Decoder:

```text
s      = ((seed ^ 0x243190) - 0x243190) & 0xFFFF      # table at module offset 0x8FA4
out[i] = table[s + 1 + i] ^ ror8(table[s], i)
```

Examples (`seed`, length, result):

| Seed | Length | String |
| --- | --- | --- |
| `0x195E7B76` | 0x21 | `7233DA04FCF24B388408701CB1F874F3` |
| `0x19B97A99` | 9 | `STELPACK` |
| `0x198C7A84` | 9 | `QUICKBOX` |
| `0x1606761E` | 13 | `kernel32.dll` |

### 4.2 Blowfish with little-endian block halves

The cipher is standard published Blowfish:

- Initial P-array and S-boxes (module offsets `0xF990` and `0xF9D8`) are the standard hexadecimal digits
  of π (`P[0] = 0x243F6A88`, `S1[0] = 0xD1310BA6`).
- Key schedule is standard: XOR the P-array with the key read as big-endian 32-bit words (cyclically),
  then encrypt an all-zero block repeatedly, chaining each output through the remaining P entries and
  all S-box entries.
- The 16-round Feistel function is standard.

The **only** difference is the byte order within a block: bytes 0–3 are the first 32-bit half and bytes
4–7 the second, both little-endian. Libraries such as OpenSSL or pycryptodome read halves big-endian,
so each 4-byte half must be reversed on input and output:

```python
from Crypto.Cipher import Blowfish

def swab(b):                       # reverse both 4-byte halves of an 8-byte block
    return b[3::-1] + b[7:3:-1]

cipher = Blowfish.new(key, Blowfish.MODE_ECB)
plain = swab(cipher.decrypt(swab(block)))
```

Verified against pycryptodome 4.7.0 on 1,200 random blocks across nine key lengths and on all four real
encrypted regions of the file with zero mismatches. The `0x104C`-byte key object from `0x1003D560`
holds 18 P entries at `+0x00`, four S-boxes of 256 dwords at `+0x48`, `+0x448`, `+0x848`, `+0xC48`, and a
direction flag at `+0x1048` (`0` = encrypt, `1` = decrypt). The VFS always passes key length 15.

### 4.3 CBC and checksums

`0x10038850` decrypts `floor(length / 8)` blocks in place and leaves any trailing partial block
untouched. The IV arrives as two 32-bit words (always zero here); chaining uses the previous ciphertext
block as in standard CBC.

CRC-32 is standard `zlib.crc32`. The block checksum is CRC-16/ARC (reflected polynomial `0xA001`, initial
value 0, no final XOR): `crc = table[(crc ^ byte) & 0xFF] ^ (crc >> 8)`, table at module offset `0xF550`.

## 5. Keys

| Key | Derivation | Value (hex) |
| --- | --- | --- |
| Catalog key | `MD5("7233DA04FCF24B388408701CB1F874F3")[:15]` | `225d7483c2d911193674ba59b36e1b` |
| Stream key | First 15 bytes of the catalog's 16-byte digest (`MD5("password")`) | `5f4dcc3b5aa765d61d8327deb882cf` |
| YSTB key | Derived by the engine from `YS_BIN` (§8.1) | `78 1b 73 30` |

Two easy mistakes:

- `0x100299A0` returns the **raw 16-byte digest**, not a hex string; using the 15 ASCII characters of the
  secret as the Blowfish key produces garbage.
- The MD5 input for the catalog key is 32 characters long, and only the first 15 bytes of the digest are
  used because key length 15 is hard-coded at the call site.

## 6. Virtual file system format (`QUICKBOX` / `STELPACK`)

Every structure in this section uses Blowfish-CBC with zero IV (and `swab` half reversal), decrypted in
the order below.

### 6.1 Trailer (8 bytes at `file size - 8`)

One block decrypted with the catalog key:

```text
{ u32 catalog_size, u32 catalog_crc32 }
```

### 6.2 Catalog (`catalog_size` bytes immediately before the trailer)

```text
u32 table1_offset, table1_count          # streams
u32 table2_offset, table2_count          # keys
... length-prefixed names (u8 length, bytes, 00)

table 1 entry: { u32 stream_offset, u32 name_offset }        # 8 bytes
table 2 entry: { u32 id, u32 name_offset, u8 digest[16] }    # 0x18 bytes
```

A stream takes its key from the table-2 entry with the same name. This build has one stream named
`default`. Decrypted catalog:

```text
2a000000 01000000 32000000 01000000 00000000 00000000
07 "default" 00  07 "default" 00
7fed4804 19000000                      # stream at 0x0448ED7F, name at catalog+0x19
01000000 22000000 5f4dcc3b5aa765d61d8327deb882cf99 000000000000
```

### 6.3 Stream header (`0x30` bytes at the stream offset)

| Offset | Size | Field | Value |
| --- | --- | --- | --- |
| 0x00 | 4 | Directory block offset | `0x044897D7` |
| 0x04 | 4 | Directory block size | `0x55A8` |
| 0x08 | 4 | Default/name record offset relative to directory block | `0x54E6` |
| 0x0C | 4 | Data reference | `0x041CF7A4` |
| 0x10 | 4 | Directory block CRC-32 | `0x332EC704` |
| 0x14 | 4 | Record table offset relative to directory block | `0x5556` |
| 0x18 | 4 | Record table count | 19 |
| 0x1C | 4 | Unused | `0x088B103D` |
| 0x20 | 8 | Zero | |
| 0x28 | 8 | Magic `STELPACK` | |

The directory block sits immediately before the header. `delta = stream_offset - data_reference`
(`0x2BF5DB` here) converts the block offsets stored in records into file offsets.

Decrypting the first 12 bytes of the data area with the stream key yields `QUICKBOX` plus `u32 0x0270D68A` (purpose
undetermined). The first file block starts at `delta + 0xC`.

### 6.4 Directory block and records

CRC-32 checked. The block starts with `u32 0x075BCD15`, followed by records packed back to back. The
record table is `count` `u32` offsets relative to the start of the directory block.

Each record begins with a **`0x34`-byte header** (`<5I16s4I`):

| Offset | Size | Field |
| --- | --- | --- |
| 0x00 | 20 | Five `u32`, zero for files |
| 0x14 | 16 | MD5 of the upper-case path (§9) |
| 0x24 | 4 | File CRC-32 (zero for every file in this build) |
| 0x28 | 4 | Flags |
| 0x2C | 4 | Uncompressed size |
| 0x30 | 4 | Number of entries (`count`) |
| 0x34 | … | Entries (`count` items) |

If bit 31 of `flags` is set (`0x80000001`), the record is a directory node and its entries are `count`
`u32` child-record offsets relative to the start of the directory block. Otherwise it is a file
(`flags = 7`) and each entry is a 12-byte block descriptor:

| Entry offset | Size | Field |
| --- | --- | --- |
| 0 | 2 | Stored size (multiple of 8) |
| 2 | 2 | Original (uncompressed) size |
| 4 | 2 | Flags: `4` = Blowfish-CBC, `2` = zlib (`6` = both) |
| 6 | 2 | CRC-16 of the uncompressed block |
| 8 | 4 | Block offset relative to `delta` |

(`stelpack_extract.py` parses records at `off + 0x34 + i*12` with `struct "<HHHHI"`.)

### 6.5 Data blocks

A file is the concatenation of its blocks, each at most 48 KB before compression. Blocks are
independent: each has its own zero IV and, when compressed, its own zlib stream. In this build 1,722
blocks tile the data area without gaps from `delta + 0xC` up to the directory block (903 encrypted and
compressed, 819 encrypted only), totaling 84,008,154 uncompressed bytes.

### 6.6 Decryption procedure

```text
catalog_key = MD5("7233DA04FCF24B388408701CB1F874F3")[:15]
size, crc   = Blowfish_decrypt_le(catalog_key, exe[-8:])
catalog     = Blowfish_CBC_le(catalog_key, exe[-8-size : -8])   # check crc32

for stream in catalog.table1:
    key    = catalog.table2[stream.name].digest[:15]
    header = Blowfish_CBC_le(key, exe[stream.offset : stream.offset + 0x30])
    assert header[0x28:] == b"STELPACK"
    directory = Blowfish_CBC_le(key, exe[header.dir_off : header.dir_off + header.dir_size])
    assert crc32(directory) == header.dir_crc
    delta = stream.offset - header.data_ref

    for record in records(directory, header.table_off, header.table_count):
        if record.flags & 0x80000000: continue
        for stored, original, bflags, bcrc, boff in record.blocks:
            data = exe[boff + delta : boff + delta + stored]
            if bflags & 4: data = Blowfish_CBC_le(key, data)
            if bflags & 2: data = zlib.decompress(data)
            data = data[:original]      # check crc16(data) == bcrc
```

Here `Blowfish_CBC_le` applies the `swab` half-swap around standard Blowfish-CBC. (`stelpack_extract.py`
also handles a stream-header indirection through a `QUICKBOX` tag, which is not needed for the direct
`0x448ED7F` header in this build.)

## 7. YPF archives

The two archives inside the VFS are standard YU-RIS YPF files (version 292) and are not encrypted. Their
index is obfuscated:

- 32-byte header: `YPF\0`, version, entry count, index size.
- Per entry: `u32` CRC-32 of the name; one name-length byte decoded as `TABLE[0xFF - byte]` through a
  256-entry identity table with 12 pairs swapped; then the name XOR `0xFF` (CP932); then metadata
  `{u8 type, u8 compressed, u32 uncompressed, u32 compressed, offset, payload hash}`.
- Payload hash is Adler-32 with a 32-bit offset in the 18-byte metadata layout (version < 479), and
  MurmurHash2 with a 64-bit offset in the 22-byte layout.

`tools/decrypt/extract_ypf.py` (`archive` positional, optional `output` positional or `--check` to verify
without writing) unpacks and verifies them. Note that this offline unpacker supports both the 18-byte
and 22-byte index metadata layouts, whereas the Switch port's runtime `yu-vfs` parser was narrowed to
the single observed 474 `Meta18` profile (`ENTRY_META_LEN = 18` in `crates/yu-vfs/src/ypf.rs`, CRC32 name
hash XOR `0xff` key, Adler-32 payload hash, `u32` offset, zlib compression only; see
`crates/yu-vfs/src/ypf/profile.rs` and `crates/yu-vfs/src/ypf/parse.rs`). The patch's YPF files are
version 292 (18-byte layout), so their layout matches `yu-vfs`, but `yu-vfs` also enforces Adler-32/name-CRC
checks with its own `ChecksumPolicy` rather than MurmurHash2.

## 8. Scripts: YSTB (engine 0.474, V5 layout)

### 8.1 Key

The engine derives a 32-bit value from the `YS_BIN` resource (50,000 records of 28 bytes: SHA-1 plus two
32-bit shares). Every record's two shares add up to `0x781B7330`, which the engine stores big-endian at
`0x7E58C8` and uses as the 4-byte XOR key `78 1B 73 30`.

### 8.2 Layout

YSTB has a 32-byte header (`YSTB`, version `474`, command count, and byte sizes of the four regions A–D)
followed by four regions. This four-segment layout is the engine's **V5** script format (as opposed to
older V2 layouts). **Each region is XORed with the key starting at key byte 0** (engine code at
`0x44A963`); the key index resets at each region boundary.

| Region | Size | Content |
| --- | --- | --- |
| A | count × 4 | `{u8 opcode, u8 argument count, u16}` |
| B | total arguments × 12 | `{u8 argument kind, u8, u16 scratch, u32 length, u32 offset into C}` |
| C | variable | Argument expression data |
| D | count × 4 | Source line number of each command |

The first bytes of `yst00138.ybn` reveal the key directly because the last two bytes of every 4-byte
entry in region A are zero:

```text
stored : 66 18 73 30  5f 19 73 30  5f 19 73 30 ...
XOR    : 1e 03 00 00  27 02 00 00  27 02 00 00      # command 0x1E with 3 args, 0x27 with 2, ...
```

Here `opcode` is the 0-based index into the game's `ysc.ybn` command list
([`§3 Command slots and handler tables`](reverse/03-command-schema.md#3-command-slots-handler-tables-and-containers-s-u-c)
— relative to `docs/`).

### 8.3 Argument data

An argument is a sequence of tagged items encoding an expression. Items with a tag below `0x80` are
`tag, u16 length, data`; relevant tags:

| Tag | Meaning |
| --- | --- |
| `0x4D` | Quoted string: `u16 length`, then bytes including both `"` |
| `0x48` | Variable reference (`u8 kind`, `u16 index`) |
| `0x4C` / `0x49` / `0x42` | 64-bit / 32-bit / 8-bit integer |
| `0xD5` | Run of text bytes all `>= 0x80`, ending at the first byte below `0x80` |

Remaining tags are operators and are not needed to read text.

### 8.4 Where the text is

Command `0x5B` (`WORD`) has one argument that is one line of dialogue or narration stored as plain GBK
with no tag or length prefix. Lines look like `角色名「台词」` (speaker and line) or plain narration.
All 37,774 such lines in 453 of the 464 scripts decode as valid GBK.

Quoted strings (`0x4D`) mostly hold identifiers and asset names. A few contain Chinese, and most
non-ASCII ones are leftover Japanese in Shift-JIS, so try both encodings.

## 9. File names in the VFS

Records carry no file names. A path maps to its record by `MD5(UTF-16LE(upper-case path))` with
backslash separators (`0x10029E20`). Candidates came from script strings, the original `pac\` tree, and
the two DLLs; all 17 names were recovered:

| Path | Size | Content |
| --- | --- | --- |
| `PAC\UPDATE2.YPF` | 48,205,403 | 329 PNGs: 284 replacements for Japanese `cgsys`, 45 new (`cg\ev\ev_kan_h10_*`) |
| `PAC\UPDATE3.YPF` | 10,482,218 | 464 scripts `ysbin\yst*.ybn` |
| `1.TTF`, `2.TTF` | 10.0 MB, 12.1 MB | Fonts |
| `LOGPRINT.DLL` | 6,144 | Subtitle renderer (VSFilter through csri) |
| `AUTOSUB.DLL` | 19,456 | DirectShow subtitle filter |
| `OP.ASS` | 99,402 | Opening movie subtitles |
| `KAN_COMENT`, `RIN_COMMENT`, `RIK_COMMENT`, `NEM_COMMENT`, `NAT_COMMENTE`, `MIY_COMMENT` (`.ASS`) | 2–3 KB | Staff commentary subtitles |
| `YSHPD.DAT` | 10 | Activation code `DBQ24V7NN7` |
| `DUMMY012345678901234\DUMMY1/2/3.PNG` | 0.7–1.4 MB | Three 1280×768 placeholder images |

## 10. Test vectors

Hex block strings are the 8 bytes as stored (already in the little-endian half convention). `E` and `D`
are one Blowfish block encrypted and decrypted.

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

Scripts live in [`tools/decrypt/`](../tools/decrypt/). The four pure-Python extractors below need only
the Python 3 standard library; `emulate_stub.py` needs `unicorn`. The minimal snippet below uses
`pycryptodome` for brevity.

| File | Function |
| --- | --- |
| `tools/decrypt/stelpack_extract.py` | `乐园.exe [OUT] [--names FILE]` → VFS files under `OUT/vfs/` (manifest at `OUT/vfs_manifest.json`) plus unpacked YPF archives (e.g. `OUT/ysbin/ysbin/*.ybn`) |
| `tools/decrypt/ystb_text.py` | `SCRIPTS_DIR OUTPUT_DIR [--key HEX]` (default key `781b7330`) → UTF-8 text (`scenario_text.txt`, `scenario_text.jsonl`, `strings.jsonl`, `by_script/*.txt`) |
| `tools/decrypt/modcipher.py` | Pure-Python Blowfish transcribed from the module (`expand_key`, `ModCipher`, `cbc`) |
| `tools/decrypt/extract_ypf.py` | `ARCHIVE [OUTPUT] [--check]` YPF unpacker with payload-hash verification |
| `tools/decrypt/emulate_stub.py`, `tools/decrypt/blockcipher.py` | SteelBox container decryption (`emulate_stub.py` writes the three `.bin` files of §3) |

With `OUT` as the output directory:

```sh
python3 tools/decrypt/stelpack_extract.py /path/to/乐园.exe OUT
python3 tools/decrypt/ystb_text.py OUT/ysbin/ysbin OUT/text
```

Verification performed on the extracted output:

- All 1,722 blocks pass CRC-16 and tile the data area without gaps; catalog and directory block pass
  CRC-32.
- All 793 entries of the two YPF archives pass their payload hashes.
- All 332 PNG files decode completely.
- Every one of the 37,774 text lines maps back to its bytes in its `.ybn` file.

Extraction with the pure-Python cipher in `modcipher.py` takes about 2.5 minutes for the full file; a
library-backed Blowfish takes seconds.

### Minimal stream-opening snippet

Uses `pycryptodome` for brevity; with `n1 == n2 == 1` the first table-1 and first table-2 entries both
belong to stream `default` (with more streams, match table-2 entries to streams by name):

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
