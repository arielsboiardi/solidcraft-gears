#!/usr/bin/env python3
"""End to end test of the `gear-outline` entry: runs the built plugin through solidcraft-cli.

    SOLIDCRAFT_CLI=/path/to/solidcraft-cli tests/outline_test.py [package-dir]

Each case draws an outline, extrudes it by hand (as a user would) and measures the gear; then it
runs the entry again with the same name and a different tooth count, and checks that the very
same extrude feature now gives the new gear, that nothing else was added to the timeline, and
that the user parameters followed.
"""
import json, math, os, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLI = os.environ.get("SOLIDCRAFT_CLI", "solidcraft-cli")
PKG = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "dist", "solidcraft-gears"))
TMP = tempfile.mkdtemp(prefix="gears-outline-test-")
FW = 7.5


def run(steps, save=None, inp=None):
    script = os.path.join(TMP, "s.json")
    out = os.path.join(TMP, "o.json")
    json.dump(steps, open(script, "w"))
    cmd = [CLI, "run", script, "--results", "--quiet", "--json-out", out]
    if inp:
        cmd += ["--in", inp]
    if save:
        cmd += ["--save", save]
    t = time.time()
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        sys.exit("cli failed: " + p.stderr[-2000:] + p.stdout[-500:] + open(out).read()[-1500:] if os.path.exists(out) else "")
    return [r.get("result", r) if isinstance(r, dict) else r for r in json.load(open(out))], time.time() - t


APPROVAL = run([{"command": "plugin.inspect", "params": {"path": PKG}}])[0][0]["approval"]


def outline(params):
    return {"command": "plugin.run", "params": {"path": PKG, "approval": APPROVAL, "entry": "gear-outline", "params": params}}


def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + (" " + detail if detail else ""))
    if not ok:
        check.failed = True


check.failed = False


def measure_gear(label, p, res_measure, faces):
    m, z = p.get("module", 2), p["teeth"]
    x = p.get("profile_shift", 0)
    ra, rf = m * (z + 2 + 2 * x) / 2, m * (z - 2.5 + 2 * x) / 2
    bodies = res_measure["bodies"]
    check(f"{label}: one closed solid", len(bodies) == 1 and bodies[0]["closed"])
    radii = [f["cylinder"]["radius"] for f in faces if f.get("cylinder")]
    tips = [r for r in radii if abs(r - ra) < 1e-6]
    roots = [r for r in radii if abs(r - rf) < 1e-6]
    check(f"{label}: tooth count (tip faces) = {z}", len(tips) == z, f"got {len(tips)}")
    check(f"{label}: root faces = {z}", len(roots) == z, f"got {len(roots)}")
    bb = bodies[0]["bbox"]
    check(f"{label}: outer diameter {2*ra:g}", abs(2 * max(radii) - 2 * ra) < 1e-6, f"{2*max(radii):.6f}")
    check(f"{label}: face width", abs(bb["max"][2] - bb["min"][2] - FW) < 1e-6)


def pitch_check(label, p, design):
    """The teeth fill (pi/2 + 2 x tan a) / pi of a thin ring on the pitch circle."""
    m, z = p.get("module", 2), p["teeth"]
    x = p.get("profile_shift", 0)
    a = math.radians(p.get("pressure_angle", 20))
    rp, w = m * z / 2, 0.02
    steps = [
        {"command": "solid.cylinder", "params": {"radius": rp + w, "height": FW, "operation": "new", "body_name": "Ring"}},
        {"command": "solid.cylinder", "params": {"radius": rp - w, "height": FW, "operation": "cut", "targets": ["Ring"]}},
        {"command": "solid.combine", "params": {"target": "Ring", "tools": ["Body1"], "operation": "intersect", "keep_tools": True}},
        {"command": "inspect.measure", "params": {}},
    ]
    res, _ = run(steps, inp=design)
    ring = sum(b["volume_mm3"] for b in res[-1]["bodies"] if b["name"].startswith("Ring"))
    frac = ring / (math.pi * ((rp + w) ** 2 - (rp - w) ** 2) * FW)
    expect = (math.pi / 2 + 2 * x * math.tan(a)) / math.pi
    check(f"{label}: tooth fills {expect:.4f} of the pitch ring", abs(frac - expect) < 0.002, f"got {frac:.4f}")


def inspect_steps(name):
    return [
        {"command": "inspect.measure", "params": {}},
        {"command": "model.faces", "params": {"body": "Body1"}},
        {"command": "sketch.inspect", "params": {"sketch": f"{name} outline"}},
        {"command": "parameters.list", "params": {"filter": "user"}},
        {"command": "document.inspect", "params": {"bodies": False, "sketches": False}},
    ]


def case(label, first, second):
    name = first.get("name", "gear")
    design = os.path.join(TMP, label.replace(" ", "_") + ".sc")
    # the user extrudes the outline; the distance comes from a parameter of their own
    steps = [outline(first),
             {"command": "solid.extrude", "params": {"distance": FW, "name": "Gear body", "sketch": f"{name} outline"}}]
    res, secs = run(steps + inspect_steps(name), save=design)
    reply = res[0]
    check(f"{label}: first run creates the sketch", reply.get("regenerated") is False, json.dumps(reply)[:200])
    faces = res[3]["faces"] if isinstance(res[3], dict) else res[3]
    measure_gear(label, first, res[2], faces)
    sk = res[4]
    check(f"{label}: one profile region", len(sk["profiles"]) == 1, f"{len(sk['profiles'])} profiles")
    params = {q["name"]: q["value"] for q in res[5]["parameters"]}
    check(f"{label}: parameter {name}_tip_d", abs(params.get(f"{name}_tip_d", 0) - first.get("module", 2) * (first["teeth"] + 2 + 2 * first.get("profile_shift", 0))) < 1e-9, str(params))
    timeline = [f["name"] for f in res[6]["timeline"]]
    print(f"     first run {secs:.1f} s, patterns {reply['patterns']}, flank arcs {reply['flank_arcs']}, flank error {reply['flank_error_mm']*1000:.2f} um")
    pitch_check(label, first, design)

    # run again with the same name: the sketch is redrawn in place and the extrude follows
    second = {**first, **second}
    res2, secs2 = run([outline(second)] + inspect_steps(name), inp=design, save=design + ".2.sc")
    check(f"{label}: second run redraws in place", res2[0].get("regenerated") is True)
    timeline2 = [f["name"] for f in res2[5]["timeline"]]
    check(f"{label}: timeline unchanged by the redraw", timeline2 == timeline, f"{timeline} -> {timeline2}")
    faces2 = res2[2]["faces"] if isinstance(res2[2], dict) else res2[2]
    measure_gear(label + " redrawn", second, res2[1], faces2)
    params2 = {q["name"]: q["value"] for q in res2[4]["parameters"]}
    check(f"{label} redrawn: parameter {name}_teeth = {second['teeth']}", params2.get(f"{name}_teeth") == second["teeth"], str(params2.get(f"{name}_teeth")))
    sk2 = res2[3]
    drawn = [c for c in sk2["curves"] if not c["construction"]]
    constr = [c for c in sk2["curves"] if c["construction"]]
    per = 2 + 2 * res2[0]["flank_arcs"] + 2 + (2 if any(c["type"] == "line" for c in drawn) else 0)
    check(f"{label} redrawn: only the new outline in the sketch", len(drawn) == per * second["teeth"] and len(constr) == 1,
          f"{len(drawn)} curves, {len(constr)} construction; expected {per * second['teeth']} and 1")
    check(f"{label} redrawn: one profile", len(sk2["profiles"]) == 1, f"{len(sk2['profiles'])}")
    print(f"     redraw {secs2:.1f} s, patterns {res2[0]['patterns']}")
    pitch_check(label + " redrawn", second, design + ".2.sc")


def herringbone(label, first, second, beta_deg=20):
    """The handover's herringbone on the outline: two sweeps with opposite twist, from the
    middle plane up and down, joined. The twist follows the helix angle and gear_pitch_d, so
    a redraw with another tooth count must rebuild the whole chain into one closed gear."""
    design = os.path.join(TMP, "herringbone.sc")
    h = FW / 2
    twist = f"{h} mm * tan(beta) / (gear_pitch_d / 2) * 1 rad"
    steps = [
        outline(first),
        {"command": "parameters.add", "params": {"name": "beta", "expression": f"{beta_deg} deg"}},
        {"command": "parameters.add", "params": {"name": "hand", "expression": "1", "unit": ""}},
        {"command": "parameters.add", "params": {"name": "twist", "expression": twist}},
        {"command": "sketch.create", "params": {"name": "Path up", "plane": "YZ"}},
        {"command": "sketch.line", "params": {"points": [[0, 0], [0, h]]}},
        {"command": "sketch.finish", "params": {}},
        {"command": "sketch.create", "params": {"name": "Path down", "plane": "YZ"}},
        {"command": "sketch.line", "params": {"points": [[0, 0], [0, -h]]}},
        {"command": "sketch.finish", "params": {}},
        {"command": "solid.sweep", "params": {"name": "Upper half", "sketch": "gear outline", "path_sketch": "Path up", "path": ["l1"], "twist": "hand * twist", "operation": "new_body", "body_name": "Gear"}},
        {"command": "solid.sweep", "params": {"name": "Lower half", "sketch": "gear outline", "path_sketch": "Path down", "path": ["l1"], "twist": "-hand * twist", "operation": "new_body", "body_name": "Lower"}},
        {"command": "solid.combine", "params": {"name": "Join halves", "operation": "join", "target": "Gear", "tools": ["Lower"]}},
        {"command": "inspect.measure", "params": {}},
        {"command": "sketch.inspect", "params": {"sketch": "gear outline"}},
    ]
    for run_no, (p, inp, out) in enumerate([(first, None, design), ({**first, **second}, design, design + ".2.sc")]):
        redo = [outline(p), {"command": "timeline.rollback", "params": {"position": None}}, steps[-2], steps[-1]]
        res, secs = run(steps if inp is None else redo, inp=inp, save=out)
        meas, sk = res[-2], res[-1]
        if run_no == 1:
            # 80 -> 128 teeth: the join took ~11 s at 80, so the plugin must leave the rebuild to the user
            check(f"{label} redrawn: rebuild left to the user", res[0].get("rebuild_deferred") is True, res[0].get("note", ""))
        area = sk["profiles"][0]["area_mm2"]
        bodies = meas["bodies"]
        ok = len(bodies) == 1 and bodies[0]["closed"]
        tag = f"{label} {'first run' if run_no == 0 else 'redrawn'} ({p['teeth']} teeth)"
        check(f"{tag}: one closed herringbone", ok, f"{len(bodies)} bodies")
        if ok:
            # a twisted sweep keeps the section: volume = outline area x face width
            vol = bodies[0]["volume_mm3"]
            check(f"{tag}: volume = outline area x face width", abs(vol / (area * FW) - 1) < 1e-4, f"{vol:.2f} vs {area*FW:.2f}")
            bb = bodies[0]["bbox"]
            check(f"{tag}: spans z -{h} to {h}", abs(bb["min"][2] + h) < 1e-6 and abs(bb["max"][2] - h) < 1e-6)
        print(f"     {tag}: {secs:.1f} s")


herringbone("herringbone m2", dict(module=2, teeth=80), dict(teeth=128))
case("z40 m2", dict(module=2, teeth=40), dict(teeth=60))
case("z20 m1.5 named", dict(module=1.5, teeth=20, name="pinion"), dict(teeth=24, module=1.25))
case("z17 m3 shift0.3", dict(module=3, teeth=17, profile_shift=0.3), dict(profile_shift=0.0))
case("z80 m2", dict(module=2, teeth=80), dict(teeth=128))
case("z128 m2 a25", dict(module=2, teeth=128, pressure_angle=25), dict(teeth=200))

import shutil
shutil.rmtree(TMP)
sys.exit(1 if check.failed else 0)
