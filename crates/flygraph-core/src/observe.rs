use crate::state::{
    ClaimRow, EdgeEntry, Event, KindAction, NodeKindAction, NodeKindRow, Slot, State,
    claim_retired, claim_slot, edge_known, edge_retired, edge_slot, event_by_id, kind_known,
    kind_retired, node_has_kind, node_held, node_known, node_live, node_retired, node_slot,
    rebuild_index,
};
use flygraph_spec::{ClaimId, EdgeId, EventId, NodeId};
use std::collections::HashMap;

#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityType {
    Genesis,
    Vocab,
    RetiredVocab,
    Node,
    RetiredNode,
    Edge,
    RetiredEdge,
    Claim,
    RetiredClaim,
    Event,
    Unknown,
}

impl EntityType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Genesis => "genesis",
            Self::Vocab => "vocab",
            Self::RetiredVocab => "retiredVocab",
            Self::Node => "node",
            Self::RetiredNode => "retiredNode",
            Self::Edge => "edge",
            Self::RetiredEdge => "retiredEdge",
            Self::Claim => "claim",
            Self::RetiredClaim => "retiredClaim",
            Self::Event => "event",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeView {
    pub node: NodeId,
    pub key: Option<String>,
    pub kinds: Vec<(String, Option<String>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeView {
    pub edge: EdgeId,
    pub src: NodeId,
    pub dst: NodeId,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub kinds: Vec<String>,
    pub nodes: Vec<NodeView>,
    pub edges: Vec<EdgeView>,
    pub claims: Vec<ClaimRow>,
}

pub fn as_of(state: &State, at_id: u64) -> State {
    let mut slice = State {
        events: state
            .events
            .iter()
            .filter(|event| event.id.get() <= at_id)
            .cloned()
            .collect(),
        kinds: state
            .kinds
            .iter()
            .filter(|row| row.event_id.get() <= at_id)
            .cloned()
            .collect(),
        nodes: state
            .nodes
            .iter()
            .filter(|row| row.event_id.get() <= at_id)
            .cloned()
            .collect(),
        node_kinds: state
            .node_kinds
            .iter()
            .filter(|row| row.event_id.get() <= at_id)
            .cloned()
            .collect(),
        edges: state
            .edges
            .iter()
            .filter(|row| row.event_id.get() <= at_id)
            .cloned()
            .collect(),
        claims: state
            .claims
            .iter()
            .filter(|row| row.event_id.get() <= at_id)
            .cloned()
            .collect(),
        index: crate::state::StateIndex::default(),
    };
    rebuild_index(&mut slice);
    slice
}

pub fn kinds_of(state: &State) -> Vec<String> {
    state
        .kinds
        .iter()
        .filter(|row| row.action == KindAction::Add && !kind_retired(state, &row.kind))
        .map(|row| row.kind.clone())
        .collect()
}

pub fn unknown_kinds(state: &State, names: &[&str]) -> Vec<String> {
    let mut unknown: Vec<String> = names
        .iter()
        .filter(|name| !kind_known(state, name))
        .map(|name| (*name).to_string())
        .collect();
    unknown.sort();
    unknown.dedup();
    unknown
}

fn current_node_kinds(state: &State, node: NodeId) -> Vec<(String, Option<String>)> {
    let mut kinds = Vec::new();
    if let Some(slot) = node_slot(state, node) {
        for (kind, action) in &slot.kinds {
            if let NodeKindAction::Set { value } = action {
                kinds.push((kind.clone(), value.clone()));
            }
        }
    }
    kinds.sort_by(|left, right| left.0.cmp(&right.0));
    kinds
}

pub fn node_view(state: &State, node: NodeId) -> Option<NodeView> {
    if node_live(state, node) {
        let key = node_slot(state, node).and_then(|slot| slot.key.clone());
        Some(NodeView {
            node,
            key,
            kinds: current_node_kinds(state, node),
        })
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyLookup {
    Missing,
    Retired(NodeId),
    Active(NodeId),
}

pub fn key_lookup(state: &State, key: &str) -> KeyLookup {
    match state.index.keys.get(key) {
        None => KeyLookup::Missing,
        Some(node) if node_retired(state, *node) => KeyLookup::Retired(*node),
        Some(node) => KeyLookup::Active(*node),
    }
}

pub fn node_by_key(state: &State, key: &str) -> Option<NodeView> {
    match key_lookup(state, key) {
        KeyLookup::Active(node) => node_view(state, node),
        KeyLookup::Missing | KeyLookup::Retired(_) => None,
    }
}

pub fn active_nodes(state: &State) -> Vec<NodeView> {
    state
        .index
        .slots
        .iter()
        .filter_map(|slot| match slot {
            Slot::Node(node) => node_view(state, node.id),
            Slot::Empty | Slot::Edge(_) | Slot::Claim(_) => None,
        })
        .collect()
}

pub fn edge_view(state: &State, edge: EdgeId) -> Option<EdgeView> {
    match edge_slot(state, edge) {
        Some(slot) if node_live(state, slot.src) && node_live(state, slot.dst) && !slot.retired => {
            match &slot.current {
                EdgeEntry::Linked { kind } => Some(EdgeView {
                    edge,
                    src: slot.src,
                    dst: slot.dst,
                    kind: kind.clone(),
                }),
                EdgeEntry::Retired => None,
            }
        }
        Some(_) | None => None,
    }
}

pub fn active_edges(state: &State) -> Vec<EdgeView> {
    state
        .index
        .slots
        .iter()
        .filter_map(|slot| match slot {
            Slot::Edge(edge) => edge_view(state, edge.id),
            Slot::Empty | Slot::Node(_) | Slot::Claim(_) => None,
        })
        .collect()
}

pub fn active_claims(state: &State, ts: i64) -> Vec<ClaimRow> {
    state
        .index
        .slots
        .iter()
        .filter_map(|slot| match slot {
            Slot::Claim(claim)
                if !claim.retired
                    && ts < claim.lease.expires_at
                    && node_live(state, claim.lease.node) =>
            {
                Some(claim.last.clone())
            }
            Slot::Claim(_) | Slot::Empty | Slot::Node(_) | Slot::Edge(_) => None,
        })
        .collect()
}

pub fn observe(state: &State, ts: i64) -> Observation {
    Observation {
        kinds: kinds_of(state),
        nodes: active_nodes(state),
        edges: active_edges(state),
        claims: active_claims(state, ts),
    }
}

pub fn ready(state: &State, ts: i64) -> Vec<NodeView> {
    active_nodes(state)
        .into_iter()
        .filter(|view| !node_held(state, view.node, ts))
        .collect()
}

fn has_all(view: &NodeView, all_of: &[&str]) -> bool {
    all_of
        .iter()
        .all(|kind| view.kinds.iter().any(|pair| pair.0 == *kind))
}

fn has_any(view: &NodeView, any_of: &[&str]) -> bool {
    any_of.is_empty()
        || any_of
            .iter()
            .any(|kind| view.kinds.iter().any(|pair| pair.0 == *kind))
}

fn has_none(view: &NodeView, none_of: &[&str]) -> bool {
    none_of
        .iter()
        .all(|kind| !view.kinds.iter().any(|pair| pair.0 == *kind))
}

fn matches_value(view: &NodeView, value_kind: Option<&str>, value: Option<&str>) -> bool {
    match value {
        None => true,
        Some(text) => match value_kind {
            None => view
                .kinds
                .iter()
                .any(|pair| pair.1.as_deref() == Some(text)),
            Some(kind) => view
                .kinds
                .iter()
                .any(|pair| pair.0 == kind && pair.1.as_deref() == Some(text)),
        },
    }
}

pub fn nodes_filtered(
    state: &State,
    all_of: &[&str],
    any_of: &[&str],
    none_of: &[&str],
    value_kind: Option<&str>,
    value: Option<&str>,
) -> Vec<NodeView> {
    active_nodes(state)
        .into_iter()
        .filter(|view| {
            has_all(view, all_of)
                && has_any(view, any_of)
                && has_none(view, none_of)
                && matches_value(view, value_kind, value)
        })
        .collect()
}

pub fn nodes_by_value(state: &State, kind: Option<&str>, value: &str) -> Vec<NodeView> {
    nodes_filtered(state, &[], &[], &[], kind, Some(value))
}

fn out_adjacency(state: &State) -> HashMap<NodeId, Vec<EdgeView>> {
    let mut adj: HashMap<NodeId, Vec<EdgeView>> = HashMap::new();
    for edge in active_edges(state) {
        adj.entry(edge.src).or_default().push(edge);
    }
    adj
}

fn blocked_by(
    state: &State,
    adj: &HashMap<NodeId, Vec<EdgeView>>,
    node: NodeId,
    depends_on: &[&str],
    done_kinds: &[&str],
) -> bool {
    let Some(edges) = adj.get(&node) else {
        return false;
    };
    edges
        .iter()
        .any(|edge| edge_blocks(state, edge, depends_on, done_kinds))
}

fn edge_blocks(state: &State, edge: &EdgeView, depends_on: &[&str], done_kinds: &[&str]) -> bool {
    (depends_on.is_empty() || depends_on.contains(&edge.kind.as_str()))
        && node_live(state, edge.dst)
        && !done_kinds
            .iter()
            .any(|kind| node_has_kind(state, edge.dst, kind))
}

pub fn ready_filtered(
    state: &State,
    ts: i64,
    depends_on: &[&str],
    done_kinds: &[&str],
    all_of: &[&str],
    any_of: &[&str],
    none_of: &[&str],
) -> Vec<NodeView> {
    let adj = out_adjacency(state);
    ready(state, ts)
        .into_iter()
        .filter(|view| {
            has_all(view, all_of)
                && has_any(view, any_of)
                && has_none(view, none_of)
                && !done_kinds
                    .iter()
                    .any(|kind| node_has_kind(state, view.node, kind))
                && !blocked_by(state, &adj, view.node, depends_on, done_kinds)
        })
        .collect()
}

pub fn list_nodes(state: &State, include_kinds: &[&str], exclude_kinds: &[&str]) -> Vec<NodeView> {
    nodes_filtered(state, &[], include_kinds, exclude_kinds, None, None)
}

pub fn unclaimed_filtered(
    state: &State,
    ts: i64,
    include_kinds: &[&str],
    exclude_kinds: &[&str],
) -> Vec<NodeView> {
    ready(state, ts)
        .into_iter()
        .filter(|view| has_any(view, include_kinds) && has_none(view, exclude_kinds))
        .collect()
}

pub fn list_edges(state: &State, include_kinds: &[&str]) -> Vec<EdgeView> {
    filter_edges(active_edges(state), include_kinds)
}

pub fn edges_filtered(
    state: &State,
    kind: Option<&str>,
    src: Option<NodeId>,
    dst: Option<NodeId>,
) -> Vec<EdgeView> {
    active_edges(state)
        .into_iter()
        .filter(|edge| {
            kind.is_none_or(|want| edge.kind == want)
                && src.is_none_or(|want| edge.src == want)
                && dst.is_none_or(|want| edge.dst == want)
        })
        .collect()
}

pub fn claims_filtered(state: &State, ts: i64, node: Option<NodeId>) -> Vec<ClaimRow> {
    active_claims(state, ts)
        .into_iter()
        .filter(|row| node.is_none_or(|want| row.node == want))
        .collect()
}

pub fn filter_nodes(
    nodes: Vec<NodeView>,
    include_kinds: &[&str],
    exclude_kinds: &[&str],
) -> Vec<NodeView> {
    nodes
        .into_iter()
        .filter(|view| has_any(view, include_kinds) && has_none(view, exclude_kinds))
        .collect()
}

fn filter_edges(edges: Vec<EdgeView>, include_kinds: &[&str]) -> Vec<EdgeView> {
    if include_kinds.is_empty() {
        return edges;
    }
    edges
        .into_iter()
        .filter(|view| include_kinds.contains(&view.kind.as_str()))
        .collect()
}

pub fn entity_type(state: &State, id: EventId) -> EntityType {
    if event_of(state, id).is_none() {
        return EntityType::Unknown;
    }
    if id.get() == 1 {
        return EntityType::Genesis;
    }
    if let Some(found) = kind_entity(state, id) {
        return found;
    }
    if let Some(found) = node_entity(state, id) {
        return found;
    }
    if let Some(found) = edge_entity(state, id) {
        return found;
    }
    if let Some(found) = claim_entity(state, id) {
        return found;
    }
    EntityType::Event
}

fn kind_entity(state: &State, id: EventId) -> Option<EntityType> {
    let row = state.kinds.iter().find(|row| row.event_id == id)?;
    if row.action != KindAction::Add {
        return Some(EntityType::Event);
    }
    if kind_retired(state, &row.kind) {
        Some(EntityType::RetiredVocab)
    } else {
        Some(EntityType::Vocab)
    }
}

fn node_life(state: &State, node: NodeId) -> EntityType {
    if node_retired(state, node) {
        EntityType::RetiredNode
    } else {
        EntityType::Node
    }
}

fn node_entity(state: &State, id: EventId) -> Option<EntityType> {
    let node = NodeId::new(id.get());
    if node_known(state, node) {
        Some(node_life(state, node))
    } else {
        None
    }
}

fn edge_life(state: &State, edge: EdgeId) -> EntityType {
    if edge_retired(state, edge) {
        EntityType::RetiredEdge
    } else {
        EntityType::Edge
    }
}

fn edge_entity(state: &State, id: EventId) -> Option<EntityType> {
    let edge = EdgeId::new(id.get());
    if edge_known(state, edge) {
        Some(edge_life(state, edge))
    } else {
        None
    }
}

fn claim_life(state: &State, claim: ClaimId) -> EntityType {
    if claim_retired(state, claim) {
        EntityType::RetiredClaim
    } else {
        EntityType::Claim
    }
}

fn claim_entity(state: &State, id: EventId) -> Option<EntityType> {
    let claim = ClaimId::new(id.get());
    if claim_known_id(state, claim) {
        Some(claim_life(state, claim))
    } else {
        None
    }
}

fn claim_known_id(state: &State, claim: ClaimId) -> bool {
    claim_slot(state, claim).is_some()
}

pub fn event_of(state: &State, id: EventId) -> Option<&Event> {
    event_by_id(state, id)
}

pub fn claim_of(state: &State, claim: ClaimId) -> Option<&ClaimRow> {
    claim_slot(state, claim).map(|slot| &slot.last)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObservedClaimStatus {
    Leased,
    Expired,
    Retired,
}

impl ObservedClaimStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Leased => "leased",
            Self::Expired => "expired",
            Self::Retired => "retired",
        }
    }
}

pub fn observed_claim_status(row: &ClaimRow, ts: i64) -> ObservedClaimStatus {
    match row.status {
        crate::state::ClaimStatus::Retired => ObservedClaimStatus::Retired,
        crate::state::ClaimStatus::Leased if ts < row.expires_at => ObservedClaimStatus::Leased,
        crate::state::ClaimStatus::Leased => ObservedClaimStatus::Expired,
    }
}

pub fn observation_time(state: &State, now: i64, historical: bool) -> i64 {
    if historical {
        state.last_time()
    } else {
        crate::replay::effective_time(state, now)
    }
}

pub fn node_key(state: &State, node: NodeId) -> Option<String> {
    node_slot(state, node).and_then(|slot| slot.key.clone())
}

pub fn node_kind_rows(state: &State, node: NodeId) -> Vec<&NodeKindRow> {
    state
        .node_kinds
        .iter()
        .filter(|row| row.node == node)
        .collect()
}
