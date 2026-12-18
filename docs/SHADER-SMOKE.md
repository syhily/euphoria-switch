# Precompiled shader smoke checklist

The NSP now ships precompiled DKSH shaders in `romfs:/shaders/` with a `manifest.tsv` index.
The `dksh` binary in `yu-shader` compiles all static WGSL shaders × the override matrix at build time; the
deko3d backend loads DKSH by the SHA-256 of the generated GLSL and **fails loudly** on a manifest
miss (error written to `sdmc:/switch/euphoria/error.txt`).

Build-time guarantee: `tools/build/build.sh` runs the tool before compiling the game; any shader parse,
validation, override resolution, GLSL generation or uam compile error aborts the NSP build. The tool
auto-enumerates every `.wgsl` file in `yu-render/src/wgpu/shaders/` (including the presentation
shader moved out of `gpu.rs`) and fails if a shader declares an override with no declared value
domain, so adding a shader cannot be silently omitted. Current build: 40 compiled shader stages.

Runtime coverage can only be confirmed on hardware. Install the NSP and exercise, in order:

1. Boot / title screen — quad blend variants (`SRC_MODE` 0..3, `OPAQUE_TEX` 0/1).
2. Dialogue advance with text rendering — text_glyph shader.
3. CG/gallery and image scaling — scale_psa/scale_psb, resample.
4. Transition effects — transition, transition_psc, transition_psd, lerp.
5. Save/load (thumbnail capture path) — composite, merge, paint, transform.
6. Any settings/menu screen with overlays — quad group-opaque variants.

After the run, check `sdmc:/switch/euphoria/error.txt` for `precompiled DKSH ... missing`. An empty
error file (and no crash) means every shader the runtime requested was present in the build-time
manifest. If a hash is missing, record the GLSL from the error and add the corresponding override
permutation to `crates/yu-shader/src/bin/dksh.rs`, then rebuild.
