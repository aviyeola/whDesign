# Harness implementation notes

This document describes how the `harness` workspace works internally: the crate
layout, the loading and resolution pipeline, geometry and validation rules, BOM and
drawing generation, the CADCraft and SolidCraft adapters, the CLI and MCP surfaces,
and the source-preserving edit engine. For user-facing concepts, YAML schemas and
worked examples see [user-guide.md](user-guide.md); for the full diagnostic code list
see [diagnostics.md](diagnostics.md).

Workspace metadata: version `0.1.0`, Rust edition 2021, Cargo resolver `2`, license
`MIT OR Apache-2.0`. Dependencies are `serde`, `serde_yaml`, `serde_json`, `indexmap`
(order-preserving project/library maps), `csv`, `clap`, `chrono`, and `thiserror`.
Modules are private to `harness-core` except for the public items described below;
everything is synchronous and file-based.

## 1. Workspace and crate responsibilities

| Crate | Binary / lib | Responsibilities |
|---|---|---|
| `crates/harness-core` | lib `harness_core` | YAML model, library schema/loading, project loading, geometry helpers, resolution, validation checks, BOM/wire/label rows and CSV, backend-neutral drawing IR and sheet builders, SVG writer, source-level edits and YAML patching. |
| `crates/harness-draw` | lib `harness_draw` | Thin SVG preview helpers over the sheet IR: `svg_for`, `write_svg`, `write_svg_files`. Re-exports drawing types and `harness_core::svg`. |
| `crates/harness-cadcraft` | lib `harness_cadcraft` | DXF R12 writer (`dxf::sheet_to_dxf`) and CADCraft CLI adapter (`CadCraft`, version pin, export/plot, PNG previews). |
| `crates/harness-solidcraft` | lib `harness_solidcraft` | Simplified 3D model script builder (`model_commands`) and SolidCraft CLI adapter (`SolidCraft`, version pin, run/snapshot). |
| `crates/harness-cli` | lib `harness_cli` + bin `harness` | Shared operations used by both interfaces: load/resolve, diagnostics formatting, check/inspect/parts JSON/text, build/model3d/render, edit orchestration, argument parsing and exit codes. |
| `crates/harness-mcp` | lib `harness_mcp` + bin `harness-mcp` | Newline-delimited JSON-RPC 2.0 MCP server over stdio. Tool definitions and dispatch wrap `harness_cli` operations. |

`harness-core` modules: `model`, `library`, `project`, `geometry`, `resolve`,
`checks`, `bom`, `drawing`, `svg`, `edit`.

## 2. Loading, model and library

### 2.1 Project and library loading

`harness_core::project::load(path, library_override)`:

1. A directory path becomes `<dir>/harness.yaml`; otherwise the given file is used.
   A missing file yields `LoadError::NotFound`. Read and YAML parse failures yield
   `LoadError::Read` / `LoadError::Parse` (each carries the path).
2. Library precedence:
   - explicit `library_override` (CLI `--library` / MCP `library`), resolved against
     the project file's directory when relative;
   - otherwise the project's `library:` field, resolved relative to the project file;
   - otherwise a sibling `library.yaml` beside the project file, if it exists;
   - otherwise the seed library embedded at compile time with
     `include_str!("../../../library/library.yaml")`.
3. Returns `Loaded { project, library, project_path, library_path }`.
   `library_path` is `None` only for the embedded library.

`Library::load` reads and parses a library YAML into `Library` with `IndexMap`
sections: `connectors`, `wires`, `terminals`, `seals`, `coverings`, `shields`,
`labels`, `cables`. Errors are `LibraryError::{Read, Parse}`. `Library::embedded()`
parses the embedded copy of `library/library.yaml`; keep that file in sync with the
compiled copy. The seed library uses YAML anchors/aliases; ratings, cable
constructions, labels and sourcing data are placeholders.

### 2.2 Project model (`model.rs`)

`Project` deserializes from `harness.yaml` with defaults:
`units: mm`, empty `nets`, `connectors`, `splices`, `cables`, `wires`, `notes`, and
optional `revision`, `description`, `library`.

`Defaults` (all optional in YAML): `end_allowance_mm = 25`, `tolerance_mm = 5`,
`bend_radius_factor = 5`, `fill_factor = 0.6`, `round_up_mm = 1`,
`twist_lay_factor = 8`.

Project entity shapes:

- `ConnectorInstance`: required `part`; optional `label`, `mate`, `at`, `angle_deg`,
  `end_allowance_mm`, `notes`. `at` is `[x, y]` mm; `angle_deg` is the exit direction.
- `Splice`: optional `at`, `label`, `notes`. Connectors and splices share one id
  namespace.
- `Cable`: required `from`, `to`; optional `covering`, `route` (list of `[x, y]`),
  `length_mm`, `end_allowance_mm`, `shield`, `part`, `drain`, `twists`, `label`,
  `label_part`, `notes`. A twist entry is either a bare wire list or
  `{wires, lay_mm}` (`model::Twist`).
- `Wire`: required `from`, `to`; optional `net`, `wire`, `core`, `color`, `cable`,
  `label`, `label_part`, `current_a`, `notes`. Endpoints are
  `CONNECTOR.CAVITY` or a splice id.
- `Net`: optional `description`, `current_a`, `voltage_v`.
- `Diagnostic`: `severity` (`error`, `warning`, `info`), `code`, `message`, optional
  `entity` and `hint` (omitted from JSON when `None`). Constructors
  `Diagnostic::error/warning/info` plus `.at(entity)` and `.hint(...)`.

`library.rs` defines `ConnectorPart` (`name`, `gender`, `cavities`, `rows = 1`,
optional `cavity_labels`, `terminal`, `seal`, `wire_range`, `current_rating_a`,
`mating`, `body`, `cavity_pitch_mm = 3`, `row_pitch_mm`, `notes`, `sourcing`),
`WireType`, `TerminalPart`, `SealPart`, `Covering` (`od_mm`, optional `id_mm`,
`min_bend_radius_mm`), `Shield`, `LabelPart`, and `CablePart` (conductors, AWG,
conductor/jacket OD, colours, optional shield, minimum bend radius, sourcing).
Derived helpers: cavity labels default to `1..=cavities`; connector columns are
`ceil(cavities / rows)`; default body size is `(columns-1)*pitch + 6` by
`max((rows-1)*row_pitch + 6, 10)` mm. `WireRange { awg_min, awg_max }` checks inclusive
AWG bounds and formats `"<min>-<max> AWG"`. `Sourcing` fields (`mpn`, `distributor`,
`url`, `unit_cost`) are optional and never verified.

`geometry.rs` provides `Point` (add/sub/mul/dot/normalize/left normal/angle/
from-angle/lerp), `Bounds`, `polyline_length`, `clean_polyline`, `offset_polyline`,
`arc_points`, `turn_angle_deg`, `max_fillet_radius`, `point_along`, and `round_up`.
`clean_polyline` drops consecutive points within `1e-9` mm. `round_up(v, step)` is
`ceil(v/step)*step` (returns `v` when `step <= 0`). `point_along` walks cleaned
segments and returns the point and direction at a distance.

## 3. Resolution pipeline (`resolve.rs`)

`resolve(project, library) -> Resolved` is a pure function over cloned/loaded data.
`Resolved` stores the project, library, ordered maps of `ResolvedConnector`,
`ResolvedSplice`, `ResolvedCable`, `ResolvedWire`, and `diagnostics`. Project and
library map order is preserved by `IndexMap`, giving deterministic output order.
Resolution never panics on invalid references; it emits diagnostics and leaves
unresolved fields `None`/empty.

Helpers on `Resolved`: `error_count`, `warning_count`, `has_errors`,
`terminal_for(ep)`, `seal_for(ep)`, `terminal_id_for(ep)`, `seal_id_for(ep)`.

Passes, in order:

1. **Connectors** — look up each `part` (`E010` if unknown); validate cavity labels
   count and nonzero rows (`E013`); resolve endpoint allowance
   `instance.end_allowance_mm.unwrap_or(defaults.end_allowance_mm)`; copy explicit
   `at` and `angle_deg` (exit direction as a unit vector).
2. **Splices** — flag ids colliding with connector ids (`E073`); copy explicit `at`.
3. **Cables** — validate endpoints exist (`E042`) and differ (`E073`); record the
   cable on splice endpoints; pick geometry (below); check `length_mm` agreement
   (`E071`, tolerance 0.5 mm, except the `FromLength` fallback); resolve `covering`
   (`E012`), `shield` (`E016`), multi-core `part` (`E018`, including malformed part:
   non-positive conductors/ODs, jacket OD smaller than conductor OD, or a colours list
   whose length differs from conductors), `label_part` (`E017`). Compute endpoint
   allowances and rounded cut length:
   `cut = round_up(route_length + allowance_from + allowance_to, defaults.round_up_mm)`
   when route length > 0, else 0.
   Allowance precedence per end: cable `end_allowance_mm` > endpoint connector
   override (if the endpoint is a connector) > project default.
4. **Node anchor derivation** — for every cable path with at least two points, feed
   the first point/direction into the `from` node and last point/direction into the
   `to` node. A connector or splice with no explicit `at` takes the first reference;
   references further than 0.5 mm apart emit `E044`. Missing `exit_dir` takes the
   first reference direction (`splices` also get a direction for drawing). Explicit
   `at` is kept even when derived references disagree; `checks` later compares route
   endpoints to explicit anchors (`E044`).
5. **Wires** — resolve `from`/`to` endpoints (`resolve_endpoint`):
   - a bare id present in splices becomes a splice endpoint;
   - a bare id that is neither a known splice nor a connector emits `E072` (unknown
     splice) unless it looks like a connector id; a raw `CONNECTOR.CAVITY` parses by
     `rsplit_once('.')`; malformed shapes (`E020`), unknown connectors (`E021`) and
     unknown cavities (`E022`) are diagnosed.
   Determine the cable: explicit `wire.cable` must exist (`E040`), otherwise unique
   cable matching endpoints in either direction; zero matches is `E040`, multiple
   matches is `E041`. Resolve wire type: explicit `wire` id (`E011` if unknown), or
   if omitted and the wire's cable has a multi-core `part`, synthesize a `WireType`
   from the cable part (conductor OD, AWG, colours, part current rating; part id is
   used as `wire_type_id`). Omitted `wire` without a multi-core cable part is
   `E011`. Validate `label_part` (`E017`).
   Core assignment (only meaningful with a multi-core cable): `core` outside
   `1..=conductors`, duplicate core in the same cable, or `core` on a cable with no
   multi-core part are `E067`; a wire in a multi-core cable that omits `core` is
   `E068`, as are AWG or explicit colour mismatches against the part. Colour
   precedence: explicit `wire.color` > part core colour > first colour of wire type
   > `natural`. Label text defaults to the wire id. A multi-core wire inherits the
   cable route length; otherwise the wire's route length is 0 until assigned to a
   cable. Wire allowances: if in a cable, cable `end_allowance_mm` override > the
   endpoint connector's allowance > default (a splice endpoint falls back to
   default); if not in a cable, connector allowance > default. Cut length is
   rounded up from routed/developed length plus allowances when route length > 0.
   Current: wire override > declared net current. `reversed` is true when the
   cable's `from/to` are the reverse of the wire's endpoint connectors (orientation
   is recorded, not used to swap physical values). Wires start with
   `developed_length = route_length`, twist factor 1.
6. **Splice membership** — append every wire that ends at a splice to that splice's
   `wires` list (deduplicated).
7. **Unused cores** — for each multi-core cable with wires, compare used `core`
   numbers against `1..=conductors`; unused cores emit `I003` with core number and
   colour when known.
8. **Twists, shield drain** — per cable:
   - Validate each twist group (`E062` unknown wire or wire not in this cable;
     `E063` fewer than two distinct valid wires; `E064` wire already in another
     twist group). Skip invalid groups.
   - For `n` wires with ODs `od_i`: group OD = `sqrt(Σ od_i² / fill)` where
     `fill = defaults.fill_factor.clamp(0.05, 0.95)`. Orbit diameter = mean OD for
     `n > 2` divided by `sin(π/n)`; for exactly two wires it is
     `(od_1 + od_2) / 2`. Lay = explicit `lay_mm` or
     `defaults.twist_lay_factor * group_od`. Invalid non-positive/non-finite lay is
     `E063`.
   - Ratio = `π * orbit_diameter / lay`; twist factor =
     `sqrt(1 + ratio²)`. A lay tighter than `2 * group_od` emits `W009`.
   - Twisted wires get `twist = group name`, that factor, developed length =
     `route_length * factor`, and cut length rerounded from developed length plus
     allowances (when developed length > 0). Store the resolved group on the cable.
   - `drain` must name a wire in this cable (`E065`); it must not be in a twist group
     (`E066`); no shield emits `W010`. The valid drain wire gets `role = "drain"`.
9. **Bundle sizing** — for a multi-core cable part: bundle OD = jacket OD; base bend
   radius = `jacket_od * bend_radius_factor`; required radius = `max(base,
   part.min_bend_radius, covering.min_bend_radius if covered)`; draw OD = covering
   OD if covered else jacket OD. For ordinary cables: bundle OD =
   `sqrt(Σ wire_od² / fill)` (0 when no typed wires); with covering, draw OD =
   covering OD and required radius = `max(bundle_od * factor,
   covering.min_bend_radius)`; without covering, draw OD = bundle OD and required
   radius = `bundle_od * factor`. `bend_radius_factor` is clamped to `>= 0`.
10. **Structural checks** — call `checks::run_checks` with the resolved maps and
    append diagnostics.

### 3.1 Route selection

Cable geometry is chosen in this priority:

1. **Explicit route** (`RouteSource::Explicit`): clean consecutive duplicates
   (`clean_polyline`, `1e-9` tolerance). If fewer than two distinct points remain,
   emit `E043`.
2. **Between anchors** (`RouteSource::BetweenAnchors`): both endpoint nodes have an
   explicit anchor `at` and their distance is `> 1e-9`; path is `[from, to]`.
   Because this branch is tested as a pair, two anchors that coincide do **not**
   fall through to `length_mm`; they leave the source unset and produce `E043`.
3. **From length** (`RouteSource::FromLength`): `length_mm > 0` only. Each such cable
   receives a horizontal synthetic path at `y = -80 * auto_row`, starting at
   `(0, y)` and ending at `(length, y)`, where `auto_row` counts cables using this
   fallback in map order. (This is only a placeholder geometry for unanchored
   projects; normally anchors or routes are supplied.)

If no source is usable, `E043`. A zero-length path with a source also emits `E043`.
When `length_mm` is positive, the source is not `FromLength`, and
`|length_mm - route_length| > 0.5`, emit `E071`.

Routes are arbitrary 2D polylines: segments may run at any angle, so T branches (90°
legs) and Y branches (±45° legs) resolve with the same code path as orthogonally routed
harnesses. No branch-angle field or special diagnostic exists; only endpoint matching
(`E044`), route length agreement (`E071`) and bend radius (`E061`) apply. For example,
`examples/y-branch` uses `S1(120,0)` with branch endpoints `P1(200,80)` and
`P2(200,-80)`, giving 113.13708498984761 mm diagonal legs and exit directions −135°/135°.

### 3.2 Geometry helpers used at resolution

- Lengths are Euclidean sums over cleaned polyline segments.
- Bend capacity at an interior vertex uses `max_fillet_radius`: turn angle between
  incoming and outgoing unit directions (`acos` of clamped dot product; 0 for
  straight, 180 for reversal), tangent half-angle, and
  `min(adjacent segment lengths) / tan(angle/2)`. `route_bends(path)` yields
  `(index, angle_deg, max_radius)` for each interior vertex, using 1-based route
  point indices in diagnostics.

## 4. Validation (`checks.rs`)

`run_checks` inspects the project defaults, resolved maps and wires. Severity is
encoded in each diagnostic; errors block builds/rendering/3D/edits.

- **Project settings**: `units` must be `mm` (`E015`); defaults bounds (`E014`:
  end allowance ≥ 0, tolerance ≥ 0, bend radius factor > 0, fill factor 0.05–0.95,
  round-up > 0, twist lay factor > 0); no wires (`E090`).
- **Mating**: unknown mate (`E030`); non-reciprocal `mate` (`E031`); part `mating`
  list incompatibility when non-empty (`E032`); cavity count mismatch (`E033`).
- **Cavity usage**: same connector cavity used by two wires (`E023`, recorded on
  the later wire in map order). Per wire: duplicate label warning (`W007`); wire
  net not declared when the project declares any nets (`W008`); cut length under
  50 mm (`W004`); colour not offered by wire type when colours are listed (`E052`);
  current above wire type rating (`E053`); connector wire range mismatch (`E050`);
  current above connector part `current_rating_a` warning (`E054`); terminal wire
  range mismatch (`E050`); seal wire range or insulation OD range mismatch (`E051`).
- **Unused cavities/connectors**: partially used connector lists unused cavity
  labels (`I001`); a connector used by no wire and having no mate warns (`W011`).
- **Splices**: no cable attached (`E073`); fewer than two cables (`E073`); no wire
  endpoints (`W012`); for each net represented by splice endpoints, fewer than two
  wires on that net (`W012`; wires with no net are grouped as `(no net)`). Attached
  branch routes may approach the splice at any angle (T 90°, Y ±45°, etc.); angle is
  not validated, only route endpoint coincidence with the splice `at` (`E044`).
- **Cables**: route endpoint farther than 0.5 mm from each attached endpoint's
  explicit `at` (`E044`); negative cable `end_allowance_mm` (`E046`); cable with
  path but no wires warns (`W005`). With covering having `id_mm`: bundle OD larger
  than ID (`E060`), or above 90% of ID (`W006`). Without covering and with more
  than one wire (and no multi-core part), emit info `I002`. For each route bend,
  if available fillet radius is below required bend radius (epsilon `1e-6`), emit
  `E061` with the tangent length hint. Finally each explicitly assigned wire's
  endpoint connector ids must match the cable's `from/to` in either direction
  (`E045`).

Diagnostic codes are documented in [diagnostics.md](diagnostics.md). `E054` has
`Severity::Warning` and is listed in that document's Warnings table.

## 5. BOM, wire list, label list and CSV (`bom.rs`)

All rows use insertion-ordered `IndexMap` traversal and receive a 1-based `item`.

### 5.1 Wire list (`wire_list`, `wire_list_csv`)

One row per resolved wire in project wire order with columns: `item`, `wire_id`,
`label`, `net`, `from`, `from_terminal`, `from_seal`, `to`, `to_terminal`, `to_seal`,
`wire_part`, `awg`, `color`, `twist`, `role`, `route_length_mm`,
`developed_length_mm`, `allowance_from_mm`, `allowance_to_mm`, `cut_length_mm`,
`tolerance_mm`, `notes`. Terminal/seal ids come from the connector part at each
connector endpoint; splice endpoints leave them blank. Length fields are rounded to
0.1 mm (`round1`) and formatted `{:.1}`. CSV output is UTF-8 without BOM via the
`csv` crate, which quotes fields when needed.

### 5.2 Bill of materials (`bom_rows`, `bom_csv`)

Rows are appended in this order, each carrying `category`, `part`, `description`,
`qty`, `unit`, optional `length_mm`, `notes`, and sourcing fields
(`mpn`, `distributor`, `url`, `unit_cost`):

1. **Connector** (`ea`, qty 1) per connector in project order; description is the
   library name or raw part id; sourcing from connector part.
2. **Splice** (`splice-joint`, `ea`, qty = number of distinct nets joined, one row per
   splice with wires): groups splice wires by net (missing net shown as
   `(no net)`), description `Wire splice joint — <label>` or `Wire splice joint`,
   notes `<sid>: <net>: W1, W2; ...` in insertion order. No sourcing.
3. **Terminal** (`ea`): one row per connector whose part names a terminal and that
   has at least one used cavity; qty = number of distinct used cavities; notes list
   cavities; sourcing from library terminal.
4. **Seal** (`ea`): analogous per connector with a seal part and used cavities.
5. **Wire** (`pcs`): group non-multicore wires by `(wire_part, color)` in first-seen
   order. Qty = wire count, `length_mm` = sum of cut lengths; description
   `<wire name> — <color>` (or `<part> — <color>`); notes list wire ids, colour and
   `W1 twisted twistName` entries. Multicore wires are excluded because they are
   bought with the cable.
6. **Cable** (`m`): one row per cable with a multi-core part. Quantity is
   `(cut_length_mm / 10).round() / 100` (metres at two decimals), `length_mm` is the
   cut length, description is the part name, notes include cut mm, conductor count,
   AWG, used core numbers, and part shield if any; sourcing from cable part.
7. **Covering** (`pcs`, qty 1): one row per covered cable that has wires; part is
   cable covering id (falling back to covering name), description covering name,
   `length_mm` = route length, notes `<cid>: <kind> (<route> mm route)`; sourcing
   from covering.
8. **Shield** (`pcs`, qty 1): one row per shielded cable with wires; `length_mm` =
   route length, notes `<cid>: over N wire(s)` plus `(drain W#)` if declared.
9. **Label** (`ea`): group label-part users across wires (project order) and then
   cables by label-part id, in first-seen order. Qty = number of entities using the
   part; description part name; notes `for W1, C1, ...`; sourcing from label part.

CSV columns are `item`, `category`, `part`, `description`, `qty`, `unit`,
`length_mm`, `notes`, `mpn`, `distributor`, `url`, `unit_cost`. Formatting:
counts/quantities use trimmed numbers (`trim_num`: integers without decimals,
otherwise Rust's default float display), lengths use one decimal (`fmt1`), unit costs
use up to four decimals with trailing zeros/dot trimmed (`fmt_cost`), empty optional
lengths/costs are blank.

### 5.3 Label list (`label_list`, `label_list_csv`)

Rows list all wires first (in wire order), then all cables (in cable order):
`item`, `entity` (wire/cable id), `kind` (`wire`/`cable`), `label` (wire label or
cable `label` falling back to cable id), `label_part`, and the label part's
`description`/`size`/`material`, plus wire/cable notes. Unknown label parts have
already been diagnosed and yield blank part fields.

## 6. Drawing IR and 2D sheets (`drawing.rs`)

### 6.1 Sheet IR

`Sheet { name, title, width, height, entities }`. Logical layers (`Layer`):

| Layer | DXF name | SVG colour | Width mm | Dashed |
|---|---|---|---|---|
| `Outline` | `HARNESS-OUTLINE` | `#111111` | 0.5 | no |
| `Center` | `HARNESS-CENTER` | `#0b7f99` | 0.25 | yes |
| `Connector` | `HARNESS-CONNECTOR` | `#1f3f8f` | 0.45 | no |
| `Cavity` | `HARNESS-CAVITY` | `#1f3f8f` | 0.3 | no |
| `Text` | `HARNESS-TEXT` | `#111111` | 0.0 | no |
| `Dimension` | `HARNESS-DIM` | `#4d4d4d` | 0.2 | no |
| `Title` | `HARNESS-TITLE` | `#111111` | 0.4 | no |
| `Table` | `HARNESS-TABLE` | `#111111` | 0.2 | no |
| `Notes` | `HARNESS-NOTES` | `#222222` | 0.25 | no |

Entities are `Line`, `Polyline { points, closed }`, `Circle`, and `Text { at, height,
text, anchor, rotation_deg, bold }`. `TextAnchor` is `Start`/`Middle`/`End`.
Helpers include `line`, `polyline`, `rect`, `circle`, `text`, `text_centered`,
`add_aligned_dimension`, `add_table`, `entity_bounds`, `estimate_text_width`
(`chars * height * 0.62`), and `slug` (ASCII lowercase with single dashes).

All drawing coordinates are millimetres at 1:1 in model space. Y increases upward
in model space; SVG flips Y.

### 6.2 Sheet sizing and finalization

Standard landscape sizes in mm: A4 `297×210`, A3 `420×297`, A2 `594×420`, A1
`841×594`, A0 `1189×841`. `choose_sheet(needed_w, needed_h)` picks the first size
that fits with 1e-6 slack, else returns `(max(needed_w, 1189), max(needed_h, 841))`
(oversized custom sheet). `finalize_sheet`:

- measures geometry bounds, adds 30 mm width and 85 mm height padding, chooses the
  sheet, translates geometry so its minimum sits at `(15, 70)` (leaving room for
  notes below/bottom margin);
- draws a border rectangle `(5,5)` to `(w-5,h-5)`;
- draws the title block bottom-right: 185×45 mm, rows divided at y=38.5, 30, 21.5,
  with project name (bold), sheet title, `Scale 1:1`, `Units: mm`, `Rev: <rev or ->`,
  `Tol: see notes`, `Sheet: <name>`, local date `YYYY-MM-DD`, and the note
  `Generated by harness — verify before manufacture`;
- places notes bottom-left starting at `(15, 56)` in 3.3 mm line steps, font 2.2 mm;
  wraps each note to available width (`tb_x - 25` mm, at least 24 chars), prefixes
  the first line `N. ` and continuation lines with three spaces, and caps the total
  at 14 lines.

Standard notes always begin with the mm/rounding/tolerance note and the 1:1
nailboard warning, followed by project `notes`.

### 6.3 Sheets produced and order

`build_sheets` returns, in order:

1. `01-assembly` — 1:1 nailboard assembly. Connector bodies and cavities are drawn
   at their anchors/directions; cables are drawn as offset outline + centerline with
   cable labels, dimensions per segment, route labels and covering/shield/drain and
   twist annotations; splices are marked with labels and notes. Dimensions and cable
   labels use the route path and draw OD; label/dimension text rotates to the readable
   direction so diagonal Y-branch legs (45°) render along the route.
2. `02-cable-schedule` — table of cables: Cable, From, To, Route mm, Cut mm,
   Bundle OD, Draw OD, Bend R, Covering, Shield, Twists.
3. One `pinout-<slug(connector id)>` per connector that has a known part, in project
   connector order — body/cavity layout with pinout table, wire ids, net, colour,
   gauge, twist/role, and connector notes/mate/labels.
4. `03-wire-list` — wire/cut list table. Paginated 28 rows per page; one page keeps
   the name `03-wire-list`, multiple pages become `03-wire-list-1`,
   `03-wire-list-2`, … with titles `Wire list / cut list (page N)`. Empty projects
   still produce one empty page.
5. `04-bom` — bill of materials table with columns Item, Category, Part,
   Description, Qty, Unit, Length mm, MPN, Distributor, Unit cost, Notes, plus the
   placeholder-sourcing disclaimer subtitle.

Table cells are truncated by `truncate_chars` to the column's fitting character
count, ending with `…` when truncated (or `…` alone for width ≤ 1). BOM qty uses the
same trim rule as CSV; costs are formatted like CSV.

### 6.4 SVG writer (`svg.rs`, `harness-draw`)

`sheet_to_svg` emits XML with millimetre `width`/`height` and a matching `viewBox`,
a `<title>title — name</title>`, and a white background `<rect>`. Model Y is flipped
(`y_svg = height - y_model`). Lines/polylines/circles use the layer's stroke colour
and width, round caps/joins, and `stroke-dasharray="3 1.5"` for dashed layers.
Text uses Arial/Helvetica sans-serif, the layer colour, `text-anchor`
start/middle/end, bold when requested, and a `rotate(-angle x y)` transform for
rotated text. XML special characters `& < > " '` are escaped. `harness-draw` writes
one `<sheet name>.svg` per sheet and creates parent directories.

### 6.5 DXF R12 writer (`harness-cadcraft/src/dxf.rs`)

`sheet_to_dxf` writes ASCII DXF `AC1009` (R12) model space:

- HEADER: `$ACADVER=AC1009`, `$INSBASE`, extents (`$EXTMIN`/`$EXTMAX` from geometry
  bounds, or sheet origin/size if empty), `$LIMMIN`/`$LIMMAX` to sheet size,
  `$MEASUREMENT=1` (metric).
- TABLES: `LTYPE` with `CONTINUOUS` and `DASHED` (pattern 3.0, -1.5; total length
  4.5); `LAYER` table for all nine layers with ACI colour (outline/text/title/table/
  notes = 7, center = 4, connector/cavity = 5, dimension = 8) and linetype; `STYLE`
  table for `ARIAL` (`arial.ttf`) and `ARIALBD` (`arialbd.ttf`).
- Empty BLOCKS, then ENTITIES: `LINE`; old-style `POLYLINE` (flag 66=1, vertices as
  `VERTEX`, flag 70=1 for closed, terminated by `SEQEND`; polylines under 2 points
  skipped); `CIRCLE`; `TEXT` with height, rotation, style, justification
  (`72` 0/1/2 from anchor) and a second alignment point only when not start-aligned.
  Group codes are right-aligned to width 3; coordinates rounded to 0.001 mm.

DXF text is ASCII-only and escaped: CR/LF become spaces, `°→%%d`, `±→%%p`,
`Ø`/`⌀→%%c`, em/en dash → `-`, ellipsis → `...`, NBSP → space, other non-ASCII
→ `?`. (SVG keeps Unicode.)

## 7. External backends

### 7.1 CADCraft (`harness-cadcraft/src/lib.rs`)

Pinned version `0.22.1` (`PINNED_VERSION`). Discovery order: `CADCRAFT_CLI` env (if
non-empty) → `PATH` entries for `cadcraft-cli(.exe)` → common locations
(`%LOCALAPPDATA%/Programs/CADCraft`, `%LOCALAPPDATA%/CADCraft`, `C:\Program Files\CADCraft`,
`D:\Program Files\CADCraft`, `~/.local/bin`, `./.tools/cadcraft`). The adapter runs
`--version`, extracts the first dotted numeric token (trimming a leading `v`), and
requires exact equality with the pin unless `HARNESS_CADCRAFT_ANY_VERSION` is set.
Windows child processes use `CREATE_NO_WINDOW`.

`CadError` variants: `NotFound`, `Spawn`, `BadVersion`, `Version`, `Io`,
`CommandFailed`, `UnknownFormat`.

`export_sheet(sheet, out_dir)` exports `dxf`, `pdf`, `png` three files per sheet,
named by sheet name. `export_sheet_as(sheet, out_dir, stem, format)` exports one
format (`format` trimmed of `.` and lowercased) and returns its path; `pdf`/`png`
alone do not produce a DXF.

Both call the internal `export`:

1. Validate formats (`dxf`/`pdf`/`png`, else `UnknownFormat`) and create the output
   directory.
2. Write the DXF R12 text from the sheet IR to a uniquely named temp file in the
   system temp directory (`harness-<pid>-<nanos>-<safe stem>.dxf`).
3. Map the exact sheet size to a CADCraft paper name (`paper_for`, within 0.5 mm):
   A4, A3, A2, A1, A0, Letter `279.4×215.9`, ANSI B `431.8×279.4`.
   - **Standard paper**: one `cadcraft-cli run <temp>` invocation with one `--cmd
     plot <json>` per PDF/PNG (`device`: `CADCraft PDF` / `CADCraft PNG`, `paper`,
     `landscape: true`, `plotArea: "limits"`, `scale: 1`, `center: true`,
     `lineweights: true`, `path`), plus `--save <stem>.dxf` when DXF is requested.
     This is the one-run plot path; `--save` and each format appear once.
   - **Oversized/non-standard**: fall back to model-space `--export`, one
     `cadcraft-cli run <temp>` per format (and a separate run for DXF `--save`)
     because CADCraft accepts each export flag once per run.
4. On nonzero exit, remove the temp input and return `CommandFailed` with status and
   stderr (or stdout if stderr is empty). On success, delete the temp input and
   verify every expected output file exists; missing files are reported as
   `CommandFailed`.

`harness-cli::build_with_3d` calls `export_sheet` for every sheet in order into
`<out>/cad`. If discovery fails, CAD status is `unavailable` (non-fatal; exit stays
0 with a warning in text output). If an export fails mid-loop, already exported CAD
files remain on disk and in the file list; status is `failed`, a warning is printed
to stderr, and the build exits 1. `render --out file.dxf|pdf|png` uses
`export_sheet_as` into the output's parent directory with the output stem; `.svg`
uses the native SVG writer. Unsupported extensions or failing CAD exports are CLI
errors (exit 2 in `render`).

### 7.2 SolidCraft (`harness-solidcraft/src/lib.rs`)

Pinned version `0.45.0` (`PINNED_VERSION`). Discovery order:
`SOLIDCRAFT_CLI` env → `PATH` → `%LOCALAPPDATA%/Programs/SolidCraft`,
`%LOCALAPPDATA%/SolidCraft`, `C:\Program Files\SolidCraft`,
`D:\Program Files\SolidCraft`, `~/.local/bin`, `./.tools/solidcraft`. Version
checking is the same as CADCraft; `HARNESS_SOLIDCRAFT_ANY_VERSION` bypasses the pin.
`SolidError` variants mirror the CAD adapter (`NotFound`, `Spawn`, `BadVersion`,
`Version`, `Io`, `CommandFailed`).

**Simplified-only invariant.** `model_commands(r)` is pure and deterministic and
emits only these commands: `solid.box`, `solid.move`, `solid.cylinder`,
`solid.sphere`, `appearance.assign`. It never emits pins, cavities, terminals,
seals, individual wires, or wire-level links; tests assert the script contains no
`pin`, `cavity`, `terminal`, or `wire_` tokens. Generated script JSON is pretty
UTF-8 written **without a BOM**. Body count counts only `solid.box`,
`solid.cylinder`, and `solid.sphere` commands.

Geometry and appearance:

- **Connector bodies** — for connectors with both a known part and an anchor:
  `width = max(part.body_size.width_mm, 1)`, `depth = max(depth_mm, 1)`,
  `height = clamp(depth * 0.8, 6, 24)`. Body name `CONN_<safe id>`; `solid.box`
  with length=depth, width=width, height=height at origin, then `solid.move` rotates
  around Z by the exit-direction angle and translates so the body extends backwards
  from the anchor: centre `(at - dir * depth/2, height/2)`, front face at the anchor.
  Colour `#1f2937`.
- **Cable/bundle tubes** — cleaned cable path. Tube radius
  `round3(max(draw_od/2, 1))`. One `solid.cylinder` per non-degenerate segment
  (length ≥ 1e-6): `CABLE_<safe id>_segN`, radius, height=segment length, base
  `[x, y, radius]`, axis `[unit.x, unit.y, 0]` rounded to 9 decimals (supports
  diagonal ±45° Y-branch axes such as `[0.707106781, ±0.707106781, 0]`). One
  `solid.sphere` per interior vertex: `CABLE_<safe id>_elbowK`, radius, centre
  `[x, y, radius]`. Colour `#2563eb`.
- **Splice markers** — one `solid.sphere` per splice with an anchor:
  `SPLICE_<safe id>`, radius `round3(max(max attached cable draw radius + 1.5, 3))`,
  centre `[x, y, radius]`. Colour `#f59e0b`.
- Appearance commands assign colours to each non-empty body group. `safe_id` keeps
  ASCII alphanumerics, `-`, `_` and replaces other characters with `_` (empty →
  `item`); coordinates are rounded to 3 decimals.

`export_resolved` creates the output directory, writes `harness-solidcraft.json`,
then runs `solidcraft-cli run <script> --out harness.stl --save harness.sc --quality
fine`, followed by `solidcraft-cli snapshot <script> --out harness.png --width 1200
--height 800 --view iso --no-grid --no-axes`. It returns `Model3dFiles { script, stl,
design, png, bodies }`, verifies all four exist, and reports command failures with
the step (`run`/`snapshot`) and stderr/stdout. `build --3d` / `edit` rebuilds write
them into `<out>/3d`; `model3d` writes directly to `--out` (default `out/3d`).
Discovery failure is non-fatal `unavailable` during build/edit, but standalone
`harness model3d` / MCP `harness_model3d` treat missing/failed SolidCraft as an
error (exit 1 / `isError: true`). A failed export during build/edit is fatal
(exit 1). Do not change body sizing, colours, placement or the version pin without
visually checking the PNG output.

## 8. CLI and MCP surfaces (`harness-cli`, `harness-mcp`)

The CLI (`harness`, clap derive) and MCP tools call the same functions in
`harness_cli`. Supported CLI commands: `check`, `inspect`, `build`, `edit`,
`model3d`, `render`, `parts`.

### 8.1 Defaults and parsing

- `PROJECT` defaults to `.`; directories load `harness.yaml`. `build --out` defaults
  to `out` relative to the current directory; `model3d --out` defaults to `out/3d`;
  `edit --out` defaults to `<project dir>/out`; MCP `harness_build` default output
  is `<project dir>/out` and `harness_model3d` default is `<project dir>/out/3d`.
- `build` supports `--no-cad`, `--3d`, `--json`; `edit` supports selecting exactly
  one of `--move-connector ID`, `--move-splice ID`, `--resize-cable ID`,
  `--set-route ID`, with `--to`, `--by`, `--length`, `--delta`, `--points`, plus
  `--out`, `--library`, `--no-build`, `--no-cad`, `--no-3d`, `--json`. Move actions
  require exactly one of `to`/`by`; resize requires exactly one of `length`/`delta`;
  set-route requires `points`; irrelevant options for the chosen action are rejected
  as usage errors before loading.
- `parse_pair_arg` accepts `x,y` (optional surrounding brackets/spaces; comma or
  whitespace separators), requires two finite numbers. `parse_points_arg` accepts
  `"x,y x,y ..."` (brackets, semicolons and extra commas tolerated) and requires at
  least two points. MCP accepts the same strings or JSON arrays (`[x, y]`,
  `[[x,y], ...]`) and validates finite values/arity.
- `parts` kind defaults to `connectors` and must be one of `connectors`, `wires`,
  `terminals`, `seals`, `coverings`, `shields`, `labels`, `cables`. Query is a
  case-insensitive substring match over id and a per-kind text summary. With
  `--project`, the project's loaded library is used (and relative `--library`
  resolves against the project directory); without `--project`, `--library` is used
  as given (relative to cwd) or the embedded library if absent.

### 8.2 Exit codes

- `0`: success, including diagnostics that are only warnings/info and builds where
  CADCraft or SolidCraft is merely unavailable (`unavailable`).
- `1`: project errors (`check`, `build`, `model3d`, `render`), refused edit or
  failed source write, edit rebuild failure, failed CAD export, failed 3D export,
  or standalone `model3d` missing/failing backend.
- `2`: load/read/parse errors, invalid CLI usage/arguments (clap), edit usage
  validation errors, or `render`/write failures (`fail()` prints `error: ...` to
  stderr). A refused edit's diagnostics may accompany exit 1.

### 8.3 JSON output shapes {#json-output-shapes}

`--json` is available on `check`, `inspect`, `build`, `edit`, `model3d`, `parts`
(not `render`). Pretty-printed JSON goes to stdout. Text mode prints diagnostics
(human format `<severity> <code> <message>` with optional entity/hint), summaries
and output lists with paths relativized to the output directory when possible.

**`check --json`** (`check_json`):

```json
{
  "ok": true,
  "errors": 0,
  "warnings": 0,
  "infos": 0,
  "diagnostics": [{"severity": "warning", "code": "W008", "message": "…", "entity": "W1", "hint": "…"}]
}
```

**`inspect --json`** (`inspect_json`): keys `project { name, revision, units,
description, defaults }`, `summary { connectors, splices, cables, wires, errors,
warnings, infos }`, and arrays `connectors`, `splices`, `cables`, `wires`,
`diagnostics`. Connector objects: `id`, `label`, `part`, `name`, `at`, `exit_dir`
(2-element arrays or null), `end_allowance_mm`, `mate`. Splice objects: `id`,
`label`, `at`, `cables`, `wires`, `notes`. Cable objects: `id`, `from`, `to`,
`route` (resolved points), `route_source` (debug string `Explicit`/
`BetweenAnchors`/`FromLength` or null), route/cut/bundle/draw/required-bend lengths
rounded to 2 decimals, `covering`, `covering_id`, `part`, `part_name`,
`jacket_od_mm`, `part_min_bend_radius_mm`, `label_part`, `shield`, `shield_id`,
`drain`, `twists` (each `name`, `wires`, `lay_mm`, `factor` at 4 decimals,
`group_od_mm`, `orbit_diameter_mm`), endpoint allowances, `wires`. Wire objects:
`id`, `label`, `label_part`, `net`, `from`, `to`, `cable`, `multicore`, `core`,
`wire_part`, `wire_name`, `awg`, `color`, `twist`, `role`, route/developed/
allowance/cut/tolerance lengths at 2 decimals, `twist_factor` at 4 decimals,
`current_a`. Numbers are rounded in JSON (`round2`/4 dp factors), not internally.

**`build --json`** (`BuildReport::to_json`): `out_dir` (as given), `files` (joined
paths including `build.json` appended after the manifest is written), `sheets`
(number of sheets), `cad` and `model3d` status objects, `diagnostics`. Status shapes:
`{"status":"written","files":N}` for CAD; `{"status":"written","files":N,
"bodies":M}` for 3D; `{"status":"skipped"}`; `{"status":"unavailable","message":...}`;
`{"status":"failed","message":...}`. On-disk `<out>/build.json` is different: `project`,
`revision` (null when omitted), `files` (forward-slash relative paths, excluding
`build.json` itself), `sheets` (array with `name`, `title`, `width_mm`, `height_mm`,
`entities` count), `cad`, `model3d`, `diagnostics`. Partial CAD files exported
before a mid-loop failure remain listed on disk and in reports. Build writes CSVs,
SVG files, optional CAD/3D files, then the manifest last.

**`model3d --json`**: `{"status":"written","out_dir":…,"files":[…4 files…],
"bodies":M,"diagnostics":[…]} `.

**`edit --json`** on success (`EditReport::to_json`): `ok` (false when the rebuild
failed due to CAD/3D export), `action`, `id`, `summary`, `details`,
`project_path`, `updated` (same path), `built` (bool; false with `--no-build`),
`build_failed`, `build` (nested `BuildReport` JSON or null), `diagnostics`
(rebuild diagnostics or empty). On failure the CLI prints `{ "ok": false, "error":
"...", "refused": bool, "diagnostics": [...] }`; exit code is 1 (or 2 for load/edit
usage errors). `EditError::Load` is exit 2, `Refused`/`Failed` exit 1.

**`parts --json`**: `{ "kind": kind, "count": N, "items": [ { <header>:
<string>, ... } ] }` where headers are per-kind: connectors `id, name, gender,
cavities, pitch_mm, wire_range, current_a, series`; wires `id, name, awg, od_mm,
current_a, insulation, temp_c`; terminals `id, name, wire_range`; seals `id, name,
wire_range, od_range`; coverings `id, name, kind, od_mm, id_mm,
min_bend_radius_mm`; shields `id, name, kind, coverage_percent, notes`; labels
`id, name, kind, size, material, mpn, distributor, notes`; cables `id, name,
conductors, awg, conductor_od_mm, jacket_od_mm, colors, shield,
min_bend_radius_mm`. All values are strings (formatted numbers, empty for absent).

### 8.4 MCP server

`harness-mcp` reads one JSON-RPC 2.0 message per stdin line and writes one compact
JSON response line per request, flushing after each. Blank/whitespace lines are
ignored. Messages whose method starts with `notifications/` or that have no `id`
are treated as notifications and get no reply.

Methods:

- `initialize`: echoes the requested non-empty `params.protocolVersion` if present,
  else `2025-06-18`; returns `capabilities.tools.listChanged = false`,
  `serverInfo {name:"harness", version}`, and usage instructions.
- `ping`: returns `{}`.
- `tools/list`: returns definitions in fixed order: `harness_inspect`,
  `harness_check`, `harness_build`, `harness_edit`, `harness_render`,
  `harness_parts`, `harness_model3d`. Every schema is `type: "object"`.
- `tools/call`: requires string `params.name` and object-or-absent `params.arguments`.

Protocol-level JSON-RPC errors: malformed JSON (`-32700`, id null), missing
`method` with an id (`-32600`), unknown method (`-32601`), missing `params.name`,
unknown tool, or non-object `arguments` (`-32602`). Tool-level failures return a
normal `tools/call` result `{ content: [{type:"text", text}], isError: true }`:
project load/parse errors, project errors blocking build/render/model3d, refused or
failed edits (diagnostics appended to text), invalid `harness_edit` option
combinations/values, unknown `kind` in `harness_parts`, missing `out` in
`harness_render`, and failed exports. `harness_check` sets `isError` when error
count > 0; `harness_build`/`harness_edit` set it when CAD/3D status is failed (edit
also on failed rebuild); `harness_inspect`, `harness_parts`, `harness_render`, and
successful builds/edits return `isError: false`. JSON output (`json: true`) uses
the same shapes as the CLI.

Tool argument specifics: project/library strings; booleans `json`, `no_cad`,
`three_d` (build), `no_build`, `no_3d`; `harness_edit` validates `action` in
`move_connector|move_splice|resize_cable|set_route`, non-empty `id`, exactly one
of `to`/`by` for moves (and no length/points), exactly one of `length_mm`/`by_mm`
for resize (and no to/by/points), and required `points` for set_route. `harness_render`
requires a non-empty `out`; `sheet` defaults to `01-assembly`.

## 9. Source-preserving edits (`edit.rs` + `harness-cli::edit_project`)

`edit` changes `harness.yaml` semantics and rewrites only the fields affected,
preserving comments, blank lines, unrelated fields and line endings.

### 9.1 Edit operations

`EditOp` variants (coordinates/lengths mm, rounded to 3 decimals):

- `MoveNode { kind: Connector|Splice, id, to, by }` — exactly one of `to` or `by`.
  `by` requires a current resolved position. Sets connector/splice `at`. For every
  attached cable, updates the first point of an explicit `route` when `from == id`
  and the last point when `to == id`. If the route was empty (auto route), the
  route remains implicit and the touched cable is recorded so its length/`length_mm`
  can be synchronized.
- `ResizeCable { id, length_mm, by_mm }` — exactly one target/delta; target must be
  finite and positive after rounding. The original project must already have no
  errors.
  - `FromLength` cable: updates `length_mm` directly.
  - `Explicit`/`BetweenAnchors`: take the last path segment, move the `to` node
    (and its last route point, and attached explicit routes via `move_node`) along
    the last leg's unit direction by `delta = target - old_route_length`. If the new
    last leg would be `<= 1e-6` mm, refuse with the minimum possible route length.
    For an explicit route, normalize the cable's route to the cleaned path with the
    new endpoint (handling a self-loop `from == to` first point).
    Auto routes between anchors stay implicit. On a diagonal Y-branch leg the node
    moves along its 45° unit direction (e.g. resizing `examples/y-branch` `C2` moves
    `P1` from `[200, 80]` to `[210, 90]`; see `edit.rs` test).
- `SetRoute { id, route }` — require at least two points and use them as the cable's
  route without moving nodes. Validation later refuses endpoints that disagree with
  existing anchors (`E044`).

After applying the semantic change, the code provisionally resolves the modified
project. For every touched cable that originally had an explicit `length_mm`, it
updates `length_mm` to the new resolved route length (rounded to 3 decimals) when
that length is positive, preventing an introduced `E071` mismatch. Then it resolves
again for summaries/details.

Summary/details strings report old/new positions, old/new route lengths, cut
lengths, route point count, and the moved `to` node for a resize.

### 9.2 YAML patcher (`YamlDoc`)

The patcher is deliberately line-based and supports block-style mappings:

- `YamlDoc::parse` detects `\r\n` if any is present else `\n`, strips one trailing
  newline (remembering it), and stores lines without their line endings. `to_text`
  rejoins with the original EOL and restores the trailing newline. Comments and
  blank lines are retained.
- `find_section` locates a column-0 `section:` key, ignoring comments/blank lines.
  If the section line has a non-comment value, editing fails (it is not a block
  map). `find_item` locates entry lines at the section's first item indentation; a
  non-block value for the entry fails. It computes the item's range (until the next
  non-ignorable line at indent ≤ item indent) and the field indent (first deeper
  line indent, default item indent + 2).
- `patch_field(section, id, field, value)` finds a field at the item's field indent.
  If the existing field has a scalar value, its line is replaced retaining the
  indentation and trailing comment. If the existing field is block-style (empty or
  comment-only value), its nested block lines are removed and replaced by the new
  scalar line. If the field is absent, a new line is inserted after the last
  non-ignorable field line of the item. New fields are written as
  `<indent><field>: <value><comment>`.
- `trailing_comment` scans the value text outside single/double quotes (handling
  `''` escapes and backslash escapes in double quotes) and recognizes a `#` only at
  the start or after whitespace, preserving the whitespace before it.
- Numeric formatting: `fmt_num` rounds to 3 decimals and prints integers without
  `.0`, otherwise trims trailing zeros/dot; pairs are `[x, y]`; routes are
  `[[x0, y0], [x1, y1], ...]` with spaces after commas.

Only changed fields are patched: connectors `at`, splices `at`, cable `route`, and
cable `length_mm`. For changing cables, `route` is patched when differing and
`length_mm` when differing (moves may synchronize an existing `length_mm`).

### 9.3 Validation and write flow (`edit_project`)

1. Load project + library (`LoadError` → exit 2).
2. Read source text, run `apply_edit`; any refusal (parse failure, existing errors,
   unknown ids, bad values, collapse, unsupported YAML shape) becomes
   `EditError::Refused` (exit 1) with no file write.
3. Parse the patched YAML into `Project` (parse failure → `Refused`), resolve it,
   and if any errors exist refuse with the resolved diagnostics and message; the
   source file is still untouched.
4. Write the patched YAML to the project path (`Failed` on IO error, exit 1).
5. Unless `no_build`, run `build_with_3d` to `<out or project_dir/out>` with CAD
   unless `no_cad`, and 3D unless `no_3d`. A rebuild error becomes
   `EditError::Failed` while the source remains updated (exit 1). The report's
   `build_failed`/`ok` reflect failed CAD/3D statuses. Build `--3d` and edit's
   default rebuild include 3D; standalone `build` only with `--3d`.

## 10. Tests and invariants

Tests live under:

- `harness-core/tests/demo.rs` — demo resolves cleanly and writes expected CSVs,
  SVGs, wire/BOM shapes.
- `harness-core/tests/diagnostics.rs` — code-by-code checks for E010–E090, W004–
  W012, I001–I003 plus fixture behaviors (twists/developed length, warnings not
  errors).
- `harness-core/tests/labels.rs` — label list, BOM label/sourcing rows, sourcing on
  every part kind.
- `harness-core/tests/shielded.rs` — twisted pair, shield, drain, BOM and sheets.
- `harness-core/tests/multicore.rs` — multi-core resolution, BOM cable rows, I003,
  E018/E067/E068, supplied wire/colour matching.
- `harness-core/tests/branch.rs` — T-branch and ±45° Y-branch examples, splices,
  branch BOM rows, splice markers/notes, E072/E073/E044/W012/E040, splice-to-splice
  wires, auto-routed diagonal legs, rotated assembly labels.
- `harness-core/tests/edit.rs` — resize/move/set-route behavior, comments and
  block fields, refusals, diagonal Y-branch resize/splice moves.
- `harness-cli/tests/cli.rs` — check/exit codes, build no-CAD outputs/manifest,
  edit resize/refusals/JSON/no-build, splice moves, render SVG/error paths,
  standalone and `--3d` SolidCraft output, parts filtering.
- `harness-solidcraft/tests/model3d.rs` — script body sets, multi-segment elbows,
  diagonal Y-branch tube axes and rotated connector blocks, no forbidden
  pin/cavity/terminal/wire tokens, installed end-to-end export for both `branch`
  and `y-branch`.

Invariants to preserve:

- All dimensions are millimetres; drawings are 1:1 model space; tolerance is
  displayed as `±tolerance_mm` (default ±5 mm).
- The seed library is the only embedded copy; any library edit belongs in
  `library/library.yaml` (compiled via `include_str!`), with ratings/sourcing
  clearly treated as placeholders.
- Generated `out/` files are disposable; never fix outputs by hand, fix the engine
  and rebuild.
- Keep CLI and MCP operations in sync: add a shared op in `harness-cli`, a CLI
  subcommand in `main.rs`, and an MCP tool in `harness-mcp/src/lib.rs` with tests.
- Keep the simplified 3D invariant: connector boxes, cable segment tubes/elbows,
  splice spheres and colour assignment only.
- New diagnostic codes must be emitted through `Diagnostic::error/warning/info`
  with `.at()` and optional `.hint()`, documented in `docs/diagnostics.md` and the
  user guide, and covered by tests.
- CADCraft `0.22.1` and SolidCraft `0.45.0` pins, output sizing/placement/colours,
  and plot settings should not change without visual verification of generated PNGs.

## 11. Extension points

- **New project features**: extend `model.rs` schemas, resolve in `resolve.rs` (or
  a new pass), validate in `checks.rs`, surface in `bom.rs` and `drawing.rs`.
- **New diagnostics**: add to `resolve.rs`/`checks.rs`, document in
  `docs/diagnostics.md` and `user-guide.md`, add a focused test in
  `harness-core/tests/diagnostics.rs` (or the branch/multicore/shielded suites).
- **New drawing entities/layers**: extend `drawing::{Entity, Layer}` and update
  both `svg.rs` and `harness-cadcraft/src/dxf.rs`, plus bounds/translation logic.
- **New backends**: follow the discovery/version-pin/process/verify-output pattern
  in `harness-cadcraft` and `harness-solidcraft`, returning `Result<_, Error>` and
  reporting unavailable vs failed distinctly in `harness-cli`.
- **New edits**: extend `EditOp`, apply it to `Project`, record touched cables,
  patch only changed YAML fields through `YamlDoc`, validate before writing, and
  mirror the option validation in both CLI and MCP.
