# jarvis-cogwitness: JARVIS-0 J0/J1 headless witness

A deterministic replay of Jarvis as a consumer of the existing LG-COG-001 seam (`lance-graph-flow` over DT64 and thought-git). It resolves natively first and recruits a proposer only for unresolved novelty; a proposal is judged, never obeyed.

**The proposer is a deterministic MOCK.** These results are not evidence of real LLM behaviour, token savings or attention parity.

This crate is a standalone workspace: lance-graph floats on `main` (EXO-171) and needs rustc ≥ 1.99. It is not a member of `jarvis-rs`, and its `Cargo.lock` is not committed.

```bash
cd jarvis-rs/crates/jarvis-cogwitness
cargo +1.100.1 test
cargo +1.100.1 run --release --example economics
cargo +1.100.1 run --features report --example living_frame -- --out /tmp/living-frame
```

Results, gaps and gates: [`docs/jarvis-0/`](../../../docs/jarvis-0/README.md).
