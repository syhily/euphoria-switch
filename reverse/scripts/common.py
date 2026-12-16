from pathlib import Path
import os

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
from unicorn.x86_const import UC_X86_REG_FPCW

REVERSE_ROOT = Path(__file__).resolve().parents[1]
COMMAND_ROOT = REVERSE_ROOT / "commands"
EVIDENCE_ROOT = REVERSE_ROOT / "evidence"
WORK_ROOT = Path(os.environ.get("YURIS_RE_WORK", "/tmp/yure"))
SDK_EXE = Path(os.environ.get("YURIS_SDK_EXE", str(WORK_ROOT / "yu-ris.exe")))
EVAL_TAGS = Path(__file__).with_name("eval_tags.json")

X87_CW_RUNTIME = 0x027F


def new_uc():
    uc = Uc(UC_ARCH_X86, UC_MODE_32)
    uc.reg_write(UC_X86_REG_FPCW, X87_CW_RUNTIME)
    return uc
