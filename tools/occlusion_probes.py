"""Runs the occlusion-culling probes (tools/occlusion-probes/*.luau) in a capture Studio: each case
after occ.luau (scene builders and Studio's Stats counters), its lines printed. The measurements behind
notes/occlusion.md; the case names are the notes'.

    R_OBJECT_CAPTURE_PLACE=r-object-capture-drawcalls r-object studio open --technology future
    python tools/occlusion_probes.py a4 b7     # Edit mode, through `r-object studio luau`

A case builds in Workspace.OccProbe, with the loaded map (Workspace.RObjectCapture) moved to
ServerStorage meanwhile, and reports what Studio draws (Stats.SceneDrawcallCount, SceneTriangleCount,
PrimitivesCount): which walls hide what behind them, and which parts never occlude.
"""

import argparse
import os
import pathlib
import subprocess
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
PROBES = HERE / "occlusion-probes"
R_OBJECT = HERE.parent / "target" / "release" / ("r-object.exe" if os.name == "nt" else "r-object")


def script(case):
	parts = [(PROBES / "occ.luau").read_text(encoding="utf-8")]
	parts.append((PROBES / f"{case}.luau").read_text(encoding="utf-8").replace("__CAMERA__", ""))
	return "\n".join(parts)


def main():
	parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
	parser.add_argument("cases", nargs="+", help="case names in tools/occlusion-probes (a4, b7, ...)")
	args = parser.parse_args()
	for case in args.cases:
		print(f"== {case}")
		with tempfile.NamedTemporaryFile("w", suffix=".luau", delete=False, encoding="utf-8") as file:
			file.write(script(case))
		try:
			subprocess.run([str(R_OBJECT), "studio", "luau", file.name], check=False)
		finally:
			os.unlink(file.name)


if __name__ == "__main__":
	main()
