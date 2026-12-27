use flygraph_spec::{
    ClaimId, CodecError, EdgeId, FrameRead, Header, HeaderError, LogEvent, NodeId, Op, Record,
    crc32c, decode_header, decode_record, encode_frame, encode_header, encode_record, read_frame,
};
use flygraph_tests::oracle::{
    self, LogEvent as OracleEvent, Op as OracleOp, Record as OracleRecord,
};
use proptest::prelude::*;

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

fn from_oracle_record(record: &OracleRecord) -> Record {
    match record {
        OracleRecord::Genesis => Record::Genesis,
        OracleRecord::Op(op) => Record::Op(from_oracle_op(op)),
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

fn arb_text() -> impl Strategy<Value = String> {
    prop::collection::vec(any::<char>(), 0..24).prop_map(|chars| chars.into_iter().collect())
}

fn arb_opt_text() -> impl Strategy<Value = Option<String>> {
    prop_oneof![Just(None), arb_text().prop_map(Some)]
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        arb_text().prop_map(|kind| Op::AddKind { kind }),
        arb_text().prop_map(|kind| Op::RetireKind { kind }),
        (arb_opt_text(), arb_text(), arb_opt_text())
            .prop_map(|(key, kind, value)| Op::CreateNode { key, kind, value }),
        (any::<u64>(), arb_text(), arb_opt_text()).prop_map(|(node, kind, value)| {
            Op::SetNodeKind {
                node: NodeId::new(node),
                kind,
                value,
            }
        }),
        (any::<u64>(), arb_text()).prop_map(|(node, kind)| Op::UnsetNodeKind {
            node: NodeId::new(node),
            kind,
        }),
        any::<u64>().prop_map(|node| Op::RetireNode {
            node: NodeId::new(node),
        }),
        (any::<u64>(), any::<u64>(), arb_text()).prop_map(|(src, dst, kind)| Op::CreateEdge {
            src: NodeId::new(src),
            dst: NodeId::new(dst),
            kind,
        }),
        (any::<u64>(), arb_text()).prop_map(|(edge, kind)| Op::LabelEdge {
            edge: EdgeId::new(edge),
            kind,
        }),
        any::<u64>().prop_map(|edge| Op::RetireEdge {
            edge: EdgeId::new(edge),
        }),
        (any::<u64>(), arb_text(), any::<i64>()).prop_map(|(node, holder, expires_at)| {
            Op::AcquireClaim {
                node: NodeId::new(node),
                holder,
                expires_at,
            }
        }),
        any::<u64>().prop_map(|claim| Op::RetireClaim {
            claim: ClaimId::new(claim),
        }),
        (any::<u64>(), arb_text(), any::<i64>()).prop_map(|(old, holder, expires_at)| {
            Op::TransferClaim {
                old: ClaimId::new(old),
                holder,
                expires_at,
            }
        }),
    ]
}

fn arb_record() -> impl Strategy<Value = Record> {
    prop_oneof![Just(Record::Genesis), arb_op().prop_map(Record::Op)]
}

fn arb_event() -> impl Strategy<Value = LogEvent> {
    (
        any::<u64>(),
        any::<i64>(),
        prop::collection::vec(any::<u8>(), 0..64),
    )
        .prop_map(|(seq, timestamp, payload)| LogEvent {
            seq,
            timestamp,
            payload,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn crc32c_matches_oracle(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        prop_assert_eq!(crc32c(&bytes), oracle::crc32c(&bytes));
    }

    #[test]
    fn header_roundtrip_matches_oracle(first_seq in 1u64.., rest in prop::collection::vec(any::<u8>(), 0..32)) {
        let header = Header { first_seq };
        let mut bytes = encode_header(header).to_vec();
        bytes.extend_from_slice(&rest);
        prop_assert_eq!(&bytes[..32], &oracle::encode_header_v(2, first_seq)[..]);
        match decode_header(&bytes) {
            Ok((decoded, leftover)) => {
                prop_assert_eq!(decoded, header);
                prop_assert_eq!(leftover, rest.as_slice());
            }
            Err(_) => prop_assert!(false),
        }
        match oracle::decode_header(&bytes) {
            Ok((seq, leftover)) => {
                prop_assert_eq!(seq, first_seq);
                prop_assert_eq!(leftover, rest.as_slice());
            }
            Err(_) => prop_assert!(false),
        }
    }

    #[test]
    fn header_byte_flip_refused(offset in 0usize..32, mask in 1u8..=255) {
        let mut bytes = encode_header(Header { first_seq: 1 }).to_vec();
        bytes[offset] ^= mask;
        match decode_header(&bytes) {
            Err(HeaderError::CorruptHeader) | Err(HeaderError::BadVersion) => {}
            Ok(_) => prop_assert!(false),
        }
        match oracle::decode_header(&bytes) {
            Err(oracle::HeaderError::CorruptHeader) | Err(oracle::HeaderError::BadVersion) => {}
            Ok(_) => prop_assert!(false),
        }
    }

    #[test]
    fn record_roundtrip_matches_oracle(record in arb_record()) {
        let bytes = encoded(&record);
        prop_assert_eq!(&bytes, &oracle::encode_record(&to_oracle_record(&record)));
        match decode_record(&bytes) {
            Ok(decoded) => prop_assert_eq!(decoded, record.clone()),
            Err(_) => prop_assert!(false),
        }
        match oracle::decode_record(&bytes) {
            Some(decoded) => prop_assert_eq!(from_oracle_record(&decoded), record),
            None => prop_assert!(false),
        }
    }

    #[test]
    fn record_trailing_bytes_refused(record in arb_record(), extra in prop::collection::vec(any::<u8>(), 1..8)) {
        let mut bytes = encoded(&record);
        bytes.extend_from_slice(&extra);
        prop_assert_eq!(decode_record(&bytes), Err(CodecError::TrailingBytes));
        prop_assert!(oracle::decode_record(&bytes).is_none());
    }

    #[test]
    fn random_payload_decode_matches_oracle(bytes in prop::collection::vec(any::<u8>(), 0..96)) {
        match (decode_record(&bytes), oracle::decode_record(&bytes)) {
            (Ok(record), Some(oracle_record)) => {
                prop_assert_eq!(record, from_oracle_record(&oracle_record));
            }
            (Err(error), None) => match error {
                CodecError::TooLarge
                | CodecError::Empty
                | CodecError::InvalidTag
                | CodecError::Truncated
                | CodecError::InvalidUtf8
                | CodecError::InvalidOption
                | CodecError::TrailingBytes => {}
            },
            _ => prop_assert!(false),
        }
    }

    #[test]
    fn invalid_option_tag_refused(tag in 2u8..=255) {
        let mut bytes = vec![0x13, 0x00];
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.push(b'k');
        bytes.push(tag);
        prop_assert_eq!(decode_record(&bytes), Err(CodecError::InvalidOption));
        prop_assert!(oracle::decode_record(&bytes).is_none());
    }

    #[test]
    fn frame_roundtrip_matches_oracle(events in prop::collection::vec(arb_event(), 1..4)) {
        let bytes = framed(&events);
        let oracle_events: Vec<OracleEvent> = events
            .iter()
            .map(|event| OracleEvent {
                seq: event.seq,
                timestamp: event.timestamp,
                payload: event.payload.clone(),
            })
            .collect();
        prop_assert_eq!(&bytes, &oracle::encode_frame(&oracle_events));
        match read_frame(&bytes) {
            FrameRead::Got { events: decoded, rest } => {
                prop_assert_eq!(decoded, events);
                prop_assert!(rest.is_empty());
            }
            _ => prop_assert!(false),
        }
    }

    #[test]
    fn frame_byte_flip_stops(events in prop::collection::vec(arb_event(), 1..3), offset in any::<usize>(), mask in 1u8..=255) {
        let bytes = framed(&events);
        let index = offset % bytes.len();
        let mut damaged = bytes.clone();
        damaged[index] ^= mask;
        match read_frame(&damaged) {
            FrameRead::Corrupt(_) => {}
            _ => prop_assert!(false),
        }
        match oracle::open_log(&damaged) {
            oracle::Opened::Halted { .. } => {}
            _ => prop_assert!(false),
        }
    }
}
