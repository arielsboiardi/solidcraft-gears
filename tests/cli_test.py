#!/usr/bin/env python3
"""End to end test: runs the built plugin through solidcraft-cli and measures the gear.

    SOLIDCRAFT_CLI=/path/to/solidcraft-cli tests/cli_test.py [package-dir]

The package dir holds plugin.json and plugin.wasm (default: dist/solidcraft-gears).
Needs a solidcraft-cli with the plugin host (SolidCraft 0.41 or newer).
"""
import json, math, os, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLI = os.environ.get("SOLIDCRAFT_CLI", "solidcraft-cli")
PKG = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "dist", "solidcraft-gears"))
TMP = tempfile.mkdtemp(prefix="gears-test-")


def run(steps, save=None, inp=None):
    script = os.path.join(TMP, "s.json")
    out = os.path.join(TMP, "o.json")
    json.dump(steps, open(script, "w"))
    cmd = [CLI, "run", script, "--results", "--quiet", "--json-out", out]
    if inp:
        cmd += ["--in", inp]
    if save:
        cmd += ["--save", save]
    p = subprocess.run(cmd, capture_output=True, text=True)
    if p.returncode != 0:
        sys.exit("cli failed: " + p.stderr[-2000:] + p.stdout[-500:])
    return [r.get("result", r) if isinstance(r, dict) else r for r in json.load(open(out))]


def approval():
    r = run([{"command": "plugin.inspect", "params": {"path": PKG}}])[0]
    return r["approval"]


APPROVAL = approval()


def gear(params):
    return {"command": "plugin.run", "params": {"path": PKG, "approval": APPROVAL, "entry": "make-gear", "params": params}}


def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + (" " + detail if detail else ""))
    if not ok:
        check.failed = True


check.failed = False


def cylinders(faces):
    return [f["cylinder"]["radius"] for f in faces if f.get("cylinder")]


def case(label, p, save=None):
    m, z = p.get("module", 2), p["teeth"]
    x = p.get("profile_shift", 0)
    bore = p.get("bore_diameter", 0)
    steps = [gear(p), {"command": "inspect.measure", "params": {}}, {"command": "model.faces", "params": {"body": "gear"}}]
    res = run(steps, save=save)
    body = res[1]["bodies"][0]
    faces = res[2]["faces"] if isinstance(res[2], dict) else res[2]
    radii = cylinders(faces)
    ra, rf = m * (z + 2 + 2 * x) / 2, m * (z - 2.5 + 2 * x) / 2
    tips = [r for r in radii if abs(r - ra) < 1e-6]
    roots = [r for r in radii if abs(r - rf) < 1e-6]
    check(f"{label}: one closed solid", len(res[1]["bodies"]) == 1 and body["closed"])
    check(f"{label}: tooth count (tip faces) = {z}", len(tips) == z, f"got {len(tips)}")
    check(f"{label}: root faces (one per gap) for {z} gaps", len(roots) == z, f"got {len(roots)}")
    check(f"{label}: outer diameter = m(z+2+2x) = {2*ra:g}", abs(2 * max(radii) - 2 * ra) < 1e-6, f"got {2*max(radii):.6f}")
    bb = body["bbox"]
    span = max(bb["max"][0] - bb["min"][0], bb["max"][1] - bb["min"][1])
    check(f"{label}: bounding box within outer diameter", span <= 2 * ra + 1e-6 and span > 2 * ra * 0.97, f"{span:.4f}")
    if bore:
        check(f"{label}: bore diameter = {bore:g}", any(abs(2 * r - bore) < 1e-6 for r in radii))
    check(f"{label}: face width", abs(bb["max"][2] - bb["min"][2] - p.get("face_width", 10)) < 1e-6)
    return res


def pitch_check(label, p, save):
    """At the pitch circle (diameter m z) the tooth and the space are each half the circumference
    when there is no profile shift. Cut a thin ring around d = m z out of the gear and measure
    how much of it is material."""
    m, z = p.get("module", 2), p["teeth"]
    x = p.get("profile_shift", 0)
    a = math.radians(p.get("pressure_angle", 20))
    rp, w, h = m * z / 2, 0.02, p.get("face_width", 10)
    steps = [
        {"command": "solid.cylinder", "params": {"radius": rp + w, "height": h, "operation": "new", "body_name": "Ring"}},
        {"command": "solid.cylinder", "params": {"radius": rp - w, "height": h, "operation": "cut", "targets": ["Ring"]}},
        {"command": "solid.combine", "params": {"target": "Ring", "tools": ["gear"], "operation": "intersect", "keep_tools": True}},
        {"command": "inspect.measure", "params": {}},
    ]
    res = run(steps, inp=save)
    # the intersection leaves one piece of ring per tooth: add them up
    ring = sum(b["volume_mm3"] for b in res[-1]["bodies"] if b["name"].startswith("Ring"))
    full = math.pi * ((rp + w) ** 2 - (rp - w) ** 2) * h
    frac = ring / full
    expect = (math.pi / 2 + 2 * x * math.tan(a)) / math.pi  # tooth thickness s over circular pitch
    check(f"{label}: tooth fills {expect:.3f} of the ring at d = m z = {2*rp:g}", abs(frac - expect) < 0.005, f"got {frac:.4f}")


os.makedirs(os.path.join(TMP, "out"), exist_ok=True)
for label, p in {
    "z20 m2 bore6": dict(module=2, teeth=20, face_width=10, bore_diameter=6),
    "z24 m1.5": dict(module=1.5, teeth=24, face_width=8),
    "z17 m3 shift0.3": dict(module=3, teeth=17, face_width=12, bore_diameter=8, profile_shift=0.3),
    "z40 m1 a25": dict(module=1, teeth=40, pressure_angle=25, face_width=5, bore_diameter=5),
    "z9 m5": dict(module=5, teeth=9, face_width=15, bore_diameter=10),
    "z72 m1": dict(module=1, teeth=72, face_width=4, bore_diameter=3),
    "z150 m1": dict(module=1, teeth=150, face_width=5, bore_diameter=20),
}.items():
    sc = os.path.join(TMP, "out", label.split()[0] + ".sc")
    case(label, p, save=sc)
    pitch_check(label, p, sc)
    reopened = run([{"command": "inspect.measure", "params": {}}], inp=sc)[0]
    check(f"{label}: saved .sc reopens with one closed body", len(reopened["bodies"]) == 1 and reopened["bodies"][0]["closed"])



def helical(label, z=40, m=2, fw=10, beta=20):
    """A helical gear is the outline swept up with a twist, so it has the same volume as the spur
    gear with the same outline. Its twist is b tan(beta) / r, positive (anticlockwise going up)
    for a right hand. Changed in place: another angle, hand, face width and tooth count, then
    back to a spur gear (both are sweeps, a spur one with no twist)."""
    sc = os.path.join(TMP, "out", "helical.sc")
    common = dict(module=m, teeth=z, face_width=fw, bore_diameter=8)
    res = run([gear(dict(common, name="spur")), gear(dict(common, name="hel", helix_angle=beta)),
               {"command": "inspect.measure", "params": {}}, {"command": "parameters.list", "params": {}},
               {"command": "document.inspect", "params": {"bodies": False, "measure": False, "timeline": "summary"}}], save=sc)
    vols = {b["name"]: b for b in res[2]["bodies"]}
    params = {q["name"]: q for q in res[3]["parameters"]}
    hel, spur = vols.get("hel"), vols.get("spur")
    check(f"{label}: one closed helical body", hel is not None and hel["closed"])
    if hel and spur:
        check(f"{label}: same volume as the spur gear", abs(hel["volume_mm3"] / spur["volume_mm3"] - 1) < 1e-5, f"{hel['volume_mm3']:.2f} vs {spur['volume_mm3']:.2f}")
        check(f"{label}: face width {fw}", abs(hel["bbox"]["max"][2] - hel["bbox"]["min"][2] - fw) < 1e-6)
    want = math.degrees(fw * math.tan(math.radians(beta)) / (m * z / 2))
    tw = params.get("hel_twist", {})
    check(f"{label}: twist = b tan(beta) / r = {want:.4f} deg, right hand positive", abs(tw.get("value", 0) - want) < 1e-6, str(tw.get("expression")))
    check(f"{label}: helix angle is a sketch parameter", params.get("hel_helix_angle", {}).get("source") == "sketch")
    tl = {f["name"]: f["type"] for f in res[4]["timeline"]}
    check(f"{label}: sweep on a path sketch", tl.get("hel") == "SweepFeature" and tl.get("hel path") == "Sketch", str(tl))
    check(f"{label}: spur gear is a sweep with no twist", tl.get("spur") == "SweepFeature" and params.get("spur_twist", {}).get("value", 1) == 0, str(params.get("spur_twist")))
    sk = {s["name"]: s["dof"] for s in res[4]["sketches"]}
    check(f"{label}: sketches fully constrained", sk.get("hel path") == 0 and sk.get("hel profile") == 0, str(sk))

    # changed in place: left hand, 15 deg, 12 mm, 30 teeth
    z2, fw2, b2 = 30, 12, 15
    res = run([gear(dict(common, name="hel", teeth=z2, face_width=fw2, helix_angle=b2, hand="left", gear=[{"type": "body", "name": "hel"}])),
               {"command": "inspect.measure", "params": {}}, {"command": "parameters.list", "params": {}}], inp=sc, save=sc + ".2.sc")
    params = {q["name"]: q for q in res[2]["parameters"]}
    want = -math.degrees(fw2 * math.tan(math.radians(b2)) / (m * z2 / 2))
    check(f"{label} changed: left hand twist {want:.4f} deg", abs(params.get("hel_twist", {}).get("value", 0) - want) < 1e-6, str(params.get("hel_twist")))
    hel = {b["name"]: b for b in res[1]["bodies"]}.get("hel")
    check(f"{label} changed: one closed body, face width {fw2}", hel is not None and hel["closed"] and abs(hel["bbox"]["max"][2] - fw2) < 1e-6)
    check(f"{label} changed: overlap ratio reported", abs(res[0].get("overlap_ratio", 0) - fw2 * math.tan(math.radians(b2)) / (math.pi * m)) < 1e-9)

    # and back to a spur gear in place
    res = run([gear(dict(common, name="hel", teeth=z2, face_width=fw2, helix_angle=0, gear=[{"type": "body", "name": "hel"}])),
               {"command": "inspect.measure", "params": {}}, {"command": "parameters.list", "params": {}}], inp=sc + ".2.sc")
    params = {q["name"]: q for q in res[2]["parameters"]}
    hel = {b["name"]: b for b in res[1]["bodies"]}.get("hel")
    check(f"{label} back to spur: no twist, one closed body", hel is not None and hel["closed"] and params.get("hel_twist", {}).get("value", 1) == 0)

helical("helical z40 m2 b20")
import shutil
shutil.rmtree(TMP)
sys.exit(1 if check.failed else 0)
