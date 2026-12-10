// Runnable Rust starter project: Spec-driven Vending Machine.
//
// Re-generate Rust code after editing this spec:
//   specc build app.spec -o src/gen_spec.rs
// Verify generated code matches this spec and was never hand-edited:
//   specc build --check app.spec -o src/gen_spec.rs

type Item {
    sku: String,
    price_cents: u64,
}

enum VendingMachine {
    Idle
        -> Collecting on InsertCoin,

    Collecting { inserted_cents: u64 }
        -> Collecting on InsertCoin
        -> Dispensing on SelectItem when inserted_cents > 0
        -> Idle on Cancel,

    Dispensing { sku: String, change_cents: u64 }
        -> Idle on CollectItem,

    OutOfService { reason: String }
        -> Idle on TechnicianReset,

    * -> OutOfService on Fault,
}

invariant VendingMachine {
    Collecting {
        inserted_cents > 0;
    }

    Collecting -> Collecting {
        next.inserted_cents > prev.inserted_cents;
    }
}

fn can_afford(inserted_cents: u64, price_cents: u64) -> bool = inserted_cents >= price_cents;
fn compute_change(inserted_cents: u64, price_cents: u64) -> u64 implement;
effect dispense_hardware(sku: String, change_cents: u64) -> Result<String, String> implement;
