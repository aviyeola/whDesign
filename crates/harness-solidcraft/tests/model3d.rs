//! Simplified 3D model generation: script content, anti-pin invariants and an
//! optional end-to-end SolidCraft run when the CLI is installed.

use std::path::Path;

use harness_core::project::load;
use harness_core::resolve::{resolve, Resolved};
use harness_solidcraft::{
    body_count, model_commands, model_script_json, SolidCraft, CABLE_COLOR, CONNECTOR_COLOR,
    SPLICE_COLOR,
};
use serde_json::Value;

fn example(name: &str) -> Resolved {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name);
    let loaded = load(&path, None).expect("load example");
    resolve(loaded.project, loaded.library)
}

fn command_ids(commands: &[Value]) -> Vec<String> {
    commands
        .iter()
        .map(|c| c["command"].as_str().unwrap().to_string())
        .collect()
}

fn bodies(commands: &[Value]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|c| c["params"]["body_name"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn demo_script_has_only_simple_bodies() {
    let r = example("demo");
    let commands = model_commands(&r);
    let ids = command_ids(&commands);
    // Two connector boxes, one two-segment cable tube with one elbow, no splices.
    assert_eq!(ids.iter().filter(|c| *c == "solid.box").count(), 2);
    assert_eq!(ids.iter().filter(|c| *c == "solid.move").count(), 2);
    assert_eq!(ids.iter().filter(|c| *c == "solid.cylinder").count(), 2);
    assert_eq!(ids.iter().filter(|c| *c == "solid.sphere").count(), 1);
    assert_eq!(ids.iter().filter(|c| *c == "appearance.assign").count(), 2);
    assert_eq!(body_count(&commands), 5);

    for id in &ids {
        assert!(
            matches!(
                id.as_str(),
                "solid.box"
                    | "solid.move"
                    | "solid.cylinder"
                    | "solid.sphere"
                    | "appearance.assign"
            ),
            "unexpected SolidCraft command {id}"
        );
    }

    let names = bodies(&commands);
    assert_eq!(names.len(), 5);
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "body names unique: {names:?}");
    assert!(names.contains(&"CONN_J1".to_string()));
    assert!(names.contains(&"CONN_P1".to_string()));
    assert!(names.contains(&"CABLE_C1_elbow1".to_string()));
    assert!(names.iter().all(|n| {
        n.starts_with("CONN_") || n.starts_with("CABLE_") || n.starts_with("SPLICE_")
    }));

    // No pin, cavity, terminal or wire-level geometry anywhere in the script.
    let text = model_script_json(&r).to_lowercase();
    for banned in [
        "pin", "cavity", "cavities", "terminal", "seal", "strand", "core", "wire ",
    ] {
        assert!(
            !text.contains(banned),
            "script must not mention {banned:?}: {text}"
        );
    }
    assert!(!names
        .iter()
        .any(|n| n.starts_with("WIRE_") || n.starts_with("PIN_")));

    // Appearance colours grouped by kind.
    let appearances: Vec<_> = commands
        .iter()
        .filter(|c| c["command"] == "appearance.assign")
        .collect();
    assert!(appearances
        .iter()
        .any(|a| a["params"]["color"] == CONNECTOR_COLOR));
    assert!(appearances
        .iter()
        .any(|a| a["params"]["color"] == CABLE_COLOR));
    assert!(!appearances
        .iter()
        .any(|a| a["params"]["color"] == SPLICE_COLOR));
}

#[test]
fn branch_script_has_connector_blocks_cable_tubes_and_splice_marker() {
    let r = example("branch");
    let commands = model_commands(&r);
    let ids = command_ids(&commands);
    assert_eq!(ids.iter().filter(|c| *c == "solid.box").count(), 3);
    assert_eq!(ids.iter().filter(|c| *c == "solid.move").count(), 3);
    assert_eq!(ids.iter().filter(|c| *c == "solid.cylinder").count(), 3);
    assert_eq!(ids.iter().filter(|c| *c == "solid.sphere").count(), 1);
    assert_eq!(body_count(&commands), 7);

    let names = bodies(&commands);
    assert!(names.contains(&"SPLICE_S1".to_string()));
    assert!(names.contains(&"CABLE_C1_seg1".to_string()));
    assert!(names.contains(&"CABLE_C2_seg1".to_string()));
    assert!(names.contains(&"CABLE_C3_seg1".to_string()));

    // Covered cables draw at the covering OD: 8 mm -> radius 4 mm.
    let cyl = commands
        .iter()
        .find(|c| c["command"] == "solid.cylinder" && c["params"]["body_name"] == "CABLE_C1_seg1")
        .unwrap();
    assert_eq!(cyl["params"]["radius"], 4.0);
    // C1 runs 120 mm along +X from J1 at the origin.
    assert_eq!(cyl["params"]["height"], 120.0);
    assert_eq!(cyl["params"]["base"], serde_json::json!([0.0, 0.0, 4.0]));
    assert_eq!(cyl["params"]["axis"], serde_json::json!([1.0, 0.0, 0.0]));

    // Connector body blocks are rotated to the connector exit direction (P2 is 180 deg).
    let p2_move = commands
        .iter()
        .find(|c| c["command"] == "solid.move" && c["params"]["bodies"][0] == "CONN_P2")
        .unwrap();
    assert_eq!(p2_move["params"]["angle"], 180.0);
    // Micro-Fit 2-circuit body: width 9, depth 10 -> height 8, centre backed off 5 mm.
    let p2_box = commands
        .iter()
        .find(|c| c["command"] == "solid.box" && c["params"]["body_name"] == "CONN_P2")
        .unwrap();
    assert_eq!(p2_box["params"]["length"], 10.0);
    assert_eq!(p2_box["params"]["width"], 9.0);
    assert_eq!(p2_box["params"]["height"], 8.0);
    assert_eq!(
        p2_move["params"]["translate"],
        serde_json::json!([265.0, 0.0, 4.0])
    );

    // Splice marker radius: cable radius 4 + 1.5 = 5.5.
    let splice = commands
        .iter()
        .find(|c| c["params"]["body_name"] == "SPLICE_S1")
        .unwrap();
    assert_eq!(splice["command"], "solid.sphere");
    assert_eq!(splice["params"]["radius"], 5.5);
    assert_eq!(
        splice["params"]["center"],
        serde_json::json!([120.0, 0.0, 5.5])
    );

    assert!(commands
        .iter()
        .any(|c| c["command"] == "appearance.assign" && c["params"]["color"] == SPLICE_COLOR));
}

#[test]
fn y_branch_script_has_diagonal_tubes_and_rotated_connectors() {
    let r = example("y-branch");
    let commands = model_commands(&r);
    let ids = command_ids(&commands);
    assert_eq!(ids.iter().filter(|c| *c == "solid.box").count(), 3);
    assert_eq!(ids.iter().filter(|c| *c == "solid.move").count(), 3);
    assert_eq!(ids.iter().filter(|c| *c == "solid.cylinder").count(), 3);
    assert_eq!(ids.iter().filter(|c| *c == "solid.sphere").count(), 1);
    assert_eq!(body_count(&commands), 7);

    let names = bodies(&commands);
    assert!(names.contains(&"SPLICE_S1".to_string()));
    assert!(names.contains(&"CABLE_C1_seg1".to_string()));
    assert!(names.contains(&"CABLE_C2_seg1".to_string()));
    assert!(names.contains(&"CABLE_C3_seg1".to_string()));

    let cyl = |name: &str| {
        commands
            .iter()
            .find(|c| c["command"] == "solid.cylinder" && c["params"]["body_name"] == name)
            .unwrap()
    };
    // Trunk runs 120 mm along +X; branches run 113.137 mm at +/-45 degrees.
    let c1 = cyl("CABLE_C1_seg1");
    assert_eq!(c1["params"]["radius"], 4.0);
    assert_eq!(c1["params"]["height"], 120.0);
    assert_eq!(c1["params"]["base"], serde_json::json!([0.0, 0.0, 4.0]));
    assert_eq!(c1["params"]["axis"], serde_json::json!([1.0, 0.0, 0.0]));
    let c2 = cyl("CABLE_C2_seg1");
    assert_eq!(c2["params"]["height"], 113.137);
    assert_eq!(c2["params"]["base"], serde_json::json!([120.0, 0.0, 4.0]));
    assert_eq!(
        c2["params"]["axis"],
        serde_json::json!([0.707106781, 0.707106781, 0.0])
    );
    let c3 = cyl("CABLE_C3_seg1");
    assert_eq!(c3["params"]["height"], 113.137);
    assert_eq!(c3["params"]["base"], serde_json::json!([120.0, 0.0, 4.0]));
    assert_eq!(
        c3["params"]["axis"],
        serde_json::json!([0.707106781, -0.707106781, 0.0])
    );

    // Connector blocks rotate to the diagonal exit directions: P1 exits toward
    // S1 along (-1,-1) = -135 deg, P2 along (-1,+1) = +135 deg.
    let move_of = |name: &str| {
        commands
            .iter()
            .find(|c| c["command"] == "solid.move" && c["params"]["bodies"][0] == name)
            .unwrap()
    };
    let p1_move = move_of("CONN_P1");
    assert_eq!(p1_move["params"]["angle"], -135.0);
    assert_eq!(
        p1_move["params"]["translate"],
        serde_json::json!([203.536, 83.536, 4.0])
    );
    let p2_move = move_of("CONN_P2");
    assert_eq!(p2_move["params"]["angle"], 135.0);
    assert_eq!(
        p2_move["params"]["translate"],
        serde_json::json!([203.536, -83.536, 4.0])
    );

    let splice = commands
        .iter()
        .find(|c| c["params"]["body_name"] == "SPLICE_S1")
        .unwrap();
    assert_eq!(splice["command"], "solid.sphere");
    assert_eq!(splice["params"]["radius"], 5.5);
    assert_eq!(
        splice["params"]["center"],
        serde_json::json!([120.0, 0.0, 5.5])
    );

    let text = model_script_json(&r).to_lowercase();
    for banned in ["pin", "cavity", "terminal", "wire"] {
        assert!(
            !text.contains(banned),
            "Y-branch script must not mention {banned:?}"
        );
    }
}

#[test]
fn multicore_and_shielded_scripts_are_simple_too() {
    for name in ["shielded-pair", "multicore"] {
        let r = example(name);
        let commands = model_commands(&r);
        let ids = command_ids(&commands);
        assert!(
            ids.iter().all(|id| matches!(
                id.as_str(),
                "solid.box"
                    | "solid.move"
                    | "solid.cylinder"
                    | "solid.sphere"
                    | "appearance.assign"
            )),
            "{name}: {ids:?}"
        );
        let names = bodies(&commands);
        assert!(!names.is_empty(), "{name}");
        let mut uniq = names.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), names.len(), "{name}");
    }
}

#[test]
fn multi_segment_cable_gets_elbow_and_pin_free() {
    // Demo cable J1->P1 has a route with an interior bend if present; construct a
    // small resolved project with a 3-point route and a splice.
    let yaml = r#"
project: 3D Bend Test
units: mm
nets:
  VBAT: { current_a: 0.5 }
connectors:
  J1:
    part: molex-43025-0200
    at: [0, 0]
    angle_deg: 0
  P1:
    part: molex-43020-0200
    at: [80, 80]
    angle_deg: 0
splices:
  S1:
    at: [120, 0]
cables:
  C1:
    from: J1
    to: S1
    route: [[0, 0], [60, 0], [120, 0]]
  C2:
    from: S1
    to: P1
    route: [[120, 0], [120, 80], [80, 80]]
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
"#;
    let project: harness_core::model::Project = serde_yaml::from_str(yaml).unwrap();
    let r = resolve(project, harness_core::library::Library::embedded());
    assert_eq!(r.error_count(), 0, "{:#?}", r.diagnostics);
    let commands = model_commands(&r);
    let names = bodies(&commands);
    assert!(names.contains(&"CABLE_C1_seg1".to_string()));
    assert!(names.contains(&"CABLE_C1_seg2".to_string()));
    assert!(names.contains(&"CABLE_C1_elbow1".to_string()));
    assert!(names.contains(&"CABLE_C2_seg1".to_string()));
    assert!(names.contains(&"CABLE_C2_seg2".to_string()));
    assert!(names.contains(&"CABLE_C2_elbow1".to_string()));
    assert!(names.contains(&"SPLICE_S1".to_string()));
    // 2 boxes + 4 segments + 2 elbows + 1 splice sphere
    assert_eq!(body_count(&commands), 9);
}

#[test]
fn end_to_end_export_when_solidcraft_is_installed() {
    let Ok(sc) = SolidCraft::discover() else {
        // SolidCraft is an optional external tool for the unit test suite.
        return;
    };
    assert!(sc.version().starts_with("0.45"), "{}", sc.version());
    for name in ["branch", "y-branch"] {
        let r = example(name);
        let out = std::env::temp_dir().join(format!(
            "harness-solidcraft-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&out);
        let files = sc.export_resolved(&r, &out).expect("export model");
        assert!(files.script.is_file(), "{name}");
        assert!(files.stl.is_file(), "{name}");
        assert!(files.design.is_file(), "{name}");
        assert!(files.png.is_file(), "{name}");
        assert_eq!(files.bodies, 7, "{name}");
        assert!(
            std::fs::metadata(&files.stl).unwrap().len() > 1000,
            "{name}"
        );
        assert!(
            std::fs::metadata(&files.png).unwrap().len() > 1000,
            "{name}"
        );
        let text = std::fs::read_to_string(&files.script).unwrap();
        assert!(!text.to_lowercase().contains("pin"), "{name}");
        let _ = std::fs::remove_dir_all(&out);
    }
}
