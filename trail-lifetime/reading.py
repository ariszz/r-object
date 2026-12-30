"""reading.py: how much of its life each of 15 Trails of `death` has behind it in the takes at 1.2271 and 8.1770 s, at the segments after
steps 4, 18, 24, 34 and 38, and how far that is from the rule. A Trail there fades from Transparency 0 to 1 over its life before a flat
wall, so its grey tells the life used. The scale from grey to life comes from the three Trails of an unchanged Lifetime (6, 9 and 20 s)
in the other seven takes, at the moments their labels give, and from the wall's own grey where a Trail is gone."""
import numpy as np
from PIL import Image

TABLE = ["1.2271", "8.1770"]
TAKES = ["1.2113", "1.2291", "2.4411", "3.6361", "4.8477", "8.1055", "8.1867"] + TABLE
STEPS = [4, 18, 24, 34, 38]
STUD = 1242 / 2 / np.tan(np.radians(21.5 / 2)) / 130  # pixels a stud, in 2734 x 1242
pictures = {t: np.asarray(Image.open(f"death-{t}-studio.png").convert("L")).astype(float) for t in TAKES}


def grey(take, cell, step):  # halfway between the points of `step` and the next one
    row, column = map(int, cell.split("."))
    x, y = 1367 + ((column - 6.5) * 8 + (step + 0.5) / 8 - 2.5) * STUD, 621 - (3.5 - row) * 8 * STUD
    return round(pictures[take][int(y) - 8 : int(y) + 9, int(x)].mean(), 1)


def made(step):  # when a step was taken: step 1 at 0, each a 60th after the last
    return (step - 1) / 60


scale = {}
for take in TAKES:
    if take not in TABLE:
        for cell, lifetime in (("1.1", 6), ("1.2", 9), ("1.3", 20)):
            for step in range(4, 39):
                if float(take) - made(step) < lifetime:
                    scale.setdefault(grey(take, cell, step), []).append((float(take) - (made(step) + made(step + 1)) / 2) / lifetime)
print("one grey stands for up to %.4f of a life" % max(max(x) - min(x) for x in scale.values()))
scale[grey("8.1770", "1.1", 20)] = [1.0]
greys = sorted(scale)
lives = [np.mean(scale[g]) for g in greys]


def rule(first, changes, time, step):  # a point's time left: a frame less in each frame, and at most the Lifetime of that moment
    lifetime = first
    for k in range(1, step + 1):
        lifetime = changes.get(k, lifetime)
    left = lifetime
    for k in range(step + 1, 41):
        lifetime = changes.get(k, lifetime)
        left = min(left - 1 / 60, lifetime)
    return 1 - (left - (time - made(40))) / lifetime


CELLS = {"1.1": (6, {}), "1.2": (9, {}), "1.3": (20, {}), "1.4": (6, {20: 20}), "1.5": (6, {20: 9}), "1.6": (9, {20: 6}), "1.7": (20, {20: 6}),
    "1.8": (20, {20: 6, 21: 20}), "1.9": (20, {20: 6, 30: 20}), "1.12": (6, {40: 20}), "4.7": (9, {10: 6, 30: 9}), "4.8": (6, {10: 9, 20: 20}),
    "4.9": (20, {10: 9, 20: 6, 30: 20}), "4.10": (6, {20: 20, 21: 6}), "4.12": (6, {2: 20})}
furthest = 0
for cell, (first, changes) in CELLS.items():
    out = []
    for take in TABLE:
        seen = [float(np.interp(grey(take, cell, step), greys, lives)) for step in STEPS]
        ages = [(rule(first, changes, float(take), step), rule(first, changes, float(take), step + 1)) for step in STEPS]
        # a segment is there as long as both its points are
        furthest = max([furthest] + [abs(s - (1 if a >= 1 else min(1, (a + b) / 2))) for s, (a, b) in zip(seen, ages)])
        out.append(" ".join("%.4f" % s for s in seen))
    print(cell.ljust(5), str(first).rjust(2), str(changes).ljust(27), " | ".join(out))
print("furthest from the rule: %.4f" % furthest)
