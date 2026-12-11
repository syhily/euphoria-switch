#!/usr/bin/env python3
"""merge_scan: 粗比模式的异常签名扫描。输出疑似问题行, 供人工复核。

用法: python3 switch/tools/translate/merge_scan.py <sid> [sid2]
签名: 主语人名错位 / 数字不一致 / 句首省略号奇偶 / MT含日文标点 / HU未译占比
"""
import os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib

NAMES = ['恵輔','合歓','叶','凛音','梨香','菜月','都子','白夜','蒔羽','蓮','聖']
CN = {'恵輔':'惠辅','合歓':'合欢','叶':'叶','凛音':'凛音','梨香':'梨香','菜月':'菜月','都子':'都子','白夜':'白夜','蒔羽':'莳羽','蓮':'莲','聖':'圣'}

def digits(s):
    return re.findall(r'[0-9０-９]+|[一二三四五六七八九十百]+', s)

_D = {'〇':0,'零':0,'一':1,'壹':1,'二':2,'两':2,'三':3,'四':4,'五':5,'六':6,'七':7,'八':8,'九':9}
def _cn2int(s):
    if any(c in s for c in '百千'): return None
    if s == '十': return 10
    if '十' in s:
        a, _, b = s.partition('十')
        v = _D.get(a, 1) if a else 1
        return v*10 + (_D.get(b, 0) if b else 0)
    return _D.get(s)

def _tokens(s):
    out = []
    s = s.translate(str.maketrans('０１２３４５６７８９','0123456789'))
    for m in re.finditer(r'\d+|[〇零一二两三四五六七八九十]+', s):
        tok = m.group(0)
        if tok.isdigit():
            out.append(('d', tok, int(tok)))
        else:
            v = _cn2int(tok)
            out.append(('c', tok, v))
    return out

def _num_ok(j, m):
    jt, mt_ = _tokens(j), _tokens(m)
    mvals = {}
    for kind, tok, v in mt_:
        mvals.setdefault(v if v is not None else ('s', kind, tok), 0)
        mvals[v if v is not None else ('s', kind, tok)] += 1
    for kind, tok, v in jt:
        if tok == '二' and 'の腕' in j[max(0,j.find(tok)-2):j.find(tok)+4]:
            continue
        key = v if v is not None else ('s', kind, tok)
        if mvals.get(key, 0) > 0:
            mvals[key] -= 1
            continue
        if v is None:
            return False
    return True

def scan(sid):
    mt = lib.load_jsonl(lib.scene_path(sid))
    jp = {o['key']: o.get('japanese','') for o in lib.load_jsonl(lib.scene_path(sid, '.jp'))}
    hu = {o['key']: o.get('human','') for o in lib.load_jsonl(lib.scene_path(sid, '.human'))}
    flags = []
    hu_untrans = sum(1 for k, h in hu.items() if h == jp.get(k,'') and h.strip())
    for o in mt:
        k, j, m = o['key'], jp.get(o['key'],''), o.get('translation','')
        # 1) 主语人名错位: JP 提到某人, MT 提到不同人(同一行只看单一名词出现)
        jn = [n for n in NAMES if n in j]
        cn = [CN[n] for n in NAMES if CN[n] in m]
        if jn and len(jn) == 1 and cn and len(cn) == 1 and CN[jn[0]] != cn[0]:
            flags.append(('NAME', k, j[:40], m[:40]))
        # 2) 数字集合不一致(忽略全半角差异)
        jd = set(d.replace('０','0').replace('１','1').replace('２','2').replace('３','3').replace('４','4').replace('５','5').replace('６','6').replace('７','7').replace('８','8').replace('９','9') for d in digits(j))
        md = set(digits(m))
        if jd and md and not jd & md and not _num_ok(j, m):
            flags.append(('NUM', k, j[:48], m[:48]))
        # 3) 句首省略号长度差
        je = len(j) - len(j.lstrip('…'))
        me = len(m) - len(m.lstrip('…'))
        if je and me and abs(je - me) >= 4:
            flags.append(('ELL', k, j[:24], m[:24]))
        # 4) MT 残留日文符号
        if re.search(r'[ぁ-ゖァ-ヺー「」『』〜・]', m):
            flags.append(('JP!', k, j[:30], m[:30]))
    print(f'## s{sid}: {len(mt)} keys, HU未译={hu_untrans}, 疑似={len(flags)}')
    for t, k, j, m in flags:
        print(f'  [{t}] {k}\n    JP: {j}\n    MT: {m}')

if __name__ == '__main__':
    a = sys.argv[1:]
    if len(a) == 1: scan(int(a[0]))
    elif len(a) == 2:
        for s in range(int(a[0]), int(a[1])+1): scan(s)
    else: print(__doc__)
