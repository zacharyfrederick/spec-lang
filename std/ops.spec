// std::ops — Reusable service lifecycle and feature rollout state machines.

enum GracefulShutdown {
    Starting
        -> Ready on StartupOk
        -> Stopped on StartupFailed,

    Ready
        -> Draining on ShutdownSignal,

    Draining { in_flight: u64 }
        -> Draining on RequestFinished when in_flight > 0
        -> Stopped on Complete when in_flight == 0,

    Stopped -> !,
}

enum FeatureFlag {
    Draft { key: String }
        -> RollingOut on Publish
        -> Enabled on EnableFull
        -> Archived on Archive,

    RollingOut { pct: u8 }
        -> RollingOut on UpdatePct
        -> Enabled on Promote
        -> Paused on Pause,

    Paused { last_pct: u8 }
        -> RollingOut on Resume
        -> Archived on Archive,

    Enabled
        -> Paused on Pause
        -> Archived on Archive,

    Archived -> !,
}

invariant GracefulShutdown {
    Draining -> Draining {
        next.in_flight < prev.in_flight;
    }
}

invariant FeatureFlag {
    RollingOut {
        pct > 0;
        pct <= 100;
    }
}
