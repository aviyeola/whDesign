//! Tests for source-level edits: patched YAML stays parseable and comments /
//! untouched fields survive; resolved geometry and cut lengths follow the edit.

use std::path::{Path, PathBuf};

use harness_core::edit::{apply_edit, parse_project_yaml, EditOp, NodeKind};
use harness_core::geometry::Point;
use harness_core::library::Library;
use harness_core::model::Project;
use harness_core::resolve::{resolve, Resolved, RouteSource};

fn example(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
        .join("harness.yaml");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn library() -> Library {
    Library::embedded()
}

fn resolve_yaml(yaml: &str) -> Resolved {
    let project: Project = parse_project_yaml(yaml).expect("patched YAML parses");
    resolve(project, library())
}

fn apply_ok(yaml: &str, op: EditOp) -> String {
    let out = apply_edit(yaml, &op, &library()).expect("edit should apply");
    let r = resolve_yaml(&out.yaml);
    assert_eq!(
        r.error_count(),
        0,
        "patched YAML should resolve cleanly: {:#?}",
        r.diagnostics
    );
    out.yaml
}

#[test]
fn resize_explicit_route_moves_to_node_and_syncs_cut_length() {
    let yaml = example("demo");
    let out = apply_edit(
        &yaml,
        &EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: Some(270.0),
            by_mm: None,
        },
        &library(),
    )
    .unwrap();
    assert_eq!(out.action, "resize_cable");
    assert_eq!(out.id, "C1");
    assert!(
        out.summary.contains("from 200.0 to 270.0 mm"),
        "{}",
        out.summary
    );
    assert!(
        out.yaml.contains("route: [[0, 0], [140, 0], [140, 130]]"),
        "{}",
        out.yaml
    );
    assert!(out.yaml.contains("at: [140, 130]"), "{}", out.yaml);
    // Header and inline route comments survive the field patches.
    assert!(
        out.yaml.starts_with("# Demo point-to-point harness"),
        "{}",
        out.yaml
    );
    assert!(
        out.yaml
            .contains("    # L-shaped route: 140 mm along +X, then 60 mm along +Y."),
        "{}",
        out.yaml
    );
    assert!(
        out.yaml.contains("notes:\n  - Confirm connector"),
        "{}",
        out.yaml
    );

    let r = resolve_yaml(&out.yaml);
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    let c = &r.cables["C1"];
    assert!(
        (c.route_length_mm - 270.0).abs() < 1e-6,
        "{}",
        c.route_length_mm
    );
    assert!(
        (c.cut_length_mm - 320.0).abs() < 1e-6,
        "{}",
        c.cut_length_mm
    );
    assert_eq!(c.path.last().map(|p| p.pair()), Some([140.0, 130.0]));
    let p1 = &r.connectors["P1"];
    assert_eq!(p1.at.map(|p| p.pair()), Some([140.0, 130.0]));
    for w in r.wires.values() {
        assert!(
            (w.cut_length_mm - 320.0).abs() < 1e-6,
            "{}: {}",
            w.id,
            w.cut_length_mm
        );
    }
}

#[test]
fn resize_by_delta_shrinks_last_leg() {
    let yaml = example("demo");
    let out = apply_ok(
        &yaml,
        EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: None,
            by_mm: Some(-30.0),
        },
    );
    assert!(
        out.contains("route: [[0, 0], [140, 0], [140, 30]]"),
        "{out}"
    );
    let r = resolve_yaml(&out);
    assert!((r.cables["C1"].route_length_mm - 170.0).abs() < 1e-6);
    assert!((r.cables["C1"].cut_length_mm - 220.0).abs() < 1e-6);
}

#[test]
fn resize_refuses_when_last_leg_would_collapse() {
    let yaml = example("demo");
    let err = apply_edit(
        &yaml,
        &EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: Some(140.0),
            by_mm: None,
        },
        &library(),
    )
    .unwrap_err();
    assert!(err.contains("minimum route length 140.0 mm"), "{err}");
    let err = apply_edit(
        &yaml,
        &EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: Some(50.0),
            by_mm: None,
        },
        &library(),
    )
    .unwrap_err();
    assert!(err.contains("cannot resize cable 'C1'"), "{err}");
}

#[test]
fn reject_bad_targets_and_unknown_ids() {
    let yaml = example("demo");
    for target in [0.0, -10.0, f64::NAN] {
        let err = apply_edit(
            &yaml,
            &EditOp::ResizeCable {
                id: "C1".into(),
                length_mm: Some(target),
                by_mm: None,
            },
            &library(),
        )
        .unwrap_err();
        assert!(err.contains("positive"), "{err}");
    }
    let err = apply_edit(
        &yaml,
        &EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: Some(200.0),
            by_mm: Some(5.0),
        },
        &library(),
    )
    .unwrap_err();
    assert!(err.contains("exactly one"), "{err}");
    let err = apply_edit(
        &yaml,
        &EditOp::MoveNode {
            kind: NodeKind::Connector,
            id: "Z9".into(),
            to: Some([1.0, 2.0]),
            by: None,
        },
        &library(),
    )
    .unwrap_err();
    assert!(err.contains("unknown connector 'Z9'"), "{err}");
    let err = apply_edit(
        &yaml,
        &EditOp::SetRoute {
            id: "NOPE".into(),
            route: vec![[0.0, 0.0], [1.0, 0.0]],
        },
        &library(),
    )
    .unwrap_err();
    assert!(err.contains("unknown cable 'NOPE'"), "{err}");
}

#[test]
fn move_connector_by_offset_moves_attached_route_end() {
    let yaml = example("demo");
    let out = apply_ok(
        &yaml,
        EditOp::MoveNode {
            kind: NodeKind::Connector,
            id: "P1".into(),
            to: None,
            by: Some([10.0, -20.0]),
        },
    );
    assert!(out.contains("at: [150, 40]"), "{out}");
    assert!(
        out.contains("route: [[0, 0], [140, 0], [150, 40]]"),
        "{out}"
    );
    assert!(
        out.contains("    # L-shaped route: 140 mm along +X, then 60 mm along +Y."),
        "{out}"
    );
    let r = resolve_yaml(&out);
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    let expected = 140.0 + (10.0f64.powi(2) + 40.0f64.powi(2)).sqrt();
    assert!((r.cables["C1"].route_length_mm - expected).abs() < 1e-6);
    assert_eq!(r.connectors["P1"].at.map(|p| p.pair()), Some([150.0, 40.0]));
}

#[test]
fn move_splice_updates_every_attached_branch_route() {
    let yaml = example("branch");
    let out = apply_ok(
        &yaml,
        EditOp::MoveNode {
            kind: NodeKind::Splice,
            id: "S1".into(),
            to: None,
            by: Some([10.0, 20.0]),
        },
    );
    assert!(out.contains("at: [130, 20]"), "{out}");
    assert!(out.contains("route: [[0, 0], [130, 20]]"), "{out}");
    assert!(out.contains("route: [[130, 20], [120, 100]]"), "{out}");
    assert!(out.contains("route: [[130, 20], [260, 0]]"), "{out}");
    assert!(out.contains("  # Trunk leg (C1)"), "{out}");
    let r = resolve_yaml(&out);
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    let s = &r.splices["S1"];
    assert_eq!(s.at.map(|p| p.pair()), Some([130.0, 20.0]));
    for cid in ["C1", "C2", "C3"] {
        let c = &r.cables[cid];
        assert!(
            c.path.first().map(|p| p.pair()) == Some([130.0, 20.0])
                || c.path.last().map(|p| p.pair()) == Some([130.0, 20.0]),
            "{cid}"
        );
    }
    assert!(r.cables["C1"].path.last().map(|p| p.pair()) == Some([130.0, 20.0]));
    assert!(r.cables["C2"].path.first().map(|p| p.pair()) == Some([130.0, 20.0]));
    assert!(r.cables["C3"].path.first().map(|p| p.pair()) == Some([130.0, 20.0]));
}

#[test]
fn resize_y_branch_diagonal_leg_follows_its_45_degree_direction() {
    let yaml = example("y-branch");
    let out = apply_ok(
        &yaml,
        EditOp::ResizeCable {
            id: "C2".into(),
            length_mm: Some(127.279),
            by_mm: None,
        },
    );
    assert!(out.contains("at: [210, 90]"), "{out}");
    assert!(out.contains("route: [[120, 0], [210, 90]]"), "{out}");
    assert!(
        out.contains("    # 45-degree branch: +80 mm in X and +80 mm in Y (route 113.137 mm)."),
        "{out}"
    );
    assert!(out.contains("# Y-branch harness:"), "{out}");
    let r = resolve_yaml(&out);
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    let c = &r.cables["C2"];
    let diag = (90.0f64 * 90.0 + 90.0 * 90.0).sqrt();
    assert!((c.route_length_mm - diag).abs() < 1e-9);
    assert!((c.cut_length_mm - 178.0).abs() < 1e-6);
    assert_eq!(
        c.path,
        vec![Point::new(120.0, 0.0), Point::new(210.0, 90.0)]
    );
    assert!(
        (c.path[1].sub(c.path[0]).angle_deg() - 45.0).abs() < 1e-9,
        "diagonal leg should stay at 45 degrees"
    );
    assert_eq!(r.connectors["P1"].at.map(|p| p.pair()), Some([210.0, 90.0]));
    assert_eq!(
        r.connectors["P2"].at.map(|p| p.pair()),
        Some([200.0, -80.0])
    );
    assert!(
        (r.cables["C3"].route_length_mm - (80.0f64 * 80.0 + 80.0 * 80.0).sqrt()).abs() < 1e-9,
        "unrelated branch C3 should not change"
    );
}

#[test]
fn move_y_branch_splice_updates_all_three_legs() {
    let yaml = example("y-branch");
    // Slide the splice 20 mm along the trunk: the trunk shortens to 140 mm and
    // both branch routes are re-anchored to the moved splice (60, +/-80 legs).
    let out = apply_ok(
        &yaml,
        EditOp::MoveNode {
            kind: NodeKind::Splice,
            id: "S1".into(),
            to: None,
            by: Some([20.0, 0.0]),
        },
    );
    assert!(out.contains("at: [140, 0]"), "{out}");
    assert!(out.contains("route: [[0, 0], [140, 0]]"), "{out}");
    assert!(out.contains("route: [[140, 0], [200, 80]]"), "{out}");
    assert!(out.contains("route: [[140, 0], [200, -80]]"), "{out}");
    let r = resolve_yaml(&out);
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    let branch = (60.0f64 * 60.0 + 80.0 * 80.0).sqrt();
    assert!((r.cables["C1"].route_length_mm - 140.0).abs() < 1e-9);
    assert!((r.cables["C2"].route_length_mm - branch).abs() < 1e-9);
    assert!((r.cables["C3"].route_length_mm - branch).abs() < 1e-9);
    assert!((r.cables["C2"].cut_length_mm - 150.0).abs() < 1e-6);
    assert!((r.cables["C3"].cut_length_mm - 150.0).abs() < 1e-6);
    let ang = (80.0f64).atan2(60.0).to_degrees();
    assert!(
        (r.cables["C2"].path[1]
            .sub(r.cables["C2"].path[0])
            .angle_deg()
            - ang)
            .abs()
            < 1e-9
    );
    assert!(
        (r.cables["C3"].path[1]
            .sub(r.cables["C3"].path[0])
            .angle_deg()
            + ang)
            .abs()
            < 1e-9
    );
    assert!(r.cables["C2"].path.first().map(|p| p.pair()) == Some([140.0, 0.0]));
    assert!(r.cables["C3"].path.first().map(|p| p.pair()) == Some([140.0, 0.0]));
}

#[test]
fn auto_route_between_anchors_resize_moves_node_and_syncs_length_mm() {
    let demo = example("demo");
    let mut yaml = demo.replace("at: [140, 60]", "at: [200, 0]");
    yaml = yaml.replace(
        "    # L-shaped route: 140 mm along +X, then 60 mm along +Y.\n    route: [[0, 0], [140, 0], [140, 60]]",
        "    length_mm: 200",
    );
    assert!(yaml.contains("length_mm: 200"), "{yaml}");
    let before = resolve_yaml(&yaml);
    assert_eq!(before.error_count(), 0, "{:#?}", before.diagnostics);
    assert_eq!(
        before.cables["C1"].route_source,
        Some(RouteSource::BetweenAnchors)
    );

    let out = apply_ok(
        &yaml,
        EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: Some(260.0),
            by_mm: None,
        },
    );
    assert!(out.contains("at: [260, 0]"), "{out}");
    assert!(out.contains("length_mm: 260"), "{out}");
    assert!(
        !out.contains("route:"),
        "auto route should stay implicit:\n{out}"
    );
    let r = resolve_yaml(&out);
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    assert_eq!(
        r.cables["C1"].route_source,
        Some(RouteSource::BetweenAnchors)
    );
    assert!((r.cables["C1"].route_length_mm - 260.0).abs() < 1e-6);
    assert!((r.cables["C1"].cut_length_mm - 310.0).abs() < 1e-6);
}

#[test]
fn length_only_cable_resizes_its_declared_length() {
    let demo = example("demo");
    // Remove connector positions and the explicit route so the cable is
    // defined only by `length_mm`.
    let yaml = demo
        .replace("    at: [0, 0]\n", "")
        .replace("    at: [140, 60]\n", "")
        .replace(
            "    # L-shaped route: 140 mm along +X, then 60 mm along +Y.\n    route: [[0, 0], [140, 0], [140, 60]]",
            "    length_mm: 200",
        );
    let before = resolve_yaml(&yaml);
    assert_eq!(before.error_count(), 0, "{:#?}", before.diagnostics);
    assert_eq!(
        before.cables["C1"].route_source,
        Some(RouteSource::FromLength)
    );

    let out = apply_ok(
        &yaml,
        EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: Some(150.0),
            by_mm: None,
        },
    );
    assert!(out.contains("length_mm: 150"), "{out}");
    let r = resolve_yaml(&out);
    assert_eq!(r.cables["C1"].route_source, Some(RouteSource::FromLength));
    assert!((r.cables["C1"].route_length_mm - 150.0).abs() < 1e-6);
    assert!((r.cables["C1"].cut_length_mm - 200.0).abs() < 1e-6);
}

#[test]
fn move_node_inserts_missing_at_field() {
    let demo = example("demo");
    let yaml = demo.replace("    at: [140, 60]\n", "");
    let before = resolve_yaml(&yaml);
    assert_eq!(before.error_count(), 0, "{:#?}", before.diagnostics);
    let out = apply_ok(
        &yaml,
        EditOp::MoveNode {
            kind: NodeKind::Connector,
            id: "P1".into(),
            to: Some([150.0, 80.0]),
            by: None,
        },
    );
    assert!(out.contains("    at: [150, 80]"), "{out}");
    assert!(
        out.contains("route: [[0, 0], [140, 0], [150, 80]]"),
        "{out}"
    );
    let r = resolve_yaml(&out);
    assert_eq!(r.connectors["P1"].at.map(|p| p.pair()), Some([150.0, 80.0]));
}

#[test]
fn set_route_replaces_waypoints_and_syncs_existing_length() {
    let demo = example("demo");
    let yaml = demo.replace(
        "    route: [[0, 0], [140, 0], [140, 60]]",
        "    route: [[0, 0], [140, 0], [140, 60]]\n    length_mm: 200",
    );
    let before = resolve_yaml(&yaml);
    assert_eq!(before.error_count(), 0, "{:#?}", before.diagnostics);
    let out = apply_ok(
        &yaml,
        EditOp::SetRoute {
            id: "C1".into(),
            route: vec![[0.0, 0.0], [100.0, 0.0], [140.0, 60.0]],
        },
    );
    assert!(
        out.contains("route: [[0, 0], [100, 0], [140, 60]]"),
        "{out}"
    );
    let expected = 100.0 + (40.0f64.powi(2) + 60.0f64.powi(2)).sqrt();
    let rounded = (expected * 1000.0).round() / 1000.0;
    assert!(out.contains(&format!("length_mm: {rounded}")), "{out}");
    let r = resolve_yaml(&out);
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    assert!((r.cables["C1"].route_length_mm - expected).abs() < 1e-6);
    assert_eq!(r.connectors["P1"].at.map(|p| p.pair()), Some([140.0, 60.0]));
}

#[test]
fn set_route_with_mismatched_endpoints_fails_validation() {
    let yaml = example("demo");
    let out = apply_edit(
        &yaml,
        &EditOp::SetRoute {
            id: "C1".into(),
            route: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]],
        },
        &library(),
    )
    .expect("core patcher returns the candidate YAML");
    let r = resolve_yaml(&out.yaml);
    assert!(r.error_count() > 0);
    assert!(
        r.diagnostics.iter().any(|d| d.code == "E044"),
        "{:#?}",
        r.diagnostics
    );
    // Node positions were not moved.
    assert!(out.yaml.contains("at: [140, 60]"), "{}", out.yaml);
}

#[test]
fn block_style_fields_are_patched_and_comments_preserved() {
    let demo = example("demo");
    let yaml = demo
        .replace("    at: [140, 60]", "    at:\n      - 140\n      - 60")
        .replace(
            "    route: [[0, 0], [140, 0], [140, 60]]",
            "    route:\n      - [0, 0]\n      - [140, 0]\n      - [140, 60]",
        );
    let before = resolve_yaml(&yaml);
    assert_eq!(before.error_count(), 0, "{:#?}", before.diagnostics);
    let out = apply_ok(
        &yaml,
        EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: Some(270.0),
            by_mm: None,
        },
    );
    assert!(out.contains("    at: [140, 130]"), "{out}");
    assert!(
        out.contains("    route: [[0, 0], [140, 0], [140, 130]]"),
        "{out}"
    );
    assert!(!out.contains("      - [140, 60]"), "{out}");
    assert!(out.contains("# Demo point-to-point harness"), "{out}");
    let r = resolve_yaml(&out);
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    assert!((r.cables["C1"].route_length_mm - 270.0).abs() < 1e-6);
}

#[test]
fn inline_comments_on_changed_fields_are_preserved() {
    let yaml = example("demo")
        .replace(
            "    at: [140, 60]",
            "    at: [140, 60]  # mounted at panel edge",
        )
        .replace(
            "    route: [[0, 0], [140, 0], [140, 60]]",
            "    route: [[0, 0], [140, 0], [140, 60]]  # route comment",
        );
    let out = apply_ok(
        &yaml,
        EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: Some(270.0),
            by_mm: None,
        },
    );
    assert!(
        out.contains("at: [140, 130]  # mounted at panel edge"),
        "{out}"
    );
    assert!(
        out.contains("route: [[0, 0], [140, 0], [140, 130]]  # route comment"),
        "{out}"
    );
}

#[test]
fn edit_refuses_project_that_already_has_errors() {
    let yaml = example("demo").replace("part: molex-43025-0400", "part: nope");
    let err = apply_edit(
        &yaml,
        &EditOp::ResizeCable {
            id: "C1".into(),
            length_mm: Some(270.0),
            by_mm: None,
        },
        &library(),
    )
    .unwrap_err();
    assert!(err.contains("project has errors"), "{err}");
}
