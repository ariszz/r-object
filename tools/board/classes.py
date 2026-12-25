"""Where a build's frames differ from the recorded ones, by cause (README.md "Classes of difference").

    python tools/board/classes.py --r-object <r-object.exe> --run <name> [--sample tools/board/classes-sample.json]
        [--parallel 2] [--top 5]

Each scene of the sample is drawn four times with the build: as the board draws it, with the sun's shadow lifted (the
build's own shaders from `r-object shaders`, sun_shade letting all of the sun through, by R_OBJECT_SHADER_DIR), without
ambient occlusion (R_OBJECT_TUNE_AO strength 0) and with part ids (--ids).
GlobalShadows stays as the scene sets it, so what else it switches (the light grid's sky occlusion) stays in every drawing.
Every pixel past the board's floor (the rule in board.py, unchanged) then takes the first class that holds for it:

    sun shadow   the frame changes by more than 1 level with the sun's shadow lifted, not without AO
    AO           the frame changes by more than 1 level without AO
    open floor   a pixel of the part named Floor (or Baseplate) that neither changes
    sky          no part at the pixel
    part edges   off the floor, within one pixel of where the part in front changes (silhouettes against the sky
                 too, coverage)
    part faces   the rest: the surfaces of parts, lit and shaded

The oracle then puts the recorded take 1's own pixels into the frame for one class, or for every class but one, and judges
the frame again: how many scenes a class alone would flip, and how many it alone keeps from matching once the rest is right.
Every verdict is board.py's score_case (judge(): a frame put right is written under a scratch run and scored there); this
file only counts pixels and sorts them into classes. A scene the board does not score as matching or differing is left out. A scene whose recorded takes
differ from each other on STEADY_SHARE of their pixels or more (textures placed anew each session, glare, stars) is counted
apart: its pixels cannot be closed one by one, so the table gives them their own rows and the scenes with the most of a class
are ranked among the steady ones only. Prints the tables and writes BOARD_RUNS/<run>.classes.json. A tool for seeing which
cause a change moves, not a test.
"""
import argparse
import json
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import board  # noqa: E402

CLASSES = ("sun shadow", "AO", "open floor", "sky", "part edges", "part faces")
FLOOR_NAMES = ("Floor", "Baseplate")
# A scene whose recorded takes differ by more than 1 level on this share of their pixels or more is not steady: its pixels past
# the floor are counted apart from the fixable ones (the board's own rule and count are unchanged).
STEADY_SHARE = 0.02
VARIANTS = {
	"noshadow": ([], None),  # (its R_OBJECT_SHADER_DIR is set by sunless_shaders)
	"noao": ([], {"R_OBJECT_TUNE_AO": "strength=0"}),
	"ids": (["--ids"], None),
}
SUN_SHADE = "fn sun_shade(position: vec3<f32>, normal: vec3<f32>) -> f32 {\n"


def sunless_shaders(folder, r_object):
	"""A shader folder for R_OBJECT_SHADER_DIR in which sun_shade lets all of the sun through: the build's own shaders (`r-object
	shaders`, which a build checks its folder against) with shadow.wgsl edited. One folder per build, kept and reused. The
	drawing the sun-shadow class is read against."""
	import hashlib
	import subprocess
	exe = Path(r_object).resolve()
	stat = exe.stat()
	shaders = folder / f"shaders-{hashlib.sha1(f'{exe}|{stat.st_size}|{stat.st_mtime_ns}'.encode()).hexdigest()[:12]}"
	wgsl = shaders / "shadow.wgsl"
	if not wgsl.exists():
		made = subprocess.run([str(exe), "shaders", str(shaders)], capture_output=True, text=True)
		if made.returncode != 0 or not wgsl.exists():
			raise SystemExit(f"classes: `{exe} shaders {shaders}` failed ({made.returncode}): {made.stderr.strip()}")
	text = wgsl.read_bytes().decode("utf-8").replace("\r\n", "\n")
	if "fn sun_shade_as_drawn(" not in text:
		if text.count(SUN_SHADE) != 1:
			raise SystemExit(f"classes: {wgsl} has no single `{SUN_SHADE.strip()}` to lift the sun's shadow in")
		text = text.replace(SUN_SHADE, SUN_SHADE + "\treturn 1.0;\n}\n\nfn sun_shade_as_drawn(position: vec3<f32>, normal: vec3<f32>) -> f32 {\n")
		wgsl.write_bytes(text.encode("utf-8"))
	return shaders


MATCHING = ("matches",)


def past_mask(frames, r):
	"""The pixels of frame `r` past the board's floor against the takes `frames` (board.py's per-pixel test): what the classes
	count. Whether a frame matches is board.score_case's alone (judge)."""
	import numpy as np
	h, w, _ = frames[0].shape
	spread = np.zeros((h, w), dtype=np.int16)
	for i in range(len(frames)):
		for j in range(i + 1, len(frames)):
			spread = np.maximum(spread, np.abs(frames[i] - frames[j]).max(axis=2))
	floor = np.maximum(board.grow_max(spread, board.FLOOR_REACH), 1)
	return np.min(np.stack([np.abs(r - f).max(axis=2) for f in frames]), axis=0) > floor


def judge(c, frame, run):
	"""board.score_case's verdict on `frame` for case `c`: the frame written as the case's picture under `run` and scored there."""
	import numpy as np
	from PIL import Image
	png = run / c["group"] / f"{c['key']}.png"
	png.parent.mkdir(parents=True, exist_ok=True)
	Image.fromarray(np.clip(frame, 0, 255).astype(np.uint8)).save(png, compress_level=1)
	return board.score_case(c, run)["status"]


def classify(r, noshadow, noao, part_ids, floor_ids):
	"""Each pixel's class (an index into CLASSES) from the frame, its two variants and the part in front at each pixel."""
	import numpy as np
	shadow = np.abs(r - noshadow).max(axis=2) > 1
	ao = np.abs(r - noao).max(axis=2) > 1
	floor = np.isin(part_ids, list(floor_ids))
	edge = np.zeros(part_ids.shape, dtype=bool)
	for axis in (0, 1):
		change = np.diff(part_ids, axis=axis) != 0
		lead = [slice(None), slice(None)]
		lead[axis] = slice(None, -1)
		trail = [slice(None), slice(None)]
		trail[axis] = slice(1, None)
		edge[tuple(lead)] |= change
		edge[tuple(trail)] |= change
	out = np.full(part_ids.shape, 5, dtype=np.int8)
	out[part_ids == 0] = 3
	out[edge & ~floor] = 4
	out[floor] = 2
	out[ao] = 1
	out[shadow & ~ao] = 0
	return out


def oracle(c, frames, r, cls, past, scratch):
	"""Scenes flipped, by board.score_case: for each class, with only that class's pixels put right (`alone`), and with every
	class but it put right (`blocks`: True when the scene still does not match, so that class alone keeps it from matching).
	`scratch`: a run folder for the frames put right."""
	alone, blocks = {}, {}
	for i, name in enumerate(CLASSES):
		mine = past & (cls == i)
		if not mine.any():
			alone[name], blocks[name] = False, False
			continue
		fixed = r.copy()
		fixed[mine] = frames[0][mine]
		alone[name] = judge(c, fixed, scratch) in MATCHING
		rest = past & (cls != i)
		fixed = r.copy()
		fixed[rest] = frames[0][rest]
		blocks[name] = judge(c, fixed, scratch) not in MATCHING
	return alone, blocks


def load_ids(c, view_dir):
	"""The part in front at each pixel (0: none) and the ids of the floor parts, from an --ids render's folder, cut to the
	case's frame as its picture is."""
	import numpy as np
	from PIL import Image
	ids_png = next(view_dir.glob("*.ids.png"))
	parts = json.loads((view_dir / "parts.json").read_text(encoding="utf-8"))
	rgb = np.asarray(Image.open(ids_png).convert("RGB"), dtype=np.int64)
	ids = rgb[..., 0] + 256 * rgb[..., 1] + 65536 * rgb[..., 2]
	size = board.recorded_view(c) or tuple(c["size"])
	x, y = (size[0] - c["size"][0]) // 2, (size[1] - c["size"][1]) // 2
	ids = ids[y:y + c["size"][1], x:x + c["size"][0]]
	return ids, {i + 1 for i, part in enumerate(parts) if part["path"].split(".")[-1] in FLOOR_NAMES}


def main():
	import numpy as np
	p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
	p.add_argument("--r-object", required=True)
	p.add_argument("--run", required=True)
	p.add_argument("--sample", default=str(Path(__file__).resolve().parent / "classes-sample.json"))
	p.add_argument("--parallel", type=int, default=2)
	p.add_argument("--top", type=int, default=5)
	a = p.parse_args()

	wanted = json.loads(Path(a.sample).read_text(encoding="utf-8"))["scenes"]
	by_name = {f"{c['group']}/{c['name']}": c for c in board.all_cases()}
	missing = [name for name in wanted if name not in by_name]
	cases = [by_name[name] for name in wanted if name in by_name]
	runs = {"": board.run_dir(a.run), **{v: board.run_dir(f"{a.run}+{v}") for v in VARIANTS}}
	scratch = board.run_dir(f"{a.run}+oracle")
	VARIANTS["noshadow"] = ([], {"R_OBJECT_SHADER_DIR": str(sunless_shaders(runs["noshadow"], a.r_object))})

	def draw(job):
		c, variant = job
		extra, env = VARIANTS.get(variant, ([], None))
		runs[variant].mkdir(parents=True, exist_ok=True)
		# (load_ids reads the part ids from the folder r-object draws into)
		folder = runs[variant] / c["group"] if variant == "ids" else None
		return c, variant, board.render_case(c, a.r_object, runs[variant], extra, env, folder)[1]

	jobs = [(c, v) for c in cases for v in runs]
	with ThreadPoolExecutor(max_workers=a.parallel) as pool:
		failed = {(c["key"], v): err for c, v, err in pool.map(draw, jobs) if err}

	rows = []
	for c in cases:
		row = {"scene": f"{c['group']}/{c['name']}", "key": c["key"]}
		rows.append(row)
		errs = [f"{v or 'frame'}: {e}" for (k, v), e in failed.items() if k == c["key"]]
		takes = board.takes(c)
		if errs or len(takes) < 2:
			row["status"] = "not judged: " + ("; ".join(errs) if errs else "fewer than two takes")
			continue
		frames = [board.load_frame(c, t) for t in takes]
		png = lambda v: runs[v] / c["group"] / f"{c['key']}.png"  # noqa: E731
		r, noshadow, noao = (board.load_frame(c, png(v)) for v in ("", "noshadow", "noao"))
		ids, floor_ids = load_ids(c, runs["ids"] / c["group"] / c["key"])
		row["status"] = status = board.score_case(c, runs[""])["status"]
		if status in board.UNSCORED:
			continue
		past = past_mask(frames, r)
		apart = np.zeros(past.shape, dtype=bool)
		for i in range(len(frames)):
			for j in range(i + 1, len(frames)):
				apart |= np.abs(frames[i] - frames[j]).max(axis=2) > 1
		row["takes_apart"] = round(float(apart.mean()), 4)
		cls = classify(r, noshadow, noao, ids, floor_ids)
		row.update(past=int(past.sum()), classes={name: int((past & (cls == i)).sum()) for i, name in enumerate(CLASSES)})
		if status not in MATCHING:
			row["alone"], row["blocks"] = oracle(c, frames, r, cls, past, scratch)

	judged = [row for row in rows if "past" in row and "classes" in row]
	steady = [row for row in judged if row["takes_apart"] < STEADY_SHARE]
	unsteady = [row for row in judged if row["takes_apart"] >= STEADY_SHARE]
	print(f"{a.run}: {len(cases)} scenes ({len(missing)} of the sample not on the board), {len(judged)} judged: "
		f"{sum(r['status'] in MATCHING for r in judged)} match, {sum(r['status'] not in MATCHING for r in judged)} differ "
		f"(board.score_case), {len(rows) - len(judged)} not scored; {len(unsteady)} with takes {STEADY_SHARE:.0%} or more apart")

	def table(part, title):
		differ = [row for row in part if "alone" in row]
		total = sum(row["past"] for row in part)
		print(f"{title}: {len(part)} scenes, {len(differ)} differ, {total} px past the floor")
		print(f"  {'class':12s} {'pixels':>9s} {'share':>6s}  {'flips alone':>11s}  {'blocks alone':>12s}")
		for name in CLASSES:
			n = sum(row["classes"][name] for row in part)
			print(f"  {name:12s} {n:9d} {n / max(total, 1) * 100:5.1f}%  {sum(r['alone'][name] for r in differ):11d}  {sum(r['blocks'][name] for r in differ):12d}")

	table(steady, f"fixable (takes under {STEADY_SHARE:.0%} apart)")
	table(unsteady, f"apart (takes {STEADY_SHARE:.0%} or more apart: their pixels wait for the board's undecided handling)")
	for name in CLASSES:
		top = sorted(steady, key=lambda row: -row["classes"][name])[:a.top]
		print(f"most {name} (fixable): " + ", ".join(f"{row['scene']} {row['classes'][name]}" for row in top if row["classes"][name]))
	print("takes apart: " + ", ".join(f"{row['scene']} {row['takes_apart']:.1%}" for row in sorted(unsteady, key=lambda r: -r["takes_apart"])))
	for row in rows:
		if row.get("status", "").startswith("not judged"):
			print(f"{row['scene']}: {row['status']}")
	out = board.RUNS / f"{a.run}.classes.json"
	out.write_text(json.dumps({"run": a.run, "classes": CLASSES, "scenes": rows}, indent=1), encoding="utf-8")
	print(f"per scene: {out}")


if __name__ == "__main__":
	main()
