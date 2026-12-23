```
flygraph/
├── Cargo.toml                 # [workspace] members
├── Cargo.lock
├── README.md
├── directory.md
├── spec/
│   ├── CONTRACT.md
│   ├── lean-toolchain
│   ├── lakefile.toml
│   └── lean/
│       ├── R1Rules.lean
│       ├── R2Facts.lean
│       ├── R3Codec.lean
│       ├── R4Replay.lean
│       └── R7Header.lean
├── crates/
│   ├── flygraph-spec/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs         # Op, Reject, ids, tags
│   │       └── codec.rs       # R3 encode/decode only
│   ├── flygraph-store/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs         # pub use engine::Engine
│   │       ├── engine.rs      # open, write, recover
│   │       ├── frame.rs
│   │       ├── header.rs
│   │       └── lock.rs
│   ├── flygraph-core/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       └── lib.rs         # façade: 11 ops + observers (as_of, kinds_of, …)
│   └── flygraph-door/         # or flygraph-cli
│       ├── Cargo.toml         # [[bin]] name = "graph"
│       └── src/
│           ├── main.rs
│           └── clock.rs
├── tests/
│   ├── codec_golden.rs        # Lean bytes ≡ spec::codec
│   └── tape.rs                # oracle / Lean exe vs store
└── benches/
```
