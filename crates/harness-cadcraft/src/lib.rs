//! CADCraft backend: turns a drawing [`Sheet`] into DXF, PDF and PNG through
//! the `cadcraft-cli` executable, pinned to the tested CADCraft version.
//!
//! The harness writes a standard DXF R12 file from the sheet IR and lets
//! CADCraft validate/open it, save it as CADCraft's own DXF and plot PDF/PNG.

pub mod dxf;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use harness_core::drawing::Sheet;

/// The CADCraft CLI release this adapter is written and tested against.
pub const PINNED_VERSION: &str = "0.22.1";

#[cfg(windows)]
const BIN_NAME: &str = "cadcraft-cli.exe";
#[cfg(not(windows))]
const BIN_NAME: &str = "cadcraft-cli";

#[derive(Debug, thiserror::Error)]
pub enum CadError {
    #[error(
        "CADCraft CLI ({BIN_NAME}) not found; install CADCraft {PINNED_VERSION} or set CADCRAFT_CLI to the cadcraft-cli executable"
    )]
    NotFound,
    #[error("cannot run CADCraft at {path}: {source}")]
    Spawn {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not read the CADCraft version from {path}: {output}")]
    BadVersion { path: PathBuf, output: String },
    #[error(
        "CADCraft at {path} is version {found}, but this harness is pinned to {expected}; install {expected} or point CADCRAFT_CLI at it (set HARNESS_CADCRAFT_ANY_VERSION=1 to bypass)"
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
    #[error("CADCraft exited with {status} for sheet {stem}: {stderr}")]
    CommandFailed {
        stem: String,
        status: String,
        stderr: String,
    },
    #[error("unknown export format '{0}' (supported: dxf, pdf, png)")]
    UnknownFormat(String),
}

#[derive(Debug, Clone)]
pub struct CadCraft {
    cli: PathBuf,
    version: String,
}

impl CadCraft {
    /// Find `cadcraft-cli`: `CADCRAFT_CLI`, then `PATH`, then common install folders.
    pub fn discover() -> Result<Self, CadError> {
        if let Some(path) = env::var_os("CADCRAFT_CLI") {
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
        Err(CadError::NotFound)
    }

    /// Use a specific executable and check its version.
    pub fn from_path(path: PathBuf) -> Result<Self, CadError> {
        if !path.is_file() {
            return Err(CadError::NotFound);
        }
        let output = plain_command(&path)
            .arg("--version")
            .output()
            .map_err(|source| CadError::Spawn {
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
            return Err(CadError::BadVersion { path, output: text });
        }
        let bypass = env::var_os("HARNESS_CADCRAFT_ANY_VERSION").is_some();
        if !bypass && version != PINNED_VERSION {
            return Err(CadError::Version {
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

    /// Export DXF, PDF and PNG for one sheet into `out_dir`, using the sheet name as stem.
    pub fn export_sheet(&self, sheet: &Sheet, out_dir: &Path) -> Result<Vec<PathBuf>, CadError> {
        self.export(sheet, out_dir, &sheet.name, &["dxf", "pdf", "png"])
    }

    /// Export one sheet with an explicit file stem. Returns the file for `format`.
    /// For `pdf`/`png` no DXF is written unless `dxf` itself is requested through [`Self::export_sheet`].
    pub fn export_sheet_as(
        &self,
        sheet: &Sheet,
        out_dir: &Path,
        stem: &str,
        format: &str,
    ) -> Result<PathBuf, CadError> {
        let format = format.trim_start_matches('.').to_lowercase();
        let formats: Vec<&str> = if format == "dxf" {
            vec!["dxf"]
        } else {
            vec![format.as_str()]
        };
        let paths = self.export(sheet, out_dir, stem, &formats)?;
        paths
            .into_iter()
            .next()
            .ok_or(CadError::UnknownFormat(format))
    }

    fn export(
        &self,
        sheet: &Sheet,
        out_dir: &Path,
        stem: &str,
        formats: &[&str],
    ) -> Result<Vec<PathBuf>, CadError> {
        if let Some(bad) = formats
            .iter()
            .find(|f| !matches!(**f, "dxf" | "pdf" | "png"))
        {
            return Err(CadError::UnknownFormat((*bad).to_string()));
        }
        fs::create_dir_all(out_dir).map_err(|source| CadError::Io {
            path: out_dir.to_path_buf(),
            source,
        })?;

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let input = env::temp_dir().join(format!(
            "harness-{}-{}-{}.dxf",
            std::process::id(),
            nanos,
            safe_stem(stem)
        ));
        fs::write(&input, dxf::sheet_to_dxf(sheet)).map_err(|source| CadError::Io {
            path: input.clone(),
            source,
        })?;

        let dxf_out = out_dir.join(format!("{stem}.dxf"));
        let save_dxf = formats.contains(&"dxf");
        let export_paths: Vec<PathBuf> = ["pdf", "png"]
            .iter()
            .filter(|f| formats.contains(f))
            .map(|f| out_dir.join(format!("{stem}.{f}")))
            .collect();

        let mut exported: Vec<PathBuf> = Vec::new();
        if save_dxf {
            exported.push(dxf_out.clone());
        }
        exported.extend(export_paths.iter().cloned());
        if exported.is_empty() {
            return Err(CadError::UnknownFormat(String::new()));
        }

        match paper_for(sheet.width, sheet.height) {
            // Standard A/ANSI sheet: PLOT the exact 1:1 model-space limits onto the
            // matching paper so PNG/PDF come out with a white sheet, plot lineweights
            // and no rescaling. One CADCraft run saves the DXF and plots both formats.
            Some(paper) => {
                let mut cmd = self.cli_command();
                cmd.arg("run").arg(&input);
                for path in &export_paths {
                    let is_png = path.extension().and_then(|e| e.to_str()) == Some("png");
                    let spec = serde_json::json!({
                        "path": path.display().to_string(),
                        "device": if is_png { "CADCraft PNG" } else { "CADCraft PDF" },
                        "paper": paper,
                        "landscape": true,
                        "plotArea": "limits",
                        "scale": 1,
                        "center": true,
                        "lineweights": true
                    });
                    cmd.arg("--cmd").arg(format!("plot {spec}"));
                }
                if save_dxf {
                    cmd.arg("--save").arg(&dxf_out);
                }
                let output = cmd.output().map_err(|source| CadError::Spawn {
                    path: self.cli.clone(),
                    source,
                })?;
                if !output.status.success() {
                    let _ = fs::remove_file(&input);
                    return Err(command_failed(stem, &output));
                }
            }
            // Non-standard oversized sheet: fall back to CADCraft's model-space export
            // (one format per run; each export flag is accepted once).
            None => {
                let mut steps: Vec<(bool, Option<&PathBuf>)> = Vec::new();
                let mut exports = export_paths.iter();
                if save_dxf {
                    steps.push((true, exports.next()));
                }
                for path in exports {
                    steps.push((false, Some(path)));
                }
                for (save, export) in steps {
                    let mut cmd = self.cli_command();
                    cmd.arg("run").arg(&input);
                    if save {
                        cmd.arg("--save").arg(&dxf_out);
                    }
                    if let Some(path) = export {
                        cmd.arg("--export").arg(path);
                    }
                    let output = cmd.output().map_err(|source| CadError::Spawn {
                        path: self.cli.clone(),
                        source,
                    })?;
                    if !output.status.success() {
                        let _ = fs::remove_file(&input);
                        return Err(command_failed(stem, &output));
                    }
                }
            }
        }
        let _ = fs::remove_file(&input);
        let missing: Vec<String> = exported
            .iter()
            .filter(|p| !p.exists())
            .map(|p| p.display().to_string())
            .collect();
        if !missing.is_empty() {
            return Err(CadError::CommandFailed {
                stem: stem.to_string(),
                status: "success".to_string(),
                stderr: format!("CADCraft wrote no file for: {}", missing.join(", ")),
            });
        }
        Ok(exported)
    }

    fn cli_command(&self) -> Command {
        plain_command(&self.cli)
    }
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

fn command_failed(stem: &str, output: &std::process::Output) -> CadError {
    let detail = if output.stderr.is_empty() {
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    } else {
        String::from_utf8_lossy(&output.stderr).trim().to_string()
    };
    CadError::CommandFailed {
        stem: stem.to_string(),
        status: output.status.to_string(),
        stderr: detail,
    }
}

/// Paper name for a standard landscape sheet size, in mm.
fn paper_for(width: f64, height: f64) -> Option<&'static str> {
    const PAPERS: &[(&str, f64, f64)] = &[
        ("A4", 297.0, 210.0),
        ("A3", 420.0, 297.0),
        ("A2", 594.0, 420.0),
        ("A1", 841.0, 594.0),
        ("A0", 1189.0, 841.0),
        ("Letter", 279.4, 215.9),
        ("ANSI B", 431.8, 279.4),
    ];
    PAPERS
        .iter()
        .find(|(_, w, h)| (width - w).abs() < 0.5 && (height - h).abs() < 0.5)
        .map(|(name, _, _)| *name)
}

fn candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        out.push(local.join("Programs").join("CADCraft").join(BIN_NAME));
        out.push(local.join("CADCraft").join(BIN_NAME));
    }
    for base in ["C:\\Program Files\\CADCraft", "D:\\Program Files\\CADCraft"] {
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
    out.push(PathBuf::from(".tools").join("cadcraft").join(BIN_NAME));
    out
}

fn safe_stem(stem: &str) -> String {
    let s: String = stem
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
        "sheet".to_string()
    } else {
        s
    }
}
