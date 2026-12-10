# Chapter 5: Invariants, `is Variant`, and Collection Logic

Now that you know `enum` and `system`, let's walk through all four levels of invariants—from a single state check up to relational rules across multiple `Map`s.

---

## Level 1 & 2: State and Transition Invariants

Consider a self-contained escrow / payout machine:

```rust
enum Escrow {
    Open { amount_cents: u64 }
        -> Open on TopUp
        -> Released on Approve,

    Released { amount_cents: u64 } -> !,
}

invariant Escrow {
    // State invariant: checked whenever entering Open
    Open {
        amount_cents > 0;
    }

    // Transition invariant: checked on Open -> Open
    Open -> Open {
        next.amount_cents > prev.amount_cents;
    }
}
```

Notice the punctuation rule:
- `State { ... }` and `From -> To [on Event] { ... }` blocks have **no** trailing semicolon after `}` (each expression inside ends with `;`).
- `specc check` verifies that `Open -> Open` (and the named `Event`, when `on Event` is given) actually exists in `enum Escrow`.

### Event-Scoped Transition Invariants (`From -> To on Event`)

When two different events connect the same pair of states with different postconditions, add `on <Event>` to scope the invariant to a single trigger:

```rust
enum ListNav {
    Loading { request_id: u64, history_depth: u32 }
        -> Idle on AcceptList
        -> Idle on CancelLoad,

    Idle { history_depth: u32 }
        -> Loading on BeginLoad,
}

invariant ListNav {
    Loading -> Idle on AcceptList {
        next.history_depth == prev.history_depth + 1;
    }

    Loading -> Idle on CancelLoad {
        next.history_depth == prev.history_depth;
    }
}
```

An unscoped `From -> To { ... }` clause continues to run on every event along that edge; an event-scoped `From -> To on Event { ... }` clause runs only on that specific event.

---

## Level 3: Matching Payload Variants (`is Variant`)

In Chapter 4, we compared unit variants with `==` (`north_south == Green`). What if a variant carries fields—like `Shipment::InTransit { carrier: String }`? You can't compare it with `==` without constructing a dummy payload.

Use **`expr is Variant`** instead. It compiles to Rust's `matches!(expr, Enum::Variant { .. })` (for payload variants) or `matches!(expr, Enum::Variant)` (for unit variants)—eliminating the need for shadow `bool` fields.

---

## Level 4: Collection Invariants (`forall`, `count`, `sum`)

Real systems hold maps and vectors of entities (`Map<K, V>`, `Vec<T>`). Inside a `system` invariant, `spec-lang` provides three collection primitives (note that every `system` invariant statement—including `forall ... { ... };`—ends with a trailing `;`):

| Primitive | Meaning | Generated Rust |
| :--- | :--- | :--- |
| `forall x in col { expr };` | True if `expr` holds for every value in `col` | `self.col.values().all(\|x\| ...)` (or `.iter()` for `Vec`) |
| `count(x in col where pred)` | Number of values in `col` matching `pred` (`usize`) | `self.col.values().filter(\|x\| ...).count()` |
| `sum(x in col => val)` | Sum of `val` over all values in `col` | `__spec_sum(self.col.values().map(\|x\| ...))` |
| `sum(x in col where pred => val)` | Sum of `val` over matching values in `col` | `__spec_sum(self.col.values().filter(\|x\| ...).map(\|x\| ...))` |

*(For `Map<K, V>`, `x in col` iterates over the map's **values** `V`.)*

### Complete Example: Warehouse Inventory & Shipments

Here is a self-contained multi-map `system` using `is Variant`, `forall`, `count`, and nested `forall` + filtered `sum`:

```rust
enum ShipmentStatus {
    Packing { carrier: String }
        -> Shipped on Dispatch,
    Shipped -> !,
}

type WarehouseSku {
    sku: String,
    stock_on_hand: u64,
}

type Shipment {
    shipment_id: String,
    sku: String,
    qty: u64,
    status: ShipmentStatus,
}

system FulfillmentCenter {
    max_active_shipments: usize,
    inventory: Map<String, WarehouseSku>,
    shipments: Map<String, Shipment>,
}

invariant FulfillmentCenter {
    // Every shipment must have a positive quantity
    forall s in shipments { s.qty > 0 };

    // At most `max_active_shipments` shipments currently in Packing
    count(s in shipments where s.status is Packing) <= max_active_shipments;

    // For every SKU, total shipped/packed quantity across all shipments never exceeds stock
    forall item in inventory {
        sum(s in shipments where s.sku == item.sku => s.qty) <= item.stock_on_hand
    };
}
```

In 10 lines of invariants, you've guaranteed per-shipment positivity, an active-packing cap with zero shadow booleans, and per-SKU stock conservation across two independent `Map`s.

Next: [Chapter 6: Modules and the Standard Library (`std`) →](06_modules_and_std.md)
