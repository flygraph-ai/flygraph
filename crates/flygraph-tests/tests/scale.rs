use flygraph_core::{FixedClock, Graph, LogEvent, Op, State, replay};
use flygraph_store::Store;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Instant;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "flygraph-scale-{}-{}-{:?}",
            std::process::id(),
            id,
            thread::current().id()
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

fn seed_ops(nodes: usize) -> Vec<Op> {
    let mut ops = vec![
        Op::AddKind {
            kind: "task".to_string(),
        },
        Op::AddKind {
            kind: "depends".to_string(),
        },
    ];
    let mut index = 0usize;
    while index < nodes {
        ops.push(Op::CreateNode {
            key: Some(format!("k{index}")),
            kind: "task".to_string(),
            value: Some(format!("v{index}")),
        });
        index += 1;
    }
    let mut edge = 1usize;
    while edge < nodes {
        ops.push(Op::CreateEdge {
            src: flygraph_core::NodeId::new(4 + edge as u64),
            dst: flygraph_core::NodeId::new(3 + edge as u64),
            kind: "depends".to_string(),
        });
        edge += 1;
    }
    ops
}

fn expected_events(nodes: usize) -> usize {
    nodes.saturating_mul(2).saturating_add(2)
}

fn assert_seeded(state: &State, nodes: usize) {
    if state.events().len() != expected_events(nodes) {
        panic!("events");
    }
    if state.nodes().len() != nodes {
        panic!("nodes");
    }
    if state.edges().len() != nodes.saturating_sub(1) {
        panic!("edges");
    }
    if state.kinds().len() != 2 {
        panic!("kinds");
    }
}

fn open_graph(dir: &Path) -> Graph {
    if dir.join("log").is_file() {
        match Graph::open_with_clock(dir, FixedClock::new(1000)) {
            Ok(graph) => graph,
            Err(_) => panic!("open"),
        }
    } else {
        match Graph::create_with_clock(dir, FixedClock::new(1000)) {
            Ok(graph) => graph,
            Err(_) => panic!("create"),
        }
    }
}

fn build_log(nodes: usize) -> Vec<LogEvent> {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    let ops = seed_ops(nodes);
    match graph.write_batch(&ops) {
        Ok(_) => {}
        Err(_) => panic!("batch"),
    }
    graph.log_events()
}

fn min7(mut samples: [u128; 7]) -> u128 {
    samples.sort();
    samples[0]
}

fn scale_n() -> usize {
    if cfg!(debug_assertions) { 400 } else { 2000 }
}

fn replay_once(log: &[LogEvent]) {
    let outcome = replay(log);
    if outcome.fault.is_some() || outcome.state.is_none() {
        panic!("replay");
    }
}

fn replay_warmup(log: &[LogEvent], nodes: usize) {
    let outcome = replay(log);
    match outcome.state {
        Some(state) if outcome.fault.is_none() => assert_seeded(&state, nodes),
        _ => panic!("replay"),
    }
}

fn time_replay(log: &[LogEvent], nodes: usize) -> u128 {
    replay_warmup(log, nodes);
    let mut samples = [0u128; 7];
    let mut run = 0usize;
    while run < 7 {
        let start = Instant::now();
        replay_once(log);
        samples[run] = start.elapsed().as_micros();
        run += 1;
    }
    min7(samples)
}

fn assert_batch(nodes: usize) {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    let ops = seed_ops(nodes);
    let ids = match graph.write_batch(&ops) {
        Ok(ids) => ids,
        Err(_) => panic!("batch"),
    };
    if ids.len() != ops.len() {
        panic!("batch ids");
    }
    match graph.state() {
        Some(state) => assert_seeded(state, nodes),
        None => panic!("state"),
    }
    drop(graph);
    let store = match Store::open(dir.path()) {
        Ok(store) => store,
        Err(_) => panic!("store"),
    };
    if store.last_seq() != expected_events(nodes) as u64 {
        panic!("store seq");
    }
}

fn time_write_batch(nodes: usize) -> u128 {
    let dir = TempDir::new();
    let mut graph = open_graph(dir.path());
    let ops = seed_ops(nodes);
    let start = Instant::now();
    match graph.write_batch(&ops) {
        Ok(_) => {}
        Err(_) => panic!("batch"),
    }
    start.elapsed().as_micros()
}

fn time_batch(nodes: usize) -> u128 {
    assert_batch(nodes);
    let mut samples = [0u128; 7];
    let mut run = 0usize;
    while run < 7 {
        samples[run] = time_write_batch(nodes);
        run += 1;
    }
    min7(samples)
}

fn assert_absolute(large: u128, label: &str) {
    if large > 8_000_000 {
        panic!("{label} absolute {large}");
    }
}

fn ratio_ok(small: u128, large: u128) -> bool {
    let small = small.max(1);
    large <= small.saturating_mul(28) / 10
}

fn retry_scale(label: &str, mut measure: impl FnMut() -> (u128, u128)) {
    let mut smalls = [0u128; 3];
    let mut larges = [0u128; 3];
    let mut attempt = 0usize;
    while attempt < 3 {
        let (small, large) = measure();
        assert_absolute(large, label);
        if ratio_ok(small, large) {
            return;
        }
        smalls[attempt] = small.max(1);
        larges[attempt] = large;
        attempt += 1;
    }
    panic!(
        "{label} ratio {}/{} {}/{} {}/{}",
        larges[0], smalls[0], larges[1], smalls[1], larges[2], smalls[2]
    );
}

#[test]
fn replay_and_batch_scale_near_linear() {
    let n = scale_n();
    let log_n = build_log(n);
    let log_2n = build_log(n * 2);
    retry_scale("replay", || {
        (time_replay(&log_n, n), time_replay(&log_2n, n * 2))
    });
    retry_scale("batch", || (time_batch(n), time_batch(n * 2)));
}
