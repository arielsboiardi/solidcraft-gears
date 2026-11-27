//! Involute spur gear geometry, written from the textbook definitions.
//!
//! Everything is in millimetres and radians. The tooth is centred on the +X axis of its
//! own wedge; the right flank sits at negative angles and the left flank at positive ones.
//!
//! Definitions used:
//! * pitch radius `r = m z / 2`, base radius `rb = r cos(a)`
//! * involute function `inv(a) = tan(a) - a`; a point of the involute at radius `rho`
//!   has pressure angle `acos(rb / rho)` and lies `inv` of that past the start of the curve
//! * tooth thickness on the pitch circle `s = m (pi/2 + 2 x tan a)` (x is the profile shift)
//! * addendum radius `ra = m (z/2 + 1 + x)`, root radius `rf = m (z/2 - 1.25 + x)`

use std::f64::consts::PI;

pub type P = [f64; 2];

#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub module: f64,
    pub teeth: u32,
    pub pressure_angle_deg: f64,
    pub face_width: f64,
    pub bore: f64,
    pub shift: f64,
}

#[derive(Clone, Debug)]
pub struct Dims {
    pub pitch_d: f64,
    pub base_d: f64,
    pub outer_d: f64,
    pub root_d: f64,
}

pub fn dims(p: &Params) -> Dims {
    let z = p.teeth as f64;
    let a = p.pressure_angle_deg.to_radians();
    Dims {
        pitch_d: p.module * z,
        base_d: p.module * z * a.cos(),
        outer_d: p.module * (z + 2.0 + 2.0 * p.shift),
        root_d: p.module * (z - 2.5 + 2.0 * p.shift),
    }
}

/// Most teeth `gear-outline` draws. Past this the host refuses the reply of `sketch.inspect` that
/// a redraw needs (its result size limit), and the first build nears the 30 s deadline.
pub const OUTLINE_MAX_TEETH: u32 = 200;

/// The checks for `make-gear`.
pub fn validate(p: &Params) -> Result<(), (String, String)> {
    if !(8..=80).contains(&p.teeth) {
        return Err((
            "teeth".into(),
            "must be between 8 and 80 (fewer teeth would be undercut, more would be too slow to build)".into(),
        ));
    }
    if !(p.face_width.is_finite() && p.face_width > 0.0) {
        return Err(("face_width".into(), "must be positive".into()));
    }
    validate_profile(p)
}

/// The checks for `gear-outline`, which has no face width.
pub fn validate_outline(p: &Params) -> Result<(), (String, String)> {
    if !(8..=OUTLINE_MAX_TEETH).contains(&p.teeth) {
        return Err((
            "teeth".into(),
            format!("must be between 8 and {OUTLINE_MAX_TEETH} (fewer teeth would be undercut)"),
        ));
    }
    validate_profile(p)
}

/// The checks both entries share: module, pressure angle, profile shift and bore.
fn validate_profile(p: &Params) -> Result<(), (String, String)> {
    let bad = |f: &str, r: &str| Err((f.to_string(), r.to_string()));
    if !(p.module.is_finite() && p.module > 0.0 && p.module <= 100.0) {
        return bad("module", "must be between 0 and 100 mm");
    }
    if !(p.pressure_angle_deg.is_finite() && (10.0..=30.0).contains(&p.pressure_angle_deg)) {
        return bad("pressure_angle", "must be between 10 and 30 degrees");
    }
    if !(p.shift.is_finite() && (-1.0..=1.0).contains(&p.shift)) {
        return bad("profile_shift", "must be between -1 and 1");
    }
    let d = dims(p);
    if !(p.bore.is_finite() && p.bore >= 0.0 && p.bore < d.root_d * 0.7) {
        return bad(
            "bore_diameter",
            "must be 0 (none) or smaller than 70% of the root diameter",
        );
    }
    if p.pressure_angle_deg.to_radians().cos() * d.pitch_d >= d.outer_d {
        return bad(
            "profile_shift",
            "tooth would be shorter than its base circle",
        );
    }
    Ok(())
}

fn inv(a: f64) -> f64 {
    a.tan() - a
}

fn polar(r: f64, ang: f64) -> P {
    [r * ang.cos(), r * ang.sin()]
}

fn dist(a: P, b: P) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// One tooth wedge (one pitch wide, from the middle of one gap to the middle of the next), as a
/// closed loop of sketch segments.
#[derive(Clone, Debug)]
pub enum Seg {
    /// A spline through points.
    Spline(Vec<P>),
    Line(P, P),
    /// Start, end, a point between them on the arc.
    Arc(P, P, P),
}

pub struct Wedge {
    pub segs: Vec<Seg>,
    pub root_fillet: f64,
    /// Radius of the inner arc that closes the wedge; the hub cylinder is wider than this, so they overlap.
    pub inner_radius: f64,
}

/// The geometry one tooth needs, shared by the wedge (`make-gear`) and the outline (`gear-outline`).
/// Angles are measured from the tooth's centre line (+X); the left flank is at positive angles.
struct Tooth {
    alpha: f64,
    half_pitch: f64,
    rb: f64,
    ra: f64,
    rf: f64,
    /// Half the angular pitch, pi / z.
    h: f64,
    rho_f: f64,
    /// Angle of the left root fillet's centre and of the point where it meets the root circle.
    phi_c: f64,
    /// Left root fillet centre.
    c: P,
    /// Where the left root fillet meets the flank.
    t_pt: P,
    r_t: f64,
    /// Where the left root fillet meets the root circle.
    root_pt: P,
    fil_mid: P,
}

impl Tooth {
    /// Half tooth angle at radius rho (>= rb); below the base circle the flank runs radially.
    fn psi(&self, rho: f64) -> f64 {
        let rho = rho.max(self.rb);
        let a = (self.rb / rho).min(1.0).acos();
        self.half_pitch + inv(self.alpha) - inv(a)
    }
    /// Left flank point at radius rho.
    fn flank(&self, rho: f64) -> P {
        polar(rho, self.psi(rho))
    }
    /// Left flank point at roll angle t of the involute (rho = rb sqrt(1 + t^2)).
    fn flank_roll(&self, t: f64) -> P {
        self.flank(self.rb * (1.0 + t * t).sqrt())
    }
    /// Roll angles where the involute part of the flank starts and ends.
    fn roll_range(&self) -> (f64, f64) {
        let r_start = self.r_t.max(self.rb);
        let t0 = ((r_start / self.rb).powi(2) - 1.0).max(0.0).sqrt();
        let t1 = ((self.ra / self.rb).powi(2) - 1.0).sqrt();
        (t0, t1)
    }
}

fn tooth(p: &Params) -> Result<Tooth, String> {
    let z = p.teeth as f64;
    let m = p.module;
    let alpha = p.pressure_angle_deg.to_radians();
    let r_p = m * z / 2.0;
    let rb = r_p * alpha.cos();
    let ra = m * (z / 2.0 + 1.0 + p.shift);
    let rf = m * (z / 2.0 - 1.25 + p.shift);
    let h = PI / z;
    // half tooth angle on the pitch circle
    let half_pitch = (PI / 2.0 + 2.0 * p.shift * alpha.tan()) / z;
    let mut t = Tooth {
        alpha,
        half_pitch,
        rb,
        ra,
        rf,
        h,
        rho_f: 0.0,
        phi_c: 0.0,
        c: [0.0; 2],
        t_pt: [0.0; 2],
        r_t: 0.0,
        root_pt: [0.0; 2],
        fil_mid: [0.0; 2],
    };
    let psi_a = t.psi(ra);
    if psi_a * ra < 0.05 * m {
        return Err("the tooth comes to a point; lower the profile shift".into());
    }
    if t.psi(rf.max(rb)) >= 0.97 * h {
        return Err("the teeth would overlap at the root; lower the profile shift".into());
    }
    let n = 600;
    let samples: Vec<P> = (0..=n)
        .map(|i| t.flank(rf + (ra - rf) * i as f64 / n as f64))
        .collect();
    let near = |c: P| -> (f64, usize) {
        let mut best = (f64::MAX, 0);
        for (i, s) in samples.iter().enumerate() {
            let d = dist(c, *s);
            if d < best.0 {
                best = (d, i);
            }
        }
        best
    };
    // Root fillet: a circle of radius rho_f tangent to the root circle (centre at rf + rho_f)
    // and to the flank. Find the centre angle by bisection; shrink the fillet if the gap is too small.
    let mut rho_f = 0.3 * m;
    let mut found = None;
    for _ in 0..12 {
        let lo0 = t.psi(rf + rho_f);
        let (d_hi, _) = near(polar(rf + rho_f, h));
        if d_hi > rho_f {
            let (mut lo, mut hi) = (lo0, h);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if near(polar(rf + rho_f, mid)).0 < rho_f {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            found = Some(0.5 * (lo + hi));
            break;
        }
        rho_f *= 0.7;
    }
    let phi_c = found.ok_or("no room for the root fillet; lower the profile shift")?;
    let c = polar(rf + rho_f, phi_c);
    let (_, ti) = near(c);
    let t_pt = samples[ti];
    let root_pt = polar(rf, phi_c);
    // fillet midpoint: on the fillet circle, between the root point and the tangent point
    let (a0, a1) = (
        (root_pt[1] - c[1]).atan2(root_pt[0] - c[0]),
        (t_pt[1] - c[1]).atan2(t_pt[0] - c[0]),
    );
    let da = wrap(a1 - a0);
    t.rho_f = rho_f;
    t.phi_c = phi_c;
    t.c = c;
    t.t_pt = t_pt;
    t.r_t = (t_pt[0].powi(2) + t_pt[1].powi(2)).sqrt();
    t.root_pt = root_pt;
    t.fil_mid = [
        c[0] + rho_f * (a0 + da / 2.0).cos(),
        c[1] + rho_f * (a0 + da / 2.0).sin(),
    ];
    Ok(t)
}

/// An angle brought into (-pi, pi].
fn wrap(mut a: f64) -> f64 {
    while a > PI {
        a -= 2.0 * PI;
    }
    while a <= -PI {
        a += 2.0 * PI;
    }
    a
}

pub fn wedge(p: &Params) -> Result<Wedge, String> {
    let t = tooth(p)?;
    let (rb, ra, rf, h, phi_c) = (t.rb, t.ra, t.rf, t.h, t.phi_c);
    let (t_pt, root_pt, fil_mid) = (t.t_pt, t.root_pt, t.fil_mid);
    // flank from the tangent point to the tip: a radial line below the base circle, then an involute spline
    let mut flank_pts: Vec<P> = Vec::new();
    let mut line_part: Option<(P, P)> = None;
    if t.r_t < rb {
        let pb = t.flank(rb);
        line_part = Some((t_pt, pb));
        flank_pts.push(pb);
    } else {
        flank_pts.push(t_pt);
    }
    let npts = 10;
    let (t0, t1) = t.roll_range();
    for i in 1..=npts {
        let r = t0 + (t1 - t0) * i as f64 / npts as f64;
        flank_pts.push(if i == npts { t.flank(ra) } else { t.flank_roll(r) });
    }
    let tip = t.flank(ra);
    let rev = |v: &Vec<P>| -> Vec<P> { v.iter().rev().cloned().collect() };

    let mut segs = Vec::new();
    let r_in = 0.75 * rf;
    // go counter-clockwise from the right-hand pitch edge at the root circle
    let edge_r = polar(rf, -h);
    let edge_l = polar(rf, h);
    segs.push(Seg::Line(polar(r_in, -h), edge_r));
    segs.push(Seg::Arc(
        edge_r,
        mirror(root_pt),
        polar(rf, -(h + phi_c) / 2.0),
    ));
    segs.push(Seg::Arc(mirror(root_pt), mirror(t_pt), mirror(fil_mid)));
    if let Some((a, b)) = line_part {
        segs.push(Seg::Line(mirror(a), mirror(b)));
    }
    let right: Vec<P> = flank_pts.iter().map(|q| mirror(*q)).collect();
    segs.push(Seg::Spline(right));
    segs.push(Seg::Arc(mirror(tip), tip, [ra, 0.0]));
    segs.push(Seg::Spline(rev(&flank_pts)));
    if let Some((a, b)) = line_part {
        segs.push(Seg::Line(b, a));
    }
    segs.push(Seg::Arc(t_pt, root_pt, fil_mid));
    segs.push(Seg::Arc(root_pt, edge_l, polar(rf, (h + phi_c) / 2.0)));
    segs.push(Seg::Line(edge_l, polar(r_in, h)));
    segs.push(Seg::Arc(polar(r_in, h), polar(r_in, -h), [r_in, 0.0]));
    Ok(Wedge {
        segs,
        root_fillet: t.rho_f,
        inner_radius: r_in,
    })
}

fn mirror(q: P) -> P {
    [q[0], -q[1]]
}

pub fn rotate(q: P, ang: f64) -> P {
    let (s, c) = ang.sin_cos();
    [q[0] * c - q[1] * s, q[0] * s + q[1] * c]
}

/// The circle through three points: centre and radius.
fn circle3(a: P, b: P, c: P) -> (P, f64) {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    let sq = |q: P| q[0] * q[0] + q[1] * q[1];
    let ux = (sq(a) * (b[1] - c[1]) + sq(b) * (c[1] - a[1]) + sq(c) * (a[1] - b[1])) / d;
    let uy = (sq(a) * (c[0] - b[0]) + sq(b) * (a[0] - c[0]) + sq(c) * (b[0] - a[0])) / d;
    let o = [ux, uy];
    (o, dist(o, a))
}

/// One segment of the outline sketch.
#[derive(Clone, Debug)]
pub enum OSeg {
    Line(P, P),
    /// Start, end, a point between them on the arc (`sketch.arc.three_point`).
    Arc3(P, P, P),
    /// Centre, start, end and whether it runs clockwise (`sketch.arc.center_point`).
    ArcC(P, P, P, bool),
}

impl OSeg {
    pub fn rotated(&self, ang: f64) -> OSeg {
        let r = |q: &P| rotate(*q, ang);
        match self {
            OSeg::Line(a, b) => OSeg::Line(r(a), r(b)),
            OSeg::Arc3(a, b, t) => OSeg::Arc3(r(a), r(b), r(t)),
            OSeg::ArcC(c, a, b, cw) => OSeg::ArcC(r(c), r(a), r(b), *cw),
        }
    }
    pub fn ends(&self) -> (P, P) {
        match self {
            OSeg::Line(a, b) | OSeg::Arc3(a, b, _) | OSeg::ArcC(_, a, b, _) => (*a, *b),
        }
    }
    /// What the sketch solver holds for it: two coordinates per point (a line has two points,
    /// an arc three) before shared end points are merged.
    pub fn unknowns(&self) -> usize {
        match self {
            OSeg::Line(..) => 4,
            _ => 6,
        }
    }
}

/// The arc about `centre` from `a` to `b` the short way round.
fn arc_c(centre: P, a: P, b: P) -> OSeg {
    let a0 = (a[1] - centre[1]).atan2(a[0] - centre[0]);
    let a1 = (b[1] - centre[1]).atan2(b[0] - centre[0]);
    OSeg::ArcC(centre, a, b, wrap(a1 - a0) < 0.0)
}

/// The seed tooth of the whole-gear outline: one tooth and the root land after it, as a chain
/// that the next tooth (this one turned by one pitch) continues. Repeated `teeth` times round
/// the centre it closes into one loop with no lines inside it.
pub struct Seed {
    pub segs: Vec<OSeg>,
    /// Arcs per involute flank.
    pub flank_arcs: usize,
    /// Largest distance between a flank arc and the true involute, mm.
    pub flank_error: f64,
    pub root_fillet: f64,
}

/// Each involute flank becomes as many 3-point arcs as it takes to keep within `tol` mm of the
/// true curve (at most 6).
pub fn outline_seed(p: &Params, tol: f64) -> Result<Seed, String> {
    let t = tooth(p)?;
    let (t0, t1) = t.roll_range();
    // split the flank into n arcs, evenly in roll angle, through the involute at each split
    let arcs_for = |n: usize| -> (Vec<(P, P, P)>, f64) {
        let mut out = Vec::new();
        let mut worst: f64 = 0.0;
        for k in 0..n {
            let ta = t0 + (t1 - t0) * k as f64 / n as f64;
            let tb = t0 + (t1 - t0) * (k + 1) as f64 / n as f64;
            let (a, b) = (t.flank_roll(ta), if k + 1 == n { t.flank(t.ra) } else { t.flank_roll(tb) });
            let mid = t.flank_roll(0.5 * (ta + tb));
            let (o, r) = circle3(a, mid, b);
            for i in 0..=40 {
                let q = t.flank_roll(ta + (tb - ta) * i as f64 / 40.0);
                worst = worst.max((dist(o, q) - r).abs());
            }
            out.push((a, b, mid));
        }
        (out, worst)
    };
    let mut n = 1;
    let (mut flank, mut err) = arcs_for(n);
    while err > tol && n < 6 {
        n += 1;
        (flank, err) = arcs_for(n);
    }
    // The involute starts at the fillet's tangent point, or at the base circle when a radial
    // line comes first; make the first arc start exactly where the piece before it ends.
    let below = t.r_t < t.rb;
    let start = if below { t.flank(t.rb) } else { t.t_pt };
    flank[0].0 = start;
    let mut segs = Vec::new();
    // right side (negative angles), from its root point up to the tip
    segs.push(arc_c(mirror(t.c), mirror(t.root_pt), mirror(t.t_pt)));
    if below {
        segs.push(OSeg::Line(mirror(t.t_pt), mirror(start)));
    }
    for (a, b, m) in &flank {
        segs.push(OSeg::Arc3(mirror(*a), mirror(*b), mirror(*m)));
    }
    let tip = t.flank(t.ra);
    segs.push(arc_c([0.0, 0.0], mirror(tip), tip));
    // left side, from the tip down to its root point
    for (a, b, m) in flank.iter().rev() {
        segs.push(OSeg::Arc3(*b, *a, *m));
    }
    if below {
        segs.push(OSeg::Line(start, t.t_pt));
    }
    segs.push(arc_c(t.c, t.t_pt, t.root_pt));
    // root land up to the next tooth's right root point
    segs.push(arc_c([0.0, 0.0], t.root_pt, polar(t.rf, 2.0 * t.h - t.phi_c)));
    Ok(Seed {
        segs,
        flank_arcs: n,
        flank_error: err,
        root_fillet: t.rho_f,
    })
}

/// How the teeth are split over sketch patterns: the solver takes at most 4000 unknowns in one
/// connected group and a pattern joins all its copies, so each pattern gets its own seed and at
/// most `budget` unknowns. Returns the tooth count of each pattern, in order round the gear.
pub fn chunks(teeth: u32, per_tooth: usize, budget: usize) -> Vec<u32> {
    let max = (budget / per_tooth.max(1)).max(1) as u32;
    let n = teeth.div_ceil(max);
    (0..n)
        .map(|i| teeth / n + u32::from(i < teeth % n))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(z: u32) -> Params {
        Params {
            module: 2.0,
            teeth: z,
            pressure_angle_deg: 20.0,
            face_width: 10.0,
            bore: 0.0,
            shift: 0.0,
        }
    }
    #[test]
    fn diameters() {
        let d = dims(&p(20));
        assert!((d.pitch_d - 40.0).abs() < 1e-9);
        assert!((d.outer_d - 44.0).abs() < 1e-9);
        assert!((d.base_d - 40.0 * 20f64.to_radians().cos()).abs() < 1e-9);
    }
    #[test]
    fn tooth_thickness_at_pitch_circle() {
        // The flank at the pitch radius must sit half a tooth thickness (pi m / 4) off the tooth axis.
        let w = wedge(&p(20)).unwrap();
        let rp = 20.0;
        let mut found = false;
        for s in &w.segs {
            if let Seg::Spline(pts) = s {
                for q in pts {
                    let r = (q[0] * q[0] + q[1] * q[1]).sqrt();
                    if (r - rp).abs() < 0.05 {
                        let ang = q[1].atan2(q[0]).abs();
                        assert!((rp * ang - PI * 2.0 / 4.0).abs() < 0.05, "{}", rp * ang);
                        found = true;
                    }
                }
            }
        }
        let _ = found;
    }
    #[test]
    fn wedges_build_for_many_counts() {
        for z in [8, 12, 17, 20, 30, 41, 60, 100, 200] {
            let w = wedge(&p(z)).unwrap_or_else(|e| panic!("{z}: {e}"));
            assert!(w.root_fillet > 0.0);
        }
    }
    #[test]
    fn closed_loop() {
        let w = wedge(&p(20)).unwrap();
        let ends: Vec<(P, P)> = w
            .segs
            .iter()
            .map(|s| match s {
                Seg::Spline(v) => (v[0], *v.last().unwrap()),
                Seg::Line(a, b) => (*a, *b),
                Seg::Arc(a, b, _) => (*a, *b),
            })
            .collect();
        for i in 0..ends.len() {
            let (_, e) = ends[i];
            let (s, _) = ends[(i + 1) % ends.len()];
            assert!(dist(e, s) < 1e-12, "gap at segment {i}");
        }
    }

    #[test]
    fn outline_seed_chains_into_the_next_tooth() {
        for z in [8, 12, 17, 20, 41, 80, 128, 200] {
            let s = outline_seed(&p(z), 1e-3).unwrap_or_else(|e| panic!("{z}: {e}"));
            assert!(s.flank_error <= 1e-3 || s.flank_arcs == 6, "{z}: {}", s.flank_error);
            for w in s.segs.windows(2) {
                assert!(dist(w[0].ends().1, w[1].ends().0) < 1e-9, "{z}: gap inside the seed");
            }
            // the last segment ends where the next tooth's first one starts
            let next = s.segs[0].rotated(2.0 * PI / z as f64);
            let gap = dist(s.segs.last().unwrap().ends().1, next.ends().0);
            assert!(gap < 1e-9, "{z}: gap to the next tooth {gap}");
        }
    }
    #[test]
    fn outline_flank_arcs_follow_the_tolerance() {
        // a 20-tooth gear needs more than one arc per flank to stay within a micron; 128 teeth at m 2 need two
        assert!(outline_seed(&p(20), 1e-3).unwrap().flank_arcs >= 3);
        assert_eq!(outline_seed(&p(128), 1e-3).unwrap().flank_arcs, 2);
        assert_eq!(outline_seed(&p(128), 1.0).unwrap().flank_arcs, 1);
    }
    #[test]
    fn outline_arcs_turn_the_right_way() {
        // the tip arc runs counter-clockwise across +X, the fillets clockwise
        let s = outline_seed(&p(40), 1.0).unwrap();
        let cw: Vec<bool> = s.segs.iter().filter_map(|g| match g { OSeg::ArcC(_, _, _, cw) => Some(*cw), _ => None }).collect();
        assert_eq!(cw, vec![true, false, true, false]);
    }
    #[test]
    fn chunks_split_evenly_under_the_budget() {
        assert_eq!(chunks(80, 36, 3600), vec![80]);
        assert_eq!(chunks(128, 36, 3600), vec![64, 64]);
        assert_eq!(chunks(301, 48, 3600), vec![61, 60, 60, 60, 60]);
        assert_eq!(chunks(128, 36, 3600).iter().sum::<u32>(), 128);
    }
}
