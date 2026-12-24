use std::path::Path;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// The part library. One YAML document with one section per kind of part.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Library {
    #[serde(default)]
    pub connectors: IndexMap<String, ConnectorPart>,
    #[serde(default)]
    pub wires: IndexMap<String, WireType>,
    #[serde(default)]
    pub terminals: IndexMap<String, TerminalPart>,
    #[serde(default)]
    pub seals: IndexMap<String, SealPart>,
    #[serde(default)]
    pub coverings: IndexMap<String, Covering>,
    #[serde(default)]
    pub shields: IndexMap<String, Shield>,
    #[serde(default)]
    pub labels: IndexMap<String, LabelPart>,
    /// Purchased multi-core jacketed cables.
    #[serde(default)]
    pub cables: IndexMap<String, CablePart>,
}

/// Optional orderable-part sourcing data. Values are never verified by the
/// engine; confirm them with the distributor before ordering.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Sourcing {
    /// Manufacturer part number.
    #[serde(default)]
    pub mpn: Option<String>,
    /// Distributor name, e.g. Digi-Key, Mouser, LCSC.
    #[serde(default)]
    pub distributor: Option<String>,
    /// Product page URL.
    #[serde(default)]
    pub url: Option<String>,
    /// Unit price in the project currency (one BOM unit: piece, metre, ...).
    #[serde(default)]
    pub unit_cost: Option<f64>,
}

impl Library {
    pub fn from_yaml(text: &str) -> Result<Self, serde_yaml::Error> {
        serde_yaml::from_str(text)
    }

    pub fn load(path: &Path) -> Result<Self, LibraryError> {
        let text = std::fs::read_to_string(path).map_err(|source| LibraryError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_yaml(&text).map_err(|source| LibraryError::Parse {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Library compiled into the binary, used when a project has no library of its own.
    pub fn embedded() -> Self {
        Self::from_yaml(include_str!("../../../library/library.yaml"))
            .expect("embedded library must parse")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("cannot read library {path}: {source}")]
    Read {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("cannot parse library {path}: {source}")]
    Parse {
        path: std::path::PathBuf,
        source: serde_yaml::Error,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Gender {
    Receptacle,
    Plug,
    Header,
    Female,
    Male,
}

impl Gender {
    pub fn as_str(self) -> &'static str {
        match self {
            Gender::Receptacle => "receptacle",
            Gender::Plug => "plug",
            Gender::Header => "header",
            Gender::Female => "female",
            Gender::Male => "male",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ConnectorPart {
    pub name: String,
    #[serde(default)]
    pub series: Option<String>,
    pub gender: Gender,
    pub cavities: usize,
    #[serde(default = "one")]
    pub rows: usize,
    /// Optional explicit cavity names. Defaults to "1".."N".
    #[serde(default)]
    pub cavity_labels: Option<Vec<String>>,
    #[serde(default)]
    pub terminal: Option<String>,
    #[serde(default)]
    pub seal: Option<String>,
    #[serde(default)]
    pub wire_range: Option<WireRange>,
    #[serde(default)]
    pub current_rating_a: Option<f64>,
    /// Part ids this part mates with.
    #[serde(default)]
    pub mating: Vec<String>,
    /// Optional body outline override for the 2D drawing.
    #[serde(default)]
    pub body: Option<BodySize>,
    #[serde(default = "default_pitch")]
    pub cavity_pitch_mm: f64,
    #[serde(default)]
    pub row_pitch_mm: Option<f64>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub sourcing: Option<Sourcing>,
}

fn one() -> usize {
    1
}

fn default_pitch() -> f64 {
    3.0
}

impl ConnectorPart {
    pub fn cavity_labels(&self) -> Vec<String> {
        match &self.cavity_labels {
            Some(labels) => labels.clone(),
            None => (1..=self.cavities).map(|i| i.to_string()).collect(),
        }
    }

    pub fn columns(&self) -> usize {
        let rows = self.rows.max(1);
        self.cavities.div_ceil(rows)
    }

    pub fn row_pitch(&self) -> f64 {
        self.row_pitch_mm.unwrap_or(self.cavity_pitch_mm)
    }

    pub fn body_size(&self) -> BodySize {
        self.body.unwrap_or_else(|| {
            let columns = self.columns().max(1) as f64;
            let rows = self.rows.max(1) as f64;
            BodySize {
                width_mm: (columns - 1.0) * self.cavity_pitch_mm + 6.0,
                depth_mm: ((rows - 1.0) * self.row_pitch() + 6.0).max(10.0),
            }
        })
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub struct BodySize {
    pub width_mm: f64,
    pub depth_mm: f64,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub struct WireRange {
    /// Smallest AWG number accepted (largest conductor), e.g. 16 for 16-20 AWG.
    pub awg_min: u32,
    /// Largest AWG number accepted (smallest conductor), e.g. 20 for 16-20 AWG.
    pub awg_max: u32,
}

impl WireRange {
    pub fn contains(&self, awg: u32) -> bool {
        awg >= self.awg_min && awg <= self.awg_max
    }

    pub fn label(&self) -> String {
        format!("{}-{} AWG", self.awg_min, self.awg_max)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WireType {
    pub name: String,
    pub awg: u32,
    pub conductor_mm2: f64,
    pub od_mm: f64,
    #[serde(default)]
    pub insulation: Option<String>,
    #[serde(default)]
    pub temp_c: Option<u32>,
    /// Conservative continuous current in a bundle, per conductor.
    pub current_a: f64,
    #[serde(default)]
    pub colors: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub sourcing: Option<Sourcing>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TerminalPart {
    pub name: String,
    #[serde(default)]
    pub wire_range: Option<WireRange>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub sourcing: Option<Sourcing>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SealPart {
    pub name: String,
    #[serde(default)]
    pub wire_range: Option<WireRange>,
    /// Inclusive insulation OD range the seal accepts, in mm.
    #[serde(default)]
    pub od_range_mm: Option<[f64; 2]>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub sourcing: Option<Sourcing>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CoveringKind {
    Sleeve,
    Tape,
    Tube,
    Conduit,
}

impl CoveringKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CoveringKind::Sleeve => "sleeve",
            CoveringKind::Tape => "tape",
            CoveringKind::Tube => "tube",
            CoveringKind::Conduit => "conduit",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Covering {
    pub name: String,
    pub kind: CoveringKind,
    pub od_mm: f64,
    /// Inner diameter; the bundle must fit inside it when given.
    #[serde(default)]
    pub id_mm: Option<f64>,
    #[serde(default)]
    pub min_bend_radius_mm: Option<f64>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub sourcing: Option<Sourcing>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShieldKind {
    Braid,
    Foil,
    Spiral,
    FoilBraid,
}

impl ShieldKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ShieldKind::Braid => "braid",
            ShieldKind::Foil => "foil",
            ShieldKind::Spiral => "spiral",
            ShieldKind::FoilBraid => "foil/braid",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Shield {
    pub name: String,
    pub kind: ShieldKind,
    /// Nominal optical coverage, percent (e.g. 85 for an 85% braid).
    #[serde(default)]
    pub coverage_percent: Option<f64>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub sourcing: Option<Sourcing>,
}

/// A purchased multi-core jacketed cable. Wires in a `Cable` that names this
/// part assign to cores with `core: N` and may omit their individual `wire:`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CablePart {
    pub name: String,
    /// Number of insulated conductors in the cable.
    pub conductors: usize,
    /// Conductor size in AWG (all cores share the same gauge).
    pub awg: u32,
    /// Insulated conductor (core) outer diameter in mm.
    pub conductor_od_mm: f64,
    /// Overall jacket outer diameter in mm.
    pub jacket_od_mm: f64,
    /// Core colours in core order (1-based `core:` maps to index `core - 1`).
    #[serde(default)]
    pub colors: Vec<String>,
    /// Built-in shield description, e.g. `braid`, `foil`, `foil/braid`.
    #[serde(default)]
    pub shield: Option<String>,
    /// Manufacturer minimum bend radius for this cable part, in mm.
    #[serde(default)]
    pub min_bend_radius_mm: Option<f64>,
    /// Conservative continuous current per conductor, when known.
    #[serde(default)]
    pub current_a: Option<f64>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub sourcing: Option<Sourcing>,
}

/// A wire/cable identification label part (sleeve, wrap or flag label).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LabelPart {
    pub name: String,
    /// Label form, e.g. `wrap`, `flag`, `sleeve`.
    #[serde(default)]
    pub kind: Option<String>,
    /// Printable size or range, e.g. `12 x 4 mm` or `1.5-3.0 mm`.
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub sourcing: Option<Sourcing>,
}
