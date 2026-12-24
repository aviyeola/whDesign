use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use harness_cli::{
    build_with_3d, check_json, check_text, counts, edit_project, format_diagnostics, inspect_json,
    inspect_text, load_resolved, model3d, parse_pair_arg, parse_points_arg, parts_json, parts_rows,
    parts_text, render, CadStatus, EditError, EditOptions, Model3dStatus, PARTS_KINDS,
};
use harness_core::edit::{EditOp, NodeKind};
use harness_core::library::Library;
use harness_core::project::{load, LoadError};

#[derive(Parser)]
#[command(
    name = "harness",
    version,
    about = "Wire harness designer: checks, BOM, wire list and 1:1 nailboard drawings"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Validate a project and report diagnostics
    Check {
        /// Project directory or harness.yaml (default: current directory)
        #[arg(default_value = ".")]
        project: PathBuf,
        /// Override the part library YAML
        #[arg(long)]
        library: Option<PathBuf>,
        /// Emit JSON instead of text
        #[arg(long)]
        json: bool,
    },
    /// Show resolved connectors, cables, wires and lengths
    Inspect {
        #[arg(default_value = ".")]
        project: PathBuf,
        #[arg(long)]
        library: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Produce CSV, SVG previews and CADCraft DXF/PDF/PNG drawings
    Build {
        #[arg(default_value = ".")]
        project: PathBuf,
        /// Output directory
        #[arg(long, default_value = "out")]
        out: PathBuf,
        #[arg(long)]
        library: Option<PathBuf>,
        /// Skip CADCraft DXF/PDF/PNG export (CSV and SVG only)
        #[arg(long)]
        no_cad: bool,
        /// Also write the simplified SolidCraft 3D model (connector blocks, cable
        /// tubes and splice markers; no pins) into <out>/3d
        #[arg(long = "3d")]
        three_d: bool,
        #[arg(long)]
        json: bool,
    },
    /// Edit harness.yaml (move a connector/splice, resize a cable, replace a
    /// route) and rebuild CSV/SVG/CAD plus the 3D model in one step
    Edit {
        #[arg(default_value = ".")]
        project: PathBuf,
        /// Move a connector to new coordinates
        #[arg(long, value_name = "ID")]
        move_connector: Option<String>,
        /// Move a splice to new coordinates
        #[arg(long, value_name = "ID")]
        move_splice: Option<String>,
        /// Resize a cable route by moving its `to` node along the last straight leg
        #[arg(long, value_name = "ID")]
        resize_cable: Option<String>,
        /// Replace a cable's route waypoints (node positions are not moved)
        #[arg(long, value_name = "ID")]
        set_route: Option<String>,
        /// Destination coordinates X,Y for a move action
        #[arg(long, value_name = "X,Y", allow_hyphen_values = true)]
        to: Option<String>,
        /// Offset DX,DY from the current position for a move action
        #[arg(long, value_name = "DX,DY", allow_hyphen_values = true)]
        by: Option<String>,
        /// Target route length in mm (resize_cable)
        #[arg(long, value_name = "MM", allow_hyphen_values = true)]
        length: Option<f64>,
        /// Route-length change in mm, positive or negative (resize_cable)
        #[arg(long, value_name = "MM", allow_hyphen_values = true)]
        delta: Option<f64>,
        /// Route points for set_route as "x,y x,y ..."
        #[arg(long, value_name = "POINTS", allow_hyphen_values = true)]
        points: Option<String>,
        /// Output directory (default: <project>/out)
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        library: Option<PathBuf>,
        /// Update harness.yaml only; do not rebuild outputs
        #[arg(long)]
        no_build: bool,
        /// Skip CADCraft DXF/PDF/PNG export during rebuild
        #[arg(long)]
        no_cad: bool,
        /// Skip SolidCraft 3D export during rebuild
        #[arg(long)]
        no_3d: bool,
        #[arg(long)]
        json: bool,
    },
    /// Generate a simplified SolidCraft 3D model: connector body blocks, cable/bundle
    /// tubes and splice markers only (no pins, cavities, terminals or individual wires)
    Model3d {
        #[arg(default_value = ".")]
        project: PathBuf,
        /// Output directory for the SolidCraft script, design, STL and PNG preview
        #[arg(long, default_value = "out/3d")]
        out: PathBuf,
        #[arg(long)]
        library: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Render one drawing sheet to a single file (.svg, .png, .pdf, .dxf)
    Render {
        #[arg(default_value = ".")]
        project: PathBuf,
        /// Where to write the file; extension picks the format
        #[arg(long)]
        out: PathBuf,
        /// Sheet name, e.g. 01-assembly, 02-cable-schedule, pinout-j1, 03-wire-list, 04-bom
        #[arg(long, default_value = "01-assembly")]
        sheet: String,
        #[arg(long)]
        library: Option<PathBuf>,
    },
    /// List parts in the library
    Parts {
        /// connectors, wires, terminals, seals, coverings, shields, labels or cables
        #[arg(long, default_value = "connectors")]
        kind: String,
        /// Optional case-insensitive substring filter on id and name
        query: Option<String>,
        /// Use the library configured for this project
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        library: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::from(2)
}

fn allow_build(r: &harness_core::Resolved) -> bool {
    let (errors, _, _) = counts(r);
    if errors > 0 {
        eprintln!("{}", check_text(r));
        eprintln!("project has errors; fix them before building drawings");
        return false;
    }
    true
}

fn run() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Check {
            project,
            library,
            json,
        } => match load_resolved(&project, library.as_deref()) {
            Ok(r) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&check_json(&r)).unwrap_or_default()
                    );
                } else {
                    print!("{}", check_text(&r));
                }
                if r.error_count() > 0 {
                    ExitCode::from(1)
                } else {
                    ExitCode::SUCCESS
                }
            }
            Err(e) => fail(e),
        },
        Command::Inspect {
            project,
            library,
            json,
        } => match load_resolved(&project, library.as_deref()) {
            Ok(r) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&inspect_json(&r)).unwrap_or_default()
                    );
                } else {
                    print!("{}", inspect_text(&r));
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        Command::Build {
            project,
            out,
            library,
            no_cad,
            three_d,
            json,
        } => match load_resolved(&project, library.as_deref()) {
            Ok(r) => {
                if !allow_build(&r) {
                    return ExitCode::from(1);
                }
                match build_with_3d(&r, &out, !no_cad, three_d) {
                    Ok(report) => {
                        if json {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&report.to_json()).unwrap_or_default()
                            );
                        } else {
                            if !r.diagnostics.is_empty() {
                                eprint!("{}", format_diagnostics(&r.diagnostics));
                            }
                            println!(
                                "built {} sheet(s) into {}",
                                report.sheets,
                                report.out_dir.display()
                            );
                            for f in &report.files {
                                let shown = f
                                    .strip_prefix(&report.out_dir)
                                    .unwrap_or(f)
                                    .display()
                                    .to_string();
                                println!("  {shown}");
                            }
                            match &report.cad {
                                CadStatus::Written { files } => {
                                    println!("CADCraft DXF/PDF/PNG: {files} file(s) in cad/");
                                }
                                CadStatus::Skipped => {
                                    println!("CADCraft export skipped (--no-cad)")
                                }
                                CadStatus::Unavailable(msg) => {
                                    println!("CADCraft unavailable, skipped DXF/PDF/PNG: {msg}");
                                }
                                CadStatus::Failed(msg) => {
                                    eprintln!("CADCraft export failed: {msg}");
                                }
                            }
                            match &report.model3d {
                                Model3dStatus::Written { files, bodies } => println!(
                                    "SolidCraft 3D: {files} file(s), {bodies} simplified bodies in 3d/"
                                ),
                                Model3dStatus::Skipped => {}
                                Model3dStatus::Unavailable(msg) => {
                                    println!("SolidCraft unavailable, skipped 3D: {msg}");
                                }
                                Model3dStatus::Failed(msg) => {
                                    eprintln!("SolidCraft 3D export failed: {msg}");
                                }
                            }
                        }
                        if matches!(report.cad, CadStatus::Failed(_))
                            || matches!(report.model3d, Model3dStatus::Failed(_))
                        {
                            ExitCode::from(1)
                        } else {
                            ExitCode::SUCCESS
                        }
                    }
                    Err(e) => fail(e),
                }
            }
            Err(e) => fail(e),
        },
        Command::Edit {
            project,
            move_connector,
            move_splice,
            resize_cable,
            set_route,
            to,
            by,
            length,
            delta,
            points,
            out,
            library,
            no_build,
            no_cad,
            no_3d,
            json,
        } => {
            let op = match make_edit_op(
                move_connector,
                move_splice,
                resize_cable,
                set_route,
                to,
                by,
                length,
                delta,
                points,
            ) {
                Ok(op) => op,
                Err(e) => return fail(e),
            };
            let opts = EditOptions {
                project,
                library,
                op,
                out,
                no_build,
                no_cad,
                no_3d,
            };
            match edit_project(&opts) {
                Ok(report) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report.to_json()).unwrap_or_default()
                        );
                    } else {
                        println!("{}", report.to_text());
                    }
                    if report.failed() {
                        ExitCode::from(1)
                    } else {
                        ExitCode::SUCCESS
                    }
                }
                Err(e) => {
                    if json {
                        let v = serde_json::json!({
                            "ok": false,
                            "error": e.to_string(),
                            "refused": matches!(e, EditError::Refused { .. }),
                            "diagnostics": e.diagnostics(),
                        });
                        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                    } else {
                        eprintln!("error: {e}");
                        if !e.diagnostics().is_empty() {
                            eprint!("{}", format_diagnostics(e.diagnostics()));
                        }
                    }
                    ExitCode::from(e.exit_code())
                }
            }
        }
        Command::Model3d {
            project,
            out,
            library,
            json,
        } => match load_resolved(&project, library.as_deref()) {
            Ok(r) => {
                if !allow_build(&r) {
                    return ExitCode::from(1);
                }
                match model3d(&r, &out) {
                    Ok(report) => {
                        if json {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&report.to_json()).unwrap_or_default()
                            );
                        } else {
                            println!(
                                "wrote simplified 3D model ({} bodies) into {}",
                                report.bodies,
                                report.out_dir.display()
                            );
                            for f in &report.files {
                                let shown = f.strip_prefix(&report.out_dir).unwrap_or(f);
                                println!("  {}", shown.display());
                            }
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("error: {e}");
                        ExitCode::from(1)
                    }
                }
            }
            Err(e) => fail(e),
        },
        Command::Render {
            project,
            out,
            sheet,
            library,
        } => match load_resolved(&project, library.as_deref()) {
            Ok(r) => {
                if !allow_build(&r) {
                    return ExitCode::from(1);
                }
                match render(&r, &sheet, &out) {
                    Ok(path) => {
                        println!("wrote {}", path.display());
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(e),
                }
            }
            Err(e) => fail(e),
        },
        Command::Parts {
            kind,
            query,
            project,
            library,
            json,
        } => {
            if !PARTS_KINDS.contains(&kind.as_str()) {
                return fail(format!(
                    "unknown kind '{kind}'; expected one of {}",
                    PARTS_KINDS.join(", ")
                ));
            }
            let lib = if let Some(project) = &project {
                match load(project, library.as_deref()) {
                    Ok(loaded) => loaded.library,
                    Err(e) => return fail(e),
                }
            } else if let Some(library) = &library {
                let path = resolve_library_arg(library);
                match Library::load(&path) {
                    Ok(lib) => lib,
                    Err(e) => return fail(e),
                }
            } else {
                Library::embedded()
            };
            let rows = parts_rows(&lib, &kind, query.as_deref());
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&parts_json(&kind, &rows)).unwrap_or_default()
                );
            } else {
                print!("{}", parts_text(&kind, &rows));
            }
            ExitCode::SUCCESS
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn make_edit_op(
    move_connector: Option<String>,
    move_splice: Option<String>,
    resize_cable: Option<String>,
    set_route: Option<String>,
    to: Option<String>,
    by: Option<String>,
    length: Option<f64>,
    delta: Option<f64>,
    points: Option<String>,
) -> Result<EditOp, String> {
    let selected = [
        move_connector.is_some(),
        move_splice.is_some(),
        resize_cable.is_some(),
        set_route.is_some(),
    ]
    .into_iter()
    .filter(|b| *b)
    .count();
    if selected != 1 {
        return Err(
            "choose exactly one of --move-connector, --move-splice, --resize-cable or --set-route"
                .to_string(),
        );
    }
    if move_connector.is_some() || move_splice.is_some() {
        let (kind, id) = match (move_connector, move_splice) {
            (Some(id), None) => (NodeKind::Connector, id),
            (None, Some(id)) => (NodeKind::Splice, id),
            _ => unreachable!("selected exactly one move action"),
        };
        let to = to.as_deref().map(parse_pair_arg).transpose()?;
        let by = by.as_deref().map(parse_pair_arg).transpose()?;
        if to.is_some() == by.is_some() {
            return Err("move actions need exactly one of --to X,Y or --by DX,DY".to_string());
        }
        if length.is_some() || delta.is_some() || points.is_some() {
            return Err(
                "--length, --delta and --points are not valid for move actions".to_string(),
            );
        }
        return Ok(EditOp::MoveNode { kind, id, to, by });
    }
    if let Some(id) = resize_cable {
        let length_mm = length;
        let by_mm = delta;
        if length_mm.is_some() == by_mm.is_some() {
            return Err("resize_cable needs exactly one of --length MM or --delta MM".to_string());
        }
        if to.is_some() || by.is_some() || points.is_some() {
            return Err("--to, --by and --points are not valid for --resize-cable".to_string());
        }
        return Ok(EditOp::ResizeCable {
            id,
            length_mm,
            by_mm,
        });
    }
    let id = set_route.expect("selected one action");
    if to.is_some() || by.is_some() || length.is_some() || delta.is_some() {
        return Err("--to, --by, --length and --delta are not valid for --set-route".to_string());
    }
    let Some(points) = points else {
        return Err("--set-route needs --points \"x,y x,y ...\"".to_string());
    };
    Ok(EditOp::SetRoute {
        id,
        route: parse_points_arg(&points)?,
    })
}

fn resolve_library_arg(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        PathBuf::from(path)
    }
}

fn main() -> ExitCode {
    // Keep load errors readable in one line.
    match std::panic::catch_unwind(run) {
        Ok(code) => code,
        Err(_) => {
            eprintln!("error: internal panic");
            ExitCode::from(2)
        }
    }
}

#[allow(dead_code)]
fn _load_error_is_displayed(e: &LoadError) -> String {
    e.to_string()
}
