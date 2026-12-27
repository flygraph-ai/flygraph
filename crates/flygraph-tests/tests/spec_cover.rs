use flygraph_spec::{
    ClaimId, CodecError, Damage, EdgeId, EventId, FrameError, FrameRead, HeaderError, LEGACY_MAGIC,
    LogEvent, MAGIC, MAX_EVENT_ID, MAX_FRAME_LEN, MAX_PAYLOAD, NodeId, Op, Record, Reject, crc32c,
    decode_header, decode_record, encode_event, encode_frame, encode_header, encode_opt_string,
    encode_record, encode_string, frame_body, log_header, op_size, read_frame, record_fits,
    record_size, text_size, value_size,
};
use flygraph_tests::oracle::{self, LogEvent as OracleEvent, Op as OracleOp, Opened};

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
        payload: vec![0x11, 1, 0, 0, 0, b'k'],
    }
}

fn framed(events: &[LogEvent]) -> Vec<u8> {
    match encode_frame(events) {
        Ok(bytes) => bytes,
        Err(_) => panic!("frame"),
    }
}

fn body_of(events: &[LogEvent]) -> Vec<u8> {
    match frame_body(events) {
        Ok(body) => body,
        Err(_) => panic!("body"),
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

fn to_oracle_event(event: &LogEvent) -> OracleEvent {
    OracleEvent {
        seq: event.seq,
        timestamp: event.timestamp,
        payload: event.payload.clone(),
    }
}

fn max_single_payload() -> usize {
    MAX_FRAME_LEN - 24
}

fn sized_event(payload_len: usize) -> LogEvent {
    LogEvent {
        seq: 1,
        timestamp: 0,
        payload: vec![0x10; payload_len],
    }
}

#[test]
fn torn_frame_cuts_are_incomplete() {
    let frame = framed(&[genesis_event()]);
    let mut cut = 1;
    while cut < frame.len() {
        assert_eq!(read_frame(&frame[..cut]), FrameRead::Torn);
        match oracle::open_log(&frame[..cut]) {
            Opened::Ready { batches, kept } => {
                assert!(batches.is_empty());
                assert!(kept.is_empty());
            }
            Opened::Halted { .. } => panic!("torn"),
        }
        cut += 1;
    }
}

#[test]
fn torn_mid_body_after_complete_frame_keeps_prefix() {
    let first = framed(&[genesis_event()]);
    let second = framed(&[add_kind_event()]);
    let mut stream = first.clone();
    stream.extend_from_slice(&second[..second.len() / 2]);
    match read_frame(&stream) {
        FrameRead::Got { events, rest } => {
            assert_eq!(events, vec![genesis_event()]);
            assert_eq!(rest, &second[..second.len() / 2]);
            assert_eq!(read_frame(rest), FrameRead::Torn);
        }
        _ => panic!("prefix"),
    }
    match oracle::open_log(&stream) {
        Opened::Ready { batches, kept } => {
            assert_eq!(batches.len(), 1);
            assert_eq!(kept, first);
        }
        Opened::Halted { .. } => panic!("kept"),
    }
}

fn assert_got_rest<'a>(bytes: &'a [u8], expected: &[LogEvent], rest: &[u8]) -> &'a [u8] {
    match read_frame(bytes) {
        FrameRead::Got {
            events,
            rest: leftover,
        } => {
            assert_eq!(events, expected);
            assert_eq!(leftover, rest);
            leftover
        }
        _ => panic!("got"),
    }
}

#[test]
fn concatenated_frames_return_rest_in_order() {
    let first = framed(&[genesis_event()]);
    let second = framed(&[add_kind_event()]);
    let third = framed(&[genesis_event(), add_kind_event()]);
    let mut stream = first.clone();
    stream.extend_from_slice(&second);
    stream.extend_from_slice(&third);
    let after_first = assert_got_rest(&stream, &[genesis_event()], &stream[first.len()..]);
    let after_second = assert_got_rest(
        after_first,
        &[add_kind_event()],
        &after_first[second.len()..],
    );
    assert_got_rest(after_second, &[genesis_event(), add_kind_event()], &[]);
    match oracle::open_log(&stream) {
        Opened::Ready { batches, kept } => {
            assert_eq!(batches.len(), 3);
            assert_eq!(kept, stream);
        }
        Opened::Halted { .. } => panic!("stream"),
    }
}

#[test]
fn inflated_event_count_is_bad_body() {
    let mut body = body_of(&[genesis_event()]);
    body[..4].copy_from_slice(&2u32.to_le_bytes());
    let frame = seal_frame(&body);
    assert_eq!(read_frame(&frame), FrameRead::Corrupt(Damage::BadBody));
    match oracle::open_log(&frame) {
        Opened::Halted {
            damage: oracle::Damage::BadBody,
            ..
        } => {}
        _ => panic!("count"),
    }
}

fn reseal_header(bytes: &mut [u8]) {
    let crc = crc32c(&bytes[..28]);
    bytes[28..32].copy_from_slice(&crc.to_le_bytes());
}

#[test]
fn nonzero_flags_or_reserved_with_valid_crc_are_corrupt() {
    let mut flags = encode_header(log_header()).to_vec();
    flags[12] = 1;
    reseal_header(&mut flags);
    assert_eq!(decode_header(&flags), Err(HeaderError::CorruptHeader));
    assert_eq!(
        oracle::decode_header(&flags),
        Err(oracle::HeaderError::CorruptHeader)
    );
    let mut reserved = encode_header(log_header()).to_vec();
    reserved[24] = 1;
    reseal_header(&mut reserved);
    assert_eq!(decode_header(&reserved), Err(HeaderError::CorruptHeader));
    assert_eq!(
        oracle::decode_header(&reserved),
        Err(oracle::HeaderError::CorruptHeader)
    );
}

#[test]
fn empty_frame_encode_is_refused() {
    assert_eq!(encode_frame(&[]), Err(FrameError::Empty));
    assert_eq!(frame_body(&[]), Err(FrameError::Empty));
}

#[test]
fn exact_max_frame_encodes_and_decodes() {
    let event = sized_event(max_single_payload());
    let body = body_of(std::slice::from_ref(&event));
    assert_eq!(body.len(), MAX_FRAME_LEN);
    let frame = framed(std::slice::from_ref(&event));
    assert_eq!(frame, oracle::encode_frame(&[to_oracle_event(&event)]));
    match read_frame(&frame) {
        FrameRead::Got { events, rest } => {
            assert_eq!(events, vec![event]);
            assert!(rest.is_empty());
        }
        _ => panic!("max"),
    }
}

#[test]
fn max_plus_one_frame_is_refused() {
    let event = sized_event(max_single_payload() + 1);
    assert_eq!(
        encode_frame(std::slice::from_ref(&event)),
        Err(FrameError::TooLarge)
    );
    let mut body = Vec::new();
    body.extend_from_slice(&1u32.to_le_bytes());
    body.extend_from_slice(&event.seq.to_le_bytes());
    body.extend_from_slice(&event.timestamp.to_le_bytes());
    body.extend_from_slice(&(event.payload.len() as u32).to_le_bytes());
    body.extend_from_slice(&event.payload);
    assert_eq!(body.len(), MAX_FRAME_LEN + 1);
    let mut over = Vec::new();
    let len = body.len() as u32;
    over.extend_from_slice(&len.to_le_bytes());
    over.extend_from_slice(&crc32c(&len.to_le_bytes()).to_le_bytes());
    over.extend_from_slice(&body);
    over.extend_from_slice(&crc32c(&body).to_le_bytes());
    assert_eq!(read_frame(&over), FrameRead::Corrupt(Damage::BadLength));
}

#[test]
fn non_ascii_sizes_and_label_node_value() {
    let kind = "é".to_string();
    assert_eq!(text_size(&kind), 4 + kind.len());
    assert_eq!(kind.len(), 2);
    let add = Op::AddKind { kind: kind.clone() };
    assert_eq!(
        op_size(&add),
        oracle::op_size(&OracleOp::AddKind { kind: kind.clone() })
    );
    let labeled = Op::SetNodeKind {
        node: NodeId::new(3),
        kind: kind.clone(),
        value: Some("😀".to_string()),
    };
    assert_eq!(
        op_size(&labeled),
        oracle::op_size(&OracleOp::SetNodeKind {
            node: 3,
            kind,
            value: Some("😀".to_string()),
        })
    );
    assert_eq!(value_size(&Some("😀".to_string())), 1 + 4 + 4);
    let record = Record::Op(labeled.clone());
    assert_eq!(record_size(&record), op_size(&labeled));
    assert!(record_fits(&record));
    assert!(record_fits(&Record::Genesis));
}

#[test]
fn record_fits_rejects_oversized_payloads() {
    let over = Record::Op(Op::AddKind {
        kind: "a".repeat(MAX_PAYLOAD),
    });
    assert!(!record_fits(&over));
    assert_eq!(record_size(&Record::Genesis), 1);
}

fn assert_pinned_constants() {
    assert_eq!(MAX_EVENT_ID, 9_223_372_036_854_775_807);
    assert_eq!(MAX_EVENT_ID, oracle::MAX_EVENT_ID);
    assert_eq!(MAX_FRAME_LEN, oracle::MAX_FRAME_LEN);
    assert_eq!(MAX_PAYLOAD, oracle::MAX_PAYLOAD);
    assert_eq!(MAGIC, oracle::MAGIC);
    assert_eq!(LEGACY_MAGIC, oracle::LEGACY_MAGIC);
}

fn assert_id_wrappers() {
    assert_eq!(EventId::new(MAX_EVENT_ID).get(), MAX_EVENT_ID);
    assert_eq!(EventId::new(0).get(), 0);
    assert!(EventId::new(1) < EventId::new(2));
    assert_eq!(NodeId::new(3).get(), 3);
    assert_eq!(EdgeId::new(5).get(), 5);
    assert_eq!(ClaimId::new(7).get(), 7);
}

#[test]
fn ids_and_reject_names_match_contract() {
    assert_pinned_constants();
    assert_id_wrappers();
    assert_reject_names();
    let _: &dyn std::error::Error = &Reject::TooLarge;
}

fn assert_reject_names() {
    let names = [
        (Reject::TooLarge, "tooLarge"),
        (Reject::IdsExhausted, "idsExhausted"),
        (Reject::ClockRewind, "clockRewind"),
        (Reject::KindWasRetired, "kindWasRetired"),
        (Reject::KindExists, "kindExists"),
        (Reject::KindUnknown, "kindUnknown"),
        (Reject::KindAlreadyRetired, "kindAlreadyRetired"),
        (Reject::KindInactive, "kindInactive"),
        (Reject::NodeUnknown, "nodeUnknown"),
        (Reject::NodeRetired, "nodeRetired"),
        (Reject::EdgeUnknown, "edgeUnknown"),
        (Reject::EdgeRetired, "edgeRetired"),
        (Reject::EndpointUnknown, "endpointUnknown"),
        (Reject::EndpointRetired, "endpointRetired"),
        (Reject::ClaimNodeUnknown, "claimNodeUnknown"),
        (Reject::ClaimNodeRetired, "claimNodeRetired"),
        (Reject::ExpiryNotFuture, "expiryNotFuture"),
        (Reject::NodeHeld, "nodeHeld"),
        (Reject::ClaimUnknown, "claimUnknown"),
        (Reject::ClaimAlreadyRetired, "claimAlreadyRetired"),
        (Reject::TransferNodeRetired, "transferNodeRetired"),
        (Reject::ClaimExpired, "claimExpired"),
    ];
    for (reject, name) in names {
        assert_eq!(reject.as_str(), name);
        assert_eq!(reject.to_string(), name);
    }
}

#[test]
fn encode_event_and_string_helpers_match_oracle() {
    let event = add_kind_event();
    match encode_event(&event) {
        Ok(bytes) => assert_eq!(bytes, oracle::encode_event(&to_oracle_event(&event))),
        Err(_) => panic!("encode event"),
    }
    match encode_string("café") {
        Ok(bytes) => assert_eq!(bytes, oracle::encode_string("café")),
        Err(_) => panic!("encode string"),
    }
    match encode_opt_string(&Some("k\0".to_string())) {
        Ok(bytes) => assert_eq!(bytes, oracle::encode_opt_string(&Some("k\0".to_string()))),
        Err(_) => panic!("encode opt"),
    }
    match encode_opt_string(&None) {
        Ok(bytes) => assert_eq!(bytes, vec![0]),
        Err(_) => panic!("encode none"),
    }
}

fn assert_size_helpers() {
    assert_eq!(text_size("é"), oracle::text_size("é"));
    assert_eq!(text_size("k\0"), oracle::text_size("k\0"));
    assert_eq!(value_size(&None), oracle::value_size(&None));
    assert_eq!(
        value_size(&Some("😀".to_string())),
        oracle::value_size(&Some("😀".to_string()))
    );
}

fn assert_exact_limit_record(at_limit: &Record) {
    assert_eq!(record_size(at_limit), MAX_PAYLOAD);
    assert!(record_fits(at_limit));
    match encode_record(at_limit) {
        Ok(bytes) => {
            assert_eq!(bytes.len(), MAX_PAYLOAD);
            match decode_record(&bytes) {
                Ok(decoded) => assert_eq!(decoded, *at_limit),
                Err(_) => panic!("limit decode"),
            }
        }
        Err(_) => panic!("limit encode"),
    }
}

#[test]
fn size_helpers_and_exact_record_fits_match_oracle() {
    assert_size_helpers();
    let at_limit = Record::Op(Op::AddKind {
        kind: "a".repeat(MAX_PAYLOAD - 5),
    });
    assert_exact_limit_record(&at_limit);
    let over = Record::Op(Op::AddKind {
        kind: "a".repeat(MAX_PAYLOAD - 4),
    });
    assert!(!record_fits(&over));
    assert_eq!(encode_record(&over), Err(CodecError::TooLarge));
}
