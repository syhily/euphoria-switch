#!/usr/bin/env python3
"""Inject icon and version info into a PE32+ executable (pure stdlib)."""
import os
import struct
import sys


def align(v, a):
    return (v + a - 1) & ~(a - 1)


def pad4(buf):
    while len(buf) % 4:
        buf.append(0)


def build_ico(jpg_path):
    import subprocess
    import tempfile

    entries = []
    with tempfile.TemporaryDirectory() as td:
        for size in (16, 24, 32, 48, 64, 128, 256):
            out = os.path.join(td, f"icon-{size}.png")
            subprocess.run(
                ["sips", "-s", "format", "png", "-z", str(size), str(size), jpg_path, "--out", out],
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            data = open(out, "rb").read()
            if data[:8] != b"\x89PNG\r\n\x1a\n":
                raise RuntimeError("icon source is not a valid PNG")
            entries.append((size, size, 32, data))
    return entries


def build_group_icon(entries):
    out = bytearray(struct.pack("<HHH", 0, 1, len(entries)))
    for i, (w, h, bpp, png) in enumerate(entries, 1):
        wb = 0 if w >= 256 else w
        hb = 0 if h >= 256 else h
        out.extend(struct.pack("<BBBBHHIH", wb, hb, 0, 0, 1, bpp, len(png), i))
    return bytes(out)


def ver_node(key, value, value_len, w_type, children):
    key_bytes = key.encode("utf-16-le") + b"\x00\x00"
    out = bytearray(struct.pack("<HHH", 0, value_len, w_type) + key_bytes)
    pad4(out)
    if value:
        out.extend(value)
    pad4(out)
    for child in children:
        out.extend(child)
        pad4(out)
    struct.pack_into("<H", out, 0, len(out))
    return bytes(out)


def ver_string(key, val):
    vbytes = val.encode("utf-16-le") + b"\x00\x00"
    char_count = len(val) + 1
    return ver_node(key, vbytes, char_count, 1, [])


def build_version_info(version):
    parts = [int(p) for p in version.split(".")[:3]]
    while len(parts) < 4:
        parts.append(0)
    msw = (parts[0] << 16) | parts[1]
    lsw = (parts[2] << 16) | parts[3]
    fixed = struct.pack(
        "<13I",
        0xFEEF04BD,  # dwSignature
        0x00010000,  # dwStrucVersion
        msw,         # dwFileVersionMS
        lsw,         # dwFileVersionLS
        msw,         # dwProductVersionMS
        lsw,         # dwProductVersionLS
        0x3F,        # dwFileFlagsMask
        0,           # dwFileFlags
        0x00040004,  # dwFileOS = VOS__WINDOWS32
        0x00000001,  # dwFileType = VFT_APP
        0,           # dwFileSubtype
        0,           # dwFileDateMS
        0,           # dwFileDateLS
    )
    info = ver_node(
        "StringFileInfo",
        b"",
        0,
        1,
        [
            ver_node(
                "040904B0",
                b"",
                0,
                1,
                [
                    ver_string("CompanyName", "CLOCKUP"),
                    ver_string("FileDescription", "Euphoria HD"),
                    ver_string("FileVersion", version),
                    ver_string("InternalName", "Euphoria HD"),
                    ver_string("LegalCopyright", "Copyright © CLOCKUP"),
                    ver_string("OriginalFilename", "Euphoria HD.exe"),
                    ver_string("ProductName", "Euphoria HD"),
                    ver_string("ProductVersion", version),
                ],
            )
        ],
    )
    var = ver_node(
        "VarFileInfo",
        b"",
        0,
        1,
        [ver_node("Translation", struct.pack("<HH", 0x0409, 1200), 4, 0, [])],
    )
    return ver_node("VS_VERSION_INFO", fixed, len(fixed), 0, [info, var])


def build_rsrc_clean(group_bytes, icons, ver_bytes, sec_rva):
    n_icons = len(icons)
    n_types = 3
    off = 16 + n_types * 8

    icon_type_dir = off
    off += 16 + 8 * n_icons
    icon_lang_dirs = []
    for _ in range(n_icons):
        icon_lang_dirs.append(off)
        off += 16 + 8

    group_type_dir = off
    off += 16 + 8
    group_lang_dir = off
    off += 16 + 8

    ver_type_dir = off
    off += 16 + 8
    ver_lang_dir = off
    off += 16 + 8

    data_entries_off = off
    n_data = n_icons + 2
    off += 16 * n_data
    off = align(off, 8)

    blobs = bytearray(off)

    def add_blob(b):
        pos = len(blobs)
        blobs.extend(b)
        while len(blobs) % 4:
            blobs.append(0)
        return pos, len(b)

    icon_locs = [add_blob(icon[3]) for icon in icons]
    group_loc = add_blob(group_bytes)
    ver_loc = add_blob(ver_bytes)

    def dir_hdr(o, named, ids):
        struct.pack_into("<IIHHHH", blobs, o, 0, 0, 0, 0, named, ids)

    dir_hdr(0, 0, n_types)
    struct.pack_into("<II", blobs, 16, 3, icon_type_dir | 0x80000000)
    struct.pack_into("<II", blobs, 24, 14, group_type_dir | 0x80000000)
    struct.pack_into("<II", blobs, 32, 16, ver_type_dir | 0x80000000)

    dir_hdr(icon_type_dir, 0, n_icons)
    for i, lo in enumerate(icon_lang_dirs):
        struct.pack_into("<II", blobs, icon_type_dir + 16 + i * 8, i + 1, lo | 0x80000000)
        dir_hdr(lo, 0, 1)
        struct.pack_into("<II", blobs, lo + 16, 0x0409, data_entries_off + i * 16)

    dir_hdr(group_type_dir, 0, 1)
    struct.pack_into("<II", blobs, group_type_dir + 16, 1, group_lang_dir | 0x80000000)
    dir_hdr(group_lang_dir, 0, 1)
    struct.pack_into("<II", blobs, group_lang_dir + 16, 0x0409, data_entries_off + n_icons * 16)

    dir_hdr(ver_type_dir, 0, 1)
    struct.pack_into("<II", blobs, ver_type_dir + 16, 1, ver_lang_dir | 0x80000000)
    dir_hdr(ver_lang_dir, 0, 1)
    struct.pack_into("<II", blobs, ver_lang_dir + 16, 0x0409, data_entries_off + (n_icons + 1) * 16)

    all_locs = icon_locs + [group_loc, ver_loc]
    for i, (pos, size) in enumerate(all_locs):
        struct.pack_into("<IIII", blobs, data_entries_off + i * 16, sec_rva + pos, size, 0, 0)

    return bytes(blobs)


def inject(exe_path, icon_entries, version):
    data = bytearray(open(exe_path, "rb").read())
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    nsec = struct.unpack_from("<H", data, pe + 6)[0]
    opt = pe + 24
    opt_size = struct.unpack_from("<H", data, pe + 20)[0]
    magic = struct.unpack_from("<H", data, opt)[0]
    assert magic == 0x20B, "expected PE32+"
    sec_align = struct.unpack_from("<I", data, opt + 32)[0]
    file_align = struct.unpack_from("<I", data, opt + 36)[0]
    size_of_image_off = opt + 56
    size_of_image = struct.unpack_from("<I", data, size_of_image_off)[0]
    size_of_headers = struct.unpack_from("<I", data, opt + 60)[0]

    sec_table_off = opt + opt_size
    last_sec = sec_table_off + (nsec - 1) * 40
    _, s_vsize, s_va, s_rawsize, _ = struct.unpack_from("<8sIIII", data, last_sec)
    end_of_sections = max(s_va + s_vsize, s_va + s_rawsize)

    new_name = b".rsrc\0\0\0"
    group = build_group_icon(icon_entries)
    ver = build_version_info(version)

    new_vsize_probe = len(group) + len(ver) + 4096
    new_va = align(max(size_of_image, end_of_sections), sec_align)
    rsrc_bytes = build_rsrc_clean(group, icon_entries, ver, new_va)
    assert len(rsrc_bytes) >= new_vsize_probe - 4096

    new_vsize = len(rsrc_bytes)
    new_rawsize = align(len(rsrc_bytes), file_align)
    new_rawptr = align(len(data), file_align)

    assert last_sec + 80 <= size_of_headers, "no room in headers for extra section table entry"
    if len(data) < new_rawptr:
        data.extend(b"\0" * (new_rawptr - len(data)))
    data.extend(rsrc_bytes + b"\0" * (new_rawsize - len(rsrc_bytes)))

    struct.pack_into(
        "<8sIIIIIIHHI",
        data,
        last_sec + 40,
        new_name,
        new_vsize,
        new_va,
        new_rawsize,
        new_rawptr,
        0,
        0,
        0,
        0,
        0x40000040,
    )
    struct.pack_into("<H", data, pe + 6, nsec + 1)
    struct.pack_into("<I", data, size_of_image_off, align(new_va + new_vsize, sec_align))
    struct.pack_into("<I", data, opt + 64, 0)
    struct.pack_into("<II", data, opt + 112 + 2 * 8, new_va, new_vsize)
    open(exe_path, "wb").write(data)
    print(f"injected .rsrc at RVA {new_va:#x} ({len(rsrc_bytes)} bytes); total size {len(data):,}")


def main():
    exe_path = sys.argv[1]
    jpg_path = sys.argv[2]
    version = sys.argv[3]
    icons = build_ico(jpg_path)
    inject(exe_path, icons, version)


if __name__ == "__main__":
    main()
