#!/usr/bin/env python3
"""merge_proof: 深度对照校的候选生成器(启发式, 非判决)。

用法:
  python3 switch/tools/translate/merge_proof.py negation [lo] [hi]   # 否定极性候选
  python3 switch/tools/translate/merge_proof.py direction [lo] [hi]  # 使役/被动方向候选
输出: [级别] key / JP / MT (需回到日文与场景人工判定)
"""
import os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib

JP_NEG = re.compile(r'(?<!つ)ない|ません|なかった|(?<!死)ぬ(?!け)(?!る)(?!ぐ)(?!く)(?!い)(?!ち)|(?<!が)(?<!わ)(?<!必)(?<!後)(?<!な)(?<!ま)(?<!た)(?<!う)(?<!き)(?<!恥)(?<!と)ず(?!る)|だめ|駄目|違う|違っ|無理|やめろ|やめて|禁止')
CN_NEG = re.compile(r'不|没|别|无|非|未|莫|休|并非|绝非|毫无|岂|哪[里里]|怎么可|谁能|何曾|错[了世]|少|难以|无法|难掩')
JP_PASS = re.compile(r'される|された|れている|れていた|られる|られた')
CN_PASS = re.compile(r'被|受|遭|挨|让|给|由|获得|得到|得到')
JP_CAUS = re.compile(r'させる|させた|させて|せる|せろ|せよ')
CN_CAUS = re.compile(r'让|使|叫|令|请|给|要')

def iter_scene(lo, hi):
    for sid in sorted(lib.scene_sids()):
        if lo is not None and not (lo <= sid <= hi): continue
        jp = {o['key']: o.get('japanese','') for o in lib.load_jsonl(lib.scene_path(sid, '.jp'))}
        for o in lib.load_jsonl(scene_path := lib.scene_path(sid)):
            yield sid, o['key'], jp.get(o['key'],''), o.get('translation','')

def _neg_ok(j, m):
    """日文惯用否定句式 → 中文正说/反问的豁免"""
    if 'しか' in j: return True                      # しか〜ない = 只有
    if re.search(r'じゃない|ではない|じゃん', j): return True   # 反问/确认
    if 'はず' in j or 'わけ' in j: return True        # 推量: 明明/肯定/不可能
    if re.search(r'なければ|なくちゃ|ないといけ', j) and re.search(r'必须|要|得|不然|不能', m): return True
    if re.search(r'ざるを得|ずには|ないではいられ', j) and re.search(r'忍不住|不由|不得', m): return True
    if j.rstrip('」』…。！？　 ').endswith(('ない？','ないの？','ないのか','んか？','ないか')) and re.search(r'[？?]', m): return True
    if re.search(r'やめろ|やめて', j) and re.search(r'住手|住口|停|算了', m): return True
    if '澱み' in j or re.search(r'≫み?ない', j): return True
    if re.search(r'ず[ぶぱっぞちゃゅぉお]', j): return True   # 拟声ず
    if '滅多にない' in j and re.search(r'难得|少有|罕见', m): return True
    if '変わらない' in j and re.search(r'一样|依旧|照旧|如常', m): return True
    if re.search(r'(ひど|酷)く?ない', j) and re.search(r'过分|太', m): return True
    if 'ずっと' in j and re.search(r'比|更', m): return True
    if re.search(r'(分か|わか)ら(ない|ん)。?$|の分から|か分から', j): return True   # A还是B谁也不知道→开放式
    if '相変わらず' in j or 'あいかわらず' in j: return True
    if re.search(r'(情け|仕方|しかた|しょう|みっとも|くだら|勿体|危|違い|つまら|ぎこち)が?ない|要らない|何でもない|(情け|みっとも|勿体)なかった', j): return True
    if 'かもしれない' in j and re.search(r'也许|可能|或许|说不定|怕是', m): return True
    if re.search(r'なくては(ならない)?|ないと(いけ|だめ)?', j) and re.search(r'必须|得|要|才行|不然|不能|只好|不得不', m): return True
    if re.search(r'(ない|んか)(よな)?(…+)?(だろうか)?$', j.rstrip('」』。！？　 ')) and re.search(r'[吧吗呢么对]|还能|再', m): return True
    if re.search(r'(て|が)ならない|たまらない|おかしく?ない|かねない', j): return True
    if '変わりはない' in j and re.search(r'依然|依旧|照旧', m): return True
    if re.search(r'こと(も|は)?ない', j) and re.search(r'必|何|曾|首次|头一回|第一次', m): return True
    kana = sum(1 for c in j if c in 'ぁぃぅぇぉっー぀-ゖァ-ヺ')
    if len(j) <= 40 and kana / max(len(j), 1) > 0.7: return True   # 拟声行
    return False

def negation(lo=None, hi=None):
    t1 = t2 = t3 = 0
    for sid, k, j, m in iter_scene(lo, hi):
        jn, cn = bool(JP_NEG.search(j)), bool(CN_NEG.search(m))
        if jn and not cn:
            if _neg_ok(j, m): continue
            tail = j.rstrip('」』…。！？　')
            if JP_NEG.search(tail[-6:]):
                t1 += 1; print(f'[T1] {k}\n  JP: {j[:64]}\n  MT: {m[:64]}')
            elif len(m) > 20:
                t2 += 1; print(f'[T2] {k}\n  JP: {j[:64]}\n  MT: {m[:64]}')
        elif False:
            pass  # T3(多译否定)噪声过高, 默认关闭
    print(f'# negation T1={t1} T2={t2} T3={t3}')

def direction(lo=None, hi=None):
    t = 0
    for sid, k, j, m in iter_scene(lo, hi):
        if len(m) < 14: continue
        if JP_PASS.search(j) and not CN_PASS.search(m):
            t += 1; print(f'[PASS] {k}\n  JP: {j[:64]}\n  MT: {m[:64]}')
        elif JP_CAUS.search(j) and not CN_CAUS.search(m):
            t += 1; print(f'[CAUS] {k}\n  JP: {j[:64]}\n  MT: {m[:64]}')
    print(f'# direction candidates={t}')

if __name__ == '__main__':
    a = sys.argv[1:]
    mode = a[0] if a else 'negation'
    lo = int(a[1]) if len(a) > 1 else None
    hi = int(a[2]) if len(a) > 2 else None
    {'negation': negation, 'direction': direction}[mode](lo, hi)
