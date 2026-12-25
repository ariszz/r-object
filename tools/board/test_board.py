"""Tests of board.py: python tools/board/test_board.py"""
import collections
import contextlib
import hashlib
import io
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock
from xml.etree import ElementTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
import board  # noqa: E402

OTHER = (7, "a timing run")


class Machine:
	"""A queue and a clock: which session is exclusive, from the second each starts."""

	def __init__(self, *sessions):
		self.sessions, self.now, self.reads = sessions, 0.0, 0

	def read(self):
		self.reads += 1
		running = [session for start, session in self.sessions if start <= self.now]
		return [running[-1]] if running and running[-1] else []

	def sleep(self, seconds):
		self.now += seconds

	def gate(self, **env):
		return board.ExclusiveGate(self.read, self.sleep, lambda: self.now, env)


def waited(gate):
	"""What the gate says while a case waits at it."""
	said = io.StringIO()
	with contextlib.redirect_stdout(said), contextlib.redirect_stderr(said):
		gate.wait()
	return said.getvalue().splitlines()


class Exclusive(unittest.TestCase):
	def test_waits_for_a_running_session_and_says_so_once(self):
		machine = Machine((0, OTHER), (90, None))
		said = waited(machine.gate())
		self.assertEqual(machine.now, 90)
		self.assertEqual(len(said), 1)
		self.assertIn("a timing run", said[0])

	def test_pauses_between_cases_when_one_starts(self):
		machine = Machine((60, OTHER), (200, None))
		gate = machine.gate()
		self.assertEqual((waited(gate), machine.now), ([], 0))
		machine.now = 100
		self.assertEqual(len(waited(gate)), 1)
		self.assertEqual(machine.now, 200)

	def test_goes_on_with_a_warning_after_twenty_minutes_and_waits_for_the_next(self):
		machine = Machine((0, OTHER), (5000, (8, "the next")), (5100, None))
		gate = machine.gate()
		said = waited(gate)
		self.assertEqual((machine.now, len(said)), (20 * 60, 2))
		self.assertIn("warning", said[1])
		machine.now = 2000
		self.assertEqual((waited(gate), machine.now), ([], 2000))
		machine.now = 5000
		self.assertIn("the next", waited(gate)[0])
		self.assertEqual(machine.now, 5100)

	def test_a_variable_turns_it_off_and_a_session_does_not_wait_for_itself(self):
		inside = {"AV_SESSION_DRAIN": "id", "AV_SESSION_LEASE_SIM": "7:sim.lock"}
		for env in ({"BOARD_WAIT_EXCLUSIVE": "0"}, {"AV_SESSION_DRAIN": "id"}, inside):
			machine = Machine((0, OTHER))
			self.assertEqual((waited(machine.gate(**env)), machine.now), ([], 0), env)
		# (inside a session of its own, shared or not, it still waits for another's)
		machine = Machine((0, (8, "another")), (60, None))
		self.assertEqual(len(waited(machine.gate(**inside))), 1)
		self.assertEqual(machine.now, 60)

	def test_cases_close_together_read_the_queue_once(self):
		machine = Machine()
		gate = machine.gate()
		for _ in range(20):
			waited(gate)
		self.assertEqual(machine.reads, 1)

	def test_reads_the_queue(self):
		exclusive = '{"kinds": {"sim": {"holder": null}, "studio": {"holder": {"pid": 7, "who": "a timing run", "shared": false}}}}'
		shared = exclusive.replace("false", "true")
		answers = (
			(f"console.log({exclusive!r})", [OTHER]),
			(f"console.log({shared!r})", []),
			("console.log('not json')", []),
			("process.exit(1)", []),
		)
		with tempfile.TemporaryDirectory() as folder:
			script = Path(folder) / "queue.mjs"
			for text, expected in answers:
				script.write_text(text, encoding="utf-8")
				with mock.patch.dict(board.MACHINE, sessionQueue=str(script)):
					self.assertEqual(board.exclusive_sessions(), expected, text)
			with mock.patch.dict(board.MACHINE, sessionQueue=str(Path(folder) / "none.mjs")):
				self.assertEqual(board.exclusive_sessions(), [])
		with mock.patch.object(board, "session_queue", return_value=None):
			self.assertEqual(board.exclusive_sessions(), [])


class Check(unittest.TestCase):
	def check(self, **stale):
		case = {"group": "shapes", "name": "block", "status": "stale", "reason": "its maps were replaced", **stale}
		with tempfile.TemporaryDirectory() as folder:
			frames = Path(folder) / "frames" / "shapes"
			frames.mkdir(parents=True)
			(frames / "block.client.webp").write_bytes(b"")
			(Path(folder) / "board.json").write_text(json.dumps({"measured": "2026-12-09T00:00:00Z", "cases": [case]}), encoding="utf-8")
			with mock.patch.object(board, "HERE", Path(folder)), contextlib.redirect_stdout(io.StringIO()):
				board.cmd_check(None)

	def test_a_stale_scene_gives_its_reason_and_keeps_no_pictures(self):
		self.check()
		for wrong in ({"frames": [{"src": "shapes/block.client.webp"}]}, {"reason": ""}):
			with self.assertRaisesRegex(SystemExit, "stale scenes"):
				self.check(**wrong)


class Scripts(unittest.TestCase):
	def test_every_case_makes_a_script(self):
		for case in board.all_cases():
			script = board.r_object_script(case)
			self.assertIn("return build(CONTEXT)", script)


class LightingSets(unittest.TestCase):
	def sets(self, **lighting):
		light = [[name, {"$e": f"{name}.{value}"} if isinstance(value, str) else value] for name, value in lighting.items()]
		return board.lighting_sets({"context": {"lighting": light}})

	def test_the_client_has_what_the_place_technology_becomes(self):
		drawn = lambda technology, style, prioritize: ["--set", f"Lighting.Technology={technology}", "--set",
			f"Lighting.LightingStyle={style}", "--set", f"Lighting.PrioritizeLightingQuality={prioritize}"]
		for saved in (("Realistic", True), ("Soft", False), ("Soft", True)):
			given = {"LightingStyle": saved[0], "PrioritizeLightingQuality": saved[1]}
			self.assertEqual(self.sets(Technology="Future", **given), drawn(4, 0, "true"))
			self.assertEqual(self.sets(Technology="ShadowMap", **given), drawn(3, 1, "true"))
			for other, value in (("Voxel", 1), ("Compatibility", 2), ("Legacy", 0)):
				self.assertEqual(self.sets(Technology=other, **given), drawn(value, 1, "false"))
			# (the place saves Future where the case names no Technology)
			self.assertEqual(self.sets(**given), drawn(4, 0, "true"))

	def test_a_case_naming_none_of_the_three_gets_no_sets(self):
		self.assertEqual(self.sets(ClockTime=14.5), [])


class Places(unittest.TestCase):
	def test_a_place_case_is_keyed_by_its_file_and_drawn_from_it(self):
		case = next(c for c in board.all_cases() if c.get("place_file"))
		self.assertEqual(case["scene"], "place")
		self.assertTrue((board.PLACES / case["place_file"]).exists())
		key = board.case_key(case)
		with tempfile.TemporaryDirectory() as folder:
			other = Path(folder) / case["place_file"]
			other.write_bytes((board.PLACES / case["place_file"]).read_bytes() + b" ")
			with mock.patch.object(board, "PLACES", Path(folder)):
				self.assertNotEqual(board.case_key(case), key, "the key covers the place file's bytes")


class Stages(unittest.TestCase):
	"""The places r-object draws the board's cases on (tools/board/places)."""

	def test_a_places_lighting_saves_its_technology(self):
		# a Lighting that saves none loads as a Compatibility place's: Soft, with Studio's Retro ColorGrading and its Brightness
		places = sorted(board.PLACES.glob("*.rbxlx"))
		self.assertTrue(places)
		for place in places:
			for item in ElementTree.parse(place).getroot().iter("Item"):
				if item.get("class") == "Lighting":
					saved = {value.get("name") for value in item.find("Properties")}
					self.assertIn("Technology", saved, place.name)

	def test_the_clouds_stage_is_lit_as_the_takes_were(self):
		# every take of sky/clouds-* logged LightingStyle.Realistic and PrioritizeLightingQuality true, what Future (4) loads as
		root = ElementTree.parse(board.PLACES / "clouds-stage.rbxlx").getroot()
		lighting = next(item for item in root.iter("Item") if item.get("class") == "Lighting")
		saved = {value.get("name"): value.text for value in lighting.find("Properties")}
		self.assertEqual(saved, {"Name": "Lighting", "LightingStyle": "0", "PrioritizeLightingQuality": "true", "Technology": "4"})


class Recordings(unittest.TestCase):
	def setUp(self):
		tmp = tempfile.TemporaryDirectory()
		self.addCleanup(tmp.cleanup)
		self.root = Path(tmp.name)
		self.case = {"group": "shapes", "name": "block", "key": "x", "size": [320, 180], "quality": 21, "context": {},
			"camera": {"eye": [0, 0, 1], "target": [0, 0, 0], "fov": 50}}
		fov = math.degrees(2 * math.atan(math.tan(math.radians(25)) * 224 / 180))
		self.camera = {"mode": "lookAt", **self.case["camera"], "fov": fov}
		self.args = ["--size", "324x224@1.5", "--quality", "21", "--camera", json.dumps(self.camera, sort_keys=True)]
		for name, value in (("CACHE", self.root), ("CLIENT", {"id": "default"}), ("REFS_FROM", {}), ("CHECKED_TAKES", {})):
			self.enter_patch(mock.patch.object(board, name, value))

	def enter_patch(self, patch):
		patch.start()
		self.addCleanup(patch.stop)

	def take(self, folder, n, scale=1.5, key="x"):
		path = self.root / folder / key / f"take-{n}.webp"
		path.parent.mkdir(parents=True, exist_ok=True)
		path.touch()
		path.with_suffix(".json").write_text(json.dumps({"view": [324, 224], "centre_of_view": True, "device_scale": scale}))
		return path

	def test_render_uses_the_selected_recording_for_both_frames(self):
		paths = [self.take("checked", n) for n in (1, 2)]
		self.take("refs/default", 1, scale=1)
		checked = self.root / "checked.json"
		checked.write_text(json.dumps({"x": list(map(str, paths))}))
		refs = self.root / "refs.json"
		refs.write_text(json.dumps([{"client": {"id": "studio-edit", "directory": str(self.root / "other")}, "keys": ["x"]}]))
		studio = [self.take("other", n, scale=2) for n in (1, 2)]
		seen = []

		def draw(c, exe, out):
			seen.append((board.takes(c), board.recorded_view(c), board.recorded_scale(c)))
			return c, None

		args = ["board.py", "render", "--r-object", "unused", "--run", str(self.root), "--checked-takes", str(checked)]
		with mock.patch.object(board, "ExclusiveGate"), mock.patch.object(board, "all_cases", return_value=[self.case]), \
				mock.patch.object(board, "has_maps", return_value=True), mock.patch.object(board, "render_case", side_effect=draw), \
				contextlib.redirect_stderr(io.StringIO()):
			for extra in (["--refs-from", str(refs)], []):
				with mock.patch.object(sys, "argv", args + extra):
					board.main()
		self.assertEqual(seen, [(studio, (324, 224), 2)] * 2 + [(paths, (324, 224), 1.5)] * 2)

	def output(self, name="x", size=(320, 180)):
		from PIL import Image
		path = self.root / "shapes" / f"{name}.png"
		path.parent.mkdir(exist_ok=True)
		Image.new("RGB", size, "white").save(path)
		path.with_suffix(".given.json").write_text(json.dumps({"args": self.args}))
		return path

	def inputs(self, key="x"):
		from PIL import Image
		for n in (1, 2):
			Image.new("RGB", self.case["size"], "white").save(self.take("refs/default", n, key=key), lossless=True)
		return self.output(key)

	def publish(self, cases, *extra):
		args = ["board.py", "score", "--run", str(self.root), "--write", "--frames", *extra]
		client = {"id": "default", "source": "studio-public-api", "studio": "test", "build": "test"}
		with mock.patch.object(sys, "argv", args), mock.patch.object(board, "HERE", self.root), \
				mock.patch.object(board, "CLIENT", client), mock.patch.object(board, "SCORE_THREADS", 1), \
				mock.patch.object(board, "load_groups", return_value=[("shapes", "Shapes", cases)]), contextlib.redirect_stderr(io.StringIO()):
			board.main()

	def test_a_same_size_crop_cannot_hide_a_different_render_view_scale_quality_or_camera(self):
		self.case["context"] = {"world": [{"props": [["Material", {"$e": "Material.Plastic"}]]}]}
		primary = self.inputs()
		flat = self.output("x-flat")
		for path in (primary, flat):
			given = path.with_suffix(".given.json")
			bad = [[], ["--size", "320x180@1.5", *self.args[2:]], ["--size", "324x224@1", *self.args[2:]],
				[*self.args[:3], "1", *self.args[4:]], self.args[:-2], self.args + ["--camera"],
				self.args + self.args[-2:], self.args + ["--camera={}"], [*self.args[:-1], "{"]]
			for change in ({"mode": "other"}, {"eye": [0, 0, 2]}, {"target": [1, 0, 0]},
					{"fov": 50}, {"fov": self.camera["fov"] + 1e-10}):
				bad.append([*self.args[:-1], json.dumps({**self.camera, **change})])
			for args in bad:
				with self.subTest(path=path.name, args=args), self.assertRaisesRegex(SystemExit, "needs --"):
					given.write_text(json.dumps({"args": args}))
					board.check_render_settings(self.case, self.root, {"view": [324, 224]})
			given.write_text(json.dumps({"args": self.args}))
		board.check_render_settings(self.case, self.root, {"view": [324, 224]})

	def test_full_view_and_cropped_cameras(self):
		case = dict(self.case, size=[640, 360])
		self.assertAlmostEqual(board.render_camera(case, (644, 404))["fov"], 55.246198337765435)
		self.assertEqual(board.render_camera(case, (640, 360)), {"mode": "lookAt", **case["camera"]})
		case["camera"] = {**case["camera"], "fov": 0.5}
		self.assertEqual(board.render_camera(case, (640, 360))["fov"], 1)
		case["camera"]["fov"] = 120
		with self.assertRaises(ValueError):
			board.render_camera(case, (644, 404))

	def test_a_mapped_material_requires_a_flat_even_without_a_loaded_check(self):
		self.case["context"] = {"world": [{"props": [["Material", {"$e": "Material.Plastic"}]]}]}
		self.inputs()
		self.assertFalse(board.needs_loaded_check(self.case, board.takes(self.case)))
		with self.assertRaisesRegex(SystemExit, "missing required"):
			self.publish([self.case])
		self.case["place_file"] = "scene.rbxl"
		self.publish([self.case])

	def test_each_take_must_describe_the_case_and_a_possible_centre_crop(self):
		self.inputs()
		meta = self.root / "refs/default/x/take-2.json"
		good = json.loads(meta.read_text())
		for change in ({"quality": 1}, {"render_quality_level": 1}, {"edit_quality": "Enum.QualityLevel.Level01"},
				{"client_settings": {"render_quality_set_by_tool": 1}}, {"size": [318, 180]}, {"view": [318, 180]},
				{"view": [324, 221]}, {"view": [324, 226]}, {"centre_of_view": False},
				{"device_scale": 0}, {"device_scale": -1}, {"device_scale": 1}, {"device_scale": float("inf")}):
			meta.write_text(json.dumps({**good, **change}))
			with self.subTest(change=change), self.assertRaises(SystemExit):
				board.check_render_settings(self.case, self.root, {"view": [324, 224]})
		meta.write_text(json.dumps({**good, "size": self.case["size"], "quality": 21, "edit_quality": "Enum.QualityLevel.Level21"}))
		board.check_render_settings(self.case, self.root, {"view": [324, 224]})

	def test_draw_checks_the_original_before_cutting_the_centre(self):
		from PIL import Image
		self.take("refs/default", 1)
		for name, size, code, errors in (("short", (320, 180), 0, []), ("wide", (326, 224), 0, []),
				("failed", (324, 224), 1, []), ("stopped", (324, 224), 0, ["stopped"]), ("ok", (324, 224), 0, [])):
			out = self.root / name
			view = self.root / f"{name}.png"
			image = Image.new("RGB", size)
			image.putpixel((2, 22), (255, 0, 0))
			image.save(view)
			result = {"views": [{"file": str(view)}], "script": {"errors": errors}}
			process = mock.Mock(returncode=code, stdout=json.dumps(result), stderr="")
			with mock.patch.object(board, "r_object_script", return_value=""), mock.patch.object(board.subprocess, "run", return_value=process):
				_, err = board.render_case(self.case, "unused", out)
			png = out / "shapes/x.png"
			self.assertEqual(png.with_suffix(".errors.json").exists(), bool(errors))
			if name != "ok":
				self.assertTrue(err, name)
				self.assertFalse(png.exists())
				self.assertFalse(png.with_suffix(".given.json").exists())
				continue
			self.assertIsNone(err)
			with Image.open(png) as crop:
				self.assertEqual(crop.size, (320, 180))
				self.assertEqual(crop.getpixel((0, 0)), (255, 0, 0))
			board.check_render_settings(self.case, out, {"view": [324, 224]})

	def test_wrong_or_unreadable_final_png_cannot_stand_even_for_an_unused_flat(self):
		self.inputs()
		self.case["context"] = {"world": [{"props": [["Material", {"$e": "Material.Plastic"}]]}]}
		for name in ("x-flat", "x"):
			path = self.output(name, (324, 224))
			with self.assertRaisesRegex(SystemExit, "320x180 PNG"):
				self.publish([self.case])
			path.write_bytes(b"broken")
			with self.assertRaisesRegex(SystemExit, "cannot read"):
				self.publish([self.case])
			self.output(name)

	def test_a_wrong_size_take_cannot_broadcast_across_the_render(self):
		from PIL import Image
		self.inputs()
		Image.new("RGB", (1, 180), "white").save(self.take("refs/default", 2), lossless=True)
		with self.assertRaisesRegex(SystemExit, "expected 320x180"):
			self.publish([self.case])

	def test_stopped_scripts_cannot_count_even_with_identical_pixels_and_checked_takes(self):
		self.case["context"] = {"world": [{"props": [["Material", {"$e": "Material.Plastic"}]]}]}
		primary = self.inputs()
		flat = self.output("x-flat")
		checked = board.takes(self.case)
		for frame in (flat, primary):
			frame.with_suffix(".errors.json").write_text('["stopped"]')
			with mock.patch.object(board, "CHECKED_TAKES", {"x": checked}):
				res = board.score_case(self.case, self.root)
				self.assertEqual(res["status"], "differs")
				self.assertEqual(res["rObjectErrors"], ["stopped"])
			with self.assertRaisesRegex(SystemExit, "stopped script"):
				self.publish([self.case])
		self.assertFalse((self.root / "scores.json").exists())

	def test_preflight_sees_a_stale_floor_before_it_can_exclude_a_later_row(self):
		self.inputs()
		self.inputs("y")
		second = dict(self.case, key="y", name="other", context={"world": [{"props": [["Material", {"$e": "Material.Wood"}]]}]})
		flat = self.output("y-flat")
		flat.with_suffix(".given.json").write_text(json.dumps({"args": [*self.args[:-1], json.dumps({**self.camera, "fov": 50})]}))
		with mock.patch.object(board, "score_case", side_effect=AssertionError), self.assertRaisesRegex(SystemExit, "y-flat.png needs --camera"):
			self.publish([self.case, second])

	def test_a_late_failure_keeps_the_old_frames_and_both_json_files(self):
		self.inputs()
		self.inputs("y")
		second = dict(self.case, key="y", name="other")
		frame = self.root / "frames/shapes/block.client.webp"
		frame.parent.mkdir(parents=True)
		files = [frame, self.root / "board.json", self.root / "scores.json"]
		for path in files:
			path.write_bytes(b"old")
		write = board.frame_images

		def fail_second(c, *args):
			if c["key"] == "y":
				raise OSError("second image failed")
			return write(c, *args)

		with mock.patch.object(board, "frame_images", side_effect=fail_second), self.assertRaisesRegex(OSError, "second image failed"):
			self.publish([self.case, second])
		self.assertTrue(all(path.read_bytes() == b"old" for path in files))
		with mock.patch.object(board, "frame_images", return_value=[{"src": "shapes/absent.webp"}]), \
				self.assertRaisesRegex(SystemExit, "missing page frame"):
			self.publish([self.case])
		self.assertTrue(all(path.read_bytes() == b"old" for path in files))
		check = self.root / "check.json"
		check.write_text('{"cases":[]}')
		with self.assertRaisesRegex(SystemExit, "held client take"):
			self.publish([self.case], "--client-check", str(check))
		self.assertTrue(all(path.read_bytes() == b"old" for path in files))
		self.publish([self.case, second])
		self.assertTrue(all(path.read_bytes() != b"old" for path in files))
		self.assertTrue((frame.parent / "other.client.webp").is_file())
		self.assertEqual([r["status"] for r in json.loads(files[1].read_text())["cases"]], ["matches", "matches"])

	def test_a_missing_primary_stays_a_miss(self):
		from PIL import Image
		for n in (1, 2):
			Image.new("RGB", self.case["size"]).save(self.take("refs/default", n), lossless=True)
		self.publish([self.case])
		row, = json.loads((self.root / "board.json").read_text())["cases"]
		self.assertEqual(row["status"], "differs")
		self.assertIn("drew nothing", row["reason"])

	def test_write_refuses_a_stale_crop_and_keeps_the_recording_path_private(self):
		from PIL import Image
		client = {"id": "studio-edit", "source": "studio-public-api", "studio": "test", "build": "test"}
		refs = self.root / "refs.json"
		refs.write_text(json.dumps([{"client": {**client, "directory": str(self.root / "other")}, "keys": ["x"]}]))
		frame = Image.new("RGB", self.case["size"], "white")
		for n in (1, 2):
			frame.save(self.take("other", n), lossless=True)
		group = self.root / "shapes"
		group.mkdir()
		frame.save(group / "x.png")
		args = ["board.py", "score", "--run", str(self.root), "--refs-from", str(refs), "--write"]
		with mock.patch.object(sys, "argv", args), mock.patch.object(board, "HERE", self.root), \
				mock.patch.object(board, "CLIENT", {**client, "id": "default"}), contextlib.redirect_stderr(io.StringIO()), \
				mock.patch.object(board, "load_groups", return_value=[("shapes", "Shapes", [self.case])]):
			given = group / "x.given.json"
			given.write_text(json.dumps({"args": ["--size", "320x180@1", "--quality", "21"]}))
			with self.assertRaisesRegex(SystemExit, "needs --size"):
				board.main()
			self.assertFalse((self.root / "board.json").exists())
			given.write_text(json.dumps({"args": self.args}))
			board.main()
			result = json.loads((self.root / "board.json").read_text())
			self.assertEqual(result["otherClients"], [{**client, "cases": 1}])
			self.assertEqual(result["cases"][0]["view"], [324, 224])

	def test_a_client_holdout_cannot_come_from_unchecked_takes(self):
		checked = [self.take("checked", n) for n in (1, 2)]
		board.CHECKED_TAKES["x"] = checked
		self.take("refs/default", 3)
		self.assertEqual(board.score_case(self.case, self.root, held=3)["status"], "uncaptured")
		third = self.take("checked", 3)
		board.CHECKED_TAKES["x"] = [*checked, third]
		self.assertEqual(board.sides(self.case, self.root, held=3), (checked, third))


def night_sky(seed, stars=120, height=None, wide=False, where=lambda y, x: True):
	"""A dark sky over a grey floor, with `stars` stars at places of its own, `height` levels over it (any from 20 to 199 without one),
	`wide` when each fills its 3 x 3 px, only at the places `where` allows."""
	import numpy as np
	rng = np.random.default_rng(seed)
	img = np.full((180, 320, 3), 10, dtype=np.uint8)
	img[140:] = 120
	cells = [(y, x) for y in range(8, 130, 7) for x in range(8, 312, 7) if where(y, x)]
	for i in rng.permutation(len(cells))[:stars]:
		y, x = cells[i]
		up = height or int(rng.integers(20, 200))
		if wide:
			img[y - 1:y + 2, x - 1:x + 2] = 10 + up * 3 // 4
		img[y, x] = 10 + up
	return img


def made_up_takes(root, case, takes, sessions=None):
	"""Writes `takes` as the settled takes of `case` by the client "made-up" of the cache `root`, each of the session `sessions` names."""
	from PIL import Image
	refs = root / "refs" / "made-up" / case["key"]
	refs.mkdir(parents=True)
	for n, take in enumerate(takes, 1):
		Image.fromarray(take).save(refs / f"take-{n}.webp", lossless=True)
		(refs / f"take-{n}.json").write_text(json.dumps({"settled": True, **({"session": sessions[n - 1]} if sessions else {})}))


class Kept(unittest.TestCase):
	"""What a run keeps on the drive (render_case, drawn-with, thinned.json)."""

	def setUp(self):
		tmp = tempfile.TemporaryDirectory()
		self.addCleanup(tmp.cleanup)
		self.root = Path(tmp.name)
		self.drawn, self.commands, self.colour, self.fails, self.real_run = 0, [], "red", None, board.subprocess.run
		board.DRAWN_WITH.clear()
		for patch in (mock.patch.object(board, "RUNS", self.root / "runs"), mock.patch.object(board, "CLIENT", None),
				mock.patch.object(board.subprocess, "run", side_effect=self.draw)):
			patch.start()
			self.addCleanup(patch.stop)

	def draw(self, cmd, **_):
		"""r-object: its picture and the rest of what it writes, in the folder it is told."""
		from PIL import Image
		if cmd[0] == "git":
			return mock.Mock(returncode=128, stdout=b"", stderr=b"")
		self.drawn += 1
		self.commands.append(cmd)
		self.assertIn("local CONTEXT = ", Path(cmd[2]).read_text(encoding="utf-8"))
		if isinstance(self.fails, Exception):
			raise self.fails
		if self.fails:
			return mock.Mock(returncode=1, stdout=json.dumps({"views": []}), stderr=self.fails)
		view = Path(cmd[cmd.index("--out") + 1])
		(view / "record").mkdir(parents=True)
		(view / "record/scene.rbxm").write_bytes(b"scene")
		Image.new("RGB", (320, 180), self.colour).save(view / "render.png")
		return mock.Mock(returncode=0, stdout=json.dumps({"views": [{"file": str(view / "render.png")}]}), stderr="")

	def case(self, key, **context):
		return {"group": "shapes", "name": key, "key": key, "scene": "world", "size": [320, 180], "quality": 21, "context": context,
			"camera": {"eye": [0, 0, 1], "target": [0, 0, 0], "fov": 50}}

	def files(self, folder):
		return sorted(p.relative_to(folder).as_posix() for p in folder.rglob("*") if "drawn-with" not in p.relative_to(folder).parts)

	def with_place(self):
		return mock.patch.object(board, "r_object_side", side_effect=lambda c: (c["context"], "<roblox>a place</roblox>"))

	def test_a_run_keeps_the_frame_what_was_given_and_the_log(self):
		run = board.run_dir("one")
		with self.with_place():
			for key in ("a", "b"):
				self.assertEqual(board.render_case(self.case(key, marker=key), "unused", run)[1], None)
			script = board.r_object_script(self.case("a", marker="a"))
		self.assertEqual(self.files(run), ["shapes", *(f"shapes/{k}.{end}" for k in "ab" for end in ("given.json", "log", "png"))])
		given = board.read_given(run / "shapes/a.given.json")
		self.assertEqual(given["script"], script)
		self.assertEqual(given["place"], "<roblox>a place</roblox>")
		self.assertLess((run / "shapes/a.given.json").stat().st_size, len(given["script"]) / 2)

	def test_a_frame_is_drawn_again_only_when_what_is_given_changed(self):
		run = board.run_dir("one")
		for marker, drawn in ((1, 1), (1, 1), (2, 2), (2, 2)):
			board.render_case(self.case("a", marker=marker), "unused", run)
			self.assertEqual(self.drawn, drawn)
		# a run from before 24 December 2026 has the texts as they are
		given = run / "shapes/a.given.json"
		given.write_text(json.dumps(board.read_given(given)), encoding="utf-8")
		board.render_case(self.case("a", marker=2), "unused", run)
		self.assertEqual(self.drawn, 2)

	def test_the_folder_r_object_draws_into_stays_where_it_is_named(self):
		run = board.run_dir("one")
		board.render_case(self.case("a"), "unused", run, folder=run / "shapes")
		self.assertTrue((run / "shapes/a/record/scene.rbxm").is_file())

	def test_what_r_object_draws_from_stays_when_the_drawing_is_caught_or_fails(self):
		# loop.py (and a lane's script like it) catches the command and draws later, from the files it names
		run, self.fails = board.run_dir("one"), InterruptedError("caught")
		with self.with_place():
			with self.assertRaises(InterruptedError):
				board.render_case(self.case("a", marker=1), "unused", run)
			cmd = self.commands[-1]
			self.assertEqual(Path(cmd[2]).read_text(encoding="utf-8"), board.r_object_script(self.case("a", marker=1)))
			self.assertEqual(Path(cmd[cmd.index("--materials-from") + 1]).read_text(encoding="utf-8"), "<roblox>a place</roblox>")
			self.fails = "out of memory"
			self.assertIn("out of memory", board.render_case(self.case("a", marker=1), "unused", run)[1])
			self.assertEqual(self.files(run), ["shapes", "shapes/a.log", "shapes/a.luau", "shapes/a.materials.rbxlx"])
			self.fails = None
			self.assertIsNone(board.render_case(self.case("a", marker=1), "unused", run)[1])
		self.assertEqual(self.files(run), ["shapes", "shapes/a.given.json", "shapes/a.log", "shapes/a.png"])

	def test_drawing_again_leaves_a_run_that_shares_the_files_as_it_was(self):
		one, two = board.run_dir("one"), board.run_dir("two")
		board.render_case(self.case("a", marker=1), "unused", one)
		(one / "shapes/a.luau").write_text("an older run's script", encoding="utf-8")
		was = {p.name: p.read_bytes() for p in (one / "shapes").iterdir()}
		(two / "shapes").mkdir(parents=True)
		for name in was:
			os.link(one / "shapes" / name, two / "shapes" / name)
		self.colour = "blue"
		board.render_case(self.case("a", marker=2), "unused", two)
		self.assertEqual({p.name: p.read_bytes() for p in (one / "shapes").iterdir()}, was)
		self.assertNotEqual((two / "shapes/a.png").read_bytes(), was["a.png"])

	def test_two_cases_of_one_key_are_drawn_one_after_the_other(self):
		# (Density-0.3 and Haze-0 of the atmosphere scenes are one scene, so one frame and one script)
		run, second, results = board.run_dir("one"), [], []
		draw = self.draw

		def slow(cmd, **kw):
			done = draw(cmd, **kw)
			if not second:
				second.append(threading.Thread(target=lambda: results.append(board.render_case({**self.case("a"), "name": "Haze-0"}, "unused", run))))
				second[0].start()
				second[0].join(0.3)
			return done
		with mock.patch.object(board.subprocess, "run", side_effect=slow):
			results.append(board.render_case({**self.case("a"), "name": "Density-0.3"}, "unused", run))
			second[0].join()
		self.assertEqual({c["name"]: err for c, err in results}, {"Density-0.3": None, "Haze-0": None})
		self.assertEqual(self.drawn, 1)
		self.assertEqual(self.files(run), ["shapes", "shapes/a.given.json", "shapes/a.log", "shapes/a.png"])

	def test_the_notes_of_a_run_that_shares_them_stay_as_they_were(self):
		args = mock.Mock(run="one", groups=None, per_group=0, limit=0, parallel=1, r_object="unused")
		one, two = board.run_dir("one"), board.run_dir("two")
		with mock.patch.object(board, "load_recordings"), mock.patch.object(board, "ExclusiveGate"), mock.patch.object(board, "all_cases", return_value=[]):
			board.cmd_render(args)
			(one / "render-failures.json").write_text('{"a failure": "of the first run"}', encoding="utf-8")
			was = {f: (one / f).read_bytes() for f in ("render-failures.json",)}
			two.mkdir(parents=True)
			for name in was:
				os.link(one / name, two / name)
			args.run = "two"
			board.cmd_render(args)
		self.assertEqual({f: (one / f).read_bytes() for f in was}, was)
		self.assertEqual((two / "render-failures.json").read_text(encoding="utf-8"), "{}")
		self.assertEqual(self.files(two), ["render-failures.json"])

	def programs(self):
		"""The three programs in checkouts of their own, and what names them: (paths by name, environment, machine.json)."""
		paths = {"r_object": self.root / "r-object.exe", "r_interface": self.root / "gui/target/r-interface.exe",
			"r_engine": self.root / "engine/target/release" / ("r-engine.exe" if os.name == "nt" else "r-engine")}
		for name, path in paths.items():
			path.parent.mkdir(parents=True, exist_ok=True)
			path.write_bytes(name.encode())
		return paths, {"R_OBJECT_R_ENGINE": str(self.root / "engine")}, {"rInterface": str(self.root / "gui"), "rInterfaceBin": str(paths["r_interface"])}

	def note_of(self, run, key):
		"""The id a frame's given.json names and the note it stands for, or (None, None)."""
		name = json.loads((run / f"shapes/{key}.given.json").read_text(encoding="utf-8"))["drawn_with"]
		return name, name and json.loads((run / f"drawn-with/{name}.json").read_text(encoding="utf-8"))

	def test_a_frame_says_which_build_drew_it(self):
		run, (paths, env, machine) = board.run_dir("one"), self.programs()
		exe = paths["r_object"]

		def drawn(key, gui=False, **context):
			self.assertIsNone(board.render_case({**self.case(key, **context), "gui": gui}, str(exe), run)[1])
			return self.note_of(run, key)
		env.update(R_OBJECT_SHADER_DIR="shaders", R_OBJECT_TUNE_AO="radius=1", R_OBJECT_MARKER="a value of someone else's", UNRELATED="x")
		with mock.patch.dict(os.environ, env), mock.patch.dict(board.MACHINE, machine):
			first, note = drawn("a", marker=1)
			for name in ("r_object", "r_engine"):
				self.assertEqual(note[name], {"path": str(paths[name].resolve()), "sha256": hashlib.sha256(name.encode()).hexdigest()})
			self.assertNotIn("r_interface", note)
			self.assertEqual((note["settings"]["R_OBJECT_SHADER_DIR"], note["settings"]["R_OBJECT_TUNE_AO"]), ("shaders", "radius=1"))
			# of a setting that isn't known to matter the name is kept, not the value; of what isn't r-object's nothing
			self.assertIn("R_OBJECT_MARKER", note["other_settings_set"])
			self.assertNotIn("someone else", json.dumps(note))
			self.assertNotIn("UNRELATED", json.dumps(note))
			self.assertEqual(drawn("gui", gui=True)[1]["r_interface"], {"path": str(paths["r_interface"].resolve()), "sha256": hashlib.sha256(b"r_interface").hexdigest()})
			# another build at the same path: the frame it draws names it, the one kept from before still names the first
			exe.write_bytes(b"the next build")
			self.assertEqual(drawn("a", marker=1)[0], first)
			second, note = drawn("b")
			self.assertNotEqual(second, first)
			self.assertEqual(note["r_object"]["sha256"], hashlib.sha256(b"the next build").hexdigest())
			self.assertEqual(drawn("c")[0], second)
			self.assertEqual(drawn("a", marker=2)[0], second)

	def test_a_frame_names_no_build_when_a_program_changed_before_its_note_was_done(self):
		run, (paths, env, machine) = board.run_dir("one"), self.programs()
		draw, n = self.draw, 0

		def drawn(key):
			self.assertIsNone(board.render_case({**self.case(key), "gui": True}, str(paths["r_object"]), run)[1])
			self.assertTrue((run / f"shapes/{key}.png").exists())
			return self.note_of(run, key)[0]
		with mock.patch.dict(os.environ, env), mock.patch.dict(board.MACHINE, machine):
			for name, path in paths.items():
				for known in (False, True):  # (whether an earlier frame made the note of these programs already)
					with self.subTest(program=name, known=known):
						n += 1
						path.write_bytes(f"{name} {n}".encode())
						if known:
							self.assertIsNotNone(drawn(f"{name}-first"))
						notes = self.files_of_notes(run)
						# while r-object draws
						with mock.patch.object(board.subprocess, "run", side_effect=lambda cmd, **kw: (path.write_bytes(f"{name} {n}, swapped".encode()), draw(cmd, **kw))[1]):
							self.assertIsNone(drawn(f"{name}-{n}"))
						self.assertEqual(self.files_of_notes(run), notes)
				# between the frame and the end of its note
				with self.subTest(program=name, while_noting=True), mock.patch.object(board, "checkout_of", side_effect=lambda *_: path.write_bytes(f"{name}, swapped late".encode()) and None):
					notes = self.files_of_notes(run)
					self.assertIsNone(drawn(f"{name}-late"))
					self.assertEqual(self.files_of_notes(run), notes)
			# after a note that was there already was looked up
			self.assertIsNotNone(drawn("known"))
			now = board.programs_now(str(paths["r_object"]), {**env, "R_INTERFACE_BIN": machine["rInterfaceBin"]})
			with mock.patch.object(board, "programs_now", side_effect=[now, now, now[:2]]):
				self.assertIsNone(drawn("known-late"))

	def files_of_notes(self, run):
		return {p.name: p.read_bytes() for p in run.glob("drawn-with/*")}

	def test_a_note_that_cannot_be_made_costs_no_frame(self):
		run, (paths, env, machine) = board.run_dir("one"), self.programs()
		with mock.patch.dict(os.environ, env), mock.patch.dict(board.MACHINE, machine), mock.patch("sys.stderr"):
			for key, broken in (("a", mock.patch.object(board, "write_new", side_effect=OSError("no room"))),
					("b", mock.patch.object(board, "checkout_of", side_effect=board.subprocess.TimeoutExpired("git", 60))),
					("c", mock.patch.object(board.Path, "stat", side_effect=PermissionError("held")))):
				if key == "c":  # (the look at the programs alone: the rest of a drawing looks at files too)
					look = board.programs_now
					broken = mock.patch.object(board, "programs_now", side_effect=lambda *a, _broken=broken: self.within(_broken, look, *a))
				with self.subTest(key=key), broken:
					self.assertIsNone(board.render_case(self.case(key), str(paths["r_object"]), run)[1])
				self.assertTrue((run / f"shapes/{key}.png").exists())
				self.assertIsNone(self.note_of(run, key)[0])
			self.assertEqual(list(run.glob("drawn-with/*")), [])
			self.assertIsNone(board.render_case(self.case("d"), str(self.root / "no such program"), run)[1])
			self.assertIsNone(self.note_of(run, "d")[0])

	def within(self, patch, call, *args):
		with patch:
			return call(*args)

	def test_a_note_looks_only_into_the_checkouts_of_its_programs(self):
		def git(folder, *a):
			return self.real_run(["git", "-C", str(folder), "-c", "user.name=t", "-c", "user.email=t@t", *a], capture_output=True, check=True).stdout.decode().strip()
		ours, other = self.root / "ours", self.root / "other"
		for repo, marker in ((ours, "crates/r-object/Cargo.toml"), (other, "somebody.txt")):
			(repo / marker).parent.mkdir(parents=True)
			(repo / "target/release").mkdir(parents=True)
			(repo / marker).write_text('[package]\nname = "r-object"\n')
			git(self.root, "init", "-q", str(repo))
			git(repo, "add", ".")
			git(repo, "commit", "-qm", "first")
			(repo / marker).write_text('[package]\nname = "r-object"\nedition = "2024"\n')
			(repo / "new.rs").write_text("")
		with mock.patch.object(board.subprocess, "run", side_effect=self.real_run):
			got = board.checkout_of("r_object", ours / "target/release")
			self.assertEqual((Path(got.pop("checkout")).resolve(), got), (ours.resolve(),
				{"project": "r_object", "commit": git(ours, "rev-parse", "HEAD"), "changed": ["crates/r-object/Cargo.toml"]}))
			for name, folder in (("r_object", other / "target/release"), ("r_engine", ours), ("r_object", self.root)):
				self.assertIsNone(board.checkout_of(name, folder))
		failing = lambda cmd, **kw: mock.Mock(returncode=129, stdout=b"half", stderr=b"") if "diff" in cmd else self.real_run(cmd, **kw)
		with mock.patch.object(board.subprocess, "run", side_effect=failing):
			self.assertIsNone(board.checkout_of("r_object", ours)["changed"])

	def test_a_run_whose_pictures_were_let_go_is_not_scored(self):
		run, case = board.run_dir("one"), self.case("a")
		board.render_case(case, "unused", run)
		args = mock.Mock(run="one", client_take=None, write=False, frames=False, **{name: None for name in ("unscored", "notes", "unverified",
			"texture_pending", "unchecked_notes", "variants_unverified")})
		with mock.patch.object(board, "load_recordings"), mock.patch.object(board, "load_textures"), \
				mock.patch.object(board, "load_groups", return_value=[("shapes", "Shapes", [case])]), \
				mock.patch.object(board, "check_render_settings", side_effect=RuntimeError("scoring")):
			for gone, stops in (([], (RuntimeError, "scoring")), (["shapes/other.png"], (RuntimeError, "scoring")),
					(["shapes/a-flat.png"], (SystemExit, "let go"))):
				(run / "thinned.json").write_text(json.dumps({"gone": gone}), encoding="utf-8")
				with self.assertRaisesRegex(*stops):
					board.cmd_score(args)
			# drawn again, its pictures are all there
			(run / "shapes/a-flat.png").write_bytes(b"a picture")
			with self.assertRaisesRegex(RuntimeError, "scoring"):
				board.cmd_score(args)


class Shared(Kept):
	"""Runs whose frames are one file with the same frame of earlier runs (BOARD_FRAME_POOL). Everything a run keeps without sharing it keeps with it:
	the tests of Kept run here too."""

	def setUp(self):
		super().setUp()
		self.pool = self.root / "pool"
		for patch in (mock.patch.dict(os.environ, {"BOARD_FRAME_POOL": str(self.pool)}), mock.patch.object(board, "SHARING_FAILED", set())):
			patch.start()
			self.addCleanup(patch.stop)

	def draw(self, cmd, **kw):
		return self.real_run(cmd, **kw) if cmd[0] == "icacls" else super().draw(cmd, **kw)

	def render(self, run, key="a", **context):
		self.assertIsNone(board.render_case(self.case(key, **context), "unused", board.run_dir(run))[1])
		return board.run_dir(run) / f"shapes/{key}.png"

	def pooled(self):
		return sorted(p for p in self.pool.rglob("*") if p.is_file())

	def assert_whole(self, *files):
		"""Every file of the pool is what its name says and takes no writing, nothing half made is left, and `files` are as they were."""
		for p in self.pooled():
			self.assertRegex(p.name, r"^[0-9a-f]{64}\.png$")
			self.assertEqual(hashlib.sha256(p.read_bytes()).hexdigest(), p.stem)
			self.assertTrue(board.takes_no_writing(p))
		for path, was in files:
			self.assertEqual(path.read_bytes(), was)
			self.assertTrue(board.takes_no_writing(path))
		for run in board.RUNS.glob("*"):
			self.assertEqual([p.name for p in run.rglob("*.png.*")], [])

	def test_the_same_frame_of_two_runs_is_one_file(self):
		with mock.patch.dict(os.environ, {"BOARD_FRAME_POOL": "0"}):
			own = self.render("own")
		one, two, other = self.render("one"), self.render("two"), self.render("two", "b")
		self.colour = "blue"
		blue = self.render("one", "c")
		self.assertTrue(one.samefile(two) and one.samefile(other))
		self.assertEqual([p.samefile(one) for p in (own, blue)], [False, False])
		self.assertEqual(own.read_bytes(), one.read_bytes())
		self.assertEqual(len(self.pooled()), 2)
		self.assertFalse((one.with_suffix(".given.json")).samefile(two.with_suffix(".given.json")))
		self.assert_whole((one, own.read_bytes()), (two, own.read_bytes()))

	def test_sharing_is_off_unless_a_folder_is_named(self):
		for named, pool in ((None, None), ("", None), ("0", None), ("off", None), ("y", Path("y"))):
			with self.subTest(named=named), mock.patch.dict(os.environ):
				os.environ.pop("BOARD_FRAME_POOL")
				if named is not None:
					os.environ["BOARD_FRAME_POOL"] = named
				self.assertEqual(board.frame_pool(), pool)

	def test_a_program_that_writes_into_a_shared_frame_is_refused(self):
		from PIL import Image
		one, two = self.render("one"), self.render("two")
		was, (held,) = one.read_bytes(), self.pooled()
		(self.root / "x").write_bytes(b"something else")
		tries = [lambda: open(one, "r+b"), lambda: open(one, "wb"), lambda: open(one, "ab"), lambda: os.truncate(one, 1), lambda: one.write_text("x"),
			lambda: shutil.copyfile(self.root / "x", one), lambda: Image.new("RGB", (4, 4)).save(one), lambda: open(held, "wb")]
		if os.name == "nt":
			tries.append(lambda: self.real_run(["cmd", "/c", f'echo x> "{one}"'], capture_output=True, check=True))
		for n, write in enumerate(tries):
			with self.subTest(n), self.assertRaises((PermissionError, subprocess.CalledProcessError)):
				write()
			self.assert_whole((one, was), (two, was), (held, was))

	def test_a_frame_drawn_anew_or_deleted_changes_no_other_run(self):
		one, two = self.render("one", marker=1), self.render("two", marker=1)
		was, (held,) = one.read_bytes(), self.pooled()
		self.colour = "blue"
		self.assertEqual(self.render("two", marker=2), two)
		new = two.read_bytes()
		self.assertNotEqual(new, was)
		self.assertTrue(one.samefile(held))
		self.assert_whole((one, was), (held, was), (two, new))
		# (a program that puts its own file there, or takes the frame away)
		(self.root / "x").write_bytes(b"something else")
		os.replace(self.root / "x", two)
		self.assert_whole((one, was), (held, was))
		self.assertEqual(two.read_bytes(), b"something else")
		self.render("three", marker=1)
		shutil.rmtree(board.run_dir("three"))
		self.assert_whole((one, was), (held, was))

	def test_writers_of_the_same_frame_at_once_end_with_one_file(self):
		own = self.root / "own.png"
		with mock.patch.dict(os.environ, {"BOARD_FRAME_POOL": "0"}):
			shutil.copyfile(self.render("own"), own)
		frames = [self.root / f"many/{n}.png" for n in range(24)]
		frames[0].parent.mkdir()
		for f in frames:
			shutil.copyfile(own, f)
		# (three programs of eight threads: the pool isn't there yet, and each starts when all are ready)
		code = ("import sys, threading, time, pathlib; sys.path.insert(0, sys.argv[1]); import board\n"
			"go = pathlib.Path(sys.argv[2]); files = [pathlib.Path(f) for f in sys.argv[3:]]; got = {}\n"
			"def share(f):\n\twhile not go.exists(): pass\n\tgot[f] = board.share_frame(f)\n"
			"threads = [threading.Thread(target=share, args=(f,)) for f in files]; [t.start() for t in threads]\n"
			"print('ready', flush=True); [t.join() for t in threads]; print(all(got.values()), len(got))\n")
		running = [subprocess.Popen([sys.executable, "-c", code, str(Path(board.__file__).parent), str(self.root / "go"), *map(str, frames[n::3])],
			stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True) for n in range(3)]
		for p in running:
			self.assertEqual(p.stdout.readline().strip(), "ready")
		(self.root / "go").touch()
		self.assertEqual([p.communicate(timeout=60)[0].strip() for p in running], ["True 8"] * 3)
		(held,) = self.pooled()
		self.assertTrue(all(f.samefile(held) for f in frames))
		self.assertEqual(sorted(p.name for p in frames[0].parent.iterdir()), sorted(f.name for f in frames))
		self.assert_whole(*((f, own.read_bytes()) for f in frames))
		self.assertEqual([p.name for p in self.root.glob(".pool-*")], [])

	def test_what_cannot_be_shared_stays_a_file_of_its_own(self):
		one = self.render("one")
		was, (held,) = one.read_bytes(), self.pooled()
		for name, broken in (("link", mock.patch.object(board.os, "link", side_effect=OSError(17, "another drive"))),
				("writable", mock.patch.object(board, "takes_no_writing", return_value=False))):
			with self.subTest(name), broken, mock.patch("sys.stderr"):
				alone = self.render(name)
				self.assertFalse(alone.samefile(held))
				self.assertEqual(alone.read_bytes(), was)
			self.assert_whole((one, was), (held, was))
		# a file in the pool that isn't what its name says: it is left as it is, and no run gets it
		os.unlink(held)
		held.write_bytes(b"damaged")
		with mock.patch("sys.stderr"):
			alone = self.render("damaged")
		self.assertEqual((alone.read_bytes(), alone.samefile(held), held.read_bytes(), one.read_bytes()), (was, False, b"damaged", was))

	def test_a_new_frame_that_cannot_be_shared_leaves_nothing_in_the_pool(self):
		drive = board.drive_of
		tries = {"another drive": mock.patch.object(board, "drive_of", side_effect=lambda p: 1 if p == self.pool else drive(p)),
			"no links": mock.patch.object(board.os, "link", side_effect=OSError(1, "no links on this drive"))}
		if os.name == "nt":
			tries["writable"] = mock.patch.object(board, "drive_of", drive)
		for name, broken in tries.items():
			if name == "writable":
				shutil.rmtree(self.pool)
				self.pool.mkdir()  # (made by hand, without the rule)
			else:
				board.make_pool(self.pool)
			with self.subTest(name), broken, mock.patch("sys.stderr"):
				frame = self.render(name)
				self.assertEqual(self.pooled(), [])
				self.assertEqual(os.stat(frame).st_nlink, 1)
				self.assertEqual([p.name for p in frame.parent.glob("*.png*")], ["a.png"])
				self.assertTrue(frame.with_suffix(".given.json").exists())
				frame.write_bytes(b"its own")
		self.assertEqual(drive(self.root / "not/there/yet"), os.stat(self.root).st_dev)

	def test_a_leftover_of_the_same_name_is_not_touched(self):
		own = mock.Mock(hex="0" * 32)
		with mock.patch.dict(os.environ, {"BOARD_FRAME_POOL": "0"}):
			name = hashlib.sha256(self.render("own").read_bytes()).hexdigest()
		for stale in (board.run_dir("one") / f"shapes/a.png.{own.hex}", self.pool / name[:2] / f"{name}.{own.hex}"):
			board.make_pool(self.pool)
			with self.subTest(stale.name[:5]), mock.patch.object(board.uuid, "uuid4", return_value=own), mock.patch("sys.stderr"):
				stale.parent.mkdir(parents=True, exist_ok=True)
				stale.write_bytes(b"of another program")
				frame = self.render("one")
				self.assertEqual(stale.read_bytes(), b"of another program")
				self.assertEqual((hashlib.sha256(frame.read_bytes()).hexdigest(), os.stat(frame).st_nlink), (name, 1))
				self.assertTrue(frame.with_suffix(".given.json").exists())
				self.assertEqual([p for p in self.pooled() if p != stale], [])
				stale.unlink()

	def test_a_failure_while_clearing_up_does_not_fail_the_frame(self):
		replace, unlink = Path.replace, Path.unlink

		def busy(real):
			def call(path, *a, **kw):
				if re.search(r"\.png\.[0-9a-f]{32}$", path.name):
					raise PermissionError(13, "in use")
				return real(path, *a, **kw)
			return call
		for name in ("new", "known"):  # (a frame the pool hasn't got yet, and one it has)
			if name == "known":
				self.render("before")
			with self.subTest(name), mock.patch.object(Path, "replace", busy(replace)), mock.patch.object(Path, "unlink", busy(unlink)), \
					mock.patch("sys.stderr") as said:
				frame = self.render(name)
				self.assertIn("is left behind", "".join(c.args[0] for c in said.write.call_args_list))
			with self.subTest(name):
				(held,) = self.pooled()
				self.assertEqual((os.stat(frame).st_nlink, frame.samefile(held)), (1, False))
				self.assertEqual(hashlib.sha256(frame.read_bytes()).hexdigest(), held.stem)
				self.assertTrue(board.read_given(frame.with_suffix(".given.json"))["script"])
				for left in frame.parent.glob("*.png.*"):
					left.unlink()
				self.assertTrue(self.render(name, again=1).samefile(held))
				self.assert_whole((frame, held.read_bytes()))

	@unittest.skipUnless(os.name == "nt", "a limit of Windows' file system")
	def test_a_frame_with_all_the_names_a_file_can_have_stays_whole(self):
		one = self.render("one")
		(held,), many = self.pooled(), self.root / "many"
		many.mkdir()
		for n in range(1024 - os.stat(held).st_nlink):
			os.link(held, many / str(n))
		with mock.patch("sys.stderr"):
			alone = self.render("one-more")
		self.assertFalse(alone.samefile(held))
		self.assertEqual(alone.read_bytes(), one.read_bytes())
		self.assert_whole((one, one.read_bytes()))


class Score(unittest.TestCase):
	"""score_case on made-up takes: a grey frame with a lighter square, and what is done to r-object's."""

	def score(self, change=None, takes=2, settled=True, other=None, material=None, flat=None, unverified=None, scene=None, errors=None, proof=None):
		import numpy as np
		from PIL import Image
		case = {"group": "shapes", "name": "block", "key": "k" * 24, "size": [320, 180], "quality": 21}
		if material:
			case["context"] = {"world": [{"props": [["Material", {"$e": f"Enum.Material.{material}"}]]}]}
		base = np.full((180, 320, 3), 120, dtype=np.uint8)
		base[60:120, 100:200] = 200
		plain = base.copy()
		if scene:
			base = scene(base.copy())
		with tempfile.TemporaryDirectory() as folder:
			root = Path(folder)
			refs = root / "refs" / "made-up" / case["key"]
			refs.mkdir(parents=True)
			for n in range(1, takes + 1):
				frame = base if n == 1 or other is None else other(base.copy())
				Image.fromarray(frame).save(refs / f"take-{n}.webp", lossless=True)
				(refs / f"take-{n}.json").write_text(json.dumps({"settled": settled, **({"materials_unverified": unverified} if unverified else {}),
					**({"materials_unverified": proof[n - 1]} if proof and proof[n - 1] is not None else {})}))
			(root / "run" / "shapes").mkdir(parents=True)
			mine = base.copy()
			Image.fromarray(change(mine) if change else mine).save(root / "run" / "shapes" / f"{case['key']}.png")
			if errors:
				(root / "run" / "shapes" / f"{case['key']}.errors.json").write_text(json.dumps(errors))
			if flat is not None:
				Image.fromarray(flat(base.copy(), plain.copy())).save(root / "run" / "shapes" / f"{case['key']}-flat.png")
			with mock.patch.object(board, "CACHE", root), mock.patch.object(board, "CLIENT", {"id": "made-up"}):
				return board.score_case(case, root / "run")

	def test_the_same_picture_matches(self):
		self.assertEqual(self.score()["status"], "matches")

	def test_a_missing_square_and_a_small_shade_everywhere_differ(self):
		def gone(frame):
			frame[60:120, 100:200] = 120
			return frame

		self.assertEqual(self.score(gone)["status"], "differs")
		shade = self.score(lambda frame: frame + 3)
		self.assertEqual((shade["status"], shade["near"], shade["tiles"]["far"] > 0), ("differs", True, True))

	def test_a_scene_without_two_settled_takes_is_not_scored(self):
		self.assertEqual(self.score(takes=1)["status"], "uncaptured")
		self.assertEqual(self.score(settled=False)["status"], "unsettled")

	def test_untextured_takes_of_different_things_are_not_measured(self):
		import numpy as np
		noise = np.random.default_rng(1).integers(0, 256, (180, 320, 3), dtype=np.uint8)
		self.assertEqual(self.score(other=lambda frame: noise)["status"], "varies")

	def test_a_varying_scene_that_also_differs_elsewhere_says_so(self):
		def moved(frame):
			frame[60:120, 100:200] = 120
			frame[60:120, 180:280] = 200
			return frame

		def elsewhere(shade):
			def change(frame):
				frame[60:120, 100:200] = 120
				frame[60:120, 20:90] = 200
				frame[130:, :] += shade
				return frame
			return change
		# r-object puts the square at a third place: that alone proves nothing, one level more on the ground below does
		placed = self.score(change=elsewhere(0), other=moved)
		self.assertEqual((placed["status"], placed["rest"]["crowded"], placed["rest"]["far"]), ("varies", 0, 0))
		shaded = self.score(change=elsewhere(2), other=moved)
		self.assertEqual(shaded["status"], "differs")
		self.assertGreater(shaded["rest"]["crowded"] + shaded["rest"]["far"], 0)
		self.assertIn("outside those pixels too", shaded["reason"])

	def test_a_varying_scene_drawn_without_what_varies_says_so(self):
		def stripes(at):
			def change(frame):
				frame[60:120, 100:220] = 120
				frame[60:120, at:at + 60:4] = 220
				frame[60:120, at + 1:at + 60:4] = 220
				return frame
			return change

		def bare(frame):
			frame[60:120, 100:220] = 120
			return frame
		# the client puts the stripes at a new place in each session: r-object may put them at a third, but not leave them out
		placed = self.score(scene=stripes(100), change=stripes(130), other=stripes(160))
		self.assertNotIn("outside", placed["rest"]["detail"])
		self.assertEqual(placed["status"], "varies")
		without = self.score(scene=stripes(100), change=bare, other=stripes(160))
		self.assertEqual((without["status"], without["rest"]["detail"]["outside"]), ("varies", True), "kept beside it: it is no miss where the takes agree")

	def night(self, *skies, sessions=None, change=None):
		"""The verdict of a night scene: `skies` the client's takes and then r-object's frame, each a frame or what night_sky makes one of."""
		from PIL import Image
		case = {"group": "sky", "name": "night", "key": "n" * 24, "size": [320, 180], "quality": 21}
		frames = [night_sky(**s) if isinstance(s, dict) else s for s in skies]
		if change:
			frames[-1] = change(frames[-1])
		with tempfile.TemporaryDirectory() as folder:
			root = Path(folder)
			made_up_takes(root, case, frames[:-1], sessions or [f"s{n}" for n in range(1, len(frames))])
			(root / "run" / "sky").mkdir(parents=True)
			Image.fromarray(frames[-1]).save(root / "run" / "sky" / f"{case['key']}.png")
			with mock.patch.object(board, "CACHE", root), mock.patch.object(board, "CLIENT", {"id": "made-up"}):
				return board.score_case(case, root / "run")

	def test_a_night_scene_with_its_stars_elsewhere_matches(self):
		got = self.night({"seed": 1}, {"seed": 2}, {"seed": 3})
		self.assertEqual(got["status"], "matches", got)
		self.assertEqual((got["stars"]["r_object"], got["stars"]["takes"]), (120, [120, 120]))

	def test_a_night_scene_with_other_stars_differs_and_says_how(self):
		for other, how in (({"stars": 0}, "how many there are"), ({"stars": 260}, "how many there are"), ({"height": 40}, "how many are dim"),
				({"where": lambda y, x: x < 160}, "how many lie to the left"), ({"where": lambda y, x: y > 60}, "how many lie at the top"),
				({"wide": True}, "how large they are")):
			got = self.night({"seed": 1}, {"seed": 2}, {"seed": 3, **other})
			self.assertEqual((got["status"], got.get("near")), ("differs", False), (other, got))
			self.assertRegex(got["reason"], f"^r-object's stars differ from the client's in .*{how}")

	def test_a_night_scene_that_misses_between_its_stars_differs_whatever_they_are(self):
		def floor(frame):
			frame[150:170, 100:200] = 90
			return frame
		got = self.night({"seed": 1}, {"seed": 2}, {"seed": 3}, change=floor)
		self.assertEqual(got["status"], "differs")
		self.assertGreater(got["tiles"]["crowded"], 0)
		self.assertNotIn("reason", got)

	def test_a_night_scene_with_few_stars_or_one_session_is_listed_apart(self):
		few = self.night(*({"seed": n, "stars": 14} for n in (1, 2, 3)))
		self.assertEqual((few["status"], few["reason"]), ("excluded", "too few stars in view to tell a wrong sky from chance"))
		self.assertEqual(self.night({"seed": 1}, {"seed": 2}, {"seed": 3}, sessions=["s1", "s1"])["status"], "excluded")

	def test_a_point_every_take_has_at_one_pixel_is_no_star(self):
		import numpy as np
		lamps = np.full((180, 320, 3), 10, dtype=np.uint8)
		lamps[20:140:12, 20:300:12] = 90
		self.assertEqual(self.night(lamps, lamps, lamps)["status"], "matches")
		self.assertEqual(self.night(lamps, lamps, np.roll(lamps, 5, axis=1))["status"], "differs")

	def test_a_material_variant_with_its_own_texture_places_textures(self):
		variant = {"class": "MaterialVariant", "props": [["Name", "V"], ["ColorMap", "rbxassetid://1"]]}
		part = {"class": "Part", "props": [["Material", {"$e": "Material.Plastic"}], ["MaterialVariant", "V"]]}
		self.assertTrue(board.places_textures({"context": {"world": [variant, part]}}))
		self.assertFalse(board.places_textures({"context": {"world": [dict(variant, props=[["Name", "V"]]), part]}}))
		self.assertFalse(board.places_textures({"context": {"world": [part]}}))

	def test_textured_takes_that_disagree_on_detail_are_set_apart(self):
		import numpy as np
		noise = np.random.default_rng(1).integers(0, 256, (180, 320, 3), dtype=np.uint8)
		apart = self.score(other=lambda frame: noise, material="Concrete")
		self.assertEqual((apart["status"], len(apart["takesDetail"])), ("excluded", 2))
		self.assertIn("load not confirmed", self.score(takes=1, material="Concrete")["reason"])

	def test_textured_takes_count_as_loaded_only_above_the_untextured_render(self):
		import numpy as np
		grain = np.random.default_rng(2).integers(150, 251, (60, 100, 1), dtype=np.uint8)

		def textured(frame):
			frame[60:120, 100:200] = grain
			return frame

		untextured = lambda drawn, plain: plain
		self.assertEqual(self.score(scene=textured, material="Concrete", flat=untextured)["status"], "matches", "loaded takes")
		def duller(drawn, plain):
			plain[60:120, 100:200] = 206  # (as flat as the takes, a shade off)
			return plain

		# (takes as flat as the untextured render may lack its textures: the scene isn't measured, matching or not)
		flat_match = self.score(material="Concrete", flat=duller)
		self.assertEqual((flat_match["status"], "little more" in flat_match["reason"]), ("unchecked", True))
		flat_miss = self.score(change=textured, material="Concrete", flat=untextured)
		self.assertEqual((flat_miss["status"], "little more" in flat_miss["reason"], "near" in flat_miss), ("unchecked", True, False))
		self.assertGreater(flat_miss["pastShare"], 0, "what was measured of the picture stays")
		self.assertIn("too little", self.score(material="Concrete", flat=lambda drawn, plain: drawn)["reason"])
		self.assertIn("cannot be checked", self.score(material="Concrete")["reason"], "no floor drawn: a match may not stand")

	def test_a_miss_drawn_after_its_script_stopped_says_so(self):
		stopped = self.score(lambda frame: frame + 3, errors=["The current thread cannot write 'SmoothingAngle'"])
		self.assertEqual(stopped["status"], "differs")
		self.assertIn("script stopped before the scene was finished: The current thread cannot write 'SmoothingAngle'", stopped["reason"])
		self.assertNotIn("reason", self.score(lambda frame: frame + 3), "a plain picture miss has no such reason")

	def test_a_scene_drawing_an_unchecked_material_variant_is_not_measured(self):
		with mock.patch.object(board, "VARIANTS_UNVERIFIED", {"k" * 24}):
			self.assertEqual(self.score()["status"], "unchecked")
			miss = self.score(lambda frame: frame + 3)
			self.assertEqual((miss["status"], miss["variantTextureLoad"]), ("unchecked", "unverified"))
			stopped = self.score(lambda frame: frame + 3, errors=["no such member"])
			self.assertEqual(stopped["status"], "differs", "a miss of r-object's own, whatever the takes show")
		self.assertEqual(self.score()["status"], "matches")

	def test_a_texture_pack_scene_is_scored_from_its_checked_takes_only(self):
		import numpy as np
		from PIL import Image
		case = {"group": "shapes", "name": "block", "key": "k" * 24, "size": [320, 180], "quality": 21,
			"context": {"world": [{"props": [["Material", {"$e": "Enum.Material.Wood"}]]}]}}
		flat = np.full((180, 320, 3), 120, dtype=np.uint8)
		textured = np.random.default_rng(3).integers(60, 200, (180, 320, 3), dtype=np.uint8)
		with tempfile.TemporaryDirectory() as folder:
			root = Path(folder)
			other = np.random.default_rng(4).integers(60, 200, (180, 320, 3), dtype=np.uint8)
			old, checked, studio = (root / "refs" / name / case["key"] for name in ("made-up", "checked", "studio-edit"))
			for where, n, frame in ((old, 1, flat), (checked, 1, textured), (checked, 2, textured), (studio, 1, other), (studio, 2, other)):
				where.mkdir(parents=True, exist_ok=True)
				Image.fromarray(frame).save(where / f"take-{n}.webp", lossless=True)
				(where / f"take-{n}.json").write_text(json.dumps({"settled": True, **({"materials_unverified": []} if where == studio else {})}))
			(root / "run" / "shapes").mkdir(parents=True)

			def score(drawn, listed, refs=None):
				Image.fromarray(drawn).save(root / "run" / "shapes" / f"{case['key']}.png")
				with mock.patch.object(board, "CACHE", root), mock.patch.object(board, "CLIENT", {"id": "made-up"}), \
						mock.patch.object(board, "CHECKED_TAKES", {case["key"]: [str(t) for t in listed]}), mock.patch.object(board, "REFS_FROM", refs or {}):
					return board.score_case(case, root / "run")

			one = [checked / "take-1.webp"]
			two = [*one, checked / "take-2.webp"]
			# (one old unverified take and one checked take: no second take is borrowed from the old one, whatever r-object drew)
			for drawn in (flat, textured):
				waits = score(drawn, one)
				self.assertEqual((waits["status"], waits["reason"], waits["takes"]), ("unchecked", "not recorded with checked textures", 1))
				self.assertEqual(score(drawn, [])["status"], "unchecked")
			# (two checked takes score it, and the old flat take plays no part; their logs stand in for the untextured floor)
			self.assertEqual(score(textured, two)["status"], "matches")
			miss = score(flat, two)
			self.assertEqual((miss["status"], miss["takes"]), ("differs", 2))
			# (an ordinary Studio's takes, whose own record shows the textures loaded, count without the recorder's checked ones)
			studio_refs = {case["key"]: {"id": "studio-edit"}}
			self.assertEqual(score(textured, [], studio_refs)["status"], "differs")
			self.assertEqual(score(textured, two, studio_refs)["status"], "differs")

	def test_takes_whose_own_record_shows_their_textures_loaded_need_no_floor(self):
		# (an empty list is proof; a missing one, or one take without it, is not: no floor is drawn here, so those aren't measured)
		self.assertEqual(self.score(material="Wood", proof=[[], []])["status"], "matches")
		miss = self.score(lambda frame: frame + 30, material="Wood", proof=[[], []])
		self.assertEqual((miss["status"], miss["texturesProven"]), ("differs", True))
		for proof in ([[], None], [None, None], [[], ["Wood"]]):
			self.assertEqual(self.score(material="Wood", proof=proof)["status"], "unchecked", proof)
		with mock.patch.object(board, "VARIANTS_UNVERIFIED", {"k" * 24}):
			self.assertEqual(self.score(material="Wood", proof=[[], []])["status"], "unchecked", "a variant's images are not covered")

	def test_takes_listing_unverified_materials_must_pass_the_loaded_check(self):
		self.assertEqual(self.score(unverified=["Wood"])["status"], "unchecked", "a material the recorder could not verify, no floor")
		self.assertEqual(self.score()["status"], "matches")

	def test_the_untextured_floor_keeps_the_scene_but_its_textures(self):
		variant = {"class": "MaterialVariant", "props": [["Name", "V"], ["ColorMap", "rbxassetid://1"]], "parent": "MaterialService"}
		wood = {"class": "Part", "props": [["Material", {"$e": "Material.Wood"}], ["MaterialVariant", "V"], ["Size", 1]]}
		neon = {"class": "Part", "props": [["Material", {"$e": "Material.Neon"}]]}
		case = {"key": "k", "context": {"world": [variant, wood, neon], "services": [["MaterialService", "Use2022Materials", True],
			["MaterialService", "WoodName", "V"]]}}
		flat = board.flat_case(case)
		self.assertEqual((flat["key"], flat["draw_key"]), ("k", "k-flat"))
		self.assertEqual(flat["context"]["world"], [{"class": "Part", "props": [["Material", {"$e": "Material.SmoothPlastic"}], ["Size", 1]]}, neon])
		self.assertEqual(flat["context"]["services"], [["MaterialService", "Use2022Materials", True]])
		self.assertFalse(board.places_textures(flat))


class NightColumn(unittest.TestCase):
	"""A night scene has one verdict: the night column repeats what the scenes say, and a board where it does not is refused."""
	RESULTS = [{"group": "sky", "name": n, "key": n, "status": s, **({"reason": r} if r else {})} for n, s, r in (
		("a", "matches", None), ("b", "differs", "r-object's stars differ from the client's in how large they are"),
		("c", "excluded", "too few stars in view to tell a wrong sky from chance"), ("d", "unchecked", board.UNCHECKED), ("day", "matches", None))]

	def board(self):
		column = board.night_column(self.RESULTS, {("sky", n) for n in "abcd"})
		return {"measured": "2026-12-23T00:00:00Z", "cases": [dict(r) for r in self.RESULTS], "columns": [column]}

	def test_it_holds_the_night_scenes_with_their_own_verdicts(self):
		got = self.board()
		self.assertEqual([(c["name"], c["status"]) for c in got["columns"][0]["cases"]], [("a", "matches"), ("b", "differs"), ("c", "excluded"), ("d", "unchecked")])
		self.assertEqual(board.night_disagreements(got), [])

	def test_a_second_verdict_is_found(self):
		for change in ({"status": "differs"}, {"reason": "another"}):
			got = self.board()
			got["columns"][0]["cases"][0].update(change)
			self.assertEqual(board.night_disagreements(got), ["sky/a"])
		got = self.board()
		got["cases"] = got["cases"][1:]
		self.assertEqual(board.night_disagreements(got), ["sky/a"])

	def test_the_check_ci_runs_refuses_it(self):
		got = self.board()
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(board, "HERE", Path(folder)), contextlib.redirect_stdout(io.StringIO()):
			(Path(folder) / "board.json").write_text(json.dumps(got))
			board.cmd_check(None)
			got["columns"][0]["cases"][1]["status"] = "matches"
			(Path(folder) / "board.json").write_text(json.dumps(got))
			with self.assertRaisesRegex(SystemExit, "sky/b"):
				board.cmd_check(None)


class MovingTextures(unittest.TestCase):
	"""textures.py on a made-up client: a 3-stud block whose front shows a made-up texture, anew in every picture, and pictures that get it wrong."""

	SIZE, CELLS, PLACES = (640, 360), 256, [.11, .235, .42, .61, .8, .93]

	@classmethod
	def setUpClass(cls):
		import numpy as np
		import textures
		from PIL import Image
		cls.np, cls.textures = np, textures
		cls.folder = tempfile.TemporaryDirectory()
		cls.addClassCleanup(cls.folder.cleanup)
		rng = np.random.default_rng(5)
		freq = np.hypot(*np.meshgrid(np.fft.fftfreq(cls.CELLS), np.fft.fftfreq(cls.CELLS))) * cls.CELLS

		def noise():        # (runs on at its edges; detail at every size a picture of the block can show)
			a = np.fft.ifft2(np.fft.fft2(rng.standard_normal((cls.CELLS, cls.CELLS))) * np.exp(-(freq / 60) ** 2) * (freq > 4)).real
			return a / a.std()
		cls.colour, cls.slope = noise(), noise()
		files = {}
		for name, a in (("1", np.stack([.5 + .1 * cls.colour] * 3, -1)), ("2", np.stack([.5 + .1 * cls.slope, .5 + .1 * noise(), np.ones_like(freq)], -1)),
				("3", np.stack([.5 + .1 * noise()] * 3, -1))):
			files[name] = Path(cls.folder.name) / f"{name}.png"
			Image.fromarray((a.clip(0, 1) * 255).round().astype(np.uint8)).save(files[name])
		cls.images = textures.Images({"2022": {"Granite": ["1", "2", "3"]}, "old": {}}, files)
		cls.case = {"group": "shapes", "name": "block", "key": "t" * 24, "size": list(cls.SIZE), "quality": 21,
			"camera": {"eye": [1.2, .9, -6], "target": [0, 0, 0], "fov": 50},
			"context": {"world": [{"class": "Part", "props": [["Material", {"$e": "Material.Granite"}], ["Size", {"$v3": [3, 3, 3]}], ["CFrame", {"$cf": [0, 0, 0]}]]}]}}
		cls.TABLE, table = textures.TABLE, mock.patch.object(textures, "TABLE", np.array(cls.PLACES) / 3)
		table.start()
		cls.addClassCleanup(table.stop)
		cls.scene = textures.Scene(cls.case, cls.images)
		cls.client = [cls.picture(rng.choice(cls.PLACES, 2), seed=n) for n in range(6)]
		cls.spread = textures.spreads([cls.scene.numbers(p)[0] for p in cls.client])

	@classmethod
	def picture(cls, at, seed=9, wrong=None):
		"""The block with its texture placed at `at` (tiles, from the front's top left corner), on grey."""
		np = cls.np
		w, h = cls.SIZE
		eye = np.array(cls.case["camera"]["eye"], float)
		ahead = -eye / np.linalg.norm(eye)
		right = np.cross(ahead, [0, 1, 0])
		right /= np.linalg.norm(right)
		f = h / 2 / math.tan(math.radians(25))
		ys, xs = np.mgrid[0:h, 0:w]
		ray = ahead + ((xs + .5 - w / 2) / f)[..., None] * right - ((ys + .5 - h / 2) / f)[..., None] * np.cross(right, ahead)
		out = np.full((h, w, 3), 110.)
		# (the sides that show: the front at z -1.5, the right at x 1.5, the top at y 1.5; only the front has a pattern a small picture can judge)
		for axis, to, light in ((0, 1.5, 90), (1, 1.5, 170), (2, -1.5, 140)):
			p = eye + ray * ((to - eye[axis]) / ray[..., axis])[..., None]
			on = np.delete(np.abs(p) <= 1.5, axis, -1).all(-1)
			across, down = {0: (1.5 - p[..., 2], 1.5 - p[..., 1]), 1: (1.5 - p[..., 0], 1.5 - p[..., 2]), 2: (1.5 - p[..., 0], 1.5 - p[..., 1])}[axis]
			if wrong == "turned":
				across, down = down, 3 - across
			elif wrong in ("larger", "smaller"):
				k = {"larger": .8, "smaller": 1.25}[wrong]
				across, down = across * k, down * k
			u, v = across / 8 + at[0], down / 8 + at[1]
			if wrong == "half shifted":
				u = np.where(across > 1.5, u + .07, u)
			pattern = 0 if wrong == "flat" else .1 * cls.read(cls.colour, u, v) + .04 * cls.read(cls.slope, u, v)
			out[on] = (light * (1 + pattern))[on, None] if wrong != "flat" else light
		return (out * (1 + .01 * np.random.default_rng(seed).uniform(-1, 1))).round().clip(0, 255).astype(np.uint8)

	@classmethod
	def read(cls, a, u, v):
		np = cls.np
		x, y = u * cls.CELLS - .5, v * cls.CELLS - .5
		i, j = np.floor(x).astype(int), np.floor(y).astype(int)
		s, t = x - i, y - j
		g = lambda q, r: a[r % cls.CELLS, q % cls.CELLS]
		return (g(i, j) * (1 - s) + g(i + 1, j) * s) * (1 - t) + (g(i, j + 1) * (1 - s) + g(i + 1, j + 1) * s) * t

	def off(self, picture):
		away = self.textures.away(self.spread, self.scene.numbers(picture)[0])
		return {f for f, (z, _) in away.items() if z > self.textures.LIMITS[f]}

	def test_the_texture_in_another_of_its_places_is_no_difference(self):
		self.assertEqual(self.off(self.picture((.42, .11))), set())
		figures, places = self.scene.numbers(self.client[0])
		self.assertGreater(figures["0.5.share"], .8)
		self.assertIn(places[0][0], self.PLACES)

	def test_a_texture_shifted_turned_scaled_or_flat_differs(self):
		for wrong in ("half shifted", "turned", "larger", "smaller", "flat"):
			self.assertIn("share", self.off(self.picture((.42, .11), wrong=wrong)), wrong)
		self.assertIn("share", self.off(self.picture((.47, .11))), "a place the client never uses")
		self.assertIn("tone", self.off((self.picture((.42, .11)) * .6).astype("uint8")), "a much darker picture")
		self.assertIn("light", self.off((self.picture((.42, .11)) * .95).astype("uint8")), "a slightly darker one")

	def test_the_start_goes_by_the_mean_of_a_parts_sides(self):
		thin = json.loads(json.dumps(self.case))
		thin["context"]["world"][0]["props"][1:] = [["Size", {"$v3": [3, 3, 1.5]}], ["CFrame", {"$cf": [0, 0, -.75]}]]      # (the same front)
		with mock.patch.object(self.textures, "TABLE", self.np.array(self.PLACES) / 2.5):
			at = self.textures.Scene(thin, self.images).numbers(self.picture((.42, .11)))[1][0]
		self.assertLess(max(abs(at[0] - .42), abs(at[1] - .11)), .002)

	def test_a_part_is_turned_about_x_then_y(self):
		at = self.textures._turn(90, 90, 0) @ [0, 0, 1]      # (its own Y first takes Z to X, which X leaves; the other way round it would end up down)
		self.assertTrue(self.np.allclose(at, [1, 0, 0]), at)

	def test_the_table_has_64_numbers_within_a_studs_and_a_half(self):
		self.assertEqual(len(set(self.TABLE)), 64)
		self.assertLess(abs(self.TABLE).max(), 1.5)

	def test_the_listed_ids_are_the_materials_pages(self):
		listed = self.textures.listed_images()
		self.assertEqual(listed["2022"]["Wood"], ["9920625290", "9439641376", "9439648605"])
		self.assertEqual((listed["old"]["Wood"][0], listed["old"]["Rubber"]), ("7547190453", listed["2022"]["Rubber"]))
		self.assertNotIn("Glass", listed["2022"])

	def test_the_board_judges_the_parts_by_their_figures_and_the_rest_by_the_pixels(self):
		from PIL import Image
		c = self.case
		ground = lambda frame: self.np.where(self.np.arange(self.SIZE[1])[:, None, None] < 20, 150, frame).astype("uint8")
		with tempfile.TemporaryDirectory() as folder:
			root = Path(folder)
			made_up_takes(root, c, [self.client[1], self.client[2]])
			(root / "run" / "shapes").mkdir(parents=True)

			def score(frame):
				Image.fromarray(frame).save(root / "run" / "shapes" / f"{c['key']}.png")
				known = {"scenes": {c["key"]: {"pictures": 6, "spread": self.spread}}, "images": self.images}
				with mock.patch.object(board, "CACHE", root), mock.patch.object(board, "CLIENT", {"id": "made-up"}), mock.patch.object(board, "TEXTURES", known):
					return board.score_case(c, root / "run")

			right = score(self.picture((.61, .8)))
			self.assertEqual((right["status"], right["textures"]["outside"]), ("matches", []))
			with mock.patch.object(board, "stars_of", return_value=None) as stars_of:
				score(self.picture((.61, .8)))
			self.assertEqual([int(f[self.scene.mask].max()) for f in stars_of.call_args.args[0]], [0, 0], "a texture's flecks are not looked at as stars")
			turned = score(self.picture((.61, .8), wrong="turned"))
			self.assertEqual((turned["status"], turned["near"]), ("differs", False))
			self.assertIn("on its textured parts, the pattern isn't the material's texture", turned["reason"])
			sky = score(ground(self.picture((.61, .8))))
			self.assertEqual((sky["status"], sky["textures"]["outside"]), ("differs", []), "a miss off the textured parts is the pixels' to find")
			with mock.patch.object(self.textures, "FAINT", {("2022", c["name"])}):
				proven = {c["key"]: [str(root / "refs" / "made-up" / c["key"] / f"take-{n}.webp") for n in (1, 2)]}
				for checked in ({}, proven):      # (takes whose own logs show the textures loaded change nothing here)
					with mock.patch.object(board, "CHECKED_TAKES", checked):
						faint = score(self.picture((.61, .8)))
					self.assertEqual((faint["status"], faint["reason"]), ("excluded", "its texture shows too faintly for the rule to tell a wrong one"))
				self.assertEqual(score(self.picture((.61, .8), wrong="turned"))["status"], "differs")


class Classes(unittest.TestCase):
	"""classes.py on a made-up frame: sky above a floor (part 1) with a block (part 2) on it, each class wrong in a patch."""

	def frames(self):
		import numpy as np
		base = np.full((180, 320, 3), 150, dtype=np.int16)
		ids = np.ones((180, 320), dtype=np.int64)
		ids[:60] = 0
		ids[80:140, 100:160] = 2
		r = base.copy()
		patches = {"sun shadow": (slice(150, 170), slice(200, 260), -10), "AO": (slice(141, 147), slice(100, 160), -10),
			"open floor": (slice(100, 110), slice(250, 300), 5), "sky": (slice(10, 20), slice(10, 50), 5),
			"part faces": (slice(100, 110), slice(120, 140), 5)}
		for ys, xs, step in patches.values():
			r[ys, xs] += step
		noshadow, noao = r.copy(), r.copy()
		ys, xs, _ = patches["sun shadow"]
		noshadow[ys, xs] = base[ys, xs]
		ys, xs, _ = patches["AO"]
		noao[ys, xs] = base[ys, xs]
		return base, r, noshadow, noao, ids, patches

	def test_each_patch_takes_its_class(self):
		import classes
		base, r, noshadow, noao, ids, patches = self.frames()
		cls = classes.classify(r, noshadow, noao, ids, {1})
		for name, (ys, xs, _) in patches.items():
			self.assertEqual(int(cls[ys, xs][2, 2]), classes.CLASSES.index(name), name)
		self.assertEqual(int(cls[80, 130]), classes.CLASSES.index("part edges"))
		# (the floor beside a part stays the floor's; the sky's row at the horizon is the floor's silhouette)
		self.assertEqual(int(cls[79, 130]), classes.CLASSES.index("open floor"))
		self.assertEqual(int(cls[59, 130]), classes.CLASSES.index("part edges"))

	def test_the_oracle_names_the_class_that_keeps_a_scene_from_matching(self):
		import numpy as np
		import classes
		base, r, noshadow, noao, ids, patches = self.frames()
		cls = classes.classify(r, noshadow, noao, ids, {1})
		case = {"group": "shapes", "name": "block", "key": "c" * 24, "size": [320, 180], "quality": 21}
		with tempfile.TemporaryDirectory() as folder:
			root = Path(folder)
			made_up_takes(root, case, [base.astype(np.uint8)] * 2)
			with mock.patch.object(board, "CACHE", root), mock.patch.object(board, "CLIENT", {"id": "made-up"}):
				self.assertEqual(classes.judge(case, r, root / "run"), "differs")
				past = classes.past_mask([base, base], r)
				alone, blocks = classes.oracle(case, [base, base], r, cls, past, root / "scratch")
				self.assertFalse(any(alone.values()))
				self.assertEqual({name for name, b in blocks.items() if b}, set(patches))
				only_shadow = base.copy()
				ys, xs, step = patches["sun shadow"]
				only_shadow[ys, xs] += step
				past = classes.past_mask([base, base], only_shadow)
				alone, blocks = classes.oracle(case, [base, base], only_shadow, cls, past, root / "scratch")
				self.assertEqual((alone["sun shadow"], blocks["sun shadow"], blocks["AO"]), (True, True, False))


class Loop(unittest.TestCase):
	"""loop.py holds a frame to the board's rule: what it says is what score_case says."""


	def scene(self, takes, frame, material=None):
		"""(loop's row, score_case's result) of a made-up scene."""
		import numpy as np
		import loop
		case = {"group": "shapes", "name": "block", "key": "l" * 24, "size": [takes[0].shape[1], takes[0].shape[0]], "quality": 21}
		if material:
			case["context"] = {"world": [{"props": [["Material", {"$e": f"Enum.Material.{material}"}]]}]}
		with tempfile.TemporaryDirectory() as folder:
			root = Path(folder)
			made_up_takes(root, case, takes)
			loop.write_picture(root / "run", case, loop.planes(frame))
			with mock.patch.object(board, "CACHE", root), mock.patch.object(board, "CLIENT", {"id": "made-up"}):
				ref = loop.reference(case)
				loop.save(root / "kept.npz", **ref)
				row, past, fits = loop.held(loop.load(root / "kept.npz"), loop.planes(frame))
				# (a frame held again with the fits of another one says the same)
				other = np.ascontiguousarray(loop.planes(np.roll(frame, 1, axis=0)))
				kept = loop.held(ref, other)[2]
				self.assertEqual(loop.held(ref, loop.planes(frame), (other, kept) if kept else None)[0], row)
				with mock.patch.object(board, "needs_loaded_check", lambda *_: False):
					theirs = board.score_case(case, root / "run")
		self.assertEqual(int(past.sum()), row["past"])
		return row, theirs

	def test_a_night_scene_is_held_as_on_the_board(self):
		takes = [night_sky(1), night_sky(2)]
		floor = night_sky(3)
		floor[150:170, 100:200] = 90
		for frame, status in ((night_sky(3), "matches"), (night_sky(3, stars=260), "differs"), (night_sky(3, wide=True), "differs"), (floor, "differs")):
			row, theirs = self.scene(takes, frame)
			self.assertEqual((row["how"], row["status"], row["past"]), ("night", status, theirs["pastPixels"]))
			self.assertEqual((theirs["status"], theirs.get("reason")), (status, row.get("why")))
		few = [night_sky(n, stars=14) for n in (1, 2, 3)]
		row, theirs = self.scene(few[:2], few[2])
		self.assertEqual((row["status"], row["why"]), ("excluded", theirs["reason"]))

	def test_a_scene_whose_script_stopped_is_an_error_as_on_the_board(self):
		import loop
		with tempfile.TemporaryDirectory() as folder:
			home = Path(folder)
			(home / "scripts").mkdir()
			script = home / "scripts" / "s.luau"
			script.write_text("", encoding="utf-8")
			job = {"views": []}
			with mock.patch.object(loop, "HOME", home), mock.patch.object(loop, "command", lambda *_: ([None, None, str(script)], {"R_OBJECT_R_ENGINE": "."})), \
					mock.patch.object(loop, "job_of", lambda *_: (job, {"seconds": 1.0, "mode": "edit"})):
				def record(line, **_):
					out = Path(line[line.index("--out") + 1])
					(out / "playback.json").write_text("{}")
					(out / "events.json").write_text(json.dumps({"output": [{"kind": "print", "message": "a"}, *said]}))
					return mock.Mock(returncode=1, stderr="")
				with mock.patch.object(loop.subprocess, "run", side_effect=record) as run:
					said = [{"kind": "error", "message": "main:3: no such part"}]
					for _ in range(2):  # (recorded, then found recorded)
						self.assertEqual(loop.scene_job({"key": "k"}), (job, "r-object's script stopped before the scene was finished: main:3: no such part"))
					said = []
					self.assertEqual(loop.scene_job({"key": "other"}), (job, None))
				self.assertEqual(run.call_count, 2)

	def test_a_run_that_was_stopped_goes_on_with_what_it_found(self):
		import loop
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)):
			first = loop.Kept("check", {"x": 1})
			first.add("a", {"past": 3, "mean": [0.125, 1.5]})
			first.file.write(b'["b", {"past": 4')  # (stopped in the middle of a line)
			first.file.close()
			again = loop.Kept("check", {"x": 1})
			self.assertEqual(again.found, {"a": {"past": 3, "mean": [0.125, 1.5]}})
			again.add("b", {"past": 5})
			again.file.close()
			self.assertEqual(loop.Kept("check", {"x": 1}).found["b"], {"past": 5})
			self.assertEqual(loop.Kept("check", {"x": 2}).found, {})  # (about something else)
			done = loop.Kept("check", {"x": 1})
			done.end()
			self.assertEqual(loop.Kept("check", {"x": 1}).found, {})  # (finished: the next one begins anew)

	def test_every_run_starts_from_the_state_the_baselines_had(self):
		import loop
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)):
			kept = Path(folder) / "bases" / "b" / "state"
			files = {"guis/r/a.gui": b"as main drew it", "textures/t": b"texels", "assets/x/y": b"asset", "gpu.json": b"{}"}
			for name, held in {**files, "services/s.json": b"another process", "guis/r/work/w": b"scratch"}.items():
				(kept / name).parent.mkdir(parents=True, exist_ok=True)
				(kept / name).write_bytes(held)

			def there(root):
				return {f.relative_to(root).as_posix(): f.read_bytes() for f in root.rglob("*") if f.is_file()}
			whole = there(kept)
			for _ in range(2):  # (the second run finds what the first found, whatever that one left)
				with loop.state_of(kept) as mine:
					self.assertEqual(loop.STATE[0], mine)
					self.assertEqual(there(mine), files)
					(mine / "guis/r/a.gui").write_bytes(b"drawn anew")
					(mine / "guis/r/b.gui").write_bytes(b"another")
					(mine / "gpu.json").write_bytes(b"[]")
				self.assertFalse(mine.exists())
				self.assertIsNone(loop.STATE[0])
			self.assertEqual(there(kept), whole)
			left = Path(folder) / "states" / "999999999-1"  # (of a process that was killed)
			left.mkdir(parents=True)
			with loop.state_of(kept):
				self.assertFalse(left.exists())

	@contextlib.contextmanager
	def fake_loop(self, draw=lambda jobs: None, held=lambda: 100):
		"""loop.py in a folder of its own, with a drawing process that notes what it is asked for and draws as `draw` says."""
		import loop
		drawn = []

		class Fake:
			def __init__(self, *_):
				self.process = mock.Mock(poll=lambda: None)
				drawn.append("start")

			def draw(self, jobs):
				with loop.CARD:
					drawn.append(len(jobs))
					return draw(jobs) or [{"views": []} for _ in jobs]

			def stop(self):
				drawn.append("stop")
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)), mock.patch.object(loop, "Drawer", Fake), \
				mock.patch.object(loop, "turn", lambda: contextlib.nullcontext(0.0)), mock.patch.object(loop, "owner_away", lambda: True), \
				mock.patch.object(loop, "holds", lambda _: (held(), held())), mock.patch.object(loop, "PAUSE", str(Path(folder) / "wanted")), \
				mock.patch.object(loop, "TALK", folder), mock.patch.object(loop, "CARD", loop.Clock()):
			yield loop, Path(folder), drawn

	def test_drawing_asks_for_one_scene_at_a_time_and_starts_anew_when_memory_is_short(self):
		held = [100]
		with self.fake_loop(held=lambda: held[0]) as (loop, _, drawn):
			jobs, found = {str(n): {"views": [{}]} for n in range(2 * loop.GROUP + 1)}, []
			loop.draw_each("exe", jobs, {}, lambda k, _: found.append(k))
			self.assertEqual(drawn, ["start", *[1] * len(jobs), "stop"])
			self.assertEqual(sorted(found), sorted(jobs))
			drawn.clear()
			held[0] = loop.NEAR + 1
			loop.draw_each("exe", jobs, {}, lambda k, _: None)
			self.assertEqual(drawn, ["start", "stop", "start", *[1] * loop.GROUP, "stop", "start", *[1] * loop.GROUP, "stop", "start", 1, "stop"])

	def test_a_run_whose_place_is_wanted_keeps_every_scene_that_was_being_drawn(self):
		for word in ("wanted", "end"):  # (PAUSE's file, and TALK's word)
			asked = []
			with self.fake_loop(draw=lambda jobs: asked.append(Path(jobs[0]["out"]).name) or time.sleep(0.02)) as (loop, folder, drawn):
				found = []

				def use(k, _):
					found.append(k)
					(folder / word).write_text("")
				with self.assertRaises(SystemExit) as end:
					loop.draw_each("exe", {str(n): {"views": [{}]} for n in range(60)}, {}, use)
				self.assertEqual((end.exception.code, drawn[-1]), (75, "stop"))
				self.assertEqual(sorted(found), sorted(asked))
				self.assertTrue(0 < len(found) < 60)

	def test_a_scene_that_fails_is_drawn_once_more(self):
		times = collections.Counter()

		def draw(jobs):
			k = Path(jobs[0]["out"]).name
			times[k] += 1
			return [{"error": "no"}] if k == "3" or k == "5" and times[k] == 1 else None
		with self.fake_loop(draw=lambda jobs: [r if "views" in r else r["error"] for r in draw(jobs) or [{"views": []}]]) as (loop, _, _):
			done, errors, again, _, _ = loop.draw_each("exe", {str(n): {"views": [{}]} for n in range(9)}, {}, lambda k, _: k)
			self.assertEqual((sorted(done), errors, sorted(again)), ([*"01245678"], {"3": "no"}, ["3", "5"]))

	def test_drawing_waits_with_all_it_has_loaded_while_the_owner_needs_the_card(self):
		signs, time_, lock, begun = [], [0.0], threading.Lock(), threading.Event()  # (a clock of its own: a busy PC takes longer over everything)

		def draw(_):  # (a video begins after a few scenes)
			time.sleep(0.02)
			with lock:
				time_[0] += 1 / 64
				if len(drawn) >= 6 and not begun.is_set():
					signs.append(len(drawn))
					(folder / "hold").write_text("")
					begun.set()
		with self.fake_loop(draw=draw) as (loop, folder, drawn), mock.patch.object(loop, "CARD", loop.Clock(lambda: time_[0])):
			def owner():  # (it goes on for long after the last scene is done, and ends)
				begun.wait(60)
				there, quiet = None, 0
				while quiet < 6:
					now = (len(drawn), (folder / "drawing").exists())
					there, quiet = now, quiet + 1 if now == there and not now[1] else 0
					time.sleep(0.05)
				signs[0] = len(drawn) - signs[0] <= int(loop.SMALL["R_OBJECT_SERVICE_JOBS"])  # (only what was being drawn is finished)
				time_[0] += 100
				time.sleep(0.3)
				signs.append(len(drawn) - there[0])
				(folder / "hold").unlink()
			other = threading.Thread(target=owner)
			other.start()
			done = loop.draw_each("exe", {str(n): {"views": [{}]} for n in range(20)}, {}, lambda k, _: k)[0]
			other.join()
			self.assertEqual((signs, len(done)), ([True, 0], 20))
			self.assertEqual((drawn.count("start"), drawn.count("stop")), (1, 1))
			self.assertEqual(loop.CARD.seconds(), 20 / 64)  # (the wait is no drawing)
			self.assertFalse((folder / "drawing").exists())

	def test_time_is_counted_while_scenes_are_drawn_and_none_begins_after_it(self):
		time_, lock = [0.0], threading.Lock()  # (a clock of its own: a busy PC draws fewer scenes in a second)

		def draw(_):
			with lock:
				time_[0] += 1 / 16
		with self.fake_loop(draw=draw) as (loop, _, _), mock.patch.object(loop, "CARD", loop.Clock(lambda: time_[0])):
			time_[0] += 0.5  # (a start takes as long as it takes)
			done, _, _, _, drew = loop.draw_each("exe", {str(n): {"views": [{}]} for n in range(100)}, {}, lambda k, _: k, until=0.25)
			self.assertEqual(drew, len(done) / 16)
			self.assertTrue(5 <= len(done) <= 4 + int(loop.SMALL["R_OBJECT_SERVICE_JOBS"]), len(done))  # (four fill the time, a fifth begins on it, and those beside it)

	def test_a_row_is_taken_again_only_for_the_very_same_drawing(self):
		import loop
		import numpy as np
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)):
			home = Path(folder)
			for name in ("refs", "scenes/a-1", "scenes/b-1", "shaders"):
				(home / name).mkdir(parents=True)
			exe, shader, lights, ref = home / "r-object.exe", home / "shaders" / "sky.wgsl", home / "lights.rbxl", home / "refs" / "a.bin"
			for f in (exe, shader, lights, ref, home / "refs" / "b.bin"):
				f.write_bytes(b"1")
			base = {"name": "main", "made": "today", "refs": {"a": "x", "b": "y"}, "flats": {"a-flat": {"input": str(home / "scenes/a-1/flat.rbxm")}},
				"jobs": {k: {"input": str(home / f"scenes/{k}-1/scene.rbxm"), "lightingFrom": str(lights), "views": [{"width": 4}]} for k in "ab"}}
			change = {"R_OBJECT_SHADER_DIR": str(home / "shaders"), "R_OBJECT_TUNE_AO": "strength=2"}

			def found(base=base, change=change):
				rows = loop.Rows(loop.drawn_with(base, exe, change), loop.marks_of(base, ["a", "b"]))
				rows.end()
				return sorted(rows.found)
			first = loop.Rows(loop.drawn_with(base, exe, change), loop.marks_of(base, ["a", "b"]))
			first.add("a", {"past": 3, "status": "matches"}, frame=np.full((3, 2, 2), 7, dtype=np.uint8))
			first.add("a-flat", None)
			other = loop.Rows(loop.drawn_with(base, exe, change), loop.marks_of(base, ["a", "b"]))  # (beside the first, which is still at it)
			self.assertEqual(other.found, {"a": {"past": 3, "status": "matches"}, "a-flat": None})
			self.assertEqual(other.frame("a").tolist(), np.full((3, 2, 2), 7).tolist())
			other.add("b", {"past": 5})
			other.file.write(b'["b", "cut')
			other.end()
			first.end()
			self.assertEqual(found(), ["a", "a-flat", "b"])

			def again(f, held):  # (the time of a file may be too coarse to tell two writes apart)
				f.write_bytes(held)
				os.utime(f, ns=(1, 1) if held != b"1" else (2, 2))
			for f, held in ((exe, b"2"), (shader, b"2")):  # (another program, or other shaders, under the same name)
				f.write_bytes(held)
				self.assertEqual(found(), [], f.name)
				f.write_bytes(b"1")
				self.assertEqual(found(), ["a", "a-flat", "b"], f.name)
			(home / "dxcompiler.dll").write_bytes(b"1")
			self.assertEqual(found(), [])
			(home / "dxcompiler.dll").unlink()
			with mock.patch.object(loop, "drivers", lambda: [["a card", "32.0.1"]]):
				self.assertEqual(found(), [])
			with mock.patch.dict(os.environ, {"WGPU_BACKEND": "vulkan"}):
				self.assertEqual(found(), [])
			self.assertEqual(found(change={**change, "R_OBJECT_TUNE_AO": "strength=3"}), [])
			self.assertEqual(found(base={**base, "made": "tomorrow"}), [])
			with mock.patch.object(loop, "RULE", "another"):
				self.assertEqual(found(), [])
			with mock.patch.object(loop, "SMALL", {**loop.SMALL, "R_OBJECT_SERVICE_JOBS": "1"}):
				self.assertEqual(found(), [])
			self.assertEqual(found(base={**base, "jobs": {**base["jobs"], "a": {**base["jobs"]["a"], "views": [{"width": 5}]}}}), ["b"])
			self.assertEqual(found(base={**base, "refs": {"a": "x", "b": "recorded anew"}}), ["a", "a-flat"])
			again(ref, b"22")
			self.assertEqual(found(), ["b"])
			again(lights, b"2")
			self.assertEqual(found(), [])

	def test_a_fresh_check_takes_no_kept_row_and_names_the_pictures_that_changed(self):
		import loop
		import numpy as np
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)):
			marks, frame = {"a": "1", "b": "1", "c": "1"}, np.zeros((3, 2, 2), dtype=np.uint8)
			kept = loop.Rows({}, marks)
			for k in marks:
				kept.add(k, {"pixels": "old"}, frame=frame)
			kept.end()
			first = loop.Rows({}, marks, ["check"])
			self.assertEqual((first.found, sorted(first.before), first.picture("a").exists()), ({}, ["a", "b", "c"], False))
			first.add("a", {"pixels": "old"}, frame=frame)
			first.end()  # (it was stopped)
			again = loop.Rows({}, marks, ["check"])
			self.assertEqual((list(again.found), again.picture("a").exists()), (["a"], True))
			again.add("b", {"pixels": "new"})
			again.add("c", {"pixels": "old"})
			self.assertEqual(again.others(marks), ["b"])
			again.end(done=True)
			self.assertEqual({k: r["pixels"] for k, r in loop.Rows({}, marks).found.items()}, {"a": "old", "b": "new", "c": "old"})  # (the newest row counts)
			self.assertEqual(loop.Rows({}, marks, ["check"]).found, {})  # (that one was done: this is another)

	def test_two_checks_of_one_program_leave_each_other_their_pictures(self):
		import loop
		import numpy as np
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)):
			marks, frame = {"a": "1", "b": "1"}, np.arange(12, dtype=np.uint8).reshape(3, 2, 2)
			for second in (None, ["check"]):  # (a plain one beside it, then a fresh one)
				one = loop.Rows({}, marks, deletes=True)
				one.add("a", {"pixels": "x"}, frame=frame)
				two = loop.Rows({}, marks, second, deletes=True)
				two.add("a", {"pixels": "x"}, frame=frame)
				two.add("b", {"pixels": "y"}, frame=frame)
				two.own("a").unlink()  # (it has looked at it)
				self.assertTrue((one.frame("a") == frame).all())
				two.end(done=True)
				self.assertTrue((one.frame("a") == frame).all())
				one.end(done=True)
				self.assertEqual(sorted(f.name for f in (one.folder / "frames").iterdir()), ["a-1.bin", "b-1.bin"])  # (for later checks)
				later = loop.Rows({}, marks, deletes=True)
				self.assertEqual((sorted(later.found), (later.frame("b") == frame).all()), (["a", "b"], True))
				later.own("b").unlink(missing_ok=True)
				self.assertTrue(later.picture("b").exists())  # (it deletes none that it did not draw)
				later.end()

	def test_a_scene_whose_recordings_were_taken_anew_is_left_out_and_the_others_are_judged(self):
		import loop
		import numpy as np
		import types
		was = {k: {"scene": k, "half": "fit", "gui": False, "ask": False, "status": "differs"} for k in "abc"}
		base = {"scenes": was, "fits": {}, "jobs": dict.fromkeys("abc"), "flats": {}}

		def reference(_, k):
			if k == "b":
				raise loop.Retaken("others")
			return {"takes": None}

		def draw_each(exe, jobs, change, use, **_):
			for k in jobs:
				use(k, None)
			return 0, {}, [], 0.0, 0.0
		with tempfile.TemporaryDirectory() as folder, mock.patch.multiple(loop, HOME=Path(folder), published=lambda: None, board_cases=lambda: dict.fromkeys("abc"),
				reference_of=reference, draw_each=draw_each, frame_from=lambda c, pictures: np.zeros((3, 2, 2), dtype=np.uint8), settle=lambda *a: None,
				held=lambda ref, frame: ({"status": "matches"}, None, None)):
			kept = loop.Rows({}, dict.fromkeys("abc", "1"))
			rows, errors, *_ = loop.hold_all(types.SimpleNamespace(judge=False, frames=None), Path(folder), base, None, {}, ["a", "b", "c"], kept, None)
			kept.end()
		self.assertEqual((sorted(rows), errors), (["a", "c"], {"b": loop.RETAKEN}))

	def test_frames_are_kept_up_to_a_limit_the_oldest_go_first(self):
		import loop
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)):
			now = time.time()
			for n, (of, age) in enumerate((("x", 9000), ("y", 8000), ("x", 7000), ("y", 60))):
				at = Path(folder) / "rows" / of / "frames" / f"{n}.bin"
				at.parent.mkdir(parents=True, exist_ok=True)
				at.write_bytes(b"0" * 100)
				os.utime(at, (now - age, now - age))
			rows = loop.Rows({}, {})

			def left():
				return sorted(f.name for f in (Path(folder) / "rows").rglob("*.bin"))
			self.assertEqual(left(), ["0.bin", "1.bin", "2.bin", "3.bin"])
			rows.forget(250)
			self.assertEqual(left(), ["2.bin", "3.bin"])
			rows.forget(0)
			self.assertEqual(left(), ["3.bin"])  # (a check may be at it)
			rows.end()

	def test_verdicts_and_pixels_are_the_boards(self):
		import numpy as np
		rng = np.random.default_rng(1)
		seen = set()
		for n in range(40):
			h, w = [(180, 320), (128, 192), (100, 150)][n % 3]
			base = np.full((h, w, 3), 120, dtype=np.int16)
			base[40:90, 50:140] = 200
			textured = n % 4 == 3
			if textured:
				base += rng.integers(-20, 21, (h, w, 1), dtype=np.int16)
			noise = int(rng.integers(0, 3))
			takes = [np.clip(base + rng.integers(-noise, noise + 1, base.shape), 0, 255).astype(np.uint8) for _ in range(2 + n % 2)]
			if textured:
				takes[1] = np.roll(takes[1], 3, axis=1)
			frame = np.array(takes[0]).astype(np.int16)
			y, x = int(rng.integers(0, h - 20)), int(rng.integers(0, w - 20))
			frame[y:y + int(rng.integers(1, 20)), x:x + int(rng.integers(1, 20))] += int(rng.integers(-12, 13))
			frame += int(rng.integers(0, 3)) * (n % 5 == 0)
			if n % 8 == 3:
				frame = (frame + np.roll(frame, 1, axis=1)) // 2  # (its texture is blurred)
			row, theirs = self.scene(takes, np.clip(frame, 0, 255).astype(np.uint8), "Grass" if textured else None)
			self.assertEqual((row["status"], row["past"]), (theirs["status"], theirs["pastPixels"]), n)
			seen.add((row["how"], row["status"]))
		self.assertLessEqual({("tiles", "matches"), ("tiles", "differs"), ("windows", "matches"), ("windows", "differs"), ("never", "varies")}, seen)

	def test_scenes_built_alike_are_on_one_side(self):
		import loop
		self.assertEqual(loop.recipe("coplanar/gap-0.003-d150"), loop.recipe("coplanar/gap-0.02-d25"))
		self.assertEqual({loop.half(s) for s in ("edges/checker-d12", "edges/checker-d120")}, {loop.half("edges/checker-d30")})
		sides = [loop.half(f"group{n}/scene") for n in range(200)]
		self.assertTrue(70 < sides.count("fit") < 130)

	def test_scenes_that_helped_to_choose_a_rule_are_in_the_fit_half_with_their_near_duplicates(self):
		import loop
		scenes = {f"{c['group']}/{c['name']}" for c in board.all_cases()}
		for name in loop.SEEN:
			alike = {s for s in scenes if name in (loop.recipe(s), s.partition("/")[0])}
			self.assertGreater(len(alike), 1, name)
			self.assertEqual({loop.half(s) for s in alike}, {"fit"}, name)

	def test_a_scene_of_the_check_half_is_shown_only_to_judge(self):
		import loop
		from types import SimpleNamespace
		closed = next(s for s in (f"group{n}/scene" for n in range(200)) if loop.half(s) == "check")
		base = {"scenes": {"k": {"scene": closed}}, "exe": "none.exe"}
		asked = dict(base=None, scenes=[closed], r_object=None)
		with mock.patch.object(loop, "base_kept", lambda name=None: (Path("."), base)), mock.patch.object(loop, "change_of", side_effect=InterruptedError):
			with self.assertRaisesRegex(SystemExit, "in the check half"):
				loop.cmd_show(SimpleNamespace(**asked, judge=False))
			with self.assertRaises(InterruptedError):  # (it goes on to the drawing)
				loop.cmd_show(SimpleNamespace(**asked, judge=True))

	def test_scenes_wrong_as_a_whole_are_groups_with_two_halves(self):
		import loop
		scenes = sorted({f"{c['group']}/{c['name']}" for c in board.all_cases()})
		for name, (some, _) in loop.WHOLE.items():
			self.assertEqual({loop.half(s) for s in scenes if loop.whole(s) == name}, {"fit", "check"}, name)
			self.assertEqual([s for s in scenes if re.fullmatch(some, s) and loop.whole(s) != name], [], name)
		self.assertIsNone(loop.whole("camera/far-x-1000"))
		self.assertEqual((loop.whole("camera/far-x-1000000"), loop.half("camera/far-x-1000000")), ("cameras far out", "check"))

	def test_a_whole_group_is_counted_apart_from_the_classes(self):
		import loop
		flat = {"split": [[0, 5, 0, 0]] + [[0] * 4] * 5, "darker": [[0] * 4] * 6}
		row = {"status": "differs", "past": 5, "steps": 2, "tile": [30, 16.0], "mean": [0.1, 2.0], "crowded": 1, "far": 0, "how": "tiles", "apart": 0.0, "gui": False, "half": "fit", **flat}
		was = {"a": {**row, "scene": "shapes/one", "whole": None}, "b": {**row, "scene": "camera/far-y-1000000", "whole": "cameras far out", "past": 70}, "c": {**row, "scene": "shapes/two", "whole": None, "published": "matches"}}
		now = {"a": was["a"], "b": {**was["b"], "past": 30}}
		def said(*a):
			out = io.StringIO()
			with contextlib.redirect_stdout(out):
				loop.report(was, now, {}, [], *a)
			return out.getvalue()
		classes = said("sun shadow", None, 5)
		self.assertRegex(classes, r"fit half, 1 scenes")
		self.assertRegex(classes, r"all classes +5 -> 5 ")
		self.assertIn("counted apart, cameras far out: 1 scenes, 70 -> 30 -57.1%", classes)
		self.assertIn("already lost on main, before this change (they match in the published score): 1\n  shapes/two: 5 px past", classes)
		group = said(None, None, 5, "cameras far out")
		self.assertRegex(group, r"^cameras far out +fit half, 1 scenes")
		self.assertRegex(group, r"all classes +70 -> 30 +-57\.1%[\s\S]*the other scenes +fit half, 1 scenes")

	def test_what_the_loop_keeps_comes_back_the_same(self):
		import numpy as np
		import loop
		rng = np.random.default_rng(3)
		arrays = {"takes": rng.integers(0, 256, (3, 3, 20, 30), dtype=np.uint8), "varies": rng.random((20, 30)) > 0.5, "none": np.zeros((0, 4), dtype=np.int32),
			"count": rng.random(7), "how": np.array("windows"), "ask": np.array(True), "places": np.asfortranarray(rng.integers(-1, 4, (20, 30)).astype(np.int8))}
		with tempfile.TemporaryDirectory() as folder:
			loop.save(Path(folder) / "a" / "b.bin", **arrays)
			back = loop.load(Path(folder) / "a" / "b.bin")
			self.assertEqual([f.name for f in (Path(folder) / "a").iterdir()], ["b.bin"])
		self.assertEqual(list(back), list(arrays))
		for name, a in arrays.items():
			self.assertEqual((back[name].dtype, back[name].shape), (a.dtype, a.shape), name)
			np.testing.assert_array_equal(back[name], a, name)
		self.assertEqual((str(back["how"]), bool(back["ask"])), ("windows", True))

	def test_a_new_recording_takes_only_its_own_scene_from_a_check(self):
		import argparse
		import numpy as np
		from PIL import Image
		import loop
		keys = ["a" * 24, "b" * 24, "c" * 24]
		cases = {k: {"group": "shapes", "name": k[0], "key": k, "size": [160, 120], "quality": 21} for k in keys}

		def record(root, k, grey):
			there = root / "refs" / "made-up" / k
			there.mkdir(parents=True, exist_ok=True)
			for n in (1, 2):
				Image.new("RGB", (160, 120), (grey,) * 3).save(there / f"take-{n}.webp", lossless=True)
				(there / f"take-{n}.json").write_text(json.dumps({"settled": True}))

		def draw(_, jobs, __, use, **___):
			made = {}
			for k in jobs:
				folder = home / "pictures" / k
				folder.mkdir(parents=True, exist_ok=True)
				Image.new("RGB", (160, 120), (90,) * 3).save(folder / "render.png")
				made[k] = use(k, folder)
			return made, {}, [], 0.0, 0.0

		def check(judge=False):
			"""(the greys the match without textures was judged by, the scenes held, those left out, how many were judged)."""
			seen, kept = [], loop.Rows("made-up", {**base["refs"], f"{keys[1]}-flat": "flat"}, [len(checks)])
			checks.append(kept)
			with mock.patch.object(board, "loaded_floor", lambda takes, *_: (seen.append(int(takes[0].max())), None)), mock.patch.object(loop, "judge", lambda rows, *_: []):
				rows, errors, _, _, _, judged, _ = loop.hold_all(argparse.Namespace(judge=judge, frames=None), home, base, "exe", {}, keys, kept, None)
			kept.end(True)
			self.assertEqual({r["status"] for r in rows.values()}, {"matches"})
			self.assertEqual(set(errors.values()) - {loop.RETAKEN}, set())
			return seen, list(rows), list(errors), judged
		checks = []
		with tempfile.TemporaryDirectory() as folder:
			home = Path(folder)
			for k in keys:
				record(home, k, 90)
			with mock.patch.object(board, "CACHE", home), mock.patch.object(board, "CLIENT", {"id": "made-up"}), mock.patch.object(loop, "HOME", home / "loop"), \
					mock.patch.object(loop, "published", lambda: None), mock.patch.object(loop, "board_cases", lambda: cases), mock.patch.object(loop, "draw_each", draw):
				base = {"name": "base", "refs": {k: loop.mark_of(loop.reference_kept(cases[k])) for k in keys}, "fits": {}, "jobs": dict.fromkeys(keys, {}), "flats": {f"{keys[1]}-flat": {}},
					"scenes": {k: {"scene": f"shapes/{k[0]}", "half": "fit", "gui": False, "ask": k == keys[1]} for k in keys}}
				self.assertEqual(check(), ([90], keys, [], 0))
				record(home, keys[1], 200)
				for _ in range(2):  # (the first check doesn't take the scene from the second)
					self.assertEqual(check(judge=True), ([90], keys, [], 2))
				loop.reference_kept(cases[keys[1]])  # (another main is prepared)
				self.assertEqual(check(judge=True), ([], [keys[0], keys[2]], [keys[1]], 2))
				with self.assertRaisesRegex(SystemExit, "the recordings of shapes/b are others than the baseline base was held to"):
					loop.reference_of(base, keys[1])

	def test_the_kept_cases_are_the_boards(self):
		import loop
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)):
			first = loop.board_cases()
			with mock.patch.object(board, "all_cases", lambda *_: self.fail("built again")):
				again = loop.board_cases()
		wanted = {}
		for c in board.all_cases():
			wanted.setdefault(c["key"], c)
		self.assertEqual(first, wanted)
		self.assertEqual(again, wanted)

	def test_a_check_cut_short_has_scenes_of_both_halves(self):
		import loop
		row = {"steady": True, "apart": 0.0, "whole": None}
		rows = {f"{half}{n}": {**row, "scene": f"g{half}{n}/x", "half": half, "past": n, "split": [[n, 0, 0, 0]] + [[0] * 4] * 5} for half in ("fit", "check") for n in range(1, 41)}
		wanted = loop.chosen(rows, 60, [loop.weigher("sun shadow")])
		self.assertEqual((len(wanted), wanted[:4]), (60, ["fit40", "check40", "fit39", "check39"]))
		time_, lock = [0.0], threading.Lock()  # (a clock of its own: a busy PC draws fewer scenes in a second)

		class Drawer:
			def __init__(self, *_):
				self.process = mock.Mock(poll=lambda: None)
			def draw(self, jobs):
				with loop.CARD, lock:
					time_[0] += 1 / 64
				return [{"views": []} for _ in jobs]
			def stop(self):
				pass
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)), mock.patch.object(loop, "Drawer", Drawer), \
				mock.patch.object(loop, "GROUP", 10), mock.patch.object(loop, "CARD", loop.Clock(lambda: time_[0])), mock.patch.object(loop, "holds", lambda _: (0, 0)), mock.patch.object(loop, "owner_away", lambda: True), mock.patch.dict("os.environ", {"BOARD_LOOP_TURN": "held"}):
			jobs = {k: {"views": [{}]} for k in wanted}
			done, errors = loop.draw_each("r-object", jobs, {}, lambda k, f: k, until=1 / 8)[:2]
			self.assertTrue(9 <= len(done) <= 8 + int(loop.SMALL["R_OBJECT_SERVICE_JOBS"]), len(done))
			self.assertEqual((set(done), errors), (set(wanted[:len(done)]), {}))
			self.assertEqual(len(loop.draw_each("r-object", jobs, {}, lambda k, f: k)[0]), 60)

	def test_a_small_check_has_every_kind_and_the_scenes_nearest_their_limit(self):
		import loop
		row = {"apart": 0.0, "whole": None, "gui": False, "how": "tiles", "status": "differs", "split": [[1, 0, 0, 0]] + [[0] * 4] * 5}
		rows = {f"{half}{g}-{n}": {**row, "scene": f"{g}/kind{n}", "half": half, "tile": [n, 16.0]} for half in ("fit", "check") for g in ("a", "b", "c", "d", "e") for n in range(40)}
		for k in [k for k in rows if k.startswith("fita-")][:12]:
			rows[k]["status"] = "matches"
		rows["window"], rows["far"], rows["apart"] = ({**rows["fita-9"], **x} for x in ({"how": "windows", "status": "matches", "tile": [15, 16.0]}, {"whole": "cameras far out"}, {"apart": 1.0}))
		sample, near, named = loop.even(rows, 100, 5, 0)
		wanted = sample + near
		self.assertEqual((len(wanted), len(set(wanted)), named), (105, 105, []))
		self.assertEqual(sum(rows[k]["half"] == "fit" for k in sample), 50)
		for g in "abcde":
			self.assertEqual(sum(rows[k]["scene"][0] == g for k in sample), 20, g)
		self.assertFalse({"window", "far", "apart"} & set(sample) | {"window"} & set(wanted))
		guard = [k for k in rows if rows[k]["status"] == "matches" and rows[k]["how"] == "tiles" and k not in sample]
		self.assertEqual(near, sorted(guard, key=lambda k: (-rows[k]["tile"][0], k))[:5])
		self.assertEqual(loop.even(dict(reversed(rows.items())), 100, 5, 0), (sample, near, []))
		self.assertEqual([len(some) for some in loop.even({k: rows[k] for k in list(rows)[:6]}, 100, 5, 0)], [6, 0, 0])
		steady = sorted((k for k in rows if k not in ("window", "far", "apart")), key=lambda k: (int(k.split("-")[1]), k))
		of = loop.even(rows, 100, 5, 0, {"Block": steady[:200], "ForceField": steady[190:240]})[2]
		self.assertEqual((len(of), len(set(of))), (loop.NAMED, loop.NAMED))
		self.assertGreaterEqual(len(set(of) & set(steady[190:240])), loop.NAMED // 2)
		# (matching scenes far from their limit are watched when they set a name)
		still = [k for k in rows if k.startswith(("checke-", "fite-"))]
		for k in still:
			rows[k]["status"], rows[k]["tile"] = "matches", [0, 16.0]
		some, guard, besides = loop.even(rows, 100, 5, 8, {"ForceField": still})
		self.assertEqual((len(guard), len(set(guard) & set(still)), set(guard) & set(some + besides)), (13, 8, set()))
		self.assertEqual(guard[:5], loop.even(rows, 100, 5, 0)[1])

	def test_the_changed_code_names_the_scenes_it_acts_on(self):
		import argparse
		import loop
		rust = "/// How the blur widens with ShadowSoftness\nconst POWER: f32 = 0.45;\nfn power() -> Option<f32> {\n\tvar(\"R_OBJECT_TUNE_X\")\n}\n" + "\n" * 20 + "// ForceField\n"
		self.assertEqual(loop.words_near(rust, "R_OBJECT_TUNE_X"), {"ShadowSoftness", "Option"})
		self.assertEqual(loop.words_near(rust, "R_OBJECT_TUNE_Y"), set())
		was = "// Neon glows\nconst GLOW: f32 = 1.0;\n// Glass, behind it\nfn glass() -> f32 {\n\tlet a = 1.0;\n\treturn a;\n}\n\n// a ForceField\n@fragment\nfn field() -> f32 {\n\treturn 2.0;\n}\n"
		self.assertEqual(loop.edited_words(was, was), set())
		self.assertEqual(loop.edited_words(was, was.replace("return a;", "return a * 2.0;")), {"Glass"})
		self.assertEqual(loop.edited_words(was, was.replace("\treturn 2.0;\n", "")), {"ForceField"})
		self.assertEqual(loop.edited_words(was, was.replace("f32 = 1.0", "f32 = 1.5")), {"Neon"})
		row = {"apart": 0.0, "whole": None, "split": []}
		rows = {str(n): dict(row) for n in range(20)}
		cases = {str(n): {"key": "Glass", "name": "Neon", "scene": [["ShadowSoftness", 0.4]] if n < 2 else [["Material", "Glass"]]} for n in range(20)}
		with mock.patch.object(loop, "board_cases", lambda: cases):
			self.assertEqual(loop.scenes_that_set(rows, {"ShadowSoftness", "Glass", "Neon"}), {"ShadowSoftness": ["0", "1"]})
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(board, "ROOT", Path(folder)):
			(Path(folder) / "crates").mkdir()
			(Path(folder) / "crates" / "a.rs").write_text(rust, encoding="utf-8")
			for name, words, warned in (("R_OBJECT_TUNE_X", {"ShadowSoftness", "Option"}, False), ("R_OBJECT_TUNE_Y", set(), True)):
				err = io.StringIO()
				with contextlib.redirect_stderr(err):
					self.assertEqual(loop.words_of(argparse.Namespace(set=[f"{name}=1"], shaders=None), "exe"), words)
				self.assertEqual(f"NOTHING READS {name} " in err.getvalue(), warned)
		self.assertEqual(loop.first_answer("can't tell", "worse"), "worse")
		self.assertEqual(loop.first_answer("better", "worse"), "better")
		self.assertEqual(loop.first_answer("nothing moved", "nothing moved"), "nothing moved")
		self.assertEqual(loop.first_answer("nothing moved", "can't tell"), "can't tell")

	def test_a_small_check_says_so_when_it_cant_tell(self):
		import classes
		import loop
		self.assertEqual(loop.word_of([-5] * 20, 1000), "better")
		self.assertEqual(loop.word_of([5] * 20, 1000), "worse")
		self.assertEqual(loop.word_of([-5] * 20, 200000), "can't tell")  # too little of the class
		self.assertEqual(loop.word_of([100, -99, 0, 0], 100), "can't tell")  # one scene against another
		self.assertEqual(loop.word_of([5], 10), "can't tell")
		self.assertEqual(loop.word_of([0] * 20, 100), "nothing moved")
		self.assertEqual(loop.word_of([], 0), "nothing moved")
		self.assertEqual([loop.word_of(steps, 90, 1000) for steps in ([5] * 20, [0] * 20)], ["can't tell"] * 2)  # hardly any of the class in these scenes
		self.assertEqual(loop.word_of([5] * 20, 100, 1000), "worse")
		flat = {"split": [[0, 50, 0, 0]] + [[0] * 4] * 5, "darker": [[0] * 4] * 6}
		row = {"status": "differs", "past": 50, "steps": 2, "tile": [30, 16.0], "mean": [0.1, 2.0], "crowded": 1, "far": 0, "how": "tiles", "apart": 0.0, "gui": False, "whole": None, **flat}
		was = {k: {**row, "scene": f"shapes/{k}", "half": half} for k, half in (("a", "fit"), ("b", "check"), ("c", "fit"))}
		was["c"]["status"] = "matches"
		now = {**{k: {**was[k], "past": 40, "split": [[0, 40, 0, 0]] + [[0] * 4] * 5} for k in "ab"}, "c": {**was["c"], "status": "differs", "past": 900}}
		out, few = io.StringIO(), io.StringIO()
		with contextlib.redirect_stdout(few):  # (it shows in two scenes: what didn't move in them may move in others)
			answers = loop.report(was, now, {}, [], "sun shadow", None, 5, None, ({"a", "b"}, set(), ""))
			still = loop.report(was, was, {}, [], "sun shadow", None, 5, None, ({"a", "b"}, set(), ""))
		self.assertEqual({name: word for name, _, _, word in answers}, {**dict.fromkeys(classes.CLASSES, "can't tell"), "sun shadow": "better", "all classes": "better"})
		self.assertEqual({word for *_, word in still}, {"can't tell"})
		self.assertIn("TOO FEW to go by", few.getvalue())
		self.assertNotIn("nothing moved", few.getvalue())
		self.assertIn("CAN'T TELL is not \"no change\": only --all says what the change does to AO, open floor, sky, part edges, part faces\n", few.getvalue())
		self.assertEqual(few.getvalue().count("never replaces --all before a landing"), 2)
		enough = mock.patch.object(loop, "FEW", 0)
		enough.start()
		self.addCleanup(enough.stop)
		with contextlib.redirect_stdout(out):
			loop.report(was, now, {}, [], "sun shadow", None, 5, None, ({"a", "b"}, set(), ""))
		said = out.getvalue()
		self.assertRegex(said, r"(?m)^> sun shadow +50 -> 40 +-20\.0% +50 -> 40 +-20\.0% +better$")
		self.assertRegex(said, r"(?m)^  sky .* nothing moved$")
		self.assertRegex(said, r"(?m)^  all classes +50 -> 40 .*better$")  # (the guard scene is in no sum)
		self.assertIn("1 lost", said)
		self.assertRegex(said, r"FIRST ANSWER: sun shadow: better, AO: nothing moved, .*all classes: better\n  the change shows in 2 of 2 scenes")
		self.assertNotIn("TOO FEW to go by", said)
		self.assertNotIn("CAN'T TELL", said)
		self.assertIn("never replaces --all before a landing", said)
		out = io.StringIO()
		with contextlib.redirect_stdout(out):
			loop.report(was, {**was, "c": now["c"] | {"split": [[0, 900, 0, 0]] + [[0] * 4] * 5}}, {}, [], None, None, 5, None, ({"a", "b"}, {"b", "c"}, "Glass"))
		self.assertRegex(out.getvalue(), r"that set Glass +fit half, 1 scenes")
		self.assertIn("the change shows in 0 of 2 scenes spread over the board and in 1 of 2 that set Glass", out.getvalue())
		for named, word in ((set(), "can't tell"), ({"a", "b"}, "better")):  # (the board's sun shadow is in c, which the even sample lacks; scenes that set the name speak for themselves)
			out = io.StringIO()
			with contextlib.redirect_stdout(out):
				loop.report({**was, "c": was["c"] | {"split": [[0, 9000, 0, 0]] + [[0] * 4] * 5}}, now, {}, [], None, None, 5, None, ({"a", "b"}, named, "Glass"))
				answers = loop.report({**was, "c": was["c"] | {"split": [[0, 9000, 0, 0]] + [[0] * 4] * 5}}, now, {}, [], "sun shadow", "floor, sunlit", 5, None, ({"a", "b"}, named, "Glass"))
			self.assertIn(f"FIRST ANSWER: sun shadow: {word}, AO: nothing moved, ", out.getvalue())
			self.assertEqual((answers[0], answers[-1][:3], len(answers)), (["sun shadow", "sun shadow", None, word], ["sun shadow (floor, sunlit)", "sun shadow", "floor, sunlit"], 8))

	def test_the_small_check_goes_off_at_the_second_change_it_was_wrong_about(self):
		import argparse
		import classes
		import loop

		def row(sun, sky=0, **more):
			return {"scene": "shapes/a", "half": "fit", "status": "differs", "apart": 0.0, "gui": False, "whole": None, "past": sun + sky, "split": [[0, sun, 0, 0], [0] * 4, [0] * 4, [sky, 0, 0, 0], [0] * 4, [0] * 4], **more}
		was = {"a": row(1000, 1000), "b": row(1000, 1000)}

		def change(value, loop_file="x"):
			return {"program": "p", "change": {"R_OBJECT_TUNE_AO": value}, "loop": loop_file}

		def small(value, sun, sky):
			loop.small_line("small.jsonl", {"run": loop.run_name(change(value)), "said": [value], "answers": [["sun shadow", "sun shadow", None, sun], ["sky", "sky", None, sky]]})
		self.assertEqual([classes.CLASSES.index(c) for c in ("sun shadow", "sky")], [0, 3])
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder) / "loop"):
			better = {"a": row(900, 1000), "b": row(1000, 1000)}
			self.assertEqual(loop.contradicted(change("1"), was, better), [])  # (no small check was made of it)
			small("1", "better", "nothing moved")
			small("2", "can't tell", "worse")  # (the sky didn't move in the whole board: no wrong direction)
			self.assertEqual(loop.contradicted(change("1"), was, better) + loop.contradicted(change("2"), was, better), [])
			self.assertEqual(loop.small_wrongs(), {})
			small("3", "worse", "nothing moved")
			for _ in range(2):  # (the same check of the whole board again counts once; another version of the loop drew it)
				said = loop.contradicted(change("3", "y"), was, better)
				self.assertEqual(len(said), 1)
				self.assertRegex(said[0], r"^sun shadow: it said worse, the whole board is better \(2000 -> 1900 +-5\.0%\)$")
			self.assertEqual(len(loop.small_wrongs()), 1)
			check = argparse.Namespace(base=None, r_object="exe", keys=None, small=True, all=False, named=None)
			with mock.patch.object(loop, "base_kept", lambda _: (Path(folder), {"scenes": was})), mock.patch.object(loop, "words_of", side_effect=KeyError("it went on")):
				with self.assertRaisesRegex(KeyError, "it went on"):
					loop.cmd_check(check)
				small("4", "can't tell", "nothing moved")
				self.assertRegex(loop.contradicted(change("4"), was, {"a": row(1000, 1000), "b": row(1000, 1003)})[0], "^sky: it said nothing moved, the whole board is worse")
				with self.assertRaisesRegex(SystemExit, r"the small check is off, .* for 3 \(sun shadow: .*\); and for 4 \(sky: .*SMALL_VERSION"):
					loop.cmd_check(check)
				with mock.patch.object(loop, "SMALL_VERSION", loop.SMALL_VERSION + 1), self.assertRaisesRegex(KeyError, "it went on"):
					loop.cmd_check(check)

	def test_a_scene_not_drawn_is_in_no_count(self):
		import loop
		names = {"a": "shapes/one", "b": "shapes/two", "c": "shapes/three"}
		def sun(n):
			rows = [[0] * 4 for _ in range(6)]
			rows[0][1] = n
			return {"split": rows, "darker": rows}
		row = {"past": 10, "steps": 2, "tile": [3, 16.0], "mean": [0.1, 2.0], "crowded": 0, "far": 0, "how": "tiles", "apart": 0.0, "gui": False, "half": "fit", "whole": None}
		was = {k: {**row, "scene": s, "status": "matches" if k == "a" else "differs", **sun(10)} for k, s in names.items()}
		now = {"a": {**was["a"], "status": "differs", "past": 40, "steps": 5, "tile": [21, 16.0], "crowded": 1, **sun(40)}, "b": {**was["b"], "past": 4, **sun(4)}}
		said = io.StringIO()
		with contextlib.redirect_stdout(said):
			loop.report(was, now, {"c": "no device"}, ["c"], "sun shadow", "floor, sunlit", 5)
		said = said.getvalue()
		self.assertIn("fit half, 2 scenes", said)
		self.assertRegex(said, r"  sun shadow +20 -> 44 +\+120\.0%")
		self.assertRegex(said, r">   floor, sunlit +20 -> 44 +\+120\.0%")
		self.assertIn("LOST shapes/one: 40 px past the floor by at most 5, fullest tile 21/16, 1 crowded and 0 far tiles; before: 10 px, 3/16", said)
		self.assertIn("NOT DRAWN, in no count above: shapes/three: no device", said)
		self.assertIn("drawn twice after a failure: 1 (shapes/three)", said)

	def test_turns_in_one_clock_tick(self):
		import loop
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)), \
				mock.patch.object(loop.time, "time_ns", return_value=1700000000000000000), mock.patch.object(loop, "owner_away", return_value=True), \
				mock.patch.object(board, "ExclusiveGate"), loop.turn():
			with self.assertRaisesRegex(SystemExit, "other checks"), loop.turn(wait=0):
				pass
			self.assertEqual(len(list((Path(folder) / "turns").iterdir())), 1)

	def test_checks_take_turns_and_a_dead_one_holds_nobody_up(self):
		import loop
		with tempfile.TemporaryDirectory() as folder, mock.patch.object(loop, "HOME", Path(folder)), mock.patch.object(loop, "owner_away", lambda: True), \
				mock.patch.object(loop, "alive", lambda pid: pid == os.getpid()):
			(Path(folder) / "turns").mkdir()
			(Path(folder) / "turns" / "1-1-1").write_text("")
			with loop.turn(wait=60) as waited:
				self.assertLess(waited, 60)  # (it gave up otherwise)
				self.assertEqual(len(list((Path(folder) / "turns").iterdir())), 1)
				time.sleep(0.05)  # (a ticket is named by the clock, which may stand still for 16 ms, the process and the thread: only a test takes two in one thread)
				with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()):
					with loop.turn(wait=0.3):
						pass
			self.assertEqual(list((Path(folder) / "turns").iterdir()), [])


if __name__ == "__main__":
	unittest.main()
