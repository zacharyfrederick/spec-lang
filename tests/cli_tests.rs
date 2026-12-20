use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

fn specc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_specc"))
}

fn run_python_with_stdin(script: &str, stdin_data: &str) -> Output {
    let mut child = Command::new("python3")
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(stdin_data.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn cli_help_version_and_std() {
    let help = specc().arg("--help").output().unwrap();
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("specc"));
    assert!(stdout.contains("check"));
    assert!(stdout.contains("build"));
    assert!(stdout.contains("--serde"));
    assert!(stdout.contains("inspect"));
    assert!(stdout.contains("test"));
    assert!(stdout.contains("new"));
    assert!(stdout.contains("std"));

    let ver = specc().arg("--version").output().unwrap();
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).contains("specc 0.1.0"));

    let std_list = specc().arg("std").output().unwrap();
    assert!(std_list.status.success());
    let out = String::from_utf8_lossy(&std_list.stdout);
    assert!(out.contains("std::resilience"));
    assert!(out.contains("TokenBucket"));
    assert!(out.contains("std::sync"));
    assert!(out.contains("VersionedCache"));
    assert!(out.contains("std::flow"));
    assert!(out.contains("std::net"));
    assert!(out.contains("StreamCursor"));
    assert!(out.contains("std::ops"));
    assert!(out.contains("GracefulShutdown"));
    assert!(out.contains("std::ui"));
    assert!(out.contains("InputFocus"));
    assert!(out.contains("PointerCapture"));
    assert!(out.contains("EpochFetch"));
    assert!(out.contains("SyncedFeed"));
    assert!(out.contains("DraftSubmit"));
    assert!(out.contains("SavedDraft"));
    assert!(out.contains("Optimistic"));
    assert!(out.contains("ArmedCommit"));
    assert!(out.contains("StreamViewport"));

    let std_show = specc().args(["std", "resilience"]).output().unwrap();
    assert!(std_show.status.success());
    assert!(String::from_utf8_lossy(&std_show.stdout).contains("enum TokenBucket"));

    let std_ui = specc().args(["std", "ui"]).output().unwrap();
    assert!(std_ui.status.success());
    assert!(String::from_utf8_lossy(&std_ui.stdout).contains("enum EpochFetch<T>"));
}

#[test]
fn cli_check_directory_and_test_example() {
    let examples_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples");

    let check = specc().arg("check").arg(&examples_dir).output().unwrap();
    assert!(
        check.status.success(),
        "specc check examples/ failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let api_gw = examples_dir.join("api_gateway.spec");
    let test = specc().arg("test").arg(&api_gw).output().unwrap();
    assert!(
        test.status.success(),
        "specc test api_gateway.spec failed: {}",
        String::from_utf8_lossy(&test.stderr)
    );
    assert!(String::from_utf8_lossy(&test.stdout).contains("all 1 spec(s) compiled and passed"));
}

#[test]
fn cli_build_scaffolds_holes_and_respects_no_overwrite() {
    let tmp = std::env::temp_dir().join("specc_cli_build_holes");
    let _ = fs::remove_dir_all(&tmp);
    let out_rs = tmp.join("src/gen_spec.rs");
    let holes_rs = tmp.join("src/holes.rs");
    let spec = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/webhook_retrying.spec");

    let first = specc()
        .arg("build")
        .arg(&spec)
        .arg("-o")
        .arg(&out_rs)
        .arg("--holes")
        .arg(&holes_rs)
        .output()
        .unwrap();
    assert!(first.status.success());
    assert!(out_rs.exists());
    assert!(holes_rs.exists());
    assert!(
        fs::read_to_string(&holes_rs)
            .unwrap()
            .contains("impl Holes for AppHoles")
    );

    // Modify holes.rs and ensure a second build without --force does NOT clobber it
    fs::write(&holes_rs, "// custom user impl\n").unwrap();
    let second = specc()
        .arg("build")
        .arg(&spec)
        .arg("-o")
        .arg(&out_rs)
        .arg("--holes")
        .arg(&holes_rs)
        .output()
        .unwrap();
    assert!(second.status.success());
    assert_eq!(
        fs::read_to_string(&holes_rs).unwrap(),
        "// custom user impl\n"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_new_scaffolds_working_cargo_project() {
    let tmp = std::env::temp_dir().join("specc_cli_new_project");
    let _ = fs::remove_dir_all(&tmp);

    let created = specc().arg("new").arg(&tmp).output().unwrap();
    assert!(
        created.status.success(),
        "specc new failed: {}",
        String::from_utf8_lossy(&created.stderr)
    );
    assert!(tmp.join("app.spec").exists());
    assert!(tmp.join("CLAUDE.md").exists());
    assert!(tmp.join("Cargo.toml").exists());
    assert!(tmp.join("src/gen_spec.rs").exists());
    assert!(tmp.join("src/holes.rs").exists());
    assert!(tmp.join("src/main.rs").exists());

    // Scaffolded gen_spec.rs must pass `specc build --check` out of the box
    let sync_ok = specc()
        .args(["build", "--check"])
        .arg(tmp.join("app.spec"))
        .arg("-o")
        .arg(tmp.join("src/gen_spec.rs"))
        .output()
        .unwrap();
    assert!(
        sync_ok.status.success(),
        "specc build --check failed on freshly scaffolded project: {}",
        String::from_utf8_lossy(&sync_ok.stderr)
    );

    // Verify the scaffolded Cargo crate compiles and passes `cargo test` out of the box
    let cargo_test = Command::new("cargo")
        .arg("test")
        .arg("--manifest-path")
        .arg(tmp.join("Cargo.toml"))
        .output()
        .unwrap();
    assert!(
        cargo_test.status.success(),
        "cargo test failed in scaffolded project:\n{}",
        String::from_utf8_lossy(&cargo_test.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_verify_catches_traffic_light_counterexample_and_verifies_safe_spec() {
    let traffic = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/traffic_light.spec");
    let out = specc().arg("verify").arg(&traffic).output().unwrap();
    // Independent lights CAN violate !(north_south == Green && east_west == Green) in 1 step!
    assert!(
        !out.status.success(),
        "expected counterexample for uncoordinated TrafficLight"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("COUNTEREXAMPLE"), "stderr was:\n{}", stderr);
    assert!(
        stderr.contains("north_south.TimerElapsed -> Green"),
        "stderr was:\n{}",
        stderr
    );

    // Coordinated intersection with `atomic` steps is PROVEN safe (4 reachable states, 0 violations)
    let coord =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/coordinated_intersection.spec");
    let coord_ok = specc().arg("verify").arg(&coord).output().unwrap();
    assert!(
        coord_ok.status.success(),
        "expected coordinated_intersection.spec to verify cleanly: {}",
        String::from_utf8_lossy(&coord_ok.stderr)
    );
    let coord_out = String::from_utf8_lossy(&coord_ok.stdout);
    assert!(
        coord_out.contains("4 reachable states, 0 violations"),
        "stdout was:\n{}",
        coord_out
    );

    // IBKR BrokerSession with `atomic` handshake & drop is PROVEN safe (0 violations)
    let broker_spec =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/ibkr_order_entry/broker.spec");
    let broker_ok = specc().arg("verify").arg(&broker_spec).output().unwrap();
    assert!(
        broker_ok.status.success(),
        "expected ibkr_order_entry/broker.spec to verify cleanly: {}",
        String::from_utf8_lossy(&broker_ok.stderr)
    );
    assert!(String::from_utf8_lossy(&broker_ok.stdout).contains("0 violations"));

    // Safe single-machine spec passes `specc verify`
    let pos = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/position.spec");
    let ok = specc().arg("verify").arg(&pos).output().unwrap();
    assert!(
        ok.status.success(),
        "expected position.spec to verify cleanly: {}",
        String::from_utf8_lossy(&ok.stderr)
    );

    // `specc test --target python` works end-to-end
    let py_test = specc()
        .args(["test", "--target", "python"])
        .arg(&pos)
        .output()
        .unwrap();
    assert!(
        py_test.status.success(),
        "specc test --target python failed: {}",
        String::from_utf8_lossy(&py_test.stderr)
    );
}

#[test]
fn cli_build_check_detects_manual_edits_and_stale_specs() {
    let tmp = std::env::temp_dir().join("specc_cli_build_check");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let spec_path = tmp.join("app.spec");
    let out_rs = tmp.join("gen_spec.rs");
    let out_py = tmp.join("gen_spec.py");

    let spec_v1 = "enum Gate {\n    Closed -> Open on Unlock,\n    Open -> Closed on Lock,\n}\n";
    fs::write(&spec_path, spec_v1).unwrap();

    // Build both Rust and Python targets
    assert!(
        specc()
            .arg("build")
            .arg(&spec_path)
            .arg("-o")
            .arg(&out_rs)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        specc()
            .args(["build", "--target", "python"])
            .arg(&spec_path)
            .arg("-o")
            .arg(&out_py)
            .output()
            .unwrap()
            .status
            .success()
    );

    // 1. Both pass --check when in sync
    let ok_rs = specc()
        .args(["build", "--check"])
        .arg(&spec_path)
        .arg("-o")
        .arg(&out_rs)
        .output()
        .unwrap();
    assert!(
        ok_rs.status.success(),
        "{}",
        String::from_utf8_lossy(&ok_rs.stderr)
    );
    assert!(String::from_utf8_lossy(&ok_rs.stdout).contains("ok (in sync)"));

    let ok_py = specc()
        .args(["build", "--check", "--target", "python"])
        .arg(&spec_path)
        .arg("-o")
        .arg(&out_py)
        .output()
        .unwrap();
    assert!(
        ok_py.status.success(),
        "{}",
        String::from_utf8_lossy(&ok_py.stderr)
    );

    // 2. Hand-editing gen_spec.rs is caught as ManuallyModified
    let mut rs_content = fs::read_to_string(&out_rs).unwrap();
    rs_content.push_str("\n// sneaky manual edit\n");
    fs::write(&out_rs, rs_content).unwrap();

    let tampered = specc()
        .args(["build", "--check"])
        .arg(&spec_path)
        .arg("-o")
        .arg(&out_rs)
        .output()
        .unwrap();
    assert!(!tampered.status.success());
    assert!(
        String::from_utf8_lossy(&tampered.stderr).contains("manually modified"),
        "stderr was: {}",
        String::from_utf8_lossy(&tampered.stderr)
    );

    // 3. Editing app.spec without rebuilding is caught as StaleSpec (on Python file)
    let spec_v2 = "enum Gate {\n    Closed -> Open on Unlock,\n    Open -> Closed on Lock,\n    Jammed -> Closed on Reset,\n    * -> Jammed on Fault,\n}\n";
    fs::write(&spec_path, spec_v2).unwrap();

    let stale = specc()
        .args(["build", "--check", "--target", "python"])
        .arg(&spec_path)
        .arg("-o")
        .arg(&out_py)
        .output()
        .unwrap();
    assert!(!stale.status.success());
    assert!(
        String::from_utf8_lossy(&stale.stderr).contains("out of date"),
        "stderr was: {}",
        String::from_utf8_lossy(&stale.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_build_serde_flag_and_python_rejection() {
    let tmp = std::env::temp_dir().join("specc_cli_serde");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let spec = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/position.spec");
    let out_rs = tmp.join("position_serde.rs");

    // Default build has zero serde references
    let default_out = specc().args(["build"]).arg(&spec).output().unwrap();
    assert!(default_out.status.success());
    assert!(!String::from_utf8_lossy(&default_out.stdout).contains("serde::"));

    // `--serde` emits serde derives and passes `--check`
    let serde_build = specc()
        .args(["build", "--serde"])
        .arg(&spec)
        .arg("-o")
        .arg(&out_rs)
        .output()
        .unwrap();
    assert!(
        serde_build.status.success(),
        "specc build --serde failed: {}",
        String::from_utf8_lossy(&serde_build.stderr)
    );
    let content = fs::read_to_string(&out_rs).unwrap();
    assert!(content.contains("serde::Serialize, serde::Deserialize"));
    assert!(content.contains(
        "#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]\npub enum TransitionError"
    ));

    let sync_ok = specc()
        .args(["build", "--check"])
        .arg(&spec)
        .arg("-o")
        .arg(&out_rs)
        .output()
        .unwrap();
    assert!(
        sync_ok.status.success(),
        "specc build --check failed on --serde output: {}",
        String::from_utf8_lossy(&sync_ok.stderr)
    );

    // Combining `--serde` with `--target python` errors cleanly
    let bad = specc()
        .args(["build", "--target", "python", "--serde"])
        .arg(&spec)
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("--serde"),
        "stderr was: {}",
        String::from_utf8_lossy(&bad.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_inspect_outputs_valid_json() {
    let coord =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/coordinated_intersection.spec");
    let out = specc()
        .args(["inspect", "--json"])
        .arg(&coord)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "specc inspect failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let py = run_python_with_stdin(
        "import json, sys; d = json.load(sys.stdin); assert d['machines'][0]['name'] == 'TrafficLight'; assert len(d['systems'][0]['atomics']) == 4",
        &stdout,
    );
    assert!(
        py.status.success(),
        "inspect output was not valid JSON:\nstderr: {}\nstdout:\n{}",
        String::from_utf8_lossy(&py.stderr),
        stdout
    );

    // Default (without explicit --json flag) also outputs JSON
    let out_default = specc().args(["inspect"]).arg(&coord).output().unwrap();
    assert!(out_default.status.success());
    assert_eq!(out_default.stdout, out.stdout);
}

#[test]
fn cli_test_passes_on_types_and_helpers_only_library_module() {
    let tmp = std::env::temp_dir().join("specc_cli_types_only_lib");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let spec_path = tmp.join("types.spec");
    fs::write(
        &spec_path,
        r#"
type PriceMicros = i64;
type QtyCenti = i64;

type NormalizedQuote {
    bid_micros: PriceMicros,
    ask_micros: PriceMicros,
}

fn is_valid_tick(price_micros: PriceMicros, tick_size_micros: PriceMicros) -> bool =
    tick_size_micros > 0 && price_micros > 0 && (price_micros % tick_size_micros) == 0;
"#,
    )
    .unwrap();

    let rust_test = specc().arg("test").arg(&spec_path).output().unwrap();
    assert!(
        rust_test.status.success(),
        "specc test failed on types-only library module:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&rust_test.stdout),
        String::from_utf8_lossy(&rust_test.stderr)
    );

    let py_test = specc()
        .args(["test", "--target", "python"])
        .arg(&spec_path)
        .output()
        .unwrap();
    assert!(
        py_test.status.success(),
        "specc test --target python failed on types-only library module:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&py_test.stdout),
        String::from_utf8_lossy(&py_test.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_verify_test_and_inspect_safety_interlock_example() {
    let interlock =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/safety_interlock.spec");

    let verify = specc().arg("verify").arg(&interlock).output().unwrap();
    assert!(
        verify.status.success(),
        "specc verify safety_interlock.spec failed:\n{}",
        String::from_utf8_lossy(&verify.stderr)
    );
    assert!(String::from_utf8_lossy(&verify.stdout).contains("0 violations"));

    let rust_test = specc().arg("test").arg(&interlock).output().unwrap();
    assert!(
        rust_test.status.success(),
        "specc test safety_interlock.spec failed:\n{}",
        String::from_utf8_lossy(&rust_test.stderr)
    );

    let py_test = specc()
        .args(["test", "--target", "python"])
        .arg(&interlock)
        .output()
        .unwrap();
    assert!(
        py_test.status.success(),
        "specc test --target python safety_interlock.spec failed:\n{}",
        String::from_utf8_lossy(&py_test.stderr)
    );

    let inspect = specc()
        .args(["inspect", "--json"])
        .arg(&interlock)
        .output()
        .unwrap();
    assert!(inspect.status.success());
    let stdout = String::from_utf8_lossy(&inspect.stdout);
    let py = run_python_with_stdin(
        "import json, sys; d = json.load(sys.stdin); a = {x['name']: x for x in d['systems'][0]['atomics']}; assert a['OpenModal']['requires'] == ['focus != ModalLocked']; assert a['OpenModal']['steps'][0]['from'] == '*'",
        &stdout,
    );
    assert!(
        py.status.success(),
        "cli inspect safety_interlock JSON invalid:\n{}",
        String::from_utf8_lossy(&py.stderr)
    );
}

#[test]
fn cli_verify_test_and_inspect_perp_terminal_ux_example() {
    let ux_spec = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/perp_terminal_ux.spec");

    let verify = specc().arg("verify").arg(&ux_spec).output().unwrap();
    assert!(
        verify.status.success(),
        "specc verify perp_terminal_ux.spec failed:\n{}",
        String::from_utf8_lossy(&verify.stderr)
    );
    let verify_out = String::from_utf8_lossy(&verify.stdout);
    let verify_err = String::from_utf8_lossy(&verify.stderr);
    assert!(verify_out.contains("PerpTerminalUx"));
    assert!(verify_out.contains("AccountPanelUx"));
    assert!(verify_out.contains("0 violations"));
    assert!(
        verify_err.trim().is_empty(),
        "unexpected warnings from specc verify perp_terminal_ux.spec:\n{}",
        verify_err
    );

    let rust_test = specc().arg("test").arg(&ux_spec).output().unwrap();
    assert!(
        rust_test.status.success(),
        "specc test perp_terminal_ux.spec failed:\n{}",
        String::from_utf8_lossy(&rust_test.stderr)
    );

    let py_test = specc()
        .args(["test", "--target", "python"])
        .arg(&ux_spec)
        .output()
        .unwrap();
    assert!(
        py_test.status.success(),
        "specc test --target python perp_terminal_ux.spec failed:\n{}",
        String::from_utf8_lossy(&py_test.stderr)
    );

    let inspect = specc()
        .args(["inspect", "--json"])
        .arg(&ux_spec)
        .output()
        .unwrap();
    assert!(inspect.status.success());
    let stdout = String::from_utf8_lossy(&inspect.stdout);
    let py = run_python_with_stdin(
        "import json, sys; d = json.load(sys.stdin); names = {s['name'] for s in d['systems']}; assert names == {'PerpTerminalUx', 'AccountPanelUx'}",
        &stdout,
    );
    assert!(
        py.status.success(),
        "cli inspect perp_terminal_ux JSON invalid:\n{}",
        String::from_utf8_lossy(&py.stderr)
    );
}

#[test]
fn cli_build_reactive_leptos_flag_and_rejections() {
    let tmp = std::env::temp_dir().join("specc_cli_reactive_leptos");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let spec = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/perp_trader/terminal.spec");
    let out_rs = tmp.join("terminal_leptos.rs");

    // Default build has zero leptos references
    let default_out = specc().args(["build"]).arg(&spec).output().unwrap();
    assert!(default_out.status.success());
    assert!(!String::from_utf8_lossy(&default_out.stdout).contains("leptos::"));

    // `--reactive leptos --reactive-cfg leptos --holes` emits ReadSignal/WriteSignal Store structs,
    // feature gates, async category-split holes scaffold, and passes `--check`
    let holes_rs = tmp.join("holes.rs");
    let build = specc()
        .args([
            "build",
            "--serde",
            "--reactive",
            "leptos",
            "--reactive-cfg",
            "leptos",
        ])
        .arg(&spec)
        .arg("-o")
        .arg(&out_rs)
        .arg("--holes")
        .arg(&holes_rs)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "specc build --reactive leptos failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let content = fs::read_to_string(&out_rs).unwrap();
    assert!(content.contains("#[cfg(feature = \"leptos\")]"));
    assert!(content.contains("pub struct PerpTerminalStore"));
    assert!(content.contains("leptos::prelude::ReadSignal"));
    assert!(content.contains("pub fn can_arm_one_click_ladder(self) -> bool"));
    assert!(content.contains("pub fn can_arm_one_click_ladder_untracked(self) -> bool"));
    assert!(content.contains("pub fn open_modal_audited("));
    assert!(!content.contains("leptos::prelude::batch"));

    let holes_content = fs::read_to_string(&holes_rs).unwrap();
    assert!(holes_content.contains("impl PureHoles for AppHoles"));
    assert!(holes_content.contains("impl EffectHoles for AppHoles"));
    assert!(holes_content.contains("impl AsyncHoles for AppHoles"));
    assert!(holes_content.contains("async fn "));

    let sync_ok = specc()
        .args(["build", "--check"])
        .arg(&spec)
        .arg("-o")
        .arg(&out_rs)
        .output()
        .unwrap();
    assert!(
        sync_ok.status.success(),
        "specc build --check failed on --reactive leptos output: {}",
        String::from_utf8_lossy(&sync_ok.stderr)
    );

    // `--reactive-cfg` without `--reactive` errors cleanly
    let bad_cfg = specc()
        .args(["build", "--reactive-cfg", "leptos"])
        .arg(&spec)
        .output()
        .unwrap();
    assert!(!bad_cfg.status.success());
    assert!(
        String::from_utf8_lossy(&bad_cfg.stderr).contains("--reactive-cfg"),
        "stderr was: {}",
        String::from_utf8_lossy(&bad_cfg.stderr)
    );

    // Combining `--reactive leptos` with `--target python` errors cleanly
    let bad_py = specc()
        .args(["build", "--target", "python", "--reactive", "leptos"])
        .arg(&spec)
        .output()
        .unwrap();
    assert!(!bad_py.status.success());
    assert!(
        String::from_utf8_lossy(&bad_py.stderr).contains("--reactive"),
        "stderr was: {}",
        String::from_utf8_lossy(&bad_py.stderr)
    );

    // Unknown `--reactive` target errors cleanly
    let bad_target = specc()
        .args(["build", "--reactive", "react"])
        .arg(&spec)
        .output()
        .unwrap();
    assert!(!bad_target.status.success());
    assert!(
        String::from_utf8_lossy(&bad_target.stderr).contains("unsupported reactive target"),
        "stderr was: {}",
        String::from_utf8_lossy(&bad_target.stderr)
    );

    // Help text documents `--reactive`, `--external-std`, `--external-mod`, and `std emit`
    let help = specc().arg("--help").output().unwrap();
    assert!(help.status.success());
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(help_out.contains("--reactive"));
    assert!(help_out.contains("--external-std"));
    assert!(help_out.contains("--external-mod"));
    assert!(help_out.contains("emit"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_external_flags_validation_and_python_rejection() {
    let spec = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/position.spec");

    // Python target rejects `--external-std` with exit code 1
    let py_std = specc()
        .args([
            "build",
            "--target",
            "python",
            "--external-std",
            "crate::std_modules",
        ])
        .arg(&spec)
        .output()
        .unwrap();
    assert_eq!(py_std.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&py_std.stderr).contains("--external-std"),
        "stderr was: {}",
        String::from_utf8_lossy(&py_std.stderr)
    );

    // Python target rejects `--external-mod` with exit code 1
    let py_mod = specc()
        .args([
            "build",
            "--target",
            "python",
            "--external-mod",
            "common=crate::gen_common",
        ])
        .arg(&spec)
        .output()
        .unwrap();
    assert_eq!(py_mod.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&py_mod.stderr).contains("--external-mod"),
        "stderr was: {}",
        String::from_utf8_lossy(&py_mod.stderr)
    );

    // Invalid / empty Rust module paths exit with code 1
    for bad_path in ["", "crate::", "crate::bad-seg", "123::abc"] {
        let out = specc()
            .args(["build", "--external-std", bad_path])
            .arg(&spec)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected exit code 1 for --external-std '{}'",
            bad_path
        );
    }

    // Invalid `--external-mod` syntax exits with code 1
    for bad_mod in [
        "common",
        "=crate::gen_common",
        "common=",
        "std::sync=crate::std_modules::std_sync",
        "common=crate::bad-path",
    ] {
        let out = specc()
            .args(["build", "--external-mod", bad_mod])
            .arg(&spec)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected exit code 1 for --external-mod '{}'",
            bad_mod
        );
    }

    // `specc std emit --check` without `-o` exits with code 1
    let no_out = specc().args(["std", "emit", "--check"]).output().unwrap();
    assert_eq!(no_out.status.code(), Some(1));
}

#[test]
fn cli_std_emit_and_external_module_dedup_e2e_nominal_type_identity() {
    let tmp = std::env::temp_dir().join("specc_cli_external_dedup_e2e");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // Create a transitive helper imported ONLY by `common.spec` (must NOT be re-inlined into `gen_a`/`gen_b`)
    fs::write(
        tmp.join("internal_helper.spec"),
        r#"
type InternalId = u64;
"#,
    )
    .unwrap();

    // Shared local module `common.spec` (also uses `self::internal_helper` and `std::resilience`)
    fs::write(
        tmp.join("common.spec"),
        r#"
use self::internal_helper::InternalId;
use std::resilience::CircuitBreaker;

type PrincipalKind = OrgOwner | ExternalGuest;

type SharedType {
    id: InternalId,
    kind: PrincipalKind,
}

enum SharedStatus {
    Idle -> Active on Activate,
    Active -> Done on Finish,
    Done -> !,
}

system CommonHealth {
    breaker: CircuitBreaker,
}
"#,
    )
    .unwrap();

    // Spec A sharing `self::common` and `std::sync` (with atomic stepping BOTH externalized modules!)
    fs::write(
        tmp.join("spec_a.spec"),
        r#"
use self::common::{SharedType, PrincipalKind, SharedStatus};
use std::sync::VersionedCache;

system ServiceA {
    item: SharedType,
    status: SharedStatus = Idle,
    cache: VersionedCache<u64> = Empty,

    atomic ActivateAndFetch {
        status: Idle -> Active on Activate;
        cache: Empty -> Loading on Fetch;
    }
}
"#,
    )
    .unwrap();

    // Spec B also sharing `self::common` and `std::sync`
    fs::write(
        tmp.join("spec_b.spec"),
        r#"
use self::common::{SharedType, PrincipalKind, SharedStatus};
use std::sync::VersionedCache;

system ServiceB {
    item: SharedType,
    status: SharedStatus = Idle,
    cache: VersionedCache<u64> = Empty,
}
"#,
    )
    .unwrap();

    let std_rs = tmp.join("std_modules.rs");
    let common_rs = tmp.join("gen_common.rs");
    let a_rs = tmp.join("gen_a.rs");
    let b_rs = tmp.join("gen_b.rs");

    // 1. Emit shared `std_modules.rs` and verify `--check`
    let emit_std = specc()
        .args(["std", "emit", "-o"])
        .arg(&std_rs)
        .output()
        .unwrap();
    assert!(
        emit_std.status.success(),
        "specc std emit failed:\n{}",
        String::from_utf8_lossy(&emit_std.stderr)
    );

    let std_check_ok = specc()
        .args(["std", "emit", "--check", "-o"])
        .arg(&std_rs)
        .output()
        .unwrap();
    assert!(
        std_check_ok.status.success(),
        "specc std emit --check failed:\n{}",
        String::from_utf8_lossy(&std_check_ok.stderr)
    );

    // `--serde` flag drift on `specc std emit --check` must fail
    let std_check_drift = specc()
        .args(["std", "emit", "--serde", "--check", "-o"])
        .arg(&std_rs)
        .output()
        .unwrap();
    assert!(!std_check_drift.status.success());

    // Manual edit to `std_modules.rs` must fail `--check`
    let std_orig = fs::read_to_string(&std_rs).unwrap();
    fs::write(&std_rs, format!("{std_orig}\n// tampered\n")).unwrap();
    let std_check_tampered = specc()
        .args(["std", "emit", "--check", "-o"])
        .arg(&std_rs)
        .output()
        .unwrap();
    assert!(!std_check_tampered.status.success());
    assert!(String::from_utf8_lossy(&std_check_tampered.stderr).contains("manually modified"));
    fs::write(&std_rs, &std_orig).unwrap();

    // 2. Build `gen_common.rs` with `--external-std crate::std_modules`
    let build_common = specc()
        .args(["build", "--external-std", "crate::std_modules"])
        .arg(tmp.join("common.spec"))
        .arg("-o")
        .arg(&common_rs)
        .output()
        .unwrap();
    assert!(
        build_common.status.success(),
        "build common.spec failed:\n{}",
        String::from_utf8_lossy(&build_common.stderr)
    );

    // 3. Build `gen_a.rs` and `gen_b.rs` with `--external-std` and `--external-mod`
    for (spec_name, out_file) in [("spec_a.spec", &a_rs), ("spec_b.spec", &b_rs)] {
        let build = specc()
            .args([
                "build",
                "--external-std",
                "crate::std_modules",
                "--external-mod",
                "common=crate::gen_common",
            ])
            .arg(tmp.join(spec_name))
            .arg("-o")
            .arg(out_file)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "build {} failed:\n{}",
            spec_name,
            String::from_utf8_lossy(&build.stderr)
        );
    }

    // Verify `gen_a.rs` uses `pub use` re-exports and did NOT inline `mod_common`, `std_sync`,
    // `std_resilience`, or `mod_internal_helper` (transitive dep of externalized `common`)!
    let a_content = fs::read_to_string(&a_rs).unwrap();
    assert!(a_content.contains("pub use crate::std_modules::std_sync;"));
    assert!(a_content.contains("pub use crate::gen_common as mod_common;"));
    assert!(!a_content.contains("pub mod mod_common {"));
    assert!(!a_content.contains("pub mod std_sync {"));
    assert!(!a_content.contains("pub mod std_resilience {"));
    assert!(!a_content.contains("pub mod mod_internal_helper {"));
    assert!(!a_content.contains("std_resilience"));
    assert!(!a_content.contains("mod_internal_helper"));

    // 4. Verify `specc build --check` passes with matching flags and fails on flag drift
    let check_a_ok = specc()
        .args([
            "build",
            "--check",
            "--external-std",
            "crate::std_modules",
            "--external-mod",
            "common=crate::gen_common",
        ])
        .arg(tmp.join("spec_a.spec"))
        .arg("-o")
        .arg(&a_rs)
        .output()
        .unwrap();
    assert!(
        check_a_ok.status.success(),
        "build --check failed with matching external flags:\n{}",
        String::from_utf8_lossy(&check_a_ok.stderr)
    );

    // Omitting `--external-mod` must fail `--check`
    let check_a_missing = specc()
        .args(["build", "--check", "--external-std", "crate::std_modules"])
        .arg(tmp.join("spec_a.spec"))
        .arg("-o")
        .arg(&a_rs)
        .output()
        .unwrap();
    assert!(!check_a_missing.status.success());

    // Changing `--external-mod` path must fail `--check`
    let check_a_drift = specc()
        .args([
            "build",
            "--check",
            "--external-std",
            "crate::std_modules",
            "--external-mod",
            "common=crate::other_common",
        ])
        .arg(tmp.join("spec_a.spec"))
        .arg("-o")
        .arg(&a_rs)
        .output()
        .unwrap();
    assert!(!check_a_drift.status.success());

    // Changing `--external-std` path must fail `--check`
    let check_std_drift = specc()
        .args([
            "build",
            "--check",
            "--external-std",
            "crate::other_std",
            "--external-mod",
            "common=crate::gen_common",
        ])
        .arg(tmp.join("spec_a.spec"))
        .arg("-o")
        .arg(&a_rs)
        .output()
        .unwrap();
    assert!(!check_std_drift.status.success());

    // 5. Compile all 4 generated files together into ONE Rust crate with `-D warnings` and run tests
    let lib_rs = tmp.join("lib.rs");
    fs::write(
        &lib_rs,
        r#"
pub mod std_modules;
pub mod gen_common;
pub mod gen_a;
pub mod gen_b;

#[cfg(test)]
mod nominal_identity_tests {
    use crate::{gen_a, gen_b, gen_common, std_modules};

    #[test]
    fn shared_local_and_std_types_are_nominally_identical() {
        let a_val = gen_a::mod_common::SharedType {
            id: 42,
            kind: gen_a::PrincipalKind::OrgOwner,
        };
        // Nominal type identity across gen_a, gen_b, and gen_common (zero conversion!)
        let b_val: gen_b::mod_common::SharedType = a_val;
        let common_val: gen_common::SharedType = b_val.clone();
        assert_eq!(common_val.id, 42);

        let a_cache: gen_a::std_sync::VersionedCache<u64> = gen_a::VersionedCache::Empty;
        let b_cache: gen_b::std_sync::VersionedCache<u64> = a_cache;
        let std_cache: std_modules::std_sync::VersionedCache<u64> = b_cache;
        assert_eq!(std_cache.state_name(), "Empty");

        // Shared TransitionError + atomic stepping across externalized std::sync + self::common!
        let mut svc_a = gen_a::ServiceA::new(common_val.clone()).expect("init svc_a");
        svc_a.activate_and_fetch().expect("atomic across external std + local mod");
        assert_eq!(svc_a.status, gen_b::SharedStatus::Active);
        assert_eq!(svc_a.cache, gen_b::VersionedCache::Loading);

        // Second call fails with unified TransitionError nominally identical across modules
        let err_a: gen_a::TransitionError = svc_a.activate_and_fetch().unwrap_err();
        let err_b: gen_b::TransitionError = err_a;
        let _err_std: std_modules::TransitionError = err_b;

        let svc_b = gen_b::ServiceB::new(common_val).expect("init svc_b");
        assert_eq!(svc_b.item, svc_a.item);
    }
}
"#,
    )
    .unwrap();

    let bin_path = tmp.join("dedup_e2e_test_bin");
    let rustc = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&lib_rs)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        rustc.status.success(),
        "rustc -D warnings failed on external-std + external-mod crate:\n{}",
        String::from_utf8_lossy(&rustc.stderr)
    );

    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "dedup e2e test binary failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_wire_codecs_example_and_external_mod_reexport_e2e() {
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/wire_codecs.spec");

    // 1. specc check / test (rust + python) / inspect on examples/wire_codecs.spec
    let chk = specc().arg("check").arg(&example).output().unwrap();
    assert!(
        chk.status.success(),
        "specc check wire_codecs.spec failed:\n{}",
        String::from_utf8_lossy(&chk.stderr)
    );

    let test_rs = specc().arg("test").arg(&example).output().unwrap();
    assert!(
        test_rs.status.success(),
        "specc test wire_codecs.spec failed:\n{}",
        String::from_utf8_lossy(&test_rs.stderr)
    );

    let test_py = specc()
        .args(["test", "--target", "python"])
        .arg(&example)
        .output()
        .unwrap();
    assert!(
        test_py.status.success(),
        "specc test --target python wire_codecs.spec failed:\n{}",
        String::from_utf8_lossy(&test_py.stderr)
    );

    let inspect = specc()
        .args(["inspect", "--json"])
        .arg(&example)
        .output()
        .unwrap();
    assert!(inspect.status.success());
    let inspect_stdout = String::from_utf8_lossy(&inspect.stdout);
    assert!(inspect_stdout.contains("\"market:read\""));
    assert!(inspect_stdout.contains("\"pending_approval\""));

    // 2. Verify #[wire(...)] works seamlessly across --external-mod + --external-std
    let tmp = std::env::temp_dir().join("specc_cli_wire_external_e2e");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    fs::write(
        tmp.join("common.spec"),
        r#"
#[wire(snake_case)]
type WorkKind = BatchImport | #[wire("live:stream")] LiveStream;

type JobMeta {
    kind: WorkKind,
}
"#,
    )
    .unwrap();

    fs::write(
        tmp.join("consumer.spec"),
        r#"
use self::common::{WorkKind, JobMeta};
use std::resilience::CircuitBreaker;

system Worker {
    meta: JobMeta,
    kind: WorkKind = BatchImport,
    breaker: CircuitBreaker,
}
"#,
    )
    .unwrap();

    let std_rs = tmp.join("std_modules.rs");
    let common_rs = tmp.join("gen_common.rs");
    let consumer_rs = tmp.join("gen_consumer.rs");

    assert!(
        specc()
            .args(["std", "emit", "-o"])
            .arg(&std_rs)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        specc()
            .args(["build", "--only-types"])
            .arg(tmp.join("common.spec"))
            .arg("-o")
            .arg(&common_rs)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        specc()
            .args([
                "build",
                "--external-std",
                "crate::std_modules",
                "--external-mod",
                "common=crate::gen_common",
            ])
            .arg(tmp.join("consumer.spec"))
            .arg("-o")
            .arg(&consumer_rs)
            .output()
            .unwrap()
            .status
            .success()
    );

    let lib_rs = tmp.join("lib.rs");
    fs::write(
        &lib_rs,
        r#"
pub mod std_modules;
pub mod gen_common;
pub mod gen_consumer;

#[cfg(test)]
mod wire_external_tests {
    use crate::{gen_common, gen_consumer};
    use core::str::FromStr;

    #[test]
    fn reexported_wire_enum_exposes_codecs_and_nominal_identity() {
        let k: gen_consumer::WorkKind = gen_common::WorkKind::LiveStream;
        assert_eq!(k.as_str(), "live:stream");
        assert_eq!(k.to_string(), "live:stream");
        assert_eq!(gen_consumer::WorkKind::from_str("batch_import"), Ok(gen_common::WorkKind::BatchImport));
        assert_eq!(gen_consumer::WorkKind::ALL.len(), 2);
    }
}
"#,
    )
    .unwrap();

    let bin_path = tmp.join("wire_ext_bin");
    let rustc = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&lib_rs)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        rustc.status.success(),
        "rustc -D warnings failed on wire + external-mod crate:\n{}",
        String::from_utf8_lossy(&rustc.stderr)
    );
    let run = Command::new(&bin_path).output().unwrap();
    assert!(run.status.success());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_scoped_codegen_only_types_and_only_system_flags_and_drift() {
    let tmp = std::env::temp_dir().join("specc_cli_scoped_codegen");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    fs::write(
        tmp.join("common.spec"),
        r#"
#[wire(kebab_case)]
type SharedRole = ReadOnly | FullAccess;

type SharedRecord {
    role: SharedRole,
}
"#,
    )
    .unwrap();

    let spec_path = tmp.join("multi.spec");
    fs::write(
        &spec_path,
        r#"
use self::common::{SharedRole, SharedRecord};
use std::resilience::CircuitBreaker;
use std::sync::Lease;

type DomainCfg {
    record: SharedRecord,
}

fn is_full(r: SharedRole) -> bool = r == SharedRole::FullAccess;

enum GateA {
    Closed -> Open on Unlock,
    Open -> Closed on Lock,
}

enum GateB {
    Idle -> Busy on Acquire,
    Busy -> Idle on Release,
}

system SystemA {
    cfg: DomainCfg,
    gate_a: GateA = Closed,
    breaker: CircuitBreaker,
}

system SystemB {
    cfg: DomainCfg,
    gate_b: GateB = Idle,
    lease: Lease,
}
"#,
    )
    .unwrap();

    // 1. Mutual exclusion & target rejections (all exit code 1)
    let conflict = specc()
        .args(["build", "--only-types", "--only-system", "SystemA"])
        .arg(&spec_path)
        .output()
        .unwrap();
    assert_eq!(conflict.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("--only-types"));

    let reactive_conflict = specc()
        .args(["build", "--only-types", "--reactive", "leptos"])
        .arg(&spec_path)
        .output()
        .unwrap();
    assert_eq!(reactive_conflict.status.code(), Some(1));

    let py_only_types = specc()
        .args(["build", "--target", "python", "--only-types"])
        .arg(&spec_path)
        .output()
        .unwrap();
    assert_eq!(py_only_types.status.code(), Some(1));

    let py_only_sys = specc()
        .args(["build", "--target", "python", "--only-system", "SystemA"])
        .arg(&spec_path)
        .output()
        .unwrap();
    assert_eq!(py_only_sys.status.code(), Some(1));

    let unknown_sys = specc()
        .args(["build", "--only-system", "DoesNotExist"])
        .arg(&spec_path)
        .output()
        .unwrap();
    assert_eq!(unknown_sys.status.code(), Some(1));
    let unknown_err = String::from_utf8_lossy(&unknown_sys.stderr);
    assert!(
        unknown_err.contains("unknown system 'DoesNotExist'")
            && unknown_err.contains("SystemA")
            && unknown_err.contains("SystemB"),
        "unexpected stderr: {}",
        unknown_err
    );

    // 2. Build --only-types + --external-std + --external-mod and verify --check + drift
    let std_rs = tmp.join("std_modules.rs");
    let common_rs = tmp.join("gen_common.rs");
    let types_rs = tmp.join("gen_types.rs");
    let sys_a_rs = tmp.join("gen_sys_a.rs");
    let sys_both_rs = tmp.join("gen_sys_both.rs");

    assert!(
        specc()
            .args(["std", "emit", "-o"])
            .arg(&std_rs)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        specc()
            .args(["build", "--only-types"])
            .arg(tmp.join("common.spec"))
            .arg("-o")
            .arg(&common_rs)
            .output()
            .unwrap()
            .status
            .success()
    );

    let build_types = specc()
        .args([
            "build",
            "--only-types",
            "--external-std",
            "crate::std_modules",
            "--external-mod",
            "common=crate::gen_common",
        ])
        .arg(&spec_path)
        .arg("-o")
        .arg(&types_rs)
        .output()
        .unwrap();
    assert!(
        build_types.status.success(),
        "build --only-types failed:\n{}",
        String::from_utf8_lossy(&build_types.stderr)
    );

    // Verify types_rs emits ONLY referenced external module `common` (NOT std_resilience / std_sync / TransitionError)
    let types_src = fs::read_to_string(&types_rs).unwrap();
    assert!(types_src.contains("pub use crate::gen_common as mod_common;"));
    assert!(!types_src.contains("std_modules"));
    assert!(!types_src.contains("TransitionError"));
    assert!(!types_src.contains("pub struct SystemA"));
    assert!(!types_src.contains("pub enum GateA"));

    // --check passes with matching --only-types and fails if omitted
    assert!(
        specc()
            .args([
                "build",
                "--check",
                "--only-types",
                "--external-std",
                "crate::std_modules",
                "--external-mod",
                "common=crate::gen_common",
            ])
            .arg(&spec_path)
            .arg("-o")
            .arg(&types_rs)
            .output()
            .unwrap()
            .status
            .success()
    );
    let types_drift = specc()
        .args([
            "build",
            "--check",
            "--external-std",
            "crate::std_modules",
            "--external-mod",
            "common=crate::gen_common",
        ])
        .arg(&spec_path)
        .arg("-o")
        .arg(&types_rs)
        .output()
        .unwrap();
    assert_eq!(types_drift.status.code(), Some(1));

    // 3. Build --only-system SystemA and repeatable --only-system SystemA --only-system SystemB
    assert!(
        specc()
            .args([
                "build",
                "--only-system",
                "SystemA",
                "--external-std",
                "crate::std_modules",
                "--external-mod",
                "common=crate::gen_common",
            ])
            .arg(&spec_path)
            .arg("-o")
            .arg(&sys_a_rs)
            .output()
            .unwrap()
            .status
            .success()
    );
    let sys_a_src = fs::read_to_string(&sys_a_rs).unwrap();
    assert!(sys_a_src.contains("pub use crate::std_modules::std_resilience;"));
    assert!(!sys_a_src.contains("std_sync"));
    assert!(sys_a_src.contains("pub struct SystemA"));
    assert!(sys_a_src.contains("pub enum GateA"));
    assert!(!sys_a_src.contains("pub struct SystemB"));
    assert!(!sys_a_src.contains("pub enum GateB"));

    // --check passes with matching --only-system SystemA and fails when drifted to SystemB or omitted
    assert!(
        specc()
            .args([
                "build",
                "--check",
                "--only-system",
                "SystemA",
                "--external-std",
                "crate::std_modules",
                "--external-mod",
                "common=crate::gen_common",
            ])
            .arg(&spec_path)
            .arg("-o")
            .arg(&sys_a_rs)
            .output()
            .unwrap()
            .status
            .success()
    );
    let sys_drift = specc()
        .args([
            "build",
            "--check",
            "--only-system",
            "SystemB",
            "--external-std",
            "crate::std_modules",
            "--external-mod",
            "common=crate::gen_common",
        ])
        .arg(&spec_path)
        .arg("-o")
        .arg(&sys_a_rs)
        .output()
        .unwrap();
    assert_eq!(sys_drift.status.code(), Some(1));

    // Repeatable --only-system works in any order and shares canonical hash
    assert!(
        specc()
            .args([
                "build",
                "--only-system",
                "SystemB",
                "--only-system=SystemA",
                "--external-std",
                "crate::std_modules",
                "--external-mod",
                "common=crate::gen_common",
            ])
            .arg(&spec_path)
            .arg("-o")
            .arg(&sys_both_rs)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        specc()
            .args([
                "build",
                "--check",
                "--only-system",
                "SystemA",
                "--only-system",
                "SystemB",
                "--external-std",
                "crate::std_modules",
                "--external-mod",
                "common=crate::gen_common",
            ])
            .arg(&spec_path)
            .arg("-o")
            .arg(&sys_both_rs)
            .output()
            .unwrap()
            .status
            .success()
    );

    // 4. Compile ALL generated modules together into one crate with `--crate-type=lib -D warnings`
    let lib_rs = tmp.join("lib.rs");
    fs::write(
        &lib_rs,
        r#"
pub mod std_modules;
pub mod gen_common;
pub mod gen_types;
pub mod gen_sys_a;
pub mod gen_sys_both;
"#,
    )
    .unwrap();
    let rlib = tmp.join("libscoped.rlib");
    let rustc = Command::new("rustc")
        .args(["--edition=2024", "--crate-type=lib", "-D", "warnings"])
        .arg(&lib_rs)
        .arg("-o")
        .arg(&rlib)
        .output()
        .unwrap();
    assert!(
        rustc.status.success(),
        "rustc --crate-type=lib -D warnings failed on scoped crate:\n{}",
        String::from_utf8_lossy(&rustc.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}
