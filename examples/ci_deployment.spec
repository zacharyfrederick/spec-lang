// Canary deployment rollout with monotonic traffic shift and health gate.

type ReleaseMeta {
    service: String,
    git_sha: String,
}

enum Rollout {
    Idle
        -> Building on StartBuild,

    Building { artifact_id: String }
        -> Canary on BuildPassed
        -> Failed on BuildFailed,

    Canary { pct: u8 }
        -> Canary on IncreaseTraffic when pct < 100
        -> Promoted on Promote when pct == 100
        -> RolledBack on Abort,

    Promoted -> !,
    RolledBack -> !,
    Failed -> !,
}

enum HealthStatus {
    Healthy -> Degraded on AlertFired,
    Degraded -> Healthy on AlertCleared,
}

system ReleasePipeline {
    meta: ReleaseMeta,
    rollout: Rollout = Idle,
    health: HealthStatus = Healthy,
}

invariant Rollout {
    Canary {
        pct > 0 && pct <= 100;
    }

    Canary -> Canary {
        next.pct > prev.pct;
    }
}

invariant ReleasePipeline {
    !(health == Degraded && rollout == Promoted);
}

effect build_image(service: String, git_sha: String) -> Result<String, String> implement;
effect set_traffic_split(service: String, pct: u8) -> Result<(), String> implement;
fn evaluate_slo(error_rate: f64, p99_ms: u64) -> bool implement;
