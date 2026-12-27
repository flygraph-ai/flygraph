# flygraph benchmarks

This note records practical engineering baselines for runtime scaling and Lean proof-check time.

The numbers below are wall-clock measurements from one machine. They are a regeneration target, not a service-level claim.

Issue `#81` will append a post-fix comparison table. That later table must use the same harness and the same sizes.

## Harness

The harness lives in `crates/flygraph-tests/benches/scaling.rs`.

It drives a built `flygraph` binary. The default binary path is `target/release/flygraph`.

The synthetic workload matches `#81`. For size `N`, the harness writes `N/2` `createNode` ops with keys, then a chain of `N/2 - 1` `createEdge` ops. The batch therefore holds `N - 1` ops. After `init` and two `vocab add` events, the store holds `N + 2` events. The table labels each row with `N`.

Each size measures:

- `batch` load of those ops
- `batch --replay` of the same ops with `time` fields
- `node get 5`
- `node list --ids-only --limit 5`
- `node ready --depends-on depends --limit 5`
- `node set-kind 5 --kind task --value z`

`--runs` repeats each size and keeps the median wall-clock milliseconds. Peak RSS is the maximum observed `VmHWM` of the child process when `/proc` is available.

The `2n / n` table prints ratios for consecutive sizes that double. A linear step is near `2x`. A quadratic step is near `4x`. Size `30000` is not a double of `20000`, so that pair is omitted.

`--lean` copies `spec/lean/*.lean` and `.github/lean_axiom_audit.lean` into a temp dir, then times each compile, `leanchecker --fresh` for `R7Header` and `R8Trace`, and the axiom audit. The harness never writes into `spec/`.

## Regeneration

```
cargo build --release --locked
cargo bench --package flygraph-tests --bench scaling --locked -- --bin target/release/flygraph --lean
```

JSON output:

```
cargo bench --package flygraph-tests --bench scaling --locked -- --bin target/release/flygraph --lean --json
```

Optional flags: `--sizes 2500,5000,10000,20000,30000`, `--runs N`, `--json-out PATH`, `--markdown-out PATH`.

Property-suite timings:

```
cargo test --locked -p flygraph-tests --test core_prop -- --test-threads=1
cargo test --locked -p flygraph-tests --test cli_prop -- --test-threads=1
```

The `bench` workflow is `workflow_dispatch` only. Pull-request CI does not run the scaling harness.

## Pre-#81 baseline

Measured on 2026-12-27 against commit `66a9816396ce8016c055fd9712c4fadc6320273d`. The production binary is unchanged from that commit. One run per size.

| Field | Value |
|---|---|
| commit | `66a9816396ce8016c055fd9712c4fadc6320273d` |
| flygraph | `2.1.0` |
| os | `linux` |
| arch | `x86_64` |
| cpu | `Intel(R) Xeon(R) Processor` |
| ram | `16387336 kB` |
| rustc | `rustc 1.101.0 (4fe83d837 2026-12-22)` |
| lean | `Lean (version 4.37.1, x86_64-unknown-linux-gnu, commit 6be762c4573d467cf3159beda61a8e74cc269a36, Release)` |
| command | `cargo bench --package flygraph-tests --bench scaling --locked -- --bin /agent/repos/flygraph/target/release/flygraph --lean --json-out /tmp/bench-baseline.json --markdown-out /tmp/bench-baseline.md` |

### Runtime scaling

| Events | Ops | batch ms | batch RSS KiB | replay ms | replay RSS KiB | get ms | get RSS KiB | list ms | list RSS KiB | ready ms | ready RSS KiB | set-kind ms | set-kind RSS KiB |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 2500 | 2499 | 1359 | 5320 | 750 | 5660 | 14 | 3812 | 20 | 4272 | 28 | 4456 | 16 | 5080 |
| 5000 | 4999 | 3181 | 8220 | 2923 | 8848 | 46 | 5156 | 72 | 6072 | 140 | 6328 | 67 | 7752 |
| 10000 | 9999 | 13662 | 13488 | 13963 | 15556 | 184 | 7864 | 249 | 9604 | 440 | 10064 | 189 | 13068 |
| 20000 | 19999 | 64186 | 27256 | 54396 | 28304 | 753 | 13572 | 1127 | 17152 | 1666 | 18000 | 853 | 24040 |
| 30000 | 29999 | 175556 | 33940 | 146557 | 39992 | 1266 | 18612 | 2387 | 23900 | 3704 | 25196 | 1455 | 34292 |

### 2n / n ratios

| Pair | batch | replay | get | list | ready | set-kind |
|---|---|---|---|---|---|---|
| 5k / 2500 | 2.34x | 3.90x | 3.29x | 3.60x | 5.00x | 4.19x |
| 10k / 5k | 4.29x | 4.78x | 4.00x | 3.46x | 3.14x | 2.82x |
| 20k / 10k | 4.70x | 3.90x | 4.09x | 4.53x | 3.79x | 4.51x |

From `5k` upward, most ratios sit near `4x`. That is the quadratic replay cost reported in `#81`.

### Lean v4.37.1 proof-check timings

| Step | Seconds |
|---|---|
| Frame | 5.766 |
| R1Rules | 9.379 |
| R2Facts | 11.183 |
| R3Codec | 1.306 |
| R4Replay | 1.469 |
| R7Header | 1.668 |
| Observers | 4.706 |
| R8Trace | 0.713 |
| leanchecker R7Header | 99.927 |
| leanchecker R8Trace | 103.326 |
| axiom_audit | 2.468 |
| total | 241.910 |

### Property suites

| Suite | Tests | proptest cases | Test body | Wall including compile |
|---|---|---|---|---|
| `core_prop` | 10 | 128 | 3.01 s | 13.56 s |
| `cli_prop` | 12 | 24 | 16.47 s | 18.72 s |

`core_prop` uses `ProptestConfig::with_cases(128)`. `cli_prop` uses `ProptestConfig::with_cases(24)`.

## Post-#81 comparison

`#81` will add the post-fix table here. Regenerate it with the same `cargo bench` command and the same sizes.
