#!/usr/bin/env python3
"""merge_progress: 记录场景审校进度。

用法: python3 switch/tools/translate/merge_progress.py <sid> <mt|hu|mix> [note...]
"""

import sys

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import merge_lib as lib


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        return 1
    sid = int(sys.argv[1])
    verdict = sys.argv[2]
    note = " ".join(sys.argv[3:])
    n = len(lib.load_decisions(sid))
    lib.record_progress(sid, verdict, n, note)
    total = len(lib.done_sids())
    print(f"s{sid}: {verdict} decisions={n} | done {total}/453")
    return 0


if __name__ == "__main__":
    sys.exit(main())
