//! Involute spur gear generator for SolidCraft.
//!
//! Both entries draw the whole gear's outline in one sketch: a seed tooth (involute flanks as
//! 3-point arcs, root fillets, tip arc and root land) copied round the centre into one closed
//! profile. With an inset, that outline is kept as construction and the profile is its offset.
//! * `make-gear` sweeps that outline once into a finished spur or helical gear and cuts the bore.
//! * `gear-outline` stops at the sketch, for the user to extrude or sweep.
//!
//! Each gear has a name. Run again with the same name, either entry redraws the same sketch in
//! place, so the features built on it follow. The values a feature can use live in the sketch and
//! its features as named parameters (`<name>_module`, `<name>_pitch_r`, `<name>_inset`, `<name>_face_width`,
//! `<name>_bore_r`). The settings each gear was made with are kept in the design (plugin
//! storage), and the Run dialog fills them in when that gear is selected.
//!
//! Every step is an ordinary SolidCraft command, so the gear lands on the timeline as editable features.

pub mod gear;

use gear::{OSeg, Params};
use serde_json::{json, Map, Value};

/// What a step needs from the host: run one command with JSON args, get the JSON reply.
pub trait Runner {
    fn run(&mut self, command: &str, args: Value) -> Result<Value, String>;
}

/// The gear from an entry's parameters. Its size is a module, or a pitch diameter when
/// `size_by` is `pitch_diameter` (or only `pitch_diameter` is given); the module is then
/// pitch diameter / teeth. A root fillet radius of 0 means the standard 0.3 x module.
pub fn parse_params(v: &Value) -> Params {
    let num = |k: &str, d: f64| v.get(k).and_then(Value::as_f64).unwrap_or(d);
    let teeth = num("teeth", 20.0).round().max(0.0) as u32;
    let by_pitch_diameter = match v.get("size_by").and_then(Value::as_str) {
        Some(s) => s == "pitch_diameter",
        None => v.get("pitch_diameter").is_some() && v.get("module").is_none(),
    };
    let module = if by_pitch_diameter {
        num("pitch_diameter", 40.0) / teeth.max(1) as f64
    } else {
        num("module", 2.0)
    };
    let fillet = num("root_fillet_radius", 0.0);
    Params {
        module,
        teeth,
        pressure_angle_deg: num("pressure_angle", 20.0),
        face_width: num("face_width", 10.0),
        bore: num("bore_diameter", 0.0),
        shift: num("profile_shift", 0.0),
        root_fillet: (fillet != 0.0).then_some(fillet),
        inset: num("inset", 0.0),
        tolerance: num("flank_tolerance", FLANK_TOLERANCE),
        by_pitch_diameter,
        helix_deg: num("helix_angle", 0.0),
        right_hand: v.get("hand").and_then(Value::as_str) != Some("left"),
    }
}

/// Largest distance allowed between a flank arc of the outline and the true involute, mm.
pub const FLANK_TOLERANCE: f64 = 1e-3;
/// Rebuilding the features after the sketch for longer than this is left to the user.
pub const DEFER_REBUILD_MS: f64 = 15_000.0;

/// Which entry runs: the finished gear or the outline alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    MakeGear,
    Outline,
}

impl Entry {
    pub fn id(self) -> &'static str {
        match self {
            Entry::MakeGear => "make-gear",
            Entry::Outline => "gear-outline",
        }
    }
    pub fn from_id(s: &str) -> Option<Entry> {
        match s {
            "make-gear" => Some(Entry::MakeGear),
            "gear-outline" => Some(Entry::Outline),
            _ => None,
        }
    }
    /// The sketch a gear of this name draws into.
    pub fn sketch_name(self, name: &str) -> String {
        match self {
            Entry::MakeGear => format!("{name} profile"),
            Entry::Outline => format!("{name} outline"),
        }
    }
}

/// What an entry takes besides the gear itself.
#[derive(Clone, Debug)]
pub struct Opts {
    pub entry: Entry,
    /// Names the sketch, the features and the parameters (`<name>_pitch_r`).
    pub name: String,
    /// Plane for a new outline sketch: XY, XZ or YZ. An existing sketch keeps its own;
    /// `make-gear` always uses XY.
    pub plane: String,
}

pub fn parse_opts(entry: Entry, v: &Value) -> Opts {
    let s = |k: &str, d: &str| v.get(k).and_then(Value::as_str).unwrap_or(d).trim().to_string();
    Opts {
        entry,
        name: s("name", "gear"),
        plane: if entry == Entry::MakeGear { "XY".into() } else { s("plane", "XY").to_uppercase() },
    }
}

pub fn validate_opts(o: &Opts) -> Result<(), (String, String)> {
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

/// The checks an entry's input must pass before anything is drawn.
pub fn validate_input(p: &Params, o: &Opts) -> Result<(), (String, String)> {
    match o.entry {
        Entry::MakeGear => gear::validate(p),
        Entry::Outline => gear::validate_outline(p),
    }?;
    validate_opts(o)
}

/// The `name` (and `id`) of each entry of a list in a `document.inspect` reply.
fn named(doc: &Value, key: &str) -> Vec<(String, Value)> {
    doc.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    Some((
                        e.get("name")?.as_str()?.to_string(),
                        e.get("id").cloned().unwrap_or(Value::Null),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A parameter as `parameters.list` reports it.
#[derive(Clone, Debug)]
struct Param {
    name: String,
    source: String,
    used: bool,
    value: f64,
}

fn param_list<R: Runner>(r: &mut R) -> Result<Vec<Param>, String> {
    let reply = r.run("parameters.list", json!({"filter": "all"}))?;
    Ok(reply
        .get("parameters")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|q| {
                    Some(Param {
                        name: q.get("name")?.as_str()?.to_string(),
                        source: q.get("source").and_then(Value::as_str).unwrap_or("").to_string(),
                        used: q.get("used_by").and_then(Value::as_array).is_some_and(|u| !u.is_empty()),
                        value: q.get("value").and_then(Value::as_f64).unwrap_or(0.0),
                    })
                })
                .collect()
        })
        .unwrap_or_default())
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

fn created(reply: &Value, kind: &str) -> Vec<String> {
    reply
        .pointer(&format!("/created/{kind}"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// What a redraw deletes from an inspected sketch: every curve and point but the origin and
/// the curves to keep (and their own points).
fn sketch_contents(inspected: &Value, keep: &[String]) -> Vec<String> {
    let kept = |id: &str| {
        id == "origin"
            || keep.iter().any(|k| id == k || id.strip_prefix(k.as_str()).is_some_and(|rest| rest.starts_with('.')))
    };
    let ids = |key: &str| -> Vec<String> {
        inspected
            .get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|e| e.get("id").and_then(Value::as_str))
                    .filter(|id| !kept(id))
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut all = ids("curves");
    all.extend(ids("points"));
    all
}

/// The curve a dimension with parameter `param` measures, in an inspected sketch.
fn dimensioned_curve(inspected: &Value, param: &str) -> Option<String> {
    let curves = inspected.get("curves")?.as_array()?;
    inspected.get("constraints")?.as_array()?.iter().find_map(|k| {
        if k.get("param").and_then(Value::as_str) != Some(param) {
            return None;
        }
        let i = k.get("c")?.as_u64()? as usize;
        curves.get(i)?.get("id")?.as_str().map(String::from)
    })
}

/// The parameter of a feature's input (as `timeline.inspect` labels it, e.g. "Distance").
fn feature_input_param<R: Runner>(r: &mut R, feature: &Value, label: &str) -> Result<Option<String>, String> {
    let reply = r.run("timeline.inspect", json!({"feature": feature}))?;
    Ok(reply.get("inputs").and_then(Value::as_array).and_then(|a| {
        a.iter()
            .find(|i| i.get("label").and_then(Value::as_str) == Some(label))
            .and_then(|i| i.get("param")?.as_str().map(String::from))
    }))
}

/// Give a parameter the name it should have (a no-op when it has it already).
fn rename<R: Runner>(r: &mut R, from: &str, to: &str) -> Result<(), String> {
    if from != to {
        r.run("parameters.rename", json!({"name": from, "new_name": to}))?;
    }
    Ok(())
}

/// The gear plugin's own data in the design: `{"gears": {<sketch id>: record}}`.
fn stored_gears<R: Runner>(r: &mut R) -> Map<String, Value> {
    r.run("storage.get", json!({}))
        .ok()
        .and_then(|s| s.pointer("/document/gears").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

/// The settings a gear is remembered with: the input as given, but a root fillet equal to the
/// standard one is kept as 0 (standard), so it follows the module when that changes.
fn remembered_params(p: &Params, input: &Value) -> Value {
    let mut out = Map::new();
    let keys = [
        "size_by", "module", "pitch_diameter", "teeth", "pressure_angle", "profile_shift",
        "face_width", "bore_diameter", "inset", "flank_tolerance", "plane", "helix_angle", "hand",
    ];
    for k in keys {
        if let Some(v) = input.get(k) {
            out.insert(k.into(), v.clone());
        }
    }
    out.insert("size_by".into(), json!(if p.by_pitch_diameter { "pitch_diameter" } else { "module" }));
    let standard = gear::standard_root_fillet(p).ok();
    let fillet = match (p.root_fillet, standard) {
        (Some(f), Some(s)) if (f - s).abs() < 1e-9 => 0.0,
        (Some(f), _) => f,
        (None, _) => 0.0,
    };
    out.insert("root_fillet_radius".into(), json!(fillet));
    Value::Object(out)
}

/// What both entries report about the gear they drew.
fn summary(p: &Params, d: &gear::Dims, seed: &gear::Seed) -> Map<String, Value> {
    let v = json!({
        "teeth": p.teeth,
        "module": p.module,
        "pitch_diameter": d.pitch_d,
        "base_diameter": d.base_d,
        "outer_diameter": d.outer_d,
        "root_diameter": d.root_d,
        "root_fillet_radius": seed.root_fillet,
        "inset": p.inset,
        "flank_arcs": seed.flank_arcs,
        "flank_error_mm": seed.flank_error,
    });
    v.as_object().cloned().unwrap_or_default()
}

/// Draw a gear, or redraw it in place when one of that name exists.
///
/// The gear's sketch (`<name> profile` for `make-gear`, `<name> outline` for `gear-outline`) is
/// created the first time. Afterwards it is opened, cleared and redrawn, so the features built on
/// it follow; its construction geometry and the sketch parameters it holds (`<name>_pitch_r`
/// and the rest, see [`draw_construction`]) are kept and take the new values, so
/// expressions that use it (a helical twist) follow too. `make-gear` adds the sweep `<name>`
/// (body `<name>`, on the path sketch `<name> path`, whose length is `<name>_face_width`) and the bore `<name> bore` (radius
/// parameter `<name>_bore_r`), and on a redraw changes those instead. `input` is the entry's
/// input as given, remembered with the gear.
pub fn build<R: Runner>(r: &mut R, p: &Params, o: &Opts, input: &Value) -> Result<Value, String> {
    let p = &if o.entry == Entry::Outline { Params { bore: 0.0, ..*p } } else { *p };
    validate_input(p, o).map_err(|(f, why)| format!("{f}: {why}"))?;
    let seed = gear::outline_seed(p, p.tolerance)?;
    let d = gear::dims(p);
    let sketch = o.entry.sketch_name(&o.name);
    let pn = |k: &str| format!("{}_{k}", o.name);

    // A command that fails ends the whole run, so look things up in the design's summary rather
    // than asking for them by name.
    let doc = r.run(
        "document.inspect",
        json!({"bodies": false, "sketches": false, "measure": false}),
    )?;
    let existing = named(&doc, "sketches").into_iter().find(|(n, _)| *n == sketch).map(|(_, id)| id);
    let feature = |name: &str| -> Option<(Value, bool)> {
        doc.get("timeline")?.as_array()?.iter().find_map(|f| {
            (f.get("name")?.as_str()? == name).then(|| {
                (
                    f.get("id").cloned().unwrap_or(Value::Null),
                    f.get("suppressed").and_then(Value::as_bool).unwrap_or(false),
                )
            })
        })
    };
    // Gears are sweeps since 0.7.0, a spur gear one with no twist, so spur and helical change
    // into each other in place. A gear made before is an extrude, which stays spur.
    if o.entry == Entry::MakeGear {
        let kind = doc.get("timeline").and_then(Value::as_array).and_then(|t| {
            t.iter().find(|f| f.get("name").and_then(Value::as_str) == Some(o.name.as_str()))
        });
        let kind = kind.and_then(|f| f.get("type")).and_then(Value::as_str).unwrap_or("");
        let helical = p.helix_deg > 0.0;
        if kind == "ExtrudeFeature" && helical {
            return Err(format!(
                "helix_angle: {} was made by an earlier version as an extrude, which stays a spur gear; give a new name to make a helical one",
                o.name
            ));
        }
    }
    let mut params = param_list(r)?;
    let gears = stored_gears(r);
    let old_teeth = existing
        .as_ref()
        .and_then(|id| gears.get(&key(id)))
        .and_then(|g| g.pointer("/params/teeth"))
        .and_then(Value::as_f64);

    // Earlier builds wrote the gear's sizes as user parameters. Unused ones go; one that a
    // feature uses is renamed `<name>_<key>_user` and, below, set to follow the sketch.
    let mut aliases: Vec<(String, String)> = Vec::new();
    for k in ["module", "teeth", "pitch_d", "tip_d", "root_d", "inset"] {
        let n = pn(k);
        if let Some(q) = params.iter().find(|q| q.name == n && q.source == "user") {
            if q.used {
                let alias = format!("{n}_user");
                r.run("parameters.rename", json!({"name": n, "new_name": alias}))?;
                aliases.push((k.to_string(), alias));
            } else {
                r.run("parameters.delete", json!({"name": n}))?;
            }
        }
    }
    if !aliases.is_empty() || params.iter().any(|q| q.source == "user" && q.name.starts_with(&pn(""))) {
        params = param_list(r)?;
    }
    let has_param = |n: &str| params.iter().any(|q| q.name == n);

    let rebuild_ms = existing
        .as_ref()
        .map(|id| downstream_rebuild_ms(&doc, id, old_teeth, p.teeth))
        .unwrap_or(0.0);
    // The host stops a plugin after 30 s, and that includes rebuilding what comes after the
    // sketch. When that rebuild is likely to be long, finish without it: the features after the
    // sketch are left rolled back for the user to roll forward, outside the plugin's deadline.
    let defer = rebuild_ms > DEFER_REBUILD_MS;

    // A feature made on a profile picked in the app holds that profile as the exact curves round
    // it, and a redraw draws new curves: the feature would lose its profile and Finish would
    // refuse. Such features are switched to every profile of the sketch (the gear's sketch has
    // one), made while they are rolled back so that nothing rebuilds twice.
    let restore_marker = match &existing {
        Some(id) => repoint_profiles(r, &doc, id)?,
        None => None,
    };

    // Open the sketch: a new one, or the existing one cleared but for its pitch circle.
    let sketch_id;
    let mut pitch_circle = None;
    // the construction curves kept from the last run (they hold the sketch parameters)
    let mut construction: Option<Vec<String>> = None;
    match &existing {
        Some(id) => {
            sketch_id = id.clone();
            // What the last run drew, as remembered with the gear: delete exactly that. Reading
            // the whole sketch back instead is the fallback for a gear with no record, and it
            // is refused for the largest gears (the host's 1 MiB limit on a command's reply).
            let ids = |g: &Value, k: &str| -> Option<Vec<String>> {
                Some(g.get(k)?.as_array()?.iter().filter_map(|c| c.as_str().map(String::from)).collect())
            };
            let drawn_before = gears.get(&key(id)).and_then(|g| {
                Some((g.get("pitch_circle")?.as_str()?.to_string(), ids(g, "curves")?, ids(g, "construction")))
            });
            let old = match drawn_before {
                Some((pc, curves, kept)) => {
                    pitch_circle = Some(pc);
                    construction = kept;
                    r.run("sketch.edit", json!({"sketch": id}))?;
                    curves
                }
                None => {
                    let found = r.run("sketch.inspect", json!({"sketch": id}))?;
                    pitch_circle = dimensioned_curve(&found, &pn("pitch_r"));
                    r.run("sketch.edit", json!({"sketch": id}))?;
                    if pitch_circle.is_some() {
                        // it may follow parameters about to be deleted with their curves
                        r.run(
                            "parameters.change",
                            json!({"name": pn("pitch_r"), "expression": format!("{} mm", d.pitch_d / 2.0)}),
                        )?;
                    }
                    let keep: Vec<String> = pitch_circle.iter().cloned().collect();
                    sketch_contents(&found, &keep)
                }
            };
            if !old.is_empty() {
                if let Err(e) = r.run("sketch.delete", json!({"entities": old})) {
                    let _ = r.run("sketch.cancel", json!({}));
                    return Err(e);
                }
            }
        }
        None => {
            let reply = r.run("sketch.create", json!({"plane": o.plane, "name": sketch}))?;
            sketch_id = reply.get("sketch").cloned().unwrap_or(Value::Null);
        }
    }
    let extrude = feature(&o.name).filter(|_| o.entry == Entry::MakeGear);
    let bore = feature(&format!("{} bore", o.name)).filter(|_| o.entry == Entry::MakeGear);
    let drawn = (|| -> Result<(Vec<String>, Vec<String>), String> {
        // Values changed while the sketch is open rebuild what depends on them once, at Finish.
        let mut changes = Map::new();
        let kept = construction.clone().filter(|c| !c.is_empty());
        let construction = match kept {
            Some(c) => {
                // the construction stays: its parameters take the new values
                for (n, e) in construction_values(p, &pn) {
                    changes.insert(n, json!(e));
                }
                for k in ["module", "tooth_angle"] {
                    r.run("parameters.comment", json!({"name": pn(k), "comment": construction_comment(k, p, &seed)}))?;
                }
                c
            }
            None => draw_construction(r, p, &d, &seed, &pn, pitch_circle.clone())?,
        };
        let curves = draw_outline(r, p, &seed, &pn("inset"))?;
        if extrude.is_some() && has_param(&pn("face_width")) {
            changes.insert(pn("face_width"), json!(format!("{} mm", p.face_width)));
        }
        if extrude.is_some() && has_param(&pn("helix_angle")) {
            changes.insert(pn("helix_angle"), json!(format!("{} deg", num(p.helix_deg))));
            if has_param(&pn("twist")) {
                changes.insert(pn("twist"), json!(twist_expr(p, &pn)));
            }
        }
        if bore.is_some() && p.bore > 0.0 && has_param(&pn("bore_r")) {
            changes.insert(pn("bore_r"), json!(format!("{} mm", p.bore / 2.0)));
        }
        for (k, alias) in &aliases {
            let target = match k.as_str() {
                "pitch_d" => format!("2 * {}", pn("pitch_r")),
                "inset" if p.inset > 0.0 => pn("inset"),
                "inset" => "0 mm".into(),
                "module" => pn("module"),
                "teeth" => format!("{}", p.teeth),
                "tip_d" => format!("2 * {}", pn("tip_r")),
                _ => format!("2 * {}", pn("root_r")),
            };
            changes.insert(alias.clone(), json!(target));
        }
        if !changes.is_empty() {
            r.run("parameters.change", json!({"changes": changes}))?;
        }
        Ok((construction, curves))
    })();
    let (construction, drawn_curves) = match drawn {
        Ok(v) => v,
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
        if let Some(m) = restore_marker {
            r.run("timeline.rollback", json!({"position": m}))?;
        }
    }

    let mut out = summary(p, &d, &seed);
    if o.entry == Entry::MakeGear {
        // one sweep of the whole outline, no boolean per tooth
        if extrude.is_none() {
            gear_sweep(r, p, &o.name, &sketch, &pn)?;
        }
        match (&bore, p.bore > 0.0) {
            (None, true) => {
                let reply = r.run(
                    "solid.cylinder",
                    json!({"diameter": p.bore, "height": pn("face_width"), "operation": "cut", "name": format!("{} bore", o.name)}),
                )?;
                let id = reply.get("feature").cloned().unwrap_or(json!(format!("{} bore", o.name)));
                if let Some(q) = feature_input_param(r, &id, "Radius")? {
                    rename(r, &q, &pn("bore_r"))?;
                }
            }
            (Some((id, true)), true) => {
                r.run("timeline.suppress", json!({"feature": id, "suppressed": false}))?;
            }
            (Some((id, false)), false) => {
                r.run("timeline.suppress", json!({"feature": id, "suppressed": true}))?;
            }
            _ => {}
        }
        out.insert("face_width".into(), json!(p.face_width));
        out.insert("helix_angle".into(), json!(p.helix_deg));
        if p.helix_deg > 0.0 {
            out.insert("hand".into(), json!(if p.right_hand { "right" } else { "left" }));
            out.insert("overlap_ratio".into(), json!(gear::overlap_ratio(p)));
        }
        out.insert("bore_diameter".into(), json!(p.bore));
        out.insert("body".into(), json!(o.name));
    }
    // remember the settings with the gear, for the Run dialog to fill in when it is selected
    let record = json!({
        "entry": o.entry.id(),
        "name": o.name,
        "sketch": sketch,
        "params": remembered_params(p, input),
        "pitch_circle": construction.first(),
        "construction": construction,
        "curves": drawn_curves,
    });
    r.run("storage.patch", json!({"patch": {"gears": {key(&sketch_id): record}}}))?;

    out.insert("name".into(), json!(o.name));
    out.insert("sketch".into(), json!(sketch));
    out.insert("regenerated".into(), json!(existing.is_some()));
    out.insert("rebuild_deferred".into(), json!(defer));
    out.insert(
        "note".into(),
        json!(if defer {
            format!("The features after {sketch} are rolled back, not rebuilt: rebuilding them may take about {:.0} s, longer than a plugin may run. Roll the timeline to the end to rebuild them.", rebuild_ms / 1000.0)
        } else {
            String::new()
        }),
    );
    Ok(Value::Object(out))
}

/// Switch the features after sketch `id` that use a profile of it given by its curves to every
/// profile of the sketch. They are edited rolled back (the timeline is rolled back to just after
/// the sketch), so none rebuilds now. Returns where the timeline marker was, to roll forward to
/// after the redraw, or `None` when nothing needed changing (and nothing was rolled back).
fn repoint_profiles<R: Runner>(r: &mut R, doc: &Value, id: &Value) -> Result<Option<Value>, String> {
    let Some(timeline) = doc.get("timeline").and_then(Value::as_array) else {
        return Ok(None);
    };
    let Some(at) = timeline.iter().position(|f| f.get("id").map(key) == Some(key(id))) else {
        return Ok(None);
    };
    let mut picked = Vec::new();
    for f in &timeline[at + 1..] {
        let Some(fid) = f.get("id") else { continue };
        if f.get("type").and_then(Value::as_str) == Some("Sketch") {
            continue;
        }
        let reply = r.run("timeline.inspect", json!({"feature": fid}))?;
        let Some(def) = reply.get("definition") else { continue };
        if def.get("sketch").map(key) == Some(key(id)) && def.pointer("/profiles/loops").is_some() {
            picked.push(fid.clone());
        }
    }
    if picked.is_empty() {
        return Ok(None);
    }
    let marker = doc.get("marker").cloned().unwrap_or(json!("end"));
    let marker = if marker.as_u64() == Some(timeline.len() as u64) { json!("end") } else { marker };
    r.run("timeline.rollback", json!({"position": at + 1}))?;
    for fid in picked {
        r.run("timeline.edit", json!({"feature": fid, "set": {"profiles": "all"}}))?;
    }
    Ok(Some(marker))
}

/// The twist of a helical gear's sweep: the pitch circle turns by b tan(beta) / r over the face
/// width b, anticlockwise (positive) for a right hand.
fn twist_expr(p: &Params, pn: &dyn Fn(&str) -> String) -> String {
    let sign = if p.right_hand { "" } else { "-" };
    format!("{sign}{} * tan({}) / {} * 1 rad", pn("face_width"), pn("helix_angle"), pn("pitch_r"))
}

/// The gear's body: the outline swept up +Z, twisted for a helical gear. Even with no twist a
/// sweep beats an extrude: the kernel sweeps the same outline into the identical body 25 to 45 %
/// faster (SolidCraft 0.51), and the gear can turn helical in place. The path is the sketch
/// `<name> path` on YZ: a line up the axis, its length `<name>_face_width`, and beside it the
/// helix as a construction line of the same length at `<name>_helix_angle` to the axis (the
/// tooth's lean; 0 lies on the axis). The sweep's twist `<name>_twist` follows those and
/// `<name>_pitch_r`.
fn gear_sweep<R: Runner>(
    r: &mut R,
    p: &Params,
    name: &str,
    sketch: &str,
    pn: &dyn Fn(&str) -> String,
) -> Result<(), String> {
    let path = format!("{name} path");
    let b = p.face_width;
    // drawn leaning to the hand's side (a little, at 0), so the solver keeps that side
    let lean = p.helix_deg.max(5.0).to_radians();
    let side = if p.right_hand { 1.0 } else { -1.0 };
    r.run("sketch.create", json!({"plane": "YZ", "name": path}))?;
    let line = |r: &mut R, pts: Value, construction: bool| -> Result<String, String> {
        let reply = r.run("sketch.line", json!({"points": pts, "construction": construction}))?;
        created(&reply, "curves").into_iter().next().ok_or_else(|| "no line drawn".to_string())
    };
    let axis = line(r, json!([[0.0, 0.0], [0.0, b]]), false)?;
    r.run("sketch.constraint.horizontal_vertical", json!({"line": axis, "mode": "vertical"}))?;
    let helix = line(r, json!([[0.0, 0.0], [side * b * lean.sin(), b * lean.cos()]]), true)?;
    r.run("sketch.constraint.equal", json!({"a": axis, "b": helix}))?;
    let dim = r.run("sketch.dimension", json!({"entities": [axis], "value": format!("{} mm", num(b))}))?;
    if let Some(q) = dim.get("param").and_then(Value::as_str) {
        rename(r, q, &pn("face_width"))?;
    }
    let dim = r.run(
        "sketch.dimension",
        json!({"entities": [axis, helix], "type": "angle", "value": format!("{} deg", num(p.helix_deg))}),
    )?;
    if let Some(q) = dim.get("param").and_then(Value::as_str) {
        rename(r, q, &pn("helix_angle"))?;
    }
    r.run("parameters.comment", json!({"name": pn("face_width"), "comment": format!("{name} face width")}))?;
    r.run(
        "parameters.comment",
        json!({"name": pn("helix_angle"), "comment": format!("{name} helix angle; 0 for a spur gear")}),
    )?;
    r.run("sketch.finish", json!({}))?;
    let reply = r.run(
        "solid.sweep",
        json!({"sketch": sketch, "path_sketch": path, "path": [axis], "twist": twist_expr(p, pn),
               "operation": "new", "name": name, "body_name": name}),
    )?;
    let id = reply.get("feature").cloned().unwrap_or(json!(name));
    if let Some(q) = feature_input_param(r, &id, "Twist")? {
        rename(r, &q, &pn("twist"))?;
    }
    Ok(())
}

/// A sketch id as a storage key.
fn key(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// An estimate of how long the features after the gear's sketch take to rebuild: what they took
/// last time, grown with the square of the tooth count when it rises (booleans get slower as
/// bodies gain faces).
pub fn downstream_rebuild_ms(doc: &Value, sketch_id: &Value, old_teeth: Option<f64>, teeth: u32) -> f64 {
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
    let old_teeth = old_teeth.filter(|v| *v > 0.0).unwrap_or(teeth as f64);
    last * (teeth as f64 / old_teeth).max(1.0).powi(2)
}

/// Draw the outline into the open sketch: the seed tooth copied round the centre, and the base,
/// tip and root circles as construction with reference radius dimensions, all of them fixed. With an inset, that true outline
/// turns into construction geometry and the profile is its offset inwards, by a dimension whose
/// parameter is `inset_param`, so the inset stays visible and editable in the sketch. No bore: a
/// second region would make the features that use the sketch name its curves one by one, and
/// those names do not survive a redraw.
fn draw_outline<R: Runner>(
    r: &mut R,
    p: &Params,
    seed: &gear::Seed,
    inset_param: &str,
) -> Result<Vec<String>, String> {
    let mut all = Vec::new();
    for s in &seed.segs {
        let (cmd, args) = sketch_args(s);
        all.extend(created(&r.run(cmd, args)?, "curves"));
    }
    let per_tooth = all.len();
    // Copy the teeth drawn so far on round the centre: 1, 2, 4, ... teeth at a time, so 200
    // teeth take 8 copies. Plain copies carry no pattern relations to solve (the plugin redraws
    // the whole sketch on every change anyway), so the sketch rebuilds in milliseconds and no
    // solver group grows past the solver's limit.
    let pitch_deg = 360.0 / p.teeth as f64;
    let mut have = 1u32;
    while have < p.teeth {
        let k = have.min(p.teeth - have);
        let ids = all[..k as usize * per_tooth].to_vec();
        let reply = r.run(
            "sketch.move",
            json!({"entities": ids, "angle": have as f64 * pitch_deg, "center": [0.0, 0.0], "copy": true}),
        )?;
        let copies = created(&reply, "curves");
        if copies.len() != ids.len() {
            return Err(format!(
                "copying {} teeth made {} curves instead of {}",
                k,
                copies.len(),
                ids.len()
            ));
        }
        all.extend(copies);
        have += k;
    }
    // Fix the drawn outline, so nothing can be dragged out of shape: the plugin redraws it
    // whenever the gear changes.
    r.run("sketch.constraint.fix", json!({"entities": all, "fixed": true}))?;
    // the root fillet's radius, as a reference dimension on the first tooth: it shows the size
    // but drives nothing
    let fillet = seed.segs.iter().position(|s| match s {
        gear::OSeg::ArcC(c, a, _, _) => ((a[0] - c[0]).hypot(a[1] - c[1]) - seed.root_fillet).abs() < 1e-6,
        _ => false,
    });
    if let Some(i) = fillet {
        r.run("sketch.dimension", json!({"entities": [all[i]], "type": "radius", "driven": true}))?;
    }
    if p.inset > 0.0 {
        r.run("sketch.construction", json!({"curves": all, "value": true}))?;
        // the centre is inside the loop, so offsetting towards it insets the whole outline
        let reply = r.run(
            "sketch.offset",
            json!({"curves": [all[0]], "chain": true, "distance": p.inset, "side": [0.0, 0.0]}),
        )?;
        if let Some(q) = reply.get("param").and_then(Value::as_str) {
            rename(r, q, inset_param)?;
        }
        all.extend(created(&reply, "curves"));
    }
    // everything drawn here, for the next redraw to delete
    Ok(all)
}

/// A number as an expression writes it: no float noise, no trailing zeros.
fn num(x: f64) -> String {
    let s = format!("{:.9}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// `k * name`, or just `name` when k is 1.
fn times(k: f64, name: &str) -> String {
    if num(k) == "1" { name.into() } else { format!("{} * {name}", num(k)) }
}

/// The gear's values as the sketch parameters hold them, `<prefix>_<key>`: the module, the angle
/// between two teeth (which gives the tooth count) and the pressure angle as plain values; the
/// pitch, base, tip and root radii worked out from them (the profile shift is in the tip and
/// root). Changed together on a redraw.
fn construction_values(p: &Params, pn: &dyn Fn(&str) -> String) -> Vec<(String, String)> {
    let (m, pr) = (pn("module"), pn("pitch_r"));
    vec![
        (pn("module"), format!("{} mm", num(p.module))),
        (pn("tooth_angle"), format!("360 deg / {}", p.teeth)),
        (pn("pressure_angle"), format!("{} deg", num(p.pressure_angle_deg))),
        (pr.clone(), format!("{m} * 180 deg / {}", pn("tooth_angle"))),
        (pn("base_r"), format!("{pr} * cos({})", pn("pressure_angle"))),
        (pn("tip_r"), format!("{pr} + {}", times(1.0 + p.shift, &m))),
        (pn("root_r"), format!("{pr} - {}", times(1.25 - p.shift, &m))),
    ]
}

/// What each construction parameter is, for its comment in the Parameters window.
fn construction_comment(key: &str, p: &Params, seed: &gear::Seed) -> String {
    match key {
        "module" => format!(
            "Module. Profile shift {}, root fillet {} mm, flank tolerance {} mm. Run the plugin on the gear to change these",
            num(p.shift),
            num(seed.root_fillet),
            num(p.tolerance)
        ),
        "tooth_angle" => format!("Angle between two teeth: {} teeth", p.teeth),
        "pressure_angle" => "Pressure angle".into(),
        "pitch_r" => "Pitch radius: module × teeth / 2".into(),
        "base_r" => "Base circle radius".into(),
        "tip_r" => "Tip (outside) radius".into(),
        _ => "Root radius".into(),
    }
}

/// The gear's construction: the pitch, base, tip and root circles, a line from the centre to
/// the pitch point, one a tooth further round, one to the base circle at the pressure angle and
/// the module laid off past the pitch point. Their dimensions hold the gear's values as sketch
/// parameters (see [`construction_values`]); they are dimensioned, not fixed, so the sketch stays
/// fully constrained. `pitch` is a pitch circle already there, with its radius parameter.
/// Returns every curve drawn, the pitch circle first.
fn draw_construction<R: Runner>(
    r: &mut R,
    p: &Params,
    d: &gear::Dims,
    seed: &gear::Seed,
    pn: &dyn Fn(&str) -> String,
    pitch: Option<String>,
) -> Result<Vec<String>, String> {
    let circle = |r: &mut R, dia: f64| -> Result<String, String> {
        let reply = r.run(
            "sketch.circle.center",
            json!({"center": [0.0, 0.0], "diameter": dia, "construction": true}),
        )?;
        created(&reply, "curves").into_iter().next().ok_or_else(|| "no circle drawn".to_string())
    };
    let line = |r: &mut R, pts: Value| -> Result<String, String> {
        let reply = r.run("sketch.line", json!({"points": pts, "construction": true}))?;
        created(&reply, "curves").into_iter().next().ok_or_else(|| "no line drawn".to_string())
    };
    let had_pitch = pitch.is_some();
    let pc = match pitch {
        Some(c) => c,
        None => circle(r, d.pitch_d)?,
    };
    let (bc, tc, rc) = (circle(r, d.base_d)?, circle(r, d.outer_d)?, circle(r, d.root_d)?);
    let rp = d.pitch_d / 2.0;
    let rb = d.base_d / 2.0;
    let tooth = (360.0 / p.teeth as f64).to_radians();
    let pa = p.pressure_angle_deg.to_radians();
    // centre to the pitch point, along x
    let lp = line(r, json!([[0.0, 0.0], [rp, 0.0]]))?;
    r.run("sketch.constraint.horizontal_vertical", json!({"line": lp, "mode": "horizontal"}))?;
    r.run("sketch.constraint.coincident", json!({"a": format!("{lp}.end"), "b": pc}))?;
    // a tooth further round
    let lt = line(r, json!([[0.0, 0.0], [rp * tooth.cos(), rp * tooth.sin()]]))?;
    r.run("sketch.constraint.coincident", json!({"a": format!("{lt}.end"), "b": pc}))?;
    // to the base circle, where the line of action through the pitch point touches it
    let la = line(r, json!([[0.0, 0.0], [rb * pa.cos(), -rb * pa.sin()]]))?;
    r.run("sketch.constraint.coincident", json!({"a": format!("{la}.end"), "b": bc}))?;
    // the module, past the pitch point
    let lm = line(r, json!([format!("{lp}.end"), [rp + p.module, 0.0]]))?;
    r.run("sketch.constraint.collinear", json!({"a": lm, "b": lp}))?;

    let values: std::collections::HashMap<String, String> = construction_values(p, pn).into_iter().collect();
    let dim = |r: &mut R, key: &str, ents: Value, ty: Option<&str>| -> Result<(), String> {
        let name = pn(key);
        let mut a = json!({"entities": ents, "value": values[&name]});
        if let Some(t) = ty {
            a["type"] = json!(t);
        }
        let reply = r.run("sketch.dimension", a)?;
        if let Some(q) = reply.get("param").and_then(Value::as_str) {
            rename(r, q, &name)?;
        }
        Ok(())
    };
    dim(r, "module", json!([lm]), None)?;
    dim(r, "tooth_angle", json!([lp, lt]), Some("angle"))?;
    dim(r, "pressure_angle", json!([lp, la]), Some("angle"))?;
    if had_pitch {
        r.run("parameters.change", json!({"name": pn("pitch_r"), "expression": values[&pn("pitch_r")]}))?;
    } else {
        dim(r, "pitch_r", json!([pc]), Some("radius"))?;
    }
    dim(r, "base_r", json!([bc]), Some("radius"))?;
    dim(r, "tip_r", json!([tc]), Some("radius"))?;
    dim(r, "root_r", json!([rc]), Some("radius"))?;
    for k in CONSTRUCTION_KEYS {
        r.run("parameters.comment", json!({"name": pn(k), "comment": construction_comment(k, p, seed)}))?;
    }
    Ok(vec![pc, bc, tc, rc, lp, lt, la, lm])
}

/// The keys of the construction's sketch parameters, `<name>_<key>`.
const CONSTRUCTION_KEYS: [&str; 7] = ["module", "tooth_angle", "pressure_angle", "pitch_r", "base_r", "tip_r", "root_r"];

/// The schema default of a field, where the dialog starts before anything is filled in.
fn schema_default(field: &str) -> Option<Value> {
    Some(match field {
        "size_by" => json!("module"),
        "module" => json!(2),
        "pitch_diameter" => json!(40),
        "teeth" => json!(20),
        "face_width" => json!(10),
        "bore_diameter" | "profile_shift" | "inset" | "root_fillet_radius" => json!(0),
        "pressure_angle" => json!(20),
        "flank_tolerance" => json!(FLANK_TOLERANCE),
        "name" => json!("gear"),
        "helix_angle" => json!(0),
        "hand" => json!("right"),
        "plane" => json!("XY"),
        _ => return None,
    })
}

fn same(a: Option<&Value>, b: &Value) -> bool {
    match (a, b) {
        (Some(x), y) if x == y => true,
        (Some(x), y) => match (x.as_f64(), y.as_f64()) {
            (Some(p), Some(q)) => (p - q).abs() < 1e-12,
            _ => false,
        },
        (None, _) => true,
    }
}

/// The remembered gear picked in the dialog's *Gear to change* field: a curve or profile of its
/// sketch, or for `make-gear` its body.
fn picked_gear(values: &Value, entry: Entry, gears: &Map<String, Value>) -> Option<Value> {
    let items = values.get("gear")?.as_array()?;
    let mine = gears.iter().filter(|(_, g)| g.get("entry").and_then(Value::as_str) == Some(entry.id()));
    for (id, g) in mine {
        let name = g.get("name").and_then(Value::as_str).unwrap_or("");
        let hit = items.iter().any(|it| {
            it.get("sketch").map(key).as_deref() == Some(id.as_str())
                || (entry == Entry::MakeGear
                    && it.get("type").and_then(Value::as_str) == Some("body")
                    && it.get("name").and_then(Value::as_str) == Some(name))
        });
        if hit {
            return Some(g.clone());
        }
    }
    None
}

/// A gear name the design does not use yet: gear, gear2, gear3 ...
fn free_name<R: Runner>(r: &mut R) -> Option<String> {
    let doc = r
        .run("document.inspect", json!({"bodies": "names", "sketches": false, "timeline": "summary", "measure": false}))
        .ok()?;
    let mut taken: Vec<String> = named(&doc, "sketches").into_iter().map(|(n, _)| n).collect();
    taken.extend(named(&doc, "timeline").into_iter().map(|(n, _)| n));
    if let Some(b) = doc.get("bodies").and_then(Value::as_array) {
        taken.extend(b.iter().filter_map(|x| x.as_str().or_else(|| x.get("name")?.as_str()).map(String::from)));
    }
    let params: Vec<String> = param_list(r).ok()?.into_iter().map(|q| q.name).collect();
    (1..1000)
        .map(|i| if i == 1 { "gear".to_string() } else { format!("gear{i}") })
        .find(|n| {
            let prefix = format!("{n}_");
            ![n.clone(), format!("{n} profile"), format!("{n} outline"), format!("{n} bore")]
                .iter()
                .any(|t| taken.contains(t))
                && !params.iter().any(|q| q.starts_with(&prefix))
        })
}

/// The Run dialog's computed fields, from its current values.
/// * With a gear made by this entry picked in *Gear to change*, its remembered settings (and the face width, bore
///   and inset as they are now in the design, which may have been edited there) fill the fields,
///   so Run changes that gear in place.
/// * Otherwise `make-gear` proposes a name no gear uses yet.
/// * The size field not in use (module or pitch diameter) follows the other and the tooth count.
/// * The root fillet shows the standard radius for the gear until you type one.
/// * Hints give the gear's diameters and the largest inset.
///
/// The dialog never overwrites a field the user has typed in, whatever this returns.
pub fn dialog_patches<R: Runner>(r: &mut R, entry: &str, values: &Value) -> Value {
    let mut out = Map::new();
    let Some(entry) = Entry::from_id(entry) else {
        return Value::Object(out);
    };
    let mut eff = values.as_object().cloned().unwrap_or_default();
    let picked = values.get("gear").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
    let gears = if picked { stored_gears(r) } else { Map::new() };
    let mut fillet_given = false;
    if let Some(g) = picked_gear(values, entry, &gears) {
        let mut fill = g.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
        let name = g.get("name").and_then(Value::as_str).unwrap_or("gear").to_string();
        fill.insert("name".into(), json!(name));
        if entry == Entry::Outline {
            fill.remove("plane");
        }
        // what may have been changed in the design since, through the parameters
        if let Ok(ps) = param_list(r) {
            let get = |k: &str| ps.iter().find(|q| q.name == format!("{name}_{k}")).map(|q| q.value);
            if let Some(v) = get("face_width") {
                fill.insert("face_width".into(), json!(v));
            }
            if let Some(v) = get("bore_r") {
                if fill.get("bore_diameter").and_then(Value::as_f64).unwrap_or(0.0) > 0.0 {
                    fill.insert("bore_diameter".into(), json!(v * 2.0));
                }
            }
            if let Some(v) = get("inset") {
                fill.insert("inset".into(), json!(v));
            }
            // the sizes, as the sketch parameters hold them
            let teeth = get("tooth_angle").filter(|a| *a > 0.0).map(|a| (360.0 / a).round());
            if let Some(z) = teeth {
                fill.insert("teeth".into(), json!(z as u64));
            }
            if let Some(m) = get("module").filter(|m| *m > 0.0) {
                fill.insert("module".into(), json!(m));
                if let Some(z) = teeth {
                    fill.insert("pitch_diameter".into(), json!(m * z));
                }
            }
            if let Some(a) = get("pressure_angle") {
                fill.insert("pressure_angle".into(), json!(a));
            }
            if let Some(a) = get("helix_angle") {
                fill.insert("helix_angle".into(), json!(a));
            }
        }
        for (k, v) in fill {
            if k == "root_fillet_radius" && v.as_f64() == Some(0.0) {
                continue;
            }
            if k == "root_fillet_radius" {
                fillet_given = true;
            }
            // a field still at its schema default has not been touched: take the remembered value
            if schema_default(&k).is_some_and(|d| same(eff.get(&k), &d)) {
                eff.insert(k.clone(), v.clone());
            }
            out.insert(k, json!({"value": v}));
        }
    } else if entry == Entry::MakeGear {
        if let Some(n) = free_name(r) {
            if same(eff.get("name"), &json!("gear")) {
                eff.insert("name".into(), json!(n));
            }
            out.insert("name".into(), json!({"default": n, "value": n}));
        }
    }

    let eff = Value::Object(eff);
    let p = parse_params(&eff);
    if p.teeth == 0 || !(p.module.is_finite() && p.module > 0.0) {
        return Value::Object(out);
    }
    let d = gear::dims(&p);
    let round = |x: f64| (x * 1e6).round() / 1e6;
    // add to a field's patch, keeping what is there unless `over`
    let mut put = |field: &str, patch: Value, over: bool| {
        let o = out.entry(field.to_string()).or_insert_with(|| json!({}));
        if let (Some(o), Some(patch)) = (o.as_object_mut(), patch.as_object()) {
            for (k, v) in patch {
                if over || !o.contains_key(k) {
                    o.insert(k.clone(), v.clone());
                }
            }
        }
    };
    if p.by_pitch_diameter {
        put(
            "module",
            json!({"value": round(p.module), "hint": format!("pitch diameter / teeth = {:.4} mm", p.module)}),
            true,
        );
    } else {
        put(
            "pitch_diameter",
            json!({"value": round(d.pitch_d), "hint": format!("module x teeth = {:.4} mm", d.pitch_d)}),
            true,
        );
    }
    put(
        "teeth",
        json!({"hint": format!(
            "pitch {} mm, outer {} mm, root {} mm (diameters)",
            round(d.pitch_d), round(d.outer_d), round(d.root_d)
        )}),
        false,
    );
    match gear::standard_root_fillet(&p) {
        Ok(f) => {
            let f = round(f);
            let hint = if (f - round(0.3 * p.module)).abs() < 1e-9 {
                format!("standard: {f} mm (0.3 x module)")
            } else {
                format!("standard: {f} mm (0.3 x module would not fit the gap)")
            };
            // until a radius is typed (or remembered), the field shows the standard one
            let patch = if fillet_given {
                json!({"hint": hint})
            } else {
                json!({"value": f, "default": f, "hint": hint})
            };
            put("root_fillet_radius", patch, false);
        }
        Err(e) => put("root_fillet_radius", json!({"hint": e}), false),
    }
    put("inset", json!({"hint": format!("at most {} mm (0.2 x module)", round(0.2 * p.module))}), false);
    if entry == Entry::MakeGear {
        let helical = p.helix_deg > 0.0;
        let hint = if helical {
            // the face width that wraps one full tooth pitch (overlap ratio 1)
            let full = std::f64::consts::PI * p.module / p.helix_deg.to_radians().tan();
            format!(
                "overlap ratio {:.2}; 1 or more needs a face width of {:.1} mm. Module is in the gear's plane: a normal module mn is mn / cos(angle)",
                gear::overlap_ratio(&p),
                full
            )
        } else {
            "0: a spur gear".to_string()
        };
        put("helix_angle", json!({"hint": hint}), false);
        put("hand", json!({"enabled": helical}), false);
    }
    Value::Object(out)
}

#[cfg(target_arch = "wasm32")]
mod guest {
    wit_bindgen::generate!({ path: "wit", world: "command-dialog-plugin" });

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
            let Some(e) = Entry::from_id(&entry) else {
                return Err(PluginError::InvalidInput(FieldFailure {
                    field: "entry".into(),
                    reason: format!("unknown entry {entry}"),
                }));
            };
            let v: Value = serde_json::from_str(&params).unwrap_or(json!({}));
            let mut p = parse_params(&v);
            if e == Entry::Outline {
                // the outline has no bore and no face width: those belong to the features built on it
                p.bore = 0.0;
            }
            let o = parse_opts(e, &v);
            if let Err((field, reason)) = validate_input(&p, &o) {
                return Err(PluginError::InvalidInput(FieldFailure { field, reason }));
            }
            log::log(
                log::Level::Info,
                &format!("{}: gear {}, {} teeth, module {}", entry, o.name, p.teeth, p.module),
            );
            match build(&mut Host, &p, &o, &v) {
                Ok(v) => Ok(v.to_string()),
                // "<field>: why" names a field of the form: show it there
                Err(e) => match e.split_once(": ") {
                    Some((field, reason)) if schema_default(field).is_some() => {
                        Err(PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.into() }))
                    }
                    _ => Err(PluginError::Trap(e)),
                },
            }
        }
    }
    impl exports::craft::plugin::dialog_provider::Guest for Gears {
        fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
            let v: Value = serde_json::from_str(&values).unwrap_or(json!({}));
            Ok(dialog_patches(&mut Host, &entry, &v).to_string())
        }
    }
    export!(Gears);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers read commands from canned replies, as the host would in the dialog hook.
    struct Canned(Vec<(&'static str, Value)>);
    impl Runner for Canned {
        fn run(&mut self, command: &str, _args: Value) -> Result<Value, String> {
            self.0
                .iter()
                .find(|(c, _)| *c == command)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| format!("{command}: not available"))
        }
    }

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
        });
        let id = json!(2);
        // same tooth count: what it took last time
        assert_eq!(downstream_rebuild_ms(&doc, &id, Some(40.0), 40), 2000.0);
        // fewer teeth: no smaller than last time
        assert_eq!(downstream_rebuild_ms(&doc, &id, Some(40.0), 20), 2000.0);
        // twice the teeth: four times as long
        assert_eq!(downstream_rebuild_ms(&doc, &id, Some(40.0), 80), 8000.0);
        // no earlier tooth count known: taken as unchanged
        assert_eq!(downstream_rebuild_ms(&doc, &id, None, 80), 2000.0);
        assert_eq!(downstream_rebuild_ms(&doc, &json!(99), Some(40.0), 80), 0.0);
    }

    #[test]
    fn size_by_module_or_pitch_diameter() {
        let p = parse_params(&json!({"module": 1.5, "teeth": 30}));
        assert_eq!((p.module, p.by_pitch_diameter), (1.5, false));
        let p = parse_params(&json!({"size_by": "pitch_diameter", "module": 1.5, "pitch_diameter": 60, "teeth": 30}));
        assert_eq!((p.module, p.by_pitch_diameter), (2.0, true));
        let p = parse_params(&json!({"size_by": "module", "module": 1.5, "pitch_diameter": 60, "teeth": 30}));
        assert_eq!(p.module, 1.5);
        let p = parse_params(&json!({"pitch_diameter": 256, "teeth": 128}));
        assert_eq!((p.module, p.by_pitch_diameter), (2.0, true));
        let p = parse_params(&json!({"pitch_diameter": 40000, "teeth": 20}));
        assert_eq!(gear::validate(&p).unwrap_err().0, "pitch_diameter");
    }

    #[test]
    fn dialog_follows_the_size_in_use() {
        let mut none = Canned(vec![]);
        let by_m = dialog_patches(&mut none, "gear-outline", &json!({"size_by": "module", "module": 2, "pitch_diameter": 10, "teeth": 30}));
        assert_eq!(by_m["pitch_diameter"]["value"], json!(60.0));
        assert!(by_m.get("module").is_none());
        let by_d = dialog_patches(&mut none, "gear-outline", &json!({"size_by": "pitch_diameter", "module": 2, "pitch_diameter": 75, "teeth": 30}));
        assert_eq!(by_d["module"]["value"], json!(2.5));
        // the fillet shows the standard radius for that module, not 0
        assert_eq!(by_d["root_fillet_radius"]["value"], json!(0.75));
        assert!(by_d["root_fillet_radius"]["hint"].as_str().unwrap().contains("0.75"));
    }

    #[test]
    fn dialog_explains_the_helix() {
        let mut none = Canned(vec![]);
        let spur = dialog_patches(&mut none, "make-gear", &json!({"module": 2, "teeth": 40, "face_width": 10, "helix_angle": 0}));
        assert_eq!(spur["hand"]["enabled"], json!(false));
        let hel = dialog_patches(&mut none, "make-gear", &json!({"module": 2, "teeth": 40, "face_width": 10, "helix_angle": 20}));
        assert_eq!(hel["hand"]["enabled"], json!(true));
        let hint = hel["helix_angle"]["hint"].as_str().unwrap();
        // b tan(beta) / (pi m) = 10 tan 20 / 2 pi = 0.58; overlap 1 needs pi m / tan(beta) = 17.3 mm
        assert!(hint.contains("0.58") && hint.contains("17.3"), "{hint}");
        // the outline entry has no helix
        let outline = dialog_patches(&mut none, "gear-outline", &json!({"module": 2, "teeth": 40}));
        assert!(outline.get("helix_angle").is_none());
    }

    #[test]
    fn dialog_fills_in_the_selected_gear() {
        let stored = json!({"document": {"gears": {
            "4": {"entry": "make-gear", "name": "spur", "sketch": "spur profile",
                  "params": {"size_by": "module", "module": 1.5, "teeth": 33, "face_width": 8,
                             "bore_diameter": 6, "root_fillet_radius": 0, "inset": 0.1}},
            "7": {"entry": "gear-outline", "name": "pinion", "sketch": "pinion outline",
                  "params": {"size_by": "pitch_diameter", "pitch_diameter": 30, "teeth": 15, "root_fillet_radius": 0.5}},
        }}});
        let params = json!({"parameters": [
            {"name": "spur_face_width", "source": "feature", "value": 12.0, "used_by": []},
            {"name": "spur_bore_r", "source": "feature", "value": 4.0, "used_by": []},
        ]});
        let defaults = json!({"size_by": "module", "module": 2, "pitch_diameter": 40, "teeth": 20, "face_width": 10,
                              "bore_diameter": 0, "root_fillet_radius": 0, "inset": 0, "name": "gear"});
        // the body of a gear made by make-gear: its settings, with the face width and bore as edited since
        let mut r = Canned(vec![
            ("storage.get", stored.clone()),
            ("parameters.list", params.clone()),
        ]);
        let with = |pick: Value| {
            let mut v = defaults.clone();
            v["gear"] = json!([pick]);
            v
        };
        let out = dialog_patches(&mut r, "make-gear", &with(json!({"type": "body", "name": "spur"})));
        assert_eq!(out["name"]["value"], json!("spur"));
        assert_eq!(out["teeth"]["value"], json!(33));
        assert_eq!(out["face_width"]["value"], json!(12.0));
        assert_eq!(out["bore_diameter"]["value"], json!(8.0));
        assert_eq!(out["pitch_diameter"]["value"], json!(49.5));
        assert_eq!(out["root_fillet_radius"]["value"], json!(0.45));
        // a curve of an outline sketch, in the outline dialog: its own fillet radius
        let mut r = Canned(vec![
            ("storage.get", stored.clone()),
            ("parameters.list", params.clone()),
        ]);
        let out = dialog_patches(&mut r, "gear-outline", &with(json!({"type": "external_sketch_curve", "sketch": 7, "id": "a3"})));
        assert_eq!(out["name"]["value"], json!("pinion"));
        assert_eq!(out["module"]["value"], json!(2.0));
        assert_eq!(out["root_fillet_radius"]["value"], json!(0.5));
        // the outline's profile is not a make-gear gear: nothing filled in, a free name proposed
        let mut r = Canned(vec![
            ("storage.get", stored),
            ("parameters.list", params),
            ("document.inspect", json!({"sketches": [{"name": "gear profile", "id": 1}], "timeline": [], "bodies": ["gear"]})),
        ]);
        let out = dialog_patches(&mut r, "make-gear", &with(json!({"type": "profile", "sketch": 7, "index": 0})));
        assert_eq!(out["name"]["value"], json!("gear2"));
        assert!(out.get("teeth").unwrap().get("value").is_none());
    }

    #[test]
    fn remembered_fillet_follows_the_module_when_standard() {
        let v = json!({"module": 2, "teeth": 20, "root_fillet_radius": 0.6});
        assert_eq!(remembered_params(&parse_params(&v), &v)["root_fillet_radius"], json!(0.0));
        let v = json!({"module": 2, "teeth": 20, "root_fillet_radius": 0.9});
        assert_eq!(remembered_params(&parse_params(&v), &v)["root_fillet_radius"], json!(0.9));
    }

    #[test]
    fn construction_expressions() {
        let p = Params { module: 1.5, teeth: 128, shift: 0.2, pressure_angle_deg: 20.0, ..Params::default() };
        let pn = |k: &str| format!("g_{k}");
        let v: std::collections::HashMap<_, _> = construction_values(&p, &pn).into_iter().collect();
        assert_eq!(v["g_module"], "1.5 mm");
        assert_eq!(v["g_tooth_angle"], "360 deg / 128");
        assert_eq!(v["g_pitch_r"], "g_module * 180 deg / g_tooth_angle");
        assert_eq!(v["g_tip_r"], "g_pitch_r + 1.2 * g_module");
        assert_eq!(v["g_root_r"], "g_pitch_r - 1.05 * g_module");
        let p = Params { shift: 0.0, ..p };
        let v: std::collections::HashMap<_, _> = construction_values(&p, &pn).into_iter().collect();
        assert_eq!(v["g_tip_r"], "g_pitch_r + g_module");
        assert_eq!(num(0.1 + 0.2), "0.3");
    }

    #[test]
    fn redraw_keeps_the_pitch_circle() {
        let found = json!({
            "curves": [{"id": "a1"}, {"id": "c1"}, {"id": "c2"}],
            "points": [{"id": "origin"}, {"id": "c1.center"}, {"id": "c2.center"}, {"id": "c10.center"}],
            "constraints": [{"type": "radius", "c": 1, "param": "g_pitch_r"}, {"type": "radius", "c": 2}],
        });
        let keep = dimensioned_curve(&found, "g_pitch_r").unwrap();
        assert_eq!(keep, "c1");
        assert_eq!(sketch_contents(&found, &[keep]), vec!["a1", "c2", "c2.center", "c10.center"]);
    }

    #[test]
    fn fillet_inset_and_tolerance_are_read() {
        let p = parse_params(&json!({}));
        assert_eq!((p.root_fillet, p.inset, p.tolerance), (None, 0.0, FLANK_TOLERANCE));
        let p = parse_params(&json!({"root_fillet_radius": 0.8, "inset": 0.1, "flank_tolerance": 0.005}));
        assert_eq!((p.root_fillet, p.inset, p.tolerance), (Some(0.8), 0.1, 0.005));
        assert!(gear::validate(&p).is_ok());
        assert_eq!(gear::validate(&parse_params(&json!({"inset": 0.5}))).unwrap_err().0, "inset");
        assert_eq!(gear::validate(&parse_params(&json!({"root_fillet_radius": -1}))).unwrap_err().0, "root_fillet_radius");
    }

    #[test]
    fn names_are_checked() {
        let ok = |n: &str, pl: &str| {
            validate_opts(&Opts { entry: Entry::Outline, name: n.into(), plane: pl.into() }).is_ok()
        };
        assert!(ok("gear", "XY") && ok("pinion_2", "YZ") && ok("_g", "XZ"));
        assert!(!ok("2gear", "XY") && !ok("my gear", "XY") && !ok("", "XY") && !ok("g", "AB"));
    }
}
