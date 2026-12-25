"""Characters: R6 and R15-layout rigs built from parts with a Humanoid, BodyColors, a face, a ShirtGraphic, a hat,
frozen poses, Model:ScaleTo, name display on and off, and several rigs at once."""

from kit import KEPT_AT_TEXTURED, SKIN, c3, camera, case, cf, e, floor, inst, lighting, part, rgb, rng, textured, v3

TITLE = "Characters"
ORDER = 26

VIEW = camera((0, 4, -9), (0, 2.8, 0), 45)
CLOSE = camera((0, 4.6, -3.2), (0, 4.4, 0), 40)
NO_NAME = [["DisplayDistanceType", {"$e": "HumanoidDisplayDistanceType.None"}]]
POSES = {
	"wave": {"RightArm": [0, 0, 150]},
	"walk": {"LeftArm": [30, 0, 0], "RightArm": [-30, 0, 0], "LeftLeg": [-30, 0, 0], "RightLeg": [30, 0, 0]},
	"t-pose": {"LeftArm": [0, 0, -90], "RightArm": [0, 0, 90]},
	"sit": {"LeftLeg": [90, 0, 0], "RightLeg": [90, 0, 0]},
}


def rig(kind="R6", at=(0, 0, 0), **spec):
	out = {"type": kind, "at": list(at), "humanoidProps": NO_NAME}
	out.update(spec)
	return out


def cases():
	out = []
	for kind in ("R6", "R15"):
		cam = VIEW
		out.append(case(f"{kind}-plain", scene="character", world=[floor()], rigs=[rig(kind)], cam=cam))
		out.append(case(f"{kind}-bodycolors", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN)], cam=cam))
		out.append(case(f"{kind}-face-close", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN)],
			cam=CLOSE if kind == "R6" else camera((0, 5.4, -3.2), (0, 5.2, 0), 40)))
		out.append(case(f"{kind}-no-face", scene="character", world=[floor()], rigs=[rig(kind, face=False)], cam=cam))
		out.append(case(f"{kind}-shirtgraphic", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN,
			graphic="rbxasset://textures/SurfacesDefault.png")], cam=cam))
		out.append(case(f"{kind}-hat", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN, hat={})], cam=cam))
		out.append(case(f"{kind}-name-shown", scene="character", world=[floor()], rigs=[rig(kind, name="Board",
			humanoidProps=[])], cam=cam))
		out.append(case(f"{kind}-no-humanoid", scene="character", world=[floor()], rigs=[rig(kind, humanoid=False,
			colors=SKIN)], cam=cam))
		for pose, angles in POSES.items():
			out.append(case(f"{kind}-pose-{pose}", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN,
				pose=angles)], cam=camera((5, 4, -7), (0, 2.8, 0), 45)))
		for s in (0.5, 2, 4):
			out.append(case(f"{kind}-scale-{s}", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN, scale=s)],
				cam=camera((0, 3 * s + 1, -8 * s), (0, 2.8 * s, 0), 45)))
		out.append(case(f"{kind}-back", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN, yaw=180)], cam=cam))
		out.append(case(f"{kind}-night", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN)], cam=cam,
			light=lighting(ClockTime=0)))
	out.append(case("crowd", scene="character", world=[floor()], rigs=[rig("R6" if k % 2 else "R15", (-6 + 3 * k, 0, k % 3),
		colors=[["TorsoColor3", rgb(40 * k, 100, 200 - 20 * k)]], yaw=20 * k) for k in range(5)],
		cam=camera((0, 6, -16), (0, 2.5, 0), 50)))
	for seed in range(24):
		r = rng("characters", seed)
		colors = [[n, c3(*[round(r.random(), 2) for _ in range(3)])] for n in ("HeadColor3", "TorsoColor3", "LeftArmColor3",
			"RightArmColor3", "LeftLegColor3", "RightLegColor3")]
		pose = {k: [round(r.uniform(-90, 90), 1), 0, round(r.uniform(-60, 60), 1)] for k in ("LeftArm", "RightArm", "LeftLeg",
			"RightLeg") if r.random() < 0.5}
		spec = rig(r.choice(["R6", "R15"]), colors=colors, pose=pose, yaw=round(r.uniform(-60, 60), 1))
		if r.random() < 0.3:
			spec["hat"] = {"color": c3(round(r.random(), 2), 0.3, 0.3)}
		out.append(case(f"fuzz-{seed:02d}", scene="character", world=[floor(Material=e("Material.Grass"),
			Color=c3(0.3, 0.6, 0.3))], rigs=[spec], cam=VIEW, light=lighting(ClockTime=round(r.uniform(7, 18), 2))))
	return out + more() + composited()


def more():
	out = []
	extra = {
		"arms-forward": {"LeftArm": [-90, 0, 0], "RightArm": [-90, 0, 0]},
		"arms-back": {"LeftArm": [60, 0, 0], "RightArm": [60, 0, 0]},
		"splits": {"LeftLeg": [0, 0, -60], "RightLeg": [0, 0, 60]},
		"twist": {"LeftArm": [0, 90, 0], "RightArm": [0, -90, 0]},
		"all-limbs": {"LeftArm": [-45, 20, -30], "RightArm": [30, -20, 45], "LeftLeg": [-30, 0, -10], "RightLeg": [20, 0, 10]},
	}
	for kind in ("R6", "R15"):
		for pose, angles in extra.items():
			out.append(case(f"{kind}-pose-{pose}", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN, pose=angles)],
				cam=camera((5, 4, -7), (0, 2.8, 0), 45)))
		for s in (0.2, 6):
			out.append(case(f"{kind}-scale-{s}", scene="character", world=[floor(Size=v3(200, 1, 200))], rigs=[rig(kind, colors=SKIN,
				scale=s)], cam=camera((0, 3 * s + 1, -8 * s - 1), (0, 3 * s, 0), 45)))
		out.append(case(f"{kind}-side", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN, yaw=90)], cam=VIEW))
		out.append(case(f"{kind}-from-above", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN)],
			cam=camera((0.01, 14, -1), (0, 2, 0), 45)))
		out.append(case(f"{kind}-low-sun", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN)], cam=VIEW,
			light=lighting(ClockTime=6.6)))
		out.append(case(f"{kind}-dusk", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN)], cam=VIEW,
			light=lighting(ClockTime=17.9)))
		out.append(case(f"{kind}-hat-red", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN, hat={"color":
			c3(0.8, 0.1, 0.1)})], cam=VIEW))
		out.append(case(f"{kind}-face-close-night", scene="character", world=[floor()], rigs=[rig(kind, colors=SKIN)],
			cam=CLOSE if kind == "R6" else camera((0, 5.4, -3.2), (0, 5.2, 0), 40), light=lighting(ClockTime=0)))
	out.append(case("crowd-ten", scene="character", world=[floor()], rigs=[rig("R6" if k % 2 else "R15", (-9 + 2 * k, 0, (k % 4) * 1.5),
		colors=[["TorsoColor3", rgb(25 * k, 200 - 15 * k, 120)]], yaw=15 * k - 60) for k in range(10)],
		cam=camera((0, 7, -18), (0, 2.5, 2), 55)))
	out.append(case("pair-facing", scene="character", world=[floor()], rigs=[rig("R6", (-1.5, 0, 0), colors=SKIN, yaw=-90),
		rig("R15", (1.5, 0, 0), colors=SKIN, yaw=90)], cam=camera((0, 4, -8), (0, 2.8, 0), 45)))
	for seed in range(24, 36):
		r = rng("characters", seed)
		colors = [[n, c3(*[round(r.random(), 2) for _ in range(3)])] for n in ("HeadColor3", "TorsoColor3", "LeftArmColor3",
			"RightArmColor3", "LeftLegColor3", "RightLegColor3")]
		pose = {k: [round(r.uniform(-90, 90), 1), round(r.uniform(-30, 30), 1), round(r.uniform(-60, 60), 1)] for k in
			("LeftArm", "RightArm", "LeftLeg", "RightLeg") if r.random() < 0.6}
		spec = rig(r.choice(["R6", "R15"]), colors=colors, pose=pose, yaw=round(r.uniform(-180, 180), 1),
			scale=r.choice([1, 1, 0.8, 1.3]))
		if r.random() < 0.4:
			spec["hat"] = {"color": c3(round(r.random(), 2), round(r.random(), 2), 0.3)}
		out.append(case(f"fuzz-{seed:02d}", scene="character", world=[floor(Material=e("Material.Grass"), Color=c3(0.3, 0.6, 0.3))],
			rigs=[spec], cam=r.choice([VIEW, camera((5, 4, -7), (0, 2.8, 0), 45)]), light=lighting(ClockTime=round(r.uniform(7, 18), 2))))
	# (a hat's handle is Plastic in scenes/character.luau, where kit.textured cannot see it: those keep a textured
	# case's frame)
	for c in out:
		if textured(c["context"]) is None and any("hat" in r for r in c["context"]["rigs"]):
			c["settle"] = KEPT_AT_TEXTURED - 30 * (c["frames"] - 1)
	return out


# Which Part-built body parts a client draws through a composited texture, darker and without Plastic's grain: flat
# Ambient 0.7 on white and orange 2 x 2 x 1 parts in a row (from +X to -X on screen right to left: SmoothPlastic and
# Plastic blocks, an R6 Torso with a Humanoid, an R15 UpperTorso with one, without one, in SmoothPlastic, with BodyColors,
# an R6 Torso with BodyColors, one without a Humanoid, an R15 UpperTorso and an R6 Torso with a Shirt, a "Torso" in an
# R15 rig); heads and arms of both rigs; and a low sun on the grain (notes/render.md "Characters")
FLAT = lighting(Ambient=c3(0.7, 0.7, 0.7), OutdoorAmbient=c3(0, 0, 0), Brightness=0, EnvironmentDiffuseScale=0,
	EnvironmentSpecularScale=0, GlobalShadows=False)
SHIRT = "rbxasset://textures/SurfacesDefault.png"


def limb(x, name, color, material="Plastic", rig=None, colors=False, shirt=False):
	kids = [part(Name=name, Size=v3(2, 2, 1), CFrame=cf(x, 1, 0), Color=c3(*color), Material=e(f"Material.{material}"))]
	if rig:
		kids.append(inst("Humanoid", {"RigType": e(f"HumanoidRigType.{rig}"), "DisplayDistanceType": e("HumanoidDisplayDistanceType.None")}))
	if colors:
		kids.append(inst("BodyColors", {"TorsoColor3": c3(*color)}))
	if shirt:
		kids.append(inst("Shirt", {"ShirtTemplate": SHIRT}))
	return inst("Model", {"Name": f"M{x}"}, kids)


def composited():
	out = []
	for name, color in (("white", (1, 1, 1)), ("orange", (0.8, 0.45, 0.25))):
		row = [
			part(Size=v3(2, 2, 1), CFrame=cf(0, 1, 0), Color=c3(*color), Material=e("Material.SmoothPlastic")),
			part(Size=v3(2, 2, 1), CFrame=cf(3, 1, 0), Color=c3(*color), Material=e("Material.Plastic")),
			limb(6, "Torso", color, rig="R6"),
			limb(9, "UpperTorso", color, rig="R15"),
			limb(12, "UpperTorso", color),
			limb(15, "UpperTorso", color, "SmoothPlastic", rig="R15"),
			limb(18, "UpperTorso", color, rig="R15", colors=True),
			limb(21, "Torso", color, rig="R6", colors=True),
			limb(24, "Torso", color),
			limb(27, "UpperTorso", color, rig="R15", shirt=True),
			limb(30, "Torso", color, rig="R6", shirt=True),
			limb(33, "Torso", color, rig="R15"),
		]
		out.append(case(f"composited-{name}", world=row, light=FLAT, cam=camera((16.5, 1, -60), (16.5, 1, 0), 22), size=(1280, 720),
			gui=False))
	white = (1, 1, 1)
	limbs = [
		part(Size=v3(2, 2, 1), CFrame=cf(0, 1, 0), Color=c3(*white), Material=e("Material.Plastic")),
		limb(3, "Head", white, rig="R6"),
		limb(6, "Head", white, rig="R15"),
		limb(9, "Left Arm", white, rig="R6"),
		limb(12, "LeftUpperArm", white, rig="R15"),
		limb(15, "LowerTorso", white, rig="R15"),
		limb(18, "Head", white),
	]
	out.append(case("composited-limbs", world=limbs, light=FLAT, cam=camera((9, 1, -40), (9, 1, 0), 22), size=(1280, 720), gui=False))
	grain = [
		part(Size=v3(2, 2, 1), CFrame=cf(0, 1, 0), Material=e("Material.Plastic")),
		limb(3, "UpperTorso", (0.64, 0.64, 0.64), rig="R15"),
		limb(6, "Torso", (0.64, 0.64, 0.64), rig="R6"),
	]
	out.append(case("composited-grain", world=grain, light=lighting(ClockTime=7, GeographicLatitude=0), cam=camera((3, 1, -14), (3, 1, 0),
		30), size=(1280, 720), gui=False))
	return out

