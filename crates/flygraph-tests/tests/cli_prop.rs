use flygraph_store::log_path;
use flygraph_tests::oracle::{self, Opened};
use proptest::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("flygraph-cli-prop-{}-{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&path);
        if fs::create_dir_all(&path).is_err() {
            panic!("temp dir");
        }
        Self { path }
    }

    fn store(&self) -> PathBuf {
        self.path.join("store")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn bin_name() -> &'static str {
    if cfg!(windows) {
        "flygraph.exe"
    } else {
        "flygraph"
    }
}

fn flygraph_bin() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(resolve_bin).clone()
}

fn resolve_bin() -> PathBuf {
    let candidate = locate_bin();
    if candidate.is_file() {
        return candidate;
    }
    build_bin();
    let built = locate_bin();
    if built.is_file() {
        built
    } else {
        panic!("missing {}", built.display());
    }
}

fn locate_bin() -> PathBuf {
    if let Some(path) = option_env!("CARGO_BIN_EXE_flygraph") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return candidate;
        }
    }
    if let Ok(mut dir) = std::env::current_exe() {
        while dir.pop() {
            let candidate = dir.join(bin_name());
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    fallback_bin()
}

fn fallback_bin() -> PathBuf {
    let mut fallback = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    fallback.pop();
    fallback.pop();
    fallback.push("target");
    fallback.push("debug");
    fallback.push(bin_name());
    fallback
}

fn build_bin() {
    let cargo = match std::env::var("CARGO") {
        Ok(path) => path,
        Err(_) => String::from("cargo"),
    };
    let status = Command::new(cargo)
        .args(["build", "-p", "flygraph-cli", "--locked"])
        .status();
    match status {
        Ok(code) if code.success() => {}
        _ => panic!("build flygraph-cli"),
    }
}

fn run(dir: &Path, args: &[&str]) -> std::process::Output {
    let mut command = Command::new(flygraph_bin());
    command.arg("--dir").arg(dir);
    command.args(args);
    command.env("FLYGRAPH_NOW", "10");
    match command.output() {
        Ok(output) => output,
        Err(_) => panic!("spawn {}", flygraph_bin().display()),
    }
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let output = run(dir, args);
    if output.status.code() != Some(0) {
        panic!("exit {:?}", output.status.code());
    }
    match String::from_utf8(output.stdout) {
        Ok(text) => text,
        Err(_) => panic!("utf8"),
    }
}

fn json_id(text: &str) -> u64 {
    let key = "\"id\":";
    let start = match text.find(key) {
        Some(index) => index + key.len(),
        None => panic!("id {text}"),
    };
    let rest = &text[start..];
    let end = rest
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(rest.len());
    match rest[..end].parse::<u64>() {
        Ok(id) => id,
        Err(_) => panic!("id parse {text}"),
    }
}

fn oracle_state(dir: &Path) -> oracle::Store {
    let bytes = match fs::read(log_path(dir)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read log"),
    };
    let opened = match oracle::open_file(&bytes) {
        Ok(opened) => opened,
        Err(_) => panic!("open file"),
    };
    match opened {
        Opened::Ready { batches, .. } => replay_ready(&batches),
        Opened::Halted { .. } => panic!("halted"),
    }
}

fn replay_ready(batches: &[Vec<oracle::LogEvent>]) -> oracle::Store {
    let events = oracle::flatten_batches(batches);
    let outcome = oracle::replay(&events);
    match outcome.state {
        Some(state) => state,
        None => panic!("oracle state"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn vocab_add_list_roundtrip(count in 1usize..5) {
        let temp = TempDir::new();
        let store = temp.store();
        let init = run(&store, &["init"]);
        prop_assert_eq!(init.status.code(), Some(0));
        let mut index = 0usize;
        while index < count {
            let kind = format!("k{index}");
            let added = run(&store, &["vocab", "add", &kind]);
            prop_assert_eq!(added.status.code(), Some(0));
            index += 1;
        }
        let listed = ok(&store, &["vocab", "list"]);
        prop_assert!(listed.contains("\"ok\":true"));
        let state = oracle_state(&store);
        let kinds = oracle::kinds_of(&state);
        prop_assert_eq!(kinds.len(), count);
        let mut seen = 0usize;
        while seen < count {
            let kind = format!("k{seen}");
            prop_assert!(listed.contains(&kind));
            prop_assert!(kinds.iter().any(|item| item == &kind));
            seen += 1;
        }
        let status = ok(&store, &["status"]);
        let last = 1 + count as u64;
        let needle = format!("\"lastId\":{last}");
        prop_assert!(status.contains(&needle));
        prop_assert_eq!(state.last_id(), last);
    }

    #[test]
    fn node_record_list_matches_oracle(count in 1usize..4) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "person"]).status.code(), Some(0));
        let mut index = 0usize;
        while index < count {
            let value = format!("v{index}");
            let recorded = run(&store, &["node", "create", "--kind", "person", "--value", &value]);
            prop_assert_eq!(recorded.status.code(), Some(0));
            index += 1;
        }
        let listed = ok(&store, &["node", "list"]);
        let state = oracle_state(&store);
        let nodes = oracle::active_nodes(&state);
        prop_assert_eq!(nodes.len(), count);
        for node in &nodes {
            let id = format!("\"node\":{}", node.node);
            prop_assert!(listed.contains(&id));
            for (kind, value) in &node.kinds {
                prop_assert!(listed.contains(kind));
                if let Some(text) = value {
                    prop_assert!(listed.contains(text));
                }
            }
        }
    }

    #[test]
    fn edge_claim_commands_match_oracle(holders in 1usize..3) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "person"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "knows"]).status.code(), Some(0));
        let left = json_id(&ok(&store, &["node", "create", "--kind", "person"]));
        let right = json_id(&ok(&store, &["node", "create", "--kind", "person"]));
        let edge = json_id(&ok(
            &store,
            &[
                "edge",
                "record",
                &left.to_string(),
                &right.to_string(),
                "knows",
            ],
        ));
        let mut index = 0usize;
        let mut last_claim = 0u64;
        while index < holders {
            if last_claim != 0 {
                let retired = run(&store, &["claim", "retire", &last_claim.to_string()]);
                prop_assert_eq!(retired.status.code(), Some(0));
            }
            let holder = format!("h{index}");
            last_claim = json_id(&ok(
                &store,
                &[
                    "claim",
                    "acquire",
                    &left.to_string(),
                    &holder,
                    "--expires-at",
                    "50",
                ],
            ));
            index += 1;
        }
        let edges = ok(&store, &["edge", "list"]);
        let claims = ok(&store, &["claim", "list"]);
        let state = oracle_state(&store);
        let oracle_edges = oracle::active_edges(&state);
        let oracle_claims = oracle::active_claims(&state, 10);
        prop_assert_eq!(oracle_edges.len(), 1);
        prop_assert_eq!(oracle_edges[0].edge, edge);
        let edge_needle = format!("\"edge\":{edge}");
        prop_assert!(edges.contains(&edge_needle));
        prop_assert_eq!(oracle_claims.len(), 1);
        prop_assert_eq!(oracle_claims[0].claim, last_claim);
        let claim_needle = format!("\"claim\":{last_claim}");
        prop_assert!(claims.contains(&claim_needle));
        let holder = format!("h{}", holders - 1);
        prop_assert!(claims.contains(&holder));
    }

    #[test]
    fn multi_kind_and_filters_match_oracle(extra in 0usize..3) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "task"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "done"]).status.code(), Some(0));
        let node = json_id(&ok(
            &store,
            &["node", "create", "--kind", "task", "--value", "v0"],
        ));
        let mut index = 0usize;
        while index < extra {
            let kind_ok = run(
                &store,
                &[
                    "node",
                    "set-kind",
                    &node.to_string(),
                    "--kind",
                    "done",
                ],
            );
            if index == 0 {
                prop_assert_eq!(kind_ok.status.code(), Some(0));
            }
            index += 1;
        }
        let listed = ok(&store, &["node", "list", "--all-of", "task"]);
        let state = oracle_state(&store);
        let nodes = oracle::nodes_filtered(
            &state,
            &["task".to_string()],
            &[],
            &[],
            None,
            None,
        );
        prop_assert_eq!(nodes.len(), 1);
        let needle = format!("\"node\":{node}");
        prop_assert!(listed.contains(&needle));
        let got = ok(&store, &["node", "get", &node.to_string()]);
        prop_assert!(got.contains("\"kind\":\"task\""));
        if extra > 0 {
            prop_assert!(got.contains("\"kind\":\"done\""));
        }
    }

    #[test]
    fn ready_done_kind_matches_oracle(done in 0usize..2) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "task"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "done"]).status.code(), Some(0));
        prop_assert_eq!(run(&store, &["vocab", "add", "depends"]).status.code(), Some(0));
        let src = json_id(&ok(&store, &["node", "create", "--kind", "task"]));
        let dst = json_id(&ok(&store, &["node", "create", "--kind", "task"]));
        prop_assert_eq!(
            run(
                &store,
                &[
                    "edge",
                    "record",
                    &src.to_string(),
                    &dst.to_string(),
                    "depends",
                ],
            )
            .status
            .code(),
            Some(0)
        );
        if done == 1 {
            prop_assert_eq!(
                run(
                    &store,
                    &["node", "set-kind", &dst.to_string(), "--kind", "done"],
                )
                .status
                .code(),
                Some(0)
            );
        }
        let ready = ok(
            &store,
            &[
                "node",
                "ready",
                "--depends-on",
                "depends",
                "--done-kind",
                "done",
            ],
        );
        let state = oracle_state(&store);
        let oracle_ready = oracle::ready_filtered(
            &state,
            10,
            &["depends".to_string()],
            &["done".to_string()],
            &[],
            &[],
            &[],
        );
        for view in &oracle_ready {
            let needle = format!("\"node\":{}", view.node);
            prop_assert!(ready.contains(&needle));
        }
        let src_needle = format!("\"node\":{src}");
        prop_assert_eq!(ready.contains(&src_needle), done == 1);
    }

    #[test]
    fn usage_errors_and_wait_exit_codes(extra in 0usize..2) {
        let temp = TempDir::new();
        let store = temp.store();
        prop_assert_eq!(run(&store, &["init"]).status.code(), Some(0));
        let surplus = run(&store, &["vocab", "add", "task", "extra"]);
        prop_assert_eq!(surplus.status.code(), Some(2));
        let surplus_err = match String::from_utf8(surplus.stderr) {
            Ok(text) => text,
            Err(_) => panic!("stderr"),
        };
        prop_assert!(surplus_err.contains("unexpectedArg"));
        let unexpected = run(&store, &["vocab", "list", "--kind", "task"]);
        prop_assert_eq!(unexpected.status.code(), Some(2));
        let unexpected_err = match String::from_utf8(unexpected.stderr) {
            Ok(text) => text,
            Err(_) => panic!("stderr"),
        };
        prop_assert!(unexpected_err.contains("unexpectedFlag"));
        prop_assert!(unexpected_err.contains("validFlags"));
        let waited = run(&store, &["--wait", "5", "status"]);
        prop_assert_eq!(waited.status.code(), Some(0));
        if extra == 1 {
            let empty = run(&store, &["vocab", "add", ""]);
            prop_assert_eq!(empty.status.code(), Some(5));
        }
        prop_assert_eq!(run(&store, &["vocab", "add", "task"]).status.code(), Some(0));
        let listed = run(&store, &["claim", "list", "--kind", "missing"]);
        prop_assert_eq!(listed.status.code(), Some(0));
        let listed_text = match String::from_utf8(listed.stdout) {
            Ok(text) => text,
            Err(_) => panic!("stdout"),
        };
        prop_assert!(listed_text.contains("unknownKinds"));
        let value_file = run(&store, &["node", "list", "--value-file", "x"]);
        prop_assert_eq!(value_file.status.code(), Some(2));
    }
}
