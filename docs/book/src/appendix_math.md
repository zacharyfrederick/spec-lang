# Appendix: Why This Works (The Math & Type Theory)

The design of `spec-lang` rests on five concrete properties from type theory and formal methods:

1. **Sum types collapse exponential state spaces:**
   In imperative code, state is stored as a Cartesian product of fields and flags (`|S| = ∏ |Tᵢ|`). Ten booleans create 2¹⁰ = 1,024 possible states, even if only 8 are legal. In `spec-lang`, a state machine is a disjoint union (`|S| = ∑ |Vᵢ|`)—fields only exist in the states where they apply, so illegal combinations have cardinality **zero**.
2. **Inductive invariants:**
   Checking an invariant on the initial state (`System::new()`) and on every legal transition (`transition()` / `atomic`) is mathematical induction over execution traces. Base case + inductive step guarantees no reachable state can ever violate the invariant.
3. **Decidable verification (working around Rice's Theorem):**
   For arbitrary Turing-complete code, no compiler can decide in general whether an invariant holds. Separating a **finite control plane** (`enum` + `system` + `atomic`) from **Turing-complete leaf holes** (`implement;`) turns the control plane into a finite transition system where safety and deadlock-freedom are decidable via exhaustive graph search (`specc verify`).
4. **Affine ownership:**
   Compiling transitions to `fn transition(self, event, next)` uses Rust's affine type system (each value is consumed at most once). Once a state transitions, the old value is moved and gone—preventing stale handles and double-actions at compile time.
5. **Pure transitions + effect isolation:**
   Keeping all I/O behind `trait Holes` makes the core transition function pure and deterministic: `(State, Event) -> Result<NextState, TransitionError>`. That gives you exact event-log replay and prevents LLM-written hole code from mutating state it wasn't passed.
6. **Information compression & Minimum Description Length (intelligence as compression):**
   In information theory (Kolmogorov complexity, Solomonoff induction, and the Minimum Description Length principle), understanding a system is equivalent to finding the **shortest exact description** that still captures all of its behavior.
   - **Prose PRDs** are *lossy* compression—short enough to read, but ambiguous about edge cases and illegal states.
   - **Raw imperative codebases** are *uncompressed*—exact, but diluted across thousands of lines of boilerplate until neither human working memory nor an LLM's attention can hold the whole system without drift.
   - **`spec-lang` is lossless compression of the control plane:** Compressing a 3,500-line state engine into a ~150-line formal spec maximizes information density without semantic loss—so both humans and LLMs can reason over the entire architecture at once.
