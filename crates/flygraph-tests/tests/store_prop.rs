use flygraph_spec::{HEADER_LEN, LogEvent, encode_frame};
use flygraph_store::{Store, StoreError, log_path};
use flygraph_tests::oracle::{self, HeaderError, Opened};
use proptest::prelude::*;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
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
            "flygraph-store-prop-{}-{}-{:?}",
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
    prop::collection::vec(prop::collection::vec(arb_payload(), 1..3), 1..5).prop_map(|payloads| {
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
    let first = match frames.first() {
        Some(frame) => frame.as_slice(),
        None => panic!("frames"),
    };
    let mut store = match Store::create(dir, first) {
        Ok(store) => store,
        Err(_) => panic!("create"),
    };
    for frame in frames.iter().skip(1) {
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

fn oracle_batches(frames: &[Vec<LogEvent>]) -> Vec<Vec<oracle::LogEvent>> {
    frames
        .iter()
        .map(|frame| frame.iter().map(to_oracle_event).collect())
        .collect()
}

fn read_log(dir: &Path) -> Vec<u8> {
    match fs::read(log_path(dir)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read log"),
    }
}

fn map_damage(damage: flygraph_spec::Damage) -> oracle::Damage {
    match damage {
        flygraph_spec::Damage::BadLengthChecksum => oracle::Damage::BadLengthChecksum,
        flygraph_spec::Damage::BadLength => oracle::Damage::BadLength,
        flygraph_spec::Damage::BadChecksum => oracle::Damage::BadChecksum,
        flygraph_spec::Damage::BadBody => oracle::Damage::BadBody,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn append_reopen_matches_oracle(frames in arb_batches()) {
        let tmp = TempDir::new();
        let dir = tmp.path();
        {
            let store = write_batches(dir, &frames);
            prop_assert_eq!(store.frames(), frames.as_slice());
        }
        let store = match Store::open(dir) {
            Ok(store) => store,
            Err(_) => {
                prop_assert!(false);
                return Ok(());
            }
        };
        prop_assert_eq!(store.frames(), frames.as_slice());
        drop(store);
        let bytes = read_log(dir);
        match oracle::open_file(&bytes) {
            Ok(Opened::Ready { batches, kept }) => {
                prop_assert_eq!(batches, oracle_batches(&frames));
                prop_assert_eq!(kept, bytes);
            }
            _ => prop_assert!(false),
        }
    }

    #[test]
    fn torn_cut_recovers_prefix(frames in arb_batches(), extra in prop::collection::vec(arb_payload(), 1..3), cut in any::<usize>()) {
        let tmp = TempDir::new();
        let dir = tmp.path();
        {
            let _store = write_batches(dir, &frames);
        }
        let prefix = read_log(dir);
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
        prop_assert!(torn.len() >= 2);
        let n = 1 + (cut % (torn.len() - 1));
        let mut file = match OpenOptions::new().append(true).open(log_path(dir)) {
            Ok(file) => file,
            Err(_) => {
                prop_assert!(false);
                return Ok(());
            }
        };
        if file.write_all(&torn[..n]).is_err() {
            prop_assert!(false);
            return Ok(());
        }
        drop(file);
        let store = match Store::open(dir) {
            Ok(store) => store,
            Err(_) => {
                prop_assert!(false);
                return Ok(());
            }
        };
        prop_assert_eq!(store.frames(), frames.as_slice());
        drop(store);
        let kept = read_log(dir);
        prop_assert_eq!(&kept, &prefix);
        let mut damaged = prefix.clone();
        damaged.extend_from_slice(&torn[..n]);
        match oracle::open_file(&damaged) {
            Ok(Opened::Ready { batches, kept }) => {
                prop_assert_eq!(batches, oracle_batches(&frames));
                prop_assert_eq!(kept, prefix);
            }
            _ => prop_assert!(false),
        }
    }

    #[test]
    fn complete_frame_byte_flip_refuses(frames in arb_batches().prop_filter("nonempty", |frames| !frames.is_empty()), offset in any::<usize>(), mask in 1u8..=255) {
        let tmp = TempDir::new();
        let dir = tmp.path();
        {
            let _store = write_batches(dir, &frames);
        }
        let mut bytes = read_log(dir);
        if bytes.len() <= HEADER_LEN {
            return Ok(());
        }
        let index = HEADER_LEN + (offset % (bytes.len() - HEADER_LEN));
        bytes[index] ^= mask;
        if fs::write(log_path(dir), &bytes).is_err() {
            prop_assert!(false);
            return Ok(());
        }
        match oracle::open_file(&bytes) {
            Ok(Opened::Halted { batches, offset, damage }) => {
                match Store::open(dir) {
                    Ok(store) => {
                        prop_assert_eq!(oracle_batches(store.frames()), batches);
                        match store.halt() {
                            Some((got_offset, got_damage)) => {
                                prop_assert_eq!(got_offset, offset as u64);
                                prop_assert_eq!(map_damage(got_damage), damage);
                            }
                            None => prop_assert!(false),
                        }
                        drop(store);
                        prop_assert_eq!(read_log(dir), bytes);
                    }
                    Err(_) => prop_assert!(false),
                }
            }
            Ok(Opened::Ready { .. }) => prop_assert!(false),
            Err(_) => prop_assert!(false),
        }
    }

    #[test]
    fn header_byte_flip_refuses(frames in arb_batches(), offset in 0usize..HEADER_LEN, mask in 1u8..=255) {
        let tmp = TempDir::new();
        let dir = tmp.path();
        {
            let _store = write_batches(dir, &frames);
        }
        let mut bytes = read_log(dir);
        bytes[offset] ^= mask;
        if fs::write(log_path(dir), &bytes).is_err() {
            prop_assert!(false);
            return Ok(());
        }
        match oracle::open_file(&bytes) {
            Err(HeaderError::CorruptHeader) => match Store::open(dir) {
                Err(StoreError::CorruptHeader) => {
                    prop_assert_eq!(read_log(dir), bytes);
                }
                Ok(_) => prop_assert!(false),
                Err(_) => prop_assert!(false),
            },
            Err(HeaderError::BadVersion) => match Store::open(dir) {
                Err(StoreError::BadVersion) => {
                    prop_assert_eq!(read_log(dir), bytes);
                }
                Ok(_) => prop_assert!(false),
                Err(_) => prop_assert!(false),
            },
            Ok(_) => prop_assert!(false),
        }
    }
}
