from pathlib import Path
from common import EVIDENCE_ROOT

exec(
    Path(__file__).with_name("uc_golden.py").read_text().split("# ---- Python port")[0]
)
alphas = [0, 1, 2, 3, 7, 63, 64, 100, 127, 128, 129, 200, 254, 255]
colors = [
    ((50, 60, 70), (200, 100, 50)),
    ((0, 0, 0), (255, 255, 255)),
    ((255, 255, 255), (0, 0, 0)),
    ((10, 10, 10), (11, 11, 11)),
    ((123, 45, 200), (9, 250, 100)),
]
DS = [
    (256, 256),
    (256, 128),
    (128, 256),
    (128, 128),
    (200, 100),
    (100, 200),
    (256, 200),
    (256, 64),
    (256, 1),
]
n = 0
with (EVIDENCE_ROOT / "merge_golden_full.tsv").open("w") as f:
    f.write("kernel\tpath\tdst_rgba\tsrc_rgba\tD\tS\tofficial_rgba\n")
    for dc, sc in colors:
        for ad in alphas:
            for as_ in alphas:
                d = (*dc, ad)
                s = (*sc, as_)
                f.write(
                    f"0x4025e4\tMERGE\t{d}\t{s}\t256\t256\t{tuple(run(0x4025e4,d,s))}\n"
                )
                for D, S in DS:
                    f.write(
                        f"0x402444\tMERGE2\t{d}\t{s}\t{D}\t{S}\t{tuple(run(0x402444,d,s,args=(D,)))}\n"
                    )
                    f.write(
                        f"0x402340\tMERGE2-dual\t{d}\t{s}\t{D}\t{S}\t{tuple(run(0x402340,d,s,args=(D,S)))}\n"
                    )
                for S in (200, 128, 64, 1):
                    f.write(
                        f"0x402514\tMERGE-alpha\t{d}\t{s}\t256\t{S}\t{tuple(run(0x402514,d,s,args=(S,)))}\n"
                    )
print("rows written")
