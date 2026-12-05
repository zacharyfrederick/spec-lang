use std::fs;
use std::path::PathBuf;
use std::process::Command;

use spec_lang::codegen::CodegenOptions;
use spec_lang::{
    check_source, compile_file_to_python, compile_file_to_rust, compile_to_rust,
    compile_to_rust_with_options, inspect_file_json, inspect_source_json,
};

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
            "coordinated_intersection" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn atomic_handover_cycles_without_violating_invariant() {
        let mut inter = CoordinatedIntersection::new().expect("initial Red + Green valid");
        // Out-of-order atomic handover is rejected without mutating state
        assert!(inter.handover_to_ns().is_err());
        assert_eq!(inter.north_south, TrafficLight::Red);
        assert_eq!(inter.east_west, TrafficLight::Green);

        // Full safe cycle via generated atomic methods
        inter.east_west_to_yellow().unwrap();
        inter.handover_to_ns().unwrap();
        assert_eq!(inter.north_south, TrafficLight::Green);
        assert_eq!(inter.east_west, TrafficLight::Red);

        inter.north_south_to_yellow().unwrap();
        inter.handover_to_ew().unwrap();
        assert_eq!(inter.north_south, TrafficLight::Red);
        assert_eq!(inter.east_west, TrafficLight::Green);
    }
}
"#,
                );
            }
            "fleet_deploy" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn enforces_fleet_min_live_lease_and_health_probe_guards() {
        let cfg = DeployConfig {
            app_name: "web".to_string(),
            image: "app:v2".to_string(),
            health_path: "/healthz".to_string(),
            min_live: 2,
        };
        let mut nodes = std::collections::BTreeMap::new();
        for host in ["web-1", "web-2", "web-3"] {
            nodes.insert(
                host.to_string(),
                NodeRollout::Live {
                    version: 1,
                    container_id: format!("{host}-v1"),
                    port: 8080,
                },
            );
        }

        // All 3 live without holding deploy_lock is valid
        let mut fleet = FleetDeploy::new(
            cfg,
            Lease::Unlocked { last_token: 0 },
            nodes,
        )
        .expect("initial all-live fleet valid");

        // Starting an upgrade on web-1 while deploy_lock is Unlocked violates fleet invariant
        let ctx1 = UpgradeCtx {
            old_version: 1,
            old_container_id: "web-1-v1".to_string(),
            old_port: 8080,
            target_version: 2,
        };
        let n1 = fleet.nodes.remove("web-1").unwrap();
        let n1 = n1
            .transition(
                NodeRolloutEvent::StartUpgrade,
                NodeRollout::Pulling { ctx: ctx1.clone() },
            )
            .expect("pulling valid");
        fleet.nodes.insert("web-1".to_string(), n1);
        assert!(fleet.check_invariants().is_err());

        // Acquiring the deploy lease restores the fleet invariant (2 of 3 still Live >= min_live)
        fleet.deploy_lock = fleet
            .deploy_lock
            .transition(
                LeaseEvent::Acquire,
                Lease::Held {
                    owner: "ci-1".to_string(),
                    fencing_token: 1,
                    ttl_ms: 30_000,
                },
            )
            .expect("lease acquired");
        assert!(fleet.check_invariants().is_ok());

        // Taking a second node out of Live drops below min_live (1 < 2)
        let n2 = fleet.nodes.remove("web-2").unwrap();
        let n2 = n2
            .transition(
                NodeRolloutEvent::StartUpgrade,
                NodeRollout::Pulling {
                    ctx: UpgradeCtx {
                        old_version: 1,
                        old_container_id: "web-2-v1".to_string(),
                        old_port: 8080,
                        target_version: 2,
                    },
                },
            )
            .expect("pulling valid");
        fleet.nodes.insert("web-2".to_string(), n2);
        assert!(fleet.check_invariants().is_err());

        // Blue/green port collision on StartingNew is rejected
        let n1 = fleet.nodes.remove("web-1").unwrap();
        assert!(n1
            .clone()
            .transition(
                NodeRolloutEvent::ImagePulled,
                NodeRollout::StartingNew {
                    ctx: ctx1.clone(),
                    new_container_id: "web-1-v2".to_string(),
                    new_port: 8080,
                },
            )
            .is_err());

        // Switching traffic before 3 healthy probes fails guard
        let hc = NodeRollout::HealthChecking {
            ctx: ctx1.clone(),
            new_container_id: "web-1-v2".to_string(),
            new_port: 8081,
            healthy_probes: 2,
        };
        assert_eq!(
            hc.transition(
                NodeRolloutEvent::HealthConfirmed,
                NodeRollout::SwitchingTraffic {
                    ctx: ctx1,
                    new_container_id: "web-1-v2".to_string(),
                    new_port: 8081,
                },
            ),
            Err(TransitionError::GuardFailed("healthy_probes >= 3"))
        );
    }
}
"#,
                );
            }
            "z80_cpu" => {
                rust_code.push_str(
                    r#"
#[cfg(test)]
mod behavioral_tests {
    use super::*;

    #[test]
    fn pure_alu_helpers_and_atomic_dma_handoff_work() {
        assert!(half_carry(0x0F, 0x01));
        assert!(!half_carry(0x01, 0x02));
        assert_eq!(im2_addr(0x80, 0x24), 0x8024);
        assert!(is_zero(0));
        assert!(!is_zero(1));
        assert!(is_negative(0x80));
        assert!(!is_negative(0x7F));

        let mut cpu = Z80Control::new().expect("initial Reset + CpuOwned valid");
        cpu.release_reset().expect("reset released");
        assert_eq!(cpu.cycle, CpuCycle::FetchM1);
        cpu.grant_dma_from_fetch().expect("atomic DMA grant valid");
        assert_eq!(cpu.bus, BusState::DmaGranted);
        assert_eq!(cpu.cycle, CpuCycle::BusIdle);
        cpu.release_dma().expect("atomic DMA release valid");
        assert_eq!(cpu.bus, BusState::CpuOwned);
        assert_eq!(cpu.cycle, CpuCycle::FetchM1);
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

        // Subscription refuses Unsubscribe while watchers > 0
        let sub = Subscription::Live { watchers: 1, last_seq: 5 };
        assert_eq!(
            sub.clone().transition(SubscriptionEvent::Unsubscribe, Subscription::Unsubscribed),
            Err(TransitionError::GuardFailed("watchers == 0"))
        );
        let sub0 = Subscription::Live { watchers: 0, last_seq: 5 };
        assert_eq!(
            sub0.transition(SubscriptionEvent::Unsubscribe, Subscription::Unsubscribed),
            Ok(Subscription::Unsubscribed)
        );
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
    use mod_book::{Approval, Subscription, VersionedCache};
    use mod_broker::{
        Bulkhead, CircuitBreaker, Connection, StreamCursor, StreamCursorEvent, TokenBucket,
    };

    #[test]
    fn enforces_spec_first_broker_position_and_book_invariants() {
        // 1. BrokerSession: coordinated `atomic` handshake & TWS 1100/1101/resubscribe
        let mut broker = BrokerSession::new(
            TokenBucket::Ready { tokens: 50, capacity: 50 },
            Bulkhead::Available { in_flight: 0, limit: 8 },
            CircuitBreaker::Closed { failures: 0 },
        )
        .expect("initial BrokerSession valid");

        // Out-of-order atomic handshake is rejected without mutating state
        assert!(broker
            .complete_handshake(Connection::Connected { session_id: "tws-1".to_string() })
            .is_err());
        assert_eq!(broker.socket, Connection::Disconnected);
        assert_eq!(broker.link, IbkrLink::Down);

        broker
            .begin_connect(Connection::Connecting { attempt: 1 })
            .unwrap();
        broker
            .complete_handshake(Connection::Connected { session_id: "tws-1".to_string() })
            .unwrap();
        assert_eq!(broker.link, IbkrLink::Up);
        assert_eq!(broker.check_invariants(), Ok(()));

        broker.handle_tws1100().unwrap();
        broker.handle_tws1101().unwrap();
        broker.finish_resubscribe().unwrap();
        assert_eq!(broker.link, IbkrLink::Up);

        // StreamCursor rejects duplicate broker sequence numbers
        broker.event_stream = broker
            .event_stream
            .transition(StreamCursorEvent::StartSync, StreamCursor::Syncing)
            .unwrap()
            .transition(StreamCursorEvent::Synced, StreamCursor::Live { seq: 10 })
            .unwrap();
        assert_eq!(
            broker
                .event_stream
                .clone()
                .transition(StreamCursorEvent::Message, StreamCursor::Live { seq: 10 }),
            Err(TransitionError::InvariantViolation("next.seq > prev.seq"))
        );

        // 2. Long campaign: EnteringLong -> ProtectedLong -> ModifyingLongStop (supersede) -> PreReducingLongStop -> ExitingLong
        let long_pos = CampaignPosition::Flat
            .transition(
                CampaignPositionEvent::SubmitLongEntry,
                CampaignPosition::EnteringLong { order_qty: 60, original_stop: 120.0 },
            )
            .unwrap();

        assert_eq!(
            long_pos.clone().transition(
                CampaignPositionEvent::EntryFilled,
                CampaignPosition::ProtectedLong {
                    qty: 60,
                    avg_price: 125.0,
                    stop_qty: 50, // mismatch rejected
                    stop_price: 120.0,
                    stop_version: 1,
                },
            ),
            Err(TransitionError::InvariantViolation("stop_qty == qty"))
        );

        let long_pos = long_pos
            .transition(
                CampaignPositionEvent::EntryFilled,
                CampaignPosition::ProtectedLong {
                    qty: 60,
                    avg_price: 125.0,
                    stop_qty: 60,
                    stop_price: 120.0,
                    stop_version: 1,
                },
            )
            .unwrap();

        let mod_long = long_pos
            .transition(
                CampaignPositionEvent::RequestStopMove,
                CampaignPosition::ModifyingLongStop {
                    qty: 60,
                    avg_price: 125.0,
                    target_stop_qty: 60,
                    target_stop_price: 122.0,
                    version: 2,
                },
            )
            .unwrap();

        // Concurrent partial exit while ModifyingLongStop is structurally impossible
        assert!(matches!(
            mod_long.clone().transition(
                CampaignPositionEvent::RequestPartialExit,
                CampaignPosition::PreReducingLongStop {
                    qty: 60,
                    exit_qty: 20,
                    target_stop_qty: 40,
                    stop_price: 122.0,
                    stop_version: 2,
                },
            ),
            Err(TransitionError::InvalidTransition { .. })
        ));

        let long_exiting = mod_long
            .transition(
                CampaignPositionEvent::SupersedeStopMove,
                CampaignPosition::ModifyingLongStop {
                    qty: 60,
                    avg_price: 125.0,
                    target_stop_qty: 60,
                    target_stop_price: 124.0,
                    version: 3,
                },
            )
            .unwrap()
            .transition(
                CampaignPositionEvent::StopMoveConfirmed,
                CampaignPosition::ProtectedLong {
                    qty: 60,
                    avg_price: 125.0,
                    stop_qty: 60,
                    stop_price: 124.0,
                    stop_version: 3,
                },
            )
            .unwrap()
            .transition(
                CampaignPositionEvent::RequestPartialExit,
                CampaignPosition::PreReducingLongStop {
                    qty: 60,
                    exit_qty: 20,
                    target_stop_qty: 40,
                    stop_price: 124.0,
                    stop_version: 3,
                },
            )
            .unwrap()
            .transition(
                CampaignPositionEvent::StopPreReduced,
                CampaignPosition::ExitingLong {
                    qty: 60,
                    exit_qty: 20,
                    stop_qty: 40,
                    stop_price: 124.0,
                    stop_version: 4,
                },
            )
            .unwrap();

        // 3. Second independent Long campaign on the SAME ticker ("NVDA")
        let nvda_add = CampaignPosition::Flat
            .transition(
                CampaignPositionEvent::SubmitLongEntry,
                CampaignPosition::EnteringLong { order_qty: 40, original_stop: 126.0 },
            )
            .unwrap()
            .transition(
                CampaignPositionEvent::EntryFilled,
                CampaignPosition::ProtectedLong {
                    qty: 40,
                    avg_price: 130.0,
                    stop_qty: 40,
                    stop_price: 126.0,
                    stop_version: 1,
                },
            )
            .unwrap();

        // 4. Short campaign on TSLA (cannot accidentally transition to ProtectedLong)
        let short_entering = CampaignPosition::Flat
            .transition(
                CampaignPositionEvent::SubmitShortEntry,
                CampaignPosition::EnteringShort { order_qty: 50, original_stop: 260.0 },
            )
            .unwrap();
        assert!(matches!(
            short_entering.clone().transition(
                CampaignPositionEvent::EntryFilled,
                CampaignPosition::ProtectedLong {
                    qty: 50,
                    avg_price: 250.0,
                    stop_qty: 50,
                    stop_price: 260.0,
                    stop_version: 1,
                },
            ),
            Err(TransitionError::InvalidTransition { .. })
        ));
        let short_pos = short_entering
            .transition(
                CampaignPositionEvent::EntryFilled,
                CampaignPosition::ProtectedShort {
                    qty: 50,
                    avg_price: 250.0,
                    stop_qty: 50,
                    stop_price: 260.0,
                    stop_version: 1,
                },
            )
            .unwrap();

        // 5. OrderEntryApp: 2 NVDA campaigns (60 + 40 = 100 broker shares) + 1 TSLA short (50 shares)
        let mut broker_symbols = BTreeMap::new();
        broker_symbols.insert(
            "NVDA".to_string(),
            BrokerSymbol {
                symbol: "NVDA".to_string(),
                broker_qty: 100,
                subscription: Subscription::Live { watchers: 2, last_seq: 1 },
                quote: VersionedCache::Empty,
                position_cache: VersionedCache::Empty,
            },
        );
        broker_symbols.insert(
            "TSLA".to_string(),
            BrokerSymbol {
                symbol: "TSLA".to_string(),
                broker_qty: 500, // large surplus on TSLA must NOT mask over-protection on NVDA!
                subscription: Subscription::Live { watchers: 1, last_seq: 1 },
                quote: VersionedCache::Empty,
                position_cache: VersionedCache::Empty,
            },
        );

        let mut campaigns = BTreeMap::new();
        campaigns.insert(
            "nvda-swing-1".to_string(),
            CampaignBook {
                campaign_id: "nvda-swing-1".to_string(),
                symbol: "NVDA".to_string(),
                campaign_qty: 60,
                live_stop_qty: 40,
                open_exit_qty: 20,
                position: long_exiting,
                reconcile: ReconcileState::Synced,
                override_approval: Approval::Pending { action: "none".to_string() },
                entry_dedup: Idempotency::New,
            },
        );
        campaigns.insert(
            "nvda-add-2".to_string(),
            CampaignBook {
                campaign_id: "nvda-add-2".to_string(),
                symbol: "NVDA".to_string(),
                campaign_qty: 40,
                live_stop_qty: 40,
                open_exit_qty: 0,
                position: nvda_add,
                reconcile: ReconcileState::Synced,
                override_approval: Approval::Pending { action: "none".to_string() },
                entry_dedup: Idempotency::New,
            },
        );
        campaigns.insert(
            "tsla-short-1".to_string(),
            CampaignBook {
                campaign_id: "tsla-short-1".to_string(),
                symbol: "TSLA".to_string(),
                campaign_qty: 50,
                live_stop_qty: 50,
                open_exit_qty: 0,
                position: short_pos,
                reconcile: ReconcileState::Synced,
                override_approval: Approval::Pending { action: "none".to_string() },
                entry_dedup: Idempotency::New,
            },
        );

        let mut app = OrderEntryApp::new(
            FeatureFlag::Enabled,
            2,
            broker,
            broker_symbols,
            campaigns,
            BTreeMap::new(),
            Outbox::Pending { msg: "audit:init".to_string() },
        )
        .expect("multi-campaign Long+Short book passes all Map invariants");
        assert_eq!(app.check_invariants(), Ok(()));

        // Exceeding max_data_lines is caught using `!(b.subscription is Unsubscribed)` (no shadow bool!)
        app.max_data_lines = 1;
        assert_eq!(
            app.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "count(b in broker_symbols where !(b.subscription is Unsubscribed)) <= max_data_lines"
            ))
        );
        app.max_data_lines = 2;

        // Per-ticker over-protection: shrink NVDA broker_qty to 90 while NVDA campaigns total 100
        // (even though TSLA has 500 shares!) -> caught by nested `forall` + filtered `sum`!
        app.broker_symbols.get_mut("NVDA").unwrap().broker_qty = 90;
        assert_eq!(
            app.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "forall b in broker_symbols { sum(c in campaigns where c.symbol == b.symbol => c.live_stop_qty + c.open_exit_qty) <= b.broker_qty }"
            ))
        );
        app.broker_symbols.get_mut("NVDA").unwrap().broker_qty = 100;

        // Over-protecting one NVDA campaign is immediately caught by the compiled `forall` invariant
        app.campaigns.get_mut("nvda-swing-1").unwrap().live_stop_qty = 60;
        assert_eq!(
            app.check_invariants(),
            Err(TransitionError::InvariantViolation(
                "forall c in campaigns { c.live_stop_qty + c.open_exit_qty <= c.campaign_qty }"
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

#[test]
fn wildcard_transitions_apply_to_non_terminal_states_only() {
    let src = r#"
enum Turnstile {
    Locked
        -> Unlocked on Coin
        -> Decommissioned on Retire,
    Unlocked -> Locked on Push,
    Broken { reason: String } -> Locked on Repair,
    Decommissioned -> !,

    * -> Broken on Jam,
}
"#;
    let mut rust_code = compile_to_rust(src).expect("wildcard spec should compile");
    rust_code.push_str(
        r#"
#[cfg(test)]
mod wildcard_tests {
    use super::*;

    #[test]
    fn wildcard_hits_locked_and_unlocked_but_not_terminal_or_self() {
        let b1 = Turnstile::Locked
            .transition(TurnstileEvent::Jam, Turnstile::Broken { reason: "coin stuck".to_string() })
            .expect("Locked can Jam");
        // Broken itself does NOT get a self-loop from `* -> Broken on Jam`
        assert!(matches!(
            b1.clone().transition(TurnstileEvent::Jam, Turnstile::Broken { reason: "again".to_string() }),
            Err(TransitionError::InvalidTransition { .. })
        ));
        // Terminal state Decommissioned does NOT get `* -> Broken on Jam`
        assert!(matches!(
            Turnstile::Decommissioned.transition(
                TurnstileEvent::Jam,
                Turnstile::Broken { reason: "impossible".to_string() },
            ),
            Err(TransitionError::InvalidTransition { .. })
        ));
        // Unlocked can Jam
        let b2 = Turnstile::Unlocked
            .transition(TurnstileEvent::Jam, Turnstile::Broken { reason: "arm stuck".to_string() })
            .expect("Unlocked can Jam");
        assert_eq!(b2.state_name(), "Broken");
    }
}
"#,
    );

    let tmp = std::env::temp_dir().join("spec_lang_wildcard");
    fs::create_dir_all(&tmp).unwrap();
    let rs_path = tmp.join("turnstile.rs");
    let bin_path = tmp.join("turnstile_test");
    fs::write(&rs_path, rust_code).unwrap();

    let status = Command::new("rustc")
        .arg("--edition=2024")
        .arg("--test")
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .status()
        .expect("failed to invoke rustc");
    assert!(status.success(), "rustc failed on wildcard turnstile");

    let run = Command::new(&bin_path)
        .status()
        .expect("failed to run wildcard test binary");
    assert!(run.success(), "wildcard behavioral tests failed");
}

#[test]
fn python_codegen_runs_and_enforces_invariants_and_atomics() {
    let tmp = std::env::temp_dir().join("spec_lang_python_e2e");
    fs::create_dir_all(&tmp).unwrap();

    // 1. Coordinated intersection (`atomic` methods + `async def` hole)
    let coord_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/coordinated_intersection.spec");
    let mut coord_py = compile_file_to_python(&coord_path).expect("python codegen failed");
    assert!(coord_py.contains("async def signal_hardware"));
    coord_py.push_str(
        r#"
inter = CoordinatedIntersection.new()
try:
    inter.handover_to_ns()
    raise AssertionError("expected out-of-order handover to fail")
except TransitionError:
    pass
inter.east_west_to_yellow()
inter.handover_to_ns()
assert inter.north_south == TrafficLightGreen()
assert inter.east_west == TrafficLightRed()
"#,
    );
    let coord_py_path = tmp.join("coordinated_intersection.py");
    fs::write(&coord_py_path, coord_py).unwrap();
    let out = Command::new("python3").arg(&coord_py_path).output().unwrap();
    assert!(
        out.status.success(),
        "python3 failed on coordinated_intersection.py:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. Full multi-file `examples/ibkr_order_entry/order_entry.spec` (`forall`, filtered `sum`, `is Variant`, `atomic`)
    let ibkr_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/ibkr_order_entry/order_entry.spec");
    let mut ibkr_py = compile_file_to_python(&ibkr_path).expect("python codegen failed on ibkr");
    assert!(ibkr_py.contains("async def submit_market_entry_with_stop"));
    ibkr_py.push_str(
        r#"
broker = BrokerSession.new(
    TokenBucketReady(tokens=50, capacity=50),
    BulkheadAvailable(in_flight=0, limit=8),
    CircuitBreakerClosed(failures=0),
)
broker.begin_connect(ConnectionConnecting(attempt=1))
broker.complete_handshake(ConnectionConnected(session_id="tws-1"))
broker.handle_tws1100()
broker.handle_tws1101()
broker.finish_resubscribe()
assert broker.link == IbkrLinkUp()

pos = transition_campaign_position(
    CampaignPositionFlat(),
    CampaignPositionEvent.SUBMIT_LONG_ENTRY,
    CampaignPositionEnteringLong(order_qty=60, original_stop=120.0),
)
pos = transition_campaign_position(
    pos,
    CampaignPositionEvent.ENTRY_FILLED,
    CampaignPositionProtectedLong(qty=60, avg_price=125.0, stop_qty=60, stop_price=120.0, stop_version=1),
)

app = OrderEntryApp.new(
    FeatureFlagEnabled(),
    2,
    broker,
    {
        "NVDA": BrokerSymbol(
            symbol="NVDA",
            broker_qty=60,
            subscription=SubscriptionLive(watchers=1, last_seq=1),
            quote=VersionedCacheEmpty(),
            position_cache=VersionedCacheEmpty(),
        ),
        "TSLA": BrokerSymbol(
            symbol="TSLA",
            broker_qty=500,
            subscription=SubscriptionLive(watchers=1, last_seq=1),
            quote=VersionedCacheEmpty(),
            position_cache=VersionedCacheEmpty(),
        ),
    },
    {
        "nvda-1": CampaignBook(
            campaign_id="nvda-1",
            symbol="NVDA",
            campaign_qty=60,
            live_stop_qty=60,
            open_exit_qty=0,
            position=pos,
            reconcile=ReconcileStateSynced(),
            override_approval=ApprovalPending(action="none"),
            entry_dedup=IdempotencyNew(),
        ),
    },
    {},
    OutboxPending(msg="init"),
)
app.check_invariants()

# Exceeding max_data_lines caught via `isinstance(..., SubscriptionUnsubscribed)`
app.max_data_lines = 1
try:
    app.check_invariants()
    raise AssertionError("expected max_data_lines violation")
except TransitionError as e:
    assert "max_data_lines" in str(e)
app.max_data_lines = 2

# Per-ticker over-protection caught by nested `forall` + filtered `sum` despite TSLA surplus
app.broker_symbols["NVDA"] = replace(app.broker_symbols["NVDA"], broker_qty=50)
try:
    app.check_invariants()
    raise AssertionError("expected per-ticker over-protection violation")
except TransitionError as e:
    assert "broker_qty" in str(e)
"#,
    );
    let ibkr_py_path = tmp.join("ibkr_order_entry.py");
    fs::write(&ibkr_py_path, ibkr_py).unwrap();
    let out = Command::new("python3").arg(&ibkr_py_path).output().unwrap();
    assert!(
        out.status.success(),
        "python3 failed on ibkr_order_entry.py:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn pure_expression_fns_work_in_rust_and_python_including_guards() {
    let tmp = std::env::temp_dir().join("specc_pure_fn_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Verify examples/z80_cpu.spec in Python (bitwise ops, hex literals, `as u16` cast stripping)
    let z80_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/z80_cpu.spec");
    let mut z80_py = compile_file_to_python(&z80_path).expect("z80_cpu python codegen");
    z80_py.push_str(
        r#"
assert half_carry(0x0F, 0x01) is True
assert half_carry(0x01, 0x02) is False
assert im2_addr(0x80, 0x24) == 0x8024
assert is_zero(0) is True
assert is_zero(42) is False
assert is_negative(0x80) is True
assert is_negative(0x7F) is False

cpu = Z80Control.new()
cpu.release_reset()
cpu.grant_dma_from_fetch()
assert isinstance(cpu.bus, BusStateDmaGranted)
assert isinstance(cpu.cycle, CpuCycleBusIdle)
cpu.release_dma()
assert isinstance(cpu.bus, BusStateCpuOwned)
assert isinstance(cpu.cycle, CpuCycleFetchM1)
"#,
    );
    let z80_py_path = tmp.join("z80_cpu.py");
    fs::write(&z80_py_path, z80_py).unwrap();
    let py_out = Command::new("python3").arg(&z80_py_path).output().unwrap();
    assert!(
        py_out.status.success(),
        "python3 failed on z80_cpu.py:\n{}",
        String::from_utf8_lossy(&py_out.stderr)
    );

    // 2. Verify a pure `fn` can be called directly inside `when` guards and `invariant`s (Rust + Python)
    let spec = r#"
fn in_range(v: u64, lo: u64, hi: u64) -> bool = v >= lo && v <= hi;

enum Thermostat {
    Off -> Heating on PowerOn,
    Heating { temp_c: u64 }
        -> Heating on Adjust when in_range(temp_c, 15, 30)
        -> Off on PowerOff,
}

invariant Thermostat {
    Heating {
        in_range(temp_c, 15, 30);
    }
}
"#;
    let mut rs = compile_to_rust(spec).expect("thermostat rust codegen");
    rs.push_str(
        r#"
#[cfg(test)]
mod pure_fn_guard_tests {
    use super::*;

    #[test]
    fn guard_and_invariant_call_pure_fn() {
        assert!(in_range(20, 15, 30));
        assert!(!in_range(50, 15, 30));
        let h = Thermostat::Off
            .transition(ThermostatEvent::PowerOn, Thermostat::Heating { temp_c: 22 })
            .expect("22 in range");
        assert!(h
            .clone()
            .transition(ThermostatEvent::Adjust, Thermostat::Heating { temp_c: 40 })
            .is_err());
    }
}
"#,
    );
    let rs_path = tmp.join("thermostat.rs");
    let bin_path = tmp.join("thermostat_bin");
    fs::write(&rs_path, rs).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "rustc failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&bin_path).output().unwrap();
    assert!(run.status.success());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn type_aliases_work_in_rust_python_and_cross_module_imports() {
    let tmp = std::env::temp_dir().join("specc_type_aliases_e2e");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Reject duplicate type/alias names and cyclic aliases
    let dup = r#"
        type PriceTicks = i64;
        type PriceTicks { v: i64 }
    "#;
    let errs = check_source(dup).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("Duplicate type 'PriceTicks'")));

    let cyclic = r#"
        type A = B;
        type B = A;
    "#;
    let errs = check_source(cyclic).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("Cyclic type alias")));

    // 2. Cross-module type aliases (local `self::fixed`) used across `type`, `enum`, `system`, `fn`, and holes
    let fixed_spec = r#"
type PriceTicks = i64;
type UsdcMicros = i128;
type TickerSet = Set<String>;
"#;
    let perp_spec = r#"
use self::fixed::{PriceTicks, UsdcMicros, TickerSet};

type MarginQuote {
    mark: PriceTicks,
    collateral: UsdcMicros,
}

type QuoteMap = Map<String, MarginQuote>;

fn has_collateral(c: UsdcMicros) -> bool = c > 0;

enum MarginMode {
    Healthy { collateral: UsdcMicros }
        -> Warning on Drawdown when collateral > 0
        -> Liquidated on Liquidate,
    Warning { collateral: UsdcMicros }
        -> Healthy on TopUp when has_collateral(collateral)
        -> Liquidated on Liquidate,
    Liquidated -> !,
}

system PerpAccount {
    mode: MarginMode,
    watched: TickerSet,
    quotes: QuoteMap,
}

invariant PerpAccount {
    forall q in quotes { q.collateral >= 0 };
}

fn mark_pnl(entry: PriceTicks, mark: PriceTicks) -> UsdcMicros implement;
"#;

    fs::write(tmp.join("fixed.spec"), fixed_spec).unwrap();
    let perp_path = tmp.join("perp.spec");
    fs::write(&perp_path, perp_spec).unwrap();

    // Rust e2e
    let mut rs = compile_file_to_rust(&perp_path).expect("rust compile with type aliases");
    assert!(rs.contains("pub type PriceTicks = i64;"));
    assert!(rs.contains("pub type UsdcMicros = i128;"));
    assert!(rs.contains("pub type TickerSet = BTreeSet<String>;"));
    assert!(rs.contains("pub type QuoteMap = BTreeMap<String, MarginQuote>;"));
    rs.push_str(
        r#"
#[cfg(test)]
mod alias_tests {
    use super::*;

    #[test]
    fn aliases_interoperate_with_primitives_and_collections() {
        let mark: PriceTicks = 52_500;
        let collateral: UsdcMicros = 1_000_000;
        let mut quotes: QuoteMap = QuoteMap::new();
        quotes.insert("BTC-PERP".to_string(), MarginQuote { mark, collateral });
        let mut watched: TickerSet = TickerSet::new();
        watched.insert("BTC-PERP".to_string());

        let acc = PerpAccount::new(MarginMode::Healthy { collateral }, watched, quotes)
            .expect("valid account");
        assert_eq!(acc.check_invariants(), Ok(()));
        assert!(has_collateral(collateral));
    }
}
"#,
    );
    let rs_path = tmp.join("perp.rs");
    let bin_path = tmp.join("perp_bin");
    fs::write(&rs_path, rs).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "rustc failed on type aliases:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    assert!(Command::new(&bin_path).status().unwrap().success());

    // Python e2e
    let mut py = compile_file_to_python(&perp_path).expect("python compile with type aliases");
    assert!(py.contains("PriceTicks = int"));
    assert!(py.contains("UsdcMicros = int"));
    assert!(py.contains("TickerSet = set[str]"));
    assert!(py.contains("QuoteMap = dict[str, MarginQuote]"));
    py.push_str(
        r#"
acc = PerpAccount.new(
    MarginModeHealthy(collateral=1_000_000),
    {"BTC-PERP"},
    {"BTC-PERP": MarginQuote(mark=52_500, collateral=1_000_000)},
)
acc.check_invariants()
assert has_collateral(10) is True
"#,
    );
    let py_path = tmp.join("perp.py");
    fs::write(&py_path, py).unwrap();
    let py_out = Command::new("python3").arg(&py_path).output().unwrap();
    assert!(
        py_out.status.success(),
        "python3 failed on type aliases:\n{}",
        String::from_utf8_lossy(&py_out.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn serde_codegen_option_emits_derives_only_when_enabled() {
    let spec = r#"
use std::resilience::Retrying;

type PriceTicks = i64;

type OrderCfg {
    ticker: String,
    limit_ticks: PriceTicks,
}

enum OrderState {
    Open -> Filled on Fill,
    Filled -> !,
}

system Engine {
    cfg: OrderCfg,
    order: OrderState = Open,
    retry: Retrying<String, u16> = Idle,
}
"#;
    let default_rs = compile_to_rust(spec).expect("default rust compile");
    assert!(
        !default_rs.contains("serde::"),
        "default codegen must emit zero serde references"
    );

    let serde_rs = compile_to_rust_with_options(spec, CodegenOptions { serde: true })
        .expect("serde rust compile");

    // Serialize-only on &'static str reflection/error/audit types
    assert!(serde_rs.contains("#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]\npub enum TransitionError"));
    assert!(serde_rs.contains("#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]\npub struct StateMeta"));
    assert!(serde_rs.contains("#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]\npub struct TransitionMeta"));
    assert!(serde_rs.contains("#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]\npub struct MachineMeta"));
    assert!(serde_rs.contains("#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]\npub struct TransitionRecord"));

    // Serialize + Deserialize on domain types, enums (root + submodules), events, and systems
    assert!(serde_rs.contains("#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]\npub struct OrderCfg"));
    assert!(serde_rs.contains("#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]\npub enum OrderState"));
    assert!(serde_rs.contains("#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]\npub enum OrderStateEvent"));
    assert!(serde_rs.contains("#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]\npub struct Engine"));
    // Submodule (`std_resilience::Retrying`) must also derive Serialize + Deserialize!
    assert!(serde_rs.contains("    #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]\n    pub enum Retrying<Req, Res>"));
    assert!(serde_rs.contains("    #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]\n    pub enum RetryingEvent"));
}

#[test]
fn fsm_metadata_display_error_and_transition_audited_e2e() {
    let spec = r#"
use std::resilience::Retrying;

enum MarginState {
    Nominal { ratio_bps: u64 }
        -> MarginCall on DropBelowMaintenance when ratio_bps < 500
        -> Liquidated on ForceLiquidate,
    MarginCall { ratio_bps: u64 }
        -> Nominal on DepositCollateral when ratio_bps >= 500
        -> Liquidated on ForceLiquidate,
    Liquidated -> !,
}

invariant MarginState {
    Nominal { ratio_bps >= 500; }
}
"#;

    let mut rs = compile_to_rust(spec).expect("compile fsm metadata test");
    rs.push_str(
        r#"
#[cfg(test)]
mod meta_and_audit_tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn transition_error_implements_display_and_error() {
        let e1 = TransitionError::InvalidTransition {
            from: "Liquidated",
            event: "DepositCollateral",
            to: "Nominal",
        };
        assert_eq!(
            e1.to_string(),
            "invalid transition: Liquidated --DepositCollateral--> Nominal"
        );
        let boxed: Box<dyn Error> = Box::new(e1);
        assert!(boxed.to_string().contains("Liquidated"));

        let e2 = TransitionError::GuardFailed("ratio_bps < 500");
        assert_eq!(e2.to_string(), "guard failed: ratio_bps < 500");

        let e3 = TransitionError::InvariantViolation("ratio_bps >= 500");
        assert_eq!(e3.to_string(), "invariant violation: ratio_bps >= 500");
    }

    #[test]
    fn static_meta_works_for_concrete_and_generic_machines() {
        let meta = MarginState::meta();
        assert_eq!(meta, &MarginState::META);
        assert_eq!(meta.name, "MarginState");
        assert_eq!(meta.states.len(), 3);
        assert_eq!(meta.states[0], StateMeta { name: "Nominal", terminal: false });
        assert_eq!(meta.states[2], StateMeta { name: "Liquidated", terminal: true });
        assert_eq!(meta.transitions.len(), 4);
        assert_eq!(
            meta.transitions[0],
            TransitionMeta {
                from: "Nominal",
                event: "DropBelowMaintenance",
                to: "MarginCall",
                guard: Some("ratio_bps < 500"),
            }
        );
        assert_eq!(
            meta.transitions[1],
            TransitionMeta {
                from: "Nominal",
                event: "ForceLiquidate",
                to: "Liquidated",
                guard: None,
            }
        );

        // Generic std machine metadata works identically
        let rmeta = Retrying::<String, u16>::meta();
        assert_eq!(rmeta.name, "Retrying");
        assert!(rmeta.states.iter().any(|s| s.name == "Succeeded" && s.terminal));
        assert!(rmeta.transitions.iter().any(|t| t.event == "TransientErr" && t.guard == Some("attempt < 3")));
    }

    #[test]
    fn transition_audited_returns_record_with_spec_hash_and_propagates_errors() {
        let s = MarginState::Nominal { ratio_bps: 400 };
        let (next, rec) = s
            .transition_audited(
                MarginStateEvent::DropBelowMaintenance,
                MarginState::MarginCall { ratio_bps: 400 },
            )
            .expect("valid guarded transition");
        assert_eq!(next, MarginState::MarginCall { ratio_bps: 400 });
        assert_eq!(
            rec,
            TransitionRecord {
                machine: "MarginState",
                from: "Nominal",
                event: "DropBelowMaintenance",
                to: "MarginCall",
                spec_hash: SPEC_HASH,
            }
        );

        // Guard failure propagates cleanly
        let err = next
            .transition_audited(
                MarginStateEvent::DepositCollateral,
                MarginState::Nominal { ratio_bps: 600 },
            )
            .unwrap_err();
        assert_eq!(err, TransitionError::GuardFailed("ratio_bps >= 500"));

        // Generic std machine audited transition works too
        let (inflight, rrec) = Retrying::<String, u16>::Idle
            .transition_audited(
                RetryingEvent::Start,
                Retrying::InFlight { req: "ping".to_string(), attempt: 1 },
            )
            .expect("retrying start");
        assert_eq!(inflight.state_name(), "InFlight");
        assert_eq!(rrec.machine, "Retrying");
        assert_eq!(rrec.from, "Idle");
        assert_eq!(rrec.event, "Start");
        assert_eq!(rrec.to, "InFlight");
        assert_eq!(rrec.spec_hash, SPEC_HASH);
    }
}
"#,
    );

    let tmp = std::env::temp_dir().join("specc_meta_audit_e2e");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let rs_path = tmp.join("margin.rs");
    let bin_path = tmp.join("margin_bin");
    fs::write(&rs_path, rs).unwrap();

    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "rustc failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "meta/audit tests failed:\n{}",
        String::from_utf8_lossy(&run.stdout)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn inspect_json_emits_valid_schema_and_escapes_strings() {
    let spec = r#"
use std::resilience::Retrying;

type PriceTicks = i64;

type Config {
    max_ticks: PriceTicks,
}

fn is_positive(x: PriceTicks) -> bool = x > 0;

enum Gate {
    Closed -> Open on Unlock,
    Open { limit: PriceTicks } -> Closed on Lock when limit > 0,
    Retired -> !,
    * -> Retired on Retire,
}

system Facility {
    cfg: Config,
    gate: Gate = Closed,
    retry: Retrying<String, u16> = Idle,

    atomic CloseGate {
        gate: Open -> Closed on Lock;
    }
}

invariant Facility {
    !(gate == Retired);
}

fn calc_fee(ticks: PriceTicks) -> i64 implement;
async effect notify_ops(msg: String) -> Result<(), String> implement;
"#;

    let json_text = inspect_source_json(spec).expect("inspect_source_json");
    let tmp = std::env::temp_dir().join("specc_inspect_json_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let json_path = tmp.join("inspect.json");
    fs::write(&json_path, &json_text).unwrap();

    let py_check = r#"
import json, sys
with open(sys.argv[1]) as f:
    data = json.load(f)

assert isinstance(data["spec_hash"], str) and len(data["spec_hash"]) == 16
assert data["type_aliases"] == [{"name": "PriceTicks", "target": "i64", "module": None}]
assert [t["name"] for t in data["types"]] == ["Config"]

machine_names = [m["name"] for m in data["machines"]]
assert "Gate" in machine_names
assert "Retrying" in machine_names
# Unused std::resilience machines must NOT leak into inspect output
assert "Bulkhead" not in machine_names

gate = next(m for m in data["machines"] if m["name"] == "Gate")
assert any(s["name"] == "Retired" and s["terminal"] is True for s in gate["states"])
assert any(t["from"] == "Open" and t["event"] == "Lock" and t["to"] == "Closed" and t["guard"] == "limit > 0" for t in gate["transitions"])

assert len(data["systems"]) == 1
assert data["systems"][0]["atomics"][0]["name"] == "CloseGate"
assert len(data["invariants"]) >= 1
assert [fn["name"] for fn in data["pure_fns"]] == ["is_positive"]
assert len(data["holes"]) == 2
assert data["holes"][0] == {
    "kind": "fn",
    "is_async": False,
    "name": "calc_fee",
    "params": [{"name": "ticks", "ty": "PriceTicks"}],
    "ret_ty": "i64",
}
assert data["holes"][1]["kind"] == "effect"
assert data["holes"][1]["is_async"] is True
"#;
    let out = Command::new("python3")
        .args(["-c", py_check])
        .arg(&json_path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "JSON validation failed:\nstderr: {}\njson:\n{}",
        String::from_utf8_lossy(&out.stderr),
        json_text
    );

    // Multi-file inspect on ibkr_order_entry
    let ibkr_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/ibkr_order_entry/order_entry.spec");
    let ibkr_json = inspect_file_json(&ibkr_path).expect("inspect ibkr");
    let ibkr_json_path = tmp.join("ibkr.json");
    fs::write(&ibkr_json_path, &ibkr_json).unwrap();
    let py_ibkr = Command::new("python3")
        .args([
            "-c",
            "import json, sys; d = json.load(open(sys.argv[1])); names = {m['name'] for m in d['machines']}; assert {'CampaignPosition', 'Connection', 'IbkrLink'}.issubset(names)",
        ])
        .arg(&ibkr_json_path)
        .output()
        .unwrap();
    assert!(
        py_ibkr.status.success(),
        "ibkr inspect JSON validation failed:\n{}",
        String::from_utf8_lossy(&py_ibkr.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn category_split_hole_traits_and_native_async_holes_e2e() {
    let tmp = std::env::temp_dir().join("specc_split_holes_e2e");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Spec with all 3 hole categories (including a 0-parameter async effect)
    let full_spec = r#"
type PriceMicros = i64;

enum OrderGate {
    Idle -> Open on Submit,
    Open -> Filled on Fill,
    Filled -> !,
}

fn size_order(entry: PriceMicros, stop: PriceMicros) -> i64 implement;
effect append_audit(entry_json: String) -> Result<u64, String> implement;
async effect fetch_catalog() -> Result<Vec<String>, String> implement;
async effect send_order(ticker: String, qty: i64) -> Result<String, String> implement;
"#;

    let mut rs = compile_to_rust(full_spec).expect("compile full split-holes spec");
    assert!(rs.contains("pub trait Holes {"));
    assert!(rs.contains("pub trait PureHoles {"));
    assert!(rs.contains("pub trait EffectHoles {"));
    assert!(rs.contains("#[allow(async_fn_in_trait)]\npub trait AsyncHoles {"));
    assert!(rs.contains("async fn fetch_catalog(&self) -> Result<Vec<String>, String>;"));
    assert!(rs.contains("async fn send_order(&self, ticker: String, qty: i64) -> Result<String, String>;"));

    // Implement PureHoles, EffectHoles, and AsyncHoles on three separate structs and `.await`
    // AsyncHoles using a zero-dependency std::task::Waker + block_on helper.
    rs.push_str(
        r#"
#[cfg(test)]
mod split_holes_tests {
    use super::*;
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    fn block_on<F: Future>(fut: F) -> F::Output {
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        let mut fut = pin!(fut);
        loop {
            match fut.as_mut().poll(&mut cx) {
                Poll::Ready(val) => return val,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct PureMath;
    impl PureHoles for PureMath {
        fn size_order(&self, entry: PriceMicros, stop: PriceMicros) -> i64 {
            (entry - stop).abs()
        }
    }

    struct LocalAudit;
    impl EffectHoles for LocalAudit {
        fn append_audit(&self, entry_json: String) -> Result<u64, String> {
            Ok(entry_json.len() as u64)
        }
    }

    struct VenueClient;
    impl AsyncHoles for VenueClient {
        async fn fetch_catalog(&self) -> Result<Vec<String>, String> {
            Ok(vec!["BTC-PERP".to_string(), "ETH-PERP".to_string()])
        }

        async fn send_order(&self, ticker: String, qty: i64) -> Result<String, String> {
            Ok(format!("ord-{}-{}", ticker, qty))
        }
    }

    #[test]
    fn separate_structs_implement_split_traits_and_await_async_holes() {
        let math = PureMath;
        assert_eq!(math.size_order(100_000_000, 95_000_000), 5_000_000);

        let audit = LocalAudit;
        assert_eq!(audit.append_audit("{\"ok\":true}".to_string()), Ok(11));

        let client = VenueClient;
        let markets = block_on(client.fetch_catalog()).expect("catalog ok");
        assert_eq!(markets, vec!["BTC-PERP".to_string(), "ETH-PERP".to_string()]);

        let order_id = block_on(async {
            let qty = math.size_order(105, 100);
            client.send_order("BTC-PERP".to_string(), qty).await
        })
        .expect("async order ok");
        assert_eq!(order_id, "ord-BTC-PERP-5");
    }
}
"#,
    );

    let rs_path = tmp.join("split_holes.rs");
    let bin_path = tmp.join("split_holes_bin");
    fs::write(&rs_path, &rs).unwrap();

    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "rustc failed on split holes (with -D warnings):\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "split holes test binary failed:\n{}",
        String::from_utf8_lossy(&run.stdout)
    );

    // 2. Empty split traits must NOT be emitted
    let pure_only_spec = r#"
enum Flag { Off -> On on Flip, On -> Off on Flip }
fn compute(x: i64) -> i64 implement;
"#;
    let pure_only_rs = compile_to_rust(pure_only_spec).expect("pure-only rust");
    assert!(pure_only_rs.contains("pub trait Holes {"));
    assert!(pure_only_rs.contains("pub trait PureHoles {"));
    assert!(!pure_only_rs.contains("pub trait EffectHoles"));
    assert!(!pure_only_rs.contains("pub trait AsyncHoles"));

    let async_only_spec = r#"
enum Flag { Off -> On on Flip, On -> Off on Flip }
async effect notify(msg: String) -> Result<(), String> implement;
"#;
    let async_only_rs = compile_to_rust(async_only_spec).expect("async-only rust");
    assert!(async_only_rs.contains("pub trait Holes {"));
    assert!(!async_only_rs.contains("pub trait PureHoles"));
    assert!(!async_only_rs.contains("pub trait EffectHoles"));
    assert!(async_only_rs.contains("pub trait AsyncHoles {"));

    // 3. Python codegen emits companion PureHoles, EffectHoles, AsyncHoles Protocols (omitting empty)
    let full_spec_path = tmp.join("full_holes.spec");
    fs::write(&full_spec_path, full_spec).unwrap();
    let mut py = compile_file_to_python(&full_spec_path).expect("compile full split-holes python");
    assert!(py.contains("class Holes(Protocol):"));
    assert!(py.contains("class PureHoles(Protocol):"));
    assert!(py.contains("class EffectHoles(Protocol):"));
    assert!(py.contains("class AsyncHoles(Protocol):"));
    assert!(py.contains("    async def fetch_catalog(self) -> list[str] | str: ..."));
    assert!(py.contains("    async def send_order(self, ticker: str, qty: int) -> str | str: ..."));

    py.push_str(
        r#"
import asyncio

class PureImpl:
    def size_order(self, entry: PriceMicros, stop: PriceMicros) -> int:
        return abs(entry - stop)

class EffectImpl:
    def append_audit(self, entry_json: str) -> int | str:
        return len(entry_json)

class AsyncImpl:
    async def fetch_catalog(self) -> list[str] | str:
        return ["BTC-PERP"]

    async def send_order(self, ticker: str, qty: int) -> str | str:
        return f"ord-{ticker}-{qty}"

p: PureHoles = PureImpl()
e: EffectHoles = EffectImpl()
a: AsyncHoles = AsyncImpl()
assert p.size_order(100, 95) == 5
assert e.append_audit("{}") == 2
assert asyncio.run(a.fetch_catalog()) == ["BTC-PERP"]
assert asyncio.run(a.send_order("BTC-PERP", 5)) == "ord-BTC-PERP-5"
"#,
    );
    let py_path = tmp.join("split_holes.py");
    fs::write(&py_path, py).unwrap();
    let py_out = Command::new("python3").arg(&py_path).output().unwrap();
    assert!(
        py_out.status.success(),
        "python3 failed on split holes:\n{}",
        String::from_utf8_lossy(&py_out.stderr)
    );

    let pure_only_path = tmp.join("pure_only.spec");
    fs::write(&pure_only_path, pure_only_spec).unwrap();
    let pure_only_py = compile_file_to_python(&pure_only_path).expect("pure-only python");
    assert!(pure_only_py.contains("class Holes(Protocol):"));
    assert!(pure_only_py.contains("class PureHoles(Protocol):"));
    assert!(!pure_only_py.contains("class EffectHoles"));
    assert!(!pure_only_py.contains("class AsyncHoles"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn types_and_helpers_only_library_spec_passes_rust_and_python_tests() {
    let tmp = std::env::temp_dir().join("specc_library_module_e2e");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let lib_spec = r#"
type PriceMicros = i64;
type QtyCenti = i64;

type Quote {
    bid_micros: PriceMicros,
    ask_micros: PriceMicros,
}

fn is_valid_tick(price: PriceMicros, tick: PriceMicros) -> bool =
    tick > 0 && price > 0 && (price % tick) == 0;
"#;

    let mut rs = compile_to_rust(lib_spec).expect("compile types-only library spec");
    assert!(rs.contains("fn spec_compiles_and_has_machines()"));
    assert!(rs.contains("assert!(4 > 0);"));
    rs.push_str(
        r#"
#[cfg(test)]
mod library_helper_tests {
    use super::*;

    #[test]
    fn helpers_and_types_work() {
        let q = Quote { bid_micros: 100_000, ask_micros: 101_000 };
        assert!(is_valid_tick(q.bid_micros, 1_000));
        assert!(!is_valid_tick(100_500, 1_000));
    }
}
"#,
    );

    let rs_path = tmp.join("types_lib.rs");
    let bin_path = tmp.join("types_lib_bin");
    fs::write(&rs_path, rs).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "rustc failed on types-only library spec:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "types-only library test binary failed:\n{}",
        String::from_utf8_lossy(&run.stdout)
    );

    let spec_path = tmp.join("types_lib.spec");
    fs::write(&spec_path, lib_spec).unwrap();
    let mut py = compile_file_to_python(&spec_path).expect("python types-only library spec");
    py.push_str(
        r#"
q = Quote(bid_micros=100_000, ask_micros=101_000)
assert is_valid_tick(q.bid_micros, 1_000) is True
assert is_valid_tick(100_500, 1_000) is False
"#,
    );
    let py_path = tmp.join("types_lib.py");
    fs::write(&py_path, py).unwrap();
    let py_out = Command::new("python3").arg(&py_path).output().unwrap();
    assert!(
        py_out.status.success(),
        "python3 failed on types-only library spec:\n{}",
        String::from_utf8_lossy(&py_out.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn atomic_wildcards_and_require_guards_checker_validation() {
    let base = r#"
enum Focus {
    Shortcuts -> Modal on OpenModal,
    Modal -> Shortcuts on CloseModal,
}
enum Feed {
    Empty -> Live on Ready,
    Live { epoch: u64 } -> Empty on Reset,
}
enum Arm {
    Disarmed -> Armed on ArmUp,
    Armed -> Disarmed on SafetyDisarm,
}
"#;

    // 1. Wildcard targeting unknown state
    let bad_target = format!(
        "{base}\nsystem S {{\n    arm: Arm = Disarmed,\n    atomic Reset {{ arm: * -> Ghost on SafetyDisarm; }}\n}}\n"
    );
    let errs = spec_lang::check::check(&spec_lang::parser::parse(&bad_target).unwrap()).unwrap_err();
    assert!(
        errs.iter().any(|d| d.message.contains("targets unknown state 'Ghost'")),
        "unexpected diagnostics: {:?}",
        errs
    );

    // 2. Wildcard with event matching no legal transition
    let bad_event = format!(
        "{base}\nsystem S {{\n    arm: Arm = Disarmed,\n    atomic Reset {{ arm: * -> Disarmed on NoSuchEvent; }}\n}}\n"
    );
    let errs = spec_lang::check::check(&spec_lang::parser::parse(&bad_event).unwrap()).unwrap_err();
    assert!(
        errs.iter().any(|d| d.message.contains("matches no legal transition")),
        "unexpected diagnostics: {:?}",
        errs
    );

    // 3. Require referencing unknown field
    let bad_req_field = format!(
        "{base}\nsystem S {{\n    arm: Arm = Disarmed,\n    atomic Go {{ require ghost == Shortcuts; arm: Disarmed -> Armed on ArmUp; }}\n}}\n"
    );
    let errs =
        spec_lang::check::check(&spec_lang::parser::parse(&bad_req_field).unwrap()).unwrap_err();
    assert!(
        errs.iter().any(|d| d.message.contains("unknown field 'ghost'")),
        "unexpected diagnostics: {:?}",
        errs
    );

    // 4. Require referencing non-enum field
    let bad_req_non_enum = format!(
        "{base}\nsystem S {{\n    count: u64,\n    arm: Arm = Disarmed,\n    atomic Go {{ require count == Zero; arm: Disarmed -> Armed on ArmUp; }}\n}}\n"
    );
    let errs =
        spec_lang::check::check(&spec_lang::parser::parse(&bad_req_non_enum).unwrap()).unwrap_err();
    assert!(
        errs.iter().any(|d| d.message.contains("non-enum type 'u64'")),
        "unexpected diagnostics: {:?}",
        errs
    );

    // 5. Require referencing unknown state
    let bad_req_state = format!(
        "{base}\nsystem S {{\n    focus: Focus = Shortcuts,\n    arm: Arm = Disarmed,\n    atomic Go {{ require focus == Bogus; arm: Disarmed -> Armed on ArmUp; }}\n}}\n"
    );
    let errs =
        spec_lang::check::check(&spec_lang::parser::parse(&bad_req_state).unwrap()).unwrap_err();
    assert!(
        errs.iter().any(|d| d.message.contains("unknown state 'Focus::Bogus'")),
        "unexpected diagnostics: {:?}",
        errs
    );

    // 6. Require using `==` on payload-carrying variant guides user to `is`
    let bad_req_payload_eq = format!(
        "{base}\nsystem S {{\n    feed: Feed = Empty,\n    arm: Arm = Disarmed,\n    atomic Go {{ require feed == Live; arm: Disarmed -> Armed on ArmUp; }}\n}}\n"
    );
    let errs = spec_lang::check::check(&spec_lang::parser::parse(&bad_req_payload_eq).unwrap())
        .unwrap_err();
    assert!(
        errs.iter()
            .any(|d| d.message.contains("payload state 'Feed::Live'") && d.message.contains("feed is Live")),
        "unexpected diagnostics: {:?}",
        errs
    );

    // 7. Empty require clause fails parse cleanly
    let empty_req = format!(
        "{base}\nsystem S {{\n    arm: Arm = Disarmed,\n    atomic Go {{ require; arm: Disarmed -> Armed on ArmUp; }}\n}}\n"
    );
    assert!(spec_lang::parser::parse(&empty_req).is_err());

    // 8. Compound boolean require with `==`, `!=`, `is`, `!`, `&&`, `||`, parentheses passes check
    let valid_compound = format!(
        "{base}\nsystem S {{\n    focus: Focus = Shortcuts,\n    feed: Feed = Empty,\n    arm: Arm = Disarmed,\n    atomic Go {{\n        require focus == Shortcuts && (feed is Live || !(feed is Empty));\n        require focus != Modal;\n        arm: Disarmed -> Armed on ArmUp;\n    }}\n}}\n"
    );
    assert!(
        spec_lang::check::check(&spec_lang::parser::parse(&valid_compound).unwrap()).is_ok()
    );
}

#[test]
fn atomic_wildcards_and_require_guards_verify_and_e2e() {
    let tmp = std::env::temp_dir().join("specc_atomic_wildcards_require_e2e");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. `examples/safety_interlock.spec` verifies with 0 deadlocks and 0 violations
    let interlock_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/safety_interlock.spec");
    let pkg = spec_lang::loader::load_from_file(&interlock_path).expect("load safety_interlock");
    spec_lang::check::check_package(&pkg).expect("check safety_interlock");
    let report = spec_lang::verify::verify_package(&pkg);
    assert!(
        !report.has_failures(),
        "expected safety_interlock.spec to verify cleanly, got: {:?}",
        report
    );
    assert_eq!(report.systems.len(), 1);
    assert!(report.systems[0].states_explored >= 10);

    // 2. Removing `require focus == ShortcutsActive;` from `ArmInterlock` produces a counterexample
    let interlock_src = fs::read_to_string(&interlock_path).unwrap();
    let buggy_src = interlock_src.replacen("        require focus == ShortcutsActive;\n", "", 1);
    assert_ne!(interlock_src, buggy_src);
    let buggy_path = tmp.join("buggy_interlock.spec");
    fs::write(&buggy_path, &buggy_src).unwrap();
    let buggy_pkg = spec_lang::loader::load_from_file(&buggy_path).expect("load buggy");
    let buggy_report = spec_lang::verify::verify_package(&buggy_pkg);
    assert!(
        buggy_report.has_failures(),
        "expected counterexample when require guard is removed"
    );
    let ce = buggy_report.systems[0].counterexample.as_ref().unwrap();
    assert!(ce.invariant.contains("ModalLocked"));

    // 3. Read-only `require` field not mutated by any atomic still steps freely in BFS
    let readonly_spec = r#"
enum Gate {
    Closed -> Open on OpenGate,
    Open -> Closed on CloseGate,
}
enum Job {
    Idle -> Running on Start,
    Running -> Idle on Stop,
}
system ReadonlyGate {
    gate: Gate = Closed,
    job: Job = Idle,

    atomic StartJob {
        require gate == Open;
        job: Idle -> Running on Start;
    }
    atomic StopJob {
        job: Running -> Idle on Stop;
    }
}
invariant ReadonlyGate {
    // Gate can close freely while Job is Running, so this MUST fail verify!
    !(gate == Closed && job == Running);
}
"#;
    let ro_path = tmp.join("readonly_gate.spec");
    fs::write(&ro_path, readonly_spec).unwrap();
    let ro_pkg = spec_lang::loader::load_from_file(&ro_path).unwrap();
    spec_lang::check::check_package(&ro_pkg).unwrap();
    let ro_report = spec_lang::verify::verify_package(&ro_pkg);
    assert!(
        ro_report.has_failures(),
        "expected uncoordinated read-only field `gate` to step freely and catch invariant violation"
    );

    // 4. Compile `examples/safety_interlock.spec` to Rust with `-D warnings` and test all runtime behaviors
    let mut rs = compile_file_to_rust(&interlock_path).expect("compile safety_interlock to rust");
    rs.push_str(
        r#"
#[cfg(test)]
mod interlock_e2e_tests {
    use super::*;

    #[test]
    fn wildcard_steps_and_require_guards_behave_atomically() {
        let mut sys = SafetyInterlock::new().expect("init");

        // `require feed is Live` fails cleanly without mutating state
        assert_eq!(
            sys.arm_interlock(),
            Err(TransitionError::GuardFailed("feed is Live"))
        );
        assert_eq!(sys.arm, ArmState::Disarmed);

        // Partial wildcard `feed: * -> Faulted on FeedError` rejects `Empty` (no FeedError edge)
        assert!(matches!(
            sys.feed_trip_fault(FeedState::Faulted { reason: "err".into() }),
            Err(TransitionError::InvalidTransition { from: "Empty", .. })
        ));
        assert_eq!(sys.feed, FeedState::Empty);

        // Wildcard `open_modal` succeeds idempotently when `arm` is already `Disarmed`
        sys.open_modal().expect("open modal from shortcuts + disarmed");
        assert_eq!(sys.focus, FocusGate::ModalLocked);
        assert_eq!(sys.arm, ArmState::Disarmed);

        // `require focus != ModalLocked` rejects double open
        assert_eq!(
            sys.open_modal(),
            Err(TransitionError::GuardFailed("focus != ModalLocked"))
        );
        sys.close_modal().expect("close modal");

        // Wrong target variant passed to payload wildcard is rejected
        assert!(matches!(
            sys.reload_feed(FeedState::Empty),
            Err(TransitionError::InvalidTransition { .. })
        ));

        // Wildcard reload from Empty -> Loading { epoch: 1 }
        sys.reload_feed(FeedState::Loading { epoch: 1 }).expect("load epoch 1");
        assert_eq!(sys.feed, FeedState::Loading { epoch: 1 });

        // Self-looping wildcard `Loading -> Loading on RequestFeed` STILL enforces `next.epoch > prev.epoch`
        assert_eq!(
            sys.reload_feed(FeedState::Loading { epoch: 1 }),
            Err(TransitionError::InvariantViolation("next.epoch > prev.epoch"))
        );
        sys.reload_feed(FeedState::Loading { epoch: 2 }).expect("load epoch 2");
        sys.feed_arrived(FeedState::Live { epoch: 2 }).expect("feed live");

        // Arm while ShortcutsActive + Live
        sys.arm_interlock().expect("arm");
        sys.select_target_level(ArmState::Confirming { price_ticks: 100 })
            .expect("select level");

        // Focus text input blocks confirm via `require focus == ShortcutsActive`
        sys.focus_text_input().expect("focus input");
        assert_eq!(
            sys.confirm_target_level(),
            Err(TransitionError::GuardFailed("focus == ShortcutsActive"))
        );

        // Single wildcard `open_modal` works from TextInputFocused + Confirming -> ModalLocked + Disarmed
        sys.open_modal().expect("open modal from input + confirming");
        assert_eq!(sys.focus, FocusGate::ModalLocked);
        assert_eq!(sys.arm, ArmState::Disarmed);

        // Re-arm and verify `feed_trip_fault` atomically faults feed + disarms arm
        sys.close_modal().expect("close modal");
        sys.arm_interlock().expect("re-arm");
        sys.feed_trip_fault(FeedState::Faulted { reason: "gap".into() })
            .expect("fault feed and disarm");
        assert!(matches!(sys.feed, FeedState::Faulted { .. }));
        assert_eq!(sys.arm, ArmState::Disarmed);
    }
}
"#,
    );

    let rs_path = tmp.join("safety_interlock.rs");
    let bin_path = tmp.join("safety_interlock_bin");
    fs::write(&rs_path, rs).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "rustc -D warnings failed on safety_interlock:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "safety_interlock rust test failed:\n{}",
        String::from_utf8_lossy(&run.stdout)
    );

    // 5. Compile `examples/safety_interlock.spec` to Python and run matching behavioral assertions
    let mut py = compile_file_to_python(&interlock_path).expect("compile safety_interlock to py");
    py.push_str(
        r#"
sys = SafetyInterlock.new()

try:
    sys.arm_interlock()
    raise AssertionError("expected GuardFailed")
except TransitionError as e:
    assert "GuardFailed: feed is Live" in str(e)

try:
    sys.feed_trip_fault(FeedStateFaulted(reason="err"))
    raise AssertionError("expected InvalidTransition from Empty")
except TransitionError as e:
    assert "InvalidTransition" in str(e)

sys.open_modal()
assert sys.focus == FocusGateModalLocked()
assert sys.arm == ArmStateDisarmed()

try:
    sys.open_modal()
    raise AssertionError("expected GuardFailed on double open")
except TransitionError as e:
    assert "GuardFailed: focus != ModalLocked" in str(e)

sys.close_modal()
sys.reload_feed(FeedStateLoading(epoch=1))

try:
    sys.reload_feed(FeedStateLoading(epoch=1))
    raise AssertionError("expected InvariantViolation on non-increasing epoch")
except TransitionError as e:
    assert "InvariantViolation" in str(e)

sys.reload_feed(FeedStateLoading(epoch=2))
sys.feed_arrived(FeedStateLive(epoch=2))
sys.arm_interlock()
sys.select_target_level(ArmStateConfirming(price_ticks=100))
sys.focus_text_input()

try:
    sys.confirm_target_level()
    raise AssertionError("expected GuardFailed while TextInputFocused")
except TransitionError as e:
    assert "GuardFailed: focus == ShortcutsActive" in str(e)

sys.open_modal()
assert sys.focus == FocusGateModalLocked()
assert sys.arm == ArmStateDisarmed()
"#,
    );
    let py_path = tmp.join("safety_interlock.py");
    fs::write(&py_path, py).unwrap();
    let py_out = Command::new("python3").arg(&py_path).output().unwrap();
    assert!(
        py_out.status.success(),
        "python3 failed on safety_interlock:\n{}",
        String::from_utf8_lossy(&py_out.stderr)
    );

    // 6. Partial wildcard + terminal idempotency test (like KalshiSession RevokeAndClose)
    let session_spec = r#"
use std::net::Connection;

enum AuthState {
    Unauthenticated -> Authenticated on Login,
    Authenticated -> Expired on Expire -> Revoked on RevokeKey,
    Expired -> Authenticated on Login -> Revoked on RevokeKey,
    Revoked -> !,
}

system Session {
    auth: AuthState = Unauthenticated,
    ws: Connection = Disconnected,

    atomic Login {
        auth: Unauthenticated -> Authenticated on Login;
        ws: Disconnected -> Connecting on Connect;
    }

    atomic WsUp {
        ws: Connecting -> Connected on ConnectedOk;
    }

    atomic CloseWsOnly {
        ws: * -> Closed on Close;
    }

    atomic RevokeAndClose {
        auth: * -> Revoked on RevokeKey;
        ws: * -> Closed on Close;
    }
}

invariant Session {
    !(auth == Revoked && ws is Connected);
}
"#;
    let sess_path = tmp.join("session_wildcard.spec");
    fs::write(&sess_path, session_spec).unwrap();
    let sess_pkg = spec_lang::loader::load_from_file(&sess_path).unwrap();
    spec_lang::check::check_package(&sess_pkg).unwrap();
    let sess_report = spec_lang::verify::verify_package(&sess_pkg);
    assert!(!sess_report.has_failures(), "session verify failed: {:?}", sess_report);

    let mut sess_rs = compile_file_to_rust(&sess_path).unwrap();
    sess_rs.push_str(
        r#"
#[cfg(test)]
mod session_wildcard_tests {
    use super::*;

    #[test]
    fn partial_wildcard_and_terminal_idempotency() {
        let mut s = Session::new().unwrap();
        // Unauthenticated has no RevokeKey transition -> rejected without mutating `ws`
        assert!(matches!(
            s.revoke_and_close(),
            Err(TransitionError::InvalidTransition { from: "Unauthenticated", .. })
        ));
        assert_eq!(s.ws, Connection::Disconnected);

        // Login -> WsUp -> CloseWsOnly -> RevokeAndClose (ws is ALREADY terminal Closed!)
        s.login(Connection::Connecting { attempt: 1 }).unwrap();
        s.ws_up(Connection::Connected { session_id: "s1".into() }).unwrap();
        s.close_ws_only().unwrap();
        assert_eq!(s.ws, Connection::Closed);
        s.revoke_and_close().expect("idempotent terminal ws: * -> Closed");
        assert_eq!(s.auth, AuthState::Revoked);
        assert_eq!(s.ws, Connection::Closed);
    }
}
"#,
    );
    let sess_rs_path = tmp.join("session_wildcard.rs");
    let sess_bin_path = tmp.join("session_wildcard_bin");
    fs::write(&sess_rs_path, sess_rs).unwrap();
    let sc = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&sess_rs_path)
        .arg("-o")
        .arg(&sess_bin_path)
        .output()
        .unwrap();
    assert!(
        sc.status.success(),
        "rustc failed on session_wildcard:\n{}",
        String::from_utf8_lossy(&sc.stderr)
    );
    assert!(Command::new(&sess_bin_path).output().unwrap().status.success());

    // 7. `inspect_file_json` exposes `requires` and `"from": "*"`
    let json_text = inspect_file_json(&interlock_path).expect("inspect safety_interlock");
    let json_path = tmp.join("interlock_inspect.json");
    fs::write(&json_path, &json_text).unwrap();
    let py_inspect = Command::new("python3")
        .args([
            "-c",
            r#"
import json, sys
d = json.load(open(sys.argv[1]))
atomics = {a["name"]: a for a in d["systems"][0]["atomics"]}
assert atomics["OpenModal"]["requires"] == ["focus != ModalLocked"]
assert atomics["OpenModal"]["steps"][0]["from"] == "*"
assert atomics["OpenModal"]["steps"][1]["from"] == "*"
assert atomics["ArmInterlock"]["requires"] == ["focus == ShortcutsActive", "feed is Live"]
assert atomics["CloseModal"]["requires"] == []
"#,
        ])
        .arg(&json_path)
        .output()
        .unwrap();
    assert!(
        py_inspect.status.success(),
        "inspect JSON check failed:\nstderr: {}\njson:\n{}",
        String::from_utf8_lossy(&py_inspect.stderr),
        json_text
    );

    let _ = fs::remove_dir_all(&tmp);
}
