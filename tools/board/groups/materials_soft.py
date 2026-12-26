"""Materials under LightingStyle Soft: the block of the Materials group with the 2022 textures and with the pre-2022 ones; and three 2022-only
materials with the pre-2022 set on, under the board's own light."""

import sys
from pathlib import Path

from kit import case, e, lighting

sys.path.append(str(Path(__file__).resolve().parent))  # (the two groups whose scenes these repeat under another light)
import materials
import materials_legacy

TITLE = "Materials (Soft lighting)"
ORDER = 3.5

SOFT = {"LightingStyle": e("LightingStyle.Soft"), "Technology": e("Technology.ShadowMap")}
NEW = ["Marble", "Basalt", "Slate", "CrackedLava", "Concrete", "Limestone", "Granite", "Pavement", "Pebble", "Cobblestone", "Rock",
	"Sandstone", "Wood", "DiamondPlate", "Foil", "Grass", "LeafyGrass", "Sand", "Snow", "Ground", "Asphalt", "Ice", "Glacier"]
OLD = ["WoodPlanks", "Slate", "Concrete", "Granite", "Cobblestone", "CorrodedMetal", "Foil", "Sand", "Fabric"]
NO_OLD_LOOK = ["Basalt", "CrackedLava", "Glacier"]


def cases():
	new, old = ({c["name"]: c["context"] for c in m.cases()} for m in (materials, materials_legacy))
	block = lambda mat: [materials.floor(), materials.block(mat)]
	out = [case(f"{mat}-soft", world=block(mat), cam=materials.CLOSE, light=lighting(**SOFT)) for mat in NEW]
	out += [case(f"{mat}-soft-old-set", services=materials_legacy.OFF, world=old[mat]["world"], cam=materials_legacy.CLOSE, light=lighting(**SOFT)) for mat in OLD]
	out += [case(f"{mat}-soft-old-set", services=materials_legacy.OFF, world=block(mat), cam=materials.CLOSE, light=lighting(**SOFT)) for mat in NO_OLD_LOOK]
	out += [case(f"{mat}-old-set", services=materials_legacy.OFF, world=block(mat), cam=materials.CLOSE) for mat in NO_OLD_LOOK]
	return out
