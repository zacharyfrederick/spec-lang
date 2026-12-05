# Chapter 5: Systems, `specc verify`, and `atomic` Coordination

Runtime invariant checks catch bugs when code runs. **Static model checking (`specc verify`)** catches coordination bugs *before you write any Rust at all*.

---

## The Bug: Uncoordinated Traffic Lights

Look at [`examples/traffic_light.spec`](../../../examples/traffic_light.spec):

```rust
enum TrafficLight {
    Red    -> Green  on TimerElapsed,
    Green  -> Yellow on TimerElapsed,
    Yellow -> Red    on TimerElapsed,
}

system Intersection {
    north_south: TrafficLight = Red,
    east_west: TrafficLight = Green,
}

invariant Intersection {
    !(north_south == Green && east_west == Green);
}
```

`specc check examples/traffic_light.spec` passes—both state graphs are valid. Now run `specc verify`:

```bash
specc verify examples/traffic_light.spec
```

Output:

```text
COUNTEREXAMPLE [examples/traffic_light.spec] in system `Intersection`:
  violated invariant: !(north_south == Green && east_west == Green)
  initial: { north_south: Red, east_west: Green }
  step 1:  north_south.TimerElapsed -> Green
  reached: { north_south: Green, east_west: Green }
```

Because `north_south` and `east_west` step independently, `north_south` can turn `Green` while `east_west` is still `Green`.

---

## The Fix: Coordinated `atomic` Steps

Declare **`atomic`** actions inside the `system` so the two lights hand off indivisibly ([`examples/coordinated_intersection.spec`](../../../examples/coordinated_intersection.spec)):

```rust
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
```

Run `specc verify` again:

```bash
specc verify examples/coordinated_intersection.spec
# verified: examples/coordinated_intersection.spec system `CoordinatedIntersection` (4 reachable states, 0 violations)
```

---

## Calling Generated `atomic` Methods in Rust

Each `atomic` block compiles to an all-or-nothing method on `CoordinatedIntersection` that stages all transitions on a clone, checks invariants, and commits only if everything succeeds:

```rust
let mut inter = CoordinatedIntersection::new()?;

// Out-of-order handover fails without mutating either light
assert!(inter.handover_to_ns().is_err());

// Valid coordinated cycle
inter.east_west_to_yellow()?;
inter.handover_to_ns()?;
assert_eq!(inter.north_south, TrafficLight::Green);
assert_eq!(inter.east_west, TrafficLight::Red);
```

Next: [Chapter 6: Modules and the Standard Library (`std`) →](06_modules_and_std.md)
