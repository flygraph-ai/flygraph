use flygraph_tests::oracle::{
    Damage, FORMAT_VERSION, HEADER_LEN, HeaderError, LEGACY_MAGIC, LogEvent, MAX_PAYLOAD, Op,
    Opened, Record, decode_header, decode_record, encode_file, encode_frame, encode_header,
    encode_header_v, encode_record, open_file, open_log,
};

fn hex(text: &str) -> Vec<u8> {
    let raw = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < raw.len() {
        out.push((nibble(raw[i]) << 4) | nibble(raw[i + 1]));
        i += 2;
    }
    out
}

fn nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

fn flip(bytes: &[u8], offset: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    out[offset] ^= 0xFF;
    out
}

fn genesis_event() -> LogEvent {
    LogEvent {
        seq: 1,
        timestamp: 0,
        payload: vec![0x10],
    }
}

fn add_kind_event() -> LogEvent {
    LogEvent {
        seq: 2,
        timestamp: 1,
        payload: hex("11010000006b"),
    }
}

fn halted_damage(opened: Opened) -> Damage {
    match opened {
        Opened::Halted { damage, .. } => damage,
        Opened::Ready { .. } => panic!("expected halt"),
    }
}

fn ready_kept(opened: Opened) -> Vec<u8> {
    match opened {
        Opened::Ready { kept, .. } => kept,
        Opened::Halted { .. } => panic!("expected ready"),
    }
}

#[test]
fn header_golden_bytes() {
    let golden = hex("464c5947524150480200000000000000010000000000000000000000379886b4");
    assert_eq!(encode_header().as_slice(), golden.as_slice());
    assert_eq!(golden.len(), HEADER_LEN);
    match decode_header(&golden) {
        Ok((seq, rest)) => {
            assert_eq!(seq, 1);
            assert!(rest.is_empty());
        }
        Err(_) => panic!("header"),
    }
}

#[test]
fn header_single_byte_flips_refused() {
    let golden = encode_header();
    let mut offset = 0;
    while offset < HEADER_LEN {
        let damaged = flip(&golden, offset);
        match decode_header(&damaged) {
            Err(HeaderError::CorruptHeader) | Err(HeaderError::BadVersion) => {}
            Ok(_) => panic!("flip accepted"),
        }
        offset += 1;
    }
}

#[test]
fn header_short_legacy_and_versions() {
    let golden = encode_header();
    assert_eq!(
        decode_header(&golden[..31]),
        Err(HeaderError::CorruptHeader)
    );
    let mut legacy = golden.to_vec();
    legacy[..8].copy_from_slice(&LEGACY_MAGIC);
    assert_eq!(decode_header(&legacy), Err(HeaderError::CorruptHeader));
    let v0 = encode_header_v(0, 1);
    assert_eq!(decode_header(&v0), Err(HeaderError::BadVersion));
    let v1 = encode_header_v(1, 1);
    assert_eq!(decode_header(&v1), Err(HeaderError::BadVersion));
    let v1_golden = hex("464c5947524150480100000000000000010000000000000000000000f08042ed");
    assert_eq!(v1.as_slice(), v1_golden.as_slice());
    assert_eq!(decode_header(&v1_golden), Err(HeaderError::BadVersion));
    assert_eq!(FORMAT_VERSION, 2);
}

#[test]
fn frame_single_and_multi_event_goldens() {
    let single = encode_frame(&[genesis_event()]);
    assert_eq!(
        single,
        hex("19000000a433028a0100000001000000000000000000000000000000010000001033a1c016")
    );
    let multi = encode_frame(&[genesis_event(), add_kind_event()]);
    assert_eq!(
        multi,
        hex(
            "330000004867041402000000010000000000000000000000000000000100000010020000000000000001000000000000000600000011010000006b7a8c2f6d"
        )
    );
    match open_log(&single) {
        Opened::Ready { batches, kept } => {
            assert_eq!(batches.len(), 1);
            assert_eq!(kept, single);
        }
        Opened::Halted { .. } => panic!("single"),
    }
    match open_log(&multi) {
        Opened::Ready { batches, .. } => assert_eq!(batches[0].len(), 2),
        Opened::Halted { .. } => panic!("multi"),
    }
}

#[test]
fn frame_len_flips_are_bad_length_checksum() {
    let frame = encode_frame(&[genesis_event()]);
    let mut offset = 0;
    while offset < 8 {
        let damaged = flip(&frame, offset);
        assert_eq!(halted_damage(open_log(&damaged)), Damage::BadLengthChecksum);
        offset += 1;
    }
    let truncated = flip(&frame, 0);
    assert_eq!(
        halted_damage(open_log(&truncated[..8])),
        Damage::BadLengthChecksum
    );
}

#[test]
fn frame_out_of_range_len_is_bad_length() {
    let mut frame = Vec::new();
    let len = 3u32;
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&flygraph_tests::oracle::crc32c(&len.to_le_bytes()).to_le_bytes());
    frame.extend_from_slice(&[0, 0, 0]);
    frame.extend_from_slice(&flygraph_tests::oracle::crc32c(&[0, 0, 0]).to_le_bytes());
    assert_eq!(halted_damage(open_log(&frame)), Damage::BadLength);
    let big = 16_777_217u32;
    let mut over = Vec::new();
    over.extend_from_slice(&big.to_le_bytes());
    over.extend_from_slice(&flygraph_tests::oracle::crc32c(&big.to_le_bytes()).to_le_bytes());
    over.extend(vec![0u8; 8]);
    assert_eq!(halted_damage(open_log(&over)), Damage::BadLength);
}

#[test]
fn frame_torn_tails_are_truncated() {
    let frame = encode_frame(&[genesis_event()]);
    let prefix = encode_frame(&[genesis_event()]);
    let mut short = prefix.clone();
    short.extend_from_slice(&frame[..7]);
    assert_eq!(ready_kept(open_log(&short)), prefix);
    let mut partial = prefix.clone();
    partial.extend_from_slice(&frame[..frame.len() - 1]);
    assert_eq!(ready_kept(open_log(&partial)), prefix);
    assert_eq!(ready_kept(open_log(&frame[..7])), Vec::<u8>::new());
}

#[test]
fn eight_zero_bytes_are_bad_length_checksum() {
    let zeros = vec![0u8; 8];
    assert_eq!(halted_damage(open_log(&zeros)), Damage::BadLengthChecksum);
    let more = vec![0u8; 16];
    assert_eq!(halted_damage(open_log(&more)), Damage::BadLengthChecksum);
}

#[test]
fn frame_body_flips_are_bad_checksum() {
    let frame = encode_frame(&[genesis_event()]);
    let mut offset = 8;
    while offset < frame.len() {
        let damaged = flip(&frame, offset);
        assert_eq!(halted_damage(open_log(&damaged)), Damage::BadChecksum);
        offset += 1;
    }
}

#[test]
fn frame_zero_events_and_trailing_bytes_are_bad_body() {
    let empty_body = 0u32.to_le_bytes().to_vec();
    let mut zero = Vec::new();
    let len = 4u32;
    zero.extend_from_slice(&len.to_le_bytes());
    zero.extend_from_slice(&flygraph_tests::oracle::crc32c(&len.to_le_bytes()).to_le_bytes());
    zero.extend_from_slice(&empty_body);
    zero.extend_from_slice(&flygraph_tests::oracle::crc32c(&empty_body).to_le_bytes());
    assert_eq!(halted_damage(open_log(&zero)), Damage::BadBody);
    let mut trailing_body = flygraph_tests::oracle::frame_body(&[genesis_event()]);
    trailing_body.push(0);
    let mut trailing = Vec::new();
    let tlen = trailing_body.len() as u32;
    trailing.extend_from_slice(&tlen.to_le_bytes());
    trailing.extend_from_slice(&flygraph_tests::oracle::crc32c(&tlen.to_le_bytes()).to_le_bytes());
    trailing.extend_from_slice(&trailing_body);
    trailing.extend_from_slice(&flygraph_tests::oracle::crc32c(&trailing_body).to_le_bytes());
    assert_eq!(halted_damage(open_log(&trailing)), Damage::BadBody);
}

#[test]
fn file_open_roundtrip() {
    let file = encode_file(&[vec![genesis_event()]]);
    match open_file(&file) {
        Ok(Opened::Ready { batches, kept }) => {
            assert_eq!(batches.len(), 1);
            assert_eq!(kept, file);
        }
        _ => panic!("file"),
    }
}

#[test]
fn file_open_halt_offset_includes_header() {
    let mut file = encode_file(&[vec![genesis_event()]]);
    let frame_len = encode_frame(&[genesis_event()]).len();
    file.extend_from_slice(&[0u8; 8]);
    match open_file(&file) {
        Ok(Opened::Halted {
            batches,
            offset,
            damage,
        }) => {
            assert_eq!(batches.len(), 1);
            assert_eq!(offset, HEADER_LEN + frame_len);
            assert_eq!(damage, Damage::BadLengthChecksum);
        }
        _ => panic!("halt"),
    }
}

#[test]
fn file_open_refuses_first_seq_other_than_one() {
    let header = encode_header_v(FORMAT_VERSION, 2);
    match decode_header(&header) {
        Ok((seq, rest)) => {
            assert_eq!(seq, 2);
            assert!(rest.is_empty());
        }
        Err(_) => panic!("decode"),
    }
    assert_eq!(open_file(&header), Err(HeaderError::CorruptHeader));
}

fn assert_record(bytes: &[u8], record: Record) {
    assert_eq!(encode_record(&record), bytes);
    assert_eq!(decode_record(bytes), Some(record));
}

#[test]
fn payload_goldens_for_all_ops() {
    assert_record(&hex("10"), Record::Genesis);
    assert_record(
        &hex("1100000000"),
        Record::Op(Op::AddKind {
            kind: String::new(),
        }),
    );
    assert_record(
        &hex("11010000006b"),
        Record::Op(Op::AddKind {
            kind: "k".to_string(),
        }),
    );
    assert_record(
        &hex("12010000006b"),
        Record::Op(Op::RetireKind {
            kind: "k".to_string(),
        }),
    );
    assert_record(
        &hex("1300010000006b00"),
        Record::Op(Op::CreateNode {
            key: None,
            kind: "k".to_string(),
            value: None,
        }),
    );
    assert_record(
        &hex("1300010000006b0100000000"),
        Record::Op(Op::CreateNode {
            key: None,
            kind: "k".to_string(),
            value: Some(String::new()),
        }),
    );
    assert_record(
        &hex("1300010000006b010100000076"),
        Record::Op(Op::CreateNode {
            key: None,
            kind: "k".to_string(),
            value: Some("v".to_string()),
        }),
    );
    assert_record(
        &hex("140300000000000000010000006b00"),
        Record::Op(Op::SetNodeKind {
            node: 3,
            kind: "k".to_string(),
            value: None,
        }),
    );
    assert_record(
        &hex("150300000000000000010000006b"),
        Record::Op(Op::UnsetNodeKind {
            node: 3,
            kind: "k".to_string(),
        }),
    );
    assert_record(
        &hex("160300000000000000"),
        Record::Op(Op::RetireNode { node: 3 }),
    );
    assert_record(
        &hex("17030000000000000004000000000000000100000065"),
        Record::Op(Op::CreateEdge {
            src: 3,
            dst: 4,
            kind: "e".to_string(),
        }),
    );
    assert_record(
        &hex("1805000000000000000100000065"),
        Record::Op(Op::LabelEdge {
            edge: 5,
            kind: "e".to_string(),
        }),
    );
    assert_record(
        &hex("190500000000000000"),
        Record::Op(Op::RetireEdge { edge: 5 }),
    );
    assert_record(
        &hex("1a0300000000000000000000000a00000000000000"),
        Record::Op(Op::AcquireClaim {
            node: 3,
            holder: String::new(),
            expires_at: 10,
        }),
    );
    assert_record(
        &hex("1a030000000000000001000000680a00000000000000"),
        Record::Op(Op::AcquireClaim {
            node: 3,
            holder: "h".to_string(),
            expires_at: 10,
        }),
    );
    assert_record(
        &hex("1b0700000000000000"),
        Record::Op(Op::RetireClaim { claim: 7 }),
    );
    assert_record(
        &hex("1c070000000000000001000000681400000000000000"),
        Record::Op(Op::TransferClaim {
            old: 7,
            holder: "h".to_string(),
            expires_at: 20,
        }),
    );
    assert_record(
        &hex("1110000000666c7967726170683a72657469726564"),
        Record::Op(Op::AddKind {
            kind: "flygraph:retired".to_string(),
        }),
    );
    assert_record(
        &hex("110e000000666c7967726170683a6c65617365"),
        Record::Op(Op::AddKind {
            kind: "flygraph:lease".to_string(),
        }),
    );
}

#[test]
fn payload_refusals() {
    let mut trailing = hex("10");
    trailing.push(0);
    assert_eq!(decode_record(&trailing), None);
    assert_eq!(decode_record(&hex("1101000000ff")), None);
    assert_eq!(decode_record(&hex("1300010000006b02")), None);
    assert_eq!(decode_record(&hex("1300010000006b020100000076")), None);
    assert_eq!(
        decode_record(&hex("140300000000000000010000006b020100000076")),
        None
    );
    assert_eq!(decode_record(&hex("1603000000")), None);
    let huge = vec![0x10; MAX_PAYLOAD + 1];
    assert_eq!(decode_record(&huge), None);
    let max_ok = {
        let mut payload = vec![0x11];
        let kind_len = MAX_PAYLOAD - 5;
        payload.extend_from_slice(&(kind_len as u32).to_le_bytes());
        payload.extend(vec![b'a'; kind_len]);
        payload
    };
    assert_eq!(max_ok.len(), MAX_PAYLOAD);
    assert!(decode_record(&max_ok).is_some());
}
