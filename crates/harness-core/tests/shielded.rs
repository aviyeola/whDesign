use std::path::Path;

use harness_core::bom::{bom_rows, wire_list_csv};
use harness_core::drawing::build_sheets;
use harness_core::model::Severity;
use harness_core::project::load;
use harness_core::resolve::resolve;

fn shielded() -> harness_core::Resolved {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/shielded-pair");
    let loaded = load(&path, None).expect("load shielded-pair");
    resolve(loaded.project, loaded.library)
}

#[test]
fn shielded_pair_resolves_with_twist_shield_and_drain() {
    let r = shielded();
    let errors: Vec<_> = r
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
    let warnings: Vec<_> = r
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .collect();
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:#?}");
    // Cavity 5 is intentionally unused on both connectors.
    assert!(r.diagnostics.iter().any(|d| d.code == "I001"));

    let cable = &r.cables["C1"];
    let bundle = (13.56_f64 / 0.6).sqrt();
    assert!((cable.bundle_od_mm - bundle).abs() < 1e-9);
    assert!((cable.draw_od_mm - 8.0).abs() < 1e-9);
    assert!((cable.required_bend_radius_mm - 24.0).abs() < 1e-9);
    assert!((cable.cut_length_mm - 250.0).abs() < 1e-9);
    assert_eq!(
        cable.shield.as_ref().map(|s| s.kind),
        Some(harness_core::library::ShieldKind::Braid)
    );
    assert_eq!(cable.instance.drain.as_deref(), Some("W5"));
    assert_eq!(cable.twists.len(), 1);
    let twist = &cable.twists[0];
    let group_od = (2.0 * 1.6 * 1.6 / 0.6_f64).sqrt();
    let lay = 8.0 * group_od;
    let factor = (1.0 + (std::f64::consts::PI * 1.6 / lay).powi(2)).sqrt();
    assert_eq!(twist.name, "CAN");
    assert_eq!(twist.wires, vec!["W3".to_string(), "W4".to_string()]);
    assert!((twist.lay_mm - lay).abs() < 1e-9);
    assert!((twist.factor - factor).abs() < 1e-12);

    for wid in ["W1", "W2", "W5"] {
        let w = &r.wires[wid];
        assert_eq!(w.twist, None);
        assert!((w.developed_length_mm - 200.0).abs() < 1e-9);
        assert!(
            (w.cut_length_mm - 250.0).abs() < 1e-9,
            "{wid} cut {}",
            w.cut_length_mm
        );
    }
    assert_eq!(r.wires["W5"].role.as_deref(), Some("drain"));
    assert_eq!(r.wires["W1"].role, None);
    for wid in ["W3", "W4"] {
        let w = &r.wires[wid];
        assert_eq!(w.twist.as_deref(), Some("CAN"));
        assert!((w.route_length_mm - 200.0).abs() < 1e-9);
        assert!((w.developed_length_mm - 200.0 * factor).abs() < 1e-9);
        assert!(
            (w.cut_length_mm - 255.0).abs() < 1e-9,
            "{wid} cut {}",
            w.cut_length_mm
        );
    }
}

#[test]
fn shielded_pair_csv_bom_and_sheets() {
    let r = shielded();
    let csv = wire_list_csv(&r);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 6);
    assert!(lines[0].starts_with("item,wire_id,label,net,from,from_terminal,from_seal,to,to_terminal,to_seal,wire_part,awg,color,twist,role,route_length_mm,developed_length_mm"));
    assert!(
        lines[3].contains("pvc-awg22,22,white,CAN,,200.0,204.6,25.0,25.0,255.0,5.0"),
        "{}",
        lines[3]
    );
    assert!(
        lines[5].contains("pvc-awg24,24,green,,drain,200.0,200.0,25.0,25.0,250.0,5.0"),
        "{}",
        lines[5]
    );

    let bom = bom_rows(&r);
    let shields: Vec<_> = bom.iter().filter(|b| b.category == "Shield").collect();
    assert_eq!(shields.len(), 1);
    assert_eq!(shields[0].part, "shield-braid-85");
    assert_eq!(shields[0].length_mm, Some(200.0));
    assert!(
        shields[0].notes.contains("over 5 wires"),
        "{}",
        shields[0].notes
    );
    assert!(
        shields[0].notes.contains("drain W5"),
        "{}",
        shields[0].notes
    );
    let wire_rows: Vec<_> = bom.iter().filter(|b| b.category == "Wire").collect();
    assert!(wire_rows.iter().any(|b| b.notes.contains("W3 twisted CAN")));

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
    let schedule = &sheets[1];
    assert_eq!(schedule.title, "Cable schedule");
    let texts: Vec<&str> = schedule
        .entities
        .iter()
        .filter_map(|e| match e {
            harness_core::drawing::Entity::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"Cable schedule"));
    assert!(texts.contains(&"Braided shield, 85% coverage"));
    assert!(texts.iter().any(|t| t.contains("CAN (W3, W4")), "{texts:?}");
}
