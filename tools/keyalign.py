#!/usr/bin/env python3
"""Cross-key alignment check for patch/translate/text.jsonl.

Cold reading catches many cross-key slips by eye, but a translation pasted
into the neighbouring key can still read plausibly.  This tool scores every
Chinese line against its own Japanese source and against the sources of its
immediate neighbours.  A line that fits a neighbour much better than its own
source is reported as a candidate.

Scoring is a character-alignment model trained on the corpus itself: Japanese
kanji and Chinese characters are associated by co-occurrence across all 37k
aligned pairs, weighted by inverse document frequency.  This survives free
translation (unlike raw string similarity) and learns simplifications such as
恵→惠, 輔→辅, 葉→叶.

Checks
  1. swap             two adjacent lines look exchanged
  2. neighbour-shift  one line looks pasted from the previous/next key
  3. duplicate        adjacent translations are identical while sources differ
  4. speaker          line prefix disagrees with the corpus-wide speaker map

It never edits translations.  Report: target/review/keyalign/report.txt.
Use --selftest to measure recall on synthetic swaps and pastes.
"""

from __future__ import annotations

import argparse
import collections
import copy
import json
import math
import random
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TEXT_PATH = ROOT / "patch/translate/text.jsonl"
SEG_DIR = ROOT / "target/review/segments"
OUT_DIR = ROOT / "target/review/keyalign"

CJK = re.compile(r"[\u4e00-\u9fff]")
JP_SPEAKER = re.compile(r"^([^\s「」]{1,10})「")
ZH_SPEAKER = re.compile(r"^([^：]{1,6})：")
ELLIPSIS = re.compile(r"…+|\.{3,}")
NON_WORD = re.compile(r"[^\u4e00-\u9fffA-Za-z0-9]+")

MIN_CJK = 4  # below this a line carries too little signal


def ideographs(text: str) -> list[str]:
    return CJK.findall(text)


def strip_speaker_jp(text: str) -> str:
    m = JP_SPEAKER.match(text)
    return text[m.end():] if m else text


def strip_speaker_zh(text: str) -> str:
    m = ZH_SPEAKER.match(text)
    return text[m.end():] if m else text


def speaker_of(text: str, pattern: re.Pattern) -> str | None:
    m = pattern.match(text)
    return m.group(1) if m else None


def normalized_zh(text: str) -> str:
    body = strip_speaker_zh(text)
    return re.sub(r"[ \t]+", "", ELLIPSIS.sub("…", body))


def normalized_jp(text: str) -> str:
    body = strip_speaker_jp(text)
    return NON_WORD.sub("", ELLIPSIS.sub("…", body))


def jp_skeleton(text: str) -> str:
    """Keep kana and kanji so an echoed phrase is still distinguishable."""
    body = strip_speaker_jp(text)
    return re.sub(r"[^\u3040-\u30ff\u4e00-\u9fff]+", "", body)


def load_rows() -> list[dict]:
    jp: dict[str, str] = {}
    order: list[str] = []
    for path in sorted(SEG_DIR.glob("seg*.tsv")):
        if path.name == "manifest.tsv":
            continue
        for raw in path.read_text(encoding="utf-8").splitlines():
            parts = raw.split("\t")
            if len(parts) < 3:
                continue
            key = parts[1]
            if key not in jp:
                order.append(key)
            jp[key] = parts[2]

    zh: dict[str, str] = {}
    for raw in TEXT_PATH.read_text(encoding="utf-8").splitlines():
        item = json.loads(raw)
        zh[item["key"]] = item["translation"]

    rows = []
    for key in order:
        if key not in zh:
            continue
        rows.append({"key": key, "jp": jp[key], "zh": zh[key]})
    return rows


class AlignmentModel:
    """P(zh char | jp kanji) learned from the aligned corpus."""

    def __init__(self, rows: list[dict]) -> None:
        self.co: dict[str, collections.Counter] = collections.defaultdict(collections.Counter)
        self.total: collections.Counter = collections.Counter()
        self.df: collections.Counter = collections.Counter()
        for r in rows:
            j = ideographs(strip_speaker_jp(r["jp"]))
            z = set(ideographs(strip_speaker_zh(r["zh"])))
            if not j or not z:
                continue
            weight = 1.0 / len(j)
            for jc in j:
                for zc in z:
                    self.co[jc][zc] += weight
                self.total[jc] += weight
            for jc in set(j):
                self.df[jc] += 1
        n = max(len(rows), 1)
        self.idf = {jc: math.log((n + 1) / (c + 1)) + 1.0
                    for jc, c in self.df.items()}

    def score(self, jp_chars: list[str], zh_chars: list[str]) -> float:
        z = set(zh_chars)
        if not z or not jp_chars:
            return 0.0
        num = den = 0.0
        for jc in jp_chars:
            ctr = self.co.get(jc)
            if not ctr:
                continue
            w = self.idf.get(jc, 1.0)
            num += w * max((ctr[zc] / self.total[jc] for zc in z), default=0.0)
            den += w
        return num / den if den else 0.0


def prepare(rows: list[dict]) -> AlignmentModel:
    for r in rows:
        r["jp_chars"] = ideographs(strip_speaker_jp(r["jp"]))
        r["zh_chars"] = ideographs(strip_speaker_zh(r["zh"]))
    return AlignmentModel(rows)


def neighbour_best(model: AlignmentModel, rows: list[dict], i: int,
                   zh: list[str], window: int):
    best = None
    for delta in range(-window, window + 1):
        if delta == 0:
            continue
        j = i + delta
        if not (0 <= j < len(rows)):
            continue
        other = rows[j]
        if len(other["jp_chars"]) < MIN_CJK:
            continue
        s = model.score(other["jp_chars"], zh)
        if best is None or s > best[0]:
            side = "上" if delta < 0 else "下"
            label = f"{side}{abs(delta)}条"
            best = (s, label, other)
    return best


def shift_report(model: AlignmentModel, rows: list[dict],
                 own_cap: float, min_gain: float, window: int = 1) -> list[dict]:
    findings = []
    for i, r in enumerate(rows):
        if len(r["jp_chars"]) < MIN_CJK or len(r["zh_chars"]) < MIN_CJK:
            continue
        own = model.score(r["jp_chars"], r["zh_chars"])
        if own > own_cap:
            continue
        best = neighbour_best(model, rows, i, r["zh_chars"], window)
        if not best:
            continue
        nb_sim, label, other = best
        gain = nb_sim - own
        if gain >= min_gain:
            findings.append({
                "kind": "neighbour-shift",
                "key": r["key"],
                "detail": (f"更像{label} {other['key']} 的原文"
                           f"（邻居 {nb_sim:.2f} / 本条 {own:.2f}，差 {gain:+.2f}）"),
                "jp": r["jp"],
                "zh": r["zh"],
                "other_jp": other["jp"],
            })
    return findings


def swap_report(model: AlignmentModel, rows: list[dict], margin: float) -> list[dict]:
    findings = []
    for i in range(len(rows) - 1):
        a, b = rows[i], rows[i + 1]
        if min(len(a["zh_chars"]), len(b["zh_chars"]),
               len(a["jp_chars"]), len(b["jp_chars"])) < MIN_CJK:
            continue
        own = (model.score(a["jp_chars"], a["zh_chars"])
               + model.score(b["jp_chars"], b["zh_chars"]))
        cross = (model.score(b["jp_chars"], a["zh_chars"])
                 + model.score(a["jp_chars"], b["zh_chars"]))
        if cross - own >= margin:
            findings.append({
                "kind": "swap",
                "key": a["key"],
                "detail": (f"疑似与下一条 {b['key']} 互换译文"
                           f"（顺 {own:.2f} / 交叉 {cross:.2f}，差 {cross - own:+.2f}）"),
                "jp": a["jp"],
                "zh": a["zh"],
                "other_jp": b["jp"],
                "other_zh": b["zh"],
            })
    return findings


def duplicate_report(rows: list[dict]) -> list[dict]:
    findings = []
    for i in range(len(rows) - 1):
        a, b = rows[i], rows[i + 1]
        if len(a["zh_chars"]) < 2:
            continue  # pure punctuation / moans
        if normalized_zh(a["zh"]) != normalized_zh(b["zh"]):
            continue
        if not normalized_zh(a["zh"]):
            continue
        # deliberately repeated lines: same source up to punctuation/ellipsis
        if normalized_jp(a["jp"]) == normalized_jp(b["jp"]):
            continue
        findings.append({
            "kind": "duplicate",
            "key": a["key"],
            "detail": f"与下一条 {b['key']} 译文实质相同，但原文不同",
            "jp": a["jp"],
            "zh": a["zh"],
            "other_jp": b["jp"],
        })
    return findings


def prefix_report(rows: list[dict]) -> list[dict]:
    """Catch a line that repeats the whole previous line, then continues."""
    findings = []
    for i in range(len(rows) - 1):
        a, b = rows[i], rows[i + 1]
        ca = NON_WORD.sub("", strip_speaker_zh(a["zh"]))
        cb = NON_WORD.sub("", strip_speaker_zh(b["zh"]))
        if len(ca) < 8 or not cb.startswith(ca):
            continue
        if jp_skeleton(a["jp"]) == jp_skeleton(b["jp"]):
            continue
        findings.append({
            "kind": "repeated-prefix",
            "key": a["key"],
            "detail": f"下一条 {b['key']} 以本条整句开头，疑似重复拼接",
            "jp": a["jp"],
            "zh": a["zh"],
            "other_jp": b["jp"],
            "other_zh": b["zh"],
        })
    return findings


def speaker_report(rows: list[dict]) -> list[dict]:
    counts: dict[str, collections.Counter] = collections.defaultdict(collections.Counter)
    totals: collections.Counter = collections.Counter()
    for r in rows:
        jm = JP_SPEAKER.match(r["jp"])
        zm = ZH_SPEAKER.match(r["zh"])
        if not jm or not zm:
            continue
        counts[jm.group(1)][zm.group(1)] += 1
        totals[jm.group(1)] += 1

    dominant = {}
    for spk, ctr in counts.items():
        if totals[spk] >= 20:
            dominant[spk] = ctr.most_common(1)[0][0]

    findings = []
    for r in rows:
        jm = JP_SPEAKER.match(r["jp"])
        zm = ZH_SPEAKER.match(r["zh"])
        if not jm or not zm:
            continue
        spk = jm.group(1)
        want = dominant.get(spk)
        got = zm.group(1)
        if want and got != want:
            findings.append({
                "kind": "speaker",
                "key": r["key"],
                "detail": f"JP 说话人「{spk}」通常译作「{want}」，此处为「{got}」",
                "jp": r["jp"],
                "zh": r["zh"],
            })

    # adjacent lines whose speaker labels are exchanged
    for i in range(len(rows) - 1):
        a, b = rows[i], rows[i + 1]
        ja = speaker_of(a["jp"], JP_SPEAKER)
        jb = speaker_of(b["jp"], JP_SPEAKER)
        za = speaker_of(a["zh"], ZH_SPEAKER)
        zb = speaker_of(b["zh"], ZH_SPEAKER)
        if not (ja and jb and za and zb) or ja == jb:
            continue
        want_a = dominant.get(ja)
        want_b = dominant.get(jb)
        if want_a and want_b and za == want_b and zb == want_a:
            findings.append({
                "kind": "speaker-swap",
                "key": a["key"],
                "detail": f"与下一条 {b['key']} 的说话人对调了（{ja}/{jb}）",
                "jp": a["jp"],
                "zh": a["zh"],
                "other_jp": b["jp"],
                "other_zh": b["zh"],
            })
    return findings


def selftest(rows: list[dict], model: AlignmentModel, n: int, seed: int) -> None:
    pairs = [i for i in range(len(rows) - 1)
             if min(len(rows[i]["zh_chars"]), len(rows[i + 1]["zh_chars"])) >= 6
             and min(len(rows[i]["jp_chars"]), len(rows[i + 1]["jp_chars"])) >= 4]
    rng = random.Random(seed)
    sample = rng.sample(pairs, min(n, len(pairs)))

    swapped = copy.deepcopy(rows)
    for i in sample:
        a, b = swapped[i], swapped[i + 1]
        a["zh"], b["zh"] = b["zh"], a["zh"]
        a["zh_chars"] = ideographs(strip_speaker_zh(a["zh"]))
        b["zh_chars"] = ideographs(strip_speaker_zh(b["zh"]))
    swap_keys = {swapped[i]["key"] for i in sample}
    swap_found = {f["key"] for f in swap_report(model, swapped, 0.08)}
    swap_hit = len(swap_keys & swap_found)

    pasted = copy.deepcopy(rows)
    paste_keys = set()
    for i in sample:
        dst, src = pasted[i], pasted[i + 1]
        dst["zh"] = src["zh"]
        dst["zh_chars"] = ideographs(strip_speaker_zh(dst["zh"]))
        paste_keys.add(dst["key"])
    paste_found = {f["key"] for f in shift_report(model, pasted, 0.35, 0.08, 1)}
    paste_found |= {f["key"] for f in duplicate_report(pasted)}
    paste_hit = len(paste_keys & paste_found)

    print(f"selftest n={len(sample)} seed={seed}")
    print(f"  adjacent swap recall   : {swap_hit}/{len(sample)}")
    print(f"  neighbour paste recall : {paste_hit}/{len(sample)}")


def main() -> int:
    if not SEG_DIR.exists() or not any(SEG_DIR.glob("seg*.tsv")):
        print(f"missing Japanese segments: {SEG_DIR}", file=sys.stderr)
        print("run the segment extraction first (target/review/segments/*.tsv)", file=sys.stderr)
        return 1

    ap = argparse.ArgumentParser()
    ap.add_argument("--top", type=int, default=40, help="how many findings to print")
    ap.add_argument("--own-cap", type=float, default=0.35)
    ap.add_argument("--min-gain", type=float, default=0.08)
    ap.add_argument("--swap-margin", type=float, default=0.08)
    ap.add_argument("--window", type=int, default=2,
                    help="compare this many neighbouring keys on each side")
    ap.add_argument("--selftest", type=int, metavar="N", default=0,
                    help="inject N synthetic errors and report recall")
    ap.add_argument("--seed", type=int, default=20261210)
    args = ap.parse_args()

    rows = load_rows()
    model = prepare(rows)

    if args.selftest:
        selftest(rows, model, args.selftest, args.seed)
        return 0

    findings = []
    findings += swap_report(model, rows, args.swap_margin)
    findings += shift_report(model, rows, args.own_cap, args.min_gain, args.window)
    findings += duplicate_report(rows)
    findings += prefix_report(rows)
    findings += speaker_report(rows)

    by_kind = collections.Counter(f["kind"] for f in findings)
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    report = OUT_DIR / "report.txt"
    lines = ["cross-key alignment report", f"lines={len(rows)}", ""]
    lines.append("counts: " + ", ".join(f"{k}={v}" for k, v in sorted(by_kind.items())))
    lines.append("")
    for kind in ("speaker-swap", "swap", "neighbour-shift", "duplicate",
                 "repeated-prefix", "speaker"):
        group = [f for f in findings if f["kind"] == kind]
        if not group:
            continue
        lines.append(f"=== {kind} ({len(group)}) ===")
        for f in group:
            lines.append(f"{f['key']}\t{f['detail']}")
            lines.append(f"  JP: {f['jp']}")
            lines.append(f"  ZH: {f['zh']}")
            if "other_jp" in f:
                lines.append(f"  neighbour JP: {f['other_jp']}")
            if "other_zh" in f:
                lines.append(f"  neighbour ZH: {f['other_zh']}")
        lines.append("")
    report.write_text("\n".join(lines) + "\n", encoding="utf-8")

    print(f"lines={len(rows)}  findings={len(findings)}  "
          + "  ".join(f"{k}={v}" for k, v in sorted(by_kind.items())))
    print(f"report: {report.relative_to(ROOT)}")
    for f in findings[: args.top]:
        print(f"[{f['kind']}] {f['key']}: {f['detail']}")
        print(f"    JP {f['jp'][:80]}")
        print(f"    ZH {f['zh'][:80]}")
        if "other_jp" in f:
            print(f"    NB {f['other_jp'][:80]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
