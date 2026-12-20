"""Run with python -B -m unittest discover -s scripts -p test_port_vectors.py."""
from pathlib import Path
import tempfile
import unittest

from port_vectors import ROOT, SCRIPT, HEADER, EXPORT, generate, publish, read
from vector_diff import CASES, FIELDS, compare
from lua_dependencies import index


class PortTests(unittest.TestCase):
    def setUp(self):
        self.sources = [read(ROOT / HEADER), read(ROOT / EXPORT), read(SCRIPT / "src/vector.rs")]

    def test_roundtrip(self):
        outputs = generate(*self.sources)
        publish(SCRIPT / "native", outputs, True)
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            publish(folder, outputs, False)
            before = {p: p.stat().st_mtime_ns for p in folder.iterdir()}
            publish(folder, generate(*self.sources), False)
            self.assertEqual(before, {p: p.stat().st_mtime_ns for p in folder.iterdir()})
            path = folder / "vector_exports.inc"
            path.write_text(read(path) + "// manual\n")
            with self.assertRaisesRegex(ValueError, "manual"):
                publish(folder, outputs, False)
            self.assertTrue(read(path).endswith("// manual\n"))

    def test_drift(self):
        self.sources[0] += "\n// changed\n"
        with self.assertRaisesRegex(ValueError, "stale"):
            publish(SCRIPT / "native", generate(*self.sources), True)

    def test_ambiguity_and_missing_implementation(self):
        header, exports, rust = self.sources
        with self.assertRaisesRegex(ValueError, "manual review"):
            generate(header + "\nIC T magnitude(void) const", exports, rust)
        with self.assertRaisesRegex(ValueError, "binding"):
            generate(header, exports.replace("&Fvector::getH)", "&Fvector::getP)"), rust)
        with self.assertRaisesRegex(ValueError, "ABI"):
            generate(header, exports, rust.replace("xr_vec_pitch", "missing"))

    def test_map(self):
        manifest = dict(scripts=[dict(path="smart_terrain.script", method_call_symbols=["distance_to"],
                                     direct_call_symbols=[], namespace_call_symbols=[], declared_functions=[])])
        row = next(r for r in index(ROOT, manifest)["rows"] if r["symbol"] == "distance_to")
        self.assertEqual(row["domains"], ["terrain"])
        self.assertEqual(row["status"], "generated + Rust")
        self.assertTrue(any(r["file"] == EXPORT for r in row["cpp"]))

    def test_comparator_rejects_bad_traces(self):
        trace = (" ".join(["0"] * len(FIELDS)) + "\n") * len(CASES)
        self.assertEqual(compare(trace, trace.replace("0", "1", 1))[0]["status"], "unexplained")
        exception = [dict(input=CASES[0], field=FIELDS[0], cpp=0, rust=1, reason="test only")]
        known = compare(trace, trace.replace("0", "1", 1), exception)[0]
        self.assertEqual(known["status"], "expected")
        self.assertEqual(known["differences"], {FIELDS[0]: 1})
        self.assertEqual(compare(trace, trace.replace("0", "2", 1), exception)[0]["status"], "unexplained")
        for bad in ["", trace.replace("0", "nan", 1), trace[2:]]:
            with self.assertRaises(ValueError):
                compare(trace, bad)
