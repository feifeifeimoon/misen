use std::io::Write;
use std::process::{Command, Stdio};

fn misen_bin() -> &'static str {
    env!("CARGO_BIN_EXE_misen")
}

#[test]
fn cli_spec_and_assets_work() {
    let spec = Command::new(misen_bin())
        .arg("spec")
        .output()
        .expect("run misen spec");
    assert!(spec.status.success());
    let text = String::from_utf8_lossy(&spec.stdout);
    assert!(text.contains("Misen-Pipe"));

    let gbnf = Command::new(misen_bin())
        .args(["spec", "--gbnf"])
        .output()
        .expect("run misen spec --gbnf");
    assert!(gbnf.status.success());
    assert!(String::from_utf8_lossy(&gbnf.stdout).contains("root"));

    let assets = Command::new(misen_bin())
        .args(["assets", "--json"])
        .output()
        .expect("run misen assets --json");
    assert!(assets.status.success());
    let j = String::from_utf8_lossy(&assets.stdout);
    assert!(j.contains("\"male\"") && j.contains("\"female\"") && j.contains("spear_spin_jump"));
}

#[test]
fn cli_check_stdin_reports_syntax_error_with_exit_2() {
    let mut child = Command::new(misen_bin())
        .args(["check", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn misen check -");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"hero = mannequin(\"male\", bad_arg=1)\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("bad_arg"));
}

#[test]
fn cli_check_and_render_sheet_on_example_scene() {
    let example = format!(
        "{}/../../examples/spear_duel.misen",
        env!("CARGO_MANIFEST_DIR")
    );
    let chk = Command::new(misen_bin())
        .args(["check", &example, "--json"])
        .output()
        .expect("run misen check");
    assert!(chk.status.success());
    let out_json: serde_json::Value =
        serde_json::from_slice(&chk.stdout).expect("valid json from misen check");
    assert_eq!(out_json["shots"], 4);
    assert_eq!(out_json["actors"], 2);

    let tmp_sheet = std::env::temp_dir().join("misen_cli_e2e_sheet.png");
    let _ = std::fs::remove_file(&tmp_sheet);
    let ren = Command::new(misen_bin())
        .args([
            "render",
            &example,
            "--sheet",
            tmp_sheet.to_str().unwrap(),
            "--size",
            "320x180",
        ])
        .output()
        .expect("run misen render --sheet");
    assert!(
        ren.status.success(),
        "render failed: {}",
        String::from_utf8_lossy(&ren.stderr)
    );
    assert!(tmp_sheet.exists() && std::fs::metadata(&tmp_sheet).unwrap().len() > 2000);
    let _ = std::fs::remove_file(&tmp_sheet);

    // Verify --glb-only works cleanly without initializing GPU, and --fps 0 is rejected
    let tmp_glb = std::env::temp_dir().join("misen_cli_e2e.glb");
    let _ = std::fs::remove_file(&tmp_glb);
    let glb_out = Command::new(misen_bin())
        .args([
            "render",
            &example,
            "--glb",
            tmp_glb.to_str().unwrap(),
            "--fps",
            "10",
        ])
        .output()
        .expect("run misen render --glb");
    assert!(glb_out.status.success());
    assert!(String::from_utf8_lossy(&glb_out.stdout).contains("none (glb-only)"));
    assert!(tmp_glb.exists() && std::fs::metadata(&tmp_glb).unwrap().len() > 20_000);
    let _ = std::fs::remove_file(&tmp_glb);

    let bad_fps = Command::new(misen_bin())
        .args(["check", &example, "--fps", "0"])
        .output()
        .expect("run misen check --fps 0");
    assert!(!bad_fps.status.success());
    assert!(String::from_utf8_lossy(&bad_fps.stderr).contains("invalid --fps"));
}

#[test]
fn cli_stdin_default_omitted_input_works_for_check_and_render() {
    let script = r#"
stage = cyclorama(grey=0.84) | aspect(16:9) | light(preset=studio)
hero  = mannequin("female", at=(0, 0, 0)) | act("baduanjin", dur=1.2, root=in_place, hand_pose=dance)
shot1 = cam(lens=58) | orbit((0, 1.04, 0), r=6.0, yaw=4..16, h=1.04) | cut(dur=1.2)
"#;

    let mut chk = Command::new(misen_bin())
        .args(["check", "--strict", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn misen check");
    chk.stdin
        .as_mut()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let chk_out = chk.wait_with_output().unwrap();
    assert!(
        chk_out.status.success(),
        "stdin check failed: {}",
        String::from_utf8_lossy(&chk_out.stderr)
    );

    let tmp_sheet = std::env::temp_dir().join("misen_cli_stdin_sheet.png");
    let _ = std::fs::remove_file(&tmp_sheet);
    let mut ren = Command::new(misen_bin())
        .args([
            "render",
            "--strict",
            "--sheet",
            tmp_sheet.to_str().unwrap(),
            "--size",
            "320x180",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn misen render");
    ren.stdin
        .as_mut()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let ren_out = ren.wait_with_output().unwrap();
    assert!(
        ren_out.status.success(),
        "stdin render failed: {}",
        String::from_utf8_lossy(&ren_out.stderr)
    );
    assert!(tmp_sheet.exists() && std::fs::metadata(&tmp_sheet).unwrap().len() > 2000);
    let _ = std::fs::remove_file(&tmp_sheet);
}

#[test]
fn cli_all_bundled_examples_pass_strict_check_and_invalid_cli_flags_exit_2() {
    let examples_dir = format!("{}/../../examples", env!("CARGO_MANIFEST_DIR"));
    let mut checked = 0usize;
    for entry in std::fs::read_dir(&examples_dir).expect("read examples dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|s| s.to_str()) != Some("misen") {
            continue;
        }
        let out = Command::new(misen_bin())
            .args(["check", path.to_str().unwrap(), "--strict", "--json"])
            .output()
            .expect("run misen check --strict");
        assert!(
            out.status.success(),
            "example {} failed --strict:\nstdout={}\nstderr={}",
            path.display(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        checked += 1;
    }
    assert!(checked >= 6, "expected at least 6 example scripts");

    // CLI argument validation errors should exit with code 2
    let bad_kind = Command::new(misen_bin())
        .args(["assets", "--kind", "bogus"])
        .output()
        .expect("run misen assets --kind bogus");
    assert_eq!(bad_kind.status.code(), Some(2));

    let bad_size = Command::new(misen_bin())
        .args(["render", "--sheet", "out.png", "--size", "99999x99999"])
        .stdin(Stdio::null())
        .output()
        .expect("run misen render --size 99999x99999");
    assert_eq!(bad_size.status.code(), Some(2));
}
