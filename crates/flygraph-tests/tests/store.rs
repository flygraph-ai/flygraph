use flygraph_spec::{
    Damage, FrameError, HEADER_LEN, Header, LEGACY_MAGIC, LogEvent, MAX_FRAME_LEN, crc32c,
    encode_frame, encode_header, encode_header_version, log_header,
};
use flygraph_store::{Store, StoreError, lock_path, log_path};
use flygraph_tests::oracle::{self, HeaderError, Opened};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "flygraph-store-{}-{}-{:?}",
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

fn genesis() -> LogEvent {
    LogEvent {
        seq: 1,
        timestamp: 0,
        payload: vec![0x10],
    }
}

fn add_kind() -> LogEvent {
    LogEvent {
        seq: 2,
        timestamp: 1,
        payload: vec![0x11, 1, 0, 0, 0, b'k'],
    }
}

fn event(seq: u64, payload: &[u8]) -> LogEvent {
    LogEvent {
        seq,
        timestamp: seq as i64,
        payload: payload.to_vec(),
    }
}

fn framed(events: &[LogEvent]) -> Vec<u8> {
    match encode_frame(events) {
        Ok(bytes) => bytes,
        Err(_) => panic!("frame"),
    }
}

fn seal_frame(body: &[u8]) -> Vec<u8> {
    let len = body.len() as u32;
    let mut out = Vec::new();
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&crc32c(&len.to_le_bytes()).to_le_bytes());
    out.extend_from_slice(body);
    out.extend_from_slice(&crc32c(body).to_le_bytes());
    out
}

fn open_store(dir: &Path) -> Store {
    match Store::open(dir) {
        Ok(store) => store,
        Err(_) => panic!("open"),
    }
}

fn append(store: &mut Store, events: &[LogEvent]) {
    if store.append(events).is_err() {
        panic!("append");
    }
}

fn read_log(dir: &Path) -> Vec<u8> {
    match fs::read(log_path(dir)) {
        Ok(bytes) => bytes,
        Err(_) => panic!("read log"),
    }
}

fn write_log(dir: &Path, bytes: &[u8]) {
    if fs::write(log_path(dir), bytes).is_err() {
        panic!("write log");
    }
}

fn append_log(dir: &Path, bytes: &[u8]) {
    let mut file = match OpenOptions::new().append(true).open(log_path(dir)) {
        Ok(file) => file,
        Err(_) => panic!("append log"),
    };
    if file.write_all(bytes).is_err() {
        panic!("append bytes");
    }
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

fn map_damage(damage: Damage) -> oracle::Damage {
    match damage {
        Damage::BadLengthChecksum => oracle::Damage::BadLengthChecksum,
        Damage::BadLength => oracle::Damage::BadLength,
        Damage::BadChecksum => oracle::Damage::BadChecksum,
        Damage::BadBody => oracle::Damage::BadBody,
    }
}

fn assert_ready(bytes: &[u8], frames: &[Vec<LogEvent>]) {
    match oracle::open_file(bytes) {
        Ok(Opened::Ready { batches, kept }) => {
            assert_eq!(batches, oracle_batches(frames));
            assert_eq!(kept, bytes);
        }
        _ => panic!("oracle ready"),
    }
}

fn assert_halt(dir: &Path, prefix: &[Vec<LogEvent>], damage: Damage) {
    let before = read_log(dir);
    let store = open_store(dir);
    assert_eq!(store.frames(), prefix);
    match store.halt() {
        Some((offset, got)) => {
            assert_eq!(got, damage);
            match oracle::open_file(&before) {
                Ok(Opened::Halted {
                    batches,
                    offset: oracle_offset,
                    damage: oracle_damage,
                }) => {
                    assert_eq!(batches, oracle_batches(prefix));
                    assert_eq!(offset, oracle_offset as u64);
                    assert_eq!(map_damage(got), oracle_damage);
                }
                _ => panic!("oracle halt"),
            }
        }
        None => panic!("halt"),
    }
    drop(store);
    assert_eq!(read_log(dir), before);
}

fn max_single_payload() -> usize {
    MAX_FRAME_LEN - 24
}

fn seeded(dir: &Path) -> Vec<u8> {
    {
        let mut store = open_store(dir);
        append(&mut store, &[genesis()]);
    }
    read_log(dir)
}

fn write_two_frames(dir: &Path) {
    let mut store = open_store(dir);
    assert!(store.is_empty());
    assert_eq!(store.len(), HEADER_LEN as u64);
    assert_eq!(store.last_seq(), 0);
    assert_eq!(store.header(), log_header());
    assert_eq!(store.halt(), None);
    append(&mut store, &[genesis()]);
    append(&mut store, &[add_kind()]);
    assert_eq!(store.frames(), &[vec![genesis()], vec![add_kind()]]);
    let collected: Vec<LogEvent> = store.events().cloned().collect();
    assert_eq!(collected, vec![genesis(), add_kind()]);
    assert_eq!(store.last_seq(), 2);
}

#[test]
fn create_open_reopen_roundtrip() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    write_two_frames(&dir);
    let store = open_store(&dir);
    assert_eq!(store.frames(), &[vec![genesis()], vec![add_kind()]]);
    assert_eq!(store.halt(), None);
    let bytes = read_log(&dir);
    assert_ready(&bytes, store.frames());
}

#[test]
fn empty_and_max_frame_refusals() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let mut store = open_store(&dir);
    match store.append(&[]) {
        Err(StoreError::Frame(FrameError::Empty)) => {}
        _ => panic!("empty"),
    }
    let over = event(1, &vec![0x10; max_single_payload() + 1]);
    match store.append(std::slice::from_ref(&over)) {
        Err(StoreError::Frame(FrameError::TooLarge | FrameError::PayloadTooLarge)) => {}
        _ => panic!("too large"),
    }
    let max = event(1, &vec![0x10; max_single_payload()]);
    append(&mut store, std::slice::from_ref(&max));
    assert_eq!(store.frames(), &[vec![max]]);
}

#[test]
fn sequence_mismatch_is_refused() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let mut store = open_store(&dir);
    match store.append(&[event(2, &[0x10])]) {
        Err(StoreError::Sequence {
            expected: 1,
            actual: 2,
        }) => {}
        _ => panic!("seq"),
    }
    append(&mut store, &[genesis()]);
    match store.append(&[event(1, &[0x11])]) {
        Err(StoreError::Sequence {
            expected: 2,
            actual: 1,
        }) => {}
        _ => panic!("repeat"),
    }
}

#[test]
fn torn_eof_cuts_truncate_to_last_frame() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let prefix = seeded(&dir);
    let torn = framed(&[add_kind()]);
    let mut cut = 1;
    while cut < torn.len() {
        write_log(&dir, &prefix);
        append_log(&dir, &torn[..cut]);
        let store = open_store(&dir);
        assert_eq!(store.frames(), &[vec![genesis()]]);
        assert_eq!(store.halt(), None);
        drop(store);
        let kept = read_log(&dir);
        assert_eq!(kept, prefix);
        match oracle::open_file(&{
            let mut bytes = prefix.clone();
            bytes.extend_from_slice(&torn[..cut]);
            bytes
        }) {
            Ok(Opened::Ready { batches, kept }) => {
                assert_eq!(batches, oracle_batches(&[vec![genesis()]]));
                assert_eq!(kept, prefix);
            }
            _ => panic!("oracle torn"),
        }
        cut += 1;
    }
}

#[test]
fn torn_header_prefix_on_empty_log_is_corrupt() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let _store = open_store(&dir);
    }
    write_log(&dir, &encode_header(log_header())[..16]);
    match Store::open(&dir) {
        Err(StoreError::CorruptHeader) => {}
        _ => panic!("short header"),
    }
}

#[test]
fn first_seq_other_than_one_is_corrupt_header() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let _store = open_store(&dir);
    }
    write_log(&dir, &encode_header(Header { first_seq: 2 }));
    match Store::open(&dir) {
        Err(StoreError::CorruptHeader) => {}
        _ => panic!("first seq"),
    }
}

#[test]
fn mid_log_crc_corruption_keeps_prefix() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let mut store = open_store(&dir);
        append(&mut store, &[genesis()]);
        append(&mut store, &[add_kind()]);
    }
    let mut bytes = read_log(&dir);
    let first_len = framed(&[genesis()]).len();
    bytes[HEADER_LEN + first_len + 8] ^= 0xFF;
    write_log(&dir, &bytes);
    assert_halt(&dir, &[vec![genesis()]], Damage::BadChecksum);
}

#[test]
fn intact_damage_at_eof_halts_without_truncate() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let prefix_bytes = seeded(&dir);
    let prefix = [vec![genesis()]];

    write_log(&dir, &prefix_bytes);
    append_log(&dir, &[0u8; 8]);
    assert_halt(&dir, &prefix, Damage::BadLengthChecksum);

    write_log(&dir, &prefix_bytes);
    let mut bad_len = Vec::new();
    bad_len.extend_from_slice(&3u32.to_le_bytes());
    bad_len.extend_from_slice(&crc32c(&3u32.to_le_bytes()).to_le_bytes());
    append_log(&dir, &bad_len);
    assert_halt(&dir, &prefix, Damage::BadLength);

    write_log(&dir, &prefix_bytes);
    let mut bad_crc = framed(&[add_kind()]);
    let last = bad_crc.len() - 1;
    bad_crc[last] ^= 0xFF;
    append_log(&dir, &bad_crc);
    assert_halt(&dir, &prefix, Damage::BadChecksum);

    write_log(&dir, &prefix_bytes);
    append_log(&dir, &seal_frame(&[0, 0, 0, 0]));
    assert_halt(&dir, &prefix, Damage::BadBody);
}

#[test]
fn halt_refuses_append_and_keeps_file() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let prefix_bytes = seeded(&dir);
    append_log(&dir, &[0u8; 8]);
    let before = read_log(&dir);
    let mut store = open_store(&dir);
    match store.halt() {
        Some((_, Damage::BadLengthChecksum)) => {}
        _ => panic!("halt"),
    }
    match store.append(&[add_kind()]) {
        Err(StoreError::Corrupt {
            offset,
            damage: Damage::BadLengthChecksum,
        }) => {
            assert_eq!(offset, before.len() as u64 - 8);
            assert_eq!(store.len(), offset);
        }
        _ => panic!("append halt"),
    }
    drop(store);
    assert_eq!(read_log(&dir), before);
    assert_ne!(before, prefix_bytes);
}

#[test]
fn bad_magic_and_unsupported_version_refuse() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let _store = open_store(&dir);
    }
    let mut bad_magic = encode_header(log_header()).to_vec();
    bad_magic[..8].copy_from_slice(&LEGACY_MAGIC);
    write_log(&dir, &bad_magic);
    match Store::open(&dir) {
        Err(StoreError::CorruptHeader) => {}
        _ => panic!("magic"),
    }
    let bad_version = encode_header_version(2, log_header());
    write_log(&dir, &bad_version);
    match Store::open(&dir) {
        Err(StoreError::BadVersion) => {}
        _ => panic!("version"),
    }
}

#[test]
fn concurrent_try_open_reports_locked() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let store = open_store(&dir);
    match Store::try_open(&dir) {
        Err(StoreError::Locked) => {}
        Ok(_) => panic!("second open"),
        Err(_) => panic!("locked"),
    }
    drop(store);
    match Store::try_open(&dir) {
        Ok(_) => {}
        Err(_) => panic!("unlocked"),
    }
}

#[test]
fn concurrent_writers_serialize() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let mut store = open_store(&dir);
        append(&mut store, &[genesis()]);
    }
    let workers = 4usize;
    let barrier = Arc::new(Barrier::new(workers));
    let mut joins = Vec::new();
    let mut i = 0;
    while i < workers {
        let dir = dir.to_path_buf();
        let barrier = Arc::clone(&barrier);
        joins.push(thread::spawn(move || {
            barrier.wait();
            loop {
                match Store::try_open(&dir) {
                    Ok(mut store) => {
                        let seq = store.last_seq() + 1;
                        append(&mut store, &[event(seq, &[0x11, 1, 0, 0, 0, b'k'])]);
                        break;
                    }
                    Err(StoreError::Locked) => thread::sleep(Duration::from_millis(1)),
                    Err(_) => panic!("open"),
                }
            }
        }));
        i += 1;
    }
    for join in joins {
        if join.join().is_err() {
            panic!("join");
        }
    }
    let store = open_store(&dir);
    assert_eq!(store.events().count(), 1 + workers);
    for (expected, event) in (1u64..).zip(store.events()) {
        assert_eq!(event.seq, expected);
    }
}

#[test]
fn shared_open_reads_and_refuses_append() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let mut store = open_store(&dir);
        append(&mut store, &[genesis()]);
    }
    let mut shared = match Store::open_shared(&dir) {
        Ok(store) => store,
        Err(_) => panic!("shared"),
    };
    assert_eq!(shared.frames(), &[vec![genesis()]]);
    match shared.append(&[add_kind()]) {
        Err(StoreError::ReadOnly) => {}
        _ => panic!("readonly"),
    }
    drop(shared);
}

#[test]
fn shared_open_refuses_torn_tail_without_truncate() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let mut store = open_store(&dir);
        append(&mut store, &[genesis()]);
    }
    let prefix = read_log(&dir);
    let torn = framed(&[add_kind()]);
    append_log(&dir, &torn[..3]);
    match Store::open_shared(&dir) {
        Err(StoreError::Torn) => {}
        _ => panic!("torn shared"),
    }
    let kept = read_log(&dir);
    assert_eq!(kept.len(), prefix.len() + 3);
    let store = open_store(&dir);
    assert_eq!(store.frames(), &[vec![genesis()]]);
    drop(store);
    assert_eq!(read_log(&dir), prefix);
}

fn assert_error_text(error: &StoreError, text: &str) {
    assert_eq!(error.to_string(), text);
    let _: &dyn std::error::Error = error;
}

#[test]
fn errors_implement_display_and_error() {
    assert_error_text(&StoreError::Locked, "locked");
    assert_error_text(&StoreError::BadVersion, "badVersion");
    assert_error_text(&StoreError::Torn, "torn");
    assert_error_text(&StoreError::Poisoned, "poisoned");
    assert_error_text(
        &StoreError::Sequence {
            expected: 2,
            actual: 1,
        },
        "sequence 1 expected 2",
    );
    let halt = StoreError::Corrupt {
        offset: 32,
        damage: Damage::BadChecksum,
    };
    assert_error_text(&halt, "badChecksum at 32");
    match std::error::Error::source(&halt) {
        Some(inner) => assert_eq!(inner.to_string(), "badChecksum"),
        None => panic!("source"),
    }
    let io = StoreError::Io {
        op: "write frame",
        source: std::io::Error::other("hidden"),
    };
    assert_error_text(&io, "io write frame");
    assert!(!io.to_string().contains("hidden"));
    match std::error::Error::source(&io) {
        Some(inner) => assert_eq!(inner.to_string(), "hidden"),
        None => panic!("io source"),
    }
}

#[test]
fn reopen_after_torn_recovery_is_idempotent() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let mut store = open_store(&dir);
        append(&mut store, &[genesis()]);
    }
    let torn = framed(&[add_kind()]);
    append_log(&dir, &torn[..torn.len() - 1]);
    {
        let store = open_store(&dir);
        assert_eq!(store.frames(), &[vec![genesis()]]);
    }
    let store = open_store(&dir);
    assert_eq!(store.frames(), &[vec![genesis()]]);
}

#[test]
fn log_file_starts_with_header_magic() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let _store = open_store(&dir);
    }
    let mut file = match fs::File::open(log_path(&dir)) {
        Ok(file) => file,
        Err(_) => panic!("log"),
    };
    let mut magic = [0u8; 8];
    if file.read_exact(&mut magic).is_err() {
        panic!("magic");
    }
    assert_eq!(&magic, b"FLYGRAPH");
    if file.seek(SeekFrom::Start(0)).is_err() {
        panic!("seek");
    }
}

#[test]
fn torn_first_frame_cuts_recover_empty_log() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let _store = open_store(&dir);
    }
    let header = read_log(&dir);
    let torn = framed(&[genesis()]);
    let mut cut = 1;
    while cut < torn.len() {
        write_log(&dir, &header);
        append_log(&dir, &torn[..cut]);
        let store = open_store(&dir);
        assert!(store.frames().is_empty());
        assert_eq!(store.halt(), None);
        drop(store);
        assert_eq!(read_log(&dir), header);
        cut += 1;
    }
}

#[test]
fn append_after_torn_recovery_uses_recovered_end() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let prefix = seeded(&dir);
    let torn = framed(&[add_kind()]);
    append_log(&dir, &torn[..torn.len() / 2]);
    let mut store = open_store(&dir);
    assert_eq!(store.frames(), &[vec![genesis()]]);
    assert_eq!(read_log(&dir), prefix);
    append(&mut store, &[add_kind()]);
    drop(store);
    let store = open_store(&dir);
    assert_eq!(store.frames(), &[vec![genesis()], vec![add_kind()]]);
    assert_eq!(store.halt(), None);
    drop(store);
}

#[test]
fn multi_event_batch_sequence_gap_is_refused() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let mut store = open_store(&dir);
    match store.append(&[genesis(), event(3, &[0x11])]) {
        Err(StoreError::Sequence {
            expected: 2,
            actual: 3,
        }) => {}
        _ => panic!("gap"),
    }
    assert!(store.frames().is_empty());
}

#[test]
fn seq_exhausted_is_refused() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let _store = open_store(&dir);
    }
    let mut bytes = encode_header(log_header()).to_vec();
    bytes.extend(framed(&[LogEvent {
        seq: u64::MAX,
        timestamp: 0,
        payload: vec![0x10],
    }]));
    write_log(&dir, &bytes);
    let mut store = open_store(&dir);
    assert_eq!(store.last_seq(), u64::MAX);
    match store.append(&[event(1, &[0x11])]) {
        Err(StoreError::SeqExhausted) => {}
        _ => panic!("exhausted"),
    }
}

#[test]
fn first_seq_zero_and_corrupt_header_crc_refuse() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let _store = open_store(&dir);
    }
    let zero = encode_header(Header { first_seq: 0 });
    write_log(&dir, &zero);
    match Store::open(&dir) {
        Err(StoreError::CorruptHeader) => {}
        _ => panic!("zero"),
    }
    assert_eq!(oracle::open_file(&zero), Err(HeaderError::CorruptHeader));
    assert_eq!(read_log(&dir), zero.to_vec());
    let mut bad_crc = encode_header(log_header());
    bad_crc[31] ^= 0xFF;
    write_log(&dir, &bad_crc);
    match Store::open(&dir) {
        Err(StoreError::CorruptHeader) => {}
        _ => panic!("crc"),
    }
    assert_eq!(oracle::open_file(&bad_crc), Err(HeaderError::CorruptHeader));
    assert_eq!(read_log(&dir), bad_crc.to_vec());
}

#[test]
fn shared_opens_can_coexist() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let mut store = open_store(&dir);
        append(&mut store, &[genesis()]);
    }
    let first = match Store::open_shared(&dir) {
        Ok(store) => store,
        Err(_) => panic!("shared a"),
    };
    let second = match Store::open_shared(&dir) {
        Ok(store) => store,
        Err(_) => panic!("shared b"),
    };
    assert_eq!(first.frames(), &[vec![genesis()]]);
    assert_eq!(second.frames(), &[vec![genesis()]]);
    drop(first);
    drop(second);
}

#[test]
fn shared_open_blocks_exclusive_try_open() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let mut store = open_store(&dir);
        append(&mut store, &[genesis()]);
    }
    let shared = match Store::open_shared(&dir) {
        Ok(store) => store,
        Err(_) => panic!("shared"),
    };
    match Store::try_open(&dir) {
        Err(StoreError::Locked) => {}
        Ok(_) => panic!("exclusive"),
        Err(_) => panic!("locked"),
    }
    drop(shared);
}

#[test]
fn blocking_open_waits_for_drop() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let store = open_store(&dir);
    let dir2 = dir.to_path_buf();
    let handle = thread::spawn(move || Store::open(&dir2));
    thread::sleep(Duration::from_millis(50));
    if handle.is_finished() {
        panic!("open finished");
    }
    drop(store);
    match handle.join() {
        Ok(Ok(opened)) => drop(opened),
        _ => panic!("block"),
    }
}

#[test]
fn open_shared_on_zero_byte_log_is_corrupt_header() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let _store = open_store(&dir);
    }
    write_log(&dir, &[]);
    match Store::open_shared(&dir) {
        Err(StoreError::CorruptHeader) => {}
        _ => panic!("zero shared"),
    }
}

#[test]
fn existing_zero_byte_log_is_corrupt_header_on_write_open() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let _store = open_store(&dir);
    }
    write_log(&dir, &[]);
    assert_eq!(oracle::open_file(&[]), Err(HeaderError::CorruptHeader));
    match Store::open(&dir) {
        Err(StoreError::CorruptHeader) => {}
        _ => panic!("zero open"),
    }
    assert_eq!(read_log(&dir), Vec::<u8>::new());
    match Store::try_open(&dir) {
        Err(StoreError::CorruptHeader) => {}
        _ => panic!("zero try_open"),
    }
    assert_eq!(read_log(&dir), Vec::<u8>::new());
    match Store::open_shared(&dir) {
        Err(StoreError::CorruptHeader) => {}
        _ => panic!("zero shared"),
    }
    assert_eq!(read_log(&dir), Vec::<u8>::new());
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
    match output {
        Ok(done) if done.status.success() => {}
        _ => panic!("child"),
    }
}

#[cfg(unix)]
fn poison_child() {
    let dir = match std::env::var_os("FLYGRAPH_POISON_DIR") {
        Some(path) => PathBuf::from(path),
        None => panic!("dir"),
    };
    let mut store = open_store(&dir);
    append(&mut store, &[genesis()]);
    let big = event(2, &[0x11; 2000]);
    match store.append(std::slice::from_ref(&big)) {
        Err(StoreError::Io { .. }) => {}
        Ok(()) => panic!("limit"),
        Err(_) => panic!("write"),
    }
    match store.append(&[add_kind()]) {
        Err(StoreError::Poisoned) => {}
        _ => panic!("poison"),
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
        Err(_) => panic!("empty dir error"),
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
    match output {
        Ok(done) if done.status.success() => {}
        _ => panic!("child"),
    }
    if tmp.path().join("lock").exists() {
        panic!("created lock");
    }
    if tmp.path().join("log").exists() {
        panic!("created log");
    }
}

#[test]
fn shared_open_refuses_missing_lock_without_creating_it() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let mut store = open_store(&dir);
        append(&mut store, &[genesis()]);
    }
    if fs::remove_file(lock_path(&dir)).is_err() {
        panic!("remove lock");
    }
    match Store::open_shared(&dir) {
        Err(StoreError::Io {
            op: "open lock", ..
        }) => {}
        Ok(_) => panic!("shared missing lock"),
        Err(_) => panic!("shared lock error"),
    }
    if lock_path(&dir).exists() {
        panic!("shared created lock");
    }
    let store = open_store(&dir);
    drop(store);
    if !lock_path(&dir).is_file() {
        panic!("write missing lock");
    }
}

#[test]
fn blocking_shared_open_waits_for_exclusive_lock() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    {
        let mut store = open_store(&dir);
        append(&mut store, &[genesis()]);
    }
    let store = open_store(&dir);
    let dir2 = dir.to_path_buf();
    let handle = thread::spawn(move || Store::open_shared(&dir2));
    thread::sleep(Duration::from_millis(50));
    if handle.is_finished() {
        panic!("shared finished");
    }
    drop(store);
    match handle.join() {
        Ok(Ok(opened)) => {
            assert_eq!(opened.frames(), &[vec![genesis()]]);
            drop(opened);
        }
        _ => panic!("shared wait"),
    }
}

#[test]
fn directory_log_path_is_io_error() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    if fs::create_dir_all(dir.join("log")).is_err() {
        panic!("log dir");
    }
    match Store::open(&dir) {
        Err(StoreError::Io { .. }) => {}
        Ok(_) => panic!("dir log open"),
        Err(_) => panic!("dir log error"),
    }
    match Store::try_open(&dir) {
        Err(StoreError::Io { .. }) => {}
        Ok(_) => panic!("dir log try"),
        Err(_) => panic!("dir log try error"),
    }
}

#[test]
fn enotdir_store_path_is_io_error() {
    let tmp = TempDir::new();
    if fs::create_dir_all(tmp.path()).is_err() {
        panic!("temp");
    }
    let file = tmp.path().join("file");
    if fs::write(&file, b"x").is_err() {
        panic!("file");
    }
    let nested = file.join("store");
    match Store::open(&nested) {
        Err(StoreError::Io { .. }) => {}
        Ok(_) => panic!("enotdir open"),
        Err(_) => panic!("enotdir open error"),
    }
    match Store::try_open(&nested) {
        Err(StoreError::Io { .. }) => {}
        Ok(_) => panic!("enotdir try"),
        Err(_) => panic!("enotdir try error"),
    }
    match Store::open_shared(&nested) {
        Err(StoreError::Io { .. }) => {}
        Ok(_) => panic!("enotdir shared"),
        Err(_) => panic!("enotdir shared error"),
    }
}

#[test]
fn leftover_header_tmp_does_not_block_create() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    if fs::create_dir_all(&dir).is_err() {
        panic!("dir");
    }
    if fs::write(dir.join("log.tmp"), b"partial").is_err() {
        panic!("tmp");
    }
    let store = open_store(&dir);
    assert!(store.is_empty());
    assert_eq!(store.len(), HEADER_LEN as u64);
    drop(store);
    let bytes = read_log(&dir);
    assert_eq!(bytes.len(), HEADER_LEN);
    assert_ready(&bytes, &[]);
    if dir.join("log.tmp").exists() {
        panic!("tmp remains");
    }
}

#[test]
fn new_log_header_matches_oracle_empty_file_refusal() {
    let tmp = TempDir::new();
    let dir = tmp.path().to_path_buf();
    let store = open_store(&dir);
    drop(store);
    let bytes = read_log(&dir);
    assert_eq!(bytes.len(), HEADER_LEN);
    assert_ready(&bytes, &[]);
    assert_eq!(oracle::open_file(&[]), Err(HeaderError::CorruptHeader));
}
