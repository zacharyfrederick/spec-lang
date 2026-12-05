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

Now let's break it on purpose to see what `specc check` catches. Add a typo (`Unlokced`) or an unreachable state (`Broken`):

```rust
enum Turnstile {
    Locked   -> Unlocked on Coin,
    Unlocked -> Locked   on Push,
    Broken   -> Locked   on Repair,
}
```

```bash
specc check turnstile.spec
# error [turnstile.spec]: 4:5: Unreachable state 'Turnstile::Broken' (cannot be reached from initial state 'Locked')
```

Remove `Broken`, then compile `turnstile.spec` to Rust and inspect what `specc` generates:

```bash
specc build turnstile.spec
```

You'll see clean, idiomatic Rust:
- `pub enum Turnstile { Locked, Unlocked }`
- `pub enum TurnstileEvent { Coin, Push }`
- `pub fn transition(self, event: TurnstileEvent, next: Self) -> Result<Self, TransitionError>`

And you can verify it compiles and passes tests with a single command:

```bash
specc test turnstile.spec
# test ok: turnstile.spec
# all 1 spec(s) compiled and passed
```

Notice what just happened: **3 lines of spec** gave you a checked state graph, exhaustive Rust enums, and a consuming `transition` function that rejects illegal edges (like `Locked --Push--> Unlocked`).

Next, let's build a real interactive Rust project step by step in [Chapter 2: Building a Vending Machine →](02_tutorial_vending_machine.md).
