"""What a change does to hundreds of board scenes, in seconds (README.md "The quick loop").

    python tools/board/loop.py prepare --r-object <r-object.exe of main> --commit <sha>
    python tools/board/loop.py check [--shaders crates/r-object/shaders] [--set R_OBJECT_TUNE_AO=strength=2] [--r-object <exe>]
        [--class AO] [--scenes 300 | --all | --gui | --keys a,b] [--judge] [--json <file>] [--frames <folder>]
    python tools/board/loop.py scenes [--class AO] [--term "floor, in shadow"] [--half fit] [--top 12]
    python tools/board/loop.py show <group/name>... --out <folder> [--class AO] [--shaders ...]

prepare is run once per main build: it runs every scored scene's script once and keeps the recording, draws the scenes with that
build and keeps, per scene, what board.py's rule needs that does not depend on r-object (the takes, the floor, each tile's two
limits) and the class of every pixel (classes.py). check then draws the scenes with the change in one r-object process
(`r-object serve`, its /batch), holds each frame against that and prints one table: pixels past the floor by class, on a half
of the scenes to fit on and a half to check on, and the scenes that began or stopped matching.

The rule is board.py's. Its limits are read out of board.py's own functions (tile_limits), and what is counted here is only
whether a frame keeps to them; `--judge` has board.score_case judge every scene as well and fails on any verdict that differs.
"""
import argparse
import collections
import concurrent.futures as futures
import contextlib
import difflib
import functools
import hashlib
import hmac
import http.client
import inspect
import itertools
import json
import math
import os
import pickle
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from pathlib import Path

HOME = Path(os.environ.get("BOARD_LOOP", "board-loop"))
os.environ["BOARD_RUNS"] = str(HOME / "runs")
sys.path.insert(0, str(Path(__file__).resolve().parent))
import board  # noqa: E402
import classes  # noqa: E402
import stars  # noqa: E402

# A run stays under 2 GB with everything it starts: r-object's share is in SMALL, and this is Python's. numpy's OpenBLAS takes 1.5 GB for its
# threads in every process that loads it (with 32 logical processors), and nothing here multiplies matrices.
os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")
THREADS, PROCESSES = min(4, os.cpu_count() or 1), min(8, os.cpu_count() or 1)
GROUP = 48  # after so many scenes the memory of the drawing process is looked at again
SECONDS = float(os.environ.get("BOARD_LOOP_SECONDS", 0))  # after so long with scenes on the graphics card a check begins no more (0: it draws them all)
# Baselines kept: the newest, and every one of the last day, so that work begun on one can end on it (--base)
KEEP = 3
# Whoever started a run and wants its place names a file here. Once it is there the run ends (exit code 75) before its next scene; started
# again, it goes on where it was.
PAUSE = os.environ.get("BOARD_LOOP_PAUSE")
# A folder where a run and whoever started it talk, by files that are there or not. The run's: `speaks` once it has begun, and `drawing` while
# r-object has a scene to draw. For it: `hold`, begin no scene and wait, with all that is loaded, until the file is gone; `end`, the same as PAUSE.
TALK = os.environ.get("BOARD_LOOP_TALK")


# --- the board as the published score reads it ----------------------------------------------------------------------

def published():
	"""The newest published score and the lists it was made with (as score-local.py takes them), put into board.py. Returns
	(the run's name, its cases by key, the scenes it sets apart)."""
	sim = board.CACHE.parent
	scores = sorted(sim.glob("score-publish-3-main-*.json"), key=os.path.getmtime)
	if not scores:
		raise SystemExit(f"loop: no published score in {sim}")
	name = "main-" + scores[-1].stem.split("-main-")[-1]

	def read(file):
		return json.loads((sim / file).read_text(encoding="utf-8"))
	for entry in read(f"refs-from-{name}.json"):
		for k in entry["keys"]:
			board.REFS_FROM[k] = entry["client"]
	board.UNVERIFIED.update(read("texture-load-unverified-keys.json"))
	board.VARIANTS_UNVERIFIED.update(read("texture-load-variant-keys.json"))
	board.CHECKED_TAKES.update(read("checked-takes.json"))
	return name, {c["key"]: c for c in read(scores[-1].name)["cases"]}, read(f"unscored-{name}.json")


def scored_cases():
	"""(the published run's name, the scenes it decides by key, their published status)."""
	run, was, apart = published()
	cases = {}
	for c in board.all_cases():
		row = was.get(c["key"], {})      # (one with `textures` is judged by textures.py's figures, which nothing here works out)
		if row.get("status") in ("matches", "differs") and "textures" not in row and c["key"] not in apart:
			cases.setdefault(c["key"], c)
	return run, cases, {k: was[k]["status"] for k in cases}


def recipe(scene):
	"""Scenes built alike with another distance, size or number: the group and the first word of the name (coplanar/gap-0.003-d150
	and coplanar/gap-0.02-d25 are `coplanar/gap`)."""
	group, _, name = scene.partition("/")
	return group + "/" + re.split(r"[-\d]", name, maxsplit=1)[0]


# Recipes of the check half, or whole groups, that helped to choose a rule all the same or were studied for one: they can't check that rule
# any more, so they count in the fit half for good. What they helped to choose stands beside each.
SEEN = {
	"grazing/texture": "how sharp a texture is read at a grazing angle",
	"surfaces/studs": "where Studs vanish in the distance",
	"post/dof": "which points of its disc a far blur counts",
	"world-text": "the grain at the edge of the sun's shadow, studied on one of them; nearly all show the same wall",
}


def half(scene):
	"""`fit` or `check`, by the recipe: a scene and its near-duplicates are on one side, the same in every run."""
	if recipe(scene) in SEEN or scene.partition("/")[0] in SEEN:
		return "fit"
	name = whole(scene)
	if name and WHOLE[name][1]:
		return "fit" if re.fullmatch(WHOLE[name][1], scene) else "check"
	return ("fit", "check")[int(hashlib.sha1(recipe(scene).encode()).hexdigest(), 16) % 2]


# Scenes that are wrong as a whole, for a reason of their own: each such group is work of its own (--whole), and the classes' counts leave
# it out, so that no constant of the picture is fitted to it. By name: which scenes, and which of them are the fit half (None: by the
# recipe). The two halves show the same fault on different things: another hour, garment or axis.
WHOLE = {
	"Compatibility lighting": (r"(lighting-style/\w+-|technology/)Compatibility-.*", r"lighting-style/(room|shiny)-.*|technology/.*-clock-.*"),
	"R6 clothing and graphics": (r"\w+/R6-(dressed|shirt|pants|graphic|face).*", r"avatars/R6-(shirt(?!-and)|face|graphic-(grid|tint)).*"),
	"floors at a grazing angle": (r"materials/.*-floor-grazing", None),
	"cameras far out": (r"camera/far-\w+-(50000|100000|1000000)", r"camera/far-y-.*"),
}


def whole(scene):
	"""The group of WHOLE a scene is in, or None."""
	return next((name for name, (scenes, _) in WHOLE.items() if re.fullmatch(scenes, scene)), None)


# --- what a scene is given ------------------------------------------------------------------------------------------------

class Stop(Exception):
	pass


SERIAL = itertools.count()  # Several checks can start in one clock tick.
COMMAND = threading.Lock()  # (command() stands in for board.py's subprocess while it asks)


def command(c, r_object, out):
	"""The r-object command board.render_case runs for case `c`, and its environment, without running it: the loop draws what the
	board draws. The case's script and places are written under `out`."""
	got = {}

	def catch(cmd, **kw):
		got.update(cmd=cmd, env=kw["env"])
		raise Stop

	with COMMAND:
		real, board.subprocess = board.subprocess, type("Caught", (), {"run": staticmethod(catch)})
		try:
			why = board.render_case(c, r_object, out)[1]
		except Stop:
			return got["cmd"], got["env"]
		finally:
			board.subprocess = real
	raise SystemExit(f"loop: {c['group']}/{c['name']}: {why or 'board.py ran nothing'}")


def job_of(cmd, record):
	"""The render job r-object's command line makes of `cmd` (main.rs render), its script's recording in `record`. Returns (the
	job, the recording's seconds and mode, or None for a place file)."""
	source, rest = cmd[2], cmd[3:]
	named = {"--camera", "--size", "--quality", "--time", "--mode", "--lighting-from", "--materials-from", "--out"}
	o, sets, i = {}, [], 0
	while i < len(rest):
		if rest[i] == "--json":
			i += 1
			continue
		if rest[i] == "--set":
			sets.append(rest[i + 1])
		elif rest[i] in named:
			o[rest[i][2:]] = rest[i + 1]
		else:
			raise SystemExit(f"loop: board.py gives r-object {rest[i]}, which loop.py's job_of does not know")
		i += 2
	w, h, scale = re.fullmatch(r"(\d+)x(\d+)@([\d.]+)", o["size"]).groups()
	view = {"name": "render", "width": int(w), "height": int(h), "camera": json.loads(o["camera"]), "guiScale": float(scale), "quality": int(o["quality"])}
	job = {"input": str(Path(source).resolve()), "views": [view], "relativeTo": str(HOME)}
	script = None
	if source.endswith(".luau"):
		at = float(o.get("time", 0.0))
		script = {"seconds": at + 1 / 60, "mode": o.get("mode", "play")}
		job.update(input=str(record / "scene.rbxm"), playbackFile=str(record / "playback.json"), playbackTime=at)
		if sets:
			actions = []
			for text in sets:
				path, value = text.split("=", 1)
				target, name = path.rsplit(".", 1)
				actions.append({"at": 0.0, "target": target, "set": {name: json.loads(value)}})
			job["playbackOverlay"] = {"actions": actions}
	elif sets or "time" in o:
		raise SystemExit("loop: a place file with a playback, which loop.py's job_of does not know")
	for flag, key in (("materials-from", "materialsFrom"), ("lighting-from", "lightingFrom")):
		if flag in o:
			job[key] = str(Path(o[flag]).resolve())
	return job, script


def stopped(folder):
	"""Why the scene of a recording can't match, None if it can: its script stopped with an error (board.py counts such a scene as differing,
	whatever its picture shows)."""
	lines = json.loads((folder / "events.json").read_text(encoding="utf-8")).get("output") or []
	first = next((line.get("message") for line in lines if line.get("kind") == "error"), None)
	return None if first is None else f"r-object's script stopped before the scene was finished: {first}"


def scene_job(c):
	"""(A scene's render job, why its script could not be recorded or None). The recording is kept under what it was made from: what the
	board gives r-object, and the engine that runs the script."""
	cmd, env = command(c, "r-object", HOME / "scripts")
	job, script = job_of(cmd, Path("."))
	texts = [Path(f).read_bytes() for f in (cmd[2], job.get("materialsFrom"), job.get("lightingFrom")) if f]
	given = json.dumps([job["views"], job.get("playbackOverlay"), script, env.get("R_OBJECT_R_ENGINE"), hashlib.sha256(b"\0".join(texts)).hexdigest()])
	folder = HOME / "scenes" / f"{c.get('draw_key', c['key'])}-{hashlib.sha256(given.encode()).hexdigest()[:10]}"
	job = job_of(cmd, folder)[0]
	if not script:
		return job, None
	if (folder / "recorded").exists():
		return job, stopped(folder)
	folder.mkdir(parents=True, exist_ok=True)
	engine = Path(env["R_OBJECT_R_ENGINE"]) / "target" / "release" / ("r-engine.exe" if os.name == "nt" else "r-engine")
	line = [str(engine), "record", "--harness", str(Path(cmd[2]).resolve()), "--out", str(folder), f"--seconds={script['seconds']!r}",
		"--instance", "ReplicatedStorage=ReplicatedStorage", *(["--mode", "edit"] if script["mode"] == "edit" else [])]
	for _ in range(2):  # (r-engine now and then says that its parent process is gone, and stops)
		p = subprocess.run(line, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
		if p.returncode in (0, 1) and (folder / "playback.json").exists():
			(folder / "recorded").write_text(given, encoding="utf-8")
			return job, stopped(folder)
	return job, f"r-engine ({p.returncode}): {p.stderr.strip()[-300:]}"


# --- drawing --------------------------------------------------------------------------------------------------------------------

def owner_away():
	"""Whether the PC may draw: while its owner is away, or at it with no game, no playing video and no stalling desktop, or where nothing says
	who is there."""
	return True


def alive(pid):
	if os.name != "nt":
		try:
			os.kill(pid, 0)
		except ProcessLookupError:
			return False
		except PermissionError:
			pass
		return True
	import ctypes
	kernel = ctypes.WinDLL("kernel32", use_last_error=True)
	kernel.OpenProcess.restype = ctypes.c_void_p
	handle = kernel.OpenProcess(0x1000, False, pid)
	if not handle:
		return ctypes.get_last_error() == 5
	code = ctypes.c_ulong()
	kernel.GetExitCodeProcess(ctypes.c_void_p(handle), ctypes.byref(code))
	kernel.CloseHandle(ctypes.c_void_p(handle))
	return code.value == 259


def sign(name, there):
	"""One of this run's own files in TALK, there or gone."""
	if TALK:
		with contextlib.suppress(OSError):
			(Path(TALK) / name).touch() if there else (Path(TALK) / name).unlink()


class Clock:
	"""How long this run has had scenes on the graphics card: not its start, not its waits, not its sums. `with CARD` is around each request."""

	def __init__(self, now=time.monotonic):
		self.now, self.lock, self.asked, self.since, self.spent = now, threading.Lock(), 0, 0.0, 0.0

	def __enter__(self):
		with self.lock:
			self.asked += 1
			if self.asked == 1:
				self.since = self.now()
				sign("drawing", True)

	def __exit__(self, *_):
		with self.lock:
			self.asked -= 1
			if not self.asked:
				self.spent += self.now() - self.since
				sign("drawing", False)

	def seconds(self):
		with self.lock:
			return self.spent + (self.now() - self.since if self.asked else 0.0)


CARD = Clock()


def may_begin(running):
	"""Whether the next scene may begin. Not while the owner needs the graphics card: the scenes that are being drawn (`running`) end first, and
	once there are none this waits, with r-object and all it has loaded, until the card is free. Ends the run when its place is wanted."""
	said = False
	while True:
		if PAUSE and os.path.exists(PAUSE) or TALK and os.path.exists(os.path.join(TALK, "end")):
			board.log("loop: its place is wanted; what it has found is kept")
			raise SystemExit(75)
		if owner_away() and not (TALK and os.path.exists(os.path.join(TALK, "hold"))):
			return True
		if running:
			return False
		if not said:
			board.log("loop: waiting: the owner needs the graphics card")
			said = True
		time.sleep(0.2)


@contextlib.contextmanager
def turn(wait=3600):
	"""The graphics card for one check at a time, first come first served, and only while the PC may draw (owner_away). Yields the seconds
	waited. The ticket of a process that is gone counts for nothing. BOARD_LOOP_TURN=held: whoever started this has seen to it."""
	if os.environ.get("BOARD_LOOP_TURN") == "held":
		yield 0.0
		return
	line = HOME / "turns"
	line.mkdir(parents=True, exist_ok=True)
	mine = line / f"{time.time_ns()}-{os.getpid()}-{next(SERIAL):020d}"
	mine.write_text("")
	since, said = time.monotonic(), ""
	try:
		while True:
			ahead = 0
			for ticket in line.iterdir():
				if ticket.name < mine.name:
					if alive(int(ticket.name.split("-")[1])):
						ahead += 1
					else:
						with contextlib.suppress(OSError):
							ticket.unlink()
			why = "other checks are before this one" if ahead else "" if owner_away() else "the owner needs the graphics card"
			if not why:
				break
			if time.monotonic() - since > wait:
				raise SystemExit(f"loop: gave up after {wait} s: {why}")
			if why != said:
				board.log(f"loop: waiting: {why}")
				said = why
			time.sleep(0.1 if ahead else 5)
		with contextlib.redirect_stdout(sys.stderr):
			board.ExclusiveGate().wait()  # (a timing run on the session queue)
		yield time.monotonic() - since
	finally:
		with contextlib.suppress(OSError):
			mine.unlink()


# r-object in little memory. Two scenes at once: it sets at least 200 MB aside for each (budget.rs, still_need), and once what it holds and has
# set aside passes 85 % of its cap, every new scene has it drop all caches and parsed scenes. With four at once under 1.5 GB that is nearly
# always so: 240 scenes took 58 to 67 processor seconds, with two 13. A process that still holds NEAR MB after a group of scenes is ended, and
# the next group gets a new one.
SMALL = {"R_OBJECT_MAX_MEMORY_GB": "1.5", "RAYON_NUM_THREADS": "4", "R_OBJECT_SERVICE_JOBS": "2", "R_OBJECT_TEXTURE_CACHE_MB": "96", "R_OBJECT_MESH_CACHE_MB": "48",
	"R_OBJECT_PREPARED_CACHE_MB": "48", "R_OBJECT_SHADOW_CACHE_MB": "48", "R_OBJECT_SKY_CACHE_MB": "32", "R_OBJECT_ENVIRONMENT_CACHE_MB": "32"}
NEAR = 1200
MOST, STARTED = [0], [0]  # (the most memory an r-object process of this run has held, in MB, and how many there were)


def holds(process):
	"""(The memory a process holds, the most it has held, in MB), also after its end; zeros where the system doesn't say."""
	if os.name != "nt":
		return 0, 0
	import ctypes
	from ctypes import wintypes

	class Counters(ctypes.Structure):
		_fields_ = [("size", wintypes.DWORD), ("faults", wintypes.DWORD)] + [(name, ctypes.c_size_t) for name in ("peak_set", "set", "peak_paged", "paged", "peak_nonpaged", "nonpaged", "commit", "peak_commit")]
	ask, held = ctypes.WinDLL("kernel32").K32GetProcessMemoryInfo, Counters(size=ctypes.sizeof(Counters))
	ask.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
	return (held.commit >> 20, held.peak_commit >> 20) if ask(int(process._handle), ctypes.byref(held), ctypes.sizeof(held)) else (0, 0)


STATE = [None]  # (the folder r-object keeps its own things in, for the run that is going)


@contextlib.contextmanager
def state(folder):
	"""r-object's state folder for what is drawn within."""
	folder.mkdir(parents=True, exist_ok=True)
	before, STATE[0] = STATE[0], folder
	try:
		yield folder
	finally:
		STATE[0] = before


def sweep(folder):
	"""Deletes the folders in `folder` whose names begin with the id of a process that is gone."""
	for old in folder.glob("*-*"):
		if old.name.split("-")[0].isdigit() and old.is_dir() and not alive(int(old.name.split("-")[0])):
			shutil.rmtree(old, ignore_errors=True)


@contextlib.contextmanager
def state_of(kept):
	"""A state folder of this run's own, with what the baseline's held at its end. r-object draws with the GUIs and textures it finds there, and a
	kept GUI may differ by a step from the same one drawn anew (gui/fuzz-27), so what a check finds must not depend on who ran before."""
	sweep(HOME / "states")
	mine = HOME / "states" / f"{os.getpid()}-{time.time_ns()}-{next(SERIAL):020d}"
	for root, folders, files in os.walk(kept):
		folders[:] = [f for f in folders if f not in ("services", "work")]
		to = mine / Path(root).relative_to(kept)
		to.mkdir(parents=True, exist_ok=True)
		shared = to.relative_to(mine).parts[:1] in (("assets",), ("textures",))  # (named by what they hold, never written again: 300 MB)
		for f in files:
			try:
				(os.link if shared else shutil.copy2)(Path(root) / f, to / f)
			except OSError:
				shutil.copy2(Path(root) / f, to / f)
	try:
		with state(mine):
			yield mine
	finally:
		shutil.rmtree(mine, ignore_errors=True)


class Drawer:
	"""One r-object process that draws lists of jobs (docs/service.md, `serve` and `/batch`), in a change's environment."""

	def __init__(self, r_object, change=None, gui=False):
		self.state = STATE[0] or HOME / "state"
		(self.state / "services").mkdir(parents=True, exist_ok=True)
		env = {k: v for k, v in os.environ.items() if not k.startswith("R_OBJECT_") and k not in ("R_INTERFACE_HOME", "R_INTERFACE_BIN")}
		env.update(R_OBJECT_STATE_DIR=str(self.state), R_OBJECT_STORE="0", R_OBJECT_SERVICE_HANDOVER="0", R_OBJECT_QUIET_RELEASE="600",
			R_OBJECT_SERVICE_SUCCESSOR="0", R_OBJECT_R_INTERFACE=str(HOME / "no-r-interface"), **SMALL)
		if gui:
			env.update(R_OBJECT_R_INTERFACE=board.MACHINE["rInterface"], R_INTERFACE_BIN=board.MACHINE["rInterfaceBin"])
		env.update(change or {})
		name = f"loop-{os.getpid()}-{time.time_ns()}-{next(SERIAL):020d}"
		self.log, self.record = self.state / f"{name}.log", None
		STARTED[0] += 1
		with self.log.open("wb") as log:
			self.process = subprocess.Popen([str(r_object), "serve", "--state-dir", str(self.state), "--idle", "120", "--build", name],
				env=env, stdout=log, stderr=subprocess.STDOUT, creationflags=0x08000000 if os.name == "nt" else 0)
		until = time.monotonic() + 60
		while self.record is None:
			for f in (self.state / "services").glob(f"{name}*.json"):
				with contextlib.suppress(OSError, ValueError):
					info = json.loads(f.read_text(encoding="utf-8"))
					self.record = f
			if self.record is None:
				if self.process.poll() is not None or time.monotonic() > until:
					said = self.said()
					self.stop()
					raise SystemExit(f"loop: r-object did not start: {said}")
				time.sleep(0.01)
		key = (self.state / "services" / "service.token").read_text().strip().encode()
		self.port = info["port"]
		self.head = {"X-R-Object": "1", "Content-Type": "application/json",
			"X-R-Object-Token": hmac.new(key, f"{info['port']}/{info['nonce']}".encode(), hashlib.sha256).hexdigest()}

	def said(self):
		return self.log.read_text(encoding="utf-8", errors="replace")[-1500:].strip() if self.log.exists() else ""

	def ask(self, path, body):
		line = http.client.HTTPConnection("127.0.0.1", self.port, timeout=600)
		try:
			line.request("POST", path, json.dumps(body), self.head)
			return json.loads(line.getresponse().read())
		finally:
			line.close()

	def draw(self, jobs):
		"""Each job's result, or its error as text. An r-object that dies is the error of every job it was given."""
		try:
			with CARD:
				return [r if "views" in r else str(r.get("error") or r) for r in self.ask("/batch", {"jobs": jobs})["results"]]
		except (OSError, ValueError, KeyError, http.client.HTTPException) as error:
			return [f"the drawing process failed ({error}): {self.said()[-400:]}"] * len(jobs)

	def stop(self):
		MOST[0] = max(MOST[0], holds(self.process)[1])
		if self.process.poll() is None:
			if self.record is not None:
				with contextlib.suppress(OSError, ValueError, http.client.HTTPException):
					self.ask("/shutdown", {})
			else:
				self.process.kill()
			try:
				self.process.wait(20)
			except subprocess.TimeoutExpired:
				self.process.kill()
				self.process.wait(20)
		for f in (self.log, self.record):
			if f is not None:
				with contextlib.suppress(OSError):
					f.unlink()


def draw_each(r_object, jobs, change, use, gui=False, ids=False, until=None):
	"""Draws `jobs` ({key: job}) with one process, as many at a time as it draws side by side, and gives each scene's pictures to `use`(key, their
	folder) as soon as they are there, on threads beside the drawing. A scene that fails is drawn once more. None is begun after `until` seconds
	of drawing (CARD), while the owner needs the card, or once the place is wanted; those that are being drawn then are finished and given to
	`use`. Returns (what `use` made, the errors, the scenes drawn twice, the seconds waited for the graphics card, the seconds drawing)."""
	(HOME / "pictures").mkdir(parents=True, exist_ok=True)
	sweep(HOME / "pictures")
	done, errors, again = {}, {}, []
	if not jobs:
		return done, errors, again, 0.0, 0.0
	most, running, failed = int(SMALL["R_OBJECT_SERVICE_JOBS"]), {}, []
	with tempfile.TemporaryDirectory(dir=HOME / "pictures", prefix=f"{os.getpid()}-", ignore_cleanup_errors=True) as pictures, \
			futures.ThreadPoolExecutor(THREADS) as pool, futures.ThreadPoolExecutor(most) as asking:
		def one(k):
			folder = Path(pictures) / k
			made = use(k, folder)
			shutil.rmtree(folder, ignore_errors=True)
			return made

		def take(some):
			for f in some:
				k, result = running.pop(f), f.result()[0]
				if isinstance(result, str):
					failed.append(k)
					errors[k] = result
				else:
					errors.pop(k, None)
					done[k] = pool.submit(one, k)

		with turn() as waited:
			before = CARD.seconds()
			may_begin(False)
			drawer = Drawer(r_object, change, gui)
			try:
				left = list(jobs)
				for attempt in range(2):
					given = 0
					while left or running:
						late = until is not None and CARD.seconds() > until
						if left and not running and not late and (given in (0, GROUP) or drawer.process.poll() is not None):
							given = 0
							if drawer.process.poll() is not None or holds(drawer.process)[0] > NEAR:
								drawer.stop()
								drawer = Drawer(r_object, change, gui)
						while left and not late and given < GROUP and len(running) < most and drawer.process.poll() is None and may_begin(running):
							k, given = left.pop(0), given + 1
							job = {**jobs[k], "out": str(Path(pictures) / k), "views": [{**jobs[k]["views"][0], "ids": ids}]}
							running[asking.submit(drawer.draw, [job])] = k
						if running:
							take(futures.wait(running, return_when=futures.FIRST_COMPLETED)[0])
						elif late:
							break
					if not attempt:
						again = list(failed)
					left = list(failed)
					failed.clear()
			finally:
				take(list(running))  # (its place is wanted: what was being drawn is finished and kept)
				drawer.stop()
			drew = CARD.seconds() - before
		return {k: f.result() for k, f in done.items()}, errors, again, waited, drew


def read_view(c, folder):
	"""r-object's picture of a case as board.render_case keeps it: the case's frame, cut from the centre of the view drawn."""
	import numpy as np
	from PIL import Image
	with Image.open(folder / "render.png") as picture:
		view = np.asarray(picture.convert("RGB"))
	w, h = c["size"]
	x, y = (view.shape[1] - w) // 2, (view.shape[0] - h) // 2
	return view[y:y + h, x:x + w]


def planes(frame):
	import numpy as np
	return np.ascontiguousarray(np.asarray(frame).astype(np.uint8).transpose(2, 0, 1))


def frame_from(c, folder):
	"""The case's frame as three planes; a GUI scene's with the client's own icons covered, as board.load_frame covers them."""
	view = read_view(c, folder)
	if not c.get("gui"):
		return planes(view)
	from PIL import Image
	Image.fromarray(view).save(folder / "cut.png", compress_level=1)
	return planes(board.load_frame(c, folder / "cut.png"))


# --- holding a frame to the rule --------------------------------------------------------------------------------------------------

def tile_limits(frames, spread):
	"""Every tile with its two limits as board.tile_tests sets them for these takes: given a frame that is past every limit
	everywhere, it names them all."""
	import numpy as np
	over = np.full(spread.shape, 10 ** 6, dtype=np.int64)
	tiles, crowded, far = board.tile_tests(frames, [over] * len(frames), over, spread)
	if not len(tiles) == len(crowded) == len(far):
		raise SystemExit("loop: board.tile_tests did not name every tile's limits")
	return np.array(tiles, dtype=np.int32), np.array([t[2] for t in crowded], dtype=np.float64), np.array([t[2] for t in far], dtype=np.float64)


def reference(c):
	"""What the rule needs of a scene that r-object has no part in: takes, floor, tile limits, and how its verdict is reached (`how`: by
	tiles; by windows too, where the takes vary (board.fit_windows); by its stars too, for a night scene (night_held); or never, where
	board.py lets no frame match and only a miss outside the varying pixels counts as one, never_held)."""
	import numpy as np
	tk = board.takes(c)
	frames = [board.load_frame(c, t) for t in tk]
	# (a match that board.score_case may still refuse, for textures its takes may lack: settle)
	ask = not board.checked_only(c) and (board.variants_unverified(c) or board.needs_loaded_check(c, tk) and not board.takes_proven(tk))
	textured = board.places_textures(c)
	ref = {"takes": np.stack([planes(f) for f in frames]), "ask": np.array(ask), **limits(frames, textured)}
	if board.stars_of(frames, tk):
		ref.update(how=np.array("night"), textured=np.array(textured), sessions=np.array(board.sessions_of(tk)))
	return ref


def limits(frames, textured):
	"""The part of a reference that comes from the takes' pixels: floor, tiles and their limits, and how the verdict is reached."""
	import numpy as np
	spread = np.zeros(frames[0].shape[:2], dtype=np.int16)
	for i in range(len(frames)):
		for j in range(i + 1, len(frames)):
			spread = np.maximum(spread, np.abs(frames[i] - frames[j]).max(axis=2))
	floor = np.maximum(board.grow_max(spread, board.FLOOR_REACH), 1)
	apart = float((spread > 1).mean())
	tiles, count, dist = tile_limits(frames, spread)
	how = "tiles" if apart <= board.VARIES_SHARE else "windows" if textured else "never"
	return {"floor": floor.astype(np.uint8), "varies": spread > 1, "tiles": tiles, "count": count, "dist": dist, "how": np.array(how), "apart": np.array(apart)}


def tile_sums(a, tiles):
	"""The sum of `a` over each tile."""
	import numpy as np
	h, w = a.shape
	if w % board.TILE == 0 and h >= board.TILE:
		rows = {y0: a[y0:y0 + board.TILE].reshape(board.TILE, -1, board.TILE).sum(axis=(0, 2), dtype=np.int64) for y0 in {int(t[1]) for t in tiles}}
		return np.array([rows[int(y0)][int(x0) // board.TILE] for x0, y0, _, _ in tiles])
	sums = board.integral(a)
	return np.array([board.box_sum(sums, y0, y1, x0, x1) for x0, y0, x1, y1 in tiles.tolist()])


def hold(ref, frame, judged=None):
	"""A frame held to a scene's tiles: its pixels past the floor, and the row of its figures. `judged`: pixels the window fit decides."""
	import numpy as np
	dists = [(np.maximum(frame, t) - np.minimum(frame, t)).max(axis=0) for t in ref["takes"]]
	d = dists[0]
	for other in dists[1:]:
		d = np.minimum(d, other)
	past = d > ref["floor"]
	tiles = ref["tiles"]
	counts = tile_sums(past if judged is None else past & ~judged, tiles)
	means = np.min([tile_sums(x, tiles) for x in dists], axis=0) / ((tiles[:, 2] - tiles[:, 0]) * (tiles[:, 3] - tiles[:, 1]))
	fullest, furthest = int(np.argmax(counts / ref["count"])), int(np.argmax(means / ref["dist"]))
	return past, {"past": int(past.sum()), "steps": int((d.astype(np.int16) - ref["floor"])[past].max()) if past.any() else 0,
		"crowded": int((counts > ref["count"]).sum()), "far": int((means > ref["dist"]).sum()),
		"tile": [int(counts[fullest]), round(float(ref["count"][fullest]), 1)],
		"mean": [round(float(means[furthest]), 3), round(float(ref["dist"][furthest]), 3)]}


def window_fit(ref, frame, kept=None):
	"""board.py's window fit for a scene whose takes vary, as _score_case decides it: (whether it passes, the judged pixels, the fits).
	`kept` is (a frame, its fits): a window that frame and this one share keeps its fit."""
	import numpy as np
	win, varying = board.FIT_WIN, ref["varies"]
	takes, r = [t.transpose(1, 2, 0).astype(np.int16) for t in ref["takes"]], frame.transpose(1, 2, 0).astype(np.int16)
	if kept is None:
		fits = board.fit_windows(takes, r, varying)
	else:
		moved, source, places, fits = (kept[0] != frame).any(axis=0), None, None, []
		for x, y, fit, own in kept[1]:
			if moved[y:y + win, x:x + win].any():
				if source is None:
					source, places = board.FitFrame(r), [board.FitFrame(t) for t in takes]
				fit = min(board.best_fit(source, y, x, t) for t in places)
				source.windows.pop((y, x), None)
			fits.append((x, y, fit, own))
	judged = np.zeros(varying.shape, dtype=bool)
	for x, y, _, _ in fits:
		judged[y:y + win, x:x + win] = True
	if not fits or float(np.median([own for _, _, _, own in fits])) > board.FIT_OWN_MAX:
		return False, judged, fits
	failing = sum(fit > board.FIT_K * own + board.FIT_A for _, _, fit, own in fits)
	median = round(float(np.median([fit / max(own, 0.5) for _, _, fit, own in fits])), 3)
	detail, mine = [board.detail(t, varying) for t in takes], board.detail(r, varying)
	return (failing <= board.FIT_FAILING * len(fits) and median <= board.FIT_MEDIAN
		and board.DETAIL_LOW * min(detail) <= mine <= board.DETAIL_HIGH * max(detail)), judged, fits


def held(ref, frame, kept=None):
	"""(A frame's row in the tables, its pixels past the floor, its window fits or None)."""
	how = str(ref["how"])
	if how == "night":
		return night_held(ref, frame)
	passes, judged, fits = window_fit(ref, frame, kept) if how == "windows" else (how == "tiles", None, None)
	past, row = hold(ref, frame, judged)
	row.update(how=how, apart=round(float(ref["apart"]), 4), status="matches" if passes and not row["crowded"] and not row["far"] else "differs")
	if how == "never" and not never_held(ref, frame):
		row.update(status="varies", why="the client's takes differ on most pixels, and r-object agrees with them on the others")
	return row, past, fits


def never_held(ref, frame):
	"""Whether r-object misses where the takes of a scene that varies agree (board.rest_tests)."""
	import numpy as np
	takes, drawn = [t.transpose(1, 2, 0).astype(np.int16) for t in ref["takes"]], frame.transpose(1, 2, 0).astype(np.int16)
	spread = np.max([np.abs(a - b).max(axis=2) for i, a in enumerate(takes) for b in takes[i + 1:]], axis=0)
	d = np.min([np.abs(drawn - t).max(axis=2) for t in takes], axis=0)
	_, crowded, far = board.rest_tests(takes, drawn, spread, d)
	return bool(crowded or far)


def night_held(ref, frame):
	"""`held` for a night scene, as _score_case decides it: the stars leave its pixels, so the tiles' limits depend on where r-object draws
	its own; where the rest passes, the stars decide (stars.py)."""
	import numpy as np
	takes, drawn = [t.transpose(1, 2, 0).astype(np.int16) for t in ref["takes"]], frame.transpose(1, 2, 0).astype(np.int16)
	night = stars.night(takes, ref["sessions"].tolist())
	frames, r, _ = night.left_out(takes, drawn)
	row, past, _ = held({"takes": np.stack([planes(f) for f in frames]), **limits(frames, bool(ref["textured"]))}, planes(r))
	row["how"] = "night"
	if row["status"] == "matches":
		verdict = night.judge(drawn)
		row.update({name: verdict[of] for name, of in (("status", "status"), ("why", "reason")) if of in verdict})
	return row, past, None


# Beside its class, where a pixel is: on a part or the floor, and in the sun or in its shadow
PLACES = ["parts, sunlit", "floor, sunlit", "parts, in shadow", "floor, in shadow"]


def split(sorted_, past, frame, take):
	"""The pixels past the floor by class and place (a list per class), and how many of each r-object draws darker than the take."""
	import numpy as np
	code = sorted_["classes"].astype(np.int64) * len(PLACES) + sorted_["places"]
	shape, darker = (len(classes.CLASSES), len(PLACES)), past & (frame.sum(axis=0, dtype=np.int32) < take.sum(axis=0, dtype=np.int32))
	return [np.bincount(code[some], minlength=shape[0] * shape[1]).reshape(shape).tolist() for some in (past, darker)]


def write_picture(run, c, frame, name=None):
	"""Writes a frame where board.score_case looks for a case's picture in the run folder `run`."""
	from PIL import Image
	png = run / c["group"] / f"{name or c['key']}.png"
	png.parent.mkdir(parents=True, exist_ok=True)
	Image.fromarray(frame.transpose(1, 2, 0)).save(png, compress_level=1)


def settle(rows, some, frame_of, cases, r_object, change, flats, kept=None, ref_of=None):
	"""The matches among the scenes `some` that board.score_case refuses for textures their takes may lack (reference's `ask`) are none here
	either: each is drawn without its textures with the same change, as board.py's loaded check wants (board.loaded_floor). `kept` (Rows) has
	the answers of those that are drawn already, and gets the others'. `ref_of`(k): a scene's reference, where it is not to be the newest one."""
	some = {k: rows[k] for k in some if rows[k]["status"] == "matches"}

	def why_not(name, folder):
		k = name[:-len("-flat")]
		takes = [t.transpose(1, 2, 0).astype(int) for t in (ref_of(k) if ref_of else reference_kept(cases[k]))["takes"]]
		why = board.loaded_floor(takes, frame_of(k).transpose(1, 2, 0), read_view(cases[k], folder))[1]
		if kept:
			kept.add(name, why)
		return why
	names = [f"{k}-flat" for k in some if f"{k}-flat" in flats]
	refused = {name: kept.found[name] for name in names if kept and name in kept.found}
	found, errors = draw_each(r_object, {name: flats[name] for name in names if name not in refused}, change, why_not)[:2]
	refused.update(found)
	for k, row in some.items():
		why = refused.get(f"{k}-flat", None if f"{k}-flat" in flats else "its untextured render is not drawn")
		if board.variants_unverified(cases[k]):
			why = why or "it draws a MaterialVariant, whose own images no check of the recorder covers yet"
		if f"{k}-flat" in errors:
			row.update(status="not drawn", why=errors[f"{k}-flat"])
		elif why:
			row.update(status="excluded", why=f"texture load unverified: {why}")


# --- the store ----------------------------------------------------------------------------------------------------------------------

def save(path, **arrays):
	"""Arrays in one file: a line that says what they are, then each compressed on its own, the takes after the first as what they differ by.
	(numpy's own zip of arrays took 5 ms a scene of a check's time, one scene after the other; this takes 5 ms on every core at once.)"""
	import numpy as np
	head, blobs = {}, []
	for name, a in arrays.items():
		a = np.ascontiguousarray(a) if np.ndim(a) else np.asarray(a)
		steps = a.dtype == np.uint8 and a.ndim == 4
		blobs.append(zlib.compress((np.concatenate([a[:1], a[1:] - a[:-1]]) if steps else a).tobytes(), 1))
		head[name] = [a.dtype.str, a.shape, steps, len(blobs[-1])]
	path.parent.mkdir(parents=True, exist_ok=True)
	temporary = path.with_name(f"{path.stem}.{os.getpid()}-{threading.get_ident()}.tmp")
	temporary.write_bytes(b"\n".join([json.dumps(head).encode(), b"".join(blobs)]))
	os.replace(temporary, path)


def load(path):
	import numpy as np
	data = path.read_bytes()
	at = data.index(b"\n") + 1
	head, out = json.loads(data[:at]), {}
	for name, (kind, shape, steps, size) in head.items():
		kind = np.dtype(kind)
		a = np.frombuffer(zlib.decompress(data[at:at + size], bufsize=max(1, kind.itemsize * int(np.prod(shape)))), dtype=kind).reshape(shape)
		out[name], at = np.add.accumulate(a, axis=0, dtype=kind) if steps else a, at + size
	return out


@functools.lru_cache(1)
def board_cases():
	"""Every scene of this checkout's board by its key. board.py builds them in three seconds; they are kept by the sources they come from."""
	here = Path(board.__file__).parent
	mark = hashlib.sha256()
	for f in sorted([here / "board.py", here / "kit.py", *(f for name in ("groups", "scenes", "places") for f in (here / name).glob("*.*"))]):
		mark.update(f.name.encode() + f.read_bytes())
	path = HOME / "cases" / f"{mark.hexdigest()[:16]}.pickle"
	try:
		return pickle.loads(path.read_bytes())
	except (OSError, EOFError, pickle.UnpicklingError):
		pass
	cases = {}
	for c in board.all_cases():
		cases.setdefault(c["key"], c)
	path.parent.mkdir(parents=True, exist_ok=True)
	temporary = path.with_suffix(f".{os.getpid()}")
	temporary.write_bytes(pickle.dumps(cases))
	os.replace(temporary, path)
	return cases


def rule_mark():
	"""What the kept references and baselines were made with: the source of board.py, of classes.py, of stars.py and of the functions here that make
	and hold them."""
	files = [Path(f).read_text(encoding="utf-8") for f in (board.__file__, classes.__file__, stars.__file__)]
	return hashlib.sha256("".join(files + [inspect.getsource(f) for f in (job_of, planes, tile_limits, limits, reference, hold, window_fit, held, never_held, night_held)]).encode()).hexdigest()[:16]


RULE = rule_mark()


def mark_now(c):
	"""What a reference made now would be marked with: the rule and the takes the scene has."""
	return json.dumps([RULE, [[str(t), t.stat().st_size, t.stat().st_mtime_ns] for t in board.takes(c)]])


def reference_kept(c):
	"""A scene's reference from the store, made again when its takes or the rule changed. (For `prepare` alone: a check that made one again would
	take the scene from every later check against its baseline.)"""
	import numpy as np
	path, mark = HOME / "refs" / f"{c['key']}.bin", mark_now(c)
	if path.exists():
		ref = load(path)
		if str(ref["mark"]) == mark:
			return ref
	save(path, mark=np.array(mark), **reference(c))
	return load(path)


def short(mark):
	return hashlib.sha256(mark.encode()).hexdigest()[:12]


def mark_of(ref):
	return short(str(ref["mark"]))


class Retaken(SystemExit):
	"""A scene's recordings are others than the baseline was held to."""


def reference_of(base, k):
	"""A scene's reference as the baseline was held to it. (reference_kept asks the drive about every recording first: seconds in a check.)"""
	ref = load(HOME / "refs" / f"{k}.bin")
	if base["refs"][k] != mark_of(ref):
		raise Retaken(f"loop: the recordings of {base['scenes'][k]['scene']} are others than the baseline {base['name']} was held to: run `loop.py prepare`")
	return ref


def base_kept(name=None):
	"""(A baseline's folder, the baseline): the latest unless named."""
	bases = HOME / "bases"
	if not name and not (bases / "latest.txt").exists():
		raise SystemExit("loop: no main build is prepared here: run `loop.py prepare` first")
	return base_read(name or (bases / "latest.txt").read_text(encoding="utf-8").strip())


@functools.lru_cache(1)
def base_read(name):
	folder = HOME / "bases" / name
	base = json.loads((folder / "base.json").read_text(encoding="utf-8"))
	if base["rule"] != RULE or not (folder / "state").is_dir():  # (without: kept in another format)
		raise SystemExit(f"loop: the baseline {base['name']} was made with another board.py, classes.py or rule in loop.py than this checkout's: run `loop.py prepare` with this one")
	for r in base["scenes"].values():
		r["half"], r["whole"] = half(r["scene"]), whole(r["scene"])
	return folder, base


# --- prepare ------------------------------------------------------------------------------------------------------------------------

def pool_of(processes=PROCESSES):
	"""Processes for what holds the interpreter (the window fits above all). Beside a drawing r-object three have to do."""
	return futures.ProcessPoolExecutor(min(processes, PROCESSES), initializer=published)


class Kept:
	"""What a run has found so far, a line per scene in a file, and a folder for its pictures. `about` says all of what the run is: one that was
	stopped goes on with what is there when another is started about the same."""

	def __init__(self, kind, about):
		going = HOME / "going"
		for old in going.glob("*"):
			if time.time() - old.stat().st_mtime > 2 * 86400:
				shutil.rmtree(old, ignore_errors=True)
		self.folder = going / hashlib.sha256(json.dumps([kind, RULE, about]).encode()).hexdigest()[:16]
		self.folder.mkdir(parents=True, exist_ok=True)
		self.found, self.lock, path = {}, threading.Lock(), self.folder / "found.jsonl"
		for line in path.read_bytes().splitlines(keepends=True) if path.exists() else []:
			with contextlib.suppress(ValueError):  # (the line it was stopped in)
				k, value = json.loads(line)
				self.found[k] = value
		if self.found:
			board.log(f"loop: {len(self.found)} scenes are there from a run that was stopped")
		self.file = path.open("ab")
		self.file.write(b"\n")  # (after a line that was cut)

	def add(self, k, value):
		with self.lock:
			self.found[k] = json.loads(json.dumps(value))
			self.file.write(json.dumps([k, value]).encode() + b"\n")
			self.file.flush()

	def end(self):
		self.file.close()
		shutil.rmtree(self.folder, ignore_errors=True)


def digest(*parts):
	return hashlib.sha256(b"\0".join(p if isinstance(p, bytes) else json.dumps(p, sort_keys=True).encode() for p in parts)).hexdigest()


def drivers():
	"""The graphics cards of this PC with their drivers' versions; nothing where the system doesn't say."""
	if os.name != "nt":
		return []
	import winreg
	found, where = [], r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
	for n in range(32):
		with contextlib.suppress(OSError), winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, f"{where}\\{n:04d}") as card:
			found.append([winreg.QueryValueEx(card, name)[0] for name in ("DriverDesc", "DriverVersion")])
	return found


def drawn_with(base, exe, change):
	"""All that is the same for every scene of a check: the program and the libraries beside it, its settings and shaders, the graphics driver, this
	file and the rule, and the baseline whose state r-object starts from. A file or folder counts by what is in it, not by its name. (Of this
	process's R_OBJECT_ variables Drawer hands none on: what it sets is in SMALL and `change`.)"""
	def inside(value):
		path = Path(value)
		files = [path] if path.is_file() else sorted(f for f in path.rglob("*") if f.is_file()) if path.is_absolute() and path.is_dir() else []
		return digest(*(part for f in files for part in (f.name.encode(), f.read_bytes()))) if files else value
	beside = {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in sorted(Path(exe).parent.glob("*.dll"))}
	graphics = {name: value for name, value in sorted(os.environ.items()) if name.startswith(("WGPU_", "VK_", "DXC_"))}
	return {"program": hashlib.sha256(Path(exe).read_bytes()).hexdigest(), "libraries": beside, "drivers": drivers(), "graphics": graphics, "change": {name: inside(value) for name, value in change.items()},
		"settings": [SMALL, NEAR, GROUP], "loop": digest(Path(__file__).read_bytes()), "rule": RULE, "baseline": [base["name"], base["made"]], "machine": board.MACHINE}


def marks_of(base, keys):
	"""What is each scene's own, by its key, and by `<key>-flat` that of its render without textures: its job, the recording of its script, its takes.
	The folders are read once: to ask for 8,000 files one by one took 21 s."""
	there = {name: {e.name: [e.stat().st_size, e.stat().st_mtime_ns] for e in os.scandir(HOME / name)} if (HOME / name).is_dir() else {} for name in ("refs", "scenes")}

	@functools.lru_cache(None)
	def file(path):
		s = os.stat(path)
		return [s.st_size, s.st_mtime_ns]

	def of(job):
		return [job, there["scenes"].get(Path(job["input"]).parent.name) or file(job["input"]), [file(job[f]) for f in ("materialsFrom", "lightingFrom") if job.get(f)]]
	marks = {}
	for k in keys:
		marks[k] = digest(k, of(base["jobs"][k]), base["refs"][k], there["refs"].get(f"{k}.bin"))[:24]
		if f"{k}-flat" in base["flats"]:
			marks[f"{k}-flat"] = digest(marks[k], of(base["flats"][f"{k}-flat"]))[:24]
	return marks


class Rows:
	"""What checks have found, a line a scene, for every later check that would draw the very same: `run` (drawn_with) and the scene's mark
	(marks_of) say what it was drawn with and held to, and a row with another mark is not taken. Checks that run at the same time write a file
	each. A frame that will be asked for again lies beside its row. A check that `deletes` its frames when it has looked at them has them under
	names of its own until it ends: another check of the same program may be about to read the kept ones.
	`fresh` names a check that takes no row but its own: those it drew before it was stopped. What the others say is in `before` then."""

	def __init__(self, run, marks, fresh=None, deletes=False):
		for old in (HOME / "rows").glob("*"):
			if time.time() - old.stat().st_mtime > 2 * 86400:
				shutil.rmtree(old, ignore_errors=True)
		self.folder = HOME / "rows" / digest(run)[:16]
		(self.folder / "frames").mkdir(parents=True, exist_ok=True)
		os.utime(self.folder)
		sweep(HOME / "judged")
		self.forget()
		self.marks, self.found, self.before, self.lock = marks, {}, {}, threading.Lock()
		self.sign = fresh and self.folder / f"fresh-{digest(fresh, sorted(marks))[:16]}"
		if fresh and not self.sign.exists():
			self.sign.write_text(f"{time.time_ns()}-{os.getpid()}", encoding="utf-8")
		self.fresh = self.sign.read_text(encoding="utf-8") if fresh else None
		for path in sorted(self.folder.glob("*.jsonl")):
			for line in path.read_bytes().splitlines():
				with contextlib.suppress(ValueError):  # (the line it was stopped in)
					k, mark, row, of = json.loads(line)
					if marks.get(k) == mark:
						(self.found if not fresh or of == self.fresh else self.before)[k] = row
		self.judged = HOME / "judged" / f"{os.getpid()}-{time.time_ns()}"
		self.path = self.folder / f"{time.time_ns()}-{os.getpid()}-{next(SERIAL):020d}.jsonl"
		self.file = self.path.open("ab")
		self.name = f".{self.fresh or self.path.stem}" if fresh or deletes else ""

	def forget(self, most=5 * 2 ** 30):
		"""Deletes the oldest frames of all runs while they are over 5 GB together. Those of the last hour stay: a check may be at them. (A row whose
		frame is gone is drawn again when the frame is asked for.)"""
		frames = sorted((e.stat().st_mtime, e.stat().st_size, e.path) for of in (HOME / "rows").glob("*/frames") for e in os.scandir(of))
		over = sum(size for _, size, _ in frames) - most
		for at, size, path in frames:
			if over <= 0 or time.time() - at < 3600:
				break
			with contextlib.suppress(OSError):
				os.unlink(path)
				over -= size

	def kept(self, k):
		return self.folder / "frames" / f"{k}-{self.marks[k]}.bin"

	def own(self, k):
		"""Where this check writes a frame, and the only one it may delete. (A fresh check that goes on finds those it drew before it was stopped.)"""
		return self.folder / "frames" / f"{k}-{self.marks[k]}{self.name}.bin"

	def picture(self, k):
		return self.own(k) if self.fresh or self.own(k).exists() else self.kept(k)

	def frame(self, k):
		return load(self.picture(k))["frame"]

	def add(self, k, row, frame=None):
		if frame is not None:
			save(self.own(k), frame=frame)  # (before its row, which says that it is there)
		line = json.dumps([k, self.marks[k], row, self.fresh])
		with self.lock:
			self.found[k] = json.loads(line)[2]
			self.file.write(line.encode() + b"\n")
			self.file.flush()

	def others(self, keys):
		"""The scenes among `keys` whose picture in this fresh check is another than the one that was kept."""
		return [k for k in keys if k in self.found and k in self.before and self.found[k]["pixels"] != self.before[k]["pixels"]]

	def end(self, done=False):
		self.file.close()
		if not self.path.stat().st_size:
			self.path.unlink()
		if done and self.sign:
			self.sign.unlink(missing_ok=True)
		for k in self.marks if self.name and (done or not self.fresh) else ():
			with contextlib.suppress(OSError):  # (most have none left; or another check reads the kept one, which is the same picture)
				os.replace(self.own(k), self.kept(k))
		shutil.rmtree(self.judged, ignore_errors=True)


def make_reference(c):
	reference_kept(c)


def hold_base(c, out, had=None):
	"""A scene's row in a new baseline, its window fits, whether settle is to look at it, and the mark of its reference. `had`: another baseline's
	frame file and window fits of the scene; a window whose pixels are the same there keeps its fit."""
	ref, frame, sorted_ = reference_kept(c), load(out / "frames" / f"{c['key']}.bin")["frame"], out / "classes" / f"{c['key']}.bin"
	row, past, fit = held(ref, frame, (load(had[0])["frame"], had[1]) if had else None)
	if sorted_.exists():
		row["split"], row["darker"] = split(load(sorted_), past, frame, ref["takes"][0])
	return row, fit, bool(ref["ask"]), mark_of(ref)


def hold_again(c, frame, kept):
	return held(reference_kept(c), frame, kept)


def cmd_prepare(a):
	run, cases, was = scored_cases()
	build = Path(a.r_object).read_bytes()
	name = f"{a.commit[:10]}-{hashlib.sha256(build).hexdigest()[:8]}"
	out = HOME / "bases" / name
	out.mkdir(parents=True, exist_ok=True)
	exe = out / Path(a.r_object).name  # (a checkout's build is replaced by its next one)
	if not exe.exists() or exe.read_bytes() != build:
		part = exe.with_name(f"{exe.name}.{os.getpid()}")
		part.write_bytes(build)
		part.chmod(0o755)
		os.replace(part, exe)
	del build
	times, start, jobs, errors, flats = {}, time.monotonic(), {}, {}, {}

	def lap(what):
		nonlocal start
		times[what] = round(time.monotonic() - start, 1)
		board.log(f"loop: {what}: {times[what]} s")
		start = time.monotonic()
	about, there = [run, RULE, board.MACHINE], out / "jobs.json"  # (for a run that goes on: asking board.py for every scene takes half a minute)
	try:
		had, jobs, flats, errors = json.loads(there.read_text(encoding="utf-8"))
	except (OSError, ValueError):
		had = None
	if had != json.loads(json.dumps(about)):
		jobs, flats, errors = {}, {}, {}
		wanted = list(cases.values()) + [board.flat_case(c) for c in cases.values() if board.needs_flat(c)]
		with futures.ThreadPoolExecutor(PROCESSES) as pool:
			for c, (job, error) in zip(wanted, pool.map(scene_job, wanted)):
				k = c.get("draw_key", c["key"])
				if error:
					errors[k] = error
				else:
					(flats if "draw_key" in c else jobs)[k] = job
		there.with_suffix(".tmp").write_text(json.dumps([about, jobs, flats, errors]), encoding="utf-8")
		os.replace(there.with_suffix(".tmp"), there)
	lap("scripts recorded")
	kept = Kept("prepare", {"out": str(out), "published": run, "jobs": jobs})
	with state(out / "state"), contextlib.closing(kept.file):
		again = make_base(out, exe, cases, jobs, flats, kept, errors, lap)
	rows, fits, refs = {}, {}, {}
	for k in jobs:
		if k in kept.found:
			row, fit, refs[k] = kept.found[k]
			scene = f"{cases[k]['group']}/{cases[k]['name']}"
			rows[k] = {"scene": scene, "half": half(scene), "gui": bool(cases[k].get("gui")), "published": was[k], **row}
			if fit is not None:
				fits[k] = fit
	with state(out / "state"):
		settle(rows, [k for k in rows if rows[k]["ask"]], lambda k: load(out / "frames" / f"{k}.bin")["frame"], cases, exe, {}, flats)
	lap("matches with textures judged")
	base = {"name": name, "commit": a.commit, "refs": refs, "exe": str(exe), "published": run, "made": time.strftime("%Y-%m-%d %H:%M"), "rule": RULE,
		"engine": board.MACHINE.get("rEngineSha"), "seconds": times, "errors": errors, "again": again, "jobs": jobs, "flats": flats, "fits": fits, "scenes": rows}
	temporary = out / f"base.{os.getpid()}.tmp"
	temporary.write_text(json.dumps(base), encoding="utf-8")
	os.replace(temporary, out / "base.json")
	(HOME / "bases" / "latest.txt").write_text(name, encoding="utf-8")
	kept.end()
	there.unlink()
	board.log(f"loop: r-object held {MOST[0]} MB at most, {STARTED[0]} processes")
	print_base(base)
	for old in sorted((HOME / "bases").glob("*/base.json"), key=os.path.getmtime)[:-KEEP]:
		if time.time() - old.stat().st_mtime > 86400:
			shutil.rmtree(old.parent, ignore_errors=True)


def make_base(out, exe, cases, jobs, flats, kept, errors, lap):
	"""Every scene of a baseline: its frame, the class of every pixel (classes.classify, from this build's own frames: drawn without the sun's
	shadow, without AO and with ids), and its row. Each step skips what a run that was stopped has done. Returns the scenes drawn twice."""
	import numpy as np
	frames, sorted_, making, again = out / "frames", out / "classes", kept.folder, []
	gui, plain = ([k for k in jobs if bool(cases[k].get("gui")) == g] for g in (True, False))

	def step(keys, there, change, use, **how):
		left = {k: jobs[k] for k in keys if not there(k)}
		got, bad, twice, _, _ = draw_each(exe, left, change, use, **how)
		again.extend(twice)
		return {k for k in keys if k in got or k not in left}, bad

	if not (making / "begun").exists():  # (frames of another run about this build)
		for folder in (frames, sorted_, out / "state"):
			shutil.rmtree(folder, ignore_errors=True)
		(making / "begun").write_text("")
	if not (making / "references").exists():
		with pool_of() as pool:
			list(pool.map(make_reference, cases.values(), chunksize=16))
		(making / "references").write_text("")
	lap("references")

	# (GUIs twice: first to have every one kept, then the frames from the kept ones, as every check draws them. What a process drew before may show
	# in a kept GUI, so each group has a process of its own, and a group that was stopped begins anew without what it left)
	guis = out / "state" / "guis"
	for n, i in enumerate(range(0, len(gui), GROUP)):
		done = making / f"guis-{n}"
		if not done.exists():
			before = set((making / f"guis-{n - 1}").read_text(encoding="utf-8").splitlines()) if n else set()
			for f in guis.rglob("*.gui"):
				if f.relative_to(guis).as_posix() not in before:
					f.unlink()
			draw_each(exe, {k: jobs[k] for k in gui[i:i + GROUP]}, {}, lambda *_: None, gui=True)
			done.write_text("\n".join(f.relative_to(guis).as_posix() for f in guis.rglob("*.gui")), encoding="utf-8")
	lap("GUIs kept")

	def keep(k, folder):
		if k in own:
			ids, floor = classes.load_ids(cases[k], folder)
			save(making / "ids" / f"{k}.bin", ids=ids.astype(np.int32), floor=np.array(sorted(floor), dtype=np.int32))
		save(frames / f"{k}.bin", frame=frame_from(cases[k], folder))
	own, drawn = set(plain), set()
	for keys, how in ((plain, {"ids": True}), (gui, {"gui": True})):
		got, bad = step(keys, lambda k: (frames / f"{k}.bin").exists(), {}, keep, **how)
		drawn |= got
		errors.update(bad)
	lap("scenes drawn")

	def sort_pixels(k, folder):
		at = [making / "noshadow" / f"{k}.bin", making / "ids" / f"{k}.bin"]
		if not all(f.exists() for f in at):
			return
		noshadow, ids = load(at[0])["frame"].astype(np.int16), load(at[1])
		frame, noao = load(frames / f"{k}.bin")["frame"].transpose(1, 2, 0).astype(np.int16), read_view(cases[k], folder).astype(np.int16)
		places = np.isin(ids["ids"], ids["floor"]) + 2 * (np.abs(frame - noshadow).max(axis=2) > 1)
		save(sorted_ / f"{k}.bin", classes=classes.classify(frame, noshadow, noao, ids["ids"], set(ids["floor"].tolist())), places=places.astype(np.int8))
		for f in at:
			f.unlink()
	for variant, change, there, use in (
			("noshadow", {"R_OBJECT_SHADER_DIR": str(classes.sunless_shaders(HOME / "sunless", exe))}, lambda k: (making / "noshadow" / f"{k}.bin").exists() or (sorted_ / f"{k}.bin").exists(),
				lambda k, folder: save(making / "noshadow" / f"{k}.bin", frame=read_view(cases[k], folder))),
			("noao", classes.VARIANTS["noao"][1], lambda k: (sorted_ / f"{k}.bin").exists(), sort_pixels)):
		errors.update({f"{k} ({variant})": e for k, e in step([k for k in plain if k in drawn], there, change, use)[1].items()})
	lap("pixels sorted into classes")

	# (the window fits are a third of a baseline's processor time: the newest one held to the same references lends its own)
	had = {}
	for path in sorted((HOME / "bases").glob("*/base.json"), key=os.path.getmtime, reverse=True):
		other = json.loads(path.read_text(encoding="utf-8"))
		if other["rule"] == RULE and path.parent != out:
			had = {k: (path.parent / "frames" / f"{k}.bin", fit) for k, fit in other["fits"].items()
				if k in cases and other["refs"].get(k) == mark_of(reference_kept(cases[k])) and (path.parent / "frames" / f"{k}.bin").exists()}
			break
	left = [k for k in jobs if k in drawn and k not in kept.found]
	with pool_of() as pool:
		waiting = {pool.submit(hold_base, cases[k], out, had.get(k)): k for k in left}
		for f in futures.as_completed(waiting):
			row, fit, asked, mark = f.result()
			kept.add(waiting[f], [{"ask": asked, **row}, fit, mark])
	lap("held to the rule")
	return again


def print_base(base):
	rows = base["scenes"]
	now, before = ({k for k, r in rows.items() if r[f] == "matches"} for f in ("status", "published"))
	print(f"baseline {base['name']}, made {base['made']}: {len(rows)} scenes drawn ({len(base['again'])} of them twice), {len(base['errors'])} errors. "
		f"{len(now)} match; {len(before)} of them did in the published score of {base['published']}")
	for title, some in (("began to match", now - before), ("stopped matching", before - now)):
		print(f"{title}: {len(some)}")
		for k in sorted(some, key=lambda k: rows[k]["scene"]):
			print("  " + sized(rows[k]))
	for k, e in list(base["errors"].items())[:10]:
		print(f"error {k}: {e[:200]}")


def sized(row):
	"""A scene with how far it is from a match: its pixels past the floor, by how many steps at most, and its fullest tile against that
	tile's limit (its furthest too, when it is the distance that fails)."""
	(count, limit), (mean, most) = row["tile"], row["mean"]
	return (f"{row['scene']}: {row['past']} px past the floor by at most {row['steps']}, fullest tile {count}/{limit:g}"
		+ (f", mean distance {mean:.2f}/{most:.2f}" if mean > most else "") + (f", {row['crowded']} crowded and {row['far']} far tiles" if row["crowded"] + row["far"] else "")
		+ ("" if row["status"] in ("matches", "differs") else f" ({row['status']}: {row.get('why', '')[:90]})")
		+ (" (its takes vary: the window fit decides)" if row["how"] == "windows" else ""))


# --- check --------------------------------------------------------------------------------------------------------------------------

def class_index(name):
	for i, c in enumerate(classes.CLASSES):
		if c.lower() == name.lower():
			return i
	raise SystemExit(f"loop: --class is one of {', '.join(classes.CLASSES)}, not {name!r}")


def steady(row):
	return row["apart"] < classes.STEADY_SHARE


def whole_named(name):
	for w in WHOLE:
		if name and w.lower() == name.lower():
			return w
	if name:
		raise SystemExit(f"loop: --whole is one of {'; '.join(WHOLE)}, not {name!r}")


def weigher(cls=None, term=None):
	"""What a row counts for: every pixel past the floor, a class's, or those of one term of it: a place (PLACES) or a board group."""
	index, groups = class_index(cls) if cls else None, set()
	place = PLACES.index(term) if term in PLACES else None
	if term and place is None:
		groups = set(term.split(","))
		if groups - {f.stem.replace("_", "-") for f in board.GROUPS.glob("*.py")}:
			raise SystemExit(f"loop: --term is one of {'; '.join(PLACES)}, or board groups, not {term!r}")
	if term and index is None:
		raise SystemExit("loop: --term goes with --class")

	def weight(row, field="split"):
		if groups and row["scene"].split("/")[0] not in groups:
			return 0
		if index is None:
			return row["past"] if field == "split" else sum(map(sum, row[field]))
		return sum(row[field][index]) if place is None else row[field][index][place]
	return weight


def chosen(rows, count, weights, group=None):
	"""The scenes that show best what is worked on, the same for every change held to one baseline: from each half the ones with the most
	pixels of the term, then of the class (`weights`, one function each), at most three of a recipe, so that none speaks for all. For a
	group of WHOLE, its scenes. The halves take turns and the scenes with most come first, so that a check cut short is still of both."""
	sides = []
	for side in ("fit", "check"):
		some, of = [], collections.Counter()
		if group:
			some = sorted((k for k, r in rows.items() if r["whole"] == group and "split" in r and r["half"] == side), key=lambda k: (-rows[k]["past"], k))
			weights = []
		for n, weight in enumerate(weights, 1):
			left = sorted((k for k, r in rows.items() if r["half"] == side and "split" in r and steady(r) and not r["whole"] and weight(r) and k not in some), key=lambda k: (-weight(rows[k]), k))
			for k in left:
				if len(some) >= count // 2 * n // len(weights):
					break
				of[recipe(rows[k]["scene"])] += 1
				if of[recipe(rows[k]["scene"])] <= 3:
					some.append(k)
		sides.append(some)
	return [k for pair in itertools.zip_longest(*sides) for k in pair if k]


# The small check (--small): so many scenes from the whole board, so many of the matching ones that are nearest to not matching, and so many of the
# matching ones that set what the changed code names, wherever they stand: a change of ForceField loses scenes that match to the last pixel
SMALL_CHECK = 100, 100, 30
LEAST = 0.001  # a class that moves by a smaller share than this has not moved
THIN = 0.1  # an even sample with less than this part of its fair share of a class says nothing about the class (fixed 2026-12-24, before 10812e84c was held to it)
FEW = 10  # a change that shows in fewer scenes of the sample than this is one for other scenes


# A small check that the whole board contradicts is written down (small-wrong.jsonl); after OFF_AT changes of which it was wrong there are no more
# small checks. Whoever has mended it raises SMALL_VERSION: only what this version got wrong counts.
SMALL_VERSION, OFF_AT = 1, 2


def small_lines(name):
	path = HOME / name
	return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()] if path.exists() else []


def small_line(name, line):
	HOME.mkdir(parents=True, exist_ok=True)
	with (HOME / name).open("a", encoding="utf-8") as f:
		f.write(json.dumps({"version": SMALL_VERSION, "at": time.strftime("%Y-%m-%d %H:%M"), **line}) + "\n")


def small_wrongs():
	"""What this version of the small check got wrong, by change."""
	return {line["run"]: line for line in small_lines("small-wrong.jsonl") if line["version"] == SMALL_VERSION}


def run_name(run):
	"""A change on a baseline, whatever version of this file draws it."""
	return digest({k: v for k, v in run.items() if k != "loop"})[:16]


def contradicted(run, was, rows):
	"""Holds the small checks of a change to its check of the whole board. Returns a line for each answer that was wrong: the other direction, or
	"nothing moved" for what did."""
	said = [line for line in small_lines("small.jsonl") if line["run"] == run_name(run) and line["version"] == SMALL_VERSION]
	every, wrong = [k for k, r in rows.items() if "split" in r and steady(was[k]) and not was[k]["whole"]], []
	for name, cls, term, word in dict.fromkeys(tuple(answer) for line in said for answer in line["answers"]):
		weight = weigher(cls, term)
		before, after = (sum(weight(of[k]) for k in every) for of in (was, rows))
		true = "nothing moved" if abs(after - before) < LEAST * before or after == before else "worse" if after > before else "better"
		if word != true and word != "can't tell" and true != "nothing moved":
			wrong.append(f"{name}: it said {word}, the whole board is {true} ({moved_text(before, after).strip()})")
	if wrong and run_name(run) not in small_wrongs():
		small_line("small-wrong.jsonl", {"run": run_name(run), "said": said[-1]["said"], "wrong": wrong})
	return wrong


def even(rows, count, near, watched, named=None):
	"""The scenes of a small check: three lists. An even sample, the same for every change held to one baseline: each half of the board in the order of
	group and recipe, every so-manieth scene, so that each kind has its share. The matching scenes whose fullest tile is nearest its limit, which a
	change would lose first, and `watched` more of those that set what the changed code names (`named`). And NAMED scenes of `named`, matching or not: an
	even sample of each name's, the rarest first."""
	def spread(count, of):
		some = []
		for side in ("fit", "check"):
			order = sorted((k for k in of if rows[k]["half"] == side and "split" in rows[k] and steady(rows[k]) and not rows[k]["whole"]), key=lambda k: (recipe(rows[k]["scene"]), hashlib.sha1(k.encode()).hexdigest()))
			each = min(count // 2, len(order))
			some.append([order[int((i + 0.5) * len(order) / each)] for i in range(each)])
		return [k for pair in itertools.zip_longest(*some) for k in pair if k]
	some = spread(count, rows)
	guard = sorted((k for k, r in rows.items() if r["status"] == "matches" and r["how"] == "tiles" and not r["gui"] and k not in some), key=lambda k: (-rows[k]["tile"][0] / rows[k]["tile"][1], k))
	besides, names = [], sorted(named or {}, key=lambda w: (len(named[w]), w))
	for n, w in enumerate(names):
		besides += spread(max(2, (NAMED - len(besides)) // (len(names) - n)), set(named[w]) - set(besides))
	guard, left = guard[:near], [k for k in guard[near:] if k not in besides]
	for n, w in enumerate(names):
		more = set(named[w])
		more = [k for k in left if k in more][:max(1, watched // (len(names) - n))]
		guard, left, watched = guard + more, [k for k in left if k not in more], max(0, watched - len(more))
	return some, guard, besides[:NAMED]


# What the small check looks at besides: up to NAMED scenes that set what the changed code names (a property, a class, a material), if few scenes set it
NAMED, RARE = 60, 0.15
WORD = re.compile(r"\b[A-Z][a-z]+(?:[A-Z][A-Za-z0-9]*)+\b|\b[A-Z][a-z]{3,}\b")


def words_near(text, name, before=16, after=5):
	"""The names in a source around each line with `name`."""
	text = text.splitlines()
	return {w for n, line in enumerate(text) if name in line for w in WORD.findall("\n".join(text[max(0, n - before):n + after + 1]))}


def edited_words(was, now):
	"""The names in the functions and constants of a shader that an edit touches, with the comments over them."""
	was, now, found = was.splitlines(), now.splitlines(), set()
	heads = [i for i, line in enumerate(now) if re.match(r"(?:@|fn |const |override |struct |var)", line) and not (i and now[i - 1].startswith("@"))]
	for tag, _, _, start, end in difflib.SequenceMatcher(None, was, now, autojunk=False).get_opcodes():
		if tag == "equal":
			continue
		for n in range(start, max(end, start + 1)):
			first, last = max((i for i in heads if i <= n), default=n), min((i for i in heads if i > n), default=len(now))
			while first and now[first - 1].startswith("//"):
				first -= 1
			while last > n + 1 and now[last - 1].startswith("//"):
				last -= 1
			found.update(WORD.findall("\n".join(now[first:last])))
	return found


def words_of(a, exe):
	"""The names in the code that a change changes: around the constants of --set, and in the functions edited in --shaders."""
	found, names = set(), [text.partition("=")[0] for text in a.set or []]
	unread = set(names)
	for f in (board.ROOT / "crates").rglob("*.rs") if names else ():
		text = f.read_text(encoding="utf-8")
		for name in names:
			if name in text:
				found |= words_near(text, name)
				unread.discard(name)
	if unread:
		print(f"loop: NOTHING READS {', '.join(sorted(unread))} in the sources beside this file: r-object built from them ignores it, and no scene is picked by its name", file=sys.stderr)
	if a.shaders:
		folder, edits = shader_folder(a.shaders, exe)
		for name in edits:
			found |= edited_words(*((of / name).read_text(encoding="utf-8") for of in (build_shaders(exe), Path(folder))))
	return found - {"None"}


def scenes_that_set(rows, words):
	"""The scenes that set each of these names, for the names that at most RARE of the scenes set."""
	mine, of = [k for k, r in rows.items() if "split" in r and steady(r) and not r["whole"] and k in board_cases()], {}
	for k in mine if words else ():
		for w in words.intersection(WORD.findall(json.dumps({x: v for x, v in board_cases()[k].items() if x not in ("key", "name", "group")}, default=str))):
			of.setdefault(w, []).append(k)
	return {w: some for w, some in sorted(of.items()) if len(some) <= RARE * len(mine)}


def build_shaders(exe):
	"""The folder with a build's own shaders."""
	made = HOME / "shaders" / f"{hashlib.sha1(f'{exe}|{Path(exe).stat().st_mtime_ns}'.encode()).hexdigest()[:12]}"
	if not (made / "base.txt").exists():
		made.parent.mkdir(parents=True, exist_ok=True)
		part = Path(tempfile.mkdtemp(dir=made.parent))
		subprocess.run([str(exe), "shaders", str(part)], check=True, capture_output=True)
		with contextlib.suppress(OSError):
			os.replace(part, made)
	return made


def shader_folder(folder, exe):
	"""(The folder to draw with, the shaders in it that differ from the build's.) `folder` is one made by `r-object shaders`, or a checkout's
	crates/r-object/shaders: the build's own shaders are written out then, with the checkout's edits over them."""
	folder = Path(folder).resolve()
	made = build_shaders(exe)

	def texts(of):
		return {f.name: f.read_bytes().replace(b"\r\n", b"\n") for f in sorted(of.glob("*.wgsl"))}
	build, mine = texts(made), texts(folder)
	if not mine:
		raise SystemExit(f"loop: no shaders in {folder}")
	edits = {n: t for n, t in mine.items() if build.get(n) != t}
	if (folder / "base.txt").exists() or not edits:
		return folder if edits else None, sorted(edits)
	unknown = [n for n in edits if n not in build]
	if unknown:
		raise SystemExit(f"loop: {', '.join(unknown)}: the build has no such shader; a new file needs a build")
	to = made.parent / f"edit-{hashlib.sha1(b''.join(n.encode() + t for n, t in edits.items()) + made.name.encode()).hexdigest()[:12]}"
	if not to.exists():
		part = Path(tempfile.mkdtemp(dir=made.parent))
		shutil.copytree(made, part, dirs_exist_ok=True)
		for n, t in edits.items():
			(part / n).write_bytes(t)
		with contextlib.suppress(OSError):
			os.replace(part, to)
	return to, sorted(edits)


def change_of(a, exe):
	"""(The environment a change is drawn in, what the change is in words.)"""
	change, said = {}, []
	if a.shaders:
		folder, edits = shader_folder(a.shaders, exe)
		said.append(f"edited shaders: {', '.join(edits)}" if edits else "the build's own shaders: none is edited")
		if folder:
			change["R_OBJECT_SHADER_DIR"] = str(folder)
	for text in a.set or []:
		name, eq, value = text.partition("=")
		if not eq or not name.startswith("R_OBJECT_"):
			raise SystemExit(f"loop: --set takes R_OBJECT_<NAME>=<value>, not {text!r}")
		change[name] = value
		said.append(text)
	return change, said


def cmd_check(a):
	start = time.monotonic()
	folder, base = base_kept(a.base)
	was, left, sample = base["scenes"], 0, None
	exe = Path(a.r_object or base["exe"]).resolve()
	if a.keys:
		named = {r["scene"]: k for k, r in was.items()}
		wanted = [named.get(k, k) for k in a.keys.split(",")]
		unknown = [k for k in wanted if k not in was]
		if unknown:
			raise SystemExit(f"loop: not in the baseline: {', '.join(unknown[:5])}")
	elif a.small:
		if len(small_wrongs()) >= OFF_AT:
			raise SystemExit("loop: the small check is off, the whole board contradicted it for " + "; and for ".join(f"{', '.join(w['said']) or 'a build'} ({'; '.join(w['wrong'])})" for w in small_wrongs().values())
				+ ". Check without --small. (Whoever mends it raises SMALL_VERSION in loop.py)")
		sets = scenes_that_set(was, set(a.named.split(",")) if a.named else words_of(a, exe))
		spread, guard, named = even(was, *SMALL_CHECK, sets)
		wanted, sample = list(dict.fromkeys(spread + guard + named)), (set(spread), set(named), ", ".join(sets))
	elif a.all or a.gui:
		wanted = [k for k, r in was.items() if a.all or r["gui"]]
	else:
		wanted = chosen(was, a.scenes, [weigher(a.cls, a.term), weigher(a.cls)] if a.term else [weigher(a.cls)], a.whole)
		guard = [k for k in was if was[k]["status"] == "matches" and k not in set(wanted)]
		wanted += [k for k in guard if was[k]["how"] == "tiles"]
		left = len(guard) - sum(was[k]["how"] == "tiles" for k in guard)
	change, said = change_of(a, exe)
	gone = [was[k]["scene"] for k in wanted if k not in board_cases()]
	if gone:
		raise SystemExit(f"loop: this checkout's board builds {gone[0]} otherwise than the baseline's: run `loop.py prepare` with this one")
	board.log(f"loop: the board is read, {time.monotonic() - start:.1f} s")
	run, done = drawn_with(base, exe, change), False
	kept = Rows(run, marks_of(base, wanted), ["judge" if a.judge else "", a.frames or ""] if a.fresh else None, bool(a.judge or a.frames))
	try:
		with state_of(folder / "state"):
			rows, errors, again, waited, drew, judged, differ = hold_all(a, folder, base, exe, change, wanted, kept, SECONDS or None)
		done = all(k in rows for k in wanted)
	finally:
		kept.end(done)
	print(f"against main {base['commit'][:10]} (baseline {base['name']}, made {base['made']}), drawn with {'another build, ' + str(exe) if a.r_object else 'its build'}" + "".join(f"; {t}" for t in said))
	answers = report(was, rows, errors, again, a.cls, a.term, a.top, a.whole, sample)
	whole_run = len(rows) + len(errors) >= len(wanted)
	if answers and whole_run:
		small_line("small.jsonl", {"run": run_name(run), "said": said, "answers": answers})
	for line in contradicted(run, was, rows) if a.all and whole_run else ():
		print(f"THE SMALL CHECK OF THIS CHANGE WAS WRONG. {line}. Changes it was wrong about: {len(small_wrongs())}; at {OFF_AT} it is off")
	late = len(wanted) - len(rows) - len(errors)
	if late:
		print(f"CUT SHORT after {SECONDS:g} s of drawing: {late} of {len(wanted)} scenes were not drawn and are in no count above, the ones with the fewest pixels and the matching ones first. The same command goes on with them")
	others = kept.others(wanted)
	if a.fresh:
		print(f"drawn afresh: {sum(k in kept.before for k in rows)} of these scenes had a kept picture, {len(others)} of them are other pictures now")
		for k in others:
			print(f"  ANOTHER PICTURE {sized(rows[k])}; the kept one: {kept.before[k]['past']} px, {kept.before[k]['status']}")
	if left:
		print(f"not in this check: {left} matching scenes whose textures the client places anew each time, and the scenes with GUI: --all has them")
	board.log(f"loop: {len(rows)} scenes in {time.monotonic() - start - waited:.1f} s ({drew:.1f} s drawing), after {waited:.1f} s of waiting for the graphics card; r-object held {MOST[0]} MB at most, {STARTED[0]} processes")
	if a.json:
		Path(a.json).write_text(json.dumps({"base": base["name"], "change": change, "exe": str(exe), "drawn_with": run, "fresh": a.fresh, "other_pictures": [was[k]["scene"] for k in others], "missing": [was[k]["scene"] for k in wanted if k not in rows], "errors": errors, "again": again, "scenes": rows}, indent=1), encoding="utf-8")
	if a.judge:
		print(f"judged by board.score_case too: {judged} scenes, {len(differ)} verdicts or pixel counts differ" + (f"; {len(rows) - judged} not judged, their recordings are newer than the baseline" if judged < len(rows) else ""))
		for line in differ[:20]:
			print("  " + line)
	if differ:
		sys.exit(5)
	if any(e != RETAKEN for e in errors.values()):
		sys.exit(3)


RETAKEN = "its recordings were taken anew since the baseline was made"


def hold_all(a, folder, base, exe, change, wanted, kept, until):
	"""Draws the scenes with a change and holds them to the rule. Returns (the rows, the errors, the scenes drawn twice, the seconds waited, the
	seconds drawing, how many scenes board.score_case judged, a line for each verdict it gives otherwise)."""
	was, some = base["scenes"], set(wanted)
	published()
	cases = {k: c for k, c in board_cases().items() if k in some}

	def looked_at_again(k, row):
		return bool(a.judge or a.frames or was[k]["ask"] and row["status"] == "matches")
	for k in [k for k in wanted if k in kept.found and looked_at_again(k, kept.found[k]) and not kept.picture(k).exists()]:
		del kept.found[k]
	there = sum(k in kept.found for k in wanted)
	if there:
		board.log(f"loop: {there} of {len(wanted)} scenes are drawn already with this program and these settings")

	def use(k, pictures):
		c = cases[k]
		try:
			ref = reference_of(base, k)
		except Retaken:
			errors[k] = RETAKEN
			return
		frame, had = frame_from(c, pictures), None
		if k in base["fits"]:
			had = load(folder / "frames" / f"{k}.bin")["frame"], base["fits"][k]
		row, past, _ = pool.submit(hold_again, c, frame, had).result() if had else held(ref, frame)
		if "split" in was[k]:
			row["split"], row["darker"] = split(load(folder / "classes" / f"{k}.bin"), past, frame, ref["takes"][0])
		row.update({f: was[k][f] for f in ("scene", "half", "gui")}, pixels=hashlib.sha256(frame.tobytes()).hexdigest()[:16])
		kept.add(k, row, frame if looked_at_again(k, row) else None)
	errors, again, waited, drew = {}, [], 0.0, 0.0
	with pool_of(3) if any(k in base["fits"] for k in wanted) else contextlib.nullcontext() as pool:
		for gui in (False, True):
			_, bad, twice, w, d = draw_each(exe, {k: base["jobs"][k] for k in wanted if was[k]["gui"] == gui and k not in kept.found}, change, use, gui=gui, until=until)
			errors.update(bad)
			again += twice
			waited, drew = waited + w, drew + d
	rows = {k: kept.found[k] for k in wanted if k in kept.found}
	settle(rows, [k for k in rows if was[k]["ask"]], kept.frame, cases, exe, change, base["flats"], kept, lambda k: reference_of(base, k))
	if a.frames:
		Path(a.frames).mkdir(parents=True, exist_ok=True)
		for k in rows:
			shutil.copyfile(kept.picture(k), Path(a.frames) / f"{k}.bin")
	same = {k: r for k, r in rows.items() if short(mark_now(cases[k])) == base["refs"][k]} if a.judge else {}  # (board.score_case reads the recordings there are now)
	differ = judge(same, kept, cases, exe, change, base["flats"]) if a.judge else []
	for k, row in rows.items() if a.judge or a.frames else ():  # (400 KB each; the matches that settle looks at stay)
		if not was[k]["ask"] or row["status"] == "differs":
			kept.own(k).unlink(missing_ok=True)
	return rows, errors, again, waited, drew, len(same), differ


def judge(rows, kept, cases, exe, change, flats):
	"""Holds every verdict given here to board.score_case's on the same frame (written where it looks, in a folder of this run's), with the frames
	without textures it wants drawn beside them. Returns a line for each that differs."""
	run, names = kept.judged, [f"{k}-flat" for k in rows if f"{k}-flat" in flats]

	def keep(name, folder):
		save(kept.own(name), frame=planes(read_view(cases[name[:-len("-flat")]], folder)))
	draw_each(exe, {name: flats[name] for name in names if not kept.picture(name).exists()}, change, keep)

	def write(name):
		write_picture(run, cases[name[:-len("-flat")] if name.endswith("-flat") else name], kept.frame(name), name)
	with futures.ThreadPoolExecutor(THREADS) as pool:
		list(pool.map(write, [*rows, *(name for name in names if kept.picture(name).exists())]))
	for name in names:
		kept.own(name).unlink(missing_ok=True)
	differ = []
	with pool_of() as pool:
		for k, theirs in zip(rows, pool.map(board.score_case, [cases[k] for k in rows], [run] * len(rows), chunksize=4)):
			mine = rows[k]
			if mine["status"] != theirs["status"] or mine["past"] != theirs.get("pastPixels", mine["past"]):
				differ.append(f"{mine['scene']}: {mine['status']} with {mine['past']} px here, {theirs['status']} with {theirs.get('pastPixels')} px by board.py")
	return differ


def moved_text(before, now):
	return f"{before:>9d} -> {now:<9d}" + (f"{(now - before) / before * 100:+6.1f}%" if before else " " * 7)


def word_of(steps, before, fair=0):
	"""What a sample of scenes says of a class, from each scene's step in pixels and the pixels before: "better", "worse", "nothing moved", or
	"can't tell" when the steps come to less than LEAST of the pixels or to less than their own standard error. `fair`: the pixels that so many scenes
	would hold if they held as many as the board's do; with less than THIN of them they can't tell either, even if nothing moved."""
	count, sum_ = len(steps), sum(steps)
	if before < THIN * fair:
		return "can't tell"
	if not any(steps):
		return "nothing moved"
	if count < 2 or abs(sum_) < LEAST * before:
		return "can't tell"
	error = math.sqrt(sum((s - sum_ / count) ** 2 for s in steps) / (count - 1) * count)
	return "can't tell" if abs(sum_) < error else "worse" if sum_ > 0 else "better"


def first_answer(*words):
	"""One word from the even sample's and the named scenes': the first that says better or worse, for the even sample speaks for the whole board and the
	named scenes for themselves alone."""
	return next((w for w in words if w in ("better", "worse")), "nothing moved" if set(words) == {"nothing moved"} else "can't tell")


def report(was, rows, errors, again, cls, term, top, group=None, sample=None):
	"""The table: pixels past the floor by class on the two halves, the verdicts that changed, the scenes a change moved most. With a
	group of WHOLE the first table is of its scenes, and the other scenes have a second one. With a `sample` (a small check's
	even scenes, the named ones, and the names) the first table is of the even scenes, a second one of the named ones, and the first answer follows,
	which is returned: [what of, its class, its term, the word]."""
	def total(some, of, weight):
		return sum(weight(of[k]) for k in some)

	def match(row):
		return row["status"] == "matches"

	every = [k for k, r in was.items() if "split" in r and steady(r) and r["whole"] == group]

	def said(some, weight):
		"""The word of a sample's scenes. (Only the even ones speak for the board, and must hold enough of the class for that. A change that hardly
		shows in the sample may move anything elsewhere.)"""
		fair = total(every, was, weight) * len(some) / len(every) if some is still and every else 0
		word = word_of([weight(rows[k]) - weight(was[k]) for k in some], total(some, was, weight), fair)
		return "can't tell" if word == "nothing moved" and sum(shown) < FEW else word

	def table(title, some):
		sides = [[k for k in some if was[k]["half"] == side] for side in ("fit", "check")]
		print(f"{title:26s}  {'fit half, ' + str(len(sides[0])) + ' scenes':31s}  check half, {len(sides[1])} scenes")
		places = [(f"  {place}", weigher(cls, place)) for place in PLACES] if cls and cls.lower() != "sky" else []
		terms = [(f"  {term}", weigher(cls, term))] if term and term not in PLACES else []
		for name in [*classes.CLASSES, None]:
			mine = bool(cls and name and name.lower() == cls.lower())
			for title, weight in [(name or "all classes", weigher(name)), *(places + terms if mine else [])]:
				cells = [moved_text(total(side, was, weight), total(side, rows, weight)) for side in sides]
				word = said(some, weight) if sample else ""
				print(f"{'>' if mine and title.strip() == (term or name) else ' '} {title:24s}  {cells[0]:31s}  {cells[1]:31s}  {word}".rstrip())

	classed = [k for k, r in rows.items() if "split" in r]
	steadily, answers = [k for k in classed if steady(was[k])], None
	still = [k for k in steadily if was[k]["whole"] == group and (sample is None or k in sample[0])]
	both = [some for some in (still, [k for k in steadily if sample and k in sample[1]]) if some]
	shown = [sum(rows[k]["split"] != was[k]["split"] for k in some) for some in both]
	table(group or "pixels past the floor", still)
	if sample:
		for some in both[1:]:
			table(f"that set {sample[2]}", some)
		def answer(weight):
			return first_answer(*(said(some, weight) for some in both))
		answers = [[name or "all classes", name, None, answer(weigher(name))] for name in [*classes.CLASSES, None]] + ([[f"{cls} ({term})", cls, term, answer(weigher(cls, term))]] if term else [])
		print("FIRST ANSWER: " + ", ".join(f"{name}: {word}" for name, _, _, word in answers))
		print(f"  the change shows in {shown[0]} of {len(still)} scenes spread over the board" + "".join(f" and in {n} of {len(some)} that set {sample[2]}" for n, some in zip(shown[1:], both[1:])))
		unsure = [name for name, _, _, word in answers if word == "can't tell"]
		if unsure:
			print(f"  CAN'T TELL is not \"no change\": only --all says what the change does to {', '.join(unsure)}")
		print("  This is for choosing between tries. It never replaces --all before a landing")
		if sum(shown) < FEW:
			print("  TOO FEW to go by: it may show in scenes that are not here. --with <a property, class or material it acts on> takes those that set it")
	if group:
		table("the other scenes", [k for k in steadily if not was[k]["whole"]])
	weight, what = weigher(cls, term), group or (cls or "all classes") + (f" ({term})" if term else "")
	dark = [100 * sum(weight(of[k], "darker") for k in still) / max(1, total(still, of, weight)) for of in (was, rows)]
	print(f"r-object is the darker one in {dark[0]:.0f}% -> {dark[1]:.0f}% of the pixels of {what}")
	for title, some in (*((w, [k for k in steadily if was[k]["whole"] == w]) for w in WHOLE if w != group),
			(f"takes {classes.STEADY_SHARE:.0%} or more apart", [k for k in classed if not steady(was[k])]), ("with GUI", [k for k in rows if was[k]["gui"]])):
		if some:
			print(f"counted apart, {title}: {len(some)} scenes, {' '.join(moved_text(total(some, was, weigher()), total(some, rows, weigher())).split())}")
	guard = [k for k in rows if match(was[k])]
	lost, gained = [k for k in guard if not match(rows[k])], [k for k in rows if match(rows[k]) and not match(was[k])]
	print(f"scenes that match: {len(guard)} of these before, {len(lost)} lost, {len(gained)} gained")
	for k in lost:
		print(f"  LOST {sized(rows[k])}; before: {was[k]['past']} px, {was[k]['tile'][0]}/{was[k]['tile'][1]:g}")
	for k in gained[:20]:
		print(f"  gained {sized(rows[k])}; before: {was[k]['past']} px, {was[k]['tile'][0]}/{was[k]['tile'][1]:g}")
	early = [k for k, r in was.items() if r.get("published") == "matches" and not match(r)]
	if early:
		print(f"already lost on main, before this change (they match in the published score): {len(early)}")
		for k in early:
			print(f"  {sized(was[k])}" + ("" if k not in rows else "; matches again now" if match(rows[k]) else f"; now {rows[k]['past']} px, {rows[k]['tile'][0]}/{rows[k]['tile'][1]:g}"))
	fuller = sorted((k for k in guard if match(rows[k]) and rows[k]["tile"][0] > was[k]["tile"][0]), key=lambda k: -rows[k]["tile"][0] / rows[k]["tile"][1])
	if fuller:
		print(f"  {len(fuller)} still match with a fuller tile: " + ", ".join(f"{was[k]['scene']} {was[k]['tile'][0]} -> {rows[k]['tile'][0]}/{rows[k]['tile'][1]:g}" for k in fuller[:3]))
	steps = sorted((weight(rows[k]) - weight(was[k]), k) for k in still)
	print(f"{what}, by scene: {sum(s < 0 for s, _ in steps)} have fewer pixels, {sum(s > 0 for s, _ in steps)} more, {sum(s == 0 for s, _ in steps)} as many")
	named = [s for s in steps if was[s[1]]["half"] == "fit"]  # (the check half's scenes are not for looking at)
	for title, some in (("fell most, fit half", [s for s in named[:top] if s[0] < 0]), ("rose most, fit half", [s for s in reversed(named[-top:]) if s[0] > 0])):
		if some:
			print(f"  {title}: " + ", ".join(f"{was[k]['scene']} {weight(was[k])} -> {weight(rows[k])}" for _, k in some))
	if again:
		print(f"drawn twice after a failure: {len(again)} ({', '.join(was[k]['scene'] for k in again[:5])})")
	for k, e in list(errors.items())[:10]:
		print(f"NOT DRAWN, in no count above: {was[k]['scene']}: {e[:200]}")
	return answers


def look(base, k, folder, cls, term):
	"""r-object minus Roblox at the median pixel past the floor of a class (and place) in one scene, by channel."""
	import numpy as np
	ref, frame, sorted_ = reference_of(base, k), load(folder / "frames" / f"{k}.bin")["frame"], load(folder / "classes" / f"{k}.bin")
	mine = hold(ref, frame)[0]
	if cls:
		mine &= sorted_["classes"] == class_index(cls)
	if term in PLACES:
		mine &= sorted_["places"] == PLACES.index(term)
	return [int(v) for v in np.median(frame[:, mine].astype(np.int16) - ref["takes"][0][:, mine], axis=1)]


def tally(looks):
	"""How many scenes are off by how much, darkest first."""
	bins = collections.Counter()
	for look_ in looks:
		mean = sum(look_) / 3
		tint = max(look_) - min(look_) > 2 and max(look_) - min(look_) > abs(mean) / 2
		bins["tinted (the channels differ by more than 2)" if tint else "darker by over 8" if mean < -8 else "darker by 3 to 8" if mean < -3 else "darker by up to 3" if mean < 0
			else "lighter by up to 3" if mean <= 3 else "lighter by 3 to 8" if mean <= 8 else "lighter by over 8"] += 1
	return ", ".join(f"{n} {what}" for what, n in bins.most_common())


def cmd_scenes(a):
	_, base = base_kept(a.base)
	if a.json:
		print(json.dumps({k: base[k] for k in ("name", "commit", "exe", "made")} | {"stale": published()[0] != base["published"], "classes": classes.CLASSES, "places": PLACES, "whole": list(WHOLE),
			"scenes": [r | {"key": k, "steady": steady(r)} for k, r in base["scenes"].items()]}))
		return
	if not a.cls and not a.whole:
		print_base(base)
		return
	weight = weigher(a.cls, a.term)
	rows = {k: r for k, r in base["scenes"].items() if "split" in r and steady(r) and r["whole"] == a.whole and (not a.half or r["half"] == a.half)}
	print(f"{a.whole or a.cls}{f' ({a.term})' if a.term else ''}: {sum(map(weight, rows.values()))} px past the floor in {sum(bool(weight(r)) for r in rows.values())} of {len(rows)} scenes")
	groups = collections.Counter()
	for r in rows.values():
		groups[r["scene"].split("/")[0]] += weight(r)
	print("by board group: " + ", ".join(f"{g} {n}" for g, n in groups.most_common(8) if n))
	published()
	some = dict(sorted(((k, r) for k, r in rows.items() if weight(r)), key=lambda kr: -weight(kr[1]))[:max(a.top, 60)])
	folder = base_kept(a.base)[0]
	with futures.ThreadPoolExecutor(THREADS) as pool:
		looks = dict(zip(some, pool.map(lambda k: look(base, k, folder, a.cls, a.term), some)))
	print(f"in the {len(some)} scenes with the most, r-object minus Roblox (the median pixel of a scene, red green blue): " + tally(looks.values()))
	for k, r in list(some.items())[:a.top]:
		print(f"  {r['half']:5s} {weight(r):7d} px, r-object darker in {100 * weight(r, 'darker') / max(1, weight(r)):3.0f}%, by {' '.join(f'{v:+d}' for v in looks[k])}; {sized(r)}")


def cmd_show(a):
	"""Pictures of scenes, for eyes: Roblox, r-object's baseline, with a change r-object with it, and where they are past the floor."""
	import numpy as np
	from PIL import Image, ImageDraw
	folder, base = base_kept(a.base)
	named = {r["scene"]: k for k, r in base["scenes"].items()}
	keys = [named.get(s, s) for s in a.scenes]
	unknown = [k for k in keys if k not in base["scenes"]]
	if unknown:
		raise SystemExit(f"loop: not in the baseline: {', '.join(unknown)}")
	closed = [base["scenes"][k]["scene"] for k in keys if half(base["scenes"][k]["scene"]) == "check"]
	if closed and not a.judge:
		raise SystemExit(f"loop: in the check half, which nothing is read off or fitted to: {', '.join(closed)} (--judge shows them, to judge a finished change)")
	exe = Path(a.r_object or base["exe"]).resolve()
	change, said = change_of(a, exe)
	published()
	cases = {k: c for k, c in board_cases().items() if k in keys}
	new, errors = {}, {}
	if said or a.r_object:
		with state_of(folder / "state"):
			for gui in (False, True):
				got, bad = draw_each(exe, {k: base["jobs"][k] for k in keys if base["scenes"][k]["gui"] == gui}, change, lambda k, f: frame_from(cases[k], f), gui=gui)[:2]
				new.update(got)
				errors.update(bad)
	out = Path(a.out).resolve()
	out.mkdir(parents=True, exist_ok=True)
	index, place = class_index(a.cls) if a.cls else None, PLACES.index(a.term) if a.term in PLACES else None
	for k in keys:
		if k in errors:
			print(f"NOT DRAWN: {base['scenes'][k]['scene']}: {errors[k][:200]}")
			continue
		ref, main = reference_of(base, k), load(folder / "frames" / f"{k}.bin")["frame"]
		sorted_ = load(folder / "classes" / f"{k}.bin") if index is not None and (folder / "classes" / f"{k}.bin").exists() else None
		mine = None if sorted_ is None else (sorted_["classes"] == index) & (True if place is None else sorted_["places"] == place)
		take, shown, maps = ref["takes"][0], [("Roblox", ref["takes"][0]), ("r-object, main", main)] + ([("r-object, changed", new[k])] if k in new else []), []
		for title, frame in shown[1:]:
			past = hold(ref, frame)[0]
			strong, dark = past if mine is None else past & mine, frame.sum(axis=0, dtype=np.int32) < take.sum(axis=0, dtype=np.int32)
			where = np.repeat((take.mean(axis=0) * 0.35 + 30).astype(np.uint8)[None], 3, axis=0)
			for some, colour in ((past & ~strong, (120, 120, 60)), (strong & dark, (255, 70, 50)), (strong & ~dark, (70, 150, 255))):
				where[:, some] = np.array(colour, dtype=np.uint8)[:, None]
			maps.append((title, where, strong))
		# (the second row: four times the size, the part of the picture that holds the most of it on main)
		h, w = take.shape[1:]
		ch, cw, sums = h // 4, w // 4, board.integral(maps[0][2])
		y, x = max(((y, x) for y in range(0, h - ch + 1, 8) for x in range(0, w - cw + 1, 8)), key=lambda at: board.box_sum(sums, at[0], at[0] + ch, at[1], at[1] + cw))
		sheet = Image.new("RGB", (len(shown) * (w + 4) - 4, 3 * (h + 14)), (20, 20, 20))
		pen = ImageDraw.Draw(sheet)

		def put(column, row, title, picture):
			at = column * (w + 4), row * (h + 14)
			sheet.paste(picture, (at[0], at[1] + 14))
			pen.text((at[0] + 2, at[1] + 1), title, fill=(255, 255, 255))
			if row != 1:
				pen.rectangle((at[0] + x - 1, at[1] + 13 + y, at[0] + x + cw, at[1] + 14 + y + ch), outline=(255, 230, 0))
		for column, (title, frame) in enumerate(shown):
			picture = Image.fromarray(frame.transpose(1, 2, 0))
			put(column, 0, title, picture)
			put(column, 1, f"{title}: the yellow frame, 4 times the size", picture.crop((x, y, x + cw, y + ch)).resize((cw * 4, ch * 4), Image.NEAREST))
		for column, (title, where, _) in enumerate(maps, 1):
			put(column, 2, f"{title}: past the floor", Image.fromarray(where.transpose(1, 2, 0)))
		png = out / (base["scenes"][k]["scene"].replace("/", "--") + ".png")
		sheet.save(png)
		print(f"{png}  (red: r-object is darker than Roblox, blue: lighter{', olive: other classes' if mine is not None else ''})")


def main():
	p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
	sub = p.add_subparsers(dest="cmd", required=True)
	s = sub.add_parser("prepare", help="draw every scored scene with main's build: what check compares with")
	s.add_argument("--r-object", required=True)
	s.add_argument("--commit", required=True)
	s = sub.add_parser("check", help="what a change does")
	s.add_argument("--scenes", type=int, default=300, help="how many scenes that show the class (default 300); every scene that matches is drawn beside them")
	s.add_argument("--all", action="store_true", help="every scored scene, those with GUI too")
	s.add_argument("--small", action="store_true", help="a first answer, for choosing between tries: an even sample of the whole board and the matching scenes nearest their limit. A landing needs --all")
	s.add_argument("--with", dest="named", help="with --small: scenes that set these properties, classes or materials too, instead of those that the changed code names")
	s.add_argument("--gui", action="store_true", help="the scenes with GUI alone")
	s.add_argument("--keys", help="these scenes alone, as group/name or key")
	s.add_argument("--judge", action="store_true", help="board.score_case judges every frame as well")
	s.add_argument("--json", help="write every scene's row here")
	s.add_argument("--frames", help="keep the frames here")
	s.add_argument("--fresh", action="store_true", help="take no kept row: draw every scene again, and say which pictures are others than the kept ones")
	s = sub.add_parser("scenes", help="the scenes with most of a class; without --class, what the baseline says")
	s.add_argument("--half", choices=("fit", "check"))
	s.add_argument("--json", action="store_true", help="the whole baseline's rows")
	s = sub.add_parser("show", help="pictures of scenes: Roblox, r-object, the change, and where they differ")
	s.add_argument("scenes", nargs="+")
	s.add_argument("--out", required=True)
	s.add_argument("--judge", action="store_true", help="a finished change is judged: scenes of the check half may be shown too")
	for name in ("check", "show"):
		sub.choices[name].add_argument("--shaders", help="edited shaders: a checkout's crates/r-object/shaders, or a folder made by `r-object shaders`")
		sub.choices[name].add_argument("--set", action="append", help="R_OBJECT_TUNE_...=value: a constant set at run time")
		sub.choices[name].add_argument("--r-object", help="another build than the baseline's")
	for name in ("check", "scenes", "show"):
		sub.choices[name].add_argument("--class", dest="cls", help=", ".join(classes.CLASSES))
		sub.choices[name].add_argument("--term", help=f"one part of a class: {'; '.join(PLACES)}; or board groups")
		sub.choices[name].add_argument("--base", help="another baseline than the latest")
	for name in ("check", "scenes"):
		sub.choices[name].add_argument("--top", type=int, default=5)
		sub.choices[name].add_argument("--whole", type=whole_named, help=f"instead of a class, scenes that are wrong as a whole: {'; '.join(WHOLE)}")
	a = p.parse_args()
	if getattr(a, "whole", None) and a.cls:
		p.error("--whole goes without --class")
	if getattr(a, "whole", None) and getattr(a, "small", False):
		p.error("--small has no scenes of --whole's groups")
	sign("speaks", True)
	{"prepare": cmd_prepare, "check": cmd_check, "scenes": cmd_scenes, "show": cmd_show}[a.cmd](a)


if __name__ == "__main__":
	main()
