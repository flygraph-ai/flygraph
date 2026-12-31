use flygraph_core::{
    EventId, FixedClock, Graph, NodeId, Op, State, as_of, genesis, list_edges, list_nodes,
    ready_filtered, step, unclaimed_filtered, unknown_kinds,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "flygraph-unknown-kinds-{}-{}",
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&path);
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn apply(state: State, op: Op) -> State {
    match step(&state, 2, &op) {
        Ok(next) => next,
        Err(_) => panic!("step"),
    }
}

fn ids(nodes: &[flygraph_core::NodeView]) -> Vec<u64> {
    nodes.iter().map(|view| view.node.get()).collect()
}

fn seed() -> State {
    let state = apply(
        genesis(1),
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
    let state = apply(
        state,
        Op::AddKind {
            kind: "depends_on".to_string(),
        },
    );
    let state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "task".to_string(),
            value: None,
        },
    );
    let state = apply(
        state,
        Op::CreateNode {
            key: None,
            kind: "note".to_string(),
            value: None,
        },
    );
    apply(
        state,
        Op::CreateEdge {
            src: NodeId::new(5),
            dst: NodeId::new(6),
            kind: "depends_on".to_string(),
        },
    )
}

#[test]
fn unknown_kinds_are_sorted_unique_and_skip_registered() {
    let state = seed();
    let unknown = unknown_kinds(&state, &["zeta", "task", "alpha", "zeta", "note"]);
    assert_eq!(unknown, vec!["alpha".to_string(), "zeta".to_string()]);
}

#[test]
fn retired_kinds_are_known() {
    let state = apply(
        seed(),
        Op::RetireKind {
            kind: "note".to_string(),
        },
    );
    assert!(unknown_kinds(&state, &["note"]).is_empty());
    assert_eq!(
        unknown_kinds(&state, &["missing"]),
        vec!["missing".to_string()]
    );
}

#[test]
fn as_of_hides_later_vocab() {
    let state = seed();
    let before_note = as_of(&state, 2);
    assert_eq!(
        unknown_kinds(&before_note, &["task", "note"]),
        vec!["note".to_string()]
    );
    assert!(unknown_kinds(&state, &["task", "note"]).is_empty());
}

#[test]
fn shared_kind_predicate_filters_list_ready_and_unclaimed() {
    let state = seed();
    let listed = list_nodes(&state, &["task", "note"], &["note"]);
    assert_eq!(ids(&listed), vec![5]);
    let ready_nodes = ready_filtered(&state, 2, &[], &["note"], &[], &["task", "note"], &["note"]);
    assert_eq!(ids(&ready_nodes), vec![5]);
    let unclaimed = unclaimed_filtered(&state, 2, &["note"], &[]);
    assert_eq!(ids(&unclaimed), vec![6]);
    let excluded = unclaimed_filtered(&state, 2, &[], &["task"]);
    assert_eq!(ids(&excluded), vec![6]);
    let edges = list_edges(&state, &["depends_on"]);
    assert_eq!(edges.len(), 1);
    assert!(list_edges(&state, &["missing"]).is_empty());
}

fn open_graph(dir: &Path) -> Graph {
    match Graph::create_with_clock(dir, FixedClock::new(10)) {
        Ok(graph) => graph,
        Err(_) => panic!("create"),
    }
}

fn write_kind(graph: &mut Graph, kind: &str) {
    if graph
        .write(Op::AddKind {
            kind: kind.to_string(),
        })
        .is_err()
    {
        panic!("add kind");
    }
}

fn expect_unknown(graph: &Graph, names: &[&str], as_of: Option<EventId>, want: &[&str]) {
    match graph.unknown_kinds(names, as_of) {
        Ok(unknown) => {
            let got: Vec<&str> = unknown.iter().map(String::as_str).collect();
            assert_eq!(got, want);
        }
        Err(_) => panic!("unknown kinds"),
    }
}

#[test]
fn graph_unknown_kinds_honors_as_of() {
    let temp = TempDir::new();
    let mut graph = open_graph(temp.path());
    write_kind(&mut graph, "task");
    write_kind(&mut graph, "note");
    expect_unknown(&graph, &["note", "ghost"], None, &["ghost"]);
    expect_unknown(&graph, &["note"], Some(EventId::new(2)), &["note"]);
    if graph
        .write(Op::RetireKind {
            kind: "note".to_string(),
        })
        .is_err()
    {
        panic!("retire");
    }
    expect_unknown(&graph, &["note"], None, &[]);
    assert_eq!(graph.list_nodes(&["task"], &[]).len(), 0);
    assert_eq!(graph.unclaimed_filtered(10, &["task"], &[]).len(), 0);
    assert_eq!(graph.list_edges(&["depends_on"]).len(), 0);
}
