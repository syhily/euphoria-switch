# 第三方许可与声明

<!-- 本文件由 tools/release/gen_third_party_notices.py 生成，请勿手工编辑。 -->

> 生成依据：`cargo metadata --locked`（`Cargo.lock` sha256 `2b9b12253847b23f0ed6a4ac1e4d0d731331096123216bcd9a0bece8226b5650`）；第三方 crate 共 **192** 个。
>
> 本项目自身代码以 **GPL-3.0-or-later** 发布，见 [`LICENSE`](LICENSE) 与 [`NOTICE`](NOTICE)。本文件随发行产物一并分发；许可证全文见 [`third_party/licenses/`](third_party/licenses/)。

## 1. 随仓库分发的第三方组件

| 组件 | 位置 | 许可 | 许可文本 |
| --- | --- | --- | --- |
| swash（本地 fork） | `third_party/swash/` | Apache-2.0 OR MIT | `third_party/swash/LICENSE-APACHE`、`LICENSE-MIT` |
| egui 默认字体（`epaint_default_fonts`） | crate 依赖 | OFL-1.1 AND Ubuntu-font-1.0 | `third_party/licenses/OFL-1.1.txt`、`third_party/licenses/Ubuntu-font-1.0.txt` |
| libpng（`libpng-sys` vendored） | crate 依赖 | Libpng | `third_party/licenses/Libpng.txt` |
| `libc`（nx-mod 的 64 位 Horizon 适配） | `third_party/libc/` | MIT OR Apache-2.0 | `third_party/libc/LICENSE-MIT`、`third_party/libc/LICENSE-APACHE` |
| nx-mod newlib 目标与 Horizon 平台函数 | `switch/`、`crates/yu-platform/horizon/` | MIT OR Apache-2.0 | `third_party/LICENSE-MIT`、`third_party/LICENSE-APACHE` |
| Noto Sans CJK SC | `patch/fonts/` | OFL-1.1 | `patch/fonts/OFL.txt` |

## 2. Rust crate 依赖清单

| Crate | Version | License | Source |
| --- | --- | --- | --- |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | https://github.com/oyvindln/adler2 |
| allocator-api2 | 0.2.22 | MIT OR Apache-2.0 | https://github.com/zakarumych/allocator-api2 |
| android_system_properties | 0.1.7 | MIT OR Apache-2.0 | https://github.com/nical/android_system_properties |
| arrayvec | 0.7.9 | MIT OR Apache-2.0 | https://github.com/bluss/arrayvec |
| ash | 0.38.0+1.3.281 | MIT OR Apache-2.0 | https://github.com/ash-rs/ash |
| autocfg | 1.5.1 | Apache-2.0 OR MIT | https://github.com/cuviper/autocfg |
| bit-set | 0.10.0 | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-set |
| bit-vec | 0.9.1 | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-vec |
| bitflags | 2.13.2 | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags |
| block-buffer | 0.10.4 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| block2 | 0.6.2 | MIT | https://github.com/madsmtm/objc2 |
| bumpalo | 3.20.4 | MIT OR Apache-2.0 | https://github.com/fitzgen/bumpalo |
| bytemuck | 1.25.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck |
| bytemuck_derive | 1.12.1 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck |
| byteorder | 1.5.1 | Unlicense OR MIT | https://github.com/BurntSushi/byteorder |
| byteorder-lite | 0.1.0 | Unlicense OR MIT | https://github.com/image-rs/byteorder-lite |
| cc | 1.13.0 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if |
| cfg_aliases | 0.2.2 | MIT | https://github.com/katharostech/cfg_aliases |
| codespan-reporting | 0.13.1 | Apache-2.0 | https://github.com/brendanzab/codespan |
| color_quant | 1.1.0 | MIT | https://github.com/image-rs/color_quant.git |
| core_detect | 1.0.0 | MIT/Apache-2.0 | https://github.com/thomcc/core_detect |
| cpufeatures | 0.2.17 | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| crc32fast | 1.5.6 | MIT OR Apache-2.0 | https://github.com/srijs/rust-crc32fast |
| crunchy | 0.2.4 | MIT | https://github.com/eira-fransham/crunchy |
| crypto-common | 0.1.7 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| deranged | 0.5.9 | MIT OR Apache-2.0 | https://github.com/jhpratt/deranged |
| digest | 0.10.7 | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| dispatch2 | 0.3.1 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| dlib | 0.5.3 | MIT | https://github.com/elinorbgr/dlib |
| document-features | 0.2.12 | MIT OR Apache-2.0 | https://github.com/slint-ui/document-features |
| dunce | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | https://gitlab.com/kornelski/dunce |
| encoding_rs | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause | https://github.com/hsivonen/encoding_rs |
| equivalent | 1.0.3 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent |
| fdeflate | 0.3.7 | MIT OR Apache-2.0 | https://github.com/image-rs/fdeflate |
| find-msvc-tools | 0.1.17 | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| flate2 | 1.1.11 | MIT OR Apache-2.0 | https://github.com/rust-lang/flate2-rs |
| foldhash | 0.2.0 | Zlib | https://github.com/orlp/foldhash |
| font-types | 0.12.7 | MIT OR Apache-2.0 | https://github.com/googlefonts/fontations |
| fontdb | 0.24.0 | MIT | https://github.com/RazrFalcon/fontdb |
| futures-core | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| futures-task | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| futures-util | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| generic-array | 0.14.7 | MIT | https://github.com/fizyk20/generic-array.git |
| getrandom | 0.2.17 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| getrandom | 0.3.4 | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| gif | 0.14.2 | MIT OR Apache-2.0 | https://github.com/image-rs/image-gif |
| gl_generator | 0.14.0 | Apache-2.0 | https://github.com/brendanzab/gl-rs/ |
| glow | 0.17.0 | MIT OR Apache-2.0 OR Zlib | https://github.com/grovesNL/glow |
| glutin_wgl_sys | 0.6.1 | Apache-2.0 | https://github.com/rust-windowing/glutin |
| gpu-allocator | 0.28.0 | MIT OR Apache-2.0 | https://github.com/Traverse-Research/gpu-allocator |
| half | 2.7.1 | MIT OR Apache-2.0 | https://github.com/VoidStarKat/half-rs |
| hashbrown | 0.16.1 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| hound | 3.5.1 | Apache-2.0 | https://github.com/ruuda/hound |
| image | 0.25.10 | MIT OR Apache-2.0 | https://github.com/image-rs/image |
| image-webp | 0.2.5 | MIT OR Apache-2.0 | https://github.com/image-rs/image-webp |
| indexmap | 2.14.2 | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap |
| jni-sys | 0.3.1 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| jni-sys | 0.4.1 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| jni-sys-macros | 0.4.1 | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| js-sys | 0.3.107 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys |
| khronos-egl | 6.0.0 | MIT/Apache-2.0 | https://github.com/timothee-haudebourg/khronos-egl |
| khronos_api | 3.1.0 | Apache-2.0 | https://github.com/brendanzab/gl-rs/ |
| lewton | 0.10.2 | MIT OR Apache-2.0 | https://github.com/RustAudio/lewton |
| libloading | 0.8.9 | ISC | https://github.com/nagisa/rust_libloading/ |
| libm | 0.2.16 | MIT | https://github.com/rust-lang/compiler-builtins |
| libpng-sys | 1.1.11 | Libpng | https://github.com/kornelski/rust-libpng-sys.git |
| libz-sys | 1.1.22 | MIT OR Apache-2.0 | https://github.com/rust-lang/libz-sys |
| litrs | 1.1.0 | MIT OR Apache-2.0 | https://github.com/LukasKalbertodt/litrs |
| lock_api | 0.4.14 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| log | 0.4.35 | MIT OR Apache-2.0 | https://github.com/rust-lang/log |
| memchr | 2.8.4 | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| moxcms | 0.8.1 | BSD-3-Clause OR Apache-2.0 | https://github.com/awxkee/moxcms.git |
| multiversion_no_op | 1.0.0 | Apache-2.0 OR MIT | https://github.com/hsivonen/multiversion_no_op |
| naga | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| naga-types | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| ndk-sys | 0.6.0+11769913 | MIT OR Apache-2.0 | https://github.com/rust-mobile/ndk |
| num-conv | 0.2.2 | MIT OR Apache-2.0 | https://github.com/jhpratt/num-conv |
| num-traits | 0.2.19 | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits |
| num_threads | 0.1.8 | MIT OR Apache-2.0 | https://github.com/jhpratt/num_threads |
| objc2 | 0.6.5 | MIT | https://github.com/madsmtm/objc2 |
| objc2-core-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| objc2-core-graphics | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| objc2-encode | 4.1.0 | MIT | https://github.com/madsmtm/objc2 |
| objc2-foundation | 0.3.2 | MIT | https://github.com/madsmtm/objc2 |
| objc2-io-surface | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| objc2-metal | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| objc2-quartz-core | 0.3.2 | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| ogg | 0.8.0 | BSD-3-Clause | https://github.com/RustAudio/ogg |
| once_cell | 1.21.4 | MIT OR Apache-2.0 | https://github.com/matklad/once_cell |
| opus-pure | 0.2.6 | BSD-3-Clause | https://github.com/stephenberry/opus-pure |
| ordered-float | 5.5.1 | MIT | https://github.com/reem/rust-ordered-float |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| parking_lot_core | 0.9.12 | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| pin-project-lite | 0.2.19 | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite |
| pkg-config | 0.3.34 | MIT OR Apache-2.0 | https://github.com/rust-lang/pkg-config-rs |
| png | 0.18.1 | MIT OR Apache-2.0 | https://github.com/image-rs/image-png |
| pollster | 0.4.0 | Apache-2.0/MIT | https://github.com/zesterer/pollster |
| portable-atomic | 1.15.0 | Apache-2.0 OR MIT | https://github.com/taiki-e/portable-atomic |
| portable-atomic-util | 0.2.8 | Apache-2.0 OR MIT | https://github.com/taiki-e/portable-atomic-util |
| powerfmt | 0.2.1 | MIT OR Apache-2.0 | https://github.com/jhpratt/powerfmt |
| presser | 0.3.1 | MIT OR Apache-2.0 | https://github.com/EmbarkStudios/presser |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| profiling | 1.0.18 | MIT OR Apache-2.0 | https://github.com/aclysma/profiling |
| pxfm | 0.1.30 | BSD-3-Clause OR Apache-2.0 | https://github.com/awxkee/pxfm |
| quick-error | 2.0.1 | MIT/Apache-2.0 | http://github.com/tailhook/quick-error |
| quote | 1.0.47 | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| r-efi | 5.3.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi |
| range-alloc | 0.1.5 | MIT OR Apache-2.0 | https://github.com/gfx-rs/range-alloc |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib | https://github.com/rust-windowing/raw-window-handle |
| raw-window-metal | 1.1.0 | MIT OR Apache-2.0 | https://github.com/rust-windowing/raw-window-metal |
| read-fonts | 0.41.0 | MIT OR Apache-2.0 | https://github.com/googlefonts/fontations |
| redox_syscall | 0.5.18 | MIT | https://gitlab.redox-os.org/redox-os/syscall |
| renderdoc-sys | 1.1.0 | MIT OR Apache-2.0 | https://github.com/ebkalderon/renderdoc-rs |
| rustc-hash | 1.1.0 | Apache-2.0/MIT | https://github.com/rust-lang-nursery/rustc-hash |
| rustc-hash | 2.1.4 | Apache-2.0 OR MIT | https://github.com/rust-lang/rustc-hash |
| rustversion | 1.0.23 | MIT OR Apache-2.0 | https://github.com/dtolnay/rustversion |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard |
| serde | 1.0.229 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_core | 1.0.229 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_derive | 1.0.229 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| sha1 | 0.10.7 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| sha2 | 0.10.9 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| shlex | 2.0.1 | MIT OR Apache-2.0 | https://github.com/comex/rust-shlex |
| simd-adler32 | 0.3.10 | MIT | https://github.com/mcountryman/simd-adler32 |
| simdutf8 | 0.1.5 | MIT OR Apache-2.0 | https://github.com/rusticstuff/simdutf8 |
| skrifa | 0.44.0 | MIT OR Apache-2.0 | https://github.com/googlefonts/fontations |
| slab | 0.4.12 | MIT | https://github.com/tokio-rs/slab |
| slotmap | 1.1.1 | Zlib | https://github.com/orlp/slotmap |
| smallvec | 1.16.6 | MIT OR Apache-2.0 | https://github.com/smallvec/smallvec |
| southstar-build | 1.0.12 | LicenseRef-NSL-1.0 OR GPL-3.0-or-later | https://github.com/nordstjernen-web/southstar-browser |
| southstar-codecs | 1.0.12 | (LicenseRef-NSL-1.0 OR GPL-3.0-or-later) AND (MIT) | https://github.com/nordstjernen-web/southstar-browser |
| spirv | 0.4.0+sdk-1.4.341.0 | Apache-2.0 | https://github.com/gfx-rs/rspirv |
| static_assertions | 1.1.0 | MIT OR Apache-2.0 | https://github.com/nvzqz/static-assertions-rs |
| syn | 2.0.119 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| syn | 3.0.10 | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| termcolor | 1.4.1 | Unlicense OR MIT | https://github.com/BurntSushi/termcolor |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| thiserror-impl | 2.0.21 | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| time | 0.3.55 | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| time-core | 0.1.9 | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| tinyvec | 1.13.3 | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/tinyvec |
| tokio | 1.54.1 | MIT | https://github.com/tokio-rs/tokio |
| ttf-parser | 0.25.1 | MIT OR Apache-2.0 | https://github.com/harfbuzz/ttf-parser |
| typenum | 1.20.1 | MIT OR Apache-2.0 | https://github.com/paholg/typenum |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| unicode-width | 0.2.3 | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-width |
| vcpkg | 0.2.15 | MIT/Apache-2.0 | https://github.com/mcgoo/vcpkg-rs |
| version_check | 0.9.5 | MIT/Apache-2.0 | https://github.com/SergioBenitez/version_check |
| wasi | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi |
| wasip2 | 1.0.4+wasi-0.2.12 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi-rs |
| wasm-bindgen | 0.2.130 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen |
| wasm-bindgen-futures | 0.4.80 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/futures |
| wasm-bindgen-macro | 0.2.130 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro |
| wasm-bindgen-macro-support | 0.2.130 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support |
| wasm-bindgen-shared | 0.2.130 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared |
| wayland-sys | 0.31.11 | MIT | https://github.com/smithay/wayland-rs |
| web-sys | 0.3.107 | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys |
| weezl | 0.1.12 | MIT OR Apache-2.0 | https://github.com/image-rs/weezl |
| wgpu | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| wgpu-core | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| wgpu-core-deps-apple | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| wgpu-core-deps-emscripten | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| wgpu-core-deps-windows-linux-android | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| wgpu-hal | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| wgpu-naga-bridge | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| wgpu-types | 30.0.2 | MIT OR Apache-2.0 | https://github.com/gfx-rs/wgpu |
| winapi-util | 0.1.11 | Unlicense OR MIT | https://github.com/BurntSushi/winapi-util |
| windows | 0.62.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-collections | 0.3.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-core | 0.62.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-future | 0.3.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-implement | 0.60.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-interface | 0.59.3 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-link | 0.2.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-numerics | 0.3.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-result | 0.4.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-strings | 0.5.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| windows-threading | 0.2.1 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| wit-bindgen | 0.57.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wit-bindgen |
| xml-rs | 0.8.29 | MIT | https://github.com/kornelski/xml-rs |
| yazi | 0.2.2 | Apache-2.0 OR MIT | https://github.com/dfrg/yazi |
| zeno | 0.3.3 | Apache-2.0 OR MIT | https://github.com/dfrg/zeno |
| zerocopy | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy |
| zerocopy-derive | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | https://github.com/google/zerocopy |
| zlib-rs | 0.6.9 | Zlib | https://github.com/trifectatechfoundation/zlib-rs |
| zune-core | 0.5.4 | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image |
| zune-jpeg | 0.5.15 | MIT OR Apache-2.0 OR Zlib | https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg |

## 3. 版权声明

以下版权行摘自各包自带的 `LICENSE*` / `COPYING*` 文件；未列出的包请以其上游许可文件为准。

- **android_system_properties 0.1.7** — Copyright 2016 Nicolas Silva；Copyright (c) 2013 Nicolas Silva
- **ash 0.38.0+1.3.281** — Copyright 2016 Maik Klein；Copyright (c) 2016 ASH
- **autocfg 1.5.1** — Copyright (c) 2018 Josh Stone
- **bit-set 0.10.0** — Copyright (c) 2026 The Rust Project Developers
- **bit-vec 0.9.1** — Copyright (c) 2023 The Rust Project Developers
- **bitflags 2.13.2** — Copyright (c) 2014 The Rust Project Developers
- **block-buffer 0.10.4** — Copyright (c) 2018-2019 The RustCrypto Project Developers
- **bumpalo 3.20.4** — Copyright (c) 2019 Nick Fitzgerald
- **bytemuck 1.25.2** — Copyright (c) 2019 Daniel "Lokathor" Gee.
- **bytemuck_derive 1.12.1** — Copyright (c) 2019 Daniel "Lokathor" Gee.
- **byteorder 1.5.1** — Copyright (c) 2015 Andrew Gallant
- **byteorder-lite 0.1.0** — Copyright (c) 2015 Andrew Gallant
- **cc 1.13.0** — Copyright (c) 2014 Alex Crichton
- **cfg-if 1.0.5** — Copyright (c) 2014 Alex Crichton
- **cfg_aliases 0.2.2** — Copyright (c) 2020 Katharos Technology
- **color_quant 1.1.0** — Copyright (c) 2016 PistonDevelopers
- **core_detect 1.0.0** — Copyright (c) 2017-2020 The Rust Project Developers
- **cpufeatures 0.2.17** — Copyright (c) 2020-2025 The RustCrypto Project Developers
- **crc32fast 1.5.6** — Copyright (c) 2018 Sam Rijs, Alex Crichton and contributors
- **crunchy 0.2.4** — Copyright 2017-2023 Eira Fransham.
- **crypto-common 0.1.7** — Copyright (c) 2021 RustCrypto Developers
- **deranged 0.5.9** — Copyright 2024 Jacob Pratt et al.；Copyright (c) 2024 Jacob Pratt et al.
- **digest 0.10.7** — Copyright (c) 2017 Artyom Pavlov
- **dlib 0.5.3** — Copyright (c) 2015 Victor Berger
- **document-features 0.2.12** — Copyright (c) 2020 Olivier Goffart <ogoffart@sixtyfps.io>
- **equivalent 1.0.3** — Copyright (c) 2016--2023
- **find-msvc-tools 0.1.17** — Copyright (c) 2014 Alex Crichton
- **flate2 1.1.11** — Copyright (c) 2014-2026 Alex Crichton
- **foldhash 0.2.0** — Copyright (c) 2024 Orson Peters
- **font-types 0.12.7** — Copyright 2019 Fontations Developers；Copyright (c) 2019 Fontations Developers
- **fontdb 0.24.0** — Copyright (c) 2020 Yevhenii Reizner
- **futures-core 0.3.34** — Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- **futures-task 0.3.34** — Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- **futures-util 0.3.34** — Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- **generic-array 0.14.7** — Copyright (c) 2015 Bartłomiej Kamiński
- **getrandom 0.2.17** — Copyright (c) 2018-2024 The rust-random Project Developers；Copyright (c) 2014 The Rust Project Developers
- **getrandom 0.3.4** — Copyright (c) 2018-2025 The rust-random Project Developers；Copyright (c) 2014 The Rust Project Developers
- **gif 0.14.2** — Copyright (c) 2015 nwin
- **glutin_wgl_sys 0.6.1** — Copyright 2022 Kirill Chibisov
- **gpu-allocator 0.28.0** — Copyright 2021 Traverse Research B.V.；Copyright (c) 2021 Traverse Research B.V.
- **hashbrown 0.16.1** — Copyright (c) 2016 Amanieu d'Antras
- **hashbrown 0.17.2** — Copyright (c) 2016 Amanieu d'Antras
- **indexmap 2.14.2** — Copyright (c) 2016--2017
- **jni-sys 0.3.1** — Copyright (c) 2015 The rust-jni-sys Developers
- **jni-sys 0.4.1** — Copyright (c) 2015 The rust-jni-sys Developers
- **js-sys 0.3.107** — Copyright (c) 2014 Alex Crichton
- **lewton 0.10.2** — Copyright (c) 2016 est31 <MTest31@outlook.com> and contributors
- **libloading 0.8.9** — Copyright © 2015, Simonas Kazlauskas
- **libm 0.2.16** — Copyright (c) 2018 Jorge Aparicio；Copyright © 2005-2020 Rich Felker, et al.；Copyright © 1993,2004 Sun Microsystems or；Copyright © 2003-2011 David Schultz or
- **libz-sys 1.1.22** — Copyright (c) 2014 Alex Crichton；Copyright (c) 2020 Josh Triplett
- **litrs 1.1.0** — Copyright (c) 2020 Project Developers
- **lock_api 0.4.14** — Copyright (c) 2016 The Rust Project Developers
- **log 0.4.35** — Copyright (c) 2014 The Rust Project Developers
- **memchr 2.8.4** — Copyright (c) 2015 Andrew Gallant
- **miniz_oxide 0.8.9** — Copyright 2013-2014 RAD Game Tools and Valve Software；Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC；Copyright (c) 2017 Frommi；Copyright (c) 2017-2024 oyvindln
- **miniz_oxide 0.9.1** — Copyright 2013-2014 RAD Game Tools and Valve Software；Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC；Copyright (c) 2017 Frommi；Copyright (c) 2017-2024 oyvindln
- **moxcms 0.8.1** — Copyright 2024 Radzivon Bartoshyk
- **naga 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **naga-types 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **num-traits 0.2.19** — Copyright (c) 2014 The Rust Project Developers
- **num_threads 0.1.8** — Copyright 2021 Jacob Pratt；Copyright (c) 2021 Jacob Pratt
- **ogg 0.8.0** — Copyright (c) 2016-2017 est31 <MTest31@outlook.com> and contributors；Copyright (c) 2002-2015 Xiph.org Foundation
- **opus-pure 0.2.6** — Copyright 2026 Stephen Berry；Copyright 2026 restsend.com；Copyright 2001-2023 Xiph.Org, Skype Limited, Octasic,
- **ordered-float 5.5.1** — Copyright (c) 2015 Jonathan Reem
- **parking_lot 0.12.5** — Copyright (c) 2016 The Rust Project Developers
- **parking_lot_core 0.9.12** — Copyright (c) 2016 The Rust Project Developers
- **pkg-config 0.3.34** — Copyright (c) 2014 Alex Crichton
- **png 0.18.1** — Copyright (c) 2015 nwin
- **pollster 0.4.0** — Copyright (c) 2020-2021 Joshua Barretto
- **powerfmt 0.2.1** — Copyright 2023 Jacob Pratt et al.；Copyright (c) 2023 Jacob Pratt et al.
- **presser 0.3.1** — Copyright (c) 2019 Embark Studios
- **pxfm 0.1.30** — Copyright 2024 Radzivon Bartoshyk
- **quick-error 2.0.1** — Copyright (c) 2015 The quick-error Developers
- **range-alloc 0.1.5** — Copyright (c) 2023 The gfx-rs developers
- **raw-window-handle 0.6.2** — Copyright (c) 2019 Osspial；Copyright (c) 2020 Osspial
- **read-fonts 0.41.0** — Copyright 2019 Fontations Developers；Copyright (c) 2019 Fontations Developers
- **redox_syscall 0.5.18** — Copyright (c) 2017 Redox OS Developers
- **renderdoc-sys 1.1.0** — Copyright (c) 2022 Eyal Kalderon
- **scopeguard 1.2.0** — Copyright (c) 2016-2019 Ulrik Sverdrup "bluss" and scopeguard developers
- **sha1 0.10.7** — Copyright (c) 2006-2009 Graydon Hoare；Copyright (c) 2009-2013 Mozilla Foundation；Copyright (c) 2016 Artyom Pavlov
- **sha2 0.10.9** — Copyright (c) 2006-2009 Graydon Hoare；Copyright (c) 2009-2013 Mozilla Foundation；Copyright (c) 2016 Artyom Pavlov
- **shlex 2.0.1** — Copyright 2015 Nicholas Allegra (comex).；Copyright (c) 2015 Nicholas Allegra (comex).
- **skrifa 0.44.0** — Copyright 2019 Fontations Developers；Copyright (c) 2019 Fontations Developers
- **slab 0.4.12** — Copyright (c) 2019 Carl Lerche
- **slotmap 1.1.1** — Copyright (c) 2021 Orson Peters <orsonpeters@gmail.com>
- **smallvec 1.16.6** — Copyright (c) 2018 The Servo Project Developers
- **static_assertions 1.1.0** — Copyright (c) 2017 Nikolai Vazquez
- **termcolor 1.4.1** — Copyright (c) 2015 Andrew Gallant
- **tinyvec 1.13.3** — Copyright (c) 2019 Daniel "Lokathor" Gee.
- **ttf-parser 0.25.1** — Copyright (c) 2018 Yevhenii Reizner
- **typenum 1.20.1** — Copyright 2014 Paho Lurie-Gregg；Copyright (c) 2014 Paho Lurie-Gregg
- **unicode-ident 1.0.27** — Copyright © 1991-2023 Unicode, Inc.
- **unicode-width 0.2.3** — Copyright (c) 2015 The Rust Project Developers
- **vcpkg 0.2.15** — Copyright (c) 2017 Jim McGrath
- **version_check 0.9.5** — Copyright (c) 2017-2018 Sergio Benitez
- **wasm-bindgen 0.2.130** — Copyright (c) 2014 Alex Crichton
- **wasm-bindgen-futures 0.4.80** — Copyright (c) 2014 Alex Crichton
- **wasm-bindgen-macro 0.2.130** — Copyright (c) 2014 Alex Crichton
- **wasm-bindgen-macro-support 0.2.130** — Copyright (c) 2014 Alex Crichton
- **wasm-bindgen-shared 0.2.130** — Copyright (c) 2014 Alex Crichton
- **wayland-sys 0.31.11** — Copyright (c) 2015 Elinor Berger
- **web-sys 0.3.107** — Copyright (c) 2014 Alex Crichton
- **wgpu 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **wgpu-core 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **wgpu-core-deps-apple 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **wgpu-core-deps-emscripten 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **wgpu-core-deps-windows-linux-android 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **wgpu-hal 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **wgpu-naga-bridge 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **wgpu-types 30.0.2** — Copyright (c) 2025 The gfx-rs developers
- **winapi-util 0.1.11** — Copyright (c) 2017 Andrew Gallant
- **xml-rs 0.8.29** — Copyright (c) 2014 Vladimir Matveev
- **yazi 0.2.2** — Copyright (c) 2020 Chad Brokaw
- **zeno 0.3.3** — Copyright (c) 2020 Chad Brokaw
- **zerocopy 0.8.66** — Copyright 2023 The Fuchsia Authors；Copyright 2019 The Fuchsia Authors.
- **zerocopy-derive 0.8.66** — Copyright 2023 The Fuchsia Authors；Copyright 2019 The Fuchsia Authors.

## 4. 上游 NOTICE 文件

### cfg_aliases 0.2.2 — `NOTICES.md`

```text
# 3rd Party Notices

The `cfg_aliases!` macro uses a lot of the code from [`tectonic_cfg_support::target_cfg!`] macro which is under the following license:

[`tectonic_cfg_support::target_cfg!`]: https://github.com/tectonic-typesetting/tectonic/blob/f2439b936470ad27bdf92882064bc4702ee01899/cfg_support/src/lib.rs#L166

    tectonic_cfg_support is licensed under the MIT License.

    Permission is hereby granted, free of charge, to any person obtaining a copy
    of this software and associated documentation files (the “Software”), to deal
    in the Software without restriction, including without limitation the rights
    to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
    copies of the Software, and to permit persons to whom the Software is
    furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in all
    copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
    OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
    SOFTWARE.
---
```

## 5. 说明

- SPDX 表达式中的 `OR` 表示双许可；本项目按宽松项使用。
- `LicenseRef-NSL-1.0 OR GPL-3.0-or-later` 的包按 GPL-3.0-or-later 选项使用，不适用 NSL 条款。
- 表中没有自带许可文件的包，以 crate 元数据中的 `license` 字段为准；完整依赖图固定在 `Cargo.lock`。
- 清单覆盖工作区全部依赖（含开发/测试与平台条件依赖），单个发行包实际链接的子集可能更小。
- 本文件是发布合规清单，不构成法律意见；如用作商业分发，请自行复核。
