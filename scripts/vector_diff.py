"""Run the original xrCore vector header and the Rust engine LuaJIT adapter."""
import argparse
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from port_vectors import ROOT, HEADER, digest, read

FIELDS = ("distance_to distance_to_sqr distance_to_xz distance_to_xz_sqr dotproduct magnitude getH getP "
          "normalize.x normalize.y normalize.z safe.x safe.y safe.z cross.x cross.y cross.z hp.x hp.y hp.z").split()
CASES = [[2, -3, -4, 1, 0, 0], [0, -1, 0, 1, 2, 3], [1e-8, 1e-8, -1e-8, 1, 2, 3],
         [3, 0, 0, 0, 4, 0], [1, 5, 3, 1, -7, 3], [0]*6, [1, 2, 3, 0, 0, 0],
         [-2.25, 4, 8, 0.125, -7, 3.5], [1, 2, 3, 1e-21, 0, 0],
         [823.5, 0.25, -404, 823.501, .25, -404]]
TOL = dict(abs_tol=1e-6, rel_tol=1e-6)


def compare(cpp, rust, expected=()):
    # An exception must identify both observed values and the exact scenario.
    # Preserve the numerical delta even when the difference was reviewed.
    rows = []
    for case, left, right in zip(CASES, cpp.splitlines(), rust.splitlines(), strict=True):
        values = []
        for line in (left, right):
            numbers = list(map(float, line.split()))
            if not all(map(math.isfinite, numbers)):
                raise ValueError(f"nonfinite output: {line}")
            values.append(dict(zip(FIELDS, numbers, strict=True)))
        a, b = values
        delta = {k: b[k] - a[k] for k in FIELDS if not math.isclose(a[k], b[k], **TOL)}
        reasons = {e["field"]: e["reason"] for e in expected
                   if e["input"] == case and e["field"] in delta and e["reason"]
                   and e["cpp"] == a[e["field"]] and e["rust"] == b[e["field"]]}
        status = "unexplained" if delta.keys() - reasons.keys() else "expected" if delta else "match"
        rows.append(dict(input=case, cpp=a, rust=b, differences=delta, reasons=reasons, status=status))
    return rows


def run(reference, stock, out, report):
    extensions = read(reference / "src/xrCore/_std_extensions.h")
    sqrt = re.findall(r"^IC (?:float|double) _(?:sqrt|sin|cos)\(.*$", extensions, re.M)
    vector = read(reference / "src/xrCore/vector.h")
    sqrt += re.findall(r"^#define (?:PI|PI_DIV_2|PI_MUL_2|EPS_S) .*|^IC BOOL fis_zero\(float .*", vector, re.M)
    sqrt = list(dict.fromkeys(sqrt))
    if len(sqrt) != 11:
        raise ValueError("review vector math dependencies")
    report.update(header_sha256=digest(read(reference / HEADER)), math_source=sqrt)
    (out / "reference_sqrt.inc").write_text("\n".join(sqrt), encoding="utf8")
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    vs = subprocess.check_output([vswhere, "-latest", "-products", "*", "-requires",
                                  "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                                  "-property", "installationPath"], text=True).strip()
    vc = Path(vs) / "VC/Auxiliary/Build/vcvars64.bat"
    if not vc.is_file():
        raise FileNotFoundError(vc)
    env = dict(os.environ, XRAY_ANOMALY_ROOT=str(stock.resolve()), XR_VC=str(vc),
               XR_REF=str(reference.resolve() / "src"), XR_TOOL=str(ROOT / "scripts/vector_reference.cpp"))
    cmd = out / "compile.cmd"
    cmd.write_text('@echo off\ncall "%XR_VC%" >nul || exit /b 1\n'
                   'cl /nologo /EHsc /std:c++17 /fp:precise /I. /I"%XR_REF%" "%XR_TOOL%" /Fe:ref.exe\n',
                   encoding="ascii")
    inputs = "".join(" ".join(map(str, case)) + "\n" for case in CASES)
    for name, args, cwd in [
        ("build", ["cmd", "/d", "/c", "compile.cmd"], out),
        ("cpp", [out / "ref.exe"], out),
        ("rust", ["cargo", "run", "--quiet", "--locked", "--manifest-path", "crates/Cargo.toml",
                  "-p", "xray-script", "--example", "vector_trace"], ROOT)]:
        result = subprocess.run(args, cwd=cwd, env=env, input=inputs if name != "build" else "",
                                capture_output=True, text=True, errors="replace")
        report[name] = dict(stdout=result.stdout, stderr=result.stderr, code=result.returncode)
        result.check_returncode()
    report["cases"] = compare(report["cpp"]["stdout"], report["rust"]["stdout"],
                              report["expected_differences"])
    report["status"] = max((r["status"] for r in report["cases"]),
                           key=["match", "expected", "unexplained"].index)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("reference", "stock", "output"):
        parser.add_argument(key, type=Path)
    args = parser.parse_args()
    report = dict(status="incomparable", inputs=CASES, tolerance=TOL, expected_differences=[])
    try:
        with tempfile.TemporaryDirectory() as temp:
            run(args.reference, args.stock, Path(temp), report)
    except (OSError, subprocess.SubprocessError, ValueError, KeyError) as err:
        report["error"] = str(err)
    args.output.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf8")
    print(report["status"], report.get("error", ""), args.output)
    sys.exit({"match": 0, "expected": 3, "unexplained": 1, "incomparable": 2}[report["status"]])
