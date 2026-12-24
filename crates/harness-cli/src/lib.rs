//! Operations shared by the `harness` CLI and the MCP server.

use std::fs;
use std::path::{Path, PathBuf};

use harness_cadcraft::{CadCraft, CadError};
use harness_core::bom::{bom_csv, label_list_csv, wire_list_csv};
use harness_core::drawing::{build_sheets, Sheet};
use harness_core::edit::{apply_edit, parse_project_yaml, EditOp, EditOutcome};
use harness_core::library::Library;
use harness_core::model::{Diagnostic, Project, Severity};
use harness_core::project::{load, LoadError};
use harness_core::resolve::{resolve, Resolved};
use harness_draw::write_svg_files;
use harness_solidcraft::SolidCraft;
use serde_json::{json, Value};

pub fn load_resolved(project: &Path, library: Option<&Path>) -> Result<Resolved, LoadError> {
    let loaded = load(project, library)?;
    Ok(resolve(loaded.project, loaded.library))
}

// ---------------------------------------------------------------- diagnostics

pub fn format_diagnostic(d: &Diagnostic) -> String {
    let mut s = format!("{:<7} {:<4} {}", d.severity.to_string(), d.code, d.message);
    if let Some(entity) = &d.entity {
        s.push_str(&format!("\n        at: {entity}"));
    }
    if let Some(hint) = &d.hint {
        s.push_str(&format!("\n        hint: {hint}"));
    }
    s
}

pub fn format_diagnostics(diagnostics: &[Diagnostic]) -> String {
    let mut out = String::new();
    for d in diagnostics {
        out.push_str(&format_diagnostic(d));
        out.push('\n');
    }
    out
}

pub fn counts(r: &Resolved) -> (usize, usize, usize) {
    let errors = r
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let warnings = r
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .count();
    let infos = r
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Info)
        .count();
    (errors, warnings, infos)
}

pub fn summary_line(r: &Resolved) -> String {
    let (e, w, i) = counts(r);
    format!("{e} error(s), {w} warning(s), {i} info")
}

pub fn check_json(r: &Resolved) -> Value {
    let (errors, warnings, infos) = counts(r);
    json!({
        "ok": errors == 0,
        "errors": errors,
        "warnings": warnings,
        "infos": infos,
        "diagnostics": r.diagnostics,
    })
}

pub fn check_text(r: &Resolved) -> String {
    let mut out = format_diagnostics(&r.diagnostics);
    out.push_str(&summary_line(r));
    out
}

// ---------------------------------------------------------------- inspect

pub fn inspect_json(r: &Resolved) -> Value {
    let (errors, warnings, infos) = counts(r);
    let connectors: Vec<Value> = r
        .connectors
        .values()
        .map(|c| {
            json!({
                "id": c.id,
                "label": c.instance.label,
                "part": c.instance.part,
                "name": c.part.as_ref().map(|p| p.name.clone()),
                "at": c.at.map(|p| [p.x, p.y]),
                "exit_dir": c.exit_dir.map(|p| [p.x, p.y]),
                "end_allowance_mm": c.end_allowance_mm,
                "mate": c.instance.mate,
            })
        })
        .collect();
    let splices: Vec<Value> = r
        .splices
        .values()
        .map(|s| {
            json!({
                "id": s.id,
                "label": s.instance.label,
                "at": s.at.map(|p| [p.x, p.y]),
                "cables": s.cables,
                "wires": s.wires,
                "notes": s.instance.notes,
            })
        })
        .collect();
    let cables: Vec<Value> = r
        .cables
        .values()
        .map(|c| {
            json!({
                "id": c.id,
                "from": c.instance.from,
                "to": c.instance.to,
                "route": c.path.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                "route_source": c.route_source.map(|s| format!("{s:?}")),
                "route_length_mm": round2(c.route_length_mm),
                "cut_length_mm": round2(c.cut_length_mm),
                "bundle_od_mm": round2(c.bundle_od_mm),
                "draw_od_mm": round2(c.draw_od_mm),
                "required_bend_radius_mm": round2(c.required_bend_radius_mm),
                "covering": c.covering.as_ref().map(|c| c.name.clone()),
                "covering_id": c.instance.covering,
                "part": c.instance.part,
                "part_name": c.part.as_ref().map(|p| p.name.clone()),
                "jacket_od_mm": c.part.as_ref().map(|p| round2(p.jacket_od_mm)),
                "part_min_bend_radius_mm": c.part.as_ref().and_then(|p| p.min_bend_radius_mm.map(round2)),
                "label_part": c.instance.label_part,
                "shield": c.shield.as_ref().map(|s| s.name.clone()),
                "shield_id": c.instance.shield,
                "drain": c.instance.drain,
                "twists": c.twists.iter().map(|t| json!({
                    "name": t.name,
                    "wires": t.wires,
                    "lay_mm": round2(t.lay_mm),
                    "factor": (t.factor * 10000.0).round() / 10000.0,
                    "group_od_mm": round2(t.group_od_mm),
                    "orbit_diameter_mm": round2(t.orbit_diameter_mm),
                })).collect::<Vec<_>>(),
                "end_allowance_from_mm": c.end_allowance_from_mm,
                "end_allowance_to_mm": c.end_allowance_to_mm,
                "wires": c.wires,
            })
        })
        .collect();
    let wires: Vec<Value> = r
        .wires
        .values()
        .map(|w| {
            json!({
                "id": w.id,
                "label": w.label,
                "label_part": w.instance.label_part,
                "net": w.instance.net,
                "from": w.from.as_ref().map(|e| e.key()),
                "to": w.to.as_ref().map(|e| e.key()),
                "cable": w.cable,
                "multicore": w.multicore,
                "core": w.core,
                "wire_part": w.wire_type_id,
                "wire_name": w.wire_type.as_ref().map(|t| t.name.clone()),
                "awg": w.wire_type.as_ref().map(|t| t.awg),
                "color": w.color,
                "twist": w.twist,
                "role": w.role,
                "route_length_mm": round2(w.route_length_mm),
                "developed_length_mm": round2(w.developed_length_mm),
                "twist_factor": (w.twist_factor * 10000.0).round() / 10000.0,
                "allowance_from_mm": round2(w.allowance_from_mm),
                "allowance_to_mm": round2(w.allowance_to_mm),
                "cut_length_mm": round2(w.cut_length_mm),
                "tolerance_mm": round2(w.tolerance_mm),
                "current_a": w.current_a,
            })
        })
        .collect();
    json!({
        "project": {
            "name": r.project.project,
            "revision": r.project.revision,
            "units": r.project.units,
            "description": r.project.description,
            "defaults": r.project.defaults,
        },
        "summary": {
            "connectors": r.connectors.len(),
            "splices": r.splices.len(),
            "cables": r.cables.len(),
            "wires": r.wires.len(),
            "errors": errors,
            "warnings": warnings,
            "infos": infos,
        },
        "connectors": connectors,
        "splices": splices,
        "cables": cables,
        "wires": wires,
        "diagnostics": r.diagnostics,
    })
}

pub fn inspect_text(r: &Resolved) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Project: {} (rev {})  units: {}\n",
        r.project.project,
        r.project.revision.as_deref().unwrap_or("-"),
        r.project.units
    ));
    if let Some(desc) = &r.project.description {
        out.push_str(&format!("{desc}\n"));
    }
    out.push_str(&format!(
        "Defaults: end allowance {:.1} mm, tolerance ±{:.1} mm, bend radius factor {:.1}×, fill factor {:.2}, round up {:.1} mm, twist lay factor {:.1}×\n",
        r.project.defaults.end_allowance_mm,
        r.project.defaults.tolerance_mm,
        r.project.defaults.bend_radius_factor,
        r.project.defaults.fill_factor,
        r.project.defaults.round_up_mm,
        r.project.defaults.twist_lay_factor
    ));

    out.push_str(&format!("\nConnectors ({}):\n", r.connectors.len()));
    for c in r.connectors.values() {
        let name = c
            .part
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("UNKNOWN PART {}", c.instance.part));
        let at =
            c.at.map(|p| format!("({:.1}, {:.1})", p.x, p.y))
                .unwrap_or_else(|| "(no anchor)".to_string());
        let mut used: Vec<&str> = Vec::new();
        for w in r.wires.values() {
            for ep in [&w.from, &w.to].into_iter().flatten() {
                if ep.is_splice {
                    continue;
                }
                if ep.connector == c.id && !used.contains(&ep.cavity.as_str()) {
                    used.push(&ep.cavity);
                }
            }
        }
        out.push_str(&format!(
            "  {}  [{}]  {}  at {}  cavities {}/{}\n",
            c.id,
            c.instance.part,
            name,
            at,
            if used.is_empty() {
                "0".to_string()
            } else {
                used.join(", ")
            },
            c.part.as_ref().map(|p| p.cavities).unwrap_or(0)
        ));
    }

    out.push_str(&format!("\nSplices ({}):\n", r.splices.len()));
    for s in r.splices.values() {
        let at =
            s.at.map(|p| format!("({:.1}, {:.1})", p.x, p.y))
                .unwrap_or_else(|| "(no anchor)".to_string());
        let label = s
            .instance
            .label
            .as_ref()
            .map(|l| format!("  [{l}]"))
            .unwrap_or_default();
        out.push_str(&format!(
            "  {}  at {}{}  cables: {}  wires: {}\n",
            s.id,
            at,
            label,
            if s.cables.is_empty() {
                "none".to_string()
            } else {
                s.cables.join(", ")
            },
            if s.wires.is_empty() {
                "none".to_string()
            } else {
                s.wires.join(", ")
            }
        ));
    }

    out.push_str(&format!("\nCables ({}):\n", r.cables.len()));
    for c in r.cables.values() {
        let mut extra = String::new();
        if let Some(p) = &c.part {
            extra.push_str(&format!(
                "  cable part: {} ({}x{} AWG, jacket {:.1} mm)",
                c.instance.part.as_deref().unwrap_or(""),
                p.conductors,
                p.awg,
                p.jacket_od_mm
            ));
        }
        if let Some(s) = &c.shield {
            extra.push_str(&format!("  shield: {}", s.name));
            if let Some(d) = &c.instance.drain {
                extra.push_str(&format!(" (drain {d})"));
            }
        }
        for t in &c.twists {
            extra.push_str(&format!(
                "  twist {}: {} lay {:.1} mm ×{:.3}",
                t.name,
                t.wires.join(", "),
                t.lay_mm,
                t.factor
            ));
        }
        out.push_str(&format!(
            "  {}  {} -> {}  route {:.1} mm  cut {:.1} mm  bundle OD {:.2} mm  draw OD {:.1} mm  min bend R {:.1} mm  covering: {}  wires: {}{}\n",
            c.id,
            c.instance.from,
            c.instance.to,
            c.route_length_mm,
            c.cut_length_mm,
            c.bundle_od_mm,
            c.draw_od_mm,
            c.required_bend_radius_mm,
            c.covering
                .as_ref()
                .map(|c| format!("{} (ID {:.1})", c.name, c.id_mm.unwrap_or(0.0)))
                .unwrap_or_else(|| "none".to_string()),
            if c.wires.is_empty() {
                "none".to_string()
            } else {
                c.wires.join(", ")
            },
            extra
        ));
    }

    out.push_str(&format!("\nWires ({}):\n", r.wires.len()));
    for w in r.wires.values() {
        let mut twist_info = String::new();
        if let Some(twist) = &w.twist {
            twist_info.push_str(&format!(
                "  twisted {} ×{:.3} developed {:.1}",
                twist, w.twist_factor, w.developed_length_mm
            ));
        }
        if let Some(role) = &w.role {
            twist_info.push_str(&format!("  role {role}"));
        }
        if let Some(core) = w.core {
            twist_info.push_str(&format!("  core {core}"));
        }
        out.push_str(&format!(
            "  {}  {:<8} {} -> {}  {}/{}  route {:.1} + {:.0} + {:.0} = cut {:.1} ±{:.0} mm  {}{}\n",
            w.id,
            w.instance.net.as_deref().unwrap_or("-"),
            w.from.as_ref().map(|e| e.key()).unwrap_or_else(|| "?".into()),
            w.to.as_ref().map(|e| e.key()).unwrap_or_else(|| "?".into()),
            w.color,
            w.wire_type_id,
            w.route_length_mm,
            w.allowance_from_mm,
            w.allowance_to_mm,
            w.cut_length_mm,
            w.tolerance_mm,
            w.wire_type
                .as_ref()
                .map(|t| format!("{} AWG", t.awg))
                .unwrap_or_else(|| "unknown".into()),
            twist_info
        ));
    }

    out.push_str(&format!("\nDiagnostics: {}\n", summary_line(r)));
    out.push_str(&format_diagnostics(&r.diagnostics));
    out
}

// ---------------------------------------------------------------- parts

pub fn parts_rows(library: &Library, kind: &str, query: Option<&str>) -> Vec<Vec<String>> {
    let q = query.map(|s| s.to_lowercase());
    let hit = |id: &str, text: &str| match &q {
        Some(q) => id.to_lowercase().contains(q) || text.to_lowercase().contains(q),
        None => true,
    };
    let mut rows = Vec::new();
    match kind {
        "connectors" => {
            for (id, c) in &library.connectors {
                let text = format!(
                    "{} {} {} {} cavities",
                    c.name,
                    c.series.clone().unwrap_or_default(),
                    c.gender.as_str(),
                    c.cavities
                );
                if hit(id, &text) {
                    rows.push(vec![
                        id.clone(),
                        c.name.clone(),
                        c.gender.as_str().to_string(),
                        c.cavities.to_string(),
                        format!("{:.2}", c.cavity_pitch_mm),
                        c.wire_range.map(|r| r.label()).unwrap_or_default(),
                        c.current_rating_a
                            .map(|a| format!("{a:.1}"))
                            .unwrap_or_default(),
                        c.series.clone().unwrap_or_default(),
                    ]);
                }
            }
        }
        "wires" => {
            for (id, w) in &library.wires {
                let text = format!(
                    "{} {} AWG {} OD {}",
                    w.name,
                    w.awg,
                    w.od_mm,
                    w.insulation.clone().unwrap_or_default()
                );
                if hit(id, &text) {
                    rows.push(vec![
                        id.clone(),
                        w.name.clone(),
                        w.awg.to_string(),
                        format!("{:.2}", w.od_mm),
                        format!("{:.1}", w.current_a),
                        w.insulation.clone().unwrap_or_default(),
                        w.temp_c.map(|t| t.to_string()).unwrap_or_default(),
                    ]);
                }
            }
        }
        "terminals" => {
            for (id, t) in &library.terminals {
                let text = format!("{} {}", t.name, t.notes.clone().unwrap_or_default());
                if hit(id, &text) {
                    rows.push(vec![
                        id.clone(),
                        t.name.clone(),
                        t.wire_range.map(|r| r.label()).unwrap_or_default(),
                    ]);
                }
            }
        }
        "seals" => {
            for (id, s) in &library.seals {
                if hit(id, &s.name) {
                    rows.push(vec![
                        id.clone(),
                        s.name.clone(),
                        s.wire_range.map(|r| r.label()).unwrap_or_default(),
                        s.od_range_mm
                            .map(|[a, b]| format!("{a:.1}-{b:.1} mm OD"))
                            .unwrap_or_default(),
                    ]);
                }
            }
        }
        "coverings" => {
            for (id, c) in &library.coverings {
                if hit(id, &c.name) {
                    rows.push(vec![
                        id.clone(),
                        c.name.clone(),
                        c.kind.as_str().to_string(),
                        format!("{:.1}", c.od_mm),
                        c.id_mm.map(|v| format!("{v:.1}")).unwrap_or_default(),
                        c.min_bend_radius_mm
                            .map(|v| format!("{v:.0}"))
                            .unwrap_or_default(),
                    ]);
                }
            }
        }
        "shields" => {
            for (id, s) in &library.shields {
                let text = format!(
                    "{} {} {}",
                    s.name,
                    s.kind.as_str(),
                    s.notes.clone().unwrap_or_default()
                );
                if hit(id, &text) {
                    rows.push(vec![
                        id.clone(),
                        s.name.clone(),
                        s.kind.as_str().to_string(),
                        s.coverage_percent
                            .map(|v| format!("{v:.0}"))
                            .unwrap_or_default(),
                        s.notes.clone().unwrap_or_default(),
                    ]);
                }
            }
        }
        "labels" => {
            for (id, l) in &library.labels {
                let text = format!(
                    "{} {} {} {} {}",
                    l.name,
                    l.kind.clone().unwrap_or_default(),
                    l.size.clone().unwrap_or_default(),
                    l.material.clone().unwrap_or_default(),
                    l.notes.clone().unwrap_or_default()
                );
                if hit(id, &text) {
                    rows.push(vec![
                        id.clone(),
                        l.name.clone(),
                        l.kind.clone().unwrap_or_default(),
                        l.size.clone().unwrap_or_default(),
                        l.material.clone().unwrap_or_default(),
                        l.sourcing
                            .as_ref()
                            .and_then(|s| s.mpn.clone())
                            .unwrap_or_default(),
                        l.sourcing
                            .as_ref()
                            .and_then(|s| s.distributor.clone())
                            .unwrap_or_default(),
                        l.notes.clone().unwrap_or_default(),
                    ]);
                }
            }
        }
        "cables" => {
            for (id, c) in &library.cables {
                let text = format!(
                    "{} {}x{} AWG {} {} {}",
                    c.name,
                    c.conductors,
                    c.awg,
                    c.colors.join(" "),
                    c.shield.clone().unwrap_or_default(),
                    c.notes.clone().unwrap_or_default()
                );
                if hit(id, &text) {
                    rows.push(vec![
                        id.clone(),
                        c.name.clone(),
                        c.conductors.to_string(),
                        c.awg.to_string(),
                        format!("{:.2}", c.conductor_od_mm),
                        format!("{:.2}", c.jacket_od_mm),
                        c.colors.join(", "),
                        c.shield.clone().unwrap_or_default(),
                        c.min_bend_radius_mm
                            .map(|v| format!("{v:.0}"))
                            .unwrap_or_default(),
                    ]);
                }
            }
        }
        _ => {}
    }
    rows
}

pub const PARTS_KINDS: [&str; 8] = [
    "connectors",
    "wires",
    "terminals",
    "seals",
    "coverings",
    "shields",
    "labels",
    "cables",
];

pub fn parts_headers(kind: &str) -> Vec<&'static str> {
    match kind {
        "connectors" => vec![
            "id",
            "name",
            "gender",
            "cavities",
            "pitch_mm",
            "wire_range",
            "current_a",
            "series",
        ],
        "wires" => vec![
            "id",
            "name",
            "awg",
            "od_mm",
            "current_a",
            "insulation",
            "temp_c",
        ],
        "terminals" => vec!["id", "name", "wire_range"],
        "seals" => vec!["id", "name", "wire_range", "od_range"],
        "coverings" => vec!["id", "name", "kind", "od_mm", "id_mm", "min_bend_radius_mm"],
        "shields" => vec!["id", "name", "kind", "coverage_percent", "notes"],
        "labels" => vec![
            "id",
            "name",
            "kind",
            "size",
            "material",
            "mpn",
            "distributor",
            "notes",
        ],
        "cables" => vec![
            "id",
            "name",
            "conductors",
            "awg",
            "conductor_od_mm",
            "jacket_od_mm",
            "colors",
            "shield",
            "min_bend_radius_mm",
        ],
        _ => vec![],
    }
}

pub fn parts_text(kind: &str, rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return format!("no {kind} matched\n");
    }
    let headers = parts_headers(kind);
    let mut widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(cell.chars().count());
            }
        }
    }
    let mut out = String::new();
    let mut push_line = |cells: Vec<&str>| {
        let mut line = String::new();
        for (i, w) in widths.iter().enumerate() {
            let cell = cells.get(i).copied().unwrap_or("");
            line.push_str(&format!("{cell:<w$}  ", w = *w));
        }
        out.push_str(line.trim_end());
        out.push('\n');
    };
    push_line(headers.clone());
    let dashes: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
    push_line(dashes.iter().map(String::as_str).collect());
    for row in rows {
        push_line(row.iter().map(String::as_str).collect());
    }
    out
}

pub fn parts_json(kind: &str, rows: &[Vec<String>]) -> Value {
    let headers = parts_headers(kind);
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            let mut map = serde_json::Map::new();
            for (i, h) in headers.iter().enumerate() {
                map.insert(
                    (*h).to_string(),
                    Value::String(row.get(i).cloned().unwrap_or_default()),
                );
            }
            Value::Object(map)
        })
        .collect();
    json!({ "kind": kind, "count": items.len(), "items": items })
}

// ---------------------------------------------------------------- build / render

#[derive(Debug, Clone)]
pub enum CadStatus {
    Written { files: usize },
    Skipped,
    Unavailable(String),
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum Model3dStatus {
    Written { files: usize, bodies: usize },
    Skipped,
    Unavailable(String),
    Failed(String),
}

impl Model3dStatus {
    pub fn to_json(&self) -> Value {
        match self {
            Model3dStatus::Written { files, bodies } => {
                json!({ "status": "written", "files": files, "bodies": bodies })
            }
            Model3dStatus::Skipped => json!({ "status": "skipped" }),
            Model3dStatus::Unavailable(msg) => json!({ "status": "unavailable", "message": msg }),
            Model3dStatus::Failed(msg) => json!({ "status": "failed", "message": msg }),
        }
    }

    pub fn is_failed(&self) -> bool {
        matches!(self, Model3dStatus::Failed(_))
    }
}

#[derive(Debug, Clone)]
pub struct BuildReport {
    pub files: Vec<PathBuf>,
    pub out_dir: PathBuf,
    pub sheets: usize,
    pub cad: CadStatus,
    pub model3d: Model3dStatus,
    pub diagnostics: Vec<Diagnostic>,
}

impl CadStatus {
    pub fn is_failed(&self) -> bool {
        matches!(self, CadStatus::Failed(_))
    }
}

impl BuildReport {
    pub fn is_failed(&self) -> bool {
        self.cad.is_failed() || self.model3d.is_failed()
    }

    pub fn to_json(&self) -> Value {
        let cad = match &self.cad {
            CadStatus::Written { files } => json!({ "status": "written", "files": files }),
            CadStatus::Skipped => json!({ "status": "skipped" }),
            CadStatus::Unavailable(msg) => json!({ "status": "unavailable", "message": msg }),
            CadStatus::Failed(msg) => json!({ "status": "failed", "message": msg }),
        };
        json!({
            "out_dir": self.out_dir.display().to_string(),
            "files": self.files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            "sheets": self.sheets,
            "cad": cad,
            "model3d": self.model3d.to_json(),
            "diagnostics": self.diagnostics,
        })
    }
}

/// Report for the standalone 3D model operation.
#[derive(Debug, Clone)]
pub struct Model3dReport {
    pub out_dir: PathBuf,
    pub files: Vec<PathBuf>,
    pub bodies: usize,
    pub diagnostics: Vec<Diagnostic>,
}

impl Model3dReport {
    pub fn to_json(&self) -> Value {
        json!({
            "status": "written",
            "out_dir": self.out_dir.display().to_string(),
            "files": self.files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            "bodies": self.bodies,
            "diagnostics": self.diagnostics,
        })
    }
}

/// Generate the simplified SolidCraft 3D model into `out_dir`.
///
/// Only connector body blocks, cable/bundle tubes and splice markers are written;
/// no pins, cavities, terminals or individual wire connections are modeled.
pub fn model3d(r: &Resolved, out_dir: &Path) -> Result<Model3dReport, String> {
    let files = harness_solidcraft::export_model(r, out_dir).map_err(|e| e.to_string())?;
    Ok(Model3dReport {
        out_dir: out_dir.to_path_buf(),
        files: files.all(),
        bodies: files.bodies,
        diagnostics: r.diagnostics.clone(),
    })
}

fn rel(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .display()
        .to_string()
        .replace('\\', "/")
}

/// Write CSV, SVG and (optionally) CADCraft outputs for a resolved project.
pub fn build(r: &Resolved, out_dir: &Path, use_cad: bool) -> Result<BuildReport, String> {
    build_with_3d(r, out_dir, use_cad, false)
}

/// Like [`build`], optionally also writing the simplified SolidCraft 3D model
/// into `<out_dir>/3d`.
pub fn build_with_3d(
    r: &Resolved,
    out_dir: &Path,
    use_cad: bool,
    use_3d: bool,
) -> Result<BuildReport, String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    let mut files = Vec::new();

    let wire_csv = out_dir.join("wire-list.csv");
    fs::write(&wire_csv, wire_list_csv(r))
        .map_err(|e| format!("cannot write {}: {e}", wire_csv.display()))?;
    files.push(wire_csv);

    let bom = out_dir.join("bom.csv");
    fs::write(&bom, bom_csv(r)).map_err(|e| format!("cannot write {}: {e}", bom.display()))?;
    files.push(bom);

    let labels = out_dir.join("label-list.csv");
    fs::write(&labels, label_list_csv(r))
        .map_err(|e| format!("cannot write {}: {e}", labels.display()))?;
    files.push(labels);

    let sheets: Vec<Sheet> = build_sheets(r);
    let svg_paths = write_svg_files(&sheets, &out_dir.join("svg"))
        .map_err(|e| format!("cannot write SVG sheets: {e}"))?;
    files.extend(svg_paths);

    let mut cad = if use_cad {
        match CadCraft::discover() {
            Ok(cad) => {
                let cad_dir = out_dir.join("cad");
                let mut count = 0usize;
                let mut failure = None;
                for sheet in &sheets {
                    match cad.export_sheet(sheet, &cad_dir) {
                        Ok(paths) => {
                            count += paths.len();
                            files.extend(paths);
                        }
                        Err(e) => {
                            failure = Some(e.to_string());
                            break;
                        }
                    }
                }
                match failure {
                    Some(msg) => CadStatus::Failed(msg),
                    None => CadStatus::Written { files: count },
                }
            }
            Err(e) => CadStatus::Unavailable(e.to_string()),
        }
    } else {
        CadStatus::Skipped
    };
    if let CadStatus::Failed(msg) = &cad {
        eprintln!("warning: CADCraft export failed: {msg}");
    }

    let model3d = if use_3d {
        let model_dir = out_dir.join("3d");
        match SolidCraft::discover() {
            Ok(sc) => match sc.export_resolved(r, &model_dir) {
                Ok(m) => {
                    let all = m.all();
                    files.extend(all.iter().cloned());
                    Model3dStatus::Written {
                        files: all.len(),
                        bodies: m.bodies,
                    }
                }
                Err(e) => {
                    eprintln!("warning: SolidCraft 3D export failed: {e}");
                    Model3dStatus::Failed(e.to_string())
                }
            },
            Err(e) => Model3dStatus::Unavailable(e.to_string()),
        }
    } else {
        Model3dStatus::Skipped
    };

    let manifest = out_dir.join("build.json");
    let report = BuildReport {
        files: files.clone(),
        out_dir: out_dir.to_path_buf(),
        sheets: sheets.len(),
        cad: cad.clone(),
        model3d: model3d.clone(),
        diagnostics: r.diagnostics.clone(),
    };
    let manifest_json = json!({
        "project": r.project.project,
        "revision": r.project.revision,
        "files": files.iter().map(|p| rel(p, out_dir)).collect::<Vec<_>>(),
        "sheets": sheets.iter().map(|s| json!({"name": s.name, "title": s.title, "width_mm": s.width, "height_mm": s.height, "entities": s.entities.len()})).collect::<Vec<_>>(),
        "cad": report.to_json()["cad"].clone(),
        "model3d": report.to_json()["model3d"].clone(),
        "diagnostics": r.diagnostics,
    });
    fs::write(
        &manifest,
        serde_json::to_string_pretty(&manifest_json).unwrap_or_default(),
    )
    .map_err(|e| format!("cannot write {}: {e}", manifest.display()))?;
    files.push(manifest);
    cad = report.cad;
    Ok(BuildReport {
        files,
        out_dir: out_dir.to_path_buf(),
        sheets: sheets.len(),
        cad,
        model3d,
        diagnostics: r.diagnostics.clone(),
    })
}

/// Render one sheet to a single file. `.svg` is written natively; other
/// formats (`.png`, `.pdf`, `.dxf`) need CADCraft.
pub fn render(r: &Resolved, sheet_name: &str, out: &Path) -> Result<PathBuf, String> {
    let sheets = build_sheets(r);
    let sheet = sheets
        .iter()
        .find(|s| s.name == sheet_name)
        .ok_or_else(|| {
            let names: Vec<&str> = sheets.iter().map(|s| s.name.as_str()).collect();
            format!(
                "no sheet named '{sheet_name}'; available: {}",
                names.join(", ")
            )
        })?;
    let ext = out
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
    }
    match ext.as_str() {
        "svg" => {
            harness_draw::write_svg(sheet, out)
                .map_err(|e| format!("cannot write {}: {e}", out.display()))?;
            Ok(out.to_path_buf())
        }
        "png" | "pdf" | "dxf" => {
            let cad = CadCraft::discover().map_err(|e| e.to_string())?;
            let dir = out
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let stem = out
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&sheet.name)
                .to_string();
            cad.export_sheet_as(sheet, &dir, &stem, &ext)
                .map_err(|e: CadError| e.to_string())
        }
        _ => Err(format!(
            "unsupported output extension '.{ext}' (use .svg, .png, .pdf or .dxf)"
        )),
    }
}

// ---------------------------------------------------------------- edit

/// Options for an in-place source edit followed by an optional rebuild.
#[derive(Debug, Clone)]
pub struct EditOptions {
    pub project: PathBuf,
    pub library: Option<PathBuf>,
    pub op: EditOp,
    pub out: Option<PathBuf>,
    pub no_build: bool,
    pub no_cad: bool,
    pub no_3d: bool,
}

#[derive(Debug)]
pub enum EditError {
    /// Could not find/read/parse the project or its library (exit 2).
    Load(LoadError),
    /// The edit was refused before writing; the source file is unchanged (exit 1).
    Refused {
        message: String,
        diagnostics: Vec<Diagnostic>,
    },
    /// Writing the source or rebuilding failed (exit 1).
    Failed(String),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::Load(e) => write!(f, "{e}"),
            EditError::Refused { message, .. } => write!(f, "edit refused: {message}"),
            EditError::Failed(msg) => write!(f, "{msg}"),
        }
    }
}

impl EditError {
    pub fn exit_code(&self) -> u8 {
        match self {
            EditError::Load(_) => 2,
            EditError::Refused { .. } | EditError::Failed(_) => 1,
        }
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        match self {
            EditError::Refused { diagnostics, .. } => diagnostics,
            _ => &[],
        }
    }
}

#[derive(Debug, Clone)]
pub struct EditReport {
    pub project_path: PathBuf,
    pub outcome: EditOutcome,
    /// Rebuild result; `None` when the rebuild was skipped.
    pub build: Option<BuildReport>,
}

impl EditReport {
    pub fn failed(&self) -> bool {
        self.build
            .as_ref()
            .map(BuildReport::is_failed)
            .unwrap_or(false)
    }

    pub fn to_json(&self) -> Value {
        let path = self.project_path.display().to_string();
        json!({
            "ok": !self.failed(),
            "action": self.outcome.action,
            "id": self.outcome.id,
            "summary": self.outcome.summary,
            "details": self.outcome.details,
            "project_path": path,
            "updated": path,
            "built": self.build.is_some(),
            "build_failed": self.failed(),
            "build": self.build.as_ref().map(BuildReport::to_json),
            "diagnostics": self.build.as_ref().map(|b| b.diagnostics.clone()).unwrap_or_default(),
        })
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("{}\n", self.outcome.summary));
        for detail in &self.outcome.details {
            out.push_str(&format!("  {detail}\n"));
        }
        out.push_str(&format!("updated {}\n", self.project_path.display()));
        match &self.build {
            None => out.push_str("rebuild skipped\n"),
            Some(report) => {
                if !report.diagnostics.is_empty() {
                    out.push_str(&format_diagnostics(&report.diagnostics));
                }
                out.push_str(&format!(
                    "built {} sheet(s) into {}\n",
                    report.sheets,
                    report.out_dir.display()
                ));
                for f in &report.files {
                    let shown = f
                        .strip_prefix(&report.out_dir)
                        .unwrap_or(f)
                        .display()
                        .to_string()
                        .replace('\\', "/");
                    out.push_str(&format!("  {shown}\n"));
                }
                match &report.cad {
                    CadStatus::Written { files } => {
                        out.push_str(&format!("CADCraft DXF/PDF/PNG: {files} file(s) in cad/\n"))
                    }
                    CadStatus::Skipped => out.push_str("CADCraft export skipped (no_cad)\n"),
                    CadStatus::Unavailable(msg) => out.push_str(&format!(
                        "CADCraft unavailable, skipped DXF/PDF/PNG: {msg}\n"
                    )),
                    CadStatus::Failed(msg) => {
                        out.push_str(&format!("CADCraft export failed: {msg}\n"))
                    }
                }
                match &report.model3d {
                    Model3dStatus::Written { files, bodies } => out.push_str(&format!(
                        "SolidCraft 3D: {files} file(s), {bodies} simplified bodies in 3d/\n"
                    )),
                    Model3dStatus::Skipped => out.push_str("SolidCraft 3D skipped (no_3d)\n"),
                    Model3dStatus::Unavailable(msg) => {
                        out.push_str(&format!("SolidCraft unavailable, skipped 3D: {msg}\n"))
                    }
                    Model3dStatus::Failed(msg) => {
                        out.push_str(&format!("SolidCraft 3D export failed: {msg}\n"))
                    }
                }
            }
        }
        out.trim_end().to_string()
    }
}

fn project_out_dir(project_path: &Path) -> PathBuf {
    match project_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join("out"),
        _ => PathBuf::from("out"),
    }
}

/// Apply one edit to `harness.yaml`, validate the patched source, write it back
/// only if it has no errors, then rebuild CSV/SVG/CAD and (unless skipped) 3D.
pub fn edit_project(opts: &EditOptions) -> Result<EditReport, EditError> {
    let loaded = load(&opts.project, opts.library.as_deref()).map_err(EditError::Load)?;
    let text = fs::read_to_string(&loaded.project_path).map_err(|e| {
        EditError::Failed(format!(
            "cannot read {}: {e}",
            loaded.project_path.display()
        ))
    })?;
    let outcome =
        apply_edit(&text, &opts.op, &loaded.library).map_err(|message| EditError::Refused {
            message,
            diagnostics: Vec::new(),
        })?;

    // Validate the patched text before touching the source file. An edit that
    // would introduce any error is refused and harness.yaml stays as it was.
    let patched_project: Project =
        parse_project_yaml(&outcome.yaml).map_err(|e| EditError::Refused {
            message: format!("edited YAML would not parse: {e}"),
            diagnostics: Vec::new(),
        })?;
    let resolved = resolve(patched_project, loaded.library.clone());
    if resolved.error_count() > 0 {
        let n = resolved.error_count();
        return Err(EditError::Refused {
            message: format!(
                "edit would leave {n} project error(s); {} was not changed",
                loaded.project_path.display()
            ),
            diagnostics: resolved.diagnostics,
        });
    }

    fs::write(&loaded.project_path, &outcome.yaml).map_err(|e| {
        EditError::Failed(format!(
            "cannot write {}: {e}",
            loaded.project_path.display()
        ))
    })?;

    let build = if opts.no_build {
        None
    } else {
        let out = opts
            .out
            .clone()
            .unwrap_or_else(|| project_out_dir(&loaded.project_path));
        let report = build_with_3d(&resolved, &out, !opts.no_cad, !opts.no_3d).map_err(|e| {
            EditError::Failed(format!(
                "updated {}, but rebuild failed: {e}",
                loaded.project_path.display()
            ))
        })?;
        Some(report)
    };

    Ok(EditReport {
        project_path: loaded.project_path,
        outcome,
        build,
    })
}

/// Parse a CLI/MCP coordinate pair written as `"x,y"` (brackets and whitespace
/// around a single pair are accepted).
pub fn parse_pair_arg(text: &str) -> Result<[f64; 2], String> {
    let trimmed = text.trim().trim_matches(|c| c == '[' || c == ']');
    let parts: Vec<&str> = trimmed
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 2 {
        return Err(format!("expected 'x,y', got '{text}'"));
    }
    let x = parts[0]
        .parse::<f64>()
        .map_err(|_| format!("invalid x coordinate '{}' in '{text}'", parts[0]))?;
    let y = parts[1]
        .parse::<f64>()
        .map_err(|_| format!("invalid y coordinate '{}' in '{text}'", parts[1]))?;
    if !x.is_finite() || !y.is_finite() {
        return Err(format!("coordinates must be finite numbers in '{text}'"));
    }
    Ok([x, y])
}

/// Parse route points written as `"x,y x,y ..."` (brackets, commas between
/// bracketed points and semicolons are tolerated).
pub fn parse_points_arg(text: &str) -> Result<Vec<[f64; 2]>, String> {
    let normalized = text.replace(['[', ']'], " ").replace(';', " ");
    let mut points = Vec::new();
    for token in normalized.split_whitespace() {
        let token = token.trim_matches(',');
        if token.is_empty() {
            continue;
        }
        let pair =
            parse_pair_arg(token).map_err(|e| format!("invalid route point '{token}': {e}"))?;
        points.push(pair);
    }
    if points.len() < 2 {
        return Err("points needs at least two 'x,y' pairs".to_string());
    }
    Ok(points)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
