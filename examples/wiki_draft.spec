// Wiki Draft Editor — demonstrates parameterized events (`on Event(args)`),
// declarative field updates with `..` spread (`-> Target { field = expr, .. }`),
// and parameterized `atomic` coordination (`atomic EditWikiBody(new_body: String)`).

enum SyncState {
    Clean
        -> Dirty on MarkDirty,
    Dirty
        -> Syncing on BeginSync
        -> Clean on Discard,
    Syncing
        -> Clean on SyncOk
        -> Dirty on SyncErr,
}

enum WikiDraft {
    Idle
        -> Editing { slug = slug, title = title, body = body, rev = rev }
           on Open(slug: String, title: String, body: String, rev: u64)
           when rev > 0,

    Editing { slug: String, title: String, body: String, rev: u64 }
        -> Editing { body = new_body, rev = rev + 1, .. }
           on EditBody(new_body: String)
        -> Saving { attempt = 1, .. }
           on Save,

    Saving { slug: String, title: String, body: String, rev: u64, attempt: u32 }
        -> Editing { rev = rev + 1, .. } on SaveOk
        -> Saving { attempt = attempt + 1, .. } on RetrySave when attempt < 3
        -> Failed { reason = reason, .. } on SaveErr(reason: String),

    Failed { slug: String, reason: String }
        -> Idle on Reset,
}

invariant WikiDraft {
    Editing {
        rev > 0;
    }

    Saving {
        rev > 0;
        attempt >= 1;
        attempt <= 3;
    }

    Editing -> Editing on EditBody {
        next.rev == prev.rev + 1;
    }

    Saving -> Saving on RetrySave {
        next.attempt == prev.attempt + 1;
    }
}

system WikiWorkspace {
    draft: WikiDraft = Idle,
    sync: SyncState = Clean,

    atomic OpenDraft(slug: String, title: String, body: String, rev: u64) {
        require sync == Clean;
        draft: Idle -> Editing on Open(slug, title, body, rev);
    }

    atomic EditWikiBody(new_body: String) {
        require sync != Syncing;
        draft: Editing -> Editing on EditBody(new_body);
        sync: * -> Dirty on MarkDirty;
    }

    atomic StartSave {
        draft: Editing -> Saving on Save;
        sync: Dirty -> Syncing on BeginSync;
    }

    atomic RetryDraftSave {
        require sync == Syncing;
        draft: Saving -> Saving on RetrySave;
    }

    atomic CompleteSave {
        draft: Saving -> Editing on SaveOk;
        sync: Syncing -> Clean on SyncOk;
    }

    atomic FailSave(reason: String) {
        draft: Saving -> Failed on SaveErr(reason);
        sync: Syncing -> Dirty on SyncErr;
    }

    atomic ResetDraft {
        draft: Failed -> Idle on Reset;
        sync: * -> Clean on Discard;
    }
}

invariant WikiWorkspace {
    !(draft is Saving && sync == Clean);
    !(sync == Syncing && !(draft is Saving));
}
