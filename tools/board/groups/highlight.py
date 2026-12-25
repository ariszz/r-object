"""Highlight (DepthMode, FillColor and FillTransparency, OutlineColor and OutlineTransparency, on a part and on a
model, behind other parts), SelectionBox, SelectionSphere and the HandleAdornments."""

from kit import camera, case, cf, c3, e, floor, inst, part, ref, rng, r3, v3

TITLE = "Highlight and adornments"
ORDER = 21

VIEW = camera((5, 4, 7), (0, 1.5, 0), 50)


def target(id_="T", shape="Block"):
	return part(Shape=e(f"PartType.{shape}"), Size=v3(2, 2, 2), CFrame=cf(0, 1.5, 0, 0, 25, 0), Color=c3(0.6, 0.6, 0.6), id_=id_)


def wall():
	return part(Size=v3(5, 4, 0.3), CFrame=cf(1.5, 2, 2.5, 0, 25, 0), Color=c3(0.3, 0.5, 0.3))


def hl(**props):
	return inst("Highlight", {"Adornee": ref("T"), **props})


def adorn(cls, **props):
	return inst(cls, {"Adornee": ref("T"), **props})


def cases():
	out = []
	for mode in ("AlwaysOnTop", "Occluded"):
		out.append(case(f"highlight-{mode}", world=[floor(), target(), hl(DepthMode=e(f"HighlightDepthMode.{mode}"))], cam=VIEW))
		out.append(case(f"highlight-{mode}-behind-wall", world=[floor(), target(), wall(),
			hl(DepthMode=e(f"HighlightDepthMode.{mode}"))], cam=VIEW))
	for ft in (0, 0.5, 1):
		for ot in (0, 0.5, 1):
			out.append(case(f"highlight-fill{ft}-outline{ot}", world=[floor(), target(), hl(FillTransparency=ft,
				OutlineTransparency=ot, FillColor=c3(0.2, 0.4, 1), OutlineColor=c3(1, 1, 0))], cam=VIEW))
	for shape in ("Ball", "Cylinder", "Wedge"):
		out.append(case(f"highlight-{shape}", world=[floor(), target(shape=shape), hl()], cam=VIEW))
	out.append(case("highlight-model", world=[floor(), inst("Model", {}, [part(Size=v3(1, 1, 1), CFrame=cf(-1, 0.5, 0)),
		part(Size=v3(1, 2, 1), CFrame=cf(1, 1, 0), Color=c3(0.8, 0.3, 0.3))], id_="T"), hl()], cam=VIEW))
	out.append(case("highlight-parented", world=[floor(), part(Size=v3(2, 2, 2), CFrame=cf(0, 1.5, 0),
		children=[inst("Highlight", {"FillColor": c3(1, 0, 0)})])], cam=VIEW))
	out.append(case("highlight-disabled", world=[floor(), target(), hl(Enabled=False)], cam=VIEW))
	out.append(case("highlight-transparent-part", world=[floor(), part(Size=v3(2, 2, 2), CFrame=cf(0, 1.5, 0), Transparency=0.7,
		id_="T"), hl()], cam=VIEW))
	for lt in (0.01, 0.05, 0.2):
		out.append(case(f"selectionbox-{lt}", world=[floor(), target(), adorn("SelectionBox", LineThickness=lt,
			Color3=c3(0.1, 0.6, 1))], cam=VIEW))
	out.append(case("selectionbox-surface", world=[floor(), target(), adorn("SelectionBox", SurfaceColor3=c3(1, 0.3, 0),
		SurfaceTransparency=0.5)], cam=VIEW))
	out.append(case("selectionsphere", world=[floor(), target(), adorn("SelectionSphere", Color3=c3(0, 1, 0),
		SurfaceTransparency=0.6)], cam=VIEW))
	for cls, props in [("BoxHandleAdornment", {"Size": v3(3, 1, 1)}), ("SphereHandleAdornment", {"Radius": 1.5}),
			("CylinderHandleAdornment", {"Radius": 0.8, "Height": 3}), ("ConeHandleAdornment", {"Radius": 1, "Height": 2}),
			("LineHandleAdornment", {"Length": 4, "Thickness": 4})]:
		for top in (False, True):
			out.append(case(f"{cls}-ontop-{top}", world=[floor(), target(), wall(), adorn(cls, AlwaysOnTop=top,
				Color3=c3(1, 0.2, 0.6), Transparency=0.2, **props)], cam=VIEW))
		out.append(case(f"{cls}-offset-rotated", world=[floor(), target(), adorn(cls, CFrame=cf(0, 1.5, 0, 0, 45, 30),
			Color3=c3(0.2, 1, 0.6), **props)], cam=VIEW))
	# each adornment class's shape, colour and transparency, AlwaysOnTop beside and behind a wall, and a SelectionBox and a
	# SelectionSphere about other adornees (notes/render.md "Adornments")
	T = lambda **p: part(**{"Size": v3(2, 2, 2), "CFrame": cf(0, 1.5, 0), "Color": c3(0.6, 0.6, 0.6), **p}, id_="T")
	FRONT = camera((0, 1.5, 12), (0, 1.5, 0), 30)
	SIDE = camera((12, 1.5, 0), (0, 1.5, 0), 30)
	hwall = part(Size=v3(3, 4, 0.3), CFrame=cf(1.2, 2, 3), Color=c3(0.3, 0.5, 0.3))
	for top in (False, True):
		box = adorn("BoxHandleAdornment", Size=v3(3, 1, 1), AlwaysOnTop=top, Color3=c3(1, 0.2, 0.6))
		out.append(case(f"adorn-box-ontop-{top}", world=[floor(), T(), box], cam=VIEW))
		out.append(case(f"adorn-box-ontop-{top}-halfwall", world=[floor(), T(), hwall, box], cam=VIEW))
		out.append(case(f"adorn-box-ontop-{top}-z", world=[floor(), T(), box, adorn("SphereHandleAdornment", Radius=0.8,
			AlwaysOnTop=top, ZIndex=3, Color3=c3(0.2, 0.6, 1))], cam=VIEW))
	for i, (col, tr) in enumerate([((0.5, 0.5, 0.5), 0), ((0.2, 0.6, 1), 0), ((1, 0.2, 0.6), 0.5), ((0.9, 0.9, 0.1), 0.8)]):
		out.append(case(f"adorn-color-{i}", world=[floor(), T(Transparency=1), adorn("BoxHandleAdornment", Size=v3(6, 6, 0.2),
			Color3=c3(*col), Transparency=tr)], cam=FRONT))
	out.append(case("adorn-sphere-front", world=[floor(), T(Transparency=1), adorn("SphereHandleAdornment", Radius=2,
		Color3=c3(0.2, 0.6, 1))], cam=FRONT, size=(1280, 720)))
	out.append(case("adorn-cyl-front", world=[floor(), T(Transparency=1), adorn("CylinderHandleAdornment", Radius=1, Height=4,
		Color3=c3(0.2, 0.6, 1))], cam=FRONT, size=(1280, 720)))
	out.append(case("adorn-cyl-side", world=[floor(), T(Transparency=1), adorn("CylinderHandleAdornment", Radius=1, Height=4,
		Color3=c3(0.2, 0.6, 1))], cam=SIDE, size=(1280, 720)))
	out.append(case("adorn-cyl-angle", world=[floor(), T(Transparency=1), adorn("CylinderHandleAdornment", Radius=1.5, Height=2,
		InnerRadius=0.8, Angle=270, Color3=c3(0.2, 0.6, 1))], cam=VIEW, size=(1280, 720)))
	out.append(case("adorn-cone-side", world=[floor(), T(Size=v3(0.2, 0.2, 0.2), Color=c3(1, 0, 0)), adorn("ConeHandleAdornment",
		Radius=1, Height=2, Color3=c3(0.2, 0.6, 1), Transparency=0.5)], cam=SIDE, size=(1280, 720)))
	out.append(case("adorn-cone-front", world=[floor(), T(Transparency=1), adorn("ConeHandleAdornment", Radius=1, Height=2,
		Color3=c3(0.2, 0.6, 1))], cam=FRONT, size=(1280, 720)))
	for th in (1, 4, 12):
		out.append(case(f"adorn-line-{th}", world=[floor(), T(Size=v3(0.2, 0.2, 0.2), Color=c3(1, 0, 0)), adorn("LineHandleAdornment",
			Length=4, Thickness=th, Color3=c3(0.2, 0.6, 1))], cam=SIDE, size=(1280, 720)))
	out.append(case("adorn-line-4-far", world=[floor(), T(Size=v3(0.2, 0.2, 0.2), Color=c3(1, 0, 0)), adorn("LineHandleAdornment",
		Length=40, Thickness=4, Color3=c3(0.2, 0.6, 1))], cam=camera((30, 6, 10), (0, 1.5, -20), 50), size=(1280, 720)))
	out.append(case("adorn-selbox-front", world=[floor(), T(), adorn("SelectionBox", LineThickness=0.3, Color3=c3(0.1, 0.6, 1))],
		cam=FRONT, size=(1280, 720)))
	out.append(case("adorn-selbox-transparent", world=[floor(), T(), adorn("SelectionBox", LineThickness=0.1, Transparency=0.5,
		SurfaceTransparency=0.7, SurfaceColor3=c3(1, 0.3, 0), Color3=c3(0.1, 0.6, 1))], cam=VIEW))
	out.append(case("adorn-selbox-ball", world=[floor(), T(Shape=e("PartType.Ball")), adorn("SelectionBox", LineThickness=0.05,
		Color3=c3(0.1, 0.6, 1))], cam=VIEW))
	out.append(case("adorn-selbox-model", world=[floor(), inst("Model", {}, [part(Size=v3(1, 1, 1), CFrame=cf(-1, 0.5, 0)),
		part(Size=v3(1, 2, 1), CFrame=cf(1, 1, 0, 0, 30, 0))], id_="T"), adorn("SelectionBox", LineThickness=0.05,
		Color3=c3(0.1, 0.6, 1))], cam=VIEW))
	out.append(case("adorn-selsphere-alone", world=[floor(), T(Transparency=1), adorn("SelectionSphere", Color3=c3(0, 1, 0),
		SurfaceTransparency=0.6, SurfaceColor3=c3(1, 0.3, 0))], cam=FRONT, size=(1280, 720)))
	out.append(case("adorn-selsphere-opaque", world=[floor(), T(Transparency=1), adorn("SelectionSphere", Color3=c3(0, 1, 0),
		SurfaceTransparency=0, SurfaceColor3=c3(1, 0.3, 0))], cam=FRONT, size=(1280, 720)))
	out.append(case("adorn-selsphere-wide", world=[floor(), T(Size=v3(4, 1, 2), Transparency=1), adorn("SelectionSphere",
		Color3=c3(0, 1, 0), SurfaceTransparency=1)], cam=FRONT, size=(1280, 720)))
	for seed in range(24):
		r = rng("highlight", seed)
		world = [floor(), target(shape=r.choice(["Block", "Ball", "Cylinder"]))]
		if r.random() < 0.5:
			world.append(wall())
		world.append(hl(FillColor=c3(*r3(r, 0, 1)), OutlineColor=c3(*r3(r, 0, 1)), FillTransparency=round(r.random(), 2),
			OutlineTransparency=round(r.random(), 2), DepthMode=e("HighlightDepthMode." + r.choice(["AlwaysOnTop", "Occluded"]))))
		out.append(case(f"fuzz-{seed:02d}", world=world, cam=VIEW))
	return out
