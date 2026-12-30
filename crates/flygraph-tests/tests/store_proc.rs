#[cfg(unix)]
use flygraph_spec::LogEvent;
use flygraph_store::{Store, StoreError};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "flygraph-store-proc-{}-{}-{:?}",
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

#[cfg(unix)]
fn genesis() -> LogEvent {
    LogEvent {
        seq: 1,
        timestamp: 0,
        payload: vec![0x10],
    }
}

#[cfg(unix)]
fn add_kind() -> LogEvent {
    LogEvent {
        seq: 2,
        timestamp: 1,
        payload: vec![0x11, 1, 0, 0, 0, b'k'],
    }
}

#[cfg(unix)]
fn event(seq: u64, payload: &[u8]) -> LogEvent {
    LogEvent {
        seq,
        timestamp: seq as i64,
        payload: payload.to_vec(),
    }
}

#[cfg(unix)]
fn open_store(dir: &Path) -> Store {
    if dir.join("log").is_file() {
        match Store::open(dir) {
            Ok(store) => store,
            Err(error) => panic!("open {error:?}"),
        }
    } else {
        match Store::create(dir, &[genesis()]) {
            Ok(store) => store,
            Err(error) => panic!("create {error:?}"),
        }
    }
}

#[cfg(unix)]
fn append(store: &mut Store, events: &[LogEvent]) {
    if let Err(error) = store.append(events) {
        panic!("append {error:?}");
    }
}

fn panic_child(label: &str, output: Result<Output, std::io::Error>) {
    match output {
        Ok(done) if done.status.success() => {}
        Ok(done) => panic!(
            "{label} status {:?} stdout {} stderr {}",
            done.status.code(),
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        ),
        Err(error) => panic!("{label} spawn {error:?}"),
    }
}

#[cfg(unix)]
#[test]
fn failed_append_poisons_store() {
    if std::env::var_os("FLYGRAPH_POISON_CHILD").is_some() {
        poison_child();
        return;
    }
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(_) => panic!("exe"),
    };
    let output = Command::new("bash")
        .arg("-c")
        .arg("trap '' XFSZ; ulimit -f 1; \"$FLYGRAPH_TEST_BIN\" --exact failed_append_poisons_store --nocapture")
        .env("FLYGRAPH_POISON_CHILD", "1")
        .env("FLYGRAPH_TEST_BIN", &exe)
        .env("FLYGRAPH_POISON_DIR", &dir)
        .output();
    panic_child("poison", output);
}

#[cfg(unix)]
fn poison_child() {
    let dir = match std::env::var_os("FLYGRAPH_POISON_DIR") {
        Some(path) => PathBuf::from(path),
        None => panic!("dir"),
    };
    let mut store = open_store(&dir);
    let big = event(2, &[0x11; 2000]);
    match store.append(std::slice::from_ref(&big)) {
        Err(StoreError::Io { .. }) => {}
        Ok(()) => panic!("limit"),
        Err(error) => panic!("write {error:?}"),
    }
    match store.append(&[add_kind()]) {
        Err(StoreError::Poisoned) => {}
        Err(error) => panic!("poison {error:?}"),
        Ok(()) => panic!("poison ok"),
    }
    drop(store);
    let mut store = open_store(&dir);
    assert_eq!(store.frames(), &[vec![genesis()]]);
    assert_eq!(store.halt(), None);
    append(&mut store, &[add_kind()]);
    drop(store);
    let store = open_store(&dir);
    assert_eq!(store.frames(), &[vec![genesis()], vec![add_kind()]]);
    drop(store);
}

fn assert_empty_dir_refused(result: Result<Store, StoreError>) {
    match result {
        Err(StoreError::Io { op: "open dir", .. }) => {}
        Ok(_) => panic!("empty dir open"),
        Err(error) => panic!("empty dir error {error:?}"),
    }
}

fn empty_dir_child() {
    let empty = Path::new("");
    assert_empty_dir_refused(Store::open(empty));
    assert_empty_dir_refused(Store::try_open(empty));
    assert_empty_dir_refused(Store::open_shared(empty));
    if Path::new("lock").exists() {
        panic!("created lock");
    }
    if Path::new("log").exists() {
        panic!("created log");
    }
}

#[test]
fn empty_dir_path_is_refused_without_creating_files() {
    if std::env::var_os("FLYGRAPH_EMPTY_DIR_CHILD").is_some() {
        empty_dir_child();
        return;
    }
    let tmp = TempDir::new();
    if fs::create_dir_all(tmp.path()).is_err() {
        panic!("temp");
    }
    let exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(_) => panic!("exe"),
    };
    let output = Command::new(exe)
        .arg("--exact")
        .arg("empty_dir_path_is_refused_without_creating_files")
        .arg("--nocapture")
        .current_dir(tmp.path())
        .env("FLYGRAPH_EMPTY_DIR_CHILD", "1")
        .output();
    panic_child("empty dir", output);
    if tmp.path().join("lock").exists() {
        panic!("created lock");
    }
    if tmp.path().join("log").exists() {
        panic!("created log");
    }
}
