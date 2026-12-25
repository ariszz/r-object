"""The sky specular's and the metalness's fade with the view depth (notes/render.md "Specular fade"). Replay
the experiments first (`r-object studio calibrate ibl-panels`, `ibl-fade`; captures are cached).

    python tools/analysis/specular_fade.py panels    ibl-panels: Studio's radiance per strip and distance, relative to 6 studs, and Studio / r-object
    python tools/analysis/specular_fade.py spheres   ibl-fade: Studio / r-object per sphere and distance (green), sky specular alone
    python tools/analysis/specular_fade.py score     log ratio rms over the bright cases (both), for fits with R_OBJECT_TUNE_SPECULAR_FADE

Displays are turned back into radiance through r-object's tone curve (shaders/resolve.wgsl).
"""

import json
import math
import os
import sys

import numpy as np
from PIL import Image

from tone import radiance

ROOT = os.path.join("out", "calibrate")
LUT = radiance(np.arange(256))


def load(experiment, label, who):
	return LUT[np.asarray(Image.open(os.path.join(ROOT, experiment, label, f"{who}.png")).convert("RGB"))]


def view_rays(meta, width, height):
	c = meta["camera"]
	eye = np.array(c[:3])
	rotation = np.array(c[3:]).reshape(3, 3)
	right, up, look = rotation[:, 0], rotation[:, 1], -rotation[:, 2]
	t = math.tan(math.radians(meta["fov"]) / 2)
	ys, xs = np.mgrid[0:height, 0:width]
	nx = (xs + 0.5) / width * 2 - 1
	ny = 1 - (ys + 0.5) / height * 2
	d = look + right * (nx * t * width / height)[..., None] + up * (ny * t)[..., None]
	return eye, d / np.linalg.norm(d, axis=2, keepdims=True)


def strips():
	"""ibl-panels: {strip: [(distance, studio rgb, r-object rgb)]}, each strip's middle (head-on)."""
	rows = {}
	for meta in json.load(open(os.path.join(ROOT, "ibl-panels", "samples.json"))):
		studio, r_object = load("ibl-panels", meta["label"], "studio"), load("ibl-panels", meta["label"], "r-object")
		eye, d = view_rays(meta, studio.shape[1], studio.shape[0])
		for sample in meta["samples"]:
			center, size = np.array(sample["inputs"]["center"]), np.array(sample["inputs"]["size"])
			t = (center[2] - size[2] / 2 - eye[2]) / d[..., 2]
			hit = eye + d * t[..., None]
			mask = (np.abs(hit[..., 0] - center[0]) < size[0] * 0.35) & (np.abs(hit[..., 1] - center[1]) < size[1] * 0.3)
			if mask.sum() < 500:
				continue
			name = sample["probe"].split("_", 1)[1]
			rows.setdefault(name, []).append((float(meta["label"][1:]), studio[mask].mean(axis=0), r_object[mask].mean(axis=0)))
	return rows


def spheres(limits=None):
	"""ibl-fade's sky runs: {sphere: [(distance, studio green, r-object green)]} over each sphere (n.v > 0.15)."""
	rows = {}
	for meta in json.load(open(os.path.join(ROOT, "ibl-fade", "samples.json"))):
		if not meta["label"].startswith("sky-d"):
			continue
		distance = float(meta["label"][5:])
		studio, r_object = load("ibl-fade", meta["label"], "studio"), load("ibl-fade", meta["label"], "r-object")
		eye, d = view_rays(meta, studio.shape[1], studio.shape[0])
		for sample in meta["samples"]:
			prefix, name = sample["probe"].split("_", 1)
			if prefix != f"d{meta['label'][5:]}" or (limits is not None and distance > limits.get(name, -1)):
				continue
			center, radius = np.array(sample["inputs"]["center"]), sample["inputs"]["radius"]
			oc = eye - center
			b = (d * oc).sum(-1)
			disc = b * b - ((oc * oc).sum() - (0.9 * radius) ** 2)
			mask = disc > 0
			if mask.sum() < 500:
				continue
			rows.setdefault(name, []).append((distance, studio[mask].mean(axis=0)[1], r_object[mask].mean(axis=0)[1]))
	return rows


def main():
	command = sys.argv[1] if len(sys.argv) > 1 else "panels"
	if command == "panels":
		for name, items in strips().items():
			first = items[0][1].mean()
			print(name)
			for distance, studio, r_object in items:
				print(f"   {distance:5.0f} studs: Studio {studio.round(4)} ({studio.mean() / first:.3f} of the nearest)  Studio / r-object {(studio / r_object).round(3)}")
	elif command == "spheres":
		for name, items in spheres().items():
			print(f"{name:22s} " + "  ".join(f"{distance:.0f}: {studio / r_object:.3f}" for distance, studio, r_object in sorted(items)))
	elif command == "score":
		errors = {}
		for name, items in strips().items():
			group = "metal wall" if name == "sa_metal" else "dielectric walls"
			errors.setdefault(group, []).extend(math.log(studio.mean() / r_object.mean()) for _, studio, r_object in items)
		# the bright spheres, out to where the fog's grey is still small against them
		for name, items in spheres({"sa_c255_m255_r43": 700, "sa_c130_m255_r149": 450}).items():
			errors.setdefault(name, []).extend(math.log(studio / r_object) for _, studio, r_object in items)
		total = [value for values in errors.values() for value in values]
		print(f"rms {math.sqrt(np.mean(np.square(total))):.4f}")
		for group, values in errors.items():
			print(f"   {group:20s} mean {np.mean(values):+.3f}  sd {np.std(values):.3f}  ({len(values)})")
	else:
		print(__doc__)


if __name__ == "__main__":
	main()
