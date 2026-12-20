"""Compare the two fake_start captures from the shared Lua probe."""
import argparse
import json
import math
import shutil
import subprocess
import tempfile
from pathlib import Path
import re
from vector_diff import TOL

FIELDS = "id x y z level_vertex_id raw_identity position_copy invalid_missing".split()


def run_stock(game):
    """Use a clean stock layout and a private appdata tree for the C++ run."""
    game = game.resolve(strict=True)
    if not re.fullmatch(r"[a-zA-Z0-9._ -]+", game.name):
        raise ValueError("the stock VFS requires an ASCII directory name")
    fs = (game / "fsgame.ltx").read_bytes()
    if not re.search(rb"(?m)^\$arch_dir\$\s*=.*\$fs_root\$\s*\|\s*db\\\s*$", fs):
        raise ValueError("expected stock fsgame.ltx")
    with tempfile.TemporaryDirectory(prefix="xr-live-", dir=game.parent) as temp:
        session = Path(temp)
        for folder in ("bin", "appdata/logs", "appdata/savedgames", "gamedata/scripts"):
            (session / folder).mkdir(parents=True)
        for f in (game / "bin").iterdir():
            if f.is_file() and (f.suffix.lower() != ".exe" or f.name == "AnomalyDX9.exe"):
                shutil.copyfile(f, session / "bin" / f.name)
        (session / "fsgame.ltx").write_bytes(fs.replace(b"db\\", b"..\\" + game.name.encode() + b"\\db\\"))
        (session / "appdata/user.ltx").write_text(
            "renderer renderer_r2\nrs_fullscreen off\nvid_mode 800x600\nsnd_volume_eff 0\nsnd_volume_music 0\n",
            encoding="ascii")
        shutil.copyfile(Path(__file__).with_name("live_object_probe.lua"),
                        session / "gamedata/scripts/zz_live_probe.script")
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        subprocess.run([session / "bin/AnomalyDX9.exe", "-nointro", "-nosound", "-no_staging",
                        "-start", "server(all/single/alife/new)", "client(localhost)"],
                       cwd=session, startupinfo=startup, timeout=180, check=True)
        logs = list((session / "appdata/logs").glob("*.log"))
        if len(logs) != 1:
            raise ValueError("missing or ambiguous stock client log")
        return capture(logs[0])


def capture(path):
    raw = path.read_bytes()
    text = raw.decode("utf-16" if raw.startswith(b"\xff\xfe") else "utf-8", errors="replace")
    matches = re.findall(r"(?m)^XR_LIVE ([^\r\n]+)", text)
    if len(matches) != 2:
        raise ValueError(f"{path.name}: expected two records, got {len(matches)}")
    rows = []
    for line in matches:
        row = dict(zip(FIELDS, map(float, line.split()), strict=True))
        if not all(map(math.isfinite, row.values())):
            raise ValueError("nonfinite coordinate or ID")
        rows.append(row)
    return rows


def compare(cpp, rust):
    cases = []
    for label, a, b in zip(("spawn", "move"), cpp, rust, strict=True):
        differences = {}
        for field in FIELDS:
            if field in ("x", "y", "z"):
                same = math.isclose(a[field], b[field], **TOL)
            else:
                same = a[field] == b[field]
            if not same:
                known = field == "raw_identity" and a[field] == 0 and b[field] == 1
                differences[field] = dict(delta=b[field] - a[field],
                                          status="expected" if known else "unexplained")
        cases.append(dict(step=label, cpp=a, rust=b, differences=differences))
    return cases


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cpp", "rust", "output"):
        parser.add_argument(key, type=Path)
    args = parser.parse_args()
    report = dict(level="fake_start", id=0, move=[0.1, 0.2, 0.1], tolerance=TOL,
                  status="incomparable")
    try:
        rust = capture(args.rust)
        cpp = run_stock(args.cpp) if args.cpp.is_dir() else capture(args.cpp)
        cases = compare(cpp, rust)
        report["cases"] = cases
        report["status"] = max(["match"] + [d["status"] for c in cases
                                            for d in c["differences"].values()],
                               key=["match", "expected", "unexplained"].index)
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        report["error"] = str(exc)
    args.output.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf8")
    print(report["status"], args.output)
    raise SystemExit({"match": 0, "expected": 3, "unexplained": 1, "incomparable": 2}[report["status"]])
