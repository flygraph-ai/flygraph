use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use flygraph_tests::oracle::{
    EdgeView, LEAN_PAYLOAD_CEILING, LogEvent, MAX_EVENT_ID, MAX_PAYLOAD, NodeView, Op, Outcome,
    Reason, Record, Reject, Store, active_claims, active_edges, active_nodes, as_of, bytes_hex,
    check, decode_record, encode_record, genesis, genesis_event, kinds_of, node_by_key, op_size,
    render_outcome, replay, write_event,
};

struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self { state: seed | 1 }
    }

    fn next(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state
    }

    fn usize(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() as usize) % n
        }
    }
}

fn apply_ok(store: &Store, ts: i64, op: &Op) -> (LogEvent, Store) {
    match write_event(store, ts, op) {
        Ok(pair) => pair,
        Err(_) => panic!("write"),
    }
}

fn start_log(ts: i64) -> (Vec<LogEvent>, Store) {
    (vec![genesis_event(ts)], genesis(ts))
}

fn push_op(log: &mut Vec<LogEvent>, store: Store, ts: i64, op: Op) -> Store {
    let (event, next) = apply_ok(&store, ts, &op);
    log.push(event);
    next
}

fn kind_name(i: usize) -> String {
    format!("k{i}")
}

fn create_node(kind: &str, value: Option<String>) -> Op {
    Op::CreateNode {
        key: None,
        kind: kind.to_string(),
        value,
    }
}

fn seeded_graph(seed: u64) -> (Vec<LogEvent>, Store) {
    let (mut log, mut store) = start_log(seed as i64);
    store = push_op(
        &mut log,
        store,
        seed as i64,
        Op::AddKind {
            kind: "n".to_string(),
        },
    );
    store = push_op(
        &mut log,
        store,
        seed as i64,
        Op::AddKind {
            kind: "e".to_string(),
        },
    );
    store = push_op(&mut log, store, seed as i64, create_node("n", None));
    store = push_op(
        &mut log,
        store,
        seed as i64,
        create_node("n", Some("v".to_string())),
    );
    store = push_op(
        &mut log,
        store,
        seed as i64,
        Op::CreateEdge {
            src: 4,
            dst: 5,
            kind: "e".to_string(),
        },
    );
    (log, store)
}

fn accepted_op(kind: usize, i: usize) -> Vec<LogEvent> {
    let (mut log, mut store) = seeded_graph(i as u64 + 1);
    let ts = 10 + i as i64;
    let op = match kind {
        0 => Op::AddKind { kind: kind_name(i) },
        1 => Op::RetireKind {
            kind: "n".to_string(),
        },
        2 => create_node(
            "n",
            if i.is_multiple_of(2) {
                None
            } else {
                Some(String::new())
            },
        ),
        3 => Op::SetNodeKind {
            node: 4,
            kind: "n".to_string(),
            value: Some(format!("v{i}")),
        },
        4 => Op::UnsetNodeKind {
            node: 4,
            kind: "n".to_string(),
        },
        5 => Op::RetireNode { node: 5 },
        6 => Op::CreateEdge {
            src: 5,
            dst: 4,
            kind: "e".to_string(),
        },
        7 => Op::LabelEdge {
            edge: 6,
            kind: "n".to_string(),
        },
        8 => Op::RetireEdge { edge: 6 },
        9 => Op::AcquireClaim {
            node: 4,
            holder: format!("h{i}"),
            expires_at: ts + 50,
        },
        10 => {
            store = push_op(
                &mut log,
                store,
                ts,
                Op::AcquireClaim {
                    node: 4,
                    holder: "h".to_string(),
                    expires_at: ts + 50,
                },
            );
            Op::RetireClaim {
                claim: store.last_id(),
            }
        }
        _ => {
            store = push_op(
                &mut log,
                store,
                ts,
                Op::AcquireClaim {
                    node: 4,
                    holder: "h".to_string(),
                    expires_at: ts + 50,
                },
            );
            Op::TransferClaim {
                old: store.last_id(),
                holder: format!("t{i}"),
                expires_at: ts + 80,
            }
        }
    };
    let _ = push_op(&mut log, store, ts, op);
    log
}

fn reject_log(kind: usize, i: usize) -> (Vec<LogEvent>, Reject) {
    let ts = 20 + i as i64;
    match kind {
        0 => clock_rewind_log(i),
        1 => empty_kind_log(i, ts),
        2 => kind_was_retired_log(i, ts),
        3 => kind_exists_log(i, ts),
        4 => kind_unknown_log(i, ts),
        5 => kind_already_retired_log(i, ts),
        6 => empty_key_log(i, ts),
        7 => key_was_retired_log(i, ts),
        8 => key_exists_log(i, ts),
        9 => kind_inactive_log(i, ts),
        10 => node_unknown_log(i, ts),
        11 => node_retired_log(i, ts),
        12 => node_kind_not_present_log(i, ts),
        13 => edge_unknown_log(i, ts),
        14 => edge_retired_log(i, ts),
        15 => endpoint_unknown_log(i, ts),
        16 => endpoint_retired_log(i, ts),
        17 => edge_exists_log(i, ts),
        18 => claim_node_unknown_log(i, ts),
        19 => claim_node_retired_log(i, ts),
        20 => expiry_not_future_log(i, ts),
        21 => node_held_log(i, ts),
        22 => claim_unknown_log(i, ts),
        23 => claim_already_retired_log(i, ts),
        24 => transfer_node_retired_log(i, ts),
        _ => claim_expired_log(i, ts),
    }
}

fn finish_reject(
    mut log: Vec<LogEvent>,
    store: Store,
    ts: i64,
    op: Op,
    reject: Reject,
) -> (Vec<LogEvent>, Reject) {
    let seq = store.last_id() + 1;
    log.push(LogEvent {
        seq,
        timestamp: ts,
        payload: encode_record(&Record::Op(op)),
    });
    (log, reject)
}

fn clock_rewind_log(i: usize) -> (Vec<LogEvent>, Reject) {
    let (log, store) = start_log(50);
    finish_reject(
        log,
        store,
        49 - (i as i64 % 10),
        Op::AddKind { kind: kind_name(i) },
        Reject::ClockRewind,
    )
}

fn empty_kind_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store) = start_log(1);
    let op = if i.is_multiple_of(2) {
        Op::AddKind {
            kind: String::new(),
        }
    } else {
        Op::RetireKind {
            kind: String::new(),
        }
    };
    finish_reject(log, store, ts, op, Reject::EmptyKind)
}

fn kind_was_retired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = start_log(1);
    store = push_op(&mut log, store, 2, Op::AddKind { kind: kind_name(i) });
    store = push_op(&mut log, store, 3, Op::RetireKind { kind: kind_name(i) });
    finish_reject(
        log,
        store,
        ts,
        Op::AddKind { kind: kind_name(i) },
        Reject::KindWasRetired,
    )
}

fn kind_exists_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, store) = start_log(1);
    let store = push_op(&mut log, store, 2, Op::AddKind { kind: kind_name(i) });
    finish_reject(
        log,
        store,
        ts,
        Op::AddKind { kind: kind_name(i) },
        Reject::KindExists,
    )
}

fn kind_unknown_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store) = start_log(1);
    finish_reject(
        log,
        store,
        ts,
        Op::RetireKind { kind: kind_name(i) },
        Reject::KindUnknown,
    )
}

fn kind_already_retired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = start_log(1);
    store = push_op(&mut log, store, 2, Op::AddKind { kind: kind_name(i) });
    store = push_op(&mut log, store, 3, Op::RetireKind { kind: kind_name(i) });
    finish_reject(
        log,
        store,
        ts,
        Op::RetireKind { kind: kind_name(i) },
        Reject::KindAlreadyRetired,
    )
}

fn empty_key_log(_i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, store) = start_log(1);
    let store = push_op(
        &mut log,
        store,
        2,
        Op::AddKind {
            kind: "n".to_string(),
        },
    );
    finish_reject(
        log,
        store,
        ts,
        Op::CreateNode {
            key: Some(String::new()),
            kind: "n".to_string(),
            value: None,
        },
        Reject::EmptyKey,
    )
}

fn keyed_node_log(i: usize, retire: bool) -> (Vec<LogEvent>, Store, String) {
    let key = format!("key{i}");
    let (mut log, mut store) = start_log(1);
    store = push_op(
        &mut log,
        store,
        2,
        Op::AddKind {
            kind: "n".to_string(),
        },
    );
    store = push_op(
        &mut log,
        store,
        3,
        Op::CreateNode {
            key: Some(key.clone()),
            kind: "n".to_string(),
            value: None,
        },
    );
    if retire {
        store = push_op(&mut log, store, 4, Op::RetireNode { node: 3 });
    }
    (log, store, key)
}

fn key_was_retired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store, key) = keyed_node_log(i, true);
    finish_reject(
        log,
        store,
        ts,
        Op::CreateNode {
            key: Some(key),
            kind: "n".to_string(),
            value: None,
        },
        Reject::KeyWasRetired,
    )
}

fn key_exists_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store, key) = keyed_node_log(i, false);
    finish_reject(
        log,
        store,
        ts,
        Op::CreateNode {
            key: Some(key),
            kind: "n".to_string(),
            value: None,
        },
        Reject::KeyExists,
    )
}

fn kind_inactive_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store) = start_log(1);
    finish_reject(
        log,
        store,
        ts,
        create_node(&kind_name(i), None),
        Reject::KindInactive,
    )
}

fn node_unknown_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, store) = start_log(1);
    let store = push_op(
        &mut log,
        store,
        2,
        Op::AddKind {
            kind: "n".to_string(),
        },
    );
    finish_reject(
        log,
        store,
        ts,
        Op::RetireNode {
            node: 99 + i as u64,
        },
        Reject::NodeUnknown,
    )
}

fn node_retired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = seeded_graph(i as u64 + 3);
    store = push_op(&mut log, store, ts, Op::RetireNode { node: 4 });
    finish_reject(
        log,
        store,
        ts + 1,
        Op::SetNodeKind {
            node: 4,
            kind: "n".to_string(),
            value: None,
        },
        Reject::NodeRetired,
    )
}

fn node_kind_not_present_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store) = seeded_graph(i as u64 + 4);
    finish_reject(
        log,
        store,
        ts,
        Op::UnsetNodeKind {
            node: 4,
            kind: "e".to_string(),
        },
        Reject::NodeKindNotPresent,
    )
}

fn edge_unknown_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, store) = start_log(1);
    let store = push_op(
        &mut log,
        store,
        2,
        Op::AddKind {
            kind: "e".to_string(),
        },
    );
    finish_reject(
        log,
        store,
        ts,
        Op::RetireEdge {
            edge: 77 + i as u64,
        },
        Reject::EdgeUnknown,
    )
}

fn edge_retired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = seeded_graph(i as u64 + 5);
    store = push_op(&mut log, store, ts, Op::RetireEdge { edge: 6 });
    finish_reject(
        log,
        store,
        ts + 1,
        Op::LabelEdge {
            edge: 6,
            kind: "e".to_string(),
        },
        Reject::EdgeRetired,
    )
}

fn endpoint_unknown_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, store) = start_log(1);
    let store = push_op(
        &mut log,
        store,
        2,
        Op::AddKind {
            kind: "e".to_string(),
        },
    );
    finish_reject(
        log,
        store,
        ts,
        Op::CreateEdge {
            src: 3,
            dst: 40 + i as u64,
            kind: "e".to_string(),
        },
        Reject::EndpointUnknown,
    )
}

fn endpoint_retired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = seeded_graph(i as u64 + 7);
    store = push_op(&mut log, store, ts, Op::RetireNode { node: 4 });
    finish_reject(
        log,
        store,
        ts + 1,
        Op::LabelEdge {
            edge: 6,
            kind: "e".to_string(),
        },
        Reject::EndpointRetired,
    )
}

fn edge_exists_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store) = seeded_graph(i as u64 + 8);
    finish_reject(
        log,
        store,
        ts,
        Op::CreateEdge {
            src: 4,
            dst: 5,
            kind: "e".to_string(),
        },
        Reject::EdgeExists,
    )
}

fn claim_node_unknown_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store) = start_log(1);
    finish_reject(
        log,
        store,
        ts,
        Op::AcquireClaim {
            node: 30 + i as u64,
            holder: "h".to_string(),
            expires_at: ts + 5,
        },
        Reject::ClaimNodeUnknown,
    )
}

fn claim_node_retired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = seeded_graph(i as u64 + 9);
    store = push_op(&mut log, store, ts, Op::RetireNode { node: 4 });
    finish_reject(
        log,
        store,
        ts + 1,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: ts + 10,
        },
        Reject::ClaimNodeRetired,
    )
}

fn expiry_not_future_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store) = seeded_graph(i as u64 + 11);
    finish_reject(
        log,
        store,
        ts,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: ts,
        },
        Reject::ExpiryNotFuture,
    )
}

fn node_held_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = seeded_graph(i as u64 + 13);
    store = push_op(
        &mut log,
        store,
        ts,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: ts + 20,
        },
    );
    finish_reject(
        log,
        store,
        ts + 1,
        Op::AcquireClaim {
            node: 4,
            holder: "other".to_string(),
            expires_at: ts + 30,
        },
        Reject::NodeHeld,
    )
}

fn claim_unknown_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (log, store) = start_log(1);
    finish_reject(
        log,
        store,
        ts,
        Op::RetireClaim {
            claim: 12 + i as u64,
        },
        Reject::ClaimUnknown,
    )
}

fn claim_already_retired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = seeded_graph(i as u64 + 15);
    store = push_op(
        &mut log,
        store,
        ts,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: ts + 20,
        },
    );
    let claim = store.last_id();
    store = push_op(&mut log, store, ts + 1, Op::RetireClaim { claim });
    finish_reject(
        log,
        store,
        ts + 2,
        Op::RetireClaim { claim },
        Reject::ClaimAlreadyRetired,
    )
}

fn transfer_node_retired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = seeded_graph(i as u64 + 17);
    store = push_op(
        &mut log,
        store,
        ts,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: ts + 40,
        },
    );
    let claim = store.last_id();
    store = push_op(&mut log, store, ts + 1, Op::RetireNode { node: 4 });
    finish_reject(
        log,
        store,
        ts + 2,
        Op::TransferClaim {
            old: claim,
            holder: "n".to_string(),
            expires_at: ts + 50,
        },
        Reject::TransferNodeRetired,
    )
}

fn claim_expired_log(i: usize, ts: i64) -> (Vec<LogEvent>, Reject) {
    let (mut log, mut store) = seeded_graph(i as u64 + 19);
    store = push_op(
        &mut log,
        store,
        ts,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: ts + 2,
        },
    );
    let claim = store.last_id();
    finish_reject(
        log,
        store,
        ts + 2,
        Op::TransferClaim {
            old: claim,
            holder: "n".to_string(),
            expires_at: ts + 20,
        },
        Reject::ClaimExpired,
    )
}

fn fault_log(kind: usize, i: usize) -> (Vec<LogEvent>, Reason) {
    match kind {
        0 => {
            let (mut log, _) = start_log(1);
            log.push(LogEvent {
                seq: 9 + i as u64,
                timestamp: 2,
                payload: encode_record(&Record::Op(Op::AddKind {
                    kind: "n".to_string(),
                })),
            });
            (log, Reason::WrongSeq)
        }
        1 => {
            let (mut log, _) = start_log(1);
            log.push(LogEvent {
                seq: 2,
                timestamp: 2,
                payload: vec![0x00, i as u8],
            });
            (log, Reason::Undecodable)
        }
        2 => (
            vec![LogEvent {
                seq: 1,
                timestamp: i as i64,
                payload: encode_record(&Record::Op(Op::AddKind {
                    kind: "n".to_string(),
                })),
            }],
            Reason::MissingGenesis,
        ),
        _ => {
            let (mut log, _) = start_log(1);
            log.push(LogEvent {
                seq: 2,
                timestamp: 2 + i as i64,
                payload: encode_record(&Record::Genesis),
            });
            (log, Reason::RepeatedGenesis)
        }
    }
}

fn random_valid_log(rng: &mut Rng) -> Vec<LogEvent> {
    let (mut log, mut store) = start_log(rng.next() as i64 % 1000);
    let steps = 4 + rng.usize(8);
    let mut n = 0;
    while n < steps {
        if let Some(op) = pick_valid_op(&store, rng) {
            let ts = store.last_time() + 1;
            store = push_op(&mut log, store, ts, op);
        }
        n += 1;
    }
    log
}

fn pick_kind(store: &Store, rng: &mut Rng) -> Option<String> {
    let kinds = kinds_of(store);
    if kinds.is_empty() {
        None
    } else {
        Some(kinds[rng.usize(kinds.len())].clone())
    }
}

fn pick_node(store: &Store, rng: &mut Rng) -> Option<u64> {
    let nodes = active_nodes(store);
    if nodes.is_empty() {
        None
    } else {
        Some(nodes[rng.usize(nodes.len())].node)
    }
}

fn pick_edge(store: &Store, rng: &mut Rng) -> Option<u64> {
    let edges = active_edges(store);
    if edges.is_empty() {
        None
    } else {
        Some(edges[rng.usize(edges.len())].edge)
    }
}

fn pick_claim(store: &Store, rng: &mut Rng) -> Option<u64> {
    let claims = active_claims(store, store.last_time());
    if claims.is_empty() {
        None
    } else {
        Some(claims[rng.usize(claims.len())].claim)
    }
}

fn pick_candidate(store: &Store, rng: &mut Rng) -> Option<Op> {
    match rng.usize(14) {
        0 => Some(Op::AddKind {
            kind: format!("r{}e", rng.next() % 50),
        }),
        1 => pick_kind(store, rng).map(|kind| Op::RetireKind { kind }),
        2 => pick_kind(store, rng).map(|kind| Op::CreateNode {
            key: if rng.usize(2) == 0 {
                None
            } else {
                Some(format!("k{}", rng.next() % 20))
            },
            kind,
            value: Some("cafe".to_string()),
        }),
        3 => pick_set_kind(store, rng),
        4 => pick_unset_kind(store, rng),
        5 => pick_node(store, rng).map(|node| Op::RetireNode { node }),
        6 => pick_create_edge(store, rng),
        7 => pick_label_edge(store, rng),
        8 => pick_edge(store, rng).map(|edge| Op::RetireEdge { edge }),
        9 => pick_acquire(store, rng),
        10 => pick_claim(store, rng).map(|claim| Op::RetireClaim { claim }),
        11 => pick_transfer(store, rng),
        _ => Some(Op::AddKind {
            kind: format!("z{}", rng.next() % 80),
        }),
    }
}

fn pick_valid_op(store: &Store, rng: &mut Rng) -> Option<Op> {
    let ts = store.last_time() + 1;
    let mut tries = 0;
    while tries < 8 {
        if let Some(op) = pick_candidate(store, rng)
            && check(store, ts, &op).is_none()
        {
            return Some(op);
        }
        tries += 1;
    }
    Some(Op::AddKind {
        kind: format!("fresh{}", store.last_id()),
    })
}

fn pick_set_kind(store: &Store, rng: &mut Rng) -> Option<Op> {
    Some(Op::SetNodeKind {
        node: pick_node(store, rng)?,
        kind: pick_kind(store, rng)?,
        value: Some("x".to_string()),
    })
}

fn pick_unset_kind(store: &Store, rng: &mut Rng) -> Option<Op> {
    let node = pick_node(store, rng)?;
    let view = active_nodes(store)
        .into_iter()
        .find(|item| item.node == node)?;
    if view.kinds.is_empty() {
        None
    } else {
        Some(Op::UnsetNodeKind {
            node,
            kind: view.kinds[rng.usize(view.kinds.len())].0.clone(),
        })
    }
}

fn pick_create_edge(store: &Store, rng: &mut Rng) -> Option<Op> {
    let nodes = active_nodes(store);
    if nodes.len() < 2 {
        return None;
    }
    Some(Op::CreateEdge {
        src: nodes[0].node,
        dst: nodes[1].node,
        kind: pick_kind(store, rng)?,
    })
}

fn pick_label_edge(store: &Store, rng: &mut Rng) -> Option<Op> {
    Some(Op::LabelEdge {
        edge: pick_edge(store, rng)?,
        kind: pick_kind(store, rng)?,
    })
}

fn pick_acquire(store: &Store, rng: &mut Rng) -> Option<Op> {
    Some(Op::AcquireClaim {
        node: pick_node(store, rng)?,
        holder: "h".to_string(),
        expires_at: store.last_time() + 100,
    })
}

fn pick_transfer(store: &Store, rng: &mut Rng) -> Option<Op> {
    Some(Op::TransferClaim {
        old: pick_claim(store, rng)?,
        holder: "t".to_string(),
        expires_at: store.last_time() + 120,
    })
}

fn random_op(rng: &mut Rng) -> Op {
    match rng.usize(12) {
        0 => Op::AddKind {
            kind: format!("q{}", rng.usize(8)),
        },
        1 => Op::RetireKind {
            kind: format!("q{}", rng.usize(8)),
        },
        2 => Op::CreateNode {
            key: None,
            kind: format!("q{}", rng.usize(8)),
            value: None,
        },
        3 => Op::SetNodeKind {
            node: rng.next() % 8,
            kind: format!("q{}", rng.usize(8)),
            value: Some(String::new()),
        },
        4 => Op::UnsetNodeKind {
            node: rng.next() % 8,
            kind: format!("q{}", rng.usize(8)),
        },
        5 => Op::RetireNode {
            node: rng.next() % 8,
        },
        6 => Op::CreateEdge {
            src: rng.next() % 8,
            dst: rng.next() % 8,
            kind: format!("q{}", rng.usize(8)),
        },
        7 => Op::LabelEdge {
            edge: rng.next() % 8,
            kind: format!("q{}", rng.usize(8)),
        },
        8 => Op::RetireEdge {
            edge: rng.next() % 8,
        },
        9 => Op::AcquireClaim {
            node: rng.next() % 8,
            holder: "h".to_string(),
            expires_at: (rng.next() % 40) as i64,
        },
        10 => Op::RetireClaim {
            claim: rng.next() % 8,
        },
        _ => Op::TransferClaim {
            old: rng.next() % 8,
            holder: "t".to_string(),
            expires_at: (rng.next() % 40) as i64,
        },
    }
}

fn mixed_log(rng: &mut Rng) -> Vec<LogEvent> {
    if rng.usize(3) == 0 {
        return reject_log(rng.usize(26), rng.usize(100)).0;
    }
    let (mut log, mut store) = start_log(1);
    let mut n = 0;
    while n < 10 {
        let op = pick_mixed_op(&store, rng);
        let ts = store.last_time() + if rng.usize(5) == 0 { -1 } else { 1 };
        let seq = store.last_id() + 1;
        let event = LogEvent {
            seq,
            timestamp: ts,
            payload: encode_record(&Record::Op(op.clone())),
        };
        log.push(event);
        match flygraph_tests::oracle::step(&store, ts, &op) {
            Ok(next) => store = next,
            Err(_) => break,
        }
        n += 1;
    }
    log
}

fn pick_mixed_op(store: &Store, rng: &mut Rng) -> Op {
    match rng.usize(4) {
        0 => random_op(rng),
        1 => match pick_candidate(store, rng) {
            Some(op) => op,
            None => random_op(rng),
        },
        _ => match pick_valid_op(store, rng) {
            Some(op) => op,
            None => Op::AddKind {
                kind: "n".to_string(),
            },
        },
    }
}

fn assert_replay_ok(log: &[LogEvent]) -> Store {
    let outcome = replay(log);
    match outcome.state {
        Some(store) if outcome.fault.is_none() => store,
        _ => panic!("expected ok"),
    }
}

fn assert_reject(log: &[LogEvent], reject: Reject) {
    match replay(log).fault {
        Some((_, Reason::Rejected(got))) if got == reject => {}
        _ => panic!("reject"),
    }
}

fn assert_fault(log: &[LogEvent], reason: Reason) {
    match replay(log).fault {
        Some((_, got)) if got == reason => {}
        _ => panic!("fault"),
    }
}

fn check_as_of(log: &[LogEvent], store: &Store) {
    let last = store.last_id();
    let mut id = 1;
    while id <= last + 2 {
        let prefix_len = usize::min(id as usize, log.len());
        match replay(&log[..prefix_len]).state {
            Some(expected) => assert_eq!(as_of(store, id), expected),
            None => panic!("prefix"),
        }
        id += 1;
    }
}

fn check_sorted_ids(log: &[LogEvent]) {
    let store = assert_replay_ok(log);
    let nodes = active_nodes(&store);
    let mut i = 1;
    while i < nodes.len() {
        assert!(nodes[i - 1].node < nodes[i].node);
        i += 1;
    }
    let edges = active_edges(&store);
    i = 1;
    while i < edges.len() {
        assert!(edges[i - 1].edge < edges[i].edge);
        i += 1;
    }
    let claims = active_claims(&store, store.last_time());
    i = 1;
    while i < claims.len() {
        assert!(claims[i - 1].claim < claims[i].claim);
        i += 1;
    }
}

fn check_observers(log: &[LogEvent]) {
    let store = assert_replay_ok(log);
    check_as_of(log, &store);
    check_sorted_ids(log);
}

#[test]
fn accepted_ops_cover_one_hundred_each() {
    let mut kind = 0;
    while kind < 12 {
        let mut i = 0;
        while i < 100 {
            let log = accepted_op(kind, i);
            let _ = assert_replay_ok(&log);
            i += 1;
        }
        kind += 1;
    }
}

#[test]
fn replay_rejections_cover_one_hundred_each() {
    let mut kind = 0;
    while kind < 26 {
        let mut i = 0;
        while i < 100 {
            let (log, reject) = reject_log(kind, i);
            assert_reject(&log, reject);
            i += 1;
        }
        kind += 1;
    }
}

#[test]
fn replay_faults_cover_one_hundred_each() {
    let mut kind = 0;
    while kind < 4 {
        let mut i = 0;
        while i < 100 {
            let (log, reason) = fault_log(kind, i);
            assert_fault(&log, reason);
            i += 1;
        }
        kind += 1;
    }
}

#[test]
fn too_large_and_ids_exhausted_boundaries() {
    let mut kind = "a".repeat(MAX_PAYLOAD - 5);
    let at_limit = Op::AddKind { kind: kind.clone() };
    assert_eq!(op_size(&at_limit), MAX_PAYLOAD);
    let store = genesis(0);
    assert_eq!(check(&store, 1, &at_limit), None);
    kind.push('a');
    let over = Op::AddKind { kind };
    assert_eq!(op_size(&over), MAX_PAYLOAD + 1);
    assert_eq!(check(&store, 1, &over), Some(Reject::TooLarge));
    let encoded = encode_record(&Record::Op(over));
    assert_eq!(encoded.len(), MAX_PAYLOAD + 1);
    assert_eq!(decode_record(&encoded), None);
    let exhausted = Store::with_last(MAX_EVENT_ID, 0);
    assert_eq!(
        check(
            &exhausted,
            1,
            &Op::AddKind {
                kind: "k".to_string()
            }
        ),
        Some(Reject::IdsExhausted)
    );
    let past = Store::with_last(MAX_EVENT_ID + 1, 0);
    assert_eq!(
        check(
            &past,
            1,
            &Op::AddKind {
                kind: "k".to_string()
            }
        ),
        Some(Reject::IdsExhausted)
    );
    let free = Store::with_last(MAX_EVENT_ID - 1, 0);
    assert_eq!(
        check(
            &free,
            1,
            &Op::AddKind {
                kind: "k".to_string()
            }
        ),
        None
    );
}

#[test]
fn observer_invariants_on_generated_logs() {
    let mut rng = Rng::new(0xC0FFEE);
    let mut i = 0;
    while i < 40 {
        let log = random_valid_log(&mut rng);
        check_observers(&log);
        i += 1;
    }
    let (mut log, mut store) = seeded_graph(21);
    store = push_op(
        &mut log,
        store,
        30,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: 100,
        },
    );
    store = push_op(&mut log, store, 31, Op::RetireNode { node: 4 });
    let live = active_claims(&store, 31);
    assert!(live.is_empty());
}

#[test]
fn weighted_generator_fixed_seed() {
    let mut rng = Rng::new(7);
    let mut valid_ok = 0;
    let mut rejected = 0;
    let mut i = 0;
    while i < 200 {
        let valid = random_valid_log(&mut rng);
        assert!(replay(&valid).fault.is_none());
        valid_ok += 1;
        let mixed = mixed_log(&mut rng);
        if replay(&mixed).fault.is_some() {
            rejected += 1;
        }
        i += 1;
    }
    assert_eq!(valid_ok, 200);
    assert!(rejected >= 10);
    assert_mixed_coverage();
    let log = random_valid_log(&mut Rng::new(99));
    let rendered = render_outcome(&replay(&log));
    assert_eq!(rendered.last().map(String::as_str), Some("ok"));
}

fn reject_index(reject: Reject) -> usize {
    match reject {
        Reject::ClockRewind => 0,
        Reject::EmptyKind => 1,
        Reject::KindWasRetired => 2,
        Reject::KindExists => 3,
        Reject::KindUnknown => 4,
        Reject::KindAlreadyRetired => 5,
        Reject::EmptyKey => 6,
        Reject::KeyWasRetired => 7,
        Reject::KeyExists => 8,
        Reject::KindInactive => 9,
        Reject::NodeUnknown => 10,
        Reject::NodeRetired => 11,
        Reject::NodeKindNotPresent => 12,
        Reject::EdgeUnknown => 13,
        Reject::EdgeRetired => 14,
        Reject::EndpointUnknown => 15,
        Reject::EndpointRetired => 16,
        Reject::EdgeExists => 17,
        Reject::ClaimNodeUnknown => 18,
        Reject::ClaimNodeRetired => 19,
        Reject::ExpiryNotFuture => 20,
        Reject::NodeHeld => 21,
        Reject::ClaimUnknown => 22,
        Reject::ClaimAlreadyRetired => 23,
        Reject::TransferNodeRetired => 24,
        Reject::ClaimExpired => 25,
        Reject::TooLarge | Reject::IdsExhausted => 26,
    }
}

fn count_mixed_outcome(log: &[LogEvent], accepted: &mut usize, seen: &mut [bool; 27]) {
    let mut store = None;
    for event in log {
        match &store {
            None => {
                store = replay(std::slice::from_ref(event)).state;
            }
            Some(current) => match decode_record(&event.payload) {
                Some(Record::Op(op)) => {
                    match flygraph_tests::oracle::step(current, event.timestamp, &op) {
                        Ok(next) => {
                            *accepted += 1;
                            store = Some(next);
                        }
                        Err(reject) => {
                            seen[reject_index(reject)] = true;
                            return;
                        }
                    }
                }
                _ => return,
            },
        }
    }
}

fn assert_mixed_coverage() {
    let mut rng = Rng::new(11);
    let mut accepted = 0;
    let mut seen = [false; 27];
    let mut n = 0;
    while n < 800 {
        let log = mixed_log(&mut rng);
        count_mixed_outcome(&log, &mut accepted, &mut seen);
        n += 1;
    }
    assert!(accepted >= 200);
    let mut i = 0;
    while i < 26 {
        assert!(seen[i], "missing reject {i}");
        i += 1;
    }
}

#[test]
fn rejection_precedence_pairs() {
    let exhausted = Store::with_last(MAX_EVENT_ID, 10);
    assert_eq!(
        check(
            &exhausted,
            9,
            &Op::AddKind {
                kind: "k".to_string()
            }
        ),
        Some(Reject::IdsExhausted)
    );
    let (mut log, mut store) = seeded_graph(3);
    store = push_op(&mut log, store, 10, Op::RetireNode { node: 4 });
    assert_eq!(
        check(
            &store,
            11,
            &Op::CreateEdge {
                src: 99,
                dst: 4,
                kind: "e".to_string()
            }
        ),
        Some(Reject::EndpointUnknown)
    );
    store = push_op(
        &mut log,
        store,
        11,
        Op::AcquireClaim {
            node: 5,
            holder: "h".to_string(),
            expires_at: 40,
        },
    );
    assert_eq!(
        check(
            &store,
            12,
            &Op::AcquireClaim {
                node: 5,
                holder: "other".to_string(),
                expires_at: 12
            }
        ),
        Some(Reject::ExpiryNotFuture)
    );
    let claim = store.last_id();
    assert_eq!(
        check(
            &store,
            40,
            &Op::TransferClaim {
                old: claim,
                holder: "n".to_string(),
                expires_at: 40
            }
        ),
        Some(Reject::ClaimExpired)
    );
    assert_eq!(
        check(
            &store,
            20,
            &Op::TransferClaim {
                old: claim,
                holder: "n".to_string(),
                expires_at: 20
            }
        ),
        Some(Reject::ExpiryNotFuture)
    );
}

#[test]
fn node_held_expires_at_boundary() {
    let (mut log, mut store) = seeded_graph(4);
    store = push_op(
        &mut log,
        store,
        10,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: 20,
        },
    );
    assert_eq!(
        check(
            &store,
            19,
            &Op::AcquireClaim {
                node: 4,
                holder: "other".to_string(),
                expires_at: 30
            }
        ),
        Some(Reject::NodeHeld)
    );
    assert_eq!(
        check(
            &store,
            20,
            &Op::AcquireClaim {
                node: 4,
                holder: "other".to_string(),
                expires_at: 30
            }
        ),
        None
    );
}

#[test]
fn replay_fault_order_and_low_seq() {
    let undecodable_first = vec![LogEvent {
        seq: 1,
        timestamp: 0,
        payload: vec![0x00],
    }];
    assert_fault(&undecodable_first, Reason::Undecodable);
    let (mut log, _) = start_log(1);
    log.push(LogEvent {
        seq: 1,
        timestamp: 2,
        payload: encode_record(&Record::Op(Op::AddKind {
            kind: "n".to_string(),
        })),
    });
    assert_fault(&log, Reason::WrongSeq);
}

fn labeled_observer_store() -> (Vec<LogEvent>, Store) {
    let (mut log, mut store) = seeded_graph(5);
    store = push_op(
        &mut log,
        store,
        10,
        Op::AddKind {
            kind: "gone".to_string(),
        },
    );
    store = push_op(
        &mut log,
        store,
        11,
        Op::RetireKind {
            kind: "gone".to_string(),
        },
    );
    store = push_op(
        &mut log,
        store,
        12,
        Op::SetNodeKind {
            node: 4,
            kind: "n".to_string(),
            value: Some("latest".to_string()),
        },
    );
    store = push_op(
        &mut log,
        store,
        13,
        Op::AddKind {
            kind: "rel".to_string(),
        },
    );
    store = push_op(
        &mut log,
        store,
        14,
        Op::LabelEdge {
            edge: 6,
            kind: "rel".to_string(),
        },
    );
    (log, store)
}

fn node_kinds(kind: &str, value: Option<&str>) -> Vec<(String, Option<String>)> {
    vec![(kind.to_string(), value.map(str::to_string))]
}

fn assert_live_graph(store: &Store) {
    assert_eq!(
        kinds_of(store),
        vec!["n".to_string(), "e".to_string(), "rel".to_string()]
    );
    assert_eq!(
        active_nodes(store),
        vec![
            NodeView {
                node: 4,
                key: None,
                kinds: node_kinds("n", Some("latest")),
            },
            NodeView {
                node: 5,
                key: None,
                kinds: node_kinds("n", Some("v")),
            },
        ]
    );
    assert_eq!(
        active_edges(store),
        vec![EdgeView {
            edge: 6,
            src: 4,
            dst: 5,
            kind: "rel".to_string(),
        }]
    );
}

fn expand_observer_store(log: &mut Vec<LogEvent>, store: Store) -> Store {
    let mut store = push_op(log, store, 15, create_node("n", Some("third".to_string())));
    let third = store.last_id();
    store = push_op(
        log,
        store,
        16,
        Op::CreateEdge {
            src: 4,
            dst: third,
            kind: "rel".to_string(),
        },
    );
    store = push_op(
        log,
        store,
        17,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: 40,
        },
    );
    push_op(
        log,
        store,
        18,
        Op::AcquireClaim {
            node: third,
            holder: "i".to_string(),
            expires_at: 40,
        },
    )
}

fn assert_expanded_observers(store: &Store) {
    assert_eq!(
        active_nodes(store),
        vec![
            NodeView {
                node: 4,
                key: None,
                kinds: node_kinds("n", Some("latest")),
            },
            NodeView {
                node: 5,
                key: None,
                kinds: node_kinds("n", Some("v")),
            },
            NodeView {
                node: 12,
                key: None,
                kinds: node_kinds("n", Some("third")),
            },
        ]
    );
    assert_eq!(
        active_edges(store),
        vec![
            EdgeView {
                edge: 6,
                src: 4,
                dst: 5,
                kind: "rel".to_string(),
            },
            EdgeView {
                edge: 13,
                src: 4,
                dst: 12,
                kind: "rel".to_string(),
            },
        ]
    );
    let claims = active_claims(store, 18);
    assert_eq!(claims.len(), 2);
    assert_eq!(claims[0].claim, 14);
    assert_eq!(claims[0].node, 4);
    assert_eq!(claims[1].claim, 15);
    assert_eq!(claims[1].node, 12);
    assert!(active_claims(store, 40).is_empty());
}

#[test]
fn observers_match_exact_live_sets() {
    let (mut log, store) = labeled_observer_store();
    assert_live_graph(&store);
    let mut store = expand_observer_store(&mut log, store);
    assert_expanded_observers(&store);
    check_observers(&log);
    store = push_op(&mut log, store, 19, Op::RetireEdge { edge: 13 });
    assert_eq!(active_edges(&store).len(), 1);
    assert_eq!(active_edges(&store)[0].edge, 6);
    assert_retired_node_drops_claim(&mut log, store);
}

fn assert_retired_node_drops_claim(log: &mut Vec<LogEvent>, mut store: Store) {
    store = push_op(log, store, 20, Op::RetireNode { node: 4 });
    assert!(active_edges(&store).is_empty());
    assert_eq!(active_nodes(&store).len(), 2);
    assert_eq!(active_claims(&store, 20).len(), 1);
    assert_eq!(active_claims(&store, 20)[0].claim, 15);
    store = push_op(log, store, 21, Op::RetireClaim { claim: 14 });
    assert_eq!(active_claims(&store, 21).len(), 1);
    assert_eq!(active_claims(&store, 21)[0].claim, 15);
    store = push_op(log, store, 22, Op::RetireNode { node: 5 });
    assert_eq!(active_nodes(&store).len(), 1);
    assert_eq!(active_nodes(&store)[0].node, 12);
}

#[test]
fn non_ascii_kind_roundtrip() {
    let (mut log, store) = start_log(1);
    let store = push_op(
        &mut log,
        store,
        2,
        Op::AddKind {
            kind: "cafe".to_string(),
        },
    );
    assert_eq!(kinds_of(&store), vec!["cafe".to_string()]);
    let _ = assert_replay_ok(&log);
}

fn retired_kind_store() -> Store {
    let (mut log, mut store) = start_log(1);
    store = push_op(
        &mut log,
        store,
        2,
        Op::AddKind {
            kind: "n".to_string(),
        },
    );
    store = push_op(
        &mut log,
        store,
        3,
        Op::AddKind {
            kind: "e".to_string(),
        },
    );
    store = push_op(&mut log, store, 4, create_node("n", None));
    store = push_op(&mut log, store, 5, create_node("n", None));
    store = push_op(
        &mut log,
        store,
        6,
        Op::CreateEdge {
            src: 4,
            dst: 5,
            kind: "e".to_string(),
        },
    );
    push_op(
        &mut log,
        store,
        7,
        Op::RetireKind {
            kind: "n".to_string(),
        },
    )
}

#[test]
fn create_edge_and_kind_inactive_coverage() {
    let (mut log, mut store) = seeded_graph(8);
    store = push_op(&mut log, store, 10, Op::RetireNode { node: 4 });
    assert_eq!(
        check(
            &store,
            11,
            &Op::CreateEdge {
                src: 4,
                dst: 5,
                kind: "e".to_string()
            }
        ),
        Some(Reject::EndpointRetired)
    );
    assert_eq!(
        check(
            &store,
            11,
            &Op::CreateEdge {
                src: 99,
                dst: 5,
                kind: "e".to_string()
            }
        ),
        Some(Reject::EndpointUnknown)
    );
    let (mut log2, mut store2) = seeded_graph(9);
    store2 = push_op(&mut log2, store2, 10, Op::RetireNode { node: 5 });
    assert_eq!(
        check(
            &store2,
            11,
            &Op::LabelEdge {
                edge: 6,
                kind: "e".to_string()
            }
        ),
        Some(Reject::EndpointRetired)
    );
    let retired = retired_kind_store();
    assert_eq!(
        check(&retired, 8, &create_node("n", None)),
        Some(Reject::KindInactive)
    );
    assert_eq!(
        check(
            &retired,
            8,
            &Op::SetNodeKind {
                node: 4,
                kind: "n".to_string(),
                value: None
            }
        ),
        Some(Reject::KindInactive)
    );
}

#[test]
fn node_held_retired_and_cross_node() {
    let (mut log, mut store) = seeded_graph(10);
    store = push_op(
        &mut log,
        store,
        10,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: 40,
        },
    );
    let claim = store.last_id();
    assert_eq!(
        check(
            &store,
            11,
            &Op::AcquireClaim {
                node: 5,
                holder: "other".to_string(),
                expires_at: 40
            }
        ),
        None
    );
    store = push_op(&mut log, store, 12, Op::RetireClaim { claim });
    assert_eq!(
        check(
            &store,
            13,
            &Op::AcquireClaim {
                node: 4,
                holder: "again".to_string(),
                expires_at: 40
            }
        ),
        None
    );
}

fn assert_op_size_bounds(at_limit: Op, over: Op) {
    assert_eq!(op_size(&at_limit), MAX_PAYLOAD);
    assert_eq!(op_size(&over), MAX_PAYLOAD + 1);
    let store = genesis(0);
    assert_eq!(check(&store, 1, &over), Some(Reject::TooLarge));
}

#[test]
fn op_size_and_too_large_precedence() {
    let label_kind = "a".repeat(MAX_PAYLOAD - 14);
    assert_op_size_bounds(
        Op::SetNodeKind {
            node: 1,
            kind: label_kind.clone(),
            value: None,
        },
        Op::SetNodeKind {
            node: 1,
            kind: format!("{label_kind}a"),
            value: None,
        },
    );
    let edge_kind = "a".repeat(MAX_PAYLOAD - 21);
    assert_op_size_bounds(
        Op::CreateEdge {
            src: 1,
            dst: 2,
            kind: edge_kind.clone(),
        },
        Op::CreateEdge {
            src: 1,
            dst: 2,
            kind: format!("{edge_kind}a"),
        },
    );
    let holder = "a".repeat(MAX_PAYLOAD - 21);
    assert_op_size_bounds(
        Op::AcquireClaim {
            node: 1,
            holder: holder.clone(),
            expires_at: 2,
        },
        Op::AcquireClaim {
            node: 1,
            holder: format!("{holder}a"),
            expires_at: 2,
        },
    );
    let exhausted = Store::with_last(MAX_EVENT_ID, 10);
    let over = Op::AddKind {
        kind: "a".repeat(MAX_PAYLOAD - 4),
    };
    assert_eq!(op_size(&over), MAX_PAYLOAD + 1);
    assert_eq!(check(&exhausted, 9, &over), Some(Reject::TooLarge));
}

#[test]
fn remaining_precedence_pairs() {
    let (mut log, mut store) = seeded_graph(11);
    store = push_op(
        &mut log,
        store,
        10,
        Op::AcquireClaim {
            node: 4,
            holder: "h".to_string(),
            expires_at: 20,
        },
    );
    let claim = store.last_id();
    store = push_op(&mut log, store, 11, Op::RetireNode { node: 4 });
    assert_eq!(
        check(
            &store,
            20,
            &Op::TransferClaim {
                old: claim,
                holder: "n".to_string(),
                expires_at: 30
            }
        ),
        Some(Reject::TransferNodeRetired)
    );
    store = push_op(&mut log, store, 12, Op::RetireClaim { claim });
    assert_eq!(
        check(
            &store,
            21,
            &Op::TransferClaim {
                old: claim,
                holder: "n".to_string(),
                expires_at: 30
            }
        ),
        Some(Reject::ClaimAlreadyRetired)
    );
    let (mut log2, mut store2) = seeded_graph(12);
    store2 = push_op(&mut log2, store2, 13, Op::RetireNode { node: 4 });
    assert_eq!(
        check(
            &store2,
            14,
            &Op::AcquireClaim {
                node: 4,
                holder: "h".to_string(),
                expires_at: 14
            }
        ),
        Some(Reject::ClaimNodeRetired)
    );
    store2 = push_op(&mut log2, store2, 15, Op::RetireEdge { edge: 6 });
    store2 = push_op(&mut log2, store2, 16, Op::RetireNode { node: 5 });
    assert_eq!(
        check(
            &store2,
            17,
            &Op::LabelEdge {
                edge: 6,
                kind: "e".to_string()
            }
        ),
        Some(Reject::EdgeRetired)
    );
}

#[test]
fn active_edges_hide_when_destination_retires_first() {
    let (mut log, mut store) = labeled_observer_store();
    store = expand_observer_store(&mut log, store);
    store = push_op(&mut log, store, 19, Op::RetireNode { node: 5 });
    let edges = active_edges(&store);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].edge, 13);
    assert_eq!(edges[0].src, 4);
    assert_eq!(edges[0].dst, 12);
    store = push_op(&mut log, store, 20, Op::RetireNode { node: 12 });
    assert!(active_edges(&store).is_empty());
    assert_eq!(active_nodes(&store).len(), 1);
    assert_eq!(active_nodes(&store)[0].node, 4);
}

#[test]
fn create_edge_destination_unknown_or_retired() {
    let (mut log, store) = seeded_graph(21);
    assert_eq!(
        check(
            &store,
            22,
            &Op::CreateEdge {
                src: 4,
                dst: 99,
                kind: "e".to_string()
            }
        ),
        Some(Reject::EndpointUnknown)
    );
    let store = push_op(&mut log, store, 22, Op::RetireNode { node: 5 });
    assert_eq!(
        check(
            &store,
            23,
            &Op::CreateEdge {
                src: 4,
                dst: 5,
                kind: "e".to_string()
            }
        ),
        Some(Reject::EndpointRetired)
    );
    assert_eq!(
        check(
            &store,
            23,
            &Op::LabelEdge {
                edge: 6,
                kind: "e".to_string()
            }
        ),
        Some(Reject::EndpointRetired)
    );
}

fn retired_edge_kind_store() -> Store {
    let (mut log, mut store) = start_log(1);
    store = push_op(
        &mut log,
        store,
        2,
        Op::AddKind {
            kind: "n".to_string(),
        },
    );
    store = push_op(
        &mut log,
        store,
        3,
        Op::AddKind {
            kind: "e".to_string(),
        },
    );
    store = push_op(&mut log, store, 4, create_node("n", None));
    store = push_op(&mut log, store, 5, create_node("n", None));
    store = push_op(
        &mut log,
        store,
        6,
        Op::CreateEdge {
            src: 4,
            dst: 5,
            kind: "e".to_string(),
        },
    );
    push_op(
        &mut log,
        store,
        7,
        Op::RetireKind {
            kind: "e".to_string(),
        },
    )
}

#[test]
fn retired_edge_kind_is_inactive_on_create_and_label() {
    let retired = retired_edge_kind_store();
    assert_eq!(
        check(
            &retired,
            8,
            &Op::CreateEdge {
                src: 4,
                dst: 5,
                kind: "e".to_string()
            }
        ),
        Some(Reject::KindInactive)
    );
    assert_eq!(
        check(
            &retired,
            8,
            &Op::LabelEdge {
                edge: 6,
                kind: "e".to_string()
            }
        ),
        Some(Reject::KindInactive)
    );
}

#[test]
fn remaining_op_size_bounds_and_empty_transfer_holder() {
    let create_kind = "a".repeat(MAX_PAYLOAD - 12);
    assert_op_size_bounds(
        Op::CreateNode {
            key: None,
            kind: "n".to_string(),
            value: Some(create_kind.clone()),
        },
        Op::CreateNode {
            key: None,
            kind: "n".to_string(),
            value: Some(format!("{create_kind}a")),
        },
    );
    let label_edge_kind = "a".repeat(MAX_PAYLOAD - 13);
    assert_op_size_bounds(
        Op::LabelEdge {
            edge: 1,
            kind: label_edge_kind.clone(),
        },
        Op::LabelEdge {
            edge: 1,
            kind: format!("{label_edge_kind}a"),
        },
    );
    let transfer_holder = "a".repeat(MAX_PAYLOAD - 21);
    assert_op_size_bounds(
        Op::TransferClaim {
            old: 1,
            holder: transfer_holder.clone(),
            expires_at: 2,
        },
        Op::TransferClaim {
            old: 1,
            holder: format!("{transfer_holder}a"),
            expires_at: 2,
        },
    );
    let empty = Op::TransferClaim {
        old: 1,
        holder: String::new(),
        expires_at: 2,
    };
    let encoded = encode_record(&Record::Op(empty.clone()));
    assert_eq!(decode_record(&encoded), Some(Record::Op(empty)));
}

#[test]
fn reserved_key_and_zero_kinds() {
    let (mut log, mut store) = start_log(1);
    store = push_op(
        &mut log,
        store,
        2,
        Op::AddKind {
            kind: "n".to_string(),
        },
    );
    store = push_op(
        &mut log,
        store,
        3,
        Op::CreateNode {
            key: Some("alpha".to_string()),
            kind: "n".to_string(),
            value: Some("one".to_string()),
        },
    );
    assert_eq!(node_by_key(&store, "alpha").map(|view| view.node), Some(3));
    store = push_op(
        &mut log,
        store,
        4,
        Op::UnsetNodeKind {
            node: 3,
            kind: "n".to_string(),
        },
    );
    assert!(active_nodes(&store)[0].kinds.is_empty());
    store = push_op(&mut log, store, 5, Op::RetireNode { node: 3 });
    assert!(node_by_key(&store, "alpha").is_none());
    assert_eq!(
        check(
            &store,
            6,
            &Op::CreateNode {
                key: Some("alpha".to_string()),
                kind: "n".to_string(),
                value: None
            }
        ),
        Some(Reject::KeyWasRetired)
    );
    let _ = assert_replay_ok(&log);
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn lean_on_path() -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        let candidate = dir.join(exe_name("lean"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn require_lean() -> bool {
    env::var("FLYGRAPH_REQUIRE_LEAN").ok().as_deref() == Some("1")
}

fn fnv64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn push_chunk(bytes: &mut Vec<u8>, label: &[u8], payload: &[u8]) {
    bytes.extend_from_slice(label);
    bytes.push(0);
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes.push(0xff);
}

fn cache_key(lean: &Path) -> String {
    let mut bytes = Vec::new();
    push_chunk(&mut bytes, b"flag", b"--version");
    push_chunk(&mut bytes, b"flag", b"--root");
    push_chunk(&mut bytes, b"flag", b"-o");
    push_chunk(&mut bytes, b"flag", b"-c");
    push_chunk(&mut bytes, b"flag", b"LEAN_PATH");
    push_chunk(&mut bytes, b"flag", b"leanc");
    if let Ok(out) = Command::new(lean).arg("--version").output() {
        push_chunk(&mut bytes, b"lean-stdout", &out.stdout);
        push_chunk(&mut bytes, b"lean-stderr", &out.stderr);
    } else {
        panic!("lean version");
    }
    let lean_dir = workspace_root().join("spec/lean");
    for name in [
        "Frame.lean",
        "R1Rules.lean",
        "R2Facts.lean",
        "R3Codec.lean",
        "R4Replay.lean",
        "R7Header.lean",
        "Observers.lean",
        "R8Trace.lean",
    ] {
        match fs::read(lean_dir.join(name)) {
            Ok(content) => push_chunk(&mut bytes, name.as_bytes(), &content),
            Err(_) => panic!("lean source"),
        }
    }
    format!("{:016x}", fnv64(&bytes))
}

fn cache_dir(key: &str) -> PathBuf {
    workspace_root().join("target").join("r8trace").join(key)
}

fn lean_root() -> PathBuf {
    workspace_root().join("spec/lean")
}

fn compile_module(lean: &Path, cache: &Path, module: &str) -> Result<(), String> {
    let root = lean_root();
    let src = root.join(format!("{module}.lean"));
    let olean = cache.join(format!("{module}.olean"));
    let status = Command::new(lean)
        .current_dir(&root)
        .env("LEAN_PATH", cache)
        .arg("--root")
        .arg(&root)
        .arg("-o")
        .arg(&olean)
        .arg(&src)
        .status()
        .map_err(|err| err.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("lean {module}"))
    }
}

fn compile_c(lean: &Path, cache: &Path, module: &str) -> Result<PathBuf, String> {
    let root = lean_root();
    let src = root.join(format!("{module}.lean"));
    let cfile = cache.join(format!("{module}.c"));
    let status = Command::new(lean)
        .current_dir(&root)
        .env("LEAN_PATH", cache)
        .arg("--root")
        .arg(&root)
        .arg("-c")
        .arg(&cfile)
        .arg(&src)
        .status()
        .map_err(|err| err.to_string())?;
    if status.success() {
        Ok(cfile)
    } else {
        Err(format!("lean -c {module}"))
    }
}

fn link_binary(cache: &Path, objects: &[PathBuf], dest: &Path) -> Result<(), String> {
    let leanc = lean_prefix_bin("leanc")?;
    let tmp = cache.join(format!("r8trace.{}.tmp", std::process::id()));
    let mut cmd = Command::new(leanc);
    cmd.arg("-o").arg(&tmp);
    for object in objects {
        cmd.arg(object);
    }
    let status = cmd.status().map_err(|err| err.to_string())?;
    if !status.success() {
        return Err("leanc".to_string());
    }
    fs::rename(&tmp, dest).map_err(|err| err.to_string())?;
    Ok(())
}

fn lean_prefix_bin(name: &str) -> Result<PathBuf, String> {
    if let Some(lean) = lean_on_path()
        && let Some(dir) = lean.parent()
    {
        let candidate = dir.join(exe_name(name));
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(name.to_string())
}

fn build_r8trace(lean: &Path) -> Result<PathBuf, String> {
    let key = cache_key(lean);
    let cache = cache_dir(&key);
    fs::create_dir_all(&cache).map_err(|err| err.to_string())?;
    let lock_path = cache.join("lock");
    let lock = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|err| err.to_string())?;
    lock.lock().map_err(|err| err.to_string())?;
    let binary = cache.join(exe_name("r8trace"));
    if binary.is_file() {
        return Ok(binary);
    }
    for module in [
        "Frame",
        "R1Rules",
        "R2Facts",
        "R3Codec",
        "R4Replay",
        "R7Header",
        "Observers",
        "R8Trace",
    ] {
        compile_module(lean, &cache, module)?;
    }
    let mut objects = Vec::new();
    for module in [
        "Frame",
        "R1Rules",
        "R2Facts",
        "R3Codec",
        "R4Replay",
        "R7Header",
        "Observers",
        "R8Trace",
    ] {
        objects.push(compile_c(lean, &cache, module)?);
    }
    link_binary(&cache, &objects, &binary)?;
    Ok(binary)
}

fn lean_version_ok(lean: &Path) -> bool {
    match Command::new(lean).arg("--version").output() {
        Ok(out) => String::from_utf8_lossy(&out.stdout).contains("version 4.37.1,"),
        Err(_) => false,
    }
}

fn r8trace_bin() -> Option<PathBuf> {
    static BIN: OnceLock<Option<PathBuf>> = OnceLock::new();
    BIN.get_or_init(|| match lean_on_path() {
        Some(lean) => {
            if require_lean() && !lean_version_ok(&lean) {
                panic!("lean version");
            }
            match build_r8trace(&lean) {
                Ok(path) => Some(path),
                Err(err) => panic!("{err}"),
            }
        }
        None => {
            if require_lean() {
                panic!("lean");
            }
            None
        }
    })
    .clone()
}

fn render_trace_input(logs: &[Vec<LogEvent>]) -> String {
    let mut out = format!("{}\n", logs.len());
    for log in logs {
        out.push_str(&format!("{}\n", log.len()));
        for event in log {
            out.push_str(&format!(
                "{} {} {}\n",
                event.seq,
                event.timestamp,
                bytes_hex(&event.payload)
            ));
        }
    }
    out
}

static TRACE_INPUT_ID: AtomicU64 = AtomicU64::new(0);

fn run_r8trace(bin: &Path, input: &str) -> (i32, String) {
    let id = TRACE_INPUT_ID.fetch_add(1, Ordering::Relaxed);
    let path = env::temp_dir().join(format!(
        "flygraph-r8trace-{}-{}.txt",
        std::process::id(),
        id
    ));
    let mut file = match File::create(&path) {
        Ok(file) => file,
        Err(_) => panic!("temp"),
    };
    if file.write_all(input.as_bytes()).is_err() {
        panic!("write");
    }
    let output = Command::new(bin).arg(&path).output();
    if fs::remove_file(&path).is_err() {
        panic!("remove");
    }
    match output {
        Ok(out) => (
            out.status.code().unwrap_or(1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        ),
        Err(_) => (1, String::new()),
    }
}

fn oracle_render_logs(logs: &[Vec<LogEvent>]) -> String {
    let mut lines = Vec::new();
    for log in logs {
        lines.extend(render_outcome(&replay(log)));
    }
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

fn trace_cases() -> usize {
    let parsed = match env::var("FLYGRAPH_TRACE_CASES") {
        Ok(value) => value.parse::<usize>().unwrap_or(1000),
        Err(_) => 1000,
    };
    if parsed < 1000 { 1000 } else { parsed }
}

fn collect_diff_logs(count: usize) -> Vec<Vec<LogEvent>> {
    let mut logs = Vec::new();
    let mut kind = 0;
    while kind < 12 {
        logs.push(accepted_op(kind, kind));
        kind += 1;
    }
    kind = 0;
    while kind < 26 {
        logs.push(reject_log(kind, kind).0);
        kind += 1;
    }
    kind = 0;
    while kind < 4 {
        logs.push(fault_log(kind, kind).0);
        kind += 1;
    }
    let mut rng = Rng::new(12345);
    while logs.len() < count {
        if logs.len() % 3 == 0 {
            logs.push(mixed_log(&mut rng));
        } else {
            logs.push(random_valid_log(&mut rng));
        }
    }
    logs
}

#[test]
fn r8trace_differential_when_lean_present() {
    let Some(bin) = r8trace_bin() else {
        return;
    };
    let logs = collect_diff_logs(trace_cases());
    assert!(logs.len() >= 1000);
    let input = render_trace_input(&logs);
    let (code, stdout) = run_r8trace(&bin, &input);
    assert_eq!(code, 0);
    assert_eq!(stdout, oracle_render_logs(&logs));
}

fn run_raw(bin: &Path, input: &str) -> i32 {
    run_r8trace(bin, input).0
}

fn check_overflow_inputs(bin: &Path) {
    assert_ne!(run_raw(bin, "1\n1\n18446744073709551616 0 10\n"), 0);
    assert_ne!(run_raw(bin, "1\n1\n1 9223372036854775808 10\n"), 0);
    assert_ne!(run_raw(bin, "1\n1\n1 -9223372036854775809 10\n"), 0);
}

fn payload_log(len: usize) -> Vec<LogEvent> {
    vec![
        genesis_event(0),
        LogEvent {
            seq: 2,
            timestamp: 1,
            payload: vec![0xAA; len],
        },
    ]
}

fn check_payload_bounds(bin: &Path) {
    let ok_input = format!("1\n2\n1 0 10\n2 1 {}\n", "aa".repeat(LEAN_PAYLOAD_CEILING));
    let (code, stdout) = run_r8trace(bin, &ok_input);
    assert_eq!(code, 0);
    assert_eq!(
        stdout,
        oracle_render_logs(&[payload_log(LEAN_PAYLOAD_CEILING)])
    );
    let over_input = format!(
        "1\n2\n1 0 10\n2 1 {}\n",
        "aa".repeat(LEAN_PAYLOAD_CEILING + 1)
    );
    assert_ne!(run_raw(bin, &over_input), 0);
    let huge_input = format!("1\n2\n1 0 10\n2 1 {}\n", "aa".repeat(MAX_PAYLOAD + 1));
    let (huge_code, huge_out) = run_r8trace(bin, &huge_input);
    assert_eq!(huge_code, 0);
    assert_eq!(
        huge_out,
        oracle_render_logs(&[payload_log(MAX_PAYLOAD + 1)])
    );
}

#[test]
fn r8trace_boundary_checks_when_lean_present() {
    let Some(bin) = r8trace_bin() else {
        return;
    };
    check_overflow_inputs(&bin);
    check_payload_bounds(&bin);
    assert_ne!(run_raw(&bin, "nope\n"), 0);
    assert_ne!(run_raw(&bin, "1\n1\n1 0 10\nextra\n"), 0);
}

#[test]
fn lean_required_flag_without_hiding_oracle() {
    if require_lean() {
        assert!(r8trace_bin().is_some());
    }
    let outcome: Outcome = replay(&[genesis_event(0)]);
    assert!(outcome.fault.is_none());
}
