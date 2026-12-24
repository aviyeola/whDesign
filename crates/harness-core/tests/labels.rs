//! Labels and sourcing: label part references, label list CSV and BOM sourcing columns.

use harness_core::bom::{bom_csv, bom_rows, label_list, label_list_csv};
use harness_core::library::Library;
use harness_core::model::Project;
use harness_core::resolve::resolve;

fn labeled_yaml() -> String {
    r#"
project: Labeled Test
revision: A
units: mm
defaults:
  end_allowance_mm: 25
  tolerance_mm: 5
  bend_radius_factor: 5
  fill_factor: 0.6
  round_up_mm: 1
nets:
  VBAT: { current_a: 0.8 }
  GND: { current_a: 0.8 }
connectors:
  J1:
    part: molex-43025-0400
    at: [0, 0]
    angle_deg: 0
  P1:
    part: molex-43020-0400
    at: [100, 0]
    angle_deg: 180
cables:
  C1:
    from: J1
    to: P1
    covering: braided-sleeve-8
    label: TRUNK
    label_part: label-wrap-12x4
    route: [[0, 0], [100, 0]]
wires:
  W1:
    net: VBAT
    from: J1.1
    to: P1.1
    wire: pvc-awg22
    color: red
    label_part: label-wrap-12x4
  W2:
    net: GND
    from: J1.2
    to: P1.2
    wire: pvc-awg22
    color: black
"#
    .to_string()
}

fn resolve_yaml(yaml: &str) -> harness_core::Resolved {
    let project: Project = serde_yaml::from_str(yaml).expect("project parses");
    resolve(project, Library::embedded())
}

#[test]
fn label_list_covers_wires_and_cables_with_text_and_part() {
    let r = resolve_yaml(&labeled_yaml());
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);

    let rows = label_list(&r);
    assert_eq!(rows.len(), 3, "2 wires + 1 cable");
    let w1 = rows.iter().find(|l| l.entity == "W1").unwrap();
    assert_eq!(w1.kind, "wire");
    assert_eq!(w1.label, "W1");
    assert_eq!(w1.label_part, "label-wrap-12x4");
    assert_eq!(w1.description, "Wrap-around cable label, 12 x 4 mm");
    assert_eq!(w1.size, "12 x 4 mm");
    assert_eq!(w1.material, "Vinyl, white");

    let w2 = rows.iter().find(|l| l.entity == "W2").unwrap();
    assert_eq!(w2.label_part, "");
    assert_eq!(w2.description, "");

    let c1 = rows.iter().find(|l| l.entity == "C1").unwrap();
    assert_eq!(c1.kind, "cable");
    assert_eq!(c1.label, "TRUNK");
    assert_eq!(c1.label_part, "label-wrap-12x4");

    let csv = label_list_csv(&r);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(
        lines[0],
        "item,entity,kind,label,label_part,description,size,material,notes"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("W1,wire,W1,label-wrap-12x4")),
        "{csv}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("C1,cable,TRUNK,label-wrap-12x4")),
        "{csv}"
    );
}

#[test]
fn bom_has_label_rows_and_sourcing_columns() {
    let r = resolve_yaml(&labeled_yaml());
    let rows = bom_rows(&r);
    let labels: Vec<_> = rows.iter().filter(|b| b.category == "Label").collect();
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].part, "label-wrap-12x4");
    assert_eq!(labels[0].qty, 2.0);
    assert_eq!(labels[0].unit, "ea");
    assert!(labels[0].notes.contains("W1"), "{}", labels[0].notes);
    assert!(labels[0].notes.contains("C1"), "{}", labels[0].notes);
    assert_eq!(labels[0].mpn, "LABEL-12X4-WH");
    assert_eq!(labels[0].distributor, "Placeholder");
    assert_eq!(labels[0].url, "https://example.com/labels/label-12x4");
    assert_eq!(labels[0].unit_cost, Some(0.05));

    let unsourced = rows.iter().find(|b| b.category == "Connector").unwrap();
    assert_eq!(unsourced.mpn, "");
    assert_eq!(unsourced.unit_cost, None);

    let csv = bom_csv(&r);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[0],
        "item,category,part,description,qty,unit,length_mm,notes,mpn,distributor,url,unit_cost"
    );
    let label_line = lines
        .iter()
        .find(|l| l.contains("Label,label-wrap-12x4"))
        .expect("label BOM row");
    assert!(
        label_line
            .ends_with("LABEL-12X4-WH,Placeholder,https://example.com/labels/label-12x4,0.05"),
        "{label_line}"
    );
}

#[test]
fn library_sourcing_is_accepted_on_every_part_kind() {
    let yaml = r#"
connectors:
  c1:
    name: C
    gender: plug
    cavities: 2
    sourcing: { mpn: C-MPN, distributor: Digi-Key, url: "https://example.com/c", unit_cost: 1.25 }
wires:
  w1:
    name: W
    awg: 22
    conductor_mm2: 0.33
    od_mm: 1.6
    current_a: 1.2
    sourcing: { mpn: W-MPN, unit_cost: 0.5 }
terminals:
  t1:
    name: T
    sourcing: { mpn: T-MPN }
seals:
  s1:
    name: S
    sourcing: { mpn: S-MPN }
coverings:
  v1:
    name: V
    kind: sleeve
    od_mm: 8
    sourcing: { mpn: V-MPN }
shields:
  h1:
    name: H
    kind: braid
    sourcing: { mpn: H-MPN }
labels:
  l1:
    name: L
    sourcing: { mpn: L-MPN, distributor: Mouser, unit_cost: 0.04 }
"#;
    let lib = Library::from_yaml(yaml).expect("library parses");
    assert_eq!(
        lib.connectors["c1"]
            .sourcing
            .as_ref()
            .unwrap()
            .mpn
            .as_deref(),
        Some("C-MPN")
    );
    assert_eq!(
        lib.connectors["c1"].sourcing.as_ref().unwrap().unit_cost,
        Some(1.25)
    );
    assert_eq!(
        lib.wires["w1"].sourcing.as_ref().unwrap().mpn.as_deref(),
        Some("W-MPN")
    );
    assert_eq!(
        lib.terminals["t1"]
            .sourcing
            .as_ref()
            .unwrap()
            .mpn
            .as_deref(),
        Some("T-MPN")
    );
    assert_eq!(
        lib.seals["s1"].sourcing.as_ref().unwrap().mpn.as_deref(),
        Some("S-MPN")
    );
    assert_eq!(
        lib.coverings["v1"]
            .sourcing
            .as_ref()
            .unwrap()
            .mpn
            .as_deref(),
        Some("V-MPN")
    );
    assert_eq!(
        lib.shields["h1"].sourcing.as_ref().unwrap().mpn.as_deref(),
        Some("H-MPN")
    );
    assert_eq!(
        lib.labels["l1"]
            .sourcing
            .as_ref()
            .unwrap()
            .distributor
            .as_deref(),
        Some("Mouser")
    );
}
