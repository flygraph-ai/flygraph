use crate::state::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, Event, KindAction, NodeAction, NodeKindAction,
    NodeKindRow, State, claim_retired, edge_retired, kind_known, kind_retired, latest_node_kind,
    node_has_kind, node_held, node_known, node_live, node_retired,
};
use flygraph_spec::{ClaimId, EdgeId, EventId, NodeId};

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
    State {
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
    }
}

pub fn kinds_of(state: &State) -> Vec<String> {
    state
        .kinds
        .iter()
        .filter(|row| row.action == KindAction::Add && !kind_retired(&state.kinds, &row.kind))
        .map(|row| row.kind.clone())
        .collect()
}

pub fn unknown_kinds(state: &State, names: &[&str]) -> Vec<String> {
    let mut unknown: Vec<String> = names
        .iter()
        .filter(|name| !kind_known(&state.kinds, name))
        .map(|name| (*name).to_string())
        .collect();
    unknown.sort();
    unknown.dedup();
    unknown
}

fn node_birth_key(state: &State, node: NodeId) -> Option<String> {
    state.nodes.iter().find_map(|row| match &row.action {
        NodeAction::Create { key } if row.node == node => key.clone(),
        _ => None,
    })
}

fn listed_node_kinds(state: &State, node: NodeId) -> Vec<String> {
    let mut kinds = Vec::new();
    for row in &state.node_kinds {
        if row.node == node && !kinds.iter().any(|kind| kind == &row.kind) {
            kinds.push(row.kind.clone());
        }
    }
    kinds
}

fn current_node_kinds(state: &State, node: NodeId) -> Vec<(String, Option<String>)> {
    let mut kinds = Vec::new();
    for kind in listed_node_kinds(state, node) {
        if let Some(row) = latest_node_kind(&state.node_kinds, node, &kind)
            && let NodeKindAction::Set { value } = &row.action
        {
            kinds.push((kind, value.clone()));
        }
    }
    kinds.sort_by(|left, right| left.0.cmp(&right.0));
    kinds
}

pub fn node_view(state: &State, node: NodeId) -> Option<NodeView> {
    if node_live(state, node) {
        Some(NodeView {
            node,
            key: node_birth_key(state, node),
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
    for row in &state.nodes {
        if let NodeAction::Create { key: Some(found) } = &row.action
            && found == key
        {
            if node_retired(&state.nodes, row.node) {
                return KeyLookup::Retired(row.node);
            }
            return KeyLookup::Active(row.node);
        }
    }
    KeyLookup::Missing
}

pub fn node_by_key(state: &State, key: &str) -> Option<NodeView> {
    match key_lookup(state, key) {
        KeyLookup::Active(node) => node_view(state, node),
        KeyLookup::Missing | KeyLookup::Retired(_) => None,
    }
}

pub fn active_nodes(state: &State) -> Vec<NodeView> {
    let mut views: Vec<NodeView> = state
        .nodes
        .iter()
        .filter(|row| row.event_id.get() == row.node.get())
        .filter_map(|row| node_view(state, row.node))
        .collect();
    views.sort_by_key(|view| view.node);
    views
}

fn latest_edge(edges: &[EdgeRow], edge: EdgeId) -> Option<&EdgeRow> {
    edges.iter().rev().find(|row| row.edge == edge)
}

pub fn edge_view(state: &State, edge: EdgeId) -> Option<EdgeView> {
    match latest_edge(&state.edges, edge) {
        Some(EdgeRow {
            src,
            dst,
            entry: EdgeEntry::Linked { kind },
            ..
        }) if node_live(state, *src)
            && node_live(state, *dst)
            && !edge_retired(&state.edges, edge) =>
        {
            Some(EdgeView {
                edge,
                src: *src,
                dst: *dst,
                kind: kind.clone(),
            })
        }
        _ => None,
    }
}

pub fn active_edges(state: &State) -> Vec<EdgeView> {
    let mut views: Vec<EdgeView> = state
        .edges
        .iter()
        .filter(|row| row.event_id.get() == row.edge.get())
        .filter_map(|row| edge_view(state, row.edge))
        .collect();
    views.sort_by_key(|view| view.edge);
    views
}

pub fn active_claims(state: &State, ts: i64) -> Vec<ClaimRow> {
    let mut rows: Vec<ClaimRow> = state
        .claims
        .iter()
        .filter(|row| {
            row.status == ClaimStatus::Leased
                && !claim_retired(&state.claims, row.claim)
                && ts < row.expires_at
        })
        .cloned()
        .collect();
    rows.sort_by_key(|row| row.claim);
    rows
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

fn blocked_by(
    state: &State,
    edges: &[EdgeView],
    node: NodeId,
    depends_on: &[&str],
    done_kinds: &[&str],
) -> bool {
    edges.iter().any(|edge| {
        edge.src == node
            && (depends_on.is_empty() || depends_on.contains(&edge.kind.as_str()))
            && node_live(state, edge.dst)
            && !done_kinds
                .iter()
                .any(|kind| node_has_kind(state, edge.dst, kind))
    })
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
    let edges = active_edges(state);
    ready(state, ts)
        .into_iter()
        .filter(|view| {
            has_all(view, all_of)
                && has_any(view, any_of)
                && has_none(view, none_of)
                && !blocked_by(state, &edges, view.node, depends_on, done_kinds)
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
    if kind_retired(&state.kinds, &row.kind) {
        Some(EntityType::RetiredVocab)
    } else {
        Some(EntityType::Vocab)
    }
}

fn node_life(state: &State, node: NodeId) -> EntityType {
    if node_retired(&state.nodes, node) {
        EntityType::RetiredNode
    } else {
        EntityType::Node
    }
}

fn node_entity(state: &State, id: EventId) -> Option<EntityType> {
    let node = NodeId::new(id.get());
    if node_known(&state.nodes, node) {
        Some(node_life(state, node))
    } else {
        None
    }
}

fn edge_life(state: &State, edge: EdgeId) -> EntityType {
    if edge_retired(&state.edges, edge) {
        EntityType::RetiredEdge
    } else {
        EntityType::Edge
    }
}

fn edge_entity(state: &State, id: EventId) -> Option<EntityType> {
    let edge = EdgeId::new(id.get());
    if edge_known_id(state, edge) {
        Some(edge_life(state, edge))
    } else {
        None
    }
}

fn edge_known_id(state: &State, edge: EdgeId) -> bool {
    state.edges.iter().any(|row| row.edge == edge)
}

fn claim_life(state: &State, claim: ClaimId) -> EntityType {
    if claim_retired(&state.claims, claim) {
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
    state.claims.iter().any(|row| row.claim == claim)
}

pub fn event_of(state: &State, id: EventId) -> Option<&Event> {
    state.events.iter().find(|event| event.id == id)
}

pub fn claim_of(state: &State, claim: ClaimId) -> Option<&ClaimRow> {
    state.claims.iter().rev().find(|row| row.claim == claim)
}

pub fn node_kind_rows(state: &State, node: NodeId) -> Vec<&NodeKindRow> {
    state
        .node_kinds
        .iter()
        .filter(|row| row.node == node)
        .collect()
}
