FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential ca-certificates curl git bison flex libfreetype-dev meson ninja-build pkg-config python3-mako \
    && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH=/opt/cargo/bin:$PATH

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
    sh -s -- -y --profile minimal --default-toolchain none && \
    rustup toolchain install nightly-2026-11-25 --profile minimal --component rust-src && \
    chmod -R a+rwX /opt/rustup /opt/cargo

ARG LIBUAM_REPO=syhily/libuam
ARG LIBUAM_COMMIT=fe80c4d67e74c68af14eef20e35025456a70d205
RUN git clone --quiet "https://github.com/$LIBUAM_REPO" /opt/libuam/src && \
    git -C /opt/libuam/src checkout --quiet --detach "$LIBUAM_COMMIT" && \
    meson setup /opt/libuam/build /opt/libuam/src --buildtype=release --prefix=/usr --libdir=lib >/dev/null && \
    ninja -C /opt/libuam/build >/dev/null && \
    meson install -C /opt/libuam/build --destdir=/opt/libuam/dist --no-rebuild >/dev/null && \
    rm -rf /opt/libuam/src /opt/libuam/build

ENV LIBUAM_DIR=/opt/libuam/dist/usr

WORKDIR /work

