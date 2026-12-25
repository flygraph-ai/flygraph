# AGENTS.md

## 1. Mission and Scope
Flygraph is a single-executable, append-only, event-sourced graph database and CLI designed primarily for LLM agents. It stores data under `$CWD/.flygraph/` with no long-running background process.

This file holds rules only. It does not describe the code: read the Lean specifications for invariants and semantics, and read the source tree for the implementation.

---

## 2. Architecture and Layer Separation
Keep production source cleanly separated into three layers, with a flat layout inside each layer (no `utils.rs`, `helpers.rs`, or `common.rs`):

| Layer | Responsibility |
|---|---|
| `store` | Append-only file storage under `$CWD/.flygraph/`, versioned on-disk format, crash-safe writes, strict replay (halt on invalid events and report position), log-assigned integer IDs, and invariants that must hold for every event |
| `core` | Closed graph algebra supporting arbitrary agent-defined graphs, common functions, and deterministic observers; any index or derived view must be fully rebuildable from the event log alone |
| `cli` | Non-interactive, agent-first command-line interface producing a single executable, defaulting to JSON output with consistent exit codes and descriptive structured errors |

Each layer depends only on the public API of the layer below it (`cli -> core -> store`). Never bypass a lower layer's public boundary.

---

## 3. Workflow and Spec Lock
Build and verify one component at a time in strict order:

**Lean -> Oracle -> Test -> Source**

1. **Lean (Specification):** Pure core Lean 4 pinned by `lean-toolchain`. State definitions and prove invariants first. No Mathlib, no Lake, no `sorry`, no `admit`, and only the standard axioms (`propext`, `Classical.choice`, `Quot.sound`).
2. **Oracle:** Independent Rust transcription of the Lean model under `tests/`, verified directly against Lean traces.
3. **Test:** Property-based and differential tests (`proptest` / fuzzing) comparing the system against the Lean traces and oracle through the public API.
4. **Source:** Production Rust implementation matching the verified specification and passing the test suite.

**Read-only lock:** Once locked, Lean specification files and the Rust oracle are **READ ONLY**. Propose required definitions and lemmas to the owner first, and edit them only after explicit owner approval.

---

## 4. Non-Negotiable Rules
- **Zero third-party production dependencies:** Production `[dependencies]` MUST remain empty (`std`-only). Third-party crates (`proptest`, fuzzing harnesses) are allowed only in `[dev-dependencies]`.
- **No SQLite, no UUIDs, no daemon:** Use an append-only event log with log-assigned integer IDs and no long-running background process.
- **Determinism and crash safety:** Identical event logs MUST produce identical state and output across platforms and runs. Acknowledged writes MUST survive process crashes without corrupting prior events.
- **Versioned format and strict replay:** Stored data MUST declare an explicit format version and fail cleanly on unsupported versions. Replay MUST halt on invalid events and report the position rather than skipping.
- **Strict test isolation:** Production source MUST NEVER `mod`, `include!`, `include_str!`, or otherwise import `tests/` or the oracle. Tests MUST exercise the system through the public API rather than raw internal storage layout.
- **Safety and clarity:** Forbid `unsafe` code (`#![forbid(unsafe_code)]`) and ban `.unwrap()` and `.expect()` in production paths. Use well-defined, descriptive error types—never `anyhow`, `Box<dyn Error>`, or raw internal storage errors leaked across layer boundaries.
- **Zero comments:** Do not write comments of any kind in any file (no Rust `//`, `///`, `//!`, no Lean `--`, `/- -/`, no `#` in TOML, shell, or `.gitignore`). Reasoning belongs in commit messages. Only the Cargo-generated header in `Cargo.lock` and `#!` script shebangs are exempt.
- **Minimal documentation:** Keep user-facing documentation (`README.md`) minimal, strictly in ASD-STE100 (Simplified Technical English), and limited to behavior verified by tests.
- **Targets:** Build as a single executable for macOS, Windows, Linux, and Linux MUSL on both `aarch64` and `x86_64`.
- **Small PRs and lightweight CI:** Keep PRs small, focused, and simple. Default `cargo test` and CI must stay lightweight; run heavy benchmarks and long fuzz campaigns locally.

---

## 5. Verification and Definition of Done
No step or PR is complete until every applicable check passes with zero errors or warnings:

```bash
python3 .github/zero_comments.py
cargo check --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings -W clippy::unwrap_used -W clippy::expect_used -W clippy::cognitive_complexity
cargo test --locked
cargo deny check advisories bans licenses sources
```

- **Lean proofs:** All Lean spec and trace files compile cleanly on the `lean-toolchain` version with exit code 0, zero output, zero `sorry`, and standard axioms only.
- **Differential and property tests:** Oracle matches Lean traces; production source matches the oracle and Lean traces through the public API; committed `proptest-regressions/` files replay cleanly.
- **Formatting, lint, and complexity:** `cargo fmt --check` has zero diff; `clippy` passes with zero warnings and `cognitive-complexity-threshold = 10` in `clippy.toml`.
- **MSRV and targets:** Builds and passes tests on the pinned MSRV and stable across supported platforms.