use flygraph_core::{FixedClock, Graph, LogEvent, Op, replay, write_event};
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

fn build_log(nodes: usize) -> Vec<LogEvent> {
    let mut state = flygraph_core::genesis(1000);
    let mut log = vec![LogEvent {
        seq: 1,
        timestamp: 1000,
        payload: state.events[0].payload.clone(),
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

fn median3(mut samples: [u128; 3]) -> u128 {
    samples.sort();
    samples[1]
}

fn time_replay(nodes: usize) -> u128 {
    let log = build_log(nodes);
    let mut samples = [0u128; 3];
    let mut run = 0usize;
    while run < 3 {
        let start = Instant::now();
        let outcome = replay(&log);
        samples[run] = start.elapsed().as_micros();
        if outcome.fault.is_some() || outcome.state.is_none() {
            panic!("replay");
        }
        run += 1;
    }
    median3(samples)
}

fn time_batch(nodes: usize) -> u128 {
    let mut samples = [0u128; 3];
    let mut run = 0usize;
    while run < 3 {
        let dir = TempDir::new();
        let mut graph = match Graph::open_with_clock(dir.path(), FixedClock::new(1000)) {
            Ok(graph) => graph,
            Err(_) => panic!("open"),
        };
        let ops = seed_ops(nodes);
        let start = Instant::now();
        match graph.write_batch(&ops) {
            Ok(_) => {}
            Err(_) => panic!("batch"),
        }
        samples[run] = start.elapsed().as_micros();
        drop(graph);
        let _store = match Store::open(dir.path()) {
            Ok(store) => store,
            Err(_) => panic!("store"),
        };
        run += 1;
    }
    median3(samples)
}

fn assert_near_linear(small: u128, large: u128, label: &str) {
    let small = small.max(1);
    if large > small.saturating_mul(28) / 10 {
        panic!("{label} ratio {large}/{small}");
    }
    if large > 8_000_000 {
        panic!("{label} absolute {large}");
    }
}

#[test]
fn replay_and_batch_scale_near_linear() {
    let n = 240usize;
    let replay_n = time_replay(n);
    let replay_2n = time_replay(n * 2);
    assert_near_linear(replay_n, replay_2n, "replay");
    let batch_n = time_batch(n);
    let batch_2n = time_batch(n * 2);
    assert_near_linear(batch_n, batch_2n, "batch");
}
