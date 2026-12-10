# Chapter 8: Future Work & Horizons

Everything in Chapters 1–7 is implemented and tested in `specc` today. This chapter outlines the natural next directions for `spec-lang`—all following the same design principles: **keep the human-reviewed spec small and formal, prefer plain keywords and dedicated blocks over `@decorator` soup, and box complex implementation details behind verified boundaries**.

> **Note:** The syntax in this chapter is exploratory design for future versions, not yet implemented in v1 `specc`.

---

## 1. Distributed Systems Verification (`durable`, `verify`, `eventually`)

Multi-node protocols fail in rare interleavings—dropped/duplicated packets, GC pauses, node crashes, and split-brain partitions—that unit tests almost never catch. Four small additions let `specc verify` prove cluster-wide safety and progress:

- **Crash-recovery durability (`durable` vs. `volatile`):** Mark fields that survive node crashes vs. in-memory fields wiped on restart—catching classic bugs like forgetting to fsync a Raft term or fencing token before replying.
- **Fault-model blocks (`verify`):** Keep fault injection and cluster bounds out of the domain `system` in a dedicated `verify` block (with symmetry reduction across identical nodes).
- **Liveness properties (`eventually`):** A peer block to `invariant`—checking not just that bad states never happen (safety), but that good states are eventually reached under fair delivery (progress).

```rust
system RaftNode {
    durable term: u64,
    durable voted_for: Option<NodeId>,
    volatile commit_index: u64,
}

verify Cluster {
    nodes: 3;
    network: drop | duplicate | reorder | partition;
    crashes: enabled;
}

eventually Cluster {
    forall req in requests { req is Committed || req is Aborted };
}
```

---

## 2. Per-Key Serialization & Orchestration (`serialized`, `rule`, `after`)

- **`serialized` boundaries:** Declare per-key actor/queue serialization on a `Map` (for example, serializing all transitions per `symbol` or `campaign_id` while letting different keys run concurrently). This informs both the generated driver and `specc verify`.
- **Cross-machine `rule`s & durable timers (`after 30s`):** Express reactive coordination between machines (`kill_switch enters Tripped => cancel_working_orders;`) and durable deadlines backed by an async runtime.

---

## 3. Persistence, Migrations & Deterministic Replay

Because every state change flows through generated `.transition(...)` and `atomic` methods, `specc` can generate operational plumbing automatically for `durable` fields:

- **Durable snapshots:** Persist state machines directly to SQLite or PostgreSQL.
- **Event-log replay:** Record every `(prev_state, event, next_state)` tuple so any production bug can be replayed deterministically offline.
- **First-class state migrations (`v1 -> v2`):** Explicitly specify how in-flight persisted states migrate when you split or rename an enum variant.

---

## 4. Multi-Tier Topology (`topology` Blocks)

For full-stack applications, execution location and authority can be declared in a dedicated `topology` block rather than piling `@server`/`@client` decorators onto domain types:

```rust
topology TradingApp {
    server:   positions, broker;
    client:   selected_ticker, preferences;
    readonly: quotes -> client; // clients can never mutate authoritative server state
}
```

Combined with exhaustive frontend `view` matches, adding a new state to a backend `enum` immediately flags every client view that doesn't handle it.

---

## 5. Automated Hole Synthesis (`specc fill`)

The self-hosting compiler spec in [`docs/compiler.spec`](https://github.com/zacharyfrederick/spec-lang/blob/main/docs/compiler.spec) describes a bounded LLM synthesis loop (`HoleJob`) for filling `todo!()` methods in `src/holes.rs` or `holes.py`:

1. Extract the hole's signature, allowed I/O (`fn` vs. `effect` vs. `async effect`), and relevant IR slice.
2. Generate a candidate body inside the holes file (physically unable to touch generated code).
3. Run the test suite; feed compiler or invariant errors back up to `MAX_ATTEMPTS`, then escalate to `NeedsHuman` if unresolved.

---

## 6. Vectorized & GPU Kernels (`kernel` Differential Oracles)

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

## 7. Spec-First ML & Custom Layers

Combining `enum` lifecycles with `kernel` differential oracles yields a clean specification layer that compiles *down* to PyTorch, Triton, or Rust (`burn`/`candle`)—keeping the existing GPU/autograd ecosystem while eliminating the most common ML bugs:

- **Static named tensor shapes & dtypes** (`Tensor<bf16, [B, T, H * Dh]>`), catching axis/broadcast errors at `specc check` time instead of hours into a training run.
- **Explicit `TrainStep` state machines** (`Ready -> Forward -> Backward -> Stepping -> Evaluating -> Checkpointing`), making forgotten `model.eval()`, `no_grad()`, or `zero_grad()` calls impossible.
- **Verified custom layers/ops:** Define a custom op (RMSNorm, SwiGLU, RoPE, or a custom time-series layer) in a few lines of `kernel` math, and automatically verify LLM-written fused Triton/CUDA forward **and backward** passes against both the CPU oracle and finite-difference gradient checks (`|analytic_grad - finite_diff| < 1e-4`).

---

[← Back to Summary](SUMMARY.md) · [Appendix: The Math & Type Theory →](appendix_math.md)
