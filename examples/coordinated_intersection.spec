// Coordinated traffic lights using `atomic` multi-machine steps.
// Unlike examples/traffic_light.spec, `specc verify` proves 0 violations across all reachable states.

enum TrafficLight {
    Red    -> Green  on TimerElapsed,
    Green  -> Yellow on TimerElapsed,
    Yellow -> Red    on TimerElapsed,
}

system CoordinatedIntersection {
    north_south: TrafficLight = Red,
    east_west: TrafficLight = Green,

    atomic EastWestToYellow {
        east_west: Green -> Yellow on TimerElapsed;
    }

    atomic HandoverToNs {
        east_west: Yellow -> Red on TimerElapsed;
        north_south: Red -> Green on TimerElapsed;
    }

    atomic NorthSouthToYellow {
        north_south: Green -> Yellow on TimerElapsed;
    }

    atomic HandoverToEw {
        north_south: Yellow -> Red on TimerElapsed;
        east_west: Red -> Green on TimerElapsed;
    }
}

invariant CoordinatedIntersection {
    !(north_south == Green && east_west == Green);
}

async effect signal_hardware(direction: String, color: String) -> Result<(), String> implement;
