"""Studio's built-in bloom and BloomEffect from the bloom-* calibration experiments (notes/render.md
"Bloom").

Every source is a flat square, line or beam ribbon facing a camera that looks straight at its
plane, over a black, unlit backdrop. `phase` takes the source off each picture: the exposed radiance x
of r-object's render without the bloom, each sample clamped as Studio clamps it. Run its experiment with
`R_OBJECT_CALIBRATE_SOURCE=1` for each run's `linear2.png` and `linear16.png`.

    python tools/analysis/bloom_fit.py threshold   # halo onset per material (bloom-threshold)
    python tools/analysis/bloom_fit.py scales      # Neon / SmoothPlastic / beam brightness at EV -2, -1
    python tools/analysis/bloom_fit.py phase       # line halos by width and grid phase (bloom-phase)
    python tools/analysis/bloom_fit.py halos <experiment> ...  # halo pixels within 2 / 8 of 255
    python tools/analysis/bloom_fit.py fov         # halos through 20, 40 and 70 degree views
"""

import json
import os
import sys

import numpy as np
from PIL import Image

from tone import radiance

ROOT = "out/calibrate"


def image(path):
	return np.asarray(Image.open(path).convert("RGB")).astype(float)


def source_x(directory):
	"""r-object's exposed radiance without the bloom (R_OBJECT_CALIBRATE_SOURCE=1): √(x / 2) where x is under 2,
	√(x / 16) above."""
	low = (image(os.path.join(directory, "linear2.png")) / 255.0) ** 2 * 2
	high = (image(os.path.join(directory, "linear16.png")) / 255.0) ** 2 * 16
	return np.where(low < 1.9, low, high).astype(np.float32)


class Run:
	def __init__(self, experiment, label):
		self.experiment = experiment
		self.dir = os.path.join(ROOT, experiment, label)
		meta = next(r for r in json.load(open(os.path.join(ROOT, experiment, "samples.json"))) if r["label"] == label)
		self.samples = {s["probe"]: s for s in meta["samples"]}
		c = meta["camera"]
		self.eye = np.array(c[:3])
		R = np.array(c[3:]).reshape(3, 3)
		self.right, self.up, self.look = R[:, 0], R[:, 1], -R[:, 2]
		self.fov = meta["fov"]
		self.ev = meta["environment"]["exposureCompensation"]
		self.studio = self.image("studio.png")
		self.r_object = self.image("r-object.png")
		self.H, self.W = self.studio.shape[:2]

	def image(self, name):
		return image(os.path.join(self.dir, name))

	def project(self, p):
		d = np.asarray(p, float) - self.eye
		t = np.tan(np.radians(self.fov) / 2)
		z = d @ self.look
		return np.array([((d @ self.right) / (z * t * self.W / self.H) * 0.5 + 0.5) * self.W, (0.5 - (d @ self.up) / (z * t) * 0.5) * self.H])

	def depth(self, name):
		inputs = self.samples[name]["inputs"]
		if inputs.get("kind") == "beam":
			return 0.0
		return inputs.get("depth", 0.02 if self.experiment == "bloom-lines" else 0.2)

	def rect(self, name):
		"""The source's pixel rectangle (x0, x1, y0, y1): its front face and, for tiles, the back
		face's outline too (their sides show off-axis)."""
		inputs = self.samples[name]["inputs"]
		c = np.array(inputs["center"])
		w, h = inputs["size"]
		depth = self.depth(name)
		points = [self.project(c + np.array([sx * w / 2, sy * h / 2, dz])) for sx in (-1, 1) for sy in (-1, 1) for dz in (0.0, depth)]
		xs = [p[0] for p in points]
		ys = [p[1] for p in points]
		return min(xs), max(xs), min(ys), max(ys)

	def x(self, image="studio"):
		return radiance(self.studio if image == "studio" else self.r_object)


def edge_band(run, name, near, far, image="studio"):
	"""Mean x (per channel) in the bands `near`..`far` px outside the middle half of each edge."""
	x0, x1, y0, y1 = run.rect(name)
	img = run.x(image)
	cx0, cx1 = int(x0 + (x1 - x0) * 0.25), int(x1 - (x1 - x0) * 0.25) + 1
	cy0, cy1 = int(y0 + (y1 - y0) * 0.25), int(y1 - (y1 - y0) * 0.25) + 1
	parts = [
		img[cy0:cy1, int(x0 - far) : int(x0 - near)],
		img[cy0:cy1, int(np.ceil(x1 + near)) : int(np.ceil(x1 + far))],
		img[int(y0 - far) : int(y0 - near), cx0:cx1],
		img[int(np.ceil(y1 + near)) : int(np.ceil(y1 + far)), cx0:cx1],
	]
	return np.concatenate([p.reshape(-1, 3) for p in parts]).mean(axis=0)


def threshold():
	"""The halo 4-10 px outside each ladder tile against its exposed x (model units)."""
	experiment = "bloom-threshold"
	rows = []
	for label in os.listdir(os.path.join(ROOT, experiment)):
		if not label.startswith("ev"):
			continue
		run = Run(experiment, label)
		for name, sample in run.samples.items():
			inputs = sample["inputs"]
			rows.append((inputs["kind"], inputs["x"] * 2**run.ev, edge_band(run, name, 4, 10)[1], edge_band(run, name, 4, 10, "r-object")[1]))
	for kind in ("neon", "plastic", "beam"):
		near = sorted([r for r in rows if r[0] == kind and 3.6 < r[1] < 4.8], key=lambda r: r[1])
		print(f"{kind:8s}", " ".join(f"{r[1]:.2f}:{r[2]:.3f}/{r[3]:.3f}" for r in near))
	print("(exposed x : halo Studio / r-object)")


def scales():
	"""Measured / modelled radiance of every ladder tile below the threshold, per material."""
	for label in ["ev-2", "ev-1", "dark-ev-2", "dark-ev-1"]:
		run = Run("bloom-threshold", label)
		out = {}
		for name, sample in run.samples.items():
			inputs = sample["inputs"]
			exposed = inputs["x"] * 2**run.ev
			x0, x1, y0, y1 = run.rect(name)
			d = run.studio[int(y0) + 12 : int(y1) - 12, int(x0) + 12 : int(x1) - 12].reshape(-1, 3).mean(axis=0)[1]
			if exposed > 2.0 or d < 5:
				continue
			out.setdefault(inputs["kind"], []).append(radiance(d) / exposed)
		print(label, {k: round(float(np.median(v)), 4) for k, v in out.items()})


def phase():
	"""The halo energy (x summed over +-40 px across the line, the middle 80 px of its length) of the
	bloom-phase lines by width and the phase of their top / left edge, Studio / r-object."""
	for label in ["h-ev0", "h-ev-2", "h-ev-2.5", "v-ev-2"]:
		directory = os.path.join(ROOT, "bloom-phase", label)
		source = source_x(directory)
		studio, r_object = radiance(image(os.path.join(directory, "studio.png")))[..., 1], radiance(image(os.path.join(directory, "r-object.png")))[..., 1]
		print(label, "(phase: Studio / r-object)")
		for row, px in enumerate([2.5, 3.0, 3.5, 4.0, 5.0, 6.0]):
			cells = []
			for k in range(8):
				if label[0] == "h":
					start, along = 60 + row * 184 + k, slice(42 + k * 205 + 20, 42 + k * 205 + 100)
					window = (slice(start - 40, start + int(np.ceil(px)) + 40), along)
				else:
					start, along = 60 + k * 201, slice(60 + row * 184 + 20, 60 + row * 184 + 100)
					window = (along, slice(start - 40, start + int(np.ceil(px)) + 40))
				outside = source[window][..., 1] < 0.02
				energy = [((image_x[window] - source[window][..., 1]) * outside).sum() / 80 for image_x in (studio, r_object)]
				cells.append(f"{start % 8}:" + "/".join(f"{e:.2f}" for e in energy))
			print(f"  {px:4.1f} px", "  ".join(cells))


def halos(experiments):
	"""Halo pixels (Studio or r-object between 3 and 250 in the largest channel) within 2 and 8 of 255,
	per experiment over all its runs."""
	for experiment in experiments:
		counts = np.zeros(3)
		for label in sorted(os.listdir(os.path.join(ROOT, experiment))):
			directory = os.path.join(ROOT, experiment, label)
			if not os.path.isfile(os.path.join(directory, "studio.png")):
				continue
			studio = image(os.path.join(directory, "studio.png")).astype(int)
			r_object = image(os.path.join(directory, "r-object.png")).astype(int)
			s, r = studio.max(axis=2), r_object.max(axis=2)
			mask = ((s >= 3) & (s <= 250)) | ((r >= 3) & (r <= 250))
			difference = np.abs(studio - r_object).max(axis=2)[mask]
			counts += [(difference <= 2).sum(), (difference <= 8).sum(), mask.sum()]
		print(f"{experiment:18s} within 2 {100 * counts[0] / counts[2]:5.1f} %  within 8 {100 * counts[1] / counts[2]:5.1f} %  ({int(counts[2])} halo pixels)")


def fov():
	runs = {label: Run("bloom-kernel", label) for label in ["fov40", "fov40-ev-2", "fov70", "fov20"]}
	for name in ["dot", "small", "medium", "large"]:
		print(name, "(x every 6 px from the right edge)")
		for label, run in runs.items():
			x0, x1, y0, y1 = run.rect(name)
			cy = int(round((y0 + y1) / 2))
			xs = np.arange(int(np.ceil(x1)) + 2, int(np.ceil(x1)) + 70, 6)
			print(f"  {label:11s}", " ".join(f"{v:.3f}" for v in run.x()[cy, xs, 1]))


if __name__ == "__main__":
	command = sys.argv[1]
	if command == "halos":
		halos(sys.argv[2:])
	else:
		{"threshold": threshold, "scales": scales, "phase": phase, "fov": fov}[command]()
