# Chapter 3: Invariants and Collections

Invariants are the heart of `spec-lang`: properties that **must always hold**, compiled directly into runtime checks (and, for finite systems, statically model-checked by `specc verify`).

---

## 1. State Invariants

A state invariant must hold whenever a machine enters a given variant:

```rust
invariant Position {
    Long {
        quantity > 0;
        stop > 0.0;
    }

    Short {
        quantity > 0;
        stop > 0.0;
    }
}
```

Attempting `Position::Flat.transition(PositionEvent::Buy, Position::Long { entry: 100.0, quantity: 0, stop: 95.0 })` fails with `Err(TransitionError::InvariantViolation("quantity > 0"))`.

---

## 2. Transition Invariants (`From -> To`)

Transition invariants relate the **previous** state (`prev.<field>`) to the **next** state (`next.<field>`):

```rust
invariant Position {
    Long -> Long {
        next.stop >= prev.stop;
    }

    Short -> Short {
        next.stop <= prev.stop;
    }
}
```

`specc check` also verifies that `From -> To` actually exists in the enum's transition graph—so a typo in a transition invariant is caught at check time.

Common real-world transition invariants:
- **Stop monotonicity:** `next.stop >= prev.stop`
- **Fencing tokens / sequence numbers:** `next.fencing_token > prev.last_token`, `next.seq > prev.seq`
- **Versioned caches:** `next.version >= prev.version`
- **Canary rollouts:** `next.pct > prev.pct`
- **Graceful draining:** `next.in_flight < prev.in_flight`

---

## 3. System Invariants & `is Variant`

On a `system`, global invariants constrain multiple machines together:

```rust
invariant Intersection {
    !(north_south == Green && east_west == Green);
}
```

When a variant carries fields (like `Subscription::Live { watchers, last_seq }`), you can't compare it with `==`. Use **`is Variant`** instead—it compiles to Rust's `matches!(..., Enum::Variant { .. })` and eliminates shadow booleans:

```rust
invariant OrderEntryApp {
    count(b in broker_symbols where !(b.subscription is Unsubscribed)) <= max_data_lines;
}
```

---

## 4. Collection Invariants (`forall`, `sum`, `count`)

Real systems hold maps and lists of entities (`Map<K, V>`, `Vec<T>`). `spec-lang` supports three first-order collection primitives inside `system` invariants:

- **`forall x in col { expr }`** — holds if `expr` is true for every element (`BTreeMap::values().all(...)` or `Vec::iter().all(...)`).
- **`count(x in col where pred)`** — number of matching elements (`usize`).
- **`sum(x in col [where pred] => expr)`** — type-inferred sum over all (or filtered) elements.

You can nest `forall` and filtered `sum` to express **relational per-key invariants** across two maps—for example, ensuring that the sum of live stops + open exits across all campaigns on *each ticker* never exceeds IBKR's position on that ticker:

```rust
invariant OrderEntryApp {
    forall c in campaigns {
        c.live_stop_qty + c.open_exit_qty <= c.campaign_qty
    };

    forall b in broker_symbols {
        sum(c in campaigns where c.symbol == b.symbol => c.live_stop_qty + c.open_exit_qty) <= b.broker_qty
    };
}
```

Next: [Chapter 4: Systems, `atomic` Steps, and Model Checking →](04_systems_atomics_and_verification.md)
