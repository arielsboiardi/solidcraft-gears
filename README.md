![SolidCraft Gears: involute gear generator plugin](og-image.png)

# SolidCraft Gears

An involute spur and helical gear generator for [SolidCraft](https://github.com/tangency-labs/solidcraft). You give it a module, a tooth count and a face width; it draws the whole gear outline in a sketch and sweeps it up the axis (with a twist, for a helical gear), using ordinary SolidCraft commands. What lands in your design is a normal timeline (two sketches, a sweep and a bore), so you can open any of those features afterwards and change them. It is not a mesh.

I wrote the involute math myself from the textbook definitions, and it runs sandboxed as a WebAssembly plugin (`craft:plugin@0.1.0`, capability `commands@0.1`). It needs no files, no network and no clock.

## Install

You need a SolidCraft build that has the plugin host (the `commands@0.1` capability).

1. Download `solidcraft-gears-<version>.zip` from the [latest release](../../releases/latest).
2. Unzip it into SolidCraft's plugins folder, so you end up with a `solidcraft-gears` folder in it holding `plugin.json` and `plugin.wasm`:

| OS | Plugins folder |
|---|---|
| Windows | `%LOCALAPPDATA%\SolidCraft\plugins\` |
| macOS | `~/Library/Application Support/SolidCraft/plugins/` |
| Linux | `$XDG_DATA_HOME/solidcraft/plugins/` (usually `~/.local/share/solidcraft/plugins/`) |

3. Start SolidCraft. Preferences > Plugins lists it; listing never runs any code. Each run needs your approval of the exact package contents.

The release also has a `.sha256` file if you want to check the download.

## Use

The plugin has two entries: `make-gear` builds a finished spur or helical gear, and `gear-outline` (below) draws only the outline for you to build on. In the app both sit under one **Gears** button in the Model tab's Plugins group, as *Solid gear* and *Gear outline sketch*. All sizes are millimetres.

| Parameter | Default | Meaning |
|---|---|---|
| `gear` | none | *Gear to change*: a gear picked in the design (its body, or a curve or profile of its sketch); see *Changing a gear* |
| `name` | a free one | Names the gear's sketches (`<name> profile`, `<name> path`), sweep and body (`<name>`), bore (`<name> bore`) and parameters. The dialog proposes `gear`, `gear2` ... whichever is free |
| `size_by` | module | `module` or `pitch_diameter`: which of the two sizes the gear |
| `module` | 2 | Module m. Pitch diameter is m x z |
| `pitch_diameter` | 40 | Pitch diameter d, used with `size_by: "pitch_diameter"`; the module is d / z |
| `teeth` | 20 | Tooth count z, 8 to 200 |
| `face_width` | 10 | Gear thickness |
| `bore_diameter` | 0 | Centre hole; 0 means none |
| `pressure_angle` | 20 | Pressure angle in degrees, 10 to 30 |
| `profile_shift` | 0 | Profile shift coefficient x, -1 to 1 |
| `helix_angle` | 0 | Helix angle β in degrees, 0 to 45; 0 is a spur gear. See *Helical gears* below |
| `hand` | right | `right` or `left`: a right hand turns anticlockwise going up +Z, like a right-hand thread. Mating helical gears have opposite hands |
| `root_fillet_radius` | standard | Fillet between flank and root circle, mm. The dialog shows the standard radius for the gear (0.3 m, smaller where the gap is narrow) until you type one; 0 also means standard |
| `inset` | 0 | Offsets the whole profile inwards by this much (a clearance, for printing say), at most 0.2 m; see below |
| `flank_tolerance` | 0.001 | How close the flank arcs keep to the true involute, mm |

In the dialog, *Size by* picks which of module and pitch diameter you type; the other is greyed out and recomputed as you type, also when you change the tooth count. The tooth count shows the pitch, outer and root diameters it gives, the fillet field shows the standard radius as its value, and the inset field the largest inset for the module. The last three fields sit in a collapsible *Root and fit* section; *Helix angle* and *Hand* follow the face width, and *Hand* is greyed out while the angle is 0. From a script, give `size_by: "pitch_diameter"` with a pitch diameter; without it the module is used.

**Inset.** With an inset, the sketch keeps the true outline as construction geometry and the profile is its offset inwards: every tip, flank and root moves in by the inset, and the root fillets grow by it. The offset is an ordinary sketch offset whose dimension is the sketch parameter `<name>_inset`, so you can see the nominal gear and change the clearance afterwards, in the sketch or the parameters table.

The gear sits on the XY plane, centred on the origin, built up along +Z. The reply gives the pitch, base, outer and root diameters.

**Sweep and helical gears.** Every gear is the outline swept up +Z, a spur gear with no twist. A sweep with no twist makes exactly the body an extrude would (same volume, same faces), but the kernel builds it 25 to 45 % faster (SolidCraft 0.51), and a gear can change between spur and helical in place. The path is its own sketch, `<name> path` on YZ: a line up the axis whose length is `<name>_face_width`, with the helix beside it as a construction line of the same length at the angle `<name>_helix_angle` (the tooth's lean; at 0 it lies on the axis). The sweep's twist is `<name>_twist` = `<name>_face_width * tan(<name>_helix_angle) / <name>_pitch_r * 1 rad`, negative for a left hand, so changing the face width or helix angle in the parameters reshapes the gear without the plugin. A twisted sweep keeps the cross-section, so the helical gear has the spur gear's volume; at 200 teeth it builds in about 6.5 s.

- **Module:** it is measured in the gear's plane (the transverse module). Catalogues give helical gears a normal module m<sub>n</sub>, measured square to the teeth: enter m<sub>n</sub> / cos β.
- **Overlap:** the helix angle field shows the overlap ratio b tan β / (π m), how many tooth pitches a tooth wraps over the face width, and the face width that makes it 1. At 1 or more a tooth is always in contact along the face, but a thin gear needs a steep angle for it, and the axial thrust grows with tan β; 15 to 20° with an overlap below 1 is common.
- **Spur and helical:** set the helix angle to 0 or above, in the dialog or as `<name>_helix_angle`, and the same gear changes. A gear made before 0.7.0 is an extrude and stays spur: give a new name for a helical one.
- **Herringbone:** not an option of `make-gear`. Joining two opposite helical halves into one body is a single boolean that takes about 12 s at 80 teeth and more for larger gears, beyond what a plugin run may take. Build one from `gear-outline` (below).

**Parameters.** The plugin writes no user parameters. The gear's values are parameters of its own sketch and features, in the Parameters window under the sketch, each with a comment saying what it is:

| Parameter | Where | What |
|---|---|---|
| `<name>_module` | the module, laid off past the pitch point | Module. Its comment also gives the profile shift, root fillet and flank tolerance |
| `<name>_tooth_angle` | the angle between the line to the pitch point and the next tooth's | `360 deg / <teeth>`, so it shows the tooth count |
| `<name>_pressure_angle` | the angle between the line to the pitch point and the line to the base circle | Pressure angle |
| `<name>_pitch_r` | the pitch circle | `<name>_module * 180 deg / <name>_tooth_angle` (m z / 2) |
| `<name>_base_r` | the base circle | `<name>_pitch_r * cos(<name>_pressure_angle)` |
| `<name>_tip_r` | the tip circle | `<name>_pitch_r + (1 + x) * <name>_module` |
| `<name>_root_r` | the root circle | `<name>_pitch_r - (1.25 - x) * <name>_module` |
| `<name>_inset` | the sketch's offset | The inset, when there is one. Editing it changes the clearance |
| `<name>_face_width` | the path sketch (`make-gear`) | The face width; the bore's depth follows it |
| `<name>_bore_r` | the bore (`make-gear`) | The bore's radius |
| `<name>_helix_angle` | the path sketch (`make-gear`) | The helix angle β, 0 for a spur gear |
| `<name>_twist` | the sweep (`make-gear`) | The twist, worked out from the face width, helix angle and pitch radius |

Use them in your own expressions: a helical twist, a mating gear's centre distance (`a_pitch_r + b_pitch_r`), a feature placed at the root circle. The first seven record the gear and move only its construction geometry: the teeth are fixed curves, so to change the teeth run the plugin on the gear. Its dialog starts from these parameters, so a value edited in the Parameters window is what the dialog proposes. The root fillet carries a reference dimension, which shows its radius but drives nothing.

The sketch is fully constrained (no degrees of freedom left): the teeth are fixed, the construction circles and lines are held by the dimensions above, and the inset outline by its offset.

**Changing a gear.** Select the gear (its body, or a curve or profile of its sketch) and open the same command: *Gear to change* takes the selection and the form fills in that gear's settings, the face width, bore and inset as they are now in the design. Change what you like and Run: the gear is redrawn in place under its name, so its features, and the features you built on them, rebuild with the new gear. Running with the name of an existing gear does the same from a script; a script that passes `gear` gets that gear's remembered settings for the fields it leaves out. The settings are kept in the design (plugin storage), so this works after saving and reopening. To make a new gear from the form of an old one, give it a new name.

A feature you made on the gear's profile by clicking it in the sketch (an extrude, a sweep) holds that profile as the exact curves round it, and a redraw draws new curves. So before redrawing, the plugin switches such a feature to every profile of the sketch (the gear's sketch has one), which follows every redraw. It does this while those features are rolled back, so nothing rebuilds twice. References to single curves or edges (a sweep path along a tooth, an edge fillet) are not repointed and need reselecting.

From the command line, with a `solidcraft-cli` that has the plugin host:

```
solidcraft-cli run inspect.json --results        # [{"command":"plugin.inspect","params":{"path":"<plugins>/solidcraft-gears"}}]
solidcraft-cli run make.json --results --save gear.sc
```

where `make.json` is

```json
[{"command": "plugin.run", "params": {
  "path": "<plugins>/solidcraft-gears",
  "approval": "<the approval hash inspect gave you>",
  "entry": "make-gear",
  "params": {"module": 2, "teeth": 20, "face_width": 10, "bore_diameter": 6}}}]
```

## Gear outline: build the gear yourself

The second entry, `gear-outline`, only draws the gear's outline: the whole tooth ring as one closed profile, in a sketch named `<name> outline`, with the pitch, base, tip and root circles as construction geometry. You build on it however you like:

- **Spur:** extrude it.
- **Helical:** sweep it along a straight path with a twist (or let `make-gear` do it).
- **Herringbone:** two sweeps from the same outline, up with `+twist` and down with `-twist`, each over half the face width, then one join. Mating gears use opposite hands.

The sweeps are fast because there are no per-tooth booleans: one closed outline gives the whole ring in one feature.

*Gear outline sketch* runs as a long job: its dialog has no Preview box, because SolidCraft 0.50 previews only bodies and an outline is only a sketch, so a preview would redraw it on every change and show nothing. The run is a row in the operations panel at the bottom right, where you can cancel it.

| Parameter | Default | Meaning |
|---|---|---|
| `size_by`, `module`, `pitch_diameter` | module, 2, 40 | As for `make-gear`. For a helical gear this is the transverse module (normal module / cos β) |
| `teeth` | 20 | Tooth count z, 8 to 200 |
| `pressure_angle` | 20 | Pressure angle in degrees, 10 to 30 |
| `profile_shift` | 0 | Profile shift coefficient x, -1 to 1 |
| `gear` | none | *Gear to change*: a curve or profile of an outline sketch, to fill in its settings |
| `name` | gear | Names the sketch (`gear outline`) and prefixes the parameters |
| `plane` | XY | Plane of a new sketch; an existing one keeps its plane |
| `root_fillet_radius`, `inset`, `flank_tolerance` | 0, 0, 0.001 | As for `make-gear` |

The sketch parameters (`<name>_module`, `<name>_pitch_r`, `<name>_inset` and the rest) are as for `make-gear`. A helical twist over a face width b at helix angle β is, for example, `b * tan(beta) / gear_pitch_r * 1 rad`, and it follows the gear when you redraw it.

**Changing the gear.** Pick the outline in *Gear to change*, or run `gear-outline` again with the same `name` and new values. It does not make a new sketch: it opens the existing one, clears it and redraws it, keeping the pitch circle and its parameter (it deletes exactly what it drew last time, as remembered with the gear), so the extrude or sweeps you built on it rebuild with the new gear. Both entries redraw this way. A few things to know:

- The plugin owns that sketch and redraws its teeth on every run, so put a bore, keyway or spokes in a sketch or feature of their own (`<name>_root_r` and `<name>_pitch_r` help place them).
- The outline has no bore on purpose. A second region would make the features on it refer to its curves one by one, and those references break when the sketch is redrawn.
- A plugin may run for at most 30 s, and that includes rebuilding what comes after the sketch. When those features took long last time (more than about 15 s, scaled up when the tooth count grows), the plugin finishes the sketch without rebuilding them and says so in its reply (`rebuild_deferred`). Roll the timeline to the end to rebuild them. A herringbone joined from two 128-tooth sweeps takes this path.
- Features that pick individual faces or edges of the teeth (a tip chamfer, say) may not survive a change of tooth count.
- Designs made with 0.2 to 0.4 have user parameters `<name>_module`, `<name>_pitch_d` and so on. The next run deletes the unused ones; one that a feature uses is renamed `<name>_..._user` and set to follow the sketch (`<name>_pitch_d_user` becomes `2 * <name>_pitch_r`), so that feature keeps working.

Each flank is drawn as 3-point arcs through the involute, as many as it takes to stay within the flank tolerance of the true curve (by default 1 µm: one or two arcs for large gears, up to five for small ones). One tooth is drawn and then copied round the centre, doubling each time (1, 2, 4, 8 ... teeth), so 200 teeth take eight copies. The copies are plain geometry, not a sketch pattern: the plugin redraws the whole sketch whenever the gear changes, so pattern relations would only give the solver work (a pattern ties every point of every copy, 760 relations for 20 teeth) and slow down every rebuild of the sketch. The cap of 200 teeth comes from the host's limit on the size of a command reply, which a gear without a remembered drawing (one from 0.4 or earlier) needs, because its redraw reads the whole sketch back. `make-gear` on its own would go to about 500.

## Performance

`make-gear` used to build the gear the textbook-CAD way: a hub cylinder, one tooth wedge extruded onto it, a circular pattern of that tooth feature and the bore. Now it draws the whole outline in one sketch (one tooth copied round the centre, not patterned) and sweeps it up the axis once. The same gear (module 2, face width 10 mm, no bore) made both ways, headless `solidcraft-cli` (SolidCraft 0.51.1, Apple M5 Max), median of three fresh runs. *Create* is the plugin run; *rebuild* is the sum of the timeline features' build times, what a parameter change costs.

| Teeth | 0.1.1 wedge + pattern: create / rebuild | 0.7.0 outline + sweep: create / rebuild | Rebuild speed-up | Volume difference |
|---|---|---|---|---|
| 20 | 0.96 s / 0.80 s | 0.56 s / 0.36 s | 2.2× | +0.35 mm³ (0.003 %) |
| 40 | 1.80 s / 1.54 s | 0.94 s / 0.65 s | 2.4× | +0.46 mm³ |
| 60 | 2.85 s / 2.47 s | 1.26 s / 0.92 s | 2.7× | +0.55 mm³ |
| 80 | 4.54 s / 4.03 s | 1.54 s / 1.04 s | 3.9× | +0.40 mm³ |
| 128 | (over the 80 cap) | 3.42 s / 2.54 s | | |
| 200 | (over the 80 cap) | 5.65 s / 4.29 s | | |

- **No boolean per tooth.** The pattern of tooth features grows faster than linearly, because each tooth is a boolean on a body that keeps gaining faces; one feature of the whole outline grows about linearly, and it goes on to 200 teeth.
- **Copies, not sketch patterns.** Copying the tooth instead of patterning it (0.3.0 used sketch patterns) took the sketch itself from 0.8 s to 20 ms at 200 teeth.
- **A sweep, not an extrude.** A sweep with no twist makes exactly the body an extrude would (same volume, same faces), but the kernel's sweep is 25 to 45 % faster than its extrude on this outline (at 80 teeth, 1.07 s against 1.75 s of rebuild), and it lets a gear turn helical in place.
- **Helical gears.** A twisted sweep of the outline takes about 2.9 s at 80 teeth and 6.5 s at 200. Made as one twisted tooth sweep plus a feature pattern, an 80-tooth helical gear took about 45 s (SolidCraft 0.49.1).
- **Arcs, not splines.** Each flank is one to five arcs within `flank_tolerance` of the involute, so the gear has more faces than the spline flanks of 0.1.1 (642 against 482 at 80 teeth). Arcs sweep into cylindrical faces, which the kernel handles far faster: the same outline with one spline per flank had fewer faces but took about 30 % longer to extrude and twice as long to sweep with a twist. A looser `flank_tolerance` gives fewer arcs.

To repeat the table, with an unpacked 0.1.1 release as the baseline:

```
SOLIDCRAFT_CLI=/path/to/solidcraft-cli python3 tests/bench.py [package-dir] [runs] [baseline-package-dir]
```

## What it builds

- Standard full-depth teeth: addendum 1 m, dedendum 1.25 m, so with no shift the outer diameter is m (z + 2) and the root diameter m (z - 2.5).
- Profile shift x moves the cutter: outer diameter m (z + 2 + 2x), root diameter m (z - 2.5 + 2x), and the tooth thickness on the pitch circle becomes m (pi/2 + 2 x tan a).
- Each flank is an involute of the base circle (radius m z cos a / 2), drawn as 3-point arcs through points computed exactly from the involute equations, as many arcs as it takes to stay within 1 µm of the true curve. Below the base circle (small tooth counts) the flank continues radially.
- The root fillet is a circle tangent to both the root circle and the flank, of the radius you give or by default 0.3 m. It is an approximation of the true trochoidal root a hob would cut. The default shrinks on its own if the gap is too narrow; a radius you give that does not fit is refused, with the largest that does.
- The whole gear is one closed outline in one sketch (one tooth copied round the centre), swept up the axis once (with a twist for a helical gear). With an inset, that outline is construction and the profile is its offset. There is no boolean per tooth, so the build grows about linearly with the tooth count (see Performance).

Not modelled: undercut for very small tooth counts (hence the minimum of 8), backlash, bevel teeth and tip relief. Herringbone gears are built by hand on `gear-outline` (below).

## Tests

`cargo test` checks the math (diameters, tooth thickness at the pitch circle, that the profile closes up). `tests/cli_test.py` runs the built plugin through `solidcraft-cli`, saves each design, and measures the result: one closed solid, the tooth count from the number of tip faces, the outer diameter from the largest cylinder, the bore, the face width, and the pitch diameter by cutting a thin ring around d = m z out of the gear and checking that the teeth fill the share of it that the tooth thickness says they should (half, with no shift). A helical case checks that the gear has the spur gear's volume, its twist and hand, its fully constrained sketches, that a spur gear is a sweep with no twist, a change of angle, hand, face width and tooth count in place, and the change back to spur.

`tests/outline_test.py` does the same for `gear-outline`: it draws an outline, extrudes it, measures the gear (tooth count, tip diameter, the share of the pitch ring the teeth fill), then runs the entry again with another tooth count and checks that the same extrude now gives the new gear, that the timeline is unchanged and that the parameters followed. It also builds the herringbone (two twisted sweeps and a join) at 80 teeth, redraws it at 128 and checks the rebuilt gear. Further cases cover sizing by pitch diameter, a root fillet of a given radius, the sketch parameters (module, tooth and pressure angles, pitch, base, tip and root radii) and the fillet's reference dimension (and no user parameters), `make-gear` with all the options and then changed in place by name (same features, bore suppressed, settings remembered), and the inset: tips and roots moved in by it, the true outline kept as construction, the offset following `gear_inset`, and a redraw with another inset and with none.

```
./build.sh
SOLIDCRAFT_CLI=/path/to/solidcraft-cli python3 tests/cli_test.py
SOLIDCRAFT_CLI=/path/to/solidcraft-cli python3 tests/outline_test.py
```

## Build

You need Rust with the `wasm32-unknown-unknown` target and [`wasm-tools`](https://github.com/bytecodealliance/wasm-tools). `./build.sh` builds the core module, wraps it as a component and leaves the package in `dist/solidcraft-gears/`. The WIT in `wit/` is a copy of SolidCraft's `craft:plugin@0.1.0`.

## Releases

Pushing a tag like `v0.1.0` runs `.github/workflows/release.yml`, which builds the plugin and attaches `solidcraft-gears-0.1.0.zip` and `solidcraft-gears-0.1.0.zip.sha256` to a GitHub release. The version in `Cargo.toml` and `plugin.json` has to match the tag.

## License

MIT, see [LICENSE](LICENSE).
