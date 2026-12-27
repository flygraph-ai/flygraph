use flygraph_spec::{
    ClaimId, CodecError, Damage, EdgeId, FORMAT_VERSION, FrameRead, HEADER_LEN, Header,
    HeaderError, LEGACY_MAGIC, LogEvent, MAX_PAYLOAD, NodeId, Op, Record, crc32c, decode_header,
    decode_record, encode_frame, encode_header, encode_header_version, encode_record, log_header,
    op_size, read_frame,
};
use flygraph_tests::oracle::{
    self, Damage as OracleDamage, HeaderError as OracleHeaderError, LogEvent as OracleEvent,
    Op as OracleOp, Opened, Record as OracleRecord,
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

fn encoded(record: &Record) -> Vec<u8> {
    match encode_record(record) {
        Ok(bytes) => bytes,
        Err(_) => panic!("encode"),
    }
}

fn framed(events: &[LogEvent]) -> Vec<u8> {
    match encode_frame(events) {
        Ok(bytes) => bytes,
        Err(_) => panic!("frame"),
    }
}

fn to_oracle_op(op: &Op) -> OracleOp {
    match op {
        Op::AddKind { kind } => OracleOp::AddKind { kind: kind.clone() },
        Op::RetireKind { kind } => OracleOp::RetireKind { kind: kind.clone() },
        Op::CreateNode { key, kind, value } => OracleOp::CreateNode {
            key: key.clone(),
            kind: kind.clone(),
            value: value.clone(),
        },
        Op::SetNodeKind { node, kind, value } => OracleOp::SetNodeKind {
            node: node.get(),
            kind: kind.clone(),
            value: value.clone(),
        },
        Op::UnsetNodeKind { node, kind } => OracleOp::UnsetNodeKind {
            node: node.get(),
            kind: kind.clone(),
        },
        Op::RetireNode { node } => OracleOp::RetireNode { node: node.get() },
        Op::CreateEdge { src, dst, kind } => OracleOp::CreateEdge {
            src: src.get(),
            dst: dst.get(),
            kind: kind.clone(),
        },
        Op::LabelEdge { edge, kind } => OracleOp::LabelEdge {
            edge: edge.get(),
            kind: kind.clone(),
        },
        Op::RetireEdge { edge } => OracleOp::RetireEdge { edge: edge.get() },
        Op::AcquireClaim {
            node,
            holder,
            expires_at,
        } => OracleOp::AcquireClaim {
            node: node.get(),
            holder: holder.clone(),
            expires_at: *expires_at,
        },
        Op::RetireClaim { claim } => OracleOp::RetireClaim { claim: claim.get() },
        Op::TransferClaim {
            old,
            holder,
            expires_at,
        } => OracleOp::TransferClaim {
            old: old.get(),
            holder: holder.clone(),
            expires_at: *expires_at,
        },
    }
}

fn to_oracle_record(record: &Record) -> OracleRecord {
    match record {
        Record::Genesis => OracleRecord::Genesis,
        Record::Op(op) => OracleRecord::Op(to_oracle_op(op)),
    }
}

fn from_oracle_op(op: &OracleOp) -> Op {
    match op {
        OracleOp::AddKind { kind } => Op::AddKind { kind: kind.clone() },
        OracleOp::RetireKind { kind } => Op::RetireKind { kind: kind.clone() },
        OracleOp::CreateNode { key, kind, value } => Op::CreateNode {
            key: key.clone(),
            kind: kind.clone(),
            value: value.clone(),
        },
        OracleOp::SetNodeKind { node, kind, value } => Op::SetNodeKind {
            node: NodeId::new(*node),
            kind: kind.clone(),
            value: value.clone(),
        },
        OracleOp::UnsetNodeKind { node, kind } => Op::UnsetNodeKind {
            node: NodeId::new(*node),
            kind: kind.clone(),
        },
        OracleOp::RetireNode { node } => Op::RetireNode {
            node: NodeId::new(*node),
        },
        OracleOp::CreateEdge { src, dst, kind } => Op::CreateEdge {
            src: NodeId::new(*src),
            dst: NodeId::new(*dst),
            kind: kind.clone(),
        },
        OracleOp::LabelEdge { edge, kind } => Op::LabelEdge {
            edge: EdgeId::new(*edge),
            kind: kind.clone(),
        },
        OracleOp::RetireEdge { edge } => Op::RetireEdge {
            edge: EdgeId::new(*edge),
        },
        OracleOp::AcquireClaim {
            node,
            holder,
            expires_at,
        } => Op::AcquireClaim {
            node: NodeId::new(*node),
            holder: holder.clone(),
            expires_at: *expires_at,
        },
        OracleOp::RetireClaim { claim } => Op::RetireClaim {
            claim: ClaimId::new(*claim),
        },
        OracleOp::TransferClaim {
            old,
            holder,
            expires_at,
        } => Op::TransferClaim {
            old: ClaimId::new(*old),
            holder: holder.clone(),
            expires_at: *expires_at,
        },
    }
}

fn from_oracle_record(record: &OracleRecord) -> Record {
    match record {
        OracleRecord::Genesis => Record::Genesis,
        OracleRecord::Op(op) => Record::Op(from_oracle_op(op)),
    }
}

fn to_oracle_event(event: &LogEvent) -> OracleEvent {
    OracleEvent {
        seq: event.seq,
        timestamp: event.timestamp,
        payload: event.payload.clone(),
    }
}

fn from_oracle_event(event: &OracleEvent) -> LogEvent {
    LogEvent {
        seq: event.seq,
        timestamp: event.timestamp,
        payload: event.payload.clone(),
    }
}

fn map_header_error(error: HeaderError) -> OracleHeaderError {
    match error {
        HeaderError::CorruptHeader => OracleHeaderError::CorruptHeader,
        HeaderError::BadVersion => OracleHeaderError::BadVersion,
    }
}

fn map_damage(damage: Damage) -> OracleDamage {
    match damage {
        Damage::BadLengthChecksum => OracleDamage::BadLengthChecksum,
        Damage::BadLength => OracleDamage::BadLength,
        Damage::BadChecksum => OracleDamage::BadChecksum,
        Damage::BadBody => OracleDamage::BadBody,
    }
}

fn assert_header_eq(bytes: &[u8]) {
    match (decode_header(bytes), oracle::decode_header(bytes)) {
        (Ok((header, rest)), Ok((seq, oracle_rest))) => {
            assert_eq!(header.first_seq, seq);
            assert_eq!(rest, oracle_rest);
        }
        (Err(error), Err(oracle_error)) => assert_eq!(map_header_error(error), oracle_error),
        _ => panic!("header mismatch"),
    }
}

fn assert_record_eq(bytes: &[u8]) {
    match (decode_record(bytes), oracle::decode_record(bytes)) {
        (Ok(record), Some(oracle_record)) => {
            assert_eq!(record, from_oracle_record(&oracle_record));
            assert_eq!(encoded(&record), bytes);
            assert_eq!(oracle::encode_record(&oracle_record), bytes);
        }
        (Err(error), None) => assert_codec_variant(error),
        _ => panic!("record mismatch"),
    }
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

fn all_records() -> Vec<Record> {
    vec![
        Record::Genesis,
        Record::Op(Op::AddKind {
            kind: String::new(),
        }),
        Record::Op(Op::AddKind {
            kind: "k".to_string(),
        }),
        Record::Op(Op::RetireKind {
            kind: "k".to_string(),
        }),
        Record::Op(Op::CreateNode {
            key: None,
            kind: "k".to_string(),
            value: None,
        }),
        Record::Op(Op::CreateNode {
            key: None,
            kind: "k".to_string(),
            value: Some(String::new()),
        }),
        Record::Op(Op::CreateNode {
            key: None,
            kind: "k".to_string(),
            value: Some("v".to_string()),
        }),
        Record::Op(Op::SetNodeKind {
            node: NodeId::new(3),
            kind: "k".to_string(),
            value: None,
        }),
        Record::Op(Op::UnsetNodeKind {
            node: NodeId::new(3),
            kind: "k".to_string(),
        }),
        Record::Op(Op::RetireNode {
            node: NodeId::new(3),
        }),
        Record::Op(Op::CreateEdge {
            src: NodeId::new(3),
            dst: NodeId::new(4),
            kind: "e".to_string(),
        }),
        Record::Op(Op::LabelEdge {
            edge: EdgeId::new(5),
            kind: "e".to_string(),
        }),
        Record::Op(Op::RetireEdge {
            edge: EdgeId::new(5),
        }),
        Record::Op(Op::AcquireClaim {
            node: NodeId::new(3),
            holder: String::new(),
            expires_at: 10,
        }),
        Record::Op(Op::AcquireClaim {
            node: NodeId::new(3),
            holder: "h".to_string(),
            expires_at: 10,
        }),
        Record::Op(Op::RetireClaim {
            claim: ClaimId::new(7),
        }),
        Record::Op(Op::TransferClaim {
            old: ClaimId::new(7),
            holder: "h".to_string(),
            expires_at: 20,
        }),
        Record::Op(Op::AddKind {
            kind: "flygraph:retired".to_string(),
        }),
        Record::Op(Op::AddKind {
            kind: "flygraph:lease".to_string(),
        }),
    ]
}

#[test]
fn crc32c_matches_oracle_and_lean_vector() {
    assert_eq!(crc32c(b"123456789"), 0xE306_9283);
    assert_eq!(crc32c(b"123456789"), oracle::crc32c(b"123456789"));
    assert_eq!(crc32c(&[]), oracle::crc32c(&[]));
    assert_eq!(crc32c(&[0, 1, 2, 255]), oracle::crc32c(&[0, 1, 2, 255]));
}

#[test]
fn header_golden_matches_oracle() {
    let golden = hex("464c5947524150480200000000000000010000000000000000000000379886b4");
    assert_eq!(encode_header(log_header()).as_slice(), golden.as_slice());
    assert_eq!(oracle::encode_header().as_slice(), golden.as_slice());
    assert_eq!(golden.len(), HEADER_LEN);
    assert_header_eq(&golden);
    match decode_header(&golden) {
        Ok((header, rest)) => {
            assert_eq!(header, log_header());
            assert!(rest.is_empty());
        }
        Err(_) => panic!("header"),
    }
}

fn assert_v1_header_golden() {
    let v1 = encode_header_version(1, log_header());
    let v1_golden = hex("464c5947524150480100000000000000010000000000000000000000f08042ed");
    assert_eq!(v1.as_slice(), v1_golden.as_slice());
    assert_eq!(
        oracle::encode_header_v(1, 1).as_slice(),
        v1_golden.as_slice()
    );
    assert_eq!(decode_header(&v1), Err(HeaderError::BadVersion));
    assert_eq!(decode_header(&v1_golden), Err(HeaderError::BadVersion));
    assert_header_eq(&v1);
    assert_header_eq(&v1_golden);
}

#[test]
fn header_refusals_match_oracle() {
    let golden = encode_header(log_header());
    assert_header_eq(&golden[..31]);
    let mut legacy = golden.to_vec();
    legacy[..8].copy_from_slice(&LEGACY_MAGIC);
    assert_eq!(decode_header(&legacy), Err(HeaderError::CorruptHeader));
    assert_header_eq(&legacy);
    let v0 = encode_header_version(0, log_header());
    assert_eq!(decode_header(&v0), Err(HeaderError::BadVersion));
    assert_header_eq(&v0);
    assert_v1_header_golden();
    assert_eq!(FORMAT_VERSION, 2);
    let zero = encode_header(Header { first_seq: 0 });
    assert_eq!(decode_header(&zero), Err(HeaderError::CorruptHeader));
    assert_header_eq(&zero);
    let other = encode_header(Header { first_seq: 2 });
    match decode_header(&other) {
        Ok((header, rest)) => {
            assert_eq!(header.first_seq, 2);
            assert!(rest.is_empty());
        }
        Err(_) => panic!("seq 2"),
    }
    assert_header_eq(&other);
}

#[test]
fn header_single_byte_flips_match_oracle() {
    let golden = encode_header(log_header());
    let mut offset = 0;
    while offset < HEADER_LEN {
        let damaged = flip(&golden, offset);
        match decode_header(&damaged) {
            Err(HeaderError::CorruptHeader) => {}
            Err(HeaderError::BadVersion) => {}
            Ok(_) => panic!("flip accepted"),
        }
        assert_header_eq(&damaged);
        offset += 1;
    }
}

#[test]
fn payload_goldens_match_oracle() {
    let goldens = [
        hex("10"),
        hex("1100000000"),
        hex("11010000006b"),
        hex("12010000006b"),
        hex("1300010000006b00"),
        hex("1300010000006b0100000000"),
        hex("1300010000006b010100000076"),
        hex("140300000000000000010000006b00"),
        hex("150300000000000000010000006b"),
        hex("160300000000000000"),
        hex("17030000000000000004000000000000000100000065"),
        hex("1805000000000000000100000065"),
        hex("190500000000000000"),
        hex("1a0300000000000000000000000a00000000000000"),
        hex("1a030000000000000001000000680a00000000000000"),
        hex("1b0700000000000000"),
        hex("1c070000000000000001000000681400000000000000"),
        hex("1110000000666c7967726170683a72657469726564"),
        hex("110e000000666c7967726170683a6c65617365"),
    ];
    let records = all_records();
    assert_eq!(goldens.len(), records.len());
    let mut i = 0;
    while i < records.len() {
        let bytes = encoded(&records[i]);
        assert_eq!(bytes, goldens[i]);
        assert_eq!(bytes, oracle::encode_record(&to_oracle_record(&records[i])));
        assert_record_eq(&bytes);
        match decode_record(&bytes) {
            Ok(decoded) => assert_eq!(decoded, records[i]),
            Err(_) => panic!("decode"),
        }
        i += 1;
    }
}

fn assert_codec_variant(error: CodecError) {
    match error {
        CodecError::TooLarge
        | CodecError::Empty
        | CodecError::InvalidTag
        | CodecError::Truncated
        | CodecError::InvalidUtf8
        | CodecError::InvalidOption
        | CodecError::TrailingBytes => {}
    }
}

fn refuse(bytes: &[u8], error: CodecError) {
    assert_eq!(decode_record(bytes), Err(error));
    assert_record_eq(bytes);
}

fn max_kind_payload() -> Vec<u8> {
    let mut payload = vec![0x11];
    let kind_len = MAX_PAYLOAD - 5;
    payload.extend_from_slice(&(kind_len as u32).to_le_bytes());
    payload.extend(vec![b'a'; kind_len]);
    payload
}

#[test]
fn payload_refusals_match_oracle() {
    let mut trailing = hex("10");
    trailing.push(0);
    refuse(&trailing, CodecError::TrailingBytes);
    refuse(&hex("1101000000ff"), CodecError::InvalidUtf8);
    refuse(&hex("1300010000006b02"), CodecError::InvalidOption);
    refuse(
        &hex("1300010000006b020100000076"),
        CodecError::InvalidOption,
    );
    refuse(
        &hex("140300000000000000010000006b020100000076"),
        CodecError::InvalidOption,
    );
    refuse(&hex("1603000000"), CodecError::Truncated);
    refuse(&[], CodecError::Empty);
    refuse(&[0x00], CodecError::InvalidTag);
    refuse(&[0x1D], CodecError::InvalidTag);
    let huge = vec![0x10; MAX_PAYLOAD + 1];
    refuse(&huge, CodecError::TooLarge);
    let max_ok = max_kind_payload();
    assert_eq!(max_ok.len(), MAX_PAYLOAD);
    assert!(decode_record(&max_ok).is_ok());
    assert_record_eq(&max_ok);
}

#[test]
fn encode_record_refuses_payloads_over_max() {
    let over = Record::Op(Op::AddKind {
        kind: "a".repeat(MAX_PAYLOAD),
    });
    assert_eq!(encode_record(&over), Err(CodecError::TooLarge));
    let at_limit = Record::Op(Op::AddKind {
        kind: "a".repeat(MAX_PAYLOAD - 5),
    });
    match encode_record(&at_limit) {
        Ok(bytes) => assert_eq!(bytes.len(), MAX_PAYLOAD),
        Err(_) => panic!("limit"),
    }
}

#[test]
fn op_size_matches_oracle() {
    for record in all_records() {
        match record {
            Record::Genesis => assert_eq!(encoded(&Record::Genesis).len(), 1),
            Record::Op(op) => {
                assert_eq!(op_size(&op), oracle::op_size(&to_oracle_op(&op)));
                assert_eq!(encoded(&Record::Op(op.clone())).len(), op_size(&op));
            }
        }
    }
}

fn assert_got_count(bytes: &[u8], count: usize) {
    match read_frame(bytes) {
        FrameRead::Got { events, rest } => {
            assert_eq!(events.len(), count);
            assert!(rest.is_empty());
        }
        _ => panic!("got"),
    }
}

#[test]
fn frame_goldens_match_oracle() {
    let single = framed(&[genesis_event()]);
    assert_eq!(
        single,
        hex("19000000a433028a0100000001000000000000000000000000000000010000001033a1c016")
    );
    assert_eq!(
        single,
        oracle::encode_frame(&[to_oracle_event(&genesis_event())])
    );
    let multi = framed(&[genesis_event(), add_kind_event()]);
    assert_eq!(
        multi,
        hex(
            "330000004867041402000000010000000000000000000000000000000100000010020000000000000001000000000000000600000011010000006b7a8c2f6d"
        )
    );
    assert_eq!(
        multi,
        oracle::encode_frame(&[
            to_oracle_event(&genesis_event()),
            to_oracle_event(&add_kind_event()),
        ])
    );
    assert_got_count(&single, 1);
    assert_got_count(&multi, 2);
}

fn assert_empty_ready(opened: Opened) {
    match opened {
        Opened::Ready { batches, kept } => {
            assert!(batches.is_empty());
            assert!(kept.is_empty());
        }
        Opened::Halted { .. } => panic!("ready"),
    }
}

fn assert_halted(opened: Opened, damage: Damage) {
    match opened {
        Opened::Halted {
            damage: oracle_damage,
            batches,
            offset,
        } => {
            assert!(batches.is_empty());
            assert_eq!(offset, 0);
            assert_eq!(map_damage(damage), oracle_damage);
        }
        Opened::Ready { .. } => panic!("halt"),
    }
}

fn assert_got(bytes: &[u8], events: Vec<LogEvent>, rest: &[u8], opened: Opened) {
    match opened {
        Opened::Ready { batches, kept } => {
            assert_eq!(batches.len(), 1);
            let mapped: Vec<LogEvent> = batches[0].iter().map(from_oracle_event).collect();
            assert_eq!(events, mapped);
            assert!(rest.is_empty());
            assert_eq!(kept, bytes);
        }
        Opened::Halted { .. } => panic!("got"),
    }
}

fn assert_frame_open(bytes: &[u8]) {
    let opened = oracle::open_log(bytes);
    match read_frame(bytes) {
        FrameRead::Eof | FrameRead::Torn => assert_empty_ready(opened),
        FrameRead::Corrupt(damage) => assert_halted(opened, damage),
        FrameRead::Got { events, rest } => assert_got(bytes, events, rest, opened),
    }
}

#[test]
fn frame_damage_and_torn_match_oracle() {
    let frame = framed(&[genesis_event()]);
    let mut offset = 0;
    while offset < 8 {
        assert_frame_open(&flip(&frame, offset));
        offset += 1;
    }
    let truncated = flip(&frame, 0);
    assert_frame_open(&truncated[..8]);
    offset = 8;
    while offset < frame.len() {
        assert_frame_open(&flip(&frame, offset));
        offset += 1;
    }
    assert_frame_open(&frame[..7]);
    assert_frame_open(&frame[..frame.len() - 1]);
    assert_frame_open(&[0u8; 8]);
    assert_frame_open(&[0u8; 16]);
    assert_eq!(read_frame(&[]), FrameRead::Eof);
}

#[test]
fn frame_bad_length_and_bad_body_match_oracle() {
    let mut short = Vec::new();
    let len = 3u32;
    short.extend_from_slice(&len.to_le_bytes());
    short.extend_from_slice(&crc32c(&len.to_le_bytes()).to_le_bytes());
    short.extend_from_slice(&[0, 0, 0]);
    short.extend_from_slice(&crc32c(&[0, 0, 0]).to_le_bytes());
    assert_eq!(read_frame(&short), FrameRead::Corrupt(Damage::BadLength));
    assert_frame_open(&short);
    let big = 16_777_217u32;
    let mut over = Vec::new();
    over.extend_from_slice(&big.to_le_bytes());
    over.extend_from_slice(&crc32c(&big.to_le_bytes()).to_le_bytes());
    over.extend(vec![0u8; 8]);
    assert_eq!(read_frame(&over), FrameRead::Corrupt(Damage::BadLength));
    assert_frame_open(&over);
    let empty_body = 0u32.to_le_bytes().to_vec();
    let mut zero = Vec::new();
    let zlen = 4u32;
    zero.extend_from_slice(&zlen.to_le_bytes());
    zero.extend_from_slice(&crc32c(&zlen.to_le_bytes()).to_le_bytes());
    zero.extend_from_slice(&empty_body);
    zero.extend_from_slice(&crc32c(&empty_body).to_le_bytes());
    assert_eq!(read_frame(&zero), FrameRead::Corrupt(Damage::BadBody));
    assert_frame_open(&zero);
    let mut trailing_body = match flygraph_spec::frame_body(&[genesis_event()]) {
        Ok(body) => body,
        Err(_) => panic!("body"),
    };
    trailing_body.push(0);
    let mut trailing = Vec::new();
    let tlen = trailing_body.len() as u32;
    trailing.extend_from_slice(&tlen.to_le_bytes());
    trailing.extend_from_slice(&crc32c(&tlen.to_le_bytes()).to_le_bytes());
    trailing.extend_from_slice(&trailing_body);
    trailing.extend_from_slice(&crc32c(&trailing_body).to_le_bytes());
    assert_eq!(read_frame(&trailing), FrameRead::Corrupt(Damage::BadBody));
    assert_frame_open(&trailing);
}

#[test]
fn error_types_display() {
    assert_eq!(HeaderError::CorruptHeader.to_string(), "corruptHeader");
    assert_eq!(HeaderError::BadVersion.to_string(), "badVersion");
    assert_eq!(Damage::BadLengthChecksum.to_string(), "badLengthChecksum");
    assert_eq!(CodecError::TrailingBytes.to_string(), "trailingBytes");
    let _: &dyn std::error::Error = &HeaderError::CorruptHeader;
    let _: &dyn std::error::Error = &Damage::BadBody;
    let _: &dyn std::error::Error = &CodecError::InvalidUtf8;
}

#[test]
fn header_magic_and_legacy_bytes_are_pinned() {
    assert_eq!(
        flygraph_spec::MAGIC,
        [0x46, 0x4C, 0x59, 0x47, 0x52, 0x41, 0x50, 0x48]
    );
    assert_eq!(
        LEGACY_MAGIC,
        [0x46, 0x4C, 0x59, 0x47, 0x5F, 0x4C, 0x4F, 0x47]
    );
    let golden = encode_header(log_header());
    let mut offset = 0;
    while offset < 8 {
        let damaged = flip(&golden, offset);
        assert_eq!(decode_header(&damaged), Err(HeaderError::CorruptHeader));
        assert_header_eq(&damaged);
        offset += 1;
    }
}

#[test]
fn header_first_seq_zero_and_bad_version_precede_checksum() {
    let zero = encode_header(Header { first_seq: 0 });
    assert_eq!(decode_header(&zero), Err(HeaderError::CorruptHeader));
    let mut bad_version = encode_header_version(1, log_header()).to_vec();
    bad_version[31] ^= 0xFF;
    assert_eq!(decode_header(&bad_version), Err(HeaderError::BadVersion));
    assert_eq!(
        oracle::decode_header(&bad_version),
        Err(OracleHeaderError::BadVersion)
    );
}

#[test]
fn truncated_and_invalid_utf8_payloads_name_codec_errors() {
    refuse(&hex("11"), CodecError::Truncated);
    refuse(&hex("1101000000"), CodecError::Truncated);
    refuse(&hex("1101000000ff"), CodecError::InvalidUtf8);
    refuse(&hex("1102000000c080"), CodecError::InvalidUtf8);
    refuse(&hex("1103000000eda080"), CodecError::InvalidUtf8);
    refuse(&hex("1102000000e282"), CodecError::InvalidUtf8);
    let mut huge_len = vec![0x11];
    huge_len.extend_from_slice(&u32::MAX.to_le_bytes());
    huge_len.push(b'k');
    refuse(&huge_len, CodecError::Truncated);
}

#[test]
fn non_ascii_and_embedded_nul_roundtrip() {
    let records = [
        Record::Op(Op::AddKind {
            kind: "日本語😀".to_string(),
        }),
        Record::Op(Op::AddKind {
            kind: "k\0".to_string(),
        }),
        Record::Op(Op::CreateNode {
            key: None,
            kind: "café".to_string(),
            value: Some("naïve".to_string()),
        }),
        Record::Op(Op::TransferClaim {
            old: ClaimId::new(7),
            holder: String::new(),
            expires_at: 20,
        }),
    ];
    for record in records {
        let bytes = encoded(&record);
        assert_record_eq(&bytes);
        match decode_record(&bytes) {
            Ok(decoded) => assert_eq!(decoded, record),
            Err(_) => panic!("decode"),
        }
    }
}
