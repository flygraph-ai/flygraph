use flygraph_core::{
    Category, ClaimId, CoreError, EdgeId, EventId, FixedClock, Graph, LogEvent, MAX_PAYLOAD,
    NodeId, NodeRef, Op, Reason, Record, Reject, State, WriteOp, as_of, check, effective_time,
    encode_record, genesis, reject_category, replay, step, write_event,
};
use flygraph_spec::{encode_frame, encode_header, log_header};
use flygraph_store::{Store, log_path};
use flygraph_tests::oracle::{
    self, ClaimRow as OracleClaim, ClaimStatus as OracleClaimStatus, EdgeEntry as OracleEdgeEntry,
    EdgeRow as OracleEdge, KindAction as OracleKindAction, KindRow as OracleKind,
    LogEvent as OracleEvent, NodeAction as OracleNodeAction,
    NodeKindAction as OracleNodeKindAction, NodeKindRow as OracleNodeKind, NodeRow as OracleNode,
    Op as OracleOp, Reason as OracleReason, Reject as OracleReject, Store as OracleStore,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;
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
            "flygraph-core-{}-{}-{:?}",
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

fn create_graph(dir: &Path) -> Graph {
    match Graph::create_with_clock(dir, FixedClock::new(10)) {
        Ok(graph) => graph,
        Err(_) => panic!("create graph"),
    }
}

fn open_graph(dir: &Path) -> Graph {
    if dir.join("log").is_file() {
        match Graph::open_with_clock(dir, FixedClock::new(10)) {
            Ok(graph) => graph,
            Err(_) => panic!("open graph"),
        }
    } else {
        create_graph(dir)
    }
}

fn write_op(graph: &mut Graph, op: Op) -> EventId {
    match graph.write_at(op, 10) {
        Ok(id) => id,
        Err(_) => panic!("write"),
    }
}

fn to_oracle_op(op: &Op) -> OracleOp {
    match op {
        Op::AddKind { kind } => OracleOp::AddKind { kind: kind.clone() },
        Op::RetireKind { kind } => OracleOp::RetireKind { kind: kind.clone() },
        Op::CreateNode { key, kind, value } => OracleOp::CreateNode {
            key: key.clone(),
            kind: kind.clone(),
            value: value.clone(),
        },
        Op::SetNodeKind { node, kind, value } => OracleOp::SetNodeKind {
            node: node.get(),
            kind: kind.clone(),
            value: value.clone(),
        },
        Op::UnsetNodeKind { node, kind } => OracleOp::UnsetNodeKind {
            node: node.get(),
            kind: kind.clone(),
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
        Reject::EmptyKind => OracleReject::EmptyKind,
        Reject::KindWasRetired => OracleReject::KindWasRetired,
        Reject::KindExists => OracleReject::KindExists,
        Reject::KindUnknown => OracleReject::KindUnknown,
        Reject::KindAlreadyRetired => OracleReject::KindAlreadyRetired,
        Reject::EmptyKey => OracleReject::EmptyKey,
        Reject::KeyWasRetired => OracleReject::KeyWasRetired,
        Reject::KeyExists => OracleReject::KeyExists,
        Reject::KindInactive => OracleReject::KindInactive,
        Reject::NodeUnknown => OracleReject::NodeUnknown,
        Reject::NodeRetired => OracleReject::NodeRetired,
        Reject::NodeKindNotPresent => OracleReject::NodeKindNotPresent,
        Reject::EdgeUnknown => OracleReject::EdgeUnknown,
        Reject::EdgeRetired => OracleReject::EdgeRetired,
        Reject::EndpointUnknown => OracleReject::EndpointUnknown,
        Reject::EndpointRetired => OracleReject::EndpointRetired,
        Reject::EdgeExists => OracleReject::EdgeExists,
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

fn to_oracle_reason(reason: Reason) -> OracleReason {
    match reason {
        Reason::WrongSeq => OracleReason::WrongSeq,
        Reason::Undecodable => OracleReason::Undecodable,
        Reason::MissingGenesis => OracleReason::MissingGenesis,
        Reason::RepeatedGenesis => OracleReason::RepeatedGenesis,
        Reason::Rejected(reject) => OracleReason::Rejected(to_oracle_reject(reject)),
    }
}

fn to_oracle_event(event: &LogEvent) -> OracleEvent {
    OracleEvent {
        seq: event.seq,
        timestamp: event.timestamp,
        payload: event.payload.clone(),
    }
}

fn to_oracle_store(state: &State) -> OracleStore {
    OracleStore {
        events: state
            .events()
            .iter()
            .map(|event| oracle::Event {
                id: event.id.get(),
                time: event.time,
            })
            .collect(),
        kinds: state
            .kinds()
            .iter()
            .map(|row| OracleKind {
                event_id: row.event_id.get(),
                kind: row.kind.clone(),
                action: match row.action {
                    flygraph_core::KindAction::Add => OracleKindAction::Add,
                    flygraph_core::KindAction::Retire => OracleKindAction::Retire,
                },
            })
            .collect(),
        nodes: state
            .nodes()
            .iter()
            .map(|row| OracleNode {
                event_id: row.event_id.get(),
                node: row.node.get(),
                action: match &row.action {
                    flygraph_core::NodeAction::Create { key } => {
                        OracleNodeAction::Create { key: key.clone() }
                    }
                    flygraph_core::NodeAction::Retire => OracleNodeAction::Retire,
                },
            })
            .collect(),
        node_kinds: state
            .node_kinds()
            .iter()
            .map(|row| OracleNodeKind {
                event_id: row.event_id.get(),
                node: row.node.get(),
                kind: row.kind.clone(),
                action: match &row.action {
                    flygraph_core::NodeKindAction::Set { value } => OracleNodeKindAction::Set {
                        value: value.clone(),
                    },
                    flygraph_core::NodeKindAction::Unset => OracleNodeKindAction::Unset,
                },
            })
            .collect(),
        edges: state
            .edges()
            .iter()
            .map(|row| OracleEdge {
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
            .claims()
            .iter()
            .map(|row| OracleClaim {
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

fn assert_nodes(state: &State, oracle_state: &OracleStore) {
    let nodes = flygraph_core::active_nodes(state);
    let oracle_nodes = oracle::active_nodes(oracle_state);
    assert_eq!(nodes.len(), oracle_nodes.len());
    for (got, want) in nodes.iter().zip(oracle_nodes.iter()) {
        assert_eq!(got.node.get(), want.node);
        assert_eq!(got.key, want.key);
        assert_eq!(got.kinds, want.kinds);
    }
}

fn assert_edges(state: &State, oracle_state: &OracleStore) {
    let edges = flygraph_core::active_edges(state);
    let oracle_edges = oracle::active_edges(oracle_state);
    assert_eq!(edges.len(), oracle_edges.len());
    for (got, want) in edges.iter().zip(oracle_edges.iter()) {
        assert_eq!(got.edge.get(), want.edge);
        assert_eq!(got.src.get(), want.src);
        assert_eq!(got.dst.get(), want.dst);
        assert_eq!(got.kind, want.kind);
    }
}

fn assert_claims(state: &State, oracle_state: &OracleStore) {
    let claims = flygraph_core::active_claims(state, state.last_time());
    let oracle_claims = oracle::active_claims(oracle_state, oracle_state.last_time());
    assert_eq!(claims.len(), oracle_claims.len());
    for (got, want) in claims.iter().zip(oracle_claims.iter()) {
        assert_eq!(got.claim.get(), want.claim);
        assert_eq!(got.node.get(), want.node);
        assert_eq!(got.holder, want.holder);
        assert_eq!(got.expires_at, want.expires_at);
    }
}

fn assert_state(state: &State, oracle_state: &OracleStore) {
    assert_eq!(to_oracle_store(state), *oracle_state);
    assert_eq!(
        flygraph_core::kinds_of(state),
        oracle::kinds_of(oracle_state)
    );
    assert_nodes(state, oracle_state);
    assert_edges(state, oracle_state);
    assert_claims(state, oracle_state);
}

fn oracle_after_seed() -> OracleStore {
    let mut oracle_state = oracle::genesis(10);
    for op in seed_ops() {
        oracle_state = match oracle::step(&oracle_state, 10, &to_oracle_op(&op)) {
            Ok(next) => next,
            Err(_) => panic!("oracle step"),
        };
    }
    oracle_state
}

fn assert_as_of_all(graph: &Graph, oracle_state: &OracleStore, last: u64) {
    let mut id = 1;
    while id <= last {
        let got = match graph.as_of(EventId::new(id)) {
            Ok(slice) => slice,
            Err(_) => panic!("as_of"),
        };
        assert_state(&got, &oracle::as_of(oracle_state, id));
        id += 1;
    }
}

fn assert_reopened_queries(graph: &Graph) {
    match graph.node(NodeId::new(4)) {
        Ok(view) => assert_eq!(
            view.kinds,
            vec![("person".to_string(), Some("b".to_string()))]
        ),
        Err(_) => panic!("node"),
    }
    match graph.node(NodeId::new(5)) {
        Err(CoreError::NotFound { kind: "node", .. }) => {}
        _ => panic!("retired node"),
    }
    match graph.event(EventId::new(1)) {
        Ok(event) => assert_eq!(event.time, 10),
        Err(_) => panic!("event"),
    }
    match graph.claim(ClaimId::new(10)) {
        Ok(row) => assert_eq!(row.status, flygraph_core::ClaimStatus::Retired),
        Err(_) => panic!("claim"),
    }
}

fn assert_reopened(graph: &Graph, last: u64) {
    assert_eq!(graph.last_id(), last);
    assert_eq!(graph.kinds_of(), vec!["person".to_string()]);
    assert_eq!(graph.active_nodes().len(), 1);
    assert!(graph.active_edges().is_empty());
    assert!(graph.ready(10).iter().any(|view| view.node.get() == 4));
    assert_reopened_queries(graph);
}

fn encoded(record: &Record) -> Vec<u8> {
    match encode_record(record) {
        Ok(bytes) => bytes,
        Err(_) => panic!("encode"),
    }
}

fn event(seq: u64, ts: i64, record: Record) -> LogEvent {
    LogEvent {
        seq,
        timestamp: ts,
        payload: encoded(&record),
    }
}

fn framed(events: &[LogEvent]) -> Vec<u8> {
    match encode_frame(events) {
        Ok(bytes) => bytes,
        Err(_) => panic!("frame"),
    }
}

fn append_log(dir: &Path, bytes: &[u8]) {
    let mut file = match OpenOptions::new().append(true).open(log_path(dir)) {
        Ok(file) => file,
        Err(_) => panic!("append log"),
    };
    if file.write_all(bytes).is_err() {
        panic!("append bytes");
    }
}

fn seed_ops() -> Vec<Op> {
    vec![
        Op::AddKind {
            kind: "person".to_string(),
        },
        Op::AddKind {
            kind: "knows".to_string(),
        },
        Op::CreateNode {
            key: None,
            kind: "person".to_string(),
            value: Some("a".to_string()),
        },
        Op::CreateNode {
            key: None,
            kind: "person".to_string(),
            value: None,
        },
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
        Op::SetNodeKind {
            node: NodeId::new(4),
            kind: "person".to_string(),
            value: Some("b".to_string()),
        },
        Op::LabelEdge {
            edge: EdgeId::new(6),
            kind: "person".to_string(),
        },
        Op::AcquireClaim {
            node: NodeId::new(4),
            holder: "holder".to_string(),
            expires_at: 50,
        },
        Op::TransferClaim {
            old: ClaimId::new(9),
            holder: "next".to_string(),
            expires_at: 80,
        },
        Op::RetireClaim {
            claim: ClaimId::new(10),
        },
        Op::RetireEdge {
            edge: EdgeId::new(6),
        },
        Op::RetireNode {
            node: NodeId::new(5),
        },
        Op::RetireKind {
            kind: "knows".to_string(),
        },
    ]
}

#[test]
fn open_writes_genesis_and_reopen_matches() {
    let dir = TempDir::new();
    let last;
    {
        let mut graph = open_graph(dir.path());
        assert_eq!(graph.last_id(), 1);
        assert_eq!(graph.last_time(), 10);
        for op in seed_ops() {
            write_op(&mut graph, op);
        }
        last = graph.last_id();
        let state = match graph.state() {
            Some(state) => state.clone(),
            None => panic!("state"),
        };
        let oracle_state = oracle_after_seed();
        assert_state(&state, &oracle_state);
        assert_as_of_all(&graph, &oracle_state, last);
        match graph.as_of(EventId::new(0)) {
            Err(CoreError::InvalidInput { code: "asOf" }) => {}
            _ => panic!("as_of zero"),
        }
        match graph.as_of(EventId::new(last + 5)) {
            Ok(slice) => assert_eq!(slice, state),
            Err(_) => panic!("as_of future"),
        }
    }
    {
        let graph = open_graph(dir.path());
        assert_reopened(&graph, last);
    }
}

#[test]
fn reject_variants_match_oracle() {
    let cases = reject_cases();
    for (setup, op, ts, want) in cases {
        let mut state = genesis(1);
        let mut oracle_state = oracle::genesis(1);
        for seed in setup {
            state = match step(&state, 2, &seed) {
                Ok(next) => next,
                Err(reject) => panic!("setup {reject}"),
            };
            oracle_state = match oracle::step(&oracle_state, 2, &to_oracle_op(&seed)) {
                Ok(next) => next,
                Err(_) => panic!("oracle setup"),
            };
        }
        assert_eq!(check(&state, ts, &op), Some(want));
        assert_eq!(
            oracle::check(&oracle_state, ts, &to_oracle_op(&op)),
            Some(to_oracle_reject(want))
        );
        match step(&state, ts, &op) {
            Err(got) => assert_eq!(got, want),
            Ok(_) => panic!("expected reject"),
        }
    }
}

fn reject_cases() -> Vec<(Vec<Op>, Op, i64, Reject)> {
    let person = Op::AddKind {
        kind: "person".to_string(),
    };
    let knows = Op::AddKind {
        kind: "knows".to_string(),
    };
    let node_a = Op::CreateNode {
        key: None,
        kind: "person".to_string(),
        value: None,
    };
    let node_b = Op::CreateNode {
        key: None,
        kind: "person".to_string(),
        value: None,
    };
    let huge = "x".repeat(MAX_PAYLOAD);
    vec![
        (Vec::new(), Op::AddKind { kind: huge }, 2, Reject::TooLarge),
        (vec![person.clone()], person.clone(), 2, Reject::KindExists),
        (
            Vec::new(),
            Op::RetireKind {
                kind: "missing".to_string(),
            },
            2,
            Reject::KindUnknown,
        ),
        (
            vec![
                person.clone(),
                Op::RetireKind {
                    kind: "person".to_string(),
                },
            ],
            Op::RetireKind {
                kind: "person".to_string(),
            },
            2,
            Reject::KindAlreadyRetired,
        ),
        (
            vec![
                person.clone(),
                Op::RetireKind {
                    kind: "person".to_string(),
                },
            ],
            Op::AddKind {
                kind: "person".to_string(),
            },
            2,
            Reject::KindWasRetired,
        ),
        (Vec::new(), node_a.clone(), 2, Reject::KindInactive),
        (
            vec![person.clone()],
            Op::SetNodeKind {
                node: NodeId::new(9),
                kind: "person".to_string(),
                value: None,
            },
            2,
            Reject::NodeUnknown,
        ),
        (
            vec![
                person.clone(),
                node_a.clone(),
                Op::RetireNode {
                    node: NodeId::new(3),
                },
            ],
            Op::RetireNode {
                node: NodeId::new(3),
            },
            2,
            Reject::NodeRetired,
        ),
        (
            vec![person.clone(), knows.clone(), node_a.clone()],
            Op::CreateEdge {
                src: NodeId::new(4),
                dst: NodeId::new(9),
                kind: "knows".to_string(),
            },
            2,
            Reject::EndpointUnknown,
        ),
        (
            vec![
                person.clone(),
                knows.clone(),
                node_a.clone(),
                node_b.clone(),
                Op::RetireNode {
                    node: NodeId::new(5),
                },
            ],
            Op::CreateEdge {
                src: NodeId::new(4),
                dst: NodeId::new(5),
                kind: "knows".to_string(),
            },
            2,
            Reject::EndpointRetired,
        ),
        (
            vec![person.clone(), knows.clone()],
            Op::LabelEdge {
                edge: EdgeId::new(9),
                kind: "knows".to_string(),
            },
            2,
            Reject::EdgeUnknown,
        ),
        (
            vec![
                person.clone(),
                knows.clone(),
                node_a.clone(),
                node_b.clone(),
                Op::CreateEdge {
                    src: NodeId::new(4),
                    dst: NodeId::new(5),
                    kind: "knows".to_string(),
                },
                Op::RetireEdge {
                    edge: EdgeId::new(6),
                },
            ],
            Op::RetireEdge {
                edge: EdgeId::new(6),
            },
            2,
            Reject::EdgeRetired,
        ),
        (
            vec![person.clone()],
            Op::AcquireClaim {
                node: NodeId::new(9),
                holder: "h".to_string(),
                expires_at: 9,
            },
            2,
            Reject::ClaimNodeUnknown,
        ),
        (
            vec![
                person.clone(),
                node_a.clone(),
                Op::RetireNode {
                    node: NodeId::new(3),
                },
            ],
            Op::AcquireClaim {
                node: NodeId::new(3),
                holder: "h".to_string(),
                expires_at: 9,
            },
            2,
            Reject::ClaimNodeRetired,
        ),
        (
            vec![person.clone(), node_a.clone()],
            Op::AcquireClaim {
                node: NodeId::new(3),
                holder: "h".to_string(),
                expires_at: 2,
            },
            2,
            Reject::ExpiryNotFuture,
        ),
        (
            vec![
                person.clone(),
                node_a.clone(),
                Op::AcquireClaim {
                    node: NodeId::new(3),
                    holder: "h".to_string(),
                    expires_at: 9,
                },
            ],
            Op::AcquireClaim {
                node: NodeId::new(3),
                holder: "other".to_string(),
                expires_at: 12,
            },
            2,
            Reject::NodeHeld,
        ),
        (
            vec![person.clone(), node_a.clone()],
            Op::RetireClaim {
                claim: ClaimId::new(9),
            },
            2,
            Reject::ClaimUnknown,
        ),
        (
            vec![
                person.clone(),
                node_a.clone(),
                Op::AcquireClaim {
                    node: NodeId::new(3),
                    holder: "h".to_string(),
                    expires_at: 9,
                },
                Op::RetireClaim {
                    claim: ClaimId::new(4),
                },
            ],
            Op::RetireClaim {
                claim: ClaimId::new(4),
            },
            2,
            Reject::ClaimAlreadyRetired,
        ),
        (
            vec![
                person.clone(),
                node_a.clone(),
                Op::AcquireClaim {
                    node: NodeId::new(3),
                    holder: "h".to_string(),
                    expires_at: 9,
                },
            ],
            Op::TransferClaim {
                old: ClaimId::new(4),
                holder: "n".to_string(),
                expires_at: 12,
            },
            9,
            Reject::ClaimExpired,
        ),
        (
            vec![
                person.clone(),
                node_a.clone(),
                Op::AcquireClaim {
                    node: NodeId::new(3),
                    holder: "h".to_string(),
                    expires_at: 9,
                },
                Op::RetireNode {
                    node: NodeId::new(3),
                },
            ],
            Op::TransferClaim {
                old: ClaimId::new(4),
                holder: "n".to_string(),
                expires_at: 12,
            },
            2,
            Reject::TransferNodeRetired,
        ),
        (
            vec![person.clone()],
            Op::AddKind {
                kind: "other".to_string(),
            },
            1,
            Reject::ClockRewind,
        ),
        (
            Vec::new(),
            Op::AddKind {
                kind: String::new(),
            },
            2,
            Reject::EmptyKind,
        ),
        (
            vec![person.clone()],
            Op::CreateNode {
                key: Some(String::new()),
                kind: "missing".to_string(),
                value: None,
            },
            2,
            Reject::EmptyKey,
        ),
        (
            vec![
                person.clone(),
                Op::CreateNode {
                    key: Some("alpha".to_string()),
                    kind: "person".to_string(),
                    value: None,
                },
                Op::RetireNode {
                    node: NodeId::new(3),
                },
            ],
            Op::CreateNode {
                key: Some("alpha".to_string()),
                kind: "missing".to_string(),
                value: None,
            },
            2,
            Reject::KeyWasRetired,
        ),
        (
            vec![
                person.clone(),
                Op::CreateNode {
                    key: Some("alpha".to_string()),
                    kind: "person".to_string(),
                    value: None,
                },
            ],
            Op::CreateNode {
                key: Some("alpha".to_string()),
                kind: "missing".to_string(),
                value: None,
            },
            2,
            Reject::KeyExists,
        ),
        (
            vec![person.clone()],
            Op::CreateNode {
                key: Some("beta".to_string()),
                kind: String::new(),
                value: None,
            },
            2,
            Reject::KindInactive,
        ),
        (
            vec![person.clone(), node_a.clone()],
            Op::UnsetNodeKind {
                node: NodeId::new(3),
                kind: "knows".to_string(),
            },
            2,
            Reject::NodeKindNotPresent,
        ),
        (
            vec![
                person.clone(),
                knows.clone(),
                node_a.clone(),
                node_b.clone(),
                Op::CreateEdge {
                    src: NodeId::new(4),
                    dst: NodeId::new(5),
                    kind: "knows".to_string(),
                },
            ],
            Op::CreateEdge {
                src: NodeId::new(4),
                dst: NodeId::new(5),
                kind: "knows".to_string(),
            },
            2,
            Reject::EdgeExists,
        ),
        (
            vec![
                person.clone(),
                knows.clone(),
                node_a.clone(),
                node_b.clone(),
                Op::CreateEdge {
                    src: NodeId::new(4),
                    dst: NodeId::new(5),
                    kind: "knows".to_string(),
                },
            ],
            Op::LabelEdge {
                edge: EdgeId::new(6),
                kind: "knows".to_string(),
            },
            2,
            Reject::EdgeExists,
        ),
    ]
}

fn assert_kind_bytes_are_distinct() {
    let mut state = genesis(1);
    state = match step(
        &state,
        2,
        &Op::AddKind {
            kind: "Kind".to_string(),
        },
    ) {
        Ok(next) => next,
        Err(_) => panic!("kind"),
    };
    assert_eq!(
        check(
            &state,
            3,
            &Op::AddKind {
                kind: "kind".to_string()
            }
        ),
        None
    );
}

fn retire_edge_after_endpoint_state() -> State {
    let setup = [
        Op::AddKind {
            kind: "person".to_string(),
        },
        Op::AddKind {
            kind: "knows".to_string(),
        },
        Op::CreateNode {
            key: None,
            kind: "person".to_string(),
            value: None,
        },
        Op::CreateNode {
            key: None,
            kind: "person".to_string(),
            value: None,
        },
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
        Op::RetireNode {
            node: NodeId::new(4),
        },
    ];
    let mut live = genesis(1);
    for op in setup {
        live = match step(&live, 2, &op) {
            Ok(next) => next,
            Err(_) => panic!("setup retire edge"),
        };
    }
    live
}

#[test]
fn ids_exhausted_and_kind_bytes_and_retire_edge_after_endpoint() {
    assert_kind_bytes_are_distinct();
    let mut live = retire_edge_after_endpoint_state();
    assert_eq!(
        check(
            &live,
            3,
            &Op::RetireEdge {
                edge: EdgeId::new(6)
            }
        ),
        None
    );
    assert_eq!(
        oracle::check(
            &to_oracle_store(&live),
            3,
            &OracleOp::RetireEdge { edge: 6 }
        ),
        None
    );
    live = match step(
        &live,
        3,
        &Op::RetireEdge {
            edge: EdgeId::new(6),
        },
    ) {
        Ok(next) => next,
        Err(_) => panic!("retire edge"),
    };
    assert!(flygraph_core::active_edges(&live).is_empty());
}

fn claim_expiry_state() -> State {
    let mut state = genesis(1);
    for op in [
        Op::AddKind {
            kind: "person".to_string(),
        },
        Op::CreateNode {
            key: None,
            kind: "person".to_string(),
            value: None,
        },
        Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "h".to_string(),
            expires_at: 10,
        },
    ] {
        state = match step(&state, 2, &op) {
            Ok(next) => next,
            Err(_) => panic!("claim setup"),
        };
    }
    state
}

#[test]
fn claim_expiry_boundary_and_ready() {
    let state = claim_expiry_state();
    assert_eq!(flygraph_core::active_claims(&state, 9).len(), 1);
    assert!(flygraph_core::active_claims(&state, 10).is_empty());
    assert!(flygraph_core::ready(&state, 9).is_empty());
    assert_eq!(flygraph_core::ready(&state, 10).len(), 1);
    let oracle_state = to_oracle_store(&state);
    assert_eq!(oracle::active_claims(&oracle_state, 9).len(), 1);
    assert!(oracle::active_claims(&oracle_state, 10).is_empty());
    assert_eq!(
        check(
            &state,
            10,
            &Op::AcquireClaim {
                node: NodeId::new(3),
                holder: "n".to_string(),
                expires_at: 20,
            }
        ),
        None
    );
    assert_eq!(
        oracle::check(
            &oracle_state,
            10,
            &OracleOp::AcquireClaim {
                node: 3,
                holder: "n".to_string(),
                expires_at: 20,
            }
        ),
        None
    );
}

#[test]
fn replay_halts_and_matches_oracle() {
    let logs = [
        vec![event(2, 1, Record::Genesis)],
        vec![event(
            1,
            1,
            Record::Op(Op::AddKind {
                kind: "k".to_string(),
            }),
        )],
        vec![event(1, 1, Record::Genesis), event(2, 2, Record::Genesis)],
        vec![
            event(1, 1, Record::Genesis),
            LogEvent {
                seq: 2,
                timestamp: 2,
                payload: vec![0x00],
            },
        ],
        vec![
            event(1, 1, Record::Genesis),
            event(
                2,
                2,
                Record::Op(Op::AddKind {
                    kind: "k".to_string(),
                }),
            ),
            event(
                3,
                3,
                Record::Op(Op::AddKind {
                    kind: "k".to_string(),
                }),
            ),
        ],
    ];
    for log in logs {
        let got = replay(&log);
        let oracle_log: Vec<OracleEvent> = log.iter().map(to_oracle_event).collect();
        let want = oracle::replay(&oracle_log);
        match (got.fault, want.fault) {
            (Some((seq, reason)), Some((oseq, oreason))) => {
                assert_eq!(seq, oseq);
                assert_eq!(to_oracle_reason(reason), oreason);
            }
            (None, None) => {}
            _ => panic!("fault mismatch"),
        }
        match (got.state, want.state) {
            (Some(state), Some(oracle_state)) => assert_state(&state, &oracle_state),
            (None, None) => {}
            _ => panic!("state mismatch"),
        }
    }
}

#[test]
fn replay_fault_precedes_later_frame_damage() {
    let dir = TempDir::new();
    {
        let mut graph = open_graph(dir.path());
        write_op(
            &mut graph,
            Op::AddKind {
                kind: "k".to_string(),
            },
        );
    }
    {
        let mut store = match Store::open(dir.path()) {
            Ok(store) => store,
            Err(_) => panic!("store"),
        };
        let rejected = event(
            3,
            11,
            Record::Op(Op::AddKind {
                kind: "k".to_string(),
            }),
        );
        if store.append(std::slice::from_ref(&rejected)).is_err() {
            panic!("append rejected");
        }
        let later = event(
            4,
            12,
            Record::Op(Op::AddKind {
                kind: "m".to_string(),
            }),
        );
        if store.append(std::slice::from_ref(&later)).is_err() {
            panic!("append later");
        }
    }
    let mut bytes = match fs::read(log_path(dir.path())) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read"),
    };
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    if fs::write(log_path(dir.path()), &bytes).is_err() {
        panic!("write damage");
    }
    match Graph::open_with_clock(dir.path(), FixedClock::new(10)) {
        Err(CoreError::Replay {
            expected_seq: 3,
            reason: Reason::Rejected(Reject::KindExists),
        }) => {}
        Err(error) => panic!("expected replay fault, got {error}"),
        Ok(_) => panic!("expected replay fault"),
    }
}

#[test]
fn clean_prefix_then_frame_damage_halts() {
    let dir = TempDir::new();
    {
        let mut graph = open_graph(dir.path());
        write_op(
            &mut graph,
            Op::AddKind {
                kind: "k".to_string(),
            },
        );
    }
    let mut bytes = match fs::read(log_path(dir.path())) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read"),
    };
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    if fs::write(log_path(dir.path()), &bytes).is_err() {
        panic!("write damage");
    }
    match Graph::open_with_clock(dir.path(), FixedClock::new(10)) {
        Err(CoreError::Corrupt { .. }) => {}
        Err(error) => panic!("expected corrupt, got {error}"),
        Ok(_) => panic!("expected corrupt"),
    }
}

#[test]
fn failed_write_does_not_commit_state() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    write_op(
        &mut graph,
        Op::AddKind {
            kind: "k".to_string(),
        },
    );
    let before = graph.last_id();
    match graph.write_at(
        Op::AddKind {
            kind: "k".to_string(),
        },
        10,
    ) {
        Err(CoreError::Rejected {
            reject: Reject::KindExists,
            ..
        }) => {}
        other => panic!("expected reject, got {other:?}"),
    }
    match graph.write_batch(&[
        Op::AddKind {
            kind: "m".to_string(),
        },
        Op::AddKind {
            kind: "k".to_string(),
        },
    ]) {
        Err(CoreError::BatchRejected {
            index: 1,
            reject: Reject::KindExists,
            ..
        }) => {}
        other => panic!("expected batch reject, got {other:?}"),
    }
    assert_eq!(graph.last_id(), before);
    match Graph::try_open_with_clock(dir.path(), FixedClock::new(10)) {
        Err(CoreError::Locked) => {}
        Err(error) => panic!("expected locked, got {error}"),
        Ok(_) => panic!("expected locked"),
    }
    drop(graph);
    let reopened = open_graph(dir.path());
    assert_eq!(reopened.last_id(), before);
    assert_eq!(reopened.kinds_of(), vec!["k".to_string()]);
}

#[test]
fn shared_open_is_read_only_and_clock_effective_time() {
    let dir = TempDir::new();
    {
        let mut graph = open_graph(dir.path());
        write_op(
            &mut graph,
            Op::AddKind {
                kind: "k".to_string(),
            },
        );
        assert_eq!(effective_time(graph.state().unwrap_or(&genesis(0)), 3), 10);
    }
    {
        let mut graph = match Graph::open_shared_with_clock(dir.path(), FixedClock::new(20)) {
            Ok(graph) => graph,
            Err(_) => panic!("shared"),
        };
        match graph.write_at(
            Op::AddKind {
                kind: "m".to_string(),
            },
            20,
        ) {
            Err(CoreError::ReadOnly) => {
                assert_eq!(CoreError::ReadOnly.to_string(), "readOnly");
            }
            other => panic!("expected readonly, got {other:?}"),
        }
        assert_eq!(graph.kinds_of(), vec!["k".to_string()]);
    }
}

fn assert_exit_codes() {
    assert_eq!(Category::NotFound.exit_code(), 3);
    assert_eq!(Category::Conflict.exit_code(), 4);
    assert_eq!(Category::Invariant.exit_code(), 5);
    assert_eq!(Category::Storage.exit_code(), 6);
}

fn assert_locked_and_missing() {
    let locked = CoreError::Locked;
    assert_eq!(locked.category(), Category::Conflict);
    assert_eq!(locked.code(), "locked");
    assert_eq!(locked.to_string(), "locked");
    let missing = CoreError::NotFound {
        kind: "node",
        id: 7,
    };
    assert_eq!(missing.category(), Category::NotFound);
}

fn assert_reject_and_replay() {
    let rejected = CoreError::Rejected {
        reject: Reject::NodeHeld,
        detail: None,
    };
    assert_eq!(rejected.category(), Category::Conflict);
    assert_eq!(rejected.category().exit_code(), 4);
    assert_eq!(rejected.expected_seq(), None);
    assert_eq!(rejected.reason(), Some(Reason::Rejected(Reject::NodeHeld)));
    let replay = CoreError::Replay {
        expected_seq: 4,
        reason: Reason::WrongSeq,
    };
    assert_eq!(replay.expected_seq(), Some(4));
    assert_eq!(replay.to_string(), "fault 4 wrongSeq");
}

fn assert_io_error() {
    let io = CoreError::Io { op: "read log" };
    assert_eq!(io.category(), Category::Storage);
    assert_eq!(io.code(), "io");
    assert_eq!(io.to_string(), "io read log");
    assert!(!io.to_string().contains("os error"));
    assert!(std::error::Error::source(&io).is_none());
}

fn assert_display_and_source(error: &CoreError, text: &str, source: Option<&str>) {
    assert_eq!(error.to_string(), text);
    match (std::error::Error::source(error), source) {
        (None, None) => {}
        (Some(inner), Some(want)) => assert_eq!(inner.to_string(), want),
        _ => panic!("source {text}"),
    }
}

fn assert_error_display_and_source() {
    assert_display_and_source(
        &CoreError::InvalidInput { code: "asOf" },
        "invalidInput asOf",
        None,
    );
    assert_display_and_source(
        &CoreError::NotFound {
            kind: "node",
            id: 7,
        },
        "notFound node 7",
        None,
    );
    assert_display_and_source(
        &CoreError::Rejected {
            reject: Reject::NodeHeld,
            detail: None,
        },
        "nodeHeld",
        Some("nodeHeld"),
    );
    assert_display_and_source(
        &CoreError::Replay {
            expected_seq: 4,
            reason: Reason::WrongSeq,
        },
        "fault 4 wrongSeq",
        Some("wrongSeq"),
    );
    assert_display_and_source(&CoreError::Locked, "locked", None);
    assert_display_and_source(&CoreError::BadVersion, "badVersion", None);
    assert_display_and_source(&CoreError::CorruptHeader, "corruptHeader", None);
    assert_display_and_source(
        &CoreError::Corrupt {
            offset: 32,
            damage: flygraph_core::Damage::BadChecksum,
        },
        "badChecksum at 32",
        Some("badChecksum"),
    );
    assert_display_and_source(&CoreError::ReadOnly, "readOnly", None);
    assert_eq!(CoreError::ReadOnly.code(), "readOnly");
    assert_display_and_source(&CoreError::Poisoned, "poisoned", None);
    assert_display_and_source(&CoreError::Torn, "torn", None);
    assert_display_and_source(&CoreError::LegacyStore, "legacyStore", None);
    assert_eq!(CoreError::LegacyStore.code(), "legacyStore");
    assert_eq!(
        CoreError::LegacyStore.category(),
        flygraph_core::Category::InvalidInput
    );
    assert_display_and_source(
        &CoreError::Sequence {
            expected: 2,
            actual: 1,
        },
        "sequence 1 expected 2",
        None,
    );
    assert_display_and_source(&CoreError::SeqExhausted, "sequence exhausted", None);
    assert_display_and_source(
        &CoreError::Frame(flygraph_core::FrameError::Empty),
        "empty",
        Some("empty"),
    );
    assert_eq!(Category::InvalidInput.to_string(), "invalidInput");
    assert_eq!(Category::Storage.as_str(), "storage");
}

fn assert_error_fields() {
    assert_locked_and_missing();
    assert_reject_and_replay();
    assert_io_error();
    assert_error_display_and_source();
}

fn assert_reject_category(reject: Reject, category: Category, exit_code: i32) {
    assert_eq!(reject_category(reject), category);
    let error = CoreError::Rejected {
        reject,
        detail: None,
    };
    assert_eq!(error.category(), category);
    assert_eq!(error.category().exit_code(), exit_code);
}

fn assert_not_found_rejects() {
    for reject in [
        Reject::KindUnknown,
        Reject::NodeUnknown,
        Reject::EdgeUnknown,
        Reject::EndpointUnknown,
        Reject::ClaimNodeUnknown,
        Reject::ClaimUnknown,
    ] {
        assert_reject_category(reject, Category::NotFound, 3);
    }
}

fn assert_conflict_rejects() {
    assert_reject_category(Reject::NodeHeld, Category::Conflict, 4);
    assert_reject_category(Reject::ClaimExpired, Category::Conflict, 4);
    assert_reject_category(Reject::KeyExists, Category::Conflict, 4);
    assert_reject_category(Reject::EdgeExists, Category::Conflict, 4);
}

fn assert_invariant_rejects() {
    for reject in [
        Reject::TooLarge,
        Reject::IdsExhausted,
        Reject::ClockRewind,
        Reject::EmptyKind,
        Reject::KindWasRetired,
        Reject::KindExists,
        Reject::KindAlreadyRetired,
        Reject::EmptyKey,
        Reject::KeyWasRetired,
        Reject::KindInactive,
        Reject::NodeRetired,
        Reject::NodeKindNotPresent,
        Reject::EdgeRetired,
        Reject::EndpointRetired,
        Reject::ClaimNodeRetired,
        Reject::ExpiryNotFuture,
        Reject::ClaimAlreadyRetired,
        Reject::TransferNodeRetired,
    ] {
        assert_reject_category(reject, Category::Invariant, 5);
    }
}

#[test]
fn error_categories_and_codes() {
    assert_exit_codes();
    assert_error_fields();
}

#[test]
fn reject_variants_map_to_archive_categories() {
    assert_not_found_rejects();
    assert_conflict_rejects();
    assert_invariant_rejects();
}

#[test]
fn write_event_uses_effective_time() {
    let state = genesis(10);
    let (event, next) = match write_event(
        &state,
        3,
        &Op::AddKind {
            kind: "k".to_string(),
        },
    ) {
        Ok(pair) => pair,
        Err(_) => panic!("write event"),
    };
    assert_eq!(event.timestamp, 10);
    assert_eq!(next.last_time(), 10);
    let observed = as_of(&next, 2);
    assert_eq!(observed.last_id(), 2);
}

#[test]
fn header_only_file_opens_with_genesis() {
    let dir = TempDir::new();
    if fs::create_dir_all(dir.path()).is_err() {
        panic!("dir");
    }
    if fs::write(dir.path().join("lock"), []).is_err() {
        panic!("lock");
    }
    if fs::write(log_path(dir.path()), encode_header(log_header())).is_err() {
        panic!("header");
    }
    match Graph::open_with_clock(dir.path(), FixedClock::new(10)) {
        Err(CoreError::HeaderOnly) => {}
        Ok(_) => panic!("header only open"),
        Err(_) => panic!("header only error"),
    }
    let graph = match Graph::create_with_clock(dir.path(), FixedClock::new(10)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
    };
    assert_eq!(graph.last_id(), 1);
    assert!(graph.created());
}

fn assert_reject(setup: &[Op], op: Op, ts: i64, want: Reject) {
    let mut state = genesis(1);
    let mut oracle_state = oracle::genesis(1);
    for seed in setup {
        state = match step(&state, 2, seed) {
            Ok(next) => next,
            Err(reject) => panic!("setup {reject}"),
        };
        oracle_state = match oracle::step(&oracle_state, 2, &to_oracle_op(seed)) {
            Ok(next) => next,
            Err(_) => panic!("oracle setup"),
        };
    }
    assert_eq!(check(&state, ts, &op), Some(want));
    assert_eq!(
        oracle::check(&oracle_state, ts, &to_oracle_op(&op)),
        Some(to_oracle_reject(want))
    );
}

fn person_kind() -> Op {
    Op::AddKind {
        kind: "person".to_string(),
    }
}

fn knows_kind() -> Op {
    Op::AddKind {
        kind: "knows".to_string(),
    }
}

fn person_node() -> Op {
    Op::CreateNode {
        key: None,
        kind: "person".to_string(),
        value: None,
    }
}

#[test]
fn dense_graph_creates_edges_claims_and_transfers() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    write_op(&mut graph, person_kind());
    write_op(&mut graph, knows_kind());
    write_op(&mut graph, person_node());
    write_op(&mut graph, person_node());
    write_op(
        &mut graph,
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
    );
    write_op(
        &mut graph,
        Op::AcquireClaim {
            node: NodeId::new(4),
            holder: "h".to_string(),
            expires_at: 40,
        },
    );
    write_op(
        &mut graph,
        Op::TransferClaim {
            old: ClaimId::new(7),
            holder: "n".to_string(),
            expires_at: 80,
        },
    );
    assert_eq!(graph.active_edges().len(), 1);
    assert_eq!(graph.active_claims(10).len(), 1);
    assert_eq!(graph.active_claims(10)[0].claim.get(), 8);
}

#[test]
fn label_edge_retired_endpoint_is_rejected() {
    let setup = [
        person_kind(),
        knows_kind(),
        person_node(),
        person_node(),
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
        Op::RetireNode {
            node: NodeId::new(4),
        },
    ];
    assert_reject(
        &setup,
        Op::LabelEdge {
            edge: EdgeId::new(6),
            kind: "knows".to_string(),
        },
        2,
        Reject::EndpointRetired,
    );
}

#[test]
fn claim_on_one_node_does_not_block_another() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    write_op(&mut graph, person_kind());
    write_op(&mut graph, person_node());
    write_op(&mut graph, person_node());
    write_op(
        &mut graph,
        Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "a".to_string(),
            expires_at: 50,
        },
    );
    write_op(
        &mut graph,
        Op::AcquireClaim {
            node: NodeId::new(4),
            holder: "b".to_string(),
            expires_at: 50,
        },
    );
    assert_eq!(graph.active_claims(10).len(), 2);
    match graph.write_at(
        Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "c".to_string(),
            expires_at: 60,
        },
        10,
    ) {
        Err(CoreError::Rejected {
            reject: Reject::NodeHeld,
            ..
        }) => {}
        other => panic!("expected nodeHeld, got {other:?}"),
    }
}

#[test]
fn transfer_claim_error_paths_match_oracle() {
    let held = [
        person_kind(),
        person_node(),
        Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "h".to_string(),
            expires_at: 9,
        },
    ];
    let mut retired = held.to_vec();
    retired.push(Op::RetireClaim {
        claim: ClaimId::new(4),
    });
    assert_reject(
        &retired,
        Op::TransferClaim {
            old: ClaimId::new(4),
            holder: "n".to_string(),
            expires_at: 12,
        },
        2,
        Reject::ClaimAlreadyRetired,
    );
    assert_reject(
        &held,
        Op::TransferClaim {
            old: ClaimId::new(4),
            holder: "n".to_string(),
            expires_at: 2,
        },
        2,
        Reject::ExpiryNotFuture,
    );
    let mut node_retired = held.to_vec();
    node_retired.push(Op::RetireNode {
        node: NodeId::new(3),
    });
    assert_reject(
        &node_retired,
        Op::TransferClaim {
            old: ClaimId::new(4),
            holder: "n".to_string(),
            expires_at: 12,
        },
        2,
        Reject::TransferNodeRetired,
    );
    assert_reject(
        &held,
        Op::TransferClaim {
            old: ClaimId::new(4),
            holder: "n".to_string(),
            expires_at: 12,
        },
        9,
        Reject::ClaimExpired,
    );
}

#[test]
fn endpoint_sides_and_reject_precedence() {
    let base = [person_kind(), knows_kind(), person_node(), person_node()];
    assert_reject(
        &base,
        Op::CreateEdge {
            src: NodeId::new(9),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
        2,
        Reject::EndpointUnknown,
    );
    assert_reject(
        &base,
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(9),
            kind: "knows".to_string(),
        },
        2,
        Reject::EndpointUnknown,
    );
    let mut src_retired = base.to_vec();
    src_retired.push(Op::RetireNode {
        node: NodeId::new(4),
    });
    assert_reject(
        &src_retired,
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
        2,
        Reject::EndpointRetired,
    );
    let mut dst_retired = base.to_vec();
    dst_retired.push(Op::RetireNode {
        node: NodeId::new(5),
    });
    assert_reject(
        &dst_retired,
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
        2,
        Reject::EndpointRetired,
    );
    let huge = "x".repeat(MAX_PAYLOAD);
    assert_reject(
        &[person_kind()],
        Op::AddKind { kind: huge },
        2,
        Reject::TooLarge,
    );
    assert_reject(
        &[person_kind()],
        Op::SetNodeKind {
            node: NodeId::new(9),
            kind: "missing".to_string(),
            value: None,
        },
        2,
        Reject::KindInactive,
    );
    assert_reject(
        &base,
        Op::CreateEdge {
            src: NodeId::new(9),
            dst: NodeId::new(4),
            kind: "knows".to_string(),
        },
        2,
        Reject::EndpointUnknown,
    );
    let mut retired_unknown = base.to_vec();
    retired_unknown.push(Op::RetireNode {
        node: NodeId::new(4),
    });
    assert_reject(
        &retired_unknown,
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(9),
            kind: "knows".to_string(),
        },
        2,
        Reject::EndpointUnknown,
    );
}

#[cfg(unix)]
#[test]
fn failed_graph_append_poisons_and_keeps_state() {
    if std::env::var_os("FLYGRAPH_CORE_POISON_CHILD").is_some() {
        poison_graph_child();
        return;
    }
    let dir = TempDir::new();
    let exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(_) => panic!("exe"),
    };
    let output = Command::new("bash")
        .arg("-c")
        .arg("trap '' XFSZ; ulimit -f 1; \"$FLYGRAPH_TEST_BIN\" --exact failed_graph_append_poisons_and_keeps_state --nocapture")
        .env("FLYGRAPH_CORE_POISON_CHILD", "1")
        .env("FLYGRAPH_TEST_BIN", &exe)
        .env("FLYGRAPH_CORE_POISON_DIR", dir.path())
        .output();
    match output {
        Ok(done) if done.status.success() => {}
        Ok(done) => panic!("child {}", String::from_utf8_lossy(&done.stderr)),
        Err(_) => panic!("child"),
    }
}

#[cfg(unix)]
fn assert_poisoned_writes(graph: &mut Graph) {
    match graph.write_at(
        Op::AddKind {
            kind: "k".to_string(),
        },
        10,
    ) {
        Err(CoreError::Poisoned) => {}
        other => panic!("expected poisoned before reject, got {other:?}"),
    }
    match graph.write_at(
        Op::AddKind {
            kind: "m".to_string(),
        },
        10,
    ) {
        Err(CoreError::Poisoned) => {}
        other => panic!("expected poisoned, got {other:?}"),
    }
}

#[cfg(unix)]
fn poison_graph_child() {
    let dir = match std::env::var_os("FLYGRAPH_CORE_POISON_DIR") {
        Some(path) => PathBuf::from(path),
        None => panic!("dir"),
    };
    let mut graph = open_graph(&dir);
    write_op(
        &mut graph,
        Op::AddKind {
            kind: "k".to_string(),
        },
    );
    let before_id = graph.last_id();
    let before_kinds = graph.kinds_of();
    match graph.write_at(
        Op::AddKind {
            kind: "x".repeat(2000),
        },
        10,
    ) {
        Err(CoreError::Io { .. }) => {}
        Ok(_) => panic!("limit"),
        Err(error) => panic!("write {error}"),
    }
    assert_eq!(graph.last_id(), before_id);
    assert_eq!(graph.kinds_of(), before_kinds);
    assert_poisoned_writes(&mut graph);
    assert_eq!(graph.last_id(), before_id);
    drop(graph);
    let graph = open_graph(&dir);
    assert_eq!(graph.last_id(), before_id);
    assert_eq!(graph.kinds_of(), before_kinds);
    drop(graph);
    let mut graph = open_graph(&dir);
    write_op(
        &mut graph,
        Op::AddKind {
            kind: "m".to_string(),
        },
    );
    assert_eq!(graph.kinds_of(), vec!["k".to_string(), "m".to_string()]);
}

#[test]
fn torn_tail_recovers_then_replays() {
    let dir = TempDir::new();
    {
        let mut graph = open_graph(dir.path());
        write_op(
            &mut graph,
            Op::AddKind {
                kind: "k".to_string(),
            },
        );
    }
    let extra = framed(&[event(
        3,
        11,
        Record::Op(Op::AddKind {
            kind: "m".to_string(),
        }),
    )]);
    let mut cut = 1;
    while cut < extra.len() {
        let dir = TempDir::new();
        {
            let mut graph = open_graph(dir.path());
            write_op(
                &mut graph,
                Op::AddKind {
                    kind: "k".to_string(),
                },
            );
        }
        append_log(dir.path(), &extra[..cut]);
        let graph = open_graph(dir.path());
        assert_eq!(graph.last_id(), 2);
        assert_eq!(graph.kinds_of(), vec!["k".to_string()]);
        cut += 1;
    }
}

#[test]
fn retired_kind_and_label_edge_retired_match_oracle() {
    let setup = [
        person_kind(),
        Op::RetireKind {
            kind: "person".to_string(),
        },
    ];
    assert_reject(
        &setup,
        Op::CreateNode {
            key: None,
            kind: "person".to_string(),
            value: None,
        },
        2,
        Reject::KindInactive,
    );
    assert_reject(
        &setup,
        Op::SetNodeKind {
            node: NodeId::new(3),
            kind: "person".to_string(),
            value: None,
        },
        2,
        Reject::KindInactive,
    );
    let edge_setup = [
        person_kind(),
        knows_kind(),
        person_node(),
        person_node(),
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
        Op::RetireEdge {
            edge: EdgeId::new(6),
        },
    ];
    assert_reject(
        &edge_setup,
        Op::LabelEdge {
            edge: EdgeId::new(6),
            kind: "knows".to_string(),
        },
        2,
        Reject::EdgeRetired,
    );
}

fn oracle_ready_len(state: &State, ts: i64) -> usize {
    let oracle_state = to_oracle_store(state);
    oracle::active_nodes(&oracle_state)
        .into_iter()
        .filter(|node| {
            !oracle::active_claims(&oracle_state, ts)
                .iter()
                .any(|claim| claim.node == node.node)
        })
        .count()
}

#[test]
fn free_as_of_zero_and_graph_observe() {
    let state = genesis(10);
    let slice = as_of(&state, 0);
    assert!(slice.events().is_empty());
    assert!(slice.kinds().is_empty());
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    write_op(&mut graph, person_kind());
    write_op(&mut graph, person_node());
    write_op(
        &mut graph,
        Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "h".to_string(),
            expires_at: 40,
        },
    );
    match graph.as_of(EventId::new(0)) {
        Err(CoreError::InvalidInput { code: "asOf" }) => {}
        _ => panic!("as_of zero"),
    }
    assert_observed_claim_boundary(&graph);
}

fn assert_observed_claim_boundary(graph: &Graph) {
    let observed = graph.observe(10);
    assert_eq!(observed.kinds, vec!["person".to_string()]);
    assert_eq!(observed.nodes.len(), 1);
    assert_eq!(observed.claims.len(), 1);
    let later = graph.observe(40);
    assert!(later.claims.is_empty());
    assert_eq!(graph.ready(10).len(), 0);
    assert_eq!(graph.ready(40).len(), 1);
    let state = match graph.state() {
        Some(state) => state,
        None => panic!("state"),
    };
    assert_eq!(
        flygraph_core::ready(state, 10).len(),
        oracle_ready_len(state, 10)
    );
}

#[test]
fn parallel_edge_retire_then_edge_exists() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    write_op(&mut graph, person_kind());
    write_op(&mut graph, knows_kind());
    write_op(&mut graph, person_node());
    write_op(&mut graph, person_node());
    let first = write_op(
        &mut graph,
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
    );
    write_op(
        &mut graph,
        Op::RetireEdge {
            edge: EdgeId::new(first.get()),
        },
    );
    let second = write_op(
        &mut graph,
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "knows".to_string(),
        },
    );
    assert_ne!(first, second);
    match graph.write(Op::CreateEdge {
        src: NodeId::new(4),
        dst: NodeId::new(5),
        kind: "knows".to_string(),
    }) {
        Err(CoreError::Rejected {
            reject: Reject::EdgeExists,
            ..
        }) => {}
        other => panic!("edge exists {other:?}"),
    }
    let state = match graph.state() {
        Some(state) => state,
        None => panic!("state"),
    };
    let oracle_state = to_oracle_store(state);
    assert_eq!(
        graph.edges_filtered(Some("knows"), Some(NodeId::new(4)), Some(NodeId::new(5))),
        flygraph_core::edges_filtered(
            state,
            Some("knows"),
            Some(NodeId::new(4)),
            Some(NodeId::new(5))
        )
    );
    assert_eq!(
        oracle::edges_filtered(&oracle_state, Some("knows".to_string()), Some(4), Some(5)).len(),
        1
    );
}

#[test]
fn graph_nodes_filtered_rejects_non_matching_value() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    write_op(&mut graph, person_kind());
    write_op(
        &mut graph,
        Op::CreateNode {
            key: None,
            kind: "person".to_string(),
            value: Some("ada".to_string()),
        },
    );
    write_op(
        &mut graph,
        Op::CreateNode {
            key: None,
            kind: "person".to_string(),
            value: Some("bob".to_string()),
        },
    );
    let matched = graph.nodes_filtered(&[], &[], &[], Some("person"), Some("ada"));
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].node.get(), 3);
    let missed = graph.nodes_filtered(&[], &[], &[], Some("person"), Some("cara"));
    assert!(missed.is_empty());
    let state = match graph.state() {
        Some(state) => state,
        None => panic!("state"),
    };
    let oracle_state = to_oracle_store(state);
    assert_eq!(
        missed.len(),
        oracle::nodes_filtered(
            &oracle_state,
            &[],
            &[],
            &[],
            Some("person".to_string()),
            Some("cara".to_string())
        )
        .len()
    );
}

#[test]
fn graph_ready_filtered_honors_all_of() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    write_op(&mut graph, person_kind());
    write_op(
        &mut graph,
        Op::AddKind {
            kind: "ready".to_string(),
        },
    );
    write_op(&mut graph, person_node());
    write_op(&mut graph, person_node());
    write_op(
        &mut graph,
        Op::SetNodeKind {
            node: NodeId::new(4),
            kind: "ready".to_string(),
            value: None,
        },
    );
    let both = graph.ready_filtered(10, &[], &[], &["person", "ready"], &[], &[]);
    assert_eq!(both.len(), 1);
    assert_eq!(both[0].node.get(), 4);
    let person_only = graph.ready_filtered(10, &[], &[], &["person"], &[], &[]);
    assert_eq!(person_only.len(), 2);
    let state = match graph.state() {
        Some(state) => state,
        None => panic!("state"),
    };
    let oracle_state = to_oracle_store(state);
    let oracle_both = oracle::ready_filtered(
        &oracle_state,
        10,
        &[],
        &[],
        &["person".to_string(), "ready".to_string()],
        &[],
        &[],
    );
    assert_eq!(both.len(), oracle_both.len());
    assert_eq!(both[0].node.get(), oracle_both[0].node);
}

#[test]
fn locked_node_ref_and_expect_last_id() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    seed_ref_kinds(&mut graph);
    write_ref_batch(&mut graph);
    assert_mine_title(&graph);
    assert_expect_mismatch(&mut graph);
    assert_missing_key_ref(&mut graph);
    assert_batch_op_errors(&mut graph);
    retire_mine_and_reject_key(&mut graph);
}

fn seed_ref_kinds(graph: &mut Graph) {
    write_op(
        graph,
        Op::AddKind {
            kind: "task".to_string(),
        },
    );
    write_op(
        graph,
        Op::AddKind {
            kind: "title".to_string(),
        },
    );
}

fn write_ref_batch(graph: &mut Graph) {
    let ids = match graph.write_batch_ref(&[
        WriteOp::CreateNode {
            key: Some("mine".to_string()),
            kind: "task".to_string(),
            value: None,
        },
        WriteOp::SetNodeKind {
            node: NodeRef::Key("mine".to_string()),
            kind: "title".to_string(),
            value: Some("ok".to_string()),
        },
        WriteOp::SetNodeKind {
            node: NodeRef::BatchOp(0),
            kind: "task".to_string(),
            value: Some("again".to_string()),
        },
    ]) {
        Ok(ids) => ids,
        Err(_) => panic!("ref batch"),
    };
    assert_eq!(ids.len(), 3);
}

fn assert_mine_title(graph: &Graph) {
    match graph.node_by_key("mine") {
        Some(view) => {
            assert!(
                view.kinds
                    .iter()
                    .any(|pair| pair.0 == "title" && pair.1.as_deref() == Some("ok"))
            );
        }
        None => panic!("mine"),
    }
}

fn assert_expect_mismatch(graph: &mut Graph) {
    let last = graph.last_id();
    match graph.write_batch_ref_expect(
        &[WriteOp::AddKind {
            kind: "other".to_string(),
        }],
        Some(last + 1),
    ) {
        Err(CoreError::LastIdMismatch { expected, actual }) => {
            assert_eq!(expected, last + 1);
            assert_eq!(actual, last);
            assert_eq!(
                CoreError::LastIdMismatch { expected, actual }.category(),
                Category::Conflict
            );
        }
        other => panic!("expect last id {other:?}"),
    }
}

fn assert_missing_key_ref(graph: &mut Graph) {
    match graph.write_batch_ref(&[WriteOp::SetNodeKind {
        node: NodeRef::Key("missing".to_string()),
        kind: "title".to_string(),
        value: None,
    }]) {
        Err(CoreError::KeyMissing { key, index }) => {
            assert_eq!(key, "missing");
            assert_eq!(index, Some(0));
        }
        other => panic!("missing key {other:?}"),
    }
}

fn assert_batch_op_errors(graph: &mut Graph) {
    match graph.write_batch_ref(&[
        WriteOp::AddKind {
            kind: "skip".to_string(),
        },
        WriteOp::RetireNode {
            node: NodeRef::BatchOp(0),
        },
    ]) {
        Err(CoreError::BatchRef {
            index: 1,
            code: "batchOpKind",
            ..
        }) => {}
        other => panic!("batch op kind {other:?}"),
    }
    match graph.write_batch_ref(&[WriteOp::RetireNode {
        node: NodeRef::BatchOp(0),
    }]) {
        Err(CoreError::BatchRef {
            index: 0,
            code: "batchOpRange",
            ..
        }) => {}
        other => panic!("batch op range {other:?}"),
    }
}

fn retire_mine_and_reject_key(graph: &mut Graph) {
    let mine = match graph.node_by_key("mine") {
        Some(view) => view.node,
        None => panic!("mine id"),
    };
    write_op(graph, Op::RetireNode { node: mine });
    match graph.write_batch_ref(&[WriteOp::SetNodeKind {
        node: NodeRef::Key("mine".to_string()),
        kind: "title".to_string(),
        value: None,
    }]) {
        Err(CoreError::KeyRetired { key, id, .. }) => {
            assert_eq!(key, "mine");
            assert_ne!(id, 0);
        }
        other => panic!("retired key {other:?}"),
    }
}

#[test]
fn failed_batch_op_rolls_back_state_and_log() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    seed_rollback_graph(&mut graph);
    let before_state = match graph.state() {
        Some(state) => state.clone(),
        None => panic!("state"),
    };
    let before_log = read_log(dir.path());
    reject_rollback_batch(&mut graph);
    match graph.state() {
        Some(state) => assert_eq!(state, &before_state),
        None => panic!("state after reject"),
    }
    assert_eq!(read_log(dir.path()), before_log);
    assert_rollback_index_clean(&graph);
    assert_rollback_followup(&mut graph);
}

fn seed_rollback_graph(graph: &mut Graph) {
    write_op(
        graph,
        Op::AddKind {
            kind: "task".to_string(),
        },
    );
    write_op(
        graph,
        Op::CreateNode {
            key: Some("keep".to_string()),
            kind: "task".to_string(),
            value: Some("v".to_string()),
        },
    );
}

fn staged_rollback_ops() -> Vec<Op> {
    vec![
        Op::AddKind {
            kind: "note".to_string(),
        },
        Op::AddKind {
            kind: "link".to_string(),
        },
        Op::CreateNode {
            key: Some("next".to_string()),
            kind: "task".to_string(),
            value: Some("w".to_string()),
        },
        Op::CreateNode {
            key: Some("other".to_string()),
            kind: "task".to_string(),
            value: Some("x".to_string()),
        },
        Op::CreateEdge {
            src: NodeId::new(6),
            dst: NodeId::new(7),
            kind: "link".to_string(),
        },
        Op::AcquireClaim {
            node: NodeId::new(6),
            holder: "holder".to_string(),
            expires_at: 40,
        },
    ]
}

fn read_log(dir: &Path) -> Vec<u8> {
    match fs::read(log_path(dir)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read"),
    }
}

fn reject_rollback_batch(graph: &mut Graph) {
    let mut ops = staged_rollback_ops();
    ops.push(Op::AddKind {
        kind: "task".to_string(),
    });
    ops.push(Op::CreateNode {
        key: Some("later".to_string()),
        kind: "task".to_string(),
        value: None,
    });
    match graph.write_batch(&ops) {
        Err(CoreError::BatchRejected {
            index: 6,
            reject: Reject::KindExists,
            ..
        }) => {}
        other => panic!("batch reject {other:?}"),
    }
}

fn assert_missing_key(graph: &Graph, key: &str) {
    match graph.key_lookup(key) {
        flygraph_core::KeyLookup::Missing => {}
        other => panic!("{key} key {other:?}"),
    }
    match graph.node_by_key(key) {
        None => {}
        Some(_) => panic!("{key} leaked"),
    }
}

fn assert_rollback_index_clean(graph: &Graph) {
    assert_missing_key(graph, "next");
    assert_missing_key(graph, "other");
    assert!(graph.list_edges(&[]).is_empty());
    assert!(graph.active_claims(10).is_empty());
    let ready = graph.ready(10);
    assert_eq!(ready.len(), 1);
    match ready.first() {
        Some(view) => assert_eq!(view.key.as_deref(), Some("keep")),
        None => panic!("ready"),
    }
    match graph.node_by_key("keep") {
        Some(view) => assert_eq!(view.node.get(), 3),
        None => panic!("keep"),
    }
}

fn assert_rollback_followup(graph: &mut Graph) {
    assert_rollback_index_clean(graph);
    match graph.write_batch(&staged_rollback_ops()) {
        Ok(ids) => assert_eq!(ids.len(), 6),
        Err(_) => panic!("restage"),
    }
    assert_eq!(
        graph.kinds_of(),
        vec!["task".to_string(), "note".to_string(), "link".to_string()]
    );
    match graph.node_by_key("next") {
        Some(view) => assert_eq!(
            view.kinds,
            vec![("task".to_string(), Some("w".to_string()))]
        ),
        None => panic!("next"),
    }
    match graph.node_by_key("other") {
        Some(_) => {}
        None => panic!("other"),
    }
    assert_eq!(graph.list_edges(&[]).len(), 1);
    assert_eq!(graph.active_claims(10).len(), 1);
    match graph.node_by_key("later") {
        None => {}
        Some(_) => panic!("later leaked"),
    }
}

fn seed_expiring_claim(graph: &mut Graph) -> EventId {
    write_op(graph, person_kind());
    write_op(graph, person_node());
    write_op(
        graph,
        Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "h".to_string(),
            expires_at: 20,
        },
    )
}

fn assert_status_boundaries(state: &State, claim: EventId) {
    let row = match flygraph_core::claim_of(state, ClaimId::new(claim.get())) {
        Some(row) => row,
        None => panic!("claim"),
    };
    assert_eq!(
        flygraph_core::observed_claim_status(row, 19),
        flygraph_core::ObservedClaimStatus::Leased
    );
    assert_eq!(
        flygraph_core::observed_claim_status(row, 20),
        flygraph_core::ObservedClaimStatus::Expired
    );
    assert_eq!(
        flygraph_core::observed_claim_status(row, 21),
        flygraph_core::ObservedClaimStatus::Expired
    );
}

fn assert_historical_observers(graph: &Graph, claim: EventId, state: &State) {
    let slice = match graph.as_of(claim) {
        Ok(slice) => slice,
        Err(_) => panic!("as_of"),
    };
    let historical = flygraph_core::observation_time(&slice, 99, true);
    assert_eq!(historical, slice.last_time());
    assert_eq!(flygraph_core::active_claims(&slice, historical).len(), 1);
    assert_eq!(flygraph_core::ready(&slice, historical).len(), 0);
    assert!(flygraph_core::active_claims(state, 99).is_empty());
    assert_eq!(flygraph_core::ready(state, 99).len(), 1);
    assert_eq!(
        flygraph_core::observation_time(state, 99, false),
        flygraph_core::effective_time(state, 99)
    );
}

#[test]
fn observed_claim_status_and_as_of_time_ignore_later_clock() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    let claim = seed_expiring_claim(&mut graph);
    let state = match graph.state() {
        Some(state) => state.clone(),
        None => panic!("state"),
    };
    assert_status_boundaries(&state, claim);
    assert_historical_observers(&graph, claim, &state);
}

#[test]
fn retiring_claimed_node_hides_claim_until_as_of() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    write_op(&mut graph, person_kind());
    write_op(&mut graph, person_node());
    let claim = write_op(
        &mut graph,
        Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "h".to_string(),
            expires_at: 40,
        },
    );
    write_op(
        &mut graph,
        Op::RetireNode {
            node: NodeId::new(3),
        },
    );
    assert!(graph.active_claims(10).is_empty());
    let slice = match graph.as_of(claim) {
        Ok(slice) => slice,
        Err(_) => panic!("as_of"),
    };
    assert_eq!(flygraph_core::active_claims(&slice, 10).len(), 1);
}

#[test]
fn graph_open_refuses_legacy_db() {
    let dir = TempDir::new();
    if fs::create_dir_all(dir.path()).is_err() {
        panic!("dir");
    }
    if fs::write(dir.path().join("flygraph.db"), b"sqlite").is_err() {
        panic!("legacy db");
    }
    match Graph::open_with_clock(dir.path(), FixedClock::new(10)) {
        Err(CoreError::LegacyStore) => {}
        Ok(_) => panic!("legacy graph"),
        Err(_) => panic!("legacy graph error"),
    }
    if dir.path().join("log").exists() {
        panic!("legacy graph wrote log");
    }
}
