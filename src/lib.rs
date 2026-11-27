//! Involute spur gear generator for SolidCraft.
//!
//! Two entries:
//! * `make-gear` draws the outline of a single tooth wedge (involute flanks as splines, a root
//!   fillet, tip and root arcs), extrudes it onto a hub cylinder, then repeats the tooth with a
//!   circular pattern and cuts the bore.
//! * `gear-outline` only draws the whole gear's outline in one sketch (a seed tooth repeated with
//!   sketch patterns) for the user to extrude or sweep. Run again with the same name, it redraws
//!   that same sketch in place, so the features built on it follow.
//!
//! Every step is an ordinary SolidCraft command, so the gear lands on the timeline as editable features.

pub mod gear;

use gear::{OSeg, Params, Seg};
use serde_json::{json, Value};

/// What a step needs from the host: run one command with JSON args, get the JSON reply.
pub trait Runner {
    fn run(&mut self, command: &str, args: Value) -> Result<Value, String>;
}

pub fn parse_params(v: &Value) -> Params {
    let num = |k: &str, d: f64| v.get(k).and_then(Value::as_f64).unwrap_or(d);
    Params {
        module: num("module", 2.0),
        teeth: num("teeth", 20.0).round().max(0.0) as u32,
        pressure_angle_deg: num("pressure_angle", 20.0),
        face_width: num("face_width", 10.0),
        bore: num("bore_diameter", 0.0),
        shift: num("profile_shift", 0.0),
    }
}

/// Build the gear; returns a summary of what was made.
pub fn make_gear<R: Runner>(r: &mut R, p: &Params) -> Result<Value, String> {
    gear::validate(p).map_err(|(f, why)| format!("{f}: {why}"))?;
    let w = gear::wedge(p)?;
    let d = gear::dims(p);
    // The hub is a plain cylinder; the tooth wedge overlaps it and joins into one body.
    let hub_r = 0.85 * (d.root_d / 2.0);
    r.run("solid.cylinder", json!({"radius": hub_r, "height": p.face_width, "operation": "new", "name": "Gear", "body_name": "Gear"}))?;
    r.run(
        "sketch.create",
        json!({"plane": "XY", "name": "Tooth profile"}),
    )?;
    for s in &w.segs {
        match s {
            Seg::Spline(pts) => r.run("sketch.spline.fit_point", json!({"points": pts}))?,
            Seg::Line(a, b) => r.run("sketch.line", json!({"points": [a, b]}))?,
            Seg::Arc(a, b, t) => r.run(
                "sketch.arc.three_point",
                json!({"start": a, "end": b, "through": t}),
            )?,
        };
    }
    r.run("sketch.finish", json!({}))?;
    r.run(
        "solid.extrude",
        json!({"distance": p.face_width, "profiles": "all", "operation": "join", "name": "Tooth"}),
    )?;
    r.run(
        "solid.pattern.circular",
        json!({"features": ["Tooth"], "axis": "Z", "count": p.teeth}),
    )?;
    if p.bore > 0.0 {
        r.run(
            "solid.cylinder",
            json!({"diameter": p.bore, "height": p.face_width, "operation": "cut", "name": "Bore"}),
        )?;
    }
    Ok(json!({
        "teeth": p.teeth,
        "module": p.module,
        "pitch_diameter": d.pitch_d,
        "base_diameter": d.base_d,
        "outer_diameter": d.outer_d,
        "root_diameter": d.root_d,
        "face_width": p.face_width,
        "bore_diameter": p.bore,
        "root_fillet_radius": w.root_fillet,
    }))
}

/// Largest distance allowed between a flank arc of the outline and the true involute, mm.
pub const FLANK_TOLERANCE: f64 = 1e-3;
/// Solver unknowns allowed in one sketch pattern (the solver's limit is 4000 per connected group).
pub const PATTERN_BUDGET: usize = 3600;

/// What `gear-outline` takes besides the gear itself.
#[derive(Clone, Debug)]
pub struct OutlineOpts {
    /// Names the sketch (`<name> outline`) and prefixes the user parameters (`<name>_pitch_d`).
    pub name: String,
    /// Plane for a new sketch: XY, XZ or YZ. An existing sketch keeps its own.
    pub plane: String,
}

pub fn parse_outline_opts(v: &Value) -> OutlineOpts {
    let s = |k: &str, d: &str| v.get(k).and_then(Value::as_str).unwrap_or(d).trim().to_string();
    OutlineOpts {
        name: s("name", "gear"),
        plane: s("plane", "XY").to_uppercase(),
    }
}

pub fn validate_outline_opts(o: &OutlineOpts) -> Result<(), (String, String)> {
    let ok_name = !o.name.is_empty()
        && o.name.len() <= 40
        && o.name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && o.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok_name {
        return Err((
            "name".into(),
            "must start with a letter and hold only letters, digits and _ (it prefixes parameter names)".into(),
        ));
    }
    if !["XY", "XZ", "YZ"].contains(&o.plane.as_str()) {
        return Err(("plane".into(), "must be XY, XZ or YZ".into()));
    }
    Ok(())
}

fn sketch_args(s: &OSeg) -> (&'static str, Value) {
    match s {
        OSeg::Line(a, b) => ("sketch.line", json!({"points": [a, b]})),
        OSeg::Arc3(a, b, t) => (
            "sketch.arc.three_point",
            json!({"start": a, "end": b, "through": t}),
        ),
        OSeg::ArcC(c, a, b, cw) => (
            "sketch.arc.center_point",
            json!({"center": c, "start": a, "end": b, "clockwise": cw}),
        ),
    }
}

fn created_curves(reply: &Value) -> Vec<String> {
    reply
        .pointer("/created/curves")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// Every curve and point of an inspected sketch but its origin: what clearing it deletes.
fn sketch_contents(inspected: &Value) -> Vec<String> {
    let ids = |key: &str| -> Vec<String> {
        inspected
            .get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|e| e.get("id").and_then(Value::as_str))
                    .filter(|id| *id != "origin")
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut all = ids("curves");
    all.extend(ids("points"));
    all
}

/// Draw the whole gear outline into the sketch `<name> outline`, creating it the first time and
/// clearing and redrawing that same sketch afterwards, so the features built on it follow. The
/// gear's sizes are written as user parameters `<name>_module`, `<name>_teeth`, `<name>_pitch_d`,
/// `<name>_tip_d` and `<name>_root_d` for those features to use.
pub fn gear_outline<R: Runner>(r: &mut R, p: &Params, o: &OutlineOpts) -> Result<Value, String> {
    let p = &Params { bore: 0.0, ..*p };
    gear::validate_outline(p).map_err(|(f, why)| format!("{f}: {why}"))?;
    validate_outline_opts(o).map_err(|(f, why)| format!("{f}: {why}"))?;
    let seed = gear::outline_seed(p, FLANK_TOLERANCE)?;
    let d = gear::dims(p);
    let sketch = format!("{} outline", o.name);

    // An existing sketch of that name is redrawn in place; never replace it with a new one, or
    // the features that use it would lose their profile. A command that fails ends the whole
    // run, so look the sketch up in the design's summary rather than asking for it by name.
    let doc = r.run(
        "document.inspect",
        json!({"bodies": false, "sketches": false, "measure": false}),
    )?;
    let names = |key: &str| -> Vec<(String, Value)> {
        doc.get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|e| Some((e.get("name")?.as_str()?.to_string(), e.get("id").cloned().unwrap_or(Value::Null))))
                    .collect()
            })
            .unwrap_or_default()
    };
    let existing = names("sketches").into_iter().find(|(n, _)| *n == sketch).map(|(_, id)| id);
    let have_params: Vec<String> = names("params").into_iter().map(|(n, _)| n).collect();
    let regenerated = existing.is_some();
    let rebuild_ms = existing
        .as_ref()
        .map(|id| downstream_rebuild_ms(&doc, id, &o.name, p.teeth))
        .unwrap_or(0.0);
    // The host stops a plugin after 30 s, and that includes rebuilding what comes after the
    // sketch. When that rebuild is likely to be long, finish without it: the features after the
    // outline are left rolled back for the user to roll forward, outside the plugin's deadline.
    let defer = rebuild_ms > DEFER_REBUILD_MS;
    match &existing {
        Some(id) => {
            let found = r.run("sketch.inspect", json!({"sketch": id}))?;
            r.run("sketch.edit", json!({"sketch": id}))?;
            let old = sketch_contents(&found);
            if !old.is_empty() {
                if let Err(e) = r.run("sketch.delete", json!({"entities": old})) {
                    let _ = r.run("sketch.cancel", json!({}));
                    return Err(e);
                }
            }
        }
        None => {
            r.run("sketch.create", json!({"plane": o.plane, "name": sketch}))?;
        }
    }
    // The parameters change while the sketch is open, so the features after it, which may use
    // them (a twist from the pitch diameter), rebuild once, at Finish.
    let drawn = write_parameters(r, p, &d, &o.name, &have_params)
        .and_then(|_| draw_outline(r, p, &seed, &d));
    let counts = match drawn {
        Ok(c) => c,
        Err(e) => {
            // leave the design as it was: a new sketch is removed, an edited one keeps its old outline
            let _ = r.run("sketch.cancel", json!({}));
            return Err(e);
        }
    };
    if defer {
        r.run("sketch.finish", json!({"restore_marker": false}))?;
    } else {
        r.run("sketch.finish", json!({}))?;
    }
    Ok(json!({
        "rebuild_deferred": defer,
        "note": if defer {
            format!("The features after {sketch} are rolled back, not rebuilt: rebuilding them may take about {:.0} s, longer than a plugin may run. Roll the timeline to the end to rebuild them.", rebuild_ms / 1000.0)
        } else {
            String::new()
        },
        "sketch": sketch,
        "regenerated": regenerated,
        "teeth": p.teeth,
        "module": p.module,
        "pitch_diameter": d.pitch_d,
        "base_diameter": d.base_d,
        "outer_diameter": d.outer_d,
        "root_diameter": d.root_d,
        "root_fillet_radius": seed.root_fillet,
        "flank_arcs": seed.flank_arcs,
        "flank_error_mm": seed.flank_error,
        "patterns": counts,
    }))
}

/// Rebuilding the features after the sketch for longer than this is left to the user.
pub const DEFER_REBUILD_MS: f64 = 15_000.0;

/// An estimate of how long the features after the outline sketch take to rebuild: what they took
/// last time, grown with the square of the tooth count when it rises (booleans get slower as
/// bodies gain faces).
pub fn downstream_rebuild_ms(doc: &Value, sketch_id: &Value, name: &str, teeth: u32) -> f64 {
    let Some(timeline) = doc.get("timeline").and_then(Value::as_array) else {
        return 0.0;
    };
    let Some(at) = timeline.iter().position(|f| f.get("id") == Some(sketch_id)) else {
        return 0.0;
    };
    let flag = |f: &Value, k: &str| f.get(k).and_then(Value::as_bool).unwrap_or(false);
    let last: f64 = timeline[at + 1..]
        .iter()
        .filter(|f| !flag(f, "rolled_back") && !flag(f, "suppressed"))
        .filter_map(|f| f.get("ms").and_then(Value::as_f64))
        .sum();
    let old_teeth = doc
        .get("params")
        .and_then(Value::as_array)
        .and_then(|a| {
            a.iter()
                .find(|q| q.get("name").and_then(Value::as_str) == Some(&format!("{name}_teeth")))
        })
        .and_then(|q| q.get("value").and_then(Value::as_f64))
        .filter(|v| *v > 0.0)
        .unwrap_or(teeth as f64);
    last * (teeth as f64 / old_teeth).max(1.0).powi(2)
}

/// The seed teeth, their patterns and the construction pitch circle. Returns the tooth count of
/// each pattern. No bore: a second region would make the features that use the sketch name its
/// curves one by one, and those names do not survive a redraw.
fn draw_outline<R: Runner>(
    r: &mut R,
    p: &Params,
    seed: &gear::Seed,
    d: &gear::Dims,
) -> Result<Vec<u32>, String> {
    let per_tooth: usize = seed.segs.iter().map(OSeg::unknowns).sum();
    let counts = gear::chunks(p.teeth, per_tooth, PATTERN_BUDGET);
    let pitch_deg = 360.0 / p.teeth as f64;
    // Draw every seed first, then pattern them: a seed drawn after another pattern's copies
    // would connect to them and join the two patterns into one solver group.
    let mut seeds: Vec<Vec<String>> = Vec::new();
    let mut first = 0u32;
    for &n in &counts {
        let ang = (first as f64 * pitch_deg).to_radians();
        let mut ids = Vec::new();
        for s in &seed.segs {
            let (cmd, args) = sketch_args(&s.rotated(ang));
            ids.extend(created_curves(&r.run(cmd, args)?));
        }
        seeds.push(ids);
        first += n;
    }
    for (ids, &n) in seeds.iter().zip(&counts) {
        if n > 1 {
            r.run(
                "sketch.pattern.circular",
                json!({"entities": ids, "center": [0.0, 0.0], "count": n, "angle": (n - 1) as f64 * pitch_deg}),
            )?;
        }
    }
    r.run(
        "sketch.circle.center",
        json!({"center": [0.0, 0.0], "diameter": d.pitch_d, "construction": true}),
    )?;
    Ok(counts)
}

/// Create or update the user parameters that carry the gear's sizes.
fn write_parameters<R: Runner>(
    r: &mut R,
    p: &Params,
    d: &gear::Dims,
    name: &str,
    have: &[String],
) -> Result<(), String> {
    let values: [(&str, f64, &str); 5] = [
        ("module", p.module, "mm"),
        ("teeth", p.teeth as f64, ""),
        ("pitch_d", d.pitch_d, "mm"),
        ("tip_d", d.outer_d, "mm"),
        ("root_d", d.root_d, "mm"),
    ];
    let comment = format!("Set by the Gears plugin; run Gear outline with name {name} to change it");
    let mut changes = serde_json::Map::new();
    for (key, v, unit) in values {
        let pname = format!("{name}_{key}");
        let expr = if unit.is_empty() { format!("{v}") } else { format!("{v} {unit}") };
        if have.contains(&pname) {
            changes.insert(pname, Value::String(expr));
        } else {
            r.run(
                "parameters.add",
                json!({"name": pname, "expression": format!("{v}"), "unit": unit, "comment": comment}),
            )?;
        }
    }
    if !changes.is_empty() {
        r.run("parameters.change", json!({"changes": changes}))?;
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
mod guest {
    wit_bindgen::generate!({ path: "wit", world: "command-plugin" });

    use super::*;
    use craft::plugin::{
        commands, log,
        types::{FieldFailure, PluginError},
    };

    struct Host;
    impl Runner for Host {
        fn run(&mut self, command: &str, args: Value) -> Result<Value, String> {
            match commands::run(command, &args.to_string()) {
                Ok(s) => Ok(serde_json::from_str(&s).unwrap_or(Value::Null)),
                Err(e) => Err(format!("{command}: {e:?}")),
            }
        }
    }

    struct Gears;
    impl exports::craft::plugin::entry::Guest for Gears {
        fn execute(entry: String, params: String) -> Result<String, PluginError> {
            match entry.as_str() {
                "make-gear" => {
                    let v: Value = serde_json::from_str(&params).unwrap_or(json!({}));
                    let p = parse_params(&v);
                    if let Err((field, reason)) = gear::validate(&p) {
                        return Err(PluginError::InvalidInput(FieldFailure { field, reason }));
                    }
                    log::log(
                        log::Level::Info,
                        &format!("making a {}-tooth gear, module {}", p.teeth, p.module),
                    );
                    match make_gear(&mut Host, &p) {
                        Ok(v) => Ok(v.to_string()),
                        Err(e) => Err(PluginError::Trap(e)),
                    }
                }
                "gear-outline" => {
                    let v: Value = serde_json::from_str(&params).unwrap_or(json!({}));
                    // the outline has no bore and no face width: those belong to the features built on it
                    let p = Params { bore: 0.0, ..parse_params(&v) };
                    let o = parse_outline_opts(&v);
                    if let Err((field, reason)) =
                        gear::validate_outline(&p).and_then(|_| validate_outline_opts(&o))
                    {
                        return Err(PluginError::InvalidInput(FieldFailure { field, reason }));
                    }
                    log::log(
                        log::Level::Info,
                        &format!("drawing the outline of a {}-tooth gear, module {}", p.teeth, p.module),
                    );
                    match gear_outline(&mut Host, &p, &o) {
                        Ok(v) => Ok(v.to_string()),
                        Err(e) => Err(PluginError::Trap(e)),
                    }
                }
                other => Err(PluginError::InvalidInput(FieldFailure {
                    field: "entry".into(),
                    reason: format!("unknown entry {other}"),
                })),
            }
        }
    }
    export!(Gears);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuild_estimate_counts_only_what_follows_the_sketch() {
        let doc = json!({
            "timeline": [
                {"id": 1, "ms": 5000.0},
                {"id": 2, "ms": 100.0},
                {"id": 3, "ms": 2000.0},
                {"id": 4, "ms": 9000.0, "suppressed": true},
                {"id": 5, "ms": 7000.0, "rolled_back": true},
            ],
            "params": [{"name": "g_teeth", "value": 40.0}],
        });
        let id = json!(2);
        // same tooth count: what it took last time
        assert_eq!(downstream_rebuild_ms(&doc, &id, "g", 40), 2000.0);
        // fewer teeth: no smaller than last time
        assert_eq!(downstream_rebuild_ms(&doc, &id, "g", 20), 2000.0);
        // twice the teeth: four times as long
        assert_eq!(downstream_rebuild_ms(&doc, &id, "g", 80), 8000.0);
        // no such parameter: taken as unchanged
        assert_eq!(downstream_rebuild_ms(&doc, &id, "other", 80), 2000.0);
        assert_eq!(downstream_rebuild_ms(&doc, &json!(99), "g", 80), 0.0);
    }

    #[test]
    fn outline_options_are_checked() {
        let ok = |n: &str, pl: &str| {
            validate_outline_opts(&OutlineOpts { name: n.into(), plane: pl.into() }).is_ok()
        };
        assert!(ok("gear", "XY") && ok("pinion_2", "YZ") && ok("_g", "XZ"));
        assert!(!ok("2gear", "XY") && !ok("my gear", "XY") && !ok("", "XY") && !ok("g", "AB"));
    }
}
