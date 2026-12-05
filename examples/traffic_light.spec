// Traffic light timers + intersection safety invariant.

enum TrafficLight {
    Red    -> Green  after 30s,
    Green  -> Yellow after 30s,
    Yellow -> Red    after 5s,
}

system Intersection {
    north_south: TrafficLight = Red,
    east_west: TrafficLight = Green,
}

invariant Intersection {
    !(north_south == Green && east_west == Green);
}
