use flygraph_core::{
    ClaimId, CoreError, EdgeId, EventId, FixedClock, Graph, NodeId, Op, Reject, State, check,
    replay, step,
};
use flygraph_store::{Store, log_path};
use flygraph_tests::oracle::{
    self, ClaimStatus as OracleClaimStatus, EdgeEntry as OracleEdgeEntry,
    KindAction as OracleKindAction, LogEvent as OracleEvent, NodeAction as OracleNodeAction,
    NodeKindAction as OracleNodeKindAction, Op as OracleOp, Reject as OracleReject,
    Store as OracleStore,
};
use proptest::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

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
            .nodes
            .iter()
            .map(|row| oracle::NodeRow {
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
            .node_kinds
            .iter()
            .map(|row| oracle::NodeKindRow {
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

fn refs(items: &[String]) -> Vec<&str> {
    items.iter().map(String::as_str).collect()
}

fn assert_nodes(got: &[flygraph_core::NodeView], want: &[oracle::NodeView]) {
    assert_eq!(got.len(), want.len());
    for (left, right) in got.iter().zip(want.iter()) {
        assert_eq!(left.node.get(), right.node);
        assert_eq!(left.key, right.key);
        assert_eq!(left.kinds, right.kinds);
    }
}

fn assert_edges(got: &[flygraph_core::EdgeView], want: &[oracle::EdgeView]) {
    assert_eq!(got.len(), want.len());
    for (left, right) in got.iter().zip(want.iter()) {
        assert_eq!(left.edge.get(), right.edge);
        assert_eq!(left.src.get(), right.src);
        assert_eq!(left.dst.get(), right.dst);
        assert_eq!(left.kind, right.kind);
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

fn entity_name(kind: flygraph_core::EntityType) -> &'static str {
    kind.as_str()
}

fn oracle_entity_name(kind: oracle::EntityType) -> &'static str {
    match kind {
        oracle::EntityType::Genesis => "genesis",
        oracle::EntityType::Vocab => "vocab",
        oracle::EntityType::RetiredVocab => "retiredVocab",
        oracle::EntityType::Node => "node",
        oracle::EntityType::RetiredNode => "retiredNode",
        oracle::EntityType::Edge => "edge",
        oracle::EntityType::RetiredEdge => "retiredEdge",
        oracle::EntityType::Claim => "claim",
        oracle::EntityType::RetiredClaim => "retiredClaim",
        oracle::EntityType::Event => "event",
        oracle::EntityType::Unknown => "unknown",
    }
}

fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

fn assert_base_observers(state: &State, oracle_state: &OracleStore, ts: i64) {
    assert_eq!(to_oracle_store(state), *oracle_state);
    assert_eq!(
        flygraph_core::kinds_of(state),
        oracle::kinds_of(oracle_state)
    );
    assert_nodes(
        &flygraph_core::active_nodes(state),
        &oracle::active_nodes(oracle_state),
    );
    assert_edges(
        &flygraph_core::active_edges(state),
        &oracle::active_edges(oracle_state),
    );
    assert_claims(state, oracle_state, ts);
    assert_nodes(
        &flygraph_core::ready(state, ts),
        &oracle::ready(oracle_state, ts),
    );
}

fn assert_filtered_observers(state: &State, oracle_state: &OracleStore, ts: i64, kinds: &[String]) {
    let kind_refs = refs(kinds);
    let include: Vec<&str> = kind_refs.iter().copied().take(1).collect();
    let exclude: Vec<&str> = kind_refs.iter().copied().skip(1).take(1).collect();
    let done: Vec<&str> = kind_refs.iter().copied().take(1).collect();
    assert_nodes(
        &flygraph_core::ready_filtered(state, ts, &kind_refs, &done, &[], &include, &exclude),
        &oracle::ready_filtered(
            oracle_state,
            ts,
            kinds,
            &owned(&done),
            &[],
            &owned(&include),
            &owned(&exclude),
        ),
    );
    assert_nodes(
        &flygraph_core::nodes_filtered(state, &[], &include, &exclude, None, None),
        &oracle::nodes_filtered(
            oracle_state,
            &[],
            &owned(&include),
            &owned(&exclude),
            None,
            None,
        ),
    );
    assert_nodes(
        &flygraph_core::nodes_by_value(state, None, "v"),
        &oracle::nodes_by_value(oracle_state, None, "v"),
    );
    assert_nodes(
        &flygraph_core::unclaimed_filtered(state, ts, &include, &exclude),
        &oracle::unclaimed_filtered(oracle_state, ts, &[], &owned(&include), &owned(&exclude)),
    );
    assert_edges(
        &flygraph_core::edges_filtered(state, include.first().copied(), None, None),
        &oracle::edges_filtered(
            oracle_state,
            include.first().map(|name| (*name).to_string()),
            None,
            None,
        ),
    );
    let got_claims = flygraph_core::claims_filtered(state, ts, None);
    let want_claims = oracle::claims_filtered(oracle_state, ts, None);
    assert_eq!(got_claims.len(), want_claims.len());
}

fn assert_unknown_and_types(state: &State, oracle_state: &OracleStore, kinds: &[String]) {
    let names: Vec<&str> = kinds
        .iter()
        .map(String::as_str)
        .chain(["missing"])
        .collect();
    assert_eq!(
        flygraph_core::unknown_kinds(state, &names),
        oracle::unknown_kinds(oracle_state, &owned(&names))
    );
    let mut id = 0;
    while id <= state.last_id() + 1 {
        assert_eq!(
            entity_name(flygraph_core::entity_type(state, EventId::new(id))),
            oracle_entity_name(oracle::entity_type(oracle_state, id))
        );
        id += 1;
    }
}

fn assert_observers(state: &State, oracle_state: &OracleStore, ts: i64, kinds: &[String]) {
    assert_base_observers(state, oracle_state, ts);
    assert_filtered_observers(state, oracle_state, ts, kinds);
    assert_unknown_and_types(state, oracle_state, kinds);
    if let Some(view) = flygraph_core::active_nodes(state).first()
        && let Some(key) = &view.key
    {
        let got = flygraph_core::node_by_key(state, key);
        let want = oracle::node_by_key(oracle_state, key);
        match (got, want) {
            (Some(left), Some(right)) => {
                assert_eq!(left.node.get(), right.node);
                assert_eq!(left.key, right.key);
                assert_eq!(left.kinds, right.kinds);
            }
            (None, None) => {}
            _ => panic!("node_by_key"),
        }
    }
}

fn observe_times(last: i64) -> [i64; 4] {
    [last.saturating_sub(1), last, last + 1, last + 25]
}

#[derive(Clone, Debug)]
struct Choice {
    tag: u8,
    pick: u8,
    alt: u8,
    text: String,
    expires: i64,
    spoil: bool,
}

fn arb_choice() -> impl Strategy<Value = Choice> {
    (
        0u8..12,
        any::<u8>(),
        any::<u8>(),
        "[a-c]{1,3}",
        0i64..24,
        prop::bool::weighted(0.2),
    )
        .prop_map(|(tag, pick, alt, text, expires, spoil)| Choice {
            tag,
            pick,
            alt,
            text,
            expires,
            spoil,
        })
}

fn pick_u64(ids: &[u64], pick: u8, fallback: u64) -> u64 {
    if ids.is_empty() {
        fallback
    } else {
        ids[usize::from(pick) % ids.len()]
    }
}

fn pick_text(items: &[String], pick: u8, fallback: &str) -> String {
    if items.is_empty() {
        fallback.to_string()
    } else {
        items[usize::from(pick) % items.len()].clone()
    }
}

fn live_kinds(state: &OracleStore) -> Vec<String> {
    oracle::kinds_of(state)
}

fn live_nodes(state: &OracleStore) -> Vec<u64> {
    oracle::active_nodes(state)
        .into_iter()
        .map(|view| view.node)
        .collect()
}

fn live_edges(state: &OracleStore) -> Vec<u64> {
    oracle::active_edges(state)
        .into_iter()
        .map(|view| view.edge)
        .collect()
}

fn live_claims(state: &OracleStore) -> Vec<u64> {
    oracle::active_claims(state, state.last_time())
        .into_iter()
        .map(|row| row.claim)
        .collect()
}

fn retired_claims(state: &OracleStore) -> Vec<u64> {
    state
        .claims
        .iter()
        .filter(|row| row.status == OracleClaimStatus::Retired)
        .map(|row| row.claim)
        .collect()
}

fn resolve_kind(state: &OracleStore, choice: &Choice) -> String {
    if choice.spoil {
        format!("missing{}", choice.pick)
    } else {
        pick_text(&live_kinds(state), choice.pick, "person")
    }
}

fn resolve_node(state: &OracleStore, pick: u8, spoil: bool) -> u64 {
    if spoil {
        99
    } else {
        pick_u64(&live_nodes(state), pick, 99)
    }
}

fn resolve_edge(state: &OracleStore, pick: u8, spoil: bool) -> u64 {
    if spoil {
        99
    } else {
        pick_u64(&live_edges(state), pick, 99)
    }
}

fn resolve_claim(state: &OracleStore, pick: u8, spoil: bool) -> u64 {
    if spoil {
        pick_u64(&retired_claims(state), pick, 99)
    } else {
        pick_u64(&live_claims(state), pick, 99)
    }
}

fn resolve_op(state: &OracleStore, choice: &Choice) -> Op {
    match choice.tag {
        0 => Op::AddKind {
            kind: if live_kinds(state).is_empty() || choice.spoil {
                format!("kind{}", choice.pick % 4)
            } else {
                resolve_kind(state, choice)
            },
        },
        1 => Op::RetireKind {
            kind: resolve_kind(state, choice),
        },
        2 => Op::CreateNode {
            key: if choice.pick.is_multiple_of(3) {
                Some(format!("k{}", choice.alt % 5))
            } else {
                None
            },
            kind: resolve_kind(state, choice),
            value: Some(choice.text.clone()),
        },
        3 => Op::SetNodeKind {
            node: NodeId::new(resolve_node(state, choice.pick, choice.spoil)),
            kind: resolve_kind(state, choice),
            value: Some(choice.text.clone()),
        },
        4 => Op::UnsetNodeKind {
            node: NodeId::new(resolve_node(state, choice.pick, choice.spoil)),
            kind: resolve_kind(state, choice),
        },
        5 => Op::RetireNode {
            node: NodeId::new(resolve_node(state, choice.pick, choice.spoil)),
        },
        6 => Op::CreateEdge {
            src: NodeId::new(resolve_node(state, choice.pick, false)),
            dst: NodeId::new(resolve_node(state, choice.alt, choice.spoil)),
            kind: resolve_kind(state, choice),
        },
        7 => Op::LabelEdge {
            edge: EdgeId::new(resolve_edge(state, choice.pick, choice.spoil)),
            kind: resolve_kind(state, choice),
        },
        8 => Op::RetireEdge {
            edge: EdgeId::new(resolve_edge(state, choice.pick, choice.spoil)),
        },
        9 => Op::AcquireClaim {
            node: NodeId::new(resolve_node(state, choice.pick, choice.spoil)),
            holder: choice.text.clone(),
            expires_at: choice.expires,
        },
        10 => Op::RetireClaim {
            claim: ClaimId::new(resolve_claim(state, choice.pick, choice.spoil)),
        },
        _ => Op::TransferClaim {
            old: ClaimId::new(resolve_claim(state, choice.pick, choice.spoil)),
            holder: choice.text.clone(),
            expires_at: choice.expires,
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn random_ops_match_oracle(choices in prop::collection::vec(arb_choice(), 8..20), times in prop::collection::vec(0i64..16, 8..20)) {
        let dir = TempDir::new();
        let mut graph = match Graph::open_with_clock(dir.path(), FixedClock::new(5)) {
            Ok(graph) => graph,
            Err(_) => panic!("open"),
        };
        let mut oracle_state = oracle::genesis(5);
        let count = choices.len().min(times.len());
        let mut i = 0;
        while i < count {
            let op = resolve_op(&oracle_state, &choices[i]);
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
            let kinds = oracle::kinds_of(&oracle_state);
            for ts in observe_times(oracle_state.last_time()) {
                assert_observers(state, &oracle_state, ts, &kinds);
            }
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
        let kinds = oracle::kinds_of(&oracle_state);
        for ts in observe_times(oracle_state.last_time()) {
            assert_observers(state, &oracle_state, ts, &kinds);
        }
        drop(reopened);
        let log = match fs::read(log_path(dir.path())) {
            Ok(bytes) => bytes,
            Err(_) => panic!("read"),
        };
        prop_assert!(!log.is_empty());
    }

    #[test]
    fn check_matches_oracle(choices in prop::collection::vec(arb_choice(), 8..16)) {
        let mut state = flygraph_core::genesis(1);
        let mut oracle_state = oracle::genesis(1);
        for choice in choices {
            let op = resolve_op(&oracle_state, &choice);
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

#[test]
fn write_batch_is_atomic_and_exports_payload() {
    let dir = TempDir::new();
    let mut graph = match Graph::open_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("open"),
    };
    let ids = match graph.write_batch(&[
        Op::AddKind {
            kind: "n".to_string(),
        },
        Op::CreateNode {
            key: Some("alpha".to_string()),
            kind: "n".to_string(),
            value: Some("v".to_string()),
        },
    ]) {
        Ok(ids) => ids,
        Err(_) => panic!("batch"),
    };
    assert_eq!(ids.len(), 2);
    let events = graph.events();
    assert_eq!(events.len(), 3);
    assert!(!events[1].payload.is_empty());
    assert!(!events[2].payload.is_empty());
    let before = graph.last_id();
    match graph.write_batch(&[
        Op::AddKind {
            kind: "m".to_string(),
        },
        Op::AddKind {
            kind: "n".to_string(),
        },
    ]) {
        Err(CoreError::Rejected(Reject::KindExists)) => {}
        other => panic!("batch reject {other:?}"),
    }
    assert_eq!(graph.last_id(), before);
    assert_eq!(graph.kinds_of(), vec!["n".to_string()]);
}

#[test]
fn lock_wait_retries_until_holder_releases() {
    let dir = TempDir::new();
    let first = match Store::open(dir.path()) {
        Ok(store) => store,
        Err(_) => panic!("open"),
    };
    let path = dir.path().to_path_buf();
    let waiter = thread::spawn(move || Store::open_wait(&path, 500).is_ok());
    thread::sleep(Duration::from_millis(40));
    drop(first);
    match waiter.join() {
        Ok(true) => {}
        _ => panic!("wait"),
    }
}

#[test]
fn v1_header_is_rejected() {
    let dir = TempDir::new();
    let _ = match Graph::open_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("open"),
    };
    let v1 = flygraph_core::encode_header_version(1, flygraph_core::log_header());
    if fs::write(log_path(dir.path()), v1).is_err() {
        panic!("write");
    }
    match Graph::open(dir.path()) {
        Err(CoreError::BadVersion) => {}
        Err(_) => panic!("v1"),
        Ok(_) => panic!("v1 opened"),
    }
}
