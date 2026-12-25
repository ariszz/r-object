"""r-object's scene board (tools/board/README.md): scenes built in code, drawn by r-object and compared pixel by pixel with
recorded Roblox frames under their own noise floor.

    python tools/board/board.py list [--groups a,b]
    python tools/board/board.py render --r-object <r-object.exe> [--groups a,b] [--run <name>]
    python tools/board/board.py score [--groups a,b] [--run <name>] [--frames] [--write]
    python tools/board/board.py check

render draws every case with r-object into BOARD_RUNS/<run>; score compares them with the recorded Roblox frames in
BOARD_CACHE and, with --write, writes board.json (and with --frames the page's frames) here; check is that the frames
board.json names are there.
"""

import argparse
import base64
import concurrent.futures as futures
import hashlib
import importlib.util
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
import uuid
import zlib
from contextlib import ExitStack
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SCENES = HERE / "scenes"
# Place files a case's scene is (kit.case place_file)
PLACES = HERE / "places"
GROUPS = HERE / "groups"
CACHE = Path(os.environ.get("BOARD_CACHE", "board-cache"))
RUNS = Path(os.environ.get("BOARD_RUNS", "board-runs"))
# This machine's r-interface, r-engine and session queue (BOARD_CACHE/machine.json: rInterface, rInterfaceBin, rEngine,
# sessionQueue).
MACHINE = json.loads((CACHE / "machine.json").read_text()) if (CACHE / "machine.json").exists() else {}


# The recording the Roblox frames come from (BOARD_CACHE/client.json): `id` names its folder under refs/, `build`, `studio`
# and `source` are what board.json and the page say about it.
CLIENT = json.loads((CACHE / "client.json").read_text(encoding="utf-8")) if (CACHE / "client.json").exists() else None
# A case from another recording (render and score --refs-from): key -> client entry. Its takes are under
# BOARD_CACHE/refs/<its id>/<key>, or <directory>/<key> for a recording kept in its own folder.
REFS_FROM = {}
# Scenes that draw a downloaded texture, each with the recorder's takes whose own log shows every texture it draws loaded
# (render and score --checked-takes): no other take of the recorder's may score them
CHECKED_TAKES = {}
# Scenes whose textures the client places anew every time a part is made (score --texture-spreads; textures.py, README.md "Textures that move"):
# how far the client's own pictures lie apart on each of the figures their textured parts are judged by. `images` reads the material images
# Roblox's Materials page lists (score --texture-images).
TEXTURES = {"scenes": {}, "images": None}
SCHEMA = 1


def log(*parts):
	print(*parts, file=sys.stderr, flush=True)


# --- cases -----------------------------------------------------------------------------------------------------

def source(name):
	return (SCENES / f"{name}.luau").read_text(encoding="utf-8").replace("\r\n", "\n")


def load_groups(only=None, per_group=0):
	"""Every group module in groups/ (sorted by file name), as (id, title, cases)."""
	sys.path.insert(0, str(HERE))
	out = []
	mods = []
	restorable = restored()
	for path in sorted(GROUPS.glob("*.py")):
		if path.name.startswith("_"):
			continue
		gid = path.stem.replace("_", "-")
		if only and gid not in only:
			continue
		spec = importlib.util.spec_from_file_location(f"board_group_{path.stem}", path)
		mod = importlib.util.module_from_spec(spec)
		spec.loader.exec_module(mod)
		mods.append((getattr(mod, "ORDER", 50), gid, mod))
	for _, gid, mod in sorted(mods, key=lambda m: (m[0], m[1])):
		cases = mod.cases()
		names = [c["name"] for c in cases]
		dupes = {n for n in names if names.count(n) > 1}
		if dupes:
			raise SystemExit(f"board: group {gid} names {sorted(dupes)} twice")
		for c in cases:
			c["group"] = gid
			c["key"] = case_key(c)
			check_restored(gid, c, restorable)
		if per_group:
			cases = cases[:: max(1, len(cases) // per_group)][:per_group]
		out.append((gid, mod.TITLE, cases))
	return out


def restored():
	"""The Lighting properties board.reset puts back before every case: board.LIGHTING's keys and the three it sets
	apart. A client keeps whatever a case sets into the next case, so a case may set only these."""
	text = source("_board")
	table = re.search(r"board\.LIGHTING = \{(.*?)\n\}", text, re.S).group(1)
	names = set(re.findall(r"^\t(\w+) =", table, re.M))
	return names | {"LightingStyle", "PrioritizeLightingQuality", "Technology"}


def check_restored(gid, c, restorable):
	extra = {pair[0] for pair in c["context"].get("lighting") or []} - restorable
	if extra:
		raise SystemExit(f"board: {gid}/{c['name']} sets Lighting.{', '.join(sorted(extra))}, which board.reset does not put "
			"back, so it would leak into the next case in the client: add it to board.LIGHTING in scenes/_board.luau")


def all_cases(only=None, per_group=0):
	return [c for _, _, cases in load_groups(only, per_group) for c in cases]


def code(text):
	"""Luau source without its blank lines, whole-line comments and trailing spaces: what runs, so a reworded comment
	keeps every case's references."""
	return "\n".join(line.rstrip() for line in text.splitlines() if line.strip() and not line.lstrip().startswith("--"))


def case_key(c):
	"""What decides a case's pixels: its scene's sources, Context, camera, size, quality, settle and frames."""
	body = {"prelude": code(source("_board")), "builder": code(source(c["scene"])), "context": c["context"],
		"camera": c["camera"], "size": c["size"], "quality": c["quality"], "settle": c["settle"], "frames": c["frames"]}
	if "time" in c:
		body["time"] = c["time"]
	if c.get("place_file"):
		body["place_file"] = hashlib.sha256((PLACES / c["place_file"]).read_bytes()).hexdigest()
	if c.get("gui"):
		body["gui"] = True
	return hashlib.sha256(json.dumps(body, sort_keys=True, separators=(",", ":")).encode()).hexdigest()[:24]


def luau(v):
	"""A JSON-like value as a Luau literal."""
	if v is None:
		raise ValueError("board: a case's Context may not hold null")
	if v is True:
		return "true"
	if v is False:
		return "false"
	if isinstance(v, int):
		return str(v)
	if isinstance(v, float):
		if not math.isfinite(v):
			raise ValueError("board: a case's Context may not hold inf or nan")
		return repr(v)
	if isinstance(v, str):
		out = []
		for ch in v:
			if ch in "\\\"":
				out.append("\\" + ch)
			elif ch == "\n":
				out.append("\\n")
			elif 32 <= ord(ch) < 127:
				out.append(ch)
			else:
				out.append("\\u{%x}" % ord(ch))
		return '"' + "".join(out) + '"'
	if isinstance(v, (list, tuple)):
		return "{" + ", ".join(luau(x) for x in v) + "}"
	if isinstance(v, dict):
		return "{" + ", ".join(f"[{luau(k)}] = {luau(x)}" for k, x in v.items()) + "}"
	raise TypeError(f"board: cannot write {type(v)} as Luau")


# Enum values a MaterialService place needs (lune's Enum, the client's 0.747 API)
ENUM_VALUES = {
	"Material": {"Plastic": 256, "SmoothPlastic": 272, "Neon": 288, "Wood": 512, "WoodPlanks": 528, "Marble": 784,
		"Basalt": 788, "Slate": 800, "CrackedLava": 804, "Concrete": 816, "Limestone": 820, "Granite": 832, "Pavement": 836,
		"Brick": 848, "Pebble": 864, "Cobblestone": 880, "Rock": 896, "Sandstone": 912, "CorrodedMetal": 1040,
		"DiamondPlate": 1056, "Foil": 1072, "Metal": 1088, "Grass": 1280, "LeafyGrass": 1284, "Sand": 1296, "Fabric": 1312,
		"Snow": 1328, "Mud": 1344, "Ground": 1360, "Asphalt": 1376, "Salt": 1392, "Ice": 1536, "Glacier": 1552,
		"Glass": 1568, "ForceField": 1584, "Air": 1792, "Water": 2048, "Cardboard": 2304, "Carpet": 2305,
		"CeramicTiles": 2306, "ClayRoofTiles": 2307, "RoofShingles": 2308, "Leather": 2309, "Plaster": 2310, "Rubber": 2311},
	"MaterialPattern": {"Regular": 0, "Organic": 1},
}


def xml_text(v):
	return str(v).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")


def xml_prop(name, v):
	"""One property of a MaterialService place in Roblox's XML form."""
	if isinstance(v, bool):
		return f'<bool name="{name}">{"true" if v else "false"}</bool>'
	if isinstance(v, (int, float)):
		return f'<float name="{name}">{float(v)!r}</float>'
	if isinstance(v, str):
		if name.endswith("Map") or name in ("EmissiveMask", "TexturePack"):
			return f'<Content name="{name}"><url>{xml_text(v)}</url></Content>'
		return f'<string name="{name}">{xml_text(v)}</string>'
	if isinstance(v, dict) and "$e" in v:
		kind, item = v["$e"].split(".")
		return f'<token name="{name}">{ENUM_VALUES[kind][item]}</token>'
	if isinstance(v, dict) and "$c3" in v:
		r, g, b = v["$c3"]
		return f'<Color3 name="{name}"><R>{r}</R><G>{g}</G><B>{b}</B></Color3>'
	raise SystemExit(f"board: no place form for {name} = {v!r}")


def r_object_side(c):
	"""The Context r-object's script gets, and the MaterialService place r-object takes with --materials-from (or None).
	MaterialService's state (Use2022Materials, a MaterialVariant's BaseMaterial, the base material overrides) needs a
	capability r-object's scripts don't run with, so r-object takes it the way it takes a saved place's MaterialService. The
	client builds it from the same specs in its job (identity 8). Context.side tells the prelude which side it is on."""
	ctx = json.loads(json.dumps(c["context"]))
	ctx["side"] = "r-object"
	world = ctx.get("world") or []
	variants = [s for s in world if s.get("parent") == "MaterialService"]
	writes = [t for t in ctx.get("services") or [] if t[0] == "MaterialService"]
	if not variants and not writes:
		return ctx, None
	ctx["world"] = [s for s in world if s.get("parent") != "MaterialService"]
	ctx["services"] = [t for t in ctx.get("services") or [] if t[0] != "MaterialService"]
	props = {"Use2022Materials": True}
	props.update({name: value for _, name, value in writes})
	out = ['<roblox version="4">', '<Item class="MaterialService" referent="RBXMS"><Properties>',
		'<string name="Name">MaterialService</string>']
	for name, value in props.items():
		out.append(xml_prop("Use2022MaterialsXml" if name == "Use2022Materials" else name, value))
	out.append("</Properties>")
	for k, spec in enumerate(variants):
		if spec["class"] != "MaterialVariant" or spec.get("children"):
			raise SystemExit(f"board: {c['group']}/{c['name']}: MaterialService holds only MaterialVariants here")
		out.append(f'<Item class="MaterialVariant" referent="RBXMV{k}"><Properties>')
		out.extend(xml_prop(name, value) for name, value in spec["props"])
		out.append("</Properties></Item>")
	out.append("</Item>\n</roblox>\n")
	return ctx, "\n".join(out)


# Roblox's own GUI (README.md "GUI cases"). A script r-object runs is a recording of play, over which r-object draws that GUI (the
# top bar, the player list) when r-interface is there, as a GUI case's client does with its core scripts. Both sides turn it
# off as a game would, which leaves what a player's client leaves (notes/render.md "Roblox's own GUI").
NO_CHROME = ('\tpcall(function()\n\t\tlocal starter = game:GetService("StarterGui")\n'
	'\t\tstarter:SetCoreGuiEnabled(Enum.CoreGuiType.All, false)\n\t\tstarter:SetCore("TopbarEnabled", false)\n\tend)\n')
# Lighting properties r-object's scripts cannot write (the prelude's write is skipped there), given to r-object as playback sets
# instead, as the client has them after loading the case's place (lighting_sets). Enum items by their number
# (LightingStyle Realistic 0, Soft 1; Technology Legacy 0 to Future 4).
SET_ON_R_OBJECT = {"LightingStyle": {"LightingStyle.Realistic": 0, "LightingStyle.Soft": 1}, "PrioritizeLightingQuality": None,
	"Technology": {"Technology.Legacy": 0, "Technology.Voxel": 1, "Technology.Compatibility": 2,
		"Technology.ShadowMap": 3, "Technology.Future": 4}}


def lighting_sets(c):
	"""The three as the client has them once it has loaded the case's place. The place file holds what the case names (Future,
	Realistic and true where it names none) and no RBX_LightingTechnologyUnifiedMigration attribute, so loading it turns its
	Technology into LightingStyle and PrioritizeLightingQuality as r-object's own place loader does (scene/environment.rs
	migrate_lighting_style): Future Realistic and true, ShadowMap Soft and true, any other Soft and false, whatever the file
	saves of the two. The client's frames show it: in the lighting-style group's room and yard, the frames of one Technology
	are identical whatever LightingStyle and PrioritizeLightingQuality the place saves (the board's recorded client frames, two takes each)."""
	named = {name: value for name, value in c["context"].get("lighting") or [] if name in SET_ON_R_OBJECT}
	if not named:
		return []
	technology = SET_ON_R_OBJECT["Technology"][named["Technology"]["$e"]] if "Technology" in named else 4
	style, prioritize = {4: (0, True), 3: (1, True)}.get(technology, (1, False))
	return ["--set", f"Lighting.Technology={technology}", "--set", f"Lighting.LightingStyle={style}",
		"--set", f"Lighting.PrioritizeLightingQuality={'true' if prioritize else 'false'}"]


def r_object_script(c, ctx=None):
	"""The .luau input r-object renders for a case: the prelude, the case's Context (r-object's side of it) and its builder."""
	ctx = r_object_side(c)[0] if ctx is None else ctx
	return (f"local board = (function()\n{source('_board')}\nend)()\nlocal CONTEXT = {luau(ctx)}\n"
		f"local build = (function()\n{source(c['scene'])}\nend)()\nreturn function(_)\n{NO_CHROME}\treturn build(CONTEXT)\nend\n")


# --- r-object -------------------------------------------------------------------------------------------------------

def run_dir(name):
	return RUNS / name


def r_object_env(c):
	"""r-object's environment for a case. A GUI case is drawn with r-interface (machine.json `rInterface`, an r-interface checkout, and `rInterfaceBin`,
	its built engine, so r-interface never builds itself) through an r-object service of its own (r-object keeps one per state dir, with the
	environment of the render that started it); any other case with no r-interface at all, so r-object draws no GUI of Roblox's."""
	env = dict(os.environ)
	env.setdefault("R_OBJECT_STORE", "0")
	state = env.get("R_OBJECT_STATE_DIR") or str(RUNS.parent / "r-object-state")
	for name in ("R_OBJECT_R_INTERFACE", "R_INTERFACE_HOME", "R_INTERFACE_BIN"):
		env.pop(name, None)
	if c.get("gui"):
		if not (MACHINE.get("rInterface") and MACHINE.get("rInterfaceBin")):
			raise SystemExit(f"board: {c['group']}/{c['name']} shows GUI, which r-object draws with r-interface: name an r-interface checkout and its "
				f"built engine as `rInterface` and `rInterfaceBin` in {CACHE / 'machine.json'}")
		env.update(R_OBJECT_R_INTERFACE=MACHINE["rInterface"], R_INTERFACE_BIN=MACHINE["rInterfaceBin"], R_OBJECT_STATE_DIR=state + "-gui")
	else:
		env["R_OBJECT_STATE_DIR"] = state
		# (with none of the three set, r-object still looks for an r-interface beside its checkout and on PATH, and a checkout found
		# there builds itself; a path that is no r-interface makes it skip every GUI instead, Roblox's own included)
		env["R_OBJECT_R_INTERFACE"] = str(RUNS.parent / "no-r-interface")
	if MACHINE.get("rEngine"):
		env.setdefault("R_OBJECT_R_ENGINE", MACHINE["rEngine"])
	return env


def gui_mismatch(c, guis):
	"""Why r-object's frame of a case cannot stand, as far as GUI goes, or None: a case not marked GUI whose world has GUI
	r-object skipped for want of r-interface (kit.shows_gui missed it) or that r-object drew any GUI on; a GUI case whose GUI r-object skipped.
	(Roblox's own GUI, "CoreGui", is skipped in every case drawn without r-interface.)"""
	skipped = [s for s in guis.get("skipped") or [] if s.get("path") != "CoreGui" and "r-interface" in (s.get("reason") or "")]
	if not c.get("gui"):
		if skipped:
			return (f"shows GUI r-object skipped ({', '.join(s.get('path', '?') for s in skipped[:4])}) but is not a GUI case: "
				"kit.shows_gui missed it, so give the case gui=True")
		if guis.get("drawn"):
			return f"r-object drew GUI ({', '.join(guis['drawn'][:4])}) in a case that is not a GUI case: is r-interface set in the environment?"
		return None
	if skipped:
		return f"a GUI case whose GUI r-object skipped: {json.dumps(skipped)[:300]}"
	return None


EMITTERS = {"Fire", "Smoke", "Sparkles", "ParticleEmitter", "Explosion"}


def emits(c):
	"""Whether a case's Context builds something that emits over time (EMITTERS)."""
	def walk(specs):
		return any(spec.get("class") in EMITTERS or walk(spec.get("children")) for spec in specs or [])
	return walk((c.get("context") or {}).get("world"))


def render_camera(c, size):
	# The client sets Camera.FieldOfView, while --camera draws the value as given.
	cam = {"mode": "lookAt", **c["camera"]}
	# The recorded frame may be the centre of a larger view (recorded_view): r-object then draws that view, with the field
	# of view that puts the case's frame in its centre, and its frame is cut the same way. What follows the view's size
	# (the glow's reach, GUI laid out in pixels) is then drawn for the same view on both sides.
	if size != tuple(c["size"]):
		cam["fov"] = math.degrees(2 * math.atan(math.tan(math.radians(cam["fov"]) / 2) * size[1] / c["size"][1]))
		if cam["fov"] > 120.0:
			raise ValueError(f"its recorded frame is the centre of a {size[0]}x{size[1]} view, which needs a field of view of {cam['fov']:.1f}")
	# Camera.FieldOfView "is clamped between 1 and 120 degrees" (the Camera reference), and the client clamps the value it
	# sets, the whole view's: a case narrower than 1 degree shows its frame at the view's 1 degree
	cam["fov"] = min(max(cam["fov"], 1.0), 120.0)
	return cam


def needs_flat(c):
	return has_maps(c) and not c.get("place_file")


DRAWING = {}  # frame -> the lock of whoever draws it (render_case)
SHARING_FAILED = set()  # (pool, reason) already told (tell_once)


def write_new(path, text):
	"""Writes `path` as a new file: a run may hold another run's files as hard links, and writing into one would change both."""
	new = path.with_name(f"{path.name}.{os.getpid()}-{threading.get_ident()}")
	new.write_text(text, encoding="utf-8")
	new.replace(path)


def pack(text):
	"""A long text as <name>.given.json keeps it: deflated (read_given opens it again)."""
	return {"deflate": base64.b85encode(zlib.compress(text.encode(), 9)).decode()}


# --- frames that are there already ---

def frame_pool():
	"""The folder of frames several runs share, or None: off, unless whoever starts the drawing names one in BOARD_FRAME_POOL. (Not a setting of
	the machine: what draws frames to throw them away, such as loop.py, would leave them all in it.)"""
	named = os.environ.get("BOARD_FRAME_POOL", "")
	return None if named.lower() in ("", "0", "off", "none") else Path(named)


def make_pool(pool):
	"""Makes the folder with a rule its files get as they are made: nobody writes into them. Unlike the read-only mark the rule leaves the names
	alone, so a run can still replace or delete its own frame, and no other run's changes. The rule is there before the folder has its name."""
	if pool.is_dir():
		return
	pool.parent.mkdir(parents=True, exist_ok=True)
	new = Path(tempfile.mkdtemp(prefix=f".{pool.name}-", dir=pool.parent))
	try:
		if os.name == "nt":
			# (everyone; for files only, in every folder below: no writing of data, no adding to it)
			subprocess.run(["icacls", str(new), "/deny", "*S-1-1-0:(OI)(IO)(WD,AD)"], capture_output=True, check=True, timeout=60)
		new.rename(pool)
	except OSError:
		if not pool.is_dir():
			raise
	finally:
		if new.is_dir():
			new.rmdir()


def takes_no_writing(path):
	"""Whether a file of the pool refuses to be written into, asked of the file itself."""
	try:
		os.close(os.open(path, os.O_WRONLY))
	except PermissionError:
		return True
	return False


def drive_of(path):
	"""The drive a path really is on: a run's folder may be a junction to another one. (The nearest folder there is, for one still to be made.)"""
	return next(p for p in (path, *path.parents) if p.exists()).stat().st_dev


def tell_once(pool, kind, text):
	"""Says why frames are not shared, once for each kind of reason and not for every frame."""
	if (pool, kind) not in SHARING_FAILED:
		SHARING_FAILED.add((pool, kind))
		print(f"board: {text}", file=sys.stderr, flush=True)


def fit_to_share(pool, path, data):
	"""Whether a file of the pool has exactly these bytes and can't be written into."""
	if path.read_bytes() != data:
		tell_once(pool, path, f"{path} is not the frame its name says: frames like it stay files of their own")
	elif not takes_no_writing(path):
		tell_once(pool, "writable", f"files in {pool} can be written into: frames stay files of their own")
	else:
		return True
	return False


def share_frame(png):
	"""Makes a frame just drawn one file with the same frame of earlier runs: `png` becomes a name (a hard link) of the pool's file that has the
	same bytes, all of them compared, and a frame the pool hasn't got is added to it. Returns whether it is shared. When anything is in the way
	(no pool, another drive, a file that isn't what its name says or that could be written into, no room for another name) the run keeps its own
	file, and a frame that can't be linked is not added to the pool. `png` is replaced in one step and has the same bytes before and after.
	Nothing that goes wrong here fails the frame."""
	pool = frame_pool()
	if not pool:
		return False
	mine = []  # the files this call has made and not yet given their name: only these are cleared up
	try:
		if drive_of(pool) != drive_of(png):
			raise OSError(f"it is on another drive than {png.parent.resolve()}")
		make_pool(pool)
		data, own = png.read_bytes(), uuid.uuid4().hex
		name = hashlib.sha256(data).hexdigest()
		held, link = pool / name[:2] / f"{name}.png", png.with_name(f"{png.name}.{own}")
		if not held.exists():
			held.parent.mkdir(exist_ok=True)
			made = held.with_name(f"{name}.{own}")
			with open(made, "xb") as f:
				mine.append(made)
				f.write(data)
			if os.name != "nt":
				made.chmod(0o444)
			if not fit_to_share(pool, made, data):
				return False
			# (the run's link before the pool's name: a frame that can't be linked never gets into the pool)
			os.link(made, link)
			mine.append(link)
			try:
				# (fails when another run was first, never writes over: os.rename on Windows, a link elsewhere)
				if os.name == "nt":
					made.rename(held)
					mine.remove(made)
				else:
					os.link(made, held)
			except FileExistsError:
				link.unlink()
				mine.remove(link)
		if link not in mine:
			if not fit_to_share(pool, held, data):
				return False
			os.link(held, link)
			mine.append(link)
		link.replace(png)
		mine.remove(link)
		return True
	except (OSError, subprocess.SubprocessError) as err:
		tell_once(pool, (type(err), getattr(err, "errno", None)), f"frames are not shared through {pool}: {err!r}")
		return False
	finally:
		for left in mine:
			try:
				left.unlink()
			except OSError as err:
				print(f"board: {left} is left behind: {err!r}", file=sys.stderr, flush=True)


def read_given(path):
	"""What r-object was given for a frame, its script and place as text (a run drawn before 24 December 2026 has them as text)."""
	given = json.loads(path.read_text(encoding="utf-8"))
	given.pop("drawn_with", None)
	for name in ("script", "place"):
		if isinstance(given.get(name), dict):
			given[name] = zlib.decompress(base64.b85decode(given[name]["deflate"])).decode()
	return given


def render_case(c, r_object, out, extra=(), extra_env=None, folder=None):
	"""Draws case `c` with `r_object` into `out`; `extra` adds command-line options and `extra_env` environment settings
	(classes.py draws the same view without shadows, without AO and with part ids). The run keeps the frame, what r-object was given
	and its log. The whole view goes with the folder it is drawn into, unless `folder` names one, and the files r-object draws from
	go once the frame is there: a case that fails keeps them. Cases of one key have one frame, so one is drawn at a time."""
	d = out / c["group"]
	d.mkdir(parents=True, exist_ok=True)
	with DRAWING.setdefault(str(d / c.get("draw_key", c["key"])), threading.Lock()):
		if folder:
			return draw_case(c, r_object, d, extra, extra_env, folder)
		with tempfile.TemporaryDirectory(prefix=".view-", dir=d, ignore_cleanup_errors=True) as own:
			return draw_case(c, r_object, d, extra, extra_env, Path(own))


def draw_case(c, r_object, d, extra, extra_env, folder):
	name = c.get("draw_key", c["key"])  # (flat_case draws under a name of its own, its takes and settings the case's)
	png = d / f"{name}.png"
	script, materials, printed = d / f"{name}.luau", d / f"{name}.materials.rbxlx", d / f"{name}.log"
	ctx, place = r_object_side(c)
	text = r_object_script(c, ctx)
	size = recorded_view(c) or tuple(c["size"])
	try:
		cam = render_camera(c, size)
	except ValueError as err:
		return c, str(err)
	vdir = folder / name
	args = ["--camera", json.dumps(cam), "--size", render_size(c, size), "--quality", str(c["quality"])]
	# A Clouds is never in a recording as an instance: r-engine plays its writes on Workspace.Terrain.Clouds of the place r-object
	# draws on (its stage), so a case that builds one is drawn on a stage that has one (places/clouds-stage.rbxlx; its Lighting
	# saves only what the takes logged, Realistic and PrioritizeLightingQuality true, as the Technology that loads as them, Future:
	# one that saves none loads as a Compatibility place. Every other Lighting value stays the recording's)
	if any(s.get("class") == "Clouds" for s in ctx.get("world") or []):
		args += ["--lighting-from", str(PLACES / "clouds-stage.rbxlx")]
	# A case's own time, or else, for a case that builds an emitter or a GeometryService union, intersection or subtraction, the
	# moment the client's take is kept: its kept frame / 60.
	# (Without it r-object draws the moment the script built the scene, before Fire, Smoke or Sparkles have emitted anything;
	# GeometryService's async operations yield, so at time 0 a CSG case shows its source parts and not the result.) The default is
	# not in the case's key, so the takes stand.
	time = c.get("time")
	if time is None and (emits(c) or (c.get("context") or {}).get("csg")):
		time = (c["settle"] + 30 * (c["frames"] - 1)) / 60
	if time is not None:
		args += ["--time", repr(time)]
	args += lighting_sets(c)
	# (a case that writes SmoothingAngle: Studio's Edit mode, where its takes were recorded, allows the write; a play run refuses it and
	# the script stops. r-object before 0ee386387 refuses the option.)
	if any(name == "SmoothingAngle" for op in ctx.get("csg") or [] for name, _ in op.get("props") or []):
		args += ["--mode", "edit"]
	args += list(extra)
	# r-object's side of a case is not all in its key (the script's chrome, the playback sets), so a frame is drawn again
	# when what r-object would be given now differs from what it was given then
	given = d / f"{name}.given.json"
	now = {"script": text, "args": args, "place": place or ""}
	env = r_object_env(c)
	if extra_env:
		env.update(extra_env)
		now["env"] = dict(sorted(extra_env.items()))
	if c.get("gui"):
		now["r_interface"] = [env["R_OBJECT_R_INTERFACE"], env["R_INTERFACE_BIN"]]
	# (the engine that runs a .luau case's script is part of what r-object is given: a frame drawn with another one is drawn again)
	if env.get("R_OBJECT_R_ENGINE"):
		now["r_engine"] = env["R_OBJECT_R_ENGINE"]
	errors = d / f"{name}.errors.json"
	if png.exists() and given.exists() and not errors.exists() and read_given(given) == now:
		return c, None
	# (each is a new file, never written over: a run may hold another run's files as links)
	for old in (png, given, errors, script, materials, printed):
		old.unlink(missing_ok=True)
	script.write_text(text, encoding="utf-8")
	# (a case whose scene is a place file: r-object draws the file itself, the place as it loads; its key covers the file)
	source_file = PLACES / c["place_file"] if c.get("place_file") else script
	cmd = [r_object, "render", str(source_file), *args, "--out", str(vdir), "--json"]
	if place:
		materials.write_text(place, encoding="utf-8")
		cmd += ["--materials-from", str(materials)]
	programs = programs_now(r_object, env)
	p = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
	printed.write_text(p.stdout + "\n" + p.stderr, encoding="utf-8")
	try:
		from PIL import Image
		res = json.loads(p.stdout.strip().splitlines()[-1])
		script_errors = (res.get("script") or {}).get("errors") or []
		if script_errors:
			errors.write_text(json.dumps(script_errors, indent=1))
			return c, f"r-object's script stopped before the scene was finished: {script_errors[0]}"
		if p.returncode:
			return c, f"r-object failed ({p.returncode}): {(p.stderr or p.stdout)[-400:]}"
		wrong = gui_mismatch(c, res.get("guis") or {})
		if wrong:
			return c, wrong
		view = Path(res["views"][0]["file"])
		view = view if view.is_absolute() else Path(res.get("out", vdir)).parent / view
		if not view.exists():
			view = vdir / view.name
		with Image.open(view) as original:
			if original.format != "PNG":
				return c, "r-object did not draw a PNG"
			if original.size != size:
				return c, f"r-object drew {original.width}x{original.height}, expected {size[0]}x{size[1]} before cropping"
			original.load()
			if size == tuple(c["size"]):
				shutil.copyfile(view, png)
			else:
				x, y = (size[0] - c["size"][0]) // 2, (size[1] - c["size"][1]) // 2
				original.convert("RGB").crop((x, y, x + c["size"][0], y + c["size"][1])).save(png, optimize=False, compress_level=6)
		share_frame(png)
		drawn_with = note_drawn_with(d.parent, programs, r_object, env)
		given.write_text(json.dumps({**now, "script": pack(text), **({"place": pack(place)} if place else {}), "drawn_with": drawn_with}), encoding="utf-8")
		script.unlink()
		materials.unlink(missing_ok=True)
		return c, None
	except Exception as err:  # noqa: BLE001 - r-object's failure is the case's result
		return c, f"r-object failed ({p.returncode}): {(p.stderr or p.stdout)[-400:]}"


# --- the Roblox takes ---

def load_recordings(a):
	"""Draw and score with the same recordings, including the view and device scale of each case's flat frame."""
	checked = json.loads(Path(a.checked_takes).read_text(encoding="utf-8")) if a.checked_takes else {}
	others = json.loads(Path(a.refs_from).read_text(encoding="utf-8")) if a.refs_from else []
	refs = {}
	for entry in others:
		for key in entry["keys"]:
			if key in refs:
				raise SystemExit(f"board: more than one recording for {key} in {a.refs_from}")
			refs[key] = entry["client"]
	REFS_FROM.clear()
	REFS_FROM.update(refs)
	CHECKED_TAKES.clear()
	CHECKED_TAKES.update(checked)
	return others


def load_textures(a):
	"""The client's spreads and the listed images that the scenes whose textures move are judged by."""
	TEXTURES.update(scenes={}, images=None)
	if not a.texture_spreads:
		return
	import textures
	doc = json.loads(Path(a.texture_spreads).read_text(encoding="utf-8"))
	files = json.loads(Path(a.texture_images).read_text(encoding="utf-8"))
	TEXTURES.update(scenes=doc["scenes"], images=textures.Images(textures.listed_images(), files))


def ref_dir(c):
	"""A case's recorded Roblox frames: take-<n>.webp (lossless), each with a .json saying how it was taken."""
	if CLIENT is None:
		raise SystemExit(f"board: no recorded Roblox frames: {CACHE / 'client.json'} is missing")
	client = REFS_FROM.get(c["key"], CLIENT)
	return Path(client.get("directory", CACHE / "refs" / client["id"])) / c["key"]


def recorded_scale(c):
	"""The device scale a case's recorded frames were drawn at (their .json's `device_scale`: device pixels per GUI pixel), 1
	without takes or without the field. r-object draws its GUI at the same scale (--size WxH@SCALE), so a GUI or a text sized
	in offsets comes out as large on both sides. Takes drawn at different scales do not stand for one another."""
	if CLIENT is None:
		return 1.0
	scales = set()
	for take in takes(c):
		scale = json.loads(take.with_suffix(".json").read_text(encoding="utf-8")).get("device_scale", 1.0)
		if type(scale) not in (int, float) or not math.isfinite(scale) or scale <= 0:
			raise SystemExit(f"board: {take} has invalid device_scale {scale}")
		scales.add(float(scale))
	if len(scales) > 1:
		raise SystemExit(f"board: {c['group']}/{c['name']} has takes drawn at different device scales ({sorted(scales)})")
	return next(iter(scales), 1.0)


def recorded_view(c):
	"""The size of the view a case's recorded frames were cut from the centre of (their .json's `view`, with
	`centre_of_view`), or None: no takes, or frames that are the whole view. Takes cut from views of different sizes do
	not stand for one another, so a case that has them is refused."""
	if CLIENT is None:
		return None
	views = set()
	size = list(c["size"])
	quality = c["quality"]
	for take in takes(c):
		meta = json.loads(take.with_suffix(".json").read_text(encoding="utf-8"))
		for field, expected in (("size", size), ("quality", quality), ("render_quality_level", quality),
				("edit_quality", f"Enum.QualityLevel.Level{quality:02d}")):
			if field in meta and (meta[field] != expected or isinstance(meta[field], bool)):
				raise SystemExit(f"board: {take} declares {field} {meta[field]}, expected {expected}")
		settings = meta.get("client_settings") or {}
		if settings.get("render_quality_set_by_tool", quality) != quality:
			raise SystemExit(f"board: {take} has a different render_quality_set_by_tool than {quality}")
		view = meta.get("view", size)
		centre = meta.get("centre_of_view", False)
		if (not isinstance(view, list) or len(view) != 2 or any(type(v) is not int or v < n for v, n in zip(view, size))
				or type(centre) is not bool or (centre and "view" not in meta) or (view != size and not centre)):
			raise SystemExit(f"board: {take} has no centred {size[0]}x{size[1]} frame in view {view}")
		views.add(tuple(view))
	if len(views) > 1:
		raise SystemExit(f"board: {c['group']}/{c['name']} has takes cut from views of different sizes ({sorted(views)})")
	view = next(iter(views), None)
	if view is not None and ((view[0] - c["size"][0]) % 2 or (view[1] - c["size"][1]) % 2):
		raise SystemExit(f"board: {c['group']}/{c['name']} was recorded from a {view[0]}x{view[1]} view, which has no centred {c['size'][0]}x{c['size'][1]} frame")
	return None if view is None or view == tuple(c["size"]) else view


def render_size(c, size):
	scale = str(recorded_scale(c)).removesuffix(".0")
	return f"{size[0]}x{size[1]}@{scale}"


def render_frames(c, run, res=None):
	"""All outputs the renderer owes this case, plus any other floor the loaded check would read."""
	frame = run / c["group"] / f"{c['key']}.png"
	yield frame
	flat = frame.with_name(f"{c['key']}-flat.png")
	if needs_flat(c) or (flat.exists() and ("takesDetail" in (res or {}) or needs_loaded_check(c, takes(c)))):
		yield flat


def camera_arg(text):
	try:
		return json.loads(text)
	except ValueError:
		return None


def check_render_settings(c, run, res=None):
	"""Validate the selected takes and the renderer's inputs before a floor or verdict can set the row apart."""
	from PIL import Image
	view = recorded_view(c) or tuple(c["size"])
	size = render_size(c, view)
	for frame in render_frames(c, run, res):
		errors = frame.with_suffix(".errors.json")
		if errors.exists():
			raise SystemExit(f"board: {errors} reports a stopped script. Render again.")
		if not frame.exists():
			if frame.stem != c["key"] and (frame.parent / f"{c['key']}.png").exists():
				raise SystemExit(f"board: missing required untextured render {frame}")
			continue  # score_case counts a missing primary as a miss
		try:
			camera = render_camera(c, view)
		except ValueError as err:
			raise SystemExit(f"board: {frame}: {err}") from err
		given = frame.with_suffix(".given.json")
		try:
			args = json.loads(given.read_text(encoding="utf-8"))["args"] if given.exists() else []
			if not isinstance(args, list) or not all(isinstance(a, str) for a in args):
				raise ValueError("expected a list of arguments")
		except (KeyError, TypeError, ValueError) as err:
			raise SystemExit(f"board: invalid render arguments in {given}") from err
		for flag, expected in (("--size", size), ("--quality", str(c["quality"])), ("--camera", camera)):
			values = [args[i + 1] if i + 1 < len(args) and arg == flag else None
				for i, arg in enumerate(args) if arg == flag or arg.startswith(flag + "=")]
			if flag == "--camera" and len(values) == 1 and values[0] is not None:
				values = [camera_arg(values[0])]
			if values != [expected]:
				raise SystemExit(f"board: {frame} needs {flag} {expected} for its selected takes, got {values}. "
					"Render again with the same --refs-from and --checked-takes as score.")
		try:
			with Image.open(frame) as image:
				if image.format != "PNG" or image.size != tuple(c["size"]):
					raise SystemExit(f"board: {frame} must be a {c['size'][0]}x{c['size'][1]} PNG")
				image.load()
		except OSError as err:
			raise SystemExit(f"board: cannot read {frame}: {err}") from err


def checked_only(c):
	"""Whether a scene may be scored from checked takes only: it draws a downloaded texture, and its frames are the recorder's. The
	takes of an ordinary Studio (REFS_FROM) count as they are."""
	return c["key"] in CHECKED_TAKES and not REFS_FROM.get(c["key"], CLIENT)["id"].startswith("studio-")


def takes(c):
	if checked_only(c):
		return [Path(t) for t in CHECKED_TAKES[c["key"]]]
	d = ref_dir(c)
	return sorted(d.glob("take-*.webp")) if d.exists() else []


def sides(c, run, held=None):
	"""The client's takes a case is scored against, and the frame scored: r-object's in `run`, or with `held` the client's
	own take of that number, scored against its other takes as r-object would be (the rule's test of the client)."""
	tk = takes(c)
	if held is None:
		return tk, run / c["group"] / f"{c['key']}.png"
	own = next((t for t in tk if t.stem == f"take-{held}"), None)
	return [t for t in tk if t != own], own


# --- exclusive sessions ----------------------------------------------------------------------------------------
# A board takes every core and the GPU for minutes, which spoils a timing another session holds the machine for. So render
# waits while the capture machine's session queue says one runs: before it starts, and between its cases.

EXCLUSIVE_EVERY_S = 5  # how old a status may be
EXCLUSIVE_CAP_S = 20 * 60  # the longest wait for one session


def session_queue():
	"""The session queue's script, from machine.json; None without one."""
	if MACHINE.get("sessionQueue"):
		return MACHINE["sessionQueue"]
	return None


def exclusive_sessions():
	"""The sessions that have a lane of the queue to themselves, each as (its process, its name); none when the queue cannot
	be read."""
	script = session_queue()
	if not script:
		return []
	try:
		status = subprocess.run(["node", script, "status", "--json"], capture_output=True, text=True, encoding="utf-8", timeout=30)
		holders = [lane.get("holder") for lane in json.loads(status.stdout)["kinds"].values()]
		return [(holder.get("pid"), holder.get("who") or "a session") for holder in holders if holder and holder.get("shared") is False]
	except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError, AttributeError):
		return []


class ExclusiveGate:
	"""Holds every case back while an exclusive session runs. BOARD_WAIT_EXCLUSIVE=0 turns it off, and a board started inside
	a session never waits for that session: the queue names its holder to the session's command (AV_SESSION_LEASE_<KIND>,
	"<pid>:<lock file>"), and one started inside a session that names none (AV_SESSION_DRAIN alone) waits for nothing."""

	def __init__(self, read=exclusive_sessions, sleep=time.sleep, clock=time.monotonic, env=os.environ):
		self.sleep, self.clock = sleep, clock
		inside = {value.split(":", 1)[0] for key, value in env.items() if key.startswith("AV_SESSION_LEASE_")}
		self.read = lambda: next((session for session in read() if str(session[0]) not in inside), None)
		self.off = env.get("BOARD_WAIT_EXCLUSIVE") == "0" or (bool(env.get("AV_SESSION_DRAIN")) and not inside)
		self.lock = threading.Lock()
		self.looked = None
		self.outwaited = None

	def wait(self):
		if self.off:
			return
		# (the first case to find a session waits with the lock held, and the others behind it)
		with self.lock:
			if self.looked is not None and self.clock() - self.looked < EXCLUSIVE_EVERY_S:
				return
			since, session = self.clock(), self.read()
			if session and session != self.outwaited:
				log(f"board: waiting for the exclusive session '{session[1]}' to end")
			while session and session != self.outwaited:
				if self.clock() - since >= EXCLUSIVE_CAP_S:
					log(f"board: warning: '{session[1]}' still runs after {EXCLUSIVE_CAP_S // 60} min; drawing beside it")
					self.outwaited = session
					break
				self.sleep(EXCLUSIVE_EVERY_S)
				session = self.read()
			self.looked = self.clock()


DRAWN_WITH, NOTING = {}, threading.Lock()
# The settings of r-object, r-engine and r-interface that a note keeps with their values: which programs and files they draw from, and
# what changes the drawing. Of any other one that is set, the note keeps the name alone.
NOTED = ("R_OBJECT_R_ENGINE", "R_OBJECT_R_INTERFACE", "R_INTERFACE_BIN", "R_INTERFACE_HOME", "R_OBJECT_ROBLOX_CONTENT",
	"R_INTERFACE_ROBLOX_CONTENT", "R_OBJECT_SHADER_DIR", "R_OBJECT_SHADER_DIR_UNCHECKED", "R_OBJECT_STATE_DIR", "R_OBJECT_STORE",
	"R_OBJECT_BACKEND", "R_OBJECT_VULKAN_ADAPTER", "R_OBJECT_MOBILE_FAST", "R_OBJECT_MAIN_DEPTH")
NOTED_KINDS = ("R_OBJECT_TUNE_", "R_OBJECT_NO_", "R_OBJECT_COST_", "R_OBJECT_AO_")
# What says that a checkout is the one of a project: a file and the name in it
PROJECTS = {"board": ("crates/r-object/Cargo.toml", "r-object"), "r_object": ("crates/r-object/Cargo.toml", "r-object"),
	"r_engine": ("Cargo.toml", "r-engine"), "r_interface": ("native/Cargo.toml", "r-interface")}


def programs_now(r_object, env):
	"""(name, path, (time, size)) of the three programs that draw a frame, as they are now; r-object knows its own build by the same two.
	None if one of them can't be looked at: the frame then has no note."""
	try:
		engine = env.get("R_OBJECT_R_ENGINE") or MACHINE.get("rEngine")
		paths = {"r_object": Path(shutil.which(str(r_object)) or r_object).resolve(),
			"r_engine": Path(engine).resolve() / "target" / "release" / ("r-engine.exe" if os.name == "nt" else "r-engine") if engine else None,
			"r_interface": Path(env["R_INTERFACE_BIN"]).resolve() if env.get("R_INTERFACE_BIN") else None}
		return tuple((name, str(path), (path.stat().st_mtime_ns, path.stat().st_size)) for name, path in paths.items() if path)
	except (OSError, ValueError, RuntimeError):
		return None


def checkout_of(name, folder):
	"""The checkout of project `name` that `folder` lies in: its commit, and the files changed there and not committed (`changed` is None when
	Git couldn't say). None if it lies in none: a checkout of something else above it isn't looked into."""
	def git(*args):
		p = subprocess.run(["git", "-C", str(folder), *args], capture_output=True, timeout=60)
		return p.stdout.decode(errors="replace").strip() if p.returncode == 0 else None
	top = git("rev-parse", "--show-toplevel")
	file, project = PROJECTS[name]
	if not top or not (Path(top) / file).is_file() or f'name = "{project}"' not in (Path(top) / file).read_text(encoding="utf-8"):
		return None
	changed = git("diff", "--name-only", "--no-ext-diff", "HEAD")
	files = None if changed is None else changed.splitlines()
	return {"project": name, "checkout": top, "commit": git("rev-parse", "HEAD"), "changed": files and files[:50],
		**({"changed_more": len(files) - 50} if files and len(files) > 50 else {})}


def note_drawn_with(run, programs, r_object, env):
	"""Says in <run>/drawn-with/<id>.json what drew a frame and returns the id, which the frame's given.json names: r-object, r-engine and
	r-interface with their hashes, and their settings. `programs` is programs_now from before the frame was drawn: when one of the three has
	changed since, up to the end of the note, or anything can't be read, the id is None, and the frame stands all the same. The checkouts in it
	are as they were when the run first used these programs. That the programs were built from them is not checked."""
	try:
		if not programs or programs_now(r_object, env) != programs:
			return None
		settings = {k: v for k, v in sorted(env.items()) if k in NOTED or k.startswith(NOTED_KINDS)}
		others = sorted(k for k in env if k.startswith(("R_OBJECT_", "R_INTERFACE_", "R_ENGINE_")) and k not in settings)
		key = (str(run), programs, json.dumps([settings, others]))
		with NOTING:
			if key not in DRAWN_WITH:
				note = {name: {"path": path, "sha256": hashlib.sha256(Path(path).read_bytes()).hexdigest()} for name, path, _ in programs}
				note.update(settings=settings, other_settings_set=others)
				at = {"board": HERE, **{name: Path(path).parent for name, path, _ in programs}}
				note["checkouts_when_first_used"] = [c for c in (checkout_of(name, folder) for name, folder in at.items()) if c]
				if programs_now(r_object, env) != programs:
					return None
				name = hashlib.sha256(json.dumps(note, sort_keys=True).encode()).hexdigest()[:16]
				file = run / "drawn-with" / f"{name}.json"
				if not file.exists():
					file.parent.mkdir(parents=True, exist_ok=True)
					write_new(file, json.dumps({"at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), **note}, indent=1))
				DRAWN_WITH[key] = name
		return DRAWN_WITH[key] if programs_now(r_object, env) == programs else None
	except Exception as err:  # noqa: BLE001 - a note that can't be made costs no frame
		print(f"board: what draws the frames of {run} could not be noted: {err!r}", file=sys.stderr, flush=True)
		return None


def cmd_render(a):
	load_recordings(a)
	gate = ExclusiveGate()
	gate.wait()
	out = run_dir(a.run)
	cases = all_cases(a.groups, a.per_group)
	if a.limit:
		cases = cases[: a.limit]
	fails = {}
	t0 = time.time()
	with futures.ThreadPoolExecutor(max_workers=a.parallel) as pool:
		def draw(c):
			gate.wait()
			got = render_case(c, a.r_object, out)
			# (a textured case's untextured floor, flat_case: drawn beside it as <key>-flat.png)
			if not got[1] and needs_flat(c):
				flat_err = render_case(flat_case(c), a.r_object, out)[1]
				if flat_err:
					return c, f"its untextured floor: {flat_err}"
			return got

		for c, err in pool.map(draw, cases):
			if err:
				fails[f"{c['group']}/{c['name']}"] = err
				log(f"board: {c['group']}/{c['name']}: {err}")
	out.mkdir(parents=True, exist_ok=True)
	write_new(out / "render-failures.json", json.dumps(fails, indent=1))
	log(f"board: rendered {len(cases)} cases in {time.time() - t0:.0f} s, {len(fails)} failed")


# --- scoring ---------------------------------------------------------------------------------------------------

NEAR_SHARE = 0.001
NEAR_LEVELS = 3


def load_rgb(path):
	import numpy as np
	from PIL import Image
	return np.asarray(Image.open(path).convert("RGB"), dtype=np.int16)


# What a GUI case's client leaves of its own GUI holds Roblox's logo and a glyph of its icon font (README.md "GUI cases"):
# their boxes, (x, y, width, height) in px, and the colour of the disc and pill around them.
CLIENT_ICONS = ((26, 22, 24, 24), (82, 24, 26, 20))
CLIENT_ICON_FILL = (18, 18, 21)


def load_frame(c, path):
	"""A frame of case `c` to score or show: load_rgb, and in a GUI case both sides' icons covered alike, so the board
	publishes no picture of Roblox's logo and counts nothing there. Every frame scored or written goes through here."""
	img = load_rgb(path)
	if img.shape[:2] != (c["size"][1], c["size"][0]):
		raise SystemExit(f"board: {path} is {img.shape[1]}x{img.shape[0]}, expected {c['size'][0]}x{c['size'][1]}")
	if not c.get("gui"):
		return img
	img = img.copy()
	# (the boxes are at device scale 1 from the view's top-left: scaled with the recorded device scale, then moved by the
	# frame's offset in its view when the frame is the centre of a larger one)
	scale = recorded_scale(c)
	view = recorded_view(c) or tuple(c["size"])
	ox, oy = (view[0] - c["size"][0]) // 2, (view[1] - c["size"][1]) // 2
	for x, y, w, h in CLIENT_ICONS:
		x0, y0 = max(0, round(x * scale) - ox), max(0, round(y * scale) - oy)
		img[y0:y0 + round(h * scale), x0:x0 + round(w * scale)] = CLIENT_ICON_FILL
	return img


def grow_max(a, r):
	"""Each value the largest within r pixels of it (a square; the edges held)."""
	import numpy as np
	h, w = a.shape
	pad = np.pad(a, r, mode="edge")
	out = a.copy()
	for dy in range(2 * r + 1):
		for dx in range(2 * r + 1):
			np.maximum(out, pad[dy:dy + h, dx:dx + w], out=out)
	return out


def tile_starts(n, size):
	"""Where the tiles of `size` start along n px: every `size`, the last against the far edge (one tile when n is
	smaller)."""
	if n <= size:
		return [0]
	t = list(range(0, n - size + 1, size))
	return t if t[-1] == n - size else t + [n - size]


def integral(a):
	"""The summed-area table of a 2-D array (one row and column of zeros before it)."""
	import numpy as np
	out = np.zeros((a.shape[0] + 1, a.shape[1] + 1), dtype=np.int64)
	out[1:, 1:] = a.astype(np.int64).cumsum(0).cumsum(1)
	return out


def box_sum(sums, y0, y1, x0, x1):
	return int(sums[y1, x1] - sums[y0, x1] - sums[y1, x0] + sums[y0, x0])


def calibration_half(key):
	"""1 for the half of the scenes held out of the rule's calibration, 0 for the half it was fitted on."""
	return int(hashlib.sha1(key.encode()).hexdigest(), 16) % 2


def tile_tests(frames, dists, past, spread, seen=None):
	"""The rule's two tests in every tile (README.md "The rule"): `dists` are the frame's channel distances to each take,
	`past` its pixels past the floor that count, `spread` the client's own, `seen` the pixels judged here (all of them, unless
	told; the others are the same in every picture given). Returns the tiles as (x0, y0, x1, y1), the ones that hold too many
	pixels past the floor and the ones too far from the takes, each as (tile, figure, limit)."""
	import numpy as np
	h, w = past.shape
	ys, xs = tile_starts(h, TILE), tile_starts(w, TILE)
	boxes = [[(x, y, min(x + TILE, w), min(y + TILE, h)) for x in xs] for y in ys]
	pasts, noisy = integral(past), integral(spread > 1)
	mine = [integral(d) for d in dists]
	judged = integral(seen) if seen is not None else None

	def area(y0, y1, x0, x1):
		return (y1 - y0) * (x1 - x0) if judged is None else max(box_sum(judged, y0, y1, x0, x1), 1)
	pair = {}
	for i in range(len(frames)):
		for j in range(i + 1, len(frames)):
			pair[(i, j)] = pair[(j, i)] = integral(np.abs(frames[i] - frames[j]).max(axis=2))
	own = np.zeros((len(ys), len(xs)))
	for a, row in enumerate(boxes):
		for b, (x0, y0, x1, y1) in enumerate(row):
			n = area(y0, y1, x0, x1)
			own[a, b] = max(min(box_sum(pair[(i, j)], y0, y1, x0, x1) for j in range(len(frames)) if j != i)
				for i in range(len(frames))) / n
	own = grow_max(own, 1)
	crowded, far = [], []
	for a, row in enumerate(boxes):
		for b, (x0, y0, x1, y1) in enumerate(row):
			n = area(y0, y1, x0, x1)
			count = box_sum(pasts, y0, y1, x0, x1)
			if count:
				X0, Y0, X1, Y1 = max(0, x0 - TILE), max(0, y0 - TILE), min(w, x1 + TILE), min(h, y1 + TILE)
				allowed = COUNT_K * box_sum(noisy, Y0, Y1, X0, X1) * n / area(Y0, Y1, X0, X1) + COUNT_C
				if count > allowed:
					crowded.append(((x0, y0, x1, y1), count, allowed))
			dist = min(box_sum(m, y0, y1, x0, x1) for m in mine) / n
			allowed = DIST_K * own[a, b] + DIST_A
			if dist > allowed:
				far.append(((x0, y0, x1, y1), dist, allowed))
	return [t for row in boxes for t in row], crowded, far


# The rule's constants (README.md "Where the constants come from") were fitted in December 2026 on the takes the board had
# then, which r-object no longer accepts as a source, and have not changed since: the client's take 3 of half the
# scenes (calibration_half 0), scored against its takes 1 and 2 exactly as r-object's frame is, had to match at least
# 97.5 % of them, and of the settings that did these pass the fewest of r-object's frames. On the other half, held out of
# the fit, that take matched 96.2 %.
# A pixel's noise floor: the largest channel difference between the client's takes within FLOOR_REACH px of it, at
# least 1/255 (one take's edge or speck can sit a pixel off another's).
FLOOR_REACH = 1
# The frame is judged in tiles of TILE px, the last row and column of them against the far edge.
TILE = 64
# A tile may hold at most COUNT_K pixels past the floor for each pixel whose takes differ by more than 1/255 (per tile,
# counted over the 3 x 3 tiles around it), plus COUNT_C: the client places its specks, stars and texture edges anew in
# each session, so a third take lands past the first two's floor about as often as they differ from each other.
COUNT_K = 3.0
COUNT_C = 16
# A tile's mean distance to the nearest take may be at most DIST_K x the client's own (each take's mean distance to its
# nearest other take, the largest of them, and the largest of the 3 x 3 tiles around it) plus DIST_A levels: a frame a
# little off everywhere can stay within the floor at most pixels, and fails this.
DIST_K = 1.5
DIST_A = 2.0
# Past this share of pixels whose takes differ, the client does not repeat itself closely enough for each pixel to be
# held to its floor (README.md "When the client varies"): the client places some 2022 material textures anew in every
# session (take 2 is take 1 shifted), so the floor covers most of a textured floor and r-object would match with any pattern.
# Such a scene is decided window by window (fit_windows). Measured: the textured materials 5.8-96 %, everything else at
# most 3.9 % (quality/glass).
VARIES_SHARE = 0.05
# The windows a varying scene is cut into, in px, and the share of a window's pixels that must vary for it to be judged.
FIT_WIN = 48
FIT_JUDGED = 0.05
# A window fails when r-object's fit is worse than FIT_K times the client's own fit plus FIT_A levels. A scene matches when
# at most FIT_FAILING of its windows fail, the median of r-object's fit over the client's own is at most FIT_MEDIAN, and
# its tiles pass (the count test outside the judged windows). FIT_K is the calibration's (above): at 1.5 the client's
# third take failed 18 of the varying scenes it was tried on.
FIT_K = 3.0
FIT_A = 2.0
FIT_FAILING = 0.1
FIT_MEDIAN = 1.2
# Past this median own fit (RMS levels) the client's takes do not fit each other at any shift: they show different
# things (a cube that wins in one session and loses in the next measured 87-111), and pixels cannot decide the scene: it
# `varies`. A texture placed anew, even on a ball or per tile, measured at most 54.
FIT_OWN_MAX = 64.0
# The window fit is for one cause only (coordinator 12-19, after a spot check of the window-fit matches): takes that differ because
# the client places a textured material anew in every session. A scene whose takes vary for another reason (moving content,
# content that differs between sessions) cannot be decided window by window: it differs if r-object misses where they agree
# (rest_tests), and otherwise isn't measured. A scene places textures anew when its own parts use one of these materials (2022 or legacy textures).
TEXTURED_MATERIALS = {"Asphalt", "Basalt", "Brick", "Cardboard", "Carpet", "CeramicTiles", "ClayRoofTiles", "Cobblestone", "Concrete",
	"CorrodedMetal", "CrackedLava", "DiamondPlate", "Fabric", "Foil", "Glacier", "Granite", "Grass", "Ground", "Ice", "LeafyGrass",
	"Leather", "Limestone", "Marble", "Metal", "Mud", "Pavement", "Pebble", "Plaster", "Rock", "RoofShingles", "Rubber", "Salt",
	"Sand", "Sandstone", "Slate", "Snow", "Wood", "WoodPlanks"}  # (not Glass: it has no surface pattern to place)
# And on top, for those scenes: r-object's detail over the varying pixels (the mean absolute Laplacian of grey) must lie within
# DETAIL_LOW x the takes' lowest and DETAIL_HIGH x their highest. A flat window fits a flat patch anywhere, so a frame missing a
# texture or over-detailing one could pass the fit. These two were set AFTER the 12-19 spot check of the window-fit matches (they
# flag its 14 misses there); the next fresh takes are their held-out test, and they are not to be retuned on it.
DETAIL_LOW = 0.5
DETAIL_HIGH = 1.5


def places_textures(c):
	"""Whether a case's own parts use a material the client places anew in every session (TEXTURED_MATERIALS), or a
	MaterialVariant with a texture map of its own. (A material a scene's script sets, as on a built mesh, is not seen here.)"""
	found, variants, textured = set(), set(), set()

	def walk(specs):
		for spec in specs or []:
			props = dict(pair for pair in spec.get("props") or [] if len(pair) == 2)
			if spec.get("class") == "MaterialVariant" and any(str(k).endswith("Map") and v for k, v in props.items()):
				textured.add(props.get("Name", "MaterialVariant"))
			if isinstance(props.get("Material"), dict):
				found.add(str(props["Material"].get("$e", "")).split(".")[-1])
			if props.get("MaterialVariant"):
				variants.add(props["MaterialVariant"])
			walk(spec.get("children"))
	walk((c.get("context") or {}).get("world"))
	return bool(found & TEXTURED_MATERIALS or variants & textured)


# Scenes whose takes' textures may have been captured before they loaded (score --unverified, from the recorder's coverage list)
UNVERIFIED = set()
# Scenes that draw a MaterialVariant, whose own images no check covers yet (score --variants-unverified; a take's .json
# `material_variants_unverified` adds its scene): none may match until one does
VARIANTS_UNVERIFIED = set()
# Materials drawn without maps, which flat_case leaves as they are
FLAT_FREE = {"SmoothPlastic", "Neon", "Glass"}


def takes_proven(tk):
	"""Whether each take's own .json says every texture its scene draws was loaded at the picture: `materials_unverified` is there and
	empty (the Studio recorder writes it so; a take without the field says nothing)."""
	return bool(tk) and all(json.loads(t.with_suffix(".json").read_text(encoding="utf-8")).get("materials_unverified") == [] for t in tk)


def needs_loaded_check(c, tk):
	"""Whether a scene's takes must pass the loaded check (TAKES_DETAIL_AGREE, TAKES_ABOVE_FLAT) before it can be scored: it places
	textures, it is marked texture load unverified (UNVERIFIED), or a take's .json lists materials with no verified 2022 pack
	(`materials_unverified`, written by the recorder)."""
	return (places_textures(c) or c["key"] in UNVERIFIED
		or any(json.loads(t.with_suffix(".json").read_text(encoding="utf-8")).get("materials_unverified") for t in tk))


def variants_unverified(c):
	"""Whether a scene draws a MaterialVariant no check covered: listed (VARIANTS_UNVERIFIED), or a take's .json says so."""
	return c["key"] in VARIANTS_UNVERIFIED or any(json.loads(t.with_suffix(".json").read_text(encoding="utf-8")).get("material_variants_unverified")
		for t in takes(c))


def has_maps(c):
	"""Whether a case's own parts use a material drawn with maps (any but FLAT_FREE) or a textured MaterialVariant: it has an
	untextured floor to draw (flat_case)."""
	found = set()

	def walk(specs):
		for spec in specs or []:
			for name, value in spec.get("props") or []:
				if name == "Material" and isinstance(value, dict):
					found.add(str(value.get("$e", "")).split(".")[-1])
			walk(spec.get("children"))
	walk((c.get("context") or {}).get("world"))
	return bool(found - FLAT_FREE) or places_textures(c)


def flat_case(c):
	"""A case drawn without its textures: every part of a material drawn with maps (not FLAT_FREE) made SmoothPlastic, no MaterialVariant and no
	MaterialService override, the rest as the case has it. r-object's frame of it is the floor a take must clear to count as
	loaded (TAKES_ABOVE_FLAT): an untextured render of the same scene, so a take is held to flatness, not to r-object's textures."""
	flat = json.loads(json.dumps(c))
	flat["draw_key"] = c["key"] + "-flat"
	ctx = flat.get("context") or {}

	def walk(specs):
		kept = []
		for spec in specs or []:
			if spec.get("class") == "MaterialVariant":
				continue
			props = []
			for name, value in spec.get("props") or []:
				if name == "MaterialVariant":
					continue
				if name == "Material" and isinstance(value, dict) and str(value.get("$e", "")).split(".")[-1] not in FLAT_FREE:
					value = {"$e": str(value["$e"]).rsplit(".", 1)[0] + ".SmoothPlastic"}
				props.append([name, value])
			kept.append(dict(spec, props=props, **({"children": walk(spec["children"])} if spec.get("children") else {})))
		return kept
	ctx["world"] = walk(ctx.get("world"))
	ctx["services"] = [t for t in ctx.get("services") or [] if t[0] != "MaterialService" or t[1] == "Use2022Materials"]
	return flat


# Takes of a textured scene agree when their fine detail (fine_detail) is within this ratio of each other (OBJ-SURF-2's measure;
# a take recorded before its textures loaded measured 2-5x less at close range, 12-19)
TAKES_DETAIL_AGREE = 1.25
# ... and count as loaded only when the lower of them shows at least this times the fine detail of r-object's untextured render
# of the scene (flat_case): two takes can agree by both being flat. Set before any scores were seen with it, and not tuned on
# them.
TAKES_ABOVE_FLAT = 1.5
# Both sides of that are measured where the textures are: the pixels where r-object's frame of the scene and its untextured frame
# differ by more than TEXTURED_LEVELS (r-object's textures only say where, not how much). A whole frame would let the untextured
# floor and sky around a small textured part outweigh it. Fewer than TEXTURED_MIN such pixels (a 32 x 32 patch) cannot be checked.
TEXTURED_LEVELS = 4
TEXTURED_MIN = 1024


def fine_detail(img, mask=None):
	"""The spread (standard deviation) of a frame's grey minus its 5 x 5 box blur (a 2 px blur), over `mask` or the whole frame: how
	much texture detail it shows."""
	import numpy as np
	g = img.astype(np.float64) @ np.array(LUMA)
	p = np.pad(g, 2, mode="edge")
	c = p.cumsum(0).cumsum(1)
	c = np.pad(c, ((1, 0), (1, 0)))
	h, w = g.shape
	box = (c[5:5 + h, 5:5 + w] - c[:h, 5:5 + w] - c[5:5 + h, :w] + c[:h, :w]) / 25
	return float((g - box)[mask].std()) if mask is not None else float((g - box).std())


def detail(img, mask):
	"""The mean absolute Laplacian of a frame's grey over `mask`: how much fine detail it draws there."""
	import numpy as np
	g = img.astype(np.float64) @ np.array(LUMA)
	lap = np.zeros_like(g)
	lap[1:-1, 1:-1] = np.abs(4 * g[1:-1, 1:-1] - g[:-2, 1:-1] - g[2:, 1:-1] - g[1:-1, :-2] - g[1:-1, 2:])
	return float(lap[mask].mean()) if mask.any() else 0.0
LUMA = (0.299, 0.587, 0.114)


class FitFrame:
	"""A frame as the window search needs it: colour, grey, the grey's FFT and the sum of squared grey under every
	window, and its windows' FFTs as they are asked for."""

	def __init__(self, rgb):
		import numpy as np
		self.rgb = rgb.astype(np.float64)
		self.g = self.rgb @ np.array(LUMA)
		h, w = self.g.shape
		self.shape = (h, w)
		sq = np.zeros((h + 1, w + 1))
		sq[1:, 1:] = (self.g ** 2).cumsum(0).cumsum(1)
		y, x = np.arange(h - FIT_WIN + 1)[:, None], np.arange(w - FIT_WIN + 1)[None, :]
		self.win_sq = sq[y + FIT_WIN, x + FIT_WIN] - sq[y, x + FIT_WIN] - sq[y + FIT_WIN, x] + sq[y, x]
		self.fft = np.fft.rfft2(self.g)
		self.windows = {}

	def window(self, y, x):
		import numpy as np
		if (y, x) not in self.windows:
			t = self.g[y:y + FIT_WIN, x:x + FIT_WIN]
			self.windows[(y, x)] = (np.conj(np.fft.rfft2(t, s=self.shape)), float((t ** 2).sum()))
		return self.windows[(y, x)]


def best_fit(src, y, x, dst):
	"""The RMS colour difference between src's window at (y, x) and the place in dst where its grey fits best (the least
	squared difference at any shift, by FFT correlation)."""
	import numpy as np
	tf, tsq = src.window(y, x)
	corr = np.fft.irfft2(dst.fft * tf, s=dst.shape)
	vh, vw = dst.win_sq.shape
	by, bx = divmod(int(np.argmin(dst.win_sq - 2 * corr[:vh, :vw] + tsq)), vw)
	d = src.rgb[y:y + FIT_WIN, x:x + FIT_WIN] - dst.rgb[by:by + FIT_WIN, bx:bx + FIT_WIN]
	return float(np.sqrt((d ** 2).mean()))


def fit_windows(frames, r, varying):
	"""Each judged window of a varying scene as (x, y, r-object's fit, the client's own fit): r-object's window looked up in every
	take, the best of them, and each take's window looked up in the others, the worst take's best."""
	import numpy as np
	h, w = varying.shape
	if h < FIT_WIN or w < FIT_WIN:
		return []
	takes = [FitFrame(f) for f in frames]
	rf = FitFrame(r)
	out = []
	for y in tile_starts(h, FIT_WIN):
		for x in tile_starts(w, FIT_WIN):
			if varying[y:y + FIT_WIN, x:x + FIT_WIN].mean() < FIT_JUDGED:
				continue
			own = max(min(best_fit(t, y, x, o) for o in takes if o is not t) for t in takes)
			fit = min(best_fit(rf, y, x, t) for t in takes)
			out.append((x, y, fit, own))
			# (a window's FFT is the size of the whole frame and serves its own place alone: kept for every window, a
			# case's would take most of a gigabyte)
			for f in (*takes, rf):
				f.windows.pop((y, x), None)
	return out


# rest_tests: the client's own pixels further apart than this many levels are left out, with those within REST_REACH px of them
REST_LEVELS = 2
REST_REACH = 8


def rest_tests(frames, r, spread, d):
	"""The tile tests on the part of a picture the client draws the same in every session: (share left out, crowded, far). Left out are
	the pixels where the takes are more than REST_LEVELS apart and, as r-object places such content anew too, every pixel where r-object is
	that far from all of them. So only r-object's small misses are left to find: a failure is one no placement explains, and a pass says nothing."""
	import numpy as np
	anew = grow_max((np.maximum(spread, d) > REST_LEVELS).astype(np.uint8), REST_REACH) > 0
	kept = [np.where(anew[..., None], frames[0], f) for f in frames]
	mine = np.where(anew[..., None], frames[0], r)
	apart = np.zeros_like(spread)
	for i in range(len(kept)):
		for j in range(i + 1, len(kept)):
			apart = np.maximum(apart, np.abs(kept[i] - kept[j]).max(axis=2))
	floor = np.maximum(grow_max(apart, FLOOR_REACH), 1)
	dists = [np.abs(mine - f).max(axis=2) for f in kept]
	_, crowded, far = tile_tests(kept, dists, np.min(np.stack(dists), axis=0) > floor, apart)
	return float(anew.mean()), crowded, far


# What is said of a scene whose textured parts are outside a family of figures' limit (textures.py)
TEXTURE_WORDS = {
	"share": "the pattern isn't the material's texture at the size, direction and place Roblox shows it",
	"whole": "the pattern isn't the material's texture at the size, direction and place Roblox shows it",
	"left": "there is a pattern the material's texture doesn't have",
	"mix": "the texture's colour, relief or shine shows too strongly or too weakly",
	"fine": "there is too much or too little fine detail",
	"mid": "there is too much or too little medium-sized detail",
	"coarse": "there is too much or too little coarse detail",
	"light": "the brightness or colour of a part is off",
	"tone": "the brightness or colour of an area is off"}


def texture_figures(c, r, out):
	"""Judges frame `r`'s textured parts (textures.py) and notes the figures in `out`. Returns the pixels they don't cover, which the pixel
	rule still judges, and the families of figures outside their limit."""
	import textures
	scene, known, limits = textures.Scene(c, TEXTURES["images"]), TEXTURES["scenes"][c["key"]], textures.LIMITS
	figures, places = scene.numbers(r)
	away = textures.away(known["spread"], figures)
	off = [f for f, (z, _) in away.items() if z > limits[f]]
	out["textures"] = {"pictures": known["pictures"], **({"faint": True} if (textures.generation(c), c["name"]) in textures.FAINT else {}), "share": round(float(scene.mask.mean()), 4), "places": places, "outside": off,
		"figures": {f: {"off": round(z, 1), "limit": limits[f], "at": at, "r_object": round(figures[at], 4), "client": known["spread"][at]}
			for f, (z, at) in away.items()}}
	return ~scene.mask, off


def score_case(c, run, held=None):
	"""One case's verdict (_score_case), with its loaded check applied: a scene whose takes did not clear their untextured floor may show
	the client without its textures, so it isn't measured, whether r-object's picture agrees with them or not; it is in the total."""
	out = _score_case(c, run, held)
	floor = out.pop("_floor", None)
	if out["status"] == "matches" and out.get("textures", {}).get("faint"):
		out.update(status="excluded", reason="its texture shows too faintly for the rule to tell a wrong one")
	if checked_only(c):
		return out  # (its takes' own logs show the textures loaded, which is what the floor can only guess at)
	proven = held is None and takes_proven(takes(c))
	if proven:
		out["texturesProven"] = True
		floor = None  # (the same, from an ordinary Studio's takes; a MaterialVariant's images are still not covered)
	# (only a verdict that compared pixels: r-object drawing nothing is a miss whatever the takes show)
	compared = "pastShare" in out and out["status"] in ("matches", "differs")
	if held is None and compared and variants_unverified(c):
		out["variantTextureLoad"] = "unverified"
		floor = floor or "it draws a MaterialVariant, whose own images no check of the recorder covers yet"
	if floor and compared:
		textures_unproven(out, floor)
	return out


def textures_unproven(out, why):
	"""Turns a verdict into a scene that isn't measured, since its takes may lack its textures. What was measured of the picture stays."""
	out.pop("near", None)
	out.update(status="unchecked", reason=f"texture load unverified: {why}")


def loaded_floor(frames, drawn, flat_frame):
	"""Whether a textured scene's takes `frames` clear their untextured floor (TAKES_ABOVE_FLAT), by r-object's frame of the scene and its
	frame without textures (or None): (the figures, why they do not or None)."""
	import numpy as np
	if flat_frame is None:
		return {}, "it cannot be checked, as r-object's untextured render of it was not drawn"
	textured = np.abs(drawn.astype(np.int16) - flat_frame.astype(np.int16)).max(axis=2) > TEXTURED_LEVELS
	if textured.sum() < TEXTURED_MIN:
		return {}, f"its textures cover too little of the frame to check ({int(textured.sum())} px)"
	on = [fine_detail(f, textured) for f in frames]
	flat = fine_detail(flat_frame, textured)
	why = None
	if min(on) < TAKES_ABOVE_FLAT * flat:
		why = (f"where the textures are, the client's takes show little more detail ({', '.join(f'{d:.2f}' for d in on)}) "
			f"than the scene drawn without textures ({flat:.2f}): both may have been taken before their textures loaded")
	return {"flatDetail": round(flat, 2), "texturedDetail": [round(d, 2) for d in on], "texturedPixels": int(textured.sum())}, why


def stars_of(frames, tk):
	"""The stars of a night scene's takes `tk` (stars.py Night), None for any other scene."""
	import stars
	return stars.night(frames, sessions_of(tk))


def sessions_of(tk):
	"""The recording session of each take, by the name its .json gives; a take without one is a session of its own."""
	return [str(json.loads(t.with_suffix(".json").read_text(encoding="utf-8")).get("session") or t.name) for t in tk]


def _score_case(c, run, held=None):
	import numpy as np
	tk, png = sides(c, run, held)
	out = {"group": c["group"], "name": c["name"], "key": c["key"], "takes": len(tk), "size": list(c["size"]), "quality": c["quality"]}
	# (the view both sides were drawn at, when the frames are the centre of a larger one: recorded_view)
	if held is None and recorded_view(c):
		out["view"] = list(recorded_view(c))
	if len(tk) < 2 and checked_only(c):
		out.update(status="unchecked", reason=UNCHECKED)
		return out
	if len(tk) < 2:
		out["status"] = "uncaptured"
		if len(tk) == 1:
			out["reason"] = ("one take, its textures' load not confirmed: a second take is still to be recorded" if needs_loaded_check(c, tk)
				else "its second take is still to be recorded")
		return out
	moving = [t.stem for t in tk if not json.loads(t.with_suffix(".json").read_text()).get("settled", True)]
	if moving:
		# (the case needs more settle frames, or frames=1 if what it shows never stops moving)
		out.update(status="unsettled", reason=f"the client was still changing at its last frame ({', '.join(moving)})")
		return out
	if held is None:
		for frame in render_frames(c, run):
			errs = frame.with_suffix(".errors.json")
			if errs.exists():
				out["rObjectErrors"] = json.loads(errs.read_text())[:3]
				prefix = "" if frame == png else "untextured render: "
				message = out["rObjectErrors"][0] if out["rObjectErrors"] else "see the render errors"
				out.update(status="differs", reason=f"{prefix}r-object's script stopped before the scene was finished: {message}")
				return out
	if held is not None and (png is None or not png.exists()):
		out.update(status="uncaptured", reason=f"no client take {held}")
		return out
	if not png.exists():
		out.update(status="differs", reason="r-object drew nothing (render failed)")
		return out
	frames = [load_frame(c, p) for p in tk]
	r = drawn = load_frame(c, png)
	# (a scene whose textures move: its textured parts are judged by their figures and are black in everything below, or their flecks
	# would pass for stars)
	seen, off = None, []
	if held is None and c["key"] in TEXTURES["scenes"]:
		seen, off = texture_figures(c, drawn, out)
		frames, r = [f * seen[..., None] for f in frames], drawn * seen[..., None]
		drawn = r
	# (a night scene's stars leave the pixel rule, and are judged by themselves where the rest passes: stars.py)
	night = stars_of(frames, tk)
	if night:
		frames, r, out["_stars"] = night.left_out(frames, drawn)  # (_stars: for frame_images; not written out)
	# (a textured scene whose takes disagree on fine detail had one captured before its textures loaded: set apart, not a miss;
	# the recorder's asset wait covered only Metal, Glass and Foil)
	# (a scene whose textures move is judged by other pictures, each proven loaded, wherever a texture shows: no check needed here)
	if held is None and needs_loaded_check(c, tk) and c["key"] not in TEXTURES["scenes"]:
		fine = [fine_detail(f) for f in frames]
		if min(fine) <= 0 or max(fine) / min(fine) > TAKES_DETAIL_AGREE:
			out.update(status="excluded", reason=f"the client's takes disagree on texture detail ({', '.join(f'{d:.2f}' for d in fine)}): "
				"one was likely taken before its textures loaded, so it is recorded again", takesDetail=[round(d, 2) for d in fine])
			return out
		# (the floor: what it finds goes in _floor, applied to the verdict by score_case)
		out["takesDetail"] = [round(d, 2) for d in fine]
		flat_png = run / c["group"] / f"{c['key']}-flat.png"
		figures, why = loaded_floor(frames, drawn, load_frame(c, flat_png) if flat_png.exists() else None)
		out.update(figures)
		if why:
			out["_floor"] = why
	h, w, _ = frames[0].shape
	spread = np.zeros((h, w), dtype=np.int16)
	for i in range(len(frames)):
		for j in range(i + 1, len(frames)):
			spread = np.maximum(spread, np.abs(frames[i] - frames[j]).max(axis=2))
	floor = np.maximum(grow_max(spread, FLOOR_REACH), 1)
	dists = [np.abs(r - f).max(axis=2) for f in frames]
	d = np.min(np.stack(dists), axis=0)
	past = d > floor
	n = h * w
	client_share = float((spread > 1).sum()) / n
	past_share = float(past.sum()) / n
	d0 = dists[0]
	at = np.unravel_index(int(np.argmax(d - floor)), d.shape)
	out.update({
		"clientShare": round(client_share, 6),
		"clientMax": int(spread.max()),
		"pastShare": round(past_share, 6),
		"pastPixels": int(past.sum()),
		"within2": round(float((d0 <= 2).sum()) / n, 6),
		"within8": round(float((d0 <= 8).sum()) / n, 6),
		"maxDiff": int(d.max()),
		"maxPast": int((d - floor).max()),
		"maxAt": [int(at[1]), int(at[0])],
	})
	# (a varying scene, README.md "When the client varies": inside a judged window the fit decides, not the count of
	# pixels, as two takes can agree there by chance)
	judged = np.zeros((h, w), dtype=bool)
	fit_fails = False
	if client_share > VARIES_SHARE and seen is None:
		if not places_textures(c):
			# (what the client draws anew each session cannot decide the scene, but the rest of the picture can fail it)
			left_out, crowded, far = rest_tests(frames, r, spread, d)
			out["rest"] = {"leftOut": round(left_out, 6), "crowded": len(crowded), "far": len(far)}
			# (and where any two of the pictures differ, r-object's among them, it shows as much fine detail as the client's, by the limits
			# of a scene whose textures vary: over the takes' own differences alone, what it places elsewhere would count as left out)
			anew = np.maximum(spread, np.max(np.stack(dists), axis=0)) > 1
			takes_detail, r_detail = [detail(f, anew) for f in frames], detail(r, anew)
			out["rest"]["detail"] = {"r_object": round(r_detail, 2), "takes": [round(t, 2) for t in takes_detail]}
			outside = not DETAIL_LOW * min(takes_detail) <= r_detail <= DETAIL_HIGH * max(takes_detail)
			if outside:
				out["rest"]["detail"]["outside"] = True
			if crowded or far:
				more = f" and shows {'less' if r_detail < min(takes_detail) else 'more'} fine detail than any take where the pictures differ"
				out.update(status="differs", reason="the client's takes differ on many pixels for a reason other than texture placement "
					"(moving content, or content that differs between sessions), and r-object differs from them outside those pixels too"
					+ (more if outside else ""))
				return out
			out.update(status="varies", reason="the client's takes differ on most pixels for a reason other than texture placement "
				"(moving content, or content that differs between sessions): pixels cannot decide this scene")
			return out
		fits = fit_windows(frames, r, spread > 1)
		if not fits:
			out.update(status="varies", reason="the client's takes differ on most pixels, and the frame is too small to "
				"compare in windows")
			return out
		ratio = np.array([f / max(o, 0.5) for _, _, f, o in fits])
		own = float(np.median([o for _, _, _, o in fits]))
		failing = [(x, y) for x, y, f, o in fits if f > FIT_K * o + FIT_A]
		out["fit"] = {"windows": len(fits), "failing": len(failing), "median": round(float(np.median(ratio)), 3),
			"worst": round(float(ratio.max()), 3), "own": round(own, 2)}
		out["_windows"] = fits  # (for frame_images; not written out)
		if own > FIT_OWN_MAX:
			out.update(status="varies", reason=f"the client's takes do not fit each other at any shift (RMS {own:.0f}/255 "
				"at the median window): pixels cannot decide this scene")
			return out
		for x, y, _, _ in fits:
			judged[y:y + FIT_WIN, x:x + FIT_WIN] = True
		fit_fails = len(failing) > FIT_FAILING * len(fits) or out["fit"]["median"] > FIT_MEDIAN
		takes_detail = [detail(f, spread > 1) for f in frames]
		r_detail = detail(r, spread > 1)
		out["fit"]["detail"] = {"r_object": round(r_detail, 2), "takes": [round(d, 2) for d in takes_detail]}
		if not DETAIL_LOW * min(takes_detail) <= r_detail <= DETAIL_HIGH * max(takes_detail):
			fit_fails = True
			out["fit"]["detail"]["outside"] = True
	tiles, crowded, far = tile_tests(frames, dists, past & ~judged, spread, seen)
	out["tiles"] = {"size": TILE, "count": len(tiles), "crowded": len(crowded), "far": len(far)}
	if crowded:
		_, count, allowed = max(crowded, key=lambda t: t[1] - t[2])
		out["tiles"]["mostPast"] = [count, round(allowed, 1)]
	if far:
		_, dist, allowed = max(far, key=lambda t: t[1] - t[2])
		out["tiles"]["furthest"] = [round(dist, 2), round(allowed, 2)]
	# (what the page's difference shows red, and where it crops to: r-object's pixels past the floor in the tiles that fail)
	bad = np.zeros((h, w), dtype=bool)
	for (x0, y0, x1, y1), _, _ in crowded + far:
		bad[y0:y1, x0:x1] = True
	out["_bad"] = bad & past  # (for frame_images; not written out)
	if "fit" in out:
		for x, y, f, o in out["_windows"]:
			if f > FIT_K * o + FIT_A:
				bad[y:y + FIT_WIN, x:x + FIT_WIN] = True
	if bad.any():
		ys, xs = np.nonzero(bad)
		out["region"] = [int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1]
	if not crowded and not far and not fit_fails and not off:
		out["status"] = "matches"
	else:
		out["status"] = "differs"
		out["near"] = "fit" not in out and (past_share < NEAR_SHARE or out["maxPast"] <= NEAR_LEVELS)
		if off:
			out["near"] = False
			out["reason"] = "on its textured parts, " + "; ".join(TEXTURE_WORDS[f] for f in off)
		if out.get("fit", {}).get("detail", {}).get("outside") and not crowded and not far:
			d = out["fit"]["detail"]
			out["reason"] = (f"r-object draws {'less' if d['r_object'] < min(d['takes']) else 'more'} fine detail where the client's takes "
				f"vary ({d['r_object']} against the takes' {min(d['takes'])}-{max(d['takes'])}) than the window fit allows")
	if night:
		out["stars"] = {"takes": [len(t) for t in night.takes]}
		if out["status"] == "matches":
			out.update(night.judge(drawn))
			if out["status"] == "differs":
				out["near"] = False
	return out


# The page's frames are lossy WebP at this quality, for looking at: the verdicts come from the lossless frames.
FRAME_QUALITY = 85
# A case that differs shows its frames cropped to this much of the picture at most, at native pixels: the window
# holding the most pixels past the floor (the whole region when it fits).
CROP = (320, 180)


def crop_window(past, w, h):
	"""(x, y, cw, ch): the crop of a w x h frame that shows the most of `past`, at most CROP in size."""
	import numpy as np
	cw, ch = min(w, CROP[0]), min(h, CROP[1])
	if not past.any():
		return (w - cw) // 2, (h - ch) // 2, cw, ch
	ys, xs = np.nonzero(past)
	x0, y0, x1, y1 = int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1
	if x1 - x0 <= cw and y1 - y0 <= ch:
		x = min(max((x0 + x1 - cw) // 2, 0), w - cw)
		y = min(max((y0 + y1 - ch) // 2, 0), h - ch)
		return x, y, cw, ch
	sat = integral(past)
	counts = sat[ch:, cw:] - sat[:-ch, cw:] - sat[ch:, :-cw] + sat[:-ch, :-cw]
	y, x = np.unravel_index(int(np.argmax(counts)), counts.shape)
	return int(x), int(y), cw, ch


def frame_images(c, run, res, folder, held=None):
	"""The page's frames of a case, written under `folder` as <group>/<case>.<side>.webp: for a case that matches the
	client's frame; for one that differs the client's frame, r-object's and their difference (grey where r-object is within the
	client's noise floor, red where it is past it, brighter by how far, x4 so 1/255 steps show), cropped alike to
	where they differ most. Returns their entries for the results."""
	import numpy as np
	from PIL import Image
	tk, png = sides(c, run, held)
	a = load_frame(c, tk[0])
	h, w, _ = a.shape
	shown = [("client", "Roblox client", a)]
	box = (0, 0, w, h)
	if res["status"] != "matches" and png.exists():
		r = load_frame(c, png)
		if r.shape == a.shape:
			frames = [load_frame(c, p) for p in tk]
			d = np.min(np.stack([np.abs(r - f).max(axis=2) for f in frames]), axis=0)
			past = res.get("_bad")
			past = np.zeros((h, w), dtype=bool) if past is None else past.copy()
			caption = "Difference (x4; red: past the client's noise floor, in the tiles that fail)"
			if res.get("stars", {}).get("outside"):
				past, caption = res["_stars"], "Difference (x4; red: the client's stars and r-object's, compared as a whole and not each at its place)"
			elif "_stars" in res:
				d, caption = np.where(res["_stars"], 0, d), caption[:-1] + "; the stars left out)"
			level = np.clip(d * 4, 0, 255).astype(np.uint8)
			if "_windows" in res:
				# (a varying scene: each judged window grey by r-object's fit over its limit, red where it fails)
				for x, y, fit, own in res["_windows"]:
					over = fit / (FIT_K * own + FIT_A)
					level[y:y + FIT_WIN, x:x + FIT_WIN] = min(255, int(160 * over))
					if over > 1:
						past[y:y + FIT_WIN, x:x + FIT_WIN] = True
				caption = ("Difference (x4; red: past the floor in the tiles that fail; where the client varies, each "
					"window by r-object's fit over its limit, red past it)")
			heat = np.stack([level, level, level], axis=2)
			heat[past] = np.stack([np.maximum(level[past], 96), level[past] // 5, level[past] // 5], axis=1)
			shown += [("r-object", "r-object", r), ("difference", caption, heat)]
			x, y, cw, ch = crop_window(past, w, h)
			box = (x, y, x + cw, y + ch)
	x0, y0, x1, y1 = box
	where = "" if box == (0, 0, w, h) else f", pixels {x0}-{x1} by {y0}-{y1} of {w}x{h}"
	out = []
	for side, caption, img in shown:
		rel = f"{c['group']}/{frame_stem(c['name'])}.{side}.webp"
		dest = folder / rel
		dest.parent.mkdir(parents=True, exist_ok=True)
		Image.fromarray(img[y0:y1, x0:x1].astype(np.uint8)).save(dest, quality=FRAME_QUALITY, method=6)
		out.append({"src": rel, "caption": caption + where, "width": x1 - x0, "height": y1 - y0})
	return out


# A case the board cannot score: the client has no two takes of it, was still changing when they were taken, or its
# takes differ too widely for pixels to decide it. "unchecked": it draws a texture pack and has no two checked takes
# (CHECKED_TAKES); the page counts it as not matching, like any case not run.
UNSCORED = ("uncaptured", "unsettled", "varies", "excluded", "unchecked")
UNCHECKED = "not recorded with checked textures"


# Cases scored at once
SCORE_THREADS = min(8, os.cpu_count() or 1)


def thinned(run):
	"""The pictures an older run no longer has, <group>/<key>.png: they were let go after it was scored, so they are no misses."""
	try:
		return json.loads((run / "thinned.json").read_text(encoding="utf-8"))["gone"]
	except FileNotFoundError:
		return []


def cmd_score(a):
	# A worker, an image encoder or the client check can still fail after another row finishes.
	# Stage each file on its destination volume. Nothing live changes until the whole batch is ready.
	with ExitStack() as stack:
		def stage(folder):
			return Path(stack.enter_context(tempfile.TemporaryDirectory(dir=folder)))

		score_board(a, stage)


def score_board(a, stage):
	if a.client_take is not None and (a.write or a.frames):
		raise SystemExit("board: --client-take tests the rule on the client; it writes no board.json or frames")
	run = run_dir(a.run)
	groups = load_groups(a.groups, a.per_group)
	apart = json.loads(Path(a.unscored).read_text(encoding="utf-8")) if a.unscored else {}
	notes = json.loads(Path(a.notes).read_text(encoding="utf-8")) if a.notes else {}
	unverified = set(json.loads(Path(a.unverified).read_text(encoding="utf-8"))) if a.unverified else set()
	UNVERIFIED.clear()
	UNVERIFIED.update(unverified)
	pending = json.loads(Path(a.texture_pending).read_text(encoding="utf-8")) if a.texture_pending else {}
	was = json.loads(Path(a.unchecked_notes).read_text(encoding="utf-8")) if a.unchecked_notes else {}
	VARIANTS_UNVERIFIED.clear()
	VARIANTS_UNVERIFIED.update(json.loads(Path(a.variants_unverified).read_text(encoding="utf-8")) if a.variants_unverified else [])
	others = load_recordings(a)
	load_textures(a)
	items = [(title, c) for _, title, cases in groups for c in cases]
	gone = [f for f in thinned(run) if not (run / f).exists()]
	if any(f"{c['group']}/{c['key']}{end}.png" in gone for _, c in items for end in ("", "-flat")):
		raise SystemExit(f"board: {len(gone)} pictures of {run.name} were let go after it was scored ({run / 'thinned.json'}): draw a new run")
	if a.client_take is None:
		with futures.ThreadPoolExecutor(max_workers=SCORE_THREADS) as pool:
			list(pool.map(lambda item: check_render_settings(item[1], run), items))
	folder = stage(HERE) if a.frames or a.write else None
	nights = night_scenes()

	def one(item):
		title, c = item
		res = score_case(c, run, a.client_take)
		# (a scene listed apart for a reason of its own: --unscored, key -> reason, read from the files its rulings name)
		# (a scene whose textures may have been captured before they loaded, score --unverified, and whose takes cleared the untextured
		# floor in score_case: a match shows that they had loaded, since r-object draws them loaded, but a miss may come from a take
		# that lacks one of them, so it isn't measured. The same for a miss in a material whose texture files the recorder's map does
		# not hold yet, score --texture-pending)
		if not checked_only(c) and not res.get("texturesProven") and "pastShare" in res and res["status"] in ("matches", "differs"):
			if c["key"] in unverified:
				res["textureLoad"] = "unverified"
				if res["status"] == "differs":
					textures_unproven(res, "the recorder may have taken a picture before this scene's material textures loaded")
			if c["key"] in pending and res["status"] == "differs":
				res["texturePending"] = pending[c["key"]]
				textures_unproven(res, f"the recorder's texture files for {', '.join(pending[c['key']])} are not mapped yet")
		# (a known cause of a scene's difference, shown as its miss's note: score --notes)
		if c["key"] in notes and res.get("status") == "differs" and not res.get("reason"):
			res["reason"] = notes[c["key"]]
		# (a waiting scene's result on its older takes, kept beside it and in no count: score --unchecked-notes)
		if res["status"] == "unchecked" and res["reason"] == UNCHECKED and c["key"] in was:
			res["older"] = {k: was[c["key"]][k] for k in ("status", "passedOlderTest")}
			res["reason"] = f"{UNCHECKED}; {was[c['key']]['note']}"
		if "stars" in res:
			nights.add((c["group"], c["name"]))
		if c["key"] in apart:
			res = {k: res[k] for k in ("group", "name", "key", "takes", "size", "quality") if k in res}
			res.update(status="excluded", reason=apart[c["key"]])
		if c["key"] in REFS_FROM and res["status"] != "excluded":
			res["client"] = REFS_FROM[c["key"]]["id"]
		res["title"] = title
		if a.frames and res["status"] not in UNSCORED:
			res["frames"] = frame_images(c, run, res, folder / "frames", a.client_take)
		for kept in ("_windows", "_bad", "_stars"):
			res.pop(kept, None)
		return res

	# (on threads: a varying scene's window search is FFTs, which numpy runs without the GIL)
	with futures.ThreadPoolExecutor(max_workers=SCORE_THREADS) as pool:
		results = list(pool.map(one, items))
	by = {}
	for r in results:
		by.setdefault(r["group"], []).append(r)
	for gid, rs in by.items():
		scored = [r for r in rs if r["status"] not in UNSCORED]
		m = sum(r["status"] == "matches" for r in scored)
		log(f"{gid:24s} {m:4d} / {len(scored):4d} match ({len(rs) - len(scored)} uncaptured, unsettled, varying or set apart)")
	scored = [r for r in results if r["status"] not in UNSCORED]
	m = sum(r["status"] == "matches" for r in scored)
	# (as the page counts them: a scene that isn't measured is in the total and not a match)
	log(f"{'all':24s} {m:4d} / {len(results):4d} match, {len(scored) - m} differ, {len(results) - len(scored)} not measured: {m / max(len(results), 1):.2%}")
	out = Path(a.out) if a.out else run / "scores.json"
	doc = {"schema": SCHEMA, "run": a.run, "client": CLIENT, **({"heldTake": a.client_take} if a.client_take else {}), "cases": results}
	scores = stage(out.parent) / "scores.json"
	scores.write_text(json.dumps(doc, indent=1), encoding="utf-8")
	if a.write:
		board = {"schema": SCHEMA, "r_object": a.r_object_sha or "", "measured": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
			"client": {k: CLIENT[k] for k in ("build", "studio", "source")}, "rule": RULE,
			"groups": [{"id": gid, "title": title} for gid, title, _ in groups], "cases": [
				{k: r[k] for k in r if k not in ("title",)} for r in results]}
		if a.client_check:
			board["clientCheck"] = client_check(Path(a.client_check), results)
		if others:
			board["otherClients"] = [{**{k: e["client"][k] for k in ("id", "build", "studio", "source")},
				"cases": sum(r.get("client") == e["client"]["id"] for r in results)} for e in others]
		# (other rulings' columns, each its own category on the page, never merged into this rule's count: --columns)
		cols = json.loads(Path(a.columns).read_text(encoding="utf-8")) if a.columns else []
		night = night_column(results, nights)
		board["columns"] = [*([night] if night["cases"] else []), *(c for c in cols if not c.get("retired") and c["id"] != night["id"])]
		# (a withdrawn ruling's column, {retired: {date, reason}}: kept with its results, never on the page)
		if any(c.get("retired") for c in cols):
			board["retiredColumns"] = [c for c in cols if c.get("retired")]
		(folder / "board.json").write_text(json.dumps(board, indent=0, separators=(",", ":")) + "\n", encoding="utf-8")
	if a.frames:
		named = [f["src"] for r in results for f in r.get("frames", [])]
		keep = set(named)
		if len(keep) != len(named) or any(not r.get("frames") for r in scored):
			raise SystemExit("board: missing or duplicate page frames")
		for src in named:
			if not FRAME_SRC.fullmatch(src) or not (folder / "frames" / src).is_file():
				raise SystemExit(f"board: invalid or missing page frame {src}")
		frames = HERE / "frames"
		for src in named:
			(frames / src).parent.mkdir(parents=True, exist_ok=True)
			(folder / "frames" / src).replace(frames / src)
	scores.replace(out)
	if a.write:
		(folder / "board.json").replace(HERE / "board.json")
		if a.frames:
			# (a frame no case shows any more goes, so the folder holds exactly what board.json names)
			for path in frames.rglob("*.webp"):
				if path.relative_to(frames).as_posix() not in keep:
					os.remove(path)
	log(f"board: scores in {out}")


NIGHT_SCENES = HERE / "night-scenes.json"


def night_scenes():
	"""The scenes of the night column, (group, name), of night-scenes.json: some of them have no two takes to find stars in yet.
	score adds every other scene whose takes hold stars."""
	listed = json.loads(NIGHT_SCENES.read_text(encoding="utf-8"))
	return {(group, name) for group, names in listed.items() for name in names}


def night_column(results, nights):
	"""The night scenes once more, as a category of their own. A night scene has one verdict, on its ordinary pixels and its
	stars together, so every status and reason here is copied from the scene (night_disagreements)."""
	return {"id": "scenes-stars", "name": "Night skies", "match": NIGHT_MATCH, "how": NIGHT_HOW,
		"cases": [{k: r[k] for k in ("group", "name", "key", "status", "reason") if k in r} for r in results if (r["group"], r["name"]) in nights]}


def night_disagreements(board):
	"""The scenes of the night column whose status or reason is not the one they have among the scenes."""
	verdicts = {(r["group"], r["name"]): (r["status"], r.get("reason")) for r in board["cases"]}
	return [f"{r['group']}/{r['name']}" for col in board.get("columns", []) if col["id"] == "scenes-stars" for r in col["cases"]
		if verdicts.get((r["group"], r["name"])) != (r["status"], r.get("reason"))]


NIGHT_MATCH = ("Night scenes r-object draws the same as Roblox, its stars held to how many there are, how bright, how large and how "
	"spread out, not to their exact places.")
NIGHT_HOW = [
	"Roblox places a night sky's stars anew in every session, so the stars (each one's peak and its 3 x 3 px, in any take or in r-object) "
	"leave the pixel rule; everything between them stays under it. A scene whose other pixels miss differs, whatever its stars.",
	"Where those pixels pass, r-object's stars are held to Roblox's own takes of the scene, one per session, in nine ways: their number, "
	"their number in each of four bands of brightness, their share left of and above the takes' middle star, their number in nine parts of "
	"the sky, and the pixels a star covers. All nine must hold. The limits were set on 216 of Roblox's takes, from half of the recording "
	"sessions. Of 175 takes from the other half, 168 pass them (96 %).",
	"A scene is decided only if its takes hold 30 stars or more on average, and only if eight wrong skies made from one take all fail: no "
	"stars, twice the stars, every star at one brightness, every star in the left, right, upper or lower half, and every star at twice its "
	"size. The others are listed apart. A bright point at the same pixel in every take, such as a neon pixel, is no star and stays under the "
	"pixel rule.",
	"Every one of these scenes is among the scenes too, with this same verdict.",
]


RULE = ("A scene matches when r-object differs from the Roblox client no more than the client differs from itself. Each "
	"scene is captured in fresh client sessions, the second running the scenes in reverse order. A pixel's noise floor "
	f"is the largest channel difference between the client's takes within {FLOOR_REACH} px of it, at least 1/255. In "
	f"every {TILE} px tile, r-object may have at most {COUNT_K:g} pixels further than the floor from the nearest take for "
	"each pixel whose takes differ by more than 1/255 (counted over the 3 x 3 tiles around it), plus "
	f"{COUNT_C}, and its mean distance to the nearest take may be at most {DIST_K:g} times the client's own, plus "
	f"{DIST_A:g}/255. Where the client places textures anew in each session (its takes differ on more than "
	f"{VARIES_SHARE * 100:g} % of the pixels), r-object's {FIT_WIN} px windows must also fit the takes at some shift: at "
	f"most {FIT_FAILING * 100:g} % of them worse than {FIT_K:g} times the client's own fit plus {FIT_A:g}/255, the "
	f"median at most {FIT_MEDIAN:g} times, and r-object's fine detail there must lie within {DETAIL_LOW:g} times the takes' "
	f"lowest and {DETAIL_HIGH:g} times their highest. A scene whose takes differ that much for another reason (moving "
	"content, or content that differs between sessions) differs when r-object misses where they agree, and otherwise isn't measured. In a "
	"textured scene with measured spreads, the textured parts are left out of all that and judged by figures instead: how much of "
	"their pattern the images on Roblox's Materials page explain at one placement, how strongly each image shows, the detail at three "
	"sizes and the mean colour of the part and of every 32 px tile, each held to a set number of the client's own spreads over its pictures of the scene. The "
	"tile and window constants were set on earlier recordings and have not changed; the detail bounds were added after "
	"a spot check of the window-fit matches, and are tested on the next recordings. A scene that places textures, or whose "
	"textures' load the recorder could not verify, is listed apart when its takes disagree by "
	f"more than {round((TAKES_DETAIL_AGREE - 1) * 100)} % on fine detail, or it has one take. It may match only when the lower "
	f"take also shows at least {TAKES_ABOVE_FLAT:g} times the fine detail of the scene drawn without textures; otherwise the scene "
	"isn't measured, texture load unverified. Nor is a scene that draws a MaterialVariant, until the recorder checks a variant's own images. A scene that draws a downloaded texture (a material's, "
	"2022 or older) is scored from the recorder's takes only when each take's own log shows it loaded; with fewer than two such takes it is listed as "
	f"{UNCHECKED} and counts as not matching. Takes from an ordinary Studio count as they are. "
	"The client places a night sky's stars anew in every session: where every take shows them, they leave these pixel tests, and the "
	"scene matches only when r-object's stars pass the night column's tests as well.")


def client_check(path, results):
	"""The rule tried on the client itself (README.md "Tried on the client"): a score --client-take file of these cases,
	as how many scenes with that take it matches and how many more of them sit near the floor, over every scene with
	that take and over the half held out of the rule's calibration (calibration_half)."""
	doc = json.loads(path.read_text())
	keys = {(r["group"], r["name"]): r["key"] for r in results}
	held = [r for r in doc["cases"] if keys.get((r["group"], r["name"])) == r["key"] and r["status"] not in UNSCORED]
	if not doc.get("heldTake") or len(held) < 100:
		raise SystemExit(f"board: {path} scores {len(held)} of these scenes with a held client take: run score --client-take again")

	def counts(rs):
		return {"scored": len(rs), "matches": sum(r["status"] == "matches" for r in rs),
			"near": sum(r["status"] == "differs" and bool(r.get("near")) for r in rs)}

	return {"take": doc["heldTake"], **counts(held), "heldOut": counts([r for r in held if calibration_half(r["key"])])}


# The frame paths the parity page takes (tools/parity-page/render.mjs FRAME_SRC)
FRAME_SRC = re.compile(r"(?:[A-Za-z0-9][A-Za-z0-9_.-]*/)*[A-Za-z0-9][A-Za-z0-9_.-]*\.(?:webp|png|jpg)")


def frame_stem(name):
	return re.sub(r"[^A-Za-z0-9_.-]", lambda m: f"_{ord(m.group()):x}_", name)


def cmd_check(a):
	"""Refuses a board.json whose frames are not here: CI runs this before it builds the page."""
	board = json.loads((HERE / "board.json").read_text(encoding="utf-8"))
	frames = HERE / "frames"
	absent = [f["src"] for r in board["cases"] for f in r.get("frames", []) if not (frames / f["src"]).is_file()]
	if absent:
		raise SystemExit(f"board: {len(absent)} frames board.json names are not in tools/board/frames: {absent[:5]}")
	bad = [f["src"] for r in board["cases"] for f in r.get("frames", []) if not FRAME_SRC.fullmatch(f["src"])]
	if bad:
		raise SystemExit(f"board: {len(bad)} frame paths the parity page refuses: {bad[:5]}")
	apart = night_disagreements(board)
	if apart:
		raise SystemExit(f"board: {len(apart)} night scenes have another verdict in the night column than among the scenes: {apart[:5]}")
	stale = [r for r in board["cases"] if r["status"] == "stale"]
	wrong = [f"{r['group']}/{r['name']}" for r in stale if r.get("frames") or not r.get("reason")]
	if wrong:
		raise SystemExit(f"board: {len(wrong)} stale scenes keep pictures that don't match them, or give no reason: {wrong[:5]}")
	print(f"board: board.json has {len(board['cases'])} scenes, measured {board['measured'][:10]}, {len(stale)} of them stale, and their frames")


def cmd_list(a):
	n = 0
	for gid, title, cases in load_groups(a.groups):
		log(f"{gid:24s} {len(cases):4d} cases  ({title})")
		n += len(cases)
	log(f"{'all':24s} {n:4d} cases")


def main():
	p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
	sub = p.add_subparsers(dest="cmd", required=True)
	for name in ("list", "render", "score", "check"):
		s = sub.add_parser(name)
		s.add_argument("--groups", type=lambda v: set(v.split(",")), default=None)
		s.add_argument("--limit", type=int, default=0)
		s.add_argument("--per-group", type=int, default=0, help="only every k-th case of each group, this many")
		s.add_argument("--run", default="main")
		if name in ("render", "score"):
			s.add_argument("--checked-takes", help="a JSON {scene key: [take paths]} of every scene that draws a downloaded texture, with the recorder's takes whose own log shows it loaded: no other take of the recorder's scores it")
			s.add_argument("--refs-from", help="a JSON list of {client: {id, build, studio, source, optional directory}, keys: [...]}: those scenes' frames from that recording")
		if name == "render":
			s.add_argument("--r-object", required=True)
			s.add_argument("--parallel", type=int, default=2)
		if name == "score":
			s.add_argument("--frames", action="store_true")
			s.add_argument("--write", action="store_true")
			s.add_argument("--out")
			s.add_argument("--r-object-sha")
			s.add_argument("--client-take", type=int, help="score this client take against the others, as r-object would be")
			s.add_argument("--client-check", help="with --write: a --client-take scores file, shown on the page as the rule tried on the client")
			s.add_argument("--unchecked-notes", help="a JSON {scene key: {status, passedOlderTest, note}}: what a scene that now waits for checked textures scored on its older takes")
			s.add_argument("--texture-pending", help="a JSON {scene key: [materials]} whose texture files the recorder's map does not hold yet: a miss there isn't measured")
			s.add_argument("--variants-unverified", help="a JSON list of scene keys that draw a MaterialVariant no check covered: none of them is measured")
			s.add_argument("--unverified", help="a JSON list of scene keys whose textures may have been captured before they loaded: held to the untextured floor, and a miss isn't measured")
			s.add_argument("--texture-spreads", help="a JSON from textures.py: how far the client's own pictures of each scene whose textures move lie apart, and the limits")
			s.add_argument("--texture-images", help="with --texture-spreads: a JSON {asset id: file} of the material images Roblox's Materials page lists")
			s.add_argument("--notes", help="a JSON {scene key: note}: a known cause of that scene's difference, shown as its miss's note")
			s.add_argument("--unscored", help="a JSON {scene key: reason} of scenes listed apart (excluded) with their reason")
			s.add_argument("--columns", help="with --write: a JSON list of other columns ({id, name, match, how, cases}), each its own category (score writes the night column itself); one with retired: {date, reason} is kept in board.json as retiredColumns, not shown")
	a = p.parse_args()
	{"list": cmd_list, "render": cmd_render, "score": cmd_score, "check": cmd_check}[a.cmd](a)


if __name__ == "__main__":
	main()
