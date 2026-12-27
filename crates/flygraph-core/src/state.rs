use flygraph_spec::{ClaimId, EdgeId, EventId, NodeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: EventId,
    pub time: i64,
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
pub enum NodeEntry {
    Labeled { kind: String, value: Option<String> },
    Retired,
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
    pub entry: NodeEntry,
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
pub struct GraphRows {
    pub nodes: Vec<NodeRow>,
    pub edges: Vec<EdgeRow>,
    pub claims: Vec<ClaimRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub events: Vec<Event>,
    pub kinds: Vec<KindRow>,
    pub graph: GraphRows,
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

    pub fn entity_type(&self, id: EventId) -> Option<crate::observe::EntityType> {
        crate::observe::entity_type(self, id)
    }
}

pub fn genesis(t0: i64) -> State {
    State {
        events: vec![Event {
            id: EventId::new(1),
            time: t0,
        }],
        kinds: Vec::new(),
        graph: GraphRows {
            nodes: Vec::new(),
            edges: Vec::new(),
            claims: Vec::new(),
        },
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

pub fn node_known(nodes: &[NodeRow], node: NodeId) -> bool {
    nodes.iter().any(|row| row.node == node)
}

pub fn node_retired(nodes: &[NodeRow], node: NodeId) -> bool {
    nodes
        .iter()
        .any(|row| row.node == node && matches!(row.entry, NodeEntry::Retired))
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
        .find(|row| row.edge == edge)
        .map(|row| (row.src, row.dst))
}

pub fn stored_endpoint_retired(state: &State, edge: EdgeId) -> bool {
    match edge_endpoints(&state.graph.edges, edge) {
        None => false,
        Some((src, dst)) => {
            node_retired(&state.graph.nodes, src) || node_retired(&state.graph.nodes, dst)
        }
    }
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
    state.graph.claims.iter().any(|row| {
        row.node == node
            && row.status == ClaimStatus::Leased
            && ts < row.expires_at
            && !claim_retired(&state.graph.claims, row.claim)
    })
}

pub fn node_live(state: &State, node: NodeId) -> bool {
    node_known(&state.graph.nodes, node) && !node_retired(&state.graph.nodes, node)
}
