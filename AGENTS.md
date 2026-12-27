# AGENTS.md

## 1. Mission and Scope
Flygraph is a single-executable (`flygraph`), append-only, event-sourced coordination ledger and CLI whose projected view is a typed, leased directed multigraph designed primarily for LLM agents. It stores data under `$CWD/.flygraph/`. The `--dir` flag overrides that directory. There is no SQLite, no UUID identity, no daemon, and no v1 shim.

This file holds rules only. It does not describe the code: read the Lean specifications for invariants and semantics, and read the source tree for the implementation.

---

## 2. Architecture and Layer Separation
Keep production source in a four-crate workspace DAG. Keep a flat layout inside each crate (no `utils.rs`, `helpers.rs`, or `common.rs`):

| Crate | Responsibility |
|---|---|
| `flygraph-spec` | Pure `std`, zero I/O. Owns `Op`, `Reject`, ids, tags, and the `R3` codec |
| `flygraph-store` | Pure framed, locked, crash-safe byte log. `FORMAT_VERSION = 2`. On `open`, truncate a torn trailing EOF frame |
| `flygraph-core` | `R1`/`R2` admission, strict replay that halts with `(expected_seq, reason)`, 12 ops, and deterministic observers such as `as_of` by `EventId` and `kinds_of`. Re-exports `flygraph-spec` types |
| `flygraph-cli` | Depends ONLY on `flygraph-core`. `[[bin]] name = "flygraph"`. Non-interactive. JSON stdout by default. Structured JSON stderr and fixed exit codes. Unix ms timestamps, with a test override in `clock.rs` |

`crates/flygraph-tests` is a dedicated test-only workspace member. Production crates MUST NEVER depend on it. It holds the Rust oracle, `codec_golden.rs`, and `tape.rs`.

Each production crate depends only on the public API of the crates below it (`flygraph-cli` -> `flygraph-core` -> `flygraph-store` -> `flygraph-spec`, and `flygraph-core` may also use `flygraph-spec` directly). Never bypass a lower crate's public boundary.

---

## 3. Workflow and Spec Lock
Build and verify one component at a time in strict order:

**Lean -> Oracle -> Test -> Source**

1. **Lean (Specification):** Pure core Lean 4 pinned by `spec/lean-toolchain` (`leanprover/lean4:v4.37.1`). State definitions and prove invariants first. Use bare `lean` and `leanchecker --fresh`. No Mathlib, no Lake, no `sorry`, no `admit`, and only the standard axioms (`propext`, `Classical.choice`, `Quot.sound`).
2. **Oracle:** Independent Rust transcription of the Lean model under `crates/flygraph-tests`, verified directly against Lean traces.
3. **Test:** Property-based and differential tests (`proptest` / fuzzing) comparing the system against the Lean traces and oracle through the public API.
4. **Source:** Production Rust implementation matching the verified specification and passing the test suite.

**Step 0 / read-only lock:** Once the specs are frozen, Lean specification files and the Rust oracle are **READ ONLY**. Propose required definitions and lemmas to the owner first, and edit them only after explicit owner approval.

---

## 4. Non-Negotiable Rules
- **Zero third-party production dependencies:** Production crate `[dependencies]` MUST remain `std`-only, plus path dependencies on workspace crates. Third-party crates (`proptest`, fuzzing harnesses) are allowed only in `[dev-dependencies]`.
- **No SQLite, no UUIDs, no daemon, no v1 shim:** Use an append-only event log with log-assigned integer IDs and no long-running background process.
- **Determinism and crash safety:** Identical event logs MUST produce identical state and output across platforms and runs. Acknowledged writes MUST survive process crashes without corrupting prior events.
- **Versioned format and strict replay:** Stored data MUST declare an explicit format version and fail cleanly on unsupported versions. Replay MUST halt on invalid events and report `(expected_seq, reason)` rather than skipping.
- **Strict test isolation:** Production source MUST NEVER `mod`, `include!`, `include_str!`, or otherwise import `crates/flygraph-tests` or the oracle. Tests MUST exercise the system through the public API rather than raw internal storage layout.
- **Safety and clarity:** Forbid `unsafe` code (`#![forbid(unsafe_code)]`) and ban `.unwrap()` and `.expect()` in production paths. Use well-defined, descriptive error types—never `anyhow`, `Box<dyn Error>`, or raw internal storage errors leaked across layer boundaries.
- **Zero comments:** Do not write comments of any kind in any file (no Rust `//`, `///`, `//!`, no Lean `--`, `/- -/`, no `#` in TOML, shell, YAML, Python, or `.gitignore`). Reasoning belongs in commit messages. Only the Cargo-generated header in `Cargo.lock` and `#!` script shebangs are exempt.
- **Minimal documentation:** Keep user-facing documentation (`README.md`) minimal, strictly in ASD-STE100 (Simplified Technical English), and limited to behavior verified by tests.
- **Targets:** Build as a single executable for macOS, Windows, Linux, and Linux MUSL on both `aarch64` and `x86_64`.
- **Small PRs and lightweight CI:** Keep PRs small, focused, and simple. Default `cargo test` and CI must stay lightweight; run heavy benchmarks and long fuzz campaigns locally. Pull requests run Linux CI. Pushes to `main` also run macOS and Windows. GitHub Release `published` builds the eight release targets.

---

## 5. Verification and Definition of Done
No step or PR is complete until every applicable check passes with zero errors or warnings:

```bash
python3 .github/zero_comments.py
cargo check --workspace --locked
cargo fmt --check
cargo clippy --workspace --locked --all-targets -- -D warnings -W clippy::unwrap_used -W clippy::expect_used -W clippy::cognitive_complexity
cargo test --workspace --locked
cargo deny check advisories bans licenses sources
```

- **Lean proofs:** All Lean spec and trace files compile cleanly on the `lean-toolchain` version with exit code 0, zero output, zero `sorry`, and standard axioms only. Confirm with bare `lean` and `leanchecker --fresh`.
- **Differential and property tests:** Oracle matches Lean traces; production source matches the oracle and Lean traces through the public API; committed `proptest-regressions/` files replay cleanly.
- **Formatting, lint, and complexity:** `cargo fmt --check` has zero diff; `clippy` passes with zero warnings and `cognitive-complexity-threshold = 10` in `clippy.toml`.
- **MSRV and targets:** Builds and passes tests on the pinned MSRV (`1.89.0`) and stable across supported platforms.
