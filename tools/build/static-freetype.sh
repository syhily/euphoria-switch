#!/usr/bin/env bash
set -euo pipefail

target="$1"
zig_target="$2"
ft_dest="$3"

if [ -f "$ft_dest/lib/libfreetype.a" ] && [ -f "$ft_dest/lib/pkgconfig/freetype2.pc" ]; then
    exit 0
fi

cargo_home="${CARGO_HOME:-$HOME/.cargo}"
if [ -n "${FETCH_MANIFEST:-}" ]; then cargo fetch --manifest-path "$FETCH_MANIFEST" >/dev/null 2>&1 || true; fi
ft_src=$(python3 - "$cargo_home" <<'PYEOF'
import glob, os, sys
cands = glob.glob(os.path.expanduser("~/.cargo/registry/src/*/freetype-sys-0.23.*/freetype2"))
cands += glob.glob(sys.argv[1] + "/registry/src/*/freetype-sys-0.23.*/freetype2")
good = [p for p in dict.fromkeys(cands) if os.path.isfile(os.path.join(p, "src/autofit/autofit.c"))]
print(good[0] if good else "")
PYEOF
)
[ -n "$ft_src" ] && [ -f "$ft_src/CMakeLists.txt" ] || {
    printf '[static-freetype] error: freetype-sys freetype2 sources not found\n' >&2
    exit 1
}
ft_root=$(cd "$ft_src/.." && pwd)

work="$ft_dest/.obj"
rm -rf "$ft_dest" "$work"
mkdir -p "$work" "$ft_dest/lib/pkgconfig"

files=(
    autofit/autofit
    base/ftbase
    base/ftbbox
    base/ftbdf
    base/ftbitmap
    base/ftcid
    base/ftdebug
    base/ftfstype
    base/ftgasp
    base/ftglyph
    base/ftgxval
    base/ftinit
    base/ftmm
    base/ftotval
    base/ftpatent
    base/ftpfr
    base/ftstroke
    base/ftsynth
    base/ftsystem
    base/fttype1
    base/ftwinfnt
    bdf/bdf
    bzip2/ftbzip2
    cache/ftcache
    cff/cff
    cid/type1cid
    gzip/ftgzip
    lzw/ftlzw
    pcf/pcf
    pfr/pfr
    psaux/psaux
    pshinter/pshinter
    psnames/psnames
    raster/raster
    sdf/sdf
    svg/svg
    sfnt/sfnt
    smooth/smooth
    truetype/truetype
    type1/type1
    type42/type42
    winfonts/winfnt
)

objs=()
for rel in "${files[@]}"; do
    obj="$work/${rel//\//_}.o"
    zig cc -target "$zig_target" -O2 -fPIC -fno-exceptions -fno-stack-protector \
        -I"$ft_root" -I"$ft_src/include" \
        -DFT2_BUILD_LIBRARY \
        -c "$ft_src/src/$rel.c" -o "$obj"
    objs+=("$obj")
done

zig ar rcs "$ft_dest/lib/libfreetype.a" "${objs[@]}"
rm -rf "$work"

cat > "$ft_dest/lib/pkgconfig/freetype2.pc" <<EOF
prefix=$ft_dest
exec_prefix=\${prefix}
libdir=\${prefix}/lib
includedir=\${prefix}/include

Name: FreeType 2
Description: FreeType 2 font engine (static cross build)
Version: 26.7.20
Libs: -L\${libdir} -lfreetype
Libs.private: -lm
Cflags: -I\${includedir}/freetype2
EOF

mkdir -p "$ft_dest/include/freetype2"
cp -R "$ft_src/include/." "$ft_dest/include/freetype2/"
printf 'static freetype ready: %s (%s)\n' "$ft_dest" "$target"
