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

fn oracle_ready(oracle_state: &OracleStore, ts: i64) -> Vec<oracle::NodeView> {
    let held: Vec<u64> = oracle::active_claims(oracle_state, ts)
        .into_iter()
        .map(|claim| claim.node)
        .collect();
    oracle::active_nodes(oracle_state)
        .into_iter()
        .filter(|node| !held.contains(&node.node))
        .collect()
}

fn assert_ready(state: &State, oracle_state: &OracleStore, ts: i64) {
    let ready = flygraph_core::ready(state, ts);
    let expected = oracle_ready(oracle_state, ts);
    prop_assert_eq_nodes(&ready, &expected);
}

fn assert_observe(state: &State, oracle_state: &OracleStore, ts: i64) {
    let observation = flygraph_core::observe(state, ts);
    assert_eq!(observation.kinds, oracle::kinds_of(oracle_state));
    prop_assert_eq_nodes(&observation.nodes, &oracle::active_nodes(oracle_state));
    prop_assert_eq_edges(&observation.edges, &oracle::active_edges(oracle_state));
    let oracle_claims = oracle::active_claims(oracle_state, ts);
    assert_eq!(observation.claims.len(), oracle_claims.len());
    for (got, want) in observation.claims.iter().zip(oracle_claims.iter()) {
        assert_eq!(got.claim.get(), want.claim);
        assert_eq!(got.node.get(), want.node);
        assert_eq!(got.holder, want.holder);
        assert_eq!(got.expires_at, want.expires_at);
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
    assert_ready(state, oracle_state, ts);
    assert_ready_filtered(state, oracle_state, ts);
    assert_entity_types(state, oracle_state);
    assert_observe(state, oracle_state, ts);
}

fn oracle_ready_filtered(
    oracle_state: &OracleStore,
    ts: i64,
    depends_on: &[&str],
    include_kinds: &[&str],
    exclude_kinds: &[&str],
) -> Vec<oracle::NodeView> {
    oracle_ready(oracle_state, ts)
        .into_iter()
        .filter(|node| kind_allowed(&node.kind, include_kinds, exclude_kinds))
        .filter(|node| !oracle_blocked(oracle_state, node.node, depends_on))
        .collect()
}

fn kind_allowed(kind: &str, include_kinds: &[&str], exclude_kinds: &[&str]) -> bool {
    let included = include_kinds.is_empty() || include_kinds.contains(&kind);
    included && !exclude_kinds.contains(&kind)
}

fn oracle_blocked(oracle_state: &OracleStore, node: u64, depends_on: &[&str]) -> bool {
    if depends_on.is_empty() {
        return false;
    }
    oracle::active_edges(oracle_state)
        .iter()
        .any(|edge| edge.src == node && depends_on.contains(&edge.kind.as_str()))
}

fn assert_ready_filtered(state: &State, oracle_state: &OracleStore, ts: i64) {
    let kinds = oracle::kinds_of(oracle_state);
    let depends: Vec<&str> = kinds.iter().map(String::as_str).collect();
    let include: Vec<&str> = kinds.iter().take(1).map(String::as_str).collect();
    let exclude: Vec<&str> = kinds.iter().skip(1).take(1).map(String::as_str).collect();
    let got = flygraph_core::ready_filtered(state, ts, &depends, &include, &exclude);
    let want = oracle_ready_filtered(oracle_state, ts, &depends, &include, &exclude);
    prop_assert_eq_nodes(&got, &want);
    let bare = flygraph_core::ready_filtered(state, ts, &[], &[], &[]);
    let ready = flygraph_core::ready(state, ts);
    assert_eq!(bare, ready);
}

fn oracle_kind_retired(store: &OracleStore, kind: &str) -> bool {
    store
        .kinds
        .iter()
        .any(|row| row.kind == kind && row.action == OracleKindAction::Retire)
}

fn oracle_node_retired(store: &OracleStore, node: u64) -> bool {
    store
        .nodes
        .iter()
        .any(|row| row.node == node && matches!(row.entry, OracleNodeEntry::Retired))
}

fn oracle_edge_retired(store: &OracleStore, edge: u64) -> bool {
    store
        .edges
        .iter()
        .any(|row| row.edge == edge && matches!(row.entry, OracleEdgeEntry::Retired))
}

fn oracle_claim_retired(store: &OracleStore, claim: u64) -> bool {
    store
        .claims
        .iter()
        .any(|row| row.claim == claim && row.status == OracleClaimStatus::Retired)
}

fn oracle_kind_type(store: &OracleStore, id: u64) -> Option<&'static str> {
    let row = store.kinds.iter().find(|row| row.event_id == id)?;
    Some(if oracle_kind_retired(store, &row.kind) {
        "retiredVocab"
    } else {
        "vocab"
    })
}

fn oracle_node_type(store: &OracleStore, id: u64) -> Option<&'static str> {
    if store.nodes.iter().any(|row| row.node == id) {
        return Some(node_life_name(store, id));
    }
    let row = store.nodes.iter().find(|row| row.event_id == id)?;
    Some(node_life_name(store, row.node))
}

fn node_life_name(store: &OracleStore, node: u64) -> &'static str {
    if oracle_node_retired(store, node) {
        "retiredNode"
    } else {
        "node"
    }
}

fn oracle_edge_type(store: &OracleStore, id: u64) -> Option<&'static str> {
    if store.edges.iter().any(|row| row.edge == id) {
        return Some(edge_life_name(store, id));
    }
    let row = store.edges.iter().find(|row| row.event_id == id)?;
    Some(edge_life_name(store, row.edge))
}

fn edge_life_name(store: &OracleStore, edge: u64) -> &'static str {
    if oracle_edge_retired(store, edge) {
        "retiredEdge"
    } else {
        "edge"
    }
}

fn oracle_claim_type(store: &OracleStore, id: u64) -> Option<&'static str> {
    if store.claims.iter().any(|row| row.claim == id) {
        return Some(claim_life_name(store, id));
    }
    let row = store.claims.iter().find(|row| row.event_id == id)?;
    Some(claim_life_name(store, row.claim))
}

fn claim_life_name(store: &OracleStore, claim: u64) -> &'static str {
    if oracle_claim_retired(store, claim) {
        "retiredClaim"
    } else {
        "claim"
    }
}

fn oracle_entity_type(store: &OracleStore, id: u64) -> Option<&'static str> {
    if !store.events.iter().any(|event| event.id == id) {
        return None;
    }
    if id == 1 {
        return Some("genesis");
    }
    oracle_kind_type(store, id)
        .or_else(|| oracle_node_type(store, id))
        .or_else(|| oracle_edge_type(store, id))
        .or_else(|| oracle_claim_type(store, id))
}

fn assert_entity_types(state: &State, oracle_state: &OracleStore) {
    let mut id = 0;
    while id <= state.last_id() + 1 {
        let got = flygraph_core::entity_type(state, flygraph_core::EventId::new(id))
            .map(flygraph_core::EntityType::as_str);
        assert_eq!(got, oracle_entity_type(oracle_state, id));
        id += 1;
    }
}

fn observe_times(last: i64) -> [i64; 4] {
    [last.saturating_sub(1), last, last + 1, last + 25]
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
        0u8..11,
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
            kind: resolve_kind(state, choice),
            value: Some(choice.text.clone()),
        },
        3 => Op::LabelNode {
            node: NodeId::new(resolve_node(state, choice.pick, choice.spoil)),
            kind: resolve_kind(state, choice),
            value: Some(choice.text.clone()),
        },
        4 => Op::RetireNode {
            node: NodeId::new(resolve_node(state, choice.pick, choice.spoil)),
        },
        5 => Op::CreateEdge {
            src: NodeId::new(resolve_node(state, choice.pick, false)),
            dst: NodeId::new(resolve_node(state, choice.alt, choice.spoil)),
            kind: resolve_kind(state, choice),
        },
        6 => Op::LabelEdge {
            edge: EdgeId::new(resolve_edge(state, choice.pick, choice.spoil)),
            kind: resolve_kind(state, choice),
        },
        7 => Op::RetireEdge {
            edge: EdgeId::new(resolve_edge(state, choice.pick, choice.spoil)),
        },
        8 => Op::AcquireClaim {
            node: NodeId::new(resolve_node(state, choice.pick, choice.spoil)),
            holder: choice.text.clone(),
            expires_at: choice.expires,
        },
        9 => Op::RetireClaim {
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn random_ops_match_oracle(choices in prop::collection::vec(arb_choice(), 8..28), times in prop::collection::vec(0i64..16, 8..28)) {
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
            for ts in observe_times(oracle_state.last_time()) {
                assert_observers(state, &oracle_state, ts);
                let observed = graph.observe(ts);
                assert_eq!(observed.kinds, flygraph_core::kinds_of(state));
                assert_eq!(observed.nodes, flygraph_core::active_nodes(state));
                assert_eq!(observed.edges, flygraph_core::active_edges(state));
                assert_eq!(observed.claims, flygraph_core::active_claims(state, ts));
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
        for ts in observe_times(oracle_state.last_time()) {
            assert_observers(state, &oracle_state, ts);
            let observed = reopened.observe(ts);
            assert_eq!(observed.kinds, flygraph_core::kinds_of(state));
            assert_eq!(observed.nodes, flygraph_core::active_nodes(state));
            assert_eq!(observed.edges, flygraph_core::active_edges(state));
            assert_eq!(observed.claims, flygraph_core::active_claims(state, ts));
        }
        let mut id = 1;
        while id <= state.last_id() {
            let slice = match reopened.as_of(EventId::new(id)) {
                Ok(slice) => slice,
                Err(_) => panic!("reopen as_of"),
            };
            assert_eq!(to_oracle_store(&slice), oracle::as_of(&oracle_state, id));
            id += 1;
        }
        drop(reopened);
        let log = match fs::read(log_path(dir.path())) {
            Ok(bytes) => bytes,
            Err(_) => panic!("read"),
        };
        prop_assert!(!log.is_empty());
    }

    #[test]
    fn check_matches_oracle(choices in prop::collection::vec(arb_choice(), 8..20)) {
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
