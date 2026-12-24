//! Splices and branches: splice nodes as cable/wire endpoints, per-segment
//! cut lengths, splice BOM rows, nailboard markers and splice diagnostics.

use std::path::Path;

use harness_core::bom::{bom_csv, bom_rows, wire_list};
use harness_core::drawing::{build_sheets, Entity, Layer};
use harness_core::geometry::{turn_angle_deg, Point};
use harness_core::library::Library;
use harness_core::model::{Project, Severity};
use harness_core::project::load;
use harness_core::resolve::{resolve, Resolved, RouteSource};

fn branch() -> Resolved {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/branch");
    let loaded = load(&path, None).expect("load branch");
    resolve(loaded.project, loaded.library)
}

fn y_branch() -> Resolved {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/y-branch");
    let loaded = load(&path, None).expect("load y-branch");
    resolve(loaded.project, loaded.library)
}

#[test]
fn branch_example_resolves_cleanly() {
    let r = branch();
    assert_eq!(r.diagnostics.len(), 0, "{:#?}", r.diagnostics);
    assert_eq!(r.splices.len(), 1);
    let s1 = &r.splices["S1"];
    assert_eq!(s1.instance.label.as_deref(), Some("Branch splice"));
    assert_eq!(s1.at, Some(Point::new(120.0, 0.0)));
    assert_eq!(s1.cables, vec!["C1", "C2", "C3"]);
    assert_eq!(s1.wires, vec!["W1", "W2", "W3", "W4", "W5", "W6"]);

    // Each cable carries its own route and cut length.
    let expected = [
        ("C1", 120.0, 170.0, ["W1", "W2"]),
        ("C2", 100.0, 150.0, ["W3", "W4"]),
        ("C3", 140.0, 190.0, ["W5", "W6"]),
    ];
    for (cid, route, cut, wires) in expected {
        let c = &r.cables[cid];
        assert!((c.route_length_mm - route).abs() < 1e-9, "{cid} route");
        assert!((c.cut_length_mm - cut).abs() < 1e-9, "{cid} cut");
        assert_eq!(c.wires, wires, "{cid} wires");
    }

    // Wires terminate at a splice node and are cut per segment.
    let w1 = &r.wires["W1"];
    assert_eq!(w1.from.as_ref().unwrap().key(), "J1.1");
    assert_eq!(w1.to.as_ref().unwrap().key(), "S1");
    assert!(w1.to.as_ref().unwrap().is_splice);
    assert_eq!(w1.cable.as_deref(), Some("C1"));
    assert!((w1.route_length_mm - 120.0).abs() < 1e-9);
    assert!((w1.cut_length_mm - 170.0).abs() < 1e-9);
    assert_eq!(w1.allowance_from_mm, 25.0);
    assert_eq!(w1.allowance_to_mm, 25.0);

    let w5 = &r.wires["W5"];
    assert_eq!(w5.from.as_ref().unwrap().key(), "S1");
    assert!(w5.from.as_ref().unwrap().is_splice);
    assert_eq!(w5.to.as_ref().unwrap().key(), "P2.1");
    assert_eq!(w5.cable.as_deref(), Some("C3"));
    assert!((w5.cut_length_mm - 190.0).abs() < 1e-9);

    // Wire list rows show splice ids as endpoints with no terminal/seal.
    let rows = wire_list(&r);
    assert_eq!(rows.len(), 6);
    let row = rows.iter().find(|w| w.wire_id == "W1").unwrap();
    assert_eq!(row.from, "J1.1");
    assert_eq!(row.to, "S1");
    assert_eq!(row.to_terminal, "");
    assert_eq!(row.to_seal, "");
}

#[test]
fn branch_example_is_a_90_degree_t_branch() {
    let r = branch();
    let j1 = Point::new(0.0, 0.0);
    let s1 = Point::new(120.0, 0.0);
    let p1 = Point::new(120.0, 100.0);
    // The branch leg C2 turns 90 degrees off the trunk direction.
    assert!((turn_angle_deg(j1, s1, p1) - 90.0).abs() < 1e-9);
    let c2 = &r.cables["C2"].path;
    assert_eq!(c2[0], s1);
    assert_eq!(c2[1], p1);
}

#[test]
fn y_branch_example_has_45_degree_branches() {
    let r = y_branch();
    assert_eq!(r.diagnostics.len(), 0, "{:#?}", r.diagnostics);
    assert_eq!(r.splices.len(), 1);
    let s1 = &r.splices["S1"];
    assert_eq!(s1.instance.label.as_deref(), Some("Y branch splice"));
    assert_eq!(s1.at, Some(Point::new(120.0, 0.0)));
    assert_eq!(s1.cables, vec!["C1", "C2", "C3"]);
    assert_eq!(s1.wires, vec!["W1", "W2", "W3", "W4", "W5", "W6"]);

    let diag = (80.0f64 * 80.0 + 80.0 * 80.0).sqrt();
    assert!((diag - 113.13708498984761).abs() < 1e-9);
    let expected = [
        ("C1", 120.0, 170.0, ["W1", "W2"]),
        ("C2", diag, 164.0, ["W3", "W4"]),
        ("C3", diag, 164.0, ["W5", "W6"]),
    ];
    for (cid, route, cut, wires) in expected {
        let c = &r.cables[cid];
        assert!((c.route_length_mm - route).abs() < 1e-9, "{cid} route");
        assert!((c.cut_length_mm - cut).abs() < 1e-9, "{cid} cut");
        assert_eq!(c.wires, wires, "{cid} wires");
    }

    // The two branch legs leave S1 at +45 and -45 degrees from +X, so each is
    // 45 degrees off the trunk and they are 90 degrees apart from one another.
    let j1 = Point::new(0.0, 0.0);
    let s1_at = Point::new(120.0, 0.0);
    let p1 = Point::new(200.0, 80.0);
    let p2 = Point::new(200.0, -80.0);
    assert_eq!(r.cables["C2"].path, vec![s1_at, p1]);
    assert_eq!(r.cables["C3"].path, vec![s1_at, p2]);
    assert!(
        (r.cables["C2"].path[1]
            .sub(r.cables["C2"].path[0])
            .angle_deg()
            - 45.0)
            .abs()
            < 1e-9
    );
    assert!(
        (r.cables["C3"].path[1]
            .sub(r.cables["C3"].path[0])
            .angle_deg()
            + 45.0)
            .abs()
            < 1e-9
    );
    assert!((turn_angle_deg(j1, s1_at, p1) - 45.0).abs() < 1e-9);
    assert!((turn_angle_deg(j1, s1_at, p2) - 45.0).abs() < 1e-9);
    assert!((turn_angle_deg(p1, s1_at, p2) - 90.0).abs() < 1e-9);

    // Connector exit directions match the 45-degree legs (P1 looks toward S1
    // along (-1,-1), P2 along (-1,+1)).
    let p1_dir = r.connectors["P1"].exit_dir.unwrap();
    let p2_dir = r.connectors["P2"].exit_dir.unwrap();
    assert!(p1_dir.distance(Point::from_angle_deg(-135.0)) < 1e-9);
    assert!(p2_dir.distance(Point::from_angle_deg(135.0)) < 1e-9);

    let w3 = &r.wires["W3"];
    assert_eq!(w3.from.as_ref().unwrap().key(), "S1");
    assert!(w3.from.as_ref().unwrap().is_splice);
    assert_eq!(w3.to.as_ref().unwrap().key(), "P1.1");
    assert_eq!(w3.cable.as_deref(), Some("C2"));
    assert!((w3.route_length_mm - diag).abs() < 1e-9);
    assert!((w3.cut_length_mm - 164.0).abs() < 1e-9);
}

#[test]
fn y_branch_example_auto_routes_still_make_45_degree_legs() {
    // Remove explicit routes and angles so every segment is a straight line
    // between anchors and the exit directions are derived from those routes.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/y-branch/harness.yaml");
    let raw = std::fs::read_to_string(&path).unwrap();
    let yaml = raw
        .lines()
        .filter(|line| {
            let t = line.trim_start();
            !t.starts_with("route:") && !t.starts_with("angle_deg:")
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!yaml.contains("route:"), "{yaml}");
    assert!(!yaml.contains("angle_deg:"), "{yaml}");
    let r = resolve_yaml(&yaml);
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    assert!(
        r.diagnostics.iter().all(|d| d.code == "I001"),
        "{:#?}",
        r.diagnostics
    );

    for cid in ["C1", "C2", "C3"] {
        assert_eq!(
            r.cables[cid].route_source,
            Some(RouteSource::BetweenAnchors),
            "{cid}"
        );
    }
    let diag = (80.0f64 * 80.0 + 80.0 * 80.0).sqrt();
    assert!((r.cables["C1"].route_length_mm - 120.0).abs() < 1e-9);
    assert!((r.cables["C2"].route_length_mm - diag).abs() < 1e-9);
    assert!((r.cables["C3"].route_length_mm - diag).abs() < 1e-9);
    assert!((r.cables["C2"].cut_length_mm - 164.0).abs() < 1e-9);
    assert!((r.cables["C3"].cut_length_mm - 164.0).abs() < 1e-9);
    let p1_dir = r.connectors["P1"].exit_dir.unwrap();
    let p2_dir = r.connectors["P2"].exit_dir.unwrap();
    assert!(p1_dir.distance(Point::from_angle_deg(-135.0)) < 1e-9);
    assert!(p2_dir.distance(Point::from_angle_deg(135.0)) < 1e-9);
}

#[test]
fn y_branch_bom_and_drawings_show_diagonal_branches() {
    let r = y_branch();
    let rows = bom_rows(&r);
    let splices: Vec<_> = rows.iter().filter(|b| b.category == "Splice").collect();
    assert_eq!(splices.len(), 1);
    assert_eq!(splices[0].qty, 2.0);
    assert_eq!(splices[0].unit, "ea");
    assert_eq!(splices[0].part, "splice-joint");
    assert!(splices[0].notes.contains("VBAT: W1, W3, W5"));
    assert!(splices[0].notes.contains("GND: W2, W4, W6"));
    let red = rows
        .iter()
        .find(|b| b.category == "Wire" && b.description.contains("red"))
        .unwrap();
    assert_eq!(red.qty, 3.0);
    assert_eq!(red.length_mm, Some(498.0));
    assert!(red.notes.contains("W1") && red.notes.contains("W3") && red.notes.contains("W5"));

    let sheets = build_sheets(&r);
    let names: Vec<&str> = sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "01-assembly",
            "02-cable-schedule",
            "pinout-j1",
            "pinout-p1",
            "pinout-p2",
            "03-wire-list",
            "04-bom",
        ]
    );
    let assembly = &sheets[0];
    // The sheet is translated into the drawing area, so check the diagonal
    // centerline by its displacement rather than by raw coordinates.
    let has_leg = |delta: Point| {
        assembly.entities.iter().any(|e| {
            matches!(
                e,
                Entity::Polyline { layer: Layer::Center, points, .. }
                    if points.len() == 2 && points[1].sub(points[0]).distance(delta) < 1e-9
            )
        })
    };
    assert!(
        has_leg(Point::new(80.0, 80.0)),
        "C2 diagonal centerline on assembly sheet"
    );
    assert!(
        has_leg(Point::new(80.0, -80.0)),
        "C3 diagonal centerline on assembly sheet"
    );
    let angled_label = |prefix: &str, want: f64| {
        assembly.entities.iter().any(|e| {
            matches!(
                e,
                Entity::Text { text, rotation_deg, .. }
                    if text.starts_with(prefix) && (rotation_deg - want).abs() < 1e-9
            )
        })
    };
    assert!(angled_label("C2  L=113.1  Ø8.0", 45.0));
    assert!(angled_label("C3  L=113.1  Ø8.0", -45.0));
    let has_note = assembly.entities.iter().any(|e| {
        matches!(
            e,
            Entity::Text { text, .. } if text.contains("Splice S1")
                && text.contains("joins W1, W2, W3, W4, W5, W6")
        )
    });
    assert!(has_note, "splice note on Y-branch assembly sheet");
}

#[test]
fn branch_bom_has_splice_joint_rows() {
    let r = branch();
    let rows = bom_rows(&r);
    let splices: Vec<_> = rows.iter().filter(|b| b.category == "Splice").collect();
    assert_eq!(splices.len(), 1);
    assert_eq!(splices[0].part, "splice-joint");
    assert_eq!(splices[0].qty, 2.0, "VBAT and GND joints");
    assert_eq!(splices[0].unit, "ea");
    assert_eq!(splices[0].mpn, "");
    assert_eq!(splices[0].unit_cost, None);
    assert!(splices[0].notes.contains("S1:"), "{}", splices[0].notes);
    assert!(
        splices[0].notes.contains("VBAT: W1, W3, W5"),
        "{}",
        splices[0].notes
    );
    assert!(
        splices[0].notes.contains("GND: W2, W4, W6"),
        "{}",
        splices[0].notes
    );

    // Wires are grouped by part and colour across all three cable segments.
    let wires: Vec<_> = rows.iter().filter(|b| b.category == "Wire").collect();
    assert_eq!(wires.len(), 2, "one red and one black wire row");
    let red = wires
        .iter()
        .find(|b| b.description.contains("red"))
        .unwrap();
    assert_eq!(red.qty, 3.0);
    assert_eq!(red.length_mm, Some(510.0));
    assert!(red.notes.contains("W1"), "{}", red.notes);
    assert!(red.notes.contains("W3"), "{}", red.notes);
    assert!(red.notes.contains("W5"), "{}", red.notes);

    let csv = bom_csv(&r);
    let line = csv
        .lines()
        .find(|l| l.contains("Splice,splice-joint"))
        .expect("splice BOM row");
    assert!(line.contains(",2,ea,,"), "{line}");
    assert!(line.contains("VBAT: W1, W3, W5; GND: W2, W4, W6"), "{line}");
}

#[test]
fn branch_drawings_include_splice_marker_and_notes() {
    let r = branch();
    let sheets = build_sheets(&r);
    let names: Vec<&str> = sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "01-assembly",
            "02-cable-schedule",
            "pinout-j1",
            "pinout-p1",
            "pinout-p2",
            "03-wire-list",
            "04-bom",
        ]
    );
    let assembly = &sheets[0];
    let has_marker = assembly.entities.iter().any(|e| {
        matches!(
            e,
            Entity::Circle { radius, .. } if (*radius - 3.2).abs() < 1e-9
        )
    });
    assert!(has_marker, "splice marker circle on assembly sheet");
    let has_label = assembly.entities.iter().any(|e| {
        matches!(
            e,
            Entity::Text { text, .. } if text.contains("S1 - Branch splice")
        )
    });
    assert!(has_label, "splice label text on assembly sheet");
    let has_note = assembly.entities.iter().any(|e| {
        matches!(
            e,
            Entity::Text { text, .. }
                if text.contains("Splice S1") && text.contains("joins W1, W2, W3, W4, W5, W6")
        )
    });
    assert!(has_note, "splice note on assembly sheet");
}

fn resolve_yaml(yaml: &str) -> Resolved {
    let project: Project = serde_yaml::from_str(yaml).expect("project parses");
    resolve(project, Library::embedded())
}

/// Clean base: J1 --C1-- S1, S1 --C2-- S2, S1 --C3-- P1, S2 --C4-- P2.
/// Four VBAT wires: W1 (J1 -> S1), W2 (S1 -> S2), W3 (S1 -> P1),
/// W4 (S2 -> P2). Both splices join at least two cables and two wires.
fn base_yaml() -> String {
    r#"
project: Branch Test
units: mm
defaults:
  end_allowance_mm: 25
  tolerance_mm: 5
  bend_radius_factor: 5
  fill_factor: 0.6
  round_up_mm: 1
nets:
  VBAT: { current_a: 0.8 }
connectors:
  J1:
    part: molex-43025-0200
    at: [0, 0]
    angle_deg: 0
  P1:
    part: molex-43020-0200
    at: [120, 100]
    angle_deg: 0
  P2:
    part: molex-43020-0200
    at: [200, 100]
    angle_deg: 0
splices:
  S1:
    at: [100, 0]
  S2:
    at: [100, 100]
cables:
  C1:
    from: J1
    to: S1
    route: [[0, 0], [100, 0]]
  C2:
    from: S1
    to: S2
    route: [[100, 0], [100, 100]]
  C3:
    from: S1
    to: P1
    route: [[100, 0], [120, 0], [120, 100]]
  C4:
    from: S2
    to: P2
    route: [[100, 100], [200, 100]]
wires:
  W1:
    net: VBAT
    from: J1.1
    to: S1
    wire: pvc-awg22
    color: red
  W2:
    net: VBAT
    from: S1
    to: S2
    wire: pvc-awg22
    color: red
  W3:
    net: VBAT
    from: S1
    to: P1.1
    wire: pvc-awg22
    color: red
  W4:
    net: VBAT
    from: S2
    to: P2.1
    wire: pvc-awg22
    color: red
"#
    .to_string()
}

#[test]
fn base_splice_project_is_clean_and_derives_missing_at() {
    let r = resolve_yaml(&base_yaml());
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    // Only unused-cavity infos remain (2-cavity connectors, one wire each).
    assert!(
        r.diagnostics.iter().all(|d| d.code == "I001"),
        "unexpected diagnostics: {:#?}",
        r.diagnostics
    );
    let derived = resolve_yaml(
        &base_yaml()
            .replace("  S1:\n    at: [100, 0]\n", "  S1: {}\n")
            .replace("  S2:\n    at: [100, 100]\n", "  S2: {}\n"),
    );
    assert_eq!(derived.error_count(), 0, "{:#?}", derived.diagnostics);
    assert_eq!(derived.splices["S1"].at, Some(Point::new(100.0, 0.0)));
    assert_eq!(derived.splices["S2"].at, Some(Point::new(100.0, 100.0)));
}

#[test]
fn e072_unknown_splice_endpoint() {
    // Wire endpoint names an undeclared splice.
    let yaml = base_yaml().replace(
        "    from: J1.1\n    to: S1\n    wire: pvc-awg22\n    color: red",
        "    from: J1.1\n    to: S9\n    wire: pvc-awg22\n    color: red",
    );
    let r = resolve_yaml(&yaml);
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E072" && d.message.contains("unknown splice 'S9'")),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn e073_splice_not_connected_to_enough_cables() {
    // Remove C4 and W4: S2 has only one cable (C2).
    let yaml = base_yaml()
        .replace("  C4:\n    from: S2\n    to: P2\n    route: [[100, 100], [200, 100]]\n", "")
        .replace("  W4:\n    net: VBAT\n    from: S2\n    to: P2.1\n    wire: pvc-awg22\n    color: red\n", "");
    let r = resolve_yaml(&yaml);
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E073" && d.message.contains("only one cable")),
        "{:#?}",
        r.diagnostics
    );

    // Remove C2, C4, W2 and W4: S2 has no cables at all.
    let yaml = base_yaml()
        .replace("  C2:\n    from: S1\n    to: S2\n    route: [[100, 0], [100, 100]]\n", "")
        .replace("  C4:\n    from: S2\n    to: P2\n    route: [[100, 100], [200, 100]]\n", "")
        .replace("  W2:\n    net: VBAT\n    from: S1\n    to: S2\n    wire: pvc-awg22\n    color: red\n", "")
        .replace("  W4:\n    net: VBAT\n    from: S2\n    to: P2.1\n    wire: pvc-awg22\n    color: red\n", "");
    let r = resolve_yaml(&yaml);
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E073" && d.message.contains("S2 is not connected to any cable")),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn e073_splice_id_conflicts_with_connector() {
    let yaml = base_yaml().replace("  S1:\n    at: [100, 0]", "  J1:\n    at: [100, 0]");
    let r = resolve_yaml(&yaml);
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E073" && d.message.contains("conflicts with a connector id")),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn e044_splice_anchor_mismatch() {
    let yaml = base_yaml().replace("  S1:\n    at: [100, 0]", "  S1:\n    at: [90, 0]");
    let r = resolve_yaml(&yaml);
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E044" && d.message.contains("splice S1")),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn w012_splice_without_join_warns() {
    // Remove W2 and W4: S2 has no wire endpoints at all.
    let yaml = base_yaml()
        .replace("  W2:\n    net: VBAT\n    from: S1\n    to: S2\n    wire: pvc-awg22\n    color: red\n", "")
        .replace("  W4:\n    net: VBAT\n    from: S2\n    to: P2.1\n    wire: pvc-awg22\n    color: red\n", "");
    let r = resolve_yaml(&yaml);
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "W012" && d.message.contains("no wire endpoints")),
        "{:#?}",
        r.diagnostics
    );

    // Put W2 on its own net GND: S1 and S2 each have a single GND wire.
    let single = base_yaml().replace(
        "  W2:\n    net: VBAT\n    from: S1\n    to: S2\n    wire: pvc-awg22\n    color: red",
        "  W2:\n    net: GND\n    from: S1\n    to: S2\n    wire: pvc-awg22\n    color: black",
    );
    let r = resolve_yaml(&single);
    let w012: Vec<_> = r
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning && d.code == "W012")
        .collect();
    assert_eq!(w012.len(), 3, "{w012:#?}");
    assert!(
        w012.iter()
            .any(|d| d.message.contains("joins only one wire (W2)")),
        "{w012:#?}"
    );
}

#[test]
fn e040_wire_at_splice_needs_matching_cable() {
    // Keep W3 (S1 -> P1.1) but remove the cable between S1 and P1.
    let yaml = base_yaml().replace(
        "  C3:\n    from: S1\n    to: P1\n    route: [[100, 0], [120, 0], [120, 100]]\n",
        "",
    );
    let r = resolve_yaml(&yaml);
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E040" && d.message.contains("S1 to P1.1")),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn splice_to_splice_wire_and_multicore_cable_at_splice() {
    // W2 runs S1 -> S2 in cable C2: a valid branch interconnect.
    let r = resolve_yaml(&base_yaml());
    let w2 = &r.wires["W2"];
    assert!(w2.from.as_ref().unwrap().is_splice);
    assert!(w2.to.as_ref().unwrap().is_splice);
    assert_eq!(w2.from.as_ref().unwrap().key(), "S1");
    assert_eq!(w2.to.as_ref().unwrap().key(), "S2");
    assert_eq!(w2.cable.as_deref(), Some("C2"));
    assert!((w2.cut_length_mm - 150.0).abs() < 1e-9);
}
