use flygraph_spec::{ClaimId, EdgeId, EventId, NodeId};
use std::collections::{HashMap, HashSet};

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
pub(crate) struct NodeSlot {
    pub(crate) id: NodeId,
    pub(crate) key: Option<String>,
    pub(crate) retired: bool,
    pub(crate) kinds: Vec<(String, NodeKindAction)>,
    pub(crate) live_claims: Vec<(ClaimId, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EdgeSlot {
    pub(crate) id: EdgeId,
    pub(crate) src: NodeId,
    pub(crate) dst: NodeId,
    pub(crate) kind: String,
    pub(crate) retired: bool,
    pub(crate) current: EdgeEntry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClaimSlot {
    pub(crate) id: ClaimId,
    pub(crate) lease: ClaimRow,
    pub(crate) retired: bool,
    pub(crate) last: ClaimRow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Empty,
    Node(NodeSlot),
    Edge(EdgeSlot),
    Claim(ClaimSlot),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StateIndex {
    pub(crate) slots: Vec<Slot>,
    pub(crate) kinds: HashMap<String, bool>,
    pub(crate) keys: HashMap<String, NodeId>,
    pub(crate) active_triples: HashSet<(NodeId, NodeId, String)>,
}

#[derive(Clone, Debug)]
pub struct State {
    pub(crate) events: Vec<Event>,
    pub(crate) kinds: Vec<KindRow>,
    pub(crate) nodes: Vec<NodeRow>,
    pub(crate) node_kinds: Vec<NodeKindRow>,
    pub(crate) edges: Vec<EdgeRow>,
    pub(crate) claims: Vec<ClaimRow>,
    pub(crate) index: StateIndex,
}

impl PartialEq for State {
    fn eq(&self, other: &Self) -> bool {
        self.events == other.events
            && self.kinds == other.kinds
            && self.nodes == other.nodes
            && self.node_kinds == other.node_kinds
            && self.edges == other.edges
            && self.claims == other.claims
    }
}

impl Eq for State {}

impl State {
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn kinds(&self) -> &[KindRow] {
        &self.kinds
    }

    pub fn nodes(&self) -> &[NodeRow] {
        &self.nodes
    }

    pub fn node_kinds(&self) -> &[NodeKindRow] {
        &self.node_kinds
    }

    pub fn edges(&self) -> &[EdgeRow] {
        &self.edges
    }

    pub fn claims(&self) -> &[ClaimRow] {
        &self.claims
    }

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
    let mut state = State {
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
        index: StateIndex::default(),
    };
    state.index.slots.push(Slot::Empty);
    state
}

pub fn kind_known(state: &State, kind: &str) -> bool {
    state.index.kinds.contains_key(kind)
}

pub fn kind_retired(state: &State, kind: &str) -> bool {
    matches!(state.index.kinds.get(kind), Some(true))
}

pub fn kind_active(state: &State, kind: &str) -> bool {
    matches!(state.index.kinds.get(kind), Some(false))
}

fn slot_index(id: u64) -> Option<usize> {
    if id == 0 {
        None
    } else {
        usize::try_from(id - 1).ok()
    }
}

pub(crate) fn node_slot(state: &State, node: NodeId) -> Option<&NodeSlot> {
    match slot_index(node.get()).and_then(|idx| state.index.slots.get(idx)) {
        Some(Slot::Node(slot)) if slot.id == node => Some(slot),
        _ => None,
    }
}

fn node_slot_mut(state: &mut State, node: NodeId) -> Option<&mut NodeSlot> {
    match slot_index(node.get()).and_then(|idx| state.index.slots.get_mut(idx)) {
        Some(Slot::Node(slot)) if slot.id == node => Some(slot),
        _ => None,
    }
}

pub(crate) fn edge_slot(state: &State, edge: EdgeId) -> Option<&EdgeSlot> {
    match slot_index(edge.get()).and_then(|idx| state.index.slots.get(idx)) {
        Some(Slot::Edge(slot)) if slot.id == edge => Some(slot),
        _ => None,
    }
}

fn edge_slot_mut(state: &mut State, edge: EdgeId) -> Option<&mut EdgeSlot> {
    match slot_index(edge.get()).and_then(|idx| state.index.slots.get_mut(idx)) {
        Some(Slot::Edge(slot)) if slot.id == edge => Some(slot),
        _ => None,
    }
}

pub(crate) fn claim_slot(state: &State, claim: ClaimId) -> Option<&ClaimSlot> {
    match slot_index(claim.get()).and_then(|idx| state.index.slots.get(idx)) {
        Some(Slot::Claim(slot)) if slot.id == claim => Some(slot),
        _ => None,
    }
}

fn claim_slot_mut(state: &mut State, claim: ClaimId) -> Option<&mut ClaimSlot> {
    match slot_index(claim.get()).and_then(|idx| state.index.slots.get_mut(idx)) {
        Some(Slot::Claim(slot)) if slot.id == claim => Some(slot),
        _ => None,
    }
}

pub fn node_known(state: &State, node: NodeId) -> bool {
    node_slot(state, node).is_some()
}

pub fn node_retired(state: &State, node: NodeId) -> bool {
    match node_slot(state, node) {
        Some(slot) => slot.retired,
        None => false,
    }
}

pub fn key_known(state: &State, key: &str) -> bool {
    state.index.keys.contains_key(key)
}

pub fn key_retired(state: &State, key: &str) -> bool {
    match state.index.keys.get(key) {
        Some(node) => node_retired(state, *node),
        None => false,
    }
}

pub fn latest_node_kind<'a>(
    state: &'a State,
    node: NodeId,
    kind: &str,
) -> Option<&'a NodeKindAction> {
    node_slot(state, node).and_then(|slot| {
        slot.kinds
            .iter()
            .find(|(name, _)| name == kind)
            .map(|(_, action)| action)
    })
}

pub fn node_has_kind(state: &State, node: NodeId, kind: &str) -> bool {
    node_live(state, node)
        && match latest_node_kind(state, node, kind) {
            Some(NodeKindAction::Set { .. }) => true,
            Some(NodeKindAction::Unset) | None => false,
        }
}

pub fn edge_known(state: &State, edge: EdgeId) -> bool {
    edge_slot(state, edge).is_some()
}

pub fn edge_retired(state: &State, edge: EdgeId) -> bool {
    match edge_slot(state, edge) {
        Some(slot) => slot.retired,
        None => false,
    }
}

pub fn edge_endpoints(state: &State, edge: EdgeId) -> Option<(NodeId, NodeId)> {
    edge_slot(state, edge).map(|slot| (slot.src, slot.dst))
}

pub fn stored_endpoint_retired(state: &State, edge: EdgeId) -> bool {
    match edge_endpoints(state, edge) {
        None => false,
        Some((src, dst)) => node_retired(state, src) || node_retired(state, dst),
    }
}

pub fn edge_triple_active(state: &State, src: NodeId, dst: NodeId, kind: &str) -> bool {
    state
        .index
        .active_triples
        .contains(&(src, dst, kind.to_string()))
}

pub fn claim_retired(state: &State, claim: ClaimId) -> bool {
    match claim_slot(state, claim) {
        Some(slot) => slot.retired,
        None => false,
    }
}

pub fn lease_of(state: &State, claim: ClaimId) -> Option<&ClaimRow> {
    claim_slot(state, claim).map(|slot| &slot.lease)
}

pub fn node_held(state: &State, node: NodeId, ts: i64) -> bool {
    match node_slot(state, node) {
        Some(slot) => slot
            .live_claims
            .iter()
            .any(|(_, expires_at)| *expires_at > ts),
        None => false,
    }
}

pub fn node_live(state: &State, node: NodeId) -> bool {
    node_known(state, node) && !node_retired(state, node)
}

fn ensure_slot(state: &mut State, id: u64) -> Option<usize> {
    let idx = slot_index(id)?;
    if idx < state.index.slots.len() {
        return Some(idx);
    }
    if idx == state.index.slots.len() {
        state.index.slots.push(Slot::Empty);
        return Some(idx);
    }
    None
}

pub(crate) fn index_event(state: &mut State) {
    if let Some(event) = state.events.last()
        && event.id.get() == state.events.len() as u64
    {
        let _ = ensure_slot(state, event.id.get());
    }
}

pub(crate) fn index_kind(state: &mut State, kind: &str, retired: bool) {
    state.index.kinds.insert(kind.to_string(), retired);
}

fn put_slot(state: &mut State, id: u64, slot: Slot) {
    if let Some(idx) = ensure_slot(state, id)
        && let Some(place) = state.index.slots.get_mut(idx)
    {
        *place = slot;
    }
}

pub(crate) fn index_create_node(
    state: &mut State,
    node: NodeId,
    key: &Option<String>,
    kind: &str,
    value: &Option<String>,
) {
    put_slot(
        state,
        node.get(),
        Slot::Node(NodeSlot {
            id: node,
            key: key.clone(),
            retired: false,
            kinds: vec![(
                kind.to_string(),
                NodeKindAction::Set {
                    value: value.clone(),
                },
            )],
            live_claims: Vec::new(),
        }),
    );
    if let Some(name) = key {
        state.index.keys.insert(name.clone(), node);
    }
}

pub(crate) fn index_set_node_kind(
    state: &mut State,
    node: NodeId,
    kind: &str,
    action: NodeKindAction,
) {
    if let Some(slot) = node_slot_mut(state, node) {
        if let Some((_, current)) = slot.kinds.iter_mut().find(|(name, _)| name == kind) {
            *current = action;
        } else {
            slot.kinds.push((kind.to_string(), action));
        }
    }
}

pub(crate) fn index_retire_node(state: &mut State, node: NodeId) {
    if let Some(slot) = node_slot_mut(state, node) {
        slot.retired = true;
    }
}

pub(crate) fn index_create_edge(
    state: &mut State,
    edge: EdgeId,
    src: NodeId,
    dst: NodeId,
    kind: &str,
) {
    put_slot(
        state,
        edge.get(),
        Slot::Edge(EdgeSlot {
            id: edge,
            src,
            dst,
            kind: kind.to_string(),
            retired: false,
            current: EdgeEntry::Linked {
                kind: kind.to_string(),
            },
        }),
    );
    state
        .index
        .active_triples
        .insert((src, dst, kind.to_string()));
}

pub(crate) fn index_label_edge(state: &mut State, edge: EdgeId, kind: &str) {
    let Some(slot) = edge_slot(state, edge) else {
        return;
    };
    let src = slot.src;
    let dst = slot.dst;
    let old = slot.kind.clone();
    state.index.active_triples.remove(&(src, dst, old));
    if let Some(slot) = edge_slot_mut(state, edge) {
        slot.kind = kind.to_string();
        slot.retired = false;
        slot.current = EdgeEntry::Linked {
            kind: kind.to_string(),
        };
    }
    state
        .index
        .active_triples
        .insert((src, dst, kind.to_string()));
}

pub(crate) fn index_retire_edge(state: &mut State, edge: EdgeId) {
    let Some(slot) = edge_slot(state, edge) else {
        return;
    };
    let src = slot.src;
    let dst = slot.dst;
    let old = slot.kind.clone();
    state.index.active_triples.remove(&(src, dst, old));
    if let Some(slot) = edge_slot_mut(state, edge) {
        slot.retired = true;
        slot.current = EdgeEntry::Retired;
    }
}

fn push_live_claim(state: &mut State, node: NodeId, claim: ClaimId, expires_at: i64) {
    if let Some(slot) = node_slot_mut(state, node) {
        slot.live_claims.push((claim, expires_at));
    }
}

fn drop_live_claim(state: &mut State, node: NodeId, claim: ClaimId) {
    if let Some(slot) = node_slot_mut(state, node) {
        slot.live_claims.retain(|(id, _)| *id != claim);
    }
}

pub(crate) fn index_acquire_claim(state: &mut State, row: ClaimRow) {
    let node = row.node;
    let claim = row.claim;
    let expires_at = row.expires_at;
    put_slot(
        state,
        claim.get(),
        Slot::Claim(ClaimSlot {
            id: claim,
            lease: row.clone(),
            retired: false,
            last: row,
        }),
    );
    push_live_claim(state, node, claim, expires_at);
}

pub(crate) fn index_retire_claim(state: &mut State, row: ClaimRow) {
    let node = row.node;
    let claim = row.claim;
    if let Some(slot) = claim_slot_mut(state, claim) {
        slot.retired = true;
        slot.last = row;
    }
    drop_live_claim(state, node, claim);
}

pub(crate) fn rebuild_index(state: &mut State) {
    state.index = StateIndex::default();
    rebuild_events(state);
    rebuild_kinds(state);
    rebuild_nodes(state);
    rebuild_node_kinds(state);
    rebuild_edges(state);
    rebuild_claims(state);
}

fn rebuild_events(state: &mut State) {
    for event in &state.events {
        if event.id.get() == state.index.slots.len() as u64 + 1 {
            state.index.slots.push(Slot::Empty);
        }
    }
}

fn rebuild_kinds(state: &mut State) {
    for row in &state.kinds {
        let retired = row.action == KindAction::Retire;
        state.index.kinds.insert(row.kind.clone(), retired);
    }
}

fn rebuild_nodes(state: &mut State) {
    let rows = state.nodes.clone();
    for row in rows {
        match row.action {
            NodeAction::Create { key } => {
                put_slot(
                    state,
                    row.node.get(),
                    Slot::Node(NodeSlot {
                        id: row.node,
                        key: key.clone(),
                        retired: false,
                        kinds: Vec::new(),
                        live_claims: Vec::new(),
                    }),
                );
                if let Some(name) = key {
                    state.index.keys.insert(name, row.node);
                }
            }
            NodeAction::Retire => index_retire_node(state, row.node),
        }
    }
}

fn rebuild_node_kinds(state: &mut State) {
    let rows = state.node_kinds.clone();
    for row in rows {
        index_set_node_kind(state, row.node, &row.kind, row.action);
    }
}

fn rebuild_edges(state: &mut State) {
    let rows = state.edges.clone();
    for row in rows {
        match row.entry {
            EdgeEntry::Linked { kind } => {
                rebuild_linked_edge(state, row.edge, row.src, row.dst, &kind)
            }
            EdgeEntry::Retired => index_retire_edge(state, row.edge),
        }
    }
}

fn rebuild_linked_edge(state: &mut State, edge: EdgeId, src: NodeId, dst: NodeId, kind: &str) {
    if edge_known(state, edge) {
        index_label_edge(state, edge, kind);
    } else {
        index_create_edge(state, edge, src, dst, kind);
    }
}

fn rebuild_claims(state: &mut State) {
    let rows = state.claims.clone();
    for row in rows {
        match row.status {
            ClaimStatus::Leased => index_acquire_claim(state, row),
            ClaimStatus::Retired => index_retire_claim(state, row),
        }
    }
}

pub(crate) fn event_by_id(state: &State, id: EventId) -> Option<&Event> {
    if let Some(idx) = slot_index(id.get())
        && let Some(event) = state.events.get(idx)
        && event.id == id
    {
        return Some(event);
    }
    state.events.iter().find(|event| event.id == id)
}
