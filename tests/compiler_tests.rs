use std::fs;
use std::path::PathBuf;
use std::process::Command;

use spec_lang::codegen::{CodegenOptions, ReactiveTarget};
use spec_lang::{
    check_source, compile_file_to_python, compile_file_to_rust, compile_file_to_rust_with_options,
    compile_to_rust, compile_to_rust_with_options, inspect_file_json, inspect_source_json,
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
    assert!(
        specs.len() >= 11,
        "expected compiler.spec + at least 10 examples"
    );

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
    assert!(
        errs.iter()
            .any(|e| e.contains("Unreachable state 'Bad::Orphan'"))
    );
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
    assert!(
        errs.iter()
            .any(|e| e.contains("Terminal state 'Bad::Done'"))
    );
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
    assert!(
        errs.iter()
            .any(|e| e.contains("does not match any declared transition"))
    );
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

    let golden_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/readme_example.rs");
    if std::env::var("UPDATE_GOLDEN").ok().as_deref() == Some("1") {
        fs::create_dir_all(golden_path.parent().unwrap()).unwrap();
        fs::write(&golden_path, &generated).unwrap();
    } else {
        let expected = fs::read_to_string(&golden_path)
            .unwrap_or_else(|e| {
                panic!(
                    "missing golden file {} ({}); run UPDATE_GOLDEN=1 cargo test",
                    golden_path.display(),
                    e
                )
            })
            .replace("\r\n", "\n");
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
    assert!(
        errs.iter()
            .any(|e| e.contains("has no item named 'DoesNotExist'"))
    );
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

    let rust_code =
        compile_file_to_rust(&app_path).expect("local `use self::status::Status` failed");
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
    assert!(
        status.success(),
        "rustc failed on local-import generated app"
    );
}

#[test]
fn multi_file_trading_desk_compiles_and_passes_e2e_behavior_tests() {
    let desk_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/trading_desk/desk.spec");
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
    let entry_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples/ibkr_order_entry/order_entry.spec");
    let mut rust_code = compile_file_to_rust(&entry_path).unwrap_or_else(|errs| {
        panic!(
            "ibkr_order_entry/order_entry.spec failed:\n{}",
            errs.join("\n")
        )
    });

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
    let out = Command::new("python3")
        .arg(&coord_py_path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "python3 failed on coordinated_intersection.py:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. Full multi-file `examples/ibkr_order_entry/order_entry.spec` (`forall`, filtered `sum`, `is Variant`, `atomic`)
    let ibkr_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples/ibkr_order_entry/order_entry.spec");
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
    assert!(
        errs.iter()
            .any(|e| e.contains("Duplicate type 'PriceTicks'"))
    );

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

    let serde_rs = compile_to_rust_with_options(
        spec,
        CodegenOptions {
            serde: true,
            ..Default::default()
        },
    )
    .expect("serde rust compile");

    // Serialize-only on &'static str reflection/error/audit types
    assert!(serde_rs.contains(
        "#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]\npub enum TransitionError"
    ));
    assert!(serde_rs.contains(
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]\npub struct StateMeta"
    ));
    assert!(serde_rs.contains(
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]\npub struct TransitionMeta"
    ));
    assert!(serde_rs.contains(
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]\npub struct MachineMeta"
    ));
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
    let ibkr_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples/ibkr_order_entry/order_entry.spec");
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
    assert!(rs.contains(
        "async fn send_order(&self, ticker: String, qty: i64) -> Result<String, String>;"
    ));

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
    let errs =
        spec_lang::check::check(&spec_lang::parser::parse(&bad_target).unwrap()).unwrap_err();
    assert!(
        errs.iter()
            .any(|d| d.message.contains("targets unknown state 'Ghost'")),
        "unexpected diagnostics: {:?}",
        errs
    );

    // 2. Wildcard with event matching no legal transition
    let bad_event = format!(
        "{base}\nsystem S {{\n    arm: Arm = Disarmed,\n    atomic Reset {{ arm: * -> Disarmed on NoSuchEvent; }}\n}}\n"
    );
    let errs = spec_lang::check::check(&spec_lang::parser::parse(&bad_event).unwrap()).unwrap_err();
    assert!(
        errs.iter()
            .any(|d| d.message.contains("matches no legal transition")),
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
        errs.iter()
            .any(|d| d.message.contains("unknown field 'ghost'")),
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
        errs.iter()
            .any(|d| d.message.contains("non-enum type 'u64'")),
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
        errs.iter()
            .any(|d| d.message.contains("unknown state 'Focus::Bogus'")),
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
            .any(|d| d.message.contains("payload state 'Feed::Live'")
                && d.message.contains("feed is Live")),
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
    assert!(spec_lang::check::check(&spec_lang::parser::parse(&valid_compound).unwrap()).is_ok());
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
    let interlock_src = fs::read_to_string(&interlock_path)
        .unwrap()
        .replace("\r\n", "\n");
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
    assert!(
        !sess_report.has_failures(),
        "session verify failed: {:?}",
        sess_report
    );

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
    assert!(
        Command::new(&sess_bin_path)
            .output()
            .unwrap()
            .status
            .success()
    );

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

#[test]
fn type_unions_and_event_scoped_transition_invariants_e2e() {
    let tmp = std::env::temp_dir().join("spec_lang_type_union_and_on_event_e2e");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Checker rejects duplicate variants in a type union
    let dup_union = "type Role = Entry | Stop | Entry;\n";
    let errs = check_source(dup_union).unwrap_err();
    assert!(
        errs.iter().any(|e| e.contains("Duplicate variant 'Entry'")),
        "unexpected errs: {:?}",
        errs
    );

    // 2. Checker rejects `From -> To on UnknownEvent`
    let bad_event_inv = r#"
        enum Job {
            Running { attempt: u8 } -> Idle on Finish,
            Idle -> Running on Start,
        }
        invariant Job {
            Running -> Idle on GhostEvent { true; }
        }
    "#;
    let errs = check_source(bad_event_inv).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.contains("Running -> Idle on GhostEvent")),
        "unexpected errs: {:?}",
        errs
    );

    // 3. Full multi-module e2e exercising `type Name = A | B | C;`, system initializer,
    //    `when` guard, pure fn, `From -> To on Event` transition invariants, Rust + Python + inspect + --serde.
    let shared_spec = r#"
type OrderRole = Entry | ProtectiveStop | PartialExit;

fn is_user_cancelable_partial(role: OrderRole) -> bool =
    role == OrderRole::PartialExit;
"#;
    let main_spec = r#"
use self::shared::{OrderRole, is_user_cancelable_partial};

enum WorkingOrder {
    Partial { role: OrderRole, qty: u64, filled: u64 }
        -> Partial on PartialFill
        -> Cancelling on UserCancel when is_user_cancelable_partial(role)
        -> Cancelling on SystemCancel,

    Cancelling { role: OrderRole, filled: u64 }
        -> Cancelled on CancelAck,

    Cancelled -> !,
}

invariant WorkingOrder {
    Partial -> Partial on PartialFill {
        next.role == prev.role;
        next.qty == prev.qty;
        next.filled > prev.filled;
    }

    Partial -> Cancelling on UserCancel {
        next.role == OrderRole::PartialExit;
        next.filled == prev.filled;
    }

    Partial -> Cancelling on SystemCancel {
        next.role == prev.role;
    }
}

system Desk {
    default_role: OrderRole = Entry,
    order: WorkingOrder,
}
"#;
    let shared_path = tmp.join("shared.spec");
    let main_path = tmp.join("main.spec");
    fs::write(&shared_path, shared_spec).unwrap();
    fs::write(&main_path, main_spec).unwrap();

    // Rust e2e behavioral test
    let mut rs = compile_file_to_rust(&main_path).unwrap();
    rs.push_str(
        r#"
#[cfg(test)]
mod union_and_event_inv_tests {
    use super::*;

    #[test]
    fn enforces_closed_type_union_and_event_scoped_invariants() {
        let entry_partial = WorkingOrder::Partial {
            role: OrderRole::Entry,
            qty: 100,
            filled: 25,
        };
        // Guard blocks UserCancel on Entry (only PartialExit is user-cancelable)
        assert!(matches!(
            entry_partial.clone().transition(
                WorkingOrderEvent::UserCancel,
                WorkingOrder::Cancelling { role: OrderRole::Entry, filled: 25 },
            ),
            Err(TransitionError::GuardFailed(_))
        ));

        // SystemCancel IS allowed on Entry, and checks `next.role == prev.role`
        assert!(matches!(
            entry_partial.clone().transition(
                WorkingOrderEvent::SystemCancel,
                WorkingOrder::Cancelling { role: OrderRole::PartialExit, filled: 25 },
            ),
            Err(TransitionError::InvariantViolation("next.role == prev.role"))
        ));
        let sys_cancelling = entry_partial
            .transition(
                WorkingOrderEvent::SystemCancel,
                WorkingOrder::Cancelling { role: OrderRole::Entry, filled: 25 },
            )
            .expect("SystemCancel with same role succeeds");

        // Desk::new initializes default_role = OrderRole::Entry automatically
        let desk = Desk::new(sys_cancelling).expect("Desk::new ok");
        assert_eq!(desk.default_role, OrderRole::Entry);

        // UserCancel on PartialExit succeeds and enforces `next.filled == prev.filled`
        let exit_partial = WorkingOrder::Partial {
            role: OrderRole::PartialExit,
            qty: 50,
            filled: 10,
        };
        assert!(matches!(
            exit_partial.clone().transition(
                WorkingOrderEvent::UserCancel,
                WorkingOrder::Cancelling { role: OrderRole::PartialExit, filled: 12 },
            ),
            Err(TransitionError::InvariantViolation("next.filled == prev.filled"))
        ));
        let ok = exit_partial
            .transition(
                WorkingOrderEvent::UserCancel,
                WorkingOrder::Cancelling { role: OrderRole::PartialExit, filled: 10 },
            )
            .expect("UserCancel on PartialExit ok");
        assert!(matches!(ok, WorkingOrder::Cancelling { role: OrderRole::PartialExit, filled: 10 }));
    }
}
"#,
    );
    let rs_path = tmp.join("main.rs");
    let bin_path = tmp.join("main_bin");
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
        "rustc failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "rust tests failed:\n{}",
        String::from_utf8_lossy(&run.stdout)
    );

    // Python e2e behavioral test
    let mut py = compile_file_to_python(&main_path).unwrap();
    py.push_str(
        r#"
entry_p = WorkingOrderPartial(role=OrderRole.Entry, qty=100, filled=25)
try:
    transition_working_order(entry_p, WorkingOrderEvent.USER_CANCEL, WorkingOrderCancelling(role=OrderRole.Entry, filled=25))
    raise AssertionError("expected GuardFailed")
except TransitionError as e:
    assert "GuardFailed" in str(e)

c = transition_working_order(entry_p, WorkingOrderEvent.SYSTEM_CANCEL, WorkingOrderCancelling(role=OrderRole.Entry, filled=25))
desk = Desk.new(c)
assert desk.default_role == OrderRole.Entry

exit_p = WorkingOrderPartial(role=OrderRole.PartialExit, qty=50, filled=10)
ok = transition_working_order(exit_p, WorkingOrderEvent.USER_CANCEL, WorkingOrderCancelling(role=OrderRole.PartialExit, filled=10))
assert ok.role == OrderRole.PartialExit
"#,
    );
    let py_path = tmp.join("main.py");
    fs::write(&py_path, &py).unwrap();
    let py_run = Command::new("python3").arg(&py_path).output().unwrap();
    assert!(
        py_run.status.success(),
        "python e2e failed:\n{}",
        String::from_utf8_lossy(&py_run.stderr)
    );

    // Inspect JSON exposes `type_unions` and transition `event`
    let json_text = inspect_file_json(&main_path).expect("inspect main.spec");
    let mut py_child = Command::new("python3")
        .args([
            "-c",
            r#"
import json, sys
d = json.load(sys.stdin)
assert any(u["name"] == "OrderRole" and u["variants"] == ["Entry", "ProtectiveStop", "PartialExit"] for u in d["type_unions"])
clauses = d["invariants"][0]["clauses"]
events = {c["event"] for c in clauses if c["kind"] == "transition"}
assert events == {"PartialFill", "UserCancel", "SystemCancel"}
"#,
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(py_child.stdin.as_mut().unwrap(), json_text.as_bytes()).unwrap();
    let py_check = py_child.wait_with_output().unwrap();
    assert!(
        py_check.status.success(),
        "inspect JSON check failed:\n{}\njson:\n{}",
        String::from_utf8_lossy(&py_check.stderr),
        json_text
    );

    // Serde derive emitted on type union when --serde is set
    let serde_rs = compile_to_rust_with_options(
        shared_spec,
        CodegenOptions {
            serde: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(serde_rs.contains("serde::Serialize, serde::Deserialize"));
    assert!(serde_rs.contains("pub enum OrderRole"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn verify_reports_skipped_systems_unwired_fields_and_blocked_wildcards() {
    let spec = r#"
enum Socket {
    Disconnected -> Connected on Connect -> Closed on Close,
    Connected -> Closed on Close,
    Closed -> !,
}

enum Stream {
    Idle -> Live on Start,
    Live -> Idle on Stop -> Draining on Drain,
    Draining -> Idle on Shutdown,
}

enum UnusedNoise {
    A -> B on Flip,
    B -> A on Flip,
}

system PartialTrap {
    ws: Socket = Disconnected,
    stream: Stream = Idle,
    noise: UnusedNoise = A,

    atomic Connect {
        ws: Disconnected -> Connected on Connect;
        stream: Idle -> Live on Start;
    }

    // Bug: `stream: * -> Idle on Shutdown` has no edge from `Live`!
    atomic CloseAll {
        ws: * -> Closed on Close;
        stream: * -> Idle on Shutdown;
    }
}

invariant PartialTrap {
    !(ws == Disconnected && stream == Live);
}

system SkippedOnly {
    ws: Socket = Disconnected,
}
"#;
    let pkg = spec_lang::loader::load_from_source(spec, None).unwrap();
    spec_lang::check::check_package(&pkg).unwrap();
    let report = spec_lang::verify::verify_package(&pkg);
    assert!(!report.has_failures());
    assert!(
        report
            .skipped_systems
            .iter()
            .any(|s| s.system == "SkippedOnly"),
        "expected SkippedOnly in skipped_systems: {:?}",
        report.skipped_systems
    );
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("unwired enum field `noise: UnusedNoise`")),
        "expected unwired field warning: {:?}",
        report.warnings
    );
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("CloseAll") && w.contains("blocked from reachable state `Live`")),
        "expected blocked wildcard warning: {:?}",
        report.warnings
    );
}

#[test]
fn std_ui_and_perp_terminal_ux_runtime_invariants() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/perp_terminal_ux.spec");
    let pkg = spec_lang::loader::load_from_file(&path).unwrap();
    spec_lang::check::check_package(&pkg).unwrap();

    let report = spec_lang::verify::verify_package(&pkg);
    assert!(!report.has_failures());
    assert!(
        report.warnings.is_empty(),
        "unexpected verify warnings: {:?}",
        report.warnings
    );
    assert!(report.skipped_systems.is_empty());

    let mut rust_code = compile_file_to_rust(&path).unwrap();
    rust_code.push_str(
        r#"
#[cfg(test)]
mod std_ui_behavioral_tests {
    use super::*;

    fn mk_terminal() -> PerpTerminalUx {
        PerpTerminalUx::new(
            MarketCtx {
                venue: "kalshi".to_string(),
                ticker: "BTC-PERP".to_string(),
                interval_min: 60,
            },
            LayoutPrefs {
                theme: Theme::CandleGrid,
                blotter_tab: BlotterTab::Positions,
                watchlist_open: true,
                dom_open: true,
                drawer_width: 320,
            },
            StreamViewport::Following {
                window: 120,
                min_window: 20,
                max_window: 500,
            },
        )
        .unwrap()
    }

    #[test]
    fn enforces_ux_safety_interlocks_and_epochs() {
        let mut ux = mk_terminal();

        // Cannot arm 1-click ladder while ReadOnly or without Live orderbook
        assert!(ux.arm_quick_order().is_err());

        // Switch market boots chart + book at epoch 1
        ux.switch_market(
            EpochFetch::Loading { epoch: 1 },
            SyncedFeed::Syncing { epoch: 1 },
            StreamViewport::Following {
                window: 120,
                min_window: 20,
                max_window: 500,
            },
        )
        .unwrap();

        // Stale chart response (wrong epoch) is rejected
        assert!(ux
            .chart_loaded(EpochFetch::Ready {
                epoch: 99,
                data: CandleSeries { bar_count: 100, last_ts_ms: 1_000 },
            })
            .is_err());

        // Matching epoch resolves cleanly
        ux.chart_loaded(EpochFetch::Ready {
            epoch: 1,
            data: CandleSeries { bar_count: 100, last_ts_ms: 1_000 },
        })
        .unwrap();

        // Book snapshot arrives at epoch 1, seq 10
        ux.book_snapshot_ready(SyncedFeed::Live {
            epoch: 1,
            seq: 10,
            data: BookSnapshot { best_bid_micros: 100_000, best_ask_micros: 101_000 },
        })
        .unwrap();

        // Out-of-order book delta (seq <= 10) is rejected
        assert!(ux
            .book_delta_applied(SyncedFeed::Live {
                epoch: 1,
                seq: 10,
                data: BookSnapshot { best_bid_micros: 100_000, best_ask_micros: 101_000 },
            })
            .is_err());

        // Strictly increasing seq succeeds
        ux.book_delta_applied(SyncedFeed::Live {
            epoch: 1,
            seq: 11,
            data: BookSnapshot { best_bid_micros: 100_500, best_ask_micros: 101_000 },
        })
        .unwrap();

        // Unlock signer, arm 1-click ladder, grab pointer, pan chart back
        ux.unlock_vault().unwrap();
        ux.arm_quick_order().unwrap();
        ux.grab_pointer(PointerCapture::Capturing { target: DragTarget::OrderLineDrag })
            .unwrap();
        ux.pan_chart_back(StreamViewport::Pinned {
            offset: 25,
            window: 120,
            min_window: 20,
            max_window: 500,
        })
        .unwrap();

        // Opening a modal atomically releases pointer and disarms 1-click ladder
        ux.open_modal(InputFocus::Modal { kind: ModalKind::CommandPalette })
            .unwrap();
        assert_eq!(ux.pointer, PointerCapture::Idle);
        assert_eq!(ux.quick_arm, ArmedCommit::Disarmed);

        // Cannot grab pointer while modal is open
        assert!(ux
            .grab_pointer(PointerCapture::Capturing { target: DragTarget::ChartPan })
            .is_err());

        ux.close_modal().unwrap();

        // Full market switch with non-monotonic epoch fails cleanly
        assert!(ux
            .switch_market(
                EpochFetch::Loading { epoch: 1 },
                SyncedFeed::Syncing { epoch: 2 },
                StreamViewport::Following {
                    window: 120,
                    min_window: 20,
                    max_window: 500,
                },
            )
            .is_err());

        // Monotonic epoch 2 switch succeeds and snaps chart back to Following
        ux.switch_market(
            EpochFetch::Loading { epoch: 2 },
            SyncedFeed::Syncing { epoch: 2 },
            StreamViewport::Following {
                window: 120,
                min_window: 20,
                max_window: 500,
            },
        )
        .unwrap();
        assert!(matches!(ux.chart_view, StreamViewport::Following { .. }));
    }

    #[test]
    fn enforces_saved_draft_and_optimistic_blotter_invariants() {
        let base_prefs = RiskPrefs {
            default_leverage_centi: 200,
            max_order_notional_micros: 50_000_000_000,
            confirm_one_click: true,
        };
        let mut panel = AccountPanelUx::new(
            SavedDraft::Clean { saved: base_prefs.clone() },
            std::collections::BTreeMap::new(),
            1,
        )
        .unwrap();

        let edited = RiskPrefs {
            default_leverage_centi: 500,
            ..base_prefs.clone()
        };
        panel
            .edit_settings(SavedDraft::Dirty {
                saved: base_prefs.clone(),
                draft: edited.clone(),
            })
            .unwrap();

        // Cannot save settings while ReadOnly
        assert!(panel
            .save_settings(SavedDraft::Saving {
                saved: base_prefs.clone(),
                draft: edited.clone(),
            })
            .is_err());

        panel.unlock_account().unwrap();
        panel
            .save_settings(SavedDraft::Saving {
                saved: base_prefs.clone(),
                draft: edited.clone(),
            })
            .unwrap();

        // Cannot lock account while save is in flight
        assert!(panel.lock_account().is_err());

        panel
            .settings_saved(SavedDraft::Clean { saved: edited })
            .unwrap();
        panel.lock_account().unwrap();

        // Optimistic blotter rollback preserves `prev`
        let order = BlotterOrder {
            order_id: "ord-1".to_string(),
            ticker: "BTC-PERP".to_string(),
            price_micros: 100_000,
            remaining_centi: 500,
        };
        let pending = Optimistic::Synced { value: order.clone() }
            .transition(
                OptimisticEvent::ApplyOptimistic,
                Optimistic::Pending {
                    prev: order.clone(),
                    optimistic: BlotterOrder { remaining_centi: 0, ..order.clone() },
                    req_id: 1,
                },
            )
            .unwrap();
        let rolled = pending
            .transition(
                OptimisticEvent::Reject,
                Optimistic::RolledBack {
                    prev: order.clone(),
                    reason: "exchange rejected cancel".to_string(),
                },
            )
            .unwrap();
        assert!(matches!(rolled, Optimistic::RolledBack { .. }));
    }
}
"#,
    );

    let tmp = std::env::temp_dir().join("spec_lang_std_ui_e2e");
    fs::create_dir_all(&tmp).unwrap();
    let rs_path = tmp.join("perp_terminal_ux.rs");
    let bin_path = tmp.join("perp_terminal_ux_bin");
    fs::write(&rs_path, &rust_code).unwrap();

    let rustc = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        rustc.status.success(),
        "rustc failed on perp_terminal_ux:\n{}",
        String::from_utf8_lossy(&rustc.stderr)
    );

    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "perp_terminal_ux tests failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn multi_file_perp_trader_verifies_and_passes_rust_and_python_e2e() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/perp_trader");
    for file in [
        "types.spec",
        "venues.spec",
        "execution.spec",
        "account.spec",
        "paper_sim.spec",
        "session.spec",
        "chart_stage.spec",
        "blotter.spec",
        "terminal.spec",
    ] {
        let p = dir.join(file);
        let pkg = spec_lang::loader::load_from_file(&p).unwrap();
        spec_lang::check::check_package(&pkg).unwrap();
        let report = spec_lang::verify::verify_package(&pkg);
        assert!(
            !report.has_failures(),
            "verify failed for {}:\n{:?}",
            file,
            report
        );
        assert!(
            report.warnings.is_empty(),
            "unexpected verify warnings for {}: {:?}",
            file,
            report.warnings
        );
        assert!(
            report.skipped_systems.is_empty(),
            "unexpected skipped systems for {}: {:?}",
            file,
            report.skipped_systems
        );
    }

    // Verify top-level terminal.spec compiles to Rust and enforces active_tab_id + vault + kill_switch + tradability + peg invariants
    let term_path = dir.join("terminal.spec");
    let mut rust_code = compile_file_to_rust(&term_path).unwrap();
    rust_code.push_str(
        r#"
#[cfg(test)]
mod perp_trader_e2e {
    use super::*;
    use super::mod_types::{
        BlotterTab, BookTab, PriceUnit, SizeMode, Theme, WatchlistFilter, WatchlistSortKey,
    };

    fn mk_layout(drawer_width: u16) -> LayoutPrefs {
        LayoutPrefs {
            theme: Theme::CandleGrid,
            venue_filter: "all".to_string(),
            pinned_timeframes_csv: "1,5,15,60,240,1440".to_string(),
            favorite_tickers_csv: "BTC-PERP".to_string(),
            price_offset_ticks_csv: "-5,-1,1,5".to_string(),
            price_unit: PriceUnit::PerContract,
            size_mode: SizeMode::RiskPercent,
            book_tab: BookTab::Depth,
            blotter_tab: BlotterTab::Positions,
            watchlist_filter: WatchlistFilter::All,
            watchlist_sort: WatchlistSortKey::Volume,
            watchlist_sort_desc: true,
            watchlist_open: true,
            dom_open: true,
            drawer_open: true,
            blotter_open: true,
            drawer_width,
        }
    }

    #[test]
    fn enforces_tab_integrity_drawer_bounds_kill_switch_and_tradability() {
        let mut tabs = std::collections::BTreeMap::new();
        tabs.insert(
            1,
            MarketTab {
                tab_id: 1,
                venue: "kalshi".to_string(),
                ticker: "BTC-PERP".to_string(),
                interval_min: 60,
            },
        );

        // Missing active tab id is rejected
        assert!(PerpTerminal::new(99, tabs.clone(), mk_layout(320)).is_err());

        // Out-of-bounds drawer width is rejected (< 286)
        assert!(PerpTerminal::new(1, tabs.clone(), mk_layout(200)).is_err());

        // Valid terminal boots and enforces modal/vault/book/tradability/kill_switch interlocks
        let mut term = PerpTerminal::new(1, tabs, mk_layout(320)).unwrap();
        term.switch_active_tab(
            EpochFetch::Loading { epoch: 1 },
            SyncedFeed::Syncing { epoch: 1 },
        )
        .unwrap();
        term.book_snapshot_ready(SyncedFeed::Live {
            epoch: 1,
            seq: 1,
            data: BookTop {
                best_bid_micros: 100_000,
                best_ask_micros: 101_000,
                has_bid: true,
                has_ask: true,
                spread_bps: 99,
            },
        })
        .unwrap();

        // Cannot arm ladder while vault is Locked or market tradability is Blocked
        assert!(term.arm_one_click_ladder().is_err());

        // Unlock vault + open tradability -> arm ladder -> close tradability disarms ladder
        term.load_vault_key(VaultSession::KeyLoaded { key_id: "k1".to_string() }).unwrap();
        term.submit_vault_verify(VaultSession::Verifying { key_id: "k1".to_string() }).unwrap();
        term.vault_unlocked(VaultSession::Unlocked {
            key_id: "k1".to_string(),
            margin_enabled: true,
        })
        .unwrap();
        assert!(term.arm_one_click_ladder().is_err()); // still blocked by tradability
        term.open_market_tradability().unwrap();
        term.arm_one_click_ladder().unwrap();
        term.close_market_tradability().unwrap();
        assert_eq!(term.quick_arm, ArmedCommit::Disarmed);

        // Re-open tradability -> arm -> stage -> CancelLadderOrder disarms cleanly
        term.open_market_tradability().unwrap();
        term.arm_one_click_ladder().unwrap();
        term.stage_ladder_order(ArmedCommit::Confirming {
            target: QuickOrder {
                ticker: "BTC-PERP".to_string(),
                subaccount: 0,
                side: mod_types::OrderSide::Long,
                price_micros: 100_000,
                qty_centi: 100,
            },
        })
        .unwrap();
        term.cancel_ladder_order().unwrap();
        assert_eq!(term.quick_arm, ArmedCommit::Disarmed);

        // Wipe vault atomically locks signer and disarms ladder
        term.arm_one_click_ladder().unwrap();
        term.wipe_vault_key().unwrap();
        assert_eq!(term.vault, VaultSession::Locked);
        assert_eq!(term.quick_arm, ArmedCommit::Disarmed);
    }
}
"#,
    );

    let tmp = std::env::temp_dir().join("spec_lang_perp_trader_e2e");
    fs::create_dir_all(&tmp).unwrap();
    let rs_path = tmp.join("perp_trader.rs");
    let bin_path = tmp.join("perp_trader_bin");
    fs::write(&rs_path, &rust_code).unwrap();

    let rustc = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        rustc.status.success(),
        "rustc failed on perp_trader/terminal.spec:\n{}",
        String::from_utf8_lossy(&rustc.stderr)
    );
    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "perp_trader e2e failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );

    // Verify Python codegen executes Kalshi Pro fixed-point & `if/else` pure helpers cleanly
    let py_code = compile_file_to_python(&dir.join("types.spec")).unwrap();
    let py_path = tmp.join("perp_types.py");
    fs::write(&py_path, &py_code).unwrap();
    let py_check = Command::new("python3")
        .args([
            "-c",
            "import importlib.util, sys; spec = importlib.util.spec_from_file_location('pt', sys.argv[1]); m = importlib.util.module_from_spec(spec); sys.modules['pt'] = m; spec.loader.exec_module(m); assert int(m.contract_price_from_underlying(346065000, 1000000, 20000)) == 6921300; assert m.is_valid_timeframe(15) and m.is_valid_timeframe(240) and not m.is_valid_timeframe(7); assert m.trailing_trigger_valid(0, 150) and not m.trailing_trigger_valid(100, 150); assert m.exit_trigger_anchor_valid(False, m.ExitTriggerKind.Bracket, True, True, 0) and not m.exit_trigger_anchor_valid(True, m.ExitTriggerKind.Bracket, True, True, 0); assert m.est_liq_long_micros(10000000, 100, 5000000, 10000) == 10000000; assert m.qty_from_margin_collateral(1000000000, 500, 10000000, 12) > 0",
        ])
        .arg(&py_path)
        .output()
        .unwrap();
    assert!(
        py_check.status.success(),
        "Python pure fn Kalshi math test failed:\n{}",
        String::from_utf8_lossy(&py_check.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn reactive_leptos_store_compiles_batches_and_tracks_affordances() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/perp_trader");
    let term_path = dir.join("terminal.spec");

    // Checker rejects duplicate step fields in an atomic
    let dup_step_err = check_source(
        r#"
enum Gate {
    Closed -> Open on Open,
    Open -> Closed on Close,
}
system Door {
    gate: Gate = Closed,
    atomic Bad {
        gate: Closed -> Open on Open;
        gate: Open -> Closed on Close;
    }
}
"#,
    )
    .unwrap_err();
    assert!(
        dup_step_err
            .iter()
            .any(|e| e.contains("steps field 'gate' more than once")),
        "unexpected checker errors: {:?}",
        dup_step_err
    );

    // Combined `--serde --reactive leptos --reactive-cfg leptos` emits unified frontend stores,
    // feature gates, ReadSignal/WriteSignal pairs, and Rc/Arc hole blanket impls.
    let cfg_code = compile_file_to_rust_with_options(
        &term_path,
        CodegenOptions {
            serde: true,
            reactive: ReactiveTarget::Leptos,
            reactive_cfg: Some("leptos".to_string()),
        },
    )
    .expect("terminal.spec with serde + reactive leptos + cfg failed");
    assert!(cfg_code.contains("serde::Serialize, serde::Deserialize"));
    assert!(cfg_code.contains("#[cfg(feature = \"leptos\")]"));
    assert!(cfg_code.contains("pub struct PerpTerminalStore"));
    assert!(cfg_code.contains("pub struct SessionCoordinatorStore"));
    assert!(cfg_code.contains("pub struct ChartStageStore"));
    assert!(cfg_code.contains("pub struct MarketDiscoveryStageStore"));
    assert!(cfg_code.contains("pub struct PortfolioBlotterStore"));
    assert!(cfg_code.contains("pub struct BlotterAnalyticsAndAlertsStore"));
    assert!(cfg_code.contains("impl<T: AsyncHoles + ?Sized> AsyncHoles for std::rc::Rc<T>"));
    assert!(cfg_code.contains("impl<T: PureHoles + ?Sized> PureHoles for std::sync::Arc<T>"));
    assert!(!cfg_code.contains("leptos::prelude::batch"));

    // Compile `terminal.spec` with `--reactive leptos --reactive-cfg leptos` WITHOUT `--cfg feature="leptos"`
    // and WITHOUT `--extern leptos` to prove backend crates stay 100% Leptos-free.
    let mut rust_code = compile_file_to_rust_with_options(
        &term_path,
        CodegenOptions {
            serde: false,
            reactive: ReactiveTarget::Leptos,
            reactive_cfg: Some("leptos".to_string()),
        },
    )
    .expect("terminal.spec with reactive leptos + cfg failed");

    let tmp = std::env::temp_dir().join("spec_lang_reactive_leptos_e2e");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let no_leptos_rs = tmp.join("terminal_no_leptos.rs");
    let no_leptos_rlib = tmp.join("libterminal_no_leptos.rlib");
    fs::write(&no_leptos_rs, &rust_code).unwrap();
    let no_leptos_compile = Command::new("rustc")
        .args(["--edition=2024", "--crate-type=lib", "-D", "warnings"])
        .arg(&no_leptos_rs)
        .arg("-o")
        .arg(&no_leptos_rlib)
        .output()
        .unwrap();
    assert!(
        no_leptos_compile.status.success(),
        "rustc failed on --reactive-cfg leptos WITHOUT feature enabled:\n{}",
        String::from_utf8_lossy(&no_leptos_compile.stderr)
    );

    // Zero-dependency Leptos 0.7.8 prelude shim (exact `signal`, `ReadSignal`, `WriteSignal`,
    // `Read`, `ReadUntracked`, `Get`, `GetUntracked`, `Set`, `Memo`, `Dispose`, context,
    // Send + Sync bounds, NO nonexistent `batch()`).
    let shim_src = r#"
use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    static SLOTS: RefCell<Vec<RefCell<Box<dyn Any>>>> = RefCell::new(Vec::new());
    static CONTEXTS: RefCell<HashMap<TypeId, Box<dyn Any>>> = RefCell::new(HashMap::new());
    static TRACKED_READS: RefCell<Vec<usize>> = RefCell::new(Vec::new());
    static UNTRACKED_READS: RefCell<Vec<usize>> = RefCell::new(Vec::new());
    static GET_CLONES: RefCell<Vec<usize>> = RefCell::new(Vec::new());
    static WRITES: RefCell<Vec<usize>> = RefCell::new(Vec::new());
    static DISPOSED: RefCell<Vec<usize>> = RefCell::new(Vec::new());
}

pub mod testing {
    use super::{DISPOSED, GET_CLONES, TRACKED_READS, UNTRACKED_READS, WRITES};

    pub fn reset_telemetry() {
        TRACKED_READS.with(|r| r.borrow_mut().clear());
        UNTRACKED_READS.with(|r| r.borrow_mut().clear());
        GET_CLONES.with(|c| c.borrow_mut().clear());
        WRITES.with(|w| w.borrow_mut().clear());
        DISPOSED.with(|d| d.borrow_mut().clear());
    }

    pub fn tracked_reads() -> Vec<usize> {
        TRACKED_READS.with(|r| r.borrow().clone())
    }

    pub fn untracked_reads() -> Vec<usize> {
        UNTRACKED_READS.with(|r| r.borrow().clone())
    }

    pub fn get_clones() -> Vec<usize> {
        GET_CLONES.with(|c| c.borrow().clone())
    }

    pub fn writes() -> Vec<usize> {
        WRITES.with(|w| w.borrow().clone())
    }

    pub fn disposed() -> Vec<usize> {
        DISPOSED.with(|d| d.borrow().clone())
    }
}

pub mod prelude {
    use super::{
        CONTEXTS, DISPOSED, GET_CLONES, SLOTS, TRACKED_READS, UNTRACKED_READS, WRITES,
    };
    use std::any::TypeId;
    use std::cell::{Ref, RefCell};
    use std::marker::PhantomData;
    use std::ops::Deref;

    #[derive(Debug)]
    pub struct ReadSignal<T> {
        id: usize,
        _marker: PhantomData<fn() -> T>,
    }

    impl<T> Clone for ReadSignal<T> {
        fn clone(&self) -> Self {
            *self
        }
    }
    impl<T> Copy for ReadSignal<T> {}
    impl<T> PartialEq for ReadSignal<T> {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }
    impl<T> Eq for ReadSignal<T> {}

    impl<T> ReadSignal<T> {
        pub fn id(self) -> usize {
            self.id
        }
    }

    #[derive(Debug)]
    pub struct WriteSignal<T> {
        id: usize,
        _marker: PhantomData<fn(T)>,
    }

    impl<T> Clone for WriteSignal<T> {
        fn clone(&self) -> Self {
            *self
        }
    }
    impl<T> Copy for WriteSignal<T> {}
    impl<T> PartialEq for WriteSignal<T> {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }
    impl<T> Eq for WriteSignal<T> {}

    pub fn signal<T: Send + Sync + 'static>(value: T) -> (ReadSignal<T>, WriteSignal<T>) {
        let id = SLOTS.with(|slots| {
            let mut slots = slots.borrow_mut();
            let id = slots.len();
            slots.push(RefCell::new(Box::new(value)));
            id
        });
        (
            ReadSignal {
                id,
                _marker: PhantomData,
            },
            WriteSignal {
                id,
                _marker: PhantomData,
            },
        )
    }

    pub struct ReadGuard<T: 'static> {
        val: T,
    }

    impl<T: 'static> Deref for ReadGuard<T> {
        type Target = T;
        fn deref(&self) -> &T {
            &self.val
        }
    }

    #[derive(Debug)]
    pub struct Memo<T> {
        val: T,
    }

    impl<T: Copy> Copy for Memo<T> {}
    impl<T: Clone> Clone for Memo<T> {
        fn clone(&self) -> Self {
            Self {
                val: self.val.clone(),
            }
        }
    }

    impl<T: Clone + Send + Sync + 'static> Memo<T> {
        pub fn new(f: impl Fn(Option<&T>) -> T + Send + Sync + 'static) -> Self {
            Self { val: f(None) }
        }

        pub fn get(&self) -> T {
            self.val.clone()
        }
    }

    pub trait Read {
        type Value: 'static;
        fn read(&self) -> ReadGuard<Self::Value>;
    }

    pub trait ReadUntracked {
        type Value: 'static;
        fn read_untracked(&self) -> ReadGuard<Self::Value>;
    }

    pub trait Get {
        type Value;
        fn get(&self) -> Self::Value;
    }

    pub trait GetUntracked {
        type Value;
        fn get_untracked(&self) -> Self::Value;
    }

    pub trait Set {
        type Value;
        fn set(&self, value: Self::Value);
    }

    pub trait Dispose {
        fn dispose(self);
    }

    fn read_slot_clone<T: Clone + 'static>(id: usize) -> T {
        SLOTS.with(|slots| {
            let slots_ref = slots.borrow();
            let cell_ref: Ref<'_, Box<dyn std::any::Any>> = slots_ref[id].borrow();
            cell_ref
                .downcast_ref::<T>()
                .expect("signal type mismatch")
                .clone()
        })
    }

    impl<T: Clone + Send + Sync + 'static> Read for ReadSignal<T> {
        type Value = T;
        fn read(&self) -> ReadGuard<T> {
            TRACKED_READS.with(|r| r.borrow_mut().push(self.id));
            ReadGuard {
                val: read_slot_clone::<T>(self.id),
            }
        }
    }

    impl<T: Clone + Send + Sync + 'static> ReadUntracked for ReadSignal<T> {
        type Value = T;
        fn read_untracked(&self) -> ReadGuard<T> {
            UNTRACKED_READS.with(|r| r.borrow_mut().push(self.id));
            ReadGuard {
                val: read_slot_clone::<T>(self.id),
            }
        }
    }

    impl<T: Clone + Send + Sync + 'static> Get for ReadSignal<T> {
        type Value = T;
        fn get(&self) -> T {
            TRACKED_READS.with(|r| r.borrow_mut().push(self.id));
            GET_CLONES.with(|c| c.borrow_mut().push(self.id));
            read_slot_clone::<T>(self.id)
        }
    }

    impl<T: Clone + Send + Sync + 'static> GetUntracked for ReadSignal<T> {
        type Value = T;
        fn get_untracked(&self) -> T {
            UNTRACKED_READS.with(|r| r.borrow_mut().push(self.id));
            GET_CLONES.with(|c| c.borrow_mut().push(self.id));
            read_slot_clone::<T>(self.id)
        }
    }

    impl<T: Send + Sync + 'static> Set for WriteSignal<T> {
        type Value = T;
        fn set(&self, value: T) {
            WRITES.with(|w| w.borrow_mut().push(self.id));
            SLOTS.with(|slots| {
                *slots.borrow()[self.id].borrow_mut() = Box::new(value);
            });
        }
    }

    impl<T: Send + Sync + 'static> Dispose for ReadSignal<T> {
        fn dispose(self) {
            DISPOSED.with(|d| d.borrow_mut().push(self.id));
        }
    }

    pub fn provide_context<T: Send + Sync + 'static>(val: T) {
        CONTEXTS.with(|c| {
            c.borrow_mut().insert(TypeId::of::<T>(), Box::new(val));
        });
    }

    pub fn use_context<T: Clone + Send + Sync + 'static>() -> Option<T> {
        CONTEXTS.with(|c| {
            c.borrow()
                .get(&TypeId::of::<T>())
                .and_then(|b| b.downcast_ref::<T>())
                .cloned()
        })
    }

    pub fn expect_context<T: Clone + Send + Sync + 'static>() -> T {
        use_context::<T>().expect("missing context")
    }
}
"#;

    let shim_rs = tmp.join("leptos_shim.rs");
    let shim_rlib = tmp.join("libleptos.rlib");
    fs::write(&shim_rs, shim_src).unwrap();
    let shim_compile = Command::new("rustc")
        .args(["--edition=2024", "--crate-type=lib", "-D", "warnings"])
        .arg(&shim_rs)
        .arg("-o")
        .arg(&shim_rlib)
        .output()
        .unwrap();
    assert!(
        shim_compile.status.success(),
        "failed to compile leptos 0.7 test shim:\n{}",
        String::from_utf8_lossy(&shim_compile.stderr)
    );

    rust_code.push_str(
        r#"
#[cfg(all(test, feature = "leptos"))]
mod reactive_leptos_tests {
    use super::*;
    use super::mod_types::{
        BlotterTab, BookTab, PriceUnit, SizeMode, Theme, WatchlistFilter, WatchlistSortKey,
    };
    use leptos::prelude::{ReadUntracked as _, signal};
    use std::collections::BTreeMap;

    fn assert_copy_eq<T: Copy + PartialEq + Eq + Send + Sync>(_: T) {}

    fn mk_layout(drawer_width: u16) -> LayoutPrefs {
        LayoutPrefs {
            theme: Theme::CandleGrid,
            venue_filter: "all".to_string(),
            pinned_timeframes_csv: "1,5,15,60,240,1440".to_string(),
            favorite_tickers_csv: "BTC-PERP".to_string(),
            price_offset_ticks_csv: "-5,-1,1,5".to_string(),
            price_unit: PriceUnit::PerContract,
            size_mode: SizeMode::RiskPercent,
            book_tab: BookTab::Depth,
            blotter_tab: BlotterTab::Positions,
            watchlist_filter: WatchlistFilter::All,
            watchlist_sort: WatchlistSortKey::Volume,
            watchlist_sort_desc: true,
            watchlist_open: true,
            dom_open: true,
            drawer_open: true,
            blotter_open: true,
            drawer_width,
        }
    }

    fn mk_tabs() -> BTreeMap<u64, MarketTab> {
        let mut tabs = BTreeMap::new();
        tabs.insert(
            1,
            MarketTab {
                tab_id: 1,
                venue: "kalshi".to_string(),
                ticker: "BTC-PERP".to_string(),
                interval_min: 60,
            },
        );
        tabs
    }

    #[test]
    fn leptos_07_store_encapsulation_zero_clone_short_circuit_and_audit() {
        // 1. Initial invariant enforcement + Copy + PartialEq + Eq + Send + Sync
        assert!(PerpTerminalStore::new(1, mk_tabs(), mk_layout(200)).is_err());

        let store = PerpTerminalStore::new(1, mk_tabs(), mk_layout(320)).unwrap();
        assert_copy_eq(store);

        // Context helpers
        store.provide_context();
        assert_eq!(PerpTerminalStore::use_context(), Some(store));
        assert_eq!(PerpTerminalStore::expect_context(), store);

        // 2. Boot feeds (including EpochFetch::LiveTick!)
        store
            .switch_active_tab(
                EpochFetch::Loading { epoch: 1 },
                SyncedFeed::Syncing { epoch: 1 },
            )
            .unwrap();
        store
            .chart_history_ready(EpochFetch::Ready {
                epoch: 1,
                data: CandleSeries {
                    interval_min: 60,
                    bar_count: 100,
                    last_ts_ms: 1_000,
                },
            })
            .unwrap();
        store
            .chart_live_tick(EpochFetch::Ready {
                epoch: 1,
                data: CandleSeries {
                    interval_min: 60,
                    bar_count: 101,
                    last_ts_ms: 2_000,
                },
            })
            .unwrap();
        store
            .book_snapshot_ready(SyncedFeed::Live {
                epoch: 1,
                seq: 1,
                data: BookTop {
                    best_bid_micros: 100_000,
                    best_ask_micros: 101_000,
                    has_bid: true,
                    has_ask: true,
                    spread_bps: 99,
                },
            })
            .unwrap();

        // 3. TRUE short-circuiting & zero `.get()` cloning in `can_commit_ladder_order`:
        //    While `quick_arm == Disarmed`, `book_feed` (60Hz!) is NEVER even read!
        leptos::testing::reset_telemetry();
        assert!(!store.can_commit_ladder_order());
        assert_eq!(leptos::testing::tracked_reads(), vec![store.quick_arm.id()]);
        assert!(leptos::testing::get_clones().is_empty());

        // `can_*_untracked` performs ZERO tracked reads (no debug console spam in keydown/WS)
        leptos::testing::reset_telemetry();
        assert!(!store.can_arm_one_click_ladder_untracked());
        assert!(leptos::testing::tracked_reads().is_empty());
        assert!(leptos::testing::get_clones().is_empty());

        // `can_*_blockers` reports exact static failing preconditions
        let blockers = store.can_arm_one_click_ladder_blockers();
        assert!(blockers.contains(&"vault is Unlocked"));
        assert!(blockers.contains(&"tradability == Permitted"));

        // `can_*_memo` returns Memo<bool>
        assert!(!store.can_arm_one_click_ladder_memo().get());

        // 4. Failed atomic leaves ALL signals untouched (0 writes, 0 `.get()` clones)
        leptos::testing::reset_telemetry();
        assert!(store.arm_one_click_ladder().is_err());
        assert!(leptos::testing::writes().is_empty());
        assert!(leptos::testing::get_clones().is_empty());

        // 5. Unlock vault + open tradability -> `can_arm_one_click_ladder` flips true
        store
            .load_vault_key(VaultSession::KeyLoaded {
                key_id: "k1".to_string(),
            })
            .unwrap();
        store
            .submit_vault_verify(VaultSession::Verifying {
                key_id: "k1".to_string(),
            })
            .unwrap();
        store
            .vault_unlocked(VaultSession::Unlocked {
                key_id: "k1".to_string(),
                margin_enabled: true,
            })
            .unwrap();
        store.open_market_tradability().unwrap();
        assert!(store.can_arm_one_click_ladder());
        assert!(store.can_arm_one_click_ladder_blockers().is_empty());

        // 6. Zero-clone audited atomic: `open_modal_audited` when pointer==Idle & quick_arm==Disarmed
        //    writes ONLY `focus`, does NOT touch `tabs`/`layout`/`chart_feed`, and returns TransitionRecord!
        leptos::testing::reset_telemetry();
        let records = store
            .open_modal_audited(InputFocus::Modal {
                kind: ModalKind::VaultUnlock,
            })
            .unwrap();
        assert_eq!(leptos::testing::writes(), vec![store.focus.id()]);
        assert!(leptos::testing::get_clones().is_empty());
        assert!(!leptos::testing::untracked_reads().contains(&store.tabs.id()));
        assert!(!leptos::testing::untracked_reads().contains(&store.layout.id()));
        assert!(!leptos::testing::untracked_reads().contains(&store.chart_feed.id()));
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].machine, "InputFocus");
        assert_eq!(records[0].from, "Canvas");
        assert_eq!(records[0].event, "OpenModal");
        assert_eq!(records[0].to, "Modal");
        assert_eq!(records[0].spec_hash, SPEC_HASH);
        store.close_modal().unwrap();

        // 7. Targeted plain-field mutator (`update_layout`) & safe `update_checked` (`&mut PerpTerminalData`):
        leptos::testing::reset_telemetry();
        assert!(store.update_layout(|l| l.drawer_width = 100).is_err());
        assert!(leptos::testing::writes().is_empty());
        assert!(!leptos::testing::untracked_reads().contains(&store.tabs.id()));

        leptos::testing::reset_telemetry();
        store.update_layout(|l| l.drawer_width = 380).unwrap();
        assert_eq!(leptos::testing::writes(), vec![store.layout.id()]);
        assert!(!leptos::testing::untracked_reads().contains(&store.tabs.id()));
        assert_eq!(store.layout.read_untracked().drawer_width, 380);

        leptos::testing::reset_telemetry();
        store.update_checked(|d| d.layout.drawer_width = 400).unwrap();
        assert_eq!(leptos::testing::writes(), vec![store.layout.id()]);
        assert_eq!(store.layout.read_untracked().drawer_width, 400);

        // 8. `invariants_ok()` is zero-clone and NEVER subscribes to `chart_feed` (zero invariants touch it)
        leptos::testing::reset_telemetry();
        assert!(store.invariants_ok());
        assert!(leptos::testing::get_clones().is_empty());
        assert!(!leptos::testing::tracked_reads().contains(&store.chart_feed.id()));

        // 9. `fsm_states_untracked()` exposes all FSM states with 0 tracked reads
        leptos::testing::reset_telemetry();
        let states = store.fsm_states_untracked();
        assert!(leptos::testing::tracked_reads().is_empty());
        assert!(states.contains(&("focus", "Canvas")));
        assert!(states.contains(&("vault", "Unlocked")));

        // 10. `can_*` enforces enum-level `when` guards (e.g. MarketDiscoveryStageStore undo_depth > 1 vs == 1)
        let discovery = MarketDiscoveryStageStore::new(
            mod_chart_stage::WatchlistSubBudget::Idle { max_subs: 4 },
            WatchlistFilter::All,
            WatchlistSortKey::Volume,
            true,
            250,
            mod_chart_stage::DrawingHistory::Clean { max_depth: 50 },
            BTreeMap::new(),
            BTreeMap::new(),
            BTreeMap::new(),
            3,
            80,
            300,
        )
        .unwrap();
        discovery
            .push_drawing_edit(mod_chart_stage::DrawingHistory::CanUndo {
                undo_depth: 1,
                max_depth: 50,
            })
            .unwrap();
        assert!(!discovery.can_undo_drawing_to_undo_redo()); // `undo_depth > 1` guard is FALSE!
        assert!(discovery.can_undo_drawing_to_redo_only()); // `undo_depth == 1` guard is TRUE!
        discovery
            .push_drawing_edit(mod_chart_stage::DrawingHistory::CanUndo {
                undo_depth: 2,
                max_depth: 50,
            })
            .unwrap();
        assert!(discovery.can_undo_drawing_to_undo_redo()); // `undo_depth > 1` guard is now TRUE!
        assert!(!discovery.can_undo_drawing_to_redo_only()); // `undo_depth == 1` guard is now FALSE!

        // 11. `from_signals` shares a canonical signal across stores (eliminating split-brain)
        let shared_vault = signal(VaultSession::Locked);
        let shared_store = PerpTerminalStore::from_signals(
            signal(1),
            signal(mk_tabs()),
            signal(mk_layout(320)),
            signal(InputFocus::Canvas),
            signal(PointerCapture::Idle),
            shared_vault,
            signal(KillSwitch::Armed),
            signal(OrderEntryPermission::Blocked),
            signal(EpochFetch::Empty),
            signal(SyncedFeed::Empty),
            signal(DraftSubmit::Empty),
            signal(PricePegState::Manual),
            signal(ArmedCommit::Disarmed),
        )
        .unwrap();
        shared_store
            .load_vault_key(VaultSession::KeyLoaded {
                key_id: "shared-k".to_string(),
            })
            .unwrap();
        assert_eq!(shared_vault.0.read_untracked().state_name(), "KeyLoaded");

        // 12. `dispose()` disposes all store signals cleanly
        leptos::testing::reset_telemetry();
        store.dispose();
        assert_eq!(leptos::testing::disposed().len(), 13);
    }
}
"#,
    );

    let rs_path = tmp.join("terminal_leptos.rs");
    let bin_path = tmp.join("terminal_leptos_test");
    fs::write(&rs_path, &rust_code).unwrap();

    let rustc = Command::new("rustc")
        .args([
            "--edition=2024",
            "--test",
            "-D",
            "warnings",
            "--cfg",
            "feature=\"leptos\"",
            "--extern",
        ])
        .arg(format!("leptos={}", shim_rlib.display()))
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        rustc.status.success(),
        "rustc failed on --reactive leptos terminal.spec:\n{}",
        String::from_utf8_lossy(&rustc.stderr)
    );

    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "reactive leptos behavioral test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn multi_file_mcp_server_verifies_and_passes_rust_and_python_e2e() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/mcp_server");
    for file in [
        "types.spec",
        "session.spec",
        "requests.spec",
        "catalog.spec",
        "server.spec",
    ] {
        let p = dir.join(file);
        let pkg = spec_lang::loader::load_from_file(&p).unwrap();
        spec_lang::check::check_package(&pkg).unwrap();
        let report = spec_lang::verify::verify_package(&pkg);
        assert!(
            !report.has_failures(),
            "verify failed for {}:\n{:?}",
            file,
            report
        );
        assert!(
            report.warnings.is_empty(),
            "unexpected verify warnings for {}: {:?}",
            file,
            report.warnings
        );
    }

    let server_path = dir.join("server.spec");
    let mut rust_code = compile_file_to_rust(&server_path).unwrap();
    rust_code.push_str(
        r#"
#[cfg(test)]
mod mcp_server_e2e {
    use super::*;
    use super::mod_requests::{InFlightRequest, InFlightRequestEvent};
    use super::mod_session::{SessionLifecycle, SessionLifecycleEvent};
    use super::mod_types::{LogLevel, RpcErrorCode, ToolRiskClass};
    use super::std_net::{Subscription, SubscriptionEvent};
    use super::std_sync::VersionedCache;

    #[test]
    fn enforces_mcp_handshake_admission_cancellation_and_collection_invariants() {
        // 1. Dispatch gate rejects requests before server startup and 3-step MCP handshake
        let mut gate = McpDispatchGate::new(
            TokenBucket::Ready { tokens: 2, capacity: 2 },
            Bulkhead::Available { in_flight: 0, limit: 2 },
            CircuitBreaker::Closed { failures: 0 },
            InFlightRequest::Pending {
                id: 1,
                method: "tools/call".to_string(),
            },
        )
        .expect("initial gate valid");

        // Reject unsupported MCP protocol version
        gate.server_startup_ok().unwrap();
        assert_eq!(
            gate.session_init_start(SessionLifecycle::Initializing {
                negotiated_version: 19990101,
                client_name: "bad-client".to_string(),
            }),
            Err(TransitionError::InvariantViolation(
                "is_supported_protocol_version(negotiated_version)"
            ))
        );

        // Valid 3-step handshake: Uninitialized -> Initializing -> Ready
        gate.session_init_start(SessionLifecycle::Initializing {
            negotiated_version: 20250618,
            client_name: "claude-code".to_string(),
        })
        .unwrap();

        // Dispatch before `notifications/initialized` is rejected
        assert!(gate
            .admit_request_keep_capacity(
                TokenBucket::Ready { tokens: 1, capacity: 2 },
                Bulkhead::Available { in_flight: 1, limit: 2 },
                SessionLifecycle::Ready {
                    negotiated_version: 20250618,
                    client_name: "claude-code".to_string(),
                    active_requests: 1,
                },
                InFlightRequest::Running {
                    id: 1,
                    method: "tools/call".to_string(),
                    progress_seq: 0,
                },
            )
            .is_err());

        gate.session_init_complete(SessionLifecycle::Ready {
            negotiated_version: 20250618,
            client_name: "claude-code".to_string(),
            active_requests: 0,
        })
        .unwrap();

        // Admit request, verify server cannot begin idle drain while Running
        gate.admit_request_keep_capacity(
            TokenBucket::Ready { tokens: 1, capacity: 2 },
            Bulkhead::Available { in_flight: 1, limit: 2 },
            SessionLifecycle::Ready {
                negotiated_version: 20250618,
                client_name: "claude-code".to_string(),
                active_requests: 1,
            },
            InFlightRequest::Running {
                id: 1,
                method: "tools/call".to_string(),
                progress_seq: 0,
            },
        )
        .unwrap();
        assert!(gate
            .begin_server_drain_idle(
                GracefulShutdown::Draining { in_flight: 0 },
                SessionLifecycle::Draining { active_requests: 0 },
            )
            .is_err());

        // Cancel in-flight call -> terminal Cancelled -> drain & shutdown cleanly
        gate.cancel_running_call(
            InFlightRequest::Cancelled {
                id: 1,
                reason: "client aborted".to_string(),
            },
            SessionLifecycle::Ready {
                negotiated_version: 20250618,
                client_name: "claude-code".to_string(),
                active_requests: 0,
            },
            Bulkhead::Available { in_flight: 0, limit: 2 },
        )
        .unwrap();
        assert!(gate.active_call.is_terminal());

        // Terminal Cancelled request can never emit a late JSON-RPC response
        assert!(gate
            .active_call
            .clone()
            .transition(
                InFlightRequestEvent::SendResult,
                InFlightRequest::Responded { id: 1 },
            )
            .is_err());

        gate.begin_server_drain_idle(
            GracefulShutdown::Draining { in_flight: 0 },
            SessionLifecycle::Draining { active_requests: 0 },
        )
        .unwrap();
        gate.complete_server_drain().unwrap();
        assert!(gate.shutdown.is_terminal());
        assert!(gate.session.is_terminal());

        // 2. Pure protocol helpers & monotonic progress invariant
        assert!(mod_types::is_supported_protocol_version(20250618));
        assert!(!mod_types::is_supported_protocol_version(20230101));
        assert!(mod_types::should_emit_log(LogLevel::Warning, LogLevel::Error));
        assert!(!mod_types::should_emit_log(LogLevel::Warning, LogLevel::Debug));
        assert!(mod_types::tool_needs_approval(ToolRiskClass::Destructive, false));
        assert!(!mod_types::tool_needs_approval(ToolRiskClass::ReadOnly, false));

        let running = InFlightRequest::Running {
            id: 42,
            method: "tools/call".to_string(),
            progress_seq: 3,
        };
        assert_eq!(
            running.clone().transition(
                InFlightRequestEvent::EmitProgress,
                InFlightRequest::Running {
                    id: 42,
                    method: "tools/call".to_string(),
                    progress_seq: 3,
                },
            ),
            Err(TransitionError::InvariantViolation(
                "next.progress_seq > prev.progress_seq"
            ))
        );

        // 3. Full McpServer enforces capability-gated resource subscriptions & concurrency cap
        let mut resources = std::collections::BTreeMap::new();
        resources.insert(
            "file:///secrets.txt".to_string(),
            WatchedResource {
                uri: "file:///secrets.txt".to_string(),
                descriptor: ResourceDescriptor {
                    uri: "file:///secrets.txt".to_string(),
                    name: "secrets".to_string(),
                    mime_type: "text/plain".to_string(),
                    size_bytes: 128,
                    subscribable: false,
                },
                cache: VersionedCache::Empty,
                subscription: Subscription::Live {
                    watchers: 1,
                    last_seq: 1,
                },
            },
        );
        let mk_caps = |subscribe: bool| ServerCapabilities {
            tools: true,
            tools_list_changed: true,
            resources: true,
            resources_subscribe: subscribe,
            resources_list_changed: true,
            prompts: true,
            prompts_list_changed: true,
            logging: true,
            completions: true,
        };
        let mk_server = |subscribe: bool, res_map| {
            McpServer::new(
                ServerInfo {
                    name: "demo-mcp".to_string(),
                    version: "1.0.0".to_string(),
                    protocol_version: 20250618,
                },
                mk_caps(subscribe),
                ClientCapabilities {
                    roots: true,
                    roots_list_changed: true,
                    sampling: false,
                    elicitation: false,
                },
                8,
                4,
                TokenBucket::Ready { tokens: 10, capacity: 10 },
                Bulkhead::Available { in_flight: 0, limit: 8 },
                CircuitBreaker::Closed { failures: 0 },
                RegistrySync::Clean { version: 1 },
                RegistrySync::Clean { version: 1 },
                RegistrySync::Clean { version: 1 },
                Outbox::Acked,
                std::collections::BTreeMap::new(),
                res_map,
                std::collections::BTreeMap::new(),
                std::collections::BTreeMap::new(),
                std::collections::BTreeMap::new(),
                std::collections::BTreeMap::new(),
            )
        };

        // Live subscription when server_caps.resources_subscribe == false is rejected
        assert!(mk_server(false, resources.clone()).is_err());
        // Live subscription on non-subscribable resource is also rejected
        assert!(mk_server(true, resources).is_err());

        // Unsubscribed resource passes cleanly
        let mut clean_res = std::collections::BTreeMap::new();
        clean_res.insert(
            "file:///readme.md".to_string(),
            WatchedResource {
                uri: "file:///readme.md".to_string(),
                descriptor: ResourceDescriptor {
                    uri: "file:///readme.md".to_string(),
                    name: "readme".to_string(),
                    mime_type: "text/markdown".to_string(),
                    size_bytes: 512,
                    subscribable: true,
                },
                cache: VersionedCache::Empty,
                subscription: Subscription::Unsubscribed,
            },
        );
        let srv = mk_server(true, clean_res).expect("clean MCP server valid");
        assert_eq!(srv.check_invariants(), Ok(()));
        let _ = (
            RpcErrorCode::RequestCancelled,
            SessionLifecycleEvent::RecvInitialize,
            SubscriptionEvent::Subscribe,
        );
    }
}
"#,
    );

    let tmp = std::env::temp_dir().join("spec_lang_mcp_server_e2e");
    fs::create_dir_all(&tmp).unwrap();
    let rs_path = tmp.join("mcp_server.rs");
    let bin_path = tmp.join("mcp_server_bin");
    fs::write(&rs_path, &rust_code).unwrap();

    let rustc = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .unwrap();
    assert!(
        rustc.status.success(),
        "rustc failed on mcp_server/server.spec:\n{}",
        String::from_utf8_lossy(&rustc.stderr)
    );
    let run = Command::new(&bin_path).output().unwrap();
    assert!(
        run.status.success(),
        "mcp_server e2e failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );

    // Python 3.11+ codegen & runtime check
    let py_code = compile_file_to_python(&server_path).unwrap();
    let py_path = tmp.join("mcp_server.py");
    fs::write(&py_path, &py_code).unwrap();
    let py_check = Command::new("python3")
        .args([
            "-c",
            "import importlib.util, sys; spec = importlib.util.spec_from_file_location('mcp', sys.argv[1]); m = importlib.util.module_from_spec(spec); sys.modules['mcp'] = m; spec.loader.exec_module(m); assert m.is_supported_protocol_version(20250618) and not m.is_supported_protocol_version(20200101); assert m.should_emit_log(m.LogLevel.Warning, m.LogLevel.Error) and not m.should_emit_log(m.LogLevel.Error, m.LogLevel.Info); assert m.tool_needs_approval(m.ToolRiskClass.Destructive, False) and not m.tool_needs_approval(m.ToolRiskClass.ReadOnly, False); assert m.progress_within_total(5, True, 10) and not m.progress_within_total(11, True, 10)",
        ])
        .arg(&py_path)
        .output()
        .unwrap();
    assert!(
        py_check.status.success(),
        "Python mcp_server test failed:\n{}",
        String::from_utf8_lossy(&py_check.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}
