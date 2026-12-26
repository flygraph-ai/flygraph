use crate::state::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, Event, KindAction, NodeEntry, NodeRow, State,
    claim_retired, kind_retired, node_held, node_live,
};
use flygraph_spec::{ClaimId, EdgeId, EventId, NodeId};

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
