//! Multi-core jacketed cable parts: derived wire type/colour, core assignment
//! diagnostics, unused-core info, bundle geometry and cable-by-the-metre BOM.

use std::path::Path;

use harness_core::bom::{bom_csv, bom_rows};
use harness_core::library::Library;
use harness_core::model::{Project, Severity};
use harness_core::project::load;
use harness_core::resolve::{resolve, Resolved};

fn multicore() -> Resolved {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/multicore");
    let loaded = load(&path, None).expect("load multicore");
    resolve(loaded.project, loaded.library)
}

fn resolve_yaml(yaml: &str) -> Resolved {
    let project: Project = serde_yaml::from_str(yaml).expect("project parses");
    resolve(project, Library::embedded())
}

fn resolve_with_library(yaml: &str, library_yaml: &str) -> Resolved {
    let project: Project = serde_yaml::from_str(yaml).expect("project parses");
    let library = Library::from_yaml(library_yaml).expect("library parses");
    resolve(project, library)
}

fn string_project(wire_lines: &str, extra_cable: &str) -> String {
    format!(
        r#"
project: Multi-core Strings
units: mm
defaults:
  end_allowance_mm: 25
  tolerance_mm: 5
  bend_radius_factor: 5
  fill_factor: 0.6
  round_up_mm: 1
nets:
  VBAT: {{ current_a: 0.5 }}
  GND: {{ current_a: 0.5 }}
connectors:
  J1:
    part: molex-43025-0400
    at: [0, 0]
  P1:
    part: molex-43020-0400
    at: [100, 0]
cables:
  C1:
    from: J1
    to: P1
    part: multicore-4x22-shielded
{extra_cable}    route: [[0, 0], [100, 0]]
wires:
{wire_lines}
"#
    )
}

#[test]
fn multicore_example_resolves_cleanly() {
    let r = multicore();
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    assert!(
        r.diagnostics.is_empty(),
        "expected no diagnostics: {:#?}",
        r.diagnostics
    );

    let c = &r.cables["C1"];
    assert_eq!(c.instance.part.as_deref(), Some("multicore-4x22-shielded"));
    let part = c.part.as_ref().expect("cable part resolved");
    assert_eq!(part.conductors, 4);
    assert_eq!(part.jacket_od_mm, 6.5);
    assert!((c.route_length_mm - 240.0).abs() < 1e-9);
    assert!((c.cut_length_mm - 290.0).abs() < 1e-9);
    assert!((c.bundle_od_mm - 6.5).abs() < 1e-9);
    assert!((c.draw_od_mm - 6.5).abs() < 1e-9);
    assert!((c.required_bend_radius_mm - 32.5).abs() < 1e-9);
    assert_eq!(c.wires.len(), 4);

    let colors = ["red", "black", "white", "blue"];
    for (i, wid) in ["W1", "W2", "W3", "W4"].iter().enumerate() {
        let w = &r.wires[*wid];
        assert_eq!(w.core, Some(i + 1), "{wid} core");
        assert!(w.multicore, "{wid} multicore");
        assert_eq!(w.color, colors[i], "{wid} colour from cable part");
        assert_eq!(
            w.wire_type_id, "multicore-4x22-shielded",
            "{wid} derived wire type id"
        );
        let wt = w.wire_type.as_ref().expect("derived wire type");
        assert_eq!(wt.awg, 22);
        assert!((wt.od_mm - 1.6).abs() < 1e-9);
        assert!(wt.name.contains("core"), "{}", wt.name);
        assert_eq!(w.cable.as_deref(), Some("C1"));
        assert!((w.route_length_mm - 240.0).abs() < 1e-9);
        assert!((w.developed_length_mm - 240.0).abs() < 1e-9);
        assert!((w.cut_length_mm - 290.0).abs() < 1e-9);
    }
    assert_eq!(
        r.wires["W1"].instance.label_part.as_deref(),
        Some("label-sleeve-core")
    );
}

#[test]
fn multicore_bom_uses_cable_row_not_wire_rows() {
    let r = multicore();
    let rows = bom_rows(&r);
    assert!(
        rows.iter().all(|b| b.category != "Wire"),
        "multicore conductors must not create Wire rows: {rows:#?}"
    );
    let cable = rows
        .iter()
        .find(|b| b.category == "Cable")
        .expect("Cable BOM row");
    assert_eq!(cable.part, "multicore-4x22-shielded");
    assert_eq!(cable.unit, "m");
    assert!((cable.qty - 0.29).abs() < 1e-9, "qty {}", cable.qty);
    assert_eq!(cable.length_mm, Some(290.0));
    assert!(cable.notes.contains("C1"), "{}", cable.notes);
    assert!(
        cable.notes.contains("cores used 1, 2, 3, 4"),
        "{}",
        cable.notes
    );
    assert!(cable.notes.contains("shield braid"), "{}", cable.notes);
    assert_eq!(cable.mpn, "CABLE-4X22-SH");
    assert_eq!(cable.unit_cost, Some(2.4));

    let csv = bom_csv(&r);
    let lineno = csv
        .lines()
        .find(|l| l.contains("Cable,multicore-4x22-shielded"))
        .expect("cable csv row");
    assert!(lineno.contains(",0.29,m,290.0,"), "{lineno}");
    assert!(
        lineno.ends_with(
            "CABLE-4X22-SH,Placeholder,https://example.com/cables/multicore-4x22-shielded,2.4"
        ),
        "{lineno}"
    );
}

#[test]
fn unused_core_reports_i003_info() {
    let r = resolve_yaml(&string_project(
        "  W1: { net: VBAT, from: J1.1, to: P1.1, core: 1 }\n  W3: { net: GND, from: J1.3, to: P1.3, core: 3 }\n",
        "",
    ));
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    let info = r
        .diagnostics
        .iter()
        .find(|d| d.code == "I003")
        .expect("unused core info");
    assert_eq!(info.severity, Severity::Info);
    assert!(info.message.contains("2 (black)"), "{}", info.message);
    assert!(info.message.contains("4 (blue)"), "{}", info.message);
    assert!(!info.message.contains("1 (red)"), "{}", info.message);
}

#[test]
fn e018_unknown_cable_part() {
    let r = resolve_yaml(
        &string_project("  W1: { net: VBAT, from: J1.1, to: P1.1, core: 1 }\n", "")
            .replace("part: multicore-4x22-shielded", "part: multicore-nope"),
    );
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E018" && d.message.contains("unknown cable part")),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn e018_malformed_cable_part() {
    let lib = r#"
connectors:
  molex-43025-0400:
    name: R
    gender: receptacle
    cavities: 4
    sourcing: {}
  molex-43020-0400:
    name: P
    gender: plug
    cavities: 4
wires:
  pvc-awg22:
    name: wire
    awg: 22
    conductor_mm2: 0.33
    od_mm: 1.6
    current_a: 5.0
cables:
  bad-colors:
    name: Bad colour list
    conductors: 4
    awg: 22
    conductor_od_mm: 1.6
    jacket_od_mm: 6.5
    colors: [red, black]
  bad-od:
    name: Jacket smaller than cores
    conductors: 4
    awg: 22
    conductor_od_mm: 2.0
    jacket_od_mm: 1.0
"#;
    let base = string_project("  W1: { net: VBAT, from: J1.1, to: P1.1, core: 1 }\n", "");
    let r = resolve_with_library(&base.replace("multicore-4x22-shielded", "bad-colors"), lib);
    assert!(
        r.diagnostics.iter().any(|d| d.code == "E018"),
        "{:#?}",
        r.diagnostics
    );
    let r = resolve_with_library(&base.replace("multicore-4x22-shielded", "bad-od"), lib);
    assert!(
        r.diagnostics.iter().any(|d| d.code == "E018"),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn e067_invalid_core_assignments() {
    // Out of range: 5 on a 4-conductor part.
    let r = resolve_yaml(&string_project(
        "  W1: { net: VBAT, from: J1.1, to: P1.1, core: 5 }\n",
        "",
    ));
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E067" && d.message.contains("outside")),
        "{:#?}",
        r.diagnostics
    );

    // Duplicate core: W2 also claims core 1.
    let r = resolve_yaml(&string_project(
        "  W1: { net: VBAT, from: J1.1, to: P1.1, core: 1 }\n  W2: { net: GND, from: J1.2, to: P1.2, core: 1 }\n",
        "",
    ));
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E067" && d.message.contains("both use core 1")),
        "{:#?}",
        r.diagnostics
    );

    // Core on a cable with no purchased cable part.
    let r = resolve_yaml(
        &string_project("  W1: { net: VBAT, from: J1.1, to: P1.1, core: 1 }\n", "")
            .replace("    part: multicore-4x22-shielded\n", ""),
    );
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E067" && d.message.contains("has no multi-core")),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn e068_missing_core_and_part_mismatches() {
    // Missing core on a wire in a multi-core cable.
    let r = resolve_yaml(&string_project(
        "  W1: { net: VBAT, from: J1.1, to: P1.1 }\n",
        "",
    ));
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E068" && d.message.contains("needs `core:`")),
        "{:#?}",
        r.diagnostics
    );

    // Explicit wire gauge disagrees with the cable part.
    let r = resolve_yaml(&string_project(
        "  W1: { net: VBAT, from: J1.1, to: P1.1, core: 1, wire: pvc-awg18 }\n",
        "",
    ));
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E068" && d.message.contains("AWG")),
        "{:#?}",
        r.diagnostics
    );

    // Explicit colour disagrees with the core colour in the cable part.
    let r = resolve_yaml(&string_project(
        "  W1: { net: VBAT, from: J1.1, to: P1.1, core: 1, color: green }\n",
        "",
    ));
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.code == "E068" && d.message.contains("colour")),
        "{:#?}",
        r.diagnostics
    );
}

#[test]
fn supplied_wire_and_colour_matching_part_are_clean() {
    let r = resolve_yaml(&string_project(
        "  W1: { net: VBAT, from: J1.1, to: P1.1, core: 1, wire: pvc-awg22, color: red }\n",
        "",
    ));
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
}
