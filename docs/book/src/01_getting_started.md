# Chapter 1: Getting Started & Hello, Turnstile

## Installing `specc`

`specc` has zero external dependencies and compiles in under a second with any recent Rust toolchain (edition 2024):

```bash
cd spec-lang
cargo install --path .
specc --version
# specc 0.1.0
```

---

## Hello, Turnstile!

Let's start with the smallest possible program: a subway turnstile that starts `Locked`, unlocks when you insert a coin, and locks again when you push through.

Create `turnstile.spec`:

```rust
enum Turnstile {
    Locked   -> Unlocked on Coin,
    Unlocked -> Locked   on Push,
}
```

Check it:

```bash
specc check turnstile.spec
# ok: turnstile.spec (1 items, 0 imported modules)
```

---

## Adding an Error State (and Letting `specc check` Catch a Bug)

Real turnstiles jam. Suppose we add a `Broken` state that recovers via `Repair`:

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

We can either wire `-> Broken on Jam` onto each state individually, or use the **wildcard transition** `* -> Target on Event`—which applies to every non-terminal state (never to `Broken` itself, and never to terminal `-> !` states):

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

## Compiling & Testing

Compile `turnstile.spec` to Rust and inspect what `specc` generates:

```bash
specc build turnstile.spec
```

You'll see clean, idiomatic Rust:
- `pub enum Turnstile { Locked, Unlocked, Broken { reason: String } }`
- `pub enum TurnstileEvent { Coin, Jam, Push, Repair }`
- `pub fn transition(self, event: TurnstileEvent, next: Self) -> Result<Self, TransitionError>`

Verify it compiles and passes tests in one command:

```bash
specc test turnstile.spec
# test ok: turnstile.spec
# all 1 spec(s) compiled and passed
```

Notice what just happened: **6 lines of spec** gave you a checked state graph, wildcard fault transitions, exhaustive Rust enums, and a consuming `transition` function that rejects illegal edges (like `Locked --Push--> Unlocked`).

Next, let's build a real interactive Rust project step by step in [Chapter 2: Building a Vending Machine →](02_tutorial_vending_machine.md).
