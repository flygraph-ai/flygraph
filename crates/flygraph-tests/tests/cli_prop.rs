use proptest::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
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
        let mut seen = 0usize;
        while seen < count {
            let kind = format!("k{seen}");
            prop_assert!(listed.contains(&kind));
            seen += 1;
        }
        let status = ok(&store, &["status"]);
        let last = 1 + count as u64;
        let needle = format!("\"lastId\":{last}");
        prop_assert!(status.contains(&needle));
    }
}
