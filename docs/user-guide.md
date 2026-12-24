# Harness user guide

`harness` is a Rust wire-harness designer for coding agents and engineers. A project is
described by YAML (`harness.yaml`) plus a part library (`library.yaml`). The engine
resolves the geometry and electrical intent, validates the design, and generates:

- wire list / cut list (`wire-list.csv`),
- bill of materials with sourcing columns (`bom.csv`),
- printable label list (`label-list.csv`),
- 2D manufacturing drawings: 1:1 nailboard assembly, cable schedule, per-connector
  pinouts, wire list and BOM (`svg/` previews and CADCraft `dxf`, `pdf`, `png` in
  `cad/`),
- a simplified 3D SolidCraft model (`3d/`, optional).

This guide covers installation, the CLI and MCP interfaces, the YAML schemas, all
calculations and feature rules, outputs, worked examples and troubleshooting. For
internal architecture and algorithms see [implementation.md](implementation.md). For
the complete diagnostic code list see [diagnostics.md](diagnostics.md).

> **Production disclaimer.** Seed library electrical ratings, cable constructions,
> label data and sourcing values (MPNs, distributors, URLs, prices) are placeholders or
> conservative defaults for design checks. Confirm every part against its datasheet and
> the distributor before ordering or manufacture. The drawings themselves carry the note
> “verify before manufacture”.

---

## 1. Core concepts

- **Files are the source of truth.** Edit `harness.yaml` (and, if needed, your library
  YAML). Never hand-edit anything under `out/`; generated files are disposable and are
  rebuilt from source.
- **Units are millimetres** for all geometry, sizes and allowances. Angles are degrees
  (0° = +X, counter-clockwise positive). Tolerance is displayed as
  `±tolerance_mm` (default `±5 mm`) and is not added to cut lengths.
- **Everything resolves from a node-and-cable model.** Connectors and splices are nodes
  on a 2D nailboard; cables run between them along explicit routes or straight lines
  between anchors; wires are terminated in connector cavities (`J1.3`) or at splice ids
  (`S1`).
- **Errors block generation.** Diagnostics are errors (`E###`), warnings (`W###`) or
  info (`I###`). `check` exits 1 when errors exist; `build`, `render`, `model3d` and
  `edit` refuse to produce drawings or change source while project errors exist.
- **Optional external tools.** SVG and CSV are native. DXF/PDF/PNG need CADCraft CLI
  `0.22.1`; the 3D model needs SolidCraft CLI `0.45.0`. Missing tools are reported as
  `unavailable` (non-fatal for `build`/`edit`), whereas a tool that runs and fails is an
  error.

---

## 2. Install and requirements

### 2.1 Build the workspace

From the repository root in PowerShell:

```powershell
cargo build --release
```

This produces:

- `target\release\harness.exe` — command-line designer,
- `target\release\harness-mcp.exe` — stdio MCP server for coding agents.

Run the test suite with:

```powershell
cargo test --workspace -q
```

### 2.2 External 2D CAD backend — CADCraft CLI 0.22.1

Needed for DXF/PDF/PNG export and for rendering `.png`, `.pdf`, `.dxf` via `render`.

Discovery order (first executable found):

1. `CADCRAFT_CLI` environment variable (path to `cadcraft-cli.exe`),
2. `cadcraft-cli.exe` on `PATH`,
3. `%LOCALAPPDATA%\Programs\CADCraft\cadcraft-cli.exe`,
4. `%LOCALAPPDATA%\CADCraft\`, `C:\Program Files\CADCraft\`,
   `D:\Program Files\CADCraft\`,
5. `~/.local/bin/`, `./.tools/cadcraft/`.

The adapter checks `cadcraft-cli --version` and requires exactly `0.22.1` unless
`HARNESS_CADCRAFT_ANY_VERSION=1` is set. Example portable installation on Windows:

```powershell
# Download cadcraft-0.22.1-windows-x64-portable.zip from
# https://github.com/storytold/cadcraft/releases/tag/v0.22.1
# Verify its SHA256 against the release SHA256SUMS.txt, then:
Expand-Archive cadcraft-0.22.1-windows-x64-portable.zip `
  "$env:LOCALAPPDATA\Programs\CADCraft" -Force
```

If CADCraft is missing or the version does not match, `build` still writes CSV/SVG/JSON
and reports `CADCraft unavailable`; `render` to `.png`/`.pdf`/`.dxf` fails. If CADCraft
is present but an export command fails, `build` marks CAD status `failed` and exits 1
after writing the other outputs and the manifest.

### 2.3 External 3D backend — SolidCraft CLI 0.45.0

Needed for `model3d` and `build --3d`.

Discovery order:

1. `SOLIDCRAFT_CLI` environment variable,
2. `solidcraft-cli.exe` on `PATH`,
3. `%LOCALAPPDATA%\Programs\SolidCraft\`, `%LOCALAPPDATA%\SolidCraft\`,
   `C:\Program Files\SolidCraft\`, `D:\Program Files\SolidCraft\`,
4. `~/.local/bin/`, `./.tools/solidcraft/`.

The adapter requires version `0.45.0` unless `HARNESS_SOLIDCRAFT_ANY_VERSION=1` is set.
`build` without `--3d` never invokes SolidCraft. With `--3d`, a missing tool is
non-fatal (`unavailable`, exit 0); a failed SolidCraft run is fatal (exit 1). Standalone
`model3d` exits 1 when SolidCraft is missing or fails.

### 2.4 Environment variables

| Variable | Effect |
|---|---|
| `CADCRAFT_CLI` | Explicit path to `cadcraft-cli.exe` (non-empty path takes priority). |
| `HARNESS_CADCRAFT_ANY_VERSION=1` | Bypass the CADCraft `0.22.1` version check. |
| `SOLIDCRAFT_CLI` | Explicit path to `solidcraft-cli.exe`. |
| `HARNESS_SOLIDCRAFT_ANY_VERSION=1` | Bypass the SolidCraft `0.45.0` version check. |

---

## 3. Quick start

All examples work from the repository root in PowerShell:

```powershell
# Validate the demo project and show resolved geometry
target\release\harness.exe check examples\demo
target\release\harness.exe inspect examples\demo

# Build everything (CSV + SVG + CADCraft DXF/PDF/PNG) into examples\demo\out
target\release\harness.exe build examples\demo --out examples\demo\out

# Skip CADCraft
target\release\harness.exe build examples\demo --out examples\demo\out --no-cad

# Also generate the simplified SolidCraft 3D model in examples\branch\out\3d
target\release\harness.exe build examples\branch --out examples\branch\out --3d

# Run the 3D export separately
target\release\harness.exe model3d examples\branch --out examples\branch\out\3d

# 45-degree Y-branch example (90-degree T branch is examples\branch)
target\release\harness.exe check examples\y-branch
target\release\harness.exe build examples\y-branch --out examples\y-branch\out --3d

# Browse library parts
target\release\harness.exe parts --kind connectors micro-fit
target\release\harness.exe parts --kind cables --json
```

A default `build` (no `--3d`) writes CSV, SVG previews, CADCraft drawings and
`build.json`. `--3d` adds the four 3D files under `<out>\3d\`.

| Output | Content |
|---|---|
| `out\wire-list.csv` | One row per wire: endpoints, part, AWG, colour, twist, role, lengths, cut, tolerance. |
| `out\bom.csv` | Connectors, splice joints, terminals, seals, wires, cable parts, coverings, shields, labels with sourcing. |
| `out\label-list.csv` | Label text and label part for every wire and cable. |
| `out\svg\<sheet>.svg` | Native vector preview of every sheet. |
| `out\cad\<sheet>.dxf/.pdf/.png` | CADCraft 1:1 drawings (three files per sheet). |
| `out\3d\harness-solidcraft.json` | SolidCraft script (with `--3d` or `model3d`). |
| `out\3d\harness.sc` | SolidCraft design file. |
| `out\3d\harness.stl` | Simplified 3D mesh. |
| `out\3d\harness.png` | Isometric 3D preview. |
| `out\build.json` | Machine-readable manifest (project, sheets, payload files, CAD/3D status, diagnostics). |

---

## 4. CLI reference

```text
harness check    [PROJECT] [--library FILE] [--json]
harness inspect  [PROJECT] [--library FILE] [--json]
harness build    [PROJECT] [--out DIR] [--library FILE] [--no-cad] [--3d] [--json]
harness edit     [PROJECT] (--move-connector ID | --move-splice ID | --resize-cable ID | --set-route ID) [options]
harness model3d  [PROJECT] [--out DIR] [--library FILE] [--json]
harness render   [PROJECT] --out FILE [--sheet NAME] [--library FILE]
harness parts    [--kind KIND] [query] [--project P] [--library FILE] [--json]
```

`PROJECT` defaults to `.` and may be a project directory containing `harness.yaml` or
the YAML file itself.

| Command | Defaults / options | Behaviour |
|---|---|---|
| `check` | `PROJECT=.`; `--library`, `--json` | Load, resolve and print diagnostics. Exit 1 if any errors. |
| `inspect` | `PROJECT=.`; `--library`, `--json` | Print resolved connectors, splices, cables, twists and wires with lengths and allowances. Exit 0 even with project errors (use `check` to gate). |
| `build` | `PROJECT=.`; `--out out` (relative to current directory); `--library`, `--no-cad`, `--3d`, `--json` | Refuse on errors. Write CSV/SVG; write CAD unless `--no-cad`; optionally 3D; write `build.json`. |
| `edit` | `PROJECT=.`; one action; `--out` defaults to `<project dir>\out`; `--library`, `--no-build`, `--no-cad`, `--no-3d`, `--json` | Patch `harness.yaml`, validate, then rebuild CSV/SVG/CAD/3D by default. See section 9. |
| `model3d` | `PROJECT=.`; `--out out\3d` (relative to current directory); `--library`, `--json` | Refuse on errors. Write the four 3D files. Separate from `build`. |
| `render` | `PROJECT=.`; `--out FILE` required; `--sheet 01-assembly`; `--library` | Refuse on errors. Format picked by extension: `.svg` native; `.png`, `.pdf`, `.dxf` via CADCraft. |
| `parts` | `--kind connectors`; optional positional `query`; `--project`, `--library`, `--json` | List library parts. Kinds: `connectors`, `wires`, `terminals`, `seals`, `coverings`, `shields`, `labels`, `cables`. |

Notes:

- `build --out` and `model3d --out` are resolved relative to the current working
  directory (as given). `edit --out` (and MCP `harness_build`/`harness_edit` when `out`
  is omitted) defaults to `<project dir>/out`.
- `render --sheet` accepts any generated sheet name, e.g. `01-assembly`,
  `02-cable-schedule`, `pinout-j1`, `03-wire-list` (or `03-wire-list-1` when paginated),
  `04-bom`.
- `parts` without `--project`/`--library` reads the library compiled into the binary
  (identical to `library/library.yaml`). With `--project`, it uses that project's
  configured library (and a relative `--library` resolves against the project file's
  directory). Without `--project`, a relative `--library` resolves against the current
  directory.
- Query matching is case-insensitive against part id and descriptive fields.

### 4.1 Exit codes

| Code | Meaning |
|---|---|
| `0` | Success, including warnings/info, or optional backend `unavailable` during `build`/`edit`. |
| `1` | Project errors; refused `edit`; failed CADCraft or SolidCraft export; standalone `model3d` with missing/failed SolidCraft; `render` or `build` refused due to project errors. |
| `2` | Load/parse errors (missing/invalid `harness.yaml` or library), invalid CLI usage/arguments, `render`/write failures. |

When `edit` fails after the source has already been written (rebuild I/O failure or
tool failure), the source update remains and exit code is 1.

### 4.2 JSON output

`--json` is supported by `check`, `inspect`, `build`, `edit`, `model3d` and `parts`
(not `render`). Shapes are documented in
[implementation.md](implementation.md#json-output-shapes).

For `build --json` (and MCP `harness_build` with `json: true`), the report echoes
`out_dir` as given and lists `files` as joined paths including `build.json` (appended
after the manifest is written). The on-disk `build.json` is different: it lists payload
files as forward-slash relative paths and excludes itself. See section 10.4.

---

## 5. MCP server

`harness-mcp.exe` speaks newline-delimited JSON-RPC 2.0 on stdin/stdout (MCP stdio
transport). One JSON message per line; responses are one line each. Blank lines and
notifications (messages without `id`) produce no response.

OpenCode configuration example (`opencode.json`):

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

Tools are listed in this order:

| Tool | Arguments | Purpose |
|---|---|---|
| `harness_inspect` | `project?`, `library?`, `json?` | Resolved connectors, splices, cables, wires, twists and lengths. |
| `harness_check` | `project?`, `library?`, `json?` | Diagnostics; `isError` is true when errors exist. |
| `harness_build` | `project?`, `out?`, `library?`, `no_cad?`, `three_d?`, `json?` | Write CSV/SVG/CAD and manifest; `three_d: true` adds 3D. |
| `harness_edit` | `action`, `id` (required); `project?`, `library?`, `to?`, `by?`, `length_mm?`, `by_mm?`, `points?`, `out?`, `no_build?`, `no_cad?`, `no_3d?`, `json?` | Patch `harness.yaml` and rebuild by default; refuses edits leaving errors. |
| `harness_render` | `project?`, `out` (required), `sheet?`, `library?` | Render one sheet to `.svg`/`.png`/`.pdf`/`.dxf`. |
| `harness_parts` | `kind?`, `query?`, `project?`, `library?`, `json?` | Browse the library. |
| `harness_model3d` | `project?`, `out?`, `library?`, `json?` | Simplified 3D model; default `out` is `<project>/out/3d`. |

MCP details:

- `project` defaults to `.`.
- `harness_build` defaults `out` to `<project>/out`.
- `harness_model3d` defaults `out` to `<project>/out/3d`.
- `harness_edit` defaults `out` to `<project>/out`; it rebuilds CAD and 3D by default
  unless `no_build`, `no_cad` or `no_3d` is true.
- `harness_edit` actions: `move_connector`, `move_splice`, `resize_cable`, `set_route`.
  `to`/`by` may be `[x, y]` or `"x,y"`; `points` may be `[[x, y], ...]` or
  `"x,y x,y ..."`; length fields are `length_mm` (target route length) and `by_mm`
  (route-length delta).
- Tool-level failures return a normal `tools/call` result with `isError: true` and a
  text message. This covers load/parse errors, project errors blocking a build/render/
  model3d, refused edits (diagnostics are included in the text, or in JSON when `json`
  is true), missing or blank `action`/`id`, invalid option shapes (e.g. `to`/`by`,
  `length_mm`/`by_mm`, `points`, unknown `kind`, missing `out` for `harness_render`).
- Only protocol-level problems use JSON-RPC `error` objects: malformed JSON (`-32700`),
  missing `method` (`-32600`), unknown method (`-32601`), and unknown tool, missing
  `params.name`, or non-object `params.arguments` (`-32602`).
- `harness_inspect`, `harness_parts`, `harness_render` (on success) and successful
  non-failing builds return `isError: false`. `harness_check` sets `isError` to whether
  errors exist. `harness_build`/`harness_edit` set `isError` when CAD or 3D failed.
- Protocol revision is echoed from `initialize.params.protocolVersion` when supplied,
  otherwise `2025-06-18`. Only `tools` capability is offered.

Minimal stdio exchange (for debugging; agents normally use an MCP client):

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"harness_check","arguments":{"project":"examples/demo"}}}
```

---

## 6. Project file (`harness.yaml`)

YAML keys unknown to the schema are **silently ignored** by serde (there is no
`deny_unknown_fields`). A typo such as `allownce` or `rout` can therefore be accepted
without warning — double-check key names if behaviour surprises you.

### 6.1 Annotated example

```yaml
project: Demo CAN Harness        # required title
revision: A                      # optional, title block / manifest
units: mm                        # only mm supported (E015 otherwise)
description: 4-wire link         # optional subtitle
library: ../../library/library.yaml  # optional path, relative to harness.yaml

defaults:
  end_allowance_mm: 25           # per wire end, added before rounding up
  tolerance_mm: 5                # display tolerance ± value (not added to cut length)
  bend_radius_factor: 5          # required bend radius = bundle OD × factor
  fill_factor: 0.6               # bundle OD = sqrt(Σ od² / fill)
  round_up_mm: 1                 # cut lengths rounded up to this step
  twist_lay_factor: 8            # default lay = factor × twist group OD

nets:
  VBAT:
    description: Battery positive feed
    current_a: 0.8
    voltage_v: 12

connectors:
  J1:
    part: molex-43025-0400       # must exist in library.connectors (E010)
    label: Controller receptacle
    mate: P1                     # optional mating connector in this project
    at: [0, 0]                   # nailboard position mm (derived from routes if omitted)
    angle_deg: 0                 # cable exit direction; 0 = +X (derived from route if omitted)
    end_allowance_mm: 30         # optional override of defaults
    notes: ...

splices:                         # optional splice / branch nodes
  S1:
    at: [120, 0]                 # derived from attached route ends if omitted
    label: Branch splice
    notes: ...

cables:
  C1:
    from: J1                     # connector id or splice id
    to: P1                       # connector id or splice id
    part: multicore-4x22-shielded  # optional purchased multi-core cable part (E018)
    covering: braided-sleeve-8   # covering id in library.coverings (E012)
    shield: shield-braid-85      # optional shield id in library.shields (E016)
    drain: W5                    # optional wire id terminating the shield
    twists:
      CAN: [W3, W4]              # bare list: default lay
      CLK: { wires: [W6, W7], lay_mm: 20 }  # explicit lay
    route: [[0, 0], [140, 0], [140, 60]]   # 2D centreline, first point at `from`
    length_mm: 200               # fallback only when no route/anchors; checked vs route (E071)
    end_allowance_mm: 20         # optional override for both ends
    label: TRUNK                 # optional label text; defaults to cable id
    label_part: label-wrap-12x4  # optional label part id (E017)
    notes: ...

wires:
  W1:
    net: VBAT
    from: J1.1                   # CONNECTOR.CAVITY or splice id
    to: P1.1                     # CONNECTOR.CAVITY or splice id
    wire: pvc-awg22              # wire type id (may be omitted in a multi-core part cable)
    core: 1                      # 1-based core for multi-core `part` cables
    color: red                   # must be offered by wire type / core (E052/E068)
    cable: C1                    # optional; derived from endpoints if omitted (E040/E041)
    label: W1                    # optional; defaults to wire id
    label_part: label-sleeve-core  # optional label part id (E017)
    current_a: 1.0               # optional override of net current
    notes: ...

notes:                           # free text printed on drawings
  - Confirm ratings and sourcing before production.
```

### 6.2 Top-level fields

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `project` | string | yes | — | Project title. |
| `revision` | string | no | none | Revision shown in title block and manifest. |
| `units` | string | no | `mm` | Must be `mm`; other values raise `E015`. |
| `description` | string | no | none | Optional description (inspect output). |
| `library` | path string | no | none | Library YAML path relative to the project file. |
| `defaults` | map | no | see below | Project-wide defaults. |
| `nets` | map id → Net | no | `{}` | Declared nets. |
| `connectors` | map id → connector instance | no | `{}` | Connector instances. |
| `splices` | map id → splice | no | `{}` | Splice/branch nodes. |
| `cables` | map id → cable | no | `{}` | Cable segments between nodes. |
| `wires` | map id → wire | no | `{}` | Individual wires. |
| `notes` | list of strings | no | `[]` | Free-text notes added to every sheet. |

Ordering of map entries is preserved (insertion order) and determines output ordering
(connectors, cables, wires, BOM rows).

### 6.3 `defaults`

| Field | Default | Validation / meaning |
|---|---|---|
| `end_allowance_mm` | `25` | Must be `>= 0` (`E014`); added per wire/cable end before rounding up. |
| `tolerance_mm` | `5` | Must be `>= 0`; display-only `±` tolerance. |
| `bend_radius_factor` | `5` | Must be `> 0`; required bend radius = bundle OD × factor. |
| `fill_factor` | `0.6` | Must be `0.05..=0.95` (`E014`); bundle/twist packing density. |
| `round_up_mm` | `1` | Must be `> 0`; cut lengths are rounded up to a multiple of this. |
| `twist_lay_factor` | `8` | Must be `> 0`; default twist lay = factor × twist group OD. |

### 6.4 `nets`

| Field | Required | Meaning |
|---|---|---|
| `description` | no | Human description. |
| `current_a` | no | Net current in amps; used by `E053`/`E054` if a wire has no `current_a`. |
| `voltage_v` | no | Documentation only. |

### 6.5 Connector instance (`connectors.<id>`)

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `part` | string | yes | — | Connector part id in `library.connectors` (`E010` if missing). |
| `label` | string | no | none | Shown on drawings and in BOM notes. |
| `mate` | connector id | no | none | Mating connector reference in this project (`E030`–`E033`). |
| `at` | `[x, y]` mm | no | derived | Nailboard anchor (cable exit face centre). Derived from attached route ends if omitted; mismatched derived positions raise `E044`. |
| `angle_deg` | number | no | derived | Cable exit direction in degrees; derived from the attached route's first/last segment if omitted. |
| `end_allowance_mm` | number | no | defaults | Override of default allowance for wires/cables at this connector. |
| `notes` | string | no | none | Free text (currently kept in model). |

### 6.6 Splice (`splices.<id>`)

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `at` | `[x, y]` mm | no | derived | Nailboard position. Derived from attached route ends if omitted; mismatch raises `E044`. |
| `label` | string | no | none | Drawing label/BOM description suffix. |
| `notes` | string | no | none | Free text (currently kept in model). |

Splice ids share the connector id namespace; a collision raises `E073`.

### 6.7 Cable (`cables.<id>`)

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `from`, `to` | string | yes | — | Connector id or splice id; must differ (self-loop `E073`) and exist (`E042`). |
| `route` | list of `[x, y]` | no | `[]` | Explicit 2D polyline from `from` to `to`; consecutive duplicate points are dropped. |
| `length_mm` | number | no | none | Positive route-length fallback when `route` and anchors are unavailable; if a route is used too, must match its length within 0.5 mm (`E071`). |
| `covering` | string | no | none | Covering id in `library.coverings` (`E012`). |
| `shield` | string | no | none | Shield id in `library.shields` (`E016`). |
| `part` | string | no | none | Multi-core cable part id in `library.cables` (`E018`). |
| `drain` | wire id | no | none | Wire terminating the shield; must be in this cable (`E065`) and not twisted (`E066`); `W010` if no shield. |
| `twists` | map name → list or `{wires, lay_mm}` | no | `{}` | Twisted wire groups; see section 8.2. |
| `end_allowance_mm` | number | no | connector/default | Override both cable ends (`E046` if negative). |
| `label` | string | no | cable id | Label text for cable label list and drawings. |
| `label_part` | string | no | none | Label part id in `library.labels` (`E017`). |
| `notes` | string | no | none | Free text. |

### 6.8 Wire (`wires.<id>`)

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `from`, `to` | string | yes | — | `CONNECTOR.CAVITY` (e.g. `J1.3`, `J1.A1`) or a declared splice id (`S1`). |
| `net` | string | no | none | Net name; `W008` warns if `nets:` is non-empty and the net is undeclared. |
| `wire` | string | conditionally | `""` | Wire type id in `library.wires` (`E011`). May be omitted only in a cable with a multi-core `part`. |
| `core` | integer ≥ 1 | conditionally | none | 1-based core number when the cable has a `part` (`E067`/`E068`). |
| `color` | string | no | core/wire default | Must be offered by wire type colours when non-empty (`E052`), or match core colour (`E068`). Defaults to core colour, else first wire-type colour, else `natural`. |
| `cable` | cable id | no | derived | Explicit cable membership (`E040` if unknown; `E045` if endpoints disagree). If omitted, exactly one cable whose endpoints match (either direction) is chosen; none or several raise `E040`/`E041`. |
| `label` | string | no | wire id | Label text; duplicates warn `W007`. |
| `label_part` | string | no | none | Label part id in `library.labels` (`E017`). |
| `current_a` | number | no | net current | Overrides the net's current for this wire. |
| `notes` | string | no | none | Free text, included in wire/label lists. |

---

## 7. Part library (`library/library.yaml`)

### 7.1 Library selection and precedence

For a project, the library is chosen in this order:

1. explicit CLI/MCP `--library` / `library` override (for project-loading commands,
   relative paths resolve against the project file's directory; `harness parts`
   without `--project` resolves a relative `--library` against the current directory),
2. the project's `library:` field (relative to the project file),
3. `library.yaml` beside `harness.yaml`,
4. the library compiled into the binary (same content as `library/library.yaml`).

An explicit missing/unparseable library is a load error (CLI exit 2); it does not fall
through. The embedded copy is `include_str!`d at compile time: keep
`library/library.yaml` and the embedded copy in sync (editing the YAML requires a
rebuild of the binary to update the embedded copy).

The seed library contains 8 sections with 64 connectors, 22 wire types, 7 terminals,
3 seals, 13 coverings, 4 shields, 3 labels and 2 multi-core cable parts. Connector
families include Molex Micro-Fit 3.0 / Mini-Fit, JST XH/PH, TE Deutsch DT and D-sub
(DE9/DA15/DB25).

> **Placeholder data warning.** The seed library's electrical ratings, cable
> constructions and sourcing values (MPNs, distributors, URLs, unit costs) are
> conservative defaults/placeholders for demonstrating the workflow. They are not
> verified datasheet or distributor data. Confirm all values before ordering or
> production, and preferably copy and edit the library for your real parts.

### 7.2 Shared `sourcing` block

Every purchasable part section accepts an optional `sourcing` mapping:

| Field | Type | Meaning |
|---|---|---|
| `mpn` | string | Manufacturer part number. |
| `distributor` | string | Distributor name. |
| `url` | string | Product page URL (present in `bom.csv`; omitted from the `04-bom` drawing table). |
| `unit_cost` | number | Cost per BOM unit (each piece, metre, etc.). |

The engine never verifies sourcing data; it copies it into BOM columns.

### 7.3 `connectors`

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `name` | string | yes | — | Display name. |
| `series` | string | no | none | Family/series label. |
| `gender` | enum | yes | — | `receptacle`, `plug`, `header`, `female`, `male`. |
| `cavities` | integer | yes | — | Number of cavities. |
| `rows` | integer | no | `1` | Cavity grid rows; `0` raises `E013`. |
| `cavity_labels` | list of strings | no | `"1".."N"` | Must have exactly `cavities` entries (`E013` otherwise). |
| `terminal` | part id | no | none | Terminal part in `library.terminals`. |
| `seal` | part id | no | none | Seal part in `library.seals`. |
| `wire_range` | `{awg_min, awg_max}` | no | none | Accepted AWG range (inclusive; e.g. `{awg_min: 20, awg_max: 24}`). |
| `current_rating_a` | number | no | none | Continuous current rating per contact; exceeded triggers warning `E054`. |
| `mating` | list of part ids | no | `[]` | Allowed mating part ids; when non-empty, a declared `mate` with an unlisted part raises `E032`. |
| `body` | `{width_mm, depth_mm}` | no | derived | Body outline override for 2D drawings and 3D box. Derived: `columns = ceil(cavities / rows)`; `width = (columns - 1) × cavity_pitch_mm + 6`; `depth = max((rows - 1) × row_pitch + 6, 10)`. |
| `cavity_pitch_mm` | number | no | `3.0` | Horizontal cavity pitch / drawing scale basis. |
| `row_pitch_mm` | number | no | `cavity_pitch_mm` | Vertical row pitch. |
| `notes` | string | no | none | Free text. |
| `sourcing` | block | no | none | Sourcing data. |

### 7.4 `wires`

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `name` | string | yes | — | Display name. |
| `awg` | integer | yes | — | Wire gauge. |
| `conductor_mm2` | number | yes | — | Conductor cross-section (documentation). |
| `od_mm` | number | yes | — | Insulated wire outer diameter, used in bundle/twist sizing and seal OD checks. |
| `insulation` | string | no | none | e.g. `PVC`. |
| `temp_c` | integer | no | none | Temperature rating. |
| `current_a` | number | yes | — | Conservative continuous current rating in a bundle; exceeding raises `E053`. |
| `colors` | list of strings | no | `[]` | Offered colours; when non-empty, wire colour must be one of them (`E052`). |
| `notes` | string | no | none | Free text. |
| `sourcing` | block | no | none | Sourcing data. |

### 7.5 `terminals`

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `name` | string | yes | — | Display name. |
| `wire_range` | `{awg_min, awg_max}` | no | none | Accepted AWG range (`E050` if wire outside). |
| `notes` | string | no | none | Free text. |
| `sourcing` | block | no | none | Sourcing data. |

### 7.6 `seals`

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `name` | string | yes | — | Display name. |
| `wire_range` | `{awg_min, awg_max}` | no | none | Accepted AWG range (`E051`). |
| `od_range_mm` | `[min, max]` | no | none | Inclusive insulation OD range in mm (`E051`). |
| `notes` | string | no | none | Free text. |
| `sourcing` | block | no | none | Sourcing data. |

### 7.7 `coverings`

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `name` | string | yes | — | Display name. |
| `kind` | enum | yes | — | `sleeve`, `tape`, `tube`, `conduit`. |
| `od_mm` | number | yes | — | Outer diameter; becomes the cable's drawn OD when covered. |
| `id_mm` | number | no | none | Inner diameter; bundle OD must fit (`E060` if not, `W006` above 90%). |
| `min_bend_radius_mm` | number | no | none | Minimum bend radius constraint (included in `E061` required radius). |
| `color` | string | no | none | Free text. |
| `notes` | string | no | none | Free text. |
| `sourcing` | block | no | none | Sourcing data. |

### 7.8 `shields`

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `name` | string | yes | — | Display name. |
| `kind` | enum | yes | — | `braid`, `foil`, `spiral`, `foil_braid` (displayed as `foil/braid`). |
| `coverage_percent` | number | no | none | Nominal optical coverage percent (documentation). |
| `notes` | string | no | none | Free text. |
| `sourcing` | block | no | none | Sourcing data. |

### 7.9 `cables` (purchased multi-core jacketed cables)

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `name` | string | yes | — | Display name. |
| `conductors` | integer | yes | — | Number of insulated cores (must be > 0). |
| `awg` | integer | yes | — | Conductor AWG shared by all cores; wires in the cable must match (`E068`). |
| `conductor_od_mm` | number | yes | — | Insulated core OD (> 0; used as wire OD). |
| `jacket_od_mm` | number | yes | — | Overall jacket OD (> 0 and >= `conductor_od_mm`); becomes `bundle_od_mm` and drawn OD when uncovered. |
| `colors` | list of strings | no | `[]` | Core colours in core order; when non-empty its length must equal `conductors` (`E018`). |
| `shield` | string | no | none | Built-in shield description, e.g. `braid`; shown in BOM notes. |
| `min_bend_radius_mm` | number | no | none | Manufacturer minimum bend radius; included in required bend radius. |
| `current_a` | number | no | none | Per-conductor current rating; unset means unlimited (infinity) for checks. |
| `notes` | string | no | none | Free text. |
| `sourcing` | block | no | none | Sourcing data (BOM orders metres of this part). |

Part validation (`E018`): `conductors == 0`, `conductor_od_mm <= 0`,
`jacket_od_mm <= 0`, `jacket_od_mm < conductor_od_mm`, or non-empty `colors` whose
length differs from `conductors` make the part malformed.

### 7.10 `labels`

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `name` | string | yes | — | Display name. |
| `kind` | string | no | none | Label form, e.g. `wrap`, `flag`, `sleeve`. |
| `size` | string | no | none | Printable size/range, e.g. `12 x 4 mm` or `1.5-3.0 mm`. |
| `material` | string | no | none | Material description. |
| `notes` | string | no | none | Free text. |
| `sourcing` | block | no | none | Sourcing data. |

### 7.11 Minimal custom library example

```yaml
connectors:
  my-plug-2:
    name: My 2-way plug
    gender: plug
    cavities: 2
    terminal: my-terminal
    wire_range: { awg_min: 18, awg_max: 22 }
    current_rating_a: 5
    cavity_pitch_mm: 3.5

wires:
  my-wire-20-red:
    name: 20 AWG red wire
    awg: 20
    conductor_mm2: 0.52
    od_mm: 1.8
    current_a: 5
    colors: [red]

terminals:
  my-terminal:
    name: My crimp terminal
    wire_range: { awg_min: 18, awg_max: 22 }

labels:
  my-label:
    name: Wrap label
    kind: wrap
    size: 12 x 4 mm
```

Sections not overridden are absent; to extend the seed library, copy
`library/library.yaml` beside your project and add entries there.

---

## 8. How calculations and validation work

### 8.1 Cable routes, anchors and endpoint tolerances

For each cable, geometry is chosen in this order:

1. **Explicit `route`**: consecutive duplicate points (within 1e-9 mm) are removed. If
   at least two distinct points remain, that polyline is used. If the declared route
   collapses to fewer than two distinct points, `E043` is raised (it does not fall back
   to anchors). If the route is absent (`[]`), continue.
2. **Between anchors**: if both endpoint nodes have a known `at` and are more than
   1e-9 mm apart, the route is a straight line from `from` anchor to `to` anchor.
3. **From `length_mm`**: if `length_mm > 0`, an automatic horizontal route is placed at
   `y = -(auto_row × 80 mm)` from `(0, y)` to `(length_mm, y)`; `auto_row` increments for
   each such cable.
4. Otherwise `E043` (no usable geometry).

Additional route rules:

- `route_length_mm` is the sum of segment lengths.
- If `length_mm` is present, positive, and the route source is not `FromLength`, it must
  match the resolved route length within **0.5 mm**; otherwise `E071`.
- If a connector/splice has no explicit `at`, its position is derived from the attached
  cable route ends. A connector has the cable-exit face at `at`; its body extends
  backwards along the exit direction.
- If a connector/splice has no explicit `angle_deg`, its exit direction is derived from
  the direction of the first/last route segment into the cable.
- If a node with no `at` is attached to cables whose route ends disagree by more than
  **0.5 mm**, `E044` is raised.
- A cable with an explicit route endpoint that differs from the endpoint node's `at` by
  more than **0.5 mm** raises `E044`.
- An auto route between anchors (`BetweenAnchors`) stays implicit in the YAML; moving a
  node changes the straight line automatically. In `ResolvedCable`, the straight line is
  still materialised as the path.
- Routes may turn through any angle, so branch legs can be horizontal/vertical (T
  branch, 90°) or diagonal (Y branch, ±45°) simply by placing the connector/splice
  anchors and route points accordingly. A diagonal leg of `Δx = Δy = 80 mm` has route
  length `80√2 = 113.137… mm` (displayed `113.1 mm`), and its direction is ±45°.

### 8.2 End allowances and cut lengths

Allowance precedence at each end:

1. cable `end_allowance_mm` (applies to both ends),
2. the endpoint connector instance's `end_allowance_mm`,
3. `defaults.end_allowance_mm` (default 25 mm).

Splice endpoints have no connector override, so they use the cable override or the
project default. A wire's own allowance follows the same rule (it uses its cable's
`end_allowance_mm`, else the connector instance override, else the default). If a wire
belongs to no cable, allowances come from its endpoint connectors or defaults.

```text
cable cut_length_mm = round_up(route_length_mm + allowance_from + allowance_to, round_up_mm)
wire  developed_length_mm = route_length_mm × twist_factor      (twist_factor = 1 if untwisted)
wire  cut_length_mm = round_up(developed_length_mm + allowance_from + allowance_to, round_up_mm)
```

`round_up(value, step)` is `ceil(value / step) × step` (with default `step = 1 mm`).
Cut lengths are only computed when the relevant length is > 0; otherwise 0. The
tolerance (`defaults.tolerance_mm`, default 5 mm) is **display metadata only** and is
never added to the cut length. Wires shorter than 50 mm trigger warning `W004`.

Example from `examples/demo`: route 200 mm, allowances 25 + 25 mm, untwisted →
cut 250.0 mm, tolerance ±5 mm. In `examples/shielded-pair`, the CAN pair develops
204.57 mm (factor 1.0229), so cut length rounds up from 254.57 to 255.0 mm.

### 8.3 Bundle sizing and bend radius

Fill factor is clamped to `0.05..=0.95` when sizing (after `E014` validation):

```text
bundle_od_mm = sqrt(Σ wire_od_mm² / fill_factor)        # ordinary cable
bundle_od_mm = cable_part.jacket_od_mm                  # multi-core part cable
draw_od_mm   = covering.od_mm                           # if covering present
draw_od_mm   = bundle_od_mm                             # otherwise (jacket OD for a part)
```

Required bend radius:

```text
ordinary cable, no covering:      required = bundle_od_mm × bend_radius_factor
ordinary cable, with covering:    required = max(bundle_od_mm × bend_radius_factor,
                                                covering.min_bend_radius_mm)
multi-core part, no covering:     required = max(jacket_od_mm × bend_radius_factor,
                                                part.min_bend_radius_mm)
multi-core part, with covering:   required = max(jacket_od_mm × bend_radius_factor,
                                                part.min_bend_radius_mm,
                                                covering.min_bend_radius_mm)
```

At every interior route vertex, the turning angle `θ` is the angle between the incoming
and outgoing segment directions (0° straight, 180° reversal). The largest fillet radius
that fits in the two adjacent segments is:

```text
max_fillet_radius_mm = min(len_prev, len_next) / tan(θ / 2)
```

If `max_fillet_radius_mm + 1e-6 < required_bend_radius_mm`, error `E061` is raised. The
hint reports the tangent length needed on each side: `required × tan(θ / 2)` (i.e.
lengthen both segments or reduce the turn). Corners below 0.01° are ignored.

Covering fit checks: if covering `id_mm` is set, `bundle_od_mm > id_mm` is `E060`;
using more than 90% of `id_mm` is warning `W006`. An uncovered cable with more than one
wire and no multi-core part emits info `I002`.

### 8.4 Twisted groups

A cable's `twists` map has a group name per twisted group. Each group is either a bare
list of wire ids (`CAN: [W3, W4]`) or a mapping with `wires` and optional `lay_mm`
(`CLK: { wires: [W6, W7], lay_mm: 20 }`).

Sizing formulas:

```text
group_od_mm   = sqrt(Σ wire_od_mm² / fill_factor)
orbit_diameter_mm = (od1 + od2) / 2                      # exactly 2 wires
orbit_diameter_mm = mean_od / sin(π / n)                 # n ≥ 3 wires
lay_mm        = lay_override or twist_lay_factor × group_od_mm
twist_factor  = sqrt(1 + (π × orbit_diameter_mm / lay_mm)²)
developed_length_mm = route_length_mm × twist_factor
```

Rules and diagnostics:

- Group must have at least 2 valid wires in the same cable; otherwise `E063`.
- Unknown wire id or wire belonging to another cable: `E062`.
- `lay_mm <= 0` or non-finite: `E063`.
- A wire in more than one twist group: `E064`.
- Lay shorter than `2 × group_od_mm`: warning `W009` (tight twist).
- Twisted wires use the developed length for cut calculation; untwisted wires keep
  `developed = route`. Twisted wires remain individual cut wires (BOM wire rows, notes
  show twist group).

### 8.5 Shields and drain wires

- `cable.shield` selects a library shield (`E016` if unknown) and adds a BOM `Shield`
  row (per cable with wires) whose length is the cable **route** length (not cut).
- `cable.drain` names the wire terminating the shield. It must exist (`E065`), belong to
  this cable (`E065`), and must not be twisted (`E066`). The drain wire gets
  `role: "drain"` in wire list and inspect output.
- A drain wire on a cable without a shield emits warning `W010` (the drain role is still
  applied if the wire is valid).
- Covering and shield lengths use `route_length_mm` (allowances are not added). BOM
  covering row exists only for cables that have at least one wire; a cable with no wires
  emits `W005` if it has a route.

### 8.6 Multi-core jacketed cables (`part:`)

- A cable with `part:` uses a library `cables` entry (`E018` if unknown or malformed).
- Every wire in that cable must set `core: N` (1-based, `1..=conductors`). Missing core
  is `E068`; out-of-range core, duplicate core on the same cable, or core on a cable
  without a multi-core part is `E067`.
- The wire's `wire:` field may be omitted: its type/AWG is derived from the cable part
  (wire-list `wire_part` becomes the cable part id; AWG is `part.awg`). If `wire:` is
  given, its AWG must equal `part.awg` (`E068`).
- Colour defaults to the core's colour in `part.colors[core-1]`; if explicitly set and
  it differs from that core colour, `E068`.
- Unused cores (no wire assigned) emit info `I003` listing core numbers and colours.
- With a part, sizing uses the jacket OD and the part's minimum bend radius (see 8.3);
  a covering still overrides the drawn OD. `I002` is suppressed.
- Each multi-core part cable gets one BOM `Cable` row per cable: quantity is
  `round(cut_length_mm / 10) / 100` metres (i.e. cut mm ÷ 1000, rounded to 2 decimals),
  unit `m`, `length_mm` is the cut length mm, notes include cut length, conductors/AWG,
  used cores and built-in shield if any. Individual cores are not listed as bulk wire
  BOM rows.
- Multi-core examples: `examples/multicore`.

### 8.7 Splices and branches

- Declare `splices:` entries (optional `at`, `label`, `notes`). Splice ids share the
  connector namespace; conflict is `E073`.
- A cable's `from`/`to` may be a connector id or a splice id. A splice must connect at
  least two cables; zero or one cable is `E073`. A cable from a node to itself is
  `E073`.
- Each cable segment resolves its own route/cut length. All endpoints must meet node
  `at` positions within 0.5 mm (`E044`); if `at` is omitted, it is derived from route
  ends and conflicting ends are `E044`.
- A wire endpoint without a dot is interpreted as a splice id if declared; if not a
  splice and not a connector, `E072`; if it names a connector but lacks `.cavity`,
  `E020`. Endpoints with a dot must parse as `CONNECTOR.CAVITY`.
- Wires ending at the same splice on the same net are electrically joined there.
  `W012` warns when a splice has no wire endpoints, or when a net has fewer than two
  wire ends at that splice.
- The assembly drawing draws a concentric marker (`r = 3.2` outer, `r = 1.0` inner) and
  label at each splice. Cable schedule and notes include splice details.
- BOM: one `Splice` / `splice-joint` row per splice that has at least one wire
  endpoint; quantity = number of distinct nets joined there (unit `ea`), notes list
  `S1: NET: W1, W3, ...`. There is no splice/ferrule library part selection yet.
- **T and Y branches**: branch geometry is defined entirely by the attached cable
  routes; no special branch flag is needed.
  - **T branch (90°)**: attach one trunk cable and two branch cables at the splice; route
    each branch perpendicular to the trunk, e.g. `examples/branch` with trunk `J1(0,0) →
    S1(120,0)` and branches to `P1(120,100)` / `P2(260,0)`.
  - **Y branch (±45°)**: place both branch endpoints symmetrically off the trunk axis
    and route straight lines from the splice, e.g. `examples/y-branch` with `S1(120,0)`
    and `P1(200,80)` / `P2(200,-80)`. Each leg is 45° from the trunk and 113.1 mm long;
    connector `angle_deg` values match the diagonal exit directions (`-135` for P1,
    `135` for P2). Auto-routes between anchors produce the same straight legs.
  - Route lengths, segment cuts, splice membership/BOM, assembly centreline
    labels/dimensions (rotated along diagonal legs), connector rotation and 3D tubes all
    follow the angled geometry automatically.

### 8.8 Labels and sourcing

- `label` sets printed text (wire defaults to wire id; cable defaults to cable id).
- `label_part` selects a `library.labels` part (`E017` if unknown).
- `label-list.csv` has one row per wire (in wire order), then one row per cable, with
  label text, part id, description, size, material and entity notes.
- Labels in BOM: all wires/cables that reference the same `label_part` are grouped into
  one `Label` row, quantity = number of labelled entities, unit `ea`, notes
  `for <ids>`, with label part sourcing.
- Any library part with `sourcing` contributes `mpn`, `distributor`, `url` and
  `unit_cost` to its BOM rows.

### 8.9 Other validation checks

This is a working summary; see [diagnostics.md](diagnostics.md) for every code and hint.

| Area | Codes |
|---|---|
| Settings | `E015` units not mm; `E014` invalid defaults; `E090` project has no wires. |
| References | `E010` unknown connector part; `E011` unknown/missing wire type; `E012` unknown covering; `E016` unknown shield; `E017` unknown label part; `E018` bad/unknown multi-core cable part; `E040`/`E041` wire cable membership unknown/ambiguous; `E042` cable endpoint unknown; `E043` cable has no usable geometry. |
| Connector/part structure | `E013` bad cavity labels or rows 0. |
| Cavities/endpoints | `E020` malformed endpoint; `E021` unknown connector; `E022` unknown cavity; `E023` duplicate cavity usage; `E072` unknown splice endpoint. |
| Labels/nets | `W007` duplicate wire label; `W008` undeclared net (when `nets:` non-empty). |
| Current/colour/ranges | `E050` AWG outside connector/terminal wire range; `E051` seal AWG/OD mismatch; `E052` unoffered colour; `E053` current exceeds wire rating; `E054` warning current exceeds connector contact rating; `W004` cut < 50 mm. |
| Mating | `E030` unknown mate; `E031` asymmetric mate; `E032` part not in `mating` list; `E033` cavity count differs. |
| Unused | `I001` unused cavities when connector is used; `W011` connector unused and has no mate. |
| Cables/geometry | `E044` endpoint vs `at` mismatch; `E045` explicit wire endpoints disagree with cable; `E046` negative cable allowance; `E060` bundle does not fit covering ID; `W006` > 90% ID; `E061` bend radius insufficient; `W005` cable has route but no wires; `I002` multi-wire uncovered bundle without part; `E071` `length_mm` vs route mismatch. |
| Twists/drain | `E062` unknown/foreign wire in twist; `E063` fewer than 2 wires or invalid lay; `E064` wire in multiple twists; `W009` tight lay; `E065` drain missing/foreign; `E066` drain twisted; `W010` drain without shield. |
| Splices | `E072` unknown splice endpoint; `E073` splice id conflict, no cable, one cable, or self-loop cable; `W012` splice without real multi-wire net joint. |
| Multi-core | `E018` malformed/unknown part; `E067` core assignment error; `E068` missing core/AWG/colour mismatch; `I003` unused cores. |

---

## 9. Editing a project and rebuilding

`harness edit` (and MCP `harness_edit`) changes `harness.yaml` at the source level and
rebuilds all outputs in one step. It patches only affected `at`, `route` and
`length_mm`
fields; comments, blank lines, formatting and unrelated fields are preserved. The
patched YAML is parsed and resolved first; if it would leave any project error, the edit
is refused (exit 1), diagnostics are shown, and `harness.yaml` is not written.

| Action | CLI | MCP (`harness_edit`) | Effect |
|---|---|---|---|
| Move connector | `--move-connector J1 --to 10,20` or `--by 10,0` | `action: "move_connector", id: "J1", to/by` | Sets connector `at` (rounded to 3 decimals); updates the first/last point of every attached explicit cable route. |
| Move splice | `--move-splice S1 --to 120,10` or `--by 5,-5` | `action: "move_splice", id: "S1", to/by` | Sets splice `at`; updates every attached explicit route endpoint. |
| Resize cable | `--resize-cable C1 --length 270` or `--delta -30` | `action: "resize_cable", id: "C1", length_mm/by_mm` | Changes route length by moving the cable's `to` node (and attached route endpoints) along its last straight leg. |
| Set route | `--set-route C1 --points "0,0 150,0 150,110"` | `action: "set_route", id: "C1", points` | Replaces the cable's route points; node positions are not moved and must already match or validation refuses (`E044`). |

Details and edge cases:

- Move actions: give exactly one of `to` or `by`. `--by` uses the resolved current
  position (explicit or derived); a node with no resolved position needs `--to`.
- Resize cable: give exactly one of target length (`--length` / `length_mm`) or delta
  (`--delta` / `by_mm`). Target route length must be positive.
  - For an explicit route or straight route between anchors, the `to` node moves along
    the last straight leg. If the last leg would become zero or shorter, the edit is
    refused with the minimum possible route length (move the earlier route points, move
    the splice/node, or use `set_route`). For a diagonal Y-branch leg the node moves
    along its 45° direction (e.g. resizing `C2` in `examples/y-branch` from 113.137 to
    127.279 mm moves `P1` from `(200, 80)` to `(210, 90)`).
  - Explicit routes are normalised to their cleaned point list with the new endpoint;
    routes between anchors stay implicit.
  - Moving a splice with `--move-splice` moves the shared endpoint of every attached
    branch route, which may change the branch angles if the outer connectors stay put.
  - A `length_mm`-only auto route (`FromLength`) updates `length_mm` directly.
  - Any existing `length_mm` on a touched cable is kept in sync with the new route
    length so edits never introduce `E071`.
- `--to`/`--by` accept `x,y`; `--points` accepts `x,y x,y ...` (brackets and semicolons
  are tolerated). Coordinates/lengths are rounded to 3 decimals in written YAML.
- Original project must have no errors before an edit (otherwise refused).
- CLI options: `--out DIR` (default `<project dir>\out`), `--library FILE`,
  `--no-build` (update `harness.yaml` only; no outputs, no diagnostics), `--no-cad`
  (skip CADCraft during rebuild), `--no-3d` (skip SolidCraft during rebuild), `--json`.
  The default rebuild writes CSV/SVG/CAD and 3D.
- MCP equivalent: `no_build`, `no_cad`, `no_3d` booleans; `out` defaults to
  `<project>/out`.
- Exit codes: `0` success; `1` refused edit or failed CAD/3D export during rebuild (the
  source may already be updated when only the export fails); `2` load/usage errors.

Safe try-out on a temporary copy in PowerShell:

```powershell
Copy-Item -Recurse examples\demo "$env:TEMP\harness-edit-demo" -Force
target\release\harness.exe edit "$env:TEMP\harness-edit-demo" `
  --resize-cable C1 --length 270 --no-cad --no-3d
target\release\harness.exe edit "$env:TEMP\harness-edit-demo" `
  --move-connector P1 --by 10,-20 --no-build
target\release\harness.exe edit "$env:TEMP\harness-edit-demo" `
  --set-route C1 --points "0,0 150,0 150,110" --no-build
```

The first resize moves `P1` and the last route point so the final leg grows from 60 mm
to 130 mm; source comments remain. The second edit moves `P1` by `(10, -20)` to
`(150, 110)` and updates the attached route endpoint. The `set_route` example then
replaces `C1`'s route with an L route ending at the current `P1` position `[150, 110]`;
endpoints that do not match the nodes are refused with `E044`. Use endpoints matching
each node's current `at` when trying `set_route` on a different source state. Each edit
only updates source until a later rebuild (or the default rebuild when `--no-build` is
not passed), and the patched `harness.yaml` is validated before it is written.

---

## 10. Outputs reference

### 10.1 CSV files

CSV files are plain UTF-8 (no BOM) with a header row, written under the output
directory.

**`wire-list.csv`** header:

```text
item,wire_id,label,net,from,from_terminal,from_seal,to,to_terminal,to_seal,wire_part,awg,color,twist,role,route_length_mm,developed_length_mm,allowance_from_mm,allowance_to_mm,cut_length_mm,tolerance_mm,notes
```

- One row per wire in declaration order.
- `from`/`to`: `CONNECTOR.CAVITY` or splice id.
- `from_terminal`/`from_seal` (and `to_*`): terminal/seal part ids implied by the
  endpoint connector part, blank for splices or when unset.
- `wire_part`: wire type id; for cores of a multi-core cable part, the cable part id.
- `twist`: twist group name or blank; `role`: `drain` or blank.
- Numeric lengths/tolerance are rounded to 1 decimal in CSV.

**`bom.csv`** header:

```text
item,category,part,description,qty,unit,length_mm,notes,mpn,distributor,url,unit_cost
```

Rows are emitted in this order:

1. `Connector` — one per connector instance, qty 1 `ea`; notes include id and label.
2. `Splice` — one per splice with wire endpoints, part `splice-joint`, qty = distinct
   nets joined, `ea`; notes list nets and wires.
3. `Terminal` — one per connector whose part defines a terminal and that has used
   cavities; qty = number of used cavities, `ea`; notes list cavities.
4. `Seal` — same pattern for seals.
5. `Wire` — grouped by `(wire_part, color)` excluding wires in multi-core cable parts;
   qty = wire count, unit `pcs`, `length_mm` = total cut length of the group, notes list
   wire ids and twist groups.
6. `Cable` — one per cable with a multi-core `part`; qty = metres (2 decimals), unit `m`,
   `length_mm` = cut length.
7. `Covering` — one per cable with a covering and at least one wire; qty 1 `pcs`,
   `length_mm` = route length.
8. `Shield` — one per cable with a shield and at least one wire; qty 1 `pcs`,
   `length_mm` = route length, notes mention wire count and drain wire.
9. `Label` — grouped by label part across all wires then cables; qty = labelled entity
   count, `ea`; notes `for <ids>`.

CSV numeric formatting: lengths with 1 decimal; quantities printed as integers when
whole, otherwise plain number (e.g. `0.29`); unit costs with up to 4 decimals and
trailing zeros trimmed.

**`label-list.csv`** header:

```text
item,entity,kind,label,label_part,description,size,material,notes
```

Rows: every wire (`kind=wire`), then every cable (`kind=cable`). `label` defaults to
the entity id; entity notes are copied; part `description`/`size`/`material` are blank
when no valid `label_part` is set.

### 10.2 Drawing sheets

Sheets are built in this order:

| Sheet name | Title | Content |
|---|---|---|
| `01-assembly` | Cable harness assembly — 1:1 nailboard | 1:1 layout. Each cable route is drawn with a centreline, offset outlines at ±`draw_od/2` with flat end caps (when draw OD > 0), segment dimensions (offset to the right of travel by `radius + 10 mm`), and a stacked label at mid-route: `<id>  L=<route>  Ø<draw_od>` plus covering name, `Shield: <name>`, and `Twists: <name> (<wires>); ...`. Labels and dimensions follow the route direction, including diagonal 45° branch legs (rotated to the readable angle). Splices: concentric circles (`3.2`/`1.0` mm) with title above. Connectors with known part and anchor: body outline drawn from `at` backwards along exit direction, scaled 1:1, cavity grid circles/labels, `<id> - <label>` and part name. Notes include standard notes, per-cable allowance/geometry notes, per-twist notes and per-splice notes. |
| `02-cable-schedule` | Cable schedule | Table columns: `Cable, From, To, Route mm, Cut mm, Bundle OD, Draw OD, Bend R, Covering, Shield, Twists`. |
| `pinout-<slug>` | Connector pinout — `<id>` | One sheet per connector with a known part. Face view scaled by `clamp(150 / body_width, 2.5, 6.0)`, marked “not to scale” with cable-side marker, cavity circles/labels, and table columns: `Cavity, Net, Wire, AWG, Color, To` (empty cells shown as `—`). `<slug>` lowercases ASCII alphanumerics and turns runs of other characters into `-`. Title block heading includes `<id> — <part name>`. |
| `03-wire-list` (or `03-wire-list-1`, `-2`, …) | Wire list / cut list (page N) | Wire rows, up to **28 rows per page**. If only one page, name is `03-wire-list`; with more than one page, sheets are `03-wire-list-1`, `03-wire-list-2`, etc. Columns: `Item, Wire, Net, From, To, Wire part, AWG, Color, Twist, Role, Cut mm, Tol ±mm`. |
| `04-bom` | Bill of materials | BOM rows. Columns: `Item, Category, Part, Description, Qty, Unit, Length mm, MPN, Distributor, Unit cost, Notes`. The table **omits the URL** column present in `bom.csv`; the note says ratings/sourcing are defaults to confirm before ordering. |

Sheet sizing and layout:

- Sheet content is placed with its bounding-box minimum at `(15, 70)` mm. The required
  sheet size is `content width + 30 mm` by `content height + 85 mm`.
- Standard landscape sizes are tried in order: A4 (297×210), A3 (420×297), A2
  (594×420), A1 (841×594), A0 (1189×841). If the content exceeds A0, an oversized
  non-standard sheet is used (`max(needed, 1189×841)`), and CADCraft export falls back
  to generic model-space export.
- A 5 mm border is drawn inside the sheet.
- Title block: 185×45 mm, bottom-right (10 mm from right/bottom edges). It shows project
  title, sheet title, `Scale 1:1`, `Units: mm`, revision, `Sheet: <name>`, local date
  (`%Y-%m-%d`), tolerance note, and `Generated by harness — verify before manufacture`.
- Notes are at bottom-left, wrapped; at most 14 lines are shown. Standard notes: units,
  rounding/tolerance statement, 1:1 nailboard warning (“do not scale it — use the wire
  list”), followed by the project's `notes`.
- SVG uses a white background and y-axis inversion; DXF uses R12 (AC1009) and escapes
  special characters (`°`, `±`, `Ø`, em/en dashes, ellipsis).

### 10.3 3D model outputs

`build --3d` writes into `<out>\3d\`; `model3d --out DIR` writes directly to `DIR`:

| File | Content |
|---|---|
| `harness-solidcraft.json` | Deterministic SolidCraft command script (pretty JSON, UTF-8 without BOM). |
| `harness.sc` | SolidCraft design file saved by `solidcraft-cli run`. |
| `harness.stl` | Simplified STL mesh. |
| `harness.png` | 1200×800 isometric PNG preview (no grid/axes). |

The 3D model is deliberately simplified and contains only:

- **Connector body blocks** (`CONN_<id>`): box length = body depth, width =
  max(body width, 1), height = `clamp(depth × 0.8, 6, 24)` mm, front face at `at`,
  rotated by exit direction (including diagonal Y-branch angles such as ±135°), bottom
  at z = 0 (centre at height/2). Dark slate `#1f2937`.
- **Cable/bundle tubes**: one cylinder per cleaned route segment
  (`CABLE_<id>_segN`), radius `max(draw_od / 2, 1)` mm, with a horizontal axis along
  the segment direction (`[ux, uy, 0]`, including ±45° diagonals), plus spherical elbows
  (`CABLE_<id>_elbowK`) at interior vertices, blue `#2563eb`.
- **Splice markers** (`SPLICE_<id>`): one sphere per splice with anchor, radius
  `max(max attached cable draw radius + 1.5, 3.0)` mm, amber `#f59e0b`.

There are **no pins, cavities, terminals, seals, individual wires or wire-level
connections** in the 3D model. Tests assert the generated script contains no
`pin`, `cavity`, `terminal` or `wire_` tokens.

### 10.4 `build.json` manifest

Written last by `build` (and `edit` rebuilds) into the output directory. Its `files`
list contains generated payload files with forward-slash relative paths and **excludes
`build.json` itself**. By contrast, the `build --json` / MCP build report echoes
`out_dir` as given, reports `sheets` as a count, and lists `files` as joined output
paths **including `build.json`**; `cad` and `model3d` statuses are the same in both.
If CADCraft fails partway through the sheet loop, already-exported CAD files stay on
disk and in the lists, `cad.status` is `failed`, and the build exits 1. Example
manifest shape:

```json
{
  "project": "Demo CAN Harness",
  "revision": "A",
  "files": [
    "wire-list.csv",
    "bom.csv",
    "label-list.csv",
    "svg/01-assembly.svg",
    "svg/02-cable-schedule.svg",
    "svg/pinout-j1.svg",
    "svg/pinout-p1.svg",
    "svg/03-wire-list.svg",
    "svg/04-bom.svg",
    "cad/01-assembly.dxf",
    "cad/01-assembly.pdf",
    "cad/01-assembly.png",
    "3d/harness-solidcraft.json",
    "3d/harness.sc",
    "3d/harness.stl",
    "3d/harness.png"
  ],
  "sheets": [
    { "name": "01-assembly", "title": "Cable harness assembly — 1:1 nailboard", "width_mm": 297.0, "height_mm": 210.0, "entities": 123 }
  ],
  "cad": { "status": "written", "files": 18 },
  "model3d": { "status": "written", "files": 4, "bodies": 5 },
  "diagnostics": []
}
```

Statuses:

- `cad`: `written` (with file count), `skipped` (`--no-cad`), `unavailable` (message),
  `failed` (message).
- `model3d`: `written` (files count and bodies), `skipped` (no `--3d`/`--no-3d`),
  `unavailable` (message), `failed` (message).
- `sheets` entries include `name`, `title`, `width_mm`, `height_mm`, entity count.
- `diagnostics` repeats warnings/info (empty when clean). `revision` is `null` when the
  project omits it.

Example manifests from existing outputs are in `examples/<name>/out/build.json`.

---

## 11. Worked examples

All five example projects are validated and regenerated; their `out/` directories
contain the expected outputs. Run them without mutating the source as shown in section 3.

### 11.1 `examples/demo` — simple point-to-point

- Project: Demo CAN Harness, rev A, library `../../library/library.yaml`.
- Nodes: `J1` (Micro-Fit 4-circuit receptacle) at `(0,0)`, angle 0°; `P1` (plug) at
  `(140,60)`, angle −90°.
- Cable `C1`: `J1 → P1`, explicit L route `[0,0] → [140,0] → [140,60]` (200 mm),
  covering `braided-sleeve-8`, no twists/shield.
- Wires W1–W4: 22 AWG PVC, red/black/white/blue, J1.1–4 → P1.1–4; allowances 25+25.
- Results: route 200.0 mm; bundle OD 4.13 mm (4 × 22 AWG OD / fill 0.6); draw OD 8.0 mm
  (covering); required bend radius 24.0 mm (bundle 4.13 × 5 = 20.7, covering min 24);
  each cut 250.0 mm ±5.
- Outputs: 6 sheets (`01-assembly`, `02-cable-schedule`, `pinout-j1`, `pinout-p1`,
  `03-wire-list`, `04-bom`), 18 CAD files, 5 simplified bodies (2 connector boxes + 2
  cable segments + 1 elbow); 9 BOM rows (2 connectors, 2 terminals, 4 wire rows,
  1 covering).

### 11.2 `examples/shielded-pair` — twisted pair, shield, drain

- Project: Shielded CAN Sensor Harness, rev A, 6-circuit Micro-Fit pair, 200 mm route
  with explicit L route (2 segments), covering `braided-sleeve-8`, shield
  `shield-braid-85`, drain `W5`.
- Wires: W1/W2 20 AWG (power/ground), W3/W4 22 AWG white/blue twisted group `CAN`,
  W5 24 AWG green drain (J1.6 → P1.6, note says terminate at J1 and insulate at P1
  unless specified), no net.
- Twist `CAN` (W3, W4): group OD 2.92 mm (2 × 22 AWG), orbit `(od1+od2)/2 = 1.6 mm`,
  default lay `8 × 2.92 = 23.37 mm`, factor `sqrt(1 + (π×1.6/23.37)²) = 1.0229`.
  Developed length `200 × 1.0229 = 204.57 mm`; cut `round_up(204.57+25+25)=255.0 mm`.
  W1/W2 cut 250.0 mm, W5 cut 250.0 mm.
- Cable: bundle OD 4.75 mm (mixed wire ODs / fill 0.6), draw OD 8.0 mm, bend radius
  24.0 mm.
- BOM (11 rows): 2 connectors, 2 terminal rows (qty 5 each, cavities 1,2,3,4,6), 5 wire
  rows (W1 red 250.0; W2 black 250.0; W3 white 255.0 with twist note; W4 blue 255.0;
  W5 green 250.0), 1 covering 200.0 mm, 1 shield 200.0 mm with drain note. `W009` tight
  lay does not trigger (23.37 > 2 × 2.92).

### 11.3 `examples/multicore` — purchased 4-core cable with labels and sourcing

- Project: Multi-core Cable Harness, rev A, 4-core shielded cable, explicit L route
  `[[0,0], [160,0], [160,80]]` from `J1` at `(0,0)` to `P1` at `(160,80)` (resolved
  route 240.0 mm), cut 290.0 mm, part `multicore-4x22-shielded`, no covering.
- Wires W1–W4 omit `wire:`, use `core: 1..4`; colours default from the part
  (red/black/white/blue at 22 AWG); wire-list `wire_part` is the part id.
- Short cable label text is `TRUNK-4C` with `label_part: label-wrap-12x4`; W1 has
  `label_part: label-sleeve-core`; others default label text only.
- Sizing: bundle OD = jacket OD 6.5 mm, draw OD 6.5 mm, required bend radius
  `max(6.5 × 5, part min bend radius) = max(32.5, 32) = 32.5 mm` (part
  `min_bend_radius_mm: 32`).
- Outputs: 7 BOM rows — 2 connectors, 2 terminal rows (qty 4 each), 1 `Cable` row
  `multicore-4x22-shielded` qty `0.29 m` length 290.0 mm with sourcing (`CABLE-4X22-SH`,
  `Placeholder`, URL, unit cost 2.4), 2 `Label` rows (`label-sleeve-core` qty 1 for W1,
  unit cost 0.04; `label-wrap-12x4` qty 1 for C1, unit cost 0.05). Cores are not
  separate bulk wire rows. 6 sheets, 18 CAD files, 5 simplified bodies.

### 11.4 `examples/branch` — trunk split at a splice

- Project: Branch Harness, rev A, nodes `J1` at `(0,0)`, `P1` at `(120,100)`, `P2` at
  `(260,0)`, splice `S1` at `(120,0)`; 3 cables, each covered with
  `braided-sleeve-8`.
- Cables: C1 `J1 → S1` route 120 mm cut 170 mm; C2 `S1 → P1` route 100 mm cut 150 mm;
  C3 `S1 → P2` route 140 mm cut 190 mm (each bundle OD 2.92 mm, draw OD 8.0 mm, bend
  radius 24.0 mm). Allowances 25+25 mm each end.
- Wires: W1/W2 J1.1/1.2 → S1 (VBAT/GND, 22 AWG red/black) cut 170; W3/W4 S1 → P1.1/1.2
  cut 150; W5/W6 S1 → P2.1/1.2 cut 190.
- Splice S1 joins two nets: VBAT (W1, W3, W5) and GND (W2, W4, W6) — `W012` not
  triggered because each net has ≥ 2 wire ends.
- BOM (12 rows): 3 connectors, 1 `Splice` row `splice-joint` qty 2 `ea` with notes
  `S1: VBAT: W1, W3, W5; GND: W2, W4, W6`, 3 terminal rows (qty 2 each, cavities 1,2),
  2 wire rows (pvc-awg22 red qty 3 pcs total length 510.0 mm; black qty 3 pcs 510.0 mm),
  3 covering rows (120.0, 100.0, 140.0 mm). 7 sheets (extra `pinout-p2`), 21 CAD files,
  7 simplified bodies: 3 connector boxes (`J1`, `P1`, `P2`), 3 one-segment cable tubes
  (each route is a straight two-point segment), and 1 splice sphere for `S1`.

### 11.5 `examples/y-branch` — 45° Y branch at a splice

- Project: Y Branch Harness, rev A, nodes `J1` at `(0,0)` (angle 0°), `P1` at `(200,80)`
  (angle −135°), `P2` at `(200,-80)` (angle 135°), splice `S1` at `(120,0)`; 3 cables,
  each covered with `braided-sleeve-8`. The two branch cables leave `S1` at +45° and
  −45° from the trunk axis (a Y branch); a 90° T branch is `examples/branch` (§11.4).
- Cables: C1 `J1 → S1` route 120.0 mm cut 170.0 mm; C2 `S1 → P1` route 113.1 mm
  (`√(80²+80²) = 113.137…`) cut 164.0 mm; C3 `S1 → P2` route 113.1 mm cut 164.0 mm
  (each bundle OD 2.92 mm, draw OD 8.0 mm, bend radius 24.0 mm). Allowances 25+25 mm
  each end.
- Wires: W1/W2 `J1.1/J1.2 → S1` (VBAT/GND, 22 AWG red/black) cut 170; W3/W4
  `S1 → P1.1/P1.2` cut 164; W5/W6 `S1 → P2.1/P2.2` cut 164.
- Splice S1 joins two nets: VBAT (W1, W3, W5) and GND (W2, W4, W6) — `W012` not
  triggered because each net has ≥ 2 wire ends.
- BOM (12 rows): 3 connectors, 1 `Splice` row `splice-joint` qty 2 `ea` with notes
  `S1: VBAT: W1, W3, W5; GND: W2, W4, W6`, 3 terminal rows (qty 2 each, cavities 1,2),
  2 wire rows (pvc-awg22 red qty 3 pcs total length 498.0 mm; black qty 3 pcs
  498.0 mm), 3 covering rows (120.0, 113.1, 113.1 mm). 7 sheets (extra `pinout-p2`),
  21 CAD files, 7 simplified bodies: 3 connector boxes (`J1`, `P1`, `P2`), 3 one-segment
  cable tubes (the diagonal tubes have horizontal axes `[0.707106781, ±0.707106781, 0]`
  and height 113.137 mm), and 1 splice sphere for `S1`. Connector blocks `P1`/`P2` are
  rotated to −135°/135°.

(For exact example geometry see each `examples/<name>/harness.yaml`.)

---

## 12. Workflow for agents and engineers

1. Clarify connectors, signals/currents, wire gauges/colours, routing positions, covering,
   environment, allowances and tolerance.
2. Check the library (`harness parts` / `harness_parts`). Add parts to a project library
   if needed; do not silently invent part ids.
3. Write/edit `harness.yaml` (and optional library YAML).
4. Run `harness check` until there are no errors; read hints and fix the source.
5. Run `harness inspect` to confirm routes, allowances, bundle/draw OD, bend radius,
   twist factors, multicore cores and labels.
6. Run `harness build --3d` (or `build` then `model3d`) to generate CSV, SVG, CAD and 3D.
7. Review the drawings (SVG/PNG/PDF), `wire-list.csv`, `bom.csv`, `label-list.csv` and
   `build.json`; check label/route overlap and validate sourcing/ratings manually.
8. For position/length changes, use `harness edit` / `harness_edit` so comments stay
   intact and outputs rebuild in one step; never edit files under `out/`.

`skills/harness-design/SKILL.md` packages this loop with the diagnostic reference for
coding agents.

---

## 13. Troubleshooting

| Symptom | Likely cause / fix |
|---|---|
| `E044` cable starts/ends at wrong coordinates, or node ends disagree | Make first/last `route` point equal the node `at` (within 0.5 mm), add explicit `at: [x, y]` to the connector/splice, or remove `at` to derive it. `edit --set-route` refuses mismatched endpoints. |
| `E061` bend needs larger radius | Lengthen the two segments adjacent to the corner (needed tangent length per side = `required × tan(θ/2)`), reduce the turn angle by moving nodes, or use thinner wires / smaller bundle / covering with lower minimum bend radius. |
| `E071` declared `length_mm` does not match route | `length_mm` is only an auto-route fallback; remove it when using `route`/anchors or update it. `edit` keeps existing `length_mm` in sync automatically. |
| `E043` no usable geometry | Give `route` with ≥ 2 distinct points, `length_mm > 0` (with no anchors), or `at` on both connectors/splices. A route that collapses to duplicate points does not fall back. |
| `E018` cable part malformed/unknown | Check `library.cables` id and that `conductors > 0`, `conductor_od_mm > 0`, `jacket_od_mm >= conductor_od_mm`, and `colors.len()` is 0 or equals `conductors`. |
| `E067` / `E068` core errors | In a multicore cable, every wire needs `core: 1..=conductors`, unique per cable; `wire:` if present must match part AWG; explicit `color:` must match the core colour (or omit to inherit it). `I003` reminds about unused cores. |
| `E072` / `E073` splice errors | Declare splices under `splices:`; a splice id must not collide with a connector and must connect at least two different cables. Wire endpoints at a splice use the bare splice id, not a dot. |
| `E040` / `E041` wire-cable matching | Add a cable between the wire's endpoint nodes, or set `cable: C1` explicitly; if several parallel cables exist, explicit `cable:` is required. |
| `E045` explicit wire mismatch | A wire's `from`/`to` connectors must match its cable's `from`/`to` in either direction (or use splice endpoints consistently). |
| `E060` / `W006` covering fit | Bundle OD must not exceed covering `id_mm`; above 90% triggers a warning. Use a larger covering or fewer/thinner wires. |
| `E010`–`E017` unknown parts | Run `harness parts --kind <kind>` (connectors, wires, terminals, seals, coverings, shields, labels, cables) and use an existing id, or add it to your library. |
| YAML typo seems ignored | Unknown YAML keys are silently ignored. Compare key names carefully and check resolved output with `inspect`. |
| `CADCraft unavailable` in `build` | Install CADCraft 0.22.1 or set `CADCRAFT_CLI`; `build` still writes CSV/SVG and exits 0. `render` to PNG/PDF/DXF will fail until fixed. |
| `CADCraft export failed` | A CADCraft run returned an error (see message). Other outputs and `build.json` are still written, CAD status `failed`, exit 1. |
| `SolidCraft unavailable` / `model3d` error | Install SolidCraft 0.45.0 or set `SOLIDCRAFT_CLI`. `build --3d` treats missing as non-fatal `unavailable`; standalone `model3d` exits 1. A failing SolidCraft run is fatal (exit 1). |
| Edit refused | The edit would leave project errors (`E044`, collapsed last leg, unknown id, etc.). Nothing was written; see printed diagnostics/hints or `--json` `diagnostics`. Fix source or parameters. |
| `--by` fails on a node | Node has no resolved `at`; use `--to x,y`. |
| Need to re-render one sheet | `harness render <project> --sheet <name> --out path.svg` (or `.png`/`.pdf`/`.dxf` with CADCraft). |
| Unicode looks odd in DXF | R12 writer maps `°→%%d`, `±→%%p`, `Ø→%%c`, em/en dash→`-`, ellipsis→`...`; other non-ASCII becomes `?`. Use ASCII in labels if this matters. |

---

## 14. Current scope and limitations

- Cables run between connectors and/or splices; splices support multi-leg branches
  (including 90° T and 45° Y branches defined by ordinary route polylines) and chained
  splice-to-splice segments. Each cable has one route; wires belong to one cable
  segment and are cut per segment. Wire `via:` waypoints are not implemented.
- One wire per connector cavity; each cavity can be used by only one wire (`E023`).
  Terminals and seals are derived from the connector part; there is no per-cavity
  terminal/seal selection.
- Splice joints are generic `splice-joint` BOM rows; no splice/ferrule library part
  selection yet.
- Labels are text plus a label part; no barcode/2D-code layout. Sourcing is library
  metadata only; there is no live distributor lookup, stock check or ordering.
- Twist groups apply within one cable; a drain wire runs straight and must not be
  twisted.
- 2D drawings are 1:1 millimetres on auto-sized A4–A0 (or oversized) landscape sheets;
  pinout face views are “not to scale”. The 3D model is a simplified layout only
  (connector blocks, cable tubes, splice markers) with no pins/cavities/terminals/wires
  by design. There is no interactive 2D/3D editor and no import back from DXF/STL.
- Multi-core cable parts, shield/covering details and sourcing values in the seed
  library are generic placeholders; verify before manufacture.
