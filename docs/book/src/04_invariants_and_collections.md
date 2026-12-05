# Chapter 4: Invariants, `is Variant`, and Collection Logic

Invariants escalate from simple single-state checks all the way to relational rules across multiple maps. Let's walk through each level from simple to complex.

---

## Level 1: State Invariants

Enforce properties that must hold whenever a machine enters a variant:

```rust
invariant Position {
    Long {
        quantity > 0;
        stop > 0.0;
    }
}
```

---

## Level 2: Transition Invariants (`prev` vs. `next`)

Relate the state you're leaving (`prev.<field>`) to the state you're entering (`next.<field>`):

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

In Rust, widening a stop on a `Long` position is now structurally impossible:

```rust
let widened = pos.clone().transition(
    PositionEvent::RaiseStop,
    Position::Long { entry: 100.0, quantity: 10, stop: 90.0 }, // was 98.0
);
assert_eq!(
    widened,
    Err(TransitionError::InvariantViolation("next.stop >= prev.stop"))
);
```

---

## Level 3: System Invariants & `is Variant`

Cross-machine invariants live on a `system`:

```rust
invariant TradingAccount {
    !(kill_switch == Tripped && position != Flat && position != Closed);
}
```

What if a variant carries fields—like `Subscription::Live { watchers: u64, last_seq: u64 }`? You can't write `b.subscription == Live`, and adding a shadow `subscribed: bool` invites drift. Instead, use **`is Variant`**:

```rust
invariant OrderEntryApp {
    count(b in broker_symbols where !(b.subscription is Unsubscribed)) <= max_data_lines;
}
```

`specc` compiles `b.subscription is Unsubscribed` directly to `matches!(b.subscription, std_net::Subscription::Unsubscribed)` (and appends `{ .. }` automatically for payload variants like `b.subscription is Live`).

---

## Level 4: Collection Invariants (`forall`, `count`, filtered `sum`)

Real systems track maps of entities (`Map<K, V>`). `spec-lang` compiles first-order collection logic straight into Rust iterators:

- `forall x in col { expr }` → `.values().all(|x| ...)` (or `.iter()` for `Vec`)
- `count(x in col where pred)` → `.values().filter(|x| ...).count()`
- `sum(x in col [where pred] => val)` → type-inferred sum over matching elements

Nesting `forall` and filtered `sum` lets you write **per-key relational invariants across two maps**. For example, guaranteeing that across *every* ticker in `broker_symbols`, the sum of live stops + open exits across all campaigns on that ticker never exceeds the broker's actual shares:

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

Even if `TSLA` has 500 surplus shares, over-protecting `NVDA` (`60 + 40 = 100 > 90`) immediately trips the per-ticker `forall` + `sum` invariant.

Next: [Chapter 5: Systems, `specc verify`, and `atomic` Coordination →](05_systems_atomics_and_verification.md)
