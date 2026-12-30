FROM devkitpro/devkita64:20260219

RUN dkp-pacman --noconfirm -S --needed deko3d

RUN apt-get update -qq && apt-get install -y --no-install-recommends libfreetype-dev pkg-config libclang-dev && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH=/opt/cargo/bin:$PATH

ARG HACBREWPACK_COMMIT=745b16ecfc9ce055743067d200572204cb2aac6c
RUN git clone --filter=blob:none https://github.com/rlaphoenix/hacBrewPack.git /tmp/hacBrewPack && \
    git -C /tmp/hacBrewPack checkout "$HACBREWPACK_COMMIT" && \
    cp /tmp/hacBrewPack/config.mk.template /tmp/hacBrewPack/config.mk && \
    make -C /tmp/hacBrewPack -j"$(nproc)" && \
    install -m 755 /tmp/hacBrewPack/hacbrewpack /usr/local/bin/hacbrewpack && \
    rm -rf /tmp/hacBrewPack

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
    sh -s -- -y --profile minimal --default-toolchain none && \
    rustup toolchain install nightly-2026-11-25 --profile minimal --component rust-src,clippy,rustfmt

WORKDIR /work
