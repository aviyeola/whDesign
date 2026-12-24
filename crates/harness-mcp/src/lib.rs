//! Minimal MCP (Model Context Protocol) server over stdio for the wire harness
//! designer. Messages are newline-delimited JSON-RPC 2.0 on stdin/stdout.
//!
//! Tools wrap the operations in `harness-cli`: inspect, check, build, render
//! and browse the part library. The harness files (`harness.yaml` + library
//! YAML) stay the source of truth; the agent edits them directly and calls
//! these tools to validate and produce drawings/BOM.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use harness_cli::{
    build_with_3d, check_json, check_text, edit_project, format_diagnostics, inspect_json,
    inspect_text, load_resolved, model3d, parse_pair_arg, parse_points_arg, parts_json, parts_rows,
    parts_text, render, CadStatus, EditOptions, Model3dStatus, PARTS_KINDS,
};
use harness_core::edit::{EditOp, NodeKind};
use harness_core::library::Library;
use harness_core::project::load;
use serde_json::{json, Value};

/// Protocol revision offered when the client does not name one.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

// ---------------------------------------------------------------- stdio loop

/// Serve MCP on stdin/stdout until EOF. Each input line is one JSON-RPC
/// message; notifications (no `id`) produce no response.
pub fn serve() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if let Some(reply) = handle_line(&line) {
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Handle one JSON-RPC line. Returns the JSON response line, or `None` when
/// the message needs no reply (notifications, blank lines).
pub fn handle_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let msg: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            return Some(
                json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                })
                .to_string(),
            )
        }
    };
    let id = msg.get("id").cloned();
    let method = match msg.get("method").and_then(Value::as_str) {
        Some(m) => m.to_string(),
        None => {
            return id.map(|id| {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32600, "message": "invalid request: missing method" }
                })
                .to_string()
            })
        }
    };
    let params = msg.get("params").cloned().unwrap_or(Value::Null);

    if method.starts_with("notifications/") || id.is_none() {
        // Notifications (initialized, cancelled, ...) never get a response.
        return None;
    }
    let id = id.unwrap();

    let response = match method.as_str() {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty());
            json!({
                "protocolVersion": requested.unwrap_or(PROTOCOL_VERSION),
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "harness", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Wire harness designer. Files (harness.yaml and library YAML) are the source of truth. Call harness_inspect / harness_check after edits, harness_edit to change a connector/splice position or a cable length/route in harness.yaml and rebuild all outputs (it refuses edits that would leave project errors), then harness_build to write CSV, SVG and CADCraft DXF/PDF/PNG drawings; harness_model3d (or harness_build with three_d) writes the simplified SolidCraft 3D model (connector blocks, cable tubes, splice markers only; no pins)."
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tool_definitions() }),
        "tools/call" => match call_tool(&params) {
            Ok(result) => result,
            Err(ToolError::Rpc(code, message)) => {
                return Some(
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": code, "message": message }
                    })
                    .to_string(),
                )
            }
            Err(ToolError::Tool(message)) => tool_result(&message, true),
        },
        other => {
            return Some(
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32601, "message": format!("method not found: {other}") }
                })
                .to_string(),
            )
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": response }).to_string())
}

fn tool_result(text: &str, is_error: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

// ---------------------------------------------------------------- tool list

fn tool_definitions() -> Vec<Value> {
    let project_schema = json!({
        "type": "object",
        "properties": {
            "project": { "type": "string", "description": "Project directory or harness.yaml path (default: current directory)" },
            "library": { "type": "string", "description": "Override the part library YAML" },
            "json": { "type": "boolean", "description": "Return JSON instead of text" }
        }
    });
    let with = |mut base: Value, extra: Value| {
        if let (Some(props), Value::Object(extra)) = (
            base.get_mut("properties").and_then(Value::as_object_mut),
            extra,
        ) {
            for (k, v) in extra {
                props.insert(k, v);
            }
        }
        base
    };
    vec![
        json!({
            "name": "harness_inspect",
            "description": "Resolve a harness project and report connectors, cables, wires, route/developed/cut lengths, shield/drain and twist figures.",
            "inputSchema": project_schema
        }),
        json!({
            "name": "harness_check",
            "description": "Validate a harness project and report diagnostics (errors E###, warnings W###, info I###).",
            "inputSchema": project_schema
        }),
        json!({
            "name": "harness_build",
            "description": "Write wire-list.csv, bom.csv, label-list.csv, SVG previews and CADCraft DXF/PDF/PNG drawings for a project. With three_d=true also writes the simplified SolidCraft 3D model into out/3d.",
            "inputSchema": with(project_schema.clone(), json!({
                "out": { "type": "string", "description": "Output directory (default: <project>/out)" },
                "no_cad": { "type": "boolean", "description": "Skip CADCraft DXF/PDF/PNG export (CSV and SVG only)" },
                "three_d": { "type": "boolean", "description": "Also generate the simplified SolidCraft 3D model (connector blocks, cable tubes, splice markers; no pins)" }
            }))
        }),
        json!({
            "name": "harness_edit",
            "description": "Edit harness.yaml in place (move a connector/splice, resize a cable route, or replace a cable route) and rebuild CSV/SVG/CAD plus the simplified SolidCraft 3D model in one step. Refuses edits that would leave project errors and leaves harness.yaml unchanged. Use no_build=true to update the source only; no_cad/no_3d skip those outputs during rebuild.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["move_connector", "move_splice", "resize_cable", "set_route"],
                        "description": "Edit operation to apply"
                    },
                    "id": { "type": "string", "description": "Connector id (move_connector), splice id (move_splice), or cable id (resize_cable/set_route)" },
                    "project": { "type": "string", "description": "Project directory or harness.yaml path (default: current directory)" },
                    "library": { "type": "string", "description": "Override the part library YAML" },
                    "to": {
                        "description": "Destination for move_connector/move_splice",
                        "oneOf": [
                            { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                            { "type": "string", "description": "\"x,y\"" }
                        ]
                    },
                    "by": {
                        "description": "Offset from the current position for move_connector/move_splice",
                        "oneOf": [
                            { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                            { "type": "string", "description": "\"dx,dy\"" }
                        ]
                    },
                    "length_mm": { "type": "number", "description": "Target route length in mm for resize_cable" },
                    "by_mm": { "type": "number", "description": "Route-length change in mm (positive or negative) for resize_cable" },
                    "points": {
                        "description": "Replacement route points for set_route; node positions are not moved",
                        "oneOf": [
                            {
                                "type": "array",
                                "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                            },
                            { "type": "string", "description": "\"x,y x,y ...\"" }
                        ]
                    },
                    "out": { "type": "string", "description": "Output directory (default: <project>/out)" },
                    "no_build": { "type": "boolean", "description": "Update harness.yaml only; do not rebuild outputs" },
                    "no_cad": { "type": "boolean", "description": "Skip CADCraft DXF/PDF/PNG export during rebuild" },
                    "no_3d": { "type": "boolean", "description": "Skip SolidCraft 3D export during rebuild" },
                    "json": { "type": "boolean", "description": "Return JSON instead of text" }
                },
                "required": ["action", "id"]
            }
        }),
        json!({
            "name": "harness_render",
            "description": "Render one drawing sheet to a single file; the output extension picks the format (.svg, .png, .pdf, .dxf).",
            "inputSchema": with(project_schema.clone(), json!({
                "out": { "type": "string", "description": "Output file path (required); extension picks the format" },
                "sheet": { "type": "string", "description": "Sheet name, e.g. 01-assembly, 02-cable-schedule, pinout-j1, 03-wire-list, 04-bom (default: 01-assembly)" }
            }))
        }),
        json!({
            "name": "harness_parts",
            "description": "List parts in the part library: connectors, wires, terminals, seals, coverings, shields, labels or cables.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": PARTS_KINDS, "description": "Library category (default: connectors)" },
                    "query": { "type": "string", "description": "Case-insensitive substring filter on id and description" },
                    "project": { "type": "string", "description": "Optional project whose configured library to use" },
                    "library": { "type": "string", "description": "Override the part library YAML" },
                    "json": { "type": "boolean", "description": "Return JSON instead of a text table" }
                }
            }
        }),
        json!({
            "name": "harness_model3d",
            "description": "Generate a simplified 3D SolidCraft model: connector body blocks, cable/bundle tubes and splice markers only (no pins). Writes the SolidCraft script, .sc design, STL and PNG preview.",
            "inputSchema": with(project_schema, json!({
                "out": { "type": "string", "description": "Output directory (default: <project>/out/3d)" }
            }))
        }),
    ]
}

// ---------------------------------------------------------------- tools

enum ToolError {
    /// JSON-RPC protocol error (unknown tool, bad params).
    Rpc(i32, String),
    /// Tool executed but failed; reported as an MCP tool result with isError.
    Tool(String),
}

fn call_tool(params: &Value) -> Result<Value, ToolError> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::Rpc(-32602, "tools/call requires params.name".into()))?;
    // `arguments` may be absent or null.
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return Err(ToolError::Rpc(
            -32602,
            "tools/call params.arguments must be an object".into(),
        ));
    }
    match name {
        "harness_check" => Ok(tool_check(&args)),
        "harness_inspect" => Ok(tool_inspect(&args)),
        "harness_build" => Ok(tool_build(&args)),
        "harness_edit" => Ok(tool_edit(&args)),
        "harness_model3d" => Ok(tool_model3d(&args)),
        "harness_render" => Ok(tool_render(&args)),
        "harness_parts" => Ok(tool_parts(&args)),
        other => Err(ToolError::Rpc(-32602, format!("unknown tool: {other}"))),
    }
}

fn arg_str(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

fn arg_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

fn load_or_err(args: &Value) -> Result<harness_core::Resolved, ToolError> {
    let project = arg_str(args, "project").unwrap_or_else(|| ".".to_string());
    let library = arg_str(args, "library");
    load_resolved(
        Path::new(project.as_str()),
        library.as_deref().map(Path::new),
    )
    .map_err(|e| ToolError::Tool(format!("error: {e}")))
}

fn tool_check(args: &Value) -> Value {
    let r = match load_or_err(args) {
        Ok(r) => r,
        Err(ToolError::Tool(msg)) => return tool_result(&msg, true),
        Err(ToolError::Rpc(c, m)) => return tool_result(&format!("{c}: {m}"), true),
    };
    let errors = r.error_count();
    let text = if arg_bool(args, "json").unwrap_or(false) {
        serde_json::to_string_pretty(&check_json(&r)).unwrap_or_default()
    } else {
        check_text(&r)
    };
    tool_result(&text, errors > 0)
}

fn tool_inspect(args: &Value) -> Value {
    let r = match load_or_err(args) {
        Ok(r) => r,
        Err(ToolError::Tool(msg)) => return tool_result(&msg, true),
        Err(ToolError::Rpc(c, m)) => return tool_result(&format!("{c}: {m}"), true),
    };
    let text = if arg_bool(args, "json").unwrap_or(false) {
        serde_json::to_string_pretty(&inspect_json(&r)).unwrap_or_default()
    } else {
        inspect_text(&r)
    };
    tool_result(&text, false)
}

fn tool_build(args: &Value) -> Value {
    let r = match load_or_err(args) {
        Ok(r) => r,
        Err(ToolError::Tool(msg)) => return tool_result(&msg, true),
        Err(ToolError::Rpc(c, m)) => return tool_result(&format!("{c}: {m}"), true),
    };
    if r.error_count() > 0 {
        return tool_result(
            &format!(
                "{}\nproject has errors; fix them before building drawings",
                check_text(&r)
            ),
            true,
        );
    }
    let project = arg_str(args, "project").unwrap_or_else(|| ".".to_string());
    let out = match arg_str(args, "out") {
        Some(o) => PathBuf::from(o),
        None => default_out(Path::new(&project)),
    };
    let use_cad = !arg_bool(args, "no_cad").unwrap_or(false);
    let use_3d = arg_bool(args, "three_d").unwrap_or(false);
    let report = match build_with_3d(&r, &out, use_cad, use_3d) {
        Ok(report) => report,
        Err(e) => return tool_result(&format!("error: {e}"), true),
    };
    let failed = matches!(report.cad, CadStatus::Failed(_))
        || matches!(report.model3d, Model3dStatus::Failed(_));
    let text = if arg_bool(args, "json").unwrap_or(false) {
        serde_json::to_string_pretty(&report.to_json()).unwrap_or_default()
    } else {
        let mut s = String::new();
        if !report.diagnostics.is_empty() {
            s.push_str(&format_diagnostics(&report.diagnostics));
        }
        s.push_str(&format!(
            "built {} sheet(s) into {}\n",
            report.sheets,
            report.out_dir.display()
        ));
        for f in &report.files {
            let shown = f.strip_prefix(&report.out_dir).unwrap_or(f);
            s.push_str(&format!("  {}\n", shown.display()));
        }
        match &report.cad {
            CadStatus::Written { files } => {
                s.push_str(&format!("CADCraft DXF/PDF/PNG: {files} file(s) in cad/\n"))
            }
            CadStatus::Skipped => s.push_str("CADCraft export skipped (no_cad)\n"),
            CadStatus::Unavailable(msg) => s.push_str(&format!(
                "CADCraft unavailable, skipped DXF/PDF/PNG: {msg}\n"
            )),
            CadStatus::Failed(msg) => s.push_str(&format!("CADCraft export failed: {msg}\n")),
        }
        match &report.model3d {
            Model3dStatus::Written { files, bodies } => s.push_str(&format!(
                "SolidCraft 3D: {files} file(s), {bodies} simplified bodies in 3d/\n"
            )),
            Model3dStatus::Skipped => {}
            Model3dStatus::Unavailable(msg) => {
                s.push_str(&format!("SolidCraft unavailable, skipped 3D: {msg}\n"))
            }
            Model3dStatus::Failed(msg) => s.push_str(&format!("SolidCraft 3D failed: {msg}\n")),
        }
        s.trim_end().to_string()
    };
    tool_result(&text, failed)
}

fn arg_edit_number(args: &Value, key: &str) -> Result<Option<f64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be a number")),
    }
}

fn arg_edit_pair(args: &Value, key: &str) -> Result<Option<[f64; 2]>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => parse_pair_arg(s).map(Some),
        Some(Value::Array(items)) if items.len() == 2 => {
            let x = items[0]
                .as_f64()
                .ok_or_else(|| format!("'{key}' must be [x, y] or \"x,y\""))?;
            let y = items[1]
                .as_f64()
                .ok_or_else(|| format!("'{key}' must be [x, y] or \"x,y\""))?;
            if !x.is_finite() || !y.is_finite() {
                return Err(format!("'{key}' coordinates must be finite"));
            }
            Ok(Some([x, y]))
        }
        Some(_) => Err(format!("'{key}' must be [x, y] or \"x,y\"")),
    }
}

fn arg_edit_points(args: &Value, key: &str) -> Result<Option<Vec<[f64; 2]>>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => parse_points_arg(s).map(Some),
        Some(Value::Array(items)) => {
            let mut points = Vec::with_capacity(items.len());
            for item in items {
                let Value::Array(pair) = item else {
                    return Err(format!("'{key}' must be [[x, y], ...] or \"x,y x,y ...\""));
                };
                if pair.len() != 2 {
                    return Err(format!("each point in '{key}' needs exactly two numbers"));
                }
                let x = pair[0]
                    .as_f64()
                    .ok_or_else(|| format!("each point in '{key}' needs two numbers"))?;
                let y = pair[1]
                    .as_f64()
                    .ok_or_else(|| format!("each point in '{key}' needs two numbers"))?;
                if !x.is_finite() || !y.is_finite() {
                    return Err(format!("'{key}' coordinates must be finite"));
                }
                points.push([x, y]);
            }
            if points.len() < 2 {
                return Err(format!("'{key}' needs at least two points"));
            }
            Ok(Some(points))
        }
        Some(_) => Err(format!("'{key}' must be [[x, y], ...] or \"x,y x,y ...\"")),
    }
}

fn tool_edit(args: &Value) -> Value {
    let action = arg_str(args, "action").unwrap_or_default();
    let id = match arg_str(args, "id") {
        Some(id) if !id.trim().is_empty() => id,
        _ => {
            return tool_result(
                "error: harness_edit requires non-empty 'action' and 'id'",
                true,
            )
        }
    };
    let to = match arg_edit_pair(args, "to") {
        Ok(v) => v,
        Err(e) => return tool_result(&format!("error: {e}"), true),
    };
    let by = match arg_edit_pair(args, "by") {
        Ok(v) => v,
        Err(e) => return tool_result(&format!("error: {e}"), true),
    };
    let length_mm = match arg_edit_number(args, "length_mm") {
        Ok(v) => v,
        Err(e) => return tool_result(&format!("error: {e}"), true),
    };
    let by_mm = match arg_edit_number(args, "by_mm") {
        Ok(v) => v,
        Err(e) => return tool_result(&format!("error: {e}"), true),
    };
    let points = match arg_edit_points(args, "points") {
        Ok(v) => v,
        Err(e) => return tool_result(&format!("error: {e}"), true),
    };

    let op = match action.as_str() {
        "move_connector" | "move_splice" => {
            if length_mm.is_some() || by_mm.is_some() || points.is_some() {
                return tool_result(
                    "error: length_mm, by_mm and points are not valid for move actions",
                    true,
                );
            }
            if to.is_some() == by.is_some() {
                return tool_result(
                    "error: move actions need exactly one of 'to' or 'by'",
                    true,
                );
            }
            let kind = if action == "move_connector" {
                NodeKind::Connector
            } else {
                NodeKind::Splice
            };
            EditOp::MoveNode { kind, id, to, by }
        }
        "resize_cable" => {
            if to.is_some() || by.is_some() || points.is_some() {
                return tool_result(
                    "error: to, by and points are not valid for resize_cable",
                    true,
                );
            }
            if length_mm.is_some() == by_mm.is_some() {
                return tool_result(
                    "error: resize_cable needs exactly one of 'length_mm' or 'by_mm'",
                    true,
                );
            }
            EditOp::ResizeCable {
                id,
                length_mm,
                by_mm,
            }
        }
        "set_route" => {
            if to.is_some() || by.is_some() || length_mm.is_some() || by_mm.is_some() {
                return tool_result(
                    "error: to, by, length_mm and by_mm are not valid for set_route",
                    true,
                );
            }
            let Some(route) = points else {
                return tool_result("error: set_route needs 'points'", true);
            };
            EditOp::SetRoute { id, route }
        }
        other => {
            return tool_result(
                &format!(
                    "error: unknown edit action '{other}'; expected move_connector, move_splice, resize_cable or set_route"
                ),
                true,
            )
        }
    };

    let opts = EditOptions {
        project: PathBuf::from(arg_str(args, "project").unwrap_or_else(|| ".".to_string())),
        library: arg_str(args, "library").map(PathBuf::from),
        op,
        out: arg_str(args, "out").map(PathBuf::from),
        no_build: arg_bool(args, "no_build").unwrap_or(false),
        no_cad: arg_bool(args, "no_cad").unwrap_or(false),
        no_3d: arg_bool(args, "no_3d").unwrap_or(false),
    };
    match edit_project(&opts) {
        Ok(report) => {
            let text = if arg_bool(args, "json").unwrap_or(false) {
                serde_json::to_string_pretty(&report.to_json()).unwrap_or_default()
            } else {
                report.to_text()
            };
            tool_result(&text, report.failed())
        }
        Err(e) => {
            let mut text = format!("error: {e}");
            if !e.diagnostics().is_empty() {
                text.push('\n');
                text.push_str(format_diagnostics(e.diagnostics()).trim_end());
            }
            tool_result(&text, true)
        }
    }
}

fn tool_model3d(args: &Value) -> Value {
    let r = match load_or_err(args) {
        Ok(r) => r,
        Err(ToolError::Tool(msg)) => return tool_result(&msg, true),
        Err(ToolError::Rpc(c, m)) => return tool_result(&format!("{c}: {m}"), true),
    };
    if r.error_count() > 0 {
        return tool_result(
            &format!(
                "{}\nproject has errors; fix them before generating a 3D model",
                check_text(&r)
            ),
            true,
        );
    }
    let project = arg_str(args, "project").unwrap_or_else(|| ".".to_string());
    let out = match arg_str(args, "out") {
        Some(o) => PathBuf::from(o),
        None => default_out(Path::new(&project)).join("3d"),
    };
    let report = match model3d(&r, &out) {
        Ok(report) => report,
        Err(e) => return tool_result(&format!("error: {e}"), true),
    };
    let text = if arg_bool(args, "json").unwrap_or(false) {
        serde_json::to_string_pretty(&report.to_json()).unwrap_or_default()
    } else {
        let mut s = format!(
            "wrote simplified 3D model ({} bodies) into {}\n",
            report.bodies,
            report.out_dir.display()
        );
        for f in &report.files {
            let shown = f.strip_prefix(&report.out_dir).unwrap_or(f);
            s.push_str(&format!("  {}\n", shown.display()));
        }
        s.trim_end().to_string()
    };
    tool_result(&text, false)
}

fn tool_render(args: &Value) -> Value {
    let out = match arg_str(args, "out") {
        Some(o) if !o.trim().is_empty() => PathBuf::from(o),
        _ => return tool_result("error: harness_render requires the 'out' file path", true),
    };
    let sheet = arg_str(args, "sheet").unwrap_or_else(|| "01-assembly".to_string());
    let r = match load_or_err(args) {
        Ok(r) => r,
        Err(ToolError::Tool(msg)) => return tool_result(&msg, true),
        Err(ToolError::Rpc(c, m)) => return tool_result(&format!("{c}: {m}"), true),
    };
    if r.error_count() > 0 {
        return tool_result(
            &format!(
                "{}\nproject has errors; fix them before rendering",
                check_text(&r)
            ),
            true,
        );
    }
    match render(&r, &sheet, &out) {
        Ok(path) => tool_result(&format!("wrote {}", path.display()), false),
        Err(e) => tool_result(&format!("error: {e}"), true),
    }
}

fn tool_parts(args: &Value) -> Value {
    let kind = arg_str(args, "kind").unwrap_or_else(|| "connectors".to_string());
    if !PARTS_KINDS.contains(&kind.as_str()) {
        return tool_result(
            &format!(
                "error: unknown kind '{kind}'; expected one of {}",
                PARTS_KINDS.join(", ")
            ),
            true,
        );
    }
    let library = arg_str(args, "library");
    let project = arg_str(args, "project");
    let lib = if let Some(project) = &project {
        match load(
            Path::new(project.as_str()),
            library.as_deref().map(Path::new),
        ) {
            Ok(loaded) => loaded.library,
            Err(e) => return tool_result(&format!("error: {e}"), true),
        }
    } else if let Some(library) = &library {
        match Library::load(Path::new(library.as_str())) {
            Ok(lib) => lib,
            Err(e) => return tool_result(&format!("error: {e}"), true),
        }
    } else {
        Library::embedded()
    };
    let query = arg_str(args, "query");
    let rows = parts_rows(&lib, &kind, query.as_deref());
    let text = if arg_bool(args, "json").unwrap_or(false) {
        serde_json::to_string_pretty(&parts_json(&kind, &rows)).unwrap_or_default()
    } else {
        parts_text(&kind, &rows)
    };
    tool_result(&text, false)
}

/// Default output directory for a project path: `<project dir>/out`.
fn default_out(project: &Path) -> PathBuf {
    let looks_like_file = project
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
        .unwrap_or(false)
        || project.is_file();
    if looks_like_file {
        project
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("out")
    } else {
        project.join("out")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(line: Value) -> Value {
        let reply = handle_line(&line.to_string()).expect("reply");
        serde_json::from_str(&reply).expect("json reply")
    }

    #[test]
    fn ignores_notifications_and_blank_lines() {
        assert!(handle_line("").is_none());
        assert!(handle_line("   ").is_none());
        assert!(handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        assert!(handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"unknown/note"}"#).is_some());
    }

    #[test]
    fn initialize_ping_and_tools_list() {
        let init = call(json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name":"t","version":"0"} }
        }));
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], "harness");
        assert!(init["result"]["capabilities"]["tools"].is_object());

        let ping = call(json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}));
        assert_eq!(ping["result"], json!({}));

        let list = call(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}));
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "harness_inspect",
                "harness_check",
                "harness_build",
                "harness_edit",
                "harness_render",
                "harness_parts",
                "harness_model3d"
            ]
        );
        for t in list["result"]["tools"].as_array().unwrap() {
            assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        }
    }

    #[test]
    fn protocol_errors() {
        let parse = handle_line("{not json").unwrap();
        let parsed: Value = serde_json::from_str(&parse).unwrap();
        assert_eq!(parsed["error"]["code"], -32700);

        let unknown = call(json!({"jsonrpc": "2.0", "id": 4, "method": "bogus/method"}));
        assert_eq!(unknown["error"]["code"], -32601);

        let tool = call(json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": {"name": "nope", "arguments": {}}}));
        assert_eq!(tool["error"]["code"], -32602);

        let missing =
            call(json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {}}));
        assert_eq!(missing["error"]["code"], -32602);
    }

    fn demo_path() -> String {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/demo")
            .display()
            .to_string()
    }

    #[test]
    fn parts_tool_lists_and_filters() {
        let reply = call(json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {"name": "harness_parts", "arguments": {"kind": "connectors", "query": "micro-fit", "json": true}}}));
        assert_eq!(reply["result"]["isError"], false);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let parsed: Value = serde_json::from_str(text).unwrap();
        assert_eq!(parsed["kind"], "connectors");
        assert!(parsed["count"].as_u64().unwrap() >= 2);
        let bad = call(json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": {"name": "harness_parts", "arguments": {"kind": "nonsense"}}}));
        assert_eq!(bad["result"]["isError"], true);
    }

    #[test]
    fn inspect_check_and_render_demo() {
        let inspect = call(json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": {"name": "harness_inspect", "arguments": {"project": demo_path(), "json": true}}}));
        assert_eq!(inspect["result"]["isError"], false);
        let parsed: Value =
            serde_json::from_str(inspect["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(parsed["summary"]["wires"], 4);
        assert_eq!(parsed["wires"][0]["cut_length_mm"], 250.0);

        let check = call(json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call",
            "params": {"name": "harness_check", "arguments": {"project": demo_path()}}}));
        assert_eq!(check["result"]["isError"], false);
        assert!(check["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("0 error(s)"));

        // Render one SVG sheet to a temp file.
        let tmp = std::env::temp_dir().join(format!("harness-mcp-test-{}.svg", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let render = call(json!({"jsonrpc": "2.0", "id": 11, "method": "tools/call",
            "params": {"name": "harness_render", "arguments": {
                "project": demo_path(), "sheet": "01-assembly", "out": tmp.display().to_string()}}}));
        assert_eq!(render["result"]["isError"], false, "{render}");
        assert!(tmp.is_file());
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn build_without_cad_writes_csv_and_svg() {
        let out = std::env::temp_dir().join(format!("harness-mcp-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let reply = call(json!({"jsonrpc": "2.0", "id": 12, "method": "tools/call",
            "params": {"name": "harness_build", "arguments": {
                "project": demo_path(), "out": out.display().to_string(), "no_cad": true, "json": true}}}));
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let parsed: Value =
            serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(parsed["sheets"], 6);
        assert_eq!(parsed["cad"]["status"], "skipped");
        assert!(out.join("wire-list.csv").is_file());
        assert!(out.join("bom.csv").is_file());
        assert!(out.join("svg/01-assembly.svg").is_file());
        assert!(out.join("build.json").is_file());
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn edit_tool_updates_temp_copy_rebuilds_and_refuses_invalid_route() {
        let dir = std::env::temp_dir().join(format!("harness-mcp-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/demo/harness.yaml");
        let source = std::fs::read_to_string(&demo).unwrap();
        let yaml_path = dir.join("harness.yaml");
        std::fs::write(&yaml_path, &source).unwrap();
        let out = dir.join("out");

        let reply = call(json!({"jsonrpc": "2.0", "id": 20, "method": "tools/call",
        "params": {"name": "harness_edit", "arguments": {
            "project": dir.display().to_string(),
            "action": "resize_cable", "id": "C1", "length_mm": 270,
            "out": out.display().to_string(), "no_cad": true, "no_3d": true, "json": true
        }}}));
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let parsed: Value =
            serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["action"], "resize_cable");
        assert_eq!(parsed["id"], "C1");
        assert_eq!(parsed["built"], true);
        assert_eq!(parsed["build"]["sheets"], 6);
        assert_eq!(parsed["build"]["cad"]["status"], "skipped");
        assert_eq!(parsed["build"]["model3d"]["status"], "skipped");
        let updated = std::fs::read_to_string(&yaml_path).unwrap();
        assert!(
            updated.contains("route: [[0, 0], [140, 0], [140, 130]]"),
            "{updated}"
        );
        assert!(
            updated.starts_with("# Demo point-to-point harness"),
            "{updated}"
        );
        let csv = std::fs::read_to_string(out.join("wire-list.csv")).unwrap();
        assert!(csv.contains("320.0"), "{csv}");

        // Refused edit: mismatched route endpoints (E044) must not touch the file.
        let refused = call(json!({"jsonrpc": "2.0", "id": 21, "method": "tools/call",
        "params": {"name": "harness_edit", "arguments": {
            "project": dir.display().to_string(),
            "action": "set_route", "id": "C1",
            "points": [[0, 0], [100, 0], [100, 100]], "no_build": true, "json": true
        }}}));
        assert_eq!(refused["result"]["isError"], true);
        let text = refused["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("edit refused"), "{text}");
        assert!(text.contains("E044"), "{text}");
        assert_eq!(std::fs::read_to_string(&yaml_path).unwrap(), updated);

        // Moving a connector with a string offset works and can skip the rebuild.
        let moved = call(json!({"jsonrpc": "2.0", "id": 22, "method": "tools/call",
        "params": {"name": "harness_edit", "arguments": {
            "project": yaml_path.display().to_string(),
            "action": "move_connector", "id": "P1", "by": "10,-10",
            "no_build": true, "json": true
        }}}));
        assert_eq!(moved["result"]["isError"], false, "{moved}");
        let moved_json: Value =
            serde_json::from_str(moved["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(moved_json["built"], false);
        let moved_yaml = std::fs::read_to_string(&yaml_path).unwrap();
        assert!(moved_yaml.contains("at: [150, 120]"), "{moved_yaml}");
        assert!(
            moved_yaml.contains("route: [[0, 0], [140, 0], [150, 120]]"),
            "{moved_yaml}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_project_reports_tool_error() {
        let reply = call(json!({"jsonrpc": "2.0", "id": 13, "method": "tools/call",
            "params": {"name": "harness_check", "arguments": {"project": "Z:/no/such/dir"}}}));
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("error: "), "{text}");
    }

    #[test]
    fn model3d_tool_generates_simplified_model() {
        let out = std::env::temp_dir().join(format!("harness-mcp-3d-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let reply = call(json!({"jsonrpc": "2.0", "id": 14, "method": "tools/call",
            "params": {"name": "harness_model3d", "arguments": {
                "project": demo_path(), "out": out.display().to_string(), "json": true}}}));
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        if reply["result"]["isError"] == true {
            // SolidCraft is an optional external tool.
            assert!(text.contains("SolidCraft"), "{text}");
            return;
        }
        let parsed: Value = serde_json::from_str(text).unwrap();
        assert_eq!(parsed["status"], "written");
        assert_eq!(parsed["bodies"], 5);
        assert!(out.join("harness-solidcraft.json").is_file());
        assert!(out.join("harness.stl").is_file());
        assert!(out.join("harness.sc").is_file());
        assert!(out.join("harness.png").is_file());
        let script = std::fs::read_to_string(out.join("harness-solidcraft.json")).unwrap();
        let lower = script.to_lowercase();
        for banned in ["pin", "cavity", "terminal", "wire_"] {
            assert!(!lower.contains(banned), "3D script mentions {banned}");
        }
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn default_out_follows_project() {
        assert_eq!(
            default_out(Path::new("examples/demo")),
            PathBuf::from("examples/demo/out")
        );
        assert_eq!(
            default_out(Path::new("examples/demo/harness.yaml")),
            PathBuf::from("examples/demo/out")
        );
    }
}
