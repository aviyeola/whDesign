# AGENTS.md — working in this repository

## What this is

Rust workspace for a wire-harness designer driven by coding agents. Inputs are YAML
(`harness.yaml` + library YAML); outputs are diagnostics, wire list/BOM/label CSVs, SVG
previews, CADCraft DXF/PDF/PNG drawings and a simplified SolidCraft 3D model. Everything is
generated — never hand-edit files under `out/`; edit sources and rebuild.

See `README.md` for the overview, `docs/user-guide.md` for the full user/agent guide,
`docs/implementation.md` for architecture/algorithm/format notes, `docs/diagnostics.md`
for diagnostic codes, and `skills/harness-design/SKILL.md` for the agent workflow when
designing a harness.

## Layout

| Crate | Role |
|---|---|
| `crates/harness-core` | `model` (YAML schema), `library`, `project` (loading), `resolve` (geometry, lengths, bundle sizing), `checks` (diagnostics), `bom` (wire list/BOM rows + CSV), `drawing` (backend-neutral sheet IR + sheet builders), `svg` (SVG renderer), `edit` (source-level YAML edit ops + comment-preserving patcher) |
| `crates/harness-draw` | SVG preview helpers (`write_svg_files` for `out/svg`) |
| `crates/harness-cadcraft` | DXF R12 writer (`dxf.rs`) and CADCraft CLI adapter (discovery, version pin, plot/export) |
| `crates/harness-solidcraft` | Simplified 3D model script builder (`model_commands`: connector boxes, cable tubes/elbows, splice spheres, colours only) and SolidCraft CLI adapter (discovery, version pin, run/snapshot export) |
| `crates/harness-cli` | Shared operations (`build`, `build_with_3d`, `model3d`, `render`, `check`, `inspect`, `parts`, `edit_project`) and the `harness` binary |
| `crates/harness-mcp` | stdio MCP JSON-RPC server (`harness-mcp` binary, `handle_line` is the testable dispatcher) |

## Commands

```powershell
cargo build --workspace
cargo test --workspace -q
cargo run -p harness-cli -- check examples/demo
cargo run -p harness-cli -- build examples/demo --out examples/demo/out
cargo run -p harness-cli -- build examples/demo --out examples/demo/out --no-cad
cargo run -p harness-cli -- check examples/shielded-pair
cargo run -p harness-cli -- build examples/shielded-pair --out examples/shielded-pair/out
cargo run -p harness-cli -- check examples/multicore
cargo run -p harness-cli -- build examples/multicore --out examples/multicore/out --3d
cargo run -p harness-cli -- check examples/branch
cargo run -p harness-cli -- build examples/branch --out examples/branch/out --3d
cargo run -p harness-cli -- model3d examples/branch --out examples/branch/out/3d
cargo run -p harness-cli -- check examples/y-branch
cargo run -p harness-cli -- build examples/y-branch --out examples/y-branch/out --3d
cargo run -p harness-cli -- model3d examples/y-branch --out examples/y-branch/out/3d

# Edit ops (test on a temporary copy so examples/ sources stay unchanged)
Copy-Item -Recurse examples/demo "$env:TEMP\harness-edit-demo"
cargo run -p harness-cli -- edit "$env:TEMP\harness-edit-demo" --resize-cable C1 --length 270 --no-cad --no-3d
cargo run -p harness-cli -- edit "$env:TEMP\harness-edit-demo" --move-connector P1 --by 10,-20 --no-build
cargo run -p harness-cli -- edit "$env:TEMP\harness-edit-demo" --set-route C1 --points "0,0 140,0 140,130" --no-build

cargo fmt --all -- --check   # if rustfmt is available
```

Windows PowerShell notes: `Invoke-WebRequest` needs `-UseBasicParsing`; `2>&1` merging
stderr can make PowerShell report a nonzero exit even when cargo succeeded — check
`$LASTEXITCODE` directly. Integration tests find the CLI via `CARGO_BIN_EXE_harness`.

## CADCraft backend

- Pinned to `0.22.1` (`PINNED_VERSION` in `harness-cadcraft`). Discovery: `CADCRAFT_CLI`
  env → `PATH` → `%LOCALAPPDATA%\Programs\CADCraft` etc. `HARNESS_CADCRAFT_ANY_VERSION=1`
  bypasses the version check.
- Installed locally at `%LOCALAPPDATA%\Programs\CADCraft\cadcraft-cli.exe`.
- `cadcraft-cli run` constraints: `--save` once per run; `--export` once per run.
  For standard paper sheets the adapter writes DXF R12 from the IR, runs `plot` commands
  (one per PNG/PDF) with `--save out.dxf` in a single run, using `paper` mapped from the
  sheet's exact A-series/Letter/ANSI-B size, `plotArea: "limits"`, `scale: 1`,
  `center: true`, `lineweights: true`. Non-standard sheets fall back to `--export`
  (one run per format, dark CADCraft background caveat).
- `render --out file.ext`: `.svg` native, `.png`/`.pdf`/`.dxf` through the adapter;
  `export_sheet_as` only writes the requested format.
- Do not upgrade the pin or change plot settings without checking the PNG output
  visually.

## SolidCraft backend

- Pinned to `0.45.0` (`PINNED_VERSION` in `harness-solidcraft`). Discovery: `SOLIDCRAFT_CLI`
  env → `PATH` → `%LOCALAPPDATA%\Programs\SolidCraft`, `C:\Program Files\SolidCraft`,
  `D:\Program Files\SolidCraft`, `~/.local/bin`, `./.tools/solidcraft`.
  `HARNESS_SOLIDCRAFT_ANY_VERSION=1` bypasses the version check.
- Installed locally at `D:\Program Files\SolidCraft\solidcraft-cli.exe`.
- **Simplified-only invariant**: 3D shows only connector body boxes (`CONN_<id>`), cable
  tubes as cylinders per straight segment plus spherical elbows (`CABLE_<id>_segN`,
  `CABLE_<id>_elbowN`) and splice spheres (`SPLICE_<id>`). No pins, cavities, terminals,
  seals, individual wires or wire-level connections. Commands are limited to `solid.box`,
  `solid.move`, `solid.cylinder`, `solid.sphere`, `appearance.assign`; tests in
  `crates/harness-solidcraft/tests/model3d.rs` and the MCP/CLI tests assert the script
  contains no `pin`/`cavity`/`terminal`/`wire_` tokens.
- Script format: JSON array of `{command, params}` written UTF-8 **without BOM** (SolidCraft
  rejects BOM). Export: `solidcraft-cli run <script> --out harness.stl --save harness.sc
  --quality fine`, then `snapshot <script> --out harness.png --width 1200 --height 800
  --view iso --no-grid --no-axes`.
- `build --3d` writes `<out>/3d/{harness-solidcraft.json,harness.sc,harness.stl,harness.png}`
  and reports `model3d` status in `build.json`; missing SolidCraft is non-fatal (`unavailable`)
  while a failed run is fatal (exit 1). Standalone `harness model3d` exits 1 on missing/failed.
- Do not change body sizing/colours/placement or upgrade the pin without checking the PNG
  visually (`examples/*/out/3d/harness.png`).

## Conventions and invariants

- Keep `library/library.yaml` and the embedded copy in `harness-core` in sync (the
  library is `include_str!`d at compile time).
- New diagnostic codes go in `resolve.rs`/`checks.rs`, must be documented in
  `docs/diagnostics.md` and the skill, and covered by a test under
  `crates/harness-core/tests/` (`diagnostics.rs`, plus `labels.rs`, `multicore.rs`,
  `branch.rs` for feature-specific codes).
- Diagnostics use `Diagnostic::error/warning/info(code, message)` with `.at(entity)` and
  optional `.hint(...)`.
- Sheet IR entities are `Line`, `Polyline`, `Circle`, `Text` on logical layers
  (`Layer::Outline`, `Center`, `Connector`, `Cavity`, `Text`, `Dimension`, `Title`,
  `Table`, `Notes`). Both the SVG and DXF writers consume the same `Sheet`.
- Drawings are millimetres at 1:1 model space; sheet sizes are A-series landscape
  (A4+ chosen by content). Title block lives bottom-right, notes bottom-left.
- Prefer fixing the engine over editing generated outputs. Update tests when the schema
  or layout changes.
- Edit ops (`crates/harness-core/src/edit.rs`): `MoveNode` (connector/splice `to`/`by`,
  updates attached explicit route endpoints), `ResizeCable` (`length_mm`/`by_mm`, moves
  the `to` node along the last straight leg; rejects collapsed last leg; updates
  `length_mm`-only cables directly), `SetRoute` (replaces route points without moving
  nodes). The line-based `YamlDoc` patches only changed `at`/`route`/`length_mm` fields
  and preserves comments/formatting. `edit_project` validates the patched YAML before
  writing: a refused edit leaves `harness.yaml` unchanged (exit 1). Default rebuild
  includes CAD and 3D; `--no-build`/`--no-cad`/`--no-3d` (`no_build`/`no_cad`/`no_3d`
  in MCP) skip outputs. CLI exit codes: 2 load/usage, 1 refused edit or failed CAD/3D.
  Keep `harness edit` and MCP `harness_edit` in sync; tests in
  `crates/harness-core/tests/edit.rs`, `crates/harness-cli/tests/cli.rs` and
  `harness-mcp` use temporary project copies and never mutate `examples/`.
- Keep the CLI and MCP surface in sync: add CLI ops to `harness-cli/src/lib.rs`, a thin
  wrapper in `main.rs`, and a tool in `harness-mcp/src/lib.rs` with tests.
- CSV output is plain UTF-8 CSV with headers; `wire-list.csv` and `bom.csv` formats are
  asserted in `crates/harness-core/tests/demo.rs`.
- This workspace is a git repository; generated files are rebuilt from sources and
  nothing is committed automatically. Example reference outputs under
  `examples/*/out/{cad/*.dxf,svg,3d}` are tracked; other `out/` files stay ignored.

## Constraints / current decisions

- Units are mm only; tolerance is displayed as `±tolerance_mm` and defaults to `±5 mm`
  (confirmed by the user).
- All four phases are implemented: (1) labels & sourcing (`label`/`label_part`, library
  `labels` + `sourcing`, E017, `label-list.csv`, BOM sourcing columns); (2) twisted wire
  groups, shields/drain wires and multi-core jacketed cable parts (`library.cables`,
  `cable.part`, `wire.core`, E018/E067/E068/I003, cable BOM per metre); (3) splices &
  branches (`splices:`, splice ids in cable `from`/`to` and wire endpoints, E072/E073/W012,
  segment-wise cuts, splice markers/notes, splice-joint BOM rows), including 90-degree
  T branches (`examples/branch`) and 45-degree Y branches (`examples/y-branch`) through
  ordinary 2D route polylines; (4) simplified SolidCraft 3D (`model3d`, `build --3d`).
  Examples: `demo`, `shielded-pair`, `multicore`, `branch`, `y-branch`.
- Not implemented: wire `via:` waypoints, splice/ferrule library part selection (generic
  `splice-joint` BOM rows), barcode/2D-code label layout, live distributor ordering, 3D
  pins/cavity detail (explicitly excluded by the user).
- Seed library electrical ratings, cable constructions and sourcing values are placeholders,
  not verified datasheet values — docs and drawings tell the user to confirm before
  production.
