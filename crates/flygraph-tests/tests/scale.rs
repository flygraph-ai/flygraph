use flygraph_core::{FixedClock, Graph, LogEvent, Op, State, replay, write_event};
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

fn build_log(nodes: usize) -> Vec<LogEvent> {
    let mut state = flygraph_core::genesis(1000);
    let mut log = vec![LogEvent {
        seq: 1,
        timestamp: 1000,
        payload: state.events()[0].payload.clone(),
    }];
    for op in seed_ops(nodes) {
        let (event, next) = match write_event(&state, 2000, &op) {
            Ok(pair) => pair,
            Err(_) => panic!("write event"),
        };
        log.push(event);
        state = next;
    }
    log
}

fn median5(mut samples: [u128; 5]) -> u128 {
    samples.sort();
    samples[2]
}

fn scale_n() -> usize {
    if cfg!(debug_assertions) { 240 } else { 2000 }
}

fn replay_once(log: &[LogEvent]) {
    let outcome = replay(log);
    if outcome.fault.is_some() || outcome.state.is_none() {
        panic!("replay");
    }
}

fn assert_replay(nodes: usize) {
    let log = build_log(nodes);
    let outcome = replay(&log);
    match outcome.state {
        Some(state) if outcome.fault.is_none() => assert_seeded(&state, nodes),
        _ => panic!("replay"),
    }
}

fn time_replay(nodes: usize) -> u128 {
    let log = build_log(nodes);
    replay_once(&log);
    let mut samples = [0u128; 5];
    let mut run = 0usize;
    while run < 5 {
        let start = Instant::now();
        replay_once(&log);
        samples[run] = start.elapsed().as_micros();
        run += 1;
    }
    median5(samples)
}

fn batch_once(nodes: usize) {
    let dir = TempDir::new();
    let mut graph = match Graph::open_with_clock(dir.path(), FixedClock::new(1000)) {
        Ok(graph) => graph,
        Err(_) => panic!("open"),
    };
    let ops = seed_ops(nodes);
    match graph.write_batch(&ops) {
        Ok(_) => {}
        Err(_) => panic!("batch"),
    }
    drop(graph);
    let _store = match Store::open(dir.path()) {
        Ok(store) => store,
        Err(_) => panic!("store"),
    };
}

fn assert_batch(nodes: usize) {
    let dir = TempDir::new();
    let mut graph = match Graph::open_with_clock(dir.path(), FixedClock::new(1000)) {
        Ok(graph) => graph,
        Err(_) => panic!("open"),
    };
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

fn time_batch(nodes: usize) -> u128 {
    batch_once(nodes);
    let mut samples = [0u128; 5];
    let mut run = 0usize;
    while run < 5 {
        let start = Instant::now();
        batch_once(nodes);
        samples[run] = start.elapsed().as_micros();
        run += 1;
    }
    median5(samples)
}

fn assert_absolute(large: u128, label: &str) {
    if large > 8_000_000 {
        panic!("{label} absolute {large}");
    }
}

#[cfg(not(debug_assertions))]
fn assert_near_linear(small: u128, large: u128, label: &str) {
    let small = small.max(1);
    if large > small.saturating_mul(28) / 10 {
        panic!("{label} ratio {large}/{small}");
    }
}

fn check_scale(small: u128, large: u128, label: &str) {
    #[cfg(not(debug_assertions))]
    assert_near_linear(small, large, label);
    #[cfg(debug_assertions)]
    let _ = small;
    assert_absolute(large, label);
}

#[test]
fn replay_and_batch_scale_near_linear() {
    let n = scale_n();
    assert_replay(n);
    assert_replay(n * 2);
    assert_batch(n);
    assert_batch(n * 2);
    let replay_n = time_replay(n);
    let replay_2n = time_replay(n * 2);
    check_scale(replay_n, replay_2n, "replay");
    let batch_n = time_batch(n);
    let batch_2n = time_batch(n * 2);
    check_scale(batch_n, batch_2n, "batch");
}
