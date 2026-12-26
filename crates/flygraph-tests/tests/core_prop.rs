use flygraph_core::{
    ClaimId, CoreError, EdgeId, EventId, FixedClock, Graph, NodeId, Op, Reject, State, check,
    replay, step,
};
use flygraph_store::log_path;
use flygraph_tests::oracle::{
    self, ClaimStatus as OracleClaimStatus, EdgeEntry as OracleEdgeEntry,
    KindAction as OracleKindAction, LogEvent as OracleEvent, NodeEntry as OracleNodeEntry,
    Op as OracleOp, Reject as OracleReject, Store as OracleStore,
};
use proptest::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "flygraph-core-prop-{}-{}-{:?}",
            std::process::id(),
            id,
            thread::current().id()
        ));
        let _ = fs::remove_dir_all(&path);
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn to_oracle_op(op: &Op) -> OracleOp {
    match op {
        Op::AddKind { kind } => OracleOp::AddKind { kind: kind.clone() },
        Op::RetireKind { kind } => OracleOp::RetireKind { kind: kind.clone() },
        Op::CreateNode { kind, value } => OracleOp::CreateNode {
            kind: kind.clone(),
            value: value.clone(),
        },
        Op::LabelNode { node, kind, value } => OracleOp::LabelNode {
            node: node.get(),
            kind: kind.clone(),
            value: value.clone(),
        },
        Op::RetireNode { node } => OracleOp::RetireNode { node: node.get() },
        Op::CreateEdge { src, dst, kind } => OracleOp::CreateEdge {
            src: src.get(),
            dst: dst.get(),
            kind: kind.clone(),
        },
        Op::LabelEdge { edge, kind } => OracleOp::LabelEdge {
            edge: edge.get(),
            kind: kind.clone(),
        },
        Op::RetireEdge { edge } => OracleOp::RetireEdge { edge: edge.get() },
        Op::AcquireClaim {
            node,
            holder,
            expires_at,
        } => OracleOp::AcquireClaim {
            node: node.get(),
            holder: holder.clone(),
            expires_at: *expires_at,
        },
        Op::RetireClaim { claim } => OracleOp::RetireClaim { claim: claim.get() },
        Op::TransferClaim {
            old,
            holder,
            expires_at,
        } => OracleOp::TransferClaim {
            old: old.get(),
            holder: holder.clone(),
            expires_at: *expires_at,
        },
    }
}

fn to_oracle_reject(reject: Reject) -> OracleReject {
    match reject {
        Reject::TooLarge => OracleReject::TooLarge,
        Reject::IdsExhausted => OracleReject::IdsExhausted,
        Reject::ClockRewind => OracleReject::ClockRewind,
        Reject::KindWasRetired => OracleReject::KindWasRetired,
        Reject::KindExists => OracleReject::KindExists,
        Reject::KindUnknown => OracleReject::KindUnknown,
        Reject::KindAlreadyRetired => OracleReject::KindAlreadyRetired,
        Reject::KindInactive => OracleReject::KindInactive,
        Reject::NodeUnknown => OracleReject::NodeUnknown,
        Reject::NodeRetired => OracleReject::NodeRetired,
        Reject::EdgeUnknown => OracleReject::EdgeUnknown,
        Reject::EdgeRetired => OracleReject::EdgeRetired,
        Reject::EndpointUnknown => OracleReject::EndpointUnknown,
        Reject::EndpointRetired => OracleReject::EndpointRetired,
        Reject::ClaimNodeUnknown => OracleReject::ClaimNodeUnknown,
        Reject::ClaimNodeRetired => OracleReject::ClaimNodeRetired,
        Reject::ExpiryNotFuture => OracleReject::ExpiryNotFuture,
        Reject::NodeHeld => OracleReject::NodeHeld,
        Reject::ClaimUnknown => OracleReject::ClaimUnknown,
        Reject::ClaimAlreadyRetired => OracleReject::ClaimAlreadyRetired,
        Reject::TransferNodeRetired => OracleReject::TransferNodeRetired,
        Reject::ClaimExpired => OracleReject::ClaimExpired,
    }
}

fn to_oracle_store(state: &State) -> OracleStore {
    OracleStore {
        events: state
            .events
            .iter()
            .map(|event| oracle::Event {
                id: event.id.get(),
                time: event.time,
            })
            .collect(),
        kinds: state
            .kinds
            .iter()
            .map(|row| oracle::KindRow {
                event_id: row.event_id.get(),
                kind: row.kind.clone(),
                action: match row.action {
                    flygraph_core::KindAction::Add => OracleKindAction::Add,
                    flygraph_core::KindAction::Retire => OracleKindAction::Retire,
                },
            })
            .collect(),
        nodes: state
            .graph
            .nodes
            .iter()
            .map(|row| oracle::NodeRow {
                event_id: row.event_id.get(),
                node: row.node.get(),
                entry: match &row.entry {
                    flygraph_core::NodeEntry::Labeled { kind, value } => OracleNodeEntry::Labeled {
                        kind: kind.clone(),
                        value: value.clone(),
                    },
                    flygraph_core::NodeEntry::Retired => OracleNodeEntry::Retired,
                },
            })
            .collect(),
        edges: state
            .graph
            .edges
            .iter()
            .map(|row| oracle::EdgeRow {
                event_id: row.event_id.get(),
                edge: row.edge.get(),
                src: row.src.get(),
                dst: row.dst.get(),
                entry: match &row.entry {
                    flygraph_core::EdgeEntry::Linked { kind } => {
                        OracleEdgeEntry::Linked { kind: kind.clone() }
                    }
                    flygraph_core::EdgeEntry::Retired => OracleEdgeEntry::Retired,
                },
            })
            .collect(),
        claims: state
            .graph
            .claims
            .iter()
            .map(|row| oracle::ClaimRow {
                event_id: row.event_id.get(),
                claim: row.claim.get(),
                node: row.node.get(),
                holder: row.holder.clone(),
                status: match row.status {
                    flygraph_core::ClaimStatus::Leased => OracleClaimStatus::Leased,
                    flygraph_core::ClaimStatus::Retired => OracleClaimStatus::Retired,
                },
                expires_at: row.expires_at,
            })
            .collect(),
    }
}

fn assert_claims(state: &State, oracle_state: &OracleStore, ts: i64) {
    let claims = flygraph_core::active_claims(state, ts);
    let oracle_claims = oracle::active_claims(oracle_state, ts);
    assert_eq!(claims.len(), oracle_claims.len());
    for (got, want) in claims.iter().zip(oracle_claims.iter()) {
        assert_eq!(got.claim.get(), want.claim);
        assert_eq!(got.node.get(), want.node);
        assert_eq!(got.holder, want.holder);
        assert_eq!(got.expires_at, want.expires_at);
    }
}

fn assert_ready(state: &State, ts: i64) {
    let nodes = flygraph_core::active_nodes(state);
    let claims = flygraph_core::active_claims(state, ts);
    let ready = flygraph_core::ready(state, ts);
    for view in &ready {
        assert!(nodes.iter().any(|node| node.node == view.node));
        assert!(!claims.iter().any(|claim| claim.node == view.node));
    }
}

fn assert_observers(state: &State, oracle_state: &OracleStore, ts: i64) {
    assert_eq!(to_oracle_store(state), *oracle_state);
    assert_eq!(
        flygraph_core::kinds_of(state),
        oracle::kinds_of(oracle_state)
    );
    let nodes = flygraph_core::active_nodes(state);
    let oracle_nodes = oracle::active_nodes(oracle_state);
    prop_assert_eq_nodes(&nodes, &oracle_nodes);
    let edges = flygraph_core::active_edges(state);
    let oracle_edges = oracle::active_edges(oracle_state);
    prop_assert_eq_edges(&edges, &oracle_edges);
    assert_claims(state, oracle_state, ts);
    assert_ready(state, ts);
}

fn prop_assert_eq_nodes(got: &[flygraph_core::NodeView], want: &[oracle::NodeView]) {
    assert_eq!(got.len(), want.len());
    for (left, right) in got.iter().zip(want.iter()) {
        assert_eq!(left.node.get(), right.node);
        assert_eq!(left.kind, right.kind);
        assert_eq!(left.value, right.value);
    }
}

fn prop_assert_eq_edges(got: &[flygraph_core::EdgeView], want: &[oracle::EdgeView]) {
    assert_eq!(got.len(), want.len());
    for (left, right) in got.iter().zip(want.iter()) {
        assert_eq!(left.edge.get(), right.edge);
        assert_eq!(left.src.get(), right.src);
        assert_eq!(left.dst.get(), right.dst);
        assert_eq!(left.kind, right.kind);
    }
}

fn arb_kind() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("person".to_string()),
        Just("knows".to_string()),
        Just("task".to_string()),
        Just("Kind".to_string()),
    ]
}

fn arb_id() -> impl Strategy<Value = u64> {
    0u64..12
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        arb_kind().prop_map(|kind| Op::AddKind { kind }),
        arb_kind().prop_map(|kind| Op::RetireKind { kind }),
        (arb_kind(), prop::option::of("[a-c]{0,3}"))
            .prop_map(|(kind, value)| Op::CreateNode { kind, value }),
        (arb_id(), arb_kind(), prop::option::of("[a-c]{0,3}")).prop_map(|(node, kind, value)| {
            Op::LabelNode {
                node: NodeId::new(node),
                kind,
                value,
            }
        }),
        arb_id().prop_map(|node| Op::RetireNode {
            node: NodeId::new(node)
        }),
        (arb_id(), arb_id(), arb_kind()).prop_map(|(src, dst, kind)| Op::CreateEdge {
            src: NodeId::new(src),
            dst: NodeId::new(dst),
            kind,
        }),
        (arb_id(), arb_kind()).prop_map(|(edge, kind)| Op::LabelEdge {
            edge: EdgeId::new(edge),
            kind,
        }),
        arb_id().prop_map(|edge| Op::RetireEdge {
            edge: EdgeId::new(edge)
        }),
        (arb_id(), "[a-c]{1,3}", 0i64..20).prop_map(|(node, holder, expires_at)| {
            Op::AcquireClaim {
                node: NodeId::new(node),
                holder,
                expires_at,
            }
        }),
        arb_id().prop_map(|claim| Op::RetireClaim {
            claim: ClaimId::new(claim)
        }),
        (arb_id(), "[a-c]{1,3}", 0i64..20).prop_map(|(old, holder, expires_at)| {
            Op::TransferClaim {
                old: ClaimId::new(old),
                holder,
                expires_at,
            }
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn random_ops_match_oracle(ops in prop::collection::vec(arb_op(), 0..24), times in prop::collection::vec(0i64..16, 0..24)) {
        let dir = TempDir::new();
        let mut graph = match Graph::open_with_clock(dir.path(), FixedClock::new(5)) {
            Ok(graph) => graph,
            Err(_) => panic!("open"),
        };
        let mut oracle_state = oracle::genesis(5);
        let count = ops.len().min(times.len());
        let mut i = 0;
        while i < count {
            let op = ops[i].clone();
            let now = times[i];
            let ts = flygraph_core::effective_time(
                match graph.state() {
                    Some(state) => state,
                    None => panic!("state"),
                },
                now,
            );
            let before = graph.last_id();
            match (
                graph.write_at(op.clone(), now),
                oracle::step(&oracle_state, ts, &to_oracle_op(&op)),
            ) {
                (Ok(id), Ok(next)) => {
                    oracle_state = next;
                    prop_assert_eq!(id.get(), oracle_state.last_id());
                }
                (Err(CoreError::Rejected(got)), Err(want)) => {
                    prop_assert_eq!(to_oracle_reject(got), want);
                    prop_assert_eq!(graph.last_id(), before);
                }
                other => panic!("mismatch {other:?}"),
            }
            let state = match graph.state() {
                Some(state) => state,
                None => panic!("state"),
            };
            assert_observers(state, &oracle_state, oracle_state.last_time());
            let mut id = 1;
            while id <= state.last_id() {
                let slice = match graph.as_of(EventId::new(id)) {
                    Ok(slice) => slice,
                    Err(_) => panic!("as_of"),
                };
                assert_eq!(to_oracle_store(&slice), oracle::as_of(&oracle_state, id));
                id += 1;
            }
            i += 1;
        }
        drop(graph);
        let reopened = match Graph::open_with_clock(dir.path(), FixedClock::new(5)) {
            Ok(graph) => graph,
            Err(_) => panic!("reopen"),
        };
        let state = match reopened.state() {
            Some(state) => state,
            None => panic!("reopened state"),
        };
        assert_observers(state, &oracle_state, oracle_state.last_time());
        drop(reopened);
        let log = match fs::read(log_path(dir.path())) {
            Ok(bytes) => bytes,
            Err(_) => panic!("read"),
        };
        prop_assert!(!log.is_empty());
    }

    #[test]
    fn check_matches_oracle(ops in prop::collection::vec(arb_op(), 1..16)) {
        let mut state = flygraph_core::genesis(1);
        let mut oracle_state = oracle::genesis(1);
        for op in ops {
            let ts = 2;
            prop_assert_eq!(
                check(&state, ts, &op).map(to_oracle_reject),
                oracle::check(&oracle_state, ts, &to_oracle_op(&op))
            );
            match (
                step(&state, ts, &op),
                oracle::step(&oracle_state, ts, &to_oracle_op(&op)),
            ) {
                (Ok(next), Ok(oracle_next)) => {
                    state = next;
                    oracle_state = oracle_next;
                }
                (Err(_), Err(_)) => {}
                _ => panic!("step mismatch"),
            }
        }
    }

    #[test]
    fn replay_random_payloads(payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..12), 0..8)) {
        let mut log = Vec::new();
        for (index, payload) in payloads.into_iter().enumerate() {
            let seq = (index as u64) + 1;
            log.push(flygraph_core::LogEvent {
                seq,
                timestamp: seq as i64,
                payload,
            });
        }
        let got = replay(&log);
        let oracle_log: Vec<OracleEvent> = log
            .iter()
            .map(|event| OracleEvent {
                seq: event.seq,
                timestamp: event.timestamp,
                payload: event.payload.clone(),
            })
            .collect();
        let want = oracle::replay(&oracle_log);
        match (got.fault, want.fault) {
            (Some((seq, reason)), Some((oseq, oreason))) => {
                prop_assert_eq!(seq, oseq);
                let mapped = match reason {
                    flygraph_core::Reason::WrongSeq => oracle::Reason::WrongSeq,
                    flygraph_core::Reason::Undecodable => oracle::Reason::Undecodable,
                    flygraph_core::Reason::MissingGenesis => oracle::Reason::MissingGenesis,
                    flygraph_core::Reason::RepeatedGenesis => oracle::Reason::RepeatedGenesis,
                    flygraph_core::Reason::Rejected(reject) => {
                        oracle::Reason::Rejected(to_oracle_reject(reject))
                    }
                };
                prop_assert_eq!(mapped, oreason);
            }
            (None, None) => {}
            _ => panic!("replay fault mismatch"),
        }
        match (got.state, want.state) {
            (Some(state), Some(oracle_state)) => {
                assert_eq!(to_oracle_store(&state), oracle_state);
            }
            (None, None) => {}
            _ => panic!("replay state mismatch"),
        }
    }
}
