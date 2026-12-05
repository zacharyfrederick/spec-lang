# Chapter 2: Hands-On Tutorial — Building a Vending Machine

In this chapter, we'll build a small Cargo project from scratch—starting with a bare state machine and progressively adding **typed payloads**, **`when` guards**, **`invariant`s**, and **`implement;` holes** wired to real Rust code.

---

## Step 1: Scaffold a Cargo Project

```bash
specc new vending
cd vending
```

Open `app.spec` and replace its contents with a simple 3-state vending machine:

```rust
enum VendingMachine {
    Idle
        -> Collecting on InsertCoin,

    Collecting { balance_cents: u64, price_cents: u64 }
        -> Collecting on InsertCoin
        -> Dispensing on SelectItem when balance_cents >= price_cents
        -> Idle on Refund,

    Dispensing { item_code: String }
        -> Idle on Dispensed,
}
```

Check it:

```bash
specc check app.spec
# ok: app.spec (1 items, 0 imported modules)
```

---

## Step 2: Add Invariants (Preventing Silent Bugs)

What must *always* be true about `VendingMachine`?
1. While `Collecting`, the item price must be positive (`price_cents > 0`), and inserting a coin must **strictly increase** the balance (`next.balance_cents > prev.balance_cents`).
2. You can never silently change the item's price while coins are being inserted (`next.price_cents == prev.price_cents`).

Append an `invariant` block to `app.spec`:

```rust
invariant VendingMachine {
    Collecting {
        price_cents > 0;
    }

    Collecting -> Collecting {
        next.balance_cents > prev.balance_cents;
        next.price_cents == prev.price_cents;
    }
}
```

---

## Step 3: Add Typed Holes (`implement;`)

The state machine owns the *rules*. The hardware motor and coin validator belong behind typed holes:

```rust
fn is_valid_coin(cents: u64) -> bool implement;
effect dispense_hardware(item_code: String) -> Result<(), String> implement;
```

Compile `app.spec` and scaffold `src/holes.rs`:

```bash
specc build app.spec -o src/gen_spec.rs --holes src/holes.rs --force
```

---

## Step 4: Fill in `src/holes.rs`

Open `src/holes.rs` and replace the two `todo!()` bodies:

```rust
use crate::gen_spec::Holes;

pub struct AppHoles;

impl Holes for AppHoles {
    fn is_valid_coin(&self, cents: u64) -> bool {
        matches!(cents, 5 | 10 | 25 | 100)
    }

    fn dispense_hardware(&self, item_code: String) -> Result<(), String> {
        println!("[hardware] dispensing {}", item_code);
        Ok(())
    }
}
```

Notice that `AppHoles` has **no access** to `VendingMachine`'s internal state—it literally cannot forge a balance or skip a payment check.

---

## Step 5: Drive It in `src/main.rs` and Test the Guards

Replace `src/main.rs`:

```rust
mod gen_spec;
mod holes;

use gen_spec::{Holes, TransitionError, VendingMachine, VendingMachineEvent};
use holes::AppHoles;

fn main() {
    let hw = AppHoles;
    assert!(hw.is_valid_coin(25));

    // Insert 25 cents toward a 50-cent snack
    let vm = VendingMachine::Idle
        .transition(
            VendingMachineEvent::InsertCoin,
            VendingMachine::Collecting { balance_cents: 25, price_cents: 50 },
        )
        .unwrap();

    // Trying to select early is rejected by the compiled `when` guard!
    let too_early = vm.clone().transition(
        VendingMachineEvent::SelectItem,
        VendingMachine::Dispensing { item_code: "A1".to_string() },
    );
    assert_eq!(
        too_early,
        Err(TransitionError::GuardFailed("balance_cents >= price_cents"))
    );

    // Trying to insert 0 cents is rejected by the transition invariant!
    let zero_coin = vm.clone().transition(
        VendingMachineEvent::InsertCoin,
        VendingMachine::Collecting { balance_cents: 25, price_cents: 50 },
    );
    assert_eq!(
        zero_coin,
        Err(TransitionError::InvariantViolation("next.balance_cents > prev.balance_cents"))
    );

    // Insert another 25 cents -> now SelectItem succeeds!
    let vm = vm
        .transition(
            VendingMachineEvent::InsertCoin,
            VendingMachine::Collecting { balance_cents: 50, price_cents: 50 },
        )
        .unwrap()
        .transition(
            VendingMachineEvent::SelectItem,
            VendingMachine::Dispensing { item_code: "A1".to_string() },
        )
        .unwrap();

    hw.dispense_hardware("A1".to_string()).unwrap();
    let vm = vm
        .transition(VendingMachineEvent::Dispensed, VendingMachine::Idle)
        .unwrap();
    println!("Done! Back to: {}", vm.state_name());
}
```

Run it:

```bash
cargo run
# [hardware] dispensing A1
# Done! Back to: Idle
```

You just went from a 20-line spec to a compiled, guard-and-invariant-enforced Rust binary.

Next: [Chapter 3: State Machines, Payloads, and Generics →](03_state_machines_and_guards.md)
