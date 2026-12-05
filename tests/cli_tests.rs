use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn specc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_specc"))
}

#[test]
fn cli_help_version_and_std() {
    let help = specc().arg("--help").output().unwrap();
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("specc"));
    assert!(stdout.contains("check"));
    assert!(stdout.contains("build"));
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

    let std_show = specc().args(["std", "resilience"]).output().unwrap();
    assert!(std_show.status.success());
    assert!(String::from_utf8_lossy(&std_show.stdout).contains("enum TokenBucket"));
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
    assert!(fs::read_to_string(&holes_rs)
        .unwrap()
        .contains("impl Holes for AppHoles"));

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
    assert_eq!(fs::read_to_string(&holes_rs).unwrap(), "// custom user impl\n");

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
    assert!(tmp.join("Cargo.toml").exists());
    assert!(tmp.join("src/gen_spec.rs").exists());
    assert!(tmp.join("src/holes.rs").exists());
    assert!(tmp.join("src/main.rs").exists());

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
    assert!(!out.status.success(), "expected counterexample for uncoordinated TrafficLight");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("COUNTEREXAMPLE"), "stderr was:\n{}", stderr);
    assert!(stderr.contains("north_south.TimerElapsed -> Green"), "stderr was:\n{}", stderr);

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
    assert!(coord_out.contains("4 reachable states, 0 violations"), "stdout was:\n{}", coord_out);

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
