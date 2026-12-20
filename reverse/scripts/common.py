from pathlib import Path
import os

from paths import (
    REVERSE_ROOT as _REVERSE_ROOT,
    extracted_ysbin as _extracted_ysbin,
    sdk_exe_path as _sdk_exe_path,
    work_root as _work_root,
)

REVERSE_ROOT = _REVERSE_ROOT
COMMAND_ROOT = REVERSE_ROOT / "commands"
EVIDENCE_ROOT = REVERSE_ROOT / "evidence"
WORK_ROOT = _work_root()
SDK_EXE = _sdk_exe_path(verify=False)
EVAL_TAGS = Path(__file__).with_name("eval_tags.json")

X87_CW_RUNTIME = 0x027F


def extracted_ysbin(work=None):
    return _extracted_ysbin(work)


def game_exe(work=None):
    from paths import game_exe_path

    return game_exe_path(verify=False)


def new_uc():
    from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
    from unicorn.x86_const import UC_X86_REG_FPCW

    uc = Uc(UC_ARCH_X86, UC_MODE_32)
    uc.reg_write(UC_X86_REG_FPCW, X87_CW_RUNTIME)
    return uc
