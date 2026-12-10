# Chapter 1: Getting Started & Hello, Turnstile

## Installing `specc`

`specc` has zero external dependencies and compiles in under a second with any recent Rust toolchain (Rust 1.88+, edition 2024):

```bash
# Install directly from GitHub
cargo install --git https://github.com/zacharyfrederick/spec-lang

# Or build from a local clone
git clone https://github.com/zacharyfrederick/spec-lang.git
cd spec-lang && cargo install --path .

specc --version
# specc 0.1.0
```

Prebuilt binaries for macOS, Linux, and Windows are also available on [GitHub Releases](https://github.com/zacharyfrederick/spec-lang/releases). For `.spec` syntax highlighting in VS Code or Cursor, install the bundled extension in [`editors/vscode/`](https://github.com/zacharyfrederick/spec-lang/tree/main/editors/vscode).

---

## Hello, Turnstile!

Let's start with the smallest possible specification: a subway turnstile that starts `Locked`, unlocks when you insert a coin, and locks again when you push through.

Create a file named `turnstile.spec`:

```rust
enum Turnstile {
    Locked   -> Unlocked on Coin,
    Unlocked -> Locked   on Push,
}
```

### Anatomy of a State Machine

Every piece of those 4 lines has a specific meaning:

- **`enum Turnstile { ... }`** declares a state machine named `Turnstile`.
- **The first variant (`Locked`) is implicitly the initial state.**
- **`Locked -> Unlocked on Coin,`** declares a legal transition: when in `Locked`, receiving event `Coin` allows moving to `Unlocked`.
- **Events (`Coin`, `Push`) don't need to be declared separately**—`specc` collects every `on <Event>` name automatically into a generated `TurnstileEvent` enum.
- **Each state declaration ends with a comma (`,`).**

Check your spec with `specc check`:

```bash
specc check turnstile.spec
# ok: turnstile.spec (1 items, 0 imported modules)
```

---

## Adding an Error State (and Letting `specc check` Catch a Bug)

Real turnstiles jam. Suppose we add a `Broken` state that carries a `reason` string (called a **state payload**, written `{ field: Type }`) and recovers via `Repair`:

```rust
enum Turnstile {
    Locked   -> Unlocked on Coin,
    Unlocked -> Locked   on Push,
    Broken { reason: String } -> Locked on Repair,
}
```

Run `specc check`:

```bash
specc check turnstile.spec
# error [turnstile.spec]: 4:5: Unreachable state 'Turnstile::Broken' (cannot be reached from initial state 'Locked')
```

`specc check` caught a real oversight: we declared `Broken`, but **nothing can transition into it** yet!

We can either add `-> Broken on Jam` to each state individually, or use the **wildcard transition** `* -> Target on Event`—which applies to every non-terminal state (never to `Broken` itself, and never to permanent end states, which we'll cover in Chapter 3):

```rust
enum Turnstile {
    Locked   -> Unlocked on Coin,
    Unlocked -> Locked   on Push,
    Broken { reason: String } -> Locked on Repair,

    * -> Broken on Jam,
}
```

Now `specc check turnstile.spec` passes:

```bash
specc check turnstile.spec
# ok: turnstile.spec (1 items, 0 imported modules)
```

---

## Compiling & Why `transition` Takes `next`

Run `specc build turnstile.spec` (with no `-o` flag, it prints the generated Rust to stdout):

```bash
specc build turnstile.spec
```

Here is the core Rust API `specc` generates for `Turnstile`:

```rust
pub enum Turnstile {
    Locked,
    Unlocked,
    Broken { reason: String },
}

pub enum TurnstileEvent {
    Coin,
    Jam,
    Push,
    Repair,
}

impl Turnstile {
    pub fn state_name(&self) -> &'static str { ... }
    pub fn is_terminal(&self) -> bool { ... }
    pub fn transition(self, event: TurnstileEvent, next: Self) -> Result<Self, TransitionError> { ... }
}
```

### Wait—why does `transition(self, event, next)` take `next`?

If you're used to state machines that *compute* the next state internally, this signature may surprise you at first.

In `spec-lang`, states can carry rich payloads (like `Broken { reason: String }` or `Long { entry: f64, quantity: u64, stop: f64 }`) whose values come from your application or an external API. Rather than forcing you to write payload-construction logic inside `.spec`, **`transition(self, event, next)` acts as a strict guardrail**:

1. Your Rust code proposes the `next` state (with its payload).
2. `transition` **consumes `self`** (so you can't accidentally reuse the old state), verifies that `(self, event, next)` is a legal edge in your spec, checks every guard and invariant, and returns `Ok(next)` or `Err(TransitionError)`.

Finally, run `specc test`—which compiles `turnstile.spec` to a temporary `.rs` file and runs `rustc --test` on its built-in smoke tests to confirm the generated Rust compiles cleanly:

```bash
specc test turnstile.spec
# test ok: turnstile.spec
# all 1 spec(s) compiled and passed
```

Next, let's build a real Cargo project step by step in [Chapter 2: Building a Vending Machine →](02_tutorial_vending_machine.md).
