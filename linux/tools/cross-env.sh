#!/usr/bin/env bash

_linux_cross_root() {
    local dir
    dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
    (cd "$dir/../.." && pwd)
}

linux_target_info() {
    local arch="$1"
    case "$arch" in
        x86_64-unknown-linux-gnu)
            printf 'x86_64-linux-gnu.2.35 x86_64 x86_64\n'
            ;;
        aarch64-unknown-linux-gnu)
            printf 'aarch64-linux-gnu.2.35 arm64 aarch64\n'
            ;;
        loongarch64-unknown-linux-gnu)
            printf 'loongarch64-linux-gnu.2.36 loongarch64 loongarch64\n'
            ;;
        *)
            return 1
            ;;
    esac
}

setup_linux_cross_env() {
    local target="$1"
    local info
    if ! info=$(linux_target_info "$target"); then
        printf '[cross-env] error: unsupported Linux target %s\n' "$target" >&2
        return 1
    fi
    local zig_target pkg_arch cmake_processor
    zig_target=$(printf '%s' "$info" | cut -d' ' -f1)
    pkg_arch=$(printf '%s' "$info" | cut -d' ' -f2)
    cmake_processor=$(printf '%s' "$info" | cut -d' ' -f3)

    local root
    root=$(_linux_cross_root)
    local tools_dir="$root/target/linux-build/tools"
    local build_root="$root/target/linux-build"
    mkdir -p "$tools_dir"

    local zig_cc="$tools_dir/zig-cc-$pkg_arch.sh"
    local zig_ar="$tools_dir/zig-ar-$pkg_arch.sh"
    local zig_ranlib="$tools_dir/zig-ranlib-$pkg_arch.sh"

    cat > "$zig_cc" <<EOF
#!/usr/bin/env bash
set -euo pipefail
args=()
for arg in "\$@"; do
    case "\$arg" in
        --target=*|-Wl,--no-rosegment|--no-rosegment|-Wl,-O1) ;;
        *) args+=("\$arg") ;;
    esac
done
exec zig cc -target $zig_target "\${args[@]}"
EOF
    cat > "$zig_ar" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
exec zig ar "$@"
EOF
    cat > "$zig_ranlib" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
exec zig ranlib "$@"
EOF
    chmod +x "$zig_cc" "$zig_ar" "$zig_ranlib"

    local ft_build="$build_root/freetype-$pkg_arch"
    if [ ! -f "$ft_build/.stamp" ] || [ ! -f "$ft_build/lib/libfreetype.a" ]; then
        (cd "$root/linux" && cargo fetch --manifest-path Cargo.toml >/dev/null 2>&1 || true)
        local cargo_home="${CARGO_HOME:-$HOME/.cargo}"
        local ft_src
        ft_src=$(python3 - "$cargo_home" "$root" <<'PYEOF'
import glob, sys
roots = [sys.argv[1], sys.argv[2] + "/target/cargo-home"]
found = []
for r in roots:
    found.extend(glob.glob(r + "/registry/src/*/freetype-sys-0.23.*/freetype2"))
print(sorted(found)[-1] if found else "")
PYEOF
)
        [ -n "$ft_src" ] && [ -f "$ft_src/CMakeLists.txt" ] || {
            printf '[cross-env] error: freetype-sys sources not found for freetype build\n' >&2
            return 1
        }

        local ft_cmake_dir="$build_root/ft-cmake-$pkg_arch"
        local ft_src_copy="$build_root/ft-src-$pkg_arch"
        rm -rf "$ft_cmake_dir" "$ft_build" "$ft_src_copy"
        mkdir -p "$ft_src_copy"
        cp -R "$ft_src/." "$ft_src_copy/"
        python3 - "$ft_src_copy/CMakeLists.txt" <<'PYEOF'
import sys
p = sys.argv[1]
s = open(p).read()
import re
s = re.sub(r"cmake_minimum_required\(VERSION [^\)]*\)", "cmake_minimum_required(VERSION 3.10...3.10)", s, count=1)
open(p, "w").write(s)
PYEOF
        cmake -S "$ft_src_copy" -B "$ft_cmake_dir" \
            -DCMAKE_BUILD_TYPE=Release \
            -DCMAKE_C_COMPILER="$zig_cc" \
            -DCMAKE_AR="$zig_ar" \
            -DCMAKE_RANLIB="$zig_ranlib" \
            -DCMAKE_SYSTEM_NAME=Linux \
            -DCMAKE_SYSTEM_PROCESSOR="$cmake_processor" \
            -DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY \
            -DBUILD_SHARED_LIBS=OFF \
            -DFT_DISABLE_ZLIB=TRUE \
            -DFT_DISABLE_BZIP2=TRUE \
            -DFT_DISABLE_PNG=TRUE \
            -DFT_DISABLE_HARFBUZZ=TRUE \
            -DFT_DISABLE_BROTLI=TRUE \
            -DCMAKE_INSTALL_PREFIX="$ft_build" >/dev/null
        cmake --build "$ft_cmake_dir" -j "${CMAKE_BUILD_PARALLEL_LEVEL:-8}" >/dev/null
        cmake --install "$ft_cmake_dir" >/dev/null
        [ -f "$ft_build/lib/libfreetype.a" ] || {
            printf '[cross-env] error: static FreeType build failed for %s\n' "$target" >&2
            return 1
        }
        touch "$ft_build/.stamp"
    fi

    local pc_dir="$ft_build/lib/pkgconfig"
    if [ ! -d "$pc_dir" ] && [ -d "$ft_build/lib64/pkgconfig" ]; then
        pc_dir="$ft_build/lib64/pkgconfig"
    fi
    [ -f "$pc_dir/freetype2.pc" ] || {
        printf '[cross-env] error: freetype2.pc missing in %s\n' "$pc_dir" >&2
        return 1
    }

    local target_lower target_upper
    target_lower=$(printf '%s' "$target" | tr '-' '_')
    target_upper=$(printf '%s' "$target" | tr 'a-z-' 'A-Z_')

    export LIBZ_SYS_STATIC=1
    export FREETYPE2_STATIC=1
    export PKG_CONFIG_LIBDIR="$pc_dir"
    export PKG_CONFIG_PATH="$pc_dir"
    export PKG_CONFIG_ALLOW_CROSS=1
    export "CC_${target_lower}=$zig_cc"
    export "AR_${target_lower}=$zig_ar"
    export "RANLIB_${target_lower}=$zig_ranlib"
    export "CARGO_TARGET_${target_upper}_LINKER=$zig_cc"
    export EUPHORIA_LINUX_PKG_ARCH="$pkg_arch"
}
