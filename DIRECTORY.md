```
flygraph/
├── AGENTS.md
├── Cargo.toml
├── Cargo.lock
├── DIRECTORY.md
├── LICENSE
├── README.md
├── clippy.toml
├── deny.toml
├── .gitignore
├── .claude-plugin/
│   ├── marketplace.json
│   └── plugin.json
├── .github/
│   ├── lean_axiom_audit.lean
│   ├── lean_spec_gate.py
│   ├── lean_spec_gate_test.py
│   ├── zero_comments.py
│   └── workflows/
│       ├── bench.yml
│       ├── ci.yml
│       └── release.yml
├── docs/
│   ├── benchmarks.md
│   └── guide.md
├── skills/
│   ├── .claude-plugin/
│   │   └── plugin.json
│   └── flygraph/
│       └── SKILL.md
├── spec/
│   ├── CONTRACT.md
│   ├── lean-toolchain
│   └── lean/
│       ├── Frame.lean
│       ├── R1Rules.lean
│       ├── R2Facts.lean
│       ├── R3Codec.lean
│       ├── R4Replay.lean
│       ├── R7Header.lean
│       ├── R8Trace.lean
│       └── Observers.lean
└── crates/
    ├── flygraph-spec/
    │   ├── Cargo.toml
    │   └── src/
    │       ├── lib.rs
    │       ├── codec.rs
    │       ├── crc.rs
    │       ├── frame.rs
    │       ├── header.rs
    │       ├── ids.rs
    │       ├── op.rs
    │       └── wire.rs
    ├── flygraph-store/
    │   ├── Cargo.toml
    │   └── src/
    │       ├── lib.rs
    │       ├── engine.rs
    │       ├── error.rs
    │       ├── lock.rs
    │       └── v1.rs
    ├── flygraph-core/
    │   ├── Cargo.toml
    │   └── src/
    │       ├── lib.rs
    │       ├── clock.rs
    │       ├── error.rs
    │       ├── graph.rs
    │       ├── observe.rs
    │       ├── replay.rs
    │       ├── rules.rs
    │       ├── state.rs
    │       ├── v1.rs
    │       └── write.rs
    ├── flygraph-cli/
    │   ├── Cargo.toml
    │   ├── src/
    │   │   ├── main.rs
    │   │   ├── args.rs
    │   │   ├── batch.rs
    │   │   ├── clock.rs
    │   │   ├── emit.rs
    │   │   ├── fail.rs
    │   │   ├── json.rs
    │   │   └── run.rs
    │   └── tests/
    │       └── cli_bin.rs
    └── flygraph-tests/
        ├── Cargo.toml
        ├── benches/
        │   └── scaling.rs
        ├── src/
        │   ├── lib.rs
        │   └── oracle.rs
        └── tests/
            ├── codec_golden.rs
            ├── spec_cover.rs
            ├── spec_diff.rs
            ├── spec_prop.rs
            ├── store.rs
            ├── store_proc.rs
            ├── store_prop.rs
            ├── core_api.rs
            ├── core_prop.rs
            ├── cli_api.rs
            ├── cli_prop.rs
            ├── cli_ready.rs
            ├── cli_v110.rs
            ├── cli_v120.rs
            ├── cli_v200.rs
            ├── cli_v201.rs
            ├── cli_v210.rs
            ├── cli_v211.rs
            ├── cli_replay.rs
            ├── ready_filter.rs
            ├── unknown_kinds.rs
            └── tape.rs
```
