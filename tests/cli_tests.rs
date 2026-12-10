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

    // Help text documents `--reactive`
    let help = specc().arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--reactive"));

    let _ = fs::remove_dir_all(&tmp);
}
