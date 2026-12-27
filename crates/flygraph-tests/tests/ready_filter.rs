use flygraph_core::{
    ClaimId, EdgeId, EntityType, EventId, NodeId, Op, State, as_of, entity_type, genesis, ready,
    ready_filtered, step,
};

fn apply(state: State, op: Op) -> State {
    match step(&state, 2, &op) {
        Ok(next) => next,
        Err(_) => panic!("step"),
    }
}

fn ids(nodes: &[flygraph_core::NodeView]) -> Vec<u64> {
    nodes.iter().map(|view| view.node.get()).collect()
}

fn seed_kinds(state: State) -> State {
    let state = apply(
        state,
        Op::AddKind {
            kind: "task".to_string(),
        },
    );
    let state = apply(
        state,
        Op::AddKind {
            kind: "note".to_string(),
        },
    );
    apply(
        state,
        Op::AddKind {
            kind: "depends_on".to_string(),
        },
    )
}

fn seed_chain() -> State {
    let mut state = seed_kinds(genesis(1));
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "note".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateEdge {
            src: NodeId::new(6),
            dst: NodeId::new(5),
            kind: "depends_on".to_string(),
        },
    );
    apply(
        state,
        Op::CreateEdge {
            src: NodeId::new(7),
            dst: NodeId::new(6),
            kind: "depends_on".to_string(),
        },
    )
}

#[test]
fn empty_filters_match_ready() {
    let state = seed_chain();
    assert_eq!(ids(&ready(&state, 10)), vec![5, 6, 7]);
    assert_eq!(
        ids(&ready_filtered(&state, 10, &[], &[], &[], &[], &[])),
        vec![5]
    );
    assert_eq!(
        ids(&ready_filtered(
            &state,
            10,
            &[],
            &["task", "note"],
            &[],
            &[],
            &[]
        )),
        Vec::<u64>::new()
    );
}

#[test]
fn depends_on_blocks_chain_until_blocker_clears() {
    let state = seed_chain();
    assert_eq!(
        ids(&ready_filtered(
            &state,
            10,
            &["depends_on"],
            &[],
            &[],
            &[],
            &[]
        )),
        vec![5]
    );
    let retired_node = apply(
        state.clone(),
        Op::RetireNode {
            node: NodeId::new(5),
        },
    );
    assert_eq!(
        ids(&ready_filtered(
            &retired_node,
            10,
            &["depends_on"],
            &[],
            &[],
            &[],
            &[]
        )),
        vec![6]
    );
    let retired_edge = apply(
        state,
        Op::RetireEdge {
            edge: EdgeId::new(8),
        },
    );
    assert_eq!(
        ids(&ready_filtered(
            &retired_edge,
            10,
            &["depends_on"],
            &[],
            &[],
            &[],
            &[]
        )),
        vec![5, 6]
    );
}

#[test]
fn multiple_depends_on_kinds_block() {
    let mut state = seed_kinds(genesis(1));
    state = apply(
        state,
        Op::AddKind {
            kind: "waits_for".to_string(),
        },
    );
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateEdge {
            src: NodeId::new(7),
            dst: NodeId::new(6),
            kind: "waits_for".to_string(),
        },
    );
    assert_eq!(
        ids(&ready_filtered(
            &state,
            10,
            &["depends_on"],
            &[],
            &[],
            &[],
            &[]
        )),
        vec![6, 7]
    );
    assert_eq!(
        ids(&ready_filtered(
            &state,
            10,
            &["depends_on", "waits_for"],
            &[],
            &[],
            &[],
            &[]
        )),
        vec![6]
    );
}

#[test]
fn self_loop_and_cycle_block() {
    let mut state = seed_kinds(genesis(1));
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    let looped = apply(
        state.clone(),
        Op::CreateEdge {
            src: NodeId::new(5),
            dst: NodeId::new(5),
            kind: "depends_on".to_string(),
        },
    );
    assert_eq!(
        ids(&ready_filtered(
            &looped,
            10,
            &["depends_on"],
            &[],
            &[],
            &[],
            &[]
        )),
        vec![6]
    );
    state = apply(
        state,
        Op::CreateEdge {
            src: NodeId::new(5),
            dst: NodeId::new(6),
            kind: "depends_on".to_string(),
        },
    );
    state = apply(
        state,
        Op::CreateEdge {
            src: NodeId::new(6),
            dst: NodeId::new(5),
            kind: "depends_on".to_string(),
        },
    );
    assert!(ready_filtered(&state, 10, &["depends_on"], &[], &[], &[], &[]).is_empty());
}

#[test]
fn held_claim_and_blocker_and_kind_filters() {
    let mut state = seed_chain();
    state = apply(
        state,
        Op::AcquireClaim {
            node: NodeId::new(5),
            holder: "h".to_string(),
            expires_at: 50,
        },
    );
    assert_eq!(
        ids(&ready_filtered(
            &state,
            10,
            &["depends_on"],
            &[],
            &[],
            &[],
            &[]
        )),
        Vec::<u64>::new()
    );
    assert_eq!(
        ids(&ready_filtered(
            &state,
            10,
            &[],
            &["task"],
            &[],
            &["task"],
            &[]
        )),
        Vec::<u64>::new()
    );
    assert_eq!(
        ids(&ready_filtered(
            &state,
            10,
            &[],
            &["task"],
            &[],
            &[],
            &["note"]
        )),
        Vec::<u64>::new()
    );
    assert_eq!(ids(&ready(&state, 10)), vec![6, 7]);
}

#[test]
fn as_of_ready_filtered_is_historical() {
    let live = seed_chain();
    let before_edges = as_of(&live, 7);
    assert_eq!(
        ids(&ready_filtered(
            &before_edges,
            10,
            &["depends_on"],
            &[],
            &[],
            &[],
            &[]
        )),
        vec![5, 6, 7]
    );
    let after_first = as_of(&live, 8);
    assert_eq!(
        ids(&ready_filtered(
            &after_first,
            10,
            &["depends_on"],
            &[],
            &[],
            &[],
            &[]
        )),
        vec![5, 7]
    );
}

fn live_typed_state() -> State {
    let mut state = genesis(1);
    state = apply(
        state,
        Op::AddKind {
            kind: "task".to_string(),
        },
    );
    state = apply(
        state,
        Op::AddKind {
            kind: "depends_on".to_string(),
        },
    );
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateEdge {
            src: NodeId::new(4),
            dst: NodeId::new(5),
            kind: "depends_on".to_string(),
        },
    );
    apply(
        state,
        Op::AcquireClaim {
            node: NodeId::new(4),
            holder: "h".to_string(),
            expires_at: 50,
        },
    )
}

fn retired_typed_state(state: State) -> State {
    let state = apply(
        state,
        Op::RetireClaim {
            claim: ClaimId::new(7),
        },
    );
    let state = apply(
        state,
        Op::RetireEdge {
            edge: EdgeId::new(6),
        },
    );
    let state = apply(
        state,
        Op::RetireNode {
            node: NodeId::new(4),
        },
    );
    apply(
        state,
        Op::RetireKind {
            kind: "task".to_string(),
        },
    )
}

fn assert_type(state: &State, id: u64, want: Option<EntityType>) {
    let got = entity_type(state, EventId::new(id));
    match want {
        Some(expected) => assert_eq!(got, expected),
        None => assert_eq!(got, EntityType::Unknown),
    }
}

#[test]
fn entity_type_covers_live_classes_and_missing() {
    let genesis_state = genesis(1);
    assert_type(&genesis_state, 1, Some(EntityType::Genesis));
    assert_eq!(
        genesis_state.entity_type(EventId::new(1)),
        EntityType::Genesis
    );
    assert_type(&genesis_state, 99, None);
    let live = live_typed_state();
    assert_type(&live, 2, Some(EntityType::Vocab));
    assert_type(&live, 4, Some(EntityType::Node));
    assert_type(&live, 6, Some(EntityType::Edge));
    assert_type(&live, 7, Some(EntityType::Claim));
}

#[test]
fn entity_type_covers_retired_classes_and_as_of() {
    let retired = retired_typed_state(live_typed_state());
    assert_type(&retired, 7, Some(EntityType::RetiredClaim));
    assert_type(&retired, 6, Some(EntityType::RetiredEdge));
    assert_type(&retired, 4, Some(EntityType::RetiredNode));
    assert_type(&retired, 2, Some(EntityType::RetiredVocab));
    assert_type(&retired, 8, Some(EntityType::Event));
    assert_type(&retired, 9, Some(EntityType::Event));
    assert_type(&retired, 10, Some(EntityType::Event));
    assert_type(&retired, 11, Some(EntityType::Event));
    assert_type(&retired, 2, Some(EntityType::RetiredVocab));
    let past = as_of(&retired, 4);
    assert_type(&past, 4, Some(EntityType::Node));
    assert_type(&past, 6, None);
}

#[test]
fn done_kind_excludes_nodes_that_carry_it() {
    let mut state = seed_kinds(genesis(1));
    state = apply(
        state,
        Op::AddKind {
            kind: "done".to_string(),
        },
    );
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    state = apply(
        state,
        Op::CreateEdge {
            src: NodeId::new(6),
            dst: NodeId::new(7),
            kind: "depends_on".to_string(),
        },
    );
    state = apply(
        state,
        Op::SetNodeKind {
            node: NodeId::new(7),
            kind: "done".to_string(),
            value: None,
        },
    );
    assert_eq!(
        ids(&ready_filtered(
            &state,
            10,
            &["depends_on"],
            &["done"],
            &[],
            &[],
            &[]
        )),
        vec![6]
    );
    assert_eq!(
        ids(&ready_filtered(
            &state,
            10,
            &["depends_on"],
            &[],
            &[],
            &[],
            &[]
        )),
        vec![7]
    );
}

#[test]
fn label_event_ids_are_events() {
    let live = live_typed_state();
    let labeled = apply(
        live,
        Op::SetNodeKind {
            node: NodeId::new(4),
            kind: "task".to_string(),
            value: None,
        },
    );
    assert_type(&labeled, 8, Some(EntityType::Event));
    assert_type(&labeled, 4, Some(EntityType::Node));
}
