---
name: harness-design
description: Design, validate, and produce manufacturing drawings, BOMs and a simplified 3D model for wire harnesses (twisted groups, shields and drain wires, multi-core jacketed cables, splices and T/Y branches including 45-degree legs, labels and sourcing) with the `harness` engine (YAML sources, `harness` CLI or `harness` MCP tools, CADCraft 2D drawings, SolidCraft 3D). Use when asked to design a cable/harness, choose connectors and wires, compute cut lengths, generate wire lists/BOMs, 1:1 nailboard drawings or a simplified 3D layout, or revise an existing harness project.
---

# Designing a wire harness with `harness`

The project is defined by `harness.yaml` (connectors, cables, routes, wires) plus a part
library (`library/library.yaml`, or the embedded seed library). **You edit the YAML; the
engine validates it and generates all drawings and CSV.** Never edit `out/`.

## Tools available

If the harness MCP server is connected, use its tools:

| Tool | Use |
|---|---|
| `harness_parts` | List library parts: `kind` = `connectors`, `wires`, `terminals`, `seals`, `coverings`, `shields`, `labels`, `cables`; optional `query` |
| `harness_check` | Validate; returns diagnostics and sets `isError` when errors exist |
| `harness_inspect` | Resolved connectors, splices, cables, wires, route/developed/cut lengths, shield/drain and twist figures, bundle/bend numbers |
| `harness_build` | Write `wire-list.csv`, `bom.csv`, `label-list.csv`, SVG, and CADCraft DXF/PDF/PNG (`out/` defaults to `<project>/out`); `three_d=true` adds the simplified SolidCraft model under `out/3d` |
| `harness_edit` | Patch `harness.yaml` and rebuild in one step: `action` = `move_connector`/`move_splice` (with `to` or `by`), `resize_cable` (with `length_mm` or `by_mm`), or `set_route` (with `points`). Refuses edits that would leave errors and keeps comments; rebuilds CAD + 3D unless `no_build`/`no_cad`/`no_3d` |
| `harness_model3d` | Generate only the simplified SolidCraft 3D model (connector blocks, cable tubes, splice markers; no pins) into `<project>/out/3d` |
| `harness_render` | Render one sheet to `.svg`, `.png`, `.pdf` or `.dxf` |

Without MCP, run the CLI (paths relative to the repo root, or use the release binary):

```powershell
harness check   <project> [--json]
harness inspect <project> [--json]
harness build   <project> --out <project>/out [--no-cad] [--3d]
harness edit    <project> --resize-cable C1 --length 270 [--out <project>/out] [--no-cad] [--no-3d]
harness edit    <project> --move-connector J1 --to 10,20 [--no-build]
harness edit    <project> --move-splice S1 --by 5,-5
harness edit    <project> --set-route C1 --points "0,0 140,0 140,130"
harness model3d <project> --out <project>/out/3d
harness render  <project> --sheet 01-assembly --out <project>/out/check.png
harness parts   --kind connectors [query] [--json]
```

`project` is a directory containing `harness.yaml` or the file itself. Exit code `1`
means the project has errors, an edit was refused, or CAD/3D export failed; `2` means a
load/usage error.

`resize_cable` moves the cable's `to` node along the last straight leg and updates
attached route endpoints; it refuses if the last leg would collapse (the message gives
the minimum route length). `set_route` replaces waypoints without moving nodes, so the
first/last points must meet the node `at` positions (`E044`). `move_connector` /
`move_splice` update `at` and every attached explicit route endpoint. `harness edit`
patches only `at`, `route` and `length_mm` in `harness.yaml`, preserves comments and
formatting, validates before writing (refused edits leave the source unchanged), and
rebuilds CSV/SVG/CAD/3D by default (`--no-build`, `--no-cad`, `--no-3d` skip outputs).

## Project YAML cheat sheet

```yaml
project: Name
revision: A
units: mm
description: optional subtitle
defaults:
  end_allowance_mm: 25      # per wire end (strip/crimp/service loop)
  tolerance_mm: 5           # shown as ±5 mm on drawings and wire list
  bend_radius_factor: 5     # required bend R = bundle OD × factor (or covering minimum)
  fill_factor: 0.6          # bundle OD = sqrt(Σ wire OD² / fill_factor)
  round_up_mm: 1            # cut lengths rounded up to this step
  twist_lay_factor: 8       # default twist lay = factor × twist group OD
nets:
  VBAT: { description: Battery feed, current_a: 5, voltage_v: 12 }
connectors:
  J1:
    part: molex-43025-0400  # from `harness_parts connectors`
    label: Controller receptacle
    mate: P1                # optional; must be symmetric and mating-compatible
    at: [0, 0]              # nailboard position mm; derived from route if omitted
    angle_deg: 0            # cable exit direction, 0 = +X, CCW positive
    end_allowance_mm: 30    # optional per-connector override
cables:
  C1:
    from: J1                    # connector id or splice id
    to: P1                      # connector id or splice id
    part: multicore-4x22-shielded  # optional purchased multi-core cable part (E018)
    covering: braided-sleeve-8   # from `harness_parts coverings`
    shield: shield-braid-85      # optional shield from `harness_parts shields` (E016)
    drain: W5                    # optional wire id that terminates the shield (E065)
    twists:                      # optional twisted groups within the cable
      CAN: [W3, W4]              # bare list: lay = twist_lay_factor × group OD
      CLK: { wires: [W6, W7], lay_mm: 20 }   # or an explicit lay
    route: [[0, 0], [140, 0], [140, 60]]  # centreline from `from` to `to`
    # length_mm: 200        # only when there is no route/anchors; must match route if both given
    # end_allowance_mm: 20  # optional override
    # label: C1-feeder, label_part: label-wrap-12x4  # labels (E017)
splices:                        # optional splice/branch points (E072/E073/W012)
  S1:
    at: [120, 0]                # nailboard position mm (derived from route ends if omitted)
    label: Branch splice
    notes: ...
wires:
  W1:
    net: VBAT
    from: J1.1              # CONNECTOR.CAVITY or splice id such as S1
    to: P1.1
    wire: pvc-awg22         # from `harness_parts wires`; omit inside a multi-core cable part
    core: 1                 # 1-based core number for a multi-core `part` cable
    color: red              # must be offered by the wire type / core colour
    # cable: C1             # derived from endpoints if omitted
    # label: W1             # defaults to wire id
    # label_part: label-sleeve-core  # from `harness_parts labels`
    # current_a: 1.0        # overrides net current
notes:
  - Confirm ratings against datasheets before production.
```

Key formulas:

- `developed_length_mm = route_length × twist_factor` (`twist_factor` = 1 when untwisted).
- `cut_length_mm = round_up(developed_length + allowance_from + allowance_to, round_up_mm)`.
  Allowance precedence: cable `end_allowance_mm` → connector `end_allowance_mm` → default.
- `bundle_od_mm = sqrt(Σ wire_od² / fill_factor)`, or the part `jacket_od_mm` for a
  multi-core cable part.
- Twist group `group_od_mm = sqrt(Σ wire_od² / fill_factor)`; orbit diameter is
  `(od1 + od2) / 2` for two wires or `mean_od / sin(π / n)` for n ≥ 3; the lay defaults
  to `twist_lay_factor × group_od_mm`; `twist_factor = sqrt(1 + (π × orbit / lay)²)`.
- `required_bend_radius_mm = max(bundle_od × bend_radius_factor, covering.min_bend_radius_mm)`
  (also `max(..., part.min_bend_radius_mm)` for a cable part).
- At each route corner the largest fitting fillet radius must be ≥ required bend radius
  (`E061`); the hint tells you how much tangent length each side needs.
- Splices cut the run into cable segments: each cable has its own route/cut length, and
  wires are cut per segment they traverse. A splice needs ≥ 2 cables and at least one net
  with ≥ 2 wire ends (`E073`, `W012`). Branch topology comes from the route geometry:
  T branches leave at 90°, Y branches at ±45° (or any angle); route length is the
  Euclidean sum of segments, and connector `angle_deg` should follow the exit direction.

## Workflow

1. **Clarify the requirements** (only if truly ambiguous): connector types/positions
   (the 2D nailboard layout), number of wires and signals/currents, wire gauge/insulation,
   covering, environment, allowance/tolerance. If the user already gave these, build
   directly. If the tolerance is not specified, use the default ±5 mm and mention it.
2. **Pick parts from the library** with `harness_parts` (search by series or name, e.g.
   `micro-fit`, `xh`, `dt`, `dsub`, `pvc`). Do not invent part ids; if a needed part is
   missing, add it to a project library YAML or tell the user. The seed library has
   Molex Micro-Fit/Mini-Fit, JST XH/PH, TE Deutsch DT, D-sub, wires AWG 10–26, terminals,
   seals, coverings and braid/foil shields.
3. **Plan the geometry and check the numbers** before writing the YAML:
   - Route length = sum of segment lengths.
   - Cut length = route (or twisted developed length) + both end allowances, rounded up.
   - Bundle OD and bend radius: check each corner has enough tangent length.
   - Covering ID must be ≥ bundle OD (aim for ≤ 90% fill of ID to avoid `W006`).
   - Wire AWG must be inside the connector/terminal `wire_range` and carry the current.
   - Twists: each group needs ≥ 2 wires from the same cable, at most one group per wire,
     and the drain (if any) stays out of twists; give a lay or rely on `twist_lay_factor`.
   - Shields: `shield:` must exist in `library.shields`; `drain:` must be a wire of the
     cable, normally the shield drain.
   - Multi-core cables: set `part:` on the cable and `core: N` on each wire; AWG/colour
     must match the cable part (`E067`/`E068`); unused cores are `I003`.
   - Labels/sourcing: `label_part` must exist in `library.labels` (`E017`); library
     `sourcing` values flow into BOM columns.
   - Splices: `from`/`to` and wire endpoints may name a splice; cable segment routes meet
     at the splice `at`; each splice joins ≥ 2 cables and ≥ 2 wires per net. For a T
     branch route branches at 90° from the trunk; for a Y branch route them at ±45°
     (e.g. splice `(120,0)` with endpoints `(200,80)` and `(200,-80)` gives 113.137 mm
     legs); `examples/branch` and `examples/y-branch` are reference sources.
4. **Write/edit `harness.yaml`** under the requested project directory (e.g.
   `examples/<name>/harness.yaml`). Keep connector and splice `at` coordinates consistent
   with the first/last route points (`E044`). Provide readable labels.
5. **Validate** with `harness_check`. Fix errors in the YAML until `0 error(s)`. Review
   warnings (`W004`–`W012`); informational notes (`I001` unused cavities, `I002`
   uncovered bundle, `I003` unused cable cores) are fine when expected.
6. **Inspect** (`harness_inspect`) to confirm route lengths, developed/cut lengths, bundle
   OD, twist lay/factor and required bend radius match your calculations.
7. **Build** (`harness_build` / `harness build`). Outputs: `wire-list.csv`, `bom.csv`,
   `label-list.csv`, `svg/<sheet>.svg`, `cad/<sheet>.{dxf,pdf,png}`, `build.json`. Sheets
   are `01-assembly` (1:1 nailboard with splice markers), `02-cable-schedule`,
   `pinout-<connector>` per connector, `03-wire-list`, `04-bom`. Add `three_d=true` /
   `--3d` (or run `harness model3d`) for the simplified SolidCraft model in `out/3d`.
   For a requested length/route/position change, prefer `harness_edit` (`harness edit`):
   it patches `harness.yaml`, syncs existing `length_mm`, refuses edits that would leave
   errors, and rebuilds all outputs in one step (`no_build` updates source only). Use
   `resize_cable` to change a cable length, `move_connector`/`move_splice` to move
   nodes, and `set_route` to replace waypoints. Then re-run `harness_check` /
   `harness_inspect` if needed.
8. **Review** the generated drawings when possible (open the PNG/SVG previews): labels
   not overlapping, connectors/splices placed sensibly, BOM quantities right. Adjust
   layout (`at`, route points) or notes and rebuild.
9. **Report** to the user: chosen parts, wire list summary (cut lengths), key checks,
   where the outputs are, and open items (e.g. datasheet/sourcing confirmation). Mention
   that library electrical ratings and sourcing values are placeholders.

## Diagnostic codes (quick reference)

Errors blocking the build — full explanations and fixes in `docs/diagnostics.md`:

- Parts/cables/wires: `E010` unknown connector part, `E011` unknown wire type,
  `E012` unknown covering, `E013` malformed connector part, `E014` bad defaults,
  `E015` units not mm, `E016` unknown shield.
- Endpoints: `E020` bad endpoint syntax, `E021` unknown connector, `E022` unknown cavity,
  `E023` cavity used twice.
- Mating: `E030` unknown mate, `E031` mate not symmetric, `E032` parts cannot mate,
  `E033` cavity count mismatch.
- Cables/wires association: `E040` wire's cable unknown / no matching cable,
  `E041` wire matches several cables (set `cable:`), `E042` cable connector unknown,
  `E043` missing/invalid route geometry, `E044` route endpoint ≠ connector `at`,
  `E045` wire endpoints don't match explicit cable, `E046` negative cable allowance,
  `E071` `length_mm` ≠ route length.
- Labels/multi-core: `E017` unknown label part, `E018` unknown/malformed cable part,
  `E067` invalid/duplicate core, `E068` missing core / AWG / colour mismatch.
- Twists/shields: `E062` twist wire unknown or not in cable, `E063` twist group < 2 wires
  or `lay_mm <= 0`, `E064` wire in more than one twist group, `E065` drain unknown or not
  in cable, `E066` drain wire in a twist group.
- Splices: `E072` unknown splice endpoint, `E073` splice id conflict / self-loop cable /
  splice with < 2 cables.
- Sizing/compatibility: `E050` wire AWG outside connector/terminal range, `E051` seal
  incompatible with wire AWG/OD, `E052` colour not offered, `E053` wire overcurrent,
  `E060` bundle doesn't fit covering ID, `E061` bend radius too tight, `E090` no wires.

Warnings: `W004` cut length < 50 mm, `W005` cable with no wires, `W006` bundle > 90% of
covering ID, `W007` duplicate wire label, `W008` undeclared net, `W009` twist lay tighter
than 2× group OD, `W010` drain without shield, `W011` unused connector, `W012` splice
without a real multi-wire joint, `E054` (warning) wire current over connector rating.

Info: `I001` unused cavities, `I002` multi-wire cable without covering (suppressed for
multi-core cable parts), `I003` unused cores on a multi-core cable.

## Fix loop

When `harness_check` reports an error:

1. Read the `message`, `at:` entity and `hint:`.
2. Fix `harness.yaml` (or the library if the part data is wrong).
3. Re-run `harness_check` (and `harness_inspect` if lengths changed).
4. Only build when errors are zero.

Never bypass an error by deleting a wire or hiding a check; adjust the design instead.
For a user-requested layout change, edit only the affected coordinates/parts (e.g.
`harness_edit`) and rerun; refused edits leave `harness.yaml` untouched.

## CADCraft

DXF/PDF/PNG output requires CADCraft CLI 0.22.1 (discovered via `CADCRAFT_CLI`, `PATH`,
or `%LOCALAPPDATA%\Programs\CADCraft`). If it is missing, `harness build` still writes
CSV and SVG and says CADCraft was skipped; report that rather than failing. `render` to
`.png`/`.pdf`/`.dxf` needs it.

## SolidCraft 3D

The 3D model is deliberately simplified and must never contain pins, cavities, terminals,
seals, individual wires or wire-level connections. It shows only:

- one box per connector body (at `at`, rotated to its exit direction),
- one round tube per cable/bundle route (cylinder per straight segment + sphere at bends,
  sized to the drawn OD),
- one sphere per splice.

Bodies are named `CONN_<id>`, `CABLE_<id>_segN`/`_elbowN` and `SPLICE_<id>`. Needs
SolidCraft CLI 0.45.0 (`SOLIDCRAFT_CLI`, `PATH`, or `D:\Program Files\SolidCraft`).
`build --3d` writes `out/3d/{harness-solidcraft.json,harness.sc,harness.stl,harness.png}`;
if SolidCraft is missing `build` still succeeds and reports it as skipped, while
`harness model3d` exits 1. `examples/branch`, `examples/y-branch` and
`examples/multicore` show the supported shapes (including diagonal branch tubes and
rotated connector blocks).

## Current scope

- Cables run between connectors and/or splices; splices support multi-leg branches
  including 90° T and 45° Y branches via ordinary route polylines, and chained
  splice-to-splice segments. Twisted groups, shields/drain wires, multi-core
  jacketed cable parts, labels/sourcing and a simplified SolidCraft 3D layout are
  supported. Wire `via:` waypoints are not implemented. Splice joints are generic
  `splice-joint` BOM rows (no splice/ferrule part yet).
- 2D nailboard is 1:1 mm; one wire per cavity; seals/terminals derive from connector
  parts.
- Tolerance is displayed as ±tolerance_mm; default is confirmed as ±5 mm.
- Library ratings, cable constructions and sourcing data in the seed library are
  placeholders — confirm against datasheets/distributors before production.
