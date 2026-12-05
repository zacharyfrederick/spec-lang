// Pre-reduced stop exit workflow and superseded stop-mutation tracking
// (from state.py _apply_exit_execution & PendingStopMutation).

enum PartialExitWorkflow {
    Idle
        -> PreReducingStop on StartPartialExit,

    PreReducingStop { position_qty: u64, exit_qty: u64, target_stop_qty: u64 }
        -> AwaitingStopConfirm on StopResizeSent
        -> Aborted on ResizeRejected,

    AwaitingStopConfirm { position_qty: u64, exit_qty: u64, target_stop_qty: u64 }
        -> SubmittingExit on StopResizeConfirmed
        -> Aborted on StopMismatch,

    SubmittingExit { exit_qty: u64 }
        -> ExitWorking on ExitSent
        -> Aborted on ExitRejected,

    ExitWorking { exit_qty: u64 }
        -> Done on ExitFilled
        -> Aborted on ExitCancelled,

    Done -> !,
    Aborted -> !,
}

enum StopMutationTracker {
    Idle
        -> InFlight on SendMutation,

    InFlight { broker_order_id: u64, expected_qty: u64, expected_stop: f64, version: u64 }
        -> InFlight on SupersedeMutation
        -> Confirmed on BrokerEchoMatched
        -> MismatchWarning on BrokerEchoUnexpected,

    Confirmed { version: u64 }
        -> InFlight on SendMutation,

    MismatchWarning { version: u64 }
        -> Confirmed on WarningRepaired,
}

invariant PartialExitWorkflow {
    PreReducingStop {
        position_qty > 0;
        exit_qty > 0;
        exit_qty < position_qty;
        exit_qty + target_stop_qty == position_qty;
    }

    AwaitingStopConfirm {
        position_qty > 0;
        exit_qty > 0;
        exit_qty + target_stop_qty == position_qty;
    }

    SubmittingExit {
        exit_qty > 0;
    }
}

invariant StopMutationTracker {
    InFlight {
        expected_qty > 0;
        expected_stop > 0.0;
        version > 0;
    }

    InFlight -> InFlight {
        next.broker_order_id == prev.broker_order_id;
        next.version > prev.version;
    }
}
