use std::path::Path;

use harness_core::bom::{bom_csv, bom_rows, wire_list, wire_list_csv};
use harness_core::drawing::build_sheets;
use harness_core::model::Severity;
use harness_core::project::load;
use harness_core::resolve::resolve;
use harness_core::svg::sheet_to_svg;

fn demo() -> harness_core::Resolved {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/demo");
    let loaded = load(&path, None).expect("load demo");
    resolve(loaded.project, loaded.library)
}

#[test]
fn demo_resolves_cleanly() {
    let r = demo();
    let errors: Vec<_> = r
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
    assert_eq!(r.wires.len(), 4);
    for (id, w) in &r.wires {
        assert!((w.route_length_mm - 200.0).abs() < 1e-6, "{id} route");
        assert_eq!(w.cable.as_deref(), Some("C1"));
        assert!((w.cut_length_mm - 250.0).abs() < 1e-6, "{id} cut");
        assert!((w.tolerance_mm - 5.0).abs() < 1e-6, "{id} tol");
    }
    let cable = &r.cables["C1"];
    let expected_bundle = (4.0 * 1.6 * 1.6 / 0.6_f64).sqrt();
    assert!((cable.bundle_od_mm - expected_bundle).abs() < 1e-6);
    assert!((cable.draw_od_mm - 8.0).abs() < 1e-6);
    assert!((cable.required_bend_radius_mm - 24.0).abs() < 1e-6);
}

#[test]
fn demo_outputs_csv_and_svg() {
    let r = demo();
    let csv = wire_list_csv(&r);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 5);
    assert!(lines[0].starts_with("item,wire_id,label,net,from,from_terminal,from_seal,to,to_terminal,to_seal,wire_part,awg,color,twist,role,route_length_mm,developed_length_mm,allowance_from_mm,allowance_to_mm,cut_length_mm,tolerance_mm,notes"));
    assert!(lines[1].contains("W1,W1,VBAT,J1.1,molex-43030-0001,,P1.1,molex-43030-0001,,pvc-awg22,22,red,,,200.0,200.0,25.0,25.0,250.0,5.0"));
    assert_eq!(wire_list(&r).len(), 4);

    let bom = bom_csv(&r);
    assert!(bom.starts_with("item,category,part,description,qty,unit,length_mm,notes"));
    assert!(bom.contains("Wire,pvc-awg22"));
    assert!(bom.contains("Covering,braided-sleeve-8"));
    // 4 AWG22 wires × 250 mm = 1000 mm, grouped in one colour each (4 rows of qty 1).
    let wires: Vec<_> = bom_rows(&r)
        .into_iter()
        .filter(|b| b.category == "Wire")
        .collect();
    assert_eq!(wires.len(), 4);
    assert!(wires.iter().all(|w| w.length_mm == Some(250.0)));
    // 2 connectors, 2 terminal groups × 4, no seals, 4 wire groups, 1 covering.
    assert_eq!(bom_rows(&r).len(), 2 + 2 + 4 + 1);

    let sheets = build_sheets(&r);
    let names: Vec<&str> = sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "01-assembly",
            "02-cable-schedule",
            "pinout-j1",
            "pinout-p1",
            "03-wire-list",
            "04-bom"
        ]
    );
    for sheet in &sheets {
        let svg = sheet_to_svg(sheet);
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("</svg>"));
    }
    let assembly = &sheets[0];
    // 1:1 nailboard: sheet has real A-series size and route coordinates survive at 1:1.
    assert!(assembly.width >= 297.0);
    let has_path = assembly.entities.iter().any(|e| match e {
        harness_core::drawing::Entity::Polyline { points, .. } => {
            points.len() == 3
                && (points[0].distance(points[1]) - 140.0).abs() < 1e-6
                && (points[1].distance(points[2]) - 60.0).abs() < 1e-6
        }
        _ => false,
    });
    assert!(has_path, "route polyline missing or scaled");
}
