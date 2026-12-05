// Authentication session with bounded failed-attempt lockout.

type Credentials {
    username: String,
    password_hash: String,
}

enum Session {
    Anonymous { failed_attempts: u8 }
        -> Authenticated on LoginSuccess
        -> Anonymous on LoginFailure when failed_attempts < 4
        -> Locked on LoginFailure when failed_attempts >= 4,

    Authenticated { user_id: String, expires_at: u64 }
        -> Anonymous on Logout
        -> Expired on TokenExpired,

    Expired { user_id: String }
        -> Authenticated on RefreshSuccess
        -> Anonymous on Reset,

    Locked { reason: String }
        -> Anonymous on AdminUnlock,
}

system AuthGate {
    session: Session,
}

invariant Session {
    Authenticated {
        expires_at > 0;
    }

    Anonymous -> Anonymous {
        next.failed_attempts == prev.failed_attempts + 1;
    }
}

fn verify_credentials(creds: Credentials) -> Result<String, String> implement;
effect audit_log(event: String, user_id: String) -> Result<(), String> implement;
