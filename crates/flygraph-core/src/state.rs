use flygraph_spec::{ClaimId, EdgeId, EventId, NodeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: EventId,
    pub time: i64,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindAction {
    Add,
    Retire,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindRow {
    pub event_id: EventId,
    pub kind: String,
    pub action: KindAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeAction {
    Create { key: Option<String> },
    Retire,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKindAction {
    Set { value: Option<String> },
    Unset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EdgeEntry {
    Linked { kind: String },
    Retired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimStatus {
    Leased,
    Retired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeRow {
    pub event_id: EventId,
    pub node: NodeId,
    pub action: NodeAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeKindRow {
    pub event_id: EventId,
    pub node: NodeId,
    pub kind: String,
    pub action: NodeKindAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeRow {
    pub event_id: EventId,
    pub edge: EdgeId,
    pub src: NodeId,
    pub dst: NodeId,
    pub entry: EdgeEntry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimRow {
    pub event_id: EventId,
    pub claim: ClaimId,
    pub node: NodeId,
    pub holder: String,
    pub status: ClaimStatus,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub events: Vec<Event>,
    pub kinds: Vec<KindRow>,
    pub nodes: Vec<NodeRow>,
    pub node_kinds: Vec<NodeKindRow>,
    pub edges: Vec<EdgeRow>,
    pub claims: Vec<ClaimRow>,
}

impl State {
    pub fn last_id(&self) -> u64 {
        match self.events.last() {
            Some(event) => event.id.get(),
            None => 0,
        }
    }

    pub fn last_time(&self) -> i64 {
        match self.events.last() {
            Some(event) => event.time,
            None => 0,
        }
    }

    pub fn entity_type(&self, id: EventId) -> crate::observe::EntityType {
        crate::observe::entity_type(self, id)
    }
}

pub fn genesis(t0: i64) -> State {
    genesis_payload(t0, vec![0x10])
}

pub fn genesis_payload(t0: i64, payload: Vec<u8>) -> State {
    State {
        events: vec![Event {
            id: EventId::new(1),
            time: t0,
            payload,
        }],
        kinds: Vec::new(),
        nodes: Vec::new(),
        node_kinds: Vec::new(),
        edges: Vec::new(),
        claims: Vec::new(),
    }
}

pub fn kind_known(kinds: &[KindRow], kind: &str) -> bool {
    kinds.iter().any(|row| row.kind == kind)
}

pub fn kind_retired(kinds: &[KindRow], kind: &str) -> bool {
    kinds
        .iter()
        .any(|row| row.kind == kind && row.action == KindAction::Retire)
}

pub fn kind_active(kinds: &[KindRow], kind: &str) -> bool {
    kind_known(kinds, kind) && !kind_retired(kinds, kind)
}

pub fn node_known(nodes: &[NodeRow], node: NodeId) -> bool {
    nodes.iter().any(|row| row.node == node)
}

pub fn node_retired(nodes: &[NodeRow], node: NodeId) -> bool {
    nodes
        .iter()
        .any(|row| row.node == node && matches!(row.action, NodeAction::Retire))
}

pub fn key_known(nodes: &[NodeRow], key: &str) -> bool {
    nodes.iter().any(|row| match &row.action {
        NodeAction::Create { key: Some(found) } => found == key,
        _ => false,
    })
}

pub fn key_retired(nodes: &[NodeRow], key: &str) -> bool {
    nodes.iter().any(|row| match &row.action {
        NodeAction::Create { key: Some(found) } if found == key => node_retired(nodes, row.node),
        _ => false,
    })
}

pub fn latest_node_kind<'a>(
    rows: &'a [NodeKindRow],
    node: NodeId,
    kind: &str,
) -> Option<&'a NodeKindRow> {
    rows.iter()
        .rev()
        .find(|row| row.node == node && row.kind == kind)
}

pub fn node_has_kind(state: &State, node: NodeId, kind: &str) -> bool {
    node_live(state, node)
        && match latest_node_kind(&state.node_kinds, node, kind) {
            Some(row) => matches!(row.action, NodeKindAction::Set { .. }),
            None => false,
        }
}

pub fn edge_known(edges: &[EdgeRow], edge: EdgeId) -> bool {
    edges.iter().any(|row| row.edge == edge)
}

pub fn edge_retired(edges: &[EdgeRow], edge: EdgeId) -> bool {
    edges
        .iter()
        .any(|row| row.edge == edge && matches!(row.entry, EdgeEntry::Retired))
}

pub fn edge_endpoints(edges: &[EdgeRow], edge: EdgeId) -> Option<(NodeId, NodeId)> {
    edges
        .iter()
        .rev()
        .find(|row| row.edge == edge)
        .map(|row| (row.src, row.dst))
}

pub fn stored_endpoint_retired(state: &State, edge: EdgeId) -> bool {
    match edge_endpoints(&state.edges, edge) {
        None => false,
        Some((src, dst)) => node_retired(&state.nodes, src) || node_retired(&state.nodes, dst),
    }
}

pub fn current_edge_kind(state: &State, edge: EdgeId) -> Option<&str> {
    match state.edges.iter().rev().find(|row| row.edge == edge) {
        Some(row) => match &row.entry {
            EdgeEntry::Linked { kind } if !edge_retired(&state.edges, edge) => Some(kind.as_str()),
            _ => None,
        },
        None => None,
    }
}

pub fn edge_triple_active(state: &State, src: NodeId, dst: NodeId, kind: &str) -> bool {
    state.edges.iter().any(|row| {
        row.event_id.get() == row.edge.get()
            && row.src == src
            && row.dst == dst
            && current_edge_kind(state, row.edge) == Some(kind)
    })
}

pub fn claim_retired(claims: &[ClaimRow], claim: ClaimId) -> bool {
    claims
        .iter()
        .any(|row| row.claim == claim && row.status == ClaimStatus::Retired)
}

pub fn lease_of(claims: &[ClaimRow], claim: ClaimId) -> Option<&ClaimRow> {
    claims
        .iter()
        .rev()
        .find(|row| row.claim == claim && row.status == ClaimStatus::Leased)
}

pub fn node_held(state: &State, node: NodeId, ts: i64) -> bool {
    state.claims.iter().any(|row| {
        row.node == node
            && row.status == ClaimStatus::Leased
            && ts < row.expires_at
            && !claim_retired(&state.claims, row.claim)
    })
}

pub fn node_live(state: &State, node: NodeId) -> bool {
    node_known(&state.nodes, node) && !node_retired(&state.nodes, node)
}
