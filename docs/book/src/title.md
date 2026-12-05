# Introduction

Welcome to *The `spec-lang` Book*!

## What Is `spec-lang`?

`spec-lang` is a small, Rust-like **specification language** and compiler (`specc`) for describing how a software system behaves—its legal states, allowed transitions, rules that must never break, and external I/O boundaries—without drowning in implementation syntax.

It is **not** a general-purpose programming language. You don't write SQL queries, HTTP parsers, math libraries, or UI layouts in `spec-lang`. Instead, `specc` checks your specification and compiles it into **standalone Rust** (default) or **Python 3.11+** (`--target python`) that enforces your design at compile time and runtime.

---

## Why Does It Exist?

Software gets hard when the behavior that actually matters—what states are valid, what happens when a network call fails halfway through, what rules must never break—gets buried across thousands of lines of `if` statements.

Consider a typical class in a general-purpose language:

```rust
// "Boolean soup": 4 flags = 16 combinations, most of them illegal
struct Session {
    is_logged_in: bool,
    is_locked: bool,
    is_expired: bool,
    failed_attempts: u8,
    user_id: Option<String>, // What if is_logged_in == true and user_id == None?
}
```

Now compare that to the same lifecycle in `spec-lang`:

```rust
enum Session {
    Anonymous { failed_attempts: u8 }
        -> Authenticated on LoginSuccess
        -> Locked on TooManyAttempts,

    Authenticated { user_id: String }
        -> Anonymous on Logout
        -> Expired on Timeout,

    Expired -> Authenticated on LoginSuccess,
    Locked  -> Anonymous on Unlock,
}
```

In 10 lines, illegal combinations (like "logged in *and* locked" or "logged in with no `user_id`") simply **cannot exist**.

### Staying Aligned with AI Coding Agents

You don't even have to write every `.spec` by hand. In AI-assisted development, the hard part isn't typing code — it's **reviewing thousands of lines of generated code and keeping the agent aligned on your rules across sessions**.

`spec-lang` acts as an **executable contract between you and the LLM**:

1. **Let the LLM draft the `.spec` first** (usually 50–200 lines).
2. **Review and refine the `.spec` in minutes** — every state, legal transition, invariant, and side-effect boundary is visible on one screen, so you and the LLM are 100% aligned before implementation begins.
3. **`specc` locks in your agreement** — illegal states won't compile, invariants are checked on every transition, and leaf implementation code lives in a separate file (`src/holes.rs` or `holes.py`) that cannot bypass the state machine.
4. **The LLM fills in the typed `implement;` holes** — and any future session can read one compact `.spec` file to immediately recover the exact laws of the system without re-reading the entire codebase.

*(If you're curious about the type theory and formal-methods foundations behind this—sum types, induction, decidability, and affine ownership—see the [Appendix](appendix_math.md).)*

---

## What You Will Learn

- **Chapters 1–2 (Getting Started):** Install `specc`, learn the core syntax token by token with a 4-line turnstile, and build a complete Cargo-backed **Vending Machine** project.
- **Chapters 3–5 (Core Language):** Master data types, terminal states, generic machines, multi-machine `system`s, static model checking (`specc verify`), `atomic` coordination, and collection invariants.
- **Chapters 6–7 (Building Real Systems):** Reuse the embedded standard library (`std::*`), split specs across files, and walk through a real multi-file trading system.

Ready? Head to [Chapter 1: Getting Started & Hello, Turnstile →](01_getting_started.md).
