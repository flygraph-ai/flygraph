use crate::state::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, KindAction, KindRow, NodeEntry, NodeRow, State,
    claim_retired, edge_known, edge_retired, kind_known, kind_retired, lease_of, node_held,
    node_known, node_retired, stored_endpoint_retired,
};
use flygraph_spec::{
    ClaimId, EdgeId, EventId, MAX_EVENT_ID, MAX_PAYLOAD, NodeId, Op, Reject, op_size,
};

pub fn check(state: &State, ts: i64, op: &Op) -> Option<Reject> {
    let mut rules = Vec::new();
    rules.push((Reject::TooLarge, op_size(op) > MAX_PAYLOAD));
    rules.push((Reject::IdsExhausted, state.last_id() >= MAX_EVENT_ID));
    rules.push((Reject::ClockRewind, ts < state.last_time()));
    push_kind_rules(&mut rules, state, op);
    push_graph_rules(&mut rules, state, ts, op);
    first_broken(&rules)
}

fn first_broken(rules: &[(Reject, bool)]) -> Option<Reject> {
    rules
        .iter()
        .find(|(_, broken)| *broken)
        .map(|(reject, _)| *reject)
}

fn push_kind_rules(rules: &mut Vec<(Reject, bool)>, state: &State, op: &Op) {
    match op {
        Op::AddKind { kind } => {
            rules.push((Reject::KindWasRetired, kind_retired(&state.kinds, kind)));
            rules.push((Reject::KindExists, kind_known(&state.kinds, kind)));
        }
        Op::RetireKind { kind } => {
            rules.push((Reject::KindUnknown, !kind_known(&state.kinds, kind)));
            rules.push((Reject::KindAlreadyRetired, kind_retired(&state.kinds, kind)));
        }
        Op::CreateNode { kind, .. }
        | Op::LabelNode { kind, .. }
        | Op::CreateEdge { kind, .. }
        | Op::LabelEdge { kind, .. } => {
            let inactive = !kind_known(&state.kinds, kind) || kind_retired(&state.kinds, kind);
            rules.push((Reject::KindInactive, inactive));
        }
        _ => {}
    }
}

fn push_graph_rules(rules: &mut Vec<(Reject, bool)>, state: &State, ts: i64, op: &Op) {
    match op {
        Op::LabelNode { node, .. } | Op::RetireNode { node } => {
            push_node_rules(rules, state, *node);
        }
        Op::CreateEdge { src, dst, .. } => push_endpoint_rules(rules, state, *src, *dst),
        Op::LabelEdge { edge, .. } => push_label_edge_rules(rules, state, *edge),
        Op::RetireEdge { edge } => push_retire_edge_rules(rules, state, *edge),
        Op::AcquireClaim {
            node, expires_at, ..
        } => push_acquire_rules(rules, state, ts, *node, *expires_at),
        Op::RetireClaim { claim } => push_retire_claim_rules(rules, state, *claim),
        Op::TransferClaim {
            old, expires_at, ..
        } => push_transfer_rules(rules, state, ts, *old, *expires_at),
        _ => {}
    }
}

fn push_node_rules(rules: &mut Vec<(Reject, bool)>, state: &State, node: NodeId) {
    rules.push((Reject::NodeUnknown, !node_known(&state.graph.nodes, node)));
    rules.push((Reject::NodeRetired, node_retired(&state.graph.nodes, node)));
}

fn push_endpoint_rules(rules: &mut Vec<(Reject, bool)>, state: &State, src: NodeId, dst: NodeId) {
    let unknown = !node_known(&state.graph.nodes, src) || !node_known(&state.graph.nodes, dst);
    let retired = node_retired(&state.graph.nodes, src) || node_retired(&state.graph.nodes, dst);
    rules.push((Reject::EndpointUnknown, unknown));
    rules.push((Reject::EndpointRetired, retired));
}

fn push_label_edge_rules(rules: &mut Vec<(Reject, bool)>, state: &State, edge: EdgeId) {
    rules.push((Reject::EdgeUnknown, !edge_known(&state.graph.edges, edge)));
    rules.push((Reject::EdgeRetired, edge_retired(&state.graph.edges, edge)));
    rules.push((
        Reject::EndpointRetired,
        stored_endpoint_retired(state, edge),
    ));
}

fn push_retire_edge_rules(rules: &mut Vec<(Reject, bool)>, state: &State, edge: EdgeId) {
    rules.push((Reject::EdgeUnknown, !edge_known(&state.graph.edges, edge)));
    rules.push((Reject::EdgeRetired, edge_retired(&state.graph.edges, edge)));
}

fn push_acquire_rules(
    rules: &mut Vec<(Reject, bool)>,
    state: &State,
    ts: i64,
    node: NodeId,
    expires_at: i64,
) {
    rules.push((
        Reject::ClaimNodeUnknown,
        !node_known(&state.graph.nodes, node),
    ));
    rules.push((
        Reject::ClaimNodeRetired,
        node_retired(&state.graph.nodes, node),
    ));
    rules.push((Reject::ExpiryNotFuture, expires_at <= ts));
    rules.push((Reject::NodeHeld, node_held(state, node, ts)));
}

fn push_retire_claim_rules(rules: &mut Vec<(Reject, bool)>, state: &State, claim: ClaimId) {
    match lease_of(&state.graph.claims, claim) {
        None => rules.push((Reject::ClaimUnknown, true)),
        Some(_) => rules.push((
            Reject::ClaimAlreadyRetired,
            claim_retired(&state.graph.claims, claim),
        )),
    }
}

fn push_transfer_rules(
    rules: &mut Vec<(Reject, bool)>,
    state: &State,
    ts: i64,
    old: ClaimId,
    expires_at: i64,
) {
    match lease_of(&state.graph.claims, old) {
        None => rules.push((Reject::ClaimUnknown, true)),
        Some(row) => {
            rules.push((
                Reject::ClaimAlreadyRetired,
                claim_retired(&state.graph.claims, old),
            ));
            rules.push((
                Reject::TransferNodeRetired,
                node_retired(&state.graph.nodes, row.node),
            ));
            rules.push((Reject::ClaimExpired, row.expires_at <= ts));
            rules.push((Reject::ExpiryNotFuture, expires_at <= ts));
        }
    }
}

pub fn apply(state: &State, ts: i64, op: &Op) -> State {
    let mut next = state.clone();
    apply_in_place(&mut next, ts, op);
    next
}

pub(crate) fn apply_in_place(state: &mut State, ts: i64, op: &Op) {
    let id = EventId::new(state.last_id() + 1);
    state.events.push(crate::state::Event { id, time: ts });
    apply_kinds(state, id, op);
    apply_graph(state, id, op);
}

fn apply_kinds(state: &mut State, id: EventId, op: &Op) {
    match op {
        Op::AddKind { kind } => state.kinds.push(KindRow {
            event_id: id,
            kind: kind.clone(),
            action: KindAction::Add,
        }),
        Op::RetireKind { kind } => state.kinds.push(KindRow {
            event_id: id,
            kind: kind.clone(),
            action: KindAction::Retire,
        }),
        _ => {}
    }
}

fn apply_graph(state: &mut State, id: EventId, op: &Op) {
    match op {
        Op::CreateNode { kind, value } => apply_create_node(state, id, kind, value),
        Op::LabelNode { node, kind, value } => apply_label_node(state, id, *node, kind, value),
        Op::RetireNode { node } => apply_retire_node(state, id, *node),
        Op::CreateEdge { src, dst, kind } => apply_create_edge(state, id, *src, *dst, kind),
        Op::LabelEdge { edge, kind } => apply_label_edge(state, id, *edge, kind),
        Op::RetireEdge { edge } => apply_retire_edge(state, id, *edge),
        Op::AcquireClaim {
            node,
            holder,
            expires_at,
        } => apply_acquire_claim(state, id, *node, holder, *expires_at),
        Op::RetireClaim { claim } => apply_retire_claim(state, id, *claim),
        Op::TransferClaim {
            old,
            holder,
            expires_at,
        } => apply_transfer_claim(state, id, *old, holder, *expires_at),
        _ => {}
    }
}

fn apply_create_node(state: &mut State, id: EventId, kind: &str, value: &Option<String>) {
    state.graph.nodes.push(NodeRow {
        event_id: id,
        node: NodeId::new(id.get()),
        entry: NodeEntry::Labeled {
            kind: kind.to_string(),
            value: value.clone(),
        },
    });
}

fn apply_label_node(
    state: &mut State,
    id: EventId,
    node: NodeId,
    kind: &str,
    value: &Option<String>,
) {
    state.graph.nodes.push(NodeRow {
        event_id: id,
        node,
        entry: NodeEntry::Labeled {
            kind: kind.to_string(),
            value: value.clone(),
        },
    });
}

fn apply_retire_node(state: &mut State, id: EventId, node: NodeId) {
    state.graph.nodes.push(NodeRow {
        event_id: id,
        node,
        entry: NodeEntry::Retired,
    });
}

fn apply_create_edge(state: &mut State, id: EventId, src: NodeId, dst: NodeId, kind: &str) {
    state.graph.edges.push(EdgeRow {
        event_id: id,
        edge: EdgeId::new(id.get()),
        src,
        dst,
        entry: EdgeEntry::Linked {
            kind: kind.to_string(),
        },
    });
}

fn apply_label_edge(state: &mut State, id: EventId, edge: EdgeId, kind: &str) {
    if let Some((src, dst)) = crate::state::edge_endpoints(&state.graph.edges, edge) {
        state.graph.edges.push(EdgeRow {
            event_id: id,
            edge,
            src,
            dst,
            entry: EdgeEntry::Linked {
                kind: kind.to_string(),
            },
        });
    }
}

fn apply_retire_edge(state: &mut State, id: EventId, edge: EdgeId) {
    if let Some((src, dst)) = crate::state::edge_endpoints(&state.graph.edges, edge) {
        state.graph.edges.push(EdgeRow {
            event_id: id,
            edge,
            src,
            dst,
            entry: EdgeEntry::Retired,
        });
    }
}

fn apply_acquire_claim(
    state: &mut State,
    id: EventId,
    node: NodeId,
    holder: &str,
    expires_at: i64,
) {
    state.graph.claims.push(ClaimRow {
        event_id: id,
        claim: ClaimId::new(id.get()),
        node,
        holder: holder.to_string(),
        status: ClaimStatus::Leased,
        expires_at,
    });
}

fn apply_retire_claim(state: &mut State, id: EventId, claim: ClaimId) {
    if let Some(old) = lease_of(&state.graph.claims, claim).cloned() {
        state.graph.claims.push(retired_row(id, &old));
    }
}

fn apply_transfer_claim(
    state: &mut State,
    id: EventId,
    old: ClaimId,
    holder: &str,
    expires_at: i64,
) {
    if let Some(prev) = lease_of(&state.graph.claims, old).cloned() {
        state.graph.claims.push(retired_row(id, &prev));
        state.graph.claims.push(ClaimRow {
            event_id: id,
            claim: ClaimId::new(id.get()),
            node: prev.node,
            holder: holder.to_string(),
            status: ClaimStatus::Leased,
            expires_at,
        });
    }
}

fn retired_row(id: EventId, old: &ClaimRow) -> ClaimRow {
    ClaimRow {
        event_id: id,
        claim: old.claim,
        node: old.node,
        holder: old.holder.clone(),
        status: ClaimStatus::Retired,
        expires_at: old.expires_at,
    }
}

pub fn step(state: &State, ts: i64, op: &Op) -> Result<State, Reject> {
    match check(state, ts, op) {
        Some(reject) => Err(reject),
        None => Ok(apply(state, ts, op)),
    }
}
