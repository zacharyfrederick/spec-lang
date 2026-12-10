mod gen_spec;
mod holes;

use gen_spec::{
    Holes, Item, TransitionError, VendingMachine, VendingMachineEvent, can_afford,
};
use holes::AppHoles;

pub fn insert_coin(machine: VendingMachine, coin_cents: u64) -> Result<VendingMachine, TransitionError> {
    let next_total = match &machine {
        VendingMachine::Idle => coin_cents,
        VendingMachine::Collecting { inserted_cents } => inserted_cents + coin_cents,
        _ => coin_cents,
    };
    machine.transition(
        VendingMachineEvent::InsertCoin,
        VendingMachine::Collecting {
            inserted_cents: next_total,
        },
    )
}

pub fn vend_item(
    machine: VendingMachine,
    item: &Item,
    holes: &impl Holes,
) -> Result<(VendingMachine, String), String> {
    let inserted = match &machine {
        VendingMachine::Collecting { inserted_cents } => *inserted_cents,
        other => {
            return Err(format!(
                "cannot select item while in state {}",
                other.state_name()
            ));
        }
    };

    if !can_afford(inserted, item.price_cents) {
        return Err(format!(
            "insufficient funds: inserted {}c, need {}c",
            inserted, item.price_cents
        ));
    }

    let change_cents = holes.compute_change(inserted, item.price_cents);
    let dispensing = machine
        .transition(
            VendingMachineEvent::SelectItem,
            VendingMachine::Dispensing {
                sku: item.sku.clone(),
                change_cents,
            },
        )
        .map_err(|e| format!("{e:?}"))?;

    let receipt = holes.dispense_hardware(item.sku.clone(), change_cents)?;
    let idle = dispensing
        .transition(VendingMachineEvent::CollectItem, VendingMachine::Idle)
        .map_err(|e| format!("{e:?}"))?;

    Ok((idle, receipt))
}

fn main() {
    let holes = AppHoles;
    let soda = Item {
        sku: "SPARKLING-WATER".to_string(),
        price_cents: 125,
    };

    let machine = VendingMachine::Idle;
    let machine = insert_coin(machine, 100).expect("insert $1.00");
    let machine = insert_coin(machine, 50).expect("insert $0.50");
    let (machine, receipt) = vend_item(machine, &soda, &holes).expect("vend item");

    println!("{receipt}");
    println!("Machine returned to state: {}", machine.state_name());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_vends_item_and_returns_to_idle() {
        let holes = AppHoles;
        let snack = Item {
            sku: "PRETZELS".to_string(),
            price_cents: 125,
        };

        let m = VendingMachine::Idle;
        let m = insert_coin(m, 100).unwrap();
        let m = insert_coin(m, 50).unwrap();
        let (m, receipt) = vend_item(m, &snack, &holes).unwrap();

        assert_eq!(receipt, "dispensed PRETZELS (change: 25 cents)");
        assert_eq!(m, VendingMachine::Idle);
    }

    #[test]
    fn enforces_positive_and_strictly_increasing_coins() {
        // Zero coin violates `Collecting { inserted_cents > 0; }`
        let err = insert_coin(VendingMachine::Idle, 0).unwrap_err();
        assert!(matches!(err, TransitionError::InvariantViolation(_)));

        // Non-increasing total violates `Collecting -> Collecting { next.inserted_cents > prev.inserted_cents; }`
        let collecting = insert_coin(VendingMachine::Idle, 100).unwrap();
        let err = collecting
            .transition(
                VendingMachineEvent::InsertCoin,
                VendingMachine::Collecting {
                    inserted_cents: 100,
                },
            )
            .unwrap_err();
        assert!(matches!(err, TransitionError::InvariantViolation(_)));
    }

    #[test]
    fn wildcard_fault_works_from_active_states_and_recovers() {
        let collecting = insert_coin(VendingMachine::Idle, 50).unwrap();
        let faulted = collecting
            .transition(
                VendingMachineEvent::Fault,
                VendingMachine::OutOfService {
                    reason: "motor jam".to_string(),
                },
            )
            .unwrap();
        assert_eq!(faulted.state_name(), "OutOfService");

        let reset = faulted
            .transition(VendingMachineEvent::TechnicianReset, VendingMachine::Idle)
            .unwrap();
        assert_eq!(reset, VendingMachine::Idle);
    }
}
