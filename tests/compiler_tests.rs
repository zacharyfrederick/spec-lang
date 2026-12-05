use std::fs;
use std::path::PathBuf;
use std::process::Command;

use spec_lang::{check_source, compile_to_rust};

fn repo_file(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {}", path.display(), e))
}

#[test]
fn all_repo_specs_pass_check() {
    let specs = [
        "docs/compiler.spec",
        "examples/position.spec",
        "examples/traffic_light.spec",
        "examples/webhook_retrying.spec",
        "examples/order_execution.spec",
        "examples/ingestion_pipeline.spec",
    ];

    for rel in specs {
        let src = repo_file(rel);
        if let Err(errs) = check_source(&src) {
            panic!("spec '{}' failed check:\n{}", rel, errs.join("\n"));
        }
    }
}

#[test]
fn rejects_unknown_target_state() {
    let src = r#"
        enum Bad {
            Start -> Ghost on Go,
        }
    "#;
    let errs = check_source(src).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("unknown state 'Ghost'")));
}

#[test]
fn rejects_unreachable_state() {
    let src = r#"
        enum Bad {
            Start -> Done on Finish,
            Done -> !,
            Orphan -> Done on Rescue,
        }
    "#;
    let errs = check_source(src).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("Unreachable state 'Bad::Orphan'")));
}

#[test]
fn rejects_outgoing_transition_from_terminal_state() {
    let src = r#"
        enum Bad {
            Start -> Done on Finish,
            Done -> ! -> Start on Reopen,
        }
    "#;
    let errs = check_source(src).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("Terminal state 'Bad::Done'")));
}

#[test]
fn rejects_invariant_for_nonexistent_transition() {
    let src = r#"
        enum Light {
            Red -> Green on Tick,
            Green -> Red on Tick,
        }
        invariant Light {
            Red -> Red { true; }
        }
    "#;
    let errs = check_source(src).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.contains("does not match any declared transition")));
}

#[test]
fn generated_examples_compile_and_enforce_guards_and_invariants() {
    let tmp = std::env::temp_dir().join("spec_lang_e2e_v1");
    fs::create_dir_all(&tmp).unwrap();

    for (name, rel) in [
        ("position", "examples/position.spec"),
        ("traffic_light", "examples/traffic_light.spec"),
        ("webhook_retrying", "examples/webhook_retrying.spec"),
        ("order_execution", "examples/order_execution.spec"),
        ("ingestion_pipeline", "examples/ingestion_pipeline.spec"),
    ] {
        let src = repo_file(rel);
        let mut rust_code = compile_to_rust(&src).unwrap();

        match name {
            "position" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn enforces_stop_monotonicity_and_quantity_invariant() {
        let bad_qty = Position::Flat.transition(
            PositionEvent::Buy,
            Position::Long { entry: 100.0, quantity: 0, stop: 95.0 },
        );
        assert_eq!(bad_qty, Err(TransitionError::InvariantViolation("quantity > 0")));

        let pos = Position::Flat
            .transition(
                PositionEvent::Buy,
                Position::Long { entry: 100.0, quantity: 10, stop: 95.0 },
            )
            .expect("valid buy");

        let pos = pos
            .transition(
                PositionEvent::RaiseStop,
                Position::Long { entry: 100.0, quantity: 10, stop: 98.0 },
            )
            .expect("raising stop allowed");

        let widened = pos.clone().transition(
            PositionEvent::RaiseStop,
            Position::Long { entry: 100.0, quantity: 10, stop: 90.0 },
        );
        assert_eq!(
            widened,
            Err(TransitionError::InvariantViolation("next.stop >= prev.stop"))
        );

        let flat = pos
            .transition(PositionEvent::Close, Position::Flat)
            .expect("close allowed");
        assert_eq!(flat, Position::Flat);
    }
}
"#,
                );
            }
            "traffic_light" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn enforces_system_intersection_invariant() {
        let mut intersection = Intersection::new().expect("Red + Green is safe");
        assert_eq!(intersection.check_invariants(), Ok(()));

        // Both directions green violates the cross-machine system invariant
        intersection.north_south = intersection
            .north_south
            .transition(TrafficLightEvent::TimerElapsed, TrafficLight::Green)
            .expect("individual light transition is valid");

        assert_eq!(
            intersection.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "!(north_south == Green && east_west == Green)"
            ))
        );
    }
}
"#,
                );
            }
            "ingestion_pipeline" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn enforces_when_guards_on_circuit_breaker() {
        let cb = CircuitBreaker::Closed { failures: 2 };

        // Opening prematurely fails the `failures >= 4` guard
        let too_early = cb.clone().transition(
            CircuitBreakerEvent::Failure,
            CircuitBreaker::Open { opens_at: 100 },
        );
        assert_eq!(too_early, Err(TransitionError::GuardFailed("failures >= 4")));

        // Staying Closed while failures < 4 succeeds
        let cb = cb
            .transition(
                CircuitBreakerEvent::Failure,
                CircuitBreaker::Closed { failures: 3 },
            )
            .expect("failures < 4 allowed");

        // At failures == 4, staying Closed fails `failures < 4`, while Opening succeeds
        let cb4 = CircuitBreaker::Closed { failures: 4 };
        assert_eq!(
            cb4.clone().transition(
                CircuitBreakerEvent::Failure,
                CircuitBreaker::Closed { failures: 5 },
            ),
            Err(TransitionError::GuardFailed("failures < 4"))
        );
        let opened = cb4
            .transition(
                CircuitBreakerEvent::Failure,
                CircuitBreaker::Open { opens_at: 200 },
            )
            .expect("failures >= 4 opens breaker");
        assert_eq!(opened, CircuitBreaker::Open { opens_at: 200 });
        assert_eq!(cb, CircuitBreaker::Closed { failures: 3 });
    }
}
"#,
                );
            }
            _ => {}
        }

        let rs_path = tmp.join(format!("{}.rs", name));
        let bin_path = tmp.join(format!("{}_test", name));
        fs::write(&rs_path, rust_code).unwrap();

        let status = Command::new("rustc")
            .arg("--edition=2024")
            .arg("--test")
            .arg(&rs_path)
            .arg("-o")
            .arg(&bin_path)
            .status()
            .expect("failed to invoke rustc");
        assert!(status.success(), "rustc failed on generated '{}'", name);

        let run = Command::new(&bin_path)
            .status()
            .expect("failed to run generated test binary");
        assert!(run.success(), "generated tests failed for '{}'", name);
    }
}

fn extract_readme_golden_spec() -> String {
    let readme = repo_file("README.md");
    let start_marker = "<!-- golden-spec:start -->";
    let end_marker = "<!-- golden-spec:end -->";

    let after_start = readme
        .split_once(start_marker)
        .expect("README.md missing <!-- golden-spec:start -->")
        .1;
    let block = after_start
        .split_once(end_marker)
        .expect("README.md missing <!-- golden-spec:end -->")
        .0;

    let mut lines = block.trim().lines();
    let first = lines.next().expect("missing opening code fence");
    assert!(
        first.starts_with("```"),
        "expected code fence after golden-spec:start, got '{}'",
        first
    );
    let body: Vec<&str> = lines.take_while(|l| !l.starts_with("```")).collect();
    body.join("\n") + "\n"
}

#[test]
fn readme_golden_example_matches_snapshot_and_passes_behavior_tests() {
    let spec_src = extract_readme_golden_spec();
    let generated = compile_to_rust(&spec_src).unwrap_or_else(|errs| {
        panic!("README golden spec failed to compile:\n{}", errs.join("\n"))
    });

    let golden_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/readme_example.rs");
    if std::env::var("UPDATE_GOLDEN").ok().as_deref() == Some("1") {
        fs::create_dir_all(golden_path.parent().unwrap()).unwrap();
        fs::write(&golden_path, &generated).unwrap();
    } else {
        let expected = fs::read_to_string(&golden_path).unwrap_or_else(|e| {
            panic!(
                "missing golden file {} ({}); run UPDATE_GOLDEN=1 cargo test",
                golden_path.display(),
                e
            )
        });
        assert_eq!(
            generated, expected,
            "generated Rust drifted from tests/golden/readme_example.rs; run UPDATE_GOLDEN=1 cargo test if intentional"
        );
    }

    // Compile the exact golden output + behavioral tests exercising all 8 v1 primitives
    let mut test_src = generated;
    test_src.push_str(
        r#"
#[cfg(test)]
mod golden_behavioral_tests {
    use super::*;

    struct MockHoles;

    impl Holes for MockHoles {
        fn risk_approved(&self, entry: f64, stop: f64, qty: u64) -> bool {
            qty > 0 && (entry - stop).abs() / entry <= 0.10
        }

        fn submit_order(&self, ticker: String, qty: u64) -> Result<String, String> {
            Ok(format!("ord-{}-{}", ticker, qty))
        }
    }

    #[test]
    fn exercises_all_eight_v1_primitives() {
        let holes = MockHoles;

        // 1. `type` + `system::new()` initializes Armed + Flat and validates system invariants
        let config = AccountConfig {
            ticker: "AAPL".to_string(),
            max_qty: 100,
        };
        let mut account = TradingAccount::new(config).expect("initial system is valid");
        assert_eq!(account.kill_switch, KillSwitch::Armed);
        assert_eq!(account.position, Position::Flat);
        assert!(!account.position.is_terminal());

        // 2. `fn` and `effect` `implement;` holes via `trait Holes`
        assert!(holes.risk_approved(100.0, 95.0, 10));
        assert_eq!(
            holes.submit_order(account.config.ticker.clone(), 10),
            Ok("ord-AAPL-10".to_string())
        );

        // 3. State invariant: Long requires quantity > 0
        let bad_qty = account.position.clone().transition(
            PositionEvent::Buy,
            Position::Long { entry: 100.0, quantity: 0, stop: 95.0 },
        );
        assert_eq!(bad_qty, Err(TransitionError::InvariantViolation("quantity > 0")));

        // 4. Valid Buy transition
        account.position = account
            .position
            .transition(
                PositionEvent::Buy,
                Position::Long { entry: 100.0, quantity: 10, stop: 95.0 },
            )
            .expect("valid buy");
        assert_eq!(account.check_invariants(), Ok(()));

        // 5. Transition invariant: raising stop succeeds, widening stop fails
        account.position = account
            .position
            .transition(
                PositionEvent::RaiseStop,
                Position::Long { entry: 100.0, quantity: 10, stop: 98.0 },
            )
            .expect("raising stop allowed");

        let widened = account.position.clone().transition(
            PositionEvent::RaiseStop,
            Position::Long { entry: 100.0, quantity: 10, stop: 90.0 },
        );
        assert_eq!(
            widened,
            Err(TransitionError::InvariantViolation("next.stop >= prev.stop"))
        );

        // 6. `when` guard: RaiseStop fails if quantity == 0
        let zero_qty_long = Position::Long { entry: 100.0, quantity: 0, stop: 95.0 };
        assert_eq!(
            zero_qty_long.transition(
                PositionEvent::RaiseStop,
                Position::Long { entry: 100.0, quantity: 10, stop: 98.0 },
            ),
            Err(TransitionError::GuardFailed("quantity > 0"))
        );

        // 7. System invariant: tripping KillSwitch while holding Long violates TradingAccount invariant
        account.kill_switch = account
            .kill_switch
            .transition(KillSwitchEvent::Trip, KillSwitch::Tripped)
            .expect("trip kill switch");
        assert_eq!(
            account.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "!(kill_switch == Tripped && position != Flat && position != Closed)"
            ))
        );

        // 8. Closing into terminal `Closed -> !` restores system invariant and blocks further transitions
        account.position = account
            .position
            .transition(PositionEvent::Close, Position::Closed)
            .expect("close allowed");
        assert!(account.position.is_terminal());
        assert_eq!(account.check_invariants(), Ok(()));

        let reopen = account.position.clone().transition(
            PositionEvent::Buy,
            Position::Long { entry: 100.0, quantity: 10, stop: 95.0 },
        );
        assert!(matches!(reopen, Err(TransitionError::InvalidTransition { .. })));
    }
}
"#,
    );

    let tmp = std::env::temp_dir().join("spec_lang_readme_golden");
    fs::create_dir_all(&tmp).unwrap();
    let rs_path = tmp.join("readme_example.rs");
    let bin_path = tmp.join("readme_example_test");
    fs::write(&rs_path, test_src).unwrap();

    let status = Command::new("rustc")
        .arg("--edition=2024")
        .arg("--test")
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .expect("failed to invoke rustc");
    assert!(status.success(), "rustc failed on README golden example");

    let run = Command::new(&bin_path)
        .status()
        .expect("failed to run README golden test binary");
    assert!(run.success(), "README golden behavioral tests failed");
}
