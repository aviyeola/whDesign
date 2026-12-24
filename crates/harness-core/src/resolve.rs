use std::collections::BTreeSet;

use indexmap::IndexMap;

use crate::geometry::{
    clean_polyline, max_fillet_radius, polyline_length, round_up, turn_angle_deg, Point,
};
use crate::library::{
    CablePart, ConnectorPart, Covering, Library, SealPart, Shield, TerminalPart, WireType,
};
use crate::model::{Cable, ConnectorInstance, Diagnostic, Project, Splice, Wire};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub connector: String,
    pub cavity: String,
}

impl Endpoint {
    /// Parse `J1.3` into connector `J1`, cavity `3`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let (connector, cavity) = raw
            .rsplit_once('.')
            .ok_or_else(|| format!("endpoint '{raw}' must be CONNECTOR.CAVITY, e.g. J1.3"))?;
        if connector.is_empty() || cavity.is_empty() {
            return Err(format!(
                "endpoint '{raw}' must be CONNECTOR.CAVITY, e.g. J1.3"
            ));
        }
        Ok(Self {
            connector: connector.to_string(),
            cavity: cavity.to_string(),
        })
    }

    pub fn key(&self) -> String {
        format!("{}.{}", self.connector, self.cavity)
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedConnector {
    pub id: String,
    pub instance: ConnectorInstance,
    pub part: Option<ConnectorPart>,
    pub at: Option<Point>,
    /// Unit vector pointing from the connector into its cable.
    pub exit_dir: Option<Point>,
    /// Effective end allowance for wires at this connector.
    pub end_allowance_mm: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteSource {
    Explicit,
    BetweenAnchors,
    FromLength,
}

#[derive(Debug, Clone)]
pub struct ResolvedEndpoint {
    pub raw: String,
    pub connector: String,
    pub cavity: String,
    /// 1-based cavity index when the connector part is known.
    pub cavity_index: Option<usize>,
    /// True when this endpoint is a splice id rather than a connector cavity.
    pub is_splice: bool,
}

impl ResolvedEndpoint {
    pub fn key(&self) -> String {
        if self.is_splice {
            self.connector.clone()
        } else {
            format!("{}.{}", self.connector, self.cavity)
        }
    }
}

/// A resolved splice / branch point on the nailboard.
#[derive(Debug, Clone)]
pub struct ResolvedSplice {
    pub id: String,
    pub instance: Splice,
    pub at: Option<Point>,
    pub exit_dir: Option<Point>,
    /// Cables whose `from` or `to` names this splice, in declaration order.
    pub cables: Vec<String>,
    /// Wires with an endpoint at this splice, in declaration order.
    pub wires: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedTwist {
    pub name: String,
    pub wires: Vec<String>,
    /// Lay length in mm (one full turn of the helix).
    pub lay_mm: f64,
    /// Developed-length factor sqrt(1 + (π·orbit diameter / lay)²).
    pub factor: f64,
    /// Equivalent OD of the twisted group.
    pub group_od_mm: f64,
    /// Helix orbit diameter of the wire centres.
    pub orbit_diameter_mm: f64,
}

#[derive(Debug, Clone)]
pub struct ResolvedCable {
    pub id: String,
    pub instance: Cable,
    pub path: Vec<Point>,
    pub route_source: Option<RouteSource>,
    pub route_length_mm: f64,
    /// Bundle cut length = route + both end allowances, rounded up.
    pub cut_length_mm: f64,
    pub covering: Option<Covering>,
    pub shield: Option<Shield>,
    /// Purchased multi-core jacketed cable part, when the cable names `part:`.
    pub part: Option<CablePart>,
    pub wires: Vec<String>,
    pub twists: Vec<ResolvedTwist>,
    /// Bundle diameter from wire ODs and fill factor.
    pub bundle_od_mm: f64,
    /// Outer diameter drawn for the bundle (covering OD, else bundle OD).
    pub draw_od_mm: f64,
    pub required_bend_radius_mm: f64,
    pub end_allowance_from_mm: f64,
    pub end_allowance_to_mm: f64,
}

#[derive(Debug, Clone)]
pub struct ResolvedWire {
    pub id: String,
    pub instance: Wire,
    pub from: Option<ResolvedEndpoint>,
    pub to: Option<ResolvedEndpoint>,
    pub wire_type: Option<WireType>,
    pub wire_type_id: String,
    pub color: String,
    pub cable: Option<String>,
    /// 1-based core number when the wire is a conductor of a multi-core cable part.
    pub core: Option<usize>,
    /// True when the wire belongs to a cable with a multi-core `part`.
    pub multicore: bool,
    pub reversed: bool,
    pub route_length_mm: f64,
    /// Route length along the (possibly twisted) wire path.
    pub developed_length_mm: f64,
    pub allowance_from_mm: f64,
    pub allowance_to_mm: f64,
    pub cut_length_mm: f64,
    pub tolerance_mm: f64,
    pub label: String,
    pub current_a: Option<f64>,
    /// Twist group name when the wire is in a twisted group.
    pub twist: Option<String>,
    /// Developed-length factor from twisting (1.0 when not twisted).
    pub twist_factor: f64,
    /// Special role, e.g. "drain".
    pub role: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Resolved {
    pub project: Project,
    pub library: Library,
    pub connectors: IndexMap<String, ResolvedConnector>,
    pub splices: IndexMap<String, ResolvedSplice>,
    pub cables: IndexMap<String, ResolvedCable>,
    pub wires: IndexMap<String, ResolvedWire>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Resolved {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == crate::model::Severity::Error)
    }

    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == crate::model::Severity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == crate::model::Severity::Warning)
            .count()
    }

    pub fn terminal_for(&self, ep: &ResolvedEndpoint) -> Option<&TerminalPart> {
        let part = self.connectors.get(&ep.connector)?.part.as_ref()?;
        let terminal_id = part.terminal.as_ref()?;
        self.library.terminals.get(terminal_id)
    }

    pub fn seal_for(&self, ep: &ResolvedEndpoint) -> Option<&SealPart> {
        let part = self.connectors.get(&ep.connector)?.part.as_ref()?;
        let seal_id = part.seal.as_ref()?;
        self.library.seals.get(seal_id)
    }

    pub fn terminal_id_for(&self, ep: &ResolvedEndpoint) -> Option<&str> {
        self.connectors
            .get(&ep.connector)?
            .part
            .as_ref()?
            .terminal
            .as_deref()
    }

    pub fn seal_id_for(&self, ep: &ResolvedEndpoint) -> Option<&str> {
        self.connectors
            .get(&ep.connector)?
            .part
            .as_ref()?
            .seal
            .as_deref()
    }
}

pub fn resolve(project: Project, library: Library) -> Resolved {
    let mut diagnostics: Vec<Diagnostic> = Vec::new();

    // ------------------------------------------------------------ connectors
    let mut connectors: IndexMap<String, ResolvedConnector> = IndexMap::new();
    for (id, inst) in &project.connectors {
        let part = library.connectors.get(&inst.part).cloned();
        if part.is_none() {
            diagnostics.push(
                Diagnostic::error(
                    "E010",
                    format!("connector {id} uses unknown part '{}'", inst.part),
                )
                .at(id)
                .hint("Add the part to the library or use `harness parts` to list connector ids."),
            );
        }
        if let Some(p) = &part {
            let labels = p.cavity_labels();
            if labels.len() != p.cavities {
                diagnostics.push(
                    Diagnostic::error(
                        "E013",
                        format!(
                            "part '{}' has {} cavity labels for {} cavities",
                            inst.part,
                            labels.len(),
                            p.cavities
                        ),
                    )
                    .at(id),
                );
            }
            if p.rows == 0 {
                diagnostics.push(
                    Diagnostic::error("E013", format!("part '{}' has rows: 0", inst.part)).at(id),
                );
            }
        }
        let end_allowance_mm = inst
            .end_allowance_mm
            .unwrap_or(project.defaults.end_allowance_mm);
        connectors.insert(
            id.clone(),
            ResolvedConnector {
                id: id.clone(),
                instance: inst.clone(),
                part,
                at: inst.at.map(Point::from_pair),
                exit_dir: inst.angle_deg.map(Point::from_angle_deg),
                end_allowance_mm,
            },
        );
    }

    // ------------------------------------------------------------ splices
    let mut splices: IndexMap<String, ResolvedSplice> = IndexMap::new();
    for (id, inst) in &project.splices {
        if connectors.contains_key(id) {
            diagnostics.push(
                Diagnostic::error(
                    "E073",
                    format!("splice id '{id}' conflicts with a connector id; splice and connector ids share one namespace"),
                )
                .at(id)
                .hint("Rename the splice (e.g. `S1`) or the connector."),
            );
        }
        splices.insert(
            id.clone(),
            ResolvedSplice {
                id: id.clone(),
                instance: inst.clone(),
                at: inst.at.map(Point::from_pair),
                exit_dir: None,
                cables: Vec::new(),
                wires: Vec::new(),
            },
        );
    }

    // ------------------------------------------------------------ cables
    let mut cables: IndexMap<String, ResolvedCable> = IndexMap::new();
    let mut auto_row = 0usize;
    for (id, cable) in &project.cables {
        let mut known = true;
        if cable.from == cable.to {
            diagnostics.push(
                Diagnostic::error(
                    "E073",
                    format!("cable {id} connects '{}' to itself", cable.from),
                )
                .at(id)
                .hint("A cable must join two different connectors or splices."),
            );
        }
        for (role, cid) in [("from", &cable.from), ("to", &cable.to)] {
            if !connectors.contains_key(cid) && !splices.contains_key(cid) {
                known = false;
                diagnostics.push(
                    Diagnostic::error(
                        "E042",
                        format!("cable {id} {role} refers to unknown connector or splice '{cid}'"),
                    )
                    .at(id),
                );
            }
        }
        if !known {
            cables.insert(
                id.clone(),
                ResolvedCable {
                    id: id.clone(),
                    instance: cable.clone(),
                    path: Vec::new(),
                    route_source: None,
                    route_length_mm: 0.0,
                    cut_length_mm: 0.0,
                    covering: cable
                        .covering
                        .as_ref()
                        .and_then(|c| library.coverings.get(c).cloned()),
                    shield: None,
                    part: None,
                    wires: Vec::new(),
                    twists: Vec::new(),
                    bundle_od_mm: 0.0,
                    draw_od_mm: 0.0,
                    required_bend_radius_mm: 0.0,
                    end_allowance_from_mm: 0.0,
                    end_allowance_to_mm: 0.0,
                },
            );
            continue;
        }
        // Record the cable on any splice endpoint.
        if let Some(s) = splices.get_mut(&cable.from) {
            if !s.cables.contains(id) {
                s.cables.push(id.clone());
            }
        }
        if let Some(s) = splices.get_mut(&cable.to) {
            if !s.cables.contains(id) {
                s.cables.push(id.clone());
            }
        }

        let from_anchor = connectors
            .get(&cable.from)
            .and_then(|c| c.at)
            .or_else(|| splices.get(&cable.from).and_then(|s| s.at));
        let to_anchor = connectors
            .get(&cable.to)
            .and_then(|c| c.at)
            .or_else(|| splices.get(&cable.to).and_then(|s| s.at));
        let from_allowance_override = connectors
            .get(&cable.from)
            .and_then(|c| c.instance.end_allowance_mm);
        let to_allowance_override = connectors
            .get(&cable.to)
            .and_then(|c| c.instance.end_allowance_mm);

        let mut path: Vec<Point> = Vec::new();
        let mut source: Option<RouteSource> = None;
        if !cable.route.is_empty() {
            let cleaned = clean_polyline(
                &cable
                    .route
                    .iter()
                    .map(|p| Point::from_pair(*p))
                    .collect::<Vec<_>>(),
            );
            if cleaned.len() >= 2 {
                path = cleaned;
                source = Some(RouteSource::Explicit);
            } else {
                diagnostics.push(
                    Diagnostic::error(
                        "E043",
                        format!("cable {id} route needs at least two distinct points"),
                    )
                    .at(id)
                    .hint("Give `route: [[x0,y0],[x1,y1],...]` or `length_mm` instead."),
                );
            }
        } else if let (Some(a), Some(b)) = (from_anchor, to_anchor) {
            if a.distance(b) > 1e-9 {
                path = vec![a, b];
                source = Some(RouteSource::BetweenAnchors);
            }
        } else if let Some(len) = cable.length_mm {
            if len > 0.0 {
                let y = -(auto_row as f64) * 80.0;
                auto_row += 1;
                path = vec![Point::new(0.0, y), Point::new(len, y)];
                source = Some(RouteSource::FromLength);
            }
        }
        if source.is_none() {
            diagnostics.push(
                Diagnostic::error(
                    "E043",
                    format!(
                        "cable {id} has no usable geometry: give `route`, `length_mm`, or `at` on both connectors"
                    ),
                )
                .at(id),
            );
        }
        let route_length_mm = polyline_length(&path);
        if route_length_mm <= 0.0 && source.is_some() {
            diagnostics
                .push(Diagnostic::error("E043", format!("cable {id} has zero length")).at(id));
        }
        if let Some(spec) = cable.length_mm {
            if spec > 0.0
                && source != Some(RouteSource::FromLength)
                && (spec - route_length_mm).abs() > 0.5
            {
                diagnostics.push(
                    Diagnostic::error(
                        "E071",
                        format!(
                            "cable {id}: declared length_mm {spec:.1} does not match its route ({route_length_mm:.1} mm)"
                        ),
                    )
                    .at(id)
                    .hint("Remove length_mm or update the route; length_mm is only an auto-route fallback."),
                );
            }
        }

        let covering = match &cable.covering {
            Some(cid) => {
                let c = library.coverings.get(cid).cloned();
                if c.is_none() {
                    diagnostics.push(
                        Diagnostic::error(
                            "E012",
                            format!("cable {id} uses unknown covering '{cid}'"),
                        )
                        .at(id)
                        .hint("Use `harness parts coverings` to list covering ids."),
                    );
                }
                c
            }
            None => None,
        };

        let shield = match &cable.shield {
            Some(sid) => {
                let s = library.shields.get(sid).cloned();
                if s.is_none() {
                    diagnostics.push(
                        Diagnostic::error(
                            "E016",
                            format!("cable {id} uses unknown shield '{sid}'"),
                        )
                        .at(id)
                        .hint("Use `harness parts shields` to list shield ids."),
                    );
                }
                s
            }
            None => None,
        };

        let part = match &cable.part {
            Some(pid) => match library.cables.get(pid).cloned() {
                Some(p) => {
                    if p.conductors == 0
                        || p.conductor_od_mm <= 0.0
                        || p.jacket_od_mm <= 0.0
                        || p.jacket_od_mm < p.conductor_od_mm
                    {
                        diagnostics.push(
                            Diagnostic::error(
                                "E018",
                                format!(
                                    "cable {id} uses malformed cable part '{pid}': conductors, conductor_od_mm and jacket_od_mm must be positive (jacket >= core OD)"
                                ),
                            )
                            .at(id),
                        );
                        None
                    } else if !p.colors.is_empty() && p.colors.len() != p.conductors {
                        diagnostics.push(
                            Diagnostic::error(
                                "E018",
                                format!(
                                    "cable {id} part '{pid}' lists {} colours for {} conductors",
                                    p.colors.len(),
                                    p.conductors
                                ),
                            )
                            .at(id),
                        );
                        None
                    } else {
                        Some(p)
                    }
                }
                None => {
                    diagnostics.push(
                        Diagnostic::error(
                            "E018",
                            format!("cable {id} uses unknown cable part '{pid}'"),
                        )
                        .at(id)
                        .hint("Use `harness parts cables` to list cable part ids."),
                    );
                    None
                }
            },
            None => None,
        };

        if let Some(lid) = &cable.label_part {
            if !library.labels.contains_key(lid) {
                diagnostics.push(
                    Diagnostic::error(
                        "E017",
                        format!("cable {id} uses unknown label part '{lid}'"),
                    )
                    .at(id)
                    .hint("Use `harness parts labels` to list label part ids."),
                );
            }
        }

        let allowance_from = cable
            .end_allowance_mm
            .or(from_allowance_override)
            .unwrap_or(project.defaults.end_allowance_mm);
        let allowance_to = cable
            .end_allowance_mm
            .or(to_allowance_override)
            .unwrap_or(project.defaults.end_allowance_mm);
        let cut_length_mm = if route_length_mm > 0.0 {
            round_up(
                route_length_mm + allowance_from + allowance_to,
                project.defaults.round_up_mm,
            )
        } else {
            0.0
        };

        cables.insert(
            id.clone(),
            ResolvedCable {
                id: id.clone(),
                instance: cable.clone(),
                path,
                route_source: source,
                route_length_mm,
                cut_length_mm,
                covering,
                shield,
                part,
                wires: Vec::new(),
                twists: Vec::new(),
                bundle_od_mm: 0.0,
                draw_od_mm: 0.0,
                required_bend_radius_mm: 0.0,
                end_allowance_from_mm: allowance_from,
                end_allowance_to_mm: allowance_to,
            },
        );
    }

    // ------------------------------------------------------------ node anchors
    // Cable-derived positions/directions for connectors and splices without an explicit `at`.
    let mut derived: IndexMap<String, Vec<(Point, Point)>> = IndexMap::new();
    for cable in cables.values() {
        if cable.path.len() < 2 {
            continue;
        }
        let first = cable.path[0];
        let second = cable.path[1];
        let dir_from = second.sub(first).normalized();
        let last = *cable.path.last().unwrap();
        let prev = cable.path[cable.path.len() - 2];
        let dir_to = prev.sub(last).normalized();
        derived
            .entry(cable.instance.from.clone())
            .or_default()
            .push((first, dir_from));
        derived
            .entry(cable.instance.to.clone())
            .or_default()
            .push((last, dir_to));
    }
    for (id, conn) in connectors.iter_mut() {
        let refs = derived.get(id).cloned().unwrap_or_default();
        if conn.at.is_none() {
            if let Some((p, _)) = refs.first() {
                conn.at = Some(*p);
            }
            if refs
                .iter()
                .any(|(p, _)| p.distance(*conn.at.as_ref().unwrap()) > 0.5)
            {
                diagnostics.push(
                    Diagnostic::error(
                        "E044",
                        format!("connector {id} is an end of cables at different positions but has no `at`"),
                    )
                    .at(id)
                    .hint("Place the connector explicitly with `at: [x, y]` and `angle_deg`."),
                );
            }
        }
        if conn.exit_dir.is_none() {
            if let Some((_, d)) = refs.first() {
                conn.exit_dir = Some(*d);
            }
        }
    }
    for (id, splice) in splices.iter_mut() {
        let refs = derived.get(id).cloned().unwrap_or_default();
        if splice.at.is_none() {
            if let Some((p, _)) = refs.first() {
                splice.at = Some(*p);
            }
            if refs
                .iter()
                .any(|(p, _)| p.distance(*splice.at.as_ref().unwrap()) > 0.5)
            {
                diagnostics.push(
                    Diagnostic::error(
                        "E044",
                        format!("splice {id} is an end of cables at different positions but has no `at`"),
                    )
                    .at(id)
                    .hint("Place the splice explicitly with `at: [x, y]`."),
                );
            }
        }
        if splice.exit_dir.is_none() {
            if let Some((_, d)) = refs.first() {
                splice.exit_dir = Some(*d);
            }
        }
    }

    // ------------------------------------------------------------ wires
    let mut wires: IndexMap<String, ResolvedWire> = IndexMap::new();
    let mut core_owner: IndexMap<(String, usize), String> = IndexMap::new();
    for (id, wire) in &project.wires {
        let from = resolve_endpoint(
            &wire.from,
            id,
            "from",
            &connectors,
            &splices,
            &mut diagnostics,
        );
        let to = resolve_endpoint(&wire.to, id, "to", &connectors, &splices, &mut diagnostics);

        // Which cable does this wire run in?
        let mut cable_id: Option<String> = None;
        if let Some(explicit) = &wire.cable {
            if cables.contains_key(explicit) {
                cable_id = Some(explicit.clone());
            } else {
                diagnostics.push(
                    Diagnostic::error(
                        "E040",
                        format!("wire {id} refers to unknown cable '{explicit}'"),
                    )
                    .at(id),
                );
            }
        } else if let (Some(f), Some(t)) = (&from, &to) {
            let matches: Vec<&ResolvedCable> = cables
                .values()
                .filter(|c| {
                    (c.instance.from == f.connector && c.instance.to == t.connector)
                        || (c.instance.from == t.connector && c.instance.to == f.connector)
                })
                .collect();
            if matches.len() == 1 {
                cable_id = Some(matches[0].id.clone());
            } else if matches.is_empty() {
                diagnostics.push(
                    Diagnostic::error(
                        "E040",
                        format!(
                            "wire {id} ({} to {}) does not match any cable",
                            f.key(),
                            t.key()
                        ),
                    )
                    .at(id)
                    .hint("Add a cable between those connectors or set `cable: C1`."),
                );
            } else {
                let names: Vec<&str> = matches.iter().map(|c| c.id.as_str()).collect();
                diagnostics.push(
                    Diagnostic::error(
                        "E041",
                        format!(
                            "wire {id} could belong to several cables ({}); set `cable:` explicitly",
                            names.join(", ")
                        ),
                    )
                    .at(id),
                );
            }
        }

        // Wire type: explicit library wire, or derived from a multi-core cable part.
        let cable_part: Option<(String, CablePart)> = cable_id.as_ref().and_then(|cid| {
            cables.get(cid).and_then(|c| {
                c.part
                    .as_ref()
                    .map(|p| (c.instance.part.clone().unwrap_or_default(), p.clone()))
            })
        });
        let mut wire_type_id = wire.wire.clone();
        let wire_type = if wire.wire.is_empty() {
            match &cable_part {
                Some((pid, part)) => {
                    wire_type_id = pid.clone();
                    Some(WireType {
                        name: format!("{} core", part.name),
                        awg: part.awg,
                        conductor_mm2: 0.0,
                        od_mm: part.conductor_od_mm,
                        insulation: Some("multicore".to_string()),
                        temp_c: None,
                        current_a: part.current_a.unwrap_or(f64::INFINITY),
                        colors: part.colors.clone(),
                        notes: Some(format!("derived from cable part {pid}")),
                        sourcing: None,
                    })
                }
                None => {
                    diagnostics.push(
                        Diagnostic::error(
                            "E011",
                            format!(
                                "wire {id} has no `wire:` and is not in a cable with a multi-core `part`"
                            ),
                        )
                        .at(id)
                        .hint("Set `wire:` or put the wire in a cable with `part:`."),
                    );
                    None
                }
            }
        } else {
            let wt = library.wires.get(&wire.wire).cloned();
            if wt.is_none() {
                diagnostics.push(
                    Diagnostic::error(
                        "E011",
                        format!("wire {id} uses unknown wire type '{}'", wire.wire),
                    )
                    .at(id)
                    .hint("Use `harness parts wires` to list wire type ids."),
                );
            }
            wt
        };
        if let Some(lid) = &wire.label_part {
            if !library.labels.contains_key(lid) {
                diagnostics.push(
                    Diagnostic::error("E017", format!("wire {id} uses unknown label part '{lid}'"))
                        .at(id)
                        .hint("Use `harness parts labels` to list label part ids."),
                );
            }
        }

        // Core assignment and multi-core compatibility.
        let core = wire.core;
        let mut expected_core_color: Option<String> = None;
        if let Some(n) = core {
            match (&cable_id, &cable_part) {
                (Some(cid), Some((pid, part))) => {
                    if n == 0 || n > part.conductors {
                        diagnostics.push(
                            Diagnostic::error(
                                "E067",
                                format!(
                                    "wire {id} core {n} is outside cable {cid} part '{pid}' (1..={})",
                                    part.conductors
                                ),
                            )
                            .at(id),
                        );
                    } else {
                        let key = (cid.clone(), n);
                        if let Some(prev) = core_owner.get(&key) {
                            diagnostics.push(
                                Diagnostic::error(
                                    "E067",
                                    format!(
                                        "wire {id} and {prev} both use core {n} of cable {cid} (part '{pid}')"
                                    ),
                                )
                                .at(id),
                            );
                        } else {
                            core_owner.insert(key, id.clone());
                        }
                        if !part.colors.is_empty() {
                            expected_core_color = part.colors.get(n - 1).cloned();
                        }
                    }
                }
                _ => {
                    let cname = cable_id.as_deref().unwrap_or("(none)");
                    diagnostics.push(
                        Diagnostic::error(
                            "E067",
                            format!(
                                "wire {id} sets core {n} but cable {cname} has no multi-core `part`"
                            ),
                        )
                        .at(id)
                        .hint("Add `part: <cable part id>` to the cable or remove `core:`."),
                    );
                }
            }
        } else if let Some((pid, part)) = &cable_part {
            let cid = cable_id.as_deref().unwrap_or("");
            diagnostics.push(
                Diagnostic::error(
                    "E068",
                    format!(
                        "wire {id} is in multi-core cable {cid} (part '{pid}') and needs `core:` 1..={}",
                        part.conductors
                    ),
                )
                .at(id),
            );
        }
        if let Some((pid, part)) = &cable_part {
            if core
                .map(|n| n >= 1 && n <= part.conductors)
                .unwrap_or(false)
            {
                if let Some(wt) = &wire_type {
                    if wt.awg != part.awg {
                        diagnostics.push(
                            Diagnostic::error(
                                "E068",
                                format!(
                                    "wire {id} is {} AWG but cable part '{pid}' is {} AWG",
                                    wt.awg, part.awg
                                ),
                            )
                            .at(id),
                        );
                    }
                }
                if let (Some(expected), Some(actual)) = (&expected_core_color, &wire.color) {
                    if actual != expected {
                        diagnostics.push(
                            Diagnostic::error(
                                "E068",
                                format!(
                                    "wire {id} core {} colour '{actual}' does not match cable part '{pid}' core colour '{expected}'",
                                    core.unwrap_or(0)
                                ),
                            )
                            .at(id)
                            .hint(format!(
                                "Use `color: {expected}` or omit `color:` to use the core colour."
                            )),
                        );
                    }
                }
            }
        }

        let color = match (&wire.color, &expected_core_color) {
            (Some(c), _) => c.clone(),
            (None, Some(c)) => c.clone(),
            (None, None) => wire_type
                .as_ref()
                .and_then(|w| w.colors.first().cloned())
                .unwrap_or_else(|| "natural".to_string()),
        };
        let label = wire.label.clone().unwrap_or_else(|| id.clone());

        let mut reversed = false;
        let mut route_length_mm = 0.0;
        let mut allowance_from_mm = 0.0;
        let mut allowance_to_mm = 0.0;
        if let Some(cid) = &cable_id {
            if let Some(cable) = cables.get_mut(cid) {
                cable.wires.push(id.clone());
                if let (Some(f), Some(t)) = (&from, &to) {
                    reversed =
                        cable.instance.from == t.connector && cable.instance.to == f.connector;
                }
                route_length_mm = cable.route_length_mm;
                // Wire allowance at a connector comes from the cable override, else the connector.
                allowance_from_mm = cable.instance.end_allowance_mm.unwrap_or(
                    connectors
                        .get(from.as_ref().map(|e| e.connector.as_str()).unwrap_or(""))
                        .map(|c| c.end_allowance_mm)
                        .unwrap_or(project.defaults.end_allowance_mm),
                );
                allowance_to_mm = cable.instance.end_allowance_mm.unwrap_or(
                    connectors
                        .get(to.as_ref().map(|e| e.connector.as_str()).unwrap_or(""))
                        .map(|c| c.end_allowance_mm)
                        .unwrap_or(project.defaults.end_allowance_mm),
                );
            }
        }
        if cable_id.is_none() {
            allowance_from_mm = from
                .as_ref()
                .and_then(|e| connectors.get(&e.connector))
                .map(|c| c.end_allowance_mm)
                .unwrap_or(project.defaults.end_allowance_mm);
            allowance_to_mm = to
                .as_ref()
                .and_then(|e| connectors.get(&e.connector))
                .map(|c| c.end_allowance_mm)
                .unwrap_or(project.defaults.end_allowance_mm);
        }
        let cut_length_mm = if route_length_mm > 0.0 {
            round_up(
                route_length_mm + allowance_from_mm + allowance_to_mm,
                project.defaults.round_up_mm,
            )
        } else {
            0.0
        };
        let current_a = wire.current_a.or_else(|| {
            wire.net
                .as_ref()
                .and_then(|n| project.nets.get(n))
                .and_then(|n| n.current_a)
        });
        let multicore = cable_part.is_some();

        wires.insert(
            id.clone(),
            ResolvedWire {
                id: id.clone(),
                instance: wire.clone(),
                from,
                to,
                wire_type,
                wire_type_id,
                color,
                cable: cable_id,
                core,
                multicore,
                reversed,
                route_length_mm,
                developed_length_mm: route_length_mm,
                allowance_from_mm,
                allowance_to_mm,
                cut_length_mm,
                tolerance_mm: project.defaults.tolerance_mm,
                label,
                current_a,
                twist: None,
                twist_factor: 1.0,
                role: None,
            },
        );
    }

    // ------------------------------------------------------------ splice membership
    for (wid, w) in &wires {
        for ep in [&w.from, &w.to].into_iter().flatten() {
            if ep.is_splice {
                if let Some(s) = splices.get_mut(&ep.connector) {
                    if !s.wires.contains(wid) {
                        s.wires.push(wid.clone());
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ unused cores
    for (cid, cable) in &cables {
        let Some(part) = &cable.part else { continue };
        if cable.wires.is_empty() {
            continue;
        }
        let mut used: BTreeSet<usize> = BTreeSet::new();
        for wid in &cable.wires {
            if let Some(w) = wires.get(wid) {
                if let Some(n) = w.core {
                    used.insert(n);
                }
            }
        }
        let unused: Vec<String> = (1..=part.conductors)
            .filter(|n| !used.contains(n))
            .map(|n| match part.colors.get(n - 1) {
                Some(color) => format!("{n} ({color})"),
                None => n.to_string(),
            })
            .collect();
        if !unused.is_empty() {
            diagnostics.push(
                Diagnostic::info(
                    "I003",
                    format!(
                        "cable {cid} (part '{}') has unused cores: {}",
                        cable.instance.part.as_deref().unwrap_or(""),
                        unused.join(", ")
                    ),
                )
                .at(cid),
            );
        }
    }

    // ------------------------------------------------------------ twists, shield & drain
    let mut twist_owner: IndexMap<String, String> = IndexMap::new();
    for cable in cables.values_mut() {
        let cid = cable.id.clone();
        let route_length_mm = cable.route_length_mm;
        let has_shield = cable.shield.is_some();
        let twist_defs: Vec<(String, Vec<String>, Option<f64>)> = cable
            .instance
            .twists
            .iter()
            .map(|(name, twist)| (name.clone(), twist.wires().to_vec(), twist.lay_mm()))
            .collect();
        let mut resolved_twists: Vec<ResolvedTwist> = Vec::new();
        let fill = project.defaults.fill_factor.clamp(0.05, 0.95);

        for (tname, listed_wires, lay_override) in twist_defs {
            let mut group: Vec<String> = Vec::new();
            for wid in listed_wires {
                if !wires.contains_key(&wid) {
                    diagnostics.push(
                        Diagnostic::error(
                            "E062",
                            format!("cable {cid} twist '{tname}' refers to unknown wire '{wid}'"),
                        )
                        .at(&cid),
                    );
                    continue;
                }
                if wires.get(&wid).and_then(|w| w.cable.as_deref()) != Some(cid.as_str()) {
                    diagnostics.push(
                        Diagnostic::error(
                            "E062",
                            format!(
                                "cable {cid} twist '{tname}' wire '{wid}' is not in cable {cid}"
                            ),
                        )
                        .at(&cid),
                    );
                    continue;
                }
                if group.contains(&wid) {
                    continue;
                }
                if let Some(owner) = twist_owner.get(&wid) {
                    diagnostics.push(
                        Diagnostic::error(
                            "E064",
                            format!(
                                "wire {wid} is in more than one twist group ('{owner}' and '{tname}')"
                            ),
                        )
                        .at(&wid),
                    );
                    continue;
                }
                twist_owner.insert(wid.clone(), tname.clone());
                group.push(wid);
            }
            if group.len() < 2 {
                diagnostics.push(
                    Diagnostic::error(
                        "E063",
                        format!(
                            "cable {cid} twist '{tname}' needs at least 2 wires (has {})",
                            group.len()
                        ),
                    )
                    .at(&cid),
                );
                continue;
            }
            let ods: Option<Vec<f64>> = group
                .iter()
                .map(|wid| {
                    wires
                        .get(wid)
                        .and_then(|w| w.wire_type.as_ref())
                        .map(|wt| wt.od_mm)
                        .filter(|od| *od > 0.0)
                })
                .collect();
            let Some(ods) = ods else {
                continue;
            };
            let n = ods.len();
            let sum_d2: f64 = ods.iter().map(|d| d * d).sum();
            let group_od_mm = (sum_d2 / fill).sqrt();
            let mean_od = ods.iter().sum::<f64>() / n as f64;
            let orbit_diameter_mm = if n == 2 {
                (ods[0] + ods[1]) / 2.0
            } else {
                mean_od / (std::f64::consts::PI / n as f64).sin()
            };
            let lay_mm = lay_override.unwrap_or(project.defaults.twist_lay_factor * group_od_mm);
            if lay_mm <= 0.0 || !lay_mm.is_finite() {
                diagnostics.push(
                    Diagnostic::error(
                        "E063",
                        format!("cable {cid} twist '{tname}': lay_mm must be > 0"),
                    )
                    .at(&cid),
                );
                continue;
            }
            let ratio = std::f64::consts::PI * orbit_diameter_mm / lay_mm;
            let factor = (1.0 + ratio * ratio).sqrt();
            if lay_mm < 2.0 * group_od_mm {
                diagnostics.push(
                    Diagnostic::warning(
                        "W009",
                        format!(
                            "cable {cid} twist '{tname}': lay {lay_mm:.1} mm is tighter than 2× group OD ({:.1} mm)",
                            2.0 * group_od_mm
                        ),
                    )
                    .at(&cid),
                );
            }
            for wid in &group {
                if let Some(w) = wires.get_mut(wid) {
                    w.twist = Some(tname.clone());
                    w.twist_factor = factor;
                    w.developed_length_mm = route_length_mm * factor;
                    w.cut_length_mm = if w.developed_length_mm > 0.0 {
                        round_up(
                            w.developed_length_mm + w.allowance_from_mm + w.allowance_to_mm,
                            project.defaults.round_up_mm,
                        )
                    } else {
                        0.0
                    };
                }
            }
            resolved_twists.push(ResolvedTwist {
                name: tname,
                wires: group,
                lay_mm,
                factor,
                group_od_mm,
                orbit_diameter_mm,
            });
        }
        cable.twists = resolved_twists;

        if let Some(drain_id) = cable.instance.drain.clone() {
            if !wires.contains_key(&drain_id) {
                diagnostics.push(
                    Diagnostic::error(
                        "E065",
                        format!("cable {cid} drain refers to unknown wire '{drain_id}'"),
                    )
                    .at(&cid),
                );
            } else if wires.get(&drain_id).and_then(|w| w.cable.as_deref()) != Some(cid.as_str()) {
                diagnostics.push(
                    Diagnostic::error(
                        "E065",
                        format!("cable {cid} drain wire '{drain_id}' is not in cable {cid}"),
                    )
                    .at(&cid),
                );
            } else {
                if wires
                    .get(&drain_id)
                    .and_then(|w| w.twist.as_ref())
                    .is_some()
                {
                    diagnostics.push(
                        Diagnostic::error(
                            "E066",
                            format!(
                                "cable {cid} drain wire '{drain_id}' is in a twist group; a drain runs straight"
                            ),
                        )
                        .at(&drain_id),
                    );
                }
                if !has_shield {
                    diagnostics.push(
                        Diagnostic::warning(
                            "W010",
                            format!("cable {cid} has drain wire '{drain_id}' but no shield"),
                        )
                        .at(&cid),
                    );
                }
                if let Some(w) = wires.get_mut(&drain_id) {
                    w.role = Some("drain".to_string());
                }
            }
        }
    }

    // ------------------------------------------------------------ bundle sizing
    for cable in cables.values_mut() {
        let factor = project.defaults.bend_radius_factor.max(0.0);
        if let Some(part) = &cable.part {
            // A purchased multi-core cable: jacket OD is the bundle OD and the
            // part's minimum bend radius also constrains the bend check.
            cable.bundle_od_mm = part.jacket_od_mm;
            let base_r = part.jacket_od_mm * factor;
            let part_min = part.min_bend_radius_mm.unwrap_or(0.0).max(0.0);
            match &cable.covering {
                Some(c) => {
                    cable.draw_od_mm = c.od_mm;
                    cable.required_bend_radius_mm = base_r
                        .max(part_min)
                        .max(c.min_bend_radius_mm.unwrap_or(0.0));
                }
                None => {
                    cable.draw_od_mm = part.jacket_od_mm;
                    cable.required_bend_radius_mm = base_r.max(part_min);
                }
            }
            continue;
        }
        let mut sum_d2 = 0.0;
        let mut count = 0usize;
        for wid in &cable.wires {
            if let Some(w) = wires.get(wid) {
                if let Some(wt) = &w.wire_type {
                    sum_d2 += wt.od_mm * wt.od_mm;
                    count += 1;
                }
            }
        }
        let fill = project.defaults.fill_factor.clamp(0.05, 0.95);
        cable.bundle_od_mm = if count > 0 {
            (sum_d2 / fill).sqrt()
        } else {
            0.0
        };
        match &cable.covering {
            Some(c) => {
                cable.draw_od_mm = c.od_mm;
                cable.required_bend_radius_mm =
                    (cable.bundle_od_mm * factor).max(c.min_bend_radius_mm.unwrap_or(0.0));
            }
            None => {
                cable.draw_od_mm = cable.bundle_od_mm;
                cable.required_bend_radius_mm = cable.bundle_od_mm * factor;
            }
        }
    }

    // Structural checks that need the resolved structures.
    crate::checks::run_checks(
        &project,
        &library,
        &connectors,
        &splices,
        &cables,
        &wires,
        &mut diagnostics,
    );

    Resolved {
        project,
        library,
        connectors,
        splices,
        cables,
        wires,
        diagnostics,
    }
}

fn resolve_endpoint(
    raw: &str,
    wire_id: &str,
    role: &str,
    connectors: &IndexMap<String, ResolvedConnector>,
    splices: &IndexMap<String, ResolvedSplice>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ResolvedEndpoint> {
    // A bare id is either a splice id or a malformed endpoint.
    if !raw.contains('.') {
        if splices.contains_key(raw) {
            return Some(ResolvedEndpoint {
                raw: raw.to_string(),
                connector: raw.to_string(),
                cavity: String::new(),
                cavity_index: None,
                is_splice: true,
            });
        }
        if !connectors.contains_key(raw) {
            diagnostics.push(
                Diagnostic::error(
                    "E072",
                    format!("wire {wire_id} {role}: unknown splice '{raw}'"),
                )
                .at(wire_id)
                .hint("Declare the splice under `splices:` or write a connector cavity as `J1.3`."),
            );
            return None;
        }
    }
    let ep = match Endpoint::parse(raw) {
        Ok(ep) => ep,
        Err(msg) => {
            diagnostics.push(
                Diagnostic::error("E020", format!("wire {wire_id} {role}: {msg}"))
                    .at(wire_id)
                    .hint("Write endpoints as `J1.3` (connector id, dot, cavity label) or a splice id such as `S1`."),
            );
            return None;
        }
    };
    let conn = match connectors.get(&ep.connector) {
        Some(c) => c,
        None => {
            diagnostics.push(
                Diagnostic::error(
                    "E021",
                    format!(
                        "wire {wire_id} {role}: connector '{}' does not exist",
                        ep.connector
                    ),
                )
                .at(wire_id),
            );
            return None;
        }
    };
    let mut cavity_index = None;
    if let Some(part) = &conn.part {
        let labels = part.cavity_labels();
        match labels.iter().position(|l| l == &ep.cavity) {
            Some(pos) => cavity_index = Some(pos + 1),
            None => {
                diagnostics.push(
                    Diagnostic::error(
                        "E022",
                        format!(
                            "wire {wire_id} {role}: connector '{}' has no cavity '{}' (cavities: {})",
                            ep.connector,
                            ep.cavity,
                            labels.join(", ")
                        ),
                    )
                    .at(wire_id),
                );
            }
        }
    }
    Some(ResolvedEndpoint {
        raw: raw.to_string(),
        connector: ep.connector,
        cavity: ep.cavity,
        cavity_index,
        is_splice: false,
    })
}

/// Largest fillet radius that fits at every interior vertex of a route.
/// Returns `(vertex_index, angle_deg, max_radius)` for each bend.
pub fn route_bends(path: &[Point]) -> Vec<(usize, f64, f64)> {
    let mut out = Vec::new();
    for i in 1..path.len().saturating_sub(1) {
        let angle = turn_angle_deg(path[i - 1], path[i], path[i + 1]);
        if angle < 0.01 {
            continue;
        }
        let max_r = max_fillet_radius(path[i - 1], path[i], path[i + 1]).unwrap_or(0.0);
        out.push((i, angle, max_r));
    }
    out
}
