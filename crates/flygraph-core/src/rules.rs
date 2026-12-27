use crate::state::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, KindAction, KindRow, NodeAction, NodeKindAction,
    NodeKindRow, NodeRow, State, claim_retired, edge_known, edge_retired, edge_triple_active,
    index_acquire_claim, index_create_edge, index_create_node, index_event, index_kind,
    index_label_edge, index_retire_claim, index_retire_edge, index_retire_node,
    index_set_node_kind, key_known, key_retired, kind_active, kind_known, kind_retired, lease_of,
    node_has_kind, node_held, node_known, node_retired, stored_endpoint_retired,
};
use flygraph_spec::{
    ClaimId, EdgeId, EventId, MAX_EVENT_ID, MAX_PAYLOAD, NodeId, Op, Reject, op_size,
};

pub fn check(state: &State, ts: i64, op: &Op) -> Option<Reject> {
    let mut rules = Vec::new();
    rules.push((Reject::TooLarge, op_size(op) > MAX_PAYLOAD));
    rules.push((Reject::IdsExhausted, state.last_id() >= MAX_EVENT_ID));
    rules.push((Reject::ClockRewind, ts < state.last_time()));
    push_key_rules(&mut rules, state, op);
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

fn empty_key(key: &Option<String>) -> bool {
    match key {
        Some(text) => text.is_empty(),
        None => false,
    }
}

fn push_key_rules(rules: &mut Vec<(Reject, bool)>, state: &State, op: &Op) {
    if let Op::CreateNode { key, .. } = op {
        rules.push((Reject::EmptyKey, empty_key(key)));
        let retired = match key {
            Some(name) => key_retired(state, name),
            None => false,
        };
        let exists = match key {
            Some(name) => key_known(state, name),
            None => false,
        };
        rules.push((Reject::KeyWasRetired, retired));
        rules.push((Reject::KeyExists, exists));
    }
}

fn push_kind_rules(rules: &mut Vec<(Reject, bool)>, state: &State, op: &Op) {
    match op {
        Op::AddKind { kind } => {
            rules.push((Reject::EmptyKind, kind.is_empty()));
            rules.push((Reject::KindWasRetired, kind_retired(state, kind)));
            rules.push((Reject::KindExists, kind_known(state, kind)));
        }
        Op::RetireKind { kind } => {
            rules.push((Reject::EmptyKind, kind.is_empty()));
            rules.push((Reject::KindUnknown, !kind_known(state, kind)));
            rules.push((Reject::KindAlreadyRetired, kind_retired(state, kind)));
        }
        Op::CreateNode { kind, .. }
        | Op::SetNodeKind { kind, .. }
        | Op::CreateEdge { kind, .. }
        | Op::LabelEdge { kind, .. } => {
            rules.push((Reject::KindInactive, !kind_active(state, kind)));
        }
        _ => {}
    }
}

fn push_graph_rules(rules: &mut Vec<(Reject, bool)>, state: &State, ts: i64, op: &Op) {
    match op {
        Op::SetNodeKind { node, .. } | Op::RetireNode { node } => {
            push_node_rules(rules, state, *node);
        }
        Op::UnsetNodeKind { node, kind } => {
            push_node_rules(rules, state, *node);
            rules.push((
                Reject::NodeKindNotPresent,
                !node_has_kind(state, *node, kind),
            ));
        }
        Op::CreateEdge { src, dst, kind } => push_create_edge_rules(rules, state, *src, *dst, kind),
        Op::LabelEdge { edge, kind } => push_label_edge_rules(rules, state, *edge, kind),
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
    rules.push((Reject::NodeUnknown, !node_known(state, node)));
    rules.push((Reject::NodeRetired, node_retired(state, node)));
}

fn push_create_edge_rules(
    rules: &mut Vec<(Reject, bool)>,
    state: &State,
    src: NodeId,
    dst: NodeId,
    kind: &str,
) {
    let unknown = !node_known(state, src) || !node_known(state, dst);
    let retired = node_retired(state, src) || node_retired(state, dst);
    rules.push((Reject::EndpointUnknown, unknown));
    rules.push((Reject::EndpointRetired, retired));
    rules.push((
        Reject::EdgeExists,
        edge_triple_active(state, src, dst, kind),
    ));
}

fn push_label_edge_rules(rules: &mut Vec<(Reject, bool)>, state: &State, edge: EdgeId, kind: &str) {
    rules.push((Reject::EdgeUnknown, !edge_known(state, edge)));
    rules.push((Reject::EdgeRetired, edge_retired(state, edge)));
    rules.push((
        Reject::EndpointRetired,
        stored_endpoint_retired(state, edge),
    ));
    let exists = match crate::state::edge_endpoints(state, edge) {
        None => false,
        Some((src, dst)) => edge_triple_active(state, src, dst, kind),
    };
    rules.push((Reject::EdgeExists, exists));
}

fn push_retire_edge_rules(rules: &mut Vec<(Reject, bool)>, state: &State, edge: EdgeId) {
    rules.push((Reject::EdgeUnknown, !edge_known(state, edge)));
    rules.push((Reject::EdgeRetired, edge_retired(state, edge)));
}

fn push_acquire_rules(
    rules: &mut Vec<(Reject, bool)>,
    state: &State,
    ts: i64,
    node: NodeId,
    expires_at: i64,
) {
    rules.push((Reject::ClaimNodeUnknown, !node_known(state, node)));
    rules.push((Reject::ClaimNodeRetired, node_retired(state, node)));
    rules.push((Reject::ExpiryNotFuture, expires_at <= ts));
    rules.push((Reject::NodeHeld, node_held(state, node, ts)));
}

fn push_retire_claim_rules(rules: &mut Vec<(Reject, bool)>, state: &State, claim: ClaimId) {
    match lease_of(state, claim) {
        None => rules.push((Reject::ClaimUnknown, true)),
        Some(_) => rules.push((Reject::ClaimAlreadyRetired, claim_retired(state, claim))),
    }
}

fn push_transfer_rules(
    rules: &mut Vec<(Reject, bool)>,
    state: &State,
    ts: i64,
    old: ClaimId,
    expires_at: i64,
) {
    match lease_of(state, old) {
        None => rules.push((Reject::ClaimUnknown, true)),
        Some(row) => {
            rules.push((Reject::ClaimAlreadyRetired, claim_retired(state, old)));
            rules.push((Reject::TransferNodeRetired, node_retired(state, row.node)));
            rules.push((Reject::ClaimExpired, row.expires_at <= ts));
            rules.push((Reject::ExpiryNotFuture, expires_at <= ts));
        }
    }
}

pub fn apply(state: &State, ts: i64, op: &Op) -> State {
    let mut next = state.clone();
    apply_in_place(&mut next, ts, op, Vec::new());
    next
}

pub(crate) fn apply_in_place(state: &mut State, ts: i64, op: &Op, payload: Vec<u8>) {
    let id = EventId::new(state.last_id() + 1);
    state.events.push(crate::state::Event {
        id,
        time: ts,
        payload,
    });
    index_event(state);
    apply_kinds(state, id, op);
    apply_nodes(state, id, op);
    apply_edges(state, id, op);
    apply_claims(state, id, op);
}

fn apply_kinds(state: &mut State, id: EventId, op: &Op) {
    match op {
        Op::AddKind { kind } => {
            state.kinds.push(KindRow {
                event_id: id,
                kind: kind.clone(),
                action: KindAction::Add,
            });
            index_kind(state, kind, false);
        }
        Op::RetireKind { kind } => {
            state.kinds.push(KindRow {
                event_id: id,
                kind: kind.clone(),
                action: KindAction::Retire,
            });
            index_kind(state, kind, true);
        }
        _ => {}
    }
}

fn apply_nodes(state: &mut State, id: EventId, op: &Op) {
    match op {
        Op::CreateNode { key, kind, value } => apply_create_node(state, id, key, kind, value),
        Op::SetNodeKind { node, kind, value } => apply_set_node_kind(state, id, *node, kind, value),
        Op::UnsetNodeKind { node, kind } => apply_unset_node_kind(state, id, *node, kind),
        Op::RetireNode { node } => apply_retire_node(state, id, *node),
        _ => {}
    }
}

fn apply_create_node(
    state: &mut State,
    id: EventId,
    key: &Option<String>,
    kind: &str,
    value: &Option<String>,
) {
    let node = NodeId::new(id.get());
    state.nodes.push(NodeRow {
        event_id: id,
        node,
        action: NodeAction::Create { key: key.clone() },
    });
    state.node_kinds.push(NodeKindRow {
        event_id: id,
        node,
        kind: kind.to_string(),
        action: NodeKindAction::Set {
            value: value.clone(),
        },
    });
    index_create_node(state, node, key, kind, value);
}

fn apply_set_node_kind(
    state: &mut State,
    id: EventId,
    node: NodeId,
    kind: &str,
    value: &Option<String>,
) {
    state.node_kinds.push(NodeKindRow {
        event_id: id,
        node,
        kind: kind.to_string(),
        action: NodeKindAction::Set {
            value: value.clone(),
        },
    });
    index_set_node_kind(
        state,
        node,
        kind,
        NodeKindAction::Set {
            value: value.clone(),
        },
    );
}

fn apply_unset_node_kind(state: &mut State, id: EventId, node: NodeId, kind: &str) {
    state.node_kinds.push(NodeKindRow {
        event_id: id,
        node,
        kind: kind.to_string(),
        action: NodeKindAction::Unset,
    });
    index_set_node_kind(state, node, kind, NodeKindAction::Unset);
}

fn apply_retire_node(state: &mut State, id: EventId, node: NodeId) {
    state.nodes.push(NodeRow {
        event_id: id,
        node,
        action: NodeAction::Retire,
    });
    index_retire_node(state, node);
}

fn apply_edges(state: &mut State, id: EventId, op: &Op) {
    match op {
        Op::CreateEdge { src, dst, kind } => apply_create_edge(state, id, *src, *dst, kind),
        Op::LabelEdge { edge, kind } => apply_label_edge(state, id, *edge, kind),
        Op::RetireEdge { edge } => apply_retire_edge(state, id, *edge),
        _ => {}
    }
}

fn apply_create_edge(state: &mut State, id: EventId, src: NodeId, dst: NodeId, kind: &str) {
    let edge = EdgeId::new(id.get());
    state.edges.push(EdgeRow {
        event_id: id,
        edge,
        src,
        dst,
        entry: EdgeEntry::Linked {
            kind: kind.to_string(),
        },
    });
    index_create_edge(state, edge, src, dst, kind);
}

fn apply_label_edge(state: &mut State, id: EventId, edge: EdgeId, kind: &str) {
    if let Some((src, dst)) = crate::state::edge_endpoints(state, edge) {
        state.edges.push(EdgeRow {
            event_id: id,
            edge,
            src,
            dst,
            entry: EdgeEntry::Linked {
                kind: kind.to_string(),
            },
        });
        index_label_edge(state, edge, kind);
    }
}

fn apply_retire_edge(state: &mut State, id: EventId, edge: EdgeId) {
    if let Some((src, dst)) = crate::state::edge_endpoints(state, edge) {
        state.edges.push(EdgeRow {
            event_id: id,
            edge,
            src,
            dst,
            entry: EdgeEntry::Retired,
        });
        index_retire_edge(state, edge);
    }
}

fn apply_claims(state: &mut State, id: EventId, op: &Op) {
    match op {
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

fn apply_acquire_claim(
    state: &mut State,
    id: EventId,
    node: NodeId,
    holder: &str,
    expires_at: i64,
) {
    let row = ClaimRow {
        event_id: id,
        claim: ClaimId::new(id.get()),
        node,
        holder: holder.to_string(),
        status: ClaimStatus::Leased,
        expires_at,
    };
    state.claims.push(row.clone());
    index_acquire_claim(state, row);
}

fn apply_retire_claim(state: &mut State, id: EventId, claim: ClaimId) {
    if let Some(old) = lease_of(state, claim).cloned() {
        let row = retired_row(id, &old);
        state.claims.push(row.clone());
        index_retire_claim(state, row);
    }
}

fn apply_transfer_claim(
    state: &mut State,
    id: EventId,
    old: ClaimId,
    holder: &str,
    expires_at: i64,
) {
    if let Some(prev) = lease_of(state, old).cloned() {
        let retired = retired_row(id, &prev);
        state.claims.push(retired.clone());
        index_retire_claim(state, retired);
        let row = ClaimRow {
            event_id: id,
            claim: ClaimId::new(id.get()),
            node: prev.node,
            holder: holder.to_string(),
            status: ClaimStatus::Leased,
            expires_at,
        };
        state.claims.push(row.clone());
        index_acquire_claim(state, row);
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

#[cfg(test)]
mod tests {
    use super::{Op, Reject, check};
    use crate::state::genesis;
    use flygraph_spec::{EventId, MAX_EVENT_ID};

    #[test]
    fn ids_exhausted_when_last_event_is_max() {
        let mut exhausted = genesis(1);
        if let Some(event) = exhausted.events.first_mut() {
            event.id = EventId::new(MAX_EVENT_ID);
        }
        assert_eq!(
            check(
                &exhausted,
                2,
                &Op::AddKind {
                    kind: "k".to_string()
                }
            ),
            Some(Reject::IdsExhausted)
        );
    }
}
