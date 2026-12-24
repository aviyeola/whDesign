//! End-to-end tests for the `harness` CLI.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn harness() -> Command {
    Command::new(env!("CARGO_BIN_EXE_harness"))
}

fn demo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/demo")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("harness-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

const BAD_PROJECT: &str = r#"
project: Broken
units: mm
connectors:
  J1:
    part: not-a-real-part
    at: [0, 0]
wires:
  W1:
    from: J1.1
    to: J1.2
    wire: pvc-awg22
"#;

#[test]
fn check_demo_is_clean_and_exits_zero() {
    let o = harness().arg("check").arg(demo()).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(
        stdout(&o).contains("0 error(s), 0 warning(s), 0 info"),
        "{}",
        stdout(&o)
    );

    let json = harness()
        .arg("check")
        .arg(demo())
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(json.status.code(), Some(0));
    let v: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["errors"], 0);
}

#[test]
fn check_bad_project_reports_code_and_exits_one() {
    let dir = temp_dir("bad-check");
    fs::write(dir.join("harness.yaml"), BAD_PROJECT).unwrap();
    let o = harness().arg("check").arg(&dir).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let text = stdout(&o);
    assert!(text.contains("E010"), "{text}");
    assert!(text.contains("E040"), "{text}");
    assert!(text.contains("error(s)"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_project_exits_two() {
    let o = harness()
        .arg("check")
        .arg("Z:/definitely/not/here")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("not found"), "{}", stderr(&o));
}

#[test]
fn inspect_reports_lengths() {
    let o = harness().arg("inspect").arg(demo()).output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let text = stdout(&o);
    assert!(text.contains("cut 250.0 ±5 mm"), "{text}");
    assert!(text.contains("bundle OD 4.13 mm"), "{text}");
    assert!(text.contains("route 200.0 mm"), "{text}");
}

#[test]
fn build_no_cad_writes_csv_svg_manifest() {
    let out = temp_dir("build");
    let o = harness()
        .arg("build")
        .arg(demo())
        .arg("--out")
        .arg(&out)
        .arg("--no-cad")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(
        stdout(&o).contains("CADCraft export skipped"),
        "{}",
        stdout(&o)
    );
    assert!(out.join("wire-list.csv").is_file());
    assert!(out.join("bom.csv").is_file());
    assert!(out.join("build.json").is_file());
    for sheet in [
        "01-assembly",
        "02-cable-schedule",
        "pinout-j1",
        "pinout-p1",
        "03-wire-list",
        "04-bom",
    ] {
        let svg = out.join(format!("svg/{sheet}.svg"));
        assert!(svg.is_file(), "missing {}", svg.display());
        let text = fs::read_to_string(&svg).unwrap();
        assert!(text.contains("<svg"), "{sheet}");
    }
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("build.json")).unwrap()).unwrap();
    assert_eq!(manifest["sheets"].as_array().unwrap().len(), 6);
    assert_eq!(manifest["cad"]["status"], "skipped");
    let csv = fs::read_to_string(out.join("wire-list.csv")).unwrap();
    assert_eq!(csv.lines().count(), 5);
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn edit_resize_cable_updates_yaml_and_rebuilds_by_default() {
    let dir = temp_dir("edit-resize");
    let demo_yaml = fs::read_to_string(demo().join("harness.yaml")).unwrap();
    fs::write(dir.join("harness.yaml"), &demo_yaml).unwrap();

    let o = harness()
        .arg("edit")
        .arg(&dir)
        .arg("--resize-cable")
        .arg("C1")
        .arg("--length")
        .arg("270")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let text = stdout(&o);
    assert!(
        text.contains("resized cable C1 from 200.0 to 270.0 mm route"),
        "{text}"
    );
    assert!(text.contains("built 6 sheet(s) into"), "{text}");

    let yaml = fs::read_to_string(dir.join("harness.yaml")).unwrap();
    assert!(
        yaml.contains("route: [[0, 0], [140, 0], [140, 130]]"),
        "{yaml}"
    );
    assert!(yaml.contains("at: [140, 130]"), "{yaml}");
    assert!(yaml.starts_with("# Demo point-to-point harness"), "{yaml}");
    assert!(yaml.contains("    # L-shaped route:"), "{yaml}");

    let out = dir.join("out");
    let csv = fs::read_to_string(out.join("wire-list.csv")).unwrap();
    assert!(csv.contains("320.0"), "{csv}");
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("build.json")).unwrap()).unwrap();
    assert_ne!(manifest["cad"]["status"], "skipped");
    assert_ne!(manifest["model3d"]["status"], "skipped");
    assert!(out.join("svg/01-assembly.svg").is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn edit_refuses_invalid_route_and_leaves_source_unchanged() {
    let dir = temp_dir("edit-refuse");
    let demo_yaml = fs::read_to_string(demo().join("harness.yaml")).unwrap();
    let yaml_path = dir.join("harness.yaml");
    fs::write(&yaml_path, &demo_yaml).unwrap();

    let o = harness()
        .arg("edit")
        .arg(&dir)
        .arg("--set-route")
        .arg("C1")
        .arg("--points")
        .arg("0,0 100,0 100,100")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let err = stderr(&o);
    assert!(err.contains("edit refused"), "{err}");
    assert!(err.contains("E044"), "{err}");
    assert!(err.contains("was not changed"), "{err}");
    assert_eq!(fs::read_to_string(&yaml_path).unwrap(), demo_yaml);
    assert!(!dir.join("out").exists(), "refused edit should not build");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn edit_move_connector_json_rebuild_skips_cad_and_3d() {
    let dir = temp_dir("edit-move");
    let demo_yaml = fs::read_to_string(demo().join("harness.yaml")).unwrap();
    fs::write(dir.join("harness.yaml"), &demo_yaml).unwrap();

    let o = harness()
        .arg("edit")
        .arg(&dir)
        .arg("--move-connector")
        .arg("P1")
        .arg("--by")
        .arg("10,-20")
        .arg("--no-cad")
        .arg("--no-3d")
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["action"], "move_connector");
    assert_eq!(v["id"], "P1");
    assert_eq!(v["built"], true);
    assert_eq!(v["build"]["sheets"], 6);
    assert_eq!(v["build"]["cad"]["status"], "skipped");
    assert_eq!(v["build"]["model3d"]["status"], "skipped");

    let yaml = fs::read_to_string(dir.join("harness.yaml")).unwrap();
    assert!(yaml.contains("at: [150, 40]"), "{yaml}");
    assert!(
        yaml.contains("route: [[0, 0], [140, 0], [150, 40]]"),
        "{yaml}"
    );
    assert!(dir.join("out/wire-list.csv").is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn edit_move_splice_updates_all_branch_routes_without_build() {
    let dir = temp_dir("edit-splice");
    let branch_yaml = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/branch/harness.yaml"),
    )
    .unwrap()
    .replace("library: ../../library/library.yaml\n", "");
    fs::write(dir.join("harness.yaml"), &branch_yaml).unwrap();

    let o = harness()
        .arg("edit")
        .arg(&dir)
        .arg("--move-splice")
        .arg("S1")
        .arg("--to")
        .arg("130,20")
        .arg("--no-build")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let text = stdout(&o);
    assert!(
        text.contains("moved splice S1 from [120, 0] to [130, 20]"),
        "{text}"
    );
    assert!(text.contains("rebuild skipped"), "{text}");
    assert!(!dir.join("out").exists(), "--no-build should not build");

    let yaml = fs::read_to_string(dir.join("harness.yaml")).unwrap();
    assert!(yaml.contains("at: [130, 20]"), "{yaml}");
    assert!(yaml.contains("route: [[0, 0], [130, 20]]"), "{yaml}");
    assert!(yaml.contains("route: [[130, 20], [120, 100]]"), "{yaml}");
    assert!(yaml.contains("route: [[130, 20], [260, 0]]"), "{yaml}");
    assert!(yaml.contains("  # Trunk leg (C1)"), "{yaml}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn edit_resize_delta_and_refusal_for_too_short() {
    let dir = temp_dir("edit-delta");
    let demo_yaml = fs::read_to_string(demo().join("harness.yaml")).unwrap();
    let yaml_path = dir.join("harness.yaml");
    fs::write(&yaml_path, &demo_yaml).unwrap();

    let o = harness()
        .arg("edit")
        .arg(&dir)
        .arg("--resize-cable")
        .arg("C1")
        .arg("--delta")
        .arg("50")
        .arg("--no-build")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(
        stdout(&o).contains("from 200.0 to 250.0 mm route"),
        "{}",
        stdout(&o)
    );
    let updated = fs::read_to_string(&yaml_path).unwrap();
    assert!(updated.contains("at: [140, 110]"), "{updated}");
    assert!(
        updated.contains("route: [[0, 0], [140, 0], [140, 110]]"),
        "{updated}"
    );

    let refused = harness()
        .arg("edit")
        .arg(&dir)
        .arg("--resize-cable")
        .arg("C1")
        .arg("--length")
        .arg("140")
        .arg("--no-build")
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(1), "{}", stderr(&refused));
    let err = stderr(&refused);
    assert!(err.contains("edit refused"), "{err}");
    assert!(err.contains("minimum route length 140.0 mm"), "{err}");
    assert_eq!(fs::read_to_string(&yaml_path).unwrap(), updated);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn edit_usage_errors_exit_two_and_unknown_id_exits_one() {
    let dir = temp_dir("edit-usage");
    let demo_yaml = fs::read_to_string(demo().join("harness.yaml")).unwrap();
    fs::write(dir.join("harness.yaml"), &demo_yaml).unwrap();

    let no_action = harness().arg("edit").arg(&dir).output().unwrap();
    assert_eq!(no_action.status.code(), Some(2));
    assert!(
        stderr(&no_action).contains("choose exactly one of"),
        "{}",
        stderr(&no_action)
    );

    let no_coords = harness()
        .arg("edit")
        .arg(&dir)
        .arg("--move-connector")
        .arg("P1")
        .output()
        .unwrap();
    assert_eq!(no_coords.status.code(), Some(2));
    assert!(
        stderr(&no_coords).contains("exactly one of --to"),
        "{}",
        stderr(&no_coords)
    );

    let bad_points = harness()
        .arg("edit")
        .arg(&dir)
        .arg("--set-route")
        .arg("C1")
        .arg("--points")
        .arg("0,0")
        .output()
        .unwrap();
    assert_eq!(bad_points.status.code(), Some(2));
    assert!(
        stderr(&bad_points).contains("at least two"),
        "{}",
        stderr(&bad_points)
    );

    let unknown = harness()
        .arg("edit")
        .arg(&dir)
        .arg("--resize-cable")
        .arg("NOPE")
        .arg("--length")
        .arg("200")
        .arg("--no-build")
        .output()
        .unwrap();
    assert_eq!(unknown.status.code(), Some(1), "{}", stderr(&unknown));
    assert!(
        stderr(&unknown).contains("unknown cable 'NOPE'"),
        "{}",
        stderr(&unknown)
    );

    let missing = harness()
        .arg("edit")
        .arg(dir.join("no-such-dir"))
        .arg("--move-connector")
        .arg("P1")
        .arg("--to")
        .arg("1,2")
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2), "{}", stderr(&missing));
    assert!(
        stderr(&missing).contains("not found"),
        "{}",
        stderr(&missing)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn build_with_errors_exits_one_and_writes_nothing() {
    let dir = temp_dir("bad-build");
    fs::write(dir.join("harness.yaml"), BAD_PROJECT).unwrap();
    let out = dir.join("out");
    let o = harness()
        .arg("build")
        .arg(&dir)
        .arg("--out")
        .arg(&out)
        .arg("--no-cad")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(
        !out.exists(),
        "no output should be written for an invalid project"
    );
    assert!(stderr(&o).contains("E010"), "{}", stderr(&o));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn render_svg_and_error_paths() {
    let out = temp_dir("render");
    let svg = out.join("assembly.svg");
    let o = harness()
        .arg("render")
        .arg(demo())
        .arg("--out")
        .arg(&svg)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(svg.is_file());
    assert!(fs::read_to_string(&svg).unwrap().contains("<svg"));

    let bad_sheet = harness()
        .arg("render")
        .arg(demo())
        .arg("--sheet")
        .arg("no-such-sheet")
        .arg("--out")
        .arg(out.join("x.svg"))
        .output()
        .unwrap();
    assert_eq!(bad_sheet.status.code(), Some(2));
    assert!(
        stderr(&bad_sheet).contains("no sheet named"),
        "{}",
        stderr(&bad_sheet)
    );

    let bad_ext = harness()
        .arg("render")
        .arg(demo())
        .arg("--out")
        .arg(out.join("x.docx"))
        .output()
        .unwrap();
    assert_eq!(bad_ext.status.code(), Some(2));
    assert!(
        stderr(&bad_ext).contains("unsupported output extension"),
        "{}",
        stderr(&bad_ext)
    );
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn model3d_writes_simplified_script_and_files() {
    let out = temp_dir("model3d");
    let o = harness()
        .arg("model3d")
        .arg(demo())
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    if o.status.code() != Some(0) {
        // SolidCraft is an optional external tool for tests.
        let err = stderr(&o);
        assert!(err.contains("SolidCraft"), "{err}");
        let _ = fs::remove_dir_all(&out);
        return;
    }
    assert!(
        stdout(&o).contains("simplified 3D model (5 bodies)"),
        "{}",
        stdout(&o)
    );
    for name in [
        "harness-solidcraft.json",
        "harness.stl",
        "harness.sc",
        "harness.png",
    ] {
        assert!(out.join(name).is_file(), "missing {name}");
    }
    let script = fs::read_to_string(out.join("harness-solidcraft.json")).unwrap();
    assert!(script.contains("solid.box"), "{script}");
    assert!(script.contains("solid.cylinder"), "{script}");
    assert!(script.contains("CONN_J1"), "{script}");
    let lower = script.to_lowercase();
    for banned in ["pin", "cavity", "terminal", "wire_"] {
        assert!(!lower.contains(banned), "3D script mentions {banned}");
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn build_with_3d_flag_writes_optional_model() {
    let out = temp_dir("build-3d");
    let o = harness()
        .arg("build")
        .arg(demo())
        .arg("--out")
        .arg(&out)
        .arg("--no-cad")
        .arg("--3d")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("build.json")).unwrap()).unwrap();
    let status = manifest["model3d"]["status"].as_str().unwrap();
    assert!(
        status == "written" || status == "unavailable",
        "unexpected model3d status: {status}"
    );
    if status == "written" {
        assert!(out.join("3d/harness-solidcraft.json").is_file());
        assert!(out.join("3d/harness.stl").is_file());
        assert!(out.join("3d/harness.sc").is_file());
        assert!(out.join("3d/harness.png").is_file());
        assert!(manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str().unwrap() == "3d/harness.stl"));
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn parts_lists_and_filters() {
    let o = harness()
        .arg("parts")
        .arg("--kind")
        .arg("connectors")
        .arg("micro-fit")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let text = stdout(&o);
    assert!(text.contains("molex-43025-0400"), "{text}");
    assert!(text.contains("molex-43020-0400"), "{text}");
    assert!(!text.contains("jst-"), "{text}");

    let json = harness()
        .arg("parts")
        .arg("--kind")
        .arg("wires")
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(json.status.code(), Some(0));
    let v: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
    assert_eq!(v["kind"], "wires");
    assert!(v["count"].as_u64().unwrap() >= 10);

    let bad = harness()
        .arg("parts")
        .arg("--kind")
        .arg("gizmos")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(stderr(&bad).contains("unknown kind"), "{}", stderr(&bad));
}
