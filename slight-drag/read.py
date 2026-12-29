"""read.py [fov=<deg>] <picture ...>: how far (studs) each particle of slight.luau is from where the row's first one, of Drag 0, is in its cell; `law`: by the law in double precision"""
import sys, math, colorsys, numpy as np
from PIL import Image
DRAGS = [0, 1e-6, 1e-5, 1.5e-5, 3e-5, 1e-4, 3e-4, 1e-3, 3e-3, 1e-2, 3e-2, -1e-3]
ROWS = [(100, 2), (20, 4), (20, 8), (400, 1), (100, 4), (100, 2)]
def law(a, t, d):
    k = d * math.log(2)
    if k == 0: return 0.0
    g = -math.expm1(-k * t) / k; way = g * k / 60 / -math.expm1(-k / 60)
    return a * t / 2 * way - a * (t - g) / k
def read(path, fov):
    im = np.asarray(Image.open(path).convert("RGB")).astype(int); H, W, _ = im.shape; s = H / 2 / math.tan(math.radians(fov / 2)) / 130; out = []
    for r in range(6):
        y = H / 2 - (20 - r * 8) * s; h = max(2, int(0.35 * s)); band = im[int(y) - h:int(y) + h + 1]; row = []
        for c in range(12):
            want = np.array(colorsys.hsv_to_rgb(c / 12, 1, 1)); x = band.max(2); ok = (x > 180) & (np.abs(band / np.maximum(x, 1)[..., None] - want).max(2) < 0.12)
            xs = np.nonzero(ok)[1]; row.append((xs.mean() + 0.5 - W / 2) / s - (c - 5.5) * 8 if len(xs) > 3 else None)
        out.append([None if v is None or row[0] is None else v - row[0] for v in row])
    return out
if __name__ == "__main__":
    args = sys.argv[1:]; fov = 21.5
    if args[0].startswith("fov="): fov = float(args.pop(0)[4:])
    got = [read(p, fov) for p in args]
    print("row  Drag     law    ", *(p[-18:].rjust(18) for p in args))
    for r, (a, t) in enumerate(ROWS):
        for c, d in enumerate(DRAGS):
            print(f"{r + 1}  {d:<8} {law(a, t, d):8.3f}", *("gone".rjust(18) if g[r][c] is None else f"{g[r][c]:18.3f}" for g in got))
