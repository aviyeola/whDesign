//! SolidCraft 3D backend: turns a resolved harness into a simplified solid model
//! through `solidcraft-cli`, pinned to a tested SolidCraft version.
//!
//! The model intentionally shows only the physical layout, never electrical detail:
//! one simple box per connector body, one round tube per cable route (a cylinder per
//! straight segment with spherical elbows), and one sphere per splice point. There are
//! no pins, cavities, terminals, individual wires or wire-level connections.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use harness_core::geometry::{clean_polyline, Point};
use harness_core::resolve::Resolved;
use serde_json::{json, Value};

/// The SolidCraft CLI release this adapter is written and tested against.
pub const PINNED_VERSION: &str = "0.45.0";

#[cfg(windows)]
const BIN_NAME: &str = "solidcraft-cli.exe";
#[cfg(not(windows))]
const BIN_NAME: &str = "solidcraft-cli";

/// File names written into the 3D output directory.
pub const SCRIPT_FILE: &str = "harness-solidcraft.json";
pub const STL_FILE: &str = "harness.stl";
pub const DESIGN_FILE: &str = "harness.sc";
pub const IMAGE_FILE: &str = "harness.png";

/// Colours assigned to the simplified bodies.
pub const CONNECTOR_COLOR: &str = "#1f2937";
pub const CABLE_COLOR: &str = "#2563eb";
pub const SPLICE_COLOR: &str = "#f59e0b";

#[derive(Debug, thiserror::Error)]
pub enum SolidError {
    #[error(
        "SolidCraft CLI ({BIN_NAME}) not found; install SolidCraft {PINNED_VERSION} or set SOLIDCRAFT_CLI to the solidcraft-cli executable"
    )]
    NotFound,
    #[error("cannot run SolidCraft at {path}: {source}")]
    Spawn {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not read the SolidCraft version from {path}: {output}")]
    BadVersion { path: PathBuf, output: String },
    #[error(
        "SolidCraft at {path} is version {found}, but this harness is pinned to {expected}; install {expected} or point SOLIDCRAFT_CLI at it (set HARNESS_SOLIDCRAFT_ANY_VERSION=1 to bypass)"
    )]
    Version {
        path: PathBuf,
        found: String,
        expected: String,
    },
    #[error("writing {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("SolidCraft exited with {status} during {step}: {stderr}")]
    CommandFailed {
        step: String,
        status: String,
        stderr: String,
    },
}

#[derive(Debug, Clone)]
pub struct SolidCraft {
    cli: PathBuf,
    version: String,
}

/// Files produced by [`SolidCraft::export_resolved`].
#[derive(Debug, Clone)]
pub struct Model3dFiles {
    pub script: PathBuf,
    pub stl: PathBuf,
    pub design: PathBuf,
    pub png: PathBuf,
    /// Number of solid bodies created by the script (connector blocks, cable
    /// segments/elbows and splice markers).
    pub bodies: usize,
}

impl Model3dFiles {
    pub fn all(&self) -> Vec<PathBuf> {
        vec![
            self.script.clone(),
            self.stl.clone(),
            self.design.clone(),
            self.png.clone(),
        ]
    }
}

impl SolidCraft {
    /// Find `solidcraft-cli`: `SOLIDCRAFT_CLI`, then `PATH`, then common install folders.
    pub fn discover() -> Result<Self, SolidError> {
        if let Some(path) = env::var_os("SOLIDCRAFT_CLI") {
            let path = PathBuf::from(path);
            if !path.as_os_str().is_empty() {
                return Self::from_path(path);
            }
        }
        for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
            let candidate = dir.join(BIN_NAME);
            if candidate.is_file() {
                return Self::from_path(candidate);
            }
        }
        for candidate in candidate_paths() {
            if candidate.is_file() {
                return Self::from_path(candidate);
            }
        }
        Err(SolidError::NotFound)
    }

    /// Use a specific executable and check its version.
    pub fn from_path(path: PathBuf) -> Result<Self, SolidError> {
        if !path.is_file() {
            return Err(SolidError::NotFound);
        }
        let output = plain_command(&path)
            .arg("--version")
            .output()
            .map_err(|source| SolidError::Spawn {
                path: path.clone(),
                source,
            })?;
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let version = text
            .split_whitespace()
            .map(|tok| tok.trim_start_matches('v'))
            .find(|tok| {
                tok.contains('.')
                    && tok
                        .chars()
                        .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
            })
            .unwrap_or("")
            .to_string();
        if version.is_empty() {
            return Err(SolidError::BadVersion { path, output: text });
        }
        let bypass = env::var_os("HARNESS_SOLIDCRAFT_ANY_VERSION").is_some();
        if !bypass && version != PINNED_VERSION {
            return Err(SolidError::Version {
                path,
                found: version,
                expected: PINNED_VERSION.to_string(),
            });
        }
        Ok(Self { cli: path, version })
    }

    pub fn path(&self) -> &Path {
        &self.cli
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// Build the simplified model for a resolved harness into `out_dir`.
    ///
    /// Writes the SolidCraft script, runs it to save the design and export STL,
    /// then renders a PNG preview. No pins, cavities, terminals or individual
    /// wires are modeled.
    pub fn export_resolved(
        &self,
        r: &Resolved,
        out_dir: &Path,
    ) -> Result<Model3dFiles, SolidError> {
        fs::create_dir_all(out_dir).map_err(|source| SolidError::Io {
            path: out_dir.to_path_buf(),
            source,
        })?;
        let commands = model_commands(r);
        let bodies = body_count(&commands);
        let script = out_dir.join(SCRIPT_FILE);
        let text = serde_json::to_string_pretty(&commands).unwrap_or_else(|_| "[]".to_string());
        fs::write(&script, text).map_err(|source| SolidError::Io {
            path: script.clone(),
            source,
        })?;

        let stl = out_dir.join(STL_FILE);
        let design = out_dir.join(DESIGN_FILE);
        let png = out_dir.join(IMAGE_FILE);

        let mut run = self.cli_command();
        run.arg("run")
            .arg(&script)
            .arg("--out")
            .arg(&stl)
            .arg("--save")
            .arg(&design)
            .arg("--quality")
            .arg("fine");
        let output = run.output().map_err(|source| SolidError::Spawn {
            path: self.cli.clone(),
            source,
        })?;
        if !output.status.success() {
            return Err(command_failed("run", &output));
        }

        let mut snap = self.cli_command();
        snap.arg("snapshot")
            .arg(&script)
            .arg("--out")
            .arg(&png)
            .arg("--width")
            .arg("1200")
            .arg("--height")
            .arg("800")
            .arg("--view")
            .arg("iso")
            .arg("--no-grid")
            .arg("--no-axes");
        let output = snap.output().map_err(|source| SolidError::Spawn {
            path: self.cli.clone(),
            source,
        })?;
        if !output.status.success() {
            return Err(command_failed("snapshot", &output));
        }

        let files = Model3dFiles {
            script,
            stl,
            design,
            png,
            bodies,
        };
        let expected = [&files.script, &files.stl, &files.design, &files.png];
        let missing: Vec<String> = expected
            .iter()
            .filter(|p| !p.exists())
            .map(|p| p.display().to_string())
            .collect();
        if !missing.is_empty() {
            return Err(SolidError::CommandFailed {
                step: "export".to_string(),
                status: "success".to_string(),
                stderr: format!("SolidCraft wrote no file for: {}", missing.join(", ")),
            });
        }
        Ok(files)
    }

    fn cli_command(&self) -> Command {
        plain_command(&self.cli)
    }
}

/// Discover SolidCraft and export the simplified model into `out_dir`.
pub fn export_model(r: &Resolved, out_dir: &Path) -> Result<Model3dFiles, SolidError> {
    SolidCraft::discover()?.export_resolved(r, out_dir)
}

/// The SolidCraft command list (JSON array of `{command, params}`) for a resolved
/// harness. Pure and deterministic so it can be inspected or tested without SolidCraft.
///
/// Only simplified bodies are generated:
/// - one box per connector, placed at its anchor and rotated by its exit direction,
/// - one cylinder per straight cable-route segment plus a sphere at each bend,
/// - one sphere per splice point.
///
/// Nothing here emits pins, cavities, terminals, individual wires or wire links.
pub fn model_commands(r: &Resolved) -> Vec<Value> {
    let mut geometry: Vec<Value> = Vec::new();
    let mut connector_bodies: Vec<String> = Vec::new();

    // ------------------------------------------------------------ connector bodies
    for conn in r.connectors.values() {
        let (Some(part), Some(at)) = (&conn.part, conn.at) else {
            continue;
        };
        let body = part.body_size();
        let width = body.width_mm.max(1.0);
        let depth = body.depth_mm.max(1.0);
        let height = (depth * 0.8).clamp(6.0, 24.0);
        let dir = conn.exit_dir.unwrap_or(Point::new(1.0, 0.0));
        let dir = if dir.length() < 1e-9 {
            Point::new(1.0, 0.0)
        } else {
            dir.normalized()
        };
        let angle = dir.angle_deg();
        // Match the 2D drawing convention: the anchor is the front face where the
        // cable exits, and the body extends backwards.
        let center = at.sub(dir.mul(depth / 2.0));
        let body_name = format!("CONN_{}", safe_id(&conn.id));
        geometry.push(json!({
            "command": "solid.box",
            "params": {
                "length": round3(depth),
                "width": round3(width),
                "height": round3(height),
                "center": [0.0, 0.0, 0.0],
                "body_name": body_name,
                "name": format!("Connector {} body", conn.id),
            }
        }));
        geometry.push(json!({
            "command": "solid.move",
            "params": {
                "bodies": [body_name],
                "axis": [0.0, 0.0, 1.0],
                "angle": round3(angle),
                "translate": [round3(center.x), round3(center.y), round3(height / 2.0)],
                "name": format!("Place connector {}", conn.id),
            }
        }));
        connector_bodies.push(body_name);
    }

    // ------------------------------------------------------------ cable tubes
    let mut cable_bodies: Vec<String> = Vec::new();
    for cable in r.cables.values() {
        let path = clean_polyline(&cable.path);
        if path.len() < 2 {
            continue;
        }
        let radius = round3((cable.draw_od_mm / 2.0).max(1.0));
        let mut own_bodies: Vec<String> = Vec::new();
        let mut segments = 0usize;
        for window in path.windows(2) {
            let delta = window[1].sub(window[0]);
            let length = delta.length();
            if length < 1e-6 {
                continue;
            }
            segments += 1;
            let unit = delta.mul(1.0 / length);
            let body_name = format!("CABLE_{}_seg{}", safe_id(&cable.id), segments);
            geometry.push(json!({
                "command": "solid.cylinder",
                "params": {
                    "radius": radius,
                    "height": round3(length),
                    "base": [round3(window[0].x), round3(window[0].y), radius],
                    "axis": [round9(unit.x), round9(unit.y), 0.0],
                    "body_name": body_name,
                    "name": format!("Cable {} straight {}", cable.id, segments),
                }
            }));
            own_bodies.push(body_name);
        }
        for (k, vertex) in path[1..path.len().saturating_sub(1)].iter().enumerate() {
            let body_name = format!("CABLE_{}_elbow{}", safe_id(&cable.id), k + 1);
            geometry.push(json!({
                "command": "solid.sphere",
                "params": {
                    "radius": radius,
                    "center": [round3(vertex.x), round3(vertex.y), radius],
                    "body_name": body_name,
                    "name": format!("Cable {} bend {}", cable.id, k + 1),
                }
            }));
            own_bodies.push(body_name);
        }
        cable_bodies.extend(own_bodies);
    }

    // ------------------------------------------------------------ splice markers
    let mut splice_bodies: Vec<String> = Vec::new();
    for splice in r.splices.values() {
        let Some(at) = splice.at else { continue };
        let max_cable_radius = splice
            .cables
            .iter()
            .filter_map(|cid| r.cables.get(cid))
            .map(|c| (c.draw_od_mm / 2.0).max(1.0))
            .fold(0.0_f64, f64::max);
        let radius = round3((max_cable_radius + 1.5).max(3.0));
        let body_name = format!("SPLICE_{}", safe_id(&splice.id));
        geometry.push(json!({
            "command": "solid.sphere",
            "params": {
                "radius": radius,
                "center": [round3(at.x), round3(at.y), radius],
                "body_name": body_name,
                "name": format!("Splice {} marker", splice.id),
            }
        }));
        splice_bodies.push(body_name);
    }

    // ------------------------------------------------------------ appearances
    let mut commands = geometry;
    if !connector_bodies.is_empty() {
        commands.push(appearance(connector_bodies, CONNECTOR_COLOR));
    }
    if !cable_bodies.is_empty() {
        commands.push(appearance(cable_bodies, CABLE_COLOR));
    }
    if !splice_bodies.is_empty() {
        commands.push(appearance(splice_bodies, SPLICE_COLOR));
    }
    commands
}

/// Pretty JSON script text for a resolved harness.
pub fn model_script_json(r: &Resolved) -> String {
    serde_json::to_string_pretty(&model_commands(r)).unwrap_or_else(|_| "[]".to_string())
}

/// Number of solid bodies the script creates (boxes, cylinders and spheres; moves
/// and appearance commands create nothing).
pub fn body_count(commands: &[Value]) -> usize {
    commands
        .iter()
        .filter(|c| {
            matches!(
                c.get("command").and_then(Value::as_str),
                Some("solid.box" | "solid.cylinder" | "solid.sphere")
            )
        })
        .count()
}

fn appearance(bodies: Vec<String>, color: &str) -> Value {
    json!({
        "command": "appearance.assign",
        "params": {
            "bodies": bodies,
            "color": color,
        }
    })
}

fn safe_id(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "item".to_string()
    } else {
        s
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn round9(v: f64) -> f64 {
    (v * 1e9).round() / 1e9
}

fn plain_command(path: &Path) -> Command {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn command_failed(step: &str, output: &std::process::Output) -> SolidError {
    let detail = if output.stderr.is_empty() {
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    } else {
        String::from_utf8_lossy(&output.stderr).trim().to_string()
    };
    SolidError::CommandFailed {
        step: step.to_string(),
        status: output.status.to_string(),
        stderr: detail,
    }
}

fn candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        out.push(local.join("Programs").join("SolidCraft").join(BIN_NAME));
        out.push(local.join("SolidCraft").join(BIN_NAME));
    }
    for base in [
        "C:\\Program Files\\SolidCraft",
        "D:\\Program Files\\SolidCraft",
    ] {
        out.push(PathBuf::from(base).join(BIN_NAME));
    }
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        out.push(
            PathBuf::from(home)
                .join(".local")
                .join("bin")
                .join(BIN_NAME),
        );
    }
    out.push(PathBuf::from(".tools").join("solidcraft").join(BIN_NAME));
    out
}
