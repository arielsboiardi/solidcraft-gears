#!/usr/bin/env python3
"""Benchmark: the finished spur gear from this build's `make-gear` (outline sketch, one extrude)
against the original construction of release 0.1.1 (tooth wedge on a hub, circular pattern of
the tooth feature).

    SOLIDCRAFT_CLI=/path/to/solidcraft-cli tests/bench.py [package-dir] [runs] [baseline-package-dir]

The baseline is an unpacked 0.1.1 package (a folder named solidcraft-gears); without it only this
build is timed. Both make the same gear (module 2, face width 10, no bore) in a fresh headless
solidcraft-cli process. For each tooth count and method it reports the median over `runs` (default 3) of:
  create  - the plugin.run step, as the CLI times it
  rebuild - the sum of the timeline features' own build times (what a parameter change costs)
and the volume, face count and slowest feature of the result. Prints a Markdown table and
writes the raw numbers next to it as JSON (bench-results.json in the current folder).
"""
import json, os, statistics, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLI = os.environ.get("SOLIDCRAFT_CLI", "solidcraft-cli")
PKG = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "dist", "solidcraft-gears"))
RUNS = int(sys.argv[2]) if len(sys.argv) > 2 else 3
BASE = os.path.abspath(sys.argv[3]) if len(sys.argv) > 3 else None
TMP = tempfile.mkdtemp(prefix="gears-bench-")
M, FW = 2, 10


def run(steps):
    script, out = os.path.join(TMP, "s.json"), os.path.join(TMP, "o.json")
    json.dump(steps, open(script, "w"))
    p = subprocess.run([CLI, "run", script, "--results", "--timings", "--quiet", "--json-out", out], capture_output=True, text=True)
    res = json.load(open(out)) if os.path.exists(out) else None
    if p.returncode != 0:
        return None, (res or {}).get("error") or p.stderr[-500:]
    return res, None


def approval(pkg):
    r = run([{"command": "plugin.inspect", "params": {"path": pkg}}])[0]["results"][0]
    return r.get("result", r)["approval"]


METHODS = {"outline + extrude (this build)": (PKG, approval(PKG), 200)}
if BASE:
    METHODS = {"wedge + pattern (0.1.1)": (BASE, approval(BASE), 80), **METHODS}


TAIL = [
    {"command": "inspect.measure", "params": {"summary": True}},
    {"command": "document.inspect", "params": {"bodies": False, "sketches": False, "measure": False}},
]


def once(method, z):
    pkg, appr, _ = METHODS[method]
    steps = [{"command": "plugin.run", "params": {"path": pkg, "approval": appr, "entry": "make-gear",
              "params": {"module": M, "teeth": z, "face_width": FW, "pressure_angle": 20}}}]
    res, err = run(steps + TAIL)
    if err:
        return {"error": str(err)[:300]}
    timings = res["timings"]
    results = [r.get("result", r) if isinstance(r, dict) else r for r in res["results"]]
    create = sum(t["ms"] for t in timings[: len(steps)])
    meas, doc = results[-2], results[-1]
    feats = [f for f in doc["timeline"] if not f.get("rolled_back")]
    slow = max(feats, key=lambda f: f["ms"])
    bodies = meas["bodies"]
    return {
        "create_ms": create,
        "rebuild_ms": sum(f["ms"] for f in feats),
        "slowest": f"{slow['name']} ({slow['type']}) {slow['ms']/1000:.2f} s",
        "features": len(feats),
        "volume_mm3": sum(b["volume_mm3"] for b in bodies),
        "bodies": len(bodies),
        "faces": bodies[0]["faces"] if bodies else 0,
    }


rows = []
for z in [20, 40, 60, 80, 128, 200]:
    for method, (_, _, cap) in METHODS.items():
        if z > cap:
            continue
        runs = [once(method, z) for _ in range(RUNS)]
        ok = [r for r in runs if "error" not in r]
        row = {"teeth": z, "method": method, "runs": runs}
        if ok:
            for k in ("create_ms", "rebuild_ms"):
                row[k] = statistics.median(r[k] for r in ok)
            row.update({k: ok[0][k] for k in ("volume_mm3", "bodies", "faces", "features", "slowest")})
        else:
            row["error"] = runs[0]["error"]
        rows.append(row)
        print(f"{z:>4} {method:<24} " + (f"create {row['create_ms']/1000:6.2f} s  rebuild {row['rebuild_ms']/1000:6.2f} s  vol {row['volume_mm3']:.2f}  {row['slowest']}" if ok else "FAILED " + row["error"]), file=sys.stderr, flush=True)

json.dump(rows, open("bench-results.json", "w"), indent=1)
print(f"| Teeth | Method | Create (s) | Rebuild (s) | Slowest feature | Volume (mm³) | Faces |")
print("|---|---|---|---|---|---|---|")
for r in rows:
    if "error" in r:
        print(f"| {r['teeth']} | {r['method']} | failed: {r['error'][:80]} | | | | |")
    else:
        print(f"| {r['teeth']} | {r['method']} | {r['create_ms']/1000:.2f} | {r['rebuild_ms']/1000:.2f} | {r['slowest']} | {r['volume_mm3']:,.2f} | {r['faces']} |")
