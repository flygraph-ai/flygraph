use flygraph_core::{
    ClaimId, CoreError, EdgeId, EventId, FixedClock, Graph, NodeId, NodeRef, Op, Reject, Repair,
    State, WriteOp, check, encode_frame, encode_header, genesis_event, log_header, replay, step,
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
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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
            .nodes()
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
            .node_kinds()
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
            .edges()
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
            .claims()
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

fn pick_filter<'a>(kinds: &'a [&'a str], seed: u64, salt: u64) -> Vec<&'a str> {
    if kinds.is_empty() || seed.wrapping_add(salt).is_multiple_of(4) {
        return Vec::new();
    }
    let start = (seed.wrapping_add(salt) as usize) % kinds.len();
    let take = 1 + ((seed.wrapping_add(salt.wrapping_mul(3)) as usize) % kinds.len());
    kinds
        .iter()
        .copied()
        .cycle()
        .skip(start)
        .take(take)
        .collect()
}

fn sample_value(state: &State) -> String {
    for view in flygraph_core::active_nodes(state) {
        for (_, value) in view.kinds {
            if let Some(text) = value {
                return text;
            }
        }
    }
    "v".to_string()
}

fn assert_claim_rows(got: &[flygraph_core::ClaimRow], want: &[oracle::ClaimRow]) {
    assert_eq!(got.len(), want.len());
    for (left, right) in got.iter().zip(want.iter()) {
        assert_eq!(left.event_id.get(), right.event_id);
        assert_eq!(left.claim.get(), right.claim);
        assert_eq!(left.node.get(), right.node);
        assert_eq!(left.holder, right.holder);
        assert_eq!(left.expires_at, right.expires_at);
    }
}

fn assert_filtered_observers(
    state: &State,
    oracle_state: &OracleStore,
    ts: i64,
    kinds: &[String],
    filter_seed: u64,
) {
    let kind_refs = refs(kinds);
    let seed = state.last_id() ^ filter_seed;
    let all_of = pick_filter(&kind_refs, seed, 1);
    let any_of = pick_filter(&kind_refs, seed, 2);
    let none_of = pick_filter(&kind_refs, seed, 3);
    let done = pick_filter(&kind_refs, seed, 4);
    let depends = pick_filter(&kind_refs, seed, 5);
    let value = sample_value(state);
    let value_kind = kind_refs.first().copied();
    assert_ready_filters(
        state,
        oracle_state,
        ts,
        ReadyFilters {
            depends: &depends,
            done: &done,
            all_of: &all_of,
            any_of: &any_of,
            none_of: &none_of,
        },
    );
    assert_node_filters(
        state,
        oracle_state,
        &all_of,
        &any_of,
        &none_of,
        value_kind,
        &value,
    );
    assert_edge_claim_filters(state, oracle_state, ts, kind_refs.first().copied());
}

struct ReadyFilters<'a> {
    depends: &'a [&'a str],
    done: &'a [&'a str],
    all_of: &'a [&'a str],
    any_of: &'a [&'a str],
    none_of: &'a [&'a str],
}

fn assert_ready_filters(
    state: &State,
    oracle_state: &OracleStore,
    ts: i64,
    filters: ReadyFilters<'_>,
) {
    assert_nodes(
        &flygraph_core::ready_filtered(
            state,
            ts,
            filters.depends,
            filters.done,
            filters.all_of,
            filters.any_of,
            filters.none_of,
        ),
        &oracle::ready_filtered(
            oracle_state,
            ts,
            &owned(filters.depends),
            &owned(filters.done),
            &owned(filters.all_of),
            &owned(filters.any_of),
            &owned(filters.none_of),
        ),
    );
    assert_nodes(
        &flygraph_core::unclaimed_filtered(state, ts, filters.any_of, filters.none_of),
        &oracle::unclaimed_filtered(
            oracle_state,
            ts,
            &[],
            &owned(filters.any_of),
            &owned(filters.none_of),
        ),
    );
    let mut unclaimed_all =
        flygraph_core::unclaimed_filtered(state, ts, filters.any_of, filters.none_of);
    if !filters.all_of.is_empty() {
        unclaimed_all.retain(|view| {
            filters
                .all_of
                .iter()
                .all(|kind| view.kinds.iter().any(|pair| pair.0 == *kind))
        });
    }
    assert_nodes(
        &unclaimed_all,
        &oracle::unclaimed_filtered(
            oracle_state,
            ts,
            &owned(filters.all_of),
            &owned(filters.any_of),
            &owned(filters.none_of),
        ),
    );
}

fn assert_node_filters(
    state: &State,
    oracle_state: &OracleStore,
    all_of: &[&str],
    any_of: &[&str],
    none_of: &[&str],
    value_kind: Option<&str>,
    value: &str,
) {
    assert_nodes(
        &flygraph_core::nodes_filtered(state, all_of, any_of, none_of, value_kind, Some(value)),
        &oracle::nodes_filtered(
            oracle_state,
            &owned(all_of),
            &owned(any_of),
            &owned(none_of),
            value_kind.map(str::to_string),
            Some(value.to_string()),
        ),
    );
    assert_nodes(
        &flygraph_core::nodes_by_value(state, value_kind, value),
        &oracle::nodes_by_value(oracle_state, value_kind.map(str::to_string), value),
    );
    assert_nodes(
        &flygraph_core::nodes_by_value(state, None, value),
        &oracle::nodes_by_value(oracle_state, None, value),
    );
}

fn assert_edge_claim_filters(
    state: &State,
    oracle_state: &OracleStore,
    ts: i64,
    kind: Option<&str>,
) {
    let nodes = flygraph_core::active_nodes(state);
    let src = nodes.first().map(|view| view.node);
    let dst = nodes.get(1).map(|view| view.node);
    assert_edges(
        &flygraph_core::edges_filtered(state, kind, src, dst),
        &oracle::edges_filtered(
            oracle_state,
            kind.map(str::to_string),
            src.map(NodeId::get),
            dst.map(NodeId::get),
        ),
    );
    assert_claim_rows(
        &flygraph_core::claims_filtered(state, ts, None),
        &oracle::claims_filtered(oracle_state, ts, None),
    );
    assert_claim_rows(
        &flygraph_core::claims_filtered(state, ts, src),
        &oracle::claims_filtered(oracle_state, ts, src.map(NodeId::get)),
    );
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

fn assert_observers(
    state: &State,
    oracle_state: &OracleStore,
    ts: i64,
    kinds: &[String],
    filter_seed: u64,
) {
    assert_base_observers(state, oracle_state, ts);
    assert_filtered_observers(state, oracle_state, ts, kinds, filter_seed);
    assert_unknown_and_types(state, oracle_state, kinds);
    for row in state.nodes() {
        if let flygraph_core::NodeAction::Create { key: Some(key) } = &row.action {
            assert_node_by_key(state, oracle_state, key);
            assert_key_lookup(state, key);
        }
    }
    assert_eq!(
        flygraph_core::key_lookup(state, "missing-key"),
        flygraph_core::KeyLookup::Missing
    );
}

fn assert_key_lookup(state: &State, key: &str) {
    match flygraph_core::key_lookup(state, key) {
        flygraph_core::KeyLookup::Active(node) => {
            assert!(flygraph_core::node_by_key(state, key).is_some());
            assert_eq!(
                flygraph_core::node_by_key(state, key).map(|view| view.node),
                Some(node)
            );
        }
        flygraph_core::KeyLookup::Retired(node) => {
            assert!(flygraph_core::node_by_key(state, key).is_none());
            assert_eq!(
                flygraph_core::entity_type(state, flygraph_core::EventId::new(node.get())),
                flygraph_core::EntityType::RetiredNode
            );
        }
        flygraph_core::KeyLookup::Missing => panic!("key lookup"),
    }
}

fn assert_node_by_key(state: &State, oracle_state: &OracleStore, key: &str) {
    match (
        flygraph_core::node_by_key(state, key),
        oracle::node_by_key(oracle_state, key),
    ) {
        (Some(left), Some(right)) => {
            assert_eq!(left.node.get(), right.node);
            assert_eq!(left.key, right.key);
            assert_eq!(left.kinds, right.kinds);
        }
        (None, None) => {}
        _ => panic!("node_by_key"),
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

fn arb_tag() -> impl Strategy<Value = u8> {
    prop_oneof![
        2 => Just(0u8),
        1 => Just(1u8),
        5 => Just(2u8),
        5 => Just(3u8),
        2 => Just(4u8),
        1 => Just(5u8),
        4 => Just(6u8),
        2 => Just(7u8),
        1 => Just(8u8),
        3 => Just(9u8),
        1 => Just(10u8),
        1 => Just(11u8),
    ]
}

fn arb_choice() -> impl Strategy<Value = Choice> {
    (
        arb_tag(),
        any::<u8>(),
        any::<u8>(),
        "[a-c]{1,3}",
        0i64..24,
        prop::bool::weighted(0.12),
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
    if choice.spoil && choice.pick.is_multiple_of(2) {
        String::new()
    } else if choice.spoil {
        format!("missing{}", choice.pick)
    } else {
        pick_text(&live_kinds(state), choice.pick, "n")
    }
}

fn resolve_key(choice: &Choice) -> Option<String> {
    if choice.spoil && choice.alt.is_multiple_of(3) {
        Some(String::new())
    } else if choice.pick.is_multiple_of(2) {
        Some(format!("k{}", choice.alt % 6))
    } else {
        None
    }
}

fn seed_kinds() -> [&'static str; 4] {
    ["n", "m", "e", "d"]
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
            key: resolve_key(choice),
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

fn resolve_node_ref(state: &OracleStore, created: &[Option<u64>], node: &NodeRef) -> Option<u64> {
    match node {
        NodeRef::Id(id) => Some(id.get()),
        NodeRef::Key(key) => oracle::node_by_key(state, key).map(|view| view.node),
        NodeRef::BatchOp(target) => created.get(*target).copied().flatten(),
    }
}

fn lower_write_op(state: &OracleStore, created: &[Option<u64>], write_op: &WriteOp) -> Option<Op> {
    match write_op {
        WriteOp::AddKind { kind } => Some(Op::AddKind { kind: kind.clone() }),
        WriteOp::RetireKind { kind } => Some(Op::RetireKind { kind: kind.clone() }),
        WriteOp::CreateNode { key, kind, value } => Some(Op::CreateNode {
            key: key.clone(),
            kind: kind.clone(),
            value: value.clone(),
        }),
        WriteOp::SetNodeKind { node, kind, value } => Some(Op::SetNodeKind {
            node: NodeId::new(resolve_node_ref(state, created, node)?),
            kind: kind.clone(),
            value: value.clone(),
        }),
        WriteOp::UnsetNodeKind { node, kind } => Some(Op::UnsetNodeKind {
            node: NodeId::new(resolve_node_ref(state, created, node)?),
            kind: kind.clone(),
        }),
        WriteOp::RetireNode { node } => Some(Op::RetireNode {
            node: NodeId::new(resolve_node_ref(state, created, node)?),
        }),
        WriteOp::CreateEdge { src, dst, kind } => Some(Op::CreateEdge {
            src: NodeId::new(resolve_node_ref(state, created, src)?),
            dst: NodeId::new(resolve_node_ref(state, created, dst)?),
            kind: kind.clone(),
        }),
        WriteOp::LabelEdge { edge, kind } => Some(Op::LabelEdge {
            edge: *edge,
            kind: kind.clone(),
        }),
        WriteOp::RetireEdge { edge } => Some(Op::RetireEdge { edge: *edge }),
        WriteOp::AcquireClaim {
            node,
            holder,
            expires_at,
        } => Some(Op::AcquireClaim {
            node: NodeId::new(resolve_node_ref(state, created, node)?),
            holder: holder.clone(),
            expires_at: *expires_at,
        }),
        WriteOp::RetireClaim { claim } => Some(Op::RetireClaim { claim: *claim }),
        WriteOp::TransferClaim {
            old,
            holder,
            expires_at,
        } => Some(Op::TransferClaim {
            old: *old,
            holder: holder.clone(),
            expires_at: *expires_at,
        }),
    }
}

fn mixed_write_op(state: &OracleStore, choice: &Choice, created_in_batch: usize) -> WriteOp {
    let op = resolve_op(state, choice);
    match &op {
        Op::SetNodeKind { kind, value, .. }
            if choice.pick.is_multiple_of(2) && oracle::node_by_key(state, "batch-a").is_some() =>
        {
            WriteOp::SetNodeKind {
                node: NodeRef::Key("batch-a".to_string()),
                kind: kind.clone(),
                value: value.clone(),
            }
        }
        Op::CreateEdge { kind, .. } if created_in_batch >= 2 && choice.alt.is_multiple_of(2) => {
            WriteOp::CreateEdge {
                src: NodeRef::BatchOp(0),
                dst: NodeRef::BatchOp(1),
                kind: kind.clone(),
            }
        }
        Op::AcquireClaim {
            holder, expires_at, ..
        } if !choice.spoil && oracle::node_by_key(state, "batch-a").is_some() => {
            WriteOp::AcquireClaim {
                node: NodeRef::Key("batch-a".to_string()),
                holder: holder.clone(),
                expires_at: *expires_at,
            }
        }
        _ => WriteOp::from_op(&op),
    }
}

fn seed_batch_nodes() -> Vec<(i64, WriteOp)> {
    vec![
        (
            0,
            WriteOp::CreateNode {
                key: Some("batch-a".to_string()),
                kind: "n".to_string(),
                value: Some("a".to_string()),
            },
        ),
        (
            0,
            WriteOp::CreateNode {
                key: Some("batch-b".to_string()),
                kind: "n".to_string(),
                value: Some("b".to_string()),
            },
        ),
        (
            0,
            WriteOp::SetNodeKind {
                node: NodeRef::BatchOp(0),
                kind: "n".to_string(),
                value: Some("a2".to_string()),
            },
        ),
        (
            0,
            WriteOp::CreateEdge {
                src: NodeRef::Key("batch-a".to_string()),
                dst: NodeRef::BatchOp(1),
                kind: "n".to_string(),
            },
        ),
    ]
}

fn apply_seed(graph: &mut Graph, oracle_state: &mut OracleStore) {
    for kind in seed_kinds() {
        let op = Op::AddKind {
            kind: kind.to_string(),
        };
        match graph.write_at(op.clone(), 5) {
            Ok(_) => {}
            Err(_) => panic!("seed"),
        }
        *oracle_state = match oracle::step(oracle_state, 5, &to_oracle_op(&op)) {
            Ok(next) => next,
            Err(_) => panic!("oracle seed"),
        };
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn random_ops_match_oracle(choices in prop::collection::vec(arb_choice(), 8..28), times in prop::collection::vec(0i64..16, 8..28), filter_seed in any::<u64>()) {
        let dir = TempDir::new();
        let mut graph = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
            Ok(graph) => graph,
            Err(_) => panic!("create"),
        };
        let mut oracle_state = oracle::genesis(5);
        apply_seed(&mut graph, &mut oracle_state);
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
                (Err(CoreError::Rejected { reject: got, .. }), Err(want)) => {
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
                assert_observers(state, &oracle_state, ts, &kinds, filter_seed);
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
            assert_observers(state, &oracle_state, ts, &kinds, filter_seed);
        }
        let log_events = reopened.log_events();
        let state_events = reopened.events();
        prop_assert_eq!(log_events.len(), state_events.len());
        for (log_event, event) in log_events.iter().zip(state_events.iter()) {
            prop_assert_eq!(&log_event.payload, &event.payload);
            prop_assert!(!event.payload.is_empty());
        }
        drop(reopened);
        let log = match fs::read(log_path(dir.path())) {
            Ok(bytes) => bytes,
            Err(_) => panic!("read"),
        };
        prop_assert!(!log.is_empty());
    }

    #[test]
    fn random_timed_batch_matches_oracle(
        choices in prop::collection::vec(arb_choice(), 4..12),
        fail_at in 1usize..12,
        inject_fail in any::<bool>(),
        rewind_at in prop::option::of(1usize..12),
        expect_mode in 0u8..3,
    ) {
        let dir = TempDir::new();
        let mut graph = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
            Ok(graph) => graph,
            Err(_) => panic!("create"),
        };
        let mut oracle_state = oracle::genesis(5);
        apply_seed(&mut graph, &mut oracle_state);
        let mut preview = oracle_state.clone();
        let mut timed = seed_batch_nodes();
        let mut time = preview.last_time();
        let mut created = Vec::new();
        let mut failed = None;
        let mut index = 0usize;
        while index < timed.len() {
            time += 1;
            timed[index].0 = time;
            let write_op = timed[index].1.clone();
            let creates = matches!(write_op, WriteOp::CreateNode { .. });
            match lower_write_op(&preview, &created, &write_op) {
                Some(op) => match oracle::step(&preview, time, &to_oracle_op(&op)) {
                    Ok(next) => {
                        preview = next;
                        created.push(creates.then_some(preview.last_id()));
                    }
                    Err(reject) => {
                        failed = Some((index, reject));
                        break;
                    }
                },
                None => panic!("seed lower"),
            }
            index += 1;
        }
        for choice in &choices {
            if failed.is_some() {
                break;
            }
            time += 1;
            let mut write_op = mixed_write_op(&preview, choice, created.iter().flatten().count());
            let op = match lower_write_op(&preview, &created, &write_op) {
                Some(op) => op,
                None => {
                    let fallback = resolve_op(&preview, choice);
                    write_op = WriteOp::from_op(&fallback);
                    fallback
                }
            };
            let creates = matches!(write_op, WriteOp::CreateNode { .. });
            timed.push((time, write_op));
            match oracle::step(&preview, time, &to_oracle_op(&op)) {
                Ok(next) => {
                    preview = next;
                    created.push(creates.then_some(preview.last_id()));
                }
                Err(reject) => {
                    failed = Some((timed.len() - 1, reject));
                }
            }
        }
        if inject_fail && failed.is_none() && timed.len() > 1 {
            let slot = 1 + (fail_at % (timed.len() - 1));
            let bad = WriteOp::AddKind {
                kind: String::new(),
            };
            timed.insert(slot, (timed[slot].0, bad));
            failed = Some((slot, OracleReject::EmptyKind));
        }
        if let Some(raw) = rewind_at
            && failed.is_none()
            && timed.len() > 1
        {
            let slot = 1 + (raw % (timed.len() - 1));
            timed[slot].0 = timed[slot - 1].0.saturating_sub(1);
            failed = Some((slot, OracleReject::ClockRewind));
        }
        let before = graph.last_id();
        let before_state = match graph.state() {
            Some(state) => state.clone(),
            None => panic!("state"),
        };
        let expect = match expect_mode {
            1 => Some(before),
            2 => Some(0),
            _ => None,
        };
        if expect_mode == 2 {
            match graph.write_batch_timed(&timed, expect) {
                Err(CoreError::LastIdMismatch { expected: 0, actual }) => {
                    prop_assert_eq!(actual, before);
                }
                other => panic!("stale expect {other:?}"),
            }
            prop_assert_eq!(graph.last_id(), before);
            let state = match graph.state() {
                Some(state) => state,
                None => panic!("state"),
            };
            prop_assert_eq!(state, &before_state);
            let kinds = oracle::kinds_of(&oracle_state);
            for ts in observe_times(oracle_state.last_time()) {
                assert_observers(state, &oracle_state, ts, &kinds, 1);
            }
        } else {
            match (graph.write_batch_timed(&timed, expect), failed) {
                (Ok(ids), None) => {
                    oracle_state = preview;
                    prop_assert_eq!(ids.len(), timed.len());
                    prop_assert_eq!(graph.last_id(), oracle_state.last_id());
                }
                (Err(CoreError::BatchRejected { index, reject, .. }), Some((want_index, want))) => {
                    prop_assert_eq!(index, want_index);
                    prop_assert_eq!(to_oracle_reject(reject), want);
                    prop_assert_eq!(graph.last_id(), before);
                    let state = match graph.state() {
                        Some(state) => state,
                        None => panic!("state"),
                    };
                    prop_assert_eq!(state, &before_state);
                }
                other => panic!("timed batch mismatch {other:?}"),
            }
            let state = match graph.state() {
                Some(state) => state,
                None => panic!("state"),
            };
            let kinds = oracle::kinds_of(&oracle_state);
            for ts in observe_times(oracle_state.last_time()) {
                assert_observers(state, &oracle_state, ts, &kinds, 1);
            }
        }
        drop(graph);
        let reopened = match Graph::open_with_clock(dir.path(), FixedClock::new(5)) {
            Ok(graph) => graph,
            Err(_) => panic!("reopen"),
        };
        let state = match reopened.state() {
            Some(state) => state,
            None => panic!("reopened"),
        };
        assert_eq!(to_oracle_store(state), oracle_state);
    }

    #[test]
    fn check_matches_oracle(choices in prop::collection::vec(arb_choice(), 8..28)) {
        let mut state = flygraph_core::genesis(1);
        let mut oracle_state = oracle::genesis(1);
        for kind in seed_kinds() {
            let op = Op::AddKind {
                kind: kind.to_string(),
            };
            state = match step(&state, 2, &op) {
                Ok(next) => next,
                Err(_) => panic!("seed"),
            };
            oracle_state = match oracle::step(&oracle_state, 2, &to_oracle_op(&op)) {
                Ok(next) => next,
                Err(_) => panic!("oracle seed"),
            };
        }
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

fn write_seed_batch(graph: &mut Graph) {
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
}

fn reject_partial_batch(graph: &mut Graph) {
    let before = graph.last_id();
    match graph.write_batch(&[
        Op::AddKind {
            kind: "m".to_string(),
        },
        Op::AddKind {
            kind: "n".to_string(),
        },
    ]) {
        Err(CoreError::BatchRejected {
            index: 1,
            reject: Reject::KindExists,
            ..
        }) => {}
        other => panic!("batch reject {other:?}"),
    }
    assert_eq!(graph.last_id(), before);
    assert_eq!(graph.kinds_of(), vec!["n".to_string()]);
}

#[test]
fn write_batch_is_atomic_and_exports_payload() {
    let dir = TempDir::new();
    let mut graph = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
    };
    write_seed_batch(&mut graph);
    reject_partial_batch(&mut graph);
    assert_eq!(frame_event_counts(dir.path()), vec![1, 2]);
    drop(graph);
    assert_reopened_payloads(dir.path());
}

fn assert_reopened_payloads(dir: &Path) {
    let reopened = match Graph::open_with_clock(dir, FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("reopen"),
    };
    let events = reopened.events();
    let log_events = reopened.log_events();
    assert_eq!(events.len(), 3);
    assert_eq!(log_events.len(), 3);
    for (event, log_event) in events.iter().zip(log_events.iter()) {
        assert_eq!(event.payload, log_event.payload);
        assert!(!event.payload.is_empty());
    }
}

fn frame_event_counts(dir: &Path) -> Vec<usize> {
    let bytes = match fs::read(log_path(dir)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read"),
    };
    let rest = match flygraph_core::decode_header(&bytes) {
        Ok((_, rest)) => rest,
        Err(_) => panic!("header"),
    };
    let mut counts = Vec::new();
    let mut cursor = rest;
    loop {
        match flygraph_core::read_frame(cursor) {
            flygraph_core::FrameRead::Eof => return counts,
            flygraph_core::FrameRead::Got { events, rest } => {
                counts.push(events.len());
                cursor = rest;
            }
            _ => panic!("frame"),
        }
    }
}

#[test]
fn lock_wait_retries_until_holder_releases() {
    let dir = TempDir::new();
    let genesis = match flygraph_core::genesis_event(5) {
        Ok(event) => event,
        Err(_) => panic!("genesis"),
    };
    let first = match Store::create(dir.path(), &[genesis]) {
        Ok(store) => store,
        Err(_) => panic!("create"),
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
fn open_wait_times_out_while_lock_is_held() {
    let dir = TempDir::new();
    let genesis = match flygraph_core::genesis_event(5) {
        Ok(event) => event,
        Err(_) => panic!("genesis"),
    };
    let first = match Store::create(dir.path(), &[genesis]) {
        Ok(store) => store,
        Err(_) => panic!("create"),
    };
    match Store::open_wait(dir.path(), 20) {
        Err(flygraph_store::StoreError::Locked) => {}
        Ok(_) => panic!("timeout opened"),
        Err(_) => panic!("timeout"),
    }
    match Graph::open_wait_with_clock(dir.path(), 20, FixedClock::new(5)) {
        Err(CoreError::Locked) => {}
        Ok(_) => panic!("graph timeout opened"),
        Err(_) => panic!("graph timeout"),
    }
    drop(first);
}

#[test]
fn open_shared_wait_takes_shared_lock() {
    let dir = TempDir::new();
    let writer = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
    };
    drop(writer);
    let first = match Graph::open_shared_wait_with_clock(dir.path(), 50, FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("shared"),
    };
    let second = match Graph::open_shared_wait_with_clock(dir.path(), 50, FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("second shared"),
    };
    match Graph::try_open_with_clock(dir.path(), FixedClock::new(5)) {
        Err(CoreError::Locked) => {}
        Ok(_) => panic!("exclusive during shared"),
        Err(_) => panic!("exclusive"),
    }
    drop(first);
    drop(second);
    let holder = match Store::open(dir.path()) {
        Ok(store) => store,
        Err(_) => panic!("hold"),
    };
    match Store::open_shared_wait(dir.path(), 20) {
        Err(flygraph_store::StoreError::Locked) => {}
        Ok(_) => panic!("shared wait opened"),
        Err(_) => panic!("shared wait"),
    }
    drop(holder);
}

#[test]
fn v1_header_is_rejected() {
    let dir = TempDir::new();
    let _ = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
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

fn write_ok(graph: &mut Graph, op: Op) {
    match graph.write_at(op, 5) {
        Ok(_) => {}
        Err(_) => panic!("write"),
    }
}

fn seed_v2_graph(graph: &mut Graph) {
    for kind in ["n", "m", "e"] {
        write_ok(
            graph,
            Op::AddKind {
                kind: kind.to_string(),
            },
        );
    }
    write_ok(
        graph,
        Op::CreateNode {
            key: Some("alpha".to_string()),
            kind: "n".to_string(),
            value: Some("v".to_string()),
        },
    );
    write_ok(
        graph,
        Op::SetNodeKind {
            node: NodeId::new(5),
            kind: "m".to_string(),
            value: Some("w".to_string()),
        },
    );
}

fn assert_sorted_kinds(graph: &Graph) {
    let view = match graph.node(NodeId::new(5)) {
        Ok(view) => view,
        Err(_) => panic!("node"),
    };
    assert_eq!(
        view.kinds,
        vec![
            ("m".to_string(), Some("w".to_string())),
            ("n".to_string(), Some("v".to_string()))
        ]
    );
}

fn assert_unset_and_edges(graph: &mut Graph) {
    write_ok(
        graph,
        Op::UnsetNodeKind {
            node: NodeId::new(5),
            kind: "n".to_string(),
        },
    );
    match graph.write_at(
        Op::UnsetNodeKind {
            node: NodeId::new(5),
            kind: "n".to_string(),
        },
        5,
    ) {
        Err(CoreError::Rejected {
            reject: Reject::NodeKindNotPresent,
            ..
        }) => {}
        other => panic!("unset {other:?}"),
    }
    write_ok(
        graph,
        Op::CreateNode {
            key: None,
            kind: "n".to_string(),
            value: None,
        },
    );
    write_ok(
        graph,
        Op::CreateEdge {
            src: NodeId::new(5),
            dst: NodeId::new(8),
            kind: "e".to_string(),
        },
    );
    match graph.write_at(
        Op::CreateEdge {
            src: NodeId::new(5),
            dst: NodeId::new(8),
            kind: "e".to_string(),
        },
        5,
    ) {
        Err(CoreError::Rejected {
            reject: Reject::EdgeExists,
            ..
        }) => {}
        other => panic!("edge exists {other:?}"),
    }
    let blocked = graph.ready_filtered(5, &["e"], &[], &[], &[], &[]);
    assert!(blocked.iter().all(|node| node.node.get() != 5));
    let unblocked = graph.ready_filtered(5, &["e"], &["n"], &[], &[], &[]);
    assert!(unblocked.iter().any(|node| node.node.get() == 5));
    write_ok(
        graph,
        Op::LabelEdge {
            edge: EdgeId::new(9),
            kind: "n".to_string(),
        },
    );
    assert!(
        graph
            .edges_filtered(Some("e"), Some(NodeId::new(5)), Some(NodeId::new(8)))
            .is_empty()
    );
    let edges = graph.edges_filtered(Some("n"), Some(NodeId::new(5)), Some(NodeId::new(8)));
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].kind, "n");
    write_ok(
        graph,
        Op::RetireEdge {
            edge: EdgeId::new(9),
        },
    );
    assert!(graph.active_edges().is_empty());
}

fn assert_claims_and_keys(graph: &mut Graph) {
    write_ok(
        graph,
        Op::AcquireClaim {
            node: NodeId::new(5),
            holder: "h".to_string(),
            expires_at: 50,
        },
    );
    assert_eq!(graph.claims_filtered(5, Some(NodeId::new(5))).len(), 1);
    assert!(graph.claims_filtered(5, Some(NodeId::new(8))).is_empty());
    let filtered = graph.nodes_filtered(&["m"], &[], &[], Some("m"), Some("w"));
    assert_eq!(filtered.len(), 1);
    assert_eq!(graph.nodes_by_value(Some("m"), "w").len(), 1);
    write_ok(
        graph,
        Op::RetireNode {
            node: NodeId::new(5),
        },
    );
    assert!(graph.node_by_key("alpha").is_none());
    assert_retired_and_missing_keys(graph);
    assert_key_rejects(graph);
}

fn assert_retired_and_missing_keys(graph: &Graph) {
    assert_eq!(
        graph.key_lookup("alpha"),
        flygraph_core::KeyLookup::Retired(NodeId::new(5))
    );
    assert_eq!(
        graph.key_lookup("missing"),
        flygraph_core::KeyLookup::Missing
    );
}

fn assert_key_rejects(graph: &mut Graph) {
    match graph.write_at(
        Op::CreateNode {
            key: Some("alpha".to_string()),
            kind: "n".to_string(),
            value: None,
        },
        5,
    ) {
        Err(CoreError::Rejected {
            reject: Reject::KeyWasRetired,
            ..
        }) => {}
        other => panic!("retired key {other:?}"),
    }
    match graph.write_at(
        Op::CreateNode {
            key: Some(String::new()),
            kind: "n".to_string(),
            value: None,
        },
        5,
    ) {
        Err(CoreError::Rejected {
            reject: Reject::EmptyKey,
            ..
        }) => {}
        other => panic!("empty key {other:?}"),
    }
    match graph.write_at(
        Op::AddKind {
            kind: String::new(),
        },
        5,
    ) {
        Err(CoreError::Rejected {
            reject: Reject::EmptyKind,
            ..
        }) => {}
        other => panic!("empty kind {other:?}"),
    }
    match graph.check(
        &Op::CreateNode {
            key: Some(String::new()),
            kind: "missing".to_string(),
            value: None,
        },
        5,
    ) {
        Err(CoreError::Rejected {
            reject: Reject::EmptyKey,
            ..
        }) => {}
        other => panic!("empty key precedence {other:?}"),
    }
}

#[test]
fn node_ref_batch_matches_oracle() {
    for use_key in [false, true] {
        for retire in [false, true] {
            assert_node_ref_batch(use_key, retire);
        }
    }
}

fn assert_node_ref_batch(use_key: bool, retire: bool) {
    let dir = TempDir::new();
    let mut graph = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
    };
    write_ok_prop(
        &mut graph,
        Op::AddKind {
            kind: "n".to_string(),
        },
    );
    write_ok_prop(
        &mut graph,
        Op::AddKind {
            kind: "t".to_string(),
        },
    );
    let node_ref = if use_key {
        NodeRef::Key("alpha".to_string())
    } else {
        NodeRef::BatchOp(0)
    };
    let ids = match graph.write_batch_ref(&[
        WriteOp::CreateNode {
            key: Some("alpha".to_string()),
            kind: "n".to_string(),
            value: Some("v".to_string()),
        },
        WriteOp::SetNodeKind {
            node: node_ref,
            kind: "t".to_string(),
            value: Some("w".to_string()),
        },
    ]) {
        Ok(ids) => ids,
        Err(_) => panic!("ref batch"),
    };
    assert_eq!(ids.len(), 2);
    let created = ids[0].get();
    let state = match graph.state() {
        Some(state) => state.clone(),
        None => panic!("state"),
    };
    let oracle_state = replay_oracle_ops(&[
        OracleOp::AddKind {
            kind: "n".to_string(),
        },
        OracleOp::AddKind {
            kind: "t".to_string(),
        },
        OracleOp::CreateNode {
            key: Some("alpha".to_string()),
            kind: "n".to_string(),
            value: Some("v".to_string()),
        },
        OracleOp::SetNodeKind {
            node: created,
            kind: "t".to_string(),
            value: Some("w".to_string()),
        },
    ]);
    assert_eq!(to_oracle_store(&state), oracle_state);
    if retire {
        assert_retired_key_ref(&mut graph, created);
    }
    assert_expect_last_id_mismatch(&mut graph);
}

fn assert_retired_key_ref(graph: &mut Graph, created: u64) {
    write_ok_prop(
        graph,
        Op::RetireNode {
            node: NodeId::new(created),
        },
    );
    match graph.write_batch_ref(&[WriteOp::RetireNode {
        node: NodeRef::Key("alpha".to_string()),
    }]) {
        Err(CoreError::KeyRetired { id, .. }) => assert_eq!(id, created),
        other => panic!("retired {other:?}"),
    }
}

fn assert_expect_last_id_mismatch(graph: &mut Graph) {
    let last = graph.last_id();
    match graph.write_batch_ref_expect(
        &[WriteOp::AddKind {
            kind: "z".to_string(),
        }],
        Some(last.saturating_sub(1)),
    ) {
        Err(CoreError::LastIdMismatch { actual, .. }) => assert_eq!(actual, last),
        other => panic!("mismatch {other:?}"),
    }
}

fn write_ok_prop(graph: &mut Graph, op: Op) {
    if graph.write_at(op, 5).is_err() {
        panic!("write");
    }
}

fn replay_oracle_ops(ops: &[OracleOp]) -> OracleStore {
    let mut store = oracle::genesis(5);
    for op in ops {
        store = oracle::apply(&store, 5, op);
    }
    store
}

#[test]
fn v2_graph_regressions_match_oracle() {
    let dir = TempDir::new();
    let mut graph = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
    };
    seed_v2_graph(&mut graph);
    assert_sorted_kinds(&graph);
    assert_unset_and_edges(&mut graph);
    assert_claims_and_keys(&mut graph);
}

fn seed_checkpoint_claim(graph: &mut Graph) -> EventId {
    write_ok(
        graph,
        Op::AddKind {
            kind: "task".to_string(),
        },
    );
    write_ok(
        graph,
        Op::CreateNode {
            key: Some(String::from("t")),
            kind: "task".to_string(),
            value: None,
        },
    );
    match graph.write_at(
        Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "h".to_string(),
            expires_at: 20,
        },
        5,
    ) {
        Ok(id) => id,
        Err(_) => panic!("claim"),
    }
}

fn assert_checkpoint_slice(graph: &Graph, claim: EventId) {
    let slice = match graph.as_of(claim) {
        Ok(slice) => slice,
        Err(_) => panic!("as_of"),
    };
    let checkpoint = flygraph_core::observation_time(&slice, 80, true);
    assert_eq!(checkpoint, 5);
    assert_eq!(flygraph_core::active_claims(&slice, checkpoint).len(), 1);
    assert!(flygraph_core::ready(&slice, checkpoint).is_empty());
    assert_eq!(
        flygraph_core::node_key(&slice, NodeId::new(3)).as_deref(),
        Some("t")
    );
}

fn assert_live_expiry(graph: &Graph) {
    match graph.state() {
        Some(state) => {
            assert!(flygraph_core::active_claims(state, 80).is_empty());
            assert_eq!(flygraph_core::ready(state, 80).len(), 1);
        }
        None => panic!("state"),
    }
}

#[test]
fn as_of_claim_observers_use_checkpoint_time() {
    let dir = TempDir::new();
    let mut graph = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
    };
    let claim = seed_checkpoint_claim(&mut graph);
    assert_checkpoint_slice(&graph, claim);
    assert_live_expiry(&graph);
}

fn seed_claimed_task(graph: &mut Graph) -> EventId {
    write_ok(
        graph,
        Op::AddKind {
            kind: "task".to_string(),
        },
    );
    write_ok(
        graph,
        Op::CreateNode {
            key: Some(String::from("t")),
            kind: "task".to_string(),
            value: None,
        },
    );
    match graph.write_at(
        Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "h".to_string(),
            expires_at: 50,
        },
        5,
    ) {
        Ok(id) => id,
        Err(_) => panic!("claim"),
    }
}

fn graph_state(graph: &Graph) -> &State {
    match graph.state() {
        Some(state) => state,
        None => panic!("state"),
    }
}

fn assert_retired_claim_row(graph: &Graph, claim: EventId) {
    match flygraph_core::claim_of(graph_state(graph), ClaimId::new(claim.get())) {
        Some(row) => {
            assert_eq!(row.node.get(), 3);
            assert_eq!(
                flygraph_core::observed_claim_status(row, 5),
                flygraph_core::ObservedClaimStatus::Leased
            );
        }
        None => panic!("claim row"),
    }
}

#[test]
fn retiring_node_drops_active_claims_and_keeps_as_of() {
    let dir = TempDir::new();
    let mut graph = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
    };
    let claim = seed_claimed_task(&mut graph);
    assert_eq!(graph.active_claims(5).len(), 1);
    write_ok(
        &mut graph,
        Op::RetireNode {
            node: NodeId::new(3),
        },
    );
    assert!(graph.active_claims(5).is_empty());
    assert!(graph.claims_filtered(5, None).is_empty());
    assert!(graph.claims_filtered(5, Some(NodeId::new(3))).is_empty());
    let slice = match graph.as_of(claim) {
        Ok(slice) => slice,
        Err(_) => panic!("as_of"),
    };
    assert_eq!(flygraph_core::active_claims(&slice, 5).len(), 1);
    assert_retired_claim_row(&graph, claim);
    let oracle_state = replay_oracle_from_graph(graph_state(&graph));
    assert!(oracle::active_claims(&oracle_state, 5).is_empty());
}

fn replay_oracle_from_graph(state: &State) -> OracleStore {
    let genesis_time = match state.events().first() {
        Some(event) => event.time,
        None => 5,
    };
    let mut store = oracle::genesis(genesis_time);
    for event in state.events().iter().skip(1) {
        match flygraph_core::decode_record(&event.payload) {
            Ok(flygraph_core::Record::Op(op)) => {
                store = oracle::apply(&store, event.time, &to_oracle_op(&op));
            }
            _ => panic!("payload"),
        }
    }
    store
}

#[test]
fn done_kind_excludes_finished_ready_nodes() {
    let dir = TempDir::new();
    let mut graph = match Graph::create_with_clock(dir.path(), FixedClock::new(5)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
    };
    write_ok(
        &mut graph,
        Op::AddKind {
            kind: "task".to_string(),
        },
    );
    write_ok(
        &mut graph,
        Op::AddKind {
            kind: "done".to_string(),
        },
    );
    write_ok(
        &mut graph,
        Op::AddKind {
            kind: "depends".to_string(),
        },
    );
    write_ok(
        &mut graph,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    write_ok(
        &mut graph,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    write_ok(
        &mut graph,
        Op::CreateEdge {
            src: NodeId::new(5),
            dst: NodeId::new(6),
            kind: "depends".to_string(),
        },
    );
    write_ok(
        &mut graph,
        Op::SetNodeKind {
            node: NodeId::new(6),
            kind: "done".to_string(),
            value: None,
        },
    );
    let ready = graph.ready_filtered(5, &["depends"], &["done"], &[], &[], &[]);
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].node.get(), 5);
    let bare = graph.ready_filtered(5, &["depends"], &[], &[], &[], &[]);
    assert!(bare.iter().all(|node| node.node.get() != 5));
    assert!(bare.iter().any(|node| node.node.get() == 6));
}

fn genesis_log(now: i64) -> Vec<u8> {
    let mut bytes = encode_header(log_header()).to_vec();
    bytes.extend(genesis_frame_bytes(now));
    bytes
}

fn genesis_frame_bytes(now: i64) -> Vec<u8> {
    let event = match genesis_event(now) {
        Ok(event) => event,
        Err(_) => panic!("genesis"),
    };
    match encode_frame(std::slice::from_ref(&event)) {
        Ok(frame) => frame,
        Err(_) => panic!("frame"),
    }
}

fn later_frame_bytes(now: i64) -> Vec<u8> {
    let store = oracle::genesis(now);
    let op = OracleOp::AddKind {
        kind: String::from("task"),
    };
    let (event, _) = match oracle::write_event(&store, now, &op) {
        Ok(pair) => pair,
        Err(_) => panic!("later"),
    };
    oracle::encode_frame(std::slice::from_ref(&event))
}

fn assert_header_torn_prefix(bytes: &[u8], extra: usize, now: i64) {
    let temp = TempDir::new();
    write_store(temp.path(), true, Some(bytes));
    assert_torn_not_halted(temp.path());
    match Graph::create_report(temp.path(), FixedClock::new(now)) {
        Ok(graph) => {
            assert!(graph.created());
            assert_truncated_bytes(graph.repairs(), extra as u64);
        }
        Err(fail) => panic!("create torn {}", fail.error),
    }
}

fn assert_complete_torn_prefix(bytes: &[u8], extra: usize, now: i64) {
    let temp = TempDir::new();
    write_store(temp.path(), true, Some(bytes));
    assert_torn_not_halted(temp.path());
    match Graph::open_report(temp.path(), FixedClock::new(now)) {
        Ok(graph) => assert_truncated_bytes(graph.repairs(), extra as u64),
        Err(fail) => panic!("open torn {}", fail.error),
    }
}

fn assert_torn_not_halted(dir: &Path) {
    match Graph::open_shared_with_clock(dir, FixedClock::new(5)) {
        Err(CoreError::Torn) => {}
        Err(CoreError::Corrupt { damage, .. }) => panic!("halted {damage}"),
        Err(error) => panic!("torn class {error}"),
        Ok(_) => panic!("opened torn"),
    }
}

fn assert_truncated_bytes(repairs: &[Repair], extra: u64) {
    let found = repairs.iter().any(|repair| {
        matches!(
            repair,
            Repair::TruncatedTorn { bytes } if *bytes == extra
        )
    });
    if !found {
        panic!("truncatedTorn {extra} {repairs:?}");
    }
}

fn header_bytes() -> Vec<u8> {
    encode_header(log_header()).to_vec()
}

fn write_store(dir: &Path, lock: bool, log: Option<&[u8]>) {
    if fs::create_dir_all(dir).is_err() {
        panic!("dir");
    }
    if lock && fs::write(dir.join("lock"), []).is_err() {
        panic!("lock");
    }
    if let Some(bytes) = log
        && fs::write(log_path(dir), bytes).is_err()
    {
        panic!("log");
    }
}

fn disk_bytes(dir: &Path) -> (bool, Option<Vec<u8>>, bool) {
    let lock = dir.join("lock").is_file();
    let log = fs::read(log_path(dir)).ok();
    let tmp = dir.join("log.tmp").exists();
    (lock, log, tmp)
}

fn ancestor_is_file(dir: &Path) -> bool {
    let mut current = dir.to_path_buf();
    loop {
        match current.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                if parent.exists() && !parent.is_dir() {
                    return true;
                }
                if parent.exists() {
                    return false;
                }
                current = parent.to_path_buf();
            }
            _ => return false,
        }
    }
}

fn dir_state(dir: &Path) -> oracle::DirState {
    if dir.as_os_str().is_empty() {
        return oracle::DirState {
            lock: false,
            log: oracle::LogEntry::BadPath,
        };
    }
    if dir.exists() && !dir.is_dir() {
        return oracle::DirState {
            lock: false,
            log: oracle::LogEntry::BadPath,
        };
    }
    if ancestor_is_file(dir) {
        return oracle::DirState {
            lock: false,
            log: oracle::LogEntry::BadPath,
        };
    }
    if dir.join("flygraph.db").is_file() {
        return oracle::DirState {
            lock: dir.join("lock").is_file(),
            log: oracle::LogEntry::Legacy,
        };
    }
    let lock_path = dir.join("lock");
    if lock_path.exists() && !lock_path.is_file() {
        return oracle::DirState {
            lock: false,
            log: oracle::LogEntry::BadPath,
        };
    }
    let log_path = log_path(dir);
    let lock = lock_path.is_file();
    oracle::DirState {
        lock,
        log: log_entry(&log_path),
    }
}

fn log_entry(path: &Path) -> oracle::LogEntry {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => followed_log(path),
        Ok(meta) if meta.is_file() => read_log_entry(path),
        Ok(_) => oracle::LogEntry::BadPath,
        Err(_) => oracle::LogEntry::Absent,
    }
}

fn followed_log(path: &Path) -> oracle::LogEntry {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => read_log_entry(path),
        _ => oracle::LogEntry::BadPath,
    }
}

fn read_log_entry(path: &Path) -> oracle::LogEntry {
    match fs::read(path) {
        Ok(bytes) => oracle::LogEntry::Bytes(bytes),
        Err(_) => oracle::LogEntry::BadPath,
    }
}

fn map_repair(repair: &Repair) -> oracle::Repair {
    match repair {
        Repair::TruncatedTorn { bytes } => oracle::Repair::TruncatedTorn { bytes: *bytes },
        Repair::RecreatedLock => oracle::Repair::RecreatedLock,
        Repair::CompletedGenesis => oracle::Repair::CompletedGenesis,
    }
}

fn map_error(error: &CoreError) -> oracle::OpenError {
    match error {
        CoreError::NotFound { kind: "store", .. } => oracle::OpenError::NotFound,
        CoreError::HeaderOnly => oracle::OpenError::HeaderOnly,
        CoreError::LockMissing => oracle::OpenError::LockMissing,
        CoreError::Torn => oracle::OpenError::Torn,
        CoreError::Corrupt { offset, damage } => oracle::OpenError::Halted {
            offset: *offset as usize,
            damage: map_damage(*damage),
        },
        CoreError::CorruptHeader => {
            oracle::OpenError::BadHeader(oracle::HeaderError::CorruptHeader)
        }
        CoreError::BadVersion => oracle::OpenError::BadHeader(oracle::HeaderError::BadVersion),
        CoreError::Io { .. } => oracle::OpenError::BadPath,
        CoreError::LegacyStore => oracle::OpenError::Legacy,
        _ => panic!("error {error}"),
    }
}

fn map_damage(damage: flygraph_core::Damage) -> oracle::Damage {
    match damage {
        flygraph_core::Damage::BadLengthChecksum => oracle::Damage::BadLengthChecksum,
        flygraph_core::Damage::BadLength => oracle::Damage::BadLength,
        flygraph_core::Damage::BadChecksum => oracle::Damage::BadChecksum,
        flygraph_core::Damage::BadBody => oracle::Damage::BadBody,
    }
}

fn assert_create(dir: &Path, now: i64) {
    let before = dir_state(dir);
    let expected = oracle::create(&before, now);
    match Graph::create_with_clock(dir, FixedClock::new(now)) {
        Ok(graph) => {
            match &expected.result {
                Ok(_) => {}
                Err(_) => panic!("create refused"),
            }
            assert_eq!(graph.created(), expected.created);
            let repairs: Vec<_> = graph.repairs().iter().map(map_repair).collect();
            assert_eq!(repairs, expected.repairs);
        }
        Err(error) => match &expected.result {
            Err(want) => assert_eq!(map_error(&error), *want),
            Ok(_) => panic!("create failed {error}"),
        },
    }
    let after = dir_state(dir);
    assert_eq!(after.lock, expected.dir.lock);
    assert_eq!(after.log, expected.dir.log);
}

fn assert_open_write(dir: &Path) {
    let before = dir_state(dir);
    let expected = oracle::open_write(&before);
    match Graph::open_with_clock(dir, FixedClock::new(5)) {
        Ok(graph) => {
            match &expected.result {
                Ok(_) => {}
                Err(_) => panic!("open refused"),
            }
            assert!(!graph.created());
            let repairs: Vec<_> = graph.repairs().iter().map(map_repair).collect();
            assert_eq!(repairs, expected.repairs);
        }
        Err(error) => match &expected.result {
            Err(want) => assert_eq!(map_error(&error), *want),
            Ok(_) => panic!("open failed {error}"),
        },
    }
    let after = dir_state(dir);
    assert_eq!(after.lock, expected.dir.lock);
    assert_eq!(after.log, expected.dir.log);
}

fn assert_open_read(dir: &Path) {
    let before_disk = disk_bytes(dir);
    let before = dir_state(dir);
    let expected = oracle::open_read(&before);
    match Graph::open_shared_with_clock(dir, FixedClock::new(5)) {
        Ok(graph) => {
            match &expected.result {
                Ok(_) => {}
                Err(_) => panic!("read refused"),
            }
            assert!(!graph.created());
            assert!(graph.repairs().is_empty());
        }
        Err(error) => match &expected.result {
            Err(want) => assert_eq!(map_error(&error), *want),
            Ok(_) => panic!("read failed {error}"),
        },
    }
    assert_eq!(disk_bytes(dir), before_disk);
    let after = dir_state(dir);
    assert_eq!(after, before);
}

fn run_lifecycle_case(setup: impl Fn(&Path), now: i64) {
    let create_dir = TempDir::new();
    setup(create_dir.path());
    assert_create(create_dir.path(), now);
    let write_dir = TempDir::new();
    setup(write_dir.path());
    assert_open_write(write_dir.path());
    let read_dir = TempDir::new();
    setup(read_dir.path());
    assert_open_read(read_dir.path());
}

#[test]
fn lifecycle_matrix_matches_oracle() {
    let now = 5;
    let complete = genesis_log(now);
    let mut torn = complete.clone();
    torn.extend_from_slice(&[1, 2, 3]);
    let header = header_bytes();
    let mut header_torn = header.clone();
    header_torn.extend_from_slice(&[1, 2, 3]);
    run_lifecycle_case(|_| {}, now);
    run_lifecycle_case(
        |dir| {
            if fs::create_dir_all(dir).is_err() {
                panic!("dir");
            }
            if fs::write(dir.join("lock"), []).is_err() {
                panic!("lock");
            }
        },
        now,
    );
    run_lifecycle_case(
        |dir| {
            if fs::create_dir_all(dir).is_err() {
                panic!("dir");
            }
            if fs::write(dir.join("lock"), []).is_err() {
                panic!("lock");
            }
            if fs::write(dir.join("log.tmp"), b"partial").is_err() {
                panic!("tmp");
            }
        },
        now,
    );
    run_lifecycle_case(|dir| write_store(dir, true, Some(&header)), now);
    run_lifecycle_case(|dir| write_store(dir, false, Some(&header)), now);
    run_lifecycle_case(|dir| write_store(dir, true, Some(&header_torn)), now);
    run_lifecycle_case(|dir| write_store(dir, false, Some(&header_torn)), now);
    run_lifecycle_case(|dir| write_store(dir, true, Some(&complete)), now);
    run_lifecycle_case(|dir| write_store(dir, true, Some(&torn)), now);
    run_lifecycle_case(|dir| write_store(dir, false, Some(&complete)), now);
    run_lifecycle_case(|dir| write_store(dir, false, Some(&torn)), now);
    let mut halted = complete.clone();
    halted.extend_from_slice(&[0u8; 8]);
    run_lifecycle_case(|dir| write_store(dir, true, Some(&halted)), now);
    run_lifecycle_case(|dir| write_store(dir, false, Some(&halted)), now);
    run_lifecycle_case(|dir| write_store(dir, true, Some(&[])), now);
    run_lifecycle_case(|dir| write_store(dir, false, Some(&[])), now);
    let v1 = flygraph_core::encode_header_version(1, log_header());
    run_lifecycle_case(|dir| write_store(dir, true, Some(&v1)), now);
    run_lifecycle_case(|dir| write_store(dir, false, Some(&v1)), now);
    let mut bad_checksum = complete.clone();
    if let Some(last) = bad_checksum.last_mut() {
        *last ^= 0xff;
    }
    run_lifecycle_case(|dir| write_store(dir, true, Some(&bad_checksum)), now);
    run_lifecycle_case(|dir| write_store(dir, false, Some(&bad_checksum)), now);
    let genesis_frame = genesis_frame_bytes(now);
    if genesis_frame.len() != 37 {
        panic!("genesis frame {}", genesis_frame.len());
    }
    for extra in 1..genesis_frame.len() {
        let mut torn_first = header.clone();
        torn_first.extend_from_slice(&genesis_frame[..extra]);
        run_lifecycle_case(|dir| write_store(dir, true, Some(&torn_first)), now);
        run_lifecycle_case(|dir| write_store(dir, false, Some(&torn_first)), now);
        assert_header_torn_prefix(&torn_first, extra, now);
    }
    let later = later_frame_bytes(now);
    for extra in 1..later.len() {
        let mut torn_tail = complete.clone();
        torn_tail.extend_from_slice(&later[..extra]);
        run_lifecycle_case(|dir| write_store(dir, true, Some(&torn_tail)), now);
        run_lifecycle_case(|dir| write_store(dir, false, Some(&torn_tail)), now);
        assert_complete_torn_prefix(&torn_tail, extra, now);
    }
    run_lifecycle_case(
        |dir| {
            write_store(dir, true, Some(&complete));
            if fs::write(dir.join("flygraph.db"), b"sqlite").is_err() {
                panic!("legacy");
            }
        },
        now,
    );
    run_lifecycle_case(
        |dir| {
            if fs::create_dir_all(dir).is_err() {
                panic!("dir");
            }
            if fs::create_dir(dir.join("log")).is_err() {
                panic!("log dir");
            }
        },
        now,
    );
    let parent = TempDir::new();
    if fs::create_dir_all(parent.path()).is_err() {
        panic!("parent");
    }
    let file = parent.path().join("file");
    if fs::write(&file, b"x").is_err() {
        panic!("file");
    }
    let nested = file.join("store");
    assert_create(&nested, now);
    assert_open_write(&nested);
    assert_open_read(&nested);
    let deep = TempDir::new();
    let missing = deep.path().join("a").join("b").join("store");
    assert_create(&missing, now);
    let missing_open = TempDir::new();
    let absent = missing_open.path().join("a").join("b").join("store");
    assert_open_write(&absent);
    assert_open_read(&absent);
    #[cfg(unix)]
    {
        let temp = TempDir::new();
        if fs::create_dir_all(temp.path()).is_err() {
            panic!("dir");
        }
        if std::os::unix::fs::symlink(temp.path().join("missing"), temp.path().join("log")).is_err()
        {
            panic!("symlink");
        }
        if fs::write(temp.path().join("lock"), []).is_err() {
            panic!("lock");
        }
        assert_create(temp.path(), now);
        assert_open_write(temp.path());
        assert_open_read(temp.path());
    }
    write_fails_after_repair(now);
    racing_writers_report_one_lock();
    lock_fail_after_create_reports_recreated();
    entry_kind_fail_after_lock_reports_recreated();
    #[cfg(unix)]
    {
        readonly_open_reports_recreated_lock();
        truncate_sync_fail_reports_truncated();
    }
}

fn write_fails_after_repair(now: i64) {
    let temp = TempDir::new();
    let complete = genesis_log(now);
    let mut torn = complete.clone();
    torn.extend_from_slice(&[1, 2, 3]);
    write_store(temp.path(), false, Some(&torn));
    let mut graph = match Graph::open_with_clock(temp.path(), FixedClock::new(now)) {
        Ok(graph) => graph,
        Err(error) => panic!("open {error}"),
    };
    if graph.repairs().is_empty() {
        panic!("repair");
    }
    match graph.write(Op::CreateNode {
        key: None,
        kind: String::from("missing"),
        value: None,
    }) {
        Err(CoreError::Rejected { .. }) => {}
        other => panic!("write {other:?}"),
    }
    if graph.repairs().is_empty() {
        panic!("repairs dropped");
    }
}

fn racing_writers_report_one_lock() {
    let temp = TempDir::new();
    let path = temp.path().to_path_buf();
    match Graph::create_with_clock(&path, FixedClock::new(5)) {
        Ok(_) => {}
        Err(error) => panic!("create {error}"),
    }
    if fs::remove_file(path.join("lock")).is_err() {
        panic!("lock");
    }
    let first = path.clone();
    let second = path;
    let left = thread::spawn(move || open_repairs(&first));
    let right = thread::spawn(move || open_repairs(&second));
    let a = match left.join() {
        Ok(repairs) => repairs,
        Err(_) => panic!("join"),
    };
    let b = match right.join() {
        Ok(repairs) => repairs,
        Err(_) => panic!("join"),
    };
    let count = recreated_count(&a) + recreated_count(&b);
    if count != 1 {
        panic!("recreatedLock {count}");
    }
}

fn open_repairs(dir: &Path) -> Vec<Repair> {
    match Graph::open_wait_with_clock(dir, 1000, FixedClock::new(5)) {
        Ok(graph) => graph.repairs().to_vec(),
        Err(error) => panic!("open {error}"),
    }
}

fn recreated_count(repairs: &[Repair]) -> usize {
    repairs
        .iter()
        .filter(|repair| matches!(repair, Repair::RecreatedLock))
        .count()
}

fn lock_fail_after_create_reports_recreated() {
    let mut caught = false;
    for _ in 0..256 {
        if try_lock_fail_after_create() {
            caught = true;
            break;
        }
    }
    if !caught {
        panic!("lock fail after create");
    }
}

fn try_lock_fail_after_create() -> bool {
    let temp = TempDir::new();
    let path = temp.path().to_path_buf();
    write_store(&path, false, Some(&genesis_log(5)));
    let child_path = path.clone();
    let done = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&done);
    let child = thread::spawn(move || {
        let result = Store::try_open_reported(&child_path);
        flag.store(true, Ordering::Relaxed);
        result
    });
    let held = hold_lock_when_created(&path, &done);
    let result = match child.join() {
        Ok(result) => result,
        Err(_) => panic!("join"),
    };
    match (held, result) {
        (Some(_file), Err(fail)) => {
            assert_lock_fail_repairs(&fail);
            true
        }
        _ => false,
    }
}

fn hold_lock_when_created(dir: &Path, done: &AtomicBool) -> Option<fs::File> {
    let lock = dir.join("lock");
    while !done.load(Ordering::Relaxed) {
        if lock.is_file()
            && let Ok(file) = fs::OpenOptions::new().read(true).write(true).open(&lock)
            && file.try_lock().is_ok()
        {
            return Some(file);
        }
        thread::yield_now();
    }
    None
}

fn assert_lock_fail_repairs(fail: &flygraph_store::StoreOpenError) {
    match fail.error {
        flygraph_store::StoreError::Locked => {}
        ref error => panic!("lock fail {error}"),
    }
    if recreated_count(&fail.repairs) != 1 {
        panic!("lock fail repairs {:?}", fail.repairs);
    }
}

fn entry_kind_fail_after_lock_reports_recreated() {
    let mut caught = false;
    for _ in 0..256 {
        if try_entry_kind_fail_after_lock() {
            caught = true;
            break;
        }
    }
    if !caught {
        panic!("entry_kind fail after lock");
    }
}

fn try_entry_kind_fail_after_lock() -> bool {
    let temp = TempDir::new();
    let path = temp.path().to_path_buf();
    write_store(&path, false, Some(&genesis_log(5)));
    let child_path = path.clone();
    let done = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&done);
    let child = thread::spawn(move || {
        let result = Store::open_reported(&child_path);
        flag.store(true, Ordering::Relaxed);
        result
    });
    let held = hold_lock_when_created(&path, &done);
    if held.is_some() && replace_log_with_dir(&path) {
        drop(held);
        let result = match child.join() {
            Ok(result) => result,
            Err(_) => panic!("join"),
        };
        return match result {
            Err(fail) if recreated_count(&fail.repairs) == 1 => true,
            Ok(_) => false,
            Err(_) => false,
        };
    }
    drop(held);
    let _ = child.join();
    false
}

fn replace_log_with_dir(dir: &Path) -> bool {
    let log = log_path(dir);
    if fs::remove_file(&log).is_err() {
        return false;
    }
    fs::create_dir(&log).is_ok()
}

#[cfg(unix)]
fn readonly_open_reports_recreated_lock() {
    if unix_root() {
        return;
    }
    let temp = TempDir::new();
    write_store(temp.path(), false, Some(&genesis_log(5)));
    set_mode(&log_path(temp.path()), 0o444);
    match Graph::open_report(temp.path(), FixedClock::new(5)) {
        Err(fail) => {
            set_mode(&log_path(temp.path()), 0o644);
            if !temp.path().join("lock").is_file() {
                panic!("readonly lock");
            }
            if recreated_count(&fail.repairs) != 1 {
                panic!("readonly repairs {:?}", fail.repairs);
            }
        }
        Ok(_) => {
            set_mode(&log_path(temp.path()), 0o644);
            panic!("readonly open");
        }
    }
}

#[cfg(unix)]
fn truncate_sync_fail_reports_truncated() {
    if unix_root() {
        return;
    }
    let temp = TempDir::new();
    let complete = genesis_log(5);
    let mut torn = complete.clone();
    torn.extend_from_slice(&later_frame_bytes(5)[..8]);
    write_store(temp.path(), true, Some(&torn));
    set_mode(temp.path(), 0o300);
    let result = Graph::open_report(temp.path(), FixedClock::new(5));
    set_mode(temp.path(), 0o755);
    match result {
        Err(fail) => {
            assert_truncated_bytes(&fail.repairs, 8);
            let kept = match fs::read(log_path(temp.path())) {
                Ok(bytes) => bytes,
                Err(_) => panic!("log"),
            };
            if kept != complete {
                panic!("truncated bytes");
            }
        }
        Ok(_) => panic!("dir sync"),
    }
}

#[cfg(unix)]
fn unix_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|line| line.starts_with("Uid:"))
                .and_then(|line| line.split_whitespace().nth(1))
                .map(|uid| uid == "0")
        })
        .unwrap_or(false)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    if fs::set_permissions(path, fs::Permissions::from_mode(mode)).is_err() {
        panic!("chmod");
    }
}
