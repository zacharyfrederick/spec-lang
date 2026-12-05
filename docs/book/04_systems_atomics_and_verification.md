# Chapter 4: Systems, `atomic` Steps, and Model Checking

## Composing Machines (`system`)

A `system` composes multiple state machines and data fields into one checked struct:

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

Fields initialized to a unit enum variant (`= Red`, `= Green`) are populated automatically by the generated `Intersection::new()`, which validates `check_invariants()` before returning `Ok(sys)`.

---

## Catching Coordination Bugs Statically (`specc verify`)

Notice a subtle bug in `Intersection` above: `north_south` and `east_west` are **independent**. Run the built-in BFS model checker:

```bash
specc verify examples/traffic_light.spec
```

`specc verify` explores the reachable state graph and immediately prints the shortest counterexample:

```text
COUNTEREXAMPLE [examples/traffic_light.spec] in system `Intersection`:
  violated invariant: !(north_south == Green && east_west == Green)
  initial: { north_south: Red, east_west: Green }
  step 1:  north_south.TimerElapsed -> Green
  reached: { north_south: Green, east_west: Green }
```

You caught a concurrency/coordination bug **before writing a single line of application code**.

---

## Coordinating Machines (`atomic`)

To fix `Intersection`, declare **coordinated `atomic` steps** inside the `system` so the lights hand off indivisibly:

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
```

Now run `specc verify examples/coordinated_intersection.spec`:

```text
verified: examples/coordinated_intersection.spec system `CoordinatedIntersection` (4 reachable states, 0 violations)
```

### What `atomic` compiles to in Rust
Each `atomic ActionName` compiles to a method (`pub fn handover_to_ns(&mut self) -> Result<(), TransitionError>`) that:
1. Clones `self` into a staging `candidate`.
2. Checks every `From` state and runs each field's `.transition(...)`.
3. Runs `candidate.check_invariants()?`.
4. Commits `*self = candidate` **only if every step and invariant succeeded**—zero partial mutation on failure.

Next: [Chapter 5: Modules and the Standard Library (`std`) →](05_modules_and_std.md)
