FROM ubuntu:latest

ARG APT_MIRROR="http://archive.ubuntu.com/ubuntu"
ENV DEBIAN_FRONTEND=noninteractive

RUN set -eux; \
    if [ -n "$APT_MIRROR" ] && [ "$APT_MIRROR" != "http://archive.ubuntu.com/ubuntu" ]; then \
        sed -i "s|http://archive.ubuntu.com/ubuntu|$APT_MIRROR|g; s|http://security.ubuntu.com/ubuntu|$APT_MIRROR|g" /etc/apt/sources.list.d/ubuntu.sources; \
    fi; \
    dpkg --add-architecture i386; \
    apt-get -o Acquire::Retries=5 update; \
    apt-get -o Acquire::Retries=5 install -y --no-install-recommends \
        wine wine32:i386 wine64 libwine:i386 \
        python3 python3-venv python3-pip \
        xvfb xauth libgl1-mesa-dri libgl1:i386 libglx-mesa0:i386 mesa-libgallium:i386 mesa-utils \
        gcc-mingw-w64-i686 gcc make binutils ca-certificates coreutils procps; \
    rm -rf /var/lib/apt/lists/*; \
    wine32=$(dpkg -L wine32:i386 | grep '/wine/wine$' | head -n 1); \
    wineserver32=$(dirname "$wine32")/wineserver; \
    test -x "$wine32" && test -x "$wineserver32"; \
    mkdir -p /usr/lib/wine; \
    ln -sf "$wine32" /usr/lib/wine/wine; \
    ln -sf "$wineserver32" /usr/lib/wine/wineserver32

RUN ln -sf /usr/lib/wine/wine /usr/local/bin/wine && \
    ln -sf /usr/lib/wine/wineserver32 /usr/local/bin/wineserver

COPY requirements-verify.txt /opt/build/requirements-verify.txt
RUN set -eux; \
    python3 -m venv /opt/venv; \
    /opt/venv/bin/pip install --no-cache-dir --retries 5 -r /opt/build/requirements-verify.txt; \
    /opt/venv/bin/python3 -c "import unicorn, capstone, pefile, z3; print('venv deps ok', unicorn.__version__, capstone.__version__, pefile.__version__, z3.get_version_string())"

COPY smoke.c /opt/build/smoke.c
RUN set -eux; \
    i686-w64-mingw32-gcc -O2 -Wall -Werror -Wl,--image-base=0x20000000 /opt/build/smoke.c -o /opt/build/smoke32.exe; \
    mkdir -p /opt/build/smoke-out; \
    export WINEARCH=win32 WINEPREFIX=/tmp/wine-smoke-prefix WINEDEBUG=-all \
           WINELOADER=/usr/lib/wine/wine WINESERVER=/usr/lib/wine/wineserver32; \
    xvfb-run -a wine wineboot --init >/tmp/wineboot.log 2>&1; \
    set +e; \
    out=$(xvfb-run -a wine /opt/build/smoke32.exe 2>/tmp/smoke-stderr.log); \
    rc=$?; \
    set -e; \
    printf 'smoke exit=%d stdout=[%s]\n' "$rc" "$out"; \
    if [ "$rc" -ne 42 ] || [ "$out" != "SMOKE_OK" ]; then \
        echo "32-bit PE smoke gate FAILED"; cat /tmp/smoke-stderr.log; exit 1; \
    fi; \
    wineserver -k 2>/dev/null || true; \
    rm -rf /tmp/wine-smoke-prefix /tmp/wineboot.log /tmp/smoke-stderr.log; \
    rm -f /opt/build/smoke32.exe /opt/build/smoke.c

ENV PATH="/opt/venv/bin:${PATH}" \
    WINEDEBUG=-all \
    LIBGL_ALWAYS_SOFTWARE=1
WORKDIR /work
