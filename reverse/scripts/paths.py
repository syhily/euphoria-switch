#!/usr/bin/env python3
import hashlib
import json
import os
import struct
import sys
from pathlib import Path

REVERSE_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = REVERSE_ROOT.parent
LOCAL_CONFIG_PATH = REVERSE_ROOT / "local.json"
LOCAL_EXAMPLE_PATH = REVERSE_ROOT / "local.example.json"

EXPECTED_BINARY_SHA256 = {
    "sdk": "828bdccc53981608c8c65181ed01af3e0b811db03c328c73ff384eedfd9262ad",
    "game": "e77a11486b6d94a42f9d7d39fd768b4e763f163b977d3eaed94cf9e13217f995",
}
EXPECTED_BINARY_TIMESTAMP = {
    "sdk": 1346601454,
    "game": 1395106985,
}


class BinaryIdentityError(ValueError):
    pass


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def load_local_config(path=None):
    cfg_path = Path(path) if path else LOCAL_CONFIG_PATH
    if not cfg_path.is_file():
        return {}
    data = json.loads(cfg_path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"{cfg_path}: expected a JSON object")
    return data


def work_root():
    env = os.environ.get("YURIS_RE_WORK")
    if env:
        return Path(env).expanduser().resolve()
    return REVERSE_ROOT / ".work"


def extracted_root(work=None):
    base = Path(work).expanduser().resolve() if work is not None else work_root()
    return base / "extracted"


def extracted_ysbin(work=None):
    return extracted_root(work) / "ysbin"


def results_dir(work=None):
    return (Path(work).expanduser().resolve() if work is not None else work_root()) / "results"


def _cli_value(cli_opts, key):
    if cli_opts is not None:
        if isinstance(cli_opts, dict):
            val = cli_opts.get(key)
        else:
            val = getattr(cli_opts, key, None)
        if val:
            return Path(val).expanduser()
    if key in ("sdk_exe", "game_exe"):
        flag = f"--{key.replace('_', '-')}"
        args = sys.argv[1:]
        for i, arg in enumerate(args):
            if arg == flag and i + 1 < len(args):
                return Path(args[i + 1]).expanduser()
            if arg.startswith(flag + "=") and arg[len(flag) + 1 :]:
                return Path(arg[len(flag) + 1 :]).expanduser()
    return None


def resolve_binary(kind, cli_opts=None, local_config=None, verify=True, allow_unverified=False):
    if kind not in ("sdk", "game"):
        raise ValueError(f"unknown binary kind {kind!r}")
    cfg = load_local_config() if local_config is None else local_config
    cfg_key = "sdk_exe" if kind == "sdk" else "game_exe"
    cli_arg_names = (f"{kind}_exe", "sdk_exe" if kind == "sdk" else "game_exe")
    cli_val = None
    for name in cli_arg_names:
        cli_val = _cli_value(cli_opts, name)
        if cli_val is not None:
            break

    candidates = []
    source = None
    if cli_val is not None:
        candidates.append(cli_val)
        source = f"CLI --{kind}-exe"
    env_val = os.environ.get(f"YURIS_{kind.upper()}_EXE")
    if env_val and not candidates:
        candidates.append(Path(env_val).expanduser())
        source = f"environment YURIS_{kind.upper()}_EXE"
    if cfg.get(cfg_key) and not candidates:
        candidates.append(Path(cfg[cfg_key]).expanduser())
        source = f"reverse/local.json {cfg_key}"

    default_candidates = [
        REVERSE_ROOT / "executables" / ("yu-ris.exe" if kind == "sdk" else "euphoriaHD.exe"),
        REPO_ROOT / ("yu-ris.exe" if kind == "sdk" else "game/euphoriaHD.exe"),
        REVERSE_ROOT / ("yu-ris.exe" if kind == "sdk" else "euphoriaHD.exe"),
        Path.cwd() / ("yu-ris.exe" if kind == "sdk" else "euphoriaHD.exe"),
        work_root() / ("yu-ris.exe" if kind == "sdk" else "euphoriaHD.exe"),
    ]
    if kind == "sdk":
        default_candidates.insert(1, REPO_ROOT / "システム/yu-ris.exe")
    candidates.extend(default_candidates)

    chosen = candidates[0]
    for cand in candidates:
        if cand.is_file():
            chosen = cand
            break

    if not chosen.is_file():
        if not verify:
            return chosen
        raise BinaryIdentityError(
            f"{kind} executable not found (tried {chosen}); provide --{kind}-exe, "
            f"YURIS_{kind.upper()}_EXE, or reverse/local.json"
        )

    chosen = chosen.resolve()
    if verify:
        expected = EXPECTED_BINARY_SHA256[kind]
        actual = sha256_file(chosen)
        if actual != expected and not allow_unverified:
            raise BinaryIdentityError(
                f"{kind} executable SHA-256 mismatch at {chosen}: expected {expected} "
                f"(from §0.2), got {actual}; pass --allow-unverified-binary only for a "
                "deliberately different build"
            )
    return chosen


def sdk_exe_path(verify=True, allow_unverified=False, cli_opts=None, local_config=None):
    return resolve_binary(
        "sdk",
        cli_opts=cli_opts,
        local_config=local_config,
        verify=verify,
        allow_unverified=allow_unverified,
    )


def game_exe_path(verify=True, allow_unverified=False, cli_opts=None, local_config=None):
    return resolve_binary(
        "game",
        cli_opts=cli_opts,
        local_config=local_config,
        verify=verify,
        allow_unverified=allow_unverified,
    )


def pe_timestamp(path):
    with open(path, "rb") as fh:
        head = fh.read(0x400)
        pe_off = struct.unpack_from("<I", head, 0x3C)[0]
        fh.seek(pe_off + 8)
        return struct.unpack("<I", fh.read(4))[0]


def resolve_game_data(cli_opts=None, local_config=None):
    cfg = load_local_config() if local_config is None else local_config
    cli_dir = _cli_value(cli_opts, "game_data")
    if cli_dir is not None:
        chosen = cli_dir
    elif os.environ.get("YURIS_GAME_DATA"):
        chosen = Path(os.environ["YURIS_GAME_DATA"]).expanduser()
    elif cfg.get("game_data"):
        chosen = Path(cfg["game_data"]).expanduser()
    else:
        candidates = [REPO_ROOT / "game", Path.cwd() / "game"]
        chosen = next((p for p in candidates if (p / "pac" / "bn.ypf").is_file()), candidates[0])
    return chosen.resolve()


def bn_ypf_path(cli_opts=None, local_config=None):
    data_dir = resolve_game_data(cli_opts=cli_opts, local_config=local_config)
    if data_dir.is_file() or data_dir.name.lower() == "bn.ypf":
        return data_dir
    direct = data_dir / "bn.ypf"
    in_pac = data_dir / "pac" / "bn.ypf"
    if direct.is_file():
        return direct
    return in_pac
