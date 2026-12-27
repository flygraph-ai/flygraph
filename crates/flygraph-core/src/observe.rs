use crate::state::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, Event, KindAction, NodeEntry, NodeRow, State,
    claim_retired, edge_retired, kind_known, kind_retired, node_held, node_known, node_live,
    node_retired,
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
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeView {
    pub node: NodeId,
    pub kind: String,
    pub value: Option<String>,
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
        graph: crate::state::GraphRows {
            nodes: state
                .graph
                .nodes
                .iter()
                .filter(|row| row.event_id.get() <= at_id)
                .cloned()
                .collect(),
            edges: state
                .graph
                .edges
                .iter()
                .filter(|row| row.event_id.get() <= at_id)
                .cloned()
                .collect(),
            claims: state
                .graph
                .claims
                .iter()
                .filter(|row| row.event_id.get() <= at_id)
                .cloned()
                .collect(),
        },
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

fn latest_node(nodes: &[NodeRow], node: NodeId) -> Option<&NodeRow> {
    nodes.iter().rev().find(|row| row.node == node)
}

pub fn node_view(state: &State, node: NodeId) -> Option<NodeView> {
    match latest_node(&state.graph.nodes, node) {
        Some(NodeRow {
            entry: NodeEntry::Labeled { kind, value },
            ..
        }) => Some(NodeView {
            node,
            kind: kind.clone(),
            value: value.clone(),
        }),
        _ => None,
    }
}

pub fn active_nodes(state: &State) -> Vec<NodeView> {
    let mut views: Vec<NodeView> = state
        .graph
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
    match latest_edge(&state.graph.edges, edge) {
        Some(EdgeRow {
            src,
            dst,
            entry: EdgeEntry::Linked { kind },
            ..
        }) if node_live(state, *src) && node_live(state, *dst) => Some(EdgeView {
            edge,
            src: *src,
            dst: *dst,
            kind: kind.clone(),
        }),
        _ => None,
    }
}

pub fn active_edges(state: &State) -> Vec<EdgeView> {
    let mut views: Vec<EdgeView> = state
        .graph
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
        .graph
        .claims
        .iter()
        .filter(|row| {
            row.status == ClaimStatus::Leased
                && !claim_retired(&state.graph.claims, row.claim)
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

pub fn ready_filtered(
    state: &State,
    ts: i64,
    depends_on: &[&str],
    include_kinds: &[&str],
    exclude_kinds: &[&str],
) -> Vec<NodeView> {
    let edges = active_edges(state);
    filter_nodes(ready(state, ts), include_kinds, exclude_kinds)
        .into_iter()
        .filter(|view| !blocked(&edges, state, view.node, depends_on))
        .collect()
}

pub fn list_nodes(state: &State, include_kinds: &[&str], exclude_kinds: &[&str]) -> Vec<NodeView> {
    filter_nodes(active_nodes(state), include_kinds, exclude_kinds)
}

pub fn unclaimed_filtered(
    state: &State,
    ts: i64,
    include_kinds: &[&str],
    exclude_kinds: &[&str],
) -> Vec<NodeView> {
    filter_nodes(ready(state, ts), include_kinds, exclude_kinds)
}

pub fn list_edges(state: &State, include_kinds: &[&str]) -> Vec<EdgeView> {
    filter_edges(active_edges(state), include_kinds)
}

pub fn filter_nodes(
    nodes: Vec<NodeView>,
    include_kinds: &[&str],
    exclude_kinds: &[&str],
) -> Vec<NodeView> {
    nodes
        .into_iter()
        .filter(|view| kind_allowed(&view.kind, include_kinds, exclude_kinds))
        .collect()
}

fn filter_edges(edges: Vec<EdgeView>, include_kinds: &[&str]) -> Vec<EdgeView> {
    if include_kinds.is_empty() {
        return edges;
    }
    edges
        .into_iter()
        .filter(|view| kind_listed(&view.kind, include_kinds))
        .collect()
}

fn kind_listed(kind: &str, names: &[&str]) -> bool {
    names.contains(&kind)
}

fn kind_allowed(kind: &str, include_kinds: &[&str], exclude_kinds: &[&str]) -> bool {
    let included = include_kinds.is_empty() || kind_listed(kind, include_kinds);
    included && !kind_listed(kind, exclude_kinds)
}

fn blocked(edges: &[EdgeView], state: &State, node: NodeId, depends_on: &[&str]) -> bool {
    if depends_on.is_empty() {
        return false;
    }
    edges.iter().any(|edge| {
        edge.src == node && kind_listed(&edge.kind, depends_on) && node_live(state, edge.dst)
    })
}

pub fn entity_type(state: &State, id: EventId) -> Option<EntityType> {
    event_of(state, id)?;
    if id.get() == 1 {
        return Some(EntityType::Genesis);
    }
    if let Some(found) = kind_entity(state, id) {
        return Some(found);
    }
    if let Some(found) = node_entity(state, id) {
        return Some(found);
    }
    if let Some(found) = edge_entity(state, id) {
        return Some(found);
    }
    if let Some(found) = claim_entity(state, id) {
        return Some(found);
    }
    Some(EntityType::Event)
}

fn kind_entity(state: &State, id: EventId) -> Option<EntityType> {
    let row = state.kinds.iter().find(|row| row.event_id == id)?;
    if row.action != KindAction::Add {
        return None;
    }
    if kind_retired(&state.kinds, &row.kind) {
        Some(EntityType::RetiredVocab)
    } else {
        Some(EntityType::Vocab)
    }
}

fn node_life(state: &State, node: NodeId) -> EntityType {
    if node_retired(&state.graph.nodes, node) {
        EntityType::RetiredNode
    } else {
        EntityType::Node
    }
}

fn node_entity(state: &State, id: EventId) -> Option<EntityType> {
    let node = NodeId::new(id.get());
    if node_known(&state.graph.nodes, node) {
        Some(node_life(state, node))
    } else {
        None
    }
}

fn edge_known_id(state: &State, edge: EdgeId) -> bool {
    state.graph.edges.iter().any(|row| row.edge == edge)
}

fn edge_life(state: &State, edge: EdgeId) -> EntityType {
    if edge_retired(&state.graph.edges, edge) {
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

fn claim_known_id(state: &State, claim: ClaimId) -> bool {
    state.graph.claims.iter().any(|row| row.claim == claim)
}

fn claim_life(state: &State, claim: ClaimId) -> EntityType {
    if claim_retired(&state.graph.claims, claim) {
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

pub fn event_of(state: &State, id: EventId) -> Option<&Event> {
    state.events.iter().find(|event| event.id == id)
}

pub fn claim_of(state: &State, claim: ClaimId) -> Option<&ClaimRow> {
    state
        .graph
        .claims
        .iter()
        .rev()
        .find(|row| row.claim == claim)
}
