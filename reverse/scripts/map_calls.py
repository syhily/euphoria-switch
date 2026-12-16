"""Relative call/jmp targets of two matched functions, paired by instruction index."""

from capstone import CS_ARCH_X86, CS_MODE_32, Cs
from capstone.x86 import X86_OP_IMM
from map_sdk_to_game import Image, SDK_EXE, GAME_EXE


def calls(img, va, n):
    md = Cs(CS_ARCH_X86, CS_MODE_32)
    md.detail = True
    out = []
    for ins in md.disasm(img.bytes(va, n), va):
        if (
            (ins.mnemonic == "call" or ins.mnemonic == "jmp")
            and ins.operands
            and ins.operands[0].type == X86_OP_IMM
        ):
            out.append((ins.address, ins.operands[0].imm))
    return out


def pair(sdk_va, game_va, n, sdk=None, game=None):
    sdk = sdk or Image(SDK_EXE)
    game = game or Image(GAME_EXE)
    S, G = calls(sdk, sdk_va, n), calls(game, game_va, n)
    return (
        {hex(s[1]): hex(g[1]) for s, g in zip(S, G)}
        if len(S) == len(G)
        else (len(S), len(G), [hex(x[1]) for x in S], [hex(x[1]) for x in G])
    )
