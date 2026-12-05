# Chapter 8: Future Work & Horizons

Everything in Chapters 1–7 is implemented and tested in `specc` today. This chapter outlines the natural next directions for `spec-lang`—all following the same core principle: **keep the human-reviewed spec small and formal, and box complex implementation details behind verified boundaries**.

> **Note:** The syntax in this chapter is exploratory design for future versions, not yet implemented in v1 `specc`.

---

## 1. Per-Key Serialization & Orchestration (`serialized`, `rule`, `after`)

- **`serialized` boundaries:** Declare per-key actor/queue serialization on a `Map` (for example, serializing all transitions per `symbol` or `campaign_id` while letting different keys run concurrently). This informs both the generated Rust driver and `specc verify`.
- **Cross-machine `rule`s & durable timers (`after 30s`):** Express reactive coordination between machines (`kill_switch enters Tripped => cancel_working_orders;`) and durable deadlines backed by an async runtime.

---

## 2. Persistence, Migrations & Deterministic Replay (`@persist`)

Because every state change flows through generated `.transition(...)` and `atomic` methods, `specc` can generate operational plumbing automatically:

- **Durable snapshots:** Persist state machines directly to SQLite or PostgreSQL.
- **Event-log replay:** Record every `(prev_state, event, next_state)` tuple so any production bug can be replayed deterministically offline.
- **First-class state migrations (`v1 -> v2`):** Explicitly specify how in-flight persisted states migrate when you split or rename an enum variant.

---

## 3. Multi-Tier Topology (`@server`, `@client`, `@replicate`)

For full-stack applications, execution location and authority can be first-class annotations:

- `@server @persist` — authoritative backend state.
- `@replicate(client, readonly)` — server-owned state synced to clients (making direct client mutation a compile error).
- Exhaustive `@client view` projections — adding a new state to a backend `enum` immediately flags every frontend view that doesn't handle it.

---

## 4. Automated Hole Synthesis (`specc fill`)

The self-hosting compiler spec in [`docs/compiler.spec`](../../compiler.spec) describes a bounded LLM synthesis loop (`HoleJob`) for filling `todo!()` methods in `src/holes.rs`:

1. Extract the hole's signature, allowed I/O (`fn` vs. `effect` vs. `async effect`), and relevant IR slice.
2. Generate a candidate body inside `src/holes.rs` (physically unable to touch `src/gen_spec.rs`).
3. Run `cargo test`; feed compiler or invariant errors back up to `MAX_ATTEMPTS`, then escalate to `NeedsHuman` if unresolved.

---

## 5. Vectorized & GPU Kernels (`kernel` Differential Oracles)

State machines handle **control flow**; a small declarative `kernel` subset applies the exact same paradigm to **data-parallel inner loops** (CPU SIMD, CUDA, Triton, or Metal/WGSL).

Just four pure array combinators—`map`, `reduce`, `scan`, and `stencil`—cover most numerical and GPU workloads without raw thread indexing or pointer aliasing:

```rust
kernel matmul<M, K, N>(
    a: Tensor<f32, [M, K]>,
    b: Tensor<f32, [K, N]>,
) -> Tensor<f32, [M, N]> {
    // 1-line mathematical truth (compiled to a slow, obviously-correct CPU oracle)
    out[i, j] = sum(k in 0..K => a[i, k] * b[k, j]);
} implement(cuda, tol = 1e-5);
```

- **Humans review 1 line of math** and static shape bounds (`Tensor<f32, [M, K]>`).
- **`specc` generates a CPU reference oracle** and differential test suite.
- **An LLM or autotuner writes the fast tiled CUDA / Triton / AVX-512 kernel** inside the `implement;` hole, verified against the CPU oracle within `tol`.

---

## 6. Spec-First ML & Custom Layers

Combining `enum` lifecycles with `kernel` differential oracles yields a clean specification layer that compiles *down* to PyTorch, Triton, or Rust (`burn`/`candle`)—keeping the existing GPU/autograd ecosystem while eliminating the most common ML bugs:

- **Static named tensor shapes & dtypes** (`Tensor<bf16, [B, T, H * Dh]>`), catching axis/broadcast errors at `specc check` time instead of hours into a training run.
- **Explicit `TrainStep` state machines** (`Ready -> Forward -> Backward -> Stepping -> Evaluating -> Checkpointing`), making forgotten `model.eval()`, `no_grad()`, or `zero_grad()` calls impossible.
- **Verified custom layers/ops:** Define a custom op (RMSNorm, SwiGLU, RoPE, or a custom time-series layer) in a few lines of `kernel` math, and automatically verify LLM-written fused Triton/CUDA forward **and backward** passes against both the CPU oracle and finite-difference gradient checks (`|analytic_grad - finite_diff| < 1e-4`).

---

[← Back to Summary](SUMMARY.md) · [Appendix: The Math & Type Theory →](appendix_math.md)
