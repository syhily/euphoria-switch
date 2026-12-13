# Encryption of the Chinese Localization Patch in `乐园.exe`, and How to Decrypt It

> Target: `乐园.exe` (71,888,391 bytes, MD5 `4790d37861b76e7a52f5d438a1cecc96`), the executable of the
> High-Definition Chinese localization patch of *euphoria*. A `game.exe` of the same size that may
> be found next to it is an instrumented build made during the analysis and is not the subject of
> this document.
> Scope: every encryption layer between the `.exe` and the localized assets, with keys, file formats
> and test vectors. All offsets below are file offsets in this exact build.

---

## 1. Summary

The patch does not modify the original game's `pac\*.ypf` archives. Instead it appends a **69 MB
encrypted virtual file system (VFS)** to the executable, and the game reads the localized files from
there.

| Layer | Protects | Cipher | Key |
|---|---|---|---|
| SteelBox container (shell stub) | protection module, engine image | custom 64-bit byte-oriented block cipher, CBC, IV = 0 | 15 bytes stored in plaintext in the container header |
| Virtual file system (`QUICKBOX` / `STELPACK`) | all localized assets | **Blowfish, CBC, IV = 0**, then zlib per block | two 15-byte keys derived through MD5 |
| YPF archives (`UPDATE2.YPF`, `UPDATE3.YPF`) | images, scripts | none (index obfuscation only) | — |
| YSTB scripts (`.ybn`) | scenario text | repeating 4-byte XOR | `78 1B 73 30` |

The only real cryptography is Blowfish, used unmodified apart from the byte order of the two 32-bit
halves of a block. Everything decrypts offline with any standard Blowfish implementation; no
emulator, debugger or memory dump is needed.

Results for this build: 17 files recovered from the VFS, among them 329 localized PNG images and
464 scenario scripts containing 37,774 lines of Chinese text.

---

## 2. File layout

```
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
0x2BF5D8  appended data, 69 MB
            0x2BF5DB   data area: 1,722 encrypted blocks, laid out back to back
            0x44897D7  STELPACK directory block (0x55A8 bytes)
            0x448ED7F  stream header      (0x30 bytes)
            0x448EDAF  catalog            (0x50 bytes)
            0x448EDFF  trailer            (8 bytes)
0x448EE07  end of file
```

The field at container header `+0x1BC` equals `file size - 8`, i.e. it points at the trailer. The
decryption therefore starts at the very end of the file and works backwards.

---

## 3. Stage 1 — the SteelBox container

This layer is the packer's own protection and is not specific to the localization. It matters only
because it produces the **protection module**, which contains the VFS code and the secret the VFS
keys are derived from.

**Header.** An 8-byte magic at `0x1AA000` (`u32 a ^ u32 b == 0x4A4E414D ^ 0x554A4F58`), followed by
a `0x1F0`-byte header at `0x1AA008`. Bytes `[0x000,0x170)` and `[0x180,0x1F0)` of the header are
encrypted; bytes `[0x170,0x180)` are plaintext and hold the key material:

```
3f b3 cd 5e 6d 83 2c 1a 6b 75 f5 28 df 24 88 1a        (first 15 bytes are the key)
```

Once decrypted the header lists four entries as `{offset, size, crc32}` triples: the protection
module, `win10comp.dll`, the engine section table and a name table.

**Block cipher.** A 64-bit block cipher operating on bytes with a 256-byte S-box. The S-box is
generated at start-up by the stub (function `0x401158`); the generator is deterministic, so the table
is a constant for this build. The 15-byte key is expanded by `0x401244` into 60 bytes: 7 bytes per
round for 8 rounds, plus 4 bytes for a final mixing step. Decryption of one block (`k` walks the
schedule):

```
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

**Mode and payloads.** CBC with a zero IV over whole 8-byte blocks. Most entries decrypt to
`[u32 original length][data]`, where the data is either zlib or the packer's own LZ (stub function
`0x40182C`); a few are plain structures. The engine image is stored as eight sections described by the
section table, each one CBC-encrypted and zlib-compressed with the same container key.

`switch/tools/decrypt/emulate_stub.py` runs the stub's S-box generator, key schedule, CBC and LZ in Unicorn and
writes `sbox_runtime.bin`, `header_sched.bin` (the 60-byte key schedule) and the decrypted
`protection_module.bin` next to itself. `switch/tools/decrypt/blockcipher.py` is the Python decryption that came
out of it; it reads the captured S-box and takes the schedule file as its argument.

---

## 4. The protection module: cryptographic primitives

The module is a 358,912-byte image starting with `STEELBOX`. Code addresses below are given as
`0x10000000 + offset in protection_module.bin`.

| Address | Purpose |
|---|---|
| `0x1002C736` | obfuscated-string decoder |
| `0x100299A0` | MD5 of a C string, returns the **raw 16-byte digest** |
| `0x1003D560` | Blowfish key schedule, builds a 0x104C-byte key object |
| `0x1003D2A0` / `0x1003D400` | encrypt / decrypt one 8-byte block |
| `0x10038850` | CBC, in place |
| `0x1003C4A0` / `0x1003C5B0` | CRC-32 / CRC-16 |
| `0x10039960` | open the VFS: trailer, then catalog |
| `0x10039D50` | open a stream: header, then directory block |
| `0x10038E90` | read one file block: seek, read, CBC, zlib, CRC-16 |
| `0x10029E20` | file name to record key: `MD5(UTF-16LE(upper-case path))` |

### 4.1 Obfuscated strings

Strings such as the magic values and the secret are not stored in clear. The decoder is:

```
s      = ((seed ^ 0x243190) - 0x243190) & 0xFFFF      table at module offset 0x8FA4
out[i] = table[s + 1 + i] ^ ror8(table[s], i)
```

Examples (seed, length, result):

| Seed | Length | String |
|---|---|---|
| `0x195E7B76` | 0x21 | `7233DA04FCF24B388408701CB1F874F3` |
| `0x19B97A99` | 9 | `STELPACK` |
| `0x198C7A84` | 9 | `QUICKBOX` |
| `0x1606761E` | 13 | `kernel32.dll` |

### 4.2 Block cipher: Blowfish with little-endian halves

The cipher is the published Blowfish, unchanged:

- The initial P-array and S-boxes are copied from the module (`0xF990` and `0xF9D8`) and are the
  standard constants, i.e. the hexadecimal digits of the fractional part of π
  (`P[0] = 0x243F6A88`, `S1[0] = 0xD1310BA6`).
- The key schedule is the standard one: XOR the P-array with the key read as big-endian 32-bit words
  (cyclically), then repeatedly encrypt an all-zero block, each output replacing the next two P
  entries and afterwards all S-box entries.
- The round function and the 16 rounds are the standard ones.

The **only** difference is the byte order inside a block: bytes 0–3 are the first 32-bit half and
bytes 4–7 the second, both little-endian. Libraries such as OpenSSL or pycryptodome read the halves
big-endian, so each 4-byte half has to be reversed on the way in and on the way out:

```python
from Crypto.Cipher import Blowfish

def swab(b):                       # reverse both 4-byte halves of an 8-byte block
    return b[3::-1] + b[7:3:-1]

cipher = Blowfish.new(key, Blowfish.MODE_ECB)
plain = swab(cipher.decrypt(swab(block)))
```

This equivalence was checked against pycryptodome 4.7.0 on 1,200 random blocks with keys of nine
different lengths, and on the four real encrypted regions of this file, with no mismatch.

The key object laid out by `0x1003D560` is 0x104C bytes: 18 P entries at `+0x00`, four S-boxes of
256 dwords at `+0x48`, `+0x448`, `+0x848`, `+0xC48`, and a direction flag at `+0x1048`
(0 = encrypt, 1 = decrypt). The key length is a parameter; the VFS always passes 15.

### 4.3 CBC

`0x10038850` decrypts in place over `floor(length / 8)` blocks. A partial block at the end is left
untouched. The IV arrives as two 32-bit words and is always zero here; the chaining value is the
ciphertext of the previous block, as in ordinary CBC.

### 4.4 Checksums

CRC-32 is the standard one (`zlib.crc32`). The block checksum is CRC-16/ARC (reflected polynomial
`0xA001`, initial value 0, no final XOR): `crc = table[(crc ^ byte) & 0xFF] ^ (crc >> 8)`, table at
module offset `0xF550`.

---

## 5. Keys

| Key | Derivation | Value (hex) |
|---|---|---|
| Catalog key | `MD5("7233DA04FCF24B388408701CB1F874F3")`, first 15 bytes | `225d7483c2d911193674ba59b36e1b` |
| Stream key | first 15 bytes of the 16-byte digest stored in the catalog; that digest is `MD5("password")` | `5f4dcc3b5aa765d61d8327deb882cf` |
| YSTB key | derived by the engine from the `YS_BIN` resource (section 8) | `78 1b 73 30` |

Two details are easy to get wrong:

- `0x100299A0` returns the **raw digest**, not a hex string. Using the 15 ASCII characters of the
  secret as the key yields garbage.
- The string passed to MD5 for the catalog key is 32 characters long; only the first 15 bytes of its
  digest are used, because the key length 15 is hard-coded at the call site.

---

## 6. Virtual file system format (`QUICKBOX` / `STELPACK`)

Everything in this section is Blowfish-CBC with a zero IV, decrypted in the order below.

### 6.1 Trailer — 8 bytes at `file size - 8`

A single Blowfish block, decrypted with the catalog key:

```
{ u32 catalog_size, u32 catalog_crc32 }
```

### 6.2 Catalog — `catalog_size` bytes before the trailer

```
u32 table1_offset, table1_count          streams
u32 table2_offset, table2_count          keys
... length-prefixed NUL-terminated names (u8 length, bytes, 00)

table 1 entry: { u32 stream_offset, u32 name_offset }        8 bytes
table 2 entry: { u32 id, u32 name_offset, u8 digest[16] }    0x18 bytes
```

A stream takes its key from the table-2 entry with the same name. This build has one stream named
`default`. Decrypted catalog:

```
2a000000 01000000 32000000 01000000 00000000 00000000
07 "default" 00  07 "default" 00
7fed4804 19000000                      stream at 0x0448ED7F, name at +0x19
01000000 22000000 5f4dcc3b5aa765d61d8327deb882cf99 000000000000
```

### 6.3 Stream header — 0x30 bytes at the stream offset

| Offset | Size | Field | Value |
|---|---|---|---|
| 0x00 | 4 | directory block offset | `0x044897D7` |
| 0x04 | 4 | directory block size | `0x55A8` |
| 0x08 | 4 | offset of the default record, relative to the directory block | `0x54E6` |
| 0x0C | 4 | data reference | `0x041CF7A4` |
| 0x10 | 4 | directory block CRC-32 | `0x332EC704` |
| 0x14 | 4 | record table offset, relative to the directory block | `0x5556` |
| 0x18 | 4 | record table count | 19 |
| 0x1C | 4 | unused | `0x088B103D` |
| 0x20 | 8 | zero | |
| 0x28 | 8 | magic | `STELPACK` |

The header is validated by its `STELPACK` trailer. The directory block sits immediately before the
header. `delta = stream_offset - data_reference = 0x2BF5DB` converts the block offsets stored in the
records into file offsets.

The stream key also decrypts the first 12 bytes of the data area to `QUICKBOX` + `u32 0x0270D68A`
(purpose not determined), which is where the format name comes from. The first file block starts at
`delta + 0xC`.

### 6.4 Directory block

CRC-32 checked. It starts with `u32 0x075BCD15`, followed by the records back to back. The record
table is an array of `count` offsets relative to the start of the block.

**Record** (0x34-byte header):

| Offset | Size | Field |
|---|---|---|
| 0x00 | 20 | five `u32`, zero for files |
| 0x14 | 16 | MD5 of the path, see section 9 |
| 0x28 | 4 | file CRC-32 (zero for every file in this build) |
| 0x2C | 4 | flags |
| 0x30 | 4 | uncompressed size |
| 0x34 | 4 | number of entries |
| 0x38 | n × 12 | entries |

If bit 31 of `flags` is set the record is a directory node and the entries are `u32` offsets of child
records (flags `0x80000001`). Otherwise the record is a file (flags 7) and the entries are block
descriptors:

| Offset | Size | Field |
|---|---|---|
| 0 | 2 | stored size (multiple of 8) |
| 2 | 2 | original size |
| 4 | 2 | flags: 4 = Blowfish-CBC, 2 = zlib (6 = both) |
| 6 | 2 | CRC-16 of the original data |
| 8 | 4 | offset, relative to `delta` |

### 6.5 Data blocks

A file is the concatenation of its blocks, each at most 48 KB before compression. Every block is
independent: it has its own zero IV and, when compressed, its own zlib stream. In this build 1,722
blocks tile the data area without gaps from `delta + 0xC` up to the directory block (903 encrypted
and compressed, 819 encrypted only), 84,008,154 bytes in total once decompressed.

### 6.6 Decryption procedure

```
catalog_key = MD5("7233DA04FCF24B388408701CB1F874F3")[:15]
size, crc   = Blowfish_decrypt(catalog_key, exe[-8:])
catalog     = Blowfish_CBC(catalog_key, exe[-8-size : -8])          # check crc

for stream in catalog.table1:
    key    = catalog.table2[stream.name].digest[:15]
    header = Blowfish_CBC(key, exe[stream.offset : stream.offset + 0x30])
    assert header[0x28:] == b"STELPACK"
    directory = Blowfish_CBC(key, exe[header.dir_off : header.dir_off + header.dir_size])
    assert crc32(directory) == header.dir_crc
    delta = stream.offset - header.data_ref

    for record in records(directory, header.table_off, header.table_count):
        if record.flags & 0x80000000: continue
        for stored, original, bflags, bcrc, boff in record.blocks:
            data = exe[boff + delta : boff + delta + stored]
            if bflags & 4: data = Blowfish_CBC(key, data)
            if bflags & 2: data = zlib.decompress(data)
            data = data[:original]                                    # check crc16(data) == bcrc
```

---

## 7. YPF archives

The two archives inside the VFS are ordinary YU-RIS YPF files (version 292) and are not encrypted.
Their index is obfuscated:

- 32-byte header: `YPF\0`, version, entry count, index size.
- Per entry: `u32` CRC-32 of the name; one length byte, read as `TABLE[0xFF - byte]` with a 256-entry
  identity table in which 12 pairs are swapped; the name XOR `0xFF` (CP932); then meta data
  `{u8 type, u8 compressed, u32 uncompressed, u32 compressed, offset, payload hash}`.
- The payload hash is Adler-32 with a 32-bit offset in the 18-byte meta layout (version < 479), and
  MurmurHash2 with a 64-bit offset in the 22-byte layout.

`switch/tools/decrypt/extract_ypf.py` unpacks and verifies them.

---

## 8. Scripts: YSTB version 474

### 8.1 Key

The engine derives a 32-bit value from the `YS_BIN` resource, 50,000 records of 28 bytes (SHA-1 plus
two 32-bit shares). The two shares of every record add up to the same constant, `0x781B7330`, which
the engine stores big-endian at `0x7E58C8` and uses as the XOR key `78 1B 73 30`.

### 8.2 Layout

After a 32-byte header (`YSTB`, version, command count, sizes of the four regions A to D) come four
regions. **Each region is XORed with the key starting at key byte 0** (engine code at `0x44A963`);
the key index does not run on across region boundaries.

| Region | Size | Content |
|---|---|---|
| A | count × 4 | `{u8 command id, u8 argument count, u16}` |
| B | total arguments × 12 | `{u8 argument kind, u8, u16 scratch, u32 length, u32 offset into C}` |
| C | variable | argument data |
| D | count × 4 | source line number of each command |

The first bytes of `yst00138.ybn` show the key directly, because the last two bytes of every 4-byte
entry in region A are zero:

```
stored : 66 18 73 30  5f 19 73 30  5f 19 73 30 ...
XOR    : 1e 03 00 00  27 02 00 00  27 02 00 00      command 0x1E with 3 arguments, 0x27 with 2, ...
```

### 8.3 Argument data

An argument is a sequence of tagged items that encodes an expression. Items with a tag below `0x80`
are `tag, u16 length, data`; the relevant tags are:

| Tag | Meaning |
|---|---|
| `0x4D` | quoted string: `u16 length`, then the bytes including both `"` |
| `0x48` | variable reference (`u8 kind`, `u16 index`) |
| `0x4C` / `0x49` / `0x42` | 64-bit / 32-bit / 8-bit integer |
| `0xD5` | run of text bytes, all `>= 0x80`, ending at the first byte below `0x80` |

The remaining tags are operators, which are not needed to read the text.

### 8.4 Where the text is

Command `0x5B` has a single argument that **is** one line of dialogue or narration, stored as plain
GBK with no tag or length prefix. Lines look like `角色名「台词」` (speaker and line) or plain
narration. All 37,774 such lines in the 464 scripts decode as valid GBK; 453 scripts contain them.

Quoted strings (`0x4D`) hold identifiers and asset names. A few contain Chinese, while most
non-ASCII ones are left-over Japanese in Shift-JIS, so both encodings have to be tried.

---

## 9. File names in the VFS

Records carry no names. A path is mapped to its record by `MD5(UTF-16LE(upper-case path))`, with
backslashes as separators (`0x10029E20`). Candidates were taken from strings in the scripts, from
the original `pac\` folder and from the two DLLs; all 17 names were recovered:

| Path | Size | Content |
|---|---|---|
| `PAC\UPDATE2.YPF` | 48,205,403 | 329 PNG: 284 replace files of the Japanese `cgsys`, 45 are new (`cg\ev\ev_kan_h10_*`) |
| `PAC\UPDATE3.YPF` | 10,482,218 | 464 scripts `ysbin\yst*.ybn` |
| `1.TTF`, `2.TTF` | 10.0 MB, 12.1 MB | fonts |
| `LOGPRINT.DLL` | 6,144 | subtitle renderer (VSFilter through csri) |
| `AUTOSUB.DLL` | 19,456 | DirectShow filter used for subtitles |
| `OP.ASS` | 99,402 | subtitles of the opening movie |
| `KAN_COMENT`, `RIN_COMMENT`, `RIK_COMMENT`, `NEM_COMMENT`, `NAT_COMMENTE`, `MIY_COMMENT` (`.ASS`) | 2–3 KB | staff commentary subtitles |
| `YSHPD.DAT` | 10 | activation code `DBQ24V7NN7` |
| `DUMMY012345678901234\DUMMY1/2/3.PNG` | 0.7–1.4 MB | 1280×768 placeholder images |

---

## 10. Test vectors

Hex strings of blocks are the 8 bytes as stored, i.e. already in the little-endian convention.
`E` and `D` are one Blowfish block encrypted and decrypted.

```
catalog key (hex)                          225d7483c2d911193674ba59b36e1b
E(0000000000000000), catalog key           651022790c752cab

trailer at 0x448EDFF, ciphertext           e24a280d59fa9dd0
trailer, plaintext                         50000000ccf02330
                                           size 0x50, CRC 0x3023F0CC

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
same bytes decrypted (CBC from 0x2BF5DB)   515549434b424f588ad6700249dd7e20      "QUICKBOX" ...
```

---

## 11. Reference implementation

The scripts are in [`switch/tools/decrypt/`](../switch/tools/decrypt/). `stelpack_extract.py`, `ystb_text.py`,
`modcipher.py` and `extract_ypf.py` need only the Python 3 standard library and no data files:
`modcipher.py` generates the Blowfish constants from π, and `stelpack_extract.py` computes the
CRC-16 table. `emulate_stub.py` needs the `unicorn` package.

| File | Function |
|---|---|
| `switch/tools/decrypt/stelpack_extract.py` | `乐园.exe` to all 17 VFS files, then unpacks the YPF archives |
| `switch/tools/decrypt/ystb_text.py` | `.ybn` scripts to UTF-8 text |
| `switch/tools/decrypt/modcipher.py` | Blowfish transcribed from the module, key schedule, CBC |
| `switch/tools/decrypt/extract_ypf.py` | YPF unpacker with hash verification |
| `switch/tools/decrypt/emulate_stub.py`, `switch/tools/decrypt/blockcipher.py` | SteelBox container; `emulate_stub.py` writes the three `.bin` files of section 3 |

`OUT` is the output directory:

```sh
python3 switch/tools/decrypt/stelpack_extract.py /path/to/乐园.exe OUT
python3 switch/tools/decrypt/ystb_text.py OUT/ysbin/ysbin OUT/text
```

Verification performed on the output:

- every one of the 1,722 blocks passes its CRC-16, and the blocks tile the data area without gaps;
- CRC-32 of the catalog and of the directory block;
- all 793 entries of the two YPF archives pass their payload hashes;
- all 332 PNG files decode completely;
- every one of the 37,774 text lines maps back to its bytes in the `.ybn` file.

### Minimal decryptor

Any Blowfish library will do:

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
stream_offset = struct.unpack_from("<I", catalog, t1)[0]     # first entry of table 1
stream_key = catalog[t2 + 8:t2 + 24][:15]                    # digest of the first entry of table 2
header = cbc_decrypt(stream_key, exe[stream_offset:stream_offset + 0x30])
assert header[0x28:] == b"STELPACK"
```

The last three lines are the whole "open a stream" step. With `n1 == n2 == 1` the first entry of
table 1 and the first entry of table 2 both belong to the stream `default`; with more streams the
entries have to be matched by name.

The extraction with the pure-Python cipher in `switch/tools/decrypt/modcipher.py` takes about 2.5 minutes for the
whole file; with a library-backed Blowfish it takes seconds.
