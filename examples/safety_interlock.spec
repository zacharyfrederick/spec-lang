// Interactive operator safety interlock using wildcard `atomic` steps (`* -> Target`)
// and read-only `require` preconditions — zero fake self-loop events and zero combinatorial duplication.

enum FocusGate {
    ShortcutsActive
        -> TextInputFocused on FocusInput
        -> ModalLocked on OpenModal,

    TextInputFocused
        -> ShortcutsActive on BlurInput
        -> ModalLocked on OpenModal,

    ModalLocked
        -> ShortcutsActive on CloseModal,
}

enum FeedState {
    Empty
        -> Loading on RequestFeed,

    Loading { epoch: u64 }
        -> Live on FeedReady
        -> Loading on RequestFeed
        -> Faulted on FeedError,

    Live { epoch: u64 }
        -> Loading on RequestFeed
        -> Faulted on FeedError,

    Faulted { reason: String }
        -> Loading on RequestFeed,

    * -> Empty on ResetFeed,
}

invariant FeedState {
    Loading {
        epoch > 0;
    }

    Live {
        epoch > 0;
    }

    Loading -> Loading {
        next.epoch > prev.epoch;
    }
}

enum ArmState {
    Disarmed
        -> Armed on Arm,

    Armed
        -> Confirming on SelectTarget
        -> Disarmed on Disarm,

    Confirming { price_ticks: i64 }
        -> Armed on Confirm
        -> Armed on Cancel
        -> Disarmed on Disarm,

    * -> Disarmed on SafetyDisarm,
}

invariant ArmState {
    Confirming {
        price_ticks > 0;
    }
}

system SafetyInterlock {
    focus: FocusGate = ShortcutsActive,
    feed: FeedState = Empty,
    arm: ArmState = Disarmed,

    // Single wildcard atomic replaces 6+ combinatorial OpenModal* actions
    // and stays idempotent when `arm` is already `Disarmed`.
    atomic OpenModal {
        require focus != ModalLocked;
        focus: * -> ModalLocked on OpenModal;
        arm: * -> Disarmed on SafetyDisarm;
    }

    atomic CloseModal {
        focus: ModalLocked -> ShortcutsActive on CloseModal;
    }

    atomic FocusTextInput {
        focus: ShortcutsActive -> TextInputFocused on FocusInput;
    }

    atomic BlurTextInput {
        focus: TextInputFocused -> ShortcutsActive on BlurInput;
    }

    // Wildcard reload works from Empty, Live, Faulted, OR Loading (invoking `Loading -> Loading` invariant).
    atomic ReloadFeed {
        feed: * -> Loading on RequestFeed;
        arm: * -> Disarmed on SafetyDisarm;
    }

    atomic FeedArrived {
        feed: Loading -> Live on FeedReady;
    }

    atomic FeedTripFault {
        feed: * -> Faulted on FeedError;
        arm: * -> Disarmed on SafetyDisarm;
    }

    // Read-only `require` guards eliminate fake self-loop events on `focus` and `feed`.
    atomic ArmInterlock {
        require focus == ShortcutsActive;
        require feed is Live;
        arm: Disarmed -> Armed on Arm;
    }

    atomic SelectTargetLevel {
        require focus == ShortcutsActive;
        require feed is Live;
        arm: Armed -> Confirming on SelectTarget;
    }

    atomic ConfirmTargetLevel {
        require focus == ShortcutsActive;
        require feed is Live;
        arm: Confirming -> Armed on Confirm;
    }

    atomic CancelTargetLevel {
        arm: Confirming -> Armed on Cancel;
    }

    atomic DisarmInterlock {
        arm: * -> Disarmed on SafetyDisarm;
    }
}

invariant SafetyInterlock {
    // Can NEVER stay armed or confirming while a modal is open.
    !(focus == ModalLocked && arm != Disarmed);

    // Can NEVER arm or confirm unless the live feed is active.
    !(!(feed is Live) && arm != Disarmed);
}
