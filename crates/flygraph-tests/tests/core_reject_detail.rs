use flygraph_core::{
    CoreError, EdgeId, FixedClock, Graph, NodeId, Op, Reject, RejectDetail, reject_detail,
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
            "flygraph-core-reject-{}-{}",
            std::process::id(),
            id
        ));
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

fn open_graph(dir: &Path) -> Graph {
    match Graph::create_with_clock(dir, FixedClock::new(10)) {
        Ok(graph) => graph,
        Err(_) => panic!("create graph"),
    }
}

fn write_ok(graph: &mut Graph, op: Op) {
    if graph.write(op).is_err() {
        panic!("write");
    }
}

fn write_err(graph: &mut Graph, op: Op) -> CoreError {
    match graph.write(op) {
        Err(error) => error,
        Ok(_) => panic!("expected reject"),
    }
}

fn batch_err(graph: &mut Graph, ops: &[Op]) -> CoreError {
    match graph.write_batch(ops) {
        Err(error) => error,
        Ok(_) => panic!("expected batch reject"),
    }
}

fn check_err(graph: &Graph, op: &Op) -> CoreError {
    match graph.check(op, 10) {
        Err(error) => error,
        Ok(()) => panic!("expected check reject"),
    }
}

fn assert_kind(error: &CoreError, reject: Reject, name: &str) {
    assert_eq!(error.code(), reject.as_str());
    assert_eq!(error.reject_kind_name(), Some(name));
    assert_eq!(error.reject_key(), None);
    match error {
        CoreError::Rejected {
            reject: got,
            detail: Some(RejectDetail::KindName(got_name)),
        } => {
            assert_eq!(*got, reject);
            assert_eq!(got_name, name);
        }
        other => panic!("kind detail {other:?}"),
    }
}

fn assert_key(error: &CoreError, reject: Reject, key: &str) {
    assert_eq!(error.code(), reject.as_str());
    assert_eq!(error.reject_key(), Some(key));
    assert_eq!(error.reject_kind_name(), None);
    match error {
        CoreError::Rejected {
            reject: got,
            detail: Some(RejectDetail::Key(got_key)),
        } => {
            assert_eq!(*got, reject);
            assert_eq!(got_key, key);
        }
        other => panic!("key detail {other:?}"),
    }
}

fn seed_task(graph: &mut Graph) -> NodeId {
    write_ok(
        graph,
        Op::AddKind {
            kind: "task".to_string(),
        },
    );
    write_ok(
        graph,
        Op::AddKind {
            kind: "depends".to_string(),
        },
    );
    match graph.write(Op::CreateNode {
        key: None,
        kind: "task".to_string(),
        value: None,
    }) {
        Ok(id) => NodeId::new(id.get()),
        Err(_) => panic!("create"),
    }
}

#[test]
fn reject_detail_maps_kind_and_key_names() {
    assert_eq!(
        reject_detail(
            &Op::CreateNode {
                key: None,
                kind: "status".to_string(),
                value: None,
            },
            Reject::KindInactive
        ),
        Some(RejectDetail::KindName("status".to_string()))
    );
    assert_eq!(
        reject_detail(
            &Op::AddKind {
                kind: "task".to_string(),
            },
            Reject::KindExists
        ),
        Some(RejectDetail::KindName("task".to_string()))
    );
    assert_eq!(
        reject_detail(
            &Op::CreateNode {
                key: Some("t/1".to_string()),
                kind: "task".to_string(),
                value: None,
            },
            Reject::KeyExists
        ),
        Some(RejectDetail::Key("t/1".to_string()))
    );
    assert_eq!(
        reject_detail(
            &Op::CreateNode {
                key: None,
                kind: "task".to_string(),
                value: None,
            },
            Reject::EmptyKey
        ),
        None
    );
}

#[test]
fn accessors_read_kind_name_and_key() {
    let kind = CoreError::Rejected {
        reject: Reject::KindInactive,
        detail: Some(RejectDetail::KindName("status".to_string())),
    };
    assert_eq!(kind.reject_kind_name(), Some("status"));
    assert_eq!(kind.reject_key(), None);
    let key = CoreError::BatchRejected {
        index: 0,
        reject: Reject::KeyExists,
        detail: Some(RejectDetail::Key("t/1".to_string())),
    };
    assert_eq!(key.reject_key(), Some("t/1"));
    assert_eq!(key.reject_kind_name(), None);
}

#[test]
fn kind_inactive_write_names_unregistered_and_retired_kinds() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    let node = seed_task(&mut graph);
    let dst = match graph.write(Op::CreateNode {
        key: None,
        kind: "task".to_string(),
        value: None,
    }) {
        Ok(id) => NodeId::new(id.get()),
        Err(_) => panic!("dst"),
    };
    assert_kind(
        &write_err(
            &mut graph,
            Op::CreateNode {
                key: None,
                kind: "status".to_string(),
                value: None,
            },
        ),
        Reject::KindInactive,
        "status",
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::SetNodeKind {
                node,
                kind: "status".to_string(),
                value: None,
            },
        ),
        Reject::KindInactive,
        "status",
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::CreateEdge {
                src: node,
                dst,
                kind: "blocks".to_string(),
            },
        ),
        Reject::KindInactive,
        "blocks",
    );
    let edge = match graph.write(Op::CreateEdge {
        src: node,
        dst,
        kind: "depends".to_string(),
    }) {
        Ok(id) => EdgeId::new(id.get()),
        Err(_) => panic!("edge"),
    };
    assert_kind(
        &write_err(
            &mut graph,
            Op::LabelEdge {
                edge,
                kind: "blocks".to_string(),
            },
        ),
        Reject::KindInactive,
        "blocks",
    );
    write_ok(
        &mut graph,
        Op::AddKind {
            kind: "gone".to_string(),
        },
    );
    write_ok(
        &mut graph,
        Op::RetireKind {
            kind: "gone".to_string(),
        },
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::CreateNode {
                key: None,
                kind: "gone".to_string(),
                value: None,
            },
        ),
        Reject::KindInactive,
        "gone",
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::SetNodeKind {
                node,
                kind: "gone".to_string(),
                value: None,
            },
        ),
        Reject::KindInactive,
        "gone",
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::CreateEdge {
                src: node,
                dst,
                kind: "gone".to_string(),
            },
        ),
        Reject::KindInactive,
        "gone",
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::LabelEdge {
                edge,
                kind: "gone".to_string(),
            },
        ),
        Reject::KindInactive,
        "gone",
    );
}

#[test]
fn kind_inactive_check_and_batch_keep_kind_name() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    let node = seed_task(&mut graph);
    let op = Op::CreateNode {
        key: None,
        kind: "status".to_string(),
        value: None,
    };
    assert_kind(&check_err(&graph, &op), Reject::KindInactive, "status");
    match batch_err(
        &mut graph,
        &[
            Op::CreateNode {
                key: None,
                kind: "task".to_string(),
                value: None,
            },
            Op::SetNodeKind {
                node,
                kind: "status".to_string(),
                value: None,
            },
        ],
    ) {
        CoreError::BatchRejected {
            index: 1,
            reject: Reject::KindInactive,
            detail: Some(RejectDetail::KindName(name)),
        } => assert_eq!(name, "status"),
        other => panic!("batch {other:?}"),
    }
}

#[test]
fn sibling_kind_rejects_name_the_kind() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    let node = seed_task(&mut graph);
    assert_kind(
        &write_err(
            &mut graph,
            Op::AddKind {
                kind: "task".to_string(),
            },
        ),
        Reject::KindExists,
        "task",
    );
    write_ok(
        &mut graph,
        Op::AddKind {
            kind: "gone".to_string(),
        },
    );
    write_ok(
        &mut graph,
        Op::RetireKind {
            kind: "gone".to_string(),
        },
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::AddKind {
                kind: "gone".to_string(),
            },
        ),
        Reject::KindWasRetired,
        "gone",
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::RetireKind {
                kind: "missing".to_string(),
            },
        ),
        Reject::KindUnknown,
        "missing",
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::RetireKind {
                kind: "gone".to_string(),
            },
        ),
        Reject::KindAlreadyRetired,
        "gone",
    );
    assert_kind(
        &write_err(
            &mut graph,
            Op::UnsetNodeKind {
                node,
                kind: "done".to_string(),
            },
        ),
        Reject::NodeKindNotPresent,
        "done",
    );
}

#[test]
fn key_rejects_name_the_key() {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    seed_task(&mut graph);
    write_ok(
        &mut graph,
        Op::CreateNode {
            key: Some("live".to_string()),
            kind: "task".to_string(),
            value: None,
        },
    );
    assert_key(
        &write_err(
            &mut graph,
            Op::CreateNode {
                key: Some("live".to_string()),
                kind: "task".to_string(),
                value: None,
            },
        ),
        Reject::KeyExists,
        "live",
    );
    write_ok(
        &mut graph,
        Op::CreateNode {
            key: Some("keep".to_string()),
            kind: "task".to_string(),
            value: None,
        },
    );
    let retired = match graph.node_by_key("keep") {
        Some(view) => view.node,
        None => panic!("keep"),
    };
    write_ok(&mut graph, Op::RetireNode { node: retired });
    assert_key(
        &write_err(
            &mut graph,
            Op::CreateNode {
                key: Some("keep".to_string()),
                kind: "task".to_string(),
                value: None,
            },
        ),
        Reject::KeyWasRetired,
        "keep",
    );
}
