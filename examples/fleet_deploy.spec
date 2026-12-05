// Zero-downtime rolling deploy controller across a fleet of EC2 hosts.

use std::sync::Lease;

type DeployConfig {
    app_name: String,
    image: String,
    health_path: String,
    min_live: usize,
}

type UpgradeCtx {
    old_version: u64,
    old_container_id: String,
    old_port: u64,
    target_version: u64,
}

enum NodeRollout {
    Live { version: u64, container_id: String, port: u64 }
        -> Pulling on StartUpgrade,

    Pulling { ctx: UpgradeCtx }
        -> StartingNew on ImagePulled
        -> Live on AbortUpgrade,

    StartingNew { ctx: UpgradeCtx, new_container_id: String, new_port: u64 }
        -> HealthChecking on ContainerStarted
        -> RollingBack on StartFailed,

    HealthChecking { ctx: UpgradeCtx, new_container_id: String, new_port: u64, healthy_probes: u64 }
        -> HealthChecking on ProbePassed
        -> SwitchingTraffic on HealthConfirmed when healthy_probes >= 3
        -> RollingBack on ProbeFailed,

    SwitchingTraffic { ctx: UpgradeCtx, new_container_id: String, new_port: u64 }
        -> DrainingOld on TrafficSwitched
        -> RollingBack on SwitchFailed,

    DrainingOld { ctx: UpgradeCtx, new_container_id: String, new_port: u64 }
        -> Live on OldDrained,

    RollingBack { ctx: UpgradeCtx, failed_container_id: String }
        -> Live on RollbackComplete,
}

invariant NodeRollout {
    Live {
        version > 0;
        port > 0;
    }

    // Blue/green port isolation: the new container can never collide with the live port.
    StartingNew {
        new_port > 0;
        new_port != ctx.old_port;
        ctx.target_version > ctx.old_version;
    }

    HealthChecking {
        new_port != ctx.old_port;
        ctx.target_version > ctx.old_version;
    }

    SwitchingTraffic {
        new_port != ctx.old_port;
        ctx.target_version > ctx.old_version;
    }

    // Transition laws: strict version progression on upgrade, exact restore on abort/rollback.
    Live -> Pulling {
        next.ctx.old_version == prev.version;
        next.ctx.old_port == prev.port;
        next.ctx.target_version > prev.version;
    }

    Pulling -> Live {
        next.version == prev.ctx.old_version;
        next.port == prev.ctx.old_port;
    }

    HealthChecking -> HealthChecking {
        next.healthy_probes > prev.healthy_probes;
    }

    DrainingOld -> Live {
        next.version == prev.ctx.target_version;
        next.port == prev.new_port;
    }

    RollingBack -> Live {
        next.version == prev.ctx.old_version;
        next.port == prev.ctx.old_port;
    }
}

system FleetDeploy {
    config: DeployConfig,
    deploy_lock: Lease,
    nodes: Map<String, NodeRollout>,
}

invariant FleetDeploy {
    config.min_live > 0;
    // Never take the fleet below min_live healthy nodes during a rolling deploy.
    count(n in nodes where n is Live) >= config.min_live;
    // No node may be mid-rollout unless the cluster deploy lease is held.
    forall n in nodes { n is Live } || deploy_lock is Held;
}

// Thin I/O holes — SSH + Docker + ALB/Caddy + DynamoDB/S3 lock.
async effect acquire_deploy_lock(app: String, owner: String, token: u64) -> Result<(), String> implement;
async effect ssh_docker_pull(host: String, image: String) -> Result<(), String> implement;
async effect ssh_docker_run(host: String, image: String, port: u64) -> Result<String, String> implement;
async effect probe_health(host: String, port: u64, path: String) -> Result<bool, String> implement;
async effect swap_upstream(host: String, new_port: u64) -> Result<(), String> implement;
async effect drain_and_stop(host: String, container_id: String) -> Result<(), String> implement;
