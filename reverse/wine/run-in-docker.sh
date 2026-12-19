#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

IMAGE="${YURIS_WINE_IMAGE:-yuris-re-wine:24.04}"
PLATFORM="linux/amd64"
SDK_EXE="${YURIS_SDK_EXE:-}"
GAME_EXE="${YURIS_GAME_EXE:-$ROOT/game/euphoriaHD.exe}"
GAME_DATA="${YURIS_GAME_DATA:-$ROOT/game}"
TASK="all"
NO_BUILD=0
KEEP_STAGE=0
SKIP_BOOT_SMOKE=0
WRITE_CLAIMS=0
APT_MIRROR="${APT_MIRROR:-http://mirrors.ustc.edu.cn/ubuntu}"

usage() {
    cat <<'EOF'
Usage: reverse/wine/run-in-docker.sh [options]
  --sdk-exe PATH       SDK yu-ris.exe (else YURIS_SDK_EXE / reverse/local.json)
  --game-exe PATH      game euphoriaHD.exe (default game/euphoriaHD.exe)
  --game-data PATH     game data dir containing pac/bn.ypf (default game/)
  --platform PLAT      docker platform (default linux/amd64)
  --task NAME          all | w1-w2-suite | smt | fast | verify
  --image NAME         docker image tag (default yuris-re-wine:24.04)
  --apt-mirror URL     ubuntu mirror URL for apt (default http://mirrors.ustc.edu.cn/ubuntu; pass "" for archive.ubuntu.com)
  --no-build           reuse existing image (skip docker build)
  --keep-stage         keep staging directory for debugging
  --skip-boot-smoke    skip whole-exe startup observation in Wine task
  --write-claims       copy deterministic summary JSONs into reverse/claims/ on host
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --sdk-exe) SDK_EXE="$2"; shift 2 ;;
        --game-exe) GAME_EXE="$2"; shift 2 ;;
        --game-data) GAME_DATA="$2"; shift 2 ;;
        --platform) PLATFORM="$2"; shift 2 ;;
        --task) TASK="$2"; shift 2 ;;
        --image) IMAGE="$2"; shift 2 ;;
        --apt-mirror) APT_MIRROR="$2"; shift 2 ;;
        --no-build) NO_BUILD=1; shift ;;
        --keep-stage) KEEP_STAGE=1; shift ;;
        --skip-boot-smoke) SKIP_BOOT_SMOKE=1; shift ;;
        --write-claims) WRITE_CLAIMS=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
    esac
done

if [[ -z "$SDK_EXE" ]]; then
    if [[ -f "$ROOT/reverse/local.json" ]]; then
        SDK_EXE="$(/usr/bin/python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("sdk_exe",""))' "$ROOT/reverse/local.json")"
    fi
fi
if [[ -z "$SDK_EXE" || ! -f "$SDK_EXE" ]]; then
    echo "SDK executable not found; pass --sdk-exe or set YURIS_SDK_EXE" >&2
    exit 2
fi
if [[ -z "$GAME_EXE" || ! -f "$GAME_EXE" ]]; then
    echo "game executable not found; pass --game-exe" >&2
    exit 2
fi
SDK_EXE="$(cd "$(dirname "$SDK_EXE")" && pwd)/$(basename "$SDK_EXE")"
GAME_EXE="$(cd "$(dirname "$GAME_EXE")" && pwd)/$(basename "$GAME_EXE")"
GAME_DATA="$(cd "$GAME_DATA" && pwd)"

HOST_MACOS_ARCH="$(uname -m)"
DOCKER_BACKEND="$(docker info --format '{{.OperatingSystem}} / {{.Driver}}' 2>/dev/null || echo unknown)"

STAGE_PARENT="$ROOT/reverse/.work/docker-stage"
mkdir -p "$STAGE_PARENT"
STAGE="$(mktemp -d "$STAGE_PARENT/run.XXXXXX")"
cleanup() {
    rm -rf "$STAGE"
}
trap cleanup EXIT

# Build context restricted to reverse/wine + requirements-verify.txt (never repo root or game/)
BUILD_CTX="$STAGE/build-ctx"
mkdir -p "$BUILD_CTX/wine"
cp -R "$ROOT/reverse/wine/Dockerfile" "$ROOT/reverse/wine/smoke.c" "$ROOT/reverse/wine/build-runner.sh" "$ROOT/reverse/wine/run-in-docker.sh" "$BUILD_CTX/wine/"
cp -R "$ROOT/reverse/wine/src" "$BUILD_CTX/wine/src"
cp "$ROOT/reverse/scripts/requirements-verify.txt" "$BUILD_CTX/requirements-verify.txt"

# Verify build context has zero copyrighted assets / executables
if find "$BUILD_CTX" \( -name '*.exe' -o -name '*.dll' -o -name '*.ypf' -o -name '*.ybn' \) | grep -q .; then
    echo "refusing to build: unexpected binary/asset in build context" >&2
    exit 1
fi

if [[ "$NO_BUILD" -eq 0 ]]; then
    docker build --platform "$PLATFORM" \
        --build-arg "APT_MIRROR=$APT_MIRROR" \
        -f "$BUILD_CTX/wine/Dockerfile" \
        -t "$IMAGE" \
        "$BUILD_CTX"
fi

# Clean code+docs staging for /work inside container (no .git, no old reverse/.work, no copyrighted binaries)
WORK_STAGE="$STAGE/work"
mkdir -p "$WORK_STAGE/reverse" "$WORK_STAGE/docs"
cp -R "$ROOT/reverse/scripts" "$WORK_STAGE/reverse/scripts"
cp -R "$ROOT/reverse/commands" "$WORK_STAGE/reverse/commands"
cp -R "$ROOT/reverse/evidence" "$WORK_STAGE/reverse/evidence"
cp -R "$ROOT/reverse/claims" "$WORK_STAGE/reverse/claims"
cp "$ROOT/reverse/README.md" "$ROOT/reverse/SHA256SUMS" "$ROOT/reverse/local.example.json" "$WORK_STAGE/reverse/"
cp -R "$ROOT/reverse/wine" "$WORK_STAGE/reverse/wine"
if [[ -d "$ROOT/reverse/ghidra" ]]; then cp -R "$ROOT/reverse/ghidra" "$WORK_STAGE/reverse/ghidra"; fi
cp "$ROOT/docs/RE-EUPHORIA.md" "$WORK_STAGE/docs/" 2>/dev/null || true
cp "$ROOT/docs/REPRODUCING.md" "$WORK_STAGE/docs/" 2>/dev/null || true
cp -R "$ROOT/docs/reverse" "$WORK_STAGE/docs/reverse"
# Remove caches and any accidental executables from staging
find "$WORK_STAGE" \( -name '__pycache__' -o -name '*.pyc' -o -name '*.exe' -o -name '*.dll' -o -name '*.ypf' -o -name '*.ybn' \) -exec rm -rf {} + 2>/dev/null || true

mkdir -p "$ROOT/reverse/.work/wine-results"
RESULTS_HOST="$ROOT/reverse/.work/wine-results"
RUN_ID="$(date +%Y%m%d_%H%M%S)_$$"
WORK_RESULTS_HOST="$RESULTS_HOST/$RUN_ID"
mkdir -p "$WORK_RESULTS_HOST"

STAGE_MOUNT="$STAGE/mnt"
mkdir -p "$STAGE_MOUNT"
cp -R "$WORK_STAGE" "$STAGE_MOUNT/work_repo"

TASK_CMD=""
case "$TASK" in
    all|w1-w2-suite)
        EXTRA_ARGS=""
        if [[ "$SKIP_BOOT_SMOKE" -eq 1 ]]; then EXTRA_ARGS="--skip-boot-smoke"; fi
        CLAIM_FLAG=""
        if [[ "$WRITE_CLAIMS" -eq 1 ]]; then CLAIM_FLAG="--write-claims"; fi
        TASK_CMD="python3 reverse/scripts/bootstrap.py
python3 reverse/scripts/run_wine_suite.py $EXTRA_ARGS $CLAIM_FLAG"
        ;;
    verify)
        TASK_CMD="python3 reverse/scripts/bootstrap.py
python3 reverse/scripts/verify_doc_claims.py
python3 reverse/scripts/verify_doc_claims.py --with-binaries
python3 reverse/scripts/verify_doc_claims.py --with-unicorn
python3 reverse/scripts/verify_smt_equivalence.py
python3 reverse/scripts/run_scriptpos_ctx_replay.py --no-output
python3 reverse/scripts/run_flow_sequences.py --check
python3 reverse/scripts/run_flow_sequences.py --game --check
python3 reverse/scripts/run_p3_decoder_table.py --check
python3 reverse/scripts/run_p3_decoder_table.py --game --check"
        ;;
    smt)
        TASK_CMD="python3 reverse/scripts/verify_smt_equivalence.py"
        ;;
    fast)
        TASK_CMD="/usr/bin/python3 reverse/scripts/verify_doc_claims.py --fast"
        ;;
    *)
        echo "unknown task $TASK" >&2; exit 2 ;;
esac

set +e
docker run --rm --platform "$PLATFORM" \
    -e HOST_MACOS_ARCH="$HOST_MACOS_ARCH" \
    -e DOCKER_BACKEND="$DOCKER_BACKEND" \
    -e WINEARCH=win32 \
    -e YURIS_SDK_EXE=/inputs/sdk.exe \
    -e YURIS_GAME_EXE=/inputs/game_exe.exe \
    -e YURIS_GAME_DATA=/inputs/game_data \
    -e YURIS_RE_WORK=/work/work_repo/reverse/.work/wine-work \
    -e WINEPREFIX=/work/work_repo/reverse/.work/wine-work/prefix \
    -e WINEDEBUG=-all \
    -e WINELOADER=/usr/lib/wine/wine \
    -e WINESERVER=/usr/lib/wine/wineserver32 \
    -v "$SDK_EXE:/inputs/sdk.exe:ro" \
    -v "$GAME_EXE:/inputs/game_exe.exe:ro" \
    -v "$GAME_DATA:/inputs/game_data:ro" \
    -v "$STAGE_MOUNT:/work:rw" \
    "$IMAGE" \
    bash -c "
        set -e
        trap 'wineserver -k 2>/dev/null || true' EXIT
        echo \"container uname -m: \$(uname -m)\"
        echo \"rosetta dir exists: \$([ -e /run/rosetta ] && echo yes || echo no)\"
        test ! -e /tmp/yure && echo 'container /tmp/yure: ABSENT (verified)'
        test ! -e /tmp/re_audit && echo 'container /tmp/re_audit: ABSENT (verified)'
        cd /work/work_repo
        $TASK_CMD
        echo '[OK] container task completed'
        wineserver -k 2>/dev/null || true
    "
RC=$?
set -e

# Copy results out (excluding WINEPREFIX and extracted ysbin game data to keep host results lean)
mkdir -p "$WORK_RESULTS_HOST"
if [[ -d "$STAGE_MOUNT/work_repo/reverse/.work/wine-work" ]]; then
    cp -R "$STAGE_MOUNT/work_repo/reverse/.work/wine-work/results" "$WORK_RESULTS_HOST/" 2>/dev/null || true
    cp -R "$STAGE_MOUNT/work_repo/reverse/.work/wine-work/wine-suite/results" "$WORK_RESULTS_HOST/" 2>/dev/null || true
    cp -R "$STAGE_MOUNT/work_repo/reverse/.work/wine-work/wine-suite/logs" "$WORK_RESULTS_HOST/" 2>/dev/null || true
    cp -R "$STAGE_MOUNT/work_repo/reverse/.work/wine-work/wine-inputs" "$WORK_RESULTS_HOST/" 2>/dev/null || true
fi

if [[ "$WRITE_CLAIMS" -eq 1 ]]; then
    if [[ -f "$STAGE_MOUNT/work_repo/reverse/claims/wine_trace_summary.json" ]]; then
        cp "$STAGE_MOUNT/work_repo/reverse/claims/wine_trace_summary.json" "$ROOT/reverse/claims/wine_trace_summary.json"
    fi
fi

if [[ "$KEEP_STAGE" -eq 1 ]]; then
    echo "stage kept at $STAGE"
    trap - EXIT
fi

echo "wine results copied to $WORK_RESULTS_HOST (docker exit code $RC)"
exit "$RC"
