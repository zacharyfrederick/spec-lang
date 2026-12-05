# Chapter 4: Systems, `specc verify`, and `atomic` Coordination

So far, every example has had a single state machine. Real programs compose **multiple machines and data fields** together. That's what `system` is for.

---

## Composing Machines (`system`)

A `system` declares a struct holding state machines and plain data fields:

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

### How `system` Compiles to Rust
- **Unit-variant initializers (`= Red`, `= Green`):** Populated automatically inside the generated constructor `Intersection::new() -> Result<Self, TransitionError>`.
- **Fields without `= InitialState`** (like plain data fields `id: String` or machines whose initial variant carries a payload) become parameters of `SystemName::new(...)`.
- **`check_invariants(&self) -> Result<(), TransitionError>`** is generated on every `system` and is called automatically by `new(...)`.
- **System invariants** are bare boolean expressions ending in `;` (no `State { ... }` wrapper). Comparing a machine field to one of its unit variants (`north_south == Green`) resolves to `self.north_south == TrafficLight::Green` automatically.

---

## Catching Coordination Bugs Statically (`specc verify`)

Notice a bug in `Intersection` above: `north_south` and `east_west` are **independent**. `specc check` only validates each machine's graph; it doesn't know whether their interleavings can break the intersection invariant.

Run the built-in static model checker instead:

```bash
specc verify examples/traffic_light.spec
```

`specc verify` performs an exhaustive breadth-first search (BFS) over the finite product of enum states and immediately prints the shortest counterexample:

```text
COUNTEREXAMPLE [examples/traffic_light.spec] in system `Intersection`:
  violated invariant: !(north_south == Green && east_west == Green)
  initial: { north_south: Red, east_west: Green }
  step 1:  north_south.TimerElapsed -> Green
  reached: { north_south: Green, east_west: Green }
```

> **What `specc verify` checks (and doesn't check):** `specc verify` exhaustively explores finite enum state spaces (up to 100,000 reachable states), flags non-terminal deadlock states, and checks boolean `system` invariants over enum variants. Infinite payload arithmetic (`u64`, `f64`) and `Map` collection invariants are enforced at runtime in the generated Rust.

---

## Coordinating Machines (`atomic`)

To fix `Intersection`, declare **coordinated `atomic` blocks** inside the `system` ([`examples/coordinated_intersection.spec`](../../../examples/coordinated_intersection.spec)):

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

### How `atomic` Works in `specc verify` and Rust
1. **In `specc verify`:** Any machine field that participates in an `atomic` block is treated as **coordinated**—BFS only advances it via its `atomic` actions rather than stepping it independently. Running `specc verify examples/coordinated_intersection.spec` now proves:
   ```text
   verified: examples/coordinated_intersection.spec system `CoordinatedIntersection` (4 reachable states, 0 violations)
   ```
2. **In generated Rust:** Each `atomic PascalCaseName` becomes a `snake_case` method on the system (`handover_to_ns(&mut self) -> Result<(), TransitionError>`). If any target state in the `atomic` block carries a payload, the method takes `next_<field>: <EnumType>` as a parameter. Internally it clones `self` into a candidate, runs every `.transition(...)`, runs `candidate.check_invariants()?`, and commits `*self = candidate` **only if everything succeeds**:

```rust
fn cycle_lights() -> Result<(), TransitionError> {
    let mut inter = CoordinatedIntersection::new()?;

    // Out-of-order handover fails without mutating either light
    assert!(inter.handover_to_ns().is_err());

    // Valid coordinated cycle
    inter.east_west_to_yellow()?;
    inter.handover_to_ns()?;
    assert_eq!(inter.north_south, TrafficLight::Green);
    assert_eq!(inter.east_west, TrafficLight::Red);
    Ok(())
}
```

Next: [Chapter 5: Invariants, `is Variant`, and Collection Logic →](05_invariants_and_collections.md)
