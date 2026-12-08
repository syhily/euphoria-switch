FROM devkitpro/devkita64:20260219

ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH=/opt/cargo/bin:$PATH

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
    sh -s -- -y --profile minimal --default-toolchain none && \
    rustup toolchain install nightly-2026-11-25 --profile minimal --component rust-src

WORKDIR /work
