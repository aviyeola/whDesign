use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

fn default_units() -> String {
    "mm".to_string()
}

fn default_end_allowance() -> f64 {
    25.0
}

fn default_tolerance() -> f64 {
    5.0
}

fn default_bend_factor() -> f64 {
    5.0
}

fn default_fill_factor() -> f64 {
    0.6
}

fn default_round_up() -> f64 {
    1.0
}

fn default_twist_lay_factor() -> f64 {
    8.0
}

/// A wire harness project. This is the YAML document the agent edits.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Project {
    pub project: String,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default = "default_units")]
    pub units: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Optional path to a library YAML, relative to the project file.
    #[serde(default)]
    pub library: Option<String>,
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(default)]
    pub nets: IndexMap<String, Net>,
    #[serde(default)]
    pub connectors: IndexMap<String, ConnectorInstance>,
    /// Wire splice / branch points. Cable endpoints may name a splice id
    /// instead of a connector, and wires terminate at either a connector cavity
    /// (`J1.3`) or a splice id (`S1`).
    #[serde(default)]
    pub splices: IndexMap<String, Splice>,
    #[serde(default)]
    pub cables: IndexMap<String, Cable>,
    #[serde(default)]
    pub wires: IndexMap<String, Wire>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Defaults {
    #[serde(default = "default_end_allowance")]
    pub end_allowance_mm: f64,
    #[serde(default = "default_tolerance")]
    pub tolerance_mm: f64,
    #[serde(default = "default_bend_factor")]
    pub bend_radius_factor: f64,
    #[serde(default = "default_fill_factor")]
    pub fill_factor: f64,
    #[serde(default = "default_round_up")]
    pub round_up_mm: f64,
    /// Default twist lay = twist_lay_factor × twist group OD.
    #[serde(default = "default_twist_lay_factor")]
    pub twist_lay_factor: f64,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            end_allowance_mm: default_end_allowance(),
            tolerance_mm: default_tolerance(),
            bend_radius_factor: default_bend_factor(),
            fill_factor: default_fill_factor(),
            round_up_mm: default_round_up(),
            twist_lay_factor: default_twist_lay_factor(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Net {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub current_a: Option<f64>,
    #[serde(default)]
    pub voltage_v: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ConnectorInstance {
    pub part: String,
    #[serde(default)]
    pub label: Option<String>,
    /// Reference designator of the mating connector in this project, if any.
    #[serde(default)]
    pub mate: Option<String>,
    /// Nailboard position in mm. Derived from cable routes when omitted.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// Direction (degrees) the cable leaves this connector. Derived when omitted.
    #[serde(default)]
    pub angle_deg: Option<f64>,
    #[serde(default)]
    pub end_allowance_mm: Option<f64>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// A physical splice point joining branch cables. Wires that end at the same
/// splice and the same net are electrically joined there.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Splice {
    /// Nailboard position in mm. Derived from attached cable route ends when omitted.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Cable {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub covering: Option<String>,
    /// 2D centreline on the nailboard, from `from` to `to`.
    #[serde(default)]
    pub route: Vec<[f64; 2]>,
    /// Used when no route is given; also checked against the route when both are present.
    #[serde(default)]
    pub length_mm: Option<f64>,
    #[serde(default)]
    pub end_allowance_mm: Option<f64>,
    /// Shield part id from library.shields.
    #[serde(default)]
    pub shield: Option<String>,
    /// Multi-core jacketed cable part id from library.cables (E018).
    #[serde(default)]
    pub part: Option<String>,
    /// Wire id of the drain wire that terminates the shield.
    #[serde(default)]
    pub drain: Option<String>,
    /// Twisted groups within this cable: group name -> wire ids or {wires, lay_mm}.
    #[serde(default)]
    pub twists: IndexMap<String, Twist>,
    #[serde(default)]
    pub label: Option<String>,
    /// Label part id from library.labels (E017 when unknown).
    #[serde(default)]
    pub label_part: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// A twisted group, written either as a bare list of wire ids or with an explicit lay.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Twist {
    Wires(Vec<String>),
    Def(TwistDef),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TwistDef {
    pub wires: Vec<String>,
    #[serde(default)]
    pub lay_mm: Option<f64>,
}

impl Twist {
    pub fn wires(&self) -> &[String] {
        match self {
            Twist::Wires(wires) => wires,
            Twist::Def(def) => &def.wires,
        }
    }

    pub fn lay_mm(&self) -> Option<f64> {
        match self {
            Twist::Wires(_) => None,
            Twist::Def(def) => def.lay_mm,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Wire {
    #[serde(default)]
    pub net: Option<String>,
    /// Endpoint in `CONNECTOR.CAVITY` form, e.g. `J1.3` or `J1.A1`.
    pub from: String,
    pub to: String,
    /// Wire type id from the library, e.g. `pvc-awg22`. May be omitted for
    /// wires in a cable with a multi-core `part`, which supplies the core type.
    #[serde(default)]
    pub wire: String,
    /// 1-based core number when this wire is a conductor of a multi-core cable part.
    #[serde(default)]
    pub core: Option<usize>,
    #[serde(default)]
    pub color: Option<String>,
    /// Cable id; derived from the endpoints when omitted.
    #[serde(default)]
    pub cable: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    /// Label part id from library.labels (E017 when unknown).
    #[serde(default)]
    pub label_part: Option<String>,
    /// Overrides the net's current for this wire.
    #[serde(default)]
    pub current_a: Option<f64>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl std::fmt::Display for Severity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Severity::Error => write!(f, "error"),
            Severity::Warning => write!(f, "warning"),
            Severity::Info => write!(f, "info"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn error(code: &str, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            code: code.to_string(),
            message: message.into(),
            entity: None,
            hint: None,
        }
    }

    pub fn warning(code: &str, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            code: code.to_string(),
            message: message.into(),
            entity: None,
            hint: None,
        }
    }

    pub fn info(code: &str, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Info,
            code: code.to_string(),
            message: message.into(),
            entity: None,
            hint: None,
        }
    }

    pub fn at(mut self, entity: impl Into<String>) -> Self {
        self.entity = Some(entity.into());
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}
