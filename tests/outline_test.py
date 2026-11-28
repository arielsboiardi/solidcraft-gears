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


def mod(p):
    """The module, also when the gear is sized by its pitch diameter."""
    if p.get("size_by") == "pitch_diameter":
        return p["pitch_diameter"] / p["teeth"]
    return p.get("module", 2)


def measure_gear(label, p, res_measure, faces):
    m, z = mod(p), p["teeth"]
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
    m, z = mod(p), p["teeth"]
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
        {"command": "parameters.list", "params": {"filter": "all"}},
        {"command": "document.inspect", "params": {"bodies": False, "sketches": False}},
    ]


def sketch_params(label, name, p, params):
    """The gear's values as sketch parameters: module, tooth angle, pressure angle, and the
    pitch, base, tip and root radii."""
    m, z, x = mod(p), p["teeth"], p.get("profile_shift", 0)
    pa = p.get("pressure_angle", 20)
    want = {"module": m, "tooth_angle": 360 / z, "pressure_angle": pa, "pitch_r": m * z / 2,
            "base_r": m * z * math.cos(math.radians(pa)) / 2,
            "tip_r": m * (z + 2 + 2 * x) / 2, "root_r": m * (z - 2.5 + 2 * x) / 2}
    bad = {k: (params.get(f"{name}_{k}"), v) for k, v in want.items() if abs(params.get(f"{name}_{k}", -1) - v) > 1e-9}
    check(f"{label}: sketch parameters {', '.join(want)}", not bad, str(bad))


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
    check(f"{label}: sketch parameter {name}_pitch_r", abs(params.get(f"{name}_pitch_r", 0) - mod(first) * first["teeth"] / 2) < 1e-9, str(params))
    check(f"{label}: sketch fully constrained", sk["dof"] == 0, f"dof {sk['dof']}")
    check(f"{label}: no user parameters", not any(q["source"] == "user" for q in res[5]["parameters"]), str([q["name"] for q in res[5]["parameters"] if q["source"] == "user"]))
    sketch_params(label, name, first, params)
    ref = [k["value"] for k in sk["constraints"] if k.get("type") == "radius" and not k.get("param")]
    check(f"{label}: reference radius on the root fillet", len(ref) == 1 and abs(ref[0] - reply["root_fillet_radius"]) < 1e-9, f"{ref} vs {reply['root_fillet_radius']}")
    timeline = [f["name"] for f in res[6]["timeline"]]
    if first.get("root_fillet_radius"):
        fr = first["root_fillet_radius"]
        fillets = [c for c in sk["curves"] if c["type"] == "arc" and abs(c["radius"] - fr) < 1e-9]
        check(f"{label}: two root fillets of {fr} mm per tooth", len(fillets) == 2 * first["teeth"] and reply["root_fillet_radius"] == fr, f"{len(fillets)}")
    print(f"     first run {secs:.1f} s, flank arcs {reply['flank_arcs']}, flank error {reply['flank_error_mm']*1000:.2f} um")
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
    check(f"{label} redrawn: {name}_pitch_r = {mod(second) * second['teeth'] / 2:g}", abs(params2.get(f"{name}_pitch_r", 0) - mod(second) * second["teeth"] / 2) < 1e-9, str(params2.get(f"{name}_pitch_r")))
    sketch_params(label + " redrawn", name, second, params2)
    check(f"{label} redrawn: sketch fully constrained", res2[3]["dof"] == 0, f"dof {res2[3]['dof']}")
    sk2 = res2[3]
    drawn = [c for c in sk2["curves"] if not c["construction"]]
    constr = [c for c in sk2["curves"] if c["construction"]]
    per = 2 + 2 * res2[0]["flank_arcs"] + 2 + (2 if any(c["type"] == "line" for c in drawn) else 0)
    check(f"{label} redrawn: only the new outline in the sketch", len(drawn) == per * second["teeth"] and len(constr) == 8,
          f"{len(drawn)} curves, {len(constr)} construction; expected {per * second['teeth']} and 8 (4 circles, 4 lines)")
    check(f"{label} redrawn: one profile", len(sk2["profiles"]) == 1, f"{len(sk2['profiles'])}")
    print(f"     redraw {secs2:.1f} s")
    pitch_check(label + " redrawn", second, design + ".2.sc")


def herringbone(label, first, second, beta_deg=20):
    """The handover's herringbone on the outline: two sweeps with opposite twist, from the
    middle plane up and down, joined. The twist follows the helix angle and gear_pitch_r, so
    a redraw with another tooth count must rebuild the whole chain into one closed gear."""
    design = os.path.join(TMP, "herringbone.sc")
    h = FW / 2
    twist = f"{h} mm * tan(beta) / gear_pitch_r * 1 rad"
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


def inset(label, z=40, m=2, d=0.1):
    """An inset outline: the true outline is construction, the profile is its offset inwards
    by a dimension that follows gear_inset, so every tip and root circle sits d further in.
    Changing gear_inset moves it; a redraw keeps it in place with the new value; inset 0
    leaves no construction outline behind."""
    design = os.path.join(TMP, "inset.sc")
    ra, rf = m * (z + 2) / 2, m * (z - 2.5) / 2

    def radii(res_faces):
        faces = res_faces["faces"] if isinstance(res_faces, dict) else res_faces
        return [f["cylinder"]["radius"] for f in faces if f.get("cylinder")]

    def count(rs, r):
        return sum(1 for x in rs if abs(x - r) < 1e-6)

    steps = [outline(dict(module=m, teeth=z, inset=d)),
             {"command": "solid.extrude", "params": {"distance": FW, "name": "Gear body", "sketch": "gear outline"}},
             {"command": "model.faces", "params": {"body": "Body1"}},
             {"command": "sketch.inspect", "params": {"sketch": "gear outline"}},
             {"command": "parameters.change", "params": {"changes": {"gear_inset": f"{2*d} mm"}}},
             {"command": "model.faces", "params": {"body": "Body1"}},
             {"command": "inspect.measure", "params": {}}]
    res, secs = run(steps, save=design)
    rs = radii(res[2])
    check(f"{label}: {z} tips at {ra - d}", count(rs, ra - d) == z and count(rs, ra) == 0, f"{count(rs, ra - d)} at ra-d, {count(rs, ra)} at ra")
    check(f"{label}: {z} roots at {rf - d}", count(rs, rf - d) == z, f"{count(rs, rf - d)}")
    sk = res[3]
    constr = [c for c in sk["curves"] if c["construction"]]
    drawn = [c for c in sk["curves"] if not c["construction"]]
    check(f"{label}: true outline kept as construction", len(constr) == len(drawn) + 8, f"{len(constr)} construction, {len(drawn)} drawn")
    check(f"{label}: one profile", len(sk["profiles"]) == 1)
    rs2 = radii(res[5])
    check(f"{label}: gear_inset {2*d} moves the tips to {ra - 2*d}", count(rs2, ra - 2 * d) == z, f"{count(rs2, ra - 2*d)}")
    check(f"{label}: still one closed solid", len(res[6]["bodies"]) == 1 and res[6]["bodies"][0]["closed"])
    print(f"     inset: {secs:.1f} s")
    # redraw with another inset and tooth count: the plugin's value wins again
    z2, d2 = z + 10, d / 2
    ra2 = m * (z2 + 2) / 2
    res, _ = run([outline(dict(module=m, teeth=z2, inset=d2)), {"command": "model.faces", "params": {"body": "Body1"}},
                  {"command": "parameters.list", "params": {"filter": "all"}}], inp=design, save=design + ".2.sc")
    rs = radii(res[1])
    params = {q["name"]: q["value"] for q in res[2]["parameters"]}
    check(f"{label} redrawn: {z2} tips at {ra2 - d2}", count(rs, ra2 - d2) == z2, f"{count(rs, ra2 - d2)}")
    check(f"{label} redrawn: gear_inset = {d2}", abs(params.get("gear_inset", -1) - d2) < 1e-12, str(params.get("gear_inset")))
    # and with no inset, the outline is drawn as before
    res, _ = run([outline(dict(module=m, teeth=z2)), {"command": "model.faces", "params": {"body": "Body1"}},
                  {"command": "sketch.inspect", "params": {"sketch": "gear outline"}}], inp=design + ".2.sc")
    rs = radii(res[1])
    constr = [c for c in res[2]["curves"] if c["construction"]]
    check(f"{label} inset 0: tips back at {ra2}, only the gear's construction left", count(rs, ra2) == z2 and len(constr) == 8, f"{count(rs, ra2)}, {len(constr)}")


def make_gear_options(label):
    """make-gear sized by pitch diameter, with a root fillet and an inset; then the same gear
    changed in place by running again with its name."""
    entry = lambda q: {"command": "plugin.run", "params": {"path": PKG, "approval": APPROVAL, "entry": "make-gear", "params": q}}
    design = os.path.join(TMP, "make.sc")
    q = dict(name="spur", size_by="pitch_diameter", pitch_diameter=60, teeth=24, face_width=FW, bore_diameter=8, root_fillet_radius=0.6, inset=0.15)
    tl = {"command": "document.inspect", "params": {"bodies": False, "sketches": False, "measure": False, "timeline": "summary"}}
    res, _ = run([entry(q), {"command": "model.faces", "params": {"body": "spur"}}, {"command": "inspect.measure", "params": {}}, tl], save=design)
    m = 60 / 24
    ra = m * (24 + 2) / 2
    faces = res[1]["faces"] if isinstance(res[1], dict) else res[1]
    rs = [f["cylinder"]["radius"] for f in faces if f.get("cylinder")]
    check(f"{label}: module {m} from the pitch diameter", abs(res[0]["module"] - m) < 1e-12, str(res[0]["module"]))
    check(f"{label}: 24 tips at {ra - 0.15}", sum(1 for r in rs if abs(r - (ra - 0.15)) < 1e-6) == 24)
    check(f"{label}: root fillets 0.6 + 0.15 inset", sum(1 for r in rs if abs(r - 0.75) < 1e-6) == 48)
    check(f"{label}: bore 8", any(abs(r - 4) < 1e-6 for r in rs))
    check(f"{label}: one closed solid", len(res[2]["bodies"]) == 1 and res[2]["bodies"][0]["closed"])
    timeline = [f["name"] for f in res[3]["timeline"]]
    check(f"{label}: features named after the gear", timeline == ["spur profile", "spur path", "spur", "spur bore"], str(timeline))
    # the same name again: 30 teeth, wider, no bore, standard fillet; the same features change
    q2 = dict(name="spur", module=2, teeth=30, face_width=12, bore_diameter=0, inset=0)
    res, _ = run([entry(q2), {"command": "model.faces", "params": {"body": "spur"}}, {"command": "inspect.measure", "params": {}}, tl,
                  {"command": "parameters.list", "params": {"filter": "all"}}, {"command": "storage.get", "params": {"plugin": "solidcraft-gears"}}],
                 inp=design)
    faces = res[1]["faces"] if isinstance(res[1], dict) else res[1]
    rs = [f["cylinder"]["radius"] for f in faces if f.get("cylinder")]
    body = res[2]["bodies"][0]
    feats = {f["name"]: f for f in res[3]["timeline"]}
    params = {q["name"]: q["value"] for q in res[4]["parameters"]}
    rec = [g for g in res[5]["document"]["gears"].values() if g["name"] == "spur"]
    check(f"{label} changed: redrawn in place", res[0]["regenerated"] is True and list(feats) == timeline, str(list(feats)))
    check(f"{label} changed: 30 tips at 32", sum(1 for r in rs if abs(r - 32) < 1e-6) == 30)
    check(f"{label} changed: face width 12", abs(body["bbox"]["max"][2] - body["bbox"]["min"][2] - 12) < 1e-6 and params.get("spur_face_width") == 12)
    check(f"{label} changed: bore suppressed", feats["spur bore"].get("suppressed") is True and not any(abs(r - 4) < 1e-6 for r in rs))
    check(f"{label} changed: no inset parameter left", "spur_inset" not in params, str(params))
    check(f"{label} changed: settings remembered", len(rec) == 1 and rec[0]["params"]["teeth"] == 30 and rec[0]["params"]["root_fillet_radius"] == 0, str(rec))


def picked_profile(label):
    """Features made on a profile picked in the app (which holds it as the exact curves round
    it): an extrude and a twisted sweep. A redraw with another tooth count and an inset draws
    new curves, so the plugin switches them to every profile of the sketch; both follow, and a
    feature after them rebuilds."""
    z1, z2, m, h = 20, 30, 2, 8
    steps = [outline(dict(teeth=z1, module=m)),
             {"command": "solid.extrude", "params": {"distance": FW, "sketch": "gear outline", "profiles": [0], "exact_regions": True, "name": "E"}},
             {"command": "sketch.create", "params": {"plane": "XZ", "name": "path"}},
             {"command": "sketch.line", "params": {"points": [[0, 0], [0, -h]]}},
             {"command": "sketch.finish", "params": {}},
             {"command": "solid.sweep", "params": {"sketch": "gear outline", "profiles": [0], "exact_regions": True, "path_sketch": "path",
                                                   "path": ["l1"], "twist": "10 deg", "operation": "new", "name": "S"}},
             {"command": "solid.box", "params": {"length": 5, "width": 5, "height": 5, "name": "Later"}},
             outline(dict(teeth=z2, module=m, inset=0.1)),
             {"command": "timeline.inspect", "params": {"feature": "E"}},
             {"command": "document.inspect", "params": {"bodies": False, "sketches": False, "measure": False, "timeline": "summary"}},
             {"command": "inspect.measure", "params": {}}]
    res, secs = run(steps)
    check(f"{label}: redraw under picked profiles runs", res[7].get("regenerated") is True, json.dumps(res[7])[:200])
    check(f"{label}: extrude now takes every profile", res[8]["definition"]["profiles"] == {"type": "all"}, json.dumps(res[8]["definition"]["profiles"])[:100])
    tl = res[9]["timeline"]
    check(f"{label}: timeline rolled to the end, no errors", res[9]["marker"] == len(tl) and not any(f.get("error") or f.get("rolled_back") for f in tl), str(tl))
    vols = {b["name"]: b["volume_mm3"] for b in res[10]["bodies"]}
    e, sw = vols.get("Body1", 0), vols.get("Body2", 0)
    check(f"{label}: sweep is {h}/{FW} of the extrude", abs(sw / e - h / FW) < 1e-3 if e else False, f"{e} {sw}")
    check(f"{label}: extrude is the {z2}-tooth gear", abs(e - FW * math.pi * (m * z2 / 2) ** 2 * 0.97) < 0.05 * e, f"{e}")
    print(f"     {secs:.1f} s")


make_gear_options("make-gear options")
picked_profile("picked profile")
inset("inset z40 m2")
case("z128 by pitch diameter", dict(size_by="pitch_diameter", pitch_diameter=256, teeth=128), dict(teeth=100))
case("z30 m2 fillet 1", dict(module=2, teeth=30, root_fillet_radius=1.0), dict(teeth=31))
herringbone("herringbone m2", dict(module=2, teeth=80), dict(teeth=128))
case("z40 m2", dict(module=2, teeth=40), dict(teeth=60))
case("z20 m1.5 named", dict(module=1.5, teeth=20, name="pinion"), dict(teeth=24, module=1.25))
case("z17 m3 shift0.3", dict(module=3, teeth=17, profile_shift=0.3), dict(profile_shift=0.0))
case("z80 m2", dict(module=2, teeth=80), dict(teeth=128))
case("z128 m2 a25", dict(module=2, teeth=128, pressure_angle=25), dict(teeth=200))

import shutil
shutil.rmtree(TMP)
sys.exit(1 if check.failed else 0)
