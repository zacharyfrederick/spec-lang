use std::fs;
use std::path::PathBuf;
use std::process::Command;

use spec_lang::{check_source, compile_file_to_rust, compile_to_rust};

fn repo_file(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {}", path.display(), e))
}

fn all_example_specs() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut specs = Vec::new();
    for entry in fs::read_dir(&dir).expect("failed to read examples/") {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) == Some("spec") {
            let stem = path.file_stem().unwrap().to_string_lossy().to_string();
            let rel = format!("examples/{}.spec", stem);
            specs.push((stem, rel));
        }
    }
    specs.sort();
    specs
}

#[test]
fn all_repo_specs_pass_check() {
    let mut specs = vec!["docs/compiler.spec".to_string()];
    specs.extend(all_example_specs().into_iter().map(|(_, rel)| rel));
    assert!(specs.len() >= 11, "expected compiler.spec + at least 10 examples");

    for rel in specs {
        let src = repo_file(&rel);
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

    for (name, rel) in all_example_specs() {
        let src = repo_file(&rel);
        let mut rust_code = compile_to_rust(&src).unwrap();

        match name.as_str() {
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
            "auth_session" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn enforces_lockout_guards_and_attempt_increment() {
        let s = Session::Anonymous { failed_attempts: 0 };
        // Skipping attempt count violates `next.failed_attempts == prev.failed_attempts + 1`
        assert_eq!(
            s.clone().transition(
                SessionEvent::LoginFailure,
                Session::Anonymous { failed_attempts: 3 },
            ),
            Err(TransitionError::InvariantViolation(
                "next.failed_attempts == prev.failed_attempts + 1"
            ))
        );
        // Locking too early fails `failed_attempts >= 4`
        assert_eq!(
            s.clone().transition(
                SessionEvent::LoginFailure,
                Session::Locked { reason: "too many".to_string() },
            ),
            Err(TransitionError::GuardFailed("failed_attempts >= 4"))
        );
        // At 4 failed attempts, next failure locks the session
        let s4 = Session::Anonymous { failed_attempts: 4 };
        let locked = s4
            .transition(
                SessionEvent::LoginFailure,
                Session::Locked { reason: "too many".to_string() },
            )
            .expect("locks at 4 attempts");
        assert_eq!(locked.state_name(), "Locked");
    }
}
"#,
                );
            }
            "escrow_payment" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn forbids_release_while_dispute_is_open() {
        let terms = DealTerms {
            buyer_id: "b1".to_string(),
            seller_id: "s1".to_string(),
            amount_cents: 5000,
        };
        let mut deal = MarketplaceDeal::new(terms, Escrow::Created { amount_cents: 5000 })
            .expect("initial deal valid");
        deal.escrow = deal
            .escrow
            .transition(EscrowEvent::BuyerDeposited, Escrow::Funded { amount_cents: 5000 })
            .expect("funded");
        deal.dispute = deal
            .dispute
            .transition(DisputeEvent::OpenDispute, Dispute::Open)
            .expect("dispute open");
        deal.escrow = deal
            .escrow
            .transition(EscrowEvent::BuyerApproved, Escrow::Released)
            .expect("individual release");
        assert_eq!(
            deal.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "!(dispute == Open && escrow == Released)"
            ))
        );
    }
}
"#,
                );
            }
            "ci_deployment" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn enforces_monotonic_canary_and_health_gate() {
        let meta = ReleaseMeta {
            service: "api".to_string(),
            git_sha: "abc123".to_string(),
        };
        let mut pipe = ReleasePipeline::new(meta).expect("idle + healthy");
        pipe.rollout = pipe
            .rollout
            .transition(RolloutEvent::StartBuild, Rollout::Building { artifact_id: "img1".to_string() })
            .unwrap()
            .transition(RolloutEvent::BuildPassed, Rollout::Canary { pct: 10 })
            .unwrap();

        // Decreasing canary pct violates `next.pct > prev.pct`
        assert_eq!(
            pipe.rollout.clone().transition(RolloutEvent::IncreaseTraffic, Rollout::Canary { pct: 5 }),
            Err(TransitionError::InvariantViolation("next.pct > prev.pct"))
        );

        // Promoting before 100% fails `pct == 100` guard
        assert_eq!(
            pipe.rollout.clone().transition(RolloutEvent::Promote, Rollout::Promoted),
            Err(TransitionError::GuardFailed("pct == 100"))
        );

        // Shift to 100% and promote while Degraded violates system invariant
        pipe.rollout = pipe
            .rollout
            .transition(RolloutEvent::IncreaseTraffic, Rollout::Canary { pct: 100 })
            .unwrap()
            .transition(RolloutEvent::Promote, Rollout::Promoted)
            .unwrap();
        pipe.health = pipe
            .health
            .transition(HealthStatusEvent::AlertFired, HealthStatus::Degraded)
            .unwrap();
        assert_eq!(
            pipe.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "!(health == Degraded && rollout == Promoted)"
            ))
        );
    }
}
"#,
                );
            }
            "llm_agent" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn enforces_step_budget_and_monotonic_progress() {
        let a = Agent::Executing { step: 2, max_steps: 3 };
        // Non-increasing step fails `next.step > prev.step`
        assert_eq!(
            a.clone().transition(AgentEvent::StepComplete, Agent::Executing { step: 2, max_steps: 3 }),
            Err(TransitionError::InvariantViolation("next.step > prev.step"))
        );
        // Advancing to step 3 succeeds
        let a3 = a
            .transition(AgentEvent::StepComplete, Agent::Executing { step: 3, max_steps: 3 })
            .expect("step 3 allowed");
        // At step == max_steps, StepComplete fails `step < max_steps` guard
        assert_eq!(
            a3.clone().transition(AgentEvent::StepComplete, Agent::Executing { step: 4, max_steps: 3 }),
            Err(TransitionError::GuardFailed("step < max_steps"))
        );
        // Budget exceeded transitions to terminal Failed
        let failed = a3
            .transition(AgentEvent::StepBudgetExceeded, Agent::Failed { error: "budget".to_string() })
            .expect("budget exceeded");
        assert!(failed.is_terminal());
    }
}
"#,
                );
            }
            "distributed_lock" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn enforces_strictly_monotonic_fencing_tokens() {
        let l = Lease::Unlocked { last_token: 10 };
        // Reusing or lowering fencing token violates `next.fencing_token > prev.last_token`
        assert_eq!(
            l.clone().transition(
                LeaseEvent::Acquire,
                Lease::Held { owner: "node-a".to_string(), fencing_token: 10, ttl_ms: 5000 },
            ),
            Err(TransitionError::InvariantViolation("next.fencing_token > prev.last_token"))
        );
        let held = l
            .transition(
                LeaseEvent::Acquire,
                Lease::Held { owner: "node-a".to_string(), fencing_token: 11, ttl_ms: 5000 },
            )
            .expect("token 11 valid");
        // Renew must keep the same fencing token
        assert_eq!(
            held.clone().transition(
                LeaseEvent::Renew,
                Lease::Held { owner: "node-a".to_string(), fencing_token: 12, ttl_ms: 5000 },
            ),
            Err(TransitionError::InvariantViolation("next.fencing_token == prev.fencing_token"))
        );
        let renewed = held
            .transition(
                LeaseEvent::Renew,
                Lease::Held { owner: "node-a".to_string(), fencing_token: 11, ttl_ms: 5000 },
            )
            .expect("renew with same token");
        assert_eq!(renewed.state_name(), "Held");
    }
}
"#,
                );
            }
            "api_gateway" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn composes_std_token_bucket_bulkhead_and_idempotency() {
        let cfg = RouteConfig {
            upstream: "https://api.internal".to_string(),
            timeout_ms: 1000,
        };
        let mut gw = ApiGateway::new(
            cfg,
            TokenBucket::Ready { tokens: 2, capacity: 2 },
            Bulkhead::Available { in_flight: 0, limit: 2 },
            CircuitBreaker::Closed { failures: 0 },
        )
        .expect("gateway initialized");
        assert_eq!(gw.dedup, Idempotency::New);

        // TokenBucket rejects exceeding capacity
        assert_eq!(
            gw.rate_limit.clone().transition(
                TokenBucketEvent::Refill,
                TokenBucket::Ready { tokens: 5, capacity: 2 },
            ),
            Err(TransitionError::InvariantViolation("tokens <= capacity"))
        );

        // Consuming down to 1 then throttling works
        gw.rate_limit = gw
            .rate_limit
            .transition(
                TokenBucketEvent::Consume,
                TokenBucket::Ready { tokens: 1, capacity: 2 },
            )
            .unwrap()
            .transition(
                TokenBucketEvent::Consume,
                TokenBucket::Throttled { capacity: 2 },
            )
            .unwrap();
        assert_eq!(gw.rate_limit.state_name(), "Throttled");

        // Bulkhead saturates at limit == 2
        gw.concurrency = gw
            .concurrency
            .transition(
                BulkheadEvent::Acquire,
                Bulkhead::Available { in_flight: 1, limit: 2 },
            )
            .unwrap()
            .transition(
                BulkheadEvent::Acquire,
                Bulkhead::Saturated { limit: 2 },
            )
            .unwrap();
        assert_eq!(gw.concurrency.state_name(), "Saturated");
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

#[test]
fn all_std_modules_check_and_compile() {
    let tmp = std::env::temp_dir().join("spec_lang_std_check");
    fs::create_dir_all(&tmp).unwrap();

    for name in ["resilience", "sync", "flow", "net", "ops"] {
        let src = repo_file(&format!("std/{}.spec", name));
        let mut rust_code = compile_to_rust(&src)
            .unwrap_or_else(|errs| panic!("std/{}.spec failed:\n{}", name, errs.join("\n")));

        match name {
            "net" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod std_net_tests {
    use super::*;

    #[test]
    fn stream_cursor_rejects_out_of_order_seq() {
        let c = StreamCursor::Live { seq: 10 };
        assert_eq!(
            c.clone().transition(StreamCursorEvent::Message, StreamCursor::Live { seq: 10 }),
            Err(TransitionError::InvariantViolation("next.seq > prev.seq"))
        );
        let next = c
            .transition(StreamCursorEvent::Message, StreamCursor::Live { seq: 11 })
            .expect("monotonic seq allowed");
        assert_eq!(next, StreamCursor::Live { seq: 11 });
    }
}
"#,
                );
            }
            "ops" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod std_ops_tests {
    use super::*;

    #[test]
    fn graceful_shutdown_requires_zero_in_flight() {
        let draining = GracefulShutdown::Draining { in_flight: 2 };
        assert_eq!(
            draining.clone().transition(GracefulShutdownEvent::Complete, GracefulShutdown::Stopped),
            Err(TransitionError::GuardFailed("in_flight == 0"))
        );
        let draining = draining
            .transition(GracefulShutdownEvent::RequestFinished, GracefulShutdown::Draining { in_flight: 0 })
            .expect("in_flight decreased");
        let stopped = draining
            .transition(GracefulShutdownEvent::Complete, GracefulShutdown::Stopped)
            .expect("zero in_flight can stop");
        assert!(stopped.is_terminal());
    }
}
"#,
                );
            }
            "sync" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod std_sync_tests {
    use super::*;

    #[test]
    fn versioned_cache_rejects_stale_overwrite() {
        let refreshing: VersionedCache<String> = VersionedCache::Refreshing {
            value: "v2".to_string(),
            version: 2,
        };
        assert_eq!(
            refreshing.clone().transition(
                VersionedCacheEvent::RefreshOk,
                VersionedCache::Fresh { value: "v1".to_string(), version: 1 },
            ),
            Err(TransitionError::InvariantViolation("next.version >= prev.version"))
        );
        let fresh = refreshing
            .transition(
                VersionedCacheEvent::RefreshOk,
                VersionedCache::Fresh { value: "v3".to_string(), version: 3 },
            )
            .expect("newer version allowed");
        assert_eq!(fresh.state_name(), "Fresh");
    }
}
"#,
                );
            }
            _ => {}
        }

        let rs_path = tmp.join(format!("std_{}.rs", name));
        let bin_path = tmp.join(format!("std_{}_test", name));
        fs::write(&rs_path, rust_code).unwrap();

        let status = Command::new("rustc")
            .arg("--edition=2024")
            .arg("--test")
            .arg(&rs_path)
            .arg("-o")
            .arg(&bin_path)
            .status()
            .expect("failed to invoke rustc");
        assert!(status.success(), "rustc failed on std/{}.spec", name);

        let run = Command::new(&bin_path)
            .status()
            .expect("failed to run std test binary");
        assert!(run.success(), "std/{}.spec behavioral tests failed", name);
    }
}

#[test]
fn rejects_unknown_std_module_and_unknown_item() {
    let bad_mod = "use std::nonexistent::Foo;\n";
    let errs = check_source(bad_mod).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("unknown std module")));

    let bad_item = "use std::resilience::DoesNotExist;\n";
    let errs = check_source(bad_item).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.contains("has no item named 'DoesNotExist'")));
}

#[test]
fn supports_local_relative_use_imports() {
    let tmp = std::env::temp_dir().join("spec_lang_local_mod");
    fs::create_dir_all(&tmp).unwrap();

    let helper_path = tmp.join("status.spec");
    fs::write(
        &helper_path,
        r#"
enum Status {
    Pending -> Active on Activate,
    Active -> Done on Finish,
    Done -> !,
}
"#,
    )
    .unwrap();

    let app_path = tmp.join("app.spec");
    fs::write(
        &app_path,
        r#"
use self::status::Status;

system App {
    status: Status = Pending,
}
"#,
    )
    .unwrap();

    let rust_code = compile_file_to_rust(&app_path).expect("local `use self::status::Status` failed");
    let rs_path = tmp.join("app_gen.rs");
    let bin_path = tmp.join("app_gen_test");
    fs::write(&rs_path, rust_code).unwrap();

    let status = Command::new("rustc")
        .arg("--edition=2024")
        .arg("--test")
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .expect("failed to invoke rustc");
    assert!(status.success(), "rustc failed on local-import generated app");
}

#[test]
fn multi_file_trading_desk_compiles_and_passes_e2e_behavior_tests() {
    let desk_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/trading_desk/desk.spec");
    let mut rust_code = compile_file_to_rust(&desk_path)
        .unwrap_or_else(|errs| panic!("trading_desk/desk.spec failed:\n{}", errs.join("\n")));

    rust_code.push_str(
        r#"
#[cfg(test)]
mod trading_desk_e2e {
    use super::*;
    use mod_execution::{PositionEvent, TwoPhaseCommit, TwoPhaseCommitEvent};
    use mod_feed::{Connection, ConnectionEvent, StreamCursor, StreamCursorEvent};
    use mod_risk::{Approval, CircuitBreaker, TokenBucket};

    #[test]
    fn full_desk_lifecycle_enforces_invariants_across_all_modules() {
        // 1. Feed invariant: cannot sync while Disconnected
        let mut feed = MarketFeed::new().expect("initial feed valid");
        feed.cursor = feed
            .cursor
            .transition(StreamCursorEvent::StartSync, StreamCursor::Syncing)
            .unwrap();
        assert_eq!(
            feed.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "!(conn == Disconnected && cursor == Syncing)"
            ))
        );
        // Connecting fixes the invariant
        feed.conn = feed
            .conn
            .transition(ConnectionEvent::Connect, Connection::Connecting { attempt: 1 })
            .unwrap()
            .transition(
                ConnectionEvent::ConnectedOk,
                Connection::Connected { session_id: "sess-1".to_string() },
            )
            .unwrap();
        assert_eq!(feed.check_invariants(), Ok(()));

        // 2. Risk engine using std::resilience + std::flow
        let risk = RiskEngine::new(
            RiskLimits {
                max_position_qty: 100,
                max_order_notional: 50_000.0,
            },
            TokenBucket::Ready { tokens: 10, capacity: 10 },
            CircuitBreaker::Closed { failures: 0 },
            Approval::Pending { action: "override".to_string() },
        )
        .expect("risk engine valid");
        assert_eq!(risk.state, RiskState::Normal);

        // 3. OrderTicket invariant: cannot commit settlement while still Flat
        let mut ticket = OrderTicket::new("idem-001".to_string()).expect("initial ticket valid");
        ticket.settlement = ticket
            .settlement
            .transition(TwoPhaseCommitEvent::Prepare, TwoPhaseCommit::Prepared)
            .unwrap()
            .transition(TwoPhaseCommitEvent::Commit, TwoPhaseCommit::Committed)
            .unwrap();
        assert_eq!(
            ticket.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "!(settlement == Committed && position == Flat)"
            ))
        );
        ticket.position = ticket
            .position
            .transition(
                PositionEvent::Buy,
                Position::Long { entry: 150.0, quantity: 20, stop: 145.0 },
            )
            .unwrap();
        assert_eq!(ticket.check_invariants(), Ok(()));

        // 4. Assemble full TradingDesk with std::ops::GracefulShutdown + FeatureFlag
        let mut desk = TradingDesk::new(
            FeatureFlag::Draft { key: "live_routing".to_string() },
            feed,
            risk,
            ticket,
        )
        .expect("desk valid");

        // GracefulShutdown drains to 0 before stopping
        desk.lifecycle = desk
            .lifecycle
            .transition(GracefulShutdownEvent::StartupOk, GracefulShutdown::Ready)
            .unwrap()
            .transition(
                GracefulShutdownEvent::ShutdownSignal,
                GracefulShutdown::Draining { in_flight: 1 },
            )
            .unwrap();
        assert_eq!(
            desk.lifecycle.clone().transition(GracefulShutdownEvent::Complete, GracefulShutdown::Stopped),
            Err(TransitionError::GuardFailed("in_flight == 0"))
        );
        desk.lifecycle = desk
            .lifecycle
            .transition(
                GracefulShutdownEvent::RequestFinished,
                GracefulShutdown::Draining { in_flight: 0 },
            )
            .unwrap()
            .transition(GracefulShutdownEvent::Complete, GracefulShutdown::Stopped)
            .unwrap();
        assert!(desk.lifecycle.is_terminal());
    }
}
"#,
    );

    let tmp = std::env::temp_dir().join("spec_lang_trading_desk");
    fs::create_dir_all(&tmp).unwrap();
    let rs_path = tmp.join("desk.rs");
    let bin_path = tmp.join("desk_test");
    fs::write(&rs_path, rust_code).unwrap();

    let status = Command::new("rustc")
        .arg("--edition=2024")
        .arg("--test")
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .expect("failed to invoke rustc");
    assert!(status.success(), "rustc failed on multi-file trading_desk");

    let run = Command::new(&bin_path)
        .status()
        .expect("failed to run trading_desk test binary");
    assert!(run.success(), "trading_desk e2e behavioral tests failed");
}

#[test]
fn multi_file_ibkr_order_entry_compiles_and_passes_e2e_tests() {
    let entry_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/ibkr_order_entry/order_entry.spec");
    let mut rust_code = compile_file_to_rust(&entry_path)
        .unwrap_or_else(|errs| panic!("ibkr_order_entry/order_entry.spec failed:\n{}", errs.join("\n")));

    rust_code.push_str(
        r#"
#[cfg(test)]
mod ibkr_order_entry_e2e {
    use super::*;
    use mod_ibkr_link::{Connection, ConnectionEvent};

    #[test]
    fn enforces_tws_1100_1101_campaign_stop_and_order_invariants() {
        // 1. BrokerConnection invariant: link cannot be Up while socket is Disconnected
        let mut broker = BrokerConnection::new().expect("initial Down + Disconnected valid");
        broker.link = broker
            .link
            .transition(IbkrLinkEvent::SocketConnected, IbkrLink::Up)
            .unwrap();
        assert_eq!(
            broker.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "!(socket == Disconnected && link == Up)"
            ))
        );

        // Connect TWS socket -> valid, then simulate TWS 1100 -> 1101 -> resubscribe -> Up
        broker.socket = broker
            .socket
            .transition(ConnectionEvent::Connect, Connection::Connecting { attempt: 1 })
            .unwrap()
            .transition(
                ConnectionEvent::ConnectedOk,
                Connection::Connected { session_id: "tws-1".to_string() },
            )
            .unwrap();
        assert_eq!(broker.check_invariants(), Ok(()));

        broker.link = broker
            .link
            .transition(IbkrLinkEvent::Tws1100, IbkrLink::LinkLost)
            .unwrap()
            .transition(IbkrLinkEvent::Tws1101, IbkrLink::Resubscribing)
            .unwrap()
            .transition(IbkrLinkEvent::QuotesResubscribed, IbkrLink::Up)
            .unwrap();
        assert_eq!(broker.link, IbkrLink::Up);

        // 2. Campaign + ProtectiveStop full lifecycle: PendingEntry -> Active -> Resize -> Closed
        let mut pos = CampaignPosition::new(
            "camp-1".to_string(),
            "NVDA".to_string(),
            Campaign::PendingEntry { original_stop: 120.0 },
        )
        .unwrap();

        pos.campaign = pos
            .campaign
            .transition(
                CampaignEvent::EntryFill,
                Campaign::Active {
                    quantity: 100,
                    initial_quantity: 100,
                    avg_price: 125.0,
                    original_stop: 120.0,
                },
            )
            .unwrap();

        pos.stop = pos
            .stop
            .transition(
                ProtectiveStopEvent::StopPlaced,
                ProtectiveStop::Pending { expected_qty: 100, expected_stop: 120.0 },
            )
            .unwrap()
            .transition(
                ProtectiveStopEvent::StopConfirmed,
                ProtectiveStop::Active { stop_qty: 100, stop_price: 120.0 },
            )
            .unwrap()
            .transition(
                ProtectiveStopEvent::ResizeRequested,
                ProtectiveStop::ResizePending { expected_qty: 50, expected_stop: 125.0 },
            )
            .unwrap()
            .transition(
                ProtectiveStopEvent::ResizeSent,
                ProtectiveStop::ResizeSubmitted { expected_qty: 50, expected_stop: 125.0 },
            )
            .unwrap()
            .transition(
                ProtectiveStopEvent::ResizeConfirmed,
                ProtectiveStop::Active { stop_qty: 50, stop_price: 125.0 },
            )
            .unwrap();
        assert_eq!(pos.stop.state_name(), "Active");

        // 3. DayOrder enforces strictly increasing partial fills
        let ord = DayOrder::Submitted { quantity: 100 }
            .transition(DayOrderEvent::PartialFill, DayOrder::Partial { quantity: 100, filled: 40 })
            .unwrap();
        assert_eq!(
            ord.clone().transition(
                DayOrderEvent::PartialFill,
                DayOrder::Partial { quantity: 100, filled: 40 },
            ),
            Err(TransitionError::InvariantViolation("next.filled > prev.filled"))
        );
        let filled = ord
            .transition(DayOrderEvent::PartialFill, DayOrder::Partial { quantity: 100, filled: 70 })
            .unwrap()
            .transition(DayOrderEvent::FullFill, DayOrder::Filled { filled: 100, avg_price: 125.2 })
            .unwrap();
        assert!(filled.is_terminal());

        // 4. Per-symbol mutation lock blocks concurrent exit while entry is in flight
        let lock = SymbolLock::Unlocked
            .transition(
                SymbolLockEvent::AcquireEntry,
                SymbolLock::EntryInFlight { request_id: "req-1".to_string() },
            )
            .unwrap();
        assert!(matches!(
            lock.clone().transition(
                SymbolLockEvent::AcquireExit,
                SymbolLock::ExitInFlight { campaign_id: "camp-1".to_string() },
            ),
            Err(TransitionError::InvalidTransition { .. })
        ));
        let unlocked = lock
            .transition(SymbolLockEvent::Release, SymbolLock::Unlocked)
            .unwrap();
        assert_eq!(unlocked, SymbolLock::Unlocked);

        // 5. PartialExitWorkflow enforces pre-reduced stop math: exit_qty + target_stop_qty == position_qty
        assert_eq!(
            PartialExitWorkflow::Idle.transition(
                PartialExitWorkflowEvent::StartPartialExit,
                PartialExitWorkflow::PreReducingStop {
                    position_qty: 100,
                    exit_qty: 40,
                    target_stop_qty: 80, // wrong! 40 + 80 != 100
                },
            ),
            Err(TransitionError::InvariantViolation(
                "exit_qty + target_stop_qty == position_qty"
            ))
        );
        let wf = PartialExitWorkflow::Idle
            .transition(
                PartialExitWorkflowEvent::StartPartialExit,
                PartialExitWorkflow::PreReducingStop {
                    position_qty: 100,
                    exit_qty: 40,
                    target_stop_qty: 60,
                },
            )
            .unwrap()
            .transition(
                PartialExitWorkflowEvent::StopResizeSent,
                PartialExitWorkflow::AwaitingStopConfirm {
                    position_qty: 100,
                    exit_qty: 40,
                    target_stop_qty: 60,
                },
            )
            .unwrap()
            .transition(
                PartialExitWorkflowEvent::StopResizeConfirmed,
                PartialExitWorkflow::SubmittingExit { exit_qty: 40 },
            )
            .unwrap();
        assert_eq!(wf.state_name(), "SubmittingExit");

        // 6. StopMutationTracker enforces strictly increasing version on supersede
        let tracker = StopMutationTracker::Idle
            .transition(
                StopMutationTrackerEvent::SendMutation,
                StopMutationTracker::InFlight {
                    broker_order_id: 500,
                    expected_qty: 60,
                    expected_stop: 122.0,
                    version: 1,
                },
            )
            .unwrap();
        assert_eq!(
            tracker.clone().transition(
                StopMutationTrackerEvent::SupersedeMutation,
                StopMutationTracker::InFlight {
                    broker_order_id: 500,
                    expected_qty: 60,
                    expected_stop: 124.0,
                    version: 1, // stale version rejected
                },
            ),
            Err(TransitionError::InvariantViolation("next.version > prev.version"))
        );
        let superseded = tracker
            .transition(
                StopMutationTrackerEvent::SupersedeMutation,
                StopMutationTracker::InFlight {
                    broker_order_id: 500,
                    expected_qty: 60,
                    expected_stop: 124.0,
                    version: 2,
                },
            )
            .unwrap();
        assert_eq!(superseded.state_name(), "InFlight");

        // 7. OrderEntryApp Map collection invariants (`forall`, `sum`, `count`)
        let mut exposures = BTreeMap::new();
        exposures.insert(
            "NVDA".to_string(),
            SymbolExposure {
                symbol: "NVDA".to_string(),
                broker_qty: 100,
                campaign_qty: 100,
                live_stop_qty: 60,
                open_exit_qty: 40,
            },
        );
        exposures.insert(
            "AAPL".to_string(),
            SymbolExposure {
                symbol: "AAPL".to_string(),
                broker_qty: 50,
                campaign_qty: 50,
                live_stop_qty: 50,
                open_exit_qty: 0,
            },
        );
        let mut app = OrderEntryApp::new(
            broker,
            BTreeMap::new(),
            BTreeMap::new(),
            exposures,
        )
        .expect("balanced multi-symbol book passes forall/sum/count invariants");
        assert_eq!(app.check_invariants(), Ok(()));

        // Over-protect NVDA (100 stop + 40 exit > 100 broker) -> caught by compiled `forall` invariant!
        app.exposures.get_mut("NVDA").unwrap().live_stop_qty = 100;
        assert_eq!(
            app.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "forall e in exposures { e.live_stop_qty + e.open_exit_qty <= e.broker_qty }"
            ))
        );
    }
}
"#,
    );

    let tmp = std::env::temp_dir().join("spec_lang_ibkr_order_entry");
    fs::create_dir_all(&tmp).unwrap();
    let rs_path = tmp.join("order_entry.rs");
    let bin_path = tmp.join("order_entry_test");
    fs::write(&rs_path, rust_code).unwrap();

    let status = Command::new("rustc")
        .arg("--edition=2024")
        .arg("--test")
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .expect("failed to invoke rustc");
    assert!(status.success(), "rustc failed on ibkr_order_entry");

    let run = Command::new(&bin_path)
        .status()
        .expect("failed to run ibkr_order_entry test binary");
    assert!(run.success(), "ibkr_order_entry e2e tests failed");
}
