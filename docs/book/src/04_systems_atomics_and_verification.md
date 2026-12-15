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

To fix `Intersection`, declare **coordinated `atomic` blocks** inside the `system` ([`examples/coordinated_intersection.spec`](https://github.com/zacharyfrederick/spec-lang/blob/main/examples/coordinated_intersection.spec)):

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

---

## Wildcard `atomic` Steps (`* -> Target`) and Read-Only `require` Preconditions

As systems grow beyond two machines, enumerating every `(from_a, from_b, from_c)` combination in separate `atomic` blocks leads to combinatorial duplication, and guarding an action on another machine's state without mutating it would otherwise require fake self-loop events. `spec-lang` solves both directly inside `atomic` blocks ([`examples/safety_interlock.spec`](https://github.com/zacharyfrederick/spec-lang/blob/main/examples/safety_interlock.spec)):

```rust
system SafetyInterlock {
    focus: FocusGate = ShortcutsActive,
    feed: FeedState = Empty,
    arm: ArmState = Disarmed,

    // Wildcard `* -> Target` resets `arm` from ANY legal state (and is an
    // idempotent no-op if `arm` is already `Disarmed`).
    atomic OpenModal {
        require focus != ModalLocked;
        focus: * -> ModalLocked on OpenModal;
        arm: * -> Disarmed on SafetyDisarm;
    }

    // Read-only `require` clauses gate the action without mutating `focus` or `feed`.
    atomic ArmInterlock {
        require focus == ShortcutsActive;
        require feed is Live;
        arm: Disarmed -> Armed on Arm;
    }
}
```

### Wildcard Step Semantics (`<field>: * -> <Target> on <Event>;`)
- **`specc check`:** Validates that `<field>` is an enum machine on the `system`, `<Target>` is a variant of that enum, and at least one state of that enum declares `-> <Target> on <Event>`.
- **`specc verify`:** Matches any current state `S` where either `S -> <Target> on <Event>` is a declared transition OR `S == <Target>` (idempotent no-op). States that are neither `<Target>` nor have `-> <Target> on <Event>` (for example, a terminal state other than `<Target>`, or a protected state excluded from the event) are **not** matched.
- **Generated Rust / Python:**
  - If `<Target>` declares a self-loop (`<Target> -> <Target> on <Event>`, such as `Loading -> Loading on RequestFeed` with a monotonic `next.epoch > prev.epoch` invariant), the generated method always calls `.transition(Event, next)?` so guards and transition invariants still run.
  - Otherwise (when `<Target>` has no self-loop on `<Event>`), if the field is already in `<Target>`, the step is a clean idempotent no-op; otherwise it calls `.transition(Event, next)?` (which rejects any state lacking `-> <Target> on <Event>` with `TransitionError::InvalidTransition`).
  - When `<Target>` carries payload fields, the generated method also checks that the supplied `next_<field>` argument is in variant `<Target>`.

### Read-Only `require` Semantics (`require <expr>;`)
- **Syntax:** Supports boolean expressions over `system` enum fields matching `invariant` syntax: `<field> == <UnitState>`, `<field> != <UnitState>`, `<field> is <State>` (works for both unit and payload variants), `!`, `&&`, `||`, and parentheses. Multiple `require` lines are ANDed together.
- **`specc check`:** Statically validates every referenced field and state name, and rejects `==` / `!=` against payload-carrying states (guiding you to use `<field> is <State>` instead).
- **`specc verify`:** Enables the `atomic` action only in composite states where all `require` clauses evaluate to `true` — **without** mutating the required fields and **without** treating read-only fields as atomic-locked if no `atomic` step mutates them.
- **Generated Rust / Python:** Evaluates every `require` clause at the very top of the generated method (before cloning or mutating any field) and returns `Err(TransitionError::GuardFailed("<expr>"))` in Rust (or raises `TransitionError("GuardFailed: <expr>")` in Python) if any precondition fails.
- **`specc inspect --json`:** Exposes `"requires": [...]` alongside `"steps": [...]` (with `"from": "*"` for wildcard steps) on every `atomic` entry.

### Parameterized `atomic` Blocks (`atomic Name(args)`)

When a machine inside a `system` uses computed transitions (`on Event(args)` + `-> Target { field = expr, .. }`), declare parameters directly on the `atomic` block and forward them into steps ([`examples/wiki_draft.spec`](https://github.com/zacharyfrederick/spec-lang/blob/main/examples/wiki_draft.spec)):

```rust
system WikiWorkspace {
    draft: WikiDraft = Idle,
    sync: SyncState = Clean,

    atomic EditWikiBody(new_body: String) {
        require sync != Syncing;
        draft: Editing -> Editing on EditBody(new_body);
        sync: * -> Dirty on MarkDirty;
    }
}
```

- **`specc check`** validates parameter uniqueness, argument arity against the target event's `event_params`, and identifier resolution (atomic parameters or system fields).
- **`specc verify`** model-checks control-state edges (`From -> To on Event`) identically to classic `atomic` blocks.
- **Generated Rust / `--reactive leptos` / Python:** Computed steps do **not** require a `next_<field>` argument—`EditWikiBody` compiles to `ws.edit_wiki_body(new_body)?` (and `store.edit_wiki_body(new_body)?` under `--reactive leptos`), preserving full all-or-nothing rollback if any guard, step, or system invariant fails. Mixed `atomic` blocks that combine computed steps with classic payload steps accept the atomic parameters followed only by `next_<field>` for classic payload steps.

### Verifier Diagnostics (Skipped Systems & Warnings)

`specc verify` also surfaces structural hygiene issues without hiding silent gaps:
- **Skipped systems:** If a `system` has no state-level enum invariants (e.g., only `forall`/`count`/`sum` collection invariants or no invariants at all), `specc verify` prints `skipped: <file> system \`Name\` (...)` so you always know which systems were model-checked.
- **Unwired enum fields:** Inside a verified `system` with `atomic` actions, any enum field referenced by no `atomic` step, no `require`, and no state invariant triggers a warning because it multiplies the BFS state space without participating in verification.
- **Blocked multi-step wildcards:** If a multi-step `atomic` has a wildcard step `<field>: * -> <Target> on <Event>;` that fails to match a reachable non-terminal state while `require`s and all other steps match, `specc verify` warns so missing transitions on wildcard targets are caught immediately.

Next: [Chapter 5: Invariants, `is Variant`, and Collection Logic →](05_invariants_and_collections.md)
