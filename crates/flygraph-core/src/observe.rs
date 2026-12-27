use crate::state::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, Event, KindAction, NodeEntry, NodeRow, State,
    claim_retired, edge_retired, kind_retired, node_held, node_known, node_live, node_retired,
};
use flygraph_spec::{ClaimId, EdgeId, EventId, NodeId};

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
    ready(state, ts)
        .into_iter()
        .filter(|view| kind_allowed(&view.kind, include_kinds, exclude_kinds))
        .filter(|view| !blocked(state, view.node, depends_on))
        .collect()
}

fn kind_listed(kind: &str, names: &[&str]) -> bool {
    names.contains(&kind)
}

fn kind_allowed(kind: &str, include_kinds: &[&str], exclude_kinds: &[&str]) -> bool {
    let included = include_kinds.is_empty() || kind_listed(kind, include_kinds);
    included && !kind_listed(kind, exclude_kinds)
}

fn blocked(state: &State, node: NodeId, depends_on: &[&str]) -> bool {
    if depends_on.is_empty() {
        return false;
    }
    active_edges(state).iter().any(|edge| {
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
    claim_entity(state, id)
}

fn kind_entity(state: &State, id: EventId) -> Option<EntityType> {
    let row = state.kinds.iter().find(|row| row.event_id == id)?;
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
        return Some(node_life(state, node));
    }
    let row = state.graph.nodes.iter().find(|row| row.event_id == id)?;
    Some(node_life(state, row.node))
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
        return Some(edge_life(state, edge));
    }
    let row = state.graph.edges.iter().find(|row| row.event_id == id)?;
    Some(edge_life(state, row.edge))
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
        return Some(claim_life(state, claim));
    }
    let row = state.graph.claims.iter().find(|row| row.event_id == id)?;
    Some(claim_life(state, row.claim))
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
