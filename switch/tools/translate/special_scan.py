#!/usr/bin/env python3
"""special_scan: 直译风险候选扫描(日文特殊表达无法直译的行)。

信号:
  marker   日文侧标记命中: idiom 惯用语 / irony 反讽 / onomat 拟态词 /
           euph 委婉隐语 / favor 授受句式 / kata 片假名特殊义 / tone 女性语气
  diverge  真人译文与现译 bigram 相似度过低(大幅分歧)
  hot = marker 且中度分歧; rule = 命中均为 decisions.md 已定标准的类别(tone/favor),
  过目即可; same = 现译≈真人, 基本已确认。候选是线索, 不是判决。

输出: target/review/special/{candidates.jsonl,candidates.tsv,by_scene.tsv,summary.md}
用法: python3 switch/tools/translate/special_scan.py            # 全量(场景+characters/choices/literals)
      python3 switch/tools/translate/special_scan.py 192 274    # 仅指定场景, 前 40 行打到 stdout
"""
import json
import os
import re
import sys
from collections import Counter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib

OUT_DIR = os.path.join(lib.MERGE_DIR, "..", "special")
DIVERGE_MAX = 0.10
HOT_MAX = 0.30
MIN_DIV_LEN = 6
STDOUT_LIMIT = 40

# (类别, 类型, 标记, 提示)。类型: sub=子串, re=正则, onomat=拟态词(自动加片假名变体)
LEX = [
    # --- idiom 惯用语/谚语 ---
    ("idiom", "sub", "金輪際", "今后绝不…; 直译不通"),
    ("idiom", "sub", "開いた口が塞が", "目瞪口呆(离谱到说不出话)"),
    ("idiom", "sub", "言葉を失", "说不出话; 已发现多译法, 需统一"),
    ("idiom", "sub", "虫が良", "只顾自己占便宜; 直译不通"),
    ("idiom", "sub", "虫がい", "只顾自己占便宜; 直译不通"),
    ("idiom", "sub", "舌を巻く", "折服/惊叹; 也可能是H场景字面卷舌"),
    ("idiom", "sub", "舌を巻い", "折服/惊叹; 也可能是字面卷舌"),
    ("idiom", "sub", "舌を巻か", "折服/惊叹; 也可能是字面卷舌"),
    ("idiom", "sub", "度肝を抜", "吓一大跳"),
    ("idiom", "sub", "肝を冷", "吓得魂飞魄散"),
    ("idiom", "sub", "魂が抜", "失魂落魄"),
    ("idiom", "sub", "生きた心地", "不知身在何处/魂不守舍"),
    ("idiom", "sub", "血の気が引", "脸色刷白"),
    ("idiom", "sub", "気が狂", "神智失常/疯掉"),
    ("idiom", "sub", "頭がおかしく", "脑子出问题"),
    ("idiom", "sub", "白々しい", "假惺惺/装模作样"),
    ("idiom", "sub", "いい度胸", "好大的胆子"),
    ("idiom", "sub", "さじを投", "无可救药/放弃治疗"),
    ("idiom", "sub", "手詰", "走投无路/无计可施"),
    ("idiom", "sub", "身も蓋も", "直白得让人无话可说"),
    ("idiom", "sub", "猫を被", "装乖/装无辜"),
    ("idiom", "sub", "猫かぶ", "装乖/装无辜"),
    ("idiom", "sub", "とばっち", "殃及池鱼/无辜受累"),
    ("idiom", "sub", "二言目に", "张口闭口都是"),
    ("idiom", "sub", "知った風", "摆出一副什么都懂的样子"),
    ("idiom", "sub", "舐めた口", "说话不知天高地厚"),
    ("idiom", "sub", "いいご身分", "真是好命/好不自在"),
    ("idiom", "sub", "ご愁傷", "节哀顺变(常反讽)"),
    ("idiom", "sub", "お手並み", "领教你的本事"),
    ("idiom", "sub", "思い知らせ", "让他尝尝苦头/好好记住"),
    ("idiom", "sub", "思い知る", "尝到苦头/认清"),
    ("idiom", "sub", "思う存分", "尽情/随心所欲"),
    ("idiom", "sub", "好きなだけ", "随你便/要多少都可以"),
    ("idiom", "sub", "心行くまで", "尽情享受"),
    ("idiom", "sub", "骨の髄まで", "刻到骨子里/彻头彻尾"),
    ("idiom", "sub", "涙も枯", "眼泪流干"),
    ("idiom", "sub", "どうあがい", "怎么挣扎也"),
    ("idiom", "sub", "ことごとく", "一个不剩/全部"),
    ("idiom", "sub", "成すすべ", "束手无策"),
    ("idiom", "sub", "為す術", "束手无策"),
    ("idiom", "sub", "成り行き", "事态发展; に任せる=顺其自然"),
    ("idiom", "sub", "性根", "骨子里的品性; 直译不通"),
    ("idiom", "sub", "性懲りも", "不长记性/屡教不改"),
    ("idiom", "sub", "減らず口", "嘴硬/贫嘴"),
    ("idiom", "sub", "減るもんじゃ", "又不会少块肉/又不吃亏"),
    ("idiom", "sub", "あっさり", "干脆/轻易地(拒绝或接受)"),
    ("idiom", "sub", "格が違", "不是一个档次"),
    ("idiom", "sub", "見くび", "小看/轻视"),
    ("idiom", "sub", "鼻で笑", "嗤之以鼻(轻蔑)"),
    ("idiom", "sub", "うんざり", "受够了/腻烦"),
    ("idiom", "sub", "たまったもん", "让人受不了"),
    ("idiom", "sub", "知ったこと", "关我什么事"),
    ("idiom", "sub", "悦に浸", "沾沾自喜/沉溺快感"),
    ("idiom", "sub", "我を忘れ", "忘乎所以/神魂颠倒"),
    ("idiom", "sub", "いい加減", "适可而止(にしろ)/敷衍马虎(な)"),
    ("idiom", "sub", "だらしな", "没出息/松垮"),
    ("idiom", "sub", "生ぬるい", "太轻了/不够狠(处理)"),
    ("idiom", "sub", "聞き飽", "听腻了(傲慢)"),
    ("idiom", "sub", "身勝手", "自私任性; 直译不通"),
    ("idiom", "sub", "無様", "难看/出丑; 直译不通"),
    ("idiom", "sub", "成敗", "收拾/惩治; 中文'成败'是陷阱"),
    ("idiom", "sub", "お灸", "惩罚/教训(お灸を据える)"),
    ("idiom", "sub", "お仕置き", "惩罚/教训(主人对奴)"),
    ("idiom", "sub", "躾", "管教/调教"),
    ("idiom", "sub", "行儀", "规矩/礼仪(调教语境)"),
    ("idiom", "sub", "所作", "举止/仪态(调教语境)"),
    ("idiom", "sub", "飼い慣ら", "驯服/调教得服帖"),
    ("idiom", "sub", "舌なめずり", "舔唇(垂涎/淫笑)"),
    ("idiom", "sub", "しつけ", "管教/调教"),
    ("idiom", "sub", "ご褒美", "奖励(调教语境)"),

    # --- irony 反讽/皮肉(褒贬方向易翻转) ---
    ("irony", "sub", "さすが", "不愧是…; 常带皮肉, 注意褒贬方向"),
    ("irony", "sub", "お見事", "精彩/干得漂亮(常反讽)"),
    ("irony", "sub", "ご立派", "真伟大/真了不起(常反讽)"),
    ("irony", "sub", "感心", "佩服(反讽用法多)"),
    ("irony", "sub", "大した", "了不起; 常反讽"),
    ("irony", "sub", "呆れ", "无语/服了(轻蔑)"),
    ("irony", "sub", "お上手", "真会说话(敷衍/反讽)"),
    ("irony", "sub", "ご苦労", "辛苦了; 注意身份与语气"),
    ("irony", "sub", "よく言う", "还好意思说"),
    ("irony", "sub", "よくも", "亏你敢…/竟敢…"),
    ("irony", "sub", "笑わせ", "真可笑/别逗了(反讽)"),
    ("irony", "sub", "憎ら", "可恨又拿他没办法"),
    ("irony", "sub", "やられた", "中招/被将了一军"),
    ("irony", "sub", "やるじゃな", "有两下子嘛(意外+反讽)"),
    ("irony", "re", r"最低(?!限)", "『真恶劣/人渣』语气; 别译'最差'"),
    ("irony", "sub", "お粗末", "拙劣(自谦/反讽)"),

    # --- onomat 拟态词(自动加片假名变体) ---
    ("onomat", "onomat", "ぎり", None),
    ("onomat", "onomat", "きりきり", None),
    ("onomat", "sub", "ぐる", None),
    ("onomat", "re", r"グル(?=[グルッ])", None),
    ("onomat", "re", r"ぐに(?=[ゃゅっぐり])", None),
    ("onomat", "re", r"グニ(?=[ャュッグリ])", None),
    ("onomat", "re", r"ぐり(?![せ])", None),
    ("onomat", "re", r"グリ(?!セ)", None),
    ("onomat", "onomat", "もぞ", None),
    ("onomat", "onomat", "こね", None),
    ("onomat", "re", r"のた(?=[うま])", None),
    ("onomat", "re", r"ノタ(?=[ウマ])", None),
    ("onomat", "re", r"むず(?=[むが])", None),
    ("onomat", "re", r"ムズ(?=[ムガ])", None),
    ("onomat", "onomat", "ぱく", None),
    ("onomat", "onomat", "じん", None),
    ("onomat", "onomat", "ずき", None),
    ("onomat", "onomat", "ひり", None),
    ("onomat", "sub", "ぐら", None),
    ("onomat", "re", r"グラ(?![フマ])", None),
    ("onomat", "onomat", "ゆら", None),
    ("onomat", "re", r"(?<!ん)ぷる", None),
    ("onomat", "re", r"(?<!ン)プル", None),
    ("onomat", "re", r"ぷり(?![ん])", None),
    ("onomat", "re", r"プリ(?!ン)", None),
    ("onomat", "onomat", "ぷつ", None),
    ("onomat", "onomat", "ぷに", None),
    ("onomat", "onomat", "にゅる", None),
    ("onomat", "onomat", "ねと", None),
    ("onomat", "onomat", "ねば", None),
    ("onomat", "onomat", "べと", None),
    ("onomat", "onomat", "ぐちゅ", None),
    ("onomat", "onomat", "くちゅ", None),
    ("onomat", "onomat", "ぬち", None),
    ("onomat", "onomat", "ぬる", None),
    ("onomat", "onomat", "じゅる", None),
    ("onomat", "onomat", "じゅぼ", None),
    ("onomat", "onomat", "ずぷ", None),
    ("onomat", "onomat", "ぴちゃ", None),
    ("onomat", "onomat", "ちゃぷ", None),
    ("onomat", "onomat", "じゅぷ", None),
    ("onomat", "onomat", "とろ", None),
    ("onomat", "onomat", "びしょ", None),
    ("onomat", "onomat", "そわ", None),
    ("onomat", "onomat", "ぞく", None),
    ("onomat", "onomat", "ぞわ", None),
    ("onomat", "onomat", "びく", None),
    ("onomat", "onomat", "びり", None),
    ("onomat", "re", r"がく(?![ぜ])", None),
    ("onomat", "re", r"ガク(?![ゼ])", None),
    ("onomat", "onomat", "へな", None),
    ("onomat", "onomat", "ぐった", None),
    ("onomat", "onomat", "むっ", None),
    ("onomat", "onomat", "むか", None),
    ("onomat", "onomat", "ひや", None),
    ("onomat", "onomat", "はら", None),
    ("onomat", "re", r"くら(?=[くくりっ])", None),
    ("onomat", "re", r"クラ(?=[ククリッ])", None),
    ("onomat", "onomat", "ふら", None),
    ("onomat", "onomat", "にや", None),
    ("onomat", "onomat", "ぶる", None),

    # --- euph 委婉/隐语/H惯用 ---
    ("euph", "sub", "ご馳走", "招待吃/被口(看语境)"),
    ("euph", "sub", "奉仕", "服务/侍奉(性)"),
    ("euph", "sub", "可愛がる", "疼爱→常为'调教/玩弄'反话"),
    ("euph", "sub", "責める", "H语境'进攻/调教'; 别译成'责备'"),
    ("euph", "sub", "いじる", "拨弄/玩弄(性)"),
    ("euph", "sub", "いじめ", "欺负→H语境玩弄凌虐"),
    ("euph", "sub", "開発", "身体开发(性); 中文'开发'歧义"),
    ("euph", "sub", "ほぐ", "放松/揉开(身体)"),
    ("euph", "sub", "味わ", "品尝(身体)→品味玩弄"),
    ("euph", "sub", "堪能", "尽兴/大饱(…福)"),
    ("euph", "sub", "堕とす", "拉堕落/攻陷; '堕'单字中文不成词"),
    ("euph", "sub", "雄を知", "尝到男人滋味(开苞)"),
    ("euph", "sub", "女を知", "尝到女人滋味"),
    ("euph", "sub", "雌を知", "尝到女人滋味(贬)"),
    ("euph", "sub", "疼く", "隐痒/悸动(性); 别译成'疼'"),
    ("euph", "sub", "蕩け", "酥掉/融化(快感)"),
    ("euph", "sub", "蕩か", "使融化/撩得酥软"),
    ("euph", "sub", "吐息", "喘息/娇喘; 别译'吐气'"),
    ("euph", "sub", "甘い声", "甜腻嗓音"),
    ("euph", "sub", "ほどけ", "松懈/脱力(身体松开)"),
    ("euph", "sub", "戻れなく", "再也回不去(沦陷)"),
    ("euph", "sub", "相性", "身体契合度; 中文无'相性'词"),
    ("euph", "sub", "慣らす", "调教得习惯/驯熟(他动词)"),
    ("euph", "sub", "抱く", "要/睡(性隐语) vs 拥抱; 看语境"),
    ("euph", "sub", "抱かれ", "被睡/被上(性隐语)"),
    ("euph", "sub", "ちょうだい", "给我/要(撒娇口吻)"),
    ("euph", "sub", "たまら", "受不了/好爽(快感); 也指羡慕"),
    ("euph", "sub", "戯れ", "调情/嬉戏玩弄(H语境)"),
    ("euph", "sub", "悪戯", "恶作剧→H语境玩弄"),
    ("euph", "sub", "見世物", "当众展示(羞辱)"),
    ("euph", "sub", "お漏らし", "失禁/尿裤子"),
    ("euph", "sub", "漏ら", "漏出/失禁(羞耻); 也指泄密"),

    # --- favor 授受/恩惠句式(日语恩惠框架无直译) ---
    ("favor", "sub", "てくれ", "帮我做(恩惠句式; 质问'你要为我做到吗')"),
    ("favor", "sub", "てもら", "请你做/靠人做"),
    ("favor", "sub", "てあげ", "为你做(施惠; H语境常傲慢'赏你')"),
    ("favor", "sub", "てやる", "做给你看/给你尝尝(施与威胁); 别译'为你做'"),
    ("favor", "sub", "てやられ", "反被摆了一道"),
    ("favor", "sub", "くれてやる", "施舍给你(傲慢)"),
    ("favor", "sub", "ねだり", "撒娇讨要"),
    ("favor", "sub", "お願いだから", "求你了"),

    # --- kata 片假名特殊义 ---
    ("kata", "re", r"イ[くきけっかこ]", "高潮来临; 按成人语境译(去了/顶点), 不是'去'"),
    ("kata", "sub", "サド", "施虐(SM); 别音译'萨德'"),
    ("kata", "sub", "マゾ", "受虐(SM)"),
    ("kata", "sub", "ドM", "超级受虐体质"),
    ("kata", "sub", "ドＭ", "超级受虐体质"),
    ("kata", "sub", "ドS", "超级施虐体质"),
    ("kata", "sub", "ドＳ", "超级施虐体质"),
    ("kata", "sub", "ハード", "重口/高强度(SM)"),
    ("kata", "sub", "ソフト", "轻口/温柔(SM)"),
    ("kata", "re", r"ペット(?!ボトル|ショップ|フード)", "宠物(调教称呼)"),
    ("kata", "sub", "オモチャ", "玩具(人被物化)"),
    ("kata", "sub", "牝", "雌性/母狗(贬); 中文需意译"),
    ("kata", "sub", "メス", "雌/母(贬称)"),
    ("kata", "sub", "種付け", "配种/播种(射精隐语)"),
    ("kata", "sub", "バイブ", "振动棒(道具名)"),
    ("kata", "sub", "ローター", "跳蛋(道具名)"),
    ("kata", "sub", "イラマチオ", "深喉(口交)"),
    ("kata", "sub", "アへ顔", "高潮失神表情"),
    ("kata", "sub", "首輪", "项圈(调教道具/称谓)"),

    # --- tone 女性语气词(声线层面, 非硬错; 按角色声线表处理, 见 decisions.md) ---
    ("tone", "re", r"のよ(?![うなだ])", "女性断定语气'…哦/呢'; 别译'哟'滥用"),
    ("tone", "sub", "かしら", "女性语气'…呢'; 影响声线"),
    ("tone", "sub", "ですわ", "贵族女性语气"),
]

ONOMAT_HINT = "拟态词: 按状态/节奏意译, 别译成生硬动词"


def _kata(s):
    return "".join(chr(ord(c) + 0x60) if "ぁ" <= c <= "ゖ" else c for c in s)


def _expand():
    out = []
    for cat, kind, pat, hint in LEX:
        if kind == "onomat":
            out.append((cat, "sub", pat, ONOMAT_HINT))
            k = _kata(pat)
            if k != pat:
                out.append((cat, "sub", k, ONOMAT_HINT))
        elif kind == "re":
            out.append((cat, "re", re.compile(pat), hint))
        else:
            out.append((cat, "sub", pat, hint))
    return out


PAT = _expand()


def scan_jp(j):
    hits = []
    for cat, kind, pat, hint in PAT:
        if kind == "sub":
            if pat in j:
                hits.append((cat, pat, hint))
        elif pat.search(j):
            hits.append((cat, pat.pattern, hint))
    return hits


def _bigrams(s):
    return {s[i:i + 2] for i in range(len(s) - 1)}


def dice(a, b):
    if not a or not b:
        return 0.0
    ga, gb = _bigrams(a), _bigrams(b)
    return 2.0 * len(ga & gb) / (len(ga) + len(gb))


SPK_MT = re.compile(r"^[^：:]{1,6}[:：]")
SPK_HU = re.compile(r"^[^「]{1,6}「")


def diverges(j, mt, hu):
    """真人参考与现译的大幅分歧。拟音行/过短行不算。"""
    m = SPK_MT.sub("", mt).replace("“", "").replace("”", "")
    h = SPK_HU.sub("", hu).replace("「", "").replace("」", "")
    jc = re.sub(r"[ぁ-ゖァ-ヺー「」『』…！？・ー。、　]", "", j)
    if (not jc and len(j) < 30) or len(m) < MIN_DIV_LEN or len(h) < MIN_DIV_LEN:
        return None
    return dice(m, h)


def triples(sids=None):
    """产出 (origin, sid, mt列表, jp字典, hu字典)。"""
    if sids:
        for sid in sids:
            yield ("scene", sid, lib.load_jsonl(lib.scene_path(sid)),
                   lib.scene_path(sid, ".jp"), lib.scene_path(sid, ".human"))
        return
    for sid in sorted(lib.scene_sids()):
        yield ("scene", sid, lib.load_jsonl(lib.scene_path(sid)),
               lib.scene_path(sid, ".jp"), lib.scene_path(sid, ".human"))
    for g in lib.GROUPS:
        yield (g, 0, lib.load_jsonl(lib.group_path(g)),
               lib.group_path(g, ".jp"), lib.group_path(g, ".human"))


RULE_CATS = {"tone", "favor"}  # decisions.md 已定标准的类别, 仅过目
SIGNAL_ORDER = {"hot": 0, "diverge": 1, "marker": 2, "rule": 3, "same": 4}


def main():
    sids = [int(a) for a in sys.argv[1:] if a.isdigit()]
    rows = []
    cat_count = Counter()
    pat_count = Counter()
    n_jp = n_hu = 0
    scenes = Counter()
    for origin, sid, mt_list, jp_path, hu_path in triples(sids or None):
        jp = {o["key"]: o.get("japanese", "") for o in lib.load_jsonl(jp_path)}
        hu = {o["key"]: o.get("human", "") for o in lib.load_jsonl(hu_path)}
        for o in mt_list:
            k = o["key"]
            j = jp.get(k, "")
            m = o.get("translation", "")
            if not j or not m or m == j:
                continue
            n_jp += 1
            h = hu.get(k, "")
            if h:
                n_hu += 1
            hits = scan_jp(j)
            d = diverges(j, m, h) if h and h != j else None
            div = d is not None and d < DIVERGE_MAX
            if not hits and not div:
                continue
            cats = "+".join(dict.fromkeys(c for c, _, _ in hits)) or "diverge"
            hints = list(dict.fromkeys(hh for _, _, hh in hits if hh))
            strong = d is not None and d < DIVERGE_MAX
            if hits and all(c in RULE_CATS for c, _p, _h in hits) and not strong:
                sig = "rule"
            elif strong:
                sig = "diverge"
            elif hits and d is not None and d >= 0.85:
                sig = "same"
            elif hits and d is not None and d < HOT_MAX:
                sig = "hot"
            else:
                sig = "marker"
            for c, p, _h in hits:
                pat_count[(c, p)] += 1
            rows.append({
                "key": k,
                "origin": origin,
                "signal": sig,
                "cats": cats,
                "d": round(d, 3) if d is not None else "",
                "hints": hints,
                "jp": j,
                "mt": m,
                "hu": h,
            })
            for c in cats.split("+"):
                cat_count[c] += 1
            scenes[(origin, sid)] += 1

    rows.sort(key=lambda r: (SIGNAL_ORDER[r["signal"]], r["cats"], r["key"]))

    os.makedirs(OUT_DIR, exist_ok=True)
    jsonl_path = os.path.join(OUT_DIR, "candidates.jsonl")
    with open(jsonl_path, "w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n")

    tsv_path = os.path.join(OUT_DIR, "candidates.tsv")
    with open(tsv_path, "w", encoding="utf-8") as f:
        f.write("signal\tcats\tkey\tdice\thint\tjp\tmt\thu\n")
        for r in rows:
            f.write("\t".join([
                r["signal"], r["cats"], r["key"], str(r["d"]),
                " | ".join(r["hints"]), r["jp"][:48], r["mt"][:48], r["hu"][:48],
            ]) + "\n")

    scene_path = os.path.join(OUT_DIR, "by_scene.tsv")
    with open(scene_path, "w", encoding="utf-8") as f:
        f.write("origin\tsid\tcandidates\n")
        for (origin, sid), n in sorted(scenes.items()):
            f.write(f"{origin}\t{sid}\t{n}\n")

    sig_n = Counter(r["signal"] for r in rows)
    pat_lines = []
    for (cat, pat), n in pat_count.most_common():
        flag = " <- 建议规则级处理" if n > 200 else ""
        pat_lines.append(f"  {cat}\t{pat}\t{n}{flag}")
    with open(os.path.join(OUT_DIR, "summary.md"), "w", encoding="utf-8") as f:
        f.write("# special_scan summary\n\n")
        f.write(f"- 扫描 {n_jp} 行(有日文+现译), 其中 {n_hu} 行有真人参考\n")
        f.write(f"- 候选 {len(rows)} 行: hot={sig_n['hot']}(标记+真人分歧0.10~0.30), diverge={sig_n['diverge']}(真人分歧<0.10), marker={sig_n['marker']}(仅标记), rule={sig_n['rule']}(decisions.md 已定标准, 过目), same={sig_n['same']}(现译≈真人)\n\n")
        f.write("## 按类别\n\n")
        for c, n in cat_count.most_common():
            f.write(f"- {c}: {n}\n")
        f.write("\n## 按标记(前 30)\n\n```\n")
        f.write("\n".join(pat_lines[:30]))
        f.write("\n```\n")

    print(f"扫描 {n_jp} 行, 真人参考 {n_hu} 行")
    print(f"候选 {len(rows)} 行: hot={sig_n['hot']} diverge={sig_n['diverge']} marker={sig_n['marker']} rule={sig_n['rule']} same={sig_n['same']}")
    for c, n in cat_count.most_common():
        print(f"  {c}: {n}")
    print(f"-> {OUT_DIR}/summary.md")

    if sids:
        for r in rows[:STDOUT_LIMIT]:
            print(f"[{r['signal']}] {r['cats']} {r['key']} d={r['d']}")
            print(f"  JP: {r['jp'][:60]}")
            print(f"  MT: {r['mt'][:60]}")
            if r["hu"]:
                print(f"  HU: {r['hu'][:60]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
