use flygraph_spec::{HEADER_LEN, LogEvent, encode_frame};
use flygraph_store::{Store, StoreError, log_path};
use flygraph_tests::oracle::{self, Opened};
use proptest::prelude::*;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

fn temp_dir() -> PathBuf {
    let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "flygraph-store-prop-{}-{}-{:?}",
        std::process::id(),
        id,
        thread::current().id()
    ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn cleanup(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
}

fn framed(events: &[LogEvent]) -> Vec<u8> {
    match encode_frame(events) {
        Ok(bytes) => bytes,
        Err(_) => panic!("frame"),
    }
}

fn arb_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..24)
}

fn arb_batches() -> impl Strategy<Value = Vec<Vec<LogEvent>>> {
    prop::collection::vec(prop::collection::vec(arb_payload(), 1..3), 0..5).prop_map(|payloads| {
        let mut seq = 1u64;
        let mut frames = Vec::new();
        for batch in payloads {
            let mut events = Vec::new();
            for payload in batch {
                events.push(LogEvent {
                    seq,
                    timestamp: seq as i64,
                    payload,
                });
                seq += 1;
            }
            frames.push(events);
        }
        frames
    })
}

fn write_batches(dir: &Path, frames: &[Vec<LogEvent>]) -> Store {
    let mut store = match Store::open(dir) {
        Ok(store) => store,
        Err(_) => panic!("open"),
    };
    for frame in frames {
        if store.append(frame).is_err() {
            panic!("append");
        }
    }
    store
}

fn to_oracle_event(event: &LogEvent) -> oracle::LogEvent {
    oracle::LogEvent {
        seq: event.seq,
        timestamp: event.timestamp,
        payload: event.payload.clone(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn append_reopen_matches_oracle(frames in arb_batches()) {
        let dir = temp_dir();
        {
            let store = write_batches(&dir, &frames);
            prop_assert_eq!(store.frames(), frames.as_slice());
        }
        let store = match Store::open(&dir) {
            Ok(store) => store,
            Err(_) => {
                cleanup(&dir);
                prop_assert!(false);
                return Ok(());
            }
        };
        prop_assert_eq!(store.frames(), frames.as_slice());
        drop(store);
        let bytes = match fs::read(log_path(&dir)) {
            Ok(bytes) => bytes,
            Err(_) => {
                cleanup(&dir);
                prop_assert!(false);
                return Ok(());
            }
        };
        let oracle_frames: Vec<Vec<oracle::LogEvent>> = frames
            .iter()
            .map(|frame| frame.iter().map(to_oracle_event).collect())
            .collect();
        match oracle::open_file(&bytes) {
            Ok(Opened::Ready { batches, kept }) => {
                prop_assert_eq!(batches, oracle_frames);
                prop_assert_eq!(kept, bytes);
            }
            _ => prop_assert!(false),
        }
        cleanup(&dir);
    }

    #[test]
    fn torn_cut_recovers_prefix(frames in arb_batches(), extra in prop::collection::vec(arb_payload(), 1..3), cut in 1usize..40) {
        let dir = temp_dir();
        {
            let _store = write_batches(&dir, &frames);
        }
        let prefix = match fs::read(log_path(&dir)) {
            Ok(bytes) => bytes,
            Err(_) => {
                cleanup(&dir);
                prop_assert!(false);
                return Ok(());
            }
        };
        let mut seq = 1u64;
        for frame in &frames {
            seq += frame.len() as u64;
        }
        let mut events = Vec::new();
        for payload in extra {
            events.push(LogEvent {
                seq,
                timestamp: seq as i64,
                payload,
            });
            seq += 1;
        }
        let torn = framed(&events);
        let n = cut % torn.len();
        let n = if n == 0 { 1 } else { n };
        let mut file = match OpenOptions::new().append(true).open(log_path(&dir)) {
            Ok(file) => file,
            Err(_) => {
                cleanup(&dir);
                prop_assert!(false);
                return Ok(());
            }
        };
        if file.write_all(&torn[..n]).is_err() {
            cleanup(&dir);
            prop_assert!(false);
            return Ok(());
        }
        drop(file);
        let store = match Store::open(&dir) {
            Ok(store) => store,
            Err(_) => {
                cleanup(&dir);
                prop_assert!(false);
                return Ok(());
            }
        };
        prop_assert_eq!(store.frames(), frames.as_slice());
        drop(store);
        let kept = match fs::read(log_path(&dir)) {
            Ok(bytes) => bytes,
            Err(_) => {
                cleanup(&dir);
                prop_assert!(false);
                return Ok(());
            }
        };
        prop_assert_eq!(kept, prefix);
        cleanup(&dir);
    }

    #[test]
    fn complete_frame_byte_flip_refuses(frames in arb_batches().prop_filter("nonempty", |frames| !frames.is_empty()), offset in any::<usize>(), mask in 1u8..=255) {
        let dir = temp_dir();
        {
            let _store = write_batches(&dir, &frames);
        }
        let mut bytes = match fs::read(log_path(&dir)) {
            Ok(bytes) => bytes,
            Err(_) => {
                cleanup(&dir);
                prop_assert!(false);
                return Ok(());
            }
        };
        if bytes.len() <= HEADER_LEN {
            cleanup(&dir);
            return Ok(());
        }
        let index = HEADER_LEN + (offset % (bytes.len() - HEADER_LEN));
        bytes[index] ^= mask;
        if fs::write(log_path(&dir), &bytes).is_err() {
            cleanup(&dir);
            prop_assert!(false);
            return Ok(());
        }
        match Store::open(&dir) {
            Ok(store) => {
                prop_assert!(store.halt().is_some());
                drop(store);
                let kept = match fs::read(log_path(&dir)) {
                    Ok(bytes) => bytes,
                    Err(_) => {
                        cleanup(&dir);
                        prop_assert!(false);
                        return Ok(());
                    }
                };
                prop_assert_eq!(kept, bytes);
            }
            Err(StoreError::CorruptHeader | StoreError::BadVersion) => {}
            Err(_) => {
                cleanup(&dir);
                prop_assert!(false);
            }
        }
        cleanup(&dir);
    }
}
