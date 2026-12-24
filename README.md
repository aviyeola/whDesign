# Harness — wire harness designer for coding agents

`harness` turns a YAML description of a wire harness into a validated design, a wire
list / cut list, a label list, a bill of materials with sourcing data, 2D manufacturing
drawings (1:1 nailboard assembly, cable schedule, per-connector pinouts, wire list, BOM)
and a simplified 3D SolidCraft model. It supports twisted wire groups, cable shields and
drain wires, purchased multi-core jacketed cables, T and Y splices/branches (including
45° branch legs), and wire/cable labels.

- **Source of truth** — `harness.yaml` (the project) and a part library YAML. The agent
  edits these files; the Rust engine resolves, validates and draws. Generated files
  under `out/` are disposable.
- **2D CAD backend** — [CADCraft](https://github.com/storytold/cadcraft) CLI `0.22.1` for
  DXF / PDF / PNG output; SVG previews are native.
- **3D backend** — SolidCraft CLI `0.45.0` for a simplified 3D layout: connector body
  blocks, cable/bundle tubes and splice markers only (no pins, cavities, terminals or
  individual wires).
- **Interfaces** - a `harness` CLI and a stdio MCP server (`harness-mcp`) exposing the
  same operations as tools for coding agents.
- **Edit + rebuild** - `harness edit` (and MCP `harness_edit`) patches `harness.yaml` in
  place to move connectors/splices or resize/re-route cables, preserves comments, refuses
  edits that would leave project errors, and rebuilds CSV/SVG/CAD plus the 3D model in
  one step.

**Documentation:** [User guide](docs/user-guide.md) (CLI/MCP, YAML schemas, calculations,
outputs, worked examples) · [Implementation notes](docs/implementation.md) (architecture,
algorithms, formats) · [Diagnostics reference](docs/diagnostics.md).

## Quick start

```powershell
# Build everything
cargo build --release

# Validate the demo project, then inspect resolved geometry/lengths
target\release\harness.exe check examples\demo
target\release\harness.exe inspect examples\demo

# Produce CSV, SVG previews and CADCraft DXF/PDF/PNG drawings
target\release\harness.exe build examples\demo --out examples\demo\out

# Include the simplified SolidCraft 3D model under out/3d (or run it separately)
target\release\harness.exe build examples\branch --out examples\branch\out --3d
target\release\harness.exe model3d examples\branch --out examples\branch\out\3d

# 45-degree Y-branch example (T and Y branch routes are ordinary polylines)
target\release\harness.exe check examples\y-branch
target\release\harness.exe build examples\y-branch --out examples\y-branch\out --3d
```

`build` writes:

| Path | Content |
|---|---|
| `out/wire-list.csv` | Wire list / cut list (one row per wire, with twist/role/developed length) |
| `out/bom.csv` | Bill of materials (connectors, terminals, seals, wires, coverings, shields, cable parts, splices, labels) with sourcing columns |
| `out/label-list.csv` | Printable label list (label text, entity and label part) |
| `out/svg/<sheet>.svg` | Vector preview of every sheet |
| `out/cad/<sheet>.dxf` | DXF R12 interchange file, re-saved by CADCraft |
| `out/cad/<sheet>.pdf` | Plotted PDF at 1:1 on the sheet's paper size |
| `out/cad/<sheet>.png` | Plotted PNG preview |
| `out/3d/harness-solidcraft.json` | SolidCraft script (with `--3d`) |
| `out/3d/harness.sc` | SolidCraft design file (with `--3d`) |
| `out/3d/harness.stl` | Simplified 3D mesh (with `--3d`) |
| `out/3d/harness.png` | Isometric PNG preview of the simplified 3D model (with `--3d`) |
| `out/build.json` | Manifest: project, sheets, files, CAD/3D status, diagnostics |

Sheets: `01-assembly` (1:1 nailboard, with splice markers), `02-cable-schedule`,
`pinout-<connector>` (one per connector), `03-wire-list`, `04-bom` (wire list paginates as
`03-wire-list-1`, … for large projects).

Exit codes: `0` success (including warnings/info, or when CADCraft/SolidCraft is
unavailable and its outputs were skipped), `1` project errors or a CADCraft/SolidCraft
export failure, `2` load/usage errors.

## CLI

```text
harness check   [PROJECT] [--library FILE] [--json]      Validate and list diagnostics
harness inspect [PROJECT] [--library FILE] [--json]      Show resolved connectors, splices, cables, wires, lengths
harness build   [PROJECT] [--out DIR] [--library FILE] [--no-cad] [--3d] [--json]
harness edit    [PROJECT] (--move-connector ID | --move-splice ID | --resize-cable ID | --set-route ID) [options]
harness model3d [PROJECT] [--out DIR] [--library FILE] [--json]   Simplified SolidCraft 3D model
harness render  [PROJECT] [--sheet NAME] --out FILE [--library FILE]
harness parts   [--kind KIND] [query] [--project P] [--library FILE] [--json]
```

- `PROJECT` defaults to the current directory and may be a directory containing
  `harness.yaml` or the YAML file itself.
- `build --3d` writes the simplified 3D model to `<out>/3d`; `model3d` writes the same
  files to `--out` (default `out/3d`).
- `render --out` picks the format by extension: `.svg` (native), `.png`, `.pdf`, `.dxf`
  (the last three need CADCraft). `--sheet` defaults to `01-assembly`.
- `parts --kind` is one of `connectors`, `wires`, `terminals`, `seals`, `coverings`,
  `shields`, `labels`, `cables`. Without `--project`/`--library`, the library compiled
  into the binary is used (the same content as `library/library.yaml`).

### Editing lengths and positions

`harness edit` changes `harness.yaml` (the source of truth) and rebuilds all outputs in
one step: CSV, SVG and CADCraft drawings, plus the simplified 3D model by default. It
patches only the affected `at`, `route` and `length_mm` fields; comments, blank lines and
unrelated fields stay as they were. The patched YAML is validated before writing: if it
would introduce any error (for example `E044` when a route does not meet its node
positions), the edit is refused (exit 1) and `harness.yaml` is left unchanged.

| Action | CLI | Effect |
|---|---|---|
| Move connector | `--move-connector J1 --to 10,20` or `--by 10,0` | Sets connector `at`; moves the first/last point of every attached explicit route. |
| Move splice | `--move-splice S1 --to 120,10` or `--by 5,-5` | Sets splice `at`; updates every attached branch route endpoint. |
| Resize cable | `--resize-cable C1 --length 270` or `--delta -30` | Changes the route length by moving the cable's `to` node (and attached routes) along its last straight leg. The last leg cannot collapse to zero or below; the refusal reports the minimum route length. Auto routes between anchors stay implicit; a `length_mm`-only cable updates its `length_mm`. |
| Set route | `--set-route C1 --points "0,0 140,0 140,130"` | Replaces a cable's route points; node positions are not moved. Endpoints must meet the node `at` positions or validation refuses the edit. |

Options: `--out DIR` (default `<project>/out`), `--library FILE`, `--no-build` (update
`harness.yaml` only), `--no-cad` and `--no-3d` (skip those outputs during rebuild), and
`--json`. Coordinates and lengths are millimetres; `--to`/`--by` accept `x,y` and
`--points` accepts `x,y x,y ...`. Existing `length_mm` fields on touched cables are kept
in sync with the new geometry so edits never create `E071`. Exit codes: `0` success,
`1` refused edit or failed CAD/3D export (the source may already be updated when only the
export fails), `2` load/usage errors.

## MCP server

`harness-mcp` speaks newline-delimited JSON-RPC 2.0 (MCP stdio transport). Tools:

| Tool | Arguments | Purpose |
|---|---|---|
| `harness_inspect` | `project`, `library?`, `json?` | Resolved connectors, splices, cables, wires, lengths |
| `harness_check` | `project`, `library?`, `json?` | Diagnostics; `isError` is true when errors exist |
| `harness_build` | `project`, `out?`, `library?`, `no_cad?`, `three_d?`, `json?` | Write CSV, SVG, DXF/PDF/PNG, manifest; `three_d` adds `out/3d` |
| `harness_edit` | `action`, `id`, `project?`, `library?`, `to?`, `by?`, `length_mm?`, `by_mm?`, `points?`, `out?`, `no_build?`, `no_cad?`, `no_3d?`, `json?` | Edit `harness.yaml` (`move_connector`, `move_splice`, `resize_cable`, `set_route`) and rebuild all outputs by default; refuses edits that would leave errors |
| `harness_model3d` | `project`, `out?`, `library?`, `json?` | Simplified SolidCraft 3D model (connector blocks, cable tubes, splice markers; no pins) |
| `harness_render` | `project`, `out` (required), `sheet?`, `library?` | Render one sheet to `.svg`/`.png`/`.pdf`/`.dxf` |
| `harness_parts` | `kind?`, `query?`, `project?`, `library?`, `json?` | Browse the part library |

`harness_build` defaults `out` to `<project>/out` when omitted; `harness_model3d`
defaults to `<project>/out/3d`. `harness_edit` takes `action` = `move_connector`,
`move_splice`, `resize_cable` or `set_route` and the same coordinates/lengths/points as
the CLI (`to`/`by` may be `[x, y]` or `"x,y"`; `points` may be `[[x, y], ...]` or
`"x,y x,y ..."`), defaults `out` to `<project>/out`, and rebuilds CAD + 3D unless
`no_build`, `no_cad` or `no_3d` is set. Tool failures are returned as MCP tool results
with `isError: true`; transport/protocol mistakes (unknown method, unknown tool) use
JSON-RPC errors.

Example OpenCode configuration (`opencode.json`):

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "harness": {
      "type": "local",
      "command": ["D:\\Scraft_SCad\\target\\release\\harness-mcp.exe"],
      "enabled": true
    }
  }
}
```

## CADCraft requirement

DXF/PDF/PNG output is produced by `cadcraft-cli` pinned to **0.22.1**
(`PINNED_VERSION` in `crates/harness-cadcraft/src/lib.rs`). Discovery order:

1. `CADCRAFT_CLI` environment variable (path to the executable),
2. `cadcraft-cli(.exe)` on `PATH`,
3. `%LOCALAPPDATA%\Programs\CADCraft\cadcraft-cli.exe`,
4. `%LOCALAPPDATA%\CADCraft\`, `C:\Program Files\CADCraft\`, `D:\Program Files\CADCraft\`,
5. `~/.local/bin/`, `./.tools/cadcraft/`.

If CADCraft is missing or an unexpected version, `build` still writes CSV/SVG and
reports `CADCraft unavailable, skipped DXF/PDF/PNG: ...` (exit 0). `render` to PNG/PDF/DXF
fails instead. `HARNESS_CADCRAFT_ANY_VERSION=1` bypasses the version check for testing.

Installing a portable release on Windows:

```powershell
# Download cadcraft-0.22.1-windows-x64-portable.zip from
# https://github.com/storytold/cadcraft/releases/tag/v0.22.1
# Verify its SHA256 against the release SHA256SUMS.txt, then:
Expand-Archive cadcraft-0.22.1-windows-x64-portable.zip "$env:LOCALAPPDATA\Programs\CADCraft" -Force
```

The backend writes a DXF R12 file from the drawing IR, opens it in CADCraft and plots
with the `plot` command (`CADCraft PNG` / `CADCraft PDF`, matching A-series paper,
landscape, 1:1 model-space limits, centered) while `--save` writes the DXF. R12 text
escapes `°`, `±`, `Ø`, `—` as DXF `%%d`, `%%p`, `%%c`, `-`; other non-ASCII becomes `?`.

## SolidCraft 3D requirement

The simplified 3D model is produced by `solidcraft-cli` pinned to **0.45.0**
(`PINNED_VERSION` in `crates/harness-solidcraft/src/lib.rs`). Discovery order:

1. `SOLIDCRAFT_CLI` environment variable,
2. `solidcraft-cli(.exe)` on `PATH`,
3. `%LOCALAPPDATA%\Programs\SolidCraft\`, `C:\Program Files\SolidCraft\`,
   `D:\Program Files\SolidCraft\`,
4. `~/.local/bin/`, `./.tools/solidcraft/`.

`HARNESS_SOLIDCRAFT_ANY_VERSION=1` bypasses the version check.

The model is deliberately simple and contains **no pins, cavities, terminals, seals,
individual wires or wire-level connections**. Only:

- one box per connector body (sized from the connector part's `body_size()`, placed at
  `at`, rotated to `angle_deg` / exit direction, matching the 2D anchor convention),
- one round tube per cable route: a cylinder per straight segment at the cable's
  `draw_od_mm` (jacket OD for a multi-core cable part, covering OD when covered) plus a
  sphere at each bend,
- one sphere per splice point.

Bodies are named `CONN_<id>`, `CABLE_<id>_segN` / `CABLE_<id>_elbowN` and
`SPLICE_<id>`, and coloured dark slate / blue / amber. The script is deterministic
(`harness-solidcraft.json`), and `model3d` writes it together with `harness.sc`,
`harness.stl` and `harness.png`. If SolidCraft is missing, `build` still succeeds with a
status note; `model3d` reports the error and exits 1.

## Labels and sourcing

- Wires and cables may set `label` (printed text; wire defaults to the wire id) and
  `label_part` (a `library.labels` id; unknown id is `E017`).
- `label-list.csv` lists every label with its entity, label text, part description,
  size, material and notes.
- Every library part that can be purchased may carry a `sourcing` block:
  `mpn`, `distributor`, `url`, `unit_cost`. BOM rows copy these into the `mpn`,
  `distributor`, `url` and `unit_cost` columns, and Label parts get their own BOM row
  with quantity = number of labelled entities.
- Seed sourcing values (MPNs, URLs, prices) are **placeholders**; confirm them before
  ordering.

## Multi-core jacketed cables

- Define purchased cable parts under `library.cables`: `conductors`, `awg`,
  `conductor_od_mm`, `jacket_od_mm`, optional `colors`, `shield`, `min_bend_radius_mm`,
  `current_a`, `notes`, `sourcing`.
- On a project cable set `part: <cable part id>` (`E018` when unknown or malformed).
- Every wire in such a cable sets `core: N` (1-based); `wire:` may be omitted, in which
  case the wire type and gauge are derived from the cable part. `E067` covers invalid,
  duplicate or misplaced `core:`; `E068` covers a missing core, AWG mismatch or colour
  mismatch (colour defaults to the core colour); `I003` notes unused cores.
- Sizing uses the part jacket: `bundle_od_mm = jacket_od_mm`; covering OD is the draw OD
  when covered; required bend radius is `max(jacket_od × factor, part min bend radius,
  covering min bend radius)`. BOM adds one `Cable` row per part in metres of cut length;
  wires in a multi-core cable are not listed as separate bulk wire rows, and `I002`
  (uncovered bundle) is suppressed.

## Splices and branches

- Declare splices under `splices:` with optional `at: [x, y]`, `label`, `notes`.
  Splice ids share the connector namespace (`E073` on conflict).
- A cable's `from`/`to` may be a connector id or a splice id. Each cable segment has its
  own route and cut length. A splice must connect at least two cables (`E073`) and the
  route endpoints must match the splice `at` (`E044`).
- A wire's `from`/`to` may be `CONNECTOR.CAVITY` or a splice id (e.g. `S1`); unknown
  splice ids are `E072`. Wires are cut per cable segment. Wires at the same splice id on
  the same net are one electrical joint; `W012` warns when a splice has no wire endpoints
  or only one wire on a net at that splice.
- The assembly sheet draws a concentric splice marker at `at` and a splice note; the BOM
  adds a `Splice`/`splice-joint` row per splice with quantity = number of distinct nets
  joined there and notes listing the wires per net.
- Branch topology is defined purely by the attached cable routes (2D polylines): a T
  branch leaves the trunk at 90°, and a Y branch leaves at ±45° (or any other angle).
  Connector exit angles, route lengths, cut lengths, assembly labels/dimensions and 3D
  tubes/connector rotations all follow the diagonal geometry; no special angle option is
  needed. Examples: `examples/branch` (90° T branch) and `examples/y-branch` (±45° Y
  branch).

## Project file (`harness.yaml`)

```yaml
project: Demo CAN Harness        # required title
revision: A                      # optional, title block
units: mm                        # only mm is supported (E015 otherwise)
description: ...                 # optional subtitle
# library: ../library/library.yaml   # optional library path (else sibling library.yaml, else embedded)
defaults:
  end_allowance_mm: 25           # per wire end, added to route length before rounding up
  tolerance_mm: 5                # cut-length tolerance shown on drawings/wire list (± value)
  bend_radius_factor: 5          # required bend radius = bundle OD × factor (or covering min, whichever larger)
  fill_factor: 0.6               # bundle fill used for OD: bundle_od = sqrt(sum(od²) / fill)
  round_up_mm: 1                 # cut lengths rounded up to this step
  twist_lay_factor: 8            # default twist lay = factor × twist group OD

nets:                            # optional; wires may reference these
  VBAT: { description: ..., current_a: 0.8, voltage_v: 12 }

connectors:                      # reference designator -> instance
  J1:
    part: molex-43025-0400       # must exist in library.connectors (E010)
    label: Controller receptacle
    mate: P1                     # optional mating connector in this project
    at: [0, 0]                   # nailboard position in mm (derived from route if omitted)
    angle_deg: 0                 # cable exit direction; 0 = +X, CCW positive
    end_allowance_mm: 30         # optional override of defaults
    notes: ...

cables:                          # cable id -> bundle between connectors/splices
  C1:
    from: J1
    to: P1                       # or a splice id such as S1
    part: multicore-4x22-shielded  # optional purchased multi-core cable part (E018)
    covering: braided-sleeve-8   # covering id in library.coverings
    shield: shield-braid-85      # optional shield id in library.shields (E016)
    drain: W5                    # optional wire id that terminates the shield (E065)
    twists:                      # optional twisted groups
      CAN: [W3, W4]              # bare list: lay = twist_lay_factor × group OD
      CLK: {wires: [W6, W7], lay_mm: 20}   # or an explicit lay
    route: [[0, 0], [140, 0], [140, 60]]   # 2D centreline, first point at `from`, last at `to`
    length_mm: 200               # fallback when no route and no anchors; checked against route (E071)
    end_allowance_mm: 20         # optional override for both ends
    label: C1-feeder, label_part: label-wrap-12x4   # optional text and label part (E017)
    notes: ...

splices:                         # optional splice/branch points (E072/E073/W012)
  S1:
    at: [120, 0]                 # nailboard position mm (derived from route ends when omitted)
    label: Branch splice
    notes: ...

wires:                           # wire id -> wire
  W1:
    net: VBAT
    from: J1.1                   # CONNECTOR.CAVITY or a splice id such as S1
    to: P1.1
    wire: pvc-awg22              # wire type id in library.wires (omit inside a multi-core cable)
    core: 1                      # 1-based core number for a multi-core `part` cable
    color: red                   # must be offered by the wire type / core colour (E052/E068)
    cable: C1                    # optional; derived from endpoints when omitted
    label: W1                    # optional; defaults to the wire id
    label_part: label-sleeve-core  # optional label part in library.labels (E017)
    current_a: 1.0               # optional override of net current
    notes: ...

notes:                           # free text printed on sheets
  - Confirm connector and terminal ratings against the part datasheets before production.
```

### How lengths are computed

For a wire in cable `C`:

```text
developed_length_mm = route_length_mm × twist_factor   (twist_factor = 1 when untwisted)
cut_length_mm = round_up(developed_length_mm
                         + allowance_from
                         + allowance_to,
                         defaults.round_up_mm)
```

`allowance_from` / `allowance_to` precedence: cable `end_allowance_mm` → connector
`end_allowance_mm` → `defaults.end_allowance_mm`. A splice endpoint has no connector
override, so it falls back to the default (or the cable override). Wire `route_length_mm`
is the length of the cable segment the wire belongs to. For multi-core `part` cables the
wire type/AWG comes from the cable part, the jacket OD sets `bundle_od_mm`, and the BOM
lists the purchased cable by the metre (cut length) and a separate splice-joint row per
splice/net.

Twist group sizing: `group_od_mm = sqrt(Σ wire_od² / fill_factor)`. For two wires the
helix orbit diameter is `(od1 + od2) / 2`; for three or more it is
`mean_od / sin(π / n)`. The lay defaults to `twist_lay_factor × group_od_mm` (or the
group's `lay_mm`), and
`twist_factor = sqrt(1 + (π × orbit_diameter / lay)²)`. Twisted wires use the developed
length for their cut length; untwisted wires keep `developed = route`.

Cable sizing: `bundle_od_mm = sqrt(Σ wire_od² / fill_factor)` (or the part
`jacket_od_mm` for a multi-core cable part),
`draw_od_mm = covering.od_mm` (or bundle OD without covering),
`required_bend_radius_mm = max(bundle_od × bend_radius_factor, covering.min_bend_radius_mm)`
(also `max(..., part.min_bend_radius_mm)` for a cable part). The cable cut length is
`round_up(route + allowance_from + allowance_to)`; covering and shield BOM lengths use
the route length. At each interior route vertex the largest fitting fillet radius must
be at least the required bend radius (E061).

## Part library (`library/library.yaml`)

Sections: `connectors`, `wires`, `terminals`, `seals`, `coverings`, `shields`, `cables`,
`labels`. The seed library includes Molex Micro-Fit / Mini-Fit, JST XH/PH, TE Deutsch DT,
D-sub (DE9/DA15/DB25), PVC/XLPE/silicone wires AWG 10–26, crimp terminals, seals,
braided/heat-shrink/spiral/conduit coverings, braid/foil shields, two generic multi-core
cable parts and three label parts.

Connector fields: `name`, `series`, `gender` (`receptacle|plug|header|female|male`),
`cavities`, `rows`, `cavity_labels`, `terminal`, `seal`, `wire_range {awg_min, awg_max}`,
`current_rating_a`, `mating: [part ids]`, `body {width_mm, depth_mm}`,
`cavity_pitch_mm`, `row_pitch_mm`, `notes`, `sourcing`.
Wire fields: `name`, `awg`, `conductor_mm2`, `od_mm`, `insulation`, `temp_c`,
`current_a`, `colors`, `notes`, `sourcing`. Shield fields: `name`, `kind`
(`braid|foil|spiral|foil_braid`), `coverage_percent`, `notes`, `sourcing`.
Cable part fields (`crates/harness-core/src/library.rs` `CablePart`): `name`,
`conductors`, `awg`, `conductor_od_mm`, `jacket_od_mm`, `colors`, `shield` (free text
such as `braid`), `min_bend_radius_mm`, `current_a`, `notes`, `sourcing`.
Label part fields (`LabelPart`): `name`, `kind` (e.g. `wrap`, `flag`, `sleeve`),
`size`, `material`, `notes`, `sourcing`.
`sourcing`: `{mpn, distributor, url, unit_cost}` on any purchasable part.
Terminal/seal/covering fields follow the structs in `crates/harness-core/src/library.rs`.

Note: electrical ratings, cable construction and sourcing values in the seed library are
conservative defaults / placeholders for design checks only — verify against the actual
part datasheets and distributors before production.

## Workflow for an agent

1. Read the requirements and sketch connectors, splices/branches, cable routes, nets and
   wire gauges.
2. Check the library (`harness parts` / `harness_parts`) and choose parts; never invent
   part ids silently.
3. Create/edit `harness.yaml`.
4. `harness check` until there are no errors; read hints and fix the YAML.
5. `harness inspect` to verify resolved lengths, bundle OD and bend radius.
6. `harness build` to produce CSV, SVG and CADCraft drawings; add `--3d` (or run
   `model3d`) for the simplified SolidCraft model.
7. Review drawings (open PNG/SVG) and BOM; adjust layout if labels or routes overlap.
   For a requested length or position change, use `harness edit` (or MCP `harness_edit`)
   to patch `harness.yaml` and rebuild all outputs in one step.

`skills/harness-design/SKILL.md` packages this loop with the diagnostic reference.

## Diagnostics

`docs/diagnostics.md` lists every code, its meaning and how to fix it. Summary:
`E010`–`E090` are errors (block builds), `W004`–`W012` warnings, `I001`–`I003` info.
Labels/sourcing: `E017` unknown label part. Multi-core cables: `E018` unknown/malformed
cable part, `E067` bad core assignment, `E068` missing core / AWG / colour mismatch,
`I003` unused cores. Splices: `E072` unknown splice endpoint, `E073` splice conflict /
fewer than two cables / self-loop cable, `W012` splice without a real multi-wire joint.
Twist/shield codes: `E016` unknown shield, `E062`–`E066` twist/drain errors, `W009`
tight twist lay, `W010` drain without shield.

## Repository layout

```text
crates/harness-core/       model, library, resolution, checks, BOM/labels, drawing IR, SVG, source edits
crates/harness-draw/       SVG preview writer for sheets
crates/harness-cadcraft/   DXF R12 writer + CADCraft CLI adapter
crates/harness-solidcraft/ simplified 3D model script builder + SolidCraft CLI adapter (no pins)
crates/harness-cli/        shared operations + `harness` binary
crates/harness-mcp/        stdio MCP server (`harness-mcp`)
library/library.yaml       seed part library
examples/demo/             demo project with generated `out/`
examples/shielded-pair/    twisted-pair + braid shield + drain example
examples/multicore/        multi-core jacketed cable part example
examples/branch/           trunk + splice + two 90-degree (T) branch cables example
examples/y-branch/         trunk + splice + two 45-degree (Y) branch cables example
examples/*/out/            checked-in reference outputs per example:
                           cad/*.dxf, svg/*.svg and 3d/* (signature 3D model files)
docs/user-guide.md         user/agent guide: CLI, MCP, YAML, calculations, outputs
docs/implementation.md     implementation notes: architecture, algorithms, formats
docs/diagnostics.md        diagnostic code reference
skills/harness-design/     agent skill for designing harnesses
```

## Current scope and limitations

- Cables run between connectors and/or splices; splices support multi-leg branches
  (including 90° T and 45° Y branches via arbitrary route polylines) and chained
  splice-to-splice segments. A single cable route is a 2D polyline between two
  nodes; every wire belongs to one cable segment and is cut per segment. Twisted wire
  groups, cable shields/drain wires, multi-core jacketed cable parts, labels and
  sourcing columns are supported. Wire `via:` waypoints are not implemented.
- 2D drawings are mm at 1:1; the 3D SolidCraft model is a simplified layout (connector
  blocks, cable tubes, splice markers) with no pins, cavities, terminals or individual
  wire connections by design.
- One wire per cavity; terminals and seals are derived from the connector part. Splice
  joints are generic `splice-joint` BOM rows (no splice connector/ferrule part yet).
- Tolerance is shown as `±tolerance_mm` on drawings, wire list and cut lengths; default
  `±5 mm`.
- Labels are text + label part selection (no barcode/2D-code layout yet); sourcing is
  library metadata only (no live distributor lookup or ordering).
- `out/` is generated: re-run `harness build` (and `model3d`) after editing sources
  rather than editing outputs. Edits are source-level (`harness edit` / `harness_edit`:
  move a connector/splice, resize a cable, or set a route, then rebuild); there is no
  interactive 2D/3D editor and no import back from DXF/STL.
