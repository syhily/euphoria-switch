from pathlib import Path
import os

REVERSE_ROOT = Path(__file__).resolve().parents[1]
COMMAND_ROOT = REVERSE_ROOT / "commands"
EVIDENCE_ROOT = REVERSE_ROOT / "evidence"
WORK_ROOT = Path(os.environ.get("YURIS_RE_WORK", "/tmp/yure"))
SDK_EXE = Path(os.environ.get("YURIS_SDK_EXE", str(WORK_ROOT / "yu-ris.exe")))
EVAL_TAGS = Path(__file__).with_name("eval_tags.json")
