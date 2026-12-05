// Two-party marketplace escrow with dispute hold invariant.

type DealTerms {
    buyer_id: String,
    seller_id: String,
    amount_cents: u64,
}

enum Escrow {
    Created { amount_cents: u64 }
        -> Funded on BuyerDeposited
        -> Cancelled on Cancel,

    Funded { amount_cents: u64 }
        -> Released on BuyerApproved
        -> Refunded on SellerRefunded
        -> Frozen on DisputeOpened,

    Frozen { amount_cents: u64 }
        -> Released on ArbiterAwardSeller
        -> Refunded on ArbiterAwardBuyer,

    Released -> !,
    Refunded -> !,
    Cancelled -> !,
}

enum Dispute {
    None -> Open on OpenDispute,
    Open -> Resolved on ResolveDispute,
    Resolved -> !,
}

system MarketplaceDeal {
    terms: DealTerms,
    escrow: Escrow,
    dispute: Dispute = None,
}

invariant Escrow {
    Created {
        amount_cents > 0;
    }

    Funded {
        amount_cents > 0;
    }
}

invariant MarketplaceDeal {
    !(dispute == Open && escrow == Released);
}

effect capture_deposit(buyer_id: String, amount_cents: u64) -> Result<String, String> implement;
effect payout_seller(seller_id: String, amount_cents: u64) -> Result<String, String> implement;
effect refund_buyer(buyer_id: String, amount_cents: u64) -> Result<String, String> implement;
