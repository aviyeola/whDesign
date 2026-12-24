use std::collections::{BTreeMap, BTreeSet};

use indexmap::IndexMap;

use crate::library::Library;
use crate::model::{Diagnostic, Project};
use crate::resolve::{route_bends, ResolvedCable, ResolvedConnector, ResolvedSplice, ResolvedWire};

pub fn run_checks(
    project: &Project,
    library: &Library,
    connectors: &IndexMap<String, ResolvedConnector>,
    splices: &IndexMap<String, ResolvedSplice>,
    cables: &IndexMap<String, ResolvedCable>,
    wires: &IndexMap<String, ResolvedWire>,
    diag: &mut Vec<Diagnostic>,
) {
    // ------------------------------------------------------------ project settings
    if project.units != "mm" {
        diag.push(
            Diagnostic::error(
                "E015",
                format!("units '{}' are not supported; use mm", project.units),
            )
            .at("project")
            .hint("Set `units: mm`; all library dimensions are millimetres."),
        );
    }
    let d = &project.defaults;
    if d.end_allowance_mm < 0.0 {
        diag.push(Diagnostic::error(
            "E014",
            "defaults.end_allowance_mm must be >= 0",
        ));
    }
    if d.tolerance_mm < 0.0 {
        diag.push(Diagnostic::error(
            "E014",
            "defaults.tolerance_mm must be >= 0",
        ));
    }
    if d.bend_radius_factor <= 0.0 {
        diag.push(Diagnostic::error(
            "E014",
            "defaults.bend_radius_factor must be > 0",
        ));
    }
    if !(0.05..=0.95).contains(&d.fill_factor) {
        diag.push(Diagnostic::error(
            "E014",
            "defaults.fill_factor must be between 0.05 and 0.95",
        ));
    }
    if d.round_up_mm <= 0.0 {
        diag.push(Diagnostic::error(
            "E014",
            "defaults.round_up_mm must be > 0",
        ));
    }
    if d.twist_lay_factor <= 0.0 {
        diag.push(Diagnostic::error(
            "E014",
            "defaults.twist_lay_factor must be > 0",
        ));
    }
    if wires.is_empty() {
        diag.push(
            Diagnostic::error("E090", "project has no wires")
                .at("project")
                .hint("Add wires under `wires:` in harness.yaml."),
        );
    }

    // ------------------------------------------------------------ mating
    for (id, conn) in connectors {
        let Some(mate_id) = &conn.instance.mate else {
            continue;
        };
        let Some(mate) = connectors.get(mate_id) else {
            diag.push(
                Diagnostic::error(
                    "E030",
                    format!("connector {id} names unknown mate '{mate_id}'"),
                )
                .at(id),
            );
            continue;
        };
        if mate.instance.mate.as_deref() != Some(id.as_str()) {
            diag.push(
                Diagnostic::error(
                    "E031",
                    format!(
                        "connector {id} says it mates with {mate_id}, but {mate_id} does not name {id} as its mate"
                    ),
                )
                .at(id)
                .hint(format!("Set `mate: {id}` on {mate_id}, or remove `mate` from {id}.")),
            );
        }
        if let (Some(part), Some(mate_part)) = (&conn.part, &mate.part) {
            if !part.mating.is_empty() && !part.mating.iter().any(|m| m == &mate.instance.part) {
                diag.push(
                    Diagnostic::error(
                        "E032",
                        format!(
                            "connector {id} ({}) cannot mate with {mate_id} ({})",
                            conn.instance.part, mate.instance.part
                        ),
                    )
                    .at(id)
                    .hint(format!(
                        "{} mates with: {}",
                        conn.instance.part,
                        part.mating.join(", ")
                    )),
                );
            }
            if part.cavities != mate_part.cavities {
                diag.push(
                    Diagnostic::error(
                        "E033",
                        format!(
                            "mated connectors {id} ({} cavities) and {mate_id} ({} cavities) differ in cavity count",
                            part.cavities, mate_part.cavities
                        ),
                    )
                    .at(id),
                );
            }
        }
    }

    // ------------------------------------------------------------ cavity usage
    let mut cavity_owner: BTreeMap<(String, String), String> = BTreeMap::new();
    for (wid, w) in wires {
        for (role, ep) in [("from", &w.from), ("to", &w.to)] {
            let Some(ep) = ep else { continue };
            if ep.cavity_index.is_none() {
                continue;
            }
            let key = (ep.connector.clone(), ep.cavity.clone());
            if let Some(prev) = cavity_owner.get(&key) {
                diag.push(
                    Diagnostic::error(
                        "E023",
                        format!(
                            "cavity {}.{} is used by both {prev} and {wid} ({role})",
                            ep.connector, ep.cavity
                        ),
                    )
                    .at(wid)
                    .hint("Each cavity takes one wire; move one wire to a free cavity."),
                );
            } else {
                cavity_owner.insert(key, wid.clone());
            }
        }
    }

    // ------------------------------------------------------------ per-wire checks
    let mut used_cavities: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut label_owner: BTreeMap<String, String> = BTreeMap::new();
    for (wid, w) in wires {
        if label_owner.insert(w.label.clone(), wid.clone()).is_some() {
            diag.push(
                Diagnostic::warning(
                    "W007",
                    format!("label '{}' is used on more than one wire", w.label),
                )
                .at(wid),
            );
        }
        if let Some(net) = &w.instance.net {
            if !project.nets.is_empty() && !project.nets.contains_key(net) {
                diag.push(
                    Diagnostic::warning(
                        "W008",
                        format!("wire {wid} uses net '{net}' which is not declared under `nets:`"),
                    )
                    .at(wid),
                );
            }
        }
        if w.cut_length_mm > 0.0 && w.cut_length_mm < 50.0 {
            diag.push(
                Diagnostic::warning(
                    "W004",
                    format!(
                        "wire {wid} cut length {:.1} mm is very short",
                        w.cut_length_mm
                    ),
                )
                .at(wid),
            );
        }
        if let Some(wt) = &w.wire_type {
            if !wt.colors.is_empty() && !wt.colors.iter().any(|c| c == &w.color) {
                diag.push(
                    Diagnostic::error(
                        "E052",
                        format!(
                            "wire {wid} colour '{}' is not offered for {}",
                            w.color, w.wire_type_id
                        ),
                    )
                    .at(wid)
                    .hint(format!("Available colours: {}", wt.colors.join(", "))),
                );
            }
            if let Some(current) = w.current_a {
                if current > wt.current_a + 1e-9 {
                    diag.push(
                        Diagnostic::error(
                            "E053",
                            format!(
                                "wire {wid} carries {current:.1} A but {} is rated {:.1} A in a bundle",
                                w.wire_type_id, wt.current_a
                            ),
                        )
                        .at(wid)
                        .hint("Use a heavier wire or lower the net current."),
                    );
                }
            }
        }
        for (role, ep) in [("from", &w.from), ("to", &w.to)] {
            let Some(ep) = ep else { continue };
            let Some(conn) = connectors.get(&ep.connector) else {
                continue;
            };
            if let Some(part) = &conn.part {
                used_cavities
                    .entry(ep.connector.clone())
                    .or_default()
                    .insert(ep.cavity.clone());
                if let Some(range) = part.wire_range {
                    if let Some(wt) = &w.wire_type {
                        if !range.contains(wt.awg) {
                            diag.push(
                                Diagnostic::error(
                                    "E050",
                                    format!(
                                        "wire {wid} ({role}): {}.{} accepts {} but the wire is {} AWG",
                                        ep.connector,
                                        ep.cavity,
                                        range.label(),
                                        wt.awg
                                    ),
                                )
                                .at(wid),
                            );
                        }
                    }
                }
                if let Some(current) = w.current_a {
                    if let Some(rating) = part.current_rating_a {
                        if current > rating + 1e-9 {
                            diag.push(
                                Diagnostic::warning(
                                    "E054",
                                    format!(
                                        "wire {wid} ({role}): {current:.1} A exceeds the {} rating of {} in {}.{}",
                                        conn.instance.part, rating, ep.connector, ep.cavity
                                    ),
                                )
                                .at(wid),
                            );
                        }
                    }
                }
            }
            let term = conn
                .part
                .as_ref()
                .and_then(|p| p.terminal.as_ref())
                .and_then(|tid| library.terminals.get(tid));
            if let Some(term) = term {
                if let (Some(range), Some(wt)) = (term.wire_range, &w.wire_type) {
                    if !range.contains(wt.awg) {
                        diag.push(
                            Diagnostic::error(
                                "E050",
                                format!(
                                    "wire {wid} ({role}): terminal '{}' accepts {} but the wire is {} AWG",
                                    term.name,
                                    range.label(),
                                    wt.awg
                                ),
                            )
                            .at(wid)
                            .hint("Change the terminal part in the library or use a wire in range."),
                        );
                    }
                }
            }
            // Seal compatibility: look up directly from connector part.
            let seal = conn
                .part
                .as_ref()
                .and_then(|p| p.seal.as_ref())
                .and_then(|sid| library.seals.get(sid));
            if let (Some(seal), Some(wt)) = (seal, &w.wire_type) {
                if let Some(range) = seal.wire_range {
                    if !range.contains(wt.awg) {
                        diag.push(
                            Diagnostic::error(
                                "E051",
                                format!(
                                    "wire {wid} ({role}): seal '{}' accepts {} but the wire is {} AWG",
                                    seal.name,
                                    range.label(),
                                    wt.awg
                                ),
                            )
                            .at(wid),
                        );
                    }
                }
                if let Some([lo, hi]) = seal.od_range_mm {
                    if wt.od_mm < lo || wt.od_mm > hi {
                        diag.push(
                            Diagnostic::error(
                                "E051",
                                format!(
                                    "wire {wid} ({role}): seal '{}' takes OD {lo:.1}-{hi:.1} mm but {} is {:.2} mm",
                                    seal.name, w.wire_type_id, wt.od_mm
                                ),
                            )
                            .at(wid),
                        );
                    }
                }
            }
        }
    }

    // Unused cavities / unused connectors.
    for (id, conn) in connectors {
        let Some(part) = &conn.part else { continue };
        let used = used_cavities.get(id);
        match used {
            Some(set) if !set.is_empty() => {
                let labels = part.cavity_labels();
                let unused: Vec<String> = labels
                    .iter()
                    .filter(|l| !set.contains(*l))
                    .cloned()
                    .collect();
                if !unused.is_empty() {
                    diag.push(
                        Diagnostic::info(
                            "I001",
                            format!("{id} has unused cavities: {}", unused.join(", ")),
                        )
                        .at(id),
                    );
                }
            }
            _ => {
                if conn.instance.mate.is_none() {
                    diag.push(
                        Diagnostic::warning(
                            "W011",
                            format!("connector {id} is not used by any wire and has no mate"),
                        )
                        .at(id),
                    );
                }
            }
        }
    }

    // ------------------------------------------------------------ splice checks
    for (sid, splice) in splices {
        if splice.cables.is_empty() {
            diag.push(
                Diagnostic::error(
                    "E073",
                    format!("splice {sid} is not connected to any cable"),
                )
                .at(sid)
                .hint(
                    "Give at least one cable `from` or `to` this splice id, or remove the splice.",
                ),
            );
        }
        if splice.cables.len() == 1 {
            diag.push(
                Diagnostic::error(
                    "E073",
                    format!(
                        "splice {sid} is connected to only one cable ({}); a splice must join at least two cables",
                        splice.cables[0]
                    ),
                )
                .at(sid)
                .hint("Add a branch cable from this splice, or remove the splice."),
            );
        }
        if splice.wires.is_empty() {
            diag.push(
                Diagnostic::warning(
                    "W012",
                    format!("splice {sid} has no wire endpoints; nothing is joined there"),
                )
                .at(sid),
            );
        } else {
            let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for wid in &splice.wires {
                if let Some(w) = wires.get(wid) {
                    let net = w
                        .instance
                        .net
                        .clone()
                        .unwrap_or_else(|| "(no net)".to_string());
                    groups.entry(net).or_default().push(wid.clone());
                }
            }
            for (net, ids) in groups {
                if ids.len() < 2 {
                    diag.push(
                        Diagnostic::warning(
                            "W012",
                            format!(
                                "splice {sid} on net {net} joins only one wire ({}); a splice needs at least two wires on the same net",
                                ids.join(", ")
                            ),
                        )
                        .at(sid),
                    );
                }
            }
        }
    }

    // ------------------------------------------------------------ cable checks
    for (cid, cable) in cables {
        if cable.path.len() >= 2 {
            if let Some(from) = connectors.get(&cable.instance.from) {
                if let Some(at) = from.at {
                    if at.distance(cable.path[0]) > 0.5 {
                        diag.push(
                            Diagnostic::error(
                                "E044",
                                format!(
                                    "cable {cid} starts at ({:.1}, {:.1}) but connector {} is at ({:.1}, {:.1})",
                                    cable.path[0].x, cable.path[0].y, from.id, at.x, at.y
                                ),
                            )
                            .at(cid)
                            .hint(format!(
                                "Make the first route point equal to `at` for {}, or remove `at`.",
                                from.id
                            )),
                        );
                    }
                }
            } else if let Some(from) = splices.get(&cable.instance.from) {
                if let Some(at) = from.at {
                    if at.distance(cable.path[0]) > 0.5 {
                        diag.push(
                            Diagnostic::error(
                                "E044",
                                format!(
                                    "cable {cid} starts at ({:.1}, {:.1}) but splice {} is at ({:.1}, {:.1})",
                                    cable.path[0].x, cable.path[0].y, from.id, at.x, at.y
                                ),
                            )
                            .at(cid)
                            .hint(format!(
                                "Make the first route point equal to `at` for {}, or remove `at`.",
                                from.id
                            )),
                        );
                    }
                }
            }
            if let Some(to) = connectors.get(&cable.instance.to) {
                if let Some(at) = to.at {
                    let end = *cable.path.last().unwrap();
                    if at.distance(end) > 0.5 {
                        diag.push(
                            Diagnostic::error(
                                "E044",
                                format!(
                                    "cable {cid} ends at ({:.1}, {:.1}) but connector {} is at ({:.1}, {:.1})",
                                    end.x, end.y, to.id, at.x, at.y
                                ),
                            )
                            .at(cid)
                            .hint(format!(
                                "Make the last route point equal to `at` for {}, or remove `at`.",
                                to.id
                            )),
                        );
                    }
                }
            } else if let Some(to) = splices.get(&cable.instance.to) {
                if let Some(at) = to.at {
                    let end = *cable.path.last().unwrap();
                    if at.distance(end) > 0.5 {
                        diag.push(
                            Diagnostic::error(
                                "E044",
                                format!(
                                    "cable {cid} ends at ({:.1}, {:.1}) but splice {} is at ({:.1}, {:.1})",
                                    end.x, end.y, to.id, at.x, at.y
                                ),
                            )
                            .at(cid)
                            .hint(format!(
                                "Make the last route point equal to `at` for {}, or remove `at`.",
                                to.id
                            )),
                        );
                    }
                }
            }
        }
        if cable
            .instance
            .end_allowance_mm
            .map(|v| v < 0.0)
            .unwrap_or(false)
        {
            diag.push(
                Diagnostic::error("E046", format!("cable {cid} end_allowance_mm must be >= 0"))
                    .at(cid),
            );
        }
        if cable.wires.is_empty() {
            if cable.path.len() >= 2 {
                diag.push(
                    Diagnostic::warning("W005", format!("cable {cid} has no wires assigned"))
                        .at(cid),
                );
            }
            continue;
        }
        if let Some(cover) = &cable.covering {
            if let Some(id_mm) = cover.id_mm {
                if cable.bundle_od_mm > id_mm + 1e-9 {
                    diag.push(
                        Diagnostic::error(
                            "E060",
                            format!(
                                "cable {cid}: bundle OD {:.2} mm does not fit inside {} (ID {:.1} mm)",
                                cable.bundle_od_mm, cover.name, id_mm
                            ),
                        )
                        .at(cid)
                        .hint("Use a larger covering or fewer/thinner wires."),
                    );
                } else if cable.bundle_od_mm > id_mm * 0.9 {
                    diag.push(
                        Diagnostic::warning(
                            "W006",
                            format!(
                                "cable {cid}: bundle OD {:.2} mm uses over 90% of {} (ID {:.1} mm)",
                                cable.bundle_od_mm, cover.name, id_mm
                            ),
                        )
                        .at(cid),
                    );
                }
            }
        } else if cable.wires.len() > 1 && cable.part.is_none() {
            diag.push(
                Diagnostic::info(
                    "I002",
                    format!(
                        "cable {cid} has {} wires and no covering; bundle OD is {:.2} mm",
                        cable.wires.len(),
                        cable.bundle_od_mm
                    ),
                )
                .at(cid),
            );
        }
        let required = cable.required_bend_radius_mm;
        for (index, angle, max_r) in route_bends(&cable.path) {
            if max_r + 1e-6 < required {
                diag.push(
                    Diagnostic::error(
                        "E061",
                        format!(
                            "cable {cid}: bend at route point {index} (turn {angle:.0}°) fits radius {max_r:.1} mm but needs {required:.1} mm",
                        ),
                    )
                    .at(cid)
                    .hint(format!(
                        "Lengthen the segments on both sides of point {index} or reduce the turn; a {required:.1} mm radius needs {:.1} mm of tangent length per side.",
                        required * (angle / 2.0).to_radians().tan()
                    )),
                );
            }
        }
        // Explicitly assigned wires must match the cable endpoints.
        for wid in &cable.wires {
            if let Some(w) = wires.get(wid) {
                if let (Some(f), Some(t)) = (&w.from, &w.to) {
                    let forward =
                        cable.instance.from == f.connector && cable.instance.to == t.connector;
                    let reverse =
                        cable.instance.from == t.connector && cable.instance.to == f.connector;
                    if !forward && !reverse {
                        diag.push(
                            Diagnostic::error(
                                "E045",
                                format!(
                                    "wire {wid} ends {}→{} do not match cable {cid} ({}→{})",
                                    f.key(),
                                    t.key(),
                                    cable.instance.from,
                                    cable.instance.to
                                ),
                            )
                            .at(wid),
                        );
                    }
                }
            }
        }
    }
}
