// Implementation of `gen_spec::Holes`.
// Leaf logic and hardware I/O live here; state-machine rules stay in `app.spec`.

use crate::gen_spec::Holes;

pub struct AppHoles;

impl Holes for AppHoles {
    fn compute_change(&self, inserted_cents: u64, price_cents: u64) -> u64 {
        inserted_cents.saturating_sub(price_cents)
    }

    fn dispense_hardware(&self, sku: String, change_cents: u64) -> Result<String, String> {
        Ok(format!(
            "dispensed {} (change: {} cents)",
            sku, change_cents
        ))
    }
}
