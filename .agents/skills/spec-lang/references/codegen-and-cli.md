# `specc` CLI & Generated Code API Reference

## CLI Commands

```bash
specc check <file.spec | dir>...
specc verify <file.spec | dir>...
specc build <file.spec> [--target rust|python] [--serde] [--reactive leptos [--reactive-cfg <cfg>]] \
  [--external-std <path>] [--external-mod <name>=<path>]... \
  [--only-types | --only-system <Name>...] [-o <out>] [--check] [--holes <file>] [--force]
specc inspect <file.spec> [--json]
specc test [--target rust|python] <file.spec | dir>...
specc new <project-dir>
specc std [resilience | sync | flow | net | ops | ui]
specc std emit [--serde] [-o <out>] [--check]
```

### Key Flags & Behaviors
- `specc check` / `verify` / `test` accept one or more `.spec` files or directories (non-recursive scan for `*.spec`).
- `specc build --serde` derives `serde::Serialize` / `serde::Deserialize` on generated Rust types, enums, events, systems, and metadata (`--target rust` only).
- `specc std emit [--serde] [--check] -o <file>` emits one shared Rust file for all embedded `std::*` modules + runtime types. Pass `--external-std <rust_path>` and repeatable `--external-mod <name>=<rust_path>` to `specc build` to deduplicate shared modules across specs (folded into `spec-hash`).
- `specc build --only-types` (Rust only) emits only domain types, aliases, wire enums, pure `fn` helpers, and required imports. `specc build --only-system <Name>` (repeatable, Rust only) emits root types, pure helpers, `Holes`, and only the selected system(s) + their referenced FSMs (folded into `spec-hash`).
- `specc build --reactive leptos [--reactive-cfg <cfg>]` generates Leptos reactive stores alongside FSMs/systems (`--target rust` only).
- `specc build --check <file.spec> -o <generated>` verifies both:
  1. `body-hash` matches the body below the 3-line `@generated` header (detects manual edits).
  2. `spec-hash` matches the current `.spec` + all transitively imported modules (detects stale builds).
- `specc build --holes <file>` scaffolds `AppHoles` implementing `Holes`; skips if `<file>` already exists unless `--force` is passed.
- `specc inspect <file.spec> --json` emits reachable `spec_hash`, `type_aliases`, `type_unions`, `types`, `machines`, `systems`, `invariants`, `pure_fns`, and `holes` as JSON.
- `specc new <dir>` creates a ready-to-run Rust 2024 Cargo crate with `app.spec`, `CLAUDE.md`, `src/gen_spec.rs`, `src/holes.rs`, and `src/main.rs`.

---

## Generated Rust API (`--target rust`)

### Shared Preamble
- `pub const SPEC_HASH: &str` — deterministic 16-hex hash of the spec + imported modules.
- `pub enum TransitionError`:
  - `InvalidTransition { from: &'static str, event: &'static str, to: &'static str }`
  - `GuardFailed(&'static str)`
  - `InvariantViolation(&'static str)`
  - Implements `Display` and `std::error::Error`.
- Reflection & audit structs: `StateMeta`, `TransitionMeta`, `MachineMeta`, `TransitionRecord { machine, from, event, to, spec_hash }`.
- Type mappings: `Map<K, V>` -> `BTreeMap<K, V>`, `Set<T>` -> `BTreeSet<T>`.

### Per `enum` (`MyMachine`)
- `pub enum MyMachine` (plus generics if declared)
- `pub enum MyMachineEvent` (copyable unit enum with `pub fn name(self) -> &'static str`)
- `MyMachine::META: MachineMeta` and `MyMachine::meta() -> &'static MachineMeta`
- `pub fn state_name(&self) -> &'static str`
- `pub fn is_terminal(&self) -> bool`
- `pub fn transition(self, event: MyMachineEvent, next: Self) -> Result<Self, TransitionError>`
- `pub fn transition_audited(self, event: MyMachineEvent, next: Self) -> Result<(Self, TransitionRecord), TransitionError>`
- For computed transitions (`-> Target { field = expr, .. } on Ev(arg: T)`): generated 1-line `pub fn ev(self, arg: T) -> Result<Self, TransitionError>` (and `ev_audited`) methods.
- Closed value enums with `#[wire(...)]` also emit `ALL`, `as_str()`, `AsRef<str>`, `Display`, `FromStr`, and `--serde` `#[serde(rename = "...")]`.

### Per `system` (`MySystem`)
- `pub struct MySystem { pub <field>: <Type>, ... }`
- `MySystem::new(<fields without unit initializers>) -> Result<Self, TransitionError>` (calls `check_invariants()?`)
- `pub fn check_invariants(&self) -> Result<(), TransitionError>`
- Per `atomic ActionName`: `pub fn action_name(&mut self [, next_<field>: <FieldType>, ...]) -> Result<(), TransitionError>`
  - Only steps targeting **payload** variants take a `next_<field>` argument; unit targets are constructed automatically.
  - Evaluates `require` preconditions (`GuardFailed`), transitions a cloned `candidate`, checks `candidate.check_invariants()?`, then commits `*self = candidate`.

### Holes Traits
- `pub trait Holes` — all declared `implement;` holes (all methods `&self`, synchronous signature).
- Category-split traits emitted whenever non-empty:
  - `pub trait PureHoles` — `fn ... implement;`
  - `pub trait EffectHoles` — synchronous `effect ... implement;`
  - `pub trait AsyncHoles` — `async effect ... implement;` (native Rust 2024 `async fn` with `#[allow(async_fn_in_trait)]`).

---

## Generated Python 3.11+ API (`--target python`)

### Shared Preamble & Type Mappings
- `SPEC_HASH: str`
- `class TransitionError(ValueError): pass`
- Type mappings:
  - integers -> `int`, floats -> `float`, `String` -> `str`, `bool` -> `bool`, `()` -> `None`
  - `Vec<T>` -> `list[T]`, `Map<K, V>` -> `dict[K, V]`, `Set<T>` -> `set[T]`
  - `Option<T>` -> `T | None`, `Result<T, E>` -> `T | E`
- Domain `type` records compile to `@dataclass(frozen=True, slots=True)`.
- Closed `type Name = A | B;` unions compile to `class Name(str, Enum)`.

### Per `enum` (`MyMachine`)
- `class MyMachineEvent(str, Enum)` with `SCREAMING_SNAKE_CASE` members (e.g., `RaiseStop` -> `RAISE_STOP = "RaiseStop"`).
- One `@dataclass(frozen=True, slots=True)` per variant named `<Enum><Variant>` (e.g., `PositionFlat`, `PositionLong`).
- Union alias: `MyMachine = Union[MyMachineStateA, MyMachineStateB, ...]`.
- Functions (snake_case `<enum>`):
  - `my_machine_state_name(state: MyMachine) -> str`
  - `my_machine_is_terminal(state: MyMachine) -> bool`
  - `transition_my_machine(prev: MyMachine, event: MyMachineEvent, next: MyMachine) -> MyMachine` (raises `TransitionError`).

### Per `system` (`MySystem`)
- `@dataclass class MySystem`
- `MySystem.new(<fields without unit initializers>) -> MySystem` (calls `check_invariants()`)
- `sys.check_invariants() -> None` (raises `TransitionError`)
- Per `atomic ActionName`: `sys.action_name([next_<field>, ...]) -> None` (clones via `dataclasses.replace(self)`, validates transitions + `check_invariants()`, then writes back fields).

### Holes Protocols
- `class Holes(Protocol)` — all holes (`async def` for `async effect`, `def` for `fn`/`effect`).
- Category-split protocols emitted whenever non-empty: `PureHoles(Protocol)`, `EffectHoles(Protocol)`, `AsyncHoles(Protocol)`.
