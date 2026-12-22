#!/usr/bin/env python3
import os
import subprocess
import sys

DROP_EXACT = {
    "-nodefaultlibs",
    "-lmsvcrt",
    "-lmingw32",
    "-lmingwex",
    "-lgcc",
    "-lgcc_eh",
    "-l:libpthread.a",
    "-lpthread",
    "-lsynchronization",
}

out = ["zig", "cc", "-target", "x86_64-windows-gnu"]
for a in sys.argv[1:]:
    if a in DROP_EXACT or a == "-Wl,-Bdynamic" or a == "-Wl,--disable-auto-image-base" or a.startswith("--target=") or a.startswith("-Wl,-O"):
        continue
    out.append(a)

out.extend(["-lunwind"])
shim_obj = os.path.join(os.path.dirname(os.path.abspath(__file__)), "sincos_shim.o")
if os.path.isfile(shim_obj):
    out.append(shim_obj)

sys.exit(subprocess.run(out).returncode)
