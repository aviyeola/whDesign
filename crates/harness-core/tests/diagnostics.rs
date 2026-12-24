//! Diagnostic-path tests: each case mutates a clean base project and asserts
//! the expected error/warning code is reported.

use harness_core::library::Library;
use harness_core::model::{Project, Severity};
use harness_core::resolve::{resolve, Resolved};

fn base_yaml() -> String {
    r#"
project: Diagnostic Test
revision: T
units: mm
defaults:
  end_allowance_mm: 25
  tolerance_mm: 5
  bend_radius_factor: 5
  fill_factor: 0.6
  round_up_mm: 1
nets:
  VBAT:
    current_a: 0.8
  GND:
    current_a: 0.8
  CAN_H:
    voltage_v: 5
  CAN_L:
    voltage_v: 5
connectors:
  J1:
    part: molex-43025-0400
    at: [0, 0]
    angle_deg: 0
  P1:
    part: molex-43020-0400
    at: [140, 60]
    angle_deg: -90
cables:
  C1:
    from: J1
    to: P1
    covering: braided-sleeve-8
    route: [[0, 0], [140, 0], [140, 60]]
wires:
  W1:
    net: VBAT
    from: J1.1
    to: P1.1
    wire: pvc-awg22
    color: red
  W2:
    net: GND
    from: J1.2
    to: P1.2
    wire: pvc-awg22
    color: black
  W3:
    net: CAN_H
    from: J1.3
    to: P1.3
    wire: pvc-awg22
    color: white
  W4:
    net: CAN_L
    from: J1.4
    to: P1.4
    wire: pvc-awg22
    color: blue
"#
    .to_string()
}

fn resolve_yaml(yaml: &str) -> Resolved {
    let project: Project = serde_yaml::from_str(yaml).expect("test project parses");
    resolve(project, Library::embedded())
}

fn codes(r: &Resolved) -> Vec<String> {
    r.diagnostics.iter().map(|d| d.code.clone()).collect()
}

#[track_caller]
fn assert_has(r: &Resolved, code: &str) {
    assert!(
        r.diagnostics.iter().any(|d| d.code == code),
        "expected {code}, got {:?}",
        r.diagnostics
            .iter()
            .map(|d| format!("{} {}", d.code, d.message))
            .collect::<Vec<_>>()
    );
}

fn count_severity(r: &Resolved, s: Severity) -> usize {
    r.diagnostics.iter().filter(|d| d.severity == s).count()
}

#[test]
fn base_project_is_clean() {
    let r = resolve_yaml(&base_yaml());
    assert_eq!(r.diagnostics.len(), 0, "{:#?}", r.diagnostics);
    assert_eq!(r.error_count(), 0);
}

#[test]
fn e010_unknown_connector_part() {
    let yaml = base_yaml().replace("part: molex-43025-0400", "part: molex-nope-0400");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E010");
}

#[test]
fn e011_unknown_wire_type() {
    let yaml = base_yaml().replace(
        "wire: pvc-awg22\n    color: red",
        "wire: pvc-awg99\n    color: red",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E011");
}

#[test]
fn e012_unknown_covering() {
    let yaml = base_yaml().replace("covering: braided-sleeve-8", "covering: braided-sleeve-99");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E012");
}

#[test]
fn e017_unknown_label_part() {
    let wire = base_yaml().replace(
        "  W1:\n    net: VBAT",
        "  W1:\n    label_part: label-nope\n    net: VBAT",
    );
    let r = resolve_yaml(&wire);
    assert_has(&r, "E017");

    let cable = base_yaml().replace(
        "    covering: braided-sleeve-8",
        "    covering: braided-sleeve-8\n    label_part: label-nope",
    );
    let r = resolve_yaml(&cable);
    assert_has(&r, "E017");
}

#[test]
fn e018_unknown_cable_part() {
    let yaml = base_yaml().replace(
        "    covering: braided-sleeve-8\n",
        "    covering: braided-sleeve-8\n    part: multicore-nope\n",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E018");
}

#[test]
fn e067_core_on_non_part_cable() {
    let yaml = base_yaml().replace(
        "    wire: pvc-awg22\n    color: red",
        "    wire: pvc-awg22\n    core: 1\n    color: red",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E067");
}

#[test]
fn e068_missing_core_for_multicore_cable() {
    let yaml = base_yaml().replace(
        "    covering: braided-sleeve-8\n",
        "    covering: braided-sleeve-8\n    part: multicore-4x22-shielded\n",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E068");
}

#[test]
fn e014_bad_defaults() {
    let yaml = base_yaml().replace("fill_factor: 0.6", "fill_factor: 1.5");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E014");
}

#[test]
fn e015_unsupported_units() {
    let yaml = base_yaml().replace("units: mm", "units: inch");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E015");
}

#[test]
fn e020_malformed_endpoint() {
    let yaml = base_yaml().replace("from: J1.1", "from: J1");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E020");
}

#[test]
fn e021_unknown_connector_in_wire() {
    let yaml = base_yaml().replace("from: J1.1", "from: J9.1");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E021");
}

#[test]
fn e022_unknown_cavity() {
    let yaml = base_yaml().replace("to: P1.4", "to: P1.9");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E022");
}

#[test]
fn e023_duplicate_cavity() {
    let yaml = base_yaml().replace("to: P1.4", "to: P1.1");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E023");
}

#[test]
fn e030_unknown_mate() {
    let yaml = base_yaml().replace(
        "    part: molex-43025-0400\n    at: [0, 0]",
        "    part: molex-43025-0400\n    mate: P9\n    at: [0, 0]",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E030");
}

#[test]
fn e040_wire_cable_mismatch() {
    // Explicit cable does not contain this wire's connectors.
    let yaml = base_yaml().replace(
        "from: J1.1\n    to: P1.1\n    wire: pvc-awg22\n    color: red",
        "cable: C2\n    from: J1.1\n    to: P1.1\n    wire: pvc-awg22\n    color: red",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E040");
}

#[test]
fn e043_bad_route() {
    let yaml = base_yaml().replace("route: [[0, 0], [140, 0], [140, 60]]", "route: [[0, 0]]");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E043");
}

#[test]
fn e044_anchor_mismatch() {
    let yaml = base_yaml().replace("at: [0, 0]", "at: [5, 5]");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E044");
}

#[test]
fn e050_wire_gauge_not_accepted() {
    let yaml = base_yaml().replace(
        "wire: pvc-awg22\n    color: red",
        "wire: pvc-awg18\n    color: red",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E050");
}

#[test]
fn e052_color_not_offered() {
    let yaml = base_yaml().replace("color: red", "color: purple");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E052");
}

#[test]
fn e053_wire_overcurrent() {
    let yaml = base_yaml().replace("  VBAT:\n    current_a: 0.8", "  VBAT:\n    current_a: 8.0");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E053");
}

#[test]
fn e060_covering_too_small() {
    let yaml = base_yaml().replace("covering: braided-sleeve-8", "covering: braided-sleeve-4");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E060");
}

#[test]
fn w006_covering_nearly_full() {
    // With fill 0.45 the 4-wire bundle is 4.77 mm OD: it fits braided-sleeve-6
    // (ID 5.0 mm) but uses over 90% of it.
    let yaml = base_yaml()
        .replace("covering: braided-sleeve-8", "covering: braided-sleeve-6")
        .replace("fill_factor: 0.6", "fill_factor: 0.45");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "W006");
}

#[test]
fn e061_tight_bend() {
    // 90° corner 20 mm from the start: max fillet radius 20 mm < required 24 mm.
    let yaml = base_yaml()
        .replace("at: [140, 60]", "at: [20, 60]")
        .replace(
            "route: [[0, 0], [140, 0], [140, 60]]",
            "route: [[0, 0], [20, 0], [20, 60]]",
        );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E061");
    let d = r.diagnostics.iter().find(|d| d.code == "E061").unwrap();
    assert!(d.message.contains("20.0 mm"), "{}", d.message);
    assert!(d.message.contains("24.0 mm"), "{}", d.message);
}

#[test]
fn e071_length_does_not_match_route() {
    let yaml = base_yaml().replace(
        "    covering: braided-sleeve-8",
        "    covering: braided-sleeve-8\n    length_mm: 300",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E071");
}

#[test]
fn e090_no_wires() {
    let yaml = r#"
project: Empty
connectors:
  J1:
    part: molex-43025-0400
    at: [0, 0]
wires: {}
"#;
    let r = resolve_yaml(yaml);
    assert_has(&r, "E090");
}

#[test]
fn w004_short_cut_length() {
    let yaml = base_yaml()
        .replace("end_allowance_mm: 25", "end_allowance_mm: 10")
        .replace("at: [140, 60]", "at: [10, 0]")
        .replace(
            "route: [[0, 0], [140, 0], [140, 60]]",
            "route: [[0, 0], [10, 0]]",
        );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "W004");
    let w = &r.wires["W1"];
    assert!((w.route_length_mm - 10.0).abs() < 1e-9);
    assert!((w.cut_length_mm - 30.0).abs() < 1e-9);
}

#[test]
fn w008_undeclared_net() {
    let yaml = base_yaml().replace("net: VBAT", "net: MYSTERY");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "W008");
}

#[test]
fn i002_uncovered_multiwire_cable() {
    let yaml = base_yaml().replace("    covering: braided-sleeve-8\n", "");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "I002");
}

#[test]
fn warnings_do_not_count_as_errors() {
    let yaml = base_yaml()
        .replace("covering: braided-sleeve-8", "covering: braided-sleeve-6")
        .replace("fill_factor: 0.6", "fill_factor: 0.45");
    let r = resolve_yaml(&yaml);
    assert_eq!(r.error_count(), 0);
    assert!(count_severity(&r, Severity::Warning) >= 1);
    assert!(codes(&r).contains(&"W006".to_string()));
}

// ---------------------------------------------------------------- twists, shield, drain

/// Insert extra lines (already indented) into cable C1 before its route.
fn with_cable_lines(extra: &str) -> String {
    base_yaml().replace(
        "    covering: braided-sleeve-8\n    route: [[0, 0], [140, 0], [140, 60]]",
        &format!("    covering: braided-sleeve-8\n{extra}    route: [[0, 0], [140, 0], [140, 60]]"),
    )
}

#[test]
fn e014_bad_twist_lay_factor() {
    let yaml = base_yaml().replace(
        "  round_up_mm: 1",
        "  round_up_mm: 1\n  twist_lay_factor: 0",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E014");
}

#[test]
fn e016_unknown_shield() {
    let r = resolve_yaml(&with_cable_lines("    shield: shield-nope-100\n"));
    assert_has(&r, "E016");
}

#[test]
fn e062_twist_unknown_wire() {
    let r = resolve_yaml(&with_cable_lines("    twists:\n      CAN: [W3, W9]\n"));
    assert_has(&r, "E062");
}

#[test]
fn e063_twist_needs_two_wires() {
    let r = resolve_yaml(&with_cable_lines("    twists:\n      CAN: [W3]\n"));
    assert_has(&r, "E063");
}

#[test]
fn e063_twist_lay_must_be_positive() {
    let r = resolve_yaml(&with_cable_lines(
        "    twists:\n      CAN:\n        wires: [W3, W4]\n        lay_mm: 0\n",
    ));
    assert_has(&r, "E063");
}

#[test]
fn e064_wire_in_two_twist_groups() {
    let r = resolve_yaml(&with_cable_lines(
        "    twists:\n      CAN: [W3, W4]\n      OTHER: [W4, W1]\n",
    ));
    assert_has(&r, "E064");
}

#[test]
fn e065_unknown_drain() {
    let r = resolve_yaml(&with_cable_lines(
        "    shield: shield-braid-85\n    drain: W9\n",
    ));
    assert_has(&r, "E065");
}

#[test]
fn e066_drain_in_twist_group() {
    let r = resolve_yaml(&with_cable_lines(
        "    shield: shield-braid-85\n    drain: W3\n    twists:\n      CAN: [W3, W4]\n",
    ));
    assert_has(&r, "E066");
}

#[test]
fn w009_tight_twist_lay_warns_and_scales_length() {
    let yaml =
        with_cable_lines("    twists:\n      CAN:\n        wires: [W3, W4]\n        lay_mm: 4\n");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "W009");
    assert_eq!(r.error_count(), 0);
    let factor = (1.0 + (std::f64::consts::PI * 1.6 / 4.0).powi(2)).sqrt();
    let w3 = &r.wires["W3"];
    assert!((w3.twist_factor - factor).abs() < 1e-9);
    assert!((w3.developed_length_mm - 200.0 * factor).abs() < 1e-6);
    assert!((w3.cut_length_mm - (200.0 * factor + 50.0).ceil()).abs() < 1e-9);
}

// ---------------------------------------------------------------- splices

fn splice_yaml() -> String {
    r#"
project: Splice Diagnostic Test
units: mm
nets:
  VBAT: { current_a: 0.8 }
connectors:
  J1:
    part: molex-43025-0200
    at: [0, 0]
  P1:
    part: molex-43020-0200
    at: [100, 80]
  P2:
    part: molex-43020-0200
    at: [180, 80]
splices:
  S1:
    at: [100, 0]
cables:
  C1:
    from: J1
    to: S1
    route: [[0, 0], [100, 0]]
  C2:
    from: S1
    to: P1
    route: [[100, 0], [100, 80]]
  C3:
    from: S1
    to: P2
    route: [[100, 0], [180, 0], [180, 80]]
wires:
  W1:
    net: VBAT
    from: J1.1
    to: S1
    wire: pvc-awg22
  W2:
    net: VBAT
    from: S1
    to: P1.1
    wire: pvc-awg22
  W3:
    net: VBAT
    from: S1
    to: P2.1
    wire: pvc-awg22
"#
    .to_string()
}

#[test]
fn splice_fixture_is_clean() {
    let r = resolve_yaml(&splice_yaml());
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    assert!(
        !r.diagnostics.iter().any(|d| d.code == "W012"),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn e072_unknown_splice_endpoint() {
    let yaml = splice_yaml().replace(
        "    from: S1\n    to: P1.1\n    wire: pvc-awg22",
        "    from: S9\n    to: P1.1\n    wire: pvc-awg22",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E072");
}

#[test]
fn e073_unconnected_splice() {
    let yaml = splice_yaml().replace(
        "splices:\n  S1:\n    at: [100, 0]",
        "splices:\n  S1:\n    at: [100, 0]\n  S2:\n    at: [180, 0]",
    );
    let r = resolve_yaml(&yaml);
    assert_has(&r, "E073");
}

#[test]
fn w012_splice_with_only_one_wire_on_net() {
    // W3 is the only GND wire at S1: a splice needs at least two wires on its net.
    let yaml = splice_yaml().replace("  W3:\n    net: VBAT", "  W3:\n    net: GND");
    let r = resolve_yaml(&yaml);
    assert_has(&r, "W012");
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
}

#[test]
fn w010_drain_without_shield() {
    let r = resolve_yaml(&with_cable_lines("    drain: W3\n"));
    assert_has(&r, "W010");
    assert_eq!(r.error_count(), 0);
    assert_eq!(r.wires["W3"].role.as_deref(), Some("drain"));
}

#[test]
fn twist_group_developed_length_and_cut() {
    let yaml = with_cable_lines("    twists:\n      CAN: [W3, W4]\n");
    let r = resolve_yaml(&yaml);
    assert_eq!(r.diagnostics.len(), 0, "{:#?}", r.diagnostics);
    let cable = &r.cables["C1"];
    let twist = &cable.twists[0];
    let group_od = (2.0 * 1.6 * 1.6 / 0.6_f64).sqrt();
    let lay = 8.0 * group_od;
    assert!((twist.group_od_mm - group_od).abs() < 1e-9);
    assert!((twist.orbit_diameter_mm - 1.6).abs() < 1e-9);
    assert!((twist.lay_mm - lay).abs() < 1e-9);
    let factor = (1.0 + (std::f64::consts::PI * 1.6 / lay).powi(2)).sqrt();
    assert!((twist.factor - factor).abs() < 1e-12);
    for wid in ["W3", "W4"] {
        let w = &r.wires[wid];
        assert_eq!(w.twist.as_deref(), Some("CAN"));
        assert_eq!(w.role, None);
        assert!((w.route_length_mm - 200.0).abs() < 1e-9);
        assert!((w.developed_length_mm - 200.0 * factor).abs() < 1e-9);
        assert!(
            (w.cut_length_mm - 255.0).abs() < 1e-9,
            "{wid} cut {}",
            w.cut_length_mm
        );
    }
    for wid in ["W1", "W2"] {
        let w = &r.wires[wid];
        assert_eq!(w.twist, None);
        assert!((w.twist_factor - 1.0).abs() < 1e-12);
        assert!((w.developed_length_mm - 200.0).abs() < 1e-9);
        assert!((w.cut_length_mm - 250.0).abs() < 1e-9);
    }
}
