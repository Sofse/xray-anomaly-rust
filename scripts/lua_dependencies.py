"""Cross-reference the installed VFS manifest with C++ and port declarations."""
from collections import defaultdict
from pathlib import Path
import argparse
import json
import re
from port_vectors import ALIASES, SCRIPT, ROOT, clean, read

# Impact (1..3), implementation effort (1..3), prerequisite services.
FAMILIES = {
    "geometry": (3, 1, "vector", "distance_to distance_to_sqr distance_to_xz distance_to_xz_sqr normalize normalize_safe magnitude dotproduct crossproduct getH getP setHP mad"),
    "world": (3, 3, "live object + level graph", "position direction level_vertex_id game_vertex_id vertex_position object_by_id"),
    "relations": (3, 2, "faction registry + personal goodwill", "relation community_goodwill set_relation character_community"),
    "inventory": (3, 3, "owner + item lifecycle", "iterate_inventory transfer_item transfer_money money active_item"),
    "progression": (3, 2, "actor info + saved tasks", "give_info_portion disable_info_portion has_info give_task task_callback"),
    "population": (3, 3, "ALife registry + terrain jobs", "create release object create_member add_squad remove_squad assign_task"),
}
DOMAINS = dict(missions="task|dialog|condition", economy="trad|barter|money|bribe",
               relations="faction|relation|warfare", squads="squad|companion",
               population="respawn|spawn|sim_board", terrain="smart_terrain|gulag|job",
               world="storm|surge|news|effect|event|environment")


def declarations(path, base):
    text = clean(read(path))
    for m in re.finditer(r'\bdef\s*\(\s*"(\w+)"\s*,\s*([^\n]{1,180})', text):
        yield m[1], dict(file=path.relative_to(base).as_posix(), line=text.count("\n", 0, m.start())+1,
                         declaration=m[2].strip().encode("utf8", "replace").decode())


def index(reference, manifest):
    cpp, port = defaultdict(list), defaultdict(list)
    for folder in ("xrGame", "xrServerEntities", "xrEngine"):
        for path in sorted((reference / "src" / folder).rglob("*script*.cpp")):
            for name, row in declarations(path, reference):
                cpp[name].append(row)
    for path in [SCRIPT / "native/lua_compat.cpp", SCRIPT / "native/vector_exports.inc"]:
        for name, row in declarations(path, ROOT):
            port[name].append(row)
    for path in [SCRIPT / "native/lua_bridge.c", SCRIPT / "native/lua_compat.cpp"]:
        for line, text in enumerate(clean(read(path)).splitlines(), 1):
            m = re.search(r'(?:lua_setglobal|set_binding)\([^;]*,\s*"(\w+)"\)', text)
            if m:
                port[m[1]].append(dict(file=path.relative_to(ROOT).as_posix(), line=line,
                                       declaration=text.strip()))
    for path in sorted((SCRIPT / "src").glob("*.lua")):
        for line, text in enumerate(read(path).splitlines(), 1):
            m = re.search(r'^\s*function\s+([\w.]+)[:.](\w+)\(', text)
            if m:
                port[m[2]].append(dict(file=path.relative_to(ROOT).as_posix(), line=line,
                                       declaration=text.strip()))
    calls, declared = defaultdict(set), defaultdict(set)
    for s in manifest["scripts"]:
        for kind in ("method", "direct", "namespace"):
            for name in s[kind+"_call_symbols"]:
                calls[name].add((s["path"], kind))
        for name in s["declared_functions"]:
            declared[name].add(s["path"])
    local = defaultdict(set)
    for file in sorted((ROOT / "gamedata/scripts").glob("*.script")):
        # Keep repository overlays separate from the tokenized installed manifest.
        for name in re.findall(r'[:.](\w+)\s*\(', re.sub(r"--[^\n]*", "", read(file))):
            local[name].add(file.name)
    rust = read(SCRIPT / "src/vector.rs")
    rows = []
    for name in sorted(calls.keys() | local.keys()):
        family, impact, effort, service = next(((f,i,e,s) for f,(i,e,s,n) in FAMILIES.items()
                                               if name in n.split()), ("review",1,3,"unresolved"))
        if name not in cpp and family == "review" and name not in port:
            continue
        scripts = sorted({s for s,_ in calls[name]})
        domains = [d for d,pattern in DOMAINS.items() if any(re.search(pattern,s) for s in scripts)]
        native = "xr_vec_" + ("normalize_safe" if name == "normalize" else ALIASES.get(name,name))
        implementation = family == "geometry" and f"fn {native}(" in rust
        wired = any(r["file"].endswith("vector_exports.inc") for r in port[name])
        status = ("generated + Rust" if wired and implementation else
                  "review unwired Rust" if implementation else
                  "binding candidate" if port[name] else "no binding found in scan")
        rows.append(dict(symbol=name, family=family, impact=impact, effort=effort, requires=service,
                         callers=len(scripts), domains=domains, installed=sorted(calls[name]),
                         overlay=sorted(local[name]), lua_definitions=sorted(declared[name]),
                         cpp=cpp[name], port=port[name], rust=native if implementation else None,
                         status=status, score=impact*len(scripts)*(1+len(domains))/effort))
    return dict(script_count=len(manifest["scripts"]),
                scope="Lexical candidates only. Receiver types and dynamic registration unresolved.",
                rows=sorted(rows,key=lambda r:(-r["score"],r["symbol"])))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("reference", "manifest", "report"):
        p.add_argument(key, type=Path)
    args = p.parse_args()
    data = index(args.reference, json.loads(read(args.manifest)))
    args.report.write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")
    print(data["script_count"], "scripts,", len(data["rows"]), "candidate APIs")
